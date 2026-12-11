import math
import polars as pl
import quantwave  # noqa: F401 - registers pl.Expr.ta


def test_microstructure_polars_plugins():
    n = 40
    closes = [100.0 + (0.5 if i % 2 == 0 else -0.2) + 0.1 * i for i in range(n)]
    volumes = [500.0 + 25.0 * (i % 5) for i in range(n)]
    bids = [c - 0.5 for c in closes]
    asks = [c + 0.5 for c in closes]
    bid_sizes = [100.0 + 10.0 * (i % 4) for i in range(n)]
    ask_sizes = [120.0 - 5.0 * (i % 3) for i in range(n)]

    df = pl.DataFrame(
        {
            "close": closes,
            "volume": volumes,
            "bid": bids,
            "ask": asks,
            "bid_size": bid_sizes,
            "ask_size": ask_sizes,
        }
    )

    out = df.select(
        [
            pl.col("close").ta.vpin("volume", bucket_size=500.0, n_buckets=5).alias("vpin"),
            pl.col("close").ta.amihud_illiquidity("volume", timeperiod=5).alias("amihud"),
            pl.col("close").ta.roll_spread(timeperiod=5).alias("roll"),
            pl.col("close").ta.kyle_lambda("volume", timeperiod=5).alias("kyle"),
            pl.col("bid").ta.microprice("ask", "bid_size", "ask_size").alias("microprice"),
            pl.col("bid")
            .ta.order_flow_imbalance("ask", "bid_size", "ask_size", timeperiod=5)
            .alias("ofi"),
            pl.col("close").ta.volume_clocked_ema("volume", timeperiod=5).alias("vc_ema"),
        ]
    )

    assert out.shape == (n, 7)

    # Check tail values are finite and bounded where expected
    vpin_tail = out["vpin"][-1]
    assert math.isfinite(vpin_tail) and 0.0 <= vpin_tail <= 1.0

    amihud_tail = out["amihud"][-1]
    assert math.isfinite(amihud_tail) and amihud_tail > 0.0

    roll_tail = out["roll"][-1]
    assert math.isfinite(roll_tail) and roll_tail >= 0.0

    kyle_tail = out["kyle"][-1]
    assert math.isfinite(kyle_tail)

    mp0 = out["microprice"][0]
    expected_mp0 = (bids[0] * ask_sizes[0] + asks[0] * bid_sizes[0]) / (
        bid_sizes[0] + ask_sizes[0]
    )
    assert math.isclose(mp0, expected_mp0, rel_tol=1e-12)

    ofi_tail = out["ofi"][-1]
    assert math.isfinite(ofi_tail)

    vc_tail = out["vc_ema"][-1]
    assert math.isfinite(vc_tail) and min(closes) <= vc_tail <= max(closes)
