//! Range-based OHLC volatility estimators (Parkinson, Garman-Klass, Rogers-Satchell, Yang-Zhang).

use crate::indicators::metadata::{IndicatorMetadata, ParamDef};
use crate::traits::Next;
use crate::utils::RingBuffer;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RollingMean {
    period: usize,
    buf: RingBuffer<f64>,
    sum: f64,
}

impl RollingMean {
    fn new(period: usize) -> Self {
        Self {
            period: period.max(1),
            buf: RingBuffer::with_capacity(period.max(1)),
            sum: 0.0,
        }
    }

    #[inline]
    fn push(&mut self, val: f64) -> Option<f64> {
        if self.buf.len() == self.period
            && let Some(old) = self.buf.pop_front()
        {
            self.sum -= old;
        }
        self.buf.push_back(val);
        self.sum += val;
        if self.buf.len() == self.period {
            Some(self.sum / self.period as f64)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RollingSampleVar {
    period: usize,
    buf: RingBuffer<f64>,
}

impl RollingSampleVar {
    fn new(period: usize) -> Self {
        Self {
            period: period.max(2),
            buf: RingBuffer::with_capacity(period.max(2)),
        }
    }

    #[inline]
    fn push(&mut self, val: f64) -> Option<f64> {
        if self.buf.len() == self.period {
            self.buf.pop_front();
        }
        self.buf.push_back(val);
        if self.buf.len() < self.period {
            return None;
        }
        let n = self.period as f64;
        let mean = self.buf.iter().sum::<f64>() / n;
        let ss: f64 = self.buf.iter().map(|&x| (x - mean) * (x - mean)).sum();
        Some(ss / (n - 1.0))
    }
}

/// Parkinson (1980) high-low range volatility estimator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParkinsonVolatility {
    period: usize,
    rolling: RollingMean,
}

impl ParkinsonVolatility {
    pub fn new(period: usize) -> Self {
        Self {
            period: period.max(1),
            rolling: RollingMean::new(period),
        }
    }
}

impl From<usize> for ParkinsonVolatility {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<(f64, f64, f64, f64)> for ParkinsonVolatility {
    type Output = f64;

    #[inline]
    fn next(&mut self, (_open, high, low, _close): (f64, f64, f64, f64)) -> Self::Output {
        if !high.is_finite() || !low.is_finite() || high <= 0.0 || low <= 0.0 || high < low {
            return f64::NAN;
        }
        let hl = (high / low).ln();
        let var_term = (hl * hl) / (4.0 * std::f64::consts::LN_2);
        self.rolling
            .push(var_term)
            .map_or(f64::NAN, |m| m.max(0.0).sqrt())
    }
}

/// Garman-Klass (1980) OHLC volatility estimator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GarmanKlassVolatility {
    period: usize,
    rolling: RollingMean,
}

impl GarmanKlassVolatility {
    pub fn new(period: usize) -> Self {
        Self {
            period: period.max(1),
            rolling: RollingMean::new(period),
        }
    }
}

impl From<usize> for GarmanKlassVolatility {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<(f64, f64, f64, f64)> for GarmanKlassVolatility {
    type Output = f64;

    #[inline]
    fn next(&mut self, (open, high, low, close): (f64, f64, f64, f64)) -> Self::Output {
        if !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || open <= 0.0
            || high <= 0.0
            || low <= 0.0
            || close <= 0.0
            || high < low
        {
            return f64::NAN;
        }
        let hl = (high / low).ln();
        let co = (close / open).ln();
        let coeff = 2.0 * std::f64::consts::LN_2 - 1.0;
        let var_term = 0.5 * hl * hl - coeff * co * co;
        self.rolling
            .push(var_term)
            .map_or(f64::NAN, |m| m.max(0.0).sqrt())
    }
}

/// Rogers-Satchell (1991) drift-independent OHLC volatility estimator.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RogersSatchellVolatility {
    period: usize,
    rolling: RollingMean,
}

impl RogersSatchellVolatility {
    pub fn new(period: usize) -> Self {
        Self {
            period: period.max(1),
            rolling: RollingMean::new(period),
        }
    }
}

impl From<usize> for RogersSatchellVolatility {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<(f64, f64, f64, f64)> for RogersSatchellVolatility {
    type Output = f64;

    #[inline]
    fn next(&mut self, (open, high, low, close): (f64, f64, f64, f64)) -> Self::Output {
        if !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || open <= 0.0
            || high <= 0.0
            || low <= 0.0
            || close <= 0.0
            || high < low
        {
            return f64::NAN;
        }
        let hc = (high / close).ln();
        let ho = (high / open).ln();
        let lc = (low / close).ln();
        let lo = (low / open).ln();
        let var_term = hc * ho + lc * lo;
        self.rolling
            .push(var_term)
            .map_or(f64::NAN, |m| m.max(0.0).sqrt())
    }
}

/// Yang-Zhang (2000) OHLC volatility estimator incorporating overnight jumps and drift.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct YangZhangVolatility {
    period: usize,
    k: f64,
    prev_close: Option<f64>,
    overnight_var: RollingSampleVar,
    open_close_var: RollingSampleVar,
    rs_mean: RollingMean,
}

impl YangZhangVolatility {
    pub fn new(period: usize) -> Self {
        let p = period.max(2);
        let p_f = p as f64;
        let k = 0.34 / (1.34 + (p_f + 1.0) / (p_f - 1.0));
        Self {
            period: p,
            k,
            prev_close: None,
            overnight_var: RollingSampleVar::new(p),
            open_close_var: RollingSampleVar::new(p),
            rs_mean: RollingMean::new(p),
        }
    }
}

impl From<usize> for YangZhangVolatility {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<(f64, f64, f64, f64)> for YangZhangVolatility {
    type Output = f64;

    #[inline]
    fn next(&mut self, (open, high, low, close): (f64, f64, f64, f64)) -> Self::Output {
        if !open.is_finite()
            || !high.is_finite()
            || !low.is_finite()
            || !close.is_finite()
            || open <= 0.0
            || high <= 0.0
            || low <= 0.0
            || close <= 0.0
            || high < low
        {
            return f64::NAN;
        }

        let Some(pc) = self.prev_close else {
            self.prev_close = Some(close);
            return f64::NAN;
        };
        self.prev_close = Some(close);

        let o = (open / pc).ln();
        let c = (close / open).ln();
        let rs = (high / close).ln() * (high / open).ln() + (low / close).ln() * (low / open).ln();

        let vo = self.overnight_var.push(o);
        let vc = self.open_close_var.push(c);
        let vrs = self.rs_mean.push(rs);

        match (vo, vc, vrs) {
            (Some(s2_o), Some(s2_c), Some(s2_rs)) => {
                (s2_o + self.k * s2_c + (1.0 - self.k) * s2_rs)
                    .max(0.0)
                    .sqrt()
            }
            _ => f64::NAN,
        }
    }
}

pub const PARKINSON_VOL_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Parkinson Volatility",
    description: "Range-based volatility estimator using high and low log-ratios.",
    usage: "Use as a higher-efficiency alternative to close-to-close volatility when intraday high/low extremes are available.",
    keywords: &["volatility", "range", "ohlc", "parkinson"],
    ehlers_summary: "Introduced by Michael Parkinson (1980), this estimator computes volatility from the squared log high-low range scaled by 1/(4 ln 2), achieving roughly 5x statistical efficiency over close-to-close variance under continuous geometric Brownian motion.",
    params: &[ParamDef {
        name: "period",
        default: "20",
        description: "Rolling estimation window",
    }],
    formula_source: "Parkinson, M. (1980), Journal of Business 53(1), 61-65",
    formula_latex: r#"\[\sigma_P = \sqrt{\frac{1}{4 n \ln 2} \sum_{i=1}^{n} \left(\ln \frac{H_i}{L_i}\right)^2}\]"#,
    gold_standard_file: "",
    category: "Volatility",
};

pub const GARMAN_KLASS_VOL_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Garman-Klass Volatility",
    description: "OHLC volatility estimator combining high-low range and open-close return.",
    usage: "Use for higher-precision intraday volatility estimation without overnight jump components.",
    keywords: &["volatility", "range", "ohlc", "garman-klass"],
    ehlers_summary: "Developed by Mark Garman and Michael Klass (1980), this estimator extends Parkinson by incorporating open and close prices to further reduce estimation variance when markets trade continuously.",
    params: &[ParamDef {
        name: "period",
        default: "20",
        description: "Rolling estimation window",
    }],
    formula_source: "Garman, M. B., & Klass, M. J. (1980), Journal of Business 53(1), 67-78",
    formula_latex: r#"\[\sigma_{GK} = \sqrt{\frac{1}{n} \sum_{i=1}^{n} \left[\frac{1}{2}\left(\ln \frac{H_i}{L_i}\right)^2 - (2\ln 2 - 1)\left(\ln \frac{C_i}{O_i}\right)^2\right]}\]"#,
    gold_standard_file: "",
    category: "Volatility",
};

pub const ROGERS_SATCHELL_VOL_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Rogers-Satchell Volatility",
    description: "Drift-independent OHLC range volatility estimator.",
    usage: "Use in strongly trending markets where non-zero drift would bias Parkinson or Garman-Klass.",
    keywords: &[
        "volatility",
        "range",
        "ohlc",
        "rogers-satchell",
        "drift-independent",
    ],
    ehlers_summary: "Proposed by Rogers and Satchell (1991), this estimator remains unbiased under arbitrary non-zero price drift by combining log(H/C)*log(H/O) and log(L/C)*log(L/O).",
    params: &[ParamDef {
        name: "period",
        default: "20",
        description: "Rolling estimation window",
    }],
    formula_source: "Rogers, L. C. G., & Satchell, S. E. (1991), Annals of Applied Probability 1(4), 504-512",
    formula_latex: r#"\[\sigma_{RS} = \sqrt{\frac{1}{n} \sum_{i=1}^{n} \left[\ln\frac{H_i}{C_i}\ln\frac{H_i}{O_i} + \ln\frac{L_i}{C_i}\ln\frac{L_i}{O_i}\right]}\]"#,
    gold_standard_file: "",
    category: "Volatility",
};

pub const YANG_ZHANG_VOL_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Yang-Zhang Volatility",
    description: "Minimum-variance OHLC volatility estimator handling both drift and overnight jumps.",
    usage: "Use as the most statistically efficient OHLC volatility estimator for equities and daily bars with opening gaps.",
    keywords: &["volatility", "range", "ohlc", "yang-zhang", "overnight-gap"],
    ehlers_summary: "Yang and Zhang (2000) combined overnight jump variance, open-to-close variance, and Rogers-Satchell range variance with optimal weighting k to achieve an unbiased, minimum-variance estimator under both drift and opening gaps.",
    params: &[ParamDef {
        name: "period",
        default: "20",
        description: "Rolling estimation window (minimum 2)",
    }],
    formula_source: "Yang, D., & Zhang, Q. (2000), Journal of Business 73(3), 477-492",
    formula_latex: r#"\[\sigma_{YZ} = \sqrt{\sigma_o^2 + k\sigma_c^2 + (1-k)\sigma_{rs}^2}, \quad k = \frac{0.34}{1.34 + \frac{n+1}{n-1}}\]"#,
    gold_standard_file: "",
    category: "Volatility",
};

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;
    use proptest::prelude::*;

    #[test]
    fn test_volatility_estimators_analytical_values() {
        // Constant zero-range bar -> 0 volatility for all 4 estimators
        let mut p = ParkinsonVolatility::new(3);
        let mut gk = GarmanKlassVolatility::new(3);
        let mut rs = RogersSatchellVolatility::new(3);
        let mut yz = YangZhangVolatility::new(3);

        for _ in 0..5 {
            let vp = p.next((100.0, 100.0, 100.0, 100.0));
            let vgk = gk.next((100.0, 100.0, 100.0, 100.0));
            let vrs = rs.next((100.0, 100.0, 100.0, 100.0));
            let vyz = yz.next((100.0, 100.0, 100.0, 100.0));
            if !vp.is_nan() {
                assert_relative_eq!(vp, 0.0, epsilon = 1e-12);
                assert_relative_eq!(vgk, 0.0, epsilon = 1e-12);
                assert_relative_eq!(vrs, 0.0, epsilon = 1e-12);
            }
            if !vyz.is_nan() {
                assert_relative_eq!(vyz, 0.0, epsilon = 1e-12);
            }
        }
    }

    #[test]
    fn test_parkinson_known_formula() {
        let mut p = ParkinsonVolatility::new(2);
        assert!(p.next((100.0, 110.0, 90.0, 105.0)).is_nan());
        let val = p.next((100.0, 110.0, 90.0, 105.0));
        let hl = (110.0_f64 / 90.0_f64).ln();
        let expected = (hl * hl / (4.0 * std::f64::consts::LN_2)).sqrt();
        assert_relative_eq!(val, expected, epsilon = 1e-12);
    }

    fn ohlc_bars(len: usize, raw: &[(f64, f64, f64, f64)]) -> Vec<(f64, f64, f64, f64)> {
        raw.iter()
            .take(len)
            .map(|&(a, b, c, d)| {
                let hi = a.max(b).max(c).max(d);
                let lo = a.min(b).min(c).min(d);
                (c, hi, lo, d)
            })
            .collect()
    }

    proptest! {
        #[test]
        fn test_parkinson_vol_parity(
            raw in prop::collection::vec((10.0f64..100.0, 10.0f64..100.0, 10.0f64..100.0, 10.0f64..100.0), 20..60),
        ) {
            let period = 10usize;
            let bars = ohlc_bars(raw.len(), &raw);
            let mut ind = ParkinsonVolatility::new(period);
            let got: Vec<f64> = bars.iter().map(|&b| ind.next(b)).collect();
            for (i, &v) in got.iter().enumerate() {
                if i + 1 < period {
                    prop_assert!(v.is_nan());
                } else {
                    let sum: f64 = bars[i + 1 - period..=i]
                        .iter()
                        .map(|&(_, h, l, _)| {
                            let hl = (h / l).ln();
                            (hl * hl) / (4.0 * std::f64::consts::LN_2)
                        })
                        .sum();
                    assert_relative_eq!(v, (sum / period as f64).max(0.0).sqrt(), epsilon = 1e-10);
                }
            }
        }

        #[test]
        fn test_garman_klass_vol_parity(
            raw in prop::collection::vec((10.0f64..100.0, 10.0f64..100.0, 10.0f64..100.0, 10.0f64..100.0), 20..60),
        ) {
            let period = 10usize;
            let bars = ohlc_bars(raw.len(), &raw);
            let mut ind = GarmanKlassVolatility::new(period);
            let got: Vec<f64> = bars.iter().map(|&b| ind.next(b)).collect();
            let coeff = 2.0 * std::f64::consts::LN_2 - 1.0;
            for (i, &v) in got.iter().enumerate() {
                if i + 1 < period {
                    prop_assert!(v.is_nan());
                } else {
                    let sum: f64 = bars[i + 1 - period..=i]
                        .iter()
                        .map(|&(o, h, l, c)| {
                            let hl = (h / l).ln();
                            let co = (c / o).ln();
                            0.5 * hl * hl - coeff * co * co
                        })
                        .sum();
                    assert_relative_eq!(v, (sum / period as f64).max(0.0).sqrt(), epsilon = 1e-10);
                }
            }
        }

        #[test]
        fn test_rogers_satchell_vol_parity(
            raw in prop::collection::vec((10.0f64..100.0, 10.0f64..100.0, 10.0f64..100.0, 10.0f64..100.0), 20..60),
        ) {
            let period = 10usize;
            let bars = ohlc_bars(raw.len(), &raw);
            let mut ind = RogersSatchellVolatility::new(period);
            let got: Vec<f64> = bars.iter().map(|&b| ind.next(b)).collect();
            for (i, &v) in got.iter().enumerate() {
                if i + 1 < period {
                    prop_assert!(v.is_nan());
                } else {
                    let sum: f64 = bars[i + 1 - period..=i]
                        .iter()
                        .map(|&(o, h, l, c)| {
                            (h / c).ln() * (h / o).ln() + (l / c).ln() * (l / o).ln()
                        })
                        .sum();
                    assert_relative_eq!(v, (sum / period as f64).max(0.0).sqrt(), epsilon = 1e-10);
                }
            }
        }

        #[test]
        fn test_yang_zhang_vol_parity(
            raw in prop::collection::vec((10.0f64..100.0, 10.0f64..100.0, 10.0f64..100.0, 10.0f64..100.0), 20..60),
        ) {
            let period = 10usize;
            let bars = ohlc_bars(raw.len(), &raw);
            let mut ind = YangZhangVolatility::new(period);
            let got: Vec<f64> = bars.iter().map(|&b| ind.next(b)).collect();
            let p_f = period as f64;
            let k = 0.34 / (1.34 + (p_f + 1.0) / (p_f - 1.0));
            for (i, &v) in got.iter().enumerate() {
                if i < period {
                    prop_assert!(v.is_nan());
                } else {
                    let window = &bars[i + 1 - period..=i];
                    let prev_closes = &bars[i - period..i];
                    let o_rets: Vec<f64> = window.iter().zip(prev_closes.iter())
                        .map(|(&(o, _, _, _), &(_, _, _, pc))| (o / pc).ln())
                        .collect();
                    let c_rets: Vec<f64> = window.iter().map(|&(o, _, _, c)| (c / o).ln()).collect();
                    let rs_mean: f64 = window.iter()
                        .map(|&(o, h, l, c)| (h / c).ln() * (h / o).ln() + (l / c).ln() * (l / o).ln())
                        .sum::<f64>() / p_f;
                    let o_mean = o_rets.iter().sum::<f64>() / p_f;
                    let c_mean = c_rets.iter().sum::<f64>() / p_f;
                    let s2_o = o_rets.iter().map(|&x| (x - o_mean).powi(2)).sum::<f64>() / (p_f - 1.0);
                    let s2_c = c_rets.iter().map(|&x| (x - c_mean).powi(2)).sum::<f64>() / (p_f - 1.0);
                    let expected = (s2_o + k * s2_c + (1.0 - k) * rs_mean).max(0.0).sqrt();
                    assert_relative_eq!(v, expected, epsilon = 1e-10);
                }
            }
        }
    }
}
