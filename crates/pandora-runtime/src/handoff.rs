//! Structured cross-harness task handoff packets stored under
//! `.pandora/handoffs/` so work can switch cleanly between local/remote
//! harnesses while preserving goal, completed steps, touched files, and linked
//! `PatchTx` checkpoint IDs.

use crate::patch_tx::sha256_hex;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const HANDOFF_DIR_REL: &str = ".pandora/handoffs";

/// Portable task handoff record verified by a SHA-256 content digest.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct HarnessHandoffPacket {
    pub handoff_id: String,
    pub created_at_ms: u64,
    pub from_harness: String,
    pub to_harness: String,
    pub goal: String,
    pub completed_steps: Vec<String>,
    pub open_questions: Vec<String>,
    pub touched_files: Vec<String>,
    pub patch_tx_ids: Vec<String>,
    pub integrity_sha256: String,
}

impl HarnessHandoffPacket {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        handoff_id: String,
        from_harness: String,
        to_harness: String,
        goal: String,
        completed_steps: Vec<String>,
        open_questions: Vec<String>,
        touched_files: Vec<String>,
        patch_tx_ids: Vec<String>,
    ) -> Self {
        let mut packet = Self {
            handoff_id,
            created_at_ms: now_unix_ms(),
            from_harness,
            to_harness,
            goal,
            completed_steps,
            open_questions,
            touched_files,
            patch_tx_ids,
            integrity_sha256: String::new(),
        };
        packet.integrity_sha256 = packet.compute_digest();
        packet
    }

    pub fn compute_digest(&self) -> String {
        let canonical = serde_json::json!({
            "handoff_id": self.handoff_id,
            "created_at_ms": self.created_at_ms,
            "from_harness": self.from_harness,
            "to_harness": self.to_harness,
            "goal": self.goal,
            "completed_steps": self.completed_steps,
            "open_questions": self.open_questions,
            "touched_files": self.touched_files,
            "patch_tx_ids": self.patch_tx_ids,
        })
        .to_string();
        sha256_hex(canonical.as_bytes())
    }

    pub fn verify_integrity(&self) -> bool {
        !self.integrity_sha256.is_empty() && self.compute_digest() == self.integrity_sha256
    }
}

pub struct HandoffStore {
    root: PathBuf,
}

impl HandoffStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn dir(&self) -> PathBuf {
        self.root.join(HANDOFF_DIR_REL)
    }

    pub fn save(&self, packet: &HarnessHandoffPacket) -> Result<PathBuf, String> {
        validate_id(&packet.handoff_id)?;
        if !packet.verify_integrity() {
            return Err("handoff integrity digest mismatch".to_string());
        }
        let dir = self.dir();
        fs::create_dir_all(&dir).map_err(|e| format!("failed to create handoffs dir: {e}"))?;
        let path = dir.join(format!("{}.json", packet.handoff_id));
        let bytes = serde_json::to_vec_pretty(packet)
            .map_err(|e| format!("failed to serialize handoff: {e}"))?;
        fs::write(&path, bytes).map_err(|e| format!("failed to write handoff: {e}"))?;
        Ok(path)
    }

    pub fn load(&self, handoff_id: &str) -> Result<HarnessHandoffPacket, String> {
        validate_id(handoff_id)?;
        let path = self.dir().join(format!("{handoff_id}.json"));
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("handoff '{handoff_id}' not found: {e}"))?;
        let packet: HarnessHandoffPacket = serde_json::from_str(&raw)
            .map_err(|e| format!("invalid handoff JSON '{handoff_id}': {e}"))?;
        if !packet.verify_integrity() {
            return Err(format!(
                "handoff '{handoff_id}' failed integrity verification"
            ));
        }
        Ok(packet)
    }

    pub fn list(&self) -> Result<Vec<HarnessHandoffPacket>, String> {
        let dir = self.dir();
        if !dir.exists() {
            return Ok(Vec::new());
        }
        let mut items = Vec::new();
        for entry in fs::read_dir(&dir).map_err(|e| format!("read handoffs dir: {e}"))? {
            let entry = entry.map_err(|e| format!("read handoff entry: {e}"))?;
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(&path)
                && let Ok(packet) = serde_json::from_str::<HarnessHandoffPacket>(&raw)
            {
                items.push(packet);
            }
        }
        items.sort_by(|a, b| b.created_at_ms.cmp(&a.created_at_ms));
        Ok(items)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
}

fn validate_id(id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty()
        || trimmed.len() > 80
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("invalid handoff id '{id}'"));
    }
    Ok(())
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handoff_roundtrip_and_tamper_detection() {
        let root = std::env::temp_dir().join(format!(
            "pandora_handoff_test_{}_{}",
            std::process::id(),
            now_unix_ms()
        ));
        let _ = fs::remove_dir_all(&root);
        let store = HandoffStore::new(&root);

        let pkt = HarnessHandoffPacket::build(
            "ho-1".to_string(),
            "pandora-local".to_string(),
            "agy".to_string(),
            "Finish v4.4.1 release".to_string(),
            vec!["Vendored agent-net-core".to_string()],
            vec![],
            vec!["Cargo.toml".to_string()],
            vec!["edit-123".to_string()],
        );
        assert!(pkt.verify_integrity());
        let saved = store.save(&pkt).expect("save");
        let loaded = store.load("ho-1").expect("load");
        assert_eq!(loaded.goal, "Finish v4.4.1 release");
        assert_eq!(store.list().expect("list").len(), 1);

        // Tamper with file on disk and verify integrity check fails closed.
        let tampered = fs::read_to_string(&saved)
            .unwrap()
            .replace("Finish v4.4.1 release", "Tampered goal");
        fs::write(&saved, tampered).unwrap();
        assert!(store.load("ho-1").is_err());

        let _ = fs::remove_dir_all(&root);
    }
}
