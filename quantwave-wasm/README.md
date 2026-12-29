# quantwave-wasm

WebAssembly (`wasm-bindgen`) bindings for [QuantWave](https://github.com/lavs9/quantwave)'s `quantwave-core` streaming indicators (`Next<T>`), enabling bit-identical technical analysis in browsers and Node.js with zero Python or server runtime.

Ships **201 bound streaming indicators** (21 curated chart indicators + 180 code-generated wrappers from `quantwave-core`) plus **242 runtime metadata entries** (`pane: "overlay" | "subpane"`, `inputs`, `outputs`, `warmup`, default `params`, `wasmClass`) at **~220 KiB gzipped** (strict 512 KiB budget).

## Quick Start

```js
import init, { SuperTrend, Rsi, Macd, metadata, indicatorCount } from "quantwave-wasm";

await init();

// Batch historical candles via Float64Array (zero per-bar JS<->WASM overhead)
const st = new SuperTrend(10, 3.0);
const flat = st.evalBatch(highs, lows, closes); // [val0, dir0, val1, dir1, ...]
const stride = SuperTrend.outputCount(); // 2

// Live intra-candle preview without mutating committed state
const preview = st.preview(liveHigh, liveLow, liveClose);
const committed = st.next(closeHigh, closeLow, closeClose);

// Reset back to constructor defaults
st.reset();

// Runtime metadata for auto-placing indicators on overlay vs subpane charts
console.log(indicatorCount(), JSON.parse(metadata()));
```

## API Surface

Every indicator wrapper exposes:
- `new(...)` — constructor matching `quantwave-core`
- `next(...)` — advance state by one bar
- `preview(...)` — evaluate an in-progress candle via `Clone` without mutating state
- `reset()` — reinitialize from the stored constructor arguments
- `evalBatch(...Float64Array)` — advance over historical `Float64Array` buffers returning a flat `Float64Array` (throws on mismatched slice lengths)
- `static outputCount()` — number of `f64` outputs per bar (fixed-output indicators)

Top-level helpers:
- `metadata()` — compact JSON array of all 242 registered indicators
- `indicatorCount()` — number of entries returned by `metadata()`
- `harmonicKindName(code)` — name lookup for `HarmonicScanner` pattern codes

## Regenerating Bindings

```bash
python3 scripts/generate_wasm_bindings.py
python3 scripts/generate_wasm_bindings.py --check
```

## Building & Testing

```bash
./scripts/test_wasm.sh
```
