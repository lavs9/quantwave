//! Institutional backtest overfitting guards & cross-validation (quantwave-dv48.1):
//! - Probabilistic Sharpe Ratio (PSR) — Bailey & López de Prado (2012)
//! - Deflated Sharpe Ratio (DSR) — Bailey & López de Prado (2014)
//! - Probability of Backtest Overfitting (PBO via CSCV) — Bailey, Borwein, López de Prado & Zhu (2014)
//! - Purged & Embargoed K-Fold CV — López de Prado (2018)

use crate::BacktestError;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::f64::consts::{EULER_GAMMA, SQRT_2};

/// Complementary error function approximation (Abramowitz & Stegun 7.1.26, max error ~1.5e-7).
#[inline]
fn erfc_approx(x: f64) -> f64 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let res = poly * (-z * z).exp();
    if x >= 0.0 { res } else { 2.0 - res }
}

/// Standard normal cumulative distribution function $\Phi(x)$.
#[inline]
pub fn norm_cdf(x: f64) -> f64 {
    0.5 * erfc_approx(-x / SQRT_2)
}

/// Standard normal inverse CDF $\Phi^{-1}(p)$ using Acklam's rational approximation.
#[inline]
pub fn norm_ppf(p: f64) -> f64 {
    if p <= 0.0 {
        return f64::NEG_INFINITY;
    }
    if p >= 1.0 {
        return f64::INFINITY;
    }

    const A: [f64; 6] = [
        -3.969_683_028_665_376e1,
        2.209_460_984_245_205e2,
        -2.759_285_104_469_687e2,
        1.383_577_518_672_69e2,
        -3.066_479_806_614_716e1,
        2.506_628_277_459_239e0,
    ];
    const B: [f64; 5] = [
        -5.447_609_879_822_406e1,
        1.615_858_368_580_409e2,
        -1.556_989_798_598_866e2,
        6.680_131_188_771_972e1,
        -1.328_068_155_288_572e1,
    ];
    const C: [f64; 6] = [
        -7.784_894_002_430_293e-3,
        -3.223_964_580_411_365e-1,
        -2.400_758_277_161_838e0,
        -2.549_732_539_343_734e0,
        4.374_664_141_464_968e0,
        2.938_163_982_698_783e0,
    ];
    const D: [f64; 4] = [
        7.784_695_709_041_462e-3,
        3.224_671_290_700_398e-1,
        2.445_134_137_142_996e0,
        3.754_408_661_907_416e0,
    ];

    const P_LOW: f64 = 0.02425;
    const P_HIGH: f64 = 1.0 - P_LOW;

    if p < P_LOW {
        let q = (-2.0 * p.ln()).sqrt();
        (((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    } else if p <= P_HIGH {
        let q = p - 0.5;
        let r = q * q;
        (((((A[0] * r + A[1]) * r + A[2]) * r + A[3]) * r + A[4]) * r + A[5]) * q
            / (((((B[0] * r + B[1]) * r + B[2]) * r + B[3]) * r + B[4]) * r + 1.0)
    } else {
        let q = (-2.0 * (1.0 - p).ln()).sqrt();
        -(((((C[0] * q + C[1]) * q + C[2]) * q + C[3]) * q + C[4]) * q + C[5])
            / ((((D[0] * q + D[1]) * q + D[2]) * q + D[3]) * q + 1.0)
    }
}

/// Summary statistics for a return series: `(mean, std_dev, skewness, pearson_kurtosis, sr)`.
fn return_moments(returns: &[f64]) -> Result<(f64, f64, f64, f64, f64), BacktestError> {
    if returns.len() < 3 {
        return Err(BacktestError::InvalidInput(
            "at least 3 return observations required".into(),
        ));
    }
    let n = returns.len() as f64;
    let mean = returns.iter().sum::<f64>() / n;
    let mut m2 = 0.0;
    let mut m3 = 0.0;
    let mut m4 = 0.0;
    for &r in returns {
        if !r.is_finite() {
            return Err(BacktestError::InvalidInput("returns must be finite".into()));
        }
        let d = r - mean;
        let d2 = d * d;
        m2 += d2;
        m3 += d2 * d;
        m4 += d2 * d2;
    }
    let var = m2 / (n - 1.0);
    let std_dev = var.sqrt();
    if std_dev <= 1e-15 {
        return Err(BacktestError::InvalidInput(
            "return series has near-zero variance".into(),
        ));
    }
    let sigma = (m2 / n).sqrt();
    let skew = (m3 / n) / sigma.powi(3);
    let kurtosis = (m4 / n) / sigma.powi(4);
    let sr = mean / std_dev;
    Ok((mean, std_dev, skew, kurtosis, sr))
}

/// Result of [`probabilistic_sharpe_ratio`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PsrResult {
    pub observed_sr: f64,
    pub benchmark_sr: f64,
    pub psr: f64,
    pub skewness: f64,
    pub kurtosis: f64,
    pub n_observations: usize,
}

/// Computes Probabilistic Sharpe Ratio (PSR) directly from pre-computed moments.
///
/// `kurtosis` is Pearson kurtosis (`3.0` for a normal distribution).
pub fn probabilistic_sharpe_from_stats(
    sr: f64,
    n: usize,
    skew: f64,
    kurtosis: f64,
    benchmark_sr: f64,
) -> Result<f64, BacktestError> {
    if n < 2 {
        return Err(BacktestError::InvalidInput(
            "n_observations must be >= 2".into(),
        ));
    }
    let denom_sq = 1.0 - skew * sr + ((kurtosis - 1.0) / 4.0) * sr * sr;
    if !denom_sq.is_finite() || denom_sq <= 1e-15 {
        return Err(BacktestError::InvalidInput(
            "non-positive PSR variance denominator".into(),
        ));
    }
    let z = (sr - benchmark_sr) * ((n - 1) as f64).sqrt() / denom_sq.sqrt();
    Ok(norm_cdf(z))
}

/// Computes Probabilistic Sharpe Ratio (Bailey & López de Prado, 2012) from per-bar returns.
///
/// `benchmark_sr` is the per-bar benchmark Sharpe ratio threshold (e.g. `0.0`).
pub fn probabilistic_sharpe_ratio(
    returns: &[f64],
    benchmark_sr: f64,
) -> Result<PsrResult, BacktestError> {
    let (_, _, skew, kurtosis, sr) = return_moments(returns)?;
    let psr = probabilistic_sharpe_from_stats(sr, returns.len(), skew, kurtosis, benchmark_sr)?;
    Ok(PsrResult {
        observed_sr: sr,
        benchmark_sr,
        psr,
        skewness: skew,
        kurtosis,
        n_observations: returns.len(),
    })
}

/// Result of [`deflated_sharpe_ratio`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DsrResult {
    pub observed_sr: f64,
    pub sr_threshold: f64,
    pub dsr: f64,
    pub skewness: f64,
    pub kurtosis: f64,
    pub n_observations: usize,
    pub n_trials: usize,
}

/// Computes Deflated Sharpe Ratio (Bailey & López de Prado, 2014) adjusting for multiple testing.
///
/// - `returns`: per-bar returns of the selected strategy.
/// - `n_trials`: number of independent strategy/parameter trials tested (`>= 1`).
/// - `sr_variance`: cross-trial variance of per-bar Sharpe ratios (`>= 0.0`).
pub fn deflated_sharpe_ratio(
    returns: &[f64],
    n_trials: usize,
    sr_variance: f64,
) -> Result<DsrResult, BacktestError> {
    if n_trials == 0 {
        return Err(BacktestError::InvalidInput("n_trials must be >= 1".into()));
    }
    if !sr_variance.is_finite() || sr_variance < 0.0 {
        return Err(BacktestError::InvalidInput(
            "sr_variance must be >= 0 and finite".into(),
        ));
    }
    let (_, _, skew, kurtosis, sr) = return_moments(returns)?;
    let sr_threshold = if n_trials == 1 || sr_variance == 0.0 {
        0.0
    } else {
        let n_f = n_trials as f64;
        let z1 = norm_ppf(1.0 - 1.0 / n_f);
        let z2 = norm_ppf(1.0 - 1.0 / (n_f * std::f64::consts::E));
        sr_variance.sqrt() * ((1.0 - EULER_GAMMA) * z1 + EULER_GAMMA * z2)
    };
    let dsr = probabilistic_sharpe_from_stats(sr, returns.len(), skew, kurtosis, sr_threshold)?;
    Ok(DsrResult {
        observed_sr: sr,
        sr_threshold,
        dsr,
        skewness: skew,
        kurtosis,
        n_observations: returns.len(),
        n_trials,
    })
}

/// Result of [`probability_of_backtest_overfitting`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PboResult {
    /// Fraction of CSCV splits where the IS winner ranked below the OOS median (`logit < 0`).
    pub pbo: f64,
    pub n_splits: usize,
    pub n_blocks: usize,
    pub n_trials: usize,
    pub mean_logit: f64,
    pub mean_oos_sr_of_is_winner: f64,
    pub logits: Vec<f64>,
}

fn generate_combinations(n: usize, k: usize) -> Vec<Vec<usize>> {
    fn backtrack(
        start: usize,
        n: usize,
        k: usize,
        cur: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        if cur.len() == k {
            out.push(cur.clone());
            return;
        }
        let needed = k - cur.len();
        for i in start..=(n - needed) {
            cur.push(i);
            backtrack(i + 1, n, k, cur, out);
            cur.pop();
        }
    }
    let mut out = Vec::new();
    let mut cur = Vec::with_capacity(k);
    backtrack(0, n, k, &mut cur, &mut out);
    out
}

#[inline]
fn slice_sharpe(vals: &[f64]) -> f64 {
    if vals.len() < 2 {
        return 0.0;
    }
    let n = vals.len() as f64;
    let mean = vals.iter().sum::<f64>() / n;
    let var = vals.iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1.0);
    let sd = var.sqrt();
    if sd > 1e-15 { mean / sd } else { 0.0 }
}

/// Computes Probability of Backtest Overfitting (PBO) via Combinatorially Symmetric Cross-Validation
/// (Bailey, Borwein, López de Prado & Zhu, 2014).
///
/// - `trial_returns`: `N` strategy return series, each of identical length `T`.
/// - `n_blocks`: even number of contiguous time blocks (`4 <= n_blocks <= 16`).
pub fn probability_of_backtest_overfitting(
    trial_returns: &[Vec<f64>],
    n_blocks: usize,
) -> Result<PboResult, BacktestError> {
    let n_trials = trial_returns.len();
    if n_trials < 2 {
        return Err(BacktestError::InvalidInput(
            "PBO requires at least 2 strategy trials".into(),
        ));
    }
    if !(4..=16).contains(&n_blocks) || !n_blocks.is_multiple_of(2) {
        return Err(BacktestError::InvalidInput(
            "n_blocks must be an even integer in [4, 16]".into(),
        ));
    }
    let t_len = trial_returns[0].len();
    if t_len < n_blocks * 2 {
        return Err(BacktestError::InvalidInput(format!(
            "need at least {} observations for {n_blocks} blocks, got {t_len}",
            n_blocks * 2
        )));
    }
    for (idx, tr) in trial_returns.iter().enumerate() {
        if tr.len() != t_len {
            return Err(BacktestError::InvalidInput(format!(
                "trial {idx} length {} != expected {t_len}",
                tr.len()
            )));
        }
        if tr.iter().any(|v| !v.is_finite()) {
            return Err(BacktestError::InvalidInput(format!(
                "trial {idx} contains non-finite return"
            )));
        }
    }

    // Partition into n_blocks contiguous slices
    let block_size = t_len / n_blocks;
    let blocks: Vec<(usize, usize)> = (0..n_blocks)
        .map(|b| {
            let start = b * block_size;
            let end = if b + 1 == n_blocks {
                t_len
            } else {
                start + block_size
            };
            (start, end)
        })
        .collect();

    let half = n_blocks / 2;
    let combos = generate_combinations(n_blocks, half);

    let split_outcomes: Vec<(f64, f64)> = combos
        .par_iter()
        .map(|is_blocks| {
            let mut is_flag = vec![false; n_blocks];
            for &b in is_blocks {
                is_flag[b] = true;
            }

            let mut is_srs = Vec::with_capacity(n_trials);
            let mut oos_srs = Vec::with_capacity(n_trials);

            let mut is_buf = Vec::with_capacity(t_len / 2 + n_blocks);
            let mut oos_buf = Vec::with_capacity(t_len / 2 + n_blocks);

            for tr in trial_returns {
                is_buf.clear();
                oos_buf.clear();
                for (b, &(start, end)) in blocks.iter().enumerate() {
                    if is_flag[b] {
                        is_buf.extend_from_slice(&tr[start..end]);
                    } else {
                        oos_buf.extend_from_slice(&tr[start..end]);
                    }
                }
                is_srs.push(slice_sharpe(&is_buf));
                oos_srs.push(slice_sharpe(&oos_buf));
            }

            let mut best_is_idx = 0usize;
            let mut best_is_sr = f64::NEG_INFINITY;
            for (i, &sr) in is_srs.iter().enumerate() {
                if sr > best_is_sr {
                    best_is_sr = sr;
                    best_is_idx = i;
                }
            }

            let winner_oos_sr = oos_srs[best_is_idx];
            // Relative rank in (0, 1): count how many OOS Sharpes are <= winner (mid-rank on ties)
            let mut less = 0usize;
            let mut equal = 0usize;
            for &sr in &oos_srs {
                if sr < winner_oos_sr {
                    less += 1;
                } else if (sr - winner_oos_sr).abs() <= 1e-15 {
                    equal += 1;
                }
            }
            let rank = less as f64 + 0.5 * (equal as f64 + 1.0);
            let omega = (rank / (n_trials as f64 + 1.0)).clamp(1e-6, 1.0 - 1e-6);
            let logit = (omega / (1.0 - omega)).ln();
            (logit, winner_oos_sr)
        })
        .collect();

    let n_splits = split_outcomes.len();
    let logits: Vec<f64> = split_outcomes.iter().map(|&(l, _)| l).collect();
    let overfit_count = logits.iter().filter(|&&l| l < 0.0).count();
    let mean_logit = logits.iter().sum::<f64>() / n_splits as f64;
    let mean_oos_sr = split_outcomes.iter().map(|&(_, sr)| sr).sum::<f64>() / n_splits as f64;

    Ok(PboResult {
        pbo: overfit_count as f64 / n_splits as f64,
        n_splits,
        n_blocks,
        n_trials,
        mean_logit,
        mean_oos_sr_of_is_winner: mean_oos_sr,
        logits,
    })
}

/// Single fold produced by [`purged_kfold_splits`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PurgedFold {
    pub fold_id: usize,
    pub train_indices: Vec<usize>,
    pub test_indices: Vec<usize>,
    pub purged_count: usize,
    pub embargoed_count: usize,
}

/// Generates Purged and Embargoed K-Fold CV splits (López de Prado, 2018).
///
/// - `sample_spans`: `[entry_idx, exit_idx]` inclusive bar spans for each sample `0..N`.
/// - `n_splits`: number of folds `K >= 2`.
/// - `embargo_pct`: fraction of `N` in `[0.0, 0.5)` embargoed immediately after each test fold.
pub fn purged_kfold_splits(
    sample_spans: &[(usize, usize)],
    n_splits: usize,
    embargo_pct: f64,
) -> Result<Vec<PurgedFold>, BacktestError> {
    let n = sample_spans.len();
    if n_splits < 2 {
        return Err(BacktestError::InvalidInput("n_splits must be >= 2".into()));
    }
    if n < n_splits {
        return Err(BacktestError::InvalidInput(format!(
            "n_samples ({n}) must be >= n_splits ({n_splits})"
        )));
    }
    if !embargo_pct.is_finite() || !(0.0..0.5).contains(&embargo_pct) {
        return Err(BacktestError::InvalidInput(
            "embargo_pct must be in [0.0, 0.5)".into(),
        ));
    }
    for (i, &(t0, t1)) in sample_spans.iter().enumerate() {
        if t1 < t0 {
            return Err(BacktestError::InvalidInput(format!(
                "sample {i} span end ({t1}) < start ({t0})"
            )));
        }
    }

    let embargo_bars = (n as f64 * embargo_pct).ceil() as usize;
    let base = n / n_splits;
    let rem = n % n_splits;

    let mut folds = Vec::with_capacity(n_splits);
    let mut cursor = 0usize;

    for fold_id in 0..n_splits {
        let len = base + usize::from(fold_id < rem);
        let test_start = cursor;
        let test_end = cursor + len;
        cursor = test_end;

        let test_indices: Vec<usize> = (test_start..test_end).collect();
        let test_t0_min = sample_spans[test_start..test_end]
            .iter()
            .map(|&(t0, _)| t0)
            .min()
            .unwrap_or(0);
        let test_t1_max = sample_spans[test_start..test_end]
            .iter()
            .map(|&(_, t1)| t1)
            .max()
            .unwrap_or(0);

        let embargo_end = (test_end + embargo_bars).min(n);

        let mut train_indices = Vec::with_capacity(n - len);
        let mut purged_count = 0usize;
        let mut embargoed_count = 0usize;

        for (i, &(t0, t1)) in sample_spans.iter().enumerate() {
            if i >= test_start && i < test_end {
                continue;
            }
            if i >= test_end && i < embargo_end {
                embargoed_count += 1;
                continue;
            }
            // Purge if label span [t0, t1] overlaps test label span [test_t0_min, test_t1_max]
            if t0 <= test_t1_max && t1 >= test_t0_min {
                purged_count += 1;
                continue;
            }
            train_indices.push(i);
        }

        folds.push(PurgedFold {
            fold_id,
            train_indices,
            test_indices,
            purged_count,
            embargoed_count,
        });
    }

    Ok(folds)
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn test_norm_cdf_and_ppf_roundtrip() {
        for &z in &[-2.5, -1.0, 0.0, 1.0, 1.96, 3.0] {
            let p = norm_cdf(z);
            let z_back = norm_ppf(p);
            assert_relative_eq!(z_back, z, epsilon = 1e-4);
        }
    }

    #[test]
    fn test_psr_and_dsr_monotonicity() {
        // Positive mean returns -> PSR > 0.5, and higher n_trials lowers DSR
        let rets: Vec<f64> = (0..120)
            .map(|i| 0.002 + if i % 2 == 0 { 0.005 } else { -0.004 })
            .collect();
        let psr = probabilistic_sharpe_ratio(&rets, 0.0).unwrap();
        assert!(psr.psr > 0.8);

        let dsr_1 = deflated_sharpe_ratio(&rets, 1, 0.01).unwrap();
        let dsr_50 = deflated_sharpe_ratio(&rets, 50, 0.01).unwrap();
        assert!(dsr_50.sr_threshold > dsr_1.sr_threshold);
        assert!(dsr_50.dsr < dsr_1.dsr);
    }

    #[test]
    fn test_pbo_distinguishes_true_edge_from_noise() {
        // Trial 0 has a genuine consistent edge; Trials 1..4 are zero-mean alternating noise
        let t = 120usize;
        let true_edge: Vec<f64> = (0..t)
            .map(|i| 0.005 + if i % 2 == 0 { 0.002 } else { -0.001 })
            .collect();
        let noise_a: Vec<f64> = (0..t)
            .map(|i| if i % 2 == 0 { 0.01 } else { -0.01 })
            .collect();
        let noise_b: Vec<f64> = (0..t)
            .map(|i| if i % 3 == 0 { 0.015 } else { -0.0075 })
            .collect();
        let res = probability_of_backtest_overfitting(&[true_edge, noise_a, noise_b], 6).unwrap();
        assert_eq!(res.n_splits, 20);
        assert!(
            res.pbo <= 0.1,
            "expected low PBO for true edge, got {}",
            res.pbo
        );
    }

    #[test]
    fn test_purged_kfold_removes_overlapping_and_embargoed_samples() {
        // 10 samples, each spanning 2 bars: (i, i+2)
        let spans: Vec<(usize, usize)> = (0..10).map(|i| (i, i + 2)).collect();
        let folds = purged_kfold_splits(&spans, 5, 0.1).unwrap();
        assert_eq!(folds.len(), 5);
        // Fold 0 tests [0, 1] with span [0, 3]. Sample 2 starts at 2 (<=3, purged) & embargoed (test_end=2, embargo=1 -> idx 2).
        assert!(!folds[0].train_indices.contains(&2));
        assert!(folds[0].purged_count + folds[0].embargoed_count >= 1);
    }
}
