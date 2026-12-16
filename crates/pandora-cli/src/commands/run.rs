use super::efficiency::parse_objective;
use super::feedback::{MAX_FEEDBACK_TEXT_BYTES, bounded_text, feedback_value, new_feedback_loop};
use super::provider::configured_provider_for;
use super::{
    LOCAL_WORKSPACE, create_session, load_config, load_lifecycle_hooks, parse_options,
    require_config_file, session_store, timestamp,
};
use crate::output::{CliError, CommandResult, success};
use pandora_harnesses::{
    CODING_HARNESS_ID, DATA_HARNESS_ID, DEBUGGING_HARNESS_ID, DESIGN_HARNESS_ID, HarnessCatalog,
    OPERATIONS_HARNESS_ID, RESEARCH_HARNESS_ID, SECURITY_HARNESS_ID,
    replaceable_builtin_harness_kind,
};
use pandora_provider::{
    ChatMessage, FallbackPolicy, ModelRequest, TokenUsage, TraceMetadata, parse_and_validate,
};
use pandora_runtime::config::RuntimeConfig;
use pandora_runtime::executors::WorkspaceRoot;
use pandora_runtime::sessions::SessionStore;
use pandora_runtime::{
    AgentApprovalContext, AgentCheckpoint, AgentControlStop, AgentLoop, AgentLoopError,
    AgentRunControl, AgentRunRequest, ApprovalRequest, ApprovalStore, CodingFeedbackInput,
    EvaluationEngine, MAX_AGENT_TOOL_CALLS, MAX_AGENT_TURNS, RunStatus, RuntimeError,
};
use pandora_runtime::{
    ArtifactCatalog, DEFAULT_MAX_SAMPLES_PER_TARGET, EfficiencyEngine, EfficiencyStore,
    ExecutionController, FleetBudget, FleetEngine, FleetError, FleetLeaseFence, FleetNode,
    PackageState, PackageStore, ResearchArtifactStore, RolloutReducer, SkillEngine, SkillError,
    WasmExecutor, WasmGene,
};
use pandora_types::{
    AdaptationCandidate, AdaptationRequest, AdaptationTarget, ArtifactId, Capability,
    ContextClassification, ContextManifest, EfficiencyObjective, EfficiencySample,
    EvaluationReceipt, EvaluationRequest, EvaluationResult, EventPayload, EventType, ExecutionId,
    Gene, GeneId, HarnessId, HarnessKind, MemoryKind, MemoryRecord, MemoryScope, PackageId,
    PackageKind, PackageManifest, PolicyContext, RequestDigest, ResearchArtifactKind, Session,
    SessionId, TaskIntent, Usage, WorkspaceId,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const MAX_PLANNED_TASK_BYTES: usize = 8 * 1024;
const DEFAULT_AGENT_MAX_TURNS: u32 = 8;
const DEFAULT_AGENT_MAX_TOOL_CALLS: u32 = 16;
const AGENT_LEASE_DURATION_SECONDS: u64 = 60 * 60;
const AGENT_FLEET_NODE_ID: &str = "pandora-cli";
static NEXT_AGENT_LEASE: AtomicU64 = AtomicU64::new(1);

struct ActiveAgentLease {
    fleet: FleetEngine,
    lease_id: String,
    fence: FleetLeaseFence,
}

impl ActiveAgentLease {
    fn assert_current(&self, now: u64) -> Result<(), FleetError> {
        self.fleet.assert_fence(&self.fence, now)
    }
}

impl Drop for ActiveAgentLease {
    fn drop(&mut self) {
        let _ = self.fleet.release_lease(&self.lease_id);
        let _ = self
            .fleet
            .release_fence(&self.fence, self.fence.expires_at().saturating_sub(1));
    }
}

struct WasmGeneResolution {
    base_artifact: ArtifactId,
    resolved_artifact: ArtifactId,
    approval_subject: String,
}

type WasmGeneResolutions = BTreeMap<(String, String), WasmGeneResolution>;
type PackageWasmGenes = (Vec<Box<dyn Gene>>, WasmGeneResolutions);

fn check_direct_approval_control(control: Option<&dyn AgentRunControl>) -> Result<(), CliError> {
    let Some(control) = control else {
        return Ok(());
    };
    let usage = TokenUsage::default();
    control
        .checkpoint(AgentCheckpoint::before_effect_authorization(0, 1, &usage))
        .map_err(|reason| CliError {
            code: "agent_controlled_stop",
            message: reason.to_string(),
            details: json!({
                "reason": controlled_stop_reason(reason),
                "outcome_known": controlled_stop_outcome_known(reason),
            }),
            exit_code: 50,
        })
}

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    execute_with_control(args, None)
}

pub(super) fn execute_with_control(
    args: &[String],
    control: Option<&dyn pandora_runtime::AgentRunControl>,
) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "provider",
            "session",
            "approval",
            "harness",
            "harness-version",
            "gene",
            "model",
            "task-class",
            "plan",
            "agent",
            "max-turns",
            "max-tools",
            "optimize",
            "expected-output",
            "retryable",
            "strategy",
            "lats-rollouts",
            "lats-depth",
            "puct-c",
            "escalation-threshold",
            "auto-calibrate",
            "dpo-output",
            "hooks",
            "trusted-process",
            "mode",
            "permission",
            "tool-profile",
            "tools",
            "goal",
            "task-id",
            "pr",
        ],
    )?;

    if parsed.positionals.len() != 1 {
        return Err(CliError::usage("run requires exactly one task"));
    }
    let tool_profile = if let Some(raw) = parsed.value("tool-profile") {
        Some(
            raw.parse::<pandora_runtime::ToolProfile>()
                .map_err(CliError::usage)?,
        )
    } else {
        None
    };
    let explicit_tools = parsed.value("tools").map(|raw| {
        raw.split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .collect::<Vec<_>>()
    });
    let strategy = match parsed.value("strategy") {
        Some("react") => Some("react"),
        Some("reflexion") => Some("reflexion"),
        Some("lats") => Some("lats"),
        Some(unknown) => {
            return Err(CliError::usage(format!(
                "unknown strategy '{unknown}', expected 'react', 'reflexion', or 'lats'"
            )));
        }
        None => None,
    };
    let lats_rollouts = if let Some(raw) = parsed.value("lats-rollouts") {
        if strategy != Some("lats") {
            return Err(CliError::usage("--lats-rollouts requires --strategy lats"));
        }
        let r = raw
            .parse::<u32>()
            .map_err(|_| CliError::usage("--lats-rollouts must be an integer between 1 and 100"))?;
        if !(1..=100).contains(&r) {
            return Err(CliError::usage(
                "--lats-rollouts must be an integer between 1 and 100",
            ));
        }
        Some(r)
    } else {
        None
    };
    let lats_depth = if let Some(raw) = parsed.value("lats-depth") {
        if strategy != Some("lats") {
            return Err(CliError::usage("--lats-depth requires --strategy lats"));
        }
        let d = raw
            .parse::<u32>()
            .map_err(|_| CliError::usage("--lats-depth must be an integer between 1 and 16"))?;
        if !(1..=16).contains(&d) {
            return Err(CliError::usage(
                "--lats-depth must be an integer between 1 and 16",
            ));
        }
        Some(d)
    } else {
        None
    };
    let puct_c = if let Some(raw) = parsed.value("puct-c") {
        if strategy != Some("lats") {
            return Err(CliError::usage("--puct-c requires --strategy lats"));
        }
        let c = raw
            .parse::<f64>()
            .map_err(|_| CliError::usage("--puct-c must be a positive float"))?;
        if !c.is_finite() || c <= 0.0 {
            return Err(CliError::usage("--puct-c must be a positive float"));
        }
        Some(c)
    } else {
        None
    };
    let escalation_threshold = if let Some(raw) = parsed.value("escalation-threshold") {
        if strategy != Some("lats") {
            return Err(CliError::usage(
                "--escalation-threshold requires --strategy lats",
            ));
        }
        let t = raw.parse::<f64>().map_err(|_| {
            CliError::usage("--escalation-threshold must be a float between 0.0 and 1.0")
        })?;
        if !t.is_finite() || !(0.0..=1.0).contains(&t) {
            return Err(CliError::usage(
                "--escalation-threshold must be a float between 0.0 and 1.0",
            ));
        }
        Some(t)
    } else {
        None
    };
    let auto_calibrate = if let Some(raw) = parsed.value("auto-calibrate") {
        if strategy != Some("lats") {
            return Err(CliError::usage("--auto-calibrate requires --strategy lats"));
        }
        let k = raw
            .parse::<usize>()
            .map_err(|_| CliError::usage("--auto-calibrate must be a positive integer"))?;
        if k == 0 {
            return Err(CliError::usage(
                "--auto-calibrate must be a positive integer",
            ));
        }
        Some(k)
    } else {
        None
    };
    let dpo_output = parsed.value("dpo-output").map(std::path::PathBuf::from);
    let is_goal = parsed.has_flag("goal")
        || parsed.value("goal").is_some()
        || parsed
            .positionals
            .first()
            .map(|p| p.starts_with("[LONG-HORIZON AUTONOMOUS GOAL]"))
            .unwrap_or(false);
    let is_agent = parsed.value("agent").is_some() || strategy.is_some() || is_goal;
    let tool_profile = if is_goal {
        tool_profile.or(Some(pandora_runtime::ToolProfile::Coding))
    } else {
        tool_profile
    };

    if parsed.value("approval").is_some()
        && (parsed.value("plan").is_some() || parsed.value("model").is_some())
    {
        return Err(CliError::usage(
            "--approval cannot be combined with --plan or --model",
        ));
    }
    if is_agent
        && (parsed.value("plan").is_some()
            || parsed.value("harness").is_some()
            || parsed.value("gene").is_some()
            || parsed.value("harness-version").is_some()
            || parsed.value("expected-output").is_some()
            || parsed.value("retryable").is_some())
    {
        return Err(CliError::usage(
            "--agent/--strategy cannot be combined with --plan, --harness, --gene, or feedback options",
        ));
    }
    if parsed.value("retryable").is_some() && parsed.value("expected-output").is_none() {
        return Err(CliError::usage("--retryable requires --expected-output"));
    }
    if !is_agent && (parsed.value("max-turns").is_some() || parsed.value("max-tools").is_some()) {
        return Err(CliError::usage(
            "--max-turns and --max-tools require --agent",
        ));
    }
    if parsed.value("optimize").is_some() && parsed.value("provider").is_some() {
        return Err(CliError::usage(
            "--optimize cannot be combined with --provider",
        ));
    }
    if parsed.value("optimize").is_some() && parsed.value("model").is_some() {
        return Err(CliError::usage(
            "--optimize cannot be combined with --model",
        ));
    }
    if parsed.value("optimize").is_some() && !is_agent && parsed.value("plan").is_none() {
        return Err(CliError::usage("--optimize requires --agent or --plan"));
    }
    if parsed.value("optimize").is_some() && parsed.value("approval").is_some() {
        return Err(CliError::usage(
            "--optimize cannot be combined with --approval",
        ));
    }
    if parsed.value("harness-version").is_some() && parsed.value("harness").is_none() {
        return Err(CliError::usage("--harness-version requires --harness <id>"));
    }
    let default_turns = if is_goal { 50 } else { DEFAULT_AGENT_MAX_TURNS };
    let max_turns = parse_agent_budget(
        parsed.value("max-turns"),
        "max-turns",
        default_turns,
        MAX_AGENT_TURNS,
    )?;
    let max_tool_calls = parse_agent_budget(
        parsed.value("max-tools"),
        "max-tools",
        DEFAULT_AGENT_MAX_TOOL_CALLS,
        MAX_AGENT_TOOL_CALLS,
    )?;
    let task_class = parsed.value("task-class").unwrap_or("general");
    validate_task_class(task_class)?;
    let config = load_config(&parsed)?;
    require_config_file(&config)?;
    let (routed_harness, routed_objective) = governed_routing(&config, task_class)?;
    let requested_harness = parsed.value("harness").or(routed_harness.as_deref());
    let optimization = parsed
        .value("optimize")
        .map(parse_objective)
        .transpose()?
        .or(routed_objective);
    let (harnesses, wasm, wasm_gene_resolutions) =
        configured_runtime(&config, requested_harness, parsed.value("harness-version"))?;
    require_runnable_harness(&harnesses, requested_harness)?;
    let optimized_provider = optimization
        .map(|objective| select_provider(&config, task_class, objective))
        .transpose()?
        .flatten();
    let selected_provider = parsed.value("provider").or(optimized_provider.as_deref());
    let store = session_store(&config)?;
    let approval_store = ApprovalStore::open(config.data_dir().join("sessions.sqlite3"))
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let workspace_id = WorkspaceId::new(LOCAL_WORKSPACE).expect("built-in workspace ID is valid");
    let principal = super::session_scope().0;
    let approval = parsed
        .value("approval")
        .map(|id| {
            approval_store
                .inspect(id, &principal)
                .map_err(approval_error)
        })
        .transpose()?;
    let (session, agent_history) = match approval.as_ref() {
        Some(approval) => {
            if let Some(value) = parsed.value("session")
                && value != approval.session_id().as_str()
            {
                return Err(CliError::policy(
                    "approval is bound to a different session",
                    json!({}),
                ));
            }
            let snapshot = resume_session(&store, approval.session_id().as_str())?;
            (
                snapshot.session().clone(),
                snapshot.agent_messages().to_vec(),
            )
        }
        None => match parsed.value("session") {
            Some(value) => {
                let snapshot = resume_session(&store, value)?;
                (
                    snapshot.session().clone(),
                    snapshot.agent_messages().to_vec(),
                )
            }
            None => (create_session(&store, &workspace_id)?, Vec::new()),
        },
    };
    let mut goal_worktree: Option<(
        pandora_runtime::WorktreeIsolationManager,
        pandora_types::WorktreeTaskContext,
    )> = None;
    let workspace_path = if is_goal {
        let task_id = parsed
            .value("task-id")
            .map(|s| s.to_owned())
            .unwrap_or_else(|| {
                let session_suffix = &session.id().as_str()[..session.id().as_str().len().min(8)];
                format!("goal-{session_suffix}")
            });
        if let Ok(manager) = pandora_runtime::WorktreeIsolationManager::new(config.workspace_dir())
        {
            match manager.provision_worktree(&task_id, None) {
                Ok(ctx) => {
                    let path = ctx.worktree_path.clone();
                    goal_worktree = Some((manager, ctx));
                    path
                }
                Err(_) => config.workspace_dir().to_path_buf(),
            }
        } else {
            config.workspace_dir().to_path_buf()
        }
    } else {
        config.workspace_dir().to_path_buf()
    };
    let workspace = WorkspaceRoot::new(&workspace_path).map_err(|error| {
        let _ = error;
        CliError::configuration(
            "workspace path is invalid",
            json!({"workspace": workspace_path}),
        )
    })?;
    let governance_mode = match parsed.value("mode").or_else(|| parsed.value("permission")) {
        Some(m) => pandora_types::GovernanceMode::parse(m).ok_or_else(|| {
            CliError::usage(format!(
                "invalid governance mode '{m}': expected 'autonomous' (2), 'supervised' (1), or 'read-only' (0)"
            ))
        })?,
        None => {
            if is_goal {
                pandora_types::GovernanceMode::Autonomous
            } else {
                pandora_types::GovernanceMode::Supervised
            }
        }
    };
    let policy = PolicyContext::for_mode(governance_mode);
    let hooks = load_lifecycle_hooks(&config)?;
    let trusted_process = parsed.has_flag("trusted-process");
    let controller = ExecutionController::with_policy_and_harnesses_and_hooks(
        workspace, policy, harnesses, hooks,
    )
    .with_wasm_executor(wasm)
    .with_trusted_process(trusted_process);

    let (task, planning_model) = if parsed.value("plan").is_some() {
        plan_task(
            &config,
            &controller,
            &session,
            &parsed.positionals[0],
            parsed.value("model"),
            selected_provider,
        )?
    } else if is_goal {
        let raw = &parsed.positionals[0];
        let wrapped = if raw.starts_with("[LONG-HORIZON AUTONOMOUS GOAL]") {
            raw.clone()
        } else {
            format!(
                "[LONG-HORIZON AUTONOMOUS GOAL]\n\
                 Objective: {raw}\n\n\
                 Autonomous Execution Directives:\n\
                 1. Self-Directed Planning: Formulate and track milestone checklist before mutating files.\n\
                 2. Progressive Verification Gates: Syntax/Compile -> Unit/Isolated Tests -> Integration -> Receipt Check.\n\
                 3. Self-Healing: Inspect errors, diagnose root cause, patch, and re-verify without stopping prematurely.\n\
                 4. Complete Resolution: Do not conclude until all verification gates pass and the goal is thoroughly verified."
            )
        };
        (wrapped, None)
    } else {
        (parsed.positionals[0].clone(), None)
    };
    if is_agent {
        let mut result = execute_agent_core(
            &config,
            &controller,
            &session,
            &store,
            &approval_store,
            AgentOptions {
                task: &task,
                task_class,
                history: agent_history,
                approval_id: parsed.value("approval"),
                model_override: parsed.value("model"),
                provider_name: selected_provider,
                optimization,
                max_turns,
                max_tool_calls,
                control,
                trusted_harness: None,
                strategy,
                lats_rollouts,
                lats_depth,
                puct_c,
                escalation_threshold,
                tool_profile,
                explicit_tools,
                auto_calibrate,
                dpo_output,
            },
        )?;
        if let Some((manager, ctx)) = goal_worktree {
            let action = if parsed.has_flag("pr") || parsed.value("pr").is_some() {
                pandora_types::FinalizeAction::PullRequest
            } else {
                pandora_types::FinalizeAction::SquashMerge
            };
            if let Ok(finalize_res) = manager.finalize_task(&ctx, action) {
                if let serde_json::Value::Object(ref mut map) = result.data {
                    map.insert("goal_worktree".to_string(), json!(finalize_res));
                }
                result
                    .human
                    .push_str(&format!("\n\n[Goal Resolution]: {}", finalize_res.message));
            }
        }
        return Ok(result);
    }
    let mut intent =
        TaskIntent::new(task.clone()).map_err(|error| CliError::usage(error.to_string()))?;
    if let Some(harness) = requested_harness {
        let harness = canonical_harness_id(harness);
        let harness = HarnessId::new(harness.to_owned())
            .map_err(|_| CliError::usage("Harness ID is invalid"))?;
        intent = intent.with_harness(harness);
    }
    if let Some(gene) = parsed.value("gene") {
        let gene = pandora_types::GeneId::new(gene.to_owned())
            .map_err(|_| CliError::usage("Gene ID is invalid"))?;
        intent = intent.with_gene(gene);
    }
    let started = Instant::now();
    let summary = match parsed.value("approval") {
        Some(approval_id) => {
            check_direct_approval_control(control)?;
            controller
                .run_with_approval(
                    intent,
                    session.clone(),
                    &approval_store,
                    approval_id,
                    timestamp(),
                )
                .map_err(runtime_error)?
        }
        None => controller
            .run_at(intent, session.clone(), timestamp())
            .map_err(runtime_error)?,
    };
    let coding_feedback = parsed
        .value("expected-output")
        .map(|expected_output| {
            record_coding_feedback(
                &store,
                &session,
                &summary,
                expected_output,
                parsed.value("retryable").is_some(),
            )
        })
        .transpose()?;
    let (evaluation, feedback_recorded, coding_feedback_value) =
        if let Some((result, recorded)) = coding_feedback {
            let value = feedback_value(&result);
            (result.evaluation_receipt().clone(), recorded, Some(value))
        } else {
            let (evaluation, recorded) =
                evaluate_and_append_execution(&store, &session, "local", &summary)?;
            (evaluation, recorded, None)
        };
    let evaluation_value = evaluation_json(&evaluation);
    let memory_evidence_recorded = record_execution_evidence(&store, &session, "local", &summary);
    let efficiency_recorded =
        record_execution_efficiency(&config, task_class, &summary, elapsed_millis(started));
    let wasm_resolution = wasm_gene_resolution(
        &wasm_gene_resolutions,
        summary.selected_harness(),
        summary.selected_gene(),
    )
    .map(wasm_resolution_json);
    let details = add_detail(
        add_optimization(
            run_details(
                &summary,
                session.id(),
                planning_model.as_deref(),
                evaluation_value.clone(),
            ),
            optimization,
            selected_provider,
        ),
        "feedback_recorded",
        feedback_recorded,
    );
    let details = coding_feedback_value
        .clone()
        .map(|value| add_detail(details.clone(), "coding_feedback", value))
        .unwrap_or(details);
    let details = wasm_resolution
        .clone()
        .map(|value| add_detail(details.clone(), "artifact_resolution", value))
        .unwrap_or(details);
    match summary.status() {
        RunStatus::Completed => {
            let data = add_planning(
                json!({
                "session_id": session.id(),
                "execution_id": summary.execution_id(),
                "harness_id": summary.selected_harness(),
                "gene_id": summary.selected_gene(),
                "status": "completed",
                    "elapsed_ms": elapsed_millis(started),
                    "output": summary.output().map(output_text),
                    "efficiency_recorded": efficiency_recorded,
                    "memory_evidence_recorded": memory_evidence_recorded,
                    "feedback_recorded": feedback_recorded,
                    "evaluation": evaluation_value,
                }),
                planning_model.as_deref(),
            );
            let data = coding_feedback_value
                .clone()
                .map(|value| add_detail(data.clone(), "coding_feedback", value))
                .unwrap_or(data);
            let data = wasm_resolution
                .clone()
                .map(|value| add_detail(data.clone(), "artifact_resolution", value))
                .unwrap_or(data);
            Ok(success(
                "run",
                add_optimization(data, optimization, optimized_provider.as_deref()),
                format!(
                    "Completed {} with {}",
                    summary.selected_gene(),
                    session.id()
                ),
            ))
        }
        RunStatus::Denied { reason } => Err(CliError::policy(reason.clone(), details)),
        RunStatus::ApprovalRequired { reason } => {
            let approval = create_approval(
                &approval_store,
                &summary,
                session.id(),
                session.principal_id(),
                &task,
                wasm_gene_resolution(
                    &wasm_gene_resolutions,
                    summary.selected_harness(),
                    summary.selected_gene(),
                )
                .map(|resolution| resolution.approval_subject.as_str()),
            )?;
            let details = add_detail(details, "approval_id", approval.id());
            Err(CliError::approval(reason.clone(), details))
        }
        RunStatus::Failed { code } => Err(CliError::execution(code.clone(), details)),
    }
}

pub(super) fn configured_harnesses(
    config: &RuntimeConfig,
    requested: Option<&str>,
    version: Option<&str>,
) -> Result<HarnessCatalog, CliError> {
    configured_runtime(config, requested, version).map(|(harnesses, _, _)| harnesses)
}

pub(crate) fn configured_service_runtime(
    config: &RuntimeConfig,
) -> Result<(HarnessCatalog, WasmExecutor), CliError> {
    configured_active_runtime(config).map(|(harnesses, wasm, _)| (harnesses, wasm))
}

fn configured_active_runtime(
    config: &RuntimeConfig,
) -> Result<(HarnessCatalog, WasmExecutor, WasmGeneResolutions), CliError> {
    let store = PackageStore::open(config.data_dir().join("packages.sqlite3"))
        .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    let artifact_catalog =
        ArtifactCatalog::open(config.data_dir().join("artifact-catalog.sqlite3"))
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    let bindings = store
        .bindings()
        .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    let mut active_harnesses = Vec::new();
    for binding in bindings {
        let Some(version) = binding.active_version() else {
            continue;
        };
        let package_id = PackageId::new(binding.id().to_owned()).map_err(|_| {
            CliError::execution(
                "active package binding has an invalid package ID",
                json!({"id": binding.id(), "version": version}),
            )
        })?;
        let record = store
            .get(&package_id, version)
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?
            .ok_or_else(|| {
                CliError::execution(
                    "active package binding references a missing package record",
                    json!({"id": binding.id(), "version": version}),
                )
            })?;
        if matches!(
            record.manifest().kind(),
            PackageKind::DomainHarness | PackageKind::MetaHarness
        ) {
            if record.state() != PackageState::Admitted {
                return Err(CliError::execution(
                    "active Harness binding is not admitted",
                    json!({
                        "id": record.manifest().id(),
                        "version": record.manifest().version(),
                        "state": record.state().as_str(),
                    }),
                ));
            }
            active_harnesses.push(record);
        }
    }

    let mut harnesses = HarnessCatalog::builtins();
    let mut wasm = WasmExecutor::new();
    let mut wasm_gene_resolutions = BTreeMap::new();
    for record in active_harnesses
        .iter()
        .filter(|record| record.manifest().kind() == PackageKind::DomainHarness)
    {
        let (genes, resolutions) =
            package_wasm_genes(&store, &artifact_catalog, record.manifest(), &mut wasm)?;
        for (key, resolution) in resolutions {
            if wasm_gene_resolutions
                .insert(key.clone(), resolution)
                .is_some()
            {
                return Err(CliError::execution(
                    "active Harness catalog contains a duplicate Gene resolution",
                    json!({"harness_id": key.0, "gene_id": key.1}),
                ));
            }
        }
        harnesses = if replaceable_builtin_harness_kind(record.manifest().id().as_str())
            == Some(HarnessKind::Domain)
        {
            harnesses
                .replace_declarative_domain_genes(record.manifest(), genes)
                .map_err(|error| CliError::execution(error.to_string(), json!({})))?
        } else {
            harnesses
                .with_declarative_domain_genes(record.manifest(), genes)
                .map_err(|error| CliError::execution(error.to_string(), json!({})))?
        };
    }
    for record in active_harnesses
        .iter()
        .filter(|record| record.manifest().kind() == PackageKind::MetaHarness)
    {
        let composition = record
            .manifest()
            .meta_composition()
            .expect("admitted Meta Harness has a composition");
        for domain in composition.allowed_domains() {
            if harnesses.find(domain).is_none() {
                return Err(CliError::execution(
                    "active Meta Harness references an unavailable Domain Harness",
                    json!({
                        "id": record.manifest().id(),
                        "version": record.manifest().version(),
                        "domain": domain,
                    }),
                ));
            }
        }
        harnesses = if replaceable_builtin_harness_kind(record.manifest().id().as_str())
            == Some(HarnessKind::Meta)
        {
            harnesses
                .replace_declarative_meta(record.manifest())
                .map_err(|error| CliError::execution(error.to_string(), json!({})))?
        } else {
            harnesses
                .with_declarative_meta(record.manifest())
                .map_err(|error| CliError::execution(error.to_string(), json!({})))?
        };
    }
    Ok((harnesses, wasm, wasm_gene_resolutions))
}

fn configured_runtime(
    config: &RuntimeConfig,
    requested: Option<&str>,
    version: Option<&str>,
) -> Result<(HarnessCatalog, WasmExecutor, WasmGeneResolutions), CliError> {
    let (harnesses, wasm, resolutions) = configured_active_runtime(config)?;
    let Some(requested) = requested else {
        return Ok((harnesses, wasm, resolutions));
    };
    let requested = canonical_harness_id(requested);
    let harness_id = HarnessId::new(requested.to_owned())
        .map_err(|_| CliError::usage("Harness ID is invalid"))?;
    if let Some(harness) = harnesses.find(&harness_id) {
        if let Some(version) = version
            && version != harness.manifest().version()
        {
            return Err(CliError::usage(format!(
                "active Harness '{}' is version {}, not {}",
                requested,
                harness.manifest().version(),
                version
            )));
        }
        return Ok((harnesses, wasm, resolutions));
    }

    Err(CliError::policy(
        "the requested Harness is not active",
        json!({
            "id": requested,
            "version": version,
            "hint": "admit and enable an exact Domain or Meta Harness package first",
        }),
    ))
}

fn package_wasm_genes(
    store: &PackageStore,
    artifact_catalog: &ArtifactCatalog,
    harness: &PackageManifest,
    wasm: &mut WasmExecutor,
) -> Result<PackageWasmGenes, CliError> {
    let mut genes: Vec<Box<dyn Gene>> = Vec::new();
    let mut approval_subjects = BTreeMap::new();
    for dependency in harness.dependencies() {
        let Some(record) = store
            .get(dependency.id(), dependency.version())
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?
        else {
            continue;
        };
        if record.state() != PackageState::Installed
            || record.manifest().kind() != PackageKind::Gene
            || !store
                .is_enabled(dependency.id(), dependency.version())
                .map_err(|error| CliError::execution(error.to_string(), json!({})))?
        {
            return Err(CliError::execution(
                "Domain Harness dependency is not an enabled Gene package",
                json!({
                    "id": dependency.id(),
                    "version": dependency.version(),
                }),
            ));
        }
        let base_artifact = ArtifactId::new(record.manifest().content_hash())
            .map_err(|_| CliError::execution("Gene artifact identity is invalid", json!({})))?;
        let resolved_artifact = artifact_catalog
            .resolve(&base_artifact)
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
        let (resolved_record, artifact) = store
            .load_artifact_by_id(&resolved_artifact)
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?
            .ok_or_else(|| {
                CliError::execution(
                    "resolved Gene artifact is unavailable",
                    json!({
                        "base_artifact": base_artifact,
                        "resolved_artifact": resolved_artifact,
                    }),
                )
            })?;
        if resolved_record.state() != PackageState::Installed
            || resolved_record.manifest().kind() != PackageKind::Gene
            || !store
                .is_enabled(
                    resolved_record.manifest().id(),
                    resolved_record.manifest().version(),
                )
                .map_err(|error| CliError::execution(error.to_string(), json!({})))?
        {
            return Err(CliError::execution(
                "resolved artifact is not an enabled Gene package",
                json!({
                    "base_artifact": base_artifact,
                    "resolved_artifact": resolved_artifact,
                    "kind": resolved_record.manifest().kind().as_str(),
                    "state": resolved_record.state().as_str(),
                }),
            ));
        }
        match wasm.content_hash(record.manifest().id().as_str(), record.manifest().version()) {
            Some(content_hash) if content_hash == resolved_record.manifest().content_hash() => {}
            Some(content_hash) => {
                return Err(CliError::execution(
                    "enabled Harnesses resolve the same Gene identity to different artifacts",
                    json!({
                        "id": record.manifest().id(),
                        "version": record.manifest().version(),
                        "registered_artifact": content_hash,
                        "resolved_artifact": resolved_record.manifest().content_hash(),
                    }),
                ));
            }
            None => wasm
                .register_resolved(record.manifest(), resolved_record.manifest(), &artifact)
                .map_err(|error| CliError::execution(error.to_string(), json!({})))?,
        }
        approval_subjects.insert(
            (
                harness.id().as_str().to_owned(),
                record.manifest().id().as_str().to_owned(),
            ),
            WasmGeneResolution {
                base_artifact: base_artifact.clone(),
                resolved_artifact: resolved_artifact.clone(),
                approval_subject: wasm_approval_subject(
                    harness,
                    record.manifest(),
                    resolved_record.manifest(),
                ),
            },
        );
        genes.push(Box::new(
            WasmGene::from_resolved_package(record.manifest(), resolved_record.manifest())
                .map_err(|error| CliError::execution(error.to_string(), json!({})))?,
        ));
    }
    Ok((genes, approval_subjects))
}

fn wasm_gene_resolution<'a>(
    resolutions: &'a WasmGeneResolutions,
    harness_id: &HarnessId,
    gene_id: &GeneId,
) -> Option<&'a WasmGeneResolution> {
    resolutions.get(&(harness_id.as_str().to_owned(), gene_id.as_str().to_owned()))
}

fn wasm_resolution_json(resolution: &WasmGeneResolution) -> Value {
    json!({
        "base_artifact": resolution.base_artifact,
        "resolved_artifact": resolution.resolved_artifact,
        "replacement_active": resolution.base_artifact != resolution.resolved_artifact,
        "snapshot": "execution_profile",
        "runtime_authority_changed": false,
    })
}

fn wasm_approval_subject(
    harness: &PackageManifest,
    base_gene: &PackageManifest,
    resolved_gene: &PackageManifest,
) -> String {
    if base_gene.content_hash() == resolved_gene.content_hash() {
        format!(
            "execute package Gene {}@{} (publisher {}, artifact {}) through Harness {}@{} (publisher {})",
            base_gene.id(),
            base_gene.version(),
            base_gene.publisher(),
            base_gene.content_hash(),
            harness.id(),
            harness.version(),
            harness.publisher(),
        )
    } else {
        format!(
            "execute package Gene {}@{} (publisher {}, base artifact {}) using active admitted replacement {}@{} (publisher {}, resolved artifact {}) through Harness {}@{} (publisher {}); runtime authority unchanged",
            base_gene.id(),
            base_gene.version(),
            base_gene.publisher(),
            base_gene.content_hash(),
            resolved_gene.id(),
            resolved_gene.version(),
            resolved_gene.publisher(),
            resolved_gene.content_hash(),
            harness.id(),
            harness.version(),
            harness.publisher(),
        )
    }
}

fn canonical_harness_id(value: &str) -> &str {
    match value {
        "coding" => CODING_HARNESS_ID,
        "research" => RESEARCH_HARNESS_ID,
        "design" => DESIGN_HARNESS_ID,
        "operations" => OPERATIONS_HARNESS_ID,
        "security" => SECURITY_HARNESS_ID,
        "debugging" => DEBUGGING_HARNESS_ID,
        "data" => DATA_HARNESS_ID,
        value => value,
    }
}

pub(super) fn require_runnable_harness(
    harnesses: &HarnessCatalog,
    requested: Option<&str>,
) -> Result<(), CliError> {
    let Some(requested) = requested else {
        return Ok(());
    };
    let harness_id = HarnessId::new(canonical_harness_id(requested).to_owned())
        .map_err(|_| CliError::usage("Harness ID is invalid"))?;
    let harness = harnesses
        .find(&harness_id)
        .ok_or_else(|| CliError::execution("requested harness is not supported", json!({})))?;
    if harness.is_runnable() {
        return Ok(());
    }
    Err(CliError::execution(
        "requested harness is not runnable",
        json!({
            "harness_id": harness.manifest().id(),
            "kind": harness.manifest().kind().as_str(),
        }),
    ))
}

fn acquire_agent_lease(
    config: &RuntimeConfig,
    session: &Session,
    max_tool_calls: u32,
) -> Result<ActiveAgentLease, CliError> {
    let now = timestamp().as_unix_seconds();
    let fleet =
        FleetEngine::open(config.data_dir().join("fleet.sqlite3")).map_err(fleet_runtime_error)?;
    fleet.expire_leases(now).map_err(fleet_runtime_error)?;
    let node = FleetNode::new(
        AGENT_FLEET_NODE_ID,
        env!("CARGO_PKG_VERSION"),
        "cli",
        vec!["agent.execute".to_owned()],
        now,
    )
    .map_err(fleet_runtime_error)?;
    match fleet.register_node(&node) {
        Ok(_) | Err(FleetError::NodeAlreadyRegistered) => {}
        Err(error) => return Err(fleet_runtime_error(error)),
    }
    let sequence = NEXT_AGENT_LEASE.fetch_add(1, Ordering::Relaxed);
    let lease_id = format!(
        "agent-{}-{}-{}-{}",
        session.id(),
        std::process::id(),
        now,
        sequence
    );
    fleet
        .acquire_lease(
            lease_id.clone(),
            AGENT_FLEET_NODE_ID,
            format!("agent:{}", session.id()),
            FleetBudget::new(
                0,
                u64::from(max_tool_calls),
                AGENT_LEASE_DURATION_SECONDS,
                0,
            ),
            now,
            AGENT_LEASE_DURATION_SECONDS,
        )
        .map_err(fleet_runtime_error)?;
    let fence = match fleet.acquire_fence(
        format!("agent-execution:{}", session.id()),
        AGENT_FLEET_NODE_ID,
        now,
        AGENT_LEASE_DURATION_SECONDS,
    ) {
        Ok(fence) => fence,
        Err(error) => {
            let _ = fleet.release_lease(&lease_id);
            return Err(fleet_runtime_error(error));
        }
    };
    Ok(ActiveAgentLease {
        fleet,
        lease_id,
        fence,
    })
}

fn fleet_runtime_error(error: FleetError) -> CliError {
    CliError::internal(error.to_string(), json!({}))
}

pub(super) fn execute_agent_core(
    config: &RuntimeConfig,
    controller: &ExecutionController,
    session: &Session,
    store: &SessionStore,
    approval_store: &ApprovalStore,
    options: AgentOptions<'_>,
) -> Result<CommandResult, CliError> {
    let skill_context = active_skill_context(config)?;
    let model = options
        .model_override
        .or_else(|| {
            options
                .provider_name
                .and_then(|name| config.provider_profile(name).map(|profile| profile.model()))
        })
        .or(config.provider_model())
        .unwrap_or("default");
    let provider = configured_provider_for(config, model, "agent mode", options.provider_name)?;
    let l1_evidence = store
        .l1_evidence_context(
            session.id(),
            session.principal_id(),
            session.tenant_id(),
            session.workspace_id(),
            provider.manifest().id().as_str(),
        )
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let mut loop_engine = AgentLoop::new(options.max_turns, options.max_tool_calls)
        .and_then(|engine| engine.with_context_cache(config.data_dir().join("context-cache.json")))
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let active_lease = acquire_agent_lease(config, session, options.max_tool_calls)?;
    let started = Instant::now();
    let (lats_metrics, lats_escalated) = if options.strategy == Some("lats") {
        let rollouts = options.lats_rollouts.unwrap_or(10);
        let depth = options.lats_depth.unwrap_or(4);
        let puct_c = options.puct_c.unwrap_or(1.4);
        let ws = config.workspace_dir();
        let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
        let decision_path = if ws.join(".pandora/model_decision.pnn").exists() {
            ws.join(".pandora/model_decision.pnn")
        } else if cwd.join(".pandora/model_decision.pnn").exists() {
            cwd.join(".pandora/model_decision.pnn")
        } else {
            ws.join(".pandora/model_decision.pnn")
        };
        let tropical_driver = if decision_path.exists() {
            let driver = pandora_runtime::decision_engine::TropicalDecisionDriver::from_pnn_path(
                &decision_path,
            );
            if driver.has_loaded_network() {
                driver
            } else {
                pandora_runtime::decision_engine::TropicalDecisionDriver::calibrated()
            }
        } else {
            pandora_runtime::decision_engine::TropicalDecisionDriver::calibrated()
        };
        let escalation_threshold = options
            .escalation_threshold
            .unwrap_or_else(|| tropical_driver.uncertainty_threshold());
        let tropical_driver = std::sync::Arc::new(tropical_driver);
        let budget = pandora_runtime::StrategyBudget::new(
            depth,
            rollouts,
            100_000,
            options.max_tool_calls,
            60,
            10_000_000,
        )
        .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
        let mut lats_cfg = pandora_runtime::LatsLoopConfig {
            budget,
            puct_c,
            escalation_threshold,
            tropical_driver: std::sync::Arc::clone(&tropical_driver),
            auto_calibrate_threshold: options.auto_calibrate,
            enable_memo: true,
        };
        if let Some(ref dpo_out) = options.dpo_output {
            lats_cfg = lats_cfg.with_dpo_output_path(dpo_out.clone());
        }
        loop_engine = loop_engine
            .with_lats(lats_cfg)
            .with_telemetry_path(config.data_dir().join("cockpit_telemetry.json"));
        let lats_engine =
            pandora_runtime::LatsEngine::new_with_tropical(budget, tropical_driver.clone())
                .with_puct(puct_c)
                .with_escalation_threshold(escalation_threshold);
        let actions = [0usize, 1, 2];
        let labels = ["allow", "require_confirm", "reject"];
        let priors = tropical_driver
            .evaluate_action_priors(options.task, "", &labels)
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
        let mut sorted = priors.clone();
        sorted.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
        let margin = sorted.first().copied().unwrap_or(0.0) - sorted.get(1).copied().unwrap_or(0.0);
        let entropy =
            pandora_runtime::decision_engine::TropicalDecisionDriver::normalized_entropy(&priors);
        let escalated = lats_engine.should_escalate_with_entropy(margin, entropy);
        let search_result = lats_engine
            .search_with_tropical(options.task, &actions, &labels)
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
        (Some(search_result.metrics), escalated)
    } else {
        (None, false)
    };
    let result = match options.approval_id {
        Some(approval_id) => {
            let mut approval_context = AgentApprovalContext::new(
                session.clone(),
                approval_store,
                approval_id,
                timestamp(),
            )
            .with_l1_evidence(Some(&l1_evidence))
            .with_session_store(store);
            if let Some(control) = options.control {
                approval_context = approval_context.with_control(control);
            }
            if let Some(profile) = options.tool_profile {
                approval_context = approval_context.with_tool_profile(profile);
            }
            if let Some(ref tools) = options.explicit_tools {
                approval_context = approval_context.with_explicit_tools(tools.clone());
            }
            loop_engine.run_with_history_and_approval_and_skill_context(
                provider.as_ref(),
                controller,
                options.history,
                approval_context,
                skill_context.as_deref(),
                options.task,
            )
        }
        None => {
            let mut request =
                AgentRunRequest::new(session.clone(), options.history, options.task, timestamp())
                    .with_skill_context(skill_context.as_deref())
                    .with_l1_evidence(Some(&l1_evidence))
                    .with_session_store(store);
            if let Some(control) = options.control {
                request = request.with_control(control);
            }
            if let Some(harness) = options.trusted_harness {
                request = request.with_trusted_harness(harness.clone());
            }
            if let Some(profile) = options.tool_profile {
                request = request.with_tool_profile(profile);
            }
            if let Some(tools) = options.explicit_tools {
                request = request.with_explicit_tools(tools);
            }
            loop_engine.run_with_request(provider.as_ref(), controller, request)
        }
    };
    active_lease
        .assert_current(timestamp().as_unix_seconds())
        .map_err(fleet_runtime_error)?;
    match result {
        Ok(summary) => {
            let (evaluations, feedback_recorded) = evaluate_and_append_runs(
                store,
                session,
                provider.manifest().id().as_str(),
                summary.runs(),
            )?;
            let efficiency_recorded =
                record_agent_efficiency(config, session, options.task_class, &summary, true);
            store
                .save_agent_transcript(
                    session.id(),
                    session.principal_id(),
                    session.tenant_id(),
                    session.workspace_id(),
                    summary.messages(),
                )
                .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
            let run_count = summary.runs().len();
            let mut memory_evidence_recorded = 0;
            for run in summary.runs() {
                if record_execution_evidence(store, session, provider.manifest().id().as_str(), run)
                {
                    memory_evidence_recorded += 1;
                }
            }
            let lats_json = aggregate_lats_metrics_json(
                lats_metrics.as_ref(),
                lats_escalated,
                summary.lats_telemetry(),
                summary.pnn_hot_reloads(),
                summary.active_pnn_digest(),
                summary.lats_memo_hits(),
            );
            let (total_rollouts, max_depth, best_val) =
                aggregate_lats_summary(lats_metrics.as_ref(), summary.lats_telemetry());
            Ok(success(
                "run",
                json!({
                    "agent": true,
                    "session_id": session.id(),
                    "status": "completed",
                    "strategy": options.strategy.unwrap_or("react"),
                    "lats_metrics": lats_json,
                    "turns": summary.turns(),
                    "tool_calls": summary.tool_calls(),
                    "turn_budget": options.max_turns,
                    "tool_budget": options.max_tool_calls,
                    "elapsed_ms": elapsed_millis(started),
                    "provider_calls": summary.provider_receipts().len(),
                    "provider_metrics": provider_metrics_json(summary.provider_metrics()),
                    "context": {
                        "included": summary.context_receipt().included_ids(),
                        "dropped": summary.context_receipt().dropped_ids(),
                        "token_cost": summary.context_receipt().token_cost(),
                        "cacheable": summary.context_receipt().cacheable(),
                        "manifest_digest": summary.context_receipt().manifest_digest(),
                        "projection_version": summary.context_receipt().projection_version(),
                        "provenance_complete": summary.context_receipt().provenance_complete(),
                        "cache_disposition": summary.context_receipt().cache_disposition().as_str(),
                    },
                    "output": summary.final_text(),
                    "usage": usage_json(summary.usage()),
                    "runs": run_count,
                    "efficiency_recorded": efficiency_recorded,
                    "memory_evidence_recorded": memory_evidence_recorded,
                    "feedback_recorded": feedback_recorded,
                    "evaluations": evaluations_json(&evaluations),
                    "optimization": optimization_value(
                        options.optimization,
                        options.provider_name,
                    ),
                }),
                if options.strategy == Some("lats") {
                    format!(
                        "Completed agent task in {} [strategy: lats, rollouts: {}, depth: {}, best_value: {:.2}]",
                        session.id(),
                        total_rollouts,
                        max_depth,
                        best_val,
                    )
                } else {
                    format!("Completed agent task in {}", session.id())
                },
            ))
        }
        Err(AgentLoopError::ApprovalRequired { reason, summary }) => {
            let (evaluations, feedback_recorded) = evaluate_and_append_runs(
                store,
                session,
                provider.manifest().id().as_str(),
                summary.runs(),
            )?;
            let _ = record_agent_efficiency(config, session, options.task_class, &summary, false);
            store
                .save_agent_transcript(
                    session.id(),
                    session.principal_id(),
                    session.tenant_id(),
                    session.workspace_id(),
                    summary.messages(),
                )
                .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
            let run = summary.runs().last().ok_or_else(|| {
                CliError::internal("approval request has no execution summary", json!({}))
            })?;
            for run in summary.runs() {
                let _ = record_execution_evidence(
                    store,
                    session,
                    provider.manifest().id().as_str(),
                    run,
                );
            }
            let approval = create_approval(
                approval_store,
                run,
                session.id(),
                session.principal_id(),
                options.task,
                None,
            )?;
            Err(CliError::approval(
                reason,
                json!({
                    "agent": true,
                    "session_id": session.id(),
                    "strategy": options.strategy.unwrap_or("react"),
                    "lats_metrics": aggregate_lats_metrics_json(
                        lats_metrics.as_ref(),
                        lats_escalated,
                        summary.lats_telemetry(),
                        summary.pnn_hot_reloads(),
                        summary.active_pnn_digest(),
                        summary.lats_memo_hits(),
                    ),
                    "turns": summary.turns(),
                    "tool_calls": summary.tool_calls(),
                    "turn_budget": options.max_turns,
                    "tool_budget": options.max_tool_calls,
                    "approval_id": approval.id(),
                    "provider_metrics": provider_metrics_json(summary.provider_metrics()),
                    "feedback_recorded": feedback_recorded,
                    "evaluations": evaluations_json(&evaluations),
                    "context": {
                        "included": summary.context_receipt().included_ids(),
                        "dropped": summary.context_receipt().dropped_ids(),
                        "token_cost": summary.context_receipt().token_cost(),
                        "cacheable": summary.context_receipt().cacheable(),
                        "manifest_digest": summary.context_receipt().manifest_digest(),
                        "projection_version": summary.context_receipt().projection_version(),
                        "provenance_complete": summary.context_receipt().provenance_complete(),
                        "cache_disposition": summary.context_receipt().cache_disposition().as_str(),
                    },
                    "optimization": optimization_value(
                        options.optimization,
                        options.provider_name,
                    ),
                }),
            ))
        }
        Err(AgentLoopError::ControlledStop { reason, summary }) => {
            let (evaluations, feedback_recorded) = evaluate_and_append_runs(
                store,
                session,
                provider.manifest().id().as_str(),
                summary.runs(),
            )?;
            let efficiency_recorded =
                record_agent_efficiency(config, session, options.task_class, &summary, false);
            store
                .save_agent_transcript(
                    session.id(),
                    session.principal_id(),
                    session.tenant_id(),
                    session.workspace_id(),
                    summary.messages(),
                )
                .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
            let mut memory_evidence_recorded = 0;
            for run in summary.runs() {
                if record_execution_evidence(store, session, provider.manifest().id().as_str(), run)
                {
                    memory_evidence_recorded += 1;
                }
            }
            Err(CliError {
                code: "agent_controlled_stop",
                message: reason.to_string(),
                details: json!({
                    "agent": true,
                    "session_id": session.id(),
                    "strategy": options.strategy.unwrap_or("react"),
                    "lats_metrics": aggregate_lats_metrics_json(
                        lats_metrics.as_ref(),
                        lats_escalated,
                        summary.lats_telemetry(),
                        summary.pnn_hot_reloads(),
                        summary.active_pnn_digest(),
                        summary.lats_memo_hits(),
                    ),
                    "resume": {
                        "session_id": session.id(),
                        "next": "rerun pandora run --agent with --session <session_id> to continue this persisted transcript"
                    },
                    "reason": controlled_stop_reason(reason),
                    "outcome_known": controlled_stop_outcome_known(reason),
                    "turns": summary.turns(),
                    "tool_calls": summary.tool_calls(),
                    "turn_budget": options.max_turns,
                    "tool_budget": options.max_tool_calls,
                    "provider_calls": summary.provider_receipts().len(),
                    "provider_metrics": provider_metrics_json(summary.provider_metrics()),
                    "provider_receipts": effect_receipts_json(summary.provider_receipts()),
                    "context": {
                        "included": summary.context_receipt().included_ids(),
                        "dropped": summary.context_receipt().dropped_ids(),
                        "token_cost": summary.context_receipt().token_cost(),
                        "cacheable": summary.context_receipt().cacheable(),
                        "manifest_digest": summary.context_receipt().manifest_digest(),
                        "projection_version": summary.context_receipt().projection_version(),
                        "provenance_complete": summary.context_receipt().provenance_complete(),
                        "cache_disposition": summary.context_receipt().cache_disposition().as_str(),
                    },
                    "usage": usage_json(summary.usage()),
                    "runs": summary.runs().len(),
                    "efficiency_recorded": efficiency_recorded,
                    "memory_evidence_recorded": memory_evidence_recorded,
                    "feedback_recorded": feedback_recorded,
                    "evaluations": evaluations_json(&evaluations),
                    "optimization": optimization_value(
                        options.optimization,
                        options.provider_name,
                    ),
                }),
                exit_code: 50,
            })
        }
        Err(error) => {
            let _ = record_agent_failure(
                config,
                session,
                options.task_class,
                provider.as_ref(),
                elapsed_millis(started),
            );
            Err(agent_error(error))
        }
    }
}

fn controlled_stop_outcome_known(reason: AgentControlStop) -> bool {
    !matches!(
        reason,
        AgentControlStop::FenceLost | AgentControlStop::CancellationStateUnavailable
    )
}

fn controlled_stop_reason(reason: AgentControlStop) -> &'static str {
    match reason {
        AgentControlStop::Cancelled => "cancelled",
        AgentControlStop::CancellationStateUnavailable => "cancellation_state_unavailable",
        AgentControlStop::FenceLost => "fence_lost",
        AgentControlStop::TokenBudgetExceeded => "token_budget_exceeded",
        AgentControlStop::DurationBudgetExceeded => "duration_budget_exceeded",
    }
}

fn effect_receipts_json(receipts: &[pandora_types::EffectReceipt]) -> Value {
    json!(
        receipts
            .iter()
            .map(|receipt| {
                let outcome = match receipt.outcome() {
                    pandora_types::EffectOutcome::Succeeded => json!({"status": "succeeded"}),
                    pandora_types::EffectOutcome::Failed { code } => {
                        json!({"status": "failed", "code": code})
                    }
                    pandora_types::EffectOutcome::Denied { reason } => {
                        json!({"status": "denied", "reason": reason})
                    }
                };
                json!({
                    "receipt_id": receipt.receipt_id().as_str(),
                    "outcome": outcome,
                })
            })
            .collect::<Vec<_>>()
    )
}

fn aggregate_lats_summary(
    pre_loop: Option<&pandora_runtime::LatsSearchMetrics>,
    telemetry: &[pandora_runtime::LatsTurnTelemetry],
) -> (u32, u32, f64) {
    let turn_rollouts: u32 = telemetry
        .iter()
        .fold(0u32, |acc, t| acc.saturating_add(t.rollouts));
    let total_rollouts = pre_loop
        .map(|m| m.rollouts)
        .unwrap_or(0)
        .saturating_add(turn_rollouts);
    let max_depth = telemetry
        .iter()
        .map(|t| t.max_depth_reached)
        .fold(pre_loop.map(|m| m.max_depth_reached).unwrap_or(0), u32::max);
    let best_value = pre_loop.map(|m| m.best_value).unwrap_or_else(|| {
        telemetry
            .iter()
            .map(|t| t.best_value())
            .filter(|v| v.is_finite())
            .fold(0.0f64, f64::max)
    });
    (total_rollouts, max_depth, best_value)
}

fn aggregate_lats_metrics_json(
    pre_loop: Option<&pandora_runtime::LatsSearchMetrics>,
    pre_escalated: bool,
    telemetry: &[pandora_runtime::LatsTurnTelemetry],
    pnn_hot_reloads: u32,
    active_pnn_digest: Option<&str>,
    lats_memo_hits: u64,
) -> Value {
    if pre_loop.is_none() && telemetry.is_empty() {
        return Value::Null;
    }
    let (rollouts, max_depth_reached, best_value) = aggregate_lats_summary(pre_loop, telemetry);
    let turn_rollouts: u32 = telemetry
        .iter()
        .fold(0u32, |acc, t| acc.saturating_add(t.rollouts));
    let turn_escalations = telemetry.iter().filter(|t| t.escalated).count();
    let nodes_created = pre_loop
        .map(|m| m.nodes_created)
        .unwrap_or(0)
        .saturating_add(
            telemetry
                .iter()
                .fold(0u64, |acc, t| acc.saturating_add(t.nodes_created)),
        );
    let best_action = pre_loop
        .and_then(|m| m.best_action)
        .or_else(|| telemetry.last().and_then(|t| t.best_action));
    let escalated = pre_escalated || telemetry.iter().any(|t| t.escalated);
    let dpo_pairs_emitted: usize = telemetry.iter().filter(|t| t.dpo_pair_emitted).count();
    let memo_hits: usize = telemetry.iter().filter(|t| t.memo_hit).count();
    let turns_json: Vec<Value> = telemetry
        .iter()
        .map(|t| {
            json!({
                "turn": t.turn,
                "tool_name": t.tool_name,
                "escalated": t.escalated,
                "rollouts": t.rollouts,
                "max_depth_reached": t.max_depth_reached,
                "nodes_created": t.nodes_created,
                "best_action": t.best_action,
                "best_value": t.best_value(),
                "reflex_action": t.reflex_action,
                "dpo_pair_emitted": t.dpo_pair_emitted,
                "memo_hit": t.memo_hit,
            })
        })
        .collect();
    json!({
        "rollouts": rollouts,
        "max_depth_reached": max_depth_reached,
        "nodes_created": nodes_created,
        "best_action": best_action,
        "best_value": best_value,
        "escalated": escalated,
        "turn_rollouts": turn_rollouts,
        "turn_escalations": turn_escalations,
        "dpo_pairs_emitted": dpo_pairs_emitted,
        "memo_hits": memo_hits,
        "pnn_hot_reloads": pnn_hot_reloads,
        "active_pnn_digest": active_pnn_digest,
        "lats_memo_hits": lats_memo_hits,
        "turns": turns_json,
    })
}

const PLANNER_TEMPLATE_TARGET: &str = "planner.system";
const ACTIVE_SKILLS_TARGET: &str = "skills.active_context";

fn governed_text(
    config: &RuntimeConfig,
    kind: ResearchArtifactKind,
    target_id: &str,
    base: &str,
) -> Result<String, CliError> {
    let base_artifact = ArtifactId::new(pandora_types::hash_artifact(base.as_bytes()))
        .map_err(|_| CliError::internal("governed artifact identity is invalid", json!({})))?;
    let catalog = ArtifactCatalog::open(config.data_dir().join("artifact-catalog.sqlite3"))
        .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    let resolved = catalog
        .resolve(&base_artifact)
        .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    if resolved == base_artifact {
        return Ok(base.to_owned());
    }
    let research =
        ResearchArtifactStore::open(config.data_dir().join("research-artifacts.sqlite3"))
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    let bytes = research.load_artifact(&resolved, kind, target_id)
        .map_err(|error| CliError::execution(error.to_string(), json!({})))?
        .ok_or_else(|| CliError::execution("active governed artifact is unavailable", json!({"kind": kind.as_str(), "target_id": target_id, "base_artifact": base_artifact, "resolved_artifact": resolved})))?;
    String::from_utf8(bytes).map_err(|_| {
        CliError::execution(
            "active governed text artifact is not UTF-8",
            json!({"kind": kind.as_str(), "target_id": target_id}),
        )
    })
}

fn planner_template(config: &RuntimeConfig) -> Result<String, CliError> {
    governed_text(
        config,
        ResearchArtifactKind::Prompt,
        PLANNER_TEMPLATE_TARGET,
        "You are Pandora's planning layer. Return only JSON with one string field named task. The task must use exactly one bounded format: read:<path>, search:<query>, review:<path>, patch:<path>:<content>, or verify. Do not return shell commands, credentials, additional fields, or paths outside the workspace.",
    )
}

fn governed_routing(
    config: &RuntimeConfig,
    task_class: &str,
) -> Result<(Option<String>, Option<EfficiencyObjective>), CliError> {
    let base =
        json!({"task_class": task_class, "preferred_harness": null, "provider_objective": null})
            .to_string();
    let text = governed_text(
        config,
        ResearchArtifactKind::Workflow,
        &format!("routing.{task_class}"),
        &base,
    )?;
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| CliError::execution("active workflow is not valid JSON", json!({})))?;
    let object = value
        .as_object()
        .ok_or_else(|| CliError::execution("active workflow is not an object", json!({})))?;
    if object.len() != 3
        || !object.contains_key("preferred_harness")
        || !object.contains_key("provider_objective")
        || object.get("task_class").and_then(Value::as_str) != Some(task_class)
    {
        return Err(CliError::execution(
            "active workflow exceeds the governed routing surface",
            json!({"task_class": task_class}),
        ));
    }
    let harness = match object.get("preferred_harness") {
        Some(Value::Null) | None => None,
        Some(Value::String(value)) if is_builtin_harness(value) => Some(value.clone()),
        _ => {
            return Err(CliError::execution(
                "workflow requested a non-built-in harness",
                json!({}),
            ));
        }
    };
    let objective = match object.get("provider_objective") {
        Some(Value::Null) | None => None,
        Some(Value::String(value)) => Some(parse_objective(value)?),
        _ => {
            return Err(CliError::execution(
                "workflow provider objective is invalid",
                json!({}),
            ));
        }
    };
    Ok((harness, objective))
}

fn is_builtin_harness(value: &str) -> bool {
    matches!(
        canonical_harness_id(value),
        CODING_HARNESS_ID
            | RESEARCH_HARNESS_ID
            | DESIGN_HARNESS_ID
            | OPERATIONS_HARNESS_ID
            | SECURITY_HARNESS_ID
            | DEBUGGING_HARNESS_ID
            | DATA_HARNESS_ID
    )
}

pub(super) fn active_skill_context(config: &RuntimeConfig) -> Result<Option<String>, CliError> {
    let root = config.data_dir().join("skills");
    let metadata = match fs::symlink_metadata(&root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => {
            return Err(CliError::configuration(
                "could not inspect the Skill directory",
                json!({"root": root}),
            ));
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_dir() {
        return Err(CliError::configuration(
            "Skill directory is not a regular directory",
            json!({"root": root}),
        ));
    }
    let context = SkillEngine::discover(root)
        .and_then(|engine| engine.active_context())
        .map_err(|error: SkillError| {
            CliError::execution(
                "enabled Skill context is unavailable",
                json!({"error": error.to_string()}),
            )
        })?;
    context
        .map(|base| {
            governed_text(
                config,
                ResearchArtifactKind::Skill,
                ACTIVE_SKILLS_TARGET,
                &base,
            )
        })
        .transpose()
}

pub(super) struct AgentOptions<'a> {
    pub task: &'a str,
    pub task_class: &'a str,
    pub history: Vec<ChatMessage>,
    pub approval_id: Option<&'a str>,
    pub model_override: Option<&'a str>,
    pub provider_name: Option<&'a str>,
    pub optimization: Option<EfficiencyObjective>,
    pub max_turns: u32,
    pub max_tool_calls: u32,
    pub control: Option<&'a dyn pandora_runtime::AgentRunControl>,
    pub trusted_harness: Option<&'a HarnessId>,
    pub strategy: Option<&'a str>,
    pub lats_rollouts: Option<u32>,
    pub lats_depth: Option<u32>,
    pub puct_c: Option<f64>,
    pub escalation_threshold: Option<f64>,
    pub tool_profile: Option<pandora_runtime::ToolProfile>,
    pub explicit_tools: Option<Vec<String>>,
    pub auto_calibrate: Option<usize>,
    pub dpo_output: Option<std::path::PathBuf>,
}

fn parse_agent_budget(
    value: Option<&str>,
    name: &str,
    default: u32,
    maximum: u32,
) -> Result<u32, CliError> {
    let Some(value) = value else {
        return Ok(default);
    };
    let budget = value.parse::<u32>().map_err(|_| {
        CliError::usage(format!(
            "--{name} must be an integer between 1 and {maximum}"
        ))
    })?;
    if budget == 0 || budget > maximum {
        return Err(CliError::usage(format!(
            "--{name} must be an integer between 1 and {maximum}"
        )));
    }
    Ok(budget)
}

fn record_coding_feedback(
    store: &SessionStore,
    session: &Session,
    summary: &pandora_runtime::RunSummary,
    expected_output: &str,
    retryable: bool,
) -> Result<(pandora_runtime::CodingFeedbackResult, bool), CliError> {
    if summary.events().is_empty() {
        return Err(CliError::execution(
            "coding feedback requires a recorded execution event",
            json!({"execution_id": summary.execution_id()}),
        ));
    }
    let output = summary.output().ok_or_else(|| {
        CliError::execution(
            "coding feedback requires execution output",
            json!({"execution_id": summary.execution_id()}),
        )
    })?;
    let output = std::str::from_utf8(output).map_err(|_| {
        CliError::execution(
            "coding feedback requires UTF-8 execution output",
            json!({"execution_id": summary.execution_id()}),
        )
    })?;
    let output = output
        .strip_suffix("\r\n")
        .or_else(|| output.strip_suffix('\n'))
        .unwrap_or(output);
    let output = bounded_text(output, MAX_FEEDBACK_TEXT_BYTES, "execution output")?;
    let expected_output =
        bounded_text(expected_output, MAX_FEEDBACK_TEXT_BYTES, "expected output")?;
    let policy_violations = summary
        .events()
        .iter()
        .filter(|event| event.event_type() == EventType::PolicyDenied)
        .map(|_| "policy_denied".to_owned())
        .collect();
    let mut evaluation = EvaluationRequest::new(
        summary.execution_id().clone(),
        summary.receipts().to_vec(),
        output,
        policy_violations,
    )
    .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    if let RunStatus::Failed { code } = summary.status() {
        evaluation = evaluation
            .with_terminal_failure(code)
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    }
    let request_digest = summary
        .receipts()
        .first()
        .map(|receipt| receipt.request_digest().clone())
        .map_or_else(
            || RequestDigest::new(format!("pandora-feedback-v1:{}", summary.execution_id())),
            Ok,
        )
        .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    let candidates = if retryable {
        vec![
            AdaptationCandidate::new(
                "coding.safe_retry",
                AdaptationTarget::recovery("coding.safe_retry")
                    .map_err(|error| CliError::execution(error.to_string(), json!({})))?,
                100,
                true,
                false,
                0,
                0,
            )
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?,
        ]
    } else {
        Vec::new()
    };
    let adaptation = AdaptationRequest::new(
        summary.execution_id().clone(),
        session.id().clone(),
        request_digest,
        Some(AdaptationTarget::Gene(summary.selected_gene().clone())),
        candidates,
    )
    .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    let mut feedback = new_feedback_loop()?;
    let result = feedback
        .record_iteration(
            CodingFeedbackInput::new(
                evaluation,
                expected_output,
                adaptation,
                Usage::new(0, 0, 0, 0),
                retryable,
            )
            .map_err(|error| CliError::execution(error.to_string(), json!({})))?,
            timestamp(),
        )
        .map_err(|error| CliError::execution(error.to_string(), json!({})))?;
    let rollout = RolloutReducer::new()
        .reduce(
            ContextManifest::from_fragments(&[]).digest(),
            summary.events(),
            summary.receipts(),
        )
        .map_err(|error| {
            CliError::internal(
                "could not reduce coding feedback rollout",
                json!({"error": error.to_string()}),
            )
        })?;
    store
        .append_execution_with_rollout(
            session.id(),
            session.principal_id(),
            session.tenant_id(),
            session.workspace_id(),
            summary.events(),
            result.evaluation_receipt(),
            Some(&rollout),
            timestamp(),
        )
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let feedback_recorded = store
        .record_evaluation_feedback(
            session,
            session.principal_id(),
            "local",
            result.evaluation_receipt(),
        )
        .unwrap_or(false);
    Ok((result, feedback_recorded))
}

pub(crate) fn evaluate_and_append_execution(
    store: &SessionStore,
    session: &Session,
    provider: &str,
    summary: &pandora_runtime::RunSummary,
) -> Result<(EvaluationReceipt, bool), CliError> {
    let status = match summary.status() {
        RunStatus::Completed => "completed",
        RunStatus::Denied { .. } => "denied",
        RunStatus::ApprovalRequired { .. } => "approval_required",
        RunStatus::Failed { .. } => "failed",
    };
    let policy_violations = summary
        .events()
        .iter()
        .filter(|event| event.event_type() == EventType::PolicyDenied)
        .map(|_| "policy_denied".to_owned())
        .collect();
    let mut request = EvaluationRequest::new(
        summary.execution_id().clone(),
        summary.receipts().to_vec(),
        status,
        policy_violations,
    )
    .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    if let RunStatus::Failed { code } = summary.status() {
        request = request
            .with_terminal_failure(code)
            .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    }
    let engine = EvaluationEngine::new();
    let mut results = vec![
        engine.evaluate_trajectory(&request, 0),
        engine.evaluate_policy(&request),
    ];
    if matches!(summary.status(), RunStatus::ApprovalRequired { .. }) {
        results.push(engine.require_human_review(&request, "explicit approval is required"));
    }
    let evaluated_at = timestamp();
    let receipt = EvaluationReceipt::new(
        session.id().clone(),
        summary.execution_id().clone(),
        evaluated_at,
        results,
    )
    .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let context_manifest = ContextManifest::from_fragments(&[]);
    let rollout = RolloutReducer::new()
        .reduce(
            context_manifest.digest(),
            summary.events(),
            summary.receipts(),
        )
        .map_err(|error| {
            CliError::internal(
                "could not reduce execution rollout",
                json!({"error": error.to_string()}),
            )
        })?;
    store
        .append_execution_with_rollout(
            session.id(),
            session.principal_id(),
            session.tenant_id(),
            session.workspace_id(),
            summary.events(),
            &receipt,
            Some(&rollout),
            evaluated_at,
        )
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let feedback_recorded = store
        .record_evaluation_feedback(session, session.principal_id(), provider, &receipt)
        .unwrap_or(false);
    Ok((receipt, feedback_recorded))
}

fn evaluate_and_append_runs(
    store: &SessionStore,
    session: &Session,
    provider: &str,
    runs: &[pandora_runtime::RunSummary],
) -> Result<(Vec<EvaluationReceipt>, usize), CliError> {
    let mut receipts = Vec::with_capacity(runs.len());
    let mut feedback_recorded = 0;
    for run in runs {
        let (receipt, recorded) = evaluate_and_append_execution(store, session, provider, run)?;
        receipts.push(receipt);
        feedback_recorded += usize::from(recorded);
    }
    Ok((receipts, feedback_recorded))
}

fn evaluation_json(receipt: &EvaluationReceipt) -> Value {
    json!({
        "recorded": true,
        "outcome_available": false,
        "receipt": evaluation_receipt_json(receipt),
    })
}

fn evaluations_json(receipts: &[EvaluationReceipt]) -> Value {
    json!({
        "count": receipts.len(),
        "outcome_available": false,
        "receipts": receipts
            .iter()
            .map(evaluation_receipt_json)
            .collect::<Vec<_>>(),
    })
}

pub(crate) fn evaluation_receipt_json(receipt: &EvaluationReceipt) -> Value {
    json!({
        "session_id": receipt.session_id(),
        "execution_id": receipt.execution_id(),
        "evaluated_at": receipt.evaluated_at().as_unix_seconds(),
        "results": receipt
            .results()
            .iter()
            .map(evaluation_result_json)
            .collect::<Vec<_>>(),
    })
}

fn evaluation_result_json(result: &EvaluationResult) -> Value {
    json!({
        "kind": result.kind().as_str(),
        "status": result.status().as_str(),
        "score": result.score(),
        "reason": result.reason(),
        "advisory": result.advisory(),
    })
}

fn record_execution_evidence(
    store: &SessionStore,
    session: &Session,
    provider: &str,
    summary: &pandora_runtime::RunSummary,
) -> bool {
    let scope = match MemoryScope::new(
        session.tenant_id().clone(),
        session.workspace_id().clone(),
        session.id().clone(),
        provider,
    ) {
        Ok(scope) => scope,
        Err(_) => return false,
    };
    let status = match summary.status() {
        RunStatus::Completed => "completed",
        RunStatus::Denied { .. } => "denied",
        RunStatus::ApprovalRequired { .. } => "approval_required",
        RunStatus::Failed { .. } => "failed",
    };
    let record = MemoryRecord::new_l1(
        summary.execution_id().as_str(),
        MemoryKind::ExecutionEvidence,
        scope,
        format!(
            "{status} execution through {}/{}",
            summary.selected_harness(),
            summary.selected_gene(),
        ),
        ContextClassification::Internal,
        timestamp(),
        format!("execution:{}", summary.execution_id()),
    );
    match record {
        Ok(record) => store
            .record_l1_evidence(session.principal_id(), &record)
            .is_ok(),
        Err(_) => false,
    }
}

fn usage_json(usage: &pandora_provider::TokenUsage) -> Value {
    json!({
        "prompt_tokens": usage.prompt_tokens(),
        "completion_tokens": usage.completion_tokens(),
        "cached_prompt_tokens": usage.cached_prompt_tokens(),
        "cache_write_prompt_tokens": usage.cache_write_prompt_tokens(),
        "total_tokens": usage.total_tokens(),
    })
}

fn provider_metrics_json(metrics: &[pandora_runtime::executors::ProviderCallMetrics]) -> Value {
    json!(
        metrics
            .iter()
            .map(|metric| {
                json!({
                    "provider_id": metric.provider_id(),
                    "model_id": metric.model_id(),
                    "elapsed_ms": metric.elapsed_ms(),
                    "input_tokens": metric.input_tokens(),
                    "output_tokens": metric.output_tokens(),
                    "cached_input_tokens": metric.cached_input_tokens(),
                    "cache_write_input_tokens": metric.cache_write_input_tokens(),
                    "succeeded": metric.succeeded(),
                })
            })
            .collect::<Vec<_>>()
    )
}

fn validate_task_class(value: &str) -> Result<(), CliError> {
    if value.trim().is_empty() {
        return Err(CliError::usage("task class cannot be empty"));
    }
    if value.len() > 128 || value.chars().any(char::is_control) {
        return Err(CliError::usage("task class is invalid or too long"));
    }
    Ok(())
}

fn select_provider(
    config: &RuntimeConfig,
    task_class: &str,
    objective: EfficiencyObjective,
) -> Result<Option<String>, CliError> {
    let store = EfficiencyStore::open(config.data_dir().join("efficiency.sqlite3"))
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let samples = store
        .load_task_class(task_class)
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let engine = EfficiencyEngine::from_samples(DEFAULT_MAX_SAMPLES_PER_TARGET, samples)
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    let rankings = engine
        .rank(task_class, objective)
        .map_err(|error| CliError::internal(error.to_string(), json!({})))?;

    for summary in rankings {
        if summary.completed_samples() == 0 {
            continue;
        }
        if objective == EfficiencyObjective::LowestCost && !summary.has_cost_evidence() {
            continue;
        }
        for name in config.provider_names() {
            let Some(profile) = config.provider_profile(&name) else {
                continue;
            };
            let target = format!("{}/{}", profile.name(), profile.model());
            if target == summary.target() {
                return Ok(Some(name));
            }
        }
    }
    Ok(None)
}

fn optimization_value(objective: Option<EfficiencyObjective>, provider: Option<&str>) -> Value {
    match objective {
        Some(objective) => json!({
            "objective": objective.as_str(),
            "provider": provider,
            "evidence_used": provider.is_some(),
        }),
        None => Value::Null,
    }
}

fn add_optimization(
    mut details: Value,
    objective: Option<EfficiencyObjective>,
    provider: Option<&str>,
) -> Value {
    if objective.is_some()
        && let Value::Object(object) = &mut details
    {
        object.insert(
            "optimization".to_owned(),
            optimization_value(objective, provider),
        );
    }
    details
}

fn elapsed_millis(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX)
}

fn record_execution_efficiency(
    config: &RuntimeConfig,
    task_class: &str,
    summary: &pandora_runtime::RunSummary,
    latency_ms: u64,
) -> bool {
    let target = format!("{}/{}", summary.selected_harness(), summary.selected_gene());
    let sample = EfficiencySample::new_without_cost(
        summary.execution_id().clone(),
        task_class,
        target,
        0,
        0,
        latency_ms,
        matches!(summary.status(), RunStatus::Completed),
        timestamp(),
    );
    let Ok(sample) = sample else {
        return false;
    };
    record_efficiency_sample(config, sample)
}

fn record_agent_efficiency(
    config: &RuntimeConfig,
    session: &Session,
    task_class: &str,
    summary: &pandora_runtime::AgentRunSummary,
    completed: bool,
) -> bool {
    let execution_id = summary
        .runs()
        .last()
        .map(|run| run.execution_id().clone())
        .or_else(|| {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_nanos();
            ExecutionId::new(format!("agent-efficiency-{}-{nonce}", session.id())).ok()
        });
    let Some(execution_id) = execution_id else {
        return false;
    };
    if summary.provider_metrics().is_empty() {
        return false;
    }
    let mut recorded = true;
    for (attempt, metrics) in summary.provider_metrics().iter().enumerate() {
        let attempt_execution_id = if attempt == 0 {
            execution_id.clone()
        } else {
            match ExecutionId::new(format!("{}-attempt-{attempt}", execution_id)) {
                Ok(value) => value,
                Err(_) => {
                    recorded = false;
                    continue;
                }
            }
        };
        let input_tokens = metrics.input_tokens();
        let output_tokens = metrics.output_tokens();
        let target = format!("{}/{}", metrics.provider_id(), metrics.model_id());
        let sample =
            match config.provider_cost_micros(metrics.provider_id(), input_tokens, output_tokens) {
                Some(cost_micros) => EfficiencySample::new(
                    attempt_execution_id,
                    task_class,
                    target,
                    u64::from(input_tokens),
                    u64::from(output_tokens),
                    cost_micros,
                    metrics.elapsed_ms(),
                    completed && metrics.succeeded(),
                    timestamp(),
                ),
                None => EfficiencySample::new_without_cost(
                    attempt_execution_id,
                    task_class,
                    target,
                    u64::from(input_tokens),
                    u64::from(output_tokens),
                    metrics.elapsed_ms(),
                    completed && metrics.succeeded(),
                    timestamp(),
                ),
            };
        match sample {
            Ok(sample) => recorded &= record_efficiency_sample(config, sample),
            Err(_) => recorded = false,
        }
    }
    recorded
}

fn record_agent_failure(
    config: &RuntimeConfig,
    session: &Session,
    task_class: &str,
    provider: &dyn pandora_provider::Provider,
    latency_ms: u64,
) -> bool {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let Ok(execution_id) = ExecutionId::new(format!("agent-failure-{}-{nonce}", session.id()))
    else {
        return false;
    };
    let sample = EfficiencySample::new_without_cost(
        execution_id,
        task_class,
        format!(
            "{}/{}",
            provider.manifest().id(),
            provider.manifest().default_model()
        ),
        0,
        0,
        latency_ms,
        false,
        timestamp(),
    );
    let Ok(sample) = sample else {
        return false;
    };
    record_efficiency_sample(config, sample)
}

fn record_efficiency_sample(config: &RuntimeConfig, sample: EfficiencySample) -> bool {
    let Ok(store) = EfficiencyStore::open(config.data_dir().join("efficiency.sqlite3")) else {
        return false;
    };
    store
        .record(&sample, DEFAULT_MAX_SAMPLES_PER_TARGET)
        .is_ok()
}

fn agent_error(error: AgentLoopError) -> CliError {
    match error {
        AgentLoopError::InvalidBudget | AgentLoopError::InvalidTask => {
            CliError::usage(error.to_string())
        }
        AgentLoopError::InvalidSkillContext
        | AgentLoopError::InvalidL1Evidence
        | AgentLoopError::Context(_) => CliError::execution(error.to_string(), json!({})),
        AgentLoopError::Provider(error) => CliError::provider(error.to_string(), json!({})),
        AgentLoopError::ProviderExecution { error, receipts } => CliError::provider(
            error.to_string(),
            json!({
                "provider_calls": receipts.len(),
                "receipts": receipts.iter().map(|receipt| {
                    let outcome = match receipt.outcome() {
                        pandora_types::EffectOutcome::Succeeded => json!({"status": "succeeded"}),
                        pandora_types::EffectOutcome::Failed { code } => {
                            json!({"status": "failed", "code": code})
                        }
                        pandora_types::EffectOutcome::Denied { reason } => {
                            json!({"status": "denied", "reason": reason})
                        }
                    };
                    json!({
                        "receipt_id": receipt.receipt_id().as_str(),
                        "outcome": outcome,
                    })
                }).collect::<Vec<_>>(),
            }),
        ),
        AgentLoopError::EmptyResponse
        | AgentLoopError::Tool(_)
        | AgentLoopError::ToolBudgetExceeded
        | AgentLoopError::TurnBudgetExceeded
        | AgentLoopError::ConvergenceThrashed
        | AgentLoopError::ControlledStop { .. } => {
            CliError::execution(error.to_string(), json!({}))
        }
        AgentLoopError::Execution(error) => runtime_error(error),
        AgentLoopError::ApprovalRequired { reason, .. } => CliError::approval(reason, json!({})),
    }
}

fn resume_session(
    store: &SessionStore,
    value: &str,
) -> Result<pandora_runtime::sessions::SessionSnapshot, CliError> {
    let session_id =
        SessionId::new(value.to_owned()).map_err(|_| CliError::usage("session ID is invalid"))?;
    let (principal, tenant, workspace) = super::session_scope();
    store
        .resume(&session_id, &principal, &tenant, &workspace)
        .map_err(|error| CliError::internal(error.to_string(), json!({})))
}

fn run_details(
    summary: &pandora_runtime::RunSummary,
    session_id: &SessionId,
    planning_model: Option<&str>,
    evaluation: Value,
) -> Value {
    add_planning(
        json!({
        "session_id": session_id,
        "execution_id": summary.execution_id(),
        "harness_id": summary.selected_harness(),
        "gene_id": summary.selected_gene(),
        "status": match summary.status() {
            RunStatus::Completed => "completed",
            RunStatus::Denied { .. } => "denied",
            RunStatus::ApprovalRequired { .. } => "approval_required",
            RunStatus::Failed { .. } => "failed",
        },
        "evaluation": evaluation,
        }),
        planning_model,
    )
}

fn plan_task(
    config: &RuntimeConfig,
    controller: &ExecutionController,
    session: &Session,
    request: &str,
    model_override: Option<&str>,
    provider_name: Option<&str>,
) -> Result<(String, Option<String>), CliError> {
    let model = model_override
        .or_else(|| {
            provider_name
                .and_then(|name| config.provider_profile(name).map(|profile| profile.model()))
        })
        .or(config.provider_model())
        .unwrap_or("default");
    let provider = configured_provider_for(config, model, "planning", provider_name)?;
    let manifest = provider.manifest().clone();
    let messages = vec![
        ChatMessage::system(planner_template(config)?)
            .map_err(|error| CliError::provider(error.to_string(), json!({})))?,
        ChatMessage::user(request.to_owned())
            .map_err(|error| CliError::provider(error.to_string(), json!({})))?,
    ];
    let request = ModelRequest::new(
        manifest.id().clone(),
        manifest.default_model().clone(),
        messages,
    )
    .and_then(|request| request.with_max_output_tokens(256))
    .and_then(|request| request.with_timeout(Duration::from_secs(60)))
    .map(|request| {
        request.with_trace_metadata(TraceMetadata::new().with_session_id(session.id().clone()))
    })
    .map_err(|error| CliError::provider(error.to_string(), json!({})))?;
    let response = controller
        .invoke_provider(provider.as_ref(), request, session, timestamp())
        .map_err(runtime_error)?
        .into_result()
        .map_err(|error| CliError::provider(error.to_string(), json!({})))?;
    if !response.tool_calls().is_empty() {
        return Err(CliError::provider(
            "planner returned tool calls; planning cannot execute tools",
            json!({}),
        ));
    }
    let validated = parse_and_validate(
        response.text(),
        &json!({
            "type": "object",
            "required": ["task"],
            "properties": {"task": {"type": "string"}},
            "additionalProperties": false,
        }),
        None,
        FallbackPolicy::Reject,
    )
    .map_err(|error| CliError::provider(error.to_string(), json!({})))?;
    let planned = validated
        .value()
        .get("task")
        .and_then(Value::as_str)
        .filter(|task| !task.trim().is_empty())
        .ok_or_else(|| CliError::provider("planner returned an empty task", json!({})))?;
    if planned.len() > MAX_PLANNED_TASK_BYTES {
        return Err(CliError::provider(
            "planner task exceeds the size limit",
            json!({}),
        ));
    }
    Ok((
        planned.to_owned(),
        Some(manifest.default_model().as_str().to_owned()),
    ))
}

fn add_planning(mut details: Value, model: Option<&str>) -> Value {
    if let Some(model) = model
        && let Value::Object(object) = &mut details
    {
        object.insert(
            "planning".to_owned(),
            json!({"enabled": true, "model": model}),
        );
    }
    details
}

fn create_approval(
    store: &ApprovalStore,
    summary: &pandora_runtime::RunSummary,
    session_id: &SessionId,
    principal_id: &pandora_types::PrincipalId,
    task: &str,
    wasm_subject: Option<&str>,
) -> Result<pandora_runtime::PendingApproval, CliError> {
    let (capability, request_digest) = summary
        .events()
        .iter()
        .find_map(|event| match event.payload() {
            EventPayload::Effect {
                capability,
                request_digest,
            } => Some((capability.as_str(), request_digest.clone())),
            _ => None,
        })
        .ok_or_else(|| CliError::internal("approval request has no effect digest", json!({})))?;
    let expires_at = timestamp().as_unix_seconds().saturating_add(900);
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let approval_identity = format!(
        "{session_id}:{}:{}:{}:{nonce}",
        summary.execution_id(),
        request_digest,
        std::process::id()
    );
    let request = ApprovalRequest::new(
        format!(
            "approval-{}",
            pandora_types::hash_artifact(approval_identity.as_bytes())
        ),
        session_id.clone(),
        summary.execution_id().clone(),
        principal_id.clone(),
        summary.selected_gene().clone(),
        request_digest,
        approval_summary(task, capability, summary.selected_gene(), wasm_subject)?,
        1,
        pandora_types::Timestamp::from_unix_seconds(expires_at),
    )
    .map_err(|error| CliError::internal(error.to_string(), json!({})))?;
    store
        .create(request)
        .map_err(|error| CliError::internal(error.to_string(), json!({})))
}

fn approval_summary(
    task: &str,
    capability: &str,
    gene_id: &pandora_types::GeneId,
    wasm_subject: Option<&str>,
) -> Result<String, CliError> {
    if capability == Capability::WasmExecute.as_str() {
        return wasm_subject.map(str::to_owned).ok_or_else(|| {
            CliError::internal(
                "Wasm approval subject is unavailable",
                json!({"gene_id": gene_id}),
            )
        });
    }
    let mut parts = task.splitn(3, ':');
    let action = parts.next().unwrap_or("task");
    let path = parts.next().unwrap_or("workspace");
    Ok(format!("coding {action} operation for {path}"))
}

fn add_detail(mut details: Value, key: &str, value: impl Into<Value>) -> Value {
    if let Value::Object(object) = &mut details {
        object.insert(key.to_owned(), value.into());
    }
    details
}

fn output_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

fn runtime_error(error: RuntimeError) -> CliError {
    match error {
        RuntimeError::InvalidIntent(message) => CliError::usage(message),
        RuntimeError::NoDefaultHarness => CliError::execution(
            "no default harness is available",
            json!({"hint": "use --agent for natural-language tasks or a coding action prefix"}),
        ),
        RuntimeError::AmbiguousHarnessRoute(ids) => CliError::execution(
            "more than one Domain Harness matched the task",
            json!({
                "harness_ids": ids,
                "hint": "select a Harness explicitly",
            }),
        ),
        RuntimeError::Denied(reason) => CliError::policy(reason, json!({})),
        RuntimeError::ApprovalRequired(reason) => CliError::approval(reason, json!({})),
        RuntimeError::Approval(error) => approval_error(error),
        RuntimeError::ApprovalNotRequired => CliError::policy(
            "the supplied approval is not required by the active policy",
            json!({}),
        ),
        RuntimeError::UnsupportedHarness(_) => {
            CliError::execution("requested harness is not supported", json!({}))
        }
        RuntimeError::NonExecutableHarness { id, kind } => CliError::execution(
            "requested harness is not runnable",
            json!({"harness_id": id, "kind": kind.as_str()}),
        ),
        RuntimeError::UnknownGene => {
            CliError::execution("requested Gene is not available", json!({}))
        }
        RuntimeError::Planning(_) => CliError::execution("Gene planning failed", json!({})),
        RuntimeError::Authorization(_) => {
            CliError::execution("effect authorization failed", json!({}))
        }
        RuntimeError::Permit(_) => CliError::execution("effect permit failed", json!({})),
        RuntimeError::Provider(error) => CliError::provider(error.to_string(), json!({})),
        RuntimeError::Request(_) => CliError::execution("effect request was invalid", json!({})),
        RuntimeError::Filesystem(_) => {
            CliError::execution("filesystem execution failed", json!({}))
        }
        RuntimeError::Network(error) => CliError::execution(
            "network execution failed",
            json!({"reason": error.to_string()}),
        ),
        RuntimeError::Process(error) => {
            CliError::execution("process execution failed", json!({"reason": error.code()}))
        }
        RuntimeError::Wasm(error) => CliError::execution(error.to_string(), json!({})),
        RuntimeError::ExecutionProfile(_) => {
            CliError::execution("execution profile assembly failed", json!({}))
        }
        RuntimeError::UnsupportedOperation(_) => {
            CliError::execution("requested operation is not supported", json!({}))
        }
    }
}

fn approval_error(error: pandora_runtime::ApprovalError) -> CliError {
    match error {
        pandora_runtime::ApprovalError::Expired | pandora_runtime::ApprovalError::Terminal => {
            CliError::approval(error.to_string(), json!({}))
        }
        pandora_runtime::ApprovalError::ScopeMismatch
        | pandora_runtime::ApprovalError::DigestMismatch => {
            CliError::policy(error.to_string(), json!({}))
        }
        other => CliError::internal(other.to_string(), json!({})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pandora_runtime::config::{ConfigOverrides, RuntimeConfig};
    use pandora_runtime::{AgentCheckpointKind, ApprovalStatus};
    use pandora_types::{ExecutionId, PrincipalId, Timestamp};
    use std::collections::BTreeMap;

    struct DirectFenceLost;

    impl AgentRunControl for DirectFenceLost {
        fn checkpoint(&self, checkpoint: AgentCheckpoint<'_>) -> Result<(), AgentControlStop> {
            assert_eq!(
                checkpoint.kind(),
                AgentCheckpointKind::BeforeEffectAuthorization
            );
            Err(AgentControlStop::FenceLost)
        }
    }

    struct DirectCancellationUnavailable;

    impl AgentRunControl for DirectCancellationUnavailable {
        fn checkpoint(&self, checkpoint: AgentCheckpoint<'_>) -> Result<(), AgentControlStop> {
            assert_eq!(
                checkpoint.kind(),
                AgentCheckpointKind::BeforeEffectAuthorization
            );
            Err(AgentControlStop::CancellationStateUnavailable)
        }
    }

    #[test]
    fn direct_approval_control_marks_state_unavailable_as_unknown() {
        let control = DirectCancellationUnavailable;
        let error = check_direct_approval_control(Some(&control)).unwrap_err();
        assert_eq!(error.code, "agent_controlled_stop");
        assert_eq!(error.details["reason"], "cancellation_state_unavailable");
        assert_eq!(error.details["outcome_known"], false);
    }

    #[test]
    fn direct_approval_resume_obeys_fence_control_before_consumption() {
        let root = std::env::temp_dir().join(format!(
            "pandora-cli-direct-approval-control-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let data = root.join("data");
        let workspace = root.join("workspace");
        let config = root.join("config.json");
        fs::create_dir_all(&workspace).unwrap();
        fs::write(workspace.join("README.md"), b"unchanged").unwrap();
        fs::write(&config, b"{}").unwrap();
        let base = vec![
            "--config".to_owned(),
            config.to_string_lossy().into_owned(),
            "--data-dir".to_owned(),
            data.to_string_lossy().into_owned(),
            "--workspace".to_owned(),
            workspace.to_string_lossy().into_owned(),
        ];
        let mut first_args = base.clone();
        first_args.push("patch:README.md:approved".to_owned());
        let first = match execute_with_control(&first_args, None) {
            Ok(_) => panic!("direct patch should require approval"),
            Err(error) => error,
        };
        assert_eq!(
            first.code, "approval_required",
            "direct run failed: {} ({})",
            first.message, first.details
        );
        let approval_id = first.details["approval_id"]
            .as_str()
            .expect("direct approval should return an approval ID")
            .to_owned();
        let session_id = first.details["session_id"]
            .as_str()
            .expect("direct approval should return a session ID")
            .to_owned();
        let approval_id_for_lookup = approval_id.clone();
        let approvals = ApprovalStore::open(data.join("sessions.sqlite3")).unwrap();
        let principal = PrincipalId::new("local-user").unwrap();
        let approver = PrincipalId::new("approver-1").unwrap();
        approvals
            .resolve(
                &approval_id_for_lookup,
                &principal,
                &approver,
                true,
                timestamp(),
            )
            .unwrap();
        let control = DirectFenceLost;
        let mut resumed_args = base;
        resumed_args.extend([
            "--approval".to_owned(),
            approval_id,
            "--session".to_owned(),
            session_id,
            "patch:README.md:approved".to_owned(),
        ]);
        let error = match execute_with_control(&resumed_args, Some(&control)) {
            Ok(_) => panic!("fence loss should stop direct approval resume"),
            Err(error) => error,
        };
        assert_eq!(error.code, "agent_controlled_stop");
        assert_eq!(error.details["reason"], "fence_lost");
        assert_eq!(fs::read(workspace.join("README.md")).unwrap(), b"unchanged");
        assert_eq!(
            approvals
                .inspect(&approval_id_for_lookup, &principal)
                .unwrap()
                .status_at(timestamp()),
            ApprovalStatus::Approved
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn active_agent_lease_rejects_expired_fence_before_completion() {
        let root =
            std::env::temp_dir().join(format!("pandora-cli-agent-fence-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let fleet = FleetEngine::open(root.join("fleet.sqlite3")).unwrap();
        fleet
            .register_node(
                &FleetNode::new(
                    AGENT_FLEET_NODE_ID,
                    env!("CARGO_PKG_VERSION"),
                    "cli",
                    vec!["agent.execute".to_owned()],
                    10,
                )
                .unwrap(),
            )
            .unwrap();
        let legacy = fleet
            .acquire_lease(
                "agent-lease",
                AGENT_FLEET_NODE_ID,
                "agent:session",
                FleetBudget::new(0, 1, 60, 0),
                10,
                60,
            )
            .unwrap();
        let fence = fleet
            .acquire_fence("agent-execution:session", AGENT_FLEET_NODE_ID, 10, 60)
            .unwrap();
        let lease = ActiveAgentLease {
            fleet,
            lease_id: legacy.id().to_owned(),
            fence,
        };
        lease.assert_current(10).unwrap();
        assert!(matches!(
            lease.assert_current(70),
            Err(FleetError::FenceExpired)
        ));
        drop(lease);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn optimization_selects_a_configured_provider_with_completed_evidence() {
        let root =
            std::env::temp_dir().join(format!("pandora-provider-selection-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("fixture root should be created");
        let config_path = root.join("config.json");
        fs::write(
            &config_path,
            r#"{
                "providers": {
                    "slow": {
                        "base_url": "https://slow.example/v1",
                        "model": "slow-model",
                        "api_key_env": "PANDORA_SLOW_API_KEY"
                    },
                    "fast": {
                        "base_url": "https://fast.example/v1",
                        "model": "fast-model",
                        "api_key_env": "PANDORA_FAST_API_KEY"
                    }
                },
                "active_provider": "slow"
            }"#,
        )
        .expect("fixture config should be written");
        let config = RuntimeConfig::from_sources(
            &ConfigOverrides::default(),
            &BTreeMap::new(),
            &config_path,
            root.join("data"),
            root.join("workspace"),
        )
        .expect("fixture config should load");
        let store = EfficiencyStore::open(config.data_dir().join("efficiency.sqlite3"))
            .expect("efficiency store should open");
        let sample = EfficiencySample::new(
            ExecutionId::new("provider-selection-1").unwrap(),
            "coding",
            "fast/fast-model",
            100,
            40,
            20,
            12,
            true,
            Timestamp::from_unix_seconds(1),
        )
        .unwrap();
        store
            .record(&sample, DEFAULT_MAX_SAMPLES_PER_TARGET)
            .expect("efficiency sample should persist");

        let selected = select_provider(&config, "coding", EfficiencyObjective::LowestLatency)
            .expect("provider selection should succeed");
        assert_eq!(selected.as_deref(), Some("fast"));

        let _ = fs::remove_dir_all(root);
    }

    fn expect_err(result: Result<CommandResult, CliError>) -> CliError {
        match result {
            Err(e) => e,
            Ok(_) => panic!("expected Err, got Ok"),
        }
    }

    #[test]
    fn test_lats_strategy_missing_strategy_rejections() {
        let cases = [
            (
                vec!["--lats-rollouts", "10", "task"],
                "--lats-rollouts requires --strategy lats",
            ),
            (
                vec!["--lats-depth", "4", "task"],
                "--lats-depth requires --strategy lats",
            ),
            (
                vec!["--puct-c", "1.4", "task"],
                "--puct-c requires --strategy lats",
            ),
            (
                vec!["--escalation-threshold", "0.15", "task"],
                "--escalation-threshold requires --strategy lats",
            ),
            (
                vec!["--strategy", "react", "--lats-rollouts", "10", "task"],
                "--lats-rollouts requires --strategy lats",
            ),
            (
                vec!["--strategy", "reflexion", "--lats-depth", "4", "task"],
                "--lats-depth requires --strategy lats",
            ),
            (
                vec!["--strategy", "react", "--puct-c", "1.4", "task"],
                "--puct-c requires --strategy lats",
            ),
            (
                vec![
                    "--strategy",
                    "react",
                    "--escalation-threshold",
                    "0.15",
                    "task",
                ],
                "--escalation-threshold requires --strategy lats",
            ),
        ];

        for (args, expected_msg) in cases {
            let string_args: Vec<String> = args.into_iter().map(|s| s.to_string()).collect();
            let err = expect_err(execute(&string_args));
            assert_eq!(err.code, "usage_error");
            assert!(
                err.message.contains(expected_msg),
                "expected '{}' in error message '{}'",
                expected_msg,
                err.message
            );
        }
    }

    #[test]
    fn test_lats_strategy_unknown_strategy_rejection() {
        let args = vec![
            "--strategy".to_string(),
            "mcts".to_string(),
            "task".to_string(),
        ];
        let err = expect_err(execute(&args));
        assert_eq!(err.code, "usage_error");
        assert!(
            err.message
                .contains("unknown strategy 'mcts', expected 'react', 'reflexion', or 'lats'")
        );
    }

    #[test]
    fn test_lats_rollouts_validation_bounds() {
        let cases = [
            ("0", "--lats-rollouts must be an integer between 1 and 100"),
            (
                "101",
                "--lats-rollouts must be an integer between 1 and 100",
            ),
            ("-5", "--lats-rollouts must be an integer between 1 and 100"),
            (
                "abc",
                "--lats-rollouts must be an integer between 1 and 100",
            ),
            (
                "1.5",
                "--lats-rollouts must be an integer between 1 and 100",
            ),
        ];

        for (val, expected_msg) in cases {
            let args = vec![
                "--strategy".to_string(),
                "lats".to_string(),
                "--lats-rollouts".to_string(),
                val.to_string(),
                "task".to_string(),
            ];
            let err = expect_err(execute(&args));
            assert_eq!(err.code, "usage_error");
            assert!(
                err.message.contains(expected_msg),
                "for rollouts '{}', expected '{}', got '{}'",
                val,
                expected_msg,
                err.message
            );
        }
    }

    #[test]
    fn test_lats_depth_validation_bounds() {
        let cases = [
            ("0", "--lats-depth must be an integer between 1 and 16"),
            ("17", "--lats-depth must be an integer between 1 and 16"),
            ("-1", "--lats-depth must be an integer between 1 and 16"),
            ("deep", "--lats-depth must be an integer between 1 and 16"),
            ("4.2", "--lats-depth must be an integer between 1 and 16"),
        ];

        for (val, expected_msg) in cases {
            let args = vec![
                "--strategy".to_string(),
                "lats".to_string(),
                "--lats-depth".to_string(),
                val.to_string(),
                "task".to_string(),
            ];
            let err = expect_err(execute(&args));
            assert_eq!(err.code, "usage_error");
            assert!(
                err.message.contains(expected_msg),
                "for depth '{}', expected '{}', got '{}'",
                val,
                expected_msg,
                err.message
            );
        }
    }

    #[test]
    fn test_lats_puct_c_validation_bounds() {
        let cases = [
            ("0.0", "--puct-c must be a positive float"),
            ("-1.5", "--puct-c must be a positive float"),
            ("NaN", "--puct-c must be a positive float"),
            ("inf", "--puct-c must be a positive float"),
            ("fast", "--puct-c must be a positive float"),
        ];

        for (val, expected_msg) in cases {
            let args = vec![
                "--strategy".to_string(),
                "lats".to_string(),
                "--puct-c".to_string(),
                val.to_string(),
                "task".to_string(),
            ];
            let err = expect_err(execute(&args));
            assert_eq!(err.code, "usage_error");
            assert!(
                err.message.contains(expected_msg),
                "for puct-c '{}', expected '{}', got '{}'",
                val,
                expected_msg,
                err.message
            );

            let inline_args = vec![
                "--strategy=lats".to_string(),
                format!("--puct-c={val}"),
                "task".to_string(),
            ];
            let inline_err = expect_err(execute(&inline_args));
            assert_eq!(inline_err.code, "usage_error");
            assert!(
                inline_err.message.contains(expected_msg),
                "for inline puct-c '{}', expected '{}', got '{}'",
                val,
                expected_msg,
                inline_err.message
            );
        }
    }

    #[test]
    fn test_lats_escalation_threshold_validation_bounds() {
        let cases = [
            (
                "-0.01",
                "--escalation-threshold must be a float between 0.0 and 1.0",
            ),
            (
                "1.01",
                "--escalation-threshold must be a float between 0.0 and 1.0",
            ),
            (
                "NaN",
                "--escalation-threshold must be a float between 0.0 and 1.0",
            ),
            (
                "threshold",
                "--escalation-threshold must be a float between 0.0 and 1.0",
            ),
        ];

        for (val, expected_msg) in cases {
            let args = vec![
                "--strategy".to_string(),
                "lats".to_string(),
                "--escalation-threshold".to_string(),
                val.to_string(),
                "task".to_string(),
            ];
            let err = expect_err(execute(&args));
            assert_eq!(err.code, "usage_error");
            assert!(
                err.message.contains(expected_msg),
                "for escalation-threshold '{}', expected '{}', got '{}'",
                val,
                expected_msg,
                err.message
            );

            let inline_args = vec![
                "--strategy=lats".to_string(),
                format!("--escalation-threshold={val}"),
                "task".to_string(),
            ];
            let inline_err = expect_err(execute(&inline_args));
            assert_eq!(inline_err.code, "usage_error");
            assert!(
                inline_err.message.contains(expected_msg),
                "for inline escalation-threshold '{}', expected '{}', got '{}'",
                val,
                expected_msg,
                inline_err.message
            );
        }
    }

    #[test]
    fn test_lats_incompatible_flags() {
        let cases = [
            (
                vec!["--strategy", "lats", "--plan", "task"],
                "--agent/--strategy cannot be combined with --plan, --harness, --gene, or feedback options",
            ),
            (
                vec!["--strategy", "lats", "--harness", "coding", "task"],
                "--agent/--strategy cannot be combined with --plan, --harness, --gene, or feedback options",
            ),
            (
                vec!["--strategy", "lats", "--gene", "wasm-test", "task"],
                "--agent/--strategy cannot be combined with --plan, --harness, --gene, or feedback options",
            ),
            (
                vec!["--strategy", "lats", "--expected-output", "exp", "task"],
                "--agent/--strategy cannot be combined with --plan, --harness, --gene, or feedback options",
            ),
            (
                vec!["--strategy", "lats", "--retryable", "task"],
                "--agent/--strategy cannot be combined with --plan, --harness, --gene, or feedback options",
            ),
        ];

        for (args, expected_msg) in cases {
            let string_args: Vec<String> = args.into_iter().map(|s| s.to_string()).collect();
            let err = expect_err(execute(&string_args));
            assert_eq!(err.code, "usage_error");
            assert!(
                err.message.contains(expected_msg),
                "expected '{}', got '{}'",
                expected_msg,
                err.message
            );
        }
    }

    #[test]
    fn test_lats_valid_options_parsing() {
        let valid_sets: Vec<Vec<&str>> = vec![
            vec![
                "--strategy",
                "lats",
                "--lats-rollouts",
                "1",
                "--lats-depth",
                "1",
                "--puct-c",
                "0.1",
                "--escalation-threshold",
                "0.0",
            ],
            vec![
                "--strategy",
                "lats",
                "--lats-rollouts",
                "50",
                "--lats-depth",
                "8",
                "--puct-c",
                "1.414",
                "--escalation-threshold",
                "0.25",
            ],
            vec![
                "--strategy",
                "lats",
                "--lats-rollouts",
                "100",
                "--lats-depth",
                "16",
                "--puct-c",
                "10.0",
                "--escalation-threshold",
                "1.0",
            ],
            vec![
                "--strategy=lats",
                "--lats-rollouts=20",
                "--lats-depth=6",
                "--puct-c=1.5",
                "--escalation-threshold=0.3",
            ],
        ];

        for args in valid_sets {
            let string_args: Vec<String> = args.into_iter().map(|s| s.to_string()).collect();
            let err = expect_err(execute(&string_args));
            assert_eq!(err.code, "usage_error");
            assert_eq!(err.message, "run requires exactly one task");
        }
    }

    #[test]
    fn test_lats_json_envelope_and_metrics_structure() {
        let metrics = pandora_runtime::LatsSearchMetrics {
            rollouts: 10,
            max_depth_reached: 4,
            nodes_created: 31,
            best_action: Some(1),
            best_value: 0.95,
        };
        let cmd_res = success(
            "run",
            json!({
                "agent": true,
                "session_id": "session-test-lats-001",
                "status": "completed",
                "strategy": "lats",
                "lats_metrics": {
                    "rollouts": metrics.rollouts,
                    "max_depth_reached": metrics.max_depth_reached,
                    "nodes_created": metrics.nodes_created,
                    "best_action": metrics.best_action,
                    "best_value": metrics.best_value,
                    "escalated": false,
                },
                "turns": 1,
                "tool_calls": 0,
            }),
            "Completed agent task in session-test-lats-001 [strategy: lats, rollouts: 10, depth: 4, best_value: 0.95]".to_string(),
        );

        let env = crate::output::envelope(cmd_res);
        assert_eq!(env["command"], "run");
        assert_eq!(env["version"], "0.1");
        assert_eq!(env["agent"], true);
        assert_eq!(env["strategy"], "lats");
        assert_eq!(env["status"], "completed");

        let lats = &env["lats_metrics"];
        assert_eq!(lats["rollouts"], 10);
        assert_eq!(lats["max_depth_reached"], 4);
        assert_eq!(lats["nodes_created"], 31);
        assert_eq!(lats["best_action"], 1);
        assert_eq!(lats["best_value"], 0.95);
        assert_eq!(lats["escalated"], false);

        let non_lats_res = success(
            "run",
            json!({
                "agent": true,
                "session_id": "session-test-react-002",
                "status": "completed",
                "strategy": "react",
                "lats_metrics": Value::Null,
            }),
            "Completed agent task in session-test-react-002".to_string(),
        );
        let non_lats_env = crate::output::envelope(non_lats_res);
        assert_eq!(non_lats_env["strategy"], "react");
        assert!(non_lats_env["lats_metrics"].is_null());
    }

    #[test]
    fn test_lats_human_summary_formatting() {
        let session_id = "session-lats-abc";
        let lats_metrics = Some(pandora_runtime::LatsSearchMetrics {
            rollouts: 25,
            max_depth_reached: 8,
            nodes_created: 75,
            best_action: Some(0),
            best_value: 0.8,
        });

        let summary_lats = format!(
            "Completed agent task in {} [strategy: lats, rollouts: {}, depth: {}, best_value: {:.2}]",
            session_id,
            lats_metrics.as_ref().map(|m| m.rollouts).unwrap_or(0),
            lats_metrics
                .as_ref()
                .map(|m| m.max_depth_reached)
                .unwrap_or(0),
            lats_metrics.as_ref().map(|m| m.best_value).unwrap_or(0.0),
        );
        assert_eq!(
            summary_lats,
            "Completed agent task in session-lats-abc [strategy: lats, rollouts: 25, depth: 8, best_value: 0.80]"
        );

        let non_lats_summary = format!("Completed agent task in {}", session_id);
        assert_eq!(non_lats_summary, "Completed agent task in session-lats-abc");
    }

    #[test]
    fn test_lats_mcts_execution_in_agent_core_with_control() {
        let root = std::env::temp_dir().join(format!(
            "pandora-cli-lats-agent-core-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let data = root.join("data");
        let workspace = root.join("workspace");
        let config = root.join("config.json");
        fs::create_dir_all(&workspace).unwrap();
        let cfg = serde_json::json!({
            "format_version": 1,
            "active_provider": "mock",
            "providers": {
                "mock": {
                    "protocol": "open_ai_compatible",
                    "base_url": "http://127.0.0.1:11434",
                    "model": "mock-v1",
                    "api_key_env": "PATH"
                }
            }
        });
        fs::write(&config, serde_json::to_vec(&cfg).unwrap()).unwrap();

        struct TestLatsRunControl;

        impl AgentRunControl for TestLatsRunControl {
            fn checkpoint(&self, _checkpoint: AgentCheckpoint<'_>) -> Result<(), AgentControlStop> {
                Err(AgentControlStop::CancellationStateUnavailable)
            }
        }

        let control = TestLatsRunControl;
        let args = vec![
            "--config".to_owned(),
            config.to_string_lossy().into_owned(),
            "--data-dir".to_owned(),
            data.to_string_lossy().into_owned(),
            "--workspace".to_owned(),
            workspace.to_string_lossy().into_owned(),
            "--strategy".to_owned(),
            "lats".to_owned(),
            "--lats-rollouts".to_owned(),
            "12".to_owned(),
            "--lats-depth".to_owned(),
            "5".to_owned(),
            "--puct-c".to_owned(),
            "1.5".to_owned(),
            "--escalation-threshold".to_owned(),
            "0.25".to_owned(),
            "inspect and classify tool safety".to_owned(),
        ];

        let result = execute_with_control(&args, Some(&control));
        let err = match result {
            Ok(_) => panic!("controlled stop should return Err"),
            Err(e) => e,
        };
        assert_eq!(
            err.code, "agent_controlled_stop",
            "err: {} ({:?})",
            err.message, err.details
        );
        assert_eq!(err.details["agent"], true);
        assert_eq!(err.details["strategy"], "lats");

        let lats_metrics = &err.details["lats_metrics"];
        assert!(!lats_metrics.is_null());
        assert_eq!(lats_metrics["rollouts"], 12);
        assert!(lats_metrics["max_depth_reached"].as_u64().unwrap() <= 5);
        assert!(lats_metrics["nodes_created"].as_u64().unwrap() >= 1);
        assert!(lats_metrics["best_action"].is_number());
        assert!(lats_metrics["best_value"].is_number());
        assert!(lats_metrics["escalated"].is_boolean());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn test_aggregate_lats_metrics_includes_turn_telemetry() {
        assert!(aggregate_lats_metrics_json(None, false, &[], 0, None, 0).is_null());

        let pre = pandora_runtime::LatsSearchMetrics {
            rollouts: 10,
            max_depth_reached: 2,
            nodes_created: 15,
            best_action: Some(0),
            best_value: 0.91,
        };
        let telemetry = vec![
            pandora_runtime::LatsTurnTelemetry::new(
                1,
                "workspace.read",
                false,
                0,
                0,
                1,
                Some(0),
                0.99,
            ),
            pandora_runtime::LatsTurnTelemetry::new(
                2,
                "workspace.patch",
                true,
                6,
                4,
                12,
                Some(2),
                0.94,
            ),
        ];

        let agg = aggregate_lats_metrics_json(
            Some(&pre),
            false,
            &telemetry,
            3,
            Some("test-pnn-digest"),
            7,
        );
        assert_eq!(agg["rollouts"], 16);
        assert_eq!(agg["turn_rollouts"], 6);
        assert_eq!(agg["turn_escalations"], 1);
        assert_eq!(agg["max_depth_reached"], 4);
        assert_eq!(agg["nodes_created"], 28);
        assert_eq!(agg["best_action"], 0);
        assert_eq!(agg["best_value"], 0.91);
        assert_eq!(agg["escalated"], true);
        assert_eq!(agg["pnn_hot_reloads"], 3);
        assert_eq!(agg["active_pnn_digest"], "test-pnn-digest");
        assert_eq!(agg["lats_memo_hits"], 7);
        assert_eq!(agg["turns"].as_array().unwrap().len(), 2);
        assert_eq!(agg["turns"][1]["tool_name"], "workspace.patch");
    }
}
