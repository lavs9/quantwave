use crate::indicators::metadata::{IndicatorMetadata, ParamDef};
use crate::indicators::smoothing::WMA;
use crate::traits::Next;

#[derive(Debug, Clone)]
pub struct HMA {
    wma_half: WMA,
    wma_full: WMA,
    wma_sqrt: WMA,
}

impl HMA {
    pub fn new(period: usize) -> Self {
        Self {
            wma_half: WMA::new(period / 2),
            wma_full: WMA::new(period),
            wma_sqrt: WMA::new((period as f64).sqrt() as usize),
        }
    }
}

impl Next<f64> for HMA {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        let wma_half = self.wma_half.next(input);
        let wma_full = self.wma_full.next(input);
        let raw = 2.0 * wma_half - wma_full;
        self.wma_sqrt.next(raw)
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
    struct HMACase {
        close: Vec<f64>,
        expected_hma: Vec<f64>,
    }

    #[test]
    fn test_hma_gold_standard() {
        let manifest_dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
        let manifest_path = Path::new(&manifest_dir);
        let path = manifest_path.join("tests/gold_standard/hma_14.json");
        let path = if path.exists() {
            path
        } else {
            manifest_path
                .parent()
                .unwrap()
                .join("tests/gold_standard/hma_14.json")
        };
        let content = fs::read_to_string(path).unwrap();
        let case: HMACase = serde_json::from_str(&content).unwrap();

        let mut hma = HMA::new(14);
        for i in 0..case.close.len() {
            let res = hma.next(case.close[i]);
            approx::assert_relative_eq!(res, case.expected_hma[i], epsilon = 1e-6);
        }
    }

    fn wma_reference(data: &[f64], period: usize) -> Vec<f64> {
        let p = period.max(1);
        (0..data.len())
            .map(|i| {
                let start = i.saturating_add(1).saturating_sub(p);
                let w = &data[start..=i];
                let (mut num, mut den) = (0.0, 0.0);
                for (k, &v) in w.iter().enumerate() {
                    let wt = (k + 1) as f64;
                    num += wt * v;
                    den += wt;
                }
                num / den
            })
            .collect()
    }

    fn hma_reference(data: &[f64], period: usize) -> Vec<f64> {
        let half = wma_reference(data, period / 2);
        let full = wma_reference(data, period);
        let raw: Vec<f64> = half
            .iter()
            .zip(full.iter())
            .map(|(&h, &f)| 2.0 * h - f)
            .collect();
        wma_reference(&raw, (period as f64).sqrt() as usize)
    }

    proptest! {
        #[test]
        fn test_hma_parity(input in prop::collection::vec(0.0..1000.0, 1..100)) {
            let period = 14;
            let mut hma = HMA::new(period);
            let streaming_results: Vec<f64> = input.iter().map(|&v| hma.next(v)).collect();
            let ref_results = hma_reference(&input, period);

            for (s, b) in streaming_results.iter().zip(ref_results.iter()) {
                approx::assert_relative_eq!(s, b, epsilon = 1e-6);
            }
        }
    }

    #[test]
    fn test_hma_basic() {
        let mut hma = HMA::new(20);
        // HMA is complex to verify manually, but we can check if it returns values
        for i in 0..100 {
            let val = hma.next(i as f64);
            if i > 20 {
                assert!(val > 0.0);
            }
        }
    }
}

pub const HMA_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Hull Moving Average",
    description: "The Hull Moving Average (HMA) aims to reduce lag while maintaining smoothness.",
    usage: "Use as a near-zero-lag moving average for trend-following systems where entry timing is critical. The HMA substantially reduces the lag of a same-period WMA.",
    keywords: &["moving-average", "low-lag", "smoothing", "classic"],
    ehlers_summary: "Alan Hull designed the Hull Moving Average to nearly eliminate lag while maintaining smoothness. It achieves this by computing a WMA of doubled period, subtracting a WMA of full period, then applying a final WMA to the difference over the square-root period, combining speed with noise reduction. — AlanHull.com",
    params: &[ParamDef {
        name: "period",
        default: "14",
        description: "Smoothing period",
    }],
    formula_source: "https://alanhull.com/hull-moving-average",
    formula_latex: r#"
\[
HMA = WMA(2 \times WMA(\frac{n}{2}) - WMA(n), \sqrt{n})
\]
"#,
    gold_standard_file: "hma.json",
    category: "Classic",
};
