#![forbid(unsafe_code)]

use pandora_runtime::vdf_timelock::VdfTimelockEngine;

#[test]
fn test_vdf_timelock_theorems_293_294_295_and_edges() {
    let engine = VdfTimelockEngine::default();
    let audit = engine.audit_full();

    assert!(audit.wesolowski_vdf.theorem_293_vdf_soundness_verified);
    assert!(audit.sloth_timelock.theorem_294_sequentiality_verified);
    assert!(audit.timed_commitment.theorem_295_zk_extractable);
    assert_eq!(audit.theorems_enforced, vec![293, 294, 295]);

    // Verification complexity O(log T) must be strictly less than sequential delay T
    let vdf = engine.evaluate_wesolowski_vdf(1024);
    assert!(vdf.verification_ops < vdf.delay_parameter_t);

    // Delay T = 0 must fail soundness / sequentiality
    let invalid_vdf = engine.evaluate_wesolowski_vdf(0);
    assert!(!invalid_vdf.theorem_293_vdf_soundness_verified);

    // Timed commitment: hiding holds for elapsed < T, binding holds for elapsed >= T
    let early = engine.audit_timed_commitment(100, 50);
    assert!(early.statistical_hiding_holds);
    assert!(!early.computational_binding_open);
    let matured = engine.audit_timed_commitment(100, 100);
    assert!(matured.computational_binding_open);
    assert!(matured.theorem_295_zk_extractable);
}
