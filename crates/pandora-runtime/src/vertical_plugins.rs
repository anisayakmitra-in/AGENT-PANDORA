//! Vertical & App Plugin Packs Registry (Claude Cowork / OpenAI Dots style).
//!
//! Bundles domain-specific skills, system policies, recommended `ConnectorProvider`
//! integrations, MCP tool bindings, and `HybridLatticeSignature` verification.

#![forbid(unsafe_code)]

use crate::hybrid_lattice_sig::{
    HybridLatticeSignature, HybridLatticeSigningKey, HybridLatticeVerifyingKey,
};
use atomic_write_file::AtomicWriteFile;
use pandora_types::ConnectorProvider;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerticalDomain {
    Engineering,
    SecurityOsint,
    FinanceQuant,
    Research,
    LegalCompliance,
    Operations,
}

impl VerticalDomain {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Engineering => "engineering",
            Self::SecurityOsint => "security_osint",
            Self::FinanceQuant => "finance_quant",
            Self::Research => "research",
            Self::LegalCompliance => "legal_compliance",
            Self::Operations => "operations",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutoReviewStrictness {
    Standard,
    Strict,
    Paranoid,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct VerticalPluginPack {
    pub pack_id: String,
    pub domain: VerticalDomain,
    pub display_name: String,
    pub description: String,
    pub app_connectors: Vec<ConnectorProvider>,
    pub mcp_tools: Vec<String>,
    pub skill_directives: Vec<String>,
    pub strictness: AutoReviewStrictness,
    pub enabled: bool,
    pub signature: HybridLatticeSignature,
    pub verifying_key: HybridLatticeVerifyingKey,
}

impl VerticalPluginPack {
    pub fn canonical_bytes(
        pack_id: &str,
        domain: VerticalDomain,
        display_name: &str,
        mcp_tools: &[String],
    ) -> Vec<u8> {
        let mut hasher = Sha256::new();
        hasher.update(b"pandora-vertical-pack-v1:");
        hasher.update(pack_id.as_bytes());
        hasher.update(b"|");
        hasher.update(domain.as_str().as_bytes());
        hasher.update(b"|");
        hasher.update(display_name.as_bytes());
        for tool in mcp_tools {
            hasher.update(b"|");
            hasher.update(tool.as_bytes());
        }
        hasher.finalize().to_vec()
    }

    pub fn verify_signature(&self) -> bool {
        let msg = Self::canonical_bytes(
            &self.pack_id,
            self.domain,
            &self.display_name,
            &self.mcp_tools,
        );
        self.verifying_key.verify(&msg, &self.signature)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VerticalPluginError {
    NotFound(String),
    CryptoFailure(String),
    Storage(String),
}

impl fmt::Display for VerticalPluginError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(id) => write!(f, "vertical plugin pack '{id}' not found"),
            Self::CryptoFailure(msg) => write!(f, "vertical plugin crypto error: {msg}"),
            Self::Storage(msg) => write!(f, "vertical plugin storage error: {msg}"),
        }
    }
}

impl std::error::Error for VerticalPluginError {}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct VerticalPluginState {
    pub packs: BTreeMap<String, VerticalPluginPack>,
}

pub struct VerticalPluginRegistry {
    state_path: PathBuf,
    signing_key: HybridLatticeSigningKey,
}

impl VerticalPluginRegistry {
    pub fn from_data_dir(data_dir: &Path) -> Self {
        let digest =
            Sha256::digest(format!("pandora-verticals:{}", data_dir.to_string_lossy()).as_bytes());
        let mut seed = [0u8; 32];
        seed.copy_from_slice(&digest);
        Self {
            state_path: data_dir.join("plugins").join("verticals.json"),
            signing_key: HybridLatticeSigningKey::from_seed(seed),
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_pack(
        &self,
        pack_id: &str,
        domain: VerticalDomain,
        display_name: &str,
        description: &str,
        app_connectors: Vec<ConnectorProvider>,
        mcp_tools: Vec<&str>,
        skill_directives: Vec<&str>,
        strictness: AutoReviewStrictness,
        enabled: bool,
    ) -> Result<VerticalPluginPack, VerticalPluginError> {
        let tools: Vec<String> = mcp_tools.into_iter().map(str::to_string).collect();
        let directives: Vec<String> = skill_directives.into_iter().map(str::to_string).collect();
        let msg = VerticalPluginPack::canonical_bytes(pack_id, domain, display_name, &tools);
        let signature = self
            .signing_key
            .sign(&msg)
            .map_err(|err| VerticalPluginError::CryptoFailure(err.to_string()))?;
        Ok(VerticalPluginPack {
            pack_id: pack_id.to_string(),
            domain,
            display_name: display_name.to_string(),
            description: description.to_string(),
            app_connectors,
            mcp_tools: tools,
            skill_directives: directives,
            strictness,
            enabled,
            signature,
            verifying_key: self.signing_key.verifying_key(),
        })
    }

    fn default_packs(&self) -> Result<BTreeMap<String, VerticalPluginPack>, VerticalPluginError> {
        let specs = [
            self.build_pack(
                "engineering",
                VerticalDomain::Engineering,
                "Engineering & Code Autopilot",
                "PR triage, CI monitoring, worktree patch synthesis, and release verification.",
                vec![ConnectorProvider::GitHub, ConnectorProvider::Linear, ConnectorProvider::Slack],
                vec!["git.diff", "cargo.check", "github.pr.review"],
                vec![
                    "Always verify cargo fmt, clippy --locked, and unit tests before proposing a merge.",
                    "Gate force-push and production deploy actions behind explicit human takeover.",
                ],
                AutoReviewStrictness::Strict,
                true,
            )?,
            self.build_pack(
                "security_osint",
                VerticalDomain::SecurityOsint,
                "Security & HITL Tor OSINT",
                "CVE triage, prompt-injection firewalling, and human-gated .onion v3 Gecko browser fetches.",
                vec![ConnectorProvider::GitHub, ConnectorProvider::Discord, ConnectorProvider::Telegram],
                vec!["gecko.tor.fetch", "content.guard", "audit.merkle"],
                vec![
                    "Require signed HumanDarkWebPermit for any .onion v3 Tor fetch.",
                    "Quarantine and inspect all untrusted HTML/email payloads via ContentGuard.",
                ],
                AutoReviewStrictness::Paranoid,
                true,
            )?,
            self.build_pack(
                "finance_quant",
                VerticalDomain::FinanceQuant,
                "Finance & Quantitative Modeling",
                "Portfolio risk, Pareto frontier optimization, and earnings/ledger reconciliation.",
                vec![ConnectorProvider::Google, ConnectorProvider::Notion, ConnectorProvider::Slack],
                vec!["sheets.read", "formal_algebra.pareto", "conformal.calibrate"],
                vec![
                    "Never execute financial transfers or payment actions without human takeover.",
                    "Attach conformal uncertainty bounds to every quantitative forecast.",
                ],
                AutoReviewStrictness::Paranoid,
                false,
            )?,
            self.build_pack(
                "research",
                VerticalDomain::Research,
                "DeepSearch & Synthesis",
                "Multi-source web & workspace research with cited summaries and causal evidence chains.",
                vec![ConnectorProvider::Google, ConnectorProvider::Notion, ConnectorProvider::GitHub],
                vec!["gecko.clearnet.fetch", "hnsw.search", "research.artifact"],
                vec![
                    "Cite every external claim with a verifiable SHA-256 fetch receipt.",
                ],
                AutoReviewStrictness::Standard,
                true,
            )?,
            self.build_pack(
                "legal_compliance",
                VerticalDomain::LegalCompliance,
                "Legal & Compliance Review",
                "Contract clause diffing, deadline tracking, and policy compliance verification.",
                vec![ConnectorProvider::Google, ConnectorProvider::Notion, ConnectorProvider::Teams],
                vec!["docs.read", "policy.verify", "audit.export"],
                vec![
                    "Never sign, send, or file binding legal notices without explicit human approval.",
                ],
                AutoReviewStrictness::Paranoid,
                false,
            )?,
            self.build_pack(
                "operations",
                VerticalDomain::Operations,
                "Operations & Inbox Triage",
                "Daily inbox sorting, calendar conflict checks, and cross-team Slack/Teams/Telegram updates.",
                vec![
                    ConnectorProvider::Google,
                    ConnectorProvider::Slack,
                    ConnectorProvider::Teams,
                    ConnectorProvider::Asana,
                    ConnectorProvider::Telegram,
                ],
                vec!["calendar.read", "inbox.triage", "slack.draft"],
                vec![
                    "Leave outbound replies as drafts until the human approves takeover.",
                ],
                AutoReviewStrictness::Strict,
                false,
            )?,
        ];
        let mut map = BTreeMap::new();
        for pack in specs {
            map.insert(pack.pack_id.clone(), pack);
        }
        Ok(map)
    }

    pub fn load_or_init(&self) -> Result<VerticalPluginState, VerticalPluginError> {
        if !self.state_path.exists() {
            let state = VerticalPluginState {
                packs: self.default_packs()?,
            };
            self.save(&state)?;
            return Ok(state);
        }
        let raw = fs::read_to_string(&self.state_path)
            .map_err(|err| VerticalPluginError::Storage(format!("read failed: {err}")))?;
        serde_json::from_str(&raw)
            .map_err(|err| VerticalPluginError::Storage(format!("corrupt JSON: {err}")))
    }

    pub fn save(&self, state: &VerticalPluginState) -> Result<(), VerticalPluginError> {
        if let Some(parent) = self.state_path.parent() {
            fs::create_dir_all(parent)
                .map_err(|err| VerticalPluginError::Storage(format!("mkdir failed: {err}")))?;
        }
        let encoded = serde_json::to_string_pretty(state)
            .map_err(|err| VerticalPluginError::Storage(format!("serialize failed: {err}")))?;
        let mut file = AtomicWriteFile::options()
            .open(&self.state_path)
            .map_err(|err| VerticalPluginError::Storage(format!("atomic open failed: {err}")))?;
        file.write_all(encoded.as_bytes())
            .map_err(|err| VerticalPluginError::Storage(format!("atomic write failed: {err}")))?;
        file.commit()
            .map_err(|err| VerticalPluginError::Storage(format!("atomic commit failed: {err}")))?;
        Ok(())
    }

    pub fn list_packs(&self) -> Result<Vec<VerticalPluginPack>, VerticalPluginError> {
        let state = self.load_or_init()?;
        Ok(state.packs.into_values().collect())
    }

    pub fn get_pack(&self, pack_id: &str) -> Result<VerticalPluginPack, VerticalPluginError> {
        let state = self.load_or_init()?;
        state
            .packs
            .get(pack_id)
            .cloned()
            .ok_or_else(|| VerticalPluginError::NotFound(pack_id.to_string()))
    }

    pub fn set_enabled(
        &self,
        pack_id: &str,
        enabled: bool,
    ) -> Result<VerticalPluginPack, VerticalPluginError> {
        let mut state = self.load_or_init()?;
        let pack = state
            .packs
            .get_mut(pack_id)
            .ok_or_else(|| VerticalPluginError::NotFound(pack_id.to_string()))?;
        pack.enabled = enabled;
        let out = pack.clone();
        self.save(&state)?;
        Ok(out)
    }

    pub fn attach_app(
        &self,
        pack_id: &str,
        provider: ConnectorProvider,
    ) -> Result<VerticalPluginPack, VerticalPluginError> {
        let mut state = self.load_or_init()?;
        let pack = state
            .packs
            .get_mut(pack_id)
            .ok_or_else(|| VerticalPluginError::NotFound(pack_id.to_string()))?;
        if !pack.app_connectors.contains(&provider) {
            pack.app_connectors.push(provider);
        }
        let out = pack.clone();
        self.save(&state)?;
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pandora_verticals_test_{name}_{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn curated_vertical_packs_are_signed_and_mutable() {
        let dir = temp_dir("packs");
        let reg = VerticalPluginRegistry::from_data_dir(&dir);

        let packs = reg.list_packs().expect("list packs");
        assert_eq!(packs.len(), 6);
        for pack in &packs {
            assert!(
                pack.verify_signature(),
                "pack {} signature must verify",
                pack.pack_id
            );
        }

        let enabled = reg.set_enabled("finance_quant", true).expect("enable");
        assert!(enabled.enabled);

        let updated = reg
            .attach_app("engineering", ConnectorProvider::Telegram)
            .expect("attach app");
        assert!(
            updated
                .app_connectors
                .contains(&ConnectorProvider::Telegram)
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
