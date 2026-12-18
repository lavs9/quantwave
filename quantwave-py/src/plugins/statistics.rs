use polars::prelude::*;
use pyo3_polars::derive::polars_expr;
use serde::Deserialize;

use quantwave_core::indicators::incremental::statistics_ta::{
    TaBETA, TaCORREL, TaLINEARREG, TaLINEARREG_ANGLE, TaLINEARREG_INTERCEPT, TaLINEARREG_SLOPE,
    TaSTDDEV, TaTSF, TaVAR,
};
use quantwave_core::indicators::series_norm::{PercentRank, Zscore};

#[derive(Deserialize)]
struct SinglePeriodKwargs {
    timeperiod: usize,
}

#[derive(Deserialize)]
struct DevKwargs {
    timeperiod: usize,
    nbdev: f64,
}

#[derive(Deserialize)]
struct PeriodKwargs {
    period: usize,
}

#[polars_expr(output_type=Float64)]
fn stddev(inputs: &[Series], kwargs: DevKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        TaSTDDEV::new(kwargs.timeperiod, kwargs.nbdev),
    )
}

#[polars_expr(output_type=Float64)]
fn var(inputs: &[Series], kwargs: DevKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], TaVAR::new(kwargs.timeperiod, kwargs.nbdev))
}

#[polars_expr(output_type=Float64)]
fn linearreg(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], TaLINEARREG::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn linearreg_slope(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], TaLINEARREG_SLOPE::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn linearreg_intercept(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        TaLINEARREG_INTERCEPT::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn linearreg_angle(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], TaLINEARREG_ANGLE::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn tsf(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], TaTSF::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn correl(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], TaCORREL::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn beta(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], TaBETA::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn percent_rank(inputs: &[Series], kwargs: PeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_pass_nan(&inputs[0], PercentRank::new(kwargs.period))
}

#[polars_expr(output_type=Float64)]
fn zscore(inputs: &[Series], kwargs: PeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_pass_nan(&inputs[0], Zscore::new(kwargs.period))
}
