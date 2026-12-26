//! PyO3 bindings for Kolmogorov-Arnold Networks (KAN) and Technical Indicator Networks (TIN).
//!
//! Provides fast, pure-Rust implementations of learnable indicator architectures
//! and differentiable indicators with analytical recurrence gradients.

use pyo3::exceptions::{PyRuntimeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use quantwave_core::ml::{
    DEFAULT_NORM_EPS, DEFAULT_REVIN_EPS, DifferentiableAtr, DifferentiableBollinger,
    DifferentiableEma, DifferentiableKalman, DifferentiableMacd, DifferentiableRsi, DriftMonitor,
    DriftReason, DriftStatus, ExpandingScaler, FuzzyEncoder, FuzzyTerm, KanIndicator, KanLayer,
    KanNetwork, KanTrainerConfig, MAD_GAUSSIAN_SCALE, MembershipShape, MlError, NormStats,
    NormalizerMode, OnlineRidge, RevIn, RollingRobustMad, RollingZScore, StreamingWindowBuffer,
    TensorLayout, WindowedTensorBuilder, build_multi_asset_tensor, build_volume_bars,
    cyclical_encode, cyclical_session_encoding, normalize_regime_probs, partial_fit_kan_step,
    phase_encoding, route_regime_experts, sinusoidal_position_encoding, train_kan_network,
};
use quantwave_core::traits::Next;

fn ml_err_to_py(err: MlError) -> PyErr {
    match err {
        MlError::DimensionMismatch { expected, got } => PyValueError::new_err(format!(
            "Dimension mismatch: expected {expected}, got {got}"
        )),
        MlError::InvalidParameter(val) => {
            PyValueError::new_err(format!("Invalid parameter value: {val}"))
        }
        MlError::InvalidWindow { name, min, got } => {
            PyValueError::new_err(format!("Window {name} must be >= {min}, got {got}"))
        }
        MlError::InvalidGridRange(min, max) => PyValueError::new_err(format!(
            "Invalid grid range: [{min}, {max}] (min must be < max)"
        )),
        MlError::EmptyNetwork => {
            PyValueError::new_err("KAN network cannot be empty (at least 1 layer required)")
        }
        MlError::InvalidGridIntervals(n) => {
            PyValueError::new_err(format!("Grid intervals must be >= 1, got {n}"))
        }
        MlError::InvalidSplineDegree(deg) => {
            PyValueError::new_err(format!("Spline degree must be <= 10, got {deg}"))
        }
        MlError::CoefficientMismatch { expected, got } => PyValueError::new_err(format!(
            "Coefficient count mismatch: expected {expected}, got {got}"
        )),
        MlError::InsufficientData => {
            PyValueError::new_err("Empty input series or insufficient data")
        }
        MlError::Serialization(msg) => PyRuntimeError::new_err(msg),
    }
}

/// A deep Kolmogorov-Arnold Network (KAN) composed of sequential B-spline layers.
#[pyclass(name = "KanNetwork", module = "quantwave.ml")]
#[derive(Clone)]
pub struct PyKanNetwork {
    pub(crate) inner: KanNetwork,
}

#[pymethods]
impl PyKanNetwork {
    /// Creates a new `KanNetwork` from a list of layer dimensions.
    ///
    /// # Arguments
    /// * `layers` - Sequence of dimensions, e.g. `[4, 8, 1]` for 4 inputs, 8 hidden, 1 output.
    /// * `grid_size` - Number of B-spline intervals per edge (default: 5).
    /// * `spline_order` - Polynomial degree $k$ of B-splines (default: 3).
    /// * `x_min` - Minimum domain bound for the spline grid (default: -1.0).
    /// * `x_max` - Maximum domain bound for the spline grid (default: 1.0).
    #[new]
    #[pyo3(signature = (layers, grid_size=5, spline_order=3, x_min=-1.0, x_max=1.0, seed=None))]
    pub fn new(
        layers: Vec<usize>,
        grid_size: usize,
        spline_order: usize,
        x_min: f64,
        x_max: f64,
        seed: Option<u64>,
    ) -> PyResult<Self> {
        if layers.len() < 2 {
            return Err(PyValueError::new_err(
                "layers must have at least 2 dimensions [in_features, ..., out_features]",
            ));
        }

        let mut kan_layers = Vec::with_capacity(layers.len() - 1);
        for i in 0..layers.len() - 1 {
            let in_dim = layers[i];
            let out_dim = layers[i + 1];
            let layer = match seed {
                Some(s) => KanLayer::new_with_seed(
                    in_dim,
                    out_dim,
                    grid_size,
                    spline_order,
                    x_min,
                    x_max,
                    s.wrapping_add(i as u64),
                ),
                None => KanLayer::new(in_dim, out_dim, grid_size, spline_order, x_min, x_max),
            }
            .map_err(ml_err_to_py)?;
            kan_layers.push(layer);
        }

        let network = KanNetwork::new(kan_layers).map_err(ml_err_to_py)?;
        Ok(Self { inner: network })
    }

    /// Evaluates the network forward pass for a single input vector.
    pub fn forward(&self, inputs: Vec<f64>) -> PyResult<Vec<f64>> {
        self.inner.forward(&inputs).map_err(ml_err_to_py)
    }

    /// Evaluates the network forward pass for a 2D batch of samples.
    pub fn forward_batch(&self, inputs: Vec<Vec<f64>>) -> PyResult<Vec<Vec<f64>>> {
        let mut results = Vec::with_capacity(inputs.len());
        for row in inputs {
            let out = self.inner.forward(&row).map_err(ml_err_to_py)?;
            results.push(out);
        }
        Ok(results)
    }

    /// Returns the number of input features expected by the first layer.
    pub fn in_features(&self) -> usize {
        self.inner.in_features()
    }

    /// Returns the number of output features produced by the final layer.
    pub fn out_features(&self) -> usize {
        self.inner.out_features()
    }

    /// Returns the total number of layers in the network.
    pub fn num_layers(&self) -> usize {
        self.inner.num_layers()
    }

    /// Extracts an interpretable symbolic mathematical formula from the network.
    #[pyo3(signature = (feature_names=None))]
    pub fn extract_symbolic_formula(&self, feature_names: Option<Vec<String>>) -> PyResult<String> {
        let default_names: Vec<String>;
        let names_ref: Vec<&str> = match &feature_names {
            Some(names) => names.iter().map(|s| s.as_str()).collect(),
            None => {
                default_names = (0..self.inner.in_features())
                    .map(|i| format!("x{i}"))
                    .collect();
                default_names.iter().map(|s| s.as_str()).collect()
            }
        };

        quantwave_core::ml::extract_symbolic_formula(&self.inner, &names_ref).map_err(ml_err_to_py)
    }

    /// Extracts ranked feature importance terms with L1 norms and relative scores.
    #[pyo3(signature = (feature_names=None))]
    pub fn extract_feature_importance<'py>(
        &self,
        py: Python<'py>,
        feature_names: Option<Vec<String>>,
    ) -> PyResult<Vec<Bound<'py, PyDict>>> {
        let default_names: Vec<String>;
        let names_ref: Vec<&str> = match &feature_names {
            Some(names) => names.iter().map(|s| s.as_str()).collect(),
            None => {
                default_names = (0..self.inner.in_features())
                    .map(|i| format!("x{i}"))
                    .collect();
                default_names.iter().map(|s| s.as_str()).collect()
            }
        };

        let terms = quantwave_core::ml::extract_feature_importance(&self.inner, &names_ref)
            .map_err(ml_err_to_py)?;
        let mut result = Vec::with_capacity(terms.len());
        for t in terms {
            let dict = PyDict::new(py);
            dict.set_item("feature_index", t.feature_index)?;
            dict.set_item("feature_name", t.feature_name)?;
            dict.set_item("l1_norm", t.l1_norm)?;
            dict.set_item("relative_importance", t.relative_importance)?;
            result.push(dict);
        }
        Ok(result)
    }

    /// Trains the network in pure Rust using Adam + L1/L2 regularization.
    ///
    /// Returns a dict with `losses`, `val_losses`, `final_loss`, and `epochs_run`.
    #[allow(clippy::too_many_arguments)]
    #[pyo3(signature = (
        inputs, targets, epochs=200, lr=None, learning_rate=0.01,
        l1_lambda=1e-4, l2=0.0, seed=None, val_split=None
    ))]
    pub fn fit<'py>(
        &mut self,
        py: Python<'py>,
        inputs: Vec<Vec<f64>>,
        targets: Vec<Vec<f64>>,
        epochs: usize,
        lr: Option<f64>,
        learning_rate: f64,
        l1_lambda: f64,
        l2: f64,
        seed: Option<u64>,
        val_split: Option<f64>,
    ) -> PyResult<Bound<'py, PyDict>> {
        let cfg = KanTrainerConfig {
            epochs,
            learning_rate: lr.unwrap_or(learning_rate),
            l1_lambda,
            l2_lambda: l2,
            seed,
            val_split,
            ..Default::default()
        };
        let hist = py
            .allow_threads(|| train_kan_network(&mut self.inner, &inputs, &targets, &cfg))
            .map_err(ml_err_to_py)?;
        let dict = PyDict::new(py);
        dict.set_item("losses", hist.losses)?;
        dict.set_item("val_losses", hist.val_losses)?;
        dict.set_item("final_loss", hist.final_loss)?;
        dict.set_item("epochs_run", hist.epochs_run)?;
        Ok(dict)
    }

    /// Performs a single online SGD update step for streaming adaptation.
    #[pyo3(signature = (input, target, learning_rate=0.01, l1_lambda=0.0))]
    pub fn partial_fit(
        &mut self,
        input: Vec<f64>,
        target: Vec<f64>,
        learning_rate: f64,
        l1_lambda: f64,
    ) -> PyResult<f64> {
        partial_fit_kan_step(&mut self.inner, &input, &target, learning_rate, l1_lambda)
            .map_err(ml_err_to_py)
    }

    /// Serializes the network topology and weights to a JSON string.
    pub fn to_json(&self) -> PyResult<String> {
        serde_json::to_string(&self.inner)
            .map_err(|e| PyRuntimeError::new_err(format!("Serialization error: {e}")))
    }

    /// Deserializes a network topology and weights from a JSON string.
    #[staticmethod]
    pub fn from_json(json_str: &str) -> PyResult<Self> {
        let inner: KanNetwork = serde_json::from_str(json_str)
            .map_err(|e| PyValueError::new_err(format!("Deserialization error: {e}")))?;
        Ok(Self { inner })
    }

    fn __repr__(&self) -> String {
        format!(
            "KanNetwork(in_features={}, out_features={}, num_layers={})",
            self.inner.in_features(),
            self.inner.out_features(),
            self.inner.num_layers()
        )
    }
}

/// A streaming technical indicator backed by a scalar-output [`KanNetwork`].
#[pyclass(name = "KanIndicator", module = "quantwave.ml")]
pub struct PyKanIndicator {
    inner: KanIndicator,
}

#[pymethods]
impl PyKanIndicator {
    /// Creates a new `KanIndicator` wrapping a `KanNetwork` (must have out_features == 1).
    #[new]
    pub fn new(network: &PyKanNetwork) -> PyResult<Self> {
        let indicator = KanIndicator::new(network.inner.clone()).map_err(ml_err_to_py)?;
        Ok(Self { inner: indicator })
    }

    /// Evaluates the next indicator tick for a scalar input or feature vector.
    pub fn next(&mut self, input: &Bound<'_, PyAny>) -> PyResult<f64> {
        if let Ok(val) = input.extract::<f64>() {
            let slice = [val];
            return self.inner.try_next(&slice).map_err(ml_err_to_py);
        }
        if let Ok(vec) = input.extract::<Vec<f64>>() {
            return self.inner.try_next(&vec).map_err(ml_err_to_py);
        }
        Err(PyValueError::new_err(
            "Input to KanIndicator.next must be float or Sequence[float]",
        ))
    }

    /// Alias for `.next(input)`.
    pub fn update(&mut self, input: &Bound<'_, PyAny>) -> PyResult<f64> {
        self.next(input)
    }

    /// Number of expected input features.
    pub fn in_features(&self) -> usize {
        self.inner.in_features()
    }

    /// Resets internal scratchpad states.
    pub fn reset(&mut self) {
        // KanIndicator scratch buffers are ping-pong scratchpads re-zeroed during forward
    }

    /// Returns a copy of the underlying `KanNetwork`.
    pub fn network(&self) -> PyKanNetwork {
        PyKanNetwork {
            inner: self.inner.network().clone(),
        }
    }

    /// Evaluates a 2D batch of samples sequentially.
    pub fn batch(&mut self, inputs: Vec<Vec<f64>>) -> PyResult<Vec<f64>> {
        let mut out = Vec::with_capacity(inputs.len());
        for row in inputs {
            let val = self.inner.try_next(&row).map_err(ml_err_to_py)?;
            out.push(val);
        }
        Ok(out)
    }

    fn __repr__(&self) -> String {
        format!(
            "KanIndicator(in_features={})",
            self.inner.network().in_features()
        )
    }
}

/// Continuous differentiable Exponential Moving Average with analytical parameter gradients.
#[pyclass(name = "DifferentiableEma", module = "quantwave.ml")]
pub struct PyDifferentiableEma {
    inner: DifferentiableEma,
}

#[pymethods]
impl PyDifferentiableEma {
    /// Creates a new `DifferentiableEma` with continuous span $\tau > 0$ (default: 10.0).
    #[new]
    #[pyo3(signature = (span=10.0))]
    pub fn new(span: f64) -> PyResult<Self> {
        let inner = DifferentiableEma::new(span).map_err(ml_err_to_py)?;
        Ok(Self { inner })
    }

    /// Steps the EMA by one bar, returning `(smoothed_value, grad_span)`.
    pub fn step(&mut self, input: f64) -> (f64, f64) {
        let val = self.inner.next(input);
        let grad = self.inner.grad_span();
        (val, grad)
    }

    /// Evaluates the next bar and returns only the smoothed value.
    pub fn next(&mut self, input: f64) -> f64 {
        self.inner.next(input)
    }

    /// Current continuous span $\tau$.
    #[getter]
    pub fn span(&self) -> f64 {
        self.inner.span()
    }

    /// Sets the continuous span $\tau$.
    #[setter]
    pub fn set_span(&mut self, span: f64) -> PyResult<()> {
        self.inner.set_span(span).map_err(ml_err_to_py)
    }

    /// Current smoothing factor $\alpha = \frac{2}{\tau + 1}$.
    #[getter]
    pub fn alpha(&self) -> f64 {
        self.inner.alpha()
    }

    /// Current analytical gradient $\frac{\partial y_t}{\partial \tau}$ with respect to span.
    #[getter]
    pub fn grad_span(&self) -> f64 {
        self.inner.grad_span()
    }

    /// Current analytical gradient $\frac{\partial y_t}{\partial \alpha}$ with respect to alpha.
    #[getter]
    pub fn grad_alpha(&self) -> f64 {
        self.inner.grad_alpha()
    }

    /// Number of bars consumed since initialization or last reset.
    #[getter]
    pub fn bars_consumed(&self) -> usize {
        self.inner.bars_consumed()
    }

    /// Updates span $\tau$ along the negative gradient of a downstream loss via online SGD.
    #[pyo3(signature = (learning_rate, loss_gradient, min_span=1.0, max_span=100.0))]
    pub fn update_span(
        &mut self,
        learning_rate: f64,
        loss_gradient: f64,
        min_span: f64,
        max_span: f64,
    ) -> f64 {
        self.inner
            .update_span(learning_rate, loss_gradient, min_span, max_span);
        self.inner.span()
    }

    /// Resets internal accumulator states, clearing history while preserving span.
    pub fn reset(&mut self) {
        self.inner.reset();
    }

    /// Evaluates a 1D sequence of prices in batch, returning `(smoothed_values, grad_spans)`.
    pub fn batch(&mut self, inputs: Vec<f64>) -> (Vec<f64>, Vec<f64>) {
        let n = inputs.len();
        let mut values = Vec::with_capacity(n);
        let mut grads = Vec::with_capacity(n);
        for x in inputs {
            let val = self.inner.next(x);
            values.push(val);
            grads.push(self.inner.grad_span());
        }
        (values, grads)
    }

    fn __repr__(&self) -> String {
        format!(
            "DifferentiableEma(span={:.4}, alpha={:.4}, bars={})",
            self.inner.span(),
            self.inner.alpha(),
            self.inner.bars_consumed()
        )
    }
}

/// Continuous differentiable Relative Strength Index with analytical parameter gradients.
#[pyclass(name = "DifferentiableRsi", module = "quantwave.ml")]
pub struct PyDifferentiableRsi {
    inner: DifferentiableRsi,
}

#[pymethods]
impl PyDifferentiableRsi {
    /// Creates a new `DifferentiableRsi` with continuous span $\tau > 0$ and thresholds.
    #[new]
    #[pyo3(signature = (span=14.0, overbought=70.0, oversold=30.0, steepness=0.1))]
    pub fn new(span: f64, overbought: f64, oversold: f64, steepness: f64) -> PyResult<Self> {
        let mut inner = DifferentiableRsi::new(span, overbought, oversold).map_err(ml_err_to_py)?;
        inner.set_steepness(steepness).map_err(ml_err_to_py)?;
        Ok(Self { inner })
    }

    /// Steps the RSI by one price bar, returning `(rsi, signal, grad_span)`.
    pub fn step(&mut self, price: f64) -> (f64, f64, f64) {
        let out = self.inner.next(price);
        (out.rsi, out.signal, out.grad_span)
    }

    /// Evaluates the next bar and returns only the RSI value.
    pub fn next(&mut self, price: f64) -> f64 {
        self.inner.next(price).rsi
    }

    /// Current continuous span $\tau$.
    #[getter]
    pub fn span(&self) -> f64 {
        self.inner.span()
    }

    /// Sets the continuous span $\tau$.
    #[setter]
    pub fn set_span(&mut self, span: f64) -> PyResult<()> {
        self.inner.set_span(span).map_err(ml_err_to_py)
    }

    /// Upper overbought threshold $\theta_{\text{ob}}$.
    #[getter]
    pub fn overbought(&self) -> f64 {
        self.inner.overbought()
    }

    /// Lower oversold threshold $\theta_{\text{os}}$.
    #[getter]
    pub fn oversold(&self) -> f64 {
        self.inner.oversold()
    }

    /// Sigmoid steepness parameter $\beta > 0$.
    #[getter]
    pub fn steepness(&self) -> f64 {
        self.inner.steepness()
    }

    /// Sets the sigmoid steepness parameter $\beta$.
    #[setter]
    pub fn set_steepness(&mut self, steepness: f64) -> PyResult<()> {
        self.inner.set_steepness(steepness).map_err(ml_err_to_py)
    }

    /// Current analytical gradient $\frac{\partial \text{RSI}}{\partial \tau}$ with respect to span.
    #[getter]
    pub fn grad_span(&self) -> f64 {
        self.inner.grad_span()
    }

    /// Most recent continuous trading signal $\in [-1.0, 1.0]$.
    #[getter]
    pub fn signal(&self) -> f64 {
        self.inner.last_output().map(|o| o.signal).unwrap_or(0.0)
    }

    /// Number of bars consumed since initialization or last reset.
    #[getter]
    pub fn bars_consumed(&self) -> usize {
        self.inner.bars_consumed()
    }

    /// Updates span $\tau$ along the negative gradient of a downstream loss via online SGD.
    #[pyo3(signature = (learning_rate, loss_gradient, min_span=2.0, max_span=100.0))]
    pub fn update_span(
        &mut self,
        learning_rate: f64,
        loss_gradient: f64,
        min_span: f64,
        max_span: f64,
    ) -> f64 {
        self.inner
            .update_span(learning_rate, loss_gradient, min_span, max_span);
        self.inner.span()
    }

    /// Resets internal smoothers, prices, and bar counters.
    pub fn reset(&mut self) {
        self.inner.reset();
    }

    /// Evaluates a 1D sequence of prices in batch, returning `(rsi_values, signal_values, grad_spans)`.
    pub fn batch(&mut self, prices: Vec<f64>) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let n = prices.len();
        let mut rsi_vals = Vec::with_capacity(n);
        let mut sig_vals = Vec::with_capacity(n);
        let mut grad_vals = Vec::with_capacity(n);
        for p in prices {
            let out = self.inner.next(p);
            rsi_vals.push(out.rsi);
            sig_vals.push(out.signal);
            grad_vals.push(out.grad_span);
        }
        (rsi_vals, sig_vals, grad_vals)
    }

    fn __repr__(&self) -> String {
        format!(
            "DifferentiableRsi(span={:.4}, ob={:.1}, os={:.1}, bars={})",
            self.inner.span(),
            self.inner.overbought(),
            self.inner.oversold(),
            self.inner.bars_consumed()
        )
    }
}

/// Continuous differentiable Moving Average Convergence Divergence with analytical parameter gradients.
#[pyclass(name = "DifferentiableMacd", module = "quantwave.ml")]
pub struct PyDifferentiableMacd {
    inner: DifferentiableMacd,
}

#[pymethods]
impl PyDifferentiableMacd {
    /// Creates a new `DifferentiableMacd` with continuous fast, slow, and signal spans.
    #[new]
    #[pyo3(signature = (fast_span=12.0, slow_span=26.0, signal_span=9.0))]
    pub fn new(fast_span: f64, slow_span: f64, signal_span: f64) -> PyResult<Self> {
        let inner =
            DifferentiableMacd::new(fast_span, slow_span, signal_span).map_err(ml_err_to_py)?;
        Ok(Self { inner })
    }

    /// Steps the MACD by one price bar, returning `(macd_line, signal_line, histogram, grad_fast, grad_slow, grad_signal)`.
    pub fn step(&mut self, price: f64) -> (f64, f64, f64, f64, f64, f64) {
        let out = self.inner.next(price);
        (
            out.macd_line,
            out.signal_line,
            out.histogram,
            self.inner.grad_macd_fast_span(),
            self.inner.grad_macd_slow_span(),
            self.inner.grad_signal_span(),
        )
    }

    /// Evaluates the next bar and returns only the MACD line.
    pub fn next(&mut self, price: f64) -> f64 {
        self.inner.next(price).macd_line
    }

    /// Fast EMA span $\tau_{\text{fast}}$.
    #[getter]
    pub fn fast_span(&self) -> f64 {
        self.inner.fast_span()
    }

    /// Slow EMA span $\tau_{\text{slow}}$.
    #[getter]
    pub fn slow_span(&self) -> f64 {
        self.inner.slow_span()
    }

    /// Signal EMA span $\tau_{\text{signal}}$.
    #[getter]
    pub fn signal_span(&self) -> f64 {
        self.inner.signal_span()
    }

    /// Analytical gradient $\frac{\partial M_t}{\partial \tau_{\text{fast}}}$.
    #[getter]
    pub fn grad_fast(&self) -> f64 {
        self.inner.grad_macd_fast_span()
    }

    /// Analytical gradient $\frac{\partial M_t}{\partial \tau_{\text{slow}}}$.
    #[getter]
    pub fn grad_slow(&self) -> f64 {
        self.inner.grad_macd_slow_span()
    }

    /// Analytical gradient $\frac{\partial S_t}{\partial \tau_{\text{signal}}}$.
    #[getter]
    pub fn grad_signal(&self) -> f64 {
        self.inner.grad_signal_span()
    }

    /// Number of bars consumed since initialization or last reset.
    #[getter]
    pub fn bars_consumed(&self) -> usize {
        self.inner.bars_consumed()
    }

    /// Updates all three spans simultaneously, validating parameters.
    pub fn set_parameters(
        &mut self,
        fast_span: f64,
        slow_span: f64,
        signal_span: f64,
    ) -> PyResult<()> {
        self.inner
            .set_parameters(fast_span, slow_span, signal_span)
            .map_err(ml_err_to_py)
    }

    /// Resets all internal smoothers, prices, and bar counters.
    pub fn reset(&mut self) {
        self.inner.reset();
    }

    /// Evaluates a 1D sequence of prices in batch, returning `(macd_lines, signal_lines, histograms)`.
    pub fn batch(&mut self, prices: Vec<f64>) -> (Vec<f64>, Vec<f64>, Vec<f64>) {
        let n = prices.len();
        let mut macd_line = Vec::with_capacity(n);
        let mut signal_line = Vec::with_capacity(n);
        let mut histogram = Vec::with_capacity(n);
        for p in prices {
            let out = self.inner.next(p);
            macd_line.push(out.macd_line);
            signal_line.push(out.signal_line);
            histogram.push(out.histogram);
        }
        (macd_line, signal_line, histogram)
    }

    fn __repr__(&self) -> String {
        format!(
            "DifferentiableMacd(fast={:.2}, slow={:.2}, signal={:.2}, bars={})",
            self.inner.fast_span(),
            self.inner.slow_span(),
            self.inner.signal_span(),
            self.inner.bars_consumed()
        )
    }
}

#[pyfunction]
#[pyo3(signature = (network, feature_names=None))]
fn py_extract_symbolic_formula(
    network: &PyKanNetwork,
    feature_names: Option<Vec<String>>,
) -> PyResult<String> {
    network.extract_symbolic_formula(feature_names)
}

#[pyfunction]
#[pyo3(signature = (network, feature_names=None))]
fn py_extract_feature_importance<'py>(
    py: Python<'py>,
    network: &PyKanNetwork,
    feature_names: Option<Vec<String>>,
) -> PyResult<Vec<Bound<'py, PyDict>>> {
    network.extract_feature_importance(py, feature_names)
}

/// Differentiable ATR with continuous span `tau > 0` and analytical gradients.
#[pyclass(name = "DifferentiableAtr", module = "quantwave.ml")]
pub struct PyDifferentiableAtr {
    inner: DifferentiableAtr,
}

#[pymethods]
impl PyDifferentiableAtr {
    #[new]
    #[pyo3(signature = (span=14.0))]
    pub fn new(span: f64) -> PyResult<Self> {
        Ok(Self {
            inner: DifferentiableAtr::new(span).map_err(ml_err_to_py)?,
        })
    }

    pub fn step(&mut self, high: f64, low: f64, close: f64) -> (f64, f64) {
        self.inner.step(high, low, close)
    }

    pub fn next(&mut self, high: f64, low: f64, close: f64) -> f64 {
        self.inner.next((high, low, close))
    }

    #[getter]
    pub fn span(&self) -> f64 {
        self.inner.span()
    }

    #[getter]
    pub fn grad_span(&self) -> f64 {
        self.inner.grad_span()
    }

    #[pyo3(signature = (learning_rate, loss_gradient, min_span=1.0, max_span=200.0))]
    pub fn update_span(
        &mut self,
        learning_rate: f64,
        loss_gradient: f64,
        min_span: f64,
        max_span: f64,
    ) {
        self.inner
            .update_span(learning_rate, loss_gradient, min_span, max_span);
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }

    pub fn batch(
        &mut self,
        py: Python<'_>,
        highs: Vec<f64>,
        lows: Vec<f64>,
        closes: Vec<f64>,
    ) -> PyResult<(Vec<f64>, Vec<f64>)> {
        if highs.len() != lows.len() || highs.len() != closes.len() {
            return Err(PyValueError::new_err(
                "highs, lows, and closes must have equal length",
            ));
        }
        Ok(py.allow_threads(|| {
            let n = highs.len();
            let mut vals = Vec::with_capacity(n);
            let mut grads = Vec::with_capacity(n);
            for i in 0..n {
                let (v, g) = self.inner.step(highs[i], lows[i], closes[i]);
                vals.push(v);
                grads.push(g);
            }
            (vals, grads)
        }))
    }
}

/// Differentiable EWMA Bollinger Bands with analytical span gradients.
#[pyclass(name = "DifferentiableBollinger", module = "quantwave.ml")]
pub struct PyDifferentiableBollinger {
    inner: DifferentiableBollinger,
}

#[pymethods]
impl PyDifferentiableBollinger {
    #[new]
    #[pyo3(signature = (span=20.0, num_std=2.0))]
    pub fn new(span: f64, num_std: f64) -> PyResult<Self> {
        Ok(Self {
            inner: DifferentiableBollinger::new(span, num_std).map_err(ml_err_to_py)?,
        })
    }

    pub fn step<'py>(&mut self, py: Python<'py>, price: f64) -> PyResult<Bound<'py, PyDict>> {
        let out = self.inner.step(price);
        let d = PyDict::new(py);
        d.set_item("middle", out.middle)?;
        d.set_item("upper", out.upper)?;
        d.set_item("lower", out.lower)?;
        d.set_item("bandwidth", out.bandwidth)?;
        d.set_item("percent_b", out.percent_b)?;
        d.set_item("grad_middle_span", out.grad_middle_span)?;
        d.set_item("grad_upper_span", out.grad_upper_span)?;
        d.set_item("grad_lower_span", out.grad_lower_span)?;
        d.set_item("grad_percent_b_span", out.grad_percent_b_span)?;
        Ok(d)
    }

    pub fn next(&mut self, price: f64) -> f64 {
        self.inner.next(price)
    }

    #[getter]
    pub fn span(&self) -> f64 {
        self.inner.span()
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }
}

/// Differentiable 1D Kalman Filter with analytical `grad_q` and `grad_r`.
#[pyclass(name = "DifferentiableKalman", module = "quantwave.ml")]
pub struct PyDifferentiableKalman {
    inner: DifferentiableKalman,
}

#[pymethods]
impl PyDifferentiableKalman {
    #[new]
    #[pyo3(signature = (q=0.01, r=1.0))]
    pub fn new(q: f64, r: f64) -> PyResult<Self> {
        Ok(Self {
            inner: DifferentiableKalman::new(q, r).map_err(ml_err_to_py)?,
        })
    }

    pub fn step(&mut self, z: f64) -> (f64, f64, f64, f64) {
        let o = self.inner.step(z);
        (o.estimate, o.gain, o.grad_q, o.grad_r)
    }

    pub fn next(&mut self, z: f64) -> f64 {
        self.inner.next(z)
    }

    #[getter]
    pub fn process_noise(&self) -> f64 {
        self.inner.process_noise()
    }

    #[getter]
    pub fn measurement_noise(&self) -> f64 {
        self.inner.measurement_noise()
    }

    #[pyo3(signature = (learning_rate, loss_gradient, min_noise=1e-6, max_noise=100.0))]
    pub fn update_noise(
        &mut self,
        learning_rate: f64,
        loss_gradient: f64,
        min_noise: f64,
        max_noise: f64,
    ) {
        self.inner
            .update_noise(learning_rate, loss_gradient, min_noise, max_noise);
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }
}

/// Online adaptive Ridge regression via Recursive Least Squares (RLS).
#[pyclass(name = "OnlineRidge", module = "quantwave.ml")]
pub struct PyOnlineRidge {
    inner: OnlineRidge,
}

#[pymethods]
impl PyOnlineRidge {
    #[new]
    #[pyo3(signature = (num_features, forgetting_factor=0.99, ridge=1e-3))]
    pub fn new(num_features: usize, forgetting_factor: f64, ridge: f64) -> PyResult<Self> {
        Ok(Self {
            inner: OnlineRidge::new(num_features, forgetting_factor, ridge)
                .map_err(ml_err_to_py)?,
        })
    }

    pub fn predict(&self, features: Vec<f64>) -> PyResult<f64> {
        self.inner.predict(&features).map_err(ml_err_to_py)
    }

    pub fn update(&mut self, features: Vec<f64>, target: f64) -> PyResult<(f64, f64)> {
        self.inner.update(&features, target).map_err(ml_err_to_py)
    }

    #[getter]
    pub fn weights(&self) -> Vec<f64> {
        self.inner.weights().to_vec()
    }

    #[getter]
    pub fn bias(&self) -> f64 {
        self.inner.bias()
    }

    #[getter]
    pub fn updates(&self) -> usize {
        self.inner.updates()
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }
}

fn mode_to_str(mode: NormalizerMode) -> &'static str {
    match mode {
        NormalizerMode::Training => "training",
        NormalizerMode::Eval => "eval",
        _ => "unknown",
    }
}

fn parse_mode(mode: &str) -> PyResult<NormalizerMode> {
    match mode {
        "training" => Ok(NormalizerMode::Training),
        "eval" => Ok(NormalizerMode::Eval),
        other => Err(PyValueError::new_err(format!(
            "Invalid normalizer mode {other:?}; expected 'training' or 'eval'"
        ))),
    }
}

fn stats_to_py(stats: Option<NormStats>) -> Option<(f64, f64)> {
    stats.map(|s| (s.center, s.scale))
}

/// Causal trailing rolling z-score normalizer with explicit freeze/eval mode.
#[pyclass(name = "RollingZScore", module = "quantwave.ml")]
pub struct PyRollingZScore {
    inner: RollingZScore,
}

#[pymethods]
impl PyRollingZScore {
    #[new]
    #[pyo3(signature = (period, eps=DEFAULT_NORM_EPS))]
    pub fn new(period: usize, eps: f64) -> PyResult<Self> {
        Ok(Self {
            inner: RollingZScore::with_eps(period, eps).map_err(ml_err_to_py)?,
        })
    }

    pub fn next(&mut self, value: f64) -> f64 {
        self.inner.next(value)
    }

    pub fn batch(&mut self, values: Vec<f64>) -> Vec<f64> {
        values.into_iter().map(|v| self.inner.next(v)).collect()
    }

    pub fn transform(&self, value: f64) -> f64 {
        self.inner.transform(value)
    }

    pub fn inverse_transform(&self, normalized: f64) -> f64 {
        self.inner.inverse_transform(normalized)
    }

    pub fn freeze(&mut self) {
        self.inner.freeze();
    }

    pub fn unfreeze(&mut self) {
        self.inner.unfreeze();
    }

    #[getter]
    pub fn mode(&self) -> &'static str {
        mode_to_str(self.inner.mode())
    }

    pub fn set_mode(&mut self, mode: &str) -> PyResult<()> {
        self.inner.set_mode(parse_mode(mode)?);
        Ok(())
    }

    pub fn stats(&self) -> Option<(f64, f64)> {
        stats_to_py(self.inner.stats())
    }

    #[getter]
    pub fn period(&self) -> usize {
        self.inner.period()
    }

    #[getter]
    pub fn eps(&self) -> f64 {
        self.inner.eps()
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }

    pub fn to_json(&self) -> PyResult<String> {
        self.inner.to_json().map_err(ml_err_to_py)
    }

    #[staticmethod]
    pub fn from_json(json_str: &str) -> PyResult<Self> {
        Ok(Self {
            inner: RollingZScore::from_json(json_str).map_err(ml_err_to_py)?,
        })
    }
}

/// Outlier-resistant causal trailing median / MAD normalizer with explicit freeze/eval mode.
#[pyclass(name = "RollingRobustMad", module = "quantwave.ml")]
pub struct PyRollingRobustMad {
    inner: RollingRobustMad,
}

#[pymethods]
impl PyRollingRobustMad {
    #[new]
    #[pyo3(signature = (period, scale_factor=MAD_GAUSSIAN_SCALE, eps=DEFAULT_NORM_EPS))]
    pub fn new(period: usize, scale_factor: f64, eps: f64) -> PyResult<Self> {
        Ok(Self {
            inner: RollingRobustMad::with_params(period, scale_factor, eps)
                .map_err(ml_err_to_py)?,
        })
    }

    pub fn next(&mut self, value: f64) -> f64 {
        self.inner.next(value)
    }

    pub fn batch(&mut self, values: Vec<f64>) -> Vec<f64> {
        values.into_iter().map(|v| self.inner.next(v)).collect()
    }

    pub fn transform(&self, value: f64) -> f64 {
        self.inner.transform(value)
    }

    pub fn inverse_transform(&self, normalized: f64) -> f64 {
        self.inner.inverse_transform(normalized)
    }

    pub fn freeze(&mut self) {
        self.inner.freeze();
    }

    pub fn unfreeze(&mut self) {
        self.inner.unfreeze();
    }

    #[getter]
    pub fn mode(&self) -> &'static str {
        mode_to_str(self.inner.mode())
    }

    pub fn set_mode(&mut self, mode: &str) -> PyResult<()> {
        self.inner.set_mode(parse_mode(mode)?);
        Ok(())
    }

    pub fn stats(&self) -> Option<(f64, f64)> {
        stats_to_py(self.inner.stats())
    }

    #[getter]
    pub fn period(&self) -> usize {
        self.inner.period()
    }

    #[getter]
    pub fn scale_factor(&self) -> f64 {
        self.inner.scale_factor()
    }

    #[getter]
    pub fn eps(&self) -> f64 {
        self.inner.eps()
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }

    pub fn to_json(&self) -> PyResult<String> {
        self.inner.to_json().map_err(ml_err_to_py)
    }

    #[staticmethod]
    pub fn from_json(json_str: &str) -> PyResult<Self> {
        Ok(Self {
            inner: RollingRobustMad::from_json(json_str).map_err(ml_err_to_py)?,
        })
    }
}

/// Strictly causal O(1) expanding z-score scaler (Welford) with explicit freeze/eval mode.
#[pyclass(name = "ExpandingScaler", module = "quantwave.ml")]
pub struct PyExpandingScaler {
    inner: ExpandingScaler,
}

#[pymethods]
impl PyExpandingScaler {
    #[new]
    #[pyo3(signature = (min_samples=2, eps=DEFAULT_NORM_EPS))]
    pub fn new(min_samples: usize, eps: f64) -> PyResult<Self> {
        Ok(Self {
            inner: ExpandingScaler::with_eps(min_samples, eps).map_err(ml_err_to_py)?,
        })
    }

    pub fn next(&mut self, value: f64) -> f64 {
        self.inner.next(value)
    }

    pub fn batch(&mut self, values: Vec<f64>) -> Vec<f64> {
        values.into_iter().map(|v| self.inner.next(v)).collect()
    }

    pub fn transform(&self, value: f64) -> f64 {
        self.inner.transform(value)
    }

    pub fn inverse_transform(&self, normalized: f64) -> f64 {
        self.inner.inverse_transform(normalized)
    }

    pub fn freeze(&mut self) {
        self.inner.freeze();
    }

    pub fn unfreeze(&mut self) {
        self.inner.unfreeze();
    }

    #[getter]
    pub fn mode(&self) -> &'static str {
        mode_to_str(self.inner.mode())
    }

    pub fn set_mode(&mut self, mode: &str) -> PyResult<()> {
        self.inner.set_mode(parse_mode(mode)?);
        Ok(())
    }

    pub fn stats(&self) -> Option<(f64, f64)> {
        stats_to_py(self.inner.stats())
    }

    #[getter]
    pub fn min_samples(&self) -> usize {
        self.inner.min_samples()
    }

    #[getter]
    pub fn count(&self) -> usize {
        self.inner.count()
    }

    #[getter]
    pub fn eps(&self) -> f64 {
        self.inner.eps()
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }

    pub fn to_json(&self) -> PyResult<String> {
        self.inner.to_json().map_err(ml_err_to_py)
    }

    #[staticmethod]
    pub fn from_json(json_str: &str) -> PyResult<Self> {
        Ok(Self {
            inner: ExpandingScaler::from_json(json_str).map_err(ml_err_to_py)?,
        })
    }
}

/// Reversible Instance Normalization (`RevIN`, Kim et al., ICLR 2022).
#[pyclass(name = "RevIn", module = "quantwave.ml")]
pub struct PyRevIn {
    inner: RevIn,
}

#[pymethods]
impl PyRevIn {
    #[new]
    #[pyo3(signature = (eps=DEFAULT_REVIN_EPS, gamma=1.0, beta=0.0))]
    pub fn new(eps: f64, gamma: f64, beta: f64) -> PyResult<Self> {
        Ok(Self {
            inner: RevIn::with_params(eps, gamma, beta).map_err(ml_err_to_py)?,
        })
    }

    pub fn normalize_window(&self, window: Vec<f64>) -> PyResult<(Vec<f64>, (f64, f64))> {
        let (normed, stats) = self.inner.normalize_window(&window).map_err(ml_err_to_py)?;
        Ok((normed, (stats.center, stats.scale)))
    }

    pub fn denormalize_window(
        &self,
        normalized: Vec<f64>,
        stats: (f64, f64),
    ) -> PyResult<Vec<f64>> {
        self.inner
            .denormalize_window(
                &normalized,
                NormStats {
                    center: stats.0,
                    scale: stats.1,
                },
            )
            .map_err(ml_err_to_py)
    }

    #[getter]
    pub fn eps(&self) -> f64 {
        self.inner.eps()
    }

    #[getter]
    pub fn gamma(&self) -> f64 {
        self.inner.gamma()
    }

    #[getter]
    pub fn beta(&self) -> f64 {
        self.inner.beta()
    }

    pub fn to_json(&self) -> PyResult<String> {
        self.inner.to_json().map_err(ml_err_to_py)
    }

    #[staticmethod]
    pub fn from_json(json_str: &str) -> PyResult<Self> {
        Ok(Self {
            inner: RevIn::from_json(json_str).map_err(ml_err_to_py)?,
        })
    }
}

/// Registers the `quantwave._ml` classes and module functions into PyO3.
pub fn register(m: &Bound<'_, PyModule>) -> PyResult<()> {
    m.add_class::<PyKanNetwork>()?;
    m.add_class::<PyKanIndicator>()?;
    m.add_class::<PyDifferentiableEma>()?;
    m.add_class::<PyDifferentiableRsi>()?;
    m.add_class::<PyDifferentiableMacd>()?;
    m.add_class::<PyDifferentiableAtr>()?;
    m.add_class::<PyDifferentiableBollinger>()?;
    m.add_class::<PyDifferentiableKalman>()?;
    m.add_class::<PyOnlineRidge>()?;
    m.add_class::<PyRollingZScore>()?;
    m.add_class::<PyRollingRobustMad>()?;
    m.add_class::<PyExpandingScaler>()?;
    m.add_class::<PyRevIn>()?;
    m.add_class::<PyWindowedTensorBuilder>()?;
    m.add_class::<PyStreamingWindowBuffer>()?;
    m.add_class::<PyFuzzyEncoder>()?;
    m.add_class::<PyDriftMonitor>()?;

    m.add_function(wrap_pyfunction!(py_extract_symbolic_formula, m)?)?;
    m.add_function(wrap_pyfunction!(py_extract_feature_importance, m)?)?;
    m.add_function(wrap_pyfunction!(py_cyclical_encode, m)?)?;
    m.add_function(wrap_pyfunction!(py_cyclical_session_encoding, m)?)?;
    m.add_function(wrap_pyfunction!(py_phase_encoding, m)?)?;
    m.add_function(wrap_pyfunction!(py_sinusoidal_position_encoding, m)?)?;
    m.add_function(wrap_pyfunction!(py_normalize_regime_probs, m)?)?;
    m.add_function(wrap_pyfunction!(py_route_regime_experts, m)?)?;
    m.add_function(wrap_pyfunction!(py_build_multi_asset_tensor, m)?)?;
    m.add_function(wrap_pyfunction!(py_build_volume_bars, m)?)?;

    Ok(())
}

fn parse_layout(layout: &str) -> PyResult<TensorLayout> {
    match layout {
        "bar_major" => Ok(TensorLayout::BarMajor),
        "channel_major" => Ok(TensorLayout::ChannelMajor),
        other => Err(PyValueError::new_err(format!(
            "Invalid layout {other:?}; expected 'bar_major' or 'channel_major'"
        ))),
    }
}

fn drift_status_str(status: DriftStatus) -> &'static str {
    match status {
        DriftStatus::Stable => "stable",
        DriftStatus::Warning => "warning",
        DriftStatus::Drift => "drift",
        _ => "unknown",
    }
}

fn drift_reason_str(reason: DriftReason) -> &'static str {
    match reason {
        DriftReason::None => "none",
        DriftReason::ResidualShift => "residual_shift",
        DriftReason::Changepoint => "changepoint",
        DriftReason::ResidualShiftAndChangepoint => "residual_shift_and_changepoint",
        _ => "unknown",
    }
}

/// Strictly causal 3D sliding-window tensor builder.
#[pyclass(name = "WindowedTensorBuilder", module = "quantwave.ml")]
pub struct PyWindowedTensorBuilder {
    inner: WindowedTensorBuilder,
}

#[pymethods]
impl PyWindowedTensorBuilder {
    #[new]
    #[pyo3(signature = (seq_len, num_features, layout="bar_major"))]
    pub fn new(seq_len: usize, num_features: usize, layout: &str) -> PyResult<Self> {
        Ok(Self {
            inner: WindowedTensorBuilder::new(seq_len, num_features, parse_layout(layout)?)
                .map_err(ml_err_to_py)?,
        })
    }

    pub fn build(&self, rows: Vec<f64>) -> PyResult<(Vec<f64>, (usize, usize, usize), Vec<bool>)> {
        let tensor = self.inner.build(&rows).map_err(ml_err_to_py)?;
        let shape = tensor.shape();
        let valid_mask = tensor.valid_mask().to_vec();
        Ok((tensor.into_data(), shape, valid_mask))
    }
}

/// Live streaming window buffer matching `WindowedTensorBuilder` bit-identically.
#[pyclass(name = "StreamingWindowBuffer", module = "quantwave.ml")]
pub struct PyStreamingWindowBuffer {
    inner: StreamingWindowBuffer,
}

#[pymethods]
impl PyStreamingWindowBuffer {
    #[new]
    #[pyo3(signature = (seq_len, num_features, layout="bar_major"))]
    pub fn new(seq_len: usize, num_features: usize, layout: &str) -> PyResult<Self> {
        Ok(Self {
            inner: StreamingWindowBuffer::new(seq_len, num_features, parse_layout(layout)?)
                .map_err(ml_err_to_py)?,
        })
    }

    pub fn push(&mut self, row: Vec<f64>) -> PyResult<bool> {
        self.inner.push(&row).map_err(ml_err_to_py)
    }

    pub fn window(&self) -> Option<(Vec<f64>, bool)> {
        self.inner.window()
    }

    pub fn is_ready(&self) -> bool {
        self.inner.is_ready()
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }

    pub fn to_json(&self) -> PyResult<String> {
        self.inner.to_json().map_err(ml_err_to_py)
    }

    #[staticmethod]
    pub fn from_json(json_str: &str) -> PyResult<Self> {
        Ok(Self {
            inner: StreamingWindowBuffer::from_json(json_str).map_err(ml_err_to_py)?,
        })
    }
}

/// Differentiable fuzzy membership encoder for neuro-fuzzy inputs.
#[pyclass(name = "FuzzyEncoder", module = "quantwave.ml")]
pub struct PyFuzzyEncoder {
    inner: FuzzyEncoder,
}

#[pymethods]
impl PyFuzzyEncoder {
    #[staticmethod]
    pub fn from_terms(terms: Vec<(String, String, Vec<f64>)>) -> PyResult<Self> {
        let mut parsed = Vec::with_capacity(terms.len());
        for (name, kind, params) in terms {
            let shape = match (kind.as_str(), params.as_slice()) {
                ("triangular", [l, p, r]) => MembershipShape::triangular(*l, *p, *r),
                ("trapezoidal", [l, lp, hp, r]) => MembershipShape::trapezoidal(*l, *lp, *hp, *r),
                ("gaussian", [c, w]) => MembershipShape::gaussian(*c, *w),
                _ => {
                    return Err(PyValueError::new_err(format!(
                        "Invalid fuzzy term {name:?} ({kind:?}, len={}): expected triangular(3), trapezoidal(4), or gaussian(2)",
                        params.len()
                    )));
                }
            }
            .map_err(ml_err_to_py)?;
            parsed.push(FuzzyTerm::new(name, shape));
        }
        Ok(Self {
            inner: FuzzyEncoder::new(parsed).map_err(ml_err_to_py)?,
        })
    }

    #[staticmethod]
    pub fn rsi() -> Self {
        Self {
            inner: FuzzyEncoder::rsi(),
        }
    }

    #[staticmethod]
    pub fn candle_body_ratio() -> Self {
        Self {
            inner: FuzzyEncoder::candle_body_ratio(),
        }
    }

    #[staticmethod]
    pub fn adx() -> Self {
        Self {
            inner: FuzzyEncoder::adx(),
        }
    }

    #[staticmethod]
    pub fn hurst() -> Self {
        Self {
            inner: FuzzyEncoder::hurst(),
        }
    }

    pub fn term_names(&self) -> Vec<String> {
        self.inner
            .term_names()
            .into_iter()
            .map(ToOwned::to_owned)
            .collect()
    }

    pub fn encode(&self, value: f64) -> Vec<f64> {
        self.inner.encode(value)
    }

    pub fn derivatives(&self, value: f64) -> Vec<f64> {
        self.inner.derivatives(value)
    }

    pub fn encode_batch(&self, values: Vec<f64>) -> Vec<f64> {
        self.inner.encode_batch(&values)
    }

    pub fn to_json(&self) -> PyResult<String> {
        self.inner.to_json().map_err(ml_err_to_py)
    }

    #[staticmethod]
    pub fn from_json(json_str: &str) -> PyResult<Self> {
        Ok(Self {
            inner: FuzzyEncoder::from_json(json_str).map_err(ml_err_to_py)?,
        })
    }
}

/// Streaming drift detector combining frozen baseline z-shift with `PELT` changepoints.
#[pyclass(name = "DriftMonitor", module = "quantwave.ml")]
pub struct PyDriftMonitor {
    inner: DriftMonitor,
}

#[pymethods]
impl PyDriftMonitor {
    #[new]
    #[pyo3(signature = (window_size, baseline_mean, baseline_std, warn_z=2.5, drift_z=4.0, pelt_penalty=5.0, pelt_min_dist=4))]
    pub fn new(
        window_size: usize,
        baseline_mean: f64,
        baseline_std: f64,
        warn_z: f64,
        drift_z: f64,
        pelt_penalty: f64,
        pelt_min_dist: usize,
    ) -> PyResult<Self> {
        Ok(Self {
            inner: DriftMonitor::new(
                window_size,
                baseline_mean,
                baseline_std,
                warn_z,
                drift_z,
                pelt_penalty,
                pelt_min_dist,
            )
            .map_err(ml_err_to_py)?,
        })
    }

    #[staticmethod]
    #[pyo3(signature = (baseline_residuals, window_size, warn_z=2.5, drift_z=4.0, pelt_penalty=5.0, pelt_min_dist=4))]
    pub fn from_baseline(
        baseline_residuals: Vec<f64>,
        window_size: usize,
        warn_z: f64,
        drift_z: f64,
        pelt_penalty: f64,
        pelt_min_dist: usize,
    ) -> PyResult<Self> {
        Ok(Self {
            inner: DriftMonitor::from_baseline(
                &baseline_residuals,
                window_size,
                warn_z,
                drift_z,
                pelt_penalty,
                pelt_min_dist,
            )
            .map_err(ml_err_to_py)?,
        })
    }

    pub fn update<'py>(&mut self, py: Python<'py>, residual: f64) -> PyResult<Bound<'py, PyDict>> {
        let ev = self.inner.update(residual);
        let d = PyDict::new(py);
        d.set_item("bar_index", ev.bar_index)?;
        d.set_item("status", drift_status_str(ev.status))?;
        d.set_item("z_score", ev.z_score)?;
        d.set_item("changepoints", ev.changepoints)?;
        d.set_item("reason", drift_reason_str(ev.reason))?;
        Ok(d)
    }

    pub fn detect_changepoints(&self, series: Vec<f64>) -> Vec<usize> {
        self.inner.detect_changepoints(&series)
    }

    pub fn reset(&mut self) {
        self.inner.reset();
    }

    pub fn to_json(&self) -> PyResult<String> {
        self.inner.to_json().map_err(ml_err_to_py)
    }

    #[staticmethod]
    pub fn from_json(json_str: &str) -> PyResult<Self> {
        Ok(Self {
            inner: DriftMonitor::from_json(json_str).map_err(ml_err_to_py)?,
        })
    }
}

#[pyfunction]
pub fn py_cyclical_encode(value: f64, period: f64) -> PyResult<(f64, f64)> {
    cyclical_encode(value, period).map_err(ml_err_to_py)
}

#[pyfunction]
pub fn py_cyclical_session_encoding(minute_of_day: f64, day_of_week: f64) -> PyResult<[f64; 4]> {
    cyclical_session_encoding(minute_of_day, day_of_week).map_err(ml_err_to_py)
}

#[pyfunction]
pub fn py_phase_encoding(phase_radians: f64) -> (f64, f64) {
    phase_encoding(phase_radians)
}

#[pyfunction]
pub fn py_sinusoidal_position_encoding(seq_len: usize, d_model: usize) -> PyResult<Vec<f64>> {
    sinusoidal_position_encoding(seq_len, d_model).map_err(ml_err_to_py)
}

#[pyfunction]
pub fn py_normalize_regime_probs(probs: Vec<f64>) -> PyResult<Vec<f64>> {
    normalize_regime_probs(&probs).map_err(ml_err_to_py)
}

#[pyfunction]
pub fn py_route_regime_experts(probs: Vec<f64>, expert_outputs: Vec<f64>) -> PyResult<f64> {
    route_regime_experts(&probs, &expert_outputs).map_err(ml_err_to_py)
}

#[pyfunction]
#[pyo3(signature = (asset_rows, seq_len, num_features, layout="bar_major"))]
pub fn py_build_multi_asset_tensor(
    asset_rows: Vec<Vec<f64>>,
    seq_len: usize,
    num_features: usize,
    layout: &str,
) -> PyResult<(Vec<f64>, (usize, usize, usize, usize), Vec<bool>)> {
    let refs: Vec<&[f64]> = asset_rows.iter().map(Vec::as_slice).collect();
    let tensor = build_multi_asset_tensor(&refs, seq_len, num_features, parse_layout(layout)?)
        .map_err(ml_err_to_py)?;
    let shape = tensor.shape();
    let valid_mask = tensor.valid_mask().to_vec();
    Ok((tensor.into_data(), shape, valid_mask))
}

#[pyfunction]
pub fn py_build_volume_bars<'py>(
    py: Python<'py>,
    closes: Vec<f64>,
    volumes: Vec<f64>,
    bucket_size: f64,
) -> PyResult<Vec<Bound<'py, PyDict>>> {
    let bars = build_volume_bars(&closes, &volumes, bucket_size).map_err(ml_err_to_py)?;
    let mut out = Vec::with_capacity(bars.len());
    for bar in bars {
        let d = PyDict::new(py);
        d.set_item("open", bar.open)?;
        d.set_item("high", bar.high)?;
        d.set_item("low", bar.low)?;
        d.set_item("close", bar.close)?;
        d.set_item("vwap", bar.vwap)?;
        out.push(d);
    }
    Ok(out)
}
