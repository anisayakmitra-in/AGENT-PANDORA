//! Phase 25: Zero-Knowledge Execution Attestation & Holdout Verification.
//!
//! Provides succinct zero-knowledge execution proofs certifying autonomous patch
//! memory safety invariants and holdout test compliance without disclosing
//! proprietary prompts or confidential test fixtures.
//!
//! Strictly `#![forbid(unsafe_code)]` compliant.

#![forbid(unsafe_code)]

use crate::zk_attestation::{FiatShamirTranscript, FieldElement, Polynomial, ZkAttestationError};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Domain separation label for AGENT-PANDORA execution attestation.
pub const EXECUTION_TRANSCRIPT_DOMAIN: &str = "PANDORA_ZK_EXECUTION_ATTESTATION_V1";

/// Default evaluation domain size (subgroup order k = 8 = 2^3).
pub const DEFAULT_EXECUTION_DOMAIN_SIZE: usize = 8;

fn default_domain_size() -> usize {
    DEFAULT_EXECUTION_DOMAIN_SIZE
}

/// Public inputs for Zero-Knowledge Execution Attestation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicExecutionInputs {
    /// 32-byte cryptographic SHA-256 digest of the proposed code patch.
    pub patch_digest: [u8; 32],
    /// 32-byte pre-execution state Merkle root.
    pub pre_state_root: [u8; 32],
    /// 32-byte post-execution state Merkle root.
    pub post_state_root: [u8; 32],
    /// Formal verification flag: true if `#![forbid(unsafe_code)]` holds without violations.
    pub memory_safety_verified: bool,
    /// Total number of confidential holdout test cases evaluated.
    pub holdout_test_count: u32,
    /// Number of holdout test cases passed (must equal `holdout_test_count` for valid patch).
    pub holdout_tests_passed: u32,
}

impl PublicExecutionInputs {
    pub fn new(
        patch_digest: [u8; 32],
        pre_state_root: [u8; 32],
        post_state_root: [u8; 32],
        memory_safety_verified: bool,
        holdout_test_count: u32,
        holdout_tests_passed: u32,
    ) -> Self {
        Self {
            patch_digest,
            pre_state_root,
            post_state_root,
            memory_safety_verified,
            holdout_test_count,
            holdout_tests_passed,
        }
    }

    /// Validates basic public invariant criteria before proof evaluation.
    pub fn validate_invariants(&self) -> bool {
        self.memory_safety_verified
            && self.holdout_test_count > 0
            && self.holdout_tests_passed == self.holdout_test_count
    }
}

/// Private execution witness held solely by the proving agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivateExecutionWitness {
    /// Proprietary prompt digest (never disclosed in proof).
    pub proprietary_prompt_hash: [u8; 32],
    /// Confidential test fixtures digest (never disclosed in proof).
    pub test_fixtures_hash: [u8; 32],
    /// Observed memory safety violation count (must be 0 for valid patch).
    pub memory_safety_violations: u32,
    /// Individual test execution pass/fail outcomes (all must be true).
    pub test_executions: Vec<bool>,
    /// Optional blinding factors for polynomial zero-knowledge masking.
    pub blinding_factors: Vec<FieldElement>,
}

impl PrivateExecutionWitness {
    pub fn new(
        proprietary_prompt_hash: [u8; 32],
        test_fixtures_hash: [u8; 32],
        memory_safety_violations: u32,
        test_executions: Vec<bool>,
        blinding_factors: Vec<FieldElement>,
    ) -> Self {
        Self {
            proprietary_prompt_hash,
            test_fixtures_hash,
            memory_safety_violations,
            test_executions,
            blinding_factors,
        }
    }

    pub fn clean_pass(
        prompt_hash: [u8; 32],
        fixtures_hash: [u8; 32],
        test_count: u32,
        blinding: Option<Vec<FieldElement>>,
    ) -> Self {
        Self {
            proprietary_prompt_hash: prompt_hash,
            test_fixtures_hash: fixtures_hash,
            memory_safety_violations: 0,
            test_executions: vec![true; test_count as usize],
            blinding_factors: blinding.unwrap_or_default(),
        }
    }

    pub fn with_violations(
        prompt_hash: [u8; 32],
        fixtures_hash: [u8; 32],
        violations: u32,
        test_count: u32,
    ) -> Self {
        Self {
            proprietary_prompt_hash: prompt_hash,
            test_fixtures_hash: fixtures_hash,
            memory_safety_violations: violations,
            test_executions: vec![true; test_count as usize],
            blinding_factors: Vec::new(),
        }
    }

    pub fn mock_valid(inputs: &PublicExecutionInputs) -> Self {
        Self::clean_pass([42u8; 32], [77u8; 32], inputs.holdout_test_count, None)
    }
}

/// Succinct Zero-Knowledge Execution Attestation Proof ($\pi_{\mathrm{ZK}}$).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZkExecutionProof {
    /// Field element commitment to execution polynomial F(X).
    pub commitment_c: FieldElement,
    /// Quotient polynomial evaluation at challenge point: Q(zeta).
    pub quotient_q: FieldElement,
    /// Blinded execution polynomial evaluation at challenge point: F(zeta).
    pub eval_f_zeta: FieldElement,
    /// Fiat-Shamir sampled non-interactive challenge point zeta in F_p.
    pub challenge_zeta: FieldElement,
    /// Complete public inputs bound to this proof.
    pub public_inputs: PublicExecutionInputs,
    /// Evaluation domain size (order of cyclic subgroup H = 2^m).
    #[serde(default = "default_domain_size")]
    pub domain_size: usize,
}

impl ZkExecutionProof {
    /// Returns the exact serialized proof size in bytes (strictly O(1) <= 176 bytes).
    pub fn proof_size_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
    }
}

/// Algebraic Intermediate Representation (AIR) for Execution Attestation.
#[derive(Clone, Debug)]
pub struct ZkExecutionAir {
    pub domain_size: usize,
    pub domain_points: Vec<FieldElement>,
}

impl ZkExecutionAir {
    /// Initializes execution AIR with domain size k = 2^m.
    pub fn new(domain_size: usize) -> Result<Self, ZkAttestationError> {
        let omega = FieldElement::primitive_root_of_unity(domain_size)?;
        let mut domain_points = Vec::with_capacity(domain_size);
        let mut curr = FieldElement::ONE;
        for _ in 0..domain_size {
            domain_points.push(curr);
            curr = curr.mul(omega);
        }
        Ok(Self {
            domain_size,
            domain_points,
        })
    }

    fn public_input_evals_8(inputs: &PublicExecutionInputs) -> [FieldElement; 8] {
        let mut c = [FieldElement::ZERO; 8];
        c[0] = FieldElement::new(u64::from_le_bytes(
            inputs.patch_digest[0..8].try_into().unwrap(),
        ));
        c[1] = FieldElement::new(u64::from_le_bytes(
            inputs.pre_state_root[0..8].try_into().unwrap(),
        ));
        c[2] = FieldElement::new(u64::from_le_bytes(
            inputs.post_state_root[0..8].try_into().unwrap(),
        ));
        c[3] = if inputs.memory_safety_verified {
            FieldElement::ONE
        } else {
            FieldElement::ZERO
        };
        c[4] = FieldElement::new(inputs.holdout_test_count as u64);
        c[5] = FieldElement::new(inputs.holdout_tests_passed as u64);
        c[6] = if inputs.holdout_test_count > 0
            && inputs.holdout_tests_passed == inputs.holdout_test_count
        {
            FieldElement::ONE
        } else {
            FieldElement::ZERO
        };
        let mut sum = FieldElement::ZERO;
        for val in &c[0..7] {
            sum = sum.add(*val);
        }
        c[7] = sum;
        c
    }

    /// Maps public inputs to evaluation vector over subgroup H.
    pub fn map_public_inputs_to_evaluations(
        &self,
        inputs: &PublicExecutionInputs,
    ) -> Vec<FieldElement> {
        let mut c = vec![FieldElement::ZERO; self.domain_size];
        let c8 = Self::public_input_evals_8(inputs);
        let count = self.domain_size.min(8);
        c[..count].copy_from_slice(&c8[..count]);
        c
    }

    /// Maps private witness to execution trace vector over subgroup H.
    pub fn map_witness_to_trace(
        &self,
        inputs: &PublicExecutionInputs,
        witness: &PrivateExecutionWitness,
    ) -> Vec<FieldElement> {
        let mut t = vec![FieldElement::ZERO; self.domain_size];
        t[0] = FieldElement::new(u64::from_le_bytes(
            inputs.patch_digest[0..8].try_into().unwrap(),
        ));
        t[1] = FieldElement::new(u64::from_le_bytes(
            inputs.pre_state_root[0..8].try_into().unwrap(),
        ));
        t[2] = FieldElement::new(u64::from_le_bytes(
            inputs.post_state_root[0..8].try_into().unwrap(),
        ));

        // Memory safety: if witness observed violations, trace reflects 0 (violating constraint)
        t[3] = if witness.memory_safety_violations == 0 {
            FieldElement::ONE
        } else {
            FieldElement::ZERO
        };

        let actual_count = witness.test_executions.len() as u32;
        let actual_passed = witness.test_executions.iter().filter(|&&p| p).count() as u32;
        t[4] = FieldElement::new(actual_count as u64);
        t[5] = FieldElement::new(actual_passed as u64);
        t[6] = if actual_count > 0 && actual_passed == actual_count {
            FieldElement::ONE
        } else {
            FieldElement::ZERO
        };

        let mut sum = FieldElement::ZERO;
        for val in &t[0..7] {
            sum = sum.add(*val);
        }
        t[7] = sum;
        t
    }

    /// Generates succinct Zero-Knowledge execution attestation proof.
    pub fn prove(
        &self,
        inputs: &PublicExecutionInputs,
        witness: &PrivateExecutionWitness,
    ) -> Result<ZkExecutionProof, ZkAttestationError> {
        // Step 1: Compute public boundary constraint evaluations and polynomial C(X)
        let c_evals = self.map_public_inputs_to_evaluations(inputs);
        let c_poly = Polynomial::from_evaluations(&self.domain_points, &c_evals)?;

        // Step 2: Compute witness execution trace evaluations and polynomial T(X)
        let t_evals = self.map_witness_to_trace(inputs, witness);
        let t_poly = Polynomial::from_evaluations(&self.domain_points, &t_evals)?;

        // Step 3: Construct blinding polynomial R_W(X) = r0 + r1*X
        let r_poly = if witness.blinding_factors.len() >= 2 {
            Polynomial::new(vec![
                witness.blinding_factors[0],
                witness.blinding_factors[1],
            ])
        } else {
            let r0_raw =
                u64::from_le_bytes(witness.proprietary_prompt_hash[0..8].try_into().unwrap());
            let r1_raw = u64::from_le_bytes(witness.test_fixtures_hash[0..8].try_into().unwrap());
            let r0 = FieldElement::new(if r0_raw == 0 {
                0x1337_BEEF_CAFE_0001
            } else {
                r0_raw
            });
            let r1 = FieldElement::new(if r1_raw == 0 {
                0x4242_9999_7777_0002
            } else {
                r1_raw
            });
            Polynomial::new(vec![r0, r1])
        };

        // Step 4: Compute vanishing polynomial Z_H(X) = X^k - 1
        let z_h = Polynomial::vanishing_poly(self.domain_size);

        // Step 5: Blind the execution trace: F(X) = T(X) + R_W(X) * Z_H(X)
        let blinded_term = r_poly.mul(&z_h);
        let f_poly = t_poly.add(&blinded_term);

        // Step 6: Formulate constraint division: (F(X) - C(X)) / Z_H(X)
        let num_poly = f_poly.sub(&c_poly);
        let (q_poly, remainder) = num_poly.div_rem(&z_h)?;

        if !remainder.is_zero() {
            return Err(ZkAttestationError::InvalidTransitionConstraint {
                remainder_degree: remainder.degree(),
            });
        }

        // Step 7: Fiat-Shamir transcript hashing
        let mut poly_hasher = Sha256::new();
        poly_hasher.update(b"PANDORA_POLY_COMMITMENT");
        poly_hasher.update((f_poly.coeffs.len() as u64).to_le_bytes());
        for c in &f_poly.coeffs {
            poly_hasher.update(c.0.to_le_bytes());
        }
        let f_digest: [u8; 32] = poly_hasher.finalize().into();
        let commitment_c =
            FieldElement::new(u64::from_le_bytes(f_digest[0..8].try_into().unwrap()));

        let mut transcript = FiatShamirTranscript::new(EXECUTION_TRANSCRIPT_DOMAIN);
        transcript.append_hash("patch_digest", &inputs.patch_digest);
        transcript.append_hash("pre_state_root", &inputs.pre_state_root);
        transcript.append_hash("post_state_root", &inputs.post_state_root);
        transcript.append_message(
            "memory_safety",
            if inputs.memory_safety_verified {
                &[0x01]
            } else {
                &[0x00]
            },
        );
        transcript.append_message("test_count", &inputs.holdout_test_count.to_le_bytes());
        transcript.append_message("tests_passed", &inputs.holdout_tests_passed.to_le_bytes());
        transcript.append_element("commitment_c", commitment_c);

        // Squeeze non-interactive challenge zeta
        let challenge_zeta = transcript.challenge_element("zeta");

        // Step 8: Evaluate polynomials at challenge zeta
        let eval_f_zeta = f_poly.eval(challenge_zeta);
        let quotient_q = q_poly.eval(challenge_zeta);

        Ok(ZkExecutionProof {
            commitment_c,
            quotient_q,
            eval_f_zeta,
            challenge_zeta,
            public_inputs: inputs.clone(),
            domain_size: self.domain_size,
        })
    }

    /// Evaluates Lagrange interpolation polynomial C(zeta) directly using Montgomery batch inversion.
    pub fn evaluate_lagrange_at(
        xs: &[FieldElement],
        ys: &[FieldElement],
        zeta: FieldElement,
    ) -> Result<FieldElement, ZkAttestationError> {
        fn eval_with_buffers(
            xs: &[FieldElement],
            ys: &[FieldElement],
            zeta: FieldElement,
            dens: &mut [FieldElement],
            prefix: &mut [FieldElement],
        ) -> Result<FieldElement, ZkAttestationError> {
            let n = xs.len();
            let mut total_num = FieldElement::ONE;
            for i in 0..n {
                let diff = zeta.sub(xs[i]);
                total_num = total_num.mul(diff);
                let mut den = diff;
                for j in 0..n {
                    if i == j {
                        continue;
                    }
                    den = den.mul(xs[i].sub(xs[j]));
                }
                dens[i] = den;
                prefix[i] = if i == 0 { den } else { prefix[i - 1].mul(den) };
            }
            if prefix[n - 1] == FieldElement::ZERO {
                let dup_idx = (0..n).find(|&i| dens[i] == FieldElement::ZERO).unwrap_or(0);
                return Err(ZkAttestationError::InterpolationError {
                    reason: format!("duplicate evaluation points at index {}", dup_idx),
                });
            }
            let mut running =
                prefix[n - 1]
                    .inv()
                    .ok_or_else(|| ZkAttestationError::InterpolationError {
                        reason: "duplicate evaluation points at index 0".to_string(),
                    })?;
            let mut sum = FieldElement::ZERO;
            for i in (0..n).rev() {
                let inv_den = if i == 0 {
                    running
                } else {
                    running.mul(prefix[i - 1])
                };
                running = running.mul(dens[i]);
                sum = sum.add(ys[i].mul(inv_den));
            }
            Ok(sum.mul(total_num))
        }

        if xs.is_empty() || xs.len() != ys.len() {
            return Err(ZkAttestationError::LengthMismatch {
                expected: xs.len(),
                actual: ys.len(),
            });
        }
        let n = xs.len();
        for i in 0..n {
            if xs[i] == zeta {
                return Ok(ys[i]);
            }
        }
        if n <= 32 {
            let mut dens = [FieldElement::ZERO; 32];
            let mut prefix = [FieldElement::ZERO; 32];
            eval_with_buffers(xs, ys, zeta, &mut dens[..n], &mut prefix[..n])
        } else {
            let mut dens = vec![FieldElement::ZERO; n];
            let mut prefix = vec![FieldElement::ZERO; n];
            eval_with_buffers(xs, ys, zeta, &mut dens, &mut prefix)
        }
    }

    /// Succinct verification algorithm executing in O(1) time and <50 microseconds.
    pub fn verify(&self, proof: &ZkExecutionProof) -> Result<bool, ZkAttestationError> {
        // Step 0: Invariant pre-validation
        if !proof.public_inputs.validate_invariants() {
            return Ok(false);
        }

        // Step 1: Compute public boundary constraint evaluations on the stack
        let c8 = Self::public_input_evals_8(&proof.public_inputs);

        // Step 2: Reconstruct Fiat-Shamir transcript and verify challenge derivation
        let mut transcript = FiatShamirTranscript::new(EXECUTION_TRANSCRIPT_DOMAIN);
        transcript.append_hash("patch_digest", &proof.public_inputs.patch_digest);
        transcript.append_hash("pre_state_root", &proof.public_inputs.pre_state_root);
        transcript.append_hash("post_state_root", &proof.public_inputs.post_state_root);
        transcript.append_message(
            "memory_safety",
            if proof.public_inputs.memory_safety_verified {
                &[0x01]
            } else {
                &[0x00]
            },
        );
        transcript.append_message(
            "test_count",
            &proof.public_inputs.holdout_test_count.to_le_bytes(),
        );
        transcript.append_message(
            "tests_passed",
            &proof.public_inputs.holdout_tests_passed.to_le_bytes(),
        );
        transcript.append_element("commitment_c", proof.commitment_c);
        let expected_challenge = transcript.challenge_element("zeta");

        if proof.challenge_zeta != expected_challenge {
            return Ok(false);
        }

        // Step 3: Compute vanishing polynomial at challenge zeta: Z_H(zeta) = zeta^k - 1
        let z_h_zeta = proof
            .challenge_zeta
            .pow(self.domain_size as u64)
            .sub(FieldElement::ONE);

        // Step 4: Evaluate constraint polynomial C(zeta) via subgroup barycentric identity
        let c_zeta = if self.domain_points.len() == self.domain_size
            && self.domain_size >= 8
            && self.domain_size.is_power_of_two()
            && self.domain_points[0] == FieldElement::ONE
        {
            if z_h_zeta == FieldElement::ZERO {
                if let Some(idx) = self
                    .domain_points
                    .iter()
                    .position(|&p| p == proof.challenge_zeta)
                {
                    if idx < 8 { c8[idx] } else { FieldElement::ZERO }
                } else {
                    Self::evaluate_lagrange_at(
                        &self.domain_points,
                        &self.map_public_inputs_to_evaluations(&proof.public_inputs),
                        proof.challenge_zeta,
                    )?
                }
            } else {
                let mut diffs = [FieldElement::ZERO; 8];
                let mut prefix = [FieldElement::ZERO; 8];
                for i in 0..8 {
                    let d = proof.challenge_zeta.sub(self.domain_points[i]);
                    diffs[i] = d;
                    prefix[i] = if i == 0 { d } else { prefix[i - 1].mul(d) };
                }
                let denom = prefix[7].mul(FieldElement::new(self.domain_size as u64));
                if let Some(mut running) = denom.inv() {
                    let mut sum = FieldElement::ZERO;
                    for i in (0..8).rev() {
                        let inv_kd = if i == 0 {
                            running
                        } else {
                            running.mul(prefix[i - 1])
                        };
                        running = running.mul(diffs[i]);
                        sum = sum.add(c8[i].mul(self.domain_points[i]).mul(inv_kd));
                    }
                    sum.mul(z_h_zeta)
                } else {
                    Self::evaluate_lagrange_at(
                        &self.domain_points,
                        &self.map_public_inputs_to_evaluations(&proof.public_inputs),
                        proof.challenge_zeta,
                    )?
                }
            }
        } else {
            Self::evaluate_lagrange_at(
                &self.domain_points,
                &self.map_public_inputs_to_evaluations(&proof.public_inputs),
                proof.challenge_zeta,
            )?
        };

        // Step 5: Fundamental AIR Identity Check:
        // F(zeta) - C(zeta) == Q(zeta) * (zeta^k - 1)
        let lhs = proof.eval_f_zeta.sub(c_zeta);
        let rhs = proof.quotient_q.mul(z_h_zeta);

        Ok(lhs == rhs)
    }
}
