//! Machine Learning, Neural Indicators, and Learnable Architectures.
//!
//! This module provides:
//! - **KAN (Kolmogorov-Arnold Networks)**: Spline-parameterized non-linear indicator synthesis
//!   and symbolic mathematical rule extraction ([`kan`]).
//! - **TIN (Technical Indicator Networks)**: Differentiable, learnable technical indicators
//!   with analytical parameter gradients ([`tin`]).
//! - **B-Spline Utilities**: Cox-de Boor B-spline basis evaluation ([`bspline`]).
//! - **Causal Normalizers**: Zero-lookahead scalers and `RevIN` with explicit freeze/eval mode ([`normalizers`]).
//! - **Windowing & Encodings**: Causal 3D/4D tensor builders and cyclical/phase positional encodings ([`windowing`], [`multi_asset`]).
//! - **Fuzzy Encoders**: Smooth differentiable `[0, 1]` membership encodings ([`fuzzy`]).
//! - **Drift & Regime Gating**: MoE probability routing and `PELT`-backed residual drift triggers ([`drift`]).

pub mod bspline;
pub mod drift;
pub mod error;
pub mod fuzzy;
pub mod kan;
pub mod multi_asset;
pub mod normalizers;
pub mod online;
pub mod tin;
pub mod windowing;

pub use bspline::BSplineBasis;
pub use drift::{
    DriftEvent, DriftMonitor, DriftReason, DriftStatus, normalize_regime_probs,
    route_regime_experts,
};
pub use error::MlError;
pub use fuzzy::{FuzzyEncoder, FuzzyTerm, MembershipShape};
pub use kan::{
    KanIndicator, KanLayer, KanNetwork, KanTrainerConfig, KanTrainingHistory, SymbolicTerm,
    extract_feature_importance, extract_symbolic_formula, partial_fit_kan_step, train_kan_network,
};
pub use multi_asset::{MultiAssetTensor, VolumeBar, build_multi_asset_tensor, build_volume_bars};
pub use normalizers::{
    DEFAULT_NORM_EPS, DEFAULT_REVIN_EPS, ExpandingScaler, MAD_GAUSSIAN_SCALE, NormStats,
    NormalizerMode, RevIn, RollingRobustMad, RollingZScore,
};
pub use online::OnlineRidge;
pub use tin::{
    DifferentiableAtr, DifferentiableBollinger, DifferentiableBollingerOutput, DifferentiableEma,
    DifferentiableKalman, DifferentiableKalmanOutput, DifferentiableMacd, DifferentiableMacdOutput,
    DifferentiableRsi, DifferentiableRsiOutput,
};
pub use windowing::{
    DAYS_PER_WEEK, MINUTES_PER_DAY, StreamingWindowBuffer, TensorLayout, WindowedTensor,
    WindowedTensorBuilder, cyclical_encode, cyclical_session_encoding, phase_encoding,
    sinusoidal_position_encoding,
};
