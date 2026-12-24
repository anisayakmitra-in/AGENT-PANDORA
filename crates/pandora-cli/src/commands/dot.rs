use super::{load_config_storage, parse_options};
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::dots::{DotActionKind, DotManager, DotRole};
use pandora_types::ConnectorProvider;
use serde_json::json;
use std::str::FromStr;

fn dot_error(e: impl std::fmt::Display) -> CliError {
    CliError::execution(e.to_string(), json!({}))
}

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().ok_or_else(|| {
        CliError::usage(
            "dot requires 'spawn', 'list', 'status', 'pause', 'resume', 'redirect', 'handoff', 'teach', 'approve', 'audit', or 'replay'",
        )
    })?;

    match subcommand.as_str() {
        "spawn" => spawn(&args[1..]),
        "list" => list(&args[1..]),
        "status" => status(&args[1..]),
        "pause" => pause(&args[1..]),
        "resume" => resume(&args[1..]),
        "redirect" => redirect(&args[1..]),
        "handoff" => handoff(&args[1..]),
        "teach" => teach(&args[1..]),
        "approve" => approve(&args[1..]),
        "audit" => audit(&args[1..]),
        "replay" => replay(&args[1..]),
        unknown => Err(CliError::usage(format!("unknown dot command '{unknown}'"))),
    }
}

fn spawn(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "id",
            "name",
            "role",
            "goal",
            "verticals",
            "apps",
        ],
    )?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());

    let dot_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("dot spawn requires --id <id>"))?;
    let name = parsed.value("name").unwrap_or(dot_id);
    let role = parsed
        .value("role")
        .map(DotRole::parse)
        .unwrap_or(DotRole::ChiefOfStaff);
    let goal = parsed
        .value("goal")
        .ok_or_else(|| CliError::usage("dot spawn requires --goal <goal>"))?;

    let verticals: Vec<String> = parsed
        .value("verticals")
        .map(|v| {
            v.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut apps = Vec::new();
    if let Some(raw_apps) = parsed.value("apps") {
        for item in raw_apps.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            let provider = ConnectorProvider::from_str(item)
                .map_err(|_| CliError::usage(format!("unknown app connector '{item}'")))?;
            apps.push(provider);
        }
    }

    let profile = mgr
        .spawn_dot(dot_id, name, role, goal, verticals, apps)
        .map_err(dot_error)?;

    Ok(success(
        "dot spawn",
        json!({ "dot": profile }),
        format!(
            "Spawned Dot '{}' ({}) [role={}, state={}]",
            profile.name,
            profile.dot_id,
            profile.role.as_str(),
            profile.state.as_str()
        ),
    ))
}

fn list(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace"])?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dots = mgr.list_dots().map_err(dot_error)?;

    let mut lines = Vec::new();
    lines.push(format!(
        "{:<16} {:<20} {:<16} {:<22} {:<8}",
        "DOT ID", "NAME", "ROLE", "STATE", "STEPS"
    ));
    lines.push("-".repeat(86));
    for d in &dots {
        lines.push(format!(
            "{:<16} {:<20} {:<16} {:<22} {:<8}",
            d.dot_id,
            d.name,
            d.role.as_str(),
            d.state.as_str(),
            d.flight_log.len()
        ));
    }

    Ok(success(
        "dot list",
        json!({ "dots": dots, "count": dots.len() }),
        lines.join("\n"),
    ))
}

fn status(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dot_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("dot status requires <id> or --id <id>"))?;
    let dot = mgr.get_dot(dot_id).map_err(dot_error)?;
    Ok(success(
        "dot status",
        json!({ "dot": dot }),
        format!(
            "Dot '{}' ({}) state={} goal=\"{}\" routines={} trace_entries={}",
            dot.name,
            dot.dot_id,
            dot.state.as_str(),
            dot.goal,
            dot.routines.len(),
            dot.flight_log.len()
        ),
    ))
}

fn pause(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id", "reason"])?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dot_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("dot pause requires <id> or --id <id>"))?;
    let reason = parsed.value("reason").unwrap_or("manual pause");
    let dot = mgr.pause_dot(dot_id, reason).map_err(dot_error)?;
    Ok(success(
        "dot pause",
        json!({ "dot": dot }),
        format!("Paused Dot '{}' ({})", dot.name, dot.dot_id),
    ))
}

fn resume(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dot_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("dot resume requires <id> or --id <id>"))?;
    let dot = mgr.resume_dot(dot_id).map_err(dot_error)?;
    Ok(success(
        "dot resume",
        json!({ "dot": dot }),
        format!("Resumed Dot '{}' ({})", dot.name, dot.dot_id),
    ))
}

fn redirect(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["config", "data-dir", "workspace", "id", "instruction"],
    )?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dot_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("dot redirect requires --id <id>"))?;
    let instruction = parsed
        .value("instruction")
        .or_else(|| parsed.positionals.get(1).map(String::as_str))
        .ok_or_else(|| CliError::usage("dot redirect requires --instruction <text>"))?;
    let dot = mgr.redirect_dot(dot_id, instruction).map_err(dot_error)?;
    Ok(success(
        "dot redirect",
        json!({ "dot": dot }),
        format!("Redirected Dot '{}' -> \"{}\"", dot.dot_id, dot.goal),
    ))
}

fn handoff(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["config", "data-dir", "workspace", "from", "to", "task"],
    )?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let from_dot = parsed
        .value("from")
        .ok_or_else(|| CliError::usage("dot handoff requires --from <dot_id>"))?;
    let to_dot = parsed
        .value("to")
        .ok_or_else(|| CliError::usage("dot handoff requires --to <dot_id>"))?;
    let task = parsed
        .value("task")
        .ok_or_else(|| CliError::usage("dot handoff requires --task <summary>"))?;
    let receipt = mgr
        .handoff_task(from_dot, to_dot, task)
        .map_err(dot_error)?;
    Ok(success(
        "dot handoff",
        json!({ "handoff": receipt }),
        format!(
            "Handoff {} -> {} ({}): {}",
            receipt.from_dot, receipt.to_dot, receipt.handoff_id, receipt.task_summary
        ),
    ))
}

fn teach(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "id",
            "name",
            "steps",
            "cron",
        ],
    )?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dot_id = parsed
        .value("id")
        .ok_or_else(|| CliError::usage("dot teach requires --id <dot_id>"))?;
    let name = parsed
        .value("name")
        .ok_or_else(|| CliError::usage("dot teach requires --name <routine_name>"))?;
    let raw_steps = parsed
        .value("steps")
        .ok_or_else(|| CliError::usage("dot teach requires --steps <step1|step2|...>"))?;
    let steps: Vec<String> = raw_steps
        .split('|')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let cron = parsed.value("cron").map(str::to_string);
    let routine = mgr
        .teach_routine(dot_id, name, steps, cron)
        .map_err(dot_error)?;
    Ok(success(
        "dot teach",
        json!({ "routine": routine }),
        format!(
            "Compiled & signed routine '{}' ({}) [verified={}]",
            routine.name,
            routine.routine_id,
            routine.verify_signature()
        ),
    ))
}

fn approve(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id", "action"])?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dot_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("dot approve requires <id> or --id <id>"))?;
    let dot = mgr.approve_takeover(dot_id).map_err(dot_error)?;
    let _ = DotActionKind::ReadOnly;
    Ok(success(
        "dot approve",
        json!({ "dot": dot }),
        format!("Approved pending takeover for Dot '{}'", dot.dot_id),
    ))
}

fn audit(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dot_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("dot audit requires <id> or --id <id>"))?;
    let valid = mgr.verify_flight_log(dot_id).map_err(dot_error)?;
    let dot = mgr.get_dot(dot_id).map_err(dot_error)?;
    Ok(success(
        "dot audit",
        json!({
            "dot_id": dot.dot_id,
            "verified": valid,
            "entries": dot.flight_log.len(),
            "flight_log": dot.flight_log,
        }),
        format!(
            "Flight-Recorder for '{}': verified={} ({} signed entries)",
            dot.dot_id,
            valid,
            dot.flight_log.len()
        ),
    ))
}

fn replay(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id", "from-seq"])?;
    let config = load_config_storage(&parsed)?;
    let mgr = DotManager::from_data_dir(config.data_dir());
    let dot_id = parsed
        .value("id")
        .or_else(|| parsed.positionals.first().map(String::as_str))
        .ok_or_else(|| CliError::usage("dot replay requires <id> or --id <id>"))?;
    let seq: u64 = parsed
        .value("from-seq")
        .unwrap_or("0")
        .parse()
        .map_err(|_| CliError::usage("--from-seq must be a non-negative integer"))?;
    let entries = mgr.replay_from_step(dot_id, seq).map_err(dot_error)?;
    Ok(success(
        "dot replay",
        json!({ "dot_id": dot_id, "from_seq": seq, "entries": entries }),
        format!("Verified replay from seq={seq}: {} entries", entries.len()),
    ))
}
