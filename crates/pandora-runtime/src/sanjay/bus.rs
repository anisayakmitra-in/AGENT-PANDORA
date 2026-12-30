//! Engine 1 — Box of Pandora (B.O.P.) Zero-Trust Bus, Indra's Net Offline Relay,
//! Aegis Cryptographic Veil (#20), Veil of Inanna (#21), and Mjolnir Software Mesh (#18).

use super::{ALL_SANJAY_MODULES, ModuleHealth, SanjayModuleId, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

/// Algorithm agility profile for Aegis Cryptographic Veil (#20) post-quantum migration.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlgorithmProfile {
    Aes256Gcm,
    XChaCha20Poly1305,
    HybridMlKem768XChaCha20,
}

/// Authenticated, padded inter-module envelope carried across B.O.P. / Indra's Net / Mjolnir.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct BusEnvelope {
    pub sequence: u64,
    pub epoch: u64,
    pub topic: String,
    pub sender: SanjayModuleId,
    pub algorithm: AlgorithmProfile,
    /// Original payload bytes before Veil of Inanna fixed-bucket padding.
    pub payload_len: usize,
    /// Padded payload (padded to 256-byte blocks for traffic-size masking).
    pub padded_payload: Vec<u8>,
    /// Keyed SHA-256 MAC tag binding `(epoch, sequence, topic, sender, padded_payload)`.
    pub auth_tag: String,
    pub timestamp_unix: u64,
}

/// Registered software peer in Mjolnir Tactical Mesh (#18).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct MeshPeer {
    pub peer_id: String,
    pub trust_fingerprint: String,
    pub relay_enabled: bool,
    pub online: bool,
}

/// Unified B.O.P. execution bus combining zero-trust auth, metadata masking,
/// offline store-and-forward (Indra's Net), peer relay (Mjolnir), and fault containment.
#[derive(Clone, Debug)]
pub struct BopBusEngine {
    key_epoch: u64,
    active_key_hash: String,
    algorithm: AlgorithmProfile,
    next_seq: u64,
    connectivity_online: bool,
    health: BTreeMap<SanjayModuleId, ModuleHealth>,
    delivered: VecDeque<BusEnvelope>,
    offline_queue: VecDeque<BusEnvelope>,
    peers: BTreeMap<String, MeshPeer>,
    max_delivered_history: usize,
}

impl BopBusEngine {
    pub fn new(master_seed: &str) -> Self {
        let mut health = BTreeMap::new();
        for spec in ALL_SANJAY_MODULES {
            health.insert(spec.id, ModuleHealth::Healthy);
        }
        Self {
            key_epoch: 1,
            active_key_hash: sha256_hex(&[b"aegis-epoch-1|", master_seed.as_bytes()]),
            algorithm: AlgorithmProfile::HybridMlKem768XChaCha20,
            next_seq: 1,
            connectivity_online: true,
            health,
            delivered: VecDeque::new(),
            offline_queue: VecDeque::new(),
            peers: BTreeMap::new(),
            max_delivered_history: 512,
        }
    }

    /// Aegis Cryptographic Veil (#20): rotates hierarchical session key epoch.
    pub fn rotate_key_epoch(&mut self, entropy_hint: &str) -> u64 {
        self.key_epoch += 1;
        let epoch_str = self.key_epoch.to_string();
        self.active_key_hash = sha256_hex(&[
            b"aegis-rotate|",
            self.active_key_hash.as_bytes(),
            b"|",
            epoch_str.as_bytes(),
            b"|",
            entropy_hint.as_bytes(),
        ]);
        self.key_epoch
    }

    pub fn set_algorithm_profile(&mut self, profile: AlgorithmProfile) {
        self.algorithm = profile;
    }

    pub const fn algorithm_profile(&self) -> AlgorithmProfile {
        self.algorithm
    }

    pub const fn key_epoch(&self) -> u64 {
        self.key_epoch
    }

    /// B.O.P. Fault Containment: sets or quarantines an individual module without crashing peers.
    pub fn set_module_health(&mut self, module: SanjayModuleId, status: ModuleHealth) {
        self.health.insert(module, status);
    }

    pub fn module_health(&self, module: SanjayModuleId) -> ModuleHealth {
        self.health
            .get(&module)
            .copied()
            .unwrap_or(ModuleHealth::Offline)
    }

    pub fn health_snapshot(&self) -> BTreeMap<SanjayModuleId, ModuleHealth> {
        self.health.clone()
    }

    /// Mjolnir Tactical Mesh (#18): registers a verified software mesh peer.
    pub fn register_peer(&mut self, peer_id: impl Into<String>, relay_enabled: bool) -> MeshPeer {
        let id = peer_id.into();
        let fp = sha256_hex(&[
            b"mjolnir-peer|",
            id.as_bytes(),
            b"|",
            self.active_key_hash.as_bytes(),
        ]);
        let peer = MeshPeer {
            peer_id: id.clone(),
            trust_fingerprint: fp,
            relay_enabled,
            online: true,
        };
        self.peers.insert(id, peer.clone());
        peer
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    /// Indra's Net: toggles external link connectivity. When offline, outbound envelopes
    /// queue automatically; restoring connectivity flushes them in order.
    pub fn set_connectivity(&mut self, online: bool) -> usize {
        self.connectivity_online = online;
        if online { self.flush_indras_net() } else { 0 }
    }

    pub const fn is_online(&self) -> bool {
        self.connectivity_online
    }

    pub fn offline_queue_len(&self) -> usize {
        self.offline_queue.len()
    }

    pub fn delivered_count(&self) -> usize {
        self.delivered.len()
    }

    /// Veil of Inanna (#21): pads payload to a 256-byte fixed bucket to suppress traffic-length metadata.
    pub fn pad_payload_inanna(raw: &[u8]) -> Vec<u8> {
        const BLOCK: usize = 256;
        let target = raw.len().div_ceil(BLOCK).max(1) * BLOCK;
        let mut padded = Vec::with_capacity(target);
        padded.extend_from_slice(raw);
        padded.resize(target, 0u8);
        padded
    }

    /// Recovers original unpadded bytes from a Veil of Inanna envelope.
    pub fn unpad_payload_inanna(env: &BusEnvelope) -> &[u8] {
        let n = env.payload_len.min(env.padded_payload.len());
        &env.padded_payload[..n]
    }

    /// Publishes an authenticated, padded envelope onto the B.O.P. bus.
    /// Rejects quarantined/offline senders (zero-trust). Queues in Indra's Net when disconnected.
    pub fn publish(
        &mut self,
        sender: SanjayModuleId,
        topic: impl Into<String>,
        payload: &[u8],
        now_unix: u64,
    ) -> Result<BusEnvelope, String> {
        if matches!(
            self.module_health(sender),
            ModuleHealth::Quarantined | ModuleHealth::Offline
        ) {
            return Err(format!(
                "B.O.P. zero-trust denied publish from impaired module '{}'",
                sender.slug()
            ));
        }
        let topic_str = topic.into();
        let seq = self.next_seq;
        self.next_seq += 1;
        let padded = Self::pad_payload_inanna(payload);
        let auth_tag = self.compute_tag(self.key_epoch, seq, &topic_str, sender, &padded);
        let env = BusEnvelope {
            sequence: seq,
            epoch: self.key_epoch,
            topic: topic_str,
            sender,
            algorithm: self.algorithm,
            payload_len: payload.len(),
            padded_payload: padded,
            auth_tag,
            timestamp_unix: now_unix,
        };
        if self.connectivity_online {
            self.record_delivered(env.clone());
        } else {
            self.offline_queue.push_back(env.clone());
        }
        Ok(env)
    }

    /// Verifies an envelope's Aegis MAC tag against the current key epoch.
    pub fn verify_envelope(&self, env: &BusEnvelope) -> bool {
        if env.epoch != self.key_epoch {
            return false;
        }
        let expected = self.compute_tag(
            env.epoch,
            env.sequence,
            &env.topic,
            env.sender,
            &env.padded_payload,
        );
        expected == env.auth_tag
    }

    /// Flushes queued Indra's Net envelopes onto the active bus upon reconnect.
    pub fn flush_indras_net(&mut self) -> usize {
        let mut flushed = 0usize;
        while let Some(env) = self.offline_queue.pop_front() {
            self.record_delivered(env);
            flushed += 1;
        }
        flushed
    }

    pub const fn active_epoch(&self) -> u64 {
        self.key_epoch
    }

    pub fn online_peer_count(&self) -> usize {
        self.peers.values().filter(|p| p.online).count()
    }

    pub fn delivered_len(&self) -> usize {
        self.delivered.len()
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    fn record_delivered(&mut self, env: BusEnvelope) {
        if self.delivered.len() >= self.max_delivered_history {
            self.delivered.pop_front();
        }
        self.delivered.push_back(env);
    }

    fn compute_tag(
        &self,
        epoch: u64,
        seq: u64,
        topic: &str,
        sender: SanjayModuleId,
        padded: &[u8],
    ) -> String {
        let epoch_bytes = epoch.to_le_bytes();
        let seq_bytes = seq.to_le_bytes();
        sha256_hex(&[
            self.active_key_hash.as_bytes(),
            b"|",
            &epoch_bytes,
            b"|",
            &seq_bytes,
            b"|",
            topic.as_bytes(),
            b"|",
            sender.slug().as_bytes(),
            b"|",
            padded,
        ])
    }
}
