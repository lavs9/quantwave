//! Differentiable fuzzy membership encoders for neuro-fuzzy neural-network inputs.
//!
//! Inspired by Chapter 2.2 of *Neural Networks for Algorithmic Trading with MQL5*,
//! these encoders replace crisp threshold cliffs (e.g. `RSI > 70`, `body <= 0.1 * range`)
//! with smooth `[0, 1]` membership degrees and analytical derivatives suitable for
//! neural-network front-ends and gradient-based tuning.

use crate::ml::error::MlError;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Parametric shape defining a fuzzy membership function over $\mathbb{R} \to [0, 1]$.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub enum MembershipShape {
    /// Piecewise-linear triangle rising from `left` (0) to `peak` (1) and falling to `right` (0).
    Triangular { left: f64, peak: f64, right: f64 },
    /// Piecewise-linear trapezoid with flat plateau `[low_peak, high_peak]` equal to 1.
    Trapezoidal {
        left: f64,
        low_peak: f64,
        high_peak: f64,
        right: f64,
    },
    /// Smooth Gaussian bell $\exp(-\frac{1}{2} ((x - c) / w)^2)$ with `width > 0`.
    Gaussian { center: f64, width: f64 },
}

impl MembershipShape {
    /// Validates shape parameters and constructs a [`Self::Triangular`] membership.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidGridRange`] if parameters are non-finite or not strictly `left < peak < right`.
    pub fn triangular(left: f64, peak: f64, right: f64) -> Result<Self, MlError> {
        if !left.is_finite() || !peak.is_finite() || !right.is_finite() {
            return Err(MlError::InvalidParameter(f64::NAN));
        }
        if !(left < peak && peak < right) {
            return Err(MlError::InvalidGridRange(left, right));
        }
        Ok(Self::Triangular { left, peak, right })
    }

    /// Validates shape parameters and constructs a [`Self::Trapezoidal`] membership.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidGridRange`] if parameters are non-finite, unordered, or degenerate (`left == right`).
    pub fn trapezoidal(
        left: f64,
        low_peak: f64,
        high_peak: f64,
        right: f64,
    ) -> Result<Self, MlError> {
        if !left.is_finite()
            || !low_peak.is_finite()
            || !high_peak.is_finite()
            || !right.is_finite()
        {
            return Err(MlError::InvalidParameter(f64::NAN));
        }
        if !(left <= low_peak && low_peak <= high_peak && high_peak <= right && left < right) {
            return Err(MlError::InvalidGridRange(left, right));
        }
        Ok(Self::Trapezoidal {
            left,
            low_peak,
            high_peak,
            right,
        })
    }

    /// Validates shape parameters and constructs a [`Self::Gaussian`] membership.
    ///
    /// # Errors
    /// Returns [`MlError::InvalidParameter`] if `center` is non-finite or `width <= 0`.
    pub fn gaussian(center: f64, width: f64) -> Result<Self, MlError> {
        if !center.is_finite() {
            return Err(MlError::InvalidParameter(center));
        }
        if !width.is_finite() || width <= 0.0 {
            return Err(MlError::InvalidParameter(width));
        }
        Ok(Self::Gaussian { center, width })
    }

    /// Evaluates the membership degree in `[0, 1]`, returning `NaN` for non-finite `x`.
    #[must_use]
    #[inline]
    pub fn eval(self, x: f64) -> f64 {
        if !x.is_finite() {
            return f64::NAN;
        }
        match self {
            Self::Triangular { left, peak, right } => {
                if x <= left || x >= right {
                    0.0
                } else if x <= peak {
                    (x - left) / (peak - left)
                } else {
                    (right - x) / (right - peak)
                }
            }
            Self::Trapezoidal {
                left,
                low_peak,
                high_peak,
                right,
            } => {
                if x >= low_peak && x <= high_peak {
                    1.0
                } else if x < left || x > right {
                    0.0
                } else if x < low_peak {
                    let span = low_peak - left;
                    if span.total_cmp(&0.0) == Ordering::Equal {
                        0.0
                    } else {
                        (x - left) / span
                    }
                } else {
                    let span = right - high_peak;
                    if span.total_cmp(&0.0) == Ordering::Equal {
                        0.0
                    } else {
                        (right - x) / span
                    }
                }
            }
            Self::Gaussian { center, width } => {
                let z = (x - center) / width;
                (-0.5 * z * z).exp()
            }
        }
    }

    /// Analytical derivative $\partial \mu / \partial x$ (subgradient `0.0` at flat peaks and corners).
    #[must_use]
    #[inline]
    pub fn derivative(self, x: f64) -> f64 {
        if !x.is_finite() {
            return f64::NAN;
        }
        match self {
            Self::Triangular { left, peak, right } => {
                if x <= left || x >= right || x.total_cmp(&peak) == Ordering::Equal {
                    0.0
                } else if x < peak {
                    1.0 / (peak - left)
                } else {
                    -1.0 / (right - peak)
                }
            }
            Self::Trapezoidal {
                left,
                low_peak,
                high_peak,
                right,
            } => {
                if x <= left || x >= right || (x >= low_peak && x <= high_peak) {
                    0.0
                } else if x < low_peak {
                    let span = low_peak - left;
                    if span.total_cmp(&0.0) == Ordering::Equal {
                        0.0
                    } else {
                        1.0 / span
                    }
                } else {
                    let span = right - high_peak;
                    if span.total_cmp(&0.0) == Ordering::Equal {
                        0.0
                    } else {
                        -1.0 / span
                    }
                }
            }
            Self::Gaussian { center, width } => {
                let z = (x - center) / width;
                let mu = (-0.5 * z * z).exp();
                -mu * z / width
            }
        }
    }
}

/// Named linguistic term pairing a label with a [`MembershipShape`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FuzzyTerm {
    name: String,
    shape: MembershipShape,
}

impl FuzzyTerm {
    /// Creates a new named [`FuzzyTerm`].
    pub fn new(name: impl Into<String>, shape: MembershipShape) -> Self {
        Self {
            name: name.into(),
            shape,
        }
    }

    /// Linguistic term label (e.g. `"oversold"`).
    #[must_use]
    #[inline]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Underlying membership function shape.
    #[must_use]
    #[inline]
    pub fn shape(&self) -> MembershipShape {
        self.shape
    }

    /// Membership degree for input `x`.
    #[must_use]
    #[inline]
    pub fn membership(&self, x: f64) -> f64 {
        self.shape.eval(x)
    }

    /// Analytical derivative $\partial \mu / \partial x$ for input `x`.
    #[must_use]
    #[inline]
    pub fn derivative(&self, x: f64) -> f64 {
        self.shape.derivative(x)
    }
}

/// Multi-term fuzzy encoder mapping a scalar indicator into a smooth `[0, 1]^K` vector.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FuzzyEncoder {
    terms: Vec<FuzzyTerm>,
}

impl FuzzyEncoder {
    /// Creates a [`FuzzyEncoder`] from a non-empty list of linguistic terms.
    ///
    /// # Errors
    /// Returns [`MlError::InsufficientData`] if `terms` is empty.
    pub fn new(terms: Vec<FuzzyTerm>) -> Result<Self, MlError> {
        if terms.is_empty() {
            return Err(MlError::InsufficientData);
        }
        Ok(Self { terms })
    }

    /// Preset encoder for RSI (`[0, 100]`): `oversold`, `neutral`, `overbought`.
    #[must_use]
    pub fn rsi() -> Self {
        Self {
            terms: vec![
                FuzzyTerm::new(
                    "oversold",
                    MembershipShape::Trapezoidal {
                        left: 0.0,
                        low_peak: 0.0,
                        high_peak: 25.0,
                        right: 45.0,
                    },
                ),
                FuzzyTerm::new(
                    "neutral",
                    MembershipShape::Triangular {
                        left: 25.0,
                        peak: 50.0,
                        right: 75.0,
                    },
                ),
                FuzzyTerm::new(
                    "overbought",
                    MembershipShape::Trapezoidal {
                        left: 55.0,
                        low_peak: 75.0,
                        high_peak: 100.0,
                        right: 100.0,
                    },
                ),
            ],
        }
    }

    /// Preset encoder for candle body-to-range ratio (`[0, 1]`): `doji`, `average`, `marubozu`.
    #[must_use]
    pub fn candle_body_ratio() -> Self {
        Self {
            terms: vec![
                FuzzyTerm::new(
                    "doji",
                    MembershipShape::Trapezoidal {
                        left: 0.0,
                        low_peak: 0.0,
                        high_peak: 0.1,
                        right: 0.3,
                    },
                ),
                FuzzyTerm::new(
                    "average",
                    MembershipShape::Triangular {
                        left: 0.1,
                        peak: 0.45,
                        right: 0.8,
                    },
                ),
                FuzzyTerm::new(
                    "marubozu",
                    MembershipShape::Trapezoidal {
                        left: 0.6,
                        low_peak: 0.85,
                        high_peak: 1.0,
                        right: 1.0,
                    },
                ),
            ],
        }
    }

    /// Preset encoder for ADX trend strength (`[0, 100]`): `weak`, `moderate`, `strong`.
    #[must_use]
    pub fn adx() -> Self {
        Self {
            terms: vec![
                FuzzyTerm::new(
                    "weak",
                    MembershipShape::Trapezoidal {
                        left: 0.0,
                        low_peak: 0.0,
                        high_peak: 15.0,
                        right: 25.0,
                    },
                ),
                FuzzyTerm::new(
                    "moderate",
                    MembershipShape::Triangular {
                        left: 15.0,
                        peak: 28.0,
                        right: 45.0,
                    },
                ),
                FuzzyTerm::new(
                    "strong",
                    MembershipShape::Trapezoidal {
                        left: 30.0,
                        low_peak: 50.0,
                        high_peak: 100.0,
                        right: 100.0,
                    },
                ),
            ],
        }
    }

    /// Preset encoder for Hurst exponent (`[0, 1]`): `mean_reverting`, `random_walk`, `trending`.
    #[must_use]
    pub fn hurst() -> Self {
        Self {
            terms: vec![
                FuzzyTerm::new(
                    "mean_reverting",
                    MembershipShape::Trapezoidal {
                        left: 0.0,
                        low_peak: 0.0,
                        high_peak: 0.35,
                        right: 0.5,
                    },
                ),
                FuzzyTerm::new(
                    "random_walk",
                    MembershipShape::Gaussian {
                        center: 0.5,
                        width: 0.08,
                    },
                ),
                FuzzyTerm::new(
                    "trending",
                    MembershipShape::Trapezoidal {
                        left: 0.5,
                        low_peak: 0.65,
                        high_peak: 1.0,
                        right: 1.0,
                    },
                ),
            ],
        }
    }

    /// Linguistic terms in output order.
    #[must_use]
    #[inline]
    pub fn terms(&self) -> &[FuzzyTerm] {
        &self.terms
    }

    /// Output vector width (number of linguistic terms).
    #[must_use]
    #[inline]
    pub fn len(&self) -> usize {
        self.terms.len()
    }

    /// Whether the encoder holds no terms.
    #[must_use]
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Term names in output order.
    #[must_use]
    pub fn term_names(&self) -> Vec<&str> {
        self.terms.iter().map(FuzzyTerm::name).collect()
    }

    /// Writes membership degrees for `x` into caller-owned `out`.
    pub fn encode_into(&self, x: f64, out: &mut Vec<f64>) {
        out.clear();
        out.reserve(self.terms.len());
        for term in &self.terms {
            out.push(term.membership(x));
        }
    }

    /// Evaluates all term memberships for `x`.
    #[must_use]
    pub fn encode(&self, x: f64) -> Vec<f64> {
        let mut out = Vec::with_capacity(self.terms.len());
        self.encode_into(x, &mut out);
        out
    }

    /// Evaluates analytical derivatives $\partial \mu_k / \partial x$ for all terms.
    #[must_use]
    pub fn derivatives(&self, x: f64) -> Vec<f64> {
        self.terms.iter().map(|t| t.derivative(x)).collect()
    }

    /// Encodes a whole series into a flat row-major `values.len() * terms.len()` buffer.
    #[must_use]
    pub fn encode_batch(&self, values: &[f64]) -> Vec<f64> {
        let mut out = Vec::with_capacity(values.len() * self.terms.len());
        for &v in values {
            for term in &self.terms {
                out.push(term.membership(v));
            }
        }
        out
    }

    /// Serializes encoder configuration to JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if serialization fails.
    pub fn to_json(&self) -> Result<String, MlError> {
        serde_json::to_string(self).map_err(|e| MlError::Serialization(e.to_string()))
    }

    /// Restores encoder configuration from JSON.
    ///
    /// # Errors
    /// Returns [`MlError::Serialization`] if JSON parsing fails.
    pub fn from_json(json: &str) -> Result<Self, MlError> {
        serde_json::from_str(json).map_err(|e| MlError::Serialization(e.to_string()))
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<MembershipShape>();
    assert_send_sync::<FuzzyTerm>();
    assert_send_sync::<FuzzyEncoder>();
};

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;
    use proptest::prelude::*;

    #[test]
    fn shape_validation_rejects_degenerate_inputs() {
        assert!(MembershipShape::triangular(1.0, 1.0, 2.0).is_err());
        assert!(MembershipShape::trapezoidal(2.0, 2.0, 2.0, 2.0).is_err());
        assert!(MembershipShape::gaussian(0.0, 0.0).is_err());
        assert!(FuzzyEncoder::new(vec![]).is_err());
    }

    #[test]
    fn preset_encoders_have_expected_semantics() {
        let rsi = FuzzyEncoder::rsi();
        assert_eq!(rsi.encode(10.0), vec![1.0, 0.0, 0.0]);
        assert_eq!(rsi.encode(50.0), vec![0.0, 1.0, 0.0]);
        assert_eq!(rsi.encode(90.0), vec![0.0, 0.0, 1.0]);

        let body = FuzzyEncoder::candle_body_ratio();
        assert_relative_eq!(body.encode(0.05)[0], 1.0, epsilon = 1e-12);
        assert_relative_eq!(body.encode(0.95)[2], 1.0, epsilon = 1e-12);

        let hurst = FuzzyEncoder::hurst();
        assert_relative_eq!(hurst.encode(0.5)[1], 1.0, epsilon = 1e-12);
    }

    proptest! {
        #[test]
        fn gaussian_derivative_matches_finite_difference(
            center in -20.0f64..20.0,
            width in 0.2f64..10.0,
            x in -30.0f64..30.0,
        ) {
            let s = MembershipShape::gaussian(center, width).expect("valid");
            let val = s.eval(x);
            prop_assert!((0.0..=1.0).contains(&val));
            let eps = 1e-6;
            let fd = (s.eval(x + eps) - s.eval(x - eps)) / (2.0 * eps);
            assert_relative_eq!(s.derivative(x), fd, epsilon = 1e-7, max_relative = 1e-6);
        }

        #[test]
        fn all_presets_stay_bounded_in_unit_interval(x in -10.0f64..110.0) {
            for enc in [
                FuzzyEncoder::rsi(),
                FuzzyEncoder::candle_body_ratio(),
                FuzzyEncoder::adx(),
                FuzzyEncoder::hurst(),
            ] {
                for m in enc.encode(x) {
                    prop_assert!((0.0..=1.0).contains(&m));
                }
            }
        }
    }
}
