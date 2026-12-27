//! Multivariate Gaussian Hidden Markov Model — EM fit, batch decode, and causal filter.
//!
//! Extends [`crate::regimes::gaussian_hmm`] from univariate series to `d`-dimensional
//! feature vectors (e.g. `[return, realized_vol, spread]`) with either full SPD
//! covariance matrices or diagonal covariances and Tikhonov ridge regularization.
//!
//! References:
//! - Hamilton, J. D. (1989), "A New Approach to the Economic Analysis of Nonstationary
//!   Time Series and the Business Cycle."
//! - Zucchini, W., MacDonald, I. L., & Langrock, R. (2016), *Hidden Markov Models for
//!   Time Series* (2nd ed.), Ch. 3–4 (scaled forward-backward, EM, Viterbi).

use crate::traits::Next;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;
use thiserror::Error;

const MIN_STD_FLOOR: f64 = 1e-12;

/// Covariance matrix parameterization for multivariate Gaussian emissions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CovarianceType {
    /// Full symmetric positive-definite covariance matrix per state.
    #[default]
    Full,
    /// Diagonal covariance matrix (zero cross-feature correlations).
    Diagonal,
}

/// Errors produced by multivariate Gaussian HMM validation, fitting, and decoding.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MultivariateHmmError {
    /// Invalid shapes, non-stochastic probabilities, or non-SPD covariance matrix.
    #[error("invalid multivariate HMM parameters: {0}")]
    InvalidParams(String),
    /// Fewer observations than required.
    #[error("need at least {min} observations, got {got}")]
    InsufficientData { min: usize, got: usize },
    /// Observation vector dimension differs from the model's `n_features`.
    #[error("feature dimension mismatch: expected {expected}, got {got}")]
    DimensionMismatch { expected: usize, got: usize },
}

/// Parameters for an `m`-state, `d`-dimensional Gaussian HMM.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultivariateHmmParams {
    /// Number of latent states.
    pub n_states: usize,
    /// Observation vector dimension.
    pub n_features: usize,
    /// Initial state distribution `delta[i]` (sums to 1).
    pub delta: Vec<f64>,
    /// Transition matrix `gamma[from][to]` (each row sums to 1).
    pub gamma: Vec<Vec<f64>>,
    /// Per-state mean vectors `means[state][feature]`.
    pub means: Vec<Vec<f64>>,
    /// Per-state covariance matrices `covariances[state][row][col]`.
    pub covariances: Vec<Vec<Vec<f64>>>,
}

/// Configuration for [`fit_multivariate_em`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MultivariateHmmFitConfig {
    /// Number of latent regimes.
    pub n_states: usize,
    /// Maximum Baum-Welch EM iterations.
    pub max_iter: usize,
    /// Stop when log-likelihood improvement is below `tol`.
    pub tol: f64,
    /// Full or diagonal covariance structure.
    pub cov_type: CovarianceType,
    /// Non-negative ridge term added to covariance diagonals for SPD stability.
    pub reg_covar: f64,
}

impl Default for MultivariateHmmFitConfig {
    fn default() -> Self {
        Self {
            n_states: 2,
            max_iter: 100,
            tol: 1e-6,
            cov_type: CovarianceType::Full,
            reg_covar: 1e-6,
        }
    }
}

/// Output of [`fit_multivariate_em`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultivariateHmmFitResult {
    /// Fitted parameters.
    pub params: MultivariateHmmParams,
    /// Final log-likelihood.
    pub log_likelihood: f64,
    /// Akaike information criterion.
    pub aic: f64,
    /// Bayesian information criterion.
    pub bic: f64,
    /// Number of EM iterations executed.
    pub iterations: usize,
}

/// Batch decode result for a fixed [`MultivariateHmmParams`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultivariateHmmDecode {
    /// Smoothed posteriors `P(S_t = i | x_{1:T})` indexed `[state][time]`.
    pub smooth_probs: Vec<Vec<f64>>,
    /// Causal filtered posteriors `P(S_t = i | x_{1:t})` indexed `[state][time]`.
    pub forward_filter: Vec<Vec<f64>>,
    /// Global MAP path from Viterbi decoding.
    pub viterbi_path: Vec<usize>,
    /// Minus log-likelihood (`-log P(x_{1:T})`).
    pub mllk: f64,
}

/// Cached Cholesky decomposition for fast multivariate normal log-density evaluation.
#[derive(Debug, Clone)]
struct CholeskyState {
    lower: Vec<Vec<f64>>,
    log_norm_const: f64,
}

impl CholeskyState {
    fn from_cov(cov: &[Vec<f64>]) -> Result<Self, MultivariateHmmError> {
        let d = cov.len();
        let lower = cholesky_spd(cov)?;
        let mut log_det = 0.0;
        for (i, row) in lower.iter().enumerate() {
            log_det += 2.0 * row[i].ln();
        }
        let log_norm_const = -0.5 * (d as f64 * TAU.ln() + log_det);
        Ok(Self {
            lower,
            log_norm_const,
        })
    }

    fn log_pdf(&self, mean: &[f64], x: &[f64]) -> f64 {
        let d = mean.len();
        // Forward-solve L * y = (x - mean).
        let mut y = vec![0.0; d];
        let mut quad = 0.0;
        for i in 0..d {
            let mut sum = x[i] - mean[i];
            for (j, &yj) in y.iter().enumerate().take(i) {
                sum -= self.lower[i][j] * yj;
            }
            let yi = sum / self.lower[i][i];
            y[i] = yi;
            quad += yi * yi;
        }
        self.log_norm_const - 0.5 * quad
    }
}

/// Causal streaming forward filter for a fitted multivariate Gaussian HMM.
///
/// Matches [`MultivariateHmmParams::decode`]'s `forward_filter` output
/// bar-by-bar.
#[derive(Debug, Clone)]
pub struct MultivariateHmmFilter {
    params: MultivariateHmmParams,
    chols: Vec<CholeskyState>,
    forward: Vec<f64>,
    initialized: bool,
}

impl MultivariateHmmFilter {
    /// Construct a streaming causal filter from validated parameters.
    ///
    /// # Errors
    /// Returns [`MultivariateHmmError::InvalidParams`] if parameters fail validation.
    pub fn new(params: MultivariateHmmParams) -> Result<Self, MultivariateHmmError> {
        params.validate()?;
        let chols = build_choleskys(&params)?;
        let forward = vec![0.0; params.n_states];
        Ok(Self {
            params,
            chols,
            forward,
            initialized: false,
        })
    }

    /// Reset the filter back to its initial pre-observation state.
    pub fn reset(&mut self) {
        self.forward.fill(0.0);
        self.initialized = false;
    }
}

impl Next<&[f64]> for MultivariateHmmFilter {
    type Output = Vec<f64>;

    fn next(&mut self, x: &[f64]) -> Self::Output {
        let m = self.params.n_states;
        let mut log_alpha = vec![0.0; m];
        for (i, slot) in log_alpha.iter_mut().enumerate() {
            let prior = if !self.initialized {
                self.params.delta[i]
            } else {
                let mut sum = 0.0;
                for (prev, &f_prev) in self.forward.iter().enumerate() {
                    sum += f_prev * self.params.gamma[prev][i];
                }
                sum
            };
            let lp = self.chols[i].log_pdf(&self.params.means[i], x);
            *slot = prior.max(1e-300).ln() + lp;
        }
        let norm = log_sum_exp(&log_alpha);
        for (f, &la) in self.forward.iter_mut().zip(log_alpha.iter()) {
            *f = (la - norm).exp();
        }
        self.initialized = true;
        self.forward.clone()
    }
}

impl MultivariateHmmParams {
    /// Validate and construct multivariate Gaussian HMM parameters.
    ///
    /// # Errors
    /// Returns [`MultivariateHmmError::InvalidParams`] if shapes disagree,
    /// distributions do not sum to 1, or any covariance matrix is not SPD.
    pub fn new(
        delta: Vec<f64>,
        gamma: Vec<Vec<f64>>,
        means: Vec<Vec<f64>>,
        covariances: Vec<Vec<Vec<f64>>>,
    ) -> Result<Self, MultivariateHmmError> {
        let n_states = delta.len();
        let n_features = means.first().map_or(0, Vec::len);
        let params = Self {
            n_states,
            n_features,
            delta,
            gamma,
            means,
            covariances,
        };
        params.validate()?;
        Ok(params)
    }

    /// Check shape, stochastic, and SPD covariance invariants.
    ///
    /// # Errors
    /// Returns [`MultivariateHmmError::InvalidParams`] on any violated invariant.
    pub fn validate(&self) -> Result<(), MultivariateHmmError> {
        let m = self.n_states;
        let d = self.n_features;
        if m == 0 || d == 0 {
            return Err(MultivariateHmmError::InvalidParams(
                "n_states and n_features must both be > 0".into(),
            ));
        }
        if self.delta.len() != m
            || self.gamma.len() != m
            || self.means.len() != m
            || self.covariances.len() != m
        {
            return Err(MultivariateHmmError::InvalidParams(
                "state dimension mismatch across parameters".into(),
            ));
        }
        let delta_sum: f64 = self.delta.iter().sum();
        if (delta_sum - 1.0).abs() > 1e-6 || self.delta.iter().any(|&p| !p.is_finite() || p < 0.0) {
            return Err(MultivariateHmmError::InvalidParams(format!(
                "delta must be a valid probability vector summing to 1, got {delta_sum}"
            )));
        }
        for (i, row) in self.gamma.iter().enumerate() {
            if row.len() != m {
                return Err(MultivariateHmmError::InvalidParams(format!(
                    "gamma row {i} length mismatch"
                )));
            }
            let sum: f64 = row.iter().sum();
            if (sum - 1.0).abs() > 1e-6 || row.iter().any(|&p| !p.is_finite() || p < 0.0) {
                return Err(MultivariateHmmError::InvalidParams(format!(
                    "gamma row {i} must sum to 1, got {sum}"
                )));
            }
        }
        for (i, mean) in self.means.iter().enumerate() {
            if mean.len() != d || mean.iter().any(|&v| !v.is_finite()) {
                return Err(MultivariateHmmError::InvalidParams(format!(
                    "means[{i}] must have length {d} and finite values"
                )));
            }
        }
        for (i, cov) in self.covariances.iter().enumerate() {
            if cov.len() != d || cov.iter().any(|r| r.len() != d) {
                return Err(MultivariateHmmError::InvalidParams(format!(
                    "covariances[{i}] must be {d}x{d}"
                )));
            }
            cholesky_spd(cov)?;
        }
        Ok(())
    }

    /// Evaluate batch minus log-likelihood (`-log P(x_{1:T})`).
    ///
    /// # Errors
    /// Returns [`MultivariateHmmError`] on empty input or dimension mismatch.
    pub fn mllk(&self, obs: &[Vec<f64>]) -> Result<f64, MultivariateHmmError> {
        check_observations(obs, self.n_features, 1)?;
        let chols = build_choleskys(self)?;
        let log_em = compute_log_emissions(self, &chols, obs);
        Ok(scaled_forward_log(self, &log_em).mllk)
    }

    /// Compute smoothed posteriors, causal forward filter, Viterbi path, and MLLK.
    ///
    /// # Errors
    /// Returns [`MultivariateHmmError`] on empty input or dimension mismatch.
    pub fn decode(&self, obs: &[Vec<f64>]) -> Result<MultivariateHmmDecode, MultivariateHmmError> {
        check_observations(obs, self.n_features, 1)?;
        let chols = build_choleskys(self)?;
        let log_em = compute_log_emissions(self, &chols, obs);
        let fwd = scaled_forward_log(self, &log_em);
        let bwd = scaled_backward_log(self, &log_em);
        let m = self.n_states;
        let t_len = obs.len();
        let mut smooth_probs = vec![vec![0.0; t_len]; m];
        for t in 0..t_len {
            let mut log_post = vec![0.0; m];
            for i in 0..m {
                log_post[i] = fwd.log_alpha[t][i] + bwd[t][i];
            }
            let norm = log_sum_exp(&log_post);
            for i in 0..m {
                smooth_probs[i][t] = (log_post[i] - norm).exp();
            }
        }
        let viterbi_path = viterbi_log(self, &log_em);
        Ok(MultivariateHmmDecode {
            smooth_probs,
            forward_filter: fwd.filter,
            viterbi_path,
            mllk: fwd.mllk,
        })
    }

    fn n_free_params(&self, cov_type: CovarianceType) -> usize {
        let m = self.n_states;
        let d = self.n_features;
        let cov_params = match cov_type {
            CovarianceType::Full => d * (d + 1) / 2,
            CovarianceType::Diagonal => d,
        };
        (m - 1) + m * (m - 1) + m * d + m * cov_params
    }
}

/// Fit a multivariate Gaussian HMM using scaled Baum-Welch EM.
///
/// Initialization is deterministic: observations are partitioned into `n_states`
/// contiguous quantile buckets sorted by the first feature's L2 norm so results
/// are reproducible across runs.
///
/// # Errors
/// Returns [`MultivariateHmmError`] if data are insufficient, dimensions mismatch,
/// or `n_states == 0`.
pub fn fit_multivariate_em(
    obs: &[Vec<f64>],
    config: &MultivariateHmmFitConfig,
) -> Result<MultivariateHmmFitResult, MultivariateHmmError> {
    let m = config.n_states;
    if m == 0 {
        return Err(MultivariateHmmError::InvalidParams(
            "n_states must be > 0".into(),
        ));
    }
    if obs.is_empty() {
        return Err(MultivariateHmmError::InsufficientData {
            min: m.max(2),
            got: 0,
        });
    }
    let d = obs[0].len();
    if d == 0 {
        return Err(MultivariateHmmError::InvalidParams(
            "observation vectors must be non-empty".into(),
        ));
    }
    let min_obs = (m * 2).max(2);
    check_observations(obs, d, min_obs)?;
    let reg = config.reg_covar.max(MIN_STD_FLOOR);

    let mut params = init_params(obs, m, d, config.cov_type, reg);
    let t_len = obs.len();
    let mut prev_ll = f64::NEG_INFINITY;
    let mut iterations = 0usize;

    for iter in 0..config.max_iter {
        iterations = iter + 1;
        let chols = build_choleskys(&params)?;
        let log_em = compute_log_emissions(&params, &chols, obs);
        let fwd = scaled_forward_log(&params, &log_em);
        let bwd = scaled_backward_log(&params, &log_em);
        let ll = -fwd.mllk;

        // Posterior responsibilities gamma_t(i).
        let mut resp = vec![vec![0.0; m]; t_len];
        for t in 0..t_len {
            let mut lp = vec![0.0; m];
            for i in 0..m {
                lp[i] = fwd.log_alpha[t][i] + bwd[t][i];
            }
            let norm = log_sum_exp(&lp);
            for i in 0..m {
                resp[t][i] = (lp[i] - norm).exp();
            }
        }

        // Update initial distribution delta.
        let mut new_delta = vec![0.0; m];
        for i in 0..m {
            new_delta[i] = resp[0][i].max(1e-12);
        }
        let d_sum: f64 = new_delta.iter().sum();
        for p in &mut new_delta {
            *p /= d_sum;
        }

        // Update transition matrix gamma.
        let mut new_gamma = vec![vec![1e-12; m]; m];
        let log_gamma: Vec<Vec<f64>> = params
            .gamma
            .iter()
            .map(|row| row.iter().map(|&v| v.max(1e-300).ln()).collect())
            .collect();
        for t in 0..(t_len - 1) {
            let mut log_xi = vec![0.0; m * m];
            for i in 0..m {
                for j in 0..m {
                    log_xi[i * m + j] =
                        fwd.log_alpha[t][i] + log_gamma[i][j] + log_em[t + 1][j] + bwd[t + 1][j];
                }
            }
            let norm = log_sum_exp(&log_xi);
            for i in 0..m {
                for j in 0..m {
                    new_gamma[i][j] += (log_xi[i * m + j] - norm).exp();
                }
            }
        }
        for row in &mut new_gamma {
            let r_sum: f64 = row.iter().sum();
            for p in row {
                *p /= r_sum;
            }
        }

        // Update means and covariances.
        let mut new_means = vec![vec![0.0; d]; m];
        let mut new_covs = vec![vec![vec![0.0; d]; d]; m];
        for i in 0..m {
            let mut w_sum = 0.0;
            for (t, x) in obs.iter().enumerate() {
                let w = resp[t][i];
                w_sum += w;
                for f in 0..d {
                    new_means[i][f] += w * x[f];
                }
            }
            let denom = w_sum.max(1e-12);
            for f in 0..d {
                new_means[i][f] /= denom;
            }
            for (t, x) in obs.iter().enumerate() {
                let w = resp[t][i];
                match config.cov_type {
                    CovarianceType::Full => {
                        for r in 0..d {
                            let dr = x[r] - new_means[i][r];
                            for c in 0..d {
                                let dc = x[c] - new_means[i][c];
                                new_covs[i][r][c] += w * dr * dc;
                            }
                        }
                    }
                    CovarianceType::Diagonal => {
                        for r in 0..d {
                            let dr = x[r] - new_means[i][r];
                            new_covs[i][r][r] += w * dr * dr;
                        }
                    }
                }
            }
            for (r, row) in new_covs[i].iter_mut().enumerate() {
                for (c, cell) in row.iter_mut().enumerate() {
                    *cell /= denom;
                    if r == c {
                        *cell += reg;
                    }
                }
            }
        }

        params = MultivariateHmmParams {
            n_states: m,
            n_features: d,
            delta: new_delta,
            gamma: new_gamma,
            means: new_means,
            covariances: new_covs,
        };

        if iter > 0 && (ll - prev_ll).abs() <= config.tol {
            prev_ll = ll;
            break;
        }
        prev_ll = ll;
    }

    let final_ll = if prev_ll.is_finite() {
        prev_ll
    } else {
        -params.mllk(obs)?
    };
    let k = params.n_free_params(config.cov_type) as f64;
    let aic = 2.0 * k - 2.0 * final_ll;
    let bic = k * (t_len as f64).ln() - 2.0 * final_ll;

    Ok(MultivariateHmmFitResult {
        params,
        log_likelihood: final_ll,
        aic,
        bic,
        iterations,
    })
}

fn check_observations(
    obs: &[Vec<f64>],
    expected_dim: usize,
    min_obs: usize,
) -> Result<(), MultivariateHmmError> {
    if obs.len() < min_obs {
        return Err(MultivariateHmmError::InsufficientData {
            min: min_obs,
            got: obs.len(),
        });
    }
    for row in obs {
        if row.len() != expected_dim {
            return Err(MultivariateHmmError::DimensionMismatch {
                expected: expected_dim,
                got: row.len(),
            });
        }
        if row.iter().any(|v| !v.is_finite()) {
            return Err(MultivariateHmmError::InvalidParams(
                "observations must be finite".into(),
            ));
        }
    }
    Ok(())
}

fn build_choleskys(
    params: &MultivariateHmmParams,
) -> Result<Vec<CholeskyState>, MultivariateHmmError> {
    params
        .covariances
        .iter()
        .map(|c| CholeskyState::from_cov(c))
        .collect()
}

fn compute_log_emissions(
    params: &MultivariateHmmParams,
    chols: &[CholeskyState],
    obs: &[Vec<f64>],
) -> Vec<Vec<f64>> {
    obs.iter()
        .map(|x| {
            (0..params.n_states)
                .map(|i| chols[i].log_pdf(&params.means[i], x))
                .collect()
        })
        .collect()
}

struct ForwardOutput {
    log_alpha: Vec<Vec<f64>>,
    filter: Vec<Vec<f64>>,
    mllk: f64,
}

fn scaled_forward_log(params: &MultivariateHmmParams, log_em: &[Vec<f64>]) -> ForwardOutput {
    let m = params.n_states;
    let t_len = log_em.len();
    let mut log_alpha = vec![vec![0.0; m]; t_len];
    let mut filter = vec![vec![0.0; t_len]; m];
    let log_gamma: Vec<Vec<f64>> = params
        .gamma
        .iter()
        .map(|row| row.iter().map(|&v| v.max(1e-300).ln()).collect())
        .collect();

    for i in 0..m {
        log_alpha[0][i] = params.delta[i].max(1e-300).ln() + log_em[0][i];
    }
    let norm0 = log_sum_exp(&log_alpha[0]);
    for i in 0..m {
        filter[i][0] = (log_alpha[0][i] - norm0).exp();
    }

    for t in 1..t_len {
        let mut terms = vec![0.0; m];
        for j in 0..m {
            for i in 0..m {
                terms[i] = log_alpha[t - 1][i] + log_gamma[i][j];
            }
            log_alpha[t][j] = log_sum_exp(&terms) + log_em[t][j];
        }
        let norm_t = log_sum_exp(&log_alpha[t]);
        for j in 0..m {
            filter[j][t] = (log_alpha[t][j] - norm_t).exp();
        }
    }

    let mllk = -log_sum_exp(&log_alpha[t_len - 1]);
    ForwardOutput {
        log_alpha,
        filter,
        mllk,
    }
}

fn scaled_backward_log(params: &MultivariateHmmParams, log_em: &[Vec<f64>]) -> Vec<Vec<f64>> {
    let m = params.n_states;
    let t_len = log_em.len();
    let mut log_beta = vec![vec![0.0; m]; t_len];
    let log_gamma: Vec<Vec<f64>> = params
        .gamma
        .iter()
        .map(|row| row.iter().map(|&v| v.max(1e-300).ln()).collect())
        .collect();

    for t in (0..(t_len - 1)).rev() {
        let mut terms = vec![0.0; m];
        for i in 0..m {
            for j in 0..m {
                terms[j] = log_gamma[i][j] + log_em[t + 1][j] + log_beta[t + 1][j];
            }
            log_beta[t][i] = log_sum_exp(&terms);
        }
    }
    log_beta
}

fn viterbi_log(params: &MultivariateHmmParams, log_em: &[Vec<f64>]) -> Vec<usize> {
    let m = params.n_states;
    let t_len = log_em.len();
    let mut dp = vec![vec![0.0; m]; t_len];
    let mut back = vec![vec![0usize; m]; t_len];
    let log_gamma: Vec<Vec<f64>> = params
        .gamma
        .iter()
        .map(|row| row.iter().map(|&v| v.max(1e-300).ln()).collect())
        .collect();

    for i in 0..m {
        dp[0][i] = params.delta[i].max(1e-300).ln() + log_em[0][i];
    }

    for t in 1..t_len {
        for j in 0..m {
            let mut best_val = f64::NEG_INFINITY;
            let mut best_prev = 0usize;
            for i in 0..m {
                let cand = dp[t - 1][i] + log_gamma[i][j];
                if cand > best_val {
                    best_val = cand;
                    best_prev = i;
                }
            }
            dp[t][j] = best_val + log_em[t][j];
            back[t][j] = best_prev;
        }
    }

    let mut path = vec![0usize; t_len];
    let mut best_last = 0usize;
    let mut best_score = f64::NEG_INFINITY;
    for (i, &score) in dp[t_len - 1].iter().enumerate() {
        if score > best_score {
            best_score = score;
            best_last = i;
        }
    }
    path[t_len - 1] = best_last;
    for t in (0..(t_len - 1)).rev() {
        path[t] = back[t + 1][path[t + 1]];
    }
    path
}

fn init_params(
    obs: &[Vec<f64>],
    m: usize,
    d: usize,
    cov_type: CovarianceType,
    reg: f64,
) -> MultivariateHmmParams {
    // Deterministic quantile-sorted initialization by squared L2 norm.
    let mut order: Vec<usize> = (0..obs.len()).collect();
    order.sort_by(|&a, &b| {
        let na: f64 = obs[a].iter().map(|v| v * v).sum();
        let nb: f64 = obs[b].iter().map(|v| v * v).sum();
        na.total_cmp(&nb)
    });

    let mut means = vec![vec![0.0; d]; m];
    let mut covs = vec![vec![vec![0.0; d]; d]; m];
    for s in 0..m {
        let start = s * obs.len() / m;
        let end = ((s + 1) * obs.len() / m).max(start + 1).min(obs.len());
        let slice = &order[start..end];
        let count = slice.len() as f64;
        for &idx in slice {
            for f in 0..d {
                means[s][f] += obs[idx][f];
            }
        }
        for f in 0..d {
            means[s][f] /= count;
        }
        for &idx in slice {
            match cov_type {
                CovarianceType::Full => {
                    for r in 0..d {
                        let dr = obs[idx][r] - means[s][r];
                        for c in 0..d {
                            let dc = obs[idx][c] - means[s][c];
                            covs[s][r][c] += dr * dc;
                        }
                    }
                }
                CovarianceType::Diagonal => {
                    for r in 0..d {
                        let dr = obs[idx][r] - means[s][r];
                        covs[s][r][r] += dr * dr;
                    }
                }
            }
        }
        for (r, row) in covs[s].iter_mut().enumerate() {
            for (c, cell) in row.iter_mut().enumerate() {
                *cell /= count;
                if r == c {
                    *cell += reg;
                }
            }
        }
    }

    let delta = vec![1.0 / m as f64; m];
    let stay = if m == 1 { 1.0 } else { 0.85 };
    let off = if m == 1 {
        0.0
    } else {
        (1.0 - stay) / (m - 1) as f64
    };
    let mut gamma = vec![vec![off; m]; m];
    for (i, row) in gamma.iter_mut().enumerate() {
        row[i] = stay;
    }

    MultivariateHmmParams {
        n_states: m,
        n_features: d,
        delta,
        gamma,
        means,
        covariances: covs,
    }
}

fn cholesky_spd(mat: &[Vec<f64>]) -> Result<Vec<Vec<f64>>, MultivariateHmmError> {
    let d = mat.len();
    let mut lower = vec![vec![0.0; d]; d];
    for i in 0..d {
        for j in 0..=i {
            let mut sum = mat[i][j];
            for k in 0..j {
                sum -= lower[i][k] * lower[j][k];
            }
            if i == j {
                if !sum.is_finite() || sum <= 0.0 {
                    return Err(MultivariateHmmError::InvalidParams(
                        "covariance matrix is not positive definite".into(),
                    ));
                }
                lower[i][j] = sum.sqrt();
            } else {
                lower[i][j] = sum / lower[j][j];
            }
        }
    }
    Ok(lower)
}

fn log_sum_exp(vals: &[f64]) -> f64 {
    let max_val = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if !max_val.is_finite() {
        return max_val;
    }
    let sum: f64 = vals.iter().map(|&v| (v - max_val).exp()).sum();
    max_val + sum.ln()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::regimes::gaussian_hmm::GaussianHmmParams;

    #[test]
    fn univariate_slice_matches_gaussian_hmm() {
        let obs_1d = [0.001, -0.02, 0.002, 0.003, -0.03, -0.025, 0.001, 0.004];
        let obs_mv: Vec<Vec<f64>> = obs_1d.iter().map(|&x| vec![x]).collect();

        let uni = GaussianHmmParams::new(
            vec![0.6, 0.4],
            vec![vec![0.9, 0.1], vec![0.15, 0.85]],
            vec![0.002, -0.015],
            vec![0.005, 0.02],
        )
        .expect("valid univariate");
        let mv = MultivariateHmmParams::new(
            vec![0.6, 0.4],
            vec![vec![0.9, 0.1], vec![0.15, 0.85]],
            vec![vec![0.002], vec![-0.015]],
            vec![vec![vec![0.005 * 0.005]], vec![vec![0.02 * 0.02]]],
        )
        .expect("valid multivariate");

        let uni_dec = uni.decode(&obs_1d).expect("uni decode");
        let mv_dec = mv.decode(&obs_mv).expect("mv decode");
        approx::assert_relative_eq!(mv_dec.mllk, uni_dec.mllk, epsilon = 1e-10);
        for s in 0..2 {
            for t in 0..obs_1d.len() {
                approx::assert_relative_eq!(
                    mv_dec.forward_filter[s][t],
                    uni_dec.forward_filter[s][t],
                    epsilon = 1e-10
                );
                approx::assert_relative_eq!(
                    mv_dec.smooth_probs[s][t],
                    uni_dec.smooth_probs[s][t],
                    epsilon = 1e-10
                );
            }
        }
        assert_eq!(mv_dec.viterbi_path, uni_dec.viterbi_path);
    }

    #[test]
    fn batch_decode_matches_streaming_filter_and_em_separates_regimes() {
        // Two clearly separated 2D regimes (calm positive vs volatile negative).
        let mut obs = Vec::new();
        for i in 0..60 {
            let phase = (i as f64) * 0.37;
            if (i / 15) % 2 == 0 {
                obs.push(vec![0.01 + 0.002 * phase.sin(), 0.01 + 0.001 * phase.cos()]);
            } else {
                obs.push(vec![
                    -0.03 + 0.004 * phase.sin(),
                    0.06 + 0.003 * phase.cos(),
                ]);
            }
        }
        let cfg = MultivariateHmmFitConfig {
            n_states: 2,
            max_iter: 40,
            tol: 1e-6,
            cov_type: CovarianceType::Full,
            reg_covar: 1e-5,
        };
        let fit = fit_multivariate_em(&obs, &cfg).expect("em fits");
        assert!(fit.log_likelihood.is_finite());

        let dec = fit.params.decode(&obs).expect("decode");
        let mut filter = MultivariateHmmFilter::new(fit.params.clone()).expect("filter");
        for (t, x) in obs.iter().enumerate() {
            let p = filter.next(x.as_slice());
            for s in 0..2 {
                approx::assert_relative_eq!(p[s], dec.forward_filter[s][t], epsilon = 1e-12);
            }
        }
        // Regime separation: state means should be far apart.
        let dist = (fit.params.means[0][0] - fit.params.means[1][0])
            .hypot(fit.params.means[0][1] - fit.params.means[1][1]);
        assert!(dist > 0.04, "regimes did not separate: dist={dist}");
    }
}
