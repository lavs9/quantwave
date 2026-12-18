//! Native O(1) TA-Lib statistics: STDDEV, VAR, LINEARREG family, BETA, CORREL, TSF.

use crate::indicators::incremental::rolling_variance::RollingVariance;
use crate::traits::Next;
use crate::utils::RingBuffer;

/// Fixed-length sliding window with a numerically stable variance accumulator
/// (see [`RollingVariance`] — quantwave-qkft).
#[derive(Debug, Clone)]
struct RollingWindow {
    acc: RollingVariance,
}

impl RollingWindow {
    fn new(period: usize) -> Self {
        Self {
            acc: RollingVariance::new(period),
        }
    }

    fn push(&mut self, v: f64) -> bool {
        self.acc.push(v)
    }
}

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaSTDDEV {
    pub timeperiod: usize,
    pub nbdev: f64,
    inner: RollingWindow,
}

impl TaSTDDEV {
    pub fn new(timeperiod: usize, nbdev: f64) -> Self {
        Self {
            timeperiod,
            nbdev,
            inner: RollingWindow::new(timeperiod),
        }
    }
}

impl Next<f64> for TaSTDDEV {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        if !self.inner.push(input) {
            return f64::NAN;
        }
        self.inner.acc.stddev() * self.nbdev
    }
}

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaVAR {
    pub timeperiod: usize,
    pub nbdev: f64,
    inner: RollingWindow,
}

impl TaVAR {
    pub fn new(timeperiod: usize, nbdev: f64) -> Self {
        Self {
            timeperiod,
            nbdev,
            inner: RollingWindow::new(timeperiod),
        }
    }
}

impl Next<f64> for TaVAR {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        if !self.inner.push(input) {
            return f64::NAN;
        }
        // NOTE: `nbdev` is deliberately unused here — TA-Lib's VAR ignores it
        // too, and the batch oracle agrees. Behaviour preserved from before the
        // quantwave-qkft accumulator swap.
        self.inner.acc.variance()
    }
}

#[derive(Debug, Clone)]
struct LinRegCore {
    period: usize,
    buf: RingBuffer<f64>,
    origin: f64,
    sum_d: f64,
    sum_xd: f64,
    since_refresh: usize,
    x_bar: f64,
    denom: f64,
}

impl LinRegCore {
    fn new(period: usize) -> Self {
        let p = period.max(1);
        let p_f = p as f64;
        let x_bar = 0.5 * (p_f - 1.0);
        let denom = p_f * (p_f * p_f - 1.0) / 12.0;
        Self {
            period: p,
            buf: RingBuffer::with_capacity(p),
            origin: 0.0,
            sum_d: 0.0,
            sum_xd: 0.0,
            since_refresh: 0,
            x_bar,
            denom,
        }
    }

    #[inline]
    fn push(&mut self, v: f64) -> Option<(f64, f64)> {
        if self.buf.len() == self.period {
            if let Some(old) = self.buf.pop_front() {
                let d_old = old - self.origin;
                let rest = self.sum_d - d_old;
                let d_new = v - self.origin;
                self.sum_d = rest + d_new;
                self.sum_xd = (self.sum_xd - rest) + (self.period as f64 - 1.0) * d_new;
            }
            self.buf.push_back(v);
            self.since_refresh += 1;
            if self.since_refresh >= self.period {
                self.refresh();
            }
        } else {
            let idx = self.buf.len() as f64;
            self.buf.push_back(v);
            let d = v - self.origin;
            self.sum_d += d;
            self.sum_xd += idx * d;
            if self.buf.len() < self.period {
                return None;
            }
            self.refresh();
        }

        if self.period <= 1 || self.denom <= 0.0 {
            return Some((0.0, self.origin + self.sum_d / self.period as f64));
        }
        let p_f = self.period as f64;
        let slope = (self.sum_xd - self.x_bar * self.sum_d) / self.denom;
        let intercept = self.origin + (self.sum_d / p_f) - slope * self.x_bar;
        Some((slope, intercept))
    }

    fn refresh(&mut self) {
        self.since_refresh = 0;
        let n = self.buf.len();
        if n == 0 {
            self.origin = 0.0;
            self.sum_d = 0.0;
            self.sum_xd = 0.0;
            return;
        }
        let mut total = 0.0;
        for &x in self.buf.iter() {
            total += x;
        }
        let k = total / n as f64;
        let mut sd = 0.0;
        let mut sxd = 0.0;
        for (i, &x) in self.buf.iter().enumerate() {
            let d = x - k;
            sd += d;
            sxd += (i as f64) * d;
        }
        self.origin = k;
        self.sum_d = sd;
        self.sum_xd = sxd;
    }
}

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaLINEARREG {
    pub timeperiod: usize,
    core: LinRegCore,
}

impl TaLINEARREG {
    pub fn new(timeperiod: usize) -> Self {
        Self {
            timeperiod,
            core: LinRegCore::new(timeperiod),
        }
    }
}

impl Next<f64> for TaLINEARREG {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        let Some((slope, intercept)) = self.core.push(input) else {
            return f64::NAN;
        };
        let x = (self.timeperiod - 1) as f64;
        intercept + slope * x
    }
}

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaLINEARREG_SLOPE {
    pub timeperiod: usize,
    core: LinRegCore,
}

impl TaLINEARREG_SLOPE {
    pub fn new(timeperiod: usize) -> Self {
        Self {
            timeperiod,
            core: LinRegCore::new(timeperiod),
        }
    }
}

impl Next<f64> for TaLINEARREG_SLOPE {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        match self.core.push(input) {
            Some((slope, _)) => slope,
            None => f64::NAN,
        }
    }
}

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaLINEARREG_INTERCEPT {
    pub timeperiod: usize,
    core: LinRegCore,
}

impl TaLINEARREG_INTERCEPT {
    pub fn new(timeperiod: usize) -> Self {
        Self {
            timeperiod,
            core: LinRegCore::new(timeperiod),
        }
    }
}

impl Next<f64> for TaLINEARREG_INTERCEPT {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        match self.core.push(input) {
            Some((_, intercept)) => intercept,
            None => f64::NAN,
        }
    }
}

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaLINEARREG_ANGLE {
    pub timeperiod: usize,
    core: LinRegCore,
}

impl TaLINEARREG_ANGLE {
    pub fn new(timeperiod: usize) -> Self {
        Self {
            timeperiod,
            core: LinRegCore::new(timeperiod),
        }
    }
}

impl Next<f64> for TaLINEARREG_ANGLE {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        match self.core.push(input) {
            Some((slope, _)) => slope.atan().to_degrees(),
            None => f64::NAN,
        }
    }
}

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaTSF {
    pub timeperiod: usize,
    core: LinRegCore,
}

impl TaTSF {
    pub fn new(timeperiod: usize) -> Self {
        Self {
            timeperiod,
            core: LinRegCore::new(timeperiod),
        }
    }
}

impl Next<f64> for TaTSF {
    type Output = f64;

    fn next(&mut self, input: f64) -> Self::Output {
        let Some((slope, intercept)) = self.core.push(input) else {
            return f64::NAN;
        };
        intercept + slope * self.timeperiod as f64
    }
}

#[derive(Debug, Clone)]
struct DualWindow {
    period: usize,
    xs: RingBuffer<f64>,
    ys: RingBuffer<f64>,
}

impl DualWindow {
    fn new(period: usize) -> Self {
        Self {
            period,
            xs: RingBuffer::with_capacity(period),
            ys: RingBuffer::with_capacity(period),
        }
    }

    fn push(&mut self, x: f64, y: f64) -> bool {
        if self.xs.len() >= self.period {
            let _ = self.xs.pop_front();
            let _ = self.ys.pop_front();
        }
        self.xs.push_back(x);
        self.ys.push_back(y);
        self.xs.len() >= self.period
    }

    fn xs_values(&self) -> Vec<f64> {
        self.xs.iter().cloned().collect()
    }

    fn ys_values(&self) -> Vec<f64> {
        self.ys.iter().cloned().collect()
    }
}

#[inline]
fn correl_beta(xs: &[f64], ys: &[f64]) -> (f64, f64) {
    let n = xs.len() as f64;
    let mut sum_x = 0.0;
    let mut sum_y = 0.0;
    let mut sum_x2 = 0.0;
    let mut sum_y2 = 0.0;
    let mut sum_xy = 0.0;
    for i in 0..xs.len() {
        let x = xs[i];
        let y = ys[i];
        sum_x += x;
        sum_y += y;
        sum_x2 += x * x;
        sum_y2 += y * y;
        sum_xy += x * y;
    }
    let cov = n.mul_add(sum_xy, -sum_x * sum_y);
    let var_x = n.mul_add(sum_x2, -sum_x * sum_x);
    let var_y = n.mul_add(sum_y2, -sum_y * sum_y);
    if var_x == 0.0 || var_y == 0.0 {
        return (f64::NAN, f64::NAN);
    }
    let correl = cov / (var_x.sqrt() * var_y.sqrt());
    // Linear regression Y = alpha + beta * X  =>  beta = cov(X,Y) / var(X).
    let beta = cov / var_x;
    (correl, beta)
}

#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaCORREL {
    pub timeperiod: usize,
    inner: DualWindow,
}

impl TaCORREL {
    pub fn new(timeperiod: usize) -> Self {
        Self {
            timeperiod,
            inner: DualWindow::new(timeperiod),
        }
    }
}

impl Next<(f64, f64)> for TaCORREL {
    type Output = f64;

    fn next(&mut self, (x, y): (f64, f64)) -> Self::Output {
        if !self.inner.push(x, y) {
            return f64::NAN;
        }
        correl_beta(&self.inner.xs_values(), &self.inner.ys_values()).0
    }
}

/// Beta on percentage returns of two series (TA-Lib `statistic::beta`).
#[derive(Debug, Clone)]
#[allow(non_camel_case_types)]
pub struct TaBETA {
    pub timeperiod: usize,
    prev0: Option<f64>,
    prev1: Option<f64>,
    rx: RingBuffer<f64>,
    ry: RingBuffer<f64>,
    sx: f64,
    sy: f64,
    sxx: f64,
    sxy: f64,
}

impl TaBETA {
    pub fn new(timeperiod: usize) -> Self {
        Self {
            timeperiod,
            prev0: None,
            prev1: None,
            rx: RingBuffer::with_capacity(timeperiod),
            ry: RingBuffer::with_capacity(timeperiod),
            sx: 0.0,
            sy: 0.0,
            sxx: 0.0,
            sxy: 0.0,
        }
    }

    fn push_return(&mut self, x: f64, y: f64) -> Option<f64> {
        let p = self.timeperiod;
        if self.rx.len() >= p
            && let (Some(ox), Some(oy)) = (self.rx.pop_front(), self.ry.pop_front())
        {
            self.sx -= ox;
            self.sy -= oy;
            self.sxx -= ox * ox;
            self.sxy -= ox * oy;
        }
        self.rx.push_back(x);
        self.ry.push_back(y);
        self.sx += x;
        self.sy += y;
        self.sxx += x * x;
        self.sxy += x * y;
        // If accumulators are contaminated by NaN, attempt self-heal from the ring buffer
        // so that once the NaN ages out of the rolling window, beta recovers.
        if self.sx.is_nan() || self.sy.is_nan() || self.sxx.is_nan() || self.sxy.is_nan() {
            self.sx = self.rx.iter().copied().sum();
            self.sy = self.ry.iter().copied().sum();
            self.sxx = self.rx.iter().map(|&v| v * v).sum();
            self.sxy = self
                .rx
                .iter()
                .zip(self.ry.iter())
                .map(|(&a, &b)| a * b)
                .sum();
        }
        if self.rx.len() < p {
            return None;
        }
        let n = p as f64;
        let denom = n * self.sxx - self.sx * self.sx;
        Some(if denom > 0.0 {
            (n * self.sxy - self.sx * self.sy) / denom
        } else {
            0.0
        })
    }
}

impl Next<(f64, f64)> for TaBETA {
    type Output = f64;

    fn next(&mut self, (v0, v1): (f64, f64)) -> Self::Output {
        let (Some(p0), Some(p1)) = (self.prev0, self.prev1) else {
            self.prev0 = Some(v0);
            self.prev1 = Some(v1);
            return f64::NAN;
        };
        self.prev0 = Some(v0);
        self.prev1 = Some(v1);
        if p0 == 0.0 || p1 == 0.0 || v0.is_nan() || v1.is_nan() || p0.is_nan() || p1.is_nan() {
            self.push_return(f64::NAN, f64::NAN);
            return f64::NAN;
        }
        let rx = (v0 - p0) / p0;
        let ry = (v1 - p1) / p1;
        self.push_return(rx, ry).unwrap_or(f64::NAN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_utils::{
        assert_bitwise_batch_streaming_parity, log_price_series, reference_stddev,
    };
    use proptest::prelude::*;

    // ---- quantwave-qkft: numerical stability of the stddev accumulator ------

    /// The failing case from quantwave-qkft: on log-price the one-pass
    /// `E[X²] - E[X]²` form disagreed with a two-pass reference by ~1e-6
    /// relative, blowing a strict 1e-7 parity gate. TaSTDDEV must now clear it
    /// by orders of magnitude.
    #[test]
    fn ta_stddev_matches_two_pass_reference_on_log_price() {
        let period = 20;
        let data = log_price_series(600);
        let mut ind = TaSTDDEV::new(period, 1.0);
        let mut worst: f64 = 0.0;
        for (i, &x) in data.iter().enumerate() {
            let got = ind.next(x);
            if got.is_nan() {
                continue;
            }
            let reference = reference_stddev(&data[i + 1 - period..=i]);
            assert!(reference > 0.0);
            worst = worst.max(((got - reference) / reference).abs());
        }
        assert!(
            worst < 1e-7,
            "TaSTDDEV vs two-pass reference on log-price: {worst:e} (gate 1e-7)"
        );
        // Not just inside the gate — at reference precision.
        assert!(worst < 1e-12, "expected ~1e-15 precision, got {worst:e}");
    }

    #[test]
    fn ta_var_matches_two_pass_reference_on_log_price() {
        let period = 20;
        let data = log_price_series(600);
        let mut ind = TaVAR::new(period, 1.0);
        let mut worst: f64 = 0.0;
        for (i, &x) in data.iter().enumerate() {
            let got = ind.next(x);
            if got.is_nan() {
                continue;
            }
            let s = reference_stddev(&data[i + 1 - period..=i]);
            let reference = s * s;
            assert!(reference > 0.0);
            worst = worst.max(((got - reference) / reference).abs());
        }
        assert!(worst < 1e-12, "TaVAR vs reference on log-price: {worst:e}");
    }

    /// Batch and streaming must stay bit-identical: the accumulator's periodic
    /// exact refresh is driven by bar index only, never by data or by how the
    /// series was chunked.
    #[test]
    fn ta_stddev_batch_streaming_bitwise_parity() {
        let data = log_price_series(500);
        assert_bitwise_batch_streaming_parity(&data, || TaSTDDEV::new(20, 2.0));
        assert_bitwise_batch_streaming_parity(&data, || TaVAR::new(14, 1.0));
        let prices: Vec<f64> = (0..500)
            .map(|i| 2980.0 + (i as f64 * 0.31).sin() * 40.0)
            .collect();
        assert_bitwise_batch_streaming_parity(&prices, || TaSTDDEV::new(20, 2.0));
        assert_bitwise_batch_streaming_parity(&prices, || TaVAR::new(14, 1.0));
    }

    /// The LINEARREG family shares the same rolling window; make sure swapping
    /// the accumulator underneath did not disturb it.
    #[test]
    fn linreg_family_batch_streaming_bitwise_parity() {
        let data = log_price_series(400);
        assert_bitwise_batch_streaming_parity(&data, || TaLINEARREG::new(14));
        assert_bitwise_batch_streaming_parity(&data, || TaLINEARREG_SLOPE::new(14));
        assert_bitwise_batch_streaming_parity(&data, || TaLINEARREG_INTERCEPT::new(14));
        assert_bitwise_batch_streaming_parity(&data, || TaLINEARREG_ANGLE::new(14));
        assert_bitwise_batch_streaming_parity(&data, || TaTSF::new(14));
    }

    #[test]
    fn test_ta_beta_recovers_after_nan() {
        let period = 5;
        let mut beta = TaBETA::new(period);
        // Feed valid series
        for i in 1..=10 {
            beta.next((i as f64 * 10.0, i as f64 * 15.0));
        }
        // Poison with a single NaN
        let nan_out = beta.next((110.0, f64::NAN));
        assert!(nan_out.is_nan());

        // For the next `period` bars, output should be NaN
        for i in 12..12 + period {
            beta.next((i as f64 * 10.0, i as f64 * 15.0));
        }

        // Once the NaN has aged out of the rolling window, it must recover to finite
        let recovered = beta.next((200.0, 300.0));
        assert!(
            !recovered.is_nan(),
            "Beta must recover once NaN ages out of rolling window, got {recovered}"
        );
        approx::assert_relative_eq!(recovered, 1.0, epsilon = 1e-4);
    }

    proptest! {
        #[test]
        fn test_ta_beta_parity(
            x in prop::collection::vec(1.0..100.0, 15..100),
            y in prop::collection::vec(1.0..100.0, 15..100)
        ) {
            let len = x.len().min(y.len());
            let period = 14;
            let mut ind = TaBETA::new(period);
            let streaming: Vec<f64> = (0..len).map(|i| ind.next((x[i], y[i]))).collect();
            let batch = talib_rs::statistic::beta(&x[..len], &y[..len], period)
                .unwrap_or_else(|_| vec![f64::NAN; len]);
            for (s, b) in streaming.iter().zip(batch.iter()) {
                if s.is_nan() { assert!(b.is_nan()); }
                else if !b.is_nan() { approx::assert_relative_eq!(s, b, epsilon = 1e-5); }
            }
        }
        #[test]
        fn test_ta_stddev_parity(input in prop::collection::vec(0.1..100.0, 1..100)) {
            let period = 10;
            let nbdev = 1.0;
            let mut s = TaSTDDEV::new(period, nbdev);
            let streaming: Vec<f64> = input.iter().map(|&x| s.next(x)).collect();
            let batch = talib_rs::statistic::stddev(&input, period, nbdev)
                .unwrap_or_else(|_| vec![f64::NAN; input.len()]);
            for (a, b) in streaming.iter().zip(batch.iter()) {
                if a.is_nan() { assert!(b.is_nan()); }
                else { approx::assert_relative_eq!(a, b, epsilon = 1e-6); }
            }
        }

        #[test]
        fn test_ta_linearreg_parity(input in prop::collection::vec(0.1..100.0, 1..100)) {
            let period = 10;
            let mut s = TaLINEARREG::new(period);
            let streaming: Vec<f64> = input.iter().map(|&x| s.next(x)).collect();
            let batch = talib_rs::statistic::linearreg(&input, period)
                .unwrap_or_else(|_| vec![f64::NAN; input.len()]);
            for (a, b) in streaming.iter().zip(batch.iter()) {
                if a.is_nan() { assert!(b.is_nan()); }
                else { approx::assert_relative_eq!(a, b, epsilon = 1e-6); }
            }
        }

        #[test]
        fn test_ta_correl_parity(
            x in prop::collection::vec(0.1..100.0, 1..100),
            y in prop::collection::vec(0.1..100.0, 1..100)
        ) {
            let len = x.len().min(y.len());
            let period = 10;
            let mut s = TaCORREL::new(period);
            let streaming: Vec<f64> = (0..len).map(|i| s.next((x[i], y[i]))).collect();
            let batch = talib_rs::statistic::correl(&x[..len], &y[..len], period)
                .unwrap_or_else(|_| vec![f64::NAN; len]);
            for (a, b) in streaming.iter().zip(batch.iter()) {
                if a.is_nan() { assert!(b.is_nan()); }
                else { approx::assert_relative_eq!(a, b, epsilon = 1e-6); }
            }
        }
    }
}
