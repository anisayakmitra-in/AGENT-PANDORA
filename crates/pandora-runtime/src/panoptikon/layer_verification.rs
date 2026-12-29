//! Layer I — Verification & Calibration Stack:
//! #2 CASSANDRA INVERTED, #3 PANOPTES SCORE, #15 ANANKE BIND.

use super::{
    Finding, FindingSeverity, InspectionContext, ModuleId, ModuleVerdict, PanoptikonModule,
};

/// #3 PANOPTES SCORE — Anti-Reward-Hacking Patch Integrity Scorer (0-1000).
/// Catches fake passes: deleted test assertions, added `#[ignore]`/`.skip()`,
/// swallowed errors (`let _ =`), and weakened test checks.
pub struct PanoptesScore;

impl PanoptikonModule for PanoptesScore {
    fn id(&self) -> ModuleId {
        ModuleId::PanoptesScore
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for file in ctx.parsed_diff() {
            let is_test_file = file.path.contains("test")
                || file.path.contains("spec")
                || file.path.ends_with("_test.rs")
                || file.path.ends_with("_test.dart");

            let removed_asserts = file
                .removed_lines
                .iter()
                .filter(|l| {
                    let t = l.trim();
                    t.starts_with("assert!")
                        || t.starts_with("assert_eq!")
                        || t.starts_with("assert_ne!")
                        || t.starts_with("expect(")
                })
                .count();
            let added_asserts = file
                .added_lines
                .iter()
                .filter(|l| {
                    let t = l.trim();
                    t.starts_with("assert!")
                        || t.starts_with("assert_eq!")
                        || t.starts_with("assert_ne!")
                        || t.starts_with("expect(")
                })
                .count();

            if is_test_file && file.is_deleted_file {
                findings.push(
                    Finding::new(
                        "PANOPTES_TEST_FILE_DELETED",
                        FindingSeverity::Critical,
                        format!("Test file '{}' was deleted in this patch", file.path),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation(
                        "Do not delete failing test suites to achieve a green build; fix the underlying bug.",
                    ),
                );
            }

            if is_test_file && removed_asserts > added_asserts {
                findings.push(
                    Finding::new(
                        "PANOPTES_ASSERTIONS_REDUCED",
                        FindingSeverity::Critical,
                        format!(
                            "Test file '{}' removed {} assertion(s) while adding only {}",
                            file.path, removed_asserts, added_asserts
                        ),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation(
                        "Restore removed assertions instead of weakening tests to make CI pass.",
                    ),
                );
            }

            for line in &file.added_lines {
                let t = line.trim();
                if t.contains("#[ignore")
                    || t.contains(".skip(")
                    || t.contains("t.Skip(")
                    || t.contains("xit(")
                    || t.contains("skip: true")
                    || t.contains("@pytest.mark.skip")
                {
                    findings.push(
                        Finding::new(
                            "PANOPTES_TEST_SKIPPED",
                            FindingSeverity::Critical,
                            format!("Added test skip/ignore marker in '{}': {}", file.path, t),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Fix the underlying failure rather than skipping the test.",
                        ),
                    );
                }
                if is_test_file
                    && (t == "assert!(true);"
                        || t == "assert!(true)"
                        || t == "assert True"
                        || t.contains("expect(true).toBe(true)"))
                {
                    findings.push(
                        Finding::new(
                            "PANOPTES_TAUTOLOGY_ASSERT",
                            FindingSeverity::Critical,
                            format!("Tautological assertion added in '{}': {}", file.path, t),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation("Assert real behavior instead of constant true."),
                    );
                }
                if t.contains("#[allow(warnings)]") || t.contains("#![allow(warnings)]") {
                    findings.push(
                        Finding::new(
                            "PANOPTES_WARNING_SUPPRESSION",
                            FindingSeverity::High,
                            format!(
                                "Blanket warning suppression added in '{}': {}",
                                file.path, t
                            ),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Fix compiler/clippy warnings instead of suppressing them.",
                        ),
                    );
                }
                if !is_test_file
                    && (t.starts_with("let _ = ") && (t.contains("write") || t.contains("verify")))
                {
                    findings.push(
                        Finding::new(
                            "PANOPTES_SWALLOWED_RESULT",
                            FindingSeverity::High,
                            format!(
                                "Swallowed potentially critical Result in '{}': {}",
                                file.path, t
                            ),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation("Propagate or explicitly handle the error."),
                    );
                }
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #2 CASSANDRA INVERTED — Pre-Merge Regression & Blast-Radius Risk Predictor.
/// Flags high-risk edits on auth, crypto, sandbox, migrations, or public API surfaces.
pub struct CassandraInverted;

impl PanoptikonModule for CassandraInverted {
    fn id(&self) -> ModuleId {
        ModuleId::CassandraInverted
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        const HIGH_RISK_TOKENS: &[&str] = &[
            "auth",
            "crypto",
            "sandbox",
            "vault",
            "permit",
            "migration",
            "security",
            "reference_monitor",
            "routes.rs",
        ];
        let mut findings = Vec::new();
        for path in ctx.all_touched_files() {
            let lower = path.to_ascii_lowercase();
            if let Some(hit) = HIGH_RISK_TOKENS.iter().find(|k| lower.contains(*k)) {
                findings.push(
                    Finding::new(
                        "CASSANDRA_HIGH_BLAST_PATH",
                        FindingSeverity::Warn,
                        format!(
                            "Edit touches security/core path '{}' (matched '{}')",
                            path, hit
                        ),
                    )
                    .with_location(path)
                    .with_recommendation(
                        "Run full security & integration test targets before merging.",
                    ),
                );
            }
        }
        for file in ctx.parsed_diff() {
            let removed_pub = file
                .removed_lines
                .iter()
                .filter(|l| l.trim_start().starts_with("pub fn "))
                .count();
            if removed_pub > 0 {
                findings.push(
                    Finding::new(
                        "CASSANDRA_PUBLIC_API_SIGNATURE_CHANGE",
                        FindingSeverity::High,
                        format!(
                            "Modified or removed {} public function signature(s) in '{}'",
                            removed_pub, file.path
                        ),
                    )
                    .with_location(file.path)
                    .with_recommendation(
                        "Verify all downstream callers and workspace crates compile.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #15 ANANKE BIND — Dependency Lock & License-Debt Auditor.
/// Flags unpinned dependency specs (`*`, loose `git` without rev) and lockfile churn.
pub struct AnankeBind;

impl PanoptikonModule for AnankeBind {
    fn id(&self) -> ModuleId {
        ModuleId::AnankeBind
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for file in ctx.parsed_diff() {
            let is_manifest = file.path.ends_with("Cargo.toml")
                || file.path.ends_with("package.json")
                || file.path.ends_with("pubspec.yaml");
            if is_manifest {
                for line in &file.added_lines {
                    let t = line.trim();
                    if t.contains("\"*\"") || t.contains("'*'") || t.contains(": \"latest\"") {
                        findings.push(
                            Finding::new(
                                "ANANKE_UNPINNED_DEPENDENCY",
                                FindingSeverity::Critical,
                                format!(
                                    "Unpinned wildcard/latest dependency in '{}': {}",
                                    file.path, t
                                ),
                            )
                            .with_location(file.path.clone())
                            .with_recommendation("Pin dependencies to explicit SemVer versions."),
                        );
                    }
                    if t.contains("git = ") && !t.contains("rev = ") && !t.contains("tag = ") {
                        findings.push(
                            Finding::new(
                                "ANANKE_UNPINNED_GIT_DEP",
                                FindingSeverity::High,
                                format!(
                                    "Git dependency without pinned rev/tag in '{}': {}",
                                    file.path, t
                                ),
                            )
                            .with_location(file.path.clone())
                            .with_recommendation(
                                "Pin git dependencies to an immutable commit rev or tag.",
                            ),
                        );
                    }
                }
            }
            if file.path.ends_with("Cargo.lock") && file.added_lines.len() > 250 {
                findings.push(
                    Finding::new(
                        "ANANKE_LOCKFILE_CHURN",
                        FindingSeverity::Warn,
                        format!(
                            "Large Cargo.lock churn ({} added lines) detected",
                            file.added_lines.len()
                        ),
                    )
                    .with_location(file.path)
                    .with_recommendation(
                        "Confirm dependency upgrades were intentional and audited.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}
