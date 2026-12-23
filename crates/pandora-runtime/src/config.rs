use crate::mcp::{McpProtocolMode, McpStdioConfig};
use pandora_provider::ProviderProtocol;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use url::Url;

pub const CONFIG_FORMAT_VERSION: u32 = 1;

#[derive(Debug)]
pub enum ConfigError {
    Io(std::io::Error),
    InvalidFile,
    InvalidProviderUrl,
    InvalidProviderName,
    InvalidProviderModel,
    InvalidCredentialEnvironment,
    InvalidProviderFallback,
    InvalidRegistryUrl,
    InvalidRegistryName,
    InvalidMcpServer,
    UnknownProvider,
    UnknownRegistry,
    InvalidPath(&'static str),
    Serialization(serde_json::Error),
}

impl fmt::Display for ConfigError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(_) => formatter.write_str("could not read or write configuration"),
            Self::InvalidFile => formatter.write_str("configuration file is invalid"),
            Self::InvalidProviderUrl => formatter.write_str("provider URL is invalid"),
            Self::InvalidProviderName => formatter.write_str("provider name is invalid"),
            Self::InvalidProviderModel => formatter.write_str("provider model is invalid"),
            Self::InvalidCredentialEnvironment => {
                formatter.write_str("credential environment is invalid")
            }
            Self::InvalidProviderFallback => {
                formatter.write_str("provider fallback configuration is invalid")
            }
            Self::InvalidRegistryUrl => formatter.write_str("registry URL is invalid"),
            Self::InvalidRegistryName => formatter.write_str("registry name is invalid"),
            Self::InvalidMcpServer => formatter.write_str("MCP server configuration is invalid"),
            Self::UnknownProvider => formatter.write_str("provider is not configured"),
            Self::UnknownRegistry => formatter.write_str("registry is not configured"),
            Self::InvalidPath(field) => write!(formatter, "{field} path is invalid"),
            Self::Serialization(_) => formatter.write_str("could not serialize configuration"),
        }
    }
}

impl std::error::Error for ConfigError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Serialization(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for ConfigError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

pub const DEFAULT_PROVIDER_NAME: &str = "openai-compatible";
pub const DEFAULT_PROVIDER_API_KEY_ENV: &str = "PANDORA_PROVIDER_API_KEY";
pub const DEFAULT_REGISTRY_TOKEN_ENV: &str = "PANDORA_REGISTRY_TOKEN";
const TOKENS_PER_MILLION: u128 = 1_000_000;

pub const STANDARD_PRESETS: &[(&str, ProviderProtocol, &str, &str, &str)] = &[
    (
        "groq",
        ProviderProtocol::OpenAiCompatible,
        "https://api.groq.com/openai/v1",
        "llama-3.3-70b-versatile",
        "GROQ_API_KEY",
    ),
    (
        "openrouter",
        ProviderProtocol::OpenAiCompatible,
        "https://openrouter.ai/api/v1",
        "anthropic/claude-3.5-sonnet",
        "OPENROUTER_API_KEY",
    ),
    (
        "openai",
        ProviderProtocol::OpenAiCompatible,
        "https://api.openai.com/v1",
        "gpt-4o",
        "OPENAI_API_KEY",
    ),
    (
        "anthropic",
        ProviderProtocol::AnthropicMessages,
        "https://api.anthropic.com/v1",
        "claude-3-7-sonnet-20250219",
        "ANTHROPIC_API_KEY",
    ),
    (
        "deepseek",
        ProviderProtocol::OpenAiCompatible,
        "https://api.deepseek.com/v1",
        "deepseek-coder",
        "DEEPSEEK_API_KEY",
    ),
    (
        "ollama",
        ProviderProtocol::OpenAiCompatible,
        "http://localhost:11434/v1",
        "qwen2.5-coder:32b",
        "OLLAMA_API_KEY",
    ),
];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ProviderPricing {
    input_micros_per_million_tokens: u64,
    output_micros_per_million_tokens: u64,
}

impl ProviderPricing {
    pub const fn new(
        input_micros_per_million_tokens: u64,
        output_micros_per_million_tokens: u64,
    ) -> Self {
        Self {
            input_micros_per_million_tokens,
            output_micros_per_million_tokens,
        }
    }

    pub const fn input_micros_per_million_tokens(&self) -> u64 {
        self.input_micros_per_million_tokens
    }

    pub const fn output_micros_per_million_tokens(&self) -> u64 {
        self.output_micros_per_million_tokens
    }

    pub fn cost_micros(&self, input_tokens: u32, output_tokens: u32) -> Option<u64> {
        let input_cost = u128::from(input_tokens)
            .checked_mul(u128::from(self.input_micros_per_million_tokens))?;
        let output_cost = u128::from(output_tokens)
            .checked_mul(u128::from(self.output_micros_per_million_tokens))?;
        u64::try_from((input_cost + output_cost) / TOKENS_PER_MILLION).ok()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderProfile {
    name: String,
    protocol: ProviderProtocol,
    base_url: String,
    model: String,
    api_key_env: String,
    fallback_provider: Option<String>,
    pricing: Option<ProviderPricing>,
}

impl ProviderProfile {
    pub fn new(
        name: impl Into<String>,
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key_env: impl Into<String>,
    ) -> Result<Self, ConfigError> {
        Self::new_with_protocol(
            name,
            ProviderProtocol::OpenAiCompatible,
            base_url,
            model,
            api_key_env,
        )
    }

    pub fn new_with_protocol(
        name: impl Into<String>,
        protocol: ProviderProtocol,
        base_url: impl Into<String>,
        model: impl Into<String>,
        api_key_env: impl Into<String>,
    ) -> Result<Self, ConfigError> {
        let name = name.into();
        if !is_identifier(&name) {
            return Err(ConfigError::InvalidProviderName);
        }
        let base_url = validate_provider_url(base_url.into())?;
        let model = model.into();
        if !is_model_identifier(&model) {
            return Err(ConfigError::InvalidProviderModel);
        }
        let api_key_env = api_key_env.into();
        if !is_environment_name(&api_key_env) {
            return Err(ConfigError::InvalidCredentialEnvironment);
        }
        Ok(Self {
            name,
            protocol,
            base_url,
            model,
            api_key_env,
            fallback_provider: None,
            pricing: None,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn protocol(&self) -> ProviderProtocol {
        self.protocol
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn model(&self) -> &str {
        &self.model
    }

    pub fn api_key_env(&self) -> &str {
        &self.api_key_env
    }

    pub fn with_fallback_provider(mut self, name: impl Into<String>) -> Result<Self, ConfigError> {
        let name = name.into();
        if !is_identifier(&name) {
            return Err(ConfigError::InvalidProviderFallback);
        }
        self.fallback_provider = Some(name);
        Ok(self)
    }

    pub fn fallback_provider(&self) -> Option<&str> {
        self.fallback_provider.as_deref()
    }

    pub fn with_pricing(mut self, pricing: ProviderPricing) -> Self {
        self.pricing = Some(pricing);
        self
    }

    pub fn pricing(&self) -> Option<ProviderPricing> {
        self.pricing
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RegistryProfile {
    name: String,
    base_url: String,
    token_env: Option<String>,
}

impl RegistryProfile {
    pub fn new(
        name: impl Into<String>,
        base_url: impl Into<String>,
        token_env: Option<String>,
    ) -> Result<Self, ConfigError> {
        let name = name.into();
        if !is_identifier(&name) {
            return Err(ConfigError::InvalidRegistryName);
        }
        let base_url = validate_registry_url(base_url.into())?;
        if token_env
            .as_deref()
            .is_some_and(|value| !is_environment_name(value))
        {
            return Err(ConfigError::InvalidCredentialEnvironment);
        }
        Ok(Self {
            name,
            base_url,
            token_env,
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn token_env(&self) -> Option<&str> {
        self.token_env.as_deref()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConfigOverrides {
    config_path: Option<PathBuf>,
    provider_name: Option<String>,
    provider_url: Option<String>,
    provider_model: Option<String>,
    data_dir: Option<PathBuf>,
    workspace_dir: Option<PathBuf>,
    hooks_file: Option<PathBuf>,
}

impl ConfigOverrides {
    pub fn with_config_path(mut self, path: impl Into<PathBuf>) -> Self {
        self.config_path = Some(path.into());
        self
    }

    pub fn with_provider_name(mut self, name: impl Into<String>) -> Self {
        self.provider_name = Some(name.into());
        self
    }

    pub fn with_provider_url(mut self, url: impl Into<String>) -> Self {
        self.provider_url = Some(url.into());
        self
    }

    pub fn with_provider_model(mut self, model: impl Into<String>) -> Self {
        self.provider_model = Some(model.into());
        self
    }

    pub fn with_data_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.data_dir = Some(path.into());
        self
    }

    pub fn with_workspace_dir(mut self, path: impl Into<PathBuf>) -> Self {
        self.workspace_dir = Some(path.into());
        self
    }

    pub fn with_hooks_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.hooks_file = Some(path.into());
        self
    }

    pub fn hooks_file(&self) -> Option<&Path> {
        self.hooks_file.as_deref()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpAuthType {
    #[default]
    None,
    Bearer,
    ApiKey {
        #[serde(default = "default_api_key_header")]
        header: String,
    },
    OAuth2Pkce,
}

fn default_api_key_header() -> String {
    "X-API-Key".to_owned()
}

impl McpAuthType {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "bearer" => Some(Self::Bearer),
            "apikey" | "api_key" | "api-key" => Some(Self::ApiKey {
                header: default_api_key_header(),
            }),
            "oauth" | "oauth2" | "oauth_pkce" | "oauth2_pkce" => Some(Self::OAuth2Pkce),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Bearer => "bearer",
            Self::ApiKey { .. } => "api_key",
            Self::OAuth2Pkce => "oauth2_pkce",
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct McpOAuthConfig {
    #[serde(default)]
    pub auth_endpoint: String,
    #[serde(default)]
    pub token_endpoint: String,
    #[serde(default)]
    pub client_id: String,
    #[serde(default)]
    pub redirect_uri: Option<String>,
    #[serde(default)]
    pub scopes: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct McpHttpConfig {
    pub server_id: String,
    pub url: String,
    pub mode: McpProtocolMode,
    pub auth: McpAuthType,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
    #[serde(default)]
    pub oauth: Option<McpOAuthConfig>,
    #[serde(default)]
    pub secret_reference: Option<String>,
}

impl McpHttpConfig {
    pub fn new(
        server_id: impl Into<String>,
        url: impl Into<String>,
        mode: McpProtocolMode,
        auth: McpAuthType,
    ) -> Self {
        Self {
            server_id: server_id.into(),
            url: url.into(),
            mode,
            auth,
            headers: BTreeMap::new(),
            oauth: None,
            secret_reference: None,
        }
    }

    pub fn server_id(&self) -> &str {
        &self.server_id
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    pub fn mode(&self) -> McpProtocolMode {
        self.mode
    }

    pub fn auth(&self) -> &McpAuthType {
        &self.auth
    }

    pub fn headers(&self) -> &BTreeMap<String, String> {
        &self.headers
    }

    pub fn oauth(&self) -> Option<&McpOAuthConfig> {
        self.oauth.as_ref()
    }

    pub fn secret_reference(&self) -> Option<&str> {
        self.secret_reference.as_deref()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum McpServerTarget {
    Stdio(McpStdioConfig),
    Http(McpHttpConfig),
}

impl McpServerTarget {
    pub fn server_id(&self) -> &str {
        match self {
            Self::Stdio(s) => s.server_id(),
            Self::Http(h) => h.server_id(),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RuntimeConfig {
    config_path: PathBuf,
    provider_profiles: BTreeMap<String, ProviderProfile>,
    active_provider: Option<String>,
    provider_activation_disabled: bool,
    provider_url: Option<String>,
    provider_model: Option<String>,
    registry_profiles: BTreeMap<String, RegistryProfile>,
    active_registry: Option<String>,
    mcp_servers: BTreeMap<String, McpStdioConfig>,
    mcp_http_servers: BTreeMap<String, String>,
    mcp_http_configs: BTreeMap<String, McpHttpConfig>,
    data_dir: PathBuf,
    workspace_dir: PathBuf,
    hooks_file: Option<PathBuf>,
}

impl RuntimeConfig {
    pub fn load(overrides: ConfigOverrides) -> Result<Self, ConfigError> {
        const ENV_KEYS: &[&str] = &[
            "PANDORA_CONFIG",
            "PANDORA_PROVIDER_URL",
            "PANDORA_MODEL",
            "PANDORA_PROVIDER_MODEL",
            "PANDORA_PROVIDER",
            "GROQ_API_KEY",
            "OPENROUTER_API_KEY",
            "ANTHROPIC_API_KEY",
            "OPENAI_API_KEY",
            "DEEPSEEK_API_KEY",
            "OLLAMA_API_KEY",
            "PANDORA_DATA_DIR",
            "PANDORA_WORKSPACE",
            "PANDORA_HOOKS",
        ];
        let mut environment = BTreeMap::new();
        for key in ENV_KEYS {
            if let Ok(value) = std::env::var(key) {
                environment.insert((*key).to_owned(), value);
            }
        }
        let config_path = overrides
            .config_path
            .clone()
            .or_else(|| environment.get("PANDORA_CONFIG").map(PathBuf::from))
            .unwrap_or_else(default_config_path);
        let default_data_dir = default_data_dir();
        let default_workspace_dir = std::env::current_dir()?;
        Self::from_sources(
            &overrides,
            &environment,
            &config_path,
            default_data_dir,
            default_workspace_dir,
        )
    }

    pub fn from_sources(
        overrides: &ConfigOverrides,
        environment: &BTreeMap<String, String>,
        config_path: &Path,
        default_data_dir: PathBuf,
        default_workspace_dir: PathBuf,
    ) -> Result<Self, ConfigError> {
        let file = match fs::read(config_path) {
            Ok(bytes) => serde_json::from_slice::<FileConfig>(&bytes)
                .map_err(|_| ConfigError::InvalidFile)?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => FileConfig::default(),
            Err(err) => return Err(err.into()),
        };
        if file
            .format_version
            .is_some_and(|version| version > CONFIG_FORMAT_VERSION)
        {
            return Err(ConfigError::InvalidFile);
        }
        let provider_activation_disabled = file.provider_activation_disabled;

        let provider_url = overrides
            .provider_url
            .clone()
            .or_else(|| environment.get("PANDORA_PROVIDER_URL").cloned())
            .or(file.provider_url)
            .map(validate_provider_url)
            .transpose()?;
        let provider_model = overrides
            .provider_model
            .clone()
            .or_else(|| environment.get("PANDORA_MODEL").cloned())
            .or_else(|| environment.get("PANDORA_PROVIDER_MODEL").cloned())
            .or(file.provider_model);
        let mut provider_profiles = file
            .providers
            .into_iter()
            .map(|(name, file_profile)| {
                let mut profile = ProviderProfile::new_with_protocol(
                    name.clone(),
                    file_profile.protocol,
                    file_profile.base_url,
                    file_profile.model,
                    file_profile.api_key_env,
                )?;
                if let Some(fallback) = file_profile.fallback_provider {
                    profile = profile.with_fallback_provider(fallback)?;
                }
                if let Some(pricing) = file_profile.pricing {
                    profile = profile.with_pricing(pricing);
                }
                Ok((name, profile))
            })
            .collect::<Result<BTreeMap<_, _>, ConfigError>>()?;
        if let Some(base_url) = provider_url.as_ref() {
            let name = DEFAULT_PROVIDER_NAME.to_owned();
            if let std::collections::btree_map::Entry::Vacant(entry) =
                provider_profiles.entry(name.clone())
            {
                let profile = ProviderProfile::new(
                    name,
                    base_url.clone(),
                    provider_model
                        .clone()
                        .unwrap_or_else(|| "default".to_owned()),
                    DEFAULT_PROVIDER_API_KEY_ENV,
                )?;
                entry.insert(profile);
            }
        }
        let requested_provider = overrides
            .provider_name
            .clone()
            .or_else(|| environment.get("PANDORA_PROVIDER").cloned());
        let active_provider = if requested_provider.is_some() {
            requested_provider
        } else if provider_activation_disabled {
            None
        } else {
            file.active_provider
                .or_else(|| {
                    provider_profiles
                        .contains_key(DEFAULT_PROVIDER_NAME)
                        .then(|| DEFAULT_PROVIDER_NAME.to_owned())
                })
                .or_else(|| {
                    const ENV_PRESETS: &[(&str, &str)] = &[
                        ("GROQ_API_KEY", "groq"),
                        ("OPENROUTER_API_KEY", "openrouter"),
                        ("ANTHROPIC_API_KEY", "anthropic"),
                        ("OPENAI_API_KEY", "openai"),
                        ("DEEPSEEK_API_KEY", "deepseek"),
                        ("OLLAMA_API_KEY", "ollama"),
                    ];
                    for (env_var, preset_name) in ENV_PRESETS {
                        if environment
                            .get(*env_var)
                            .is_some_and(|val| !val.trim().is_empty())
                        {
                            return Some((*preset_name).to_owned());
                        }
                    }
                    None
                })
                .or_else(|| provider_profiles.keys().next().cloned())
        };
        if let Some(name) = active_provider.as_ref()
            && !provider_profiles.contains_key(name)
        {
            if let Some((_, protocol, url, default_model, api_key_env)) = STANDARD_PRESETS
                .iter()
                .find(|(p_name, ..)| p_name.eq_ignore_ascii_case(name))
            {
                let model_to_use = provider_model
                    .clone()
                    .unwrap_or_else(|| (*default_model).to_owned());
                let profile = ProviderProfile::new_with_protocol(
                    name.clone(),
                    *protocol,
                    *url,
                    model_to_use,
                    *api_key_env,
                )?;
                provider_profiles.insert(name.clone(), profile);
            } else {
                return Err(ConfigError::UnknownProvider);
            }
        }
        validate_fallbacks(&provider_profiles)?;
        let registry_profiles = file
            .registries
            .into_iter()
            .map(|(name, profile)| {
                let profile =
                    RegistryProfile::new(name.clone(), profile.base_url, profile.token_env)?;
                Ok((name, profile))
            })
            .collect::<Result<BTreeMap<_, _>, ConfigError>>()?;
        let active_registry = file
            .active_registry
            .or_else(|| registry_profiles.keys().next().cloned());
        if let Some(name) = active_registry.as_ref()
            && !registry_profiles.contains_key(name)
        {
            return Err(ConfigError::UnknownRegistry);
        }
        let mut mcp_servers = BTreeMap::new();
        let mut mcp_http_servers = BTreeMap::new();
        let mut mcp_http_configs = BTreeMap::new();
        for (server_id, server) in file.mcp_servers {
            if let Some(url) = server.url
                && !url.trim().is_empty()
            {
                let http_cfg = McpHttpConfig {
                    server_id: server_id.clone(),
                    url: url.clone(),
                    mode: server.mode,
                    auth: server.auth.unwrap_or_default(),
                    headers: server.headers,
                    oauth: server.oauth,
                    secret_reference: server.secret_reference,
                };
                mcp_http_servers.insert(server_id.clone(), url);
                mcp_http_configs.insert(server_id, http_cfg);
                continue;
            }
            if let Some(program) = server.program {
                let config =
                    McpStdioConfig::new(server_id.clone(), program, server.arguments, server.mode)
                        .map_err(|_| ConfigError::InvalidMcpServer)?;
                mcp_servers.insert(server_id, config);
            }
        }
        let data_dir = resolve_path(
            overrides
                .data_dir
                .clone()
                .or_else(|| environment.get("PANDORA_DATA_DIR").map(PathBuf::from))
                .or(file.data_dir.map(PathBuf::from)),
            default_data_dir,
            config_path,
            "data",
        )?;
        let workspace_dir = resolve_path(
            overrides
                .workspace_dir
                .clone()
                .or_else(|| environment.get("PANDORA_WORKSPACE").map(PathBuf::from))
                .or(file.workspace_dir.map(PathBuf::from)),
            default_workspace_dir,
            config_path,
            "workspace",
        )?;
        let hooks_file = overrides
            .hooks_file
            .clone()
            .or_else(|| environment.get("PANDORA_HOOKS").map(PathBuf::from))
            .or_else(|| file.hooks_file.as_ref().map(PathBuf::from));

        Ok(Self {
            config_path: overrides
                .config_path
                .clone()
                .unwrap_or_else(|| config_path.to_path_buf()),
            provider_profiles,
            active_provider,
            provider_activation_disabled,
            provider_url,
            provider_model,
            registry_profiles,
            active_registry,
            mcp_servers,
            mcp_http_servers,
            mcp_http_configs,
            data_dir,
            workspace_dir,
            hooks_file,
        })
    }

    pub fn write(&self) -> Result<(), ConfigError> {
        if let Some(parent) = self.config_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut data = serde_json::to_vec_pretty(&FileConfig {
            format_version: Some(CONFIG_FORMAT_VERSION),
            provider_url: self.provider_url.clone(),
            provider_model: self.provider_model.clone(),
            providers: self
                .provider_profiles
                .iter()
                .map(|(name, profile)| {
                    (
                        name.clone(),
                        FileProviderProfile {
                            protocol: profile.protocol,
                            base_url: profile.base_url.clone(),
                            model: profile.model.clone(),
                            api_key_env: profile.api_key_env.clone(),
                            fallback_provider: profile.fallback_provider.clone(),
                            pricing: profile.pricing,
                        },
                    )
                })
                .collect(),
            active_provider: self.active_provider.clone(),
            provider_activation_disabled: self.provider_activation_disabled,
            registries: self
                .registry_profiles
                .iter()
                .map(|(name, profile)| {
                    (
                        name.clone(),
                        FileRegistryProfile {
                            base_url: profile.base_url.clone(),
                            token_env: profile.token_env.clone(),
                        },
                    )
                })
                .collect(),
            active_registry: self.active_registry.clone(),
            mcp_servers: {
                let mut servers = BTreeMap::new();
                for (server_id, server) in &self.mcp_servers {
                    servers.insert(
                        server_id.clone(),
                        FileMcpServer {
                            program: Some(server.program().to_owned()),
                            arguments: server.arguments().to_vec(),
                            mode: server.mode(),
                            url: None,
                            auth: None,
                            headers: BTreeMap::new(),
                            oauth: None,
                            secret_reference: None,
                        },
                    );
                }
                for (server_id, url) in &self.mcp_http_servers {
                    let http_cfg = self.mcp_http_configs.get(server_id);
                    servers.insert(
                        server_id.clone(),
                        FileMcpServer {
                            program: None,
                            arguments: Vec::new(),
                            mode: http_cfg.map(|c| c.mode).unwrap_or_default(),
                            url: Some(url.clone()),
                            auth: http_cfg.map(|c| c.auth.clone()),
                            headers: http_cfg.map(|c| c.headers.clone()).unwrap_or_default(),
                            oauth: http_cfg.and_then(|c| c.oauth.clone()),
                            secret_reference: http_cfg.and_then(|c| c.secret_reference.clone()),
                        },
                    );
                }
                servers
            },
            data_dir: Some(self.data_dir.display().to_string()),
            workspace_dir: Some(self.workspace_dir.display().to_string()),
            hooks_file: self.hooks_file.as_ref().map(|p| p.display().to_string()),
        })
        .map_err(ConfigError::Serialization)?;
        validate_fallbacks(&self.provider_profiles)?;
        data.push(b'\n');
        write_atomic(&self.config_path, &data)
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    pub fn provider_names(&self) -> Vec<String> {
        self.provider_profiles.keys().cloned().collect()
    }

    pub fn active_provider(&self) -> Option<&str> {
        self.active_provider.as_deref()
    }

    pub fn provider_profile(&self, name: &str) -> Option<&ProviderProfile> {
        self.provider_profiles.get(name)
    }

    pub fn provider_cost_micros(
        &self,
        name: &str,
        input_tokens: u32,
        output_tokens: u32,
    ) -> Option<u64> {
        let profile = self.provider_profiles.get(name)?;
        if profile.fallback_provider().is_some() {
            return None;
        }
        profile
            .pricing()
            .and_then(|pricing| pricing.cost_micros(input_tokens, output_tokens))
    }

    pub fn set_provider_profile(&mut self, profile: ProviderProfile) {
        if profile.name() == DEFAULT_PROVIDER_NAME {
            self.provider_url = Some(profile.base_url().to_owned());
            self.provider_model = Some(profile.model().to_owned());
        }
        if self.active_provider.is_none() {
            self.active_provider = Some(profile.name().to_owned());
            self.provider_activation_disabled = false;
        }
        self.provider_profiles
            .insert(profile.name().to_owned(), profile);
    }

    pub fn admit_provider_profile(&mut self, profile: ProviderProfile) {
        if self.active_provider.is_none() {
            self.provider_activation_disabled = true;
        }
        self.provider_profiles
            .insert(profile.name().to_owned(), profile);
    }

    pub fn quarantine_provider_profile(&mut self, name: &str) -> bool {
        let removed = self.provider_profiles.remove(name).is_some();
        if !removed {
            return false;
        }
        for profile in self.provider_profiles.values_mut() {
            if profile.fallback_provider.as_deref() == Some(name) {
                profile.fallback_provider = None;
            }
        }
        if self.active_provider.as_deref() == Some(name) {
            self.active_provider = None;
            self.provider_activation_disabled = true;
        }
        if name == DEFAULT_PROVIDER_NAME {
            self.provider_url = None;
            self.provider_model = None;
        }
        true
    }

    pub fn set_active_provider(&mut self, name: impl Into<String>) -> Result<(), ConfigError> {
        let name = name.into();
        if !self.provider_profiles.contains_key(&name) {
            return Err(ConfigError::UnknownProvider);
        }
        self.active_provider = Some(name);
        self.provider_activation_disabled = false;
        Ok(())
    }

    pub fn set_provider_activation_disabled(&mut self, disabled: bool) {
        self.provider_activation_disabled = disabled;
    }

    pub fn provider_url(&self) -> Option<&str> {
        self.selected_provider()
            .map(ProviderProfile::base_url)
            .or(self.provider_url.as_deref())
    }

    pub fn provider_model(&self) -> Option<&str> {
        self.selected_provider()
            .map(ProviderProfile::model)
            .or(self.provider_model.as_deref())
    }

    pub fn provider_api_key_env(&self) -> Option<&str> {
        self.selected_provider()
            .map(ProviderProfile::api_key_env)
            .or_else(|| {
                self.provider_url
                    .as_ref()
                    .map(|_| DEFAULT_PROVIDER_API_KEY_ENV)
            })
    }

    pub fn registry_names(&self) -> Vec<String> {
        self.registry_profiles.keys().cloned().collect()
    }

    pub fn active_registry(&self) -> Option<&str> {
        self.active_registry.as_deref()
    }

    pub fn registry_profile(&self, name: &str) -> Option<&RegistryProfile> {
        self.registry_profiles.get(name)
    }

    pub fn set_registry_profile(&mut self, profile: RegistryProfile) {
        if self.active_registry.is_none() {
            self.active_registry = Some(profile.name().to_owned());
        }
        self.registry_profiles
            .insert(profile.name().to_owned(), profile);
    }

    pub fn set_active_registry(&mut self, name: impl Into<String>) -> Result<(), ConfigError> {
        let name = name.into();
        if !self.registry_profiles.contains_key(&name) {
            return Err(ConfigError::UnknownRegistry);
        }
        self.active_registry = Some(name);
        Ok(())
    }

    pub fn remove_registry_profile(&mut self, name: &str) -> bool {
        if self.registry_profiles.remove(name).is_none() {
            return false;
        }
        if self.active_registry.as_deref() == Some(name) {
            self.active_registry = self.registry_profiles.keys().next().cloned();
        }
        true
    }

    pub fn mcp_server_ids(&self) -> Vec<String> {
        let mut ids = self.mcp_servers.keys().cloned().collect::<Vec<_>>();
        ids.extend(self.mcp_http_servers.keys().cloned());
        ids.sort();
        ids.dedup();
        ids
    }

    pub fn mcp_server(&self, server_id: &str) -> Option<&McpStdioConfig> {
        self.mcp_servers.get(server_id)
    }

    pub fn mcp_http_servers(&self) -> &BTreeMap<String, String> {
        &self.mcp_http_servers
    }

    pub fn mcp_http_server(&self, server_id: &str) -> Option<&str> {
        self.mcp_http_servers.get(server_id).map(String::as_str)
    }

    pub fn mcp_http_configs(&self) -> &BTreeMap<String, McpHttpConfig> {
        &self.mcp_http_configs
    }

    pub fn mcp_http_config(&self, id: &str) -> Option<&McpHttpConfig> {
        self.mcp_http_configs.get(id)
    }

    pub fn set_mcp_http_config(&mut self, config: McpHttpConfig) {
        self.mcp_servers.remove(config.server_id());
        self.mcp_http_servers
            .insert(config.server_id().to_owned(), config.url().to_owned());
        self.mcp_http_configs
            .insert(config.server_id().to_owned(), config);
    }

    pub fn mcp_target(&self, id: &str) -> Option<McpServerTarget> {
        if let Some(stdio) = self.mcp_servers.get(id) {
            Some(McpServerTarget::Stdio(stdio.clone()))
        } else if let Some(http) = self.mcp_http_configs.get(id) {
            Some(McpServerTarget::Http(http.clone()))
        } else {
            self.mcp_http_servers.get(id).map(|url| {
                McpServerTarget::Http(McpHttpConfig::new(
                    id,
                    url,
                    McpProtocolMode::Auto,
                    McpAuthType::None,
                ))
            })
        }
    }

    pub fn set_mcp_server(&mut self, server: McpStdioConfig) {
        self.mcp_http_servers.remove(server.server_id());
        self.mcp_http_configs.remove(server.server_id());
        self.mcp_servers
            .insert(server.server_id().to_owned(), server);
    }

    pub fn set_mcp_http_server(&mut self, server_id: impl Into<String>, url: impl Into<String>) {
        let id = server_id.into();
        let u = url.into();
        self.mcp_servers.remove(&id);
        self.mcp_http_configs.insert(
            id.clone(),
            McpHttpConfig::new(&id, &u, McpProtocolMode::Auto, McpAuthType::None),
        );
        self.mcp_http_servers.insert(id, u);
    }

    pub fn remove_mcp_server(&mut self, server_id: &str) -> bool {
        let removed_stdio = self.mcp_servers.remove(server_id).is_some();
        let removed_http = self.mcp_http_servers.remove(server_id).is_some();
        let removed_cfg = self.mcp_http_configs.remove(server_id).is_some();
        removed_stdio || removed_http || removed_cfg
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn workspace_dir(&self) -> &Path {
        &self.workspace_dir
    }

    pub fn hooks_file(&self) -> Option<&Path> {
        self.hooks_file.as_deref()
    }

    pub fn with_hooks_file(mut self, path: impl Into<PathBuf>) -> Self {
        self.hooks_file = Some(path.into());
        self
    }

    fn selected_provider(&self) -> Option<&ProviderProfile> {
        self.active_provider
            .as_deref()
            .and_then(|name| self.provider_profiles.get(name))
    }
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct FileConfig {
    format_version: Option<u32>,
    provider_url: Option<String>,
    provider_model: Option<String>,
    #[serde(default)]
    providers: BTreeMap<String, FileProviderProfile>,
    active_provider: Option<String>,
    #[serde(default)]
    provider_activation_disabled: bool,
    #[serde(default)]
    registries: BTreeMap<String, FileRegistryProfile>,
    active_registry: Option<String>,
    #[serde(default)]
    mcp_servers: BTreeMap<String, FileMcpServer>,
    data_dir: Option<String>,
    workspace_dir: Option<String>,
    #[serde(default)]
    hooks_file: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct FileRegistryProfile {
    base_url: String,
    #[serde(default)]
    token_env: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
struct FileProviderProfile {
    #[serde(default)]
    protocol: ProviderProtocol,
    base_url: String,
    model: String,
    api_key_env: String,
    #[serde(default)]
    fallback_provider: Option<String>,
    #[serde(default)]
    pricing: Option<ProviderPricing>,
}

#[derive(Debug, Deserialize, Serialize)]
struct FileMcpServer {
    #[serde(default)]
    program: Option<String>,
    #[serde(default)]
    arguments: Vec<String>,
    #[serde(default)]
    mode: McpProtocolMode,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    auth: Option<McpAuthType>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    #[serde(default)]
    oauth: Option<McpOAuthConfig>,
    #[serde(default)]
    secret_reference: Option<String>,
}

fn validate_fallbacks(
    provider_profiles: &BTreeMap<String, ProviderProfile>,
) -> Result<(), ConfigError> {
    for (name, profile) in provider_profiles {
        let Some(fallback) = profile.fallback_provider() else {
            continue;
        };
        if fallback == name {
            return Err(ConfigError::InvalidProviderFallback);
        }
        let fallback_profile = provider_profiles
            .get(fallback)
            .ok_or(ConfigError::UnknownProvider)?;
        if fallback_profile.fallback_provider().is_some() {
            return Err(ConfigError::InvalidProviderFallback);
        }
    }
    Ok(())
}

fn resolve_path(
    value: Option<PathBuf>,
    default: PathBuf,
    config_path: &Path,
    field: &'static str,
) -> Result<PathBuf, ConfigError> {
    let path = value.unwrap_or(default);
    if path.as_os_str().is_empty() {
        return Err(ConfigError::InvalidPath(field));
    }
    if path.is_absolute() {
        return Ok(path);
    }
    let parent = config_path.parent().unwrap_or_else(|| Path::new("."));
    Ok(parent.join(path))
}

fn validate_provider_url(value: String) -> Result<String, ConfigError> {
    let parsed = Url::parse(&value).map_err(|_| ConfigError::InvalidProviderUrl)?;
    if parsed.username() != ""
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ConfigError::InvalidProviderUrl);
    }
    let is_loopback_http = parsed.scheme() == "http"
        && parsed.host_str().is_some_and(|host| {
            host == "localhost"
                || host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        });
    if parsed.scheme() != "https" && !is_loopback_http {
        return Err(ConfigError::InvalidProviderUrl);
    }
    if parsed.host_str().is_none() {
        return Err(ConfigError::InvalidProviderUrl);
    }
    Ok(value)
}

fn validate_registry_url(value: String) -> Result<String, ConfigError> {
    let parsed = Url::parse(&value).map_err(|_| ConfigError::InvalidRegistryUrl)?;
    if parsed.username() != ""
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
    {
        return Err(ConfigError::InvalidRegistryUrl);
    }
    let is_loopback_http = parsed.scheme() == "http"
        && parsed.host_str().is_some_and(|host| {
            host == "localhost"
                || host
                    .parse::<std::net::IpAddr>()
                    .is_ok_and(|ip| ip.is_loopback())
        });
    if parsed.scheme() != "https" && !is_loopback_http {
        return Err(ConfigError::InvalidRegistryUrl);
    }
    if parsed.host_str().is_none() {
        return Err(ConfigError::InvalidRegistryUrl);
    }
    Ok(value.trim_end_matches('/').to_owned())
}

fn is_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

fn is_model_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'/' | b':' | b'@')
        })
}

fn is_environment_name(value: &str) -> bool {
    !value.is_empty()
        && value.bytes().enumerate().all(|(index, byte)| {
            byte == b'_' || byte.is_ascii_uppercase() || (index > 0 && byte.is_ascii_digit())
        })
}

pub fn default_config_path() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Pandora")
            .join("config.json")
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Library")
            .join("Application Support")
            .join("Pandora")
            .join("config.json")
    } else {
        std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("pandora")
            .join("config.json")
    }
}

fn default_data_dir() -> PathBuf {
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Pandora")
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."))
            .join("Library")
            .join("Application Support")
            .join("Pandora")
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share"))
            })
            .unwrap_or_else(|| PathBuf::from("."))
            .join("pandora")
    }
}

fn set_private_permissions(file: &std::fs::File) -> Result<(), ConfigError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = file;
    Ok(())
}

fn write_atomic(path: &Path, data: &[u8]) -> Result<(), ConfigError> {
    if path.is_dir() {
        return Err(io::Error::new(
            io::ErrorKind::IsADirectory,
            "configuration path is a directory",
        )
        .into());
    }
    let mut file = atomic_write_file::AtomicWriteFile::open(path)?;
    set_private_permissions(file.as_file())?;
    file.write_all(data)?;
    file.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ConfigOverrides, RegistryProfile, RuntimeConfig, write_atomic};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn atomic_write_replaces_existing_configuration() {
        let directory = fixture("replace");
        let path = directory.join("config.json");
        fs::write(&path, b"old configuration\n").unwrap();

        write_atomic(&path, b"new configuration\n").unwrap();

        assert_eq!(fs::read(&path).unwrap(), b"new configuration\n");
        assert_no_temporary_files(&directory);
    }

    #[test]
    fn atomic_write_cleans_up_when_destination_cannot_be_replaced() {
        let directory = fixture("failed-replace");
        let path = directory.join("config.json");
        fs::create_dir(&path).unwrap();

        assert!(write_atomic(&path, b"configuration").is_err());

        assert!(path.is_dir());
        assert_no_temporary_files(&directory);
    }

    #[test]
    fn registry_profiles_round_trip_and_reselect_after_removal() {
        let directory = fixture("registries");
        let path = directory.join("config.json");
        let mut config = RuntimeConfig::from_sources(
            &ConfigOverrides::default().with_config_path(&path),
            &BTreeMap::new(),
            &path,
            directory.join("data"),
            directory.join("workspace"),
        )
        .unwrap();
        config.set_registry_profile(
            RegistryProfile::new(
                "private",
                "https://registry.example.test/",
                Some("PANDORA_PRIVATE_REGISTRY_TOKEN".to_owned()),
            )
            .unwrap(),
        );
        config.set_registry_profile(
            RegistryProfile::new("public", "https://public.example.test", None).unwrap(),
        );
        config.set_active_registry("private").unwrap();
        config.write().unwrap();

        let mut reopened = RuntimeConfig::from_sources(
            &ConfigOverrides::default().with_config_path(&path),
            &BTreeMap::new(),
            &path,
            directory.join("data"),
            directory.join("workspace"),
        )
        .unwrap();
        assert_eq!(reopened.registry_names(), vec!["private", "public"]);
        assert_eq!(reopened.active_registry(), Some("private"));
        let private = reopened.registry_profile("private").unwrap();
        assert_eq!(private.base_url(), "https://registry.example.test");
        assert_eq!(private.token_env(), Some("PANDORA_PRIVATE_REGISTRY_TOKEN"));

        assert!(reopened.remove_registry_profile("private"));
        assert_eq!(reopened.active_registry(), Some("public"));
        assert!(!reopened.remove_registry_profile("missing"));
    }

    #[test]
    fn registry_profiles_reject_unsafe_urls_and_secret_names() {
        assert!(RegistryProfile::new("unsafe", "http://registry.example.test", None).is_err());
        assert!(
            RegistryProfile::new(
                "unsafe",
                "https://token@registry.example.test",
                Some("PANDORA_TOKEN".to_owned()),
            )
            .is_err()
        );
        assert!(
            RegistryProfile::new(
                "unsafe",
                "https://registry.example.test",
                Some("lowercase-token".to_owned()),
            )
            .is_err()
        );
    }

    #[test]
    fn hooks_file_precedence_and_persistence() {
        let directory = fixture("hooks-config");
        let path = directory.join("config.json");

        // 1. Initially None
        let config = RuntimeConfig::from_sources(
            &ConfigOverrides::default().with_config_path(&path),
            &BTreeMap::new(),
            &path,
            directory.join("data"),
            directory.join("workspace"),
        )
        .unwrap();
        assert_eq!(config.hooks_file(), None);

        // 2. Persist hooks_file to config.json
        let config = config.with_hooks_file(PathBuf::from("file_hooks.json"));
        assert_eq!(
            config.hooks_file(),
            Some(std::path::Path::new("file_hooks.json"))
        );
        config.write().unwrap();

        // 3. Re-open: loaded from file
        let reopened = RuntimeConfig::from_sources(
            &ConfigOverrides::default().with_config_path(&path),
            &BTreeMap::new(),
            &path,
            directory.join("data"),
            directory.join("workspace"),
        )
        .unwrap();
        assert_eq!(
            reopened.hooks_file(),
            Some(std::path::Path::new("file_hooks.json"))
        );

        // 4. PANDORA_HOOKS env var overrides file
        let mut env = BTreeMap::new();
        env.insert("PANDORA_HOOKS".to_owned(), "env_hooks.json".to_owned());
        let env_config = RuntimeConfig::from_sources(
            &ConfigOverrides::default().with_config_path(&path),
            &env,
            &path,
            directory.join("data"),
            directory.join("workspace"),
        )
        .unwrap();
        assert_eq!(
            env_config.hooks_file(),
            Some(std::path::Path::new("env_hooks.json"))
        );

        // 5. ConfigOverrides overrides both env var and file
        let override_config = RuntimeConfig::from_sources(
            &ConfigOverrides::default()
                .with_config_path(&path)
                .with_hooks_file(PathBuf::from("override_hooks.json")),
            &env,
            &path,
            directory.join("data"),
            directory.join("workspace"),
        )
        .unwrap();
        assert_eq!(
            override_config.hooks_file(),
            Some(std::path::Path::new("override_hooks.json"))
        );
    }

    fn fixture(name: &str) -> PathBuf {
        crate::test_support::new_temp_dir(&format!("pandora-config-{name}")).unwrap()
    }

    fn assert_no_temporary_files(directory: &std::path::Path) {
        let entries = fs::read_dir(directory)
            .unwrap()
            .filter_map(Result::ok)
            .collect::<Vec<_>>();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].file_name(), "config.json");
    }
}
