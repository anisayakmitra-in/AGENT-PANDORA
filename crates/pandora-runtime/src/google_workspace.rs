use crate::ToolDefinition;
use crate::secret_vault::SecretVault;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use pandora_types::{Capability, Operation, TenantId, WorkspaceId};
use reqwest::Method;
use reqwest::blocking::{Client, Response};
use reqwest::redirect::Policy;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::fmt;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use url::Url;

const DEFAULT_TIMEOUT_SECS: u64 = 15;
const MAX_GOOGLE_RESPONSE_BYTES: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GoogleWorkspaceConfig {
    pub oauth_token_url: String,
    pub gmail_base_url: String,
    pub calendar_base_url: String,
    pub drive_base_url: String,
    pub docs_base_url: String,
    pub sheets_base_url: String,
    pub tasks_base_url: String,
    pub people_base_url: String,
    pub developer_knowledge_base_url: String,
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
            tasks_base_url: "https://tasks.googleapis.com/tasks/v1".to_string(),
            people_base_url: "https://people.googleapis.com/v1".to_string(),
            developer_knowledge_base_url: "https://developerknowledge.googleapis.com/v1"
                .to_string(),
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
        .redirect(Policy::none())
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .build()
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))
}

fn read_bounded_text(resp: Response) -> Result<String, GoogleWorkspaceError> {
    if resp
        .content_length()
        .is_some_and(|len| len > MAX_GOOGLE_RESPONSE_BYTES as u64)
    {
        return Err(GoogleWorkspaceError::Http(
            "response exceeds 4 MiB limit".to_string(),
        ));
    }
    let mut buf = Vec::new();
    let mut limited = resp.take((MAX_GOOGLE_RESPONSE_BYTES + 1) as u64);
    limited
        .read_to_end(&mut buf)
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    if buf.len() > MAX_GOOGLE_RESPONSE_BYTES {
        return Err(GoogleWorkspaceError::Http(
            "response exceeds 4 MiB limit".to_string(),
        ));
    }
    String::from_utf8(buf).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))
}

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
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
        validate_endpoint_url(&config.tasks_base_url)?;
        validate_endpoint_url(&config.people_base_url)?;
        validate_endpoint_url(&config.developer_knowledge_base_url)?;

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
        let body = read_bounded_text(resp)?;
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
        let text = read_bounded_text(resp)?;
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
            "{}/spreadsheets/{id}/values",
            self.config.sheets_base_url.trim_end_matches('/')
        ))
        .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
        url.path_segments_mut()
            .map_err(|_| GoogleWorkspaceError::InvalidUrl("cannot modify path".to_string()))?
            .push(clean_range);
        url.query_pairs_mut()
            .append_pair("valueRenderOption", "FORMATTED_VALUE");
        self.request_json(Method::GET, url.as_str(), None)
    }

    pub fn gmail_reply_message(
        &self,
        to: &str,
        subject: &str,
        body: &str,
        thread_id: &str,
        in_reply_to: Option<&str>,
    ) -> Result<Value, GoogleWorkspaceError> {
        let clean_to = sanitize_header_value(to, "to")?;
        let clean_subject = sanitize_header_value(subject, "subject")?;
        let clean_thread = validate_resource_id(thread_id, "thread_id")?;
        let mut rfc2822 = format!("To: {clean_to}\r\nSubject: {clean_subject}\r\n");
        if let Some(reply_id) = in_reply_to.map(str::trim).filter(|s| !s.is_empty()) {
            let clean_reply = sanitize_header_value(reply_id, "in_reply_to")?;
            rfc2822.push_str(&format!("In-Reply-To: {clean_reply}\r\n"));
        }
        rfc2822.push_str(&format!(
            "Content-Type: text/plain; charset=utf-8\r\n\r\n{body}"
        ));
        let raw = URL_SAFE_NO_PAD.encode(rfc2822.as_bytes());
        let url = format!(
            "{}/gmail/v1/users/me/messages/send",
            self.config.gmail_base_url.trim_end_matches('/')
        );
        self.request_json(
            Method::POST,
            &url,
            Some(&json!({ "raw": raw, "threadId": clean_thread })),
        )
    }

    pub fn gmail_create_draft(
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
            "{}/gmail/v1/users/me/drafts",
            self.config.gmail_base_url.trim_end_matches('/')
        );
        self.request_json(
            Method::POST,
            &url,
            Some(&json!({ "message": { "raw": raw } })),
        )
    }

    pub fn gmail_modify_labels(
        &self,
        message_id: &str,
        add_labels: &[String],
        remove_labels: &[String],
    ) -> Result<Value, GoogleWorkspaceError> {
        let id = validate_resource_id(message_id, "message_id")?;
        let url = format!(
            "{}/gmail/v1/users/me/messages/{id}/modify",
            self.config.gmail_base_url.trim_end_matches('/')
        );
        self.request_json(
            Method::POST,
            &url,
            Some(&json!({
                "addLabelIds": add_labels,
                "removeLabelIds": remove_labels,
            })),
        )
    }

    pub fn drive_create_file(
        &self,
        name: &str,
        mime_type: &str,
    ) -> Result<Value, GoogleWorkspaceError> {
        let clean_name = sanitize_header_value(name, "name")?;
        let clean_mime = sanitize_header_value(mime_type, "mime_type")?;
        let url = format!("{}/files", self.config.drive_base_url.trim_end_matches('/'));
        self.request_json(
            Method::POST,
            &url,
            Some(&json!({ "name": clean_name, "mimeType": clean_mime })),
        )
    }

    pub fn docs_append_text(
        &self,
        document_id: &str,
        text: &str,
    ) -> Result<Value, GoogleWorkspaceError> {
        let id = validate_resource_id(document_id, "document_id")?;
        if text.is_empty() {
            return Err(GoogleWorkspaceError::InvalidInput(
                "text must not be empty".to_string(),
            ));
        }
        let url = format!(
            "{}/documents/{id}:batchUpdate",
            self.config.docs_base_url.trim_end_matches('/')
        );
        self.request_json(
            Method::POST,
            &url,
            Some(&json!({
                "requests": [{
                    "insertText": {
                        "text": text,
                        "endOfSegmentLocation": {}
                    }
                }]
            })),
        )
    }

    pub fn sheets_append_values(
        &self,
        spreadsheet_id: &str,
        range: &str,
        values: Vec<Vec<Value>>,
    ) -> Result<Value, GoogleWorkspaceError> {
        let id = validate_resource_id(spreadsheet_id, "spreadsheet_id")?;
        let clean_range = range.trim();
        if clean_range.is_empty() {
            return Err(GoogleWorkspaceError::InvalidInput(
                "range must not be empty".to_string(),
            ));
        }
        let mut url = Url::parse(&format!(
            "{}/spreadsheets/{id}/values",
            self.config.sheets_base_url.trim_end_matches('/')
        ))
        .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
        url.path_segments_mut()
            .map_err(|_| GoogleWorkspaceError::InvalidUrl("cannot modify path".to_string()))?
            .push(&format!("{clean_range}:append"));
        url.query_pairs_mut()
            .append_pair("valueInputOption", "USER_ENTERED");
        self.request_json(
            Method::POST,
            url.as_str(),
            Some(&json!({ "values": values })),
        )
    }

    pub fn tasks_list(
        &self,
        tasklist_id: &str,
        max_results: u32,
    ) -> Result<Value, GoogleWorkspaceError> {
        let list_id = validate_resource_id(tasklist_id, "tasklist_id")?;
        let mut url = Url::parse(&format!(
            "{}/lists/{list_id}/tasks",
            self.config.tasks_base_url.trim_end_matches('/')
        ))
        .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("maxResults", &max_results.clamp(1, 100).to_string());
        self.request_json(Method::GET, url.as_str(), None)
    }

    pub fn tasks_create(
        &self,
        tasklist_id: &str,
        title: &str,
        notes: Option<&str>,
        due_iso: Option<&str>,
    ) -> Result<Value, GoogleWorkspaceError> {
        let list_id = validate_resource_id(tasklist_id, "tasklist_id")?;
        let clean_title = sanitize_header_value(title, "title")?;
        let url = format!(
            "{}/lists/{list_id}/tasks",
            self.config.tasks_base_url.trim_end_matches('/')
        );
        let mut payload = json!({ "title": clean_title });
        if let Some(obj) = payload.as_object_mut() {
            if let Some(n) = notes.map(str::trim).filter(|s| !s.is_empty()) {
                obj.insert("notes".to_string(), json!(n));
            }
            if let Some(d) = due_iso.map(str::trim).filter(|s| !s.is_empty()) {
                obj.insert("due".to_string(), json!(d));
            }
        }
        self.request_json(Method::POST, &url, Some(&payload))
    }

    pub fn contacts_search(
        &self,
        query: &str,
        page_size: u32,
    ) -> Result<Value, GoogleWorkspaceError> {
        let clean_query = sanitize_header_value(query, "query")?;
        let mut url = Url::parse(&format!(
            "{}/people:searchContacts",
            self.config.people_base_url.trim_end_matches('/')
        ))
        .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
        url.query_pairs_mut()
            .append_pair("query", &clean_query)
            .append_pair("pageSize", &page_size.clamp(1, 30).to_string())
            .append_pair("readMask", "names,emailAddresses");
        self.request_json(Method::GET, url.as_str(), None)
    }
}

/// Queries the Google Developer Knowledge REST API (`documents:searchDocumentChunks`) using
/// either an API key (`DEVELOPERKNOWLEDGE_API_KEY`) or an OAuth Bearer token.
pub fn search_developer_knowledge(
    config: &GoogleWorkspaceConfig,
    query: &str,
    api_key: Option<&str>,
    bearer_token: Option<&str>,
) -> Result<Value, GoogleWorkspaceError> {
    let clean_query = sanitize_header_value(query, "query")?;
    let base = validate_endpoint_url(&config.developer_knowledge_base_url)?;
    let mut url = Url::parse(&format!(
        "{}/documents:searchDocumentChunks",
        base.as_str().trim_end_matches('/')
    ))
    .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
    url.query_pairs_mut().append_pair("query", &clean_query);

    let env_key = std::env::var("DEVELOPERKNOWLEDGE_API_KEY").ok();
    let effective_key = api_key
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| env_key.as_deref().map(str::trim).filter(|s| !s.is_empty()));

    let http = build_http_client()?;
    let mut req = http.get(url.as_str());
    if let Some(key) = effective_key {
        req = req.header("x-goog-api-key", key);
    } else {
        let tok = bearer_token
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(GoogleWorkspaceError::MissingToken)?;
        req = req.bearer_auth(tok);
    }

    let resp = req
        .send()
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    let status = resp.status().as_u16();
    let text = read_bounded_text(resp)?;
    if !(200..300).contains(&status) {
        return Err(GoogleWorkspaceError::Api { status, body: text });
    }
    serde_json::from_str(&text).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))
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
        "native_oauth_command": "pandora google auth --client-id <GOOGLE_OAUTH_CLIENT_ID> --listen",
        "env_token_var": "PANDORA_GOOGLE_ACCESS_TOKEN"
    })
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct StoredGoogleToken {
    pub client_id: String,
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: Option<String>,
    #[serde(default)]
    pub expires_at: Option<u64>,
    #[serde(default = "default_token_type")]
    pub token_type: String,
    #[serde(default)]
    pub scope: Option<String>,
}

fn current_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn build_stored_token(client_id: &str, token: &GoogleOAuthToken) -> StoredGoogleToken {
    StoredGoogleToken {
        client_id: client_id.to_string(),
        access_token: token.access_token.clone(),
        refresh_token: token.refresh_token.clone(),
        expires_at: token
            .expires_in
            .map(|secs| current_epoch_secs().saturating_add(secs)),
        token_type: token.token_type.clone(),
        scope: token.scope.clone(),
    }
}

fn write_restricted_file(path: &Path, content: &str) -> Result<(), GoogleWorkspaceError> {
    fs::write(path, content).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn refresh_stored_token_if_needed(
    stored: &mut StoredGoogleToken,
    config: &GoogleWorkspaceConfig,
    client_secret: Option<&str>,
) -> Result<bool, GoogleWorkspaceError> {
    let now = current_epoch_secs();
    if !stored
        .expires_at
        .is_some_and(|exp| now.saturating_add(60) >= exp)
    {
        return Ok(false);
    }
    let refresh_tok = stored
        .refresh_token
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or(GoogleWorkspaceError::MissingToken)?;
    let env_secret = std::env::var("PANDORA_GOOGLE_CLIENT_SECRET").ok();
    let effective_secret = client_secret.or(env_secret.as_deref());
    let refreshed = GoogleWorkspaceClient::refresh_access_token(
        config,
        &stored.client_id,
        effective_secret,
        refresh_tok,
    )?;
    stored.access_token = refreshed.access_token;
    stored.expires_at = refreshed.expires_in.map(|secs| now.saturating_add(secs));
    if refreshed.refresh_token.is_some() {
        stored.refresh_token = refreshed.refresh_token;
    }
    Ok(true)
}

pub fn save_google_token(
    path: &Path,
    client_id: &str,
    token: &GoogleOAuthToken,
) -> Result<StoredGoogleToken, GoogleWorkspaceError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    }
    let stored = build_stored_token(client_id, token);
    let encoded = serde_json::to_string_pretty(&stored)
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    write_restricted_file(path, &encoded)?;
    Ok(stored)
}

pub fn load_or_refresh_google_token(
    path: &Path,
    config: &GoogleWorkspaceConfig,
    client_secret: Option<&str>,
) -> Result<String, GoogleWorkspaceError> {
    let raw = fs::read_to_string(path).map_err(|_| GoogleWorkspaceError::MissingToken)?;
    let mut stored: StoredGoogleToken =
        serde_json::from_str(&raw).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    if refresh_stored_token_if_needed(&mut stored, config, client_secret)? {
        let encoded = serde_json::to_string_pretty(&stored)
            .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
        write_restricted_file(path, &encoded)?;
    }
    Ok(stored.access_token)
}

const VAULT_GOOGLE_SECRET_NAME: &str = "GOOGLE_OAUTH_TOKEN";

fn open_google_vault(
    data_dir: &Path,
    passphrase: &str,
) -> Result<SecretVault, GoogleWorkspaceError> {
    let tenant = TenantId::new("default").map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    let workspace =
        WorkspaceId::new("default").map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    SecretVault::open(data_dir, tenant, workspace, passphrase)
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))
}

pub fn save_google_token_vault(
    data_dir: &Path,
    passphrase: &str,
    client_id: &str,
    token: &GoogleOAuthToken,
) -> Result<StoredGoogleToken, GoogleWorkspaceError> {
    let now = current_epoch_secs();
    let stored = build_stored_token(client_id, token);
    let encoded =
        serde_json::to_string(&stored).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    let mut vault = open_google_vault(data_dir, passphrase)?;
    vault
        .put(VAULT_GOOGLE_SECRET_NAME, encoded, now)
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    Ok(stored)
}

pub fn load_or_refresh_google_token_vault(
    data_dir: &Path,
    passphrase: &str,
    config: &GoogleWorkspaceConfig,
    client_secret: Option<&str>,
) -> Result<String, GoogleWorkspaceError> {
    let mut vault = open_google_vault(data_dir, passphrase)?;
    let secret = vault
        .get(VAULT_GOOGLE_SECRET_NAME)
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?
        .ok_or(GoogleWorkspaceError::MissingToken)?;
    let mut stored: StoredGoogleToken = serde_json::from_str(secret.expose())
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    if refresh_stored_token_if_needed(&mut stored, config, client_secret)? {
        let now = current_epoch_secs();
        let encoded = serde_json::to_string(&stored)
            .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
        vault
            .put(VAULT_GOOGLE_SECRET_NAME, encoded, now)
            .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    }
    Ok(stored.access_token)
}

pub fn resolve_google_access_token_with_vault(
    explicit_token: Option<&str>,
    token_store_path: Option<&Path>,
    vault_data_dir: Option<&Path>,
    vault_passphrase: Option<&str>,
    config: &GoogleWorkspaceConfig,
) -> Result<String, GoogleWorkspaceError> {
    if let Some(tok) = explicit_token.map(str::trim).filter(|t| !t.is_empty()) {
        return Ok(tok.to_string());
    }
    if let Ok(tok) = std::env::var("PANDORA_GOOGLE_ACCESS_TOKEN") {
        let trimmed = tok.trim();
        if !trimmed.is_empty() {
            return Ok(trimmed.to_string());
        }
    }
    if let (Some(data_dir), Some(pass)) = (
        vault_data_dir,
        vault_passphrase.map(str::trim).filter(|p| !p.is_empty()),
    ) && let Ok(tok) = load_or_refresh_google_token_vault(data_dir, pass, config, None)
    {
        return Ok(tok);
    }
    if let Some(path) = token_store_path
        && path.exists()
    {
        return load_or_refresh_google_token(path, config, None);
    }
    Err(GoogleWorkspaceError::MissingToken)
}

pub fn resolve_google_access_token(
    explicit_token: Option<&str>,
    token_store_path: Option<&Path>,
    config: &GoogleWorkspaceConfig,
) -> Result<String, GoogleWorkspaceError> {
    let vault_dir = token_store_path.and_then(|p| p.parent());
    let env_pass = std::env::var("PANDORA_GOOGLE_VAULT_PASSPHRASE")
        .ok()
        .or_else(|| std::env::var("PANDORA_MASTER_KEY").ok());
    resolve_google_access_token_with_vault(
        explicit_token,
        token_store_path,
        vault_dir,
        env_pass.as_deref(),
        config,
    )
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct GoogleTokenStatus {
    pub connected: bool,
    pub source: Option<String>,
    pub client_id: Option<String>,
    pub has_refresh_token: bool,
    pub expires_at: Option<u64>,
    pub expired: bool,
    pub scope: Option<String>,
}

pub fn google_token_status(
    token_store_path: Option<&Path>,
    vault_data_dir: Option<&Path>,
    vault_passphrase: Option<&str>,
) -> GoogleTokenStatus {
    let now = current_epoch_secs();
    let from_stored = |stored: StoredGoogleToken, src: &str| GoogleTokenStatus {
        connected: true,
        source: Some(src.to_string()),
        client_id: Some(stored.client_id),
        has_refresh_token: stored
            .refresh_token
            .as_deref()
            .is_some_and(|r| !r.trim().is_empty()),
        expires_at: stored.expires_at,
        expired: stored.expires_at.is_some_and(|exp| now >= exp),
        scope: stored.scope,
    };

    if let (Some(data_dir), Some(pass)) = (
        vault_data_dir,
        vault_passphrase.map(str::trim).filter(|p| !p.is_empty()),
    ) && let Ok(vault) = open_google_vault(data_dir, pass)
        && let Ok(Some(secret)) = vault.get(VAULT_GOOGLE_SECRET_NAME)
        && let Ok(stored) = serde_json::from_str::<StoredGoogleToken>(secret.expose())
    {
        return from_stored(stored, "secret_vault");
    }
    if let Some(path) = token_store_path
        && path.exists()
        && let Ok(raw) = fs::read_to_string(path)
        && let Ok(stored) = serde_json::from_str::<StoredGoogleToken>(&raw)
    {
        return from_stored(stored, "token_file");
    }
    GoogleTokenStatus {
        connected: false,
        source: None,
        client_id: None,
        has_refresh_token: false,
        expires_at: None,
        expired: false,
        scope: None,
    }
}

pub fn revoke_google_token(
    token_store_path: Option<&Path>,
    vault_data_dir: Option<&Path>,
    vault_passphrase: Option<&str>,
) -> Result<bool, GoogleWorkspaceError> {
    let mut removed = false;
    if let (Some(data_dir), Some(pass)) = (
        vault_data_dir,
        vault_passphrase.map(str::trim).filter(|p| !p.is_empty()),
    ) && let Ok(mut vault) = open_google_vault(data_dir, pass)
        && vault
            .remove(VAULT_GOOGLE_SECRET_NAME)
            .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?
    {
        removed = true;
    }
    if let Some(path) = token_store_path
        && path.exists()
    {
        fs::remove_file(path).map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
        removed = true;
    }
    Ok(removed)
}

/// Binds a local loopback listener for capturing an OAuth2 authorization code callback.
pub fn bind_loopback_callback_listener(
    redirect_uri: &str,
) -> Result<TcpListener, GoogleWorkspaceError> {
    let url =
        Url::parse(redirect_uri).map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
    let host = url.host_str().unwrap_or("");
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err(GoogleWorkspaceError::InvalidUrl(format!(
            "loopback OAuth listener requires 127.0.0.1 or localhost redirect_uri, got '{host}'"
        )));
    }
    let port = url.port_or_known_default().unwrap_or(8080);
    let bind_host = if host == "localhost" {
        "127.0.0.1"
    } else {
        host
    };
    let listener = TcpListener::bind(format!("{bind_host}:{port}"))
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    listener
        .set_nonblocking(true)
        .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
    Ok(listener)
}

/// Waits up to `timeout` for a single OAuth2 redirect request on `listener`, validates `expected_state`,
/// and returns the authorization `code`.
pub fn accept_loopback_oauth_callback(
    listener: &TcpListener,
    expected_state: &str,
    timeout: Duration,
) -> Result<String, GoogleWorkspaceError> {
    let deadline = Instant::now() + timeout;
    loop {
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let n = stream
                    .read(&mut buf)
                    .map_err(|e| GoogleWorkspaceError::Http(e.to_string()))?;
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let parsed = Url::parse(&format!("http://127.0.0.1{path}"))
                    .map_err(|e| GoogleWorkspaceError::InvalidUrl(e.to_string()))?;
                let mut code = None;
                let mut state = None;
                let mut oauth_error = None;
                for (k, v) in parsed.query_pairs() {
                    match k.as_ref() {
                        "code" => code = Some(v.into_owned()),
                        "state" => state = Some(v.into_owned()),
                        "error" => oauth_error = Some(v.into_owned()),
                        _ => {}
                    }
                }
                if parsed.path() == "/favicon.ico" {
                    let _ = stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    continue;
                }
                if let Some(err) = oauth_error {
                    let safe_err = escape_html(&err);
                    let body = format!(
                        "<html><body><h3>Google authorization failed: {safe_err}</h3></body></html>"
                    );
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return Err(GoogleWorkspaceError::Api {
                        status: 400,
                        body: err,
                    });
                }
                if state.as_deref() != Some(expected_state) {
                    let body = "<html><body><h3>OAuth state mismatch.</h3></body></html>";
                    let resp = format!(
                        "HTTP/1.1 400 Bad Request\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    let _ = stream.write_all(resp.as_bytes());
                    return Err(GoogleWorkspaceError::InvalidInput(
                        "OAuth state mismatch".to_string(),
                    ));
                }
                let auth_code = code.filter(|c| !c.trim().is_empty()).ok_or_else(|| {
                    GoogleWorkspaceError::InvalidInput("missing authorization code".to_string())
                })?;
                let body = "<html><body><h3>Pandora connected to Google Workspace. You can close this tab.</h3></body></html>";
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes());
                let _ = stream.flush();
                return Ok(auth_code);
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if Instant::now() >= deadline {
                    return Err(GoogleWorkspaceError::Http(
                        "timed out waiting for Google OAuth loopback callback".to_string(),
                    ));
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(e) => return Err(GoogleWorkspaceError::Http(e.to_string())),
        }
    }
}

pub fn google_workspace_tool_definitions() -> Vec<ToolDefinition> {
    let specs: &[(&str, &str, Value, Operation)] = &[
        (
            "google.gmail.list",
            "List Gmail messages matching an optional search query",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "max_results": {"type": "integer", "minimum": 1, "maximum": 100}
                },
                "additionalProperties": false
            }),
            Operation::Read,
        ),
        (
            "google.gmail.read",
            "Read a Gmail message by message ID",
            json!({
                "type": "object",
                "required": ["message_id"],
                "properties": {"message_id": {"type": "string"}},
                "additionalProperties": false
            }),
            Operation::Read,
        ),
        (
            "google.gmail.send",
            "Send an email via Gmail",
            json!({
                "type": "object",
                "required": ["to", "subject", "body"],
                "properties": {
                    "to": {"type": "string"},
                    "subject": {"type": "string"},
                    "body": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.calendar.list",
            "List upcoming Google Calendar events",
            json!({
                "type": "object",
                "properties": {
                    "calendar_id": {"type": "string"},
                    "time_min": {"type": "string"},
                    "max_results": {"type": "integer", "minimum": 1, "maximum": 100}
                },
                "additionalProperties": false
            }),
            Operation::Read,
        ),
        (
            "google.calendar.create",
            "Create a Google Calendar event",
            json!({
                "type": "object",
                "required": ["summary", "start_iso", "end_iso"],
                "properties": {
                    "calendar_id": {"type": "string"},
                    "summary": {"type": "string"},
                    "start_iso": {"type": "string"},
                    "end_iso": {"type": "string"},
                    "description": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.drive.search",
            "Search Google Drive files",
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string"},
                    "page_size": {"type": "integer", "minimum": 1, "maximum": 100}
                },
                "additionalProperties": false
            }),
            Operation::Read,
        ),
        (
            "google.docs.read",
            "Read a Google Docs document by document ID",
            json!({
                "type": "object",
                "required": ["document_id"],
                "properties": {"document_id": {"type": "string"}},
                "additionalProperties": false
            }),
            Operation::Read,
        ),
        (
            "google.sheets.read",
            "Read values from a Google Sheets range",
            json!({
                "type": "object",
                "required": ["spreadsheet_id", "range"],
                "properties": {
                    "spreadsheet_id": {"type": "string"},
                    "range": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Read,
        ),
        (
            "google.gmail.reply",
            "Reply to a Gmail thread",
            json!({
                "type": "object",
                "required": ["to", "subject", "body", "thread_id"],
                "properties": {
                    "to": {"type": "string"},
                    "subject": {"type": "string"},
                    "body": {"type": "string"},
                    "thread_id": {"type": "string"},
                    "in_reply_to": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.gmail.draft",
            "Create a Gmail draft message",
            json!({
                "type": "object",
                "required": ["to", "subject", "body"],
                "properties": {
                    "to": {"type": "string"},
                    "subject": {"type": "string"},
                    "body": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.gmail.modify_labels",
            "Add or remove Gmail labels on a message (e.g. archive by removing INBOX)",
            json!({
                "type": "object",
                "required": ["message_id"],
                "properties": {
                    "message_id": {"type": "string"},
                    "add_labels": {"type": "array", "items": {"type": "string"}},
                    "remove_labels": {"type": "array", "items": {"type": "string"}}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.drive.create",
            "Create a Google Drive file or folder metadata entry",
            json!({
                "type": "object",
                "required": ["name", "mime_type"],
                "properties": {
                    "name": {"type": "string"},
                    "mime_type": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.docs.append",
            "Append text to the end of a Google Docs document",
            json!({
                "type": "object",
                "required": ["document_id", "text"],
                "properties": {
                    "document_id": {"type": "string"},
                    "text": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.sheets.append",
            "Append rows to a Google Sheets range",
            json!({
                "type": "object",
                "required": ["spreadsheet_id", "range", "values"],
                "properties": {
                    "spreadsheet_id": {"type": "string"},
                    "range": {"type": "string"},
                    "values": {"type": "array", "items": {"type": "array"}}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.tasks.list",
            "List tasks from a Google Tasks list",
            json!({
                "type": "object",
                "properties": {
                    "tasklist_id": {"type": "string"},
                    "max_results": {"type": "integer", "minimum": 1, "maximum": 100}
                },
                "additionalProperties": false
            }),
            Operation::Read,
        ),
        (
            "google.tasks.create",
            "Create a task in Google Tasks",
            json!({
                "type": "object",
                "required": ["title"],
                "properties": {
                    "tasklist_id": {"type": "string"},
                    "title": {"type": "string"},
                    "notes": {"type": "string"},
                    "due_iso": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Write,
        ),
        (
            "google.contacts.search",
            "Search Google Contacts by name or email",
            json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": {"type": "string"},
                    "page_size": {"type": "integer", "minimum": 1, "maximum": 30}
                },
                "additionalProperties": false
            }),
            Operation::Read,
        ),
        (
            "google.knowledge.search",
            "Search official Google Developer Knowledge documentation",
            json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": {"type": "string"},
                    "api_key": {"type": "string"}
                },
                "additionalProperties": false
            }),
            Operation::Read,
        ),
    ];

    specs
        .iter()
        .map(|(id, desc, schema, op)| {
            ToolDefinition::new(
                *id,
                "1.0.0",
                *desc,
                schema.clone(),
                Capability::NetworkConnect,
                *op,
            )
            .expect("built-in Google Workspace tool schema is valid")
        })
        .collect()
}

pub fn handle_google_workspace_tool_action(
    tool_name: &str,
    arguments: &Value,
    config: &GoogleWorkspaceConfig,
    explicit_token: Option<&str>,
    token_store_path: Option<&Path>,
) -> Result<Value, GoogleWorkspaceError> {
    let str_arg = |key: &str| {
        arguments
            .get(key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
    };
    let req_str = |key: &str| {
        str_arg(key)
            .ok_or_else(|| GoogleWorkspaceError::InvalidInput(format!("missing required '{key}'")))
    };

    if tool_name == "google.knowledge.search" {
        let bearer = resolve_google_access_token(explicit_token, token_store_path, config).ok();
        return search_developer_knowledge(
            config,
            req_str("query")?,
            str_arg("api_key"),
            bearer.as_deref(),
        );
    }

    let token = resolve_google_access_token(explicit_token, token_store_path, config)?;
    let client = GoogleWorkspaceClient::with_config(token, config.clone())?;

    match tool_name {
        "google.gmail.list" => {
            let max = arguments
                .get("max_results")
                .and_then(|v| v.as_u64())
                .unwrap_or(10) as u32;
            client.gmail_list_messages(str_arg("query"), max)
        }
        "google.gmail.read" => client.gmail_get_message(req_str("message_id")?),
        "google.gmail.send" => {
            client.gmail_send_message(req_str("to")?, req_str("subject")?, req_str("body")?)
        }
        "google.calendar.list" => {
            let cal_id = str_arg("calendar_id").unwrap_or("primary");
            let max = arguments
                .get("max_results")
                .and_then(|v| v.as_u64())
                .unwrap_or(10) as u32;
            client.calendar_list_events(cal_id, str_arg("time_min"), max)
        }
        "google.calendar.create" => {
            let cal_id = str_arg("calendar_id").unwrap_or("primary");
            client.calendar_create_event(
                cal_id,
                req_str("summary")?,
                req_str("start_iso")?,
                req_str("end_iso")?,
                str_arg("description"),
            )
        }
        "google.drive.search" => {
            let page_size = arguments
                .get("page_size")
                .and_then(|v| v.as_u64())
                .unwrap_or(10) as u32;
            client.drive_search_files(str_arg("query"), page_size)
        }
        "google.docs.read" => client.docs_get_document(req_str("document_id")?),
        "google.sheets.read" => {
            client.sheets_get_values(req_str("spreadsheet_id")?, req_str("range")?)
        }
        "google.gmail.reply" => client.gmail_reply_message(
            req_str("to")?,
            req_str("subject")?,
            req_str("body")?,
            req_str("thread_id")?,
            str_arg("in_reply_to"),
        ),
        "google.gmail.draft" => {
            client.gmail_create_draft(req_str("to")?, req_str("subject")?, req_str("body")?)
        }
        "google.gmail.modify_labels" => {
            let str_vec = |key: &str| -> Vec<String> {
                arguments
                    .get(key)
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|v| v.as_str().map(|s| s.trim().to_string()))
                            .filter(|s| !s.is_empty())
                            .collect()
                    })
                    .unwrap_or_default()
            };
            client.gmail_modify_labels(
                req_str("message_id")?,
                &str_vec("add_labels"),
                &str_vec("remove_labels"),
            )
        }
        "google.drive.create" => client.drive_create_file(req_str("name")?, req_str("mime_type")?),
        "google.docs.append" => client.docs_append_text(req_str("document_id")?, req_str("text")?),
        "google.sheets.append" => {
            let rows: Vec<Vec<Value>> = arguments
                .get("values")
                .and_then(|v| v.as_array())
                .map(|arr| {
                    arr.iter()
                        .filter_map(|row| row.as_array().cloned())
                        .collect()
                })
                .ok_or_else(|| {
                    GoogleWorkspaceError::InvalidInput("missing required 'values'".to_string())
                })?;
            client.sheets_append_values(req_str("spreadsheet_id")?, req_str("range")?, rows)
        }
        "google.tasks.list" => {
            let list_id = str_arg("tasklist_id").unwrap_or("@default");
            let max = arguments
                .get("max_results")
                .and_then(|v| v.as_u64())
                .unwrap_or(20) as u32;
            client.tasks_list(list_id, max)
        }
        "google.tasks.create" => {
            let list_id = str_arg("tasklist_id").unwrap_or("@default");
            client.tasks_create(
                list_id,
                req_str("title")?,
                str_arg("notes"),
                str_arg("due_iso"),
            )
        }
        "google.contacts.search" => {
            let page_size = arguments
                .get("page_size")
                .and_then(|v| v.as_u64())
                .unwrap_or(10) as u32;
            client.contacts_search(req_str("query")?, page_size)
        }
        other => Err(GoogleWorkspaceError::InvalidInput(format!(
            "unknown Google Workspace tool '{other}'"
        ))),
    }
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
            ..Default::default()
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

    #[test]
    fn google_loopback_callback_captures_code_and_rejects_state_mismatch() {
        let listener = bind_loopback_callback_listener("http://127.0.0.1:0/callback").unwrap();
        let port = listener.local_addr().unwrap().port();
        let client_handle = thread::spawn(move || {
            let mut stream = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
            stream
                .write_all(b"GET /callback?code=auth_code_ok&state=expected_state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
                .unwrap();
        });
        let code =
            accept_loopback_oauth_callback(&listener, "expected_state", Duration::from_secs(2))
                .unwrap();
        assert_eq!(code, "auth_code_ok");
        client_handle.join().unwrap();

        let bad_handle = thread::spawn(move || {
            let mut stream = std::net::TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();
            stream
                .write_all(
                    b"GET /callback?code=x&state=wrong_state HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n",
                )
                .unwrap();
        });
        let err =
            accept_loopback_oauth_callback(&listener, "expected_state", Duration::from_secs(2));
        assert!(matches!(err, Err(GoogleWorkspaceError::InvalidInput(_))));
        bad_handle.join().unwrap();
    }

    #[test]
    fn google_token_auto_refresh_and_tool_dispatch_roundtrip() {
        let (base_url, handle) = spawn_mock_http_server(
            3,
            200,
            r#"{"access_token":"ya29.refreshed","expires_in":3600,"token_type":"Bearer","messages":[],"items":[]}"#,
        );
        let cfg = GoogleWorkspaceConfig {
            oauth_token_url: format!("{base_url}/token"),
            gmail_base_url: base_url.clone(),
            calendar_base_url: base_url.clone(),
            drive_base_url: base_url.clone(),
            docs_base_url: base_url.clone(),
            sheets_base_url: base_url,
            ..Default::default()
        };

        let dir = crate::test_support::new_temp_dir("google_refresh_test").unwrap();
        let token_path = dir.join("google-token.json");
        let expired = GoogleOAuthToken {
            access_token: "ya29.expired".to_string(),
            refresh_token: Some("1//refresh-xyz".to_string()),
            expires_in: Some(0),
            token_type: "Bearer".to_string(),
            scope: None,
        };
        save_google_token(&token_path, "client-123", &expired).unwrap();

        let res1 = handle_google_workspace_tool_action(
            "google.gmail.list",
            &json!({"query": "is:unread", "max_results": 5}),
            &cfg,
            None,
            Some(&token_path),
        )
        .unwrap();
        assert!(res1.get("messages").is_some());

        let res2 = handle_google_workspace_tool_action(
            "google.calendar.list",
            &json!({"calendar_id": "primary"}),
            &cfg,
            Some("ya29.explicit"),
            None,
        )
        .unwrap();
        assert!(res2.get("items").is_some());

        let captured = handle.join().unwrap();
        assert_eq!(captured.len(), 3);
        assert!(captured[0].contains("POST /token"));
        assert!(captured[0].contains("refresh_token=1%2F%2Frefresh-xyz"));
        assert!(
            captured[1]
                .to_ascii_lowercase()
                .contains("authorization: bearer ya29.refreshed")
        );
        assert!(
            captured[2]
                .to_ascii_lowercase()
                .contains("authorization: bearer ya29.explicit")
        );
    }

    #[test]
    fn google_extended_workspace_and_developer_knowledge_roundtrip() {
        let (base_url, handle) =
            spawn_mock_http_server(10, 200, r#"{"id":"ok","results":[],"items":[]}"#);
        let cfg = GoogleWorkspaceConfig {
            oauth_token_url: format!("{base_url}/token"),
            gmail_base_url: base_url.clone(),
            calendar_base_url: base_url.clone(),
            drive_base_url: base_url.clone(),
            docs_base_url: base_url.clone(),
            sheets_base_url: base_url.clone(),
            tasks_base_url: base_url.clone(),
            people_base_url: base_url.clone(),
            developer_knowledge_base_url: base_url,
        };

        handle_google_workspace_tool_action(
            "google.gmail.reply",
            &json!({"to":"a@b.com","subject":"Re: Hi","body":"Ok","thread_id":"thr_1"}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.gmail.draft",
            &json!({"to":"a@b.com","subject":"Draft","body":"Hello"}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.gmail.modify_labels",
            &json!({"message_id":"msg_1","remove_labels":["INBOX"]}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.drive.create",
            &json!({"name":"Spec","mime_type":"application/vnd.google-apps.document"}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.docs.append",
            &json!({"document_id":"doc_1","text":"\nHello"}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.sheets.append",
            &json!({"spreadsheet_id":"sh_1","range":"A1:B1","values":[["x",1]]}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.tasks.list",
            &json!({}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.tasks.create",
            &json!({"title":"Ship Pandora"}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.contacts.search",
            &json!({"query":"Alice"}),
            &cfg,
            Some("ya29.test"),
            None,
        )
        .unwrap();
        handle_google_workspace_tool_action(
            "google.knowledge.search",
            &json!({"query":"cloud run deploy","api_key":"dev_key_123"}),
            &cfg,
            None,
            None,
        )
        .unwrap();

        let captured = handle.join().unwrap();
        assert_eq!(captured.len(), 10);
        assert!(captured[0].contains("POST /gmail/v1/users/me/messages/send"));
        assert!(captured[1].contains("POST /gmail/v1/users/me/drafts"));
        assert!(captured[2].contains("POST /gmail/v1/users/me/messages/msg_1/modify"));
        assert!(captured[3].contains("POST /files"));
        assert!(captured[4].contains("POST /documents/doc_1:batchUpdate"));
        assert!(captured[5].contains("POST /spreadsheets/sh_1/values/A1:B1:append"));
        assert!(captured[6].contains("GET /lists/@default/tasks"));
        assert!(captured[7].contains("POST /lists/@default/tasks"));
        assert!(captured[8].contains("GET /people:searchContacts"));
        assert!(captured[9].contains("GET /documents:searchDocumentChunks"));
        assert!(
            captured[9]
                .to_ascii_lowercase()
                .contains("x-goog-api-key: dev_key_123")
        );
    }

    #[test]
    fn google_secret_vault_save_and_auto_refresh() {
        let (base_url, handle) = spawn_mock_http_server(
            1,
            200,
            r#"{"access_token":"ya29.vault_fresh","expires_in":3600,"token_type":"Bearer"}"#,
        );
        let cfg = GoogleWorkspaceConfig {
            oauth_token_url: format!("{base_url}/token"),
            ..Default::default()
        };
        let data_dir = crate::test_support::new_temp_dir("google_vault_test").unwrap();
        let passphrase = "super-secret-pandora-passphrase";
        let expired = GoogleOAuthToken {
            access_token: "ya29.old".to_string(),
            refresh_token: Some("1//vault-refresh".to_string()),
            expires_in: Some(0),
            token_type: "Bearer".to_string(),
            scope: None,
        };
        save_google_token_vault(&data_dir, passphrase, "client-v", &expired).unwrap();
        let fresh = load_or_refresh_google_token_vault(&data_dir, passphrase, &cfg, None).unwrap();
        assert_eq!(fresh, "ya29.vault_fresh");
        let resolved = resolve_google_access_token_with_vault(
            None,
            None,
            Some(&data_dir),
            Some(passphrase),
            &cfg,
        )
        .unwrap();
        assert_eq!(resolved, "ya29.vault_fresh");
        let captured = handle.join().unwrap();
        assert_eq!(captured.len(), 1);
        assert!(captured[0].contains("refresh_token=1%2F%2Fvault-refresh"));
    }

    #[test]
    fn google_token_status_and_revoke_lifecycle() {
        let dir = crate::test_support::new_temp_dir("google_status_revoke").unwrap();
        let token_path = dir.join("google-token.json");
        assert!(!google_token_status(Some(&token_path), None, None).connected);

        let tok = GoogleOAuthToken {
            access_token: "ya29.active".to_string(),
            refresh_token: Some("1//ref".to_string()),
            expires_in: Some(3600),
            token_type: "Bearer".to_string(),
            scope: Some("gmail.readonly".to_string()),
        };
        save_google_token(&token_path, "client-status", &tok).unwrap();
        let st = google_token_status(Some(&token_path), None, None);
        assert!(st.connected);
        assert_eq!(st.source.as_deref(), Some("token_file"));
        assert_eq!(st.client_id.as_deref(), Some("client-status"));
        assert!(st.has_refresh_token);
        assert!(!st.expired);

        assert!(revoke_google_token(Some(&token_path), None, None).unwrap());
        assert!(!google_token_status(Some(&token_path), None, None).connected);
    }
}
