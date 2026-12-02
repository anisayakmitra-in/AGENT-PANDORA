#![forbid(unsafe_code)]

use pandora_runtime::differential_privacy::DifferentialPrivacyEngine;

#[test]
fn test_differential_privacy_theorems_302_303_304_and_edges() {
    let engine = DifferentialPrivacyEngine::default();
    let audit = engine.audit_full();

    assert!(audit.dp_composition.theorem_302_dp_composed);
    assert!(audit.renyi_contraction.theorem_303_renyi_contracted);
    assert!(audit.gaussian_duality.theorem_304_gdp_dual_holds);
    assert_eq!(audit.theorems_enforced, vec![302, 303, 304]);

    // Zero noise sigma or alpha <= 1.0 must fail closed
    let zero_noise = engine.evaluate_dp_composition(1.0, 2.0, 0.0);
    assert!(!zero_noise.theorem_302_dp_composed);

    // Renyi contraction: output divergence < input divergence
    let rc = engine.audit_renyi_contraction(1.0, 0.5);
    assert!(rc.contracted_divergence < rc.initial_divergence);
}
