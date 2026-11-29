use polars::prelude::*;
use pyo3_polars::derive::polars_expr;
use serde::Deserialize;

#[derive(Deserialize)]
pub struct SinglePeriodKwargs {
    pub timeperiod: usize,
}

#[polars_expr(output_type=Float64)]
fn acos(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::ACOS::new())
}

#[polars_expr(output_type=Float64)]
fn asin(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::ASIN::new())
}

#[polars_expr(output_type=Float64)]
fn atan(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::ATAN::new())
}

#[polars_expr(output_type=Float64)]
fn ceil(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::CEIL::new())
}

#[polars_expr(output_type=Float64)]
fn cos(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::COS::new())
}

#[polars_expr(output_type=Float64)]
fn cosh(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::COSH::new())
}

#[polars_expr(output_type=Float64)]
fn exp(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::EXP::new())
}

#[polars_expr(output_type=Float64)]
fn floor(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::FLOOR::new())
}

#[polars_expr(output_type=Float64)]
fn ln(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::LN::new())
}

#[polars_expr(output_type=Float64)]
fn log10(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::LOG10::new())
}

#[polars_expr(output_type=Float64)]
fn sin(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::SIN::new())
}

#[polars_expr(output_type=Float64)]
fn sinh(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::SINH::new())
}

#[polars_expr(output_type=Float64)]
fn sqrt(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::SQRT::new())
}

#[polars_expr(output_type=Float64)]
fn tan(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::TAN::new())
}

#[polars_expr(output_type=Float64)]
fn tanh(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::TANH::new())
}

#[polars_expr(output_type=Float64)]
fn max(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::MAX::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn maxindex(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        quantwave_core::MAXINDEX::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn min(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::MIN::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn minindex(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        quantwave_core::MININDEX::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn sum(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::SUM::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn ta_linearreg(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        quantwave_core::TaLINEARREG::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn ta_linearreg_angle(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        quantwave_core::TaLINEARREG_ANGLE::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn ta_linearreg_intercept(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        quantwave_core::TaLINEARREG_INTERCEPT::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn ta_linearreg_slope(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        quantwave_core::TaLINEARREG_SLOPE::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn ta_tsf(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(
        &inputs[0],
        quantwave_core::TaTSF::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn wma(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_1in_1out_skip_nan(&inputs[0], quantwave_core::WMA::new(kwargs.timeperiod))
}

#[polars_expr(output_type=Float64)]
fn add(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], quantwave_core::ADD::new())
}

#[polars_expr(output_type=Float64)]
fn div(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], quantwave_core::DIV::new())
}

#[polars_expr(output_type=Float64)]
fn mult(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], quantwave_core::MULT::new())
}

#[polars_expr(output_type=Float64)]
fn obv(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], quantwave_core::OBV::new())
}

#[polars_expr(output_type=Float64)]
fn sub(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(&inputs[0], &inputs[1], quantwave_core::SUB::new())
}

#[polars_expr(output_type=Float64)]
fn ta_beta(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        quantwave_core::TaBETA::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn ta_correl(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    super::drivers::eval_2in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        quantwave_core::TaCORREL::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn ta_trange(inputs: &[Series]) -> PolarsResult<Series> {
    // Polars .ta receiver is `close` (inputs[0]), followed by `high` (inputs[1]) and `low` (inputs[2]);
    // core indicators expect `(high, low, close)`.
    super::drivers::eval_3in_1out_skip_nan(
        &inputs[1],
        &inputs[2],
        &inputs[0],
        quantwave_core::TaTRANGE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn ta_atr(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    // Polars .ta receiver is `close` (inputs[0]), followed by `high` (inputs[1]) and `low` (inputs[2]);
    // core indicators expect `(high, low, close)`.
    super::drivers::eval_3in_1out_skip_nan(
        &inputs[1],
        &inputs[2],
        &inputs[0],
        quantwave_core::TaATR::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn ta_natr(inputs: &[Series], kwargs: SinglePeriodKwargs) -> PolarsResult<Series> {
    // Polars .ta receiver is `close` (inputs[0]), followed by `high` (inputs[1]) and `low` (inputs[2]);
    // core indicators expect `(high, low, close)`.
    super::drivers::eval_3in_1out_skip_nan(
        &inputs[1],
        &inputs[2],
        &inputs[0],
        quantwave_core::TaNATR::new(kwargs.timeperiod),
    )
}

#[polars_expr(output_type=Float64)]
fn bop(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::BOP::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_2crows(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDL2CROWS::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_3blackcrows(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDL3BLACKCROWS::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_3inside(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDL3INSIDE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_3linestrike(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDL3LINESTRIKE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_3outside(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDL3OUTSIDE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_3starsinsouth(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDL3STARSINSOUTH::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_3whitesoldiers(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDL3WHITESOLDIERS::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_abandonedbaby(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLABANDONEDBABY::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_advanceblock(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLADVANCEBLOCK::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_belthold(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLBELTHOLD::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_breakaway(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLBREAKAWAY::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_closingmarubozu(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLCLOSINGMARUBOZU::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_concealbabyswall(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLCONCEALBABYSWALL::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_counterattack(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLCOUNTERATTACK::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_darkcloudcover(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLDARKCLOUDCOVER::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_doji(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLDOJI::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_dojistar(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLDOJISTAR::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_dragonflydoji(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLDRAGONFLYDOJI::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_engulfing(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLENGULFING::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_eveningdojistar(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLEVENINGDOJISTAR::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_eveningstar(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLEVENINGSTAR::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_gapsidesidewhite(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLGAPSIDESIDEWHITE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_gravestonedoji(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLGRAVESTONEDOJI::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_hammer(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLHAMMER::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_hangingman(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLHANGINGMAN::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_harami(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLHARAMI::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_haramicross(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLHARAMICROSS::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_highwave(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLHIGHWAVE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_hikkake(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLHIKKAKE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_hikkakemod(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLHIKKAKEMOD::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_homingpigeon(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLHOMINGPIGEON::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_identical3crows(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLIDENTICAL3CROWS::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_inneck(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLINNECK::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_invertedhammer(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLINVERTEDHAMMER::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_kicking(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLKICKING::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_kickingbylength(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLKICKINGBYLENGTH::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_ladderbottom(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLLADDERBOTTOM::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_longleggeddoji(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLLONGLEGGEDDOJI::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_longline(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLLONGLINE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_marubozu(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLMARUBOZU::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_matchinglow(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLMATCHINGLOW::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_mathold(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLMATHOLD::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_morningdojistar(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLMORNINGDOJISTAR::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_morningstar(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLMORNINGSTAR::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_onneck(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLONNECK::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_piercing(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLPIERCING::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_rickshawman(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLRICKSHAWMAN::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_risefall3methods(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLRISEFALL3METHODS::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_separatinglines(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLSEPARATINGLINES::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_shootingstar(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLSHOOTINGSTAR::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_shortline(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLSHORTLINE::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_spinningtop(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLSPINNINGTOP::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_stalledpattern(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLSTALLEDPATTERN::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_sticksandwich(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLSTICKSANDWICH::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_takuri(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLTAKURI::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_tasukigap(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLTASUKIGAP::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_thrusting(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLTHRUSTING::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_tristar(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLTRISTAR::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_unique3river(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLUNIQUE3RIVER::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_upsidegap2crows(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLUPSIDEGAP2CROWS::new(),
    )
}

#[polars_expr(output_type=Float64)]
fn cdl_xsidegap3methods(inputs: &[Series]) -> PolarsResult<Series> {
    super::drivers::eval_4in_1out_skip_nan(
        &inputs[0],
        &inputs[1],
        &inputs[2],
        &inputs[3],
        quantwave_core::CDLXSIDEGAP3METHODS::new(),
    )
}
