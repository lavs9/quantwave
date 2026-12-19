//! TA-Lib compatible SMA (NaN until lookback, then sliding window).

use crate::indicators::smoothing::{SMA, WarmupPolicy};
use crate::traits::Next;

/// Simple moving average matching `talib_rs::overlap::sma`.
#[derive(Debug, Clone)]
pub struct TalibSma {
    inner: SMA,
}

impl TalibSma {
    pub fn new(period: usize) -> Self {
        Self {
            inner: SMA::with_warmup(period, WarmupPolicy::Nan),
        }
    }
}

impl Next<f64> for TalibSma {
    type Output = f64;

    #[inline]
    fn next(&mut self, input: f64) -> Self::Output {
        self.inner.next(input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn test_talib_sma_parity(input in prop::collection::vec(0.1..100.0, 1..100)) {
            let period = 10;
            let mut sma = TalibSma::new(period);
            let streaming: Vec<f64> = input.iter().map(|&x| sma.next(x)).collect();
            let batch = talib_rs::overlap::sma(&input, period)
                .unwrap_or_else(|_| vec![f64::NAN; input.len()]);
            for (s, b) in streaming.iter().zip(batch.iter()) {
                if s.is_nan() { assert!(b.is_nan()); }
                else { approx::assert_relative_eq!(s, b, epsilon = 1e-6); }
            }
        }
    }
}
