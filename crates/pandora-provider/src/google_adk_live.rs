use crate::client::{
    MessageRole, ModelRequest, ModelResponse, ProviderError, TokenUsage, read_limited,
    validate_endpoint,
};
use reqwest::blocking::Client;
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

const DEFAULT_TIMEOUT_SECS: u64 = 30;
const GEMINI_LIVE_WS_BASE: &str = "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent";
const GEMINI_INTERACTIONS_DEFAULT_URL: &str =
    "https://generativelanguage.googleapis.com/v1beta/interactions";

fn build_http_client() -> Result<Client, ProviderError> {
    crate::proxy::proxy_client_builder()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .build()
        .map_err(|_| ProviderError::Transport)
}

/// Validates the Gemini Multimodal Live API WebSocket endpoint (without putting the API key in query strings).
pub fn gemini_live_websocket_url(api_key: &str) -> Result<String, ProviderError> {
    let clean = api_key.trim();
    if clean.is_empty() {
        return Err(ProviderError::CredentialUnavailable);
    }
    let url = Url::parse(GEMINI_LIVE_WS_BASE).map_err(|_| ProviderError::UnsupportedEndpoint)?;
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
        let bytes = read_limited(resp)?;
        if !(200..300).contains(&status) {
            return Err(ProviderError::HttpStatus { status });
        }
        serde_json::from_slice(&bytes).map_err(|_| ProviderError::InvalidResponse)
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

/// Formats all messages in a `ModelRequest` into a single prompt string preserving system
/// instructions and prior conversation turns.
pub fn format_request_transcript(request: &ModelRequest) -> String {
    let msgs = request.messages();
    if msgs.len() == 1 && matches!(msgs[0].role(), MessageRole::User) {
        return msgs[0].content().to_string();
    }
    msgs.iter()
        .map(|m| {
            let role = match m.role() {
                MessageRole::System => "system",
                MessageRole::User => "user",
                MessageRole::Assistant => "assistant",
                MessageRole::Tool => "tool",
            };
            format!("[{role}]: {}", m.content())
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// Converts a Pandora `ModelRequest` into an ADK `/run` payload preserving `session_id` and full context.
pub fn adk_request_from_model_request(
    app_name: &str,
    user_id: &str,
    request: &ModelRequest,
) -> AdkRunRequest {
    AdkRunRequest {
        app_name: app_name.to_string(),
        user_id: user_id.to_string(),
        session_id: request
            .trace()
            .session_id()
            .map(|s| s.as_str())
            .unwrap_or("default")
            .to_string(),
        new_message: AdkContent {
            role: "user".to_string(),
            parts: vec![AdkPart {
                text: format_request_transcript(request),
            }],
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

/// Client for invoking Google ADK (`adk.dev`) agent HTTP servers (`POST /run`).
pub struct AdkClient {
    http: Client,
    base_url: String,
    api_key: Option<String>,
}

impl AdkClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self, ProviderError> {
        let base = base_url.into();
        validate_endpoint(&base)?;
        Ok(Self {
            http: build_http_client()?,
            base_url: base,
            api_key: None,
        })
    }

    pub fn with_api_key(mut self, api_key: impl Into<String>) -> Self {
        let k = api_key.into().trim().to_string();
        self.api_key = (!k.is_empty()).then_some(k);
        self
    }

    pub fn run_turn(&self, request: &AdkRunRequest) -> Result<Vec<AdkEvent>, ProviderError> {
        let url = format!("{}/run", self.base_url.trim_end_matches('/'));
        let mut req = self.http.post(&url).json(request);
        if let Some(key) = &self.api_key {
            req = req.bearer_auth(key);
        }
        let resp = req.send().map_err(|_| ProviderError::Transport)?;
        let status = resp.status().as_u16();
        let bytes = read_limited(resp)?;
        if !(200..300).contains(&status) {
            return Err(ProviderError::HttpStatus { status });
        }
        serde_json::from_slice(&bytes).map_err(|_| ProviderError::InvalidResponse)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::{ChatMessage, HttpProvider, Provider};
    use crate::manifest::{ModelId, ProviderId, ProviderManifest};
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
    fn gemini_live_url_and_setup_message() {
        assert!(gemini_live_websocket_url("   ").is_err());
        let ws = gemini_live_websocket_url("test-key").unwrap();
        assert!(ws.starts_with("wss://generativelanguage.googleapis.com/"));
        assert!(!ws.contains("test-key"));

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
    }

    #[test]
    fn gemini_interactions_and_adk_http_provider_preserve_context_and_session() {
        let (adk_url, adk_handle) = spawn_mock_server(
            r#"[{"id":"e1","author":"adk","content":{"role":"model","parts":[{"text":"Via HttpProvider"}]}}]"#,
        );
        let adk_manifest =
            ProviderManifest::google_adk("google-adk", adk_url, "gemini-2.5-flash", "ADK_KEY")
                .unwrap();
        let adk_provider = HttpProvider::new(adk_manifest, "").unwrap();
        let req = ModelRequest::new(
            ProviderId::new("google-adk").unwrap(),
            ModelId::new("gemini-2.5-flash").unwrap(),
            vec![
                ChatMessage::system("Follow rules.").unwrap(),
                ChatMessage::user("Deploy service").unwrap(),
            ],
        )
        .unwrap();
        let expected_session = req
            .trace()
            .session_id()
            .map(|s| s.as_str())
            .unwrap_or("default")
            .to_string();
        let resp = adk_provider.complete(req).unwrap();
        assert_eq!(resp.text(), "Via HttpProvider");
        let raw_adk_req = adk_handle.join().unwrap();
        assert!(raw_adk_req.contains("POST /run"));
        assert!(raw_adk_req.contains(&expected_session));
        assert!(raw_adk_req.contains("Follow rules."));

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
        let int_provider = HttpProvider::new(int_manifest, "key-xyz").unwrap();
        let req2 = ModelRequest::new(
            ProviderId::new("gemini-int").unwrap(),
            ModelId::new("gemini-2.5-flash").unwrap(),
            vec![
                ChatMessage::system("Sys").unwrap(),
                ChatMessage::user("Hello").unwrap(),
            ],
        )
        .unwrap();
        let resp2 = int_provider.complete(req2).unwrap();
        assert_eq!(resp2.text(), "Interaction OK");
        let raw_int_req = int_handle.join().unwrap();
        assert!(raw_int_req.contains("POST /interactions"));
        assert!(raw_int_req.contains("[system]: Sys"));
    }

    #[test]
    fn live_stream_sequencer_enforces_monotonic_ordering() {
        let mut seq = LiveStreamSequencer::new();
        assert_eq!(seq.next_outbound_seq(), 1);
        assert_eq!(seq.next_outbound_seq(), 2);
        assert!(seq.verify_inbound_seq(1).is_ok());
        assert!(seq.verify_inbound_seq(2).is_ok());
        assert!(seq.verify_inbound_seq(2).is_err());
        assert!(seq.verify_inbound_seq(1).is_err());
    }
}

/// Monotonic sequence numbering for bidirectional WebSocket Live streams.
#[derive(Clone, Debug, Default)]
pub struct LiveStreamSequencer {
    outbound_seq: u64,
    last_inbound_seq: u64,
}

impl LiveStreamSequencer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn next_outbound_seq(&mut self) -> u64 {
        self.outbound_seq = self.outbound_seq.saturating_add(1);
        self.outbound_seq
    }

    pub fn verify_inbound_seq(&mut self, seq: u64) -> Result<(), &'static str> {
        if seq <= self.last_inbound_seq {
            return Err("non-monotonic live stream sequence number");
        }
        self.last_inbound_seq = seq;
        Ok(())
    }
}
