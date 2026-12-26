//! Regime-gating (Mixture-of-Experts) and drift-triggered retraining primitives.
//!
//! Completes the adaptation loop framed in Chapter 1.6 of *Neural Networks for
//! Algorithmic Trading with MQL5*:
//! - [`route_regime_experts`]: Combines calibrated regime probabilities (from
//!   `GaussianHMM`, `HSMM`, `MS-GARCH`, or `GMM`) with specialized expert predictions.
//! - [`DriftMonitor`]: Tracks live prediction residuals against a frozen baseline
//!   and confirms structural breaks via [`PELT`] changepoint detection, emitting
//!   structured [`DriftEvent`] retraining triggers.

use crate::ml::error::MlError;
use crate::regimes::pelt::PELT;
use crate::utils::RingBuffer;
use serde::{Deserialize, Serialize};

/// Severity reported by [`DriftMonitor`] after observing a live sample.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DriftStatus {
    /// Residual statistics remain within the baseline envelope.
    #[default]
    Stable,
    /// Elevated residual shift exceeding the warning threshold.
    Warning,
    /// Confirmed drift exceeding the drift threshold or containing a changepoint.
    Drift,
}

/// Primary cause recorded in a [`DriftEvent`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum DriftReason {
    /// No anomaly detected.
    #[default]
    None,
    /// Rolling mean absolute/standardized residual exceeded threshold.
    ResidualShift,
    /// [`PELT`] detected a structural changepoint in the trailing residual window.
    Changepoint,
    /// Both residual shift and a [`PELT`] changepoint occurred.
    ResidualShiftAndChangepoint,
}

/// Structured event emitted per live update by [`DriftMonitor`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriftEvent {
    /// Zero-based bar index processed by the monitor.
    pub bar_index: usize,
    /// Drift severity classification.
    pub status: DriftStatus,
    /// Standardized shift between recent residual mean and frozen baseline.
    pub z_score: f64,
    /// Changepoint offsets (within the trailing window) returned by [`PELT`].
    pub changepoints: Vec<usize>,
    /// Primary reason behind [`Self::status`].
    pub reason: DriftReason,
}

/// Normalizes non-negative regime probabilities so they sum to `1.0`.
///
/// # Errors
/// Returns [`MlError::InsufficientData`] if `probs` is empty, or
/// [`MlError::InvalidParameter`] if any entry is negative/non-finite or total sum is `<= 0`.
pub fn normalize_regime_probs(probs: &[f64]) -> Result<Vec<f64>, MlError> {
    if probs.is_empty() {
        return Err(MlError::InsufficientData);
    }
    let mut sum = 0.0;
    for &p in probs {
        if !p.is_finite() || p < 0.0 {
            return Err(MlError::InvalidParameter(p));
        }
        sum += p;
    }
    if sum <= 0.0 || !sum.is_finite() {
        return Err(MlError::InvalidParameter(sum));
    }
    Ok(probs.iter().map(|&p| p / sum).collect())
}

/// Combines specialized expert predictions using normalized regime probabilities (MoE gating).
///
/// # Errors
/// Returns [`MlError::DimensionMismatch`] if `probs.len() != expert_outputs.len()`,
/// [`MlError::InsufficientData`] if empty, or [`MlError::InvalidParameter`] on invalid values.
pub fn route_regime_experts(probs: &[f64], expert_outputs: &[f64]) -> Result<f64, MlError> {
    if probs.len() != expert_outputs.len() {
        return Err(MlError::DimensionMismatch {
            expected: probs.len(),
            got: expert_outputs.len(),
        });
    }
    let weights = normalize_regime_probs(probs)?;
    let mut out = 0.0;
    for (&w, &pred) in weights.iter().zip(expert_outputs.iter()) {
        if !pred.is_finite() {
            return Err(MlError::InvalidParameter(pred));
        }
        out += w * pred;
    }
    Ok(out)
}

/// Streaming drift detector combining frozen baseline z-shift with [`PELT`] changepoints.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DriftMonitor {
    window_size: usize,
    baseline_mean: f64,
    baseline_std: f64,
    warn_z: f64,
    drift_z: f64,
    pelt: PELT,
    window: RingBuffer<f64>,
    bar_index: usize,
    #[serde(skip)]
    scratch: Vec<f64>,
}

impl DriftMonitor {
    /// Creates a new [`DriftMonitor`] calibrated against a frozen training residual baseline.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `window_size < 4`, or
    /// [`MlError::InvalidParameter`] if scale/threshold parameters are invalid or `warn_z >= drift_z`.
    pub fn new(
        window_size: usize,
        baseline_mean: f64,
        baseline_std: f64,
        warn_z: f64,
        drift_z: f64,
        pelt_penalty: f64,
        pelt_min_dist: usize,
    ) -> Result<Self, MlError> {
        if window_size < 4 {
            return Err(MlError::InvalidWindow {
                name: "window_size",
                min: 4,
                got: window_size,
            });
        }
        if !baseline_mean.is_finite() {
            return Err(MlError::InvalidParameter(baseline_mean));
        }
        if !baseline_std.is_finite() || baseline_std <= 0.0 {
            return Err(MlError::InvalidParameter(baseline_std));
        }
        if !warn_z.is_finite() || !drift_z.is_finite() || warn_z <= 0.0 || warn_z >= drift_z {
            return Err(MlError::InvalidParameter(drift_z));
        }
        if !pelt_penalty.is_finite() || pelt_penalty <= 0.0 {
            return Err(MlError::InvalidParameter(pelt_penalty));
        }
        if pelt_min_dist == 0 {
            return Err(MlError::InvalidWindow {
                name: "pelt_min_dist",
                min: 1,
                got: 0,
            });
        }
        Ok(Self {
            window_size,
            baseline_mean,
            baseline_std,
            warn_z,
            drift_z,
            pelt: PELT::new(pelt_penalty, pelt_min_dist),
            window: RingBuffer::with_capacity(window_size),
            bar_index: 0,
            scratch: Vec::with_capacity(window_size),
        })
    }

    /// Fits baseline `(mean, std)` from a slice of validation residuals and constructs a monitor.
    ///
    /// # Errors
    /// Returns [`MlError::InsufficientData`] if `baseline_residuals` has fewer than 2 finite values,
    /// or forwards validation errors from [`Self::new`].
    pub fn from_baseline(
        baseline_residuals: &[f64],
        window_size: usize,
        warn_z: f64,
        drift_z: f64,
        pelt_penalty: f64,
        pelt_min_dist: usize,
    ) -> Result<Self, MlError> {
        let mut count = 0usize;
        let mut mean = 0.0;
        let mut m2 = 0.0;
        for &r in baseline_residuals {
            if !r.is_finite() {
                continue;
            }
            count += 1;
            let delta = r - mean;
            mean += delta / count as f64;
            m2 += delta * (r - mean);
        }
        if count < 2 {
            return Err(MlError::InsufficientData);
        }
        let std = (m2 / (count as f64 - 1.0)).max(1e-12).sqrt();
        Self::new(
            window_size,
            mean,
            std,
            warn_z,
            drift_z,
            pelt_penalty,
            pelt_min_dist,
        )
    }

    /// Configured trailing monitoring window length.
    #[must_use]
    #[inline]
    pub fn window_size(&self) -> usize {
        self.window_size
    }

    /// Frozen baseline residual mean.
    #[must_use]
    #[inline]
    pub fn baseline_mean(&self) -> f64 {
        self.baseline_mean
    }

    /// Frozen baseline residual standard deviation.
    #[must_use]
    #[inline]
    pub fn baseline_std(&self) -> f64 {
        self.baseline_std
    }

    /// Ingests one live residual and returns a structured [`DriftEvent`].
    pub fn update(&mut self, residual: f64) -> DriftEvent {
        let idx = self.bar_index;
        self.bar_index += 1;

        if !residual.is_finite() {
            return DriftEvent {
                bar_index: idx,
                status: DriftStatus::Stable,
                z_score: f64::NAN,
                changepoints: Vec::new(),
                reason: DriftReason::None,
            };
        }

        if self.window.len() == self.window_size {
            self.window.pop_front();
        }
        self.window.push_back(residual);

        if self.window.len() < self.window_size {
            return DriftEvent {
                bar_index: idx,
                status: DriftStatus::Stable,
                z_score: 0.0,
                changepoints: Vec::new(),
                reason: DriftReason::None,
            };
        }

        self.scratch.clear();
        self.scratch.extend(self.window.iter().copied());
        let n_f = self.scratch.len() as f64;
        let win_mean = self.scratch.iter().sum::<f64>() / n_f;
        // Standard error of window mean under baseline iid variance.
        let z_score = (win_mean - self.baseline_mean).abs() / (self.baseline_std / n_f.sqrt());
        let changepoints = self.pelt.detect(&self.scratch);
        let has_cp = !changepoints.is_empty();
        let shift_drift = z_score >= self.drift_z;
        let shift_warn = z_score >= self.warn_z;

        let (status, reason) = match (shift_drift, shift_warn, has_cp) {
            (true, _, true) => (DriftStatus::Drift, DriftReason::ResidualShiftAndChangepoint),
            (true, _, false) => (DriftStatus::Drift, DriftReason::ResidualShift),
            (false, _, true) => (DriftStatus::Drift, DriftReason::Changepoint),
            (false, true, false) => (DriftStatus::Warning, DriftReason::ResidualShift),
            (false, false, false) => (DriftStatus::Stable, DriftReason::None),
        };

        DriftEvent {
            bar_index: idx,
            status,
            z_score,
            changepoints,
            reason,
        }
    }

    /// Runs [`PELT`] directly over a batch slice (e.g. feature series or residuals).
    #[must_use]
    pub fn detect_changepoints(&self, series: &[f64]) -> Vec<usize> {
        self.pelt.detect(series)
    }

    /// Clears the live residual window and bar counter while keeping the frozen baseline.
    pub fn reset(&mut self) {
        self.window = RingBuffer::with_capacity(self.window_size);
        self.bar_index = 0;
        self.scratch.clear();
    }

    /// Serializes monitor state to JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if serialization fails.
    pub fn to_json(&self) -> Result<String, MlError> {
        serde_json::to_string(self).map_err(|e| MlError::Serialization(e.to_string()))
    }

    /// Restores monitor state from JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if JSON parsing fails.
    pub fn from_json(json: &str) -> Result<Self, MlError> {
        let mut restored: Self =
            serde_json::from_str(json).map_err(|e| MlError::Serialization(e.to_string()))?;
        restored.scratch = Vec::with_capacity(restored.window_size);
        Ok(restored)
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<DriftStatus>();
    assert_send_sync::<DriftReason>();
    assert_send_sync::<DriftEvent>();
    assert_send_sync::<DriftMonitor>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn moe_regime_gating_normalizes_and_routes() {
        let out = route_regime_experts(&[2.0, 2.0, 0.0], &[10.0, 20.0, 999.0]).expect("valid");
        assert_relative_eq!(out, 15.0, epsilon = 1e-12);
        assert!(route_regime_experts(&[1.0], &[1.0, 2.0]).is_err());
        assert!(normalize_regime_probs(&[-0.1, 1.0]).is_err());
        assert!(normalize_regime_probs(&[0.0, 0.0]).is_err());
    }

    #[test]
    fn drift_monitor_stays_stable_then_triggers_on_shift() {
        let baseline: Vec<f64> = (0..40)
            .map(|i| if i % 2 == 0 { 0.05 } else { -0.05 })
            .collect();
        let mut mon =
            DriftMonitor::from_baseline(&baseline, 16, 2.5, 4.0, 5.0, 4).expect("valid monitor");

        let mut stable_ev = None;
        for i in 0..16 {
            stable_ev = Some(mon.update(if i % 2 == 0 { 0.05 } else { -0.05 }));
        }
        assert_eq!(stable_ev.expect("ev").status, DriftStatus::Stable);

        let mut saw_drift = false;
        for _ in 0..16 {
            if mon.update(1.5).status == DriftStatus::Drift {
                saw_drift = true;
            }
        }
        assert!(saw_drift, "large residual shift must trigger Drift");

        let rt = DriftMonitor::from_json(&mon.to_json().expect("ser")).expect("de");
        assert_eq!(rt.window_size(), mon.window_size());
        assert_relative_eq!(rt.baseline_mean(), mon.baseline_mean(), epsilon = 1e-12);
    }
}
