use crate::client::{
    MessageRole, ModelRequest, ModelResponse, Provider, ProviderError, TokenUsage,
};
use crate::manifest::ProviderManifest;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const GEMINI_LIVE_WS_BASE: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
const GEMINI_INTERACTIONS_DEFAULT_URL: &str =
    "https://generativelanguage.googleapis.com/v1beta/interactions";

fn validate_endpoint(raw: &str) -> Result<Url, ProviderError> {
    let url = Url::parse(raw)
        .map_err(|e| ProviderError::InvalidRequest(format!("invalid endpoint URL '{raw}': {e}")))?;
    let is_loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "::1"));
    if url.scheme() == "https" || (url.scheme() == "http" && is_loopback) {
        Ok(url)
    } else {
        Err(ProviderError::UnsupportedEndpoint)
    }
}

fn build_http_client() -> Result<Client, ProviderError> {
    Client::builder()
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .build()
        .map_err(|_| ProviderError::Transport)
}

/// Builds the authenticated WebSocket URL for the Gemini Multimodal Live API (`BidiGenerateContent`).
pub fn gemini_live_websocket_url(api_key: &str) -> Result<String, ProviderError> {
    let clean = api_key.trim();
    if clean.is_empty() {
        return Err(ProviderError::CredentialUnavailable);
    }
    let mut url =
        Url::parse(GEMINI_LIVE_WS_BASE).map_err(|_| ProviderError::UnsupportedEndpoint)?;
    url.query_pairs_mut().append_pair("key", clean);
    Ok(url.to_string())
}

/// Builds a Gemini Live API `setup` JSON frame for bidirectional audio/text/tool sessions.
pub fn build_live_setup_message(
    model: &str,
    system_instruction: Option<&str>,
    response_modalities: &[&str],
    tools: &[Value],
) -> Value {
    let model_name = if model.starts_with("models/") {
        model.to_string()
    } else {
        format!("models/{model}")
    };
    let modalities: Vec<&str> = if response_modalities.is_empty() {
        vec!["TEXT"]
    } else {
        response_modalities.to_vec()
    };
    let mut setup = json!({
        "model": model_name,
        "generationConfig": {
            "responseModalities": modalities
        }
    });
    if let Some(obj) = setup.as_object_mut() {
        if let Some(sys) = system_instruction.map(str::trim).filter(|s| !s.is_empty()) {
            obj.insert(
                "systemInstruction".to_string(),
                json!({ "parts": [{ "text": sys }] }),
            );
        }
        if !tools.is_empty() {
            obj.insert("tools".to_string(), json!(tools));
        }
    }
    json!({ "setup": setup })
}

/// Builds a Gemini Live API `clientContent` turn payload.
pub fn build_live_client_content(text: &str, turn_complete: bool) -> Value {
    json!({
        "clientContent": {
            "turns": [{
                "role": "user",
                "parts": [{ "text": text }]
            }],
            "turnComplete": turn_complete
        }
    })
}

/// Parsed event from a Gemini Live API server JSON frame.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum GeminiLiveServerEvent {
    SetupComplete,
    TextDelta(String),
    TurnComplete,
    Interrupted,
    ToolCall(Value),
    Unknown(Value),
}

pub fn parse_live_server_event(raw_json: &str) -> Result<GeminiLiveServerEvent, ProviderError> {
    let val: Value = serde_json::from_str(raw_json).map_err(|_| ProviderError::InvalidResponse)?;
    if val.get("setupComplete").is_some() {
        return Ok(GeminiLiveServerEvent::SetupComplete);
    }
    if let Some(tool_call) = val.get("toolCall") {
        return Ok(GeminiLiveServerEvent::ToolCall(tool_call.clone()));
    }
    if let Some(server_content) = val.get("serverContent") {
        if server_content
            .get("interrupted")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Ok(GeminiLiveServerEvent::Interrupted);
        }
        if let Some(text) = server_content
            .pointer("/modelTurn/parts/0/text")
            .and_then(Value::as_str)
        {
            return Ok(GeminiLiveServerEvent::TextDelta(text.to_string()));
        }
        if server_content
            .get("turnComplete")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            return Ok(GeminiLiveServerEvent::TurnComplete);
        }
    }
    Ok(GeminiLiveServerEvent::Unknown(val))
}

/// Client for the stateful Gemini Interactions API (`/v1beta/interactions`).
pub struct GeminiInteractionsClient {
    http: Client,
    endpoint: String,
    api_key: String,
}

impl GeminiInteractionsClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self, ProviderError> {
        Self::with_endpoint(api_key, GEMINI_INTERACTIONS_DEFAULT_URL)
    }

    pub fn with_endpoint(
        api_key: impl Into<String>,
        endpoint: impl Into<String>,
    ) -> Result<Self, ProviderError> {
        let key = api_key.into().trim().to_string();
        if key.is_empty() {
            return Err(ProviderError::CredentialUnavailable);
        }
        let ep = endpoint.into();
        validate_endpoint(&ep)?;
        Ok(Self {
            http: build_http_client()?,
            endpoint: ep,
            api_key: key,
        })
    }

    pub fn create_interaction(
        &self,
        model: &str,
        input: &str,
        previous_interaction_id: Option<&str>,
    ) -> Result<Value, ProviderError> {
        let mut payload = json!({
            "model": model.trim(),
            "input": input,
        });
        if let Some(prev) = previous_interaction_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Some(obj) = payload.as_object_mut()
        {
            obj.insert("previous_interaction_id".to_string(), json!(prev));
        }
        let resp = self
            .http
            .post(&self.endpoint)
            .header("x-goog-api-key", &self.api_key)
            .json(&payload)
            .send()
            .map_err(|_| ProviderError::Transport)?;
        let status = resp.status().as_u16();
        let body = resp.text().map_err(|_| ProviderError::Transport)?;
        if !(200..300).contains(&status) {
            return Err(ProviderError::HttpStatus { status });
        }
        serde_json::from_str(&body).map_err(|_| ProviderError::InvalidResponse)
    }
}

/// Google Agent Development Kit (ADK) `/run` request payload.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AdkRunRequest {
    pub app_name: String,
    pub user_id: String,
    pub session_id: String,
    pub new_message: AdkContent,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AdkContent {
    pub role: String,
    pub parts: Vec<AdkPart>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct AdkPart {
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct AdkEvent {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub author: Option<String>,
    #[serde(default)]
    pub content: Option<AdkContent>,
}

/// Converts a Pandora `ModelRequest` into an ADK `/run` payload using the last user message.
pub fn adk_request_from_model_request(
    app_name: &str,
    user_id: &str,
    session_id: &str,
    request: &ModelRequest,
) -> AdkRunRequest {
    let text = request
        .messages()
        .iter()
        .rev()
        .find(|m| matches!(m.role(), MessageRole::User))
        .map(|m| m.content().to_string())
        .unwrap_or_default();
    AdkRunRequest {
        app_name: app_name.to_string(),
        user_id: user_id.to_string(),
        session_id: session_id.to_string(),
        new_message: AdkContent {
            role: "user".to_string(),
            parts: vec![AdkPart { text }],
        },
    }
}

/// Converts ADK `/run` response events into a Pandora `ModelResponse`.
pub fn model_response_from_adk_events(events: &[AdkEvent]) -> Result<ModelResponse, ProviderError> {
    let text = events
        .iter()
        .filter_map(|ev| ev.content.as_ref())
        .flat_map(|c| c.parts.iter())
        .map(|p| p.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    if text.trim().is_empty() {
        return Err(ProviderError::InvalidResponse);
    }
    Ok(ModelResponse::new(text, Vec::new(), TokenUsage::default()))
}

/// Client for invoking Google ADK (`adk.dev`) agent HTTP servers (`POST /run`).
pub struct AdkClient {
    http: Client,
    base_url: String,
}

impl AdkClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self, ProviderError> {
        let base = base_url.into();
        validate_endpoint(&base)?;
        Ok(Self {
            http: build_http_client()?,
            base_url: base,
        })
    }

    pub fn run_turn(&self, request: &AdkRunRequest) -> Result<Vec<AdkEvent>, ProviderError> {
        let url = format!("{}/run", self.base_url.trim_end_matches('/'));
        let resp = self
            .http
            .post(&url)
            .json(request)
            .send()
            .map_err(|_| ProviderError::Transport)?;
        let status = resp.status().as_u16();
        let body = resp.text().map_err(|_| ProviderError::Transport)?;
        if !(200..300).contains(&status) {
            return Err(ProviderError::HttpStatus { status });
        }
        serde_json::from_str(&body).map_err(|_| ProviderError::InvalidResponse)
    }
}

/// Extracts a `ModelResponse` from a Gemini Interactions JSON payload.
pub fn model_response_from_interaction_bytes(bytes: &[u8]) -> Result<ModelResponse, ProviderError> {
    let val: Value = serde_json::from_slice(bytes).map_err(|_| ProviderError::InvalidResponse)?;
    let text = val
        .pointer("/outputs/0/text")
        .and_then(Value::as_str)
        .or_else(|| val.get("text").and_then(Value::as_str))
        .or_else(|| val.get("output").and_then(Value::as_str))
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(ProviderError::InvalidResponse);
    }
    Ok(ModelResponse::new(text, Vec::new(), TokenUsage::default()))
}

/// First-class `Provider` adapter wrapping a Google ADK (`adk.dev`) HTTP agent.
pub struct AdkProvider {
    manifest: ProviderManifest,
    client: AdkClient,
}

impl AdkProvider {
    pub fn new(manifest: ProviderManifest) -> Result<Self, ProviderError> {
        let client = AdkClient::new(manifest.base_url())?;
        Ok(Self { manifest, client })
    }
}

impl Provider for AdkProvider {
    fn manifest(&self) -> &ProviderManifest {
        &self.manifest
    }

    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ProviderError> {
        request.validate()?;
        if request.provider_id() != self.manifest.id() {
            return Err(ProviderError::InvalidRequest(
                "request provider does not match AdkProvider".to_string(),
            ));
        }
        let adk_req = adk_request_from_model_request(
            self.manifest.id().as_str(),
            "operator",
            "default",
            &request,
        );
        let events = self.client.run_turn(&adk_req)?;
        model_response_from_adk_events(&events)
    }
}

/// First-class `Provider` adapter wrapping the Gemini Interactions API.
pub struct GeminiInteractionsProvider {
    manifest: ProviderManifest,
    client: GeminiInteractionsClient,
}

impl GeminiInteractionsProvider {
    pub fn new(
        manifest: ProviderManifest,
        api_key: impl Into<String>,
    ) -> Result<Self, ProviderError> {
        let base = manifest.base_url().trim_end_matches('/');
        let endpoint = if base.ends_with("/interactions") {
            base.to_string()
        } else {
            format!("{base}/interactions")
        };
        let client = GeminiInteractionsClient::with_endpoint(api_key, endpoint)?;
        Ok(Self { manifest, client })
    }
}

impl Provider for GeminiInteractionsProvider {
    fn manifest(&self) -> &ProviderManifest {
        &self.manifest
    }

    fn complete(&self, request: ModelRequest) -> Result<ModelResponse, ProviderError> {
        request.validate()?;
        if request.provider_id() != self.manifest.id() {
            return Err(ProviderError::InvalidRequest(
                "request provider does not match GeminiInteractionsProvider".to_string(),
            ));
        }
        let input = request
            .messages()
            .iter()
            .rev()
            .find(|m| matches!(m.role(), MessageRole::User))
            .map(|m| m.content().to_string())
            .unwrap_or_default();
        let val = self
            .client
            .create_interaction(request.model_id().as_str(), &input, None)?;
        let bytes = serde_json::to_vec(&val).map_err(|_| ProviderError::InvalidResponse)?;
        model_response_from_interaction_bytes(&bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ChatMessage;
    use crate::manifest::{ModelId, ProviderId};
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn spawn_mock_server(response_body: &'static str) -> (String, thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            let req = String::from_utf8_lossy(&buf[..n]).to_string();
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                response_body.len()
            );
            let _ = stream.write_all(resp.as_bytes());
            let _ = stream.flush();
            req
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn gemini_live_url_setup_and_event_parsing() {
        assert!(gemini_live_websocket_url("   ").is_err());
        let ws = gemini_live_websocket_url("test-key").unwrap();
        assert!(ws.starts_with("wss://generativelanguage.googleapis.com/"));
        assert!(ws.contains("key=test-key"));

        let setup = build_live_setup_message(
            "gemini-2.5-flash",
            Some("Be concise."),
            &["TEXT", "AUDIO"],
            &[],
        );
        assert_eq!(setup["setup"]["model"], "models/gemini-2.5-flash");
        assert_eq!(
            setup["setup"]["generationConfig"]["responseModalities"],
            json!(["TEXT", "AUDIO"])
        );

        let turn = build_live_client_content("hello", true);
        assert_eq!(turn["clientContent"]["turnComplete"], true);

        assert_eq!(
            parse_live_server_event(r#"{"setupComplete":{}}"#).unwrap(),
            GeminiLiveServerEvent::SetupComplete
        );
        assert_eq!(
            parse_live_server_event(r#"{"serverContent":{"modelTurn":{"parts":[{"text":"hi"}]}}}"#)
                .unwrap(),
            GeminiLiveServerEvent::TextDelta("hi".to_string())
        );
        assert_eq!(
            parse_live_server_event(r#"{"serverContent":{"interrupted":true}}"#).unwrap(),
            GeminiLiveServerEvent::Interrupted
        );
    }

    #[test]
    fn gemini_interactions_and_adk_run_roundtrip() {
        let (int_url, int_handle) = spawn_mock_server(r#"{"id":"inter_1","status":"completed"}"#);
        let client =
            GeminiInteractionsClient::with_endpoint("key-123", format!("{int_url}/interactions"))
                .unwrap();
        let res = client
            .create_interaction("gemini-2.5-flash", "Summarize", Some("inter_0"))
            .unwrap();
        assert_eq!(res["id"], "inter_1");
        let int_req = int_handle.join().unwrap();
        assert!(int_req.contains("POST /interactions"));
        assert!(int_req.contains("previous_interaction_id"));

        let (adk_url, adk_handle) = spawn_mock_server(
            r#"[{"id":"ev1","author":"pandora_adk","content":{"role":"model","parts":[{"text":"Done from ADK"}]}}]"#,
        );
        let adk = AdkClient::new(adk_url).unwrap();
        let model_req = ModelRequest::new(
            ProviderId::new("adk").unwrap(),
            ModelId::new("gemini-2.5-flash").unwrap(),
            vec![ChatMessage::user("Deploy service").unwrap()],
        )
        .unwrap();
        let adk_req = adk_request_from_model_request("pandora", "u1", "s1", &model_req);
        let events = adk.run_turn(&adk_req).unwrap();
        let model_resp = model_response_from_adk_events(&events).unwrap();
        assert_eq!(model_resp.text(), "Done from ADK");
        let raw_adk_req = adk_handle.join().unwrap();
        assert!(raw_adk_req.contains("POST /run"));
    }

    #[test]
    fn adk_and_interactions_providers_implement_provider_trait() {
        let (adk_url, adk_handle) = spawn_mock_server(
            r#"[{"id":"e1","author":"adk","content":{"role":"model","parts":[{"text":"Via Provider"}]}}]"#,
        );
        let adk_manifest =
            ProviderManifest::google_adk("google-adk", adk_url, "gemini-2.5-flash", "ADK_KEY")
                .unwrap();
        let adk_provider = AdkProvider::new(adk_manifest).unwrap();
        let req = ModelRequest::new(
            ProviderId::new("google-adk").unwrap(),
            ModelId::new("gemini-2.5-flash").unwrap(),
            vec![ChatMessage::user("Ping").unwrap()],
        )
        .unwrap();
        let resp = adk_provider.complete(req).unwrap();
        assert_eq!(resp.text(), "Via Provider");
        let _ = adk_handle.join().unwrap();

        let (int_url, int_handle) =
            spawn_mock_server(r#"{"id":"i1","outputs":[{"text":"Interaction OK"}]}"#);
        let int_manifest = ProviderManifest::new_with_protocol(
            "gemini-int",
            "Gemini Interactions",
            crate::manifest::ProviderProtocol::GeminiInteractions,
            int_url,
            "gemini-2.5-flash",
            "PANDORA_GEMINI_API_KEY",
        )
        .unwrap();
        let int_provider = GeminiInteractionsProvider::new(int_manifest, "key-xyz").unwrap();
        let req2 = ModelRequest::new(
            ProviderId::new("gemini-int").unwrap(),
            ModelId::new("gemini-2.5-flash").unwrap(),
            vec![ChatMessage::user("Hello").unwrap()],
        )
        .unwrap();
        let resp2 = int_provider.complete(req2).unwrap();
        assert_eq!(resp2.text(), "Interaction OK");
        let _ = int_handle.join().unwrap();
    }
}
