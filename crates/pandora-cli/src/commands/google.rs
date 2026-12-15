use super::{load_config_storage, parse_options, require_config_file, session_store};
use crate::output::{CliError, CommandResult, success};
use pandora_provider::{
    AdkClient, AdkContent, AdkPart, AdkRunRequest, GeminiInteractionsClient,
    build_live_setup_message, gemini_live_websocket_url, model_response_from_adk_events,
};
use pandora_runtime::{
    ConnectorEngine, GoogleWorkspaceClient, GoogleWorkspaceConfig, accept_loopback_oauth_callback,
    bind_loopback_callback_listener, google_token_status, google_workspace_mcp_config_snippet,
    resolve_google_access_token_with_vault, revoke_google_token, save_google_token,
    save_google_token_vault, search_developer_knowledge, skill_engine::SkillEngine,
};
use pandora_types::{ConnectorProvider, ConnectorSession};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

fn google_err(e: impl std::fmt::Display) -> CliError {
    CliError::execution(e.to_string(), json!({}))
}

fn default_token_path() -> PathBuf {
    PathBuf::from(".pandora").join("google-token.json")
}

fn make_client(
    explicit_token: Option<&str>,
    vault_flag: bool,
    vault_pass: Option<&str>,
) -> Result<GoogleWorkspaceClient, CliError> {
    let pass = resolve_vault_passphrase(vault_flag, vault_pass)?;
    let env_pass = pass.or_else(|| {
        std::env::var("PANDORA_GOOGLE_VAULT_PASSPHRASE")
            .ok()
            .or_else(|| std::env::var("PANDORA_MASTER_KEY").ok())
    });
    let token = resolve_google_access_token_with_vault(
        explicit_token,
        Some(&default_token_path()),
        Some(std::path::Path::new(".pandora")),
        env_pass.as_deref(),
        &GoogleWorkspaceConfig::default(),
    )
    .map_err(|e| CliError::usage(e.to_string()))?;
    GoogleWorkspaceClient::new(token).map_err(google_err)
}

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args.first().ok_or_else(|| {
        CliError::usage(
            "google requires 'auth', 'exchange', 'gmail', 'calendar', 'drive', 'docs', 'sheets', 'tasks', 'contacts', 'knowledge', 'interact', 'adk', 'live-setup', 'status', 'revoke', 'doctor', or 'mcp-template'",
        )
    })?;
    match sub.as_str() {
        "auth" => auth(&args[1..]),
        "exchange" => exchange(&args[1..]),
        "gmail" => gmail(&args[1..]),
        "calendar" => calendar(&args[1..]),
        "drive" => drive(&args[1..]),
        "docs" => docs(&args[1..]),
        "sheets" => sheets(&args[1..]),
        "tasks" => tasks(&args[1..]),
        "contacts" => contacts(&args[1..]),
        "knowledge" => knowledge(&args[1..]),
        "interact" => interact(&args[1..]),
        "adk" => adk(&args[1..]),
        "live-setup" => live_setup(&args[1..]),
        "status" => status(&args[1..]),
        "revoke" => revoke(&args[1..]),
        "doctor" => doctor(),
        "mcp-template" => mcp_template(),
        other => Err(CliError::usage(format!(
            "unknown google subcommand '{other}'"
        ))),
    }
}

fn finish_google_exchange(
    store: &pandora_runtime::sessions::SessionStore,
    session: &ConnectorSession,
    client_secret: Option<&str>,
    code: &str,
    vault_passphrase: Option<&str>,
) -> Result<CommandResult, CliError> {
    let token = GoogleWorkspaceClient::exchange_authorization_code(
        &GoogleWorkspaceConfig::default(),
        &session.client_id,
        client_secret,
        code,
        &session.pkce.code_verifier,
        &session.redirect_uri,
    )
    .map_err(google_err)?;

    let token_path = default_token_path();
    let stored_location =
        if let Some(pass) = vault_passphrase.map(str::trim).filter(|p| !p.is_empty()) {
            save_google_token_vault(
                std::path::Path::new(".pandora"),
                pass,
                &session.client_id,
                &token,
            )
            .map_err(google_err)?;
            ".pandora/secret-vaults (encrypted)".to_string()
        } else {
            save_google_token(&token_path, &session.client_id, &token).map_err(google_err)?;
            token_path.display().to_string()
        };

    let record = ConnectorEngine::complete_authorization(
        store,
        &session.session_id,
        &session.pkce.state,
        code,
    )
    .map_err(google_err)?;

    Ok(success(
        "google exchange",
        json!({
            "connector": record,
            "token_type": token.token_type,
            "expires_in": token.expires_in,
            "has_refresh_token": token.refresh_token.is_some(),
            "token_store": stored_location,
        }),
        format!(
            "Google OAuth connected (connector: {}). Token saved to {}.",
            record.connector_id, stored_location
        ),
    ))
}

fn resolve_vault_passphrase(
    vault_flag: bool,
    explicit_pass: Option<&str>,
) -> Result<Option<String>, CliError> {
    if let Some(pass) = explicit_pass {
        let trimmed = pass.trim();
        if !trimmed.is_empty() {
            return Ok(Some(trimmed.to_string()));
        }
    }
    if vault_flag {
        let env_pass = std::env::var("PANDORA_GOOGLE_VAULT_PASSPHRASE")
            .ok()
            .or_else(|| std::env::var("PANDORA_MASTER_KEY").ok())
            .filter(|p| !p.trim().is_empty());
        return env_pass.map(Some).ok_or_else(|| {
            CliError::usage(
                "google --vault requires --vault-passphrase <PASS> or PANDORA_GOOGLE_VAULT_PASSPHRASE / PANDORA_MASTER_KEY",
            )
        });
    }
    Ok(None)
}

fn gemini_api_key_from_env() -> Option<String> {
    std::env::var("PANDORA_GEMINI_API_KEY")
        .ok()
        .or_else(|| std::env::var("GEMINI_API_KEY").ok())
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
}

fn auth(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "client-id",
            "client-secret",
            "redirect-uri",
            "scopes",
            "listen",
            "timeout",
            "vault",
            "vault-passphrase",
        ],
    )?;
    let config = load_config_storage(&parsed)?;
    require_config_file(&config)?;
    let store = session_store(&config)?;
    let client_id = parsed
        .value("client-id")
        .ok_or_else(|| CliError::usage("google auth requires --client-id <GOOGLE_CLIENT_ID>"))?;
    let redirect_uri = parsed
        .value("redirect-uri")
        .unwrap_or("http://127.0.0.1:8080/callback");
    let scopes: Vec<String> = parsed
        .value("scopes")
        .map(|s| {
            s.split(',')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect()
        })
        .unwrap_or_default();

    let listen = parsed.has_flag("listen");
    let listener = if listen {
        Some(bind_loopback_callback_listener(redirect_uri).map_err(google_err)?)
    } else {
        None
    };

    let session = ConnectorEngine::create_authorization_session(
        &store,
        ConnectorProvider::Google,
        client_id,
        redirect_uri,
        &scopes,
    )
    .map_err(google_err)?;

    if let Some(listener) = listener {
        eprintln!(
            "Open this URL in your browser to authorize Pandora:\n  {}\nWaiting for loopback callback on {}...",
            session.authorization_url, redirect_uri
        );
        let timeout_secs = parsed
            .value("timeout")
            .and_then(|v| v.parse::<u64>().ok())
            .unwrap_or(120)
            .clamp(5, 600);
        let code = accept_loopback_oauth_callback(
            &listener,
            &session.pkce.state,
            Duration::from_secs(timeout_secs),
        )
        .map_err(google_err)?;
        let vault_pass =
            resolve_vault_passphrase(parsed.has_flag("vault"), parsed.value("vault-passphrase"))?;
        return finish_google_exchange(
            &store,
            &session,
            parsed.value("client-secret"),
            &code,
            vault_pass.as_deref(),
        );
    }

    let text = format!(
        "Google OAuth 2.1 PKCE Initialized:\n  Session ID: {}\n  State:      {}\n  Auth URL:   {}\n\nAfter consenting, run:\n  pandora google exchange --session {} --client-id {} --code <CODE>",
        session.session_id,
        session.pkce.state,
        session.authorization_url,
        session.session_id,
        client_id
    );
    Ok(success("google auth", json!(session), text))
}

fn exchange(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "session",
            "client-id",
            "client-secret",
            "code",
            "vault",
            "vault-passphrase",
        ],
    )?;
    let config = load_config_storage(&parsed)?;
    require_config_file(&config)?;
    let store = session_store(&config)?;
    let session_id = parsed
        .value("session")
        .ok_or_else(|| CliError::usage("google exchange requires --session <ID>"))?;
    let code = parsed
        .value("code")
        .ok_or_else(|| CliError::usage("google exchange requires --code <AUTH_CODE>"))?;
    let session = store
        .get_connector_session(session_id)
        .map_err(google_err)?
        .ok_or_else(|| {
            CliError::execution(format!("session '{session_id}' not found"), json!({}))
        })?;

    let vault_pass =
        resolve_vault_passphrase(parsed.has_flag("vault"), parsed.value("vault-passphrase"))?;
    finish_google_exchange(
        &store,
        &session,
        parsed.value("client-secret"),
        code,
        vault_pass.as_deref(),
    )
}

fn gmail(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args
        .first()
        .ok_or_else(|| CliError::usage("google gmail requires 'list', 'read', or 'send'"))?;
    match sub.as_str() {
        "list" => {
            let parsed = parse_options(
                &args[1..],
                &["token", "query", "max", "vault", "vault-passphrase"],
            )?;
            let max = parsed
                .value("max")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(10);
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .gmail_list_messages(parsed.value("query"), max)
            .map_err(google_err)?;
            emit_json("google gmail list", res)
        }
        "read" => {
            let parsed = parse_options(&args[1..], &["token", "id", "vault", "vault-passphrase"])?;
            let id = parsed
                .value("id")
                .ok_or_else(|| CliError::usage("google gmail read requires --id <MESSAGE_ID>"))?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .gmail_get_message(id)
            .map_err(google_err)?;
            emit_json("google gmail read", res)
        }
        "send" => {
            let parsed = parse_options(
                &args[1..],
                &[
                    "token",
                    "to",
                    "subject",
                    "body",
                    "vault",
                    "vault-passphrase",
                ],
            )?;
            let to = parsed
                .value("to")
                .ok_or_else(|| CliError::usage("google gmail send requires --to <EMAIL>"))?;
            let subject = parsed
                .value("subject")
                .ok_or_else(|| CliError::usage("google gmail send requires --subject <SUBJECT>"))?;
            let body = parsed
                .value("body")
                .ok_or_else(|| CliError::usage("google gmail send requires --body <BODY>"))?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .gmail_send_message(to, subject, body)
            .map_err(google_err)?;
            emit_json("google gmail send", res)
        }
        "reply" => {
            let parsed = parse_options(
                &args[1..],
                &[
                    "token",
                    "to",
                    "subject",
                    "body",
                    "thread-id",
                    "in-reply-to",
                    "vault",
                    "vault-passphrase",
                ],
            )?;
            let to = parsed
                .value("to")
                .ok_or_else(|| CliError::usage("google gmail reply requires --to <EMAIL>"))?;
            let subject = parsed.value("subject").ok_or_else(|| {
                CliError::usage("google gmail reply requires --subject <SUBJECT>")
            })?;
            let body = parsed
                .value("body")
                .ok_or_else(|| CliError::usage("google gmail reply requires --body <BODY>"))?;
            let thread_id = parsed
                .value("thread-id")
                .ok_or_else(|| CliError::usage("google gmail reply requires --thread-id <ID>"))?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .gmail_reply_message(to, subject, body, thread_id, parsed.value("in-reply-to"))
            .map_err(google_err)?;
            emit_json("google gmail reply", res)
        }
        "draft" => {
            let parsed = parse_options(
                &args[1..],
                &[
                    "token",
                    "to",
                    "subject",
                    "body",
                    "vault",
                    "vault-passphrase",
                ],
            )?;
            let to = parsed
                .value("to")
                .ok_or_else(|| CliError::usage("google gmail draft requires --to <EMAIL>"))?;
            let subject = parsed.value("subject").ok_or_else(|| {
                CliError::usage("google gmail draft requires --subject <SUBJECT>")
            })?;
            let body = parsed
                .value("body")
                .ok_or_else(|| CliError::usage("google gmail draft requires --body <BODY>"))?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .gmail_create_draft(to, subject, body)
            .map_err(google_err)?;
            emit_json("google gmail draft", res)
        }
        "archive" => {
            let parsed = parse_options(&args[1..], &["token", "id", "vault", "vault-passphrase"])?;
            let id = parsed.value("id").ok_or_else(|| {
                CliError::usage("google gmail archive requires --id <MESSAGE_ID>")
            })?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .gmail_modify_labels(id, &[], &["INBOX".to_string()])
            .map_err(google_err)?;
            emit_json("google gmail archive", res)
        }
        other => Err(CliError::usage(format!(
            "unknown google gmail subcommand '{other}'"
        ))),
    }
}

fn calendar(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args
        .first()
        .ok_or_else(|| CliError::usage("google calendar requires 'list' or 'create'"))?;
    match sub.as_str() {
        "list" => {
            let parsed = parse_options(
                &args[1..],
                &[
                    "token",
                    "calendar-id",
                    "time-min",
                    "max",
                    "vault",
                    "vault-passphrase",
                ],
            )?;
            let cal_id = parsed.value("calendar-id").unwrap_or("primary");
            let max = parsed
                .value("max")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(10);
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .calendar_list_events(cal_id, parsed.value("time-min"), max)
            .map_err(google_err)?;
            emit_json("google calendar list", res)
        }
        "create" => {
            let parsed = parse_options(
                &args[1..],
                &[
                    "token",
                    "calendar-id",
                    "summary",
                    "start",
                    "end",
                    "description",
                    "vault",
                    "vault-passphrase",
                ],
            )?;
            let cal_id = parsed.value("calendar-id").unwrap_or("primary");
            let summary = parsed.value("summary").ok_or_else(|| {
                CliError::usage("google calendar create requires --summary <TEXT>")
            })?;
            let start = parsed.value("start").ok_or_else(|| {
                CliError::usage("google calendar create requires --start <ISO8601>")
            })?;
            let end = parsed.value("end").ok_or_else(|| {
                CliError::usage("google calendar create requires --end <ISO8601>")
            })?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .calendar_create_event(cal_id, summary, start, end, parsed.value("description"))
            .map_err(google_err)?;
            emit_json("google calendar create", res)
        }
        other => Err(CliError::usage(format!(
            "unknown google calendar subcommand '{other}'"
        ))),
    }
}

fn drive(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args
        .first()
        .ok_or_else(|| CliError::usage("google drive requires 'search'"))?;
    match sub.as_str() {
        "search" => {
            let parsed = parse_options(
                &args[1..],
                &["token", "query", "max", "vault", "vault-passphrase"],
            )?;
            let max = parsed
                .value("max")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(10);
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .drive_search_files(parsed.value("query"), max)
            .map_err(google_err)?;
            emit_json("google drive search", res)
        }
        "create" => {
            let parsed = parse_options(
                &args[1..],
                &["token", "name", "mime-type", "vault", "vault-passphrase"],
            )?;
            let name = parsed
                .value("name")
                .ok_or_else(|| CliError::usage("google drive create requires --name <NAME>"))?;
            let mime = parsed
                .value("mime-type")
                .unwrap_or("application/vnd.google-apps.document");
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .drive_create_file(name, mime)
            .map_err(google_err)?;
            emit_json("google drive create", res)
        }
        other => Err(CliError::usage(format!(
            "unknown google drive subcommand '{other}'"
        ))),
    }
}

fn docs(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args
        .first()
        .ok_or_else(|| CliError::usage("google docs requires 'read'"))?;
    match sub.as_str() {
        "read" => {
            let parsed = parse_options(&args[1..], &["token", "id", "vault", "vault-passphrase"])?;
            let id = parsed
                .value("id")
                .ok_or_else(|| CliError::usage("google docs read requires --id <DOC_ID>"))?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .docs_get_document(id)
            .map_err(google_err)?;
            emit_json("google docs read", res)
        }
        "append" => {
            let parsed = parse_options(
                &args[1..],
                &["token", "id", "text", "vault", "vault-passphrase"],
            )?;
            let id = parsed
                .value("id")
                .ok_or_else(|| CliError::usage("google docs append requires --id <DOC_ID>"))?;
            let text = parsed
                .value("text")
                .ok_or_else(|| CliError::usage("google docs append requires --text <TEXT>"))?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .docs_append_text(id, text)
            .map_err(google_err)?;
            emit_json("google docs append", res)
        }
        other => Err(CliError::usage(format!(
            "unknown google docs subcommand '{other}'"
        ))),
    }
}

fn sheets(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args
        .first()
        .ok_or_else(|| CliError::usage("google sheets requires 'read'"))?;
    match sub.as_str() {
        "read" => {
            let parsed = parse_options(
                &args[1..],
                &["token", "id", "range", "vault", "vault-passphrase"],
            )?;
            let id = parsed
                .value("id")
                .ok_or_else(|| CliError::usage("google sheets read requires --id <SHEET_ID>"))?;
            let range = parsed.value("range").unwrap_or("A1:Z50");
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .sheets_get_values(id, range)
            .map_err(google_err)?;
            emit_json("google sheets read", res)
        }
        "append" => {
            let parsed = parse_options(
                &args[1..],
                &[
                    "token",
                    "id",
                    "range",
                    "values",
                    "vault",
                    "vault-passphrase",
                ],
            )?;
            let id = parsed
                .value("id")
                .ok_or_else(|| CliError::usage("google sheets append requires --id <SHEET_ID>"))?;
            let range = parsed.value("range").unwrap_or("A1");
            let values_raw = parsed.value("values").ok_or_else(|| {
                CliError::usage("google sheets append requires --values <JSON_ROWS>")
            })?;
            let rows: Vec<Vec<Value>> = serde_json::from_str(values_raw)
                .map_err(|e| CliError::usage(format!("invalid --values JSON array: {e}")))?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .sheets_append_values(id, range, rows)
            .map_err(google_err)?;
            emit_json("google sheets append", res)
        }
        other => Err(CliError::usage(format!(
            "unknown google sheets subcommand '{other}'"
        ))),
    }
}

fn tasks(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args
        .first()
        .ok_or_else(|| CliError::usage("google tasks requires 'list' or 'create'"))?;
    match sub.as_str() {
        "list" => {
            let parsed = parse_options(
                &args[1..],
                &["token", "list-id", "max", "vault", "vault-passphrase"],
            )?;
            let list_id = parsed.value("list-id").unwrap_or("@default");
            let max = parsed
                .value("max")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(20);
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .tasks_list(list_id, max)
            .map_err(google_err)?;
            emit_json("google tasks list", res)
        }
        "create" => {
            let parsed = parse_options(
                &args[1..],
                &[
                    "token",
                    "list-id",
                    "title",
                    "notes",
                    "due",
                    "vault",
                    "vault-passphrase",
                ],
            )?;
            let list_id = parsed.value("list-id").unwrap_or("@default");
            let title = parsed
                .value("title")
                .ok_or_else(|| CliError::usage("google tasks create requires --title <TEXT>"))?;
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .tasks_create(list_id, title, parsed.value("notes"), parsed.value("due"))
            .map_err(google_err)?;
            emit_json("google tasks create", res)
        }
        other => Err(CliError::usage(format!(
            "unknown google tasks subcommand '{other}'"
        ))),
    }
}

fn contacts(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args
        .first()
        .ok_or_else(|| CliError::usage("google contacts requires 'search'"))?;
    match sub.as_str() {
        "search" => {
            let parsed = parse_options(
                &args[1..],
                &["token", "query", "max", "vault", "vault-passphrase"],
            )?;
            let query = parsed
                .value("query")
                .ok_or_else(|| CliError::usage("google contacts search requires --query <TEXT>"))?;
            let max = parsed
                .value("max")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(10);
            let res = make_client(
                parsed.value("token"),
                parsed.has_flag("vault"),
                parsed.value("vault-passphrase"),
            )?
            .contacts_search(query, max)
            .map_err(google_err)?;
            emit_json("google contacts search", res)
        }
        other => Err(CliError::usage(format!(
            "unknown google contacts subcommand '{other}'"
        ))),
    }
}

fn knowledge(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["query", "key", "token"])?;
    let query = parsed
        .value("query")
        .ok_or_else(|| CliError::usage("google knowledge requires --query <TEXT>"))?;
    let cfg = GoogleWorkspaceConfig::default();
    let bearer = resolve_google_access_token_with_vault(
        parsed.value("token"),
        Some(&default_token_path()),
        None,
        None,
        &cfg,
    )
    .ok();
    let res = search_developer_knowledge(&cfg, query, parsed.value("key"), bearer.as_deref())
        .map_err(google_err)?;
    emit_json("google knowledge", res)
}

fn interact(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["prompt", "model", "prev", "key"])?;
    let prompt = parsed
        .value("prompt")
        .ok_or_else(|| CliError::usage("google interact requires --prompt <TEXT>"))?;
    let model = parsed.value("model").unwrap_or("gemini-2.5-flash");
    let key = parsed
        .value("key")
        .map(|k| k.trim().to_string())
        .filter(|k| !k.is_empty())
        .or_else(gemini_api_key_from_env)
        .ok_or_else(|| {
            CliError::usage("google interact requires --key <API_KEY>, PANDORA_GEMINI_API_KEY, or GEMINI_API_KEY")
        })?;
    let client = GeminiInteractionsClient::new(key).map_err(google_err)?;
    let res = client
        .create_interaction(model, prompt, parsed.value("prev"))
        .map_err(google_err)?;
    emit_json("google interact", res)
}

fn adk(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["url", "prompt", "app", "user", "session"])?;
    let url = parsed
        .value("url")
        .ok_or_else(|| CliError::usage("google adk requires --url <ADK_BASE_URL>"))?;
    let prompt = parsed
        .value("prompt")
        .ok_or_else(|| CliError::usage("google adk requires --prompt <TEXT>"))?;
    let req = AdkRunRequest {
        app_name: parsed.value("app").unwrap_or("pandora").to_string(),
        user_id: parsed.value("user").unwrap_or("operator").to_string(),
        session_id: parsed.value("session").unwrap_or("default").to_string(),
        new_message: AdkContent {
            role: "user".to_string(),
            parts: vec![AdkPart {
                text: prompt.to_string(),
            }],
        },
    };
    let client = AdkClient::new(url).map_err(google_err)?;
    let events = client.run_turn(&req).map_err(google_err)?;
    let model_resp = model_response_from_adk_events(&events).map_err(google_err)?;
    emit_json(
        "google adk",
        json!({
            "text": model_resp.text(),
            "events": events,
        }),
    )
}

fn live_setup(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["model", "system", "modalities"])?;
    let model = parsed.value("model").unwrap_or("gemini-2.5-flash");
    let mods: Vec<&str> = parsed
        .value("modalities")
        .map(|s| {
            s.split(',')
                .map(str::trim)
                .filter(|m| !m.is_empty())
                .collect()
        })
        .unwrap_or_else(|| vec!["TEXT", "AUDIO"]);
    let setup = build_live_setup_message(model, parsed.value("system"), &mods, &[]);
    let ws_configured =
        gemini_api_key_from_env().is_some_and(|k| gemini_live_websocket_url(&k).is_ok());
    emit_json(
        "google live-setup",
        json!({
            "websocket_endpoint": "wss://generativelanguage.googleapis.com/ws/google.ai.generativelanguage.v1beta.GenerativeService.BidiGenerateContent",
            "api_key_configured": ws_configured,
            "setup_frame": setup,
        }),
    )
}

fn status(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["vault", "vault-passphrase"])?;
    let vault_pass =
        resolve_vault_passphrase(parsed.has_flag("vault"), parsed.value("vault-passphrase"))?;
    let st = google_token_status(
        Some(&default_token_path()),
        Some(std::path::Path::new(".pandora")),
        vault_pass.as_deref(),
    );
    emit_json("google status", json!(st))
}

fn revoke(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["vault", "vault-passphrase"])?;
    let vault_pass =
        resolve_vault_passphrase(parsed.has_flag("vault"), parsed.value("vault-passphrase"))?;
    let removed = revoke_google_token(
        Some(&default_token_path()),
        Some(std::path::Path::new(".pandora")),
        vault_pass.as_deref(),
    )
    .map_err(google_err)?;
    emit_json("google revoke", json!({ "revoked": removed }))
}

fn doctor() -> Result<CommandResult, CliError> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let token_file_exists = default_token_path().exists();
    let env_token_set = std::env::var("PANDORA_GOOGLE_ACCESS_TOKEN")
        .ok()
        .is_some_and(|v| !v.trim().is_empty());
    let dev_knowledge_key_set = std::env::var("DEVELOPERKNOWLEDGE_API_KEY")
        .ok()
        .is_some_and(|v| !v.trim().is_empty());
    let gemini_key_set = gemini_api_key_from_env().is_some();
    let vault_pass_set = std::env::var("PANDORA_GOOGLE_VAULT_PASSPHRASE")
        .ok()
        .or_else(|| std::env::var("PANDORA_MASTER_KEY").ok())
        .is_some_and(|v| !v.trim().is_empty());
    let agents_md_present = SkillEngine::load_project_agents_md(&cwd)
        .ok()
        .flatten()
        .is_some();
    let dot_agents_skills_count = SkillEngine::inspect_project_skills(&cwd)
        .map(|v| v.len())
        .unwrap_or(0);

    emit_json(
        "google doctor",
        json!({
            "google_workspace_token_file": token_file_exists,
            "google_access_token_env": env_token_set,
            "google_vault_passphrase_env": vault_pass_set,
            "developer_knowledge_api_key_env": dev_knowledge_key_set,
            "gemini_api_key_env": gemini_key_set,
            "project_agents_md_present": agents_md_present,
            "project_dot_agents_skills_count": dot_agents_skills_count,
        }),
    )
}

fn mcp_template() -> Result<CommandResult, CliError> {
    let snippet = google_workspace_mcp_config_snippet();
    emit_json("google mcp-template", snippet)
}

fn emit_json(op: &'static str, value: Value) -> Result<CommandResult, CliError> {
    let pretty = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    Ok(success(op, value, pretty))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn google_cli_mcp_template_live_setup_and_unknown_subcommand() {
        let ok = execute(&["mcp-template".to_string()]).unwrap();
        assert_eq!(ok.command, "google mcp-template");
        let live = execute(&[
            "live-setup".to_string(),
            "--model".to_string(),
            "gemini-2.5-flash".to_string(),
            "--modalities".to_string(),
            "TEXT,AUDIO".to_string(),
        ])
        .unwrap();
        assert_eq!(live.command, "google live-setup");
        assert_eq!(
            live.data["setup_frame"]["setup"]["model"],
            "models/gemini-2.5-flash"
        );
        let doc = execute(&["doctor".to_string()]).unwrap();
        assert_eq!(doc.command, "google doctor");
        let st = execute(&["status".to_string()]).unwrap();
        assert_eq!(st.command, "google status");
        let Err(err) = execute(&["unknown-op".to_string()]) else {
            panic!("expected unknown subcommand error");
        };
        assert!(err.message.contains("unknown google subcommand"));
    }
}
