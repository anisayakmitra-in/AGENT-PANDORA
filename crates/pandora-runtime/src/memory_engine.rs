use crate::sessions::{
    MAX_MEMORY_RECALL_RECORDS, MAX_MEMORY_RECORDS_PER_SCOPE_AND_TIER, SessionError, SessionStore,
};
use pandora_types::{
    ContextClassification, MAX_MEMORY_SYNTHESIS_EVIDENCE, MemoryApproval, MemoryAuditAction,
    MemoryAuditEntry, MemoryContractError, MemoryId, MemoryIntent, MemoryKind, MemoryOrigin,
    MemoryRecord, MemoryScope, MemoryTier, PrincipalId, SessionArchiveRecord, SopDefinition,
    StoredSop, TenantId, Timestamp, WorkspaceId, hash_artifact,
};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::Mutex;

pub const MAX_SYNTHESIS_SOURCE_RECORDS: usize = MAX_MEMORY_SYNTHESIS_EVIDENCE;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MemoryError {
    NotFound,
    ApprovalRequired,
    AlreadyPromoted,
    InvalidCapacity,
    InvalidRecord,
    SecretContent,
    AlreadyExists,
    CapacityExceeded,
    Revoked,
    ScopeViolation,
    SynthesisNoEvidence,
    SynthesisStale,
    Contract(MemoryContractError),
    StoreUnavailable,
}

impl From<MemoryContractError> for MemoryError {
    fn from(error: MemoryContractError) -> Self {
        if error == MemoryContractError::SecretContent {
            Self::SecretContent
        } else {
            Self::Contract(error)
        }
    }
}

struct MemoryStore {
    l0: VecDeque<MemoryRecord>,
    l1: Vec<MemoryRecord>,
    l2: Vec<MemoryRecord>,
    l3: Vec<MemoryRecord>,
    l4: Vec<MemoryRecord>,
    sops: Vec<StoredSop>,
    archives: Vec<SessionArchiveRecord>,
    revoked: HashMap<MemoryScope, HashSet<MemoryId>>,
    audit: Vec<MemoryAuditEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemorySynthesisSnapshot {
    scope: MemoryScope,
    records: Vec<MemoryRecord>,
    digest: String,
    captured_at: Timestamp,
}

impl MemorySynthesisSnapshot {
    pub fn scope(&self) -> &MemoryScope {
        &self.scope
    }

    pub fn records(&self) -> &[MemoryRecord] {
        &self.records
    }

    pub fn digest(&self) -> &str {
        &self.digest
    }

    pub const fn captured_at(&self) -> Timestamp {
        self.captured_at
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemorySynthesisProposal {
    snapshot_digest: String,
    candidate: MemoryRecord,
    evidence_ids: Vec<MemoryId>,
}

impl MemorySynthesisProposal {
    pub fn snapshot_digest(&self) -> &str {
        &self.snapshot_digest
    }

    pub fn candidate(&self) -> &MemoryRecord {
        &self.candidate
    }

    pub fn evidence_ids(&self) -> &[MemoryId] {
        &self.evidence_ids
    }

    pub fn with_candidate_intent(mut self, intent: MemoryIntent) -> Self {
        self.candidate = self.candidate.with_intent(intent);
        self
    }
}

pub struct MemoryEngine {
    max_l0_entries: usize,
    store: Mutex<MemoryStore>,
    durable: Option<DurableMemoryBackend>,
    synthesis_gate: Mutex<()>,
}

struct DurableMemoryBackend {
    store: SessionStore,
    principal_id: PrincipalId,
}

impl MemoryEngine {
    pub fn new(max_l0_entries: usize) -> Self {
        Self {
            max_l0_entries,
            store: Mutex::new(MemoryStore {
                l0: VecDeque::new(),
                l1: Vec::new(),
                l2: Vec::new(),
                l3: Vec::new(),
                l4: Vec::new(),
                sops: Vec::new(),
                archives: Vec::new(),
                revoked: HashMap::new(),
                audit: Vec::new(),
            }),
            durable: None,
            synthesis_gate: Mutex::new(()),
        }
    }

    pub fn open(
        path: impl AsRef<Path>,
        max_l0_entries: usize,
        principal_id: PrincipalId,
    ) -> Result<Self, MemoryError> {
        if max_l0_entries == 0 {
            return Err(MemoryError::InvalidCapacity);
        }
        let mut engine = Self::new(max_l0_entries);
        engine.durable = Some(DurableMemoryBackend {
            store: SessionStore::open(path).map_err(memory_store_error)?,
            principal_id,
        });
        Ok(engine)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn remember_l0(
        &self,
        scope: MemoryScope,
        id: impl Into<String>,
        summary: impl Into<String>,
        classification: ContextClassification,
        created_at: Timestamp,
        expires_at: Option<Timestamp>,
        provenance: impl Into<String>,
    ) -> Result<MemoryRecord, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let record = MemoryRecord::new_l0(
            id,
            scope,
            summary,
            classification,
            created_at,
            expires_at,
            provenance,
        )?;
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        prune_l0(&mut store.l0, created_at);
        store.l0.push_back(record.clone());
        while store.l0.len() > self.max_l0_entries {
            store.l0.pop_front();
        }
        record_added(
            &mut store,
            &record,
            MemoryAuditAction::Added,
            created_at,
            None,
        );
        Ok(record)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn distill_l1(
        &self,
        scope: MemoryScope,
        id: impl Into<String>,
        kind: MemoryKind,
        summary: impl Into<String>,
        classification: ContextClassification,
        created_at: Timestamp,
        provenance: impl Into<String>,
    ) -> Result<MemoryRecord, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let record = MemoryRecord::new_l1(
            id,
            kind,
            scope,
            summary,
            classification,
            created_at,
            provenance,
        )?;
        if let Some(durable) = &self.durable {
            durable
                .store
                .record_memory(&durable.principal_id, &record)
                .map_err(memory_store_error)?;
            return Ok(record);
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        store.l1.push(record.clone());
        record_added(
            &mut store,
            &record,
            MemoryAuditAction::Added,
            created_at,
            None,
        );
        Ok(record)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn distill_l1_with_intent(
        &self,
        scope: MemoryScope,
        id: impl Into<String>,
        kind: MemoryKind,
        intent: MemoryIntent,
        summary: impl Into<String>,
        classification: ContextClassification,
        created_at: Timestamp,
        provenance: impl Into<String>,
    ) -> Result<MemoryRecord, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let record = MemoryRecord::new_l1(
            id,
            kind,
            scope,
            summary,
            classification,
            created_at,
            provenance,
        )?
        .with_intent(intent);
        if let Some(durable) = &self.durable {
            durable
                .store
                .record_memory(&durable.principal_id, &record)
                .map_err(memory_store_error)?;
            return Ok(record);
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        store.l1.push(record.clone());
        record_added(
            &mut store,
            &record,
            MemoryAuditAction::Added,
            created_at,
            None,
        );
        Ok(record)
    }

    pub fn promote_l2(
        &self,
        scope: &MemoryScope,
        id: &MemoryId,
        approval: Option<MemoryApproval>,
        promoted_at: Timestamp,
    ) -> Result<MemoryRecord, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let approval = approval.ok_or(MemoryError::ApprovalRequired)?;
        if let Some(durable) = &self.durable {
            return durable
                .store
                .promote_memory(&durable.principal_id, scope, id, approval, promoted_at)
                .map_err(memory_store_error);
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        if store
            .l2
            .iter()
            .any(|record| record.scope() == scope && record.id() == id)
        {
            return Err(MemoryError::AlreadyPromoted);
        }
        let candidate = store
            .l1
            .iter()
            .find(|record| {
                record.scope() == scope && record.id() == id && !is_revoked(&store.revoked, record)
            })
            .cloned()
            .ok_or(MemoryError::NotFound)?;
        let record = MemoryRecord::promote_l2(candidate, approval, promoted_at)?;
        let approval_id = record
            .approval()
            .map(|value| value.approval_id().to_owned());
        store.l2.push(record.clone());
        record_added(
            &mut store,
            &record,
            MemoryAuditAction::Promoted,
            promoted_at,
            approval_id,
        );
        Ok(record)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn remember_l3_sop(
        &self,
        scope: MemoryScope,
        id: impl Into<String>,
        summary: impl Into<String>,
        classification: ContextClassification,
        created_at: Timestamp,
        provenance: impl Into<String>,
    ) -> Result<MemoryRecord, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let record =
            MemoryRecord::new_l3_sop(id, scope, summary, classification, created_at, provenance)?;
        if let Some(durable) = &self.durable {
            durable
                .store
                .record_memory(&durable.principal_id, &record)
                .map_err(memory_store_error)?;
            return Ok(record);
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        store.l3.push(record.clone());
        record_added(
            &mut store,
            &record,
            MemoryAuditAction::Added,
            created_at,
            None,
        );
        Ok(record)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn remember_l4_archive(
        &self,
        scope: MemoryScope,
        id: impl Into<String>,
        summary: impl Into<String>,
        classification: ContextClassification,
        created_at: Timestamp,
        provenance: impl Into<String>,
    ) -> Result<MemoryRecord, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let record = MemoryRecord::new_l4_archive(
            id,
            scope,
            summary,
            classification,
            created_at,
            provenance,
        )?;
        if let Some(durable) = &self.durable {
            durable
                .store
                .record_memory(&durable.principal_id, &record)
                .map_err(memory_store_error)?;
            return Ok(record);
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        store.l4.push(record.clone());
        record_added(
            &mut store,
            &record,
            MemoryAuditAction::Added,
            created_at,
            None,
        );
        Ok(record)
    }

    pub fn store_sop(
        &self,
        tenant_id: &TenantId,
        workspace_id: &WorkspaceId,
        sop: &SopDefinition,
        timestamp: Timestamp,
    ) -> Result<StoredSop, MemoryError> {
        if let Some(durable) = &self.durable {
            return durable
                .store
                .store_sop(tenant_id, workspace_id, sop, timestamp)
                .map_err(memory_store_error);
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        if let Some(existing) = store.sops.iter_mut().find(|s| {
            s.sop.id == sop.id && &s.tenant_id == tenant_id && &s.workspace_id == workspace_id
        }) {
            existing.sop = sop.clone();
            existing.success_count += 1;
            existing.updated_at = timestamp;
            Ok(existing.clone())
        } else {
            let stored = StoredSop::new(
                sop.clone(),
                tenant_id.clone(),
                workspace_id.clone(),
                1,
                timestamp,
                timestamp,
            );
            store.sops.push(stored.clone());
            Ok(stored)
        }
    }

    pub fn load_sop(
        &self,
        tenant_id: &TenantId,
        workspace_id: &WorkspaceId,
        sop_id: &str,
    ) -> Result<Option<StoredSop>, MemoryError> {
        if let Some(durable) = &self.durable {
            return durable
                .store
                .load_sop(tenant_id, workspace_id, sop_id)
                .map_err(memory_store_error);
        }
        let store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        Ok(store
            .sops
            .iter()
            .find(|s| {
                s.sop.id == sop_id && &s.tenant_id == tenant_id && &s.workspace_id == workspace_id
            })
            .cloned())
    }

    pub fn query_sops(
        &self,
        tenant_id: &TenantId,
        workspace_id: &WorkspaceId,
        intent: Option<MemoryIntent>,
    ) -> Result<Vec<StoredSop>, MemoryError> {
        if let Some(durable) = &self.durable {
            return durable
                .store
                .list_sops_by_intent(tenant_id, workspace_id, intent)
                .map_err(memory_store_error);
        }
        let store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let mut results: Vec<StoredSop> = store
            .sops
            .iter()
            .filter(|s| {
                &s.tenant_id == tenant_id
                    && &s.workspace_id == workspace_id
                    && intent.is_none_or(|i| s.intent() == i)
            })
            .cloned()
            .collect();
        results.sort_by(|a, b| {
            b.updated_at
                .cmp(&a.updated_at)
                .then_with(|| a.sop.id.cmp(&b.sop.id))
        });
        Ok(results)
    }

    pub fn crystallize_sop(
        &self,
        tenant_id: &TenantId,
        workspace_id: &WorkspaceId,
        sop: &SopDefinition,
        timestamp: Timestamp,
    ) -> Result<StoredSop, MemoryError> {
        self.store_sop(tenant_id, workspace_id, sop, timestamp)
    }

    pub fn store_archive(&self, archive: &SessionArchiveRecord) -> Result<(), MemoryError> {
        if let Some(durable) = &self.durable {
            return durable
                .store
                .store_archive(archive)
                .map_err(memory_store_error);
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        store.archives.retain(|a| {
            !(a.archive_id == archive.archive_id
                && a.tenant_id == archive.tenant_id
                && a.workspace_id == archive.workspace_id)
        });
        store.archives.push(archive.clone());
        Ok(())
    }

    pub fn load_archive(
        &self,
        tenant_id: &TenantId,
        workspace_id: &WorkspaceId,
        archive_id: &str,
    ) -> Result<Option<SessionArchiveRecord>, MemoryError> {
        if let Some(durable) = &self.durable {
            return durable
                .store
                .load_archive(tenant_id, workspace_id, archive_id)
                .map_err(memory_store_error);
        }
        let store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        Ok(store
            .archives
            .iter()
            .find(|a| {
                a.archive_id == archive_id
                    && &a.tenant_id == tenant_id
                    && &a.workspace_id == workspace_id
            })
            .cloned())
    }

    pub fn query_archives(
        &self,
        tenant_id: &TenantId,
        workspace_id: &WorkspaceId,
        limit: usize,
    ) -> Result<Vec<SessionArchiveRecord>, MemoryError> {
        if let Some(durable) = &self.durable {
            return durable
                .store
                .list_recent_archives(tenant_id, workspace_id, limit)
                .map_err(memory_store_error);
        }
        let store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let mut results: Vec<SessionArchiveRecord> = store
            .archives
            .iter()
            .filter(|a| &a.tenant_id == tenant_id && &a.workspace_id == workspace_id)
            .cloned()
            .collect();
        results.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.archive_id.cmp(&b.archive_id))
        });
        results.truncate(limit);
        Ok(results)
    }

    pub fn crystallize_archive(&self, archive: &SessionArchiveRecord) -> Result<(), MemoryError> {
        self.store_archive(archive)
    }

    pub fn recall(
        &self,
        scope: &MemoryScope,
        tier: MemoryTier,
        now: Timestamp,
    ) -> Vec<MemoryRecord> {
        self.try_recall(scope, tier, now).unwrap_or_default()
    }

    pub fn try_recall(
        &self,
        scope: &MemoryScope,
        tier: MemoryTier,
        now: Timestamp,
    ) -> Result<Vec<MemoryRecord>, MemoryError> {
        if tier != MemoryTier::L0
            && let Some(durable) = &self.durable
        {
            return durable
                .store
                .recall_memory(
                    scope.session_id(),
                    &durable.principal_id,
                    scope.tenant_id(),
                    scope.workspace_id(),
                    scope.provider(),
                    tier,
                    MAX_MEMORY_RECALL_RECORDS,
                )
                .map_err(memory_store_error);
        }
        let Ok(mut store) = self.store.lock() else {
            return Err(MemoryError::StoreUnavailable);
        };
        if tier == MemoryTier::L0 {
            prune_l0(&mut store.l0, now);
        }
        let filter_record = |record: &&MemoryRecord| {
            record.scope() == scope
                && !is_revoked(&store.revoked, record)
                && !record.is_expired(now)
        };
        Ok(match tier {
            MemoryTier::L0 => store.l0.iter().filter(filter_record).cloned().collect(),
            MemoryTier::L1 => store.l1.iter().filter(filter_record).cloned().collect(),
            MemoryTier::L2 => store.l2.iter().filter(filter_record).cloned().collect(),
            MemoryTier::L3 => store.l3.iter().filter(filter_record).cloned().collect(),
            MemoryTier::L4 => store.l4.iter().filter(filter_record).cloned().collect(),
        })
    }

    pub fn recall_by_intent(
        &self,
        scope: &MemoryScope,
        tier: MemoryTier,
        intent: MemoryIntent,
        now: Timestamp,
    ) -> Vec<MemoryRecord> {
        self.try_recall_by_intent(scope, tier, intent, now)
            .unwrap_or_default()
    }

    pub fn try_recall_by_intent(
        &self,
        scope: &MemoryScope,
        tier: MemoryTier,
        intent: MemoryIntent,
        now: Timestamp,
    ) -> Result<Vec<MemoryRecord>, MemoryError> {
        if tier != MemoryTier::L0
            && let Some(durable) = &self.durable
        {
            let records = durable
                .store
                .recall_memory_by_intent(
                    scope.session_id(),
                    &durable.principal_id,
                    scope.tenant_id(),
                    scope.workspace_id(),
                    scope.provider(),
                    tier,
                    intent,
                    MAX_MEMORY_RECALL_RECORDS,
                )
                .map_err(memory_store_error)?;
            return Ok(records
                .into_iter()
                .filter(|record| !record.is_expired(now))
                .collect());
        }
        let records = self.try_recall(scope, tier, now)?;
        Ok(records
            .into_iter()
            .filter(|record| record.intent() == intent)
            .collect())
    }

    pub fn forget(
        &self,
        scope: &MemoryScope,
        id: &MemoryId,
        at: Timestamp,
    ) -> Result<(), MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let (durable_revoked, durable_already_revoked) = if let Some(durable) = &self.durable {
            match durable
                .store
                .revoke_memory(&durable.principal_id, scope, id, at)
            {
                Ok(()) => (true, false),
                Err(SessionError::MemoryNotFound) => (false, false),
                Err(SessionError::MemoryRevoked) => (false, true),
                Err(error) => return Err(memory_store_error(error)),
            }
        } else {
            (false, false)
        };
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let l0_removed = store
            .l0
            .iter()
            .any(|record| record.scope() == scope && record.id() == id);
        if l0_removed {
            mark_revoked(&mut store.revoked, scope, id);
            store.audit.push(MemoryAuditEntry::new(
                id.clone(),
                MemoryTier::L0,
                MemoryAuditAction::Revoked,
                scope.clone(),
                at,
                None,
            ));
            store
                .l0
                .retain(|record| !(record.scope() == scope && record.id() == id));
        }
        if durable_revoked || durable_already_revoked {
            mark_revoked(&mut store.revoked, scope, id);
        }
        if durable_revoked || l0_removed {
            return Ok(());
        }
        if durable_already_revoked {
            return Err(MemoryError::Revoked);
        }
        if self.durable.is_some() {
            return Err(MemoryError::NotFound);
        }
        let tier = find_tier(&store, scope, id).ok_or(MemoryError::NotFound)?;
        mark_revoked(&mut store.revoked, scope, id);
        store.audit.push(MemoryAuditEntry::new(
            id.clone(),
            tier,
            MemoryAuditAction::Revoked,
            scope.clone(),
            at,
            None,
        ));
        if tier == MemoryTier::L0 {
            store
                .l0
                .retain(|record| !(record.scope() == scope && record.id() == id));
        }
        Ok(())
    }

    pub fn audit(&self, scope: &MemoryScope) -> Vec<MemoryAuditEntry> {
        self.try_audit(scope).unwrap_or_default()
    }

    pub fn try_audit(&self, scope: &MemoryScope) -> Result<Vec<MemoryAuditEntry>, MemoryError> {
        let store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let mut audit = store
            .audit
            .iter()
            .filter(|entry| entry.scope() == scope)
            .cloned()
            .collect::<Vec<_>>();
        drop(store);
        if let Some(durable) = &self.durable {
            audit.extend(
                durable
                    .store
                    .memory_audit(&durable.principal_id, scope)
                    .map_err(memory_store_error)?,
            );
            audit.sort_by_key(|entry| entry.at());
        }
        Ok(audit)
    }

    pub fn compact_revoked(
        &self,
        scope: &MemoryScope,
        revoked_before_or_at: Timestamp,
    ) -> Result<usize, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let Some(durable) = &self.durable else {
            return Ok(0);
        };
        durable
            .store
            .compact_revoked_memory(&durable.principal_id, scope, revoked_before_or_at)
            .map_err(memory_store_error)
    }

    pub fn preview_compact_revoked(
        &self,
        scope: &MemoryScope,
        revoked_before_or_at: Timestamp,
    ) -> Result<usize, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        let Some(durable) = &self.durable else {
            return Ok(0);
        };
        durable
            .store
            .count_compactable_memory(&durable.principal_id, scope, revoked_before_or_at)
            .map_err(memory_store_error)
    }

    pub fn synthesis_snapshot(
        &self,
        scope: &MemoryScope,
        now: Timestamp,
    ) -> Result<MemorySynthesisSnapshot, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        self.synthesis_snapshot_unlocked(scope, now)
    }

    pub fn propose_synthesis(
        &self,
        snapshot: &MemorySynthesisSnapshot,
        id: impl Into<String>,
        kind: MemoryKind,
        summary: impl Into<String>,
        classification: ContextClassification,
        created_at: Timestamp,
    ) -> Result<MemorySynthesisProposal, MemoryError> {
        if snapshot.records.is_empty() {
            return Err(MemoryError::SynthesisNoEvidence);
        }
        let evidence_ids = snapshot
            .records
            .iter()
            .map(|record| record.id().clone())
            .collect::<Vec<_>>();
        let candidate = MemoryRecord::new_synthesized_l1(
            id,
            kind,
            snapshot.scope.clone(),
            summary,
            classification,
            created_at,
            format!("synthesis:{}", snapshot.digest),
            evidence_ids.clone(),
        )?;
        Ok(MemorySynthesisProposal {
            snapshot_digest: snapshot.digest.clone(),
            candidate,
            evidence_ids,
        })
    }

    pub fn verify_synthesis(
        &self,
        proposal: &MemorySynthesisProposal,
        now: Timestamp,
    ) -> Result<(), MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        self.verify_synthesis_unlocked(proposal, now)
    }

    pub fn commit_synthesis(
        &self,
        proposal: &MemorySynthesisProposal,
        now: Timestamp,
    ) -> Result<MemoryRecord, MemoryError> {
        let _synthesis_guard = self
            .synthesis_gate
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        self.verify_synthesis_unlocked(proposal, now)?;
        self.record_l1_unlocked(proposal.candidate.clone())
    }

    fn synthesis_snapshot_unlocked(
        &self,
        scope: &MemoryScope,
        now: Timestamp,
    ) -> Result<MemorySynthesisSnapshot, MemoryError> {
        let mut records = self.try_recall(scope, MemoryTier::L1, now)?;
        records.retain(|record| record.classification() != ContextClassification::Sensitive);
        records.sort_by(|left, right| {
            left.id()
                .cmp(right.id())
                .then_with(|| left.created_at().cmp(&right.created_at()))
                .then_with(|| left.provenance().cmp(right.provenance()))
        });
        records.dedup_by(|left, right| left.id() == right.id());
        records.truncate(MAX_SYNTHESIS_SOURCE_RECORDS);
        let digest = synthesis_digest(scope, &records);
        Ok(MemorySynthesisSnapshot {
            scope: scope.clone(),
            records,
            digest,
            captured_at: now,
        })
    }

    fn verify_synthesis_unlocked(
        &self,
        proposal: &MemorySynthesisProposal,
        now: Timestamp,
    ) -> Result<(), MemoryError> {
        if proposal.candidate.origin() != MemoryOrigin::Synthesized
            || proposal.evidence_ids.as_slice() != proposal.candidate.evidence_ids()
        {
            return Err(MemoryError::InvalidRecord);
        }
        let snapshot = self.synthesis_snapshot_unlocked(proposal.candidate.scope(), now)?;
        if snapshot.digest != proposal.snapshot_digest || snapshot.records.is_empty() {
            return Err(MemoryError::SynthesisStale);
        }
        let current_ids = snapshot
            .records
            .iter()
            .map(|record| record.id())
            .collect::<Vec<_>>();
        let proposed_ids = proposal.evidence_ids.iter().collect::<Vec<_>>();
        if current_ids != proposed_ids {
            return Err(MemoryError::SynthesisStale);
        }
        Ok(())
    }

    fn record_l1_unlocked(&self, record: MemoryRecord) -> Result<MemoryRecord, MemoryError> {
        if record.tier() != MemoryTier::L1 || record.origin() != MemoryOrigin::Synthesized {
            return Err(MemoryError::InvalidRecord);
        }
        if let Some(durable) = &self.durable {
            durable
                .store
                .record_memory(&durable.principal_id, &record)
                .map_err(memory_store_error)?;
            return Ok(record);
        }
        let mut store = self
            .store
            .lock()
            .map_err(|_| MemoryError::StoreUnavailable)?;
        if store
            .l1
            .iter()
            .any(|existing| existing.scope() == record.scope() && existing.id() == record.id())
        {
            return Err(MemoryError::AlreadyExists);
        }
        let scope_count = store
            .l1
            .iter()
            .filter(|existing| existing.scope() == record.scope())
            .count();
        if scope_count >= MAX_MEMORY_RECORDS_PER_SCOPE_AND_TIER {
            return Err(MemoryError::CapacityExceeded);
        }
        store.l1.push(record.clone());
        record_added(
            &mut store,
            &record,
            MemoryAuditAction::Added,
            record.created_at(),
            None,
        );
        Ok(record)
    }
}

fn synthesis_digest(scope: &MemoryScope, records: &[MemoryRecord]) -> String {
    let mut material = format!(
        "tenant={};workspace={};session={};provider={};",
        scope.tenant_id(),
        scope.workspace_id(),
        scope.session_id(),
        scope.provider()
    );
    for record in records {
        material.push_str(&format!(
            "id={};tier={};kind={};classification={};summary={};created={};provenance={};origin={};evidence={:?};",
            record.id(),
            record.tier().as_str(),
            record.kind().as_str(),
            record.classification().as_str(),
            record.summary(),
            record.created_at().as_unix_seconds(),
            record.provenance(),
            record.origin().as_str(),
            record.evidence_ids()
        ));
    }
    hash_artifact(material.as_bytes())
}

fn memory_store_error(error: SessionError) -> MemoryError {
    match error {
        SessionError::MemoryNotFound => MemoryError::NotFound,
        SessionError::MemoryAlreadyExists => MemoryError::AlreadyExists,
        SessionError::MemoryAlreadyPromoted => MemoryError::AlreadyPromoted,
        SessionError::MemoryCapacityExceeded | SessionError::L1EvidenceCapacityExceeded => {
            MemoryError::CapacityExceeded
        }
        SessionError::MemoryRevoked => MemoryError::Revoked,
        SessionError::ScopeViolation => MemoryError::ScopeViolation,
        SessionError::InvalidMemory | SessionError::InvalidMemoryLimit => {
            MemoryError::InvalidRecord
        }
        _ => MemoryError::StoreUnavailable,
    }
}

fn prune_l0(records: &mut VecDeque<MemoryRecord>, now: Timestamp) {
    records.retain(|record| !record.is_expired(now));
}

fn mark_revoked(
    revoked: &mut HashMap<MemoryScope, HashSet<MemoryId>>,
    scope: &MemoryScope,
    id: &MemoryId,
) {
    if let Some(ids) = revoked.get_mut(scope) {
        ids.insert(id.clone());
    } else {
        let mut ids = HashSet::new();
        ids.insert(id.clone());
        revoked.insert(scope.clone(), ids);
    }
}

fn is_revoked(revoked: &HashMap<MemoryScope, HashSet<MemoryId>>, record: &MemoryRecord) -> bool {
    if revoked.is_empty() {
        return false;
    }
    revoked
        .get(record.scope())
        .is_some_and(|ids| ids.contains(record.id()))
}

fn find_tier(store: &MemoryStore, scope: &MemoryScope, id: &MemoryId) -> Option<MemoryTier> {
    if store
        .l0
        .iter()
        .any(|record| record.scope() == scope && record.id() == id)
    {
        return Some(MemoryTier::L0);
    }
    if store
        .l1
        .iter()
        .any(|record| record.scope() == scope && record.id() == id)
    {
        return Some(MemoryTier::L1);
    }
    if store
        .l2
        .iter()
        .any(|record| record.scope() == scope && record.id() == id)
    {
        return Some(MemoryTier::L2);
    }
    if store
        .l3
        .iter()
        .any(|record| record.scope() == scope && record.id() == id)
    {
        return Some(MemoryTier::L3);
    }
    if store
        .l4
        .iter()
        .any(|record| record.scope() == scope && record.id() == id)
    {
        return Some(MemoryTier::L4);
    }
    None
}

fn record_added(
    store: &mut MemoryStore,
    record: &MemoryRecord,
    action: MemoryAuditAction,
    at: Timestamp,
    approval_id: Option<String>,
) {
    store.audit.push(MemoryAuditEntry::new(
        record.id().clone(),
        record.tier(),
        action,
        record.scope().clone(),
        at,
        approval_id,
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    use pandora_types::{PrincipalId, Session, SessionId, TenantId, WorkspaceId};

    fn scope(provider: &str) -> MemoryScope {
        MemoryScope::new(
            TenantId::new("tenant-a").unwrap(),
            WorkspaceId::new("workspace-a").unwrap(),
            SessionId::new("session-a").unwrap(),
            provider,
        )
        .unwrap()
    }

    #[test]
    fn l0_is_expiring_and_bounded() {
        let engine = MemoryEngine::new(2);
        let scope = scope("provider-a");

        engine
            .remember_l0(
                scope.clone(),
                "trace-1",
                "first",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(1),
                Some(Timestamp::from_unix_seconds(10)),
                "execution:1",
            )
            .unwrap();
        engine
            .remember_l0(
                scope.clone(),
                "trace-2",
                "second",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(2),
                Some(Timestamp::from_unix_seconds(4)),
                "execution:2",
            )
            .unwrap();
        engine
            .remember_l0(
                scope.clone(),
                "trace-3",
                "third",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(3),
                Some(Timestamp::from_unix_seconds(5)),
                "execution:3",
            )
            .unwrap();

        let records = engine.recall(&scope, MemoryTier::L0, Timestamp::from_unix_seconds(3));
        assert_eq!(records.len(), 2);
        assert_eq!(records[0].id().as_str(), "trace-2");
        assert_eq!(records[1].id().as_str(), "trace-3");

        assert!(
            engine
                .recall(&scope, MemoryTier::L0, Timestamp::from_unix_seconds(10))
                .is_empty()
        );
    }

    #[test]
    fn secret_content_is_rejected_and_l1_keeps_provenance() {
        let engine = MemoryEngine::new(2);
        let scope = scope("provider-a");

        assert_eq!(
            engine.remember_l0(
                scope.clone(),
                "secret-1",
                "token",
                ContextClassification::Secret,
                Timestamp::from_unix_seconds(1),
                None,
                "execution:1",
            ),
            Err(MemoryError::SecretContent)
        );

        let record = engine
            .distill_l1(
                scope,
                "failure-1",
                MemoryKind::Failure,
                "redacted failure summary",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(2),
                "execution:2/tool:1",
            )
            .unwrap();
        assert_eq!(record.summary(), "redacted failure summary");
        assert_eq!(record.provenance(), "execution:2/tool:1");
        assert_eq!(record.tier(), MemoryTier::L1);
    }

    #[test]
    fn recall_isolated_by_workspace_session_and_provider() {
        let engine = MemoryEngine::new(2);
        let original = scope("provider-a");
        let other_provider = scope("provider-b");
        let other_workspace = MemoryScope::new(
            TenantId::new("tenant-a").unwrap(),
            WorkspaceId::new("workspace-b").unwrap(),
            SessionId::new("session-a").unwrap(),
            "provider-a",
        )
        .unwrap();

        engine
            .distill_l1(
                original.clone(),
                "decision-1",
                MemoryKind::Decision,
                "use the verified plan",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(1),
                "execution:1",
            )
            .unwrap();

        assert_eq!(
            engine
                .recall(&original, MemoryTier::L1, Timestamp::from_unix_seconds(2))
                .len(),
            1
        );
        assert!(
            engine
                .recall(
                    &other_provider,
                    MemoryTier::L1,
                    Timestamp::from_unix_seconds(2)
                )
                .is_empty()
        );
        assert!(
            engine
                .recall(
                    &other_workspace,
                    MemoryTier::L1,
                    Timestamp::from_unix_seconds(2)
                )
                .is_empty()
        );
    }

    #[test]
    fn l2_requires_explicit_approval() {
        let engine = MemoryEngine::new(2);
        let scope = scope("provider-a");
        let candidate = engine
            .distill_l1(
                scope.clone(),
                "lesson-1",
                MemoryKind::Lesson,
                "prefer the bounded retry",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(1),
                "evaluation:1",
            )
            .unwrap();

        assert_eq!(
            engine.promote_l2(
                &scope,
                candidate.id(),
                None,
                Timestamp::from_unix_seconds(2)
            ),
            Err(MemoryError::ApprovalRequired)
        );

        let approval = MemoryApproval::new("approval-1", "operator-1").unwrap();
        let promoted = engine
            .promote_l2(
                &scope,
                candidate.id(),
                Some(approval),
                Timestamp::from_unix_seconds(2),
            )
            .unwrap();
        assert_eq!(promoted.tier(), MemoryTier::L2);
        assert_eq!(
            engine.recall(&scope, MemoryTier::L2, Timestamp::from_unix_seconds(3)),
            vec![promoted]
        );
    }

    #[test]
    fn forget_adds_a_revocation_audit_entry() {
        let engine = MemoryEngine::new(2);
        let scope = scope("provider-a");
        let record = engine
            .distill_l1(
                scope.clone(),
                "decision-1",
                MemoryKind::Decision,
                "do not reuse stale evidence",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(1),
                "execution:1",
            )
            .unwrap();

        engine
            .forget(&scope, record.id(), Timestamp::from_unix_seconds(2))
            .unwrap();
        assert!(
            engine
                .recall(&scope, MemoryTier::L1, Timestamp::from_unix_seconds(3))
                .is_empty()
        );
        assert!(
            engine
                .audit(&scope)
                .iter()
                .any(|entry| entry.action() == MemoryAuditAction::Revoked)
        );
    }

    #[test]
    fn durable_l1_and_l2_survive_reopen_with_revocation_and_audit() {
        let root = crate::test_support::new_temp_dir("pandora-durable-memory-test").unwrap();
        let path = root.join("sessions.sqlite3");
        let principal = PrincipalId::new("principal-a").unwrap();
        let scope = scope("provider-a");
        let session = Session::new(
            scope.session_id().clone(),
            principal.clone(),
            scope.tenant_id().clone(),
            scope.workspace_id().clone(),
            Timestamp::from_unix_seconds(1),
        );
        crate::sessions::SessionStore::open(&path)
            .unwrap()
            .create(&session)
            .unwrap();

        {
            let engine = MemoryEngine::open(&path, 2, principal.clone()).unwrap();
            let lesson = engine
                .distill_l1(
                    scope.clone(),
                    "lesson-1",
                    MemoryKind::Lesson,
                    "prefer verified evidence",
                    ContextClassification::Internal,
                    Timestamp::from_unix_seconds(2),
                    "evaluation:1",
                )
                .unwrap();
            engine
                .promote_l2(
                    &scope,
                    lesson.id(),
                    Some(MemoryApproval::new("approval-1", "operator-1").unwrap()),
                    Timestamp::from_unix_seconds(3),
                )
                .unwrap();
        }

        let engine = MemoryEngine::open(&path, 2, principal).unwrap();
        assert_eq!(
            engine
                .try_recall(&scope, MemoryTier::L1, Timestamp::from_unix_seconds(4))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            engine
                .try_recall(&scope, MemoryTier::L2, Timestamp::from_unix_seconds(4))
                .unwrap()
                .len(),
            1
        );

        engine
            .forget(
                &scope,
                &MemoryId::new("lesson-1").unwrap(),
                Timestamp::from_unix_seconds(5),
            )
            .unwrap();
        assert!(
            engine
                .try_recall(&scope, MemoryTier::L1, Timestamp::from_unix_seconds(6))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            engine
                .try_audit(&scope)
                .unwrap()
                .iter()
                .filter(|entry| entry.action() == MemoryAuditAction::Revoked)
                .count(),
            2
        );
        assert_eq!(
            engine
                .preview_compact_revoked(&scope, Timestamp::from_unix_seconds(5))
                .unwrap(),
            2
        );
        assert_eq!(
            engine
                .compact_revoked(&scope, Timestamp::from_unix_seconds(5))
                .unwrap(),
            2
        );
        assert_eq!(
            engine
                .preview_compact_revoked(&scope, Timestamp::from_unix_seconds(5))
                .unwrap(),
            0
        );
        assert_eq!(engine.try_audit(&scope).unwrap().len(), 4);
    }

    #[test]
    fn durable_engine_never_reloads_l0_trace_data() {
        let root = crate::test_support::new_temp_dir("pandora-ephemeral-memory-test").unwrap();
        let path = root.join("sessions.sqlite3");
        let principal = PrincipalId::new("principal-a").unwrap();
        let scope = scope("provider-a");
        let session = Session::new(
            scope.session_id().clone(),
            principal.clone(),
            scope.tenant_id().clone(),
            scope.workspace_id().clone(),
            Timestamp::from_unix_seconds(1),
        );
        crate::sessions::SessionStore::open(&path)
            .unwrap()
            .create(&session)
            .unwrap();

        {
            let engine = MemoryEngine::open(&path, 2, principal.clone()).unwrap();
            engine
                .remember_l0(
                    scope.clone(),
                    "trace-1",
                    "ephemeral trace",
                    ContextClassification::Internal,
                    Timestamp::from_unix_seconds(2),
                    Some(Timestamp::from_unix_seconds(10)),
                    "execution:1",
                )
                .unwrap();
        }

        let reopened = MemoryEngine::open(path, 2, principal).unwrap();
        assert!(
            reopened
                .try_recall(&scope, MemoryTier::L0, Timestamp::from_unix_seconds(3))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn one_forget_revokes_matching_l0_and_durable_memory() {
        let root = crate::test_support::new_temp_dir("pandora-memory-collision-test").unwrap();
        let path = root.join("sessions.sqlite3");
        let principal = PrincipalId::new("principal-a").unwrap();
        let scope = scope("provider-a");
        let session = Session::new(
            scope.session_id().clone(),
            principal.clone(),
            scope.tenant_id().clone(),
            scope.workspace_id().clone(),
            Timestamp::from_unix_seconds(1),
        );
        crate::sessions::SessionStore::open(&path)
            .unwrap()
            .create(&session)
            .unwrap();

        let engine = MemoryEngine::open(&path, 2, principal.clone()).unwrap();
        engine
            .distill_l1(
                scope.clone(),
                "shared-id",
                MemoryKind::Lesson,
                "retain verified evidence",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(2),
                "evaluation:1",
            )
            .unwrap();
        engine
            .remember_l0(
                scope.clone(),
                "shared-id",
                "ephemeral trace",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(3),
                Some(Timestamp::from_unix_seconds(10)),
                "execution:1",
            )
            .unwrap();

        engine
            .forget(
                &scope,
                &MemoryId::new("shared-id").unwrap(),
                Timestamp::from_unix_seconds(4),
            )
            .unwrap();
        assert!(
            engine
                .try_recall(&scope, MemoryTier::L0, Timestamp::from_unix_seconds(5))
                .unwrap()
                .is_empty()
        );
        assert!(
            engine
                .try_recall(&scope, MemoryTier::L1, Timestamp::from_unix_seconds(5))
                .unwrap()
                .is_empty()
        );
        assert_eq!(
            engine
                .compact_revoked(&scope, Timestamp::from_unix_seconds(4))
                .unwrap(),
            1
        );
        drop(engine);

        let reopened = MemoryEngine::open(path, 2, principal).unwrap();
        assert!(
            reopened
                .try_recall(&scope, MemoryTier::L1, Timestamp::from_unix_seconds(5))
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn synthesis_snapshot_excludes_sensitive_records_and_is_deterministic() {
        let engine = MemoryEngine::new(2);
        let scope = scope("provider-a");
        engine
            .distill_l1(
                scope.clone(),
                "decision-b",
                MemoryKind::Decision,
                "use the bounded retry",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(2),
                "execution:2",
            )
            .unwrap();
        engine
            .distill_l1(
                scope.clone(),
                "decision-a",
                MemoryKind::Decision,
                "retain the verified plan",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(1),
                "execution:1",
            )
            .unwrap();
        engine
            .distill_l1(
                scope.clone(),
                "sensitive-1",
                MemoryKind::Failure,
                "private diagnostic",
                ContextClassification::Sensitive,
                Timestamp::from_unix_seconds(3),
                "execution:3",
            )
            .unwrap();

        let snapshot = engine
            .synthesis_snapshot(&scope, Timestamp::from_unix_seconds(4))
            .unwrap();
        assert_eq!(
            snapshot
                .records()
                .iter()
                .map(|record| record.id().as_str())
                .collect::<Vec<_>>(),
            vec!["decision-a", "decision-b"]
        );
        assert_eq!(snapshot.records()[0].origin(), MemoryOrigin::Explicit);
        assert_eq!(
            snapshot.digest(),
            engine
                .synthesis_snapshot(&scope, Timestamp::from_unix_seconds(4))
                .unwrap()
                .digest()
        );
    }

    #[test]
    fn synthesis_requires_evidence_and_commits_only_to_l1() {
        let engine = MemoryEngine::new(2);
        let scope = scope("provider-a");
        let empty = engine
            .synthesis_snapshot(&scope, Timestamp::from_unix_seconds(1))
            .unwrap();
        assert_eq!(
            engine.propose_synthesis(
                &empty,
                "lesson-empty",
                MemoryKind::Lesson,
                "no evidence",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(1),
            ),
            Err(MemoryError::SynthesisNoEvidence)
        );

        engine
            .distill_l1(
                scope.clone(),
                "failure-1",
                MemoryKind::Failure,
                "bounded failure evidence",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(2),
                "execution:1",
            )
            .unwrap();
        let snapshot = engine
            .synthesis_snapshot(&scope, Timestamp::from_unix_seconds(3))
            .unwrap();
        let proposal = engine
            .propose_synthesis(
                &snapshot,
                "lesson-1",
                MemoryKind::Lesson,
                "prefer bounded recovery",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(3),
            )
            .unwrap();
        assert_eq!(proposal.candidate().origin(), MemoryOrigin::Synthesized);
        assert_eq!(
            proposal.evidence_ids(),
            &[MemoryId::new("failure-1").unwrap()]
        );
        engine
            .verify_synthesis(&proposal, Timestamp::from_unix_seconds(3))
            .unwrap();
        let committed = engine
            .commit_synthesis(&proposal, Timestamp::from_unix_seconds(3))
            .unwrap();
        assert_eq!(committed.tier(), MemoryTier::L1);
        assert_eq!(committed.origin(), MemoryOrigin::Synthesized);
        assert_eq!(
            engine
                .recall(&scope, MemoryTier::L2, Timestamp::from_unix_seconds(4))
                .len(),
            0
        );
    }

    #[test]
    fn synthesis_stales_when_evidence_changes_before_commit() {
        let engine = MemoryEngine::new(2);
        let scope = scope("provider-a");
        engine
            .distill_l1(
                scope.clone(),
                "failure-1",
                MemoryKind::Failure,
                "first failure",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(1),
                "execution:1",
            )
            .unwrap();
        let snapshot = engine
            .synthesis_snapshot(&scope, Timestamp::from_unix_seconds(2))
            .unwrap();
        let proposal = engine
            .propose_synthesis(
                &snapshot,
                "lesson-1",
                MemoryKind::Lesson,
                "recover safely",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(2),
            )
            .unwrap();
        engine
            .distill_l1(
                scope.clone(),
                "failure-2",
                MemoryKind::Failure,
                "new failure",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(3),
                "execution:2",
            )
            .unwrap();
        assert_eq!(
            engine.commit_synthesis(&proposal, Timestamp::from_unix_seconds(3)),
            Err(MemoryError::SynthesisStale)
        );
    }

    #[test]
    fn durable_synthesis_retains_origin_and_evidence_after_reopen() {
        let root = crate::test_support::new_temp_dir("pandora-durable-synthesis-test").unwrap();
        let path = root.join("sessions.sqlite3");
        let principal = PrincipalId::new("principal-a").unwrap();
        let scope = scope("provider-a");
        let session = Session::new(
            scope.session_id().clone(),
            principal.clone(),
            scope.tenant_id().clone(),
            scope.workspace_id().clone(),
            Timestamp::from_unix_seconds(1),
        );
        crate::sessions::SessionStore::open(&path)
            .unwrap()
            .create(&session)
            .unwrap();

        {
            let engine = MemoryEngine::open(&path, 2, principal.clone()).unwrap();
            engine
                .distill_l1(
                    scope.clone(),
                    "failure-1",
                    MemoryKind::Failure,
                    "persisted failure",
                    ContextClassification::Internal,
                    Timestamp::from_unix_seconds(2),
                    "execution:1",
                )
                .unwrap();
            let snapshot = engine
                .synthesis_snapshot(&scope, Timestamp::from_unix_seconds(3))
                .unwrap();
            let proposal = engine
                .propose_synthesis(
                    &snapshot,
                    "lesson-1",
                    MemoryKind::Lesson,
                    "persisted recovery",
                    ContextClassification::Internal,
                    Timestamp::from_unix_seconds(3),
                )
                .unwrap();
            engine
                .commit_synthesis(&proposal, Timestamp::from_unix_seconds(3))
                .unwrap();
        }

        let reopened = MemoryEngine::open(path, 2, principal).unwrap();
        let records = reopened
            .try_recall(&scope, MemoryTier::L1, Timestamp::from_unix_seconds(4))
            .unwrap();
        let synthesized = records
            .iter()
            .find(|record| record.id().as_str() == "lesson-1")
            .unwrap();
        assert_eq!(synthesized.origin(), MemoryOrigin::Synthesized);
        assert_eq!(
            synthesized.evidence_ids(),
            &[MemoryId::new("failure-1").unwrap()]
        );
    }

    #[test]
    fn memory_engine_recalls_by_intent_and_filters_cross_domain_noise() {
        let engine = MemoryEngine::new(8);
        let sc = scope("prov-a");

        // Coding intent: execution evidence
        engine
            .distill_l1(
                sc.clone(),
                "code-fix-1",
                MemoryKind::ExecutionEvidence,
                "fixed syntax error in parser",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(10),
                "compiler",
            )
            .unwrap();

        // Procedure intent: lesson
        engine
            .distill_l1(
                sc.clone(),
                "proc-lesson-1",
                MemoryKind::Lesson,
                "run prepush before git push",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(12),
                "ci",
            )
            .unwrap();

        // User intent / L0 trace
        engine
            .remember_l0(
                sc.clone(),
                "trace-1",
                "user approved migration plan",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(14),
                None,
                "operator",
            )
            .unwrap();

        let coding_memories = engine.recall_by_intent(
            &sc,
            MemoryTier::L1,
            MemoryIntent::Coding,
            Timestamp::from_unix_seconds(20),
        );
        assert_eq!(coding_memories.len(), 1);
        assert_eq!(coding_memories[0].id().as_str(), "code-fix-1");

        let procedure_memories = engine.recall_by_intent(
            &sc,
            MemoryTier::L1,
            MemoryIntent::Procedure,
            Timestamp::from_unix_seconds(20),
        );
        assert_eq!(procedure_memories.len(), 1);
        assert_eq!(procedure_memories[0].id().as_str(), "proc-lesson-1");

        let repo_memories = engine.recall_by_intent(
            &sc,
            MemoryTier::L1,
            MemoryIntent::Repo,
            Timestamp::from_unix_seconds(20),
        );
        assert!(repo_memories.is_empty());
    }

    #[test]
    fn durable_memory_engine_distills_and_recalls_by_intent() {
        let root = crate::test_support::new_temp_dir("pandora-durable-intent-test").unwrap();
        let path = root.join("sessions.sqlite3");
        let principal = PrincipalId::new("principal-1").unwrap();
        let session = pandora_types::Session::new(
            SessionId::new("session-1").unwrap(),
            principal.clone(),
            TenantId::new("tenant-1").unwrap(),
            WorkspaceId::new("workspace-1").unwrap(),
            Timestamp::from_unix_seconds(1),
        );
        let store = SessionStore::open(&path).unwrap();
        store.create(&session).unwrap();
        drop(store);

        let engine = MemoryEngine::open(&path, 32, principal).unwrap();
        let scope = MemoryScope::new(
            session.tenant_id().clone(),
            session.workspace_id().clone(),
            session.id().clone(),
            "provider-1",
        )
        .unwrap();

        engine
            .distill_l1_with_intent(
                scope.clone(),
                "durable-code-1",
                MemoryKind::ExecutionEvidence,
                MemoryIntent::Coding,
                "fixed cargo check",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(5),
                "compiler",
            )
            .unwrap();

        engine
            .distill_l1_with_intent(
                scope.clone(),
                "durable-proc-1",
                MemoryKind::Lesson,
                MemoryIntent::Procedure,
                "run all quality gates",
                ContextClassification::Internal,
                Timestamp::from_unix_seconds(6),
                "review",
            )
            .unwrap();

        let coding_memories = engine
            .try_recall_by_intent(
                &scope,
                MemoryTier::L1,
                MemoryIntent::Coding,
                Timestamp::from_unix_seconds(10),
            )
            .unwrap();
        assert_eq!(coding_memories.len(), 1);
        assert_eq!(coding_memories[0].id().as_str(), "durable-code-1");
        assert_eq!(coding_memories[0].intent(), MemoryIntent::Coding);

        let proc_memories = engine
            .try_recall_by_intent(
                &scope,
                MemoryTier::L1,
                MemoryIntent::Procedure,
                Timestamp::from_unix_seconds(10),
            )
            .unwrap();
        assert_eq!(proc_memories.len(), 1);
        assert_eq!(proc_memories[0].id().as_str(), "durable-proc-1");
        assert_eq!(proc_memories[0].intent(), MemoryIntent::Procedure);

        let repo_memories = engine
            .try_recall_by_intent(
                &scope,
                MemoryTier::L1,
                MemoryIntent::Repo,
                Timestamp::from_unix_seconds(10),
            )
            .unwrap();
        assert!(repo_memories.is_empty());

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn memory_synthesis_proposal_with_candidate_intent_updates_intent() {
        let engine = MemoryEngine::new(64);
        let scope = scope("provider-a");
        let now = Timestamp::from_unix_seconds(1);
        engine
            .distill_l1(
                scope.clone(),
                "ev-1",
                MemoryKind::ExecutionEvidence,
                "evidence 1",
                ContextClassification::Internal,
                now,
                "trace:1",
            )
            .unwrap();
        let snapshot = engine.synthesis_snapshot(&scope, now).unwrap();
        let proposal = engine
            .propose_synthesis(
                &snapshot,
                "synth-1",
                MemoryKind::Lesson,
                "synthesized lesson",
                ContextClassification::Internal,
                now,
            )
            .unwrap()
            .with_candidate_intent(MemoryIntent::Procedure);

        assert_eq!(proposal.candidate().intent(), MemoryIntent::Procedure);
        assert_eq!(
            proposal.candidate().explicit_intent(),
            Some(MemoryIntent::Procedure)
        );
    }

    #[test]
    fn in_memory_l3_l4_recall_revocation_and_sorting() {
        let engine = MemoryEngine::new(64);
        let scope = scope("provider-a");
        let now = Timestamp::from_unix_seconds(10);

        // Remember L3 SOP and L4 Archive
        let l3 = engine
            .remember_l3_sop(
                scope.clone(),
                "l3-rec-1",
                "Workflow step",
                ContextClassification::Internal,
                now,
                "prov-l3",
            )
            .unwrap();
        assert_eq!(l3.tier(), MemoryTier::L3);

        let l4 = engine
            .remember_l4_archive(
                scope.clone(),
                "l4-rec-1",
                "Archive receipt",
                ContextClassification::Internal,
                now,
                "prov-l4",
            )
            .unwrap();
        assert_eq!(l4.tier(), MemoryTier::L4);

        // Verify recall
        let recalled_l3 = engine.recall(&scope, MemoryTier::L3, now);
        assert_eq!(recalled_l3.len(), 1);
        assert_eq!(recalled_l3[0].id().as_str(), "l3-rec-1");

        let recalled_l4 = engine.recall(&scope, MemoryTier::L4, now);
        assert_eq!(recalled_l4.len(), 1);
        assert_eq!(recalled_l4[0].id().as_str(), "l4-rec-1");

        // Revoke L3 record via forget
        engine
            .forget(&scope, l3.id(), Timestamp::from_unix_seconds(12))
            .unwrap();
        let recalled_after_forget =
            engine.recall(&scope, MemoryTier::L3, Timestamp::from_unix_seconds(15));
        assert!(recalled_after_forget.is_empty());

        // Revoke L4 record via forget
        engine
            .forget(&scope, l4.id(), Timestamp::from_unix_seconds(13))
            .unwrap();
        let recalled_after_forget_l4 =
            engine.recall(&scope, MemoryTier::L4, Timestamp::from_unix_seconds(15));
        assert!(recalled_after_forget_l4.is_empty());

        // Audit entries verify revocations
        let audit = engine.audit(&scope);
        assert!(audit.iter().any(|e| e.memory_id().as_str() == "l3-rec-1"
            && e.action() == MemoryAuditAction::Revoked
            && e.tier() == MemoryTier::L3));
        assert!(audit.iter().any(|e| e.memory_id().as_str() == "l4-rec-1"
            && e.action() == MemoryAuditAction::Revoked
            && e.tier() == MemoryTier::L4));
    }
}
