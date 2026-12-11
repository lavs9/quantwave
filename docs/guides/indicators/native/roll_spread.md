# Roll Spread

<div class="indicator-meta"><span class="category-badge">Volatility</span> <span class="kw-badge">microstructure</span> <span class="kw-badge">spread</span> <span class="kw-badge">roll</span> <span class="kw-badge">transaction-cost</span></div>

Roll (1984) effective bid-ask spread estimated from negative serial covariance of price changes.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Roll Spread** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only roll_spread` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-12-11 IST. Core logic in `microstructure`.*

## Description

Roll (1984) effective bid-ask spread estimated from negative serial covariance of price changes.

Use to infer implicit bid-ask bounce and transaction costs from transaction or close prices alone.

Native Rust implementation with gold-standard or TA-Lib parity tests where applicable.

Roll (1984) showed that bid-ask bounce induces negative first-order autocovariance in price changes, yielding an implicit spread estimator 2 * sqrt(max(0, -Cov(dP_t, dP_{t-1}))).

**Typical applications:**

- See Parameters — default period/length `20`
- Validated via proptests and gold-standard vectors where available
- Use Polars `.ta` plugins for batch; `streaming_class()` for live

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`microstructure`):

\[S_{\text{Roll}} = 2\sqrt{\max\bigl(0,\; -\text{Cov}(\Delta P_t, \Delta P_{t-1})\bigr)}\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `period` | 20 | Rolling covariance window (minimum 2) |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::RollSpread;
use quantwave_core::traits::Next;

let mut ind = RollSpread::new(20);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import RollSpread

ind = RollSpread(20)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_roll_spread(series: pl.Series) -> pl.Series:
    ind = qw.RollSpread(20)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_roll_spread, return_dtype=pl.Float64).alias("roll_spread")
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

**Primary Source**: Roll, R. (1984), Journal of Finance 39(4), 1127-1139

**Implementation**: `quantwave-core/src/indicators/microstructure` (`RollSpread` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-12-11 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
