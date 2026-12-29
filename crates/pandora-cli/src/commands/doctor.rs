use super::{load_config, parse_options};
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::shipped_executor_containment;
use serde_json::{Value, json};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["config", "data-dir", "workspace"])?;
    let config = load_config(&parsed)?;
    let config_ok = config.config_path().is_file();
    let data_ok = directory_is_readable(config.data_dir());
    let storage_write_ok = directory_is_writable(config.data_dir());
    let workspace_ok = directory_is_readable(config.workspace_dir());
    let provider_configured = config.provider_url().is_some();
    let containment = containment_json()?;
    let credential_available = config
        .provider_api_key_env()
        .is_some_and(credential_is_available);
    let mut checks = vec![
        check(
            "config",
            config_ok,
            "configuration file is available",
            "run 'pandora setup'",
        ),
        check(
            "storage",
            data_ok,
            "data directory is readable",
            "run 'pandora setup' or check the data directory permissions",
        ),
        check(
            "storage_write",
            storage_write_ok,
            "data directory accepts a temporary write",
            "check the data directory write permissions",
        ),
        check(
            "workspace",
            workspace_ok,
            "workspace directory is readable",
            "check the workspace path and permissions",
        ),
    ];
    checks.insert(
        1,
        if provider_configured {
            check(
                "provider",
                true,
                "provider configuration is present",
                "run 'pandora provider set --provider-url <url>'",
            )
        } else {
            json!({
                "check": "provider",
                "status": "not_configured",
                "message": "local-only mode is available for read-only tasks",
                "remediation": "configure a provider before running model-backed tasks",
            })
        },
    );
    if provider_configured {
        checks.insert(
            2,
            check(
                "credential",
                credential_available,
                "provider credential environment is available",
                "set the configured provider credential environment variable",
            ),
        );
    }
    let preinstalled = super::models::inspect_all_models(config.workspace_dir());
    let models_check = if !preinstalled.is_empty() {
        json!({
            "check": "preinstalled_models",
            "status": "ok",
            "message": format!("{} pre-installed model(s) discovered in workspace / local engines", preinstalled.len()),
            "count": preinstalled.len(),
            "models": preinstalled.iter().map(|m| &m.name).collect::<Vec<_>>(),
        })
    } else {
        json!({
            "check": "preinstalled_models",
            "status": "info",
            "message": "no pre-installed models found in workspace or local engines (Ollama/LM Studio)",
            "count": 0,
            "remediation": "pull a local model via 'ollama pull qwen2.5-coder:7b' or place .gguf files in workspace",
        })
    };
    checks.push(models_check);
    checks.push(panoptikon_health_check(config.workspace_dir()));
    let healthy = config_ok
        && data_ok
        && storage_write_ok
        && workspace_ok
        && (!provider_configured || credential_available);
    let provider = json!({
        "configured": provider_configured,
        "profiles": config.provider_names(),
        "active_profile": config.active_provider(),
        "model": config.provider_model().unwrap_or("default"),
        "credential_env": config.provider_api_key_env(),
        "credential": if provider_configured {
            if credential_available { "available" } else { "missing" }
        } else {
            "not_configured"
        },
        "connectivity": if provider_configured { "not_checked" } else { "not_configured" },
        "remediation": if provider_configured {
            "connectivity checks are opt-in and are not performed by default"
        } else {
            "configure a provider before running model tasks"
        },
    });
    let data = json!({
        "healthy": healthy,
        "version": env!("CARGO_PKG_VERSION"),
        "platform": {
            "os": std::env::consts::OS,
            "architecture": std::env::consts::ARCH,
        },
        "config_path": config.config_path(),
        "storage_path": config.data_dir(),
        "workspace_path": config.workspace_dir(),
        "provider": provider,
        "policy": {
            "mode": "governed",
            "effect_boundary": "reference_monitor",
        },
        "containment": containment,
        "checks": checks,
    });
    if !healthy {
        return Err(CliError::configuration(
            "Pandora diagnostics found configuration issues",
            data,
        ));
    }
    Ok(success(
        "doctor",
        data,
        "Pandora diagnostics passed; provider connectivity was not checked",
    ))
}

fn containment_json() -> Result<Value, CliError> {
    let snapshot = shipped_executor_containment().map_err(|error| {
        CliError::internal(
            "could not build executor containment evidence",
            json!({ "reason": error.to_string() }),
        )
    })?;
    serde_json::to_value(snapshot).map_err(|_| {
        CliError::internal(
            "could not serialize executor containment evidence",
            json!({}),
        )
    })
}

fn directory_is_readable(path: &std::path::Path) -> bool {
    path.is_dir() && fs::read_dir(path).is_ok()
}

fn directory_is_writable(path: &Path) -> bool {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let probe = path.join(format!(
        ".pandora-doctor-write-{}-{}",
        std::process::id(),
        timestamp
    ));
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&probe)?;
        file.write_all(b"probe")?;
        drop(file);
        fs::remove_file(&probe)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&probe);
        false
    } else {
        true
    }
}

fn credential_is_available(name: &str) -> bool {
    std::env::var(name)
        .is_ok_and(|value| !value.trim().is_empty() && !value.chars().any(char::is_control))
}

fn check(name: &str, ok: bool, message: &str, remediation: &str) -> Value {
    json!({
        "check": name,
        "status": if ok { "ok" } else { "failed" },
        "message": message,
        "remediation": if ok { Value::Null } else { Value::String(remediation.to_owned()) },
    })
}

fn panoptikon_health_check(workspace: &Path) -> Value {
    let ctx = pandora_runtime::panoptikon::ArgosCollector::collect(workspace);
    let report = pandora_runtime::panoptikon::PanoptikonKernel::new().evaluate_all(&ctx);
    let status = match report.overall_status {
        pandora_runtime::panoptikon::VerdictStatus::Pass => "ok",
        pandora_runtime::panoptikon::VerdictStatus::Warn => "warn",
        pandora_runtime::panoptikon::VerdictStatus::Block => "block",
    };
    json!({
        "check": "panoptikon",
        "status": status,
        "modules": report.total_modules,
        "passed": report.passed,
        "warned": report.warned,
        "blocked": report.blocked,
        "suppressed": report.suppressed_count,
        "panoptes_score": report.panoptes_score,
        "moloch_locked": true,
        "message": format!(
            "PANOPTIKON 31-module integrity: {}/1000 ({} passed, {} warned, {} blocked)",
            report.panoptes_score, report.passed, report.warned, report.blocked
        ),
        "remediation": if report.blocked > 0 || report.warned > 0 {
            Value::String("run 'pandora panoptikon scan' for detailed findings".to_owned())
        } else {
            Value::Null
        },
    })
}

#[cfg(test)]
mod tests {
    use super::panoptikon_health_check;

    #[test]
    fn doctor_includes_panoptikon_integrity_check() {
        let tmp =
            std::env::temp_dir().join(format!("pandora-doctor-panoptikon-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("create tmp workspace");
        let entry = panoptikon_health_check(&tmp);
        assert_eq!(entry["check"], "panoptikon");
        assert_eq!(entry["modules"], 31);
        assert_eq!(entry["moloch_locked"], true);
        assert_eq!(entry["panoptes_score"], 1000);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
