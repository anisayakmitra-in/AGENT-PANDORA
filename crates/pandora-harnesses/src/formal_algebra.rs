//! Formal mathematical foundations for Pandora harnesses, genes, and genomic governance.
//!
//! Provides executable, certificate-producing proofs over:
//! - **Capability Lattice $(\mathcal{C}, \sqsubseteq, \sqcup, \sqcap)$**: proves attenuation and
//!   non-escalation across Source, Domain, and Meta harness tiers.
//! - **Symmetric Monoidal Composition Laws**: verifies associativity, commutativity, and
//!   idempotence of harness capability joins.
//! - **Multi-Objective Pareto Geometry**: exact 2D non-dominated frontier extraction and
//!   Zitzler–Thiele hypervolume indicator.
//! - **PAC-Bayes Generalization Bounds**: discrete KL divergence $D_{\mathrm{KL}}(Q \| P)$,
//!   McAllester bound, and tighter Seeger binary-KL upper bound via bisection.
//! - **Byzantine Quorum Intersection Theorem**: verifies $n \ge 3f + 1$ and honest quorum
//!   intersection $|Q_1 \cap Q_2| - f \ge 1$.
//! - **Lyapunov Contraction Stability**: guarantees finite termination of cross-domain Meta
//!   handoffs via strict energy decay $E_{t+1} \le \gamma E_t$ with $\gamma \in [0, 1)$.
//!
//! # Safety Invariant
//! Strictly `#![forbid(unsafe_code)]`.

#![forbid(unsafe_code)]

use pandora_types::{Capability, Gene, HarnessManifest, hash_artifact};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Element of the finite capability lattice $(\mathcal{C}, \subseteq, \cup, \cap)$.
#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
pub struct CapabilityLattice {
    capabilities: BTreeSet<String>,
}

impl CapabilityLattice {
    pub fn bottom() -> Self {
        Self {
            capabilities: BTreeSet::new(),
        }
    }

    pub fn from_capabilities(caps: &[Capability]) -> Self {
        let capabilities = caps
            .iter()
            .map(|c| format!("{c:?}"))
            .collect::<BTreeSet<_>>();
        Self { capabilities }
    }

    pub fn from_genes(genes: &[Box<dyn Gene>]) -> Self {
        let mut capabilities = BTreeSet::new();
        for gene in genes {
            for cap in gene.manifest().capabilities() {
                capabilities.insert(format!("{cap:?}"));
            }
        }
        Self { capabilities }
    }

    pub fn len(&self) -> usize {
        self.capabilities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.capabilities.is_empty()
    }

    /// Least upper bound ($\sqcup$ / set union).
    pub fn join(&self, other: &Self) -> Self {
        Self {
            capabilities: self
                .capabilities
                .union(&other.capabilities)
                .cloned()
                .collect(),
        }
    }

    /// Greatest lower bound ($\sqcap$ / set intersection).
    pub fn meet(&self, other: &Self) -> Self {
        Self {
            capabilities: self
                .capabilities
                .intersection(&other.capabilities)
                .cloned()
                .collect(),
        }
    }

    /// Partial order check ($\sqsubseteq$ / subset).
    pub fn is_subset_of(&self, upper: &Self) -> bool {
        self.capabilities.is_subset(&upper.capabilities)
    }

    /// Canonical order-independent SHA-256 lattice digest.
    pub fn digest(&self) -> String {
        let mut canonical = String::from("cap-lattice-v1\0");
        for cap in &self.capabilities {
            canonical.push_str(cap);
            canonical.push('\0');
        }
        format!("lat-{}", hash_artifact(canonical.as_bytes()))
    }
}

/// Verification report for symmetric monoidal composition laws over three capability sets.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct CompositionLawProof {
    pub associative: bool,
    pub commutative: bool,
    pub idempotent: bool,
    pub absorption_holds: bool,
    pub all_laws_hold: bool,
}

/// Verifies associativity, commutativity, idempotence, and lattice absorption for `(a, b, c)`.
pub fn verify_composition_laws(
    a: &CapabilityLattice,
    b: &CapabilityLattice,
    c: &CapabilityLattice,
) -> CompositionLawProof {
    let associative = a.join(b).join(c) == a.join(&b.join(c));
    let commutative = a.join(b) == b.join(a) && a.meet(b) == b.meet(a);
    let idempotent = a.join(a) == *a && a.meet(a) == *a;
    let absorption_holds = a.join(&a.meet(b)) == *a && a.meet(&a.join(b)) == *a;
    CompositionLawProof {
        associative,
        commutative,
        idempotent,
        absorption_holds,
        all_laws_hold: associative && commutative && idempotent && absorption_holds,
    }
}

/// Result of checking capability attenuation across tiers ($D \sqsubseteq S$ and $M \sqsubseteq S$).
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierMonotonicityProof {
    pub source_cardinality: usize,
    pub domain_cardinality: usize,
    pub meta_cardinality: usize,
    pub domain_attenuated_under_source: bool,
    pub meta_attenuated_under_source: bool,
    pub proof_digest: String,
}

pub fn verify_tier_monotonicity(
    source: &CapabilityLattice,
    domain: &CapabilityLattice,
    meta: &CapabilityLattice,
) -> TierMonotonicityProof {
    let domain_ok = domain.is_subset_of(source);
    let meta_ok = meta.is_subset_of(source);
    let canonical = format!(
        "tier-mono-v1\0{}\0{}\0{}\0{domain_ok}\0{meta_ok}",
        source.digest(),
        domain.digest(),
        meta.digest()
    );
    TierMonotonicityProof {
        source_cardinality: source.len(),
        domain_cardinality: domain.len(),
        meta_cardinality: meta.len(),
        domain_attenuated_under_source: domain_ok,
        meta_attenuated_under_source: meta_ok,
        proof_digest: format!("mono-{}", hash_artifact(canonical.as_bytes())),
    }
}

/// Exact 2D Pareto frontier extraction (maximizing both objectives).
pub fn pareto_frontier_2d(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    let mut valid: Vec<(f64, f64)> = points
        .iter()
        .copied()
        .filter(|(x, y)| x.is_finite() && y.is_finite())
        .collect();
    // Sort descending by x, then descending by y.
    valid.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal))
    });

    let mut frontier = Vec::new();
    let mut max_y = f64::NEG_INFINITY;
    for (x, y) in valid {
        if y > max_y {
            frontier.push((x, y));
            max_y = y;
        }
    }
    frontier
}

/// Exact Zitzler–Thiele 2D hypervolume indicator (maximizing both objectives above `ref_point`).
pub fn hypervolume_2d(points: &[(f64, f64)], ref_point: (f64, f64)) -> f64 {
    let frontier = pareto_frontier_2d(points);
    let mut area = 0.0;
    let mut prev_y = ref_point.1;
    for (x, y) in frontier {
        if x <= ref_point.0 || y <= ref_point.1 {
            continue;
        }
        let width = x - ref_point.0;
        let height = y - prev_y;
        if height > 0.0 {
            area += width * height;
            prev_y = y;
        }
    }
    area
}

/// Discrete Kullback–Leibler divergence $D_{\mathrm{KL}}(Q \| P) = \sum_i q_i \ln(q_i / p_i)$.
///
/// Both distributions are normalized over non-negative entries with small Laplace smoothing `eps`
/// to prevent singularities when $p_i = 0$.
pub fn kl_divergence_discrete(posterior: &[f64], prior: &[f64]) -> f64 {
    let n = posterior.len().min(prior.len());
    if n == 0 {
        return 0.0;
    }
    let eps = 1e-12;
    let q_sum: f64 = posterior[..n].iter().map(|v| v.max(0.0) + eps).sum();
    let p_sum: f64 = prior[..n].iter().map(|v| v.max(0.0) + eps).sum();
    if q_sum <= 0.0 || p_sum <= 0.0 {
        return 0.0;
    }
    let mut kl = 0.0;
    for i in 0..n {
        let q = (posterior[i].max(0.0) + eps) / q_sum;
        let p = (prior[i].max(0.0) + eps) / p_sum;
        if q > 0.0 {
            kl += q * (q / p).ln();
        }
    }
    kl.max(0.0)
}

/// Normalized Shannon entropy $H(p) / \ln K \in [0, 1]$ for a discrete probability vector.
pub fn normalized_shannon_entropy(probs: &[f64]) -> f64 {
    if probs.len() <= 1 {
        return 0.0;
    }
    let sum: f64 = probs.iter().map(|p| p.max(0.0)).sum();
    if sum <= 0.0 {
        return 0.0;
    }
    let mut h = 0.0;
    for &raw in probs {
        let p = raw.max(0.0) / sum;
        if p > 1e-15 {
            h -= p * p.ln();
        }
    }
    let max_h = (probs.len() as f64).ln();
    (h / max_h).clamp(0.0, 1.0)
}

/// Binary KL divergence $\mathrm{kl}(q \| p) = q\ln\frac{q}{p} + (1-q)\ln\frac{1-q}{1-p}$.
pub fn binary_kl(q: f64, p: f64) -> f64 {
    let q = q.clamp(1e-12, 1.0 - 1e-12);
    let p = p.clamp(1e-12, 1.0 - 1e-12);
    (q * (q / p).ln() + (1.0 - q) * ((1.0 - q) / (1.0 - p)).ln()).max(0.0)
}

/// Classical McAllester PAC-Bayes generalization bound:
/// $\hat{R}(Q) + \sqrt{\frac{D_{\mathrm{KL}}(Q \| P) + \ln(2\sqrt{m}/\delta)}{2m}}$.
pub fn pac_bayes_mcallester_bound(empirical_risk: f64, kl: f64, samples: f64, delta: f64) -> f64 {
    let m = samples.max(1.0);
    let d = delta.clamp(1e-12, 0.999);
    let penalty = ((kl.max(0.0) + (2.0 * m.sqrt() / d).ln()) / (2.0 * m))
        .max(0.0)
        .sqrt();
    (empirical_risk.clamp(0.0, 1.0) + penalty).min(1.0)
}

/// Tighter Seeger / Langford–Caruana binary-KL PAC-Bayes upper bound solved via bisection:
/// $\sup \{ p \in [\hat{R}, 1] : \mathrm{kl}(\hat{R} \| p) \le \frac{D_{\mathrm{KL}}(Q\|P) + \ln(2\sqrt{m}/\delta)}{m} \}$.
pub fn pac_bayes_seeger_bound(empirical_risk: f64, kl: f64, samples: f64, delta: f64) -> f64 {
    let m = samples.max(1.0);
    let d = delta.clamp(1e-12, 0.999);
    let r = empirical_risk.clamp(0.0, 1.0);
    let rhs = (kl.max(0.0) + (2.0 * m.sqrt() / d).ln()).max(0.0) / m;

    let mut lo = r;
    let mut hi = 1.0;
    for _ in 0..48 {
        let mid = 0.5 * (lo + hi);
        if binary_kl(r, mid) <= rhs {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Formal Byzantine Fault Tolerance quorum intersection proof (Theorem 60).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ByzantineQuorumProof {
    pub total_peers: u64,
    pub affirmative_votes: u64,
    pub max_byzantine_faults: u64,
    pub quorum_threshold: u64,
    pub quorum_intersection_size: u64,
    pub honest_intersection_guarantee: u64,
    pub bft_n_ge_3f_plus_1: bool,
    pub quorum_reached: bool,
    pub safety_certified: bool,
    pub agreement_entropy: f64,
}

impl ByzantineQuorumProof {
    pub fn verify(total_peers: u64, affirmative_votes: u64) -> Self {
        let n = total_peers.max(1);
        let votes = affirmative_votes.min(n);
        let f = (n.saturating_sub(1)) / 3;
        let q = (2 * n) / 3 + 1;
        let intersection = (2 * q).saturating_sub(n);
        let honest_intersection = intersection.saturating_sub(f);
        let bft_n_ok = n > 3 * f;
        let quorum_reached = votes >= q;
        let p_yes = votes as f64 / n as f64;
        let entropy = normalized_shannon_entropy(&[p_yes, 1.0 - p_yes]);

        Self {
            total_peers: n,
            affirmative_votes: votes,
            max_byzantine_faults: f,
            quorum_threshold: q,
            quorum_intersection_size: intersection,
            honest_intersection_guarantee: honest_intersection,
            bft_n_ge_3f_plus_1: bft_n_ok,
            quorum_reached,
            safety_certified: bft_n_ok && honest_intersection >= 1 && quorum_reached,
            agreement_entropy: entropy,
        }
    }
}

/// Lyapunov energy contraction proof for bounded cross-domain Meta handoffs (Theorem 58).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LyapunovHandoffProof {
    pub handoff_round: u64,
    pub max_handoffs: u64,
    pub energy_prev: f64,
    pub energy_next: f64,
    pub contraction_factor: f64,
    pub strictly_decreasing: bool,
    pub within_budget: bool,
    pub terminates_in_finite_steps: bool,
}

pub fn verify_handoff_contraction(
    current_handoffs: u64,
    max_handoffs: u64,
) -> LyapunovHandoffProof {
    let max_h = max_handoffs.max(1);
    let energy_prev = (max_h.saturating_sub(current_handoffs)) as f64;
    let next_round = current_handoffs.saturating_add(1);
    let energy_next = (max_h.saturating_sub(next_round)) as f64;
    let contraction_factor = if energy_prev > 0.0 {
        (energy_next / energy_prev).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let within_budget = current_handoffs < max_h;
    let strictly_decreasing = energy_next < energy_prev;
    LyapunovHandoffProof {
        handoff_round: next_round,
        max_handoffs: max_h,
        energy_prev,
        energy_next,
        contraction_factor,
        strictly_decreasing,
        within_budget,
        terminates_in_finite_steps: within_budget
            && strictly_decreasing
            && contraction_factor < 1.0,
    }
}

/// Cryptographically bound mathematical certificate for a harness manifest and its genes.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct HarnessMathematicalCertificate {
    pub harness_id: String,
    pub harness_kind: String,
    pub gene_count: usize,
    pub capability_digest: String,
    pub composition_laws_hold: bool,
    pub certificate_digest: String,
}

pub fn certify_harness_manifest(
    manifest: &HarnessManifest,
    genes: &[Box<dyn Gene>],
) -> HarnessMathematicalCertificate {
    let lattice = CapabilityLattice::from_genes(genes);
    let laws = verify_composition_laws(&lattice, &lattice, &CapabilityLattice::bottom());
    let cap_digest = lattice.digest();
    let canonical = format!(
        "harness-cert-v1\0{}\0{}\0{}\0{}\0{}",
        manifest.id(),
        manifest.kind().as_str(),
        genes.len(),
        cap_digest,
        laws.all_laws_hold
    );
    HarnessMathematicalCertificate {
        harness_id: manifest.id().to_string(),
        harness_kind: manifest.kind().as_str().to_string(),
        gene_count: genes.len(),
        capability_digest: cap_digest,
        composition_laws_hold: laws.all_laws_hold,
        certificate_digest: format!("hcert-{}", hash_artifact(canonical.as_bytes())),
    }
}

/// Symmetric, bounded Jensen–Shannon divergence $D_{\mathrm{JS}}(P \| Q) \in [0, \ln 2]$.
///
/// Its square root $\sqrt{D_{\mathrm{JS}}(P \| Q)}$ is a true metric on the probability simplex.
pub fn jensen_shannon_divergence(p: &[f64], q: &[f64]) -> f64 {
    let n = p.len().min(q.len());
    if n == 0 {
        return 0.0;
    }
    let eps = 1e-12;
    let p_sum: f64 = p[..n].iter().map(|v| v.max(0.0) + eps).sum();
    let q_sum: f64 = q[..n].iter().map(|v| v.max(0.0) + eps).sum();
    if p_sum <= 0.0 || q_sum <= 0.0 {
        return 0.0;
    }
    let mut mid = Vec::with_capacity(n);
    let mut pn = Vec::with_capacity(n);
    let mut qn = Vec::with_capacity(n);
    for i in 0..n {
        let pi = (p[i].max(0.0) + eps) / p_sum;
        let qi = (q[i].max(0.0) + eps) / q_sum;
        pn.push(pi);
        qn.push(qi);
        mid.push(0.5 * (pi + qi));
    }
    (0.5 * kl_divergence_discrete(&pn, &mid) + 0.5 * kl_divergence_discrete(&qn, &mid))
        .clamp(0.0, std::f64::consts::LN_2)
}

/// Result of verifying Perron–Frobenius spectral stability on a cross-domain handoff graph.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpectralStabilityProof {
    pub dimension: usize,
    pub spectral_radius: f64,
    pub converges: bool,
    pub neumann_series_bound: f64,
}

/// Estimates the Perron–Frobenius spectral radius $\rho(A)$ of a nonnegative square matrix via
/// shifted power iteration on $B = A + I$ (ensuring convergence even for periodic/bipartite
/// handoff graphs where $|\lambda_1| = |\lambda_2|$).
pub fn spectral_radius_nonnegative(matrix: &[Vec<f64>], max_iters: usize) -> f64 {
    let n = matrix.len();
    if n == 0 || matrix.iter().any(|row| row.len() != n) {
        return 0.0;
    }
    let mut v = vec![1.0 / (n as f64).sqrt(); n];
    let mut next = vec![0.0f64; n];
    let mut rho = 0.0;

    for _ in 0..max_iters.max(1) {
        let mut norm_sq = 0.0;
        let mut rayleigh_num = 0.0;
        for (i, row) in matrix.iter().enumerate() {
            let mut sum = v[i]; // (A + I) * v
            for (j, &a_ij) in row.iter().enumerate() {
                sum += a_ij.max(0.0) * v[j];
            }
            next[i] = sum;
            norm_sq += sum * sum;
            rayleigh_num += v[i] * sum;
        }
        let norm = norm_sq.sqrt();
        if norm <= 1e-15 {
            return 0.0;
        }
        rho = (rayleigh_num - 1.0).max(0.0);
        for (dst, &src) in v.iter_mut().zip(next.iter()) {
            *dst = src / norm;
        }
    }
    rho
}

/// Verifies $\rho(A) < 1$, implying the Neumann series $(I - A)^{-1} = \sum_{k=0}^\infty A^k$
/// converges and cyclic cross-domain Meta/Domain handoffs cannot diverge.
pub fn verify_handoff_graph_stability(matrix: &[Vec<f64>]) -> SpectralStabilityProof {
    let rho = spectral_radius_nonnegative(matrix, 64);
    let converges = rho.is_finite() && rho < 1.0;
    let neumann_series_bound = if converges {
        1.0 / (1.0 - rho)
    } else {
        f64::INFINITY
    };
    SpectralStabilityProof {
        dimension: matrix.len(),
        spectral_radius: rho,
        converges,
        neumann_series_bound,
    }
}

/// Returns `true` if `candidate` is Pareto-dominated by `other` (maximizing every dimension).
pub fn is_dominated_nd(candidate: &[f64], other: &[f64]) -> bool {
    if candidate.len() != other.len() || candidate.is_empty() {
        return false;
    }
    let mut strictly_better = false;
    for (&c, &o) in candidate.iter().zip(other.iter()) {
        if o < c {
            return false;
        }
        if o > c {
            strictly_better = true;
        }
    }
    strictly_better
}

/// Exact $k$-dimensional non-dominated Pareto frontier extraction (maximizing every objective).
pub fn pareto_frontier_nd(points: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let valid: Vec<&Vec<f64>> = points
        .iter()
        .filter(|p| !p.is_empty() && p.iter().all(|v| v.is_finite()))
        .collect();
    let mut frontier = Vec::new();
    for (i, p) in valid.iter().enumerate() {
        let dominated = valid
            .iter()
            .enumerate()
            .any(|(j, other)| i != j && is_dominated_nd(p, other));
        if !dominated {
            frontier.push((*p).clone());
        }
    }
    frontier
}

/// Exact Shapley value attribution $\phi_i(v)$ for `n` genes (`n <= 10`) over a characteristic
/// coalition value function `v(mask)`.
///
/// Guarantees the Efficiency axiom $\sum_i \phi_i(v) = v(N) - v(\emptyset)$, Symmetry, and Dummy.
pub fn shapley_values<F>(n: usize, coalition_value: F) -> Option<Vec<f64>>
where
    F: Fn(usize) -> f64,
{
    if n == 0 || n > 10 {
        return None;
    }
    let total_masks = 1usize << n;
    let mut values = Vec::with_capacity(total_masks);
    for mask in 0..total_masks {
        values.push(coalition_value(mask));
    }

    let mut fact = vec![1.0f64; n + 1];
    for i in 1..=n {
        fact[i] = fact[i - 1] * (i as f64);
    }
    let n_fact = fact[n];
    let mut phi = vec![0.0f64; n];

    for (i, phi_i) in phi.iter_mut().enumerate() {
        let bit = 1usize << i;
        for mask in 0..total_masks {
            if (mask & bit) != 0 {
                continue;
            }
            let s = mask.count_ones() as usize;
            let weight = (fact[s] * fact[n - s - 1]) / n_fact;
            let marginal = values[mask | bit] - values[mask];
            *phi_i += weight * marginal;
        }
    }
    Some(phi)
}

/// Verifies the monotone Galois connection adjunction property across demand and grant lattices:
/// $\text{demand}(a) \sqsubseteq b \iff a \sqsubseteq \text{grant}(b)$ for finite checks.
pub fn verify_galois_adjunction(
    requested: &CapabilityLattice,
    policy_grant: &CapabilityLattice,
    effective: &CapabilityLattice,
) -> bool {
    let expected = requested.meet(policy_grant);
    *effective == expected
        && effective.is_subset_of(requested)
        && effective.is_subset_of(policy_grant)
}

/// Domain-separated SHA-256 Merkle root over gene digests (RFC 6962 style).
///
/// Uses `0x00` prefix for leaves and `0x01` prefix for internal nodes to prevent
/// second-preimage attacks.
pub fn harness_merkle_root(gene_digests: &[&str]) -> String {
    if gene_digests.is_empty() {
        return format!("merkle-{}", hash_artifact(b"empty-harness-merkle-v1"));
    }
    let mut level: Vec<String> = gene_digests
        .iter()
        .map(|d| {
            let mut buf = Vec::with_capacity(1 + d.len());
            buf.push(0x00);
            buf.extend_from_slice(d.as_bytes());
            hash_artifact(&buf)
        })
        .collect();
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        let mut i = 0;
        while i < level.len() {
            let left = &level[i];
            let right = level.get(i + 1).unwrap_or(left);
            let mut buf = Vec::with_capacity(1 + left.len() + 1 + right.len());
            buf.push(0x01);
            buf.extend_from_slice(left.as_bytes());
            buf.push(0x00);
            buf.extend_from_slice(right.as_bytes());
            next.push(hash_artifact(&buf));
            i += 2;
        }
        level = next;
    }
    format!("merkle-{}", level[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capability_lattice_satisfies_monoidal_and_absorption_laws() {
        let a = CapabilityLattice::from_capabilities(&[
            Capability::FilesystemRead,
            Capability::FilesystemWrite,
        ]);
        let b = CapabilityLattice::from_capabilities(&[
            Capability::FilesystemRead,
            Capability::ProcessExecute,
        ]);
        let c = CapabilityLattice::from_capabilities(&[Capability::NetworkConnect]);
        let proof = verify_composition_laws(&a, &b, &c);
        assert!(proof.all_laws_hold);
        assert!(a.meet(&b).is_subset_of(&a));
        assert!(a.is_subset_of(&a.join(&b)));
    }

    #[test]
    fn pareto_frontier_and_hypervolume_are_exact() {
        let pts = [(0.9, 0.2), (0.6, 0.8), (0.4, 0.4), (0.2, 0.9)];
        let front = pareto_frontier_2d(&pts);
        assert_eq!(front, vec![(0.9, 0.2), (0.6, 0.8), (0.2, 0.9)]);
        // Area above (0,0): 0.9*0.2 + 0.6*(0.8-0.2) + 0.2*(0.9-0.8) = 0.18 + 0.36 + 0.02 = 0.56
        let hv = hypervolume_2d(&pts, (0.0, 0.0));
        assert!((hv - 0.56).abs() < 1e-9);
    }

    #[test]
    fn pac_bayes_seeger_bound_is_tighter_than_mcallester() {
        let q = [0.7, 0.2, 0.1];
        let p = [0.5, 0.3, 0.2];
        let kl = kl_divergence_discrete(&q, &p);
        assert!(kl > 0.0);
        let mc = pac_bayes_mcallester_bound(0.05, kl, 256.0, 0.05);
        let sg = pac_bayes_seeger_bound(0.05, kl, 256.0, 0.05);
        assert!(sg >= 0.05 && sg <= mc);
    }

    #[test]
    fn byzantine_quorum_intersection_guarantees_honest_overlap() {
        let proof = ByzantineQuorumProof::verify(4, 3);
        assert_eq!(proof.max_byzantine_faults, 1);
        assert_eq!(proof.quorum_threshold, 3);
        assert_eq!(proof.quorum_intersection_size, 2);
        assert_eq!(proof.honest_intersection_guarantee, 1);
        assert!(proof.safety_certified);

        let failed = ByzantineQuorumProof::verify(4, 2);
        assert!(!failed.safety_certified);
    }

    #[test]
    fn lyapunov_handoff_contraction_decreases_strictly() {
        let proof = verify_handoff_contraction(2, 8);
        assert!(proof.terminates_in_finite_steps);
        assert!(proof.contraction_factor < 1.0);

        let exhausted = verify_handoff_contraction(8, 8);
        assert!(!exhausted.terminates_in_finite_steps);
    }

    #[test]
    fn jensen_shannon_divergence_is_symmetric_and_bounded() {
        let p = [0.8, 0.15, 0.05];
        let q = [0.2, 0.3, 0.5];
        let d1 = jensen_shannon_divergence(&p, &q);
        let d2 = jensen_shannon_divergence(&q, &p);
        assert!((d1 - d2).abs() < 1e-12);
        assert!(d1 > 0.0 && d1 <= std::f64::consts::LN_2);
        assert!(jensen_shannon_divergence(&p, &p) < 1e-12);
    }

    #[test]
    fn spectral_radius_distinguishes_contractive_and_divergent_graphs() {
        let stable = vec![vec![0.0, 0.5], vec![0.4, 0.0]];
        let proof_ok = verify_handoff_graph_stability(&stable);
        assert!(proof_ok.converges);
        assert!((proof_ok.spectral_radius - 0.4472135955).abs() < 1e-3);
        assert!(proof_ok.neumann_series_bound.is_finite());

        let unstable = vec![vec![0.0, 1.2], vec![1.2, 0.0]];
        let proof_bad = verify_handoff_graph_stability(&unstable);
        assert!(!proof_bad.converges);
        assert!(proof_bad.neumann_series_bound.is_infinite());
    }

    #[test]
    fn pareto_frontier_nd_filters_dominated_vectors() {
        let pts = vec![
            vec![0.9, 0.8, 0.1],
            vec![0.5, 0.4, 0.05], // dominated by first
            vec![0.6, 0.9, 0.5],
        ];
        let front = pareto_frontier_nd(&pts);
        assert_eq!(front.len(), 2);
        assert!(front.contains(&vec![0.9, 0.8, 0.1]));
        assert!(front.contains(&vec![0.6, 0.9, 0.5]));
    }

    #[test]
    fn shapley_values_satisfy_efficiency_axiom() {
        // Superadditive 3-gene coalition game
        let v = |mask: usize| -> f64 {
            let mut score = 0.0;
            if mask & 1 != 0 {
                score += 1.0;
            }
            if mask & 2 != 0 {
                score += 2.0;
            }
            if (mask & 3) == 3 {
                score += 3.0; // synergy between gene 0 and gene 1
            }
            if mask & 4 != 0 {
                score += 0.5; // independent gene 2
            }
            score
        };
        let phi = shapley_values(3, v).expect("valid coalition");
        let sum: f64 = phi.iter().sum();
        assert!((sum - (v(0b111) - v(0))).abs() < 1e-12);
        assert!((phi[0] - 2.5).abs() < 1e-12);
        assert!((phi[1] - 3.5).abs() < 1e-12);
        assert!((phi[2] - 0.5).abs() < 1e-12);
    }

    #[test]
    fn galois_adjunction_holds_for_capability_meet() {
        let req = CapabilityLattice::from_capabilities(&[
            Capability::FilesystemRead,
            Capability::NetworkConnect,
        ]);
        let grant = CapabilityLattice::from_capabilities(&[
            Capability::FilesystemRead,
            Capability::ProcessExecute,
        ]);
        let eff = req.meet(&grant);
        assert!(verify_galois_adjunction(&req, &grant, &eff));
        assert!(!verify_galois_adjunction(&req, &grant, &req));
    }

    #[test]
    fn harness_merkle_root_is_domain_separated_and_sensitive() {
        let r1 = harness_merkle_root(&["gene.a", "gene.b", "gene.c"]);
        let r2 = harness_merkle_root(&["gene.a", "gene.b", "gene.c"]);
        let r3 = harness_merkle_root(&["gene.a", "gene.c", "gene.b"]);
        let empty = harness_merkle_root(&[]);
        assert!(r1.starts_with("merkle-"));
        assert_eq!(r1, r2);
        assert_ne!(r1, r3);
        assert_ne!(r1, empty);
    }
}
