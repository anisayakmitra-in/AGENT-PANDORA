//! Atomic multi-file patch transaction engine with SHA-256 optimistic
//! concurrency checks, deterministic unified diff preview, and checkpointed
//! rollback journals stored under `.pandora/tx/`.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_TX_FILE_BYTES: usize = 2 * 1024 * 1024;
const TX_DIR_REL: &str = ".pandora/tx";

/// A single file mutation inside a [`PatchTransaction`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PatchOp {
    Create {
        rel_path: String,
        content: String,
    },
    Modify {
        rel_path: String,
        /// Optional SHA-256 hex digest of the expected pre-image.
        /// When provided, `apply` fails closed if the file changed on disk.
        #[serde(default)]
        expected_pre_sha256: Option<String>,
        content: String,
    },
    Delete {
        rel_path: String,
        #[serde(default)]
        expected_pre_sha256: Option<String>,
    },
}

impl PatchOp {
    pub fn rel_path(&self) -> &str {
        match self {
            Self::Create { rel_path, .. }
            | Self::Modify { rel_path, .. }
            | Self::Delete { rel_path, .. } => rel_path,
        }
    }

    pub fn kind_name(&self) -> &'static str {
        match self {
            Self::Create { .. } => "create",
            Self::Modify { .. } => "modify",
            Self::Delete { .. } => "delete",
        }
    }

    pub const fn is_create(&self) -> bool {
        matches!(self, Self::Create { .. })
    }

    pub const fn is_modify(&self) -> bool {
        matches!(self, Self::Modify { .. })
    }

    pub const fn is_delete(&self) -> bool {
        matches!(self, Self::Delete { .. })
    }
}

/// A batch of file edits applied atomically as one rollbackable unit.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchTransaction {
    pub tx_id: String,
    pub description: String,
    pub ops: Vec<PatchOp>,
}

impl PatchTransaction {
    pub fn op_count(&self) -> usize {
        self.ops.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }
}

/// Journal entry storing pre-image metadata required for exact rollback.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchFileJournalEntry {
    pub rel_path: String,
    pub op_kind: String,
    pub existed_before: bool,
    pub pre_sha256: Option<String>,
    pub post_sha256: Option<String>,
    pub pre_image: Option<String>,
}

impl PatchFileJournalEntry {
    pub const fn was_created(&self) -> bool {
        !self.existed_before
    }

    pub const fn was_deleted(&self) -> bool {
        self.existed_before && self.post_sha256.is_none()
    }

    pub const fn was_modified(&self) -> bool {
        self.existed_before && self.post_sha256.is_some()
    }
}

/// Persisted transaction receipt stored in `.pandora/tx/<tx_id>.json`.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchTxReceipt {
    pub tx_id: String,
    pub description: String,
    pub created_at_ms: u64,
    pub status: String,
    pub files_changed: Vec<String>,
    pub unified_diff: String,
    pub entries: Vec<PatchFileJournalEntry>,
}

impl PatchTxReceipt {
    /// Returns `true` when this transaction is currently in `"applied"` state.
    pub fn is_applied(&self) -> bool {
        self.status == "applied"
    }

    pub fn is_rolled_back(&self) -> bool {
        self.status == "rolled_back"
    }

    pub fn file_count(&self) -> usize {
        self.files_changed.len()
    }

    pub fn has_diff(&self) -> bool {
        !self.unified_diff.trim().is_empty()
    }

    pub fn is_empty(&self) -> bool {
        self.files_changed.is_empty()
    }
}

/// Lightweight summary returned by [`PatchTxEngine::list`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchTxSummary {
    pub tx_id: String,
    pub description: String,
    pub created_at_ms: u64,
    pub status: String,
    pub files_changed: Vec<String>,
    pub op_count: usize,
}

impl PatchTxSummary {
    /// Returns `true` when this transaction is currently in `"applied"` state.
    pub fn is_applied(&self) -> bool {
        self.status == "applied"
    }

    pub fn is_rolled_back(&self) -> bool {
        self.status == "rolled_back"
    }

    pub fn file_count(&self) -> usize {
        self.files_changed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files_changed.is_empty()
    }
}

/// Dry-run preview produced by [`PatchTxEngine::preview`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PatchPreview {
    pub tx_id: String,
    pub description: String,
    pub files_changed: Vec<String>,
    pub unified_diff: String,
}

impl PatchPreview {
    pub fn file_count(&self) -> usize {
        self.files_changed.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files_changed.is_empty()
    }
}

/// Manages validation, atomic application, journaling, and rollback of
/// workspace patch transactions.
#[derive(Clone, Debug)]
pub struct PatchTxEngine {
    root: PathBuf,
}

impl PatchTxEngine {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn tx_dir(&self) -> PathBuf {
        self.root.join(TX_DIR_REL)
    }

    /// Generate a collision-resistant sortable transaction ID.
    pub fn next_tx_id(prefix: &str) -> String {
        let ms = now_unix_ms();
        let pid = std::process::id();
        let clean_prefix: String = prefix
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .take(16)
            .collect();
        let tag = if clean_prefix.is_empty() {
            "tx"
        } else {
            &clean_prefix
        };
        format!("{tag}-{ms}-{pid:x}")
    }

    /// Validate a transaction and build a deterministic unified diff without
    /// modifying any file on disk.
    pub fn preview(&self, tx: &PatchTransaction) -> Result<PatchPreview, String> {
        let (prepared, diff) = self.prepare(tx)?;
        let files_changed = prepared.into_iter().map(|p| p.entry.rel_path).collect();
        Ok(PatchPreview {
            tx_id: tx.tx_id.clone(),
            description: tx.description.clone(),
            files_changed,
            unified_diff: diff,
        })
    }

    /// Validate, apply atomically, and persist a rollback journal under
    /// `.pandora/tx/<tx_id>.json`. If any write fails mid-flight, every file
    /// already touched in this transaction is immediately restored.
    pub fn apply(&self, tx: &PatchTransaction) -> Result<PatchTxReceipt, String> {
        let (prepared, unified_diff) = self.prepare(tx)?;
        let tx_dir = self.tx_dir();
        fs::create_dir_all(&tx_dir)
            .map_err(|e| format!("failed to create tx journal directory: {e}"))?;

        let receipt_path = self.receipt_path(&tx.tx_id)?;
        if receipt_path.exists() {
            return Err(format!("transaction id '{}' already exists", tx.tx_id));
        }

        let mut applied: Vec<PreparedOp> = Vec::with_capacity(prepared.len());
        for item in prepared {
            if let Err(err) = apply_single(&item) {
                for done in applied.iter().rev() {
                    let _ = restore_single(done);
                }
                return Err(format!(
                    "atomic apply failed on '{}' (rolled back {} file(s)): {err}",
                    item.entry.rel_path,
                    applied.len()
                ));
            }
            applied.push(item);
        }

        let files_changed: Vec<String> = applied.iter().map(|p| p.entry.rel_path.clone()).collect();
        let entries: Vec<PatchFileJournalEntry> = applied.into_iter().map(|p| p.entry).collect();
        let receipt = PatchTxReceipt {
            tx_id: tx.tx_id.clone(),
            description: tx.description.clone(),
            created_at_ms: now_unix_ms(),
            status: "applied".to_string(),
            files_changed,
            unified_diff,
            entries,
        };
        write_json_atomic(&receipt_path, &receipt)?;
        Ok(receipt)
    }

    /// Roll back a previously applied transaction using its persisted pre-images.
    pub fn rollback(&self, tx_id: &str) -> Result<PatchTxReceipt, String> {
        let receipt_path = self.receipt_path(tx_id)?;
        let mut receipt = self.inspect(tx_id)?;
        if receipt.status == "rolled_back" {
            return Err(format!("transaction '{tx_id}' is already rolled back"));
        }

        let canonical_root =
            fs::canonicalize(&self.root).map_err(|e| format!("workspace root invalid: {e}"))?;

        for entry in receipt.entries.iter().rev() {
            let target = resolve_tx_target(&canonical_root, &entry.rel_path)?;
            if entry.existed_before {
                let pre = entry.pre_image.as_deref().ok_or_else(|| {
                    format!("missing pre-image for '{}' in tx '{tx_id}'", entry.rel_path)
                })?;
                write_file_atomic(&target, pre.as_bytes())?;
            } else if target.exists() {
                fs::remove_file(&target)
                    .map_err(|e| format!("failed to remove '{}': {e}", entry.rel_path))?;
            }
        }

        receipt.status = "rolled_back".to_string();
        write_json_atomic(&receipt_path, &receipt)?;
        Ok(receipt)
    }

    /// Verifies whether all files touched by `tx_id` still match their recorded post-images,
    /// returning a list of `rel_path`s that diverged on disk since the transaction was applied.
    pub fn verify_rollback_readiness(&self, tx_id: &str) -> Result<Vec<String>, String> {
        let receipt = self.inspect(tx_id)?;
        if receipt.status == "rolled_back" {
            return Err(format!("transaction '{tx_id}' is already rolled back"));
        }
        let canonical_root =
            fs::canonicalize(&self.root).map_err(|e| format!("workspace root invalid: {e}"))?;
        let mut conflicts = Vec::new();
        for entry in &receipt.entries {
            let target = resolve_tx_target(&canonical_root, &entry.rel_path)?;
            match (&entry.post_sha256, target.exists()) {
                (Some(expected_sha), true) => {
                    let bytes = fs::read(&target).map_err(|e| {
                        format!(
                            "failed to read '{}' for readiness check: {e}",
                            entry.rel_path
                        )
                    })?;
                    if sha256_hex(&bytes) != *expected_sha {
                        conflicts.push(entry.rel_path.clone());
                    }
                }
                (Some(_), false) => conflicts.push(entry.rel_path.clone()),
                (None, true) => conflicts.push(entry.rel_path.clone()),
                (None, false) => {}
            }
        }
        Ok(conflicts)
    }

    /// List all persisted patch transactions, newest first.
    pub fn list(&self) -> Result<Vec<PatchTxSummary>, String> {
        let tx_dir = self.tx_dir();
        if !tx_dir.exists() {
            return Ok(Vec::new());
        }
        let mut items = Vec::new();
        for dir_entry in fs::read_dir(&tx_dir).map_err(|e| format!("failed to read tx dir: {e}"))? {
            let dir_entry = dir_entry.map_err(|e| format!("failed to read tx entry: {e}"))?;
            let path = dir_entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(receipt) = serde_json::from_str::<PatchTxReceipt>(&raw) else {
                continue;
            };
            items.push(PatchTxSummary {
                tx_id: receipt.tx_id,
                description: receipt.description,
                created_at_ms: receipt.created_at_ms,
                status: receipt.status,
                op_count: receipt.entries.len(),
                files_changed: receipt.files_changed,
            });
        }
        items.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.tx_id.cmp(&a.tx_id))
        });
        Ok(items)
    }

    /// Record a checkpoint journal for a single file write that was already
    /// committed atomically by an external executor (such as
    /// FilesystemExecutor::write_patch_checkpointed).
    pub fn record_single_file_edit(
        &self,
        prefix: &str,
        description: String,
        rel_path: &str,
        pre_image: Option<String>,
        post_content: &str,
    ) -> Result<PatchTxReceipt, String> {
        let norm_rel = normalize_rel_path(rel_path)?;
        let tx_id = Self::next_tx_id(prefix);
        let tx_dir = self.tx_dir();
        fs::create_dir_all(&tx_dir)
            .map_err(|e| format!("failed to create tx journal directory: {e}"))?;
        let existed_before = pre_image.is_some();
        let pre_sha256 = pre_image.as_deref().map(|s| sha256_hex(s.as_bytes()));
        let post_sha256 = Some(sha256_hex(post_content.as_bytes()));
        let unified_diff = format_unified_diff(&norm_rel, pre_image.as_deref(), Some(post_content));
        let receipt = PatchTxReceipt {
            tx_id: tx_id.clone(),
            description,
            created_at_ms: now_unix_ms(),
            status: "applied".to_string(),
            files_changed: vec![norm_rel.clone()],
            unified_diff,
            entries: vec![PatchFileJournalEntry {
                rel_path: norm_rel,
                op_kind: if existed_before { "modify" } else { "create" }.to_string(),
                existed_before,
                pre_sha256,
                post_sha256,
                pre_image,
            }],
        };
        write_json_atomic(&self.receipt_path(&tx_id)?, &receipt)?;
        Ok(receipt)
    }

    /// Load a single transaction receipt by ID.
    pub fn inspect(&self, tx_id: &str) -> Result<PatchTxReceipt, String> {
        let path = self.receipt_path(tx_id)?;
        let raw = fs::read_to_string(&path)
            .map_err(|e| format!("transaction '{tx_id}' not found: {e}"))?;
        serde_json::from_str(&raw).map_err(|e| format!("invalid receipt JSON for '{tx_id}': {e}"))
    }

    fn receipt_path(&self, tx_id: &str) -> Result<PathBuf, String> {
        validate_tx_id(tx_id)?;
        Ok(self.tx_dir().join(format!("{tx_id}.json")))
    }

    fn prepare(&self, tx: &PatchTransaction) -> Result<(Vec<PreparedOp>, String), String> {
        validate_tx_id(&tx.tx_id)?;
        if tx.ops.is_empty() {
            return Err("patch transaction has no operations".to_string());
        }
        let canonical_root =
            fs::canonicalize(&self.root).map_err(|e| format!("workspace root invalid: {e}"))?;

        let mut seen = BTreeSet::new();
        let mut prepared = Vec::with_capacity(tx.ops.len());
        let mut diff_buf = String::new();

        for op in &tx.ops {
            let norm_rel = normalize_rel_path(op.rel_path())?;
            if !seen.insert(norm_rel.clone()) {
                return Err(format!(
                    "duplicate target path '{norm_rel}' in transaction '{}'",
                    tx.tx_id
                ));
            }
            let target = resolve_tx_target(&canonical_root, &norm_rel)?;

            match op {
                PatchOp::Create { content, .. } => {
                    if target.exists() {
                        return Err(format!("create target already exists: '{norm_rel}'"));
                    }
                    ensure_within_limit(&norm_rel, content.len())?;
                    diff_buf.push_str(&format_unified_diff(&norm_rel, None, Some(content)));
                    prepared.push(PreparedOp {
                        target,
                        new_content: Some(content.clone()),
                        entry: PatchFileJournalEntry {
                            rel_path: norm_rel,
                            op_kind: "create".to_string(),
                            existed_before: false,
                            pre_sha256: None,
                            post_sha256: Some(sha256_hex(content.as_bytes())),
                            pre_image: None,
                        },
                    });
                }
                PatchOp::Modify {
                    expected_pre_sha256,
                    content,
                    ..
                } => {
                    if !target.is_file() {
                        return Err(format!("modify target does not exist: '{norm_rel}'"));
                    }
                    ensure_within_limit(&norm_rel, content.len())?;
                    let old_bytes = fs::read(&target)
                        .map_err(|e| format!("failed to read '{norm_rel}': {e}"))?;
                    ensure_within_limit(&norm_rel, old_bytes.len())?;
                    let actual_sha = sha256_hex(&old_bytes);
                    verify_expected_hash(&norm_rel, expected_pre_sha256.as_deref(), &actual_sha)?;
                    let old_text = String::from_utf8(old_bytes)
                        .map_err(|_| format!("non-UTF-8 file cannot be patched: '{norm_rel}'"))?;
                    diff_buf.push_str(&format_unified_diff(
                        &norm_rel,
                        Some(&old_text),
                        Some(content),
                    ));
                    prepared.push(PreparedOp {
                        target,
                        new_content: Some(content.clone()),
                        entry: PatchFileJournalEntry {
                            rel_path: norm_rel,
                            op_kind: "modify".to_string(),
                            existed_before: true,
                            pre_sha256: Some(actual_sha),
                            post_sha256: Some(sha256_hex(content.as_bytes())),
                            pre_image: Some(old_text),
                        },
                    });
                }
                PatchOp::Delete {
                    expected_pre_sha256,
                    ..
                } => {
                    if !target.is_file() {
                        return Err(format!("delete target does not exist: '{norm_rel}'"));
                    }
                    let old_bytes = fs::read(&target)
                        .map_err(|e| format!("failed to read '{norm_rel}': {e}"))?;
                    ensure_within_limit(&norm_rel, old_bytes.len())?;
                    let actual_sha = sha256_hex(&old_bytes);
                    verify_expected_hash(&norm_rel, expected_pre_sha256.as_deref(), &actual_sha)?;
                    let old_text = String::from_utf8(old_bytes)
                        .map_err(|_| format!("non-UTF-8 file cannot be deleted: '{norm_rel}'"))?;
                    diff_buf.push_str(&format_unified_diff(&norm_rel, Some(&old_text), None));
                    prepared.push(PreparedOp {
                        target,
                        new_content: None,
                        entry: PatchFileJournalEntry {
                            rel_path: norm_rel,
                            op_kind: "delete".to_string(),
                            existed_before: true,
                            pre_sha256: Some(actual_sha),
                            post_sha256: None,
                            pre_image: Some(old_text),
                        },
                    });
                }
            }
        }

        Ok((prepared, diff_buf))
    }
}

struct PreparedOp {
    target: PathBuf,
    new_content: Option<String>,
    entry: PatchFileJournalEntry,
}

fn apply_single(item: &PreparedOp) -> Result<(), String> {
    match &item.new_content {
        Some(content) => write_file_atomic(&item.target, content.as_bytes()),
        None => fs::remove_file(&item.target)
            .map_err(|e| format!("failed to remove '{}': {e}", item.entry.rel_path)),
    }
}

fn restore_single(item: &PreparedOp) -> Result<(), String> {
    if item.entry.existed_before {
        if let Some(pre) = &item.entry.pre_image {
            write_file_atomic(&item.target, pre.as_bytes())?;
        }
    } else if item.target.exists() {
        let _ = fs::remove_file(&item.target);
    }
    Ok(())
}

fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("failed to create parent '{}': {e}", parent.display()))?;
    }
    let tmp_name = format!(
        ".{}.pandora-tmp-{}",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("file"),
        now_unix_ms()
    );
    let tmp_path = target
        .parent()
        .map_or_else(|| PathBuf::from(&tmp_name), |p| p.join(&tmp_name));
    fs::write(&tmp_path, bytes)
        .map_err(|e| format!("failed to write temp '{}': {e}", tmp_path.display()))?;
    if let Err(err) = fs::rename(&tmp_path, target) {
        let _ = fs::remove_file(&tmp_path);
        return Err(format!("failed to replace '{}': {err}", target.display()));
    }
    Ok(())
}

fn write_json_atomic<T: Serialize>(target: &Path, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| format!("failed to serialize tx receipt: {e}"))?;
    write_file_atomic(target, &bytes)
}

fn validate_tx_id(tx_id: &str) -> Result<(), String> {
    let trimmed = tx_id.trim();
    if trimmed.is_empty() || trimmed.len() > 80 {
        return Err("invalid transaction id length".to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(format!("invalid characters in transaction id '{trimmed}'"));
    }
    Ok(())
}

fn normalize_rel_path(rel_path: &str) -> Result<String, String> {
    let trimmed = rel_path.trim().replace('\\', "/");
    if trimmed.is_empty() || trimmed.contains('\0') {
        return Err("patch target path cannot be empty".to_string());
    }
    let p = Path::new(&trimmed);
    if p.is_absolute() {
        return Err(format!("absolute patch path rejected: '{trimmed}'"));
    }
    let mut parts = Vec::new();
    for comp in p.components() {
        match comp {
            Component::Normal(s) => {
                let seg = s
                    .to_str()
                    .ok_or_else(|| "non-UTF-8 path segment".to_string())?;
                parts.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("path escapes workspace root: '{trimmed}'"));
            }
        }
    }
    if parts.is_empty() {
        return Err("patch target path cannot resolve to workspace root".to_string());
    }
    Ok(parts.join("/"))
}

fn resolve_tx_target(canonical_root: &Path, norm_rel: &str) -> Result<PathBuf, String> {
    let joined = canonical_root.join(norm_rel);
    if joined.exists() {
        let canonical = fs::canonicalize(&joined)
            .map_err(|e| format!("cannot canonicalize '{norm_rel}': {e}"))?;
        if !canonical.starts_with(canonical_root) {
            return Err(format!("path escapes workspace root: '{norm_rel}'"));
        }
        return Ok(canonical);
    }
    // For new files, verify the nearest existing ancestor stays inside canonical_root.
    let mut ancestor = joined.as_path();
    while !ancestor.exists() {
        ancestor = ancestor
            .parent()
            .ok_or_else(|| format!("invalid path '{norm_rel}'"))?;
    }
    let canonical_ancestor = fs::canonicalize(ancestor)
        .map_err(|e| format!("cannot canonicalize parent of '{norm_rel}': {e}"))?;
    if !canonical_ancestor.starts_with(canonical_root) {
        return Err(format!("path escapes workspace root: '{norm_rel}'"));
    }
    Ok(joined)
}

fn verify_expected_hash(
    rel_path: &str,
    expected: Option<&str>,
    actual: &str,
) -> Result<(), String> {
    if let Some(exp) = expected {
        let exp_norm = exp.trim().to_ascii_lowercase();
        if !exp_norm.is_empty() && exp_norm != actual {
            return Err(format!(
                "SHA-256 conflict on '{rel_path}': expected {exp_norm}, found {actual}"
            ));
        }
    }
    Ok(())
}

fn ensure_within_limit(rel_path: &str, len: usize) -> Result<(), String> {
    if len > MAX_TX_FILE_BYTES {
        return Err(format!(
            "file '{rel_path}' exceeds patch limit ({len} > {MAX_TX_FILE_BYTES} bytes)"
        ));
    }
    Ok(())
}

/// Compute lowercase hex SHA-256 digest.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut out, "{b:02x}");
    }
    out
}

/// Produce a compact deterministic unified diff for a single file.
pub fn format_unified_diff(rel_path: &str, old: Option<&str>, new: Option<&str>) -> String {
    let old_lines: Vec<&str> = old.map_or_else(Vec::new, |s| s.lines().collect());
    let new_lines: Vec<&str> = new.map_or_else(Vec::new, |s| s.lines().collect());
    let a_header = if old.is_some() {
        format!("a/{rel_path}")
    } else {
        "/dev/null".to_string()
    };
    let b_header = if new.is_some() {
        format!("b/{rel_path}")
    } else {
        "/dev/null".to_string()
    };

    let mut out = format!("--- {a_header}\n+++ {b_header}\n");
    // Common prefix/suffix trim keeps diffs compact and readable without O(N*M) memory.
    let mut prefix = 0usize;
    while prefix < old_lines.len()
        && prefix < new_lines.len()
        && old_lines[prefix] == new_lines[prefix]
    {
        prefix += 1;
    }
    let mut old_end = old_lines.len();
    let mut new_end = new_lines.len();
    while old_end > prefix && new_end > prefix && old_lines[old_end - 1] == new_lines[new_end - 1] {
        old_end -= 1;
        new_end -= 1;
    }
    if prefix == old_end && prefix == new_end {
        return out;
    }
    use std::fmt::Write as _;
    let _ = writeln!(
        out,
        "@@ -{},{} +{},{} @@",
        prefix + 1,
        old_end - prefix,
        prefix + 1,
        new_end - prefix
    );
    for line in &old_lines[prefix..old_end] {
        out.push('-');
        out.push_str(line);
        out.push('\n');
    }
    for line in &new_lines[prefix..new_end] {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_workspace(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "pandora_patch_tx_{label}_{}_{}",
            std::process::id(),
            now_unix_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp ws");
        dir
    }

    #[test]
    fn atomic_multi_file_apply_and_rollback_roundtrip() {
        let ws = temp_workspace("roundtrip");
        fs::write(ws.join("keep.txt"), "line1\nold\nline3\n").expect("seed keep");
        fs::write(ws.join("drop.txt"), "goodbye\n").expect("seed drop");

        let engine = PatchTxEngine::new(&ws);
        let keep_sha = sha256_hex(b"line1\nold\nline3\n");
        let drop_sha = sha256_hex(b"goodbye\n");

        let tx = PatchTransaction {
            tx_id: "tx-roundtrip-1".to_string(),
            description: "Refactor files atomically".to_string(),
            ops: vec![
                PatchOp::Create {
                    rel_path: "sub/new.txt".to_string(),
                    content: "hello\n".to_string(),
                },
                PatchOp::Modify {
                    rel_path: "keep.txt".to_string(),
                    expected_pre_sha256: Some(keep_sha),
                    content: "line1\nnew\nline3\n".to_string(),
                },
                PatchOp::Delete {
                    rel_path: "drop.txt".to_string(),
                    expected_pre_sha256: Some(drop_sha),
                },
            ],
        };

        let preview = engine.preview(&tx).expect("preview");
        assert_eq!(preview.files_changed.len(), 3);
        assert!(preview.unified_diff.contains("-old\n+new\n"));
        assert!(!ws.join("sub/new.txt").exists());

        let receipt = engine.apply(&tx).expect("apply");
        assert_eq!(receipt.status, "applied");
        assert_eq!(
            fs::read_to_string(ws.join("sub/new.txt")).unwrap(),
            "hello\n"
        );
        assert_eq!(
            fs::read_to_string(ws.join("keep.txt")).unwrap(),
            "line1\nnew\nline3\n"
        );
        assert!(!ws.join("drop.txt").exists());

        let list = engine.list().expect("list");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].tx_id, "tx-roundtrip-1");

        let rolled = engine.rollback("tx-roundtrip-1").expect("rollback");
        assert_eq!(rolled.status, "rolled_back");
        assert!(!ws.join("sub/new.txt").exists());
        assert_eq!(
            fs::read_to_string(ws.join("keep.txt")).unwrap(),
            "line1\nold\nline3\n"
        );
        assert_eq!(
            fs::read_to_string(ws.join("drop.txt")).unwrap(),
            "goodbye\n"
        );

        // Double rollback must fail cleanly.
        assert!(engine.rollback("tx-roundtrip-1").is_err());

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn sha256_conflict_fails_closed_without_partial_writes() {
        let ws = temp_workspace("conflict");
        fs::write(ws.join("target.txt"), "actual content").expect("seed");
        let engine = PatchTxEngine::new(&ws);

        let tx = PatchTransaction {
            tx_id: "tx-conflict-1".to_string(),
            description: "Stale patch".to_string(),
            ops: vec![
                PatchOp::Create {
                    rel_path: "should_not_exist.txt".to_string(),
                    content: "nope".to_string(),
                },
                PatchOp::Modify {
                    rel_path: "target.txt".to_string(),
                    expected_pre_sha256: Some("0".repeat(64)),
                    content: "overwrite".to_string(),
                },
            ],
        };

        let err = engine.apply(&tx).expect_err("must reject stale sha");
        assert!(err.contains("SHA-256 conflict"));
        assert!(!ws.join("should_not_exist.txt").exists());
        assert_eq!(
            fs::read_to_string(ws.join("target.txt")).unwrap(),
            "actual content"
        );

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn rejects_path_traversal_and_duplicate_targets() {
        let ws = temp_workspace("traversal");
        let engine = PatchTxEngine::new(&ws);

        let escape_tx = PatchTransaction {
            tx_id: "tx-escape".to_string(),
            description: "Bad path".to_string(),
            ops: vec![PatchOp::Create {
                rel_path: "../escape.txt".to_string(),
                content: "bad".to_string(),
            }],
        };
        assert!(engine.apply(&escape_tx).is_err());

        let dup_tx = PatchTransaction {
            tx_id: "tx-dup".to_string(),
            description: "Duplicate".to_string(),
            ops: vec![
                PatchOp::Create {
                    rel_path: "a.txt".to_string(),
                    content: "1".to_string(),
                },
                PatchOp::Create {
                    rel_path: "./a.txt".to_string(),
                    content: "2".to_string(),
                },
            ],
        };
        assert!(engine.apply(&dup_tx).is_err());

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn verify_rollback_readiness_detects_post_tx_divergence() {
        let ws = temp_workspace("readiness");
        let engine = PatchTxEngine::new(&ws);
        let tx = PatchTransaction {
            tx_id: "tx-ready".to_string(),
            description: "Create file".to_string(),
            ops: vec![PatchOp::Create {
                rel_path: "note.txt".to_string(),
                content: "v1".to_string(),
            }],
        };
        engine.apply(&tx).expect("apply ok");
        assert!(
            engine
                .verify_rollback_readiness("tx-ready")
                .expect("readiness ok")
                .is_empty()
        );
        fs::write(ws.join("note.txt"), "v2-external-edit").expect("external edit");
        let conflicts = engine
            .verify_rollback_readiness("tx-ready")
            .expect("readiness check");
        assert_eq!(conflicts, vec!["note.txt"]);
        assert!(engine.inspect("tx-ready").expect("inspect").is_applied());
        assert!(
            !engine
                .inspect("tx-ready")
                .expect("inspect")
                .is_rolled_back()
        );
        assert_eq!(engine.inspect("tx-ready").expect("inspect").file_count(), 1);
        assert!(engine.inspect("tx-ready").expect("inspect").has_diff());
        assert!(!engine.inspect("tx-ready").expect("inspect").is_empty());
        assert!(!engine.list().expect("list")[0].is_empty());
        assert!(engine.inspect("tx-ready").expect("inspect").entries[0].was_created());
        assert!(!engine.inspect("tx-ready").expect("inspect").entries[0].was_deleted());
        assert!(!engine.inspect("tx-ready").expect("inspect").entries[0].was_modified());

        let _ = fs::remove_dir_all(&ws);
    }
}
