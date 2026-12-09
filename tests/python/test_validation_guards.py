import math
import random

import pytest
from quantwave import _backtest


def test_psr_and_dsr_monotonicity():
    rng = random.Random(42)
    returns = [0.002 + 0.01 * rng.gauss(0.0, 1.0) for _ in range(252)]

    psr_low_bench = _backtest.probabilistic_sharpe_ratio(returns, benchmark_sr=0.0)
    psr_high_bench = _backtest.probabilistic_sharpe_ratio(returns, benchmark_sr=0.5)

    assert 0.5 < psr_low_bench["psr"] <= 1.0
    assert psr_low_bench["psr"] > psr_high_bench["psr"]
    assert psr_low_bench["n_observations"] == 252
    assert math.isfinite(psr_low_bench["skewness"])
    assert math.isfinite(psr_low_bench["kurtosis"])

    dsr_few = _backtest.deflated_sharpe_ratio(returns, n_trials=5, sr_variance=0.02)
    dsr_many = _backtest.deflated_sharpe_ratio(returns, n_trials=500, sr_variance=0.02)

    assert dsr_few["n_trials"] == 5
    assert dsr_many["n_trials"] == 500
    assert dsr_few["sr_threshold"] < dsr_many["sr_threshold"]
    assert dsr_few["dsr"] > dsr_many["dsr"]


def test_pbo_distinguishes_true_edge_from_noise():
    rng = random.Random(123)
    n_obs = 160

    # Strategy 0 has a genuine positive drift; others are zero-mean noise.
    edge_trials = [[0.004 + 0.01 * rng.gauss(0.0, 1.0) for _ in range(n_obs)]]
    for _ in range(7):
        edge_trials.append([0.01 * rng.gauss(0.0, 1.0) for _ in range(n_obs)])

    res_edge = _backtest.probability_of_backtest_overfitting(edge_trials, n_blocks=8)
    assert res_edge["n_blocks"] == 8
    assert res_edge["n_trials"] == 8
    assert res_edge["n_splits"] == 70  # C(8, 4)
    assert 0.0 <= res_edge["pbo"] < 0.25

    # Pure noise trials should have higher overfitting probability.
    noise_trials = [
        [0.01 * rng.gauss(0.0, 1.0) for _ in range(n_obs)] for _ in range(12)
    ]
    res_noise = _backtest.probability_of_backtest_overfitting(noise_trials, n_blocks=8)
    assert 0.0 <= res_noise["pbo"] <= 1.0
    assert res_noise["pbo"] > res_edge["pbo"]


def test_purged_kfold_removes_overlapping_and_embargoed_samples():
    # 20 samples, each spanning 3 bars: [i, i + 2]
    spans = [(i, i + 2) for i in range(20)]
    folds = _backtest.purged_kfold_splits(spans, n_splits=4, embargo_pct=0.10)

    assert len(folds) == 4
    for fold in folds:
        test_set = set(fold["test_indices"])
        train_set = set(fold["train_indices"])
        assert test_set.isdisjoint(train_set)

        t_min = min(spans[idx][0] for idx in test_set)
        t_max = max(spans[idx][1] for idx in test_set)
        test_end = max(test_set) + 1
        embargo_len = math.ceil(len(spans) * 0.10)  # 2 samples

        for idx in train_set:
            s, e = spans[idx]
            # No overlap with test span [t_min, t_max]
            assert e < t_min or s > t_max
            # Outside post-test embargo window [test_end, test_end + embargo_len)
            assert not (test_end <= idx < test_end + embargo_len)

        assert fold["purged_count"] > 0 or fold["embargoed_count"] > 0


def test_validation_error_handling():
    with pytest.raises(ValueError):
        _backtest.probabilistic_sharpe_ratio([0.01, 0.02], benchmark_sr=0.0)
    with pytest.raises(ValueError):
        _backtest.deflated_sharpe_ratio([0.01] * 10, n_trials=0, sr_variance=0.01)
    with pytest.raises(ValueError):
        _backtest.probability_of_backtest_overfitting([[0.01] * 32], n_blocks=8)
    with pytest.raises(ValueError):
        _backtest.purged_kfold_splits([(0, 1)] * 5, n_splits=1, embargo_pct=0.01)
