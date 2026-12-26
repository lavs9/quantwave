//! Causal windowed tensor builders and time/cycle positional encodings.
//!
//! Converts flat `(num_rows, num_features)` feature matrices into contiguous
//! `(num_windows, seq_len, num_features)` (`BarMajor`) or
//! `(num_windows, num_features, seq_len)` (`ChannelMajor`) tensors with aligned
//! finiteness masks — eliminating cross-indicator seam bugs (`Conv1d` over
//! flattened indicator buffers) and cold-start inference mismatches.
//!
//! Also provides cyclical session/weekday encodings, Ehlers dominant-cycle
//! phase encodings, and Vaswani sinusoidal positional encodings for
//! permutation-invariant Attention/Transformer models.

use crate::ml::error::MlError;
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

/// Minutes in a 24-hour trading cycle.
pub const MINUTES_PER_DAY: f64 = 1440.0;

/// Days in a weekly cycle.
pub const DAYS_PER_WEEK: f64 = 7.0;

/// Memory layout for each trailing lookback window inside a 3D tensor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[non_exhaustive]
pub enum TensorLayout {
    /// `[seq_len, num_features]` per window (matches LSTM / Transformer / PatchTST).
    #[default]
    BarMajor,
    /// `[num_features, seq_len]` per window (matches `Conv1d` channel-first tensors).
    ChannelMajor,
}

/// Contiguous 3D windowed tensor with a per-window finiteness mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WindowedTensor {
    data: Vec<f64>,
    num_windows: usize,
    seq_len: usize,
    num_features: usize,
    layout: TensorLayout,
    valid_mask: Vec<bool>,
}

impl WindowedTensor {
    /// Flat row-major buffer containing all windows back-to-back.
    #[must_use]
    #[inline]
    pub fn as_slice(&self) -> &[f64] {
        &self.data
    }

    /// Consumes the tensor and returns the underlying flat buffer.
    #[must_use]
    pub fn into_data(self) -> Vec<f64> {
        self.data
    }

    /// Logical 3D shape matching [`Self::layout`]: `(W, T, F)` or `(W, F, T)`.
    #[must_use]
    #[inline]
    pub fn shape(&self) -> (usize, usize, usize) {
        match self.layout {
            TensorLayout::BarMajor => (self.num_windows, self.seq_len, self.num_features),
            TensorLayout::ChannelMajor => (self.num_windows, self.num_features, self.seq_len),
        }
    }

    /// Number of causal windows contained in this tensor.
    #[must_use]
    #[inline]
    pub fn num_windows(&self) -> usize {
        self.num_windows
    }

    /// Whether the tensor contains zero windows.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.num_windows == 0
    }

    /// Sequence length (bars per window).
    #[must_use]
    #[inline]
    pub fn seq_len(&self) -> usize {
        self.seq_len
    }

    /// Number of features (channels) per bar.
    #[must_use]
    #[inline]
    pub fn num_features(&self) -> usize {
        self.num_features
    }

    /// Per-window memory layout.
    #[must_use]
    #[inline]
    pub fn layout(&self) -> TensorLayout {
        self.layout
    }

    /// Boolean mask aligned with windows (`true` iff every element in the window is finite).
    #[must_use]
    #[inline]
    pub fn valid_mask(&self) -> &[bool] {
        &self.valid_mask
    }

    /// Indices of windows where every value is finite.
    #[must_use]
    pub fn valid_indices(&self) -> Vec<usize> {
        self.valid_mask
            .iter()
            .enumerate()
            .filter_map(|(i, &ok)| ok.then_some(i))
            .collect()
    }

    /// Borrows the contiguous slice for window `index`, if in bounds.
    #[must_use]
    pub fn window_slice(&self, index: usize) -> Option<&[f64]> {
        if index >= self.num_windows {
            return None;
        }
        let stride = self.seq_len.checked_mul(self.num_features)?;
        let start = index.checked_mul(stride)?;
        let end = start.checked_add(stride)?;
        self.data.get(start..end)
    }
}

/// Strictly causal sliding-window tensor builder over flat `(num_rows, num_features)` inputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowedTensorBuilder {
    seq_len: usize,
    num_features: usize,
    layout: TensorLayout,
}

impl WindowedTensorBuilder {
    /// Creates a new [`WindowedTensorBuilder`] with validated non-zero dimensions.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `seq_len == 0` or `num_features == 0`.
    pub fn new(seq_len: usize, num_features: usize, layout: TensorLayout) -> Result<Self, MlError> {
        if seq_len == 0 {
            return Err(MlError::InvalidWindow {
                name: "seq_len",
                min: 1,
                got: 0,
            });
        }
        if num_features == 0 {
            return Err(MlError::InvalidWindow {
                name: "num_features",
                min: 1,
                got: 0,
            });
        }
        Ok(Self {
            seq_len,
            num_features,
            layout,
        })
    }

    /// Configured sequence length per window.
    #[must_use]
    #[inline]
    pub fn seq_len(&self) -> usize {
        self.seq_len
    }

    /// Configured feature count per bar.
    #[must_use]
    #[inline]
    pub fn num_features(&self) -> usize {
        self.num_features
    }

    /// Configured memory layout.
    #[must_use]
    #[inline]
    pub fn layout(&self) -> TensorLayout {
        self.layout
    }

    /// Writes causal trailing windows into caller-owned buffers and returns the window count.
    ///
    /// Window `w` covers input rows `[w .. w + seq_len)`.
    ///
    /// # Errors
    /// Returns [`MlError::DimensionMismatch`] if `rows.len()` is not a multiple of `num_features`,
    /// or [`MlError::InsufficientData`] if there are fewer than `seq_len` rows.
    pub fn build_into(
        &self,
        rows: &[f64],
        out: &mut Vec<f64>,
        valid_mask: &mut Vec<bool>,
    ) -> Result<usize, MlError> {
        if !rows.len().is_multiple_of(self.num_features) {
            return Err(MlError::DimensionMismatch {
                expected: self.num_features,
                got: rows.len() % self.num_features,
            });
        }
        let num_rows = rows.len() / self.num_features;
        if num_rows < self.seq_len {
            return Err(MlError::InsufficientData);
        }

        let num_windows = num_rows - self.seq_len + 1;
        let window_elems = self.seq_len * self.num_features;
        out.clear();
        out.reserve(num_windows * window_elems);
        valid_mask.clear();
        valid_mask.reserve(num_windows);

        for w in 0..num_windows {
            let mut all_finite = true;
            match self.layout {
                TensorLayout::BarMajor => {
                    let start = w * self.num_features;
                    let end = start + window_elems;
                    let slice = &rows[start..end];
                    for &v in slice {
                        if !v.is_finite() {
                            all_finite = false;
                        }
                    }
                    out.extend_from_slice(slice);
                }
                TensorLayout::ChannelMajor => {
                    for f in 0..self.num_features {
                        for t in 0..self.seq_len {
                            let v = rows[(w + t) * self.num_features + f];
                            if !v.is_finite() {
                                all_finite = false;
                            }
                            out.push(v);
                        }
                    }
                }
            }
            valid_mask.push(all_finite);
        }

        Ok(num_windows)
    }

    /// Builds a contiguous [`WindowedTensor`] from flat row-major `(num_rows, num_features)` data.
    ///
    /// # Errors
    /// Returns [`MlError::DimensionMismatch`] if `rows.len()` is not a multiple of `num_features`,
    /// or [`MlError::InsufficientData`] if there are fewer than `seq_len` rows.
    pub fn build(&self, rows: &[f64]) -> Result<WindowedTensor, MlError> {
        let mut data = Vec::new();
        let mut valid_mask = Vec::new();
        let num_windows = self.build_into(rows, &mut data, &mut valid_mask)?;
        Ok(WindowedTensor {
            data,
            num_windows,
            seq_len: self.seq_len,
            num_features: self.num_features,
            layout: self.layout,
            valid_mask,
        })
    }
}

/// Live streaming ring buffer emitting windows bit-identical to [`WindowedTensorBuilder`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StreamingWindowBuffer {
    seq_len: usize,
    num_features: usize,
    layout: TensorLayout,
    ring: Vec<f64>,
    head: usize,
    filled: usize,
}

impl StreamingWindowBuffer {
    /// Creates a new [`StreamingWindowBuffer`] with validated non-zero dimensions.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidWindow`] if `seq_len == 0` or `num_features == 0`.
    pub fn new(seq_len: usize, num_features: usize, layout: TensorLayout) -> Result<Self, MlError> {
        if seq_len == 0 {
            return Err(MlError::InvalidWindow {
                name: "seq_len",
                min: 1,
                got: 0,
            });
        }
        if num_features == 0 {
            return Err(MlError::InvalidWindow {
                name: "num_features",
                min: 1,
                got: 0,
            });
        }
        Ok(Self {
            seq_len,
            num_features,
            layout,
            ring: vec![0.0; seq_len * num_features],
            head: 0,
            filled: 0,
        })
    }

    /// Sequence length per window.
    #[must_use]
    #[inline]
    pub fn seq_len(&self) -> usize {
        self.seq_len
    }

    /// Number of features per bar.
    #[must_use]
    #[inline]
    pub fn num_features(&self) -> usize {
        self.num_features
    }

    /// Output window layout.
    #[must_use]
    #[inline]
    pub fn layout(&self) -> TensorLayout {
        self.layout
    }

    /// Whether `seq_len` bars have been pushed and a full window is available.
    #[must_use]
    #[inline]
    pub fn is_ready(&self) -> bool {
        self.filled == self.seq_len
    }

    /// Number of bars currently buffered (at most `seq_len`).
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.filled
    }

    /// Whether zero bars have been buffered.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.filled == 0
    }

    /// Pushes one feature row of length `num_features`.
    ///
    /// Returns `true` when the buffer holds a full `seq_len` window.
    ///
    /// # Errors
    /// Returns [`MlError::DimensionMismatch`] if `row.len() != num_features`.
    pub fn push(&mut self, row: &[f64]) -> Result<bool, MlError> {
        if row.len() != self.num_features {
            return Err(MlError::DimensionMismatch {
                expected: self.num_features,
                got: row.len(),
            });
        }
        let start = self.head * self.num_features;
        let end = start + self.num_features;
        self.ring[start..end].copy_from_slice(row);
        self.head = (self.head + 1) % self.seq_len;
        if self.filled < self.seq_len {
            self.filled += 1;
        }
        Ok(self.is_ready())
    }

    /// Writes the current chronological window into `out`.
    ///
    /// Returns `Ok(None)` while warming up, or `Ok(Some(all_finite))` when ready.
    pub fn write_window(&self, out: &mut Vec<f64>) -> Option<bool> {
        if !self.is_ready() {
            return None;
        }
        let total = self.seq_len * self.num_features;
        out.clear();
        out.reserve(total);
        let mut all_finite = true;
        match self.layout {
            TensorLayout::BarMajor => {
                for step in 0..self.seq_len {
                    let row_idx = (self.head + step) % self.seq_len;
                    let start = row_idx * self.num_features;
                    let slice = &self.ring[start..start + self.num_features];
                    for &v in slice {
                        if !v.is_finite() {
                            all_finite = false;
                        }
                    }
                    out.extend_from_slice(slice);
                }
            }
            TensorLayout::ChannelMajor => {
                for f in 0..self.num_features {
                    for step in 0..self.seq_len {
                        let row_idx = (self.head + step) % self.seq_len;
                        let v = self.ring[row_idx * self.num_features + f];
                        if !v.is_finite() {
                            all_finite = false;
                        }
                        out.push(v);
                    }
                }
            }
        }
        Some(all_finite)
    }

    /// Allocates and returns `(window, all_finite)` when ready, or `None` during warmup.
    #[must_use]
    pub fn window(&self) -> Option<(Vec<f64>, bool)> {
        let mut buf = Vec::with_capacity(self.seq_len * self.num_features);
        let valid = self.write_window(&mut buf)?;
        Some((buf, valid))
    }

    /// Clears all buffered bars while preserving configuration.
    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.head = 0;
        self.filled = 0;
    }

    /// Serializes buffer state to JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if serialization fails.
    pub fn to_json(&self) -> Result<String, MlError> {
        serde_json::to_string(self).map_err(|e| MlError::Serialization(e.to_string()))
    }

    /// Restores buffer state from JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if JSON parsing fails.
    pub fn from_json(json: &str) -> Result<Self, MlError> {
        serde_json::from_str(json).map_err(|e| MlError::Serialization(e.to_string()))
    }
}

/// Encodes a periodic scalar `value` over `period` as `(sin(2π value / period), cos(2π value / period))`.
///
/// # Errors
/// Returns [`MlError::InvalidParameter`] if `value` is non-finite or `period` is not strictly positive and finite.
pub fn cyclical_encode(value: f64, period: f64) -> Result<(f64, f64), MlError> {
    if !value.is_finite() {
        return Err(MlError::InvalidParameter(value));
    }
    if !period.is_finite() || period <= 0.0 {
        return Err(MlError::InvalidParameter(period));
    }
    let angle = TAU * (value / period);
    Ok(angle.sin_cos())
}

/// Encodes `(minute_of_day, day_of_week)` as `[sin_min, cos_min, sin_dow, cos_dow]`.
///
/// # Errors
/// Returns [`MlError::InvalidParameter`] if either input is non-finite.
pub fn cyclical_session_encoding(
    minute_of_day: f64,
    day_of_week: f64,
) -> Result<[f64; 4], MlError> {
    let (sm, cm) = cyclical_encode(minute_of_day, MINUTES_PER_DAY)?;
    let (sd, cd) = cyclical_encode(day_of_week, DAYS_PER_WEEK)?;
    Ok([sm, cm, sd, cd])
}

/// Encodes an oscillator or Ehlers dominant-cycle phase (in radians) as `(sin(phase), cos(phase))`.
#[must_use]
#[inline]
pub fn phase_encoding(phase_radians: f64) -> (f64, f64) {
    if !phase_radians.is_finite() {
        return (f64::NAN, f64::NAN);
    }
    phase_radians.sin_cos()
}

/// Builds a flat `(seq_len * d_model)` Vaswani sinusoidal positional-encoding matrix.
///
/// # Errors
/// Returns [`MlError::InvalidWindow`] if `seq_len == 0` or `d_model == 0`.
pub fn sinusoidal_position_encoding(seq_len: usize, d_model: usize) -> Result<Vec<f64>, MlError> {
    if seq_len == 0 {
        return Err(MlError::InvalidWindow {
            name: "seq_len",
            min: 1,
            got: 0,
        });
    }
    if d_model == 0 {
        return Err(MlError::InvalidWindow {
            name: "d_model",
            min: 1,
            got: 0,
        });
    }
    let mut out = vec![0.0; seq_len * d_model];
    let denom_scale = d_model as f64;
    for pos in 0..seq_len {
        let p = pos as f64;
        for i in (0..d_model).step_by(2) {
            let div = 10_000.0_f64.powf(i as f64 / denom_scale);
            let angle = p / div;
            let (s, c) = angle.sin_cos();
            out[pos * d_model + i] = s;
            if i + 1 < d_model {
                out[pos * d_model + i + 1] = c;
            }
        }
    }
    Ok(out)
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<TensorLayout>();
    assert_send_sync::<WindowedTensor>();
    assert_send_sync::<WindowedTensorBuilder>();
    assert_send_sync::<StreamingWindowBuffer>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;
    use proptest::prelude::*;

    #[test]
    fn bar_and_channel_major_layouts_match_exact_indexing() {
        // 3 bars x 2 features:
        // bar 0: [1, 10], bar 1: [2, 20], bar 2: [3, 30]
        let rows = [1.0, 10.0, 2.0, 20.0, 3.0, 30.0];
        let bm = WindowedTensorBuilder::new(2, 2, TensorLayout::BarMajor)
            .expect("valid")
            .build(&rows)
            .expect("build");
        assert_eq!(bm.shape(), (2, 2, 2));
        assert_eq!(bm.window_slice(0), Some(&[1.0, 10.0, 2.0, 20.0][..]));
        assert_eq!(bm.window_slice(1), Some(&[2.0, 20.0, 3.0, 30.0][..]));
        assert_eq!(bm.valid_mask(), &[true, true]);

        let cm = WindowedTensorBuilder::new(2, 2, TensorLayout::ChannelMajor)
            .expect("valid")
            .build(&rows)
            .expect("build");
        assert_eq!(cm.shape(), (2, 2, 2));
        assert_eq!(cm.window_slice(0), Some(&[1.0, 2.0, 10.0, 20.0][..]));
        assert_eq!(cm.window_slice(1), Some(&[2.0, 3.0, 20.0, 30.0][..]));
    }

    #[test]
    fn valid_mask_flags_non_finite_windows_only() {
        let rows = [1.0, 2.0, f64::NAN, 4.0, 5.0, 6.0, 7.0, 8.0];
        let t = WindowedTensorBuilder::new(2, 2, TensorLayout::BarMajor)
            .expect("valid")
            .build(&rows)
            .expect("build");
        assert_eq!(t.valid_mask(), &[false, false, true]);
        assert_eq!(t.valid_indices(), vec![2]);
    }

    #[test]
    fn cyclical_and_sinusoidal_encodings_properties() {
        let (s0, c0) = cyclical_encode(0.0, MINUTES_PER_DAY).expect("valid");
        let (s1, c1) = cyclical_encode(MINUTES_PER_DAY, MINUTES_PER_DAY).expect("valid");
        assert_relative_eq!(s0, s1, epsilon = 1e-12);
        assert_relative_eq!(c0, c1, epsilon = 1e-12);

        let sess = cyclical_session_encoding(720.0, 3.5).expect("valid");
        assert_relative_eq!(sess[0] * sess[0] + sess[1] * sess[1], 1.0, epsilon = 1e-12);
        assert_relative_eq!(sess[2] * sess[2] + sess[3] * sess[3], 1.0, epsilon = 1e-12);

        let (ps, pc) = phase_encoding(1.23);
        assert_relative_eq!(ps * ps + pc * pc, 1.0, epsilon = 1e-12);
        assert!(phase_encoding(f64::NAN).0.is_nan());

        let pe = sinusoidal_position_encoding(8, 6).expect("valid");
        assert_eq!(pe.len(), 48);
        assert_relative_eq!(pe[0], 0.0, epsilon = 1e-12);
        assert_relative_eq!(pe[1], 1.0, epsilon = 1e-12);
    }

    proptest! {
        #[test]
        fn streaming_window_matches_batch_builder_bit_identically(
            seq_len in 1usize..12,
            num_features in 1usize..6,
            extra_rows in 0usize..20,
            use_channel_major in any::<bool>(),
            raw in prop::collection::vec(-100.0f64..100.0, 200),
        ) {
            let layout = if use_channel_major {
                TensorLayout::ChannelMajor
            } else {
                TensorLayout::BarMajor
            };
            let n_rows = seq_len + extra_rows;
            let needed = n_rows * num_features;
            let rows: Vec<f64> = raw.iter().copied().cycle().take(needed).collect();

            let batch = WindowedTensorBuilder::new(seq_len, num_features, layout)
                .expect("valid")
                .build(&rows)
                .expect("build");

            let mut stream = StreamingWindowBuffer::new(seq_len, num_features, layout)
                .expect("valid");
            let mut win_idx = 0usize;
            for r in 0..n_rows {
                let row = &rows[r * num_features..(r + 1) * num_features];
                if stream.push(row).expect("push") {
                    let (got, valid) = stream.window().expect("ready");
                    prop_assert_eq!(Some(got.as_slice()), batch.window_slice(win_idx));
                    prop_assert_eq!(valid, batch.valid_mask()[win_idx]);
                    win_idx += 1;
                }
            }
            prop_assert_eq!(win_idx, batch.num_windows());
        }
    }
}
