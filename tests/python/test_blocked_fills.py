"""Python tests for direction-aware blocked fills (circuit-locked bars)."""

import polars as pl
import quantwave  # noqa: F401 - registers .bt
from quantwave.backtest import circuit_lock_columns


def test_circuit_lock_columns_helper_and_by_symbol():
    df = pl.DataFrame(
        {
            "timestamp": [0, 0, 1, 1, 2, 2],
            "symbol": ["A", "B", "A", "B", "A", "B"],
            "high": [100.0, 100.0, 105.0, 95.0, 108.0, 96.0],
            "low": [98.0, 98.0, 105.0, 95.0, 106.0, 94.0],
            "close": [100.0, 100.0, 105.0, 95.0, 107.0, 95.0],
        }
    )
    out = circuit_lock_columns(df, by="symbol")
    a = out.filter(pl.col("symbol") == "A")
    b = out.filter(pl.col("symbol") == "B")
    assert a["no_buy"].to_list() == [False, True, False]
    assert a["no_sell"].to_list() == [False, False, False]
    assert b["no_buy"].to_list() == [False, False, False]
    assert b["no_sell"].to_list() == [False, True, False]


def test_python_bt_blocked_fills_and_stops():
    df = pl.DataFrame(
        {
            "timestamp": [0, 1, 2, 3, 4, 5],
            "high": [100.0, 105.0, 118.0, 113.05, 91.0, 96.0],
            "low": [99.0, 105.0, 117.0, 113.05, 89.0, 94.0],
            "close": [100.0, 105.0, 118.0, 113.05, 90.0, 95.0],
            "signal": [1.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        }
    )
    locked = circuit_lock_columns(df)
    report = locked.lazy().bt.backtest_with_report(
        signal="signal",
        execution_delay="next_bar",
        commission_bps=0.0,
        slippage_bps=0.0,
        no_buy_col="no_buy",
        no_sell_col="no_sell",
    )
    assert report.trades["entry_price"].to_list() == [118.0]
    assert report.trades["exit_price"].to_list() == [90.0]
    assert report.blocked_orders.height == 2
    assert report.blocked_orders["reason"].to_list() == ["no_buy_entry", "no_sell_exit"]
    assert report.result.stats().blocked_orders_count == 2
    # Fixed 10-key metrics contract remains unchanged.
    assert len(report.metrics().keys()) == 10

    # Cancel policy: blocked entry on bar 1 suppresses entry until signal returns to 0.
    cancelled = locked.lazy().bt.backtest_with_report(
        signal="signal",
        execution_delay="next_bar",
        commission_bps=0.0,
        slippage_bps=0.0,
        no_buy_col="no_buy",
        no_sell_col="no_sell",
        blocked_entry_policy="cancel",
    )
    assert cancelled.trades.height == 0
    assert cancelled.blocked_orders.height == 1

    # Default off leaves results untouched and blocked_orders empty.
    default_report = df.lazy().bt.backtest_with_report(
        signal="signal",
        execution_delay="next_bar",
        commission_bps=0.0,
        slippage_bps=0.0,
    )
    assert default_report.trades["entry_price"].to_list() == [105.0]
    assert default_report.trades["exit_price"].to_list() == [113.05]
    assert default_report.blocked_orders.height == 0
    assert default_report.result.stats().blocked_orders_count is None


def test_python_portfolio_blocked_exit_keeps_capital_tied_up():
    df = pl.DataFrame(
        {
            "timestamp": [0, 0, 1, 1, 2, 2, 3, 3],
            "symbol": ["AAA", "BBB", "AAA", "BBB", "AAA", "BBB", "AAA", "BBB"],
            "close": [100.0, 100.0, 100.0, 100.0, 90.0, 100.0, 92.0, 100.0],
            "signal": [1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
            "no_buy": [False] * 8,
            "no_sell": [False, False, False, False, True, False, False, False],
        }
    )
    report = df.lazy().bt.portfolio_backtest(
        signal="signal",
        symbol_col="symbol",
        commission_bps=0.0,
        slippage_bps=0.0,
        no_buy_col="no_buy",
        no_sell_col="no_sell",
    )
    assert report.trades.height == 1
    assert report.trades["symbol"].to_list() == ["AAA"]
    assert report.blocked_orders.height == 1
    assert report.blocked_orders["symbol"].to_list() == ["AAA"]
    assert report.blocked_orders["reason"].to_list() == ["no_sell_exit"]
    port_cash = report.equity_curve.filter(pl.col("symbol").is_null())["cash"].to_list()
    assert port_cash[1] == 0.0
    assert port_cash[2] == 0.0
    assert port_cash[3] == 92_000.0
