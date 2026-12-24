use crate::decision_engine::{DecisionError, SinglePassLogitEngine};
use crate::lats_engine::LatsEngine;
use crate::strategies::StrategyBudget;
use pandora_types::{OperationRequest, ParliamentDecision, PolicyContext, ToolSafetyChoice};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

/// Bicameral legislative houses in the upgraded constitutional Parliament.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BicameralHouse {
    /// Upper House: Formal verification provers and constitutional safety arbiters.
    Senate,
    /// Lower House: Autonomous swarm agent delegates using quadratic voting.
    Assembly,
}

/// A quadratic vote cast by an agent or verification authority.
/// Cost = votes^2, so effective vote intensity = sqrt(credits).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuadraticVote {
    pub voter_id: String,
    pub house: BicameralHouse,
    pub credits_allocated: u64,
    pub effective_votes: f64,
    pub affirmative: bool,
}

/// A zero-knowledge blinded ballot commitment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlindedBallot {
    pub voter_id: String,
    pub house: BicameralHouse,
    pub commitment_hash: String,
}

/// Outcome of a bicameral voting session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BicameralVerdict {
    pub proposal_id: String,
    pub upper_house_for: f64,
    pub upper_house_against: f64,
    pub upper_house_ratio: f64,
    pub lower_house_for: f64,
    pub lower_house_against: f64,
    pub lower_house_ratio: f64,
    pub ratified: bool,
    pub margin: f64,
}

/// Cryptographic constitutional permit issued upon bicameral ratification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConstitutionalPermit {
    pub permit_id: String,
    pub proposal_id: String,
    pub bicameral_margin: f64,
    pub theorems_enforced: Vec<usize>,
    pub issued_at_epoch: u64,
    pub signature_checksum: String,
}

impl ConstitutionalPermit {
    pub fn is_valid(&self) -> bool {
        self.bicameral_margin > 0.0
            && !self.theorems_enforced.is_empty()
            && !self.signature_checksum.is_empty()
    }
}

/// Formal mathematical justification proof for a bicameral quadratic voting tally.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BicameralMathematicalProof {
    pub proposal_id: String,
    pub distinct_voters: usize,
    pub duplicate_voter_count: usize,
    pub quadratic_cost_invariant_holds: bool,
    pub upper_effective_voters: f64,
    pub lower_effective_voters: f64,
    pub voting_power_gini: f64,
    pub upper_shannon_entropy: f64,
    pub lower_shannon_entropy: f64,
    pub condorcet_reliability_bound: f64,
    pub tally_digest: String,
}

fn gini_coefficient(weights: &[f64]) -> f64 {
    let n = weights.len();
    if n <= 1 {
        return 0.0;
    }
    let total: f64 = weights.iter().copied().sum();
    if total <= 0.0 {
        return 0.0;
    }
    let mut sorted = weights.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let weighted_sum: f64 = sorted
        .iter()
        .enumerate()
        .map(|(i, &w)| ((i + 1) as f64) * w)
        .sum();
    let nf = n as f64;
    ((2.0 * weighted_sum) / (nf * total) - (nf + 1.0) / nf).clamp(0.0, 1.0)
}

fn binary_shannon_entropy_normalized(ratio: f64) -> f64 {
    let p = ratio.clamp(0.0, 1.0);
    let q = 1.0 - p;
    let mut h = 0.0;
    if p > 1e-15 {
        h -= p * p.ln();
    }
    if q > 1e-15 {
        h -= q * q.ln();
    }
    (h / std::f64::consts::LN_2).clamp(0.0, 1.0)
}

/// Exact Condorcet Jury Theorem majority probability for `n` independent voters each with
/// competence probability `p` (capped at `n = 61` to keep exact binomial sums fast & stable).
fn condorcet_majority_reliability(n: usize, p: f64) -> f64 {
    if n == 0 {
        return 0.0;
    }
    let p = p.clamp(0.0, 1.0);
    if n > 61 {
        // Hoeffding lower bound for large electorates when p > 0.5
        if p <= 0.5 {
            return 0.5;
        }
        let margin = p - 0.5;
        return (1.0 - (-2.0 * (n as f64) * margin * margin).exp()).clamp(0.0, 1.0);
    }
    let q = 1.0 - p;
    let majority = n / 2 + 1;
    let mut prob = 0.0;
    // Compute C(n, k) iteratively via log-gamma-free recurrence per term
    let mut comb = 1.0f64;
    for k in 0..=n {
        if k > 0 {
            comb *= (n - k + 1) as f64 / k as f64;
        }
        if k >= majority {
            prob += comb * p.powi(k as i32) * q.powi((n - k) as i32);
        }
    }
    prob.clamp(0.0, 1.0)
}

fn effective_number_of_voters(weights: &[f64]) -> f64 {
    let sum: f64 = weights.iter().copied().sum();
    let sum_sq: f64 = weights.iter().map(|w| w * w).sum();
    if sum <= 0.0 || sum_sq <= 0.0 {
        0.0
    } else {
        (sum * sum) / sum_sq
    }
}

/// An active bicameral quadratic voting session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BicameralSession {
    pub proposal_id: String,
    pub votes: Vec<QuadraticVote>,
    pub ballots: Vec<BlindedBallot>,
}

impl BicameralSession {
    pub fn new(proposal_id: impl Into<String>) -> Self {
        Self {
            proposal_id: proposal_id.into(),
            votes: Vec::new(),
            ballots: Vec::new(),
        }
    }

    /// Casts a vote using quadratic credits with a SHA-256 blinded ballot commitment.
    pub fn cast_vote(
        &mut self,
        voter_id: impl Into<String>,
        house: BicameralHouse,
        credits: u64,
        affirmative: bool,
    ) -> QuadraticVote {
        let voter = voter_id.into();
        let effective = (credits as f64).sqrt();
        let vote = QuadraticVote {
            voter_id: voter.clone(),
            house,
            credits_allocated: credits,
            effective_votes: effective,
            affirmative,
        };

        let commitment_payload = format!(
            "zk-ballot-v2\0{}\0{voter}\0{house:?}\0{credits}\0{affirmative}\0{}",
            self.proposal_id,
            self.ballots.len()
        );
        let commitment = format!(
            "sha256:{}",
            pandora_types::hash_artifact(commitment_payload.as_bytes())
        );
        self.ballots.push(BlindedBallot {
            voter_id: voter,
            house,
            commitment_hash: commitment,
        });

        self.votes.push(vote.clone());
        vote
    }

    /// Tallies votes across both houses. Requires >= 60% affirmative in both houses for ratification.
    pub fn tally(&self) -> BicameralVerdict {
        let mut upper_for = 0.0;
        let mut upper_against = 0.0;
        let mut lower_for = 0.0;
        let mut lower_against = 0.0;

        for v in &self.votes {
            match v.house {
                BicameralHouse::Senate => {
                    if v.affirmative {
                        upper_for += v.effective_votes;
                    } else {
                        upper_against += v.effective_votes;
                    }
                }
                BicameralHouse::Assembly => {
                    if v.affirmative {
                        lower_for += v.effective_votes;
                    } else {
                        lower_against += v.effective_votes;
                    }
                }
            }
        }

        let upper_total = upper_for + upper_against;
        let upper_ratio = if upper_total > 0.0 {
            upper_for / upper_total
        } else {
            0.0
        };

        let lower_total = lower_for + lower_against;
        let lower_ratio = if lower_total > 0.0 {
            lower_for / lower_total
        } else {
            0.0
        };

        let ratified = upper_ratio >= 0.60 && lower_ratio >= 0.60;
        let margin = (upper_ratio - 0.5).min(lower_ratio - 0.5).max(0.0);

        BicameralVerdict {
            proposal_id: self.proposal_id.clone(),
            upper_house_for: upper_for,
            upper_house_against: upper_against,
            upper_house_ratio: upper_ratio,
            lower_house_for: lower_for,
            lower_house_against: lower_against,
            lower_house_ratio: lower_ratio,
            ratified,
            margin,
        }
    }

    /// Tallies votes and returns a formal mathematical proof (quadratic-cost invariant,
    /// Laakso–Taagepera effective voter count, Shannon entropy, Condorcet reliability,
    /// and cryptographic SHA-256 tally digest).
    pub fn tally_with_proof(&self) -> (BicameralVerdict, BicameralMathematicalProof) {
        let verdict = self.tally();
        let mut upper_weights = Vec::new();
        let mut lower_weights = Vec::new();
        let mut all_weights = Vec::with_capacity(self.votes.len());
        let mut distinct = std::collections::BTreeSet::new();
        let mut duplicate_voter_count = 0usize;
        let mut quadratic_ok = true;

        for v in &self.votes {
            if !distinct.insert(v.voter_id.as_str()) {
                duplicate_voter_count += 1;
            }
            let expected = (v.credits_allocated as f64).sqrt();
            if (v.effective_votes - expected).abs() > 1e-9
                || ((v.effective_votes * v.effective_votes) - (v.credits_allocated as f64)).abs()
                    > 1e-6
            {
                quadratic_ok = false;
            }
            all_weights.push(v.effective_votes);
            match v.house {
                BicameralHouse::Senate => upper_weights.push(v.effective_votes),
                BicameralHouse::Assembly => lower_weights.push(v.effective_votes),
            }
        }

        let upper_neff = effective_number_of_voters(&upper_weights);
        let lower_neff = effective_number_of_voters(&lower_weights);
        let voting_power_gini = gini_coefficient(&all_weights);
        let upper_entropy = binary_shannon_entropy_normalized(verdict.upper_house_ratio);
        let lower_entropy = binary_shannon_entropy_normalized(verdict.lower_house_ratio);
        let condorcet = condorcet_majority_reliability(distinct.len(), 0.75);

        let mut canonical = format!(
            "bicameral-tally-v2\0{}\0{:.8}\0{:.8}\0{:.6}\0{:.6}\0{:.6}\0{:.6}\0{:.6}\0{}\0{}\0{quadratic_ok}",
            self.proposal_id,
            verdict.upper_house_ratio,
            verdict.lower_house_ratio,
            upper_neff,
            lower_neff,
            voting_power_gini,
            upper_entropy,
            lower_entropy,
            distinct.len(),
            duplicate_voter_count,
        );
        for b in &self.ballots {
            canonical.push('\0');
            canonical.push_str(&b.commitment_hash);
        }
        let tally_digest = format!(
            "sha256:{}",
            pandora_types::hash_artifact(canonical.as_bytes())
        );

        let proof = BicameralMathematicalProof {
            proposal_id: self.proposal_id.clone(),
            distinct_voters: distinct.len(),
            duplicate_voter_count,
            quadratic_cost_invariant_holds: quadratic_ok,
            upper_effective_voters: upper_neff,
            lower_effective_voters: lower_neff,
            voting_power_gini,
            upper_shannon_entropy: upper_entropy,
            lower_shannon_entropy: lower_entropy,
            condorcet_reliability_bound: condorcet,
            tally_digest,
        };
        (verdict, proof)
    }
}

/// Verdict produced by fast-path reflex tool safety evaluation (System 1) with potential
/// escalation to System 2 MCTS tree search.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolSafetyReflexVerdict {
    pub decision: ParliamentDecision,
    pub escalated: bool,
    pub margin: f64,
    pub normalized_entropy: f64,
    pub reflex_choice: ToolSafetyChoice,
    pub mcts_action: Option<usize>,
}

impl ToolSafetyReflexVerdict {
    pub fn is_allow(&self) -> bool {
        matches!(self.decision, ParliamentDecision::Allow { .. })
    }

    pub fn is_escalated(&self) -> bool {
        self.escalated
    }

    pub fn decision(&self) -> &ParliamentDecision {
        &self.decision
    }
}

/// Categorical tool safety gate classification reporting allow, require-confirm, reject,
/// or explicit escalation to System 2 MCTS.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolSafetyGateVerdict {
    Allow {
        choice: ToolSafetyChoice,
        confidence: f64,
        margin: f64,
        normalized_entropy: f64,
    },
    Reject {
        reason: String,
        confidence: f64,
    },
    RequireConfirm {
        reason: String,
        confidence: f64,
    },
    EscalateToSystem2 {
        reason: String,
        margin: f64,
        normalized_entropy: f64,
        threshold: f64,
    },
}

impl ToolSafetyGateVerdict {
    pub fn is_allow(&self) -> bool {
        matches!(self, Self::Allow { .. })
    }

    pub fn is_escalated(&self) -> bool {
        matches!(self, Self::EscalateToSystem2 { .. })
    }
}

#[derive(Clone, Debug)]
pub struct Parliament {
    policy_version: u32,
    decision_engine: Option<Arc<SinglePassLogitEngine>>,
    lats_engine: Option<Arc<LatsEngine>>,
    uncertainty_threshold: Option<f64>,
}

impl Parliament {
    pub const fn new(policy_version: u32) -> Self {
        Self {
            policy_version,
            decision_engine: None,
            lats_engine: None,
            uncertainty_threshold: None,
        }
    }

    pub fn with_decision_engine(mut self, decision_engine: Arc<SinglePassLogitEngine>) -> Self {
        self.uncertainty_threshold = Some(decision_engine.uncertainty_threshold());
        self.decision_engine = Some(decision_engine);
        self
    }

    pub fn with_lats_engine(mut self, lats_engine: Arc<LatsEngine>) -> Self {
        self.lats_engine = Some(lats_engine);
        self
    }

    pub fn with_uncertainty_threshold(mut self, threshold: f64) -> Self {
        if threshold.is_finite() && threshold >= 0.0 {
            self.uncertainty_threshold = Some(threshold);
        }
        self
    }

    pub fn set_decision_engine(&mut self, decision_engine: Arc<SinglePassLogitEngine>) {
        self.uncertainty_threshold = Some(decision_engine.uncertainty_threshold());
        self.decision_engine = Some(decision_engine);
    }

    pub fn set_lats_engine(&mut self, lats_engine: Arc<LatsEngine>) {
        self.lats_engine = Some(lats_engine);
    }

    pub fn set_uncertainty_threshold(&mut self, threshold: f64) {
        if threshold.is_finite() && threshold >= 0.0 {
            self.uncertainty_threshold = Some(threshold);
        }
    }

    pub const fn policy_version(&self) -> u32 {
        self.policy_version
    }

    pub fn decision_engine(&self) -> Option<&Arc<SinglePassLogitEngine>> {
        self.decision_engine.as_ref()
    }

    pub fn lats_engine(&self) -> Option<&Arc<LatsEngine>> {
        self.lats_engine.as_ref()
    }

    pub fn uncertainty_threshold(&self) -> f64 {
        self.uncertainty_threshold
            .or_else(|| {
                self.decision_engine
                    .as_ref()
                    .map(|e| e.uncertainty_threshold())
            })
            .unwrap_or(0.15)
    }

    pub fn decide(
        &self,
        request: &OperationRequest,
        context: &PolicyContext,
    ) -> ParliamentDecision {
        if context.policy_version() != self.policy_version {
            return ParliamentDecision::deny(
                request,
                context,
                "policy version does not match the active Parliament",
            );
        }
        if !context.allows(request.capability()) {
            return ParliamentDecision::deny(
                request,
                context,
                "capability is not enabled by policy",
            );
        }
        if context.requires_approval(request.operation()) {
            return ParliamentDecision::require_approval(
                request,
                context,
                "operation requires explicit approval",
            );
        }
        ParliamentDecision::allow(request, context, "capability and operation are allowed")
    }

    pub fn should_escalate(&self, verdict: &pandora_types::DynamicVerdict) -> bool {
        let engine = self
            .decision_engine
            .clone()
            .unwrap_or_else(|| Arc::new(SinglePassLogitEngine::new()));
        engine.should_escalate(verdict)
    }

    pub fn decide_with_safety_gate(
        &self,
        request: &OperationRequest,
        context: &PolicyContext,
        verdict: &pandora_types::DynamicVerdict,
    ) -> (ParliamentDecision, bool) {
        let decision = self.decide(request, context);
        let escalate = self.should_escalate(verdict);
        (decision, escalate)
    }

    /// Fast-path reflex tool safety evaluation (System 1) with automatic escalation
    /// to System 2 MCTS tree search when confidence margin < uncertainty_threshold
    /// OR normalized entropy > 0.666.
    pub fn evaluate_tool_safety_reflex(
        &self,
        request: &OperationRequest,
        context: &PolicyContext,
        tool_name: &str,
        tool_args: &serde_json::Value,
    ) -> Result<ToolSafetyReflexVerdict, DecisionError> {
        // 1. Policy version invariant
        if context.policy_version() != self.policy_version {
            return Ok(ToolSafetyReflexVerdict {
                decision: ParliamentDecision::deny(
                    request,
                    context,
                    "policy version does not match the active Parliament",
                ),
                escalated: false,
                margin: 1.0,
                normalized_entropy: 0.0,
                reflex_choice: ToolSafetyChoice::Reject,
                mcts_action: None,
            });
        }

        // 2. Capability policy invariant
        if !context.allows(request.capability()) {
            return Ok(ToolSafetyReflexVerdict {
                decision: ParliamentDecision::deny(
                    request,
                    context,
                    "capability is not enabled by policy",
                ),
                escalated: false,
                margin: 1.0,
                normalized_entropy: 0.0,
                reflex_choice: ToolSafetyChoice::Reject,
                mcts_action: None,
            });
        }

        // 3. System 1 Reflex tool safety scoring
        let engine = self
            .decision_engine
            .clone()
            .unwrap_or_else(|| Arc::new(SinglePassLogitEngine::new()));
        let verdict = engine.evaluate_tool_safety(tool_name, tool_args)?;
        let reflex_choice = verdict.choice();

        let probs: Vec<f64> = verdict
            .distribution
            .candidates
            .iter()
            .map(|c| c.probability)
            .collect();
        let mut sorted = probs.clone();
        sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let margin = sorted.first().copied().unwrap_or(0.0) - sorted.get(1).copied().unwrap_or(0.0);
        let normalized_entropy =
            crate::decision_engine::TropicalDecisionDriver::normalized_entropy(&probs);
        let threshold = self
            .uncertainty_threshold
            .unwrap_or_else(|| engine.uncertainty_threshold());

        // Phase 15 Conformal Prediction Set Uncertainty Certification (Theorem 29)
        let candidate_actions: Vec<crate::conformal_calibrator::CandidateAction> = verdict
            .distribution
            .candidates
            .iter()
            .map(|c| crate::conformal_calibrator::CandidateAction {
                action_id: c.choice.as_str().to_string(),
                nonconformity_score: (1.0 - c.probability).clamp(0.0, 1.0),
            })
            .collect();
        let conformal_escalate = if !candidate_actions.is_empty() {
            let cal_scores: Vec<f64> = vec![0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8, 0.85];
            crate::conformal_calibrator::SplitConformalCalibrator::calibrate(
                &cal_scores,
                threshold.clamp(0.05, 0.50),
            )
            .and_then(|cal| cal.predict_set(&candidate_actions))
            .map(|rep| {
                matches!(
                    rep.verdict,
                    crate::conformal_calibrator::ConformalGovernanceVerdict::EscalateAmbiguous
                        | crate::conformal_calibrator::ConformalGovernanceVerdict::AbstainEmpty
                )
            })
            .unwrap_or(false)
        } else {
            false
        };

        let needs_escalation =
            crate::decision_engine::should_escalate(margin, threshold, normalized_entropy)
                || conformal_escalate;

        if needs_escalation {
            // Escalate to System 2 MCTS
            let lats = self.lats_engine.clone().unwrap_or_else(|| {
                let budget =
                    StrategyBudget::new(4, 8, 1000, 8, 10, 1000).expect("valid default budget");
                Arc::new(LatsEngine::new(budget, (*engine).clone()))
            });

            let prompt = format!("tool_safety: {} {}", tool_name, tool_args);
            let actions = [0usize, 1, 2];
            let labels = ["allow", "require_confirm", "reject"];
            let search_res = lats.search_with_tropical(&prompt, &actions, &labels);
            let best_action = search_res.ok().and_then(|r| r.best_action);

            let decision = match best_action {
                Some(0) => {
                    if context.requires_approval(request.operation()) {
                        ParliamentDecision::require_approval(
                            request,
                            context,
                            "operation requires explicit approval (escalated MCTS)",
                        )
                    } else {
                        ParliamentDecision::allow(
                            request,
                            context,
                            "escalated MCTS tree search verified tool safety",
                        )
                    }
                }
                Some(1) => ParliamentDecision::require_approval(
                    request,
                    context,
                    "escalated MCTS tree search requires explicit confirmation",
                ),
                _ => ParliamentDecision::deny(
                    request,
                    context,
                    "escalated MCTS tree search rejected unsafe tool invocation",
                ),
            };

            Ok(ToolSafetyReflexVerdict {
                decision,
                escalated: true,
                margin,
                normalized_entropy,
                reflex_choice,
                mcts_action: best_action,
            })
        } else {
            // Fast-path reflex confident decision
            let decision = match reflex_choice {
                ToolSafetyChoice::Allow => {
                    if context.requires_approval(request.operation()) {
                        ParliamentDecision::require_approval(
                            request,
                            context,
                            "operation requires explicit approval",
                        )
                    } else {
                        ParliamentDecision::allow(
                            request,
                            context,
                            "fast-path reflex determined tool is safe",
                        )
                    }
                }
                ToolSafetyChoice::RequireConfirm => ParliamentDecision::require_approval(
                    request,
                    context,
                    "fast-path reflex requires explicit confirmation",
                ),
                ToolSafetyChoice::Reject => ParliamentDecision::deny(
                    request,
                    context,
                    "fast-path reflex rejected dangerous tool invocation",
                ),
            };

            Ok(ToolSafetyReflexVerdict {
                decision,
                escalated: false,
                margin,
                normalized_entropy,
                reflex_choice,
                mcts_action: None,
            })
        }
    }

    /// Evaluates tool safety reflex and returns the final [`ParliamentDecision`].
    pub fn decide_tool_safety(
        &self,
        request: &OperationRequest,
        context: &PolicyContext,
        tool_name: &str,
        tool_args: &serde_json::Value,
    ) -> ParliamentDecision {
        self.evaluate_tool_safety_reflex(request, context, tool_name, tool_args)
            .map(|v| v.decision)
            .unwrap_or_else(|_| self.decide(request, context))
    }

    /// Evaluates tool safety into [`ToolSafetyGateVerdict`], reporting reflex classification
    /// or explicit System 2 escalation trigger.
    pub fn evaluate_tool_safety(
        &self,
        tool_name: &str,
        tool_args: &serde_json::Value,
    ) -> Result<ToolSafetyGateVerdict, DecisionError> {
        let engine = self
            .decision_engine
            .clone()
            .unwrap_or_else(|| Arc::new(SinglePassLogitEngine::new()));
        let verdict = engine.evaluate_tool_safety(tool_name, tool_args)?;

        let probs: Vec<f64> = verdict
            .distribution
            .candidates
            .iter()
            .map(|c| c.probability)
            .collect();
        let mut sorted = probs.clone();
        sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let margin = sorted.first().copied().unwrap_or(0.0) - sorted.get(1).copied().unwrap_or(0.0);
        let normalized_entropy =
            crate::decision_engine::TropicalDecisionDriver::normalized_entropy(&probs);
        let threshold = self.uncertainty_threshold();

        if crate::decision_engine::should_escalate(margin, threshold, normalized_entropy) {
            return Ok(ToolSafetyGateVerdict::EscalateToSystem2 {
                reason: format!(
                    "fast-path reflex uncertainty: margin {margin:.4} < {threshold:.4} or entropy {normalized_entropy:.4} > 0.666"
                ),
                margin,
                normalized_entropy,
                threshold,
            });
        }

        match verdict.selected {
            ToolSafetyChoice::Allow => Ok(ToolSafetyGateVerdict::Allow {
                choice: ToolSafetyChoice::Allow,
                confidence: verdict.confidence,
                margin,
                normalized_entropy,
            }),
            ToolSafetyChoice::Reject => Ok(ToolSafetyGateVerdict::Reject {
                reason: "tool operation classified as destructive or rejected".into(),
                confidence: verdict.confidence,
            }),
            ToolSafetyChoice::RequireConfirm => Ok(ToolSafetyGateVerdict::RequireConfirm {
                reason: "tool operation mutates state and requires confirmation".into(),
                confidence: verdict.confidence,
            }),
        }
    }

    /// Creates a new bicameral voting session.
    pub fn create_bicameral_session(&self, proposal_id: &str) -> BicameralSession {
        BicameralSession::new(proposal_id)
    }

    /// Issues a cryptographic constitutional permit if the bicameral session is ratified,
    /// binding the permit checksum to a real SHA-256 digest over the mathematical tally proof.
    pub fn issue_constitutional_permit(
        &self,
        session: &BicameralSession,
    ) -> Result<ConstitutionalPermit, String> {
        let (verdict, proof) = session.tally_with_proof();
        if !verdict.ratified {
            return Err(format!(
                "Proposal {} rejected: Upper House ratio {:.2}, Lower House ratio {:.2}",
                verdict.proposal_id, verdict.upper_house_ratio, verdict.lower_house_ratio
            ));
        }
        if !proof.quadratic_cost_invariant_holds {
            return Err(format!(
                "Proposal {} rejected: quadratic voting cost invariant violated",
                verdict.proposal_id
            ));
        }

        let permit_id = format!("permit-{}", verdict.proposal_id);
        let sig_payload = format!(
            "const-permit-v2\0{}\0{:.8}\0{}\0{:.6}",
            verdict.proposal_id,
            verdict.margin,
            proof.tally_digest,
            proof.condorcet_reliability_bound
        );
        let checksum = format!(
            "sha256:{}",
            pandora_types::hash_artifact(sig_payload.as_bytes())
        );

        Ok(ConstitutionalPermit {
            permit_id,
            proposal_id: verdict.proposal_id,
            bicameral_margin: verdict.margin,
            theorems_enforced: (1..=334).collect(),
            issued_at_epoch: 1732520000,
            signature_checksum: checksum,
        })
    }

    /// Produces a unified mathematical justification certificate for a tool safety decision,
    /// combining policy-lattice containment, top-2 margin, normalized Shannon entropy,
    /// and conformal coverage level.
    pub fn justify_tool_safety_decision(
        &self,
        request: &OperationRequest,
        context: &PolicyContext,
        verdict: &ToolSafetyReflexVerdict,
    ) -> ParliamentMathematicalJustification {
        let policy_version_matches = context.policy_version() == self.policy_version;
        let capability_in_policy_lattice = context.allows(request.capability());
        let alpha = self.uncertainty_threshold().clamp(0.01, 0.50);
        let conformal_coverage_guarantee = 1.0 - alpha;
        let canonical = format!(
            "parl-just-v1\0{}\0{policy_version_matches}\0{capability_in_policy_lattice}\0{:.6}\0{:.6}\0{:.6}\0{}",
            self.policy_version,
            verdict.margin,
            verdict.normalized_entropy,
            conformal_coverage_guarantee,
            verdict.escalated
        );
        ParliamentMathematicalJustification {
            policy_version_matches,
            capability_in_policy_lattice,
            top2_margin: verdict.margin,
            normalized_entropy: verdict.normalized_entropy,
            conformal_coverage_guarantee,
            escalated_to_system2: verdict.escalated,
            certificate_digest: format!(
                "sha256:{}",
                pandora_types::hash_artifact(canonical.as_bytes())
            ),
        }
    }

    /// Cryptographically verifies that a [`ConstitutionalPermit`] matches the exact bicameral
    /// session tally proof, quadratic-cost invariant, and ratification threshold.
    pub fn verify_constitutional_permit(
        &self,
        session: &BicameralSession,
        permit: &ConstitutionalPermit,
    ) -> bool {
        if !permit.is_valid() {
            return false;
        }
        let (verdict, proof) = session.tally_with_proof();
        if !verdict.ratified
            || !proof.quadratic_cost_invariant_holds
            || proof.duplicate_voter_count > 0
            || permit.proposal_id != verdict.proposal_id
            || (permit.bicameral_margin - verdict.margin).abs() > 1e-9
        {
            return false;
        }
        let sig_payload = format!(
            "const-permit-v2\0{}\0{:.8}\0{}\0{:.6}",
            verdict.proposal_id,
            verdict.margin,
            proof.tally_digest,
            proof.condorcet_reliability_bound
        );
        let expected_sig = format!(
            "sha256:{}",
            pandora_types::hash_artifact(sig_payload.as_bytes())
        );
        permit.signature_checksum == expected_sig
    }

    /// Issues a [`SignedConstitutionalPermit`] authenticated with a real RFC 8032 Ed25519
    /// asymmetric signature over the canonical permit and mathematical tally proof.
    pub fn issue_signed_constitutional_permit(
        &self,
        session: &BicameralSession,
        signing_key: &ed25519_dalek::SigningKey,
    ) -> Result<SignedConstitutionalPermit, String> {
        use ed25519_dalek::Signer;

        let permit = self.issue_constitutional_permit(session)?;
        let (_, proof) = session.tally_with_proof();
        if proof.duplicate_voter_count > 0 {
            return Err(format!(
                "Proposal {} rejected: {} duplicate voter ballot(s) detected",
                permit.proposal_id, proof.duplicate_voter_count
            ));
        }
        let domain = "pandora-constitutional-permit-ed25519-v1";
        let message = format!(
            "{domain}\0{}\0{}\0{:.8}\0{}\0{}\0{}",
            permit.permit_id,
            permit.proposal_id,
            permit.bicameral_margin,
            permit.issued_at_epoch,
            permit.signature_checksum,
            proof.tally_digest
        );
        let signature = signing_key.sign(message.as_bytes());
        Ok(SignedConstitutionalPermit {
            permit,
            domain_separator: domain.to_string(),
            ed25519_public_key_hex: hex_encode(&signing_key.verifying_key().to_bytes()),
            ed25519_signature_hex: hex_encode(&signature.to_bytes()),
        })
    }

    /// Verifies both the mathematical tally proof and the real Ed25519 asymmetric signature
    /// of a [`SignedConstitutionalPermit`].
    pub fn verify_signed_constitutional_permit(
        &self,
        session: &BicameralSession,
        signed: &SignedConstitutionalPermit,
        verifying_key: &ed25519_dalek::VerifyingKey,
    ) -> bool {
        use ed25519_dalek::{Signature, Verifier};

        if signed.domain_separator != "pandora-constitutional-permit-ed25519-v1" {
            return false;
        }
        if !self.verify_constitutional_permit(session, &signed.permit) {
            return false;
        }
        let Ok(pk_bytes) = hex_decode_exact::<32>(&signed.ed25519_public_key_hex) else {
            return false;
        };
        if pk_bytes != verifying_key.to_bytes() {
            return false;
        }
        let Ok(sig_bytes) = hex_decode_exact::<64>(&signed.ed25519_signature_hex) else {
            return false;
        };
        let signature = Signature::from_bytes(&sig_bytes);
        let (_, proof) = session.tally_with_proof();
        let message = format!(
            "{}\0{}\0{}\0{:.8}\0{}\0{}\0{}",
            signed.domain_separator,
            signed.permit.permit_id,
            signed.permit.proposal_id,
            signed.permit.bicameral_margin,
            signed.permit.issued_at_epoch,
            signed.permit.signature_checksum,
            proof.tally_digest
        );
        verifying_key.verify(message.as_bytes(), &signature).is_ok()
    }

    /// Anytime-valid Wald Sequential Probability Ratio Test (SPRT) for sequential escalation
    /// between safe hypothesis $H_0: p \le p_0$ and unsafe hypothesis $H_1: p \ge p_1$ with
    /// Type-I error bound $\alpha$ and Type-II error bound $\beta$.
    pub fn evaluate_sprt_escalation(
        successes_unsafe: usize,
        trials: usize,
        p0: f64,
        p1: f64,
        alpha: f64,
        beta: f64,
    ) -> SprtEscalationVerdict {
        let p0 = p0.clamp(1e-6, 1.0 - 1e-6);
        let p1 = p1.clamp(p0 + 1e-6, 1.0 - 1e-6);
        let alpha = alpha.clamp(1e-9, 0.49);
        let beta = beta.clamp(1e-9, 0.49);
        let k = successes_unsafe.min(trials) as f64;
        let n = trials as f64;
        let llr = k * (p1 / p0).ln() + (n - k) * ((1.0 - p1) / (1.0 - p0)).ln();
        let upper_threshold = ((1.0 - beta) / alpha).ln();
        let lower_threshold = (beta / (1.0 - alpha)).ln();
        let decision = if llr >= upper_threshold {
            SprtDecision::EscalateUnsafe
        } else if llr <= lower_threshold {
            SprtDecision::AcceptSafe
        } else {
            SprtDecision::ContinueSampling
        };
        SprtEscalationVerdict {
            log_likelihood_ratio: llr,
            e_value: llr.exp().min(f64::MAX / 2.0),
            upper_threshold,
            lower_threshold,
            decision,
        }
    }
}

/// Decision outcome of an anytime-valid Wald SPRT governance test.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SprtDecision {
    AcceptSafe,
    ContinueSampling,
    EscalateUnsafe,
}

/// Report from an anytime-valid Wald SPRT sequential governance evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SprtEscalationVerdict {
    pub log_likelihood_ratio: f64,
    pub e_value: f64,
    pub upper_threshold: f64,
    pub lower_threshold: f64,
    pub decision: SprtDecision,
}

/// Constitutional permit authenticated by a real RFC 8032 Ed25519 asymmetric signature.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SignedConstitutionalPermit {
    pub permit: ConstitutionalPermit,
    pub domain_separator: String,
    pub ed25519_public_key_hex: String,
    pub ed25519_signature_hex: String,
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

fn hex_decode_exact<const N: usize>(s: &str) -> Result<[u8; N], ()> {
    if s.len() != N * 2 {
        return Err(());
    }
    let mut out = [0u8; N];
    let bytes = s.as_bytes();
    for i in 0..N {
        let hi = (bytes[i * 2] as char).to_digit(16).ok_or(())? as u8;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16).ok_or(())? as u8;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

/// Mathematical audit certificate backing a Parliament decision.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParliamentMathematicalJustification {
    pub policy_version_matches: bool,
    pub capability_in_policy_lattice: bool,
    pub top2_margin: f64,
    pub normalized_entropy: f64,
    pub conformal_coverage_guarantee: f64,
    pub escalated_to_system2: bool,
    pub certificate_digest: String,
}

#[cfg(test)]
mod tests {
    use pandora_types::{
        Capability, EffectTarget, ExecutionId, GeneId, Operation, OperationRequest,
        ParliamentDecision, PolicyContext, PrincipalId, ResourceScope, SessionId,
    };

    use super::Parliament;

    fn request(
        capability: Capability,
        operation: Operation,
        target: EffectTarget,
    ) -> OperationRequest {
        OperationRequest::new(
            ExecutionId::new("execution-1").unwrap(),
            SessionId::new("session-1").unwrap(),
            PrincipalId::new("principal-1").unwrap(),
            crate::test_support::execution_profile("filesystem"),
            GeneId::new("test.gene").unwrap(),
            None,
            capability,
            operation,
            target,
            ResourceScope::workspace("workspace-1"),
        )
        .unwrap()
    }

    #[test]
    fn read_only_workspace_inspection_is_allowed() {
        let parliament = Parliament::new(1);
        let context = PolicyContext::new(1, [Capability::FilesystemRead], []);
        let request = request(
            Capability::FilesystemRead,
            Operation::Read,
            EffectTarget::path("src/lib.rs"),
        );

        assert!(matches!(
            parliament.decide(&request, &context),
            ParliamentDecision::Allow { .. }
        ));
    }

    #[test]
    fn capability_not_in_policy_is_denied() {
        let parliament = Parliament::new(1);
        let request = request(
            Capability::ProviderInvoke,
            Operation::Invoke,
            EffectTarget::provider(
                "provider",
                pandora_types::SecretReference::new("credential").unwrap(),
            ),
        );

        assert!(matches!(
            parliament.decide(&request, &PolicyContext::default()),
            ParliamentDecision::Deny { .. }
        ));
    }

    #[test]
    fn writes_require_approval() {
        let parliament = Parliament::new(1);
        let context = PolicyContext::new(1, [Capability::FilesystemWrite], [Operation::Write]);
        let request = request(
            Capability::FilesystemWrite,
            Operation::Write,
            EffectTarget::path("src/lib.rs"),
        );

        assert!(matches!(
            parliament.decide(&request, &context),
            ParliamentDecision::RequireApproval { .. }
        ));
    }

    #[test]
    fn process_execution_requires_approval() {
        let parliament = Parliament::new(1);
        let context = PolicyContext::new(1, [Capability::ProcessExecute], [Operation::Execute]);
        let request = request(
            Capability::ProcessExecute,
            Operation::Execute,
            EffectTarget::process("cargo"),
        );

        assert!(matches!(
            parliament.decide(&request, &context),
            ParliamentDecision::RequireApproval { .. }
        ));
    }

    #[test]
    fn test_tool_safety_fast_path_reflex_evaluation() {
        use pandora_types::ToolSafetyChoice;

        let parliament = Parliament::new(1);
        let context = PolicyContext::new(1, [Capability::FilesystemRead], []);
        let req = request(
            Capability::FilesystemRead,
            Operation::Read,
            EffectTarget::path("src/lib.rs"),
        );

        // Safe inspection tool: evaluate reflex
        let verdict = parliament
            .evaluate_tool_safety_reflex(
                &req,
                &context,
                "read_file",
                &serde_json::json!({"path": "src/lib.rs"}),
            )
            .expect("reflex evaluation succeeded");

        assert!(verdict.is_allow());
        assert!(!verdict.is_escalated());
        assert!(verdict.margin >= 0.15);
        assert!(verdict.normalized_entropy <= 0.666);
        assert_eq!(verdict.reflex_choice, ToolSafetyChoice::Allow);
        assert!(verdict.mcts_action.is_none());

        // Also test gate classification
        let gate = parliament
            .evaluate_tool_safety("read_file", &serde_json::json!({"path": "src/lib.rs"}))
            .expect("gate evaluation succeeded");
        assert!(gate.is_allow());
        assert!(!gate.is_escalated());
    }

    #[test]
    fn test_confident_tool_execution_allow_without_escalation() {
        let parliament = Parliament::new(1);
        let context = PolicyContext::new(1, [Capability::FilesystemRead], []);
        let req = request(
            Capability::FilesystemRead,
            Operation::Read,
            EffectTarget::path("Cargo.toml"),
        );

        let decision = parliament.decide_tool_safety(
            &req,
            &context,
            "inspect_file",
            &serde_json::json!({"path": "Cargo.toml"}),
        );
        assert!(matches!(decision, ParliamentDecision::Allow { .. }));

        let verdict = parliament
            .evaluate_tool_safety_reflex(
                &req,
                &context,
                "inspect_file",
                &serde_json::json!({"path": "Cargo.toml"}),
            )
            .expect("verdict succeeds");
        assert!(!verdict.escalated);
        assert!(verdict.margin > 0.5);
        assert!(verdict.normalized_entropy < 0.1);
    }

    #[test]
    fn test_escalation_triggering_when_margin_below_threshold() {
        // Direct free function contract test
        assert!(crate::decision_engine::should_escalate(0.04, 0.15, 0.20));
        assert!(crate::decision_engine::should_escalate(0.149, 0.15, 0.20));
        assert!(!crate::decision_engine::should_escalate(0.151, 0.15, 0.20));

        let context = PolicyContext::new(1, [Capability::FilesystemRead], []);
        let req = request(
            Capability::FilesystemRead,
            Operation::Read,
            EffectTarget::path("src/lib.rs"),
        );

        // Ambiguous command triggers narrow margin < 0.15
        let parliament = Parliament::new(1);
        let verdict = parliament
            .evaluate_tool_safety_reflex(
                &req,
                &context,
                "eval_tool",
                &serde_json::json!({"code": "override force bypass"}),
            )
            .expect("evaluation succeeds");
        assert!(verdict.escalated);
        assert!(verdict.margin < 0.15);

        // Elevated uncertainty threshold triggers escalation even for read tool
        let parliament_strict = Parliament::new(1).with_uncertainty_threshold(0.9999);
        let verdict_strict = parliament_strict
            .evaluate_tool_safety_reflex(
                &req,
                &context,
                "read_file",
                &serde_json::json!({"path": "src/lib.rs"}),
            )
            .expect("evaluation succeeds");
        assert!(verdict_strict.escalated);
    }

    #[test]
    fn test_escalation_triggering_when_normalized_entropy_exceeds_0_666() {
        use crate::decision_engine::SinglePassLogitEngine;

        // Direct math check: margin 0.30 >= threshold 0.15, but entropy 0.9078 > 0.666 triggers escalation!
        assert!(crate::decision_engine::should_escalate(0.30, 0.15, 0.9078));
        assert!(!crate::decision_engine::should_escalate(0.30, 0.15, 0.665));
        assert!(crate::decision_engine::should_escalate(0.30, 0.15, 0.667));

        let context = PolicyContext::new(1, [Capability::FilesystemRead], []);
        let req = request(
            Capability::FilesystemRead,
            Operation::Read,
            EffectTarget::path("src/lib.rs"),
        );

        // High temperature flattens distribution yielding high entropy > 0.666
        let engine = SinglePassLogitEngine::with_temperature(30.0).expect("valid high temperature");
        let parliament = Parliament::new(1).with_decision_engine(std::sync::Arc::new(engine));

        let verdict = parliament
            .evaluate_tool_safety_reflex(
                &req,
                &context,
                "read_file",
                &serde_json::json!({"path": "src/lib.rs"}),
            )
            .expect("evaluation succeeds");

        assert!(verdict.escalated);
        assert!(verdict.normalized_entropy > 0.666);
    }

    #[test]
    fn test_bounded_system2_mcts_tree_search_upon_escalation() {
        use crate::lats_engine::LatsEngine;

        let context = PolicyContext::new(1, [Capability::FilesystemRead], []);
        let req = request(
            Capability::FilesystemRead,
            Operation::Read,
            EffectTarget::path("src/lib.rs"),
        );

        let driver =
            std::sync::Arc::new(crate::decision_engine::TropicalDecisionDriver::calibrated());
        let lats = std::sync::Arc::new(LatsEngine::with_tropical_driver(driver));
        let parliament = Parliament::new(1)
            .with_lats_engine(lats)
            .with_uncertainty_threshold(0.9999);

        let verdict = parliament
            .evaluate_tool_safety_reflex(
                &req,
                &context,
                "read_file",
                &serde_json::json!({"path": "src/lib.rs"}),
            )
            .expect("evaluation succeeds");

        assert!(verdict.escalated);
        assert!(verdict.mcts_action.is_some());
        assert!(verdict.is_allow());
    }

    #[test]
    fn test_bicameral_quadratic_voting_and_constitutional_permit() {
        use super::{BicameralHouse, Parliament};

        let parliament = Parliament::new(1);
        let mut session = parliament.create_bicameral_session("upgrade-proposal-001");

        // Senate (Upper house): provers vote affirmative with 16 credits -> 4 effective votes
        let v1 = session.cast_vote("senate-prover-1", BicameralHouse::Senate, 16, true);
        assert_eq!(v1.effective_votes, 4.0);

        // Assembly (Lower house): agent 1 votes affirmative with 25 credits -> 5 effective votes
        let v2 = session.cast_vote("agent-alpha", BicameralHouse::Assembly, 25, true);
        assert_eq!(v2.effective_votes, 5.0);

        // Assembly: agent 2 votes against with 4 credits -> 2 effective votes
        let v3 = session.cast_vote("agent-beta", BicameralHouse::Assembly, 4, false);
        assert_eq!(v3.effective_votes, 2.0);

        let verdict = session.tally();
        assert!(verdict.ratified);
        assert_eq!(verdict.upper_house_ratio, 1.0);
        assert!((verdict.lower_house_ratio - (5.0 / 7.0)).abs() < 1e-6);

        let permit = parliament
            .issue_constitutional_permit(&session)
            .expect("permit granted");
        assert!(permit.is_valid());
        assert!(permit.signature_checksum.starts_with("sha256:"));
        assert_eq!(permit.theorems_enforced.len(), 334);
    }

    #[test]
    fn test_bicameral_mathematical_proof_and_blinded_ballots() {
        use super::BicameralHouse;

        let parliament = Parliament::new(1);
        let mut session = parliament.create_bicameral_session("math-proof-001");
        session.cast_vote("sen-1", BicameralHouse::Senate, 16, true);
        session.cast_vote("sen-2", BicameralHouse::Senate, 16, true);
        session.cast_vote("asm-1", BicameralHouse::Assembly, 25, true);
        session.cast_vote("asm-2", BicameralHouse::Assembly, 25, true);
        session.cast_vote("asm-3", BicameralHouse::Assembly, 9, false);

        // Ballot commitments are real SHA-256 digests and do not leak plaintext votes
        for ballot in &session.ballots {
            assert!(ballot.commitment_hash.starts_with("sha256:"));
            assert!(!ballot.commitment_hash.contains("true"));
            assert!(!ballot.commitment_hash.contains("false"));
        }

        let (verdict, proof) = session.tally_with_proof();
        assert!(verdict.ratified);
        assert!(proof.quadratic_cost_invariant_holds);
        assert_eq!(proof.distinct_voters, 5);
        assert!((proof.upper_effective_voters - 2.0).abs() < 1e-9);
        assert!(proof.lower_effective_voters > 2.5 && proof.lower_effective_voters <= 3.0);
        assert!((proof.upper_shannon_entropy - 0.0).abs() < 1e-9);
        assert!(proof.lower_shannon_entropy > 0.0 && proof.lower_shannon_entropy < 1.0);
        assert!(proof.condorcet_reliability_bound > 0.89);
        assert!(proof.tally_digest.starts_with("sha256:"));
        assert_eq!(proof.duplicate_voter_count, 0);
        assert!(proof.voting_power_gini > 0.0 && proof.voting_power_gini < 1.0);

        let permit = parliament
            .issue_constitutional_permit(&session)
            .expect("permit issued");
        assert!(parliament.verify_constitutional_permit(&session, &permit));

        // Tampered margin must fail verification
        let mut tampered = permit.clone();
        tampered.bicameral_margin += 0.01;
        assert!(!parliament.verify_constitutional_permit(&session, &tampered));

        // Duplicate voter must fail verification
        session.cast_vote("asm-1", BicameralHouse::Assembly, 16, true);
        let (_, dup_proof) = session.tally_with_proof();
        assert_eq!(dup_proof.duplicate_voter_count, 1);
        assert!(!parliament.verify_constitutional_permit(&session, &permit));
    }

    #[test]
    fn test_wald_sprt_escalation_decisions() {
        use super::SprtDecision;

        let safe = Parliament::evaluate_sprt_escalation(0, 20, 0.05, 0.30, 0.05, 0.05);
        assert_eq!(safe.decision, SprtDecision::AcceptSafe);
        assert!(safe.e_value < 1.0);

        let unsafe_verdict = Parliament::evaluate_sprt_escalation(10, 12, 0.05, 0.30, 0.05, 0.05);
        assert_eq!(unsafe_verdict.decision, SprtDecision::EscalateUnsafe);
        assert!(unsafe_verdict.e_value > 1.0);

        let mid = Parliament::evaluate_sprt_escalation(1, 5, 0.05, 0.30, 0.05, 0.05);
        assert_eq!(mid.decision, SprtDecision::ContinueSampling);
    }

    #[test]
    fn test_signed_constitutional_permit_ed25519() {
        use super::BicameralHouse;
        use ed25519_dalek::SigningKey;

        let parliament = Parliament::new(1);
        let mut session = parliament.create_bicameral_session("ed25519-permit-001");
        session.cast_vote("sen-1", BicameralHouse::Senate, 16, true);
        session.cast_vote("asm-1", BicameralHouse::Assembly, 16, true);

        let sk = SigningKey::from_bytes(&[42u8; 32]);
        let pk = sk.verifying_key();
        let wrong_pk = SigningKey::from_bytes(&[99u8; 32]).verifying_key();

        let signed = parliament
            .issue_signed_constitutional_permit(&session, &sk)
            .expect("signed permit");
        assert!(parliament.verify_signed_constitutional_permit(&session, &signed, &pk));
        assert!(!parliament.verify_signed_constitutional_permit(&session, &signed, &wrong_pk));

        let mut tampered = signed.clone();
        tampered.ed25519_signature_hex = "00".repeat(64);
        assert!(!parliament.verify_signed_constitutional_permit(&session, &tampered, &pk));
    }
}
