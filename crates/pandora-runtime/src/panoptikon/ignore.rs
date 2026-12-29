//! Fail-safe `.panoptikonignore` suppression rules for PANOPTIKON.
//!
//! Supported rule lines (ignoring blank lines and `#` comments):
//! - `code:<FINDING_CODE>` — suppress a specific finding code (case-insensitive)
//! - `path:<prefix>` — suppress findings whose location starts with `<prefix>`
//! - `module:<slug-or-name>` — suppress findings from a specific module
//!
//! Hardcoded non-suppressible safety floor:
//! `MOLOCH` (#31) and critical security findings (`LETHE_SECRET_LITERAL`,
//! `BASILISK_UNSAFE_BLOCK`, `HADES_LEDGER_TAMPERED`,
//! `MNEMOSYNE_PINNED_FILE_TAMPERED`, `MOLOCH_IRREVERSIBLE_UNCONFIRMED`)
//! can NEVER be suppressed by `.panoptikonignore`.

use super::{Finding, ModuleId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::path::Path;

const NON_SUPPRESSIBLE_CODES: [&str; 5] = [
    "LETHE_SECRET_LITERAL",
    "BASILISK_UNSAFE_BLOCK",
    "HADES_LEDGER_TAMPERED",
    "MNEMOSYNE_PINNED_FILE_TAMPERED",
    "MOLOCH_IRREVERSIBLE_UNCONFIRMED",
];

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct PanoptikonIgnore {
    pub codes: BTreeSet<String>,
    pub path_prefixes: Vec<String>,
    pub modules: BTreeSet<ModuleId>,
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
                let clean = prefix.trim().trim_start_matches("./").to_owned();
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
    /// Never suppresses `MOLOCH` or hardcoded critical security-floor findings.
    pub fn is_suppressed(&self, module: ModuleId, finding: &Finding) -> bool {
        if module == ModuleId::Moloch || is_non_suppressible_code(&finding.code) {
            return false;
        }
        if self.modules.contains(&module) {
            return true;
        }
        if self.codes.contains(&finding.code.to_ascii_uppercase()) {
            return true;
        }
        if let Some(ref loc) = finding.location {
            let clean_loc = loc.trim_start_matches("./");
            if self
                .path_prefixes
                .iter()
                .any(|p| clean_loc == p || clean_loc.starts_with(p))
            {
                return true;
            }
        }
        false
    }
}

fn is_non_suppressible_code(code: &str) -> bool {
    let upper = code.to_ascii_uppercase();
    NON_SUPPRESSIBLE_CODES.iter().any(|&c| c == upper)
}
