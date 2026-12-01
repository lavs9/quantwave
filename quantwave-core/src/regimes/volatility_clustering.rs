//! Volatility Regimes (Prakash et al. 2021)
//!
//! Source: Prakash, A., James, N., Menzies, M., & Francis, G. (2021).
//! "Structural clustering of volatility regimes for dynamic trading strategies."
//! Applied Mathematical Finance, 28(3), 236-274.
//!
//! Implementation of structural clustering of volatility regimes using rolling ATR and online K-Means.
//! This module identifies discrete volatility states (e.g., Low, Medium, High) by clustering
//! recent ATR values.

use crate::indicators::volatility::ATR;
use crate::regimes::MarketRegime;
use crate::traits::Next;
use crate::utils::RingBuffer as VecDeque;
use serde::{Deserialize, Serialize};

/// A streaming volatility clusterer that identifies market regimes based on ATR.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolatilityClusterer {
    atr: ATR,
    window: VecDeque<f64>,
    window_size: usize,
    k: usize,
    centroids: Vec<f64>,
    counts: Vec<usize>,
    min_observations: usize,
    #[serde(default)]
    initialized: bool,
}

impl VolatilityClusterer {
    /// Creates a new VolatilityClusterer.
    ///
    /// # Arguments
    /// * `atr_period` - The period for the underlying ATR indicator.
    /// * `window_size` - The number of recent ATR values to consider for clustering.
    /// * `k` - The number of volatility regimes to identify (e.g., 3 for Low/Med/High).
    pub fn new(atr_period: usize, window_size: usize, k: usize) -> Self {
        let k = k.max(1);
        let window_size = window_size.max(k);
        Self {
            atr: ATR::new(atr_period),
            window: VecDeque::with_capacity(window_size),
            window_size,
            k,
            centroids: vec![0.0; k],
            counts: vec![0; k],
            min_observations: window_size.max(k * 10), // Need enough data to stabilize
            initialized: false,
        }
    }

    /// Performs online K-Means update for a single value once initialized.
    fn update_clusters(&mut self, val: f64) -> usize {
        if !self.initialized {
            let mut sorted: Vec<f64> = self.window.iter().copied().collect();
            sorted.sort_by(f64::total_cmp);
            if self.k == 1 {
                self.centroids[0] = sorted[sorted.len() / 2];
                self.counts[0] = 1;
            } else {
                for i in 0..self.k {
                    let idx = (i * (sorted.len() - 1)) / (self.k - 1);
                    self.centroids[i] = sorted[idx];
                    self.counts[i] = 1;
                }
            }
            self.initialized = true;
        }

        // Find nearest centroid
        let mut min_dist = f64::MAX;
        let mut closest_idx = 0;

        for (i, &centroid) in self.centroids.iter().enumerate() {
            let dist = (val - centroid).abs();
            if dist < min_dist {
                min_dist = dist;
                closest_idx = i;
            }
        }

        // Online update of centroid with bounded effective count so long series
        // remain adaptive to regime shifts instead of freezing centroids.
        let max_count = self.window_size.max(self.k * 10);
        self.counts[closest_idx] = (self.counts[closest_idx] + 1).min(max_count);
        let lr = 1.0 / (self.counts[closest_idx] as f64).sqrt();
        self.centroids[closest_idx] += lr * (val - self.centroids[closest_idx]);

        closest_idx
    }
}

impl Next<(f64, f64, f64)> for VolatilityClusterer {
    type Output = MarketRegime;

    fn next(&mut self, input: (f64, f64, f64)) -> Self::Output {
        let atr_val = self.atr.next(input);
        if !atr_val.is_finite() {
            return MarketRegime::Steady;
        }

        if self.window.len() >= self.window_size {
            self.window.pop_front();
        }
        self.window.push_back(atr_val);

        if self.window.len() < self.min_observations {
            return MarketRegime::Steady;
        }

        let cluster_idx = self.update_clusters(atr_val);
        if self.k <= 1 {
            return MarketRegime::Steady;
        }

        // Map cluster index to MarketRegime
        // We sort centroids to ensure 0 is Low, k-1 is High
        let mut sorted_indices: Vec<usize> = (0..self.k).collect();
        sorted_indices.sort_by(|&a, &b| self.centroids[a].total_cmp(&self.centroids[b]));

        let rank = sorted_indices
            .iter()
            .position(|&i| i == cluster_idx)
            .unwrap_or(0);

        match rank {
            0 => MarketRegime::Steady,                    // Lowest vol
            r if r == self.k - 1 => MarketRegime::Crisis, // Highest vol
            _ => MarketRegime::Cluster(rank as u8),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn test_volatility_clusterer_separates_low_and_high_vol_regimes() {
        let mut vc = VolatilityClusterer::new(14, 30, 3);
        let mut regimes = Vec::new();

        // Spell 1: calm low-vol (range 0.5), then Spell 2: high-vol (range 8.0), then calm again
        for i in 0..180 {
            let amp = if (60..120).contains(&i) { 4.0 } else { 0.25 };
            let c = 100.0 + ((i % 2) as f64 - 0.5) * amp * 0.5;
            regimes.push(vc.next((c + amp, c - amp, c)));
        }

        let post_warmup: HashSet<MarketRegime> = regimes.into_iter().skip(30).collect();
        assert!(
            post_warmup.len() >= 2,
            "expected >1 distinct volatility regime across calm/volatile spells, got {post_warmup:?}"
        );
        assert!(post_warmup.contains(&MarketRegime::Steady));
        assert!(post_warmup.contains(&MarketRegime::Crisis));
    }
}
