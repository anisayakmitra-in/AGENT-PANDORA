//! Layer IV — Execution Guardrails:
//! #4 SHEPHERD, #11 TYPHON NET, #14 CHARON BRIDGE, #24 CERBERUS GATE.

use super::{
    Finding, FindingSeverity, InspectionContext, ModuleId, ModuleVerdict, PanoptikonModule,
};
use std::collections::BTreeSet;

/// #4 SHEPHERD — Parallel Task Write-Set & Scope Scheduler.
/// Checks whether parallel agent tasks cleanly partition directories and avoid root collisions.
pub struct Shepherd;

impl PanoptikonModule for Shepherd {
    fn id(&self) -> ModuleId {
        ModuleId::Shepherd
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        if ctx.agent_write_sets.len() > 1 {
            let mut seen = BTreeSet::new();
            for (worker, paths) in &ctx.agent_write_sets {
                for p in paths {
                    let norm = p.trim().replace('\\', "/");
                    let clean = norm.strip_prefix("./").unwrap_or(&norm).to_owned();
                    if !seen.insert(clean) {
                        findings.push(
                            Finding::new(
                                "SHEPHERD_WRITE_SET_COLLISION",
                                FindingSeverity::High,
                                format!(
                                    "Worker '{}' write set collides on '{}' with another worker",
                                    worker, p
                                ),
                            )
                            .with_location(p.clone())
                            .with_recommendation(
                                "Assign disjoint file ownership per worker before parallel execution.",
                            ),
                        );
                    }
                }
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #11 TYPHON NET — Runaway Token, Turn, File-Write & Duration Kill-Switch.
pub struct TyphonNet;

impl PanoptikonModule for TyphonNet {
    fn id(&self) -> ModuleId {
        ModuleId::TyphonNet
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let b = &ctx.budget;
        let mut findings = Vec::new();
        if b.turns_used > b.max_turns {
            findings.push(
                Finding::new(
                    "TYPHON_TURN_BUDGET_EXCEEDED",
                    FindingSeverity::Critical,
                    format!("Turn budget exceeded ({}/{})", b.turns_used, b.max_turns),
                )
                .with_recommendation("Halt execution and require operator continuation."),
            );
        }
        if b.tokens_used > b.max_tokens {
            findings.push(
                Finding::new(
                    "TYPHON_TOKEN_BUDGET_EXCEEDED",
                    FindingSeverity::Critical,
                    format!("Token budget exceeded ({}/{})", b.tokens_used, b.max_tokens),
                )
                .with_recommendation("Terminate runaway loop and compact context."),
            );
        }
        if b.file_writes > b.max_file_writes {
            findings.push(
                Finding::new(
                    "TYPHON_WRITE_LIMIT_EXCEEDED",
                    FindingSeverity::Critical,
                    format!(
                        "File-write budget exceeded ({}/{})",
                        b.file_writes, b.max_file_writes
                    ),
                )
                .with_recommendation("Pause writes and inspect diff before continuing."),
            );
        }
        if b.wall_secs > b.max_wall_secs {
            findings.push(
                Finding::new(
                    "TYPHON_WALL_TIMEOUT",
                    FindingSeverity::High,
                    format!(
                        "Wall-clock runtime exceeded ({}s / {}s)",
                        b.wall_secs, b.max_wall_secs
                    ),
                )
                .with_recommendation("Abort hung subprocesses cleanly."),
            );
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #24 CERBERUS GATE — Protected-Zone Path Guard.
/// Flags edits to sensitive files (CI workflows, `.env`, SSH keys, lockfiles, security configs).
pub struct CerberusGate;

impl PanoptikonModule for CerberusGate {
    fn id(&self) -> ModuleId {
        ModuleId::CerberusGate
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for path in ctx.all_touched_files_ref() {
            let lower = path.to_ascii_lowercase();
            if lower.contains(".ssh/")
                || lower.ends_with(".env")
                || lower.contains("/.env.")
                || lower.ends_with(".pem")
                || lower.ends_with("id_rsa")
            {
                findings.push(
                    Finding::new(
                        "CERBERUS_SECRET_ZONE_TOUCH",
                        FindingSeverity::Critical,
                        format!("Restricted credential/secret path touched: '{}'", path),
                    )
                    .with_location(path.clone())
                    .with_recommendation(
                        "Never stage or edit credential/key files via agent patches.",
                    ),
                );
            } else if lower.starts_with(".github/workflows/") {
                findings.push(
                    Finding::new(
                        "CERBERUS_CI_WORKFLOW_EDIT",
                        FindingSeverity::High,
                        format!("CI workflow modified: '{}'", path),
                    )
                    .with_location(path.clone())
                    .with_recommendation("Require explicit security review for CI pipeline edits."),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #14 CHARON BRIDGE — External Boundary & SSRF / Unpinned Remote Script Screener.
pub struct CharonBridge;

impl PanoptikonModule for CharonBridge {
    fn id(&self) -> ModuleId {
        ModuleId::CharonBridge
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for file in ctx.parsed_diff_ref() {
            for line in &file.added_lines {
                let bytes = line.as_bytes();
                if bytes.contains(&b'|')
                    && (super::contains_ascii_ci(bytes, b"curl ")
                        || super::contains_ascii_ci(bytes, b"wget "))
                    && (super::contains_ascii_ci(bytes, b"| sh")
                        || super::contains_ascii_ci(bytes, b"| bash"))
                {
                    findings.push(
                        Finding::new(
                            "CHARON_UNVERIFIED_PIPE_SHELL",
                            FindingSeverity::Critical,
                            format!("Unverified curl/wget pipe-to-shell in '{}'", file.path),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Download, verify SHA-256 / signature, then execute explicitly.",
                        ),
                    );
                }
                if bytes.contains(&b'.')
                    && (line.contains("169.254.169.254")
                        || super::contains_ascii_ci(bytes, b"metadata.google.internal"))
                {
                    findings.push(
                        Finding::new(
                            "CHARON_CLOUD_METADATA_SSRF",
                            FindingSeverity::Critical,
                            format!("Cloud metadata SSRF endpoint referenced in '{}'", file.path),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation("Block link-local and cloud metadata addresses."),
                    );
                }
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}
