//! Web / Mobile Remote Telemetry Dashboard Micro-Server (Phase 23 / R2).
//!
//! Provides a zero-dependency, safe Rust HTTP/1.1 + Server-Sent Events (SSE) companion
//! micro-server for real-time 9/12-panel cockpit telemetry, mobile viewport adaptation
//! (calibrated for Xiaomi 15 ~393×851 px and desktop displays), and interactive remote actions
//! (layout switching, Theorem 43 Byzantine swarm consensus, and agent permission approvals).
//!
//! # Safety Invariant
//! Strictly `#![forbid(unsafe_code)]` enforced workspace-wide.

#![forbid(unsafe_code)]

use crate::approvals::ApprovalStore;
use crate::cockpit::{CockpitController, CockpitLayout, CockpitSnapshot};
use crate::mesh_sync::PeerIdentity;
use crate::multi_agent_collab::{ExternalAgentKind, MultiAgentCollabManager};
use crate::multi_agent_consensus::{
    AgentPatchProposal, ProposalScoreVector, SwarmCodeConsensusEngine,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Error as IoError, ErrorKind, Read, Result as IoResult, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Maximum allowed HTTP POST body size (64 KB) to prevent memory exhaustion.
pub const MAX_HTTP_BODY_BYTES: usize = 64 * 1024;
pub(super) const MAX_HTTP_HEADERS: usize = 64;
pub(super) const MAX_HTTP_HEADER_BYTES: usize = 8192;
pub(super) const MAX_SSE_CLIENTS: usize = 32;
pub(super) const MAX_PUSH_SUBSCRIPTIONS: usize = 32;

/// Default SSE broadcast tick interval in milliseconds (1 Hz).
pub const DEFAULT_SSE_TICK_MS: u64 = 1000;

/// Embedded zero-dependency HTML5/CSS3/JS single-page dashboard calibrated for
/// Xiaomi 15 mobile (~393×851 px, 20:9 aspect ratio) and desktop viewports.
pub mod assets;
pub mod pairing;
mod routes;
pub use assets::*;
pub use pairing::*;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Pure RFC 3174 SHA-1 digest implementation strictly under `#![forbid(unsafe_code)]`.
pub fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0x00);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut offset = 0;
    while offset + 64 <= msg.len() {
        let chunk = &msg[offset..offset + 64];
        offset += 64;
        let mut w = [0u32; 80];
        for (i, slot) in w.iter_mut().take(16).enumerate() {
            let start = i * 4;
            *slot = u32::from_be_bytes([
                chunk[start],
                chunk[start + 1],
                chunk[start + 2],
                chunk[start + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let mut a = h0;
        let mut b = h1;
        let mut c = h2;
        let mut d = h3;
        let mut e = h4;

        for (i, &item) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };

            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(item);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }

        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

/// Compute `Sec-WebSocket-Accept` from `Sec-WebSocket-Key` per RFC 6455 Section 1.3.
pub fn compute_websocket_accept(sec_key: &str) -> String {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as BASE64;
    let combined = format!("{}{}", sec_key.trim(), WS_GUID);
    let digest = sha1_digest(combined.as_bytes());
    BASE64.encode(digest)
}

/// Encode an unmasked server text frame per RFC 6455.
pub fn encode_ws_text_frame(payload: &[u8]) -> Vec<u8> {
    let mut header = Vec::with_capacity(10 + payload.len());
    header.push(0x81); // FIN + opcode 0x1 (text)
    let len = payload.len();
    if len <= 125 {
        header.push(len as u8);
    } else if len <= 65535 {
        header.push(126);
        header.extend_from_slice(&(len as u16).to_be_bytes());
    } else {
        header.push(127);
        header.extend_from_slice(&(len as u64).to_be_bytes());
    }
    header.extend_from_slice(payload);
    header
}

/// Read and decode a client WebSocket frame (unmasking payload per RFC 6455).
pub fn read_client_ws_frame(stream: &mut TcpStream) -> IoResult<Option<(u8, Vec<u8>)>> {
    let mut hdr = [0u8; 2];
    match stream.read_exact(&mut hdr) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::WouldBlock || e.kind() == ErrorKind::TimedOut => {
            return Ok(None);
        }
        Err(e) => return Err(e),
    }

    let opcode = hdr[0] & 0x0F;
    let masked = (hdr[1] & 0x80) != 0;
    let mut payload_len = (hdr[1] & 0x7F) as usize;

    if payload_len == 126 {
        let mut ext = [0u8; 2];
        stream.read_exact(&mut ext)?;
        payload_len = u16::from_be_bytes(ext) as usize;
    } else if payload_len == 127 {
        let mut ext = [0u8; 8];
        stream.read_exact(&mut ext)?;
        payload_len = u64::from_be_bytes(ext) as usize;
    }

    if payload_len > 1024 * 1024 {
        return Err(IoError::new(
            ErrorKind::InvalidData,
            "WebSocket frame exceeds 1MB",
        ));
    }

    let mask_key = if masked {
        let mut key = [0u8; 4];
        stream.read_exact(&mut key)?;
        Some(key)
    } else {
        None
    };

    let mut payload = vec![0u8; payload_len];
    if payload_len > 0 {
        stream.read_exact(&mut payload)?;
    }

    if let Some(key) = mask_key {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= key[i % 4];
        }
    }

    Ok(Some((opcode, payload)))
}

// ============================================================================
// Sequenced Telemetry & Reconnect Sync Ring Buffer (Milestone M3)
// ============================================================================

/// Individual sequenced telemetry packet stored in server ring buffer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SequencedTelemetryPacket {
    pub sequence_id: u64,
    pub timestamp_ms: u64,
    pub kind: String,
    pub payload: Value,
}

pub enum SyncQueryResult {
    UpToDate {
        current_seq: u64,
    },
    CatchUp {
        current_seq: u64,
        packets: Vec<SequencedTelemetryPacket>,
    },
    GapOverflow {
        current_seq: u64,
        oldest_available_seq: u64,
    },
}

pub struct TelemetryRingBuffer {
    capacity: usize,
    buffer: Vec<Option<SequencedTelemetryPacket>>,
    head: usize,
    next_sequence_id: u64,
    oldest_sequence_id: u64,
}

impl TelemetryRingBuffer {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(64);
        Self {
            capacity: cap,
            buffer: vec![None; cap],
            head: 0,
            next_sequence_id: 1,
            oldest_sequence_id: 1,
        }
    }

    pub fn push(&mut self, kind: &str, payload: Value, timestamp_ms: u64) -> u64 {
        let seq = self.next_sequence_id;
        self.next_sequence_id += 1;

        let packet = SequencedTelemetryPacket {
            sequence_id: seq,
            timestamp_ms,
            kind: kind.to_string(),
            payload,
        };

        self.buffer[self.head] = Some(packet);
        self.head = (self.head + 1) % self.capacity;

        if seq > self.capacity as u64 {
            self.oldest_sequence_id = seq - self.capacity as u64 + 1;
        } else {
            self.oldest_sequence_id = 1;
        }

        seq
    }

    pub fn query_missing(&self, since_seq: u64, since_timestamp_ms: u64) -> SyncQueryResult {
        let current_seq = self.next_sequence_id - 1;

        if since_seq >= current_seq {
            return SyncQueryResult::UpToDate { current_seq };
        }

        if since_seq > 0 && since_seq < self.oldest_sequence_id {
            return SyncQueryResult::GapOverflow {
                current_seq,
                oldest_available_seq: self.oldest_sequence_id,
            };
        }

        let mut packets = Vec::new();
        for item in self.buffer.iter().flatten() {
            if item.sequence_id > since_seq && item.timestamp_ms >= since_timestamp_ms {
                packets.push(item.clone());
            }
        }
        packets.sort_by_key(|p| p.sequence_id);

        SyncQueryResult::CatchUp {
            current_seq,
            packets,
        }
    }

    pub fn current_seq(&self) -> u64 {
        self.next_sequence_id - 1
    }

    pub fn oldest_seq(&self) -> u64 {
        self.oldest_sequence_id
    }
}

// ============================================================================
// Web Push Subscriptions and Notification Dispatcher (Milestone M3)
// ============================================================================

/// Registered Web Push client subscription (W3C Push API / RFC 8291).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushSubscription {
    pub endpoint: String,
    pub p256dh_key: String,
    pub auth_token: String,
    pub created_at_ms: u64,
    pub user_agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushSubscribeRequest {
    pub endpoint: String,
    pub p256dh_key: Option<String>,
    pub auth_token: Option<String>,
    pub keys: Option<PushSubscriptionKeys>,
    pub user_agent: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushSubscriptionKeys {
    pub p256dh: String,
    pub auth: String,
}

impl PushSubscribeRequest {
    pub fn into_subscription(self, now_ms: u64) -> Result<PushSubscription, &'static str> {
        let endpoint = self.endpoint.trim().to_string();
        let Ok(parsed) = url::Url::parse(&endpoint) else {
            return Err("invalid_or_missing_endpoint");
        };
        let Some(host) = parsed.host_str() else {
            return Err("invalid_or_missing_endpoint");
        };
        let is_loopback_name = host.eq_ignore_ascii_case("localhost") || host == "127.0.0.1";
        match parsed.scheme() {
            "https" => {}
            "http" if is_loopback_name => {}
            "http" => return Err("endpoint_must_use_https"),
            _ => return Err("invalid_or_missing_endpoint"),
        }
        if let Ok(ip) = host.parse::<std::net::IpAddr>() {
            let disallowed = match ip {
                std::net::IpAddr::V4(v4) => {
                    v4.is_private()
                        || v4.is_link_local()
                        || v4.is_unspecified()
                        || v4.is_multicast()
                        || (v4.is_loopback() && parsed.scheme() == "https")
                }
                std::net::IpAddr::V6(v6) => {
                    v6.is_unspecified()
                        || v6.is_multicast()
                        || v6.is_loopback()
                        || (v6.segments()[0] & 0xfe00) == 0xfc00
                        || (v6.segments()[0] & 0xffc0) == 0xfe80
                }
            };
            if disallowed {
                return Err("endpoint_private_ip_rejected");
            }
        }

        let (p256dh, auth) = if let Some(keys) = self.keys {
            (keys.p256dh.trim().to_string(), keys.auth.trim().to_string())
        } else {
            (
                self.p256dh_key.unwrap_or_default().trim().to_string(),
                self.auth_token.unwrap_or_default().trim().to_string(),
            )
        };

        if p256dh.is_empty() {
            return Err("missing_p256dh_key");
        }
        if auth.is_empty() {
            return Err("missing_auth_token");
        }

        Ok(PushSubscription {
            endpoint,
            p256dh_key: p256dh,
            auth_token: auth,
            created_at_ms: now_ms,
            user_agent: self.user_agent,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PushAlertType {
    ByzantineEquivocation,
    CriticalTestRegression,
    ConsensusQuorumCompleted,
}

impl PushAlertType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::ByzantineEquivocation => "byzantine_equivocation",
            Self::CriticalTestRegression => "critical_test_regression",
            Self::ConsensusQuorumCompleted => "consensus_quorum_completed",
        }
    }

    pub fn default_severity(&self) -> &'static str {
        match self {
            Self::ByzantineEquivocation => "CRITICAL",
            Self::CriticalTestRegression => "HIGH",
            Self::ConsensusQuorumCompleted => "INFO",
        }
    }

    pub fn default_target_view(&self) -> &'static str {
        match self {
            Self::ByzantineEquivocation => "/#security",
            Self::CriticalTestRegression => "/#canary",
            Self::ConsensusQuorumCompleted => "/#consensus",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushActionData {
    pub target_view: String,
    pub alert_id: String,
    pub severity: String,
    pub metadata: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushNotificationPayload {
    pub alert_type: PushAlertType,
    pub title: String,
    pub body: String,
    pub icon: String,
    pub badge: String,
    pub tag: String,
    pub timestamp_ms: u64,
    pub cryptographic_digest: String,
    pub action_data: PushActionData,
}

impl PushNotificationPayload {
    pub fn new(
        alert_type: PushAlertType,
        title: impl Into<String>,
        body: impl Into<String>,
        tag: impl Into<String>,
        action_data: PushActionData,
        now_ms: u64,
    ) -> Self {
        let title = title.into();
        let body = body.into();
        let tag = tag.into();
        let icon = match alert_type {
            PushAlertType::ByzantineEquivocation => "/icons/alert-critical.png".to_string(),
            PushAlertType::CriticalTestRegression => "/icons/alert-regression.png".to_string(),
            PushAlertType::ConsensusQuorumCompleted => "/icons/alert-quorum.png".to_string(),
        };
        let badge = "/icons/badge-pandora.png".to_string();

        let mut hasher = Sha256::new();
        hasher.update(b"PANDORA_PUSH_V1:");
        hasher.update(alert_type.as_str().as_bytes());
        hasher.update(title.as_bytes());
        hasher.update(body.as_bytes());
        hasher.update(action_data.target_view.as_bytes());
        hasher.update(action_data.alert_id.as_bytes());
        hasher.update(now_ms.to_be_bytes());
        for (k, v) in &action_data.metadata {
            hasher.update(k.as_bytes());
            hasher.update(v.as_bytes());
        }
        let digest_hex = format!("{:x}", hasher.finalize());
        let cryptographic_digest = format!("PANDORA_PUSH_V1:{digest_hex}");

        Self {
            alert_type,
            title,
            body,
            icon,
            badge,
            tag,
            timestamp_ms: now_ms,
            cryptographic_digest,
            action_data,
        }
    }

    pub fn byzantine_equivocation(
        voter: &str,
        proposal: &str,
        details: Option<&str>,
        now_ms: u64,
    ) -> Self {
        let alert_id = format!("equiv-{proposal}-{voter}-{now_ms}");
        let mut metadata = BTreeMap::new();
        metadata.insert("voter_node_id".to_string(), voter.to_string());
        metadata.insert("proposal_id".to_string(), proposal.to_string());
        metadata.insert("action".to_string(), "QUARANTINE_NODE".to_string());
        metadata.insert(
            "theorem".to_string(),
            "Theorem 47 Byzantine Equivocation Lemma 47.2".to_string(),
        );
        if let Some(d) = details {
            metadata.insert("details".to_string(), d.to_string());
        }

        let action_data = PushActionData {
            target_view: "/#security".to_string(),
            alert_id,
            severity: "CRITICAL".to_string(),
            metadata,
        };

        Self::new(
            PushAlertType::ByzantineEquivocation,
            format!("🚨 [CRITICAL] Byzantine Equivocation: {voter}"),
            format!(
                "Node '{voter}' cast conflicting/divergent votes on proposal '{proposal}'. Node quarantined."
            ),
            format!("pandora-equivocation-{proposal}"),
            action_data,
            now_ms,
        )
    }

    pub fn critical_test_regression(
        canary_id: &str,
        lcb95: f64,
        baseline: f64,
        passes: u32,
        failures: u32,
        now_ms: u64,
    ) -> Self {
        let alert_id = format!("regr-{canary_id}-{now_ms}");
        let mut metadata = BTreeMap::new();
        metadata.insert("canary_id".to_string(), canary_id.to_string());
        metadata.insert("lcb95".to_string(), format!("{lcb95:.4}"));
        metadata.insert("baseline".to_string(), format!("{baseline:.4}"));
        metadata.insert("passes".to_string(), passes.to_string());
        metadata.insert("failures".to_string(), failures.to_string());
        metadata.insert("action".to_string(), "ABORT_PROMOTION".to_string());

        let action_data = PushActionData {
            target_view: "/#canary".to_string(),
            alert_id,
            severity: "HIGH".to_string(),
            metadata,
        };

        Self::new(
            PushAlertType::CriticalTestRegression,
            format!("⚠️ [REGRESSION] Canary LCB95 Breach: {canary_id}"),
            format!(
                "Canary '{canary_id}' failed Bayesian gate (LCB95 {lcb95:.4} <= baseline {baseline:.4}, {passes}P/{failures}F). Mainline promotion aborted."
            ),
            format!("pandora-canary-regr-{canary_id}"),
            action_data,
            now_ms,
        )
    }

    pub fn consensus_quorum_completed(
        proposal_id: &str,
        winning_agent: &str,
        quorum_size: usize,
        total_nodes: usize,
        certificate_digest: &str,
        now_ms: u64,
    ) -> Self {
        let alert_id = format!("quorum-{proposal_id}-{now_ms}");
        let mut metadata = BTreeMap::new();
        metadata.insert("proposal_id".to_string(), proposal_id.to_string());
        metadata.insert("winning_agent".to_string(), winning_agent.to_string());
        metadata.insert("quorum_size".to_string(), quorum_size.to_string());
        metadata.insert("total_nodes".to_string(), total_nodes.to_string());
        metadata.insert(
            "certificate_digest".to_string(),
            certificate_digest.to_string(),
        );
        metadata.insert("action".to_string(), "STAGE_PROMOTION".to_string());

        let action_data = PushActionData {
            target_view: "/#consensus".to_string(),
            alert_id,
            severity: "INFO".to_string(),
            metadata,
        };

        Self::new(
            PushAlertType::ConsensusQuorumCompleted,
            format!("✅ [QUORUM] Consensus Achieved: {proposal_id}"),
            format!(
                "Supermajority quorum reached ({quorum_size}/{total_nodes} nodes) for proposal '{proposal_id}' by {winning_agent}. Staged for promotion with cert {certificate_digest}."
            ),
            format!("pandora-quorum-{proposal_id}"),
            action_data,
            now_ms,
        )
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PushDispatchSummary {
    pub total_subscriptions: usize,
    pub successfully_dispatched: usize,
    pub failed_dispatches: usize,
    pub pruned_subscriptions: usize,
    pub cryptographic_digest: String,
    pub timestamp_ms: u64,
}

/// Configuration for the embedded Cockpit Web Micro-Server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CockpitWebConfig {
    pub bind_addr: String,
    pub port: u16,
    pub initial_layout: CockpitLayout,
    pub sse_tick_interval_ms: u64,
}

impl Default for CockpitWebConfig {
    fn default() -> Self {
        Self {
            bind_addr: "127.0.0.1".to_string(),
            port: 8080,
            initial_layout: CockpitLayout::TwelvePanel,
            sse_tick_interval_ms: DEFAULT_SSE_TICK_MS,
        }
    }
}

/// Request payload for `POST /api/action/layout`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LayoutActionRequest {
    pub layout: String,
}

/// Request payload for `POST /api/action/consensus`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConsensusActionRequest {
    pub threshold: Option<f64>,
    pub divergence: Option<f64>,
}

/// Request payload for `POST /api/action/approve`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApproveActionRequest {
    pub approval_id: String,
    pub allow: bool,
    pub approver_id: Option<String>,
}

/// Format a Server-Sent Events (SSE) frame following RFC 8895.
pub fn format_sse_event(event_type: &str, id: u64, payload: &Value) -> String {
    let data = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
    format!("event: {event_type}\nid: {id}\ndata: {data}\n\n")
}

/// Embedded zero-dependency HTTP/1.1 and SSE micro-server for the Mission-Control Cockpit.
pub struct CockpitWebServer {
    config: CockpitWebConfig,
    local_addr: SocketAddr,
    listener: TcpListener,
    controller: Arc<Mutex<CockpitController>>,
    approval_store: Option<Arc<ApprovalStore>>,
    approvals_map: Arc<Mutex<BTreeMap<String, String>>>,
    sse_clients: Arc<Mutex<Vec<TcpStream>>>,
    ws_clients: Arc<Mutex<Vec<TcpStream>>>,
    shutdown_flag: Arc<AtomicBool>,
    pairing_manager: Arc<Mutex<PairingManager>>,
    telemetry_ring: Arc<Mutex<TelemetryRingBuffer>>,
    push_subscriptions: Arc<Mutex<BTreeMap<String, PushSubscription>>>,
    recent_alerts: Arc<Mutex<Vec<PushNotificationPayload>>>,
    cron_monitor: Option<Arc<(std::path::PathBuf, std::path::PathBuf)>>,
}

impl CockpitWebServer {
    /// Bind and initialize a new `CockpitWebServer` instance.
    pub fn new(
        port: u16,
        bind_addr: &str,
        controller: Arc<Mutex<CockpitController>>,
        approval_store: Option<Arc<ApprovalStore>>,
    ) -> IoResult<Self> {
        let is_loopback = bind_addr.eq_ignore_ascii_case("localhost")
            || bind_addr
                .parse::<std::net::IpAddr>()
                .is_ok_and(|ip| ip.is_loopback());
        if !is_loopback {
            return Err(std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                format!("cockpit_web refuses to bind non-loopback address '{bind_addr}'"),
            ));
        }
        let addr_str = format!("{bind_addr}:{port}");
        let listener = TcpListener::bind(&addr_str)?;
        listener.set_nonblocking(true)?;
        let local_addr = listener.local_addr()?;

        let initial_layout = controller
            .lock()
            .map(|c| c.capture_snapshot(0).layout)
            .unwrap_or(CockpitLayout::TwelvePanel);

        let config = CockpitWebConfig {
            bind_addr: bind_addr.to_string(),
            port: local_addr.port(),
            initial_layout,
            sse_tick_interval_ms: DEFAULT_SSE_TICK_MS,
        };

        let identity = PeerIdentity::new_random();
        let pairing_manager = Arc::new(Mutex::new(PairingManager::new(identity)));
        let telemetry_ring = Arc::new(Mutex::new(TelemetryRingBuffer::new(256)));
        let push_subscriptions = Arc::new(Mutex::new(BTreeMap::new()));
        let recent_alerts = Arc::new(Mutex::new(Vec::new()));

        Ok(Self {
            config,
            local_addr,
            listener,
            controller,
            approval_store,
            approvals_map: Arc::new(Mutex::new(BTreeMap::new())),
            sse_clients: Arc::new(Mutex::new(Vec::new())),
            ws_clients: Arc::new(Mutex::new(Vec::new())),
            shutdown_flag: Arc::new(AtomicBool::new(false)),
            pairing_manager,
            telemetry_ring,
            push_subscriptions,
            recent_alerts,
            cron_monitor: None,
        })
    }

    /// Create a `CockpitWebServer` from a `CockpitWebConfig`.
    pub fn with_config(
        config: CockpitWebConfig,
        approval_store: Option<Arc<ApprovalStore>>,
    ) -> IoResult<Self> {
        let controller = Arc::new(Mutex::new(CockpitController::new(config.initial_layout)));
        let mut server = Self::new(config.port, &config.bind_addr, controller, approval_store)?;
        server.config.sse_tick_interval_ms = config.sse_tick_interval_ms.max(50);
        Ok(server)
    }

    /// Attach a `CronEngine` (`jobs.json` + workspace directory) for background monitor-mode execution.
    pub fn with_cron_monitor(
        mut self,
        storage_path: impl Into<std::path::PathBuf>,
        workspace_dir: impl Into<std::path::PathBuf>,
    ) -> Self {
        self.cron_monitor = Some(Arc::new((storage_path.into(), workspace_dir.into())));
        self
    }

    /// Return the bound socket address (useful when bound to port `0`).
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Return the bound TCP port.
    pub fn port(&self) -> u16 {
        self.local_addr.port()
    }

    /// Return the configured bind address string.
    pub fn bind_addr(&self) -> &str {
        &self.config.bind_addr
    }

    /// Return a cloneable handle to the shutdown flag.
    pub fn shutdown_handle(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.shutdown_flag)
    }

    /// Return a cloneable handle to the pairing manager.
    pub fn pairing_manager_handle(&self) -> Arc<Mutex<PairingManager>> {
        Arc::clone(&self.pairing_manager)
    }

    /// Return a cloneable handle to the telemetry ring buffer.
    pub fn telemetry_ring_handle(&self) -> Arc<Mutex<TelemetryRingBuffer>> {
        Arc::clone(&self.telemetry_ring)
    }

    /// Return a cloneable handle to the push subscription registry.
    pub fn push_subscriptions_handle(&self) -> Arc<Mutex<BTreeMap<String, PushSubscription>>> {
        Arc::clone(&self.push_subscriptions)
    }

    /// Return a cloneable handle to the recent alerts buffer.
    pub fn recent_alerts_handle(&self) -> Arc<Mutex<Vec<PushNotificationPayload>>> {
        Arc::clone(&self.recent_alerts)
    }

    /// Dispatch a push notification payload across all subscriptions, SSE, and WebSocket channels.
    pub fn dispatch_push_alert(&self, payload: PushNotificationPayload) -> PushDispatchSummary {
        Self::dispatch_alert_internal(
            &self.push_subscriptions,
            &self.recent_alerts,
            &self.sse_clients,
            &self.ws_clients,
            payload,
        )
    }

    /// Static helper to dispatch an alert from any worker or thread.
    pub fn dispatch_alert_internal(
        push_subscriptions: &Arc<Mutex<BTreeMap<String, PushSubscription>>>,
        recent_alerts: &Arc<Mutex<Vec<PushNotificationPayload>>>,
        sse_clients: &Arc<Mutex<Vec<TcpStream>>>,
        ws_clients: &Arc<Mutex<Vec<TcpStream>>>,
        payload: PushNotificationPayload,
    ) -> PushDispatchSummary {
        let now_ms = current_epoch_ms();
        let digest = payload.cryptographic_digest.clone();

        // 1. Record in recent alerts buffer (bounded to 100 entries)
        if let Ok(mut alerts) = recent_alerts.lock() {
            alerts.push(payload.clone());
            if alerts.len() > 100 {
                alerts.remove(0);
            }
        }

        // 2. Broadcast immediately over SSE (`event: push_alert`)
        let payload_val = serde_json::to_value(&payload).unwrap_or_default();
        Self::broadcast_sse(sse_clients, "push_alert", &payload_val);

        // 3. Broadcast immediately over WebSocket (`"event": "push_alert"`)
        Self::broadcast_ws(
            ws_clients,
            &json!({
                "event": "push_alert",
                "timestamp_ms": now_ms,
                "alert": &payload_val,
            }),
        );

        // 4. Dispatch via HTTP POST to registered Web Push endpoints
        let subscriptions: Vec<PushSubscription> = match push_subscriptions.lock() {
            Ok(guard) => guard.values().cloned().collect(),
            Err(p) => p.into_inner().values().cloned().collect(),
        };

        let total = subscriptions.len();
        let mut success = 0;
        let mut failed = 0;
        let mut pruned = Vec::new();

        if total > 0 {
            static PUSH_HTTP_CLIENT: std::sync::OnceLock<reqwest::blocking::Client> =
                std::sync::OnceLock::new();
            let client = PUSH_HTTP_CLIENT.get_or_init(|| {
                reqwest::blocking::Client::builder()
                    .timeout(Duration::from_secs(3))
                    .build()
                    .unwrap_or_default()
            });

            let json_body = serde_json::to_string(&payload).unwrap_or_default();

            for sub in subscriptions {
                let res = client
                    .post(&sub.endpoint)
                    .header("Content-Type", "application/json")
                    .header("TTL", "86400")
                    .header("Urgency", "high")
                    .body(json_body.clone())
                    .send();

                match res {
                    Ok(resp) => {
                        let status = resp.status().as_u16();
                        if (200..300).contains(&status) {
                            success += 1;
                        } else if status == 404 || status == 410 {
                            pruned.push(sub.endpoint.clone());
                            failed += 1;
                        } else {
                            failed += 1;
                        }
                    }
                    Err(_) => {
                        failed += 1;
                    }
                }
            }

            if !pruned.is_empty()
                && let Ok(mut guard) = push_subscriptions.lock()
            {
                for endpoint in &pruned {
                    guard.remove(endpoint);
                }
            }
        }

        PushDispatchSummary {
            total_subscriptions: total,
            successfully_dispatched: success,
            failed_dispatches: failed,
            pruned_subscriptions: pruned.len(),
            cryptographic_digest: digest,
            timestamp_ms: now_ms,
        }
    }

    /// Configure a live telemetry snapshot path on the server's [`CockpitController`].
    pub fn with_telemetry_path(self, path: impl Into<std::path::PathBuf>) -> Self {
        let path = path.into();
        if let Ok(mut guard) = self.controller.lock() {
            guard.set_telemetry_path(Some(path));
        }
        self
    }

    /// Return a cloneable handle to the cockpit controller.
    pub fn controller_handle(&self) -> Arc<Mutex<CockpitController>> {
        Arc::clone(&self.controller)
    }

    /// Signal the server loop to stop cleanly.
    pub fn shutdown(&self) {
        self.shutdown_flag.store(true, Ordering::SeqCst);
    }

    /// Capture a current snapshot JSON value with status, digest, and live distillation telemetry metadata.
    pub fn current_snapshot_json(controller: &Arc<Mutex<CockpitController>>) -> Value {
        let now_ms = current_epoch_ms();
        let (snap, telemetry): (
            CockpitSnapshot,
            Option<pandora_types::DistillationTelemetrySnapshot>,
        ) = match controller.lock() {
            Ok(guard) => {
                let t = guard.load_telemetry();
                let s = guard.capture_snapshot_with_telemetry(now_ms, t.as_ref());
                (s, t)
            }
            Err(poisoned) => {
                let guard = poisoned.into_inner();
                let t = guard.load_telemetry();
                let s = guard.capture_snapshot_with_telemetry(now_ms, t.as_ref());
                (s, t)
            }
        };
        let mut val = serde_json::to_value(&snap).unwrap_or_else(|_| json!({}));
        if let Some(obj) = val.as_object_mut() {
            obj.insert("status".to_string(), json!("ok"));
            let digest = obj
                .get("snapshot_digest")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !digest.starts_with("PANDORA_COCKPIT_V1:") {
                obj.insert(
                    "snapshot_digest".to_string(),
                    json!(format!("PANDORA_COCKPIT_V1:{digest}")),
                );
            }
            if let Some(t) = telemetry {
                obj.insert("telemetry".to_string(), json!(t));
            }
        }
        val
    }

    /// Broadcast an SSE frame to all active client streams, pruning disconnected sockets.
    fn broadcast_sse(sse_clients: &Arc<Mutex<Vec<TcpStream>>>, event_type: &str, payload: &Value) {
        let now_ms = current_epoch_ms();
        let frame = format_sse_event(event_type, now_ms, payload);
        if let Ok(mut clients) = sse_clients.lock() {
            clients.retain_mut(|stream| {
                stream.write_all(frame.as_bytes()).is_ok()
                    && stream.write_all(b": keepalive\n\n").is_ok()
                    && stream.flush().is_ok()
            });
        }
    }

    /// Broadcast an RFC 6455 unmasked text frame to all active WebSocket clients.
    fn broadcast_ws(ws_clients: &Arc<Mutex<Vec<TcpStream>>>, payload: &Value) {
        let text = serde_json::to_string(payload).unwrap_or_else(|_| "{}".to_string());
        let frame = encode_ws_text_frame(text.as_bytes());
        if let Ok(mut clients) = ws_clients.lock() {
            clients.retain_mut(|stream| stream.write_all(&frame).is_ok() && stream.flush().is_ok());
        }
    }

    /// Run the blocking accept loop until `shutdown()` is invoked.
    pub fn run(&self) -> IoResult<()> {
        let mut last_tick = std::time::Instant::now();
        let mut last_cron_tick = std::time::Instant::now();
        let cron_poll_duration = Duration::from_secs(5);
        const MAX_CONCURRENT_CONNECTIONS: usize = 64;
        struct ActiveConnGuard(Arc<std::sync::atomic::AtomicUsize>);
        impl Drop for ActiveConnGuard {
            fn drop(&mut self) {
                self.0.fetch_sub(1, Ordering::Relaxed);
            }
        }

        let active_connections = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let tick_duration = Duration::from_millis(self.config.sse_tick_interval_ms.max(50));

        while !self.shutdown_flag.load(Ordering::Relaxed) {
            match self.listener.accept() {
                Ok((mut stream, _peer)) => {
                    if active_connections
                        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                            (n < MAX_CONCURRENT_CONNECTIONS).then_some(n + 1)
                        })
                        .is_err()
                    {
                        let _ = stream.write_all(
                            b"HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                        continue;
                    }
                    let conn_guard = ActiveConnGuard(Arc::clone(&active_connections));
                    let controller = Arc::clone(&self.controller);
                    let approval_store = self.approval_store.clone();
                    let approvals_map = Arc::clone(&self.approvals_map);
                    let sse_clients = Arc::clone(&self.sse_clients);
                    let ws_clients = Arc::clone(&self.ws_clients);
                    let shutdown_flag = Arc::clone(&self.shutdown_flag);
                    let pairing_manager = Arc::clone(&self.pairing_manager);
                    let telemetry_ring = Arc::clone(&self.telemetry_ring);
                    let push_subscriptions = Arc::clone(&self.push_subscriptions);
                    let recent_alerts = Arc::clone(&self.recent_alerts);
                    let cron_monitor = self.cron_monitor.clone();
                    let local_port = self.local_addr.port();
                    thread::spawn(move || {
                        let _guard = conn_guard;
                        let _ = routes::handle_connection(
                            stream,
                            controller,
                            approval_store,
                            approvals_map,
                            sse_clients,
                            ws_clients,
                            shutdown_flag,
                            pairing_manager,
                            telemetry_ring,
                            push_subscriptions,
                            recent_alerts,
                            cron_monitor,
                            local_port,
                        );
                    });
                }
                Err(ref e) if e.kind() == ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(10));
                }
                Err(e) => return Err(e),
            }

            if last_tick.elapsed() >= tick_duration {
                let snap_val = Self::current_snapshot_json(&self.controller);
                let now_ms = current_epoch_ms();
                let seq = if let Ok(mut ring) = self.telemetry_ring.lock() {
                    ring.push("snapshot", snap_val.clone(), now_ms)
                } else {
                    0
                };
                Self::broadcast_sse(&self.sse_clients, "telemetry", &snap_val);
                Self::broadcast_ws(
                    &self.ws_clients,
                    &json!({
                        "event": "telemetry",
                        "sequence_id": seq,
                        "timestamp_ms": now_ms,
                        "snapshot": snap_val,
                    }),
                );
                last_tick = std::time::Instant::now();
            }

            if last_cron_tick.elapsed() >= cron_poll_duration {
                if let Some(ref cm) = self.cron_monitor {
                    let (ref jobs_path, ref workdir) = **cm;
                    if let Ok(engine) = crate::cron_engine::CronEngine::open(jobs_path)
                        && let Ok(results) = engine
                            .execute_due_with_monitor(workdir, (current_epoch_ms() / 1000) as i64)
                    {
                        for res in results {
                            if res.changed {
                                let payload = json!({
                                    "event": "cron_monitor",
                                    "job_id": res.job.id,
                                    "name": res.job.name,
                                    "success": res.execution.success,
                                    "changed": res.changed,
                                    "output": res.execution.output,
                                    "timestamp_ms": current_epoch_ms(),
                                });
                                Self::broadcast_sse(&self.sse_clients, "cron_monitor", &payload);
                                Self::broadcast_ws(&self.ws_clients, &payload);
                            }
                        }
                    }
                }
                last_cron_tick = std::time::Instant::now();
            }
        }

        Ok(())
    }
}

pub(super) fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod m3_web_telemetry_tests {
    use super::*;
    use pandora_types::{
        DistillationTelemetrySnapshot, MartingaleTelemetrySummary, WassersteinTelemetrySummary,
    };
    use std::sync::atomic::{AtomicU64, Ordering};

    static WEB_TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    #[test]
    fn web_snapshot_json_surfaces_live_metrics_and_preserves_telemetry_path_on_layout_switch() {
        let id = WEB_TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "pandora_cockpit_web_test_{}_{id}",
            std::process::id()
        ));
        let tpath = dir.join("cockpit_telemetry.json");
        let w =
            WassersteinTelemetrySummary::new(0.04, 0.20, 0.35, 0.01, 0.50, false, 10, 1e-7, 1e-8)
                .expect("w");
        let m = MartingaleTelemetrySummary::new(
            4,
            1.15,
            1.15,
            0.869,
            20.0,
            -0.02,
            0.25,
            -0.27,
            0.23,
            0.2,
            "continue_monitoring",
        )
        .expect("m");
        let snap = DistillationTelemetrySnapshot::new()
            .with_runtime_counters(2, 19, Some("abcd1234ef567890".to_owned()))
            .with_phase_metrics(Some(w), Some(m), 999);
        crate::distillation::save_telemetry_snapshot(&tpath, &snap).expect("save");

        let controller = Arc::new(Mutex::new(
            CockpitController::new(CockpitLayout::TwelvePanel).with_telemetry_path(&tpath),
        ));
        let json_val = CockpitWebServer::current_snapshot_json(&controller);
        assert_eq!(json_val["status"], "ok");
        assert_eq!(json_val["telemetry"]["pnn_hot_reloads"], 2);
        assert_eq!(json_val["telemetry"]["lats_memo_hits"], 19);
        assert_eq!(
            json_val["telemetry"]["active_pnn_digest"],
            "abcd1234ef567890"
        );

        let panels = json_val["panels"].as_array().expect("panels array");
        let drift = panels
            .iter()
            .find(|p| p["title"] == "[09:Drift-Conformal]")
            .expect("drift panel");
        assert_eq!(drift["metrics"]["wasserstein_w2"], "0.200000");
        assert_eq!(drift["metrics"]["martingale_e_value"], "1.150000");
        assert_eq!(drift["metrics"]["pnn_hot_reloads"], "2");

        // Toggling layout via set_layout preserves telemetry_path.
        controller
            .lock()
            .expect("lock")
            .set_layout(CockpitLayout::NinePanel);
        let after = CockpitWebServer::current_snapshot_json(&controller);
        assert_eq!(after["panel_count"], 9);
        assert_eq!(after["telemetry"]["lats_memo_hits"], 19);

        // DASHBOARD_HTML renders panel metrics rows.
        assert!(DASHBOARD_HTML.contains("p.metrics"));
        assert!(DASHBOARD_HTML.contains("metric-row"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
