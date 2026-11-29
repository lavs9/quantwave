//! Differentiable 1D Kalman Filter with analytical gradients w.r.t. process noise $Q$ and measurement noise $R$.

use crate::ml::error::MlError;
use crate::traits::Next;
use serde::{Deserialize, Serialize};

/// Output and analytical noise-parameter gradients from [`DifferentiableKalman`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DifferentiableKalmanOutput {
    pub estimate: f64,
    pub gain: f64,
    pub grad_q: f64,
    pub grad_r: f64,
}

/// 1D scalar Kalman Filter with learnable process noise $Q > 0$ and measurement noise $R > 0$.
///
/// Propagates exact analytical sensitivities $\frac{\partial \hat{x}_t}{\partial Q}$,
/// $\frac{\partial P_t}{\partial Q}$, $\frac{\partial \hat{x}_t}{\partial R}$, and
/// $\frac{\partial P_t}{\partial R}$ through every predict/update cycle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DifferentiableKalman {
    q: f64,
    r: f64,
    x: Option<f64>,
    p: f64,
    dx_dq: f64,
    dp_dq: f64,
    dx_dr: f64,
    dp_dr: f64,
    bars_consumed: usize,
    last_output: Option<DifferentiableKalmanOutput>,
}

impl DifferentiableKalman {
    /// Creates a new [`DifferentiableKalman`] filter.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidParameter`] if `q <= 0.0`, `r <= 0.0`, or not finite.
    pub fn new(q: f64, r: f64) -> Result<Self, MlError> {
        if !q.is_finite() || q <= 0.0 {
            return Err(MlError::InvalidParameter(q));
        }
        if !r.is_finite() || r <= 0.0 {
            return Err(MlError::InvalidParameter(r));
        }
        Ok(Self {
            q,
            r,
            x: None,
            p: 1.0,
            dx_dq: 0.0,
            dp_dq: 0.0,
            dx_dr: 0.0,
            dp_dr: 0.0,
            bars_consumed: 0,
            last_output: None,
        })
    }

    #[inline]
    pub fn process_noise(&self) -> f64 {
        self.q
    }

    #[inline]
    pub fn measurement_noise(&self) -> f64 {
        self.r
    }

    #[inline]
    pub fn bars_consumed(&self) -> usize {
        self.bars_consumed
    }

    #[inline]
    pub fn last_output(&self) -> Option<DifferentiableKalmanOutput> {
        self.last_output
    }

    pub fn set_noise(&mut self, q: f64, r: f64) -> Result<(), MlError> {
        if !q.is_finite() || q <= 0.0 {
            return Err(MlError::InvalidParameter(q));
        }
        if !r.is_finite() || r <= 0.0 {
            return Err(MlError::InvalidParameter(r));
        }
        self.q = q;
        self.r = r;
        Ok(())
    }

    /// Updates `(q, r)` along the negative gradient of a downstream loss.
    pub fn update_noise(
        &mut self,
        learning_rate: f64,
        loss_gradient: f64,
        min_noise: f64,
        max_noise: f64,
    ) {
        let Some(last) = self.last_output else {
            return;
        };
        let lo = if min_noise.is_finite() && min_noise > 0.0 {
            min_noise
        } else {
            1e-8
        };
        let hi = if max_noise.is_finite() && max_noise >= lo {
            max_noise
        } else {
            lo
        };
        self.q = (self.q - learning_rate * loss_gradient * last.grad_q).clamp(lo, hi);
        self.r = (self.r - learning_rate * loss_gradient * last.grad_r).clamp(lo, hi);
    }

    /// Processes one measurement `z` and returns `(estimate, gain, grad_q, grad_r)`.
    pub fn step(&mut self, z: f64) -> DifferentiableKalmanOutput {
        self.bars_consumed += 1;
        let out = match self.x {
            None => {
                self.x = Some(z);
                self.p = self.r;
                self.dx_dq = 0.0;
                self.dp_dq = 0.0;
                self.dx_dr = 0.0;
                self.dp_dr = 1.0;
                DifferentiableKalmanOutput {
                    estimate: z,
                    gain: 1.0,
                    grad_q: 0.0,
                    grad_r: 0.0,
                }
            }
            Some(x_prev) => {
                // Predict: x_pred = x_prev, p_pred = p_prev + Q
                let p_pred = self.p + self.q;
                let dp_pred_dq = self.dp_dq + 1.0;
                let dp_pred_dr = self.dp_dr;

                // Gain: K = p_pred / (p_pred + R)
                let denom = p_pred + self.r;
                let denom2 = denom * denom;
                let k = p_pred / denom;
                let dk_dq = (self.r * dp_pred_dq) / denom2;
                let dk_dr = (self.r * dp_pred_dr - p_pred) / denom2;

                // Update estimate: x = x_prev + K * (z - x_prev)
                let innov = z - x_prev;
                let x_new = x_prev + k * innov;
                let dx_dq = (1.0 - k) * self.dx_dq + dk_dq * innov;
                let dx_dr = (1.0 - k) * self.dx_dr + dk_dr * innov;

                // Update covariance: P = (1 - K) * p_pred = (p_pred * R) / (p_pred + R)
                let p_new = (1.0 - k) * p_pred;
                let dp_dq = (1.0 - k) * dp_pred_dq - dk_dq * p_pred;
                let dp_dr = (1.0 - k) * dp_pred_dr - dk_dr * p_pred;

                self.x = Some(x_new);
                self.p = p_new;
                self.dx_dq = dx_dq;
                self.dp_dq = dp_dq;
                self.dx_dr = dx_dr;
                self.dp_dr = dp_dr;

                DifferentiableKalmanOutput {
                    estimate: x_new,
                    gain: k,
                    grad_q: dx_dq,
                    grad_r: dx_dr,
                }
            }
        };
        self.last_output = Some(out);
        out
    }

    pub fn reset(&mut self) {
        self.x = None;
        self.p = 1.0;
        self.dx_dq = 0.0;
        self.dp_dq = 0.0;
        self.dx_dr = 0.0;
        self.dp_dr = 0.0;
        self.bars_consumed = 0;
        self.last_output = None;
    }
}

impl Next<f64> for DifferentiableKalman {
    type Output = f64;

    #[inline]
    fn next(&mut self, input: f64) -> Self::Output {
        self.step(input).estimate
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn test_diff_kalman_grads_match_finite_difference() {
        let zs = [100.0, 101.5, 99.0, 102.0, 103.0];
        let q = 0.15;
        let r = 1.25;
        let eps = 1e-6;

        let mut kf = DifferentiableKalman::new(q, r).unwrap();
        let mut kf_qp = DifferentiableKalman::new(q + eps, r).unwrap();
        let mut kf_qm = DifferentiableKalman::new(q - eps, r).unwrap();
        let mut kf_rp = DifferentiableKalman::new(q, r + eps).unwrap();
        let mut kf_rm = DifferentiableKalman::new(q, r - eps).unwrap();

        let mut out = DifferentiableKalmanOutput {
            estimate: 0.0,
            gain: 0.0,
            grad_q: 0.0,
            grad_r: 0.0,
        };
        let (mut qp, mut qm, mut rp, mut rm) = (0.0, 0.0, 0.0, 0.0);
        for &z in &zs {
            out = kf.step(z);
            qp = kf_qp.next(z);
            qm = kf_qm.next(z);
            rp = kf_rp.next(z);
            rm = kf_rm.next(z);
        }

        assert_relative_eq!(out.grad_q, (qp - qm) / (2.0 * eps), epsilon = 1e-6);
        assert_relative_eq!(out.grad_r, (rp - rm) / (2.0 * eps), epsilon = 1e-6);
    }
}
