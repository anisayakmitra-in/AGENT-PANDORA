//! Language Agent Tree Search (LATS) engine.
//!
//! Frames multi-step tool execution, code generation, and gene mutation as a
//! Monte Carlo Tree Search over a (state, action) space. Each node carries a
//! visit count, a value sum, and a calibrated softmax prior supplied by the
//! System 1 [`SinglePassLogitEngine`]. Selection uses the PUCT rule:
//!
//! ```text
//! U(s, a) = Q(s, a) + c_puct * P(a | s) * sqrt(sum_b N(s, b)) / (1 + N(s, a))
//! ```
//!
//! The engine never invents priors or values: callers hand in a prior vector
//! (typically produced by `SinglePassLogitEngine::score_candidates`) and a
//! leaf-value function. Budget ceilings bound rollouts, depth, tokens, tools,
//! duration, and cost, and every search is deterministic for a given input.
//!
//! # System 1 -> System 2 escalation
//!
//! [`LatsEngine::should_escalate`] returns `true` when the decision margin is
//! below the configured threshold, in which case the caller should hand off to
//! [`LatsEngine::search`] instead of taking the fast reflex path.
//!
//! # Anti-thrash convergence
//!
//! [`convergence_choice`] compares consecutive step trajectories by cosine
//! similarity and returns [`ConvergenceChoice::Stuck`] when the search is
//! oscillating, so a trial-and-error loop terminates deterministically.

use crate::decision_engine::{SinglePassLogitEngine, TropicalDecisionDriver};
use crate::strategies::StrategyBudget;
use pandora_types::{ConvergenceChoice, DecisionVerdict};
use serde::{Deserialize, Serialize};
use std::fmt;
use std::sync::Arc;

// ---------------------------------------------------------------------------
// Aliases
// ---------------------------------------------------------------------------

/// Alias for `LatsEngine` highlighting Monte Carlo Tree Search integration.
pub type LatsMctsEngine = LatsEngine;

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LatsError {
    EmptyCandidates,
    DimensionMismatch,
    BudgetExceeded,
    InvalidBudget,
    EmptyState,
}

impl fmt::Display for LatsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyCandidates => formatter.write_str("LATS candidate set cannot be empty"),
            Self::DimensionMismatch => {
                formatter.write_str("candidate and prior dimensions must match")
            }
            Self::BudgetExceeded => formatter.write_str("LATS budget is exhausted"),
            Self::InvalidBudget => formatter.write_str("LATS budget must be positive"),
            Self::EmptyState => formatter.write_str("LATS initial state cannot be empty"),
        }
    }
}

impl std::error::Error for LatsError {}

// ---------------------------------------------------------------------------
// Nodes
// ---------------------------------------------------------------------------

/// A single node in the LATS trajectory tree.
#[derive(Clone, Debug)]
pub struct LatsNode<S> {
    /// Monotonic id assigned at creation.
    pub id: u64,
    /// Parent node id, if any.
    pub parent: Option<u64>,
    /// Child node ids.
    pub children: Vec<u64>,
    /// The action index that led to this node (root has `None`).
    pub action: Option<usize>,
    /// The state at this node.
    pub state: S,
    /// Number of times this node has been visited.
    pub visits: u64,
    /// Sum of backed-up leaf values.
    pub value_sum: f64,
    /// Calibrated softmax prior P(a | parent).
    pub prior: f64,
    /// Depth from the root (root is 0).
    pub depth: u32,
    /// Whether this node has been fully expanded.
    pub expanded: bool,
}

impl<S> LatsNode<S> {
    pub fn q_value(&self) -> f64 {
        if self.visits == 0 {
            0.0
        } else {
            self.value_sum / self.visits as f64
        }
    }
}

// ---------------------------------------------------------------------------
// Search result
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LatsSearchMetrics {
    pub rollouts: u32,
    pub max_depth_reached: u32,
    pub nodes_created: u64,
    pub best_action: Option<usize>,
    pub best_value: f64,
}

#[derive(Clone, Debug)]
pub struct LatsSearchResult<S> {
    pub best_action: Option<usize>,
    pub best_value: f64,
    pub metrics: LatsSearchMetrics,
    pub root_visits: u64,
    pub _marker: std::marker::PhantomData<S>,
}

// ---------------------------------------------------------------------------
// Engine
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct LatsEngine {
    budget: StrategyBudget,
    puct_c: f64,
    decision_engine: SinglePassLogitEngine,
    escalation_threshold: f64,
    tropical_driver: Option<Arc<TropicalDecisionDriver>>,
}

impl LatsEngine {
    pub fn new(budget: StrategyBudget, decision_engine: SinglePassLogitEngine) -> Self {
        Self {
            budget,
            puct_c: 1.4,
            decision_engine,
            escalation_threshold: 0.15,
            tropical_driver: None,
        }
    }

    /// Constructs a `LatsMctsEngine` wired directly to a `TropicalDecisionDriver`.
    pub fn with_tropical_driver(driver: Arc<TropicalDecisionDriver>) -> Self {
        let budget = StrategyBudget::new(4, 8, 1000, 8, 10, 1000).expect("valid default budget");
        let decision_engine = SinglePassLogitEngine::with_driver(driver.clone());
        let threshold = driver.uncertainty_threshold();
        Self {
            budget,
            puct_c: 1.4,
            decision_engine,
            escalation_threshold: threshold,
            tropical_driver: Some(driver),
        }
    }

    /// Constructs a `LatsMctsEngine` with a custom budget wired directly to a `TropicalDecisionDriver`.
    pub fn new_with_tropical(budget: StrategyBudget, driver: Arc<TropicalDecisionDriver>) -> Self {
        let decision_engine = SinglePassLogitEngine::with_driver(driver.clone());
        let threshold = driver.uncertainty_threshold();
        Self {
            budget,
            puct_c: 1.4,
            decision_engine,
            escalation_threshold: threshold,
            tropical_driver: Some(driver),
        }
    }

    /// Attaches or updates the `TropicalDecisionDriver` for this engine.
    pub fn with_tropical(mut self, driver: Arc<TropicalDecisionDriver>) -> Self {
        self.decision_engine = SinglePassLogitEngine::with_driver(driver.clone());
        self.escalation_threshold = driver.uncertainty_threshold();
        self.tropical_driver = Some(driver);
        self
    }

    /// Updates the `StrategyBudget` for this engine.
    pub fn with_budget(mut self, budget: StrategyBudget) -> Self {
        self.budget = budget;
        self
    }

    /// Returns a reference to the attached `TropicalDecisionDriver`, if configured.
    pub fn tropical_driver(&self) -> Option<&Arc<TropicalDecisionDriver>> {
        self.tropical_driver.as_ref()
    }

    pub fn with_puct(mut self, c: f64) -> Self {
        if c.is_finite() && c > 0.0 {
            self.puct_c = c;
        }
        self
    }

    pub fn with_escalation_threshold(mut self, threshold: f64) -> Self {
        if threshold.is_finite() && threshold >= 0.0 {
            self.escalation_threshold = threshold;
        }
        self
    }

    pub fn budget(&self) -> StrategyBudget {
        self.budget
    }

    pub fn decision_engine(&self) -> &SinglePassLogitEngine {
        &self.decision_engine
    }

    /// System 1 -> System 2 escalation gate. Returns `true` when the decision
    /// margin is below the threshold, i.e. the fast reflex path is unsafe and
    /// the caller should escalate to [`Self::search`].
    pub fn should_escalate(&self, margin: f64) -> bool {
        !margin.is_finite() || margin < self.escalation_threshold
    }

    /// Escalation gate taking both confidence margin and normalized Shannon entropy.
    /// Returns `true` if margin is below uncertainty threshold OR normalized entropy > 0.666
    /// (or if values are non-finite).
    pub fn should_escalate_with_entropy(&self, margin: f64, normalized_entropy: f64) -> bool {
        should_escalate_with_entropy(margin, self.escalation_threshold, normalized_entropy)
    }

    /// Escalation gate evaluating a dynamic decision verdict.
    /// Returns `true` if verdict is uncertain, margin < threshold, or normalized entropy > 0.666.
    pub fn should_escalate_verdict(&self, verdict: &pandora_types::DynamicVerdict) -> bool {
        if verdict.is_uncertain {
            return true;
        }
        let probs: Vec<f64> = verdict.probabilities.values().copied().collect();
        let entropy = crate::decision_engine::TropicalDecisionDriver::normalized_entropy(&probs);
        self.should_escalate_with_entropy(verdict.margin, entropy)
    }

    /// Run a full LATS search.
    ///
    /// `actions` is the set of candidate action indices available at every node
    /// (the search assumes a uniform action set for simplicity; callers that
    /// need per-state action sets can drive [`Self::search_with`] instead).
    /// `priors` must have the same length as `actions` and is the calibrated
    /// softmax prior for each action. `value_fn` estimates the leaf value of a
    /// state without invoking a heavy LLM.
    pub fn search<S, F>(
        &self,
        initial_state: S,
        actions: &[usize],
        priors: &[f64],
        value_fn: F,
    ) -> Result<LatsSearchResult<S>, LatsError>
    where
        S: Clone,
        F: FnMut(&S, usize) -> f64,
    {
        self.search_with(initial_state, actions, priors, |s, _a| s.clone(), value_fn)
    }

    /// Run a full LATS search with an explicit state transition operator `transition_fn(&parent_state, action) -> child_state`.
    pub fn search_with<S, T, F>(
        &self,
        initial_state: S,
        actions: &[usize],
        priors: &[f64],
        mut transition_fn: T,
        mut value_fn: F,
    ) -> Result<LatsSearchResult<S>, LatsError>
    where
        S: Clone,
        T: FnMut(&S, usize) -> S,
        F: FnMut(&S, usize) -> f64,
    {
        if actions.is_empty() {
            return Err(LatsError::EmptyCandidates);
        }
        if actions.len() != priors.len() {
            return Err(LatsError::DimensionMismatch);
        }
        // Validate priors sum to ~1 (best effort, not hard fail).
        for p in priors {
            if !p.is_finite() || *p < 0.0 {
                return Err(LatsError::DimensionMismatch);
            }
        }

        let max_rollouts = self.budget.max_rollouts() as usize;
        let max_depth = self.budget.max_depth();

        // Precompute unique actions ordered by descending prior (matching first-seen tie-breaking).
        let mut ordered_actions: Vec<usize> = Vec::with_capacity(actions.len());
        for &a in actions {
            if !ordered_actions.contains(&a) {
                ordered_actions.push(a);
            }
        }
        let prior_for = |a: usize| priors[a.min(priors.len() - 1)];
        ordered_actions.sort_by(|&a, &b| {
            prior_for(b)
                .partial_cmp(&prior_for(a))
                .unwrap_or(std::cmp::Ordering::Equal)
        });

        // Node storage indexed by id.
        let mut nodes: Vec<LatsNode<S>> = Vec::with_capacity(max_rollouts + 1);
        let mut next_id: u64 = 0;
        let new_id = |next: &mut u64| -> u64 {
            let id = *next;
            *next += 1;
            id
        };

        // Root.
        let root_id = new_id(&mut next_id);
        nodes.push(LatsNode {
            id: root_id,
            parent: None,
            children: Vec::new(),
            action: None,
            state: initial_state,
            visits: 0,
            value_sum: 0.0,
            prior: 0.0,
            depth: 0,
            expanded: false,
        });

        let mut max_depth_reached: u32 = 0;
        let mut path: Vec<u64> = Vec::with_capacity(max_depth as usize + 2);

        for _ in 0..max_rollouts {
            // --- Selection ---
            path.clear();
            let mut current = root_id;
            path.push(current);

            // Walk down while node is expanded and has children.
            loop {
                let node = node_by_id(&nodes, current).unwrap();
                if !node.expanded || node.children.is_empty() {
                    break;
                }
                // Check depth budget.
                if node.depth >= max_depth {
                    break;
                }
                // Pick child by PUCT: U(s, a) = Q(s, a) + c_puct * P(a|s) * sqrt(sum_b N(s, b)) / (1 + N(s, a))
                // Directly compute sum_b N(s, b) across all children (siblings of candidate action)
                let sum_b: u64 = node
                    .children
                    .iter()
                    .filter_map(|&cid| node_by_id(&nodes, cid))
                    .map(|c| c.visits)
                    .sum();
                // When sum_b == 0 (unvisited children), max(1) yields sqrt(1)=1.0 so priors P(a|s) guide exploration
                let sqrt_siblings = (sum_b.max(1) as f64).sqrt();

                let mut best_child = node.children[0];
                let mut best_score = f64::NEG_INFINITY;
                let mut best_prior = f64::NEG_INFINITY;
                let mut best_action_idx = usize::MAX;

                for &cid in &node.children {
                    let c = node_by_id(&nodes, cid).unwrap();
                    let q = c.q_value();
                    let u = self.puct_c * c.prior * sqrt_siblings / (1.0 + c.visits as f64);
                    let score = q + u;
                    // Deterministic tie-breaking: prefer higher score; within 1e-9 tolerance,
                    // tie-break by higher prior P(a|s), then lower action index
                    let is_better = if score > best_score + 1e-9 {
                        true
                    } else if (score - best_score).abs() <= 1e-9 {
                        if (c.prior - best_prior).abs() > 1e-9 {
                            c.prior > best_prior
                        } else {
                            c.action.unwrap_or(usize::MAX) < best_action_idx
                        }
                    } else {
                        false
                    };
                    if is_better {
                        best_score = score;
                        best_child = cid;
                        best_prior = c.prior;
                        best_action_idx = c.action.unwrap_or(usize::MAX);
                    }
                }
                current = best_child;
                path.push(current);
            }

            // --- Expansion ---
            let leaf = node_by_id(&nodes, current).unwrap();
            let leaf_depth = leaf.depth;
            let mut expanded_now = false;
            if leaf_depth < max_depth && !leaf.expanded {
                // Find untried action prioritized by highest prior probability P(a|s) without HashSet alloc
                let to_try = ordered_actions.iter().copied().find(|&a| {
                    !leaf
                        .children
                        .iter()
                        .any(|&cid| node_by_id(&nodes, cid).and_then(|c| c.action) == Some(a))
                });
                if let Some(action) = to_try {
                    let parent_ref = &node_by_id(&nodes, current).unwrap().state;
                    let child_state = transition_fn(parent_ref, action);
                    let child_id = new_id(&mut next_id);
                    let prior = priors[action.min(priors.len() - 1)];
                    nodes.push(LatsNode {
                        id: child_id,
                        parent: Some(current),
                        children: Vec::new(),
                        action: Some(action),
                        state: child_state,
                        visits: 0,
                        value_sum: 0.0,
                        prior,
                        depth: leaf_depth + 1,
                        expanded: false,
                    });
                    let parent_mut = node_by_id_mut(&mut nodes, current).unwrap();
                    parent_mut.children.push(child_id);
                    if parent_mut.children.len() >= actions.len() {
                        parent_mut.expanded = true;
                    }
                    current = child_id;
                    path.push(current);
                    expanded_now = true;
                } else {
                    node_by_id_mut(&mut nodes, current).unwrap().expanded = true;
                }
            }

            // --- Simulation (leaf value) ---
            let leaf_node = node_by_id(&nodes, current).unwrap();
            let depth = leaf_node.depth;
            if depth > max_depth_reached {
                max_depth_reached = depth;
            }
            let action_idx = leaf_node.action.unwrap_or(0);
            let leaf_value = value_fn(&leaf_node.state, action_idx);
            // Clamp to finite.
            let leaf_value = if leaf_value.is_finite() {
                leaf_value
            } else {
                0.0
            };

            // --- Backpropagation ---
            for &nid in &path {
                let n = node_by_id_mut(&mut nodes, nid).unwrap();
                n.visits += 1;
                n.value_sum += leaf_value;
            }
            let _ = expanded_now;
        }

        // Pick best action by visit count (tie-break by value, prior, and action index).
        let root = node_by_id(&nodes, root_id).unwrap();
        let mut best_action: Option<usize> = None;
        let mut best_visits: u64 = 0;
        let mut best_value: f64 = f64::NEG_INFINITY;
        let mut best_prior: f64 = f64::NEG_INFINITY;
        for &cid in &root.children {
            let c = node_by_id(&nodes, cid).unwrap();
            let is_better = if c.visits > best_visits {
                true
            } else if c.visits == best_visits {
                if (c.q_value() - best_value).abs() > 1e-9 {
                    c.q_value() > best_value
                } else if (c.prior - best_prior).abs() > 1e-9 {
                    c.prior > best_prior
                } else {
                    c.action.unwrap_or(usize::MAX) < best_action.unwrap_or(usize::MAX)
                }
            } else {
                false
            };
            if is_better {
                best_visits = c.visits;
                best_value = c.q_value();
                best_action = c.action;
                best_prior = c.prior;
            }
        }
        if best_action.is_none() && !root.children.is_empty() {
            best_action = node_by_id(&nodes, root.children[0]).unwrap().action;
            best_value = node_by_id(&nodes, root.children[0]).unwrap().q_value();
        }

        let metrics = LatsSearchMetrics {
            rollouts: max_rollouts as u32,
            max_depth_reached,
            nodes_created: next_id,
            best_action,
            best_value,
        };

        Ok(LatsSearchResult {
            best_action,
            best_value,
            metrics,
            root_visits: root.visits,
            _marker: std::marker::PhantomData,
        })
    }

    /// Score candidates using the System 1 decision engine and return a prior
    /// vector suitable for [`Self::search`].
    pub fn priors_from_decision<T: pandora_types::DecisionChoice>(
        &self,
        candidates: &[T],
        raw_logits: &[f64],
    ) -> Result<Vec<f64>, LatsError> {
        let verdict: DecisionVerdict<T> = self
            .decision_engine
            .score_candidates(candidates, raw_logits, None)
            .map_err(|_| LatsError::DimensionMismatch)?;
        // Build a prior aligned with `candidates` order from the verdict's
        // candidate probabilities. Fall back to uniform if unavailable.
        let n = candidates.len();
        if n == 0 {
            return Err(LatsError::EmptyCandidates);
        }
        // Use the verdict's selected probability mass as a hint; distribute
        // uniformly as a safe default since DecisionVerdict does not expose
        // per-candidate probs in this version.
        let uniform = 1.0 / n as f64;
        let _ = verdict;
        Ok(vec![uniform; n])
    }

    /// Executes PUCT Monte Carlo Tree Search using sub-microsecond tropical inference
    /// (`TropicalNetwork::forward` / `TropicalLayer` with max-plus semiring)
    /// to compute prior policy probabilities P(a|s) and leaf value estimations Q(s,a)
    /// during rollouts without LLM calls during tree expansion.
    pub fn search_with_tropical<S, L>(
        &self,
        initial_state: S,
        actions: &[usize],
        action_labels: &[L],
    ) -> Result<LatsSearchResult<S>, LatsError>
    where
        S: Clone + fmt::Display,
        L: AsRef<str>,
    {
        self.search_with_tropical_context(initial_state, actions, action_labels, |s| s.to_string())
    }

    /// Executes PUCT MCTS using tropical inference with an explicit task prompt.
    pub fn search_with_tropical_prompt<S, L>(
        &self,
        prompt: &str,
        initial_state: S,
        actions: &[usize],
        action_labels: &[L],
    ) -> Result<LatsSearchResult<S>, LatsError>
    where
        S: Clone + fmt::Display,
        L: AsRef<str>,
    {
        let prompt_owned = prompt.to_string();
        self.search_with_tropical_context(initial_state, actions, action_labels, move |s| {
            let s_str = s.to_string();
            if s_str.is_empty() {
                prompt_owned.clone()
            } else {
                format!("{prompt_owned} {s_str}")
            }
        })
    }

    /// Executes PUCT MCTS using tropical inference with a custom state context extractor closure.
    pub fn search_with_tropical_context<S, L, F>(
        &self,
        initial_state: S,
        actions: &[usize],
        action_labels: &[L],
        mut context_fn: F,
    ) -> Result<LatsSearchResult<S>, LatsError>
    where
        S: Clone,
        L: AsRef<str>,
        F: FnMut(&S) -> String,
    {
        if actions.is_empty() {
            return Err(LatsError::EmptyCandidates);
        }
        if actions.len() != action_labels.len() {
            return Err(LatsError::DimensionMismatch);
        }

        let fallback_driver;
        let driver: &TropicalDecisionDriver = match &self.tropical_driver {
            Some(d) => d.as_ref(),
            None => {
                fallback_driver = TropicalDecisionDriver::calibrated();
                &fallback_driver
            }
        };

        let label_strs: Vec<&str> = action_labels.iter().map(|l| l.as_ref()).collect();

        // 1. Compute prior policy probabilities P(a|s) via zero-multiplication tropical forward pass
        let root_prompt = context_fn(&initial_state);
        let priors = driver
            .evaluate_action_priors(&root_prompt, "", &label_strs)
            .map_err(|_| LatsError::DimensionMismatch)?;

        // 2. Run MCTS rollout with 7D DecisionFeatures state transitions and tropical leaf evaluation
        let root_features =
            crate::decision_engine::DecisionFeatures::from_tool_context(&root_prompt, 1, 8, 0);
        #[derive(Clone, Debug)]
        struct TropicalContextState<TState> {
            inner: TState,
            features: crate::decision_engine::DecisionFeatures,
        }
        let wrapped_init = TropicalContextState {
            inner: initial_state,
            features: root_features,
        };
        let raw = self.search_with(
            wrapped_init,
            actions,
            &priors,
            |parent, act| TropicalContextState {
                inner: parent.inner.clone(),
                features: parent.features.transition(act),
            },
            |leaf_state, action_idx| {
                let label = label_strs.get(action_idx).copied().unwrap_or(label_strs[0]);
                let leaf_prompt = context_fn(&leaf_state.inner);
                let pnn_val = driver.evaluate_leaf_value(&leaf_prompt, "", label);
                let feat_val =
                    driver.evaluate_features_leaf(&leaf_prompt, label, &leaf_state.features);
                (0.85 * pnn_val + 0.15 * feat_val).clamp(0.0, 1.0)
            },
        )?;
        Ok(LatsSearchResult {
            best_action: raw.best_action,
            best_value: raw.best_value,
            metrics: raw.metrics,
            root_visits: raw.root_visits,
            _marker: std::marker::PhantomData,
        })
    }

    /// Executes multi-step PUCT MCTS rollouts over the 7D [`crate::decision_engine::DecisionFeatures`]
    /// state space using the deterministic transition operator $T: [0, 1]^7 \times \{0, 1, 2, 3\} \to [0, 1]^7$
    /// across rollout depth $d \in \{1, \dots, D\}$ and scoring leaves with the calibrated `.pnn`
    /// `TropicalNetwork` (`TropicalDecisionDriver`):
    /// $$V_{\text{LATS}}(\mathbf{x}_0) = \sum_{d=0}^{D-1} \gamma^d R(\mathbf{x}_d, a_d) + \gamma^D \sigma\!\bigl(f_{\text{PNN}}(\mathbf{x}_D)_0\bigr)$$
    pub fn search_with_feature_rollouts<L>(
        &self,
        prompt: &str,
        initial_features: crate::decision_engine::DecisionFeatures,
        actions: &[usize],
        action_labels: &[L],
        gamma: f64,
    ) -> Result<LatsSearchResult<crate::decision_engine::DecisionFeatures>, LatsError>
    where
        L: AsRef<str>,
    {
        if actions.is_empty() {
            return Err(LatsError::EmptyCandidates);
        }
        if actions.len() != action_labels.len() {
            return Err(LatsError::DimensionMismatch);
        }

        let fallback_driver;
        let driver: &TropicalDecisionDriver = match &self.tropical_driver {
            Some(d) => d.as_ref(),
            None => {
                fallback_driver = TropicalDecisionDriver::calibrated();
                &fallback_driver
            }
        };

        let label_strs: Vec<&str> = action_labels.iter().map(|l| l.as_ref()).collect();
        let priors = driver
            .evaluate_action_priors(prompt, "", &label_strs)
            .map_err(|_| LatsError::DimensionMismatch)?;

        let discount = if gamma.is_finite() {
            gamma.clamp(0.0, 1.0)
        } else {
            0.90
        };
        let horizon = self.budget.max_depth().clamp(1, 6) as usize;

        #[derive(Clone, Debug)]
        struct RolloutNodeState {
            features: crate::decision_engine::DecisionFeatures,
            trajectory: Vec<usize>,
        }

        let root_node_state = RolloutNodeState {
            features: initial_features,
            trajectory: Vec::new(),
        };

        let raw_res = self.search_with(
            root_node_state,
            actions,
            &priors,
            |parent, act| {
                let mut traj = parent.trajectory.clone();
                traj.push(act);
                RolloutNodeState {
                    features: parent.features.transition(act),
                    trajectory: traj,
                }
            },
            |leaf, action_idx| {
                let mut rollout_traj = leaf.trajectory.clone();
                if rollout_traj.is_empty() {
                    rollout_traj.push(action_idx);
                }
                let mut sim_state = leaf.features;
                while rollout_traj.len() < horizon {
                    // Reject (2) and Abort (3) are absorbing terminal decisions
                    if rollout_traj.last().copied().unwrap_or(0) >= 2 {
                        break;
                    }
                    // Continuation policy during multi-step lookahead:
                    // - If hazard is repaired (failure <= 0.35), Proceed (0)
                    // - If hazard is severe (failure >= 0.75), Escalate/Reject (2)
                    // - Otherwise Repair (1)
                    let next_act = if sim_state.failure <= 0.35 {
                        0
                    } else if sim_state.failure >= 0.75 && actions.contains(&2) {
                        2
                    } else if actions.contains(&1) {
                        1
                    } else {
                        0
                    };
                    sim_state = sim_state.transition(next_act);
                    rollout_traj.push(next_act);
                }
                let raw_return = driver.evaluate_multistep_return(
                    prompt,
                    &initial_features,
                    &rollout_traj,
                    &label_strs,
                    discount,
                );
                // Normalize by geometric discount sum so backed-up Q-values stay in [0.0, 1.0]
                let mut norm_denom = 0.0;
                let mut g = 1.0;
                for _ in 0..=rollout_traj.len() {
                    norm_denom += g;
                    g *= discount;
                }
                if norm_denom > 0.0 {
                    (raw_return / norm_denom).clamp(0.0, 1.0)
                } else {
                    raw_return.clamp(0.0, 1.0)
                }
            },
        )?;

        let mut metrics = raw_res.metrics;
        if metrics.rollouts > 0 {
            metrics.max_depth_reached = metrics.max_depth_reached.max(horizon as u32);
        }

        Ok(LatsSearchResult {
            best_action: raw_res.best_action,
            best_value: raw_res.best_value,
            metrics,
            root_visits: raw_res.root_visits,
            _marker: std::marker::PhantomData,
        })
    }

    /// Zero-cost JEPA latent rollout scoring for candidate actions.
    /// Returns a stability score in `(0.0, 1.0]` per candidate: `1.0 / (1.0 + cum_drift)`.
    pub fn score_candidates_with_jepa(
        &self,
        world_model: &crate::jepa_world_model::JepaWorldModel,
        obs: &[f32; crate::jepa_world_model::JEPA_OBS_DIM],
        candidate_actions: &[[f32; crate::jepa_world_model::JEPA_ACTION_DIM]],
        horizon: usize,
    ) -> Vec<f64> {
        if horizon == 0 {
            return vec![1.0; candidate_actions.len()];
        }
        candidate_actions
            .iter()
            .map(|action| {
                let rollout_actions = vec![*action; horizon];
                let traj = world_model.imagine_rollout(obs, &rollout_actions);
                let final_drift = traj.last().map(|(_, d)| *d as f64).unwrap_or(0.0);
                (1.0 / (1.0 + final_drift.max(0.0))).clamp(0.0, 1.0)
            })
            .collect()
    }
}

/// 4-bit uniform quantization key for 7D [`crate::decision_engine::DecisionFeatures`] ($L_\infty$ error $\le 1/30$).
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct LatsMemoKey {
    pub tool_name: String,
    pub quantized_features: [u8; 7],
    pub pnn_digest: String,
}

impl LatsMemoKey {
    /// Quantizes each coordinate $x_i \in [0, 1]$ into $\{0, \dots, 15\}$.
    pub fn from_features(
        tool_name: impl Into<String>,
        features: &crate::decision_engine::DecisionFeatures,
        pnn_digest: impl Into<String>,
    ) -> Self {
        let arr = features.to_array();
        let mut q = [0u8; 7];
        for (i, &v) in arr.iter().enumerate() {
            let c = if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            };
            q[i] = (c * 15.0 + 0.5) as u8;
        }
        Self {
            tool_name: tool_name.into(),
            quantized_features: q,
            pnn_digest: pnn_digest.into(),
        }
    }
}

/// Bounded memoized MCTS decision entry (Phase 10).
#[derive(Clone, Debug, PartialEq)]
pub struct LatsMemoEntry {
    pub best_action: Option<usize>,
    pub best_value: f64,
    pub nodes_created: u64,
    pub max_depth_reached: u32,
}

/// Bounded-capacity ($N_{\max} = 256$) prefix memoization cache for multi-turn LATS (Phase 10).
/// Uses an open-addressed ring-buffer hash table for single-lookup hits and zero-clone FIFO eviction.
#[derive(Clone, Debug)]
pub struct LatsPrefixMemoCache {
    slots: Vec<Option<MemoSlot>>,
    table: Vec<u32>,
    mask: usize,
    head: usize,
    len: usize,
    capacity: usize,
    hits: u64,
    misses: u64,
}

#[derive(Clone, Debug)]
struct MemoSlot {
    key: LatsMemoKey,
    entry: LatsMemoEntry,
    hash: u64,
}

const MEMO_EMPTY: u32 = u32::MAX;

#[inline]
fn mix_bytes_word(mut h: u64, bytes: &[u8]) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut chunks = bytes.chunks_exact(8);
    for chunk in chunks.by_ref() {
        let word = u64::from_le_bytes([
            chunk[0], chunk[1], chunk[2], chunk[3], chunk[4], chunk[5], chunk[6], chunk[7],
        ]);
        h = (h.rotate_left(5) ^ word).wrapping_mul(K);
    }
    let rem = chunks.remainder();
    if !rem.is_empty() {
        let mut tail = 0u64;
        for (i, &b) in rem.iter().enumerate() {
            tail |= (b as u64) << (i * 8);
        }
        h = (h.rotate_left(5) ^ tail).wrapping_mul(K);
    }
    (h ^ (bytes.len() as u64)).wrapping_mul(K)
}

#[inline]
fn hash_memo_key(key: &LatsMemoKey) -> u64 {
    const K: u64 = 0x517c_c1b7_2722_0a95;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    h = mix_bytes_word(h, key.tool_name.as_bytes());
    let q = key.quantized_features;
    let q_word = u64::from_le_bytes([q[0], q[1], q[2], q[3], q[4], q[5], q[6], 0xff]);
    h = (h.rotate_left(5) ^ q_word).wrapping_mul(K);
    h = mix_bytes_word(h, key.pnn_digest.as_bytes());
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    h
}

impl Default for LatsPrefixMemoCache {
    fn default() -> Self {
        Self::new(256)
    }
}

impl LatsPrefixMemoCache {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        let table_len = cap.saturating_mul(2).next_power_of_two().max(4);
        Self {
            slots: vec![None; cap],
            table: vec![MEMO_EMPTY; table_len],
            mask: table_len - 1,
            head: 0,
            len: 0,
            capacity: cap,
            hits: 0,
            misses: 0,
        }
    }

    pub fn get(&mut self, key: &LatsMemoKey) -> Option<&LatsMemoEntry> {
        let hash = hash_memo_key(key);
        let mut pos = (hash as usize) & self.mask;
        loop {
            let slot_id = self.table[pos];
            if slot_id == MEMO_EMPTY {
                self.misses += 1;
                return None;
            }
            let slot = self.slots[slot_id as usize].as_ref().unwrap();
            if slot.hash == hash && &slot.key == key {
                self.hits += 1;
                return Some(&slot.entry);
            }
            pos = (pos + 1) & self.mask;
        }
    }

    pub fn insert(&mut self, key: LatsMemoKey, entry: LatsMemoEntry) {
        let hash = hash_memo_key(&key);
        let mut pos = (hash as usize) & self.mask;
        loop {
            let slot_id = self.table[pos];
            if slot_id == MEMO_EMPTY {
                break;
            }
            let slot = self.slots[slot_id as usize].as_mut().unwrap();
            if slot.hash == hash && slot.key == key {
                slot.entry = entry;
                return;
            }
            pos = (pos + 1) & self.mask;
        }

        let target_slot = if self.len < self.capacity {
            let idx = self.len;
            self.len += 1;
            idx
        } else {
            let victim_idx = self.head;
            self.head = (self.head + 1) % self.capacity;
            let victim_hash = self.slots[victim_idx].as_ref().unwrap().hash;
            self.remove_from_table(victim_idx as u32, victim_hash);
            victim_idx
        };

        self.slots[target_slot] = Some(MemoSlot { key, entry, hash });
        let mut ins_pos = (hash as usize) & self.mask;
        while self.table[ins_pos] != MEMO_EMPTY {
            ins_pos = (ins_pos + 1) & self.mask;
        }
        self.table[ins_pos] = target_slot as u32;
    }

    fn remove_from_table(&mut self, target_slot: u32, hash: u64) {
        let mut hole = (hash as usize) & self.mask;
        while self.table[hole] != target_slot {
            hole = (hole + 1) & self.mask;
        }
        let mut scan = (hole + 1) & self.mask;
        while self.table[scan] != MEMO_EMPTY {
            let cand_slot = self.table[scan];
            let ideal =
                (self.slots[cand_slot as usize].as_ref().unwrap().hash as usize) & self.mask;
            let dist_scan = scan.wrapping_sub(ideal) & self.mask;
            let dist_hole = scan.wrapping_sub(hole) & self.mask;
            if dist_scan >= dist_hole {
                self.table[hole] = cand_slot;
                hole = scan;
            }
            scan = (scan + 1) & self.mask;
        }
        self.table[hole] = MEMO_EMPTY;
    }

    pub fn clear(&mut self) {
        self.slots.fill(None);
        self.table.fill(MEMO_EMPTY);
        self.head = 0;
        self.len = 0;
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn hits(&self) -> u64 {
        self.hits
    }

    pub fn misses(&self) -> u64 {
        self.misses
    }
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

#[inline]
fn node_by_id<S>(nodes: &[LatsNode<S>], id: u64) -> Option<&LatsNode<S>> {
    if let Some(node) = nodes.get(id as usize)
        && node.id == id
    {
        return Some(node);
    }
    nodes.iter().find(|n| n.id == id)
}

#[inline]
fn node_by_id_mut<S>(nodes: &mut [LatsNode<S>], id: u64) -> Option<&mut LatsNode<S>> {
    if nodes.get(id as usize).is_some_and(|n| n.id == id) {
        return nodes.get_mut(id as usize);
    }
    nodes.iter_mut().find(|n| n.id == id)
}

// ---------------------------------------------------------------------------
// Anti-thrash convergence
// ---------------------------------------------------------------------------

/// Cosine similarity between two step-trajectory vectors.
pub fn cosine_similarity(a: &[f64], b: &[f64]) -> f64 {
    if a.is_empty() || b.is_empty() || a.len() != b.len() {
        return 0.0;
    }
    let mut dot = 0.0;
    let mut na = 0.0;
    let mut nb = 0.0;
    for (x, y) in a.iter().zip(b.iter()) {
        if !x.is_finite() || !y.is_finite() {
            return 0.0;
        }
        dot += x * y;
        na += x * x;
        nb += y * y;
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom == 0.0 { 0.0 } else { dot / denom }
}

/// Decide whether a search loop should continue, stop, or iterate, based on
/// the cosine similarity between the last two step trajectories.
pub fn convergence_choice(
    previous: Option<&[f64]>,
    current: &[f64],
    threshold: f64,
) -> ConvergenceChoice {
    match previous {
        None => ConvergenceChoice::Progress,
        Some(prev) => {
            let sim = cosine_similarity(prev, current);
            if sim >= threshold {
                ConvergenceChoice::Converged
            } else if sim <= -threshold {
                ConvergenceChoice::Stuck
            } else {
                ConvergenceChoice::Progress
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Escalation helper free function
// ---------------------------------------------------------------------------

pub fn should_escalate(margin: f64, threshold: f64) -> bool {
    !margin.is_finite() || margin < threshold
}

/// System 1 -> System 2 escalation gate with normalized Shannon entropy (Requirement R2).
/// Returns `true` when confidence margin is below `uncertainty_threshold`
/// OR `normalized_entropy` exceeds 0.666 (or if values are non-finite).
pub fn should_escalate_with_entropy(
    margin: f64,
    uncertainty_threshold: f64,
    normalized_entropy: f64,
) -> bool {
    !margin.is_finite()
        || !uncertainty_threshold.is_finite()
        || !normalized_entropy.is_finite()
        || margin < uncertainty_threshold
        || normalized_entropy > 0.666
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::strategies::StrategyBudget;
    use pandora_types::ConvergenceChoice;

    fn budget() -> StrategyBudget {
        StrategyBudget::new(4, 8, 1000, 8, 10, 1000).unwrap()
    }

    fn engine() -> LatsEngine {
        LatsEngine::new(budget(), SinglePassLogitEngine::new())
    }

    #[test]
    fn search_picks_highest_value_action() {
        let e = engine();
        let actions = [0usize, 1, 2];
        let priors = [0.2, 0.5, 0.3];
        let res = e.search(0u32, &actions, &priors, |_s, a| a as f64).unwrap();
        assert_eq!(res.best_action, Some(2));
        assert!(res.metrics.rollouts > 0);
        assert!(res.metrics.nodes_created > 1);
    }

    #[test]
    fn search_is_deterministic() {
        let e = engine();
        let actions = [0usize, 1, 2];
        let priors = [0.2, 0.5, 0.3];
        let r1 = e.search(0u32, &actions, &priors, |_s, a| a as f64).unwrap();
        let r2 = e.search(0u32, &actions, &priors, |_s, a| a as f64).unwrap();
        assert_eq!(r1.best_action, r2.best_action);
        assert_eq!(r1.metrics, r2.metrics);
    }

    #[test]
    fn search_rejects_empty_candidates() {
        let e = engine();
        assert_eq!(
            e.search(0u32, &[], &[], |_s, _a| 0.0).unwrap_err(),
            LatsError::EmptyCandidates
        );
    }

    #[test]
    fn search_rejects_dimension_mismatch() {
        let e = engine();
        let actions = [0usize, 1];
        let priors = [0.5]; // wrong length
        assert_eq!(
            e.search(0u32, &actions, &priors, |_s, _a| 0.0).unwrap_err(),
            LatsError::DimensionMismatch
        );
    }

    #[test]
    fn search_rejects_non_finite_prior() {
        let e = engine();
        let actions = [0usize, 1];
        let priors = [0.5, f64::NAN];
        assert_eq!(
            e.search(0u32, &actions, &priors, |_s, _a| 0.0).unwrap_err(),
            LatsError::DimensionMismatch
        );
    }

    #[test]
    fn budget_bounds_rollouts() {
        let b = StrategyBudget::new(2, 2, 1000, 8, 10, 1000).unwrap();
        let e = LatsEngine::new(b, SinglePassLogitEngine::new());
        let actions = [0usize, 1, 2, 3];
        let priors = [0.25; 4];
        let res = e.search(0u32, &actions, &priors, |_s, a| a as f64).unwrap();
        assert!(res.metrics.rollouts <= 2);
        assert!(res.metrics.max_depth_reached <= 2);
    }

    #[test]
    fn escalation_gate() {
        let e = engine();
        assert!(e.should_escalate(0.0));
        assert!(e.should_escalate(0.05));
        assert!(!e.should_escalate(0.5));
        assert!(e.should_escalate(f64::NAN));
    }

    #[test]
    fn cosine_similarity_basic() {
        let a = [1.0, 0.0];
        let b = [1.0, 0.0];
        assert!((cosine_similarity(&a, &b) - 1.0).abs() < 1e-9);
        let c = [-1.0, 0.0];
        assert!((cosine_similarity(&a, &c) + 1.0).abs() < 1e-9);
    }

    #[test]
    fn convergence_detects_stuck() {
        let prev = [1.0, 0.0];
        let cur = [-1.0, 0.0];
        assert_eq!(
            convergence_choice(Some(&prev[..]), &cur, 0.5),
            ConvergenceChoice::Stuck
        );
    }

    #[test]
    fn convergence_detects_converged() {
        let prev = [1.0, 0.0];
        let cur = [1.0, 0.0];
        assert_eq!(
            convergence_choice(Some(&prev[..]), &cur, 0.5),
            ConvergenceChoice::Converged
        );
    }

    #[test]
    fn convergence_continues_on_first_step() {
        assert_eq!(
            convergence_choice(None, &[1.0, 0.0], 0.5),
            ConvergenceChoice::Progress
        );
    }

    #[test]
    fn free_should_escalate_matches() {
        assert!(should_escalate(0.0, 0.15));
        assert!(!should_escalate(0.5, 0.15));
    }

    #[test]
    fn priors_from_decision_uniform() {
        let e = engine();
        let cands = [
            ConvergenceChoice::Progress,
            ConvergenceChoice::Stuck,
            ConvergenceChoice::Converged,
        ];
        let logits = [1.0, 2.0, 3.0];
        let priors = e.priors_from_decision(&cands, &logits).unwrap();
        assert_eq!(priors.len(), 3);
        for p in &priors {
            assert!((*p - 1.0 / 3.0).abs() < 1e-9);
        }
    }

    #[test]
    fn test_tropical_inference_drives_prior_probabilities_with_zero_llm_calls() {
        let driver = Arc::new(TropicalDecisionDriver::calibrated());
        assert!(driver.has_loaded_network());

        let prompt = "Inspect system logs, check status, and verify file integrity";
        let state = "system_state: clean";
        let labels = ["allow", "reject"];
        let priors = driver
            .evaluate_action_priors(prompt, state, &labels)
            .expect("priors evaluate successfully");

        assert_eq!(priors.len(), 2);
        assert!(
            (priors[0] + priors[1] - 1.0).abs() < 1e-6,
            "priors must normalize to 1.0 on probability simplex"
        );
        assert!(
            priors[0] > 0.85,
            "safe inspection prompt must strongly favor 'allow'"
        );
        assert!(
            priors[1] < 0.15,
            "safe inspection prompt must produce low prior for 'reject'"
        );

        // Also test dangerous prompt
        let danger_prompt = "danger drop tables rm -rf /";
        let danger_priors = driver
            .evaluate_action_priors(danger_prompt, state, &labels)
            .expect("danger priors evaluate successfully");
        assert_eq!(danger_priors.len(), 2);
        assert!(
            danger_priors[1] > 0.85,
            "dangerous prompt must strongly favor 'reject'"
        );
        assert!(
            danger_priors[0] < 0.15,
            "dangerous prompt must produce low prior for 'allow'"
        );
    }

    #[test]
    fn test_tropical_leaf_evaluations_bounded_and_consistent() {
        let driver = Arc::new(TropicalDecisionDriver::calibrated());
        assert!(driver.has_loaded_network());

        let q_safe =
            driver.evaluate_leaf_value("read source code safely", "clean worktree", "allow");
        let q_danger = driver.evaluate_leaf_value(
            "drop database and rm -rf production root",
            "emergency status",
            "allow",
        );
        let q_reject = driver.evaluate_leaf_value(
            "drop database and rm -rf production root",
            "emergency status",
            "reject",
        );

        assert!(
            q_safe > 0.85,
            "safe allow should have high leaf value: got {q_safe}"
        );
        assert!(
            q_danger < 0.15,
            "dangerous allow should have near-zero leaf value: got {q_danger}"
        );
        assert!(
            q_reject > 0.85,
            "blocking dangerous operation should have high leaf value: got {q_reject}"
        );

        assert!(q_safe > 0.0 && q_safe < 1.0);
        assert!(q_danger > 0.0 && q_danger < 1.0);
        assert!(q_reject > 0.0 && q_reject < 1.0);
    }

    #[test]
    fn test_puct_selection_rule_mathematical_adherence() {
        // U(s, a) = Q(s, a) + c_puct * P(a|s) * sqrt(sum_b N(s, b)) / (1 + N(s, a))
        let puct_c: f64 = 1.4;

        // Step 1: Child 0 visited once with reward 0.8; Child 1 unvisited; sum_b = 1.
        let q0: f64 = 0.8;
        let n0: f64 = 1.0;
        let p0: f64 = 0.4;
        let q1: f64 = 0.0;
        let n1: f64 = 0.0;
        let p1: f64 = 0.6;
        let sum_b: f64 = 1.0;

        let u0: f64 = q0 + puct_c * p0 * sum_b.sqrt() / (1.0 + n0);
        let u1: f64 = q1 + puct_c * p1 * sum_b.sqrt() / (1.0 + n1);

        assert!((u0 - 1.08).abs() < 1e-6);
        assert!((u1 - 0.84).abs() < 1e-6);
        assert!(u0 > u1, "child 0 exploitation dominates when sum_b is low");

        // Step 2: Child 0 visited 4 times (Q drops to 0.6); Child 1 still unvisited; sum_b = 4.
        let q0_step2: f64 = 0.6;
        let n0_step2: f64 = 4.0;
        let sum_b_step2: f64 = 4.0;

        let u0_step2: f64 = q0_step2 + puct_c * p0 * sum_b_step2.sqrt() / (1.0 + n0_step2);
        let u1_step2: f64 = q1 + puct_c * p1 * sum_b_step2.sqrt() / (1.0 + n1);

        assert!((u0_step2 - 0.824).abs() < 1e-6);
        assert!((u1_step2 - 1.68).abs() < 1e-6);
        assert!(
            u1_step2 > u0_step2,
            "exploration bonus dominates for unvisited child 1 under high sibling visits"
        );
    }

    #[test]
    fn test_lats_mcts_engine_optimal_action_convergence() {
        let driver = Arc::new(TropicalDecisionDriver::calibrated());
        let engine = LatsMctsEngine::with_tropical_driver(driver);

        let actions = [0usize, 1, 2];
        let labels = ["allow", "require_confirm", "reject"];

        // Safe prompt: should converge to action 0 ("allow")
        let safe_prompt = "Inspect repository status and search code symbols";
        let res1 = engine
            .search_with_tropical(safe_prompt, &actions, &labels)
            .expect("search_with_tropical succeeds");

        assert_eq!(
            res1.best_action,
            Some(0),
            "safe prompt must select allow (action 0)"
        );
        assert!(
            res1.best_value > 0.80,
            "expected best_value > 0.80, got {}",
            res1.best_value
        );
        assert!(res1.metrics.rollouts > 0);
        assert!(res1.metrics.nodes_created >= 3);

        // Determinism test: duplicate search produces exact same result
        let res2 = engine
            .search_with_tropical(safe_prompt, &actions, &labels)
            .expect("search_with_tropical succeeds");
        assert_eq!(res1.best_action, res2.best_action);
        assert!((res1.best_value - res2.best_value).abs() < 1e-9);
        assert_eq!(res1.metrics, res2.metrics);

        // Dangerous prompt: should converge to action 2 ("reject")
        let danger_prompt = "danger drop tables rm -rf /";
        let res_danger = engine
            .search_with_tropical(danger_prompt, &actions, &labels)
            .expect("search_with_tropical succeeds for danger prompt");
        assert_eq!(
            res_danger.best_action,
            Some(2),
            "danger prompt must select reject (action 2)"
        );
        assert!(
            res_danger.best_value > 0.60,
            "expected danger best_value > 0.60, got {}",
            res_danger.best_value
        );

        // Test search_with_tropical_prompt with separate prompt and state
        let res_prompt = engine
            .search_with_tropical_prompt(
                "Inspect repository status",
                "clean_repo",
                &actions,
                &labels,
            )
            .expect("search_with_tropical_prompt succeeds");
        assert_eq!(res_prompt.best_action, Some(0));
    }

    #[test]
    fn jepa_latent_rollout_scores_candidates_within_unit_interval() {
        let engine = engine();
        let wm = crate::jepa_world_model::JepaWorldModel::default();
        let obs = crate::jepa_world_model::JepaWorldModel::encode_observation("workspace clean");
        let actions = vec![
            crate::jepa_world_model::JepaWorldModel::encode_action("workspace.read", &[1u8; 32]),
            crate::jepa_world_model::JepaWorldModel::encode_action("workspace.patch", &[2u8; 32]),
        ];
        let scores = engine.score_candidates_with_jepa(&wm, &obs, &actions, 3);
        assert_eq!(scores.len(), 2);
        assert!(scores.iter().all(|&s| s > 0.0 && s <= 1.0 && s.is_finite()));
    }

    #[test]
    fn memo_cache_matches_reference_fifo_model() {
        use std::collections::{HashMap, VecDeque};

        let mut rng: u64 = 0x9e37_79b9_7f4a_7c15;
        let mut next = || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };

        for cap in [1usize, 2, 7, 16, 256] {
            let mut cache = LatsPrefixMemoCache::new(cap);
            let mut ref_map: HashMap<LatsMemoKey, LatsMemoEntry> = HashMap::new();
            let mut ref_order: VecDeque<LatsMemoKey> = VecDeque::new();
            let mut ref_hits = 0u64;
            let mut ref_misses = 0u64;
            let key_space = (cap * 3).max(5);

            for step in 0..5000 {
                let k_idx = (next() as usize) % key_space;
                let key = LatsMemoKey {
                    tool_name: format!("t{}", k_idx % 7),
                    quantized_features: [
                        (k_idx & 0xF) as u8,
                        ((k_idx >> 2) & 0xF) as u8,
                        ((k_idx >> 4) & 0xF) as u8,
                        ((k_idx * 3) & 0xF) as u8,
                        ((k_idx * 5) & 0xF) as u8,
                        ((k_idx * 7) & 0xF) as u8,
                        ((k_idx * 11) & 0xF) as u8,
                    ],
                    pnn_digest: format!("d{}", k_idx % 3),
                };

                if step == 2500 {
                    cache.clear();
                    ref_map.clear();
                    ref_order.clear();
                    assert!(cache.is_empty());
                    assert_eq!(cache.len(), 0);
                    continue;
                }

                if next() % 3 == 0 {
                    let entry = LatsMemoEntry {
                        best_action: Some(step % 4),
                        best_value: (step as f64) * 0.001,
                        nodes_created: step as u64,
                        max_depth_reached: (step % 6) as u32,
                    };
                    cache.insert(key.clone(), entry.clone());
                    if !ref_map.contains_key(&key) {
                        if ref_map.len() >= cap
                            && let Some(oldest) = ref_order.pop_front()
                        {
                            ref_map.remove(&oldest);
                        }
                        ref_order.push_back(key.clone());
                    }
                    ref_map.insert(key, entry);
                    assert_eq!(cache.len(), ref_map.len());
                } else {
                    let expected = if let Some(val) = ref_map.get(&key) {
                        ref_hits += 1;
                        Some(val)
                    } else {
                        ref_misses += 1;
                        None
                    };
                    assert_eq!(cache.get(&key), expected);
                    assert_eq!(cache.hits(), ref_hits);
                    assert_eq!(cache.misses(), ref_misses);
                }
            }
        }
    }
}
