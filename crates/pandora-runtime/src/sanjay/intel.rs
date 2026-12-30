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

impl BabelNormalizedText {
    /// Returns `true` if `normalized_tokens` contains the canonical `intent` (case-insensitive).
    pub fn has_intent(&self, intent: &str) -> bool {
        let target = intent.trim().to_ascii_lowercase();
        self.normalized_tokens
            .iter()
            .any(|t| t.eq_ignore_ascii_case(&target))
    }

    /// Returns `true` if the normalized command expresses a `stop` or `quarantine` halt intent.
    pub fn is_halt_intent(&self) -> bool {
        self.has_intent("stop") || self.has_intent("quarantine")
    }

    pub fn token_count(&self) -> usize {
        self.normalized_tokens.len()
    }

    pub fn is_empty(&self) -> bool {
        self.normalized_tokens.is_empty()
    }

    pub fn contains_any_intent(&self, intents: &[&str]) -> bool {
        intents.iter().any(|i| self.has_intent(i))
    }

    pub fn contains_all_intents(&self, intents: &[&str]) -> bool {
        !intents.is_empty() && intents.iter().all(|i| self.has_intent(i))
    }

    pub fn detected_language(&self) -> &str {
        &self.detected_script_or_dialect
    }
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

    /// Canonical list of languages, scripts, and code-mixed dialects supported by Babel Engine (#13).
    pub const fn supported_babel_languages() -> &'static [&'static str] {
        &[
            // Indian & South Asian scripts
            "bengali",
            "assamese_bengali",
            "hindi_devanagari",
            "marathi_devanagari",
            "nepali_devanagari",
            "punjabi_gurmukhi",
            "gujarati",
            "odia",
            "tamil",
            "telugu",
            "kannada",
            "malayalam",
            "urdu_arabic_pashto",
            "sinhala",
            // Global non-Latin scripts
            "cyrillic_russian_ukrainian",
            "japanese_kana",
            "korean_hangul",
            "chinese_cjk",
            "greek",
            "hebrew",
            "thai",
            "tibetan",
            "georgian",
            "armenian",
            "ethiopic_amharic",
            "myanmar_burmese",
            "khmer",
            // Romanized South Asian & global Latin-script languages
            "banglish_code_mixed",
            "hinglish_code_mixed",
            "punjabi_romanized",
            "tamil_romanized",
            "telugu_romanized",
            "kannada_romanized",
            "malayalam_romanized",
            "marathi_gujarati_romanized",
            "spanish",
            "french",
            "german",
            "portuguese",
            "italian",
            "indonesian_malay",
            "turkish",
            "vietnamese",
            "swahili",
            "english_ascii",
        ]
    }

    /// Babel Engine (#13): detects 35+ Indic, global Unicode, and Romanized/code-mixed languages
    /// and normalizes operational terms into canonical intents (`stop`, `inspect`, `defend`,
    /// `alert`, `healthy`, `rollback`, `approve`, `verify`, `quarantine`, `deploy`, `help`).
    pub fn normalize_babel(input: &str) -> BabelNormalizedText {
        let mut detected_script: Option<&'static str> = None;
        for c in input.chars() {
            let script = match c {
                '\u{0980}'..='\u{09FF}' => Some("bengali"),
                '\u{0900}'..='\u{097F}' => Some("hindi_devanagari"),
                '\u{0A00}'..='\u{0A7F}' => Some("punjabi_gurmukhi"),
                '\u{0A80}'..='\u{0AFF}' => Some("gujarati"),
                '\u{0B00}'..='\u{0B7F}' => Some("odia"),
                '\u{0B80}'..='\u{0BFF}' => Some("tamil"),
                '\u{0C00}'..='\u{0C7F}' => Some("telugu"),
                '\u{0C80}'..='\u{0CFF}' => Some("kannada"),
                '\u{0D00}'..='\u{0D7F}' => Some("malayalam"),
                '\u{0D80}'..='\u{0DFF}' => Some("sinhala"),
                '\u{0600}'..='\u{06FF}' => Some("urdu_arabic_pashto"),
                '\u{0400}'..='\u{04FF}' => Some("cyrillic_russian_ukrainian"),
                '\u{3040}'..='\u{30FF}' => Some("japanese_kana"),
                '\u{AC00}'..='\u{D7AF}' | '\u{1100}'..='\u{11FF}' => Some("korean_hangul"),
                '\u{4E00}'..='\u{9FFF}' => Some("chinese_cjk"),
                '\u{0370}'..='\u{03FF}' => Some("greek"),
                '\u{0590}'..='\u{05FF}' => Some("hebrew"),
                '\u{0E00}'..='\u{0E7F}' => Some("thai"),
                '\u{0F00}'..='\u{0FFF}' => Some("tibetan"),
                '\u{10A0}'..='\u{10FF}' => Some("georgian"),
                '\u{0530}'..='\u{058F}' => Some("armenian"),
                '\u{1200}'..='\u{137F}' => Some("ethiopic_amharic"),
                '\u{1000}'..='\u{109F}' => Some("myanmar_burmese"),
                '\u{1780}'..='\u{17FF}' => Some("khmer"),
                _ => None,
            };
            if let Some(s) = script {
                if s == "japanese_kana" {
                    detected_script = Some("japanese_kana");
                    break;
                }
                if detected_script.is_none() {
                    detected_script = Some(s);
                    if s != "chinese_cjk" {
                        break;
                    }
                }
            }
        }

        let lower = input.to_lowercase();
        let raw_tokens: Vec<&str> = lower
            .split(|c: char| {
                c.is_whitespace()
                    || c.is_ascii_punctuation()
                    || matches!(c, '।' | '॥' | '،' | '؛' | '؟' | '。' | '、' | '！' | '？')
            })
            .filter(|w| !w.is_empty())
            .collect();

        let tokens: Vec<String> = raw_tokens
            .iter()
            .map(|&w| match w {
                // STOP / HALT
                "thamo"
                | "bondho"
                | "bandho"
                | "ruko"
                | "band"
                | "ruk"
                | "rukjao"
                | "niruthu"
                | "aagu"
                | "nillu"
                | "nirthu"
                | "thamba"
                | "roko"
                | "detener"
                | "parar"
                | "arreter"
                | "arrêter"
                | "stopp"
                | "anhalten"
                | "ferma"
                | "berhenti"
                | "dur"
                | "dung"
                | "dừng"
                | "simama"
                | "থামো"
                | "বন্ধ"
                | "रुको"
                | "बंद"
                | "ਰੁਕੋ"
                | "રોકો"
                | "நிறுத்து"
                | "ఆగు"
                | "ನಿಲ್ಲು"
                | "നിർത്തുക"
                | "رکو"
                | "توقف"
                | "стоп"
                | "停止"
                | "止めて"
                | "중지" => "stop".to_owned(),
                // INSPECT / STATUS / CHECK
                "dekh"
                | "dekho"
                | "status"
                | "jaanch"
                | "vekh"
                | "paaru"
                | "choodu"
                | "nodu"
                | "nokku"
                | "bagha"
                | "juo"
                | "revisar"
                | "inspeccionar"
                | "verifier"
                | "vérifier"
                | "pruefen"
                | "prüfen"
                | "verificar"
                | "controlla"
                | "periksa"
                | "kontrol"
                | "kiemtra"
                | "kagua"
                | "দেখো"
                | "দেখ"
                | "देखो"
                | "जांच"
                | "ਵੇਖੋ"
                | "જુઓ"
                | "பாரு"
                | "చూడు"
                | "ನೋಡು"
                | "നോക്കുക"
                | "فحص"
                | "проверить"
                | "检查"
                | "確認"
                | "검사" => "inspect".to_owned(),
                // DEFEND / PROTECT
                "bachao"
                | "suraksha"
                | "nirapotta"
                | "sambhal"
                | "paathukaappu"
                | "rakshana"
                | "rakshane"
                | "hifazat"
                | "proteger"
                | "protéger"
                | "schuetzen"
                | "schützen"
                | "proteggi"
                | "lindungi"
                | "koru"
                | "baove"
                | "linda"
                | "নিরাপত্তা"
                | "বাঁচাও"
                | "सुरक्षा"
                | "बचाओ"
                | "ਸੁਰੱਖਿਆ"
                | "பாதுகாப்பு"
                | "రక్షణ"
                | "ರಕ್ಷಣೆ"
                | "حفاظت"
                | "حماية"
                | "защита"
                | "防御"
                | "방어" => "defend".to_owned(),
                // ALERT / WARNING
                "satorko"
                | "alert"
                | "chetavani"
                | "echcharikkai"
                | "hechcharika"
                | "echcharike"
                | "khatra"
                | "alerta"
                | "alerte"
                | "warnung"
                | "allerta"
                | "peringatan"
                | "uyari"
                | "uyarı"
                | "canhbao"
                | "tahadhari"
                | "সতর্ক"
                | "चेतावनी"
                | "எச்சரிக்கை"
                | "హెచ్చரிக்கை"
                | "മുന്നറിയിപ്പ്"
                | "خطرہ"
                | "تحذير"
                | "тревога"
                | "警报"
                | "警告"
                | "경고" => "alert".to_owned(),
                // HEALTHY / OK
                "bhalo" | "thik" | "theek" | "changa" | "seguro" | "sain" | "gesund"
                | "saudavel" | "sicuro" | "sehat" | "saglikli" | "salama" | "ভালো" | "ठीक" => {
                    "healthy".to_owned()
                }
                // ROLLBACK / UNDO / RESTORE
                "phire" | "wapas" | "revertir" | "annuler" | "zuruecksetzen" | "reverter"
                | "ripristina" | "kembalikan" | "khoiphuc" | "откат" | "回滚" | "戻す" | "롤백" => {
                    "rollback".to_owned()
                }
                // APPROVE / CONFIRM
                "onumodon" | "manzoor" | "aprobar" | "approuver" | "genehmigen" | "aprovar"
                | "approva" | "setujui" | "onayla" | "одобрить" | "批准" | "承認" | "승인" => {
                    "approve".to_owned()
                }
                // VERIFY / AUDIT
                "jachai" | "satyapan" | "auditar" | "auditer" | "auditieren" | "проверка"
                | "验证" | "検証" | "검증" => "verify".to_owned(),
                // QUARANTINE / ISOLATE
                "alag" | "cuarentena" | "quarantaine" | "quarantaene" | "karantina"
                | "карантин" | "隔离" | "隔離" | "격리" => "quarantine".to_owned(),
                // DEPLOY / RELEASE
                "chalao" | "desplegar" | "deployer" | "déployer" | "bereitstellen"
                | "implantar" | "部署" | "デプロイ" | "배포" => "deploy".to_owned(),
                // HELP
                "sahajyo"
                | "madad"
                | "ayuda"
                | "aide"
                | "hilfe"
                | "ajuda"
                | "aiuto"
                | "bantuan"
                | "yardim"
                | "msaada"
                | "সাহায্য"
                | "मदद"
                | "помощь"
                | "帮助"
                | "助け"
                | "도움" => "help".to_owned(),
                other => other.to_owned(),
            })
            .collect();

        let has_any = |words: &[&str]| raw_tokens.iter().any(|t| words.contains(t));
        let dialect = if let Some(script) = detected_script {
            script
        } else if has_any(&[
            "thamo",
            "dekh",
            "bondho",
            "bandho",
            "bhalo",
            "nirapotta",
            "satorko",
            "phire",
            "sahajyo",
            "chalao",
        ]) {
            "banglish_code_mixed"
        } else if has_any(&[
            "ruko",
            "dekho",
            "suraksha",
            "chetavani",
            "theek",
            "wapas",
            "madad",
            "bachao",
            "jaanch",
        ]) {
            "hinglish_code_mixed"
        } else if has_any(&["vekh", "changa", "sambhal"]) {
            "punjabi_romanized"
        } else if has_any(&["niruthu", "paaru", "paathukaappu", "echcharikkai"]) {
            "tamil_romanized"
        } else if has_any(&["aagu", "choodu", "rakshana", "hechcharika"]) {
            "telugu_romanized"
        } else if has_any(&["nillu", "nodu", "rakshane", "echcharike"]) {
            "kannada_romanized"
        } else if has_any(&["nirthu", "nokku"]) {
            "malayalam_romanized"
        } else if has_any(&["thamba", "bagha", "roko", "juo"]) {
            "marathi_gujarati_romanized"
        } else if has_any(&[
            "detener",
            "revisar",
            "inspeccionar",
            "alerta",
            "revertir",
            "aprobar",
            "ayuda",
            "desplegar",
        ]) {
            "spanish"
        } else if has_any(&[
            "arreter",
            "arrêter",
            "verifier",
            "vérifier",
            "proteger",
            "protéger",
            "alerte",
            "annuler",
            "approuver",
            "aide",
        ]) {
            "french"
        } else if has_any(&[
            "stopp",
            "anhalten",
            "pruefen",
            "prüfen",
            "schuetzen",
            "schützen",
            "warnung",
            "gesund",
            "zuruecksetzen",
            "genehmigen",
            "hilfe",
        ]) {
            "german"
        } else if has_any(&[
            "verificar",
            "saudavel",
            "reverter",
            "aprovar",
            "ajuda",
            "implantar",
        ]) {
            "portuguese"
        } else if has_any(&[
            "ferma",
            "controlla",
            "proteggi",
            "allerta",
            "sicuro",
            "ripristina",
            "approva",
            "aiuto",
        ]) {
            "italian"
        } else if has_any(&[
            "berhenti",
            "periksa",
            "lindungi",
            "peringatan",
            "sehat",
            "kembalikan",
            "setujui",
            "bantuan",
        ]) {
            "indonesian_malay"
        } else if has_any(&[
            "dur",
            "kontrol",
            "koru",
            "uyari",
            "uyarı",
            "saglikli",
            "onayla",
            "yardim",
            "karantina",
        ]) {
            "turkish"
        } else if has_any(&["dung", "dừng", "kiemtra", "baove", "canhbao", "khoiphuc"]) {
            "vietnamese"
        } else if has_any(&["simama", "kagua", "linda", "tahadhari", "salama", "msaada"]) {
            "swahili"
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
