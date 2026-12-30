//! Persistent SQLite WAL store for PANOPTIKON state (`.pandora/panoptikon.db`).
//!
//! Persists:
//! - HADES LEDGER: append-only SHA-256 hash-chained scan and gate receipts
//! - MNEMOSYNE OVERRIDE: operator-pinned SHA-256 file fingerprints
//! - SISYPHUS ENGINE / OUROBOROS LOOP: cross-session recurring findings & distilled lessons
//! - GORGON ARRAY: historical score, warning, block, and latency telemetry
//! - Module policy overrides (per-workspace enable/disable; MOLOCH cannot be disabled)

use super::{ModuleId, PanoptikonReport, ReceiptRecord};
use rusqlite::{Connection, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const GENESIS_HASH: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// Recorded SHA-256 fingerprint for a workspace-relative invariant file (`MNEMOSYNE OVERRIDE`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PinnedFileRecord {
    pub rel_path: String,
    pub sha256: String,
    pub pinned_at: u64,
}

/// Detected integrity mismatch or missing file for a pinned invariant.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct PinDrift {
    pub rel_path: String,
    pub expected_sha256: String,
    pub actual_sha256: Option<String>,
    pub reason: String,
}

/// Cross-session recurring finding distilled into an actionable rule (`OUROBOROS LOOP`).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct DistilledLesson {
    pub signature: String,
    pub module_name: String,
    pub count: u32,
    pub last_seen: u64,
    pub sample_message: String,
    pub suggested_rule: String,
}

/// Historical scan telemetry sample stored for `GORGON ARRAY` trend analysis.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GorgonMetric {
    pub seq: i64,
    pub ts: u64,
    pub panoptes_score: u16,
    pub warnings: u32,
    pub blocks: u32,
    pub duration_ms: u64,
}

/// Aggregated trend summary over recent `GORGON ARRAY` telemetry samples.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct GorgonTrendSummary {
    pub sample_count: usize,
    pub latest_score: u16,
    pub avg_score: u16,
    pub min_score: u16,
    pub max_score: u16,
    pub score_delta: i32,
    pub avg_duration_ms: u64,
}

/// SQLite WAL persistence handle for PANOPTIKON state (`.pandora/panoptikon.db`).
pub struct PanoptikonStore {
    conn: Connection,
    path: PathBuf,
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    pandora_types::encode_hex_lower(&h.finalize())
}

fn normalize_rel_path(rel_path: &str) -> Result<String, String> {
    let trimmed = rel_path.trim().replace('\\', "/");
    let bytes = trimmed.as_bytes();
    let has_drive_prefix = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':';
    let has_unc_prefix = trimmed.starts_with("//");
    let p = Path::new(&trimmed);
    if trimmed.is_empty()
        || has_drive_prefix
        || has_unc_prefix
        || p.is_absolute()
        || p.components().any(|c| {
            matches!(
                c,
                Component::Prefix(_) | Component::RootDir | Component::ParentDir
            )
        })
    {
        return Err(format!(
            "pinned path '{rel_path}' must be workspace-relative without '..'"
        ));
    }
    Ok(trimmed)
}

fn resolve_contained_file(workspace_root: &Path, rel_path: &str) -> Result<PathBuf, String> {
    let clean = normalize_rel_path(rel_path)?;
    let canonical_root = fs::canonicalize(workspace_root)
        .map_err(|e| format!("failed to canonicalize workspace root: {e}"))?;
    let candidate = workspace_root.join(&clean);
    let meta = fs::symlink_metadata(&candidate)
        .map_err(|e| format!("failed to inspect '{}': {e}", candidate.display()))?;
    if meta.file_type().is_symlink() {
        return Err(format!("refusing to follow symlink at '{clean}'"));
    }
    let canonical = fs::canonicalize(&candidate)
        .map_err(|e| format!("failed to canonicalize '{clean}': {e}"))?;
    if !canonical.starts_with(&canonical_root) {
        return Err(format!("path '{clean}' escapes workspace root"));
    }
    Ok(canonical)
}

impl PanoptikonStore {
    /// Default database location inside a workspace: `<workspace>/.pandora/panoptikon.db`.
    pub fn default_db_path(workspace_root: &Path) -> PathBuf {
        workspace_root.join(".pandora").join("panoptikon.db")
    }

    /// Opens or initializes `<workspace>/.pandora/panoptikon.db`.
    pub fn open(workspace_root: &Path) -> Result<Self, String> {
        let path = Self::default_db_path(workspace_root);
        Self::open_at(&path)
    }

    /// Opens or initializes a PANOPTIKON SQLite WAL database at an explicit path.
    pub fn open_at(db_path: &Path) -> Result<Self, String> {
        if let Some(parent) = db_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                format!(
                    "failed to create panoptikon store directory '{}': {e}",
                    parent.display()
                )
            })?;
        }
        let conn = Connection::open(db_path)
            .map_err(|e| format!("failed to open panoptikon db '{}': {e}", db_path.display()))?;
        crate::configure_sqlite_wal(&conn, Duration::from_secs(5), true)
            .map_err(|e| format!("failed to configure SQLite WAL: {e}"))?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(db_path, fs::Permissions::from_mode(0o600));
        }

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS hades_ledger (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                id TEXT NOT NULL,
                ts INTEGER NOT NULL,
                prev_hash TEXT NOT NULL,
                payload TEXT NOT NULL,
                hash TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS mnemosyne_pins (
                rel_path TEXT PRIMARY KEY,
                sha256 TEXT NOT NULL,
                pinned_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS sisyphus_friction (
                signature TEXT PRIMARY KEY,
                module_name TEXT NOT NULL,
                count INTEGER NOT NULL,
                last_seen INTEGER NOT NULL,
                sample_message TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS gorgon_metrics (
                seq INTEGER PRIMARY KEY AUTOINCREMENT,
                ts INTEGER NOT NULL,
                panoptes_score INTEGER NOT NULL,
                warnings INTEGER NOT NULL,
                blocks INTEGER NOT NULL,
                duration_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS module_policies (
                module_slug TEXT PRIMARY KEY,
                enabled INTEGER NOT NULL
            );",
        )
        .map_err(|e| format!("failed to initialize panoptikon schema: {e}"))?;

        Ok(Self {
            conn,
            path: db_path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn with_immediate_tx<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, String>,
    ) -> Result<T, String> {
        self.conn
            .execute_batch("BEGIN IMMEDIATE;")
            .map_err(|e| format!("failed to begin panoptikon transaction: {e}"))?;
        match f(&self.conn) {
            Ok(val) => {
                self.conn
                    .execute_batch("COMMIT;")
                    .map_err(|e| format!("failed to commit panoptikon transaction: {e}"))?;
                Ok(val)
            }
            Err(err) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(err)
            }
        }
    }

    fn append_ledger_entry_tx(
        conn: &Connection,
        event_id: &str,
        payload: &str,
    ) -> Result<ReceiptRecord, String> {
        let prev_hash: String = conn
            .query_row(
                "SELECT hash FROM hades_ledger ORDER BY seq DESC LIMIT 1",
                [],
                |row| row.get(0),
            )
            .unwrap_or_else(|_| GENESIS_HASH.to_owned());

        let hash = ReceiptRecord::compute_hash(&prev_hash, payload);
        let ts = unix_now() as i64;
        conn.execute(
            "INSERT INTO hades_ledger (id, ts, prev_hash, payload, hash) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![event_id, ts, prev_hash, payload, hash],
        )
        .map_err(|e| format!("failed to append hades ledger entry: {e}"))?;

        Ok(ReceiptRecord {
            id: event_id.to_owned(),
            prev_hash,
            payload: payload.to_owned(),
            hash,
        })
    }

    /// Appends a hash-chained receipt into `hades_ledger`.
    pub fn append_ledger_entry(
        &self,
        event_id: &str,
        payload: &str,
    ) -> Result<ReceiptRecord, String> {
        self.with_immediate_tx(|conn| Self::append_ledger_entry_tx(conn, event_id, payload))
    }

    /// Returns up to `limit` most recent ledger entries in chronological order.
    pub fn list_ledger(&self, limit: usize) -> Result<Vec<ReceiptRecord>, String> {
        let cap = limit.clamp(1, 500) as i64;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, prev_hash, payload, hash FROM (
                    SELECT seq, id, prev_hash, payload, hash
                    FROM hades_ledger
                    ORDER BY seq DESC
                    LIMIT ?1
                ) ORDER BY seq ASC",
            )
            .map_err(|e| format!("failed to prepare hades_ledger query: {e}"))?;
        let rows = stmt
            .query_map(params![cap], |row| {
                Ok(ReceiptRecord {
                    id: row.get(0)?,
                    prev_hash: row.get(1)?,
                    payload: row.get(2)?,
                    hash: row.get(3)?,
                })
            })
            .map_err(|e| format!("failed to read hades_ledger: {e}"))?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(|e| format!("failed to decode hades_ledger row: {e}"))?);
        }
        Ok(out)
    }

    /// Verifies the entire `hades_ledger` hash chain from genesis.
    pub fn verify_ledger_chain(&self) -> Result<(usize, Vec<String>), String> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, prev_hash, payload, hash FROM hades_ledger ORDER BY seq ASC")
            .map_err(|e| format!("failed to query hades_ledger for verification: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(ReceiptRecord {
                    id: row.get(0)?,
                    prev_hash: row.get(1)?,
                    payload: row.get(2)?,
                    hash: row.get(3)?,
                })
            })
            .map_err(|e| format!("failed to iterate hades_ledger: {e}"))?;

        let mut expected_prev = GENESIS_HASH.to_owned();
        let mut count = 0usize;
        let mut errors = Vec::new();
        for row in rows {
            let rec = row.map_err(|e| format!("ledger row decode error: {e}"))?;
            count += 1;
            if rec.prev_hash != expected_prev {
                errors.push(format!(
                    "entry '{}' prev_hash mismatch (broken chain link)",
                    rec.id
                ));
            }
            let recomputed = ReceiptRecord::compute_hash(&rec.prev_hash, &rec.payload);
            if recomputed != rec.hash {
                errors.push(format!(
                    "entry '{}' digest mismatch (tampered payload)",
                    rec.id
                ));
            }
            expected_prev = rec.hash;
        }
        Ok((count, errors))
    }

    /// Pins the current SHA-256 hash of a workspace-relative invariant file (`MNEMOSYNE OVERRIDE`).
    pub fn pin_file(
        &self,
        workspace_root: &Path,
        rel_path: &str,
    ) -> Result<PinnedFileRecord, String> {
        let clean = normalize_rel_path(rel_path)?;
        let full = resolve_contained_file(workspace_root, &clean)?;
        let bytes = fs::read(&full)
            .map_err(|e| format!("failed to read '{}' for pinning: {e}", full.display()))?;
        let digest = sha256_hex(&bytes);
        let now = unix_now();
        self.conn
            .execute(
                "INSERT INTO mnemosyne_pins (rel_path, sha256, pinned_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(rel_path) DO UPDATE SET sha256 = excluded.sha256, pinned_at = excluded.pinned_at",
                params![clean, digest, now as i64],
            )
            .map_err(|e| format!("failed to save mnemosyne pin: {e}"))?;
        Ok(PinnedFileRecord {
            rel_path: clean,
            sha256: digest,
            pinned_at: now,
        })
    }

    /// Lists all pinned invariant files.
    pub fn list_pins(&self) -> Result<Vec<PinnedFileRecord>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT rel_path, sha256, pinned_at FROM mnemosyne_pins ORDER BY rel_path ASC")
            .map_err(|e| format!("failed to prepare pins query: {e}"))?;
        let rows = stmt
            .query_map([], |row| {
                Ok(PinnedFileRecord {
                    rel_path: row.get(0)?,
                    sha256: row.get(1)?,
                    pinned_at: row.get::<_, i64>(2)? as u64,
                })
            })
            .map_err(|e| format!("failed to read mnemosyne_pins: {e}"))?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r.map_err(|e| format!("pin decode error: {e}"))?);
        }
        Ok(out)
    }

    /// Checks every pinned file on disk against its stored SHA-256 fingerprint.
    pub fn verify_pins(&self, workspace_root: &Path) -> Result<Vec<PinDrift>, String> {
        let pins = self.list_pins()?;
        let mut drifts = Vec::new();
        for pin in pins {
            match resolve_contained_file(workspace_root, &pin.rel_path)
                .and_then(|full| fs::read(&full).map_err(|e| e.to_string()))
            {
                Ok(bytes) => {
                    let actual = sha256_hex(&bytes);
                    if actual != pin.sha256 {
                        drifts.push(PinDrift {
                            rel_path: pin.rel_path,
                            expected_sha256: pin.sha256,
                            actual_sha256: Some(actual),
                            reason: "pinned invariant file hash changed without re-pinning"
                                .to_owned(),
                        });
                    }
                }
                Err(_) => {
                    drifts.push(PinDrift {
                        rel_path: pin.rel_path,
                        expected_sha256: pin.sha256,
                        actual_sha256: None,
                        reason: "pinned invariant file was deleted or is unreadable".to_owned(),
                    });
                }
            }
        }
        Ok(drifts)
    }

    /// Records a scan report into `hades_ledger`, `sisyphus_friction`, and `gorgon_metrics`.
    pub fn record_scan_report(
        &self,
        report: &PanoptikonReport,
        duration_ms: u64,
    ) -> Result<ReceiptRecord, String> {
        let now = unix_now();
        let event_id = format!("scan-{now}-{}", report.panoptes_score);
        let payload = format!(
            "status={:?}|score={}|passed={}|warned={}|blocked={}|suppressed={}|ms={}",
            report.overall_status,
            report.panoptes_score,
            report.passed,
            report.warned,
            report.blocked,
            report.suppressed_count,
            duration_ms
        );
        self.with_immediate_tx(|conn| {
            let receipt = Self::append_ledger_entry_tx(conn, &event_id, &payload)?;

            conn.execute(
                "INSERT INTO gorgon_metrics (ts, panoptes_score, warnings, blocks, duration_ms)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    now as i64,
                    report.panoptes_score as i64,
                    report.warned as i64,
                    report.blocked as i64,
                    duration_ms as i64,
                ],
            )
            .map_err(|e| format!("failed to insert gorgon_metrics: {e}"))?;

            for v in &report.verdicts {
                for f in &v.findings {
                    let sig = format!("{}:{}", v.name, f.code);
                    conn.execute(
                        "INSERT INTO sisyphus_friction (signature, module_name, count, last_seen, sample_message)
                         VALUES (?1, ?2, 1, ?3, ?4)
                         ON CONFLICT(signature) DO UPDATE SET
                           count = sisyphus_friction.count + 1,
                           last_seen = excluded.last_seen,
                           sample_message = excluded.sample_message",
                        params![sig, v.name, now as i64, f.message],
                    )
                    .map_err(|e| format!("failed to upsert sisyphus_friction: {e}"))?;
                }
            }
            Ok(receipt)
        })
    }

    /// Returns recurring findings (`count >= min_count`) distilled into candidate rules (`OUROBOROS LOOP`).
    pub fn distilled_lessons(&self, min_count: u32) -> Result<Vec<DistilledLesson>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT signature, module_name, count, last_seen, sample_message
                 FROM sisyphus_friction
                 WHERE count >= ?1
                 ORDER BY count DESC, last_seen DESC
                 LIMIT 50",
            )
            .map_err(|e| format!("failed to query distilled lessons: {e}"))?;
        let rows = stmt
            .query_map(params![min_count as i64], |row| {
                let signature: String = row.get(0)?;
                let module_name: String = row.get(1)?;
                let count = row.get::<_, i64>(2)? as u32;
                let last_seen = row.get::<_, i64>(3)? as u64;
                let sample_message: String = row.get(4)?;
                let suggested_rule = format!(
                    "Prevent recurring '{}' violation ({}x): add pre-commit check or AGENTS.md guidance addressing '{}'",
                    signature, count, sample_message
                );
                Ok(DistilledLesson {
                    signature,
                    module_name,
                    count,
                    last_seen,
                    sample_message,
                    suggested_rule,
                })
            })
            .map_err(|e| format!("failed to read distilled lessons: {e}"))?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(|e| format!("lesson decode error: {e}"))?);
        }
        Ok(out)
    }

    /// Returns recent scan telemetry metrics for `GORGON ARRAY`.
    pub fn recent_metrics(&self, limit: usize) -> Result<Vec<GorgonMetric>, String> {
        let cap = limit.clamp(1, 200) as i64;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT seq, ts, panoptes_score, warnings, blocks, duration_ms
                 FROM gorgon_metrics
                 ORDER BY seq DESC
                 LIMIT ?1",
            )
            .map_err(|e| format!("failed to query gorgon_metrics: {e}"))?;
        let rows = stmt
            .query_map(params![cap], |row| {
                Ok(GorgonMetric {
                    seq: row.get(0)?,
                    ts: row.get::<_, i64>(1)? as u64,
                    panoptes_score: row.get::<_, i64>(2)? as u16,
                    warnings: row.get::<_, i64>(3)? as u32,
                    blocks: row.get::<_, i64>(4)? as u32,
                    duration_ms: row.get::<_, i64>(5)? as u64,
                })
            })
            .map_err(|e| format!("failed to map gorgon_metrics: {e}"))?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(|e| format!("metric decode error: {e}"))?);
        }
        Ok(out)
    }

    /// Computes an aggregated trend summary over up to `limit` recent `GORGON ARRAY` metrics.
    pub fn gorgon_trend_summary(&self, limit: usize) -> Result<GorgonTrendSummary, String> {
        let metrics = self.recent_metrics(limit)?;
        if metrics.is_empty() {
            return Ok(GorgonTrendSummary {
                sample_count: 0,
                latest_score: 0,
                avg_score: 0,
                min_score: 0,
                max_score: 0,
                score_delta: 0,
                avg_duration_ms: 0,
            });
        }
        let sample_count = metrics.len();
        let latest_score = metrics[0].panoptes_score;
        let oldest_score = metrics[sample_count - 1].panoptes_score;
        let mut sum_score: u64 = 0;
        let mut sum_dur: u64 = 0;
        let mut min_score = u16::MAX;
        let mut max_score = 0_u16;
        for m in &metrics {
            sum_score += u64::from(m.panoptes_score);
            sum_dur += m.duration_ms;
            if m.panoptes_score < min_score {
                min_score = m.panoptes_score;
            }
            if m.panoptes_score > max_score {
                max_score = m.panoptes_score;
            }
        }
        Ok(GorgonTrendSummary {
            sample_count,
            latest_score,
            avg_score: (sum_score / sample_count as u64) as u16,
            min_score,
            max_score,
            score_delta: i32::from(latest_score) - i32::from(oldest_score),
            avg_duration_ms: sum_dur / sample_count as u64,
        })
    }

    /// Enables or disables a module in workspace policy (`MOLOCH` #31 cannot be disabled).
    pub fn set_module_enabled(&self, id: ModuleId, enabled: bool) -> Result<(), String> {
        if id == ModuleId::Moloch && !enabled {
            return Err(
                "MOLOCH (#31 Apex Crown) cannot be disabled by workspace policy".to_owned(),
            );
        }
        self.conn
            .execute(
                "INSERT INTO module_policies (module_slug, enabled)
                 VALUES (?1, ?2)
                 ON CONFLICT(module_slug) DO UPDATE SET enabled = excluded.enabled",
                params![id.slug(), if enabled { 1_i64 } else { 0_i64 }],
            )
            .map_err(|e| format!("failed to save module policy: {e}"))?;
        Ok(())
    }

    /// Returns the set of operator-disabled modules (never includes `ModuleId::Moloch`).
    pub fn disabled_modules(&self) -> Result<BTreeSet<ModuleId>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT module_slug FROM module_policies WHERE enabled = 0")
            .map_err(|e| format!("failed to query module_policies: {e}"))?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(0))
            .map_err(|e| format!("failed to read module_policies: {e}"))?;
        let mut out = BTreeSet::new();
        for r in rows {
            let slug = r.map_err(|e| format!("policy decode error: {e}"))?;
            if let Some(id) = ModuleId::parse(&slug)
                && id != ModuleId::Moloch
            {
                out.insert(id);
            }
        }
        Ok(out)
    }

    /// Returns the number of currently pinned invariant files (`MNEMOSYNE OVERRIDE`).
    pub fn pinned_count(&self) -> Result<usize, String> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM pinned_files", [], |row| row.get(0))
            .map_err(|e| format!("failed to count pinned_files: {e}"))?;
        Ok(count.max(0) as usize)
    }
}
