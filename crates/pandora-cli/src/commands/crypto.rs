//! Subsystem 3: Cryptographic Zero-Knowledge & Post-Quantum Substrate CLI.
//!
//! Subcommands:
//! - `status`: Inspect cryptographic engine status, Goldilocks/Mersenne fields, and PQ key.
//! - `pq-sign`: Generate post-quantum hybrid attestation signature.
//! - `mpc-eval`: Evaluate homomorphic Beaver triple multiplication and Shamir secret sharing.
//! - `zk-rollup`: Batch aggregate execution receipts into recursive STARK proof bundle.
//! - `zk-verify`: Verify succinct STARK proof bundle soundness.

use super::parse_options;
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::subsystems::crypto::CryptoSubsystem;
use pandora_runtime::swarm_mpc::BeaverTriple;
use serde_json::json;

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().ok_or_else(|| {
        CliError::usage(
            "crypto requires 'status', 'pq-sign', 'mpc-eval', 'zk-rollup', 'zk-verify', 'fed-aggregate', 'fed-verify', 'kzg-commit', 'kzg-verify', 'ckks-encrypt', or 'ckks-rescale'",
        )
    })?;

    match subcommand.as_str() {
        "status" => status(&args[1..]),
        "pq-sign" => pq_sign(&args[1..]),
        "mpc-eval" => mpc_eval(&args[1..]),
        "linear-token-eval" => linear_token_eval(&args[1..]),
        "non-interference-audit" => non_interference_audit(&args[1..]),
        "dp-functor-eval" => dp_functor_eval(&args[1..]),
        "renyi-privacy-audit" => renyi_privacy_audit(&args[1..]),
        "hybrid-sign" => hybrid_sign(&args[1..]),
        "hybrid-verify" => hybrid_verify(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown crypto subcommand '{unknown}'. Available: 'status', 'pq-sign', 'mpc-eval', 'zk-rollup', 'zk-verify', 'fed-aggregate', 'fed-verify', 'kzg-commit', 'kzg-verify', 'ckks-encrypt', 'ckks-rescale', 'tfhe-keygen', 'tfhe-partial-decrypt', 'fe-keygen', 'fe-decrypt', 'blind-ot', 'mpc-multiply', 'lattice-prove', 'lattice-verify', 'vdf-evaluate', 'vdf-verify', 'chsh-evaluate', 'mip-verify', 'dpss-redistribute', 'proactive-refresh', 'fe-inner-product', 'fe-security-audit', 'io-obfuscate', 'io-punctured-audit', 'linear-token-eval', 'non-interference-audit', 'vcg-auction-audit', 'shapley-core-eval', 'threshold-zk-prove', 'fiat-shamir-audit', 'ipfe-eval', 'multi-authority-audit', 'shuffle-prove', 'permutation-audit', 'functional-commit-eval', 'linear-opening-audit', 'sumcheck-prove', 'amortized-iop-audit', 'homomorphic-sign', 'signature-eval-audit', 'vdf-generate', 'vdf-timelock-audit', 'dp-functor-eval', 'renyi-privacy-audit', 'tensor-mps-audit', 'hybrid-sign', 'hybrid-verify'"
        ))),
    }
}

fn status(args: &[String]) -> Result<CommandResult, CliError> {
    let _parsed = parse_options(args, &["config", "data-dir", "workspace", "json"])?;
    let subsystem = CryptoSubsystem::new();
    let status = subsystem.status();

    let display = format!(
        "Cryptographic Subsystem [THANATOS]\n\
         Status: {}\n\
         Prime Fields: {}\n\
         PQ Ed25519 PK: {}...\n\
         MPC Multiplication Result: {}\n\
         Theorems Enforced: {:?}",
        status.status,
        status.prime_fields.join(", "),
        &status.hybrid_pq_verifying_key.classical_pk_hex
            [..16.min(status.hybrid_pq_verifying_key.classical_pk_hex.len())],
        status.mpc_report.beaver_multiplication_result,
        status.theorems_enforced
    );

    Ok(success("crypto status", json!(status), display))
}

fn pq_sign(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["message", "config", "data-dir", "workspace", "json"],
    )?;
    let subsystem = CryptoSubsystem::new();

    let message = parsed
        .value("message")
        .unwrap_or("olympus_attestation_payload");
    let receipt = subsystem.sign_hybrid(message.as_bytes());

    let display = format!(
        "Hybrid Post-Quantum Attestation Receipt\n\
         Classical Sig: {} hex chars\n\
         Lattice Sig: {} hex chars\n\
         Sponge Digest: {}\n\
         Classical Verified: {}\n\
         Quantum Verified: {}\n\
         Theorems: 77, 78, 79",
        receipt.classical_sig_hex.len(),
        receipt.lattice_sig_hex.len(),
        receipt.sponge_digest,
        receipt.classical_verified,
        receipt.quantum_verified
    );

    Ok(success(
        "crypto pq-sign",
        json!({
            "classical_sig_len": receipt.classical_sig_hex.len(),
            "lattice_sig_len": receipt.lattice_sig_hex.len(),
            "sponge_digest": receipt.sponge_digest,
            "timestamp_ms": receipt.timestamp_ms,
            "classical_verified": receipt.classical_verified,
            "quantum_verified": receipt.quantum_verified,
        }),
        display,
    ))
}

fn mpc_eval(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["x", "y", "config", "data-dir", "workspace", "json"])?;
    let subsystem = CryptoSubsystem::new();

    let x: u64 = parsed.value("x").and_then(|v| v.parse().ok()).unwrap_or(42);
    let y: u64 = parsed.value("y").and_then(|v| v.parse().ok()).unwrap_or(13);

    let triple = BeaverTriple {
        a: 17,
        b: 23,
        c: (17 * 23) % subsystem.mpc.prime,
    };
    let result = subsystem.homomorphic_multiply(x, y, &triple);
    let verified = subsystem
        .mpc
        .verify_theorem_85_constant_round(x, y, &triple);

    let display = format!(
        "Homomorphic Beaver Triple MPC Evaluation\n\
         Inputs: x={}, y={}\n\
         Product: {} (mod p)\n\
         Evaluation Verified: {}\n\
         Theorems: 83, 84, 85",
        x, y, result, verified
    );

    Ok(success(
        "crypto mpc-eval",
        json!({
            "x": x,
            "y": y,
            "product": result,
            "prime": subsystem.mpc.prime,
            "verified": verified,
        }),
        display,
    ))
}

fn linear_token_eval(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "token-id",
            "operations",
            "config",
            "data-dir",
            "workspace",
            "json",
        ],
    )?;

    let token_id = parsed.value("token-id").unwrap_or("lin_cap_tok_001");
    let operations = parsed
        .value("operations")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(2);

    let engine = pandora_runtime::linear_capability::LinearCapabilityEngine::default();
    let rep = engine.evaluate_token_linearity(token_id, operations);

    let display = format!(
        "Linear Logic Capability Token Evaluation:\n\
         Token ID: {}\n\
         Operations Executed: {}\n\
         Duplication Attempts Rejected: {}\n\
         Zero Capability Leakage: {}\n\
         Theorems: 221 (Linear Resource Soundness)",
        rep.token_id,
        rep.operations_executed,
        rep.duplication_attempts_rejected,
        rep.zero_leakage_certified
    );

    Ok(success(
        "crypto linear-token-eval",
        json!({
            "linear_token": rep,
            "theorems": [221]
        }),
        display,
    ))
}

fn non_interference_audit(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "high-domain",
            "low-domain",
            "allocated",
            "config",
            "data-dir",
            "workspace",
            "json",
        ],
    )?;

    let high = parsed.value("high-domain").unwrap_or("top_secret_enclave");
    let low = parsed.value("low-domain").unwrap_or("public_observer");
    let allocated = parsed
        .value("allocated")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(16);

    let engine = pandora_runtime::linear_capability::LinearCapabilityEngine::default();
    let rep = engine.audit_non_interference(high, low);
    let recl = engine.evaluate_affine_reclamation(allocated);

    let display = format!(
        "Non-Interference & Affine Reclamation Audit:\n\
         High Security Domain: {}\n\
         Low Security Domain: {}\n\
         Covert Channel Bandwidth: {:.2} bits\n\
         Bisimulation Equivalence Holds: {}\n\
         Reclaimed Tokens Count: {}\n\
         Deadlock-Free Progress: {}\n\
         Theorems: 222 (Non-Interference Confinement), 223 (Affine Memory Reclamation)",
        rep.high_security_domain,
        rep.low_security_domain,
        rep.covert_channel_bandwidth_bits,
        rep.bisimulation_equivalence_holds,
        recl.reclaimed_tokens_count,
        recl.deadlock_free_progress
    );

    Ok(success(
        "crypto non-interference-audit",
        json!({
            "non_interference": rep,
            "affine_reclamation": recl,
            "theorems": [222, 223]
        }),
        display,
    ))
}

fn dp_functor_eval(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "epsilon",
            "alpha",
            "sigma",
            "config",
            "data-dir",
            "workspace",
            "json",
        ],
    )?;
    let eps = parsed
        .value("epsilon")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.5);
    let alpha = parsed
        .value("alpha")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(2.0);
    let sigma = parsed
        .value("sigma")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(1.0);
    let rep = pandora_runtime::differential_privacy::DifferentialPrivacyEngine::default()
        .evaluate_dp_composition(eps, alpha, sigma);
    let display = format!(
        "Differential Privacy Functor Composition:\n  Renyi Bound: {:.6}\n  Theorem 302 Composed: {}",
        rep.composed_renyi_bound, rep.theorem_302_dp_composed
    );
    Ok(success(
        "crypto dp-functor-eval",
        json!({ "dp_composition": rep, "theorems": [302] }),
        display,
    ))
}

fn renyi_privacy_audit(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "divergence",
            "contraction",
            "mu",
            "type-i-alpha",
            "config",
            "data-dir",
            "workspace",
            "json",
        ],
    )?;
    let div = parsed
        .value("divergence")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(1.0);
    let coeff = parsed
        .value("contraction")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.6);
    let mu = parsed
        .value("mu")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(1.0);
    let alpha = parsed
        .value("type-i-alpha")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.05);
    let engine = pandora_runtime::differential_privacy::DifferentialPrivacyEngine::default();
    let rc = engine.audit_renyi_contraction(div, coeff);
    let gd = engine.audit_gaussian_duality(mu, alpha);
    let display = format!(
        "Renyi Contraction & Gaussian DP Duality Audit:\n  Contracted: {}\n  GDP Dual Holds: {}",
        rc.theorem_303_renyi_contracted, gd.theorem_304_gdp_dual_holds
    );
    Ok(success(
        "crypto renyi-privacy-audit",
        json!({ "renyi_contraction": rc, "gaussian_duality": gd, "theorems": [303, 304] }),
        display,
    ))
}

fn hybrid_sign(args: &[String]) -> Result<CommandResult, CliError> {
    use pandora_runtime::hybrid_lattice_sig::HybridLatticeSigningKey;
    use sha2::{Digest, Sha256};

    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "message",
            "seed",
            "context",
            "json",
        ],
    )?;
    let message = parsed
        .value("message")
        .ok_or_else(|| CliError::usage("crypto hybrid-sign requires --message <text>"))?;
    let seed_str = parsed
        .value("seed")
        .unwrap_or("pandora-hybrid-default-seed");
    let context = parsed
        .value("context")
        .unwrap_or("pandora-hybrid-ed25519-mlwe-v1");
    let digest = Sha256::digest(seed_str.as_bytes());
    let mut seed = [0u8; 32];
    seed.copy_from_slice(&digest);

    let sk = HybridLatticeSigningKey::from_seed(seed);
    let pk = sk.verifying_key();
    let sig = sk
        .sign_with_context(context, message.as_bytes())
        .map_err(|err| CliError::execution(err.to_string(), json!({})))?;
    let verified = pk.verify_with_context(context, message.as_bytes(), &sig);

    Ok(success(
        "crypto hybrid-sign",
        json!({
            "context": context,
            "message": message,
            "verified": verified,
            "verifying_key": pk,
            "signature": sig,
        }),
        format!(
            "Hybrid Ed25519 x MLWE/MSIS Signature generated (context='{}', verified={})",
            context, verified
        ),
    ))
}

fn hybrid_verify(args: &[String]) -> Result<CommandResult, CliError> {
    use pandora_runtime::hybrid_lattice_sig::{HybridLatticeSignature, HybridLatticeVerifyingKey};

    let parsed = parse_options(
        args,
        &[
            "config",
            "data-dir",
            "workspace",
            "message",
            "context",
            "vk-json",
            "sig-json",
            "json",
        ],
    )?;
    let message = parsed
        .value("message")
        .ok_or_else(|| CliError::usage("crypto hybrid-verify requires --message <text>"))?;
    let context = parsed
        .value("context")
        .unwrap_or("pandora-hybrid-ed25519-mlwe-v1");
    let vk_json = parsed
        .value("vk-json")
        .ok_or_else(|| CliError::usage("crypto hybrid-verify requires --vk-json <json>"))?;
    let sig_json = parsed
        .value("sig-json")
        .ok_or_else(|| CliError::usage("crypto hybrid-verify requires --sig-json <json>"))?;

    let pk: HybridLatticeVerifyingKey = serde_json::from_str(vk_json)
        .map_err(|err| CliError::usage(format!("invalid --vk-json: {err}")))?;
    let sig: HybridLatticeSignature = serde_json::from_str(sig_json)
        .map_err(|err| CliError::usage(format!("invalid --sig-json: {err}")))?;
    let verified = pk.verify_with_context(context, message.as_bytes(), &sig);

    Ok(success(
        "crypto hybrid-verify",
        json!({
            "context": context,
            "verified": verified,
        }),
        format!(
            "Hybrid Ed25519 x MLWE/MSIS Verification (context='{}'): verified={}",
            context, verified
        ),
    ))
}
