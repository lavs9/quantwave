//! Zero-copy Arrow buffer drivers for `quantwave-py` Polars expression plugins.
//!
//! Uses `cont_slice()` on contiguous, null-free `Float64Chunked` buffers to
//! avoid per-bar `Option<f64>` wrapping and validity-bitmap allocation, falling
//! back to `into_iter()` when nulls or multiple chunks are present.

use polars::prelude::*;
use quantwave_core::traits::Next;

/// Evaluate a 1-input indicator, passing `f64::NAN` on `null` while preserving
/// `null` validity in the output (used by SMA / EMA).
#[inline]
pub fn eval_1in_1out_pass_nan<I>(s: &Series, mut indicator: I) -> PolarsResult<Series>
where
    I: Next<f64, Output = f64>,
{
    let ca = s.f64()?;
    if let Ok(slice) = ca.cont_slice() {
        let mut out = Vec::with_capacity(slice.len());
        for &v in slice {
            out.push(indicator.next(v));
        }
        return Ok(Series::new(PlSmallStr::EMPTY, out));
    }

    let out: Float64Chunked = ca
        .into_iter()
        .map(|opt_v| match opt_v {
            Some(v) => Some(indicator.next(v)),
            None => {
                indicator.next(f64::NAN);
                None
            }
        })
        .collect();
    Ok(out.into_series())
}

/// Evaluate a 1-input indicator, emitting `f64::NAN` without stepping on `NaN`
/// inputs and preserving `null` validity in the output.
#[inline]
pub fn eval_1in_1out_skip_nan<I>(s: &Series, mut indicator: I) -> PolarsResult<Series>
where
    I: Next<f64, Output = f64>,
{
    let ca = s.f64()?;
    if let Ok(slice) = ca.cont_slice() {
        let mut out = Vec::with_capacity(slice.len());
        for &v in slice {
            out.push(if v.is_nan() {
                f64::NAN
            } else {
                indicator.next(v)
            });
        }
        return Ok(Series::new(PlSmallStr::EMPTY, out));
    }

    let out: Float64Chunked = ca
        .into_iter()
        .map(|opt_v| match opt_v {
            Some(v) if !v.is_nan() => Some(indicator.next(v)),
            Some(_) => Some(f64::NAN),
            None => None,
        })
        .collect();
    Ok(out.into_series())
}

/// Evaluate a 2-input indicator, emitting `f64::NAN` without stepping on `NaN`
/// inputs and preserving `null` validity in the output.
#[inline]
pub fn eval_2in_1out_skip_nan<I>(s0: &Series, s1: &Series, mut indicator: I) -> PolarsResult<Series>
where
    I: Next<(f64, f64), Output = f64>,
{
    let c0 = s0.f64()?;
    let c1 = s1.f64()?;
    if let (Ok(a), Ok(b)) = (c0.cont_slice(), c1.cont_slice()) {
        let mut out = Vec::with_capacity(a.len().min(b.len()));
        for (&va, &vb) in a.iter().zip(b.iter()) {
            out.push(if va.is_nan() || vb.is_nan() {
                f64::NAN
            } else {
                indicator.next((va, vb))
            });
        }
        return Ok(Series::new(PlSmallStr::EMPTY, out));
    }

    let out: Float64Chunked = c0
        .into_iter()
        .zip(c1)
        .map(|(oa, ob)| match (oa, ob) {
            (Some(va), Some(vb)) if !va.is_nan() && !vb.is_nan() => Some(indicator.next((va, vb))),
            (Some(_), Some(_)) => Some(f64::NAN),
            _ => None,
        })
        .collect();
    Ok(out.into_series())
}

/// Evaluate a 3-input indicator, emitting `f64::NAN` without stepping on `NaN`
/// inputs and preserving `null` validity in the output.
#[inline]
pub fn eval_3in_1out_skip_nan<I>(
    s0: &Series,
    s1: &Series,
    s2: &Series,
    mut indicator: I,
) -> PolarsResult<Series>
where
    I: Next<(f64, f64, f64), Output = f64>,
{
    let c0 = s0.f64()?;
    let c1 = s1.f64()?;
    let c2 = s2.f64()?;
    if let (Ok(a), Ok(b), Ok(c)) = (c0.cont_slice(), c1.cont_slice(), c2.cont_slice()) {
        let mut out = Vec::with_capacity(a.len().min(b.len()).min(c.len()));
        for ((&va, &vb), &vc) in a.iter().zip(b.iter()).zip(c.iter()) {
            out.push(if va.is_nan() || vb.is_nan() || vc.is_nan() {
                f64::NAN
            } else {
                indicator.next((va, vb, vc))
            });
        }
        return Ok(Series::new(PlSmallStr::EMPTY, out));
    }

    let out: Float64Chunked = c0
        .into_iter()
        .zip(c1)
        .zip(c2)
        .map(|((oa, ob), oc)| match (oa, ob, oc) {
            (Some(va), Some(vb), Some(vc)) if !va.is_nan() && !vb.is_nan() && !vc.is_nan() => {
                Some(indicator.next((va, vb, vc)))
            }
            (Some(_), Some(_), Some(_)) => Some(f64::NAN),
            _ => None,
        })
        .collect();
    Ok(out.into_series())
}

/// Evaluate a 4-input OHLC indicator, emitting `f64::NAN` without stepping on `NaN`
/// inputs and preserving `null` validity.
#[inline]
pub fn eval_4in_1out_skip_nan<I>(
    s0: &Series,
    s1: &Series,
    s2: &Series,
    s3: &Series,
    mut indicator: I,
) -> PolarsResult<Series>
where
    I: Next<(f64, f64, f64, f64), Output = f64>,
{
    let c0 = s0.f64()?;
    let c1 = s1.f64()?;
    let c2 = s2.f64()?;
    let c3 = s3.f64()?;
    if let (Ok(a), Ok(b), Ok(c), Ok(d)) = (
        c0.cont_slice(),
        c1.cont_slice(),
        c2.cont_slice(),
        c3.cont_slice(),
    ) {
        let len = a.len().min(b.len()).min(c.len()).min(d.len());
        let mut out = Vec::with_capacity(len);
        for (((&va, &vb), &vc), &vd) in a.iter().zip(b.iter()).zip(c.iter()).zip(d.iter()) {
            out.push(
                if va.is_nan() || vb.is_nan() || vc.is_nan() || vd.is_nan() {
                    f64::NAN
                } else {
                    indicator.next((va, vb, vc, vd))
                },
            );
        }
        return Ok(Series::new(PlSmallStr::EMPTY, out));
    }

    let out: Float64Chunked = c0
        .into_iter()
        .zip(c1)
        .zip(c2)
        .zip(c3)
        .map(|(((oa, ob), oc), od)| match (oa, ob, oc, od) {
            (Some(va), Some(vb), Some(vc), Some(vd))
                if !va.is_nan() && !vb.is_nan() && !vc.is_nan() && !vd.is_nan() =>
            {
                Some(indicator.next((va, vb, vc, vd)))
            }
            (Some(_), Some(_), Some(_), Some(_)) => Some(f64::NAN),
            _ => None,
        })
        .collect();
    Ok(out.into_series())
}
