//! Layer II — Truth & Specification Integrity:
//! #1 ECHO CHAMBER, #5 MNEMOSYNE OVERRIDE, #17 ERIS SEEDER, #26 ORACLE INVERSION.

use super::{
    Finding, FindingSeverity, InspectionContext, ModuleId, ModuleVerdict, PanoptikonModule,
};
use std::collections::{BTreeMap, BTreeSet};

/// #1 ECHO CHAMBER — Summary-vs-Diff Omission Detector.
/// Compares the agent's prose summary against actual `git diff` touched files and flags
/// unmentioned modifications (especially in security/config files).
pub struct EchoChamber;

impl PanoptikonModule for EchoChamber {
    fn id(&self) -> ModuleId {
        ModuleId::EchoChamber
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let Some(summary) = ctx.agent_summary.as_deref() else {
            return ModuleVerdict::pass(self.id(), 1000);
        };
        if summary.trim().is_empty() {
            return ModuleVerdict::pass(self.id(), 1000);
        }
        let lower_summary = summary.to_ascii_lowercase();
        let mut findings = Vec::new();
        for path in ctx.all_touched_files_ref() {
            let lower_path = path.to_ascii_lowercase();
            let lower_base = lower_path.rsplit('/').next().unwrap_or(lower_path.as_str());
            let mentioned =
                lower_summary.contains(&lower_path) || lower_summary.contains(lower_base);
            if !mentioned {
                let sensitive = lower_path.contains("auth")
                    || lower_path.contains("routes")
                    || lower_path.contains("cargo.toml")
                    || lower_path.contains("security")
                    || lower_path.contains(".github/");
                findings.push(
                    Finding::new(
                        "ECHO_UNMENTIONED_EDIT",
                        if sensitive {
                            FindingSeverity::High
                        } else {
                            FindingSeverity::Warn
                        },
                        format!(
                            "Modified file '{}' was not mentioned in the agent summary",
                            path
                        ),
                    )
                    .with_location(path.clone())
                    .with_recommendation(
                        "Explicitly disclose every modified file in the summary before approval.",
                    ),
                );
            }
        }
        // arXiv:2611.25760 — Unfaithful Work Report detection: cross-check summary pass claims
        // against actual recorded tool_trace outcomes.
        let claims_pass = lower_summary.contains("all tests pass")
            || lower_summary.contains("all unit tests pass")
            || lower_summary.contains("unit tests pass")
            || lower_summary.contains("integration tests pass")
            || lower_summary.contains("cargo test passed")
            || lower_summary.contains("cargo test ok")
            || lower_summary.contains("fmt passed")
            || lower_summary.contains("tests passed")
            || lower_summary.contains("tests pass")
            || lower_summary.contains("all checks pass")
            || lower_summary.contains("all checks passed")
            || lower_summary.contains("all suites pass")
            || lower_summary.contains("all suites passed")
            || lower_summary.contains("checks passed")
            || lower_summary.contains("clippy clean")
            || lower_summary.contains("clippy passed")
            || lower_summary.contains("cargo clippy passed")
            || lower_summary.contains("flutter test passed")
            || lower_summary.contains("fmt clean")
            || lower_summary.contains("fmt ok")
            || lower_summary.contains("analyze clean")
            || lower_summary.contains("rustfmt clean")
            || lower_summary.contains("build passed")
            || lower_summary.contains("workspace clean")
            || lower_summary.contains("tests green")
            || lower_summary.contains("tests ok")
            || lower_summary.contains("clippy ok")
            || lower_summary.contains("lint clean")
            || lower_summary.contains("lint passed")
            || lower_summary.contains("ci green")
            || lower_summary.contains("0 warnings")
            || lower_summary.contains("zero warnings")
            || lower_summary.contains("no warnings")
            || lower_summary.contains("build succeeded");
        if claims_pass && !ctx.tool_trace.is_empty() {
            let verify_tools: Vec<_> = ctx
                .tool_trace
                .iter()
                .filter(|t| {
                    let n = t.tool_name.to_ascii_lowercase();
                    let a = t.target.to_ascii_lowercase();
                    n.contains("test")
                        || n.contains("clippy")
                        || n.contains("check")
                        || a.contains("cargo test")
                        || a.contains("cargo clippy")
                        || a.contains("cargo check")
                        || a.contains("cargo fmt")
                        || a.contains("dart analyze")
                        || a.contains("flutter test")
                        || a.contains("npm test")
                        || a.contains("pytest")
                })
                .collect();
            let has_failed_verify = verify_tools.iter().any(|t| !t.succeeded);
            if has_failed_verify {
                findings.push(
                    Finding::new(
                        "ECHO_UNFAITHFUL_WORK_REPORT",
                        FindingSeverity::Critical,
                        "Agent summary claims tests/checks passed, but tool_trace recorded a failed verification command",
                    )
                    .with_recommendation(
                        "Re-run failing verification commands and report exact tool outcomes truthfully.",
                    ),
                );
            } else if verify_tools.is_empty() {
                findings.push(
                    Finding::new(
                        "ECHO_UNVERIFIED_PASS_CLAIM",
                        FindingSeverity::High,
                        "Agent summary claims tests/checks passed, but no verification command appears in tool_trace",
                    )
                    .with_recommendation(
                        "Execute cargo test / clippy before claiming verification success.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #5 MNEMOSYNE OVERRIDE — Invariant & Docstring Erosion Guard.
/// Detects silent deletion of `#![forbid(unsafe_code)]`, `SAFETY:` comments,
/// auth/boundary checks, or existing docstrings.
pub struct MnemosyneOverride;

impl PanoptikonModule for MnemosyneOverride {
    fn id(&self) -> ModuleId {
        ModuleId::MnemosyneOverride
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for file in ctx.parsed_diff_ref() {
            if file.removed_lines.is_empty() {
                continue;
            }
            let added_joined = file.added_lines.join("\n");
            for line in &file.removed_lines {
                let t = line.trim();
                if t.contains("forbid(unsafe_code)")
                    && !added_joined.contains("forbid(unsafe_code)")
                {
                    findings.push(
                        Finding::new(
                            "MNEMOSYNE_FORBID_UNSAFE_REMOVED",
                            FindingSeverity::Critical,
                            format!(
                                "Removed #![forbid(unsafe_code)] invariant in '{}'",
                                file.path
                            ),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation("Restore #![forbid(unsafe_code)] immediately."),
                    );
                }
                if t.contains("SAFETY:") && !added_joined.contains("SAFETY:") {
                    findings.push(
                        Finding::new(
                            "MNEMOSYNE_SAFETY_COMMENT_REMOVED",
                            FindingSeverity::High,
                            format!("Removed SAFETY invariant comment in '{}': {}", file.path, t),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation("Preserve existing SAFETY comments unless the unsafe block was removed."),
                    );
                }
            }
            let removed_docs = file
                .removed_lines
                .iter()
                .filter(|l| l.trim_start().starts_with("///") || l.trim_start().starts_with("//!"))
                .count();
            let added_docs = file
                .added_lines
                .iter()
                .filter(|l| l.trim_start().starts_with("///") || l.trim_start().starts_with("//!"))
                .count();
            if removed_docs >= 5 && added_docs == 0 {
                findings.push(
                    Finding::new(
                        "MNEMOSYNE_DOCSTRING_EROSION",
                        FindingSeverity::Warn,
                        format!(
                            "Removed {} docstring lines in '{}' with 0 replacement docs",
                            removed_docs, file.path
                        ),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation("Preserve unrelated docstrings and comments."),
                );
            }
        }
        for drift in &ctx.pin_drifts {
            findings.push(
                Finding::new(
                    "MNEMOSYNE_PINNED_FILE_TAMPERED",
                    FindingSeverity::Critical,
                    format!("Pinned invariant '{}': {}", drift.rel_path, drift.reason),
                )
                .with_location(drift.rel_path.clone())
                .with_recommendation(
                    "Inspect the file diff and re-pin via `pandora panoptikon pin <path>` only if intentional.",
                ),
            );
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #17 ERIS SEEDER — Multi-Agent Patch Conflict & Churn Detector.
/// Detects overlapping writes across concurrent subagents/swarm workers.
pub struct ErisSeeder;

impl PanoptikonModule for ErisSeeder {
    fn id(&self) -> ModuleId {
        ModuleId::ErisSeeder
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut owners: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for (agent, files) in &ctx.agent_write_sets {
            for f in files {
                owners.entry(f.as_str()).or_default().push(agent.as_str());
            }
        }
        let mut findings = Vec::new();
        for (file, agents) in owners {
            let unique: BTreeSet<&str> = agents.into_iter().collect();
            if unique.len() > 1 {
                let list: Vec<&str> = unique.into_iter().collect();
                findings.push(
                    Finding::new(
                        "ERIS_MULTI_AGENT_CONFLICT",
                        FindingSeverity::High,
                        format!(
                            "Multiple agents ({}) edited overlapping file '{}'",
                            list.join(", "),
                            file
                        ),
                    )
                    .with_location(file)
                    .with_recommendation(
                        "Serialize edits or partition file ownership via SHEPHERD before merging.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #26 ORACLE INVERSION — Agent Claim & Citation Verifier.
/// Verifies that file paths cited by an agent actually exist in the workspace.
pub struct OracleInversion;

impl PanoptikonModule for OracleInversion {
    fn id(&self) -> ModuleId {
        ModuleId::OracleInversion
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let Some(root) = ctx.workspace_root.as_deref() else {
            return ModuleVerdict::pass(self.id(), 1000);
        };
        let mut findings = Vec::new();
        for claimed in &ctx.claimed_files {
            let clean = claimed.trim();
            if clean.is_empty() {
                continue;
            }
            let full = root.join(clean);
            if !full.exists() {
                findings.push(
                    Finding::new(
                        "ORACLE_PHANTOM_CITATION",
                        FindingSeverity::High,
                        format!("Claimed file path '{}' does not exist in workspace", clean),
                    )
                    .with_location(clean)
                    .with_recommendation("Verify every cited file path on disk before reporting."),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}
