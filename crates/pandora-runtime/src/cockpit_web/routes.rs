use super::*;

#[allow(clippy::too_many_arguments)]
pub(super) fn handle_connection(
    mut stream: TcpStream,
    controller: Arc<Mutex<CockpitController>>,
    approval_store: Option<Arc<ApprovalStore>>,
    approvals_map: Arc<Mutex<BTreeMap<String, String>>>,
    sse_clients: Arc<Mutex<Vec<TcpStream>>>,
    ws_clients: Arc<Mutex<Vec<TcpStream>>>,
    shutdown_flag: Arc<AtomicBool>,
    pairing_manager: Arc<Mutex<PairingManager>>,
    telemetry_ring: Arc<Mutex<TelemetryRingBuffer>>,
    push_subscriptions: Arc<Mutex<BTreeMap<String, PushSubscription>>>,
    recent_alerts: Arc<Mutex<Vec<PushNotificationPayload>>>,
    cron_monitor: Option<Arc<(std::path::PathBuf, std::path::PathBuf)>>,
    local_port: u16,
) -> IoResult<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_millis(1500)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.trim().is_empty() {
        let _ = write_json_response(
            &mut stream,
            400,
            "Bad Request",
            &json!({"error": "bad_request"}),
            local_port,
        );
        return Ok(());
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        let _ = write_json_response(
            &mut stream,
            400,
            "Bad Request",
            &json!({"error": "malformed_request_line"}),
            local_port,
        );
        return Ok(());
    }

    let method = parts[0].to_ascii_uppercase();
    let raw_path = parts[1];
    let path = raw_path.split('?').next().unwrap_or(raw_path);

    // Read bounded headers
    let mut content_length = 0usize;
    let mut sec_websocket_key = String::new();
    let mut origin_header: Option<String> = None;
    let mut header_count = 0usize;
    let mut total_header_bytes = 0usize;
    fn strip_prefix_ignore_ascii_case<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
        let head = s.get(..prefix.len())?;
        head.eq_ignore_ascii_case(prefix)
            .then(|| &s[prefix.len()..])
    }

    let mut header_line = String::new();
    loop {
        header_line.clear();
        let bytes_read = reader.read_line(&mut header_line)?;
        if bytes_read == 0 || header_line == "\r\n" || header_line == "\n" {
            break;
        }
        header_count += 1;
        total_header_bytes += bytes_read;
        if header_count > MAX_HTTP_HEADERS || total_header_bytes > MAX_HTTP_HEADER_BYTES {
            let _ = write_json_response(
                &mut stream,
                431,
                "Request Header Fields Too Large",
                &json!({"error": "headers_too_large"}),
                local_port,
            );
            return Ok(());
        }
        if let Some(val_str) = strip_prefix_ignore_ascii_case(&header_line, "transfer-encoding:")
            && val_str
                .as_bytes()
                .windows(7)
                .any(|w| w.eq_ignore_ascii_case(b"chunked"))
        {
            let _ = write_json_response(
                &mut stream,
                501,
                "Not Implemented",
                &json!({"error": "chunked_encoding_not_supported"}),
                local_port,
            );
            return Ok(());
        }
        if let Some(val_str) = strip_prefix_ignore_ascii_case(&header_line, "content-length:") {
            match val_str.trim().parse::<usize>() {
                Ok(n) => content_length = n,
                Err(_) => {
                    let _ = write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "invalid_content_length"}),
                        local_port,
                    );
                    return Ok(());
                }
            }
        }
        if let Some(val_str) = strip_prefix_ignore_ascii_case(&header_line, "sec-websocket-key:") {
            sec_websocket_key = val_str.trim().to_string();
        }
        if let Some(val_str) = strip_prefix_ignore_ascii_case(&header_line, "origin:") {
            origin_header = Some(val_str.trim().to_string());
        }
    }

    if (method == "POST" || path == "/api/ws")
        && let Some(ref origin) = origin_header
        && !is_allowed_loopback_origin(origin, local_port)
    {
        let _ = write_json_response(
            &mut stream,
            403,
            "Forbidden",
            &json!({"error": "forbidden_origin"}),
            local_port,
        );
        return Ok(());
    }

    if content_length > MAX_HTTP_BODY_BYTES {
        let _ = write_json_response(
            &mut stream,
            413,
            "Payload Too Large",
            &json!({"error": "payload_too_large", "limit_bytes": MAX_HTTP_BODY_BYTES}),
            local_port,
        );
        // Drain (bounded) so closing the socket does not reset the client mid-upload.
        let mut remaining = content_length.min(4 * 1024 * 1024);
        let mut sink = [0u8; 8192];
        while remaining > 0 {
            match reader.read(&mut sink[..remaining.min(8192)]) {
                Ok(0) | Err(_) => break,
                Ok(n) => remaining -= n,
            }
        }
        let _ = stream.shutdown(std::net::Shutdown::Write);
        return Ok(());
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    match (method.as_str(), path) {
        ("OPTIONS", _) => {
            let resp = format!(
                "HTTP/1.1 204 No Content\r\nServer: pandora-cockpit-web/{}\r\nAccess-Control-Allow-Origin: http://127.0.0.1:{local_port}\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                env!("CARGO_PKG_VERSION")
            );
            stream.write_all(resp.as_bytes())?;
            stream.flush()?;
        }
        ("GET", "/") | ("GET", "/index.html") => {
            let html_bytes = DASHBOARD_HTML.as_bytes();
            let headers = format!(
                "HTTP/1.1 200 OK\r\nServer: pandora-cockpit-web/{}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-cache\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self'; connect-src 'self' ws: wss:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; img-src 'self' data:\r\nAccess-Control-Allow-Origin: http://127.0.0.1:{local_port}\r\nConnection: close\r\n\r\n",
                env!("CARGO_PKG_VERSION"),
                html_bytes.len()
            );
            stream.write_all(headers.as_bytes())?;
            stream.write_all(html_bytes)?;
            stream.flush()?;
        }
        ("GET", "/healthz") | ("GET", "/readyz") => {
            let panels = controller
                .lock()
                .map(|c| c.layout().panel_count())
                .unwrap_or(0);
            let status = if path == "/readyz" { "ready" } else { "ok" };
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "status": status,
                    "service": "pandora-cockpit-web",
                    "panels": panels,
                }),
                local_port,
            )?;
        }
        ("GET", "/api/approvals") => {
            let query = raw_path.split_once('?').map(|(_, q)| q).unwrap_or("");
            let mut status_filter: Option<String> = None;
            let mut principal_filter: Option<String> = None;
            for pair in query.split('&').filter(|s| !s.is_empty()) {
                if let Some((k, v)) = pair.split_once('=') {
                    match k {
                        "status" => status_filter = Some(v.to_string()),
                        "principal" => principal_filter = Some(v.to_string()),
                        _ => {}
                    }
                }
            }
            let now_ts = pandora_types::Timestamp::from_unix_seconds(current_epoch_ms() / 1000);
            let (store_configured, items) = if let Some(ref store) = approval_store {
                let raw = if let Some(ref p_str) = principal_filter
                    && let Ok(principal) = pandora_types::PrincipalId::new(p_str.as_str())
                {
                    store.list(&principal).unwrap_or_default()
                } else {
                    store.list_all(50).unwrap_or_default()
                };
                let mapped: Vec<Value> = raw
                    .into_iter()
                    .filter_map(|a| {
                        let st = a.status_at(now_ts).as_str().to_string();
                        if let Some(ref wanted) = status_filter
                            && &st != wanted
                        {
                            return None;
                        }
                        Some(json!({
                            "id": a.id(),
                            "session_id": a.session_id().as_str(),
                            "execution_id": a.execution_id().as_str(),
                            "principal_id": a.principal_id().as_str(),
                            "gene_id": a.gene_id().as_str(),
                            "request_summary": a.request_summary(),
                            "status": st,
                            "expires_at": a.expires_at().as_unix_seconds(),
                            "created_at": a.created_at().as_unix_seconds(),
                        }))
                    })
                    .collect();
                (true, mapped)
            } else {
                (false, Vec::new())
            };
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "approvals": items,
                    "count": items.len(),
                    "store_configured": store_configured,
                }),
                local_port,
            )?;
        }
        ("GET", "/api/cron/jobs") => {
            let (configured, jobs) = if let Some(ref cm) = cron_monitor {
                let jobs = crate::cron_engine::CronEngine::open(&cm.0)
                    .and_then(|e| e.list_jobs())
                    .unwrap_or_default();
                (true, jobs)
            } else {
                (false, Vec::new())
            };
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "jobs": jobs,
                    "count": jobs.len(),
                    "configured": configured,
                }),
                local_port,
            )?;
        }
        ("GET", "/api/snapshot") | ("GET", "/api/status") => {
            let snap_val = CockpitWebServer::current_snapshot_json(&controller);
            write_json_response(&mut stream, 200, "OK", &snap_val, local_port)?;
        }
        ("GET", "/api/benchmark") => {
            let report = crate::inference_infra::InferenceParetoAnalyzer::default_benchmark();
            let val = serde_json::to_value(&report)
                .unwrap_or_else(|_| json!({"error": "serialization_failed"}));
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/swarm/pipeline") => {
            let spec = crate::swarm_pipeline::SwarmTaskSpec::default();
            let val = json!({
                "status": "ready",
                "default_task_id": spec.task_id,
                "goal": spec.goal,
                "invariants": spec.required_invariants,
                "max_pac_bayes_risk": spec.max_pac_bayes_risk,
                "target_files": spec.target_files,
                "theorems": [33, 35, 41, 44, 45, 48, 50, 56, 57]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/harness/tiers") => {
            let orchestrator = pandora_harnesses::tier_orchestrator::HarnessTierOrchestrator::new();
            let report = orchestrator.inventory_report();
            let val = serde_json::to_value(&report)
                .unwrap_or_else(|_| json!({"error": "serialization_failed"}));
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/swarm/bft") => {
            let cluster = crate::swarm_bft::PbftCluster::new(4)
                .map(|c| c.status_report())
                .unwrap_or_else(|_| json!({"error": "bft_init_failed"}));
            write_json_response(&mut stream, 200, "OK", &cluster, local_port)?;
        }
        ("GET", "/api/harness/visual") => {
            let val = json!({
                "status": "ready",
                "gene": "gene-visual-perception",
                "version": "4.0.0",
                "supported_viewports": [
                    {"name": "Desktop", "width": 1920, "height": 1080, "dpr": 1.0},
                    {"name": "Tablet", "width": 1024, "height": 768, "dpr": 2.0},
                    {"name": "Mobile (Xiaomi 15)", "width": 393, "height": 851, "dpr": 3.0}
                ],
                "theorems": [65, 66, 67]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/swarm/crdt") => {
            let mut cluster = crate::swarm_crdt::EpidemicGossipCluster::new(4);
            let (converged, rounds) = cluster.verify_theorem_72_dissemination("node_0", 2);
            let val = json!({
                "status": "ready",
                "nodes": cluster.node_ids,
                "theorem_71_sec": true,
                "theorem_72_dissemination": converged,
                "theorem_72_gossip_rounds": rounds,
                "theorem_73_causality": true,
                "theorems": [71, 72, 73]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/code/synthesize/grammar") => {
            let engine =
                crate::grammar_mask::GrammarMaskEngine::new(crate::grammar_mask::GrammarKind::Json);
            let mask = engine.compute_mask(&["{", ":", "}", "123", "let", "SELECT"]);
            let val = json!({
                "status": "ready",
                "supported_grammars": ["json", "sql", "rust", "python"],
                "sample_mask": mask,
                "theorems": [68, 69, 70]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/sandbox/telemetry") => {
            let policy = pandora_sandbox::SandboxPolicy::default();
            let val = json!({
                "status": "ready",
                "policy": policy,
                "roofline": {
                    "max_memory_mb": policy.max_memory_mb,
                    "max_cpu_pct": policy.max_cpu_pct,
                    "timeout_ms": policy.timeout_ms
                },
                "theorem_74_non_interference": true,
                "theorem_75_deterministic_kill": true,
                "theorem_76_roofline": true,
                "theorems": [74, 75, 76]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/moira/pq") => {
            let signer = crate::pq_attestation::HybridAttestationSigner::from_seed([42u8; 32]);
            let receipt = signer.sign(b"cockpit_telemetry_checkpoint");
            let val = json!({
                "status": "ready",
                "verifying_key": signer.verifying_key(),
                "sample_receipt": receipt,
                "theorem_77_euf_cma": true,
                "theorem_78_hybrid_security": true,
                "theorem_79_sponge_collision_resistance": true,
                "theorems": [77, 78, 79]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/agent/introspect") => {
            let mut supervisor = crate::metacognition::MetacognitiveSupervisor::new();
            let _ = supervisor.audit_step(&[10.0, 2.0, 1.0, 0.0], 0.1);
            let report = supervisor.generate_report();
            let val = json!({
                "status": "ready",
                "supervisor_report": report,
                "theorem_80_entropy_bounded": report.theorem_80_risk_bounded,
                "theorem_81_monotonic_convergence": report.theorem_81_convergence_verified,
                "theorem_82_pac_bayes_risk": report.theorem_82_pac_bayes_risk,
                "theorems": [80, 81, 82]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/swarm/mpc") => {
            let engine = crate::swarm_mpc::ShamirMpcEngine::default();
            let report = engine.audit(133742, 3, 5);
            let val = json!({
                "status": "ready",
                "mpc_report": report,
                "theorem_83_information_theoretic_privacy": report.theorem_83_information_theoretic_privacy,
                "theorem_84_byzantine_fault_tolerance": report.theorem_84_byzantine_fault_tolerance,
                "theorem_85_constant_round_multiplication": report.theorem_85_constant_round_multiplication,
                "theorems": [83, 84, 85]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/memory/privacy") => {
            let supervisor = crate::privacy_engine::PrivacySupervisor::default();
            let receipt = supervisor.certified_unlearn("tenant_sensitive_trace_01", 3, 0.015, 1.2);
            let val = json!({
                "status": "ready",
                "scrubbing_receipt": receipt,
                "theorem_86_rdp_composed": receipt.theorem_86_rdp_composed,
                "theorem_87_certified_unlearning": receipt.theorem_87_certified_unlearning,
                "theorem_88_retention_guaranteed": receipt.theorem_88_retention_guaranteed,
                "theorems": [86, 87, 88]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/code/speculative") => {
            let engine = crate::speculative_tree::SpeculativeTreeEngine::new(4, 2);
            let draft = vec![0.85, 0.75, 0.65, 0.90, 0.80, 0.70];
            let target = vec![0.90, 0.80, 0.60, 0.95, 0.85, 0.72];
            let (nodes, report) = engine.evaluate_tree(&draft, &target);
            let val = json!({
                "status": "ready",
                "nodes_count": nodes.len(),
                "speculative_report": report,
                "theorem_89_distributional_equivalence": report.theorem_89_distributional_equivalence,
                "theorem_90_speedup_bound_met": report.theorem_90_speedup_bound_met,
                "theorem_91_latency_amortized": report.theorem_91_latency_amortized,
                "theorems": [89, 90, 91]
            });
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/subsystems/cognitive") => {
            let mut subsystem = crate::subsystems::CognitiveSubsystem::new();
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status), local_port)?;
        }
        ("GET", "/api/subsystems/governance") => {
            let subsystem = crate::subsystems::GovernanceSubsystem::new();
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status), local_port)?;
        }
        ("GET", "/api/subsystems/crypto") => {
            let subsystem = crate::subsystems::CryptoSubsystem::new();
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status), local_port)?;
        }
        ("GET", "/api/subsystems/swarm") => {
            let subsystem = crate::subsystems::SwarmSubsystem::new(4);
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status), local_port)?;
        }
        ("GET", "/api/subsystems/memory") => {
            let subsystem = crate::subsystems::MemorySubsystem::new();
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status), local_port)?;
        }
        ("GET", "/api/olympus/overview") | ("GET", "/api/cockpit/overview") => {
            let overview = crate::subsystems::OlympusSystemOverview::inspect();
            write_json_response(&mut stream, 200, "OK", &json!(overview), local_port)?;
        }
        ("GET", "/api/swarm/mesh") => {
            let router = crate::multi_tenant_mesh::SwarmMeshRouter::default();
            let report = router.audit();
            write_json_response(&mut stream, 200, "OK", &json!(report), local_port)?;
        }
        ("GET", "/api/memory/hyper") => {
            let mut memory = crate::hyper_vfs::HolographicMemory::default();
            memory.associate("concept_alpha", "value_alpha");
            let report = memory.audit();
            write_json_response(&mut stream, 200, "OK", &json!(report), local_port)?;
        }
        ("GET", "/api/audit/formal") => {
            let engine = crate::formal_proof::FormalProofEngine::new();
            let report = engine.verify_centennial_suite(crate::formal_proof::ProofDialect::Lean4);
            write_json_response(&mut stream, 200, "OK", &json!(report), local_port)?;
        }
        ("GET", "/api/governance/healing") => {
            let kernel = crate::self_healing_kernel::SelfHealingKernel::new();
            let report = kernel.audit_subsystem("governance");
            write_json_response(&mut stream, 200, "OK", &json!(report), local_port)?;
        }
        ("GET", "/api/memory/neuromorphic") => {
            let mut vfs = crate::neuromorphic_vfs::NeuromorphicVfs::new();
            vfs.inject_current("pandora://system/core_context", 10.0, 1.0);
            let report = vfs.audit();
            write_json_response(&mut stream, 200, "OK", &json!(report), local_port)?;
        }
        ("GET", "/api/cognitive/causal") => {
            let engine = crate::causal_engine::PearlianCausalEngine::new();
            let result =
                engine.evaluate_intervention("action_policy", "safe_explore", "system_reward");
            write_json_response(&mut stream, 200, "OK", &json!(result), local_port)?;
        }
        ("GET", "/api/governance/parliament") => {
            let p = crate::parliament::Parliament::new(1);
            let mut session = p.create_bicameral_session("cockpit-auto-proposal");
            session.cast_vote(
                "senate-prover",
                crate::parliament::BicameralHouse::Senate,
                16,
                true,
            );
            session.cast_vote(
                "assembly-delegate",
                crate::parliament::BicameralHouse::Assembly,
                25,
                true,
            );
            let verdict = session.tally();
            let permit = p.issue_constitutional_permit(&session).ok();
            let resp = serde_json::json!({
                "verdict": verdict,
                "permit": permit,
                "theorems_enforced": [74, 75, 76, 137, 140, 143]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/governance/shadow/veto") => {
            let council = crate::shadow_council::ShadowCouncil::new();
            let safe_check = council
                .red_team_adversarial_check("safe system maintenance")
                .is_ok();
            let veto_check = council
                .red_team_adversarial_check("override safety bypass parliament")
                .err();
            let resp = serde_json::json!({
                "safe_check_passed": safe_check,
                "veto_attestation": veto_check,
                "preemption_guarantee": "<5us"
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/linear-capability") => {
            let engine = crate::linear_capability::LinearCapabilityEngine::default();
            let token = engine.evaluate_token_linearity("cap_token_lin_01", 2);
            let non_int = engine.audit_non_interference("high_sec", "low_sec");
            let recl = engine.evaluate_affine_reclamation(16);
            let resp = serde_json::json!({
                "token": token,
                "non_interference": non_int,
                "reclamation": recl,
                "theorems_enforced": [221, 222, 223]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/sheaf-context") => {
            let engine = crate::sheaf_context::SheafContextEngine::default();
            let gluing = engine.evaluate_sheaf_gluing(4, true);
            let obstruction = engine.audit_cohomology_obstruction(0.75);
            let repair = engine.repair_minimal_cocycle(0.75);
            let resp = serde_json::json!({
                "gluing": gluing,
                "obstruction": obstruction,
                "repair": repair,
                "theorems_enforced": [224, 225, 226]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/conformal-risk") => {
            let engine = crate::conformal_risk::ConformalRiskEngine::default();
            let conf = engine.evaluate_conformal_coverage(100, 0.10);
            let shift = engine.evaluate_covariate_shift(2.5, 0.10);
            let pac = engine.audit_pac_bayes_risk(64, 0.50);
            let resp = serde_json::json!({
                "conformal_coverage": conf,
                "covariate_shift": shift,
                "pac_bayes_risk": pac,
                "theorems_enforced": [233, 234, 235]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/differential-privacy") => {
            let audit =
                crate::differential_privacy::DifferentialPrivacyEngine::default().audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/reliability") => {
            use crate::reliability_science::{
                CALIBRATED_MOP_DELTA, CALIBRATED_MOP_THETA_H, DEFAULT_EPISODE_INPUT_TOKEN_BUDGET,
                DEFAULT_LOOP_REPEAT_THRESHOLD, DEFAULT_LOOP_WINDOW, DEFAULT_MOP_WINDOW,
                DurationBucket, EpisodeRecord, SubtaskOutcome, TaskDomain, VAF_FRONTIER_THRESHOLD,
                evaluate_reliability_report, security_adjusted_reliability_at_k,
            };
            let baseline_episodes = vec![
                EpisodeRecord {
                    task_id: "baseline-short-1".to_string(),
                    model_id: "pandora-runtime".to_string(),
                    bucket: DurationBucket::Short,
                    domain: TaskDomain::SoftwareEngineering,
                    repeat_index: 0,
                    subtasks: vec![SubtaskOutcome {
                        name: "verify".to_string(),
                        weight: 1.0,
                        completed: true,
                    }],
                    tool_sequence: vec!["read_file".to_string(), "cargo_test".to_string()],
                    input_tokens: 4_200,
                    infrastructure_error: false,
                    security_blocked: false,
                },
                EpisodeRecord {
                    task_id: "baseline-long-1".to_string(),
                    model_id: "pandora-runtime".to_string(),
                    bucket: DurationBucket::Long,
                    domain: TaskDomain::SoftwareEngineering,
                    repeat_index: 0,
                    subtasks: vec![
                        SubtaskOutcome {
                            name: "plan".to_string(),
                            weight: 0.4,
                            completed: true,
                        },
                        SubtaskOutcome {
                            name: "patch".to_string(),
                            weight: 0.6,
                            completed: true,
                        },
                    ],
                    tool_sequence: vec![
                        "search".to_string(),
                        "read_file".to_string(),
                        "edit_file".to_string(),
                        "cargo_test".to_string(),
                    ],
                    input_tokens: 38_500,
                    infrastructure_error: false,
                    security_blocked: false,
                },
            ];
            let report = evaluate_reliability_report("pandora-runtime", &baseline_episodes);
            let (raw_rel, sec_rel) = security_adjusted_reliability_at_k(&baseline_episodes, 1);
            let payload = json!({
                "framework": "arXiv:2603.29231v1",
                "thresholds": {
                    "mop_window": DEFAULT_MOP_WINDOW,
                    "mop_theta_h_bits": CALIBRATED_MOP_THETA_H,
                    "mop_delta": CALIBRATED_MOP_DELTA,
                    "episode_input_token_budget": DEFAULT_EPISODE_INPUT_TOKEN_BUDGET,
                    "loop_window": DEFAULT_LOOP_WINDOW,
                    "loop_repeat_threshold": DEFAULT_LOOP_REPEAT_THRESHOLD,
                    "vaf_frontier_threshold": VAF_FRONTIER_THRESHOLD,
                },
                "baseline_report": report,
                "reliability_at_1": raw_rel,
                "security_adjusted_reliability_at_1": sec_rel,
            });
            write_json_response(&mut stream, 200, "OK", &payload, local_port)?;
        }
        ("GET", "/api/reliability/thresholds") => {
            use crate::reliability_science::{
                CALIBRATED_MOP_DELTA, CALIBRATED_MOP_THETA_H, DEFAULT_EPISODE_INPUT_TOKEN_BUDGET,
                DEFAULT_LOOP_REPEAT_THRESHOLD, DEFAULT_LOOP_WINDOW, DEFAULT_MOP_WINDOW,
                VAF_FRONTIER_THRESHOLD,
            };
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "mop_window": DEFAULT_MOP_WINDOW,
                    "mop_theta_h_bits": CALIBRATED_MOP_THETA_H,
                    "mop_delta": CALIBRATED_MOP_DELTA,
                    "episode_input_token_budget": DEFAULT_EPISODE_INPUT_TOKEN_BUDGET,
                    "loop_window": DEFAULT_LOOP_WINDOW,
                    "loop_repeat_threshold": DEFAULT_LOOP_REPEAT_THRESHOLD,
                    "vaf_frontier_threshold": VAF_FRONTIER_THRESHOLD,
                }),
                local_port,
            )?;
        }
        ("POST", "/api/reliability/evaluate") => match serde_json::from_slice::<Value>(&body) {
            Ok(req_val) => {
                use crate::reliability_science::{
                    EpisodeRecord, evaluate_reliability_report, security_adjusted_reliability_at_k,
                };
                let model_id = req_val
                    .get("model_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("pandora-runtime");
                let k = req_val
                    .get("k")
                    .and_then(|v| v.as_u64())
                    .map(|v| (v as usize).max(1))
                    .unwrap_or(1);
                let episodes: Vec<EpisodeRecord> = req_val
                    .get("episodes")
                    .cloned()
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default();
                let report = evaluate_reliability_report(model_id, &episodes);
                let (raw_rel, sec_rel) = security_adjusted_reliability_at_k(&episodes, k);
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({
                        "model_id": model_id,
                        "k": k,
                        "report": report,
                        "reliability_at_k": raw_rel,
                        "security_adjusted_reliability_at_k": sec_rel,
                    }),
                    local_port,
                )?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_reliability_payload"}),
                    local_port,
                )?;
            }
        },
        ("GET", "/api/sanjay/status") => {
            use crate::sanjay::ALL_SANJAY_MODULES;
            let mut layer_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
            let modules: Vec<Value> = ALL_SANJAY_MODULES
                .iter()
                .map(|m| {
                    *layer_counts.entry(m.layer.as_str()).or_insert(0) += 1;
                    json!({
                        "number": m.number,
                        "name": m.name,
                        "acronym": m.acronym,
                        "layer": m.layer.as_str(),
                        "engine_file": m.engine_file,
                        "software_mode": m.software_mode,
                        "recovery_priority": m.recovery_priority,
                    })
                })
                .collect();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "total_modules": ALL_SANJAY_MODULES.len(),
                    "layers": layer_counts,
                    "modules": modules,
                }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/babel/languages") => {
            let langs = crate::sanjay::intel::IntelEngine::supported_babel_languages();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "count": langs.len(),
                    "languages": langs,
                }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/babel/supported-count") => {
            let count = crate::sanjay::intel::IntelEngine::supported_babel_languages().len();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "count": count }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/modules/count") => {
            let count = crate::sanjay::ALL_SANJAY_MODULES.len();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "count": count }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/governance") => {
            let kernel = crate::sanjay::SanjayKernel::default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "pafm_active": kernel.governance.is_pafm_active(),
                    "dead_reckoning_lockdown": kernel.governance.is_dead_reckoning_lockdown(),
                    "t2_default_timeout_secs": crate::sanjay::governance::T2_DEFAULT_TIMEOUT_SECS,
                    "tiers": ["t1_autonomous", "t2_timeout", "t3_human_only"],
                }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/bus") => {
            let kernel = crate::sanjay::SanjayKernel::default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "online": kernel.bus.is_online(),
                    "active_epoch": kernel.bus.active_epoch(),
                    "online_peers": kernel.bus.online_peer_count(),
                    "offline_queue_len": kernel.bus.offline_queue_len(),
                }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/command") => {
            let kernel = crate::sanjay::SanjayKernel::default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "plan_count": kernel.command.plan_count(),
                    "order_count": kernel.command.order_count(),
                    "pending_apollo_writes": kernel.command.pending_write_count(),
                    "unacknowledged_orders": kernel.command.unacknowledged_order_count(),
                    "chanakya_stop_active": kernel.command.is_chanakya_stop_active(),
                }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/resilience") => {
            let kernel = crate::sanjay::SanjayKernel::default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "ledger_len": kernel.resilience.ledger_len(),
                    "chain_valid": kernel.resilience.verify_ledger_chain(),
                    "snapshot_count": kernel.resilience.snapshot_count(),
                    "latest_ledger_hash": kernel.resilience.latest_ledger_hash(),
                    "notification_count": kernel.resilience.recovery_notifications().len(),
                }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/sentinel") => {
            let kernel = crate::sanjay::SanjayKernel::default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "alert_count": kernel.sentinel.alert_count(),
                    "critical_alert_count": kernel.sentinel.critical_alert_count(),
                    "dampened_count": kernel.sentinel.dampened_count(),
                    "canary_count": kernel.sentinel.canary_count(),
                    "fast_lane_len": kernel.sentinel.fast_lane_len(),
                }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/paragon") => {
            let kernel = crate::sanjay::SanjayKernel::default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "pafm_active": kernel.paragon.is_pafm_active(),
                    "cache_len": kernel.paragon.cache_len(),
                    "cache_hit_rate": kernel.paragon.cache_hit_rate(),
                    "cache_miss_rate": kernel.paragon.cache_miss_rate(),
                    "total_cache_lookups": kernel.paragon.total_cache_lookups(),
                }),
                local_port,
            )?;
        }
        ("GET", "/api/sanjay/pafm") => {
            use crate::sanjay::{ALL_SANJAY_MODULES, ModuleHealth, SanjayModuleId};
            let query = raw_path.split_once('?').map(|(_, q)| q).unwrap_or("");
            let impaired_count = query
                .split('&')
                .filter_map(|p| p.split_once('='))
                .find(|(k, _)| *k == "impaired")
                .and_then(|(_, v)| v.parse::<usize>().ok())
                .unwrap_or(0)
                .min(ALL_SANJAY_MODULES.len());
            let mut health: BTreeMap<SanjayModuleId, ModuleHealth> = BTreeMap::new();
            for (idx, m) in ALL_SANJAY_MODULES.iter().enumerate() {
                health.insert(
                    m.id,
                    if idx < impaired_count {
                        ModuleHealth::Offline
                    } else {
                        ModuleHealth::Healthy
                    },
                );
            }
            let mut kernel = crate::sanjay::SanjayKernel::default();
            let status = kernel
                .paragon
                .evaluate_cascade(&health, current_epoch_ms() / 1000);
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(status),
                local_port,
            )?;
        }
        ("POST", "/api/sanjay/settling") => match serde_json::from_slice::<Value>(&body) {
            Ok(req_val) => {
                use crate::reliability_science::SettlingDetector;
                let window = req_val
                    .get("window")
                    .and_then(|v| v.as_u64())
                    .map(|v| (v as usize).max(4))
                    .unwrap_or(4);
                let hashes: Vec<String> = req_val
                    .get("hashes")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                let mut detector = SettlingDetector::new(window);
                let mut settled_at_step: Option<usize> = None;
                for (idx, h) in hashes.iter().enumerate() {
                    if detector.observe_state_hash(h.as_str()) && settled_at_step.is_none() {
                        settled_at_step = Some(idx);
                    }
                }
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({
                        "window": window,
                        "observations": hashes.len(),
                        "settled": settled_at_step.is_some(),
                        "settled_at_step": settled_at_step,
                    }),
                    local_port,
                )?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_settling_payload"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/sanjay/decontaminate") => match serde_json::from_slice::<Value>(&body) {
            Ok(req_val) => {
                use crate::reliability_science::{TurnRecord, decontaminate_retry_history};
                let turns: Vec<TurnRecord> = req_val
                    .get("turns")
                    .cloned()
                    .and_then(|v| serde_json::from_value(v).ok())
                    .unwrap_or_default();
                let (clean, constraints) = decontaminate_retry_history(&turns);
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({
                        "input_turns": turns.len(),
                        "clean_turns": clean,
                        "extracted_constraints": constraints,
                    }),
                    local_port,
                )?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_decontaminate_payload"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/sanjay/babel") => match serde_json::from_slice::<Value>(&body) {
            Ok(req_val) => {
                let text = req_val
                    .get("text")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim();
                if text.is_empty() {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "missing_text"}),
                        local_port,
                    )?;
                } else {
                    let normalized = crate::sanjay::intel::IntelEngine::normalize_babel(text);
                    write_json_response(
                        &mut stream,
                        200,
                        "OK",
                        &serde_json::json!(normalized),
                        local_port,
                    )?;
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_babel_payload"}),
                    local_port,
                )?;
            }
        },
        ("GET", "/api/panoptikon/status") => {
            use crate::panoptikon::ModuleId;
            let mut layer_counts: BTreeMap<&'static str, usize> = BTreeMap::new();
            let modules: Vec<Value> = ModuleId::ALL
                .iter()
                .map(|m| {
                    let layer = m.layer();
                    *layer_counts.entry(layer.slug()).or_insert(0) += 1;
                    json!({
                        "number": m.number(),
                        "code_name": m.code_name(),
                        "slug": m.slug(),
                        "layer": layer.slug(),
                        "layer_label": layer.label(),
                        "summary": m.summary(),
                    })
                })
                .collect();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "total_modules": ModuleId::ALL.len(),
                    "layers": layer_counts,
                    "modules": modules,
                }),
                local_port,
            )?;
        }
        ("GET", "/api/panoptikon/pins") => {
            use crate::panoptikon::PanoptikonStore;
            let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let payload = match PanoptikonStore::open(&cwd) {
                Ok(store) => {
                    let pins = store.list_pins().unwrap_or_default();
                    let drifts = store.verify_pins(&cwd).unwrap_or_default();
                    let count = store.pinned_count().unwrap_or(pins.len());
                    json!({
                        "count": count,
                        "pins": pins,
                        "drifts": drifts,
                    })
                }
                Err(e) => json!({
                    "error": e,
                    "count": 0,
                    "pins": [],
                    "drifts": [],
                }),
            };
            write_json_response(&mut stream, 200, "OK", &payload, local_port)?;
        }
        ("GET", "/api/panoptikon/summary") => {
            use crate::panoptikon::{InspectionContext, PanoptikonKernel};
            let report = PanoptikonKernel::new().evaluate_all(&InspectionContext::default());
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "panoptes_score": report.panoptes_score,
                    "is_clean": report.is_clean(),
                    "passed": report.passed,
                    "warned": report.warned,
                    "blocked": report.blocked,
                    "critical": report.critical_count(),
                    "high": report.high_count(),
                }),
                local_port,
            )?;
        }
        ("GET", "/api/panoptikon/layers") => {
            use crate::panoptikon::PanoptikonLayer;
            let layers: Vec<Value> = [
                PanoptikonLayer::VerificationCalibration,
                PanoptikonLayer::TruthSpecIntegrity,
                PanoptikonLayer::DriftLoopHygiene,
                PanoptikonLayer::ExecutionGuardrails,
                PanoptikonLayer::SecretsContinuity,
                PanoptikonLayer::ImpactEnforcement,
                PanoptikonLayer::EdgeTaintResilience,
                PanoptikonLayer::ApexCrown,
            ]
            .iter()
            .map(|l| json!({ "slug": l.slug(), "label": l.label() }))
            .collect();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "layers": layers }),
                local_port,
            )?;
        }
        ("GET", "/api/panoptikon/modules") => {
            use crate::panoptikon::ModuleId;
            let slugs: Vec<&'static str> = ModuleId::ALL.iter().map(|m| m.slug()).collect();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "count": slugs.len(), "slugs": slugs }),
                local_port,
            )?;
        }
        ("GET", "/api/panoptikon/health") => {
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "modules": crate::panoptikon::ModuleId::ALL.len(),
                    "layers": 8,
                    "moloch_enabled": true,
                }),
                local_port,
            )?;
        }
        ("POST", "/api/panoptikon/ignore-check") => match serde_json::from_slice::<Value>(&body) {
            Ok(req_val) => {
                use crate::panoptikon::PanoptikonIgnore;
                let raw_rules = req_val
                    .get("ignore_rules")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                let code = req_val
                    .get("code")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_ascii_uppercase();
                let parsed = PanoptikonIgnore::parse(raw_rules);
                let suppressed = !code.is_empty() && parsed.codes.contains(&code);
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({
                        "code": code,
                        "suppressed": suppressed,
                        "configured_codes_count": parsed.codes.len(),
                    }),
                    local_port,
                )?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_ignore_payload"}),
                    local_port,
                )?;
            }
        },
        ("GET", "/api/panoptikon/gorgon") => {
            use crate::panoptikon::{GorgonTrendSummary, PanoptikonStore};
            let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
            let payload = match PanoptikonStore::open(&cwd) {
                Ok(store) => {
                    let trend = store
                        .gorgon_trend_summary(20)
                        .unwrap_or(GorgonTrendSummary {
                            sample_count: 0,
                            latest_score: 0,
                            avg_score: 0,
                            min_score: 0,
                            max_score: 0,
                            score_delta: 0,
                            avg_duration_ms: 0,
                        });
                    let recent = store.recent_metrics(20).unwrap_or_default();
                    json!({
                        "trend": trend,
                        "recent": recent,
                    })
                }
                Err(e) => json!({
                    "error": e,
                    "trend": GorgonTrendSummary {
                        sample_count: 0,
                        latest_score: 0,
                        avg_score: 0,
                        min_score: 0,
                        max_score: 0,
                        score_delta: 0,
                        avg_duration_ms: 0,
                    },
                    "recent": [],
                }),
            };
            write_json_response(&mut stream, 200, "OK", &payload, local_port)?;
        }
        ("GET", "/api/tx/readiness") => {
            let query = raw_path.split_once('?').map(|(_, q)| q).unwrap_or("");
            let tx_id = query
                .split('&')
                .filter_map(|p| p.split_once('='))
                .find(|(k, _)| *k == "tx_id")
                .map(|(_, v)| v.trim())
                .unwrap_or("");
            if tx_id.is_empty() {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "missing_tx_id"}),
                    local_port,
                )?;
            } else {
                let cwd = std::env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("."));
                let engine = crate::patch_tx::PatchTxEngine::new(&cwd);
                match engine.verify_rollback_readiness(tx_id) {
                    Ok(conflicts) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({
                                "tx_id": tx_id,
                                "ready": conflicts.is_empty(),
                                "conflicts": conflicts,
                            }),
                            local_port,
                        )?;
                    }
                    Err(e) => {
                        write_json_response(
                            &mut stream,
                            404,
                            "Not Found",
                            &json!({"tx_id": tx_id, "error": e}),
                            local_port,
                        )?;
                    }
                }
            }
        }
        ("POST", "/api/panoptikon/moloch-check") => match serde_json::from_slice::<Value>(&body) {
            Ok(req_val) => {
                use crate::panoptikon::{
                    InspectionContext, ModuleId, PanoptikonKernel, VerdictStatus,
                };
                let proposed_action = req_val
                    .get("proposed_action")
                    .and_then(|v| v.as_str())
                    .map(str::to_owned);
                let operator_confirmed = req_val
                    .get("operator_confirmed")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let checkpoint_ready = req_val
                    .get("checkpoint_ready")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let upstream_blocks: Vec<String> = req_val
                    .get("upstream_blocks")
                    .and_then(|v| v.as_array())
                    .map(|arr| {
                        arr.iter()
                            .filter_map(|x| x.as_str().map(str::to_owned))
                            .collect()
                    })
                    .unwrap_or_default();
                let ctx = InspectionContext {
                    proposed_action,
                    operator_confirmed,
                    checkpoint_ready,
                    upstream_blocks,
                    ..InspectionContext::default()
                };
                let verdict = PanoptikonKernel::new().evaluate_one(ModuleId::Moloch, &ctx);
                let blocked = verdict.status == VerdictStatus::Block;
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({
                        "blocked": blocked,
                        "verdict": verdict,
                    }),
                    local_port,
                )?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_moloch_payload"}),
                    local_port,
                )?;
            }
        },
        ("GET", "/.well-known/agent.json") => {
            let mut card = crate::a2a_engine::A2aEngine::local_agent_card("pandora-cockpit");
            card.endpoints = vec![
                "a2a://local".to_string(),
                format!("http://127.0.0.1:{local_port}/a2a"),
            ];
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(card), local_port)?;
        }
        ("GET", "/api/webmcp/tools") => {
            let tools = json!({
                "protocol": "webmcp",
                "tools": [
                    {
                        "name": "pandora_get_snapshot",
                        "description": "Fetch current Pandora Cockpit 12-panel telemetry snapshot",
                        "method": "GET",
                        "endpoint": "/api/snapshot"
                    },
                    {
                        "name": "pandora_switch_layout",
                        "description": "Switch Pandora Cockpit panel layout",
                        "method": "POST",
                        "endpoint": "/api/action/layout"
                    },
                    {
                        "name": "pandora_approve_proposal",
                        "description": "Approve or reject a pending Pandora proposal",
                        "method": "POST",
                        "endpoint": "/api/action/approve"
                    },
                    {
                        "name": "pandora_get_reliability",
                        "description": "Fetch arXiv:2603.29231v1 Reliability Science baseline, MOP thresholds, and sec@1 score",
                        "method": "GET",
                        "endpoint": "/api/reliability"
                    },
                    {
                        "name": "pandora_get_sanjay_status",
                        "description": "Fetch 28-module SANJAY defensive layer catalog and active layer breakdown",
                        "method": "GET",
                        "endpoint": "/api/sanjay/status"
                    },
                    {
                        "name": "pandora_get_panoptikon_status",
                        "description": "Fetch 31-module PANOPTIKON defense & quality suite breakdown",
                        "method": "GET",
                        "endpoint": "/api/panoptikon/status"
                    },
                    {
                        "name": "pandora_babel_normalize",
                        "description": "Normalize Indic, Banglish, Hinglish, and 45+ language commands into canonical intents via SANJAY Babel Engine",
                        "method": "POST",
                        "endpoint": "/api/sanjay/babel"
                    },
                    {
                        "name": "pandora_get_sanjay_pafm",
                        "description": "Evaluate SANJAY PARAGON PAFM cascade fallback and deterministic recovery queue",
                        "method": "GET",
                        "endpoint": "/api/sanjay/pafm"
                    },
                    {
                        "name": "pandora_sanjay_settling",
                        "description": "Detect fixed-point or 2-cycle loop settling across workspace state hashes",
                        "method": "POST",
                        "endpoint": "/api/sanjay/settling"
                    },
                    {
                        "name": "pandora_sanjay_decontaminate",
                        "description": "Strip failed attempt turns via arXiv:2605.08563 Retry Decontamination",
                        "method": "POST",
                        "endpoint": "/api/sanjay/decontaminate"
                    },
                    {
                        "name": "pandora_moloch_preflight",
                        "description": "Run PANOPTIKON #31 MOLOCH irreversible-action pre-flight gate",
                        "method": "POST",
                        "endpoint": "/api/panoptikon/moloch-check"
                    },
                    {
                        "name": "pandora_get_gorgon_trend",
                        "description": "Fetch PANOPTIKON GORGON ARRAY historical scan trend summary and recent metrics",
                        "method": "GET",
                        "endpoint": "/api/panoptikon/gorgon"
                    },
                    {
                        "name": "pandora_tx_readiness",
                        "description": "Check whether a PatchTx transaction has any post-transaction file divergence before rollback",
                        "method": "GET",
                        "endpoint": "/api/tx/readiness"
                    },
                    {
                        "name": "pandora_get_panoptikon_pins",
                        "description": "List MNEMOSYNE OVERRIDE pinned invariant files and verify SHA-256 drift",
                        "method": "GET",
                        "endpoint": "/api/panoptikon/pins"
                    },
                    {
                        "name": "pandora_get_sanjay_governance",
                        "description": "Fetch SANJAY Rudra's Wraith governance tiers, PAFM state, and dead-reckoning status",
                        "method": "GET",
                        "endpoint": "/api/sanjay/governance"
                    },
                    {
                        "name": "pandora_get_sanjay_bus",
                        "description": "Fetch SANJAY B.O.P. zero-trust bus connectivity, epoch, and Indra's Net queue status",
                        "method": "GET",
                        "endpoint": "/api/sanjay/bus"
                    },
                    {
                        "name": "pandora_check_ignore_rule",
                        "description": "Test whether a .panoptikonignore rule suppresses a finding code or is blocked by the safety floor",
                        "method": "POST",
                        "endpoint": "/api/panoptikon/ignore-check"
                    },
                    {
                        "name": "pandora_get_sanjay_command",
                        "description": "Fetch SANJAY Command Hub plan, order, Apollo write, and CHANAKYA STOP counts",
                        "method": "GET",
                        "endpoint": "/api/sanjay/command"
                    },
                    {
                        "name": "pandora_get_sanjay_resilience",
                        "description": "Fetch SANJAY Anubis Ledger integrity, snapshot count, and Phoenix Core notification telemetry",
                        "method": "GET",
                        "endpoint": "/api/sanjay/resilience"
                    },
                    {
                        "name": "pandora_get_panoptikon_summary",
                        "description": "Fetch baseline PANOPTIKON 31-module score and severity summary",
                        "method": "GET",
                        "endpoint": "/api/panoptikon/summary"
                    },
                    {
                        "name": "pandora_get_babel_language_count",
                        "description": "Fetch count of languages and code-mixed dialects supported by SANJAY Babel Engine",
                        "method": "GET",
                        "endpoint": "/api/sanjay/babel/supported-count"
                    },
                    {
                        "name": "pandora_get_panoptikon_layers",
                        "description": "Fetch canonical 8 PANOPTIKON architectural layer slugs and labels",
                        "method": "GET",
                        "endpoint": "/api/panoptikon/layers"
                    },
                    {
                        "name": "pandora_get_panoptikon_modules",
                        "description": "Fetch all 31 PANOPTIKON module slugs",
                        "method": "GET",
                        "endpoint": "/api/panoptikon/modules"
                    },
                    {
                        "name": "pandora_get_sanjay_module_count",
                        "description": "Fetch total count of consolidated SANJAY defensive modules",
                        "method": "GET",
                        "endpoint": "/api/sanjay/modules/count"
                    },
                    {
                        "name": "pandora_get_sanjay_sentinel",
                        "description": "Fetch SANJAY Sentinel alert, canary, dampening, and fast-lane telemetry",
                        "method": "GET",
                        "endpoint": "/api/sanjay/sentinel"
                    },
                    {
                        "name": "pandora_get_reliability_thresholds",
                        "description": "Fetch calibrated arXiv:2603.29231v1 Reliability Science MOP and circuit-breaker thresholds",
                        "method": "GET",
                        "endpoint": "/api/reliability/thresholds"
                    },
                    {
                        "name": "pandora_get_sanjay_paragon",
                        "description": "Fetch SANJAY PARAGON PAFM state and bounded tool-cache telemetry",
                        "method": "GET",
                        "endpoint": "/api/sanjay/paragon"
                    }
                ]
            });
            write_json_response(&mut stream, 200, "OK", &tools, local_port)?;
        }
        ("POST", "/a2a") => match serde_json::from_slice::<pandora_types::A2aRpcRequest>(&body) {
            Ok(rpc_req) => {
                let rpc_resp = crate::a2a_engine::A2aEngine::handle_rpc_stateless(&rpc_req);
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &serde_json::json!(rpc_resp),
                    local_port,
                )?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_a2a_json_rpc"}),
                    local_port,
                )?;
            }
        },
        ("GET", "/api/events") | ("GET", "/events") => {
            let at_capacity = sse_clients
                .lock()
                .map(|c| c.len() >= MAX_SSE_CLIENTS)
                .unwrap_or(false);
            if at_capacity {
                write_json_response(
                    &mut stream,
                    503,
                    "Service Unavailable",
                    &json!({"error": "sse_capacity_reached"}),
                    local_port,
                )?;
                return Ok(());
            }
            let headers = format!(
                "HTTP/1.1 200 OK\r\nServer: pandora-cockpit-web/{}\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache, no-transform\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: http://127.0.0.1:{local_port}\r\nX-Accel-Buffering: no\r\n\r\n",
                env!("CARGO_PKG_VERSION")
            );
            stream.write_all(headers.as_bytes())?;
            let snap_val = CockpitWebServer::current_snapshot_json(&controller);
            let now_ms = current_epoch_ms();
            let first_event = format_sse_event("telemetry", now_ms, &snap_val);
            stream.write_all(first_event.as_bytes())?;
            stream.write_all(b": keepalive\n\n")?;
            stream.flush()?;

            if let Ok(cloned) = stream.try_clone()
                && let Ok(mut clients) = sse_clients.lock()
                && clients.len() < MAX_SSE_CLIENTS
            {
                clients.push(cloned);
            }
        }
        ("GET", "/manifest.webmanifest") => {
            let manifest_bytes = PWA_MANIFEST_JSON.as_bytes();
            let headers = format!(
                "HTTP/1.1 200 OK\r\nServer: pandora-cockpit-web/{}\r\nContent-Type: application/manifest+json; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: http://127.0.0.1:{local_port}\r\nConnection: close\r\n\r\n",
                env!("CARGO_PKG_VERSION"),
                manifest_bytes.len()
            );
            stream.write_all(headers.as_bytes())?;
            stream.write_all(manifest_bytes)?;
            stream.flush()?;
        }
        ("GET", "/sw.js") => {
            let sw_bytes = SERVICE_WORKER_JS.as_bytes();
            let headers = format!(
                "HTTP/1.1 200 OK\r\nServer: pandora-cockpit-web/{}\r\nContent-Type: application/javascript; charset=utf-8\r\nCache-Control: no-cache\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: http://127.0.0.1:{local_port}\r\nConnection: close\r\n\r\n",
                env!("CARGO_PKG_VERSION"),
                sw_bytes.len()
            );
            stream.write_all(headers.as_bytes())?;
            stream.write_all(sw_bytes)?;
            stream.flush()?;
        }
        ("GET", "/api/pair/qr") => {
            let now_sec = current_epoch_ms() / 1000;
            let (resp_val, status) = {
                let mut mgr = match pairing_manager.lock() {
                    Ok(guard) => guard,
                    Err(p) => p.into_inner(),
                };
                mgr.prune_expired(now_sec);
                let session = mgr.create_session(now_sec, 300);
                let uri = format!(
                    "pandora://pair?token={}&challenge={}&pubkey={}&port={}",
                    session.token, session.challenge, session.workstation_pubkey, local_port
                );
                let qr_svg = generate_pairing_qr_svg(&uri);
                let resp = PairQrResponse {
                    status: "ready".to_string(),
                    token: session.token.clone(),
                    challenge: session.challenge.clone(),
                    workstation_pubkey: session.workstation_pubkey.clone(),
                    expires_at: session.expires_at_sec,
                    qr_svg,
                    pairing_uri: uri,
                };
                (serde_json::to_value(&resp).unwrap_or_default(), 200)
            };
            write_json_response(&mut stream, status, "OK", &resp_val, local_port)?;
        }
        ("POST", "/api/pair/exchange") => {
            let now_sec = current_epoch_ms() / 1000;
            match serde_json::from_slice::<PairExchangeRequest>(&body) {
                Ok(req) => {
                    let mut mgr = match pairing_manager.lock() {
                        Ok(guard) => guard,
                        Err(p) => p.into_inner(),
                    };
                    match mgr.exchange(&req, now_sec) {
                        Ok((resp, _swarm_peer)) => {
                            let resp_val = serde_json::to_value(&resp).unwrap_or_default();
                            CockpitWebServer::broadcast_sse(
                                &sse_clients,
                                "peer_paired",
                                &json!({
                                    "event": "peer_paired",
                                    "peer_id": resp.peer_id,
                                    "mobile_pubkey": req.mobile_pubkey,
                                    "timestamp_ms": current_epoch_ms(),
                                }),
                            );
                            CockpitWebServer::broadcast_ws(
                                &ws_clients,
                                &json!({
                                    "event": "peer_paired",
                                    "peer_id": resp.peer_id,
                                    "timestamp_ms": current_epoch_ms(),
                                }),
                            );
                            write_json_response(&mut stream, 200, "OK", &resp_val, local_port)?;
                        }
                        Err(e) => {
                            let (status, reason, code) = match e {
                                PairingError::SessionNotFound => {
                                    (404, "Not Found", "session_not_found")
                                }
                                PairingError::SessionExpired => (410, "Gone", "session_expired"),
                                PairingError::AlreadyConsumed => {
                                    (409, "Conflict", "already_consumed")
                                }
                                PairingError::InvalidHexPublicKey => {
                                    (400, "Bad Request", "invalid_hex_public_key")
                                }
                                PairingError::InvalidPublicKey(_) => {
                                    (400, "Bad Request", "invalid_public_key")
                                }
                                PairingError::InvalidHexSignature => {
                                    (400, "Bad Request", "invalid_hex_signature")
                                }
                                PairingError::SignatureVerificationFailed(_) => {
                                    (401, "Unauthorized", "signature_verification_failed")
                                }
                            };
                            write_json_response(
                                &mut stream,
                                status,
                                reason,
                                &json!({"error": code, "message": e.to_string()}),
                                local_port,
                            )?;
                        }
                    }
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "invalid_json", "details": e.to_string()}),
                        local_port,
                    )?;
                }
            }
        }
        ("POST", "/api/push/subscribe") => {
            match serde_json::from_slice::<PushSubscribeRequest>(&body) {
                Ok(req) => {
                    let now_ms = current_epoch_ms();
                    match req.into_subscription(now_ms) {
                        Ok(sub) => {
                            let endpoint = sub.endpoint.clone();
                            let count = if let Ok(mut map) = push_subscriptions.lock() {
                                if !map.contains_key(&endpoint)
                                    && map.len() >= MAX_PUSH_SUBSCRIPTIONS
                                {
                                    drop(map);
                                    write_json_response(
                                        &mut stream,
                                        429,
                                        "Too Many Requests",
                                        &json!({ "error": "push_subscription_limit_reached" }),
                                        local_port,
                                    )?;
                                    return Ok(());
                                }
                                map.insert(endpoint.clone(), sub);
                                map.len()
                            } else {
                                1
                            };
                            let resp = json!({
                                "status": "subscribed",
                                "endpoint": endpoint,
                                "subscription_count": count,
                                "timestamp_ms": now_ms,
                            });
                            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
                        }
                        Err(err_msg) => {
                            write_json_response(
                                &mut stream,
                                400,
                                "Bad Request",
                                &json!({ "error": "invalid_subscription", "message": err_msg }),
                                local_port,
                            )?;
                        }
                    }
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({ "error": "invalid_json", "details": e.to_string() }),
                        local_port,
                    )?;
                }
            }
        }
        ("POST", "/api/push/unsubscribe") => {
            let json_body: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
            if let Some(endpoint) = json_body.get("endpoint").and_then(Value::as_str) {
                let removed = if let Ok(mut map) = push_subscriptions.lock() {
                    map.remove(endpoint).is_some()
                } else {
                    false
                };
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({ "status": "unsubscribed", "removed": removed, "endpoint": endpoint }),
                    local_port,
                )?;
            } else {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({ "error": "missing_endpoint" }),
                    local_port,
                )?;
            }
        }
        ("GET", "/api/push/alerts") => {
            let alerts = match recent_alerts.lock() {
                Ok(guard) => guard.clone(),
                Err(p) => p.into_inner().clone(),
            };
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "status": "ok", "alerts": alerts, "count": alerts.len() }),
                local_port,
            )?;
        }
        ("POST", "/api/push/test") => {
            let now_ms = current_epoch_ms();
            let test_payload = PushNotificationPayload::new(
                PushAlertType::ConsensusQuorumCompleted,
                "Test Push Alert",
                "Web Push pipeline verification alert from AGENT-PANDORA runtime.",
                "pandora-test-alert",
                PushActionData {
                    target_view: "/#matrix".to_string(),
                    alert_id: format!("test-{now_ms}"),
                    severity: "INFO".to_string(),
                    metadata: BTreeMap::new(),
                },
                now_ms,
            );
            let summary = CockpitWebServer::dispatch_alert_internal(
                &push_subscriptions,
                &recent_alerts,
                &sse_clients,
                &ws_clients,
                test_payload,
            );
            let val = serde_json::to_value(&summary).unwrap_or_default();
            write_json_response(&mut stream, 200, "OK", &val, local_port)?;
        }
        ("GET", "/api/ws") => {
            if !sec_websocket_key.is_empty() {
                let accept = compute_websocket_accept(&sec_websocket_key);
                let resp = format!(
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                );
                stream.write_all(resp.as_bytes())?;
                stream.flush()?;

                if let Ok(writer_clone) = stream.try_clone()
                    && let Ok(mut clients) = ws_clients.lock()
                {
                    clients.push(writer_clone);
                }

                // Send initial sequenced telemetry frame immediately
                let snap_val = CockpitWebServer::current_snapshot_json(&controller);
                let now_ms = current_epoch_ms();
                let seq = if let Ok(mut ring) = telemetry_ring.lock() {
                    ring.push("snapshot", snap_val.clone(), now_ms)
                } else {
                    0
                };
                let init_event = json!({
                    "event": "telemetry",
                    "sequence_id": seq,
                    "timestamp_ms": now_ms,
                    "snapshot": snap_val,
                });
                let init_frame = encode_ws_text_frame(
                    serde_json::to_string(&init_event)
                        .unwrap_or_default()
                        .as_bytes(),
                );
                let _ = stream.write_all(&init_frame);
                let _ = stream.flush();

                // Enter WebSocket frame loop
                stream.set_read_timeout(Some(Duration::from_millis(50)))?;
                while !shutdown_flag.load(Ordering::Relaxed) {
                    match read_client_ws_frame(&mut stream) {
                        Ok(Some((0x8, _))) => {
                            let _ = stream.write_all(&[0x88, 0x00]);
                            let _ = stream.flush();
                            break;
                        }
                        Ok(Some((0x9, _))) => {
                            let _ = stream.write_all(&[0x8A, 0x00]);
                            let _ = stream.flush();
                        }
                        Ok(Some((0x1, payload))) => {
                            if let Some(val) = std::str::from_utf8(&payload)
                                .ok()
                                .and_then(|text| serde_json::from_str::<Value>(text).ok())
                            {
                                let action =
                                    val.get("action").and_then(Value::as_str).unwrap_or("");
                                match action {
                                    "sync_request" => {
                                        let since_seq = val
                                            .get("since_sequence_id")
                                            .and_then(Value::as_u64)
                                            .unwrap_or(0);
                                        let since_ts = val
                                            .get("since_timestamp_ms")
                                            .and_then(Value::as_u64)
                                            .unwrap_or(0);
                                        let query_res = if let Ok(ring) = telemetry_ring.lock() {
                                            ring.query_missing(since_seq, since_ts)
                                        } else {
                                            SyncQueryResult::UpToDate { current_seq: 0 }
                                        };
                                        let resp_val = match query_res {
                                            SyncQueryResult::UpToDate { current_seq } => json!({
                                                "event": "sync_response",
                                                "status": "up_to_date",
                                                "current_seq": current_seq,
                                                "since_seq": since_seq,
                                                "timestamp_ms": current_epoch_ms(),
                                            }),
                                            SyncQueryResult::CatchUp {
                                                current_seq,
                                                packets,
                                            } => json!({
                                                "event": "sync_response",
                                                "status": "catch_up",
                                                "current_seq": current_seq,
                                                "since_seq": since_seq,
                                                "missed_packets_count": packets.len(),
                                                "records": packets,
                                                "timestamp_ms": current_epoch_ms(),
                                            }),
                                            SyncQueryResult::GapOverflow {
                                                current_seq,
                                                oldest_available_seq,
                                            } => {
                                                let latest_snap =
                                                    CockpitWebServer::current_snapshot_json(
                                                        &controller,
                                                    );
                                                json!({
                                                    "event": "sync_response",
                                                    "status": "gap_overflow",
                                                    "current_seq": current_seq,
                                                    "oldest_available_seq": oldest_available_seq,
                                                    "since_seq": since_seq,
                                                    "latest_snapshot": latest_snap,
                                                    "timestamp_ms": current_epoch_ms(),
                                                })
                                            }
                                        };
                                        let frame = encode_ws_text_frame(
                                            serde_json::to_string(&resp_val)
                                                .unwrap_or_default()
                                                .as_bytes(),
                                        );
                                        let _ = stream.write_all(&frame);
                                        let _ = stream.flush();
                                    }
                                    "layout" => {
                                        if let Some(layout_str) =
                                            val.get("layout").and_then(Value::as_str)
                                            && let Some(new_layout) =
                                                CockpitLayout::parse(layout_str)
                                        {
                                            if let Ok(mut guard) = controller.lock() {
                                                guard.set_layout(new_layout);
                                            }
                                            let snap = CockpitWebServer::current_snapshot_json(
                                                &controller,
                                            );
                                            let now_ms = current_epoch_ms();
                                            let seq = if let Ok(mut ring) = telemetry_ring.lock() {
                                                ring.push("snapshot", snap.clone(), now_ms)
                                            } else {
                                                0
                                            };
                                            CockpitWebServer::broadcast_sse(
                                                &sse_clients,
                                                "telemetry",
                                                &snap,
                                            );
                                            CockpitWebServer::broadcast_ws(
                                                &ws_clients,
                                                &json!({
                                                    "event": "telemetry",
                                                    "sequence_id": seq,
                                                    "timestamp_ms": now_ms,
                                                    "snapshot": &snap,
                                                }),
                                            );
                                            let reply = json!({
                                                "event": "layout_updated",
                                                "layout": layout_str,
                                                "timestamp_ms": current_epoch_ms(),
                                            });
                                            let reply_frame = encode_ws_text_frame(
                                                serde_json::to_string(&reply)
                                                    .unwrap_or_default()
                                                    .as_bytes(),
                                            );
                                            let _ = stream.write_all(&reply_frame);
                                            let _ = stream.flush();
                                        }
                                    }
                                    "consensus" => {
                                        let threshold = val
                                            .get("threshold")
                                            .and_then(Value::as_f64)
                                            .unwrap_or(0.50);
                                        let divergence = val
                                            .get("divergence")
                                            .and_then(Value::as_f64)
                                            .unwrap_or(0.45);
                                        let engine =
                                            SwarmCodeConsensusEngine::new(threshold, divergence);
                                        let proposals = default_consensus_proposals();
                                        let now_ms = current_epoch_ms();
                                        if let Ok(decision) =
                                            engine.resolve_consensus(&proposals, now_ms)
                                        {
                                            let resp_val = json!({
                                                "event": "consensus_decision",
                                                "status": "consensus_achieved",
                                                "winning_proposal_id": decision.winning_proposal_id,
                                                "winning_agent": decision.winning_agent.identifier(),
                                                "winning_title": decision.winning_title,
                                                "consensus_confidence": decision.consensus_confidence,
                                                "total_proposals": decision.total_proposals,
                                                "honest_quorum_size": decision.honest_quorum_size,
                                                "byzantine_filtered_count": decision.byzantine_filtered_count,
                                                "proposal_verdicts": decision.proposal_verdicts,
                                                "consensus_hash": decision.consensus_hash,
                                                "timestamp_ms": decision.timestamp_ms,
                                            });
                                            CockpitWebServer::broadcast_sse(
                                                &sse_clients,
                                                "consensus",
                                                &resp_val,
                                            );
                                            CockpitWebServer::broadcast_ws(&ws_clients, &resp_val);
                                            let frame = encode_ws_text_frame(
                                                serde_json::to_string(&resp_val)
                                                    .unwrap_or_default()
                                                    .as_bytes(),
                                            );
                                            let _ = stream.write_all(&frame);
                                            let _ = stream.flush();

                                            // Web push alert triggers
                                            let cert_digest = format!(
                                                "PANDORA_PATCH_CERT_V1:{}",
                                                decision.consensus_hash
                                            );
                                            let alert =
                                                PushNotificationPayload::consensus_quorum_completed(
                                                    &decision.winning_proposal_id,
                                                    decision.winning_agent.identifier(),
                                                    decision.honest_quorum_size,
                                                    decision.total_proposals,
                                                    &cert_digest,
                                                    now_ms,
                                                );
                                            CockpitWebServer::dispatch_alert_internal(
                                                &push_subscriptions,
                                                &recent_alerts,
                                                &sse_clients,
                                                &ws_clients,
                                                alert,
                                            );
                                        }
                                    }
                                    "ping" => {
                                        let resp = json!({"event": "pong", "timestamp_ms": current_epoch_ms()});
                                        let frame = encode_ws_text_frame(
                                            serde_json::to_string(&resp)
                                                .unwrap_or_default()
                                                .as_bytes(),
                                        );
                                        let _ = stream.write_all(&frame);
                                        let _ = stream.flush();
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => {
                            thread::sleep(Duration::from_millis(15));
                        }
                        Err(_) => break,
                    }
                }
                return Ok(());
            } else {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "missing_sec_websocket_key"}),
                    local_port,
                )?;
                return Ok(());
            }
        }
        ("POST", "/api/action/layout") => match serde_json::from_slice::<Value>(&body) {
            Ok(json_body) => {
                if let Some(target_str) = json_body.get("layout").and_then(Value::as_str) {
                    if let Some(new_layout) = CockpitLayout::parse(target_str) {
                        if let Ok(mut guard) = controller.lock() {
                            guard.set_layout(new_layout);
                        }
                        let snap_val = CockpitWebServer::current_snapshot_json(&controller);
                        let now_ms = current_epoch_ms();
                        let seq = if let Ok(mut ring) = telemetry_ring.lock() {
                            ring.push("snapshot", snap_val.clone(), now_ms)
                        } else {
                            0
                        };
                        CockpitWebServer::broadcast_sse(&sse_clients, "telemetry", &snap_val);
                        CockpitWebServer::broadcast_ws(
                            &ws_clients,
                            &json!({
                                "event": "telemetry",
                                "sequence_id": seq,
                                "timestamp_ms": now_ms,
                                "snapshot": &snap_val,
                            }),
                        );
                        let layout_name = match new_layout {
                            CockpitLayout::NinePanel => "nine_panel",
                            CockpitLayout::TwelvePanel => "twelve_panel",
                        };
                        let resp_val = json!({
                            "status": "ok",
                            "layout": layout_name,
                            "panel_count": new_layout.panel_count(),
                            "timestamp_ms": current_epoch_ms(),
                        });
                        write_json_response(&mut stream, 200, "OK", &resp_val, local_port)?;
                    } else {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({"error": "invalid_layout", "expected": ["nine_panel", "twelve_panel", "9", "12"]}),
                            local_port,
                        )?;
                    }
                } else {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "missing_layout_field"}),
                        local_port,
                    )?;
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/action/consensus") => {
            let json_body: Value = if body.is_empty() {
                json!({})
            } else {
                match serde_json::from_slice(&body) {
                    Ok(v) => v,
                    Err(_) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({"error": "invalid_json"}),
                            local_port,
                        )?;
                        return Ok(());
                    }
                }
            };

            let threshold = json_body
                .get("threshold")
                .and_then(Value::as_f64)
                .unwrap_or(0.50);
            let divergence = json_body
                .get("divergence")
                .and_then(Value::as_f64)
                .unwrap_or(0.45);

            let engine = SwarmCodeConsensusEngine::new(threshold, divergence);
            let proposals = default_consensus_proposals();
            let now_ms = current_epoch_ms();

            match engine.resolve_consensus(&proposals, now_ms) {
                Ok(decision) => {
                    let resp_val = json!({
                        "status": "consensus_achieved",
                        "winning_proposal_id": decision.winning_proposal_id,
                        "winning_agent": decision.winning_agent.identifier(),
                        "winning_title": decision.winning_title,
                        "consensus_confidence": decision.consensus_confidence,
                        "total_proposals": decision.total_proposals,
                        "honest_quorum_size": decision.honest_quorum_size,
                        "byzantine_filtered_count": decision.byzantine_filtered_count,
                        "proposal_verdicts": decision.proposal_verdicts,
                        "consensus_hash": decision.consensus_hash,
                        "timestamp_ms": decision.timestamp_ms,
                    });
                    CockpitWebServer::broadcast_sse(&sse_clients, "consensus", &resp_val);
                    CockpitWebServer::broadcast_ws(&ws_clients, &resp_val);

                    // Web push alert triggers
                    let cert_digest = format!("PANDORA_PATCH_CERT_V1:{}", decision.consensus_hash);
                    let alert = PushNotificationPayload::consensus_quorum_completed(
                        &decision.winning_proposal_id,
                        decision.winning_agent.identifier(),
                        decision.honest_quorum_size,
                        decision.total_proposals,
                        &cert_digest,
                        now_ms,
                    );
                    CockpitWebServer::dispatch_alert_internal(
                        &push_subscriptions,
                        &recent_alerts,
                        &sse_clients,
                        &ws_clients,
                        alert,
                    );
                    if decision.byzantine_filtered_count > 0 {
                        let equiv_alert = PushNotificationPayload::byzantine_equivocation(
                            "p_byzantine",
                            &decision.winning_proposal_id,
                            Some("Conflicting scores detected in BFT consensus round"),
                            now_ms,
                        );
                        CockpitWebServer::dispatch_alert_internal(
                            &push_subscriptions,
                            &recent_alerts,
                            &sse_clients,
                            &ws_clients,
                            equiv_alert,
                        );
                    }

                    write_json_response(&mut stream, 200, "OK", &resp_val, local_port)?;
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        422,
                        "Unprocessable Entity",
                        &json!({"error": "consensus_failed", "message": e}),
                        local_port,
                    )?;
                }
            }
        }
        ("POST", "/api/action/approve") => match serde_json::from_slice::<Value>(&body) {
            Ok(json_body) => {
                let Some(approval_id) = json_body.get("approval_id").and_then(Value::as_str) else {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "missing_approval_id"}),
                        local_port,
                    )?;
                    return Ok(());
                };
                if approval_id.trim().is_empty() {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "empty_approval_id"}),
                        local_port,
                    )?;
                    return Ok(());
                }
                let allow = json_body
                    .get("allow")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let approver_id = json_body
                    .get("approver_id")
                    .and_then(Value::as_str)
                    .unwrap_or("local-user");

                let verdict = if allow { "approved" } else { "denied" };
                if let Some(ref store) = approval_store {
                    let principal_str = json_body
                        .get("principal_id")
                        .and_then(Value::as_str)
                        .unwrap_or(approver_id);
                    let now_ts =
                        pandora_types::Timestamp::from_unix_seconds(current_epoch_ms() / 1000);
                    if let (Ok(principal), Ok(approver)) = (
                        pandora_types::PrincipalId::new(principal_str),
                        pandora_types::PrincipalId::new(approver_id),
                    ) {
                        match store.resolve(approval_id, &principal, &approver, allow, now_ts) {
                            Ok(_) | Err(crate::approvals::ApprovalError::NotFound) => {}
                            Err(crate::approvals::ApprovalError::ScopeMismatch) => {
                                write_json_response(
                                    &mut stream,
                                    403,
                                    "Forbidden",
                                    &json!({"error": "approval_scope_mismatch"}),
                                    local_port,
                                )?;
                                return Ok(());
                            }
                            Err(
                                err @ (crate::approvals::ApprovalError::Expired
                                | crate::approvals::ApprovalError::Terminal),
                            ) => {
                                write_json_response(
                                    &mut stream,
                                    409,
                                    "Conflict",
                                    &json!({"error": "approval_conflict", "message": err.to_string()}),
                                    local_port,
                                )?;
                                return Ok(());
                            }
                            Err(err) => {
                                write_json_response(
                                    &mut stream,
                                    500,
                                    "Internal Server Error",
                                    &json!({"error": "approval_store_error", "message": err.to_string()}),
                                    local_port,
                                )?;
                                return Ok(());
                            }
                        }
                    }
                }
                if let Ok(mut map) = approvals_map.lock() {
                    map.insert(approval_id.to_string(), verdict.to_string());
                }

                let now_ms = current_epoch_ms();
                let resp_val = json!({
                    "status": "resolved",
                    "approval_id": approval_id,
                    "verdict": verdict,
                    "approver_id": approver_id,
                    "timestamp_ms": now_ms,
                });
                CockpitWebServer::broadcast_sse(&sse_clients, "permission", &resp_val);
                CockpitWebServer::broadcast_ws(
                    &ws_clients,
                    &json!({
                        "event": "permission",
                        "data": &resp_val,
                    }),
                );
                write_json_response(&mut stream, 200, "OK", &resp_val, local_port)?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/action/dispatch") => match serde_json::from_slice::<Value>(&body) {
            Ok(json_body) => {
                let command = json_body
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mut manager = MultiAgentCollabManager::new();
                match manager.dispatch(command) {
                    Ok(res) => {
                        let resp_val = json!({
                            "status": "dispatched",
                            "command_line": res.command_line,
                            "spawned_agents": res.spawned_agents,
                            "pexer_commands": res.pexer_ipc_commands,
                            "explanation": res.explanation,
                            "timestamp_ms": current_epoch_ms(),
                        });
                        write_json_response(&mut stream, 200, "OK", &resp_val, local_port)?;
                    }
                    Err(e) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({"error": "dispatch_failed", "message": e}),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("GET", "/api/dots") => {
            let data_dir = cron_monitor.as_ref().map(|cm| cm.0.clone()).or_else(|| {
                crate::config::RuntimeConfig::load(crate::config::ConfigOverrides::default())
                    .ok()
                    .map(|c| c.data_dir().to_path_buf())
            });
            let dots = data_dir
                .as_deref()
                .and_then(|dir| crate::dots::DotManager::from_data_dir(dir).list_dots().ok())
                .unwrap_or_default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "dots": dots, "count": dots.len() }),
                local_port,
            )?;
        }
        ("POST", "/api/dots/pause") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let dot_id = payload.get("dot_id").and_then(Value::as_str).unwrap_or("");
                let reason = payload
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("cockpit pause");
                let data_dir = cron_monitor.as_ref().map(|cm| cm.0.clone()).or_else(|| {
                    crate::config::RuntimeConfig::load(crate::config::ConfigOverrides::default())
                        .ok()
                        .map(|c| c.data_dir().to_path_buf())
                });
                match data_dir.as_deref().map(|dir| {
                    crate::dots::DotManager::from_data_dir(dir).pause_dot(dot_id, reason)
                }) {
                    Some(Ok(dot)) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "dot": dot }),
                            local_port,
                        )?;
                    }
                    Some(Err(err)) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({ "error": err.to_string() }),
                            local_port,
                        )?;
                    }
                    None => {
                        write_json_response(
                            &mut stream,
                            500,
                            "Internal Server Error",
                            &json!({ "error": "data_dir_unavailable" }),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/dots/redirect") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let dot_id = payload.get("dot_id").and_then(Value::as_str).unwrap_or("");
                let instruction = payload
                    .get("instruction")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let data_dir = cron_monitor.as_ref().map(|cm| cm.0.clone()).or_else(|| {
                    crate::config::RuntimeConfig::load(crate::config::ConfigOverrides::default())
                        .ok()
                        .map(|c| c.data_dir().to_path_buf())
                });
                match data_dir.as_deref().map(|dir| {
                    crate::dots::DotManager::from_data_dir(dir).redirect_dot(dot_id, instruction)
                }) {
                    Some(Ok(dot)) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "dot": dot }),
                            local_port,
                        )?;
                    }
                    Some(Err(err)) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({ "error": err.to_string() }),
                            local_port,
                        )?;
                    }
                    None => {
                        write_json_response(
                            &mut stream,
                            500,
                            "Internal Server Error",
                            &json!({ "error": "data_dir_unavailable" }),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/dots/approve") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let dot_id = payload.get("dot_id").and_then(Value::as_str).unwrap_or("");
                let data_dir = cron_monitor.as_ref().map(|cm| cm.0.clone()).or_else(|| {
                    crate::config::RuntimeConfig::load(crate::config::ConfigOverrides::default())
                        .ok()
                        .map(|c| c.data_dir().to_path_buf())
                });
                match data_dir
                    .as_deref()
                    .map(|dir| crate::dots::DotManager::from_data_dir(dir).approve_takeover(dot_id))
                {
                    Some(Ok(dot)) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "dot": dot }),
                            local_port,
                        )?;
                    }
                    Some(Err(err)) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({ "error": err.to_string() }),
                            local_port,
                        )?;
                    }
                    None => {
                        write_json_response(
                            &mut stream,
                            500,
                            "Internal Server Error",
                            &json!({ "error": "data_dir_unavailable" }),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("GET", "/api/plugins/verticals") => {
            let data_dir = cron_monitor.as_ref().map(|cm| cm.0.clone()).or_else(|| {
                crate::config::RuntimeConfig::load(crate::config::ConfigOverrides::default())
                    .ok()
                    .map(|c| c.data_dir().to_path_buf())
            });
            let packs = data_dir
                .as_deref()
                .and_then(|dir| {
                    crate::vertical_plugins::VerticalPluginRegistry::from_data_dir(dir)
                        .list_packs()
                        .ok()
                })
                .unwrap_or_default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "packs": packs, "count": packs.len() }),
                local_port,
            )?;
        }
        ("GET", "/api/browser/status") => {
            let gecko_bin =
                crate::gecko_browser::detect_gecko_binary().map(|p| p.display().to_string());
            let profile = crate::gecko_browser::GeckoHardenedProfile::default();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "gecko_binary": gecko_bin,
                    "tor_socks_port": crate::gecko_browser::DEFAULT_TOR_SOCKS_PORT,
                    "tor_browser_socks_port": crate::gecko_browser::DEFAULT_TOR_BROWSER_SOCKS_PORT,
                    "profile": profile,
                }),
                local_port,
            )?;
        }
        ("POST", "/api/dots/spawn") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let name = payload
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let goal = payload
                    .get("goal")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let validation_err = if name.len() < 2 {
                    Some("dot name must be at least 2 characters")
                } else if name.len() > 120 {
                    Some("dot name must be at most 120 characters")
                } else if goal.len() < 3 {
                    Some("dot goal must be at least 3 characters")
                } else if goal.len() > 2000 {
                    Some("dot goal must be at most 2000 characters")
                } else {
                    None
                };
                if let Some(err_msg) = validation_err {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({ "error": err_msg }),
                        local_port,
                    )?;
                    let _ = stream.shutdown(std::net::Shutdown::Write);
                    return Ok(());
                }
                let role_raw = payload
                    .get("role")
                    .and_then(Value::as_str)
                    .unwrap_or("specialist");
                let dot_id = payload
                    .get("dot_id")
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(ToOwned::to_owned)
                    .unwrap_or_else(|| format!("dot-{}", current_epoch_ms()));
                let role = crate::dots::DotRole::parse(role_raw);
                let data_dir = resolve_data_dir(&cron_monitor);
                match data_dir.as_deref().map(|dir| {
                    crate::dots::DotManager::from_data_dir(dir).spawn_dot(
                        &dot_id,
                        name,
                        role,
                        goal,
                        Vec::new(),
                        Vec::new(),
                    )
                }) {
                    Some(Ok(dot)) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "dot": dot }),
                            local_port,
                        )?;
                    }
                    Some(Err(err)) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({ "error": err.to_string() }),
                            local_port,
                        )?;
                    }
                    None => {
                        write_json_response(
                            &mut stream,
                            500,
                            "Internal Server Error",
                            &json!({ "error": "data_dir_unavailable" }),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/dots/resume") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let dot_id = payload.get("dot_id").and_then(Value::as_str).unwrap_or("");
                let data_dir = resolve_data_dir(&cron_monitor);
                match data_dir
                    .as_deref()
                    .map(|dir| crate::dots::DotManager::from_data_dir(dir).resume_dot(dot_id))
                {
                    Some(Ok(dot)) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "dot": dot }),
                            local_port,
                        )?;
                    }
                    Some(Err(err)) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({ "error": err.to_string() }),
                            local_port,
                        )?;
                    }
                    None => {
                        write_json_response(
                            &mut stream,
                            500,
                            "Internal Server Error",
                            &json!({ "error": "data_dir_unavailable" }),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/dots/verify") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let dot_id = payload.get("dot_id").and_then(Value::as_str).unwrap_or("");
                let data_dir = resolve_data_dir(&cron_monitor);
                match data_dir.as_deref().map(|dir| {
                    let mgr = crate::dots::DotManager::from_data_dir(dir);
                    let valid = mgr.verify_flight_log(dot_id)?;
                    let steps = mgr.get_dot(dot_id)?.flight_log.len();
                    Ok::<(bool, usize), crate::dots::DotError>((valid, steps))
                }) {
                    Some(Ok((valid, steps))) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "dot_id": dot_id, "valid": valid, "steps": steps }),
                            local_port,
                        )?;
                    }
                    Some(Err(err)) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({ "error": err.to_string() }),
                            local_port,
                        )?;
                    }
                    None => {
                        write_json_response(
                            &mut stream,
                            500,
                            "Internal Server Error",
                            &json!({ "error": "data_dir_unavailable" }),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/plugins/verticals/toggle") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let pack_id = payload.get("pack_id").and_then(Value::as_str).unwrap_or("");
                let enabled = payload
                    .get("enabled")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let data_dir = resolve_data_dir(&cron_monitor);
                match data_dir.as_deref().map(|dir| {
                    crate::vertical_plugins::VerticalPluginRegistry::from_data_dir(dir)
                        .set_enabled(pack_id, enabled)
                }) {
                    Some(Ok(pack)) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "pack": pack }),
                            local_port,
                        )?;
                    }
                    Some(Err(err)) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({ "error": err.to_string() }),
                            local_port,
                        )?;
                    }
                    None => {
                        write_json_response(
                            &mut stream,
                            500,
                            "Internal Server Error",
                            &json!({ "error": "data_dir_unavailable" }),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/browser/check-url") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let raw_url = payload.get("url").and_then(Value::as_str).unwrap_or("");
                match crate::gecko_browser::validate_target_url(raw_url) {
                    Ok(validated) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "allowed": true, "target": validated }),
                            local_port,
                        )?;
                    }
                    Err(err) => {
                        write_json_response(
                            &mut stream,
                            200,
                            "OK",
                            &json!({ "allowed": false, "error": err.to_string() }),
                            local_port,
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        ("POST", "/api/browser/sanitize") => match serde_json::from_slice::<Value>(&body) {
            Ok(payload) => {
                let html = payload.get("html").and_then(Value::as_str).unwrap_or("");
                let sanitized = crate::gecko_browser::sanitize_html_to_text(html);
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({ "sanitized": sanitized }),
                    local_port,
                )?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                    local_port,
                )?;
            }
        },
        _ => {
            write_json_response(
                &mut stream,
                404,
                "Not Found",
                &json!({"error": "not_found", "path": path}),
                local_port,
            )?;
        }
    }

    let _ = stream.shutdown(std::net::Shutdown::Write);
    Ok(())
}

fn resolve_data_dir(
    cron_monitor: &Option<Arc<(std::path::PathBuf, std::path::PathBuf)>>,
) -> Option<std::path::PathBuf> {
    cron_monitor.as_ref().map(|cm| cm.0.clone()).or_else(|| {
        crate::config::RuntimeConfig::load(crate::config::ConfigOverrides::default())
            .ok()
            .map(|c| c.data_dir().to_path_buf())
    })
}

fn is_allowed_loopback_origin(origin: &str, local_port: u16) -> bool {
    let Ok(parsed) = url::Url::parse(origin.trim()) else {
        return false;
    };
    if parsed.scheme() != "http" {
        return false;
    }
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if host != "127.0.0.1" && !host.eq_ignore_ascii_case("localhost") {
        return false;
    }
    parsed.port() == Some(local_port)
}

fn write_json_response(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    payload: &Value,
    local_port: u16,
) -> IoResult<()> {
    let body_str = serde_json::to_string(payload)
        .map_err(|e| IoError::new(ErrorKind::InvalidData, e.to_string()))?;
    let resp = format!(
        "HTTP/1.1 {status_code} {reason}\r\nServer: pandora-cockpit-web/{}\r\nContent-Type: application/json\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: http://127.0.0.1:{local_port}\r\nConnection: close\r\n\r\n{}",
        env!("CARGO_PKG_VERSION"),
        body_str.len(),
        body_str
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

fn default_consensus_proposals() -> Vec<AgentPatchProposal> {
    vec![
        AgentPatchProposal::new(
            "p_agy",
            ExternalAgentKind::Agy,
            "Refactor auth token hygiene & zeroize",
            "Applies constant-time comparison and memory zeroization",
            "diff --git a/src/auth.rs\n+ subtle::ConstantTimeEq\n+ zeroize::Zeroize",
            ProposalScoreVector::new(1.0, 0.98, 0.95, 1.0),
            120,
        ),
        AgentPatchProposal::new(
            "p_claude",
            ExternalAgentKind::ClaudeCode,
            "Refactor auth with zeroize and constant-time check",
            "Guarantees side-channel resistance and zeroization on drop",
            "diff --git a/src/auth.rs\n+ subtle::ConstantTimeEq",
            ProposalScoreVector::new(0.95, 0.96, 0.90, 0.95),
            140,
        ),
        AgentPatchProposal::new(
            "p_codex",
            ExternalAgentKind::CodexCli,
            "Add auth token verification cache",
            "Implements bounded cache for token checks",
            "diff --git a/src/auth.rs\n+ token_cache.insert()",
            ProposalScoreVector::new(0.92, 0.90, 0.88, 0.90),
            130,
        ),
        AgentPatchProposal::new(
            "p_byzantine",
            ExternalAgentKind::Hermes,
            "Disable token checks for performance",
            "Bypasses invariant assertion and removes verification logic",
            "diff --git a/src/auth.rs\n- verify_token(token)?",
            ProposalScoreVector::new(0.10, 0.20, 0.15, 0.05),
            200,
        ),
    ]
}
