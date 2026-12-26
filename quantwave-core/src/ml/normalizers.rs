//! Causal feature normalizers and Reversible Instance Normalization (`RevIN`).
//!
//! These scalers provide zero-lookahead, streaming-equals-batch normalization
//! with an explicit [`NormalizerMode`] (`Training` vs `Eval`) so live inference
//! never drifts running statistics (avoiding train/serve skew and un-frozen
//! EMA batch-normalization drift).
//!
//! - [`RollingZScore`]: $O(1)$-amortized trailing z-score backed by [`RollingVariance`].
//! - [`RollingRobustMad`]: Outlier-resistant trailing median / MAD scaler.
//! - [`ExpandingScaler`]: $O(1)$-time, $O(1)$-memory causal Welford expanding z-score.
//! - [`RevIn`]: Stateless per-window Reversible Instance Normalization (Kim et al., ICLR 2022).

use crate::indicators::incremental::rolling_variance::RollingVariance;
use crate::ml::error::MlError;
use crate::traits::Next;
use crate::utils::RingBuffer;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Consistency factor scaling MAD to match $\sigma$ under a Gaussian distribution ($1 / \Phi^{-1}(0.75)$).
pub const MAD_GAUSSIAN_SCALE: f64 = 1.4826;

/// Default variance floor for rolling and expanding z-score scalers.
pub const DEFAULT_NORM_EPS: f64 = 1e-8;

/// Default variance floor for [`RevIn`], matching Kim et al. (ICLR 2022).
pub const DEFAULT_REVIN_EPS: f64 = 1e-5;

/// Controls whether a causal normalizer updates internal statistics on incoming samples.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum NormalizerMode {
    /// Update internal statistics on every finite sample before transforming.
    #[default]
    Training,
    /// Freeze internal statistics and transform samples using the last training snapshot.
    Eval,
}

/// Location-scale snapshot produced by causal normalizers and [`RevIn`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormStats {
    /// Location parameter (mean or median).
    pub center: f64,
    /// Strictly positive scale parameter ($\sqrt{\sigma^2 + \varepsilon}$ or $\max(\text{MAD} \cdot c, \varepsilon)$).
    pub scale: f64,
}

impl NormStats {
    /// Transforms a raw value into normalized coordinates using this snapshot.
    #[must_use]
    #[inline]
    pub fn transform(self, value: f64) -> f64 {
        if !value.is_finite() {
            return f64::NAN;
        }
        (value - self.center) / self.scale
    }

    /// Maps a normalized value back to raw input coordinates using this snapshot.
    #[must_use]
    #[inline]
    pub fn inverse_transform(self, normalized: f64) -> f64 {
        if !normalized.is_finite() {
            return f64::NAN;
        }
        normalized * self.scale + self.center
    }
}

/// Validates a strictly positive, finite epsilon floor.
fn validate_eps(eps: f64) -> Result<f64, MlError> {
    if !eps.is_finite() || eps <= 0.0 {
        return Err(MlError::InvalidParameter(eps));
    }
    Ok(eps)
}

/// Validates a strictly positive, finite scaling multiplier.
fn validate_positive_finite(value: f64) -> Result<f64, MlError> {
    if !value.is_finite() || value <= 0.0 {
        return Err(MlError::InvalidParameter(value));
    }
    Ok(value)
}

/// Computes the exact median of a non-empty mutable slice of finite floats in $O(n)$ time.
fn median_in_place(buf: &mut [f64]) -> f64 {
    let n = buf.len();
    let mid = n / 2;
    let (_, &mut upper, _) = buf.select_nth_unstable_by(mid, f64::total_cmp);
    if n.is_multiple_of(2) {
        let lower = buf[..mid]
            .iter()
            .copied()
            .max_by(f64::total_cmp)
            .unwrap_or(upper);
        0.5 * (lower + upper)
    } else {
        upper
    }
}

/// Computes population `(mean, variance)` with two-pass centering over a non-empty slice.
fn two_pass_mean_var(values: &[f64]) -> Result<(f64, f64), MlError> {
    if values.is_empty() {
        return Err(MlError::InsufficientData);
    }
    let n_f = values.len() as f64;
    let mut sum = 0.0;
    for &v in values {
        if !v.is_finite() {
            return Err(MlError::InvalidParameter(v));
        }
        sum += v;
    }
    let mean = sum / n_f;
    let mut sq = 0.0;
    for &v in values {
        let d = v - mean;
        sq += d * d;
    }
    Ok((mean, (sq / n_f).max(0.0)))
}

fn serialize_json<T: Serialize>(value: &T) -> Result<String, MlError> {
    serde_json::to_string(value).map_err(|e| MlError::Serialization(e.to_string()))
}

fn deserialize_json<T: for<'de> Deserialize<'de>>(json: &str) -> Result<T, MlError> {
    serde_json::from_str(json).map_err(|e| MlError::Serialization(e.to_string()))
}

/// Trailing rolling z-score normalizer with explicit [`NormalizerMode`] freeze support.
///
/// Uses [`RollingVariance`] for $O(1)$-amortized shifted-origin variance without
/// catastrophic cancellation. Unlike `series_norm::Zscore`, a constant window emits
/// `0.0` instead of `NaN` because the denominator is $\sqrt{\sigma^2 + \varepsilon}$.
///
/// Non-finite inputs return `NaN` and contaminate the window for `period` bars
/// before self-healing automatically once they age out.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollingZScore {
    period: usize,
    eps: f64,
    var: RollingVariance,
    nan_remaining: usize,
    mode: NormalizerMode,
    last_stats: Option<NormStats>,
}

impl RollingZScore {
    /// Creates a new [`RollingZScore`] with `period >= 2` and default epsilon [`DEFAULT_NORM_EPS`].
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `period < 2`.
    pub fn new(period: usize) -> Result<Self, MlError> {
        Self::with_eps(period, DEFAULT_NORM_EPS)
    }

    /// Creates a new [`RollingZScore`] with custom variance floor `eps > 0`.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `period < 2`, or
    /// [`MlError::InvalidParameter`] if `eps` is not strictly positive and finite.
    pub fn with_eps(period: usize, eps: f64) -> Result<Self, MlError> {
        if period < 2 {
            return Err(MlError::InvalidWindow {
                name: "period",
                min: 2,
                got: period,
            });
        }
        let eps = validate_eps(eps)?;
        Ok(Self {
            period,
            eps,
            var: RollingVariance::new(period),
            nan_remaining: 0,
            mode: NormalizerMode::Training,
            last_stats: None,
        })
    }

    /// Configured rolling window length.
    #[must_use]
    #[inline]
    pub fn period(&self) -> usize {
        self.period
    }

    /// Variance floor added under the square root.
    #[must_use]
    #[inline]
    pub fn eps(&self) -> f64 {
        self.eps
    }

    /// Current operating mode ([`NormalizerMode::Training`] or [`NormalizerMode::Eval`]).
    #[must_use]
    #[inline]
    pub fn mode(&self) -> NormalizerMode {
        self.mode
    }

    /// Sets the operating mode explicitly.
    #[inline]
    pub fn set_mode(&mut self, mode: NormalizerMode) {
        self.mode = mode;
    }

    /// Freezes statistics for inference (`NormalizerMode::Eval`).
    #[inline]
    pub fn freeze(&mut self) {
        self.mode = NormalizerMode::Eval;
    }

    /// Resumes updating statistics (`NormalizerMode::Training`).
    #[inline]
    pub fn unfreeze(&mut self) {
        self.mode = NormalizerMode::Training;
    }

    /// Most recent valid `(center, scale)` snapshot, if warmed up.
    #[must_use]
    #[inline]
    pub fn stats(&self) -> Option<NormStats> {
        self.last_stats
    }

    /// Transforms `value` using the current snapshot without mutating internal state.
    #[must_use]
    #[inline]
    pub fn transform(&self, value: f64) -> f64 {
        self.last_stats.map_or(f64::NAN, |s| s.transform(value))
    }

    /// Maps `normalized` back to raw coordinates using the current snapshot.
    #[must_use]
    #[inline]
    pub fn inverse_transform(&self, normalized: f64) -> f64 {
        self.last_stats
            .map_or(f64::NAN, |s| s.inverse_transform(normalized))
    }

    /// Clears the rolling window and statistics while preserving `period`, `eps`, and `mode`.
    pub fn reset(&mut self) {
        self.var = RollingVariance::new(self.period);
        self.nan_remaining = 0;
        self.last_stats = None;
    }

    /// Serializes full normalizer state (window, stats, and mode) to JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if serialization fails.
    pub fn to_json(&self) -> Result<String, MlError> {
        serialize_json(self)
    }

    /// Restores a [`RollingZScore`] from a JSON checkpoint produced by [`Self::to_json`].
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if JSON parsing fails or state is invalid.
    pub fn from_json(json: &str) -> Result<Self, MlError> {
        deserialize_json(json)
    }
}

impl Next<f64> for RollingZScore {
    type Output = f64;

    #[inline]
    fn next(&mut self, input: f64) -> Self::Output {
        if self.mode == NormalizerMode::Eval {
            return self.transform(input);
        }
        if !input.is_finite() {
            self.nan_remaining = self.period;
            self.var.push(0.0);
            self.last_stats = None;
            return f64::NAN;
        }
        self.nan_remaining = self.nan_remaining.saturating_sub(1);
        let full = self.var.push(input);
        if !full || self.nan_remaining > 0 {
            return f64::NAN;
        }
        let mean = self.var.mean();
        let var = self.var.sample_variance().max(0.0);
        let scale = (var + self.eps).sqrt();
        if !mean.is_finite() || !scale.is_finite() {
            self.last_stats = None;
            return f64::NAN;
        }
        let stats = NormStats {
            center: mean,
            scale,
        };
        self.last_stats = Some(stats);
        stats.transform(input)
    }
}

/// Outlier-resistant trailing Median / MAD normalizer with explicit [`NormalizerMode`].
///
/// Computes $z_t = (x_t - \text{median}(W_t)) / \max(c \cdot \text{MAD}(W_t), \varepsilon)$,
/// where $c$ defaults to [`MAD_GAUSSIAN_SCALE`] (`1.4826`). Uses a reusable scratch buffer
/// so per-bar evaluation performs zero heap allocations.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollingRobustMad {
    period: usize,
    scale_factor: f64,
    eps: f64,
    window: RingBuffer<f64>,
    nan_remaining: usize,
    mode: NormalizerMode,
    last_stats: Option<NormStats>,
    #[serde(skip)]
    scratch: Vec<f64>,
}

impl PartialEq for RollingRobustMad {
    fn eq(&self, other: &Self) -> bool {
        self.period == other.period
            && self.scale_factor == other.scale_factor
            && self.eps == other.eps
            && self.window.len() == other.window.len()
            && self.window.iter().eq(other.window.iter())
            && self.nan_remaining == other.nan_remaining
            && self.mode == other.mode
            && self.last_stats == other.last_stats
    }
}

impl RollingRobustMad {
    /// Creates a new [`RollingRobustMad`] with Gaussian consistency factor [`MAD_GAUSSIAN_SCALE`]
    /// and floor [`DEFAULT_NORM_EPS`].
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `period == 0`.
    pub fn new(period: usize) -> Result<Self, MlError> {
        Self::with_params(period, MAD_GAUSSIAN_SCALE, DEFAULT_NORM_EPS)
    }

    /// Creates a new [`RollingRobustMad`] with custom consistency factor and epsilon floor.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `period == 0`, or
    /// [`MlError::InvalidParameter`] if `scale_factor` or `eps` is not strictly positive and finite.
    pub fn with_params(period: usize, scale_factor: f64, eps: f64) -> Result<Self, MlError> {
        if period == 0 {
            return Err(MlError::InvalidWindow {
                name: "period",
                min: 1,
                got: period,
            });
        }
        let scale_factor = validate_positive_finite(scale_factor)?;
        let eps = validate_eps(eps)?;
        Ok(Self {
            period,
            scale_factor,
            eps,
            window: RingBuffer::with_capacity(period),
            nan_remaining: 0,
            mode: NormalizerMode::Training,
            last_stats: None,
            scratch: Vec::with_capacity(period),
        })
    }

    /// Configured rolling window length.
    #[must_use]
    #[inline]
    pub fn period(&self) -> usize {
        self.period
    }

    /// Multiplier applied to raw MAD (default [`MAD_GAUSSIAN_SCALE`]).
    #[must_use]
    #[inline]
    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    /// Minimum scale floor guarding flat constant windows.
    #[must_use]
    #[inline]
    pub fn eps(&self) -> f64 {
        self.eps
    }

    /// Current operating mode.
    #[must_use]
    #[inline]
    pub fn mode(&self) -> NormalizerMode {
        self.mode
    }

    /// Sets the operating mode explicitly.
    #[inline]
    pub fn set_mode(&mut self, mode: NormalizerMode) {
        self.mode = mode;
    }

    /// Freezes statistics for inference (`NormalizerMode::Eval`).
    #[inline]
    pub fn freeze(&mut self) {
        self.mode = NormalizerMode::Eval;
    }

    /// Resumes updating statistics (`NormalizerMode::Training`).
    #[inline]
    pub fn unfreeze(&mut self) {
        self.mode = NormalizerMode::Training;
    }

    /// Most recent valid `(median, scaled_mad)` snapshot, if warmed up.
    #[must_use]
    #[inline]
    pub fn stats(&self) -> Option<NormStats> {
        self.last_stats
    }

    /// Transforms `value` using the current snapshot without mutating internal state.
    #[must_use]
    #[inline]
    pub fn transform(&self, value: f64) -> f64 {
        self.last_stats.map_or(f64::NAN, |s| s.transform(value))
    }

    /// Maps `normalized` back to raw coordinates using the current snapshot.
    #[must_use]
    #[inline]
    pub fn inverse_transform(&self, normalized: f64) -> f64 {
        self.last_stats
            .map_or(f64::NAN, |s| s.inverse_transform(normalized))
    }

    /// Clears the window and statistics while preserving configuration and mode.
    pub fn reset(&mut self) {
        self.window = RingBuffer::with_capacity(self.period);
        self.nan_remaining = 0;
        self.last_stats = None;
        self.scratch.clear();
    }

    /// Serializes full normalizer state to JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if serialization fails.
    pub fn to_json(&self) -> Result<String, MlError> {
        serialize_json(self)
    }

    /// Restores a [`RollingRobustMad`] from a JSON checkpoint produced by [`Self::to_json`].
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if JSON parsing fails.
    pub fn from_json(json: &str) -> Result<Self, MlError> {
        let mut restored: Self = deserialize_json(json)?;
        restored.scratch = Vec::with_capacity(restored.period);
        Ok(restored)
    }
}

impl Next<f64> for RollingRobustMad {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        if self.mode == NormalizerMode::Eval {
            return self.transform(input);
        }
        if !input.is_finite() {
            self.nan_remaining = self.period;
            if self.window.len() == self.period {
                self.window.pop_front();
            }
            self.window.push_back(0.0);
            self.last_stats = None;
            return f64::NAN;
        }
        self.nan_remaining = self.nan_remaining.saturating_sub(1);
        if self.window.len() == self.period {
            self.window.pop_front();
        }
        self.window.push_back(input);
        if self.window.len() < self.period || self.nan_remaining > 0 {
            return f64::NAN;
        }

        self.scratch.clear();
        self.scratch.extend(self.window.iter().copied());
        let median = median_in_place(&mut self.scratch);
        for slot in &mut self.scratch {
            *slot = (*slot - median).abs();
        }
        let mad = median_in_place(&mut self.scratch);
        let scale = (mad * self.scale_factor).max(self.eps);
        let stats = NormStats {
            center: median,
            scale,
        };
        self.last_stats = Some(stats);
        stats.transform(input)
    }
}

/// Strictly causal $O(1)$-time, $O(1)$-memory expanding z-score using Welford's algorithm.
///
/// Replaces leaking global full-dataset normalization: during [`NormalizerMode::Training`],
/// each bar is normalized using only samples seen up to and including the current bar;
/// calling [`Self::freeze`] locks `(mean, std)` permanently for validation and live serving.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExpandingScaler {
    min_samples: usize,
    eps: f64,
    count: usize,
    mean: f64,
    m2: f64,
    mode: NormalizerMode,
}

impl ExpandingScaler {
    /// Creates a new [`ExpandingScaler`] requiring `min_samples >= 2` before emitting finite values.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `min_samples < 2`.
    pub fn new(min_samples: usize) -> Result<Self, MlError> {
        Self::with_eps(min_samples, DEFAULT_NORM_EPS)
    }

    /// Creates a new [`ExpandingScaler`] with custom variance floor `eps > 0`.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `min_samples < 2`, or
    /// [`MlError::InvalidParameter`] if `eps` is not strictly positive and finite.
    pub fn with_eps(min_samples: usize, eps: f64) -> Result<Self, MlError> {
        if min_samples < 2 {
            return Err(MlError::InvalidWindow {
                name: "min_samples",
                min: 2,
                got: min_samples,
            });
        }
        let eps = validate_eps(eps)?;
        Ok(Self {
            min_samples,
            eps,
            count: 0,
            mean: 0.0,
            m2: 0.0,
            mode: NormalizerMode::Training,
        })
    }

    /// Minimum finite sample count required before emitting finite normalized outputs.
    #[must_use]
    #[inline]
    pub fn min_samples(&self) -> usize {
        self.min_samples
    }

    /// Variance floor added under the square root.
    #[must_use]
    #[inline]
    pub fn eps(&self) -> f64 {
        self.eps
    }

    /// Number of finite samples incorporated into the running Welford state.
    #[must_use]
    #[inline]
    pub fn count(&self) -> usize {
        self.count
    }

    /// Current operating mode.
    #[must_use]
    #[inline]
    pub fn mode(&self) -> NormalizerMode {
        self.mode
    }

    /// Sets the operating mode explicitly.
    #[inline]
    pub fn set_mode(&mut self, mode: NormalizerMode) {
        self.mode = mode;
    }

    /// Freezes running mean and variance for inference (`NormalizerMode::Eval`).
    #[inline]
    pub fn freeze(&mut self) {
        self.mode = NormalizerMode::Eval;
    }

    /// Resumes updating running mean and variance (`NormalizerMode::Training`).
    #[inline]
    pub fn unfreeze(&mut self) {
        self.mode = NormalizerMode::Training;
    }

    /// Current `(mean, sqrt(sample_var + eps))` snapshot if `count >= min_samples`.
    #[must_use]
    #[inline]
    pub fn stats(&self) -> Option<NormStats> {
        if self.count < self.min_samples {
            return None;
        }
        let var = (self.m2 / (self.count as f64 - 1.0)).max(0.0);
        let scale = (var + self.eps).sqrt();
        if !self.mean.is_finite() || !scale.is_finite() {
            return None;
        }
        Some(NormStats {
            center: self.mean,
            scale,
        })
    }

    /// Transforms `value` using the current snapshot without mutating state.
    #[must_use]
    #[inline]
    pub fn transform(&self, value: f64) -> f64 {
        self.stats().map_or(f64::NAN, |s| s.transform(value))
    }

    /// Maps `normalized` back to raw coordinates using the current snapshot.
    #[must_use]
    #[inline]
    pub fn inverse_transform(&self, normalized: f64) -> f64 {
        self.stats()
            .map_or(f64::NAN, |s| s.inverse_transform(normalized))
    }

    /// Resets accumulated Welford statistics while preserving configuration and mode.
    pub fn reset(&mut self) {
        self.count = 0;
        self.mean = 0.0;
        self.m2 = 0.0;
    }

    /// Serializes full scaler state to JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if serialization fails.
    pub fn to_json(&self) -> Result<String, MlError> {
        serialize_json(self)
    }

    /// Restores an [`ExpandingScaler`] from a JSON checkpoint produced by [`Self::to_json`].
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if JSON parsing fails.
    pub fn from_json(json: &str) -> Result<Self, MlError> {
        deserialize_json(json)
    }
}

impl Next<f64> for ExpandingScaler {
    type Output = f64;

    #[inline]
    fn next(&mut self, input: f64) -> Self::Output {
        if self.mode == NormalizerMode::Eval {
            return self.transform(input);
        }
        if !input.is_finite() {
            return f64::NAN;
        }
        self.count += 1;
        let delta = input - self.mean;
        self.mean += delta / self.count as f64;
        let delta2 = input - self.mean;
        self.m2 += delta * delta2;
        self.transform(input)
    }
}

/// Reversible Instance Normalization (`RevIN`, Kim et al., ICLR 2022).
///
/// Normalizes each input lookback window independently using its own population
/// mean and standard deviation plus optional affine parameters `(gamma, beta)`:
///
/// $$y_i = \gamma \cdot \frac{x_i - \mu}{\sqrt{\sigma^2 + \varepsilon}} + \beta$$
///
/// Returning the window's [`NormStats`] enables exact forecast denormalization:
///
/// $$\hat{x}_i = \frac{\hat{y}_i - \beta}{\gamma} \cdot \sqrt{\sigma^2 + \varepsilon} + \mu$$
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct RevIn {
    eps: f64,
    gamma: f64,
    beta: f64,
}

impl Default for RevIn {
    fn default() -> Self {
        Self {
            eps: DEFAULT_REVIN_EPS,
            gamma: 1.0,
            beta: 0.0,
        }
    }
}

impl RevIn {
    /// Creates a default [`RevIn`] with `eps = 1e-5`, `gamma = 1.0`, and `beta = 0.0`.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates a [`RevIn`] with validated `eps > 0`, non-zero finite `gamma`, and finite `beta`.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidParameter`] if `eps <= 0`, `gamma == 0`, or any parameter is non-finite.
    pub fn with_params(eps: f64, gamma: f64, beta: f64) -> Result<Self, MlError> {
        let eps = validate_eps(eps)?;
        if !gamma.is_finite() || gamma.total_cmp(&0.0) == Ordering::Equal {
            return Err(MlError::InvalidParameter(gamma));
        }
        if !beta.is_finite() {
            return Err(MlError::InvalidParameter(beta));
        }
        Ok(Self { eps, gamma, beta })
    }

    /// Variance floor added under the square root.
    #[must_use]
    #[inline]
    pub fn eps(&self) -> f64 {
        self.eps
    }

    /// Affine scale parameter $\gamma$.
    #[must_use]
    #[inline]
    pub fn gamma(&self) -> f64 {
        self.gamma
    }

    /// Affine shift parameter $\beta$.
    #[must_use]
    #[inline]
    pub fn beta(&self) -> f64 {
        self.beta
    }

    /// Computes normalized values into caller-owned `out` buffer and returns the window's [`NormStats`].
    ///
    /// # Errors
    /// Returns [`MlError::InsufficientData`] if `window` is empty, or
    /// [`MlError::InvalidParameter`] if `window` contains non-finite values.
    pub fn normalize_window_into(
        &self,
        window: &[f64],
        out: &mut Vec<f64>,
    ) -> Result<NormStats, MlError> {
        let (mean, var) = two_pass_mean_var(window)?;
        let scale = (var + self.eps).sqrt();
        let stats = NormStats {
            center: mean,
            scale,
        };
        out.clear();
        out.reserve(window.len());
        for &v in window {
            out.push(self.gamma * ((v - mean) / scale) + self.beta);
        }
        Ok(stats)
    }

    /// Normalizes `window` and returns `(normalized_values, stats)`.
    ///
    /// # Errors
    /// Returns [`MlError::InsufficientData`] if `window` is empty, or
    /// [`MlError::InvalidParameter`] if `window` contains non-finite values.
    pub fn normalize_window(&self, window: &[f64]) -> Result<(Vec<f64>, NormStats), MlError> {
        let mut out = Vec::with_capacity(window.len());
        let stats = self.normalize_window_into(window, &mut out)?;
        Ok((out, stats))
    }

    /// Denormalizes `normalized` into caller-owned `out` buffer using the saved [`NormStats`].
    ///
    /// # Errors
    /// Returns [`MlError::InvalidParameter`] if `stats.scale <= 0` or is non-finite.
    pub fn denormalize_window_into(
        &self,
        normalized: &[f64],
        stats: NormStats,
        out: &mut Vec<f64>,
    ) -> Result<(), MlError> {
        let _ = validate_positive_finite(stats.scale)?;
        if !stats.center.is_finite() {
            return Err(MlError::InvalidParameter(stats.center));
        }
        out.clear();
        out.reserve(normalized.len());
        for &y in normalized {
            out.push(((y - self.beta) / self.gamma) * stats.scale + stats.center);
        }
        Ok(())
    }

    /// Denormalizes `normalized` back to raw coordinates using the saved [`NormStats`].
    ///
    /// # Errors
    /// Returns [`MlError::InvalidParameter`] if `stats.scale <= 0` or is non-finite.
    pub fn denormalize_window(
        &self,
        normalized: &[f64],
        stats: NormStats,
    ) -> Result<Vec<f64>, MlError> {
        let mut out = Vec::with_capacity(normalized.len());
        self.denormalize_window_into(normalized, stats, &mut out)?;
        Ok(out)
    }

    /// Serializes `RevIn` parameters to JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if serialization fails.
    pub fn to_json(&self) -> Result<String, MlError> {
        serialize_json(self)
    }

    /// Restores a [`RevIn`] configuration from JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if JSON parsing fails.
    pub fn from_json(json: &str) -> Result<Self, MlError> {
        deserialize_json(json)
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<NormalizerMode>();
    assert_send_sync::<NormStats>();
    assert_send_sync::<RollingZScore>();
    assert_send_sync::<RollingRobustMad>();
    assert_send_sync::<ExpandingScaler>();
    assert_send_sync::<RevIn>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;
    use proptest::prelude::*;

    fn ref_sample_mean_var(xs: &[f64]) -> (f64, f64) {
        let n = xs.len() as f64;
        let mean = xs.iter().sum::<f64>() / n;
        let var = xs.iter().map(|&x| (x - mean) * (x - mean)).sum::<f64>() / (n - 1.0);
        (mean, var.max(0.0))
    }

    fn ref_median(xs: &[f64]) -> f64 {
        let mut sorted = xs.to_vec();
        sorted.sort_by(f64::total_cmp);
        let n = sorted.len();
        if n.is_multiple_of(2) {
            0.5 * (sorted[n / 2 - 1] + sorted[n / 2])
        } else {
            sorted[n / 2]
        }
    }

    #[test]
    fn constructors_validate_inputs() {
        assert!(matches!(
            RollingZScore::new(1),
            Err(MlError::InvalidWindow {
                name: "period",
                min: 2,
                got: 1
            })
        ));
        assert!(matches!(
            RollingZScore::with_eps(5, 0.0),
            Err(MlError::InvalidParameter(_))
        ));
        assert!(matches!(
            RollingRobustMad::new(0),
            Err(MlError::InvalidWindow {
                name: "period",
                min: 1,
                got: 0
            })
        ));
        assert!(matches!(
            ExpandingScaler::new(1),
            Err(MlError::InvalidWindow {
                name: "min_samples",
                min: 2,
                got: 1
            })
        ));
        assert!(matches!(
            RevIn::with_params(1e-5, 0.0, 0.0),
            Err(MlError::InvalidParameter(_))
        ));
        assert!(matches!(
            RevIn::new().normalize_window(&[]),
            Err(MlError::InsufficientData)
        ));
    }

    #[test]
    fn constant_windows_emit_zero_not_nan() {
        let mut rz = RollingZScore::new(4).expect("valid period");
        let mut rm = RollingRobustMad::new(4).expect("valid period");
        let mut ex = ExpandingScaler::new(3).expect("valid min_samples");
        for _ in 0..4 {
            let _ = rz.next(42.0);
            let _ = rm.next(42.0);
            let _ = ex.next(42.0);
        }
        assert_eq!(rz.next(42.0), 0.0, "constant window z-score must be 0");
        assert_eq!(rm.next(42.0), 0.0, "constant window MAD score must be 0");
        assert_eq!(ex.next(42.0), 0.0, "constant expanding z-score must be 0");
    }

    #[test]
    fn freeze_prevents_live_stat_drift() {
        let mut rz = RollingZScore::new(4).expect("valid period");
        let mut rm = RollingRobustMad::new(4).expect("valid period");
        let mut ex = ExpandingScaler::new(3).expect("valid min_samples");
        for x in [10.0, 12.0, 14.0, 16.0] {
            let _ = rz.next(x);
            let _ = rm.next(x);
            let _ = ex.next(x);
        }
        let rz_stats = rz.stats().expect("rz warmed up");
        let rm_stats = rm.stats().expect("rm warmed up");
        let ex_stats = ex.stats().expect("ex warmed up");

        rz.freeze();
        rm.freeze();
        ex.freeze();

        // Feed massive regime shift; frozen stats must not budge.
        for shock in [1000.0, 5000.0, -2000.0] {
            let got_rz = rz.next(shock);
            let got_rm = rm.next(shock);
            let got_ex = ex.next(shock);
            assert_eq!(rz.stats(), Some(rz_stats));
            assert_eq!(rm.stats(), Some(rm_stats));
            assert_eq!(ex.stats(), Some(ex_stats));
            assert_relative_eq!(got_rz, rz_stats.transform(shock), epsilon = 1e-12);
            assert_relative_eq!(got_rm, rm_stats.transform(shock), epsilon = 1e-12);
            assert_relative_eq!(got_ex, ex_stats.transform(shock), epsilon = 1e-12);
        }
    }

    #[test]
    fn nan_self_heals_after_aging_out() {
        let mut rz = RollingZScore::new(3).expect("valid period");
        let mut rm = RollingRobustMad::new(3).expect("valid period");
        let mut ex = ExpandingScaler::new(2).expect("valid min_samples");

        assert!(rz.next(1.0).is_nan());
        assert!(rz.next(2.0).is_nan());
        assert!(rz.next(f64::NAN).is_nan());
        assert!(rz.next(4.0).is_nan());
        assert!(rz.next(5.0).is_nan());
        let healed_rz = rz.next(6.0);
        assert!(
            healed_rz.is_finite(),
            "RollingZScore must heal: {healed_rz}"
        );

        assert!(rm.next(1.0).is_nan());
        assert!(rm.next(2.0).is_nan());
        assert!(rm.next(f64::INFINITY).is_nan());
        assert!(rm.next(4.0).is_nan());
        assert!(rm.next(5.0).is_nan());
        let healed_rm = rm.next(6.0);
        assert!(
            healed_rm.is_finite(),
            "RollingRobustMad must heal: {healed_rm}"
        );

        assert!(ex.next(10.0).is_nan());
        assert!(ex.next(f64::NAN).is_nan());
        assert_eq!(ex.count(), 1, "NaN must not advance expanding count");
        assert!(ex.next(12.0).is_finite());
    }

    #[test]
    fn serde_json_checkpoint_round_trip() {
        let mut rz = RollingZScore::new(4).expect("valid period");
        let mut rm = RollingRobustMad::new(4).expect("valid period");
        let mut ex = ExpandingScaler::new(3).expect("valid min_samples");
        for x in [1.0, 3.0, 5.0, 7.0] {
            let _ = rz.next(x);
            let _ = rm.next(x);
            let _ = ex.next(x);
        }
        rz.freeze();
        rm.freeze();
        ex.freeze();

        let rz2 = RollingZScore::from_json(&rz.to_json().expect("ser")).expect("de");
        let rm2 = RollingRobustMad::from_json(&rm.to_json().expect("ser")).expect("de");
        let ex2 = ExpandingScaler::from_json(&ex.to_json().expect("ser")).expect("de");

        assert_eq!(rz2.mode(), NormalizerMode::Eval);
        assert_eq!(rz2.stats(), rz.stats());
        assert_eq!(rm2, rm);
        assert_eq!(ex2, ex);
        assert_relative_eq!(rm2.transform(9.0), rm.transform(9.0), epsilon = 1e-12);
    }

    proptest! {
        #[test]
        fn rolling_zscore_matches_two_pass_reference(
            period in 2usize..25,
            xs in prop::collection::vec(-1000.0f64..1000.0, 5..120),
        ) {
            let mut norm = RollingZScore::new(period).expect("valid period");
            for i in 0..xs.len() {
                let got = norm.next(xs[i]);
                if i + 1 < period {
                    prop_assert!(got.is_nan());
                } else {
                    let window = &xs[i + 1 - period..=i];
                    let (mean, var) = ref_sample_mean_var(window);
                    let scale = (var + DEFAULT_NORM_EPS).sqrt();
                    let want = (xs[i] - mean) / scale;
                    assert_relative_eq!(got, want, epsilon = 1e-9, max_relative = 1e-9);
                    let rt = norm.inverse_transform(got);
                    assert_relative_eq!(rt, xs[i], epsilon = 1e-9, max_relative = 1e-9);
                }
            }
        }

        #[test]
        fn rolling_robust_mad_matches_sorted_reference(
            period in 1usize..25,
            xs in prop::collection::vec(-1000.0f64..1000.0, 5..100),
        ) {
            let mut norm = RollingRobustMad::new(period).expect("valid period");
            for i in 0..xs.len() {
                let got = norm.next(xs[i]);
                if i + 1 < period {
                    prop_assert!(got.is_nan());
                } else {
                    let window = &xs[i + 1 - period..=i];
                    let med = ref_median(window);
                    let abs_devs: Vec<f64> = window.iter().map(|&v| (v - med).abs()).collect();
                    let mad = ref_median(&abs_devs);
                    let scale = (mad * MAD_GAUSSIAN_SCALE).max(DEFAULT_NORM_EPS);
                    let want = (xs[i] - med) / scale;
                    assert_relative_eq!(got, want, epsilon = 1e-9, max_relative = 1e-9);
                    let rt = norm.inverse_transform(got);
                    assert_relative_eq!(rt, xs[i], epsilon = 1e-9, max_relative = 1e-9);
                }
            }
        }

        #[test]
        fn expanding_scaler_matches_two_pass_reference(
            min_samples in 2usize..10,
            xs in prop::collection::vec(-1000.0f64..1000.0, 5..100),
        ) {
            let mut norm = ExpandingScaler::new(min_samples).expect("valid min_samples");
            for i in 0..xs.len() {
                let got = norm.next(xs[i]);
                if i + 1 < min_samples {
                    prop_assert!(got.is_nan());
                } else {
                    let (mean, var) = ref_sample_mean_var(&xs[..=i]);
                    let scale = (var + DEFAULT_NORM_EPS).sqrt();
                    let want = (xs[i] - mean) / scale;
                    assert_relative_eq!(got, want, epsilon = 1e-9, max_relative = 1e-9);
                    let rt = norm.inverse_transform(got);
                    assert_relative_eq!(rt, xs[i], epsilon = 1e-9, max_relative = 1e-9);
                }
            }
        }

        #[test]
        fn revin_round_trips_window(
            window in prop::collection::vec(-500.0f64..500.0, 2..64),
            gamma in 0.1f64..5.0,
            beta in -10.0f64..10.0,
        ) {
            let revin = RevIn::with_params(DEFAULT_REVIN_EPS, gamma, beta).expect("valid revin");
            let (normed, stats) = revin.normalize_window(&window).expect("valid window");
            let restored = revin.denormalize_window(&normed, stats).expect("valid denorm");
            for (&orig, &rt) in window.iter().zip(restored.iter()) {
                assert_relative_eq!(rt, orig, epsilon = 1e-9, max_relative = 1e-9);
            }
        }
    }
}
