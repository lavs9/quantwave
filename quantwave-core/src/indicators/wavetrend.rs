use crate::indicators::metadata::{IndicatorMetadata, ParamDef};
use crate::indicators::smoothing::{EMA, SMA};
use crate::traits::Next;

/// WaveTrend Oscillator
/// Often referred to as "LazyBear's WaveTrend" on TradingView.
/// WT1 = EMA(CI, n2)
/// WT2 = SMA(WT1, n3)
/// where:
/// CI = (AP - ESA) / (0.015 * D)
/// AP = (High + Low + Close) / 3
/// ESA = EMA(AP, n1)
/// D = EMA(|AP - ESA|, n1)
#[derive(Debug, Clone)]
pub struct WaveTrend {
    esa_ema: EMA,
    d_ema: EMA,
    wt1_ema: EMA,
    wt2_sma: SMA,
}

impl WaveTrend {
    pub fn new(n1: usize, n2: usize, n3: usize) -> Self {
        Self {
            esa_ema: EMA::new(n1),
            d_ema: EMA::new(n1),
            wt1_ema: EMA::new(n2),
            wt2_sma: SMA::new(n3),
        }
    }
}

impl Next<(f64, f64, f64)> for WaveTrend {
    type Output = (f64, f64); // (WT1, WT2)

    fn next(&mut self, (high, low, close): (f64, f64, f64)) -> Self::Output {
        let ap = (high + low + close) / 3.0;
        let esa = self.esa_ema.next(ap);
        let d_raw = (ap - esa).abs();
        let d = self.d_ema.next(d_raw);

        let ci = if d != 0.0 {
            (ap - esa) / (0.015 * d)
        } else {
            0.0
        };

        let wt1 = self.wt1_ema.next(ci);
        let wt2 = self.wt2_sma.next(wt1);

        (wt1, wt2)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde::Deserialize;
    use std::fs;
    use std::path::Path;

    #[derive(Debug, Deserialize)]
    struct WaveTrendCase {
        high: Vec<f64>,
        low: Vec<f64>,
        close: Vec<f64>,
        expected_wt1: Vec<f64>,
        expected_wt2: Vec<f64>,
    }

    #[test]
    fn test_wavetrend_gold_standard() {
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        let manifest_path = Path::new(&manifest_dir);
        let path = manifest_path.join("tests/gold_standard/wavetrend_10_21_4.json");
        let path = if path.exists() {
            path
        } else {
            manifest_path
                .parent()
                .unwrap()
                .join("tests/gold_standard/wavetrend_10_21_4.json")
        };
        let content = fs::read_to_string(path).unwrap();
        let case: WaveTrendCase = serde_json::from_str(&content).unwrap();

        let mut wt = WaveTrend::new(10, 21, 4);
        for i in 0..case.high.len() {
            let (wt1, wt2) = wt.next((case.high[i], case.low[i], case.close[i]));
            approx::assert_relative_eq!(wt1, case.expected_wt1[i], epsilon = 1e-6);
            approx::assert_relative_eq!(wt2, case.expected_wt2[i], epsilon = 1e-6);
        }
    }

    fn wavetrend_reference(
        data: &[(f64, f64, f64)],
        n1: usize,
        n2: usize,
        n3: usize,
    ) -> Vec<(f64, f64)> {
        let a1 = 2.0 / (n1 as f64 + 1.0);
        let a2 = 2.0 / (n2 as f64 + 1.0);
        let mut esa = 0.0;
        let mut d = 0.0;
        let mut wt1 = 0.0;
        let mut wt1_hist = Vec::with_capacity(data.len());
        let mut out = Vec::with_capacity(data.len());

        for (i, &(high, low, close)) in data.iter().enumerate() {
            let ap = (high + low + close) / 3.0;
            esa = if i == 0 {
                ap
            } else {
                a1 * ap + (1.0 - a1) * esa
            };
            let d_raw = (ap - esa).abs();
            d = if i == 0 {
                d_raw
            } else {
                a1 * d_raw + (1.0 - a1) * d
            };
            let ci = if d != 0.0 {
                (ap - esa) / (0.015 * d)
            } else {
                0.0
            };
            wt1 = if i == 0 {
                ci
            } else {
                a2 * ci + (1.0 - a2) * wt1
            };
            wt1_hist.push(wt1);
            let start = (i + 1).saturating_sub(n3);
            let win = &wt1_hist[start..=i];
            let wt2 = win.iter().sum::<f64>() / win.len() as f64;
            out.push((wt1, wt2));
        }
        out
    }

    proptest! {
        #[test]
        fn test_wavetrend_parity(input in prop::collection::vec((0.0..100.0, 0.0..100.0, 0.0..100.0), 1..100)) {
            let mut adj_input = Vec::with_capacity(input.len());
            for (h, l, c) in input {
                let h_f: f64 = h;
                let l_f: f64 = l;
                let c_f: f64 = c;
                let high = h_f.max(l_f).max(c_f);
                let low = l_f.min(h_f).min(c_f);
                adj_input.push((high, low, c_f));
            }

            let n1 = 10;
            let n2 = 21;
            let n3 = 4;
            let mut wt = WaveTrend::new(n1, n2, n3);
            let mut streaming_results = Vec::with_capacity(adj_input.len());
            for &val in &adj_input {
                streaming_results.push(wt.next(val));
            }

            let ref_results = wavetrend_reference(&adj_input, n1, n2, n3);

            for (s, r) in streaming_results.iter().zip(ref_results.iter()) {
                approx::assert_relative_eq!(s.0, r.0, epsilon = 1e-6);
                approx::assert_relative_eq!(s.1, r.1, epsilon = 1e-6);
            }
        }
    }

    #[test]
    fn test_wavetrend_basic() {
        let mut wt = WaveTrend::new(10, 21, 4);

        // Feed some dummy data
        for i in 0..50 {
            let val = 100.0 + (i as f64).sin() * 5.0;
            let (wt1, wt2) = wt.next((val + 1.0, val - 1.0, val));
            if i >= 10 {
                assert!(!wt1.is_nan());
                assert!(!wt2.is_nan());
            }
        }
    }
}

pub const WAVETREND_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "WaveTrend Oscillator",
    description: "WaveTrend is an oscillator that helps identify overbought and oversold conditions.",
    usage: "Use as a momentum oscillator to identify overbought and oversold conditions. WaveTrend crossovers at extreme levels provide high-probability mean-reversion entry signals.",
    keywords: &["oscillator", "momentum", "overbought", "oversold", "ehlers"],
    ehlers_summary: "WaveTrend (popularized as LazyBear WaveTrend on TradingView) computes a channel index by normalizing price deviation from an EMA by the smoothed absolute deviation. A second EMA of this index produces the signal line. Extreme values (±60) with WT1-WT2 crossovers are the classic trade trigger.",
    params: &[
        ParamDef {
            name: "n1",
            default: "10",
            description: "Channel Length",
        },
        ParamDef {
            name: "n2",
            default: "21",
            description: "Average Length",
        },
        ParamDef {
            name: "n3",
            default: "4",
            description: "Signal Length (WT2 = SMA(WT1, n3))",
        },
    ],
    formula_source: "https://www.tradingview.com/script/2KE8wTuF-Indicator-WaveTrend-Oscillator-WT/",
    formula_latex: r#"
\[
WT_1 = EMA(ESA, n_2)
\]
"#,
    gold_standard_file: "wavetrend.json",
    category: "Ehlers DSP",
};
