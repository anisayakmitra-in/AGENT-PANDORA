//! Engine 4 — Mission Orchestration & Command Hub:
//! Apollo's Pulse (#14, 5-min staging buffer + soft-delete rollback),
//! Valkyrie Mission Agent (#15, role-specialized defensive planner),
//! HUGIN (#16, software swarm BFT quorum + B.O.P. cryptographic IFF tokens),
//! Zeus-Athena Command Hub / Z.A.C.H. (#17, read-only unified COP — zero inference),
//! and CHANAKYA (#27, role-aware dispatch + acknowledgement + feasibility challenge + STOP).

use super::governance::GovernanceEngine;
use super::paragon::ParagonEngine;
use super::resilience::ResilienceEngine;
use super::sentinel::SentinelEngine;
use super::{ModuleHealth, SanjayModuleId, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Default Apollo's Pulse staging window (5 minutes = 300 seconds).
pub const APOLLO_STAGING_WINDOW_SECS: u64 = 300;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StagedWriteStatus {
    Pending,
    Committed,
    Cancelled,
    SoftDeleted,
}

/// Apollo's Pulse (#14): staged registry write with operator cancel & soft-delete rollback.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StagedRegistryWrite {
    pub write_id: String,
    pub target_registry: String,
    pub payload_summary: String,
    pub staged_at_unix: u64,
    pub ready_at_unix: u64,
    pub status: StagedWriteStatus,
}

/// Valkyrie (#15): role-specialized sub-agent task allocation (human-supervised).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ValkyriePlan {
    pub plan_id: String,
    pub objective: String,
    pub role_assignments: BTreeMap<String, String>,
    pub requires_human_authorization: bool,
    pub created_unix: u64,
}

/// HUGIN (#16): cryptographic session IFF token for software swarm agents.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct IffToken {
    pub asset_id: String,
    pub issued_at_unix: u64,
    pub expires_at_unix: u64,
    pub signature: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IffVerification {
    FriendlyVerified,
    UnknownAsset,
    ExpiredOrMismatch,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DispatchStatus {
    Dispatched,
    Acknowledged,
    FeasibilityChallenged,
    EscalatedToZach,
}

/// CHANAKYA (#27): role-aware operator instruction with ack & feasibility challenge.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChanakyaOrder {
    pub order_id: String,
    pub target_role: String,
    pub dialect: String,
    pub instruction: String,
    pub status: DispatchStatus,
    pub challenge_reason: Option<String>,
    pub issued_unix: u64,
}

/// Zeus-Athena Command Hub / Z.A.C.H. (#17): purely read-only fused Common Operating Picture.
/// Never performs inference — strictly visualization, prioritization, and command visibility.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ZachOperatingPicture {
    pub generated_unix: u64,
    pub total_modules: usize,
    pub healthy_modules: usize,
    pub impaired_modules: usize,
    pub critical_alerts: usize,
    pub pending_apollo_writes: usize,
    pub unacknowledged_orders: usize,
    pub chanakya_stop_active: bool,
    pub offline_mesh_queue: usize,
    pub anubis_ledger_entries: usize,
    pub anubis_chain_valid: bool,
    pub dead_reckoning_lockdown: bool,
    pub pafm_active: bool,
    pub module_health: BTreeMap<SanjayModuleId, ModuleHealth>,
}

/// Consolidated Command & Orchestration engine.
#[derive(Clone, Debug)]
pub struct CommandEngine {
    iff_secret: String,
    staged_writes: BTreeMap<String, StagedRegistryWrite>,
    plans: Vec<ValkyriePlan>,
    iff_registry: BTreeMap<String, IffToken>,
    orders: BTreeMap<String, ChanakyaOrder>,
    chanakya_stop_latched: bool,
    next_seq: u64,
}

impl CommandEngine {
    pub fn new(master_seed: &str) -> Self {
        Self {
            iff_secret: sha256_hex(&[b"hugin-iff-master|", master_seed.as_bytes()]),
            staged_writes: BTreeMap::new(),
            plans: Vec::new(),
            iff_registry: BTreeMap::new(),
            orders: BTreeMap::new(),
            chanakya_stop_latched: false,
            next_seq: 1,
        }
    }

    /// Apollo's Pulse (#14): stages a write with a 5-minute (300s) cancellation window.
    pub fn stage_write(
        &mut self,
        target_registry: impl Into<String>,
        payload_summary: impl Into<String>,
        now_unix: u64,
    ) -> StagedRegistryWrite {
        let id = format!("apollo-{:06}", self.next_seq);
        self.next_seq += 1;
        let record = StagedRegistryWrite {
            write_id: id.clone(),
            target_registry: target_registry.into(),
            payload_summary: payload_summary.into(),
            staged_at_unix: now_unix,
            ready_at_unix: now_unix.saturating_add(APOLLO_STAGING_WINDOW_SECS),
            status: StagedWriteStatus::Pending,
        };
        self.staged_writes.insert(id, record.clone());
        record
    }

    /// Apollo's Pulse (#14): cancels a pending write inside the 5-minute buffer.
    pub fn cancel_staged_write(&mut self, write_id: &str) -> bool {
        if let Some(rec) = self.staged_writes.get_mut(write_id)
            && rec.status == StagedWriteStatus::Pending
        {
            rec.status = StagedWriteStatus::Cancelled;
            return true;
        }
        false
    }

    /// Apollo's Pulse (#14): commits all pending writes whose 5-minute staging window has elapsed.
    pub fn commit_mature_writes(&mut self, now_unix: u64) -> Vec<String> {
        let mut committed = Vec::new();
        for rec in self.staged_writes.values_mut() {
            if rec.status == StagedWriteStatus::Pending && now_unix >= rec.ready_at_unix {
                rec.status = StagedWriteStatus::Committed;
                committed.push(rec.write_id.clone());
            }
        }
        committed
    }

    /// Apollo's Pulse (#14): soft-deletes a committed write so rollback is always possible.
    pub fn soft_delete_write(&mut self, write_id: &str) -> bool {
        if let Some(rec) = self.staged_writes.get_mut(write_id)
            && rec.status == StagedWriteStatus::Committed
        {
            rec.status = StagedWriteStatus::SoftDeleted;
            return true;
        }
        false
    }

    /// Apollo's Pulse (#14): restores a soft-deleted write.
    pub fn restore_soft_deleted(&mut self, write_id: &str) -> bool {
        if let Some(rec) = self.staged_writes.get_mut(write_id)
            && rec.status == StagedWriteStatus::SoftDeleted
        {
            rec.status = StagedWriteStatus::Committed;
            return true;
        }
        false
    }

    pub fn pending_write_count(&self) -> usize {
        self.staged_writes
            .values()
            .filter(|w| w.status == StagedWriteStatus::Pending)
            .count()
    }

    /// Valkyrie (#15): synthesizes a human-supervised multi-agent defensive plan.
    pub fn build_valkyrie_plan(
        &mut self,
        objective: impl Into<String>,
        roles: &[(&str, &str)],
        now_unix: u64,
    ) -> ValkyriePlan {
        let plan_id = format!("valkyrie-{:06}", self.next_seq);
        self.next_seq += 1;
        let mut role_assignments = BTreeMap::new();
        for &(role, task) in roles {
            role_assignments.insert(role.to_owned(), task.to_owned());
        }
        let plan = ValkyriePlan {
            plan_id,
            objective: objective.into(),
            role_assignments,
            requires_human_authorization: true,
            created_unix: now_unix,
        };
        self.plans.push(plan.clone());
        plan
    }

    /// HUGIN (#16): issues a session-scoped cryptographic IFF token for a software swarm agent.
    pub fn issue_iff_token(
        &mut self,
        asset_id: impl Into<String>,
        now_unix: u64,
        ttl_secs: u64,
    ) -> IffToken {
        let id = asset_id.into();
        let expires = now_unix.saturating_add(ttl_secs);
        let sig = self.compute_iff_sig(&id, now_unix, expires);
        let token = IffToken {
            asset_id: id.clone(),
            issued_at_unix: now_unix,
            expires_at_unix: expires,
            signature: sig,
        };
        self.iff_registry.insert(id, token.clone());
        token
    }

    /// HUGIN (#16): verifies an IFF token against B.O.P. registry & timestamp bounds.
    pub fn verify_iff_token(&self, token: &IffToken, now_unix: u64) -> IffVerification {
        let Some(registered) = self.iff_registry.get(&token.asset_id) else {
            return IffVerification::UnknownAsset;
        };
        if now_unix > token.expires_at_unix || now_unix < token.issued_at_unix {
            return IffVerification::ExpiredOrMismatch;
        }
        let expected =
            self.compute_iff_sig(&token.asset_id, token.issued_at_unix, token.expires_at_unix);
        if registered.signature == token.signature && expected == token.signature {
            IffVerification::FriendlyVerified
        } else {
            IffVerification::ExpiredOrMismatch
        }
    }

    /// HUGIN (#16): Byzantine Fault Tolerant quorum check (`votes >= 2*f + 1` where `total = 3*f + 1`).
    pub fn bft_quorum_reached(total_nodes: usize, agreeing_votes: usize) -> bool {
        if total_nodes == 0 {
            return false;
        }
        let max_faulty = (total_nodes.saturating_sub(1)) / 3;
        agreeing_votes >= (2 * max_faulty + 1)
    }

    /// CHANAKYA (#27): dispatches a role-aware instruction to an operator/agent.
    pub fn dispatch_order(
        &mut self,
        target_role: impl Into<String>,
        dialect: impl Into<String>,
        instruction: impl Into<String>,
        now_unix: u64,
    ) -> Result<ChanakyaOrder, String> {
        if self.chanakya_stop_latched {
            return Err(
                "CHANAKYA STOP is active; dispatch halted until operator clears stop".into(),
            );
        }
        let order_id = format!("chanakya-{:06}", self.next_seq);
        self.next_seq += 1;
        let order = ChanakyaOrder {
            order_id: order_id.clone(),
            target_role: target_role.into(),
            dialect: dialect.into(),
            instruction: instruction.into(),
            status: DispatchStatus::Dispatched,
            challenge_reason: None,
            issued_unix: now_unix,
        };
        self.orders.insert(order_id, order.clone());
        Ok(order)
    }

    /// CHANAKYA (#27): records operator acknowledgement.
    pub fn acknowledge_order(&mut self, order_id: &str) -> bool {
        if let Some(order) = self.orders.get_mut(order_id) {
            order.status = DispatchStatus::Acknowledged;
            return true;
        }
        false
    }

    /// CHANAKYA (#27): operator flags infeasibility with structured reason and escalates to ZACH.
    pub fn challenge_feasibility(&mut self, order_id: &str, reason: impl Into<String>) -> bool {
        if let Some(order) = self.orders.get_mut(order_id) {
            order.status = DispatchStatus::FeasibilityChallenged;
            order.challenge_reason = Some(reason.into());
            return true;
        }
        false
    }

    /// CHANAKYA STOP: gracefully halts autonomous agent dispatch loops.
    pub fn trigger_chanakya_stop(&mut self) {
        self.chanakya_stop_latched = true;
    }

    pub fn clear_chanakya_stop(&mut self) {
        self.chanakya_stop_latched = false;
    }

    pub const fn is_chanakya_stop_active(&self) -> bool {
        self.chanakya_stop_latched
    }

    pub fn unacknowledged_order_count(&self) -> usize {
        self.orders
            .values()
            .filter(|o| o.status != DispatchStatus::Acknowledged)
            .count()
    }

    /// Zeus-Athena Command Hub / Z.A.C.H. (#17): pure read-only fusion across all 7 engines.
    #[allow(clippy::too_many_arguments)]
    pub fn fuse_zach_cop(
        health: &BTreeMap<SanjayModuleId, ModuleHealth>,
        sentinel: &SentinelEngine,
        command: &CommandEngine,
        resilience: &ResilienceEngine,
        governance: &GovernanceEngine,
        paragon: &ParagonEngine,
        offline_mesh_queue: usize,
        now_unix: u64,
    ) -> ZachOperatingPicture {
        let total = health.len();
        let healthy = health
            .values()
            .filter(|&&h| h == ModuleHealth::Healthy)
            .count();
        ZachOperatingPicture {
            generated_unix: now_unix,
            total_modules: total,
            healthy_modules: healthy,
            impaired_modules: total.saturating_sub(healthy),
            critical_alerts: sentinel.critical_alert_count(),
            pending_apollo_writes: command.pending_write_count(),
            unacknowledged_orders: command.unacknowledged_order_count(),
            chanakya_stop_active: command.is_chanakya_stop_active(),
            offline_mesh_queue,
            anubis_ledger_entries: resilience.ledger_len(),
            anubis_chain_valid: resilience.verify_ledger_chain(),
            dead_reckoning_lockdown: governance.is_dead_reckoning_lockdown(),
            pafm_active: paragon.is_pafm_active(),
            module_health: health.clone(),
        }
    }

    fn compute_iff_sig(&self, asset_id: &str, issued: u64, expires: u64) -> String {
        let issued_b = issued.to_le_bytes();
        let expires_b = expires.to_le_bytes();
        sha256_hex(&[
            self.iff_secret.as_bytes(),
            b"|",
            asset_id.as_bytes(),
            b"|",
            &issued_b,
            b"|",
            &expires_b,
        ])
    }

    pub fn plan_count(&self) -> usize {
        self.plans.len()
    }

    pub fn order_count(&self) -> usize {
        self.orders.len()
    }

    pub fn has_pending_writes(&self) -> bool {
        self.pending_write_count() > 0
    }

    pub fn has_unacknowledged_orders(&self) -> bool {
        self.unacknowledged_order_count() > 0
    }
}
