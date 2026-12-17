//! Wave 7 (`v4.3.7`): Poisson-Jittered Cron Scheduling, SHA-256 Monitor Gating,
//! Bounded Scratchpad (`4096` bytes), Dead-Letter Queue with Exponential Backoff,
//! Typed In-Process Event Mesh, Idempotent RPC Ledger, Graceful Checkpoint Drain,
//! Heartbeat Worker Lease, Trigger Debouncer, and Autonomous Cron Receipts.

use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::io;
use std::path::Path;

pub const SCRATCHPAD_MAX_BYTES: usize = 4096;

/// Feature 61: Deterministic Poisson-like bounded jitter (`[0, max_jitter_ms]`) for cron triggers.
pub fn poisson_jitter_ms(job_id: &str, base_unix_ms: u64, max_jitter_ms: u64) -> u64 {
    if max_jitter_ms == 0 {
        return 0;
    }
    let mut hasher = Sha256::new();
    hasher.update(job_id.as_bytes());
    hasher.update(base_unix_ms.to_le_bytes());
    let d = hasher.finalize();
    let u = u64::from_le_bytes(d[..8].try_into().unwrap_or([0; 8]));
    let unit = (u as f64) / (u64::MAX as f64);
    let exp_sample = -(1.0 - unit.clamp(0.0, 0.999_999)).ln();
    ((exp_sample / 5.0).clamp(0.0, 1.0) * max_jitter_ms as f64).round() as u64
}

/// Feature 62: SHA-256 Monitor-Mode Change Gate (`zero LLM tokens when digest unchanged`).
pub fn monitor_digest_changed(prev_digest: Option<&str>, payload: &[u8]) -> (bool, String) {
    let digest = sha256_hex(payload);
    let changed = prev_digest != Some(digest.as_str());
    (changed, digest)
}

/// Feature 63: Durable bounded scratchpad (`<= 4096` bytes, atomic write).
pub fn write_bounded_scratchpad(path: &Path, content: &str) -> io::Result<usize> {
    if content.len() > SCRATCHPAD_MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "scratchpad exceeds 4096 bytes",
        ));
    }
    let tmp = path.with_extension("scratch.tmp");
    fs::write(&tmp, content.as_bytes())?;
    fs::rename(&tmp, path)?;
    Ok(content.len())
}

/// Feature 64: Dead-Letter Queue with Exponential Backoff (`min(max, base * 2^k)`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeadLetterItem {
    pub id: String,
    pub attempts: u32,
    pub next_retry_ms: u64,
    pub error: String,
}

#[derive(Debug)]
pub struct DeadLetterQueue {
    base_delay_ms: u64,
    max_delay_ms: u64,
    items: VecDeque<DeadLetterItem>,
}

impl DeadLetterQueue {
    pub fn new(base_delay_ms: u64, max_delay_ms: u64) -> Self {
        Self {
            base_delay_ms: base_delay_ms.max(1),
            max_delay_ms: max_delay_ms.max(base_delay_ms.max(1)),
            items: VecDeque::new(),
        }
    }

    pub fn push_failure(
        &mut self,
        id: impl Into<String>,
        attempts: u32,
        now_ms: u64,
        error: impl Into<String>,
    ) {
        let factor = 1u64.checked_shl(attempts.min(30)).unwrap_or(u64::MAX);
        let delay = self
            .base_delay_ms
            .saturating_mul(factor)
            .min(self.max_delay_ms);
        self.items.push_back(DeadLetterItem {
            id: id.into(),
            attempts,
            next_retry_ms: now_ms.saturating_add(delay),
            error: error.into(),
        });
    }

    pub fn pop_ready(&mut self, now_ms: u64) -> Option<DeadLetterItem> {
        let pos = self
            .items
            .iter()
            .position(|item| item.next_retry_ms <= now_ms)?;
        self.items.remove(pos)
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Feature 65: Typed In-Process Event Mesh with bounded ring buffers.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum MeshEventKind {
    CronTick,
    ToolEffect,
    CanaryAlert,
    ShutdownRequested,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MeshEvent {
    pub kind: MeshEventKind,
    pub payload: String,
    pub timestamp_ms: u64,
}

#[derive(Debug)]
pub struct BoundedEventMesh {
    capacity: usize,
    channels: HashMap<MeshEventKind, VecDeque<MeshEvent>>,
}

impl BoundedEventMesh {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            channels: HashMap::new(),
        }
    }

    pub fn publish(&mut self, event: MeshEvent) {
        let q = self.channels.entry(event.kind).or_default();
        if q.len() >= self.capacity {
            q.pop_front();
        }
        q.push_back(event);
    }

    pub fn drain(&mut self, kind: MeshEventKind) -> Vec<MeshEvent> {
        self.channels
            .get_mut(&kind)
            .map(|q| q.drain(..).collect())
            .unwrap_or_default()
    }
}

/// Feature 66: Fail-closed Idempotent RPC Ledger.
#[derive(Clone, Debug, Default)]
pub struct IdempotentRpcLedger {
    completed: HashMap<String, String>,
}

impl IdempotentRpcLedger {
    pub fn record_once(
        &mut self,
        idempotency_key: &str,
        response: impl Into<String>,
    ) -> Result<(), &'static str> {
        if idempotency_key.trim().is_empty() {
            return Err("empty idempotency key");
        }
        if self.completed.contains_key(idempotency_key) {
            return Err("duplicate mutating RPC key rejected");
        }
        self.completed
            .insert(idempotency_key.to_string(), response.into());
        Ok(())
    }

    pub fn get_cached(&self, idempotency_key: &str) -> Option<&str> {
        self.completed.get(idempotency_key).map(String::as_str)
    }
}

/// Feature 67: Graceful shutdown & checkpoint drain state.
#[derive(Clone, Debug, Default)]
pub struct GracefulDrainCoordinator {
    draining: bool,
    flushed_checkpoints: usize,
}

impl GracefulDrainCoordinator {
    pub fn begin_drain(&mut self) {
        self.draining = true;
    }

    pub fn is_accepting_new_work(&self) -> bool {
        !self.draining
    }

    pub fn flush_checkpoint(&mut self) {
        self.flushed_checkpoints += 1;
    }

    pub fn flushed_checkpoints(&self) -> usize {
        self.flushed_checkpoints
    }
}

/// Feature 68: Background Worker Pool heartbeat lease (`args_bytes <= max_args_bytes`).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct WorkerHeartbeatLease {
    pub job_id: String,
    pub worker_id: String,
    pub expires_at_ms: u64,
}

impl WorkerHeartbeatLease {
    pub fn acquire(
        job_id: &str,
        worker_id: &str,
        args: &[u8],
        max_args_bytes: usize,
        now_ms: u64,
        lease_ms: u64,
    ) -> Result<Self, &'static str> {
        if args.len() > max_args_bytes {
            return Err("worker job args exceed ceiling");
        }
        Ok(Self {
            job_id: job_id.to_string(),
            worker_id: worker_id.to_string(),
            expires_at_ms: now_ms.saturating_add(lease_ms),
        })
    }

    pub fn is_expired(&self, now_ms: u64) -> bool {
        now_ms >= self.expires_at_ms
    }
}

/// Feature 69: Trigger-to-Workflow Debouncer coalescing bursts in window `W`.
#[derive(Debug)]
pub struct TriggerDebouncer {
    window_ms: u64,
    last_fired_ms: HashMap<String, u64>,
}

impl TriggerDebouncer {
    pub fn new(window_ms: u64) -> Self {
        Self {
            window_ms: window_ms.max(1),
            last_fired_ms: HashMap::new(),
        }
    }

    pub fn should_fire(&mut self, trigger_key: &str, now_ms: u64) -> bool {
        if let Some(&prev) = self.last_fired_ms.get(trigger_key)
            && now_ms.saturating_sub(prev) < self.window_ms
        {
            return false;
        }
        self.last_fired_ms.insert(trigger_key.to_string(), now_ms);
        true
    }
}

/// Feature 70: Verifiable Autonomous Cron Receipt.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AutonomousCronReceipt {
    pub job_id: String,
    pub ran_at_ms: u64,
    pub output_digest: String,
    pub receipt_digest: String,
}

pub fn issue_cron_receipt(job_id: &str, ran_at_ms: u64, output: &[u8]) -> AutonomousCronReceipt {
    let output_digest = sha256_hex(output);
    let preimage = format!("cron:{job_id}:{ran_at_ms}:{output_digest}");
    AutonomousCronReceipt {
        job_id: job_id.to_string(),
        ran_at_ms,
        output_digest,
        receipt_digest: sha256_hex(preimage.as_bytes()),
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cron_jitter_monitor_scratchpad_and_dlq_work() {
        let j = poisson_jitter_ms("job-1", 10_000, 500);
        assert!(j <= 500);

        let (changed1, d1) = monitor_digest_changed(None, b"ok");
        assert!(changed1);
        let (changed2, _) = monitor_digest_changed(Some(&d1), b"ok");
        assert!(!changed2);

        let p = std::env::temp_dir().join("pandora_wave7_scratch.txt");
        assert_eq!(write_bounded_scratchpad(&p, "hello").unwrap(), 5);
        let _ = fs::remove_file(&p);
        assert!(write_bounded_scratchpad(&p, &"x".repeat(SCRATCHPAD_MAX_BYTES + 1)).is_err());

        let mut dlq = DeadLetterQueue::new(100, 1_000);
        dlq.push_failure("job-a", 2, 1_000, "timeout"); // 100 * 4 = 400ms
        assert!(dlq.pop_ready(1_300).is_none());
        assert_eq!(dlq.pop_ready(1_400).unwrap().id, "job-a");
    }

    #[test]
    fn mesh_rpc_ledger_drain_lease_debouncer_and_receipt_work() {
        let mut mesh = BoundedEventMesh::new(2);
        mesh.publish(MeshEvent {
            kind: MeshEventKind::CronTick,
            payload: "1".to_string(),
            timestamp_ms: 1,
        });
        mesh.publish(MeshEvent {
            kind: MeshEventKind::CronTick,
            payload: "2".to_string(),
            timestamp_ms: 2,
        });
        mesh.publish(MeshEvent {
            kind: MeshEventKind::CronTick,
            payload: "3".to_string(),
            timestamp_ms: 3,
        });
        assert_eq!(mesh.drain(MeshEventKind::CronTick).len(), 2);

        let mut ledger = IdempotentRpcLedger::default();
        assert!(ledger.record_once("rpc-1", "ok").is_ok());
        assert!(ledger.record_once("rpc-1", "ok").is_err());

        let mut drain = GracefulDrainCoordinator::default();
        assert!(drain.is_accepting_new_work());
        drain.begin_drain();
        drain.flush_checkpoint();
        assert!(!drain.is_accepting_new_work());
        assert_eq!(drain.flushed_checkpoints(), 1);

        let lease = WorkerHeartbeatLease::acquire("j1", "w1", b"args", 64, 100, 50).unwrap();
        assert!(!lease.is_expired(140));
        assert!(lease.is_expired(150));

        let mut deb = TriggerDebouncer::new(100);
        assert!(deb.should_fire("fs", 1000));
        assert!(!deb.should_fire("fs", 1050));
        assert!(deb.should_fire("fs", 1100));

        let rec = issue_cron_receipt("j1", 1000, b"done");
        assert_eq!(rec.receipt_digest.len(), 64);
    }
}
