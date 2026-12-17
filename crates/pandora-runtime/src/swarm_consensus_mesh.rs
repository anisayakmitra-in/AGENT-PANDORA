//! Wave 8 (`v4.3.8`): Quorum-Bounded PBFT Consensus, Equivocation View-Change,
//! Work-Stealing DAG Scheduler, Tripartite 3-Way Patch Merge, Subagent Depth/Token Confinement,
//! A2A Peer Dispatch Receipt, Byzantine Coordinate-Median Aggregation, Kanban Stale-Lock Reclaim,
//! Speculative Parallel MCTS Branch Winner Selection, and Join-Semilattice CRDT Sync.

use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, VecDeque};

/// Feature 71: Quorum-Bounded PBFT Consensus (`f < N/3`, quorum `2f + 1`).
pub fn pbft_quorum_size(total_nodes: usize) -> Option<usize> {
    if total_nodes < 4 {
        return None;
    }
    let f = (total_nodes - 1) / 3;
    Some(2 * f + 1)
}

pub fn has_pbft_quorum(total_nodes: usize, agreeing_votes: usize) -> bool {
    pbft_quorum_size(total_nodes).is_some_and(|q| agreeing_votes >= q)
}

/// Feature 72: Equivocation detection & deterministic view-change.
#[derive(Clone, Debug, Default)]
pub struct ViewChangeTracker {
    current_view: u64,
    seen_votes: HashMap<(u64, String), String>,
}

impl ViewChangeTracker {
    pub fn current_view(&self) -> u64 {
        self.current_view
    }

    /// Returns `Ok(false)` if new vote, `Ok(true)` if equivocation detected (rotates view).
    pub fn observe_vote(&mut self, view: u64, node_id: &str, digest: &str) -> bool {
        let key = (view, node_id.to_string());
        if let Some(prev) = self.seen_votes.get(&key) {
            if prev != digest {
                self.current_view = self.current_view.max(view) + 1;
                return true;
            }
            return false;
        }
        self.seen_votes.insert(key, digest.to_string());
        false
    }
}

/// Feature 73: Work-Stealing Deque Scheduler (`push_local`, `pop_local`, `steal_from`).
#[derive(Debug, Default)]
pub struct WorkStealingPool {
    queues: Vec<VecDeque<String>>,
}

impl WorkStealingPool {
    pub fn new(workers: usize) -> Self {
        Self {
            queues: vec![VecDeque::new(); workers.max(1)],
        }
    }

    pub fn push_local(&mut self, worker: usize, task_id: impl Into<String>) {
        if let Some(q) = self.queues.get_mut(worker) {
            q.push_back(task_id.into());
        }
    }

    pub fn pop_or_steal(&mut self, worker: usize) -> Option<String> {
        if let Some(task) = self.queues.get_mut(worker).and_then(|q| q.pop_back()) {
            return Some(task);
        }
        for (idx, q) in self.queues.iter_mut().enumerate() {
            if idx != worker
                && let Some(stolen) = q.pop_front()
            {
                return Some(stolen);
            }
        }
        None
    }
}

/// Feature 74: Tripartite 3-way line merge resolution.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MergeOutcome {
    Clean(Vec<String>),
    Conflict { line: usize },
}

pub fn tripartite_merge_lines(base: &[&str], ours: &[&str], theirs: &[&str]) -> MergeOutcome {
    let len = base.len().max(ours.len()).max(theirs.len());
    let mut out = Vec::with_capacity(len);
    for i in 0..len {
        let b = base.get(i).copied().unwrap_or("");
        let o = ours.get(i).copied().unwrap_or("");
        let t = theirs.get(i).copied().unwrap_or("");
        if o == t {
            out.push(o.to_string());
        } else if o == b {
            out.push(t.to_string());
        } else if t == b {
            out.push(o.to_string());
        } else {
            return MergeOutcome::Conflict { line: i };
        }
    }
    MergeOutcome::Clean(out)
}

/// Feature 75: Subagent tree depth & token sub-allocation confinement.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SubagentBudget {
    pub depth: u32,
    pub max_depth: u32,
    pub remaining_tokens: u64,
}

impl SubagentBudget {
    pub fn spawn_child(&mut self, child_tokens: u64) -> Result<Self, &'static str> {
        if self.depth >= self.max_depth {
            return Err("subagent max depth exceeded");
        }
        if child_tokens == 0 || child_tokens > self.remaining_tokens {
            return Err("insufficient parent token budget");
        }
        self.remaining_tokens -= child_tokens;
        Ok(Self {
            depth: self.depth + 1,
            max_depth: self.max_depth,
            remaining_tokens: child_tokens,
        })
    }
}

/// Feature 76: A2A `PeerDispatchReceipt`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PeerDispatchReceipt {
    pub peer_id: String,
    pub task_digest: String,
    pub receipt_digest: String,
}

pub fn issue_peer_dispatch_receipt(peer_id: &str, task_payload: &[u8]) -> PeerDispatchReceipt {
    let task_digest = sha256_hex(task_payload);
    let preimage = format!("a2a:{peer_id}:{task_digest}");
    PeerDispatchReceipt {
        peer_id: peer_id.to_string(),
        task_digest,
        receipt_digest: sha256_hex(preimage.as_bytes()),
    }
}

/// Feature 77: Byzantine-resilient coordinate-wise median vector aggregation.
pub fn coordinate_median_aggregate(vectors: &[Vec<f64>]) -> Vec<f64> {
    if vectors.is_empty() {
        return Vec::new();
    }
    let dim = vectors[0].len();
    let mut out = Vec::with_capacity(dim);
    for d in 0..dim {
        let mut vals: Vec<f64> = vectors
            .iter()
            .filter_map(|v| v.get(d).copied().filter(|x| x.is_finite()))
            .collect();
        if vals.is_empty() {
            out.push(0.0);
            continue;
        }
        vals.sort_by(|a, b| a.total_cmp(b));
        let mid = vals.len() / 2;
        if vals.len() % 2 == 1 {
            out.push(vals[mid]);
        } else {
            out.push(0.5 * (vals[mid - 1] + vals[mid]));
        }
    }
    out
}

/// Feature 78: Kanban stale-lock recovery on heartbeat expiry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct KanbanLease {
    pub task_id: String,
    pub owner: Option<String>,
    pub heartbeat_expires_ms: u64,
}

pub fn reclaim_stale_kanban_locks(leases: &mut [KanbanLease], now_ms: u64) -> usize {
    let mut reclaimed = 0usize;
    for lease in leases.iter_mut() {
        if lease.owner.is_some() && now_ms >= lease.heartbeat_expires_ms {
            lease.owner = None;
            reclaimed += 1;
        }
    }
    reclaimed
}

/// Feature 79: Speculative parallel MCTS branch winner-takes-all selector.
#[derive(Clone, Debug, PartialEq)]
pub struct SpeculativeBranchResult {
    pub branch_id: String,
    pub score: f64,
    pub verified: bool,
}

pub fn select_winning_mcts_branch(branches: &[SpeculativeBranchResult]) -> Option<&str> {
    branches
        .iter()
        .filter(|b| b.verified && b.score.is_finite())
        .max_by(|a, b| a.score.total_cmp(&b.score))
        .map(|b| b.branch_id.as_str())
}

/// Feature 80: Join-semilattice G-Counter / LWW CRDT state sync.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct SwarmStateCrdt {
    counters: BTreeMap<String, u64>,
}

impl SwarmStateCrdt {
    pub fn increment(&mut self, replica_id: &str, delta: u64) {
        let entry = self.counters.entry(replica_id.to_string()).or_insert(0);
        *entry = entry.saturating_add(delta);
    }

    pub fn join(&mut self, other: &Self) {
        for (k, &v) in &other.counters {
            let entry = self.counters.entry(k.clone()).or_insert(0);
            *entry = (*entry).max(v);
        }
    }

    pub fn total(&self) -> u64 {
        self.counters.values().sum()
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pbft_equivocation_work_stealing_and_merge_work() {
        assert_eq!(pbft_quorum_size(4), Some(3));
        assert!(has_pbft_quorum(4, 3));
        assert!(!has_pbft_quorum(4, 2));

        let mut tracker = ViewChangeTracker::default();
        assert!(!tracker.observe_vote(0, "n1", "d1"));
        assert!(tracker.observe_vote(0, "n1", "d2"));
        assert_eq!(tracker.current_view(), 1);

        let mut pool = WorkStealingPool::new(2);
        pool.push_local(0, "t1");
        pool.push_local(0, "t2");
        assert_eq!(pool.pop_or_steal(1).as_deref(), Some("t1"));

        assert_eq!(
            tripartite_merge_lines(&["a", "b"], &["a1", "b"], &["a", "b2"]),
            MergeOutcome::Clean(vec!["a1".to_string(), "b2".to_string()])
        );
        assert_eq!(
            tripartite_merge_lines(&["a"], &["x"], &["y"]),
            MergeOutcome::Conflict { line: 0 }
        );
    }

    #[test]
    fn subagent_median_kanban_mcts_and_crdt_work() {
        let mut parent = SubagentBudget {
            depth: 0,
            max_depth: 2,
            remaining_tokens: 1000,
        };
        let mut child = parent.spawn_child(400).unwrap();
        assert_eq!(parent.remaining_tokens, 600);
        let mut grandchild = child.spawn_child(200).unwrap();
        assert!(grandchild.spawn_child(50).is_err());

        let med =
            coordinate_median_aggregate(&[vec![1.0, 2.0], vec![1.2, 2.1], vec![999.0, -999.0]]);
        assert_eq!(med, vec![1.2, 2.0]);

        let mut leases = vec![KanbanLease {
            task_id: "k1".to_string(),
            owner: Some("w1".to_string()),
            heartbeat_expires_ms: 100,
        }];
        assert_eq!(reclaim_stale_kanban_locks(&mut leases, 150), 1);
        assert!(leases[0].owner.is_none());

        let branches = [
            SpeculativeBranchResult {
                branch_id: "b1".to_string(),
                score: 0.99,
                verified: false,
            },
            SpeculativeBranchResult {
                branch_id: "b2".to_string(),
                score: 0.85,
                verified: true,
            },
        ];
        let win = select_winning_mcts_branch(&branches);
        assert_eq!(win, Some("b2"));

        let mut c1 = SwarmStateCrdt::default();
        let mut c2 = SwarmStateCrdt::default();
        c1.increment("a", 3);
        c2.increment("b", 5);
        c1.join(&c2);
        assert_eq!(c1.total(), 8);
    }
}
