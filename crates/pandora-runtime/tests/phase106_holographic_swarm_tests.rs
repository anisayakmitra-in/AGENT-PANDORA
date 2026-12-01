#![forbid(unsafe_code)]

use pandora_runtime::holographic_swarm::HolographicSwarmEngine;

#[test]
fn test_holographic_swarm_theorems_290_291_292_and_edges() {
    let engine = HolographicSwarmEngine::default();
    let audit = engine.audit_full();

    assert!(audit.area_law.theorem_290_ryu_takayanagi_verified);
    assert!(audit.monoidal_adjunction.theorem_291_adjunction_invariant);
    assert!(audit.bulk_reconstruction.theorem_292_bulk_reconstructed);
    assert_eq!(audit.theorems_enforced, vec![290, 291, 292]);

    // Area law: boundary-bounded sync must stay below naive all-to-all O(V^2)
    let small_boundary = engine.evaluate_ryu_takayanagi_area(16, 4);
    assert!(small_boundary.entanglement_entropy > 0.0);
    assert!(small_boundary.boundary_sync_cost < (16 * 16) as f64);

    // Bulk reconstruction error bound: epsilon <= 2^(-O(N)), fails when code distance is 0
    let zero_dist = engine.audit_bulk_reconstruction(0, 1);
    assert!(!zero_dist.theorem_292_bulk_reconstructed);
}
