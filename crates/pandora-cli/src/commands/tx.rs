use crate::output::{CliError, CommandResult, success};
use pandora_runtime::patch_tx::PatchTxEngine;
use serde_json::json;
use std::path::PathBuf;

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args.first().map(String::as_str).unwrap_or("list");
    let rest = if args.is_empty() { args } else { &args[1..] };

    match sub {
        "list" => {
            let root = parse_root_arg(rest);
            let engine = PatchTxEngine::new(&root);
            let items = engine
                .list()
                .map_err(|e| CliError::execution(e, json!({})))?;
            let summary = if items.is_empty() {
                "No patch transactions recorded.".to_string()
            } else {
                items
                    .iter()
                    .map(|it| {
                        format!(
                            "{} [{}] ({} file(s)) — {}",
                            it.tx_id,
                            it.status,
                            it.files_changed.len(),
                            it.description
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            Ok(success(
                "tx.list",
                json!({ "workspace": root, "transactions": items }),
                summary,
            ))
        }
        "inspect" => {
            let tx_id = rest
                .first()
                .ok_or_else(|| CliError::usage("usage: pandora tx inspect <tx-id> [dir]"))?;
            let root = parse_root_arg(&rest[1..]);
            let engine = PatchTxEngine::new(&root);
            let receipt = engine
                .inspect(tx_id)
                .map_err(|e| CliError::execution(e, json!({ "tx_id": tx_id })))?;
            Ok(success(
                "tx.inspect",
                json!({ "receipt": receipt }),
                format!(
                    "{} [{}] — {}\n{}",
                    receipt.tx_id, receipt.status, receipt.description, receipt.unified_diff
                ),
            ))
        }
        "rollback" => {
            let tx_id = rest
                .first()
                .ok_or_else(|| CliError::usage("usage: pandora tx rollback <tx-id> [dir]"))?;
            let root = parse_root_arg(&rest[1..]);
            let engine = PatchTxEngine::new(&root);
            let receipt = engine
                .rollback(tx_id)
                .map_err(|e| CliError::execution(e, json!({ "tx_id": tx_id })))?;
            Ok(success(
                "tx.rollback",
                json!({ "receipt": receipt }),
                format!(
                    "Rolled back {} ({} file(s) restored).",
                    receipt.tx_id,
                    receipt.files_changed.len()
                ),
            ))
        }
        _ => Err(CliError::usage(
            "usage: pandora tx <list|inspect <tx-id>|rollback <tx-id>> [dir]",
        )),
    }
}

fn parse_root_arg(args: &[String]) -> PathBuf {
    args.first()
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
}
