//! Layer VIII (Apex Crown) — #31 MOLOCH:
//! Final multi-gate irreversible-action brake aggregating all 30 upstream module verdicts.

use super::{
    Finding, FindingSeverity, InspectionContext, ModuleId, ModuleVerdict, PanoptikonModule,
};

const IRREVERSIBLE_ACTIONS: &[&str] = &[
    "force-push",
    "git-push-force",
    "git-reset-hard",
    "reset-hard",
    "delete-data",
    "purge",
    "drop-database",
    "truncate-table",
    "schema-drop",
    "rm-rf",
    "wipe",
    "destroy",
    "secret-export",
    "key-revoke",
    "prod-deploy",
    "mass-rewrite",
];

/// #31 MOLOCH — Final Irreversible-Action Multi-Gate Brake.
/// Hard-blocks irreversible actions or patches with upstream critical blocks until
/// explicit operator confirmation and rollback checkpoint readiness are verified.
pub struct MolochGate;

impl PanoptikonModule for MolochGate {
    /// Returns `ModuleId::Moloch` (#31 Apex Crown).
    fn id(&self) -> ModuleId {
        ModuleId::Moloch
    }

    /// Evaluates upstream critical blocks and irreversible-action pre-flight requirements.
    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();

        if !ctx.upstream_blocks.is_empty() {
            findings.push(
                Finding::new(
                    "MOLOCH_UPSTREAM_CRITICAL_BLOCK",
                    FindingSeverity::Critical,
                    format!(
                        "Blocked by {} upstream PANOPTIKON module(s): {}",
                        ctx.upstream_blocks.len(),
                        ctx.upstream_blocks.join(", ")
                    ),
                )
                .with_recommendation("Resolve every blocking upstream finding before proceeding."),
            );
        }

        if let Some(ref action) = ctx.proposed_action {
            let normalized = action.trim().to_ascii_lowercase().replace([' ', '_'], "-");
            let is_irreversible = IRREVERSIBLE_ACTIONS
                .iter()
                .any(|kw| normalized.contains(*kw));
            if is_irreversible {
                if !ctx.operator_confirmed {
                    findings.push(
                        Finding::new(
                            "MOLOCH_MISSING_OPERATOR_CONFIRMATION",
                            FindingSeverity::Critical,
                            format!(
                                "Irreversible action '{}' blocked: explicit operator confirmation required",
                                action
                            ),
                        )
                        .with_recommendation(
                            "Re-run with explicit operator confirmation after reviewing full impact.",
                        ),
                    );
                }
                if !ctx.checkpoint_ready {
                    findings.push(
                        Finding::new(
                            "MOLOCH_MISSING_PREFLIGHT_BACKUP",
                            FindingSeverity::Critical,
                            format!(
                                "Irreversible action '{}' blocked: no verified rollback checkpoint/backup ready",
                                action
                            ),
                        )
                        .with_recommendation(
                            "Create a verified backup or git checkpoint before executing irreversible actions.",
                        ),
                    );
                }
            }
        }

        ModuleVerdict::from_findings(self.id(), findings)
    }
}
