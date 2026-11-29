//! Zero-copy Arrow buffer drivers for `quantwave-polars`.
//!
//! Takes a `cont_slice()` fast-path (`&[f64] -> Vec<f64>`) when inputs are
//! contiguous and null-free, falling back to `into_iter()` when nulls or
//! multiple chunks are present.

use polars::prelude::*;
use quantwave_core::traits::Next;

/// Evaluate a 1-input indicator over a `Float64Chunked`, mapping `null` to `f64::NAN`.
#[inline]
pub fn map_1in_1out_nan_on_null<I>(
    ca: &Float64Chunked,
    output_name: &str,
    mut indicator: I,
) -> Series
where
    I: Next<f64, Output = f64>,
{
    let values = if let Ok(slice) = ca.cont_slice() {
        let mut out = Vec::with_capacity(slice.len());
        for &v in slice {
            out.push(indicator.next(v));
        }
        out
    } else {
        let mut out = Vec::with_capacity(ca.len());
        for opt_v in ca {
            out.push(indicator.next(opt_v.unwrap_or(f64::NAN)));
        }
        out
    };
    Series::new(output_name.into(), values)
}

/// Evaluate a 2-input indicator over two `Float64Chunked` columns, mapping `null` to `f64::NAN`.
#[inline]
pub fn map_2in_1out_nan_on_null<I>(
    ca1: &Float64Chunked,
    ca2: &Float64Chunked,
    output_name: &str,
    mut indicator: I,
) -> Series
where
    I: Next<(f64, f64), Output = f64>,
{
    let values = if let (Ok(s1), Ok(s2)) = (ca1.cont_slice(), ca2.cont_slice()) {
        let mut out = Vec::with_capacity(s1.len().min(s2.len()));
        for (&v1, &v2) in s1.iter().zip(s2.iter()) {
            out.push(indicator.next((v1, v2)));
        }
        out
    } else {
        let mut out = Vec::with_capacity(ca1.len().min(ca2.len()));
        for (o1, o2) in ca1.into_iter().zip(ca2) {
            out.push(indicator.next((o1.unwrap_or(f64::NAN), o2.unwrap_or(f64::NAN))));
        }
        out
    };
    Series::new(output_name.into(), values)
}

/// Evaluate a 3-input indicator over three `Float64Chunked` columns, mapping `null` to `f64::NAN`.
#[inline]
pub fn map_3in_1out_nan_on_null<I>(
    ca1: &Float64Chunked,
    ca2: &Float64Chunked,
    ca3: &Float64Chunked,
    output_name: &str,
    mut indicator: I,
) -> Series
where
    I: Next<(f64, f64, f64), Output = f64>,
{
    let values =
        if let (Ok(s1), Ok(s2), Ok(s3)) = (ca1.cont_slice(), ca2.cont_slice(), ca3.cont_slice()) {
            let len = s1.len().min(s2.len()).min(s3.len());
            let mut out = Vec::with_capacity(len);
            for ((&v1, &v2), &v3) in s1.iter().zip(s2.iter()).zip(s3.iter()) {
                out.push(indicator.next((v1, v2, v3)));
            }
            out
        } else {
            let len = ca1.len().min(ca2.len()).min(ca3.len());
            let mut out = Vec::with_capacity(len);
            for ((o1, o2), o3) in ca1.into_iter().zip(ca2).zip(ca3) {
                out.push(indicator.next((
                    o1.unwrap_or(f64::NAN),
                    o2.unwrap_or(f64::NAN),
                    o3.unwrap_or(f64::NAN),
                )));
            }
            out
        };
    Series::new(output_name.into(), values)
}

/// Evaluate a 4-input indicator over four `Float64Chunked` columns, mapping `null` to `f64::NAN`.
#[inline]
pub fn map_4in_1out_nan_on_null<I>(
    ca1: &Float64Chunked,
    ca2: &Float64Chunked,
    ca3: &Float64Chunked,
    ca4: &Float64Chunked,
    output_name: &str,
    mut indicator: I,
) -> Series
where
    I: Next<(f64, f64, f64, f64), Output = f64>,
{
    let values = if let (Ok(s1), Ok(s2), Ok(s3), Ok(s4)) = (
        ca1.cont_slice(),
        ca2.cont_slice(),
        ca3.cont_slice(),
        ca4.cont_slice(),
    ) {
        let len = s1.len().min(s2.len()).min(s3.len()).min(s4.len());
        let mut out = Vec::with_capacity(len);
        for (((&v1, &v2), &v3), &v4) in s1.iter().zip(s2.iter()).zip(s3.iter()).zip(s4.iter()) {
            out.push(indicator.next((v1, v2, v3, v4)));
        }
        out
    } else {
        let len = ca1.len().min(ca2.len()).min(ca3.len()).min(ca4.len());
        let mut out = Vec::with_capacity(len);
        for (((o1, o2), o3), o4) in ca1.into_iter().zip(ca2).zip(ca3).zip(ca4) {
            out.push(indicator.next((
                o1.unwrap_or(f64::NAN),
                o2.unwrap_or(f64::NAN),
                o3.unwrap_or(f64::NAN),
                o4.unwrap_or(f64::NAN),
            )));
        }
        out
    };
    Series::new(output_name.into(), values)
}

#[cfg(test)]
mod tests {
    use super::*;
    use quantwave_core::SMA;

    #[test]
    fn fast_path_and_chunked_fallback_match() {
        let vals: Vec<f64> = (1..=20).map(|i| i as f64).collect();
        let contiguous = Float64Chunked::from_slice("x".into(), &vals);
        let chunked = {
            let mut a = Float64Chunked::from_slice("x".into(), &vals[..10]);
            let b = Float64Chunked::from_slice("x".into(), &vals[10..]);
            a.append(&b).expect("append chunks");
            a
        };
        assert!(contiguous.cont_slice().is_ok());
        assert!(chunked.cont_slice().is_err());

        let s_fast = map_1in_1out_nan_on_null(&contiguous, "sma", SMA::new(5));
        let s_slow = map_1in_1out_nan_on_null(&chunked, "sma", SMA::new(5));
        assert_eq!(s_fast, s_slow, "fast-path and fallback must match");
    }
}
