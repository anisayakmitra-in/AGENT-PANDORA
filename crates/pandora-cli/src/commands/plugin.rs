use super::{load_config_storage, parse_options};
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::vertical_plugins::VerticalPluginRegistry;
use pandora_types::ConnectorProvider;
use serde_json::json;
use std::str::FromStr;

fn plugin_error(e: impl std::fmt::Display) -> CliError {
    CliError::execution(e.to_string(), json!({}))
}

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().ok_or_else(|| {
        CliError::usage("plugin requires 'list', 'inspect', 'enable', 'disable', or 'attach-app'")
    })?;

    match subcommand.as_str() {
        "list" => list(&args[1..]),
        "inspect" => inspect(&args[1..]),
        "enable" => set_enabled(&args[1..], true),
        "disable" => set_enabled(&args[1..], false),
        "attach-app" => attach_app(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown plugin command '{unknown}'"
        ))),
    }
}

fn list(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace"])?;
    let config = load_config_storage(&parsed)?;
    let reg = VerticalPluginRegistry::from_data_dir(config.data_dir());
    let packs = reg.list_packs().map_err(plugin_error)?;

    let mut lines = Vec::new();
    lines.push(format!(
        "{:<18} {:<10} {:<10} {:<28}",
        "PACK ID", "ENABLED", "VERIFIED", "APPS"
    ));
    lines.push("-".repeat(72));
    for p in &packs {
        let apps: Vec<&str> = p
            .app_connectors
            .iter()
            .map(ConnectorProvider::as_str)
            .collect();
        lines.push(format!(
            "{:<18} {:<10} {:<10} {:<28}",
            p.pack_id,
            p.enabled,
            p.verify_signature(),
            apps.join(",")
        ));
    }

    Ok(success(
        "plugin list",
        json!({ "packs": packs, "count": packs.len() }),
        lines.join("\n"),
    ))
}

fn inspect(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    let config = load_config_storage(&parsed)?;
    let reg = VerticalPluginRegistry::from_data_dir(config.data_dir());
    let pack_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("plugin inspect requires <pack_id> or --id <pack_id>"))?;
    let pack = reg.get_pack(pack_id).map_err(plugin_error)?;
    Ok(success(
        "plugin inspect",
        json!({ "pack": pack, "verified": pack.verify_signature() }),
        format!(
            "Pack '{}' [{}] enabled={} verified={} tools={:?}",
            pack.display_name,
            pack.pack_id,
            pack.enabled,
            pack.verify_signature(),
            pack.mcp_tools
        ),
    ))
}

fn set_enabled(args: &[String], enabled: bool) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    let config = load_config_storage(&parsed)?;
    let reg = VerticalPluginRegistry::from_data_dir(config.data_dir());
    let pack_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("plugin enable/disable requires <pack_id>"))?;
    let pack = reg.set_enabled(pack_id, enabled).map_err(plugin_error)?;
    Ok(success(
        if enabled {
            "plugin enable"
        } else {
            "plugin disable"
        },
        json!({ "pack": pack }),
        format!("Pack '{}' enabled={}", pack.pack_id, pack.enabled),
    ))
}

fn attach_app(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id", "app"])?;
    let config = load_config_storage(&parsed)?;
    let reg = VerticalPluginRegistry::from_data_dir(config.data_dir());
    let pack_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("plugin attach-app requires --id <pack_id>"))?;
    let raw_app = parsed
        .value("app")
        .or_else(|| parsed.positionals.get(1).map(String::as_str))
        .ok_or_else(|| CliError::usage("plugin attach-app requires --app <provider>"))?;
    let provider = ConnectorProvider::from_str(raw_app)
        .map_err(|_| CliError::usage(format!("unknown app provider '{raw_app}'")))?;
    let pack = reg.attach_app(pack_id, provider).map_err(plugin_error)?;
    Ok(success(
        "plugin attach-app",
        json!({ "pack": pack }),
        format!(
            "Attached app '{}' to vertical pack '{}'",
            provider.as_str(),
            pack.pack_id
        ),
    ))
}
