# Silent Pitfalls (QuantWave 0.14.0)

Every trap below returns a plausible value with **no exception**. Ordered by damage.
Apply every entry that touches your code before reporting a number.

## 1. Unsized single-symbol `signal=1` opens 1 unit, not equity
Without `size_multiplier_col`, a `signal` of `1` holds **1 share/unit** (e.g. $100 of a $100,000 account). Size explicitly:

```python
df = df.with_columns(
    (pl.lit(100_000.0) * 0.95 / pl.col("close")).alias("size_mult")
)
report = df.lazy().bt.backtest_with_report(signal="signal", size_multiplier_col="size_mult")
```

Numeric integer dtypes are auto-cast; `Float64` is preferred. Under `portfolio_mode="shared_capital"`, `signal_type` defaults to `"weight"` (equity fraction per symbol).

## 2. Undefined ratios return `NaN` (check `num_trades` first)
One winning trade with zero losses yields `profit_factor=nan`, `sortino_ratio=nan`, `calmar_ratio=nan`, and `win_rate=1.0`. Test with `math.isnan()`. Always report `report.metrics()["num_trades"]` alongside every ratio; treat fewer than ~30 closed trades as noise.

## 3. `roc` is x100; `rocp` is the fraction
`roc(1) = 2.0` (percent) while `rocp(1) = 0.02` (ratio). Use `rocp` for returns-based features, vol targeting, and Sharpe inputs to avoid a silent 100x error.

## 4. `stddev` is population (`ddof=0`); pandas `.std()` is sample (`ddof=1`)
`pl.col("x").ta.stddev(n)` matches `pl.col("x").std(ddof=0)`. When porting a pandas z-score or Bollinger formula, rescale by `sqrt(N / (N - 1))` to preserve parity.

## 5. `execution_delay="same_bar"` is optimistic
The default is **`"next_bar"`** (T+1). Keep `"next_bar"` for any signal using the current bar's close. Pass `"same_bar"` explicitly only for close-auction execution or signals built strictly from bar `t-1` data.

## 6. `hmm_bull_bear` expects returns and emits states `{1, 2}`
Feed fractional returns (`rocp` / `pct_change`), never raw prices (the plugin raises `ComputeError` on price-scale input). State `0` is undecided warmup, `1` is Bull, and `2` is Bear. Confirm a causal/streaming fit path before trusting batch regime/clustering labels (`GMM`, `PELT`, k-means) inside historical simulations.

## 7. Multi-symbol frames require `["timestamp", "symbol"]` sort order
Sort with `.sort(["timestamp", "symbol"])` before `portfolio_backtest`. Sorting by `["symbol", "timestamp"]` fails.

## 8. Warmup is `NaN`, not `null`
`drop_nulls()` leaves leading indicator warmup intact. Trim with `df.pipe(qw.trim_warmup, "<slug>")` (alignment-preserving across multiple indicators) or `drop_nans()`.

`.bt` entry points auto-trim leading `NaN`/`null` warmup in `signal`/`close` with a `WarmupWarning`, but **comparison signals convert `NaN` to `false` (`0.0`) before `.bt` runs**. Trim indicators *before* computing `(rsi < 30).cast(pl.Float64)`.

## 9. Metrics and stop parameters are positive fractions
- `total_return=0.05` means 5%.
- `max_drawdown_pct=0.10` is a positive 10% decline (pass/read it as positive).
- `var_95` and `cvar_95` are positive loss magnitudes.
- `stop_loss_pct=0.02` means 2% (passing `2.0` sets a 200% stop).
- `entry_ts` / `exit_ts` are epoch seconds (`i64`); `side` is `1` (long) / `-1` (short).

## 10. Stateless plugins vs stateful per-symbol streaming
Expression plugins (`pl.col().ta.*`) carry zero state across calls. Use `streaming_class` / `wrap_streaming` for live bars — one instance per symbol — and verify batch<->live parity with `qw.assert_parity(slug, params, closes)` using the same slug on both paths.

## 11. Parameter names follow lineage
TA-Lib-derived indicators use `timeperiod`; native indicators use `period`. Confirm every parameter name with `qw.metadata("<slug>")["params"]`.

## 12. Unsupported behaviors to route around
- **Live broker routing:** out of scope in QuantWave core.
- **Intra-trade resizing:** risk overlays (`vol_target`, `inverse_vol`, `position_limit`, `pre_trade`) size at entry only.
- **Pyramiding in `order_backtest`:** flat-or-single-position; same-side fills while in a position are silently ignored, and open positions flatten at the final bar's close.
