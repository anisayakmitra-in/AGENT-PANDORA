#![forbid(unsafe_code)]

//! Phase 94, 95, 96 End-to-End Integration Tests (v4.2.2, Codename: THANATOS)
//!
//! Validates:
//! - Phase 94: Contractive Bellman Operators & Finite-Stopping Discrete MDPs (Theorems 254–256)
//! - Phase 95: Verifiable Shuffle Arguments & Permutation Invariance under Module Lattices (Theorems 257–259)
//! - Phase 96: Metric Sheaves & Persistent Coboundary Analysis for Swarm Memory Topology (Theorems 260–262)
//! - Cockpit Web REST endpoints & Centennial Verification Suite (Theorems 1–262)

use pandora_runtime::cockpit::{CockpitController, CockpitLayout};
use pandora_runtime::cockpit_web::CockpitWebServer;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(940);

struct TestEnv {
    root: PathBuf,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("pandora_p94_95_96_{label}_{counter}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create test root");

        let workspace = root.join("workspace");
        let data = root.join("data");
        let config = root.join("pandora.json");

        fs::create_dir_all(&workspace).expect("create workspace dir");
        fs::create_dir_all(&data).expect("create data dir");

        let default_config = serde_json::json!({
            "version": "4.2.2",
            "active_model": "thanatos-supercluster",
            "max_tool_iterations": 10,
            "cost_limit_dollars": 5.0,
            "timeout_seconds": 30,
            "system_prompt": "You are AGENT-PANDORA Phase 94-96 test fixture."
        });
        fs::write(
            &config,
            serde_json::to_string_pretty(&default_config).expect("serialize default config"),
        )
        .expect("write default config");

        Self { root }
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        let bin = env!("CARGO_BIN_EXE_pandora");
        let mut cmd = Command::new(bin);
        cmd.args(args);
        cmd.arg("--config");
        cmd.arg(self.root.join("pandora.json"));
        cmd.arg("--data-dir");
        cmd.arg(self.root.join("data"));
        cmd.arg("--workspace");
        cmd.arg(self.root.join("workspace"));
        cmd.arg("--json");
        cmd.output().expect("run pandora binary")
    }

    fn run_success(&self, args: &[&str]) -> serde_json::Value {
        let out = self.run(args);
        assert!(
            out.status.success(),
            "command failed: {:?}\nstdout: {}\nstderr: {}",
            args,
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let stdout = String::from_utf8_lossy(&out.stdout);
        serde_json::from_str(&stdout).unwrap_or_else(|e| {
            panic!(
                "failed to parse JSON from stdout:\nerror: {e}\nstdout: {stdout}\nstderr: {}",
                String::from_utf8_lossy(&out.stderr)
            )
        })
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn query_http(port: u16, path: &str) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to cockpit server");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("set read timeout");
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).expect("write request");

    let mut buf = Vec::new();
    stream.read_to_end(&mut buf).expect("read response");
    let resp = String::from_utf8_lossy(&buf);

    let mut lines = resp.split("\r\n");
    let status_line = lines.next().expect("status line");
    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("parse status code");

    let body = resp.split("\r\n\r\n").nth(1).unwrap_or("");
    let json: serde_json::Value =
        serde_json::from_str(body).unwrap_or(serde_json::Value::String(body.to_string()));

    (status_code, json)
}

#[test]
fn test_phase94_contractive_mdp_cli_and_theorems() {
    let env = TestEnv::new("p94_mdp");

    // 1. Test cognitive mdp-contract-eval
    let val_eval = env.run_success(&[
        "cognitive",
        "mdp-contract-eval",
        "--states",
        "6",
        "--actions",
        "4",
        "--gamma",
        "0.85",
    ]);
    assert_eq!(
        val_eval["bellman_contraction"]["theorem_254_contractive_fixed_point_verified"],
        true
    );
    assert_eq!(
        val_eval["bellman_contraction"]["is_strict_contraction"],
        true
    );
    assert_eq!(
        val_eval["bellman_contraction"]["banach_fixed_point_converged"],
        true
    );
    assert_eq!(val_eval["theorems"], serde_json::json!([254]));

    // 2. Test cognitive stopping-bound-audit
    let val_audit = env.run_success(&[
        "cognitive",
        "stopping-bound-audit",
        "--v-max",
        "1.5",
        "--epsilon",
        "0.02",
        "--gamma",
        "0.80",
    ]);
    assert_eq!(
        val_audit["martingale_stopping"]["theorem_255_martingale_stopping_bound_certified"],
        true
    );
    assert_eq!(
        val_audit["martingale_stopping"]["stopping_time_bounded"],
        true
    );
    assert_eq!(
        val_audit["policy_monotonicity"]["theorem_256_suboptimality_monotonicity_certified"],
        true
    );
    assert_eq!(
        val_audit["policy_monotonicity"]["monotonic_improvement_holds"],
        true
    );
    assert_eq!(val_audit["theorems"], serde_json::json!([255, 256]));
}

#[test]
fn test_phase95_verifiable_shuffle_cli_and_theorems() {
    let env = TestEnv::new("p95_shuffle");

    // 1. Test crypto shuffle-prove
    let val_prove = env.run_success(&["crypto", "shuffle-prove", "--ciphertexts", "6"]);
    assert_eq!(
        val_prove["shuffle_completeness"]["theorem_257_shuffle_completeness_soundness_verified"],
        true
    );
    assert_eq!(
        val_prove["shuffle_completeness"]["completeness_satisfied"],
        true
    );
    assert_eq!(val_prove["theorems"], serde_json::json!([257]));

    // 2. Test crypto permutation-audit
    let val_audit = env.run_success(&[
        "crypto",
        "permutation-audit",
        "--items",
        "5",
        "--challenge",
        "987654321",
    ]);
    assert_eq!(
        val_audit["permutation_soundness"]["theorem_258_permutation_multi_exp_soundness_certified"],
        true
    );
    assert_eq!(
        val_audit["permutation_soundness"]["product_identity_holds"],
        true
    );
    assert_eq!(
        val_audit["zk_privacy"]["theorem_259_zk_privacy_certified"],
        true
    );
    assert_eq!(val_audit["zk_privacy"]["zero_knowledge_holds"], true);
    assert_eq!(val_audit["theorems"], serde_json::json!([258, 259]));
}

#[test]
fn test_phase96_metric_sheaf_cli_and_theorems() {
    let env = TestEnv::new("p96_sheaf");

    // 1. Test swarm sheaf-gluing-eval
    let val_eval = env.run_success(&[
        "swarm",
        "sheaf-gluing-eval",
        "--covers",
        "5",
        "--epsilon",
        "0.0001",
    ]);
    assert_eq!(
        val_eval["sheaf_gluing"]["theorem_260_metric_sheaf_gluing_verified"],
        true
    );
    assert_eq!(
        val_eval["sheaf_gluing"]["unique_global_section_exists"],
        true
    );
    assert_eq!(val_eval["theorems"], serde_json::json!([260]));

    // 2. Test swarm coboundary-audit
    let val_audit = env.run_success(&[
        "swarm",
        "coboundary-audit",
        "--nodes",
        "16",
        "--evicted",
        "2",
        "--betti",
        "1",
    ]);
    assert_eq!(
        val_audit["harmonic_report"]["theorem_261_sheaf_harmonic_isomorphism_certified"],
        true
    );
    assert_eq!(
        val_audit["harmonic_report"]["obstruction_free_memory_fusion"],
        true
    );
    assert_eq!(
        val_audit["stability_report"]["theorem_262_persistent_sheaf_stability_certified"],
        true
    );
    assert_eq!(
        val_audit["stability_report"]["topological_stability_certified"],
        true
    );
    assert_eq!(val_audit["theorems"], serde_json::json!([261, 262]));
}

#[test]
fn test_phase94_95_96_cockpit_web_rest_endpoints() {
    let controller = Arc::new(std::sync::Mutex::new(CockpitController::new(
        CockpitLayout::TwelvePanel,
    )));
    let server =
        CockpitWebServer::new(0, "127.0.0.1", controller, None).expect("bind cockpit server");
    let port = server.port();
    let shutdown_handle = server.shutdown_handle();

    let server_thread = thread::spawn(move || {
        let _ = server.run();
    });

    thread::sleep(Duration::from_millis(100));

    // 1. Cognitive contractive-mdp
    let (code, val) = query_http(port, "/api/cognitive/contractive-mdp");
    assert_eq!(code, 200);
    assert_eq!(
        val["contraction"]["theorem_254_contractive_fixed_point_verified"],
        true
    );
    assert_eq!(
        val["stopping"]["theorem_255_martingale_stopping_bound_certified"],
        true
    );
    assert_eq!(
        val["monotonicity"]["theorem_256_suboptimality_monotonicity_certified"],
        true
    );
    assert_eq!(val["theorems_enforced"], serde_json::json!([254, 255, 256]));

    // 2. Crypto verifiable-shuffle
    let (code, val) = query_http(port, "/api/crypto/verifiable-shuffle");
    assert_eq!(code, 200);
    assert_eq!(
        val["completeness"]["theorem_257_shuffle_completeness_soundness_verified"],
        true
    );
    assert_eq!(
        val["soundness"]["theorem_258_permutation_multi_exp_soundness_certified"],
        true
    );
    assert_eq!(val["privacy"]["theorem_259_zk_privacy_certified"], true);
    assert_eq!(val["theorems_enforced"], serde_json::json!([257, 258, 259]));

    // 3. Swarm metric-sheaf
    let (code, val) = query_http(port, "/api/swarm/metric-sheaf");
    assert_eq!(code, 200);
    assert_eq!(
        val["gluing"]["theorem_260_metric_sheaf_gluing_verified"],
        true
    );
    assert_eq!(
        val["harmonic"]["theorem_261_sheaf_harmonic_isomorphism_certified"],
        true
    );
    assert_eq!(
        val["stability"]["theorem_262_persistent_sheaf_stability_certified"],
        true
    );
    assert_eq!(val["theorems_enforced"], serde_json::json!([260, 261, 262]));

    // 4. Cockpit Overview & Centennial Suite (262 Theorems)
    let (code, val) = query_http(port, "/api/cockpit/overview");
    assert_eq!(code, 200);
    assert_eq!(val["architecture_version"], "4.3.11");
    assert_eq!(val["codename"], "THANATOS");
    assert_eq!(val["total_theorems_enforced"], 334);
    assert_eq!(val["formal_verification"]["all_proofs_valid"], true);
    assert_eq!(val["formal_verification"]["total_centennial_theorems"], 334);

    // Shutdown
    shutdown_handle.store(true, Ordering::SeqCst);
    let _ = TcpStream::connect(("127.0.0.1", port));
    let _ = server_thread.join();
}

#[test]
fn test_phase94_95_96_centennial_formal_proof_verification() {
    use pandora_runtime::formal_proof::{FormalProofEngine, ProofDialect};

    let engine = FormalProofEngine::new();

    // Verify Lean 4 and Coq suites
    let lean_rep = engine.verify_centennial_suite(ProofDialect::Lean4);
    assert!(lean_rep.all_proofs_valid);
    assert_eq!(lean_rep.total_centennial_theorems, 334);

    let coq_rep = engine.verify_centennial_suite(ProofDialect::Coq);
    assert!(coq_rep.all_proofs_valid);
    assert_eq!(coq_rep.total_centennial_theorems, 334);

    // Verify specific Phase 94, 95, 96 proofs
    let p254 = engine.export_proof(254, ProofDialect::Lean4);
    assert_eq!(p254.theorem_name, "Theorem254_ContractiveBellmanFixedPoint");
    assert_eq!(p254.check_status, "verified_qed");

    let p257 = engine.export_proof(257, ProofDialect::Coq);
    assert_eq!(p257.theorem_name, "Theorem257_VerifiableShuffleSoundness");
    assert_eq!(p257.check_status, "verified_qed");

    let p260 = engine.export_proof(260, ProofDialect::Lean4);
    assert_eq!(p260.theorem_name, "Theorem260_MetricSheafGluing");
    assert_eq!(p260.check_status, "verified_qed");
}

#[test]
fn test_phase94_95_96_subsystem_status_and_olympus_overview() {
    use pandora_runtime::subsystems::OlympusSystemOverview;

    let overview = OlympusSystemOverview::inspect();
    assert_eq!(overview.architecture_version, "4.3.11");
    assert_eq!(overview.codename, "THANATOS");
    assert_eq!(overview.total_theorems_enforced, 334);

    // Verify cognitive subsystem includes Theorems 254-256
    assert!(overview.cognitive.theorems_enforced.contains(&254));
    assert!(overview.cognitive.theorems_enforced.contains(&255));
    assert!(overview.cognitive.theorems_enforced.contains(&256));

    // Verify crypto subsystem includes Theorems 257-259
    assert!(overview.crypto.theorems_enforced.contains(&257));
    assert!(overview.crypto.theorems_enforced.contains(&258));
    assert!(overview.crypto.theorems_enforced.contains(&259));

    // Verify swarm subsystem includes Theorems 260-262
    assert!(overview.swarm.theorems_enforced.contains(&260));
    assert!(overview.swarm.theorems_enforced.contains(&261));
    assert!(overview.swarm.theorems_enforced.contains(&262));
}
