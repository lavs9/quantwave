import math
import pytest
from quantwave import _portfolio


def test_kelly_portfolio_analytical_and_fractional():
    # mu = 0.08, var = 0.16 => unconstrained full Kelly = 0.50, half-Kelly = 0.25
    full = _portfolio.kelly_portfolio([0.08], [[0.16]])
    assert math.isclose(full["weights"][0], 0.50, abs_tol=1e-6)
    assert full["implied_drawdown_prob"] is None

    half = _portfolio.kelly_portfolio([0.08], [[0.16]], kelly_fraction=0.5)
    assert math.isclose(half["weights"][0], 0.25, abs_tol=1e-6)
    assert half["portfolio_volatility"] < full["portfolio_volatility"]


def test_kelly_drawdown_constraint_and_leverage():
    mean = [0.12, 0.08]
    cov = [[0.04, 0.01], [0.01, 0.03]]

    unconstrained = _portfolio.kelly_portfolio(mean, cov, max_leverage=4.0)
    constrained = _portfolio.kelly_portfolio(
        mean, cov, max_leverage=4.0, max_drawdown=0.15, drawdown_prob=0.05
    )

    assert constrained["gross_leverage"] < unconstrained["gross_leverage"]
    assert constrained["implied_drawdown_prob"] is not None
    assert constrained["implied_drawdown_prob"] <= 0.05 + 1e-4


def test_kelly_scenarios_long_only_and_bounds():
    returns = [
        [0.04, 0.01],
        [-0.02, 0.01],
        [0.05, 0.02],
        [0.03, -0.01],
        [-0.01, 0.02],
        [0.04, 0.01],
    ]
    res = _portfolio.kelly_scenarios(
        returns,
        max_leverage=1.0,
        long_only=True,
        max_drawdown=0.20,
        drawdown_prob=0.05,
    )
    assert all(w >= -1e-9 for w in res["weights"])
    assert res["gross_leverage"] <= 1.0 + 1e-6
    assert res["expected_growth_rate"] > 0.0


def test_kelly_error_handling():
    with pytest.raises(ValueError):
        _portfolio.kelly_portfolio([0.05], [[0.04]], kelly_fraction=1.5)
    with pytest.raises(ValueError):
        _portfolio.kelly_portfolio([0.05], [[0.04]], max_drawdown=1.2)
    with pytest.raises(ValueError):
        _portfolio.kelly_scenarios([[0.01, 0.02]])
