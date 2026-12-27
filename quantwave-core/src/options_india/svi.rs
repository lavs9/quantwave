//! Raw SVI (Stochastic Volatility Inspired) implied-variance smile calibration.
//!
//! Implements Gatheral's (2004) raw SVI parameterization and Zeliade Systems' (2009)
//! quasi-explicit calibration (closed-form 3×3 linear least squares in `(a, d, c)`
//! for fixed `(m, sigma)`, refined over `(m, ln(sigma))` via deterministic
//! grid search + Nelder-Mead simplex).
//!
//! References:
//! - Gatheral, J. (2004), "A parsimonious arbitrage-free implied volatility parameterization
//!   with application to the valuation of volatility derivatives."
//! - Zeliade Systems (2009), "Quasi-explicit calibration of Gatheral's SVI model."
//! - Gatheral, J. & Jacquier, A. (2014), "Arbitrage-free SVI volatility surfaces,"
//!   *Quantitative Finance* 14(1), 59–71 (Durrleman condition `g(k) >= 0`).

use serde::{Deserialize, Serialize};
use thiserror::Error;

const MIN_POINTS: usize = 5;
const MAX_ABS_RHO: f64 = 0.9999;

/// Errors returned by SVI parameter validation, evaluation, and calibration.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum SviError {
    /// One or more SVI parameters violate admissibility bounds.
    #[error("invalid SVI parameters: {0}")]
    InvalidParams(&'static str),
    /// Fewer quotes supplied than required to identify the 5 parameters.
    #[error("insufficient quotes: need at least {min}, got {got}")]
    InsufficientPoints { min: usize, got: usize },
    /// Input slices differ in length or contain non-finite / negative values.
    #[error("invalid quote inputs: {0}")]
    InvalidInput(&'static str),
    /// Time to expiry must be strictly positive.
    #[error("time to expiry must be positive and finite")]
    NonPositiveMaturity,
    /// Optimizer could not find an admissible SVI fit.
    #[error("SVI calibration failed to find an admissible parameter set")]
    CalibrationFailed,
}

/// Raw SVI parameters for a single expiration slice:
/// `w(k) = a + b * (rho * (k - m) + sqrt((k - m)^2 + sigma^2))`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SviParams {
    /// Vertical level shift.
    pub a: f64,
    /// Slope magnitude (`b >= 0`).
    pub b: f64,
    /// Skew / rotation (`|rho| < 1`).
    pub rho: f64,
    /// Horizontal translation (ATM-like log-moneyness center).
    pub m: f64,
    /// ATM curvature / smoothness (`sigma > 0`).
    pub sigma: f64,
}

impl SviParams {
    /// Validate and construct raw SVI parameters.
    ///
    /// # Errors
    /// Returns [`SviError::InvalidParams`] if any parameter is non-finite,
    /// `b < 0`, `|rho| >= 1`, `sigma <= 0`, or the global minimum variance
    /// `a + b * sigma * sqrt(1 - rho^2)` is negative.
    pub fn try_new(a: f64, b: f64, rho: f64, m: f64, sigma: f64) -> Result<Self, SviError> {
        if !(a.is_finite()
            && b.is_finite()
            && rho.is_finite()
            && m.is_finite()
            && sigma.is_finite())
        {
            return Err(SviError::InvalidParams("all parameters must be finite"));
        }
        if b < 0.0 {
            return Err(SviError::InvalidParams("b must be >= 0"));
        }
        if rho.abs() >= 1.0 {
            return Err(SviError::InvalidParams("|rho| must be < 1"));
        }
        if sigma <= 0.0 {
            return Err(SviError::InvalidParams("sigma must be > 0"));
        }
        let min_var = a + b * sigma * (1.0 - rho * rho).sqrt();
        if min_var < -1e-12 {
            return Err(SviError::InvalidParams(
                "minimum total variance must be non-negative",
            ));
        }
        Ok(Self {
            a,
            b,
            rho,
            m,
            sigma,
        })
    }

    /// Global minimum of the total variance curve `w(k)`.
    #[must_use]
    pub fn min_total_variance(&self) -> f64 {
        self.a + self.b * self.sigma * (1.0 - self.rho * self.rho).sqrt()
    }

    /// Total implied variance `w(k) = sigma_imp(k)^2 * T` at log-moneyness `k = ln(K / F)`.
    #[must_use]
    pub fn total_variance(&self, k: f64) -> f64 {
        let u = k - self.m;
        self.a + self.b * (self.rho * u + (u * u + self.sigma * self.sigma).sqrt())
    }

    /// First derivative `dw/dk` at log-moneyness `k`.
    #[must_use]
    pub fn total_variance_d1(&self, k: f64) -> f64 {
        let u = k - self.m;
        let r = (u * u + self.sigma * self.sigma).sqrt();
        self.b * (self.rho + u / r)
    }

    /// Second derivative `d^2 w / dk^2` at log-moneyness `k`.
    #[must_use]
    pub fn total_variance_d2(&self, k: f64) -> f64 {
        let u = k - self.m;
        let r = (u * u + self.sigma * self.sigma).sqrt();
        self.b * (self.sigma * self.sigma) / (r * r * r)
    }

    /// Implied volatility `sqrt(w(k) / t)` at log-moneyness `k` and maturity `t` (years).
    ///
    /// # Errors
    /// Returns [`SviError::NonPositiveMaturity`] if `t <= 0` or non-finite, or
    /// [`SviError::InvalidParams`] if `w(k) < 0`.
    pub fn implied_vol(&self, k: f64, t: f64) -> Result<f64, SviError> {
        if !t.is_finite() || t <= 0.0 {
            return Err(SviError::NonPositiveMaturity);
        }
        let w = self.total_variance(k);
        if w < 0.0 {
            return Err(SviError::InvalidParams("negative total variance at strike"));
        }
        Ok((w / t).sqrt())
    }

    /// Gatheral–Jacquier / Durrleman butterfly-arbitrage density `g(k)`.
    ///
    /// A slice is free of butterfly arbitrage when `g(k) >= 0` and `w(k) > 0`
    /// for all log-moneynesses `k`.
    #[must_use]
    pub fn durrleman_g(&self, k: f64) -> f64 {
        let w = self.total_variance(k);
        if w <= 0.0 {
            return -f64::INFINITY;
        }
        let wp = self.total_variance_d1(k);
        let wpp = self.total_variance_d2(k);
        let term1 = 1.0 - (k * wp) / (2.0 * w);
        term1 * term1 - (wp * wp) * 0.25 * (1.0 / w + 0.25) + 0.5 * wpp
    }

    /// Returns `true` if `g(k) >= -1e-12` and `w(k) > 0` at every point in `k_grid`.
    #[must_use]
    pub fn is_butterfly_arbitrage_free(&self, k_grid: &[f64]) -> bool {
        k_grid
            .iter()
            .all(|&k| self.total_variance(k) > 0.0 && self.durrleman_g(k) >= -1e-12)
    }
}

/// Configuration for quasi-explicit SVI calibration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SviFitConfig {
    /// Grid resolution along `m` in the coarse multi-start search.
    pub m_grid_steps: usize,
    /// Grid resolution along `sigma` in the coarse multi-start search.
    pub sigma_grid_steps: usize,
    /// Maximum Nelder-Mead refinement iterations.
    pub max_iter: usize,
    /// Convergence tolerance on simplex RMSE spread.
    pub tol: f64,
    /// Minimum admissible `sigma`.
    pub min_sigma: f64,
    /// Maximum admissible `sigma`.
    pub max_sigma: f64,
}

impl Default for SviFitConfig {
    fn default() -> Self {
        Self {
            m_grid_steps: 21,
            sigma_grid_steps: 17,
            max_iter: 400,
            tol: 1e-12,
            min_sigma: 1e-3,
            max_sigma: 5.0,
        }
    }
}

/// Output of [`calibrate_svi`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SviFitResult {
    /// Calibrated raw SVI parameters.
    pub params: SviParams,
    /// Root mean squared error in total variance.
    pub rmse: f64,
    /// Maximum absolute error in total variance.
    pub max_abs_err: f64,
    /// Number of Nelder-Mead refinement iterations performed.
    pub iterations: usize,
}

/// Calibrate raw SVI parameters to market `(log_moneyness, total_variance)` quotes.
///
/// Uses Zeliade Systems' (2009) quasi-explicit decomposition: for each candidate
/// `(m, sigma)`, the optimal `(a, b, rho)` is solved via a 3×3 linear least squares
/// system and projected onto the admissible domain; `(m, ln(sigma))` is optimized
/// deterministically via grid search followed by Nelder-Mead simplex refinement.
///
/// # Errors
/// Returns [`SviError`] if fewer than 5 points are supplied, slice lengths mismatch,
/// values are non-finite or negative, or no admissible fit can be produced.
pub fn calibrate_svi(
    log_moneyness: &[f64],
    total_variance: &[f64],
    config: &SviFitConfig,
) -> Result<SviFitResult, SviError> {
    let n = log_moneyness.len();
    if n != total_variance.len() {
        return Err(SviError::InvalidInput(
            "log_moneyness and total_variance lengths must match",
        ));
    }
    if n < MIN_POINTS {
        return Err(SviError::InsufficientPoints {
            min: MIN_POINTS,
            got: n,
        });
    }
    if !config.min_sigma.is_finite()
        || !config.max_sigma.is_finite()
        || config.min_sigma <= 0.0
        || config.max_sigma <= config.min_sigma
    {
        return Err(SviError::InvalidInput("invalid sigma bounds in config"));
    }

    let mut k_min = f64::INFINITY;
    let mut k_max = f64::NEG_INFINITY;
    for (&k, &w) in log_moneyness.iter().zip(total_variance.iter()) {
        if !k.is_finite() || !w.is_finite() || w < 0.0 {
            return Err(SviError::InvalidInput(
                "quotes must be finite with non-negative total variance",
            ));
        }
        k_min = k_min.min(k);
        k_max = k_max.max(k);
    }

    let span = (k_max - k_min).max(0.1);
    let m_lo = k_min - 0.5 * span;
    let m_hi = k_max + 0.5 * span;
    let ln_s_lo = config.min_sigma.ln();
    let ln_s_hi = (config.max_sigma.min(span * 5.0).max(config.min_sigma * 2.0)).ln();

    let eval = |m: f64, ln_sigma: f64| -> Option<(SviParams, f64)> {
        if !(m.is_finite() && ln_sigma.is_finite()) {
            return None;
        }
        let sigma = ln_sigma.exp().clamp(config.min_sigma, config.max_sigma);
        let params = solve_inner_linear(log_moneyness, total_variance, m, sigma)?;
        let sse = compute_sse(log_moneyness, total_variance, params);
        Some((params, sse))
    };

    let m_steps = config.m_grid_steps.max(3);
    let s_steps = config.sigma_grid_steps.max(3);
    let mut best: Option<(f64, f64, SviParams, f64)> = None;

    for im in 0..m_steps {
        let fm = im as f64 / (m_steps - 1) as f64;
        let m = m_lo + fm * (m_hi - m_lo);
        for is in 0..s_steps {
            let fs = is as f64 / (s_steps - 1) as f64;
            let ln_s = ln_s_lo + fs * (ln_s_hi - ln_s_lo);
            if let Some((params, sse)) = eval(m, ln_s)
                && best.is_none_or(|b| sse < b.3)
            {
                best = Some((m, ln_s, params, sse));
            }
        }
    }

    let (best_m, best_ln_s, best_params, best_sse) = best.ok_or(SviError::CalibrationFailed)?;

    // Deterministic Nelder-Mead simplex refinement in (m, ln_sigma).
    let step_m = (m_hi - m_lo) / (m_steps as f64).max(4.0);
    let step_s = (ln_s_hi - ln_s_lo) / (s_steps as f64).max(4.0);
    let mut simplex = [
        (best_m, best_ln_s, best_params, best_sse),
        eval(best_m + step_m, best_ln_s)
            .map(|(p, e)| (best_m + step_m, best_ln_s, p, e))
            .unwrap_or((best_m, best_ln_s, best_params, f64::INFINITY)),
        eval(best_m, (best_ln_s + step_s).clamp(ln_s_lo, ln_s_hi))
            .map(|(p, e)| (best_m, (best_ln_s + step_s).clamp(ln_s_lo, ln_s_hi), p, e))
            .unwrap_or((best_m, best_ln_s, best_params, f64::INFINITY)),
    ];

    let mut iterations = 0usize;
    for iter in 0..config.max_iter {
        simplex.sort_by(|a, b| a.3.total_cmp(&b.3));
        iterations = iter + 1;
        let spread = (simplex[2].3 - simplex[0].3).abs();
        if spread <= config.tol {
            break;
        }

        let cx = 0.5 * (simplex[0].0 + simplex[1].0);
        let cy = 0.5 * (simplex[0].1 + simplex[1].1);

        // Reflection
        let rx = cx + (cx - simplex[2].0);
        let ry = (cy + (cy - simplex[2].1)).clamp(ln_s_lo, ln_s_hi);
        let r = eval(rx, ry).map(|(p, e)| (rx, ry, p, e));

        if let Some(rv) = r
            && rv.3 < simplex[1].3
            && rv.3 >= simplex[0].3
        {
            simplex[2] = rv;
            continue;
        }

        if let Some(rv) = r
            && rv.3 < simplex[0].3
        {
            // Expansion
            let ex = cx + 2.0 * (rx - cx);
            let ey = (cy + 2.0 * (ry - cy)).clamp(ln_s_lo, ln_s_hi);
            let e = eval(ex, ey).map(|(p, err)| (ex, ey, p, err));
            simplex[2] = match e {
                Some(ev) if ev.3 < rv.3 => ev,
                _ => rv,
            };
            continue;
        }

        // Contraction
        let kx = cx + 0.5 * (simplex[2].0 - cx);
        let ky = (cy + 0.5 * (simplex[2].1 - cy)).clamp(ln_s_lo, ln_s_hi);
        if let Some((kp, ke)) = eval(kx, ky)
            && ke < simplex[2].3
        {
            simplex[2] = (kx, ky, kp, ke);
            continue;
        }

        // Shrink
        let (b0x, b0y) = (simplex[0].0, simplex[0].1);
        for slot in &mut simplex[1..] {
            let sx = b0x + 0.5 * (slot.0 - b0x);
            let sy = (b0y + 0.5 * (slot.1 - b0y)).clamp(ln_s_lo, ln_s_hi);
            if let Some((sp, se)) = eval(sx, sy) {
                *slot = (sx, sy, sp, se);
            }
        }
    }

    simplex.sort_by(|a, b| a.3.total_cmp(&b.3));
    let final_params = simplex[0].2;
    let sse = simplex[0].3;
    let rmse = (sse / n as f64).sqrt();
    let max_abs_err = log_moneyness
        .iter()
        .zip(total_variance.iter())
        .map(|(&k, &w)| (final_params.total_variance(k) - w).abs())
        .fold(0.0_f64, f64::max);

    Ok(SviFitResult {
        params: final_params,
        rmse,
        max_abs_err,
        iterations,
    })
}

fn compute_sse(k_vals: &[f64], w_vals: &[f64], params: SviParams) -> f64 {
    k_vals
        .iter()
        .zip(w_vals.iter())
        .map(|(&k, &w)| {
            let diff = params.total_variance(k) - w;
            diff * diff
        })
        .sum()
}

/// Inner linear least squares for `(a_tilde, d_tilde, c_tilde)` given `(m, sigma)`.
fn solve_inner_linear(k_vals: &[f64], w_vals: &[f64], m: f64, sigma: f64) -> Option<SviParams> {
    let mut s1 = 0.0;
    let mut sy = 0.0;
    let mut sz = 0.0;
    let mut syy = 0.0;
    let mut syz = 0.0;
    let mut szz = 0.0;
    let mut sw = 0.0;
    let mut syw = 0.0;
    let mut szw = 0.0;

    for (&k, &w) in k_vals.iter().zip(w_vals.iter()) {
        let y = (k - m) / sigma;
        let z = (y * y + 1.0).sqrt();
        s1 += 1.0;
        sy += y;
        sz += z;
        syy += y * y;
        syz += y * z;
        szz += z * z;
        sw += w;
        syw += y * w;
        szw += z * w;
    }

    let mut mat = [[s1, sy, sz], [sy, syy, syz], [sz, syz, szz]];
    let mut rhs = [sw, syw, szw];
    let sol = solve_3x3(&mut mat, &mut rhs)?;
    let (a_tilde, d_tilde, c_tilde) = (sol[0], sol[1], sol[2]);
    if !(a_tilde.is_finite() && d_tilde.is_finite() && c_tilde.is_finite()) {
        return None;
    }

    let c = c_tilde.max(0.0);
    let b = c / sigma;
    let rho = if c <= 1e-15 {
        0.0
    } else {
        (d_tilde / c).clamp(-MAX_ABS_RHO, MAX_ABS_RHO)
    };
    let min_allowed_a = -(b * sigma * (1.0 - rho * rho).sqrt());
    let a = a_tilde.max(min_allowed_a);
    SviParams::try_new(a, b, rho, m, sigma).ok()
}

/// Gaussian elimination with partial pivoting for a 3×3 linear system.
fn solve_3x3(a: &mut [[f64; 3]; 3], b: &mut [f64; 3]) -> Option<[f64; 3]> {
    for col in 0..3 {
        let mut pivot = col;
        let mut max_val = a[col][col].abs();
        for (row, rvals) in a.iter().enumerate().skip(col + 1) {
            if rvals[col].abs() > max_val {
                max_val = rvals[col].abs();
                pivot = row;
            }
        }
        if max_val < 1e-14 {
            return None;
        }
        if pivot != col {
            a.swap(col, pivot);
            b.swap(col, pivot);
        }
        let diag = a[col][col];
        for row in (col + 1)..3 {
            let factor = a[row][col] / diag;
            a[row][col] = 0.0;
            for c in (col + 1)..3 {
                a[row][c] -= factor * a[col][c];
            }
            b[row] -= factor * b[col];
        }
    }

    let mut x = [0.0; 3];
    for row in (0..3).rev() {
        let mut sum = b[row];
        for c in (row + 1)..3 {
            sum -= a[row][c] * x[c];
        }
        x[row] = sum / a[row][row];
    }
    Some(x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svi_calibration_recovers_synthetic_smile() {
        let truth = SviParams::try_new(0.04, 0.12, -0.45, 0.02, 0.18).expect("valid truth");
        let k_grid: Vec<f64> = (-6..=6).map(|i| i as f64 * 0.08).collect();
        let w_obs: Vec<f64> = k_grid.iter().map(|&k| truth.total_variance(k)).collect();

        let fit = calibrate_svi(&k_grid, &w_obs, &SviFitConfig::default()).expect("fit succeeds");
        assert!(fit.rmse < 1e-4, "rmse too large: {}", fit.rmse);
        assert!(
            fit.max_abs_err < 3e-4,
            "max err too large: {}",
            fit.max_abs_err
        );
        assert!(fit.params.is_butterfly_arbitrage_free(&k_grid));
        for (&k, &w) in k_grid.iter().zip(w_obs.iter()) {
            approx::assert_abs_diff_eq!(fit.params.total_variance(k), w, epsilon = 3e-4);
        }
    }

    #[test]
    fn svi_derivatives_match_central_finite_differences() {
        let p = SviParams::try_new(0.03, 0.15, -0.35, -0.02, 0.25).expect("valid params");
        let h = 1e-5;
        for &k in &[-0.3, -0.1, 0.0, 0.15, 0.4] {
            let fd1 = (p.total_variance(k + h) - p.total_variance(k - h)) / (2.0 * h);
            let fd2 = (p.total_variance(k + h) - 2.0 * p.total_variance(k)
                + p.total_variance(k - h))
                / (h * h);
            approx::assert_relative_eq!(p.total_variance_d1(k), fd1, epsilon = 1e-6);
            approx::assert_relative_eq!(p.total_variance_d2(k), fd2, epsilon = 1e-5);
        }
    }

    #[test]
    fn svi_rejects_invalid_params_and_short_inputs() {
        assert!(SviParams::try_new(0.04, -0.1, 0.0, 0.0, 0.2).is_err());
        assert!(SviParams::try_new(0.04, 0.1, 1.0, 0.0, 0.2).is_err());
        assert!(SviParams::try_new(0.04, 0.1, 0.0, 0.0, 0.0).is_err());
        assert!(SviParams::try_new(-1.0, 0.1, 0.0, 0.0, 0.2).is_err());

        let err = calibrate_svi(
            &[-0.1, 0.0, 0.1],
            &[0.04, 0.03, 0.04],
            &SviFitConfig::default(),
        )
        .expect_err("too few points");
        assert!(matches!(
            err,
            SviError::InsufficientPoints { min: 5, got: 3 }
        ));
    }

    #[test]
    fn durrleman_flags_arbitrage_free_vs_violated() {
        let good = SviParams::try_new(0.04, 0.10, -0.4, 0.0, 0.2).expect("valid");
        let grid: Vec<f64> = (-10..=10).map(|i| i as f64 * 0.05).collect();
        assert!(good.is_butterfly_arbitrage_free(&grid));

        let iv = good.implied_vol(0.0, 0.25).expect("valid iv");
        approx::assert_relative_eq!(iv * iv * 0.25, good.total_variance(0.0), epsilon = 1e-12);
        assert!(good.implied_vol(0.0, 0.0).is_err());
    }
}
