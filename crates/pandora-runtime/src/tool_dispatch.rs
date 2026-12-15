use crate::ToolEngine;
use crate::cron_engine::handle_cronjob_manage_action;
use crate::google_workspace::{GoogleWorkspaceConfig, handle_google_workspace_tool_action};
use crate::skill_engine::SkillEngine;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// Dispatches built-in runtime tools (`tool.search`, `cronjob_manage`, `google.*`) outside `AgentLoop`.
/// Returns `None` when the tool belongs to `ExecutionController` or another specialized handler.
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

    None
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
