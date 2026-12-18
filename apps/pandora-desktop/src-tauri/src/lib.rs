#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::Duration;
use tauri::State;

pub const DEFAULT_COCKPIT_PORT: u16 = 8787;

pub struct DesktopState {
    pub cockpit_port: Mutex<u16>,
    pub cockpit_child: Mutex<Option<Child>>,
}

impl Default for DesktopState {
    fn default() -> Self {
        Self {
            cockpit_port: Mutex::new(DEFAULT_COCKPIT_PORT),
            cockpit_child: Mutex::new(None),
        }
    }
}

impl Drop for DesktopState {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.cockpit_child.lock()
            && let Some(mut child) = guard.take()
        {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PandoraStatus {
    pub binary_path: Option<String>,
    pub version: Option<String>,
    pub cockpit_url: String,
    pub cockpit_running: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TaskRunOutput {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
}

/// Discover the installed `pandora` CLI binary across standard locations.
pub fn discover_pandora_binary() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("PANDORA_BIN") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let installed = PathBuf::from(local_app_data)
            .join("Pandora")
            .join("bin")
            .join("pandora.exe");
        if installed.is_file() {
            return Some(installed);
        }
    }
    let exe_name = if cfg!(windows) {
        "pandora.exe"
    } else {
        "pandora"
    };
    if let Ok(path_var) = std::env::var("PATH") {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(exe_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub fn build_loopback_url(port: u16, path: &str) -> String {
    let clean = path.trim_start_matches('/');
    format!("http://127.0.0.1:{port}/{clean}")
}

fn http_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(5))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| format!("http client error: {e}"))
}

fn query_binary_version(bin: &Path) -> Option<String> {
    let out = Command::new(bin).arg("--version").output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

#[tauri::command]
fn get_pandora_status(state: State<'_, DesktopState>) -> PandoraStatus {
    let port = state
        .cockpit_port
        .lock()
        .map(|g| *g)
        .unwrap_or(DEFAULT_COCKPIT_PORT);
    let cockpit_url = build_loopback_url(port, "");
    let binary = discover_pandora_binary();
    let version = binary.as_deref().and_then(query_binary_version);
    let cockpit_running = http_client()
        .ok()
        .and_then(|c| c.get(build_loopback_url(port, "api/snapshot")).send().ok())
        .is_some_and(|r| r.status().is_success());

    PandoraStatus {
        binary_path: binary.map(|p| p.to_string_lossy().to_string()),
        version,
        cockpit_url,
        cockpit_running,
    }
}

#[tauri::command]
fn start_cockpit(port: Option<u16>, state: State<'_, DesktopState>) -> Result<String, String> {
    let chosen_port = port.unwrap_or(DEFAULT_COCKPIT_PORT);
    if let Ok(mut p) = state.cockpit_port.lock() {
        *p = chosen_port;
    }
    if http_client()?
        .get(build_loopback_url(chosen_port, "api/snapshot"))
        .send()
        .is_ok_and(|r| r.status().is_success())
    {
        return Ok(build_loopback_url(chosen_port, ""));
    }
    let bin = discover_pandora_binary()
        .ok_or_else(|| "pandora binary not found; install Pandora CLI first".to_string())?;
    let child = Command::new(&bin)
        .args([
            "cockpit",
            "web",
            "--bind",
            &format!("127.0.0.1:{chosen_port}"),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("failed to launch pandora cockpit: {e}"))?;
    if let Ok(mut guard) = state.cockpit_child.lock()
        && let Some(mut old) = guard.replace(child)
    {
        let _ = old.kill();
        let _ = old.wait();
    }
    Ok(build_loopback_url(chosen_port, ""))
}

#[tauri::command]
fn fetch_cockpit_snapshot(state: State<'_, DesktopState>) -> Result<Value, String> {
    let port = state
        .cockpit_port
        .lock()
        .map(|g| *g)
        .unwrap_or(DEFAULT_COCKPIT_PORT);
    let resp = http_client()?
        .get(build_loopback_url(port, "api/snapshot"))
        .send()
        .map_err(|e| format!("cockpit unreachable: {e}"))?;
    resp.json::<Value>()
        .map_err(|e| format!("invalid snapshot json: {e}"))
}

#[tauri::command]
fn fetch_pending_approvals(state: State<'_, DesktopState>) -> Result<Value, String> {
    let port = state
        .cockpit_port
        .lock()
        .map(|g| *g)
        .unwrap_or(DEFAULT_COCKPIT_PORT);
    let resp = http_client()?
        .get(build_loopback_url(port, "api/approvals"))
        .send()
        .map_err(|e| format!("approvals unreachable: {e}"))?;
    resp.json::<Value>()
        .map_err(|e| format!("invalid approvals json: {e}"))
}

#[tauri::command]
fn resolve_approval(
    approval_id: String,
    allow: bool,
    state: State<'_, DesktopState>,
) -> Result<Value, String> {
    if approval_id.trim().is_empty() {
        return Err("approval_id must not be empty".to_string());
    }
    let port = state
        .cockpit_port
        .lock()
        .map(|g| *g)
        .unwrap_or(DEFAULT_COCKPIT_PORT);
    let resp = http_client()?
        .post(build_loopback_url(port, "api/action/approve"))
        .json(&serde_json::json!({
            "approval_id": approval_id,
            "allow": allow,
        }))
        .send()
        .map_err(|e| format!("approval request failed: {e}"))?;
    resp.json::<Value>()
        .map_err(|e| format!("invalid approval response: {e}"))
}

#[tauri::command]
fn run_pandora_task(task: String) -> Result<TaskRunOutput, String> {
    let trimmed = task.trim();
    if trimmed.is_empty() || trimmed.len() > 8192 {
        return Err("task must be 1..=8192 characters".to_string());
    }
    let bin = discover_pandora_binary()
        .ok_or_else(|| "pandora binary not found; install Pandora CLI first".to_string())?;
    let out = Command::new(&bin)
        .args(["run", trimmed])
        .output()
        .map_err(|e| format!("failed to execute pandora run: {e}"))?;
    Ok(TaskRunOutput {
        exit_code: out.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&out.stdout).to_string(),
        stderr: String::from_utf8_lossy(&out.stderr).to_string(),
    })
}

pub fn resolve_local_data_dir() -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("PANDORA_DATA_DIR")
        && !explicit.trim().is_empty()
    {
        return Some(PathBuf::from(explicit));
    }
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA")
        && !local_app_data.trim().is_empty()
    {
        return Some(PathBuf::from(local_app_data).join("Pandora").join("data"));
    }
    std::env::var("HOME")
        .ok()
        .filter(|h| !h.trim().is_empty())
        .map(|h| {
            PathBuf::from(h)
                .join(".local")
                .join("share")
                .join("pandora")
        })
}

pub fn purge_local_data_at(dir: &Path) -> Result<String, String> {
    if !dir.exists() {
        return Ok(format!("No local data found at {}", dir.display()));
    }
    std::fs::remove_dir_all(dir).map_err(|e| format!("failed to delete {}: {e}", dir.display()))?;
    Ok(format!(
        "Deleted all local Pandora data at {}",
        dir.display()
    ))
}

#[tauri::command]
fn purge_local_data() -> Result<String, String> {
    let dir = resolve_local_data_dir()
        .ok_or_else(|| "could not determine local Pandora data directory".to_string())?;
    purge_local_data_at(&dir)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(DesktopState::default())
        .invoke_handler(tauri::generate_handler![
            get_pandora_status,
            start_cockpit,
            fetch_cockpit_snapshot,
            fetch_pending_approvals,
            resolve_approval,
            run_pandora_task,
            purge_local_data,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Pandora Desktop");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_url_builder_strips_leading_slash_and_pins_loopback() {
        assert_eq!(
            build_loopback_url(8787, "/api/snapshot"),
            "http://127.0.0.1:8787/api/snapshot"
        );
        assert_eq!(
            build_loopback_url(9000, "api/approvals"),
            "http://127.0.0.1:9000/api/approvals"
        );
    }

    #[test]
    fn desktop_state_defaults_to_8787() {
        let state = DesktopState::default();
        assert_eq!(*state.cockpit_port.lock().unwrap(), DEFAULT_COCKPIT_PORT);
    }

    #[test]
    fn purge_local_data_removes_directory_safely() {
        let tmp = std::env::temp_dir().join("pandora_desktop_purge_test");
        std::fs::create_dir_all(&tmp).unwrap();
        std::fs::write(tmp.join("session.db"), b"local-data").unwrap();
        let msg = purge_local_data_at(&tmp).unwrap();
        assert!(msg.contains("Deleted"));
        assert!(!tmp.exists());
    }
}
