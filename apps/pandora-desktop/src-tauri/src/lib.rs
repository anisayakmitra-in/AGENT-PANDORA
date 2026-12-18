#![forbid(unsafe_code)]

use pandora_provider::{ChatMessage, HttpProvider, ProviderManifest, ProviderProtocol};
use pandora_runtime::cockpit::{CockpitController, CockpitLayout, CockpitSnapshot};
use pandora_runtime::executors::WorkspaceRoot;
use pandora_runtime::jepa_world_model::JepaWorldModel;
use pandora_runtime::{AgentLoop, AgentRunRequest, ExecutionController};
use pandora_types::{PrincipalId, Session, SessionId, TenantId, Timestamp, WorkspaceId};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{Emitter, State};

const MAX_FILE_READ_BYTES: usize = 128 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderSetup {
    pub protocol: String,
    pub model_id: String,
    pub base_url: String,
    #[serde(skip_serializing)]
    pub api_key: String,
}

impl Default for ProviderSetup {
    fn default() -> Self {
        Self {
            protocol: "ollama".to_string(),
            model_id: "qwen2.5-coder:7b".to_string(),
            base_url: "http://127.0.0.1:11434/v1".to_string(),
            api_key: String::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderPublicInfo {
    pub protocol: String,
    pub model_id: String,
    pub base_url: String,
    pub has_api_key: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatTurnRecord {
    pub role: String,
    pub content: String,
    pub turns: u32,
    pub tool_calls: u32,
    pub tools_used: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct WorkspaceEntry {
    pub name: String,
    pub rel_path: String,
    pub is_dir: bool,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppStateSnapshot {
    pub workspace_root: String,
    pub provider: ProviderPublicInfo,
    pub cockpit: CockpitSnapshot,
    pub chat_history: Vec<ChatTurnRecord>,
}

pub struct DesktopState {
    pub workspace_root: Mutex<PathBuf>,
    pub provider: Mutex<ProviderSetup>,
    pub chat_history: Mutex<Vec<ChatTurnRecord>>,
    pub jepa: Arc<Mutex<JepaWorldModel>>,
    pub cockpit: CockpitController,
}

impl Default for DesktopState {
    fn default() -> Self {
        let initial_ws = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        Self {
            workspace_root: Mutex::new(initial_ws),
            provider: Mutex::new(ProviderSetup::default()),
            chat_history: Mutex::new(Vec::new()),
            jepa: Arc::new(Mutex::new(JepaWorldModel::default())),
            cockpit: CockpitController::new(CockpitLayout::TwelvePanel),
        }
    }
}

fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Canonicalize a relative path strictly inside `root` (blocks `..` / symlink escapes).
pub fn resolve_contained_path(root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let canonical_root =
        fs::canonicalize(root).map_err(|e| format!("workspace root invalid: {e}"))?;
    let trimmed = rel_path.trim().trim_start_matches(['/', '\\']);
    let candidate = if trimmed.is_empty() {
        canonical_root.clone()
    } else {
        canonical_root.join(trimmed)
    };
    let canonical =
        fs::canonicalize(&candidate).map_err(|e| format!("cannot open '{trimmed}': {e}"))?;
    if !canonical.starts_with(&canonical_root) {
        return Err("path escapes workspace root".to_string());
    }
    Ok(canonical)
}

fn build_manifest(setup: &ProviderSetup) -> Result<ProviderManifest, String> {
    let proto = match setup.protocol.as_str() {
        "gemini" => ProviderProtocol::GeminiGenerateContent,
        "anthropic" => ProviderProtocol::AnthropicMessages,
        _ => ProviderProtocol::OpenAiCompatible,
    };
    ProviderManifest::new_with_protocol(
        format!("desktop-{}", setup.protocol),
        format!("Desktop {}", setup.protocol),
        proto,
        setup.base_url.trim(),
        setup.model_id.trim(),
        "PANDORA_DESKTOP_KEY",
    )
    .map_err(|e| format!("invalid provider config: {e}"))
}

fn capture_live_cockpit(
    cockpit: &CockpitController,
    jepa: &Arc<Mutex<JepaWorldModel>>,
) -> CockpitSnapshot {
    let mut snap = cockpit.capture_snapshot(now_unix_ms());
    if let Ok(guard) = jepa.lock()
        && let Some(rep) = guard.last_report()
    {
        snap = snap.with_jepa_metrics(rep);
    }
    snap
}

#[tauri::command]
fn get_app_state(state: State<'_, DesktopState>) -> Result<AppStateSnapshot, String> {
    let ws = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .to_string_lossy()
        .to_string();
    let setup = state
        .provider
        .lock()
        .map_err(|_| "provider lock poisoned")?
        .clone();
    let history = state
        .chat_history
        .lock()
        .map_err(|_| "history lock poisoned")?
        .clone();
    let cockpit = capture_live_cockpit(&state.cockpit, &state.jepa);
    Ok(AppStateSnapshot {
        workspace_root: ws,
        provider: ProviderPublicInfo {
            protocol: setup.protocol,
            model_id: setup.model_id,
            base_url: setup.base_url,
            has_api_key: !setup.api_key.is_empty(),
        },
        cockpit,
        chat_history: history,
    })
}

#[tauri::command]
fn set_workspace_root(path: String, state: State<'_, DesktopState>) -> Result<String, String> {
    let p = PathBuf::from(path.trim());
    let canonical = fs::canonicalize(&p).map_err(|e| format!("invalid workspace path: {e}"))?;
    if !canonical.is_dir() {
        return Err("selected path is not a directory".to_string());
    }
    let mut guard = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?;
    *guard = canonical.clone();
    Ok(canonical.to_string_lossy().to_string())
}

#[tauri::command]
fn list_workspace_entries(
    rel_path: String,
    state: State<'_, DesktopState>,
) -> Result<Vec<WorkspaceEntry>, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let canonical_root = fs::canonicalize(&root).map_err(|e| e.to_string())?;
    let target = resolve_contained_path(&canonical_root, &rel_path)?;
    if !target.is_dir() {
        return Err("target is not a directory".to_string());
    }
    let mut entries = Vec::new();
    let rd = fs::read_dir(&target).map_err(|e| format!("read_dir failed: {e}"))?;
    for item in rd.flatten() {
        let name = item.file_name().to_string_lossy().to_string();
        if matches!(
            name.as_str(),
            ".git" | "target" | "node_modules" | ".venv" | "__pycache__"
        ) {
            continue;
        }
        let meta = item.metadata().ok();
        let is_dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size_bytes = meta.as_ref().map_or(0, |m| m.len());
        let full = item.path();
        let rel = full
            .strip_prefix(&canonical_root)
            .unwrap_or(&full)
            .to_string_lossy()
            .replace('\\', "/");
        entries.push(WorkspaceEntry {
            name,
            rel_path: rel,
            is_dir,
            size_bytes,
        });
    }
    entries.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then_with(|| a.name.cmp(&b.name)));
    entries.truncate(200);
    Ok(entries)
}

#[tauri::command]
fn read_workspace_file(rel_path: String, state: State<'_, DesktopState>) -> Result<String, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let target = resolve_contained_path(&root, &rel_path)?;
    if !target.is_file() {
        return Err("target is not a file".to_string());
    }
    let bytes = fs::read(&target).map_err(|e| format!("failed to read file: {e}"))?;
    let bounded = if bytes.len() > MAX_FILE_READ_BYTES {
        &bytes[..MAX_FILE_READ_BYTES]
    } else {
        &bytes
    };
    Ok(String::from_utf8_lossy(bounded).to_string())
}

#[tauri::command]
fn write_workspace_file(
    rel_path: String,
    content: String,
    state: State<'_, DesktopState>,
) -> Result<String, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let target = resolve_contained_path(&root, &rel_path)?;
    if !target.is_file() {
        return Err("target is not an existing file".to_string());
    }
    fs::write(&target, content.as_bytes()).map_err(|e| format!("failed to write file: {e}"))?;
    Ok(format!("Saved {rel_path} ({} bytes)", content.len()))
}

#[tauri::command]
async fn run_workspace_command(
    command: String,
    state: State<'_, DesktopState>,
) -> Result<String, String> {
    let trimmed = command.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > 2048 {
        return Err("command must be 1..=2048 characters".to_string());
    }
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    tauri::async_runtime::spawn_blocking(move || {
        let out = if cfg!(windows) {
            std::process::Command::new("powershell")
                .args(["-NoProfile", "-Command", &trimmed])
                .current_dir(&root)
                .output()
        } else {
            std::process::Command::new("sh")
                .args(["-c", &trimmed])
                .current_dir(&root)
                .output()
        }
        .map_err(|e| format!("failed to run command: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let code = out.status.code().unwrap_or(-1);
        Ok(format!("[exit {code}]\n{stdout}{stderr}"))
    })
    .await
    .map_err(|e| format!("command join error: {e}"))?
}

#[tauri::command]
fn configure_provider(
    protocol: String,
    model_id: String,
    base_url: String,
    api_key: String,
    state: State<'_, DesktopState>,
) -> Result<ProviderPublicInfo, String> {
    let mut setup = ProviderSetup {
        protocol: protocol.trim().to_ascii_lowercase(),
        model_id: model_id.trim().to_string(),
        base_url: base_url.trim().to_string(),
        api_key: api_key.trim().to_string(),
    };
    if setup.base_url.is_empty() {
        setup.base_url = match setup.protocol.as_str() {
            "gemini" => "https://generativelanguage.googleapis.com/v1beta".to_string(),
            "anthropic" => "https://api.anthropic.com/v1".to_string(),
            "openai" => "https://api.openai.com/v1".to_string(),
            _ => "http://127.0.0.1:11434/v1".to_string(),
        };
    }
    let _ = build_manifest(&setup)?;
    let info = ProviderPublicInfo {
        protocol: setup.protocol.clone(),
        model_id: setup.model_id.clone(),
        base_url: setup.base_url.clone(),
        has_api_key: !setup.api_key.is_empty(),
    };
    *state
        .provider
        .lock()
        .map_err(|_| "provider lock poisoned")? = setup;
    Ok(info)
}

#[tauri::command]
async fn send_chat_message(
    prompt: String,
    app: tauri::AppHandle,
    state: State<'_, DesktopState>,
) -> Result<AppStateSnapshot, String> {
    let trimmed = prompt.trim().to_string();
    if trimmed.is_empty() || trimmed.len() > 8192 {
        return Err("prompt must be 1..=8192 characters".to_string());
    }

    let ws = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let setup = state
        .provider
        .lock()
        .map_err(|_| "provider lock poisoned")?
        .clone();
    let prev_turns = state
        .chat_history
        .lock()
        .map_err(|_| "history lock poisoned")?
        .clone();
    let jepa = Arc::clone(&state.jepa);

    let _ = app.emit(
        "chat-status",
        "Running embedded Pandora AgentLoop + JEPA...",
    );

    let outcome =
        tauri::async_runtime::spawn_blocking(move || -> Result<ChatTurnRecord, String> {
            let manifest = build_manifest(&setup)?;
            let provider = HttpProvider::new(manifest, setup.api_key.clone())
                .map_err(|e| format!("provider init error: {e}"))?;
            let ws_root = WorkspaceRoot::new(ws.clone())
                .map_err(|e| format!("invalid workspace root: {e:?}"))?;
            let controller = ExecutionController::new(ws_root);
            let mut history = Vec::new();
            for turn in prev_turns.iter().rev().take(12).rev() {
                if turn.role == "user" {
                    if let Ok(msg) = ChatMessage::user(turn.content.clone()) {
                        history.push(msg);
                    }
                } else if let Ok(msg) = ChatMessage::assistant(turn.content.clone()) {
                    history.push(msg);
                }
            }
            let now = Timestamp::from_unix_seconds(now_unix_secs());
            let session = Session::new(
                SessionId::new("desktop-session").map_err(|e| format!("session id: {e:?}"))?,
                PrincipalId::new("desktop-user").map_err(|e| format!("principal id: {e:?}"))?,
                TenantId::new("local").map_err(|e| format!("tenant id: {e:?}"))?,
                WorkspaceId::new("desktop-ws").map_err(|e| format!("workspace id: {e:?}"))?,
                now,
            );
            let agent_loop = AgentLoop::new(10, 24)
                .map_err(|e| format!("agent loop init error: {e:?}"))?
                .with_jepa_world_model(jepa);
            let req = AgentRunRequest::new(session, history, trimmed.clone(), now);
            let summary = agent_loop
                .run_with_request(&provider, &controller, req)
                .map_err(|e| format!("agent run error: {e}"))?;
            let tools_used: Vec<String> = summary
                .runs()
                .iter()
                .map(|r| r.selected_gene().as_str().to_string())
                .collect();
            Ok(ChatTurnRecord {
                role: "assistant".to_string(),
                content: summary.final_text().to_string(),
                turns: summary.turns(),
                tool_calls: summary.tool_calls(),
                tools_used,
            })
        })
        .await
        .map_err(|e| format!("task join error: {e}"))??;

    {
        let mut guard = state
            .chat_history
            .lock()
            .map_err(|_| "history lock poisoned")?;
        guard.push(ChatTurnRecord {
            role: "user".to_string(),
            content: prompt.trim().to_string(),
            turns: 0,
            tool_calls: 0,
            tools_used: Vec::new(),
        });
        guard.push(outcome);
    }

    let _ = app.emit("chat-status", "Idle");
    get_app_state(state)
}

#[tauri::command]
fn clear_chat_history(state: State<'_, DesktopState>) -> Result<(), String> {
    state
        .chat_history
        .lock()
        .map_err(|_| "history lock poisoned")?
        .clear();
    Ok(())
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
    fs::remove_dir_all(dir).map_err(|e| format!("failed to delete {}: {e}", dir.display()))?;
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
            get_app_state,
            set_workspace_root,
            list_workspace_entries,
            read_workspace_file,
            write_workspace_file,
            run_workspace_command,
            configure_provider,
            send_chat_message,
            clear_chat_history,
            purge_local_data,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Pandora Desktop");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_contained_path_blocks_traversal() {
        let root = std::env::temp_dir().join("pandora_desktop_ws_test");
        let _ = fs::create_dir_all(&root);
        let file = root.join("hello.txt");
        fs::write(&file, b"hi").unwrap();
        assert!(resolve_contained_path(&root, "hello.txt").is_ok());
        assert!(resolve_contained_path(&root, "../etc/passwd").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn build_manifest_supports_local_ollama_and_cloud_protocols() {
        let ollama = ProviderSetup::default();
        assert!(build_manifest(&ollama).is_ok());
        let gemini = ProviderSetup {
            protocol: "gemini".to_string(),
            model_id: "gemini-2.5-flash".to_string(),
            base_url: "https://generativelanguage.googleapis.com/v1beta".to_string(),
            api_key: "key".to_string(),
        };
        assert!(build_manifest(&gemini).is_ok());
    }

    #[test]
    fn purge_local_data_removes_directory_safely() {
        let tmp = std::env::temp_dir().join("pandora_desktop_purge_test2");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("session.db"), b"local-data").unwrap();
        let msg = purge_local_data_at(&tmp).unwrap();
        assert!(msg.contains("Deleted"));
        assert!(!tmp.exists());
    }
}
