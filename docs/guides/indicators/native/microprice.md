# Microprice

<div class="indicator-meta"><span class="category-badge">Overlap</span> <span class="kw-badge">microstructure</span> <span class="kw-badge">microprice</span> <span class="kw-badge">order-book</span> <span class="kw-badge">fair-value</span></div>

Volume-weighted bid-ask microprice incorporating top-of-book queue imbalance.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Microprice** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only microprice` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-12-11 IST. Core logic in `microstructure`.*

## Description

Volume-weighted bid-ask microprice incorporating top-of-book queue imbalance.

Use as an unbiased short-horizon fair-value anchor superior to the simple bid-ask midpoint.

Native Rust implementation with gold-standard or TA-Lib parity tests where applicable.

The microprice weights the best bid by ask queue size and the best ask by bid queue size, shifting fair value toward the thinner side of the spread.

**Typical applications:**

- See Parameters — default period/length `N`
- Validated via proptests and gold-standard vectors where available
- Use Polars `.ta` plugins for batch; `streaming_class()` for live

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`microstructure`):

\[P_{\text{micro}} = \frac{P_{\text{bid}} Q_{\text{ask}} + P_{\text{ask}} Q_{\text{bid}}}{Q_{\text{bid}} + Q_{\text{ask}}}\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| (none) | — | No tunable parameters for this detector. |

## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::Microprice;
use quantwave_core::traits::Next;

let mut ind = Microprice::new(14);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import Microprice

ind = Microprice(14)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_microprice(series: pl.Series) -> pl.Series:
    ind = qw.Microprice(14)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_microprice, return_dtype=pl.Float64).alias("microprice")
    )
    .collect()
)
```

All surfaces are bit-identical via the single `Next<T>` implementation and proptests.

## Edge Cases & Limitations

- Warm-up: first `N` bars may return NaN or partial state per implementation.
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

**Primary Source**: Stoikov, S. (2018), Quantitative Finance 18(12), 1959-1966

**Implementation**: `quantwave-core/src/indicators/microstructure` (`Microprice` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-12-11 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
