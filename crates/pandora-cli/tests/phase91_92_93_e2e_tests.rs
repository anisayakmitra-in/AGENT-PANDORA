#![forbid(unsafe_code)]

//! Phase 91, 92, 93 End-to-End Integration Tests (v4.2.1, Codename: THANATOS)
//!
//! Validates:
//! - Phase 91: Higher-Order Topos Logic & Sheaf-Theoretic Distributed Consensus (Theorems 245–247)
//! - Phase 92: Functional Encryption for Inner Products & Multi-Authority Attribute-Based Access (Theorems 248–250)
//! - Phase 93: Symplectic Numerical Integration & Non-Equilibrium Thermodynamic Generative Reasoning (Theorems 251–253)
//! - Cockpit Web REST endpoints & Centennial Verification Suite (Theorems 1–253)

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

static TEST_COUNTER: AtomicU64 = AtomicU64::new(910);

struct TestEnv {
    root: PathBuf,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("pandora_p91_92_93_{label}_{counter}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("create test root");

        let workspace = root.join("workspace");
        let data = root.join("data");
        let config = root.join("pandora.json");

        fs::create_dir_all(&workspace).expect("create workspace dir");
        fs::create_dir_all(&data).expect("create data dir");

        let default_config = serde_json::json!({
            "version": "4.2.1",
            "active_model": "thanatos-supercluster",
            "max_tool_iterations": 10,
            "cost_limit_dollars": 5.0,
            "timeout_seconds": 30,
            "system_prompt": "You are AGENT-PANDORA Phase 91-93 test fixture."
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
fn test_cli_phase91_topos_consensus() {
    let env = TestEnv::new("p91_topos");

    // 1. topos-eval
    let res = env.run_success(&["swarm", "topos-eval", "--truth-levels", "3"]);
    assert!(
        res["subobject_classifier"]["classifier_morphism_exact"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res["subobject_classifier"]["theorem_245_subobject_classifier_verified"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(res["theorems"].as_array().unwrap().len(), 1);

    // 2. sheaf-consistency-audit
    let res2 = env.run_success(&[
        "swarm",
        "sheaf-consistency-audit",
        "--propositions",
        "8",
        "--clusters",
        "3",
    ]);
    assert!(
        res2["heyting_consistency"]["non_contradiction_law_holds"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["heyting_consistency"]["theorem_246_heyting_consistency_certified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["geometric_morphism"]["global_sections_preserved"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["geometric_morphism"]["theorem_247_geometric_morphism_sheaf_holds"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(res2["theorems"].as_array().unwrap().len(), 2);
}

#[test]
fn test_cli_phase92_functional_attribute() {
    let env = TestEnv::new("p92_functional");

    // 1. ipfe-eval
    let res = env.run_success(&["crypto", "ipfe-eval", "--dim", "8", "--x", "3", "--y", "5"]);
    assert!(res["ipfe_report"]["decryption_exact"].as_bool().unwrap());
    assert!(
        res["ipfe_report"]["theorem_248_ipfe_correctness_verified"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(res["theorems"].as_array().unwrap().len(), 1);

    // 2. multi-authority-audit
    let res2 = env.run_success(&[
        "crypto",
        "multi-authority-audit",
        "--authorities",
        "5",
        "--threshold",
        "3",
        "--lambda",
        "128",
    ]);
    assert!(
        res2["access_report"]["collusion_resistance_verified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["access_report"]["theorem_249_multi_authority_soundness_holds"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["security_report"]["post_quantum_ind_cpa_certified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["security_report"]["theorem_250_quantum_security_guaranteed"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(res2["theorems"].as_array().unwrap().len(), 2);
}

#[test]
fn test_cli_phase93_symplectic_thermodynamics() {
    let env = TestEnv::new("p93_symplectic");

    // 1. symplectic-step-eval
    let res = env.run_success(&["cognitive", "symplectic-step-eval", "--steps", "100"]);
    assert!(
        res["symplectic_preservation"]["energy_drift_bounded"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res["symplectic_preservation"]["theorem_251_symplectic_invariance_verified"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(res["theorems"].as_array().unwrap().len(), 1);

    // 2. crooks-fluc-audit
    let res2 = env.run_success(&[
        "cognitive",
        "crooks-fluc-audit",
        "--samples",
        "100",
        "--delta-f",
        "0.45",
        "--tau",
        "50",
        "--fisher-len",
        "2.0",
    ]);
    assert!(
        res2["crooks_fluctuation"]["microscopic_reversibility_holds"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["crooks_fluctuation"]["theorem_252_crooks_fluctuation_certified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["thermodynamic_bound"]["lower_bound_satisfied"]
            .as_bool()
            .unwrap()
    );
    assert!(
        res2["thermodynamic_bound"]["theorem_253_thermodynamic_speed_limit_holds"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(res2["theorems"].as_array().unwrap().len(), 2);
}

#[test]
fn test_cockpit_web_phase91_92_93_routes_and_centennial_suite() {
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

    // 1. Swarm Topos Consensus Route
    let (code, val) = query_http(port, "/api/swarm/topos-consensus");
    assert_eq!(code, 200);
    assert_eq!(val["theorems_enforced"].as_array().unwrap().len(), 3);
    assert!(
        val["classifier"]["theorem_245_subobject_classifier_verified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        val["heyting"]["theorem_246_heyting_consistency_certified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        val["geometric"]["theorem_247_geometric_morphism_sheaf_holds"]
            .as_bool()
            .unwrap()
    );

    // 2. Crypto Functional Attribute Route
    let (code, val) = query_http(port, "/api/crypto/functional-attribute");
    assert_eq!(code, 200);
    assert!(
        val["ipfe"]["theorem_248_ipfe_correctness_verified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        val["access"]["theorem_249_multi_authority_soundness_holds"]
            .as_bool()
            .unwrap()
    );
    assert!(
        val["security"]["theorem_250_quantum_security_guaranteed"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(val["theorems_enforced"].as_array().unwrap().len(), 3);

    // 3. Cognitive Symplectic Thermodynamics Route
    let (code, val) = query_http(port, "/api/cognitive/symplectic-thermodynamics");
    assert_eq!(code, 200);
    assert!(
        val["symplectic"]["theorem_251_symplectic_invariance_verified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        val["crooks"]["theorem_252_crooks_fluctuation_certified"]
            .as_bool()
            .unwrap()
    );
    assert!(
        val["thermodynamic_bound"]["theorem_253_thermodynamic_speed_limit_holds"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(val["theorems_enforced"].as_array().unwrap().len(), 3);

    // 4. Cockpit Overview & Centennial Suite (253 Theorems)
    let (code, val) = query_http(port, "/api/cockpit/overview");
    assert_eq!(code, 200);
    assert_eq!(val["architecture_version"], "4.3.11");
    assert_eq!(val["codename"], "THANATOS");
    assert_eq!(val["total_theorems_enforced"], 334);
    assert!(
        val["formal_verification"]["all_proofs_valid"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(val["formal_verification"]["total_centennial_theorems"], 334);

    // Shutdown
    shutdown_handle.store(true, Ordering::SeqCst);
    let _ = TcpStream::connect(("127.0.0.1", port));
    let _ = server_thread.join();
}
