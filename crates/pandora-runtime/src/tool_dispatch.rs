use crate::ToolEngine;
use crate::context_engine::ContextEngine;
use crate::cron_engine::handle_cronjob_manage_action;
use crate::google_workspace::{GoogleWorkspaceConfig, handle_google_workspace_tool_action};
use crate::skill_engine::SkillEngine;
use pandora_types::ContextFragment;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Returns a human-readable action description when `tool_name` (and its arguments)
/// performs a state-mutating or external-effect operation that requires operator approval.
pub fn requires_write_approval(tool_name: &str, arguments: &Value) -> Option<&'static str> {
    match tool_name {
        "google.gmail.send" => Some("send email via Gmail"),
        "google.calendar.create" => Some("create Google Calendar event"),
        "google.docs.create" => Some("create Google Doc"),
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

    None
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
}
