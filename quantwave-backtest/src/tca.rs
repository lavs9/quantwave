//! Post-trade markout Transaction Cost Analysis (TCA) and square-root market impact.
//!
//! Provides:
//! - [`MarketImpactModel`]: Almgren–Chriss / square-root impact law decomposed into
//!   temporary and permanent components (`eta * daily_vol * sqrt(|Q| / ADV)`).
//! - [`compute_markout_tca`]: signed post-fill markout curves, adverse selection,
//!   and arrival-price implementation shortfall across caller-selected bar horizons.

use crate::orders::Side;
use serde::{Deserialize, Serialize};

/// Volatility-scaled square-root market impact model.
///
/// Total expected fractional impact for order quantity `Q` against average daily
/// volume `ADV` is:
/// `impact_coef * daily_vol * sqrt(min(|Q| / ADV, max_participation))`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MarketImpactModel {
    /// Dimensionless scaling coefficient (typically 0.1–1.0).
    pub impact_coef: f64,
    /// Asset daily return volatility (e.g. `0.02` for 2%).
    pub daily_vol: f64,
    /// Average daily volume in the same units as order quantity.
    pub adv: f64,
    /// Fraction of total impact considered permanent (`0.0..=1.0`).
    pub permanent_frac: f64,
    /// Participation rate cap (`|Q| / ADV`).
    pub max_participation: f64,
}

impl Default for MarketImpactModel {
    fn default() -> Self {
        Self {
            impact_coef: 0.5,
            daily_vol: 0.02,
            adv: 1_000_000.0,
            permanent_frac: 0.5,
            max_participation: 0.25,
        }
    }
}

/// Temporary and permanent impact decomposition for one fill.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImpactBreakdown {
    /// Total fractional price impact (`>= 0`).
    pub total_frac: f64,
    /// Permanent fractional impact component (`>= 0`).
    pub permanent_frac: f64,
    /// Temporary fractional impact component (`>= 0`).
    pub temporary_frac: f64,
    /// Execution price after applying directional total impact.
    pub impacted_price: f64,
}

impl MarketImpactModel {
    /// Compute impact breakdown and impacted execution price for an order fill.
    #[must_use]
    pub fn apply(&self, reference_price: f64, qty: f64, side: Side) -> ImpactBreakdown {
        let adv = self.adv.max(f64::EPSILON);
        let participation = (qty.abs() / adv).min(self.max_participation.max(0.0));
        let total_frac = self.impact_coef.max(0.0) * self.daily_vol.max(0.0) * participation.sqrt();
        let perm_ratio = self.permanent_frac.clamp(0.0, 1.0);
        let permanent_frac = total_frac * perm_ratio;
        let temporary_frac = total_frac * (1.0 - perm_ratio);
        let impacted_price = match side {
            Side::Buy => reference_price * (1.0 + total_frac),
            Side::Sell => reference_price * (1.0 - total_frac),
        };
        ImpactBreakdown {
            total_frac,
            permanent_frac,
            temporary_frac,
            impacted_price,
        }
    }
}

/// One executed fill record consumed by [`compute_markout_tca`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FillRecord {
    /// Index into the reference `mid_prices` slice where the fill occurred.
    pub bar_index: usize,
    /// Order direction (`Buy` or `Sell`).
    pub side: Side,
    /// Filled quantity (`> 0`).
    pub qty: f64,
    /// Actual execution fill price.
    pub fill_price: f64,
    /// Decision / arrival mid-price when the order was created.
    pub arrival_price: f64,
}

/// Aggregated markout metrics at a single post-fill bar horizon.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct MarkoutHorizonReport {
    /// Look-ahead horizon in bars.
    pub horizon: usize,
    /// Number of fills with an in-bounds `bar_index + horizon` mid-price.
    pub count: usize,
    /// Volume-weighted mean signed markout in bps (positive = favorable drift).
    pub mean_markout_bps: f64,
    /// Equal-weighted median signed markout in bps.
    pub median_markout_bps: f64,
    /// Adverse selection cost in bps (`-mean_markout_bps.min(0.0)`).
    pub adverse_selection_bps: f64,
}

/// Full post-trade markout TCA summary across all requested horizons.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkoutTcaReport {
    /// Total fills evaluated.
    pub total_fills: usize,
    /// Volume-weighted mean implementation shortfall vs arrival price (bps, positive = cost).
    pub mean_implementation_shortfall_bps: f64,
    /// Per-horizon markout curve ordered identically to `horizons`.
    pub horizons: Vec<MarkoutHorizonReport>,
}

/// Compute signed markout curves and implementation shortfall for executed fills.
///
/// Sign conventions:
/// - Markout at horizon `h`: `dir * (mid[t + h] - fill_price) / fill_price * 10_000`
///   (`dir = +1` for buys, `-1` for sells). Negative markout indicates adverse selection.
/// - Implementation shortfall: `dir * (fill_price - arrival_price) / arrival_price * 10_000`.
///   Positive IS represents execution cost relative to arrival.
///
/// Fills whose `bar_index + h` falls past `mid_prices.len()` are skipped for horizon `h`.
#[must_use]
pub fn compute_markout_tca(
    fills: &[FillRecord],
    mid_prices: &[f64],
    horizons: &[usize],
) -> MarkoutTcaReport {
    let mut is_w_sum = 0.0;
    let mut is_w_num = 0.0;
    for f in fills {
        if f.qty > 0.0 && f.arrival_price > 0.0 && f.fill_price.is_finite() {
            let dir = match f.side {
                Side::Buy => 1.0,
                Side::Sell => -1.0,
            };
            let is_bps = dir * (f.fill_price - f.arrival_price) / f.arrival_price * 10_000.0;
            is_w_num += is_bps * f.qty;
            is_w_sum += f.qty;
        }
    }
    let mean_implementation_shortfall_bps = if is_w_sum > 0.0 {
        is_w_num / is_w_sum
    } else {
        0.0
    };

    let reports = horizons
        .iter()
        .map(|&h| {
            let mut vals = Vec::new();
            let mut w_num = 0.0;
            let mut w_sum = 0.0;
            for f in fills {
                let Some(idx) = f.bar_index.checked_add(h) else {
                    continue;
                };
                let Some(&mid_h) = mid_prices.get(idx) else {
                    continue;
                };
                if f.qty <= 0.0 || f.fill_price <= 0.0 || !mid_h.is_finite() {
                    continue;
                }
                let dir = match f.side {
                    Side::Buy => 1.0,
                    Side::Sell => -1.0,
                };
                let mk_bps = dir * (mid_h - f.fill_price) / f.fill_price * 10_000.0;
                vals.push(mk_bps);
                w_num += mk_bps * f.qty;
                w_sum += f.qty;
            }
            if vals.is_empty() {
                return MarkoutHorizonReport {
                    horizon: h,
                    count: 0,
                    mean_markout_bps: 0.0,
                    median_markout_bps: 0.0,
                    adverse_selection_bps: 0.0,
                };
            }
            vals.sort_by(f64::total_cmp);
            let mid = vals.len() / 2;
            let median_markout_bps = if vals.len() % 2 == 1 {
                vals[mid]
            } else {
                0.5 * (vals[mid - 1] + vals[mid])
            };
            let mean_markout_bps = w_num / w_sum;
            MarkoutHorizonReport {
                horizon: h,
                count: vals.len(),
                mean_markout_bps,
                median_markout_bps,
                adverse_selection_bps: (-mean_markout_bps).max(0.0),
            }
        })
        .collect();

    MarkoutTcaReport {
        total_fills: fills.len(),
        mean_implementation_shortfall_bps,
        horizons: reports,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn square_root_impact_scales_and_decomposes() {
        let model = MarketImpactModel {
            impact_coef: 0.5,
            daily_vol: 0.02,
            adv: 100_000.0,
            permanent_frac: 0.6,
            max_participation: 0.25,
        };
        let b1 = model.apply(100.0, 1_000.0, Side::Buy);
        let b4 = model.apply(100.0, 4_000.0, Side::Buy);
        approx::assert_relative_eq!(b4.total_frac, 2.0 * b1.total_frac, epsilon = 1e-12);
        approx::assert_relative_eq!(
            b1.permanent_frac + b1.temporary_frac,
            b1.total_frac,
            epsilon = 1e-12
        );
        assert!(b1.impacted_price > 100.0);
        let s1 = model.apply(100.0, 1_000.0, Side::Sell);
        assert!(s1.impacted_price < 100.0);
    }

    #[test]
    fn markout_tca_computes_adverse_selection_and_is() {
        let mids = [100.0, 99.5, 99.0, 101.0];
        let fills = [
            FillRecord {
                bar_index: 0,
                side: Side::Buy,
                qty: 10.0,
                fill_price: 100.2,
                arrival_price: 100.0,
            },
            FillRecord {
                bar_index: 1,
                side: Side::Sell,
                qty: 10.0,
                fill_price: 99.4,
                arrival_price: 99.5,
            },
        ];
        let rep = compute_markout_tca(&fills, &mids, &[1, 2, 5]);
        assert_eq!(rep.total_fills, 2);
        // Buy IS = (100.2-100)/100 = +20 bps; Sell IS = -(99.4-99.5)/99.5 = +10.05025 bps.
        assert!(rep.mean_implementation_shortfall_bps > 14.0);
        assert_eq!(rep.horizons[0].count, 2);
        assert!(rep.horizons[0].mean_markout_bps < 0.0);
        assert!(rep.horizons[0].adverse_selection_bps > 0.0);
        // Horizon 5 exceeds mids length -> count 0 without panicking.
        assert_eq!(rep.horizons[2].count, 0);
    }
}
