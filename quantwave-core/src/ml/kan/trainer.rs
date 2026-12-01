//! Pure-Rust Adam + L1 backpropagation trainer for [`KanNetwork`].

use crate::ml::error::MlError;
use crate::ml::kan::layer::silu;
use crate::ml::kan::network::KanNetwork;
use serde::{Deserialize, Serialize};

/// Configuration for training a [`KanNetwork`] with Adam and L1/L2 sparsity regularization.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct KanTrainerConfig {
    pub epochs: usize,
    pub learning_rate: f64,
    pub l1_lambda: f64,
    pub l2_lambda: f64,
    pub seed: Option<u64>,
    pub val_split: Option<f64>,
    pub beta1: f64,
    pub beta2: f64,
    pub eps: f64,
}

impl Default for KanTrainerConfig {
    fn default() -> Self {
        Self {
            epochs: 200,
            learning_rate: 1e-2,
            l1_lambda: 1e-4,
            l2_lambda: 0.0,
            seed: None,
            val_split: None,
            beta1: 0.9,
            beta2: 0.999,
            eps: 1e-8,
        }
    }
}

/// Loss trajectory returned by [`train_kan_network`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KanTrainingHistory {
    pub losses: Vec<f64>,
    pub val_losses: Vec<f64>,
    pub final_loss: f64,
    pub epochs_run: usize,
}

#[inline]
fn silu_deriv(x: f64) -> f64 {
    let sig = 1.0 / (1.0 + (-x).exp());
    sig + x * sig * (1.0 - sig)
}

struct LayerAdamState {
    m_base: Vec<f64>,
    v_base: Vec<f64>,
    m_spline: Vec<f64>,
    v_spline: Vec<f64>,
    g_base: Vec<f64>,
    g_spline: Vec<f64>,
}

impl LayerAdamState {
    fn new(base_len: usize, spline_len: usize) -> Self {
        Self {
            m_base: vec![0.0; base_len],
            v_base: vec![0.0; base_len],
            m_spline: vec![0.0; spline_len],
            v_spline: vec![0.0; spline_len],
            g_base: vec![0.0; base_len],
            g_spline: vec![0.0; spline_len],
        }
    }

    fn zero_grad(&mut self) {
        self.g_base.fill(0.0);
        self.g_spline.fill(0.0);
    }
}

struct LayerCache {
    inputs: Vec<f64>,
    basis_vals: Vec<f64>,
    basis_derivs: Vec<f64>,
}

/// Trains a [`KanNetwork`] on `(inputs, targets)` using MSE + L1 weight regularization and Adam.
///
/// # Errors
/// Returns [`MlError::InsufficientData`] if `inputs` is empty,
/// [`MlError::DimensionMismatch`] if sample counts or feature widths do not match the network,
/// or [`MlError::InvalidParameter`] if `epochs == 0` or `learning_rate <= 0.0`.
pub fn train_kan_network(
    network: &mut KanNetwork,
    inputs: &[Vec<f64>],
    targets: &[Vec<f64>],
    config: &KanTrainerConfig,
) -> Result<KanTrainingHistory, MlError> {
    if inputs.is_empty() || targets.is_empty() {
        return Err(MlError::InsufficientData);
    }
    if inputs.len() != targets.len() {
        return Err(MlError::DimensionMismatch {
            expected: inputs.len(),
            got: targets.len(),
        });
    }
    if config.epochs == 0 {
        return Err(MlError::InvalidParameter(0.0));
    }
    if !config.learning_rate.is_finite() || config.learning_rate <= 0.0 {
        return Err(MlError::InvalidParameter(config.learning_rate));
    }

    let in_dim = network.in_features();
    let out_dim = network.out_features();
    for (x, y) in inputs.iter().zip(targets.iter()) {
        if x.len() != in_dim {
            return Err(MlError::DimensionMismatch {
                expected: in_dim,
                got: x.len(),
            });
        }
        if y.len() != out_dim {
            return Err(MlError::DimensionMismatch {
                expected: out_dim,
                got: y.len(),
            });
        }
    }

    let num_layers = network.num_layers();
    let mut adam: Vec<LayerAdamState> = network
        .layers()
        .iter()
        .map(|l| LayerAdamState::new(l.base_weights().len(), l.spline_weights().len()))
        .collect();

    let mut caches: Vec<LayerCache> = network
        .layers()
        .iter()
        .map(|l| {
            let nb = l.basis().num_basis();
            LayerCache {
                inputs: vec![0.0; l.in_features()],
                basis_vals: vec![0.0; l.in_features() * nb],
                basis_derivs: vec![0.0; l.in_features() * nb],
            }
        })
        .collect();

    if let Some(vs) = config.val_split
        && (!vs.is_finite() || vs <= 0.0 || vs >= 1.0)
    {
        return Err(MlError::InvalidParameter(vs));
    }

    // Build deterministic train/val index split when val_split is requested
    let total_n = inputs.len();
    let mut order: Vec<usize> = (0..total_n).collect();
    if let Some(seed) = config.seed {
        // Deterministic Fisher-Yates shuffle via SplitMix64
        let mut s = seed;
        for i in (1..total_n).rev() {
            s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
            let mut z = (s ^ (s >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
            z ^= z >> 31;
            let j = (z as usize) % (i + 1);
            order.swap(i, j);
        }
    }
    let val_len = match config.val_split {
        Some(vs) if total_n >= 2 => ((total_n as f64 * vs).round() as usize).clamp(1, total_n - 1),
        _ => 0,
    };
    let train_indices = &order[..total_n - val_len];
    let val_indices = &order[total_n - val_len..];

    let n_samples = train_indices.len() as f64;
    let inv_n_out = 2.0 / (n_samples * out_dim as f64);
    let mut losses = Vec::with_capacity(config.epochs);
    let mut val_losses = Vec::with_capacity(if val_len > 0 { config.epochs } else { 0 });

    for step in 1..=config.epochs {
        for st in &mut adam {
            st.zero_grad();
        }

        let mut total_mse = 0.0;

        for &sample_idx in train_indices {
            let x = &inputs[sample_idx];
            let target = &targets[sample_idx];
            // Forward pass with per-layer activation & basis caches
            let mut cur = x.clone();
            for (l_idx, layer) in network.layers().iter().enumerate() {
                let in_f = layer.in_features();
                let out_f = layer.out_features();
                let nb = layer.basis().num_basis();
                let cache = &mut caches[l_idx];
                cache.inputs.copy_from_slice(&cur);

                let mut next = vec![0.0; out_f];
                for (i, &xi) in cur.iter().enumerate() {
                    let b_slice = &mut cache.basis_vals[i * nb..(i + 1) * nb];
                    let d_slice = &mut cache.basis_derivs[i * nb..(i + 1) * nb];
                    layer.basis().eval_with_deriv_into(xi, b_slice, d_slice);
                    let s_x = silu(xi);

                    for (j, out_j) in next.iter_mut().enumerate() {
                        let base_idx = j * in_f + i;
                        let bw = layer.base_weights()[base_idx];
                        let sw = &layer.spline_weights()[base_idx * nb..(base_idx + 1) * nb];
                        let spline_sum: f64 =
                            sw.iter().zip(b_slice.iter()).map(|(w, b)| w * b).sum();
                        *out_j += bw * s_x + spline_sum;
                    }
                }
                cur = next;
            }

            // Loss and output gradient
            let mut grad_out = vec![0.0; out_dim];
            for j in 0..out_dim {
                let diff = cur[j] - target[j];
                total_mse += diff * diff;
                grad_out[j] = diff * inv_n_out;
            }

            // Backward pass
            for l_idx in (0..num_layers).rev() {
                let layer = &network.layers()[l_idx];
                let in_f = layer.in_features();
                let out_f = layer.out_features();
                let nb = layer.basis().num_basis();
                let cache = &caches[l_idx];
                let st = &mut adam[l_idx];

                let mut grad_in = vec![0.0; in_f];
                for (i, &xi) in cache.inputs.iter().enumerate() {
                    let s_x = silu(xi);
                    let ds_x = silu_deriv(xi);
                    let b_slice = &cache.basis_vals[i * nb..(i + 1) * nb];
                    let d_slice = &cache.basis_derivs[i * nb..(i + 1) * nb];

                    let mut g_xi = 0.0;
                    for (j, &go_j) in grad_out.iter().enumerate().take(out_f) {
                        let base_idx = j * in_f + i;
                        st.g_base[base_idx] += go_j * s_x;
                        let bw = layer.base_weights()[base_idx];
                        let sw = &layer.spline_weights()[base_idx * nb..(base_idx + 1) * nb];
                        let sw_grad = &mut st.g_spline[base_idx * nb..(base_idx + 1) * nb];

                        let mut dphi_dx = bw * ds_x;
                        for g in 0..nb {
                            sw_grad[g] += go_j * b_slice[g];
                            dphi_dx += sw[g] * d_slice[g];
                        }
                        g_xi += go_j * dphi_dx;
                    }
                    grad_in[i] = g_xi;
                }
                grad_out = grad_in;
            }
        }

        let mse = total_mse / (n_samples * out_dim as f64);
        losses.push(mse);

        // Adam parameter update with L1 + L2 regularization
        let b1_corr = 1.0 - config.beta1.powi(step as i32);
        let b2_corr = 1.0 - config.beta2.powi(step as i32);
        let lr = config.learning_rate;
        let l1 = config.l1_lambda;
        let l2 = config.l2_lambda;

        for (layer, st) in network.layers_mut().iter_mut().zip(adam.iter_mut()) {
            for (k, w) in layer.base_weights_mut().iter_mut().enumerate() {
                let g = st.g_base[k] + l1 * w.signum() + l2 * (*w);
                st.m_base[k] = config.beta1 * st.m_base[k] + (1.0 - config.beta1) * g;
                st.v_base[k] = config.beta2 * st.v_base[k] + (1.0 - config.beta2) * g * g;
                let m_hat = st.m_base[k] / b1_corr;
                let v_hat = st.v_base[k] / b2_corr;
                *w -= lr * m_hat / (v_hat.sqrt() + config.eps);
            }
            for (k, w) in layer.spline_weights_mut().iter_mut().enumerate() {
                let g = st.g_spline[k] + l1 * w.signum() + l2 * (*w);
                st.m_spline[k] = config.beta1 * st.m_spline[k] + (1.0 - config.beta1) * g;
                st.v_spline[k] = config.beta2 * st.v_spline[k] + (1.0 - config.beta2) * g * g;
                let m_hat = st.m_spline[k] / b1_corr;
                let v_hat = st.v_spline[k] / b2_corr;
                *w -= lr * m_hat / (v_hat.sqrt() + config.eps);
            }
        }

        if !val_indices.is_empty() {
            let mut val_mse = 0.0;
            for &vi in val_indices {
                let pred = network.forward(&inputs[vi])?;
                for j in 0..out_dim {
                    let diff = pred[j] - targets[vi][j];
                    val_mse += diff * diff;
                }
            }
            val_losses.push(val_mse / (val_indices.len() as f64 * out_dim as f64));
        }
    }

    let final_loss = *losses.last().unwrap_or(&0.0);
    Ok(KanTrainingHistory {
        losses,
        val_losses,
        final_loss,
        epochs_run: config.epochs,
    })
}

/// Performs a single online SGD update step on a [`KanNetwork`] for streaming adaptation.
///
/// Returns the instantaneous sample MSE before the weight update.
///
/// # Errors
/// Returns [`MlError::DimensionMismatch`] if `input` or `target` widths do not match,
/// or [`MlError::InvalidParameter`] if `learning_rate <= 0.0`.
pub fn partial_fit_kan_step(
    network: &mut KanNetwork,
    input: &[f64],
    target: &[f64],
    learning_rate: f64,
    l1_lambda: f64,
) -> Result<f64, MlError> {
    if !learning_rate.is_finite() || learning_rate <= 0.0 {
        return Err(MlError::InvalidParameter(learning_rate));
    }
    let in_dim = network.in_features();
    let out_dim = network.out_features();
    if input.len() != in_dim {
        return Err(MlError::DimensionMismatch {
            expected: in_dim,
            got: input.len(),
        });
    }
    if target.len() != out_dim {
        return Err(MlError::DimensionMismatch {
            expected: out_dim,
            got: target.len(),
        });
    }

    let num_layers = network.num_layers();
    let mut caches: Vec<LayerCache> = Vec::with_capacity(num_layers);
    let mut cur = input.to_vec();

    for layer in network.layers() {
        let in_f = layer.in_features();
        let out_f = layer.out_features();
        let nb = layer.basis().num_basis();
        let mut basis_vals = vec![0.0; in_f * nb];
        let mut basis_derivs = vec![0.0; in_f * nb];
        let mut next = vec![0.0; out_f];

        for (i, &xi) in cur.iter().enumerate() {
            let b_slice = &mut basis_vals[i * nb..(i + 1) * nb];
            let d_slice = &mut basis_derivs[i * nb..(i + 1) * nb];
            layer.basis().eval_with_deriv_into(xi, b_slice, d_slice);
            let s_x = silu(xi);
            for (j, out_j) in next.iter_mut().enumerate() {
                let base_idx = j * in_f + i;
                let bw = layer.base_weights()[base_idx];
                let sw = &layer.spline_weights()[base_idx * nb..(base_idx + 1) * nb];
                let spline_sum: f64 = sw.iter().zip(b_slice.iter()).map(|(w, b)| w * b).sum();
                *out_j += bw * s_x + spline_sum;
            }
        }
        caches.push(LayerCache {
            inputs: cur,
            basis_vals,
            basis_derivs,
        });
        cur = next;
    }

    let inv_out = 2.0 / out_dim as f64;
    let mut mse = 0.0;
    let mut grad_out = vec![0.0; out_dim];
    for j in 0..out_dim {
        let diff = cur[j] - target[j];
        mse += diff * diff;
        grad_out[j] = diff * inv_out;
    }
    mse /= out_dim as f64;

    for l_idx in (0..num_layers).rev() {
        let layer = &mut network.layers_mut()[l_idx];
        let in_f = layer.in_features();
        let out_f = layer.out_features();
        let nb = layer.basis().num_basis();
        let cache = &caches[l_idx];
        let mut grad_in = vec![0.0; in_f];

        for (i, &xi) in cache.inputs.iter().enumerate() {
            let s_x = silu(xi);
            let ds_x = silu_deriv(xi);
            let b_slice = &cache.basis_vals[i * nb..(i + 1) * nb];
            let d_slice = &cache.basis_derivs[i * nb..(i + 1) * nb];
            let mut g_xi = 0.0;

            for (j, &go_j) in grad_out.iter().enumerate().take(out_f) {
                let base_idx = j * in_f + i;
                let bw = layer.base_weights()[base_idx];
                let sw_slice = &layer.spline_weights()[base_idx * nb..(base_idx + 1) * nb];
                let mut dphi_dx = bw * ds_x;
                for g in 0..nb {
                    dphi_dx += sw_slice[g] * d_slice[g];
                }
                g_xi += go_j * dphi_dx;

                let bw_mut = &mut layer.base_weights_mut()[base_idx];
                *bw_mut -= learning_rate * (go_j * s_x + l1_lambda * bw_mut.signum());

                let sw_mut = &mut layer.spline_weights_mut()[base_idx * nb..(base_idx + 1) * nb];
                for g in 0..nb {
                    sw_mut[g] -=
                        learning_rate * (go_j * b_slice[g] + l1_lambda * sw_mut[g].signum());
                }
            }
            grad_in[i] = g_xi;
        }
        grad_out = grad_in;
    }

    Ok(mse)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ml::kan::KanLayer;

    #[test]
    fn test_kan_trainer_reduces_nonlinear_loss() {
        let l1 = KanLayer::new(2, 4, 8, 3, -1.5, 1.5).unwrap();
        let l2 = KanLayer::new(4, 1, 8, 3, -3.0, 3.0).unwrap();
        let mut net = KanNetwork::new(vec![l1, l2]).unwrap();

        let mut xs = Vec::new();
        let mut ys = Vec::new();
        for i in 0..25 {
            let x0 = -1.0 + 2.0 * (i as f64) / 24.0;
            let x1 = 0.5 * (x0 * 2.0).cos();
            xs.push(vec![x0, x1]);
            ys.push(vec![(std::f64::consts::PI * x0).sin() + x1 * x1]);
        }

        let cfg = KanTrainerConfig {
            epochs: 150,
            learning_rate: 0.02,
            l1_lambda: 1e-4,
            ..Default::default()
        };
        let hist = train_kan_network(&mut net, &xs, &ys, &cfg).unwrap();
        assert_eq!(hist.epochs_run, 150);
        assert!(
            hist.final_loss < hist.losses[0] * 0.1,
            "expected >=10x loss reduction: start={}, final={}",
            hist.losses[0],
            hist.final_loss
        );
    }

    #[test]
    fn test_partial_fit_kan_step_reduces_sample_error() {
        let l1 = KanLayer::new(1, 1, 6, 3, -2.0, 2.0).unwrap();
        let mut net = KanNetwork::new(vec![l1]).unwrap();
        let x = [0.5];
        let y = [2.0];
        let loss1 = partial_fit_kan_step(&mut net, &x, &y, 0.05, 0.0).unwrap();
        let loss2 = partial_fit_kan_step(&mut net, &x, &y, 0.05, 0.0).unwrap();
        assert!(
            loss2 < loss1,
            "expected online step loss to drop: {loss1} -> {loss2}"
        );
    }
}
