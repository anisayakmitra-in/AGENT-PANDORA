use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use reqwest::Method;
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;
use std::time::Duration;
use url::Url;

const DEFAULT_TIMEOUT_SECS: u64 = 15;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GoogleWorkspaceConfig {
    pub oauth_token_url: String,
    pub gmail_base_url: String,
    pub calendar_base_url: String,
    pub drive_base_url: String,
    pub docs_base_url: String,
    pub sheets_base_url: String,
}

impl Default for GoogleWorkspaceConfig {
    fn default() -> Self {
        Self {
            oauth_token_url: "https://oauth2.googleapis.com/token".to_string(),
            gmail_base_url: "https://gmail.googleapis.com".to_string(),
            calendar_base_url: "https://www.googleapis.com/calendar/v3".to_string(),
            drive_base_url: "https://www.googleapis.com/drive/v3".to_string(),
            docs_base_url: "https://docs.googleapis.com/v1".to_string(),
            sheets_base_url: "https://sheets.googleapis.com/v4".to_string(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GoogleOAuthToken {
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
    #[serde(default = "default_token_type")]
    pub token_type: String,
    #[serde(default)]
    pub scope: Option<String>,
}

fn default_token_type() -> String {
    "Bearer".to_string()
}

#[derive(Debug)]
pub enum GoogleWorkspaceError {
    MissingToken,
    InvalidUrl(String),
    InvalidInput(String),
    Http(String),
    Api { status: u16, body: String },
}

impl fmt::Display for GoogleWorkspaceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingToken => write!(
                f,
                "Google access token is missing; set PANDORA_GOOGLE_ACCESS_TOKEN or pass --token"
            ),
            Self::InvalidUrl(msg) => write!(f, "invalid Google endpoint URL: {msg}"),
            Self::InvalidInput(msg) => write!(f, "invalid Google Workspace input: {msg}"),
            Self::Http(msg) => write!(f, "Google Workspace HTTP error: {msg}"),
            Self::Api { status, body } => {
                write!(f, "Google Workspace API error ({status}): {body}")
            }
        }
    }
}

impl std::error::Error for GoogleWorkspaceError {}

fn validate_endpoint_url(raw: &str) -> Result<Url, GoogleWorkspaceError> {
    let url = Url::parse(raw).map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
    let is_loopback = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "::1"));
    if url.scheme() == "https" || (url.scheme() == "http" && is_loopback) {
        Ok(url)
    } else {
        Err(GoogleWorkspaceError::InvalidUrl(format!(
            "unsupported scheme or non-loopback HTTP endpoint: {raw}"
        )))
    }
}

fn build_http_client() -> Result<Client, GoogleWorkspaceError> {
    Client::builder()
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .build()
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))
}

fn sanitize_header_value(raw: &str, field: &str) -> Result<String, GoogleWorkspaceError> {
    let cleaned: String = raw
        .chars()
        .filter(|c| *c != '\r' && *c != '\n')
        .collect::<String>()
        .trim()
        .to_string();
    if cleaned.is_empty() {
        return Err(GoogleWorkspaceError::InvalidInput(format!(
            "{field} must not be empty"
        )));
    }
    Ok(cleaned)
}

fn validate_resource_id<'a>(raw: &'a str, field: &str) -> Result<&'a str, GoogleWorkspaceError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || trimmed.contains('?')
        || trimmed.contains('#')
    {
        return Err(GoogleWorkspaceError::InvalidInput(format!(
            "invalid {field}"
        )));
    }
    Ok(trimmed)
}

pub struct GoogleWorkspaceClient {
    http: Client,
    access_token: String,
    config: GoogleWorkspaceConfig,
}

impl GoogleWorkspaceClient {
    pub fn new(access_token: impl Into<String>) -> Result<Self, GoogleWorkspaceError> {
        Self::with_config(access_token, GoogleWorkspaceConfig::default())
    }

    pub fn with_config(
        access_token: impl Into<String>,
        config: GoogleWorkspaceConfig,
    ) -> Result<Self, GoogleWorkspaceError> {
        let token = access_token.into().trim().to_string();
        if token.is_empty() {
            return Err(GoogleWorkspaceError::MissingToken);
        }
        validate_endpoint_url(&config.oauth_token_url)?;
        validate_endpoint_url(&config.gmail_base_url)?;
        validate_endpoint_url(&config.calendar_base_url)?;
        validate_endpoint_url(&config.drive_base_url)?;
        validate_endpoint_url(&config.docs_base_url)?;
        validate_endpoint_url(&config.sheets_base_url)?;

        Ok(Self {
            http: build_http_client()?,
            access_token: token,
            config,
        })
    }

    pub fn exchange_authorization_code(
        config: &GoogleWorkspaceConfig,
        client_id: &str,
        client_secret: Option<&str>,
        code: &str,
        code_verifier: &str,
        redirect_uri: &str,
    ) -> Result<GoogleOAuthToken, GoogleWorkspaceError> {
        let endpoint = validate_endpoint_url(&config.oauth_token_url)?;
        let http = build_http_client()?;
        let mut params = vec![
            ("grant_type", "authorization_code"),
            ("client_id", client_id),
            ("code", code),
            ("code_verifier", code_verifier),
            ("redirect_uri", redirect_uri),
        ];
        if let Some(secret) = client_secret.filter(|s| !s.trim().is_empty()) {
            params.push(("client_secret", secret));
        }
        Self::post_token_form(&http, endpoint.as_str(), &params)
    }

    pub fn refresh_access_token(
        config: &GoogleWorkspaceConfig,
        client_id: &str,
        client_secret: Option<&str>,
        refresh_token: &str,
    ) -> Result<GoogleOAuthToken, GoogleWorkspaceError> {
        let endpoint = validate_endpoint_url(&config.oauth_token_url)?;
        let http = build_http_client()?;
        let mut params = vec![
            ("grant_type", "refresh_token"),
            ("client_id", client_id),
            ("refresh_token", refresh_token),
        ];
        if let Some(secret) = client_secret.filter(|s| !s.trim().is_empty()) {
            params.push(("client_secret", secret));
        }
        Self::post_token_form(&http, endpoint.as_str(), &params)
    }

    fn post_token_form(
        http: &Client,
        endpoint: &str,
        params: &[(&str, &str)],
    ) -> Result<GoogleOAuthToken, GoogleWorkspaceError> {
        let resp = http
            .post(endpoint)
            .form(params)
            .send()
            .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
        let status = resp.status().as_u16();
        let body = resp
            .text()
            .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(GoogleWorkspaceError::Api { status, body });
        }
        serde_json::from_str(&body).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))
    }

    fn request_json(
        &self,
        method: Method,
        url: &str,
        body: Option<&Value>,
    ) -> Result<Value, GoogleWorkspaceError> {
        let mut req = self
            .http
            .request(method, url)
            .bearer_auth(&self.access_token);
        if let Some(payload) = body {
            req = req.json(payload);
        }
        let resp = req
            .send()
            .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp
            .text()
            .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
        if !(200..300).contains(&status) {
            return Err(GoogleWorkspaceError::Api { status, body: text });
        }
        serde_json::from_str(&text).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))
    }

    pub fn gmail_list_messages(
        &self,
        query: Option<&str>,
        max_results: u32,
    ) -> Result<Value, GoogleWorkspaceError> {
        let mut url = Url::parse(&format!(
            "{}/gmail/v1/users/me/messages",
            self.config.gmail_base_url.trim_end_matches('/')
        ))
        .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("maxResults", &max_results.clamp(1, 100).to_string());
            if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
                pairs.append_pair("q", q);
            }
        }
        self.request_json(Method::GET, url.as_str(), None)
    }

    pub fn gmail_get_message(&self, message_id: &str) -> Result<Value, GoogleWorkspaceError> {
        let id = validate_resource_id(message_id, "message_id")?;
        let url = format!(
            "{}/gmail/v1/users/me/messages/{id}?format=full",
            self.config.gmail_base_url.trim_end_matches('/')
        );
        self.request_json(Method::GET, &url, None)
    }

    pub fn gmail_send_message(
        &self,
        to: &str,
        subject: &str,
        body: &str,
    ) -> Result<Value, GoogleWorkspaceError> {
        let clean_to = sanitize_header_value(to, "to")?;
        let clean_subject = sanitize_header_value(subject, "subject")?;
        let rfc2822 = format!(
            "To: {clean_to}\r\nSubject: {clean_subject}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}"
        );
        let raw = URL_SAFE_NO_PAD.encode(rfc2822.as_bytes());
        let url = format!(
            "{}/gmail/v1/users/me/messages/send",
            self.config.gmail_base_url.trim_end_matches('/')
        );
        self.request_json(Method::POST, &url, Some(&json!({ "raw": raw })))
    }

    pub fn calendar_list_events(
        &self,
        calendar_id: &str,
        time_min: Option<&str>,
        max_results: u32,
    ) -> Result<Value, GoogleWorkspaceError> {
        let cal_id = validate_resource_id(calendar_id, "calendar_id")?;
        let mut url = Url::parse(&format!(
            "{}/calendars/{cal_id}/events",
            self.config.calendar_base_url.trim_end_matches('/')
        ))
        .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("singleEvents", "true");
            pairs.append_pair("orderBy", "startTime");
            pairs.append_pair("maxResults", &max_results.clamp(1, 100).to_string());
            if let Some(t) = time_min.map(str::trim).filter(|t| !t.is_empty()) {
                pairs.append_pair("timeMin", t);
            }
        }
        self.request_json(Method::GET, url.as_str(), None)
    }

    pub fn calendar_create_event(
        &self,
        calendar_id: &str,
        summary: &str,
        start_iso: &str,
        end_iso: &str,
        description: Option<&str>,
    ) -> Result<Value, GoogleWorkspaceError> {
        let cal_id = validate_resource_id(calendar_id, "calendar_id")?;
        let clean_summary = sanitize_header_value(summary, "summary")?;
        let url = format!(
            "{}/calendars/{cal_id}/events",
            self.config.calendar_base_url.trim_end_matches('/')
        );
        let mut payload = json!({
            "summary": clean_summary,
            "start": { "dateTime": start_iso.trim() },
            "end": { "dateTime": end_iso.trim() },
        });
        if let Some(desc) = description.map(str::trim).filter(|d| !d.is_empty())
            && let Some(obj) = payload.as_object_mut()
        {
            obj.insert("description".to_string(), json!(desc));
        }
        self.request_json(Method::POST, &url, Some(&payload))
    }

    pub fn drive_search_files(
        &self,
        query: Option<&str>,
        page_size: u32,
    ) -> Result<Value, GoogleWorkspaceError> {
        let mut url = Url::parse(&format!(
            "{}/files",
            self.config.drive_base_url.trim_end_matches('/')
        ))
        .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("pageSize", &page_size.clamp(1, 100).to_string());
            pairs.append_pair("fields", "files(id,name,mimeType,modifiedTime,webViewLink)");
            if let Some(q) = query.map(str::trim).filter(|q| !q.is_empty()) {
                pairs.append_pair("q", q);
            }
        }
        self.request_json(Method::GET, url.as_str(), None)
    }

    pub fn docs_get_document(&self, document_id: &str) -> Result<Value, GoogleWorkspaceError> {
        let id = validate_resource_id(document_id, "document_id")?;
        let url = format!(
            "{}/documents/{id}",
            self.config.docs_base_url.trim_end_matches('/')
        );
        self.request_json(Method::GET, &url, None)
    }

    pub fn sheets_get_values(
        &self,
        spreadsheet_id: &str,
        range: &str,
    ) -> Result<Value, GoogleWorkspaceError> {
        let id = validate_resource_id(spreadsheet_id, "spreadsheet_id")?;
        let clean_range = range.trim();
        if clean_range.is_empty() {
            return Err(GoogleWorkspaceError::InvalidInput(
                "range must not be empty".to_string(),
            ));
        }
        let mut url = Url::parse(&format!(
            "{}/spreadsheets/{id}/values/{clean_range}",
            self.config.sheets_base_url.trim_end_matches('/')
        ))
        .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("valueRenderOption", "FORMATTED_VALUE");
        self.request_json(Method::GET, url.as_str(), None)
    }
}

/// Returns a ready-to-use MCP server configuration snippet for connecting an external
/// Google Workspace MCP server via Pandora's MCP runtime.
pub fn google_workspace_mcp_config_snippet() -> Value {
    json!({
        "mcp_servers": {
            "google-workspace": {
                "transport": "stdio",
                "command": "npx",
                "args": ["-y", "@modelcontextprotocol/server-gdrive"],
                "env": {
                    "GDRIVE_CREDENTIALS_PATH": "${HOME}/.pandora/google-credentials.json"
                }
            }
        },
        "native_oauth_command": "pandora connector authorize --provider google --client-id <GOOGLE_OAUTH_CLIENT_ID>",
        "env_token_var": "PANDORA_GOOGLE_ACCESS_TOKEN"
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    fn spawn_mock_http_server(
        expected_requests: usize,
        response_status: u16,
        response_body: &'static str,
    ) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            let mut captured = Vec::new();
            for _ in 0..expected_requests {
                let (mut stream, _) = listener.accept().unwrap();
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                captured.push(String::from_utf8_lossy(&buf[..n]).to_string());
                let resp = format!(
                    "HTTP/1.1 {response_status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{response_body}",
                    response_body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
            }
            captured
        });
        (format!("http://{addr}"), handle)
    }

    #[test]
    fn google_client_rejects_empty_token_and_non_loopback_http() {
        assert!(matches!(
            GoogleWorkspaceClient::new("   "),
            Err(GoogleWorkspaceError::MissingToken)
        ));
        let bad_cfg = GoogleWorkspaceConfig {
            gmail_base_url: "http://evil.example.com".to_string(),
            ..Default::default()
        };
        assert!(matches!(
            GoogleWorkspaceClient::with_config("ya29.test", bad_cfg),
            Err(GoogleWorkspaceError::InvalidUrl(_))
        ));
    }

    #[test]
    fn google_oauth_exchange_and_gmail_calendar_drive_docs_sheets_roundtrip() {
        let (base_url, handle) = spawn_mock_http_server(
            6,
            200,
            r#"{"access_token":"ya29.fresh","token_type":"Bearer","expires_in":3600,"items":[],"files":[]}"#,
        );
        let cfg = GoogleWorkspaceConfig {
            oauth_token_url: format!("{base_url}/token"),
            gmail_base_url: base_url.clone(),
            calendar_base_url: base_url.clone(),
            drive_base_url: base_url.clone(),
            docs_base_url: base_url.clone(),
            sheets_base_url: base_url,
        };

        let token = GoogleWorkspaceClient::exchange_authorization_code(
            &cfg,
            "client-123",
            None,
            "code-xyz",
            "verifier-abc",
            "http://127.0.0.1:8080/callback",
        )
        .unwrap();
        assert_eq!(token.access_token, "ya29.fresh");

        let client = GoogleWorkspaceClient::with_config(token.access_token, cfg).unwrap();
        client.gmail_list_messages(Some("is:unread"), 5).unwrap();
        client
            .gmail_send_message("alice@example.com\r\nBcc: evil@x.com", "Hi\nTest", "Body")
            .unwrap();
        client.calendar_list_events("primary", None, 10).unwrap();
        client
            .drive_search_files(Some("name contains 'spec'"), 5)
            .unwrap();
        client.sheets_get_values("sheet_1", "A1:B2").unwrap();

        let captured = handle.join().unwrap();
        assert_eq!(captured.len(), 6);
        assert!(captured[0].contains("POST /token"));
        assert!(captured[0].contains("code_verifier=verifier-abc"));
        assert!(captured[1].contains("GET /gmail/v1/users/me/messages"));
        assert!(
            captured[1]
                .to_ascii_lowercase()
                .contains("authorization: bearer ya29.fresh")
        );
        assert!(captured[2].contains("POST /gmail/v1/users/me/messages/send"));
        assert!(captured[3].contains("GET /calendars/primary/events"));
        assert!(captured[4].contains("GET /files"));
        assert!(captured[5].contains("GET /spreadsheets/sheet_1/values/A1:B2"));
    }

    #[test]
    fn google_client_rejects_path_traversal_ids() {
        let client = GoogleWorkspaceClient::new("ya29.test").unwrap();
        assert!(matches!(
            client.gmail_get_message("../other"),
            Err(GoogleWorkspaceError::InvalidInput(_))
        ));
        assert!(matches!(
            client.docs_get_document("doc/../../secret"),
            Err(GoogleWorkspaceError::InvalidInput(_))
        ));
    }
}
