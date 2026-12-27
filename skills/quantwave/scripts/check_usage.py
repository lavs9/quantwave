#!/usr/bin/env python3
"""Static-lint a Python file for live QuantWave 0.14.0 silent anti-patterns.

Every finding maps to a numbered entry in PITFALLS.md. Exit codes:
  0  no findings
  1  one or more findings
  2  bad invocation / unreadable input
"""

from __future__ import annotations

import ast
import sys
from dataclasses import dataclass

BACKTEST_METHODS = {
    "backtest",
    "backtest_with_report",
    "backtest_metrics",
    "portfolio_backtest",
}

RATIO_METRICS = {"sharpe_ratio", "sortino_ratio", "profit_factor", "calmar_ratio"}

FRACTION_KWARGS = {"stop_loss_pct", "take_profit_pct", "trailing_stop_pct"}


@dataclass
class Finding:
    line: int
    pitfall: str
    message: str
    fix: str


def _attr_chain(node: ast.AST) -> str:
    """Render a dotted attribute chain, e.g. `df.lazy().bt.backtest`."""
    parts: list[str] = []
    while True:
        if isinstance(node, ast.Attribute):
            parts.append(node.attr)
            node = node.value
        elif isinstance(node, ast.Call):
            node = node.func
        elif isinstance(node, ast.Name):
            parts.append(node.id)
            break
        else:
            break
    return ".".join(reversed(parts))


def _kwargs(call: ast.Call) -> dict[str, ast.AST]:
    return {kw.arg: kw.value for kw in call.keywords if kw.arg}


def _const(node: ast.AST):
    return node.value if isinstance(node, ast.Constant) else None


class Checker(ast.NodeVisitor):
    def __init__(self, source: str) -> None:
        self.findings: list[Finding] = []
        self.source = source
        self.uses_ta = False
        self.has_sort = False
        self.num_trades_checked = False

    def scan_context(self, tree: ast.AST) -> None:
        for node in ast.walk(tree):
            if isinstance(node, ast.Attribute):
                if node.attr == "sort":
                    self.has_sort = True
                chain = _attr_chain(node)
                if ".ta." in f".{chain}." or chain.startswith("ta."):
                    self.uses_ta = True
            if isinstance(node, ast.Constant) and node.value == "num_trades":
                self.num_trades_checked = True
            if isinstance(node, ast.Attribute) and node.attr == "num_trades":
                self.num_trades_checked = True

    def add(self, node: ast.AST, pitfall: str, message: str, fix: str) -> None:
        self.findings.append(
            Finding(getattr(node, "lineno", 0), pitfall, message, fix)
        )

    def visit_Call(self, node: ast.Call) -> None:  # noqa: N802
        chain = _attr_chain(node.func)
        method = chain.rsplit(".", 1)[-1] if chain else ""
        kw = _kwargs(node)

        if method in BACKTEST_METHODS and ".bt." in f".{chain}":
            self._check_backtest(node, method, kw)

        if method == "roc" and ".ta." in f".{chain}":
            self.add(
                node,
                "PITFALLS §3",
                "`roc` returns percent (x100), not a fraction.",
                "Use `rocp` for fractional returns (p / p_n) - 1.",
            )

        if method == "stddev" and ".ta." in f".{chain}":
            self.add(
                node,
                "PITFALLS §4",
                "`stddev` is population std (ddof=0); pandas `.std()` uses ddof=1.",
                "Rescale by sqrt(N / (N - 1)) when porting a pandas formula.",
            )

        if method in {"drop_nulls", "dropna"} and self.uses_ta:
            self.add(
                node,
                "PITFALLS §8",
                "`drop_nulls()` leaves indicator warmup intact — warmup is NaN, not null.",
                "Use `df.pipe(qw.trim_warmup, '<slug>')` or `drop_nans()`.",
            )

        for name, value in kw.items():
            if name in FRACTION_KWARGS:
                literal = _const(value)
                if isinstance(literal, (int, float)) and literal >= 1.0:
                    self.add(
                        node,
                        "PITFALLS §9",
                        f"`{name}={literal}` is a fraction ({literal * 100:.0f}%).",
                        f"Pass {literal / 100:g} for {literal:g}%.",
                    )

        self.generic_visit(node)

    def _check_backtest(self, node: ast.Call, method: str, kw: dict) -> None:
        if method != "portfolio_backtest" and "size_multiplier_col" not in kw:
            mode = _const(kw.get("portfolio_mode"))
            if mode != "shared_capital":
                self.add(
                    node,
                    "PITFALLS §1",
                    "No `size_multiplier_col`: signal=1 holds 1 unit, not equity.",
                    "Add a sizing column (e.g. initial_cash * 0.95 / close) or use shared_capital weight sizing.",
                )

        delay = _const(kw.get("execution_delay"))
        if delay == "same_bar":
            self.add(
                node,
                "PITFALLS §5",
                '`execution_delay="same_bar"` fills on the signal bar close.',
                'Keep the default "next_bar" unless the signal uses only bar t-1 data.',
            )

        if kw.get("touched_exit") is None and any(
            k in kw for k in ("stop_loss_pct", "trailing_stop_pct")
        ):
            self.add(
                node,
                "PITFALLS §9",
                "Stops without `touched_exit=True` evaluate on closes only.",
                "Pass touched_exit=True with high_col and low_col for intrabar stops.",
            )

        if method == "portfolio_backtest" and not self.has_sort:
            self.add(
                node,
                "PITFALLS §7",
                '`portfolio_backtest` requires sorting by ["timestamp", "symbol"].',
                'Call .sort(["timestamp", "symbol"]) before portfolio_backtest.',
            )

    def visit_Subscript(self, node: ast.Subscript) -> None:  # noqa: N802
        key = _const(node.slice)
        if key in RATIO_METRICS and not self.num_trades_checked:
            self.add(
                node,
                "PITFALLS §2",
                f"`{key}` read without checking `num_trades`.",
                "Undefined ratios return NaN; report `num_trades` alongside every ratio.",
            )
        self.generic_visit(node)


def check_source(source: str, path: str) -> list[Finding]:
    try:
        tree = ast.parse(source, filename=path)
    except SyntaxError as exc:
        print(f"{path}: could not parse ({exc})", file=sys.stderr)
        return []

    checker = Checker(source)
    checker.scan_context(tree)
    checker.visit(tree)

    findings = list(checker.findings)
    if "hmm_bull_bear" in source:
        line = next(
            (i for i, ln in enumerate(source.splitlines(), 1) if "hmm_bull_bear" in ln),
            0,
        )
        findings.append(
            Finding(
                line,
                "PITFALLS §6",
                "`hmm_bull_bear` requires fractional returns and emits states {1, 2}.",
                "Pass rocp/pct_change returns (0 = undecided, 1 = Bull, 2 = Bear).",
            )
        )

    return sorted(findings, key=lambda f: (f.line, f.pitfall))


def main(argv: list[str]) -> int:
    paths = argv[1:]
    if not paths:
        print(__doc__.strip(), file=sys.stderr)
        return 2

    total = 0
    for path in paths:
        try:
            with open(path, encoding="utf-8") as handle:
                source = handle.read()
        except OSError as exc:
            print(f"cannot read {path}: {exc}", file=sys.stderr)
            return 2

        findings = check_source(source, path)
        total += len(findings)
        for f in findings:
            print(f"{path}:{f.line}: [{f.pitfall}] {f.message}")
            print(f"    fix: {f.fix}")

    if total == 0:
        print("No known QuantWave anti-patterns found.")
        return 0

    print(f"\n{total} finding(s). See PITFALLS.md for exact contracts.")
    return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
