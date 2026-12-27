# `.bt` Backtest, Portfolio & Overfitting Contract

Pair with [PITFALLS.md](PITFALLS.md) §1, §2, §5, §7, §8, and §9 before reporting backtest numbers.

## Input requirements

| Requirement | Contract |
|---|---|
| Format | Long format, one row per `(timestamp, symbol)` |
| Sort order | Single-symbol: `timestamp`. Multi-symbol: `["timestamp", "symbol"]` |
| `signal` | Numeric: `-1` short, `0` flat, `1` long |
| `timestamp_col` | Monotonic bar index or datetime |
| `close_col` | Mark-to-market and fill price |
| `high_col` / `low_col` | Required when `touched_exit=True` |
| `size_multiplier_col` | Numeric (`Float64` preferred; integers auto-cast) |

## Entry points

```python
lf.bt.backtest_with_report(...)     # metrics + trades + equity + tear sheet
lf.bt.backtest(...)                 # raw result
lf.bt.backtest_metrics(...)         # 10-key metrics only
lf.bt.portfolio_backtest(...)       # shared-capital multi-symbol
lf.bt.order_backtest(orders, ...)   # explicit market/limit/stop/stop-limit/bracket
lf.bt.sweep(...)                    # parameter sweep
lf.bt.walk_forward_optimize(...)    # WFO (grid or Bayesian TPE)
lf.bt.monte_carlo(...)              # resampled equity paths
```

## Recommended call

```python
report = df.lazy().bt.backtest_with_report(
    signal="signal",
    execution_delay="next_bar",       # default since 0.8+: T+1 fill
    size_multiplier_col="size_mult",  # explicit sizing for single-symbol runs
    commission_bps=5.0,
    slippage_bps=2.0,
    initial_cash=100_000.0,
    stop_loss_pct=0.02,               # fraction (0.02 = 2%)
    touched_exit=True,                # intrabar OHLC stops (pass high_col/low_col)
)
```

For `portfolio_mode="shared_capital"`, `signal_type` defaults to `"weight"` (fraction of equity per symbol). Pass `signal_type="shares"` only for literal share-count semantics, or `"target_pct"` to normalize across active signals.

## Output contract

- **`.metrics()`** — stable 10-key `PerformanceMetrics` (dict-accessible):
  `total_return`, `cagr`, `sharpe_ratio`, `sortino_ratio`, `max_drawdown_pct`,
  `win_rate`, `profit_factor`, `num_trades`, `avg_trade_pnl`, `final_equity`.
- **`.extended_metrics()`** — the 10 keys above plus `calmar_ratio`, `var_95`, `cvar_95`,
  `diagnostics`, and `benchmark`.
- **`.metrics_with_benchmark(benchmark_returns)`** — populates `benchmark` with `alpha`,
  `beta`, `cumulative_return`, `benchmark_cumulative_return`, `excess_cumulative_return`.
- **`.stats()`** — `initial_cash`, `final_equity`, `net_pnl`, `num_trades`, `total_return`.
- **`.save_html(path)` / `.to_html()`** — self-contained HTML tear sheet.
- **`report.trades` columns:** `trade_id`, `side` (`1`/`-1`), `entry_ts`, `entry_price`,
  `entry_fill_price`, `exit_ts`, `exit_price`, `exit_fill_price`, `quantity`, `pnl_net`.
- **`report.equity_curve` columns:** `ts`, `equity`, `cash`, `position`, `close`.

## `order_backtest` orders schema

Columns: `bar_index` (0-based), `side` (`"buy"`/`"sell"`),
`type` (`"market"`/`"limit"`/`"stop"`/`"stop_limit"`), `qty`, `price`, `trigger`.
Optional OCO bracket: pass both `take_profit` and `stop_loss` (or neither); same-bar
double-touch resolves stop-before-target. Returns `(trades_df, equity_df)`.

## Risk overlays & rebalancing

- `risk_model=` accepts `vol_target`, `inverse_vol`, `position_limit`, `pre_trade` (applied at entry only).
- `portfolio_backtest(rebalance_policy=...)` takes one key: `calendar`, `drift`, `signal`, or `turnover` (`None` rebalances every bar). Stops always evaluate regardless of policy.

## Overfitting guards & Kelly sizing

```python
from quantwave import _backtest as bt
from quantwave.portfolio import kelly_portfolio, kelly_scenarios

psr = bt.probabilistic_sharpe_ratio(returns, benchmark_sr=0.0)
dsr = bt.deflated_sharpe_ratio(returns, n_trials=len(trials), sr_variance=sr_var)
pbo = bt.probability_of_backtest_overfitting(trial_returns, n_blocks=8)
```
