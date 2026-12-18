use crate::indicators::metadata::IndicatorMetadata;
use crate::traits::Next;
use crate::utils::RingBuffer as VecDeque;

/// Bill Williams Fractals
/// Identifies a bearish (up) fractal if High[t-2] is greater than High[t-4, t-3, t-1, t].
/// Identifies a bullish (down) fractal if Low[t-2] is less than Low[t-4, t-3, t-1, t].
/// The output is (Bearish, Bullish) meaning (Up Fractal, Down Fractal) at the current bar
/// which validates the fractal that formed 2 bars ago.
#[derive(Debug, Clone)]
pub struct BillWilliamsFractals {
    highs: VecDeque<f64>,
    lows: VecDeque<f64>,
}

impl Default for BillWilliamsFractals {
    fn default() -> Self {
        Self::new()
    }
}

impl BillWilliamsFractals {
    pub fn new() -> Self {
        Self {
            highs: VecDeque::with_capacity(5),
            lows: VecDeque::with_capacity(5),
        }
    }
}

impl Next<(f64, f64)> for BillWilliamsFractals {
    type Output = (bool, bool); // (Bearish/Up, Bullish/Down)

    fn next(&mut self, (high, low): (f64, f64)) -> Self::Output {
        self.highs.push_back(high);
        self.lows.push_back(low);

        if self.highs.len() > 5 {
            self.highs.pop_front();
            self.lows.pop_front();
        }

        if self.highs.len() < 5 {
            return (false, false);
        }

        let bearish = self.highs[2] > self.highs[0]
            && self.highs[2] > self.highs[1]
            && self.highs[2] > self.highs[3]
            && self.highs[2] > self.highs[4];

        let bullish = self.lows[2] < self.lows[0]
            && self.lows[2] < self.lows[1]
            && self.lows[2] < self.lows[3]
            && self.lows[2] < self.lows[4];

        (bearish, bullish)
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
    struct FractalCase {
        high: Vec<f64>,
        low: Vec<f64>,
        expected_bearish: Vec<bool>,
        expected_bullish: Vec<bool>,
    }

    #[test]
    fn test_fractals_gold_standard() {
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        let manifest_path = Path::new(&manifest_dir);
        let path = manifest_path.join("tests/gold_standard/fractals.json");
        let path = if path.exists() {
            path
        } else {
            manifest_path
                .parent()
                .unwrap()
                .join("tests/gold_standard/fractals.json")
        };
        let content = fs::read_to_string(path).unwrap();
        let case: FractalCase = serde_json::from_str(&content).unwrap();

        let mut fractals = BillWilliamsFractals::new();
        for i in 0..case.high.len() {
            let (bearish, bullish) = fractals.next((case.high[i], case.low[i]));
            assert_eq!(bearish, case.expected_bearish[i]);
            assert_eq!(bullish, case.expected_bullish[i]);
        }
    }

    fn fractals_reference(data: &[(f64, f64)]) -> Vec<(bool, bool)> {
        let mut out = Vec::with_capacity(data.len());
        for i in 0..data.len() {
            if i < 4 {
                out.push((false, false));
                continue;
            }
            let h2 = data[i - 2].0;
            let l2 = data[i - 2].1;
            let bearish =
                h2 > data[i - 4].0 && h2 > data[i - 3].0 && h2 > data[i - 1].0 && h2 > data[i].0;
            let bullish =
                l2 < data[i - 4].1 && l2 < data[i - 3].1 && l2 < data[i - 1].1 && l2 < data[i].1;
            out.push((bearish, bullish));
        }
        out
    }

    proptest! {
        #[test]
        fn test_fractals_parity(input in prop::collection::vec((0.0..100.0, 0.0..100.0), 1..100)) {
            let mut adj_input = Vec::with_capacity(input.len());
            for (h, l) in input {
                let h_f: f64 = h;
                let l_f: f64 = l;
                let high = h_f.max(l_f);
                let low = l_f.min(h_f);
                adj_input.push((high, low));
            }

            let mut fractals = BillWilliamsFractals::new();
            let mut streaming_results = Vec::with_capacity(adj_input.len());
            for &val in &adj_input {
                streaming_results.push(fractals.next(val));
            }

            let ref_results = fractals_reference(&adj_input);

            for (s, r) in streaming_results.iter().zip(ref_results.iter()) {
                assert_eq!(s.0, r.0);
                assert_eq!(s.1, r.1);
            }
        }
    }

    #[test]
    fn test_fractals_basic() {
        let mut f = BillWilliamsFractals::new();
        let h = [10.0, 11.0, 15.0, 12.0, 10.0];
        let l = [5.0, 6.0, 2.0, 6.0, 7.0];

        for i in 0..4 {
            let (bear, bull) = f.next((h[i], l[i]));
            assert!(!bear);
            assert!(!bull);
        }

        let (bear, bull) = f.next((h[4], l[4]));
        assert!(bear); // 15.0 > all
        assert!(bull); // 2.0 < all
    }
}

pub const FRACTALS_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Bill Williams Fractals",
    description: "Fractals are indicators on candlestick charts that identify reversal points in the market.",
    usage: "Use to mark potential support and resistance levels at local price extremes. Williams Fractals are commonly combined with Alligator lines to filter valid fractal signals.",
    keywords: &["pattern", "support-resistance", "classic", "williams"],
    ehlers_summary: "Bill Williams introduced Fractals in Trading Chaos (1995) as a pattern-recognition tool identifying local price extremes. A bullish fractal is a bar whose low is lower than the two bars on either side; a bearish fractal is a bar whose high is higher than the two bars on either side. Combined with the Alligator indicator, fractals provide entry triggers. — StockCharts ChartSchool",
    params: &[],
    formula_source: "https://www.investopedia.com/terms/f/fractal.asp",
    formula_latex: r#"
\[
\text{Up Fractal} = \text{High} > \text{High}_{t-1, t-2, t+1, t+2}
\]
"#,
    gold_standard_file: "fractals.json",
    category: "Classic",
};
