#![forbid(unsafe_code)]

//! Phase 106, 107, 108 End-to-End Integration Tests (v4.2.6, Codename: THANATOS)

use pandora_runtime::cockpit::{CockpitController, CockpitLayout};
use pandora_runtime::cockpit_web::CockpitWebServer;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

static TEST_COUNTER: AtomicU64 = AtomicU64::new(3000);

struct TestEnv {
    root: PathBuf,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("pandora_p106_107_108_{label}_{counter}"));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("workspace")).expect("create workspace");
        fs::create_dir_all(root.join("data")).expect("create data");
        let default_config = serde_json::json!({
            "version": "4.3.11",
            "active_model": "thanatos-supercluster",
            "max_tool_iterations": 10,
            "cost_limit_dollars": 5.0,
            "timeout_seconds": 30
        });
        fs::write(
            root.join("pandora.json"),
            serde_json::to_string_pretty(&default_config).unwrap(),
        )
        .unwrap();
        Self { root }
    }

    fn run(&self, args: &[&str]) -> (bool, String, String) {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_pandora"));
        cmd.args(args)
            .env("PANDORA_ROOT", &self.root)
            .env("PANDORA_WORKSPACE", self.root.join("workspace"))
            .env("PANDORA_DATA_DIR", self.root.join("data"))
            .env("PANDORA_CONFIG", self.root.join("pandora.json"));
        let output = cmd.output().expect("execute pandora binary");
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
        )
    }
}

impl Drop for TestEnv {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn query_http(port: u16, path: &str) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(format!("127.0.0.1:{port}")).expect("connect cockpit");
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    stream.write_all(req.as_bytes()).unwrap();
    let mut buf = String::new();
    stream.read_to_string(&mut buf).unwrap();
    let (head, body) = buf.split_once("\r\n\r\n").expect("http split");
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    (status, serde_json::from_str(body).expect("json body"))
}

#[test]
fn test_phase106_107_108_cli_and_cockpit_rest() {
    let env = TestEnv::new("cli_rest");

    let (ok, out, err) = env.run(&["swarm", "holographic-entanglement-eval", "--json"]);
    assert!(ok, "swarm holographic-entanglement-eval failed: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["theorems"], serde_json::json!([290]));

    let (ok, out, err) = env.run(&["swarm", "bulk-reconstruct-audit", "--json"]);
    assert!(ok, "swarm bulk-reconstruct-audit failed: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["theorems"], serde_json::json!([291, 292]));

    let (ok, out, err) = env.run(&["crypto", "vdf-generate", "--json"]);
    assert!(ok, "crypto vdf-generate failed: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["theorems"], serde_json::json!([293]));

    let (ok, out, err) = env.run(&["crypto", "vdf-timelock-audit", "--json"]);
    assert!(ok, "crypto vdf-timelock-audit failed: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["theorems"], serde_json::json!([294, 295]));

    let (ok, out, err) = env.run(&["cognitive", "entropy-production-audit", "--json"]);
    assert!(ok, "cognitive entropy-production-audit failed: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["theorems"], serde_json::json!([296]));

    let (ok, out, err) = env.run(&["cognitive", "onsager-machlup-solve", "--json"]);
    assert!(ok, "cognitive onsager-machlup-solve failed: {err}");
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["theorems"], serde_json::json!([297, 298]));

    let controller = Arc::new(Mutex::new(CockpitController::new(
        CockpitLayout::TwelvePanel,
    )));
    let server = CockpitWebServer::new(0, "127.0.0.1", controller, None).expect("bind cockpit");
    let port = server.port();
    let shutdown_handle = server.shutdown_handle();
    let server_thread = thread::spawn(move || {
        let _ = server.run();
    });
    thread::sleep(Duration::from_millis(150));

    let (st, holo) = query_http(port, "/api/swarm/holographic");
    assert_eq!(st, 200);
    assert_eq!(
        holo["theorems_enforced"],
        serde_json::json!([290, 291, 292])
    );

    let (st, vdf) = query_http(port, "/api/crypto/vdf");
    assert_eq!(st, 200);
    assert_eq!(vdf["theorems_enforced"], serde_json::json!([293, 294, 295]));

    let (st, ent) = query_http(port, "/api/cognitive/entropy");
    assert_eq!(st, 200);
    assert_eq!(ent["theorems_enforced"], serde_json::json!([296, 297, 298]));

    let (st, ov) = query_http(port, "/api/cockpit/overview");
    assert_eq!(st, 200);
    assert_eq!(ov["architecture_version"], "4.3.11");
    assert_eq!(ov["total_theorems_enforced"], 334);

    shutdown_handle.store(true, Ordering::SeqCst);
    let _ = server_thread.join();
}
