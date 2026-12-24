//! Custom Hybrid Dual-Hardness Signing Key: **Ed25519 (Curve25519 ECDLP) × Module-LWE / Module-SIS
//! over the cyclotomic polynomial ring $R_q = \mathbb{Z}_q[X]/(X^{256}+1)$**.
//!
//! Combines two independent cryptographic hardness assumptions in a single Fiat–Shamir-bound
//! signature so an adversary must break **both** classical elliptic-curve discrete log
//! (Curve25519) **and** post-quantum Module-LWE / Module-SIS simultaneously to forge a signature:
//!
//! 1. **Classical component (RFC 8032 Ed25519):** real asymmetric signatures via `ed25519_dalek`
//!    over a domain-separated transcript binding the message, context, and lattice public key.
//! 2. **Post-quantum lattice component (Fiat–Shamir with Aborts over $R_q$):**
//!    - Exact Dilithium / ML-DSA prime modulus $q = 8\,380\,417 = 2^{23} - 2^{13} + 1$.
//!    - Cyclotomic ring degree $N = 256$, $R_q = \mathbb{Z}_q[X] / (X^{256} + 1)$.
//!    - Module dimensions $(k, \ell) = (2, 2)$: public matrix $A \in R_q^{2 \times 2}$ expanded
//!      deterministically from public seed $\rho$ via SHA-256 XOF; secret vectors
//!      $s_1 \in S_\eta^2$, $s_2 \in S_\eta^2$ ($\eta = 2$); public key vector
//!      $t = A s_1 + s_2 \bmod q$.
//!    - Masking vector $y \in [-\gamma_1, \gamma_1]^2$ ($\gamma_1 = 2^{17}$),
//!      $w = A y \bmod q$, $w_1 = \mathrm{HighBits}(w, 2\gamma_2)$ ($\gamma_2 = (q-1)/88$).
//!    - Sparse challenge polynomial $c \in \{-1, 0, +1\}^{256}$ with exact Hamming weight
//!      $\tau = 39$, derived via SHA-256 Fiat–Shamir over
//!      `domain || mu || w1 || ed25519_sig || pk_digest`.
//!    - Response $z = y + c s_1$ with rejection sampling:
//!      $\|z\|_\infty < \gamma_1 - \beta$,
//!      $\|\mathrm{LowBits}(w - c s_2, 2\gamma_2)\|_\infty < \gamma_2 - \beta$, and
//!      $\mathrm{HighBits}(w - c s_2, 2\gamma_2) = \mathrm{HighBits}(w, 2\gamma_2)$,
//!      where $\beta = \tau \eta = 78$.
//!    - Verifier checks Ed25519 signature, $\|z\|_\infty < \gamma_1 - \beta$, sparse weight of $c$,
//!      recomputes $w_1' = \mathrm{HighBits}(A z - c t, 2\gamma_2)$, and checks that the
//!      recomputed Fiat–Shamir challenge equals $c$.
//!
//! > **Security Notice:** This is a custom pure-Rust hybrid research implementation for Pandora.
//! > It is **not** NIST-certified FIPS 204 ML-DSA-65 and is not hardened against physical
//! > side-channel timing attacks. Keep `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// Exact Dilithium / ML-DSA prime modulus: $q = 2^{23} - 2^{13} + 1$.
pub const Q: i64 = 8_380_417;
/// Cyclotomic polynomial degree: $R_q = \mathbb{Z}_q[X] / (X^N + 1)$.
pub const N: usize = 256;
/// Module rows ($k$).
pub const K: usize = 2;
/// Module columns ($\ell$).
pub const L: usize = 2;
/// Secret coefficient bound ($\eta$).
pub const ETA: i64 = 2;
/// Sparse challenge Hamming weight ($\tau$).
pub const TAU: usize = 39;
/// Rejection bound $\beta = \tau \cdot \eta$.
pub const BETA: i64 = (TAU as i64) * ETA;
/// Masking coefficient bound ($\gamma_1 = 2^{17}$).
pub const GAMMA1: i64 = 1 << 17;
/// High/low-bits decomposition half-step ($\gamma_2 = (q - 1) / 88$).
pub const GAMMA2: i64 = (Q - 1) / 88;
/// Full decomposition step ($2 \gamma_2$).
pub const ALPHA: i64 = 2 * GAMMA2;
/// Maximum deterministic nonce iterations for Fiat–Shamir with Aborts.
pub const MAX_SIGN_ATTEMPTS: u32 = 512;
/// Default domain separator for hybrid signatures.
pub const DEFAULT_DOMAIN: &str = "pandora-hybrid-ed25519-mlwe-v1";

/// Polynomial in the cyclotomic ring $R_q = \mathbb{Z}_q[X] / (X^{256} + 1)$.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Poly {
    pub coeffs: Vec<i64>,
}

impl Poly {
    pub fn zero() -> Self {
        Self {
            coeffs: vec![0i64; N],
        }
    }

    pub fn add(&self, other: &Self) -> Self {
        let coeffs = self
            .coeffs
            .iter()
            .zip(other.coeffs.iter())
            .map(|(&a, &b)| mod_q(a + b))
            .collect();
        Self { coeffs }
    }

    pub fn sub(&self, other: &Self) -> Self {
        let coeffs = self
            .coeffs
            .iter()
            .zip(other.coeffs.iter())
            .map(|(&a, &b)| mod_q(a - b))
            .collect();
        Self { coeffs }
    }

    /// Schoolbook negacyclic multiplication modulo $(X^{256} + 1, q)$ where $X^{256} \equiv -1$.
    pub fn mul_ring(&self, other: &Self) -> Self {
        let mut out = vec![0i64; N];
        for i in 0..N {
            let a = self.coeffs[i];
            if a == 0 {
                continue;
            }
            for j in 0..N {
                let b = other.coeffs[j];
                if b == 0 {
                    continue;
                }
                let prod = a * b;
                if i + j < N {
                    out[i + j] += prod;
                } else {
                    out[i + j - N] -= prod;
                }
            }
        }
        for c in &mut out {
            *c = mod_q(*c);
        }
        Self { coeffs: out }
    }

    /// Fast exact multiplication when `self` is a sparse challenge in $\{-1, 0, +1\}^{256}$.
    pub fn mul_sparse_challenge(&self, other: &Self) -> Self {
        let mut out = vec![0i64; N];
        for i in 0..N {
            let s = self.coeffs[i];
            if s == 0 {
                continue;
            }
            for j in 0..N {
                let val = s * other.coeffs[j];
                if i + j < N {
                    out[i + j] += val;
                } else {
                    out[i + j - N] -= val;
                }
            }
        }
        for c in &mut out {
            *c = mod_q(*c);
        }
        Self { coeffs: out }
    }

    /// Infinity norm $\|p\|_\infty$ over centered representatives in $(-(q/2), q/2]$.
    pub fn inf_norm(&self) -> i64 {
        self.coeffs
            .iter()
            .map(|&c| center_q(c).abs())
            .max()
            .unwrap_or(0)
    }

    /// Returns centered representatives in $(-(q/2), q/2]$.
    pub fn to_centered(&self) -> Vec<i64> {
        self.coeffs.iter().map(|&c| center_q(c)).collect()
    }
}

/// Reduces `x` into canonical `[0, Q)`.
#[inline]
pub fn mod_q(x: i64) -> i64 {
    let r = x % Q;
    if r < 0 { r + Q } else { r }
}

/// Maps `x` modulo `Q` into centered representative `(-(Q-1)/2, (Q-1)/2]`.
#[inline]
pub fn center_q(x: i64) -> i64 {
    let r = mod_q(x);
    if r > (Q - 1) / 2 { r - Q } else { r }
}

/// Dilithium/ML-DSA `Decompose(r, ALPHA)` returning `(r1, r0)` such that:
/// `r == r1 * ALPHA + r0 (mod Q)` and `-GAMMA2 < r0 <= GAMMA2`.
pub fn decompose(r: i64) -> (i64, i64) {
    let r = mod_q(r);
    let mut r0 = r % ALPHA;
    if r0 > GAMMA2 {
        r0 -= ALPHA;
    }
    if r - r0 == Q - 1 {
        (0, r0 - 1)
    } else {
        ((r - r0) / ALPHA, r0)
    }
}

#[inline]
pub fn high_bits(r: i64) -> i64 {
    decompose(r).0
}

#[inline]
pub fn low_bits(r: i64) -> i64 {
    decompose(r).1
}

/// Public verifying key for the hybrid Ed25519 × Module-LWE/SIS scheme.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HybridLatticeVerifyingKey {
    /// Real RFC 8032 Ed25519 public key (32 bytes, hex).
    pub ed25519_pk_hex: String,
    /// Public lattice matrix expansion seed $\rho$ (32 bytes, hex).
    pub lattice_rho_hex: String,
    /// Public Module-LWE vector $t = A s_1 + s_2 \bmod q$ ($k = 2$ polynomials).
    pub lattice_t: Vec<Poly>,
    /// Domain-separated SHA-256 commitment binding both classical and lattice public keys.
    pub combined_pk_digest: String,
}

/// Private signing key for the hybrid Ed25519 × Module-LWE/SIS scheme.
#[derive(Clone)]
pub struct HybridLatticeSigningKey {
    ed25519_sk: SigningKey,
    rho: [u8; 32],
    nonce_seed: [u8; 32],
    s1: [Poly; L],
    s2: [Poly; K],
    verifying_key: HybridLatticeVerifyingKey,
}

/// Hybrid dual-hardness signature requiring simultaneous break of Ed25519 and Module-LWE/SIS.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HybridLatticeSignature {
    pub domain: String,
    /// RFC 8032 Ed25519 signature (64 bytes, hex).
    pub ed25519_sig_hex: String,
    /// Sparse Fiat–Shamir challenge polynomial $c \in \{-1, 0, +1\}^{256}$ (weight $\tau = 39$).
    pub challenge_c: Poly,
    /// Centered response vector $z = y + c s_1$ ($\ell = 2$ polynomials, $\|z\|_\infty < \gamma_1 - \beta$).
    pub response_z: Vec<Poly>,
    /// Number of Fiat–Shamir abort iterations used before acceptance.
    pub abort_attempts: u32,
}

impl HybridLatticeSigningKey {
    /// Derives a deterministic hybrid signing key from a 32-byte master seed.
    pub fn from_seed(master_seed: [u8; 32]) -> Self {
        let ed_seed = domain_hash(b"pandora-hybrid-ed25519-sk-v1", &master_seed);
        let rho = domain_hash(b"pandora-hybrid-lattice-rho-v1", &master_seed);
        let s_seed = domain_hash(b"pandora-hybrid-lattice-secret-v1", &master_seed);
        let nonce_seed = domain_hash(b"pandora-hybrid-lattice-nonce-v1", &master_seed);

        let ed25519_sk = SigningKey::from_bytes(&ed_seed);
        let ed25519_vk = ed25519_sk.verifying_key();

        let a = expand_matrix_a(&rho);
        let s1 = [sample_eta(&s_seed, 0), sample_eta(&s_seed, 1)];
        let s2 = [sample_eta(&s_seed, 2), sample_eta(&s_seed, 3)];

        // Public vector: t = A * s1 + s2 (mod Q)
        let mut t = Vec::with_capacity(K);
        for i in 0..K {
            let mut acc = s2[i].clone();
            for j in 0..L {
                acc = acc.add(&a[i][j].mul_ring(&s1[j]));
            }
            t.push(acc);
        }

        let ed25519_pk_hex = hex_encode(&ed25519_vk.to_bytes());
        let lattice_rho_hex = hex_encode(&rho);
        let combined_pk_digest = compute_pk_digest(&ed25519_pk_hex, &lattice_rho_hex, &t);

        let verifying_key = HybridLatticeVerifyingKey {
            ed25519_pk_hex,
            lattice_rho_hex,
            lattice_t: t,
            combined_pk_digest,
        };

        Self {
            ed25519_sk,
            rho,
            nonce_seed,
            s1,
            s2,
            verifying_key,
        }
    }

    pub fn verifying_key(&self) -> HybridLatticeVerifyingKey {
        self.verifying_key.clone()
    }

    /// Signs `message` under the default domain separator.
    pub fn sign(&self, message: &[u8]) -> Result<HybridLatticeSignature, &'static str> {
        self.sign_with_context(DEFAULT_DOMAIN, message)
    }

    /// Signs `message` under an explicit domain separator using **Ed25519 + Fiat–Shamir with
    /// Aborts over $R_q = \mathbb{Z}_{8380417}[X]/(X^{256}+1)$**.
    pub fn sign_with_context(
        &self,
        domain: &str,
        message: &[u8],
    ) -> Result<HybridLatticeSignature, &'static str> {
        let mu = compute_mu(domain, &self.verifying_key.combined_pk_digest, message);
        let ed_msg = format!(
            "ed25519-bind\0{domain}\0{}\0{}",
            self.verifying_key.combined_pk_digest,
            hex_encode(&mu)
        );
        let ed_sig = self.ed25519_sk.sign(ed_msg.as_bytes());
        let ed_sig_bytes = ed_sig.to_bytes();
        let ed_sig_hex = hex_encode(&ed_sig_bytes);

        let a = expand_matrix_a(&self.rho);
        let z_bound = GAMMA1 - BETA;
        let r0_bound = GAMMA2 - BETA;

        for kappa in 0..MAX_SIGN_ATTEMPTS {
            let y = [
                sample_gamma1(&self.nonce_seed, &mu, kappa, 0),
                sample_gamma1(&self.nonce_seed, &mu, kappa, 1),
            ];

            // w = A * y (mod Q)
            let mut w = [Poly::zero(), Poly::zero()];
            for i in 0..K {
                let mut acc = Poly::zero();
                for j in 0..L {
                    acc = acc.add(&a[i][j].mul_ring(&y[j]));
                }
                w[i] = acc;
            }

            let w1_hash = hash_high_bits(&w);
            let c = sample_challenge(
                domain,
                &mu,
                &w1_hash,
                &ed_sig_bytes,
                &self.verifying_key.combined_pk_digest,
            );

            // z = y + c * s1 (abort if ||z||_inf >= GAMMA1 - BETA)
            let mut z = Vec::with_capacity(L);
            let mut rejected = false;
            for (y_j, s1_j) in y.iter().zip(self.s1.iter()) {
                let cs1 = c.mul_sparse_challenge(s1_j);
                let zj = y_j.add(&cs1);
                if zj.inf_norm() >= z_bound {
                    rejected = true;
                    break;
                }
                z.push(Poly {
                    coeffs: zj.to_centered(),
                });
            }
            if rejected {
                continue;
            }

            // Check r = w - c * s2: LowBits bound AND exact HighBits preservation
            for (w_i, s2_i) in w.iter().zip(self.s2.iter()) {
                let cs2 = c.mul_sparse_challenge(s2_i);
                let r_i = w_i.sub(&cs2);
                for (&r_c, &w_c) in r_i.coeffs.iter().zip(w_i.coeffs.iter()) {
                    let (h_r, l_r) = decompose(r_c);
                    let h_w = high_bits(w_c);
                    if l_r.abs() >= r0_bound || h_r != h_w {
                        rejected = true;
                        break;
                    }
                }
                if rejected {
                    break;
                }
            }
            if rejected {
                continue;
            }

            return Ok(HybridLatticeSignature {
                domain: domain.to_string(),
                ed25519_sig_hex: ed_sig_hex,
                challenge_c: c,
                response_z: z,
                abort_attempts: kappa + 1,
            });
        }

        Err("Fiat-Shamir with Aborts exceeded MAX_SIGN_ATTEMPTS")
    }
}

impl HybridLatticeVerifyingKey {
    /// Verifies a hybrid signature under the default domain separator.
    pub fn verify(&self, message: &[u8], sig: &HybridLatticeSignature) -> bool {
        self.verify_with_context(DEFAULT_DOMAIN, message, sig)
    }

    /// Strictly verifies **both** the RFC 8032 Ed25519 signature **and** the Module-LWE/SIS
    /// Fiat–Shamir proof using only public key material.
    pub fn verify_with_context(
        &self,
        domain: &str,
        message: &[u8],
        sig: &HybridLatticeSignature,
    ) -> bool {
        if sig.domain != domain
            || self.lattice_t.len() != K
            || sig.response_z.len() != L
            || sig.challenge_c.coeffs.len() != N
        {
            return false;
        }
        // Recompute combined pk digest to prevent key-substitution attacks
        let expected_pk_digest =
            compute_pk_digest(&self.ed25519_pk_hex, &self.lattice_rho_hex, &self.lattice_t);
        if expected_pk_digest != self.combined_pk_digest {
            return false;
        }

        // 1. Verify classical RFC 8032 Ed25519 signature
        let Ok(ed_pk_bytes) = hex_decode_exact::<32>(&self.ed25519_pk_hex) else {
            return false;
        };
        let Ok(ed_vk) = VerifyingKey::from_bytes(&ed_pk_bytes) else {
            return false;
        };
        let Ok(ed_sig_bytes) = hex_decode_exact::<64>(&sig.ed25519_sig_hex) else {
            return false;
        };
        let ed_sig = Signature::from_bytes(&ed_sig_bytes);
        let mu = compute_mu(domain, &self.combined_pk_digest, message);
        let ed_msg = format!(
            "ed25519-bind\0{domain}\0{}\0{}",
            self.combined_pk_digest,
            hex_encode(&mu)
        );
        if ed_vk.verify(ed_msg.as_bytes(), &ed_sig).is_err() {
            return false;
        }

        // 2. Validate sparse challenge c in {-1, 0, +1}^256 with exact Hamming weight TAU
        let mut weight = 0usize;
        for &coeff in &sig.challenge_c.coeffs {
            match coeff {
                -1 | 1 => weight += 1,
                0 => {}
                _ => return false,
            }
        }
        if weight != TAU {
            return false;
        }

        // 3. Validate ||z||_inf < GAMMA1 - BETA
        let z_bound = GAMMA1 - BETA;
        for zj in &sig.response_z {
            if zj.coeffs.len() != N || zj.inf_norm() >= z_bound {
                return false;
            }
        }

        // 4. Recompute w' = A * z - c * t (mod Q) and check Fiat-Shamir challenge equality
        let Ok(rho) = hex_decode_exact::<32>(&self.lattice_rho_hex) else {
            return false;
        };
        let a = expand_matrix_a(&rho);
        let mut w_prime = [Poly::zero(), Poly::zero()];
        for ((w_out, a_row), t_i) in w_prime.iter_mut().zip(a.iter()).zip(self.lattice_t.iter()) {
            let mut acc = Poly::zero();
            for (a_ij, z_j) in a_row.iter().zip(sig.response_z.iter()) {
                acc = acc.add(&a_ij.mul_ring(z_j));
            }
            let ct = sig.challenge_c.mul_sparse_challenge(t_i);
            *w_out = acc.sub(&ct);
        }

        let w1_hash = hash_high_bits(&w_prime);
        let expected_c = sample_challenge(
            domain,
            &mu,
            &w1_hash,
            &ed_sig_bytes,
            &self.combined_pk_digest,
        );
        expected_c == sig.challenge_c
    }
}

fn domain_hash(domain: &[u8], data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(domain);
    h.update([0u8]);
    h.update(data);
    h.finalize().into()
}

fn compute_mu(domain: &str, pk_digest: &str, message: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"pandora-hybrid-mu-v1\0");
    h.update(domain.as_bytes());
    h.update([0u8]);
    h.update(pk_digest.as_bytes());
    h.update([0u8]);
    h.update(message);
    h.finalize().into()
}

fn compute_pk_digest(ed_pk_hex: &str, rho_hex: &str, t: &[Poly]) -> String {
    let mut h = Sha256::new();
    h.update(b"pandora-hybrid-pk-v1\0");
    h.update(ed_pk_hex.as_bytes());
    h.update([0u8]);
    h.update(rho_hex.as_bytes());
    for poly in t {
        for &c in &poly.coeffs {
            h.update(mod_q(c).to_le_bytes());
        }
    }
    format!("sha256:{}", hex_encode(&h.finalize()))
}

fn hash_high_bits(w: &[Poly; K]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"pandora-hybrid-w1-v1\0");
    for poly in w {
        for &c in &poly.coeffs {
            h.update(high_bits(c).to_le_bytes());
        }
    }
    h.finalize().into()
}

/// Deterministic SHA-256 XOF expanding public seed $\rho$ into matrix $A \in R_q^{K \times L}$.
fn expand_matrix_a(rho: &[u8; 32]) -> [[Poly; L]; K] {
    let mut out = [[Poly::zero(), Poly::zero()], [Poly::zero(), Poly::zero()]];
    for (i, row) in out.iter_mut().enumerate() {
        for (j, poly) in row.iter_mut().enumerate() {
            let mut idx = 0usize;
            let mut ctr = 0u32;
            while idx < N {
                let mut h = Sha256::new();
                h.update(b"pandora-hybrid-A-v1\0");
                h.update(rho);
                h.update([i as u8, j as u8]);
                h.update(ctr.to_le_bytes());
                let block = h.finalize();
                for chunk in block.chunks_exact(3) {
                    if idx >= N {
                        break;
                    }
                    let val = ((chunk[0] as u32)
                        | ((chunk[1] as u32) << 8)
                        | (((chunk[2] & 0x7f) as u32) << 16)) as i64;
                    if val < Q {
                        poly.coeffs[idx] = val;
                        idx += 1;
                    }
                }
                ctr += 1;
            }
        }
    }
    out
}

/// Samples a small secret polynomial with coefficients uniformly in $[-\eta, \eta]$.
fn sample_eta(seed: &[u8; 32], poly_idx: u8) -> Poly {
    let mut coeffs = vec![0i64; N];
    let mut idx = 0usize;
    let mut ctr = 0u32;
    let span = (2 * ETA + 1) as u8;
    while idx < N {
        let mut h = Sha256::new();
        h.update(b"pandora-hybrid-eta-v1\0");
        h.update(seed);
        h.update([poly_idx]);
        h.update(ctr.to_le_bytes());
        let block = h.finalize();
        for &b in &block {
            if idx >= N {
                break;
            }
            if b < (255 - (255 % span)) {
                coeffs[idx] = mod_q((b % span) as i64 - ETA);
                idx += 1;
            }
        }
        ctr += 1;
    }
    Poly { coeffs }
}

/// Samples a masking polynomial with coefficients uniformly in $[-\gamma_1, \gamma_1]$.
fn sample_gamma1(nonce_seed: &[u8; 32], mu: &[u8; 32], kappa: u32, poly_idx: u8) -> Poly {
    let mut coeffs = vec![0i64; N];
    let mut idx = 0usize;
    let mut ctr = 0u32;
    let range = (2 * GAMMA1 + 1) as u32;
    while idx < N {
        let mut h = Sha256::new();
        h.update(b"pandora-hybrid-y-v1\0");
        h.update(nonce_seed);
        h.update(mu);
        h.update(kappa.to_le_bytes());
        h.update([poly_idx]);
        h.update(ctr.to_le_bytes());
        let block = h.finalize();
        for chunk in block.chunks_exact(4) {
            if idx >= N {
                break;
            }
            let raw = u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            let val = (raw % range) as i64 - GAMMA1;
            coeffs[idx] = mod_q(val);
            idx += 1;
        }
        ctr += 1;
    }
    Poly { coeffs }
}

/// Deterministic `SampleInBall`: produces a sparse polynomial in $\{-1, 0, +1\}^{256}$ with
/// exact Hamming weight `TAU = 39`.
fn sample_challenge(
    domain: &str,
    mu: &[u8; 32],
    w1_hash: &[u8; 32],
    ed_sig_bytes: &[u8; 64],
    pk_digest: &str,
) -> Poly {
    let mut h = Sha256::new();
    h.update(b"pandora-hybrid-c-v1\0");
    h.update(domain.as_bytes());
    h.update([0u8]);
    h.update(mu);
    h.update(w1_hash);
    h.update(ed_sig_bytes);
    h.update(pk_digest.as_bytes());
    let seed: [u8; 32] = h.finalize().into();

    let mut coeffs = vec![0i64; N];
    let mut stream = Vec::with_capacity(256);
    for ctr in 0u32..8 {
        let mut bh = Sha256::new();
        bh.update(b"pandora-hybrid-ball-v1\0");
        bh.update(seed);
        bh.update(ctr.to_le_bytes());
        stream.extend_from_slice(&bh.finalize());
    }
    let sign_bits = u64::from_le_bytes([
        stream[0], stream[1], stream[2], stream[3], stream[4], stream[5], stream[6], stream[7],
    ]);
    let mut pos = 8usize;
    for i in (N - TAU)..N {
        let j = loop {
            let b = stream[pos] as usize;
            pos += 1;
            if b <= i {
                break b;
            }
        };
        coeffs[i] = coeffs[j];
        let sign = if ((sign_bits >> (i - (N - TAU))) & 1) == 1 {
            -1
        } else {
            1
        };
        coeffs[j] = sign;
    }
    Poly { coeffs }
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn hex_decode_exact<const M: usize>(s: &str) -> Result<[u8; M], ()> {
    if s.len() != M * 2 {
        return Err(());
    }
    let mut out = [0u8; M];
    let bytes = s.as_bytes();
    for i in 0..M {
        let hi = (bytes[i * 2] as char).to_digit(16).ok_or(())? as u8;
        let lo = (bytes[i * 2 + 1] as char).to_digit(16).ok_or(())? as u8;
        out[i] = (hi << 4) | lo;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cyclotomic_ring_wraparound_and_distributivity() {
        let mut x = Poly::zero();
        x.coeffs[1] = 1;
        let mut x255 = Poly::zero();
        x255.coeffs[255] = 1;
        // X * X^255 = X^256 == -1 == Q - 1 (mod X^256 + 1, Q)
        let prod = x.mul_ring(&x255);
        assert_eq!(prod.coeffs[0], Q - 1);
        assert!(prod.coeffs[1..].iter().all(|&c| c == 0));

        let a = sample_eta(&[1u8; 32], 0);
        let b = sample_eta(&[2u8; 32], 1);
        let c = sample_eta(&[3u8; 32], 2);
        assert_eq!(a.mul_ring(&b), b.mul_ring(&a));
        assert_eq!(a.mul_ring(&b.add(&c)), a.mul_ring(&b).add(&a.mul_ring(&c)));
    }

    #[test]
    fn decompose_exact_reconstruction_and_bounds() {
        for sample in [0i64, 1, GAMMA2, GAMMA2 + 1, ALPHA, Q - 1, Q - 42, 123_456] {
            let (r1, r0) = decompose(sample);
            assert!((-GAMMA2..=GAMMA2).contains(&r0));
            assert_eq!(mod_q(r1 * ALPHA + r0), mod_q(sample));
        }
    }

    #[test]
    fn hybrid_ed25519_mlwe_sign_verify_and_reject_forgeries() {
        let sk = HybridLatticeSigningKey::from_seed([0x5a; 32]);
        let pk = sk.verifying_key();
        let wrong_pk = HybridLatticeSigningKey::from_seed([0xa5; 32]).verifying_key();

        let msg = b"Pandora constitutional theorem attestation payload";
        let sig = sk.sign(msg).expect("signature generated");

        assert!(sig.abort_attempts >= 1 && sig.abort_attempts <= MAX_SIGN_ATTEMPTS);
        assert_eq!(
            sig.challenge_c
                .coeffs
                .iter()
                .filter(|&&c| c == 1 || c == -1)
                .count(),
            TAU
        );
        assert!(pk.verify(msg, &sig));

        // 1. Tampered message must fail
        assert!(!pk.verify(b"Pandora constitutional theorem attestation payloae", &sig));
        // 2. Tampered domain context must fail
        assert!(!pk.verify_with_context("wrong-domain", msg, &sig));
        // 3. Wrong verifying key must fail
        assert!(!wrong_pk.verify(msg, &sig));
        // 4. Tampered Ed25519 signature must fail
        let mut bad_ed = sig.clone();
        bad_ed.ed25519_sig_hex = "00".repeat(64);
        assert!(!pk.verify(msg, &bad_ed));
        // 5. Tampered lattice response z must fail
        let mut bad_z = sig.clone();
        bad_z.response_z[0].coeffs[0] += 1;
        assert!(!pk.verify(msg, &bad_z));
        // 6. Oversized z (>= GAMMA1 - BETA) must fail
        let mut big_z = sig.clone();
        big_z.response_z[0].coeffs[0] = GAMMA1;
        assert!(!pk.verify(msg, &big_z));
        // 7. Tampered challenge c must fail
        let mut bad_c = sig.clone();
        if let Some(pos) = bad_c.challenge_c.coeffs.iter().position(|&c| c != 0) {
            bad_c.challenge_c.coeffs[pos] = -bad_c.challenge_c.coeffs[pos];
        }
        assert!(!pk.verify(msg, &bad_c));
    }
}
