//! Wave 3 (`v4.3.3`): MCP Stdio/HTTP Isolation, Linear Affine Capabilities,
//! Dynamic Tool Synthesis, Catalog Pinning, Deduplication, Payload Sanitization,
//! Virtual `mcp://` Mounts, Concurrency Semaphore, and Effect Receipt Binding.

use crate::linear_capability::LinearCapabilityEngine;
use crate::mcp_catalog::McpCatalogRevision;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::fmt;

pub const DEFAULT_MAX_MCP_READ_BYTES: usize = 512 * 1024;
pub const DEFAULT_DEDUP_CAPACITY: usize = 256;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum McpIsolationError {
    ConfinementNotVerified(&'static str),
    InsecureTransport(&'static str),
    InvalidToolSchema(String),
    CatalogDigestMismatch { expected: String, actual: String },
    PathTraversalRejected(String),
    ReadOnlyNamespace(String),
    ConcurrencyLimitReached { server_id: String, limit: usize },
}

impl fmt::Display for McpIsolationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ConfinementNotVerified(reason) => {
                write!(f, "MCP stdio confinement failed: {reason}")
            }
            Self::InsecureTransport(reason) => {
                write!(f, "MCP HTTP/SSE transport rejected: {reason}")
            }
            Self::InvalidToolSchema(reason) => write!(f, "invalid dynamic tool schema: {reason}"),
            Self::CatalogDigestMismatch { expected, actual } => {
                write!(
                    f,
                    "catalog digest mismatch: expected {expected}, got {actual}"
                )
            }
            Self::PathTraversalRejected(uri) => write!(f, "rejected mcp:// traversal: {uri}"),
            Self::ReadOnlyNamespace(uri) => write!(f, "mcp:// mount is read-only: {uri}"),
            Self::ConcurrencyLimitReached { server_id, limit } => {
                write!(f, "server {server_id} concurrency limit {limit} reached")
            }
        }
    }
}

impl std::error::Error for McpIsolationError {}

/// Feature 21: Process-isolated MCP stdio spawn verifier (fail-closed).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StdioSpawnSpec {
    pub program: String,
    pub args: Vec<String>,
    pub confinement_verified: bool,
    pub env_cleared: bool,
}

impl StdioSpawnSpec {
    pub fn verify_fail_closed(&self) -> Result<(), McpIsolationError> {
        if self.program.trim().is_empty() {
            return Err(McpIsolationError::ConfinementNotVerified("empty program"));
        }
        if !self.confinement_verified {
            return Err(McpIsolationError::ConfinementNotVerified(
                "sandbox confinement not verified",
            ));
        }
        if !self.env_cleared {
            return Err(McpIsolationError::ConfinementNotVerified(
                "environment not cleared",
            ));
        }
        Ok(())
    }
}

/// Feature 22: MCP HTTP/SSE transport policy (TLS-only non-loopback + bounded reads).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HttpSseTransportPolicy {
    pub max_read_bytes: usize,
    pub require_bearer_for_remote: bool,
}

impl Default for HttpSseTransportPolicy {
    fn default() -> Self {
        Self {
            max_read_bytes: DEFAULT_MAX_MCP_READ_BYTES,
            require_bearer_for_remote: true,
        }
    }
}

impl HttpSseTransportPolicy {
    pub fn validate_endpoint(
        &self,
        url: &str,
        has_bearer_token: bool,
        requested_read_bytes: usize,
    ) -> Result<(), McpIsolationError> {
        if requested_read_bytes == 0 || requested_read_bytes > self.max_read_bytes {
            return Err(McpIsolationError::InsecureTransport(
                "read ceiling out of bounds",
            ));
        }
        let rest_lo = url.strip_prefix("http://");
        let is_loopback = rest_lo.is_some_and(|rest| {
            let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
            if authority.contains('@') {
                return false;
            }
            for host in ["127.0.0.1", "localhost", "[::1]"] {
                if let Some(after) = authority.strip_prefix(host)
                    && (after.is_empty() || after.starts_with(':'))
                {
                    return true;
                }
            }
            false
        });
        if url.starts_with("https://") {
            if self.require_bearer_for_remote && !has_bearer_token {
                return Err(McpIsolationError::InsecureTransport(
                    "remote HTTPS endpoint requires bearer/PKCE token",
                ));
            }
            return Ok(());
        }
        if is_loopback {
            return Ok(());
        }
        Err(McpIsolationError::InsecureTransport(
            "non-loopback MCP endpoint must use https://",
        ))
    }
}

/// Feature 23: Schema-driven dynamic tool synthesizer (JSON Schema Draft-2020 subset).
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SynthesizedToolSpec {
    pub name: String,
    pub required_fields: Vec<String>,
    pub property_count: usize,
    pub schema_sha256: String,
}

pub struct DynamicToolSynthesizer;

impl DynamicToolSynthesizer {
    pub fn synthesize_from_schema(
        name: &str,
        schema: &Value,
    ) -> Result<SynthesizedToolSpec, McpIsolationError> {
        if name.trim().is_empty() || name.len() > 128 {
            return Err(McpIsolationError::InvalidToolSchema(
                "tool name must be 1..=128 chars".to_string(),
            ));
        }
        let obj = schema.as_object().ok_or_else(|| {
            McpIsolationError::InvalidToolSchema("schema root must be JSON object".to_string())
        })?;
        if obj.get("type").and_then(Value::as_str) != Some("object") {
            return Err(McpIsolationError::InvalidToolSchema(
                "schema type must be \"object\"".to_string(),
            ));
        }
        let props = obj
            .get("properties")
            .and_then(Value::as_object)
            .ok_or_else(|| {
                McpIsolationError::InvalidToolSchema("missing properties object".to_string())
            })?;
        if props.len() > 64 {
            return Err(McpIsolationError::InvalidToolSchema(
                "properties exceed max 64 fields".to_string(),
            ));
        }
        let mut required_fields = Vec::new();
        if let Some(req) = obj.get("required").and_then(Value::as_array) {
            for item in req {
                let field = item.as_str().ok_or_else(|| {
                    McpIsolationError::InvalidToolSchema(
                        "required entry must be string".to_string(),
                    )
                })?;
                if !props.contains_key(field) {
                    return Err(McpIsolationError::InvalidToolSchema(format!(
                        "required field '{field}' missing from properties"
                    )));
                }
                required_fields.push(field.to_string());
            }
        }
        let canonical = serde_json::to_vec(schema).unwrap_or_default();
        Ok(SynthesizedToolSpec {
            name: name.to_string(),
            required_fields,
            property_count: props.len(),
            schema_sha256: sha256_hex(&canonical),
        })
    }
}

/// Feature 24: Non-clonable linear affine capability token for MCP tool invocations.
#[derive(Debug)]
pub struct AffineMcpCapability {
    token_id: String,
    server_id: String,
}

impl AffineMcpCapability {
    pub fn mint(token_id: impl Into<String>, server_id: impl Into<String>) -> Self {
        Self {
            token_id: token_id.into(),
            server_id: server_id.into(),
        }
    }

    pub fn token_id(&self) -> &str {
        &self.token_id
    }

    pub fn server_id(&self) -> &str {
        &self.server_id
    }

    /// Consumes the capability exactly once (`LinearCapabilityEngine` linearity = 1).
    pub fn consume_once(self) -> (String, bool) {
        let engine = LinearCapabilityEngine::new();
        let report = engine.evaluate_token_linearity(&self.token_id, 1);
        (self.server_id, report.zero_leakage_certified)
    }
}

/// Feature 25: Verify MCP catalog revision SHA-256 digest pin.
pub fn verify_catalog_pin(
    revision: &McpCatalogRevision,
    expected_catalog_digest: &str,
) -> Result<(), McpIsolationError> {
    if revision.catalog_digest() != expected_catalog_digest {
        return Err(McpIsolationError::CatalogDigestMismatch {
            expected: expected_catalog_digest.to_string(),
            actual: revision.catalog_digest().to_string(),
        });
    }
    Ok(())
}

/// Feature 26: Bounded idempotent tool call deduplication cache `(tool_id, args_sha256) -> outcome`.
#[derive(Debug)]
pub struct IdempotentToolDedupCache {
    capacity: usize,
    order: VecDeque<(String, String)>,
    entries: HashMap<(String, String), String>,
}

impl Default for IdempotentToolDedupCache {
    fn default() -> Self {
        Self::new(DEFAULT_DEDUP_CAPACITY)
    }
}

impl IdempotentToolDedupCache {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            order: VecDeque::new(),
            entries: HashMap::new(),
        }
    }

    pub fn get(&self, tool_id: &str, args_sha256: &str) -> Option<&str> {
        self.entries
            .get(&(tool_id.to_string(), args_sha256.to_string()))
            .map(String::as_str)
    }

    pub fn insert(&mut self, tool_id: &str, args_sha256: &str, outcome: impl Into<String>) {
        let key = (tool_id.to_string(), args_sha256.to_string());
        if !self.entries.contains_key(&key) {
            if self.order.len() >= self.capacity
                && let Some(evicted) = self.order.pop_front()
            {
                self.entries.remove(&evicted);
            }
            self.order.push_back(key.clone());
        }
        self.entries.insert(key, outcome.into());
    }
}

/// Feature 27: Untrusted MCP payload sanitizer (delimiter escaping + UTF-8 byte ceiling).
pub fn sanitize_untrusted_mcp_payload(raw: &str, max_bytes: usize) -> String {
    let escaped = raw
        .replace('\0', "")
        .replace("<|", "<\\|")
        .replace("|>", "|\\>");
    if escaped.len() <= max_bytes {
        return escaped;
    }
    let mut end = max_bytes;
    while end > 0 && !escaped.is_char_boundary(end) {
        end -= 1;
    }
    escaped[..end].to_string()
}

/// Feature 28: Read-only `mcp://` virtual namespace isolation.
#[derive(Clone, Debug, Default)]
pub struct McpResourceVirtualMount {
    resources: HashMap<String, String>,
}

impl McpResourceVirtualMount {
    pub fn mount_read_only(
        &mut self,
        server_id: &str,
        path: &str,
        content: impl Into<String>,
    ) -> Result<String, McpIsolationError> {
        if server_id.is_empty()
            || server_id.contains(['/', '@', '?', '#', '\\', '\0'])
            || server_id.contains("..")
        {
            return Err(McpIsolationError::PathTraversalRejected(
                server_id.to_string(),
            ));
        }
        let uri = format!("mcp://{server_id}/{}", path.trim_start_matches('/'));
        Self::validate_uri(&uri)?;
        self.resources.insert(uri.clone(), content.into());
        Ok(uri)
    }

    pub fn read(&self, uri: &str) -> Result<Option<&str>, McpIsolationError> {
        Self::validate_uri(uri)?;
        Ok(self.resources.get(uri).map(String::as_str))
    }

    pub fn write(&mut self, uri: &str, _content: &str) -> Result<(), McpIsolationError> {
        Err(McpIsolationError::ReadOnlyNamespace(uri.to_string()))
    }

    fn validate_uri(uri: &str) -> Result<(), McpIsolationError> {
        let lower = uri.to_ascii_lowercase();
        if !uri.starts_with("mcp://")
            || uri.contains("..")
            || uri.contains('\\')
            || uri.contains('\0')
            || lower.contains("%2e")
        {
            return Err(McpIsolationError::PathTraversalRejected(uri.to_string()));
        }
        Ok(())
    }
}

/// Feature 29: Per-server concurrency semaphore (`active <= max_concurrent`).
#[derive(Debug)]
pub struct PerServerSemaphore {
    max_concurrent: usize,
    active: HashMap<String, usize>,
}

impl PerServerSemaphore {
    pub fn new(max_concurrent: usize) -> Self {
        Self {
            max_concurrent: max_concurrent.max(1),
            active: HashMap::new(),
        }
    }

    pub fn try_acquire(&mut self, server_id: &str) -> Result<usize, McpIsolationError> {
        let count = self.active.entry(server_id.to_string()).or_insert(0);
        if *count >= self.max_concurrent {
            return Err(McpIsolationError::ConcurrencyLimitReached {
                server_id: server_id.to_string(),
                limit: self.max_concurrent,
            });
        }
        *count += 1;
        Ok(*count)
    }

    pub fn release(&mut self, server_id: &str) {
        if let Some(count) = self.active.get_mut(server_id)
            && *count > 0
        {
            *count -= 1;
        }
    }
}

/// Feature 30: Deterministic MCP EffectReceipt binding.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpEffectReceipt {
    pub server_id: String,
    pub tool_id: String,
    pub args_sha256: String,
    pub outcome_sha256: String,
    pub receipt_digest: String,
}

pub fn bind_mcp_effect_receipt(
    server_id: &str,
    tool_id: &str,
    args_bytes: &[u8],
    outcome_bytes: &[u8],
) -> McpEffectReceipt {
    let args_sha256 = sha256_hex(args_bytes);
    let outcome_sha256 = sha256_hex(outcome_bytes);
    let preimage = format!("{server_id}:{tool_id}:{args_sha256}:{outcome_sha256}");
    McpEffectReceipt {
        server_id: server_id.to_string(),
        tool_id: tool_id.to_string(),
        args_sha256,
        outcome_sha256,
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
    fn stdio_and_http_isolation_fail_closed() {
        let bad_stdio = StdioSpawnSpec {
            program: "npx".to_string(),
            args: vec!["server".to_string()],
            confinement_verified: false,
            env_cleared: true,
        };
        assert!(bad_stdio.verify_fail_closed().is_err());

        let policy = HttpSseTransportPolicy::default();
        assert!(
            policy
                .validate_endpoint("http://evil.example/mcp", true, 1024)
                .is_err()
        );
        assert!(
            policy
                .validate_endpoint("http://localhost.evil.com/sse", false, 1024)
                .is_err()
        );
        assert!(
            policy
                .validate_endpoint("http://localhost@evil.com/sse", false, 1024)
                .is_err()
        );
        assert!(
            policy
                .validate_endpoint("https://mcp.example.com/sse", false, 1024)
                .is_err()
        );
        assert!(
            policy
                .validate_endpoint("https://mcp.example.com/sse", true, 1024)
                .is_ok()
        );
        assert!(
            policy
                .validate_endpoint("http://127.0.0.1:8080/sse", false, 1024)
                .is_ok()
        );
    }

    #[test]
    fn dynamic_tool_synthesis_and_affine_capability_work() {
        let schema = serde_json::json!({
            "type": "object",
            "properties": { "query": { "type": "string" } },
            "required": ["query"]
        });
        let spec = DynamicToolSynthesizer::synthesize_from_schema("mcp.search", &schema).unwrap();
        assert_eq!(spec.required_fields, vec!["query".to_string()]);
        assert_eq!(spec.property_count, 1);

        let cap = AffineMcpCapability::mint("tok-1", "srv-1");
        let (srv, ok) = cap.consume_once();
        assert_eq!(srv, "srv-1");
        assert!(ok);
    }

    #[test]
    fn dedup_sanitizer_vfs_semaphore_and_receipt_work() {
        let mut dedup = IdempotentToolDedupCache::new(2);
        dedup.insert("tool-a", "hash-1", "ok-1");
        assert_eq!(dedup.get("tool-a", "hash-1"), Some("ok-1"));

        let cleaned = sanitize_untrusted_mcp_payload("<|system|>hi\0|>", 64);
        assert!(!cleaned.contains("<|") && !cleaned.contains('\0'));

        let mut vfs = McpResourceVirtualMount::default();
        let uri = vfs.mount_read_only("docs", "readme.md", "hello").unwrap();
        assert_eq!(vfs.read(&uri).unwrap(), Some("hello"));
        assert!(vfs.write(&uri, "mut").is_err());
        assert!(vfs.read("mcp://docs/../etc/passwd").is_err());
        assert!(vfs.read("mcp://docs/%2e%2e/etc/passwd").is_err());
        assert!(vfs.mount_read_only("bad/id", "a", "b").is_err());

        let mut sem = PerServerSemaphore::new(1);
        assert_eq!(sem.try_acquire("s1").unwrap(), 1);
        assert!(sem.try_acquire("s1").is_err());
        sem.release("s1");
        assert_eq!(sem.try_acquire("s1").unwrap(), 1);

        let receipt = bind_mcp_effect_receipt("s1", "t1", b"{}", b"ok");
        assert_eq!(receipt.receipt_digest.len(), 64);
    }
}
