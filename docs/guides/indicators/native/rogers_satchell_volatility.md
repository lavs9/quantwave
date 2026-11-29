# Rogers-Satchell Volatility

<div class="indicator-meta"><span class="category-badge">Volatility</span> <span class="kw-badge">volatility</span> <span class="kw-badge">range</span> <span class="kw-badge">ohlc</span> <span class="kw-badge">rogers-satchell</span> <span class="kw-badge">drift-independent</span></div>

Drift-independent OHLC range volatility estimator.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Rogers-Satchell Volatility** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only rogers_satchell_volatility` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-11-29 IST. Core logic in `volatility_estimators`.*

## Description

Drift-independent OHLC range volatility estimator.

Use in strongly trending markets where non-zero drift would bias Parkinson or Garman-Klass.

Native Rust implementation with gold-standard or TA-Lib parity tests where applicable.

Proposed by Rogers and Satchell (1991), this estimator remains unbiased under arbitrary non-zero price drift by combining log(H/C)*log(H/O) and log(L/C)*log(L/O).

**Typical applications:**

- Size stops and position risk from band width or ATR expansion
- Detect squeeze conditions (narrow bands) before breakout systems
- Warm-up: first `20` bars build rolling volatility state
- Combine with trend direction (SuperTrend, MACD) for breakout bias

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`volatility_estimators`):

\[\sigma_{RS} = \sqrt{\frac{1}{n} \sum_{i=1}^{n} \left[\ln\frac{H_i}{C_i}\ln\frac{H_i}{O_i} + \ln\frac{L_i}{C_i}\ln\frac{L_i}{O_i}\right]}\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `period` | 20 | Rolling estimation window |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::RogersSatchellVol;
use quantwave_core::traits::Next;

let mut ind = RogersSatchellVol::new(20);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import RogersSatchellVol

ind = RogersSatchellVol(20)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_rogers_satchell_volatility(series: pl.Series) -> pl.Series:
    ind = qw.RogersSatchellVol(20)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_rogers_satchell_volatility, return_dtype=pl.Float64).alias("rogers_satchell_volatility")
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

**Primary Source**: Rogers, L. C. G., & Satchell, S. E. (1991), Annals of Applied Probability 1(4), 504-512

**Implementation**: `quantwave-core/src/indicators/volatility_estimators` (`RogersSatchellVol` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-11-29 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
