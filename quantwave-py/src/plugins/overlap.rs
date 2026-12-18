use polars::prelude::*;
use pyo3_polars::derive::polars_expr;
use serde::Deserialize;

use quantwave_core::MaType;
use quantwave_core::indicators::incremental::dema::DEMA;
use quantwave_core::indicators::incremental::macd_ext::{MACDEXT, MACDFIX};
use quantwave_core::indicators::incremental::overlap_ta::{KAMA, MIDPOINT, MIDPRICE, T3, TRIMA};
use quantwave_core::traits::Next;

#[derive(Deserialize)]
struct SinglePeriodKwargs {
    timeperiod: usize,
}

#[polars_expr(output_type=Float64)]
fn trima(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], TRIMA::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn midpoint(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], MIDPOINT::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn midprice(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], MIDPRICE::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn kama(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], KAMA::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn efficiency_ratio(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        quantwave_core::EfficiencyRatio::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn parkinson_vol(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::ParkinsonVolatility::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn garman_klass_vol(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::GarmanKlassVolatility::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn rogers_satchell_vol(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::RogersSatchellVolatility::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn yang_zhang_vol(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::YangZhangVolatility::new(kwargs.timeperiod),
    )
}

#[derive(Deserialize)]
struct T3Kwargs {
    timeperiod: usize,
    vfactor: f64,
}

#[polars_expr(output_type=Float64)]
fn t3(inputs: &[Series], kwargs: T3Kwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], T3::new(kwargs.timeperiod, kwargs.vfactor))
}

#[polars_expr(output_type=Float64)]
fn dema(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], DEMA::new(kwargs.timeperiod))
}

#[derive(Deserialize)]
struct MacdExtKwargs {
    fastperiod: usize,
    fastmatype: u8,
    slowperiod: usize,
    slowmatype: u8,
    signalperiod: usize,
    signalmatype: u8,
}

pub fn macd_ext_output(_: &[Field]) -> PolarsResult<Field> {
    Ok(Field::new(
        "macdext".into(),
        DataType::Struct(vec![
            Field::new("macd".into(), DataType::Float64),
            Field::new("signal".into(), DataType::Float64),
            Field::new("hist".into(), DataType::Float64),
        ]),
    ))
}

fn u8_to_matype(matype: u8) -> MaType {
    MaType::from_u8_or_sma(matype)
}

fn eval_macd_struct<I: Next<f64, Output = (f64, f64, f64)>>(
    s: &Series,
    out_name: &str,
    mut indicator: I,
) -> PolarsResult<Series> {
    let ca = s.f64()?;
    let len = ca.len();
    if let Ok(slice) = ca.cont_slice() {
        let mut macd_vec = Vec::with_capacity(len);
        let mut signal_vec = Vec::with_capacity(len);
        let mut hist_vec = Vec::with_capacity(len);
        for &v in slice {
            if v.is_nan() {
                macd_vec.push(f64::NAN);
                signal_vec.push(f64::NAN);
                hist_vec.push(f64::NAN);
            } else {
                let (m, sig, h) = indicator.next(v);
                macd_vec.push(m);
                signal_vec.push(sig);
                hist_vec.push(h);
            }
        }
        let series_vec = [
            Float64Chunked::from_vec("macd".into(), macd_vec).into_series(),
            Float64Chunked::from_vec("signal".into(), signal_vec).into_series(),
            Float64Chunked::from_vec("hist".into(), hist_vec).into_series(),
        ];
        let out = StructChunked::from_series(out_name.into(), len, series_vec.iter())?;
        return Ok(out.into_series());
    }

    let mut macd_vec = Vec::with_capacity(len);
    let mut signal_vec = Vec::with_capacity(len);
    let mut hist_vec = Vec::with_capacity(len);
    for opt_v in ca.into_iter() {
        match opt_v {
            Some(v) if !v.is_nan() => {
                let (m, sig, h) = indicator.next(v);
                macd_vec.push(Some(m));
                signal_vec.push(Some(sig));
                hist_vec.push(Some(h));
            }
            Some(_) => {
                macd_vec.push(Some(f64::NAN));
                signal_vec.push(Some(f64::NAN));
                hist_vec.push(Some(f64::NAN));
            }
            None => {
                macd_vec.push(None);
                signal_vec.push(None);
                hist_vec.push(None);
            }
        }
    }
    let series_vec = [
        Float64Chunked::new("macd".into(), macd_vec).into_series(),
        Float64Chunked::new("signal".into(), signal_vec).into_series(),
        Float64Chunked::new("hist".into(), hist_vec).into_series(),
    ];
    let out = StructChunked::from_series(out_name.into(), len, series_vec.iter())?;
    Ok(out.into_series())
}

#[polars_expr(output_type_func=macd_ext_output)]
fn macdext(inputs: &[Series], kwargs: MacdExtKwargs) -> PolarsResult<Series> {
    let indicator = MACDEXT::new(
        kwargs.fastperiod,
        u8_to_matype(kwargs.fastmatype),
        kwargs.slowperiod,
        u8_to_matype(kwargs.slowmatype),
        kwargs.signalperiod,
        u8_to_matype(kwargs.signalmatype),
    );
    eval_macd_struct(&inputs[0], "macdext", indicator)
}

#[derive(Deserialize)]
struct MacdFixKwargs {
    signalperiod: usize,
}

#[polars_expr(output_type_func=macd_ext_output)]
fn macdfix(inputs: &[Series], kwargs: MacdFixKwargs) -> PolarsResult<Series> {
    eval_macd_struct(&inputs[0], "macdfix", MACDFIX::new(kwargs.signalperiod))
}
