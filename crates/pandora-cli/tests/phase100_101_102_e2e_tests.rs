#![forbid(unsafe_code)]

//! Phase 100, 101, 102 End-to-End Integration Tests (v4.2.4, Codename: THANATOS)
//!
//! Validates:
//! - Phase 100: Higher Categorical Gerbes & 2-Curvature Surface Holonomy Invariance (Theorems 272–274)
//! - Phase 101: Lattice Multilinear Polynomial IOPs & Amortized ZK Arguments (Theorems 275–277)
//! - Phase 102: Wasserstein Mean-Field Optimal Control & HJB Viscosity Solutions (Theorems 278–280)
//! - Cockpit Web REST endpoints & Centennial Verification Suite (Theorems 1–280)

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

static TEST_COUNTER: AtomicU64 = AtomicU64::new(1000);

struct TestEnv {
    root: PathBuf,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("pandora_p100_101_102_{label}_{counter}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create test root");

        let workspace = root.join("workspace");
        let data = root.join("data");
        let config = root.join("pandora.json");

        fs::create_dir_all(&workspace).expect("create workspace dir");
        fs::create_dir_all(&data).expect("create data dir");

        let default_config = serde_json::json!({
            "version": "4.2.4",
            "active_model": "thanatos-supercluster",
            "max_tool_iterations": 10,
            "cost_limit_dollars": 5.0,
            "timeout_seconds": 30,
            "system_prompt": "You are AGENT-PANDORA Phase 100-102 test fixture."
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
fn test_phase100_gerbe_consensus_cli_and_theorems() {
    let env = TestEnv::new("p100_gerbe");

    // 1. Test swarm gerbe-curvature-eval
    let val_eval = env.run_success(&[
        "swarm",
        "gerbe-curvature-eval",
        "--faces",
        "12",
        "--vertices",
        "8",
    ]);
    assert_eq!(
        val_eval["gerbe_curvature"]["theorem_272_deligne_curvature_verified"],
        true
    );
    assert_eq!(val_eval["gerbe_curvature"]["fake_curvature_vanishes"], true);
    assert_eq!(val_eval["theorems"], serde_json::json!([272]));

    // 2. Test swarm surface-holonomy-audit
    let val_audit = env.run_success(&[
        "swarm",
        "surface-holonomy-audit",
        "--cycles",
        "4",
        "--clusters",
        "8",
        "--churn",
        "0.05",
    ]);
    assert_eq!(
        val_audit["surface_holonomy"]["theorem_273_surface_holonomy_identity_certified"],
        true
    );
    assert_eq!(
        val_audit["surface_holonomy"]["topological_flux_obstruction_free"],
        true
    );
    assert_eq!(
        val_audit["cluster_consensus"]["theorem_274_cluster_consensus_convergence_certified"],
        true
    );
    assert_eq!(
        val_audit["cluster_consensus"]["asymptotic_contraction_certified"],
        true
    );
    assert_eq!(val_audit["theorems"], serde_json::json!([273, 274]));
}

#[test]
fn test_phase101_lattice_iop_cli_and_theorems() {
    let env = TestEnv::new("p101_crypto");

    // 1. Test crypto sumcheck-prove
    let val_sumcheck = env.run_success(&[
        "crypto",
        "sumcheck-prove",
        "--variables",
        "6",
        "--degree",
        "256",
        "--modulus",
        "3329",
    ]);
    assert_eq!(
        val_sumcheck["sumcheck_proof"]["theorem_275_sumcheck_soundness_verified"],
        true
    );
    assert_eq!(
        val_sumcheck["sumcheck_proof"]["schwartz_zippel_holds"],
        true
    );
    assert_eq!(val_sumcheck["theorems"], serde_json::json!([275]));

    // 2. Test crypto amortized-iop-audit
    let val_audit = env.run_success(&[
        "crypto",
        "amortized-iop-audit",
        "--polynomials",
        "4",
        "--security-lambda",
        "128",
    ]);
    assert_eq!(
        val_audit["amortized_iop"]["theorem_276_amortized_iop_certified"],
        true
    );
    assert_eq!(val_audit["amortized_iop"]["batch_opening_verified"], true);
    assert_eq!(
        val_audit["zk_privacy"]["theorem_277_zk_knowledge_soundness_certified"],
        true
    );
    assert_eq!(val_audit["zk_privacy"]["zero_knowledge_holds"], true);
    assert_eq!(val_audit["theorems"], serde_json::json!([276, 277]));
}

#[test]
fn test_phase102_mean_field_control_cli_and_theorems() {
    let env = TestEnv::new("p102_cognitive");

    // 1. Test cognitive mean-field-solve
    let val_solve = env.run_success(&[
        "cognitive",
        "mean-field-solve",
        "--grid-points",
        "32",
        "--horizon",
        "1.0",
    ]);
    assert_eq!(
        val_solve["viscosity_solution"]["theorem_278_hjb_viscosity_solution_verified"],
        true
    );
    assert_eq!(
        val_solve["viscosity_solution"]["viscosity_solution_unique"],
        true
    );
    assert_eq!(val_solve["theorems"], serde_json::json!([278]));

    // 2. Test cognitive nash-flow-audit
    let val_audit = env.run_success(&[
        "cognitive",
        "nash-flow-audit",
        "--viscosity-bound",
        "0.1",
        "--particles",
        "100",
        "--dimension",
        "2",
    ]);
    assert_eq!(
        val_audit["nash_flow"]["theorem_279_nash_flow_invariance_certified"],
        true
    );
    assert_eq!(val_audit["nash_flow"]["nash_equilibrium_flow_stable"], true);
    assert_eq!(
        val_audit["particle_convergence"]["theorem_280_particle_convergence_certified"],
        true
    );
    assert_eq!(
        val_audit["particle_convergence"]["particle_convergence_certified"],
        true
    );
    assert_eq!(val_audit["theorems"], serde_json::json!([279, 280]));
}

#[test]
fn test_cockpit_web_phase100_101_102_endpoints_and_overview() {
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

    // 1. Test /api/swarm/gerbe-consensus
    let (status, gerbe_json) = query_http(port, "/api/swarm/gerbe-consensus");
    assert_eq!(status, 200);
    assert_eq!(
        gerbe_json["curvature"]["theorem_272_deligne_curvature_verified"],
        true
    );
    assert_eq!(
        gerbe_json["surface_holonomy"]["theorem_273_surface_holonomy_identity_certified"],
        true
    );
    assert_eq!(
        gerbe_json["cluster_consensus"]["theorem_274_cluster_consensus_convergence_certified"],
        true
    );
    assert_eq!(
        gerbe_json["theorems_enforced"],
        serde_json::json!([272, 273, 274])
    );

    // 2. Test /api/crypto/lattice-iop
    let (status, iop_json) = query_http(port, "/api/crypto/lattice-iop");
    assert_eq!(status, 200);
    assert_eq!(
        iop_json["sumcheck"]["theorem_275_sumcheck_soundness_verified"],
        true
    );
    assert_eq!(
        iop_json["amortized_iop"]["theorem_276_amortized_iop_certified"],
        true
    );
    assert_eq!(
        iop_json["zk_privacy"]["theorem_277_zk_knowledge_soundness_certified"],
        true
    );
    assert_eq!(
        iop_json["theorems_enforced"],
        serde_json::json!([275, 276, 277])
    );

    // 3. Test /api/cognitive/mean-field-control
    let (status, mfc_json) = query_http(port, "/api/cognitive/mean-field-control");
    assert_eq!(status, 200);
    assert_eq!(
        mfc_json["viscosity"]["theorem_278_hjb_viscosity_solution_verified"],
        true
    );
    assert_eq!(
        mfc_json["nash_flow"]["theorem_279_nash_flow_invariance_certified"],
        true
    );
    assert_eq!(
        mfc_json["particle_convergence"]["theorem_280_particle_convergence_certified"],
        true
    );
    assert_eq!(
        mfc_json["theorems_enforced"],
        serde_json::json!([278, 279, 280])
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
fn test_formal_proof_centennial_suite_v424_theorems() {
    let engine = FormalProofEngine::new();

    let lean_rep = engine.verify_centennial_suite(ProofDialect::Lean4);
    assert!(lean_rep.all_proofs_valid);
    assert_eq!(lean_rep.total_centennial_theorems, 334);

    let coq_rep = engine.verify_centennial_suite(ProofDialect::Coq);
    assert!(coq_rep.all_proofs_valid);
    assert_eq!(coq_rep.total_centennial_theorems, 334);

    // Verify Theorem 272 (Deligne Gerbe Curvature)
    let p272 = engine.export_proof(272, ProofDialect::Lean4);
    assert_eq!(p272.theorem_name, "Theorem272_DeligneGerbeCurvature");
    assert_eq!(p272.check_status, "verified_qed");

    // Verify Theorem 275 (Multilinear Sumcheck Soundness)
    let p275 = engine.export_proof(275, ProofDialect::Coq);
    assert_eq!(p275.theorem_name, "Theorem275_MultilinearSumcheckSoundness");
    assert_eq!(p275.check_status, "verified_qed");

    // Verify Theorem 278 (Wasserstein HJB Viscosity Solution)
    let p278 = engine.export_proof(278, ProofDialect::Lean4);
    assert_eq!(
        p278.theorem_name,
        "Theorem278_WassersteinHjbViscositySolution"
    );
    assert_eq!(p278.check_status, "verified_qed");
}

#[test]
fn test_subsystems_v424_and_governance() {
    let swarm = SwarmSubsystem::new(8);
    let swarm_status = swarm.status();
    assert!(swarm_status.theorems_enforced.contains(&272));
    assert!(swarm_status.theorems_enforced.contains(&273));
    assert!(swarm_status.theorems_enforced.contains(&274));

    let crypto = CryptoSubsystem::new();
    let crypto_status = crypto.status();
    assert!(crypto_status.theorems_enforced.contains(&275));
    assert!(crypto_status.theorems_enforced.contains(&276));
    assert!(crypto_status.theorems_enforced.contains(&277));

    let mut cog = CognitiveSubsystem::new();
    let cog_status = cog.status();
    assert!(cog_status.theorems_enforced.contains(&278));
    assert!(cog_status.theorems_enforced.contains(&279));
    assert!(cog_status.theorems_enforced.contains(&280));

    let overview = OlympusSystemOverview::inspect();
    assert_eq!(overview.architecture_version, "4.3.11");
    assert_eq!(overview.total_theorems_enforced, 334);
}
