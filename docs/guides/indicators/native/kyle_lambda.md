# Kyle Lambda

<div class="indicator-meta"><span class="category-badge">Volume</span> <span class="kw-badge">microstructure</span> <span class="kw-badge">kyle-lambda</span> <span class="kw-badge">market-impact</span> <span class="kw-badge">liquidity</span></div>

Kyle (1985) rolling price-impact slope of price change on signed volume.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Kyle Lambda** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only kyle_lambda` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-12-11 IST. Core logic in `microstructure`.*

## Description

Kyle (1985) rolling price-impact slope of price change on signed volume.

Use to estimate marginal market impact per share/contract and detect thin order books.

Volume-flow indicator for confirming price moves and detecting accumulation/distribution.

Kyle's lambda (1985) measures market illiquidity as the regression slope of price changes on signed order flow, reflecting adverse-selection price impact.

**Typical applications:**

- See Parameters — default period/length `20`
- Validated via proptests and gold-standard vectors where available
- Use Polars `.ta` plugins for batch; `streaming_class()` for live

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`microstructure`):

\[\lambda = \frac{\text{Cov}(\Delta P_t, Q_t)}{\text{Var}(Q_t)}, \quad Q_t = \text{sign}(\Delta P_t) V_t\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `period` | 20 | Rolling OLS estimation window (minimum 2) |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::KyleLambda;
use quantwave_core::traits::Next;

let mut ind = KyleLambda::new(20);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import KyleLambda

ind = KyleLambda(20)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_kyle_lambda(series: pl.Series) -> pl.Series:
    ind = qw.KyleLambda(20)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_kyle_lambda, return_dtype=pl.Float64).alias("kyle_lambda")
    )
    .collect()
)
```

All surfaces are bit-identical via the single `Next<T>` implementation and proptests.

## Edge Cases & Limitations

- Warm-up: first `20` bars may return NaN or partial state per implementation.
- Parameter sensitivity: smaller periods increase noise; larger periods increase lag.
- Sudden gaps or bad ticks can distort rolling windows — consider pre-filtering.
- Single-series indicators ignore volume unless otherwise documented.
- Validated via proptests against gold-standard vectors where available.
- No look-ahead bias; streaming and Polars batch paths are bit-identical.

## Boundary Behavior

| Condition | Behavior |
|-----------|----------|
| Warm-up | Leading bars return NaN until warmup_bars is satisfied. |
| period > len | When period exceeds series length, output is all NaN. |
| NaN inputs | NaN in input propagates to output (NaN out). |
| Invalid params | Non-positive period or missing required params raise ValueError. |
| Empty data | Empty input returns an empty result series. |

## Related Indicators & See Also

- [Indicator Gallery](../gallery.md)
- [Native Indicators index](index.md)
- [Batch vs Streaming guide](../../../examples/batch-streaming.md)
- [RSI](relative_strength_index_rsi.md)
- [SuperTrend](../supertrend/)

## Sources & References

**Primary Source**: Kyle, A. S. (1985), Econometrica 53(6), 1315-1335

**Implementation**: `quantwave-core/src/indicators/microstructure` (`KyleLambda` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-12-11 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
