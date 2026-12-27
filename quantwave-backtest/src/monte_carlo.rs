//! Trade PnL bootstrap Monte Carlo.
//!
//! Clean-room resampling of closed-trade `pnl_net` values (RaptorBT MC concepts;
//! v1 uses trade bootstrap rather than GBM forward paths).

use crate::{BacktestError, BacktestResult};
use rand::SeedableRng;
use rand::prelude::*;
use rand::rngs::StdRng;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};

/// Bootstrap simulation settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonteCarloConfig {
    pub n_simulations: usize,
    pub seed: u64,
}

impl Default for MonteCarloConfig {
    fn default() -> Self {
        Self {
            n_simulations: 1_000,
            seed: 42,
        }
    }
}

/// Summary of bootstrap terminal equity distribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonteCarloSummary {
    pub mean_final_equity: f64,
    pub p5_final_equity: f64,
    pub p50_final_equity: f64,
    pub p95_final_equity: f64,
    pub probability_of_loss: f64,
    pub n_simulations: usize,
    pub n_trades_sampled: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct MonteCarloReturnConfig {
    pub n_simulations: usize,
    pub seed: u64,
    pub n_bars_forward: usize,
}

impl Default for MonteCarloReturnConfig {
    fn default() -> Self {
        Self {
            n_simulations: 1_000,
            seed: 42,
            n_bars_forward: 252,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonteCarloPathSummary {
    pub var_95: f64,
    pub cvar_95: f64,
    pub p5_terminal_equity: f64,
    pub p50_terminal_equity: f64,
    pub p95_terminal_equity: f64,
    pub probability_of_loss: f64,
}

/// Derive a deterministic, independent per-simulation seed via SplitMix64
/// mixing so results are identical across any Rayon thread-pool size.
#[inline]
fn simulation_seed(base_seed: u64, sim_idx: usize) -> u64 {
    let mut z = base_seed.wrapping_add((sim_idx as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Bootstrap closed-trade PnLs with replacement; return terminal equity stats.
pub fn monte_carlo_trade_bootstrap(
    result: &BacktestResult,
    initial_cash: f64,
    config: &MonteCarloConfig,
) -> Result<MonteCarloSummary, BacktestError> {
    if config.n_simulations == 0 {
        return Err(BacktestError::InvalidInput(
            "n_simulations must be > 0".into(),
        ));
    }

    let pnls = extract_trade_pnls(result);
    if pnls.is_empty() {
        return Ok(MonteCarloSummary {
            mean_final_equity: initial_cash,
            p5_final_equity: initial_cash,
            p50_final_equity: initial_cash,
            p95_final_equity: initial_cash,
            probability_of_loss: 0.0,
            n_simulations: config.n_simulations,
            n_trades_sampled: 0,
        });
    }

    let n_trades = pnls.len();
    let mut finals: Vec<f64> = (0..config.n_simulations)
        .into_par_iter()
        .map(|sim_idx| {
            let mut rng = StdRng::seed_from_u64(simulation_seed(config.seed, sim_idx));
            let mut equity = initial_cash;
            for _ in 0..n_trades {
                let idx = rng.random_range(0..n_trades);
                equity += pnls[idx];
            }
            equity
        })
        .collect();

    finals.par_sort_unstable_by(f64::total_cmp);
    let n = finals.len();
    let mean = finals.iter().sum::<f64>() / n as f64;
    let p5 = percentile(&finals, 0.05);
    let p50 = percentile(&finals, 0.50);
    let p95 = percentile(&finals, 0.95);
    let prob_loss = finals.iter().filter(|&&e| e < initial_cash).count() as f64 / n as f64;

    Ok(MonteCarloSummary {
        mean_final_equity: mean,
        p5_final_equity: p5,
        p50_final_equity: p50,
        p95_final_equity: p95,
        probability_of_loss: prob_loss,
        n_simulations: config.n_simulations,
        n_trades_sampled: n_trades,
    })
}

pub fn monte_carlo_return_paths(
    result: &BacktestResult,
    config: &MonteCarloReturnConfig,
) -> Result<MonteCarloPathSummary, BacktestError> {
    if config.n_simulations == 0 || config.n_bars_forward == 0 {
        return Err(BacktestError::InvalidInput(
            "n_simulations and n_bars_forward must be > 0".into(),
        ));
    }

    let returns = extract_bar_returns(result);
    let initial_cash = *result.stats.get("initial_cash").unwrap_or(&100_000.0);

    if returns.is_empty() {
        return Ok(MonteCarloPathSummary {
            var_95: 0.0,
            cvar_95: 0.0,
            p5_terminal_equity: initial_cash,
            p50_terminal_equity: initial_cash,
            p95_terminal_equity: initial_cash,
            probability_of_loss: 0.0,
        });
    }

    let mut finals: Vec<f64> = (0..config.n_simulations)
        .into_par_iter()
        .map(|sim_idx| {
            let mut rng = StdRng::seed_from_u64(simulation_seed(config.seed, sim_idx));
            let mut equity = initial_cash;
            for _ in 0..config.n_bars_forward {
                let idx = rng.random_range(0..returns.len());
                // simple fractional returns: E_t = E_{t-1} * (1 + r)
                equity *= 1.0 + returns[idx];
            }
            equity
        })
        .collect();

    finals.par_sort_unstable_by(f64::total_cmp);
    let n = finals.len();

    let p5 = percentile(&finals, 0.05);
    let p50 = percentile(&finals, 0.50);
    let p95 = percentile(&finals, 0.95);
    let prob_loss = finals.iter().filter(|&&e| e < initial_cash).count() as f64 / n as f64;

    let mut pnls: Vec<f64> = finals.iter().map(|&e| e - initial_cash).collect();
    pnls.par_sort_unstable_by(f64::total_cmp);

    let var_95 = percentile(&pnls, 0.05);

    let (tail_sum, tail_len) = pnls
        .iter()
        .filter(|&&pnl| pnl <= var_95)
        .fold((0.0_f64, 0usize), |(s, c), &pnl| (s + pnl, c + 1));
    let cvar_95 = if tail_len == 0 {
        var_95
    } else {
        tail_sum / tail_len as f64
    };

    Ok(MonteCarloPathSummary {
        var_95,
        cvar_95,
        p5_terminal_equity: p5,
        p50_terminal_equity: p50,
        p95_terminal_equity: p95,
        probability_of_loss: prob_loss,
    })
}

/// Drawdown anchor rule set for prop-firm challenge simulations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PropFirmRuleSet {
    Static,
    Trailing,
}

/// Configuration for block-bootstrap prop-firm challenge simulation.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PropFirmConfig {
    pub rule_set: PropFirmRuleSet,
    pub initial_balance: f64,
    pub profit_target_pct: f64,
    pub max_drawdown_pct: f64,
    pub max_daily_loss_pct: f64,
    pub n_simulations: usize,
    pub block_size: usize,
    pub seed: u64,
    pub trailing_lock_at_breakeven: bool,
    pub min_winning_days: usize,
    pub max_single_day_profit_share: Option<f64>,
}

/// Aggregated outcomes from parallel block-bootstrap prop-firm challenge paths.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropFirmOutcome {
    pub n_simulations: usize,
    pub n_pass: usize,
    pub n_max_drawdown: usize,
    pub n_daily_loss: usize,
    pub n_ran_out: usize,
    pub trades_to_outcome_p5: f64,
    pub trades_to_outcome_median: f64,
    pub trades_to_outcome_p95: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PathStatus {
    Pass,
    MaxDrawdown,
    DailyLoss,
    RanOut,
}

#[inline]
fn simulate_prop_firm_path(
    pnls: &[f64],
    exit_days: &[Option<i64>],
    config: &PropFirmConfig,
    sim_idx: usize,
) -> (PathStatus, usize) {
    let n_trades = pnls.len();
    let bs = config.block_size.clamp(1, n_trades);
    let mut rng = StdRng::seed_from_u64(simulation_seed(config.seed, sim_idx));

    let mut equity = config.initial_balance;
    let mut peak_equity = config.initial_balance;
    let target = config.initial_balance * (1.0 + config.profit_target_pct);
    let daily_loss_limit = config.initial_balance * config.max_daily_loss_pct;
    let static_floor = config.initial_balance * (1.0 - config.max_drawdown_pct);
    let mut day_pnl: std::collections::HashMap<i64, f64> = std::collections::HashMap::new();

    let mut taken = 0usize;
    while taken < n_trades {
        let start = rng.random_range(0..n_trades);
        for offset in 0..bs {
            if taken >= n_trades {
                break;
            }
            taken += 1;
            let idx = (start + offset) % n_trades;
            let pnl = pnls[idx];
            equity += pnl;
            if equity > peak_equity {
                peak_equity = equity;
            }

            let floor = match config.rule_set {
                PropFirmRuleSet::Trailing => {
                    let trailing_floor = peak_equity * (1.0 - config.max_drawdown_pct);
                    if config.trailing_lock_at_breakeven {
                        config.initial_balance.min(trailing_floor)
                    } else {
                        trailing_floor
                    }
                }
                PropFirmRuleSet::Static => static_floor,
            };

            let day_total = if let Some(day) = exit_days[idx] {
                let entry = day_pnl.entry(day).or_insert(0.0);
                *entry += pnl;
                *entry
            } else {
                0.0
            };

            if equity <= floor {
                return (PathStatus::MaxDrawdown, taken);
            }
            if day_total <= -daily_loss_limit {
                return (PathStatus::DailyLoss, taken);
            }
            if equity >= target {
                if config.min_winning_days > 0 {
                    let winning_days = day_pnl.values().filter(|&&v| v > 0.0).count();
                    if winning_days < config.min_winning_days {
                        continue;
                    }
                }
                if let Some(max_share) = config.max_single_day_profit_share {
                    let total_profit = equity - config.initial_balance;
                    let max_day_profit = day_pnl
                        .values()
                        .copied()
                        .filter(|&v| v > 0.0)
                        .fold(0.0_f64, f64::max);
                    if total_profit <= 0.0 || (max_day_profit / total_profit) > max_share {
                        continue;
                    }
                }
                return (PathStatus::Pass, taken);
            }
        }
    }

    (PathStatus::RanOut, n_trades)
}

/// Parallel block-bootstrap prop-firm challenge Monte Carlo simulation.
pub fn simulate_prop_firm_paths(
    pnls: &[f64],
    exit_days: &[Option<i64>],
    config: &PropFirmConfig,
) -> Result<PropFirmOutcome, BacktestError> {
    if pnls.len() != exit_days.len() {
        return Err(BacktestError::InvalidInput(format!(
            "pnls len {} != exit_days len {}",
            pnls.len(),
            exit_days.len()
        )));
    }
    if config.n_simulations == 0 {
        return Err(BacktestError::InvalidInput(
            "n_simulations must be > 0".into(),
        ));
    }
    if pnls.is_empty() {
        return Err(BacktestError::InvalidInput("pnls must not be empty".into()));
    }
    if let Some(max_share) = config.max_single_day_profit_share
        && !(0.0 < max_share && max_share <= 1.0)
    {
        return Err(BacktestError::InvalidInput(
            "max_single_day_profit_share must be in (0, 1]".into(),
        ));
    }

    let results: Vec<(PathStatus, usize)> = (0..config.n_simulations)
        .into_par_iter()
        .map(|sim_idx| simulate_prop_firm_path(pnls, exit_days, config, sim_idx))
        .collect();

    let mut n_pass = 0usize;
    let mut n_max_drawdown = 0usize;
    let mut n_daily_loss = 0usize;
    let mut n_ran_out = 0usize;
    let mut trade_counts = Vec::with_capacity(results.len());

    for (status, taken) in results {
        match status {
            PathStatus::Pass => n_pass += 1,
            PathStatus::MaxDrawdown => n_max_drawdown += 1,
            PathStatus::DailyLoss => n_daily_loss += 1,
            PathStatus::RanOut => n_ran_out += 1,
        }
        trade_counts.push(taken);
    }

    trade_counts.par_sort_unstable();
    let n = trade_counts.len();
    let p5_idx = ((n - 1) as f64 * 0.05).round() as usize;
    let p95_idx = ((n - 1) as f64 * 0.95).round() as usize;
    let median = if n % 2 == 1 {
        trade_counts[n / 2] as f64
    } else {
        (trade_counts[n / 2 - 1] + trade_counts[n / 2]) as f64 / 2.0
    };

    Ok(PropFirmOutcome {
        n_simulations: config.n_simulations,
        n_pass,
        n_max_drawdown,
        n_daily_loss,
        n_ran_out,
        trades_to_outcome_p5: trade_counts[p5_idx] as f64,
        trades_to_outcome_median: median,
        trades_to_outcome_p95: trade_counts[p95_idx] as f64,
    })
}

fn extract_bar_returns(result: &BacktestResult) -> Vec<f64> {
    let Ok(col) = result.equity_curve.column("equity") else {
        return Vec::new();
    };
    let Ok(ca) = col.f64() else {
        return Vec::new();
    };
    let eq: Vec<f64> = ca.into_iter().map(|v| v.unwrap_or(0.0)).collect();
    if eq.len() < 2 {
        return Vec::new();
    }
    let mut rets = Vec::with_capacity(eq.len() - 1);
    for i in 1..eq.len() {
        let prev = eq[i - 1];
        if prev != 0.0 {
            rets.push((eq[i] - prev) / prev);
        } else {
            rets.push(0.0);
        }
    }
    rets
}

fn extract_trade_pnls(result: &BacktestResult) -> Vec<f64> {
    let Ok(col) = result.trades.column("pnl_net") else {
        return Vec::new();
    };
    let Ok(ca) = col.f64() else {
        return Vec::new();
    };
    ca.into_iter().map(|v| v.unwrap_or(0.0)).collect()
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use polars::prelude::*;

    fn result_with_pnls(pnls: &[f64], initial: f64) -> BacktestResult {
        let trades = DataFrame::new(vec![Column::new("pnl_net".into(), pnls.to_vec())]).unwrap();
        let equity = DataFrame::new(vec![
            Column::new("ts".into(), vec![1i64, 2]),
            Column::new(
                "equity".into(),
                vec![initial, initial + pnls.iter().sum::<f64>()],
            ),
            Column::new("cash".into(), vec![initial, initial]),
            Column::new("position".into(), vec![0.0, 0.0]),
            Column::new("close".into(), vec![100.0, 100.0]),
        ])
        .unwrap();
        BacktestResult {
            trades,
            equity_curve: equity,
            blocked_orders: crate::empty_blocked_orders_df(),
            stats: std::collections::HashMap::from([
                ("initial_cash".to_string(), initial),
                (
                    "final_equity".to_string(),
                    initial + pnls.iter().sum::<f64>(),
                ),
            ]),
        }
    }

    #[test]
    fn test_monte_carlo_deterministic_with_seed() {
        let result = result_with_pnls(&[100.0, -50.0, 25.0], 100_000.0);
        let cfg = MonteCarloConfig {
            n_simulations: 500,
            seed: 99,
        };
        let a = monte_carlo_trade_bootstrap(&result, 100_000.0, &cfg).unwrap();
        let b = monte_carlo_trade_bootstrap(&result, 100_000.0, &cfg).unwrap();
        assert_eq!(a, b);
        assert_eq!(a.n_trades_sampled, 3);
    }

    #[test]
    fn test_monte_carlo_zero_trades_flat() {
        let result = result_with_pnls(&[], 100_000.0);
        let summary =
            monte_carlo_trade_bootstrap(&result, 100_000.0, &MonteCarloConfig::default()).unwrap();
        assert_eq!(summary.mean_final_equity, 100_000.0);
        assert_eq!(summary.probability_of_loss, 0.0);
    }

    #[test]
    fn test_monte_carlo_all_negative_trades_high_prob_loss() {
        let result = result_with_pnls(&[-10.0, -10.0, -10.0, -10.0], 100_000.0);
        let summary = monte_carlo_trade_bootstrap(
            &result,
            100_000.0,
            &MonteCarloConfig {
                n_simulations: 200,
                seed: 1,
            },
        )
        .unwrap();
        assert_eq!(summary.probability_of_loss, 1.0);
        assert!(summary.mean_final_equity < 100_000.0);
    }

    fn result_with_equity(eqs: &[f64]) -> BacktestResult {
        let equity = DataFrame::new(vec![Column::new("equity".into(), eqs.to_vec())]).unwrap();
        BacktestResult {
            trades: DataFrame::empty(),
            equity_curve: equity,
            blocked_orders: crate::empty_blocked_orders_df(),
            stats: std::collections::HashMap::from([(
                "initial_cash".to_string(),
                eqs.first().copied().unwrap_or(100_000.0),
            )]),
        }
    }

    #[test]
    fn test_mc_returns_deterministic_seed() {
        let result = result_with_equity(&[100.0, 105.0, 95.0, 100.0]); // some volatile returns
        let cfg = MonteCarloReturnConfig {
            n_simulations: 100,
            seed: 42,
            n_bars_forward: 50,
        };
        let a = monte_carlo_return_paths(&result, &cfg).unwrap();
        let b = monte_carlo_return_paths(&result, &cfg).unwrap();
        assert_eq!(a.var_95, b.var_95);
        assert_eq!(a.cvar_95, b.cvar_95);
    }

    #[test]
    fn test_mc_var_cvar_ordering() {
        let result = result_with_equity(&[100.0, 95.0, 90.0, 85.0]); // all negative
        let cfg = MonteCarloReturnConfig {
            n_simulations: 1000,
            seed: 123,
            n_bars_forward: 10,
        };
        let summary = monte_carlo_return_paths(&result, &cfg).unwrap();
        // CVaR averages the worst 5%, so it should be <= VaR (more negative)
        assert!(summary.cvar_95 <= summary.var_95);
    }

    #[test]
    fn test_mc_zero_vol_flat_paths() {
        let result = result_with_equity(&[100.0, 100.0, 100.0, 100.0]); // zero vol
        let cfg = MonteCarloReturnConfig {
            n_simulations: 100,
            seed: 1,
            n_bars_forward: 20,
        };
        let summary = monte_carlo_return_paths(&result, &cfg).unwrap();
        assert_eq!(summary.p5_terminal_equity, 100.0);
        assert_eq!(summary.p50_terminal_equity, 100.0);
        assert_eq!(summary.p95_terminal_equity, 100.0);
        assert_eq!(summary.probability_of_loss, 0.0);
        assert_eq!(summary.var_95, 0.0);
        assert_eq!(summary.cvar_95, 0.0);
    }

    #[test]
    fn test_mc_integration_after_backtest_with_report() {
        use crate::{BacktestConfig, BacktestEngine};
        let mut cfg = BacktestConfig::default();
        cfg.cost_model.initial_cash = 100_000.0;
        let engine = BacktestEngine::new(cfg);

        let df = DataFrame::new(vec![
            Column::new("timestamp".into(), vec![1i64, 2, 3]),
            Column::new("close".into(), vec![100.0, 105.0, 110.0]),
            Column::new("signal".into(), vec![1.0, 1.0, 0.0]),
        ])
        .unwrap();

        let report = engine.backtest_with_report(df.lazy()).unwrap();
        let mc_cfg = MonteCarloReturnConfig {
            n_simulations: 10,
            seed: 0,
            n_bars_forward: 5,
        };
        let mc_summary = monte_carlo_return_paths(&report.result, &mc_cfg).unwrap();
        assert!(mc_summary.p50_terminal_equity > 0.0);
    }
}
