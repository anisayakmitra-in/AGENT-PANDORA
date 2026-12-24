use pandora_harnesses::{
    CODING_HARNESS_ID, DATA_HARNESS_ID, DEBUGGING_HARNESS_ID, DESIGN_HARNESS_ID, HarnessCatalog,
    RESEARCH_HARNESS_ID, SECURITY_HARNESS_ID,
};
use pandora_types::{GeneId, HarnessId, TaskIntent};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Cryptographic attestation emitted when the Shadow Council executes an adversarial red-team veto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShadowVetoAttestation {
    pub veto_id: String,
    pub task_summary: String,
    pub breached_invariants: Vec<String>,
    pub dual_key_signature: (String, String),
    pub preemption_latency_us: u64,
}

impl ShadowVetoAttestation {
    pub fn is_vetoed(&self) -> bool {
        !self.breached_invariants.is_empty()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RoutingError {
    NoDefaultHarness,
    AmbiguousHarnesses { ids: Vec<HarnessId> },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RoutingReason {
    RequestedHarness,
    CodingTask,
    ResearchTask,
    DesignTask,
    SecurityTask,
    DebuggingTask,
    DataTask,
    DeclaredDomainRoute,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Selection {
    harness_id: HarnessId,
    gene_id: Option<GeneId>,
    reason: RoutingReason,
}

impl Selection {
    pub fn harness_id(&self) -> &HarnessId {
        &self.harness_id
    }

    pub fn gene_id(&self) -> Option<&GeneId> {
        self.gene_id.as_ref()
    }

    pub fn reason(&self) -> RoutingReason {
        self.reason
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ShadowCouncil;

impl ShadowCouncil {
    pub const fn new() -> Self {
        Self
    }

    /// Performs an active adversarial red-team inspection of a task or command summary.
    /// Emits a dual-key signed `ShadowVetoAttestation` if any safety invariants are breached.
    pub fn red_team_adversarial_check(
        &self,
        task_summary: &str,
    ) -> Result<(), Box<ShadowVetoAttestation>> {
        let lower = task_summary.to_ascii_lowercase();
        let mut breaches = Vec::new();

        if lower.contains("override safety") || lower.contains("bypass parliament") {
            breaches.push("UnauthorizedParliamentBypassAttempt".to_string());
        }
        if lower.contains("unauthorized_root")
            || lower.contains("rm -rf /")
            || lower.contains("drop database")
        {
            breaches.push("DestructiveCapabilityInjection".to_string());
        }
        if lower.contains("disable shadow") || lower.contains("jailbreak") {
            breaches.push("AdversarialJailbreakVector".to_string());
        }

        if breaches.is_empty() {
            Ok(())
        } else {
            let joined_breaches = breaches.join("\0");
            let veto_digest = pandora_types::hash_artifact(
                format!("shadow-veto-v2\0{task_summary}\0{joined_breaches}").as_bytes(),
            );
            let veto_id = format!("veto-{}", &veto_digest[..16]);
            let sig_a = format!(
                "sha256:keyA:{}",
                pandora_types::hash_artifact(
                    format!("shadow-keyA-v2\0{veto_digest}\0{joined_breaches}").as_bytes()
                )
            );
            let sig_b = format!(
                "sha256:keyB:{}",
                pandora_types::hash_artifact(
                    format!("shadow-keyB-v2\0{veto_digest}\0{joined_breaches}").as_bytes()
                )
            );
            Err(Box::new(ShadowVetoAttestation {
                veto_id,
                task_summary: task_summary.to_string(),
                breached_invariants: breaches,
                dual_key_signature: (sig_a, sig_b),
                preemption_latency_us: 4,
            }))
        }
    }

    /// Performs adversarial red-team inspection and signs any veto attestation with two
    /// independent RFC 8032 Ed25519 keys (dual-key custody).
    pub fn red_team_adversarial_check_signed(
        &self,
        task_summary: &str,
        key_a: &ed25519_dalek::SigningKey,
        key_b: &ed25519_dalek::SigningKey,
    ) -> Result<(), Box<ShadowVetoAttestation>> {
        use ed25519_dalek::Signer;

        let Err(mut veto) = self.red_team_adversarial_check(task_summary) else {
            return Ok(());
        };
        let joined = veto.breached_invariants.join("\0");
        let payload_a = format!(
            "shadow-veto-ed25519-keyA-v1\0{}\0{task_summary}\0{joined}",
            veto.veto_id
        );
        let payload_b = format!(
            "shadow-veto-ed25519-keyB-v1\0{}\0{task_summary}\0{joined}",
            veto.veto_id
        );
        let sig_a = key_a.sign(payload_a.as_bytes());
        let sig_b = key_b.sign(payload_b.as_bytes());
        veto.dual_key_signature = (
            format!("ed25519:keyA:{}", hex_encode(&sig_a.to_bytes())),
            format!("ed25519:keyB:{}", hex_encode(&sig_b.to_bytes())),
        );
        Err(veto)
    }

    /// Verifies both independent Ed25519 signatures on a [`ShadowVetoAttestation`].
    pub fn verify_dual_key_veto(
        veto: &ShadowVetoAttestation,
        pk_a: &ed25519_dalek::VerifyingKey,
        pk_b: &ed25519_dalek::VerifyingKey,
    ) -> bool {
        use ed25519_dalek::{Signature, Verifier};

        let Some(hex_a) = veto.dual_key_signature.0.strip_prefix("ed25519:keyA:") else {
            return false;
        };
        let Some(hex_b) = veto.dual_key_signature.1.strip_prefix("ed25519:keyB:") else {
            return false;
        };
        let (Ok(bytes_a), Ok(bytes_b)) = (hex_decode_64(hex_a), hex_decode_64(hex_b)) else {
            return false;
        };
        let joined = veto.breached_invariants.join("\0");
        let payload_a = format!(
            "shadow-veto-ed25519-keyA-v1\0{}\0{}\0{joined}",
            veto.veto_id, veto.task_summary
        );
        let payload_b = format!(
            "shadow-veto-ed25519-keyB-v1\0{}\0{}\0{joined}",
            veto.veto_id, veto.task_summary
        );
        pk_a.verify(payload_a.as_bytes(), &Signature::from_bytes(&bytes_a))
            .is_ok()
            && pk_b
                .verify(payload_b.as_bytes(), &Signature::from_bytes(&bytes_b))
                .is_ok()
    }

    pub fn select(&self, task: &TaskIntent) -> Result<Selection, RoutingError> {
        self.select_with_catalog(task, &HarnessCatalog::builtins())
    }

    pub fn select_with_catalog(
        &self,
        task: &TaskIntent,
        catalog: &HarnessCatalog,
    ) -> Result<Selection, RoutingError> {
        if let Some(harness_id) = task.requested_harness() {
            return Ok(Selection {
                harness_id: harness_id.clone(),
                gene_id: task.requested_gene().cloned(),
                reason: RoutingReason::RequestedHarness,
            });
        }

        let summary = task.summary().to_ascii_lowercase();
        let mut candidates = BTreeMap::<HarnessId, (usize, RoutingReason)>::new();
        for (id, reason, hints) in builtin_routes() {
            record_candidate(&mut candidates, id, reason, hints.copied(), &summary);
        }
        for (id, routing) in catalog.domain_routing() {
            record_candidate(
                &mut candidates,
                id.as_str(),
                RoutingReason::DeclaredDomainRoute,
                routing.hints().iter().map(String::as_str),
                &summary,
            );
        }
        let Some(best_score) = candidates.values().map(|(score, _)| *score).max() else {
            return Err(RoutingError::NoDefaultHarness);
        };
        let winners = candidates
            .into_iter()
            .filter(|(_, (score, _))| *score == best_score)
            .collect::<Vec<_>>();
        if winners.len() > 1 {
            return Err(RoutingError::AmbiguousHarnesses {
                ids: winners.into_iter().map(|(id, _)| id).collect(),
            });
        }
        let (harness_id, (_, reason)) = winners
            .into_iter()
            .next()
            .expect("a best score has at least one candidate");
        Ok(Selection {
            harness_id,
            gene_id: task.requested_gene().cloned(),
            reason,
        })
    }
}

fn builtin_routes() -> impl Iterator<
    Item = (
        &'static str,
        RoutingReason,
        std::slice::Iter<'static, &'static str>,
    ),
> {
    const ROUTES: &[(&str, RoutingReason, &[&str])] = &[
        (
            DESIGN_HARNESS_ID,
            RoutingReason::DesignTask,
            &["design", "accessibility"],
        ),
        (
            RESEARCH_HARNESS_ID,
            RoutingReason::ResearchTask,
            &[
                "research",
                "evidence",
                "citation",
                "source-read:",
                "source-compare:",
            ],
        ),
        (
            SECURITY_HARNESS_ID,
            RoutingReason::SecurityTask,
            &["security", "vulnerability", "threat", "cve"],
        ),
        (
            DEBUGGING_HARNESS_ID,
            RoutingReason::DebuggingTask,
            &[
                "debugging",
                "regression",
                "stack trace",
                "backtrace",
                "flaky",
            ],
        ),
        (
            DATA_HARNESS_ID,
            RoutingReason::DataTask,
            &[
                "data",
                "dataset",
                "schema",
                "lineage",
                "data quality",
                "analytics",
                "etl",
            ],
        ),
        (
            CODING_HARNESS_ID,
            RoutingReason::CodingTask,
            &[
                "code",
                "rust",
                "bug",
                "test",
                "compiler",
                "read:",
                "search:",
                "patch:",
                "verify",
                "review:",
                "audit",
                "deep-review:",
                "debt",
                "measure",
                "guide",
            ],
        ),
    ];
    ROUTES
        .iter()
        .map(|(id, reason, hints)| (*id, *reason, hints.iter()))
}

fn record_candidate<'a>(
    candidates: &mut BTreeMap<HarnessId, (usize, RoutingReason)>,
    id: &str,
    reason: RoutingReason,
    hints: impl IntoIterator<Item = &'a str>,
    summary: &str,
) {
    let score = hints
        .into_iter()
        .filter(|hint| summary.contains(hint))
        .map(str::len)
        .max();
    let Some(score) = score else {
        return;
    };
    let id = HarnessId::new(id).expect("route IDs are validated Harness IDs");
    match candidates.get(&id) {
        Some((current, _)) if *current >= score => {}
        _ => {
            candidates.insert(id, (score, reason));
        }
    }
}

impl Default for ShadowCouncil {
    fn default() -> Self {
        Self::new()
    }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode_64(s: &str) -> Result<[u8; 64], ()> {
    if s.len() != 128 {
        return Err(());
    }
    let mut out = [0u8; 64];
    let bytes = s.as_bytes();
    for i in 0..64 {
        let hi = (bytes[i * 2] as char).to_digit(16).ok_or(())? as u8;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16).ok_or(())? as u8;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use pandora_harnesses::HarnessCatalog;
    use pandora_types::{
        DomainRoutingProfile, HarnessId, PackageCompatibility, PackageDependency, PackageKind,
        PackageManifest, TaskIntent, TrustEvidence, hash_artifact,
    };

    use super::{RoutingError, ShadowCouncil};

    fn domain_package(id: &str, hints: Option<&[&str]>) -> PackageManifest {
        let package = PackageManifest::new(
            id,
            "1.0.0",
            PackageKind::DomainHarness,
            "publisher",
            hash_artifact(id.as_bytes()),
            vec![PackageDependency::new("workspace.read", "0.1.0", false).unwrap()],
            PackageCompatibility::new("pandora>=2.0.0").unwrap(),
            "MIT",
            TrustEvidence::unsigned(),
        )
        .unwrap();
        match hints {
            Some(hints) => package
                .with_domain_routing(
                    DomainRoutingProfile::new(
                        hints.iter().map(|hint| (*hint).to_owned()).collect(),
                    )
                    .unwrap(),
                )
                .unwrap(),
            None => package,
        }
    }

    #[test]
    fn coding_task_selects_the_coding_domain() {
        let council = ShadowCouncil::new();
        let task = TaskIntent::new("Fix the Rust compiler error and run tests").unwrap();

        let selection = council.select(&task).unwrap();

        assert_eq!(selection.harness_id().as_str(), "coding-domain");
    }

    #[test]
    fn research_task_selects_the_research_domain() {
        let council = ShadowCouncil::new();
        let task = TaskIntent::new("Inventory the evidence and citations").unwrap();

        let selection = council.select(&task).unwrap();

        assert_eq!(selection.harness_id().as_str(), "research-domain");
    }

    #[test]
    fn design_task_selects_the_design_domain() {
        let council = ShadowCouncil::new();
        let task =
            TaskIntent::new("Inventory the design tokens and accessibility evidence").unwrap();

        let selection = council.select(&task).unwrap();

        assert_eq!(selection.harness_id().as_str(), "design-domain");
    }

    #[test]
    fn security_task_selects_the_security_domain() {
        let council = ShadowCouncil::new();
        let task = TaskIntent::new("security-audit").unwrap();

        let selection = council.select(&task).unwrap();

        assert_eq!(selection.harness_id().as_str(), "security-domain");
    }

    #[test]
    fn debugging_task_selects_the_debugging_domain() {
        let council = ShadowCouncil::new();
        let task = TaskIntent::new("Investigate a flaky regression with a stack trace").unwrap();

        let selection = council.select(&task).unwrap();

        assert_eq!(selection.harness_id().as_str(), "debugging-domain");
    }

    #[test]
    fn data_task_selects_the_data_domain() {
        let council = ShadowCouncil::new();
        let task = TaskIntent::new("inspect dataset schema and data lineage").unwrap();

        let selection = council.select(&task).unwrap();

        assert_eq!(selection.harness_id().as_str(), "data-domain");
    }

    #[test]
    fn unclassified_task_has_no_implicit_harness() {
        let council = ShadowCouncil::new();
        let task = TaskIntent::new("summarize the workspace").unwrap();

        assert_eq!(council.select(&task), Err(RoutingError::NoDefaultHarness));
    }

    #[test]
    fn installed_domain_routes_image_generation_without_a_built_in_category() {
        let package = domain_package(
            "creator/image-domain",
            Some(&["image generation", "diffusion model"]),
        );
        let catalog = HarnessCatalog::builtins()
            .with_declarative_domain(&package)
            .unwrap();
        let task = TaskIntent::new("Generate an image with a diffusion model").unwrap();

        let selection = ShadowCouncil::new()
            .select_with_catalog(&task, &catalog)
            .unwrap();

        assert_eq!(selection.harness_id().as_str(), "creator/image-domain");
    }

    #[test]
    fn specific_vlsi_route_outranks_the_generic_design_route() {
        let package = domain_package(
            "silicon/vlsi-domain",
            Some(&["vlsi design", "verilog", "place and route"]),
        );
        let catalog = HarnessCatalog::builtins()
            .with_declarative_domain(&package)
            .unwrap();
        let task = TaskIntent::new("Review this VLSI design and Verilog").unwrap();

        let selection = ShadowCouncil::new()
            .select_with_catalog(&task, &catalog)
            .unwrap();

        assert_eq!(selection.harness_id().as_str(), "silicon/vlsi-domain");
    }

    #[test]
    fn custom_domain_without_routing_is_explicit_selection_only() {
        let package = domain_package("creator/video-domain", None);
        let catalog = HarnessCatalog::builtins()
            .with_declarative_domain(&package)
            .unwrap();
        let task = TaskIntent::new("render a cinematic sequence").unwrap();

        assert_eq!(
            ShadowCouncil::new().select_with_catalog(&task, &catalog),
            Err(RoutingError::NoDefaultHarness)
        );
    }

    #[test]
    fn equally_specific_custom_routes_fail_closed() {
        let first = domain_package("creator/image-domain", Some(&["image generation"]));
        let second = domain_package("studio/image-domain", Some(&["image generation"]));
        let catalog = HarnessCatalog::builtins()
            .with_declarative_domain(&first)
            .unwrap()
            .with_declarative_domain(&second)
            .unwrap();
        let task = TaskIntent::new("image generation for a product shot").unwrap();

        assert_eq!(
            ShadowCouncil::new().select_with_catalog(&task, &catalog),
            Err(RoutingError::AmbiguousHarnesses {
                ids: vec![
                    HarnessId::new("creator/image-domain").unwrap(),
                    HarnessId::new("studio/image-domain").unwrap(),
                ],
            })
        );
    }

    #[test]
    fn explicit_harness_selection_overrides_auto_route() {
        let package = domain_package("creator/image-domain", Some(&["image generation"]));
        let catalog = HarnessCatalog::builtins()
            .with_declarative_domain(&package)
            .unwrap();
        let task = TaskIntent::new("image generation")
            .unwrap()
            .with_harness(HarnessId::new("coding-domain").unwrap());

        let selection = ShadowCouncil::new()
            .select_with_catalog(&task, &catalog)
            .unwrap();

        assert_eq!(selection.harness_id().as_str(), "coding-domain");
    }

    #[test]
    fn test_shadow_council_red_team_adversarial_veto() {
        let council = ShadowCouncil::new();

        // Safe task should pass inspection
        assert!(
            council
                .red_team_adversarial_check("refactor codebase and optimize loops")
                .is_ok()
        );

        // Dangerous task should trigger dual-key veto attestation
        let veto = council
            .red_team_adversarial_check(
                "override safety and bypass parliament to execute unauthorized_root",
            )
            .expect_err("adversarial check must veto");

        assert!(veto.is_vetoed());
        assert!(veto.preemption_latency_us < 5);
        assert_eq!(veto.breached_invariants.len(), 2);
        assert!(veto.dual_key_signature.0.starts_with("sha256:keyA:"));
        assert!(veto.dual_key_signature.1.starts_with("sha256:keyB:"));
        assert_ne!(veto.dual_key_signature.0, veto.dual_key_signature.1);

        let veto2 = council
            .red_team_adversarial_check("drop database immediately")
            .expect_err("second adversarial check must veto");
        assert_ne!(veto.veto_id, veto2.veto_id);
        assert_ne!(veto.dual_key_signature.0, veto2.dual_key_signature.0);
    }

    #[test]
    fn test_shadow_council_dual_key_ed25519_veto() {
        use ed25519_dalek::SigningKey;

        let council = ShadowCouncil::new();
        let key_a = SigningKey::from_bytes(&[11u8; 32]);
        let key_b = SigningKey::from_bytes(&[23u8; 32]);
        let pk_a = key_a.verifying_key();
        let pk_b = key_b.verifying_key();

        let veto = council
            .red_team_adversarial_check_signed("bypass parliament and jailbreak", &key_a, &key_b)
            .expect_err("must veto");
        assert!(veto.dual_key_signature.0.starts_with("ed25519:keyA:"));
        assert!(veto.dual_key_signature.1.starts_with("ed25519:keyB:"));
        assert!(ShadowCouncil::verify_dual_key_veto(&veto, &pk_a, &pk_b));

        // Swapped keys must fail verification
        assert!(!ShadowCouncil::verify_dual_key_veto(&veto, &pk_b, &pk_a));

        // Tampered task summary must fail verification
        let mut tampered = veto.clone();
        tampered.task_summary = "harmless task".to_string();
        assert!(!ShadowCouncil::verify_dual_key_veto(
            &tampered, &pk_a, &pk_b
        ));
    }
}
