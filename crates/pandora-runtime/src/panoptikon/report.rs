//! Reporting, 8-layer risk matrix, SARIF 2.1.0, and Markdown exporters for PANOPTIKON.

use super::{FindingSeverity, ModuleId, PanoptikonLayer, PanoptikonReport, VerdictStatus};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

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
                let location_uri = f
                    .location
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Cargo.toml");
                let item = json!({
                    "ruleId": rule_id,
                    "level": level,
                    "message": {
                        "text": format!("[{}] {}", f.code, f.message),
                    },
                    "locations": [{
                        "physicalLocation": {
                            "artifactLocation": { "uri": location_uri }
                        }
                    }],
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
}
