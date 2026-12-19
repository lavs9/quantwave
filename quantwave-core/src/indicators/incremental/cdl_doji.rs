//! Native O(1) streaming CDLDOJI (matches `talib_rs::pattern::cdl_doji`).

use crate::traits::Next;

const LOOKBACK: usize = 10;
const FACTOR_DIV: f64 = 0.1 / (LOOKBACK as f64);

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct CDLDOJI {
    bars_seen: usize,
    idx: usize,
    sum: f64,
    ring: [f64; LOOKBACK],
}

impl CDLDOJI {
    pub fn new() -> Self {
        Self {
            bars_seen: 0,
            idx: 0,
            sum: 0.0,
            ring: [0.0; LOOKBACK],
        }
    }
}

impl Default for CDLDOJI {
    fn default() -> Self {
        Self::new()
    }
}

impl Next<(f64, f64, f64, f64)> for CDLDOJI {
    type Output = f64;

    #[inline]
    fn next(&mut self, (open, high, low, close): (f64, f64, f64, f64)) -> Self::Output {
        let hl = high - low;
        let idx = self.idx;
        let Some(slot) = self.ring.get_mut(idx) else {
            return 0.0;
        };
        let old = *slot;
        *slot = hl;
        let next_idx = idx + 1;
        self.idx = if next_idx >= LOOKBACK { 0 } else { next_idx };

        if self.bars_seen < LOOKBACK {
            self.sum += hl;
            self.bars_seen += 1;
            return 0.0;
        }

        let thresh = self.sum * FACTOR_DIV;
        self.sum += hl - old;
        if (close - open).abs() <= thresh {
            100.0
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    crate::test_pattern_parity!(test_cdl_doji_parity, CDLDOJI, talib_rs::pattern::cdl_doji);
}
