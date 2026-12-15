use super::{load_config_storage, parse_options, require_config_file, session_store};
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::{
    ConnectorEngine, GoogleWorkspaceClient, GoogleWorkspaceConfig, accept_loopback_oauth_callback,
    bind_loopback_callback_listener, google_workspace_mcp_config_snippet,
    resolve_google_access_token, save_google_token,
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

fn make_client(explicit_token: Option<&str>) -> Result<GoogleWorkspaceClient, CliError> {
    let token = resolve_google_access_token(
        explicit_token,
        Some(&default_token_path()),
        &GoogleWorkspaceConfig::default(),
    )
    .map_err(|e| CliError::usage(e.to_string()))?;
    GoogleWorkspaceClient::new(token).map_err(google_err)
}

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args.first().ok_or_else(|| {
        CliError::usage(
            "google requires 'auth', 'exchange', 'gmail', 'calendar', 'drive', 'docs', 'sheets', or 'mcp-template'",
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
    save_google_token(&token_path, &session.client_id, &token).map_err(google_err)?;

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
            "token_store": token_path.display().to_string(),
        }),
        format!(
            "Google OAuth connected (connector: {}). Token saved to {}.",
            record.connector_id,
            token_path.display()
        ),
    ))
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
        return finish_google_exchange(&store, &session, parsed.value("client-secret"), &code);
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
        ],
    )?;
    let config = load_config_storage(&parsed)?;
    require_config_file(&config)?;
    let store = session_store(&config)?;
    let session_id = parsed
        .value("session")
        .ok_or_else(|| CliError::usage("google exchange requires --session <ID>"))?;
    let _client_id = parsed
        .value("client-id")
        .ok_or_else(|| CliError::usage("google exchange requires --client-id <ID>"))?;
    let code = parsed
        .value("code")
        .ok_or_else(|| CliError::usage("google exchange requires --code <AUTH_CODE>"))?;
    let session = store
        .get_connector_session(session_id)
        .map_err(google_err)?
        .ok_or_else(|| {
            CliError::execution(format!("session '{session_id}' not found"), json!({}))
        })?;

    finish_google_exchange(&store, &session, parsed.value("client-secret"), code)
}

fn gmail(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args
        .first()
        .ok_or_else(|| CliError::usage("google gmail requires 'list', 'read', or 'send'"))?;
    match sub.as_str() {
        "list" => {
            let parsed = parse_options(&args[1..], &["token", "query", "max"])?;
            let max = parsed
                .value("max")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(10);
            let res = make_client(parsed.value("token"))?
                .gmail_list_messages(parsed.value("query"), max)
                .map_err(google_err)?;
            emit_json("google gmail list", res)
        }
        "read" => {
            let parsed = parse_options(&args[1..], &["token", "id"])?;
            let id = parsed
                .value("id")
                .ok_or_else(|| CliError::usage("google gmail read requires --id <MESSAGE_ID>"))?;
            let res = make_client(parsed.value("token"))?
                .gmail_get_message(id)
                .map_err(google_err)?;
            emit_json("google gmail read", res)
        }
        "send" => {
            let parsed = parse_options(&args[1..], &["token", "to", "subject", "body"])?;
            let to = parsed
                .value("to")
                .ok_or_else(|| CliError::usage("google gmail send requires --to <EMAIL>"))?;
            let subject = parsed
                .value("subject")
                .ok_or_else(|| CliError::usage("google gmail send requires --subject <SUBJECT>"))?;
            let body = parsed
                .value("body")
                .ok_or_else(|| CliError::usage("google gmail send requires --body <BODY>"))?;
            let res = make_client(parsed.value("token"))?
                .gmail_send_message(to, subject, body)
                .map_err(google_err)?;
            emit_json("google gmail send", res)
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
            let parsed = parse_options(&args[1..], &["token", "calendar-id", "time-min", "max"])?;
            let cal_id = parsed.value("calendar-id").unwrap_or("primary");
            let max = parsed
                .value("max")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(10);
            let res = make_client(parsed.value("token"))?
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
            let res = make_client(parsed.value("token"))?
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
            let parsed = parse_options(&args[1..], &["token", "query", "max"])?;
            let max = parsed
                .value("max")
                .and_then(|v| v.parse::<u32>().ok())
                .unwrap_or(10);
            let res = make_client(parsed.value("token"))?
                .drive_search_files(parsed.value("query"), max)
                .map_err(google_err)?;
            emit_json("google drive search", res)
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
            let parsed = parse_options(&args[1..], &["token", "id"])?;
            let id = parsed
                .value("id")
                .ok_or_else(|| CliError::usage("google docs read requires --id <DOC_ID>"))?;
            let res = make_client(parsed.value("token"))?
                .docs_get_document(id)
                .map_err(google_err)?;
            emit_json("google docs read", res)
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
            let parsed = parse_options(&args[1..], &["token", "id", "range"])?;
            let id = parsed
                .value("id")
                .ok_or_else(|| CliError::usage("google sheets read requires --id <SHEET_ID>"))?;
            let range = parsed.value("range").unwrap_or("A1:Z50");
            let res = make_client(parsed.value("token"))?
                .sheets_get_values(id, range)
                .map_err(google_err)?;
            emit_json("google sheets read", res)
        }
        other => Err(CliError::usage(format!(
            "unknown google sheets subcommand '{other}'"
        ))),
    }
}

fn mcp_template() -> Result<CommandResult, CliError> {
    let snippet = google_workspace_mcp_config_snippet();
    emit_json("google mcp-template", snippet)
}

fn emit_json(op: &'static str, value: Value) -> Result<CommandResult, CliError> {
    let pretty = serde_json::to_string_pretty(&value).unwrap_or_else(|_| value.to_string());
    Ok(success(op, value, pretty))
}
