//! Layer VI — Impact & Audit Enforcement:
//! #12 MEDEA CALCULUS, #25 HADES LEDGER, #30 LEVIATHAN PROTOCOL.

use super::{
    Finding, FindingSeverity, InspectionContext, ModuleId, ModuleVerdict, PanoptikonModule,
    ReceiptRecord,
};
use std::collections::BTreeSet;

/// #12 MEDEA CALCULUS — Downstream Dependent Crate & Targeted Test Selector.
/// Maps edits in foundational crates (`pandora-types`, `pandora-sandbox`, `pandora-runtime`)
/// to downstream workspace dependents that must be verified.
pub struct MedeaCalculus;

impl PanoptikonModule for MedeaCalculus {
    fn id(&self) -> ModuleId {
        ModuleId::MedeaCalculus
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut edited_crates: BTreeSet<String> = BTreeSet::new();
        for path in ctx.all_touched_files_ref() {
            if let Some(rest) = path.strip_prefix("crates/")
                && let Some(name) = rest.split('/').next()
                && !name.is_empty()
            {
                edited_crates.insert(name.to_owned());
            }
        }

        let mut downstream: BTreeSet<String> = BTreeSet::new();
        if !ctx.crate_reverse_deps.is_empty() {
            let mut queue: Vec<String> = edited_crates.iter().cloned().collect();
            while let Some(curr) = queue.pop() {
                if let Some(dependents) = ctx.crate_reverse_deps.get(&curr) {
                    for dep in dependents {
                        if !edited_crates.contains(dep) && downstream.insert(dep.clone()) {
                            queue.push(dep.clone());
                        }
                    }
                }
            }
        } else {
            for crate_name in &edited_crates {
                match crate_name.as_str() {
                    "pandora-types" => downstream.extend([
                        "pandora-runtime".to_owned(),
                        "pandora-provider".to_owned(),
                        "pandora-harnesses".to_owned(),
                        "pandora-service".to_owned(),
                        "pandora-cli".to_owned(),
                    ]),
                    "pandora-sandbox" => {
                        downstream.extend(["pandora-runtime".to_owned(), "pandora-cli".to_owned()])
                    }
                    "agent-net-core" => downstream.extend([
                        "pandora-runtime".to_owned(),
                        "pandora-service".to_owned(),
                        "pandora-cli".to_owned(),
                    ]),
                    "pandora-runtime" => downstream.extend([
                        "pandora-service".to_owned(),
                        "pandora-cli".to_owned(),
                        "pandora-studio".to_owned(),
                    ]),
                    _ => {}
                }
            }
        }

        let mut findings = Vec::new();
        if !downstream.is_empty() {
            let deps: Vec<String> = downstream.into_iter().collect();
            let p_flags: Vec<String> = deps.iter().map(|d| format!("-p {d}")).collect();
            findings.push(
                Finding::new(
                    "MEDEA_DOWNSTREAM_IMPACT",
                    FindingSeverity::Info,
                    format!(
                        "Edited crate(s) impact {} downstream dependent(s): {}",
                        deps.len(),
                        deps.join(", ")
                    ),
                )
                .with_recommendation(format!("Run: cargo test {}", p_flags.join(" "))),
            );
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #25 HADES LEDGER — Tamper-Evident Receipt Hash-Chain & Audit Timeline Verifier.
/// Validates cryptographic hash-chain continuity across recorded `ReceiptRecord` entries.
pub struct HadesLedger;

impl PanoptikonModule for HadesLedger {
    fn id(&self) -> ModuleId {
        ModuleId::HadesLedger
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        let mut expected_prev: Option<&str> = None;
        for rec in &ctx.receipts {
            if let Some(prev) = expected_prev
                && rec.prev_hash != prev
            {
                findings.push(
                    Finding::new(
                        "HADES_BROKEN_CHAIN_LINK",
                        FindingSeverity::Critical,
                        format!(
                            "Receipt '{}' prev_hash mismatch (audit ledger linkage broken)",
                            rec.id
                        ),
                    )
                    .with_location(rec.id.clone())
                    .with_recommendation(
                        "Investigate potential audit log tampering or truncation.",
                    ),
                );
            }
            let computed = ReceiptRecord::compute_hash(&rec.prev_hash, &rec.payload);
            if computed != rec.hash {
                findings.push(
                    Finding::new(
                        "HADES_HASH_TAMPERED",
                        FindingSeverity::Critical,
                        format!(
                            "Receipt '{}' digest does not match SHA-256(prev_hash|payload)",
                            rec.id
                        ),
                    )
                    .with_location(rec.id.clone())
                    .with_recommendation("Quarantine tampered audit ledger immediately."),
                );
            }
            expected_prev = Some(rec.hash.as_str());
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #30 LEVIATHAN PROTOCOL — Atomic Pre-Flight Checkpoint & Rollback Readiness Check.
/// Ensures wide multi-file refactors have a verified rollback checkpoint ready.
pub struct LeviathanProtocol;

impl PanoptikonModule for LeviathanProtocol {
    fn id(&self) -> ModuleId {
        ModuleId::LeviathanProtocol
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        let touched = ctx.all_touched_files_ref().len();
        if touched >= 5 && !ctx.checkpoint_ready {
            findings.push(
                Finding::new(
                    "LEVIATHAN_NO_ROLLBACK_CHECKPOINT",
                    FindingSeverity::High,
                    format!(
                        "Multi-file operation ({} files) has no verified rollback checkpoint",
                        touched
                    ),
                )
                .with_recommendation(
                    "Create a git commit or .pandora/tx checkpoint before applying wide changes.",
                ),
            );
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}
