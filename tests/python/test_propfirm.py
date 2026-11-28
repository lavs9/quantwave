"""Tests for quantwave.propfirm (prop-firm challenge Monte Carlo simulator).

Covers: an obviously-passing trade set (high pass_probability, tight CI),
an obviously-failing trade set (low pass_probability, mostly max_drawdown
breach reason), differentiable "static" vs "trailing" rule-set behavior on
a synthetic dip-recover-dip trade sequence, the minimum-simulations guard,
and a zero-trades case that doesn't crash.

Follows tests/python/test_research.py's structure/conventions: a tiny fake
"report" object exposing report.result.trades (the same access pattern
`propfirm.py` documents reusing from `robustness.py`/`monte_carlo.rs`),
built directly as a Polars DataFrame rather than running a full backtest,
so these tests are fast and don't depend on the Rust extension being built.
"""

import pytest

polars = pytest.importorskip("polars")
pl = polars

from quantwave import propfirm


# ---------------------------------------------------------------------------
# Fake report helper: report.result.trades, matching the real
# BacktestReport.result.trades access pattern.
# ---------------------------------------------------------------------------


class _FakeResult:
    def __init__(self, trades: pl.DataFrame):
        self.trades = trades


class _FakeReport:
    def __init__(self, trades: pl.DataFrame):
        self.result = _FakeResult(trades)


def _make_report(pnls: list[float], day_spacing_seconds: int = 86400) -> _FakeReport:
    """Build a fake report with `n` trades, each on its own UTC day
    (spaced `day_spacing_seconds` apart) so daily-loss grouping is trivial
    unless a test wants same-day trades (pass day_spacing_seconds=0)."""
    n = len(pnls)
    base_ts = 1_700_000_000  # arbitrary fixed epoch anchor
    entry_ts = [base_ts + i * day_spacing_seconds for i in range(n)]
    exit_ts = [ts + 3600 for ts in entry_ts]  # exits 1h after entry, same day
    trades = pl.DataFrame(
        {
            "pnl_net": pnls,
            "entry_ts": entry_ts,
            "exit_ts": exit_ts,
        }
    )
    return _FakeReport(trades)


# ---------------------------------------------------------------------------
# Obviously-passing case.
# ---------------------------------------------------------------------------


def test_obviously_passing_trades_high_pass_probability_tight_ci():
    # 30 trades, all solidly positive, target reached well before exhausting
    # the trade list in almost any ordering.
    pnls = [2000.0] * 30
    report = _make_report(pnls)
    result = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,  # +10,000 = 5 winning trades
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        n_simulations=1000,
        block_size=5,
        seed=42,
    )
    assert result["computed"] is True
    assert result["pass_probability"] == pytest.approx(1.0)
    assert result["pass_ci_low"] > 0.99
    # tight CI: high - low small
    assert (result["pass_ci_high"] - result["pass_ci_low"]) < 0.02
    assert result["breach_breakdown"]["max_drawdown"] == pytest.approx(0.0)
    assert result["breach_breakdown"]["daily_loss"] == pytest.approx(0.0)


# ---------------------------------------------------------------------------
# Obviously-failing case.
# ---------------------------------------------------------------------------


def test_obviously_failing_trades_low_pass_probability_max_drawdown_reason():
    # Large negative PnLs immediately breach a 10% static drawdown floor.
    pnls = [-15000.0] * 10 + [100.0] * 20
    report = _make_report(pnls)
    result = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.50,  # loosen daily-loss so drawdown dominates
        n_simulations=1000,
        block_size=5,
        seed=7,
    )
    assert result["computed"] is True
    assert result["pass_probability"] < 0.05
    assert result["breach_breakdown"]["max_drawdown"] > 0.9


# ---------------------------------------------------------------------------
# Static vs trailing differentiation.
# ---------------------------------------------------------------------------


def test_trailing_stricter_than_static_on_dip_recover_dip_path():
    # A trade sequence that: dips ~8% (survives a 10% floor), recovers to a
    # NEW high well above initial balance, then dips ~8% again *from that
    # new high*. Under "static" the floor never moves, so both dips (8% off
    # the fixed 100k baseline) survive a 10% max_drawdown. Under "trailing"
    # the floor re-anchors to the new peak after the recovery, so the
    # second ~8%-of-peak dip can be a materially larger dollar drawdown
    # relative to the (higher) peak and is more likely to breach.
    pnls = [
        -2000.0, -2000.0, -2000.0, -2000.0,  # -8,000 (8% dip from 100k)
        3000.0, 3000.0, 3000.0, 3000.0, 3000.0, 3000.0,  # +18,000 -> new peak 110k
        -3500.0, -3500.0, -3500.0, -3500.0,  # -14,000 from the 110k peak (~12.7% of peak)
    ]
    report = _make_report(pnls)

    common = dict(
        initial_balance=100_000.0,
        profit_target_pct=0.50,  # unreachably high -- force drawdown/ran-out outcomes only
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.90,  # effectively disable daily-loss so DD dominates
        n_simulations=2000,
        block_size=4,
        seed=11,
    )

    static_result = propfirm.simulate_prop_firm_challenge(
        report, rule_set="static", **common
    )
    trailing_result = propfirm.simulate_prop_firm_challenge(
        report, rule_set="trailing", **common
    )

    assert static_result["computed"] is True
    assert trailing_result["computed"] is True
    # Trailing's drawdown floor only ever moves up from static's fixed
    # floor, so trailing should breach at least as often (and, on this
    # constructed path, strictly more often).
    assert (
        trailing_result["breach_breakdown"]["max_drawdown"]
        >= static_result["breach_breakdown"]["max_drawdown"]
    )
    assert (
        trailing_result["breach_breakdown"]["max_drawdown"]
        > static_result["breach_breakdown"]["max_drawdown"]
    )


# ---------------------------------------------------------------------------
# Minimum-simulations guard.
# ---------------------------------------------------------------------------


def test_min_simulations_guard_refuses_tiny_n():
    pnls = [500.0, -300.0, 800.0, -200.0]
    report = _make_report(pnls)
    result = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        n_simulations=50,  # below the 100 guard
        seed=1,
    )
    assert result["n_simulations"] == 50
    assert result["computed"] is False
    assert result["pass_probability"] is None
    assert result["pass_ci_low"] is None
    assert result["pass_ci_high"] is None
    assert result["breach_breakdown"] is None
    assert result["trades_to_outcome"] is None


def test_min_simulations_guard_boundary_100_is_accepted():
    pnls = [500.0, -300.0, 800.0, -200.0, 100.0]
    report = _make_report(pnls)
    result = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="trailing",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        n_simulations=100,
        seed=1,
    )
    assert result["computed"] is True


# ---------------------------------------------------------------------------
# Zero-trades case.
# ---------------------------------------------------------------------------


def test_zero_trades_does_not_crash():
    report = _make_report([])
    result = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        n_simulations=1000,
        seed=1,
    )
    assert result["computed"] is False
    assert result["pass_probability"] is None


def test_invalid_rule_set_raises():
    report = _make_report([100.0, -50.0])
    with pytest.raises(ValueError):
        propfirm.simulate_prop_firm_challenge(
            report,
            rule_set="bogus",
            initial_balance=100_000.0,
            profit_target_pct=0.10,
            max_drawdown_pct=0.10,
            max_daily_loss_pct=0.05,
            n_simulations=1000,
        )


# ---------------------------------------------------------------------------
# Determinism / seeding.
# ---------------------------------------------------------------------------


def test_deterministic_with_seed():
    pnls = [200.0, -150.0, 300.0, -100.0, 50.0, -400.0, 600.0, -200.0] * 4
    report = _make_report(pnls)
    kwargs = dict(
        rule_set="trailing",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        n_simulations=500,
        block_size=6,
        seed=99,
    )
    a = propfirm.simulate_prop_firm_challenge(report, **kwargs)
    b = propfirm.simulate_prop_firm_challenge(report, **kwargs)
    assert a == b


# ---------------------------------------------------------------------------
# trades_to_outcome sanity.
# ---------------------------------------------------------------------------


def test_trades_to_outcome_percentiles_ordered():
    pnls = [200.0, -150.0, 300.0, -100.0, 50.0, -400.0, 600.0, -200.0] * 5
    report = _make_report(pnls)
    result = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.20,
        max_drawdown_pct=0.15,
        max_daily_loss_pct=0.10,
        n_simulations=500,
        block_size=6,
        seed=3,
    )
    assert result["computed"] is True
    tto = result["trades_to_outcome"]
    assert tto["p5"] <= tto["median"] <= tto["p95"]


# ---------------------------------------------------------------------------
# Phase 2: trailing lock-at-breakeven, consistency/winning-days, EV, presets,
# sensitivity analysis.
# ---------------------------------------------------------------------------


def test_trailing_lock_at_breakeven_less_strict_than_unconstrained_trailing():
    # Climb +20% (to 120k), then pull back -12k (10% of 120k -> 108k).
    # Unconstrained trailing (10% DD): floor at 120k * 0.90 = 108k -> breaches!
    # Lock-at-breakeven trailing: floor caps at initial_balance = 100k -> survives!
    pnls = [4000.0] * 5 + [-3000.0] * 4 + [2000.0] * 10
    report = _make_report(pnls)
    common = dict(
        rule_set="trailing",
        initial_balance=100_000.0,
        profit_target_pct=0.25,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.90,
        n_simulations=1000,
        block_size=4,
        seed=17,
    )
    unconstrained = propfirm.simulate_prop_firm_challenge(
        report, trailing_lock_at_breakeven=False, **common
    )
    locked = propfirm.simulate_prop_firm_challenge(
        report, trailing_lock_at_breakeven=True, **common
    )
    assert locked["pass_probability"] > unconstrained["pass_probability"]
    assert (
        locked["breach_breakdown"]["max_drawdown"]
        <= unconstrained["breach_breakdown"]["max_drawdown"]
    )


def test_min_winning_days_gates_single_day_pass():
    # All 10 trades on the SAME UTC day (day_spacing_seconds=0), hitting +20k total.
    # With min_winning_days=0 it passes; with min_winning_days=3 it cannot pass (1 day).
    report_same_day = _make_report([2000.0] * 10, day_spacing_seconds=0)
    res_no_gate = propfirm.simulate_prop_firm_challenge(
        report_same_day,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.50,
        n_simulations=200,
        min_winning_days=0,
        seed=5,
    )
    res_gated = propfirm.simulate_prop_firm_challenge(
        report_same_day,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.50,
        n_simulations=200,
        min_winning_days=3,
        seed=5,
    )
    assert res_no_gate["pass_probability"] == pytest.approx(1.0)
    assert res_gated["pass_probability"] == pytest.approx(0.0)
    assert res_gated["breach_breakdown"]["ran_out_without_outcome"] == pytest.approx(1.0)


def test_consistency_rule_max_single_day_profit_share():
    # One massive +12k trade on day 0, rest tiny +100 trades on distinct days.
    # Day 0 represents > 90% of total profit -> fails a 0.40 consistency rule.
    pnls = [12_000.0] + [100.0] * 10
    report = _make_report(pnls, day_spacing_seconds=86400)
    res_loose = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.50,
        n_simulations=200,
        block_size=1,
        seed=12,
    )
    res_consistent = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.50,
        n_simulations=200,
        block_size=1,
        max_single_day_profit_share=0.40,
        seed=12,
    )
    assert res_consistent["pass_probability"] < res_loose["pass_probability"]


def test_economics_expected_attempts_and_net_ev():
    # Guaranteed pass (p = 1.0) -> expected_attempts = 1.0, expected_total_fees = fee
    report = _make_report([2500.0] * 10)
    res_refund = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        n_simulations=200,
        challenge_fee=500.0,
        profit_split=0.80,
        fee_refunded_on_pass=True,
        seed=42,
    )
    econ = res_refund["economics"]
    assert econ is not None
    assert econ["expected_attempts"] == pytest.approx(1.0)
    assert econ["expected_total_fees"] == pytest.approx(500.0)
    assert econ["gross_target_payout"] == pytest.approx(8000.0)
    assert econ["expected_net_ev"] == pytest.approx(8000.0)

    res_no_refund = propfirm.simulate_prop_firm_challenge(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        n_simulations=200,
        challenge_fee=500.0,
        profit_split=0.80,
        fee_refunded_on_pass=False,
        seed=42,
    )
    assert res_no_refund["economics"]["expected_net_ev"] == pytest.approx(7500.0)


def test_presets_and_sensitivity_sweep():
    report = _make_report([1500.0, -500.0, 2000.0, -400.0, 1200.0] * 6)
    ftmo = propfirm.simulate_prop_firm_preset(report, "ftmo_100k", n_simulations=200, seed=7)
    assert ftmo["preset"] == "ftmo_100k"
    assert ftmo["computed"] is True
    assert ftmo["economics"]["challenge_fee"] == pytest.approx(540.0)

    with pytest.raises(ValueError):
        propfirm.simulate_prop_firm_preset(report, "unknown_firm")

    sweep = propfirm.prop_firm_sensitivity(
        report,
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        param_name="profit_target_pct",
        values=[0.05, 0.10, 0.25],
        n_simulations=200,
        seed=7,
    )
    assert len(sweep) == 3
    assert [row["param_value"] for row in sweep] == [0.05, 0.10, 0.25]
    # Higher profit target cannot increase pass probability
    assert sweep[0]["pass_probability"] >= sweep[1]["pass_probability"] >= sweep[2]["pass_probability"]

    with pytest.raises(ValueError):
        propfirm.prop_firm_sensitivity(
            report,
            rule_set="static",
            initial_balance=100_000.0,
            profit_target_pct=0.10,
            max_drawdown_pct=0.10,
            max_daily_loss_pct=0.05,
            param_name="bogus_param",
            values=[1, 2],
        )


def test_phase2_parameter_validation():
    report = _make_report([100.0, -50.0])
    base = dict(
        rule_set="static",
        initial_balance=100_000.0,
        profit_target_pct=0.10,
        max_drawdown_pct=0.10,
        max_daily_loss_pct=0.05,
        n_simulations=200,
    )
    with pytest.raises(ValueError):
        propfirm.simulate_prop_firm_challenge(report, min_winning_days=-1, **base)
    with pytest.raises(ValueError):
        propfirm.simulate_prop_firm_challenge(report, max_single_day_profit_share=1.5, **base)
    with pytest.raises(ValueError):
        propfirm.simulate_prop_firm_challenge(report, challenge_fee=-10.0, **base)
    with pytest.raises(ValueError):
        propfirm.simulate_prop_firm_challenge(report, profit_split=0.0, **base)
