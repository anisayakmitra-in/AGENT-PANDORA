use crate::output::{CliError, CommandResult, success};
use pandora_runtime::icm::{
    IcmWorkspaceForm, scaffold_icm_workspace, validate_icm_workspace,
};
use serde_json::json;
use std::path::PathBuf;

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let sub = args.first().map(|s| s.as_str()).unwrap_or("help");
    match sub {
        "scaffold" => {
            let dir = args
                .get(1)
                .filter(|s| !s.starts_with("--"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let mut form_raw = "pipeline".to_string();
            let mut name = "Pandora ICM Workspace".to_string();
            let mut i = 1;
            while i < args.len() {
                match args[i].as_str() {
                    "--form" if i + 1 < args.len() => {
                        form_raw = args[i + 1].clone();
                        i += 2;
                    }
                    "--name" if i + 1 < args.len() => {
                        name = args[i + 1].clone();
                        i += 2;
                    }
                    _ => i += 1,
                }
            }
            let form = IcmWorkspaceForm::parse(&form_raw)
                .map_err(|e| CliError::usage(e))?;
            let report = scaffold_icm_workspace(&dir, &name, form, &[])
                .map_err(|e| CliError::configuration(e, json!({})))?;
            Ok(success(
                "icm.scaffold",
                json!(report),
                format!(
                    "Scaffolded ICM {:?} workspace at {} ({} files)",
                    report.form,
                    report.root,
                    report.created_files.len()
                ),
            ))
        }
        "validate" => {
            let dir = args
                .get(1)
                .filter(|s| !s.starts_with("--"))
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("."));
            let report = validate_icm_workspace(&dir);
            if !report.passed {
                return Err(CliError::configuration(
                    format!(
                        "ICM walk test failed: errors={:?}, broken_links={:?}",
                        report.errors, report.broken_links
                    ),
                    json!(report),
                ));
            }
            Ok(success(
                "icm.validate",
                json!(report),
                format!(
                    "ICM walk test passed: {} stages, {} links checked, AGENTS.md {} lines",
                    report.stage_count, report.checked_links, report.agents_md_lines
                ),
            ))
        }
        _ => Err(CliError::usage(
            "usage: pandora icm <scaffold|validate> [dir] [--form pipeline|record-library|knowledge-bundle|context-map|system-map] [--name TITLE]",
        )),
    }
}
