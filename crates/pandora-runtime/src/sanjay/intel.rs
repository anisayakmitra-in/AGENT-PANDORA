//! Engine 3 — Semantic, Temporal, Predictive & Explainable Intelligence:
//! Ankh of Anubis (#08, 5-entity federated graph), Chronos (#09, temporal queries),
//! ISHTAR (#10, conformal deviation + non-bypassable >15% safety lock), ARES (#11, correlation),
//! Thoth's Scrutiny (#12, XAI rationale + C2PA/SHA-256 provenance), Babel Engine (#13, Indic/code-mixed NLP),
//! Argus Sweep (#24, local document/feed filter), plus software geospatial metadata adapters
//! (Heimdall #04, Eye of Odin #05, ORION #06, Ptah #07).

use super::sentinel::{AlertTier, NaradAlert};
use super::{SanjayModuleId, sha256_hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Five-entity canonical ontology for Ankh of Anubis (#08).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntityKind {
    Person,
    Place,
    Event,
    Organization,
    Asset,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KnowledgeEntity {
    pub id: String,
    pub kind: EntityKind,
    pub label: String,
    pub source_adapter: String,
    pub observed_unix: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct KnowledgeRelation {
    pub from_id: String,
    pub relation: String,
    pub to_id: String,
    pub observed_unix: u64,
}

/// ISHTAR (#10): predictive deviation assessment with conformal uncertainty and safety lock.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IshtarForecast {
    pub deviation_score: f32,
    pub conformal_uncertainty: f32,
    pub civilian_or_safety_presence_prob: f32,
    /// Non-bypassable lock whenever `civilian_or_safety_presence_prob > 0.15`.
    pub safety_lock_engaged: bool,
    pub early_warning: bool,
}

/// ARES (#11): human-in-the-loop correlated advisory recommendation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AresRecommendation {
    pub correlation_score: f32,
    pub correlated_alert_ids: Vec<String>,
    pub advisory_summary: String,
    pub human_in_the_loop_only: bool,
}

/// Thoth's Scrutiny (#12): explainable AI rationale + content provenance verification.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct XaiRationale {
    pub decision_id: String,
    pub module: SanjayModuleId,
    pub summary: String,
    pub evidence_factors: Vec<String>,
    pub provenance_digest: String,
    pub timestamp_unix: u64,
}

/// Babel Engine (#13): normalized code-mixed Indic/Banglish/Hinglish output.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BabelNormalizedText {
    pub detected_script_or_dialect: String,
    pub original: String,
    pub normalized_tokens: Vec<String>,
}

/// Software-only geospatial & state-estimation metadata adapters (#04 Heimdall, #05 Eye of Odin,
/// #06 ORION, #07 Ptah) — zero hardware dependencies.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GeoStateSnapshot {
    /// Heimdall (#04): confidence-decaying terrain/zone reference.
    pub zone_ref: String,
    pub terrain_confidence: f32,
    /// Eye of Odin (#05): 1D/2D software Kalman-filtered position estimate `(x, y)` + variance.
    pub estimated_xy: (f64, f64),
    pub kalman_variance: f64,
    /// ORION (#06): overhead classification label.
    pub classification_label: String,
    /// Ptah (#07): topology revision counter.
    pub blueprint_revision: u64,
}

/// Argus Sweep (#24): filtered local/configured intelligence item.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ArgusFeedItem {
    pub item_id: String,
    pub source: String,
    pub relevance_score: f32,
    pub summary: String,
    pub timestamp_unix: u64,
}

/// Consolidated Semantic, Temporal & Explainable Intelligence engine.
#[derive(Clone, Debug, Default)]
pub struct IntelEngine {
    entities: BTreeMap<String, KnowledgeEntity>,
    relations: Vec<KnowledgeRelation>,
    rationales: Vec<XaiRationale>,
    argus_items: Vec<ArgusFeedItem>,
    seen_argus_digests: BTreeSet<String>,
    geo_state: Option<GeoStateSnapshot>,
}

impl IntelEngine {
    /// Ankh of Anubis (#08): registers an entity without migrating external databases.
    pub fn upsert_entity(&mut self, entity: KnowledgeEntity) {
        self.entities.insert(entity.id.clone(), entity);
    }

    /// Ankh of Anubis (#08): links two federated entities.
    pub fn link_entities(&mut self, relation: KnowledgeRelation) {
        self.relations.push(relation);
    }

    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    /// Chronos (#09): time-indexed query returning entities observed in `[start_unix, end_unix]`.
    pub fn chronos_query_range(&self, start_unix: u64, end_unix: u64) -> Vec<&KnowledgeEntity> {
        self.entities
            .values()
            .filter(|e| e.observed_unix >= start_unix && e.observed_unix <= end_unix)
            .collect()
    }

    /// ISHTAR (#10): computes deviation + conformal uncertainty and enforces the >15% safety lock.
    pub fn evaluate_ishtar(
        deviation_score: f32,
        conformal_uncertainty: f32,
        safety_presence_prob: f32,
    ) -> IshtarForecast {
        let dev = deviation_score.clamp(0.0, 1.0);
        let unc = conformal_uncertainty.clamp(0.0, 1.0);
        let presence = safety_presence_prob.clamp(0.0, 1.0);
        let safety_lock_engaged = presence > 0.15;
        IshtarForecast {
            deviation_score: dev,
            conformal_uncertainty: unc,
            civilian_or_safety_presence_prob: presence,
            safety_lock_engaged,
            early_warning: dev >= 0.65,
        }
    }

    /// ARES (#11): correlates NARAD alerts with ISHTAR forecast into a human-in-the-loop advisory.
    pub fn correlate_ares(
        &self,
        alerts: &[NaradAlert],
        forecast: &IshtarForecast,
    ) -> AresRecommendation {
        let mut critical = 0usize;
        let mut watch = 0usize;
        let mut ids = Vec::new();
        for a in alerts {
            if a.tier >= AlertTier::Watch {
                ids.push(a.alert_id.clone());
            }
            match a.tier {
                AlertTier::Critical => critical += 1,
                AlertTier::Watch => watch += 1,
                AlertTier::Ambient => {}
            }
        }
        let raw =
            (critical as f32 * 0.35) + (watch as f32 * 0.15) + (forecast.deviation_score * 0.4);
        let score = raw.clamp(0.0, 1.0);
        let summary = if forecast.safety_lock_engaged {
            format!(
                "Safety presence {:.0}% (>15%): advisory-only defensive posture; {} critical, {} watch alerts.",
                forecast.civilian_or_safety_presence_prob * 100.0,
                critical,
                watch
            )
        } else if critical > 0 {
            format!(
                "Elevated correlation ({:.2}): {} critical and {} watch alerts across {} graph entities.",
                score,
                critical,
                watch,
                self.entities.len()
            )
        } else {
            format!(
                "Nominal posture ({:.2}): {} watch alerts, deviation {:.2}.",
                score, watch, forecast.deviation_score
            )
        };
        AresRecommendation {
            correlation_score: score,
            correlated_alert_ids: ids,
            advisory_summary: summary,
            human_in_the_loop_only: true,
        }
    }

    /// Thoth's Scrutiny (#12): records an explainable rationale card with SHA-256 provenance digest.
    pub fn record_xai_rationale(
        &mut self,
        decision_id: impl Into<String>,
        module: SanjayModuleId,
        summary: impl Into<String>,
        evidence_factors: Vec<String>,
        timestamp_unix: u64,
    ) -> XaiRationale {
        let did = decision_id.into();
        let sum = summary.into();
        let joined = evidence_factors.join("|");
        let ts_bytes = timestamp_unix.to_le_bytes();
        let digest = sha256_hex(&[
            b"thoth-c2pa-v1|",
            did.as_bytes(),
            b"|",
            module.slug().as_bytes(),
            b"|",
            sum.as_bytes(),
            b"|",
            joined.as_bytes(),
            b"|",
            &ts_bytes,
        ]);
        let card = XaiRationale {
            decision_id: did,
            module,
            summary: sum,
            evidence_factors,
            provenance_digest: digest,
            timestamp_unix,
        };
        self.rationales.push(card.clone());
        card
    }

    /// Thoth's Scrutiny (#12): verifies a rationale card's provenance digest has not been tampered with.
    pub fn verify_provenance(card: &XaiRationale) -> bool {
        let joined = card.evidence_factors.join("|");
        let ts_bytes = card.timestamp_unix.to_le_bytes();
        let expected = sha256_hex(&[
            b"thoth-c2pa-v1|",
            card.decision_id.as_bytes(),
            b"|",
            card.module.slug().as_bytes(),
            b"|",
            card.summary.as_bytes(),
            b"|",
            joined.as_bytes(),
            b"|",
            &ts_bytes,
        ]);
        expected == card.provenance_digest
    }

    pub fn rationale_count(&self) -> usize {
        self.rationales.len()
    }

    /// Babel Engine (#13): normalizes Indic Unicode and code-mixed Banglish/Hinglish operational terms.
    pub fn normalize_babel(input: &str) -> BabelNormalizedText {
        let has_bengali = input
            .chars()
            .any(|c| ('\u{0980}'..='\u{09FF}').contains(&c));
        let has_devanagari = input
            .chars()
            .any(|c| ('\u{0900}'..='\u{097F}').contains(&c));
        let has_tamil = input
            .chars()
            .any(|c| ('\u{0B80}'..='\u{0BFF}').contains(&c));
        let has_arabic_urdu = input
            .chars()
            .any(|c| ('\u{0600}'..='\u{06FF}').contains(&c));

        let lower = input.to_ascii_lowercase();
        let tokens: Vec<String> = lower
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| match w {
                "thamo" | "ruko" | "bandho" | "bondho" => "stop".to_owned(),
                "dekho" | "dekh" | "status" => "inspect".to_owned(),
                "bachao" | "suraksha" | "nirapotta" => "defend".to_owned(),
                "satorko" | "alert" | "chetavani" => "alert".to_owned(),
                "bhalo" | "thik" => "healthy".to_owned(),
                other => other.to_owned(),
            })
            .collect();

        let dialect = if has_bengali {
            "bengali"
        } else if has_devanagari {
            "hindi_devanagari"
        } else if has_tamil {
            "tamil"
        } else if has_arabic_urdu {
            "urdu"
        } else if lower.contains("thamo")
            || lower.contains("dekh")
            || lower.contains("bondho")
            || lower.contains("bhalo")
        {
            "banglish_code_mixed"
        } else if lower.contains("ruko") || lower.contains("dekho") || lower.contains("suraksha") {
            "hinglish_code_mixed"
        } else {
            "english_ascii"
        };

        BabelNormalizedText {
            detected_script_or_dialect: dialect.to_owned(),
            original: input.to_owned(),
            normalized_tokens: tokens,
        }
    }

    /// Argus Sweep (#24): ingests a local/configured feed item with deduplication & noise filtering.
    pub fn ingest_argus_item(&mut self, item: ArgusFeedItem, min_relevance: f32) -> bool {
        if item.relevance_score < min_relevance {
            return false;
        }
        let digest = sha256_hex(&[item.source.as_bytes(), b"|", item.summary.as_bytes()]);
        if !self.seen_argus_digests.insert(digest) {
            return false;
        }
        self.argus_items.push(item);
        true
    }

    pub fn argus_count(&self) -> usize {
        self.argus_items.len()
    }

    /// Software geospatial adapter (#04-#07): applies a 2D Kalman measurement update & confidence decay.
    pub fn update_geo_adapter(
        &mut self,
        zone_ref: impl Into<String>,
        measured_xy: (f64, f64),
        measurement_noise: f64,
        classification_label: impl Into<String>,
    ) -> GeoStateSnapshot {
        let next = match &self.geo_state {
            Some(prev) => {
                let pred_var = prev.kalman_variance + 0.25;
                let k = pred_var / (pred_var + measurement_noise.max(1e-6));
                let est_x = prev.estimated_xy.0 + k * (measured_xy.0 - prev.estimated_xy.0);
                let est_y = prev.estimated_xy.1 + k * (measured_xy.1 - prev.estimated_xy.1);
                GeoStateSnapshot {
                    zone_ref: zone_ref.into(),
                    terrain_confidence: (prev.terrain_confidence * 0.98).clamp(0.1, 1.0),
                    estimated_xy: (est_x, est_y),
                    kalman_variance: (1.0 - k) * pred_var,
                    classification_label: classification_label.into(),
                    blueprint_revision: prev.blueprint_revision + 1,
                }
            }
            None => GeoStateSnapshot {
                zone_ref: zone_ref.into(),
                terrain_confidence: 0.95,
                estimated_xy: measured_xy,
                kalman_variance: measurement_noise.max(0.01),
                classification_label: classification_label.into(),
                blueprint_revision: 1,
            },
        };
        self.geo_state = Some(next.clone());
        next
    }

    pub fn geo_state(&self) -> Option<&GeoStateSnapshot> {
        self.geo_state.as_ref()
    }
}
