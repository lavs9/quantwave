//! Risk-Constrained Kelly Portfolio Sizing (Boyd et al., 2017).
//!
//! Implements both:
//! 1. [`kelly_portfolio`] — Quadratic (Gaussian) risk-constrained Kelly growth maximization
//!    given expected excess returns $\mu$ and covariance $\Sigma$.
//! 2. [`kelly_scenarios`] — Exact concave log-growth maximization $\mathbb{E}[\ln(1 + r_f + R^T b)]$
//!    over a `(T, N)` matrix of asset returns.
//!
//! Both solvers support:
//! - Fractional Kelly scaling ($\gamma \in (0, 1]$)
//! - Long-only or long-short box bounds $[l_i, u_i]$
//! - Gross leverage limit $\sum_i |b_i| \le L_{\max}$
//! - Boyd et al. probabilistic drawdown constraint $\mathbb{P}(\text{MDD} \ge \alpha) \le \beta$,
//!   enforced via the convex quadratic bound
//!   $\frac{1 + c_{\text{dd}}}{2} b^T \Sigma b \le r_f + \mu^T b$
//!   where $c_{\text{dd}} = \frac{\ln(1/\beta)}{\ln(1/(1-\alpha))}$.

use super::{Bounds, PortfolioError};
use nalgebra::{DMatrix, DVector};

/// Configuration for risk-constrained Kelly portfolio optimization.
#[derive(Debug, Clone)]
pub struct KellyConfig {
    /// Per-period risk-free rate $r_f$ (default `0.0`).
    pub risk_free_rate: f64,
    /// Kelly fraction $\gamma \in (0, 1]$ (e.g., `1.0` for full Kelly, `0.5` for half-Kelly).
    pub kelly_fraction: f64,
    /// Maximum gross leverage $\sum_i |b_i| \le L_{\max}$ (default `1.0`).
    pub max_leverage: f64,
    /// Restrict weights to $b_i \ge 0$ when `bounds` is `None` (default `true`).
    pub long_only: bool,
    /// Optional maximum drawdown threshold $\alpha \in (0, 1)$ (e.g. `0.20` for 20% MDD).
    pub max_drawdown: Option<f64>,
    /// Maximum allowed probability $\beta \in (0, 1)$ of exceeding `max_drawdown` (default `0.05`).
    pub drawdown_prob: f64,
    /// Maximum solver iterations (default `500`).
    pub max_iter: usize,
    /// Convergence tolerance on projected gradient step (default `1e-9`).
    pub tol: f64,
}

impl Default for KellyConfig {
    fn default() -> Self {
        Self {
            risk_free_rate: 0.0,
            kelly_fraction: 1.0,
            max_leverage: 1.0,
            long_only: true,
            max_drawdown: None,
            drawdown_prob: 0.05,
            max_iter: 500,
            tol: 1e-9,
        }
    }
}

/// Solution from a risk-constrained Kelly optimization.
#[derive(Debug, Clone)]
pub struct KellyResult {
    /// Optimal bet fractions $b^*$ (cash fraction is $1 - \sum_i b_i^*$).
    pub weights: DVector<f64>,
    /// Achieved per-period expected log-growth rate $g(b^*)$.
    pub expected_growth_rate: f64,
    /// Achieved per-period expected portfolio return $r_f + \mu^T b^*$.
    pub expected_return: f64,
    /// Portfolio return volatility $\sqrt{b^{*T} \Sigma b^*}$.
    pub portfolio_volatility: f64,
    /// Gross leverage $\sum_i |b_i^*|$.
    pub gross_leverage: f64,
    /// Implied drawdown exceedance probability $(1 - \alpha)^{2g / \sigma^2}$ when `max_drawdown` is set.
    pub implied_drawdown_prob: Option<f64>,
    /// Total gradient iterations executed.
    pub iterations: usize,
}

fn validate_config(config: &KellyConfig) -> Result<Option<f64>, PortfolioError> {
    if !config.risk_free_rate.is_finite() {
        return Err(PortfolioError::NonFinite("risk_free_rate".into()));
    }
    if !config.kelly_fraction.is_finite()
        || config.kelly_fraction <= 0.0
        || config.kelly_fraction > 1.0
    {
        return Err(PortfolioError::DegenerateCov(
            "kelly_fraction must be in (0, 1]".into(),
        ));
    }
    if !config.max_leverage.is_finite() || config.max_leverage <= 0.0 {
        return Err(PortfolioError::DegenerateCov(
            "max_leverage must be positive".into(),
        ));
    }
    if !config.drawdown_prob.is_finite()
        || config.drawdown_prob <= 0.0
        || config.drawdown_prob >= 1.0
    {
        return Err(PortfolioError::DegenerateCov(
            "drawdown_prob must be in (0, 1)".into(),
        ));
    }
    if let Some(alpha) = config.max_drawdown {
        if !alpha.is_finite() || alpha <= 0.0 || alpha >= 1.0 {
            return Err(PortfolioError::DegenerateCov(
                "max_drawdown must be in (0, 1)".into(),
            ));
        }
        let c_dd = (1.0 / config.drawdown_prob).ln() / (1.0 / (1.0 - alpha)).ln();
        Ok(Some(c_dd))
    } else {
        Ok(None)
    }
}

fn resolve_bounds(
    n: usize,
    config: &KellyConfig,
    bounds: Option<&[Bounds]>,
) -> Result<Vec<Bounds>, PortfolioError> {
    if let Some(b) = bounds {
        if b.len() != n {
            return Err(PortfolioError::BoundsLengthMismatch(b.len(), n));
        }
        for &(lo, hi) in b {
            if !lo.is_finite() || !hi.is_finite() || lo > hi {
                return Err(PortfolioError::DegenerateCov(format!(
                    "invalid bounds ({lo}, {hi})"
                )));
            }
            if config.long_only && lo < 0.0 {
                return Err(PortfolioError::DegenerateCov(
                    "long_only=true conflicts with negative lower bound".into(),
                ));
            }
        }
        Ok(b.to_vec())
    } else if config.long_only {
        Ok(vec![(0.0, config.max_leverage); n])
    } else {
        Ok(vec![(-config.max_leverage, config.max_leverage); n])
    }
}

/// Soft-thresholding operator $\text{sign}(x) \max(|x| - \nu, 0)$.
#[inline]
fn soft_threshold(x: f64, nu: f64) -> f64 {
    if x > nu {
        x - nu
    } else if x < -nu {
        x + nu
    } else {
        0.0
    }
}

/// Exact Euclidean projection onto $\{b : l_i \le b_i \le u_i,\; \sum_i |b_i| \le L_{\max}\}$.
fn project_box_l1(y: &DVector<f64>, bounds: &[Bounds], max_leverage: f64) -> DVector<f64> {
    let n = y.len();
    let mut out = DVector::zeros(n);
    let mut l1 = 0.0;
    for i in 0..n {
        let v = y[i].clamp(bounds[i].0, bounds[i].1);
        out[i] = v;
        l1 += v.abs();
    }
    if l1 <= max_leverage + 1e-12 {
        return out;
    }

    let mut lo = 0.0;
    let mut hi = y.iter().map(|v| v.abs()).fold(0.0_f64, f64::max);
    for _ in 0..64 {
        let mid = 0.5 * (lo + hi);
        let mut s = 0.0;
        for i in 0..n {
            let v = soft_threshold(y[i], mid).clamp(bounds[i].0, bounds[i].1);
            s += v.abs();
        }
        if s > max_leverage {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    for i in 0..n {
        out[i] = soft_threshold(y[i], hi).clamp(bounds[i].0, bounds[i].1);
    }
    out
}

/// Boyd et al. drawdown slack: $s(b) = (r_f + \mu^T b) - \frac{1 + c_{\text{dd}}}{2} b^T \Sigma b \ge 0$.
#[inline]
fn drawdown_slack(
    b: &DVector<f64>,
    mean: &DVector<f64>,
    cov: &DMatrix<f64>,
    rf: f64,
    c_dd: f64,
) -> f64 {
    let sigma_b = cov * b;
    let var = b.dot(&sigma_b);
    let ret = rf + mean.dot(b);
    ret - 0.5 * (1.0 + c_dd) * var
}

fn implied_dd_prob(growth: f64, var: f64, alpha: Option<f64>) -> Option<f64> {
    let a = alpha?;
    if var <= 1e-18 {
        return Some(if growth >= 0.0 { 0.0 } else { 1.0 });
    }
    if growth <= 0.0 {
        return Some(1.0);
    }
    let ratio = 2.0 * growth / var;
    Some((1.0 - a).powf(ratio).clamp(0.0, 1.0))
}

/// Solve quadratic risk-constrained Kelly for a given effective risk-aversion multiplier `kappa`
/// on $\frac{1}{2} b^T \Sigma b$, using FISTA / projected gradient.
fn solve_quadratic_kelly_inner(
    mean: &DVector<f64>,
    cov: &DMatrix<f64>,
    bounds: &[Bounds],
    max_leverage: f64,
    kappa: f64,
    max_iter: usize,
    tol: f64,
) -> (DVector<f64>, usize) {
    let n = mean.len();
    // Estimate Lipschitz constant L = kappa * ||Sigma||_F (safe upper bound on spectral norm)
    let frob = cov.norm().max(1e-12);
    let lipschitz = (kappa * frob).max(1e-8);
    let step = 1.0 / lipschitz;

    let mut x = project_box_l1(&DVector::zeros(n), bounds, max_leverage);
    let mut y = x.clone();
    let mut t = 1.0_f64;
    let mut iters = 0usize;

    for k in 0..max_iter {
        iters = k + 1;
        // Minimize f(b) = (kappa/2) b^T Sigma b - mu^T b => grad = kappa * Sigma * y - mu
        let grad = cov * &y * kappa - mean;
        let x_next = project_box_l1(&(&y - &grad * step), bounds, max_leverage);
        let diff = (&x_next - &x).norm();
        if diff <= tol * (1.0 + x.norm()) {
            x = x_next;
            break;
        }
        // Adaptive restart if momentum opposes gradient
        let t_next = 0.5 * (1.0 + (1.0 + 4.0 * t * t).sqrt());
        if (&y - &x_next).dot(&(&x_next - &x)) > 0.0 {
            y = x_next.clone();
            t = 1.0;
        } else {
            y = &x_next + (&x_next - &x) * ((t - 1.0) / t_next);
            t = t_next;
        }
        x = x_next;
    }

    (x, iters)
}

/// Quadratic (Gaussian) Risk-Constrained Kelly Portfolio Optimization (Boyd et al.).
///
/// Maximizes $r_f + \mu^T b - \frac{1}{2\gamma} b^T \Sigma b$ subject to box bounds,
/// gross leverage $\sum_i |b_i| \le L_{\max}$, and (when `max_drawdown` is configured)
/// the Boyd et al. probabilistic drawdown constraint $\mathbb{P}(\text{MDD} \ge \alpha) \le \beta$.
pub fn kelly_portfolio(
    mean: &DVector<f64>,
    cov: &DMatrix<f64>,
    config: &KellyConfig,
    bounds: Option<&[Bounds]>,
) -> Result<KellyResult, PortfolioError> {
    let n = mean.len();
    if n == 0 {
        return Err(PortfolioError::NoAssets);
    }
    if cov.nrows() != cov.ncols() {
        return Err(PortfolioError::NonSquareCov(cov.nrows(), cov.ncols()));
    }
    if cov.nrows() != n {
        return Err(PortfolioError::MeanLengthMismatch(n, cov.nrows()));
    }
    if mean.iter().any(|x| !x.is_finite()) {
        return Err(PortfolioError::NonFinite("mean".into()));
    }
    if cov.iter().any(|x| !x.is_finite()) {
        return Err(PortfolioError::NonFinite("cov".into()));
    }

    let c_dd_opt = validate_config(config)?;
    let resolved_bounds = resolve_bounds(n, config, bounds)?;
    let base_kappa = 1.0 / config.kelly_fraction;

    let (mut weights, mut total_iters) = solve_quadratic_kelly_inner(
        mean,
        cov,
        &resolved_bounds,
        config.max_leverage,
        base_kappa,
        config.max_iter,
        config.tol,
    );

    if let Some(c_dd) = c_dd_opt
        && drawdown_slack(&weights, mean, cov, config.risk_free_rate, c_dd) < -1e-9
    {
        // Increase risk-aversion kappa via bisection until drawdown constraint holds.
        let mut lo = base_kappa;
        let mut hi = base_kappa.max(1.0 + c_dd) * 2.0;
        for _ in 0..24 {
            let (cand, it) = solve_quadratic_kelly_inner(
                mean,
                cov,
                &resolved_bounds,
                config.max_leverage,
                hi,
                config.max_iter,
                config.tol,
            );
            total_iters += it;
            if drawdown_slack(&cand, mean, cov, config.risk_free_rate, c_dd) >= 0.0 {
                weights = cand;
                break;
            }
            hi *= 2.0;
        }
        for _ in 0..32 {
            let mid = 0.5 * (lo + hi);
            let (cand, it) = solve_quadratic_kelly_inner(
                mean,
                cov,
                &resolved_bounds,
                config.max_leverage,
                mid,
                config.max_iter,
                config.tol,
            );
            total_iters += it;
            if drawdown_slack(&cand, mean, cov, config.risk_free_rate, c_dd) >= 0.0 {
                hi = mid;
                weights = cand;
            } else {
                lo = mid;
            }
            if (hi - lo) <= 1e-6 * (1.0 + lo) {
                break;
            }
        }
    }

    let sigma_b = cov * &weights;
    let var = weights.dot(&sigma_b).max(0.0);
    let expected_return = config.risk_free_rate + mean.dot(&weights);
    let expected_growth_rate = expected_return - 0.5 * var;
    let gross_leverage = weights.iter().map(|w| w.abs()).sum();
    let implied = implied_dd_prob(expected_growth_rate, var, config.max_drawdown);

    Ok(KellyResult {
        weights,
        expected_growth_rate,
        expected_return,
        portfolio_volatility: var.sqrt(),
        gross_leverage,
        implied_drawdown_prob: implied,
        iterations: total_iters,
    })
}

/// Evaluate penalized negative expected log-growth and its gradient on return scenarios:
/// $f(b) = -\frac{1}{T}\sum_t \ln(1 + r_f + R_t^T b) + \frac{\lambda_{\text{dd}}}{2} b^T \Sigma b$.
/// Returns `None` if any scenario hits $1 + r_f + R_t^T b \le 10^{-12}$.
fn scenario_obj_and_grad(
    returns: &DMatrix<f64>,
    b: &DVector<f64>,
    cov: &DMatrix<f64>,
    rf: f64,
    kappa_extra: f64,
) -> Option<(f64, DVector<f64>)> {
    let t_len = returns.nrows();
    let n = returns.ncols();
    let inv_t = 1.0 / t_len as f64;
    let mut obj = 0.0;
    let mut grad = DVector::zeros(n);

    for t in 0..t_len {
        let mut rb = 0.0;
        for j in 0..n {
            rb += returns[(t, j)] * b[j];
        }
        let wealth = 1.0 + rf + rb;
        if wealth <= 1e-12 || !wealth.is_finite() {
            return None;
        }
        obj -= inv_t * wealth.ln();
        let coeff = -inv_t / wealth;
        for j in 0..n {
            grad[j] += coeff * returns[(t, j)];
        }
    }

    if kappa_extra > 0.0 {
        let sigma_b = cov * b;
        obj += 0.5 * kappa_extra * b.dot(&sigma_b);
        grad += sigma_b * kappa_extra;
    }

    Some((obj, grad))
}

fn solve_scenarios_inner(
    returns: &DMatrix<f64>,
    cov: &DMatrix<f64>,
    bounds: &[Bounds],
    config: &KellyConfig,
    kappa_extra: f64,
) -> (DVector<f64>, usize) {
    let n = returns.ncols();
    let max_leverage = config.max_leverage;
    let rf = config.risk_free_rate;
    let max_iter = config.max_iter;
    let tol = config.tol;
    let mut x = project_box_l1(&DVector::zeros(n), bounds, max_leverage);
    // Ensure initial point is strictly feasible
    if scenario_obj_and_grad(returns, &x, cov, rf, kappa_extra).is_none() {
        x = DVector::zeros(n);
    }

    let mut step = 0.5_f64;
    let mut iters = 0usize;

    for k in 0..max_iter {
        iters = k + 1;
        let Some((fx, grad)) = scenario_obj_and_grad(returns, &x, cov, rf, kappa_extra) else {
            break;
        };

        // Backtracking Armijo line search along projected gradient
        let mut accepted = None;
        let mut cur_step = step;
        for _ in 0..40 {
            let cand = project_box_l1(&(&x - &grad * cur_step), bounds, max_leverage);
            if let Some((fc, _)) = scenario_obj_and_grad(returns, &cand, cov, rf, kappa_extra) {
                let d = &cand - &x;
                if fc <= fx + grad.dot(&d) + (0.5 / cur_step) * d.norm_squared() + 1e-15 {
                    accepted = Some((cand, d.norm()));
                    break;
                }
            }
            cur_step *= 0.5;
        }

        let Some((x_next, diff)) = accepted else {
            break;
        };
        x = x_next;
        step = (cur_step * 1.5).min(2.0);
        if diff <= tol * (1.0 + x.norm()) {
            break;
        }
    }

    (x, iters)
}

/// Exact Scenario-Based Risk-Constrained Kelly Portfolio Optimization (Boyd et al.).
///
/// Maximizes expected log-growth $\frac{1}{T} \sum_{t=1}^T \ln(1 + r_f + R_t^T b)$
/// over `(T, N)` asset return scenarios, with optional fractional Kelly scaling,
/// box/leverage bounds, and Boyd drawdown constraint.
pub fn kelly_scenarios(
    returns: &DMatrix<f64>,
    config: &KellyConfig,
    bounds: Option<&[Bounds]>,
) -> Result<KellyResult, PortfolioError> {
    let t_len = returns.nrows();
    let n = returns.ncols();
    if t_len < 2 {
        return Err(PortfolioError::InsufficientObservations);
    }
    if n == 0 {
        return Err(PortfolioError::NoAssets);
    }
    if returns.iter().any(|x| !x.is_finite()) {
        return Err(PortfolioError::NonFinite("returns".into()));
    }

    let c_dd_opt = validate_config(config)?;
    let resolved_bounds = resolve_bounds(n, config, bounds)?;

    // Sample mean and covariance for drawdown constraint & summary stats
    let inv_t = 1.0 / t_len as f64;
    let mut mean = DVector::zeros(n);
    for t in 0..t_len {
        for j in 0..n {
            mean[j] += returns[(t, j)] * inv_t;
        }
    }
    let mut cov = DMatrix::zeros(n, n);
    let inv_tm1 = 1.0 / (t_len - 1) as f64;
    for t in 0..t_len {
        for i in 0..n {
            let di = returns[(t, i)] - mean[i];
            for j in i..n {
                let dj = returns[(t, j)] - mean[j];
                cov[(i, j)] += di * dj * inv_tm1;
            }
        }
    }
    for i in 0..n {
        for j in 0..i {
            cov[(i, j)] = cov[(j, i)];
        }
    }

    // Fractional Kelly adds quadratic penalty (1/gamma - 1) * 0.5 * b^T Sigma b
    let base_extra = (1.0 / config.kelly_fraction) - 1.0;
    let (mut weights, mut total_iters) =
        solve_scenarios_inner(returns, &cov, &resolved_bounds, config, base_extra);

    if let Some(c_dd) = c_dd_opt
        && drawdown_slack(&weights, &mean, &cov, config.risk_free_rate, c_dd) < -1e-9
    {
        let mut lo = base_extra;
        let mut hi = (base_extra + c_dd).max(1.0);
        for _ in 0..24 {
            let (cand, it) = solve_scenarios_inner(returns, &cov, &resolved_bounds, config, hi);
            total_iters += it;
            if drawdown_slack(&cand, &mean, &cov, config.risk_free_rate, c_dd) >= 0.0 {
                weights = cand;
                break;
            }
            hi *= 2.0;
        }
        for _ in 0..28 {
            let mid = 0.5 * (lo + hi);
            let (cand, it) = solve_scenarios_inner(returns, &cov, &resolved_bounds, config, mid);
            total_iters += it;
            if drawdown_slack(&cand, &mean, &cov, config.risk_free_rate, c_dd) >= 0.0 {
                hi = mid;
                weights = cand;
            } else {
                lo = mid;
            }
            if (hi - lo) <= 1e-6 * (1.0 + lo) {
                break;
            }
        }
    }

    let sigma_b = &cov * &weights;
    let var = weights.dot(&sigma_b).max(0.0);
    let expected_return = config.risk_free_rate + mean.dot(&weights);
    let expected_growth_rate =
        scenario_obj_and_grad(returns, &weights, &cov, config.risk_free_rate, 0.0)
            .map_or(expected_return - 0.5 * var, |(neg_g, _)| -neg_g);
    let gross_leverage = weights.iter().map(|w| w.abs()).sum();
    let implied = implied_dd_prob(expected_growth_rate, var, config.max_drawdown);

    Ok(KellyResult {
        weights,
        expected_growth_rate,
        expected_return,
        portfolio_volatility: var.sqrt(),
        gross_leverage,
        implied_drawdown_prob: implied,
        iterations: total_iters,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn test_single_asset_kelly_matches_analytical_and_fractional() {
        // mu = 0.08, sigma^2 = 0.16 => unconstrained full Kelly = 0.08 / 0.16 = 0.50
        let mean = DVector::from_vec(vec![0.08]);
        let cov = DMatrix::from_row_slice(1, 1, &[0.16]);

        let full = kelly_portfolio(&mean, &cov, &KellyConfig::default(), None)
            .expect("full kelly succeeds");
        assert_relative_eq!(full.weights[0], 0.50, epsilon = 1e-6);

        let half_cfg = KellyConfig {
            kelly_fraction: 0.5,
            ..Default::default()
        };
        let half = kelly_portfolio(&mean, &cov, &half_cfg, None).expect("half kelly succeeds");
        assert_relative_eq!(half.weights[0], 0.25, epsilon = 1e-6);
        assert!(half.portfolio_volatility < full.portfolio_volatility);
    }

    #[test]
    fn test_drawdown_constraint_reduces_leverage_and_satisfies_bound() {
        let mean = DVector::from_vec(vec![0.12, 0.08]);
        let cov = DMatrix::from_row_slice(2, 2, &[0.04, 0.01, 0.01, 0.03]);

        let unconstrained = kelly_portfolio(
            &mean,
            &cov,
            &KellyConfig {
                max_leverage: 4.0,
                ..Default::default()
            },
            None,
        )
        .expect("unconstrained succeeds");

        let dd_cfg = KellyConfig {
            max_leverage: 4.0,
            max_drawdown: Some(0.15),
            drawdown_prob: 0.05,
            ..Default::default()
        };
        let constrained = kelly_portfolio(&mean, &cov, &dd_cfg, None).expect("dd kelly succeeds");

        assert!(constrained.gross_leverage < unconstrained.gross_leverage);
        let prob = constrained.implied_drawdown_prob.expect("implied prob");
        assert!(prob <= 0.05 + 1e-4, "implied prob {prob} exceeded 0.05");
    }

    #[test]
    fn test_scenario_kelly_respects_leverage_and_long_only() {
        let returns = DMatrix::from_row_slice(
            6,
            2,
            &[
                0.04, 0.01, -0.02, 0.01, 0.05, 0.02, 0.03, -0.01, -0.01, 0.02, 0.04, 0.01,
            ],
        );
        let cfg = KellyConfig {
            max_leverage: 1.0,
            long_only: true,
            max_drawdown: Some(0.20),
            drawdown_prob: 0.05,
            ..Default::default()
        };
        let res = kelly_scenarios(&returns, &cfg, None).expect("scenario kelly succeeds");
        assert!(res.weights.iter().all(|&w| w >= -1e-9));
        assert!(res.gross_leverage <= 1.0 + 1e-6);
        assert!(res.expected_growth_rate > 0.0);
    }
}
