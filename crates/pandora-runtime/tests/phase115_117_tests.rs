#![forbid(unsafe_code)]

use pandora_runtime::causal_spacetime::CausalSpacetimeEngine;
use pandora_runtime::tensor_swarm::TensorSwarmEngine;
use pandora_runtime::yang_mills_confinement::YangMillsConfinementEngine;

#[test]
fn test_phases_115_116_117_theorems_317_to_325_and_edges() {
    // Phase 115: Causal Spacetime Graphs (317-319)
    let cs = CausalSpacetimeEngine;
    let cs_audit = cs.audit_full();
    assert!(cs_audit.causal_ordering.theorem_317_acyclic_poset);
    assert!(cs_audit.chronology_protection.theorem_318_no_ctc);
    assert!(cs_audit.poisson_sprinkling.theorem_319_poisson_valid);
    assert_eq!(cs_audit.theorems_enforced, vec![317, 318, 319]);
    assert!(!cs.evaluate_causal_ordering(true).theorem_317_acyclic_poset);

    // Phase 116: Quantum Tensor Swarms (320-322)
    let ts = TensorSwarmEngine;
    let ts_audit = ts.audit_full();
    assert!(ts_audit.mps_decoupling.theorem_320_mps_bounded);
    assert!(ts_audit.peps_contraction.theorem_321_peps_bounded);
    assert!(ts_audit.monogamy.theorem_322_monogamy_holds);
    assert_eq!(ts_audit.theorems_enforced, vec![320, 321, 322]);
    assert!(!ts.audit_monogamy(1.2, 1.0).theorem_322_monogamy_holds);

    // Phase 117: Yang-Mills Confinement (323-325)
    let ym = YangMillsConfinementEngine;
    let ym_audit = ym.audit_full();
    assert!(ym_audit.mass_gap.theorem_323_mass_gap_positive);
    assert!(ym_audit.asymptotic_freedom.theorem_324_coupling_decays);
    assert!(ym_audit.wilson_area_law.theorem_325_confined);
    assert_eq!(ym_audit.theorems_enforced, vec![323, 324, 325]);
    assert!(!ym.evaluate_mass_gap(1.0, 1.0).theorem_323_mass_gap_positive);
}
