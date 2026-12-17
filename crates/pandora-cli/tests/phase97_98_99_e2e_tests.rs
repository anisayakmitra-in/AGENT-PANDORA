#![forbid(unsafe_code)]

//! Phase 97, 98, 99 End-to-End Integration Tests (v4.2.3, Codename: THANATOS)
//!
//! Validates:
//! - Phase 97: Non-Abelian Gauge Fields & Holonomy-Invariant Swarm Consensus (Theorems 263–265)
//! - Phase 98: Functional Commitments & Homomorphic Polynomial Openings under Ring Lattices (Theorems 266–268)
//! - Phase 99: Stochastic Optimal Transport & Wasserstein Flow Invariance for Multi-Agent Planning (Theorems 269–271)
//! - Cockpit Web REST endpoints & Centennial Verification Suite (Theorems 1–271)

use pandora_runtime::cockpit::{CockpitController, CockpitLayout};
use pandora_runtime::cockpit_web::CockpitWebServer;
use pandora_runtime::formal_proof::{FormalProofEngine, ProofDialect};
use pandora_runtime::subsystems::{
    CognitiveSubsystem, CryptoSubsystem, OlympusSystemOverview, SwarmSubsystem,
};
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(970);

struct TestEnv {
    root: PathBuf,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("pandora_p97_98_99_{label}_{counter}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create test root");

        let workspace = root.join("workspace");
        let data = root.join("data");
        let config = root.join("pandora.json");

        fs::create_dir_all(&workspace).expect("create workspace dir");
        fs::create_dir_all(&data).expect("create data dir");

        let default_config = serde_json::json!({
            "version": "4.2.3",
            "active_model": "thanatos-supercluster",
            "max_tool_iterations": 10,
            "cost_limit_dollars": 5.0,
            "timeout_seconds": 30,
            "system_prompt": "You are AGENT-PANDORA Phase 97-99 test fixture."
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
fn test_phase97_gauge_consensus_cli_and_theorems() {
    let env = TestEnv::new("p97_gauge");

    // 1. Test swarm gauge-holonomy-eval
    let val_eval = env.run_success(&["swarm", "gauge-holonomy-eval", "--dim", "4", "--paths", "6"]);
    assert_eq!(
        val_eval["gauge_holonomy"]["theorem_263_gauge_invariance_verified"],
        true
    );
    assert_eq!(val_eval["gauge_holonomy"]["curvature_vanishes"], true);
    assert_eq!(
        val_eval["gauge_holonomy"]["path_independent_consensus_certified"],
        true
    );
    assert_eq!(val_eval["theorems"], serde_json::json!([263]));

    // 2. Test swarm wilson-loop-audit
    let val_audit = env.run_success(&[
        "swarm",
        "wilson-loop-audit",
        "--cycle-len",
        "4",
        "--nodes",
        "16",
        "--churn",
        "0.05",
    ]);
    assert_eq!(
        val_audit["wilson_loop"]["theorem_264_wilson_loop_identity_certified"],
        true
    );
    assert_eq!(
        val_audit["wilson_loop"]["topological_obstruction_free"],
        true
    );
    assert_eq!(
        val_audit["churn_stability"]["theorem_265_churn_stability_certified"],
        true
    );
    assert_eq!(
        val_audit["churn_stability"]["asymptotic_stability_certified"],
        true
    );
    assert_eq!(val_audit["theorems"], serde_json::json!([264, 265]));
}

#[test]
fn test_phase98_functional_commitment_cli_and_theorems() {
    let env = TestEnv::new("p98_crypto");

    // 1. Test crypto functional-commit-eval
    let val_commit = env.run_success(&[
        "crypto",
        "functional-commit-eval",
        "--degree",
        "256",
        "--modulus",
        "3329",
    ]);
    assert_eq!(
        val_commit["functional_commitment"]["theorem_266_functional_commitment_soundness_verified"],
        true
    );
    assert_eq!(val_commit["functional_commitment"]["ring_degree_d"], 256);
    assert_eq!(val_commit["theorems"], serde_json::json!([266]));

    // 2. Test crypto linear-opening-audit
    let val_audit = env.run_success(&[
        "crypto",
        "linear-opening-audit",
        "--maps",
        "4",
        "--security-lambda",
        "128",
    ]);
    assert_eq!(
        val_audit["homomorphic_linearity"]["theorem_267_homomorphic_linearity_certified"],
        true
    );
    assert_eq!(
        val_audit["homomorphic_linearity"]["homomorphic_projection_exact"],
        true
    );
    assert_eq!(
        val_audit["witness_privacy"]["theorem_268_witness_privacy_certified"],
        true
    );
    assert_eq!(val_audit["witness_privacy"]["zero_knowledge_holds"], true);
    assert_eq!(val_audit["theorems"], serde_json::json!([267, 268]));
}

#[test]
fn test_phase99_optimal_transport_cli_and_theorems() {
    let env = TestEnv::new("p99_transport");

    // 1. Test cognitive transport-sinkhorn-eval
    let val_sink = env.run_success(&[
        "cognitive",
        "transport-sinkhorn-eval",
        "--epsilon",
        "0.05",
        "--iters",
        "25",
    ]);
    assert_eq!(
        val_sink["wasserstein_geodesic"]["theorem_269_wasserstein_geodesic_verified"],
        true
    );
    assert_eq!(
        val_sink["wasserstein_geodesic"]["geodesic_strictly_convex"],
        true
    );
    assert_eq!(
        val_sink["sinkhorn_convergence"]["theorem_270_bregman_contraction_certified"],
        true
    );
    assert_eq!(
        val_sink["sinkhorn_convergence"]["linear_convergence_holds"],
        true
    );
    assert_eq!(val_sink["theorems"], serde_json::json!([269, 270]));

    // 2. Test cognitive wasserstein-flow-audit
    let val_flow = env.run_success(&[
        "cognitive",
        "wasserstein-flow-audit",
        "--horizon",
        "1.0",
        "--distance",
        "0.5",
    ]);
    assert_eq!(
        val_flow["transport_velocity"]["theorem_271_velocity_continuity_certified"],
        true
    );
    assert_eq!(
        val_flow["transport_velocity"]["velocity_field_bounded"],
        true
    );
    assert_eq!(
        val_flow["transport_velocity"]["finite_time_reachability_guaranteed"],
        true
    );
    assert_eq!(val_flow["theorems"], serde_json::json!([271]));
}

#[test]
fn test_cockpit_web_phase97_98_99_endpoints_and_overview() {
    let controller = Arc::new(Mutex::new(CockpitController::new(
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

    // 1. Test /api/swarm/gauge-consensus
    let (status, gauge_json) = query_http(port, "/api/swarm/gauge-consensus");
    assert_eq!(status, 200);
    assert_eq!(
        gauge_json["curvature"]["theorem_263_gauge_invariance_verified"],
        true
    );
    assert_eq!(
        gauge_json["wilson_loop"]["theorem_264_wilson_loop_identity_certified"],
        true
    );
    assert_eq!(
        gauge_json["churn_stability"]["theorem_265_churn_stability_certified"],
        true
    );
    assert_eq!(
        gauge_json["theorems_enforced"],
        serde_json::json!([263, 264, 265])
    );

    // 2. Test /api/crypto/functional-commitment
    let (status, crypto_json) = query_http(port, "/api/crypto/functional-commitment");
    assert_eq!(status, 200);
    assert_eq!(
        crypto_json["commitment"]["theorem_266_functional_commitment_soundness_verified"],
        true
    );
    assert_eq!(
        crypto_json["homomorphic_linearity"]["theorem_267_homomorphic_linearity_certified"],
        true
    );
    assert_eq!(
        crypto_json["witness_privacy"]["theorem_268_witness_privacy_certified"],
        true
    );
    assert_eq!(
        crypto_json["theorems_enforced"],
        serde_json::json!([266, 267, 268])
    );

    // 3. Test /api/cognitive/optimal-transport
    let (status, trans_json) = query_http(port, "/api/cognitive/optimal-transport");
    assert_eq!(status, 200);
    assert_eq!(
        trans_json["wasserstein"]["theorem_269_wasserstein_geodesic_verified"],
        true
    );
    assert_eq!(
        trans_json["sinkhorn"]["theorem_270_bregman_contraction_certified"],
        true
    );
    assert_eq!(
        trans_json["velocity"]["theorem_271_velocity_continuity_certified"],
        true
    );
    assert_eq!(
        trans_json["theorems_enforced"],
        serde_json::json!([269, 270, 271])
    );

    // 4. Test /api/cockpit/overview
    let (status, overview_json) = query_http(port, "/api/cockpit/overview");
    assert_eq!(status, 200);
    assert_eq!(overview_json["architecture_version"], "4.3.11");
    assert_eq!(overview_json["total_theorems_enforced"], 334);

    shutdown_handle.store(true, Ordering::SeqCst);
    let _ = server_thread.join();
}

#[test]
fn test_formal_proof_centennial_suite_v423_theorems() {
    let engine = FormalProofEngine::new();

    let lean_rep = engine.verify_centennial_suite(ProofDialect::Lean4);
    assert!(lean_rep.all_proofs_valid);
    assert_eq!(lean_rep.total_centennial_theorems, 334);

    let coq_rep = engine.verify_centennial_suite(ProofDialect::Coq);
    assert!(coq_rep.all_proofs_valid);
    assert_eq!(coq_rep.total_centennial_theorems, 334);

    // Verify Theorem 263 (Non-Abelian Gauge Holonomy)
    let p263 = engine.export_proof(263, ProofDialect::Lean4);
    assert_eq!(p263.theorem_name, "Theorem263_NonAbelianGaugeCurvature");
    assert_eq!(p263.check_status, "verified_qed");

    // Verify Theorem 266 (Functional Commitment Soundness)
    let p266 = engine.export_proof(266, ProofDialect::Coq);
    assert_eq!(
        p266.theorem_name,
        "Theorem266_FunctionalCommitmentSoundness"
    );
    assert_eq!(p266.check_status, "verified_qed");

    // Verify Theorem 269 (Wasserstein Geodesic Convexity)
    let p269 = engine.export_proof(269, ProofDialect::Lean4);
    assert_eq!(p269.theorem_name, "Theorem269_WassersteinGeodesicConvexity");
    assert_eq!(p269.check_status, "verified_qed");
}

#[test]
fn test_subsystems_v423_and_governance() {
    let swarm = SwarmSubsystem::new(8);
    let swarm_status = swarm.status();
    assert!(swarm_status.theorems_enforced.contains(&263));
    assert!(swarm_status.theorems_enforced.contains(&264));
    assert!(swarm_status.theorems_enforced.contains(&265));

    let crypto = CryptoSubsystem::new();
    let crypto_status = crypto.status();
    assert!(crypto_status.theorems_enforced.contains(&266));
    assert!(crypto_status.theorems_enforced.contains(&267));
    assert!(crypto_status.theorems_enforced.contains(&268));

    let mut cog = CognitiveSubsystem::new();
    let cog_status = cog.status();
    assert!(cog_status.theorems_enforced.contains(&269));
    assert!(cog_status.theorems_enforced.contains(&270));
    assert!(cog_status.theorems_enforced.contains(&271));

    let overview = OlympusSystemOverview::inspect();
    assert_eq!(overview.architecture_version, "4.3.11");
    assert_eq!(overview.total_theorems_enforced, 334);
}
