//! Differentiable Exponentially Weighted Bollinger Bands with analytical span gradients.

use crate::ml::error::MlError;
use crate::traits::Next;
use serde::{Deserialize, Serialize};

/// Output and analytical span gradients from [`DifferentiableBollinger`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DifferentiableBollingerOutput {
    pub middle: f64,
    pub upper: f64,
    pub lower: f64,
    pub bandwidth: f64,
    pub percent_b: f64,
    pub grad_middle_span: f64,
    pub grad_upper_span: f64,
    pub grad_lower_span: f64,
    pub grad_percent_b_span: f64,
}

/// Differentiable Bollinger Bands using EWMA mean $\mu_t$ and EWMA variance $\sigma_t^2$.
///
/// Tracks exact analytical gradients with respect to continuous span $\tau > 0$
/// through both $\mu_t$ and $\sigma_t^2$.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DifferentiableBollinger {
    span: f64,
    num_std: f64,
    mean: Option<f64>,
    var: f64,
    grad_mean_alpha: f64,
    grad_var_alpha: f64,
    bars_consumed: usize,
    last_output: Option<DifferentiableBollingerOutput>,
}

impl DifferentiableBollinger {
    /// Creates a new [`DifferentiableBollinger`] with continuous `span > 0` and `num_std > 0`.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidParameter`] if `span <= 0.0`, `num_std <= 0.0`, or not finite.
    pub fn new(span: f64, num_std: f64) -> Result<Self, MlError> {
        if !span.is_finite() || span <= 0.0 {
            return Err(MlError::InvalidParameter(span));
        }
        if !num_std.is_finite() || num_std <= 0.0 {
            return Err(MlError::InvalidParameter(num_std));
        }
        Ok(Self {
            span,
            num_std,
            mean: None,
            var: 0.0,
            grad_mean_alpha: 0.0,
            grad_var_alpha: 0.0,
            bars_consumed: 0,
            last_output: None,
        })
    }

    #[inline]
    pub fn span(&self) -> f64 {
        self.span
    }

    #[inline]
    pub fn num_std(&self) -> f64 {
        self.num_std
    }

    #[inline]
    pub fn alpha(&self) -> f64 {
        2.0 / (self.span + 1.0)
    }

    #[inline]
    pub fn bars_consumed(&self) -> usize {
        self.bars_consumed
    }

    #[inline]
    pub fn last_output(&self) -> Option<DifferentiableBollingerOutput> {
        self.last_output
    }

    pub fn set_span(&mut self, span: f64) -> Result<(), MlError> {
        if !span.is_finite() || span <= 0.0 {
            return Err(MlError::InvalidParameter(span));
        }
        self.span = span;
        Ok(())
    }

    /// Updates $\tau$ using an upstream gradient on `percent_b` (or `middle` if preferred).
    pub fn update_span(
        &mut self,
        learning_rate: f64,
        loss_grad_percent_b: f64,
        min_span: f64,
        max_span: f64,
    ) {
        let g = self
            .last_output
            .map_or(0.0, |o| loss_grad_percent_b * o.grad_percent_b_span);
        let lo = if min_span.is_finite() && min_span > 0.0 {
            min_span
        } else {
            1e-4
        };
        let hi = if max_span.is_finite() && max_span >= lo {
            max_span
        } else {
            lo
        };
        self.span = (self.span - learning_rate * g).clamp(lo, hi);
    }

    /// Processes one price observation and returns bands + analytical span gradients.
    pub fn step(&mut self, price: f64) -> DifferentiableBollingerOutput {
        self.bars_consumed += 1;
        let alpha = self.alpha();
        let dalpha_dspan = -2.0 / ((self.span + 1.0) * (self.span + 1.0));

        let (mean_new, var_new, dmean_da, dvar_da) = match self.mean {
            None => (price, 0.0, 0.0, 0.0),
            Some(prev_mean) => {
                let diff = price - prev_mean;
                let mean_new = alpha * price + (1.0 - alpha) * prev_mean;
                let dmean_da = diff + (1.0 - alpha) * self.grad_mean_alpha;

                // EWMA variance: var_t = (1 - alpha) * (var_{t-1} + alpha * (x_t - mu_{t-1})^2)
                // Standard RiskMetrics-style unbiased EWMA update:
                // var_t = alpha * diff^2 + (1 - alpha) * var_{t-1}
                let diff2 = diff * diff;
                let var_new = alpha * diff2 + (1.0 - alpha) * self.var;
                let ddiff2_da = -2.0 * diff * self.grad_mean_alpha;
                let dvar_da =
                    diff2 - self.var + alpha * ddiff2_da + (1.0 - alpha) * self.grad_var_alpha;
                (mean_new, var_new, dmean_da, dvar_da)
            }
        };

        self.mean = Some(mean_new);
        self.var = var_new.max(0.0);
        self.grad_mean_alpha = dmean_da;
        self.grad_var_alpha = dvar_da;

        let std_dev = self.var.sqrt();
        let dstd_da = if std_dev > 1e-12 {
            dvar_da / (2.0 * std_dev)
        } else {
            0.0
        };

        let upper = mean_new + self.num_std * std_dev;
        let lower = mean_new - self.num_std * std_dev;
        let width = upper - lower;
        let bandwidth = if mean_new.abs() > 1e-12 {
            width / mean_new
        } else {
            0.0
        };
        let percent_b = if width > 1e-12 {
            (price - lower) / width
        } else {
            0.5
        };

        let dupper_da = dmean_da + self.num_std * dstd_da;
        let dlower_da = dmean_da - self.num_std * dstd_da;
        let dwidth_da = 2.0 * self.num_std * dstd_da;
        let dpercent_b_da = if width > 1e-12 {
            (-dlower_da * width - (price - lower) * dwidth_da) / (width * width)
        } else {
            0.0
        };

        let out = DifferentiableBollingerOutput {
            middle: mean_new,
            upper,
            lower,
            bandwidth,
            percent_b,
            grad_middle_span: dmean_da * dalpha_dspan,
            grad_upper_span: dupper_da * dalpha_dspan,
            grad_lower_span: dlower_da * dalpha_dspan,
            grad_percent_b_span: dpercent_b_da * dalpha_dspan,
        };
        self.last_output = Some(out);
        out
    }

    pub fn reset(&mut self) {
        self.mean = None;
        self.var = 0.0;
        self.grad_mean_alpha = 0.0;
        self.grad_var_alpha = 0.0;
        self.bars_consumed = 0;
        self.last_output = None;
    }
}

impl Next<f64> for DifferentiableBollinger {
    type Output = f64;

    #[inline]
    fn next(&mut self, input: f64) -> Self::Output {
        self.step(input).percent_b
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;

    #[test]
    fn test_diff_bollinger_grads_match_finite_difference() {
        let prices = [100.0, 102.0, 99.5, 103.5, 105.0, 101.0];
        let span = 8.0;
        let eps = 1e-6;

        let mut bb = DifferentiableBollinger::new(span, 2.0).unwrap();
        let mut bb_p = DifferentiableBollinger::new(span + eps, 2.0).unwrap();
        let mut bb_m = DifferentiableBollinger::new(span - eps, 2.0).unwrap();

        let mut out = bb.step(prices[0]);
        let mut out_p = bb_p.step(prices[0]);
        let mut out_m = bb_m.step(prices[0]);
        for &p in &prices[1..] {
            out = bb.step(p);
            out_p = bb_p.step(p);
            out_m = bb_m.step(p);
        }

        assert_relative_eq!(
            out.grad_middle_span,
            (out_p.middle - out_m.middle) / (2.0 * eps),
            epsilon = 1e-6
        );
        assert_relative_eq!(
            out.grad_upper_span,
            (out_p.upper - out_m.upper) / (2.0 * eps),
            epsilon = 1e-6
        );
        assert_relative_eq!(
            out.grad_percent_b_span,
            (out_p.percent_b - out_m.percent_b) / (2.0 * eps),
            epsilon = 1e-6
        );
    }
}
