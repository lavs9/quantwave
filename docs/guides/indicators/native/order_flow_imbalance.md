# Order Flow Imbalance

<div class="indicator-meta"><span class="category-badge">Volume</span> <span class="kw-badge">microstructure</span> <span class="kw-badge">ofi</span> <span class="kw-badge">order-flow</span> <span class="kw-badge">order-book</span></div>

Cont-Kukanov-Stoikov (2014) Level-1 order flow imbalance summed over a rolling window.

## Visual Example

> **Chart**: Sparkline or annotated price series showing **Order Flow Imbalance** behaviour on synthetic trending + cyclic data. Run `python docs/gen_indicator_previews.py --only order_flow_imbalance` after extending the generator.

*Visual placeholder — standards bulk upgrade 2026-12-11 IST. Core logic in `microstructure`.*

## Description

Cont-Kukanov-Stoikov (2014) Level-1 order flow imbalance summed over a rolling window.

Use to predict short-term price pressure from best-bid and best-ask quote updates.

Volume-flow indicator for confirming price moves and detecting accumulation/distribution.

Cont, Kukanov, and Stoikov (2014) defined OFI from net changes in top-of-book bid and ask queue sizes conditioned on price improvements and deteriorations.

**Typical applications:**

- See Parameters — default period/length `10`
- Validated via proptests and gold-standard vectors where available
- Use Polars `.ta` plugins for batch; `streaming_class()` for live

QuantWave implements this via the universal `Next<T>` trait — bit-identical across Rust streaming, Python streaming, and Polars `.ta()` batch plugins.

## Formula / Specification

**Implementation** (`microstructure`):

\[\text{OFI}_t = \sum_{i=t-N+1}^{t} \bigl(\Delta Q_i^B - \Delta Q_i^A\bigr)\]


## Parameters

| Parameter | Default | Description |
|-----------|---------|-------------|
| `period` | 10 | Rolling summation window (1 for instantaneous OFI) |


## Usage Examples

**Streaming (Rust)**

```rust
use quantwave_core::indicators::OrderFlowImbalance;
use quantwave_core::traits::Next;

let mut ind = OrderFlowImbalance::new(10);
for price in &prices {
    let value = ind.next(price);
}
```

**Streaming (Python)**

```python
from quantwave import OrderFlowImbalance

ind = OrderFlowImbalance(10)
for price in prices:
    value = ind.next(price)
```

**Polars Batch (Python)**

```python
import polars as pl
import quantwave as qw

def apply_order_flow_imbalance(series: pl.Series) -> pl.Series:
    ind = qw.OrderFlowImbalance(10)
    return pl.Series([ind.next(float(v)) for v in series.to_list()])

df = (
    pl.read_csv('ohlcv.csv')
    .lazy()
    .with_columns(
        pl.col("close").map_batches(apply_order_flow_imbalance, return_dtype=pl.Float64).alias("order_flow_imbalance")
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

**Primary Source**: Cont, R., Kukanov, A., & Stoikov, S. (2014), Journal of Financial Econometrics 12(1), 47-88

**Implementation**: `quantwave-core/src/indicators/microstructure` (`OrderFlowImbalance` / `_METADATA`).

**Provenance**: Standards bulk upgrade 2026-12-11 IST — see `docs/DOCUMENTATION_STANDARDS.md`.
