//! PROJECT SANJAY — Consolidated Defensive Sovereign Multi-Domain Software Layer.
//!
//! Preserves all 28 canonical SANJAY module identities + Box of Pandora (B.O.P.) kernel
//! and Indra's Net offline relay inside 7 cohesive, zero-dependency, pure-Rust engines
//! (`#![forbid(unsafe_code)]`):
//!
//! 1. [`bus`] — B.O.P. Zero-Trust Bus, Indra's Net, Aegis Cryptographic Veil, Veil of Inanna, Mjolnir Software Mesh
//! 2. [`sentinel`] — Mayan Oracle (JSON feed), NARAD (3-tier alerts), Medusa's Gaze (defensive 7-stage), Loki's Gambit (canary tokens), Hermes (fast-lane queue)
//! 3. [`intel`] — Ankh of Anubis (5-entity graph), Chronos (temporal query), ISHTAR (conformal deviation + 15% safety lock), ARES (correlation), Thoth's Scrutiny (XAI + C2PA provenance), Babel Engine (Indic/code-mixed NLP), Argus Sweep (local feed), plus software geospatial metadata adapters (Heimdall, Eye of Odin, ORION, Ptah)
//! 4. [`command`] — ZACH (read-only COP), Apollo's Pulse (5-min staging buffer + soft-delete), Valkyrie (multi-agent planner), CHANAKYA (role-aware dispatch + ack + feasibility challenge + STOP), HUGIN (software swarm BFT + session IFF)
//! 5. [`resilience`] — Anubis Ledger (immutable SHA-256 hash chain) & Phoenix Core (behavioral quarantine + Merkle rollback + canary rollout + mandatory human notice)
//! 6. [`governance`] — Rudra's Wraith defensive governance (code-enforced T1/T2/T3 tiers, dual-key human authorization, Devil's Advocate counter-argument, Dead-Reckoning lockdown)
//! 7. [`paragon`] — PARAGON (Module 28) sovereign orchestrator & PAFM cascade-failure fallback protocol

pub mod bus;
pub mod command;
pub mod governance;
pub mod intel;
pub mod paragon;
pub mod resilience;
pub mod sentinel;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Functional layer grouping for the 28 SANJAY modules.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SanjayLayer {
    SensoryEdge,
    GeospatialAdapter,
    SemanticIntelligence,
    MissionOrchestration,
    DistributedInfrastructure,
    ProactiveDefense,
    ResilienceAudit,
    GovernanceCrown,
    SovereignBrain,
}

impl SanjayLayer {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SensoryEdge => "sensory_edge",
            Self::GeospatialAdapter => "geospatial_adapter",
            Self::SemanticIntelligence => "semantic_intelligence",
            Self::MissionOrchestration => "mission_orchestration",
            Self::DistributedInfrastructure => "distributed_infrastructure",
            Self::ProactiveDefense => "proactive_defense",
            Self::ResilienceAudit => "resilience_audit",
            Self::GovernanceCrown => "governance_crown",
            Self::SovereignBrain => "sovereign_brain",
        }
    }
}

/// Canonical identifier for all 28 SANJAY modules (preserved verbatim, consolidated into 7 engines).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SanjayModuleId {
    MayanOracle,
    Narad,
    MedusasGaze,
    HeimdallsVision,
    EyeOfOdin,
    Orion,
    PtahsBlueprint,
    AnkhOfAnubis,
    ChronosRepository,
    Ishtar,
    Ares,
    ThothsScrutiny,
    BabelEngine,
    ApollosPulse,
    ValkyrieMissionAgent,
    Hugin,
    ZeusAthenaCommandHub,
    MjolnirTacticalMesh,
    HermesIntelligenceNode,
    AegisCryptographicVeil,
    VeilOfInanna,
    LokisGambit,
    PhoenixCore,
    ArgusSweep,
    AnubisLedger,
    RudrasWraith,
    Chanakya,
    Paragon,
}

/// Static catalog entry describing a SANJAY module and which consolidated engine hosts it.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SanjayModuleSpec {
    pub number: u8,
    pub id: SanjayModuleId,
    pub name: &'static str,
    pub acronym: &'static str,
    pub layer: SanjayLayer,
    pub engine_file: &'static str,
    pub software_mode: &'static str,
    pub recovery_priority: u8,
}

/// All 28 canonical SANJAY modules in numbered order.
pub const ALL_SANJAY_MODULES: [SanjayModuleSpec; 28] = [
    SanjayModuleSpec {
        number: 1,
        id: SanjayModuleId::MayanOracle,
        name: "Mayan Oracle",
        acronym: "M.O.",
        layer: SanjayLayer::SensoryEdge,
        engine_file: "sentinel.rs",
        software_mode: "adapter",
        recovery_priority: 10,
    },
    SanjayModuleSpec {
        number: 2,
        id: SanjayModuleId::Narad,
        name: "NARAD",
        acronym: "N.A.R.A.D.",
        layer: SanjayLayer::SensoryEdge,
        engine_file: "sentinel.rs",
        software_mode: "defensive",
        recovery_priority: 2,
    },
    SanjayModuleSpec {
        number: 3,
        id: SanjayModuleId::MedusasGaze,
        name: "Medusa's Gaze",
        acronym: "M.G.",
        layer: SanjayLayer::ProactiveDefense,
        engine_file: "sentinel.rs",
        software_mode: "defensive",
        recovery_priority: 6,
    },
    SanjayModuleSpec {
        number: 4,
        id: SanjayModuleId::HeimdallsVision,
        name: "Heimdall's Vision",
        acronym: "H.V.",
        layer: SanjayLayer::GeospatialAdapter,
        engine_file: "intel.rs",
        software_mode: "adapter",
        recovery_priority: 20,
    },
    SanjayModuleSpec {
        number: 5,
        id: SanjayModuleId::EyeOfOdin,
        name: "Eye of Odin",
        acronym: "E.O.O.",
        layer: SanjayLayer::GeospatialAdapter,
        engine_file: "intel.rs",
        software_mode: "adapter",
        recovery_priority: 21,
    },
    SanjayModuleSpec {
        number: 6,
        id: SanjayModuleId::Orion,
        name: "ORION",
        acronym: "O.R.I.O.N.",
        layer: SanjayLayer::GeospatialAdapter,
        engine_file: "intel.rs",
        software_mode: "adapter",
        recovery_priority: 22,
    },
    SanjayModuleSpec {
        number: 7,
        id: SanjayModuleId::PtahsBlueprint,
        name: "Ptah's Blueprint",
        acronym: "P.B.",
        layer: SanjayLayer::GeospatialAdapter,
        engine_file: "intel.rs",
        software_mode: "adapter",
        recovery_priority: 23,
    },
    SanjayModuleSpec {
        number: 8,
        id: SanjayModuleId::AnkhOfAnubis,
        name: "Ankh of Anubis",
        acronym: "A.O.A.",
        layer: SanjayLayer::SemanticIntelligence,
        engine_file: "intel.rs",
        software_mode: "full",
        recovery_priority: 12,
    },
    SanjayModuleSpec {
        number: 9,
        id: SanjayModuleId::ChronosRepository,
        name: "Chronos Repository Interface",
        acronym: "C.R.I.",
        layer: SanjayLayer::SemanticIntelligence,
        engine_file: "intel.rs",
        software_mode: "full",
        recovery_priority: 13,
    },
    SanjayModuleSpec {
        number: 10,
        id: SanjayModuleId::Ishtar,
        name: "ISHTAR",
        acronym: "I.S.H.T.A.R.",
        layer: SanjayLayer::SemanticIntelligence,
        engine_file: "intel.rs",
        software_mode: "defensive",
        recovery_priority: 9,
    },
    SanjayModuleSpec {
        number: 11,
        id: SanjayModuleId::Ares,
        name: "ARES",
        acronym: "A.R.E.S.",
        layer: SanjayLayer::SemanticIntelligence,
        engine_file: "intel.rs",
        software_mode: "defensive",
        recovery_priority: 11,
    },
    SanjayModuleSpec {
        number: 12,
        id: SanjayModuleId::ThothsScrutiny,
        name: "Thoth's Scrutiny",
        acronym: "T.S.",
        layer: SanjayLayer::SemanticIntelligence,
        engine_file: "intel.rs",
        software_mode: "defensive",
        recovery_priority: 8,
    },
    SanjayModuleSpec {
        number: 13,
        id: SanjayModuleId::BabelEngine,
        name: "Babel Engine",
        acronym: "B.E.",
        layer: SanjayLayer::SemanticIntelligence,
        engine_file: "intel.rs",
        software_mode: "defensive",
        recovery_priority: 14,
    },
    SanjayModuleSpec {
        number: 14,
        id: SanjayModuleId::ApollosPulse,
        name: "Apollo's Pulse",
        acronym: "A.P.",
        layer: SanjayLayer::MissionOrchestration,
        engine_file: "command.rs",
        software_mode: "defensive",
        recovery_priority: 7,
    },
    SanjayModuleSpec {
        number: 15,
        id: SanjayModuleId::ValkyrieMissionAgent,
        name: "Valkyrie Mission Agent",
        acronym: "V.M.A.",
        layer: SanjayLayer::MissionOrchestration,
        engine_file: "command.rs",
        software_mode: "defensive",
        recovery_priority: 15,
    },
    SanjayModuleSpec {
        number: 16,
        id: SanjayModuleId::Hugin,
        name: "HUGIN",
        acronym: "H.U.G.I.N.",
        layer: SanjayLayer::MissionOrchestration,
        engine_file: "command.rs",
        software_mode: "software_swarm",
        recovery_priority: 16,
    },
    SanjayModuleSpec {
        number: 17,
        id: SanjayModuleId::ZeusAthenaCommandHub,
        name: "Zeus-Athena Command Hub",
        acronym: "Z.A.C.H.",
        layer: SanjayLayer::MissionOrchestration,
        engine_file: "command.rs",
        software_mode: "full",
        recovery_priority: 5,
    },
    SanjayModuleSpec {
        number: 18,
        id: SanjayModuleId::MjolnirTacticalMesh,
        name: "Mjolnir Tactical Mesh",
        acronym: "M.T.M.",
        layer: SanjayLayer::DistributedInfrastructure,
        engine_file: "bus.rs",
        software_mode: "software_mesh",
        recovery_priority: 17,
    },
    SanjayModuleSpec {
        number: 19,
        id: SanjayModuleId::HermesIntelligenceNode,
        name: "Hermes Intelligence Node",
        acronym: "H.I.N.",
        layer: SanjayLayer::DistributedInfrastructure,
        engine_file: "sentinel.rs",
        software_mode: "adapter",
        recovery_priority: 18,
    },
    SanjayModuleSpec {
        number: 20,
        id: SanjayModuleId::AegisCryptographicVeil,
        name: "Aegis Cryptographic Veil",
        acronym: "A.C.V.",
        layer: SanjayLayer::ProactiveDefense,
        engine_file: "bus.rs",
        software_mode: "defensive",
        recovery_priority: 3,
    },
    SanjayModuleSpec {
        number: 21,
        id: SanjayModuleId::VeilOfInanna,
        name: "Veil of Inanna",
        acronym: "V.I.",
        layer: SanjayLayer::ProactiveDefense,
        engine_file: "bus.rs",
        software_mode: "defensive",
        recovery_priority: 19,
    },
    SanjayModuleSpec {
        number: 22,
        id: SanjayModuleId::LokisGambit,
        name: "Loki's Gambit",
        acronym: "L.G.",
        layer: SanjayLayer::ProactiveDefense,
        engine_file: "sentinel.rs",
        software_mode: "defensive",
        recovery_priority: 24,
    },
    SanjayModuleSpec {
        number: 23,
        id: SanjayModuleId::PhoenixCore,
        name: "Phoenix Core",
        acronym: "P.C.",
        layer: SanjayLayer::ResilienceAudit,
        engine_file: "resilience.rs",
        software_mode: "defensive",
        recovery_priority: 6,
    },
    SanjayModuleSpec {
        number: 24,
        id: SanjayModuleId::ArgusSweep,
        name: "Argus Sweep",
        acronym: "A.S.",
        layer: SanjayLayer::SemanticIntelligence,
        engine_file: "intel.rs",
        software_mode: "defensive",
        recovery_priority: 25,
    },
    SanjayModuleSpec {
        number: 25,
        id: SanjayModuleId::AnubisLedger,
        name: "Anubis Ledger",
        acronym: "A.L.",
        layer: SanjayLayer::ResilienceAudit,
        engine_file: "resilience.rs",
        software_mode: "full",
        recovery_priority: 1,
    },
    SanjayModuleSpec {
        number: 26,
        id: SanjayModuleId::RudrasWraith,
        name: "Rudra's Wraith",
        acronym: "R.W.",
        layer: SanjayLayer::GovernanceCrown,
        engine_file: "governance.rs",
        software_mode: "governance_only",
        recovery_priority: 7,
    },
    SanjayModuleSpec {
        number: 27,
        id: SanjayModuleId::Chanakya,
        name: "CHANAKYA",
        acronym: "C.H.A.N.A.K.Y.A.",
        layer: SanjayLayer::MissionOrchestration,
        engine_file: "command.rs",
        software_mode: "defensive",
        recovery_priority: 4,
    },
    SanjayModuleSpec {
        number: 28,
        id: SanjayModuleId::Paragon,
        name: "PARAGON",
        acronym: "P.A.R.A.G.O.N.",
        layer: SanjayLayer::SovereignBrain,
        engine_file: "paragon.rs",
        software_mode: "full",
        recovery_priority: 1,
    },
];

impl SanjayModuleId {
    pub fn spec(self) -> &'static SanjayModuleSpec {
        ALL_SANJAY_MODULES
            .iter()
            .find(|m| m.id == self)
            .expect("every SanjayModuleId exists in ALL_SANJAY_MODULES")
    }

    pub fn slug(self) -> &'static str {
        match self {
            Self::MayanOracle => "mayan-oracle",
            Self::Narad => "narad",
            Self::MedusasGaze => "medusas-gaze",
            Self::HeimdallsVision => "heimdalls-vision",
            Self::EyeOfOdin => "eye-of-odin",
            Self::Orion => "orion",
            Self::PtahsBlueprint => "ptahs-blueprint",
            Self::AnkhOfAnubis => "ankh-of-anubis",
            Self::ChronosRepository => "chronos",
            Self::Ishtar => "ishtar",
            Self::Ares => "ares",
            Self::ThothsScrutiny => "thoths-scrutiny",
            Self::BabelEngine => "babel-engine",
            Self::ApollosPulse => "apollos-pulse",
            Self::ValkyrieMissionAgent => "valkyrie",
            Self::Hugin => "hugin",
            Self::ZeusAthenaCommandHub => "zach",
            Self::MjolnirTacticalMesh => "mjolnir",
            Self::HermesIntelligenceNode => "hermes",
            Self::AegisCryptographicVeil => "aegis",
            Self::VeilOfInanna => "veil-of-inanna",
            Self::LokisGambit => "lokis-gambit",
            Self::PhoenixCore => "phoenix-core",
            Self::ArgusSweep => "argus-sweep",
            Self::AnubisLedger => "anubis-ledger",
            Self::RudrasWraith => "rudras-wraith",
            Self::Chanakya => "chanakya",
            Self::Paragon => "paragon",
        }
    }
}

/// Live health state tracked by Box of Pandora (B.O.P.) for every module.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModuleHealth {
    Healthy,
    Degraded,
    Offline,
    Quarantined,
}

impl ModuleHealth {
    pub const fn is_impaired(self) -> bool {
        !matches!(self, Self::Healthy)
    }
}

/// Autonomy tier enforced in code across PARAGON and Rudra's Wraith governance.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AutonomyTier {
    /// T1: Fully autonomous (routing, telemetry, alerts, ledger writes).
    T1Autonomous,
    /// T2: Timeout-based (120s default window before defensive auto-execution).
    T2Timeout,
    /// T3: Human-only dual-key authorization; NEVER executed autonomously.
    T3HumanOnly,
}

/// Deterministic SHA-256 lowercase hex digest helper (no `std::fmt` loops).
pub(crate) fn sha256_hex(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part);
    }
    let digest = hasher.finalize();
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for b in digest {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Unified SANJAY OS runtime facade inside AGENT-PANDORA.
/// Consolidates all 28 modules into 7 tightly-integrated software engines, paired with
/// the `arXiv:2603.29231v1` live Reliability Science guard (MOP + circuit breakers).
#[derive(Clone, Debug)]
pub struct SanjayKernel {
    pub bus: bus::BopBusEngine,
    pub sentinel: sentinel::SentinelEngine,
    pub intel: intel::IntelEngine,
    pub command: command::CommandEngine,
    pub resilience: resilience::ResilienceEngine,
    pub governance: governance::GovernanceEngine,
    pub paragon: paragon::ParagonEngine,
    pub reliability: crate::reliability_science::EpisodeReliabilityGuard,
    pub settling: crate::reliability_science::SettlingDetector,
}

impl Default for SanjayKernel {
    fn default() -> Self {
        Self::new("bop-local-sovereign-key")
    }
}

impl SanjayKernel {
    /// Initializes the full 28-module SANJAY software kernel with all modules healthy.
    pub fn new(master_seed: &str) -> Self {
        let mut kernel = Self {
            bus: bus::BopBusEngine::new(master_seed),
            sentinel: sentinel::SentinelEngine::default(),
            intel: intel::IntelEngine::default(),
            command: command::CommandEngine::new(master_seed),
            resilience: resilience::ResilienceEngine::default(),
            governance: governance::GovernanceEngine::default(),
            paragon: paragon::ParagonEngine::default(),
            reliability: crate::reliability_science::EpisodeReliabilityGuard::default(),
            settling: crate::reliability_science::SettlingDetector::new(4),
        };
        kernel.resilience.record_audit(
            SanjayModuleId::AnubisLedger,
            "kernel_boot",
            "SANJAY 28-module consolidated software kernel initialized under B.O.P.",
            0,
        );
        kernel
    }

    /// Live long-horizon reliability step monitor (`arXiv:2603.29231v1`):
    /// tracks sliding-window MOP entropy, 120k input token budget, and 3-in-6 `(tool, args)` loops.
    /// On MOP meltdown onset, saves a Phoenix checkpoint, alerts NARAD, logs to Anubis Ledger,
    /// and resets the sliding context window rather than abandoning partial progress.
    pub fn monitor_agent_step(
        &mut self,
        tool_name: &str,
        args_fingerprint: &str,
        step_input_tokens: u64,
        now_unix: u64,
    ) -> crate::reliability_science::ReliabilityIntervention {
        let intervention =
            self.reliability
                .record_step(tool_name, args_fingerprint, step_input_tokens);
        match &intervention {
            crate::reliability_science::ReliabilityIntervention::ContextResetRecommended {
                step,
                reason,
            } => {
                let mut snap_state = BTreeMap::new();
                snap_state.insert("last_tool".to_owned(), tool_name.to_owned());
                snap_state.insert("step".to_owned(), step.to_string());
                self.resilience.capture_snapshot(
                    format!("mop-reset-step-{step}"),
                    snap_state,
                    now_unix,
                );
                self.sentinel.dispatch_narad_alert(
                    SanjayModuleId::Narad,
                    format!("mop:reset:{step}"),
                    reason.clone(),
                    0.72,
                    None,
                    now_unix,
                );
                self.resilience.record_audit(
                    SanjayModuleId::Paragon,
                    "mop_context_reset",
                    reason,
                    now_unix,
                );
                self.reliability.apply_context_reset();
            }
            crate::reliability_science::ReliabilityIntervention::CircuitBreakerTripped {
                step,
                reason,
            } => {
                self.sentinel.dispatch_narad_alert(
                    SanjayModuleId::Narad,
                    format!("reliability:breaker:{step}"),
                    reason.clone(),
                    0.92,
                    None,
                    now_unix,
                );
                self.resilience.record_audit(
                    SanjayModuleId::Paragon,
                    "reliability_circuit_breaker",
                    reason,
                    now_unix,
                );
            }
            crate::reliability_science::ReliabilityIntervention::EntropyWarning { .. }
            | crate::reliability_science::ReliabilityIntervention::Continue => {}
        }
        intervention
    }

    /// Observes a workspace/artifact state hash for fixed-point settling (`arXiv:2612.33758`)
    /// and logs an Anubis Ledger + NARAD advisory when the loop settles.
    pub fn observe_workspace_settling(&mut self, state_hash: &str, now_unix: u64) -> bool {
        let settled = self.settling.observe_state_hash(state_hash);
        if settled {
            let step = self.reliability.step_count();
            self.sentinel.dispatch_narad_alert(
                SanjayModuleId::Narad,
                format!("reliability:settled:{step}"),
                format!("Workspace state trajectory settled at hash {state_hash}"),
                0.65,
                None,
                now_unix,
            );
            self.resilience.record_audit(
                SanjayModuleId::Paragon,
                "settling_detected",
                &format!("settled_hash={state_hash}"),
                now_unix,
            );
        }
        settled
    }

    /// Builds an `AgentRewindCheckpoint` (`arXiv:2608.14380`) using Retry Decontamination
    /// (`arXiv:2605.08563`) and records the checkpoint in the Anubis Ledger.
    pub fn build_decontaminated_rewind(
        &mut self,
        checkpoint_id: &str,
        workspace_merkle_root: &str,
        turns: &[crate::reliability_science::TurnRecord],
        now_unix: u64,
    ) -> crate::reliability_science::AgentRewindCheckpoint {
        let cp =
            self.reliability
                .build_rewind_checkpoint(checkpoint_id, workspace_merkle_root, turns);
        self.resilience.record_audit(
            SanjayModuleId::PhoenixCore,
            "agent_rewind_checkpoint",
            &format!(
                "checkpoint={} step={} clean_turns={} constraints={}",
                cp.checkpoint_id,
                cp.step,
                cp.verified_turn_count,
                cp.avoid_constraints.len()
            ),
            now_unix,
        );
        cp
    }

    /// Resets both MOP sliding-window telemetry and the workspace settling detector
    /// after an operator-approved rewind or fresh episode boundary.
    pub fn reset_reliability_and_settling(&mut self, now_unix: u64) {
        self.reliability.apply_context_reset();
        self.settling.reset();
        self.resilience.record_audit(
            SanjayModuleId::Paragon,
            "reliability_and_settling_reset",
            "Cleared MOP sliding window and SettlingDetector history",
            now_unix,
        );
    }

    /// Bridges a 31-module `PanoptikonReport` into Rudra's Wraith T1/T2/T3 governance gate.
    pub fn governance_tier_for_report(
        &self,
        report: &crate::panoptikon::PanoptikonReport,
        action_summary: &str,
        dual_key: Option<&governance::DualKeyAuthorization>,
        devils_advocate_acknowledged: bool,
    ) -> governance::GateDecision {
        self.governance.evaluate_panoptikon_report(
            report,
            action_summary,
            dual_key,
            devils_advocate_acknowledged,
        )
    }

    /// Returns `true` when the bus is online, PAFM & Dead-Reckoning are clear,
    /// and the Anubis Ledger hash chain is intact.
    pub fn is_healthy_nominal(&self) -> bool {
        self.bus.is_online()
            && !self.paragon.is_pafm_active()
            && !self.governance.is_dead_reckoning_lockdown()
            && self.resilience.verify_ledger_chain()
    }

    /// Evaluates current module health and updates PARAGON PAFM fallback state automatically.
    pub fn evaluate_pafm(&mut self, now_unix: u64) -> paragon::PafmStatus {
        let health_map = self.bus.health_snapshot();
        let status = self.paragon.evaluate_cascade(&health_map, now_unix);
        self.governance.set_pafm_active(status.active);
        self.resilience.record_audit(
            SanjayModuleId::Paragon,
            if status.active {
                "pafm_engaged"
            } else {
                "pafm_standby"
            },
            &format!(
                "impaired={}/{} ({:.1}%), recovery_plan={}",
                status.impaired_count,
                status.total_modules,
                status.impaired_ratio * 100.0,
                status.recovery_queue.len()
            ),
            now_unix,
        );
        status
    }

    /// Generates a read-only Zeus-Athena Command Hub (ZACH) Common Operating Picture snapshot.
    /// ZACH performs zero inference — purely fusion, prioritization, and visibility.
    pub fn zach_cop(&self, now_unix: u64) -> command::ZachOperatingPicture {
        let health: BTreeMap<SanjayModuleId, ModuleHealth> = self.bus.health_snapshot();
        command::CommandEngine::fuse_zach_cop(
            &health,
            &self.sentinel,
            &self.command,
            &self.resilience,
            &self.governance,
            &self.paragon,
            self.bus.offline_queue_len(),
            now_unix,
        )
    }

    /// Unified defensive pipeline merging AGENT-PANDORA's 31-module `PanoptikonKernel`
    /// with the SANJAY sovereign layer:
    /// `PanoptikonKernel::evaluate_all` → NARAD alerts → ISHTAR/ARES correlation →
    /// Thoth XAI rationale + provenance → Anubis hash-chain audit → Rudra's Wraith T1/T2/T3 gate → ZACH COP.
    pub fn inspect_workspace_with_panoptikon(
        &mut self,
        ctx: &crate::panoptikon::InspectionContext,
        action_summary: &str,
        dual_key: Option<&governance::DualKeyAuthorization>,
        devils_advocate_acknowledged: bool,
        now_unix: u64,
    ) -> SanjayInspectionBundle {
        let panoptikon = crate::panoptikon::PanoptikonKernel::new();
        let report = panoptikon.evaluate_all(ctx);

        let mut emitted_alerts = Vec::new();
        for verdict in &report.verdicts {
            for finding in &verdict.findings {
                let score = match finding.severity {
                    crate::panoptikon::FindingSeverity::Critical => 0.95,
                    crate::panoptikon::FindingSeverity::High => 0.82,
                    crate::panoptikon::FindingSeverity::Warn => 0.50,
                    crate::panoptikon::FindingSeverity::Info => 0.20,
                };
                if score >= 0.50
                    && let Some(alert) = self.sentinel.dispatch_narad_alert(
                        SanjayModuleId::Narad,
                        format!("panoptikon:{}:{}", verdict.module_id.slug(), finding.code),
                        format!("[{}] {}", finding.code, finding.message),
                        score,
                        None,
                        now_unix,
                    )
                {
                    emitted_alerts.push(alert);
                }
            }
        }

        let deviation = (1.0 - (report.panoptes_score as f32 / 1000.0)).clamp(0.0, 1.0);
        let forecast = intel::IntelEngine::evaluate_ishtar(deviation, 0.08, 0.0);
        let ares = self.intel.correlate_ares(&emitted_alerts, &forecast);
        let rationale = self.intel.record_xai_rationale(
            format!("panoptikon-scan-{now_unix}"),
            SanjayModuleId::ThothsScrutiny,
            format!(
                "PANOPTIKON score {}/1000 ({:?}): {} blocked, {} warned, {} NARAD alerts correlated.",
                report.panoptes_score,
                report.overall_status,
                report.blocked,
                report.warned,
                emitted_alerts.len()
            ),
            vec![
                format!("panoptes_score={}", report.panoptes_score),
                format!("blocked_modules={}", report.blocked),
                format!("ares_correlation={:.2}", ares.correlation_score),
            ],
            now_unix,
        );
        let gate = self.governance.evaluate_panoptikon_report(
            &report,
            action_summary,
            dual_key,
            devils_advocate_acknowledged,
        );
        self.resilience.record_audit(
            SanjayModuleId::AnubisLedger,
            "panoptikon_integrated_scan",
            &format!(
                "status={:?} score={} gate_allowed={} tier={:?}",
                report.overall_status, report.panoptes_score, gate.allowed, gate.tier
            ),
            now_unix,
        );
        let cop = self.zach_cop(now_unix);

        SanjayInspectionBundle {
            panoptikon_report: report,
            emitted_alerts,
            ares,
            rationale,
            gate,
            cop,
        }
    }
}

/// Unified output of `SanjayKernel::inspect_workspace_with_panoptikon`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SanjayInspectionBundle {
    pub panoptikon_report: crate::panoptikon::PanoptikonReport,
    pub emitted_alerts: Vec<sentinel::NaradAlert>,
    pub ares: intel::AresRecommendation,
    pub rationale: intel::XaiRationale,
    pub gate: governance::GateDecision,
    pub cop: command::ZachOperatingPicture,
}
