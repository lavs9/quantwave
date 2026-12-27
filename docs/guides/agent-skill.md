# Agent Skill

!!! tip "Short answer"
    QuantWave ships an **agent skill** under `skills/quantwave/` — packaged instructions
    that teach coding agents how to use QuantWave correctly and avoid **silent** numeric
    traps (wrong-but-plausible numbers with no error).

## Install

Copy `skills/quantwave/` into your project's skills directory:

```bash
git clone --depth 1 https://github.com/lavs9/quantwave /tmp/quantwave
mkdir -p skills
cp -r /tmp/quantwave/skills/quantwave skills/
```

Point your agent tool at `skills/quantwave/` (or copy it to your tool's global skills folder).

## What's inside

| File | Contents |
|------|----------|
| `SKILL.md` | Workflow steps, surface-selection table, discovery quick reference, and branch pointers |
| `PITFALLS.md` | Live silent numeric traps verified against QuantWave `0.14.0` |
| `BACKTEST.md` | `.bt` input contract, `signal_type`, `execution_delay="next_bar"`, output schema, `PSR`/`DSR`/`PBO`, Kelly |
| `ML.md` | Causal `quantwave.ml` pipeline (`RevIn`, `RollingZScore`, `DriftMonitor`) and companion `quantwave-nn` |
| `scripts/check_usage.py` | Standalone AST linter for the live silent anti-patterns (no dependencies) |

## Linting your own code

```bash
python skills/quantwave/scripts/check_usage.py strategy.py
```

Exit code is `0` when clean and `1` when findings exist, so it drops directly into CI or a pre-commit hook.

## Traps covered (`PITFALLS.md`)

1. Unsized single-symbol `signal=1` holds **1 unit**, not equity
2. Undefined ratios (`profit_factor`, `sortino_ratio`, `calmar_ratio`, `sharpe_ratio`) return **`NaN`** — check `num_trades` first
3. `roc` is x100; `rocp` is the fraction
4. `stddev` is population (`ddof=0`); pandas `.std()` is sample (`ddof=1`)
5. `execution_delay="same_bar"` is optimistic (default is `"next_bar"`)
6. `hmm_bull_bear` requires returns (raises on price-scale input) and emits states `{1, 2}`
7. Multi-symbol frames require `["timestamp", "symbol"]` sort order
8. Warmup is `NaN`, not `null` (`drop_nulls()` leaves it intact; trim indicators before comparison signals)
9. Metrics and stop parameters are positive fractions (`max_drawdown_pct=0.10` = 10% decline)
10. Plugins are stateless; streaming instances are stateful and per-symbol
11. Parameter names follow lineage (`timeperiod` vs `period`)
12. Unsupported behaviors (live broker routing, intra-trade resizing, `order_backtest` pyramiding)

## Related

- [Plugin vs `.ta`](plugin_vs_ta.md) — choosing an integration surface
- [Backtest Output Contract](backtest/output-contract.md) — the authoritative schema
- [ML Features](ml_features.md) — causal preprocessing & `quantwave-nn`
- [llms.txt](../llms.txt) — canonical page index for AI crawlers
