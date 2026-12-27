//! Integration tests for direction-aware blocked fills (circuit-locked bars).

use chrono::{DateTime, Utc};
use polars::prelude::*;
use quantwave_backtest::{
    BacktestConfig, BacktestEngine, BlockedEntryPolicy, CostModel, ExecutionDelay, ExecutionModel,
    PortfolioBar, PortfolioMode, SignalType, StopConfig, StrategySignal,
    run_shared_capital_streaming_simulation_with_locks, run_streaming_simulation_with_locks,
};
use quantwave_core::traits::Next;

fn ts(i: i64) -> DateTime<Utc> {
    DateTime::<Utc>::from_timestamp(1_700_000_000 + i * 86_400, 0).unwrap_or(DateTime::UNIX_EPOCH)
}

fn zero_cost_cfg(delay: ExecutionDelay) -> BacktestConfig {
    let cm = CostModel {
        commission_bps: 0.0,
        slippage_bps: 0.0,
        initial_cash: 100_000.0,
    };
    BacktestConfig {
        cost_model: cm.clone(),
        execution_model: ExecutionModel::Simple(cm),
        execution_delay: delay,
        ..Default::default()
    }
}

struct SeqGen {
    signals: Vec<f64>,
    idx: usize,
}

impl Next<&quantwave_backtest::Bar> for SeqGen {
    type Output = StrategySignal;

    fn next(&mut self, _bar: &quantwave_backtest::Bar) -> Self::Output {
        let s = self.signals.get(self.idx).copied().unwrap_or(0.0);
        self.idx += 1;
        StrategySignal {
            exposure: s,
            metadata: None,
        }
    }
}

struct PortfolioSeqGen {
    signals: Vec<f64>,
    idx: usize,
}

impl Next<&PortfolioBar> for PortfolioSeqGen {
    type Output = StrategySignal;

    fn next(&mut self, _bar: &PortfolioBar) -> Self::Output {
        let s = self.signals.get(self.idx).copied().unwrap_or(0.0);
        self.idx += 1;
        StrategySignal {
            exposure: s,
            metadata: None,
        }
    }
}

#[test]
fn locked_up_fill_bar_blocks_buy_retry_vs_cancel_and_checks_fill_bar() {
    // Bar 0 signals buy (1.0), fills on bar 1 (locked up: no_buy=true).
    // Bar 2 is unlocked (118.0). Signal stays 1.0 until bar 3, then 0.0 at bar 4.
    let closes = vec![100.0, 105.0, 118.0, 120.0, 121.0, 122.0];
    let signals = vec![1.0, 1.0, 1.0, 1.0, 0.0, 0.0];
    let no_buy = vec![false, true, false, false, false, false];
    let no_sell = vec![false; 6];
    let ts_i64: Vec<i64> = (0..6).map(|i| 1_700_000_000 + i * 86_400).collect();

    let df = DataFrame::new(vec![
        Column::new("timestamp".into(), ts_i64),
        Column::new("close".into(), closes.clone()),
        Column::new("signal".into(), signals.clone()),
        Column::new("no_buy".into(), no_buy.clone()),
        Column::new("no_sell".into(), no_sell.clone()),
    ])
    .unwrap();

    // Retry policy: bar 1 blocked -> enters on bar 2 at 118.0.
    let mut cfg = zero_cost_cfg(ExecutionDelay::NextBar);
    cfg.no_buy_col = Some("no_buy".into());
    cfg.no_sell_col = Some("no_sell".into());
    cfg.blocked_entry_policy = BlockedEntryPolicy::Retry;
    let res = BacktestEngine::new(cfg.clone())
        .run(df.clone().lazy())
        .unwrap();
    assert_eq!(res.trades.height(), 1);
    assert_eq!(
        res.trades
            .column("entry_price")
            .unwrap()
            .f64()
            .unwrap()
            .get(0),
        Some(118.0)
    );
    assert_eq!(res.blocked_orders.height(), 1);
    assert_eq!(
        res.blocked_orders
            .column("side")
            .unwrap()
            .str()
            .unwrap()
            .get(0),
        Some("buy")
    );
    assert_eq!(
        res.blocked_orders
            .column("reason")
            .unwrap()
            .str()
            .unwrap()
            .get(0),
        Some("no_buy_entry")
    );
    assert_eq!(res.stats.get("blocked_orders_count"), Some(&1.0));

    // Streaming parity with locks!
    let bars: Vec<_> = (0..6)
        .map(|i| quantwave_backtest::Bar {
            ts: ts(i as i64),
            close: closes[i],
            high: None,
            low: None,
        })
        .collect();
    let s_res = run_streaming_simulation_with_locks(
        &bars,
        SeqGen { signals, idx: 0 },
        cfg.clone(),
        Some(&no_buy),
        Some(&no_sell),
    )
    .unwrap();
    assert_eq!(s_res.trades.height(), res.trades.height());
    assert_eq!(
        s_res
            .trades
            .column("entry_price")
            .unwrap()
            .f64()
            .unwrap()
            .get(0),
        res.trades
            .column("entry_price")
            .unwrap()
            .f64()
            .unwrap()
            .get(0)
    );
    assert_eq!(s_res.blocked_orders.height(), res.blocked_orders.height());
    assert_eq!(
        s_res.stats.get("blocked_orders_count"),
        res.stats.get("blocked_orders_count")
    );

    // Cancel policy: bar 1 blocked -> suppressed until signal resets to 0 (no trade).
    cfg.blocked_entry_policy = BlockedEntryPolicy::Cancel;
    let res_cancel = BacktestEngine::new(cfg).run(df.lazy()).unwrap();
    assert_eq!(res_cancel.trades.height(), 0);
    assert_eq!(res_cancel.blocked_orders.height(), 1);
}

#[test]
fn locked_down_fill_bar_blocks_signal_exit_and_stop_exit_until_unlocked() {
    // Buy signal at bar 0 -> fills at bar 1 (117.0).
    // Bar 2 drops sharply (90.0) and is locked down (no_sell=true) -> stop (-10%) triggers
    // AND is blocked! Bar 3 is still locked down (88.0) -> still pending!
    // Bar 4 is unlocked (92.0) -> exits at 92.0!
    let closes = vec![115.0, 117.0, 90.0, 88.0, 92.0, 95.0];
    let signals = vec![1.0, 1.0, 1.0, 1.0, 1.0, 0.0];
    let no_buy = vec![false; 6];
    let no_sell = vec![false, false, true, true, false, false];
    let ts_i64: Vec<i64> = (0..6).map(|i| 1_700_000_000 + i * 86_400).collect();

    let df = DataFrame::new(vec![
        Column::new("timestamp".into(), ts_i64.clone()),
        Column::new("close".into(), closes.clone()),
        Column::new("signal".into(), signals),
        Column::new("no_buy".into(), no_buy.clone()),
        Column::new("no_sell".into(), no_sell.clone()),
    ])
    .unwrap();

    let mut cfg = zero_cost_cfg(ExecutionDelay::NextBar);
    cfg.no_buy_col = Some("no_buy".into());
    cfg.no_sell_col = Some("no_sell".into());
    cfg.stop_config = StopConfig {
        stop_loss_pct: Some(0.10),
        ..Default::default()
    };

    let res = BacktestEngine::new(cfg).run(df.lazy()).unwrap();
    assert_eq!(res.trades.height(), 1);
    assert_eq!(
        res.trades
            .column("entry_price")
            .unwrap()
            .f64()
            .unwrap()
            .get(0),
        Some(117.0)
    );
    assert_eq!(
        res.trades
            .column("exit_price")
            .unwrap()
            .f64()
            .unwrap()
            .get(0),
        Some(92.0)
    );
    assert_eq!(res.blocked_orders.height(), 2);
    assert_eq!(
        res.blocked_orders
            .column("reason")
            .unwrap()
            .str()
            .unwrap()
            .get(0),
        Some("no_sell_stop")
    );

    // Signal-driven exit blocked on locked-down bar (no stop).
    let sig_exit = vec![1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    let df_sig = DataFrame::new(vec![
        Column::new("timestamp".into(), ts_i64),
        Column::new("close".into(), closes),
        Column::new("signal".into(), sig_exit),
        Column::new("no_buy".into(), no_buy),
        Column::new("no_sell".into(), no_sell),
    ])
    .unwrap();
    let mut cfg_sig = zero_cost_cfg(ExecutionDelay::NextBar);
    cfg_sig.no_buy_col = Some("no_buy".into());
    cfg_sig.no_sell_col = Some("no_sell".into());
    let res_sig = BacktestEngine::new(cfg_sig).run(df_sig.lazy()).unwrap();
    assert_eq!(res_sig.trades.height(), 1);
    assert_eq!(
        res_sig
            .trades
            .column("exit_price")
            .unwrap()
            .f64()
            .unwrap()
            .get(0),
        Some(92.0)
    );
    assert_eq!(res_sig.blocked_orders.height(), 2);
}

#[test]
fn short_entry_is_sell_and_cover_is_buy() {
    // Bar 0 signals short (-1), fills bar 1 (no_sell=true -> blocked!).
    // Bar 2 unlocked -> short enters at 95.0.
    // Bar 2 signals flat (0) -> cover on bar 3 (no_buy=true -> blocked!).
    // Bar 4 unlocked -> covers at 90.0.
    let closes = vec![100.0, 98.0, 95.0, 92.0, 90.0];
    let signals = vec![-1.0, -1.0, 0.0, 0.0, 0.0];
    let no_buy = vec![false, false, false, true, false];
    let no_sell = vec![false, true, false, false, false];
    let ts_i64: Vec<i64> = (0..5).map(|i| 1_700_000_000 + i * 86_400).collect();

    let df = DataFrame::new(vec![
        Column::new("timestamp".into(), ts_i64),
        Column::new("close".into(), closes),
        Column::new("signal".into(), signals),
        Column::new("no_buy".into(), no_buy),
        Column::new("no_sell".into(), no_sell),
    ])
    .unwrap();

    let mut cfg = zero_cost_cfg(ExecutionDelay::NextBar);
    cfg.no_buy_col = Some("no_buy".into());
    cfg.no_sell_col = Some("no_sell".into());
    let res = BacktestEngine::new(cfg).run(df.lazy()).unwrap();
    assert_eq!(res.trades.height(), 1);
    assert_eq!(
        res.trades.column("side").unwrap().i8().unwrap().get(0),
        Some(-1)
    );
    assert_eq!(
        res.trades
            .column("entry_price")
            .unwrap()
            .f64()
            .unwrap()
            .get(0),
        Some(95.0)
    );
    assert_eq!(
        res.trades
            .column("exit_price")
            .unwrap()
            .f64()
            .unwrap()
            .get(0),
        Some(90.0)
    );
    let reasons: Vec<_> = res
        .blocked_orders
        .column("reason")
        .unwrap()
        .str()
        .unwrap()
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(reasons, vec!["no_sell_short_entry", "no_buy_cover"]);
}

#[test]
fn shared_capital_blocked_exit_keeps_capital_tied_up_and_matches_streaming() {
    // AAA enters full weight (1.0) on bar 1 (price 100, cash -> 0).
    // At bar 1 signal flips: AAA -> 0 (exit), BBB -> 1.0 (entry) for fill bar 2.
    // On bar 2, AAA is locked down (no_sell=true) so its exit is blocked and capital stays in AAA.
    let timestamps = [ts(0), ts(0), ts(1), ts(1), ts(2), ts(2), ts(3), ts(3)];
    let ts_i64: Vec<i64> = timestamps.iter().map(|t| t.timestamp()).collect();
    let symbols = vec!["AAA", "BBB", "AAA", "BBB", "AAA", "BBB", "AAA", "BBB"]
        .into_iter()
        .map(String::from)
        .collect::<Vec<_>>();
    let closes = vec![100.0, 100.0, 100.0, 100.0, 90.0, 100.0, 92.0, 100.0];
    // Bar 0: AAA=1.0 (enter bar 1). Bar 1: AAA=0.0 (exit bar 2, blocked), BBB=1.0 (try enter bar 2).
    // Bar 2: AAA=0.0 (exit bar 3, unlocked), BBB=0.0 (don't enter bar 3).
    let signals = vec![1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0];
    let no_buy = vec![false; 8];
    let no_sell = vec![false, false, false, false, true, false, false, false];

    let df = DataFrame::new(vec![
        Column::new("timestamp".into(), ts_i64),
        Column::new("symbol".into(), symbols.clone()),
        Column::new("close".into(), closes.clone()),
        Column::new("signal".into(), signals.clone()),
        Column::new("no_buy".into(), no_buy.clone()),
        Column::new("no_sell".into(), no_sell.clone()),
    ])
    .unwrap();

    let mut cfg = zero_cost_cfg(ExecutionDelay::NextBar);
    cfg.symbol_col = Some("symbol".into());
    cfg.portfolio_mode = PortfolioMode::SharedCapital;
    cfg.signal_type = SignalType::Weight;
    cfg.no_buy_col = Some("no_buy".into());
    cfg.no_sell_col = Some("no_sell".into());

    let res = BacktestEngine::new(cfg.clone()).run(df.lazy()).unwrap();
    assert_eq!(res.blocked_orders.height(), 1);
    assert_eq!(
        res.blocked_orders
            .column("symbol")
            .unwrap()
            .str()
            .unwrap()
            .get(0),
        Some("AAA")
    );
    // Cash on portfolio row at bar 2 (index after AAA/BBB rows? Check equity_curve filtered where symbol is null)
    let port_cash: Vec<f64> = res
        .equity_curve
        .lazy()
        .filter(col("symbol").is_null())
        .collect()
        .unwrap()
        .column("cash")
        .unwrap()
        .f64()
        .unwrap()
        .into_iter()
        .flatten()
        .collect();
    assert_eq!(res.trades.height(), 1); // Only AAA traded; BBB could not spend AAA's locked capital.
    assert_eq!(port_cash[1], 0.0); // bar 1: AAA bought with all 100k
    assert_eq!(port_cash[2], 0.0); // bar 2: exit blocked -> cash STILL 0!
    assert_eq!(port_cash[3], 92_000.0); // bar 3: unlocked -> exits at 92.0

    // Batch vs shared-capital streaming parity with locks
    let pbars: Vec<_> = (0..8)
        .map(|i| PortfolioBar {
            ts: timestamps[i],
            symbol: symbols[i].clone(),
            close: closes[i],
            high: None,
            low: None,
        })
        .collect();
    let s_res = run_shared_capital_streaming_simulation_with_locks(
        &pbars,
        PortfolioSeqGen { signals, idx: 0 },
        cfg,
        Some(&no_buy),
        Some(&no_sell),
    )
    .unwrap();
    assert_eq!(s_res.blocked_orders.height(), 1);
    assert_eq!(
        s_res.stats.get("final_equity"),
        res.stats.get("final_equity")
    );
    assert_eq!(
        s_res.stats.get("blocked_orders_count"),
        res.stats.get("blocked_orders_count")
    );
}

#[test]
fn default_off_preserves_stats_and_emits_empty_blocked_orders() {
    let df = DataFrame::new(vec![
        Column::new("timestamp".into(), vec![0i64, 1, 2, 3]),
        Column::new("close".into(), vec![100.0, 102.0, 104.0, 103.0]),
        Column::new("signal".into(), vec![1.0, 1.0, 0.0, 0.0]),
    ])
    .unwrap();
    let cfg = zero_cost_cfg(ExecutionDelay::NextBar);
    let res = BacktestEngine::new(cfg).run(df.lazy()).unwrap();
    assert_eq!(res.blocked_orders.height(), 0);
    assert!(!res.stats.contains_key("blocked_orders_count"));
}
