---
name: quantwave
description: QuantWave usage and silent numeric traps (242 indicators, .ta/.bt, parity, quantwave.ml). Trigger when importing quantwave or quantwave_nn; calling pl.col().ta.*, lf.ta(), .bt.*, talib, options, streaming_class, or kelly_portfolio; interpreting Sharpe/drawdown/trade output; or migrating from TA-Lib or pandas-ta.
---

# QuantWave

Polars-native TA, backtesting, and causal ML powered by one Rust core (`Next<T>`). Most mistakes are **silent**: they return plausible numbers without raising.

Read the branch reference before acting when it applies:
- **Backtest, sizing, or metric interpretation** -> read [BACKTEST.md](BACKTEST.md) and [PITFALLS.md](PITFALLS.md).
- **Silent numeric traps (indicator math, units, warmup, regimes)** -> read [PITFALLS.md](PITFALLS.md).
- **Causal ML, windowing, labeling, or PyTorch (`quantwave-nn`)** -> read [ML.md](ML.md).

## Workflow

1. **Install & pick the surface.** Install `pip install "quantwave[polars]"` and confirm the native extension loaded with `quantwave doctor`. Choose the surface from the table below.
   *Done when:* the chosen surface matches the execution mode (batch, vectorized, streaming, backtest, options, or ML).
2. **Discover exact names and parameters.** Confirm every slug and keyword with `qw.metadata("<slug>")` (`timeperiod` for TA-Lib lineage vs `period` for native). Check `qw.is_indicator(slug)` and `qw.boundary_info(slug)`.
   *Done when:* every indicator slug and keyword argument matches `qw.metadata()`.
3. **Handle warmup (`NaN`, not `null`).** After computing indicators and before building comparison signals, metrics, or ML tensors, trim leading `NaN` rows with `df.pipe(qw.trim_warmup, "<slug>")` (or `drop_nans()`). In streaming, gate outputs on `wrapped.is_ready` with `name=` passed to `wrap_streaming`.
   *Done when:* zero leading `NaN` warmup rows enter downstream signals, statistics, or tensors.
4. **Verify parity when crossing batch <-> live.** Run `qw.assert_parity(slug, params, closes)` when porting a research indicator to `streaming_class` / `wrap_streaming`. Keep one streaming instance per symbol.
   *Done when:* parity check passes for every indicator moved to streaming.
5. **Validate strategies and lint usage.** For backtests, verify `num_trades` alongside every ratio metric, keep `execution_delay="next_bar"` unless bar `t-1` execution is proven, and run `python skills/quantwave/scripts/check_usage.py <file.py>`.
   *Done when:* the usage linter exits `0` or every remaining finding is explicitly justified.

## Surface table

| Task | Surface |
|---|---|
| Multi-column LazyFrame research, PA, regimes | `lf.ta().<slug>(...)` |
| Vectorized Polars path (10M+ rows) | `pl.col("close").ta.<slug>(...)` |
| Live bar-by-bar state | `qw.streaming_class(...)` + `qw.wrap_streaming(..., name=...)` |
| Single-symbol backtest + tear sheet | `lf.bt.backtest_with_report(...)` |
| Explicit orders (limit/stop/bracket) | `lf.bt.order_backtest(orders, ...)` |
| Multi-symbol shared-capital portfolio | `lf.bt.portfolio_backtest(...)` |
| Drop-in TA-Lib semantics | `from quantwave import talib as ta` |
| Options Greeks / IV / chain analytics | `from quantwave import options` |
| Kelly portfolio sizing | `from quantwave.portfolio import kelly_portfolio, kelly_scenarios` |
| Causal ML normalizers / windows / KAN / TIN | `quantwave.ml`, `feature_screener`, `feature_labels`, `feature_splits` |
| PyTorch autograd layers & NN backbones | Companion package `quantwave-nn` (`pip install "quantwave-nn[torch]"`, [repo](https://github.com/lavs9/quantwave-nn)) |
| Browser / Web charting (JS/TS + WASM) | [`@quantwave/wasm`](https://www.npmjs.com/package/@quantwave/wasm) + [`@quantwave/charts`](https://www.npmjs.com/package/@quantwave/charts) ([repo](https://github.com/lavs9/quantwave-charts)) |

## Discovery quick reference

```python
import polars as pl
import quantwave as qw  # side-effect import: registers pl.col().ta and LazyFrame.bt

qw.indicators()                          # 242 slugs
qw.metadata("rsi")                       # params, category, warmup_bars
qw.warmup_bars("rsi", {"period": 14})    # leading NaN bars to slice
qw.boundary_info("rsi")                  # warmup / NaN / invalid-param behavior
```

CLI: `quantwave list`, `quantwave info rsi`, `quantwave doctor`.
Docs: <https://lavs9.github.io/quantwave/> · Index: <https://lavs9.github.io/quantwave/llms.txt>
