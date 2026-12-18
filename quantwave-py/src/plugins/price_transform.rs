use polars::prelude::*;
use pyo3_polars::derive::polars_expr;

use quantwave_core::indicators::incremental::price_transform::{
    AVGPRICE, MEDPRICE, TYPPRICE, WCLPRICE,
};

#[polars_expr(output_type=Float64)]
fn avgprice(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        AVGPRICE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn medprice(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], MEDPRICE::new())
}

#[polars_expr(output_type=Float64)]
fn typprice(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_3in_1out_skip_nan(&inputs[0], &inputs[1], &inputs[2], TYPPRICE::new())
}

#[polars_expr(output_type=Float64)]
fn wclprice(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_3in_1out_skip_nan(&inputs[0], &inputs[1], &inputs[2], WCLPRICE::new())
}
