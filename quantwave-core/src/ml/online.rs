//! Online adaptive streaming regression models (Recursive Least Squares / Ridge).

use crate::ml::error::MlError;
use serde::{Deserialize, Serialize};

/// Online adaptive Ridge regression using exponentially weighted Recursive Least Squares (RLS).
///
/// Updates weights $w_t \in \mathbb{R}^d$ and inverse covariance $P_t \in \mathbb{R}^{d \times d}$
/// in $O(d^2)$ time per bar with forgetting factor $\lambda \in (0, 1]$ and ridge prior $\delta > 0$.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OnlineRidge {
    num_features: usize,
    forgetting_factor: f64,
    ridge: f64,
    weights: Vec<f64>,
    bias: f64,
    p_inv_cov: Vec<f64>,
    updates: usize,
}

impl OnlineRidge {
    /// Creates a new [`OnlineRidge`] model for `num_features` inputs.
    ///
    /// # Errors
    /// Returns [`MlError::DimensionMismatch`] if `num_features == 0`, or
    /// [`MlError::InvalidParameter`] if `forgetting_factor` is not in `(0, 1]` or `ridge <= 0`.
    pub fn new(num_features: usize, forgetting_factor: f64, ridge: f64) -> Result<Self, MlError> {
        if num_features == 0 {
            return Err(MlError::DimensionMismatch {
                expected: 1,
                got: 0,
            });
        }
        if !forgetting_factor.is_finite() || forgetting_factor <= 0.0 || forgetting_factor > 1.0 {
            return Err(MlError::InvalidParameter(forgetting_factor));
        }
        if !ridge.is_finite() || ridge <= 0.0 {
            return Err(MlError::InvalidParameter(ridge));
        }

        // Augmented dimension d + 1 (features + intercept bias)
        let dim = num_features + 1;
        let init_diag = 1.0 / ridge;
        let mut p_inv_cov = vec![0.0; dim * dim];
        for i in 0..dim {
            p_inv_cov[i * dim + i] = init_diag;
        }

        Ok(Self {
            num_features,
            forgetting_factor,
            ridge,
            weights: vec![0.0; num_features],
            bias: 0.0,
            p_inv_cov,
            updates: 0,
        })
    }

    #[inline]
    pub fn num_features(&self) -> usize {
        self.num_features
    }

    #[inline]
    pub fn forgetting_factor(&self) -> f64 {
        self.forgetting_factor
    }

    #[inline]
    pub fn ridge(&self) -> f64 {
        self.ridge
    }

    #[inline]
    pub fn weights(&self) -> &[f64] {
        &self.weights
    }

    #[inline]
    pub fn bias(&self) -> f64 {
        self.bias
    }

    #[inline]
    pub fn updates(&self) -> usize {
        self.updates
    }

    /// Predicts $\hat{y} = w^T x + b$ without mutating model state.
    ///
    /// # Errors
    /// Returns [`MlError::DimensionMismatch`] if `features.len() != self.num_features`.
    pub fn predict(&self, features: &[f64]) -> Result<f64, MlError> {
        if features.len() != self.num_features {
            return Err(MlError::DimensionMismatch {
                expected: self.num_features,
                got: features.len(),
            });
        }
        let dot: f64 = self
            .weights
            .iter()
            .zip(features.iter())
            .map(|(w, x)| w * x)
            .sum();
        Ok(dot + self.bias)
    }

    /// Updates the model with one `(features, target)` observation and returns `(prediction_before_update, error)`.
    ///
    /// # Errors
    /// Returns [`MlError::DimensionMismatch`] if `features.len() != self.num_features`.
    pub fn update(&mut self, features: &[f64], target: f64) -> Result<(f64, f64), MlError> {
        let pred = self.predict(features)?;
        let err = target - pred;

        let dim = self.num_features + 1;
        let mut x_aug = Vec::with_capacity(dim);
        x_aug.extend_from_slice(features);
        x_aug.push(1.0);

        // px = P * x_aug
        let mut px = vec![0.0; dim];
        for r in 0..dim {
            let row = &self.p_inv_cov[r * dim..(r + 1) * dim];
            let mut sum = 0.0;
            for c in 0..dim {
                sum += row[c] * x_aug[c];
            }
            px[r] = sum;
        }

        let x_px: f64 = x_aug.iter().zip(px.iter()).map(|(a, b)| a * b).sum();
        let denom = self.forgetting_factor + x_px;
        let inv_lambda = 1.0 / self.forgetting_factor;

        // Kalman/RLS gain k = px / (lambda + x^T P x)
        let mut gain = vec![0.0; dim];
        for r in 0..dim {
            gain[r] = px[r] / denom;
        }

        for i in 0..self.num_features {
            self.weights[i] += gain[i] * err;
        }
        self.bias += gain[self.num_features] * err;

        // P_new = (P - k * px^T) / lambda
        for r in 0..dim {
            let kr = gain[r];
            let row = &mut self.p_inv_cov[r * dim..(r + 1) * dim];
            for c in 0..dim {
                row[c] = (row[c] - kr * px[c]) * inv_lambda;
            }
        }

        self.updates += 1;
        Ok((pred, err))
    }

    /// Resets weights, bias, and inverse covariance back to the ridge prior.
    pub fn reset(&mut self) {
        self.weights.fill(0.0);
        self.bias = 0.0;
        let dim = self.num_features + 1;
        self.p_inv_cov.fill(0.0);
        let init_diag = 1.0 / self.ridge;
        for i in 0..dim {
            self.p_inv_cov[i * dim + i] = init_diag;
        }
        self.updates = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn test_online_ridge_converges_to_linear_rule() {
        let mut model = OnlineRidge::new(2, 0.99, 1e-3).unwrap();
        for i in 0..80 {
            let x0 = (i as f64) * 0.1;
            let x1 = ((i as f64) * 0.3).sin();
            let y = 2.5 * x0 - 1.5 * x1 + 0.75;
            model.update(&[x0, x1], y).unwrap();
        }
        assert_relative_eq!(model.weights()[0], 2.5, epsilon = 1e-2);
        assert_relative_eq!(model.weights()[1], -1.5, epsilon = 1e-2);
        assert_relative_eq!(model.bias(), 0.75, epsilon = 1e-2);
    }
}
