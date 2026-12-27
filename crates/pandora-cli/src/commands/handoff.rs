use crate::output::{CliError, CommandResult, success};
use pandora_runtime::acp_harness::detect_acp_harnesses;
use pandora_runtime::handoff::HandoffStore;
use serde_json::json;
use std::path::PathBuf;

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args.first().map(String::as_str).unwrap_or("list");
    let rest = if args.is_empty() { args } else { &args[1..] };

    match sub {
        "list" => {
            let root = parse_root_arg(rest);
            let items = HandoffStore::new(&root)
                .list()
                .map_err(|e| CliError::execution(e, json!({})))?;
            let summary = if items.is_empty() {
                "No harness handoff packets recorded.".to_string()
            } else {
                items
                    .iter()
                    .map(|p| {
                        format!(
                            "{}: {} -> {} — {}",
                            p.handoff_id, p.from_harness, p.to_harness, p.goal
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok(success(
                "handoff.list",
                json!({ "workspace": root, "handoffs": items }),
                summary,
            ))
        }
        "inspect" => {
            let id = rest
                .first()
                .ok_or_else(|| CliError::usage("usage: pandora handoff inspect <id> [dir]"))?;
            let root = parse_root_arg(&rest[1..]);
            let packet = HandoffStore::new(&root)
                .load(id)
                .map_err(|e| CliError::execution(e, json!({ "handoff_id": id })))?;
            Ok(success(
                "handoff.inspect",
                json!({ "handoff": packet }),
                format!(
                    "{}: {} -> {} (sha256: {}) — {}",
                    packet.handoff_id,
                    packet.from_harness,
                    packet.to_harness,
                    packet.integrity_sha256,
                    packet.goal
                ),
            ))
        }
        "harnesses" => {
            let statuses = detect_acp_harnesses();
            let summary = statuses
                .iter()
                .map(|s| {
                    let state = if s.installed { "installed" } else { "missing" };
                    format!("{} ({}) — {state}", s.spec.display_name, s.spec.id)
                })
                .collect::<Vec<_>>()
                .join("\n");
            Ok(success(
                "handoff.harnesses",
                json!({ "harnesses": statuses }),
                summary,
            ))
        }
        _ => Err(CliError::usage(
            "usage: pandora handoff <list|inspect <id>|harnesses> [dir]",
        )),
    }
}

fn parse_root_arg(args: &[String]) -> PathBuf {
    args.first()
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}
