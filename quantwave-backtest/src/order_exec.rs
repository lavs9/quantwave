//! Order-driven simulation core.
//!
//! Wires the deterministic fill primitives in [`crate::orders`] into a stepping
//! simulation. A strategy emits [`Order`]s per bar; each is resolved against the
//! bar's OHLC by [`orders::fill_order`] (a pure function of that one bar), so the
//! loop is **parity-safe by construction** — folding over all bars (batch) and
//! stepping one bar at a time (streaming) are the same computation.
//!
//! ## Position model (this first slice)
//! Flat-or-single-position, matching the exposure engine's "no intra-trade
//! resizing" model:
//! - an order that fills while **flat** opens a position;
//! - an **opposite-side** order that fills while in a position **closes it**
//!   (records a [`Trade`]); the closing order's qty is not netted — it is an exit
//!   signal;
//! - a **same-side** order while already in a position is ignored (no pyramiding).
//!
//! ## Bracket / OCO exits
//! An entry [`Order`] may carry a [`Bracket`] (take-profit + stop-loss). Once
//! the position is open, the bracket is evaluated at the **start of every
//! subsequent bar** via [`orders::resolve_bracket`] — a pure function of that
//! bar's OHLC — and closes the position when a leg is touched. The entry bar
//! itself is never checked (the position is not yet open when the bracket check
//! runs), and a same-bar double-touch resolves stop-before-target (pessimistic),
//! identical to the stops engine. Because the check is per-bar and pure, batch
//! and streaming stay bit-identical.
//!
//! Deferred to later slices: partial fills, pyramiding/averaging, and the
//! streaming Python order entry point. Costs/slippage reuse [`ExecutionModel`].

use crate::orders::{
    Bracket, ExecBar, FillKind, Order, OrderType, PositionSide, Side, fill_order, resolve_bracket,
};
use crate::tca::{FillRecord, MarketImpactModel};
use crate::{EquityPoint, ExecutionModel, Trade};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

struct OpenTrade {
    side: i8, // 1 long, -1 short
    qty: f64,
    entry_raw_px: f64,
    entry_fill_px: f64,
    entry_commission: f64,
    entry_ts: DateTime<Utc>,
    bracket: Option<Bracket>,
}

/// Stepping order-execution simulator. Feed it one bar (+ that bar's orders) at
/// a time via [`OrderSim::step`]; call [`OrderSim::finish`] to flatten any open
/// position at the final close and collect the trades.
pub struct OrderSim<'a> {
    exec: &'a ExecutionModel,
    cash: f64,
    open: Option<OpenTrade>,
    trade_id: u32,
    trades: Vec<Trade>,
    last_close: f64,
    last_ts: Option<DateTime<Utc>>,
}

impl<'a> OrderSim<'a> {
    pub fn new(exec: &'a ExecutionModel) -> Self {
        let cash = match exec {
            ExecutionModel::Simple(cm) => cm.initial_cash,
            ExecutionModel::HighFidelity { .. } => 100_000.0,
        };
        Self {
            exec,
            cash,
            open: None,
            trade_id: 0,
            trades: Vec::new(),
            last_close: 0.0,
            last_ts: None,
        }
    }

    fn position(&self) -> f64 {
        match &self.open {
            Some(t) => t.side as f64 * t.qty,
            None => 0.0,
        }
    }

    /// Buy raises cash outflow (price*qty + commission); sell raises inflow
    /// (price*qty - commission). Returns the slippage-adjusted fill price.
    fn apply_cash(&mut self, is_buy: bool, qty: f64, raw_px: f64) -> (f64, f64) {
        let fill_px = self.exec.slippage_price(raw_px, qty, is_buy, None);
        let commission = self.exec.commission_for(qty, fill_px);
        if is_buy {
            self.cash -= fill_px * qty + commission;
        } else {
            self.cash += fill_px * qty - commission;
        }
        (fill_px, commission)
    }

    fn close_open(&mut self, exit_raw_px: f64, exit_bar_ts: DateTime<Utc>) {
        let Some(t) = self.open.take() else {
            return;
        };
        // Long exit = sell; short cover = buy.
        let is_buy = t.side == -1;
        let (exit_fill, exit_commission) = self.apply_cash(is_buy, t.qty, exit_raw_px);
        let gross = if t.side == 1 {
            (exit_fill - t.entry_fill_px) * t.qty
        } else {
            (t.entry_fill_px - exit_fill) * t.qty
        };
        let costs = t.entry_commission + exit_commission;
        self.trades.push(Trade {
            trade_id: self.trade_id,
            symbol: None,
            side: t.side,
            entry_ts: t.entry_ts,
            entry_price: t.entry_raw_px,
            entry_fill_price: t.entry_fill_px,
            exit_ts: Some(exit_bar_ts),
            exit_price: Some(exit_raw_px),
            exit_fill_price: Some(exit_fill),
            pnl_gross: gross,
            costs,
            pnl_net: gross - costs,
            quantity: t.qty,
            entry_metadata: None,
        });
        self.trade_id += 1;
    }

    /// Feed one bar and the orders resting/submitted for it. Returns the equity
    /// snapshot after processing. Orders are resolved in the given order.
    pub fn step(&mut self, ts: DateTime<Utc>, bar: ExecBar, orders: &[Order]) -> EquityPoint {
        self.last_close = bar.close;
        self.last_ts = Some(ts);

        // Protective bracket exit for an already-open position, evaluated before
        // this bar's new orders. Pure function of the bar → parity-safe.
        let bracket_exit = self.open.as_ref().and_then(|t| {
            t.bracket.and_then(|br| {
                let side = if t.side == 1 {
                    PositionSide::Long
                } else {
                    PositionSide::Short
                };
                resolve_bracket(side, br.take_profit, br.stop_loss, bar).map(|(_leg, px)| px)
            })
        });
        if let Some(px) = bracket_exit {
            self.close_open(px, ts);
        }

        for order in orders {
            let Some(fill) = fill_order(order.side, order.kind, bar) else {
                continue;
            };
            match &self.open {
                None => {
                    // Open a new position.
                    let is_buy = order.side == Side::Buy;
                    let (fill_px, commission) = self.apply_cash(is_buy, order.qty, fill.price);
                    self.open = Some(OpenTrade {
                        side: if is_buy { 1 } else { -1 },
                        qty: order.qty,
                        entry_raw_px: fill.price,
                        entry_fill_px: fill_px,
                        entry_commission: commission,
                        entry_ts: ts,
                        bracket: order.bracket,
                    });
                }
                Some(t) => {
                    let opposite = (t.side == 1 && order.side == Side::Sell)
                        || (t.side == -1 && order.side == Side::Buy);
                    if opposite {
                        self.close_open(fill.price, ts);
                    }
                    // same-side order while in a position: ignored (no pyramiding)
                }
            }
        }
        EquityPoint {
            ts,
            symbol: None,
            equity: self.cash + self.position() * bar.close,
            cash: self.cash,
            position: self.position(),
            close: bar.close,
        }
    }

    /// Flatten any open position at the last seen close (terminal MTM, no extra
    /// cost — matches `run_simulation`) and return the recorded trades.
    pub fn finish(mut self) -> Vec<Trade> {
        if let (Some(_), Some(ts)) = (&self.open, self.last_ts) {
            let last_close = self.last_close;
            self.close_open(last_close, ts);
        }
        self.trades
    }
}

/// Batch driver: fold [`OrderSim`] over a full OHLC series + per-bar orders.
/// `next_orders(i)` returns the orders for bar `i`. Returns `(trades, equity)`.
#[allow(clippy::too_many_arguments)]
pub fn run_order_simulation(
    timestamps: &[DateTime<Utc>],
    opens: &[f64],
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    mut next_orders: impl FnMut(usize) -> Vec<Order>,
    exec: &ExecutionModel,
) -> (Vec<Trade>, Vec<EquityPoint>) {
    let n = closes.len();
    let mut sim = OrderSim::new(exec);
    let mut equity = Vec::with_capacity(n);
    for i in 0..n {
        let bar = ExecBar {
            open: opens[i],
            high: highs[i],
            low: lows[i],
            close: closes[i],
        };
        equity.push(sim.step(timestamps[i], bar, &next_orders(i)));
    }
    let trades = sim.finish();
    (trades, equity)
}

/// Configuration for passive queue position, submission latency, and market impact.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct QueueLatencyConfig {
    /// Whole-bar latency between order submission (`t`) and eligibility (`t + latency_bars`).
    pub latency_bars: usize,
    /// Estimated quantity resting ahead of passive limit orders at the same price level.
    pub queue_depth_ahead: f64,
    /// Fraction of bar volume credited toward draining the queue at a touch fill (`0.0..=1.0`).
    pub participation_rate: f64,
    /// Optional volatility-scaled square-root market impact model applied to fills.
    pub impact: Option<MarketImpactModel>,
}

impl Default for QueueLatencyConfig {
    fn default() -> Self {
        Self {
            latency_bars: 0,
            queue_depth_ahead: 0.0,
            participation_rate: 0.25,
            impact: None,
        }
    }
}

/// Detailed fill record emitted by [`RealisticOrderSim`].
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SimulatedFill {
    pub submit_bar: usize,
    pub fill_bar: usize,
    pub side: Side,
    pub qty: f64,
    pub raw_price: f64,
    pub fill_price: f64,
    pub arrival_price: f64,
    pub commission: f64,
    pub kind: FillKind,
    pub queue_wait_bars: usize,
}

impl SimulatedFill {
    /// Convert into a [`FillRecord`] for [`crate::tca::compute_markout_tca`].
    #[must_use]
    pub const fn to_fill_record(&self) -> FillRecord {
        FillRecord {
            bar_index: self.fill_bar,
            side: self.side,
            qty: self.qty,
            fill_price: self.fill_price,
            arrival_price: self.arrival_price,
        }
    }
}

struct PendingOrder {
    order: Order,
    submit_bar: usize,
    eligible_bar: usize,
    arrival_price: f64,
    remaining_ahead: f64,
    first_touch_bar: Option<usize>,
}

/// Order simulator adding whole-bar latency, passive limit queue depletion, and market impact.
///
/// Stepping bar-by-bar via [`Self::step`] is identical to [`run_realistic_order_simulation`],
/// preserving deterministic batch/streaming parity.
pub struct RealisticOrderSim<'a> {
    exec: &'a ExecutionModel,
    cfg: QueueLatencyConfig,
    cash: f64,
    open: Option<OpenTrade>,
    pending: Vec<PendingOrder>,
    trade_id: u32,
    trades: Vec<Trade>,
    fills: Vec<SimulatedFill>,
    bar_index: usize,
    last_close: f64,
    last_ts: Option<DateTime<Utc>>,
}

impl<'a> RealisticOrderSim<'a> {
    /// Construct a new realistic order simulator.
    pub fn new(exec: &'a ExecutionModel, cfg: QueueLatencyConfig) -> Self {
        let cash = match exec {
            ExecutionModel::Simple(cm) => cm.initial_cash,
            ExecutionModel::HighFidelity { .. } => 100_000.0,
        };
        Self {
            exec,
            cfg,
            cash,
            open: None,
            pending: Vec::new(),
            trade_id: 0,
            trades: Vec::new(),
            fills: Vec::new(),
            bar_index: 0,
            last_close: 0.0,
            last_ts: None,
        }
    }

    fn position(&self) -> f64 {
        match &self.open {
            Some(t) => t.side as f64 * t.qty,
            None => 0.0,
        }
    }

    fn apply_execution(&mut self, side: Side, qty: f64, raw_px: f64) -> (f64, f64) {
        let is_buy = side == Side::Buy;
        let slip_px = self.exec.slippage_price(raw_px, qty, is_buy, None);
        let fill_px = match self.cfg.impact {
            Some(model) => model.apply(slip_px, qty, side).impacted_price,
            None => slip_px,
        };
        let commission = self.exec.commission_for(qty, fill_px);
        if is_buy {
            self.cash -= fill_px * qty + commission;
        } else {
            self.cash += fill_px * qty - commission;
        }
        (fill_px, commission)
    }

    fn close_open(&mut self, exit_raw_px: f64, exit_bar_ts: DateTime<Utc>) -> (f64, f64) {
        let Some(t) = self.open.take() else {
            return (0.0, 0.0);
        };
        let exit_side = if t.side == 1 { Side::Sell } else { Side::Buy };
        let (exit_fill, exit_commission) = self.apply_execution(exit_side, t.qty, exit_raw_px);
        let gross = if t.side == 1 {
            (exit_fill - t.entry_fill_px) * t.qty
        } else {
            (t.entry_fill_px - exit_fill) * t.qty
        };
        let costs = t.entry_commission + exit_commission;
        self.trades.push(Trade {
            trade_id: self.trade_id,
            symbol: None,
            side: t.side,
            entry_ts: t.entry_ts,
            entry_price: t.entry_raw_px,
            entry_fill_price: t.entry_fill_px,
            exit_ts: Some(exit_bar_ts),
            exit_price: Some(exit_raw_px),
            exit_fill_price: Some(exit_fill),
            pnl_gross: gross,
            costs,
            pnl_net: gross - costs,
            quantity: t.qty,
            entry_metadata: None,
        });
        self.trade_id += 1;
        (exit_fill, exit_commission)
    }

    /// Process one bar, enqueue newly submitted orders, and attempt fills on eligible resting orders.
    pub fn step(
        &mut self,
        ts: DateTime<Utc>,
        bar: ExecBar,
        volume: f64,
        orders: &[Order],
    ) -> (EquityPoint, Vec<SimulatedFill>) {
        let cur_bar = self.bar_index;
        self.bar_index += 1;
        self.last_close = bar.close;
        self.last_ts = Some(ts);

        let mut bar_fills = Vec::new();

        // Protective bracket check (same pessimistic stop-before-target rule as OrderSim).
        let bracket_info = self.open.as_ref().and_then(|t| {
            t.bracket.and_then(|br| {
                let side = if t.side == 1 {
                    PositionSide::Long
                } else {
                    PositionSide::Short
                };
                resolve_bracket(side, br.take_profit, br.stop_loss, bar)
                    .map(|(_leg, px)| (t.side, t.qty, px))
            })
        });
        if let Some((pos_side, qty, px)) = bracket_info {
            let exit_side = if pos_side == 1 { Side::Sell } else { Side::Buy };
            let (fill_px, commission) = self.close_open(px, ts);
            let sf = SimulatedFill {
                submit_bar: cur_bar,
                fill_bar: cur_bar,
                side: exit_side,
                qty,
                raw_price: px,
                fill_price: fill_px,
                arrival_price: px,
                commission,
                kind: FillKind::Stop,
                queue_wait_bars: 0,
            };
            self.fills.push(sf);
            bar_fills.push(sf);
        }

        // Enqueue newly submitted orders with configured latency.
        for &order in orders {
            let queue_ahead = match order.kind {
                OrderType::Limit { .. } => self.cfg.queue_depth_ahead.max(0.0),
                _ => 0.0,
            };
            self.pending.push(PendingOrder {
                order,
                submit_bar: cur_bar,
                eligible_bar: cur_bar.saturating_add(self.cfg.latency_bars),
                arrival_price: bar.open,
                remaining_ahead: queue_ahead,
                first_touch_bar: None,
            });
        }

        let effective_vol = volume.max(0.0) * self.cfg.participation_rate.clamp(0.0, 1.0);
        let pending = std::mem::take(&mut self.pending);
        let mut still_pending = Vec::new();

        for mut po in pending {
            if cur_bar < po.eligible_bar {
                still_pending.push(po);
                continue;
            }
            let Some(fill) = fill_order(po.order.side, po.order.kind, bar) else {
                still_pending.push(po);
                continue;
            };

            // Conservative touch-vs-through queue model for passive Limit orders.
            if let OrderType::Limit { price } = po.order.kind
                && po.remaining_ahead > 0.0
            {
                let traded_through = match po.order.side {
                    Side::Buy => bar.low < price,
                    Side::Sell => bar.high > price,
                };
                if !traded_through {
                    let touch_bar = *po.first_touch_bar.get_or_insert(cur_bar);
                    if effective_vol < po.remaining_ahead {
                        po.remaining_ahead -= effective_vol;
                        still_pending.push(po);
                        continue;
                    }
                    let _ = touch_bar;
                    po.remaining_ahead = 0.0;
                }
            }

            let wait = cur_bar.saturating_sub(po.first_touch_bar.unwrap_or(po.submit_bar));
            match &self.open {
                None => {
                    let (fill_px, commission) =
                        self.apply_execution(po.order.side, po.order.qty, fill.price);
                    let is_buy = po.order.side == Side::Buy;
                    self.open = Some(OpenTrade {
                        side: if is_buy { 1 } else { -1 },
                        qty: po.order.qty,
                        entry_raw_px: fill.price,
                        entry_fill_px: fill_px,
                        entry_commission: commission,
                        entry_ts: ts,
                        bracket: po.order.bracket,
                    });
                    let sf = SimulatedFill {
                        submit_bar: po.submit_bar,
                        fill_bar: cur_bar,
                        side: po.order.side,
                        qty: po.order.qty,
                        raw_price: fill.price,
                        fill_price: fill_px,
                        arrival_price: po.arrival_price,
                        commission,
                        kind: fill.kind,
                        queue_wait_bars: wait,
                    };
                    self.fills.push(sf);
                    bar_fills.push(sf);
                }
                Some(t) => {
                    let opposite = (t.side == 1 && po.order.side == Side::Sell)
                        || (t.side == -1 && po.order.side == Side::Buy);
                    if opposite {
                        let qty = t.qty;
                        let (fill_px, commission) = self.close_open(fill.price, ts);
                        let sf = SimulatedFill {
                            submit_bar: po.submit_bar,
                            fill_bar: cur_bar,
                            side: po.order.side,
                            qty,
                            raw_price: fill.price,
                            fill_price: fill_px,
                            arrival_price: po.arrival_price,
                            commission,
                            kind: fill.kind,
                            queue_wait_bars: wait,
                        };
                        self.fills.push(sf);
                        bar_fills.push(sf);
                    }
                    // Same-side order while already in position is dropped (no pyramiding).
                }
            }
        }
        self.pending = still_pending;

        let eq = EquityPoint {
            ts,
            symbol: None,
            equity: self.cash + self.position() * bar.close,
            cash: self.cash,
            position: self.position(),
            close: bar.close,
        };
        (eq, bar_fills)
    }

    /// Flatten any open position at the final close and return `(trades, fills)`.
    pub fn finish(mut self) -> (Vec<Trade>, Vec<SimulatedFill>) {
        if let (Some(_), Some(ts)) = (&self.open, self.last_ts) {
            let last_close = self.last_close;
            self.close_open(last_close, ts);
        }
        (self.trades, self.fills)
    }
}

/// Batch driver over [`RealisticOrderSim`].
#[allow(clippy::too_many_arguments)]
pub fn run_realistic_order_simulation(
    timestamps: &[DateTime<Utc>],
    opens: &[f64],
    highs: &[f64],
    lows: &[f64],
    closes: &[f64],
    volumes: &[f64],
    mut next_orders: impl FnMut(usize) -> Vec<Order>,
    exec: &ExecutionModel,
    cfg: QueueLatencyConfig,
) -> (Vec<Trade>, Vec<EquityPoint>, Vec<SimulatedFill>) {
    let n = closes.len();
    let mut sim = RealisticOrderSim::new(exec, cfg);
    let mut equity = Vec::with_capacity(n);
    for i in 0..n {
        let bar = ExecBar {
            open: opens[i],
            high: highs[i],
            low: lows[i],
            close: closes[i],
        };
        let vol = volumes.get(i).copied().unwrap_or(0.0);
        let (eq, _fills) = sim.step(timestamps[i], bar, vol, &next_orders(i));
        equity.push(eq);
    }
    let (trades, fills) = sim.finish();
    (trades, equity, fills)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CostModel;
    use crate::orders::OrderType;

    fn ts(i: i64) -> DateTime<Utc> {
        DateTime::<Utc>::from_timestamp(1_700_000_000 + i * 3600, 0).unwrap()
    }

    fn zero_cost() -> ExecutionModel {
        ExecutionModel::Simple(CostModel {
            commission_bps: 0.0,
            slippage_bps: 0.0,
            initial_cash: 100_000.0,
        })
    }

    // (open, high, low, close) bars.
    const BARS: &[(f64, f64, f64, f64)] = &[
        (100.0, 101.0, 99.0, 100.5),
        (100.5, 103.0, 100.0, 102.0), // limit buy @ 100 could fill (low 100)
        (102.0, 105.0, 101.0, 104.0),
        (104.0, 106.0, 98.0, 99.0), // sell stop / exit territory
        (99.0, 100.0, 97.0, 98.0),
    ];

    fn series() -> (Vec<DateTime<Utc>>, Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
        let t: Vec<_> = (0..BARS.len() as i64).map(ts).collect();
        let o = BARS.iter().map(|b| b.0).collect();
        let h = BARS.iter().map(|b| b.1).collect();
        let l = BARS.iter().map(|b| b.2).collect();
        let c = BARS.iter().map(|b| b.3).collect();
        (t, o, h, l, c)
    }

    #[test]
    fn market_open_then_opposite_close_records_trade() {
        let (t, o, h, l, c) = series();
        let exec = zero_cost();
        // Buy market at bar 0 (fills at open 100), sell market at bar 3 (open 104).
        let orders = |i: usize| match i {
            0 => vec![Order::new(Side::Buy, OrderType::Market, 10.0)],
            3 => vec![Order::new(Side::Sell, OrderType::Market, 10.0)],
            _ => vec![],
        };
        let (trades, equity) = run_order_simulation(&t, &o, &h, &l, &c, orders, &exec);
        assert_eq!(trades.len(), 1);
        let tr = &trades[0];
        assert_eq!(tr.side, 1);
        assert_eq!(tr.entry_fill_price, 100.0);
        assert_eq!(tr.exit_fill_price, Some(104.0));
        assert!((tr.pnl_net - 40.0).abs() < 1e-9); // (104-100)*10
        assert_eq!(equity.len(), 5);
    }

    #[test]
    fn limit_buy_fills_at_limit_when_touched() {
        let (t, o, h, l, c) = series();
        let exec = zero_cost();
        // Resting limit buy @ 100 submitted each bar until filled; bar 1 low=100 fills.
        let orders = |_i: usize| {
            vec![Order::new(
                Side::Buy,
                OrderType::Limit { price: 100.0 },
                5.0,
            )]
        };
        let (trades, _eq) = run_order_simulation(&t, &o, &h, &l, &c, orders, &exec);
        // Opens at bar 0 (open 100 <= limit -> fills at open 100), never a same-side
        // add after; terminal flatten closes it -> exactly one trade.
        assert_eq!(trades.len(), 1);
        assert_eq!(trades[0].entry_fill_price, 100.0);
    }

    #[test]
    fn bracket_stop_loss_closes_position() {
        let (t, o, h, l, c) = series();
        let exec = zero_cost();
        // Buy market bar 0 @ open 100, bracket tp=110 / sl=99.5. sl is first
        // touched on bar 3 (low 98) -> exit at 99.5.
        let orders = |i: usize| match i {
            0 => vec![Order::with_bracket(
                Side::Buy,
                OrderType::Market,
                10.0,
                110.0,
                99.5,
            )],
            _ => vec![],
        };
        let (trades, _eq) = run_order_simulation(&t, &o, &h, &l, &c, orders, &exec);
        assert_eq!(trades.len(), 1);
        let tr = &trades[0];
        assert_eq!(tr.exit_price, Some(99.5));
        assert_eq!(tr.exit_ts, Some(ts(3)));
        assert!((tr.pnl_net - (-5.0)).abs() < 1e-9); // (99.5-100)*10
    }

    #[test]
    fn bracket_take_profit_closes_position() {
        let (t, o, h, l, c) = series();
        let exec = zero_cost();
        // Buy market bar 0 @ 100, bracket tp=104.5 / sl=95. tp touched bar 2 (high 105).
        let orders = |i: usize| match i {
            0 => vec![Order::with_bracket(
                Side::Buy,
                OrderType::Market,
                10.0,
                104.5,
                95.0,
            )],
            _ => vec![],
        };
        let (trades, _eq) = run_order_simulation(&t, &o, &h, &l, &c, orders, &exec);
        assert_eq!(trades.len(), 1);
        let tr = &trades[0];
        assert_eq!(tr.exit_price, Some(104.5));
        assert_eq!(tr.exit_ts, Some(ts(2)));
        assert!((tr.pnl_net - 45.0).abs() < 1e-9); // (104.5-100)*10
    }

    #[test]
    fn bracket_same_bar_double_touch_is_pessimistic() {
        let (t, o, h, l, c) = series();
        let exec = zero_cost();
        // Buy market bar 2 @ open 102, bracket tp=105.5 / sl=99.5. Bar 3 touches
        // BOTH (high 106 >= tp, low 98 <= sl) -> stop-loss wins (pessimistic).
        let orders = |i: usize| match i {
            2 => vec![Order::with_bracket(
                Side::Buy,
                OrderType::Market,
                10.0,
                105.5,
                99.5,
            )],
            _ => vec![],
        };
        let (trades, _eq) = run_order_simulation(&t, &o, &h, &l, &c, orders, &exec);
        assert_eq!(trades.len(), 1);
        let tr = &trades[0];
        assert_eq!(tr.exit_price, Some(99.5)); // SL, not TP
        assert_eq!(tr.exit_ts, Some(ts(3)));
        assert!((tr.pnl_net - (-25.0)).abs() < 1e-9); // (99.5-102)*10
    }

    #[test]
    fn bracket_exit_fold_stream_parity() {
        let (t, o, h, l, c) = series();
        let exec = zero_cost();
        let orders_vec: Vec<Vec<Order>> = (0..BARS.len())
            .map(|i| match i {
                0 => vec![Order::with_bracket(
                    Side::Buy,
                    OrderType::Market,
                    7.0,
                    110.0,
                    99.5,
                )],
                _ => vec![],
            })
            .collect();

        let (batch_trades, batch_eq) =
            run_order_simulation(&t, &o, &h, &l, &c, |i| orders_vec[i].clone(), &exec);

        let mut sim = OrderSim::new(&exec);
        let mut stream_eq = Vec::new();
        for i in 0..BARS.len() {
            let bar = ExecBar {
                open: o[i],
                high: h[i],
                low: l[i],
                close: c[i],
            };
            stream_eq.push(sim.step(t[i], bar, &orders_vec[i]));
        }
        let stream_trades = sim.finish();

        assert_eq!(batch_eq, stream_eq);
        assert_eq!(batch_trades.len(), 1);
        assert_eq!(batch_trades.len(), stream_trades.len());
        for (a, b) in batch_trades.iter().zip(stream_trades.iter()) {
            assert_eq!(a.pnl_net, b.pnl_net);
            assert_eq!(a.exit_price, b.exit_price);
            assert_eq!(a.exit_ts, b.exit_ts);
        }
    }

    #[test]
    fn fold_equals_incremental_stepping_parity() {
        let (t, o, h, l, c) = series();
        let exec = zero_cost();
        let orders_vec: Vec<Vec<Order>> = (0..BARS.len())
            .map(|i| match i {
                0 => vec![Order::new(Side::Buy, OrderType::Market, 7.0)],
                3 => vec![Order::new(Side::Sell, OrderType::Market, 7.0)],
                _ => vec![],
            })
            .collect();

        // Batch fold.
        let (batch_trades, batch_eq) =
            run_order_simulation(&t, &o, &h, &l, &c, |i| orders_vec[i].clone(), &exec);

        // Manual incremental stepping through the same core.
        let mut sim = OrderSim::new(&exec);
        let mut stream_eq = Vec::new();
        for i in 0..BARS.len() {
            let bar = ExecBar {
                open: o[i],
                high: h[i],
                low: l[i],
                close: c[i],
            };
            stream_eq.push(sim.step(t[i], bar, &orders_vec[i]));
        }
        let stream_trades = sim.finish();

        assert_eq!(batch_eq, stream_eq);
        assert_eq!(batch_trades.len(), stream_trades.len());
        for (a, b) in batch_trades.iter().zip(stream_trades.iter()) {
            assert_eq!(a.pnl_net, b.pnl_net);
            assert_eq!(a.entry_fill_price, b.entry_fill_price);
            assert_eq!(a.exit_fill_price, b.exit_fill_price);
        }
    }

    #[test]
    fn latency_delays_market_fill_and_matches_streaming_parity() {
        let (t, o, h, l, c) = series();
        let vols = vec![100.0; BARS.len()];
        let exec = zero_cost();
        let cfg = QueueLatencyConfig {
            latency_bars: 2,
            queue_depth_ahead: 0.0,
            participation_rate: 1.0,
            impact: None,
        };
        let orders_vec: Vec<Vec<Order>> = (0..BARS.len())
            .map(|i| match i {
                0 => vec![Order::new(Side::Buy, OrderType::Market, 5.0)],
                _ => vec![],
            })
            .collect();
        let (bt, beq, bf) = run_realistic_order_simulation(
            &t,
            &o,
            &h,
            &l,
            &c,
            &vols,
            |i| orders_vec[i].clone(),
            &exec,
            cfg,
        );
        assert_eq!(bf.len(), 1);
        assert_eq!(bf[0].submit_bar, 0);
        assert_eq!(bf[0].fill_bar, 2);
        assert_eq!(bf[0].raw_price, o[2]); // fills at bar 2 open (102.0)

        let mut sim = RealisticOrderSim::new(&exec, cfg);
        let mut seq = Vec::new();
        for i in 0..BARS.len() {
            let bar = ExecBar {
                open: o[i],
                high: h[i],
                low: l[i],
                close: c[i],
            };
            seq.push(sim.step(t[i], bar, vols[i], &orders_vec[i]).0);
        }
        let (st, sf) = sim.finish();
        assert_eq!(beq, seq);
        assert_eq!(bf, sf);
        assert_eq!(bt.len(), st.len());
    }

    #[test]
    fn passive_limit_waits_for_queue_depletion_on_touch() {
        let t: Vec<_> = (0..3).map(ts).collect();
        // Every bar touches 100.0 without trading through (low == 100.0).
        let o = [101.0, 101.0, 101.0];
        let h = [102.0, 102.0, 102.0];
        let l = [100.0, 100.0, 100.0];
        let c = [101.0, 101.0, 101.0];
        let vols = [50.0, 50.0, 50.0];
        let cfg = QueueLatencyConfig {
            latency_bars: 0,
            queue_depth_ahead: 100.0,
            participation_rate: 1.0, // 50 vol/bar -> bar 0 leaves 50 ahead, bar 1 fills!
            impact: None,
        };
        let exec = zero_cost();
        let (_trades, _eq, fills) = run_realistic_order_simulation(
            &t,
            &o,
            &h,
            &l,
            &c,
            &vols,
            |i| {
                if i == 0 {
                    vec![Order::new(
                        Side::Buy,
                        OrderType::Limit { price: 100.0 },
                        10.0,
                    )]
                } else {
                    vec![]
                }
            },
            &exec,
            cfg,
        );
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].fill_bar, 1);
        assert_eq!(fills[0].queue_wait_bars, 1);
    }
}
