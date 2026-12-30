//! Layer III — Drift & Loop Hygiene:
//! #6 IRON MIRROR, #7 NARCISSUS TRAP, #10 SISYPHUS ENGINE, #22 ATLAS WEIGHT, #27 SCYLLA & CHARYBDIS.

use super::{
    Finding, FindingSeverity, InspectionContext, ModuleId, ModuleVerdict, PanoptikonModule,
};
use std::collections::BTreeMap;

/// #10 SISYPHUS ENGINE — Cross-Session Friction & Doom-Loop Miner.
/// Detects repeated identical tool/compiler failure signatures indicating a stuck loop.
pub struct SisyphusEngine;

impl PanoptikonModule for SisyphusEngine {
    fn id(&self) -> ModuleId {
        ModuleId::SisyphusEngine
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for entry in &ctx.tool_trace {
            if !entry.succeeded {
                let sig = entry
                    .error_signature
                    .clone()
                    .unwrap_or_else(|| format!("{}:{}", entry.tool_name, entry.target));
                *counts.entry(sig).or_insert(0) += 1;
            }
        }
        let mut findings = Vec::new();
        for (sig, count) in counts {
            if count >= 3 {
                findings.push(
                    Finding::new(
                        "SISYPHUS_DOOM_LOOP",
                        if count >= 5 {
                            FindingSeverity::Critical
                        } else {
                            FindingSeverity::High
                        },
                        format!(
                            "Repeated failure signature occurred {} times: {}",
                            count, sig
                        ),
                    )
                    .with_recommendation(
                        "Stop retrying the same command; inspect root cause or ask operator.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #6 IRON MIRROR — Workspace & Crate Boundary Isolation Checker.
/// Flags edits that escape the declared `allowed_scopes` prefixes.
pub struct IronMirror;

impl PanoptikonModule for IronMirror {
    fn id(&self) -> ModuleId {
        ModuleId::IronMirror
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        if ctx.allowed_scopes.is_empty() {
            return ModuleVerdict::pass(self.id(), 1000);
        }
        let mut findings = Vec::new();
        for path in ctx.all_touched_files_ref() {
            let inside = ctx
                .allowed_scopes
                .iter()
                .any(|scope| path.starts_with(scope.trim_end_matches('/')));
            if !inside {
                findings.push(
                    Finding::new(
                        "IRON_MIRROR_OUT_OF_SCOPE",
                        FindingSeverity::High,
                        format!(
                            "Modified '{}' outside declared task scope ({})",
                            path,
                            ctx.allowed_scopes.join(", ")
                        ),
                    )
                    .with_location(path.clone())
                    .with_recommendation(
                        "Revert out-of-scope edits or expand task scope explicitly.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #7 NARCISSUS TRAP — Anti-Sycophancy & Turn-0 Goal-Drift Anchor.
/// Checks whether large multi-file patches drifted away from the frozen Turn-0 goal.
pub struct NarcissusTrap;

impl PanoptikonModule for NarcissusTrap {
    fn id(&self) -> ModuleId {
        ModuleId::NarcissusTrap
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let Some(goal) = ctx.initial_goal.as_deref() else {
            return ModuleVerdict::pass(self.id(), 1000);
        };
        let goal_lower = goal.to_ascii_lowercase();
        let goal_tokens: Vec<&str> = goal_lower
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|w| w.len() >= 4)
            .collect();
        if goal_tokens.is_empty() {
            return ModuleVerdict::pass(self.id(), 1000);
        }

        let touched = ctx.all_touched_files_ref();
        if touched.len() < 4 {
            return ModuleVerdict::pass(self.id(), 1000);
        }

        let unrelated: Vec<String> = touched
            .iter()
            .filter(|p| {
                let pl = p.to_ascii_lowercase();
                !goal_tokens.iter().any(|tok| pl.contains(tok))
            })
            .cloned()
            .collect();

        let mut findings = Vec::new();
        if unrelated.len() == touched.len() {
            findings.push(
                Finding::new(
                    "NARCISSUS_GOAL_DRIFT",
                    FindingSeverity::Warn,
                    format!(
                        "None of the {} touched files match Turn-0 goal keywords ('{}')",
                        touched.len(),
                        goal.trim()
                    ),
                )
                .with_recommendation(
                    "Run a stateless cold review comparing final diff strictly against the Turn-0 goal.",
                ),
            );
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #27 SCYLLA & CHARYBDIS — Safe Third-Option Worktree Escape Hatch.
/// Flags high-risk mass rewrites or schema changes and recommends an isolated git worktree.
pub struct ScyllaCharybdis;

impl PanoptikonModule for ScyllaCharybdis {
    fn id(&self) -> ModuleId {
        ModuleId::ScyllaCharybdis
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        let touched = ctx.all_touched_files_ref();
        if touched.len() >= 15 {
            findings.push(
                Finding::new(
                    "SCYLLA_MASS_REWRITE_WORKTREE",
                    FindingSeverity::Warn,
                    format!(
                        "Patch touches {} files — high risk for direct main-branch editing",
                        touched.len()
                    ),
                )
                .with_recommendation(
                    "Use Option 3: isolate this refactor in a dedicated git worktree before merging.",
                ),
            );
        }
        for file in ctx.parsed_diff_ref() {
            if file.added_lines.iter().any(|l| {
                let bytes = l.as_bytes();
                super::contains_ascii_ci(bytes, b"drop table")
                    || super::contains_ascii_ci(bytes, b"truncate table")
                    || super::contains_ascii_ci(bytes, b"drop column")
                    || super::contains_ascii_ci(bytes, b"drop schema")
                    || super::contains_ascii_ci(bytes, b"drop index")
            }) {
                findings.push(
                    Finding::new(
                        "SCYLLA_DESTRUCTIVE_SCHEMA_CHANGE",
                        FindingSeverity::High,
                        format!(
                            "Destructive schema change (DROP/TRUNCATE) detected in '{}'",
                            file.path
                        ),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation(
                        "Test migration in an isolated worktree against a snapshot backup first.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #22 ATLAS WEIGHT — Tech-Debt & Complexity Budget Tracker.
/// Flags oversized single-file diff additions and net-new TODO/FIXME debt.
pub struct AtlasWeight;

impl PanoptikonModule for AtlasWeight {
    fn id(&self) -> ModuleId {
        ModuleId::AtlasWeight
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for file in ctx.parsed_diff_ref() {
            if file.added_lines.len() > 600 {
                findings.push(
                    Finding::new(
                        "ATLAS_MONOLITH_GROWTH",
                        FindingSeverity::Warn,
                        format!(
                            "File '{}' grew by {} lines in a single patch",
                            file.path,
                            file.added_lines.len()
                        ),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation("Split large modules into cohesive submodules."),
                );
            }
            let added_todos = file
                .added_lines
                .iter()
                .filter(|l| l.contains("TODO") || l.contains("FIXME") || l.contains("HACK"))
                .count();
            let removed_todos = file
                .removed_lines
                .iter()
                .filter(|l| l.contains("TODO") || l.contains("FIXME") || l.contains("HACK"))
                .count();
            let deep_nested = file
                .added_lines
                .iter()
                .filter(|l| {
                    let spaces = l.bytes().take_while(|&b| b == b' ').count();
                    spaces >= 24 && !l.trim().is_empty()
                })
                .count();
            if deep_nested >= 5 {
                findings.push(
                    Finding::new(
                        "ATLAS_DEEP_NESTING",
                        FindingSeverity::Warn,
                        format!(
                            "{} deeply nested lines (>=6 indent levels) added in '{}'",
                            deep_nested, file.path
                        ),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation(
                        "Extract helper functions or use early returns to flatten control flow.",
                    ),
                );
            }
            if added_todos > removed_todos + 2 {
                findings.push(
                    Finding::new(
                        "ATLAS_TODO_DEBT_SPIKE",
                        FindingSeverity::Warn,
                        format!(
                            "Net +{} TODO/FIXME/HACK markers introduced in '{}'",
                            added_todos - removed_todos,
                            file.path
                        ),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation("Resolve deferred placeholders or track them explicitly."),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}
