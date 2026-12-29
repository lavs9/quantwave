#!/usr/bin/env python3
"""Generate quantwave-wasm bindings and runtime metadata JSON.

Sources of truth:
  1. quantwave-py/src/indicators.rs       (authoritative core type paths, ctors, arities)
  2. quantwave-core/src/indicators/metadata_registry.rs (all 242+ registered slugs)
  3. quantwave-py/python/quantwave/_metadata_generated.py (merged metadata)
  4. scripts/metadata_overlay.json        (data_inputs, outputs, warmup_bars, optional pane)

Outputs:
  - quantwave-wasm/src/generated.rs
  - quantwave-wasm/src/metadata_generated.rs

Usage:
  python3 scripts/generate_wasm_bindings.py
  python3 scripts/generate_wasm_bindings.py --check
"""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
INDICATORS_RS = ROOT / "quantwave-py" / "src" / "indicators.rs"
REGISTRY_RS = ROOT / "quantwave-core" / "src" / "indicators" / "metadata_registry.rs"
METADATA_GEN_PY = ROOT / "quantwave-py" / "python" / "quantwave" / "_metadata_generated.py"
OVERLAY_JSON = ROOT / "scripts" / "metadata_overlay.json"

OUT_GENERATED_RS = ROOT / "quantwave-wasm" / "src" / "generated.rs"
OUT_METADATA_RS = ROOT / "quantwave-wasm" / "src" / "metadata_generated.rs"

# Hand-curated wrappers already defined in quantwave-wasm/src/lib.rs.
CURATED_CLASSES: dict[str, str] = {
    "supertrend": "SuperTrend",
    "rsi": "Rsi",
    "ema": "Ema",
    "sma": "Sma",
    "wma": "Wma",
    "super_smoother": "SuperSmoother",
    "atr": "Atr",
    "adx": "Adx",
    "adxr": "Adxr",
    "macd": "Macd",
    "bbands": "Bbands",
    "stoch": "Stoch",
    "ichimoku": "Ichimoku",
    "roofing_filter": "RoofingFilter",
    "kalman_filter": "KalmanFilter",
    "ttm_squeeze": "TtmSqueeze",
    "market_structure": "MarketStructure",
    "cyber_cycle": "CyberCycle",
    "renko": "Renko",
    "kagi": "Kagi",
    "harmonic": "HarmonicScanner",
}
CURATED_CLASS_NAMES = set(CURATED_CLASSES.values())

# Custom non-f64-tuple return types skipped from macro codegen.
SKIP_CLASSES = {
    "SystemEvaluator",  # returns custom multi-field struct
    "Fractals",  # returns Option/bool pivots
}

# Exact slug overrides where pascal_to_snake diverges from metadata_registry.rs.
CLASS_TO_SLUG_OVERRIDE = {
    "SuperTrend": "supertrend",
    "TtmSqueeze": "ttm_squeeze",
    "SuperSmoother": "super_smoother",
    "CyberCycle": "cyber_cycle",
    "KalmanFilter": "kalman_filter",
    "RoofingFilter": "roofing_filter",
    "MarketStructure": "market_structure",
    "Bbands": "bbands",
    "Atr": "atr",
    "Adx": "adx",
    "Adxr": "adxr",
    "Rsi": "rsi",
    "Ema": "ema",
    "Sma": "sma",
    "Wma": "wma",
    "Macd": "macd",
    "Stoch": "stoch",
    "Ichimoku": "ichimoku",
    "HarmonicScanner": "harmonic",
}

OVERLAY_SLUGS = {
    "adaptive_ema", "alligator", "alma", "atr_ts", "autotune_filter",
    "avgprice", "bbands", "butterworth2", "butterworth3", "dema", "dsma",
    "donchian", "ehlers_filter", "ema", "extreme_reclaim", "fractals",
    "frama", "gaussian_filter", "geometric_patterns", "hamming_filter",
    "hann_filter", "harmonic", "heikin_ashi", "hma", "ichimoku",
    "instantaneous_trendline", "kagi", "kalman_filter", "kama", "keltner",
    "kinematic_kalman", "laguerre_filter", "mama", "market_structure",
    "max", "medprice", "min", "noise_elimination", "oc2", "one_euro_filter",
    "pivot_points", "price_imbalance", "projected_moving_average",
    "recursive_median", "renko", "reverse_ema", "sar", "sma",
    "sr_interaction_monitor", "super_smoother", "supertrend",
    "swiss_army_knife", "t3", "tema", "tradj_ema", "triangle_filter",
    "trima", "typprice", "ultimate_bands", "ultimate_channel",
    "ultimate_smoother", "undersampled_double_ma", "vwap", "wclprice",
    "wma", "zero_lag", "zlema",
}

# Explicit output counts & field names for curated multi-output structs.
CURATED_OUTPUTS: dict[str, list[str]] = {
    "supertrend": ["value", "direction"],
    "macd": ["macd", "signal", "histogram"],
    "bbands": ["upper", "middle", "lower"],
    "stoch": ["k", "d"],
    "ichimoku": ["tenkan", "kijun", "senkou_a", "senkou_b"],
    "ttm_squeeze": ["histogram", "is_squeezed"],
    "cyber_cycle": ["cycle", "trigger"],
    "market_structure": [
        "bias", "last_high_price", "last_high_bar", "last_low_price",
        "last_low_bar", "has_flip", "flip_bearish", "flip_price",
        "flip_bar", "flip_strength", "swing_depth", "bar_index",
    ],
}

# Explicit input macros -> (arg names, tuple expression, arity)
INPUT_SPECS: dict[str, tuple[list[str], str, int]] = {
    "1_in": (["value"], "value", 1),
    "ohlc_in": (["high", "low", "close"], "(high, low, close)", 3),
    "hl_in": (["high", "low"], "(high, low)", 2),
    "co_in": (["close", "open"], "(close, open)", 2),
    "pv_in": (["price", "volume"], "(price, volume)", 2),
    "ohlc4_in": (["open", "high", "low", "close"], "(open, high, low, close)", 4),
    "hlcv_in": (["high", "low", "close", "volume"], "(high, low, close, volume)", 4),
}


def norm(name: str) -> str:
    return name.lower().replace("_", "")


def parse_imports(text: str) -> tuple[dict[str, str], list[str]]:
    """Parse Rust `use quantwave_core...` statements into alias->fqpath and glob prefixes."""
    aliases: dict[str, str] = {}
    globs: list[str] = []

    def handle_tree(prefix: str, body: str) -> None:
        # Split top-level commas respecting braces.
        parts: list[str] = []
        depth = 0
        cur: list[str] = []
        for ch in body:
            if ch == "{":
                depth += 1
            elif ch == "}":
                depth -= 1
            if ch == "," and depth == 0:
                item = "".join(cur).strip()
                if item:
                    parts.append(item)
                cur = []
            else:
                cur.append(ch)
        tail = "".join(cur).strip()
        if tail:
            parts.append(tail)

        for part in parts:
            part = re.sub(r"\s+", " ", part).strip()
            if "{" in part:
                head, rest = part.split("{", 1)
                rest = rest.rsplit("}", 1)[0]
                sub_prefix = (prefix + "::" + head.strip().rstrip(":")).strip(":")
                handle_tree(sub_prefix, rest)
            elif part == "*":
                globs.append(prefix)
            elif " as " in part:
                orig, alias = part.split(" as ", 1)
                aliases[alias.strip()] = f"{prefix}::{orig.strip()}"
            else:
                ident = part.strip()
                if ident:
                    aliases[ident] = f"{prefix}::{ident}"

    for m in re.finditer(r"^use\s+(quantwave_core[^;]+);", text, re.M):
        stmt = m.group(1).strip()
        if "{" in stmt:
            head, rest = stmt.split("{", 1)
            rest = rest.rsplit("}", 1)[0]
            handle_tree(head.strip().rstrip(":"), rest)
        elif stmt.endswith("::*"):
            globs.append(stmt[:-3])
        elif " as " in stmt:
            orig, alias = stmt.split(" as ", 1)
            aliases[alias.strip()] = orig.strip()
        else:
            ident = stmt.rsplit("::", 1)[-1]
            aliases[ident] = stmt

    return aliases, globs


def resolve_core_type(sym: str, aliases: dict[str, str], globs: list[str]) -> str | None:
    if sym in aliases:
        return aliases[sym]
    # Check known glob modules used in indicators.rs.
    for g in globs:
        if g.endswith("::momentum") and sym in {
            "ADX", "ADXR", "APO", "AROON", "AROONOSC", "BOP", "CCI", "CMO", "DX",
            "MACD", "MACDEXT", "MACDFIX", "MFI", "MINUS_DI", "MINUS_DM", "MOM",
            "PLUS_DI", "PLUS_DM", "PPO", "ROC", "ROCP", "ROCR", "ROCR100", "RSI",
            "STOCH", "STOCHF", "STOCHRSI", "TRIX", "ULTOSC", "WILLR",
        }:
            return f"{g}::{sym}"
        if g.endswith("::tema") and sym in {"TEMA", "ZLEMA"}:
            return f"{g}::{sym}"
    return None


def parse_params(raw_params: str) -> list[tuple[str, str]]:
    raw = raw_params.strip()
    if not raw:
        return []
    out: list[tuple[str, str]] = []
    for part in raw.split(","):
        part = part.strip()
        if not part:
            continue
        name, ty = part.split(":", 1)
        ty = ty.strip()
        wasm_ty = "usize" if ty == "i64" else ty
        out.append((name.strip(), wasm_ty))
    return out


def parse_record_fields(body: str) -> list[tuple[str, str, str]]:
    """Parse `ResultType { field: expr, ... }` returning (field, res_access, cast)."""
    m = re.search(r"\{([^}]+)\}", body)
    if not m:
        return []
    inner = m.group(1)
    fields: list[tuple[str, str, str]] = []
    for part in inner.split(","):
        part = part.strip()
        if not part or ":" not in part:
            continue
        fname, expr = part.split(":", 1)
        fname = fname.strip()
        expr = expr.strip()
        if re.fullmatch(r"res\.\d+", expr):
            fields.append((fname, expr, ""))
        elif expr.startswith("if ") and expr.endswith("}"):
            fields.append((fname, expr, "bool"))
        else:
            fields.append((fname, expr, ""))
    return fields


def load_metadata() -> tuple[dict[str, dict[str, Any]], dict[str, dict[str, Any]]]:
    import importlib.util

    spec = importlib.util.spec_from_file_location("_metadata_generated", METADATA_GEN_PY)
    if spec is None or spec.loader is None:
        raise RuntimeError(f"Could not load {METADATA_GEN_PY}")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    generated = mod.GENERATED_ENTRIES

    overlay: dict[str, dict[str, Any]] = {}
    if OVERLAY_JSON.exists():
        raw = json.loads(OVERLAY_JSON.read_text(encoding="utf-8"))
        overlay = {k: v for k, v in raw.items() if not k.startswith("_") and isinstance(v, dict)}
    return dict(generated), overlay


def load_registry_names() -> dict[str, str]:
    text = REGISTRY_RS.read_text(encoding="utf-8")
    names: dict[str, str] = {}
    for m in re.finditer(r'slug:\s*"([^"]+)",\s*meta:\s*&([A-Z0-9_]+)', text):
        names[m.group(1)] = m.group(2)
    return names


def infer_pane(slug: str, category: str, overlay: dict[str, dict[str, Any]]) -> str:
    ov = overlay.get(slug)
    if ov and ov.get("pane") in ("overlay", "subpane"):
        return str(ov["pane"])
    if slug in OVERLAY_SLUGS or slug.startswith("cdl"):
        return "overlay"
    if category in ("Patterns", "Moving Averages"):
        return "overlay"
    return "subpane"


def generate() -> tuple[str, str]:
    text = INDICATORS_RS.read_text(encoding="utf-8")
    aliases, globs = parse_imports(text)
    gen_meta, overlay = load_metadata()

    slug_by_norm: dict[str, str] = {norm(s): s for s in gen_meta}
    # Also map overlay aliases.
    for k, ov in overlay.items():
        if "slug_alias" in ov:
            slug_by_norm[norm(k)] = ov["slug_alias"]

    pattern = re.compile(r"^(export_[a-z0-9_]+!)\s*\((.*?)\);", re.M | re.S)
    exports: list[dict[str, Any]] = []
    class_for_slug: dict[str, str] = dict(CURATED_CLASSES)
    outputs_for_slug: dict[str, list[str]] = dict(CURATED_OUTPUTS)

    for macro, raw_args in pattern.findall(text):
        # Parse top-level args respecting () and {}.
        args: list[str] = []
        depth = 0
        cur: list[str] = []
        for ch in raw_args:
            if ch in "({":
                depth += 1
            elif ch in ")}":
                depth -= 1
            if ch == "," and depth == 0:
                a = "".join(cur).strip()
                if a:
                    args.append(a)
                cur = []
            else:
                cur.append(ch)
        tail = "".join(cur).strip()
        if tail:
            args.append(tail)

        name = args[0].strip()
        core_sym = args[1].strip()
        if name in CURATED_CLASS_NAMES or name in SKIP_CLASSES:
            continue

        # Identify input and output shapes.
        m_macro = re.fullmatch(r"export_([a-z0-9]+_in)_(1_out|record_out|vec_out)!", macro)
        if not m_macro:
            continue
        in_key, out_key = m_macro.group(1), m_macro.group(2)
        if in_key not in INPUT_SPECS:
            continue
        arg_names, tuple_expr, _arity = INPUT_SPECS[in_key]

        core_path = resolve_core_type(core_sym, aliases, globs)
        if not core_path:
            # Skip unresolvable aliases loudly on stderr so nothing silently drifts.
            print(f"WARN: skipping {name} (unresolved core symbol {core_sym})", file=sys.stderr)
            continue

        if out_key == "record_out":
            params = parse_params(args[3].strip("()"))
            body = args[5].strip()
            fields = parse_record_fields(body)
            if not fields:
                print(f"WARN: skipping {name} (could not parse record body)", file=sys.stderr)
                continue
            # Special case: AtrTs returns (f64, i8) -> cast second field to f64.
            out_exprs = []
            out_names = []
            for fname, expr, kind in fields:
                out_names.append(fname)
                if kind == "bool":
                    out_exprs.append(f"if {expr.split('if ', 1)[1]} as f64" if False else f"({expr}) as f64")
                elif name == "AtrTs" and fname == "direction":
                    out_exprs.append(f"{expr} as f64")
                else:
                    out_exprs.append(expr)
            out_count = len(out_exprs)
        elif out_key == "vec_out":
            params = parse_params(args[2].strip("()"))
            out_exprs = []
            out_names = []
            out_count = 0
        else:
            params = parse_params(args[2].strip("()"))
            out_exprs = []
            out_names = [name.lower()]
            out_count = 1

        # Link to metadata slug.
        slug = CLASS_TO_SLUG_OVERRIDE.get(name) or slug_by_norm.get(norm(name))
        if slug and slug not in class_for_slug:
            class_for_slug[slug] = name
        if slug and out_names and slug not in outputs_for_slug:
            outputs_for_slug[slug] = out_names

        exports.append({
            "name": name,
            "core_path": core_path,
            "in_key": in_key,
            "out_key": out_key,
            "arg_names": arg_names,
            "tuple_expr": tuple_expr,
            "params": params,
            "out_exprs": out_exprs,
            "out_names": out_names,
            "out_count": out_count,
        })

    # Render quantwave-wasm/src/generated.rs
    rs: list[str] = [
        "//! AUTO-GENERATED by `scripts/generate_wasm_bindings.py` — do not edit by hand.",
        "//! Re-run: `python3 scripts/generate_wasm_bindings.py`",
        "",
        "use quantwave_core::traits::Next;",
        "use wasm_bindgen::prelude::*;",
        "",
    ]

    need_len = set()
    for ex in exports:
        if len(ex["arg_names"]) == 2:
            need_len.add("check_len_2")
        elif len(ex["arg_names"]) == 3:
            need_len.add("check_len_3")
        elif len(ex["arg_names"]) == 4:
            need_len.add("check_len_4")
    if need_len:
        imports = ", ".join(sorted(need_len))
        rs.append(f"use crate::{{{imports}}};")
        rs.append("")

    for ex in exports:
        name = ex["name"]
        core_path = ex["core_path"]
        arg_names: list[str] = ex["arg_names"]
        tuple_expr: str = ex["tuple_expr"]
        params: list[tuple[str, str]] = ex["params"]
        out_key: str = ex["out_key"]
        out_exprs: list[str] = ex["out_exprs"]
        out_count: int = ex["out_count"]

        fields = [f"    inner: {core_path},"]
        ctor_sig = []
        ctor_args = []
        field_inits = []
        reset_args = []
        for pname, pty in params:
            fields.append(f"    {pname}: {pty},")
            ctor_sig.append(f"{pname}: {pty}")
            ctor_args.append(pname)
            field_inits.append(f"            {pname},")
            reset_args.append(f"self.{pname}")

        ctor_args_str = ", ".join(ctor_args)
        reset_args_str = ", ".join(reset_args)
        next_sig = ", ".join(f"{a}: f64" for a in arg_names)
        batch_sig = ", ".join(f"{a}s: &[f64]" for a in arg_names)
        batch_tuple = (
            "v"
            if len(arg_names) == 1
            else "(" + ", ".join(f"{a}s[i]" for a in arg_names) + ")"
        )

        rs.append(f"/// Streaming `{name}` indicator generated from `quantwave-core`.")
        rs.append("#[wasm_bindgen]")
        rs.append(f"pub struct {name} {{")
        rs.extend(fields)
        rs.append("}")
        rs.append("")
        rs.append("#[wasm_bindgen]")
        rs.append(f"impl {name} {{")
        rs.append("    #[wasm_bindgen(constructor)]")
        rs.append(f"    pub fn new({', '.join(ctor_sig)}) -> {name} {{")
        rs.append(f"        {name} {{")
        rs.append(f"            inner: <{core_path}>::new({ctor_args_str}),")
        rs.extend(field_inits)
        rs.append("        }")
        rs.append("    }")
        rs.append("")

        if out_key == "1_out":
            rs.append("    #[wasm_bindgen(js_name = outputCount)]")
            rs.append("    pub fn output_count() -> usize { 1 }")
            rs.append("")
            rs.append(f"    pub fn next(&mut self, {next_sig}) -> f64 {{")
            rs.append(f"        self.inner.next({tuple_expr})")
            rs.append("    }")
            rs.append("")
            rs.append(f"    pub fn preview(&self, {next_sig}) -> f64 {{")
            rs.append("        let mut tmp = self.inner.clone();")
            rs.append(f"        tmp.next({tuple_expr})")
            rs.append("    }")
            rs.append("")
            rs.append("    pub fn reset(&mut self) {")
            rs.append(f"        self.inner = <{core_path}>::new({reset_args_str});")
            rs.append("    }")
            rs.append("")
            if len(arg_names) == 1:
                rs.append("    #[wasm_bindgen(js_name = evalBatch)]")
                rs.append(f"    pub fn eval_batch(&mut self, {batch_sig}) -> Vec<f64> {{")
                rs.append(f"        let mut out = Vec::with_capacity({arg_names[0]}s.len());")
                rs.append(f"        for &v in {arg_names[0]}s {{")
                rs.append(f"            out.push(self.inner.next({batch_tuple}));")
                rs.append("        }")
                rs.append("        out")
                rs.append("    }")
            else:
                k = len(arg_names)
                lens = ", ".join(f"{a}s.len()" for a in arg_names)
                rs.append("    #[wasm_bindgen(js_name = evalBatch)]")
                rs.append(
                    f"    pub fn eval_batch(&mut self, {batch_sig}) -> Result<Vec<f64>, JsError> {{"
                )
                rs.append(f"        let n = check_len_{k}({lens})?;")
                rs.append("        let mut out = Vec::with_capacity(n);")
                rs.append("        for i in 0..n {")
                rs.append(f"            out.push(self.inner.next({batch_tuple}));")
                rs.append("        }")
                rs.append("        Ok(out)")
                rs.append("    }")
        elif out_key == "record_out":
            vec_body = ", ".join(out_exprs)
            rs.append("    #[wasm_bindgen(js_name = outputCount)]")
            rs.append(f"    pub fn output_count() -> usize {{ {out_count} }}")
            rs.append("")
            rs.append(f"    pub fn next(&mut self, {next_sig}) -> Vec<f64> {{")
            rs.append(f"        let res = self.inner.next({tuple_expr});")
            rs.append(f"        vec![{vec_body}]")
            rs.append("    }")
            rs.append("")
            rs.append(f"    pub fn preview(&self, {next_sig}) -> Vec<f64> {{")
            rs.append("        let mut tmp = self.inner.clone();")
            rs.append(f"        let res = tmp.next({tuple_expr});")
            rs.append(f"        vec![{vec_body}]")
            rs.append("    }")
            rs.append("")
            rs.append("    pub fn reset(&mut self) {")
            rs.append(f"        self.inner = <{core_path}>::new({reset_args_str});")
            rs.append("    }")
            rs.append("")
            if len(arg_names) == 1:
                rs.append("    #[wasm_bindgen(js_name = evalBatch)]")
                rs.append(f"    pub fn eval_batch(&mut self, {batch_sig}) -> Vec<f64> {{")
                rs.append(
                    f"        let mut out = Vec::with_capacity({arg_names[0]}s.len() * {out_count});"
                )
                rs.append(f"        for &v in {arg_names[0]}s {{")
                rs.append(f"            let res = self.inner.next({batch_tuple});")
                for oe in out_exprs:
                    rs.append(f"            out.push({oe});")
                rs.append("        }")
                rs.append("        out")
                rs.append("    }")
            else:
                k = len(arg_names)
                lens = ", ".join(f"{a}s.len()" for a in arg_names)
                rs.append("    #[wasm_bindgen(js_name = evalBatch)]")
                rs.append(
                    f"    pub fn eval_batch(&mut self, {batch_sig}) -> Result<Vec<f64>, JsError> {{"
                )
                rs.append(f"        let n = check_len_{k}({lens})?;")
                rs.append(f"        let mut out = Vec::with_capacity(n * {out_count});")
                rs.append("        for i in 0..n {")
                rs.append(f"            let res = self.inner.next({batch_tuple});")
                for oe in out_exprs:
                    rs.append(f"            out.push({oe});")
                rs.append("        }")
                rs.append("        Ok(out)")
                rs.append("    }")
        elif out_key == "vec_out":
            rs.append(f"    pub fn next(&mut self, {next_sig}) -> Vec<f64> {{")
            rs.append(f"        self.inner.next({tuple_expr})")
            rs.append("    }")
            rs.append("")
            rs.append(f"    pub fn preview(&self, {next_sig}) -> Vec<f64> {{")
            rs.append("        let mut tmp = self.inner.clone();")
            rs.append(f"        tmp.next({tuple_expr})")
            rs.append("    }")
            rs.append("")
            rs.append("    pub fn reset(&mut self) {")
            rs.append(f"        self.inner = <{core_path}>::new({reset_args_str});")
            rs.append("    }")
            rs.append("")
            rs.append("    #[wasm_bindgen(js_name = evalBatch)]")
            rs.append(f"    pub fn eval_batch(&mut self, {batch_sig}) -> Vec<f64> {{")
            rs.append("        let mut out = Vec::new();")
            rs.append(f"        for &v in {arg_names[0]}s {{")
            rs.append(f"            out.extend(self.inner.next({batch_tuple}));")
            rs.append("        }")
            rs.append("        out")
            rs.append("    }")

        rs.append("}")
        if not params:
            rs.append("")
            rs.append(f"impl Default for {name} {{")
            rs.append("    fn default() -> Self {")
            rs.append("        Self::new()")
            rs.append("    }")
            rs.append("}")
        rs.append("")

    # Build compact runtime metadata JSON for all 242+ registry slugs.
    meta_rows: list[dict[str, Any]] = []
    for slug in sorted(gen_meta):
        m = gen_meta[slug]
        cat = m.get("category") or "Other"
        outs = outputs_for_slug.get(slug) or m.get("outputs") or [slug]
        row: dict[str, Any] = {
            "slug": slug,
            "category": cat,
            "pane": infer_pane(slug, cat, overlay),
            "inputs": m.get("data_inputs") or ["close"],
            "outputs": outs,
            "warmup": m.get("warmup_bars"),
            "params": m.get("optional_params") or {},
        }
        wcls = class_for_slug.get(slug)
        if wcls:
            row["wasmClass"] = wcls
        meta_rows.append(row)

    compact_json = json.dumps(meta_rows, separators=(",", ":"), ensure_ascii=True)
    # Escape as raw Rust string literal safely (no `"#` inside JSON).
    assert '"#' not in compact_json, "unexpected raw string terminator in metadata JSON"

    meta_rs = "\n".join([
        "//! AUTO-GENERATED by `scripts/generate_wasm_bindings.py` — do not edit by hand.",
        "//! Re-run: `python3 scripts/generate_wasm_bindings.py`",
        "",
        f"pub const INDICATOR_COUNT: usize = {len(meta_rows)};",
        f'pub const INDICATOR_METADATA_JSON: &str = r#"{compact_json}"#;',
        "",
    ])

    return "\n".join(rs), meta_rs


def main() -> int:
    check = "--check" in sys.argv[1:]
    gen_rs, meta_rs = generate()

    if check:
        ok = True
        for path, expected in [(OUT_GENERATED_RS, gen_rs), (OUT_METADATA_RS, meta_rs)]:
            actual = path.read_text(encoding="utf-8") if path.exists() else ""
            if actual != expected:
                print(f"OUT OF DATE: {path}", file=sys.stderr)
                ok = False
        if not ok:
            print("Re-run: python3 scripts/generate_wasm_bindings.py", file=sys.stderr)
            return 1
        print("OK: quantwave-wasm generated bindings and metadata are up to date.")
        return 0

    OUT_GENERATED_RS.write_text(gen_rs, encoding="utf-8")
    OUT_METADATA_RS.write_text(meta_rs, encoding="utf-8")
    n_structs = gen_rs.count("#[wasm_bindgen]\npub struct ")
    n_meta = meta_rs.count('"slug":')
    print(f"Wrote {n_structs} generated WASM structs -> {OUT_GENERATED_RS}")
    print(f"Wrote {n_meta} metadata entries ({len(meta_rs)} bytes JSON) -> {OUT_METADATA_RS}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
