"""Fold-safe feature relevance screening, collinearity pruning, and lag-decay estimation.

Automates the correlation screening workflow from Chapter 3.3 of
*Neural Networks for Algorithmic Trading with MQL5* **without lookahead leakage**:
when ``train_idx`` is provided, every statistic is computed strictly inside the
training fold indices only.
"""

from __future__ import annotations

from typing import TYPE_CHECKING, Any, Dict, List, Optional, Sequence

import numpy as np

if TYPE_CHECKING:
    import polars as pl


def _to_float_array(df: "pl.DataFrame", col: str) -> np.ndarray:
    arr = df[col].to_numpy().astype(np.float64, copy=False)
    return arr


def _pearson(x: np.ndarray, y: np.ndarray) -> float:
    mask = np.isfinite(x) & np.isfinite(y)
    if mask.sum() < 3:
        return 0.0
    xv = x[mask] - x[mask].mean()
    yv = y[mask] - y[mask].mean()
    denom = float(np.sqrt(np.dot(xv, xv) * np.dot(yv, yv)))
    if denom <= 1e-18:
        return 0.0
    return float(np.dot(xv, yv) / denom)


def _rankdata(a: np.ndarray) -> np.ndarray:
    order = np.argsort(a, kind="mergesort")
    ranks = np.empty(len(a), dtype=np.float64)
    ranks[order] = np.arange(len(a), dtype=np.float64)
    # Average ties
    sorted_a = a[order]
    i = 0
    while i < len(sorted_a):
        j = i + 1
        while j < len(sorted_a) and sorted_a[j] == sorted_a[i]:
            j += 1
        if j - i > 1:
            avg = 0.5 * (i + j - 1)
            ranks[order[i:j]] = avg
        i = j
    return ranks


def _spearman(x: np.ndarray, y: np.ndarray) -> float:
    mask = np.isfinite(x) & np.isfinite(y)
    if mask.sum() < 3:
        return 0.0
    return _pearson(_rankdata(x[mask]), _rankdata(y[mask]))


def _mutual_information(x: np.ndarray, y: np.ndarray, bins: int = 16) -> float:
    mask = np.isfinite(x) & np.isfinite(y)
    if mask.sum() < bins:
        return 0.0
    xm, ym = x[mask], y[mask]
    if np.ptp(xm) <= 1e-18 or np.ptp(ym) <= 1e-18:
        return 0.0
    joint, _, _ = np.histogram2d(xm, ym, bins=bins)
    total = joint.sum()
    if total <= 0:
        return 0.0
    pxy = joint / total
    px = pxy.sum(axis=1, keepdims=True)
    py = pxy.sum(axis=0, keepdims=True)
    nz = pxy > 0
    denom = (px * py)[nz]
    return float(np.sum(pxy[nz] * np.log(pxy[nz] / denom)))


def _score_pair(x: np.ndarray, y: np.ndarray, method: str) -> float:
    if method == "pearson":
        return abs(_pearson(x, y))
    if method == "spearman":
        return abs(_spearman(x, y))
    if method == "mutual_info":
        return _mutual_information(x, y)
    raise ValueError(
        f"Unknown screening method {method!r}; expected 'pearson', 'spearman', or 'mutual_info'"
    )


def screen_features(
    df: "pl.DataFrame",
    feature_cols: Sequence[str],
    target_col: str,
    train_idx: Optional[Sequence[int]] = None,
    method: str = "spearman",
    min_relevance: float = 0.0,
    max_collinearity: float = 0.85,
) -> Dict[str, Any]:
    """Ranks candidate features against ``target_col`` and greedily prunes collinear pairs.

    Args:
        df: Input Polars DataFrame.
        feature_cols: Candidate feature column names.
        target_col: Supervised target column name.
        train_idx: Optional row indices defining the **training fold only** (prevents leakage).
        method: Relevance metric: ``"pearson"``, ``"spearman"``, or ``"mutual_info"``.
        min_relevance: Minimum relevance score required to survive filtering.
        max_collinearity: Maximum allowed ``|corr(f_i, f_j)|`` between retained features.

    Returns:
        Dict with ``selected``, ``dropped_low_relevance``, ``dropped_collinear``, and ``relevance``.
    """
    if not (0.0 < max_collinearity <= 1.0):
        raise ValueError("max_collinearity must be in (0, 1]")

    idx = np.asarray(train_idx, dtype=np.int64) if train_idx is not None else None
    y_full = _to_float_array(df, target_col)
    y = y_full[idx] if idx is not None else y_full

    feat_arrays: Dict[str, np.ndarray] = {}
    relevance: Dict[str, float] = {}
    for col in feature_cols:
        arr = _to_float_array(df, col)
        x = arr[idx] if idx is not None else arr
        feat_arrays[col] = x
        relevance[col] = _score_pair(x, y, method)

    ranked = sorted(feature_cols, key=lambda c: (-relevance[c], c))
    selected: List[str] = []
    dropped_low_relevance: List[str] = []
    dropped_collinear: Dict[str, str] = {}

    corr_fn = _pearson if method == "pearson" else _spearman
    for col in ranked:
        if relevance[col] < min_relevance:
            dropped_low_relevance.append(col)
            continue
        x = feat_arrays[col]
        conflict = None
        for kept in selected:
            if abs(corr_fn(x, feat_arrays[kept])) > max_collinearity:
                conflict = kept
                break
        if conflict is not None:
            dropped_collinear[col] = conflict
        else:
            selected.append(col)

    return {
        "selected": selected,
        "dropped_low_relevance": dropped_low_relevance,
        "dropped_collinear": dropped_collinear,
        "relevance": relevance,
    }


def estimate_seq_len(
    df: "pl.DataFrame",
    feature_cols: Sequence[str],
    target_col: str,
    max_lag: int = 60,
    threshold: float = 0.05,
    train_idx: Optional[Sequence[int]] = None,
    method: str = "pearson",
) -> Dict[str, Any]:
    """Estimates lookback window length via causal lag-correlation decay against ``target_col``.

    For each lag ``k in 0..max_lag``, measures ``|corr(feature[:-k], target[k:])|``
    strictly within the training fold slice.

    Returns:
        Dict with ``recommended_seq_len`` (>= 1) and ``lag_curves`` per feature.
    """
    if max_lag < 1:
        raise ValueError("max_lag must be >= 1")
    if threshold < 0.0:
        raise ValueError("threshold must be non-negative")

    idx = np.asarray(train_idx, dtype=np.int64) if train_idx is not None else None
    y_full = _to_float_array(df, target_col)
    y = y_full[idx] if idx is not None else y_full
    n = len(y)
    eff_max = min(max_lag, max(n - 3, 0))

    lag_curves: Dict[str, List[float]] = {}
    last_significant = 0
    for col in feature_cols:
        arr = _to_float_array(df, col)
        x = arr[idx] if idx is not None else arr
        scores: List[float] = []
        for lag in range(eff_max + 1):
            xs = x[: n - lag] if lag > 0 else x
            ys = y[lag:] if lag > 0 else y
            s = _score_pair(xs, ys, method)
            scores.append(s)
            if s >= threshold and lag > last_significant:
                last_significant = lag
        lag_curves[col] = scores

    return {
        "recommended_seq_len": max(1, last_significant + 1),
        "lag_curves": lag_curves,
    }
