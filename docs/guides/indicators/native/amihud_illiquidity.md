# Amihud Illiquidity

<div class="indicator-meta"><span class="category-badge">Volume</span> <span class="kw-badge">microstructure</span> <span class="kw-badge">liquidity</span> <span class="kw-badge">amihud</span> <span class="kw-badge">illiquidity</span> <span class="kw-badge">volume</span></div>

Rolling Amihud (2002) price-impact illiquidity ratio |R_t| / (P_t * V_t).

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Amihud Illiquidity** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only amihud_illiquidity` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-12-11 IST. Core logic in `microstructure`.*

## Description

Rolling Amihud (2002) price-impact illiquidity ratio |R_t| / (P_t * V_t).

Use to measure liquidity regimes, cross-sectional illiquidity premia, and capacity constraints.

Volume-flow indicator for confirming price moves and detecting accumulation/distribution.

Amihud (2002) defined illiquidity as the daily or bar-level ratio of absolute return to dollar volume, capturing the price response per unit of traded currency.

**Typical applications:**

- See Parameters — default period/length `20`
- Validated via proptests and gold-standard vectors where available
- Use Polars `.ta` plugins for batch; `streaming_class()` for live

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`microstructure`):

\[\text{ILLIQ}_t = \frac{1}{N} \sum_{i=t-N+1}^{t} \frac{|R_i|}{P_i \cdot V_i}\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `period` | 20 | Rolling averaging window |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::AmihudIlliquidity;
use quantwave_core::traits::Next;

let mut ind = AmihudIlliquidity::new(20);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import AmihudIlliquidity

ind = AmihudIlliquidity(20)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_amihud_illiquidity(series: pl.Series) -> pl.Series:
    ind = qw.AmihudIlliquidity(20)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_amihud_illiquidity, return_dtype=pl.Float64).alias("amihud_illiquidity")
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

**Primary Source**: Amihud, Y. (2002), Journal of Financial Markets 5(1), 31-56

**Implementation**: `quantwave-core/src/indicators/microstructure` (`AmihudIlliquidity` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-12-11 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
