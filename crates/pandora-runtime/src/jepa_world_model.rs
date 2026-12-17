//! Pure-Rust Custom JEPA (Joint Embedding Predictive Architecture) World-Model Engine.
//!
//! Implements:
//! - Context Encoder $E_\theta: \mathbb{R}^{128} \to \mathbb{R}^{64}$ (2-layer MLP, LayerNorm + SiLU)
//! - EMA Target Encoder $E_{\bar\theta}$ with stop-gradient `sg(z_bar)` and Polyak averaging
//! - Action-Conditioned Latent Predictor $P_\phi(z_t, a_t)$ + H-JEPA slow predictor ($K=4$)
//! - VICReg invariance + variance hinge + covariance decorrelation anti-collapse loss
//! - Epistemic surprise $S_t = \|\hat{z}_{t+1} - \operatorname{sg}(\bar{z}_{t+1})\|_2^2$ with Welford z-score

use crate::semantic_memory::{DENSE_DIMENSION, DenseFeatureHasher};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const JEPA_OBS_DIM: usize = DENSE_DIMENSION;
pub const JEPA_LATENT_DIM: usize = 64;
pub const JEPA_ACTION_DIM: usize = 32;
pub const JEPA_PRED_IN_DIM: usize = JEPA_LATENT_DIM + JEPA_ACTION_DIM;
pub const JEPA_HIDDEN_DIM: usize = 64;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct JepaConfig {
    pub ema_tau: f32,
    pub vicreg_lambda: f32,
    pub vicreg_mu: f32,
    pub vicreg_nu: f32,
    pub vicreg_gamma: f32,
    pub lr: f32,
    pub grad_clip: f32,
    pub ring_capacity: usize,
    pub slow_stride: usize,
}

impl Default for JepaConfig {
    fn default() -> Self {
        Self {
            ema_tau: 0.995,
            vicreg_lambda: 25.0,
            vicreg_mu: 25.0,
            vicreg_nu: 1.0,
            vicreg_gamma: 1.0,
            lr: 1e-3,
            grad_clip: 1.0,
            ring_capacity: 32,
            slow_stride: 4,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct JepaStepReport {
    pub predicted_z: Vec<f32>,
    pub target_z: Vec<f32>,
    pub raw_surprise: f32,
    pub surprise_zscore: f32,
    pub vicreg_loss: f32,
    pub variance_min: f32,
    pub covariance_offdiag: f32,
    pub slow_surprise: Option<f32>,
}

#[derive(Clone, Debug)]
struct LinearLayer {
    in_dim: usize,
    weights: Vec<f32>,
    bias: Vec<f32>,
}

impl LinearLayer {
    fn deterministic(in_dim: usize, out_dim: usize, seed: u64) -> Self {
        let scale = (2.0 / (in_dim + out_dim) as f32).sqrt();
        let mut weights = Vec::with_capacity(out_dim * in_dim);
        let mut state = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        for _ in 0..(out_dim * in_dim) {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let unit = ((state >> 33) as f32 / (u32::MAX as f32)) * 2.0 - 1.0;
            weights.push(unit * scale);
        }
        Self {
            in_dim,
            weights,
            bias: vec![0.0; out_dim],
        }
    }

    fn forward(&self, x: &[f32]) -> Vec<f32> {
        let mut out = self.bias.clone();
        for (o, out_val) in out.iter_mut().enumerate() {
            let row = &self.weights[o * self.in_dim..(o + 1) * self.in_dim];
            let mut sum = *out_val;
            for (i, &xv) in x.iter().enumerate() {
                sum += row[i] * xv;
            }
            *out_val = sum;
        }
        out
    }

    fn backward(
        &self,
        x: &[f32],
        grad_out: &[f32],
        grad_w: &mut [f32],
        grad_b: &mut [f32],
    ) -> Vec<f32> {
        let mut grad_x = vec![0.0f32; self.in_dim];
        for (o, &go) in grad_out.iter().enumerate() {
            grad_b[o] += go;
            let row_w = &self.weights[o * self.in_dim..(o + 1) * self.in_dim];
            let row_gw = &mut grad_w[o * self.in_dim..(o + 1) * self.in_dim];
            for i in 0..self.in_dim {
                row_gw[i] += go * x[i];
                grad_x[i] += go * row_w[i];
            }
        }
        grad_x
    }

    fn param_len(&self) -> usize {
        self.weights.len() + self.bias.len()
    }
}

#[derive(Clone, Debug)]
struct Mlp2 {
    l1: LinearLayer,
    l2: LinearLayer,
}

struct Mlp2Cache {
    x: Vec<f32>,
    pre_ln: Vec<f32>,
    ln_mean: f32,
    ln_inv_std: f32,
    ln_out: Vec<f32>,
    act_out: Vec<f32>,
}

impl Mlp2 {
    fn deterministic(in_dim: usize, hidden_dim: usize, out_dim: usize, seed: u64) -> Self {
        Self {
            l1: LinearLayer::deterministic(in_dim, hidden_dim, seed),
            l2: LinearLayer::deterministic(hidden_dim, out_dim, seed.wrapping_add(17)),
        }
    }

    fn forward_with_cache(&self, x: &[f32]) -> (Vec<f32>, Mlp2Cache) {
        let pre_ln = self.l1.forward(x);
        let (ln_out, ln_mean, ln_inv_std) = layer_norm(&pre_ln);
        let act_out: Vec<f32> = ln_out.iter().map(|&v| silu(v)).collect();
        let out = self.l2.forward(&act_out);
        (
            out,
            Mlp2Cache {
                x: x.to_vec(),
                pre_ln,
                ln_mean,
                ln_inv_std,
                ln_out,
                act_out,
            },
        )
    }

    fn forward(&self, x: &[f32]) -> Vec<f32> {
        self.forward_with_cache(x).0
    }

    fn backward(&self, cache: &Mlp2Cache, grad_out: &[f32], grads: &mut [f32]) -> Vec<f32> {
        let l1_len = self.l1.param_len();
        let (g1_slice, g2_slice) = grads.split_at_mut(l1_len);
        let (g2_w, g2_b) = g2_slice.split_at_mut(self.l2.weights.len());
        let grad_act = self.l2.backward(&cache.act_out, grad_out, g2_w, g2_b);

        let grad_ln: Vec<f32> = grad_act
            .iter()
            .zip(cache.ln_out.iter())
            .map(|(&ga, &lo)| ga * silu_deriv(lo))
            .collect();
        let grad_pre_ln =
            layer_norm_backward(&cache.pre_ln, cache.ln_mean, cache.ln_inv_std, &grad_ln);

        let (g1_w, g1_b) = g1_slice.split_at_mut(self.l1.weights.len());
        self.l1.backward(&cache.x, &grad_pre_ln, g1_w, g1_b)
    }

    fn param_len(&self) -> usize {
        self.l1.param_len() + self.l2.param_len()
    }

    fn apply_adamw(&mut self, grads: &[f32], adam: &mut AdamWState, lr: f32) {
        adam.step += 1;
        let b1 = 0.9f32;
        let b2 = 0.999f32;
        let eps = 1e-8f32;
        let wd = 1e-4f32;
        let b1_corr = 1.0 - b1.powi(adam.step as i32);
        let b2_corr = 1.0 - b2.powi(adam.step as i32);

        let mut idx = 0;
        for slice in [
            &mut self.l1.weights[..],
            &mut self.l1.bias[..],
            &mut self.l2.weights[..],
            &mut self.l2.bias[..],
        ] {
            for p in slice.iter_mut() {
                let g = grads[idx];
                adam.m[idx] = b1 * adam.m[idx] + (1.0 - b1) * g;
                adam.v[idx] = b2 * adam.v[idx] + (1.0 - b2) * g * g;
                let m_hat = adam.m[idx] / b1_corr;
                let v_hat = adam.v[idx] / b2_corr;
                *p = *p * (1.0 - lr * wd) - lr * m_hat / (v_hat.sqrt() + eps);
                idx += 1;
            }
        }
    }

    fn ema_update_from(&mut self, source: &Self, tau: f32) {
        let one_minus = 1.0 - tau;
        for (t, s) in self
            .l1
            .weights
            .iter_mut()
            .zip(source.l1.weights.iter())
            .chain(self.l1.bias.iter_mut().zip(source.l1.bias.iter()))
            .chain(self.l2.weights.iter_mut().zip(source.l2.weights.iter()))
            .chain(self.l2.bias.iter_mut().zip(source.l2.bias.iter()))
        {
            *t = tau * *t + one_minus * *s;
        }
    }
}

#[derive(Clone, Debug)]
struct AdamWState {
    m: Vec<f32>,
    v: Vec<f32>,
    step: u64,
}

impl AdamWState {
    fn new(param_len: usize) -> Self {
        Self {
            m: vec![0.0; param_len],
            v: vec![0.0; param_len],
            step: 0,
        }
    }
}

#[derive(Clone, Debug, Default)]
struct RunningStats {
    count: u64,
    mean: f64,
    m2: f64,
}

impl RunningStats {
    fn update_and_zscore(&mut self, value: f64) -> f64 {
        let z = if self.count >= 2 {
            let var = (self.m2 / (self.count - 1) as f64).max(1e-8);
            (value - self.mean) / var.sqrt()
        } else {
            0.0
        };
        self.count += 1;
        let delta = value - self.mean;
        self.mean += delta / self.count as f64;
        let delta2 = value - self.mean;
        self.m2 += delta * delta2;
        z
    }
}

#[derive(Clone, Debug)]
pub struct JepaWorldModel {
    config: JepaConfig,
    context_encoder: Mlp2,
    target_encoder: Mlp2,
    predictor: Mlp2,
    slow_predictor: Mlp2,
    enc_adam: AdamWState,
    pred_adam: AdamWState,
    slow_adam: AdamWState,
    latent_ring: VecDeque<[f32; JEPA_LATENT_DIM]>,
    surprise_stats: RunningStats,
    turn_counter: usize,
    anchor_obs: Option<[f32; JEPA_OBS_DIM]>,
    last_report: Option<JepaStepReport>,
}

impl Default for JepaWorldModel {
    fn default() -> Self {
        Self::new(JepaConfig::default())
    }
}

impl JepaWorldModel {
    pub fn new(config: JepaConfig) -> Self {
        let context_encoder =
            Mlp2::deterministic(JEPA_OBS_DIM, JEPA_HIDDEN_DIM, JEPA_LATENT_DIM, 101);
        let target_encoder = context_encoder.clone();
        let predictor =
            Mlp2::deterministic(JEPA_PRED_IN_DIM, JEPA_HIDDEN_DIM, JEPA_LATENT_DIM, 303);
        let slow_predictor =
            Mlp2::deterministic(JEPA_PRED_IN_DIM, JEPA_HIDDEN_DIM, JEPA_LATENT_DIM, 707);
        let enc_adam = AdamWState::new(context_encoder.param_len());
        let pred_adam = AdamWState::new(predictor.param_len());
        let slow_adam = AdamWState::new(slow_predictor.param_len());
        Self {
            config,
            context_encoder,
            target_encoder,
            predictor,
            slow_predictor,
            enc_adam,
            pred_adam,
            slow_adam,
            latent_ring: VecDeque::new(),
            surprise_stats: RunningStats::default(),
            turn_counter: 0,
            anchor_obs: None,
            last_report: None,
        }
    }

    pub fn config(&self) -> &JepaConfig {
        &self.config
    }

    pub fn last_report(&self) -> Option<&JepaStepReport> {
        self.last_report.as_ref()
    }

    pub fn encode_observation(text: &str) -> [f32; JEPA_OBS_DIM] {
        DenseFeatureHasher::new().vectorize(text)
    }

    pub fn encode_action(tool_name: &str, args_digest: &[u8; 32]) -> [f32; JEPA_ACTION_DIM] {
        let mut out = [0.0f32; JEPA_ACTION_DIM];
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in tool_name.as_bytes() {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100_0000_01b3);
        }
        for (i, &b) in args_digest.iter().enumerate() {
            let idx = (i.wrapping_add(h as usize)) % JEPA_ACTION_DIM;
            out[idx] += ((b as f32) / 127.5) - 1.0;
        }
        let norm = out.iter().map(|v| v * v).sum::<f32>().sqrt();
        if norm > 1e-6 {
            for v in &mut out {
                *v /= norm;
            }
        }
        out
    }

    pub fn encode_context(&self, obs: &[f32; JEPA_OBS_DIM]) -> [f32; JEPA_LATENT_DIM] {
        vec_to_latent(&self.context_encoder.forward(obs))
    }

    pub fn encode_target(&self, obs: &[f32; JEPA_OBS_DIM]) -> [f32; JEPA_LATENT_DIM] {
        vec_to_latent(&self.target_encoder.forward(obs))
    }

    pub fn predict_next(
        &self,
        obs: &[f32; JEPA_OBS_DIM],
        action: &[f32; JEPA_ACTION_DIM],
    ) -> [f32; JEPA_LATENT_DIM] {
        let z = self.context_encoder.forward(obs);
        let mut pred_in = Vec::with_capacity(JEPA_PRED_IN_DIM);
        pred_in.extend_from_slice(&z);
        pred_in.extend_from_slice(action);
        vec_to_latent(&self.predictor.forward(&pred_in))
    }

    /// Multi-step latent rollout imagination returning `(predicted_z, cumulative_latent_drift)`.
    pub fn imagine_rollout(
        &self,
        obs: &[f32; JEPA_OBS_DIM],
        actions: &[[f32; JEPA_ACTION_DIM]],
    ) -> Vec<([f32; JEPA_LATENT_DIM], f32)> {
        let mut z = self.context_encoder.forward(obs);
        let mut out = Vec::with_capacity(actions.len());
        let mut cum_drift = 0.0f32;
        for action in actions {
            let mut pred_in = Vec::with_capacity(JEPA_PRED_IN_DIM);
            pred_in.extend_from_slice(&z);
            pred_in.extend_from_slice(action);
            let next_z = self.predictor.forward(&pred_in);
            let step_drift = l2_sq_diff(&next_z, &z).sqrt();
            cum_drift += step_drift;
            out.push((vec_to_latent(&next_z), cum_drift));
            z = next_z;
        }
        out
    }

    pub fn observe_transition_and_train(
        &mut self,
        obs_t: &[f32; JEPA_OBS_DIM],
        action_t: &[f32; JEPA_ACTION_DIM],
        obs_next: &[f32; JEPA_OBS_DIM],
    ) -> JepaStepReport {
        let (z_t, enc_cache) = self.context_encoder.forward_with_cache(obs_t);
        let mut pred_in = Vec::with_capacity(JEPA_PRED_IN_DIM);
        pred_in.extend_from_slice(&z_t);
        pred_in.extend_from_slice(action_t);
        let (z_hat, pred_cache) = self.predictor.forward_with_cache(&pred_in);
        let z_bar = self.target_encoder.forward(obs_next);

        let raw_surprise = l2_sq_diff(&z_hat, &z_bar);
        let surprise_zscore = self.surprise_stats.update_and_zscore(raw_surprise as f64) as f32;

        if self.latent_ring.len() >= self.config.ring_capacity.max(2) {
            self.latent_ring.pop_front();
        }
        self.latent_ring.push_back(vec_to_latent(&z_hat));

        let (vicreg_loss, variance_min, covariance_offdiag, grad_z_hat) =
            self.vicreg_loss_and_grad(&z_hat, &z_bar);

        let mut pred_grads = vec![0.0f32; self.predictor.param_len()];
        let grad_pred_in = self
            .predictor
            .backward(&pred_cache, &grad_z_hat, &mut pred_grads);
        let grad_z_t = &grad_pred_in[..JEPA_LATENT_DIM];

        let mut enc_grads = vec![0.0f32; self.context_encoder.param_len()];
        let _ = self
            .context_encoder
            .backward(&enc_cache, grad_z_t, &mut enc_grads);

        clip_grad_norm(&mut pred_grads, self.config.grad_clip);
        clip_grad_norm(&mut enc_grads, self.config.grad_clip);

        self.predictor
            .apply_adamw(&pred_grads, &mut self.pred_adam, self.config.lr);
        self.context_encoder
            .apply_adamw(&enc_grads, &mut self.enc_adam, self.config.lr);
        self.target_encoder
            .ema_update_from(&self.context_encoder, self.config.ema_tau);

        // H-JEPA slow predictor at stride K
        self.turn_counter += 1;
        if self.anchor_obs.is_none() {
            self.anchor_obs = Some(*obs_t);
        }
        let slow_surprise = if self.config.slow_stride > 0
            && self.turn_counter.is_multiple_of(self.config.slow_stride)
            && let Some(anchor) = self.anchor_obs.replace(*obs_next)
        {
            let z_anchor = self.context_encoder.forward(&anchor);
            let mut slow_in = Vec::with_capacity(JEPA_PRED_IN_DIM);
            slow_in.extend_from_slice(&z_anchor);
            slow_in.extend_from_slice(action_t);
            let (slow_hat, slow_cache) = self.slow_predictor.forward_with_cache(&slow_in);
            let s_loss = l2_sq_diff(&slow_hat, &z_bar);
            let grad_slow: Vec<f32> = slow_hat
                .iter()
                .zip(z_bar.iter())
                .map(|(&h, &b)| 2.0 * (h - b) / JEPA_LATENT_DIM as f32)
                .collect();
            let mut slow_grads = vec![0.0f32; self.slow_predictor.param_len()];
            let _ = self
                .slow_predictor
                .backward(&slow_cache, &grad_slow, &mut slow_grads);
            clip_grad_norm(&mut slow_grads, self.config.grad_clip);
            self.slow_predictor
                .apply_adamw(&slow_grads, &mut self.slow_adam, self.config.lr);
            Some(s_loss)
        } else {
            None
        };

        let report = JepaStepReport {
            predicted_z: z_hat,
            target_z: z_bar,
            raw_surprise,
            surprise_zscore,
            vicreg_loss,
            variance_min,
            covariance_offdiag,
            slow_surprise,
        };
        self.last_report = Some(report.clone());
        report
    }

    fn vicreg_loss_and_grad(&self, z_hat: &[f32], z_bar: &[f32]) -> (f32, f32, f32, Vec<f32>) {
        let d = JEPA_LATENT_DIM;
        let inv_loss = self.config.vicreg_lambda * l2_sq_diff(z_hat, z_bar) / d as f32;
        let mut grad = vec![0.0f32; d];
        for j in 0..d {
            grad[j] += 2.0 * self.config.vicreg_lambda * (z_hat[j] - z_bar[j]) / d as f32;
        }

        let b = self.latent_ring.len();
        if b < 2 {
            return (inv_loss, 0.0, 0.0, grad);
        }

        let mut mean = [0.0f32; JEPA_LATENT_DIM];
        for row in &self.latent_ring {
            for j in 0..d {
                mean[j] += row[j];
            }
        }
        for m in &mut mean {
            *m /= b as f32;
        }

        let mut var = [0.0f32; JEPA_LATENT_DIM];
        for row in &self.latent_ring {
            for j in 0..d {
                let diff = row[j] - mean[j];
                var[j] += diff * diff;
            }
        }
        for v in &mut var {
            *v /= (b - 1) as f32;
        }

        let eps = 1e-4f32;
        let mut var_loss = 0.0f32;
        let mut variance_min = f32::MAX;
        for j in 0..d {
            let std_j = (var[j] + eps).sqrt();
            variance_min = variance_min.min(var[j]);
            if std_j < self.config.vicreg_gamma {
                let hinge = self.config.vicreg_gamma - std_j;
                var_loss += hinge;
                grad[j] -= (self.config.vicreg_mu / d as f32)
                    * ((z_hat[j] - mean[j]) / ((b - 1) as f32 * std_j));
            }
        }
        var_loss = self.config.vicreg_mu * var_loss / d as f32;

        // Off-diagonal covariance penalty
        let mut cov_loss = 0.0f32;
        for i in 0..d {
            for j in (i + 1)..d {
                let mut c_ij = 0.0f32;
                for row in &self.latent_ring {
                    c_ij += (row[i] - mean[i]) * (row[j] - mean[j]);
                }
                c_ij /= (b - 1) as f32;
                cov_loss += 2.0 * c_ij * c_ij;
                let coeff = (2.0 * self.config.vicreg_nu / (d * (b - 1)) as f32) * c_ij;
                grad[i] += coeff * (z_hat[j] - mean[j]);
                grad[j] += coeff * (z_hat[i] - mean[i]);
            }
        }
        cov_loss = self.config.vicreg_nu * cov_loss / d as f32;

        (inv_loss + var_loss + cov_loss, variance_min, cov_loss, grad)
    }
}

fn silu(x: f32) -> f32 {
    x / (1.0 + (-x).exp())
}

fn silu_deriv(x: f32) -> f32 {
    let sig = 1.0 / (1.0 + (-x).exp());
    sig * (1.0 + x * (1.0 - sig))
}

fn layer_norm(x: &[f32]) -> (Vec<f32>, f32, f32) {
    let n = x.len() as f32;
    let mean = x.iter().sum::<f32>() / n;
    let var = x.iter().map(|&v| (v - mean) * (v - mean)).sum::<f32>() / n;
    let inv_std = 1.0 / (var + 1e-5).sqrt();
    let out = x.iter().map(|&v| (v - mean) * inv_std).collect();
    (out, mean, inv_std)
}

fn layer_norm_backward(x: &[f32], mean: f32, inv_std: f32, grad_out: &[f32]) -> Vec<f32> {
    let n = x.len() as f32;
    let x_hat: Vec<f32> = x.iter().map(|&v| (v - mean) * inv_std).collect();
    let sum_g: f32 = grad_out.iter().sum();
    let sum_gx: f32 = grad_out
        .iter()
        .zip(x_hat.iter())
        .map(|(&g, &xh)| g * xh)
        .sum();
    grad_out
        .iter()
        .zip(x_hat.iter())
        .map(|(&g, &xh)| (inv_std / n) * (n * g - sum_g - xh * sum_gx))
        .collect()
}

fn l2_sq_diff(a: &[f32], b: &[f32]) -> f32 {
    a.iter()
        .zip(b.iter())
        .map(|(&x, &y)| (x - y) * (x - y))
        .sum()
}

fn clip_grad_norm(grads: &mut [f32], max_norm: f32) {
    let norm = grads.iter().map(|&g| g * g).sum::<f32>().sqrt();
    if norm > max_norm && norm > 1e-8 {
        let scale = max_norm / norm;
        for g in grads.iter_mut() {
            *g *= scale;
        }
    }
}

fn vec_to_latent(v: &[f32]) -> [f32; JEPA_LATENT_DIM] {
    let mut out = [0.0f32; JEPA_LATENT_DIM];
    for (dst, &src) in out.iter_mut().zip(v.iter()) {
        *dst = src;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mlp2_backward_matches_finite_differences() {
        let mlp = Mlp2::deterministic(16, 12, 8, 42);
        let x: Vec<f32> = (0..16).map(|i| (i as f32 - 8.0) * 0.1).collect();
        let target: Vec<f32> = (0..8).map(|i| (i as f32) * 0.05).collect();
        let (out, cache) = mlp.forward_with_cache(&x);
        let grad_out: Vec<f32> = out
            .iter()
            .zip(target.iter())
            .map(|(&o, &t)| 2.0 * (o - t))
            .collect();
        let mut grads = vec![0.0f32; mlp.param_len()];
        let _ = mlp.backward(&cache, &grad_out, &mut grads);

        let eps = 1e-3f32;
        for idx in [0usize, 5, mlp.l1.weights.len() + 2] {
            let mut m_plus = mlp.clone();
            let mut m_minus = mlp.clone();
            if idx < mlp.l1.weights.len() {
                m_plus.l1.weights[idx] += eps;
                m_minus.l1.weights[idx] -= eps;
            } else {
                let j = idx - mlp.l1.weights.len();
                m_plus.l1.bias[j] += eps;
                m_minus.l1.bias[j] -= eps;
            }
            let l_plus = l2_sq_diff(&m_plus.forward(&x), &target);
            let l_minus = l2_sq_diff(&m_minus.forward(&x), &target);
            let num_grad = (l_plus - l_minus) / (2.0 * eps);
            let rel_err = (grads[idx] - num_grad).abs() / num_grad.abs().max(1e-4);
            assert!(
                rel_err < 5e-2,
                "idx={idx}: analytic={} numeric={num_grad} rel_err={rel_err}",
                grads[idx]
            );
        }
    }

    #[test]
    fn vicreg_prevents_collapse_on_constant_observations() {
        let mut model = JepaWorldModel::default();
        let obs = JepaWorldModel::encode_observation("constant state");
        let act = JepaWorldModel::encode_action("workspace.read", &[1u8; 32]);
        let mut last = None;
        for _ in 0..32 {
            last = Some(model.observe_transition_and_train(&obs, &act, &obs));
        }
        let rep = last.unwrap();
        assert!(rep.vicreg_loss.is_finite());
        let l2 = rep.predicted_z.iter().map(|v| v * v).sum::<f32>().sqrt();
        assert!(l2 > 1e-3, "latent collapsed to zero: {l2}");
    }

    #[test]
    fn polyak_ema_and_surprise_discrimination_work() {
        let mut model = JepaWorldModel::default();
        let obs_a = JepaWorldModel::encode_observation("read README.md status ok");
        let obs_b = JepaWorldModel::encode_observation("tests passed 100 percent");
        let obs_c = JepaWorldModel::encode_observation("fatal panic kernel segfault corruption");
        let act = JepaWorldModel::encode_action("workspace.test", &[7u8; 32]);

        let before_target = model.encode_target(&obs_a);
        let mut rep_ab = None;
        for _ in 0..24 {
            rep_ab = Some(model.observe_transition_and_train(&obs_a, &act, &obs_b));
        }
        let after_target = model.encode_target(&obs_a);
        assert!(l2_sq_diff(&before_target, &after_target) > 0.0);

        let rep_ab = rep_ab.unwrap();
        let rep_ac = model.observe_transition_and_train(&obs_a, &act, &obs_c);
        assert!(
            rep_ac.raw_surprise > rep_ab.raw_surprise,
            "expected novel A->C ({}) > familiar A->B ({})",
            rep_ac.raw_surprise,
            rep_ab.raw_surprise
        );
        assert!(rep_ab.slow_surprise.is_some());
    }

    #[test]
    fn imagine_rollout_accumulates_horizon_steps() {
        let model = JepaWorldModel::default();
        let obs = JepaWorldModel::encode_observation("start planning");
        let actions = vec![
            JepaWorldModel::encode_action("workspace.read", &[1u8; 32]),
            JepaWorldModel::encode_action("workspace.patch", &[2u8; 32]),
            JepaWorldModel::encode_action("workspace.test", &[3u8; 32]),
        ];
        let traj = model.imagine_rollout(&obs, &actions);
        assert_eq!(traj.len(), 3);
        assert!(traj[2].1 >= traj[1].1 && traj[1].1 >= traj[0].1);
    }
}
