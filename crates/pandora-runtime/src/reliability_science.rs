//! Long-Horizon Agent Reliability Science Framework (`arXiv:2603.29231v1`).
//!
//! Implements the four formal reliability metrics and production runtime interventions
//! from *"Beyond pass@1: A Reliability Science Framework for Long-Horizon LLM Agents"*
//! (Khanal, Tao, Zhou, 2026) in pure, `#![forbid(unsafe_code)]`, zero-dependency Rust:
//!
//! 1. **RDC & RDS** — Reliability Decay Curve (`pass^k` / `GDS` across `Short`, `Medium`, `Long`,
//!    `VeryLong` duration buckets and `SE`, `WR`, `DP` domains) + linear regression slope `RDS(M)`.
//! 2. **VAF** — Variance Amplification Factor `Var(pass@1 | Long+VL) / Var(pass@1 | Short+Med)`
//!    with frontier vs. mid-tier/uniform-failure bifurcation classification (`VAF >= 2.37`).
//! 3. **GDS** — Graceful Degradation Score (`sum_i w_i * 1[subtask_i completed]`) capturing
//!    partial progress on long-horizon tasks where binary `pass@1` collapses to zero.
//! 4. **MOP** — Meltdown Onset Point via sliding-window Shannon entropy `H(t)` (`w = 5`,
//!    calibrated `H* = 1.711` bits, `delta = 0.0`) + **MOP Paradox Context-Reset** directive
//!    (save verified checkpoint -> fresh context window -> resume, instead of abandoning work).
//! 5. **Production Circuit Breakers** — 120,000-token per-episode input budget, 3-in-6 identical
//!    `(tool, args)` loop detector, and long-horizon memory-scaffold overhead advisor.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// Default sliding-window size `w = 5` steps for MOP entropy (Section 3.5).
pub const DEFAULT_MOP_WINDOW: usize = 5;

/// Calibrated MOP entropy threshold `H* = 1.711` bits from 1,590 baseline episodes (Section 6.4).
pub const CALIBRATED_MOP_THETA_H: f64 = 1.711;

/// Calibrated MOP entropy spike delta `delta* = 0.000` (Section 6.4).
pub const CALIBRATED_MOP_DELTA: f64 = 0.0;

/// Per-episode input token budget circuit breaker (Section 5.1).
pub const DEFAULT_EPISODE_INPUT_TOKEN_BUDGET: u64 = 120_000;

/// Loop detector window (6 steps) and repeat threshold (3 identical `(tool, args)` calls, Section 5.1).
pub const DEFAULT_LOOP_WINDOW: usize = 6;
pub const DEFAULT_LOOP_REPEAT_THRESHOLD: usize = 3;

/// VAF frontier bifurcation threshold (`VAF >= 2.37`, Section 6.2).
pub const VAF_FRONTIER_THRESHOLD: f64 = 2.37;

/// Task duration bucket `d` based on estimated human completion time (Section 3.1).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DurationBucket {
    /// <= 5 minutes
    Short,
    /// 5-30 minutes
    Medium,
    /// 30-120 minutes
    Long,
    /// >= 120 minutes
    VeryLong,
}

impl DurationBucket {
    pub const ALL: [Self; 4] = [Self::Short, Self::Medium, Self::Long, Self::VeryLong];

    /// Integer bucket index `b in {0, 1, 2, 3}` used for linear regression RDS (Definition 3).
    pub const fn index(self) -> f64 {
        match self {
            Self::Short => 0.0,
            Self::Medium => 1.0,
            Self::Long => 2.0,
            Self::VeryLong => 3.0,
        }
    }

    pub const fn is_long_horizon(self) -> bool {
        matches!(self, Self::Long | Self::VeryLong)
    }
}

/// Task domain `nu` (Section 3.1 & 4.2).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskDomain {
    SoftwareEngineering,
    WebResearch,
    DocProcessing,
}

/// Weighted subtask completion outcome for Graceful Degradation Score (GDS, Definition 5).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SubtaskOutcome {
    pub name: String,
    pub weight: f64,
    pub completed: bool,
}

impl SubtaskOutcome {
    pub const fn is_completed(&self) -> bool {
        self.completed
    }
}

/// Computes Graceful Degradation Score `GDS(tau, T) = sum_i w_i * 1[completed_i]` normalized
/// to `[0.0, 1.0]` when weights are positive.
pub fn compute_gds(subtasks: &[SubtaskOutcome]) -> f64 {
    if subtasks.is_empty() {
        return 0.0;
    }
    let total_weight: f64 = subtasks.iter().map(|s| s.weight.max(0.0)).sum();
    if total_weight <= 0.0 {
        return 0.0;
    }
    let earned: f64 = subtasks
        .iter()
        .filter(|s| s.completed)
        .map(|s| s.weight.max(0.0))
        .sum();
    (earned / total_weight).clamp(0.0, 1.0)
}

/// Single recorded agent episode for population-level reliability analysis.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct EpisodeRecord {
    pub task_id: String,
    pub model_id: String,
    pub bucket: DurationBucket,
    pub domain: TaskDomain,
    pub repeat_index: usize,
    pub subtasks: Vec<SubtaskOutcome>,
    pub tool_sequence: Vec<String>,
    pub input_tokens: u64,
    pub infrastructure_error: bool,
    /// Set true if PANOPTIKON / static security scanner flagged high-severity issues (`arXiv:2608.14711`).
    #[serde(default)]
    pub security_blocked: bool,
}

impl EpisodeRecord {
    pub fn gds(&self) -> f64 {
        compute_gds(&self.subtasks)
    }

    pub fn passed(&self) -> bool {
        !self.infrastructure_error && !self.subtasks.is_empty() && (self.gds() - 1.0).abs() < 1e-9
    }

    /// True iff the episode is both functionally passing AND free of high-severity security blocks
    /// (`arXiv:2608.14711` security-adjusted reliability@k).
    pub fn passed_securely(&self) -> bool {
        self.passed() && !self.security_blocked
    }

    /// Number of tool steps recorded in this episode.
    pub fn step_count(&self) -> usize {
        self.tool_sequence.len()
    }

    /// Returns `true` for `Long` and `VeryLong` duration buckets.
    pub const fn is_long_horizon(&self) -> bool {
        self.bucket.is_long_horizon()
    }

    /// Returns `true` if this episode terminated with an infrastructure error.
    pub const fn has_infra_error(&self) -> bool {
        self.infrastructure_error
    }

    /// Returns `true` if this episode was blocked by security scanning.
    pub const fn is_security_blocked(&self) -> bool {
        self.security_blocked
    }
}

/// Capability-tier bifurcation derived from VAF + long-horizon pass@1 (Section 6.2).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VafCapabilityTier {
    /// `VAF >= 2.37` and strong long-horizon pass@1: genuine frontier capability signature.
    FrontierCluster,
    /// `1.3 <= VAF < 2.37`: transitional / leaky frontier.
    Transitional,
    /// `VAF < 1.3`: uniform failure or low-variance mid/small tier.
    MidOrUniformFailure,
}

/// Per-bucket aggregate metrics on the Reliability Decay Curve.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BucketReliability {
    pub bucket: DurationBucket,
    pub episodes: usize,
    pub pass_at_1: f64,
    pub pass_k: f64,
    pub mean_gds: f64,
    pub gds_pass_gap: f64,
    pub meltdown_rate: f64,
    pub median_mop_step: Option<usize>,
}

impl BucketReliability {
    /// Returns `true` if any episode in this bucket experienced a MOP meltdown.
    pub fn has_meltdowns(&self) -> bool {
        self.meltdown_rate > 0.0
    }

    /// Difference between partial-progress GDS and strict binary pass@1.
    pub fn pass_rate_gap(&self) -> f64 {
        self.mean_gds - self.pass_at_1
    }
}

/// Full Reliability Science Report for a model across duration buckets and domains.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReliabilityReport {
    pub model_id: String,
    pub total_episodes: usize,
    pub completion_rate: f64,
    pub buckets: Vec<BucketReliability>,
    /// Linear regression slope of mean GDS across bucket indices `0..=3` (`RDS < 0` = decay).
    pub reliability_decay_slope: f64,
    /// Variance Amplification Factor `Var(pass@1 | Long+VL) / Var(pass@1 | Short+Med)`.
    pub variance_amplification_factor: f64,
    pub vaf_tier: VafCapabilityTier,
    /// Per-domain mean GDS on Long + VeryLong buckets.
    pub domain_long_gds: BTreeMap<TaskDomain, f64>,
    /// Recommended scaffolding strategy based on Section 6.5 & 7.1.
    pub scaffold_recommendation: String,
}

impl ReliabilityReport {
    /// Returns `true` if the model exhibits the frontier VAF capability tier (`VAF >= 2.37`).
    pub const fn is_frontier_tier(&self) -> bool {
        matches!(self.vaf_tier, VafCapabilityTier::FrontierCluster)
    }

    /// Returns `true` when the linear regression slope across duration buckets is negative.
    pub fn has_decay(&self) -> bool {
        self.reliability_decay_slope < 0.0
    }
}

/// Computes Shannon entropy in bits (`log2`) over a window of tool names (Definition 6).
pub fn window_entropy_bits(tools: &[&str]) -> f64 {
    let w = tools.len();
    if w == 0 {
        return 0.0;
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for &tool in tools {
        *counts.entry(tool).or_insert(0) += 1;
    }
    let wf = w as f64;
    let mut h = 0.0;
    for count in counts.into_values() {
        let p = count as f64 / wf;
        if p > 0.0 {
            h -= p * p.log2();
        }
    }
    h
}

/// Offline Meltdown Onset Point (MOP) detector over a full tool-call trajectory (Definition 6).
/// Returns `Some(step_index)` (1-indexed step `t*`) for the first step where
/// `H(t*) > theta_h` AND `H(t*) - H(t* - w) > delta`, or `None` if no meltdown occurred.
pub fn detect_meltdown_onset(
    tool_sequence: &[String],
    window: usize,
    theta_h: f64,
    delta: f64,
) -> Option<usize> {
    if window == 0 || tool_sequence.len() < window * 2 {
        return None;
    }
    let mut entropies = Vec::with_capacity(tool_sequence.len());
    for end in 0..tool_sequence.len() {
        if end + 1 < window {
            entropies.push(0.0);
            continue;
        }
        let slice: Vec<&str> = tool_sequence[(end + 1 - window)..=end]
            .iter()
            .map(String::as_str)
            .collect();
        let h = window_entropy_bits(&slice);
        entropies.push(h);
        if end >= window * 2 - 1 {
            let prev_h = entropies[end - window];
            if h > theta_h && (h - prev_h) > delta {
                return Some(end + 1);
            }
        }
    }
    None
}

/// Evaluates a population of episodes for a model and produces a full `ReliabilityReport`.
pub fn evaluate_reliability_report(
    model_id: &str,
    episodes: &[EpisodeRecord],
) -> ReliabilityReport {
    let model_eps: Vec<&EpisodeRecord> =
        episodes.iter().filter(|e| e.model_id == model_id).collect();
    let total_episodes = model_eps.len();
    let completed_eps: Vec<&EpisodeRecord> = model_eps
        .iter()
        .copied()
        .filter(|e| !e.infrastructure_error)
        .collect();
    let completion_rate = if total_episodes == 0 {
        0.0
    } else {
        completed_eps.len() as f64 / total_episodes as f64
    };

    let mut buckets = Vec::new();
    let mut short_med_task_rates: Vec<f64> = Vec::new();
    let mut long_vl_task_rates: Vec<f64> = Vec::new();

    for bucket in DurationBucket::ALL {
        let b_eps: Vec<&EpisodeRecord> = completed_eps
            .iter()
            .copied()
            .filter(|e| e.bucket == bucket)
            .collect();
        if b_eps.is_empty() {
            continue;
        }
        let n = b_eps.len() as f64;
        let pass_at_1 = b_eps.iter().filter(|e| e.passed()).count() as f64 / n;
        let mean_gds = b_eps.iter().map(|e| e.gds()).sum::<f64>() / n;

        // Group by task_id for pass^k and per-task pass@1 variance (VAF).
        let mut by_task: BTreeMap<&str, Vec<&EpisodeRecord>> = BTreeMap::new();
        for e in &b_eps {
            by_task.entry(e.task_id.as_str()).or_default().push(*e);
        }
        let task_count = by_task.len().max(1) as f64;
        let all_k_passed = by_task
            .values()
            .filter(|runs| runs.iter().all(|r| r.passed()))
            .count() as f64;
        let pass_k = all_k_passed / task_count;

        for runs in by_task.values() {
            let rate = runs.iter().filter(|r| r.passed()).count() as f64 / runs.len() as f64;
            if bucket.is_long_horizon() {
                long_vl_task_rates.push(rate);
            } else {
                short_med_task_rates.push(rate);
            }
        }

        let mut mop_steps: Vec<usize> = b_eps
            .iter()
            .filter_map(|e| {
                detect_meltdown_onset(
                    &e.tool_sequence,
                    DEFAULT_MOP_WINDOW,
                    CALIBRATED_MOP_THETA_H,
                    CALIBRATED_MOP_DELTA,
                )
            })
            .collect();
        let meltdown_rate = mop_steps.len() as f64 / n;
        mop_steps.sort_unstable();
        let median_mop_step = if mop_steps.is_empty() {
            None
        } else {
            Some(mop_steps[mop_steps.len() / 2])
        };

        buckets.push(BucketReliability {
            bucket,
            episodes: b_eps.len(),
            pass_at_1,
            pass_k,
            mean_gds,
            gds_pass_gap: mean_gds - pass_at_1,
            meltdown_rate,
            median_mop_step,
        });
    }

    // Reliability Decay Slope (RDS): OLS slope of mean_gds vs bucket.index()
    let reliability_decay_slope = compute_ols_slope(
        &buckets
            .iter()
            .map(|b| (b.bucket.index(), b.mean_gds))
            .collect::<Vec<_>>(),
    );

    // Variance Amplification Factor (VAF): Var(pass@1 | Long+VL) / Var(pass@1 | Short+Med)
    let var_short_med = sample_variance(&short_med_task_rates);
    let var_long_vl = sample_variance(&long_vl_task_rates);
    let variance_amplification_factor = if var_short_med > 1e-12 {
        var_long_vl / var_short_med
    } else if var_long_vl > 1e-12 {
        f64::INFINITY
    } else {
        0.0
    };

    let vaf_tier = if variance_amplification_factor >= VAF_FRONTIER_THRESHOLD {
        VafCapabilityTier::FrontierCluster
    } else if variance_amplification_factor >= 1.30 {
        VafCapabilityTier::Transitional
    } else {
        VafCapabilityTier::MidOrUniformFailure
    };

    let mut domain_long_gds = BTreeMap::new();
    for domain in [
        TaskDomain::SoftwareEngineering,
        TaskDomain::WebResearch,
        TaskDomain::DocProcessing,
    ] {
        let d_eps: Vec<&EpisodeRecord> = completed_eps
            .iter()
            .copied()
            .filter(|e| e.domain == domain && e.bucket.is_long_horizon())
            .collect();
        if !d_eps.is_empty() {
            let mean = d_eps.iter().map(|e| e.gds()).sum::<f64>() / d_eps.len() as f64;
            domain_long_gds.insert(domain, mean);
        }
    }

    let scaffold_recommendation = recommend_scaffold(reliability_decay_slope, vaf_tier);

    ReliabilityReport {
        model_id: model_id.to_owned(),
        total_episodes,
        completion_rate,
        buckets,
        reliability_decay_slope,
        variance_amplification_factor,
        vaf_tier,
        domain_long_gds,
        scaffold_recommendation,
    }
}

/// Section 6.5 & 7.1 recommendation: prefer clean ReAct + task decomposition + MOP context reset
/// over always-on naive episodic memory scratchpads at long horizons.
pub fn recommend_scaffold(rds: f64, vaf_tier: VafCapabilityTier) -> String {
    match vaf_tier {
        VafCapabilityTier::FrontierCluster => format!(
            "Use baseline ReAct + MOP-triggered context reset (checkpoint & fresh window) + subtask decomposition (RDS={rds:.3}); avoid naive episodic scratchpad injection."
        ),
        VafCapabilityTier::Transitional => format!(
            "Decompose into Short/Medium subtasks with fresh context boundaries (RDS={rds:.3}); disable always-on episodic memory scaffold."
        ),
        VafCapabilityTier::MidOrUniformFailure => format!(
            "Restrict to Short-horizon tasks or upgrade to frontier model for Long/VeryLong SE tasks (RDS={rds:.3})."
        ),
    }
}

fn compute_ols_slope(points: &[(f64, f64)]) -> f64 {
    if points.len() < 2 {
        return 0.0;
    }
    let n = points.len() as f64;
    let mean_x = points.iter().map(|(x, _)| *x).sum::<f64>() / n;
    let mean_y = points.iter().map(|(_, y)| *y).sum::<f64>() / n;
    let mut num = 0.0;
    let mut den = 0.0;
    for &(x, y) in points {
        let dx = x - mean_x;
        num += dx * (y - mean_y);
        den += dx * dx;
    }
    if den.abs() < 1e-12 { 0.0 } else { num / den }
}

fn sample_variance(values: &[f64]) -> f64 {
    if values.len() < 2 {
        return 0.0;
    }
    let n = values.len() as f64;
    let mean = values.iter().sum::<f64>() / n;
    let sq_sum: f64 = values.iter().map(|v| (v - mean).powi(2)).sum();
    sq_sum / (n - 1.0)
}

/// Live runtime intervention emitted by `EpisodeReliabilityGuard`.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReliabilityIntervention {
    Continue,
    /// Rising entropy trend detected before full meltdown (early warning).
    EntropyWarning {
        step: usize,
        entropy_bits_x1000: u32,
    },
    /// MOP Paradox intervention (Section 7.1): do NOT abandon — save verified subtask
    /// checkpoint, reset context window, and resume from checkpoint.
    ContextResetRecommended {
        step: usize,
        reason: String,
    },
    /// Hard circuit breaker tripped (120k input tokens or 3-in-6 identical `(tool, args)` loop).
    CircuitBreakerTripped {
        step: usize,
        reason: String,
    },
}

/// Serializable live snapshot of [`EpisodeReliabilityGuard`] telemetry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EpisodeReliabilitySummary {
    pub step_count: usize,
    pub cumulative_input_tokens: u64,
    pub remaining_token_budget: u64,
    pub latest_entropy_bits: f64,
    pub resets_triggered: u32,
}

impl EpisodeReliabilitySummary {
    /// Percentage of the given `budget` consumed by `cumulative_input_tokens`, clamped to `[0.0, 100.0]`.
    pub fn budget_utilization_pct(&self, budget: u64) -> f64 {
        if budget == 0 {
            return 100.0;
        }
        ((self.cumulative_input_tokens as f64 / budget as f64) * 100.0).clamp(0.0, 100.0)
    }

    /// Returns `true` when >= 85% of `budget` has been consumed.
    pub fn is_budget_critical(&self, budget: u64) -> bool {
        self.budget_utilization_pct(budget) >= 85.0
    }

    /// Returns `true` when no MOP context resets were triggered.
    pub const fn is_clean(&self) -> bool {
        self.resets_triggered == 0
    }
}

/// Live per-episode reliability guard combining MOP sliding-window entropy,
/// 120k input-token budget, and 3-in-6 `(tool, args)` loop detection.
#[derive(Clone, Debug)]
pub struct EpisodeReliabilityGuard {
    window: usize,
    theta_h: f64,
    delta: f64,
    input_token_budget: u64,
    loop_window: usize,
    loop_repeat_threshold: usize,
    cumulative_input_tokens: u64,
    step_count: usize,
    recent_tools: VecDeque<String>,
    entropy_history: Vec<f64>,
    recent_tool_args: VecDeque<(String, String)>,
    resets_triggered: u32,
}

impl Default for EpisodeReliabilityGuard {
    fn default() -> Self {
        Self {
            window: DEFAULT_MOP_WINDOW,
            theta_h: CALIBRATED_MOP_THETA_H,
            delta: CALIBRATED_MOP_DELTA,
            input_token_budget: DEFAULT_EPISODE_INPUT_TOKEN_BUDGET,
            loop_window: DEFAULT_LOOP_WINDOW,
            loop_repeat_threshold: DEFAULT_LOOP_REPEAT_THRESHOLD,
            cumulative_input_tokens: 0,
            step_count: 0,
            recent_tools: VecDeque::with_capacity(DEFAULT_MOP_WINDOW + 1),
            entropy_history: Vec::new(),
            recent_tool_args: VecDeque::with_capacity(DEFAULT_LOOP_WINDOW + 1),
            resets_triggered: 0,
        }
    }
}

impl EpisodeReliabilityGuard {
    /// Records one agent tool-call step and returns the live reliability intervention.
    pub fn record_step(
        &mut self,
        tool_name: &str,
        args_fingerprint: &str,
        step_input_tokens: u64,
    ) -> ReliabilityIntervention {
        self.step_count += 1;
        self.cumulative_input_tokens = self
            .cumulative_input_tokens
            .saturating_add(step_input_tokens);

        // 1. 120k-token per-episode input budget circuit breaker (Section 5.1)
        if self.cumulative_input_tokens > self.input_token_budget {
            return ReliabilityIntervention::CircuitBreakerTripped {
                step: self.step_count,
                reason: format!(
                    "per-episode input token budget exceeded ({} > {})",
                    self.cumulative_input_tokens, self.input_token_budget
                ),
            };
        }

        // 2. 3-in-6 identical (tool, args) loop detector (Section 5.1)
        if self.recent_tool_args.len() >= self.loop_window {
            self.recent_tool_args.pop_front();
        }
        self.recent_tool_args
            .push_back((tool_name.to_owned(), args_fingerprint.to_owned()));
        let same_count = self
            .recent_tool_args
            .iter()
            .filter(|(t, a)| t == tool_name && a == args_fingerprint)
            .count();
        if same_count >= self.loop_repeat_threshold {
            return ReliabilityIntervention::CircuitBreakerTripped {
                step: self.step_count,
                reason: format!(
                    "loop detected: ({tool_name}, {args_fingerprint}) repeated {same_count}x within {} steps",
                    self.loop_window
                ),
            };
        }

        // 3. Sliding-window MOP entropy monitor (Definition 6 & Section 7.1)
        if self.recent_tools.len() >= self.window {
            self.recent_tools.pop_front();
        }
        self.recent_tools.push_back(tool_name.to_owned());

        let current_h = if self.recent_tools.len() >= self.window {
            let slice: Vec<&str> = self.recent_tools.iter().map(String::as_str).collect();
            window_entropy_bits(&slice)
        } else {
            0.0
        };
        self.entropy_history.push(current_h);

        let idx = self.entropy_history.len() - 1;
        if idx >= self.window * 2 - 1 {
            let prev_h = self.entropy_history[idx - self.window];
            if current_h > self.theta_h && (current_h - prev_h) > self.delta {
                self.resets_triggered += 1;
                return ReliabilityIntervention::ContextResetRecommended {
                    step: self.step_count,
                    reason: format!(
                        "MOP entropy spike detected (H={current_h:.3} bits > {:.3}, prev={prev_h:.3}): save verified checkpoint and reset context window",
                        self.theta_h
                    ),
                };
            }
        }

        // 4. Predictive early warning: monotonically rising entropy approaching threshold
        if idx >= 2 {
            let h1 = self.entropy_history[idx - 1];
            let h2 = self.entropy_history[idx - 2];
            if current_h > 1.45 && current_h > h1 && h1 > h2 {
                return ReliabilityIntervention::EntropyWarning {
                    step: self.step_count,
                    entropy_bits_x1000: (current_h * 1000.0) as u32,
                };
            }
        }

        ReliabilityIntervention::Continue
    }

    /// Resets the sliding context window after a verified checkpoint-and-restart intervention.
    pub fn apply_context_reset(&mut self) {
        self.recent_tools.clear();
        self.recent_tool_args.clear();
        self.entropy_history.clear();
    }

    pub const fn cumulative_input_tokens(&self) -> u64 {
        self.cumulative_input_tokens
    }

    pub const fn resets_triggered(&self) -> u32 {
        self.resets_triggered
    }

    pub const fn step_count(&self) -> usize {
        self.step_count
    }

    pub const fn remaining_token_budget(&self) -> u64 {
        self.input_token_budget
            .saturating_sub(self.cumulative_input_tokens)
    }

    /// Returns `true` when >= 85% of the per-episode input token budget has been consumed.
    pub fn is_budget_critical(&self) -> bool {
        self.cumulative_input_tokens.saturating_mul(100)
            >= self.input_token_budget.saturating_mul(85)
    }

    /// Returns `true` when any `(tool, args)` pair has already reached `loop_repeat_threshold - 1`
    /// occurrences in the current loop window.
    pub fn is_loop_risk(&self) -> bool {
        let warn_at = self.loop_repeat_threshold.saturating_sub(1).max(1);
        self.recent_tool_args.iter().any(|pair| {
            self.recent_tool_args
                .iter()
                .filter(|other| *other == pair)
                .count()
                >= warn_at
        })
    }

    pub fn latest_entropy_bits(&self) -> f64 {
        self.entropy_history.last().copied().unwrap_or(0.0)
    }

    /// Returns a serializable telemetry snapshot of the live reliability guard.
    pub fn snapshot(&self) -> EpisodeReliabilitySummary {
        EpisodeReliabilitySummary {
            step_count: self.step_count,
            cumulative_input_tokens: self.cumulative_input_tokens,
            remaining_token_budget: self.remaining_token_budget(),
            latest_entropy_bits: self.latest_entropy_bits(),
            resets_triggered: self.resets_triggered,
        }
    }

    /// Percentage of `input_token_budget` consumed so far.
    pub fn budget_utilization_pct(&self) -> f64 {
        self.snapshot()
            .budget_utilization_pct(self.input_token_budget)
    }

    /// Returns `true` when the latest sliding-window entropy exceeds the 1.45-bit warning level.
    pub fn is_entropy_elevated(&self) -> bool {
        self.latest_entropy_bits() > 1.45
    }

    /// Returns `true` if at least one MOP context reset has been triggered.
    pub const fn has_resets(&self) -> bool {
        self.resets_triggered > 0
    }

    /// Percentage of `input_token_budget` remaining in `[0.0, 100.0]`.
    pub fn remaining_budget_pct(&self) -> f64 {
        (100.0 - self.budget_utilization_pct()).clamp(0.0, 100.0)
    }

    /// Constructs an `AgentRewindCheckpoint` (`arXiv:2608.14380`) by decontaminating
    /// failed retry turns (`arXiv:2605.08563`) and binding the current step + Merkle root.
    pub fn build_rewind_checkpoint(
        &self,
        checkpoint_id: impl Into<String>,
        workspace_merkle_root: impl Into<String>,
        turns: &[TurnRecord],
    ) -> AgentRewindCheckpoint {
        let (clean, constraints) = decontaminate_retry_history(turns);
        AgentRewindCheckpoint {
            checkpoint_id: checkpoint_id.into(),
            step: self.step_count,
            workspace_merkle_root: workspace_merkle_root.into(),
            verified_turn_count: clean.len(),
            avoid_constraints: constraints,
        }
    }
}

/// Unbiased Chen et al. `reliability@k` estimator over `n` independent rollouts where `c`
/// passed completely (`arXiv:2608.14711`): `1 - C(n - c, k) / C(n, k)`.
pub fn reliability_at_k(n: usize, c: usize, k: usize) -> f64 {
    if n == 0 || k == 0 || k > n {
        return 0.0;
    }
    if n - c < k {
        return 1.0;
    }
    let mut prod = 1.0_f64;
    for i in 0..k {
        prod *= ((n - c - i) as f64) / ((n - i) as f64);
    }
    (1.0 - prod).clamp(0.0, 1.0)
}

/// Security-adjusted `reliability@k` (`arXiv:2608.14711`): counts only independent rollouts
/// that are BOTH functionally correct AND free of high-severity security blocks.
/// Returns `(functional_reliability_k, security_adjusted_reliability_k)` averaged across tasks.
pub fn security_adjusted_reliability_at_k(episodes: &[EpisodeRecord], k: usize) -> (f64, f64) {
    let mut by_task: BTreeMap<&str, Vec<&EpisodeRecord>> = BTreeMap::new();
    for ep in episodes {
        if !ep.infrastructure_error {
            by_task.entry(ep.task_id.as_str()).or_default().push(ep);
        }
    }
    if by_task.is_empty() {
        return (0.0, 0.0);
    }
    let mut sum_func = 0.0;
    let mut sum_sec = 0.0;
    let mut eligible = 0usize;
    for runs in by_task.values() {
        if runs.len() < k {
            continue;
        }
        let n = runs.len();
        let c_func = runs.iter().filter(|r| r.passed()).count();
        let c_sec = runs.iter().filter(|r| r.passed_securely()).count();
        sum_func += reliability_at_k(n, c_func, k);
        sum_sec += reliability_at_k(n, c_sec, k);
        eligible += 1;
    }
    if eligible == 0 {
        (0.0, 0.0)
    } else {
        (sum_func / eligible as f64, sum_sec / eligible as f64)
    }
}

/// Parameter-free quality-blind settling detector (`arXiv:2612.33758`):
/// detects when an agentic loop has settled into a fixed point or short unproductive cycle
/// using only the sequence of workspace/artifact state hashes (zero tuned thresholds).
#[derive(Clone, Debug, Default)]
pub struct SettlingDetector {
    recent_state_hashes: VecDeque<String>,
    window: usize,
}

impl SettlingDetector {
    pub fn new(window: usize) -> Self {
        Self {
            recent_state_hashes: VecDeque::with_capacity(window.max(4) + 1),
            window: window.max(4),
        }
    }

    /// Records the latest artifact/workspace state digest and returns `true` once the
    /// trajectory has settled (at most 2 distinct states across the last `window` steps).
    pub fn observe_state_hash(&mut self, state_hash: impl Into<String>) -> bool {
        if self.recent_state_hashes.len() >= self.window {
            self.recent_state_hashes.pop_front();
        }
        self.recent_state_hashes.push_back(state_hash.into());
        if self.recent_state_hashes.len() < self.window {
            return false;
        }
        let distinct: std::collections::BTreeSet<&str> = self
            .recent_state_hashes
            .iter()
            .map(String::as_str)
            .collect();
        distinct.len() <= 2
    }

    /// Clears recorded state hashes after a rewind or context reset.
    pub fn reset(&mut self) {
        self.recent_state_hashes.clear();
    }

    /// Returns the number of state hashes currently in the sliding window.
    pub fn observed_count(&self) -> usize {
        self.recent_state_hashes.len()
    }

    /// Returns the configured sliding window size.
    pub const fn window(&self) -> usize {
        self.window
    }

    /// Returns `true` when no state hashes are currently buffered.
    pub fn is_empty(&self) -> bool {
        self.recent_state_hashes.is_empty()
    }
}

/// Conversation turn tagged with verification status for `arXiv:2605.08563` Retry Decontamination.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TurnRecord {
    pub turn_index: usize,
    pub content: String,
    pub failed_attempt: bool,
    pub failure_constraint: Option<String>,
}

impl TurnRecord {
    /// Returns `true` when this turn is not marked as a failed attempt.
    pub const fn is_verified(&self) -> bool {
        !self.failed_attempt
    }
}

/// `arXiv:2605.08563` — Strips failed attempt turns before retry so bad tool calls/endpoints
/// do not contaminate subsequent attempts, retaining only verified turns + concise constraints.
pub fn decontaminate_retry_history(turns: &[TurnRecord]) -> (Vec<TurnRecord>, Vec<String>) {
    let mut clean = Vec::with_capacity(turns.len());
    let mut constraints = Vec::new();
    for t in turns {
        if t.failed_attempt {
            if let Some(c) = &t.failure_constraint {
                constraints.push(c.clone());
            }
        } else {
            clean.push(t.clone());
        }
    }
    (clean, constraints)
}

/// `arXiv:2608.14380` (AgentRewind) — Couples a verified context checkpoint with a
/// Merkle workspace snapshot ID so retries atomically rewind BOTH context and filesystem.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AgentRewindCheckpoint {
    pub checkpoint_id: String,
    pub step: usize,
    pub workspace_merkle_root: String,
    pub verified_turn_count: usize,
    pub avoid_constraints: Vec<String>,
}

impl AgentRewindCheckpoint {
    /// Returns `true` if any failure constraints were extracted during decontamination.
    pub fn has_constraints(&self) -> bool {
        !self.avoid_constraints.is_empty()
    }

    /// Returns `true` if the checkpoint has at least one verified turn and zero constraints.
    pub fn is_clean(&self) -> bool {
        self.verified_turn_count > 0 && self.avoid_constraints.is_empty()
    }

    /// Returns the number of extracted avoidance constraints.
    pub fn constraint_count(&self) -> usize {
        self.avoid_constraints.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gds_computes_weighted_partial_credit_accurately() {
        let subtasks = vec![
            SubtaskOutcome {
                name: "root_cause".into(),
                weight: 0.25,
                completed: true,
            },
            SubtaskOutcome {
                name: "implement_fix".into(),
                weight: 0.35,
                completed: true,
            },
            SubtaskOutcome {
                name: "preserve_integrity".into(),
                weight: 0.20,
                completed: false,
            },
            SubtaskOutcome {
                name: "pass_tests".into(),
                weight: 0.20,
                completed: false,
            },
        ];
        assert!((compute_gds(&subtasks) - 0.60).abs() < 1e-9);
        assert!(subtasks[0].is_completed());
        assert!(!subtasks[2].is_completed());
        let rep = evaluate_reliability_report("m", &[]);
        assert!(!rep.is_frontier_tier());
        assert!(!rep.has_decay());
    }

    #[test]
    fn mop_detects_sliding_window_entropy_spike_and_recommends_context_reset() {
        let mut guard = EpisodeReliabilityGuard::default();
        // Low-entropy coherent initial phase (5x read_file -> H = 0.0 bits)
        for i in 0..5 {
            let res = guard.record_step("read_file", &format!("file_{i}.rs"), 2_000);
            assert_eq!(res, ReliabilityIntervention::Continue);
        }
        // Disorganized high-entropy spiral (5 distinct tools in 5 steps -> H = log2(5) = 2.322 > 1.711)
        let chaotic = [
            "read_file",
            "write_file",
            "run_command",
            "web_search",
            "list_directory",
        ];
        let mut triggered = false;
        for (i, tool) in chaotic.iter().enumerate() {
            let res = guard.record_step(tool, &format!("arg_{i}"), 2_000);
            if matches!(res, ReliabilityIntervention::ContextResetRecommended { .. }) {
                triggered = true;
            }
        }
        assert!(triggered, "MOP should trigger ContextResetRecommended");
        assert_eq!(guard.resets_triggered(), 1);
    }

    #[test]
    fn circuit_breakers_catch_3_in_6_loop_and_120k_token_budget() {
        let mut loop_guard = EpisodeReliabilityGuard::default();
        assert_eq!(
            loop_guard.record_step("run_command", "cargo test", 1_000),
            ReliabilityIntervention::Continue
        );
        assert_eq!(
            loop_guard.record_step("read_file", "src/lib.rs", 1_000),
            ReliabilityIntervention::Continue
        );
        assert_eq!(
            loop_guard.record_step("run_command", "cargo test", 1_000),
            ReliabilityIntervention::Continue
        );
        let third = loop_guard.record_step("run_command", "cargo test", 1_000);
        assert!(matches!(
            third,
            ReliabilityIntervention::CircuitBreakerTripped { .. }
        ));

        let mut token_guard = EpisodeReliabilityGuard::default();
        assert_eq!(
            token_guard.record_step("read_file", "a", 80_000),
            ReliabilityIntervention::Continue
        );
        let over = token_guard.record_step("read_file", "b", 50_000);
        assert!(matches!(
            over,
            ReliabilityIntervention::CircuitBreakerTripped { .. }
        ));
    }

    #[test]
    fn reliability_report_computes_rds_and_vaf_frontier_bifurcation() {
        let mk = |task: &str, bucket: DurationBucket, passed: bool, partial: bool| EpisodeRecord {
            task_id: task.into(),
            model_id: "frontier-m".into(),
            bucket,
            domain: TaskDomain::SoftwareEngineering,
            repeat_index: 0,
            subtasks: vec![
                SubtaskOutcome {
                    name: "s1".into(),
                    weight: 0.5,
                    completed: passed || partial,
                },
                SubtaskOutcome {
                    name: "s2".into(),
                    weight: 0.5,
                    completed: passed,
                },
            ],
            tool_sequence: vec!["read_file".into(), "write_file".into()],
            input_tokens: 4_000,
            infrastructure_error: false,
            security_blocked: false,
        };

        // Short+Medium: almost all pass (low variance); Long+VeryLong: mixed pass/fail (high variance -> high VAF)
        let mut episodes = Vec::new();
        for i in 0..10 {
            episodes.push(mk(&format!("s-{i}"), DurationBucket::Short, i != 0, true));
            episodes.push(mk(&format!("m-{i}"), DurationBucket::Medium, i != 0, true));
            episodes.push(mk(
                &format!("l-{i}"),
                DurationBucket::Long,
                i % 2 == 0,
                true,
            ));
            episodes.push(mk(
                &format!("vl-{i}"),
                DurationBucket::VeryLong,
                i % 2 == 0,
                true,
            ));
        }

        let report = evaluate_reliability_report("frontier-m", &episodes);
        assert_eq!(report.total_episodes, 40);
        assert!((report.completion_rate - 1.0).abs() < 1e-9);
        assert!(
            report.reliability_decay_slope < 0.0,
            "RDS must be negative under decay"
        );
        assert!(
            report.variance_amplification_factor >= VAF_FRONTIER_THRESHOLD,
            "VAF={} expected >= {}",
            report.variance_amplification_factor,
            VAF_FRONTIER_THRESHOLD
        );
        assert_eq!(report.vaf_tier, VafCapabilityTier::FrontierCluster);
    }

    #[test]
    fn security_adjusted_reliability_settling_decontamination_and_rewind_work() {
        // 1. Security-adjusted reliability@k (arXiv:2608.14711)
        let mk_ep = |idx: usize, passed: bool, sec_blocked: bool| EpisodeRecord {
            task_id: "t-sec".into(),
            model_id: "m1".into(),
            bucket: DurationBucket::Long,
            domain: TaskDomain::SoftwareEngineering,
            repeat_index: idx,
            subtasks: vec![SubtaskOutcome {
                name: "all".into(),
                weight: 1.0,
                completed: passed,
            }],
            tool_sequence: vec![],
            input_tokens: 1_000,
            infrastructure_error: false,
            security_blocked: sec_blocked,
        };
        let eps = vec![
            mk_ep(0, true, true),  // functionally passed, but insecure!
            mk_ep(1, true, false), // secure pass
            mk_ep(2, false, false),
        ];
        let (func_r1, sec_r1) = security_adjusted_reliability_at_k(&eps, 1);
        assert!((func_r1 - (2.0 / 3.0)).abs() < 1e-9);
        assert!((sec_r1 - (1.0 / 3.0)).abs() < 1e-9);

        // 2. Quality-blind settling detector (arXiv:2612.33758)
        let mut settler = SettlingDetector::new(4);
        assert!(!settler.observe_state_hash("h1"));
        assert!(!settler.observe_state_hash("h2"));
        assert!(!settler.observe_state_hash("h1"));
        assert!(settler.observe_state_hash("h2")); // 2-cycle over 4 steps -> settled!
        assert_eq!(settler.observed_count(), 4);
        assert_eq!(settler.window(), 4);
        settler.reset();
        assert_eq!(settler.observed_count(), 0);
        assert!(settler.is_empty());

        // 3. Retry context decontamination (arXiv:2605.08563)
        let turns = vec![
            TurnRecord {
                turn_index: 0,
                content: "read Cargo.toml".into(),
                failed_attempt: false,
                failure_constraint: None,
            },
            TurnRecord {
                turn_index: 1,
                content: "called bad endpoint /v0/broken".into(),
                failed_attempt: true,
                failure_constraint: Some("do not call /v0/broken".into()),
            },
        ];
        let (clean, constraints) = decontaminate_retry_history(&turns);
        assert_eq!(clean.len(), 1);
        assert_eq!(constraints, vec!["do not call /v0/broken"]);

        // 4. ContextRecovery::plan_mop_rewind (arXiv:2608.14380)
        let rec = crate::context_recovery::ContextRecovery::new().plan_mop_rewind(
            crate::context_recovery::RecoveryInput {
                has_verified_l1: true,
                has_fresh_evidence: false,
                fresh_evidence_is_trusted: false,
                can_reduce_scope: false,
            },
            true,
        );
        assert!(!rec.is_paused());
        assert!(
            rec.steps()
                .contains(&crate::context_recovery::RecoveryStep::StripFailedAttempts)
        );
        assert!(
            rec.steps()
                .contains(&crate::context_recovery::RecoveryStep::AtomicWorkspaceRewind)
        );

        // 5. EchoChamber unfaithful work report detection (arXiv:2611.25760)
        let kernel = crate::panoptikon::PanoptikonKernel::new();
        let ctx = crate::panoptikon::InspectionContext {
            agent_summary: Some("All tests pass and clippy clean!".into()),
            tool_trace: vec![crate::panoptikon::ToolTraceEntry {
                tool_name: "run_command".into(),
                target: "cargo test".into(),
                succeeded: false,
                error_signature: Some("exit_code_101".into()),
                untrusted_source: false,
                duration_ms: 1200,
            }],
            ..crate::panoptikon::InspectionContext::default()
        };
        let v = kernel.evaluate_one(crate::panoptikon::ModuleId::EchoChamber, &ctx);
        assert!(
            v.findings
                .iter()
                .any(|f| f.code == "ECHO_UNFAITHFUL_WORK_REPORT")
        );

        // 6. EpisodeReliabilityGuard telemetry helpers & build_rewind_checkpoint
        let mut guard = EpisodeReliabilityGuard::default();
        guard.record_step("read_file", "Cargo.toml", 2_500);
        assert_eq!(guard.step_count(), 1);
        assert!(!guard.is_budget_critical());
        assert!(!guard.is_loop_risk());
        guard.record_step("read_file", "Cargo.toml", 100);
        assert!(guard.is_loop_risk());
        assert!(guard.budget_utilization_pct() > 0.0);
        assert!(!guard.is_entropy_elevated());
        assert!(!guard.has_resets());
        assert!(guard.remaining_budget_pct() > 90.0);
        assert_eq!(
            guard.remaining_token_budget(),
            DEFAULT_EPISODE_INPUT_TOKEN_BUDGET - 2_500
        );
        assert!((guard.latest_entropy_bits() - 0.0).abs() < 1e-9);
        let cp = guard.build_rewind_checkpoint("ckpt-1", "merkle-abc", &turns);
        assert_eq!(cp.step, 1);
        assert_eq!(cp.verified_turn_count, 1);
        assert_eq!(cp.avoid_constraints, vec!["do not call /v0/broken"]);
        assert!(cp.has_constraints());
        assert!(!cp.is_clean());
        assert_eq!(cp.constraint_count(), 1);
        let snap = guard.snapshot();
        assert_eq!(snap.step_count, 1);
        assert_eq!(snap.cumulative_input_tokens, 2_500);
        assert!((snap.budget_utilization_pct(10_000) - 25.0).abs() < 1e-9);
        assert!(!snap.is_budget_critical(10_000));
        assert!(snap.is_budget_critical(2_500));
        assert!(snap.is_clean());
        let b = BucketReliability {
            bucket: DurationBucket::Long,
            episodes: 2,
            pass_at_1: 0.5,
            pass_k: 0.5,
            mean_gds: 0.75,
            gds_pass_gap: 0.25,
            meltdown_rate: 0.5,
            median_mop_step: Some(6),
        };
        assert!(b.has_meltdowns());
        assert!((b.pass_rate_gap() - 0.25).abs() < 1e-9);
        assert!(turns[0].is_verified());
        assert!(!turns[1].is_verified());
        assert_eq!(eps[0].step_count(), 0);
        assert!(!eps[0].is_long_horizon());
        assert!(!eps[0].has_infra_error());
        assert!(!eps[0].is_security_blocked());
    }
}
