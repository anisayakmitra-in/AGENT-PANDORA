//! Layer V — Secrets & Cleanup Continuity:
//! #8 LETHE PROTOCOL, #13 THANATOS ARCHIVE, #23 PROMETHEUS CHAIN.

use super::{
    Finding, FindingSeverity, InspectionContext, ModuleId, ModuleVerdict, PanoptikonModule,
};

/// #8 LETHE PROTOCOL — Secret Redaction & Ephemeral Artifact Scrubber.
/// Scans added diff lines for API keys, private key headers, JWTs, and credential leaks.
pub struct LetheProtocol;

impl PanoptikonModule for LetheProtocol {
    fn id(&self) -> ModuleId {
        ModuleId::LetheProtocol
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        const PEM_PATTERNS: &[(&str, &str)] = &[
            ("BEGIN PRIVATE KEY", "PEM private key block"),
            ("BEGIN RSA PRIVATE KEY", "RSA private key block"),
            ("BEGIN OPENSSH PRIVATE KEY", "OpenSSH private key block"),
            ("BEGIN EC PRIVATE KEY", "EC private key block"),
            ("BEGIN DSA PRIVATE KEY", "DSA private key block"),
            (
                "BEGIN ENCRYPTED PRIVATE KEY",
                "Encrypted PEM private key block",
            ),
            ("BEGIN PGP PRIVATE KEY BLOCK", "PGP private key block"),
        ];
        let mut findings = Vec::new();
        for file in ctx.parsed_diff_ref() {
            for line in &file.added_lines {
                let bytes = line.as_bytes();
                let mut matched_label: Option<&'static str> = None;
                if bytes.len() >= 17 && line.contains("BEGIN ") {
                    matched_label = PEM_PATTERNS
                        .iter()
                        .find(|(pat, _)| line.contains(*pat))
                        .map(|(_, label)| *label);
                }
                if matched_label.is_none() && bytes.len() >= 14 {
                    matched_label = find_secret_token_single_pass(bytes);
                }
                if let Some(label) = matched_label {
                    findings.push(
                        Finding::new(
                            "LETHE_SECRET_EXPOSURE",
                            FindingSeverity::Critical,
                            format!(
                                "Potential {} detected in added diff line of '{}'",
                                label, file.path
                            ),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Remove hardcoded credentials immediately and store secrets in SecretVault.",
                        ),
                    );
                } else if has_high_entropy_secret_assignment(line) {
                    findings.push(
                        Finding::new(
                            "LETHE_HIGH_ENTROPY_TOKEN",
                            FindingSeverity::High,
                            format!(
                                "High-entropy credential literal assigned in '{}'",
                                file.path
                            ),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Move secret tokens out of source code into SecretVault or environment config.",
                        ),
                    );
                }
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

#[inline]
fn suffix_meets_min(after: &[u8], min_suffix: usize, allow_underscore: bool) -> bool {
    if after.len() < min_suffix {
        return false;
    }
    let mut count = 0usize;
    for &b in after {
        if b.is_ascii_alphanumeric() || b == b'-' || b == b'.' || (allow_underscore && b == b'_') {
            count += 1;
            if count >= min_suffix {
                return true;
            }
        } else {
            break;
        }
    }
    false
}

/// Single-pass word-boundary scanner matching all 14 canonical secret token prefixes.
fn find_secret_token_single_pass(bytes: &[u8]) -> Option<&'static str> {
    let len = bytes.len();
    let mut i = 0usize;
    let mut at_boundary = true;
    while i < len {
        let b = bytes[i];
        if at_boundary {
            let rest = &bytes[i..];
            match b {
                b'g' => {
                    if let Some(after) = rest.strip_prefix(b"ghp_")
                        && suffix_meets_min(after, 10, false)
                    {
                        return Some("GitHub personal access token");
                    }
                    if let Some(after) = rest.strip_prefix(b"github_pat_")
                        && suffix_meets_min(after, 16, true)
                    {
                        return Some("GitHub fine-grained PAT");
                    }
                }
                b'A' => {
                    if let Some(after) = rest.strip_prefix(b"AIzaSy")
                        && suffix_meets_min(after, 16, true)
                    {
                        return Some("Google API key");
                    }
                    if let Some(after) = rest.strip_prefix(b"AKIA")
                        && suffix_meets_min(after, 16, false)
                    {
                        return Some("AWS access key ID");
                    }
                }
                b's' => {
                    if let Some(after) = rest.strip_prefix(b"sk-live-")
                        && suffix_meets_min(after, 10, false)
                    {
                        return Some("Live secret API key");
                    }
                    if let Some(after) = rest.strip_prefix(b"sk-proj-")
                        && suffix_meets_min(after, 10, true)
                    {
                        return Some("OpenAI project API key");
                    }
                    if let Some(after) = rest.strip_prefix(b"sk-ant-")
                        && suffix_meets_min(after, 10, true)
                    {
                        return Some("Anthropic API key");
                    }
                    if let Some(after) = rest.strip_prefix(b"sk_live_")
                        && suffix_meets_min(after, 12, false)
                    {
                        return Some("Stripe live secret key");
                    }
                }
                b'r' => {
                    if let Some(after) = rest.strip_prefix(b"rk_live_")
                        && suffix_meets_min(after, 12, false)
                    {
                        return Some("Stripe restricted live key");
                    }
                }
                b'x' => {
                    if let Some(after) = rest.strip_prefix(b"xoxb-")
                        && suffix_meets_min(after, 10, false)
                    {
                        return Some("Slack bot token");
                    }
                    if let Some(after) = rest.strip_prefix(b"xoxp-")
                        && suffix_meets_min(after, 10, false)
                    {
                        return Some("Slack user token");
                    }
                }
                b'n' => {
                    if let Some(after) = rest.strip_prefix(b"npm_")
                        && suffix_meets_min(after, 20, false)
                    {
                        return Some("npm access token");
                    }
                }
                b'h' => {
                    if let Some(after) = rest.strip_prefix(b"hf_")
                        && suffix_meets_min(after, 20, false)
                    {
                        return Some("HuggingFace access token");
                    }
                }
                b'e' => {
                    if let Some(after) = rest.strip_prefix(b"eyJhbGciOi")
                        && suffix_meets_min(after, 16, true)
                    {
                        return Some("hardcoded JWT token");
                    }
                }
                _ => {}
            }
        }
        at_boundary = !(b.is_ascii_alphanumeric() || b == b'_');
        i += 1;
    }
    None
}

fn shannon_entropy(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut freq = [0usize; 128];
    let mut total = 0usize;
    for b in s.bytes() {
        if (b as usize) < 128 {
            freq[b as usize] += 1;
            total += 1;
        }
    }
    if total == 0 {
        return 0.0;
    }
    let len = total as f64;
    let mut ent = 0.0_f64;
    for &c in &freq {
        if c > 0 {
            let p = c as f64 / len;
            ent -= p * p.log2();
        }
    }
    ent
}

fn has_high_entropy_secret_assignment(line: &str) -> bool {
    let bytes = line.as_bytes();
    // Fast byte pre-check: must have a quoted literal of >= 24 chars plus '=' or ':'.
    if bytes.len() < 30
        || !bytes.contains(&b'"')
        || (!bytes.contains(&b'=') && !bytes.contains(&b':'))
    {
        return false;
    }
    let names_secret = [
        b"api_key".as_slice(),
        b"secret".as_slice(),
        b"token".as_slice(),
        b"password".as_slice(),
        b"private_key".as_slice(),
    ]
    .iter()
    .any(|k| super::contains_ascii_ci(bytes, k));
    if !names_secret {
        return false;
    }
    for segment in line.split('"').skip(1).step_by(2) {
        let seg_bytes = segment.as_bytes();
        if seg_bytes.len() >= 24
            && !seg_bytes.contains(&b' ')
            && !seg_bytes.contains(&b'/')
            && !super::contains_ascii_ci(seg_bytes, b"example")
            && !super::contains_ascii_ci(seg_bytes, b"placeholder")
            && !seg_bytes.iter().all(|b| b.is_ascii_hexdigit())
            && shannon_entropy(segment) >= 4.2
        {
            return true;
        }
    }
    false
}

/// #13 THANATOS ARCHIVE — Dead-Code, Orphan Checkpoint & Stale Artifact Advisor.
/// Flags scratch/temp/backup files accidentally staged in a patch and excessive orphan tx files.
pub struct ThanatosArchive;

impl PanoptikonModule for ThanatosArchive {
    fn id(&self) -> ModuleId {
        ModuleId::ThanatosArchive
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for path in ctx.all_touched_files_ref() {
            let lower = path.to_ascii_lowercase();
            if lower.ends_with(".bak")
                || lower.ends_with(".orig")
                || lower.ends_with(".tmp")
                || lower.ends_with(".swp")
                || lower.contains("/scratch/")
                || lower.ends_with("linux-schema.json")
            {
                findings.push(
                    Finding::new(
                        "THANATOS_STALE_ARTIFACT",
                        FindingSeverity::Warn,
                        format!(
                            "Temporary or generated artifact touched in patch: '{}'",
                            path
                        ),
                    )
                    .with_location(path.clone())
                    .with_recommendation(
                        "Archive or remove temporary artifacts before committing.",
                    ),
                );
            }
        }
        if ctx.orphan_tx_count > 25 {
            findings.push(
                Finding::new(
                    "THANATOS_ORPHAN_CHECKPOINTS",
                    FindingSeverity::Warn,
                    format!(
                        "{} historical checkpoint entries accumulated under .pandora/tx/",
                        ctx.orphan_tx_count
                    ),
                )
                .with_location(".pandora/tx/")
                .with_recommendation("Archive or prune old .pandora/tx/ snapshots."),
            );
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #23 PROMETHEUS CHAIN — Untested Novelty & Experimental-Code Quarantine.
/// Flags newly introduced non-test source files when no test files or `#[test]` cases accompany them.
pub struct PrometheusChain;

impl PanoptikonModule for PrometheusChain {
    fn id(&self) -> ModuleId {
        ModuleId::PrometheusChain
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let diff_files = ctx.parsed_diff_ref();
        let has_any_tests = diff_files.iter().any(|f| {
            f.path.contains("test")
                || f.added_lines
                    .iter()
                    .any(|l| l.contains("#[test]") || l.contains("test("))
        });

        let mut findings = Vec::new();
        for file in diff_files {
            let is_source = file.path.ends_with(".rs")
                || file.path.ends_with(".ts")
                || file.path.ends_with(".js")
                || file.path.ends_with(".dart");
            let is_test = file.path.contains("test");
            if file.is_new_file
                && is_source
                && !is_test
                && file.added_lines.len() >= 30
                && !has_any_tests
            {
                findings.push(
                    Finding::new(
                        "PROMETHEUS_UNTESTED_NOVELTY",
                        FindingSeverity::Warn,
                        format!(
                            "New source file '{}' ({} lines) has no accompanying unit/integration tests",
                            file.path,
                            file.added_lines.len()
                        ),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation("Add tests covering happy-path and failure-path behavior."),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}
