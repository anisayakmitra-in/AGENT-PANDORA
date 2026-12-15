#![forbid(unsafe_code)]

use pandora_runtime::cockpit::CockpitLayout;
use pandora_runtime::cockpit_web::{CockpitWebConfig, CockpitWebServer};
use pandora_runtime::skill_engine::SkillEngine;
use serde_json::Value;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn http_call(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    s.write_all(req.as_bytes()).unwrap();
    let mut raw = String::new();
    let _ = s.read_to_string(&mut raw);
    let status = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(0);
    let resp_body = raw.split("\r\n\r\n").nth(1).unwrap_or("").to_string();
    (status, resp_body)
}

#[test]
fn e2e_pandora_cli_google_adk_live_setup_a2a_webmcp_and_agents_md() {
    let bin = env!("CARGO_BIN_EXE_pandora");

    // 1. CLI: google mcp-template --json
    let out = Command::new(bin)
        .args(["google", "mcp-template", "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "mcp-template failed");
    let mcp_json: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(mcp_json["command"], "google mcp-template");
    assert!(mcp_json["mcp_servers"]["google-workspace"].is_object());

    // 2. CLI: google live-setup --json
    let live_out = Command::new(bin)
        .args([
            "google",
            "live-setup",
            "--model",
            "gemini-2.5-flash",
            "--modalities",
            "TEXT,AUDIO",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(live_out.status.success(), "live-setup failed");
    let live_json: Value = serde_json::from_slice(&live_out.stdout).unwrap();
    assert_eq!(
        live_json["setup_frame"]["setup"]["model"],
        "models/gemini-2.5-flash"
    );

    // 3. CLI: google adk --url <mock> --prompt "hello" --json
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let adk_port = listener.local_addr().unwrap().port();
    let adk_handle = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buf = [0u8; 4096];
        let _ = stream.read(&mut buf);
        let body = r#"[{"id":"e1","author":"adk","content":{"role":"model","parts":[{"text":"ADK OK"}]}}]"#;
        let resp = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let _ = stream.write_all(resp.as_bytes());
    });
    let adk_out = Command::new(bin)
        .args([
            "google",
            "adk",
            "--url",
            &format!("http://127.0.0.1:{adk_port}"),
            "--prompt",
            "hello",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(adk_out.status.success(), "google adk failed");
    let adk_json: Value = serde_json::from_slice(&adk_out.stdout).unwrap();
    assert_eq!(adk_json["text"], "ADK OK");
    adk_handle.join().unwrap();

    // 4. CockpitWebServer: A2A /.well-known/agent.json + /a2a + /api/webmcp/tools
    let server = Arc::new(
        CockpitWebServer::with_config(
            CockpitWebConfig {
                bind_addr: "127.0.0.1".into(),
                port: 0,
                initial_layout: CockpitLayout::TwelvePanel,
                sse_tick_interval_ms: 100,
            },
            None,
        )
        .unwrap(),
    );
    let port = server.port();
    let flag = server.shutdown_handle();
    let s_clone = Arc::clone(&server);
    let handle = thread::spawn(move || {
        let _ = s_clone.run();
    });

    let (card_status, card_body) = http_call(port, "GET", "/.well-known/agent.json", "");
    assert_eq!(card_status, 200);
    let card: Value = serde_json::from_str(&card_body).unwrap();
    assert_eq!(card["version"], env!("CARGO_PKG_VERSION"));

    let (wmcp_status, wmcp_body) = http_call(port, "GET", "/api/webmcp/tools", "");
    assert_eq!(wmcp_status, 200);
    let wmcp: Value = serde_json::from_str(&wmcp_body).unwrap();
    assert_eq!(wmcp["protocol"], "webmcp");

    flag.store(true, Ordering::Relaxed);
    let _ = handle.join();

    // 5. SkillEngine: AGENTS.md loading
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("pandora_e2e_agents_{nonce}"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("AGENTS.md"), "# Rules\nVerify with cargo test.\n").unwrap();
    let loaded = SkillEngine::load_project_agents_md(&dir).unwrap().unwrap();
    assert!(loaded.contains("Verify with cargo test."));
    let _ = std::fs::remove_dir_all(&dir);
}
