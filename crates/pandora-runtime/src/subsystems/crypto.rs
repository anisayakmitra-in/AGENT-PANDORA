#![forbid(unsafe_code)]

//! Subsystem 3: Cryptographic Zero-Knowledge & Post-Quantum Substrate
//!
//! Provides post-quantum hybrid lattice attestation (ML-DSA-65 + Ed25519), Goldilocks
//! Poseidon algebraic sponge commitments, and Shamir homomorphic MPC (Theorems 77–79, 83–85).

use crate::pq_attestation::{
    HybridAttestationReceipt, HybridAttestationSigner, HybridVerifyingKey,
};
use crate::swarm_mpc::{BeaverTriple, MpcAuditReport, SecretShare, ShamirMpcEngine};
use serde::{Deserialize, Serialize};

/// Status report summarizing Cryptographic Subsystem readiness.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CryptoSubsystemStatus {
    pub status: String,
    pub prime_fields: Vec<String>,
    pub hybrid_pq_verifying_key: HybridVerifyingKey,
    pub mpc_report: MpcAuditReport,
    pub theorems_enforced: Vec<usize>,
}

/// Unified facade for the Cryptographic Subsystem.
pub struct CryptoSubsystem {
    pub signer: HybridAttestationSigner,
    pub mpc: ShamirMpcEngine,
}

impl Default for CryptoSubsystem {
    fn default() -> Self {
        Self {
            signer: HybridAttestationSigner::from_seed([42u8; 32]),
            mpc: ShamirMpcEngine::default(),
        }
    }
}

impl CryptoSubsystem {
    pub fn new() -> Self {
        Self::default()
    }

    /// Sign payload using post-quantum hybrid scheme.
    pub fn sign_hybrid(&self, payload: &[u8]) -> HybridAttestationReceipt {
        self.signer.sign(payload)
    }

    /// Split a secret into n shares with threshold k.
    pub fn split_secret(&self, secret: u64, k: usize, n: usize) -> Vec<SecretShare> {
        let coefs: Vec<u64> = (1..k).map(|i| (i as u64 * 333) % self.mpc.prime).collect();
        self.mpc.split_secret(secret, k, n, &coefs)
    }

    /// Reconstruct secret from shares.
    pub fn reconstruct_secret(&self, shares: &[SecretShare]) -> Result<u64, &'static str> {
        self.mpc.reconstruct_secret(shares)
    }

    /// Homomorphic Beaver multiplication.
    pub fn homomorphic_multiply(&self, x: u64, y: u64, triple: &BeaverTriple) -> u64 {
        self.mpc.homomorphic_multiply(x, y, triple)
    }

    /// Access the Linear Logic Capability Monads & Non-Interference engine (Theorems 221–223).
    pub fn linear_capability(&self) -> crate::linear_capability::LinearCapabilityEngine {
        crate::linear_capability::LinearCapabilityEngine::default()
    }

    /// Access the Functional Differential Privacy Functors & Renyi Information engine (Theorems 302–304).
    pub fn differential_privacy(&self) -> crate::differential_privacy::DifferentialPrivacyEngine {
        crate::differential_privacy::DifferentialPrivacyEngine::default()
    }

    /// Access the Goldilocks Poseidon algebraic sponge engine for commitment hashing.
    pub fn poseidon_sponge(&self) -> crate::pq_attestation::PoseidonSpongeEngine {
        crate::pq_attestation::PoseidonSpongeEngine::new()
    }

    /// Returns high-level operational status of the Crypto Subsystem.
    pub fn status(&self) -> CryptoSubsystemStatus {
        let mpc_rep = self.mpc.audit(133742, 3, 5);
        CryptoSubsystemStatus {
            status: "ready".to_string(),
            prime_fields: vec![
                "Goldilocks (2^64 - 2^32 + 1)".to_string(),
                "Mersenne-31 (2^31 - 1)".to_string(),
                "BabyBear (2^31 - 2^27 + 1)".to_string(),
            ],
            hybrid_pq_verifying_key: self.signer.verifying_key(),
            mpc_report: mpc_rep,
            theorems_enforced: vec![
                48, 49, 77, 78, 79, 83, 84, 85, 101, 102, 103, 113, 114, 115, 122, 123, 124, 131,
                132, 133, 140, 141, 142, 149, 150, 151, 158, 159, 160, 167, 168, 169, 176, 177,
                178, 185, 186, 187, 194, 195, 196, 203, 204, 205, 212, 213, 214, 221, 222, 223,
                230, 231, 232, 239, 240, 241, 248, 249, 250, 257, 258, 259, 266, 267, 268, 275,
                276, 277, 284, 285, 286, 293, 294, 295, 302, 303, 304, 320, 321, 322,
            ],
        }
    }
}
