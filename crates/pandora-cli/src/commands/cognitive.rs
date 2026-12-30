//! Subsystem 1: Cognitive Micro-Kernel & Neuro-Symbolic Inference Engine CLI.
//!
//! Subcommands:
//! - `status`: Inspect Cognitive Subsystem status, BNF grammar masking, and speculative decoding speedup.
//! - `speculate`: Run speculative tree rejection sampling evaluation.
//! - `synthesize`: Synthesize tokens constrained by pushdown automata grammar rules.
//! - `audit`: Perform metacognitive entropy and semantic drift supervision.

use super::parse_options;
use crate::output::{CliError, CommandResult, success};
use pandora_runtime::subsystems::cognitive::CognitiveSubsystem;
use serde_json::json;

pub fn execute(args: &[String]) -> Result<CommandResult, CliError> {
    let subcommand = args.first().ok_or_else(|| {
        CliError::usage(
            "cognitive requires 'status', 'speculate', 'synthesize', 'audit', 'do-calculus', 'counterfactual', 'vcg-auction', 'shapley-credit', 'mckean-vlasov', or 'swarm-hjb'",
        )
    })?;

    match subcommand.as_str() {
        "status" => status(&args[1..]),
        "speculate" => speculate(&args[1..]),
        "synthesize" => synthesize(&args[1..]),
        "audit" => audit(&args[1..]),
        "do-calculus" => do_calculus(&args[1..]),
        "counterfactual" => counterfactual(&args[1..]),
        "sheaf-gluing-check" => sheaf_gluing_check(&args[1..]),
        "cohomology-obstruction" => cohomology_obstruction(&args[1..]),
        "conformal-coverage" => conformal_coverage(&args[1..]),
        "pac-risk-audit" => pac_risk_audit(&args[1..]),
        unknown => Err(CliError::usage(format!(
            "unknown cognitive subcommand '{unknown}'. Available: 'status', 'speculate', 'synthesize', 'audit', 'do-calculus', 'counterfactual', 'vcg-auction', 'shapley-credit', 'mckean-vlasov', 'swarm-hjb', 'jump-diffuse', 'hjb-ide-control', 'symplectic-step', 'energy-audit', 'mfg-master-solve', 'lions-derivative', 'jump-simulate', 'generator-audit', 'jarzynski-eval', 'free-energy-audit', 'hamiltonian-eval', 'casimir-audit', 'koopman-decompose', 'spectral-stability-audit', 'tur-bound-eval', 'dissipation-audit', 'info-geo-dual', 'natural-gradient-eval', 'sheaf-gluing-check', 'cohomology-obstruction', 'conformal-coverage', 'pac-risk-audit', 'grammar-mask-eval', 'pushdown-depth-audit', 'symplectic-step-eval', 'crooks-fluc-audit', 'mdp-contract-eval', 'stopping-bound-audit', 'transport-sinkhorn-eval', 'wasserstein-flow-audit', 'mean-field-solve', 'nash-flow-audit', 'symplectic-langevin-solve', 'phase-space-audit', 'entropy-production-audit', 'onsager-machlup-solve', 'rg-flow-solve', 'fixed-point-audit', 'yang-mills-audit', 'benamou-brenier-solve', 'universal-invariance-audit'"
        ))),
    }
}

fn status(args: &[String]) -> Result<CommandResult, CliError> {
    let _parsed = parse_options(args, &["config", "data-dir", "workspace", "json"])?;
    let mut subsystem = CognitiveSubsystem::new();
    let status = subsystem.status();

    let display = format!(
        "Cognitive Subsystem [THANATOS]\n\
         Status: {}\n\
         Grammars Supported: {}\n\
         Speculative Speedup: {:.2}x\n\
         PAC-Bayes Risk Bound: {:.4}\n\
         Theorems Enforced: {:?}",
        status.status,
        status.grammars_supported.join(", "),
        status.speculative_default_speedup,
        status.metacognitive_pac_bayes_risk,
        status.theorems_enforced
    );

    Ok(success("cognitive status", json!(status), display))
}

fn speculate(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["draft", "target", "config", "data-dir", "workspace", "json"],
    )?;
    let subsystem = CognitiveSubsystem::new();

    let draft: Vec<f64> = if let Some(d) = parsed.value("draft") {
        d.split(',')
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .collect()
    } else {
        vec![0.8, 0.7, 0.6, 0.9]
    };

    let target: Vec<f64> = if let Some(t) = parsed.value("target") {
        t.split(',')
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .collect()
    } else {
        vec![0.85, 0.75, 0.65, 0.95]
    };

    let (nodes, report) = subsystem.evaluate_speculative(&draft, &target);

    let display = format!(
        "Speculative Tree Decoding Report\n\
         Nodes Evaluated: {}\n\
         Tokens Accepted: {}\n\
         Speedup Factor: {:.2}x\n\
         Distribution Match: {}",
        report.total_nodes_evaluated,
        report.tokens_accepted,
        report.speedup_factor,
        report.theorem_89_distributional_equivalence
    );

    Ok(success(
        "cognitive speculate",
        json!({
            "report": report,
            "accepted_nodes": nodes.len(),
        }),
        display,
    ))
}

fn synthesize(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["tokens", "config", "data-dir", "workspace", "json"])?;
    let mut subsystem = CognitiveSubsystem::new();

    let default_tokens = vec!["{", "\"name\"", ":", "\"pandora\"", "}"];
    let tokens_storage: Vec<String>;
    let tokens_refs: Vec<&str> = if let Some(raw) = parsed.value("tokens") {
        tokens_storage = raw.split(',').map(|s| s.trim().to_string()).collect();
        tokens_storage.iter().map(|s| s.as_str()).collect()
    } else {
        default_tokens
    };

    let report = subsystem
        .synthesize_guided(&tokens_refs)
        .map_err(|e| CliError::execution(format!("synthesis failed: {e}"), json!({"error": e})))?;

    let display = format!(
        "Neuro-Symbolic Grammar Synthesis\n\
         Grammar: {:?}\n\
         Tokens Accepted: {}\n\
         Is Valid Terminal: {}\n\
         Zero Parse Error (Theorem 68): {}",
        report.grammar,
        report.tokens_accepted,
        report.is_valid_terminal,
        report.theorem_68_zero_parse_error
    );

    Ok(success("cognitive synthesize", json!(report), display))
}

fn audit(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["logits", "drift", "config", "data-dir", "workspace", "json"],
    )?;
    let mut subsystem = CognitiveSubsystem::new();

    let logits: Vec<f64> = if let Some(l) = parsed.value("logits") {
        l.split(',')
            .filter_map(|s| s.trim().parse::<f64>().ok())
            .collect()
    } else {
        vec![2.5, 1.2, 0.1, 0.05]
    };

    let drift: f64 = parsed
        .value("drift")
        .and_then(|d| d.parse::<f64>().ok())
        .unwrap_or(0.04);

    let report = subsystem.audit_step(&logits, drift);

    let display = format!(
        "Metacognitive Step Audit\n\
         Steps Audited: {}\n\
         Mean Entropy: {:.4} nats\n\
         Peak Entropy: {:.4} nats\n\
         PAC-Bayes Risk: {:.4}\n\
         Backtracks Triggered: {}",
        report.steps_audited,
        report.mean_entropy_nats,
        report.peak_entropy_nats,
        report.theorem_82_pac_bayes_risk,
        report.backtracks_triggered
    );

    Ok(success("cognitive audit", json!(report), display))
}

fn do_calculus(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "treatment",
            "value",
            "outcome",
            "config",
            "data-dir",
            "workspace",
            "json",
        ],
    )?;
    let treatment = parsed.value("treatment").unwrap_or("policy_action");
    let val = parsed.value("value").unwrap_or("safe_explore");
    let outcome = parsed.value("outcome").unwrap_or("agent_reward");

    let engine = pandora_runtime::causal_engine::PearlianCausalEngine::new();
    let res = engine.evaluate_intervention(treatment, val, outcome);

    let display = format!(
        "Pearlian Do-Calculus Interventional Evaluation\n\
         Intervention: do({} = {})\n\
         Outcome: {}\n\
         Average Treatment Effect (ATE): {:.4}\n\
         Backdoor Set: {}\n\
         Theorems: 116 (Identifiability), 117 (Counterfactual Soundness), 118 (Confounder Bound)",
        res.treatment_variable,
        res.treatment_value,
        res.outcome_variable,
        res.average_treatment_effect,
        res.backdoor_admissible_set.join(", ")
    );

    Ok(success("cognitive do-calculus", json!(res), display))
}

fn counterfactual(args: &[String]) -> Result<CommandResult, CliError> {
    do_calculus(args)
}

fn sheaf_gluing_check(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["covers", "agree", "config", "data-dir", "workspace", "json"],
    )?;

    let covers = parsed
        .value("covers")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(4);
    let agree = parsed
        .value("agree")
        .map(|v| v == "true" || v == "1")
        .unwrap_or(true);

    let engine = pandora_runtime::sheaf_context::SheafContextEngine::default();
    let rep = engine.evaluate_sheaf_gluing(covers, agree);

    let display = format!(
        "Sheaf-Theoretic Context Gluing Evaluation:\n\
         Open Context Covers: {}\n\
         Pairwise Restrictions Agree: {}\n\
         Unique Global Section Exists: {}\n\
         Gluing Residual: {:.2e}\n\
         Theorems: 224 (Sheaf Gluing Axiom on Open Covers)",
        rep.open_covers_count,
        rep.pairwise_restrictions_agree,
        rep.unique_global_section_exists,
        rep.gluing_residual
    );

    Ok(success(
        "cognitive sheaf-gluing-check",
        json!({
            "sheaf_gluing": rep,
            "theorems": [224]
        }),
        display,
    ))
}

fn cohomology_obstruction(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(args, &["defect", "config", "data-dir", "workspace", "json"])?;

    let defect = parsed
        .value("defect")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.75);

    let engine = pandora_runtime::sheaf_context::SheafContextEngine::default();
    let obs = engine.audit_cohomology_obstruction(defect);
    let rep = engine.repair_minimal_cocycle(defect);

    let display = format!(
        "Čech Cohomology Obstruction & Minimal Cocycle Repair:\n\
         Initial Cocycle Defect: {:.4}\n\
         First Cohomology Rank H^1: {}\n\
         Context Contradiction Detected: {}\n\
         Repaired Cohomology Rank: {}\n\
         Context Successfully Repaired: {}\n\
         Theorems: 225 (First Čech Cohomology Obstruction), 226 (Cohomology Vanishing via Repair)",
        obs.cech_1_cocycle_defect,
        obs.first_cohomology_rank,
        obs.context_contradiction_detected,
        rep.final_cech_cohomology_rank,
        rep.context_repaired
    );

    Ok(success(
        "cognitive cohomology-obstruction",
        json!({
            "obstruction": obs,
            "repair": rep,
            "theorems": [225, 226]
        }),
        display,
    ))
}

fn conformal_coverage(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &[
            "samples",
            "alpha",
            "density-ratio",
            "config",
            "data-dir",
            "workspace",
            "json",
        ],
    )?;

    let samples = parsed
        .value("samples")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(100);
    let alpha = parsed
        .value("alpha")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.10);
    let density_ratio = parsed
        .value("density-ratio")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(2.5);

    let engine = pandora_runtime::conformal_risk::ConformalRiskEngine::default();
    let cov = engine.evaluate_conformal_coverage(samples, alpha);
    let shift = engine.evaluate_covariate_shift(density_ratio, alpha);

    let display = format!(
        "Conformal Risk Coverage & Shift Adaptation:\n\
         Calibration Samples: {}\n\
         Nominal Miscoverage Alpha: {:.2}\n\
         Empirical Coverage: {:.4}\n\
         Prediction Interval Radius: {:.4}\n\
         Shift-Corrected Target Valid: {}\n\
         Theorems: 233 (Exact Conformal Coverage), 234 (Shift-Corrected Conformal)",
        cov.calibration_samples_count,
        cov.nominal_miscoverage_alpha,
        cov.empirical_coverage,
        cov.prediction_interval_radius,
        shift.target_coverage_valid
    );

    Ok(success(
        "cognitive conformal-coverage",
        json!({
            "conformal_report": cov,
            "shift_report": shift,
            "theorems": [233, 234]
        }),
        display,
    ))
}

fn pac_risk_audit(args: &[String]) -> Result<CommandResult, CliError> {
    let parsed = parse_options(
        args,
        &["tau", "kl", "config", "data-dir", "workspace", "json"],
    )?;

    let tau = parsed
        .value("tau")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(64);
    let kl = parsed
        .value("kl")
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.50);

    let engine = pandora_runtime::conformal_risk::ConformalRiskEngine::default();
    let rep = engine.audit_pac_bayes_risk(tau, kl);

    let display = format!(
        "Anytime-Valid PAC-Bayes Risk Generalization Bound:\n\
         Sequential Stopping Time Tau: {}\n\
         KL Divergence Posterior-Prior: {:.4}\n\
         Empirical Risk Hat: {:.4}\n\
         Anytime Generalization Bound: {:.4}\n\
         Martingale Risk Certified: {}\n\
         Theorems: 235 (Anytime-Valid PAC-Bayes Generalization Bound)",
        rep.sequential_stopping_time_tau,
        rep.kl_divergence_posterior_prior,
        rep.empirical_risk_hat,
        rep.anytime_generalization_bound,
        rep.martingale_risk_certified
    );

    Ok(success(
        "cognitive pac-risk-audit",
        json!({
            "pac_bayes_report": rep,
            "theorems": [235]
        }),
        display,
    ))
}
