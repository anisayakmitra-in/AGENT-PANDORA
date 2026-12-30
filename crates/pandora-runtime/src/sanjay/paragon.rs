//! Engine 7 — PARAGON (Module 28) Sovereign Fallback Brain & PAFM Cascade Protocol:
//! - Activates PAFM automatically when >= 40% of SANJAY modules are impaired/offline
//! - Computes deterministic priority recovery order:
//!   1. Anubis Ledger → 2. NARAD → 3. Aegis → 4. CHANAKYA → 5. ZACH → remaining by dependency priority
//! - Enforces PAFM Hard Rule: T3 is suspended during cascade failure
//! - Provides TTL tool-result caching so duplicate module queries are not repeated within TTL.

use super::{ALL_SANJAY_MODULES, AutonomyTier, ModuleHealth, SanjayModuleId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Cascade failure threshold (40% impaired modules triggers PAFM).
pub const PAFM_CASCADE_THRESHOLD: f32 = 0.40;

/// Maximum entries retained in PARAGON's TTL tool-result cache to bound memory on long-horizon runs.
pub const MAX_PARAGON_TOOL_CACHE_ENTRIES: usize = 256;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PafmStatus {
    pub active: bool,
    pub impaired_count: usize,
    pub total_modules: usize,
    pub impaired_ratio: f32,
    pub t3_suspended: bool,
    pub recovery_queue: Vec<SanjayModuleId>,
    pub evaluated_unix: u64,
}

#[derive(Clone, Debug)]
struct CachedToolResult {
    value: String,
    expires_at_unix: u64,
}

/// Consolidated PARAGON sovereign orchestrator & PAFM engine.
#[derive(Clone, Debug)]
pub struct ParagonEngine {
    pafm_active: bool,
    tool_cache_ttl_secs: u64,
    tool_cache: BTreeMap<String, CachedToolResult>,
    cache_hits: u64,
    cache_misses: u64,
    last_status: Option<PafmStatus>,
}

impl Default for ParagonEngine {
    fn default() -> Self {
        Self {
            pafm_active: false,
            tool_cache_ttl_secs: 30,
            tool_cache: BTreeMap::new(),
            cache_hits: 0,
            cache_misses: 0,
            last_status: None,
        }
    }
}

impl ParagonEngine {
    pub const fn is_pafm_active(&self) -> bool {
        self.pafm_active
    }

    pub fn last_status(&self) -> Option<&PafmStatus> {
        self.last_status.as_ref()
    }

    pub const fn has_last_status(&self) -> bool {
        self.last_status.is_some()
    }

    /// Evaluates B.O.P. module health snapshot and engages/releases PAFM at the 40% threshold.
    /// Produces a deterministic recovery queue ordered by PAFM priority:
    /// `Anubis Ledger (1) -> NARAD (2) -> Aegis (3) -> CHANAKYA (4) -> ZACH (5) -> rest`.
    pub fn evaluate_cascade(
        &mut self,
        health: &BTreeMap<SanjayModuleId, ModuleHealth>,
        now_unix: u64,
    ) -> PafmStatus {
        let total = health.len().max(ALL_SANJAY_MODULES.len());
        let mut impaired: Vec<(u8, u8, SanjayModuleId)> = Vec::new();
        for (&id, &status) in health {
            if status.is_impaired() {
                let spec = id.spec();
                impaired.push((spec.recovery_priority, spec.number, id));
            }
        }
        impaired.sort_unstable();

        let impaired_count = impaired.len();
        let ratio = impaired_count as f32 / total as f32;
        let active = ratio >= PAFM_CASCADE_THRESHOLD;
        self.pafm_active = active;

        let recovery_queue = impaired.into_iter().map(|(_, _, id)| id).collect();
        let status = PafmStatus {
            active,
            impaired_count,
            total_modules: total,
            impaired_ratio: ratio,
            t3_suspended: active,
            recovery_queue,
            evaluated_unix: now_unix,
        };
        self.last_status = Some(status.clone());
        status
    }

    /// Checks whether PARAGON is permitted to execute an action of `tier` right now.
    /// PAFM Hard Rule: T3 is NEVER executed by PARAGON alone.
    pub const fn can_paragon_execute(&self, tier: AutonomyTier) -> bool {
        match tier {
            AutonomyTier::T1Autonomous => true,
            AutonomyTier::T2Timeout => true,
            AutonomyTier::T3HumanOnly => false,
        }
    }

    /// TTL-bounded tool-result cache avoiding duplicate bus/module queries within TTL.
    pub fn cached_tool_call<F>(&mut self, cache_key: &str, now_unix: u64, compute: F) -> String
    where
        F: FnOnce() -> String,
    {
        if let Some(entry) = self.tool_cache.get(cache_key)
            && now_unix <= entry.expires_at_unix
        {
            self.cache_hits += 1;
            return entry.value.clone();
        }
        self.cache_misses += 1;
        let value = compute();
        if self.tool_cache.len() >= MAX_PARAGON_TOOL_CACHE_ENTRIES {
            self.prune_expired_cache(now_unix);
            if self.tool_cache.len() >= MAX_PARAGON_TOOL_CACHE_ENTRIES {
                let _ = self.tool_cache.pop_first();
            }
        }
        self.tool_cache.insert(
            cache_key.to_owned(),
            CachedToolResult {
                value: value.clone(),
                expires_at_unix: now_unix.saturating_add(self.tool_cache_ttl_secs),
            },
        );
        value
    }

    /// Removes expired entries from PARAGON's TTL tool cache and returns the number evicted.
    pub fn prune_expired_cache(&mut self, now_unix: u64) -> usize {
        let before = self.tool_cache.len();
        self.tool_cache
            .retain(|_, entry| now_unix <= entry.expires_at_unix);
        before.saturating_sub(self.tool_cache.len())
    }

    pub fn cache_len(&self) -> usize {
        self.tool_cache.len()
    }

    pub fn is_cache_empty(&self) -> bool {
        self.tool_cache.is_empty()
    }

    pub const fn cache_stats(&self) -> (u64, u64) {
        (self.cache_hits, self.cache_misses)
    }

    /// Returns the cache hit ratio in `[0.0, 1.0]`.
    pub fn cache_hit_rate(&self) -> f64 {
        let total = self.cache_hits.saturating_add(self.cache_misses);
        if total == 0 {
            return 0.0;
        }
        self.cache_hits as f64 / total as f64
    }

    /// Returns total cache lookups (`hits + misses`).
    pub const fn total_cache_lookups(&self) -> u64 {
        self.cache_hits.saturating_add(self.cache_misses)
    }

    /// Returns the cache miss ratio in `[0.0, 1.0]`.
    pub fn cache_miss_rate(&self) -> f64 {
        if self.total_cache_lookups() == 0 {
            return 0.0;
        }
        1.0 - self.cache_hit_rate()
    }
}
