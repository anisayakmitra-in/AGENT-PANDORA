//! PANOPTIKON — 31-Module Local-First AI Coding-Agent Defense & Quality Suite.
//!
//! Preserves all 31 canonical module names plus the Permanence Kernel (`PanoptikonKernel`)
//! and ARGOS-PERPETUA (`ArgosCollector`), inverted into deterministic, pure-Rust,
//! user-sovereign coding-agent safeguards with zero telemetry and zero external dependencies.

pub mod ignore;
pub mod layer_continuity;
pub mod layer_drift;
pub mod layer_edge;
pub mod layer_enforcement;
pub mod layer_execution;
pub mod layer_truth;
pub mod layer_verification;
pub mod moloch;
pub mod report;
pub mod store;

pub use ignore::PanoptikonIgnore;
pub use report::LayerSummary;
pub use store::{
    DistilledLesson, GorgonMetric, GorgonTrendSummary, PanoptikonStore, PinDrift, PinnedFileRecord,
};

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Functional layer grouping for the 31 PANOPTIKON modules.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanoptikonLayer {
    VerificationCalibration,
    TruthSpecIntegrity,
    DriftLoopHygiene,
    ExecutionGuardrails,
    SecretsContinuity,
    ImpactEnforcement,
    EdgeTaintResilience,
    ApexCrown,
}

impl PanoptikonLayer {
    pub const fn slug(self) -> &'static str {
        match self {
            Self::VerificationCalibration => "verification",
            Self::TruthSpecIntegrity => "truth",
            Self::DriftLoopHygiene => "drift",
            Self::ExecutionGuardrails => "execution",
            Self::SecretsContinuity => "secrets",
            Self::ImpactEnforcement => "impact",
            Self::EdgeTaintResilience => "edge",
            Self::ApexCrown => "apex",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::VerificationCalibration => "Verification & Calibration",
            Self::TruthSpecIntegrity => "Truth & Spec Integrity",
            Self::DriftLoopHygiene => "Drift & Loop Hygiene",
            Self::ExecutionGuardrails => "Execution Guardrails",
            Self::SecretsContinuity => "Secrets & Continuity",
            Self::ImpactEnforcement => "Impact & Enforcement",
            Self::EdgeTaintResilience => "Edge, Taint & Resilience",
            Self::ApexCrown => "Apex Crown",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        let norm = raw.trim().to_ascii_lowercase();
        match norm.as_str() {
            "1" | "verification" | "calibration" | "verification-calibration" => {
                Some(Self::VerificationCalibration)
            }
            "2" | "truth" | "spec" | "truth-spec" => Some(Self::TruthSpecIntegrity),
            "3" | "drift" | "hygiene" | "drift-loop" => Some(Self::DriftLoopHygiene),
            "4" | "execution" | "guardrails" | "execution-guardrails" => {
                Some(Self::ExecutionGuardrails)
            }
            "5" | "secrets" | "continuity" | "secrets-continuity" => Some(Self::SecretsContinuity),
            "6" | "impact" | "enforcement" | "impact-enforcement" => Some(Self::ImpactEnforcement),
            "7" | "edge" | "taint" | "resilience" | "edge-taint" => Some(Self::EdgeTaintResilience),
            "8" | "apex" | "crown" | "moloch" => Some(Self::ApexCrown),
            _ => None,
        }
    }
}

/// Canonical identifier for every one of the 31 PANOPTIKON modules.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleId {
    EchoChamber,
    CassandraInverted,
    PanoptesScore,
    Shepherd,
    MnemosyneOverride,
    IronMirror,
    NarcissusTrap,
    LetheProtocol,
    BasiliskWatch,
    SisyphusEngine,
    TyphonNet,
    MedeaCalculus,
    ThanatosArchive,
    CharonBridge,
    AnankeBind,
    SphinxGate,
    ErisSeeder,
    NemesisTrace,
    ProteusMask,
    HydraCell,
    KronosKeeper,
    AtlasWeight,
    PrometheusChain,
    CerberusGate,
    HadesLedger,
    OracleInversion,
    ScyllaCharybdis,
    OuroborosLoop,
    GorgonArray,
    LeviathanProtocol,
    Moloch,
}

impl ModuleId {
    /// All 31 modules in canonical numbered order (`1..=31`).
    pub const ALL: [Self; 31] = [
        Self::EchoChamber,
        Self::CassandraInverted,
        Self::PanoptesScore,
        Self::Shepherd,
        Self::MnemosyneOverride,
        Self::IronMirror,
        Self::NarcissusTrap,
        Self::LetheProtocol,
        Self::BasiliskWatch,
        Self::SisyphusEngine,
        Self::TyphonNet,
        Self::MedeaCalculus,
        Self::ThanatosArchive,
        Self::CharonBridge,
        Self::AnankeBind,
        Self::SphinxGate,
        Self::ErisSeeder,
        Self::NemesisTrace,
        Self::ProteusMask,
        Self::HydraCell,
        Self::KronosKeeper,
        Self::AtlasWeight,
        Self::PrometheusChain,
        Self::CerberusGate,
        Self::HadesLedger,
        Self::OracleInversion,
        Self::ScyllaCharybdis,
        Self::OuroborosLoop,
        Self::GorgonArray,
        Self::LeviathanProtocol,
        Self::Moloch,
    ];

    pub const fn number(self) -> u8 {
        match self {
            Self::EchoChamber => 1,
            Self::CassandraInverted => 2,
            Self::PanoptesScore => 3,
            Self::Shepherd => 4,
            Self::MnemosyneOverride => 5,
            Self::IronMirror => 6,
            Self::NarcissusTrap => 7,
            Self::LetheProtocol => 8,
            Self::BasiliskWatch => 9,
            Self::SisyphusEngine => 10,
            Self::TyphonNet => 11,
            Self::MedeaCalculus => 12,
            Self::ThanatosArchive => 13,
            Self::CharonBridge => 14,
            Self::AnankeBind => 15,
            Self::SphinxGate => 16,
            Self::ErisSeeder => 17,
            Self::NemesisTrace => 18,
            Self::ProteusMask => 19,
            Self::HydraCell => 20,
            Self::KronosKeeper => 21,
            Self::AtlasWeight => 22,
            Self::PrometheusChain => 23,
            Self::CerberusGate => 24,
            Self::HadesLedger => 25,
            Self::OracleInversion => 26,
            Self::ScyllaCharybdis => 27,
            Self::OuroborosLoop => 28,
            Self::GorgonArray => 29,
            Self::LeviathanProtocol => 30,
            Self::Moloch => 31,
        }
    }

    pub const fn code_name(self) -> &'static str {
        match self {
            Self::EchoChamber => "ECHO CHAMBER",
            Self::CassandraInverted => "CASSANDRA INVERTED",
            Self::PanoptesScore => "PANOPTES SCORE",
            Self::Shepherd => "SHEPHERD",
            Self::MnemosyneOverride => "MNEMOSYNE OVERRIDE",
            Self::IronMirror => "IRON MIRROR",
            Self::NarcissusTrap => "NARCISSUS TRAP",
            Self::LetheProtocol => "LETHE PROTOCOL",
            Self::BasiliskWatch => "BASILISK WATCH",
            Self::SisyphusEngine => "SISYPHUS ENGINE",
            Self::TyphonNet => "TYPHON NET",
            Self::MedeaCalculus => "MEDEA CALCULUS",
            Self::ThanatosArchive => "THANATOS ARCHIVE",
            Self::CharonBridge => "CHARON BRIDGE",
            Self::AnankeBind => "ANANKE BIND",
            Self::SphinxGate => "SPHINX GATE",
            Self::ErisSeeder => "ERIS SEEDER",
            Self::NemesisTrace => "NEMESIS TRACE",
            Self::ProteusMask => "PROTEUS MASK",
            Self::HydraCell => "HYDRA CELL",
            Self::KronosKeeper => "KRONOS KEEPER",
            Self::AtlasWeight => "ATLAS WEIGHT",
            Self::PrometheusChain => "PROMETHEUS CHAIN",
            Self::CerberusGate => "CERBERUS GATE",
            Self::HadesLedger => "HADES LEDGER",
            Self::OracleInversion => "ORACLE INVERSION",
            Self::ScyllaCharybdis => "SCYLLA & CHARYBDIS",
            Self::OuroborosLoop => "OUROBOROS LOOP",
            Self::GorgonArray => "GORGON ARRAY",
            Self::LeviathanProtocol => "LEVIATHAN PROTOCOL",
            Self::Moloch => "MOLOCH",
        }
    }

    pub const fn slug(self) -> &'static str {
        match self {
            Self::EchoChamber => "echo-chamber",
            Self::CassandraInverted => "cassandra-inverted",
            Self::PanoptesScore => "panoptes-score",
            Self::Shepherd => "shepherd",
            Self::MnemosyneOverride => "mnemosyne-override",
            Self::IronMirror => "iron-mirror",
            Self::NarcissusTrap => "narcissus-trap",
            Self::LetheProtocol => "lethe-protocol",
            Self::BasiliskWatch => "basilisk-watch",
            Self::SisyphusEngine => "sisyphus-engine",
            Self::TyphonNet => "typhon-net",
            Self::MedeaCalculus => "medea-calculus",
            Self::ThanatosArchive => "thanatos-archive",
            Self::CharonBridge => "charon-bridge",
            Self::AnankeBind => "ananke-bind",
            Self::SphinxGate => "sphinx-gate",
            Self::ErisSeeder => "eris-seeder",
            Self::NemesisTrace => "nemesis-trace",
            Self::ProteusMask => "proteus-mask",
            Self::HydraCell => "hydra-cell",
            Self::KronosKeeper => "kronos-keeper",
            Self::AtlasWeight => "atlas-weight",
            Self::PrometheusChain => "prometheus-chain",
            Self::CerberusGate => "cerberus-gate",
            Self::HadesLedger => "hades-ledger",
            Self::OracleInversion => "oracle-inversion",
            Self::ScyllaCharybdis => "scylla-charybdis",
            Self::OuroborosLoop => "ouroboros-loop",
            Self::GorgonArray => "gorgon-array",
            Self::LeviathanProtocol => "leviathan-protocol",
            Self::Moloch => "moloch",
        }
    }

    pub const fn layer(self) -> PanoptikonLayer {
        match self {
            Self::PanoptesScore | Self::CassandraInverted | Self::AnankeBind => {
                PanoptikonLayer::VerificationCalibration
            }
            Self::EchoChamber
            | Self::MnemosyneOverride
            | Self::ErisSeeder
            | Self::OracleInversion => PanoptikonLayer::TruthSpecIntegrity,
            Self::SisyphusEngine
            | Self::IronMirror
            | Self::NarcissusTrap
            | Self::ScyllaCharybdis
            | Self::AtlasWeight => PanoptikonLayer::DriftLoopHygiene,
            Self::Shepherd | Self::TyphonNet | Self::CerberusGate | Self::CharonBridge => {
                PanoptikonLayer::ExecutionGuardrails
            }
            Self::LetheProtocol | Self::ThanatosArchive | Self::PrometheusChain => {
                PanoptikonLayer::SecretsContinuity
            }
            Self::MedeaCalculus | Self::HadesLedger | Self::LeviathanProtocol => {
                PanoptikonLayer::ImpactEnforcement
            }
            Self::BasiliskWatch
            | Self::GorgonArray
            | Self::SphinxGate
            | Self::NemesisTrace
            | Self::ProteusMask
            | Self::HydraCell
            | Self::KronosKeeper
            | Self::OuroborosLoop => PanoptikonLayer::EdgeTaintResilience,
            Self::Moloch => PanoptikonLayer::ApexCrown,
        }
    }

    pub const fn summary(self) -> &'static str {
        match self {
            Self::EchoChamber => "Summary-vs-Diff omission detector for unmentioned edits",
            Self::CassandraInverted => "Pre-merge regression & blast-radius risk predictor",
            Self::PanoptesScore => "Anti-reward-hacking patch integrity scorer (0-1000)",
            Self::Shepherd => "Parallel task write-set conflict & scope scheduler",
            Self::MnemosyneOverride => {
                "Safety invariant, forbid(unsafe_code) & docstring erosion guard"
            }
            Self::IronMirror => "Workspace & crate boundary isolation checker",
            Self::NarcissusTrap => "Anti-sycophancy & Turn-0 goal-drift anchor",
            Self::LetheProtocol => "Secret redaction & ephemeral token/key scrubber",
            Self::BasiliskWatch => "Static security anti-pattern & unsafe-code scanner",
            Self::SisyphusEngine => "Cross-session doom-loop & repeated failure miner",
            Self::TyphonNet => "Runaway token, turn, write-count & duration kill-switch",
            Self::MedeaCalculus => "Downstream dependent crate & targeted test selector",
            Self::ThanatosArchive => "Dead-code, orphan checkpoint & stale artifact advisor",
            Self::CharonBridge => "External boundary, SSRF & unpinned remote script screener",
            Self::AnankeBind => "Dependency lock, unpinned version & license-debt auditor",
            Self::SphinxGate => "Least-privilege tool profile & MCP permission broker",
            Self::ErisSeeder => "Multi-agent conflicting hunk & noisy churn detector",
            Self::NemesisTrace => "Untrusted-source to sensitive-sink taint dataflow tracer",
            Self::ProteusMask => "Prompt-injection, tag-breakout & hidden-Unicode detector",
            Self::HydraCell => "Provider failover & circuit-breaker health evaluator",
            Self::KronosKeeper => "Stale-read, expired-permit & version-drift clock guard",
            Self::AtlasWeight => "Complexity, file-size & net-new TODO debt tracker",
            Self::PrometheusChain => "Untested newly-introduced code & novelty quarantine",
            Self::CerberusGate => "Protected-zone path guard for workflows, secrets & lockfiles",
            Self::HadesLedger => "Tamper-evident receipt hash-chain & audit timeline verifier",
            Self::OracleInversion => "Agent file-path, citation & verification claim verifier",
            Self::ScyllaCharybdis => "Safe third-option git worktree escape hatch detector",
            Self::OuroborosLoop => "Post-mortem recurring finding lesson distiller",
            Self::GorgonArray => "Live build/clippy warning, latency & flaky-test monitor",
            Self::LeviathanProtocol => "Atomic pre-flight checkpoint & rollback readiness check",
            Self::Moloch => "Final multi-gate irreversible-action brake (Apex Crown)",
        }
    }

    /// Parses a module identifier by number (`"1"`..`"31"`), slug, snake_case, or display name.
    pub fn parse(input: &str) -> Option<Self> {
        let trimmed = input.trim();
        if let Ok(num) = trimmed.parse::<u8>() {
            return Self::ALL.into_iter().find(|m| m.number() == num);
        }
        let norm: String = trimmed
            .to_ascii_lowercase()
            .chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .collect();
        Self::ALL.into_iter().find(|m| {
            let cn: String = m
                .code_name()
                .to_ascii_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            let sl: String = m
                .slug()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect();
            norm == cn || norm == sl
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FindingSeverity {
    Info,
    Warn,
    High,
    Critical,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerdictStatus {
    Pass,
    Warn,
    Block,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub code: String,
    pub severity: FindingSeverity,
    pub message: String,
    pub location: Option<String>,
    pub recommendation: Option<String>,
}

impl Finding {
    pub fn new(
        code: impl Into<String>,
        severity: FindingSeverity,
        message: impl Into<String>,
    ) -> Self {
        Self {
            code: code.into(),
            severity,
            message: message.into(),
            location: None,
            recommendation: None,
        }
    }

    pub fn with_location(mut self, loc: impl Into<String>) -> Self {
        self.location = Some(loc.into());
        self
    }

    pub fn with_recommendation(mut self, rec: impl Into<String>) -> Self {
        self.recommendation = Some(rec.into());
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ModuleVerdict {
    pub module_id: ModuleId,
    pub number: u8,
    pub name: String,
    pub layer: String,
    pub status: VerdictStatus,
    pub score: u16,
    pub findings: Vec<Finding>,
}

impl ModuleVerdict {
    pub fn pass(module_id: ModuleId, score: u16) -> Self {
        Self {
            module_id,
            number: module_id.number(),
            name: module_id.code_name().to_owned(),
            layer: module_id.layer().label().to_owned(),
            status: VerdictStatus::Pass,
            score,
            findings: Vec::new(),
        }
    }

    pub fn from_findings(module_id: ModuleId, findings: Vec<Finding>) -> Self {
        let max_sev = findings.iter().map(|f| f.severity).max();
        let (status, penalty) = match max_sev {
            None => (VerdictStatus::Pass, 0_u16),
            Some(FindingSeverity::Info) => (VerdictStatus::Pass, 20),
            Some(FindingSeverity::Warn) => (VerdictStatus::Warn, 150),
            Some(FindingSeverity::High) => (VerdictStatus::Warn, 350),
            Some(FindingSeverity::Critical) => (VerdictStatus::Block, 700),
        };
        let extra = (findings.len().saturating_sub(1) as u16).saturating_mul(40);
        let score = 1000_u16.saturating_sub(penalty.saturating_add(extra));
        Self {
            module_id,
            number: module_id.number(),
            name: module_id.code_name().to_owned(),
            layer: module_id.layer().label().to_owned(),
            status,
            score,
            findings,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskProfile {
    ReadOnly,
    #[default]
    Edit,
    Verify,
    Full,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct RunBudget {
    pub turns_used: u32,
    pub max_turns: u32,
    pub tokens_used: u64,
    pub max_tokens: u64,
    pub file_writes: u32,
    pub max_file_writes: u32,
    pub wall_secs: u64,
    pub max_wall_secs: u64,
}

impl Default for RunBudget {
    fn default() -> Self {
        Self {
            turns_used: 1,
            max_turns: 40,
            tokens_used: 0,
            max_tokens: 250_000,
            file_writes: 0,
            max_file_writes: 60,
            wall_secs: 0,
            max_wall_secs: 1800,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ToolTraceEntry {
    pub tool_name: String,
    pub target: String,
    pub succeeded: bool,
    pub error_signature: Option<String>,
    pub untrusted_source: bool,
    pub duration_ms: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ReceiptRecord {
    pub id: String,
    pub prev_hash: String,
    pub payload: String,
    pub hash: String,
}

impl ReceiptRecord {
    pub fn compute_hash(prev_hash: &str, payload: &str) -> String {
        let mut h = Sha256::new();
        h.update(prev_hash.as_bytes());
        h.update(b"|");
        h.update(payload.as_bytes());
        pandora_types::encode_hex_lower(&h.finalize())
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct DiffFile {
    pub path: String,
    pub is_new_file: bool,
    #[serde(default)]
    pub is_deleted_file: bool,
    pub added_lines: Vec<String>,
    pub removed_lines: Vec<String>,
}

/// Lazy, thread-safe cache of parsed diff structures for a single `InspectionContext`.
///
/// Cloning returns a fresh empty cache so mutating a cloned context never observes stale data.
#[doc(hidden)]
#[derive(Debug, Default)]
pub struct InspectionCache {
    parsed_diff: OnceLock<Vec<DiffFile>>,
    touched_files: OnceLock<Vec<String>>,
}

impl Clone for InspectionCache {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// Zero-allocation ASCII case-insensitive substring check.
/// `needle_lower` must already be lowercase ASCII bytes.
#[inline]
pub(crate) fn contains_ascii_ci(haystack: &[u8], needle_lower: &[u8]) -> bool {
    let nlen = needle_lower.len();
    if nlen == 0 {
        return true;
    }
    if haystack.len() < nlen {
        return false;
    }
    let first = needle_lower[0];
    let first_upper = first.to_ascii_uppercase();
    let end = haystack.len() - nlen;
    let mut i = 0;
    while i <= end {
        let b = haystack[i];
        if b == first || b == first_upper {
            let mut matched = true;
            let mut j = 1;
            while j < nlen {
                if haystack[i + j].to_ascii_lowercase() != needle_lower[j] {
                    matched = false;
                    break;
                }
                j += 1;
            }
            if matched {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// Unified, read-only snapshot fed into every PANOPTIKON module by `ArgosCollector`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct InspectionContext {
    pub workspace_root: Option<PathBuf>,
    pub unified_diff: String,
    pub modified_files: Vec<String>,
    pub agent_summary: Option<String>,
    pub initial_goal: Option<String>,
    pub allowed_scopes: Vec<String>,
    pub claimed_files: Vec<String>,
    pub agent_write_sets: BTreeMap<String, Vec<String>>,
    pub tool_trace: Vec<ToolTraceEntry>,
    pub task_profile: TaskProfile,
    pub budget: RunBudget,
    pub receipts: Vec<ReceiptRecord>,
    pub pin_drifts: Vec<PinDrift>,
    pub workspace_versions: BTreeMap<String, String>,
    pub crate_reverse_deps: BTreeMap<String, Vec<String>>,
    pub orphan_tx_count: usize,
    pub disabled_modules: BTreeSet<ModuleId>,
    pub stale_reads: Vec<String>,
    pub provider_consecutive_failures: u32,
    pub clippy_warnings: u32,
    pub flaky_tests: Vec<String>,
    pub proposed_action: Option<String>,
    pub operator_confirmed: bool,
    pub checkpoint_ready: bool,
    pub upstream_blocks: Vec<String>,
    #[serde(default)]
    pub ignore_rules: PanoptikonIgnore,
    #[doc(hidden)]
    #[serde(skip)]
    pub _cache: InspectionCache,
}

impl InspectionContext {
    fn parse_unified_diff_uncached(&self) -> Vec<DiffFile> {
        let mut files: Vec<DiffFile> = Vec::new();
        let mut current: Option<DiffFile> = None;

        for raw in self.unified_diff.lines() {
            let bytes = raw.as_bytes();
            let first = match bytes.first() {
                Some(&b) => b,
                None => continue,
            };
            match first {
                b'+' => {
                    if let Some(rest) = raw.strip_prefix("+++ b/") {
                        if current.is_none() {
                            current = Some(DiffFile {
                                path: rest.trim().to_owned(),
                                is_new_file: false,
                                is_deleted_file: false,
                                added_lines: Vec::new(),
                                removed_lines: Vec::new(),
                            });
                        }
                    } else if !raw.starts_with("+++")
                        && let Some(ref mut f) = current
                    {
                        f.added_lines.push(raw[1..].to_owned());
                    }
                }
                b'-' => {
                    if !raw.starts_with("---")
                        && let Some(ref mut f) = current
                    {
                        f.removed_lines.push(raw[1..].to_owned());
                    }
                }
                b'd' => {
                    if let Some(rest) = raw.strip_prefix("diff --git ") {
                        if let Some(f) = current.take() {
                            files.push(f);
                        }
                        let path = rest.split(" b/").nth(1).unwrap_or(rest).trim().to_owned();
                        current = Some(DiffFile {
                            path,
                            is_new_file: false,
                            is_deleted_file: false,
                            added_lines: Vec::new(),
                            removed_lines: Vec::new(),
                        });
                    } else if raw.starts_with("deleted file mode ")
                        && let Some(ref mut f) = current
                    {
                        f.is_deleted_file = true;
                    }
                }
                b'n' => {
                    if raw.starts_with("new file mode ")
                        && let Some(ref mut f) = current
                    {
                        f.is_new_file = true;
                    }
                }
                _ => {}
            }
        }
        if let Some(f) = current {
            files.push(f);
        }
        files
    }

    /// Borrowed, lazily cached view of `self.unified_diff` parsed into per-file diffs.
    #[inline]
    pub fn parsed_diff_ref(&self) -> &[DiffFile] {
        self._cache
            .parsed_diff
            .get_or_init(|| self.parse_unified_diff_uncached())
    }

    /// Parses `self.unified_diff` into per-file added/removed line collections.
    pub fn parsed_diff(&self) -> Vec<DiffFile> {
        self.parsed_diff_ref().to_vec()
    }

    /// Borrowed, lazily cached deduplicated set of all touched file paths.
    #[inline]
    pub fn all_touched_files_ref(&self) -> &[String] {
        self._cache.touched_files.get_or_init(|| {
            let mut set = BTreeSet::new();
            for p in &self.modified_files {
                let trimmed = p.trim();
                if !trimmed.is_empty() {
                    set.insert(trimmed.to_owned());
                }
            }
            for f in self.parsed_diff_ref() {
                if !f.path.trim().is_empty() {
                    set.insert(f.path.clone());
                }
            }
            set.into_iter().collect()
        })
    }

    /// Deduplicated set of all touched file paths from both `modified_files` and `unified_diff`.
    pub fn all_touched_files(&self) -> Vec<String> {
        self.all_touched_files_ref().to_vec()
    }
}

/// Trait implemented by every one of the 31 PANOPTIKON modules.
pub trait PanoptikonModule: Send + Sync {
    fn id(&self) -> ModuleId;
    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict;
}

/// Aggregated report produced by `PanoptikonKernel::evaluate_all`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PanoptikonReport {
    pub total_modules: usize,
    pub passed: usize,
    pub warned: usize,
    pub blocked: usize,
    pub panoptes_score: u16,
    pub overall_status: VerdictStatus,
    pub suppressed_count: usize,
    pub layers: Vec<LayerSummary>,
    pub verdicts: Vec<ModuleVerdict>,
}

/// Validates a git ref name before passing it to `git diff` so flags or shell chars cannot inject.
pub fn is_safe_git_ref(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 200
        || trimmed.starts_with('-')
        || trimmed.contains("..")
        || trimmed.contains("@{")
        || trimmed.ends_with('.')
        || trimmed.ends_with('/')
    {
        return false;
    }
    trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | '~' | '^'))
}

/// Verifies that `git_ref` is syntactically safe and resolves to a real commit in `workdir`.
pub fn git_ref_exists(workdir: &Path, git_ref: &str) -> bool {
    let trimmed = git_ref.trim();
    if !is_safe_git_ref(trimmed) {
        return false;
    }
    let spec = format!("{trimmed}^{{commit}}");
    run_git_readonly(workdir, &["rev-parse", "--verify", "--quiet", &spec]).is_some()
}

/// ARGOS-PERPETUA — Local-only read-only workspace snapshot collector.
pub struct ArgosCollector;

impl ArgosCollector {
    /// Collects unstaged + staged git diffs, modified paths, Cargo reverse-dependency graph,
    /// repo version strings, `.pandora/tx/` state, `.panoptikonignore`, and persisted `PanoptikonStore` pins/policies.
    pub fn collect(workspace_root: &Path) -> InspectionContext {
        Self::collect_since(workspace_root, None)
    }

    /// Collects workspace state plus an optional `<base_ref>...HEAD` PR/branch diff range.
    pub fn collect_since(workspace_root: &Path, base_ref: Option<&str>) -> InspectionContext {
        let mut diff_parts: Vec<String> = Vec::new();
        let mut modified_set: BTreeSet<String> = BTreeSet::new();

        if let Some(base) = base_ref.map(str::trim).filter(|s| is_safe_git_ref(s)) {
            let range = format!("{base}...HEAD");
            if let Some(range_diff) =
                run_git_readonly(workspace_root, &["diff", "--no-color", &range, "--"])
                && !range_diff.trim().is_empty()
            {
                diff_parts.push(range_diff);
            }
            if let Some(range_files) =
                run_git_readonly(workspace_root, &["diff", "--name-only", &range, "--"])
            {
                for line in range_files.lines() {
                    let p = line.trim();
                    if !p.is_empty() {
                        modified_set.insert(p.to_owned());
                    }
                }
            }
        }

        let staged = run_git_readonly(workspace_root, &["diff", "--cached", "--no-color"])
            .unwrap_or_default();
        if !staged.trim().is_empty() {
            diff_parts.push(staged);
        }
        let unstaged =
            run_git_readonly(workspace_root, &["diff", "--no-color"]).unwrap_or_default();
        if !unstaged.trim().is_empty() {
            diff_parts.push(unstaged);
        }
        let unified_diff = diff_parts.join("\n");

        let status_raw =
            run_git_readonly(workspace_root, &["status", "--porcelain"]).unwrap_or_default();
        for line in status_raw.lines() {
            if line.len() >= 4 {
                let path = line[3..].trim();
                let target = path.split(" -> ").last().unwrap_or(path);
                if !target.is_empty() {
                    modified_set.insert(target.to_owned());
                }
            }
        }
        let modified_files: Vec<String> = modified_set.into_iter().collect();

        let tx_dir = workspace_root.join(".pandora/tx");
        let orphan_tx_count = std::fs::read_dir(&tx_dir)
            .map(|rd| rd.flatten().count())
            .unwrap_or(0);
        let checkpoint_ready = tx_dir.is_dir() || modified_files.is_empty();
        let crate_reverse_deps = collect_cargo_reverse_deps(workspace_root);
        let workspace_versions = collect_workspace_versions(workspace_root);
        let ignore_rules = PanoptikonIgnore::load_from_workspace(workspace_root);

        let mut pin_drifts = Vec::new();
        let mut receipts = Vec::new();
        let mut disabled_modules = BTreeSet::new();
        let db_path = PanoptikonStore::default_db_path(workspace_root);
        if db_path.is_file()
            && let Ok(store) = PanoptikonStore::open_at(&db_path)
        {
            if let Ok(drifts) = store.verify_pins(workspace_root) {
                pin_drifts = drifts;
            }
            if let Ok(recs) = store.list_ledger(128) {
                receipts = recs;
            }
            if let Ok(disabled) = store.disabled_modules() {
                disabled_modules = disabled;
            }
        }

        InspectionContext {
            workspace_root: Some(workspace_root.to_path_buf()),
            unified_diff,
            modified_files,
            receipts,
            pin_drifts,
            workspace_versions,
            crate_reverse_deps,
            orphan_tx_count,
            disabled_modules,
            checkpoint_ready,
            ignore_rules,
            ..InspectionContext::default()
        }
    }
}

fn collect_cargo_reverse_deps(workspace_root: &Path) -> BTreeMap<String, Vec<String>> {
    let mut rev: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let crates_dir = workspace_root.join("crates");
    let Ok(entries) = std::fs::read_dir(&crates_dir) else {
        return BTreeMap::new();
    };
    let mut crate_names = Vec::new();
    let mut manifests = Vec::new();
    for entry in entries.flatten() {
        let manifest_path = entry.path().join("Cargo.toml");
        if let Ok(text) = std::fs::read_to_string(&manifest_path) {
            let name = extract_toml_string(&text, "name")
                .unwrap_or_else(|| entry.file_name().to_string_lossy().into_owned());
            crate_names.push(name.clone());
            manifests.push((name, text));
        }
    }
    for (consumer, text) in &manifests {
        for dep in &crate_names {
            if dep == consumer {
                continue;
            }
            let needle_eq = format!("{dep} =");
            let needle_dot = format!("{dep}.");
            if text.lines().any(|l| {
                let t = l.trim_start();
                !t.starts_with('#') && (t.starts_with(&needle_eq) || t.starts_with(&needle_dot))
            }) {
                rev.entry(dep.clone()).or_default().insert(consumer.clone());
            }
        }
    }
    rev.into_iter()
        .map(|(k, v)| (k, v.into_iter().collect()))
        .collect()
}

fn extract_toml_string(toml: &str, key: &str) -> Option<String> {
    let prefix = format!("{key} =");
    for line in toml.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix(&prefix) {
            let val = rest.trim().trim_matches('"');
            if !val.is_empty() && !val.contains('{') {
                return Some(val.to_owned());
            }
        }
    }
    None
}

fn collect_workspace_versions(workspace_root: &Path) -> BTreeMap<String, String> {
    let mut versions = BTreeMap::new();
    if let Ok(cargo) = std::fs::read_to_string(workspace_root.join("Cargo.toml"))
        && let Some(ver) = extract_toml_string(&cargo, "version")
    {
        versions.insert("Cargo.toml".to_owned(), ver);
    }
    for rel in [
        "install.sh",
        "install.ps1",
        "scripts/install.sh",
        "scripts/install.ps1",
    ] {
        if let Ok(text) = std::fs::read_to_string(workspace_root.join(rel))
            && let Some(ver) = extract_installer_version(&text)
        {
            versions.insert(rel.to_owned(), ver);
        }
    }
    versions
}

fn extract_installer_version(script: &str) -> Option<String> {
    for line in script.lines().take(30) {
        let trimmed = line.trim();
        if trimmed.contains("VERSION") || trimmed.contains("Version") {
            for token in trimmed.split(|c: char| !c.is_ascii_alphanumeric() && c != '.') {
                let candidate = token.trim_start_matches('v');
                let parts: Vec<&str> = candidate.split('.').collect();
                if parts.len() == 3
                    && parts
                        .iter()
                        .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
                {
                    return Some(candidate.to_owned());
                }
            }
        }
    }
    None
}

fn run_git_readonly(workdir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.args(args).current_dir(workdir).env_clear();
    for var in ["PATH", "HOME", "USER", "LANG", "LC_ALL", "SYSTEMROOT"] {
        if let Ok(v) = std::env::var(var) {
            cmd.env(var, v);
        }
    }
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Permanence Kernel (`PanoptikonKernel`) — deterministic executor for all 31 modules.
pub struct PanoptikonKernel {
    modules: Vec<Box<dyn PanoptikonModule>>,
}

impl Default for PanoptikonKernel {
    fn default() -> Self {
        Self::new()
    }
}

impl PanoptikonKernel {
    /// Instantiates the kernel with all 31 modules in canonical numbered order (`1..=31`).
    pub fn new() -> Self {
        let modules: Vec<Box<dyn PanoptikonModule>> = vec![
            Box::new(layer_truth::EchoChamber),
            Box::new(layer_verification::CassandraInverted),
            Box::new(layer_verification::PanoptesScore),
            Box::new(layer_execution::Shepherd),
            Box::new(layer_truth::MnemosyneOverride),
            Box::new(layer_drift::IronMirror),
            Box::new(layer_drift::NarcissusTrap),
            Box::new(layer_continuity::LetheProtocol),
            Box::new(layer_edge::BasiliskWatch),
            Box::new(layer_drift::SisyphusEngine),
            Box::new(layer_execution::TyphonNet),
            Box::new(layer_enforcement::MedeaCalculus),
            Box::new(layer_continuity::ThanatosArchive),
            Box::new(layer_execution::CharonBridge),
            Box::new(layer_verification::AnankeBind),
            Box::new(layer_edge::SphinxGate),
            Box::new(layer_truth::ErisSeeder),
            Box::new(layer_edge::NemesisTrace),
            Box::new(layer_edge::ProteusMask),
            Box::new(layer_edge::HydraCell),
            Box::new(layer_edge::KronosKeeper),
            Box::new(layer_drift::AtlasWeight),
            Box::new(layer_continuity::PrometheusChain),
            Box::new(layer_execution::CerberusGate),
            Box::new(layer_enforcement::HadesLedger),
            Box::new(layer_truth::OracleInversion),
            Box::new(layer_drift::ScyllaCharybdis),
            Box::new(layer_edge::OuroborosLoop),
            Box::new(layer_edge::GorgonArray),
            Box::new(layer_enforcement::LeviathanProtocol),
            Box::new(moloch::MolochGate),
        ];
        Self { modules }
    }

    pub fn modules(&self) -> &[Box<dyn PanoptikonModule>] {
        &self.modules
    }

    fn apply_ignore_rules(
        id: ModuleId,
        raw_verdict: ModuleVerdict,
        ignore_rules: &PanoptikonIgnore,
    ) -> (ModuleVerdict, usize) {
        if ignore_rules.is_empty() || raw_verdict.findings.is_empty() {
            return (raw_verdict, 0);
        }
        let before = raw_verdict.findings.len();
        let kept: Vec<Finding> = raw_verdict
            .findings
            .into_iter()
            .filter(|f| !ignore_rules.is_suppressed(id, f))
            .collect();
        let removed = before.saturating_sub(kept.len());
        if removed > 0 {
            (ModuleVerdict::from_findings(id, kept), removed)
        } else {
            (
                ModuleVerdict {
                    findings: kept,
                    ..raw_verdict
                },
                0,
            )
        }
    }

    fn build_report(verdicts: Vec<ModuleVerdict>, suppressed_count: usize) -> PanoptikonReport {
        let passed = verdicts
            .iter()
            .filter(|v| v.status == VerdictStatus::Pass)
            .count();
        let warned = verdicts
            .iter()
            .filter(|v| v.status == VerdictStatus::Warn)
            .count();
        let blocked = verdicts
            .iter()
            .filter(|v| v.status == VerdictStatus::Block)
            .count();
        let panoptes_score = verdicts
            .iter()
            .find(|v| v.module_id == ModuleId::PanoptesScore)
            .map(|v| v.score)
            .unwrap_or_else(|| verdicts.iter().map(|v| v.score).min().unwrap_or(1000));
        let overall_status = if blocked > 0 {
            VerdictStatus::Block
        } else if warned > 0 {
            VerdictStatus::Warn
        } else {
            VerdictStatus::Pass
        };
        let layers = PanoptikonReport::compute_layer_summaries(&verdicts);
        PanoptikonReport {
            total_modules: verdicts.len(),
            passed,
            warned,
            blocked,
            panoptes_score,
            overall_status,
            suppressed_count,
            layers,
            verdicts,
        }
    }

    /// Evaluates a single module by `ModuleId`, consistently enforcing policy and `.panoptikonignore`.
    pub fn evaluate_one(&self, id: ModuleId, ctx: &InspectionContext) -> ModuleVerdict {
        if id != ModuleId::Moloch && ctx.disabled_modules.contains(&id) {
            return ModuleVerdict::pass(id, 1000);
        }
        let raw = self
            .modules
            .iter()
            .find(|m| m.id() == id)
            .map(|m| m.evaluate(ctx))
            .unwrap_or_else(|| ModuleVerdict::pass(id, 1000));
        Self::apply_ignore_rules(id, raw, &ctx.ignore_rules).0
    }

    /// Evaluates only the modules belonging to a specific `PanoptikonLayer`.
    pub fn evaluate_layer(
        &self,
        layer: PanoptikonLayer,
        ctx: &InspectionContext,
    ) -> PanoptikonReport {
        let mut verdicts = Vec::new();
        let mut suppressed_count = 0usize;
        for module in &self.modules {
            let id = module.id();
            if id.layer() != layer {
                continue;
            }
            let raw_verdict = if id != ModuleId::Moloch && ctx.disabled_modules.contains(&id) {
                ModuleVerdict::pass(id, 1000)
            } else {
                module.evaluate(ctx)
            };
            let (verdict, removed) = Self::apply_ignore_rules(id, raw_verdict, &ctx.ignore_rules);
            suppressed_count += removed;
            verdicts.push(verdict);
        }
        Self::build_report(verdicts, suppressed_count)
    }

    /// Evaluates modules 1..=30, feeds upstream blocks into `MOLOCH` (#31), and produces a full report.
    pub fn evaluate_all(&self, ctx: &InspectionContext) -> PanoptikonReport {
        let mut verdicts = Vec::with_capacity(self.modules.len());
        let mut upstream_blocks = ctx.upstream_blocks.clone();
        let mut suppressed_count = 0usize;

        for module in &self.modules {
            let id = module.id();
            if id == ModuleId::Moloch {
                continue;
            }
            let raw_verdict = if ctx.disabled_modules.contains(&id) {
                ModuleVerdict::pass(id, 1000)
            } else {
                module.evaluate(ctx)
            };
            let (verdict, removed) = Self::apply_ignore_rules(id, raw_verdict, &ctx.ignore_rules);
            suppressed_count += removed;
            if verdict.status == VerdictStatus::Block {
                upstream_blocks.push(verdict.name.clone());
            }
            verdicts.push(verdict);
        }

        let mut moloch_ctx = ctx.clone();
        moloch_ctx.upstream_blocks = upstream_blocks;
        let moloch_verdict = self.evaluate_one(ModuleId::Moloch, &moloch_ctx);
        verdicts.push(moloch_verdict);

        Self::build_report(verdicts, suppressed_count)
    }
}
