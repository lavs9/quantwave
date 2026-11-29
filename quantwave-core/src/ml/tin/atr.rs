//! Differentiable Average True Range (ATR) with analytical span gradients.

use crate::ml::error::MlError;
use crate::ml::tin::smoothing::DifferentiableEma;
use crate::traits::Next;
use serde::{Deserialize, Serialize};

/// Continuous differentiable ATR parameterized by smoothing span $\tau > 0$.
///
/// Computes True Range $\text{TR}_t = \max(H_t - L_t, |H_t - C_{t-1}|, |L_t - C_{t-1}|)$
/// and applies [`DifferentiableEma`] smoothing, exposing exact $\frac{\partial \text{ATR}_t}{\partial \tau}$.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DifferentiableAtr {
    ema: DifferentiableEma,
    prev_close: Option<f64>,
}

impl DifferentiableAtr {
    /// Creates a new [`DifferentiableAtr`] with continuous span $\tau > 0$.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidParameter`] if `span <= 0.0` or not finite.
    pub fn new(span: f64) -> Result<Self, MlError> {
        Ok(Self {
            ema: DifferentiableEma::new(span)?,
            prev_close: None,
        })
    }

    #[inline]
    pub fn span(&self) -> f64 {
        self.ema.span()
    }

    #[inline]
    pub fn alpha(&self) -> f64 {
        self.ema.alpha()
    }

    #[inline]
    pub fn grad_span(&self) -> f64 {
        self.ema.grad_span()
    }

    #[inline]
    pub fn bars_consumed(&self) -> usize {
        self.ema.bars_consumed()
    }

    /// Sets the continuous span $\tau$ without clearing state.
    pub fn set_span(&mut self, span: f64) -> Result<(), MlError> {
        self.ema.set_span(span)
    }

    /// Updates $\tau$ along the negative gradient of a downstream loss.
    pub fn update_span(
        &mut self,
        learning_rate: f64,
        loss_gradient: f64,
        min_span: f64,
        max_span: f64,
    ) {
        self.ema
            .update_span(learning_rate, loss_gradient, min_span, max_span);
    }

    /// Advances one OHLC bar and returns `(atr, grad_span)`.
    pub fn step(&mut self, high: f64, low: f64, close: f64) -> (f64, f64) {
        let tr = match self.prev_close {
            Some(pc) => (high - low).max((high - pc).abs()).max((low - pc).abs()),
            None => high - low,
        };
        self.prev_close = Some(close);
        let atr = self.ema.next(tr);
        (atr, self.ema.grad_span())
    }

    /// Resets internal state while keeping `span`.
    pub fn reset(&mut self) {
        self.ema.reset();
        self.prev_close = None;
    }
}

impl Next<(f64, f64, f64)> for DifferentiableAtr {
    type Output = f64;

    #[inline]
    fn next(&mut self, (high, low, close): (f64, f64, f64)) -> Self::Output {
        self.step(high, low, close).0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn test_diff_atr_grad_matches_finite_difference() {
        let bars = [
            (102.0, 99.0, 101.0),
            (104.0, 100.0, 103.5),
            (105.0, 101.0, 102.0),
            (103.0, 98.0, 99.0),
        ];
        let span = 6.0;
        let eps = 1e-6;

        let mut atr = DifferentiableAtr::new(span).unwrap();
        let mut atr_p = DifferentiableAtr::new(span + eps).unwrap();
        let mut atr_m = DifferentiableAtr::new(span - eps).unwrap();

        let mut grad = 0.0;
        let mut yp = 0.0;
        let mut ym = 0.0;
        for &(h, l, c) in &bars {
            grad = atr.step(h, l, c).1;
            yp = atr_p.next((h, l, c));
            ym = atr_m.next((h, l, c));
        }
        let fd = (yp - ym) / (2.0 * eps);
        assert_relative_eq!(grad, fd, epsilon = 1e-6);
    }
}
