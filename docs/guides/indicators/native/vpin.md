# VPIN

<div class="indicator-meta"><span class="category-badge">Volume</span> <span class="kw-badge">microstructure</span> <span class="kw-badge">toxicity</span> <span class="kw-badge">vpin</span> <span class="kw-badge">order-flow</span> <span class="kw-badge">volume</span></div>

Volume-Synchronized Probability of Informed Trading measuring order-flow toxicity.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **VPIN** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only vpin` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-12-11 IST. Core logic in `microstructure`.*

## Description

Volume-Synchronized Probability of Informed Trading measuring order-flow toxicity.

Use to detect toxic informed order flow and elevated flash-crash or adverse-selection risk.

Volume-flow indicator for confirming price moves and detecting accumulation/distribution.

Introduced by Easley, López de Prado, and O'Hara (2012), VPIN uses Bulk Volume Classification across fixed-volume buckets to estimate the probability of informed trading in volume time.

**Typical applications:**

- See Parameters — default period/length `1000.0`
- Validated via proptests and gold-standard vectors where available
- Use Polars `.ta` plugins for batch; `streaming_class()` for live

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`microstructure`):

\[\text{VPIN} = \frac{\sum_{\tau=1}^{N} |V_\tau^B - V_\tau^S|}{N \cdot V_{\text{bucket}}}\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `bucket_size` | 1000.0 | Target volume per bucket |
| `n_buckets` | 50 | Number of completed volume buckets in the rolling window |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::Vpin;
use quantwave_core::traits::Next;

let mut ind = Vpin::new(1000.0);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import Vpin

ind = Vpin(1000.0)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_vpin(series: pl.Series) -> pl.Series:
    ind = qw.Vpin(1000.0)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_vpin, return_dtype=pl.Float64).alias("vpin")
    )
    .collect()
)
```

All surfaces are bit-identical via the single `Next<T>` implementation and proptests.

## Edge Cases & Limitations

- Warm-up: first `1000.0` bars may return NaN or partial state per implementation.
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

**Primary Source**: Easley, D., López de Prado, M., & O'Hara, M. (2012), Review of Financial Studies 25(5), 1457-1493

**Implementation**: `quantwave-core/src/indicators/microstructure` (`Vpin` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-12-11 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
