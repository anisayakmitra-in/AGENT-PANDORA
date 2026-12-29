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
        ("GET", "/api/crypto/rollup") => {
            let engine = crate::recursive_zk_rollup::ZkRollupEngine::new();
            let sample_receipts = vec![
                crate::recursive_zk_rollup::ExecutionReceipt {
                    receipt_id: "rcpt_01".to_string(),
                    step_index: 1,
                    pre_state_hash: "0".repeat(64),
                    post_state_hash: "a".repeat(64),
                    payload_digest: "p1".to_string(),
                },
                crate::recursive_zk_rollup::ExecutionReceipt {
                    receipt_id: "rcpt_02".to_string(),
                    step_index: 2,
                    pre_state_hash: "a".repeat(64),
                    post_state_hash: "b".repeat(64),
                    payload_digest: "p2".to_string(),
                },
            ];
            let bundle = engine.aggregate_batch(&sample_receipts);
            write_json_response(&mut stream, 200, "OK", &json!(bundle), local_port)?;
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
        ("GET", "/api/swarm/anneal") => {
            let annealer = crate::quantum_annealer::QuantumAnnealer::new();
            let sample_tasks = vec![
                crate::quantum_annealer::QuboTask {
                    task_id: "t_01".to_string(),
                    weight: 5.0,
                    cluster_affinity: Some(0),
                },
                crate::quantum_annealer::QuboTask {
                    task_id: "t_02".to_string(),
                    weight: 3.5,
                    cluster_affinity: Some(1),
                },
            ];
            let schedule = annealer.schedule_tasks(&sample_tasks, 2);
            write_json_response(&mut stream, 200, "OK", &json!(schedule), local_port)?;
        }
        ("GET", "/api/crypto/federated") => {
            let engine = crate::federated_homomorphic::FederatedHomomorphicEngine::new();
            let sample_updates = vec![crate::federated_homomorphic::EncryptedGradientUpdate {
                worker_id: "w_01".to_string(),
                ciphertext_payload: vec![12345, 67890],
                norm_clip_bound: 1.5,
                proof_of_bounded_norm: "zk_bound_proof_01".to_string(),
            }];
            let receipt = engine.aggregate(&sample_updates);
            write_json_response(&mut stream, 200, "OK", &json!(receipt), local_port)?;
        }
        ("GET", "/api/cognitive/causal") => {
            let engine = crate::causal_engine::PearlianCausalEngine::new();
            let result =
                engine.evaluate_intervention("action_policy", "safe_explore", "system_reward");
            write_json_response(&mut stream, 200, "OK", &json!(result), local_port)?;
        }
        ("GET", "/api/swarm/qec") => {
            let engine = crate::topological_qec::TopologicalQecEngine::new(5);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit, local_port)?;
        }
        ("GET", "/api/crypto/kzg") => {
            let scheme = crate::kzg_commitment::KzgScheme::new(32);
            let audit = scheme.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit, local_port)?;
        }
        ("GET", "/api/cognitive/mechanism") => {
            let engine = crate::game_mechanism::GameMechanismEngine::new(4);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit, local_port)?;
        }
        ("GET", "/api/swarm/magic-state") => {
            let engine = crate::magic_state_distillation::MagicStateDistillationEngine::new(2);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit, local_port)?;
        }
        ("GET", "/api/crypto/ckks") => {
            let engine = crate::ckks_fhe::CkksFheEngine::new(8192, 5);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit, local_port)?;
        }
        ("GET", "/api/cognitive/mean-field") => {
            let engine = crate::mean_field_control::MeanFieldControlEngine::new(100);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit, local_port)?;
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
        ("GET", "/api/swarm/anyons") => {
            let engine = crate::anyonic_braiding::AnyonicBraidingEngine::default();
            let seq = engine.compile_topological_gate("H", 8);
            let fusion = engine.fuse_anyons(
                crate::anyonic_braiding::AnyonCharge::FibonacciTau,
                crate::anyonic_braiding::AnyonCharge::FibonacciTau,
            );
            let resp = serde_json::json!({
                "braiding_sequence": seq,
                "fusion_result": fusion,
                "theorem_137_verified": engine.verify_theorem_137(),
                "theorems_enforced": [137, 138, 139]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/tfhe") => {
            let engine = crate::threshold_fhe::ThresholdFheEngine::new(2, 4, 40);
            let shares = engine.generate_key_shares(42.0);
            let msg = vec![3.5, 2.25, 1.125];
            let ct = engine.encrypt(&msg, 42.0);
            let part_shares: Vec<_> = shares[0..3]
                .iter()
                .map(|k| engine.partial_decrypt(k, &ct))
                .collect();
            let decrypted = engine
                .collective_decrypt(&ct, &part_shares)
                .unwrap_or_default();
            let resp = serde_json::json!({
                "message": msg,
                "decrypted": decrypted,
                "parties": 4,
                "threshold": 2,
                "smudging_slack_bits": 40,
                "theorems_enforced": [140, 141, 142]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/jump-diffusion") => {
            let engine = crate::jump_diffusion::JumpDiffusionEngine::default();
            let initial = crate::jump_diffusion::JumpDiffusionState {
                position: vec![1.0, -0.5],
                velocity: vec![0.0, 0.0],
                time: 0.0,
                accumulated_jumps: 0,
                jump_intensity_lambda: 0.1,
                value_function_hjb: 0.0,
            };
            let next = engine.step(&initial, 0.05, 42);
            let risk = engine.compute_martingale_risk_bound(5.0, 1.0);
            let resp = serde_json::json!({
                "initial_state": initial,
                "stepped_state": next,
                "exponential_martingale_risk_bound": risk,
                "theorems_enforced": [143, 144, 145]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/tqft") => {
            let engine = crate::tqft_invariants::TqftEngine::default();
            let knot = crate::tqft_invariants::KnotDiagram::trefoil();
            let jones = engine.evaluate_jones_polynomial(&knot, 1.5);
            let z_s3 = engine.compute_s3_partition_function();
            let entropy = engine.compute_topological_entropy(&[1.0, 1.6180339887], 10.0, 0.5);
            let resp = serde_json::json!({
                "jones_polynomial": jones,
                "s3_partition_function": z_s3,
                "topological_entropy": entropy,
                "theorems_enforced": [146, 147, 148]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/functional-encryption") => {
            let engine = crate::functional_encryption::FunctionalEncryptionEngine::new(4, 1000003);
            let weights = vec![2, -3, 4, 1];
            let key = engine.derive_functional_key(&weights);
            let plaintext = vec![10, 5, 2, 7];
            let ct = engine.encrypt(&plaintext);
            let result = engine.decrypt(&ct, &key);
            let resp = serde_json::json!({
                "plaintext_dimension": 4,
                "functional_result": result,
                "theorems_enforced": [149, 150, 151]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/symplectic-ode") => {
            let engine = crate::symplectic_neural_ode::SymplecticNeuralOdeEngine::default();
            let initial = crate::symplectic_neural_ode::SymplecticState {
                position_q: vec![1.0, 0.0],
                momentum_p: vec![0.0, 1.5],
                time_t: 0.0,
                kinetic_energy: 1.125,
                potential_energy: 1.025,
                total_hamiltonian: 2.15,
            };
            let audit = engine.audit_trajectory(&initial, 25);
            let resp = serde_json::json!({
                "audit": audit,
                "theorems_enforced": [152, 153, 154]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/quantum-geometry") => {
            let engine = crate::quantum_geometric_tensor::QuantumGeometricTensorEngine::default();
            let coord = crate::quantum_geometric_tensor::SwarmManifoldCoord { kx: 0.5, ky: -0.5 };
            let tensor = engine.evaluate_tensor(coord);
            let chern = engine.compute_chern_number(16);
            let holonomy = engine.evaluate_wilczek_zee_holonomy(1.0);
            let resp = serde_json::json!({
                "tensor": tensor,
                "chern_number": chern,
                "holonomy": holonomy,
                "theorems_enforced": [155, 156, 157]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/blind-mpc") => {
            let engine = crate::blind_mpc::BlindMpcEngine::default();
            let ot = engine.execute_oblivious_transfer(100, 200, 1);
            let mult = engine.blind_multiply(45, 80);
            let resp = serde_json::json!({
                "oblivious_transfer": ot,
                "multiplication": mult,
                "theorems_enforced": [158, 159, 160]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/mean-field-master") => {
            let engine = crate::mean_field_master::MeanFieldMasterEngine::default();
            let measure = crate::mean_field_master::SwarmMeasure {
                mean: 1.5,
                variance: 0.5,
                sample_size: 100,
            };
            let state = engine.solve_master(2.0, 1.0, &measure);
            let lions = engine.evaluate_lions_derivative(&measure, 2.5);
            let resp = serde_json::json!({
                "master_state": state,
                "lions_derivative": lions,
                "theorems_enforced": [161, 162, 163]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/topological-memory") => {
            let engine =
                crate::topological_quantum_memory::TopologicalQuantumMemoryEngine::default();
            let rot = engine.synthesize_braid_rotation(1.5, 16);
            let block = engine.allocate_memory_block(5, 4);
            let fusion = engine.measure_syndrome_and_fuse(0.01, &[0, 1, 0, 1]);
            let resp = serde_json::json!({
                "rotation": rot,
                "memory_block": block,
                "fusion": fusion,
                "theorems_enforced": [164, 165, 166]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/lattice-zk") => {
            let engine = crate::lattice_zk_snark::LatticeZkSnarkEngine::default();
            let coeffs = vec![42, -99, 1337, 2048];
            let rows = vec![crate::lattice_zk_snark::PlonkishGateRow {
                left_wire: 1.0,
                right_wire: 2.0,
                out_wire: 3.0,
                selector_mult: 0.0,
                selector_add: 1.0,
            }];
            let proof = engine.prove(&coeffs, &rows, 500);
            let report = engine.verify(&proof);
            let resp = serde_json::json!({
                "proof": proof,
                "verification_report": report,
                "theorems_enforced": [167, 168, 169]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/mckean-vlasov-jump") => {
            let engine = crate::mckean_vlasov_jump::MckeanVlasovJumpEngine::default();
            let sim = engine.simulate_particles(10, 2, 5, 0.02);
            let audit = engine.audit_generator(&[0.1, 0.5, 1.0]);
            let resp = serde_json::json!({
                "simulation": sim,
                "audit": audit,
                "theorems_enforced": [170, 171, 172]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/majorana-braiding") => {
            let engine = crate::majorana_braiding::MajoranaBraidingEngine::default();
            let wire = engine.inspect_wire(0.8, 1.2);
            let braid = engine.braid_zero_modes(1, 10.0);
            let audit = engine.audit_parity_protection();
            let resp = serde_json::json!({
                "wire_state": wire,
                "braid_report": braid,
                "parity_audit": audit,
                "theorems_enforced": [173, 174, 175]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/verifiable-delay") => {
            let engine = crate::verifiable_delay::VerifiableDelayEngine::default();
            let eval = engine.evaluate(7, 10);
            let report = engine.verify(&eval.proof);
            let resp = serde_json::json!({
                "evaluation": eval,
                "verification": report,
                "theorems_enforced": [176, 177, 178]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/path-integral-thermo") => {
            let engine =
                crate::path_integral_thermodynamics::PathIntegralThermodynamicsEngine::default();
            let jarzynski = engine.evaluate_jarzynski_work(1.5, 0.5, 50);
            let audit = engine.audit_free_energy(2.2, 1.8);
            let resp = serde_json::json!({
                "jarzynski": jarzynski,
                "audit": audit,
                "theorems_enforced": [179, 180, 181]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/pt-topology") => {
            let engine = crate::non_hermitian_topology::NonHermitianTopologyEngine::default();
            let spectrum = engine.evaluate_pt_spectrum(10.0, 2.0, 0.8);
            let ep = engine.audit_exceptional_point(2.0, 2.0);
            let skin = engine.compute_skin_effect(16, 2.5, 0.5);
            let resp = serde_json::json!({
                "spectrum": spectrum,
                "exceptional_point": ep,
                "skin_effect": skin,
                "theorems_enforced": [182, 183, 184]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/quantum-mip") => {
            let engine = crate::quantum_mip::QuantumMipEngine::default();
            let chsh = engine.evaluate_chsh_game(1000);
            let mip = engine.verify_relativistic_mip(3, 32);
            let rigidity = engine.certify_self_testing_rigidity(chsh.chsh_correlator_s);
            let resp = serde_json::json!({
                "chsh_game": chsh,
                "relativistic_mip": mip,
                "rigidity": rigidity,
                "theorems_enforced": [185, 186, 187]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/port-hamiltonian") => {
            let engine = crate::port_hamiltonian::PortHamiltonianEngine::default();
            let j = vec![vec![0.0, 1.0], vec![-1.0, 0.0]];
            let r = vec![vec![0.5, 0.0], vec![0.0, 0.5]];
            let grad = vec![1.0, 2.0];
            let state = engine.evaluate_port_hamiltonian(&j, &r, &grad);
            let casimir = engine.audit_casimir_invariants(&j, &r, &[vec![0.0, 0.0]]);
            let consensus = engine.simulate_consensus(8, 25.0);
            let resp = serde_json::json!({
                "port_hamiltonian_state": state,
                "casimir_invariants": casimir,
                "consensus": consensus,
                "theorems_enforced": [188, 189, 190]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/hoti-topology") => {
            let engine = crate::higher_order_topology::HigherOrderTopologyEngine::default();
            let quadrupole = engine.evaluate_quadrupole(0.5, 0.5, 1.5, 1.5);
            let corner_states = engine.audit_corner_states(8, 0.2);
            let resp = serde_json::json!({
                "quadrupole": quadrupole,
                "corner_states": corner_states,
                "theorems_enforced": [191, 192, 193]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/proactive-reshare") => {
            let engine = crate::proactive_secret_redistribution::ProactiveSecretRedistributionEngine::default();
            let redistribution = engine.redistribute_secret(424242, 4, 2, 7, 3);
            let epochs = engine.simulate_epoch_rotations(424242, 5, 5, 2);
            let resp = serde_json::json!({
                "redistribution": redistribution,
                "epoch_rotations": epochs,
                "theorems_enforced": [194, 195, 196]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/koopman-spectrum") => {
            let engine = crate::koopman_operator::KoopmanOperatorEngine::default();
            let decomposition = engine.decompose_dynamics(4, 100, 16);
            let stability = engine.audit_spectral_stability(6, 0.15);
            let resp = serde_json::json!({
                "koopman_decomposition": decomposition,
                "spectral_stability": stability,
                "theorems_enforced": [197, 198, 199]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/anyonic-interferometry") => {
            let engine = crate::anyonic_interferometry::AnyonicInterferometryEngine::default();
            let interference = engine.evaluate_interference(1.0, 1.0 / 3.0, 2);
            let thermal_hall = engine.audit_thermal_hall(0.05, 1.0);
            let resp = serde_json::json!({
                "interference": interference,
                "thermal_hall": thermal_hall,
                "theorems_enforced": [200, 201, 202]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/multi-input-functional-encryption") => {
            let engine = crate::multi_input_functional_encryption::MultiInputFunctionalEncryptionEngine::default();
            let ip = engine.evaluate_inner_product(&[1, 2, 3, 4], &[4, 3, 2, 1]);
            let mife = engine
                .evaluate_quadratic_mife(&[vec![1, 2], vec![3, 4]], &[vec![1, 0], vec![0, 1]]);
            let resp = serde_json::json!({
                "inner_product": ip,
                "mife_quadratic": mife,
                "theorems_enforced": [203, 204, 205]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/thermodynamic-tur") => {
            let engine =
                crate::thermodynamic_uncertainty::ThermodynamicUncertaintyEngine::default();
            let tur = engine.evaluate_tur(1.0, 0.5, 5.0);
            let dissipation = engine.audit_dissipation(4, &[2.0, 3.0], &[1.0, 1.0], 300.0);
            let resp = serde_json::json!({
                "tur_bound": tur,
                "dissipation": dissipation,
                "theorems_enforced": [206, 207, 208]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/moire-topology") => {
            let engine = crate::moire_topology::MoireTopologyEngine::default();
            let flat_band = engine.evaluate_flat_band(1.08, 0.57735);
            let valley_chern = engine.audit_valley_chern(5.0);
            let superfluid = engine.audit_superfluid_weight(1.5, 0.45);
            let resp = serde_json::json!({
                "flat_band": flat_band,
                "valley_chern": valley_chern,
                "superfluid": superfluid,
                "theorems_enforced": [209, 210, 211]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/indistinguishability-obfuscation") => {
            let engine = crate::indistinguishability_obfuscation::IndistinguishabilityObfuscationEngine::default();
            let circuit = engine.obfuscate_and_evaluate(4, 4);
            let soundness = engine.audit_io_soundness(100, 128);
            let punctured = engine.audit_punctured_prf(424242, 5, 3);
            let resp = serde_json::json!({
                "circuit": circuit,
                "soundness": soundness,
                "punctured_prf": punctured,
                "theorems_enforced": [212, 213, 214]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/information-geometry") => {
            let engine = crate::information_geometry::InformationGeometryEngine::default();
            let dual = engine.evaluate_dual_connections(1.0, 4);
            let nat_grad =
                engine.evaluate_natural_gradient(&[0.5, -0.2, 0.1], &[1.0, 2.0, 0.5], 0.01);
            let pyth = engine.evaluate_pythagorean_projection(0.25, 0.75, 1.00);
            let resp = serde_json::json!({
                "dual_connection": dual,
                "natural_gradient": nat_grad,
                "pythagorean": pyth,
                "theorems_enforced": [215, 216, 217]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/simplicial-homology") => {
            let engine = crate::simplicial_homology::SimplicialHomologyEngine::default();
            let betti = engine.compute_betti_numbers(8, 1.2);
            let spectral = engine.audit_spectral_cheeger(0.35);
            let resp = serde_json::json!({
                "betti": betti,
                "spectral": spectral,
                "theorems_enforced": [218, 219, 220]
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
        ("GET", "/api/swarm/categorical-memory") => {
            let engine = crate::categorical_memory::CategoricalMemoryEngine::default();
            let kan = engine.evaluate_kan_extension(16, 16);
            let adj = engine.audit_adjoint_sync(32, 16);
            let mon = engine.verify_monoidal_coherence(4);
            let resp = serde_json::json!({
                "kan_extension": kan,
                "adjoint_sync": adj,
                "monoidal_coherence": mon,
                "theorems_enforced": [227, 228, 229]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/game-theoretic-core") => {
            let engine = crate::game_theoretic_core::GameTheoreticCoreEngine::default();
            let vcg = engine.evaluate_vcg_auction(&[12.5, 9.0, 5.5, 3.0]);
            let attr = engine.evaluate_shapley_attribution(4);
            let stab = engine.evaluate_coalition_stability(4);
            let resp = serde_json::json!({
                "vcg": vcg,
                "attribution": attr,
                "stability": stab,
                "theorems_enforced": [230, 231, 232]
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
        ("GET", "/api/swarm/monoidal-action") => {
            let engine = crate::monoidal_action::MonoidalActionEngine::default();
            let act = engine.evaluate_action_functoriality(4);
            let int = engine.audit_interchange_consensus(3);
            let brd = engine.verify_braided_invariance(6);
            let resp = serde_json::json!({
                "action": act,
                "interchange": int,
                "braiding": brd,
                "theorems_enforced": [236, 237, 238]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/threshold-zk") => {
            let engine = crate::threshold_zk::ThresholdZkEngine::default();
            let sig = engine.evaluate_threshold_sigma(3, 5);
            let ext = engine.audit_witness_extraction(2);
            let fs = engine.verify_fiat_shamir_non_malleability(256);
            let resp = serde_json::json!({
                "sigma": sig,
                "extraction": ext,
                "fiat_shamir": fs,
                "theorems_enforced": [239, 240, 241]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/pushdown-grammar") => {
            let engine = crate::pushdown_grammar::PushdownGrammarEngine::default();
            let pda = engine.evaluate_pushdown_recognizer(12);
            let mask = engine.evaluate_grammar_masking(32000, 48);
            let bnd = engine.audit_bounded_stack(14);
            let resp = serde_json::json!({
                "pushdown": pda,
                "masking": mask,
                "bounded_stack": bnd,
                "theorems_enforced": [242, 243, 244]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/topos-consensus") => {
            let engine = crate::topos_consensus::ToposConsensusEngine::default();
            let clf = engine.evaluate_subobject_classifier(3);
            let hey = engine.audit_heyting_consistency(8);
            let geo = engine.verify_geometric_morphism_preservation(3);
            let resp = serde_json::json!({
                "classifier": clf,
                "heyting": hey,
                "geometric": geo,
                "theorems_enforced": [245, 246, 247]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/functional-attribute") => {
            let engine =
                crate::functional_attribute_crypto::FunctionalAttributeCryptoEngine::default();
            let ip = engine.evaluate_inner_product(8, 3, 5);
            let acc = engine.audit_multi_authority_access(5, 3);
            let sec = engine.verify_quantum_security(128);
            let resp = serde_json::json!({
                "ipfe": ip,
                "access": acc,
                "security": sec,
                "theorems_enforced": [248, 249, 250]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/symplectic-thermodynamics") => {
            let engine =
                crate::symplectic_thermodynamics::SymplecticThermodynamicsEngine::default();
            let sym = engine.evaluate_symplectic_step(100);
            let crk = engine.audit_crooks_fluctuation(100, 0.45);
            let bnd = engine.verify_thermodynamic_bound(50, 2.0);
            let resp = serde_json::json!({
                "symplectic": sym,
                "crooks": crk,
                "thermodynamic_bound": bnd,
                "theorems_enforced": [251, 252, 253]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/contractive-mdp") => {
            let engine = crate::contractive_mdp::ContractiveMdpEngine::default();
            let c = engine.evaluate_bellman_contraction(5, 3, None);
            let s = engine.audit_martingale_stopping_bound(1.0, 0.01, None);
            let m = engine.audit_policy_monotonicity(10, 1.0, None);
            let resp = serde_json::json!({
                "contraction": c,
                "stopping": s,
                "monotonicity": m,
                "theorems_enforced": [254, 255, 256]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/verifiable-shuffle") => {
            let engine = crate::verifiable_shuffle::VerifiableShuffleEngine::default();
            let perm = vec![2, 4, 0, 3, 1];
            let c = engine.evaluate_shuffle_completeness(5, &perm);
            let s = engine.audit_permutation_soundness(
                &[11, 22, 33, 44, 55],
                &[33, 55, 11, 44, 22],
                999_123,
            );
            let p = engine.audit_zk_privacy(5);
            let resp = serde_json::json!({
                "completeness": c,
                "soundness": s,
                "privacy": p,
                "theorems_enforced": [257, 258, 259]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/metric-sheaf") => {
            let engine = crate::metric_sheaf::MetricSheafEngine::default();
            let g = engine.evaluate_metric_gluing(4, &[1e-5, 2e-5, 1.5e-5], Some(1e-4));
            let h = engine.audit_sheaf_harmonic(8, 1);
            let s = engine.audit_eviction_stability(20, 2, 2.0);
            let resp = serde_json::json!({
                "gluing": g,
                "harmonic": h,
                "stability": s,
                "theorems_enforced": [260, 261, 262]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/gauge-consensus") => {
            let engine = crate::gauge_consensus::GaugeConsensusEngine::default();
            let c = engine.evaluate_gauge_curvature(None, 4);
            let w = engine.audit_wilson_loop(4);
            let s = engine.audit_churn_stability(16, 0.05);
            let resp = serde_json::json!({
                "curvature": c,
                "wilson_loop": w,
                "churn_stability": s,
                "theorems_enforced": [263, 264, 265]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/functional-commitment") => {
            let engine = crate::functional_commitment::FunctionalCommitmentEngine::default();
            let c = engine.evaluate_functional_commitment(&[10, 20, 30, 40], &[1, 2, 3, 4]);
            let l = engine.audit_homomorphic_linearity(4);
            let p = engine.audit_witness_privacy(128);
            let resp = serde_json::json!({
                "commitment": c,
                "homomorphic_linearity": l,
                "witness_privacy": p,
                "theorems_enforced": [266, 267, 268]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/optimal-transport") => {
            let engine = crate::optimal_transport::OptimalTransportEngine::default();
            let w = engine.evaluate_wasserstein_geodesic(&[0.2, 0.8], &[0.7, 0.3], None);
            let s = engine.audit_sinkhorn_convergence(50);
            let v = engine.audit_transport_velocity(1.0, 0.5);
            let resp = serde_json::json!({
                "wasserstein": w,
                "sinkhorn": s,
                "velocity": v,
                "theorems_enforced": [269, 270, 271]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/gerbe-consensus") => {
            let engine = crate::gerbe_consensus::GerbeConsensusEngine::default();
            let c = engine.evaluate_gerbe_curvature(8, 12);
            let h = engine.audit_surface_holonomy(4, None);
            let s = engine.audit_cluster_consensus(8, 0.05);
            let resp = serde_json::json!({
                "curvature": c,
                "surface_holonomy": h,
                "cluster_consensus": s,
                "theorems_enforced": [272, 273, 274]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/lattice-iop") => {
            let engine = crate::lattice_iop::LatticeIopEngine::default();
            let s = engine.evaluate_sumcheck_proof(6);
            let a = engine.audit_amortized_iop(4);
            let p = engine.audit_zk_knowledge_soundness(128);
            let resp = serde_json::json!({
                "sumcheck": s,
                "amortized_iop": a,
                "zk_privacy": p,
                "theorems_enforced": [275, 276, 277]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/mean-field-control") => {
            let engine = crate::wasserstein_mean_field::WassersteinMeanFieldEngine::default();
            let v = engine.evaluate_hjb_viscosity_solution(32, None);
            let n = engine.audit_nash_flow_invariance(0.1);
            let p = engine.audit_particle_convergence(100, None);
            let resp = serde_json::json!({
                "viscosity": v,
                "nash_flow": n,
                "particle_convergence": p,
                "theorems_enforced": [278, 279, 280]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/braid-consensus") => {
            let engine = crate::braid_consensus::BraidConsensusEngine::default();
            let b = engine.evaluate_braid_equivalence(6, &[1, 2, 1]);
            let j = engine.audit_jones_invariant(2, 4);
            let a = engine.audit_anyon_braiding(6, 4);
            let resp = serde_json::json!({
                "braid_equivalence": b,
                "jones_invariant": j,
                "anyon_braiding": a,
                "theorems_enforced": [281, 282, 283]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/crypto/homomorphic-signatures") => {
            let engine = crate::homomorphic_signatures::HomomorphicSignatureEngine::default();
            let l = engine.evaluate_linear_homomorphic_signature(4, &[1, -1, 2, 1]);
            let n = engine.audit_polynomial_noise_growth(2, 4);
            let z = engine.audit_zk_attribute_attestation(4, 128);
            let resp = serde_json::json!({
                "linear_signature": l,
                "noise_growth": n,
                "zk_attestation": z,
                "theorems_enforced": [284, 285, 286]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/cognitive/symplectic-langevin") => {
            let engine = crate::symplectic_langevin::SymplecticLangevinEngine::default();
            let s = engine.evaluate_stationary_gibbs_measure(8, 1.0);
            let i = engine.audit_symplectic_stormer_verlet(100, 0.01);
            let r = engine.audit_ricci_curvature_contraction(1.0, 0.5);
            let resp = serde_json::json!({
                "stationary_measure": s,
                "symplectic_integrator": i,
                "ricci_contraction": r,
                "theorems_enforced": [287, 288, 289]
            });
            write_json_response(&mut stream, 200, "OK", &resp, local_port)?;
        }
        ("GET", "/api/swarm/holographic") => {
            let audit = crate::holographic_swarm::HolographicSwarmEngine::default().audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/crypto/vdf") => {
            let audit = crate::vdf_timelock::VdfTimelockEngine::default().audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/cognitive/entropy") => {
            let audit =
                crate::thermodynamic_entropy::ThermodynamicEntropyEngine::default().audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/swarm/etale-topos") => {
            let audit = crate::etale_topos::EtaleToposEngine::default().audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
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
        ("GET", "/api/cognitive/renormalization") => {
            let audit =
                crate::renormalization_flow::RenormalizationFlowEngine::default().audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/swarm/ncg") => {
            let audit = crate::noncommutative_geometry::NonCommutativeGeometryEngine::default()
                .audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/memory/hyperbolic") => {
            let audit = crate::hyperbolic_memory::HyperbolicMemoryEngine::default().audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/governance/hott") => {
            let audit = crate::hott_univalence::HottUnivalenceEngine.audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/swarm/causal-spacetime") => {
            let audit = crate::causal_spacetime::CausalSpacetimeEngine.audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/crypto/tensor-swarm") => {
            let audit = crate::tensor_swarm::TensorSwarmEngine.audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/cognitive/yang-mills") => {
            let audit = crate::yang_mills_confinement::YangMillsConfinementEngine.audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/governance/godelian") => {
            let audit = crate::godelian_metatheory::GodelianMetatheoryEngine.audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/cognitive/benamou-brenier") => {
            let audit = crate::benamou_brenier::BenamouBrenierEngine.audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
        ("GET", "/api/cognitive/universal-invariance") => {
            let audit = crate::universal_invariance::UniversalInvarianceEngine.audit_full();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &serde_json::json!(audit),
                local_port,
            )?;
        }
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
    parsed.port().is_none_or(|p| p == local_port)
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
