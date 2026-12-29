use crate::ToolEngine;
use crate::context_engine::ContextEngine;
use crate::cron_engine::handle_cronjob_manage_action;
use crate::google_workspace::{GoogleWorkspaceConfig, handle_google_workspace_tool_action};
use crate::sessions::SessionStore;
use crate::skill_engine::SkillEngine;
use pandora_types::{ContextFragment, TenantId, WorkspaceId};
use serde_json::{Value, json};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

const MAX_WORKSPACE_MEMORY_BYTES: usize = 8 * 1024;

/// Optional scoped runtime context passed to built-in tool dispatchers.
#[derive(Clone, Copy)]
pub struct BuiltinToolContext<'a> {
    pub workspace_root: &'a Path,
    pub now_unix_secs: i64,
    pub session_store: Option<&'a SessionStore>,
    pub tenant_id: Option<&'a TenantId>,
    pub workspace_id: Option<&'a WorkspaceId>,
}

/// Returns a human-readable action description when `tool_name` (and its arguments)
/// performs a state-mutating or external-effect operation that requires operator approval.
pub fn requires_write_approval(tool_name: &str, arguments: &Value) -> Option<&'static str> {
    match tool_name {
        "skill.author" => Some("author workspace skill under .agents/skills/"),
        "memory.write" => Some("update workspace MEMORY.md or USER.md"),
        "google.gmail.send" => Some("send email via Gmail"),
        "google.gmail.reply" => Some("reply to email via Gmail"),
        "google.gmail.draft" => Some("create Gmail draft"),
        "google.gmail.modify_labels" => Some("modify Gmail message labels"),
        "google.calendar.create" => Some("create Google Calendar event"),
        "google.drive.create" => Some("create Google Drive file"),
        "google.docs.create" => Some("create Google Doc"),
        "google.docs.append" => Some("append content to Google Doc"),
        "google.sheets.append" => Some("append rows to Google Sheet"),
        "google.tasks.create" => Some("create Google Task"),
        "cronjob_manage" => {
            let action = arguments
                .get("action")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if matches!(action, "list" | "get" | "status") {
                None
            } else {
                Some("modify scheduled cron jobs")
            }
        }
        _ => None,
    }
}

/// Dispatches built-in runtime tools (`tool.search`, `cronjob_manage`, `google.*`, `verification.visual`)
/// outside `AgentLoop`. Returns `None` when the tool belongs to `ExecutionController` or another specialized handler.
pub fn dispatch_builtin_tool(
    tool_name: &str,
    arguments: &Value,
    tools: &ToolEngine,
    workspace_root: &Path,
    now_unix_secs: i64,
) -> Option<Result<String, String>> {
    dispatch_builtin_tool_with_context(
        tool_name,
        arguments,
        tools,
        &BuiltinToolContext {
            workspace_root,
            now_unix_secs,
            session_store: None,
            tenant_id: None,
            workspace_id: None,
        },
    )
}

/// Dispatches built-in runtime tools with full scoped runtime context (including `SessionStore`).
pub fn dispatch_builtin_tool_with_context(
    tool_name: &str,
    arguments: &Value,
    tools: &ToolEngine,
    ctx: &BuiltinToolContext<'_>,
) -> Option<Result<String, String>> {
    let workspace_root = ctx.workspace_root;
    let now_unix_secs = ctx.now_unix_secs;
    if tool_name == "tool.search" {
        let query = arguments
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let limit = arguments
            .get("limit")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(10);
        let results = tools.search(query, limit);
        return Some(Ok(
            serde_json::to_string_pretty(&results).unwrap_or_else(|_| "[]".to_string())
        ));
    }

    if tool_name == "cronjob_manage" {
        let storage_path = workspace_root
            .join(".pandora")
            .join("cron")
            .join("jobs.json");
        return Some(
            handle_cronjob_manage_action(&storage_path, arguments, now_unix_secs)
                .map(|val| serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string()))
                .map_err(|err| format!("cron error: {err}")),
        );
    }

    if tool_name.starts_with("google.") {
        let token_path = workspace_root.join(".pandora").join("google-token.json");
        return Some(
            handle_google_workspace_tool_action(
                tool_name,
                arguments,
                &GoogleWorkspaceConfig::default(),
                None,
                Some(&token_path),
            )
            .map(|val| serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string()))
            .map_err(|err| format!("google workspace error: {err}")),
        );
    }

    if tool_name == "verification.visual" {
        let width = arguments
            .get("viewport")
            .and_then(|v| v.get("width"))
            .and_then(|v| v.as_u64())
            .unwrap_or(1280) as u32;
        let height = arguments
            .get("viewport")
            .and_then(|v| v.get("height"))
            .and_then(|v| v.as_u64())
            .unwrap_or(720) as u32;
        let mut server = crate::mock_cdp::MockCdpServer::new(width, height);
        if let Some(url) = arguments.get("url").and_then(|v| v.as_str()) {
            server.navigate(url);
        } else if let Some(html) = arguments.get("html").and_then(|v| v.as_str()) {
            server.navigate(html);
        }
        let steps: Vec<pandora_harnesses::verification::VisualStep> = arguments
            .get("steps")
            .and_then(|sv| serde_json::from_value(sv.clone()).ok())
            .unwrap_or_default();
        return Some(match server.execute_visual_steps(&steps) {
            Ok(mut report) => {
                for s in &mut report.screenshots {
                    if s.base64_png.len() > 512 {
                        s.base64_png = format!(
                            "<base64_png: {} bytes, sha256: {}>",
                            s.base64_png.len(),
                            s.sha256
                        );
                    }
                }
                Ok(serde_json::to_string_pretty(&report).unwrap_or_else(|_| "{}".to_string()))
            }
            Err(err) => Err(format!("visual verification error: {err}")),
        });
    }

    if tool_name == "session.search" {
        let query = arguments
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let limit = arguments
            .get("limit")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize)
            .unwrap_or(10);
        let (Some(store), Some(tenant_id), Some(workspace_id)) =
            (ctx.session_store, ctx.tenant_id, ctx.workspace_id)
        else {
            return Some(Err(
                "session.search unavailable: no scoped session store".to_string()
            ));
        };
        return Some(
            store
                .search_transcripts(tenant_id, workspace_id, query, limit)
                .map(|hits| {
                    serde_json::to_string_pretty(&json!({
                        "hits": hits,
                        "count": hits.len()
                    }))
                    .unwrap_or_else(|_| "{}".to_string())
                })
                .map_err(|err| format!("session search error: {err}")),
        );
    }

    if tool_name == "skill.author" {
        let id = arguments.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let name = arguments.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let description = arguments
            .get("description")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let body = arguments.get("body").and_then(|v| v.as_str()).unwrap_or("");
        return Some(
            SkillEngine::author_project_skill(workspace_root, id, name, description, body)
                .map(|record| {
                    serde_json::to_string_pretty(&json!({
                        "status": "authored_disabled",
                        "id": record.manifest().id().as_str(),
                        "state": record.state().as_str(),
                        "path": record.root().join("SKILL.md")
                    }))
                    .unwrap_or_else(|_| "{}".to_string())
                })
                .map_err(|err| format!("skill author error: {err:?}")),
        );
    }

    if tool_name == "memory.read" {
        let target = arguments
            .get("target")
            .and_then(|v| v.as_str())
            .unwrap_or("both");
        return Some(read_workspace_memory(workspace_root, target));
    }

    if tool_name == "memory.write" {
        let target = arguments
            .get("target")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let content = arguments
            .get("content")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let mode = arguments
            .get("mode")
            .and_then(|v| v.as_str())
            .unwrap_or("replace");
        return Some(write_workspace_memory(
            workspace_root,
            target,
            content,
            mode,
        ));
    }

    None
}

fn memory_file_path(workspace_root: &Path, target: &str) -> Result<PathBuf, String> {
    let filename = match target {
        "memory" => "MEMORY.md",
        "user" => "USER.md",
        other => return Err(format!("invalid memory target '{other}'")),
    };
    let pandora_dir = workspace_root.join(".pandora");
    if let Ok(meta) = fs::symlink_metadata(&pandora_dir)
        && meta.file_type().is_symlink()
    {
        return Err("symlink rejected for .pandora directory".to_string());
    }
    Ok(pandora_dir.join(filename))
}

fn read_bounded_memory_file(path: &Path) -> Result<String, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        Err(err) => return Err(format!("memory read error: {err}")),
    };
    if meta.file_type().is_symlink() {
        return Err("symlink rejected for memory file".to_string());
    }
    if !meta.is_file() {
        return Err("memory path is not a regular file".to_string());
    }
    if meta.len() > MAX_WORKSPACE_MEMORY_BYTES as u64 {
        return Err(format!(
            "memory file exceeds {MAX_WORKSPACE_MEMORY_BYTES} byte limit"
        ));
    }
    fs::read_to_string(path).map_err(|err| format!("memory read error: {err}"))
}

fn read_workspace_memory(workspace_root: &Path, target: &str) -> Result<String, String> {
    let val = match target {
        "memory" => {
            let content = read_bounded_memory_file(&memory_file_path(workspace_root, "memory")?)?;
            json!({ "memory": content })
        }
        "user" => {
            let content = read_bounded_memory_file(&memory_file_path(workspace_root, "user")?)?;
            json!({ "user": content })
        }
        "both" => {
            let memory = read_bounded_memory_file(&memory_file_path(workspace_root, "memory")?)?;
            let user = read_bounded_memory_file(&memory_file_path(workspace_root, "user")?)?;
            json!({ "memory": memory, "user": user })
        }
        other => return Err(format!("invalid memory target '{other}'")),
    };
    Ok(serde_json::to_string_pretty(&val).unwrap_or_else(|_| "{}".to_string()))
}

fn contains_secret_like_token(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    lower.contains("-----begin ")
        || lower.contains("sk-")
        || lower.contains("ghp_")
        || lower.contains("aiza")
        || lower.contains("xoxb-")
        || lower.contains("bearer ")
}

fn write_workspace_memory(
    workspace_root: &Path,
    target: &str,
    content: &str,
    mode: &str,
) -> Result<String, String> {
    let path = memory_file_path(workspace_root, target)?;
    let cleaned: String = content
        .replace("\r\n", "\n")
        .chars()
        .filter(|c| *c == '\n' || *c == '\t' || !c.is_control())
        .collect();
    if cleaned.trim().is_empty() {
        return Err("memory content cannot be empty".to_string());
    }
    if contains_secret_like_token(&cleaned) {
        return Err("memory write rejected: secret-like token detected".to_string());
    }
    let next_content = match mode {
        "replace" => cleaned,
        "append" => {
            let existing = read_bounded_memory_file(&path)?;
            if existing.trim().is_empty() {
                cleaned
            } else {
                format!("{}\n{}", existing.trim_end(), cleaned)
            }
        }
        other => return Err(format!("invalid memory write mode '{other}'")),
    };
    if next_content.len() > MAX_WORKSPACE_MEMORY_BYTES {
        return Err(format!(
            "memory file would exceed {MAX_WORKSPACE_MEMORY_BYTES} byte limit"
        ));
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("memory dir error: {err}"))?;
    }
    let mut file = atomic_write_file::AtomicWriteFile::open(&path)
        .map_err(|err| format!("memory write error: {err}"))?;
    file.write_all(next_content.as_bytes())
        .map_err(|err| format!("memory write error: {err}"))?;
    file.commit()
        .map_err(|err| format!("memory write error: {err}"))?;
    Ok(serde_json::to_string_pretty(&json!({
        "status": "updated",
        "target": target,
        "bytes": next_content.len()
    }))
    .unwrap_or_else(|_| "{}".to_string()))
}

/// Loads validated `.pandora/feature_map.json` context fragments from the first matching root.
pub fn load_feature_map_fragments(candidate_roots: &[PathBuf], task: &str) -> Vec<ContextFragment> {
    for root in candidate_roots {
        let map_path = root.join(".pandora/feature_map.json");
        if map_path.is_file()
            && let Ok(bytes) = std::fs::read(&map_path)
            && let Ok(map) = serde_json::from_slice::<pandora_types::FeatureMap>(&bytes)
            && map.validate().is_ok()
        {
            return ContextEngine::fragments_from_feature_map(&map, task);
        }
    }
    Vec::new()
}

/// Project-local guidance discovered from `AGENTS.md` and `.agents/skills/`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProjectGuidance {
    pub id: &'static str,
    pub source_tag: &'static str,
    pub label: &'static str,
    pub content: String,
}

/// Loads bounded `AGENTS.md` and `.agents/skills/` guidance from the first matching root.
pub fn load_project_guidance(candidate_roots: &[PathBuf]) -> Vec<ProjectGuidance> {
    let mut out = Vec::new();
    for root in candidate_roots {
        if let Ok(Some(agents_md)) = SkillEngine::load_project_agents_md(root) {
            out.push(ProjectGuidance {
                id: "project.agents_md",
                source_tag: "agents_md",
                label: "AGENTS.md",
                content: agents_md,
            });
            break;
        }
    }
    for root in candidate_roots {
        if let Ok(Some(skill_engine)) = SkillEngine::discover_project_skills(root)
            && let Ok(Some(skill_ctx)) = skill_engine.active_context()
        {
            out.push(ProjectGuidance {
                id: "project.agents_skills",
                source_tag: "agents_skills",
                label: ".agents/skills",
                content: skill_ctx,
            });
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dispatch_builtin_tool_handles_tool_search_and_ignores_workspace_read() {
        let tools = ToolEngine::with_builtins();
        let dir = crate::test_support::new_temp_dir("tool_dispatch_test").unwrap();

        let search = dispatch_builtin_tool(
            "tool.search",
            &json!({"query": "google.gmail", "limit": 5}),
            &tools,
            &dir,
            0,
        )
        .unwrap()
        .unwrap();
        assert!(search.contains("google.gmail.list"));

        assert!(dispatch_builtin_tool("workspace.read", &json!({}), &tools, &dir, 0).is_none());
    }

    #[test]
    fn load_project_guidance_reads_agents_md() {
        let dir = crate::test_support::new_temp_dir("guidance_dispatch_test").unwrap();
        std::fs::write(dir.join("AGENTS.md"), "# Rules\nAlways test.\n").unwrap();
        let loaded = load_project_guidance(&[dir]);
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].id, "project.agents_md");
        assert!(loaded[0].content.contains("Always test."));
    }

    #[test]
    fn skill_author_creates_disabled_skill_and_requires_approval() {
        let tools = ToolEngine::with_builtins();
        let dir = crate::test_support::new_temp_dir("skill_author_test").unwrap();
        assert!(requires_write_approval("skill.author", &json!({})).is_some());

        let res = dispatch_builtin_tool(
            "skill.author",
            &json!({
                "id": "deploy-check",
                "name": "Deploy Check",
                "description": "Verify deploy invariants",
                "body": "# Checklist\nRun cargo test."
            }),
            &tools,
            &dir,
            0,
        )
        .unwrap()
        .unwrap();
        assert!(res.contains("authored_disabled"));

        let inspected = SkillEngine::inspect_project_skills(&dir).unwrap();
        assert_eq!(inspected.len(), 1);
        assert_eq!(inspected[0].state().as_str(), "disabled");
    }

    #[test]
    fn memory_read_and_write_enforce_bounds_and_reject_secrets() {
        let tools = ToolEngine::with_builtins();
        let dir = crate::test_support::new_temp_dir("memory_tool_test").unwrap();
        assert!(requires_write_approval("memory.write", &json!({})).is_some());
        assert!(requires_write_approval("memory.read", &json!({})).is_none());

        let err = dispatch_builtin_tool(
            "memory.write",
            &json!({"target": "memory", "content": "token sk-secret123"}),
            &tools,
            &dir,
            0,
        )
        .unwrap()
        .unwrap_err();
        assert!(err.contains("secret-like"));

        dispatch_builtin_tool(
            "memory.write",
            &json!({"target": "user", "content": "Prefers Banglish responses", "mode": "replace"}),
            &tools,
            &dir,
            0,
        )
        .unwrap()
        .unwrap();
        let read =
            dispatch_builtin_tool("memory.read", &json!({"target": "both"}), &tools, &dir, 0)
                .unwrap()
                .unwrap();
        assert!(read.contains("Prefers Banglish responses"));
    }

    #[test]
    fn session_search_is_scoped_by_tenant_and_workspace() {
        let tools = ToolEngine::with_builtins();
        let dir = crate::test_support::new_temp_dir("session_search_test").unwrap();
        let store = SessionStore::open(dir.join("sessions.db")).unwrap();
        let principal = pandora_types::PrincipalId::new("op-1").unwrap();
        let tenant = pandora_types::TenantId::new("tenant-a").unwrap();
        let ws_a = pandora_types::WorkspaceId::new("ws-a").unwrap();
        let ws_b = pandora_types::WorkspaceId::new("ws-b").unwrap();

        let s_a = pandora_types::Session::new(
            pandora_types::SessionId::new("sess-a").unwrap(),
            principal.clone(),
            tenant.clone(),
            ws_a.clone(),
            pandora_types::Timestamp::from_unix_seconds(100),
        );
        let s_b = pandora_types::Session::new(
            pandora_types::SessionId::new("sess-b").unwrap(),
            principal.clone(),
            tenant.clone(),
            ws_b.clone(),
            pandora_types::Timestamp::from_unix_seconds(100),
        );
        store.create(&s_a).unwrap();
        store.create(&s_b).unwrap();
        store
            .save_agent_transcript(
                s_a.id(),
                &principal,
                &tenant,
                &ws_a,
                &[pandora_provider::ChatMessage::user("fix tropical lattice bug").unwrap()],
            )
            .unwrap();
        store
            .save_agent_transcript(
                s_b.id(),
                &principal,
                &tenant,
                &ws_b,
                &[pandora_provider::ChatMessage::user("tropical lattice secret in ws_b").unwrap()],
            )
            .unwrap();

        let out = dispatch_builtin_tool_with_context(
            "session.search",
            &json!({"query": "tropical lattice", "limit": 5}),
            &tools,
            &BuiltinToolContext {
                workspace_root: &dir,
                now_unix_secs: 100,
                session_store: Some(&store),
                tenant_id: Some(&tenant),
                workspace_id: Some(&ws_a),
            },
        )
        .unwrap()
        .unwrap();
        assert!(out.contains("sess-a"));
        assert!(!out.contains("sess-b"));
    }
}
