use serde::{Deserialize, Serialize};

/// Supported SaaS tool connector providers.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ConnectorProvider {
    GitHub,
    Linear,
    Notion,
    Asana,
    Google,
    Slack,
    Teams,
    Discord,
    Telegram,
    Custom,
}

impl ConnectorProvider {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::GitHub => "github",
            Self::Linear => "linear",
            Self::Notion => "notion",
            Self::Asana => "asana",
            Self::Google => "google",
            Self::Slack => "slack",
            Self::Teams => "teams",
            Self::Discord => "discord",
            Self::Telegram => "telegram",
            Self::Custom => "custom",
        }
    }

    pub fn default_auth_endpoint(&self) -> &'static str {
        match self {
            Self::GitHub => "https://github.com/login/oauth/authorize",
            Self::Linear => "https://linear.app/oauth/authorize",
            Self::Notion => "https://api.notion.com/v1/oauth/authorize",
            Self::Asana => "https://app.asana.com/-/oauth_authorize",
            Self::Google => "https://accounts.google.com/o/oauth2/v2/auth",
            Self::Slack => "https://slack.com/oauth/v2/authorize",
            Self::Teams => "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
            Self::Discord => "https://discord.com/oauth2/authorize",
            Self::Telegram => "https://oauth.telegram.org/auth",
            Self::Custom => "https://oauth.example.com/authorize",
        }
    }

    pub fn default_token_endpoint(&self) -> Option<&'static str> {
        match self {
            Self::Google => Some("https://oauth2.googleapis.com/token"),
            Self::Slack => Some("https://slack.com/api/oauth.v2.access"),
            Self::Teams => Some("https://login.microsoftonline.com/common/oauth2/v2.0/token"),
            Self::Discord => Some("https://discord.com/api/oauth2/token"),
            _ => None,
        }
    }

    pub fn default_google_scopes() -> &'static [&'static str] {
        &[
            "https://www.googleapis.com/auth/gmail.readonly",
            "https://www.googleapis.com/auth/calendar.readonly",
            "https://www.googleapis.com/auth/drive.readonly",
            "https://www.googleapis.com/auth/documents.readonly",
            "https://www.googleapis.com/auth/spreadsheets.readonly",
        ]
    }
}

impl std::str::FromStr for ConnectorProvider {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.to_lowercase().as_str() {
            "github" => Ok(Self::GitHub),
            "linear" => Ok(Self::Linear),
            "notion" => Ok(Self::Notion),
            "asana" => Ok(Self::Asana),
            "google" => Ok(Self::Google),
            "slack" => Ok(Self::Slack),
            "teams" => Ok(Self::Teams),
            "discord" => Ok(Self::Discord),
            "telegram" => Ok(Self::Telegram),
            "custom" => Ok(Self::Custom),
            _ => Err(()),
        }
    }
}

/// Standards-compliant OAuth 2.1 Proof Key for Code Exchange (PKCE) challenge.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct PkceChallenge {
    pub code_verifier: String,
    pub code_challenge: String,
    pub code_challenge_method: String,
    pub state: String,
}

/// Active PKCE authorization session awaiting browser authorization and loopback code exchange.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConnectorSession {
    pub session_id: String,
    pub provider: ConnectorProvider,
    pub client_id: String,
    pub authorization_url: String,
    pub pkce: PkceChallenge,
    pub redirect_uri: String,
    pub scopes: Vec<String>,
    pub created_at: u64,
    pub expires_at: u64,
}

/// Authorized connector credential record. The raw token is stored in the encrypted vault.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ConnectorTokenRecord {
    pub connector_id: String,
    pub provider: ConnectorProvider,
    pub token_masked: String,
    pub token_type: String,
    pub scopes: Vec<String>,
    pub secret_key_id: String,
    pub created_at: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<u64>,
}
