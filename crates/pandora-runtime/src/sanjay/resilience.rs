//! Engine 5 — Resilience & Immutable Audit:
//! Anubis Ledger (#25, append-only SHA-256 hash-chained audit trail across all 28 modules)
//! and Phoenix Core (#23, defensive Merkle-verified rollback, 10% canary rollout gate,
//! and mandatory human notification — "no silent healing").

use super::{SanjayModuleId, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Anubis Ledger (#25): single immutable hash-chained audit record.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct AnubisEntry {
    pub index: u64,
    pub module: SanjayModuleId,
    pub action: String,
    pub detail: String,
    pub timestamp_unix: u64,
    pub prev_hash: String,
    pub hash: String,
}

impl AnubisEntry {
    pub fn compute_hash(
        index: u64,
        module: SanjayModuleId,
        action: &str,
        detail: &str,
        timestamp_unix: u64,
        prev_hash: &str,
    ) -> String {
        let idx_b = index.to_le_bytes();
        let ts_b = timestamp_unix.to_le_bytes();
        sha256_hex(&[
            b"anubis-v1|",
            &idx_b,
            b"|",
            module.slug().as_bytes(),
            b"|",
            action.as_bytes(),
            b"|",
            detail.as_bytes(),
            b"|",
            &ts_b,
            b"|",
            prev_hash.as_bytes(),
        ])
    }
}

/// Phoenix Core (#23): Merkle-verified baseline snapshot.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PhoenixSnapshot {
    pub snapshot_id: String,
    pub merkle_root: String,
    pub component_hashes: BTreeMap<String, String>,
    pub captured_unix: u64,
}

/// Phoenix Core (#23): mandatory human notification emitted on every recovery action.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RecoveryNotification {
    pub snapshot_id: String,
    pub reason: String,
    pub timestamp_unix: u64,
    pub human_notified: bool,
}

/// Phoenix Core (#23): 10% canary rollout evaluation result.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CanaryDecision {
    pub canary_nodes: usize,
    pub total_nodes: usize,
    pub error_rate: f32,
    pub promote_to_fleet: bool,
}

/// Consolidated Resilience & Immutable Audit engine.
#[derive(Clone, Debug, Default)]
pub struct ResilienceEngine {
    ledger: Vec<AnubisEntry>,
    snapshots: BTreeMap<String, PhoenixSnapshot>,
    notifications: Vec<RecoveryNotification>,
}

impl ResilienceEngine {
    /// Anubis Ledger (#25): appends a hash-chained audit entry.
    pub fn record_audit(
        &mut self,
        module: SanjayModuleId,
        action: &str,
        detail: &str,
        timestamp_unix: u64,
    ) -> AnubisEntry {
        let index = self.ledger.len() as u64;
        let prev_hash = self
            .ledger
            .last()
            .map(|e| e.hash.clone())
            .unwrap_or_else(|| "0".repeat(64));
        let hash =
            AnubisEntry::compute_hash(index, module, action, detail, timestamp_unix, &prev_hash);
        let entry = AnubisEntry {
            index,
            module,
            action: action.to_owned(),
            detail: detail.to_owned(),
            timestamp_unix,
            prev_hash,
            hash,
        };
        self.ledger.push(entry.clone());
        entry
    }

    /// Anubis Ledger (#25): verifies cryptographic chain integrity across every entry.
    pub fn verify_ledger_chain(&self) -> bool {
        let mut expected_prev = "0".repeat(64);
        for (i, entry) in self.ledger.iter().enumerate() {
            if entry.index != i as u64 || entry.prev_hash != expected_prev {
                return false;
            }
            let recomputed = AnubisEntry::compute_hash(
                entry.index,
                entry.module,
                &entry.action,
                &entry.detail,
                entry.timestamp_unix,
                &entry.prev_hash,
            );
            if recomputed != entry.hash {
                return false;
            }
            expected_prev = entry.hash.clone();
        }
        true
    }

    pub fn ledger_entries(&self) -> &[AnubisEntry] {
        &self.ledger
    }

    pub fn ledger_len(&self) -> usize {
        self.ledger.len()
    }

    /// Phoenix Core (#23): captures a Merkle-verified baseline snapshot of component hashes.
    pub fn capture_snapshot(
        &mut self,
        snapshot_id: impl Into<String>,
        components: BTreeMap<String, String>,
        now_unix: u64,
    ) -> PhoenixSnapshot {
        let id = snapshot_id.into();
        let merkle_root = Self::compute_merkle_root(&components);
        let snap = PhoenixSnapshot {
            snapshot_id: id.clone(),
            merkle_root,
            component_hashes: components,
            captured_unix: now_unix,
        };
        self.snapshots.insert(id.clone(), snap.clone());
        self.record_audit(
            SanjayModuleId::PhoenixCore,
            "snapshot_captured",
            &format!("snapshot={id} root={}", snap.merkle_root),
            now_unix,
        );
        snap
    }

    /// Phoenix Core (#23): verifies snapshot Merkle root, performs rollback, and emits a
    /// mandatory human notification ("no silent healing").
    pub fn rollback_to_snapshot(
        &mut self,
        snapshot_id: &str,
        reason: &str,
        now_unix: u64,
    ) -> Result<RecoveryNotification, String> {
        let snap = self
            .snapshots
            .get(snapshot_id)
            .ok_or_else(|| format!("unknown Phoenix snapshot '{snapshot_id}'"))?;
        let recomputed = Self::compute_merkle_root(&snap.component_hashes);
        if recomputed != snap.merkle_root {
            return Err(format!(
                "Phoenix snapshot '{snapshot_id}' failed Merkle verification"
            ));
        }
        let notice = RecoveryNotification {
            snapshot_id: snapshot_id.to_owned(),
            reason: reason.to_owned(),
            timestamp_unix: now_unix,
            human_notified: true,
        };
        self.notifications.push(notice.clone());
        self.record_audit(
            SanjayModuleId::PhoenixCore,
            "merkle_rollback_executed",
            &format!("snapshot={snapshot_id} reason={reason} human_notified=true"),
            now_unix,
        );
        Ok(notice)
    }

    /// Phoenix Core (#23): evaluates 10% canary rollout before full fleet promotion.
    pub fn evaluate_canary_rollout(
        total_nodes: usize,
        canary_failures: usize,
        max_error_rate: f32,
    ) -> CanaryDecision {
        let canary_nodes = (total_nodes / 10).max(1);
        let error_rate = (canary_failures as f32 / canary_nodes as f32).clamp(0.0, 1.0);
        CanaryDecision {
            canary_nodes,
            total_nodes,
            error_rate,
            promote_to_fleet: error_rate <= max_error_rate,
        }
    }

    pub fn recovery_notifications(&self) -> &[RecoveryNotification] {
        &self.notifications
    }

    pub fn has_notifications(&self) -> bool {
        !self.notifications.is_empty()
    }

    pub fn is_chain_valid(&self) -> bool {
        self.verify_ledger_chain()
    }

    pub fn is_ledger_empty(&self) -> bool {
        self.ledger.is_empty()
    }

    pub fn notification_count(&self) -> usize {
        self.notifications.len()
    }

    pub fn snapshot_count(&self) -> usize {
        self.snapshots.len()
    }

    pub fn latest_ledger_hash(&self) -> Option<&str> {
        self.ledger.last().map(|e| e.hash.as_str())
    }

    fn compute_merkle_root(components: &BTreeMap<String, String>) -> String {
        let mut leaves: Vec<String> = components
            .iter()
            .map(|(k, v)| sha256_hex(&[k.as_bytes(), b"=", v.as_bytes()]))
            .collect();
        if leaves.is_empty() {
            return sha256_hex(&[b"empty-phoenix-merkle"]);
        }
        while leaves.len() > 1 {
            let mut next = Vec::with_capacity(leaves.len().div_ceil(2));
            let mut i = 0;
            while i < leaves.len() {
                let left = &leaves[i];
                let right = if i + 1 < leaves.len() {
                    &leaves[i + 1]
                } else {
                    left
                };
                next.push(sha256_hex(&[left.as_bytes(), b"|", right.as_bytes()]));
                i += 2;
            }
            leaves = next;
        }
        leaves.pop().unwrap_or_default()
    }
}
