use super::parse_options;
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::gecko_browser::{
    DEFAULT_TOR_BROWSER_SOCKS_PORT, DEFAULT_TOR_SOCKS_PORT, GeckoHardenedProfile,
    HumanDarkWebPermit, detect_gecko_binary, sanitize_html_to_text, validate_target_url,
};
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

fn browser_error(e: impl std::fmt::Display) -> CliError {
    CliError::execution(e.to_string(), json!({}))
}

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().ok_or_else(|| {
        CliError::usage("browser requires 'check-url', 'profile', 'sanitize', or 'permit'")
    })?;

    match subcommand.as_str() {
        "check-url" => check_url(&args[1..]),
        "profile" => profile(&args[1..]),
        "sanitize" => sanitize(&args[1..]),
        "permit" => permit(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown browser command '{unknown}'"
        ))),
    }
}

fn check_url(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "url"])?;
    let raw_url = parsed
        .value("url")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("browser check-url requires <url> or --url <url>"))?;
    let validated = validate_target_url(raw_url).map_err(browser_error)?;
    Ok(success(
        "browser check-url",
        json!({ "validated": validated }),
        format!(
            "Validated URL: {} (host={}, port={}, onion={})",
            validated.canonical_url, validated.host, validated.port, validated.is_onion_v3
        ),
    ))
}

fn profile(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "socks-port"])?;
    let mut prof = GeckoHardenedProfile::default();
    if let Some(port_str) = parsed.value("socks-port") {
        prof.socks_proxy_port = port_str
            .parse::<u16>()
            .map_err(|_| CliError::usage("--socks-port must be a valid u16 port"))?;
    }
    let gecko_bin = detect_gecko_binary().map(|p| p.display().to_string());
    let user_js = prof.render_user_js();
    Ok(success(
        "browser profile",
        json!({
            "gecko_binary": gecko_bin,
            "default_tor_socks_port": DEFAULT_TOR_SOCKS_PORT,
            "default_tor_browser_socks_port": DEFAULT_TOR_BROWSER_SOCKS_PORT,
            "profile": prof,
            "user_js": user_js,
        }),
        format!(
            "Gecko binary: {:?}, Tor SOCKS5 port: {}, hardened user.js: {} bytes",
            gecko_bin,
            prof.socks_proxy_port,
            user_js.len()
        ),
    ))
}

fn sanitize(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "html"])?;
    let html = parsed
        .value("html")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("browser sanitize requires --html <html>"))?;
    let page = sanitize_html_to_text(html);
    Ok(success(
        "browser sanitize",
        json!({ "sanitized": page }),
        format!(
            "Sanitized text ({} chars, {} links): {}",
            page.text.len(),
            page.safe_links.len(),
            page.text
        ),
    ))
}

fn permit(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "url",
            "operator",
            "reason",
            "ttl",
        ],
    )?;
    let raw_url = parsed
        .value("url")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("browser permit requires --url <url>"))?;
    let operator = parsed.value("operator").unwrap_or("human-operator");
    let reason = parsed.value("reason").unwrap_or("human-approved fetch");
    let ttl: u64 = parsed
        .value("ttl")
        .unwrap_or("300")
        .parse()
        .map_err(|_| CliError::usage("--ttl must be seconds (u64)"))?;

    let validated = validate_target_url(raw_url).map_err(browser_error)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let permit = HumanDarkWebPermit::new(
        &validated.canonical_url,
        operator,
        reason,
        now,
        now.saturating_add(ttl.max(1)),
    )
    .map_err(browser_error)?;

    Ok(success(
        "browser permit",
        json!({ "permit": permit }),
        format!(
            "Issued HumanDarkWebPermit (approver={}) for {} (expires_at={})",
            permit.approver_id, permit.canonical_url, permit.expires_at_epoch
        ),
    ))
}
