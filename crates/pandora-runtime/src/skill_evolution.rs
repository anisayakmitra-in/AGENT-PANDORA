//! Wave 5 (`v4.3.5`): GEPA Pareto Frontier, JEPA-Surprise Mutation Proposal,
//! Tripartite Canary Gating, Bayesian Beta-Binomial LCB Gate, Skill Admission Linter,
//! Reflexion Lesson Deduplication, Holdout Suite Isolation, O(1) Canary Rollback,
//! Shadow Council Adversarial Veto, and Acyclic Evolution Lineage DAG.

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

/// Feature 41: GEPA Pareto Frontier `(pass_rate, cost, latency_ms)`.
#[derive(Clone, Debug, PartialEq)]
pub struct ParetoCandidate {
    pub id: String,
    pub pass_rate: f64,
    pub cost_usd: f64,
    pub latency_ms: f64,
}

impl ParetoCandidate {
    pub fn dominates(&self, other: &Self) -> bool {
        let ge_pass = self.pass_rate >= other.pass_rate;
        let le_cost = self.cost_usd <= other.cost_usd;
        let le_lat = self.latency_ms <= other.latency_ms;
        let strictly_better = self.pass_rate > other.pass_rate
            || self.cost_usd < other.cost_usd
            || self.latency_ms < other.latency_ms;
        ge_pass && le_cost && le_lat && strictly_better
    }
}

#[derive(Clone, Debug, Default)]
pub struct GepaParetoFrontier {
    frontier: Vec<ParetoCandidate>,
}

impl GepaParetoFrontier {
    pub fn insert(&mut self, candidate: ParetoCandidate) -> bool {
        if self.frontier.iter().any(|c| c.dominates(&candidate)) {
            return false;
        }
        self.frontier.retain(|c| !candidate.dominates(c));
        self.frontier.push(candidate);
        true
    }

    pub fn frontier(&self) -> &[ParetoCandidate] {
        &self.frontier
    }
}

/// Feature 42: JEPA-Surprise-Guided Mutation Proposal.
#[derive(Clone, Debug, PartialEq)]
pub struct SurpriseCluster {
    pub cluster_id: String,
    pub mean_surprise_z: f32,
    pub sample_count: usize,
}

pub fn prioritize_mutation_targets(clusters: &[SurpriseCluster], top_k: usize) -> Vec<String> {
    let mut ranked: Vec<&SurpriseCluster> = clusters
        .iter()
        .filter(|c| c.mean_surprise_z.is_finite() && c.sample_count > 0)
        .collect();
    ranked.sort_by(|a, b| b.mean_surprise_z.total_cmp(&a.mean_surprise_z));
    ranked
        .into_iter()
        .take(top_k)
        .map(|c| c.cluster_id.clone())
        .collect()
}

/// Feature 43: Non-Reflexive Tripartite Canary Gating (`Generator != Critic != Governor`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TripartiteActors {
    pub generator_id: String,
    pub critic_id: String,
    pub governor_id: String,
}

impl TripartiteActors {
    pub fn verify_non_reflexive(&self) -> Result<(), &'static str> {
        if self.generator_id == self.critic_id
            || self.generator_id == self.governor_id
            || self.critic_id == self.governor_id
        {
            return Err("tripartite separation violated: actors must be distinct");
        }
        Ok(())
    }
}

/// Feature 44: Bayesian Beta-Binomial Canary Gate (`95% LCB > baseline_rate`).
/// Uses Beta(alpha = 1 + k, beta = 1 + (n - k)) Wilson/normal quantile LCB at z = 1.64485.
pub fn bayesian_beta_lcb_95(successes: u64, trials: u64) -> f64 {
    let alpha = 1.0 + successes as f64;
    let beta = 1.0 + trials.saturating_sub(successes) as f64;
    let n = alpha + beta;
    let mean = alpha / n;
    let var = (alpha * beta) / (n * n * (n + 1.0));
    (mean - 1.644_85 * var.sqrt()).clamp(0.0, 1.0)
}

pub fn passes_bayesian_canary_gate(
    candidate_successes: u64,
    candidate_trials: u64,
    baseline_rate: f64,
) -> bool {
    candidate_trials > 0
        && bayesian_beta_lcb_95(candidate_successes, candidate_trials) > baseline_rate
}

/// Feature 45: Formal Skill Admission Linter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SkillAdmissionLint {
    pub max_bytes: usize,
    pub forbidden_capabilities: Vec<String>,
}

impl Default for SkillAdmissionLint {
    fn default() -> Self {
        Self {
            max_bytes: 32 * 1024,
            forbidden_capabilities: vec![
                "raw_socket".to_string(),
                "kernel_module".to_string(),
                "bypass_approval".to_string(),
            ],
        }
    }
}

impl SkillAdmissionLint {
    pub fn lint(&self, markdown_body: &str, declared_caps: &[&str]) -> Result<(), String> {
        if markdown_body.trim().is_empty() || markdown_body.len() > self.max_bytes {
            return Err(format!(
                "skill body size {} out of bounds (1..={})",
                markdown_body.len(),
                self.max_bytes
            ));
        }
        for &cap in declared_caps {
            if self.forbidden_capabilities.iter().any(|f| f == cap) {
                return Err(format!("forbidden skill capability: {cap}"));
            }
        }
        Ok(())
    }
}

/// Feature 46: Reflexion episodic lesson deduplication by `ActionSignature`.
#[derive(Clone, Debug, Default)]
pub struct ReflexionLessonStore {
    lessons_by_sig: BTreeMap<String, String>,
}

impl ReflexionLessonStore {
    pub fn record_lesson(&mut self, action_signature: &str, lesson: impl Into<String>) -> bool {
        if self.lessons_by_sig.contains_key(action_signature) {
            return false;
        }
        self.lessons_by_sig
            .insert(action_signature.to_string(), lesson.into());
        true
    }

    pub fn len(&self) -> usize {
        self.lessons_by_sig.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lessons_by_sig.is_empty()
    }
}

/// Feature 47: Holdout evaluation suite isolation via SHA-256 bucket partition.
pub fn is_holdout_case(case_id: &str, holdout_percent: u8) -> bool {
    let mut hasher = Sha256::new();
    hasher.update(b"holdout:");
    hasher.update(case_id.as_bytes());
    let digest = hasher.finalize();
    let bucket = (digest[0] as u16 * 100) / 256;
    bucket < (holdout_percent.min(100) as u16)
}

/// Feature 48: Automated O(1) Canary Rollback with versioned `RollbackReceipt`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct RollbackReceipt {
    pub from_version: u64,
    pub restored_version: u64,
    pub reason: String,
}

#[derive(Clone, Debug)]
pub struct VersionedCanaryPointer {
    stable_version: u64,
    active_version: u64,
}

impl VersionedCanaryPointer {
    pub fn new(initial_version: u64) -> Self {
        Self {
            stable_version: initial_version,
            active_version: initial_version,
        }
    }

    pub fn stage(&mut self, candidate_version: u64) {
        self.active_version = candidate_version;
    }

    pub fn rollback_o1(&mut self, reason: impl Into<String>) -> RollbackReceipt {
        let from = self.active_version;
        self.active_version = self.stable_version;
        RollbackReceipt {
            from_version: from,
            restored_version: self.stable_version,
            reason: reason.into(),
        }
    }

    pub fn active_version(&self) -> u64 {
        self.active_version
    }
}

/// Feature 49: Shadow Council Adversarial Veto.
pub fn shadow_council_permits_promotion(safety_invariants_passed: &[bool]) -> bool {
    !safety_invariants_passed.is_empty() && safety_invariants_passed.iter().all(|&ok| ok)
}

/// Feature 50: Acyclic Evolution Lineage DAG.
#[derive(Clone, Debug, Default)]
pub struct EvolutionLineageDag {
    edges: HashMap<String, Vec<String>>,
}

impl EvolutionLineageDag {
    pub fn add_derivation(&mut self, parent_id: &str, child_id: &str) -> Result<(), &'static str> {
        if parent_id == child_id || self.is_reachable(child_id, parent_id) {
            return Err("cycle detected in evolution lineage DAG");
        }
        self.edges
            .entry(parent_id.to_string())
            .or_default()
            .push(child_id.to_string());
        Ok(())
    }

    fn is_reachable(&self, start: &str, target: &str) -> bool {
        let mut visited = BTreeSet::new();
        let mut queue = VecDeque::new();
        queue.push_back(start.to_string());
        while let Some(node) = queue.pop_front() {
            if node == target {
                return true;
            }
            if visited.insert(node.clone())
                && let Some(children) = self.edges.get(&node)
            {
                for c in children {
                    queue.push_back(c.clone());
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pareto_jepa_prioritization_and_tripartite_gate_work() {
        let mut frontier = GepaParetoFrontier::default();
        assert!(frontier.insert(ParetoCandidate {
            id: "a".to_string(),
            pass_rate: 0.80,
            cost_usd: 0.05,
            latency_ms: 100.0,
        }));
        assert!(!frontier.insert(ParetoCandidate {
            id: "dominated".to_string(),
            pass_rate: 0.75,
            cost_usd: 0.06,
            latency_ms: 120.0,
        }));
        assert_eq!(frontier.frontier().len(), 1);

        let top = prioritize_mutation_targets(
            &[
                SurpriseCluster {
                    cluster_id: "low".to_string(),
                    mean_surprise_z: 0.5,
                    sample_count: 10,
                },
                SurpriseCluster {
                    cluster_id: "high".to_string(),
                    mean_surprise_z: 3.2,
                    sample_count: 4,
                },
            ],
            1,
        );
        assert_eq!(top, vec!["high".to_string()]);

        let actors = TripartiteActors {
            generator_id: "gen".to_string(),
            critic_id: "crit".to_string(),
            governor_id: "gov".to_string(),
        };
        assert!(actors.verify_non_reflexive().is_ok());
    }

    #[test]
    fn bayesian_gate_lint_rollback_veto_and_dag_work() {
        assert!(passes_bayesian_canary_gate(95, 100, 0.80));
        assert!(!passes_bayesian_canary_gate(55, 100, 0.80));

        let linter = SkillAdmissionLint::default();
        assert!(
            linter
                .lint("# Skill\nSafe steps", &["workspace.read"])
                .is_ok()
        );
        assert!(linter.lint("# Bad", &["raw_socket"]).is_err());

        let mut lessons = ReflexionLessonStore::default();
        assert!(lessons.record_lesson("sig-1", "check Cargo.toml first"));
        assert!(!lessons.record_lesson("sig-1", "duplicate"));

        let mut ptr = VersionedCanaryPointer::new(1);
        ptr.stage(2);
        let receipt = ptr.rollback_o1("canary regression");
        assert_eq!(receipt.restored_version, 1);
        assert_eq!(ptr.active_version(), 1);

        assert!(!shadow_council_permits_promotion(&[true, false]));

        let mut dag = EvolutionLineageDag::default();
        dag.add_derivation("v1", "v2").unwrap();
        assert!(dag.add_derivation("v2", "v1").is_err());
    }
}
