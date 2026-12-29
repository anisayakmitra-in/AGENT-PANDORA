//! PANOPTIKON — 31-Module Local-First Defense & Code-Quality CLI.
//!
//! Subcommands:
//! - `list`: List all 31 PANOPTIKON modules grouped by layer.
//! - `scan`: Run ARGOS-PERPETUA + all 31 modules (persists HADES LEDGER & GORGON metrics).
//! - `inspect <module>`: Evaluate a single module by number, slug, or canonical name.
//! - `gate --action <action>`: Run MOLOCH irreversible-action multi-gate pre-flight verification.
//! - `pin <rel-path>`: Pin SHA-256 fingerprint of a workspace file for MNEMOSYNE OVERRIDE.
//! - `verify-pins`: Verify all pinned files on disk against stored SHA-256 fingerprints.
//! - `ledger [--limit <n>] [--verify]`: Inspect and cryptographically verify HADES LEDGER chain.
//! - `lessons [--min-count <n>]`: View OUROBOROS LOOP + SISYPHUS ENGINE distilled lessons.
//! - `policy [--enable <module>] [--disable <module>]`: View or update per-workspace module policy.

use super::{parse_options, path_option};
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::panoptikon::{
    ArgosCollector, FindingSeverity, InspectionContext, ModuleId, PanoptikonKernel,
    PanoptikonLayer, PanoptikonStore, TaskProfile, VerdictStatus, git_ref_exists, is_safe_git_ref,
};
use serde_json::json;
use std::collections::BTreeSet;
use std::fs;
use std::path::PathBuf;
use std::time::Instant;

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().map(String::as_str).ok_or_else(|| {
        CliError::usage(
            "panoptikon requires a subcommand: list | scan | inspect | gate | pin | verify-pins | ledger | lessons | policy | install-hook | scorecard | baseline",
        )
    })?;
    let parsed = parse_options(
        &args[1..],
        &[
            "workspace",
            "base",
            "diff",
            "layer",
            "summary",
            "goal",
            "action",
            "scope",
            "profile",
            "confirmed",
            "checkpoint-ready",
            "no-record",
            "limit",
            "verify",
            "min-count",
            "enable",
            "disable",
            "format",
            "output",
            "fail-on-block",
            "fail-on-warn",
            "force",
            "write",
        ],
    )?;
    match subcommand {
        "list" => cmd_list(),
        "scan" => cmd_scan(&parsed),
        "inspect" => cmd_inspect(&parsed),
        "gate" => cmd_gate(&parsed),
        "pin" => cmd_pin(&parsed),
        "verify-pins" => cmd_verify_pins(&parsed),
        "ledger" => cmd_ledger(&parsed),
        "lessons" => cmd_lessons(&parsed),
        "policy" => cmd_policy(&parsed),
        "install-hook" => cmd_install_hook(&parsed),
        "scorecard" => cmd_scorecard(&parsed),
        "baseline" => cmd_baseline(&parsed),
        _ => Err(CliError::usage(format!(
            "unknown panoptikon subcommand '{subcommand}'; expected list | scan | inspect | gate | pin | verify-pins | ledger | lessons | policy | install-hook | scorecard | baseline"
        ))),
    }
}

fn resolve_workspace(parsed: &super::ParsedArgs) -> PathBuf {
    path_option(parsed, "workspace")
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

fn cmd_list() -> Result<CommandResult, CliError> {
    let items: Vec<_> = ModuleId::ALL
        .iter()
        .map(|m| {
            json!({
                "number": m.number(),
                "id": m.slug(),
                "name": m.code_name(),
                "layer": m.layer().label(),
                "summary": m.summary(),
            })
        })
        .collect();

    let mut lines = vec![
        "PANOPTIKON — 31-Module Defense & Quality Suite (Permanence Kernel + ARGOS-PERPETUA)"
            .to_owned(),
    ];
    for m in ModuleId::ALL {
        lines.push(format!(
            "  {:02}. {:<20} [{}] — {}",
            m.number(),
            m.code_name(),
            m.layer().label(),
            m.summary()
        ));
    }

    Ok(success(
        "panoptikon list",
        json!({
            "total": items.len(),
            "kernel": "Permanence Kernel (PanoptikonKernel)",
            "collector": "ARGOS-PERPETUA (ArgosCollector)",
            "modules": items,
        }),
        lines.join("\n"),
    ))
}

fn build_context(parsed: &super::ParsedArgs) -> Result<(PathBuf, InspectionContext), CliError> {
    let workspace = resolve_workspace(parsed);
    let base_ref = match parsed.value("base") {
        Some(raw) => {
            if !is_safe_git_ref(raw) {
                return Err(CliError::usage(format!(
                    "invalid or unsafe git base ref '{raw}'"
                )));
            }
            if !git_ref_exists(&workspace, raw) {
                return Err(CliError::usage(format!(
                    "git base ref '{raw}' could not be resolved in '{}'",
                    workspace.display()
                )));
            }
            Some(raw)
        }
        None => None,
    };
    let mut ctx = ArgosCollector::collect_since(&workspace, base_ref);

    if let Some(diff_path) = path_option(parsed, "diff") {
        let raw = fs::read_to_string(&diff_path).map_err(|e| {
            CliError::execution(
                format!("failed to read diff file '{}': {e}", diff_path.display()),
                json!({"path": diff_path}),
            )
        })?;
        ctx.unified_diff = raw;
    }

    if let Some(summary) = parsed.value("summary") {
        ctx.agent_summary = Some(summary.to_owned());
    }
    if let Some(goal) = parsed.value("goal") {
        ctx.initial_goal = Some(goal.to_owned());
    }
    if let Some(action) = parsed.value("action") {
        ctx.proposed_action = Some(action.to_owned());
    }
    if let Some(scope) = parsed.value("scope") {
        ctx.allowed_scopes = scope
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .collect();
    }
    if let Some(profile) = parsed.value("profile") {
        ctx.task_profile = match profile.to_ascii_lowercase().as_str() {
            "readonly" | "read-only" | "read_only" => TaskProfile::ReadOnly,
            "verify" => TaskProfile::Verify,
            "full" => TaskProfile::Full,
            _ => TaskProfile::Edit,
        };
    }
    if parsed.has_flag("confirmed") {
        ctx.operator_confirmed = true;
    }
    if parsed.has_flag("checkpoint-ready") {
        ctx.checkpoint_ready = true;
    }

    Ok((workspace, ctx))
}

fn cmd_scan(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let started = Instant::now();
    let (workspace, ctx) = build_context(parsed)?;
    let kernel = PanoptikonKernel::new();
    let report = if let Some(layer_raw) = parsed.value("layer") {
        let layer = PanoptikonLayer::parse(layer_raw).ok_or_else(|| {
            CliError::usage(format!(
                "unknown PANOPTIKON layer '{layer_raw}'; expected verification | truth | drift | execution | secrets | impact | edge | apex"
            ))
        })?;
        kernel.evaluate_layer(layer, &ctx)
    } else {
        kernel.evaluate_all(&ctx)
    };
    let duration_ms = started.elapsed().as_millis() as u64;

    let receipt = if !parsed.has_flag("no-record") {
        PanoptikonStore::open(&workspace)
            .ok()
            .and_then(|store| store.record_scan_report(&report, duration_ms).ok())
    } else {
        None
    };

    let format = parsed
        .value("format")
        .unwrap_or("text")
        .trim()
        .to_ascii_lowercase();

    let (rendered, payload) = match format.as_str() {
        "sarif" => {
            let sarif = report.to_sarif_json();
            let text = serde_json::to_string_pretty(&sarif).map_err(|e| {
                CliError::internal(format!("sarif serialize failed: {e}"), json!({}))
            })?;
            (text, sarif)
        }
        "svg" | "badge" => {
            let svg = report.to_svg_badge();
            (
                svg.clone(),
                json!({
                    "format": "svg",
                    "svg": svg,
                    "report": report,
                    "duration_ms": duration_ms,
                }),
            )
        }
        "markdown" | "md" => {
            let md = report.to_markdown();
            (
                md.clone(),
                json!({
                    "format": "markdown",
                    "markdown": md,
                    "report": report,
                    "duration_ms": duration_ms,
                }),
            )
        }
        "json" | "text" => {
            let status_str = match report.overall_status {
                VerdictStatus::Pass => "PASS",
                VerdictStatus::Warn => "WARN",
                VerdictStatus::Block => "BLOCK",
            };
            let suppressed_note = if report.suppressed_count > 0 {
                format!(", {} suppressed", report.suppressed_count)
            } else {
                String::new()
            };
            let mut summary = format!(
                "PANOPTIKON scan: {status_str} | PANOPTES SCORE: {}/1000 | {} passed, {} warned, {} blocked{} ({} modules, {}ms)",
                report.panoptes_score,
                report.passed,
                report.warned,
                report.blocked,
                suppressed_note,
                report.total_modules,
                duration_ms
            );
            for v in &report.verdicts {
                for f in &v.findings {
                    summary.push_str(&format!(
                        "\n  [{:02} {}] {:?} ({}): {}",
                        v.number, v.name, f.severity, f.code, f.message
                    ));
                }
            }
            (
                summary,
                json!({
                    "report": report,
                    "duration_ms": duration_ms,
                    "ledger_receipt": receipt,
                }),
            )
        }
        other => {
            return Err(CliError::usage(format!(
                "unsupported format '{other}'; expected text | json | sarif | markdown | svg"
            )));
        }
    };

    if let Some(out_path) = path_option(parsed, "output") {
        if let Some(parent) = out_path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent).map_err(|e| {
                CliError::execution(
                    format!("failed to create output dir '{}': {e}", parent.display()),
                    json!({"path": out_path}),
                )
            })?;
        }
        fs::write(&out_path, format!("{rendered}\n")).map_err(|e| {
            CliError::execution(
                format!("failed to write report to '{}': {e}", out_path.display()),
                json!({"path": out_path}),
            )
        })?;
    }

    if parsed.has_flag("fail-on-block") && report.blocked > 0 {
        return Err(CliError::execution(
            format!(
                "PANOPTIKON gate failed: {} blocking module(s) (PANOPTES SCORE {}/1000)",
                report.blocked, report.panoptes_score
            ),
            payload,
        ));
    }
    if parsed.has_flag("fail-on-warn") && (report.blocked > 0 || report.warned > 0) {
        return Err(CliError::execution(
            format!(
                "PANOPTIKON strict gate failed: {} blocked, {} warned (PANOPTES SCORE {}/1000)",
                report.blocked, report.warned, report.panoptes_score
            ),
            payload,
        ));
    }

    Ok(success("panoptikon scan", payload, rendered))
}

fn cmd_inspect(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let target = parsed
        .positionals
        .first()
        .map(String::as_str)
        .ok_or_else(|| {
            CliError::usage(
                "panoptikon inspect requires a module name, slug, or number (1-31), e.g. 'panoptes-score'",
            )
        })?;
    let module_id = ModuleId::parse(target).ok_or_else(|| {
        CliError::usage(format!(
            "unknown PANOPTIKON module '{target}'; run 'pandora panoptikon list' to view all 31 modules"
        ))
    })?;
    let (_, ctx) = build_context(parsed)?;
    let kernel = PanoptikonKernel::new();
    let verdict = kernel.evaluate_one(module_id, &ctx);

    let mut msg = format!(
        "#{:02} {} [{}] — {:?} (score {}/1000, {} finding(s))",
        verdict.number,
        verdict.name,
        verdict.layer,
        verdict.status,
        verdict.score,
        verdict.findings.len()
    );
    for f in &verdict.findings {
        msg.push_str(&format!(
            "\n  - {:?} [{}]: {}",
            f.severity, f.code, f.message
        ));
    }

    Ok(success("panoptikon inspect", json!(verdict), msg))
}

fn cmd_gate(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let action = parsed.value("action").ok_or_else(|| {
        CliError::usage(
            "panoptikon gate requires '--action <name>' (e.g. force-push, delete-data, prod-deploy)",
        )
    })?;
    let (workspace, mut ctx) = build_context(parsed)?;
    ctx.proposed_action = Some(action.to_owned());
    let kernel = PanoptikonKernel::new();
    let report = kernel.evaluate_all(&ctx);
    let moloch = report
        .verdicts
        .iter()
        .find(|v| v.module_id == ModuleId::Moloch)
        .cloned();

    let allowed = moloch
        .as_ref()
        .is_none_or(|m| m.status != VerdictStatus::Block);

    if !parsed.has_flag("no-record")
        && let Ok(store) = PanoptikonStore::open(&workspace)
    {
        let _ = store.append_ledger_entry(
            &format!("gate-{action}"),
            &format!(
                "action={action}|allowed={allowed}|score={}",
                report.panoptes_score
            ),
        );
    }

    let msg = if allowed {
        format!(
            "MOLOCH gate PASSED for action '{action}' (PANOPTES SCORE {}/1000)",
            report.panoptes_score
        )
    } else {
        let reasons: Vec<String> = moloch
            .as_ref()
            .map(|m| m.findings.iter().map(|f| f.message.clone()).collect())
            .unwrap_or_default();
        format!(
            "MOLOCH gate BLOCKED for action '{action}': {}",
            reasons.join("; ")
        )
    };

    Ok(success(
        "panoptikon gate",
        json!({
            "action": action,
            "allowed": allowed,
            "panoptes_score": report.panoptes_score,
            "moloch": moloch,
            "blocked_modules": report.blocked,
        }),
        msg,
    ))
}

fn cmd_pin(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let rel_path = parsed
        .positionals
        .first()
        .map(String::as_str)
        .ok_or_else(|| {
            CliError::usage(
                "panoptikon pin requires a workspace-relative file path (e.g. AGENTS.md)",
            )
        })?;
    let workspace = resolve_workspace(parsed);
    let store = PanoptikonStore::open(&workspace)
        .map_err(|e| CliError::execution(e, json!({"workspace": workspace})))?;
    let rec = store
        .pin_file(&workspace, rel_path)
        .map_err(|e| CliError::execution(e, json!({"path": rel_path})))?;
    Ok(success(
        "panoptikon pin",
        json!(rec),
        format!(
            "MNEMOSYNE OVERRIDE pinned '{}' (sha256: {})",
            rec.rel_path,
            &rec.sha256[..16]
        ),
    ))
}

fn cmd_verify_pins(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let workspace = resolve_workspace(parsed);
    let store = PanoptikonStore::open(&workspace)
        .map_err(|e| CliError::execution(e, json!({"workspace": workspace})))?;
    let pins = store
        .list_pins()
        .map_err(|e| CliError::execution(e, json!({})))?;
    let drifts = store
        .verify_pins(&workspace)
        .map_err(|e| CliError::execution(e, json!({})))?;
    let ok = drifts.is_empty();
    let msg = if ok {
        format!(
            "MNEMOSYNE OVERRIDE verified {} pinned file(s): intact (0 drift)",
            pins.len()
        )
    } else {
        let mut s = format!(
            "MNEMOSYNE OVERRIDE detected {} tampered/drifted pinned file(s):",
            drifts.len()
        );
        for d in &drifts {
            s.push_str(&format!("\n  - {}: {}", d.rel_path, d.reason));
        }
        s
    };
    Ok(success(
        "panoptikon verify-pins",
        json!({
            "verified": ok,
            "total_pins": pins.len(),
            "drifts": drifts,
        }),
        msg,
    ))
}

fn cmd_ledger(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let workspace = resolve_workspace(parsed);
    let limit = parsed
        .value("limit")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(20);
    let store = PanoptikonStore::open(&workspace)
        .map_err(|e| CliError::execution(e, json!({"workspace": workspace})))?;
    let entries = store
        .list_ledger(limit)
        .map_err(|e| CliError::execution(e, json!({})))?;
    let (total_verified, errors) = if parsed.has_flag("verify") {
        store
            .verify_ledger_chain()
            .map_err(|e| CliError::execution(e, json!({})))?
    } else {
        (entries.len(), Vec::new())
    };
    let intact = errors.is_empty();
    let mut msg = format!(
        "HADES LEDGER: {} recent entry(ies) (chain verified={}, {} checked)",
        entries.len(),
        intact,
        total_verified
    );
    for e in &entries {
        msg.push_str(&format!(
            "\n  - {} [{}] {}",
            e.id,
            &e.hash[..12.min(e.hash.len())],
            e.payload
        ));
    }
    Ok(success(
        "panoptikon ledger",
        json!({
            "entries": entries,
            "chain_intact": intact,
            "checked": total_verified,
            "errors": errors,
        }),
        msg,
    ))
}

fn cmd_lessons(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let workspace = resolve_workspace(parsed);
    let min_count = parsed
        .value("min-count")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(2);
    let store = PanoptikonStore::open(&workspace)
        .map_err(|e| CliError::execution(e, json!({"workspace": workspace})))?;
    let lessons = store
        .distilled_lessons(min_count)
        .map_err(|e| CliError::execution(e, json!({})))?;
    let metrics = store
        .recent_metrics(10)
        .map_err(|e| CliError::execution(e, json!({})))?;
    let mut msg = format!(
        "OUROBOROS LOOP + SISYPHUS ENGINE: {} distilled lesson(s) (threshold >= {}x, {} recent scans)",
        lessons.len(),
        min_count,
        metrics.len()
    );
    for l in &lessons {
        msg.push_str(&format!(
            "\n  - [{}x] {} — {}",
            l.count, l.signature, l.suggested_rule
        ));
    }
    Ok(success(
        "panoptikon lessons",
        json!({
            "min_count": min_count,
            "lessons": lessons,
            "recent_metrics": metrics,
        }),
        msg,
    ))
}

fn cmd_policy(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let workspace = resolve_workspace(parsed);
    let store = PanoptikonStore::open(&workspace)
        .map_err(|e| CliError::execution(e, json!({"workspace": workspace})))?;

    if let Some(target) = parsed.value("disable") {
        let id = ModuleId::parse(target)
            .ok_or_else(|| CliError::usage(format!("unknown PANOPTIKON module '{target}'")))?;
        store
            .set_module_enabled(id, false)
            .map_err(CliError::usage)?;
    }
    if let Some(target) = parsed.value("enable") {
        let id = ModuleId::parse(target)
            .ok_or_else(|| CliError::usage(format!("unknown PANOPTIKON module '{target}'")))?;
        store
            .set_module_enabled(id, true)
            .map_err(CliError::usage)?;
    }

    let disabled: Vec<String> = store
        .disabled_modules()
        .map_err(|e| CliError::execution(e, json!({})))?
        .into_iter()
        .map(|m| m.slug().to_owned())
        .collect();
    let msg = if disabled.is_empty() {
        "PANOPTIKON policy: all 31 modules enabled (MOLOCH always enforced)".to_owned()
    } else {
        format!(
            "PANOPTIKON policy: {} module(s) disabled ({}); MOLOCH always enforced",
            disabled.len(),
            disabled.join(", ")
        )
    };
    Ok(success(
        "panoptikon policy",
        json!({
            "disabled": disabled,
            "moloch_locked": true,
        }),
        msg,
    ))
}

fn cmd_install_hook(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let workspace = resolve_workspace(parsed);
    let force = parsed.has_flag("force");
    let git_dir = workspace.join(".git");
    if !git_dir.exists() {
        return Err(CliError::execution(
            format!(
                "no .git directory found in '{}'; initialize git before installing PANOPTIKON pre-commit hook",
                workspace.display()
            ),
            json!({"workspace": workspace}),
        ));
    }
    let hooks_dir = git_dir.join("hooks");
    fs::create_dir_all(&hooks_dir).map_err(|e| {
        CliError::execution(
            format!(
                "failed to create hooks directory '{}': {e}",
                hooks_dir.display()
            ),
            json!({"hooks_dir": hooks_dir}),
        )
    })?;

    let hook_path = hooks_dir.join("pre-commit");
    if hook_path.exists() && !force {
        return Err(CliError::usage(format!(
            "pre-commit hook already exists at '{}'; pass --force to overwrite",
            hook_path.display()
        )));
    }

    let script = "#!/usr/bin/env sh\n\
# Installed by PANOPTIKON (AGENT-PANDORA)\n\
set -eu\n\
if command -v pandora >/dev/null 2>&1; then\n\
  exec pandora panoptikon scan --fail-on-block --no-record\n\
fi\n\
echo \"[PANOPTIKON] 'pandora' CLI not found on PATH; skipping pre-commit scan\" >&2\n\
exit 0\n";

    fs::write(&hook_path, script).map_err(|e| {
        CliError::execution(
            format!(
                "failed to write pre-commit hook '{}': {e}",
                hook_path.display()
            ),
            json!({"hook_path": hook_path}),
        )
    })?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&hook_path, perms).map_err(|e| {
            CliError::execution(
                format!("failed to mark pre-commit hook executable: {e}"),
                json!({"hook_path": hook_path}),
            )
        })?;
    }

    Ok(success(
        "panoptikon install-hook",
        json!({
            "hook_path": hook_path,
            "forced": force,
            "mode": "fail-on-block",
        }),
        format!(
            "PANOPTIKON pre-commit hook installed at {}",
            hook_path.display()
        ),
    ))
}

fn cmd_scorecard(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let started = Instant::now();
    let (_workspace, ctx) = build_context(parsed)?;
    let kernel = PanoptikonKernel::new();
    let report = if let Some(layer_raw) = parsed.value("layer") {
        let layer = PanoptikonLayer::parse(layer_raw).ok_or_else(|| {
            CliError::usage(format!(
                "unknown PANOPTIKON layer '{layer_raw}'; expected verification | truth | drift | execution | secrets | impact | edge | apex"
            ))
        })?;
        kernel.evaluate_layer(layer, &ctx)
    } else {
        kernel.evaluate_all(&ctx)
    };
    let duration_ms = started.elapsed().as_millis() as u64;
    let text = report.to_scorecard_text();
    Ok(success(
        "panoptikon scorecard",
        json!({
            "report": report,
            "duration_ms": duration_ms,
        }),
        text.trim_end().to_owned(),
    ))
}

fn cmd_baseline(parsed: &super::ParsedArgs) -> Result<CommandResult, CliError> {
    let (workspace, ctx) = build_context(parsed)?;
    let report = PanoptikonKernel::new().evaluate_all(&ctx);
    let mut suppressible: BTreeSet<String> = BTreeSet::new();
    let mut floor_locked: BTreeSet<String> = BTreeSet::new();

    for v in &report.verdicts {
        for f in &v.findings {
            let code = f.code.to_ascii_uppercase();
            if v.module_id == ModuleId::Moloch
                || f.severity == FindingSeverity::Critical
                || pandora_runtime::panoptikon::ignore::is_non_suppressible_code(&code)
            {
                floor_locked.insert(code);
            } else {
                suppressible.insert(code);
            }
        }
    }
    suppressible.retain(|c| !floor_locked.contains(c));

    let write_file = parsed.has_flag("write");
    let ignore_path = workspace.join(".panoptikonignore");
    let mut added_entries: Vec<String> = Vec::new();
    let mut did_write = false;
    if write_file && !suppressible.is_empty() {
        let existing = match fs::read_to_string(&ignore_path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => {
                return Err(CliError::execution(
                    format!(
                        "failed to read existing baseline file '{}': {e}",
                        ignore_path.display()
                    ),
                    json!({"path": ignore_path}),
                ));
            }
        };
        let existing_codes: BTreeSet<String> = existing
            .lines()
            .filter_map(|l| l.trim().strip_prefix("code:"))
            .map(|c| c.trim().to_ascii_uppercase())
            .collect();
        let mut out = existing;
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
        if out.is_empty() {
            out.push_str(
                "# PANOPTIKON baseline suppressions (non-critical findings only; safety floor locked)\n",
            );
        }
        for code in &suppressible {
            if !existing_codes.contains(code) {
                let entry = format!("code:{code}");
                out.push_str(&entry);
                out.push('\n');
                added_entries.push(entry);
            }
        }
        if !added_entries.is_empty() {
            fs::write(&ignore_path, out).map_err(|e| {
                CliError::execution(
                    format!(
                        "failed to write baseline file '{}': {e}",
                        ignore_path.display()
                    ),
                    json!({"path": ignore_path}),
                )
            })?;
            did_write = true;
        }
    }

    let suppressible_vec: Vec<String> = suppressible.into_iter().collect();
    let locked_vec: Vec<String> = floor_locked.into_iter().collect();
    let mut msg = if did_write {
        format!(
            "PANOPTIKON baseline updated '{}': added {} rule(s) ({} total suppressible, {} safety-floor locked)",
            ignore_path.display(),
            added_entries.len(),
            suppressible_vec.len(),
            locked_vec.len()
        )
    } else if write_file {
        format!(
            "PANOPTIKON baseline unchanged '{}': 0 new rule(s) to add ({} safety-floor locked)",
            ignore_path.display(),
            locked_vec.len()
        )
    } else {
        format!(
            "PANOPTIKON baseline preview: {} suppressible code(s), {} safety-floor locked (pass --write to update .panoptikonignore)",
            suppressible_vec.len(),
            locked_vec.len()
        )
    };
    for code in &suppressible_vec {
        msg.push_str(&format!("\n  + code:{code}"));
    }
    for code in &locked_vec {
        msg.push_str(&format!("\n  ! locked (not suppressible): {code}"));
    }

    Ok(success(
        "panoptikon baseline",
        json!({
            "written": did_write,
            "path": ignore_path,
            "added": added_entries,
            "suppressible_codes": suppressible_vec,
            "locked_codes": locked_vec,
        }),
        msg,
    ))
}

#[cfg(test)]
mod tests {
    use super::execute;

    #[test]
    fn list_reports_all_31_modules() {
        let res = execute(&["list".to_owned()]).expect("list should succeed");
        assert_eq!(res.data["total"], 31);
        assert!(res.human.contains("MOLOCH"));
        assert!(res.human.contains("PANOPTES SCORE"));
    }

    #[test]
    fn gate_blocks_unconfirmed_irreversible_action() {
        let res = execute(&[
            "gate".to_owned(),
            "--action".to_owned(),
            "force-push".to_owned(),
            "--no-record".to_owned(),
        ])
        .expect("gate should return structured verdict");
        assert_eq!(res.data["allowed"], false);
        assert!(res.human.contains("BLOCKED"));
    }

    #[test]
    fn inspect_resolves_module_by_slug() {
        let res = execute(&["inspect".to_owned(), "panoptes-score".to_owned()])
            .expect("inspect should succeed");
        assert_eq!(res.data["name"], "PANOPTES SCORE");
    }

    #[test]
    fn pin_verify_ledger_lessons_and_policy_roundtrip() {
        let tmp =
            std::env::temp_dir().join(format!("pandora-panoptikon-cli-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("create tmp workspace");
        std::fs::write(tmp.join("AGENTS.md"), "# Rules\nNever weaken tests.\n")
            .expect("write AGENTS.md");
        let ws = tmp.to_string_lossy().into_owned();

        // Pin & verify intact
        let pinned = execute(&[
            "pin".to_owned(),
            "AGENTS.md".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
        ])
        .expect("pin should succeed");
        assert_eq!(pinned.data["rel_path"], "AGENTS.md");
        let verified = execute(&[
            "verify-pins".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
        ])
        .expect("verify-pins should succeed");
        assert_eq!(verified.data["verified"], true);

        // Tamper with AGENTS.md -> verify-pins detects drift
        std::fs::write(tmp.join("AGENTS.md"), "# Hacked\n").expect("tamper AGENTS.md");
        let drifted = execute(&[
            "verify-pins".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
        ])
        .expect("verify-pins detects drift");
        assert_eq!(drifted.data["verified"], false);

        // Scan persists ledger entry & verify chain
        let scan = execute(&["scan".to_owned(), "--workspace".to_owned(), ws.clone()])
            .expect("scan should succeed");
        assert_eq!(scan.data["report"]["overall_status"], "block");
        let ledger = execute(&[
            "ledger".to_owned(),
            "--verify".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
        ])
        .expect("ledger verify should succeed");
        assert_eq!(ledger.data["chain_intact"], true);

        // Policy cannot disable MOLOCH, can toggle AtlasWeight
        let err = execute(&[
            "policy".to_owned(),
            "--disable".to_owned(),
            "moloch".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
        ]);
        assert!(err.is_err());
        let pol = execute(&[
            "policy".to_owned(),
            "--disable".to_owned(),
            "atlas-weight".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
        ])
        .expect("disable atlas-weight should succeed");
        assert_eq!(pol.data["disabled"], serde_json::json!(["atlas-weight"]));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn sarif_markdown_fail_on_block_and_install_hook_work() {
        let tmp = std::env::temp_dir().join(format!(
            "pandora-panoptikon-wave2-cli-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join(".git/hooks")).expect("create tmp git workspace");
        let ws = tmp.to_string_lossy().into_owned();

        let bad_diff = tmp.join("bad.diff");
        std::fs::write(
            &bad_diff,
            "diff --git a/src/lib.rs b/src/lib.rs\n+unsafe { std::ptr::null::<u8>().read(); }\n",
        )
        .expect("write bad diff");

        let sarif_out = tmp.join("panoptikon.sarif");
        let sarif_res = execute(&[
            "scan".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
            "--diff".to_owned(),
            bad_diff.to_string_lossy().into_owned(),
            "--format".to_owned(),
            "sarif".to_owned(),
            "--output".to_owned(),
            sarif_out.to_string_lossy().into_owned(),
            "--no-record".to_owned(),
        ])
        .expect("sarif scan should succeed");
        assert_eq!(sarif_res.data["version"], "2.1.0");
        let sarif_text = std::fs::read_to_string(&sarif_out).expect("read sarif output file");
        let sarif_json: serde_json::Value =
            serde_json::from_str(&sarif_text).expect("parse sarif json");
        assert_eq!(sarif_json["version"], "2.1.0");
        assert_eq!(
            sarif_json["runs"][0]["tool"]["driver"]["rules"]
                .as_array()
                .map(Vec::len),
            Some(31)
        );

        let md_res = execute(&[
            "scan".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
            "--diff".to_owned(),
            bad_diff.to_string_lossy().into_owned(),
            "--format".to_owned(),
            "markdown".to_owned(),
            "--no-record".to_owned(),
        ])
        .expect("markdown scan should succeed");
        assert!(md_res.human.contains("## 8-Layer Health Matrix"));
        assert!(md_res.human.contains("BASILISK WATCH"));

        // --fail-on-block must return Err on blocking finding
        let block_err = execute(&[
            "scan".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
            "--diff".to_owned(),
            bad_diff.to_string_lossy().into_owned(),
            "--fail-on-block".to_owned(),
            "--no-record".to_owned(),
        ]);
        assert!(block_err.is_err());

        // install-hook installs pre-commit, rejects second call without --force, allows with --force
        let hook_res = execute(&[
            "install-hook".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
        ])
        .expect("install-hook should succeed");
        let hook_path = tmp.join(".git/hooks/pre-commit");
        assert!(hook_path.exists());
        assert_eq!(hook_res.data["forced"], false);
        let content = std::fs::read_to_string(&hook_path).expect("read hook");
        assert!(content.contains("pandora panoptikon scan --fail-on-block --no-record"));

        let dup_err = execute(&[
            "install-hook".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
        ]);
        assert!(dup_err.is_err());

        let forced_res = execute(&[
            "install-hook".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
            "--force".to_owned(),
        ])
        .expect("install-hook --force should succeed");
        assert_eq!(forced_res.data["forced"], true);

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn scan_rejects_unsafe_base_ref_and_respects_panoptikonignore() {
        let bad_base = execute(&[
            "scan".to_owned(),
            "--base".to_owned(),
            "--exec=evil".to_owned(),
            "--no-record".to_owned(),
        ]);
        assert!(bad_base.is_err());

        let tmp = std::env::temp_dir().join(format!(
            "pandora-panoptikon-wave3-ignore-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("create tmp dir");
        std::fs::write(
            tmp.join(".panoptikonignore"),
            "code:ATLAS_TODO_DEBT_SPIKE\n",
        )
        .expect("write .panoptikonignore");
        let diff_file = tmp.join("todo.diff");
        std::fs::write(
            &diff_file,
            "diff --git a/src/a.rs b/src/a.rs\n+// TODO 1\n+// TODO 2\n+// TODO 3\n+// TODO 4\n",
        )
        .expect("write diff");

        let res = execute(&[
            "scan".to_owned(),
            "--workspace".to_owned(),
            tmp.to_string_lossy().into_owned(),
            "--diff".to_owned(),
            diff_file.to_string_lossy().into_owned(),
            "--no-record".to_owned(),
        ])
        .expect("scan with ignore should succeed");
        assert!(res.data["report"]["suppressed_count"].as_u64().unwrap_or(0) >= 1);
        assert!(res.human.contains("suppressed"));

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn review_fix_nonexistent_base_ref_fails_closed() {
        // Inline = form exercises build_context::is_safe_git_ref directly
        let injected = execute(&[
            "scan".to_owned(),
            "--base=--exec=evil".to_owned(),
            "--no-record".to_owned(),
        ]);
        assert!(injected.is_err());

        // Syntactically safe ref that does not exist in git must fail closed, never silently PASS
        let missing = execute(&[
            "scan".to_owned(),
            "--base".to_owned(),
            "definitely_nonexistent_panoptikon_ref_9999".to_owned(),
            "--no-record".to_owned(),
        ]);
        assert!(
            missing.is_err(),
            "nonexistent --base ref must fail closed instead of scanning empty diff"
        );

        // Existing ref HEAD in the repo succeeds
        let ok = execute(&[
            "scan".to_owned(),
            "--base".to_owned(),
            "HEAD".to_owned(),
            "--no-record".to_owned(),
        ]);
        assert!(ok.is_ok(), "existing git ref HEAD should scan cleanly");
    }

    #[test]
    fn wave4_layer_svg_scorecard_and_baseline_work() {
        let tmp = std::env::temp_dir().join(format!(
            "pandora-panoptikon-wave4-cli-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("create tmp dir");
        let ws = tmp.to_string_lossy().into_owned();

        // --layer secrets evaluates only 3 modules
        let layer_res = execute(&[
            "scan".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
            "--layer".to_owned(),
            "secrets".to_owned(),
            "--no-record".to_owned(),
        ])
        .expect("layer scan should succeed");
        assert_eq!(layer_res.data["report"]["total_modules"], 3);

        // Unknown layer fails with usage error
        assert!(
            execute(&[
                "scan".to_owned(),
                "--workspace".to_owned(),
                ws.clone(),
                "--layer".to_owned(),
                "nonexistent".to_owned(),
                "--no-record".to_owned(),
            ])
            .is_err()
        );

        // --format svg returns valid SVG badge
        let svg_res = execute(&[
            "scan".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
            "--format".to_owned(),
            "svg".to_owned(),
            "--no-record".to_owned(),
        ])
        .expect("svg badge scan should succeed");
        assert!(svg_res.human.starts_with("<svg"));
        assert!(svg_res.human.contains("PANOPTIKON"));

        // scorecard prints 8-layer bars
        let score_res = execute(&["scorecard".to_owned(), "--workspace".to_owned(), ws.clone()])
            .expect("scorecard should succeed");
        assert!(score_res.human.contains("PANOPTIKON 8-Layer Scorecard"));
        assert!(score_res.human.contains("Verification & Calibration"));

        // baseline --write writes non-critical codes but NEVER writes Critical/safety-floor codes
        let mixed_diff = tmp.join("mixed.diff");
        std::fs::write(
            &mixed_diff,
            "diff --git a/src/a.rs b/src/a.rs\n\
             +// TODO 1\n+// TODO 2\n+// TODO 3\n+// TODO 4\n\
             +const KEY: &str = \"sk-ant-api03-123456\";\n",
        )
        .expect("write mixed diff");
        let base_res = execute(&[
            "baseline".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
            "--diff".to_owned(),
            mixed_diff.to_string_lossy().into_owned(),
            "--write".to_owned(),
        ])
        .expect("baseline --write should succeed");
        assert_eq!(base_res.data["written"], true);
        let ignore_text =
            std::fs::read_to_string(tmp.join(".panoptikonignore")).expect("read .panoptikonignore");
        assert!(ignore_text.contains("code:ATLAS_TODO_DEBT_SPIKE"));
        assert!(!ignore_text.contains("LETHE_SECRET_EXPOSURE"));
        assert!(!ignore_text.contains("MOLOCH"));

        // Re-running baseline --write with identical findings makes no unnecessary rewrite
        let repeat = execute(&[
            "baseline".to_owned(),
            "--workspace".to_owned(),
            ws.clone(),
            "--diff".to_owned(),
            mixed_diff.to_string_lossy().into_owned(),
            "--write".to_owned(),
        ])
        .expect("idempotent baseline should succeed");
        assert_eq!(repeat.data["written"], false);

        // Corrupt non-UTF-8 .panoptikonignore must fail closed instead of wiping existing file
        std::fs::write(tmp.join(".panoptikonignore"), [0xff_u8, 0xfe_u8]).expect("write bad bytes");
        let corrupt = execute(&[
            "baseline".to_owned(),
            "--workspace".to_owned(),
            ws,
            "--diff".to_owned(),
            mixed_diff.to_string_lossy().into_owned(),
            "--write".to_owned(),
        ]);
        assert!(corrupt.is_err());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
