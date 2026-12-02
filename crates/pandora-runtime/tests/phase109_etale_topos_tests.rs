#![forbid(unsafe_code)]

use pandora_runtime::etale_topos::EtaleToposEngine;

#[test]
fn test_etale_topos_theorems_299_300_301_and_edges() {
    let engine = EtaleToposEngine::default();
    let audit = engine.audit_full();

    assert!(audit.sheaf_amalgamation.theorem_299_sheaf_glued);
    assert!(audit.cohomology_vanishing.theorem_300_cohomology_vanishes);
    assert!(audit.verdier_duality.theorem_301_verdier_dual_preserved);
    assert_eq!(audit.theorems_enforced, vec![299, 300, 301]);

    // Empty sieve or zero sections must fail closed
    let empty_sieve = engine.evaluate_grothendieck_amalgamation(0, 0.0);
    assert!(!empty_sieve.theorem_299_sheaf_glued);

    // Degree k > cohomological dimension cd(X) => H^k = 0
    let vanished = engine.audit_cohomology_vanishing(4, 3);
    assert!(vanished.theorem_300_cohomology_vanishes);
    let non_vanished = engine.audit_cohomology_vanishing(2, 3);
    assert!(!non_vanished.theorem_300_cohomology_vanishes);
}
