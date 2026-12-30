//! Engine 2 — Defensive Sentinel & Telemetry:
//! Mayan Oracle (#01, JSON event adapter), NARAD (#02, 3-tier alerts + dampening),
//! Medusa's Gaze (#03, defensive 7-stage kill-chain detector), Loki's Gambit (#22, defensive
//! canary tokens), and Hermes Intelligence Node (#19, fast-lane priority event queue).

use super::{SanjayModuleId, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// Three-tier NARAD (#02) alert urgency architecture.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlertTier {
    Ambient,
    Watch,
    Critical,
}

/// Defensive 7-stage Cyber Kill Chain classification for Medusa's Gaze (#03).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KillChainStage {
    Recon,
    Weaponization,
    Delivery,
    Exploitation,
    Installation,
    CommandAndControl,
    ActionsOnObjectives,
}

impl KillChainStage {
    /// Recommended defensive containment action for each observed stage.
    pub const fn defensive_action(self) -> &'static str {
        match self {
            Self::Recon => "Trigger Loki canary alert and log probe source",
            Self::Weaponization => "Pre-harden policy rules and update IOC watchlist",
            Self::Delivery => "Quarantine untrusted payload via content_guard",
            Self::Exploitation => "Isolate sandbox container and halt process execution",
            Self::Installation => "Enforce allowlist and trigger Phoenix Merkle rollback",
            Self::CommandAndControl => "Block outbound egress and alert operator via NARAD",
            Self::ActionsOnObjectives => "Enforce DLP egress lock and freeze sensitive vaults",
        }
    }
}

/// Mayan Oracle (#01): bandwidth-collapsed structured metadata event feed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MetadataEvent {
    pub event_id: String,
    pub source_label: String,
    pub object_class: String,
    pub confidence: f32,
    pub raw_bytes_estimate: usize,
    pub metadata_bytes: usize,
    pub timestamp_unix: u64,
}

impl MetadataEvent {
    pub fn bandwidth_reduction_pct(&self) -> f32 {
        if self.raw_bytes_estimate == 0 {
            return 0.0;
        }
        let saved = self.raw_bytes_estimate.saturating_sub(self.metadata_bytes) as f32;
        (saved / self.raw_bytes_estimate as f32) * 100.0
    }
}

/// NARAD (#02): prioritized defensive alert record.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NaradAlert {
    pub alert_id: String,
    pub source_module: SanjayModuleId,
    pub tier: AlertTier,
    pub dedup_key: String,
    pub summary: String,
    pub anomaly_score: f32,
    pub kill_chain_stage: Option<KillChainStage>,
    pub recommended_action: String,
    pub timestamp_unix: u64,
}

/// Loki's Gambit (#22): defensive canary token tripwire.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CanaryToken {
    pub token_id: String,
    pub label: String,
    pub digest: String,
    pub triggered_count: u32,
}

/// Hermes (#19): high-priority fast-lane event record (microsecond-stamped).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct FastLaneEvent {
    pub timestamp_micros: u64,
    pub source: SanjayModuleId,
    pub priority: u8,
    pub payload_summary: String,
}

/// Consolidated defensive Sentinel engine.
#[derive(Clone, Debug)]
pub struct SentinelEngine {
    pub watch_threshold: f32,
    pub critical_threshold: f32,
    pub dampen_window_secs: u64,
    last_seen_dedup: BTreeMap<String, u64>,
    alerts: VecDeque<NaradAlert>,
    metadata_feed: VecDeque<MetadataEvent>,
    canaries: BTreeMap<String, CanaryToken>,
    fast_lane: VecDeque<FastLaneEvent>,
    dampened_count: u64,
    next_alert_seq: u64,
}

impl Default for SentinelEngine {
    fn default() -> Self {
        Self {
            watch_threshold: 0.45,
            critical_threshold: 0.80,
            dampen_window_secs: 60,
            last_seen_dedup: BTreeMap::new(),
            alerts: VecDeque::new(),
            metadata_feed: VecDeque::new(),
            canaries: BTreeMap::new(),
            fast_lane: VecDeque::new(),
            dampened_count: 0,
            next_alert_seq: 1,
        }
    }
}

impl SentinelEngine {
    /// Mayan Oracle (#01): ingests a bandwidth-collapsed structured metadata event.
    pub fn ingest_mayan_event(&mut self, event: MetadataEvent) -> f32 {
        let ratio = event.bandwidth_reduction_pct();
        if self.metadata_feed.len() >= 256 {
            self.metadata_feed.pop_front();
        }
        self.metadata_feed.push_back(event);
        ratio
    }

    pub fn mayan_feed_len(&self) -> usize {
        self.metadata_feed.len()
    }

    /// NARAD (#02): classifies an anomaly score into Ambient/Watch/Critical with false-positive dampening.
    /// Returns `None` if dampened as a duplicate within `dampen_window_secs`.
    pub fn dispatch_narad_alert(
        &mut self,
        source_module: SanjayModuleId,
        dedup_key: impl Into<String>,
        summary: impl Into<String>,
        anomaly_score: f32,
        kill_chain_stage: Option<KillChainStage>,
        now_unix: u64,
    ) -> Option<NaradAlert> {
        let key = dedup_key.into();
        if let Some(&prev_ts) = self.last_seen_dedup.get(&key)
            && now_unix.saturating_sub(prev_ts) < self.dampen_window_secs
            && anomaly_score < self.critical_threshold
        {
            self.dampened_count += 1;
            return None;
        }
        self.last_seen_dedup.insert(key.clone(), now_unix);

        let tier = if anomaly_score >= self.critical_threshold {
            AlertTier::Critical
        } else if anomaly_score >= self.watch_threshold {
            AlertTier::Watch
        } else {
            AlertTier::Ambient
        };

        let seq = self.next_alert_seq;
        self.next_alert_seq += 1;
        let recommended_action = kill_chain_stage
            .map(KillChainStage::defensive_action)
            .unwrap_or(match tier {
                AlertTier::Ambient => "Log telemetry; no intervention required",
                AlertTier::Watch => "Increase monitoring cadence and surface in ZACH",
                AlertTier::Critical => "Escalate to operator and engage containment guardrail",
            })
            .to_owned();

        let alert = NaradAlert {
            alert_id: format!("narad-{seq:06}"),
            source_module,
            tier,
            dedup_key: key,
            summary: summary.into(),
            anomaly_score: anomaly_score.clamp(0.0, 1.0),
            kill_chain_stage,
            recommended_action,
            timestamp_unix: now_unix,
        };
        if self.alerts.len() >= 512 {
            self.alerts.pop_front();
        }
        self.alerts.push_back(alert.clone());
        Some(alert)
    }

    /// Medusa's Gaze (#03 — defensive): maps an observed behavioral signal into a defensive
    /// 7-stage kill-chain classification and dispatches a NARAD alert.
    pub fn classify_defensive_signal(
        &mut self,
        signal_text: &str,
        now_unix: u64,
    ) -> Option<NaradAlert> {
        let lower = signal_text.to_ascii_lowercase();
        let (stage, score) = if lower.contains("exfil") || lower.contains("bulk_dump") {
            (KillChainStage::ActionsOnObjectives, 0.95)
        } else if lower.contains("beacon") || lower.contains("unknown_egress") {
            (KillChainStage::CommandAndControl, 0.90)
        } else if lower.contains("persistence") || lower.contains("cron_tamper") {
            (KillChainStage::Installation, 0.85)
        } else if lower.contains("sandbox_escape") || lower.contains("priv_esc") {
            (KillChainStage::Exploitation, 0.92)
        } else if lower.contains("prompt_injection") || lower.contains("malicious_payload") {
            (KillChainStage::Delivery, 0.78)
        } else if lower.contains("ioc_match") || lower.contains("unpinned_artifact") {
            (KillChainStage::Weaponization, 0.65)
        } else if lower.contains("port_scan") || lower.contains("canary_probe") {
            (KillChainStage::Recon, 0.55)
        } else {
            return None;
        };

        self.dispatch_narad_alert(
            SanjayModuleId::MedusasGaze,
            format!("medusa:{stage:?}"),
            format!("Defensive Medusa classifier matched {stage:?}: {signal_text}"),
            score,
            Some(stage),
            now_unix,
        )
    }

    /// Loki's Gambit (#22 — defensive): registers a canary token tripwire.
    pub fn register_canary(
        &mut self,
        token_id: impl Into<String>,
        label: impl Into<String>,
    ) -> CanaryToken {
        let id = token_id.into();
        let lbl = label.into();
        let digest = sha256_hex(&[b"loki-canary|", id.as_bytes(), b"|", lbl.as_bytes()]);
        let token = CanaryToken {
            token_id: id.clone(),
            label: lbl,
            digest,
            triggered_count: 0,
        };
        self.canaries.insert(id, token.clone());
        token
    }

    /// Loki's Gambit (#22 — defensive): checks if a canary token was accessed and fires a Critical NARAD alert.
    pub fn trip_canary(
        &mut self,
        token_id: &str,
        accessor: &str,
        now_unix: u64,
    ) -> Option<NaradAlert> {
        let label = {
            let entry = self.canaries.get_mut(token_id)?;
            entry.triggered_count += 1;
            entry.label.clone()
        };
        self.dispatch_narad_alert(
            SanjayModuleId::LokisGambit,
            format!("canary:{token_id}"),
            format!("Canary tripwire '{label}' ({token_id}) touched by '{accessor}'"),
            0.96,
            Some(KillChainStage::Recon),
            now_unix,
        )
    }

    /// Bridges AGENT-PANDORA's `content_guard` into NARAD (#02) + Medusa's Gaze (#03):
    /// any quarantined prompt-injection/untrusted payload automatically dispatches a
    /// defensive `KillChainStage::Delivery` alert.
    pub fn assess_untrusted_payload(
        &mut self,
        origin_kind: pandora_types::ContextOriginKind,
        content: &str,
        now_unix: u64,
    ) -> (
        crate::content_guard::UntrustedContentAssessment,
        Option<NaradAlert>,
    ) {
        let assessment = crate::content_guard::assess_untrusted_content(origin_kind, content);
        let alert = if assessment.disposition()
            == crate::content_guard::UntrustedContentDisposition::Quarantined
        {
            let marker = assessment.matched_marker().unwrap_or("untrusted_marker");
            self.dispatch_narad_alert(
                SanjayModuleId::MedusasGaze,
                format!("content_guard:{marker}"),
                format!(
                    "content_guard quarantined {} bytes ({marker}); Medusa Delivery containment engaged",
                    assessment.content_bytes()
                ),
                0.88,
                Some(KillChainStage::Delivery),
                now_unix,
            )
        } else {
            None
        };
        (assessment, alert)
    }

    /// Hermes (#19 — software fast-lane): pushes a high-priority microsecond-stamped event.
    pub fn push_fast_lane(&mut self, event: FastLaneEvent) {
        if self.fast_lane.len() >= 256 {
            self.fast_lane.pop_front();
        }
        self.fast_lane.push_back(event);
    }

    pub fn pop_fast_lane(&mut self) -> Option<FastLaneEvent> {
        self.fast_lane.pop_front()
    }

    pub fn alerts(&self) -> &VecDeque<NaradAlert> {
        &self.alerts
    }

    pub fn critical_alert_count(&self) -> usize {
        self.alerts
            .iter()
            .filter(|a| a.tier == AlertTier::Critical)
            .count()
    }

    pub const fn dampened_count(&self) -> u64 {
        self.dampened_count
    }

    pub fn canary_count(&self) -> usize {
        self.canaries.len()
    }

    pub fn fast_lane_len(&self) -> usize {
        self.fast_lane.len()
    }

    pub fn alert_count(&self) -> usize {
        self.alerts.len()
    }

    pub fn clear_alerts(&mut self) {
        self.alerts.clear();
    }
}
