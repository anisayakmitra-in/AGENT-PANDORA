#![forbid(unsafe_code)]

//! Phase 103, 104, 105 End-to-End Integration Tests (v4.2.5, Codename: THANATOS)
//!
//! Validates:
//! - Phase 103: Higher Homotopy Types, Braid Group Representations & Non-Abelian Anyonic Invariants (Theorems 281–283)
//! - Phase 104: Fully Homomorphic Signatures & Lattice-Based Identity Tokens (Theorems 284–286)
//! - Phase 105: Symplectic Mean-Field Langevin Dynamics & Hamiltonian Information Geometry (Theorems 287–289)
//! - Cockpit Web REST endpoints & Centennial Verification Suite (Theorems 1–289)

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

static TEST_COUNTER: AtomicU64 = AtomicU64::new(2000);

struct TestEnv {
    root: PathBuf,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("pandora_p103_104_105_{label}_{counter}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create test root");

        let workspace = root.join("workspace");
        let data = root.join("data");
        let config = root.join("pandora.json");

        fs::create_dir_all(&workspace).expect("create workspace dir");
        fs::create_dir_all(&data).expect("create data dir");

        let default_config = serde_json::json!({
            "version": "4.3.11",
            "active_model": "thanatos-supercluster",
            "max_tool_iterations": 10,
            "cost_limit_dollars": 5.0,
            "timeout_seconds": 30,
            "system_prompt": "You are AGENT-PANDORA Phase 103-105 test fixture."
        });
        fs::write(
            &config,
            serde_json::to_string_pretty(&default_config).expect("serialize default config"),
        )
        .expect("write default config");

        Self { root }
    }

    fn run(&self, args: &[&str]) -> (bool, String, String) {
        let bin_path = env!("CARGO_BIN_EXE_pandora");
        let mut cmd = Command::new(bin_path);
        cmd.args(args);
        cmd.env("PANDORA_ROOT", &self.root);
        cmd.env("PANDORA_WORKSPACE", self.root.join("workspace"));
        cmd.env("PANDORA_DATA_DIR", self.root.join("data"));
        cmd.env("PANDORA_CONFIG", self.root.join("pandora.json"));

        let output = cmd.output().expect("execute pandora binary");
        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        (output.status.success(), stdout, stderr)
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn query_http(port: u16, path: &str) -> (u16, serde_json::Value) {
    let mut stream =
        TcpStream::connect(format!("127.0.0.1:{port}")).expect("connect to test cockpit server");
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(req.as_bytes())
        .expect("send request to cockpit web server");

    let mut response_bytes = Vec::new();
    stream
        .read_to_end(&mut response_bytes)
        .expect("read response from cockpit web server");
    let resp = String::from_utf8_lossy(&response_bytes);

    let mut parts = resp.splitn(2, "\r\n\r\n");
    let status_line = parts.next().unwrap_or("");
    let body = parts.next().unwrap_or("{}");

    let status_code: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(500);

    let val = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
    (status_code, val)
}

#[test]
fn test_phase103_braid_consensus_cli_and_theorems() {
    let env = TestEnv::new("braid");

    // 1. Test CLI 'swarm braid-eval'
    let (ok, stdout, stderr) = env.run(&[
        "swarm",
        "braid-eval",
        "--strands",
        "6",
        "--generators",
        "1,2,1",
        "--json",
    ]);
    assert!(ok, "swarm braid-eval failed: {stderr}");
    let json_val: serde_json::Value =
        serde_json::from_str(&stdout).expect("parse braid-eval output");
    assert_eq!(json_val["theorems"], serde_json::json!([281]));
    assert!(
        json_val["braid_equivalence"]["theorem_281_braid_equivalence_verified"]
            .as_bool()
            .unwrap()
    );

    // 2. Test CLI 'swarm anyon-knot-audit'
    let (ok2, stdout2, stderr2) = env.run(&[
        "swarm",
        "anyon-knot-audit",
        "--components",
        "2",
        "--crossings",
        "4",
        "--anyons",
        "6",
        "--depth",
        "4",
        "--json",
    ]);
    assert!(ok2, "swarm anyon-knot-audit failed: {stderr2}");
    let json_val2: serde_json::Value =
        serde_json::from_str(&stdout2).expect("parse anyon-knot-audit output");
    assert_eq!(json_val2["theorems"], serde_json::json!([282, 283]));
    assert!(
        json_val2["jones_invariant"]["theorem_282_jones_knotting_bounded"]
            .as_bool()
            .unwrap()
    );
    assert!(
        json_val2["anyon_braiding"]["theorem_283_anyon_braiding_certified"]
            .as_bool()
            .unwrap()
    );

    // 3. Direct runtime engine full audit
    let engine = pandora_runtime::braid_consensus::BraidConsensusEngine::new(6, 1e-6);
    let audit = engine.audit_full();
    assert!(
        audit
            .braid_equivalence
            .theorem_281_braid_equivalence_verified
    );
    assert!(audit.jones_invariant.theorem_282_jones_knotting_bounded);
    assert!(audit.anyon_braiding.theorem_283_anyon_braiding_certified);
    assert_eq!(audit.theorems_enforced, vec![281, 282, 283]);
}

#[test]
fn test_phase104_homomorphic_signatures_cli_and_theorems() {
    let env = TestEnv::new("homomorphic");

    // 1. Test CLI 'crypto homomorphic-sign'
    let (ok, stdout, stderr) = env.run(&[
        "crypto",
        "homomorphic-sign",
        "--signatures",
        "4",
        "--coefficients",
        "1,-1,2,1",
        "--degree",
        "512",
        "--modulus",
        "12289",
        "--json",
    ]);
    assert!(ok, "crypto homomorphic-sign failed: {stderr}");
    let json_val: serde_json::Value =
        serde_json::from_str(&stdout).expect("parse homomorphic-sign output");
    assert_eq!(json_val["theorems"], serde_json::json!([284]));
    assert!(
        json_val["linear_signature"]["theorem_284_linear_homomorphic_soundness_verified"]
            .as_bool()
            .unwrap()
    );

    // 2. Test CLI 'crypto signature-eval-audit'
    let (ok2, stdout2, stderr2) = env.run(&[
        "crypto",
        "signature-eval-audit",
        "--degree",
        "2",
        "--dataset-size",
        "4",
        "--attributes",
        "4",
        "--security-lambda",
        "128",
        "--json",
    ]);
    assert!(ok2, "crypto signature-eval-audit failed: {stderr2}");
    let json_val2: serde_json::Value =
        serde_json::from_str(&stdout2).expect("parse signature-eval-audit output");
    assert_eq!(json_val2["theorems"], serde_json::json!([285, 286]));
    assert!(
        json_val2["noise_growth"]["theorem_285_noise_growth_bounded"]
            .as_bool()
            .unwrap()
    );
    assert!(
        json_val2["zk_attestation"]["theorem_286_zk_attribute_attestation_certified"]
            .as_bool()
            .unwrap()
    );

    // 3. Direct runtime engine audit
    let engine =
        pandora_runtime::homomorphic_signatures::HomomorphicSignatureEngine::new(512, 12289);
    let audit = engine.audit_full();
    assert!(
        audit
            .linear_signature
            .theorem_284_linear_homomorphic_soundness_verified
    );
    assert!(audit.noise_growth.theorem_285_noise_growth_bounded);
    assert!(
        audit
            .zk_attestation
            .theorem_286_zk_attribute_attestation_certified
    );
    assert_eq!(audit.theorems_enforced, vec![284, 285, 286]);
}

#[test]
fn test_phase105_symplectic_langevin_cli_and_theorems() {
    let env = TestEnv::new("langevin");

    // 1. Test CLI 'cognitive symplectic-langevin-solve'
    let (ok, stdout, stderr) = env.run(&[
        "cognitive",
        "symplectic-langevin-solve",
        "--dimensions",
        "8",
        "--temperature",
        "1.0",
        "--json",
    ]);
    assert!(ok, "cognitive symplectic-langevin-solve failed: {stderr}");
    let json_val: serde_json::Value =
        serde_json::from_str(&stdout).expect("parse symplectic-langevin-solve output");
    assert_eq!(json_val["theorems"], serde_json::json!([287]));
    assert!(
        json_val["stationary_measure"]["theorem_287_gibbs_invariance_verified"]
            .as_bool()
            .unwrap()
    );

    // 2. Test CLI 'cognitive phase-space-audit'
    let (ok2, stdout2, stderr2) = env.run(&[
        "cognitive",
        "phase-space-audit",
        "--steps",
        "100",
        "--dt",
        "0.01",
        "--horizon",
        "1.0",
        "--ricci-bound",
        "0.5",
        "--json",
    ]);
    assert!(ok2, "cognitive phase-space-audit failed: {stderr2}");
    let json_val2: serde_json::Value =
        serde_json::from_str(&stdout2).expect("parse phase-space-audit output");
    assert_eq!(json_val2["theorems"], serde_json::json!([288, 289]));
    assert!(
        json_val2["symplectic_integrator"]["theorem_288_symplectic_volume_preserved"]
            .as_bool()
            .unwrap()
    );
    assert!(
        json_val2["ricci_contraction"]["theorem_289_ricci_contraction_certified"]
            .as_bool()
            .unwrap()
    );

    // 3. Direct runtime engine audit
    let engine = pandora_runtime::symplectic_langevin::SymplecticLangevinEngine::new(8, 0.01);
    let audit = engine.audit_full();
    assert!(
        audit
            .stationary_measure
            .theorem_287_gibbs_invariance_verified
    );
    assert!(
        audit
            .symplectic_integrator
            .theorem_288_symplectic_volume_preserved
    );
    assert!(
        audit
            .ricci_contraction
            .theorem_289_ricci_contraction_certified
    );
    assert_eq!(audit.theorems_enforced, vec![287, 288, 289]);
}

#[test]
fn test_cockpit_web_phase103_104_105_endpoints_and_overview() {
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
    thread::sleep(Duration::from_millis(150));

    // 1. Test /api/swarm/braid-consensus
    let (status, braid_json) = query_http(port, "/api/swarm/braid-consensus");
    assert_eq!(status, 200);
    assert_eq!(
        braid_json["theorems_enforced"],
        serde_json::json!([281, 282, 283])
    );

    // 2. Test /api/crypto/homomorphic-signatures
    let (status, sig_json) = query_http(port, "/api/crypto/homomorphic-signatures");
    assert_eq!(status, 200);
    assert_eq!(
        sig_json["theorems_enforced"],
        serde_json::json!([284, 285, 286])
    );

    // 3. Test /api/cognitive/symplectic-langevin
    let (status, lang_json) = query_http(port, "/api/cognitive/symplectic-langevin");
    assert_eq!(status, 200);
    assert_eq!(
        lang_json["theorems_enforced"],
        serde_json::json!([287, 288, 289])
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
fn test_formal_proof_centennial_suite_v425_theorems() {
    let engine = FormalProofEngine::new();

    let lean_rep = engine.verify_centennial_suite(ProofDialect::Lean4);
    assert!(lean_rep.all_proofs_valid);
    assert_eq!(lean_rep.total_centennial_theorems, 334);

    let coq_rep = engine.verify_centennial_suite(ProofDialect::Coq);
    assert!(coq_rep.all_proofs_valid);
    assert_eq!(coq_rep.total_centennial_theorems, 334);

    // Verify Theorem 281 (Braid Word Equivalence)
    let p281 = engine.export_proof(281, ProofDialect::Lean4);
    assert_eq!(p281.theorem_name, "Theorem281_BraidWordEquivalence");
    assert_eq!(p281.check_status, "verified_qed");

    // Verify Theorem 284 (Linear Homomorphic Signature)
    let p284 = engine.export_proof(284, ProofDialect::Coq);
    assert_eq!(p284.theorem_name, "Theorem284_LinearHomomorphicSignature");
    assert_eq!(p284.check_status, "verified_qed");

    // Verify Theorem 287 (Symplectic Gibbs Invariance)
    let p287 = engine.export_proof(287, ProofDialect::Lean4);
    assert_eq!(p287.theorem_name, "Theorem287_SymplecticGibbsInvariance");
    assert_eq!(p287.check_status, "verified_qed");
}

#[test]
fn test_subsystems_v425_and_governance() {
    let swarm = SwarmSubsystem::new(8);
    let swarm_status = swarm.status();
    assert!(swarm_status.theorems_enforced.contains(&281));
    assert!(swarm_status.theorems_enforced.contains(&282));
    assert!(swarm_status.theorems_enforced.contains(&283));

    let crypto = CryptoSubsystem::new();
    let crypto_status = crypto.status();
    assert!(crypto_status.theorems_enforced.contains(&284));
    assert!(crypto_status.theorems_enforced.contains(&285));
    assert!(crypto_status.theorems_enforced.contains(&286));

    let mut cog = CognitiveSubsystem::new();
    let cog_status = cog.status();
    assert!(cog_status.theorems_enforced.contains(&287));
    assert!(cog_status.theorems_enforced.contains(&288));
    assert!(cog_status.theorems_enforced.contains(&289));

    let overview = OlympusSystemOverview::inspect();
    assert_eq!(overview.architecture_version, "4.3.11");
    assert_eq!(overview.total_theorems_enforced, 334);
}
