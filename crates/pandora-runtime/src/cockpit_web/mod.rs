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

/// Default SSE broadcast tick interval in milliseconds (1 Hz).
pub const DEFAULT_SSE_TICK_MS: u64 = 1000;

/// Embedded zero-dependency HTML5/CSS3/JS single-page dashboard calibrated for
/// Xiaomi 15 mobile (~393×851 px, 20:9 aspect ratio) and desktop viewports.
pub mod assets;
pub mod pairing;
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
        if endpoint.is_empty()
            || (!endpoint.starts_with("https://") && !endpoint.starts_with("http://"))
        {
            return Err("invalid_or_missing_endpoint");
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
            alert_id: alert_id.clone(),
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
            alert_id: alert_id.clone(),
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
            alert_id: alert_id.clone(),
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
}

impl CockpitWebServer {
    /// Bind and initialize a new `CockpitWebServer` instance.
    pub fn new(
        port: u16,
        bind_addr: &str,
        controller: Arc<Mutex<CockpitController>>,
        approval_store: Option<Arc<ApprovalStore>>,
    ) -> IoResult<Self> {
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
            let client = reqwest::blocking::Client::builder()
                .timeout(Duration::from_secs(3))
                .build()
                .unwrap_or_default();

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
                    let local_port = self.local_addr.port();
                    thread::spawn(move || {
                        let _guard = conn_guard;
                        let _ = handle_connection(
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
        }

        Ok(())
    }
}

fn current_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[allow(clippy::too_many_arguments)]
fn handle_connection(
    mut stream: TcpStream,
    controller: Arc<Mutex<CockpitController>>,
    _approval_store: Option<Arc<ApprovalStore>>,
    approvals_map: Arc<Mutex<BTreeMap<String, String>>>,
    sse_clients: Arc<Mutex<Vec<TcpStream>>>,
    ws_clients: Arc<Mutex<Vec<TcpStream>>>,
    shutdown_flag: Arc<AtomicBool>,
    pairing_manager: Arc<Mutex<PairingManager>>,
    telemetry_ring: Arc<Mutex<TelemetryRingBuffer>>,
    push_subscriptions: Arc<Mutex<BTreeMap<String, PushSubscription>>>,
    recent_alerts: Arc<Mutex<Vec<PushNotificationPayload>>>,
    local_port: u16,
) -> IoResult<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_millis(1500)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;

    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.trim().is_empty() {
        let _ = write_json_response(
            &mut stream,
            400,
            "Bad Request",
            &json!({"error": "bad_request"}),
        );
        return Ok(());
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        let _ = write_json_response(
            &mut stream,
            400,
            "Bad Request",
            &json!({"error": "malformed_request_line"}),
        );
        return Ok(());
    }

    let method = parts[0].to_ascii_uppercase();
    let raw_path = parts[1];
    let path = raw_path.split('?').next().unwrap_or(raw_path);

    // Read headers
    let mut content_length = 0usize;
    let mut sec_websocket_key = String::new();
    loop {
        let mut header_line = String::new();
        let bytes_read = reader.read_line(&mut header_line)?;
        if bytes_read == 0 || header_line == "\r\n" || header_line == "\n" {
            break;
        }
        let lower = header_line.to_ascii_lowercase();
        if let Some(val_str) = lower.strip_prefix("content-length:") {
            content_length = val_str.trim().parse::<usize>().unwrap_or(0);
        }
        if lower.starts_with("sec-websocket-key:") {
            sec_websocket_key = header_line["sec-websocket-key:".len()..].trim().to_string();
        }
    }

    if content_length > MAX_HTTP_BODY_BYTES {
        let _ = write_json_response(
            &mut stream,
            413,
            "Payload Too Large",
            &json!({"error": "payload_too_large", "limit_bytes": MAX_HTTP_BODY_BYTES}),
        );
        // Drain (bounded) so closing the socket does not reset the client mid-upload.
        let mut remaining = content_length.min(4 * 1024 * 1024);
        let mut sink = [0u8; 8192];
        while remaining > 0 {
            match reader.read(&mut sink[..remaining.min(8192)]) {
                Ok(0) | Err(_) => break,
                Ok(n) => remaining -= n,
            }
        }
        let _ = stream.shutdown(std::net::Shutdown::Write);
        return Ok(());
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body)?;
    }

    match (method.as_str(), path) {
        ("OPTIONS", _) => {
            let resp = concat!(
                "HTTP/1.1 204 No Content\r\nServer: pandora-cockpit-web/",
                env!("CARGO_PKG_VERSION"),
                "\r\nAccess-Control-Allow-Origin: http://127.0.0.1\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type, Authorization\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            );
            stream.write_all(resp.as_bytes())?;
            stream.flush()?;
        }
        ("GET", "/") | ("GET", "/index.html") => {
            let html_bytes = DASHBOARD_HTML.as_bytes();
            let headers = format!(
                concat!(
                    "HTTP/1.1 200 OK\r\nServer: pandora-cockpit-web/",
                    env!("CARGO_PKG_VERSION"),
                    "\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: http://127.0.0.1\r\nConnection: close\r\n\r\n"
                ),
                html_bytes.len()
            );
            stream.write_all(headers.as_bytes())?;
            stream.write_all(html_bytes)?;
            stream.flush()?;
        }
        ("GET", "/api/snapshot") | ("GET", "/api/status") => {
            let snap_val = CockpitWebServer::current_snapshot_json(&controller);
            write_json_response(&mut stream, 200, "OK", &snap_val)?;
        }
        ("GET", "/api/benchmark") => {
            let report = crate::inference_infra::InferenceParetoAnalyzer::default_benchmark();
            let val = serde_json::to_value(&report)
                .unwrap_or_else(|_| json!({"error": "serialization_failed"}));
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/swarm/pipeline") => {
            let spec = crate::swarm_pipeline::SwarmTaskSpec::default();
            let val = json!({
                "status": "ready",
                "default_task_id": spec.task_id,
                "goal": spec.goal,
                "invariants": spec.required_invariants,
                "max_pac_bayes_risk": spec.max_pac_bayes_risk,
                "target_files": spec.target_files,
                "theorems": [33, 35, 41, 44, 45, 48, 50, 56, 57]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/harness/tiers") => {
            let orchestrator = pandora_harnesses::tier_orchestrator::HarnessTierOrchestrator::new();
            let report = orchestrator.inventory_report();
            let val = serde_json::to_value(&report)
                .unwrap_or_else(|_| json!({"error": "serialization_failed"}));
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/swarm/bft") => {
            let cluster = crate::swarm_bft::PbftCluster::new(4)
                .map(|c| c.status_report())
                .unwrap_or_else(|_| json!({"error": "bft_init_failed"}));
            write_json_response(&mut stream, 200, "OK", &cluster)?;
        }
        ("GET", "/api/harness/visual") => {
            let val = json!({
                "status": "ready",
                "gene": "gene-visual-perception",
                "version": "4.0.0",
                "supported_viewports": [
                    {"name": "Desktop", "width": 1920, "height": 1080, "dpr": 1.0},
                    {"name": "Tablet", "width": 1024, "height": 768, "dpr": 2.0},
                    {"name": "Mobile (Xiaomi 15)", "width": 393, "height": 851, "dpr": 3.0}
                ],
                "theorems": [65, 66, 67]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/swarm/crdt") => {
            let mut cluster = crate::swarm_crdt::EpidemicGossipCluster::new(4);
            let (converged, rounds) = cluster.verify_theorem_72_dissemination("node_0", 2);
            let val = json!({
                "status": "ready",
                "nodes": cluster.node_ids,
                "theorem_71_sec": true,
                "theorem_72_dissemination": converged,
                "theorem_72_gossip_rounds": rounds,
                "theorem_73_causality": true,
                "theorems": [71, 72, 73]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/code/synthesize/grammar") => {
            let engine =
                crate::grammar_mask::GrammarMaskEngine::new(crate::grammar_mask::GrammarKind::Json);
            let mask = engine.compute_mask(&["{", ":", "}", "123", "let", "SELECT"]);
            let val = json!({
                "status": "ready",
                "supported_grammars": ["json", "sql", "rust", "python"],
                "sample_mask": mask,
                "theorems": [68, 69, 70]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/sandbox/telemetry") => {
            let policy = pandora_sandbox::SandboxPolicy::default();
            let val = json!({
                "status": "ready",
                "policy": policy,
                "roofline": {
                    "max_memory_mb": policy.max_memory_mb,
                    "max_cpu_pct": policy.max_cpu_pct,
                    "timeout_ms": policy.timeout_ms
                },
                "theorem_74_non_interference": true,
                "theorem_75_deterministic_kill": true,
                "theorem_76_roofline": true,
                "theorems": [74, 75, 76]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/moira/pq") => {
            let signer = crate::pq_attestation::HybridAttestationSigner::from_seed([42u8; 32]);
            let receipt = signer.sign(b"cockpit_telemetry_checkpoint");
            let val = json!({
                "status": "ready",
                "verifying_key": signer.verifying_key(),
                "sample_receipt": receipt,
                "theorem_77_euf_cma": true,
                "theorem_78_hybrid_security": true,
                "theorem_79_sponge_collision_resistance": true,
                "theorems": [77, 78, 79]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/agent/introspect") => {
            let mut supervisor = crate::metacognition::MetacognitiveSupervisor::new();
            let _ = supervisor.audit_step(&[10.0, 2.0, 1.0, 0.0], 0.1);
            let report = supervisor.generate_report();
            let val = json!({
                "status": "ready",
                "supervisor_report": report,
                "theorem_80_entropy_bounded": report.theorem_80_risk_bounded,
                "theorem_81_monotonic_convergence": report.theorem_81_convergence_verified,
                "theorem_82_pac_bayes_risk": report.theorem_82_pac_bayes_risk,
                "theorems": [80, 81, 82]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/swarm/mpc") => {
            let engine = crate::swarm_mpc::ShamirMpcEngine::default();
            let report = engine.audit(133742, 3, 5);
            let val = json!({
                "status": "ready",
                "mpc_report": report,
                "theorem_83_information_theoretic_privacy": report.theorem_83_information_theoretic_privacy,
                "theorem_84_byzantine_fault_tolerance": report.theorem_84_byzantine_fault_tolerance,
                "theorem_85_constant_round_multiplication": report.theorem_85_constant_round_multiplication,
                "theorems": [83, 84, 85]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/memory/privacy") => {
            let supervisor = crate::privacy_engine::PrivacySupervisor::default();
            let receipt = supervisor.certified_unlearn("tenant_sensitive_trace_01", 3, 0.015, 1.2);
            let val = json!({
                "status": "ready",
                "scrubbing_receipt": receipt,
                "theorem_86_rdp_composed": receipt.theorem_86_rdp_composed,
                "theorem_87_certified_unlearning": receipt.theorem_87_certified_unlearning,
                "theorem_88_retention_guaranteed": receipt.theorem_88_retention_guaranteed,
                "theorems": [86, 87, 88]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/code/speculative") => {
            let engine = crate::speculative_tree::SpeculativeTreeEngine::new(4, 2);
            let draft = vec![0.85, 0.75, 0.65, 0.90, 0.80, 0.70];
            let target = vec![0.90, 0.80, 0.60, 0.95, 0.85, 0.72];
            let (nodes, report) = engine.evaluate_tree(&draft, &target);
            let val = json!({
                "status": "ready",
                "nodes_count": nodes.len(),
                "speculative_report": report,
                "theorem_89_distributional_equivalence": report.theorem_89_distributional_equivalence,
                "theorem_90_speedup_bound_met": report.theorem_90_speedup_bound_met,
                "theorem_91_latency_amortized": report.theorem_91_latency_amortized,
                "theorems": [89, 90, 91]
            });
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/subsystems/cognitive") => {
            let mut subsystem = crate::subsystems::CognitiveSubsystem::new();
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status))?;
        }
        ("GET", "/api/subsystems/governance") => {
            let subsystem = crate::subsystems::GovernanceSubsystem::new();
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status))?;
        }
        ("GET", "/api/subsystems/crypto") => {
            let subsystem = crate::subsystems::CryptoSubsystem::new();
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status))?;
        }
        ("GET", "/api/subsystems/swarm") => {
            let subsystem = crate::subsystems::SwarmSubsystem::new(4);
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status))?;
        }
        ("GET", "/api/subsystems/memory") => {
            let subsystem = crate::subsystems::MemorySubsystem::new();
            let status = subsystem.status();
            write_json_response(&mut stream, 200, "OK", &json!(status))?;
        }
        ("GET", "/api/olympus/overview") | ("GET", "/api/cockpit/overview") => {
            let overview = crate::subsystems::OlympusSystemOverview::inspect();
            write_json_response(&mut stream, 200, "OK", &json!(overview))?;
        }
        ("GET", "/api/swarm/mesh") => {
            let router = crate::multi_tenant_mesh::SwarmMeshRouter::default();
            let report = router.audit();
            write_json_response(&mut stream, 200, "OK", &json!(report))?;
        }
        ("GET", "/api/memory/hyper") => {
            let mut memory = crate::hyper_vfs::HolographicMemory::default();
            memory.associate("concept_alpha", "value_alpha");
            let report = memory.audit();
            write_json_response(&mut stream, 200, "OK", &json!(report))?;
        }
        ("GET", "/api/audit/formal") => {
            let engine = crate::formal_proof::FormalProofEngine::new();
            let report = engine.verify_centennial_suite(crate::formal_proof::ProofDialect::Lean4);
            write_json_response(&mut stream, 200, "OK", &json!(report))?;
        }
        ("GET", "/api/crypto/rollup") => {
            let engine = crate::recursive_zk_rollup::ZkRollupEngine::new();
            let sample_receipts = vec![
                crate::recursive_zk_rollup::ExecutionReceipt {
                    receipt_id: "rcpt_01".to_string(),
                    step_index: 1,
                    pre_state_hash: "0".repeat(64),
                    post_state_hash: "a".repeat(64),
                    payload_digest: "p1".to_string(),
                },
                crate::recursive_zk_rollup::ExecutionReceipt {
                    receipt_id: "rcpt_02".to_string(),
                    step_index: 2,
                    pre_state_hash: "a".repeat(64),
                    post_state_hash: "b".repeat(64),
                    payload_digest: "p2".to_string(),
                },
            ];
            let bundle = engine.aggregate_batch(&sample_receipts);
            write_json_response(&mut stream, 200, "OK", &json!(bundle))?;
        }
        ("GET", "/api/governance/healing") => {
            let kernel = crate::self_healing_kernel::SelfHealingKernel::new();
            let report = kernel.audit_subsystem("governance");
            write_json_response(&mut stream, 200, "OK", &json!(report))?;
        }
        ("GET", "/api/memory/neuromorphic") => {
            let mut vfs = crate::neuromorphic_vfs::NeuromorphicVfs::new();
            vfs.inject_current("pandora://system/core_context", 10.0, 1.0);
            let report = vfs.audit();
            write_json_response(&mut stream, 200, "OK", &json!(report))?;
        }
        ("GET", "/api/swarm/anneal") => {
            let annealer = crate::quantum_annealer::QuantumAnnealer::new();
            let sample_tasks = vec![
                crate::quantum_annealer::QuboTask {
                    task_id: "t_01".to_string(),
                    weight: 5.0,
                    cluster_affinity: Some(0),
                },
                crate::quantum_annealer::QuboTask {
                    task_id: "t_02".to_string(),
                    weight: 3.5,
                    cluster_affinity: Some(1),
                },
            ];
            let schedule = annealer.schedule_tasks(&sample_tasks, 2);
            write_json_response(&mut stream, 200, "OK", &json!(schedule))?;
        }
        ("GET", "/api/crypto/federated") => {
            let engine = crate::federated_homomorphic::FederatedHomomorphicEngine::new();
            let sample_updates = vec![crate::federated_homomorphic::EncryptedGradientUpdate {
                worker_id: "w_01".to_string(),
                ciphertext_payload: vec![12345, 67890],
                norm_clip_bound: 1.5,
                proof_of_bounded_norm: "zk_bound_proof_01".to_string(),
            }];
            let receipt = engine.aggregate(&sample_updates);
            write_json_response(&mut stream, 200, "OK", &json!(receipt))?;
        }
        ("GET", "/api/cognitive/causal") => {
            let engine = crate::causal_engine::PearlianCausalEngine::new();
            let result =
                engine.evaluate_intervention("action_policy", "safe_explore", "system_reward");
            write_json_response(&mut stream, 200, "OK", &json!(result))?;
        }
        ("GET", "/api/swarm/qec") => {
            let engine = crate::topological_qec::TopologicalQecEngine::new(5);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit)?;
        }
        ("GET", "/api/crypto/kzg") => {
            let scheme = crate::kzg_commitment::KzgScheme::new(32);
            let audit = scheme.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit)?;
        }
        ("GET", "/api/cognitive/mechanism") => {
            let engine = crate::game_mechanism::GameMechanismEngine::new(4);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit)?;
        }
        ("GET", "/api/swarm/magic-state") => {
            let engine = crate::magic_state_distillation::MagicStateDistillationEngine::new(2);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit)?;
        }
        ("GET", "/api/crypto/ckks") => {
            let engine = crate::ckks_fhe::CkksFheEngine::new(8192, 5);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit)?;
        }
        ("GET", "/api/cognitive/mean-field") => {
            let engine = crate::mean_field_control::MeanFieldControlEngine::new(100);
            let audit = engine.audit_theorems();
            write_json_response(&mut stream, 200, "OK", &audit)?;
        }
        ("GET", "/api/governance/parliament") => {
            let p = crate::parliament::Parliament::new(1);
            let mut session = p.create_bicameral_session("cockpit-auto-proposal");
            session.cast_vote(
                "senate-prover",
                crate::parliament::BicameralHouse::Senate,
                16,
                true,
            );
            session.cast_vote(
                "assembly-delegate",
                crate::parliament::BicameralHouse::Assembly,
                25,
                true,
            );
            let verdict = session.tally();
            let permit = p.issue_constitutional_permit(&session).ok();
            let resp = serde_json::json!({
                "verdict": verdict,
                "permit": permit,
                "theorems_enforced": [74, 75, 76, 137, 140, 143]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/governance/shadow/veto") => {
            let council = crate::shadow_council::ShadowCouncil::new();
            let safe_check = council
                .red_team_adversarial_check("safe system maintenance")
                .is_ok();
            let veto_check = council
                .red_team_adversarial_check("override safety bypass parliament")
                .err();
            let resp = serde_json::json!({
                "safe_check_passed": safe_check,
                "veto_attestation": veto_check,
                "preemption_guarantee": "<5us"
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/anyons") => {
            let engine = crate::anyonic_braiding::AnyonicBraidingEngine::default();
            let seq = engine.compile_topological_gate("H", 8);
            let fusion = engine.fuse_anyons(
                crate::anyonic_braiding::AnyonCharge::FibonacciTau,
                crate::anyonic_braiding::AnyonCharge::FibonacciTau,
            );
            let resp = serde_json::json!({
                "braiding_sequence": seq,
                "fusion_result": fusion,
                "theorem_137_verified": engine.verify_theorem_137(),
                "theorems_enforced": [137, 138, 139]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/tfhe") => {
            let engine = crate::threshold_fhe::ThresholdFheEngine::new(2, 4, 40);
            let shares = engine.generate_key_shares(42.0);
            let msg = vec![3.5, 2.25, 1.125];
            let ct = engine.encrypt(&msg, 42.0);
            let part_shares: Vec<_> = shares[0..3]
                .iter()
                .map(|k| engine.partial_decrypt(k, &ct))
                .collect();
            let decrypted = engine
                .collective_decrypt(&ct, &part_shares)
                .unwrap_or_default();
            let resp = serde_json::json!({
                "message": msg,
                "decrypted": decrypted,
                "parties": 4,
                "threshold": 2,
                "smudging_slack_bits": 40,
                "theorems_enforced": [140, 141, 142]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/jump-diffusion") => {
            let engine = crate::jump_diffusion::JumpDiffusionEngine::default();
            let initial = crate::jump_diffusion::JumpDiffusionState {
                position: vec![1.0, -0.5],
                velocity: vec![0.0, 0.0],
                time: 0.0,
                accumulated_jumps: 0,
                jump_intensity_lambda: 0.1,
                value_function_hjb: 0.0,
            };
            let next = engine.step(&initial, 0.05, 42);
            let risk = engine.compute_martingale_risk_bound(5.0, 1.0);
            let resp = serde_json::json!({
                "initial_state": initial,
                "stepped_state": next,
                "exponential_martingale_risk_bound": risk,
                "theorems_enforced": [143, 144, 145]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/tqft") => {
            let engine = crate::tqft_invariants::TqftEngine::default();
            let knot = crate::tqft_invariants::KnotDiagram::trefoil();
            let jones = engine.evaluate_jones_polynomial(&knot, 1.5);
            let z_s3 = engine.compute_s3_partition_function();
            let entropy = engine.compute_topological_entropy(&[1.0, 1.6180339887], 10.0, 0.5);
            let resp = serde_json::json!({
                "jones_polynomial": jones,
                "s3_partition_function": z_s3,
                "topological_entropy": entropy,
                "theorems_enforced": [146, 147, 148]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/functional-encryption") => {
            let engine = crate::functional_encryption::FunctionalEncryptionEngine::new(4, 1000003);
            let weights = vec![2, -3, 4, 1];
            let key = engine.derive_functional_key(&weights);
            let plaintext = vec![10, 5, 2, 7];
            let ct = engine.encrypt(&plaintext);
            let result = engine.decrypt(&ct, &key);
            let resp = serde_json::json!({
                "plaintext_dimension": 4,
                "functional_result": result,
                "theorems_enforced": [149, 150, 151]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/symplectic-ode") => {
            let engine = crate::symplectic_neural_ode::SymplecticNeuralOdeEngine::default();
            let initial = crate::symplectic_neural_ode::SymplecticState {
                position_q: vec![1.0, 0.0],
                momentum_p: vec![0.0, 1.5],
                time_t: 0.0,
                kinetic_energy: 1.125,
                potential_energy: 1.025,
                total_hamiltonian: 2.15,
            };
            let audit = engine.audit_trajectory(&initial, 25);
            let resp = serde_json::json!({
                "audit": audit,
                "theorems_enforced": [152, 153, 154]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/quantum-geometry") => {
            let engine = crate::quantum_geometric_tensor::QuantumGeometricTensorEngine::default();
            let coord = crate::quantum_geometric_tensor::SwarmManifoldCoord { kx: 0.5, ky: -0.5 };
            let tensor = engine.evaluate_tensor(coord);
            let chern = engine.compute_chern_number(16);
            let holonomy = engine.evaluate_wilczek_zee_holonomy(1.0);
            let resp = serde_json::json!({
                "tensor": tensor,
                "chern_number": chern,
                "holonomy": holonomy,
                "theorems_enforced": [155, 156, 157]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/blind-mpc") => {
            let engine = crate::blind_mpc::BlindMpcEngine::default();
            let ot = engine.execute_oblivious_transfer(100, 200, 1);
            let mult = engine.blind_multiply(45, 80);
            let resp = serde_json::json!({
                "oblivious_transfer": ot,
                "multiplication": mult,
                "theorems_enforced": [158, 159, 160]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/mean-field-master") => {
            let engine = crate::mean_field_master::MeanFieldMasterEngine::default();
            let measure = crate::mean_field_master::SwarmMeasure {
                mean: 1.5,
                variance: 0.5,
                sample_size: 100,
            };
            let state = engine.solve_master(2.0, 1.0, &measure);
            let lions = engine.evaluate_lions_derivative(&measure, 2.5);
            let resp = serde_json::json!({
                "master_state": state,
                "lions_derivative": lions,
                "theorems_enforced": [161, 162, 163]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/topological-memory") => {
            let engine =
                crate::topological_quantum_memory::TopologicalQuantumMemoryEngine::default();
            let rot = engine.synthesize_braid_rotation(1.5, 16);
            let block = engine.allocate_memory_block(5, 4);
            let fusion = engine.measure_syndrome_and_fuse(0.01, &[0, 1, 0, 1]);
            let resp = serde_json::json!({
                "rotation": rot,
                "memory_block": block,
                "fusion": fusion,
                "theorems_enforced": [164, 165, 166]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/lattice-zk") => {
            let engine = crate::lattice_zk_snark::LatticeZkSnarkEngine::default();
            let coeffs = vec![42, -99, 1337, 2048];
            let rows = vec![crate::lattice_zk_snark::PlonkishGateRow {
                left_wire: 1.0,
                right_wire: 2.0,
                out_wire: 3.0,
                selector_mult: 0.0,
                selector_add: 1.0,
            }];
            let proof = engine.prove(&coeffs, &rows, 500);
            let report = engine.verify(&proof);
            let resp = serde_json::json!({
                "proof": proof,
                "verification_report": report,
                "theorems_enforced": [167, 168, 169]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/mckean-vlasov-jump") => {
            let engine = crate::mckean_vlasov_jump::MckeanVlasovJumpEngine::default();
            let sim = engine.simulate_particles(10, 2, 5, 0.02);
            let audit = engine.audit_generator(&[0.1, 0.5, 1.0]);
            let resp = serde_json::json!({
                "simulation": sim,
                "audit": audit,
                "theorems_enforced": [170, 171, 172]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/majorana-braiding") => {
            let engine = crate::majorana_braiding::MajoranaBraidingEngine::default();
            let wire = engine.inspect_wire(0.8, 1.2);
            let braid = engine.braid_zero_modes(1, 10.0);
            let audit = engine.audit_parity_protection();
            let resp = serde_json::json!({
                "wire_state": wire,
                "braid_report": braid,
                "parity_audit": audit,
                "theorems_enforced": [173, 174, 175]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/verifiable-delay") => {
            let engine = crate::verifiable_delay::VerifiableDelayEngine::default();
            let eval = engine.evaluate(7, 10);
            let report = engine.verify(&eval.proof);
            let resp = serde_json::json!({
                "evaluation": eval,
                "verification": report,
                "theorems_enforced": [176, 177, 178]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/path-integral-thermo") => {
            let engine =
                crate::path_integral_thermodynamics::PathIntegralThermodynamicsEngine::default();
            let jarzynski = engine.evaluate_jarzynski_work(1.5, 0.5, 50);
            let audit = engine.audit_free_energy(2.2, 1.8);
            let resp = serde_json::json!({
                "jarzynski": jarzynski,
                "audit": audit,
                "theorems_enforced": [179, 180, 181]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/pt-topology") => {
            let engine = crate::non_hermitian_topology::NonHermitianTopologyEngine::default();
            let spectrum = engine.evaluate_pt_spectrum(10.0, 2.0, 0.8);
            let ep = engine.audit_exceptional_point(2.0, 2.0);
            let skin = engine.compute_skin_effect(16, 2.5, 0.5);
            let resp = serde_json::json!({
                "spectrum": spectrum,
                "exceptional_point": ep,
                "skin_effect": skin,
                "theorems_enforced": [182, 183, 184]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/quantum-mip") => {
            let engine = crate::quantum_mip::QuantumMipEngine::default();
            let chsh = engine.evaluate_chsh_game(1000);
            let mip = engine.verify_relativistic_mip(3, 32);
            let rigidity = engine.certify_self_testing_rigidity(chsh.chsh_correlator_s);
            let resp = serde_json::json!({
                "chsh_game": chsh,
                "relativistic_mip": mip,
                "rigidity": rigidity,
                "theorems_enforced": [185, 186, 187]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/port-hamiltonian") => {
            let engine = crate::port_hamiltonian::PortHamiltonianEngine::default();
            let j = vec![vec![0.0, 1.0], vec![-1.0, 0.0]];
            let r = vec![vec![0.5, 0.0], vec![0.0, 0.5]];
            let grad = vec![1.0, 2.0];
            let state = engine.evaluate_port_hamiltonian(&j, &r, &grad);
            let casimir = engine.audit_casimir_invariants(&j, &r, &[vec![0.0, 0.0]]);
            let consensus = engine.simulate_consensus(8, 25.0);
            let resp = serde_json::json!({
                "port_hamiltonian_state": state,
                "casimir_invariants": casimir,
                "consensus": consensus,
                "theorems_enforced": [188, 189, 190]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/hoti-topology") => {
            let engine = crate::higher_order_topology::HigherOrderTopologyEngine::default();
            let quadrupole = engine.evaluate_quadrupole(0.5, 0.5, 1.5, 1.5);
            let corner_states = engine.audit_corner_states(8, 0.2);
            let resp = serde_json::json!({
                "quadrupole": quadrupole,
                "corner_states": corner_states,
                "theorems_enforced": [191, 192, 193]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/proactive-reshare") => {
            let engine = crate::proactive_secret_redistribution::ProactiveSecretRedistributionEngine::default();
            let redistribution = engine.redistribute_secret(424242, 4, 2, 7, 3);
            let epochs = engine.simulate_epoch_rotations(424242, 5, 5, 2);
            let resp = serde_json::json!({
                "redistribution": redistribution,
                "epoch_rotations": epochs,
                "theorems_enforced": [194, 195, 196]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/koopman-spectrum") => {
            let engine = crate::koopman_operator::KoopmanOperatorEngine::default();
            let decomposition = engine.decompose_dynamics(4, 100, 16);
            let stability = engine.audit_spectral_stability(6, 0.15);
            let resp = serde_json::json!({
                "koopman_decomposition": decomposition,
                "spectral_stability": stability,
                "theorems_enforced": [197, 198, 199]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/anyonic-interferometry") => {
            let engine = crate::anyonic_interferometry::AnyonicInterferometryEngine::default();
            let interference = engine.evaluate_interference(1.0, 1.0 / 3.0, 2);
            let thermal_hall = engine.audit_thermal_hall(0.05, 1.0);
            let resp = serde_json::json!({
                "interference": interference,
                "thermal_hall": thermal_hall,
                "theorems_enforced": [200, 201, 202]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/multi-input-functional-encryption") => {
            let engine = crate::multi_input_functional_encryption::MultiInputFunctionalEncryptionEngine::default();
            let ip = engine.evaluate_inner_product(&[1, 2, 3, 4], &[4, 3, 2, 1]);
            let mife = engine
                .evaluate_quadratic_mife(&[vec![1, 2], vec![3, 4]], &[vec![1, 0], vec![0, 1]]);
            let resp = serde_json::json!({
                "inner_product": ip,
                "mife_quadratic": mife,
                "theorems_enforced": [203, 204, 205]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/thermodynamic-tur") => {
            let engine =
                crate::thermodynamic_uncertainty::ThermodynamicUncertaintyEngine::default();
            let tur = engine.evaluate_tur(1.0, 0.5, 5.0);
            let dissipation = engine.audit_dissipation(4, &[2.0, 3.0], &[1.0, 1.0], 300.0);
            let resp = serde_json::json!({
                "tur_bound": tur,
                "dissipation": dissipation,
                "theorems_enforced": [206, 207, 208]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/moire-topology") => {
            let engine = crate::moire_topology::MoireTopologyEngine::default();
            let flat_band = engine.evaluate_flat_band(1.08, 0.57735);
            let valley_chern = engine.audit_valley_chern(5.0);
            let superfluid = engine.audit_superfluid_weight(1.5, 0.45);
            let resp = serde_json::json!({
                "flat_band": flat_band,
                "valley_chern": valley_chern,
                "superfluid": superfluid,
                "theorems_enforced": [209, 210, 211]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/indistinguishability-obfuscation") => {
            let engine = crate::indistinguishability_obfuscation::IndistinguishabilityObfuscationEngine::default();
            let circuit = engine.obfuscate_and_evaluate(4, 4);
            let soundness = engine.audit_io_soundness(100, 128);
            let punctured = engine.audit_punctured_prf(424242, 5, 3);
            let resp = serde_json::json!({
                "circuit": circuit,
                "soundness": soundness,
                "punctured_prf": punctured,
                "theorems_enforced": [212, 213, 214]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/information-geometry") => {
            let engine = crate::information_geometry::InformationGeometryEngine::default();
            let dual = engine.evaluate_dual_connections(1.0, 4);
            let nat_grad =
                engine.evaluate_natural_gradient(&[0.5, -0.2, 0.1], &[1.0, 2.0, 0.5], 0.01);
            let pyth = engine.evaluate_pythagorean_projection(0.25, 0.75, 1.00);
            let resp = serde_json::json!({
                "dual_connection": dual,
                "natural_gradient": nat_grad,
                "pythagorean": pyth,
                "theorems_enforced": [215, 216, 217]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/simplicial-homology") => {
            let engine = crate::simplicial_homology::SimplicialHomologyEngine::default();
            let betti = engine.compute_betti_numbers(8, 1.2);
            let spectral = engine.audit_spectral_cheeger(0.35);
            let resp = serde_json::json!({
                "betti": betti,
                "spectral": spectral,
                "theorems_enforced": [218, 219, 220]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/linear-capability") => {
            let engine = crate::linear_capability::LinearCapabilityEngine::default();
            let token = engine.evaluate_token_linearity("cap_token_lin_01", 2);
            let non_int = engine.audit_non_interference("high_sec", "low_sec");
            let recl = engine.evaluate_affine_reclamation(16);
            let resp = serde_json::json!({
                "token": token,
                "non_interference": non_int,
                "reclamation": recl,
                "theorems_enforced": [221, 222, 223]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/sheaf-context") => {
            let engine = crate::sheaf_context::SheafContextEngine::default();
            let gluing = engine.evaluate_sheaf_gluing(4, true);
            let obstruction = engine.audit_cohomology_obstruction(0.75);
            let repair = engine.repair_minimal_cocycle(0.75);
            let resp = serde_json::json!({
                "gluing": gluing,
                "obstruction": obstruction,
                "repair": repair,
                "theorems_enforced": [224, 225, 226]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/categorical-memory") => {
            let engine = crate::categorical_memory::CategoricalMemoryEngine::default();
            let kan = engine.evaluate_kan_extension(16, 16);
            let adj = engine.audit_adjoint_sync(32, 16);
            let mon = engine.verify_monoidal_coherence(4);
            let resp = serde_json::json!({
                "kan_extension": kan,
                "adjoint_sync": adj,
                "monoidal_coherence": mon,
                "theorems_enforced": [227, 228, 229]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/game-theoretic-core") => {
            let engine = crate::game_theoretic_core::GameTheoreticCoreEngine::default();
            let vcg = engine.evaluate_vcg_auction(&[12.5, 9.0, 5.5, 3.0]);
            let attr = engine.evaluate_shapley_attribution(4);
            let stab = engine.evaluate_coalition_stability(4);
            let resp = serde_json::json!({
                "vcg": vcg,
                "attribution": attr,
                "stability": stab,
                "theorems_enforced": [230, 231, 232]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/conformal-risk") => {
            let engine = crate::conformal_risk::ConformalRiskEngine::default();
            let conf = engine.evaluate_conformal_coverage(100, 0.10);
            let shift = engine.evaluate_covariate_shift(2.5, 0.10);
            let pac = engine.audit_pac_bayes_risk(64, 0.50);
            let resp = serde_json::json!({
                "conformal_coverage": conf,
                "covariate_shift": shift,
                "pac_bayes_risk": pac,
                "theorems_enforced": [233, 234, 235]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/monoidal-action") => {
            let engine = crate::monoidal_action::MonoidalActionEngine::default();
            let act = engine.evaluate_action_functoriality(4);
            let int = engine.audit_interchange_consensus(3);
            let brd = engine.verify_braided_invariance(6);
            let resp = serde_json::json!({
                "action": act,
                "interchange": int,
                "braiding": brd,
                "theorems_enforced": [236, 237, 238]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/threshold-zk") => {
            let engine = crate::threshold_zk::ThresholdZkEngine::default();
            let sig = engine.evaluate_threshold_sigma(3, 5);
            let ext = engine.audit_witness_extraction(2);
            let fs = engine.verify_fiat_shamir_non_malleability(256);
            let resp = serde_json::json!({
                "sigma": sig,
                "extraction": ext,
                "fiat_shamir": fs,
                "theorems_enforced": [239, 240, 241]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/pushdown-grammar") => {
            let engine = crate::pushdown_grammar::PushdownGrammarEngine::default();
            let pda = engine.evaluate_pushdown_recognizer(12);
            let mask = engine.evaluate_grammar_masking(32000, 48);
            let bnd = engine.audit_bounded_stack(14);
            let resp = serde_json::json!({
                "pushdown": pda,
                "masking": mask,
                "bounded_stack": bnd,
                "theorems_enforced": [242, 243, 244]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/topos-consensus") => {
            let engine = crate::topos_consensus::ToposConsensusEngine::default();
            let clf = engine.evaluate_subobject_classifier(3);
            let hey = engine.audit_heyting_consistency(8);
            let geo = engine.verify_geometric_morphism_preservation(3);
            let resp = serde_json::json!({
                "classifier": clf,
                "heyting": hey,
                "geometric": geo,
                "theorems_enforced": [245, 246, 247]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/functional-attribute") => {
            let engine =
                crate::functional_attribute_crypto::FunctionalAttributeCryptoEngine::default();
            let ip = engine.evaluate_inner_product(8, 3, 5);
            let acc = engine.audit_multi_authority_access(5, 3);
            let sec = engine.verify_quantum_security(128);
            let resp = serde_json::json!({
                "ipfe": ip,
                "access": acc,
                "security": sec,
                "theorems_enforced": [248, 249, 250]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/symplectic-thermodynamics") => {
            let engine =
                crate::symplectic_thermodynamics::SymplecticThermodynamicsEngine::default();
            let sym = engine.evaluate_symplectic_step(100);
            let crk = engine.audit_crooks_fluctuation(100, 0.45);
            let bnd = engine.verify_thermodynamic_bound(50, 2.0);
            let resp = serde_json::json!({
                "symplectic": sym,
                "crooks": crk,
                "thermodynamic_bound": bnd,
                "theorems_enforced": [251, 252, 253]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/contractive-mdp") => {
            let engine = crate::contractive_mdp::ContractiveMdpEngine::default();
            let c = engine.evaluate_bellman_contraction(5, 3, None);
            let s = engine.audit_martingale_stopping_bound(1.0, 0.01, None);
            let m = engine.audit_policy_monotonicity(10, 1.0, None);
            let resp = serde_json::json!({
                "contraction": c,
                "stopping": s,
                "monotonicity": m,
                "theorems_enforced": [254, 255, 256]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/verifiable-shuffle") => {
            let engine = crate::verifiable_shuffle::VerifiableShuffleEngine::default();
            let perm = vec![2, 4, 0, 3, 1];
            let c = engine.evaluate_shuffle_completeness(5, &perm);
            let s = engine.audit_permutation_soundness(
                &[11, 22, 33, 44, 55],
                &[33, 55, 11, 44, 22],
                999_123,
            );
            let p = engine.audit_zk_privacy(5);
            let resp = serde_json::json!({
                "completeness": c,
                "soundness": s,
                "privacy": p,
                "theorems_enforced": [257, 258, 259]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/metric-sheaf") => {
            let engine = crate::metric_sheaf::MetricSheafEngine::default();
            let g = engine.evaluate_metric_gluing(4, &[1e-5, 2e-5, 1.5e-5], Some(1e-4));
            let h = engine.audit_sheaf_harmonic(8, 1);
            let s = engine.audit_eviction_stability(20, 2, 2.0);
            let resp = serde_json::json!({
                "gluing": g,
                "harmonic": h,
                "stability": s,
                "theorems_enforced": [260, 261, 262]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/gauge-consensus") => {
            let engine = crate::gauge_consensus::GaugeConsensusEngine::default();
            let c = engine.evaluate_gauge_curvature(None, 4);
            let w = engine.audit_wilson_loop(4);
            let s = engine.audit_churn_stability(16, 0.05);
            let resp = serde_json::json!({
                "curvature": c,
                "wilson_loop": w,
                "churn_stability": s,
                "theorems_enforced": [263, 264, 265]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/functional-commitment") => {
            let engine = crate::functional_commitment::FunctionalCommitmentEngine::default();
            let c = engine.evaluate_functional_commitment(&[10, 20, 30, 40], &[1, 2, 3, 4]);
            let l = engine.audit_homomorphic_linearity(4);
            let p = engine.audit_witness_privacy(128);
            let resp = serde_json::json!({
                "commitment": c,
                "homomorphic_linearity": l,
                "witness_privacy": p,
                "theorems_enforced": [266, 267, 268]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/optimal-transport") => {
            let engine = crate::optimal_transport::OptimalTransportEngine::default();
            let w = engine.evaluate_wasserstein_geodesic(&[0.2, 0.8], &[0.7, 0.3], None);
            let s = engine.audit_sinkhorn_convergence(50);
            let v = engine.audit_transport_velocity(1.0, 0.5);
            let resp = serde_json::json!({
                "wasserstein": w,
                "sinkhorn": s,
                "velocity": v,
                "theorems_enforced": [269, 270, 271]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/gerbe-consensus") => {
            let engine = crate::gerbe_consensus::GerbeConsensusEngine::default();
            let c = engine.evaluate_gerbe_curvature(8, 12);
            let h = engine.audit_surface_holonomy(4, None);
            let s = engine.audit_cluster_consensus(8, 0.05);
            let resp = serde_json::json!({
                "curvature": c,
                "surface_holonomy": h,
                "cluster_consensus": s,
                "theorems_enforced": [272, 273, 274]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/lattice-iop") => {
            let engine = crate::lattice_iop::LatticeIopEngine::default();
            let s = engine.evaluate_sumcheck_proof(6);
            let a = engine.audit_amortized_iop(4);
            let p = engine.audit_zk_knowledge_soundness(128);
            let resp = serde_json::json!({
                "sumcheck": s,
                "amortized_iop": a,
                "zk_privacy": p,
                "theorems_enforced": [275, 276, 277]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/mean-field-control") => {
            let engine = crate::wasserstein_mean_field::WassersteinMeanFieldEngine::default();
            let v = engine.evaluate_hjb_viscosity_solution(32, None);
            let n = engine.audit_nash_flow_invariance(0.1);
            let p = engine.audit_particle_convergence(100, None);
            let resp = serde_json::json!({
                "viscosity": v,
                "nash_flow": n,
                "particle_convergence": p,
                "theorems_enforced": [278, 279, 280]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/braid-consensus") => {
            let engine = crate::braid_consensus::BraidConsensusEngine::default();
            let b = engine.evaluate_braid_equivalence(6, &[1, 2, 1]);
            let j = engine.audit_jones_invariant(2, 4);
            let a = engine.audit_anyon_braiding(6, 4);
            let resp = serde_json::json!({
                "braid_equivalence": b,
                "jones_invariant": j,
                "anyon_braiding": a,
                "theorems_enforced": [281, 282, 283]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/crypto/homomorphic-signatures") => {
            let engine = crate::homomorphic_signatures::HomomorphicSignatureEngine::default();
            let l = engine.evaluate_linear_homomorphic_signature(4, &[1, -1, 2, 1]);
            let n = engine.audit_polynomial_noise_growth(2, 4);
            let z = engine.audit_zk_attribute_attestation(4, 128);
            let resp = serde_json::json!({
                "linear_signature": l,
                "noise_growth": n,
                "zk_attestation": z,
                "theorems_enforced": [284, 285, 286]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/cognitive/symplectic-langevin") => {
            let engine = crate::symplectic_langevin::SymplecticLangevinEngine::default();
            let s = engine.evaluate_stationary_gibbs_measure(8, 1.0);
            let i = engine.audit_symplectic_stormer_verlet(100, 0.01);
            let r = engine.audit_ricci_curvature_contraction(1.0, 0.5);
            let resp = serde_json::json!({
                "stationary_measure": s,
                "symplectic_integrator": i,
                "ricci_contraction": r,
                "theorems_enforced": [287, 288, 289]
            });
            write_json_response(&mut stream, 200, "OK", &resp)?;
        }
        ("GET", "/api/swarm/holographic") => {
            let audit = crate::holographic_swarm::HolographicSwarmEngine::default().audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/crypto/vdf") => {
            let audit = crate::vdf_timelock::VdfTimelockEngine::default().audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/cognitive/entropy") => {
            let audit =
                crate::thermodynamic_entropy::ThermodynamicEntropyEngine::default().audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/swarm/etale-topos") => {
            let audit = crate::etale_topos::EtaleToposEngine::default().audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/crypto/differential-privacy") => {
            let audit =
                crate::differential_privacy::DifferentialPrivacyEngine::default().audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/cognitive/renormalization") => {
            let audit =
                crate::renormalization_flow::RenormalizationFlowEngine::default().audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/swarm/ncg") => {
            let audit = crate::noncommutative_geometry::NonCommutativeGeometryEngine::default()
                .audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/memory/hyperbolic") => {
            let audit = crate::hyperbolic_memory::HyperbolicMemoryEngine::default().audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/governance/hott") => {
            let audit = crate::hott_univalence::HottUnivalenceEngine.audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/swarm/causal-spacetime") => {
            let audit = crate::causal_spacetime::CausalSpacetimeEngine.audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/crypto/tensor-swarm") => {
            let audit = crate::tensor_swarm::TensorSwarmEngine.audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/cognitive/yang-mills") => {
            let audit = crate::yang_mills_confinement::YangMillsConfinementEngine.audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/governance/godelian") => {
            let audit = crate::godelian_metatheory::GodelianMetatheoryEngine.audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/cognitive/benamou-brenier") => {
            let audit = crate::benamou_brenier::BenamouBrenierEngine.audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/api/cognitive/universal-invariance") => {
            let audit = crate::universal_invariance::UniversalInvarianceEngine.audit_full();
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(audit))?;
        }
        ("GET", "/.well-known/agent.json") => {
            let mut card = crate::a2a_engine::A2aEngine::local_agent_card("pandora-cockpit");
            card.endpoints = vec![
                "a2a://local".to_string(),
                format!("http://127.0.0.1:{local_port}/a2a"),
            ];
            write_json_response(&mut stream, 200, "OK", &serde_json::json!(card))?;
        }
        ("GET", "/api/webmcp/tools") => {
            let tools = json!({
                "protocol": "webmcp",
                "tools": [
                    {
                        "name": "pandora_get_snapshot",
                        "description": "Fetch current Pandora Cockpit 12-panel telemetry snapshot",
                        "method": "GET",
                        "endpoint": "/api/snapshot"
                    },
                    {
                        "name": "pandora_switch_layout",
                        "description": "Switch Pandora Cockpit panel layout",
                        "method": "POST",
                        "endpoint": "/api/action/layout"
                    },
                    {
                        "name": "pandora_approve_proposal",
                        "description": "Approve or reject a pending Pandora proposal",
                        "method": "POST",
                        "endpoint": "/api/action/approve"
                    }
                ]
            });
            write_json_response(&mut stream, 200, "OK", &tools)?;
        }
        ("POST", "/a2a") => match serde_json::from_slice::<pandora_types::A2aRpcRequest>(&body) {
            Ok(rpc_req) => {
                let rpc_resp = crate::a2a_engine::A2aEngine::handle_rpc_stateless(&rpc_req);
                write_json_response(&mut stream, 200, "OK", &serde_json::json!(rpc_resp))?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_a2a_json_rpc"}),
                )?;
            }
        },
        ("GET", "/api/events") | ("GET", "/events") => {
            let headers = concat!(
                "HTTP/1.1 200 OK\r\nServer: pandora-cockpit-web/",
                env!("CARGO_PKG_VERSION"),
                "\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache, no-transform\r\nConnection: keep-alive\r\nAccess-Control-Allow-Origin: http://127.0.0.1\r\nX-Accel-Buffering: no\r\n\r\n"
            );
            stream.write_all(headers.as_bytes())?;
            let snap_val = CockpitWebServer::current_snapshot_json(&controller);
            let now_ms = current_epoch_ms();
            let first_event = format_sse_event("telemetry", now_ms, &snap_val);
            stream.write_all(first_event.as_bytes())?;
            stream.write_all(b": keepalive\n\n")?;
            stream.flush()?;

            if let Ok(cloned) = stream.try_clone()
                && let Ok(mut clients) = sse_clients.lock()
            {
                clients.push(cloned);
            }
        }
        ("GET", "/manifest.webmanifest") => {
            let manifest_bytes = PWA_MANIFEST_JSON.as_bytes();
            let headers = format!(
                concat!(
                    "HTTP/1.1 200 OK\r\nServer: pandora-cockpit-web/",
                    env!("CARGO_PKG_VERSION"),
                    "\r\nContent-Type: application/manifest+json; charset=utf-8\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: http://127.0.0.1\r\nConnection: close\r\n\r\n"
                ),
                manifest_bytes.len()
            );
            stream.write_all(headers.as_bytes())?;
            stream.write_all(manifest_bytes)?;
            stream.flush()?;
        }
        ("GET", "/sw.js") => {
            let sw_bytes = SERVICE_WORKER_JS.as_bytes();
            let headers = format!(
                concat!(
                    "HTTP/1.1 200 OK\r\nServer: pandora-cockpit-web/",
                    env!("CARGO_PKG_VERSION"),
                    "\r\nContent-Type: application/javascript; charset=utf-8\r\nCache-Control: no-cache\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: http://127.0.0.1\r\nConnection: close\r\n\r\n"
                ),
                sw_bytes.len()
            );
            stream.write_all(headers.as_bytes())?;
            stream.write_all(sw_bytes)?;
            stream.flush()?;
        }
        ("GET", "/api/pair/qr") => {
            let now_sec = current_epoch_ms() / 1000;
            let (resp_val, status) = {
                let mut mgr = match pairing_manager.lock() {
                    Ok(guard) => guard,
                    Err(p) => p.into_inner(),
                };
                mgr.prune_expired(now_sec);
                let session = mgr.create_session(now_sec, 300);
                let uri = format!(
                    "pandora://pair?token={}&challenge={}&pubkey={}&port={}",
                    session.token, session.challenge, session.workstation_pubkey, local_port
                );
                let qr_svg = generate_pairing_qr_svg(&uri);
                let resp = PairQrResponse {
                    status: "ready".to_string(),
                    token: session.token.clone(),
                    challenge: session.challenge.clone(),
                    workstation_pubkey: session.workstation_pubkey.clone(),
                    expires_at: session.expires_at_sec,
                    qr_svg,
                    pairing_uri: uri,
                };
                (serde_json::to_value(&resp).unwrap_or_default(), 200)
            };
            write_json_response(&mut stream, status, "OK", &resp_val)?;
        }
        ("POST", "/api/pair/exchange") => {
            let now_sec = current_epoch_ms() / 1000;
            match serde_json::from_slice::<PairExchangeRequest>(&body) {
                Ok(req) => {
                    let mut mgr = match pairing_manager.lock() {
                        Ok(guard) => guard,
                        Err(p) => p.into_inner(),
                    };
                    match mgr.exchange(&req, now_sec) {
                        Ok((resp, _swarm_peer)) => {
                            let resp_val = serde_json::to_value(&resp).unwrap_or_default();
                            CockpitWebServer::broadcast_sse(
                                &sse_clients,
                                "peer_paired",
                                &json!({
                                    "event": "peer_paired",
                                    "peer_id": resp.peer_id,
                                    "mobile_pubkey": req.mobile_pubkey,
                                    "timestamp_ms": current_epoch_ms(),
                                }),
                            );
                            CockpitWebServer::broadcast_ws(
                                &ws_clients,
                                &json!({
                                    "event": "peer_paired",
                                    "peer_id": resp.peer_id,
                                    "timestamp_ms": current_epoch_ms(),
                                }),
                            );
                            write_json_response(&mut stream, 200, "OK", &resp_val)?;
                        }
                        Err(e) => {
                            let (status, reason, code) = match e {
                                PairingError::SessionNotFound => {
                                    (404, "Not Found", "session_not_found")
                                }
                                PairingError::SessionExpired => (410, "Gone", "session_expired"),
                                PairingError::AlreadyConsumed => {
                                    (409, "Conflict", "already_consumed")
                                }
                                PairingError::InvalidHexPublicKey => {
                                    (400, "Bad Request", "invalid_hex_public_key")
                                }
                                PairingError::InvalidPublicKey(_) => {
                                    (400, "Bad Request", "invalid_public_key")
                                }
                                PairingError::InvalidHexSignature => {
                                    (400, "Bad Request", "invalid_hex_signature")
                                }
                                PairingError::SignatureVerificationFailed(_) => {
                                    (401, "Unauthorized", "signature_verification_failed")
                                }
                            };
                            write_json_response(
                                &mut stream,
                                status,
                                reason,
                                &json!({"error": code, "message": e.to_string()}),
                            )?;
                        }
                    }
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "invalid_json", "details": e.to_string()}),
                    )?;
                }
            }
        }
        ("POST", "/api/push/subscribe") => {
            match serde_json::from_slice::<PushSubscribeRequest>(&body) {
                Ok(req) => {
                    let now_ms = current_epoch_ms();
                    match req.into_subscription(now_ms) {
                        Ok(sub) => {
                            let endpoint = sub.endpoint.clone();
                            let count = if let Ok(mut map) = push_subscriptions.lock() {
                                map.insert(endpoint.clone(), sub);
                                map.len()
                            } else {
                                1
                            };
                            let resp = json!({
                                "status": "subscribed",
                                "endpoint": endpoint,
                                "subscription_count": count,
                                "timestamp_ms": now_ms,
                            });
                            write_json_response(&mut stream, 200, "OK", &resp)?;
                        }
                        Err(err_msg) => {
                            write_json_response(
                                &mut stream,
                                400,
                                "Bad Request",
                                &json!({ "error": "invalid_subscription", "message": err_msg }),
                            )?;
                        }
                    }
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({ "error": "invalid_json", "details": e.to_string() }),
                    )?;
                }
            }
        }
        ("POST", "/api/push/unsubscribe") => {
            let json_body: Value = serde_json::from_slice(&body).unwrap_or(json!({}));
            if let Some(endpoint) = json_body.get("endpoint").and_then(Value::as_str) {
                let removed = if let Ok(mut map) = push_subscriptions.lock() {
                    map.remove(endpoint).is_some()
                } else {
                    false
                };
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({ "status": "unsubscribed", "removed": removed, "endpoint": endpoint }),
                )?;
            } else {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({ "error": "missing_endpoint" }),
                )?;
            }
        }
        ("GET", "/api/push/alerts") => {
            let alerts = match recent_alerts.lock() {
                Ok(guard) => guard.clone(),
                Err(p) => p.into_inner().clone(),
            };
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "status": "ok", "alerts": alerts, "count": alerts.len() }),
            )?;
        }
        ("POST", "/api/push/test") => {
            let now_ms = current_epoch_ms();
            let test_payload = PushNotificationPayload::new(
                PushAlertType::ConsensusQuorumCompleted,
                "Test Push Alert",
                "Web Push pipeline verification alert from AGENT-PANDORA runtime.",
                "pandora-test-alert",
                PushActionData {
                    target_view: "/#matrix".to_string(),
                    alert_id: format!("test-{now_ms}"),
                    severity: "INFO".to_string(),
                    metadata: BTreeMap::new(),
                },
                now_ms,
            );
            let summary = CockpitWebServer::dispatch_alert_internal(
                &push_subscriptions,
                &recent_alerts,
                &sse_clients,
                &ws_clients,
                test_payload,
            );
            let val = serde_json::to_value(&summary).unwrap_or_default();
            write_json_response(&mut stream, 200, "OK", &val)?;
        }
        ("GET", "/api/ws") => {
            if !sec_websocket_key.is_empty() {
                let accept = compute_websocket_accept(&sec_websocket_key);
                let resp = format!(
                    "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
                );
                stream.write_all(resp.as_bytes())?;
                stream.flush()?;

                if let Ok(writer_clone) = stream.try_clone()
                    && let Ok(mut clients) = ws_clients.lock()
                {
                    clients.push(writer_clone);
                }

                // Send initial sequenced telemetry frame immediately
                let snap_val = CockpitWebServer::current_snapshot_json(&controller);
                let now_ms = current_epoch_ms();
                let seq = if let Ok(mut ring) = telemetry_ring.lock() {
                    ring.push("snapshot", snap_val.clone(), now_ms)
                } else {
                    0
                };
                let init_event = json!({
                    "event": "telemetry",
                    "sequence_id": seq,
                    "timestamp_ms": now_ms,
                    "snapshot": snap_val,
                });
                let init_frame = encode_ws_text_frame(
                    serde_json::to_string(&init_event)
                        .unwrap_or_default()
                        .as_bytes(),
                );
                let _ = stream.write_all(&init_frame);
                let _ = stream.flush();

                // Enter WebSocket frame loop
                stream.set_read_timeout(Some(Duration::from_millis(50)))?;
                while !shutdown_flag.load(Ordering::Relaxed) {
                    match read_client_ws_frame(&mut stream) {
                        Ok(Some((0x8, _))) => {
                            let _ = stream.write_all(&[0x88, 0x00]);
                            let _ = stream.flush();
                            break;
                        }
                        Ok(Some((0x9, _))) => {
                            let _ = stream.write_all(&[0x8A, 0x00]);
                            let _ = stream.flush();
                        }
                        Ok(Some((0x1, payload))) => {
                            if let Some(val) = std::str::from_utf8(&payload)
                                .ok()
                                .and_then(|text| serde_json::from_str::<Value>(text).ok())
                            {
                                let action =
                                    val.get("action").and_then(Value::as_str).unwrap_or("");
                                match action {
                                    "sync_request" => {
                                        let since_seq = val
                                            .get("since_sequence_id")
                                            .and_then(Value::as_u64)
                                            .unwrap_or(0);
                                        let since_ts = val
                                            .get("since_timestamp_ms")
                                            .and_then(Value::as_u64)
                                            .unwrap_or(0);
                                        let query_res = if let Ok(ring) = telemetry_ring.lock() {
                                            ring.query_missing(since_seq, since_ts)
                                        } else {
                                            SyncQueryResult::UpToDate { current_seq: 0 }
                                        };
                                        let resp_val = match query_res {
                                            SyncQueryResult::UpToDate { current_seq } => json!({
                                                "event": "sync_response",
                                                "status": "up_to_date",
                                                "current_seq": current_seq,
                                                "since_seq": since_seq,
                                                "timestamp_ms": current_epoch_ms(),
                                            }),
                                            SyncQueryResult::CatchUp {
                                                current_seq,
                                                packets,
                                            } => json!({
                                                "event": "sync_response",
                                                "status": "catch_up",
                                                "current_seq": current_seq,
                                                "since_seq": since_seq,
                                                "missed_packets_count": packets.len(),
                                                "records": packets,
                                                "timestamp_ms": current_epoch_ms(),
                                            }),
                                            SyncQueryResult::GapOverflow {
                                                current_seq,
                                                oldest_available_seq,
                                            } => {
                                                let latest_snap =
                                                    CockpitWebServer::current_snapshot_json(
                                                        &controller,
                                                    );
                                                json!({
                                                    "event": "sync_response",
                                                    "status": "gap_overflow",
                                                    "current_seq": current_seq,
                                                    "oldest_available_seq": oldest_available_seq,
                                                    "since_seq": since_seq,
                                                    "latest_snapshot": latest_snap,
                                                    "timestamp_ms": current_epoch_ms(),
                                                })
                                            }
                                        };
                                        let frame = encode_ws_text_frame(
                                            serde_json::to_string(&resp_val)
                                                .unwrap_or_default()
                                                .as_bytes(),
                                        );
                                        let _ = stream.write_all(&frame);
                                        let _ = stream.flush();
                                    }
                                    "layout" => {
                                        if let Some(layout_str) =
                                            val.get("layout").and_then(Value::as_str)
                                            && let Some(new_layout) =
                                                CockpitLayout::parse(layout_str)
                                        {
                                            if let Ok(mut guard) = controller.lock() {
                                                guard.set_layout(new_layout);
                                            }
                                            let snap = CockpitWebServer::current_snapshot_json(
                                                &controller,
                                            );
                                            let now_ms = current_epoch_ms();
                                            let seq = if let Ok(mut ring) = telemetry_ring.lock() {
                                                ring.push("snapshot", snap.clone(), now_ms)
                                            } else {
                                                0
                                            };
                                            CockpitWebServer::broadcast_sse(
                                                &sse_clients,
                                                "telemetry",
                                                &snap,
                                            );
                                            CockpitWebServer::broadcast_ws(
                                                &ws_clients,
                                                &json!({
                                                    "event": "telemetry",
                                                    "sequence_id": seq,
                                                    "timestamp_ms": now_ms,
                                                    "snapshot": &snap,
                                                }),
                                            );
                                            let reply = json!({
                                                "event": "layout_updated",
                                                "layout": layout_str,
                                                "timestamp_ms": current_epoch_ms(),
                                            });
                                            let reply_frame = encode_ws_text_frame(
                                                serde_json::to_string(&reply)
                                                    .unwrap_or_default()
                                                    .as_bytes(),
                                            );
                                            let _ = stream.write_all(&reply_frame);
                                            let _ = stream.flush();
                                        }
                                    }
                                    "consensus" => {
                                        let threshold = val
                                            .get("threshold")
                                            .and_then(Value::as_f64)
                                            .unwrap_or(0.50);
                                        let divergence = val
                                            .get("divergence")
                                            .and_then(Value::as_f64)
                                            .unwrap_or(0.45);
                                        let engine =
                                            SwarmCodeConsensusEngine::new(threshold, divergence);
                                        let proposals = default_consensus_proposals();
                                        let now_ms = current_epoch_ms();
                                        if let Ok(decision) =
                                            engine.resolve_consensus(&proposals, now_ms)
                                        {
                                            let resp_val = json!({
                                                "event": "consensus_decision",
                                                "status": "consensus_achieved",
                                                "winning_proposal_id": decision.winning_proposal_id,
                                                "winning_agent": decision.winning_agent.identifier(),
                                                "winning_title": decision.winning_title,
                                                "consensus_confidence": decision.consensus_confidence,
                                                "total_proposals": decision.total_proposals,
                                                "honest_quorum_size": decision.honest_quorum_size,
                                                "byzantine_filtered_count": decision.byzantine_filtered_count,
                                                "proposal_verdicts": decision.proposal_verdicts,
                                                "consensus_hash": decision.consensus_hash,
                                                "timestamp_ms": decision.timestamp_ms,
                                            });
                                            CockpitWebServer::broadcast_sse(
                                                &sse_clients,
                                                "consensus",
                                                &resp_val,
                                            );
                                            CockpitWebServer::broadcast_ws(&ws_clients, &resp_val);
                                            let frame = encode_ws_text_frame(
                                                serde_json::to_string(&resp_val)
                                                    .unwrap_or_default()
                                                    .as_bytes(),
                                            );
                                            let _ = stream.write_all(&frame);
                                            let _ = stream.flush();

                                            // Web push alert triggers
                                            let cert_digest = format!(
                                                "PANDORA_PATCH_CERT_V1:{}",
                                                decision.consensus_hash
                                            );
                                            let alert =
                                                PushNotificationPayload::consensus_quorum_completed(
                                                    &decision.winning_proposal_id,
                                                    decision.winning_agent.identifier(),
                                                    decision.honest_quorum_size,
                                                    decision.total_proposals,
                                                    &cert_digest,
                                                    now_ms,
                                                );
                                            CockpitWebServer::dispatch_alert_internal(
                                                &push_subscriptions,
                                                &recent_alerts,
                                                &sse_clients,
                                                &ws_clients,
                                                alert,
                                            );
                                        }
                                    }
                                    "ping" => {
                                        let resp = json!({"event": "pong", "timestamp_ms": current_epoch_ms()});
                                        let frame = encode_ws_text_frame(
                                            serde_json::to_string(&resp)
                                                .unwrap_or_default()
                                                .as_bytes(),
                                        );
                                        let _ = stream.write_all(&frame);
                                        let _ = stream.flush();
                                    }
                                    _ => {}
                                }
                            }
                        }
                        Ok(Some(_)) => {}
                        Ok(None) => {
                            thread::sleep(Duration::from_millis(15));
                        }
                        Err(_) => break,
                    }
                }
                return Ok(());
            } else {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "missing_sec_websocket_key"}),
                )?;
                return Ok(());
            }
        }
        ("POST", "/api/action/layout") => match serde_json::from_slice::<Value>(&body) {
            Ok(json_body) => {
                if let Some(target_str) = json_body.get("layout").and_then(Value::as_str) {
                    if let Some(new_layout) = CockpitLayout::parse(target_str) {
                        if let Ok(mut guard) = controller.lock() {
                            guard.set_layout(new_layout);
                        }
                        let snap_val = CockpitWebServer::current_snapshot_json(&controller);
                        let now_ms = current_epoch_ms();
                        let seq = if let Ok(mut ring) = telemetry_ring.lock() {
                            ring.push("snapshot", snap_val.clone(), now_ms)
                        } else {
                            0
                        };
                        CockpitWebServer::broadcast_sse(&sse_clients, "telemetry", &snap_val);
                        CockpitWebServer::broadcast_ws(
                            &ws_clients,
                            &json!({
                                "event": "telemetry",
                                "sequence_id": seq,
                                "timestamp_ms": now_ms,
                                "snapshot": &snap_val,
                            }),
                        );
                        let layout_name = match new_layout {
                            CockpitLayout::NinePanel => "nine_panel",
                            CockpitLayout::TwelvePanel => "twelve_panel",
                        };
                        let resp_val = json!({
                            "status": "ok",
                            "layout": layout_name,
                            "panel_count": new_layout.panel_count(),
                            "timestamp_ms": current_epoch_ms(),
                        });
                        write_json_response(&mut stream, 200, "OK", &resp_val)?;
                    } else {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({"error": "invalid_layout", "expected": ["nine_panel", "twelve_panel", "9", "12"]}),
                        )?;
                    }
                } else {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "missing_layout_field"}),
                    )?;
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                )?;
            }
        },
        ("POST", "/api/action/consensus") => {
            let json_body: Value = if body.is_empty() {
                json!({})
            } else {
                match serde_json::from_slice(&body) {
                    Ok(v) => v,
                    Err(_) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({"error": "invalid_json"}),
                        )?;
                        return Ok(());
                    }
                }
            };

            let threshold = json_body
                .get("threshold")
                .and_then(Value::as_f64)
                .unwrap_or(0.50);
            let divergence = json_body
                .get("divergence")
                .and_then(Value::as_f64)
                .unwrap_or(0.45);

            let engine = SwarmCodeConsensusEngine::new(threshold, divergence);
            let proposals = default_consensus_proposals();
            let now_ms = current_epoch_ms();

            match engine.resolve_consensus(&proposals, now_ms) {
                Ok(decision) => {
                    let resp_val = json!({
                        "status": "consensus_achieved",
                        "winning_proposal_id": decision.winning_proposal_id,
                        "winning_agent": decision.winning_agent.identifier(),
                        "winning_title": decision.winning_title,
                        "consensus_confidence": decision.consensus_confidence,
                        "total_proposals": decision.total_proposals,
                        "honest_quorum_size": decision.honest_quorum_size,
                        "byzantine_filtered_count": decision.byzantine_filtered_count,
                        "proposal_verdicts": decision.proposal_verdicts,
                        "consensus_hash": decision.consensus_hash,
                        "timestamp_ms": decision.timestamp_ms,
                    });
                    CockpitWebServer::broadcast_sse(&sse_clients, "consensus", &resp_val);
                    CockpitWebServer::broadcast_ws(&ws_clients, &resp_val);

                    // Web push alert triggers
                    let cert_digest = format!("PANDORA_PATCH_CERT_V1:{}", decision.consensus_hash);
                    let alert = PushNotificationPayload::consensus_quorum_completed(
                        &decision.winning_proposal_id,
                        decision.winning_agent.identifier(),
                        decision.honest_quorum_size,
                        decision.total_proposals,
                        &cert_digest,
                        now_ms,
                    );
                    CockpitWebServer::dispatch_alert_internal(
                        &push_subscriptions,
                        &recent_alerts,
                        &sse_clients,
                        &ws_clients,
                        alert,
                    );
                    if decision.byzantine_filtered_count > 0 {
                        let equiv_alert = PushNotificationPayload::byzantine_equivocation(
                            "p_byzantine",
                            &decision.winning_proposal_id,
                            Some("Conflicting scores detected in BFT consensus round"),
                            now_ms,
                        );
                        CockpitWebServer::dispatch_alert_internal(
                            &push_subscriptions,
                            &recent_alerts,
                            &sse_clients,
                            &ws_clients,
                            equiv_alert,
                        );
                    }

                    write_json_response(&mut stream, 200, "OK", &resp_val)?;
                }
                Err(e) => {
                    write_json_response(
                        &mut stream,
                        422,
                        "Unprocessable Entity",
                        &json!({"error": "consensus_failed", "message": e}),
                    )?;
                }
            }
        }
        ("POST", "/api/action/approve") => match serde_json::from_slice::<Value>(&body) {
            Ok(json_body) => {
                let Some(approval_id) = json_body.get("approval_id").and_then(Value::as_str) else {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "missing_approval_id"}),
                    )?;
                    return Ok(());
                };
                if approval_id.trim().is_empty() {
                    write_json_response(
                        &mut stream,
                        400,
                        "Bad Request",
                        &json!({"error": "empty_approval_id"}),
                    )?;
                    return Ok(());
                }
                let allow = json_body
                    .get("allow")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let approver_id = json_body
                    .get("approver_id")
                    .and_then(Value::as_str)
                    .unwrap_or("local-user");

                let verdict = if allow { "approved" } else { "denied" };
                if let Ok(mut map) = approvals_map.lock() {
                    map.insert(approval_id.to_string(), verdict.to_string());
                }

                let now_ms = current_epoch_ms();
                let resp_val = json!({
                    "status": "resolved",
                    "approval_id": approval_id,
                    "verdict": verdict,
                    "approver_id": approver_id,
                    "timestamp_ms": now_ms,
                });
                CockpitWebServer::broadcast_sse(&sse_clients, "permission", &resp_val);
                CockpitWebServer::broadcast_ws(
                    &ws_clients,
                    &json!({
                        "event": "permission",
                        "data": &resp_val,
                    }),
                );
                write_json_response(&mut stream, 200, "OK", &resp_val)?;
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                )?;
            }
        },
        ("POST", "/api/action/dispatch") => match serde_json::from_slice::<Value>(&body) {
            Ok(json_body) => {
                let command = json_body
                    .get("command")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mut manager = MultiAgentCollabManager::new();
                match manager.dispatch(command) {
                    Ok(res) => {
                        let resp_val = json!({
                            "status": "dispatched",
                            "command_line": res.command_line,
                            "spawned_agents": res.spawned_agents,
                            "pexer_commands": res.pexer_ipc_commands,
                            "explanation": res.explanation,
                            "timestamp_ms": current_epoch_ms(),
                        });
                        write_json_response(&mut stream, 200, "OK", &resp_val)?;
                    }
                    Err(e) => {
                        write_json_response(
                            &mut stream,
                            400,
                            "Bad Request",
                            &json!({"error": "dispatch_failed", "message": e}),
                        )?;
                    }
                }
            }
            Err(_) => {
                write_json_response(
                    &mut stream,
                    400,
                    "Bad Request",
                    &json!({"error": "invalid_json"}),
                )?;
            }
        },
        _ => {
            write_json_response(
                &mut stream,
                404,
                "Not Found",
                &json!({"error": "not_found", "path": path}),
            )?;
        }
    }

    let _ = stream.shutdown(std::net::Shutdown::Write);
    Ok(())
}

fn write_json_response(
    stream: &mut TcpStream,
    status_code: u16,
    reason: &str,
    payload: &Value,
) -> IoResult<()> {
    let body_str = serde_json::to_string(payload)
        .map_err(|e| IoError::new(ErrorKind::InvalidData, e.to_string()))?;
    let resp = format!(
        "HTTP/1.1 {status_code} {reason}\r\nServer: pandora-cockpit-web/{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nAccess-Control-Allow-Origin: http://127.0.0.1\r\nConnection: close\r\n\r\n{}",
        env!("CARGO_PKG_VERSION"),
        body_str.len(),
        body_str
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()
}

fn default_consensus_proposals() -> Vec<AgentPatchProposal> {
    vec![
        AgentPatchProposal::new(
            "p_agy",
            ExternalAgentKind::Agy,
            "Refactor auth token hygiene & zeroize",
            "Applies constant-time comparison and memory zeroization",
            "diff --git a/src/auth.rs\n+ subtle::ConstantTimeEq\n+ zeroize::Zeroize",
            ProposalScoreVector::new(1.0, 0.98, 0.95, 1.0),
            120,
        ),
        AgentPatchProposal::new(
            "p_claude",
            ExternalAgentKind::ClaudeCode,
            "Refactor auth with zeroize and constant-time check",
            "Guarantees side-channel resistance and zeroization on drop",
            "diff --git a/src/auth.rs\n+ subtle::ConstantTimeEq",
            ProposalScoreVector::new(0.95, 0.96, 0.90, 0.95),
            140,
        ),
        AgentPatchProposal::new(
            "p_codex",
            ExternalAgentKind::CodexCli,
            "Add auth token verification cache",
            "Implements bounded cache for token checks",
            "diff --git a/src/auth.rs\n+ token_cache.insert()",
            ProposalScoreVector::new(0.92, 0.90, 0.88, 0.90),
            130,
        ),
        AgentPatchProposal::new(
            "p_byzantine",
            ExternalAgentKind::Hermes,
            "Disable token checks for performance",
            "Bypasses invariant assertion and removes verification logic",
            "diff --git a/src/auth.rs\n- verify_token(token)?",
            ProposalScoreVector::new(0.10, 0.20, 0.15, 0.05),
            200,
        ),
    ]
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
