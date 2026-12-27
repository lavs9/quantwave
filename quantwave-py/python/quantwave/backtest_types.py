from __future__ import annotations

from dataclasses import dataclass

@dataclass(frozen=True)
class PerformanceMetrics:
    """Performance metrics from a backtest.
    
    All return-like fields (total_return, cagr, max_drawdown_pct) are expressed
    as fractions, not percentages (e.g., 0.05 = 5%).
    `max_drawdown_pct` is always a positive fraction.

    `sortino_ratio` and `profit_factor` are ``nan`` when undefined — no negative
    bar returns, or no losing trades, leaves their denominator empty.
    ``nan`` means "no value", not "infinitely good"; test with
    ``math.isnan(x)``, never ``x == float("nan")``, which is always False.

    These 10 fields are a stable, test-enforced contract and will never gain or
    lose members. Ratio fields are statistically meaningless below ~30 trades —
    call ``report.diagnostics()`` for the thin-sample warning surface.
    """
    total_return: float
    cagr: float
    sharpe_ratio: float
    sortino_ratio: float
    max_drawdown_pct: float
    win_rate: float
    profit_factor: float
    num_trades: int
    avg_trade_pnl: float
    final_equity: float

    def as_dict(self) -> dict[str, float]:
        """Convert to dictionary for backwards compatibility."""
        from dataclasses import asdict
        return asdict(self)
        
    def keys(self):
        return self.as_dict().keys()

    def __getitem__(self, key: str):
        return getattr(self, key)

    def __contains__(self, key: object) -> bool:
        # Without this, ``"x" in metrics`` falls back to integer-index iteration
        # via __getitem__ (getattr(self, 0)) and raises TypeError.
        return isinstance(key, str) and key in self.as_dict()

    def __iter__(self):
        return iter(self.keys())

@dataclass(frozen=True)
class BacktestStats:
    """Core summary statistics from a backtest run."""
    initial_cash: float
    final_equity: float
    net_pnl: float
    num_trades: int
    total_return: float
    num_symbols: int | None = None
    portfolio_mode: str | None = None
    blocked_orders_count: int | None = None
    
    def as_dict(self) -> dict[str, float]:
        """Convert to dictionary for backwards compatibility."""
        from dataclasses import asdict
        return asdict(self)
        
    def keys(self):
        return self.as_dict().keys()

    def __getitem__(self, key: str):
        return getattr(self, key)

    def __contains__(self, key: object) -> bool:
        return isinstance(key, str) and key in self.as_dict()

    def __iter__(self):
        return iter(self.keys())
