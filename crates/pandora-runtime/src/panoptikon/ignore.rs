//! Fail-safe `.panoptikonignore` suppression rules for PANOPTIKON.
//!
//! Supported rule lines (ignoring blank lines and `#` comments):
//! - `code:<FINDING_CODE>` — suppress a specific non-critical finding code (case-insensitive)
//! - `path:<prefix>` — suppress non-critical findings whose location starts with `<prefix>`
//! - `module:<slug-or-name>` — suppress non-critical findings from a specific module
//!
//! Hardcoded non-suppressible safety floor:
//! `MOLOCH` (#31), ANY `FindingSeverity::Critical` finding, and hardcoded security-floor
//! finding codes (`LETHE_SECRET_EXPOSURE`, `BASILISK_UNSAFE_BLOCK`, `BASILISK_DYNAMIC_EVAL`,
//! `BASILISK_SQL_INTERPOLATION`, `HADES_BROKEN_CHAIN_LINK`, `HADES_HASH_TAMPERED`,
//! `MNEMOSYNE_PINNED_FILE_TAMPERED`, `MNEMOSYNE_FORBID_UNSAFE_REMOVED`,
//! `MOLOCH_UPSTREAM_CRITICAL_BLOCK`, `MOLOCH_MISSING_OPERATOR_CONFIRMATION`,
//! `MOLOCH_MISSING_PREFLIGHT_BACKUP`) can NEVER be suppressed by `.panoptikonignore`.

use super::{Finding, FindingSeverity, ModuleId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

const NON_SUPPRESSIBLE_CODES: [&str; 13] = [
    "LETHE_SECRET_EXPOSURE",
    "BASILISK_UNSAFE_BLOCK",
    "BASILISK_DYNAMIC_EVAL",
    "BASILISK_SQL_INTERPOLATION",
    "HADES_BROKEN_CHAIN_LINK",
    "HADES_HASH_TAMPERED",
    "MNEMOSYNE_PINNED_FILE_TAMPERED",
    "MNEMOSYNE_FORBID_UNSAFE_REMOVED",
    "PROTEUS_HIDDEN_UNICODE",
    "ECHO_UNFAITHFUL_WORK_REPORT",
    "MOLOCH_UPSTREAM_CRITICAL_BLOCK",
    "MOLOCH_MISSING_OPERATOR_CONFIRMATION",
    "MOLOCH_MISSING_PREFLIGHT_BACKUP",
];

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PanoptikonIgnore {
    pub codes: BTreeSet<String>,
    pub path_prefixes: Vec<String>,
    pub modules: BTreeSet<ModuleId>,
}

fn normalize_ignore_path(raw: &str) -> String {
    let mut s = raw.trim().replace('\\', "/");
    loop {
        let next = s
            .strip_prefix('/')
            .or_else(|| s.strip_prefix("./"))
            .map(ToOwned::to_owned);
        match next {
            Some(trimmed) => s = trimmed,
            None => break,
        }
    }
    s.trim_end_matches('/').to_owned()
}

impl PanoptikonIgnore {
    /// Parses `.panoptikonignore` content into structured suppression rules.
    pub fn parse(raw: &str) -> Self {
        let mut out = Self::default();
        for line in raw.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            if let Some(code) = trimmed.strip_prefix("code:") {
                let normalized = code.trim().to_ascii_uppercase();
                if !normalized.is_empty() && !is_non_suppressible_code(&normalized) {
                    out.codes.insert(normalized);
                }
            } else if let Some(prefix) = trimmed.strip_prefix("path:") {
                let clean = normalize_ignore_path(prefix);
                if !clean.is_empty() {
                    out.path_prefixes.push(clean);
                }
            } else if let Some(module_spec) = trimmed.strip_prefix("module:")
                && let Some(id) = ModuleId::parse(module_spec)
                && id != ModuleId::Moloch
            {
                out.modules.insert(id);
            }
        }
        out
    }

    /// Loads `.panoptikonignore` from `workspace_root` if present; otherwise returns empty rules.
    pub fn load_from_workspace(workspace_root: &Path) -> Self {
        let path = workspace_root.join(".panoptikonignore");
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.codes.is_empty() && self.path_prefixes.is_empty() && self.modules.is_empty()
    }

    /// Returns `true` if `finding` from `module` is suppressed by these rules.
    /// Never suppresses `MOLOCH`, `FindingSeverity::Critical`, or hardcoded security-floor codes.
    pub fn is_suppressed(&self, module: ModuleId, finding: &Finding) -> bool {
        if module == ModuleId::Moloch
            || finding.severity == FindingSeverity::Critical
            || is_non_suppressible_code(&finding.code)
        {
            return false;
        }
        if self.modules.contains(&module) {
            return true;
        }
        if self.codes.contains(&finding.code.to_ascii_uppercase()) {
            return true;
        }
        if let Some(ref loc) = finding.location {
            let clean_loc = normalize_ignore_path(loc);
            if self.path_prefixes.iter().any(|p| {
                clean_loc == *p
                    || (clean_loc.starts_with(p.as_str())
                        && clean_loc.as_bytes().get(p.len()) == Some(&b'/'))
            }) {
                return true;
            }
        }
        false
    }
}

pub fn is_non_suppressible_code(code: &str) -> bool {
    let upper = code.to_ascii_uppercase();
    NON_SUPPRESSIBLE_CODES.iter().any(|&c| c == upper)
}
