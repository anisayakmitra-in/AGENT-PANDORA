#![forbid(unsafe_code)]

use pandora_runtime::benamou_brenier::BenamouBrenierEngine;
use pandora_runtime::godelian_metatheory::GodelianMetatheoryEngine;
use pandora_runtime::universal_invariance::UniversalInvarianceEngine;

#[test]
fn test_phases_118_119_120_theorems_326_to_334_and_edges() {
    // Phase 118: Godelian Metatheory (326-328)
    let gm = GodelianMetatheoryEngine;
    let gm_audit = gm.audit_full();
    assert!(gm_audit.lob_verification.theorem_326_lob_sound);
    assert!(gm_audit.tarski_hierarchy.theorem_327_hierarchy_strict);
    assert!(gm_audit.kreisel_unfolding.theorem_328_ordinal_bounded);
    assert_eq!(gm_audit.theorems_enforced, vec![326, 327, 328]);
    assert!(!gm.audit_tarski_hierarchy(2, 2).theorem_327_hierarchy_strict);

    // Phase 119: Benamou-Brenier Optimal Transport (329-331)
    let bb = BenamouBrenierEngine;
    let bb_audit = bb.audit_full();
    assert!(bb_audit.dynamic_action.theorem_329_action_equivalent);
    assert!(bb_audit.mccann_convexity.theorem_330_geodesic_convex);
    assert!(bb_audit.otto_calculus.theorem_331_steepest_descent);
    assert_eq!(bb_audit.theorems_enforced, vec![329, 330, 331]);
    assert!(
        !bb.evaluate_dynamic_action(-1.0)
            .theorem_329_action_equivalent
    );

    // Phase 120: Universal Autonomous Invariance (332-334)
    let ui = UniversalInvarianceEngine;
    let ui_audit = ui.audit_full();
    assert!(ui_audit.ergodic_decomp.theorem_332_ergodic_unique);
    assert!(ui_audit.pesin_entropy.theorem_333_chaos_suppressed);
    assert!(
        ui_audit
            .constitutional_invariance
            .theorem_334_universal_invariant
    );
    assert_eq!(ui_audit.theorems_enforced, vec![332, 333, 334]);
    assert!(
        !ui.audit_pesin_entropy(&[0.5, 0.2])
            .theorem_333_chaos_suppressed
    );
}
