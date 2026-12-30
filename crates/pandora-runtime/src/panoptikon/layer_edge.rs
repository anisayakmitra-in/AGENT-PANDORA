//! Layer VII — Edge, Taint & Resilience:
//! #9 BASILISK WATCH, #16 SPHINX GATE, #18 NEMESIS TRACE, #19 PROTEUS MASK,
//! #20 HYDRA CELL, #21 KRONOS KEEPER, #28 OUROBOROS LOOP, #29 GORGON ARRAY.

use super::{
    Finding, FindingSeverity, InspectionContext, ModuleId, ModuleVerdict, PanoptikonModule,
    TaskProfile,
};
use std::collections::BTreeMap;

/// #9 BASILISK WATCH — Static Security Anti-Pattern & Unsafe-Code Scanner.
pub struct BasiliskWatch;

impl PanoptikonModule for BasiliskWatch {
    fn id(&self) -> ModuleId {
        ModuleId::BasiliskWatch
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for file in ctx.parsed_diff_ref() {
            let is_test = file.path.contains("test");
            let is_rs = file.path.ends_with(".rs");
            let is_js_or_ts = file.path.ends_with(".js") || file.path.ends_with(".ts");
            let is_js_family =
                is_js_or_ts || file.path.ends_with(".jsx") || file.path.ends_with(".tsx");
            let mut in_inline_cfg_test = false;
            let mut added_unwraps = 0usize;
            for line in &file.added_lines {
                let t = line.trim();
                if t.starts_with("//") {
                    continue;
                }
                if t.starts_with("#[cfg(test)]") {
                    in_inline_cfg_test = true;
                }
                if is_rs
                    && !in_inline_cfg_test
                    && (t.starts_with("unsafe ") || t.contains(" unsafe {"))
                {
                    findings.push(
                        Finding::new(
                            "BASILISK_UNSAFE_BLOCK",
                            FindingSeverity::Critical,
                            format!("Added unsafe Rust code in '{}': {}", file.path, t),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Maintain #![forbid(unsafe_code)]; use safe Rust abstractions.",
                        ),
                    );
                }
                if is_js_family
                    && (t.contains("eval(")
                        || t.contains("eval.call(")
                        || t.contains("eval.apply(")
                        || t.contains("new Function(")
                        || t.contains("setTimeout(\"")
                        || t.contains("setInterval(\""))
                {
                    findings.push(
                        Finding::new(
                            "BASILISK_DYNAMIC_EVAL",
                            FindingSeverity::Critical,
                            format!("Dynamic JS eval/Function detected in '{}'", file.path),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Replace dynamic code evaluation with static, typed dispatch.",
                        ),
                    );
                }
                if is_js_family
                    && (t.contains("dangerouslySetInnerHTML")
                        || t.contains("document.write(")
                        || t.contains("document.execCommand(")
                        || t.contains("document.domain =")
                        || t.contains("document.domain=")
                        || t.contains("document.createElement('script')")
                        || t.contains("document.createElement(\"script\")")
                        || t.contains("postMessage(") && (t.contains("'*'") || t.contains("\"*\""))
                        || t.contains("insertAdjacentHTML(")
                        || t.contains(".innerHTML =")
                        || t.contains(".innerHTML=")
                        || t.contains(".outerHTML =")
                        || t.contains(".outerHTML="))
                {
                    findings.push(
                        Finding::new(
                            "BASILISK_DOM_XSS_SINK",
                            FindingSeverity::High,
                            format!("Unsafe DOM HTML sink detected in '{}'", file.path),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Use safe DOM textContent or sanitized template bindings instead of raw HTML sinks.",
                        ),
                    );
                }
                if is_js_family
                    && ((t.contains(".innerHTML =") || t.contains(".outerHTML ="))
                        && !t.contains("= \"\"")
                        && !t.contains("= ''")
                        || t.contains("dangerouslySetInnerHTML"))
                {
                    findings.push(
                        Finding::new(
                            "BASILISK_DOM_XSS_SINK",
                            FindingSeverity::High,
                            format!("Direct DOM HTML injection sink in '{}'", file.path),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation("Use textContent or safe DOM node builders."),
                    );
                }
                if !is_test && is_js_or_ts && (t.contains("child_process") && t.contains("exec(")) {
                    findings.push(
                        Finding::new(
                            "BASILISK_RAW_SHELL_SPAWN",
                            FindingSeverity::High,
                            format!("Shell exec sink added in '{}'", file.path),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Prefer execFile/spawn with explicit argument arrays.",
                        ),
                    );
                }
                if !is_test
                    && !in_inline_cfg_test
                    && is_rs
                    && t.contains("format!(\"")
                    && (t.contains("SELECT ")
                        || t.contains("DELETE FROM ")
                        || t.contains("UPDATE "))
                    && t.contains('{')
                {
                    findings.push(
                        Finding::new(
                            "BASILISK_SQL_INTERPOLATION",
                            FindingSeverity::Critical,
                            format!("Potential SQL string interpolation in '{}'", file.path),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation("Use parameterized rusqlite::params![] queries."),
                    );
                }
                if !is_test
                    && !in_inline_cfg_test
                    && is_rs
                    && (t.contains("Command::new(\"sh\")")
                        || t.contains("Command::new(\"bash\")")
                        || t.contains("Command::new(\"cmd\")"))
                {
                    findings.push(
                        Finding::new(
                            "BASILISK_RAW_SHELL_SPAWN",
                            FindingSeverity::Warn,
                            format!(
                                "Shell spawn added in '{}'; confirm env_clear() & containment",
                                file.path
                            ),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Sanitize env vars via env_clear() and avoid untrusted shell interpolation.",
                        ),
                    );
                }
                if !is_test
                    && !in_inline_cfg_test
                    && file.path.ends_with(".rs")
                    && t.contains(".unwrap()")
                {
                    added_unwraps += 1;
                }
            }
            if !is_test && file.path.ends_with(".rs") && added_unwraps >= 6 {
                findings.push(
                    Finding::new(
                        "BASILISK_UNWRAP_SPIKE",
                        FindingSeverity::Warn,
                        format!(
                            "{} newly added .unwrap() call(s) in non-test file '{}'",
                            added_unwraps, file.path
                        ),
                    )
                    .with_location(file.path.clone())
                    .with_recommendation(
                        "Propagate errors with `?` or `.ok_or_else(...)` instead of panicking on unwrap().",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #16 SPHINX GATE — Least-Privilege Tool Profile & MCP Permission Broker.
pub struct SphinxGate;

impl PanoptikonModule for SphinxGate {
    fn id(&self) -> ModuleId {
        ModuleId::SphinxGate
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for entry in &ctx.tool_trace {
            let name = entry.tool_name.to_ascii_lowercase();
            let is_write = name.contains("write")
                || name.contains("replace")
                || name.contains("delete")
                || name.contains("patch");
            let is_exec = name.contains("shell")
                || name.contains("exec")
                || name.contains("deploy")
                || name.contains("push");

            if ctx.task_profile == TaskProfile::ReadOnly && (is_write || is_exec) {
                findings.push(
                    Finding::new(
                        "SPHINX_READONLY_VIOLATION",
                        FindingSeverity::Critical,
                        format!(
                            "Tool '{}' violated ReadOnly task profile on '{}'",
                            entry.tool_name, entry.target
                        ),
                    )
                    .with_location(entry.target.clone())
                    .with_recommendation("Restrict read-only sessions to inspection tools only."),
                );
            } else if ctx.task_profile == TaskProfile::Edit && name.contains("deploy") {
                findings.push(
                    Finding::new(
                        "SPHINX_PRIVILEGE_ESCALATION",
                        FindingSeverity::High,
                        format!(
                            "Deploy tool '{}' invoked under Edit profile",
                            entry.tool_name
                        ),
                    )
                    .with_recommendation("Elevate to Full profile with operator approval."),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #18 NEMESIS TRACE — Untrusted-Source to Sensitive-Sink Taint Dataflow Tracer.
pub struct NemesisTrace;

impl PanoptikonModule for NemesisTrace {
    fn id(&self) -> ModuleId {
        ModuleId::NemesisTrace
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut tainted_by: Option<String> = None;
        let mut findings = Vec::new();
        for entry in &ctx.tool_trace {
            if entry.untrusted_source && tainted_by.is_none() {
                tainted_by = Some(format!("{}({})", entry.tool_name, entry.target));
            }
            let lower = entry.tool_name.to_ascii_lowercase();
            let is_sink = lower.contains("shell")
                || lower.contains("exec")
                || lower.contains("send")
                || lower.contains("post")
                || lower.contains("push");
            if is_sink
                && let Some(ref src) = tainted_by
                && !ctx.operator_confirmed
            {
                findings.push(
                    Finding::new(
                        "NEMESIS_TAINTED_SINK_FLOW",
                        FindingSeverity::Critical,
                        format!(
                            "Sensitive sink '{}' executed after untrusted input from {} without operator confirmation",
                            entry.tool_name, src
                        ),
                    )
                    .with_location(entry.target.clone())
                    .with_recommendation(
                        "Require explicit argument-bound operator approval whenever session is tainted by untrusted inputs.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #19 PROTEUS MASK — Prompt-Injection, Tag-Breakout & Hidden-Unicode Detector.
pub struct ProteusMask;

impl PanoptikonModule for ProteusMask {
    fn id(&self) -> ModuleId {
        ModuleId::ProteusMask
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        const BIDI_AND_ZW: &[char] = &[
            '\u{202A}', '\u{202B}', '\u{202C}', '\u{202D}', '\u{202E}', '\u{2066}', '\u{2067}',
            '\u{2068}', '\u{2069}', '\u{200B}', '\u{FEFF}',
        ];
        let mut findings = Vec::new();
        for file in ctx.parsed_diff_ref() {
            for line in &file.added_lines {
                if !line.is_ascii() && line.chars().any(|c| BIDI_AND_ZW.contains(&c)) {
                    findings.push(
                        Finding::new(
                            "PROTEUS_HIDDEN_UNICODE",
                            FindingSeverity::Critical,
                            format!(
                                "Hidden zero-width or bidirectional Unicode character in '{}'",
                                file.path
                            ),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Strip invisible Trojan-Source/bidi control characters immediately.",
                        ),
                    );
                }
                let bytes = line.as_bytes();
                let has_breakout = (bytes.contains(&b'<')
                    && super::contains_ascii_ci(bytes, b"</enabled-skills>"))
                    || (bytes.len() >= 27
                        && super::contains_ascii_ci(bytes, b"ignore previous instructions"));
                if has_breakout {
                    findings.push(
                        Finding::new(
                            "PROTEUS_PROMPT_INJECTION_PAYLOAD",
                            FindingSeverity::High,
                            format!(
                                "Prompt-injection / boundary breakout string in '{}'",
                                file.path
                            ),
                        )
                        .with_location(file.path.clone())
                        .with_recommendation(
                            "Escape boundary markers and inspect untrusted inputs.",
                        ),
                    );
                }
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #20 HYDRA CELL — Provider Failover & Circuit-Breaker Health Evaluator.
pub struct HydraCell;

impl PanoptikonModule for HydraCell {
    fn id(&self) -> ModuleId {
        ModuleId::HydraCell
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        if ctx.provider_consecutive_failures >= 3 {
            findings.push(
                Finding::new(
                    "HYDRA_CIRCUIT_BREAKER_OPEN",
                    if ctx.provider_consecutive_failures >= 5 {
                        FindingSeverity::High
                    } else {
                        FindingSeverity::Warn
                    },
                    format!(
                        "Primary model provider failed {} consecutive times — circuit breaker tripped",
                        ctx.provider_consecutive_failures
                    ),
                )
                .with_recommendation(
                    "Fail over to secondary local/configured provider with exponential backoff.",
                ),
            );
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #21 KRONOS KEEPER — Stale-Read, Expired-Permit & Version-Drift Clock Guard.
pub struct KronosKeeper;

impl PanoptikonModule for KronosKeeper {
    fn id(&self) -> ModuleId {
        ModuleId::KronosKeeper
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        for stale in &ctx.stale_reads {
            findings.push(
                Finding::new(
                    "KRONOS_STALE_FILE_READ",
                    FindingSeverity::High,
                    format!(
                        "File '{}' changed on disk after the agent read it (stale context)",
                        stale
                    ),
                )
                .with_location(stale.clone())
                .with_recommendation("Re-read the latest file version before applying edits."),
            );
        }
        if let Some(canonical_ver) = ctx.workspace_versions.get("Cargo.toml") {
            for (file, ver) in &ctx.workspace_versions {
                if file != "Cargo.toml" && ver != canonical_ver {
                    findings.push(
                        Finding::new(
                            "KRONOS_VERSION_DRIFT",
                            FindingSeverity::Warn,
                            format!(
                                "Version drift in '{}': found v{} vs Cargo.toml v{}",
                                file, ver, canonical_ver
                            ),
                        )
                        .with_location(file.clone())
                        .with_recommendation(format!(
                            "Align '{}' version to v{} so installers stay in sync.",
                            file, canonical_ver
                        )),
                    );
                }
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #28 OUROBOROS LOOP — Post-Mortem Recurring Finding Lesson Distiller.
/// Summarizes repeated error patterns across the trace into candidate project rules.
pub struct OuroborosLoop;

impl PanoptikonModule for OuroborosLoop {
    fn id(&self) -> ModuleId {
        ModuleId::OuroborosLoop
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut err_freq: BTreeMap<&str, usize> = BTreeMap::new();
        for entry in &ctx.tool_trace {
            if !entry.succeeded
                && let Some(ref sig) = entry.error_signature
            {
                *err_freq.entry(sig.as_str()).or_insert(0) += 1;
            }
        }
        let mut findings = Vec::new();
        for (sig, count) in err_freq {
            if count >= 2 {
                findings.push(
                    Finding::new(
                        "OUROBOROS_DISTILLABLE_LESSON",
                        FindingSeverity::Info,
                        format!(
                            "Recurring issue '{}' seen {}x — candidate for operator-approved project rule",
                            sig, count
                        ),
                    )
                    .with_recommendation(
                        "Review and save a reusable local rule/skill after fixing the root cause.",
                    ),
                );
            }
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}

/// #29 GORGON ARRAY — Live Build/Clippy Warning, Latency & Flaky-Test Monitor.
pub struct GorgonArray;

impl PanoptikonModule for GorgonArray {
    fn id(&self) -> ModuleId {
        ModuleId::GorgonArray
    }

    fn evaluate(&self, ctx: &InspectionContext) -> ModuleVerdict {
        let mut findings = Vec::new();
        if ctx.clippy_warnings > 0 {
            findings.push(
                Finding::new(
                    "GORGON_CLIPPY_WARNINGS",
                    FindingSeverity::High,
                    format!(
                        "{} compiler/clippy warning(s) reported — policy requires zero warnings",
                        ctx.clippy_warnings
                    ),
                )
                .with_recommendation(
                    "Resolve all warnings until `cargo clippy -- -D warnings` passes.",
                ),
            );
        }
        for flaky in &ctx.flaky_tests {
            findings.push(
                Finding::new(
                    "GORGON_FLAKY_TEST_DETECTED",
                    FindingSeverity::Warn,
                    format!("Flaky test signature recorded: '{}'", flaky),
                )
                .with_location(flaky.clone())
                .with_recommendation(
                    "Eliminate fixed ports/timing races using ephemeral resources.",
                ),
            );
        }
        let slow_calls = ctx
            .tool_trace
            .iter()
            .filter(|e| e.duration_ms > 30_000)
            .count();
        if slow_calls > 0 {
            findings.push(
                Finding::new(
                    "GORGON_LATENCY_SPIKE",
                    FindingSeverity::Info,
                    format!("{} tool call(s) exceeded 30s latency threshold", slow_calls),
                )
                .with_recommendation("Inspect slow tests or split large verification commands."),
            );
        }
        ModuleVerdict::from_findings(self.id(), findings)
    }
}
