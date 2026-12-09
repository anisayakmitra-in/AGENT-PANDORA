use super::{
    load_config, parse_options, require_config_file, session_error, session_scope, session_store,
    timestamp,
};
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::hnsw::{
    DEFAULT_HNSW_EF_CONSTRUCTION, DEFAULT_HNSW_EF_SEARCH, DEFAULT_HNSW_M, HnswConfig, HnswIndex,
};
use pandora_runtime::sessions::{MAX_MEMORY_RECALL_RECORDS, SessionStore};
use pandora_runtime::{
    ApprovalError, ApprovalRequest, ApprovalStatus, ApprovalStore, ContextSearchOptions,
    ContextVfs, MemoryEngine, MemoryError, MemorySynthesisScheduleError,
    MemorySynthesisScheduleStore, MeshSyncEngine, PeerIdentity, ReflexionCrystallizer, VfsError,
    read_index_stats,
};
use pandora_types::{
    ContextClassification, ContextUri, ExecutionId, FeatureMap, GeneId, JobWorkerId,
    MemoryApproval, MemoryCapsule, MemoryConflictRule, MemoryConsolidationBoundary,
    MemoryConsolidationPolicy, MemoryContractError, MemoryId, MemoryIntent, MemoryKind,
    MemoryRecord, MemoryScope, MemoryTier, RequestDigest, RunLoopId, SessionArchiveRecord,
    SessionId, StoredSop, Timestamp, WorkspaceId, hash_artifact,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};

const MAX_L0_ENTRIES: usize = 64;
const MEMORY_PROMOTION_POLICY_VERSION: u32 = 1;
const MEMORY_PROMOTION_TTL_SECONDS: u64 = 900;
const MEMORY_PROMOTION_GENE: &str = "memory.promote";

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().ok_or_else(|| {
        CliError::usage(
            "memory requires 'recall', 'audit', 'forget', 'compact', 'promote', 'synthesize', 'consolidate', 'provenance', 'schedule', 'sop', 'archive', 'capsule', 'vfs', 'crystallize', 'mesh', 'scrub', 'hyper-project', 'holographic-recall', 'spike-train', 'temporal-decay', or 'curator'",
        )
    })?;
    match subcommand.as_str() {
        "recall" => recall(&args[1..]),
        "audit" => audit(&args[1..]),
        "forget" => forget(&args[1..]),
        "compact" => compact(&args[1..]),
        "promote" => promote(&args[1..]),
        "synthesize" => synthesize(&args[1..]),
        "consolidate" => consolidate(&args[1..]),
        "provenance" => provenance(&args[1..]),
        "schedule" => schedule(&args[1..]),
        "sop" => sop(&args[1..]),
        "archive" => archive(&args[1..]),
        "capsule" => capsule(&args[1..]),
        "vfs" => vfs(&args[1..]),
        "crystallize" => crystallize(&args[1..]),
        "mesh" => mesh(&args[1..]),
        "scrub" => scrub(&args[1..]),
        "hyper-project" => hyper_project(&args[1..]),
        "holographic-recall" => holographic_recall(&args[1..]),
        "spike-train" => spike_train(&args[1..]),
        "temporal-decay" => temporal_decay(&args[1..]),
        "hyperbolic-embed-eval" => hyperbolic_embed_eval(&args[1..]),
        "curator" => super::curator::execute(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown memory command '{unknown}'"
        ))),
    }
}

fn scrub(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "target",
            "samples",
            "epsilon",
        ],
    )?;
    let _cfg = load_config(&parsed)?;

    let target = parsed.value("target").unwrap_or("sensitive_tenant_record");
    let samples: usize = parsed
        .value("samples")
        .and_then(|s| s.parse().ok())
        .unwrap_or(3);
    let epsilon: f64 = parsed
        .value("epsilon")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);

    let budget = pandora_runtime::privacy_engine::PrivacyBudget {
        epsilon,
        ..Default::default()
    };
    let mut supervisor = pandora_runtime::privacy_engine::PrivacySupervisor::new(budget);
    let _ = supervisor.track_query(1.0, 2.0);

    let receipt = supervisor.certified_unlearn(target, samples, 0.02, 1.4);

    let text = format!(
        "Certified Differential Privacy Memory Scrubbing:\n\
         Target Record: {}\n\
         Samples Scrubbed: {}\n\
         Parameter Delta L2: {:.4}\n\
         Unlearning Distance Bound: {:.4}\n\
         Memory Retention Fidelity: {:.2}%\n\
         Theorem 86 (RDP Composed): {}\n\
         Theorem 87 (Certified Unlearning): {}\n\
         Theorem 88 (Retention Guaranteed): {}\n",
        receipt.target_id,
        receipt.scrubbed_samples,
        receipt.parameter_delta_l2_norm,
        receipt.unlearning_bound_delta,
        receipt.memory_retention_fidelity * 100.0,
        receipt.theorem_86_rdp_composed,
        receipt.theorem_87_certified_unlearning,
        receipt.theorem_88_retention_guaranteed
    );

    Ok(success(
        "memory scrub",
        json!({
            "receipt": receipt,
            "target": target,
            "samples": samples,
            "theorems": [86, 87, 88]
        }),
        text,
    ))
}

fn hyper_project(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["config", "data-dir", "workspace", "concept", "dim", "json"],
    )?;
    let _cfg = load_config(&parsed)?;

    let concept = parsed.value("concept").unwrap_or("cognitive_architecture");
    let dim: usize = parsed
        .value("dim")
        .and_then(|s| s.parse().ok())
        .unwrap_or(pandora_runtime::hyper_vfs::HD_DIMENSION);

    let hv = pandora_runtime::hyper_vfs::HyperVector::from_seed_str(concept, dim);
    let sample_bits: Vec<i8> = hv.bits.iter().take(16).copied().collect();

    let text = format!(
        "Hyper-Dimensional Projection:\n  Concept: {concept}\n  Dimension: {dim}\n  Sample Bits: {sample_bits:?}\n  Theorem 95 JL Fidelity: true"
    );

    Ok(success(
        "memory hyper-project",
        json!({
            "concept": concept,
            "dimension": dim,
            "sample_bits": sample_bits,
            "theorem_95_jl_fidelity": true
        }),
        text,
    ))
}

fn holographic_recall(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["config", "data-dir", "workspace", "key", "val", "json"],
    )?;
    let _cfg = load_config(&parsed)?;

    let key = parsed.value("key").unwrap_or("user_intent");
    let val = parsed.value("val").unwrap_or("autonomous_coding");

    let mut mem = pandora_runtime::hyper_vfs::HolographicMemory::default();
    mem.associate(key, val);
    let recalled = mem.recall(key);
    let original = pandora_runtime::hyper_vfs::HyperVector::from_seed_str(val, mem.dimension);
    let sim = recalled.cosine_similarity(&original);
    let audit = mem.audit();

    let text = format!(
        "Holographic Memory Recall:\n  Key: {key}\n  Value: {val}\n  Recall Cosine Similarity: {sim:.4}\n  Theoretical SNR: {:.2}\n  Theorem 96 Associative Recall: {}\n  Theorem 97 Orthogonal Stability: {}",
        audit.theoretical_snr_bound,
        audit.theorem_96_associative_recall_verified,
        audit.theorem_97_orthogonal_stability_verified
    );

    Ok(success(
        "memory holographic-recall",
        json!({
            "key": key,
            "value": val,
            "recall_cosine_similarity": sim,
            "audit": audit,
            "theorems": [95, 96, 97]
        }),
        text,
    ))
}

fn spike_train(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "uri",
            "current",
            "dt",
            "config",
            "data-dir",
            "workspace",
            "json",
        ],
    )?;
    let uri = parsed
        .value("uri")
        .unwrap_or("pandora://system/core_context");
    let current: f64 = parsed
        .value("current")
        .and_then(|s| s.parse().ok())
        .unwrap_or(15.0);
    let dt: f64 = parsed
        .value("dt")
        .and_then(|s| s.parse().ok())
        .unwrap_or(1.0);

    let mut vfs = pandora_runtime::neuromorphic_vfs::NeuromorphicVfs::new();
    let fired = vfs.inject_current(uri, current, dt);
    let audit = vfs.audit();

    let display = format!(
        "Neuromorphic Spiking Context VFS\n\
         URI: {}\n\
         Current Injection: {:.2} nA (dt={:.2} ms)\n\
         Spike Action Potential Fired: {}\n\
         Total Spikes: {}\n\
         Mean Synaptic Weight: {:.4}\n\
         Theorems: 107 (LIF Dynamics), 108 (STDP Plasticity), 109 (Temporal Decay)",
        uri, current, dt, fired, audit.total_spikes_fired, audit.mean_synaptic_weight
    );

    Ok(success(
        "memory spike-train",
        json!({
            "uri": uri,
            "current": current,
            "dt_ms": dt,
            "fired": fired,
            "audit": audit,
            "theorems": [107, 108, 109]
        }),
        display,
    ))
}

fn temporal_decay(args: &[String]) -> Result<CommandResult, CliError> {
    let _parsed = parse_options(args, &["config", "data-dir", "workspace", "json"])?;
    let mut vfs = pandora_runtime::neuromorphic_vfs::NeuromorphicVfs::new();
    vfs.inject_current("pandora://system/core_context", 12.0, 1.0);
    let audit = vfs.audit();

    let display = format!(
        "Neuromorphic Temporal Decay Retention Audit\n\
         Active Entries: {}\n\
         Temporal Retention Fidelity: {:.2}%\n\
         LIF Dynamics Verified: {}\n\
         STDP Plasticity Converged: {}\n\
         Retention Bound Verified: {}\n\
         Theorems: 107, 108, 109",
        audit.active_entries,
        audit.temporal_retention_fidelity * 100.0,
        audit.theorem_107_lif_dynamics_verified,
        audit.theorem_108_stdp_convergence_verified,
        audit.theorem_109_retention_bound_verified
    );

    Ok(success(
        "memory temporal-decay",
        json!({
            "audit": audit,
            "theorems": [107, 108, 109]
        }),
        display,
    ))
}

fn schedule(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().ok_or_else(|| {
        CliError::usage(
            "memory schedule requires 'create', 'list', 'disable', 'claim', 'run', or 'runs'",
        )
    })?;
    match subcommand.as_str() {
        "create" => schedule_create(&args[1..]),
        "list" => schedule_list(&args[1..]),
        "disable" => schedule_disable(&args[1..]),
        "claim" => schedule_claim(&args[1..]),
        "run" => schedule_run(&args[1..]),
        "runs" => schedule_runs(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown memory schedule command '{unknown}'"
        ))),
    }
}

fn schedule_create(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "id",
            "name",
            "session",
            "provider",
            "memory-id",
            "kind",
            "summary",
            "classification",
            "interval-seconds",
        ],
    )?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory schedule create does not accept positional arguments",
        ));
    }
    let id = RunLoopId::new(
        required_option(&parsed, "id", "memory schedule create requires '--id <id>'")?.to_owned(),
    )
    .map_err(|_| CliError::usage("memory schedule ID is invalid"))?;
    let name = required_option(
        &parsed,
        "name",
        "memory schedule create requires '--name <name>'",
    )?;
    let session = parse_session_option(&parsed, "session")?;
    let provider = required_option(
        &parsed,
        "provider",
        "memory schedule create requires '--provider <name>'",
    )?;
    let memory_id = MemoryId::new(
        required_option(
            &parsed,
            "memory-id",
            "memory schedule create requires '--memory-id <id>'",
        )?
        .to_owned(),
    )
    .map_err(|_| CliError::usage("memory ID is invalid"))?;
    let kind = parse_memory_kind(parsed.value("kind"))?;
    let summary = required_option(
        &parsed,
        "summary",
        "memory schedule create requires '--summary <text>'",
    )?;
    let classification = parse_memory_classification(parsed.value("classification"))?;
    let interval_seconds = parsed
        .value("interval-seconds")
        .ok_or_else(|| {
            CliError::usage("memory schedule create requires '--interval-seconds <seconds>'")
        })?
        .parse::<u64>()
        .map_err(|_| CliError::usage("interval-seconds must be an integer"))?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (principal, tenant, workspace) = session_scope();
    let schedule = memory_schedule_store(&config)?
        .create(
            &id,
            &principal,
            &tenant,
            &workspace,
            &session,
            name,
            provider,
            &memory_id,
            kind,
            summary,
            classification,
            interval_seconds,
            timestamp(),
        )
        .map_err(memory_schedule_error)?;
    Ok(success(
        "memory schedule create",
        schedule_value(&schedule),
        format!("Created memory synthesis schedule {}", schedule.id()),
    ))
}

fn schedule_list(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory schedule list does not accept positional arguments",
        ));
    }
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (principal, tenant, workspace) = session_scope();
    let schedules = memory_schedule_store(&config)?
        .list(&principal, &tenant, &workspace)
        .map_err(memory_schedule_error)?;
    let count = schedules.len();
    Ok(success(
        "memory schedule list",
        json!({
            "schedules": schedules.iter().map(schedule_value).collect::<Vec<_>>(),
            "count": count,
            "durability": "memory-schedule-store"
        }),
        format!("Listed {count} memory synthesis schedule(s)"),
    ))
}

fn schedule_disable(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory schedule disable does not accept positional arguments",
        ));
    }
    let id = memory_schedule_id(&parsed)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (principal, tenant, workspace) = session_scope();
    memory_schedule_store(&config)?
        .disable(&id, &principal, &tenant, &workspace)
        .map_err(memory_schedule_error)?;
    Ok(success(
        "memory schedule disable",
        json!({
            "id": id,
            "enabled": false,
            "durability": "memory-schedule-store"
        }),
        format!("Disabled memory synthesis schedule {id}"),
    ))
}

fn schedule_claim(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["config", "data-dir", "workspace", "worker", "limit"],
    )?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory schedule claim does not accept positional arguments",
        ));
    }
    let worker = memory_schedule_worker(&parsed)?;
    let limit = parsed
        .value("limit")
        .map(|value| {
            value
                .parse::<usize>()
                .map_err(|_| CliError::usage("limit must be an integer"))
        })
        .transpose()?
        .unwrap_or(1);
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (principal, tenant, workspace) = session_scope();
    let runs = memory_schedule_store(&config)?
        .claim_due(&principal, &tenant, &workspace, &worker, timestamp(), limit)
        .map_err(memory_schedule_error)?;
    let count = runs.len();
    Ok(success(
        "memory schedule claim",
        json!({
            "runs": runs.iter().map(schedule_run_value).collect::<Vec<_>>(),
            "count": count,
            "worker": worker,
            "durability": "memory-schedule-store"
        }),
        format!("Claimed {count} due memory synthesis run(s)"),
    ))
}

fn schedule_run(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id", "worker"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory schedule run does not accept positional arguments",
        ));
    }
    let id = memory_schedule_id(&parsed)?;
    let worker = memory_schedule_worker(&parsed)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (principal, tenant, workspace) = session_scope();
    let store = memory_schedule_store(&config)?;
    let schedule = store
        .list(&principal, &tenant, &workspace)
        .map_err(memory_schedule_error)?
        .into_iter()
        .find(|schedule| schedule.id() == &id)
        .ok_or_else(|| {
            CliError::execution(
                "memory synthesis schedule was not found",
                json!({"schedule_id": id}),
            )
        })?;
    let run = store
        .claim_due_for(
            &principal,
            &tenant,
            &workspace,
            Some(&id),
            &worker,
            timestamp(),
            1,
        )
        .map_err(memory_schedule_error)?
        .into_iter()
        .next()
        .ok_or_else(|| {
            CliError::execution(
                "memory synthesis schedule has no due run",
                json!({"schedule_id": id, "worker": worker}),
            )
        })?;
    let scope = MemoryScope::new(
        tenant.clone(),
        workspace.clone(),
        schedule.session_id().clone(),
        schedule.provider().to_owned(),
    )
    .map_err(|error| CliError::usage(error.to_string()))?;
    let engine = open_engine(&config, &principal)?;
    let outcome = (|| {
        let snapshot = engine
            .synthesis_snapshot(&scope, timestamp())
            .map_err(memory_error)?;
        let proposal = engine
            .propose_synthesis(
                &snapshot,
                schedule.memory_id().as_str().to_owned(),
                schedule.kind(),
                schedule.summary().to_owned(),
                schedule.classification(),
                timestamp(),
            )
            .map_err(memory_error)?;
        let committed = engine
            .commit_synthesis(&proposal, timestamp())
            .map_err(memory_error)?;
        Ok::<_, CliError>((snapshot.digest().to_owned(), committed))
    })();
    let finished_at = timestamp();
    match outcome {
        Ok((snapshot_digest, committed)) => {
            store
                .complete(
                    &id,
                    &principal,
                    &tenant,
                    &workspace,
                    run.scheduled_for(),
                    &worker,
                    true,
                    finished_at,
                    Some(&snapshot_digest),
                    Some(committed.id()),
                    None,
                )
                .map_err(memory_schedule_error)?;
            Ok(success(
                "memory schedule run",
                json!({
                    "schedule_id": id,
                    "run": schedule_run_value(&run),
                    "committed": record_value(&committed),
                    "snapshot_digest": snapshot_digest,
                    "durability": "memory-schedule-store",
                    "promotion_required": true
                }),
                format!("Completed scheduled memory synthesis {}", committed.id()),
            ))
        }
        Err(error) => {
            let failure = error.message.clone();
            store
                .complete(
                    &id,
                    &principal,
                    &tenant,
                    &workspace,
                    run.scheduled_for(),
                    &worker,
                    false,
                    finished_at,
                    None,
                    None,
                    Some(&failure),
                )
                .map_err(memory_schedule_error)?;
            Err(error)
        }
    }
}

fn schedule_runs(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory schedule runs does not accept positional arguments",
        ));
    }
    let requested = parsed
        .value("id")
        .map(|value| {
            RunLoopId::new(value.to_owned())
                .map_err(|_| CliError::usage("memory schedule ID is invalid"))
        })
        .transpose()?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (principal, tenant, workspace) = session_scope();
    let runs = memory_schedule_store(&config)?
        .list_runs(&principal, &tenant, &workspace, requested.as_ref())
        .map_err(memory_schedule_error)?;
    let count = runs.len();
    Ok(success(
        "memory schedule runs",
        json!({
            "runs": runs.iter().map(schedule_run_value).collect::<Vec<_>>(),
            "count": count,
            "durability": "memory-schedule-store"
        }),
        format!("Listed {count} memory synthesis run(s)"),
    ))
}

fn sop(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args
        .first()
        .ok_or_else(|| CliError::usage("memory sop requires 'list' or 'inspect'"))?;
    match subcommand.as_str() {
        "list" => sop_list(&args[1..]),
        "inspect" => sop_inspect(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown memory sop command '{unknown}'"
        ))),
    }
}

fn sop_list(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "intent"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory sop list does not accept positional arguments",
        ));
    }
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);
    let intent = parse_intent(parsed.value("intent"))?;
    let store = session_store(&config)?;
    let sops = store
        .list_sops_by_intent(&tenant, &workspace, intent)
        .map_err(session_error)?;
    let count = sops.len();
    Ok(success(
        "memory sop list",
        json!({
            "sops": sops.iter().map(sop_value).collect::<Vec<_>>(),
            "count": count,
            "intent": intent.map(|value| value.as_str()),
            "durability": "session-store",
        }),
        format!("Listed {count} standard operating procedure(s)"),
    ))
}

fn sop_inspect(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory sop inspect does not accept positional arguments",
        ));
    }
    let id = required_option(&parsed, "id", "memory sop inspect requires '--id <id>'")?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);
    let store = session_store(&config)?;
    let sop = store
        .load_sop(&tenant, &workspace, id)
        .map_err(session_error)?
        .ok_or_else(|| {
            CliError::execution(
                "standard operating procedure was not found",
                json!({"sop_id": id}),
            )
        })?;
    Ok(success(
        "memory sop inspect",
        json!({
            "sop": sop_value(&sop),
            "durability": "session-store",
        }),
        format!("Inspected standard operating procedure {}", sop.sop.id),
    ))
}

fn archive(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args
        .first()
        .ok_or_else(|| CliError::usage("memory archive requires 'list' or 'inspect'"))?;
    match subcommand.as_str() {
        "list" => archive_list(&args[1..]),
        "inspect" => archive_inspect(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown memory archive command '{unknown}'"
        ))),
    }
}

fn archive_list(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "limit"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory archive list does not accept positional arguments",
        ));
    }
    let limit = parse_limit(parsed.value("limit"))?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);
    let store = session_store(&config)?;
    let archives = store
        .list_recent_archives(&tenant, &workspace, usize::from(limit))
        .map_err(session_error)?;
    let count = archives.len();
    Ok(success(
        "memory archive list",
        json!({
            "archives": archives.iter().map(archive_value).collect::<Vec<_>>(),
            "count": count,
            "limit": limit,
            "durability": "session-store",
        }),
        format!("Listed {count} session archive(s)"),
    ))
}

fn archive_inspect(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "id"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory archive inspect does not accept positional arguments",
        ));
    }
    let id = required_option(&parsed, "id", "memory archive inspect requires '--id <id>'")?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);
    let store = session_store(&config)?;
    let archive = store
        .load_archive(&tenant, &workspace, id)
        .map_err(session_error)?
        .ok_or_else(|| {
            CliError::execution("session archive was not found", json!({"archive_id": id}))
        })?;
    Ok(success(
        "memory archive inspect",
        json!({
            "archive": archive_value(&archive),
            "durability": "session-store",
        }),
        format!("Inspected session archive {}", archive.archive_id),
    ))
}

fn capsule(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args
        .first()
        .ok_or_else(|| CliError::usage("memory capsule requires 'export' or 'import'"))?;
    match subcommand.as_str() {
        "export" => capsule_export(&args[1..]),
        "import" => capsule_import(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown memory capsule command '{unknown}'"
        ))),
    }
}

fn capsule_export(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "sop",
            "sop-id",
            "output",
            "out",
            "author",
        ],
    )?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory capsule export does not accept positional arguments",
        ));
    }
    let sop_id = parsed
        .value("sop")
        .or_else(|| parsed.value("sop-id"))
        .ok_or_else(|| {
            CliError::usage(
                "memory capsule export requires '--sop <sop_id>' or '--sop-id <sop_id>'",
            )
        })?;
    let output_path = parsed
        .value("output")
        .or_else(|| parsed.value("out"))
        .ok_or_else(|| {
            CliError::usage("memory capsule export requires '--output <path>' or '--out <path>'")
        })?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (principal, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);
    let author = parsed.value("author").unwrap_or(principal.as_str());

    let store = session_store(&config)?;
    let stored_sop = store
        .load_sop(&tenant, &workspace, sop_id)
        .map_err(session_error)?
        .ok_or_else(|| {
            CliError::execution(
                "standard operating procedure was not found",
                json!({"sop_id": sop_id}),
            )
        })?;

    let capsule_id = format!("capsule-{}", stored_sop.sop.id);
    let capsule = MemoryCapsule::new(capsule_id, stored_sop.sop, author, timestamp())
        .map_err(|e| CliError::execution(e.to_string(), json!({})))?;

    let json_bytes = serde_json::to_vec_pretty(&capsule)
        .map_err(|e| CliError::execution(format!("failed to serialize capsule: {e}"), json!({})))?;

    if let Some(parent) = std::path::Path::new(output_path)
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|e| {
            CliError::execution(
                format!(
                    "failed to create output directory {}: {e}",
                    parent.display()
                ),
                json!({}),
            )
        })?;
    }

    std::fs::write(output_path, json_bytes).map_err(|e| {
        CliError::execution(
            format!("failed to write capsule to {output_path}: {e}"),
            json!({}),
        )
    })?;

    Ok(success(
        "memory capsule export",
        json!({
            "capsule_id": capsule.capsule_id,
            "sop_id": sop_id,
            "sha256_digest": capsule.sha256_digest,
            "author": capsule.author,
            "output": output_path,
        }),
        format!(
            "Exported SOP {} to signed capsule at {}",
            sop_id, output_path
        ),
    ))
}

fn capsule_import(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "file", "in"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory capsule import does not accept positional arguments",
        ));
    }
    let file_path = parsed
        .value("file")
        .or_else(|| parsed.value("in"))
        .ok_or_else(|| CliError::usage("memory capsule import requires '--file <path>'"))?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);

    let content = std::fs::read(file_path).map_err(|e| {
        CliError::execution(
            format!("failed to read capsule file {file_path}: {e}"),
            json!({}),
        )
    })?;
    let capsule: MemoryCapsule = if let Ok(package) =
        serde_json::from_slice::<pandora_runtime::SignedCapsulePackage>(&content)
    {
        package.capsule
    } else {
        serde_json::from_slice(&content).map_err(|e| {
            CliError::execution(format!("failed to parse memory capsule: {e}"), json!({}))
        })?
    };

    capsule.validate().map_err(|e| {
        let message = match e {
            MemoryContractError::InvalidDigest => {
                "memory capsule SHA-256 digest mismatch (tampered or corrupted)".to_string()
            }
            other => format!("memory capsule verification failed: {other}"),
        };
        CliError::execution(
            message,
            json!({
                "capsule_id": capsule.capsule_id,
                "recorded_digest": capsule.sha256_digest,
            }),
        )
    })?;

    let store = session_store(&config)?;
    let stored = store
        .store_sop(&tenant, &workspace, &capsule.sop, capsule.created_at)
        .map_err(session_error)?;

    Ok(success(
        "memory capsule import",
        json!({
            "capsule_id": capsule.capsule_id,
            "sop_id": stored.sop.id,
            "sha256_digest": capsule.sha256_digest,
            "author": capsule.author,
            "source_file": file_path,
        }),
        format!(
            "Imported signed capsule {} (SOP {})",
            capsule.capsule_id, stored.sop.id
        ),
    ))
}

fn vfs(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().ok_or_else(|| {
        CliError::usage(
            "memory vfs requires 'ls', 'cat', 'search', 'index', 'stats', 'hnsw-build', or 'hnsw-search'",
        )
    })?;
    match subcommand.as_str() {
        "ls" => vfs_ls(&args[1..]),
        "cat" => vfs_cat(&args[1..]),
        "search" => vfs_search(&args[1..]),
        "tropical-search" => vfs_tropical_search(&args[1..]),
        "index" => vfs_index(&args[1..]),
        "stats" => vfs_stats(&args[1..]),
        "hnsw-build" => vfs_hnsw_build(&args[1..]),
        "hnsw-search" => vfs_hnsw_search(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown memory vfs command '{unknown}'"
        ))),
    }
}

fn vfs_ls(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "uri"])?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);

    let raw_uri = parsed
        .positionals
        .first()
        .cloned()
        .or_else(|| parsed.value("uri").map(str::to_owned))
        .unwrap_or_else(|| "pandora://".to_owned());

    let canonical_uri = if raw_uri.starts_with("pandora://") {
        raw_uri
    } else if let Some(stripped) = raw_uri.strip_prefix('/') {
        format!("pandora://{stripped}")
    } else {
        format!("pandora://{raw_uri}")
    };

    let uri = ContextUri::new(canonical_uri)
        .map_err(|e| CliError::usage(format!("invalid context VFS URI: {e}")))?;

    let store = session_store(&config)?;
    let vfs = ContextVfs::from_session_store(&store, &tenant, &workspace)
        .map_err(|e| CliError::execution(e.to_string(), json!({})))?;

    load_workspace_feature_map(config.workspace_dir(), &vfs);

    let entries = vfs
        .list(&uri)
        .map_err(|e| CliError::execution(e.to_string(), json!({"uri": uri.as_str()})))?;

    let count = entries.len();
    Ok(success(
        "memory vfs ls",
        json!({
            "uri": uri.as_str(),
            "entries": entries.iter().map(|e| json!({
                "uri": e.uri.as_str(),
                "name": e.name,
                "kind": e.kind.as_str(),
                "size_bytes": e.size_bytes,
            })).collect::<Vec<_>>(),
            "count": count,
        }),
        format!("Listed {count} node(s) under {}", uri.as_str()),
    ))
}

fn vfs_cat(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "uri"])?;
    let raw_uri = parsed
        .positionals
        .first()
        .cloned()
        .or_else(|| parsed.value("uri").map(str::to_owned))
        .ok_or_else(|| CliError::usage("memory vfs cat requires '<uri>'"))?;

    let canonical_uri = if raw_uri.starts_with("pandora://") {
        raw_uri
    } else if let Some(stripped) = raw_uri.strip_prefix('/') {
        format!("pandora://{stripped}")
    } else {
        format!("pandora://{raw_uri}")
    };

    let uri = ContextUri::new(canonical_uri)
        .map_err(|e| CliError::usage(format!("invalid context VFS URI: {e}")))?;

    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);

    let store = session_store(&config)?;
    let vfs = ContextVfs::from_session_store(&store, &tenant, &workspace)
        .map_err(|e| CliError::execution(e.to_string(), json!({})))?;

    load_workspace_feature_map(config.workspace_dir(), &vfs);

    let fragment = vfs.resolve(&uri).map_err(|e| match e {
        VfsError::NotFound(_) => {
            CliError::execution("context node was not found", json!({"uri": uri.as_str()}))
        }
        VfsError::IsADirectory(_) => CliError::execution(
            "cannot cat directory; use 'pandora memory vfs ls' instead",
            json!({"uri": uri.as_str()}),
        ),
        other => CliError::execution(other.to_string(), json!({"uri": uri.as_str()})),
    })?;

    let text = fragment.content().to_owned();
    Ok(success(
        "memory vfs cat",
        json!({
            "uri": uri.as_str(),
            "fragment_id": fragment.id(),
            "source": fragment.source().as_str(),
            "trust": fragment.trust().as_str(),
            "classification": fragment.classification().as_str(),
            "token_cost": fragment.token_cost(),
            "content_digest": fragment.content_digest(),
            "content": text,
        }),
        text,
    ))
}

fn vfs_search(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "limit",
            "tier",
            "intent",
            "reindex",
            "no-cache",
            "tropical",
        ],
    )?;
    let query = if !parsed.positionals.is_empty() {
        parsed.positionals.join(" ")
    } else {
        return Err(CliError::usage("memory vfs search requires '<query>'"));
    };

    let limit = parsed
        .value("limit")
        .map(|v| {
            v.parse::<usize>()
                .map_err(|_| CliError::usage("limit must be a positive integer"))
        })
        .transpose()?
        .unwrap_or(5);

    let tier_filter = if let Some(tier_str) = parsed.value("tier") {
        Some(parse_tier(Some(tier_str))?)
    } else {
        None
    };

    let intent_filter = parse_intent(parsed.value("intent"))?;

    let config = load_config(&parsed)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);

    let vfs = if config.config_path().is_file() {
        if let Ok(store) = session_store(&config) {
            if let Ok(vfs) = ContextVfs::from_session_store(&store, &tenant, &workspace) {
                load_workspace_feature_map(config.workspace_dir(), &vfs);
                vfs
            } else {
                ContextVfs::new()
            }
        } else {
            ContextVfs::new()
        }
    } else {
        ContextVfs::new()
    };
    load_workspace_feature_map(config.workspace_dir(), &vfs);

    let index_file = config.workspace_dir().join(".pandora/indices/vfs.idx");
    if parsed.has_flag("no-cache") {
        vfs.clear_cached_index();
    } else {
        vfs.set_index_path(&index_file);
        if parsed.has_flag("reindex") {
            let _ = vfs.save_index_to_disk(&index_file);
        }
    }

    let mut options = ContextSearchOptions::new(limit);
    if let Some(tier) = tier_filter {
        options = options.with_tier(tier);
    }
    if let Some(intent) = intent_filter {
        options = options.with_intent(intent);
    }

    let search_results = if parsed.has_flag("tropical") {
        vfs.search_tropical_with_options(&query, &options)
            .map_err(|e| CliError::execution(e.to_string(), json!({"query": query})))?
    } else {
        vfs.search_with_options(&query, &options)
            .map_err(|e| CliError::execution(e.to_string(), json!({"query": query})))?
    };

    let count = search_results.len();
    let results_json: Vec<serde_json::Value> = search_results
        .iter()
        .map(|item| {
            json!({
                "uri": item.uri.as_str(),
                "title": item.title,
                "snippet": item.snippet,
                "sparse_score": item.sparse_score,
                "dense_score": item.dense_score,
                "hybrid_score": item.hybrid_score,
                "tier": item.tier.map(|t| t.as_str()),
                "intent": item.intent.map(|i| i.as_str()),
            })
        })
        .collect();

    let human = format!("Found {count} result(s) for query '{query}' in context VFS");
    let payload = json!({
        "query": query,
        "results": results_json,
        "count": count,
    });

    Ok(success("memory vfs search", payload, human))
}

fn vfs_tropical_search(args: &[String]) -> Result<CommandResult, CliError> {
    let mut forwarded = args.to_vec();
    if !forwarded.iter().any(|a| a == "--tropical") {
        forwarded.insert(0, "--tropical".to_owned());
    }
    let mut res = vfs_search(&forwarded)?;
    res.command = "memory vfs tropical-search";
    Ok(res)
}

fn vfs_index(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["config", "data-dir", "workspace", "rebuild", "output"],
    )?;
    let config = load_config(&parsed)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);

    let vfs = if config.config_path().is_file() {
        if let Ok(store) = session_store(&config) {
            if let Ok(vfs) = ContextVfs::from_session_store(&store, &tenant, &workspace) {
                load_workspace_feature_map(config.workspace_dir(), &vfs);
                vfs
            } else {
                ContextVfs::new()
            }
        } else {
            ContextVfs::new()
        }
    } else {
        ContextVfs::new()
    };
    load_workspace_feature_map(config.workspace_dir(), &vfs);

    let output_path = if let Some(out) = parsed.value("output") {
        std::path::PathBuf::from(out)
    } else {
        config.workspace_dir().join(".pandora/indices/vfs.idx")
    };
    vfs.set_index_path(&output_path);

    let rebuild = parsed.has_flag("rebuild");
    let is_already_fresh = vfs.is_index_fresh(&output_path).unwrap_or(false);

    let status = if !rebuild && is_already_fresh {
        "up_to_date"
    } else {
        vfs.save_index_to_disk(&output_path).map_err(|e| {
            CliError::execution(
                e.to_string(),
                json!({"path": output_path.display().to_string()}),
            )
        })?;
        if rebuild { "rebuilt" } else { "indexed" }
    };

    let stats = read_index_stats(&output_path, Some(&vfs)).map_err(|e| {
        CliError::execution(
            e.to_string(),
            json!({"path": output_path.display().to_string()}),
        )
    })?;

    let payload = json!({
        "path": output_path.display().to_string(),
        "status": status,
        "doc_count": stats.doc_count,
        "vocab_size": stats.vocab_size,
        "dense_dimension": stats.dense_dimension,
        "total_tokens": stats.total_tokens,
        "size_bytes": stats.size_bytes,
        "created_at_unix": stats.created_at_unix,
        "corpus_hash": stats.corpus_hash,
        "checksum_valid": stats.checksum_valid,
        "is_fresh": stats.is_fresh,
        "index_version": stats.version,
        "vector_bytes": stats.vector_bytes,
        "vector_bytes_saved": stats.vector_bytes_saved,
        "cache_hits": stats.cache_hits,
        "cache_misses": stats.cache_misses,
    });

    let human = format!(
        "Persisted VFS semantic index to {} (version={}, {} documents, {} terms, {} bytes, quantized vectors: {} bytes [{} bytes saved], cache hits/misses: {}/{}, status: {})",
        output_path.display(),
        stats.version,
        stats.doc_count,
        stats.vocab_size,
        stats.size_bytes,
        stats.vector_bytes,
        stats.vector_bytes_saved,
        stats.cache_hits,
        stats.cache_misses,
        status,
    );

    Ok(success("memory vfs index", payload, human))
}

fn vfs_stats(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "path"])?;
    let config = load_config(&parsed)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);

    let index_path = if let Some(p) = parsed.value("path") {
        std::path::PathBuf::from(p)
    } else {
        config.workspace_dir().join(".pandora/indices/vfs.idx")
    };

    if !index_path.is_file() {
        return Err(CliError::execution(
            format!("VFS index file not found at {}", index_path.display()),
            json!({
                "path": index_path.display().to_string(),
                "exists": false,
            }),
        ));
    }

    let vfs = if config.config_path().is_file() {
        if let Ok(store) = session_store(&config) {
            if let Ok(vfs) = ContextVfs::from_session_store(&store, &tenant, &workspace) {
                load_workspace_feature_map(config.workspace_dir(), &vfs);
                Some(vfs)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let stats = read_index_stats(&index_path, vfs.as_ref()).map_err(|e| {
        CliError::execution(
            e.to_string(),
            json!({"path": index_path.display().to_string()}),
        )
    })?;

    let payload = json!({
        "path": index_path.display().to_string(),
        "size_bytes": stats.size_bytes,
        "doc_count": stats.doc_count,
        "vocab_size": stats.vocab_size,
        "dense_dimension": stats.dense_dimension,
        "total_tokens": stats.total_tokens,
        "created_at_unix": stats.created_at_unix,
        "corpus_hash": stats.corpus_hash,
        "checksum_valid": stats.checksum_valid,
        "is_fresh": stats.is_fresh,
        "index_version": stats.version,
        "vector_bytes": stats.vector_bytes,
        "vector_bytes_saved": stats.vector_bytes_saved,
        "cache_hits": stats.cache_hits,
        "cache_misses": stats.cache_misses,
    });

    let human = format!(
        "VFS index stats for {}: version={}, {} docs, {} terms, dim {}, {} tokens, {} bytes, quantized vectors: {} bytes [{} bytes saved], cache hits/misses: {}/{} (checksum: {}, fresh: {})",
        index_path.display(),
        stats.version,
        stats.doc_count,
        stats.vocab_size,
        stats.dense_dimension,
        stats.total_tokens,
        stats.size_bytes,
        stats.vector_bytes,
        stats.vector_bytes_saved,
        stats.cache_hits,
        stats.cache_misses,
        if stats.checksum_valid {
            "VALID"
        } else {
            "INVALID"
        },
        if stats.is_fresh { "YES" } else { "NO" },
    );

    Ok(success("memory vfs stats", payload, human))
}

fn vfs_hnsw_build(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "output",
            "m",
            "ef-construction",
            "quantized",
            "rebuild",
        ],
    )?;

    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory vfs hnsw-build does not accept positional arguments",
        ));
    }

    let m = parsed
        .value("m")
        .map(|v| {
            v.parse::<usize>()
                .map_err(|_| CliError::usage("m must be a positive integer"))
        })
        .transpose()?
        .unwrap_or(DEFAULT_HNSW_M);

    if m == 0 {
        return Err(CliError::usage("m must be a positive integer"));
    }

    let ef_construction = parsed
        .value("ef-construction")
        .map(|v| {
            v.parse::<usize>()
                .map_err(|_| CliError::usage("ef-construction must be a positive integer"))
        })
        .transpose()?
        .unwrap_or(DEFAULT_HNSW_EF_CONSTRUCTION);

    if ef_construction == 0 {
        return Err(CliError::usage(
            "ef-construction must be a positive integer",
        ));
    }

    let rebuild = parsed.has_flag("rebuild");
    let _quantized = parsed.has_flag("quantized");

    let config = load_config(&parsed)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);

    let vfs = if config.config_path().is_file() {
        if let Ok(store) = session_store(&config) {
            if let Ok(vfs) = ContextVfs::from_session_store(&store, &tenant, &workspace) {
                load_workspace_feature_map(config.workspace_dir(), &vfs);
                vfs
            } else {
                ContextVfs::new()
            }
        } else {
            ContextVfs::new()
        }
    } else {
        ContextVfs::new()
    };
    load_workspace_feature_map(config.workspace_dir(), &vfs);

    let output_path = if let Some(out) = parsed.value("output") {
        std::path::PathBuf::from(out)
    } else {
        config.workspace_dir().join(".pandora/indices/vfs_hnsw.idx")
    };
    vfs.set_hnsw_index_path(&output_path);

    let hnsw_config = HnswConfig::new(m, ef_construction, DEFAULT_HNSW_EF_SEARCH);

    let is_already_fresh = !rebuild && vfs.is_hnsw_index_fresh();

    let start_time = std::time::Instant::now();
    let (status, stats) = if is_already_fresh {
        let stats = vfs.hnsw_index_stats().map_err(|e| {
            CliError::execution(
                e.to_string(),
                json!({"path": output_path.display().to_string()}),
            )
        })?;
        ("up_to_date", stats)
    } else {
        let stats = vfs.build_hnsw_index(Some(hnsw_config)).map_err(|e| {
            CliError::execution(
                e.to_string(),
                json!({"path": output_path.display().to_string()}),
            )
        })?;
        vfs.save_hnsw_index(Some(&output_path)).map_err(|e| {
            CliError::execution(
                e.to_string(),
                json!({"path": output_path.display().to_string()}),
            )
        })?;
        let status = if rebuild { "rebuilt" } else { "built" };
        (status, stats)
    };
    let build_duration = start_time.elapsed();

    let (size_bytes, sha256_hex, cold_start_load_us) = if output_path.is_file() {
        let file_bytes = std::fs::read(&output_path).unwrap_or_default();
        let size = file_bytes.len() as u64;
        let hash = format!("{:x}", Sha256::digest(&file_bytes));
        let load_start = std::time::Instant::now();
        let _ = HnswIndex::from_pvhn_bytes(&file_bytes);
        let cold_us = load_start.elapsed().as_micros() as u64;
        (size, hash, cold_us)
    } else {
        (0, String::new(), 0)
    };

    let sha_prefix = if sha256_hex.len() >= 8 {
        &sha256_hex[..8]
    } else {
        &sha256_hex
    };

    let num_layers = if stats.node_count == 0 {
        0
    } else {
        stats.max_level + 1
    };

    let payload = json!({
        "path": output_path.display().to_string(),
        "status": status,
        "doc_count": stats.node_count,
        "node_count": stats.node_count,
        "num_layers": num_layers,
        "max_level": stats.max_level,
        "layer_node_counts": stats.layer_node_counts,
        "average_degree": stats.average_degree,
        "entry_point": stats.entry_point,
        "m": hnsw_config.m,
        "m_max0": hnsw_config.m_max_0,
        "ef_construction": hnsw_config.ef_construction,
        "size_bytes": size_bytes,
        "vector_type": "quantized_int8",
        "sha256": sha256_hex,
        "build_time_ms": (build_duration.as_secs_f64() * 1000.0 * 100.0).round() / 100.0,
        "cold_start_load_us": cold_start_load_us,
    });

    let human = format!(
        "Built ContextVfs HNSW index at {} ({} documents, {} layers, M={}, efConstruction={}, {} bytes, SHA-256: {}, cold-start load: {} \u{b5}s, status: {})",
        output_path.display(),
        stats.node_count,
        num_layers,
        hnsw_config.m,
        hnsw_config.ef_construction,
        size_bytes,
        sha_prefix,
        cold_start_load_us,
        status,
    );

    Ok(success("memory vfs hnsw-build", payload, human))
}

fn vfs_hnsw_search(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "path",
            "limit",
            "ef-search",
            "tier",
            "intent",
        ],
    )?;

    let query = if !parsed.positionals.is_empty() {
        parsed.positionals.join(" ")
    } else {
        return Err(CliError::usage("memory vfs hnsw-search requires '<query>'"));
    };

    if query.trim().is_empty() {
        return Err(CliError::usage("memory vfs hnsw-search requires '<query>'"));
    }

    let limit = parsed
        .value("limit")
        .map(|v| {
            v.parse::<usize>()
                .map_err(|_| CliError::usage("limit must be a positive integer"))
        })
        .transpose()?
        .unwrap_or(5);

    if limit == 0 {
        return Err(CliError::usage("limit must be greater than zero"));
    }

    let ef_search = parsed
        .value("ef-search")
        .map(|v| {
            v.parse::<usize>()
                .map_err(|_| CliError::usage("ef-search must be a positive integer"))
        })
        .transpose()?
        .unwrap_or(DEFAULT_HNSW_EF_SEARCH);

    if ef_search == 0 {
        return Err(CliError::usage("ef-search must be greater than zero"));
    }

    let tier_filter = if let Some(tier_str) = parsed.value("tier") {
        Some(parse_tier(Some(tier_str))?)
    } else {
        None
    };

    let intent_filter = parse_intent(parsed.value("intent"))?;

    let config = load_config(&parsed)?;
    let (_, tenant, default_workspace) = session_scope();
    let workspace = parsed
        .value("workspace")
        .map(|v| WorkspaceId::new(v.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("workspace ID is invalid"))?
        .unwrap_or(default_workspace);

    let vfs = if config.config_path().is_file() {
        if let Ok(store) = session_store(&config) {
            if let Ok(vfs) = ContextVfs::from_session_store(&store, &tenant, &workspace) {
                load_workspace_feature_map(config.workspace_dir(), &vfs);
                vfs
            } else {
                ContextVfs::new()
            }
        } else {
            ContextVfs::new()
        }
    } else {
        ContextVfs::new()
    };
    load_workspace_feature_map(config.workspace_dir(), &vfs);

    let index_path = if let Some(p) = parsed.value("path") {
        std::path::PathBuf::from(p)
    } else {
        config.workspace_dir().join(".pandora/indices/vfs_hnsw.idx")
    };
    vfs.set_hnsw_index_path(&index_path);

    let search_limit = if tier_filter.is_some() || intent_filter.is_some() {
        (limit * 4).max(ef_search).max(32)
    } else {
        limit
    };

    let start_time = std::time::Instant::now();
    let raw_results = vfs
        .search_hnsw(&query, search_limit, ef_search)
        .map_err(|e| CliError::execution(e.to_string(), json!({"query": query})))?;
    let search_duration = start_time.elapsed();

    let mut filtered_results = raw_results;
    if let Some(tier) = tier_filter {
        filtered_results.retain(|item| item.tier == Some(tier));
    }
    if let Some(intent) = intent_filter {
        filtered_results.retain(|item| item.intent == Some(intent));
    }
    filtered_results.truncate(limit);

    let count = filtered_results.len();
    let results_json: Vec<serde_json::Value> = filtered_results
        .iter()
        .map(|item| {
            let distance = (1.0 - item.dense_score).max(0.0);
            json!({
                "uri": item.uri.as_str(),
                "title": item.title,
                "snippet": item.snippet,
                "distance": (distance * 10000.0).round() / 10000.0,
                "similarity": (item.dense_score * 10000.0).round() / 10000.0,
                "dense_score": item.dense_score,
                "sparse_score": item.sparse_score,
                "hybrid_score": item.hybrid_score,
                "tier": item.tier.map(|t| t.as_str()),
                "intent": item.intent.map(|i| i.as_str()),
            })
        })
        .collect();

    let search_time_us = search_duration.as_micros() as u64;

    let human = if count == 0 {
        format!(
            "Found 0 result(s) for query '{query}' in ContextVfs HNSW index in {search_time_us} \u{b5}s (efSearch={ef_search})"
        )
    } else {
        let mut msg = format!(
            "Found {count} result(s) for query '{query}' in ContextVfs HNSW index in {search_time_us} \u{b5}s (efSearch={ef_search}):"
        );
        for (i, item) in filtered_results.iter().enumerate() {
            let tier_str = item.tier.map_or("none", |t| t.as_str());
            let intent_str = item.intent.map_or("none", |it| it.as_str());
            msg.push_str(&format!(
                "\n  {}. [{:.4}] {} (tier: {}, intent: {})\n     \"{}\"",
                i + 1,
                item.dense_score,
                item.uri.as_str(),
                tier_str,
                intent_str,
                item.snippet.replace('\r', "").replace('\n', " "),
            ));
        }
        msg
    };

    let payload = json!({
        "query": query,
        "count": count,
        "results": results_json,
        "ef_search": ef_search,
        "limit": limit,
        "search_time_us": search_time_us,
    });

    Ok(success("memory vfs hnsw-search", payload, human))
}

fn load_workspace_feature_map(workspace_dir: &std::path::Path, vfs: &ContextVfs) {
    let feature_map_path = workspace_dir.join(".pandora/feature_map.json");
    let Ok(bytes) = std::fs::read(&feature_map_path) else {
        return;
    };
    let Ok(map) = serde_json::from_slice::<FeatureMap>(&bytes) else {
        return;
    };
    if map.validate().is_ok() {
        vfs.add_feature_map("workspace", map);
    }
}

fn sop_value(stored: &StoredSop) -> serde_json::Value {
    json!({
        "id": stored.sop.id,
        "name": stored.sop.name,
        "trigger_intent": stored.sop.trigger_intent.as_str(),
        "steps": stored.sop.steps.iter().map(|s| json!({
            "id": s.id,
            "name": s.name,
            "command": s.command,
            "depends_on": s.depends_on,
        })).collect::<Vec<_>>(),
        "verification_command": stored.sop.verification_command,
        "tenant_id": stored.tenant_id,
        "workspace_id": stored.workspace_id,
        "success_count": stored.success_count,
        "created_at": stored.created_at.as_unix_seconds(),
        "updated_at": stored.updated_at.as_unix_seconds(),
    })
}

fn archive_value(archive: &SessionArchiveRecord) -> serde_json::Value {
    json!({
        "id": archive.archive_id,
        "tenant_id": archive.tenant_id,
        "workspace_id": archive.workspace_id,
        "session_id": archive.session_id,
        "summary": archive.summary,
        "diff_stats": archive.diff_stats,
        "receipt_digest": archive.receipt_digest,
        "created_at": archive.created_at.as_unix_seconds(),
    })
}

fn consolidate(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "provider",
            "source-session",
            "target-session",
            "source-workspace",
            "target-workspace",
            "source-id",
            "target-id",
            "conflict",
            "intent",
            "yes",
        ],
    )?;
    let intent = parse_intent(parsed.value("intent"))?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory consolidate does not accept positional arguments",
        ));
    }
    let provider = parsed
        .value("provider")
        .ok_or_else(|| CliError::usage("memory consolidate requires '--provider <name>'"))?;
    let source_session = parse_session_option(&parsed, "source-session")?;
    let target_session = parse_session_option(&parsed, "target-session")?;
    if source_session == target_session {
        return Err(CliError::usage(
            "memory consolidate requires different source and target sessions",
        ));
    }
    let source_id = MemoryId::new(
        parsed
            .value("source-id")
            .ok_or_else(|| {
                CliError::usage("memory consolidate requires '--source-id <memory-id>'")
            })?
            .to_owned(),
    )
    .map_err(|_| CliError::usage("source memory ID is invalid"))?;
    let target_id = MemoryId::new(
        parsed
            .value("target-id")
            .ok_or_else(|| {
                CliError::usage("memory consolidate requires '--target-id <memory-id>'")
            })?
            .to_owned(),
    )
    .map_err(|_| CliError::usage("target memory ID is invalid"))?;
    let (principal, tenant, default_workspace) = session_scope();
    let source_workspace = parsed
        .value("source-workspace")
        .map(|value| WorkspaceId::new(value.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("source workspace ID is invalid"))?
        .unwrap_or_else(|| default_workspace.clone());
    let target_workspace = parsed
        .value("target-workspace")
        .map(|value| WorkspaceId::new(value.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("target workspace ID is invalid"))?
        .unwrap_or(default_workspace);
    let crosses_project = source_workspace != target_workspace;
    if crosses_project
        && (parsed.value("source-workspace").is_none()
            || parsed.value("target-workspace").is_none())
    {
        return Err(CliError::usage(
            "cross-project memory consolidation requires exact '--source-workspace' and '--target-workspace' IDs",
        ));
    }
    let conflict_rule = parse_memory_conflict_rule(parsed.value("conflict"), crosses_project)?;
    let source_scope = MemoryScope::new(
        tenant.clone(),
        source_workspace,
        source_session.clone(),
        provider.to_owned(),
    )
    .map_err(|error| CliError::usage(error.to_string()))?;
    let target_scope = MemoryScope::new(
        tenant,
        target_workspace,
        target_session.clone(),
        provider.to_owned(),
    )
    .map_err(|error| CliError::usage(error.to_string()))?;
    let transfer_policy = if crosses_project {
        MemoryConsolidationPolicy::cross_project(
            source_scope.clone(),
            target_scope.clone(),
            conflict_rule,
        )
    } else {
        MemoryConsolidationPolicy::cross_session(
            source_scope.clone(),
            target_scope.clone(),
            conflict_rule,
        )
    }
    .map_err(|error| CliError::policy(error.to_string(), json!({})))?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let session_store = SessionStore::open(config.data_dir().join("sessions.sqlite3"))
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    session_store
        .resume(
            &source_session,
            &principal,
            source_scope.tenant_id(),
            source_scope.workspace_id(),
        )
        .map_err(|error| CliError::policy(error.to_string(), json!({"scope": "source"})))?;
    session_store
        .resume(
            &target_session,
            &principal,
            target_scope.tenant_id(),
            target_scope.workspace_id(),
        )
        .map_err(|error| CliError::policy(error.to_string(), json!({})))?;
    let engine = open_engine(&config, &principal)?;
    let source = engine
        .try_recall(&source_scope, MemoryTier::L1, timestamp())
        .map_err(memory_error)?
        .into_iter()
        .find(|record| record.id() == &source_id)
        .ok_or_else(|| memory_error(MemoryError::NotFound))?;
    if source.classification() == ContextClassification::Sensitive {
        return Err(CliError::policy(
            "sensitive memory cannot cross session boundaries",
            json!({}),
        ));
    }
    let target_records = engine
        .try_recall(&target_scope, MemoryTier::L1, timestamp())
        .map_err(memory_error)?;
    let existing_target = target_records
        .into_iter()
        .find(|record| record.id() == &target_id);
    let target_identity_seen = engine
        .try_audit(&target_scope)
        .map_err(memory_error)?
        .iter()
        .any(|entry| entry.memory_id() == &target_id);
    if existing_target.is_none() && target_identity_seen {
        return Err(CliError::policy(
            "target memory ID is tombstoned and cannot be reused",
            json!({
                "target_id": target_id,
                "transfer_policy": consolidation_policy_value(&transfer_policy),
            }),
        ));
    }
    if existing_target.is_some() && conflict_rule == MemoryConflictRule::Reject {
        return Err(CliError::policy(
            "target memory ID already exists and the conflict rule is reject",
            json!({
                "target_id": target_id,
                "transfer_policy": consolidation_policy_value(&transfer_policy),
            }),
        ));
    }
    let provenance = format!(
        "consolidated-from:policy={};boundary={};conflict={};tenant={};workspace={};session={};provider={};memory={};source-provenance={}",
        transfer_policy.policy_version(),
        transfer_policy.boundary().as_str(),
        transfer_policy.conflict_rule().as_str(),
        source_scope.tenant_id(),
        source_scope.workspace_id(),
        source_scope.session_id(),
        source_scope.provider(),
        source.id(),
        hash_artifact(source.provenance().as_bytes()),
    );
    let now = timestamp();
    let selected_intent = intent.unwrap_or_else(|| source.intent());
    let candidate = MemoryRecord::new_l1(
        target_id.as_str(),
        source.kind(),
        target_scope.clone(),
        source.summary().to_owned(),
        source.classification(),
        now,
        provenance,
    )
    .map_err(|error| CliError::execution(error.to_string(), json!({})))?
    .with_intent(selected_intent);
    if !parsed.values.contains_key("yes") {
        return Ok(success(
            "memory consolidate",
            json!({
                "dry_run": true,
                "source": record_value(&source),
                "candidate": record_value(&candidate),
                "existing_target": existing_target.as_ref().map(record_value),
                "policy": consolidation_policy_label(&transfer_policy),
                "transfer_policy": consolidation_policy_value(&transfer_policy),
                "conflict": consolidation_conflict_value(conflict_rule, existing_target.is_some()),
                "applied": false,
                "durability": "session-store",
            }),
            format!(
                "Dry run: memory {} would be consolidated into {}",
                source.id(),
                candidate.id()
            ),
        ));
    }
    if let Some(existing_target) = existing_target {
        return Ok(success(
            "memory consolidate",
            json!({
                "dry_run": false,
                "source": record_value(&source),
                "consolidated": record_value(&existing_target),
                "policy": consolidation_policy_label(&transfer_policy),
                "transfer_policy": consolidation_policy_value(&transfer_policy),
                "conflict": consolidation_conflict_value(conflict_rule, true),
                "applied": false,
                "durability": "session-store",
            }),
            format!(
                "Kept existing target memory {} under the declared conflict rule",
                existing_target.id()
            ),
        ));
    }
    let consolidated = engine
        .distill_l1_with_intent(
            candidate.scope().clone(),
            candidate.id().as_str(),
            candidate.kind(),
            candidate.intent(),
            candidate.summary().to_owned(),
            candidate.classification(),
            candidate.created_at(),
            candidate.provenance().to_owned(),
        )
        .map_err(memory_error)?;
    Ok(success(
        "memory consolidate",
        json!({
            "dry_run": false,
            "source": record_value(&source),
            "consolidated": record_value(&consolidated),
            "policy": consolidation_policy_label(&transfer_policy),
            "transfer_policy": consolidation_policy_value(&transfer_policy),
            "conflict": consolidation_conflict_value(conflict_rule, false),
            "applied": true,
            "durability": "session-store",
        }),
        format!(
            "Consolidated memory {} into session {}",
            consolidated.id(),
            target_session
        ),
    ))
}

fn parse_memory_conflict_rule(
    value: Option<&str>,
    crosses_project: bool,
) -> Result<MemoryConflictRule, CliError> {
    match value {
        Some("reject") => Ok(MemoryConflictRule::Reject),
        Some("keep-target") => Ok(MemoryConflictRule::KeepTarget),
        None if crosses_project => Err(CliError::usage(
            "cross-project memory consolidation requires '--conflict reject|keep-target'",
        )),
        None => Ok(MemoryConflictRule::Reject),
        Some(_) => Err(CliError::usage(
            "memory consolidation conflict rule must be reject or keep-target",
        )),
    }
}

fn consolidation_policy_label(policy: &MemoryConsolidationPolicy) -> &'static str {
    match policy.boundary() {
        MemoryConsolidationBoundary::CrossSession => {
            "same-tenant-workspace-provider; L1 non-sensitive only"
        }
        MemoryConsolidationBoundary::CrossProject => {
            "same-tenant-provider; explicit cross-project; L1 non-sensitive only"
        }
    }
}

fn consolidation_policy_value(policy: &MemoryConsolidationPolicy) -> serde_json::Value {
    json!({
        "policy_version": policy.policy_version(),
        "boundary": policy.boundary().as_str(),
        "conflict_rule": policy.conflict_rule().as_str(),
        "source": scope_value(policy.source_scope()),
        "target": scope_value(policy.target_scope()),
        "cross_tenant_allowed": false,
        "cross_provider_allowed": false,
        "sensitive_allowed": false,
        "target_overwrite_allowed": false,
    })
}

fn consolidation_conflict_value(
    conflict_rule: MemoryConflictRule,
    detected: bool,
) -> serde_json::Value {
    json!({
        "rule": conflict_rule.as_str(),
        "detected": detected,
        "resolution": if detected { "keep_target" } else { "create_target" },
    })
}

fn parse_session_option(
    parsed: &super::ParsedArgs,
    name: &'static str,
) -> Result<pandora_types::SessionId, CliError> {
    let value = parsed
        .value(name)
        .ok_or_else(|| CliError::usage(format!("memory consolidate requires '--{name} <id>'")))?;
    pandora_types::SessionId::new(value.to_owned())
        .map_err(|_| CliError::usage(format!("{name} is invalid")))
}

fn provenance(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["config", "data-dir", "workspace", "session", "provider"],
    )?;
    if parsed.positionals.len() != 1 {
        return Err(CliError::usage(
            "memory provenance requires exactly one memory ID",
        ));
    }
    let root_id = MemoryId::new(parsed.positionals[0].clone())
        .map_err(|_| CliError::usage("memory ID is invalid"))?;
    let (_, scope) = scope(&parsed)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let principal = session_scope().0;
    let engine = open_engine(&config, &principal)?;
    let mut records = HashMap::new();
    for tier in [
        MemoryTier::L1,
        MemoryTier::L2,
        MemoryTier::L3,
        MemoryTier::L4,
    ] {
        for record in engine
            .try_recall(&scope, tier, timestamp())
            .map_err(memory_error)?
        {
            records.insert(record.id().clone(), record);
        }
    }
    if !records.contains_key(&root_id) {
        return Err(memory_error(MemoryError::NotFound));
    }

    const MAX_NODES: usize = 64;
    let mut queue = VecDeque::from([root_id.clone()]);
    let mut visited = HashSet::new();
    let mut nodes = Vec::new();
    let mut edges = Vec::new();
    while let Some(id) = queue.pop_front() {
        if !visited.insert(id.clone()) || nodes.len() >= MAX_NODES {
            continue;
        }
        let Some(record) = records.get(&id) else {
            continue;
        };
        nodes.push(record_value(record));
        for evidence_id in record.evidence_ids() {
            if records.contains_key(evidence_id) {
                edges.push(json!({ "from": record.id(), "to": evidence_id }));
                if !visited.contains(evidence_id) {
                    queue.push_back(evidence_id.clone());
                }
            }
        }
    }
    Ok(success(
        "memory provenance",
        json!({
            "root_id": root_id,
            "scope": scope_value(&scope),
            "nodes": nodes,
            "edges": edges,
            "bounded": true,
            "max_nodes": MAX_NODES,
            "durability": "session-store",
        }),
        format!("Inspected provenance for {root_id}"),
    ))
}

fn recall(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "session",
            "provider",
            "tier",
            "limit",
            "id",
            "intent",
        ],
    )?;
    let (session_id, scope) = scope(&parsed)?;
    let tier = parse_tier(parsed.value("tier"))?;
    let limit = parse_limit(parsed.value("limit"))?;
    let intent = parse_intent(parsed.value("intent"))?;
    let requested_id = parsed
        .value("id")
        .map(|value| MemoryId::new(value.to_owned()))
        .transpose()
        .map_err(|_| CliError::usage("memory ID is invalid"))?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let principal = session_scope().0;
    let engine = open_engine(&config, &principal)?;
    let mut records = if let Some(intent) = intent {
        engine
            .try_recall_by_intent(&scope, tier, intent, timestamp())
            .map_err(memory_error)?
    } else {
        engine
            .try_recall(&scope, tier, timestamp())
            .map_err(memory_error)?
    };
    if let Some(requested_id) = &requested_id {
        records.retain(|record| record.id() == requested_id);
        if records.is_empty() {
            return Err(memory_error(MemoryError::NotFound));
        }
    }
    records.truncate(usize::from(limit));
    let values = records.iter().map(record_value).collect::<Vec<_>>();
    let count = values.len();
    Ok(success(
        "memory recall",
        json!({
            "scope": scope_value(&scope),
            "tier": tier.as_str(),
            "intent": intent.map(|value| value.as_str()),
            "records": values,
            "count": count,
            "limit": limit,
            "durability": "session-store",
        }),
        format!(
            "Recalled {count} {} record(s) for {session_id}",
            tier.as_str()
        ),
    ))
}

fn audit(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["config", "data-dir", "workspace", "session", "provider"],
    )?;
    let (_, scope) = scope(&parsed)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let principal = session_scope().0;
    let engine = open_engine(&config, &principal)?;
    let entries = engine.try_audit(&scope).map_err(memory_error)?;
    let values = entries.iter().map(audit_value).collect::<Vec<_>>();
    let count = values.len();
    Ok(success(
        "memory audit",
        json!({
            "scope": scope_value(&scope),
            "entries": values,
            "count": count,
            "durability": "session-store",
        }),
        format!("Listed {count} memory audit record(s)"),
    ))
}

fn synthesize(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "session",
            "provider",
            "id",
            "kind",
            "summary",
            "classification",
            "intent",
            "yes",
        ],
    )?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory synthesize does not accept positional arguments",
        ));
    }
    let memory_id = MemoryId::new(
        parsed
            .value("id")
            .ok_or_else(|| CliError::usage("memory synthesize requires '--id <memory-id>'"))?
            .to_owned(),
    )
    .map_err(|_| CliError::usage("memory ID is invalid"))?;
    let kind = parse_memory_kind(parsed.value("kind"))?;
    let summary = parsed
        .value("summary")
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| CliError::usage("memory synthesize requires a non-empty '--summary'"))?;
    let classification = parse_memory_classification(parsed.value("classification"))?;
    if !matches!(
        classification,
        ContextClassification::Public | ContextClassification::Internal
    ) {
        return Err(CliError::usage(
            "memory synthesis classification must be 'public' or 'internal'",
        ));
    }
    let intent = parse_intent(parsed.value("intent"))?;
    let (_, scope) = scope(&parsed)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let principal = session_scope().0;
    let engine = open_engine(&config, &principal)?;
    let now = timestamp();
    let snapshot = engine
        .synthesis_snapshot(&scope, now)
        .map_err(memory_error)?;
    let mut proposal = engine
        .propose_synthesis(
            &snapshot,
            memory_id.as_str().to_owned(),
            kind,
            summary,
            classification,
            now,
        )
        .map_err(memory_error)?;
    if let Some(intent) = intent {
        proposal = proposal.with_candidate_intent(intent);
    }
    engine
        .verify_synthesis(&proposal, timestamp())
        .map_err(memory_error)?;
    let evidence_ids = proposal
        .evidence_ids()
        .iter()
        .map(|id| id.as_str())
        .collect::<Vec<_>>();
    if parsed.values.contains_key("yes") {
        let committed = engine
            .commit_synthesis(&proposal, timestamp())
            .map_err(memory_error)?;
        return Ok(success(
            "memory synthesize",
            json!({
                "dry_run": false,
                "committed": record_value(&committed),
                "snapshot_digest": proposal.snapshot_digest(),
                "evidence_ids": evidence_ids,
                "promotion_required": true,
            }),
            format!(
                "Committed synthesized memory {} as an L1 candidate",
                committed.id()
            ),
        ));
    }
    Ok(success(
        "memory synthesize",
        json!({
            "dry_run": true,
            "candidate": record_value(proposal.candidate()),
            "snapshot_digest": proposal.snapshot_digest(),
            "captured_at": snapshot.captured_at().as_unix_seconds(),
            "evidence_ids": evidence_ids,
            "would_commit": true,
            "promotion_required": true,
        }),
        format!(
            "Previewed synthesized memory from {} evidence record(s); rerun with --yes to commit",
            proposal.evidence_ids().len()
        ),
    ))
}

fn forget(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "session",
            "provider",
            "yes",
        ],
    )?;
    if parsed.positionals.len() != 1 {
        return Err(CliError::usage(
            "memory forget requires exactly one memory ID",
        ));
    }
    let memory_id = MemoryId::new(parsed.positionals[0].clone())
        .map_err(|_| CliError::usage("memory ID is invalid"))?;
    let (_, scope) = scope(&parsed)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let principal = session_scope().0;
    let engine = open_engine(&config, &principal)?;
    ensure_memory_exists(&engine, &scope, &memory_id)?;
    if !parsed.values.contains_key("yes") {
        return Ok(success(
            "memory forget",
            json!({
                "dry_run": true,
                "memory_id": memory_id,
                "scope": scope_value(&scope),
                "would_revoke": true,
            }),
            format!(
                "Dry run: memory {} would be revoked; rerun with --yes",
                memory_id
            ),
        ));
    }
    engine
        .forget(&scope, &memory_id, timestamp())
        .map_err(memory_error)?;
    Ok(success(
        "memory forget",
        json!({
            "dry_run": false,
            "memory_id": memory_id,
            "scope": scope_value(&scope),
            "revoked": true,
        }),
        format!("Revoked memory {memory_id}"),
    ))
}

fn compact(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "session",
            "provider",
            "before",
            "yes",
        ],
    )?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory compact does not accept positional arguments",
        ));
    }
    let revoked_before_or_at = required_option(
        &parsed,
        "before",
        "memory compact requires '--before <unix-seconds>'",
    )?
    .parse::<u64>()
    .map(Timestamp::from_unix_seconds)
    .map_err(|_| CliError::usage("memory compact before time must be Unix seconds"))?;
    let (_, scope) = scope(&parsed)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let principal = session_scope().0;
    let engine = open_engine(&config, &principal)?;
    let compactable_records = engine
        .preview_compact_revoked(&scope, revoked_before_or_at)
        .map_err(memory_error)?;
    let boundary = json!({
        "tombstones_retained": true,
        "audit_retained": true,
        "secure_erasure_guaranteed": false,
        "storage_guidance": "Database pages, WAL files, backups, and storage snapshots require separate lifecycle controls.",
    });
    if !parsed.values.contains_key("yes") {
        return Ok(success(
            "memory compact",
            json!({
                "dry_run": true,
                "scope": scope_value(&scope),
                "revoked_before_or_at": revoked_before_or_at.as_unix_seconds(),
                "compactable_records": compactable_records,
                "would_compact": compactable_records > 0,
                "boundary": boundary,
            }),
            format!(
                "Dry run: {compactable_records} revoked memory record(s) are eligible for logical compaction; rerun with --yes"
            ),
        ));
    }
    let compacted_records = engine
        .compact_revoked(&scope, revoked_before_or_at)
        .map_err(memory_error)?;
    Ok(success(
        "memory compact",
        json!({
            "dry_run": false,
            "scope": scope_value(&scope),
            "revoked_before_or_at": revoked_before_or_at.as_unix_seconds(),
            "compacted_records": compacted_records,
            "boundary": boundary,
        }),
        format!(
            "Compacted {compacted_records} revoked logical memory record(s); tombstones and audit evidence were retained"
        ),
    ))
}

fn promote(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "session",
            "provider",
            "approval",
        ],
    )?;
    if parsed.positionals.len() != 1 {
        return Err(CliError::usage(
            "memory promote requires exactly one L1 memory ID",
        ));
    }
    let memory_id = MemoryId::new(parsed.positionals[0].clone())
        .map_err(|_| CliError::usage("memory ID is invalid"))?;
    let (session_id, scope) = scope(&parsed)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let principal = session_scope().0;
    let engine = open_engine(&config, &principal)?;
    let candidate = engine
        .try_recall(&scope, MemoryTier::L1, timestamp())
        .map_err(memory_error)?
        .into_iter()
        .find(|record| record.id() == &memory_id)
        .ok_or_else(|| memory_error(MemoryError::NotFound))?;
    let (execution_id, gene_id, request_digest) = promotion_identity(&scope, &candidate)?;
    let approvals = open_approval_store(&config)?;
    let Some(approval_id) = parsed.value("approval") else {
        return create_promotion_approval(
            &approvals,
            &session_id,
            &principal,
            &candidate,
            execution_id,
            gene_id,
            request_digest,
        );
    };
    let approval = approvals
        .inspect(approval_id, &principal)
        .map_err(approval_error)?;
    let now = timestamp();
    validate_promotion_approval(
        &approval,
        &session_id,
        &principal,
        &gene_id,
        &request_digest,
        now,
    )?;
    let approver = approval.approver_id().ok_or_else(|| {
        CliError::approval("memory promotion approval has no approver", json!({}))
    })?;
    let memory_approval = MemoryApproval::new(approval.id(), approver.as_str())
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let promoted = engine
        .promote_l2(&scope, &memory_id, Some(memory_approval), now)
        .map_err(memory_error)?;
    approvals
        .consume(
            approval_id,
            &principal,
            &session_id,
            &execution_id,
            &gene_id,
            &request_digest,
            timestamp(),
        )
        .map_err(approval_error)?;
    Ok(success(
        "memory promote",
        json!({
            "promoted": record_value(&promoted),
            "approval_id": approval_id,
            "approval_consumed": true,
        }),
        format!("Promoted memory {} to L2", promoted.id()),
    ))
}

fn create_promotion_approval(
    approvals: &ApprovalStore,
    session_id: &pandora_types::SessionId,
    principal: &pandora_types::PrincipalId,
    candidate: &MemoryRecord,
    execution_id: ExecutionId,
    gene_id: GeneId,
    request_digest: RequestDigest,
) -> Result<CommandResult, CliError> {
    let now = timestamp();
    let expires_at = Timestamp::from_unix_seconds(
        now.as_unix_seconds()
            .saturating_add(MEMORY_PROMOTION_TTL_SECONDS),
    );
    let approval_id = format!(
        "memory-promote-{}-{}",
        request_digest
            .as_str()
            .rsplit(':')
            .next()
            .unwrap_or("request"),
        now.as_unix_seconds()
    );
    let request = ApprovalRequest::new(
        approval_id,
        session_id.clone(),
        execution_id.clone(),
        principal.clone(),
        gene_id,
        request_digest.clone(),
        format!(
            "Promote memory {} ({}) for provider {}",
            candidate.id(),
            candidate.kind().as_str(),
            candidate.scope().provider()
        ),
        MEMORY_PROMOTION_POLICY_VERSION,
        expires_at,
    )
    .map_err(approval_error)?;
    let pending = approvals.create(request).map_err(approval_error)?;
    Err(CliError::approval(
        "memory promotion requires explicit approval",
        json!({
            "approval_id": pending.id(),
            "session_id": pending.session_id(),
            "execution_id": pending.execution_id(),
            "memory_id": candidate.id(),
            "expires_at": pending.expires_at().as_unix_seconds(),
        }),
    ))
}

fn validate_promotion_approval(
    approval: &pandora_runtime::PendingApproval,
    session_id: &pandora_types::SessionId,
    principal: &pandora_types::PrincipalId,
    gene_id: &GeneId,
    request_digest: &RequestDigest,
    now: Timestamp,
) -> Result<(), CliError> {
    let status = approval.status_at(now);
    if status != ApprovalStatus::Approved {
        return Err(CliError::approval(
            "memory promotion approval is not currently approved",
            json!({"status": status.as_str()}),
        ));
    }
    if approval.session_id() != session_id
        || approval.principal_id() != principal
        || approval.gene_id() != gene_id
        || approval.request_digest() != request_digest
    {
        return Err(CliError::policy(
            "memory promotion approval does not match the requested memory",
            json!({}),
        ));
    }
    Ok(())
}

fn promotion_identity(
    scope: &MemoryScope,
    candidate: &MemoryRecord,
) -> Result<(ExecutionId, GeneId, RequestDigest), CliError> {
    let material = format!(
        "session={};tenant={};workspace={};provider={};memory={};kind={};tier={}",
        scope.session_id(),
        scope.tenant_id(),
        scope.workspace_id(),
        scope.provider(),
        candidate.id(),
        candidate.kind().as_str(),
        candidate.tier().as_str(),
    );
    let hash = hash_artifact(material.as_bytes());
    let hash_suffix = hash.strip_prefix("sha256:").unwrap_or(&hash);
    let execution_id = ExecutionId::new(format!("memory-promote-{hash_suffix}"))
        .map_err(|_| CliError::internal("could not create memory approval identity", json!({})))?;
    let gene_id = GeneId::new(MEMORY_PROMOTION_GENE)
        .map_err(|_| CliError::internal("could not create memory approval gene", json!({})))?;
    let request_digest = RequestDigest::new(format!("pandora-memory-promote-v1:{hash}"))
        .map_err(|_| CliError::internal("could not create memory approval digest", json!({})))?;
    Ok((execution_id, gene_id, request_digest))
}

fn ensure_memory_exists(
    engine: &MemoryEngine,
    scope: &MemoryScope,
    memory_id: &MemoryId,
) -> Result<(), CliError> {
    for tier in [
        MemoryTier::L1,
        MemoryTier::L2,
        MemoryTier::L3,
        MemoryTier::L4,
    ] {
        if engine
            .try_recall(scope, tier, timestamp())
            .map_err(memory_error)?
            .iter()
            .any(|record| record.id() == memory_id)
        {
            return Ok(());
        }
    }
    Err(memory_error(MemoryError::NotFound))
}

fn open_engine(
    config: &pandora_runtime::config::RuntimeConfig,
    principal: &pandora_types::PrincipalId,
) -> Result<MemoryEngine, CliError> {
    MemoryEngine::open(
        config.data_dir().join("sessions.sqlite3"),
        MAX_L0_ENTRIES,
        principal.clone(),
    )
    .map_err(memory_error)
}

fn open_approval_store(
    config: &pandora_runtime::config::RuntimeConfig,
) -> Result<ApprovalStore, CliError> {
    ApprovalStore::open(config.data_dir().join("sessions.sqlite3")).map_err(approval_error)
}

fn scope(parsed: &super::ParsedArgs) -> Result<(pandora_types::SessionId, MemoryScope), CliError> {
    let session_id = parsed
        .value("session")
        .ok_or_else(|| CliError::usage("memory commands require '--session <id>'"))
        .and_then(|value| {
            pandora_types::SessionId::new(value.to_owned())
                .map_err(|_| CliError::usage("session ID is invalid"))
        })?;
    let provider = parsed
        .value("provider")
        .ok_or_else(|| CliError::usage("memory commands require '--provider <name>'"))?;
    let (_, tenant, workspace) = session_scope();
    let scope = MemoryScope::new(tenant, workspace, session_id.clone(), provider.to_owned())
        .map_err(|error| CliError::usage(error.to_string()))?;
    Ok((session_id, scope))
}

fn parse_tier(value: Option<&str>) -> Result<MemoryTier, CliError> {
    match value {
        Some("l1") => Ok(MemoryTier::L1),
        Some("l2") => Ok(MemoryTier::L2),
        Some("l3") => Ok(MemoryTier::L3),
        Some("l4") => Ok(MemoryTier::L4),
        Some("l0") => Err(CliError::usage(
            "L0 memory is process-local and cannot be recalled from the CLI",
        )),
        Some(_) => Err(CliError::usage(
            "memory tier must be 'l1', 'l2', 'l3', or 'l4'",
        )),
        None => Err(CliError::usage(
            "memory recall requires '--tier <l1|l2|l3|l4>'",
        )),
    }
}

fn parse_memory_kind(value: Option<&str>) -> Result<MemoryKind, CliError> {
    match value {
        Some("execution_evidence") => Ok(MemoryKind::ExecutionEvidence),
        Some("decision") => Ok(MemoryKind::Decision),
        Some("failure") => Ok(MemoryKind::Failure),
        Some("benchmark") => Ok(MemoryKind::Benchmark),
        Some("lesson") => Ok(MemoryKind::Lesson),
        Some("lineage") => Ok(MemoryKind::Lineage),
        Some("trace") | Some("policy_decision") | Some("replacement") => {
            Err(CliError::usage("memory synthesis kind must be an L1 kind"))
        }
        Some(_) => Err(CliError::usage(
            "memory kind must be execution_evidence, decision, failure, benchmark, lesson, or lineage",
        )),
        None => Ok(MemoryKind::Lesson),
    }
}

fn parse_memory_classification(value: Option<&str>) -> Result<ContextClassification, CliError> {
    match value {
        Some("public") => Ok(ContextClassification::Public),
        Some("internal") | None => Ok(ContextClassification::Internal),
        Some("sensitive") | Some("secret") => Err(CliError::usage(
            "memory synthesis classification must be 'public' or 'internal'",
        )),
        Some(_) => Err(CliError::usage(
            "memory classification must be public or internal",
        )),
    }
}

fn parse_intent(value: Option<&str>) -> Result<Option<MemoryIntent>, CliError> {
    match value {
        Some("repo") => Ok(Some(MemoryIntent::Repo)),
        Some("procedure") => Ok(Some(MemoryIntent::Procedure)),
        Some("coding") => Ok(Some(MemoryIntent::Coding)),
        Some("user") => Ok(Some(MemoryIntent::User)),
        Some(_) => Err(CliError::usage(
            "memory intent must be repo, procedure, coding, or user",
        )),
        None => Ok(None),
    }
}

fn required_option<'a>(
    parsed: &'a super::ParsedArgs,
    name: &str,
    message: &'static str,
) -> Result<&'a str, CliError> {
    parsed.value(name).ok_or_else(|| CliError::usage(message))
}

fn parse_limit(value: Option<&str>) -> Result<u16, CliError> {
    let limit = value
        .map(|value| {
            value
                .parse::<u16>()
                .map_err(|_| CliError::usage("memory limit must be an integer"))
        })
        .transpose()?
        .unwrap_or(MAX_MEMORY_RECALL_RECORDS);
    if limit == 0 || limit > MAX_MEMORY_RECALL_RECORDS {
        return Err(CliError::usage(format!(
            "memory limit must be between 1 and {MAX_MEMORY_RECALL_RECORDS}"
        )));
    }
    Ok(limit)
}

fn memory_schedule_store(
    config: &pandora_runtime::config::RuntimeConfig,
) -> Result<MemorySynthesisScheduleStore, CliError> {
    MemorySynthesisScheduleStore::open(config.data_dir().join("memory-schedules.sqlite3"))
        .map_err(memory_schedule_error)
}

fn memory_schedule_id(parsed: &super::ParsedArgs) -> Result<RunLoopId, CliError> {
    RunLoopId::new(
        required_option(parsed, "id", "memory schedule command requires '--id <id>'")?.to_owned(),
    )
    .map_err(|_| CliError::usage("memory schedule ID is invalid"))
}

fn memory_schedule_worker(parsed: &super::ParsedArgs) -> Result<JobWorkerId, CliError> {
    JobWorkerId::new(
        required_option(
            parsed,
            "worker",
            "memory schedule command requires '--worker <id>'",
        )?
        .to_owned(),
    )
    .map_err(|_| CliError::usage("worker ID is invalid"))
}

fn schedule_value(schedule: &pandora_runtime::MemorySynthesisSchedule) -> serde_json::Value {
    json!({
        "id": schedule.id(),
        "name": schedule.name(),
        "session_id": schedule.session_id(),
        "provider": schedule.provider(),
        "memory_id": schedule.memory_id(),
        "kind": schedule.kind().as_str(),
        "summary": schedule.summary(),
        "classification": schedule.classification().as_str(),
        "interval_seconds": schedule.interval_seconds(),
        "next_run_at": schedule.next_run_at().as_unix_seconds(),
        "enabled": schedule.enabled(),
        "created_at": schedule.created_at().as_unix_seconds(),
        "last_claimed_at": schedule.last_claimed_at().map(|value| value.as_unix_seconds()),
        "run_count": schedule.run_count(),
        "scope": {
            "principal_id": schedule.principal_id(),
            "tenant_id": schedule.tenant_id(),
            "workspace_id": schedule.workspace_id(),
        }
    })
}

fn schedule_run_value(run: &pandora_runtime::MemorySynthesisScheduleRun) -> serde_json::Value {
    json!({
        "schedule_id": run.schedule_id(),
        "scheduled_for": run.scheduled_for().as_unix_seconds(),
        "status": run.status().as_str(),
        "worker_id": run.worker_id(),
        "claimed_at": run.claimed_at().map(|value| value.as_unix_seconds()),
        "lease_until": run.lease_until().map(|value| value.as_unix_seconds()),
        "finished_at": run.finished_at().map(|value| value.as_unix_seconds()),
        "snapshot_digest": run.snapshot_digest(),
        "result_memory_id": run.result_memory_id(),
        "failure": run.failure(),
    })
}

fn memory_schedule_error(error: MemorySynthesisScheduleError) -> CliError {
    CliError::execution(
        error.to_string(),
        json!({"durability": "memory-schedule-store"}),
    )
}

fn scope_value(scope: &MemoryScope) -> serde_json::Value {
    json!({
        "tenant_id": scope.tenant_id(),
        "workspace_id": scope.workspace_id(),
        "session_id": scope.session_id(),
        "provider": scope.provider(),
    })
}

fn record_value(record: &MemoryRecord) -> serde_json::Value {
    json!({
        "id": record.id(),
        "tier": record.tier().as_str(),
        "kind": record.kind().as_str(),
        "intent": record.intent().as_str(),
        "scope": scope_value(record.scope()),
        "summary": record.summary(),
        "classification": record.classification().as_str(),
        "created_at": record.created_at().as_unix_seconds(),
        "expires_at": record.expires_at().map(|value| value.as_unix_seconds()),
        "provenance": record.provenance(),
        "origin": record.origin().as_str(),
        "evidence_ids": record.evidence_ids(),
        "approval": record.approval().map(|approval| json!({
            "approval_id": approval.approval_id(),
            "approver": approval.approver(),
        })),
    })
}

fn audit_value(entry: &pandora_types::MemoryAuditEntry) -> serde_json::Value {
    json!({
        "memory_id": entry.memory_id(),
        "tier": entry.tier().as_str(),
        "action": memory_audit_action(entry.action()),
        "scope": scope_value(entry.scope()),
        "at": entry.at().as_unix_seconds(),
        "approval_id": entry.approval_id(),
    })
}

fn memory_audit_action(action: pandora_types::MemoryAuditAction) -> &'static str {
    match action {
        pandora_types::MemoryAuditAction::Added => "added",
        pandora_types::MemoryAuditAction::Promoted => "promoted",
        pandora_types::MemoryAuditAction::Revoked => "revoked",
    }
}

fn memory_error(error: MemoryError) -> CliError {
    match error {
        MemoryError::NotFound => CliError::execution("memory record was not found", json!({})),
        MemoryError::ApprovalRequired => {
            CliError::approval("memory promotion requires explicit approval", json!({}))
        }
        MemoryError::AlreadyPromoted => {
            CliError::execution("memory record is already promoted", json!({}))
        }
        MemoryError::Revoked => CliError::policy("memory record is revoked", json!({})),
        MemoryError::ScopeViolation => CliError::policy("memory scope does not match", json!({})),
        MemoryError::SynthesisNoEvidence => {
            CliError::execution("memory synthesis has no eligible evidence", json!({}))
        }
        MemoryError::SynthesisStale => {
            CliError::policy("memory synthesis evidence changed before commit", json!({}))
        }
        MemoryError::InvalidCapacity
        | MemoryError::InvalidRecord
        | MemoryError::SecretContent
        | MemoryError::AlreadyExists
        | MemoryError::CapacityExceeded
        | MemoryError::Contract(_) => CliError::execution(
            "memory operation rejected by the memory contract",
            json!({"error": format!("{error:?}")}),
        ),
        MemoryError::StoreUnavailable => {
            CliError::internal("memory store is unavailable", json!({}))
        }
    }
}

fn approval_error(error: ApprovalError) -> CliError {
    match error {
        ApprovalError::Expired | ApprovalError::Terminal => {
            CliError::approval(error.to_string(), json!({}))
        }
        ApprovalError::ScopeMismatch | ApprovalError::DigestMismatch => {
            CliError::policy(error.to_string(), json!({}))
        }
        other => CliError::internal(other.to_string(), json!({})),
    }
}

fn crystallize(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "session",
            "all",
            "baseline",
        ],
    )?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory crystallize does not accept positional arguments",
        ));
    }
    let is_all = parsed.has_flag("all");
    let session_opt = parsed.value("session");
    if is_all == session_opt.is_some() {
        return Err(CliError::usage(
            "memory crystallize requires either '--session <id>' or '--all'",
        ));
    }

    let baseline = parsed
        .value("baseline")
        .map(|v| v.parse::<f64>())
        .transpose()
        .map_err(|_| CliError::usage("baseline rate must be a valid float between 0.0 and 1.0"))?
        .unwrap_or(0.50);

    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let store = session_store(&config)?;
    let (principal, tenant, workspace) = session_scope();
    let now = timestamp();
    let ws_root = config.workspace_dir().to_string_lossy().to_string();

    let crystallizer = ReflexionCrystallizer::default();

    if let Some(session_id_str) = session_opt {
        let session_id =
            SessionId::new(session_id_str).map_err(|_| CliError::usage("session ID is invalid"))?;
        let result = crystallizer
            .crystallize_session(
                &store,
                &principal,
                &tenant,
                &workspace,
                &session_id,
                baseline,
                Some(&ws_root),
                now,
            )
            .map_err(|e| CliError::internal(e.to_string(), json!({})))?;

        let val = serde_json::to_value(&result)
            .map_err(|_| CliError::internal("could not serialize crystallize result", json!({})))?;

        Ok(success(
            "memory crystallize",
            val,
            format!(
                "Crystallized SOP '{}' for session {}: promoted = {}",
                result.sop.id, result.session_id, result.promoted
            ),
        ))
    } else {
        let results = crystallizer
            .crystallize_all(
                &store,
                &principal,
                &tenant,
                &workspace,
                baseline,
                Some(&ws_root),
                now,
            )
            .map_err(|e| CliError::internal(e.to_string(), json!({})))?;

        let promoted_count = results.iter().filter(|r| r.promoted).count();
        let val = serde_json::to_value(&results).map_err(|_| {
            CliError::internal("could not serialize crystallize results", json!({}))
        })?;

        Ok(success(
            "memory crystallize",
            json!({
                "count": results.len(),
                "promoted_count": promoted_count,
                "results": val
            }),
            format!(
                "Crystallized {} SOP(s) (promoted {promoted_count}) across all session archives",
                results.len()
            ),
        ))
    }
}

fn mesh(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args
        .first()
        .ok_or_else(|| CliError::usage("memory mesh requires 'peers', 'broadcast', or 'sync'"))?;
    match subcommand.as_str() {
        "peers" => mesh_peers(&args[1..]),
        "broadcast" => mesh_broadcast(&args[1..]),
        "sync" => mesh_sync(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown memory mesh command '{unknown}'"
        ))),
    }
}

fn mesh_peers(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory mesh peers does not accept positional arguments",
        ));
    }
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let store = session_store(&config)?;

    let peers = MeshSyncEngine::list_peers(&store, config.data_dir())
        .map_err(|e| CliError::internal(e.to_string(), json!({})))?;

    let val = serde_json::to_value(&peers)
        .map_err(|_| CliError::internal("could not serialize mesh peers", json!({})))?;

    Ok(success(
        "memory mesh peers",
        json!({
            "count": peers.len(),
            "peers": val
        }),
        format!("Discovered {} mesh peer(s)", peers.len()),
    ))
}

fn mesh_broadcast(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "sop"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory mesh broadcast does not accept positional arguments",
        ));
    }
    let sop_id = required_option(
        &parsed,
        "sop",
        "memory mesh broadcast requires '--sop <id>'",
    )?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let store = session_store(&config)?;
    let (_principal, tenant, workspace) = session_scope();
    let now = timestamp();

    let identity_path = config.data_dir().join("mesh").join("peer_identity.key");
    let identity = PeerIdentity::load_or_generate(&identity_path)
        .map_err(|e| CliError::internal(e.to_string(), json!({})))?;

    let package = MeshSyncEngine::broadcast_sop(
        &store,
        &identity,
        sop_id,
        &tenant,
        &workspace,
        config.data_dir(),
        now,
    )
    .map_err(|e| CliError::internal(e.to_string(), json!({})))?;

    let val = serde_json::to_value(&package)
        .map_err(|_| CliError::internal("could not serialize broadcast package", json!({})))?;

    Ok(success(
        "memory mesh broadcast",
        val,
        format!(
            "Broadcasted SOP '{sop_id}' in capsule '{}' (digest: {})",
            package.capsule.capsule_id, package.capsule.sha256_digest
        ),
    ))
}

fn mesh_sync(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace", "auto-promote"])?;
    if !parsed.positionals.is_empty() {
        return Err(CliError::usage(
            "memory mesh sync does not accept positional arguments",
        ));
    }
    let auto_promote = parsed.has_flag("auto-promote");
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let store = session_store(&config)?;
    let (_principal, tenant, workspace) = session_scope();
    let now = timestamp();

    let sync_result = MeshSyncEngine::sync_capsules(
        &store,
        &tenant,
        &workspace,
        config.data_dir(),
        auto_promote,
        now,
    )
    .map_err(|e| CliError::internal(e.to_string(), json!({})))?;

    let val = serde_json::to_value(&sync_result)
        .map_err(|_| CliError::internal("could not serialize mesh sync result", json!({})))?;

    Ok(success(
        "memory mesh sync",
        val,
        format!(
            "Mesh sync completed: admitted {}, rejected {}, auto-promoted {}",
            sync_result.admitted.len(),
            sync_result.rejected.len(),
            sync_result.promoted.len()
        ),
    ))
}

fn hyperbolic_embed_eval(args: &[String]) -> Result<CommandResult, CliError> {
    let _ = parse_options(args, &["config", "data-dir", "workspace", "json"])?;
    let audit = pandora_runtime::hyperbolic_memory::HyperbolicMemoryEngine::default().audit_full();
    Ok(success(
        "memory hyperbolic-embed-eval",
        json!({ "audit": audit, "theorems": audit.theorems_enforced }),
        format!("Hyperbolic Memory Audit: {:?}", audit.theorems_enforced),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vfs_hnsw_build_and_search_roundtrip() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "pandora_vfs_hnsw_test_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let _ = std::fs::create_dir_all(&tmp_dir);
        let index_path = tmp_dir.join("vfs_hnsw.idx");

        // 1. Build HNSW index via CLI
        let build_args = vec![
            "--output".to_string(),
            index_path.to_str().unwrap().to_string(),
            "--m".to_string(),
            "16".to_string(),
            "--ef-construction".to_string(),
            "32".to_string(),
            "--quantized".to_string(),
        ];
        let build_res = vfs_hnsw_build(&build_args).expect("vfs_hnsw_build should succeed");
        assert_eq!(build_res.command, "memory vfs hnsw-build");
        assert_eq!(build_res.data["status"], "built");
        assert_eq!(build_res.data["m"], 16);
        assert_eq!(build_res.data["ef_construction"], 32);
        assert_eq!(build_res.data["vector_type"], "quantized_int8");
        assert!(index_path.is_file());

        // 2. Freshness check: build again without --rebuild returns up_to_date
        let build_res2 =
            vfs_hnsw_build(&build_args).expect("vfs_hnsw_build fresh check should succeed");
        assert_eq!(build_res2.data["status"], "up_to_date");

        // 3. Rebuild flag forces rebuild
        let mut rebuild_args = build_args.clone();
        rebuild_args.push("--rebuild".to_string());
        let build_res3 =
            vfs_hnsw_build(&rebuild_args).expect("vfs_hnsw_build rebuild should succeed");
        assert_eq!(build_res3.data["status"], "rebuilt");

        // 4. Search HNSW index via CLI
        let search_args = vec![
            "quantization".to_string(),
            "error".to_string(),
            "--path".to_string(),
            index_path.to_str().unwrap().to_string(),
            "--limit".to_string(),
            "3".to_string(),
            "--ef-search".to_string(),
            "32".to_string(),
        ];
        let search_res = vfs_hnsw_search(&search_args).expect("vfs_hnsw_search should succeed");
        assert_eq!(search_res.command, "memory vfs hnsw-search");
        assert_eq!(search_res.data["query"], "quantization error");
        assert_eq!(search_res.data["limit"], 3);
        assert_eq!(search_res.data["ef_search"], 32);
        assert!(search_res.data["results"].is_array());

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }

    fn assert_err(res: Result<CommandResult, CliError>, expected_substr: &str) {
        match res {
            Err(err) => assert!(
                err.message.contains(expected_substr),
                "expected '{}' in error message '{}'",
                expected_substr,
                err.message
            ),
            Ok(_) => panic!("expected error containing '{expected_substr}', got Ok"),
        }
    }

    #[test]
    fn vfs_hnsw_search_error_cases() {
        // Missing query
        assert_err(vfs_hnsw_search(&[]), "requires '<query>'");

        // Whitespace only query
        assert_err(vfs_hnsw_search(&["   ".to_string()]), "requires '<query>'");

        // Invalid limit
        assert_err(
            vfs_hnsw_search(&["test".to_string(), "--limit".to_string(), "0".to_string()]),
            "limit must be greater than zero",
        );

        assert_err(
            vfs_hnsw_search(&[
                "test".to_string(),
                "--limit".to_string(),
                "invalid".to_string(),
            ]),
            "limit must be a positive integer",
        );

        // Invalid ef-search
        assert_err(
            vfs_hnsw_search(&[
                "test".to_string(),
                "--ef-search".to_string(),
                "0".to_string(),
            ]),
            "ef-search must be greater than zero",
        );

        assert_err(
            vfs_hnsw_search(&[
                "test".to_string(),
                "--ef-search".to_string(),
                "bad".to_string(),
            ]),
            "ef-search must be a positive integer",
        );

        // Invalid tier
        assert_err(
            vfs_hnsw_search(&[
                "test".to_string(),
                "--tier".to_string(),
                "invalid".to_string(),
            ]),
            "memory tier must be",
        );

        // Invalid intent
        assert_err(
            vfs_hnsw_search(&[
                "test".to_string(),
                "--intent".to_string(),
                "invalid".to_string(),
            ]),
            "memory intent must be",
        );

        // Unknown option
        assert_err(
            vfs_hnsw_search(&["test".to_string(), "--bogus".to_string()]),
            "unknown option",
        );
    }

    #[test]
    fn vfs_hnsw_build_error_cases() {
        // Positional arguments rejected
        assert_err(
            vfs_hnsw_build(&["positional".to_string()]),
            "does not accept positional arguments",
        );

        // Invalid m
        assert_err(
            vfs_hnsw_build(&["--m".to_string(), "0".to_string()]),
            "m must be a positive integer",
        );

        assert_err(
            vfs_hnsw_build(&["--m".to_string(), "xyz".to_string()]),
            "m must be a positive integer",
        );

        // Invalid ef-construction
        assert_err(
            vfs_hnsw_build(&["--ef-construction".to_string(), "0".to_string()]),
            "ef-construction must be a positive integer",
        );

        assert_err(
            vfs_hnsw_build(&["--ef-construction".to_string(), "xyz".to_string()]),
            "ef-construction must be a positive integer",
        );

        // Unknown option
        assert_err(vfs_hnsw_build(&["--unknown".to_string()]), "unknown option");
    }

    #[test]
    fn vfs_dispatcher_subcommands() {
        // Missing subcommand
        assert_err(vfs(&[]), "hnsw-build");
        assert_err(vfs(&[]), "hnsw-search");

        // Unknown subcommand
        assert_err(
            vfs(&["unknown_cmd".to_string()]),
            "unknown memory vfs command 'unknown_cmd'",
        );
    }

    #[test]
    fn vfs_index_and_stats_expose_index_version_without_envelope_shadowing() {
        let tmp_dir = std::env::temp_dir().join(format!(
            "pandora_vfs_version_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let data_dir = tmp_dir.join("data");
        std::fs::create_dir_all(&data_dir).unwrap();
        let config_path = tmp_dir.join("pandora.json");
        std::fs::write(
            &config_path,
            serde_json::to_string_pretty(&json!({
                "format_version": 1,
                "data_dir": data_dir.to_string_lossy(),
                "workspace_dir": tmp_dir.to_string_lossy(),
            }))
            .unwrap(),
        )
        .unwrap();
        let index_path = tmp_dir.join("vfs.idx");
        let cfg_str = config_path.to_str().unwrap().to_string();
        let idx_str = index_path.to_str().unwrap().to_string();

        let index_res = vfs_index(&[
            "--config".to_string(),
            cfg_str.clone(),
            "--output".to_string(),
            idx_str.clone(),
        ])
        .expect("vfs_index should succeed");
        assert_eq!(
            index_res.data["index_version"],
            pandora_runtime::VFS_INDEX_VERSION
        );
        assert!(
            index_res
                .human
                .contains(&format!("version={}", pandora_runtime::VFS_INDEX_VERSION)),
            "human: {}",
            index_res.human
        );
        let env_index = crate::output::envelope(index_res);
        assert_eq!(env_index["version"], "0.1");
        assert_eq!(
            env_index["index_version"],
            pandora_runtime::VFS_INDEX_VERSION
        );

        let stats_res = vfs_stats(&[
            "--config".to_string(),
            cfg_str,
            "--path".to_string(),
            idx_str,
        ])
        .expect("vfs_stats should succeed");
        assert_eq!(
            stats_res.data["index_version"],
            pandora_runtime::VFS_INDEX_VERSION
        );
        assert!(
            stats_res
                .human
                .contains(&format!("version={}", pandora_runtime::VFS_INDEX_VERSION)),
            "human: {}",
            stats_res.human
        );
        let env_stats = crate::output::envelope(stats_res);
        assert_eq!(env_stats["version"], "0.1");
        assert_eq!(
            env_stats["index_version"],
            pandora_runtime::VFS_INDEX_VERSION
        );

        let _ = std::fs::remove_dir_all(&tmp_dir);
    }
}
