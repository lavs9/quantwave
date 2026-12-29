# QuantWave

**High-performance, Polars-native technical analysis & backtesting — in Python and Rust**

[![PyPI version](https://img.shields.io/pypi/v/quantwave?color=blue)](https://pypi.org/project/quantwave/)
[![Python versions](https://img.shields.io/pypi/pyversions/quantwave)](https://pypi.org/project/quantwave/)
[![Downloads](https://static.pepy.tech/badge/quantwave)](https://pepy.tech/project/quantwave)
[![CI](https://github.com/lavs9/quantwave/actions/workflows/ci.yml/badge.svg)](https://github.com/lavs9/quantwave/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://github.com/lavs9/quantwave/blob/main/LICENSE)

242 Native Indicators · Full Ehlers DSP suite · Regime Detection · Backtest engine · Property-tested streaming & batch parity

**Python** `pip install quantwave` (or `pip install "quantwave[polars]"` for the Polars integration layer) **Rust** `cargo add quantwave`

[📖 Documentation](https://lavs9.github.io/quantwave/) • [📦 PyPI](https://pypi.org/project/quantwave/) • [⭐ GitHub](https://github.com/lavs9/quantwave) • [💬 Discussions](https://github.com/lavs9/quantwave/discussions) • [🤝 Contributing](CONTRIBUTING.md) • [![Ask DeepWiki](https://deepwiki.com/badge.svg)](https://deepwiki.com/lavs9/quantwave)

**242 indicators • Polars-native • Streaming & batch parity • MIT licensed**

---

## Why QuantWave?

Most quantitative libraries force an uncomfortable compromise.

**Python-first libraries** (pandas-ta, TA-Lib Python wrappers, etc.) are convenient but fall apart on large datasets, recursive indicators, or live streaming — and per-bar Python loops are far slower than native code.

**Pure Rust libraries** are fast, but they rarely integrate cleanly with modern Polars-based research pipelines and lack the breadth of advanced techniques (Ehlers DSP, regime detection, full Options India analytics).

**QuantWave removes the tradeoff.**

It runs a **Rust core** behind zero-copy Polars expressions, while offering a first-class, productive experience in both Python and Rust. Every indicator is built on a single mathematical source of truth — the `Next<T>` trait — and batch (Polars), streaming, and reference outputs are **property-tested against independent formulas and TA-Lib oracles**: **239 of 242** registered indicators have a CI-enforced parity proptest, and the **3 remaining exemptions** (`gaussian_hmm`, `lambda_hmm`, `hmm_forecast`) are validated by dedicated integration suites in [`quantwave-core/tests/`](quantwave-core/tests/). See [Validation](https://lavs9.github.io/quantwave/validation/).

### How We Compare

| Approach                  | Speed on large data | Polars-native | Streaming parity | Breadth (Ehlers + Regimes + Options) |
|---------------------------|---------------------|---------------|------------------|--------------------------------------|
| pandas-ta / TA-Lib (Python) | Poor–Average       | Partial      | Rare             | Limited                              |
| Other Rust TA crates      | Excellent           | Poor         | Rare             | Limited                              |
| **QuantWave**             | **Excellent**       | **Native**   | **Property-tested** | **Strong**                           |

## What We’ve Built

QuantWave is no longer early-stage. It ships with production-ready depth across several domains:

- **242 Native Indicators** with gold-standard validation and extensive Ehlers DSP coverage — all 242 are implemented in QuantWave's own Rust, including all 61 candlestick patterns. No C TA-Lib, and no third-party TA crate in the shipped dependency graph; `talib-rs` is a test-only parity oracle.
- **Full Regime Detection Suite** (HMM, GMM, PELT, clustering, conditioned risk metrics)
- **Execution-Aware Backtest Engine** — first-class order types (market/limit/stop/stop-limit + bracket/OCO), risk overlays (vol-target, inverse-vol, position-limit), portfolio rebalance policies, walk-forward optimization (grid + Bayesian TPE), Monte Carlo, and benchmark-relative reporting (alpha/beta/Calmar/VaR/CVaR) — all via the `.bt` Polars namespace
- **Complete Options India Stack** — Black-Scholes Greeks, IV solvers, chain analytics (Max Pain, PCR, GEX, OI Zones), and NSE utilities, all exposed as native Polars expressions
- **Streaming & Batch Parity** — The same mathematical logic powers both high-speed Polars pipelines and low-latency streaming via the universal `Next<T>` trait — *including the backtester*, so a strategy backtests and trades from one codebase
- **Gold-Standard Validation** — Every indicator is tested against reference implementations for correctness
- **Causal ML & Neural-Network Building Blocks** — Leakage-free normalizers (`RollingZScore`, `RollingRobustMad`, `ExpandingScaler`, `RevIn` with train/eval freeze), causal windowing, `FuzzyEncoder`, `DriftMonitor`, `triple_barrier`, and `KAN`/`TIN` primitives in `quantwave.ml`. For PyTorch models, autograd wrappers, and `PSR`/`DSR`/`PBO` NN benchmarks, see companion repo **[`quantwave-nn`](https://github.com/lavs9/quantwave-nn)** ([PyPI](https://pypi.org/project/quantwave-nn/)).
- **Browser & Web Charting (WASM)** — **201 bound streaming indicators** + **242 metadata entries** compiled to `~218 KiB` gzipped as **[`@quantwave/wasm`](https://www.npmjs.com/package/@quantwave/wasm)** (`evalBatch`, live `preview()`/`reset()`, zero Python runtime). For TypeScript adapters (**TradingView Lightweight Charts**, **uPlot**, **ECharts**), examples, integration recipes, and benchmarks, see companion repo **[`quantwave-charts`](https://github.com/lavs9/quantwave-charts)** ([npm](https://www.npmjs.com/package/@quantwave/charts)).

## Core Strengths

- **Performance** — Rust core with zero-copy Polars expressions
- **Correctness** — Validated against gold-standard reference vectors
- **Parity** — Independent formula, TA-Lib, and streaming-vs-batch parity (**239/242** indicators via CI-enforced proptests; **3** HMM exemptions covered by dedicated integration suites in `parity_exemptions.toml`)
- **Breadth** — Classic indicators + advanced Ehlers DSP + regime detection + Options India
- **Developer Experience** — Clean Python API (`from quantwave import ta`) and idiomatic Rust

## Real-World Performance

Measured on **1,000,000** synthetic OHLCV rows via `benchmarks/harness.py` (Apple Silicon `arm`, Darwin 27.0.0, Python 3.12.8, Polars 2.1.0, Pandas 3.1.1, QuantWave 0.13.1 — full tables in [`benchmarks/results/latest.json`](benchmarks/results/latest.json)):

- **Rust streaming throughput (1M bars):** `RSI(14)` **7.63 ms**, `SMA(20)` **7.78 ms**, `SuperTrend(10,3)` **8.39 ms**, `LinearReg(20)` **14.21 ms** (`benchmark_export`, release build with `black_box`)
- **Per-tick streaming latency (10,000 instrumented ticks):** `RSI(14)` **35.62 ns** mean / **42.0 ns** p99; `SMA(20)` **44.05 ns** mean / **84.0 ns** p99
- **Python Polars batch (`SMA(20)`, 1M rows):** QuantWave `.ta` **4.67 ms** vs Polars `rolling_mean` **8.74 ms** vs Pandas `rolling` **4.66 ms**
- **Memory footprint (1M OHLCV + symbol):** QuantWave (Polars) **44.82 MB** vs Pandas **52.45 MB** (**1.17×**); Symbol string column **6.68 MB** vs **14.31 MB** (**2.14×**)

→ [Full benchmarks & methodology](https://lavs9.github.io/quantwave/benchmarks/)

## Quickstart (Python)

```bash
pip install "quantwave[polars]"
quantwave doctor
```

```python
import polars as pl
import quantwave  # registers pl.col().ta and LazyFrame.bt

df = pl.read_parquet("ohlcv.parquet")

df = df.lazy().with_columns(
    pl.col("close").ta.rsi(timeperiod=14).alias("rsi"),
    pl.col("close").ta.ema(period=20).alias("ema"),
).collect()
```

### Backtest a strategy (`.bt`)

```python
import polars as pl
import quantwave  # registers pl.col().ta and LazyFrame.bt

df = pl.read_parquet("ohlcv.parquet").lazy().with_columns(
    (pl.col("close").ta.rsi(timeperiod=14) < 30).cast(pl.Float64).alias("signal")
)

report = df.bt.backtest_with_report(commission_bps=5.0, slippage_bps=2.0)
print(report.metrics())                      # Sharpe, Sortino, max DD, CAGR, win rate…
print(report.extended_metrics())             # Calmar, VaR-95, CVaR-95
report.save_html("tearsheet.html")           # self-contained tear sheet
```

The same engine runs order-driven fills (`.bt.order_backtest`), risk overlays (`risk_model=`), and multi-symbol portfolios (`.bt.portfolio_backtest`) — with batch↔streaming parity covered by tests in `quantwave-backtest/tests/`.

[More examples → Documentation](https://lavs9.github.io/quantwave/examples/batch-streaming/)

## Get Started

**Primary paths**
- [Getting Started funnel](https://lavs9.github.io/quantwave/getting-started/)
- [Get Started with Python](https://lavs9.github.io/quantwave/getting-started/python/)
- [vs TA-Lib & pandas-ta](https://lavs9.github.io/quantwave/comparison/)

**Explore further**
- [Browse All Indicators](https://lavs9.github.io/quantwave/guides/indicators/)
- [See Real Benchmarks](https://lavs9.github.io/quantwave/benchmarks/)
- [Neural Networks (`quantwave-nn`)](https://github.com/lavs9/quantwave-nn) — PyTorch TIN/KAN/Fuzzy layers, causal backbones, and `PSR`/`DSR`/`PBO` benchmarks ([PyPI](https://pypi.org/project/quantwave-nn/))
- [Web Charting (`quantwave-charts`)](https://github.com/lavs9/quantwave-charts) — TypeScript adapters for Lightweight Charts, uPlot, and ECharts powered by [`@quantwave/wasm`](https://www.npmjs.com/package/@quantwave/wasm) ([npm](https://www.npmjs.com/package/@quantwave/charts))
- [Agent Skill (`skills/quantwave/`)](skills/quantwave/) — installable skill teaching coding agents QuantWave's workflows, `ML`/`quantwave-nn` boundary, and silent numeric traps + standalone `check_usage.py` linter ([guide](https://lavs9.github.io/quantwave/guides/agent-skill/))
- [llms.txt](https://lavs9.github.io/quantwave/llms.txt) (AI crawler index)
- [Latest Release Notes](https://github.com/lavs9/quantwave/releases/latest)
- [Ask DeepWiki](https://deepwiki.com/lavs9/quantwave)

## Community

- [GitHub Discussions](https://github.com/lavs9/quantwave/discussions) — questions, ideas, show-and-tell
- [Contributing Guide](CONTRIBUTING.md) — dev setup, the indicator-addition checklist, commit conventions
- [Issue Tracker](https://github.com/lavs9/quantwave/issues) — bugs, parity mismatches, feature requests

---

**Made with ❤️ for the quant community.**
