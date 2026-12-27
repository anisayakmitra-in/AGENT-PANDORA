//! Pure-Rust ACP (Agent Client Protocol) harness specification & local CLI
//! discovery using pure Rust metadata specs (no Node.js plugin workers).

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcpHarnessSpec {
    pub id: String,
    pub official_plugin_id: String,
    pub archived_plugin_id: Option<String>,
    pub display_name: String,
    pub cli_binary: String,
    pub protocol: String,
    pub supports_standalone_provider: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct AcpHarnessStatus {
    pub spec: AcpHarnessSpec,
    pub installed: bool,
    pub masked_path: Option<String>,
}

/// Built-in specs for supported ACP harnesses.
pub fn builtin_acp_harnesses() -> Vec<AcpHarnessSpec> {
    vec![
        AcpHarnessSpec {
            id: "agy".to_string(),
            official_plugin_id: "pandora-antigravity-acp".to_string(),
            archived_plugin_id: Some("agy-acp".to_string()),
            display_name: "Antigravity".to_string(),
            cli_binary: "agy".to_string(),
            protocol: "acp".to_string(),
            supports_standalone_provider: true,
        },
        AcpHarnessSpec {
            id: "dsh".to_string(),
            official_plugin_id: "dsh-acp".to_string(),
            archived_plugin_id: Some("dsh-legacy-acp".to_string()),
            display_name: "DeepSeek Harness".to_string(),
            cli_binary: "dsh".to_string(),
            protocol: "acp".to_string(),
            supports_standalone_provider: true,
        },
        AcpHarnessSpec {
            id: "grok".to_string(),
            official_plugin_id: "grok-acp".to_string(),
            archived_plugin_id: None,
            display_name: "Grok CLI".to_string(),
            cli_binary: "grok".to_string(),
            protocol: "acp".to_string(),
            supports_standalone_provider: false,
        },
        AcpHarnessSpec {
            id: "kiro".to_string(),
            official_plugin_id: "kiro-acp".to_string(),
            archived_plugin_id: None,
            display_name: "Kiro CLI".to_string(),
            cli_binary: "kiro".to_string(),
            protocol: "acp".to_string(),
            supports_standalone_provider: false,
        },
    ]
}

/// Masks a user's home directory prefix as `~` so logs never leak usernames.
pub fn mask_home_path(raw: &str, home_dir: Option<&str>) -> String {
    if let Some(home) = home_dir
        && !home.is_empty()
        && let Some(rest) = raw.strip_prefix(home)
    {
        return format!("~{rest}");
    }
    raw.to_string()
}

/// Resolves archived standalone plugin IDs to their active official ID.
pub fn resolve_official_plugin_id(id: &str) -> String {
    for spec in builtin_acp_harnesses() {
        if spec.archived_plugin_id.as_deref() == Some(id) {
            return spec.official_plugin_id;
        }
    }
    id.to_string()
}

/// Detects locally installed ACP harness binaries from `PATH` without spawning processes.
pub fn detect_acp_harnesses() -> Vec<AcpHarnessStatus> {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    let home = std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok();
    let exts: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat", ""]
    } else {
        &[""]
    };

    builtin_acp_harnesses()
        .into_iter()
        .map(|spec| {
            let mut found = None;
            'outer: for dir in std::env::split_paths(&path_var) {
                for ext in exts {
                    let candidate = dir.join(format!("{}{ext}", spec.cli_binary));
                    if Path::new(&candidate).is_file() {
                        found = Some(mask_home_path(
                            &candidate.to_string_lossy(),
                            home.as_deref(),
                        ));
                        break 'outer;
                    }
                }
            }
            AcpHarnessStatus {
                spec,
                installed: found.is_some(),
                masked_path: found,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_home_and_maps_archived_plugin_ids() {
        assert_eq!(
            mask_home_path("/home/alice/.local/bin/agy", Some("/home/alice")),
            "~/.local/bin/agy"
        );
        assert_eq!(
            resolve_official_plugin_id("agy-acp"),
            "pandora-antigravity-acp"
        );
        assert_eq!(resolve_official_plugin_id("grok-acp"), "grok-acp");
        assert!(builtin_acp_harnesses().len() == 4);
    }
}
