use crate::output::{CliError, CommandResult, success};
use pandora_runtime::patch_tx::PatchTxEngine;
use serde_json::json;
use std::path::PathBuf;

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args.first().map_or("list", String::as_str);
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
        "readiness" => {
            let tx_id = rest
                .first()
                .ok_or_else(|| CliError::usage("usage: pandora tx readiness <tx-id> [dir]"))?;
            let root = parse_root_arg(&rest[1..]);
            let engine = PatchTxEngine::new(&root);
            let conflicts = engine
                .verify_rollback_readiness(tx_id)
                .map_err(|e| CliError::execution(e, json!({ "tx_id": tx_id })))?;
            let ready = conflicts.is_empty();
            let text = if ready {
                format!("Transaction {tx_id} is clean and ready for rollback.")
            } else {
                format!(
                    "Transaction {tx_id} has {} post-tx divergence(s): {}",
                    conflicts.len(),
                    conflicts.join(", ")
                )
            };
            Ok(success(
                "tx.readiness",
                json!({
                    "tx_id": tx_id,
                    "ready": ready,
                    "conflicts": conflicts,
                }),
                text,
            ))
        }
        _ => Err(CliError::usage(
            "usage: pandora tx <list|inspect <tx-id>|readiness <tx-id>|rollback <tx-id>> [dir]",
        )),
    }
}

fn parse_root_arg(args: &[String]) -> PathBuf {
    args.first().map_or_else(
        || std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        PathBuf::from,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use pandora_runtime::patch_tx::{PatchOp, PatchTransaction};

    #[test]
    fn tx_readiness_reports_clean_then_diverged_after_external_edit() {
        let tmp = std::env::temp_dir().join(format!("pandora-cli-tx-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("create tmp");

        let engine = PatchTxEngine::new(&tmp);
        engine
            .apply(&PatchTransaction {
                tx_id: "tx-cli-1".to_string(),
                description: "test".to_string(),
                ops: vec![PatchOp::Create {
                    rel_path: "a.txt".to_string(),
                    content: "hello".to_string(),
                }],
            })
            .expect("apply ok");

        let root_str = tmp.to_string_lossy().to_string();
        let clean = execute(&["readiness".into(), "tx-cli-1".into(), root_str.clone()])
            .expect("readiness clean");
        assert_eq!(clean.data["ready"], json!(true));

        std::fs::write(tmp.join("a.txt"), "mutated").expect("mutate");
        let dirty =
            execute(&["readiness".into(), "tx-cli-1".into(), root_str]).expect("readiness dirty");
        assert_eq!(dirty.data["ready"], json!(false));

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
