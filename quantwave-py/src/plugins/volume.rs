use polars::prelude::*;
use pyo3_polars::derive::polars_expr;
use serde::Deserialize;

use quantwave_core::indicators::incremental::volume_ta::{AD, ADOSC};
use quantwave_core::traits::Next;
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
    let high = inputs[0].f64()?;
    let low = inputs[1].f64()?;
    let close = inputs[2].f64()?;
    let volume = inputs[3].f64()?;

    let mut indicator = AD::new();

    let out: Float64Chunked = high
        .into_iter()
        .zip(low.into_iter())
        .zip(close.into_iter())
        .zip(volume.into_iter())
        .map(|(((h, l), c), v)| match (h, l, c, v) {
            (Some(hv), Some(lv), Some(cv), Some(vv))
                if !hv.is_nan() && !lv.is_nan() && !cv.is_nan() && !vv.is_nan() =>
            {
                Some(indicator.next((hv, lv, cv, vv)))
            }
            (Some(_), Some(_), Some(_), Some(_)) => Some(f64::NAN),
            _ => None,
        })
        .collect();

    Ok(out.into_series())
}

#[polars_expr(output_type=Float64)]
fn adosc(inputs: &[Series], kwargs: AdoscKwargs) -> PolarsResult<Series> {
    let high = inputs[0].f64()?;
    let low = inputs[1].f64()?;
    let close = inputs[2].f64()?;
    let volume = inputs[3].f64()?;

    let mut indicator = ADOSC::new(kwargs.fastperiod, kwargs.slowperiod);

    let out: Float64Chunked = high
        .into_iter()
        .zip(low.into_iter())
        .zip(close.into_iter())
        .zip(volume.into_iter())
        .map(|(((h, l), c), v)| match (h, l, c, v) {
            (Some(hv), Some(lv), Some(cv), Some(vv))
                if !hv.is_nan() && !lv.is_nan() && !cv.is_nan() && !vv.is_nan() =>
            {
                Some(indicator.next((hv, lv, cv, vv)))
            }
            (Some(_), Some(_), Some(_), Some(_)) => Some(f64::NAN),
            _ => None,
        })
        .collect();

    Ok(out.into_series())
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
