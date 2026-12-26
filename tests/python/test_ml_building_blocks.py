"""Tests for quantwave-32no building blocks (.2 through .6)."""

import math

import numpy as np
import polars as pl
import pytest

from quantwave.feature_labels import (
    atr_normalized_returns,
    meta_labels,
    sample_weights,
)
from quantwave.feature_screener import estimate_seq_len, screen_features
from quantwave.ml import (
    DriftMonitor,
    FuzzyEncoder,
    StreamingWindowBuffer,
    WindowedTensorBuilder,
    build_multi_asset_tensor,
    build_volume_bars,
    cyclical_encode,
    cyclical_session_encoding,
    normalize_regime_probs,
    phase_encoding,
    route_regime_experts,
    sinusoidal_position_encoding,
)


def test_windowing_and_encodings_parity():
    rows = [1.0, 10.0, 2.0, 20.0, 3.0, 30.0, 4.0, 40.0]
    for layout in ("bar_major", "channel_major"):
        builder = WindowedTensorBuilder(seq_len=3, num_features=2, layout=layout)
        data, shape, mask = builder.build(rows)
        assert shape == (2, 3, 2) if layout == "bar_major" else (2, 2, 3)
        assert mask == [True, True]

        stream = StreamingWindowBuffer(seq_len=3, num_features=2, layout=layout)
        got_windows = []
        for i in range(4):
            if stream.push(rows[i * 2 : (i + 1) * 2]):
                win, valid = stream.window()
                assert valid is True
                got_windows.extend(win)
        assert got_windows == data

    s0, c0 = cyclical_encode(0.0, 1440.0)
    s1, c1 = cyclical_encode(1440.0, 1440.0)
    assert s0 == pytest.approx(s1, abs=1e-12)
    assert c0 == pytest.approx(c1, abs=1e-12)
    sess = cyclical_session_encoding(360.0, 2.0)
    assert len(sess) == 4
    ps, pc = phase_encoding(0.7)
    assert ps * ps + pc * pc == pytest.approx(1.0, abs=1e-12)
    pe = sinusoidal_position_encoding(6, 4)
    assert len(pe) == 24


def test_feature_screener_and_scale_invariant_labels():
    rng = np.random.default_rng(7)
    n = 120
    sig = rng.normal(size=n)
    dup = sig + rng.normal(scale=0.01, size=n)
    noise = rng.normal(size=n)
    target = np.roll(sig, 3)
    target[:3] = 0.0

    df = pl.DataFrame(
        {
            "close": np.linspace(100.0, 130.0, n),
            "atr": np.full(n, 2.0),
            "sig": sig,
            "dup": dup,
            "noise": noise,
            "target": target,
            "side": [1 if i % 2 == 0 else -1 for i in range(n)],
            "label": [1 if i % 3 == 0 else (-1 if i % 3 == 1 else 0) for i in range(n)],
        }
    )

    screened = screen_features(
        df,
        ["sig", "dup", "noise"],
        "target",
        train_idx=list(range(80)),
        method="spearman",
        max_collinearity=0.85,
    )
    assert len(screened["dropped_collinear"]) >= 1

    lag = estimate_seq_len(
        df, ["sig", "noise"], "target", max_lag=10, threshold=0.3, train_idx=list(range(100))
    )
    assert lag["recommended_seq_len"] >= 4

    out = atr_normalized_returns(df, horizons=(2,), price="close", atr_col="atr")
    assert "fwd_atr_ret_2" in out.columns
    assert out["fwd_atr_ret_2"][0] is not None

    ml = meta_labels(df, side_col="side", barrier_label_col="label")
    assert ml["meta_label"][0] == 1

    weights = sample_weights([1, 1, 1, -1, None])
    assert weights[-1] == 0.0
    valid_w = weights[:-1]
    assert sum(valid_w) / len(valid_w) == pytest.approx(1.0, abs=1e-12)


def test_fuzzy_drift_and_multi_asset_volume_bars():
    rsi = FuzzyEncoder.rsi()
    assert rsi.term_names() == ["oversold", "neutral", "overbought"]
    assert rsi.encode(15.0) == [1.0, 0.0, 0.0]
    custom = FuzzyEncoder.from_terms([("mid", "gaussian", [0.0, 1.0])])
    assert custom.encode(0.0)[0] == pytest.approx(1.0, abs=1e-12)
    assert math.isfinite(custom.derivatives(0.5)[0])

    assert normalize_regime_probs([2.0, 2.0]) == pytest.approx([0.5, 0.5])
    assert route_regime_experts([3.0, 1.0], [10.0, 20.0]) == pytest.approx(12.5)

    baseline = [0.05 if i % 2 == 0 else -0.05 for i in range(40)]
    mon = DriftMonitor.from_baseline(baseline, window_size=12, warn_z=2.5, drift_z=4.0)
    assert any(mon.update(1.5)["status"] == "drift" for _ in range(16))

    a0 = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]
    a1 = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0]
    _, shape, mask = build_multi_asset_tensor([a0, a1], seq_len=2, num_features=2)
    assert shape == (2, 2, 2, 2)
    assert mask == [True, True]

    bars = build_volume_bars([100.0, 102.0, 104.0], [60.0, 90.0, 50.0], 100.0)
    assert len(bars) == 2
    assert bars[0]["vwap"] == pytest.approx(100.8, abs=1e-12)
