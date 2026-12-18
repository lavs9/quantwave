use polars::prelude::*;
use pyo3_polars::derive::polars_expr;
use serde::Deserialize;

use quantwave_core::indicators::incremental::volume_ta::{AD, ADOSC};
use quantwave_core::{
    AmihudIlliquidity, KyleLambda, Microprice, OrderFlowImbalance, RollSpread, VolumeClockedEma,
    Vpin,
};

#[derive(Deserialize)]
struct SinglePeriodKwargs {
    timeperiod: usize,
}

#[derive(Deserialize)]
struct VpinKwargs {
    bucket_size: f64,
    n_buckets: usize,
}

#[derive(Deserialize)]
struct AdoscKwargs {
    fastperiod: usize,
    slowperiod: usize,
}

#[polars_expr(output_type=Float64)]
fn ad(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        AD::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn adosc(inputs: &[Series], kwargs: AdoscKwargs) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        ADOSC::new(kwargs.fastperiod, kwargs.slowperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn vpin(inputs: &[Series], kwargs: VpinKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        Vpin::new(kwargs.bucket_size, kwargs.n_buckets),
    )
}

#[polars_expr(output_type=Float64)]
fn amihud_illiquidity(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        AmihudIlliquidity::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn roll_spread(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], RollSpread::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn kyle_lambda(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        KyleLambda::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn microprice(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        Microprice::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn order_flow_imbalance(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        OrderFlowImbalance::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn volume_clocked_ema(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        VolumeClockedEma::new(kwargs.timeperiod),
    )
}
