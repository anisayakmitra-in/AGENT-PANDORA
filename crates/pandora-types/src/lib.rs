#![forbid(unsafe_code)]

pub mod a2a;
pub mod adaptation;
pub mod artifact;
pub mod capability;
pub mod connector;
pub mod containment;
pub mod context;
pub mod curator;
pub mod decision;
pub mod distillation;
pub mod dsrs;
pub mod effect;
pub mod efficiency;
pub mod emergent;
pub mod evaluation;
pub mod events;
pub mod evolution;
pub mod execution_profile;
pub mod feature_map;
pub mod gene;
pub mod genome;
pub mod governance;
pub mod hardware;
pub mod harness;
pub mod harness_tree;
pub mod ids;
pub mod jobs;
pub mod kanban;
pub mod ladder;
pub mod lineage;
pub mod lsp;
pub mod memory;
pub mod observability;
pub mod orchestration;
pub mod package;
pub mod population;
pub mod prp;
pub mod reasoning;
pub mod rollout;
pub mod secret;
pub mod service;
pub mod session;
pub mod skill;
pub mod society;
pub mod storage_lifecycle;
pub mod subagent;
pub mod workspace_orchestration;
pub mod worktree;

pub use a2a::{
    A2aAgentCard, A2aRpcError, A2aRpcRequest, A2aRpcResponse, A2aTaskRequest, A2aTaskResponse,
    A2aTaskStatus,
};
pub use adaptation::{
    AdaptationCandidate, AdaptationContractError, AdaptationDecision, AdaptationPolicy,
    AdaptationReceipt, AdaptationRequest, AdaptationTarget,
};
pub use artifact::ArtifactRef;
pub use capability::{Capability, Operation, ToolSearchResult};
pub use connector::{ConnectorProvider, ConnectorSession, ConnectorTokenRecord, PkceChallenge};
pub use containment::{
    CONTAINMENT_EVIDENCE_VERSION, ContainmentBoundary, ContainmentBoundaryKind,
    ContainmentContractError, ContainmentControl, ContainmentEvidence, ContainmentLevel,
    ContainmentLimitation, ContainmentSnapshot, ExecutorIdentity, ExecutorWorkerClass,
};
pub use context::{
    CONTEXT_PROJECTION_VERSION, ContextAssembly, ContextCacheDisposition, ContextCacheKey,
    ContextClassification, ContextContractError, ContextEntry, ContextFragment,
    ContextFragmentManifest, ContextManifest, ContextOrigin, ContextOriginKind, ContextReceipt,
    ContextRequest, ContextSource, ContextTrust, ContextUri, VfsDirectoryEntry, VfsNodeKind,
};
pub use curator::{CuratorPassResult, CuratorStatus};
pub use decision::{
    ConvergenceChoice, DecisionCandidate, DecisionChoice, DecisionDistribution,
    DecisionDriverConfig, DecisionDriverKind, DecisionEvolutionRecord, DecisionQuestion,
    DecisionVerdict, DpoPair, DynamicVerdict, FineTuningSample, GoldenEvaluationCase,
    GoldenSuiteDefinition, GoldenTargetRef, IntentTierChoice, QuestionSchema, ToolSafetyChoice,
};
pub use distillation::{
    AdversarialBanditSummary, AssuranceReceiptSummary, ConformalTelemetrySummary,
    DistillationContractError, DistillationTelemetrySnapshot, MartingaleTelemetrySummary,
    MfgTelemetrySummary, PacBayesTelemetrySummary, SpectralTopologySummary,
    TropicalDagTelemetrySummary, WassersteinTelemetrySummary,
};
pub use dsrs::{DsrDemonstration, DsrsError, Signature, SignatureField, SignatureFieldKind};
pub use effect::{
    EffectOutcome, EffectPermit, EffectReceipt, EffectTarget, OperationRequest, RequestError,
    ResourceScope, SecretReference, Timestamp,
};
pub use efficiency::{
    EfficiencyContractError, EfficiencyObjective, EfficiencySample, EfficiencySummary,
};
pub use emergent::{EmergentDepthStack, FixedPointOmega, InjectedCode, MetaLayer};
pub use evaluation::{
    EvaluationContractError, EvaluationKind, EvaluationReceipt, EvaluationRequest,
    EvaluationResult, EvaluationStatus,
};
pub use events::{EventContext, EventPayload, EventType, RuntimeEvent};
pub use evolution::{
    ArtifactSignature, CanaryResult, EvolutionApprovalAuthority, EvolutionContractError,
    EvolutionMode, EvolutionPolicy, EvolutionPromotionApproval, EvolutionReleaseChannel,
    EvolutionRollout, EvolutionRolloutBinding, EvolutionRolloutStage, EvolutionRolloutStatus,
    EvolutionScorecard, EvolutionSource, EvolutionStageLimits, EvolutionState,
    EvolutionTransitionEvidence, HoldoutEvaluation, MAX_EVOLUTION_MEMORY_EVIDENCE_IDS,
    MAX_EVOLUTION_ROLLOUT_RETRIES, MAX_EVOLUTION_ROLLOUT_SCORECARDS,
    MAX_EVOLUTION_ROLLOUT_TRANSITIONS, MutationProposal, ParliamentApproval, ReflexionArtifact,
    ReplacementReceipt, ResearchArtifactKind, RollbackReceipt,
};
pub use execution_profile::{
    EXECUTION_PROFILE_VERSION, ExecutionProfile, ExecutionProfileBinding,
    ExecutionProfileBindingKind, ExecutionProfileContractError, ExecutionProfileDigest,
};
pub use feature_map::{FeatureEntry, FeatureMap};
pub use gene::{Gene, GeneError, GeneInput, GeneKind, GeneManifest};
pub use genome::{AgentGenome, GenomeHyperparameters, RoutingCard, RoutingCardEntry};
pub use governance::{GovernanceMode, ParliamentDecision, PolicyContext};
pub use hardware::{
    GpuBackend, GpuDevice, HostHardwareProfile, ModelFootprintEstimation, Quantization,
};
pub use harness::{
    Harness, HarnessKind, HarnessManifest, MAX_META_DOMAINS, MAX_META_HANDOFFS, MetaComposition,
};
pub use harness_tree::{
    HarnessComponent, HarnessLibraryEntry, HarnessTree, HarnessTreeDiff, HarnessTreeError,
    MAX_TREE_FILE_SIZE_BYTES, MAX_TREE_FILES_COUNT, MAX_TREE_TOTAL_SIZE_BYTES,
};
pub use ids::{
    ArtifactId, EventId, ExecutionId, FailureId, GeneId, HarnessId, IdError, JobId, JobWorkerId,
    MemoryId, OrchestrationRunId, PackageId, PermitId, PlanId, PopulationId, PrincipalId,
    ProposalId, ReceiptId, RepositoryId, RequestDigest, RoleId, RunLoopId, SessionId, SubagentId,
    TenantId, WorkspaceId,
};
pub use jobs::{JobCommand, JobContractError, JobRequest, JobStatus, MAX_JOB_ARGUMENT_BYTES};
pub use kanban::{KanbanBoard, KanbanReclaimReport, KanbanStatus, KanbanTask};
pub use ladder::{HarnessFailureMode, OptimizationLadderLevel, SafetySpineReport};
pub use lineage::{EvolutionLineage, EvolutionLineageEdge, EvolutionLineageNode};
pub use lsp::{
    LspDefinitionResult, LspDiagnostic, LspDiagnosticSeverity, LspDiagnosticsResult, LspLocation,
    LspPosition, LspRange, LspReferencesResult, LspServerKind, LspServerStatus,
    LspTypeDefinitionResult,
};
pub use memory::{
    MAX_MEMORY_SYNTHESIS_EVIDENCE, MEMORY_CONSOLIDATION_POLICY_VERSION, MemoryApproval,
    MemoryAuditAction, MemoryAuditEntry, MemoryCapsule, MemoryConflictRule,
    MemoryConsolidationBoundary, MemoryConsolidationPolicy, MemoryContractError, MemoryIntent,
    MemoryKind, MemoryOrigin, MemoryRecord, MemoryScope, MemoryTier, SessionArchiveRecord,
    SopDefinition, SopStep, StoredSop,
};
pub use observability::{
    ObservabilityContractError, ObservabilitySample, ObservabilitySnapshot, SpanView, TraceView,
};
pub use orchestration::{
    DomainAgentProfile, DomainProfileMode, ExecutionTopology, Handoff, IterationOutcome,
    LoopDecision, LoopTermination, MAX_ORCHESTRATION_HANDOFFS, MAX_ORCHESTRATION_ROLES,
    OrchestrationContractError, OrchestrationPlan, OrchestrationPlanJson, OrchestrationRole,
    RoleAssignment, RunLoopConfig, RunLoopSnapshot, RunLoopState, Usage,
};
pub use package::{
    DomainRoutingProfile, GeneExecutionMode, GenePackageContract, MAX_DOMAIN_ROUTE_HINT_BYTES,
    MAX_DOMAIN_ROUTE_HINTS, MAX_GENE_CAPABILITIES, PACKAGE_LOCK_FORMAT_VERSION,
    PackageCompatibility, PackageDependency, PackageKind, PackageLock, PackageLockError,
    PackageManifest, PackageManifestError, TrustEvidence, TrustLevel, hash_artifact,
};
pub use population::{
    CandidateDisposition, CandidateOutcome, CandidatePopulation, FailureCorpus, FailureEvidence,
    FailurePartition, GenerationReceipt, GenerationStats, LineageAttempt, LineageDirection,
    LineageLesson, LineageLimits, LineageMemory, LineageNode, LineageQuery, LineageView,
    MutationBatch, MutationLimits, MutationPrecheckReceipt, POPULATION_PROTOCOL_VERSION,
    PopulationCandidate, PopulationContractError, PopulationEvaluation, PopulationMutationRequest,
    PopulationPolicy, PopulationScope, PrecheckDisposition, PrecheckFailure,
};
pub use prp::{
    PrpDocument, PrpGateResult, PrpHierarchyLevel, PrpValidationGate, PrpValidationReport,
};
pub use reasoning::{PromptCachePolicy, PromptCacheStrategy, ReasoningEffort};
pub use rollout::{
    MAX_ROLLOUT_RECORDS, ROLLOUT_PROJECTION_VERSION, Rollout, RolloutContractError, RolloutDigest,
    RolloutEffectOutcome, RolloutEventEvidence, RolloutEvidence, RolloutRecord, RolloutRecordKind,
    RolloutScope,
};
pub use secret::{CredentialPool, CredentialPoolStatus, PoolKeyEntry, PoolStrategy};
pub use service::{
    LOCAL_SERVICE_PROTOCOL_VERSION, MAX_SERVICE_EVENT_PAGE, MAX_SERVICE_SESSION_PAGE,
    ServiceAgentResumeRequest, ServiceAgentRunRequest, ServiceAgentRunResult,
    ServiceApprovalSummary, ServiceArtifactActivation, ServiceContextAttachment,
    ServiceContractError, ServiceEngineSummary, ServiceEventPage, ServiceEventPageRequest,
    ServiceEvolutionApproval, ServiceEvolutionCanary, ServiceEvolutionCandidate,
    ServiceEvolutionEvaluation, ServiceEvolutionPreview, ServiceEvolutionSummary,
    ServiceHarnessSummary, ServiceHealth, ServiceMemoryPage, ServiceMemoryRecord,
    ServiceOrchestrationRoleSummary, ServiceOrchestrationRunSummary, ServiceProviderSummary,
    ServiceRequest, ServiceResponse, ServiceRunRequest, ServiceRunResult, ServiceRunResumeRequest,
    ServiceSessionDetail, ServiceSessionSummary, ServiceToolSummary,
};
pub use session::{Session, SessionPruneReport, StorageStats, TaskIntent, VacuumReport};
pub use skill::{SkillId, SkillManifest, SkillManifestError};
pub use society::{AgentPersona, PeerDispatchReceipt, PeerMessage, PeerMessageStatus, PeerThread};
pub use storage_lifecycle::{
    MAX_STORAGE_LIFECYCLE_PROVIDER_FIELDS, STORAGE_LIFECYCLE_POLICY_VERSION,
    StorageLifecycleAction, StorageLifecycleContractError, StorageLifecycleManifest,
    StorageLifecycleProvider,
};
pub use subagent::{
    MAX_SUBAGENT_DELEGATION_DEPTH, MAX_SUBAGENT_DURATION_SECONDS, MAX_SUBAGENT_RESULT_BYTES,
    MAX_SUBAGENT_TASK_BYTES, MAX_SUBAGENT_TOKENS, MAX_SUBAGENT_TOOL_CALLS, MAX_SUBAGENT_TURNS,
    SubagentBudgets, SubagentContractError, SubagentHarnessBinding, SubagentRequest,
    SubagentStatus, SubagentWorktreeState,
};
pub use workspace_orchestration::{
    GovernedOrchestrationPlan, OrchestrationAggregateBudget, OrchestrationBudgetAmount,
    OrchestrationRoleBudget, OrchestrationRoleReceipt, OrchestrationUsage, RepositoryBinding,
    RoleRepositoryBinding, WorkspaceOrchestrationError,
};
pub use worktree::{
    FinalizeAction, PrBranchResult, WorktreeInfo, WorktreeMergeResult, WorktreeStatus,
    WorktreeTaskContext,
};

const HEX_LOWER: &[u8; 16] = b"0123456789abcdef";

/// Encodes `bytes` as lowercase hexadecimal in a single heap allocation with zero `std::fmt` overhead.
#[inline]
pub fn encode_hex_lower(bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX_LOWER[(b >> 4) as usize]);
        out.push(HEX_LOWER[(b & 0x0f) as usize]);
    }
    // SAFETY-free: every pushed byte is guaranteed ASCII hex (`0-9`, `a-f`).
    String::from_utf8(out).unwrap_or_default()
}

/// Encodes `prefix` followed by lowercase hexadecimal `bytes` in a single allocation.
#[inline]
pub fn encode_prefixed_hex_lower(prefix: &str, bytes: &[u8]) -> String {
    let mut out = Vec::with_capacity(prefix.len() + bytes.len() * 2);
    out.extend_from_slice(prefix.as_bytes());
    for &b in bytes {
        out.push(HEX_LOWER[(b >> 4) as usize]);
        out.push(HEX_LOWER[(b & 0x0f) as usize]);
    }
    String::from_utf8(out).unwrap_or_default()
}
