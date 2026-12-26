//! Multi-asset and information-driven volume-bar tensor builders.
//!
//! Produces contiguous `(num_windows, num_assets, seq_len, num_features)` (or
//! channel-major per asset) tensors for cross-sectional attention, stat-arb
//! `Conv3d`, and portfolio NNs, plus causal fixed-volume information bar
//! aggregation avoiding fixed time-bar distortion.

use crate::ml::error::MlError;
use crate::ml::windowing::{TensorLayout, WindowedTensorBuilder};
use serde::{Deserialize, Serialize};

/// Contiguous 4D tensor aligned across `num_assets` with a joint finiteness mask.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MultiAssetTensor {
    data: Vec<f64>,
    num_windows: usize,
    num_assets: usize,
    seq_len: usize,
    num_features: usize,
    layout: TensorLayout,
    valid_mask: Vec<bool>,
}

impl MultiAssetTensor {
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

    /// Logical 4D shape: `(W, A, T, F)` (`BarMajor`) or `(W, A, F, T)` (`ChannelMajor`).
    #[must_use]
    #[inline]
    pub fn shape(&self) -> (usize, usize, usize, usize) {
        match self.layout {
            TensorLayout::BarMajor => (
                self.num_windows,
                self.num_assets,
                self.seq_len,
                self.num_features,
            ),
            TensorLayout::ChannelMajor => (
                self.num_windows,
                self.num_assets,
                self.num_features,
                self.seq_len,
            ),
        }
    }

    /// Joint per-window finiteness mask (`true` iff every asset/bar/feature is finite).
    #[must_use]
    #[inline]
    pub fn valid_mask(&self) -> &[bool] {
        &self.valid_mask
    }

    /// Number of causal windows contained in this tensor.
    #[must_use]
    #[inline]
    pub fn num_windows(&self) -> usize {
        self.num_windows
    }

    /// Number of aligned assets.
    #[must_use]
    #[inline]
    pub fn num_assets(&self) -> usize {
        self.num_assets
    }

    /// Configured memory layout per asset window.
    #[must_use]
    #[inline]
    pub fn layout(&self) -> TensorLayout {
        self.layout
    }
}

/// Aggregates equal-length per-asset row-major `(num_rows, num_features)` slices into a
/// causal 4D [`MultiAssetTensor`] reusing [`WindowedTensorBuilder`].
///
/// # Errors
/// Returns [`MlError::InsufficientData`] if `asset_rows` is empty or shorter than `seq_len`,
/// [`MlError::InvalidWindow`] if `seq_len == 0` or `num_features == 0`, or
/// [`MlError::DimensionMismatch`] if assets have unequal lengths or non-multiple widths.
pub fn build_multi_asset_tensor(
    asset_rows: &[&[f64]],
    seq_len: usize,
    num_features: usize,
    layout: TensorLayout,
) -> Result<MultiAssetTensor, MlError> {
    if asset_rows.is_empty() {
        return Err(MlError::InsufficientData);
    }
    let builder = WindowedTensorBuilder::new(seq_len, num_features, layout)?;
    let expected_len = asset_rows[0].len();
    let mut per_asset = Vec::with_capacity(asset_rows.len());
    for rows in asset_rows {
        if rows.len() != expected_len {
            return Err(MlError::DimensionMismatch {
                expected: expected_len,
                got: rows.len(),
            });
        }
        per_asset.push(builder.build(rows)?);
    }

    let num_windows = per_asset[0].num_windows();
    let num_assets = per_asset.len();
    let win_elems = seq_len * num_features;
    let mut data = Vec::with_capacity(num_windows * num_assets * win_elems);
    let mut valid_mask = vec![true; num_windows];

    for (w, mask_slot) in valid_mask.iter_mut().enumerate() {
        for asset in &per_asset {
            if !asset.valid_mask()[w] {
                *mask_slot = false;
            }
            if let Some(slice) = asset.window_slice(w) {
                data.extend_from_slice(slice);
            }
        }
    }

    Ok(MultiAssetTensor {
        data,
        num_windows,
        num_assets,
        seq_len,
        num_features,
        layout,
        valid_mask,
    })
}

/// Completed fixed-volume information bar `[open, high, low, close, vwap]`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct VolumeBar {
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub vwap: f64,
}

/// Aggregates causal `(close, volume)` observations into fixed-volume information bars.
///
/// Splits incoming bar volume across bucket boundaries cleanly so each completed bar
/// accumulates exactly `bucket_size` volume.
///
/// # Errors
/// Returns [`MlError::DimensionMismatch`] if `closes.len() != volumes.len()`, or
/// [`MlError::InvalidParameter`] if `bucket_size` is not strictly positive and finite.
pub fn build_volume_bars(
    closes: &[f64],
    volumes: &[f64],
    bucket_size: f64,
) -> Result<Vec<VolumeBar>, MlError> {
    if closes.len() != volumes.len() {
        return Err(MlError::DimensionMismatch {
            expected: closes.len(),
            got: volumes.len(),
        });
    }
    if !bucket_size.is_finite() || bucket_size <= 0.0 {
        return Err(MlError::InvalidParameter(bucket_size));
    }

    let mut bars = Vec::new();
    let mut cur_vol = 0.0;
    let mut pv_sum = 0.0;
    let mut open = 0.0;
    let mut high = f64::NEG_INFINITY;
    let mut low = f64::INFINITY;

    for (&price, &vol) in closes.iter().zip(volumes.iter()) {
        if !price.is_finite() || !vol.is_finite() || vol <= 0.0 {
            continue;
        }
        let mut remaining = vol;
        while remaining > 0.0 {
            if cur_vol == 0.0 {
                open = price;
                high = price;
                low = price;
                pv_sum = 0.0;
            } else {
                high = high.max(price);
                low = low.min(price);
            }
            let space = bucket_size - cur_vol;
            let take = remaining.min(space);
            cur_vol += take;
            pv_sum += price * take;
            remaining -= take;

            if cur_vol >= bucket_size - 1e-12 {
                bars.push(VolumeBar {
                    open,
                    high,
                    low,
                    close: price,
                    vwap: pv_sum / cur_vol,
                });
                cur_vol = 0.0;
            }
        }
    }
    Ok(bars)
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<MultiAssetTensor>();
    assert_send_sync::<VolumeBar>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn multi_asset_tensor_aligns_and_masks_jointly() {
        let a0 = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
        let a1 = [10.0, 20.0, f64::NAN, 40.0, 50.0, 60.0];
        let t = build_multi_asset_tensor(&[&a0, &a1], 2, 2, TensorLayout::BarMajor)
            .expect("valid build");
        assert_eq!(t.shape(), (2, 2, 2, 2));
        // Window 0 includes row 1 (NaN in asset 1); window 1 includes rows 1..=2 (also NaN in asset 1).
        assert_eq!(t.valid_mask(), &[false, false]);

        let a2 = [10.0, 20.0, 30.0, 40.0, 50.0, 60.0];
        let t2 = build_multi_asset_tensor(&[&a0, &a2], 2, 2, TensorLayout::BarMajor)
            .expect("valid build");
        assert_eq!(t2.valid_mask(), &[true, true]);
    }

    #[test]
    fn volume_bars_split_exact_bucket_sizes() {
        let closes = [100.0, 102.0, 104.0];
        let volumes = [60.0, 90.0, 50.0];
        let bars = build_volume_bars(&closes, &volumes, 100.0).expect("valid");
        assert_eq!(bars.len(), 2);
        assert_relative_eq!(bars[0].open, 100.0, epsilon = 1e-12);
        assert_relative_eq!(bars[0].close, 102.0, epsilon = 1e-12);
        assert_relative_eq!(
            bars[0].vwap,
            (60.0 * 100.0 + 40.0 * 102.0) / 100.0,
            epsilon = 1e-12
        );
        assert_relative_eq!(bars[1].open, 102.0, epsilon = 1e-12);
        assert_relative_eq!(bars[1].close, 104.0, epsilon = 1e-12);
        assert_relative_eq!(
            bars[1].vwap,
            (50.0 * 102.0 + 50.0 * 104.0) / 100.0,
            epsilon = 1e-12
        );
    }
}
