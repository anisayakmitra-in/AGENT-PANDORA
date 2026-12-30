//! CLI surface for the consolidated 28-module defensive SANJAY OS layer (`pandora sanjay`).

use crate::output::{CliError, CommandResult, success};
use pandora_runtime::panoptikon::ArgosCollector;
use pandora_runtime::sanjay::governance::DualKeyAuthorization;
use pandora_runtime::sanjay::intel::IntelEngine;
use pandora_runtime::sanjay::{ALL_SANJAY_MODULES, AutonomyTier, ModuleHealth, SanjayKernel};
use serde_json::json;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args.first().map(String::as_str).unwrap_or("list");
    let rest = if args.is_empty() { &[] } else { &args[1..] };
    match sub {
        "list" => cmd_list(),
        "cop" => cmd_cop(rest),
        "pafm" => cmd_pafm(rest),
        "gate" => cmd_gate(rest),
        "babel" => cmd_babel(rest),
        "reliability" => cmd_reliability(rest),
        "settling" => cmd_settling(rest),
        "decontaminate" => cmd_decontaminate(rest),
        "-h" | "--help" | "help" => Ok(success("sanjay", json!({ "usage": usage() }), usage())),
        other => Err(CliError::usage(format!(
            "unknown sanjay subcommand '{other}'\n{}",
            usage()
        ))),
    }
}

fn usage() -> &'static str {
    "usage: pandora sanjay <list|cop|pafm|gate|babel|reliability|settling|decontaminate> [options]\n\
     \n\
     subcommands:\n\
       list                                          List all 28 SANJAY modules across 7 engines\n\
       cop [--workspace <path>]                      Run integrated PANOPTIKON + SANJAY ZACH COP\n\
       pafm [--impaired <n>]                         Evaluate PARAGON PAFM cascade fallback & recovery order\n\
       gate --tier <t1|t2|t3> --action <text> [opts] Evaluate Rudra's Wraith T1/T2/T3 + Devil's Advocate gate\n\
       babel --text <text>                           Normalize Indic/Banglish/Hinglish text via Babel Engine\n\
       reliability --tools <csv> [--tokens <n>]      Run arXiv:2603.29231v1 MOP entropy & circuit-breaker check\n\
       settling [--hashes <csv>] [--window <n>]      Detect agentic loop fixed-point settling across state hashes\n\
       decontaminate [--turns-json <json>]           Strip failed attempt turns via arXiv:2605.08563 Retry Decontamination"
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn flag_value<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    args.windows(2)
        .find(|w| w[0] == flag)
        .map(|w| w[1].as_str())
}

fn cmd_list() -> Result<CommandResult, CliError> {
    let mut lines = vec![format!(
        "{:<4} {:<30} {:<26} {:<14} {:<14}",
        "#", "MODULE", "LAYER", "ENGINE", "MODE"
    )];
    for m in ALL_SANJAY_MODULES {
        lines.push(format!(
            "{:<4} {:<30} {:<26} {:<14} {:<14}",
            m.number,
            m.name,
            m.layer.as_str(),
            m.engine_file,
            m.software_mode
        ));
    }
    let payload = serde_json::to_value(ALL_SANJAY_MODULES).map_err(|e| {
        CliError::configuration(
            format!("failed to serialize sanjay catalog: {e}"),
            json!({}),
        )
    })?;
    Ok(success(
        "sanjay.list",
        json!({ "modules": payload }),
        lines.join("\n"),
    ))
}

fn cmd_cop(args: &[String]) -> Result<CommandResult, CliError> {
    let workspace = flag_value(args, "--workspace")
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    let ctx = ArgosCollector::collect(&workspace);
    let mut kernel = SanjayKernel::default();
    let bundle = kernel.inspect_workspace_with_panoptikon(
        &ctx,
        "workspace_cop_inspection",
        None,
        false,
        now_unix(),
    );
    let text = format!(
        "=== ZEUS-ATHENA COMMAND HUB (Z.A.C.H.) — UNIFIED COP ===\n\
         Modules: {}/{} healthy | Impaired: {} | PAFM: {}\n\
         PANOPTIKON: {:?} (score {}/1000, blocked={}, warned={})\n\
         NARAD Critical Alerts: {} | Anubis Ledger: {} entries (chain_valid={})\n\
         ARES Advisory: {}\n\
         Rudra Gate: tier={:?} allowed={} ({})\n\
         Thoth XAI: {}",
        bundle.cop.healthy_modules,
        bundle.cop.total_modules,
        bundle.cop.impaired_modules,
        if bundle.cop.pafm_active {
            "ACTIVE"
        } else {
            "standby"
        },
        bundle.panoptikon_report.overall_status,
        bundle.panoptikon_report.panoptes_score,
        bundle.panoptikon_report.blocked,
        bundle.panoptikon_report.warned,
        bundle.cop.critical_alerts,
        bundle.cop.anubis_ledger_entries,
        bundle.cop.anubis_chain_valid,
        bundle.ares.advisory_summary,
        bundle.gate.tier,
        bundle.gate.allowed,
        bundle.gate.reason,
        bundle.rationale.summary
    );
    let payload = serde_json::to_value(&bundle).map_err(|e| {
        CliError::configuration(
            format!("failed to serialize ZACH COP bundle: {e}"),
            json!({}),
        )
    })?;
    Ok(success("sanjay.cop", payload, text))
}

fn cmd_pafm(args: &[String]) -> Result<CommandResult, CliError> {
    let impaired: usize = flag_value(args, "--impaired")
        .map(|v| {
            v.parse::<usize>()
                .map_err(|_| CliError::usage(format!("invalid --impaired value '{v}'")))
        })
        .transpose()?
        .unwrap_or(12);
    let mut kernel = SanjayKernel::default();
    for spec in ALL_SANJAY_MODULES
        .iter()
        .take(impaired.min(ALL_SANJAY_MODULES.len()))
    {
        kernel.bus.set_module_health(spec.id, ModuleHealth::Offline);
    }
    let status = kernel.evaluate_pafm(now_unix());
    let order: Vec<&str> = status
        .recovery_queue
        .iter()
        .map(|m| m.spec().name)
        .collect();
    let text = format!(
        "PARAGON PAFM: {} ({}/{} impaired = {:.1}%, T3 suspended={})\nPriority Recovery Queue: {}",
        if status.active { "ENGAGED" } else { "STANDBY" },
        status.impaired_count,
        status.total_modules,
        status.impaired_ratio * 100.0,
        status.t3_suspended,
        order.join(" -> ")
    );
    let payload = serde_json::to_value(&status).map_err(|e| {
        CliError::configuration(format!("failed to serialize PAFM status: {e}"), json!({}))
    })?;
    Ok(success("sanjay.pafm", payload, text))
}

fn cmd_gate(args: &[String]) -> Result<CommandResult, CliError> {
    let tier = match flag_value(args, "--tier").unwrap_or("t3") {
        "t1" | "T1" => AutonomyTier::T1Autonomous,
        "t2" | "T2" => AutonomyTier::T2Timeout,
        "t3" | "T3" => AutonomyTier::T3HumanOnly,
        other => {
            return Err(CliError::usage(format!(
                "invalid --tier '{other}' (expected t1, t2, or t3)"
            )));
        }
    };
    let action = flag_value(args, "--action").unwrap_or("unspecified_action");
    let presence: f32 = flag_value(args, "--presence")
        .map(|v| {
            v.parse::<f32>()
                .map_err(|_| CliError::usage(format!("invalid --presence '{v}'")))
        })
        .transpose()?
        .unwrap_or(0.0);
    let elapsed: u64 = flag_value(args, "--elapsed")
        .map(|v| {
            v.parse::<u64>()
                .map_err(|_| CliError::usage(format!("invalid --elapsed '{v}'")))
        })
        .transpose()?
        .unwrap_or(0);
    let ack_da = has_flag(args, "--ack-da");
    let dual_key = match (flag_value(args, "--op1"), flag_value(args, "--op2")) {
        (Some(op1), Some(op2)) => Some(DualKeyAuthorization {
            primary_operator_id: op1.to_owned(),
            secondary_operator_id: op2.to_owned(),
            primary_key_digest: format!("key-primary-{op1}-000000000000"),
            secondary_key_digest: format!("key-secondary-{op2}-111111111111"),
            authorized_unix: now_unix(),
        }),
        _ => None,
    };

    let kernel = SanjayKernel::default();
    let decision = kernel.governance.evaluate_gate(
        tier,
        action,
        presence,
        elapsed,
        false,
        dual_key.as_ref(),
        ack_da,
    );
    let mut text = format!(
        "Rudra Gate [{:?}]: {} — {}",
        decision.tier,
        if decision.allowed {
            "ALLOWED"
        } else {
            "BLOCKED"
        },
        decision.reason
    );
    if let Some(da) = &decision.devils_advocate {
        text.push_str(&format!(
            "\nDevil's Advocate Alternative: {}",
            da.safer_alternative
        ));
    }
    let payload = serde_json::to_value(&decision).map_err(|e| {
        CliError::configuration(format!("failed to serialize gate decision: {e}"), json!({}))
    })?;
    Ok(success("sanjay.gate", payload, text))
}

fn cmd_babel(args: &[String]) -> Result<CommandResult, CliError> {
    if has_flag(args, "--list") {
        let langs = IntelEngine::supported_babel_languages();
        let text = format!(
            "Babel Engine (#13) — {} supported languages/scripts:\n{}",
            langs.len(),
            langs.join(", ")
        );
        return Ok(success(
            "sanjay.babel.list",
            json!({ "count": langs.len(), "languages": langs }),
            text,
        ));
    }
    let text = flag_value(args, "--text")
        .ok_or_else(|| CliError::usage("missing required --text <text> (or --list) argument"))?;
    let normalized = IntelEngine::normalize_babel(text);
    let summary = format!(
        "Dialect: {} | Halt: {} | Tokens: {}",
        normalized.detected_script_or_dialect,
        normalized.is_halt_intent(),
        normalized.normalized_tokens.join(", ")
    );
    let mut payload = serde_json::to_value(&normalized).map_err(|e| {
        CliError::configuration(format!("failed to serialize babel output: {e}"), json!({}))
    })?;
    if let Some(obj) = payload.as_object_mut() {
        obj.insert(
            "is_halt_intent".to_string(),
            json!(normalized.is_halt_intent()),
        );
    }
    Ok(success("sanjay.babel", payload, summary))
}

fn cmd_reliability(args: &[String]) -> Result<CommandResult, CliError> {
    let tools_csv = flag_value(args, "--tools").unwrap_or(
        "read_file,read_file,read_file,read_file,read_file,read_file,write_file,run_command,web_search,list_directory",
    );
    let tokens_per_step: u64 = flag_value(args, "--tokens")
        .map(|v| {
            v.parse::<u64>()
                .map_err(|_| CliError::usage(format!("invalid --tokens value '{v}'")))
        })
        .transpose()?
        .unwrap_or(2_000);
    let tools: Vec<String> = tools_csv
        .split(',')
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .collect();
    let mop_step = pandora_runtime::reliability_science::detect_meltdown_onset(
        &tools,
        pandora_runtime::reliability_science::DEFAULT_MOP_WINDOW,
        pandora_runtime::reliability_science::CALIBRATED_MOP_THETA_H,
        pandora_runtime::reliability_science::CALIBRATED_MOP_DELTA,
    );
    let mut kernel = SanjayKernel::default();
    let mut last_intervention =
        pandora_runtime::reliability_science::ReliabilityIntervention::Continue;
    let base_ts = now_unix();
    for (idx, tool) in tools.iter().enumerate() {
        let res = kernel.monitor_agent_step(
            tool,
            &format!("arg-{idx}"),
            tokens_per_step,
            base_ts + idx as u64,
        );
        if res != pandora_runtime::reliability_science::ReliabilityIntervention::Continue {
            last_intervention = res;
        }
    }
    let text = format!(
        "Reliability Science (arXiv:2603.29231v1): steps={} tokens={} remaining_budget={} entropy={:.3} mop_step={:?} resets={} last_intervention={:?}",
        tools.len(),
        kernel.reliability.cumulative_input_tokens(),
        kernel.reliability.remaining_token_budget(),
        kernel.reliability.latest_entropy_bits(),
        mop_step,
        kernel.reliability.resets_triggered(),
        last_intervention
    );
    let payload = json!({
        "steps": tools.len(),
        "cumulative_input_tokens": kernel.reliability.cumulative_input_tokens(),
        "remaining_token_budget": kernel.reliability.remaining_token_budget(),
        "latest_entropy_bits": kernel.reliability.latest_entropy_bits(),
        "mop_onset_step": mop_step,
        "resets_triggered": kernel.reliability.resets_triggered(),
        "last_intervention": last_intervention,
        "anubis_chain_valid": kernel.resilience.verify_ledger_chain(),
    });
    Ok(success("sanjay.reliability", payload, text))
}

fn cmd_settling(args: &[String]) -> Result<CommandResult, CliError> {
    let hashes_csv = flag_value(args, "--hashes").unwrap_or("h1,h2,h1,h2,h1");
    let window: usize = flag_value(args, "--window")
        .map(|v| {
            v.parse::<usize>()
                .map_err(|_| CliError::usage(format!("invalid --window value '{v}'")))
        })
        .transpose()?
        .unwrap_or(4);
    let hashes: Vec<&str> = hashes_csv
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    let mut detector = pandora_runtime::reliability_science::SettlingDetector::new(window);
    let mut settled_at_step: Option<usize> = None;
    for (idx, h) in hashes.iter().enumerate() {
        if detector.observe_state_hash(*h) && settled_at_step.is_none() {
            settled_at_step = Some(idx);
        }
    }
    let settled = settled_at_step.is_some();
    let text = format!(
        "SettlingDetector(window={}): observations={} settled={} settled_at_step={:?}",
        window.max(4),
        hashes.len(),
        settled,
        settled_at_step
    );
    Ok(success(
        "sanjay.settling",
        json!({
            "window": window.max(4),
            "observations": hashes.len(),
            "settled": settled,
            "settled_at_step": settled_at_step,
        }),
        text,
    ))
}

fn cmd_decontaminate(args: &[String]) -> Result<CommandResult, CliError> {
    use pandora_runtime::reliability_science::{
        AgentRewindCheckpoint, TurnRecord, decontaminate_retry_history,
    };
    let turns: Vec<TurnRecord> = if let Some(raw_json) = flag_value(args, "--turns-json") {
        serde_json::from_str(raw_json)
            .map_err(|e| CliError::usage(format!("invalid --turns-json payload: {e}")))?
    } else {
        vec![
            TurnRecord {
                turn_index: 0,
                content: "Inspect Cargo.toml workspace members".to_string(),
                failed_attempt: false,
                failure_constraint: None,
            },
            TurnRecord {
                turn_index: 1,
                content: "Call deprecated /v1/legacy endpoint".to_string(),
                failed_attempt: true,
                failure_constraint: Some("Avoid /v1/legacy; use /api/reliability".to_string()),
            },
            TurnRecord {
                turn_index: 2,
                content: "Verify schema alignment in pandora-runtime".to_string(),
                failed_attempt: false,
                failure_constraint: None,
            },
        ]
    };
    let (clean, constraints) = decontaminate_retry_history(&turns);
    let checkpoint = AgentRewindCheckpoint {
        checkpoint_id: format!("rewind-{}", now_unix()),
        step: clean.len(),
        workspace_merkle_root: "verified-clean-root".to_string(),
        verified_turn_count: clean.len(),
        avoid_constraints: constraints.clone(),
    };
    let text = format!(
        "Retry Decontamination (arXiv:2605.08563): input_turns={} clean_turns={} extracted_constraints={}",
        turns.len(),
        clean.len(),
        constraints.len()
    );
    Ok(success(
        "sanjay.decontaminate",
        json!({
            "input_turns": turns.len(),
            "clean_turns": clean,
            "extracted_constraints": constraints,
            "rewind_checkpoint": checkpoint,
        }),
        text,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanjay_cli_list_pafm_gate_babel_and_reliability_work() {
        assert!(execute(&["list".into()]).is_ok());
        assert!(execute(&["pafm".into(), "--impaired".into(), "12".into()]).is_ok());
        assert!(
            execute(&[
                "gate".into(),
                "--tier".into(),
                "t3".into(),
                "--action".into(),
                "deploy".into(),
            ])
            .is_ok()
        );
        assert!(execute(&["babel".into(), "--text".into(), "Thamo status dekh".into()]).is_ok());
        assert!(execute(&["reliability".into()]).is_ok());
        let settled = execute(&[
            "settling".into(),
            "--hashes".into(),
            "a,b,a,b".into(),
            "--window".into(),
            "4".into(),
        ])
        .expect("settling should succeed");
        assert_eq!(settled.data["settled"], json!(true));
        let decontam = execute(&["decontaminate".into()]).expect("decontaminate should succeed");
        assert_eq!(decontam.data["input_turns"], json!(3));
    }
}
