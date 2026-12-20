//! Interpretable Context Methodology (ICM) workspace engine.
//!
//! Replaces heavy orchestration boilerplate with explicit folder structure:
//! - `AGENTS.md` routing catalog (`<= 60` lines)
//! - Numbered stage folders (`01_*`, `02_*`, ...) with `CONTEXT.md` contracts
//! - Factory (`references/`) vs. Product (`runs/`) separation
//! - Pure-Rust relative link & walk-test validation + bounded step-context loading.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path, PathBuf};

/// Supported ICM workspace architectural forms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum IcmWorkspaceForm {
    Pipeline,
    RecordLibrary,
    KnowledgeBundle,
    ContextMap,
    SystemMap,
}

impl IcmWorkspaceForm {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "pipeline" => Ok(Self::Pipeline),
            "record-library" | "record_library" => Ok(Self::RecordLibrary),
            "knowledge-bundle" | "knowledge_bundle" => Ok(Self::KnowledgeBundle),
            "context-map" | "context_map" => Ok(Self::ContextMap),
            "system-map" | "system_map" => Ok(Self::SystemMap),
            other => Err(format!("unknown ICM form: {other}")),
        }
    }

    pub fn default_stages(self) -> &'static [&'static str] {
        match self {
            Self::Pipeline => &["01_intake", "02_draft", "03_verify"],
            Self::RecordLibrary => &["01_capture", "02_index"],
            Self::KnowledgeBundle => &["01_sources", "02_synthesis", "03_briefs"],
            Self::ContextMap => &["01_domains", "02_contracts"],
            Self::SystemMap => &["01_components", "02_boundaries", "03_runbooks"],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IcmScaffoldReport {
    pub root: String,
    pub form: IcmWorkspaceForm,
    pub created_files: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IcmValidationReport {
    pub passed: bool,
    pub agents_md_lines: usize,
    pub stage_count: usize,
    pub checked_links: usize,
    pub broken_links: Vec<String>,
    pub errors: Vec<String>,
}

/// Scaffolds an ICM-compliant workspace under `root`.
pub fn scaffold_icm_workspace(
    root: &Path,
    name: &str,
    form: IcmWorkspaceForm,
    custom_stages: &[&str],
) -> Result<IcmScaffoldReport, String> {
    fs::create_dir_all(root).map_err(|e| format!("create root failed: {e}"))?;
    let canonical_root =
        fs::canonicalize(root).map_err(|e| format!("canonicalize root failed: {e}"))?;
    let stages: Vec<&str> = if custom_stages.is_empty() {
        form.default_stages().to_vec()
    } else {
        custom_stages.to_vec()
    };

    let mut created_files = Vec::new();
    let refs_dir = canonical_root.join("references");
    let runs_dir = canonical_root.join("runs");
    fs::create_dir_all(&refs_dir).map_err(|e| format!("create references failed: {e}"))?;
    fs::create_dir_all(&runs_dir).map_err(|e| format!("create runs failed: {e}"))?;

    let refs_readme = refs_dir.join("README.md");
    if !refs_readme.exists() {
        fs::write(
            &refs_readme,
            "# References\n\nStable rules, schemas, and style contracts across runs.\n",
        )
        .map_err(|e| format!("write references/README.md failed: {e}"))?;
        created_files.push("references/README.md".to_string());
    }

    let runs_readme = runs_dir.join("README.md");
    if !runs_readme.exists() {
        fs::write(
            &runs_readme,
            "# Runs\n\nPer-run outputs and `check.md` gate files (`pass` or `fail: <why>`).\n",
        )
        .map_err(|e| format!("write runs/README.md failed: {e}"))?;
        created_files.push("runs/README.md".to_string());
    }

    let mut agents_lines = vec![
        format!("# {name}"),
        String::new(),
        format!("ICM workspace (`{form:?}`). Read only the stage `CONTEXT.md` you need."),
        String::new(),
        "## Catalog".to_string(),
        "- [References](references/README.md) — stable constraints".to_string(),
        "- [Runs](runs/README.md) — per-run artifacts & check gates".to_string(),
    ];

    for (idx, stage) in stages.iter().enumerate() {
        let stage_dir = canonical_root.join(stage);
        fs::create_dir_all(&stage_dir)
            .map_err(|e| format!("create stage '{stage}' failed: {e}"))?;
        let context_path = stage_dir.join("CONTEXT.md");
        if !context_path.exists() {
            let prev_link = if idx == 0 {
                "../references/README.md".to_string()
            } else {
                format!("../{}/CONTEXT.md", stages[idx - 1])
            };
            let body = format!(
                "# Stage: {stage}\n\n## Inputs\n- [{prev_link}]({prev_link})\n\n## Process\nExecute `{stage}` cleanly using only the inputs above.\n\n## Outputs\n- `../runs/{stage}_output.md`\n\n## Check\nWrite `../runs/{stage}_check.md` starting with `pass` or `fail: <why>`.\n"
            );
            fs::write(&context_path, body)
                .map_err(|e| format!("write {stage}/CONTEXT.md failed: {e}"))?;
            created_files.push(format!("{stage}/CONTEXT.md"));
        }
        agents_lines.push(format!("- [{stage}]({stage}/CONTEXT.md)"));
    }

    let agents_path = canonical_root.join("AGENTS.md");
    fs::write(&agents_path, agents_lines.join("\n") + "\n")
        .map_err(|e| format!("write AGENTS.md failed: {e}"))?;
    created_files.push("AGENTS.md".to_string());

    Ok(IcmScaffoldReport {
        root: canonical_root.to_string_lossy().to_string(),
        form,
        created_files,
    })
}

fn is_external_or_anchor(target: &str) -> bool {
    target.is_empty()
        || target.starts_with('#')
        || target.starts_with("http://")
        || target.starts_with("https://")
        || target.starts_with("mailto:")
        || target.contains('{')
}

fn resolve_relative_link(base_dir: &Path, root: &Path, rel: &str) -> Option<PathBuf> {
    let clean = rel.split('#').next().unwrap_or(rel).trim();
    if is_external_or_anchor(clean) {
        return None;
    }
    let joined = base_dir.join(clean);
    let mut normalized = PathBuf::new();
    for comp in joined.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                if !normalized.pop() {
                    return Some(PathBuf::from("__ESCAPED__"));
                }
            }
            other => normalized.push(other),
        }
    }
    if !normalized.starts_with(root) {
        return Some(PathBuf::from("__ESCAPED__"));
    }
    Some(normalized)
}

fn extract_markdown_links(content: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        let mut rest = line;
        while let Some(open) = rest.find("](") {
            let after = &rest[open + 2..];
            if let Some(close) = after.find(')') {
                let target = after[..close].trim();
                if !target.is_empty() {
                    out.push(target.to_string());
                }
                rest = &after[close + 1..];
            } else {
                break;
            }
        }
    }
    out
}

/// Runs the ICM walk test & relative-link validator on `root`.
pub fn validate_icm_workspace(root: &Path) -> IcmValidationReport {
    let Ok(canonical_root) = fs::canonicalize(root) else {
        return IcmValidationReport {
            passed: false,
            agents_md_lines: 0,
            stage_count: 0,
            checked_links: 0,
            broken_links: Vec::new(),
            errors: vec![format!("workspace root does not exist: {}", root.display())],
        };
    };

    let mut errors = Vec::new();
    let mut broken_links = Vec::new();
    let mut checked_links = 0usize;
    let mut stage_count = 0usize;
    let mut agents_md_lines = 0usize;

    let agents_path = canonical_root.join("AGENTS.md");
    if !agents_path.is_file() {
        errors.push("missing root AGENTS.md".to_string());
    } else if let Ok(text) = fs::read_to_string(&agents_path) {
        agents_md_lines = text.lines().count();
        if agents_md_lines > 60 {
            errors.push(format!(
                "AGENTS.md exceeds 60 lines ({agents_md_lines} lines); keep it as a small routing catalog"
            ));
        }
    }

    let mut md_files = Vec::new();
    if let Ok(rd) = fs::read_dir(&canonical_root) {
        for entry in rd.flatten() {
            let p = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.')
                || matches!(name.as_str(), "target" | "node_modules" | "build" | "dist")
            {
                continue;
            }
            if p.is_dir() {
                let looks_numbered = name.len() >= 3
                    && name.as_bytes()[0].is_ascii_digit()
                    && name.as_bytes()[1].is_ascii_digit()
                    && name.as_bytes()[2] == b'_';
                if looks_numbered {
                    stage_count += 1;
                    if !p.join("CONTEXT.md").is_file() {
                        errors.push(format!("stage folder '{name}' missing CONTEXT.md"));
                    }
                }
                if let Ok(sub_rd) = fs::read_dir(&p) {
                    for sub in sub_rd.flatten() {
                        let sp = sub.path();
                        if sp.extension().is_some_and(|e| e == "md") {
                            md_files.push(sp);
                        }
                    }
                }
            } else if p.extension().is_some_and(|e| e == "md") {
                md_files.push(p);
            }
        }
    }

    for md in md_files {
        let Ok(content) = fs::read_to_string(&md) else {
            continue;
        };
        let base_dir = md.parent().unwrap_or(&canonical_root);
        let rel_md = md
            .strip_prefix(&canonical_root)
            .unwrap_or(&md)
            .to_string_lossy()
            .replace('\\', "/");
        for link in extract_markdown_links(&content) {
            if let Some(resolved) = resolve_relative_link(base_dir, &canonical_root, &link) {
                checked_links += 1;
                if !resolved.exists() {
                    broken_links.push(format!("{rel_md} -> {link}"));
                }
            }
        }
    }

    let passed = errors.is_empty() && broken_links.is_empty();
    IcmValidationReport {
        passed,
        agents_md_lines,
        stage_count,
        checked_links,
        broken_links,
        errors,
    }
}

/// Loads `AGENTS.md` + `stage_rel/CONTEXT.md` bounded to `max_tokens` (approx 4 chars/token).
pub fn load_step_context(
    root: &Path,
    stage_rel: &str,
    max_tokens: usize,
) -> Result<String, String> {
    let canonical_root = fs::canonicalize(root).map_err(|e| format!("invalid root: {e}"))?;
    let trimmed = stage_rel.trim().trim_start_matches(['/', '\\']);
    let stage_ctx = fs::canonicalize(canonical_root.join(trimmed).join("CONTEXT.md"))
        .map_err(|e| format!("cannot open stage CONTEXT.md: {e}"))?;
    if !stage_ctx.starts_with(&canonical_root) {
        return Err("stage path escapes workspace root".to_string());
    }

    let mut combined = String::new();
    if let Ok(agents) = fs::read_to_string(canonical_root.join("AGENTS.md")) {
        combined.push_str("=== AGENTS.md ===\n");
        combined.push_str(&agents);
        combined.push('\n');
    }
    let stage_body =
        fs::read_to_string(&stage_ctx).map_err(|e| format!("read stage CONTEXT.md: {e}"))?;
    combined.push_str(&format!("=== {trimmed}/CONTEXT.md ===\n{stage_body}\n"));

    let max_chars = max_tokens.saturating_mul(4);
    if combined.len() > max_chars {
        combined.truncate(max_chars);
    }
    Ok(combined)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffold_and_validate_pipeline_passes_walk_test() {
        let tmp = std::env::temp_dir().join("pandora_icm_pipeline_test");
        let _ = fs::remove_dir_all(&tmp);
        let report =
            scaffold_icm_workspace(&tmp, "Demo Pipeline", IcmWorkspaceForm::Pipeline, &[]).unwrap();
        assert!(report.created_files.iter().any(|f| f == "AGENTS.md"));
        assert!(
            report
                .created_files
                .iter()
                .any(|f| f == "01_intake/CONTEXT.md")
        );

        let val = validate_icm_workspace(&tmp);
        assert!(
            val.passed,
            "errors={:?}, broken={:?}",
            val.errors, val.broken_links
        );
        assert_eq!(val.stage_count, 3);
        assert!(val.checked_links >= 5);

        let ctx = load_step_context(&tmp, "01_intake", 8000).unwrap();
        assert!(ctx.contains("AGENTS.md"));
        assert!(ctx.contains("01_intake/CONTEXT.md"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn validator_catches_broken_relative_links() {
        let tmp = std::env::temp_dir().join("pandora_icm_broken_link_test");
        let _ = fs::remove_dir_all(&tmp);
        scaffold_icm_workspace(&tmp, "Broken Test", IcmWorkspaceForm::ContextMap, &[]).unwrap();
        fs::write(
            tmp.join("01_domains").join("CONTEXT.md"),
            "# Broken\n- [missing](nonexistent.md)\n",
        )
        .unwrap();

        let val = validate_icm_workspace(&tmp);
        assert!(!val.passed);
        assert_eq!(val.broken_links.len(), 1);
        assert!(val.broken_links[0].contains("nonexistent.md"));

        let _ = fs::remove_dir_all(&tmp);
    }
}
