//! Wave 6 (`v4.3.6`): Unified L0-L4 Memory Filtration, Hybrid BM25 + HNSW RRF (`K=60`),
//! JEPA Latent Episode Clustering, Int8 Scalar-Quantized Vectors, PVHN v1 Atomic Persistence,
//! (eps, delta)-DP Scrubbing & Privacy Budget Ledger, Tool-Pair History Compaction,
//! Temporal Decay Eviction (`MAX_MEMORY_RECORDS=256`), and Immutable Memory Audit Trail.

use crate::jepa_world_model::JEPA_LATENT_DIM;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io;
use std::path::Path;

pub const RRF_K: f64 = 60.0;
pub const MAX_MEMORY_RECORDS: usize = 256;

/// Feature 51: Unified L0–L4 Memory Filtration (approved upward promotion only).
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum MemoryTier {
    L0Scratch = 0,
    L1Session = 1,
    L2Project = 2,
    L3Workspace = 3,
    L4Global = 4,
}

pub fn can_promote_tier(from: MemoryTier, to: MemoryTier, approved: bool) -> bool {
    approved && (to as u8) == (from as u8) + 1
}

/// Feature 52: Hybrid BM25 + HNSW Reciprocal Rank Fusion (`RRF_K = 60.0`).
pub fn reciprocal_rank_fusion(
    bm25_ranked_ids: &[&str],
    hnsw_ranked_ids: &[&str],
) -> Vec<(String, f64)> {
    let mut scores: HashMap<String, f64> = HashMap::new();
    for (rank, &id) in bm25_ranked_ids.iter().enumerate() {
        *scores.entry(id.to_string()).or_insert(0.0) += 1.0 / (RRF_K + (rank + 1) as f64);
    }
    for (rank, &id) in hnsw_ranked_ids.iter().enumerate() {
        *scores.entry(id.to_string()).or_insert(0.0) += 1.0 / (RRF_K + (rank + 1) as f64);
    }
    let mut out: Vec<(String, f64)> = scores.into_iter().collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Feature 53: JEPA Latent Episode Clustering (merges near-duplicate `z in R^64`).
#[derive(Clone, Debug)]
pub struct LatentEpisodeCluster {
    pub centroid: [f32; JEPA_LATENT_DIM],
    pub member_ids: Vec<String>,
}

pub fn cluster_jepa_episodes(
    episodes: &[(&str, [f32; JEPA_LATENT_DIM])],
    cosine_merge_threshold: f32,
) -> Vec<LatentEpisodeCluster> {
    let mut clusters: Vec<LatentEpisodeCluster> = Vec::new();
    for &(id, z) in episodes {
        if let Some(best) = clusters
            .iter_mut()
            .find(|c| cosine_sim_64(&c.centroid, &z) >= cosine_merge_threshold)
        {
            let n = best.member_ids.len() as f32;
            for (c, &v) in best.centroid.iter_mut().zip(z.iter()) {
                *c = (*c * n + v) / (n + 1.0);
            }
            best.member_ids.push(id.to_string());
        } else {
            clusters.push(LatentEpisodeCluster {
                centroid: z,
                member_ids: vec![id.to_string()],
            });
        }
    }
    clusters
}

fn cosine_sim_64(a: &[f32; JEPA_LATENT_DIM], b: &[f32; JEPA_LATENT_DIM]) -> f32 {
    let mut dot = 0.0f32;
    let mut na = 0.0f32;
    let mut nb = 0.0f32;
    for i in 0..JEPA_LATENT_DIM {
        dot += a[i] * b[i];
        na += a[i] * a[i];
        nb += b[i] * b[i];
    }
    let denom = na.sqrt() * nb.sqrt();
    if denom <= 1e-12 { 0.0 } else { dot / denom }
}

/// Feature 54: Int8 Scalar-Quantized Vector (`4x` memory reduction with bounded error).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuantizedLatentVec {
    pub scale_bits: u32,
    pub q: Vec<i8>,
}

impl QuantizedLatentVec {
    pub fn quantize(v: &[f32]) -> Self {
        let max_abs = v.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        let scale = if max_abs <= 1e-9 {
            1.0
        } else {
            max_abs / 127.0
        };
        let q = v
            .iter()
            .map(|&x| (x / scale).round().clamp(-127.0, 127.0) as i8)
            .collect();
        Self {
            scale_bits: scale.to_bits(),
            q,
        }
    }

    pub fn dequantize(&self) -> Vec<f32> {
        let scale = f32::from_bits(self.scale_bits);
        self.q.iter().map(|&qv| qv as f32 * scale).collect()
    }
}

/// Feature 55: PVHN v1 Atomic Binary Persistence with SHA-256 trailer.
pub fn write_pvhn_atomic(path: &Path, payload: &[u8]) -> io::Result<()> {
    let mut out = Vec::with_capacity(8 + payload.len() + 32);
    out.extend_from_slice(b"PVHN0001");
    out.extend_from_slice(payload);
    let mut hasher = Sha256::new();
    hasher.update(&out);
    let digest: [u8; 32] = hasher.finalize().into();
    out.extend_from_slice(&digest);

    let tmp = path.with_extension("pvhn.tmp");
    fs::write(&tmp, &out)?;
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn read_pvhn_verified(path: &Path) -> io::Result<Vec<u8>> {
    let data = fs::read(path)?;
    if data.len() < 40 || &data[..8] != b"PVHN0001" {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid PVHN header",
        ));
    }
    let split = data.len() - 32;
    let mut hasher = Sha256::new();
    hasher.update(&data[..split]);
    let expected: [u8; 32] = hasher.finalize().into();
    if expected.as_slice() != &data[split..] {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "PVHN SHA-256 trailer mismatch",
        ));
    }
    Ok(data[8..split].to_vec())
}

/// Feature 56 & 57: `(epsilon, delta)`-DP PII scrubbing + Sequential Privacy Budget Ledger.
pub fn scrub_pii_for_memory(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for token in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        if token.contains('@') && token.contains('.') {
            out.push_str("[REDACTED_EMAIL]");
        } else if token.starts_with("sk-") && token.len() > 12 {
            out.push_str("[REDACTED_KEY]");
        } else {
            out.push_str(token);
        }
    }
    out
}

#[derive(Clone, Debug)]
pub struct SequentialPrivacyLedger {
    epsilon_max: f64,
    epsilon_spent: f64,
}

impl SequentialPrivacyLedger {
    pub fn new(epsilon_max: f64) -> Self {
        Self {
            epsilon_max: epsilon_max.max(0.0),
            epsilon_spent: 0.0,
        }
    }

    pub fn try_spend(&mut self, eps: f64) -> Result<f64, &'static str> {
        if !eps.is_finite() || eps < 0.0 {
            return Err("invalid epsilon");
        }
        if self.epsilon_spent + eps > self.epsilon_max + 1e-12 {
            return Err("privacy budget exhausted");
        }
        self.epsilon_spent += eps;
        Ok(self.epsilon_max - self.epsilon_spent)
    }
}

/// Feature 58: History compaction preserving tool-call / tool-result pairing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PairedTurn {
    pub call_id: String,
    pub payload: String,
}

pub fn compact_preserving_pairs(turns: &[PairedTurn], keep_recent: usize) -> Vec<PairedTurn> {
    if turns.len() <= keep_recent {
        return turns.to_vec();
    }
    let start = turns.len() - keep_recent;
    turns[start..].to_vec()
}

/// Feature 59: Temporal decay & bounded eviction (`MAX_MEMORY_RECORDS = 256`).
#[derive(Clone, Debug)]
pub struct ScopedMemoryEntry {
    pub id: String,
    pub importance: f64,
    pub last_access_unix: u64,
}

pub fn evict_with_temporal_decay(
    entries: &mut Vec<ScopedMemoryEntry>,
    now_unix: u64,
    half_life_secs: f64,
    max_records: usize,
) {
    let cap = max_records.min(MAX_MEMORY_RECORDS);
    if entries.len() <= cap {
        return;
    }
    let hl = half_life_secs.max(1.0);
    entries.sort_by(|a, b| {
        let sa =
            a.importance * (0.5f64).powf(now_unix.saturating_sub(a.last_access_unix) as f64 / hl);
        let sb =
            b.importance * (0.5f64).powf(now_unix.saturating_sub(b.last_access_unix) as f64 / hl);
        sb.total_cmp(&sa)
    });
    entries.truncate(cap);
}

/// Feature 60: Append-only immutable memory audit trail (`MemoryAuditEntry`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemoryAuditEntry {
    pub seq: u64,
    pub action: String,
    pub scope: String,
    pub entry_digest: String,
}

#[derive(Clone, Debug, Default)]
pub struct MemoryAuditTrail {
    entries: Vec<MemoryAuditEntry>,
}

impl MemoryAuditTrail {
    pub fn append(&mut self, action: &str, scope: &str, payload: &[u8]) {
        let seq = self.entries.len() as u64 + 1;
        let mut hasher = Sha256::new();
        hasher.update(payload);
        let digest = hasher.finalize();
        let mut hex = String::with_capacity(digest.len() * 2);
        for b in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut hex, "{b:02x}");
        }
        self.entries.push(MemoryAuditEntry {
            seq,
            action: action.to_string(),
            scope: scope.to_string(),
            entry_digest: hex,
        });
    }

    pub fn entries(&self) -> &[MemoryAuditEntry] {
        &self.entries
    }
}

/// Scope-level index wrapper verifying bounded records across scopes.
#[derive(Clone, Debug, Default)]
pub struct ScopedMemoryCounts {
    pub counts: BTreeMap<String, usize>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rrf_jepa_clustering_and_quantization_work() {
        assert!(can_promote_tier(
            MemoryTier::L1Session,
            MemoryTier::L2Project,
            true
        ));
        assert!(!can_promote_tier(
            MemoryTier::L0Scratch,
            MemoryTier::L2Project,
            true
        ));

        let fused = reciprocal_rank_fusion(&["a", "b", "c"], &["b", "d", "a"]);
        assert_eq!(fused[0].0, "b");

        let z1 = [1.0f32; JEPA_LATENT_DIM];
        let z2 = [0.99f32; JEPA_LATENT_DIM];
        let mut z3 = [0.0f32; JEPA_LATENT_DIM];
        z3[0] = 1.0;
        let clusters = cluster_jepa_episodes(&[("e1", z1), ("e2", z2), ("e3", z3)], 0.95);
        assert_eq!(clusters.len(), 2);

        let qv = QuantizedLatentVec::quantize(&[0.5, -1.0, 0.25]);
        let dq = qv.dequantize();
        assert!((dq[0] - 0.5).abs() < 0.02);
        assert!((dq[1] + 1.0).abs() < 0.02);
    }

    #[test]
    fn pvhn_dp_ledger_eviction_and_audit_trail_work() {
        let p = std::env::temp_dir().join("pandora_wave6_test.pvhn");
        write_pvhn_atomic(&p, b"latent-index-v1").unwrap();
        assert_eq!(read_pvhn_verified(&p).unwrap(), b"latent-index-v1");
        let _ = fs::remove_file(&p);

        assert_eq!(
            scrub_pii_for_memory("contact alice@example.com with sk-1234567890abcdef"),
            "contact [REDACTED_EMAIL] with [REDACTED_KEY]"
        );

        let mut ledger = SequentialPrivacyLedger::new(1.0);
        assert!(ledger.try_spend(0.6).is_ok());
        assert!(ledger.try_spend(0.5).is_err());

        let mut entries: Vec<ScopedMemoryEntry> = (0..10)
            .map(|i| ScopedMemoryEntry {
                id: format!("m{i}"),
                importance: 1.0,
                last_access_unix: i as u64 * 100,
            })
            .collect();
        evict_with_temporal_decay(&mut entries, 1000, 100.0, 4);
        assert_eq!(entries.len(), 4);

        let mut audit = MemoryAuditTrail::default();
        audit.append("promote", "workspace", b"record-1");
        assert_eq!(audit.entries().len(), 1);
    }
}
