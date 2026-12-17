//! Wave 2 (`v4.3.2`): Streaming SSE parser, Token-Bucket Rate Limiter,
//! Lagrangian Dual Cost-Latency Router, Full-Jitter Exponential Backoff,
//! and 3-State Provider Health Circuit Breaker.

use std::collections::VecDeque;
use std::fmt;

/// Maximum buffered bytes in the incremental SSE frame parser (256 KiB).
pub const MAX_SSE_FRAME_BYTES: usize = 256 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SseParseError {
    FrameBufferExceeded { buffered: usize, limit: usize },
}

impl fmt::Display for SseParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FrameBufferExceeded { buffered, limit } => {
                write!(f, "SSE frame buffer exceeded ({buffered} > {limit} bytes)")
            }
        }
    }
}

impl std::error::Error for SseParseError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SseFrame {
    pub event: Option<String>,
    pub id: Option<String>,
    pub data: String,
}

/// Incremental bounded SSE parser (`\n\n` / `\r\n\r\n` frame boundaries).
#[derive(Debug, Default)]
pub struct SseStreamParser {
    buffer: Vec<u8>,
    max_frame_bytes: usize,
}

impl SseStreamParser {
    pub fn new() -> Self {
        Self {
            buffer: Vec::new(),
            max_frame_bytes: MAX_SSE_FRAME_BYTES,
        }
    }

    pub fn with_max_frame_bytes(max_frame_bytes: usize) -> Self {
        Self {
            buffer: Vec::new(),
            max_frame_bytes: max_frame_bytes.max(64),
        }
    }

    pub fn buffered_len(&self) -> usize {
        self.buffer.len()
    }

    pub fn push_bytes(&mut self, chunk: &[u8]) -> Result<Vec<SseFrame>, SseParseError> {
        if self.buffer.len().saturating_add(chunk.len()) > self.max_frame_bytes {
            return Err(SseParseError::FrameBufferExceeded {
                buffered: self.buffer.len().saturating_add(chunk.len()),
                limit: self.max_frame_bytes,
            });
        }
        self.buffer.extend_from_slice(chunk);
        let mut frames = Vec::new();
        while let Some((split_idx, sep_len)) = find_frame_boundary(&self.buffer) {
            let raw = self.buffer[..split_idx].to_vec();
            self.buffer.drain(..split_idx + sep_len);
            if let Some(frame) = parse_single_frame(&raw) {
                frames.push(frame);
            }
        }
        Ok(frames)
    }
}

fn find_frame_boundary(buf: &[u8]) -> Option<(usize, usize)> {
    let mut i = 0;
    while i + 1 < buf.len() {
        if buf[i] == b'\n' && buf[i + 1] == b'\n' {
            return Some((i, 2));
        }
        if i + 3 < buf.len()
            && buf[i] == b'\r'
            && buf[i + 1] == b'\n'
            && buf[i + 2] == b'\r'
            && buf[i + 3] == b'\n'
        {
            return Some((i, 4));
        }
        i += 1;
    }
    None
}

fn parse_single_frame(raw: &[u8]) -> Option<SseFrame> {
    let text = String::from_utf8_lossy(raw);
    let mut event: Option<String> = None;
    let mut id: Option<String> = None;
    let mut data_lines = Vec::new();
    for raw_line in text.lines() {
        let line = raw_line.trim_end_matches('\r');
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("event:") {
            event = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("id:") {
            id = Some(rest.trim().to_string());
        } else if let Some(rest) = line.strip_prefix("data:") {
            data_lines.push(rest.trim_start().to_string());
        }
    }
    if data_lines.is_empty() && event.is_none() && id.is_none() {
        None
    } else {
        Some(SseFrame {
            event,
            id,
            data: data_lines.join("\n"),
        })
    }
}

/// Token-Bucket Rate Limiter per provider (`tokens(t) <= capacity`).
#[derive(Clone, Debug)]
pub struct TokenBucketLimiter {
    capacity: f64,
    refill_per_sec: f64,
    tokens: f64,
    last_refill_ms: u64,
}

impl TokenBucketLimiter {
    pub fn new(capacity: f64, refill_per_sec: f64, now_ms: u64) -> Self {
        let cap = capacity.max(1.0);
        Self {
            capacity: cap,
            refill_per_sec: refill_per_sec.max(0.0),
            tokens: cap,
            last_refill_ms: now_ms,
        }
    }

    pub fn available_tokens(&mut self, now_ms: u64) -> f64 {
        let dt_ms = now_ms.saturating_sub(self.last_refill_ms);
        if dt_ms > 0 {
            let added = (dt_ms as f64 / 1000.0) * self.refill_per_sec;
            self.tokens = (self.tokens + added).min(self.capacity);
            self.last_refill_ms = now_ms;
        }
        self.tokens
    }

    pub fn try_acquire(&mut self, now_ms: u64, cost: f64) -> bool {
        if !cost.is_finite() || cost <= 0.0 {
            return true;
        }
        let avail = self.available_tokens(now_ms);
        if avail + 1e-9 >= cost {
            self.tokens = (avail - cost).max(0.0);
            true
        } else {
            false
        }
    }
}

#[derive(Clone, Debug)]
pub struct ProviderArmStats {
    pub provider_id: String,
    pub mean_latency_ms: f64,
    pub mean_cost_usd: f64,
}

/// Cost-Constrained Lagrangian Dual Router:
/// `min E[latency] s.t. E[cost] <= cost_budget` via projected dual ascent.
#[derive(Clone, Debug)]
pub struct LagrangianDualRouter {
    cost_budget: f64,
    lambda: f64,
}

impl LagrangianDualRouter {
    pub fn new(cost_budget: f64) -> Self {
        Self {
            cost_budget: cost_budget.max(1e-9),
            lambda: 0.0,
        }
    }

    pub fn lambda(&self) -> f64 {
        self.lambda
    }

    pub fn select_arm(&self, arms: &[ProviderArmStats]) -> Option<usize> {
        arms.iter()
            .enumerate()
            .filter(|(_, a)| a.mean_latency_ms.is_finite() && a.mean_cost_usd.is_finite())
            .min_by(|(_, a), (_, b)| {
                let la = a.mean_latency_ms + self.lambda * (a.mean_cost_usd - self.cost_budget);
                let lb = b.mean_latency_ms + self.lambda * (b.mean_cost_usd - self.cost_budget);
                la.total_cmp(&lb)
            })
            .map(|(idx, _)| idx)
    }

    pub fn update_dual(&mut self, observed_cost: f64, step_size: f64) {
        if observed_cost.is_finite() && step_size.is_finite() && step_size > 0.0 {
            self.lambda = (self.lambda + step_size * (observed_cost - self.cost_budget)).max(0.0);
        }
    }
}

/// Exponential backoff with deterministic full-jitter bounded by `max_total_ms`.
#[derive(Clone, Debug)]
pub struct RetryBackoffPolicy {
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
    pub max_total_ms: u64,
    pub max_retries: u32,
}

impl Default for RetryBackoffPolicy {
    fn default() -> Self {
        Self {
            base_delay_ms: 100,
            max_delay_ms: 8_000,
            max_total_ms: 20_000,
            max_retries: 4,
        }
    }
}

impl RetryBackoffPolicy {
    pub fn delay_ms(&self, attempt: u32, jitter_seed: u64) -> Option<u64> {
        if attempt >= self.max_retries {
            return None;
        }
        let exp = self
            .base_delay_ms
            .saturating_mul(1u64.checked_shl(attempt.min(30)).unwrap_or(u64::MAX))
            .min(self.max_delay_ms);
        let hashed = splitmix64(jitter_seed ^ (attempt as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let jittered = if exp == 0 { 0 } else { hashed % (exp + 1) };
        Some(jittered.min(self.max_total_ms))
    }

    pub fn schedule_bounded(&self, jitter_seed: u64) -> Vec<u64> {
        let mut out = Vec::new();
        let mut elapsed = 0u64;
        for attempt in 0..self.max_retries {
            let Some(d) = self.delay_ms(attempt, jitter_seed) else {
                break;
            };
            let remaining = self.max_total_ms.saturating_sub(elapsed);
            if remaining == 0 {
                break;
            }
            let clamped = d.min(remaining);
            elapsed = elapsed.saturating_add(clamped);
            out.push(clamped);
        }
        out
    }
}

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CircuitState {
    Closed,
    Open { opened_at_ms: u64 },
    HalfOpen { probes_in_flight: u32 },
}

/// 3-state Provider Health Circuit Breaker FSM.
#[derive(Clone, Debug)]
pub struct ProviderCircuitBreaker {
    state: CircuitState,
    failure_threshold: u32,
    cooldown_ms: u64,
    max_half_open_probes: u32,
    recent_failures: VecDeque<u64>,
}

impl ProviderCircuitBreaker {
    pub fn new(failure_threshold: u32, cooldown_ms: u64, max_half_open_probes: u32) -> Self {
        Self {
            state: CircuitState::Closed,
            failure_threshold: failure_threshold.max(1),
            cooldown_ms: cooldown_ms.max(1),
            max_half_open_probes: max_half_open_probes.max(1),
            recent_failures: VecDeque::new(),
        }
    }

    pub fn state(&self) -> CircuitState {
        self.state
    }

    pub fn allow_request(&mut self, now_ms: u64) -> bool {
        match self.state {
            CircuitState::Closed => true,
            CircuitState::Open { opened_at_ms } => {
                if now_ms.saturating_sub(opened_at_ms) >= self.cooldown_ms {
                    self.state = CircuitState::HalfOpen {
                        probes_in_flight: 1,
                    };
                    true
                } else {
                    false
                }
            }
            CircuitState::HalfOpen { probes_in_flight } => {
                if probes_in_flight < self.max_half_open_probes {
                    self.state = CircuitState::HalfOpen {
                        probes_in_flight: probes_in_flight + 1,
                    };
                    true
                } else {
                    false
                }
            }
        }
    }

    pub fn record_success(&mut self) {
        self.recent_failures.clear();
        self.state = CircuitState::Closed;
    }

    pub fn record_failure(&mut self, now_ms: u64) {
        match self.state {
            CircuitState::HalfOpen { .. } => {
                self.state = CircuitState::Open {
                    opened_at_ms: now_ms,
                };
            }
            CircuitState::Closed => {
                self.recent_failures.push_back(now_ms);
                while self.recent_failures.len() > self.failure_threshold as usize {
                    self.recent_failures.pop_front();
                }
                if self.recent_failures.len() >= self.failure_threshold as usize {
                    self.state = CircuitState::Open {
                        opened_at_ms: now_ms,
                    };
                }
            }
            CircuitState::Open { .. } => {
                self.state = CircuitState::Open {
                    opened_at_ms: now_ms,
                };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sse_parser_streams_partial_frames_and_enforces_bound() {
        let mut parser = SseStreamParser::with_max_frame_bytes(128);
        assert!(
            parser
                .push_bytes(b"event: token\ndata: hel")
                .unwrap()
                .is_empty()
        );
        let frames = parser.push_bytes(b"lo\n\ndata: world\r\n\r\n").unwrap();
        assert_eq!(frames.len(), 2);
        assert_eq!(frames[0].event.as_deref(), Some("token"));
        assert_eq!(frames[0].data, "hello");
        assert_eq!(frames[1].data, "world");

        let err = parser.push_bytes(&[b'x'; 200]).unwrap_err();
        assert!(matches!(err, SseParseError::FrameBufferExceeded { .. }));
    }

    #[test]
    fn token_bucket_enforces_burst_and_refill_bound() {
        let mut bucket = TokenBucketLimiter::new(5.0, 2.0, 1_000);
        assert!(bucket.try_acquire(1_000, 5.0));
        assert!(!bucket.try_acquire(1_000, 1.0));
        assert!(bucket.try_acquire(1_500, 1.0));
        assert!(bucket.available_tokens(10_000) <= 5.0 + 1e-9);
    }

    #[test]
    fn lagrangian_dual_router_shifts_to_cheaper_arm_when_budget_exceeded() {
        let mut router = LagrangianDualRouter::new(0.02);
        let arms = vec![
            ProviderArmStats {
                provider_id: "fast-expensive".to_string(),
                mean_latency_ms: 50.0,
                mean_cost_usd: 0.10,
            },
            ProviderArmStats {
                provider_id: "slow-cheap".to_string(),
                mean_latency_ms: 80.0,
                mean_cost_usd: 0.01,
            },
        ];
        assert_eq!(router.select_arm(&arms), Some(0));
        for _ in 0..10 {
            router.update_dual(0.10, 600.0);
        }
        assert!(router.lambda() > 0.0);
        assert_eq!(router.select_arm(&arms), Some(1));
    }

    #[test]
    fn retry_backoff_schedule_stays_within_total_budget() {
        let policy = RetryBackoffPolicy {
            base_delay_ms: 200,
            max_delay_ms: 2_000,
            max_total_ms: 1_500,
            max_retries: 5,
        };
        let sched = policy.schedule_bounded(42);
        let sum: u64 = sched.iter().sum();
        assert!(sum <= policy.max_total_ms);
    }

    #[test]
    fn circuit_breaker_transitions_closed_open_half_open_closed() {
        let mut cb = ProviderCircuitBreaker::new(2, 500, 1);
        assert!(cb.allow_request(0));
        cb.record_failure(100);
        cb.record_failure(150);
        assert!(matches!(cb.state(), CircuitState::Open { .. }));
        assert!(!cb.allow_request(400));
        assert!(cb.allow_request(700));
        assert!(matches!(
            cb.state(),
            CircuitState::HalfOpen {
                probes_in_flight: 1
            }
        ));
        assert!(!cb.allow_request(710));
        cb.record_success();
        assert_eq!(cb.state(), CircuitState::Closed);
    }
}
