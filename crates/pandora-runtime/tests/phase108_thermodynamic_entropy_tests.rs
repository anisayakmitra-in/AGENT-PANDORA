#![forbid(unsafe_code)]

use pandora_runtime::thermodynamic_entropy::ThermodynamicEntropyEngine;

#[test]
fn test_thermodynamic_entropy_theorems_296_297_298_and_edges() {
    let engine = ThermodynamicEntropyEngine::default();
    let audit = engine.audit_full();

    assert!(audit.crooks_jarzynski.theorem_296_crooks_jarzynski_verified);
    assert!(audit.onsager_machlup.theorem_297_action_minimized);
    assert!(audit.glivenko_cantelli.theorem_298_uniform_convergence);
    assert_eq!(audit.theorems_enforced, vec![296, 297, 298]);

    // Jarzynski identity check: <e^(-beta W)> ~= e^(-beta Delta F)
    let cj = engine.evaluate_crooks_jarzynski(&[1.0, 1.2, 0.8], 1.0);
    assert!(cj.jarzynski_residual < 0.05);

    // Empty work samples must fail closed
    let empty_cj = engine.evaluate_crooks_jarzynski(&[], 1.0);
    assert!(!empty_cj.theorem_296_crooks_jarzynski_verified);

    // Dissipative Glivenko-Cantelli: larger N and positive sigma decrease bound
    let gc_small = engine.audit_dissipative_glivenko_cantelli(100, 0.5, 4.0);
    let gc_large = engine.audit_dissipative_glivenko_cantelli(10_000, 0.5, 10.0);
    assert!(gc_large.uniform_sup_error < gc_small.uniform_sup_error);
}
