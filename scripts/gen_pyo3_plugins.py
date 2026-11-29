import os
import re

POLARS_LIB_PATH = "quantwave-polars/src/lib.rs"
PLUGINS_SRC_DIR = "quantwave-py/src/plugins/"

with open(POLARS_LIB_PATH, "r") as f:
    polars_content = f.read()

implemented = set()
for file in os.listdir(PLUGINS_SRC_DIR):
    if not file.endswith(".rs"): continue
    if file == "generated.rs": continue
    with open(os.path.join(PLUGINS_SRC_DIR, file), "r") as f:
        content = f.read()
        matches = re.findall(r'fn\s+([a-zA-Z0-9_]+)\s*\(\s*inputs', content)
        for m in matches:
            implemented.add(m.lower())

methods = re.findall(r'pub fn ([a-zA-Z0-9_]+)\s*\(\s*self[^)]*\)\s*->\s*LazyFrame', polars_content)
all_methods = set(m.lower() for m in methods)
missing = sorted(list(all_methods - implemented))

patterns = {}
for m in missing:
    body_match = re.search(r'pub fn ' + m + r'\s*\([^)]*\)\s*->\s*LazyFrame\s*\{([^}]*)\}', polars_content)
    if body_match:
        body = body_match.group(1).strip()
        pattern_match = re.search(r'self\.([a-zA-Z0-9_]+)::<', body)
        if pattern_match:
            pat = pattern_match.group(1)
            patterns.setdefault(pat, []).append(m)
        else:
            patterns.setdefault("custom", []).append(m)

rust_code = """use polars::prelude::*;
use pyo3_polars::derive::polars_expr;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct SinglePeriodKwargs {
    pub timeperiod: usize,
}
"""

def get_struct_name(func_name):
    body_match = re.search(r'pub fn ' + func_name + r'\s*\([^)]*\)\s*->\s*LazyFrame\s*\{([^}]*)\}', polars_content)
    if body_match:
        body = body_match.group(1).strip()
        type_match = re.search(r'::<([a-zA-Z0-9_]+)>', body)
        if type_match:
            return type_match.group(1)
    return func_name.upper()

for m in patterns.get("math_transform_1_in_1_out", []):
    struct_name = get_struct_name(m)
    rust_code += f"""
#[polars_expr(output_type=Float64)]
fn {m}(inputs: &[Series]) -> PolarsResult<Series> {{
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::{struct_name}::new())
}}
"""

for m in patterns.get("math_operator_1_in_1_out_period", []):
    struct_name = get_struct_name(m)
    rust_code += f"""
#[polars_expr(output_type=Float64)]
fn {m}(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {{
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::{struct_name}::new(kwargs.timeperiod))
}}
"""

for m in patterns.get("math_operator_2_in_1_out", []):
    struct_name = get_struct_name(m)
    rust_code += f"""
#[polars_expr(output_type=Float64)]
fn {m}(inputs: &[Series]) -> PolarsResult<Series> {{
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], quantwave_core::{struct_name}::new())
}}
"""

for m in patterns.get("math_operator_2_in_1_out_period", []):
    struct_name = get_struct_name(m)
    rust_code += f"""
#[polars_expr(output_type=Float64)]
fn {m}(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {{
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], quantwave_core::{struct_name}::new(kwargs.timeperiod))
}}
"""

for m in patterns.get("ta_3_in_1_out_default", []):
    struct_name = get_struct_name(m)
    rust_code += f"""
#[polars_expr(output_type=Float64)]
fn {m}(inputs: &[Series]) -> PolarsResult<Series> {{
    // Polars .ta receiver is `close` (inputs[0]), followed by `high` (inputs[1]) and `low` (inputs[2]);
    // core indicators expect `(high, low, close)`.
    super::drivers::eval_3in_1out_skip_nan(&inputs[1], &inputs[2], &inputs[0], quantwave_core::{struct_name}::new())
}}
"""

for m in patterns.get("ta_3_in_1_out_period", []):
    struct_name = get_struct_name(m)
    rust_code += f"""
#[polars_expr(output_type=Float64)]
fn {m}(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {{
    // Polars .ta receiver is `close` (inputs[0]), followed by `high` (inputs[1]) and `low` (inputs[2]);
    // core indicators expect `(high, low, close)`.
    super::drivers::eval_3in_1out_skip_nan(&inputs[1], &inputs[2], &inputs[0], quantwave_core::{struct_name}::new(kwargs.timeperiod))
}}
"""

for m in patterns.get("ta_4_in_1_out_default", []):
    struct_name = get_struct_name(m)
    rust_code += f"""
#[polars_expr(output_type=Float64)]
fn {m}(inputs: &[Series]) -> PolarsResult<Series> {{
    super::drivers::eval_4in_1out_skip_nan(&inputs[0], &inputs[1], &inputs[2], &inputs[3], quantwave_core::{struct_name}::new())
}}
"""

with open("quantwave-py/src/plugins/generated.rs", "w") as f:
    f.write(rust_code)
