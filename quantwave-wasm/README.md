# `@quantwave/wasm`

WebAssembly (`wasm-bindgen`) bindings for [QuantWave](https://github.com/lavs9/quantwave)'s `quantwave-core` streaming indicators (`Next<T>`), enabling bit-identical technical analysis in browsers and Node.js with zero Python or server runtime.

Ships **201 bound streaming indicators** (21 curated chart indicators + 180 code-generated wrappers from `quantwave-core`) plus **242 runtime metadata entries** (`pane: "overlay" | "subpane"`, `inputs`, `outputs`, `warmup`, default `params`, `wasmClass`) at **~218 KiB gzipped** (strict 512 KiB budget).

For **TradingView Lightweight Charts**, **uPlot**, and **ECharts** adapters, runnable examples, integration recipes, benchmarks, and agent skills, see companion repo **[`quantwave-charts`](https://github.com/lavs9/quantwave-charts)** ([`@quantwave/charts` on npm](https://www.npmjs.com/package/@quantwave/charts)).

## Install

```bash
npm install @quantwave/wasm
# Optional charting adapters:
npm install @quantwave/charts
```

## Quick Start (Bundler target: Vite / Webpack / esbuild)

```js
import { SuperTrend, Rsi, Macd, metadata, indicatorCount } from "@quantwave/wasm";

// Batch historical candles via Float64Array (zero per-bar JS<->WASM overhead)
const st = new SuperTrend(10, 3.0);
try {
  const flat = st.evalBatch(highs, lows, closes); // [val0, dir0, val1, dir1, ...]
  const stride = SuperTrend.outputCount(); // 2

  // Live intra-candle preview without mutating committed state
  const preview = st.preview(liveHigh, liveLow, liveClose);
  const committed = st.next(closeHigh, closeLow, closeClose);

  // Reset back to constructor defaults
  st.reset();
} finally {
  st.free();
}

// Runtime metadata for auto-placing indicators on overlay vs subpane charts
console.log(indicatorCount(), JSON.parse(metadata()));
```

> **Note:** The npm package is built with `wasm-pack --target bundler`, so there is no default `init()` export. With Vite, enable [`vite-plugin-wasm`](https://www.npmjs.com/package/vite-plugin-wasm) and `build: { target: "esnext" }`. For raw Node.js usage, build `--target nodejs` via `./scripts/test_wasm.sh`.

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
