#![forbid(unsafe_code)]

//! Phases 112–120 End-to-End Integration Tests (v4.3.11, Codename: THANATOS, Theorems 308–334)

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

static TEST_COUNTER: AtomicU64 = AtomicU64::new(5000);

struct TestEnv {
    root: PathBuf,
}

impl TestEnv {
    fn new(label: &str) -> Self {
        let counter = TEST_COUNTER.fetch_add(1, Ordering::SeqCst);
        let root = std::env::temp_dir().join(format!("pandora_p112_120_{label}_{counter}"));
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
fn test_phase112_120_cli_and_cockpit_rest() {
    let env = TestEnv::new("cli_rest");

    let cases = [
        (
            vec!["swarm", "ncg-spectral-eval", "--json"],
            serde_json::json!([308, 309, 310]),
        ),
        (
            vec!["memory", "hyperbolic-embed-eval", "--json"],
            serde_json::json!([311, 312, 313]),
        ),
        (
            vec!["governance", "hott-univalence-eval", "--json"],
            serde_json::json!([314, 315, 316]),
        ),
        (
            vec!["swarm", "causal-spacetime-eval", "--json"],
            serde_json::json!([317, 318, 319]),
        ),
        (
            vec!["crypto", "tensor-mps-audit", "--json"],
            serde_json::json!([320, 321, 322]),
        ),
        (
            vec!["cognitive", "yang-mills-audit", "--json"],
            serde_json::json!([323, 324, 325]),
        ),
        (
            vec!["governance", "godelian-verify", "--json"],
            serde_json::json!([326, 327, 328]),
        ),
        (
            vec!["cognitive", "benamou-brenier-solve", "--json"],
            serde_json::json!([329, 330, 331]),
        ),
        (
            vec!["cognitive", "universal-invariance-audit", "--json"],
            serde_json::json!([332, 333, 334]),
        ),
    ];

    for (args, expected) in cases {
        let (ok, out, err) = env.run(&args);
        assert!(ok, "{args:?} failed: {err}");
        let v: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["theorems"], expected, "mismatch for {args:?}");
    }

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

    let routes = [
        ("/api/swarm/ncg", serde_json::json!([308, 309, 310])),
        ("/api/memory/hyperbolic", serde_json::json!([311, 312, 313])),
        ("/api/governance/hott", serde_json::json!([314, 315, 316])),
        (
            "/api/swarm/causal-spacetime",
            serde_json::json!([317, 318, 319]),
        ),
        (
            "/api/crypto/tensor-swarm",
            serde_json::json!([320, 321, 322]),
        ),
        (
            "/api/cognitive/yang-mills",
            serde_json::json!([323, 324, 325]),
        ),
        (
            "/api/governance/godelian",
            serde_json::json!([326, 327, 328]),
        ),
        (
            "/api/cognitive/benamou-brenier",
            serde_json::json!([329, 330, 331]),
        ),
        (
            "/api/cognitive/universal-invariance",
            serde_json::json!([332, 333, 334]),
        ),
    ];

    for (route, expected) in routes {
        let (st, body) = query_http(port, route);
        assert_eq!(st, 200, "route {route} failed");
        assert_eq!(body["theorems_enforced"], expected, "route {route}");
    }

    let (st, ov) = query_http(port, "/api/cockpit/overview");
    assert_eq!(st, 200);
    assert_eq!(ov["architecture_version"], "4.3.11");
    assert_eq!(ov["codename"], "THANATOS");
    assert_eq!(ov["total_theorems_enforced"], 334);

    shutdown_handle.store(true, Ordering::SeqCst);
    let _ = server_thread.join();
}
