//! Live execution bridge contract.
//!
//! Nautilus Trader is **LGPL-3.0** — not embedded in quantwave-backtest.
//! This module defines a clean-room event export trait for a future adapter crate.

use crate::{Bar, StrategySignal};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Errors from live bridge adapters.
#[derive(Error, Debug)]
pub enum LiveBridgeError {
    #[error("bridge not connected")]
    NotConnected,

    #[error("bridge publish failed: {0}")]
    PublishFailed(String),
}

/// One exportable decision event for external live engines.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LiveSignalEvent {
    pub ts: DateTime<Utc>,
    pub symbol: Option<String>,
    pub exposure: f64,
    pub metadata: Option<std::collections::HashMap<String, f64>>,
}

impl LiveSignalEvent {
    pub fn from_bar_signal(bar: &Bar, symbol: Option<String>, signal: &StrategySignal) -> Self {
        Self {
            ts: bar.ts,
            symbol,
            exposure: signal.exposure,
            metadata: signal.metadata.clone(),
        }
    }
}

/// Trait implemented by future live adapters (e.g. a separate `quantwave-nautilus` crate).
pub trait LiveBridge: Send {
    fn connect(&mut self) -> Result<(), LiveBridgeError>;
    fn publish(&mut self, event: &LiveSignalEvent) -> Result<(), LiveBridgeError>;
    fn disconnect(&mut self) -> Result<(), LiveBridgeError>;
}

/// In-memory stub for tests and notebooks — records events, no network I/O.
#[derive(Debug, Default)]
pub struct RecordingLiveBridge {
    connected: bool,
    pub events: Vec<LiveSignalEvent>,
}

impl RecordingLiveBridge {
    pub fn new() -> Self {
        Self::default()
    }
}

impl LiveBridge for RecordingLiveBridge {
    fn connect(&mut self) -> Result<(), LiveBridgeError> {
        self.connected = true;
        Ok(())
    }

    fn publish(&mut self, event: &LiveSignalEvent) -> Result<(), LiveBridgeError> {
        if !self.connected {
            return Err(LiveBridgeError::NotConnected);
        }
        self.events.push(event.clone());
        Ok(())
    }

    fn disconnect(&mut self) -> Result<(), LiveBridgeError> {
        self.connected = false;
        Ok(())
    }
}

/// Execution mode for [`ShadowLiveBridge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BridgeMode {
    /// Forward events to the wrapped [`LiveBridge`] and record them for reconciliation.
    Live,
    /// Suppress forwarding to the wrapped adapter; record expected events only.
    #[default]
    Shadow,
}

/// Per-event reconciliation record comparing simulated/expected vs live execution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ShadowDivergence {
    pub ts: DateTime<Utc>,
    pub symbol: Option<String>,
    pub expected_exposure: f64,
    pub live_exposure: f64,
    pub exposure_diff: f64,
    pub expected_fill_price: Option<f64>,
    pub live_fill_price: Option<f64>,
    /// `(live - expected) / expected * 10_000` adjusted for trade direction when known.
    pub slippage_diff_bps: Option<f64>,
}

/// Aggregated divergence metrics across recorded shadow-live observations.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct ShadowSummary {
    pub expected_events: usize,
    pub observed_events: usize,
    pub mean_abs_exposure_diff: f64,
    pub max_abs_exposure_diff: f64,
    pub mean_abs_slippage_diff_bps: f64,
}

/// Wrapper bridge supporting safe shadow-live paper validation and live reconciliation.
///
/// In [`BridgeMode::Shadow`], `publish` never calls the inner live adapter,
/// guaranteeing zero accidental live orders while still capturing every expected
/// signal event for divergence tracking via [`Self::record_live_observation`].
#[derive(Debug)]
pub struct ShadowLiveBridge<B> {
    inner: B,
    mode: BridgeMode,
    connected: bool,
    expected_events: Vec<LiveSignalEvent>,
    divergences: Vec<ShadowDivergence>,
}

impl<B: LiveBridge> ShadowLiveBridge<B> {
    /// Create a new shadow-live bridge wrapping `inner`.
    pub fn new(inner: B, mode: BridgeMode) -> Self {
        Self {
            inner,
            mode,
            connected: false,
            expected_events: Vec::new(),
            divergences: Vec::new(),
        }
    }

    /// Return the configured [`BridgeMode`].
    #[must_use]
    pub const fn mode(&self) -> BridgeMode {
        self.mode
    }

    /// Return all expected strategy events recorded through `publish`.
    #[must_use]
    pub fn expected_events(&self) -> &[LiveSignalEvent] {
        &self.expected_events
    }

    /// Return all recorded live-vs-shadow divergences.
    #[must_use]
    pub fn divergences(&self) -> &[ShadowDivergence] {
        &self.divergences
    }

    /// Record an observed live position/fill against an expected event and store its divergence.
    pub fn record_live_observation(
        &mut self,
        expected: &LiveSignalEvent,
        live_exposure: f64,
        expected_fill_price: Option<f64>,
        live_fill_price: Option<f64>,
    ) -> ShadowDivergence {
        let exposure_diff = live_exposure - expected.exposure;
        let slippage_diff_bps = match (expected_fill_price, live_fill_price) {
            (Some(exp_px), Some(live_px)) if exp_px > 0.0 && live_px.is_finite() => {
                Some((live_px - exp_px) / exp_px * 10_000.0)
            }
            _ => None,
        };
        let div = ShadowDivergence {
            ts: expected.ts,
            symbol: expected.symbol.clone(),
            expected_exposure: expected.exposure,
            live_exposure,
            exposure_diff,
            expected_fill_price,
            live_fill_price,
            slippage_diff_bps,
        };
        self.divergences.push(div.clone());
        div
    }

    /// Compute aggregate divergence statistics across all recorded observations.
    #[must_use]
    pub fn summary(&self) -> ShadowSummary {
        let obs = self.divergences.len();
        if obs == 0 {
            return ShadowSummary {
                expected_events: self.expected_events.len(),
                ..Default::default()
            };
        }
        let mut sum_abs_exp = 0.0;
        let mut max_abs_exp = 0.0_f64;
        let mut slip_sum = 0.0;
        let mut slip_n = 0usize;
        for d in &self.divergences {
            let ae = d.exposure_diff.abs();
            sum_abs_exp += ae;
            max_abs_exp = max_abs_exp.max(ae);
            if let Some(sb) = d.slippage_diff_bps {
                slip_sum += sb.abs();
                slip_n += 1;
            }
        }
        ShadowSummary {
            expected_events: self.expected_events.len(),
            observed_events: obs,
            mean_abs_exposure_diff: sum_abs_exp / obs as f64,
            max_abs_exposure_diff: max_abs_exp,
            mean_abs_slippage_diff_bps: if slip_n > 0 {
                slip_sum / slip_n as f64
            } else {
                0.0
            },
        }
    }
}

impl<B: LiveBridge> LiveBridge for ShadowLiveBridge<B> {
    fn connect(&mut self) -> Result<(), LiveBridgeError> {
        if self.mode == BridgeMode::Live {
            self.inner.connect()?;
        }
        self.connected = true;
        Ok(())
    }

    fn publish(&mut self, event: &LiveSignalEvent) -> Result<(), LiveBridgeError> {
        if !self.connected {
            return Err(LiveBridgeError::NotConnected);
        }
        self.expected_events.push(event.clone());
        if self.mode == BridgeMode::Live {
            self.inner.publish(event)?;
        }
        Ok(())
    }

    fn disconnect(&mut self) -> Result<(), LiveBridgeError> {
        if self.mode == BridgeMode::Live {
            self.inner.disconnect()?;
        }
        self.connected = false;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_recording_live_bridge_records_events() {
        let mut bridge = RecordingLiveBridge::new();
        bridge.connect().unwrap();
        let bar = Bar {
            ts: Utc::now(),
            close: 101.5,
            high: None,
            low: None,
        };
        let signal = StrategySignal {
            exposure: 1.0,
            metadata: None,
        };
        let event = LiveSignalEvent::from_bar_signal(&bar, Some("SPY".into()), &signal);
        bridge.publish(&event).unwrap();
        assert_eq!(bridge.events.len(), 1);
        assert_eq!(bridge.events[0].exposure, 1.0);
        bridge.disconnect().unwrap();
    }

    #[test]
    fn test_live_bridge_not_connected_errors() {
        let mut bridge = RecordingLiveBridge::new();
        let event = LiveSignalEvent {
            ts: Utc::now(),
            symbol: None,
            exposure: 0.0,
            metadata: None,
        };
        assert!(matches!(
            bridge.publish(&event),
            Err(LiveBridgeError::NotConnected)
        ));
    }

    #[test]
    fn shadow_mode_blocks_inner_publish_and_tracks_divergence() {
        let mut shadow = ShadowLiveBridge::new(RecordingLiveBridge::new(), BridgeMode::Shadow);
        shadow.connect().expect("connect");
        let event = LiveSignalEvent {
            ts: Utc::now(),
            symbol: Some("NIFTY".into()),
            exposure: 1.0,
            metadata: None,
        };
        shadow.publish(&event).expect("publish");
        assert_eq!(shadow.expected_events().len(), 1);
        assert!(shadow.inner.events.is_empty());

        let div = shadow.record_live_observation(&event, 0.5, Some(100.0), Some(100.1));
        approx::assert_relative_eq!(div.exposure_diff, -0.5, epsilon = 1e-12);
        approx::assert_relative_eq!(
            div.slippage_diff_bps.expect("slippage"),
            10.0,
            epsilon = 1e-9
        );
        let summary = shadow.summary();
        assert_eq!(summary.expected_events, 1);
        assert_eq!(summary.observed_events, 1);
        approx::assert_relative_eq!(summary.mean_abs_exposure_diff, 0.5, epsilon = 1e-12);
        shadow.disconnect().expect("disconnect");
    }
}
