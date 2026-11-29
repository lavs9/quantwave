# Efficiency Ratio

<div class="indicator-meta"><span class="category-badge">Trend</span> <span class="kw-badge">trend</span> <span class="kw-badge">efficiency</span> <span class="kw-badge">noise</span> <span class="kw-badge">kaufman</span></div>

Kaufman's Efficiency Ratio (ER) measures trend efficiency as net price change divided by total path length.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Efficiency Ratio** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only efficiency_ratio` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-11-29 IST. Core logic in `kama`.*

## Description

Kaufman's Efficiency Ratio (ER) measures trend efficiency as net price change divided by total path length.

Use values near 1.0 to identify strong directional trends and values near 0.0 to detect noisy, choppy ranges.

Native Rust implementation with gold-standard or TA-Lib parity tests where applicable.

Introduced by Perry Kaufman in New Trading Systems and Methods (4th ed.), the Efficiency Ratio normalizes net price displacement over N bars by the sum of absolute bar-to-bar changes, yielding a bounded [0, 1] trend-quality metric.

**Typical applications:**

- Trend filter or signal line for systematic entries
- Default lookback `10` — tune per asset volatility
- Cross with faster oscillator for entry timing
- Streaming and Polars paths are bit-identical for production parity

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`kama`):

\[ER_t = \frac{|C_t - C_{t-n}|}{\sum_{i=t-n+1}^{t} |C_i - C_{i-1}|}\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `period` | 10 | Lookback period for signal/noise ratio |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::EfficiencyRatio;
use quantwave_core::traits::Next;

let mut ind = EfficiencyRatio::new(10);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import EfficiencyRatio

ind = EfficiencyRatio(10)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_efficiency_ratio(series: pl.Series) -> pl.Series:
    ind = qw.EfficiencyRatio(10)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_efficiency_ratio, return_dtype=pl.Float64).alias("efficiency_ratio")
    )
    .collect()
)
```

All surfaces are bit-identical via the single `Next<T>` implementation and proptests.

## Edge Cases & Limitations

- Warm-up: first `10` bars may return NaN or partial state per implementation.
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

**Primary Source**: Kaufman, P. J. (2005), New Trading Systems and Methods, 4th ed.

**Implementation**: `quantwave-core/src/indicators/kama` (`EfficiencyRatio` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-11-29 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
