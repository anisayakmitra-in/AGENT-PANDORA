//! Reporting, 8-layer risk matrix, SARIF 2.1.0, and Markdown exporters for PANOPTIKON.

use super::{FindingSeverity, ModuleId, PanoptikonLayer, PanoptikonReport, VerdictStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

/// Per-layer health aggregation across the 8 PANOPTIKON architectural layers.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct LayerSummary {
    pub layer: PanoptikonLayer,
    pub label: String,
    pub total: usize,
    pub passed: usize,
    pub warned: usize,
    pub blocked: usize,
    pub min_score: u16,
}

const ALL_LAYERS: [PanoptikonLayer; 8] = [
    PanoptikonLayer::VerificationCalibration,
    PanoptikonLayer::TruthSpecIntegrity,
    PanoptikonLayer::DriftLoopHygiene,
    PanoptikonLayer::ExecutionGuardrails,
    PanoptikonLayer::SecretsContinuity,
    PanoptikonLayer::ImpactEnforcement,
    PanoptikonLayer::EdgeTaintResilience,
    PanoptikonLayer::ApexCrown,
];

fn normalize_sarif_uri(raw: Option<&str>) -> String {
    let mut s = raw.unwrap_or("").trim().replace('\\', "/");
    // Strip Windows drive prefix like "C:/..."
    if s.len() >= 2 && s.as_bytes()[0].is_ascii_alphabetic() && s.as_bytes()[1] == b':' {
        s = s[2..].to_owned();
    }
    loop {
        let next = s
            .strip_prefix('/')
            .or_else(|| s.strip_prefix("./"))
            .map(ToOwned::to_owned);
        match next {
            Some(trimmed) => s = trimmed,
            None => break,
        }
    }
    let clean_segments: Vec<&str> = s
        .split('/')
        .filter(|seg| !seg.is_empty() && *seg != "." && *seg != "..")
        .collect();
    if clean_segments.is_empty() {
        return "Cargo.toml".to_owned();
    }
    let joined = clean_segments.join("/");
    let mut encoded = String::with_capacity(joined.len());
    for b in joined.bytes() {
        match b {
            b' ' => encoded.push_str("%20"),
            b'#' => encoded.push_str("%23"),
            b'?' => encoded.push_str("%3F"),
            b'%' => encoded.push_str("%25"),
            c if c.is_ascii_control() => {}
            c => encoded.push(c as char),
        }
    }
    if encoded.is_empty() {
        "Cargo.toml".to_owned()
    } else {
        encoded
    }
}

fn sarif_fingerprint(rule_id: &str, code: &str, uri: &str, idx: usize, message: &str) -> String {
    let mut h = Sha256::new();
    h.update(rule_id.as_bytes());
    h.update(b"|");
    h.update(code.as_bytes());
    h.update(b"|");
    h.update(uri.as_bytes());
    h.update(b"|");
    h.update(idx.to_string().as_bytes());
    h.update(b"|");
    h.update(message.as_bytes());
    let digest = h.finalize();
    pandora_types::encode_hex_lower(&digest[..16])
}

impl PanoptikonReport {
    /// Computes an ordered 8-layer health summary across all 31 modules.
    pub fn compute_layer_summaries(verdicts: &[super::ModuleVerdict]) -> Vec<LayerSummary> {
        ALL_LAYERS
            .iter()
            .map(|&layer| {
                let mut total = 0usize;
                let mut passed = 0usize;
                let mut warned = 0usize;
                let mut blocked = 0usize;
                let mut min_score = 1000_u16;
                for v in verdicts {
                    if v.module_id.layer() == layer {
                        total += 1;
                        min_score = min_score.min(v.score);
                        match v.status {
                            VerdictStatus::Pass => passed += 1,
                            VerdictStatus::Warn => warned += 1,
                            VerdictStatus::Block => blocked += 1,
                        }
                    }
                }
                LayerSummary {
                    layer,
                    label: layer.label().to_owned(),
                    total,
                    passed,
                    warned,
                    blocked,
                    min_score,
                }
            })
            .collect()
    }

    /// Exports this report as a valid SARIF 2.1.0 JSON object for GitHub Code Scanning / CI.
    /// Every result is guaranteed to carry a normalized `locations` entry and `partialFingerprints`.
    pub fn to_sarif_json(&self) -> Value {
        let rules: Vec<Value> = ModuleId::ALL
            .iter()
            .map(|m| {
                json!({
                    "id": format!("PANOPTIKON-{:02}-{}", m.number(), m.slug()),
                    "name": m.code_name(),
                    "shortDescription": { "text": m.summary() },
                    "properties": {
                        "layer": m.layer().label(),
                        "moduleNumber": m.number(),
                    }
                })
            })
            .collect();

        let mut results = Vec::new();
        let mut occurrence_counts: std::collections::BTreeMap<(String, String, String), usize> =
            std::collections::BTreeMap::new();
        for v in &self.verdicts {
            let rule_id = format!("PANOPTIKON-{:02}-{}", v.number, v.module_id.slug());
            for f in &v.findings {
                if f.severity == FindingSeverity::Info {
                    continue;
                }
                let level = match f.severity {
                    FindingSeverity::Critical | FindingSeverity::High => "error",
                    FindingSeverity::Warn => "warning",
                    FindingSeverity::Info => "note",
                };
                let uri = normalize_sarif_uri(f.location.as_deref());
                let key = (rule_id.clone(), f.code.clone(), uri.clone());
                let occ = occurrence_counts.entry(key).or_insert(0);
                let occ_idx = *occ;
                *occ += 1;
                let fp = sarif_fingerprint(&rule_id, &f.code, &uri, occ_idx, &f.message);
                let item = json!({
                    "ruleId": rule_id,
                    "level": level,
                    "message": {
                        "text": format!("[{}] {}", f.code, f.message),
                    },
                    "locations": [{
                        "physicalLocation": {
                            "artifactLocation": { "uri": uri },
                            "region": { "startLine": 1 }
                        }
                    }],
                    "partialFingerprints": {
                        "primaryLocationLineHash": fp,
                    },
                    "properties": {
                        "module": v.name,
                        "layer": v.layer,
                        "findingCode": f.code,
                        "recommendation": f.recommendation,
                    }
                });
                results.push(item);
            }
        }

        json!({
            "$schema": "https://json.schemastore.org/sarif-2.1.0.json",
            "version": "2.1.0",
            "runs": [{
                "tool": {
                    "driver": {
                        "name": "AGENT-PANDORA PANOPTIKON",
                        "version": env!("CARGO_PKG_VERSION"),
                        "informationUri": "https://github.com/anisayakmitra-in/AGENT-PANDORA",
                        "rules": rules,
                    }
                },
                "properties": {
                    "panoptesScore": self.panoptes_score,
                    "suppressedCount": self.suppressed_count,
                },
                "results": results,
            }]
        })
    }

    /// Renders a self-contained Shields-style SVG badge summarizing the PANOPTIKON score & verdict.
    pub fn to_svg_badge(&self) -> String {
        let (status, color) = match self.overall_status {
            VerdictStatus::Pass => ("PASS", "#22C55E"),
            VerdictStatus::Warn => ("WARN", "#F59E0B"),
            VerdictStatus::Block => ("BLOCK", "#EF4444"),
        };
        let label = format!("{}/1000 {status}", self.panoptes_score);
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"212\" height=\"20\" role=\"img\" aria-label=\"PANOPTIKON: {label}\">\
             <rect width=\"92\" height=\"20\" rx=\"3\" fill=\"#1E1E21\"/>\
             <rect x=\"92\" width=\"120\" height=\"20\" rx=\"3\" fill=\"{color}\"/>\
             <rect x=\"89\" width=\"6\" height=\"20\" fill=\"{color}\"/>\
             <g fill=\"#FFFFFF\" text-anchor=\"middle\" font-family=\"system-ui,-apple-system,sans-serif\" font-size=\"11\" font-weight=\"600\">\
             <text x=\"46\" y=\"14\">PANOPTIKON</text>\
             <text x=\"152\" y=\"14\">{label}</text>\
             </g></svg>"
        )
    }

    /// Renders a compact 8-layer ASCII scorecard with progress bars for terminal output.
    pub fn to_scorecard_text(&self) -> String {
        let status = match self.overall_status {
            VerdictStatus::Pass => "PASS",
            VerdictStatus::Warn => "WARN",
            VerdictStatus::Block => "BLOCK",
        };
        let mut out = format!(
            "PANOPTIKON 8-Layer Scorecard — {status} | PANOPTES SCORE: {}/1000 ({} passed, {} warned, {} blocked{})\n",
            self.panoptes_score,
            self.passed,
            self.warned,
            self.blocked,
            if self.suppressed_count > 0 {
                format!(", {} suppressed", self.suppressed_count)
            } else {
                String::new()
            }
        );
        for ls in &self.layers {
            if ls.total == 0 {
                continue;
            }
            let filled = ((ls.min_score as usize) * 10) / 1000;
            let bar = format!(
                "{}{}",
                "#".repeat(filled.min(10)),
                "-".repeat(10usize.saturating_sub(filled.min(10)))
            );
            let tag = if ls.blocked > 0 {
                "BLOCK"
            } else if ls.warned > 0 {
                "WARN "
            } else {
                "PASS "
            };
            out.push_str(&format!(
                "  [{bar}] {tag} {:<28} {:>4}/1000  ({}/{} ok)\n",
                ls.label, ls.min_score, ls.passed, ls.total
            ));
        }
        out
    }

    /// Exports this report as a clean Markdown summary suitable for PR reviews and CI artifacts.
    pub fn to_markdown(&self) -> String {
        let status = match self.overall_status {
            VerdictStatus::Pass => "PASS",
            VerdictStatus::Warn => "WARN",
            VerdictStatus::Block => "BLOCK",
        };
        let suppressed_line = if self.suppressed_count > 0 {
            format!(
                "- **Suppressed:** `{}` finding(s) via `.panoptikonignore`\n",
                self.suppressed_count
            )
        } else {
            String::new()
        };
        let mut md = format!(
            "# PANOPTIKON Integrity Report — {status}\n\n\
             - **PANOPTES SCORE:** `{}/1000`\n\
             - **Modules:** `{}` total (`{}` passed, `{}` warned, `{}` blocked)\n\
             {suppressed_line}\n\
             ## 8-Layer Health Matrix\n\n\
             | Layer | Modules | Passed | Warned | Blocked | Min Score |\n\
             |---|---:|---:|---:|---:|---:|\n",
            self.panoptes_score, self.total_modules, self.passed, self.warned, self.blocked
        );
        for ls in &self.layers {
            md.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                ls.label, ls.total, ls.passed, ls.warned, ls.blocked, ls.min_score
            ));
        }

        let mut any_finding = false;
        md.push_str("\n## Findings\n\n");
        for v in &self.verdicts {
            for f in &v.findings {
                any_finding = true;
                let loc = f
                    .location
                    .as_deref()
                    .map(|l| format!(" (`{l}`)"))
                    .unwrap_or_default();
                md.push_str(&format!(
                    "- **[{:02} {}]** `{:?}` `{}`{}: {}\n",
                    v.number, v.name, f.severity, f.code, loc, f.message
                ));
                if let Some(ref rec) = f.recommendation {
                    md.push_str(&format!("  - *Fix:* {rec}\n"));
                }
            }
        }
        if !any_finding {
            md.push_str("No findings — all active PANOPTIKON checks passed cleanly.\n");
        }
        md
    }

    /// Returns `(info, warn, high, critical)` finding counts across all module verdicts.
    pub fn finding_counts_by_severity(&self) -> (usize, usize, usize, usize) {
        let mut info = 0usize;
        let mut warn = 0usize;
        let mut high = 0usize;
        let mut critical = 0usize;
        for v in &self.verdicts {
            for f in &v.findings {
                match f.severity {
                    FindingSeverity::Info => info += 1,
                    FindingSeverity::Warn => warn += 1,
                    FindingSeverity::High => high += 1,
                    FindingSeverity::Critical => critical += 1,
                }
            }
        }
        (info, warn, high, critical)
    }

    /// Returns all `High` and `Critical` findings paired with their emitting module verdict.
    pub fn blocking_findings(&self) -> Vec<(&super::ModuleVerdict, &super::Finding)> {
        let mut out = Vec::new();
        for v in &self.verdicts {
            for f in &v.findings {
                if matches!(
                    f.severity,
                    FindingSeverity::High | FindingSeverity::Critical
                ) {
                    out.push((v, f));
                }
            }
        }
        out
    }

    /// Looks up an 8-layer summary entry by layer slug (e.g. `"truth"`, `"apex"`).
    pub fn layer_by_slug(&self, slug: &str) -> Option<&LayerSummary> {
        let norm = slug.trim().to_ascii_lowercase();
        self.layers.iter().find(|l| l.layer.slug() == norm)
    }

    /// Returns `true` iff no modules warned or blocked.
    pub const fn is_clean(&self) -> bool {
        self.warned == 0 && self.blocked == 0
    }

    /// Returns the number of `Critical` findings across all module verdicts.
    pub fn critical_count(&self) -> usize {
        self.finding_counts_by_severity().3
    }

    /// Returns the number of `High` findings across all module verdicts.
    pub fn high_count(&self) -> usize {
        self.finding_counts_by_severity().2
    }
}
