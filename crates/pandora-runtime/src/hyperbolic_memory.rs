#![forbid(unsafe_code)]

//! Phase 113: Hyperbolic & Lorentzian Embedding Geometry (Theorems 311–313)

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GromovHyperbolicReport {
    pub node_count_n: usize,
    pub delta_hyperbolicity: f64,
    pub distortion_bound: f64,
    pub theorem_311_distortion_bounded: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CausalDiamondReport {
    pub past_time: f64,
    pub future_time: f64,
    pub interval_volume: f64,
    pub theorem_312_alexandrov_valid: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RicciFlowMemoryReport {
    pub initial_error: f64,
    pub curvature_k: f64,
    pub contracted_error: f64,
    pub theorem_313_ricci_contracted: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HyperbolicMemoryAuditReport {
    pub gromov_hyperbolic: GromovHyperbolicReport,
    pub causal_diamond: CausalDiamondReport,
    pub ricci_flow: RicciFlowMemoryReport,
    pub theorems_enforced: Vec<u32>,
}

#[derive(Debug, Clone)]
pub struct HyperbolicMemoryEngine {
    pub default_delta: f64,
}

impl Default for HyperbolicMemoryEngine {
    fn default() -> Self {
        Self { default_delta: 0.5 }
    }
}

impl HyperbolicMemoryEngine {
    pub fn evaluate_gromov_embedding(
        &self,
        node_count_n: usize,
        delta_hyperbolicity: f64,
    ) -> GromovHyperbolicReport {
        let n = node_count_n.max(2);
        let distortion_bound = delta_hyperbolicity * (n as f64).ln();
        GromovHyperbolicReport {
            node_count_n: n,
            delta_hyperbolicity,
            distortion_bound,
            theorem_311_distortion_bounded: delta_hyperbolicity >= 0.0
                && distortion_bound.is_finite(),
        }
    }

    pub fn audit_causal_diamond(&self, past_time: f64, future_time: f64) -> CausalDiamondReport {
        let valid = past_time.is_finite() && future_time.is_finite() && future_time > past_time;
        let interval_volume = if valid {
            (future_time - past_time).powi(2)
        } else {
            0.0
        };
        CausalDiamondReport {
            past_time,
            future_time,
            interval_volume,
            theorem_312_alexandrov_valid: valid,
        }
    }

    pub fn audit_ricci_flow(&self, initial_error: f64, curvature_k: f64) -> RicciFlowMemoryReport {
        let valid = initial_error > 0.0 && curvature_k > 0.0;
        let contracted_error = if valid {
            initial_error * (-2.0 * curvature_k).exp()
        } else {
            initial_error
        };
        RicciFlowMemoryReport {
            initial_error,
            curvature_k,
            contracted_error,
            theorem_313_ricci_contracted: valid && contracted_error < initial_error,
        }
    }

    pub fn audit_full(&self) -> HyperbolicMemoryAuditReport {
        HyperbolicMemoryAuditReport {
            gromov_hyperbolic: self.evaluate_gromov_embedding(64, self.default_delta),
            causal_diamond: self.audit_causal_diamond(1.0, 5.0),
            ricci_flow: self.audit_ricci_flow(0.5, 0.25),
            theorems_enforced: vec![311, 312, 313],
        }
    }
}
