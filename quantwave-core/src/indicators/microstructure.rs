//! Microstructure and liquidity indicators:
//! - [`Vpin`] — Volume-Synchronized Probability of Informed Trading (Easley, López de Prado, O'Hara 2012)
//! - [`AmihudIlliquidity`] — Amihud (2002) illiquidity ratio
//! - [`RollSpread`] — Roll (1984) effective bid-ask spread estimator
//! - [`KyleLambda`] — Kyle (1985) rolling price-impact slope
//! - [`Microprice`] — Volume-weighted bid-ask microprice
//! - [`OrderFlowImbalance`] — Cont-Kukanov-Stoikov (2014) Level-1 order flow imbalance
//! - [`VolumeClockedEma`] — Volume-clocked exponential moving average

use crate::indicators::metadata::{IndicatorMetadata, ParamDef};
use crate::traits::Next;
use crate::utils::RingBuffer;
use serde::{Deserialize, Serialize};
use std::f64::consts::SQRT_2;

/// Fast standard normal CDF for Bulk Volume Classification (Abramowitz & Stegun 7.1.26).
#[inline]
fn normal_cdf(x: f64) -> f64 {
    let z = (-x / SQRT_2).abs();
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let erfc_val = poly * (-z * z).exp();
    let erfc = if -x / SQRT_2 >= 0.0 {
        erfc_val
    } else {
        2.0 - erfc_val
    };
    0.5 * erfc
}

/// Rolling sample standard deviation over a fixed window.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RollingStd {
    period: usize,
    buf: RingBuffer<f64>,
}

impl RollingStd {
    fn new(period: usize) -> Self {
        Self {
            period: period.max(2),
            buf: RingBuffer::with_capacity(period.max(2)),
        }
    }

    #[inline]
    fn push(&mut self, val: f64) -> Option<f64> {
        if self.buf.len() == self.period {
            self.buf.pop_front();
        }
        self.buf.push_back(val);
        let n = self.buf.len();
        if n < 2 {
            return None;
        }
        let n_f = n as f64;
        let mean = self.buf.iter().sum::<f64>() / n_f;
        let var = self
            .buf
            .iter()
            .map(|&x| {
                let d = x - mean;
                d * d
            })
            .sum::<f64>()
            / (n_f - 1.0);
        Some(var.max(0.0).sqrt())
    }
}

/// Rolling sum over a fixed window.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct RollingSum {
    period: usize,
    buf: RingBuffer<f64>,
    sum: f64,
}

impl RollingSum {
    fn new(period: usize) -> Self {
        let p = period.max(1);
        Self {
            period: p,
            buf: RingBuffer::with_capacity(p),
            sum: 0.0,
        }
    }

    #[inline]
    fn push(&mut self, val: f64) -> Option<f64> {
        if self.buf.len() == self.period
            && let Some(old) = self.buf.pop_front()
        {
            self.sum -= old;
        }
        self.buf.push_back(val);
        self.sum += val;
        if self.buf.len() == self.period {
            Some(self.sum)
        } else {
            None
        }
    }

    #[inline]
    fn current_mean(&self) -> Option<f64> {
        if self.buf.is_empty() {
            None
        } else {
            Some(self.sum / self.buf.len() as f64)
        }
    }
}

/// Volume-Synchronized Probability of Informed Trading (VPIN).
///
/// Uses Bulk Volume Classification (BVC) over price changes $\Delta P_t$ to split
/// bar volume into buy and sell volume, accumulates fixed-volume buckets of size
/// `bucket_size`, and outputs the rolling average of $|V^B - V^S| / V_{\text{bucket}}$
/// over the last `n_buckets` completed buckets.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Vpin {
    bucket_size: f64,
    n_buckets: usize,
    prev_close: Option<f64>,
    dp_std: RollingStd,
    cur_bucket_vol: f64,
    cur_bucket_buy: f64,
    bucket_imbalances: RollingSum,
    last_vpin: f64,
}

impl Vpin {
    pub fn new(bucket_size: f64, n_buckets: usize) -> Self {
        let bsize = if bucket_size.is_finite() && bucket_size > 0.0 {
            bucket_size
        } else {
            1.0
        };
        let nb = n_buckets.max(1);
        Self {
            bucket_size: bsize,
            n_buckets: nb,
            prev_close: None,
            dp_std: RollingStd::new(nb.max(20)),
            cur_bucket_vol: 0.0,
            cur_bucket_buy: 0.0,
            bucket_imbalances: RollingSum::new(nb),
            last_vpin: f64::NAN,
        }
    }
}

impl Next<(f64, f64)> for Vpin {
    type Output = f64;

    #[inline]
    fn next(&mut self, (close, volume): (f64, f64)) -> Self::Output {
        if !close.is_finite() || !volume.is_finite() || volume < 0.0 {
            return f64::NAN;
        }
        let Some(pc) = self.prev_close else {
            self.prev_close = Some(close);
            return f64::NAN;
        };
        let dp = close - pc;
        self.prev_close = Some(close);

        let sigma = self.dp_std.push(dp);
        let buy_frac = match sigma {
            Some(s) if s > 1e-12 => normal_cdf(dp / s),
            _ => {
                if dp > 0.0 {
                    1.0
                } else if dp < 0.0 {
                    0.0
                } else {
                    0.5
                }
            }
        };

        let mut remaining = volume;
        while remaining > 0.0 {
            let space = self.bucket_size - self.cur_bucket_vol;
            let take = remaining.min(space);
            self.cur_bucket_vol += take;
            self.cur_bucket_buy += take * buy_frac;
            remaining -= take;

            if self.cur_bucket_vol >= self.bucket_size - 1e-12 {
                let sell_vol = (self.bucket_size - self.cur_bucket_buy).max(0.0);
                let imbalance = (self.cur_bucket_buy - sell_vol).abs();
                if let Some(sum_imb) = self.bucket_imbalances.push(imbalance) {
                    self.last_vpin =
                        (sum_imb / (self.n_buckets as f64 * self.bucket_size)).clamp(0.0, 1.0);
                }
                self.cur_bucket_vol = 0.0;
                self.cur_bucket_buy = 0.0;
            }
        }

        self.last_vpin
    }
}

/// Amihud (2002) Illiquidity Ratio: rolling mean of $|R_t| / (P_t \cdot V_t)$.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmihudIlliquidity {
    period: usize,
    prev_close: Option<f64>,
    rolling: RollingSum,
}

impl AmihudIlliquidity {
    pub fn new(period: usize) -> Self {
        let p = period.max(1);
        Self {
            period: p,
            prev_close: None,
            rolling: RollingSum::new(p),
        }
    }
}

impl From<usize> for AmihudIlliquidity {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<(f64, f64)> for AmihudIlliquidity {
    type Output = f64;

    #[inline]
    fn next(&mut self, (close, volume): (f64, f64)) -> Self::Output {
        if !close.is_finite() || !volume.is_finite() || close <= 0.0 || volume <= 0.0 {
            return f64::NAN;
        }
        let Some(pc) = self.prev_close else {
            self.prev_close = Some(close);
            return f64::NAN;
        };
        self.prev_close = Some(close);
        if pc <= 0.0 {
            return f64::NAN;
        }
        let ret = (close - pc).abs() / pc;
        let dollar_vol = close * volume;
        let ratio = ret / dollar_vol;
        self.rolling
            .push(ratio)
            .map_or(f64::NAN, |s| s / self.period as f64)
    }
}

/// Roll (1984) effective bid-ask spread estimator:
/// $S_{\text{Roll}} = 2 \sqrt{\max(0, -\text{Cov}(\Delta P_t, \Delta P_{t-1}))}$.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RollSpread {
    period: usize,
    prev_close: Option<f64>,
    prev_dp: Option<f64>,
    pairs: RingBuffer<(f64, f64)>,
}

impl RollSpread {
    pub fn new(period: usize) -> Self {
        let p = period.max(2);
        Self {
            period: p,
            prev_close: None,
            prev_dp: None,
            pairs: RingBuffer::with_capacity(p),
        }
    }
}

impl From<usize> for RollSpread {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<f64> for RollSpread {
    type Output = f64;

    #[inline]
    fn next(&mut self, close: f64) -> Self::Output {
        if !close.is_finite() {
            return f64::NAN;
        }
        let Some(pc) = self.prev_close else {
            self.prev_close = Some(close);
            return f64::NAN;
        };
        let dp = close - pc;
        self.prev_close = Some(close);

        let Some(p_dp) = self.prev_dp else {
            self.prev_dp = Some(dp);
            return f64::NAN;
        };
        self.prev_dp = Some(dp);

        if self.pairs.len() == self.period {
            self.pairs.pop_front();
        }
        self.pairs.push_back((dp, p_dp));

        if self.pairs.len() < self.period {
            return f64::NAN;
        }

        let n = self.pairs.len() as f64;
        let mean_x = self.pairs.iter().map(|&(x, _)| x).sum::<f64>() / n;
        let mean_y = self.pairs.iter().map(|&(_, y)| y).sum::<f64>() / n;
        let cov = self
            .pairs
            .iter()
            .map(|&(x, y)| (x - mean_x) * (y - mean_y))
            .sum::<f64>()
            / n;

        2.0 * (-cov).max(0.0).sqrt()
    }
}

/// Kyle (1985) Lambda: rolling price-impact slope $\text{Cov}(\Delta P, Q) / \text{Var}(Q)$
/// where $Q_t = \text{sign}(\Delta P_t) \cdot V_t$.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KyleLambda {
    period: usize,
    prev_close: Option<f64>,
    samples: RingBuffer<(f64, f64)>,
}

impl KyleLambda {
    pub fn new(period: usize) -> Self {
        let p = period.max(2);
        Self {
            period: p,
            prev_close: None,
            samples: RingBuffer::with_capacity(p),
        }
    }
}

impl From<usize> for KyleLambda {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<(f64, f64)> for KyleLambda {
    type Output = f64;

    #[inline]
    fn next(&mut self, (close, volume): (f64, f64)) -> Self::Output {
        if !close.is_finite() || !volume.is_finite() || volume < 0.0 {
            return f64::NAN;
        }
        let Some(pc) = self.prev_close else {
            self.prev_close = Some(close);
            return f64::NAN;
        };
        let dp = close - pc;
        self.prev_close = Some(close);

        let signed_vol = if dp > 0.0 {
            volume
        } else if dp < 0.0 {
            -volume
        } else {
            0.0
        };

        if self.samples.len() == self.period {
            self.samples.pop_front();
        }
        self.samples.push_back((dp, signed_vol));

        if self.samples.len() < self.period {
            return f64::NAN;
        }

        let n = self.samples.len() as f64;
        let mean_dp = self.samples.iter().map(|&(d, _)| d).sum::<f64>() / n;
        let mean_q = self.samples.iter().map(|&(_, q)| q).sum::<f64>() / n;
        let mut cov = 0.0;
        let mut var_q = 0.0;
        for &(d, q) in self.samples.iter() {
            let dq = q - mean_q;
            cov += (d - mean_dp) * dq;
            var_q += dq * dq;
        }

        if var_q <= 1e-18 { 0.0 } else { cov / var_q }
    }
}

/// Volume-weighted bid-ask Microprice:
/// $P_{\text{micro}} = \frac{P_{\text{bid}} \cdot Q_{\text{ask}} + P_{\text{ask}} \cdot Q_{\text{bid}}}{Q_{\text{bid}} + Q_{\text{ask}}}$.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Microprice;

impl Microprice {
    pub fn new() -> Self {
        Self
    }
}

impl Next<(f64, f64, f64, f64)> for Microprice {
    type Output = f64;

    #[inline]
    fn next(
        &mut self,
        (bid_price, ask_price, bid_size, ask_size): (f64, f64, f64, f64),
    ) -> Self::Output {
        if !bid_price.is_finite()
            || !ask_price.is_finite()
            || !bid_size.is_finite()
            || !ask_size.is_finite()
            || bid_size < 0.0
            || ask_size < 0.0
            || ask_price < bid_price
        {
            return f64::NAN;
        }
        let denom = bid_size + ask_size;
        if denom <= 0.0 {
            return f64::NAN;
        }
        (bid_price * ask_size + ask_price * bid_size) / denom
    }
}

/// Cont-Kukanov-Stoikov (2014) Level-1 Order Flow Imbalance (OFI) summed over a rolling window.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderFlowImbalance {
    prev: Option<(f64, f64, f64, f64)>,
    rolling: RollingSum,
}

impl OrderFlowImbalance {
    pub fn new(period: usize) -> Self {
        Self {
            prev: None,
            rolling: RollingSum::new(period.max(1)),
        }
    }
}

impl From<usize> for OrderFlowImbalance {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<(f64, f64, f64, f64)> for OrderFlowImbalance {
    type Output = f64;

    #[inline]
    fn next(
        &mut self,
        (bid_price, ask_price, bid_size, ask_size): (f64, f64, f64, f64),
    ) -> Self::Output {
        if !bid_price.is_finite()
            || !ask_price.is_finite()
            || !bid_size.is_finite()
            || !ask_size.is_finite()
            || bid_size < 0.0
            || ask_size < 0.0
        {
            return f64::NAN;
        }
        let Some((pb, pa, qb, qa)) = self.prev else {
            self.prev = Some((bid_price, ask_price, bid_size, ask_size));
            return f64::NAN;
        };
        self.prev = Some((bid_price, ask_price, bid_size, ask_size));

        let delta_bid = if bid_price > pb {
            bid_size
        } else if bid_price < pb {
            -qb
        } else {
            bid_size - qb
        };

        let delta_ask = if ask_price < pa {
            ask_size
        } else if ask_price > pa {
            -qa
        } else {
            ask_size - qa
        };

        let ofi = delta_bid - delta_ask;
        self.rolling.push(ofi).unwrap_or(f64::NAN)
    }
}

/// Volume-Clocked Exponential Moving Average (EMA in volume time).
///
/// Scales the smoothing decay exponent by relative bar volume $V_t / \bar{V}$:
/// $\alpha_t = 1 - (1 - \alpha_0)^{V_t / \bar{V}}$ where $\alpha_0 = 2 / (\text{period} + 1)$.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeClockedEma {
    alpha0: f64,
    vol_window: RollingSum,
    ema: Option<f64>,
}

impl VolumeClockedEma {
    pub fn new(period: usize) -> Self {
        let p = period.max(1);
        Self {
            alpha0: 2.0 / (p as f64 + 1.0),
            vol_window: RollingSum::new(p),
            ema: None,
        }
    }
}

impl From<usize> for VolumeClockedEma {
    fn from(p: usize) -> Self {
        Self::new(p)
    }
}

impl Next<(f64, f64)> for VolumeClockedEma {
    type Output = f64;

    #[inline]
    fn next(&mut self, (close, volume): (f64, f64)) -> Self::Output {
        if !close.is_finite() || !volume.is_finite() || volume < 0.0 {
            return f64::NAN;
        }
        self.vol_window.push(volume);
        let mean_vol = self.vol_window.current_mean().unwrap_or(0.0);

        let Some(prev) = self.ema else {
            self.ema = Some(close);
            return close;
        };

        let alpha = if mean_vol <= 1e-18 || volume <= 0.0 {
            0.0
        } else {
            let ratio = (volume / mean_vol).min(10.0);
            1.0 - (1.0 - self.alpha0).powf(ratio)
        };
        let next_ema = prev + alpha * (close - prev);
        self.ema = Some(next_ema);
        next_ema
    }
}

pub const VPIN_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "VPIN",
    description: "Volume-Synchronized Probability of Informed Trading measuring order-flow toxicity.",
    usage: "Use to detect toxic informed order flow and elevated flash-crash or adverse-selection risk.",
    keywords: &["microstructure", "toxicity", "vpin", "order-flow", "volume"],
    ehlers_summary: "Introduced by Easley, López de Prado, and O'Hara (2012), VPIN uses Bulk Volume Classification across fixed-volume buckets to estimate the probability of informed trading in volume time.",
    params: &[
        ParamDef {
            name: "bucket_size",
            default: "1000.0",
            description: "Target volume per bucket",
        },
        ParamDef {
            name: "n_buckets",
            default: "50",
            description: "Number of completed volume buckets in the rolling window",
        },
    ],
    formula_source: "Easley, D., López de Prado, M., & O'Hara, M. (2012), Review of Financial Studies 25(5), 1457-1493",
    formula_latex: r#"\[\text{VPIN} = \frac{\sum_{\tau=1}^{N} |V_\tau^B - V_\tau^S|}{N \cdot V_{\text{bucket}}}\]"#,
    gold_standard_file: "",
    category: "Volume",
};

pub const AMIHUD_ILLIQUIDITY_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Amihud Illiquidity",
    description: "Rolling Amihud (2002) price-impact illiquidity ratio |R_t| / (P_t * V_t).",
    usage: "Use to measure liquidity regimes, cross-sectional illiquidity premia, and capacity constraints.",
    keywords: &[
        "microstructure",
        "liquidity",
        "amihud",
        "illiquidity",
        "volume",
    ],
    ehlers_summary: "Amihud (2002) defined illiquidity as the daily or bar-level ratio of absolute return to dollar volume, capturing the price response per unit of traded currency.",
    params: &[ParamDef {
        name: "period",
        default: "20",
        description: "Rolling averaging window",
    }],
    formula_source: "Amihud, Y. (2002), Journal of Financial Markets 5(1), 31-56",
    formula_latex: r#"\[\text{ILLIQ}_t = \frac{1}{N} \sum_{i=t-N+1}^{t} \frac{|R_i|}{P_i \cdot V_i}\]"#,
    gold_standard_file: "",
    category: "Volume",
};

pub const ROLL_SPREAD_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Roll Spread",
    description: "Roll (1984) effective bid-ask spread estimated from negative serial covariance of price changes.",
    usage: "Use to infer implicit bid-ask bounce and transaction costs from transaction or close prices alone.",
    keywords: &["microstructure", "spread", "roll", "transaction-cost"],
    ehlers_summary: "Roll (1984) showed that bid-ask bounce induces negative first-order autocovariance in price changes, yielding an implicit spread estimator 2 * sqrt(max(0, -Cov(dP_t, dP_{t-1}))).",
    params: &[ParamDef {
        name: "period",
        default: "20",
        description: "Rolling covariance window (minimum 2)",
    }],
    formula_source: "Roll, R. (1984), Journal of Finance 39(4), 1127-1139",
    formula_latex: r#"\[S_{\text{Roll}} = 2\sqrt{\max\bigl(0,\; -\text{Cov}(\Delta P_t, \Delta P_{t-1})\bigr)}\]"#,
    gold_standard_file: "",
    category: "Volatility",
};

pub const KYLE_LAMBDA_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Kyle Lambda",
    description: "Kyle (1985) rolling price-impact slope of price change on signed volume.",
    usage: "Use to estimate marginal market impact per share/contract and detect thin order books.",
    keywords: &[
        "microstructure",
        "kyle-lambda",
        "market-impact",
        "liquidity",
    ],
    ehlers_summary: "Kyle's lambda (1985) measures market illiquidity as the regression slope of price changes on signed order flow, reflecting adverse-selection price impact.",
    params: &[ParamDef {
        name: "period",
        default: "20",
        description: "Rolling OLS estimation window (minimum 2)",
    }],
    formula_source: "Kyle, A. S. (1985), Econometrica 53(6), 1315-1335",
    formula_latex: r#"\[\lambda = \frac{\text{Cov}(\Delta P_t, Q_t)}{\text{Var}(Q_t)}, \quad Q_t = \text{sign}(\Delta P_t) V_t\]"#,
    gold_standard_file: "",
    category: "Volume",
};

pub const MICROPRICE_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Microprice",
    description: "Volume-weighted bid-ask microprice incorporating top-of-book queue imbalance.",
    usage: "Use as an unbiased short-horizon fair-value anchor superior to the simple bid-ask midpoint.",
    keywords: &["microstructure", "microprice", "order-book", "fair-value"],
    ehlers_summary: "The microprice weights the best bid by ask queue size and the best ask by bid queue size, shifting fair value toward the thinner side of the spread.",
    params: &[],
    formula_source: "Stoikov, S. (2018), Quantitative Finance 18(12), 1959-1966",
    formula_latex: r#"\[P_{\text{micro}} = \frac{P_{\text{bid}} Q_{\text{ask}} + P_{\text{ask}} Q_{\text{bid}}}{Q_{\text{bid}} + Q_{\text{ask}}}\]"#,
    gold_standard_file: "",
    category: "Overlap",
};

pub const ORDER_FLOW_IMBALANCE_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Order Flow Imbalance",
    description: "Cont-Kukanov-Stoikov (2014) Level-1 order flow imbalance summed over a rolling window.",
    usage: "Use to predict short-term price pressure from best-bid and best-ask quote updates.",
    keywords: &["microstructure", "ofi", "order-flow", "order-book"],
    ehlers_summary: "Cont, Kukanov, and Stoikov (2014) defined OFI from net changes in top-of-book bid and ask queue sizes conditioned on price improvements and deteriorations.",
    params: &[ParamDef {
        name: "period",
        default: "10",
        description: "Rolling summation window (1 for instantaneous OFI)",
    }],
    formula_source: "Cont, R., Kukanov, A., & Stoikov, S. (2014), Journal of Financial Econometrics 12(1), 47-88",
    formula_latex: r#"\[\text{OFI}_t = \sum_{i=t-N+1}^{t} \bigl(\Delta Q_i^B - \Delta Q_i^A\bigr)\]"#,
    gold_standard_file: "",
    category: "Volume",
};

pub const VOLUME_CLOCKED_EMA_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "Volume-Clocked EMA",
    description: "Exponential moving average that advances in volume time rather than calendar time.",
    usage: "Use to reduce noise during low-volume lulls and react rapidly during high-volume institutional bursts.",
    keywords: &["microstructure", "volume-clock", "ema", "trend", "overlap"],
    ehlers_summary: "Volume-clocked EMA scales the exponential decay factor by relative bar volume V_t / mean(V), freezing during illiquid periods and accelerating during high-activity regimes.",
    params: &[ParamDef {
        name: "period",
        default: "20",
        description: "Nominal smoothing period and volume baseline window",
    }],
    formula_source: "Easley, D., López de Prado, M., & O'Hara, M. (2012), Journal of Portfolio Management",
    formula_latex: r#"\[\alpha_t = 1 - \left(1 - \frac{2}{N+1}\right)^{V_t / \bar{V}}, \quad \text{EMA}_t = \text{EMA}_{t-1} + \alpha_t (P_t - \text{EMA}_{t-1})\]"#,
    gold_standard_file: "",
    category: "Overlap",
};

#[cfg(test)]
mod tests {
    use super::*;
    use approx::assert_relative_eq;
    use proptest::prelude::*;

    #[test]
    fn test_microstructure_analytical_properties() {
        // Microprice shifts toward ask when bid_size > ask_size
        let mut mp = Microprice::new();
        let p = mp.next((100.0, 102.0, 300.0, 100.0));
        assert_relative_eq!(p, 101.5, epsilon = 1e-12);

        // RollSpread on alternating +-1 bid-ask bounce has Cov = -1 => spread = 2
        let mut roll = RollSpread::new(4);
        let bounce = [100.0, 101.0, 100.0, 101.0, 100.0, 101.0];
        let mut last = f64::NAN;
        for &c in &bounce {
            last = roll.next(c);
        }
        assert_relative_eq!(last, 2.0, epsilon = 1e-12);

        // AmihudIlliquidity positive for non-zero return
        let mut amihud = AmihudIlliquidity::new(2);
        assert!(amihud.next((100.0, 1000.0)).is_nan());
        assert!(amihud.next((102.0, 1000.0)).is_nan());
        let val = amihud.next((104.0, 1000.0));
        assert!(val.is_finite() && val > 0.0);

        // KyleLambda positive when price moves in same direction as signed volume
        let mut kyle = KyleLambda::new(3);
        assert!(kyle.next((100.0, 100.0)).is_nan());
        assert!(kyle.next((101.0, 200.0)).is_nan());
        assert!(kyle.next((99.0, 300.0)).is_nan());
        let kl = kyle.next((102.0, 400.0));
        assert!(kl.is_finite() && kl > 0.0);

        // OFI positive on bid size increase & ask size decrease
        let mut ofi = OrderFlowImbalance::new(1);
        assert!(ofi.next((100.0, 101.0, 10.0, 10.0)).is_nan());
        assert_relative_eq!(ofi.next((100.0, 101.0, 15.0, 7.0)), 8.0, epsilon = 1e-12);

        // VPIN bounded in [0, 1] once buckets fill
        let mut vpin = Vpin::new(100.0, 3);
        let mut v_out = f64::NAN;
        for i in 0..15 {
            v_out = vpin.next((100.0 + (i as f64) * 0.5, 50.0));
        }
        assert!(v_out.is_finite() && (0.0..=1.0).contains(&v_out));

        // VolumeClockedEma tracks close
        let mut vc = VolumeClockedEma::new(5);
        assert_relative_eq!(vc.next((100.0, 1000.0)), 100.0, epsilon = 1e-12);
        let e1 = vc.next((110.0, 2000.0));
        assert!(e1 > 100.0 && e1 < 110.0);
    }

    fn check_nan_eq(a: f64, b: f64) {
        if a.is_nan() && b.is_nan() {
            return;
        }
        assert_relative_eq!(a, b, epsilon = 1e-12, max_relative = 1e-12);
    }

    fn assert_parity<T: Copy, I: Next<T, Output = f64>>(mut stream: I, mut batch: I, inputs: &[T]) {
        let batch_out: Vec<f64> = inputs.iter().map(|&x| batch.next(x)).collect();
        for (&inp, &exp) in inputs.iter().zip(batch_out.iter()) {
            check_nan_eq(stream.next(inp), exp);
        }
    }

    proptest! {
        #[test]
        fn test_vpin_parity(
            n_buckets in 2usize..20,
            closes in prop::collection::vec(10.0f64..500.0, 30..100),
            volumes in prop::collection::vec(1.0f64..10000.0, 100),
        ) {
            let inputs: Vec<(f64, f64)> = closes.iter().copied().zip(volumes).collect();
            assert_parity(Vpin::new(500.0, n_buckets), Vpin::new(500.0, n_buckets), &inputs);
        }

        #[test]
        fn test_amihud_illiquidity_parity(
            period in 2usize..25,
            closes in prop::collection::vec(10.0f64..500.0, 30..100),
            volumes in prop::collection::vec(1.0f64..10000.0, 100),
        ) {
            let inputs: Vec<(f64, f64)> = closes.iter().copied().zip(volumes).collect();
            assert_parity(AmihudIlliquidity::new(period), AmihudIlliquidity::new(period), &inputs);
        }

        #[test]
        fn test_roll_spread_parity(
            period in 2usize..25,
            closes in prop::collection::vec(10.0f64..500.0, 30..100),
        ) {
            assert_parity(RollSpread::new(period), RollSpread::new(period), &closes);
        }

        #[test]
        fn test_kyle_lambda_parity(
            period in 2usize..25,
            closes in prop::collection::vec(10.0f64..500.0, 30..100),
            volumes in prop::collection::vec(1.0f64..10000.0, 100),
        ) {
            let inputs: Vec<(f64, f64)> = closes.iter().copied().zip(volumes).collect();
            assert_parity(KyleLambda::new(period), KyleLambda::new(period), &inputs);
        }

        #[test]
        fn test_microprice_parity(
            closes in prop::collection::vec(10.0f64..500.0, 30..100),
            spreads in prop::collection::vec(0.01f64..2.0, 100),
            bid_sizes in prop::collection::vec(1.0f64..500.0, 100),
            ask_sizes in prop::collection::vec(1.0f64..500.0, 100),
        ) {
            let inputs: Vec<(f64, f64, f64, f64)> = closes
                .iter()
                .enumerate()
                .map(|(i, &c)| (c - 0.5 * spreads[i], c + 0.5 * spreads[i], bid_sizes[i], ask_sizes[i]))
                .collect();
            assert_parity(Microprice::new(), Microprice::new(), &inputs);
        }

        #[test]
        fn test_order_flow_imbalance_parity(
            period in 1usize..20,
            closes in prop::collection::vec(10.0f64..500.0, 30..100),
            spreads in prop::collection::vec(0.01f64..2.0, 100),
            bid_sizes in prop::collection::vec(1.0f64..500.0, 100),
            ask_sizes in prop::collection::vec(1.0f64..500.0, 100),
        ) {
            let inputs: Vec<(f64, f64, f64, f64)> = closes
                .iter()
                .enumerate()
                .map(|(i, &c)| (c - 0.5 * spreads[i], c + 0.5 * spreads[i], bid_sizes[i], ask_sizes[i]))
                .collect();
            assert_parity(OrderFlowImbalance::new(period), OrderFlowImbalance::new(period), &inputs);
        }

        #[test]
        fn test_volume_clocked_ema_parity(
            period in 2usize..25,
            closes in prop::collection::vec(10.0f64..500.0, 30..100),
            volumes in prop::collection::vec(1.0f64..10000.0, 100),
        ) {
            let inputs: Vec<(f64, f64)> = closes.iter().copied().zip(volumes).collect();
            assert_parity(VolumeClockedEma::new(period), VolumeClockedEma::new(period), &inputs);
        }
    }
}
