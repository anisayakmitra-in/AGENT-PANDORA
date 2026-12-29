#![forbid(unsafe_code)]

use pandora_provider::{ChatMessage, HttpProvider, ProviderManifest, ProviderProtocol};
use pandora_runtime::acp_harness::{AcpHarnessStatus, detect_acp_harnesses};
use pandora_runtime::cockpit::{CockpitController, CockpitLayout, CockpitSnapshot};
use pandora_runtime::executors::WorkspaceRoot;
use pandora_runtime::handoff::{HandoffStore, HarnessHandoffPacket};
use pandora_runtime::jepa_world_model::JepaWorldModel;
use pandora_runtime::patch_tx::{
    PatchOp, PatchTransaction, PatchTxEngine, PatchTxReceipt, PatchTxSummary,
};
use pandora_runtime::{AgentLoop, AgentRunRequest, ExecutionController};
use pandora_types::{PrincipalId, Session, SessionId, TenantId, Timestamp, WorkspaceId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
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
pub struct FeatureFlags {
    pub jepa_surprise_gating: bool,
    pub automated_check_brake: bool,
    pub cold_diff_review_brake: bool,
}

impl Default for FeatureFlags {
    fn default() -> Self {
        Self {
            jepa_surprise_gating: true,
            automated_check_brake: true,
            cold_diff_review_brake: true,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FactoryRunRecord {
    pub run_id: u64,
    pub task_kind: String,
    pub status: String,
    pub checks_passed: bool,
    pub summary: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GitReviewSnapshot {
    pub status_lines: Vec<String>,
    pub diff_text: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppStateSnapshot {
    pub workspace_root: String,
    pub provider: ProviderPublicInfo,
    pub cockpit: CockpitSnapshot,
    pub chat_history: Vec<ChatTurnRecord>,
    pub feature_flags: FeatureFlags,
    pub factory_runs: Vec<FactoryRunRecord>,
    pub active_session: String,
    pub session_ids: Vec<String>,
}

pub struct DesktopState {
    pub workspace_root: Mutex<PathBuf>,
    pub provider: Mutex<ProviderSetup>,
    pub chat_history: Mutex<Vec<ChatTurnRecord>>,
    pub sessions: Mutex<BTreeMap<String, Vec<ChatTurnRecord>>>,
    pub active_session: Mutex<String>,
    pub feature_flags: Mutex<FeatureFlags>,
    pub factory_runs: Mutex<Vec<FactoryRunRecord>>,
    pub jepa: Arc<Mutex<JepaWorldModel>>,
    pub cockpit: CockpitController,
    pub bridge_token: String,
    pub live_status: Mutex<String>,
}

fn generate_bridge_token() -> String {
    if let Ok(explicit) = std::env::var("PANDORA_BRIDGE_TOKEN")
        && !explicit.trim().is_empty()
    {
        return explicit.trim().to_string();
    }
    #[cfg(unix)]
    {
        use std::io::Read;
        if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
            let mut bytes = [0u8; 32];
            if f.read_exact(&mut bytes).is_ok() {
                let mut hex = String::with_capacity(64);
                for b in bytes {
                    use std::fmt::Write as _;
                    let _ = write!(&mut hex, "{b:02x}");
                }
                return hex;
            }
        }
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let pid = u128::from(std::process::id());
    format!("{:016x}{:016x}", nanos ^ (pid << 32), nanos.rotate_left(19))
}

impl Default for DesktopState {
    fn default() -> Self {
        let initial_ws = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let mut sessions = BTreeMap::new();
        sessions.insert("default".to_string(), Vec::new());
        Self {
            workspace_root: Mutex::new(initial_ws),
            provider: Mutex::new(ProviderSetup::default()),
            chat_history: Mutex::new(Vec::new()),
            sessions: Mutex::new(sessions),
            active_session: Mutex::new("default".to_string()),
            feature_flags: Mutex::new(FeatureFlags::default()),
            factory_runs: Mutex::new(Vec::new()),
            jepa: Arc::new(Mutex::new(JepaWorldModel::default())),
            cockpit: CockpitController::new(CockpitLayout::TwelvePanel),
            bridge_token: generate_bridge_token(),
            live_status: Mutex::new("Idle".to_string()),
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

#[derive(Clone, Debug, Serialize, Deserialize)]
struct PersistedStudioState {
    pub chat_history: Vec<ChatTurnRecord>,
    #[serde(default)]
    pub sessions: BTreeMap<String, Vec<ChatTurnRecord>>,
    #[serde(default)]
    pub active_session: String,
    pub feature_flags: FeatureFlags,
    pub provider_protocol: String,
    pub provider_model_id: String,
    pub provider_base_url: String,
}

fn persist_studio_state(state: &DesktopState) {
    let Ok(root) = state.workspace_root.lock().map(|g| g.clone()) else {
        return;
    };
    let dir = root.join(".pandora");
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let chat_history = state
        .chat_history
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let active_session = state
        .active_session
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "default".to_string());
    let mut sessions = state.sessions.lock().map(|g| g.clone()).unwrap_or_default();
    sessions.insert(active_session.clone(), chat_history.clone());
    let feature_flags = state
        .feature_flags
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let provider = state.provider.lock().map(|g| g.clone()).unwrap_or_default();
    let payload = PersistedStudioState {
        chat_history,
        sessions,
        active_session,
        feature_flags,
        provider_protocol: provider.protocol,
        provider_model_id: provider.model_id,
        provider_base_url: provider.base_url,
    };
    if let Ok(json) = serde_json::to_string(&payload) {
        let _ = fs::write(dir.join("studio_state.json"), json);
    }
}

fn load_studio_state(state: &DesktopState) {
    let Ok(root) = state.workspace_root.lock().map(|g| g.clone()) else {
        return;
    };
    let path = root.join(".pandora").join("studio_state.json");
    let Ok(raw) = fs::read_to_string(path) else {
        return;
    };
    let Ok(saved) = serde_json::from_str::<PersistedStudioState>(&raw) else {
        return;
    };
    let active = if saved.active_session.trim().is_empty() {
        "default".to_string()
    } else {
        saved.active_session
    };
    let mut sessions = saved.sessions;
    if sessions.is_empty() {
        sessions.insert(active.clone(), saved.chat_history.clone());
    }
    let active_history = sessions.get(&active).cloned().unwrap_or(saved.chat_history);
    if let Ok(mut guard) = state.chat_history.lock() {
        *guard = active_history;
    }
    if let Ok(mut guard) = state.sessions.lock() {
        *guard = sessions;
    }
    if let Ok(mut guard) = state.active_session.lock() {
        *guard = active;
    }
    if let Ok(mut guard) = state.feature_flags.lock() {
        *guard = saved.feature_flags;
    }
    if let Ok(mut guard) = state.provider.lock() {
        guard.protocol = saved.provider_protocol;
        guard.model_id = saved.provider_model_id;
        guard.base_url = saved.provider_base_url;
    }
}

fn select_session_on(state: &DesktopState, session_id: &str) -> Result<AppStateSnapshot, String> {
    let target = session_id.trim();
    if target.is_empty() || target.len() > 64 {
        return Err("session_id must be 1..=64 characters".to_string());
    }
    let current_id = state
        .active_session
        .lock()
        .map_err(|_| "session lock poisoned")?
        .clone();
    let current_hist = state
        .chat_history
        .lock()
        .map_err(|_| "history lock poisoned")?
        .clone();
    let next_hist = {
        let mut sessions = state
            .sessions
            .lock()
            .map_err(|_| "sessions lock poisoned")?;
        sessions.insert(current_id, current_hist);
        sessions.entry(target.to_string()).or_default().clone()
    };
    *state
        .active_session
        .lock()
        .map_err(|_| "session lock poisoned")? = target.to_string();
    *state
        .chat_history
        .lock()
        .map_err(|_| "history lock poisoned")? = next_hist;
    persist_studio_state(state);
    snapshot_state(state)
}

fn snapshot_state(state: &DesktopState) -> Result<AppStateSnapshot, String> {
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
    let feature_flags = state
        .feature_flags
        .lock()
        .map_err(|_| "flags lock poisoned")?
        .clone();
    let factory_runs = state
        .factory_runs
        .lock()
        .map_err(|_| "runs lock poisoned")?
        .clone();
    let active_session = state
        .active_session
        .lock()
        .map_err(|_| "session lock poisoned")?
        .clone();
    let session_ids = state
        .sessions
        .lock()
        .map_err(|_| "sessions lock poisoned")?
        .keys()
        .cloned()
        .collect();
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
        feature_flags,
        factory_runs,
        active_session,
        session_ids,
    })
}

#[tauri::command]
fn select_session(
    session_id: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<AppStateSnapshot, String> {
    select_session_on(&state, &session_id)
}

#[tauri::command]
fn get_app_state(state: State<'_, Arc<DesktopState>>) -> Result<AppStateSnapshot, String> {
    snapshot_state(&state)
}

#[tauri::command]
fn set_workspace_root(path: String, state: State<'_, Arc<DesktopState>>) -> Result<String, String> {
    let p = PathBuf::from(path.trim());
    let canonical = fs::canonicalize(&p).map_err(|e| format!("invalid workspace path: {e}"))?;
    if !canonical.is_dir() {
        return Err("selected path is not a directory".to_string());
    }
    {
        let mut guard = state
            .workspace_root
            .lock()
            .map_err(|_| "workspace lock poisoned")?;
        *guard = canonical.clone();
    }
    load_studio_state(&state);
    Ok(canonical.to_string_lossy().to_string())
}

fn list_entries_in(state: &DesktopState, rel_path: &str) -> Result<Vec<WorkspaceEntry>, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let canonical_root = fs::canonicalize(&root).map_err(|e| e.to_string())?;
    let target = resolve_contained_path(&canonical_root, rel_path)?;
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
fn list_workspace_entries(
    rel_path: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<Vec<WorkspaceEntry>, String> {
    list_entries_in(&state, &rel_path)
}

fn read_file_in(state: &DesktopState, rel_path: &str) -> Result<String, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let target = resolve_contained_path(&root, rel_path)?;
    if !target.is_file() {
        return Err("target is not a file".to_string());
    }
    let file = fs::File::open(&target).map_err(|e| format!("failed to read file: {e}"))?;
    let mut bytes = Vec::new();
    file.take((MAX_FILE_READ_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("failed to read file: {e}"))?;
    let bounded = if bytes.len() > MAX_FILE_READ_BYTES {
        &bytes[..MAX_FILE_READ_BYTES]
    } else {
        &bytes
    };
    Ok(String::from_utf8_lossy(bounded).to_string())
}

fn write_file_in(state: &DesktopState, rel_path: &str, content: &str) -> Result<String, String> {
    const MAX_WORKSPACE_WRITE_BYTES: usize = 5 * 1024 * 1024;
    if content.len() > MAX_WORKSPACE_WRITE_BYTES {
        return Err("file content exceeds 5 MB limit".to_string());
    }
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let engine = PatchTxEngine::new(&root);
    let tx = PatchTransaction {
        tx_id: PatchTxEngine::next_tx_id("edit"),
        description: format!("Save {rel_path}"),
        ops: vec![PatchOp::Modify {
            rel_path: rel_path.to_string(),
            expected_pre_sha256: None,
            content: content.to_string(),
        }],
    };
    let receipt = engine.apply(&tx)?;
    Ok(format!(
        "Saved {rel_path} ({} bytes) [tx {}]",
        content.len(),
        receipt.tx_id
    ))
}

fn list_tx_in(state: &DesktopState) -> Result<Vec<PatchTxSummary>, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    PatchTxEngine::new(&root).list()
}

fn list_handoffs_in(state: &DesktopState) -> Result<Vec<HarnessHandoffPacket>, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    HandoffStore::new(&root).list()
}

fn create_handoff_in(
    state: &DesktopState,
    to_harness: &str,
    goal: &str,
) -> Result<HarnessHandoffPacket, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let tx_ids = PatchTxEngine::new(&root)
        .list()
        .unwrap_or_default()
        .into_iter()
        .take(5)
        .map(|t| t.tx_id)
        .collect::<Vec<_>>();
    let id = PatchTxEngine::next_tx_id("ho");
    let packet = HarnessHandoffPacket::build(
        id,
        "pandora-desktop".to_string(),
        to_harness.trim().to_string(),
        goal.trim().to_string(),
        Vec::new(),
        Vec::new(),
        Vec::new(),
        tx_ids,
    );
    HandoffStore::new(&root).save(&packet)?;
    Ok(packet)
}

#[tauri::command]
fn list_acp_harnesses() -> Vec<AcpHarnessStatus> {
    detect_acp_harnesses()
}

#[tauri::command]
fn list_harness_handoffs(
    state: State<'_, Arc<DesktopState>>,
) -> Result<Vec<HarnessHandoffPacket>, String> {
    list_handoffs_in(&state)
}

#[tauri::command]
fn create_harness_handoff(
    to_harness: String,
    goal: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<HarnessHandoffPacket, String> {
    create_handoff_in(&state, &to_harness, &goal)
}

fn rollback_tx_in(state: &DesktopState, tx_id: &str) -> Result<PatchTxReceipt, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    PatchTxEngine::new(&root).rollback(tx_id)
}

fn inspect_tx_in(state: &DesktopState, tx_id: &str) -> Result<PatchTxReceipt, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    PatchTxEngine::new(&root).inspect(tx_id)
}

#[tauri::command]
fn list_patch_transactions(
    state: State<'_, Arc<DesktopState>>,
) -> Result<Vec<PatchTxSummary>, String> {
    list_tx_in(&state)
}

#[tauri::command]
fn inspect_patch_transaction(
    tx_id: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<PatchTxReceipt, String> {
    inspect_tx_in(&state, &tx_id)
}

#[tauri::command]
fn rollback_patch_transaction(
    tx_id: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<PatchTxReceipt, String> {
    rollback_tx_in(&state, &tx_id)
}

#[tauri::command]
fn read_workspace_file(
    rel_path: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<String, String> {
    read_file_in(&state, &rel_path)
}

#[tauri::command]
fn write_workspace_file(
    rel_path: String,
    content: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<String, String> {
    write_file_in(&state, &rel_path, &content)
}

#[tauri::command]
async fn run_workspace_command(
    command: String,
    state: State<'_, Arc<DesktopState>>,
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
        let mut cmd = if cfg!(windows) {
            let mut c = std::process::Command::new("powershell");
            c.args(["-NoProfile", "-Command", &trimmed]);
            c
        } else {
            let mut c = std::process::Command::new("sh");
            c.args(["-c", &trimmed]);
            c
        };
        cmd.env_clear();
        for var in [
            "PATH",
            "HOME",
            "USER",
            "LANG",
            "LC_ALL",
            "TMPDIR",
            "SYSTEMROOT",
            "COMSPEC",
        ] {
            if let Ok(val) = std::env::var(var) {
                cmd.env(var, val);
            }
        }
        let out = cmd
            .current_dir(&root)
            .output()
            .map_err(|e| format!("failed to run command: {e}"))?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let code = out.status.code().unwrap_or(-1);
        Ok(format!("[exit {code}]\n{stdout}{stderr}"))
    })
    .await
    .map_err(|e| format!("command join error: {e}"))?
}

fn configure_provider_on(
    state: &DesktopState,
    protocol: String,
    model_id: String,
    base_url: String,
    api_key: String,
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
    persist_studio_state(state);
    Ok(info)
}

#[tauri::command]
fn configure_provider(
    protocol: String,
    model_id: String,
    base_url: String,
    api_key: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<ProviderPublicInfo, String> {
    configure_provider_on(&state, protocol, model_id, base_url, api_key)
}

fn execute_agent_turn(state: &DesktopState, prompt: &str) -> Result<AppStateSnapshot, String> {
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

    let manifest = build_manifest(&setup)?;
    let provider = HttpProvider::new(manifest, setup.api_key)
        .map_err(|e| format!("provider init error: {e}"))?;
    let ws_root = WorkspaceRoot::new(ws).map_err(|e| format!("invalid workspace root: {e:?}"))?;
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
    let outcome = ChatTurnRecord {
        role: "assistant".to_string(),
        content: summary.final_text().to_string(),
        turns: summary.turns(),
        tool_calls: summary.tool_calls(),
        tools_used,
    };

    {
        let mut guard = state
            .chat_history
            .lock()
            .map_err(|_| "history lock poisoned")?;
        guard.push(ChatTurnRecord {
            role: "user".to_string(),
            content: trimmed,
            turns: 0,
            tool_calls: 0,
            tools_used: Vec::new(),
        });
        guard.push(outcome);
    }
    persist_studio_state(state);
    snapshot_state(state)
}

#[tauri::command]
async fn send_chat_message(
    prompt: String,
    app: tauri::AppHandle,
    state: State<'_, Arc<DesktopState>>,
) -> Result<AppStateSnapshot, String> {
    let _ = app.emit(
        "chat-status",
        "Running embedded Pandora AgentLoop + JEPA...",
    );
    let shared = Arc::clone(state.inner());
    let res = tauri::async_runtime::spawn_blocking(move || execute_agent_turn(&shared, &prompt))
        .await
        .map_err(|e| format!("task join error: {e}"))?;
    let _ = app.emit("chat-status", "Idle");
    res
}

#[tauri::command]
fn clear_chat_history(state: State<'_, Arc<DesktopState>>) -> Result<(), String> {
    state
        .chat_history
        .lock()
        .map_err(|_| "history lock poisoned")?
        .clear();
    persist_studio_state(&state);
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

fn set_feature_flag_on(
    state: &DesktopState,
    key: &str,
    enabled: bool,
) -> Result<FeatureFlags, String> {
    let flags = {
        let mut guard = state
            .feature_flags
            .lock()
            .map_err(|_| "flags lock poisoned")?;
        match key {
            "jepa_surprise_gating" => guard.jepa_surprise_gating = enabled,
            "automated_check_brake" => guard.automated_check_brake = enabled,
            "cold_diff_review_brake" => guard.cold_diff_review_brake = enabled,
            _ => return Err(format!("unknown feature flag: {key}")),
        }
        guard.clone()
    };
    persist_studio_state(state);
    Ok(flags)
}

#[tauri::command]
fn set_feature_flag(
    key: String,
    enabled: bool,
    state: State<'_, Arc<DesktopState>>,
) -> Result<FeatureFlags, String> {
    set_feature_flag_on(&state, &key, enabled)
}

fn execute_factory_task_sync(
    state: &DesktopState,
    task_kind: &str,
) -> Result<FactoryRunRecord, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let jepa = Arc::clone(&state.jepa);
    let kind = task_kind.trim().to_ascii_lowercase();

    let (checks_passed, summary) = match kind.as_str() {
        "explore" => {
            let mut count = 0usize;
            if let Ok(rd) = fs::read_dir(&root) {
                count = rd.flatten().count();
            }
            (
                true,
                format!("Explored workspace root ({count} top-level entries)"),
            )
        }
        "review" => {
            let ctx = pandora_runtime::panoptikon::ArgosCollector::collect(&root);
            let report = pandora_runtime::panoptikon::PanoptikonKernel::new().evaluate_all(&ctx);
            let out = std::process::Command::new("git")
                .args(["diff", "--stat"])
                .current_dir(&root)
                .output()
                .map_err(|e| format!("git diff failed: {e}"))?;
            let txt = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let header = format!(
                "Integrity {}/1000 ({} passed, {} warned, {} blocked across {} checks)",
                report.panoptes_score,
                report.passed,
                report.warned,
                report.blocked,
                report.total_modules
            );
            let ok = out.status.success() && report.blocked == 0;
            let body = if txt.is_empty() {
                format!("{header} — Working tree clean.")
            } else {
                format!("{header}\n{txt}")
            };
            (ok, body)
        }
        "ratchet" => {
            let out = if cfg!(windows) {
                std::process::Command::new("powershell")
                    .args(["-NoProfile", "-Command", "cargo fmt --all -- --check"])
                    .current_dir(&root)
                    .output()
            } else {
                std::process::Command::new("sh")
                    .args(["-c", "cargo fmt --all -- --check"])
                    .current_dir(&root)
                    .output()
            }
            .map_err(|e| format!("ratchet check failed: {e}"))?;
            let ok = out.status.success();
            let msg = if ok {
                "Ratchet gate passed: cargo fmt --all -- --check".to_string()
            } else {
                String::from_utf8_lossy(&out.stdout).to_string()
            };
            (ok, msg)
        }
        "chaos_probe" => {
            let traversal_blocked = resolve_contained_path(&root, "../etc/passwd").is_err();
            let mut jepa_ok = false;
            if let Ok(mut guard) = jepa.lock() {
                let obs_a = JepaWorldModel::encode_observation("normal step");
                let obs_b = JepaWorldModel::encode_observation("anomaly panic segfault");
                let act = JepaWorldModel::encode_action("chaos.probe", &[9u8; 32]);
                let rep = guard.observe_transition_and_train(&obs_a, &act, &obs_b);
                jepa_ok = rep.raw_surprise.is_finite() && rep.vicreg_loss.is_finite();
            }
            let ok = traversal_blocked && jepa_ok;
            (
                ok,
                format!(
                    "Chaos Probe: traversal_blocked={traversal_blocked}, jepa_fault_injection_ok={jepa_ok}"
                ),
            )
        }
        "icm_scaffold" => {
            let icm_root = root.join(".pandora").join("icm");
            let report = pandora_runtime::icm::scaffold_icm_workspace(
                &icm_root,
                "Pandora Workspace ICM",
                pandora_runtime::icm::IcmWorkspaceForm::Pipeline,
                &[],
            )?;
            (
                true,
                format!(
                    "ICM Scaffolded at {} ({} files)",
                    report.root,
                    report.created_files.len()
                ),
            )
        }
        "icm_validate" => {
            let icm_root = root.join(".pandora").join("icm");
            let target = if icm_root.exists() { &icm_root } else { &root };
            let report = pandora_runtime::icm::validate_icm_workspace(target);
            (
                report.passed,
                format!(
                    "ICM Walk Test: passed={}, stages={}, links={}, broken={}",
                    report.passed,
                    report.stage_count,
                    report.checked_links,
                    report.broken_links.len()
                ),
            )
        }
        _ => return Err(format!("unknown factory task: {kind}")),
    };

    let mut runs = state
        .factory_runs
        .lock()
        .map_err(|_| "runs lock poisoned")?;
    let record = FactoryRunRecord {
        run_id: runs.len() as u64 + 1,
        task_kind: kind,
        status: if checks_passed {
            "passed".to_string()
        } else {
            "failed".to_string()
        },
        checks_passed,
        summary,
    };
    runs.push(record.clone());
    Ok(record)
}

#[tauri::command]
async fn run_factory_task(
    task_kind: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<FactoryRunRecord, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || execute_factory_task_sync(&shared, &task_kind))
        .await
        .map_err(|e| format!("factory join error: {e}"))?
}

fn panoptikon_scan_in(
    state: &DesktopState,
) -> Result<pandora_runtime::panoptikon::PanoptikonReport, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let ctx = pandora_runtime::panoptikon::ArgosCollector::collect(&root);
    Ok(pandora_runtime::panoptikon::PanoptikonKernel::new().evaluate_all(&ctx))
}

#[tauri::command]
async fn get_panoptikon_scan(
    state: State<'_, Arc<DesktopState>>,
) -> Result<pandora_runtime::panoptikon::PanoptikonReport, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || panoptikon_scan_in(&shared))
        .await
        .map_err(|e| format!("panoptikon scan join error: {e}"))?
}

#[derive(Serialize)]
struct PanoptikonModulePolicyItem {
    number: u8,
    id: String,
    name: String,
    layer: String,
    summary: String,
    enabled: bool,
    locked: bool,
}

#[derive(Serialize)]
struct PanoptikonPolicyResponse {
    modules: Vec<PanoptikonModulePolicyItem>,
    moloch_locked: bool,
}

#[derive(Deserialize)]
struct PanoptikonSetPolicyRequest {
    module: String,
    enabled: bool,
}

#[derive(Serialize)]
struct PanoptikonLedgerResponse {
    chain_intact: bool,
    checked: usize,
    errors: Vec<String>,
    entries: Vec<pandora_runtime::panoptikon::ReceiptRecord>,
    lessons: Vec<pandora_runtime::panoptikon::DistilledLesson>,
    metrics: Vec<pandora_runtime::panoptikon::GorgonMetric>,
}

fn panoptikon_policy_in(state: &DesktopState) -> Result<PanoptikonPolicyResponse, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let db_path = pandora_runtime::panoptikon::PanoptikonStore::default_db_path(&root);
    let disabled = if db_path.is_file() {
        pandora_runtime::panoptikon::PanoptikonStore::open_at(&db_path)
            .and_then(|s| s.disabled_modules())
            .unwrap_or_default()
    } else {
        std::collections::BTreeSet::new()
    };
    let modules = pandora_runtime::panoptikon::ModuleId::ALL
        .iter()
        .map(|&m| {
            let locked = m == pandora_runtime::panoptikon::ModuleId::Moloch;
            PanoptikonModulePolicyItem {
                number: m.number(),
                id: m.slug().to_owned(),
                name: m.code_name().to_owned(),
                layer: m.layer().label().to_owned(),
                summary: m.summary().to_owned(),
                enabled: locked || !disabled.contains(&m),
                locked,
            }
        })
        .collect();
    Ok(PanoptikonPolicyResponse {
        modules,
        moloch_locked: true,
    })
}

fn panoptikon_set_policy_in(
    state: &DesktopState,
    module_name: &str,
    enabled: bool,
) -> Result<PanoptikonPolicyResponse, String> {
    let id = pandora_runtime::panoptikon::ModuleId::parse(module_name)
        .ok_or_else(|| format!("unknown PANOPTIKON module '{module_name}'"))?;
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let store = pandora_runtime::panoptikon::PanoptikonStore::open(&root)?;
    store.set_module_enabled(id, enabled)?;
    panoptikon_policy_in(state)
}

fn panoptikon_ledger_in(state: &DesktopState) -> Result<PanoptikonLedgerResponse, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let db_path = pandora_runtime::panoptikon::PanoptikonStore::default_db_path(&root);
    if !db_path.is_file() {
        return Ok(PanoptikonLedgerResponse {
            chain_intact: true,
            checked: 0,
            errors: Vec::new(),
            entries: Vec::new(),
            lessons: Vec::new(),
            metrics: Vec::new(),
        });
    }
    let store = pandora_runtime::panoptikon::PanoptikonStore::open_at(&db_path)?;
    let (checked, errors) = store.verify_ledger_chain()?;
    let entries = store.list_ledger(20)?;
    let lessons = store.distilled_lessons(2)?;
    let metrics = store.recent_metrics(16)?;
    Ok(PanoptikonLedgerResponse {
        chain_intact: errors.is_empty(),
        checked,
        errors,
        entries,
        lessons,
        metrics,
    })
}

#[tauri::command]
async fn get_panoptikon_policy(
    state: State<'_, Arc<DesktopState>>,
) -> Result<PanoptikonPolicyResponse, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || panoptikon_policy_in(&shared))
        .await
        .map_err(|e| format!("panoptikon policy join error: {e}"))?
}

#[tauri::command]
async fn set_panoptikon_policy(
    state: State<'_, Arc<DesktopState>>,
    module: String,
    enabled: bool,
) -> Result<PanoptikonPolicyResponse, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || {
        panoptikon_set_policy_in(&shared, &module, enabled)
    })
    .await
    .map_err(|e| format!("panoptikon policy update join error: {e}"))?
}

#[tauri::command]
async fn get_panoptikon_ledger(
    state: State<'_, Arc<DesktopState>>,
) -> Result<PanoptikonLedgerResponse, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || panoptikon_ledger_in(&shared))
        .await
        .map_err(|e| format!("panoptikon ledger join error: {e}"))?
}

#[derive(Serialize)]
struct PanoptikonPinsResponse {
    pins: Vec<pandora_runtime::panoptikon::PinnedFileRecord>,
    drifts: Vec<pandora_runtime::panoptikon::PinDrift>,
}

#[derive(Deserialize)]
struct PanoptikonPinRequest {
    rel_path: String,
}

#[derive(Serialize)]
struct PanoptikonIgnoreResponse {
    content: String,
    rules_count: usize,
}

#[derive(Deserialize)]
struct PanoptikonIgnoreRequest {
    content: String,
}

fn panoptikon_pins_in(state: &DesktopState) -> Result<PanoptikonPinsResponse, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let db_path = pandora_runtime::panoptikon::PanoptikonStore::default_db_path(&root);
    if !db_path.is_file() {
        return Ok(PanoptikonPinsResponse {
            pins: Vec::new(),
            drifts: Vec::new(),
        });
    }
    let store = pandora_runtime::panoptikon::PanoptikonStore::open_at(&db_path)?;
    let pins = store.list_pins()?;
    let drifts = store.verify_pins(&root)?;
    Ok(PanoptikonPinsResponse { pins, drifts })
}

fn pin_panoptikon_file_in(
    state: &DesktopState,
    rel_path: &str,
) -> Result<PanoptikonPinsResponse, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let store = pandora_runtime::panoptikon::PanoptikonStore::open(&root)?;
    let _ = store.pin_file(&root, rel_path)?;
    let pins = store.list_pins()?;
    let drifts = store.verify_pins(&root)?;
    Ok(PanoptikonPinsResponse { pins, drifts })
}

fn panoptikon_ignore_in(state: &DesktopState) -> Result<PanoptikonIgnoreResponse, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let ignore_path = root.join(".panoptikonignore");
    let content = std::fs::read_to_string(&ignore_path).unwrap_or_default();
    let parsed = pandora_runtime::panoptikon::PanoptikonIgnore::parse(&content);
    let rules_count = parsed.codes.len() + parsed.path_prefixes.len() + parsed.modules.len();
    Ok(PanoptikonIgnoreResponse {
        content,
        rules_count,
    })
}

fn save_panoptikon_ignore_in(
    state: &DesktopState,
    content: &str,
) -> Result<PanoptikonIgnoreResponse, String> {
    if content.len() > 64 * 1024 {
        return Err(".panoptikonignore exceeds 64 KiB limit".to_string());
    }
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let ignore_path = root.join(".panoptikonignore");
    if let Ok(meta) = std::fs::symlink_metadata(&ignore_path)
        && meta.file_type().is_symlink()
    {
        return Err("refusing to write .panoptikonignore through symlink".to_string());
    }
    std::fs::write(&ignore_path, content)
        .map_err(|e| format!("failed to write .panoptikonignore: {e}"))?;
    let parsed = pandora_runtime::panoptikon::PanoptikonIgnore::parse(content);
    let rules_count = parsed.codes.len() + parsed.path_prefixes.len() + parsed.modules.len();
    Ok(PanoptikonIgnoreResponse {
        content: content.to_string(),
        rules_count,
    })
}

#[derive(Serialize)]
struct PanoptikonExportsResponse {
    svg: String,
    markdown: String,
    sarif: serde_json::Value,
}

fn panoptikon_exports_in(state: &DesktopState) -> Result<PanoptikonExportsResponse, String> {
    let report = panoptikon_scan_in(state)?;
    Ok(PanoptikonExportsResponse {
        svg: report.to_svg_badge(),
        markdown: report.to_markdown(),
        sarif: report.to_sarif_json(),
    })
}

#[tauri::command]
async fn get_panoptikon_exports(
    state: State<'_, Arc<DesktopState>>,
) -> Result<PanoptikonExportsResponse, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || panoptikon_exports_in(&shared))
        .await
        .map_err(|e| format!("panoptikon exports join error: {e}"))?
}

#[tauri::command]
async fn get_panoptikon_pins(
    state: State<'_, Arc<DesktopState>>,
) -> Result<PanoptikonPinsResponse, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || panoptikon_pins_in(&shared))
        .await
        .map_err(|e| format!("panoptikon pins join error: {e}"))?
}

#[tauri::command]
async fn pin_panoptikon_file(
    state: State<'_, Arc<DesktopState>>,
    rel_path: String,
) -> Result<PanoptikonPinsResponse, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || pin_panoptikon_file_in(&shared, &rel_path))
        .await
        .map_err(|e| format!("panoptikon pin join error: {e}"))?
}

#[tauri::command]
async fn get_panoptikon_ignore(
    state: State<'_, Arc<DesktopState>>,
) -> Result<PanoptikonIgnoreResponse, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || panoptikon_ignore_in(&shared))
        .await
        .map_err(|e| format!("panoptikon ignore join error: {e}"))?
}

#[tauri::command]
async fn save_panoptikon_ignore(
    state: State<'_, Arc<DesktopState>>,
    content: String,
) -> Result<PanoptikonIgnoreResponse, String> {
    let shared = Arc::clone(state.inner());
    tauri::async_runtime::spawn_blocking(move || save_panoptikon_ignore_in(&shared, &content))
        .await
        .map_err(|e| format!("panoptikon ignore save join error: {e}"))?
}

fn git_review_in(state: &DesktopState) -> Result<GitReviewSnapshot, String> {
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let status_out = std::process::Command::new("git")
        .args(["status", "--short"])
        .current_dir(&root)
        .output()
        .map_err(|e| format!("git status failed: {e}"))?;
    let diff_out = std::process::Command::new("git")
        .args(["diff"])
        .current_dir(&root)
        .output()
        .map_err(|e| format!("git diff failed: {e}"))?;
    let status_lines = String::from_utf8_lossy(&status_out.stdout)
        .lines()
        .map(|l| l.to_string())
        .collect();
    let mut diff_text = String::from_utf8_lossy(&diff_out.stdout).to_string();
    if diff_text.len() > 64 * 1024 {
        diff_text.truncate(64 * 1024);
        diff_text.push_str("\n... [diff truncated]");
    }
    Ok(GitReviewSnapshot {
        status_lines,
        diff_text,
    })
}

fn commit_changes_in(state: &DesktopState, message: &str) -> Result<String, String> {
    let trimmed = message.trim();
    if trimmed.is_empty() || trimmed.len() > 200 {
        return Err("commit message must be 1..=200 chars".to_string());
    }
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    let add = std::process::Command::new("git")
        .args(["add", "-A"])
        .current_dir(&root)
        .output()
        .map_err(|e| format!("git add failed: {e}"))?;
    if !add.status.success() {
        return Err(String::from_utf8_lossy(&add.stderr).to_string());
    }
    let commit = std::process::Command::new("git")
        .args(["commit", "-m", trimmed])
        .current_dir(&root)
        .output()
        .map_err(|e| format!("git commit failed: {e}"))?;
    if !commit.status.success() {
        return Err(String::from_utf8_lossy(&commit.stderr).to_string());
    }
    Ok(String::from_utf8_lossy(&commit.stdout).trim().to_string())
}

#[tauri::command]
fn get_git_review(state: State<'_, Arc<DesktopState>>) -> Result<GitReviewSnapshot, String> {
    git_review_in(&state)
}

#[tauri::command]
fn commit_reviewed_changes(
    message: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<String, String> {
    commit_changes_in(&state, &message)
}

#[derive(Deserialize)]
struct HttpChatPayload {
    prompt: String,
}

#[derive(Deserialize)]
struct HttpFactoryPayload {
    task_kind: String,
}

#[derive(Deserialize)]
struct HttpProviderPayload {
    protocol: String,
    model_id: String,
    base_url: String,
    #[serde(default)]
    api_key: String,
}

#[derive(Deserialize)]
struct HttpSessionPayload {
    session_id: String,
}

#[derive(Deserialize)]
struct HttpWriteFilePayload {
    rel_path: String,
    content: String,
}

#[derive(Deserialize)]
struct HttpRollbackTxPayload {
    tx_id: String,
}

#[derive(Deserialize)]
struct HttpCommitPayload {
    message: String,
}

#[derive(Deserialize)]
struct HttpCreateHandoffPayload {
    to_harness: String,
    goal: String,
}

#[derive(Deserialize)]
struct HttpSpawnDotPayload {
    #[serde(default)]
    dot_id: String,
    name: String,
    goal: String,
    #[serde(default)]
    role: String,
}

#[derive(Deserialize)]
struct HttpDotIdPayload {
    dot_id: String,
    #[serde(default)]
    reason: String,
    #[serde(default)]
    instruction: String,
}

#[derive(Deserialize)]
struct HttpToggleVerticalPayload {
    pack_id: String,
    enabled: bool,
}

#[derive(Deserialize)]
struct HttpCheckUrlPayload {
    url: String,
}

#[derive(Deserialize)]
struct HttpSanitizeHtmlPayload {
    html: String,
}

#[derive(Deserialize)]
struct HttpSetFlagPayload {
    key: String,
    enabled: bool,
}

fn dots_data_dir(state: &DesktopState) -> Result<PathBuf, String> {
    if let Ok(explicit) = std::env::var("PANDORA_DATA_DIR")
        && !explicit.trim().is_empty()
    {
        return Ok(PathBuf::from(explicit));
    }
    let root = state
        .workspace_root
        .lock()
        .map_err(|_| "workspace lock poisoned")?
        .clone();
    Ok(root.join(".pandora"))
}

fn list_dots_value(state: &DesktopState) -> Result<serde_json::Value, String> {
    let dir = dots_data_dir(state)?;
    let dots = pandora_runtime::dots::DotManager::from_data_dir(&dir)
        .list_dots()
        .unwrap_or_default();
    Ok(serde_json::json!({ "dots": dots, "count": dots.len() }))
}

fn spawn_dot_value(
    state: &DesktopState,
    dot_id: &str,
    name: &str,
    goal: &str,
    role_raw: &str,
) -> Result<serde_json::Value, String> {
    let clean_name = name.trim();
    let clean_goal = goal.trim();
    if clean_name.len() < 2 {
        return Err("dot name must be at least 2 characters".to_string());
    }
    if clean_name.len() > 120 {
        return Err("dot name must be at most 120 characters".to_string());
    }
    if clean_goal.len() < 3 {
        return Err("dot goal must be at least 3 characters".to_string());
    }
    if clean_goal.len() > 2000 {
        return Err("dot goal must be at most 2000 characters".to_string());
    }
    let dir = dots_data_dir(state)?;
    let id = if dot_id.trim().is_empty() {
        format!(
            "dot-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_millis())
                .unwrap_or(0)
        )
    } else {
        dot_id.trim().to_string()
    };
    let role = if role_raw.trim().is_empty() {
        pandora_runtime::dots::DotRole::parse("specialist")
    } else {
        pandora_runtime::dots::DotRole::parse(role_raw.trim())
    };
    pandora_runtime::dots::DotManager::from_data_dir(&dir)
        .spawn_dot(&id, clean_name, role, clean_goal, Vec::new(), Vec::new())
        .map(|dot| serde_json::json!({ "dot": dot }))
        .map_err(|e| e.to_string())
}

fn pause_dot_value(
    state: &DesktopState,
    dot_id: &str,
    reason: &str,
) -> Result<serde_json::Value, String> {
    let dir = dots_data_dir(state)?;
    let why = if reason.trim().is_empty() {
        "desktop-cockpit pause"
    } else {
        reason.trim()
    };
    pandora_runtime::dots::DotManager::from_data_dir(&dir)
        .pause_dot(dot_id.trim(), why)
        .map(|dot| serde_json::json!({ "dot": dot }))
        .map_err(|e| e.to_string())
}

fn resume_dot_value(state: &DesktopState, dot_id: &str) -> Result<serde_json::Value, String> {
    let dir = dots_data_dir(state)?;
    pandora_runtime::dots::DotManager::from_data_dir(&dir)
        .resume_dot(dot_id.trim())
        .map(|dot| serde_json::json!({ "dot": dot }))
        .map_err(|e| e.to_string())
}

fn redirect_dot_value(
    state: &DesktopState,
    dot_id: &str,
    instruction: &str,
) -> Result<serde_json::Value, String> {
    let dir = dots_data_dir(state)?;
    pandora_runtime::dots::DotManager::from_data_dir(&dir)
        .redirect_dot(dot_id.trim(), instruction.trim())
        .map(|dot| serde_json::json!({ "dot": dot }))
        .map_err(|e| e.to_string())
}

fn approve_dot_value(state: &DesktopState, dot_id: &str) -> Result<serde_json::Value, String> {
    let dir = dots_data_dir(state)?;
    pandora_runtime::dots::DotManager::from_data_dir(&dir)
        .approve_takeover(dot_id.trim())
        .map(|dot| serde_json::json!({ "dot": dot }))
        .map_err(|e| e.to_string())
}

fn verify_dot_value(state: &DesktopState, dot_id: &str) -> Result<serde_json::Value, String> {
    let dir = dots_data_dir(state)?;
    let mgr = pandora_runtime::dots::DotManager::from_data_dir(&dir);
    let id = dot_id.trim();
    let valid = mgr.verify_flight_log(id).map_err(|e| e.to_string())?;
    let steps = mgr.get_dot(id).map_err(|e| e.to_string())?.flight_log.len();
    Ok(serde_json::json!({ "dot_id": id, "valid": valid, "steps": steps }))
}

fn list_vertical_plugins_value(state: &DesktopState) -> Result<serde_json::Value, String> {
    let dir = dots_data_dir(state)?;
    let packs = pandora_runtime::vertical_plugins::VerticalPluginRegistry::from_data_dir(&dir)
        .list_packs()
        .unwrap_or_default();
    Ok(serde_json::json!({ "packs": packs, "count": packs.len() }))
}

fn toggle_vertical_plugin_value(
    state: &DesktopState,
    pack_id: &str,
    enabled: bool,
) -> Result<serde_json::Value, String> {
    let dir = dots_data_dir(state)?;
    pandora_runtime::vertical_plugins::VerticalPluginRegistry::from_data_dir(&dir)
        .set_enabled(pack_id.trim(), enabled)
        .map(|pack| serde_json::json!({ "pack": pack }))
        .map_err(|e| e.to_string())
}

fn browser_status_value() -> serde_json::Value {
    let gecko_bin =
        pandora_runtime::gecko_browser::detect_gecko_binary().map(|p| p.display().to_string());
    let profile = pandora_runtime::gecko_browser::GeckoHardenedProfile::default();
    serde_json::json!({
        "gecko_binary": gecko_bin,
        "tor_socks_port": pandora_runtime::gecko_browser::DEFAULT_TOR_SOCKS_PORT,
        "tor_browser_socks_port": pandora_runtime::gecko_browser::DEFAULT_TOR_BROWSER_SOCKS_PORT,
        "profile": profile,
    })
}

fn check_browser_url_value(url: &str) -> serde_json::Value {
    match pandora_runtime::gecko_browser::validate_target_url(url) {
        Ok(target) => serde_json::json!({ "allowed": true, "target": target }),
        Err(e) => serde_json::json!({ "allowed": false, "error": e.to_string() }),
    }
}

fn sanitize_browser_html_value(html: &str) -> serde_json::Value {
    let sanitized = pandora_runtime::gecko_browser::sanitize_html_to_text(html);
    serde_json::json!({ "sanitized": sanitized })
}

#[tauri::command]
fn list_dots(state: State<'_, Arc<DesktopState>>) -> Result<serde_json::Value, String> {
    list_dots_value(&state)
}

#[tauri::command]
fn spawn_dot(
    name: String,
    goal: String,
    role: Option<String>,
    state: State<'_, Arc<DesktopState>>,
) -> Result<serde_json::Value, String> {
    spawn_dot_value(&state, "", &name, &goal, role.as_deref().unwrap_or(""))
}

#[tauri::command]
fn pause_dot(
    dot_id: String,
    reason: Option<String>,
    state: State<'_, Arc<DesktopState>>,
) -> Result<serde_json::Value, String> {
    pause_dot_value(&state, &dot_id, reason.as_deref().unwrap_or(""))
}

#[tauri::command]
fn resume_dot(
    dot_id: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<serde_json::Value, String> {
    resume_dot_value(&state, &dot_id)
}

#[tauri::command]
fn redirect_dot(
    dot_id: String,
    instruction: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<serde_json::Value, String> {
    redirect_dot_value(&state, &dot_id, &instruction)
}

#[tauri::command]
fn approve_dot_takeover(
    dot_id: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<serde_json::Value, String> {
    approve_dot_value(&state, &dot_id)
}

#[tauri::command]
fn verify_dot_log(
    dot_id: String,
    state: State<'_, Arc<DesktopState>>,
) -> Result<serde_json::Value, String> {
    verify_dot_value(&state, &dot_id)
}

#[tauri::command]
fn list_vertical_plugins(state: State<'_, Arc<DesktopState>>) -> Result<serde_json::Value, String> {
    list_vertical_plugins_value(&state)
}

#[tauri::command]
fn toggle_vertical_plugin(
    pack_id: String,
    enabled: bool,
    state: State<'_, Arc<DesktopState>>,
) -> Result<serde_json::Value, String> {
    toggle_vertical_plugin_value(&state, &pack_id, enabled)
}

#[tauri::command]
fn get_browser_status() -> serde_json::Value {
    browser_status_value()
}

#[tauri::command]
fn check_browser_url(url: String) -> serde_json::Value {
    check_browser_url_value(&url)
}

#[tauri::command]
fn sanitize_browser_html(html: String) -> serde_json::Value {
    sanitize_browser_html_value(&html)
}

fn query_param(query: &str, key: &str) -> String {
    let prefix = format!("{key}=");
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix(&prefix))
        .unwrap_or("")
        .replace("%2F", "/")
        .replace("%2f", "/")
}

pub fn handle_loopback_http(
    state: &DesktopState,
    method: &str,
    target: &str,
    body: &str,
) -> (u16, String) {
    handle_loopback_http_with_auth(state, method, target, body, Some(&state.bridge_token))
}

fn json_err(code: u16, msg: impl Into<String>) -> (u16, String) {
    (code, serde_json::json!({ "error": msg.into() }).to_string())
}

fn json_ok<T: Serialize>(value: &T) -> (u16, String) {
    serde_json::to_string(value)
        .map(|s| (200, s))
        .unwrap_or_else(|e| json_err(500, e.to_string()))
}

fn json_res<T: Serialize>(res: Result<T, String>, err_code: u16) -> (u16, String) {
    match res {
        Ok(v) => json_ok(&v),
        Err(e) => json_err(err_code, e),
    }
}

pub fn handle_loopback_http_with_auth(
    state: &DesktopState,
    method: &str,
    target: &str,
    body: &str,
    bearer_token: Option<&str>,
) -> (u16, String) {
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if method == "POST" && bearer_token != Some(state.bridge_token.as_str()) {
        return json_err(401, "missing or invalid bridge bearer token");
    }

    match (method, path) {
        ("GET", "/api/health") => (
            200,
            serde_json::json!({ "status": "ok", "auth_required": true }).to_string(),
        ),
        ("GET", "/api/chat/status") => {
            let status = state
                .live_status
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| "Idle".to_string());
            (200, serde_json::json!({ "status": status }).to_string())
        }
        ("GET", "/api/events") => {
            let status = state
                .live_status
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| "Idle".to_string());
            let session = state
                .active_session
                .lock()
                .map(|g| g.clone())
                .unwrap_or_else(|_| "default".to_string());
            let turns = state.chat_history.lock().map(|g| g.len()).unwrap_or(0);
            let payload = serde_json::json!({
                "status": status,
                "session": session,
                "turns": turns,
            });
            (200, format!("event: status\ndata: {payload}\n\n"))
        }
        ("POST", "/api/sessions") => match serde_json::from_str::<HttpSessionPayload>(body) {
            Ok(p) => json_res(select_session_on(state, &p.session_id), 400),
            Err(e) => json_err(400, format!("invalid session payload: {e}")),
        },
        ("GET", "/api/cockpit") => json_ok(&capture_live_cockpit(&state.cockpit, &state.jepa)),
        ("GET", "/api/state") => json_res(snapshot_state(state), 500),
        ("GET", "/api/workspace/list") => {
            json_res(list_entries_in(state, &query_param(query, "relPath")), 400)
        }
        ("GET", "/api/workspace/file") => {
            let decoded = query_param(query, "relPath");
            json_res(
                read_file_in(state, &decoded)
                    .map(|content| serde_json::json!({ "rel_path": decoded, "content": content })),
                400,
            )
        }
        ("POST", "/api/workspace/file") => {
            match serde_json::from_str::<HttpWriteFilePayload>(body) {
                Ok(p) => json_res(
                    write_file_in(state, &p.rel_path, &p.content)
                        .map(|msg| serde_json::json!({ "message": msg })),
                    400,
                ),
                Err(e) => json_err(400, format!("invalid write payload: {e}")),
            }
        }
        ("GET", "/api/git/review") => json_res(git_review_in(state), 400),
        ("GET", "/api/panoptikon/scan") => json_res(panoptikon_scan_in(state), 400),
        ("GET", "/api/panoptikon/exports") => json_res(panoptikon_exports_in(state), 400),
        ("GET", "/api/panoptikon/policy") => json_res(panoptikon_policy_in(state), 400),
        ("POST", "/api/panoptikon/policy") => {
            match serde_json::from_str::<PanoptikonSetPolicyRequest>(body) {
                Ok(p) => json_res(panoptikon_set_policy_in(state, &p.module, p.enabled), 400),
                Err(e) => json_err(400, format!("invalid panoptikon policy payload: {e}")),
            }
        }
        ("GET", "/api/panoptikon/ledger") => json_res(panoptikon_ledger_in(state), 400),
        ("GET", "/api/panoptikon/pins") => json_res(panoptikon_pins_in(state), 400),
        ("POST", "/api/panoptikon/pins") => {
            match serde_json::from_str::<PanoptikonPinRequest>(body) {
                Ok(p) => json_res(pin_panoptikon_file_in(state, &p.rel_path), 400),
                Err(e) => json_err(400, format!("invalid panoptikon pin payload: {e}")),
            }
        }
        ("GET", "/api/panoptikon/ignore") => json_res(panoptikon_ignore_in(state), 400),
        ("POST", "/api/panoptikon/ignore") => {
            match serde_json::from_str::<PanoptikonIgnoreRequest>(body) {
                Ok(p) => json_res(save_panoptikon_ignore_in(state, &p.content), 400),
                Err(e) => json_err(400, format!("invalid panoptikon ignore payload: {e}")),
            }
        }
        ("GET", "/api/tx") => json_res(list_tx_in(state), 400),
        ("POST", "/api/tx/inspect") => match serde_json::from_str::<HttpRollbackTxPayload>(body) {
            Ok(p) => json_res(inspect_tx_in(state, &p.tx_id), 400),
            Err(e) => json_err(400, format!("invalid tx inspect payload: {e}")),
        },
        ("GET", "/api/harnesses") => (
            200,
            serde_json::to_string(&detect_acp_harnesses()).unwrap_or_else(|_| "[]".to_string()),
        ),
        ("GET", "/api/handoffs") => json_res(list_handoffs_in(state), 400),
        ("POST", "/api/handoffs") => match serde_json::from_str::<HttpCreateHandoffPayload>(body) {
            Ok(p) => json_res(create_handoff_in(state, &p.to_harness, &p.goal), 400),
            Err(e) => json_err(400, format!("invalid handoff payload: {e}")),
        },
        ("POST", "/api/tx/rollback") => match serde_json::from_str::<HttpRollbackTxPayload>(body) {
            Ok(p) => json_res(rollback_tx_in(state, &p.tx_id), 400),
            Err(e) => json_err(400, format!("invalid rollback payload: {e}")),
        },
        ("POST", "/api/git/commit") => match serde_json::from_str::<HttpCommitPayload>(body) {
            Ok(p) => json_res(
                commit_changes_in(state, &p.message)
                    .map(|msg| serde_json::json!({ "message": msg })),
                400,
            ),
            Err(e) => json_err(400, format!("invalid commit payload: {e}")),
        },
        ("POST", "/api/chat") => match serde_json::from_str::<HttpChatPayload>(body) {
            Ok(payload) => json_res(execute_agent_turn(state, &payload.prompt), 400),
            Err(e) => json_err(400, format!("invalid chat payload: {e}")),
        },
        ("POST", "/api/factory/run") => match serde_json::from_str::<HttpFactoryPayload>(body) {
            Ok(payload) => json_res(execute_factory_task_sync(state, &payload.task_kind), 400),
            Err(e) => json_err(400, format!("invalid factory payload: {e}")),
        },
        ("GET", "/api/provider") => json_res(
            state
                .provider
                .lock()
                .map(|p| p.clone())
                .map_err(|_| "provider lock poisoned".to_string()),
            500,
        ),
        ("POST", "/api/provider") => match serde_json::from_str::<HttpProviderPayload>(body) {
            Ok(p) => json_res(
                configure_provider_on(state, p.protocol, p.model_id, p.base_url, p.api_key),
                400,
            ),
            Err(e) => json_err(400, format!("invalid provider payload: {e}")),
        },
        ("GET", "/api/dots") => json_res(list_dots_value(state), 500),
        ("POST", "/api/dots/spawn") => match serde_json::from_str::<HttpSpawnDotPayload>(body) {
            Ok(p) => json_res(
                spawn_dot_value(state, &p.dot_id, &p.name, &p.goal, &p.role),
                400,
            ),
            Err(e) => json_err(400, format!("invalid spawn dot payload: {e}")),
        },
        ("POST", "/api/dots/pause") => match serde_json::from_str::<HttpDotIdPayload>(body) {
            Ok(p) => json_res(pause_dot_value(state, &p.dot_id, &p.reason), 400),
            Err(e) => json_err(400, format!("invalid dot pause payload: {e}")),
        },
        ("POST", "/api/dots/resume") => match serde_json::from_str::<HttpDotIdPayload>(body) {
            Ok(p) => json_res(resume_dot_value(state, &p.dot_id), 400),
            Err(e) => json_err(400, format!("invalid dot resume payload: {e}")),
        },
        ("POST", "/api/dots/redirect") => match serde_json::from_str::<HttpDotIdPayload>(body) {
            Ok(p) => json_res(redirect_dot_value(state, &p.dot_id, &p.instruction), 400),
            Err(e) => json_err(400, format!("invalid dot redirect payload: {e}")),
        },
        ("POST", "/api/dots/approve") => match serde_json::from_str::<HttpDotIdPayload>(body) {
            Ok(p) => json_res(approve_dot_value(state, &p.dot_id), 400),
            Err(e) => json_err(400, format!("invalid dot approve payload: {e}")),
        },
        ("POST", "/api/dots/verify") => match serde_json::from_str::<HttpDotIdPayload>(body) {
            Ok(p) => json_res(verify_dot_value(state, &p.dot_id), 400),
            Err(e) => json_err(400, format!("invalid dot verify payload: {e}")),
        },
        ("GET", "/api/plugins/verticals") => json_res(list_vertical_plugins_value(state), 500),
        ("POST", "/api/plugins/verticals/toggle") => {
            match serde_json::from_str::<HttpToggleVerticalPayload>(body) {
                Ok(p) => json_res(
                    toggle_vertical_plugin_value(state, &p.pack_id, p.enabled),
                    400,
                ),
                Err(e) => json_err(400, format!("invalid vertical toggle payload: {e}")),
            }
        }
        ("GET", "/api/browser/status") => json_ok(&browser_status_value()),
        ("POST", "/api/browser/check-url") => {
            match serde_json::from_str::<HttpCheckUrlPayload>(body) {
                Ok(p) => json_ok(&check_browser_url_value(&p.url)),
                Err(e) => json_err(400, format!("invalid check-url payload: {e}")),
            }
        }
        ("POST", "/api/browser/sanitize") => {
            match serde_json::from_str::<HttpSanitizeHtmlPayload>(body) {
                Ok(p) => json_ok(&sanitize_browser_html_value(&p.html)),
                Err(e) => json_err(400, format!("invalid sanitize payload: {e}")),
            }
        }
        ("GET", "/api/flags") => json_res(
            state
                .feature_flags
                .lock()
                .map(|f| f.clone())
                .map_err(|_| "flags lock poisoned".to_string()),
            500,
        ),
        ("POST", "/api/flags") => match serde_json::from_str::<HttpSetFlagPayload>(body) {
            Ok(p) => json_res(set_feature_flag_on(state, p.key.trim(), p.enabled), 400),
            Err(e) => json_err(400, format!("invalid flag payload: {e}")),
        },
        _ => json_err(404, format!("unknown route: {method} {path}")),
    }
}

fn serve_loopback_connection(mut stream: TcpStream, state: &DesktopState) {
    let Ok(reader_stream) = stream.try_clone() else {
        return;
    };
    let mut reader = BufReader::new(reader_stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.is_empty() {
        return;
    }
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("/");

    let mut content_length = 0usize;
    let mut bearer_token: Option<String> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0).min(64 * 1024);
            } else if k.trim().eq_ignore_ascii_case("authorization")
                && let Some(tok) = v.trim().strip_prefix("Bearer ")
            {
                bearer_token = Some(tok.trim().to_string());
            }
        }
    }

    let mut body_buf = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body_buf).is_err() {
        return;
    }
    let body = String::from_utf8_lossy(&body_buf);
    let (status, json_body) =
        handle_loopback_http_with_auth(state, method, target, &body, bearer_token.as_deref());
    let status_text = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        404 => "Not Found",
        _ => "Internal Server Error",
    };
    let content_type = if target.starts_with("/api/events") && status == 200 {
        "text/event-stream"
    } else {
        "application/json"
    };
    let resp = format!(
        "HTTP/1.1 {status} {status_text}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{json_body}",
        json_body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
}

fn start_loopback_bridge(state: Arc<DesktopState>) {
    std::thread::spawn(move || {
        let Ok(listener) = TcpListener::bind("127.0.0.1:47120") else {
            return;
        };
        for stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(10)));
            let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(10)));
            let st = Arc::clone(&state);
            std::thread::spawn(move || serve_loopback_connection(stream, &st));
        }
    });
}

fn write_bridge_token_file(token: &str) {
    if let Some(dir) = resolve_local_data_dir() {
        let _ = fs::create_dir_all(&dir);
        let _ = fs::write(dir.join("bridge.token"), token.as_bytes());
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let shared_state = Arc::new(DesktopState::default());
    load_studio_state(&shared_state);
    write_bridge_token_file(&shared_state.bridge_token);
    start_loopback_bridge(Arc::clone(&shared_state));
    tauri::Builder::default()
        .manage(shared_state)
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
            select_session,
            set_feature_flag,
            run_factory_task,
            get_panoptikon_scan,
            get_panoptikon_exports,
            get_panoptikon_policy,
            set_panoptikon_policy,
            get_panoptikon_ledger,
            get_panoptikon_pins,
            pin_panoptikon_file,
            get_panoptikon_ignore,
            save_panoptikon_ignore,
            get_git_review,
            commit_reviewed_changes,
            list_patch_transactions,
            inspect_patch_transaction,
            rollback_patch_transaction,
            list_acp_harnesses,
            list_harness_handoffs,
            create_harness_handoff,
            list_dots,
            spawn_dot,
            pause_dot,
            resume_dot,
            redirect_dot,
            approve_dot_takeover,
            verify_dot_log,
            list_vertical_plugins,
            toggle_vertical_plugin,
            get_browser_status,
            check_browser_url,
            sanitize_browser_html,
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

    #[test]
    fn loopback_http_routes_cockpit_factory_and_provider() {
        let state = DesktopState::default();
        let (code, body) = handle_loopback_http(&state, "GET", "/api/cockpit", "");
        assert_eq!(code, 200);
        assert!(body.contains("panel_count"));

        let (code_f, body_f) = handle_loopback_http(
            &state,
            "POST",
            "/api/factory/run",
            r#"{"task_kind":"chaos_probe"}"#,
        );
        assert_eq!(code_f, 200);
        assert!(body_f.contains("chaos_probe"));

        let (code_p, body_p) = handle_loopback_http(
            &state,
            "POST",
            "/api/provider",
            r#"{"protocol":"ollama","model_id":"qwen2.5-coder:7b","base_url":"http://127.0.0.1:11434/v1"}"#,
        );
        assert_eq!(code_p, 200);
        assert!(body_p.contains("qwen2.5-coder:7b"));
    }

    #[test]
    fn studio_state_persists_and_loads_without_secrets() {
        let tmp = std::env::temp_dir().join("pandora_desktop_persist_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();

        let state = DesktopState::default();
        *state.workspace_root.lock().unwrap() = tmp.clone();
        configure_provider_on(
            &state,
            "openai".to_string(),
            "gpt-4o-mini".to_string(),
            "https://api.openai.com/v1".to_string(),
            "sk-secret-value".to_string(),
        )
        .unwrap();

        let raw = fs::read_to_string(tmp.join(".pandora").join("studio_state.json")).unwrap();
        assert!(!raw.contains("sk-secret-value"));
        assert!(raw.contains("gpt-4o-mini"));

        let reloaded = DesktopState::default();
        *reloaded.workspace_root.lock().unwrap() = tmp.clone();
        load_studio_state(&reloaded);
        assert_eq!(reloaded.provider.lock().unwrap().model_id, "gpt-4o-mini");
        assert!(reloaded.provider.lock().unwrap().api_key.is_empty());

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn real_tcp_loopback_enforces_bearer_auth_and_serves_status() {
        let state = Arc::new(DesktopState::default());
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server_state = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().take(2).flatten() {
                serve_loopback_connection(stream, &server_state);
            }
        });

        let mut unauth = TcpStream::connect(addr).unwrap();
        unauth
            .write_all(
                b"POST /api/factory/run HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 27\r\n\r\n{\"task_kind\":\"chaos_probe\"}",
            )
            .unwrap();
        let mut unauth_resp = String::new();
        unauth.read_to_string(&mut unauth_resp).unwrap();
        assert!(unauth_resp.starts_with("HTTP/1.1 401 Unauthorized"));

        let payload = r#"{"task_kind":"chaos_probe"}"#;
        let req = format!(
            "POST /api/factory/run HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n{}",
            state.bridge_token,
            payload.len(),
            payload
        );
        let mut authed = TcpStream::connect(addr).unwrap();
        authed.write_all(req.as_bytes()).unwrap();
        let mut authed_resp = String::new();
        authed.read_to_string(&mut authed_resp).unwrap();
        assert!(authed_resp.starts_with("HTTP/1.1 200 OK"));
        assert!(authed_resp.contains("chaos_probe"));
    }

    #[test]
    fn loopback_supports_sessions_sse_file_rw_and_git_review() {
        let tmp = std::env::temp_dir().join("pandora_desktop_sse_file_test");
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let sample = tmp.join("note.txt");
        fs::write(&sample, b"hello").unwrap();

        let state = DesktopState::default();
        *state.workspace_root.lock().unwrap() = tmp.clone();

        let (c_sess, b_sess) = handle_loopback_http(
            &state,
            "POST",
            "/api/sessions",
            r#"{"session_id":"sprint-1"}"#,
        );
        assert_eq!(c_sess, 200);
        assert!(b_sess.contains("sprint-1"));

        let (c_sse, b_sse) = handle_loopback_http(&state, "GET", "/api/events", "");
        assert_eq!(c_sse, 200);
        assert!(b_sse.contains("data:"));
        assert!(b_sse.contains("sprint-1"));

        let (c_rf, b_rf) =
            handle_loopback_http(&state, "GET", "/api/workspace/file?relPath=note.txt", "");
        assert_eq!(c_rf, 200);
        assert!(b_rf.contains("hello"));

        let (c_wf, _) = handle_loopback_http(
            &state,
            "POST",
            "/api/workspace/file",
            r#"{"rel_path":"note.txt","content":"updated"}"#,
        );
        assert_eq!(c_wf, 200);
        assert_eq!(fs::read_to_string(&sample).unwrap(), "updated");

        let (c_trav, _) = handle_loopback_http(
            &state,
            "GET",
            "/api/workspace/file?relPath=../secret.txt",
            "",
        );
        assert_eq!(c_trav, 400);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn dots_plugins_and_browser_bridge_routes_work_end_to_end() {
        let tmp =
            std::env::temp_dir().join(format!("pandora_desktop_dots_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let state = DesktopState::default();
        *state.workspace_root.lock().unwrap() = tmp.clone();

        let (c_list, b_list) = handle_loopback_http(&state, "GET", "/api/dots", "");
        assert_eq!(c_list, 200);
        assert!(b_list.contains("\"count\":0"));

        // Blank name/goal rejected with 400
        let (c_bad, _) = handle_loopback_http(
            &state,
            "POST",
            "/api/dots/spawn",
            r#"{"name":"  ","goal":""}"#,
        );
        assert_eq!(c_bad, 400);

        // Spawn -> Pause -> Resume -> Verify flight log
        let (c_spawn, b_spawn) = handle_loopback_http(
            &state,
            "POST",
            "/api/dots/spawn",
            r#"{"dot_id":"dot-alpha","name":"Alpha","goal":"Audit code"}"#,
        );
        assert_eq!(c_spawn, 200);
        assert!(b_spawn.contains("dot-alpha"));

        let (c_pause, b_pause) = handle_loopback_http(
            &state,
            "POST",
            "/api/dots/pause",
            r#"{"dot_id":"dot-alpha","reason":"review"}"#,
        );
        assert_eq!(c_pause, 200);
        assert!(b_pause.contains("paused"));

        let (c_resume, b_resume) = handle_loopback_http(
            &state,
            "POST",
            "/api/dots/resume",
            r#"{"dot_id":"dot-alpha"}"#,
        );
        assert_eq!(c_resume, 200);
        assert!(b_resume.contains("dot-alpha"));

        let (c_verify, b_verify) = handle_loopback_http(
            &state,
            "POST",
            "/api/dots/verify",
            r#"{"dot_id":"dot-alpha"}"#,
        );
        assert_eq!(c_verify, 200);
        assert!(b_verify.contains("\"valid\":true"));

        // Vertical plugins list + toggle
        let (c_packs, b_packs) = handle_loopback_http(&state, "GET", "/api/plugins/verticals", "");
        assert_eq!(c_packs, 200);
        assert!(b_packs.contains("engineering"));

        let (c_tog, b_tog) = handle_loopback_http(
            &state,
            "POST",
            "/api/plugins/verticals/toggle",
            r#"{"pack_id":"engineering","enabled":false}"#,
        );
        assert_eq!(c_tog, 200);
        assert!(b_tog.contains("\"enabled\":false"));

        // Gecko browser status + URL validation (clearnet + SSRF blocked) + sanitize
        let (c_br, b_br) = handle_loopback_http(&state, "GET", "/api/browser/status", "");
        assert_eq!(c_br, 200);
        assert!(b_br.contains("tor_socks_port"));

        let (c_ok_url, b_ok_url) = handle_loopback_http(
            &state,
            "POST",
            "/api/browser/check-url",
            r#"{"url":"https://example.com"}"#,
        );
        assert_eq!(c_ok_url, 200);
        assert!(b_ok_url.contains("\"allowed\":true"));

        let (c_ssrf, b_ssrf) = handle_loopback_http(
            &state,
            "POST",
            "/api/browser/check-url",
            r#"{"url":"http://127.0.0.1:8080/admin"}"#,
        );
        assert_eq!(c_ssrf, 200);
        assert!(b_ssrf.contains("\"allowed\":false"));

        let (c_san, b_san) = handle_loopback_http(
            &state,
            "POST",
            "/api/browser/sanitize",
            r#"{"html":"<h1>Hi</h1><script>alert(1)</script><p>Safe</p>"}"#,
        );
        assert_eq!(c_san, 200);
        assert!(b_san.contains("Safe"));
        assert!(!b_san.contains("alert(1)"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn flags_validation_and_write_limit_enforced() {
        let tmp = std::env::temp_dir().join(format!(
            "pandora_desktop_guards_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let state = DesktopState::default();
        *state.workspace_root.lock().unwrap() = tmp.clone();

        // Short Dot name / goal rejected server-side with 400
        let (c_short, b_short) = handle_loopback_http(
            &state,
            "POST",
            "/api/dots/spawn",
            r#"{"name":"A","goal":"Run check"}"#,
        );
        assert_eq!(c_short, 400);
        assert!(b_short.contains("at least 2 characters"));

        let (c_goal, b_goal) = handle_loopback_http(
            &state,
            "POST",
            "/api/dots/spawn",
            r#"{"name":"Alpha","goal":"go"}"#,
        );
        assert_eq!(c_goal, 400);
        assert!(b_goal.contains("at least 3 characters"));

        // Feature flags GET / POST toggle
        let (c_fg, b_fg) = handle_loopback_http(&state, "GET", "/api/flags", "");
        assert_eq!(c_fg, 200);
        assert!(b_fg.contains("\"jepa_surprise_gating\":true"));

        let (c_fp, b_fp) = handle_loopback_http(
            &state,
            "POST",
            "/api/flags",
            r#"{"key":"jepa_surprise_gating","enabled":false}"#,
        );
        assert_eq!(c_fp, 200);
        assert!(b_fp.contains("\"jepa_surprise_gating\":false"));

        // Unknown flag rejected
        let (c_fu, _) = handle_loopback_http(
            &state,
            "POST",
            "/api/flags",
            r#"{"key":"does_not_exist","enabled":true}"#,
        );
        assert_eq!(c_fu, 400);

        // > 5 MB workspace write rejected
        let oversized = "x".repeat(5 * 1024 * 1024 + 1);
        let write_err = write_file_in(&state, "huge.txt", &oversized).unwrap_err();
        assert!(write_err.contains("5 MB"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn panoptikon_loopback_scan_returns_all_31_modules() {
        let tmp = std::env::temp_dir().join(format!(
            "pandora_desktop_panoptikon_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let state = DesktopState::default();
        *state.workspace_root.lock().unwrap() = tmp.clone();

        let (code, body) = handle_loopback_http(&state, "GET", "/api/panoptikon/scan", "");
        assert_eq!(code, 200);
        let parsed: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(parsed["total_modules"], 31);
        assert_eq!(parsed["panoptes_score"], 1000);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn panoptikon_policy_and_ledger_loopback_routes_enforce_moloch_lock() {
        let tmp = std::env::temp_dir().join(format!(
            "pandora_desktop_panoptikon_policy_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let state = DesktopState::default();
        *state.workspace_root.lock().unwrap() = tmp.clone();

        let (code, body) = handle_loopback_http(&state, "GET", "/api/panoptikon/policy", "");
        assert_eq!(code, 200);
        let pol: serde_json::Value = serde_json::from_str(&body).unwrap();
        assert_eq!(pol["modules"].as_array().map(Vec::len), Some(31));
        assert_eq!(pol["moloch_locked"], true);

        // Attempting to disable MOLOCH must fail closed with HTTP 400
        let (bad_code, _) = handle_loopback_http(
            &state,
            "POST",
            "/api/panoptikon/policy",
            r#"{"module":"moloch","enabled":false}"#,
        );
        assert_eq!(bad_code, 400);

        // Disabling a non-locked module persists and reflects in GET
        let (ok_code, ok_body) = handle_loopback_http(
            &state,
            "POST",
            "/api/panoptikon/policy",
            r#"{"module":"atlas-weight","enabled":false}"#,
        );
        assert_eq!(ok_code, 200);
        let updated: serde_json::Value = serde_json::from_str(&ok_body).unwrap();
        let atlas = updated["modules"]
            .as_array()
            .unwrap()
            .iter()
            .find(|m| m["id"] == "atlas-weight")
            .unwrap();
        assert_eq!(atlas["enabled"], false);

        let (led_code, led_body) =
            handle_loopback_http(&state, "GET", "/api/panoptikon/ledger", "");
        assert_eq!(led_code, 200);
        let ledger: serde_json::Value = serde_json::from_str(&led_body).unwrap();
        assert_eq!(ledger["chain_intact"], true);

        fs::write(tmp.join("AGENTS.md"), "# Invariant").unwrap();
        let (pin_code, pin_body) = handle_loopback_http(
            &state,
            "POST",
            "/api/panoptikon/pins",
            r#"{"rel_path":"AGENTS.md"}"#,
        );
        assert_eq!(pin_code, 200);
        let pin_res: serde_json::Value = serde_json::from_str(&pin_body).unwrap();
        assert_eq!(pin_res["pins"].as_array().unwrap().len(), 1);
        assert!(pin_res["drifts"].as_array().unwrap().is_empty());

        let (ign_code, ign_body) = handle_loopback_http(
            &state,
            "POST",
            "/api/panoptikon/ignore",
            r#"{"content":"code:ATLAS_FILE_GROWTH\n"}"#,
        );
        assert_eq!(ign_code, 200);
        let ign_res: serde_json::Value = serde_json::from_str(&ign_body).unwrap();
        assert_eq!(ign_res["rules_count"], 1);

        let (exp_code, exp_body) =
            handle_loopback_http(&state, "GET", "/api/panoptikon/exports", "");
        assert_eq!(exp_code, 200);
        let exp_res: serde_json::Value = serde_json::from_str(&exp_body).unwrap();
        assert!(exp_res["svg"].as_str().unwrap().contains("<svg"));
        assert!(exp_res["markdown"].as_str().unwrap().contains("PANOPTIKON"));
        assert_eq!(exp_res["sarif"]["version"], "2.1.0");

        let (tx_err_code, _) = handle_loopback_http(
            &state,
            "POST",
            "/api/tx/inspect",
            r#"{"tx_id":"missing-tx"}"#,
        );
        assert_eq!(tx_err_code, 400);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn panoptikon_empty_pins_and_ignore_return_clean_defaults() {
        let tmp = std::env::temp_dir().join(format!(
            "pandora_desktop_empty_pins_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&tmp);
        fs::create_dir_all(&tmp).unwrap();
        let state = DesktopState::new(tmp.clone());

        let (p_code, p_body) = handle_loopback_http(&state, "GET", "/api/panoptikon/pins", "");
        assert_eq!(p_code, 200);
        let p_json: serde_json::Value = serde_json::from_str(&p_body).unwrap();
        assert!(p_json["pins"].as_array().unwrap().is_empty());

        let (i_code, i_body) = handle_loopback_http(&state, "GET", "/api/panoptikon/ignore", "");
        assert_eq!(i_code, 200);
        let i_json: serde_json::Value = serde_json::from_str(&i_body).unwrap();
        assert_eq!(i_json["rules_count"], 0);

        let (pin_err, _) = handle_loopback_http(
            &state,
            "POST",
            "/api/panoptikon/pins",
            r#"{"rel_path":"../outside.txt"}"#,
        );
        assert_eq!(pin_err, 400);

        let big = serde_json::json!({ "content": "a".repeat(70 * 1024) }).to_string();
        let (ign_err, _) = handle_loopback_http(&state, "POST", "/api/panoptikon/ignore", &big);
        assert_eq!(ign_err, 400);

        let _ = fs::remove_dir_all(&tmp);
    }
}
