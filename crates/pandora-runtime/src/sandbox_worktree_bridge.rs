//! Wave 4 (`v4.3.4`): Deterministic Git Worktree spec, Fuel-Metered WASM budget,
//! RAII Tempdir Scrubber, and `ContainmentEvidenceReceipt` binding.

use pandora_sandbox::ConfinementOutcome;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Feature 34: Deterministic Git Worktree isolation environment & canonical root spec.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeterministicWorktreeSpec {
    pub canonical_root: PathBuf,
    pub clean_env: BTreeMap<String, String>,
}

impl DeterministicWorktreeSpec {
    pub fn from_root(root: &Path) -> io::Result<Self> {
        let canonical_root = fs::canonicalize(root)?;
        let mut clean_env = BTreeMap::new();
        clean_env.insert("GIT_TERMINAL_PROMPT".to_string(), "0".to_string());
        clean_env.insert("GIT_AUTHOR_NAME".to_string(), "pandora-agent".to_string());
        clean_env.insert(
            "GIT_AUTHOR_EMAIL".to_string(),
            "pandora@localhost".to_string(),
        );
        clean_env.insert("LC_ALL".to_string(), "C".to_string());
        Ok(Self {
            canonical_root,
            clean_env,
        })
    }
}

/// Feature 37: Fuel-metered WASM execution budget (`steps <= max_fuel`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WasmFuelBudget {
    max_fuel: u64,
    consumed: u64,
}

impl WasmFuelBudget {
    pub fn new(max_fuel: u64) -> Self {
        Self {
            max_fuel: max_fuel.max(1),
            consumed: 0,
        }
    }

    pub fn consume(&mut self, units: u64) -> Result<u64, &'static str> {
        let next = self.consumed.saturating_add(units);
        if next > self.max_fuel {
            return Err("wasm fuel exhausted");
        }
        self.consumed = next;
        Ok(self.max_fuel - self.consumed)
    }

    pub fn remaining(&self) -> u64 {
        self.max_fuel.saturating_sub(self.consumed)
    }
}

/// Feature 39: RAII temporary directory / worktree scrubber on Drop.
#[derive(Debug)]
pub struct RaiiTempScrubber {
    path: PathBuf,
}

impl RaiiTempScrubber {
    pub fn create(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        fs::create_dir_all(&path)?;
        Ok(Self { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for RaiiTempScrubber {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Feature 40: `ContainmentEvidenceReceipt` bound strictly to `ConfinementOutcome::Verified`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ContainmentEvidenceReceipt {
    pub outcome_digest: String,
    pub worktree_root: String,
}

impl ContainmentEvidenceReceipt {
    pub fn bind(outcome: &ConfinementOutcome, worktree_root: &Path) -> Result<Self, &'static str> {
        match outcome {
            ConfinementOutcome::Applied {
                verified,
                unverified,
            } => {
                if !unverified.is_empty() || verified.is_empty() {
                    return Err("effect refused: ConfinementOutcome has unverified controls");
                }
                let root_str = worktree_root.to_string_lossy().to_string();
                let mut hasher = Sha256::new();
                hasher.update(b"verified:");
                hasher.update(root_str.as_bytes());
                let digest = hasher.finalize();
                let mut hex = String::with_capacity(digest.len() * 2);
                for b in digest {
                    use std::fmt::Write as _;
                    let _ = write!(&mut hex, "{b:02x}");
                }
                Ok(Self {
                    outcome_digest: hex,
                    worktree_root: root_str,
                })
            }
            ConfinementOutcome::Refused { .. } | ConfinementOutcome::Unavailable { .. } => {
                Err("effect refused: ConfinementOutcome is not Verified")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pandora_sandbox::{ProofKind, RefusalReason, RequestedControl, VerifiedControl};

    #[test]
    fn wasm_fuel_budget_and_raii_scrubber_work() {
        let mut fuel = WasmFuelBudget::new(10);
        assert_eq!(fuel.consume(6).unwrap(), 4);
        assert!(fuel.consume(5).is_err());

        let tmp = std::env::temp_dir().join("pandora_wave4_scrubber_test");
        {
            let guard = RaiiTempScrubber::create(&tmp).unwrap();
            assert!(guard.path().exists());
        }
        assert!(!tmp.exists());
    }

    #[test]
    fn containment_evidence_receipt_requires_verified_outcome() {
        let root = std::env::temp_dir();
        let refused = ConfinementOutcome::Refused {
            reason: RefusalReason::VerificationMissing,
        };
        assert!(ContainmentEvidenceReceipt::bind(&refused, &root).is_err());

        let mut verified_set = std::collections::BTreeSet::new();
        verified_set.insert(VerifiedControl::verified(
            RequestedControl::FilesystemWriteRestricted,
            "landlock",
            ProofKind::DeniedOperation,
        ));
        let verified = ConfinementOutcome::Applied {
            verified: verified_set,
            unverified: std::collections::BTreeSet::new(),
        };
        let receipt = ContainmentEvidenceReceipt::bind(&verified, &root).unwrap();
        assert_eq!(receipt.outcome_digest.len(), 64);
    }
}
