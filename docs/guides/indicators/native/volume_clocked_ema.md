# Volume-Clocked EMA

<div class="indicator-meta"><span class="category-badge">Overlap</span> <span class="kw-badge">microstructure</span> <span class="kw-badge">volume-clock</span> <span class="kw-badge">ema</span> <span class="kw-badge">trend</span> <span class="kw-badge">overlap</span></div>

Exponential moving average that advances in volume time rather than calendar time.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Volume-Clocked EMA** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only volume_clocked_ema` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-12-11 IST. Core logic in `microstructure`.*

## Description

Exponential moving average that advances in volume time rather than calendar time.

Use to reduce noise during low-volume lulls and react rapidly during high-volume institutional bursts.

Native Rust implementation with gold-standard or TA-Lib parity tests where applicable.

Volume-clocked EMA scales the exponential decay factor by relative bar volume V_t / mean(V), freezing during illiquid periods and accelerating during high-activity regimes.

**Typical applications:**

- Trend filter or signal line for systematic entries
- Default lookback `20` — tune per asset volatility
- Cross with faster oscillator for entry timing
- Streaming and Polars paths are bit-identical for production parity

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`microstructure`):

\[\alpha_t = 1 - \left(1 - \frac{2}{N+1}\right)^{V_t / \bar{V}}, \quad \text{EMA}_t = \text{EMA}_{t-1} + \alpha_t (P_t - \text{EMA}_{t-1})\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `period` | 20 | Nominal smoothing period and volume baseline window |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::VolumeClockedEma;
use quantwave_core::traits::Next;

let mut ind = VolumeClockedEma::new(20);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import VolumeClockedEma

ind = VolumeClockedEma(20)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_volume_clocked_ema(series: pl.Series) -> pl.Series:
    ind = qw.VolumeClockedEma(20)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_volume_clocked_ema, return_dtype=pl.Float64).alias("volume_clocked_ema")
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

**Primary Source**: Easley, D., López de Prado, M., & O'Hara, M. (2012), Journal of Portfolio Management

**Implementation**: `quantwave-core/src/indicators/microstructure` (`VolumeClockedEma` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-12-11 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
