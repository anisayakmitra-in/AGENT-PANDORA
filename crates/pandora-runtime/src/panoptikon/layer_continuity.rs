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
        ];
        // (prefix, label, min_token_chars_after_prefix, allow_underscore_in_suffix)
        const TOKEN_PATTERNS: &[(&str, &str, usize, bool)] = &[
            ("ghp_", "GitHub personal access token", 10, false),
            ("github_pat_", "GitHub fine-grained PAT", 16, true),
            ("AIzaSy", "Google API key", 16, true),
            ("AKIA", "AWS access key ID", 16, false),
            ("sk-live-", "Live secret API key", 10, false),
            ("sk-proj-", "OpenAI project API key", 10, true),
            ("sk-ant-", "Anthropic API key", 10, true),
            ("sk_live_", "Stripe live secret key", 12, false),
            ("rk_live_", "Stripe restricted live key", 12, false),
            ("xoxb-", "Slack bot token", 10, false),
            ("xoxp-", "Slack user token", 10, false),
            ("npm_", "npm access token", 20, false),
            ("hf_", "HuggingFace access token", 20, false),
            ("eyJhbGciOi", "hardcoded JWT token", 16, true),
        ];
        let mut findings = Vec::new();
        for file in ctx.parsed_diff() {
            for line in &file.added_lines {
                let matched_label = PEM_PATTERNS
                    .iter()
                    .find(|(pat, _)| line.contains(*pat))
                    .map(|(_, label)| *label)
                    .or_else(|| {
                        TOKEN_PATTERNS
                            .iter()
                            .find(|&&(pat, _, min_len, allow_us)| {
                                contains_bounded_token(line, pat, min_len, allow_us)
                            })
                            .map(|(_, label, _, _)| *label)
                    });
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

fn contains_bounded_token(
    line: &str,
    prefix: &str,
    min_suffix: usize,
    allow_underscore: bool,
) -> bool {
    let bytes = line.as_bytes();
    let mut start = 0usize;
    while let Some(rel) = line[start..].find(prefix) {
        let idx = start + rel;
        let boundary_ok = idx == 0 || {
            let prev = bytes[idx - 1];
            !(prev.is_ascii_alphanumeric() || prev == b'_')
        };
        if boundary_ok {
            let after = &line[idx + prefix.len()..];
            let token_len = after
                .chars()
                .take_while(|c| {
                    c.is_ascii_alphanumeric()
                        || *c == '-'
                        || *c == '.'
                        || (allow_underscore && *c == '_')
                })
                .count();
            if token_len >= min_suffix {
                return true;
            }
        }
        start = idx + prefix.len();
    }
    false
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
    let lower = line.to_ascii_lowercase();
    let names_secret = ["api_key", "secret", "token", "password", "private_key"]
        .iter()
        .any(|k| lower.contains(k));
    if !names_secret || (!line.contains('=') && !line.contains(':')) {
        return false;
    }
    for segment in line.split('"').skip(1).step_by(2) {
        if segment.len() >= 24
            && !segment.contains(' ')
            && !segment.contains('/')
            && !segment.to_ascii_lowercase().contains("example")
            && !segment.to_ascii_lowercase().contains("placeholder")
            && !segment.chars().all(|c| c.is_ascii_hexdigit())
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
        for path in ctx.all_touched_files() {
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
                    .with_location(path)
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
        let diff_files = ctx.parsed_diff();
        let has_any_tests = diff_files.iter().any(|f| {
            f.path.contains("test")
                || f.added_lines
                    .iter()
                    .any(|l| l.contains("#[test]") || l.contains("test("))
        });

        let mut findings = Vec::new();
        for file in &diff_files {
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
