use crate::indicators::metadata::{IndicatorMetadata, ParamDef};
use crate::traits::Next;
use crate::utils::RingBuffer as VecDeque;

/// Kaufman's Adaptive Moving Average (KAMA)
///
/// KAMA is an adaptive moving average that adjusts its smoothing based on the
/// efficiency of price movement (signal-to-noise ratio).
#[derive(Debug, Clone)]
pub struct Kama {
    period: usize,
    fast_sc: f64,
    slow_sc: f64,
    window: VecDeque<f64>,
    prev_kama: Option<f64>,
}

impl Kama {
    pub fn new(period: usize, fast_period: usize, slow_period: usize) -> Self {
        let fast_sc = 2.0 / (fast_period as f64 + 1.0);
        let slow_sc = 2.0 / (slow_period as f64 + 1.0);

        Self {
            period,
            fast_sc,
            slow_sc,
            window: VecDeque::with_capacity(period + 1),
            prev_kama: None,
        }
    }
}

impl Default for Kama {
    fn default() -> Self {
        Self::new(10, 2, 30)
    }
}

impl Next<f64> for Kama {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        self.window.push_front(input);
        if self.window.len() > self.period + 1 {
            self.window.pop_back();
        }

        if self.window.len() <= self.period {
            if self.prev_kama.is_none() {
                self.prev_kama = Some(input);
            }
            return input;
        }

        // Efficiency Ratio (ER)
        // Signal = abs(Price - Price[N])
        let oldest = self.window.back().copied().unwrap_or(input);
        let signal = (input - oldest).abs();

        // Noise = sum(abs(Price - Price[1]), N)
        let mut noise = 0.0;
        for i in 0..self.period {
            noise += (self.window[i] - self.window[i + 1]).abs();
        }

        let er = if noise != 0.0 { signal / noise } else { 0.0 };

        // Smoothing Constant (SC)
        let sc = (er * (self.fast_sc - self.slow_sc) + self.slow_sc).powi(2);

        // KAMA
        let prev = self.prev_kama.unwrap_or(input);
        let kama = prev + sc * (input - prev);
        self.prev_kama = Some(kama);

        kama
    }
}

/// Standalone Kaufman Efficiency Ratio (ER) in `[0.0, 1.0]`.
///
/// Measures directional price efficiency as `|C_t - C_{t-n}| / sum(|C_i - C_{i-1}|)`.
#[derive(Debug, Clone)]
pub struct EfficiencyRatio {
    period: usize,
    window: VecDeque<f64>,
}

impl EfficiencyRatio {
    pub fn new(period: usize) -> Self {
        let p = period.max(1);
        Self {
            period: p,
            window: VecDeque::with_capacity(p + 1),
        }
    }
}

impl From<usize> for EfficiencyRatio {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Default for EfficiencyRatio {
    fn default() -> Self {
        Self::new(10)
    }
}

impl Next<f64> for EfficiencyRatio {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        if !input.is_finite() {
            return f64::NAN;
        }
        self.window.push_front(input);
        if self.window.len() > self.period + 1 {
            self.window.pop_back();
        }
        if self.window.len() <= self.period {
            return f64::NAN;
        }
        let oldest = self.window.back().copied().unwrap_or(input);
        let signal = (input - oldest).abs();
        let mut noise = 0.0;
        for i in 0..self.period {
            noise += (self.window[i] - self.window[i + 1]).abs();
        }
        if noise != 0.0 { signal / noise } else { 0.0 }
    }
}

pub const EFFICIENCY_RATIO_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Efficiency Ratio",
    description: "Kaufman's Efficiency Ratio (ER) measures trend efficiency as net price change divided by total path length.",
    usage: "Use values near 1.0 to identify strong directional trends and values near 0.0 to detect noisy, choppy ranges.",
    keywords: &["trend", "efficiency", "noise", "kaufman"],
    ehlers_summary: "Introduced by Perry Kaufman in New Trading Systems and Methods (4th ed.), the Efficiency Ratio normalizes net price displacement over N bars by the sum of absolute bar-to-bar changes, yielding a bounded [0, 1] trend-quality metric.",
    params: &[ParamDef {
        name: "period",
        default: "10",
        description: "Lookback period for signal/noise ratio",
    }],
    formula_source: "Kaufman, P. J. (2005), New Trading Systems and Methods, 4th ed.",
    formula_latex: r#"\[ER_t = \frac{|C_t - C_{t-n}|}{\sum_{i=t-n+1}^{t} |C_i - C_{i-1}|}\]"#,
    gold_standard_file: "",
    category: "Trend",
};

pub const KAMA_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "KAMA",
    description: "Kaufman's Adaptive Moving Average adjusts its sensitivity based on market volatility.",
    usage: "Use as an adaptive moving average that is fast in trending markets and slow in choppy, sideways conditions. Reduces whipsaws that plague fixed-period moving averages in ranging markets.",
    keywords: &["moving-average", "adaptive", "smoothing", "classic"],
    ehlers_summary: "Perry Kaufman designed KAMA using an Efficiency Ratio that measures how directionally price has moved versus total path length. A high ratio (strong trend) produces a fast-reacting EMA; a low ratio (choppy market) produces a near-flat line, dramatically reducing false signals during consolidation. — New Trading Systems and Methods, 4th ed.",
    params: &[
        ParamDef {
            name: "period",
            default: "10",
            description: "Efficiency Ratio lookback period",
        },
        ParamDef {
            name: "fast_period",
            default: "2",
            description: "Fastest smoothing period",
        },
        ParamDef {
            name: "slow_period",
            default: "30",
            description: "Slowest smoothing period",
        },
    ],
    formula_source: "https://stockcharts.com/school/doku.php?id=chart_school:technical_indicators:kaufman_s_adaptive_moving_average",
    formula_latex: r#"
\[
ER = \frac{|Price - Price_{t-n}|}{\sum |Price - Price_{t-1}|}
\]
\[
SC = [ER(FastSC - SlowSC) + SlowSC]^2
\]
\[
KAMA = KAMA_{t-1} + SC(Price - KAMA_{t-1})
\]
"#,
    gold_standard_file: "kama.json",
    category: "Classic",
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::traits::Next;
    use proptest::prelude::*;

    #[test]
    fn test_kama_basic() {
        let mut kama = Kama::new(10, 2, 30);
        let inputs = vec![
            10.0, 11.0, 10.5, 12.0, 13.0, 14.0, 13.5, 15.0, 16.0, 17.0, 18.0, 19.0,
        ];
        for input in inputs {
            let res = kama.next(input);
            assert!(!res.is_nan());
        }
    }

    proptest! {
        #[test]
        fn test_kama_parity(
            inputs in prop::collection::vec(1.0..100.0, 50..100),
        ) {
            let period = 10;
            let mut kama = Kama::new(period, 2, 30);
            let streaming_results: Vec<f64> = inputs.iter().map(|&x| kama.next(x)).collect();

            let mut prev_kama = None;
            let fast_sc = 2.0 / (2.0 + 1.0);
            let slow_sc = 2.0 / (30.0 + 1.0);

            for (i, &input) in inputs.iter().enumerate() {
                if i < period {
                    if prev_kama.is_none() { prev_kama = Some(input); }
                    approx::assert_relative_eq!(streaming_results[i], input, epsilon = 1e-10);
                    continue;
                }

                let signal = (input - inputs[i - period]).abs();
                let mut noise = 0.0;
                for j in 0..period {
                    noise += (inputs[i-j] - inputs[i-j-1]).abs();
                }

                let er = if noise != 0.0 { signal / noise } else { 0.0 };
                let sc = (er * (fast_sc - slow_sc) + slow_sc).powi(2);
                let current_kama = prev_kama.unwrap() + sc * (input - prev_kama.unwrap());

                approx::assert_relative_eq!(streaming_results[i], current_kama, epsilon = 1e-10);
                prev_kama = Some(current_kama);
            }
        }
    }

    #[test]
    fn test_efficiency_ratio_bounds() {
        let mut er = EfficiencyRatio::new(3);
        assert!(er.next(100.0).is_nan());
        assert!(er.next(101.0).is_nan());
        assert!(er.next(102.0).is_nan());
        // Monotonic trend -> ER == 1.0
        approx::assert_relative_eq!(er.next(103.0), 1.0, epsilon = 1e-12);
        // Flat -> 0.0
        let mut er2 = EfficiencyRatio::new(2);
        er2.next(10.0);
        er2.next(10.0);
        approx::assert_relative_eq!(er2.next(10.0), 0.0, epsilon = 1e-12);
    }

    proptest! {
        #[test]
        fn test_efficiency_ratio_parity(
            inputs in prop::collection::vec(1.0..100.0, 20..80),
        ) {
            let period = 10usize;
            let mut er = EfficiencyRatio::new(period);
            let streaming: Vec<f64> = inputs.iter().map(|&x| er.next(x)).collect();
            for (i, &val) in streaming.iter().enumerate() {
                if i < period {
                    prop_assert!(val.is_nan());
                } else {
                    let signal = (inputs[i] - inputs[i - period]).abs();
                    let mut noise = 0.0;
                    for j in 0..period {
                        noise += (inputs[i - j] - inputs[i - j - 1]).abs();
                    }
                    let expected = if noise != 0.0 { signal / noise } else { 0.0 };
                    approx::assert_relative_eq!(val, expected, epsilon = 1e-10);
                }
            }
        }
    }
}
