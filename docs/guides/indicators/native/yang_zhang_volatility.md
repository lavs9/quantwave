# Yang-Zhang Volatility

<div class="indicator-meta"><span class="category-badge">Volatility</span> <span class="kw-badge">volatility</span> <span class="kw-badge">range</span> <span class="kw-badge">ohlc</span> <span class="kw-badge">yang-zhang</span> <span class="kw-badge">overnight-gap</span></div>

Minimum-variance OHLC volatility estimator handling both drift and overnight jumps.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Yang-Zhang Volatility** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only yang_zhang_volatility` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-11-29 IST. Core logic in `volatility_estimators`.*

## Description

Minimum-variance OHLC volatility estimator handling both drift and overnight jumps.

Use as the most statistically efficient OHLC volatility estimator for equities and daily bars with opening gaps.

Native Rust implementation with gold-standard or TA-Lib parity tests where applicable.

Yang and Zhang (2000) combined overnight jump variance, open-to-close variance, and Rogers-Satchell range variance with optimal weighting k to achieve an unbiased, minimum-variance estimator under both drift and opening gaps.

**Typical applications:**

- Size stops and position risk from band width or ATR expansion
- Detect squeeze conditions (narrow bands) before breakout systems
- Warm-up: first `20` bars build rolling volatility state
- Combine with trend direction (SuperTrend, MACD) for breakout bias

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`volatility_estimators`):

\[\sigma_{YZ} = \sqrt{\sigma_o^2 + k\sigma_c^2 + (1-k)\sigma_{rs}^2}, \quad k = \frac{0.34}{1.34 + \frac{n+1}{n-1}}\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `period` | 20 | Rolling estimation window (minimum 2) |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::YangZhangVol;
use quantwave_core::traits::Next;

let mut ind = YangZhangVol::new(20);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import YangZhangVol

ind = YangZhangVol(20)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_yang_zhang_volatility(series: pl.Series) -> pl.Series:
    ind = qw.YangZhangVol(20)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_yang_zhang_volatility, return_dtype=pl.Float64).alias("yang_zhang_volatility")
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

**Primary Source**: Yang, D., & Zhang, Q. (2000), Journal of Business 73(3), 477-492

**Implementation**: `quantwave-core/src/indicators/volatility_estimators` (`YangZhangVol` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-11-29 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
