//! Wave 9 (`v4.3.9`): Bounded SSE/WS Ring Buffer (`MAX_SSE_CLIENTS=32`),
//! Mobile PWA Approval Queue Descriptor, 60s Pairing Replay Window,
//! Capability-Scoped WebMCP Bridge, Live JEPA+LATS Telemetry Frame,
//! Non-Blocking Render Tick Budget, Offline Approval Deduplicator,
//! Loopback-Only Bind Enforcement, Unified Service Truth Digest, and
//! Monotonic OpenTelemetry Traceparent Span Exporter.

use crate::cockpit::CockpitSnapshot;
use std::collections::{HashSet, VecDeque};
use std::net::IpAddr;

pub const MAX_SSE_CLIENTS: usize = 32;
pub const PAIRING_REPLAY_WINDOW_MS: u64 = 60_000;

/// Feature 81: O(1) bounded SSE/WS client event ring buffer.
#[derive(Debug)]
pub struct BoundedSseRingBuffer {
    capacity: usize,
    frames: VecDeque<String>,
}

impl Default for BoundedSseRingBuffer {
    fn default() -> Self {
        Self::new(MAX_SSE_CLIENTS)
    }
}

impl BoundedSseRingBuffer {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.clamp(1, MAX_SSE_CLIENTS),
            frames: VecDeque::new(),
        }
    }

    pub fn push_o1(&mut self, frame: impl Into<String>) {
        if self.frames.len() >= self.capacity {
            self.frames.pop_front();
        }
        self.frames.push_back(frame.into());
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn is_empty(&self) -> bool {
        self.frames.is_empty()
    }
}

/// Feature 82: Mobile PWA Approval Queue item (`393x851` viewport contract).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MobileApprovalItem {
    pub approval_id: String,
    pub tool_name: String,
    pub risk_level: String,
    pub viewport_compact: bool,
}

/// Feature 83: 60s QR Ed25519 challenge-response replay window guard.
#[derive(Debug, Default)]
pub struct PairingReplayWindow {
    seen_nonces: HashSet<String>,
}

impl PairingReplayWindow {
    pub fn verify_and_consume(
        &mut self,
        nonce: &str,
        issued_at_ms: u64,
        now_ms: u64,
    ) -> Result<(), &'static str> {
        if now_ms.saturating_sub(issued_at_ms) > PAIRING_REPLAY_WINDOW_MS {
            return Err("pairing challenge expired (>60s)");
        }
        if !self.seen_nonces.insert(nonce.to_string()) {
            return Err("pairing challenge replay detected");
        }
        Ok(())
    }
}

/// Feature 84: Capability-scoped WebMCP JSON-RPC bridge gate.
#[derive(Clone, Debug)]
pub struct WebMcpBridgeScope {
    allowed_methods: HashSet<String>,
}

impl WebMcpBridgeScope {
    pub fn new(methods: &[&str]) -> Self {
        Self {
            allowed_methods: methods.iter().map(|m| (*m).to_string()).collect(),
        }
    }

    pub fn authorize_rpc(&self, method: &str) -> Result<(), &'static str> {
        if self.allowed_methods.contains(method) {
            Ok(())
        } else {
            Err("WebMCP method not in capability scope")
        }
    }
}

/// Feature 85: Live JEPA Surprise & LATS Tree Panel telemetry frame.
#[derive(Clone, Debug, PartialEq)]
pub struct LiveJepaLatsTelemetry {
    pub jepa_surprise: f32,
    pub jepa_vicreg_loss: f32,
    pub lats_best_value: f64,
    pub panel_count: usize,
}

impl LiveJepaLatsTelemetry {
    pub fn from_snapshot(snapshot: &CockpitSnapshot, lats_best_value: f64) -> Self {
        Self {
            jepa_surprise: snapshot.jepa_surprise.unwrap_or(0.0),
            jepa_vicreg_loss: snapshot.jepa_vicreg_loss.unwrap_or(0.0),
            lats_best_value,
            panel_count: snapshot.panel_count,
        }
    }
}

/// Feature 86: Non-blocking TUI render tick budget (`<= 16ms` frame budget).
pub fn should_render_tui_frame(
    last_render_ms: u64,
    now_ms: u64,
    min_frame_interval_ms: u64,
) -> bool {
    now_ms.saturating_sub(last_render_ms) >= min_frame_interval_ms.max(1)
}

/// Feature 87: PWA Offline Approval Queue & Idempotent Reconnect deduplicator.
#[derive(Debug, Default)]
pub struct OfflineApprovalDeduplicator {
    processed_ids: HashSet<String>,
}

impl OfflineApprovalDeduplicator {
    pub fn submit_once(&mut self, approval_id: &str) -> bool {
        self.processed_ids.insert(approval_id.to_string())
    }
}

/// Feature 88: Loopback-only bind enforcement (rejects un-paired non-loopback binds).
pub fn validate_cockpit_bind(ip: IpAddr, has_paired_device: bool) -> Result<(), &'static str> {
    if ip.is_loopback() || has_paired_device {
        Ok(())
    } else {
        Err("non-loopback cockpit bind rejected without paired device")
    }
}

/// Feature 89: Unified `RuntimeService` transport truth snapshot check.
pub fn verify_unified_service_digest(cockpit_digest: &str, service_digest: &str) -> bool {
    !cockpit_digest.is_empty() && cockpit_digest == service_digest
}

/// Feature 90: OpenTelemetry monotonic span + W3C `traceparent` formatter.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OtelSpanRecord {
    pub trace_id_hex: String,
    pub span_id_hex: String,
    pub start_ns: u64,
    pub end_ns: u64,
}

impl OtelSpanRecord {
    pub fn new_monotonic(
        trace_id_hex: impl Into<String>,
        span_id_hex: impl Into<String>,
        start_ns: u64,
        end_ns: u64,
    ) -> Result<Self, &'static str> {
        if end_ns < start_ns {
            return Err("non-monotonic span timestamps");
        }
        Ok(Self {
            trace_id_hex: trace_id_hex.into(),
            span_id_hex: span_id_hex.into(),
            start_ns,
            end_ns,
        })
    }

    pub fn traceparent(&self) -> String {
        format!("00-{}-{}-01", self.trace_id_hex, self.span_id_hex)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cockpit::{CockpitController, CockpitLayout};
    use crate::jepa_world_model::JepaWorldModel;

    #[test]
    fn sse_ring_pairing_webmcp_and_jepa_panel_work() {
        let mut ring = BoundedSseRingBuffer::new(2);
        ring.push_o1("f1");
        ring.push_o1("f2");
        ring.push_o1("f3");
        assert_eq!(ring.len(), 2);

        let mut win = PairingReplayWindow::default();
        assert!(win.verify_and_consume("n1", 10_000, 20_000).is_ok());
        assert!(win.verify_and_consume("n1", 10_000, 21_000).is_err());
        assert!(win.verify_and_consume("n2", 10_000, 80_000).is_err());

        let scope = WebMcpBridgeScope::new(&["pandora_approve_proposal"]);
        assert!(scope.authorize_rpc("pandora_approve_proposal").is_ok());
        assert!(scope.authorize_rpc("shell_exec").is_err());

        let mut wm = JepaWorldModel::default();
        let obs = JepaWorldModel::encode_observation("ok");
        let act = JepaWorldModel::encode_action("workspace.read", &[1u8; 32]);
        let rep = wm.observe_transition_and_train(&obs, &act, &obs);
        let snap = CockpitController::new(CockpitLayout::TwelvePanel)
            .capture_snapshot(100)
            .with_jepa_metrics(&rep);
        let live = LiveJepaLatsTelemetry::from_snapshot(&snap, 0.92);
        assert_eq!(live.panel_count, 12);
        assert_eq!(live.jepa_surprise, rep.surprise_zscore);
    }

    #[test]
    fn offline_dedup_loopback_bind_and_otel_span_work() {
        assert!(should_render_tui_frame(100, 116, 16));
        assert!(!should_render_tui_frame(100, 110, 16));

        let mut dedup = OfflineApprovalDeduplicator::default();
        assert!(dedup.submit_once("app-1"));
        assert!(!dedup.submit_once("app-1"));

        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let lan: IpAddr = "192.168.1.50".parse().unwrap();
        assert!(validate_cockpit_bind(lo, false).is_ok());
        assert!(validate_cockpit_bind(lan, false).is_err());
        assert!(validate_cockpit_bind(lan, true).is_ok());

        assert!(verify_unified_service_digest("abc", "abc"));
        let span = OtelSpanRecord::new_monotonic(
            "4bf92f3577b34da6a3ce929d0e0e4736",
            "00f067aa0ba902b7",
            100,
            250,
        )
        .unwrap();
        assert_eq!(
            span.traceparent(),
            "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"
        );
        assert!(OtelSpanRecord::new_monotonic("a", "b", 200, 100).is_err());
    }
}
