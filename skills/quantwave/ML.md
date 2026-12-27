# Causal ML & Neural Networks (`quantwave.ml` + `quantwave-nn`)

`quantwave` owns **framework-agnostic, zero-PyTorch** causal preprocessing and native Rust `KAN`/`TIN` primitives. Framework-specific PyTorch layers and training loops live in companion package **[`quantwave-nn`](https://github.com/lavs9/quantwave-nn)** (`pip install "quantwave-nn[torch]"`).

## Leakage-free pipeline checklist

1. **Split first** with `quantwave.feature_splits.purged_kfold` (with `t1` label horizons + `embargo`).
2. **Screen features on train prefix only** via `quantwave.feature_screener.screen_features(..., train_idx=fit_idx)`.
3. **Fit stateful normalizers causally and freeze before eval:**
   - `RollingZScore`, `RollingRobustMad`, `ExpandingScaler`: call `.batch(train_vals)` then `.freeze()` (switches to `eval` mode) before `.transform(val)`.
   - `RevIn`: normalize per window with `.normalize_window(w)` and save `(mean, std)` for `.denormalize_window()`.
4. **Build causal tensors** with `WindowedTensorBuilder` (`layout="bar_major"` for MLP/LSTM/Attention or `"channel_major"` for Conv1D), `StreamingWindowBuffer`, `build_multi_asset_tensor`, or `build_volume_bars`.
5. **Label targets carefully** using `quantwave.feature_labels` (`forward_returns`, `triple_barrier`, `atr_normalized_returns`, `meta_labels`, `sample_weights`). Keep label columns strictly in `y`, separate from input features.
6. **Monitor live drift** with `DriftMonitor.from_baseline(residuals, window_size=...)` (PELT changepoints + z-score status).

## PyTorch / Deep Learning (`quantwave-nn`)

Use `quantwave-nn` (`quantwave>=0.14.0`) instead of re-wrapping `quantwave.ml` by hand:
- **Autograd layers:** `LearnableEmaLayer`, `LearnableRsiLayer`, `LearnableMacdLayer`, `LearnableAtrLayer`, `LearnableBollingerLayer`, `LearnableKalmanLayer`, `FuzzyEncodingLayer`, `KanTorchAdapter` (+ JSON round-trip to pure-Rust/WASM serving).
- **Datasets:** `build_fold_data(..., strict_causal_prefix=True)`, `build_all_folds`, `make_dataloaders`, `DriftTriggeredRetrainer`.
- **Causal models:** `MlpNet`, left-padded `Conv1dNet`, `LstmNet`, `CausalMHAttentionNet`, `TinStemNet`, batched `RegimeGatedEnsemble`.
- **Benchmark CLI:** `python -m quantwave_nn.benchmark --data ohlcv.parquet` (reports accuracy, MSE, `PSR`, `DSR`, `PBO`).
