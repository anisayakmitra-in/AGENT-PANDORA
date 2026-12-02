#![forbid(unsafe_code)]

use pandora_runtime::renormalization_flow::RenormalizationFlowEngine;

#[test]
fn test_renormalization_flow_theorems_305_306_307_and_edges() {
    let engine = RenormalizationFlowEngine::default();
    let audit = engine.audit_full();

    assert!(audit.erg_stability.theorem_305_erg_stable);
    assert!(audit.fixed_point.theorem_306_fixed_point_reached);
    assert!(audit.universality_attractor.theorem_307_universality_holds);
    assert_eq!(audit.theorems_enforced, vec![305, 306, 307]);

    // Zero or negative RG cutoff scale k must fail closed
    let bad_erg = engine.evaluate_erg_flow(0.0, 0.1);
    assert!(!bad_erg.theorem_305_erg_stable);

    // Non-vanishing beta function |beta(g)| > tolerance must not claim fixed point
    let not_fixed = engine.audit_fixed_point(0.5, 0.25);
    assert!(!not_fixed.theorem_306_fixed_point_reached);
}
