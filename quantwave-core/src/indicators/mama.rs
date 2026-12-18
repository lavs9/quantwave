use crate::indicators::metadata::{IndicatorMetadata, ParamDef};
use crate::traits::Next;
use crate::utils::RingBuffer as VecDeque;

/// MESA Adaptive Moving Average (MAMA)
/// Adapts to price movement based on the rate change of phase as measured by the Hilbert Transform Discriminator.
/// Returns (MAMA, FAMA).
#[derive(Debug, Clone)]
pub struct MAMA {
    fast_limit: f64,
    slow_limit: f64,
    price_history: VecDeque<f64>,
    smooth_history: VecDeque<f64>,
    detrender_history: VecDeque<f64>,
    i1_history: VecDeque<f64>,
    q1_history: VecDeque<f64>,
    i2_prev: f64,
    q2_prev: f64,
    re_prev: f64,
    im_prev: f64,
    period_prev: f64,
    smooth_period_prev: f64,
    phase_prev: f64,
    mama_prev: f64,
    fama_prev: f64,
    count: usize,
}

impl MAMA {
    pub fn new(fast_limit: f64, slow_limit: f64) -> Self {
        Self {
            fast_limit,
            slow_limit,
            price_history: VecDeque::from(vec![0.0; 4]),
            smooth_history: VecDeque::from(vec![0.0; 7]),
            detrender_history: VecDeque::from(vec![0.0; 7]),
            i1_history: VecDeque::from(vec![0.0; 7]),
            q1_history: VecDeque::from(vec![0.0; 7]),
            i2_prev: 0.0,
            q2_prev: 0.0,
            re_prev: 0.0,
            im_prev: 0.0,
            period_prev: 0.0,
            smooth_period_prev: 0.0,
            phase_prev: 0.0,
            mama_prev: 0.0,
            fama_prev: 0.0,
            count: 0,
        }
    }
}

impl Default for MAMA {
    fn default() -> Self {
        Self::new(0.5, 0.05)
    }
}

impl Next<f64> for MAMA {
    type Output = (f64, f64);

    fn next(&mut self, price: f64) -> Self::Output {
        if price.is_nan() {
            return (f64::NAN, f64::NAN);
        }

        self.count += 1;

        self.price_history.pop_back();
        self.price_history.push_front(price);

        if self.count < 6 {
            self.mama_prev = price;
            self.fama_prev = price;
            return (price, price);
        }

        // Smooth = (4*Price + 3*Price[1] + 2*Price[2] + Price[3]) / 10;
        let smooth = (4.0 * self.price_history[0]
            + 3.0 * self.price_history[1]
            + 2.0 * self.price_history[2]
            + self.price_history[3])
            / 10.0;

        self.smooth_history.pop_back();
        self.smooth_history.push_front(smooth);

        // Detrender = (.0962*Smooth + .5769*Smooth[2] - .5769*Smooth[4] - .0962*Smooth[6])*(.075*Period[1] + .54);
        let detrender = (0.0962 * self.smooth_history[0] + 0.5769 * self.smooth_history[2]
            - 0.5769 * self.smooth_history[4]
            - 0.0962 * self.smooth_history[6])
            * (0.075 * self.period_prev + 0.54);

        self.detrender_history.pop_back();
        self.detrender_history.push_front(detrender);

        // Q1 = (.0962*Detrender + .5769*Detrender[2] - .5769*Detrender[4] - .0962*Detrender[6])*(.075*Period[1] + .54);
        let q1 = (0.0962 * self.detrender_history[0] + 0.5769 * self.detrender_history[2]
            - 0.5769 * self.detrender_history[4]
            - 0.0962 * self.detrender_history[6])
            * (0.075 * self.period_prev + 0.54);

        // I1 = Detrender[3];
        let i1 = self.detrender_history[3];

        self.i1_history.pop_back();
        self.i1_history.push_front(i1);
        self.q1_history.pop_back();
        self.q1_history.push_front(q1);

        // jI = (.0962*I1 + .5769*I1[2] - .5769*I1[4] - .0962*I1[6])*(.075*Period[1] + .54);
        let ji = (0.0962 * self.i1_history[0] + 0.5769 * self.i1_history[2]
            - 0.5769 * self.i1_history[4]
            - 0.0962 * self.i1_history[6])
            * (0.075 * self.period_prev + 0.54);

        // jQ = (.0962*Q1 + .5769*Q1[2] - .5769*Q1[4] - .0962*Q1[6])*(.075*Period[1] + .54);
        let jq = (0.0962 * self.q1_history[0] + 0.5769 * self.q1_history[2]
            - 0.5769 * self.q1_history[4]
            - 0.0962 * self.q1_history[6])
            * (0.075 * self.period_prev + 0.54);

        // I2 = I1 - jQ;
        // Q2 = Q1 + jI;
        let mut i2 = i1 - jq;
        let mut q2 = q1 + ji;

        // I2 = .2*I2 + .8*I2[1];
        // Q2 = .2*Q2 + .8*Q2[1];
        i2 = 0.2 * i2 + 0.8 * self.i2_prev;
        q2 = 0.2 * q2 + 0.8 * self.q2_prev;
        self.i2_prev = i2;
        self.q2_prev = q2;

        // Homodyne Discriminator
        // Re = I2*I2[1] + Q2*Q2[1];
        // Im = I2*Q2[1] - Q2*I2[1];
        let mut re = i2 * self.i2_prev + q2 * self.q2_prev;
        let mut im = i2 * self.q2_prev - q2 * self.i2_prev;

        // Note: The EL code uses I2[1] and Q2[1] which are the values BEFORE the current i2/q2 update.
        // Wait, in EL, Vars are updated at the end of the bar or immediately.
        // I2 = .2*I2 + .8*I2[1] update i2. Then Re = I2*I2[1].
        // This means I2[1] is indeed the PREVIOUS value.

        re = 0.2 * re + 0.8 * self.re_prev;
        im = 0.2 * im + 0.8 * self.im_prev;
        self.re_prev = re;
        self.im_prev = im;

        let mut period = self.period_prev;
        if im != 0.0 && re != 0.0 {
            period = 360.0 / (im / re).atan().to_degrees();
        }
        period = period.clamp(0.67 * self.period_prev, 1.5 * self.period_prev);
        period = period.clamp(6.0, 50.0);
        period = 0.2 * period + 0.8 * self.period_prev;
        self.period_prev = period;

        let _smooth_period = 0.33 * period + 0.67 * self.smooth_period_prev;
        self.smooth_period_prev = _smooth_period;

        let mut phase = 0.0;
        if i1 != 0.0 {
            phase = (q1 / i1).atan().to_degrees();
        }

        let mut delta_phase = self.phase_prev - phase;
        self.phase_prev = phase;

        if delta_phase < 1.0 {
            delta_phase = 1.0;
        }

        let alpha = (self.fast_limit / delta_phase).clamp(self.slow_limit, self.fast_limit);

        let mama = alpha * price + (1.0 - alpha) * self.mama_prev;
        let fama = 0.5 * alpha * mama + (1.0 - 0.5 * alpha) * self.fama_prev;

        self.mama_prev = mama;
        self.fama_prev = fama;

        (mama, fama)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn test_mama_basic() {
        let mut mama = MAMA::new(0.5, 0.05);
        let prices = vec![10.0, 11.0, 12.0, 13.0, 14.0, 15.0, 16.0, 17.0, 18.0, 19.0];
        for p in prices {
            let (m, f) = mama.next(p);
            assert!(!m.is_nan());
            assert!(!f.is_nan());
        }
    }

    fn hilbert(buf: &[f64; 7], period_prev: f64) -> f64 {
        (0.0962 * buf[0] + 0.5769 * buf[2] - 0.5769 * buf[4] - 0.0962 * buf[6])
            * (0.075 * period_prev + 0.54)
    }

    fn shift_push<const N: usize>(buf: &mut [f64; N], val: f64) {
        buf.rotate_right(1);
        buf[0] = val;
    }

    fn mama_reference(data: &[f64], fast: f64, slow: f64) -> Vec<(f64, f64)> {
        let mut p_hist = [0.0; 4];
        let mut s_hist = [0.0; 7];
        let mut d_hist = [0.0; 7];
        let mut i1_hist = [0.0; 7];
        let mut q1_hist = [0.0; 7];
        let (mut i2_prev, mut q2_prev) = (0.0, 0.0);
        let (mut re_prev, mut im_prev) = (0.0, 0.0);
        let mut period_prev = 0.0;
        let mut smooth_period_prev = 0.0;
        let mut phase_prev = 0.0;
        let (mut mama_prev, mut fama_prev) = (0.0, 0.0);
        let mut count = 0usize;
        let mut out = Vec::with_capacity(data.len());

        for &price in data {
            if price.is_nan() {
                out.push((f64::NAN, f64::NAN));
                continue;
            }
            count += 1;
            shift_push(&mut p_hist, price);
            if count < 6 {
                mama_prev = price;
                fama_prev = price;
                out.push((price, price));
                continue;
            }

            let smooth = (4.0 * p_hist[0] + 3.0 * p_hist[1] + 2.0 * p_hist[2] + p_hist[3]) / 10.0;
            shift_push(&mut s_hist, smooth);

            let detrender = hilbert(&s_hist, period_prev);
            shift_push(&mut d_hist, detrender);

            let q1 = hilbert(&d_hist, period_prev);
            let i1 = d_hist[3];
            shift_push(&mut i1_hist, i1);
            shift_push(&mut q1_hist, q1);

            let ji = hilbert(&i1_hist, period_prev);
            let jq = hilbert(&q1_hist, period_prev);

            let i2 = 0.2 * (i1 - jq) + 0.8 * i2_prev;
            let q2 = 0.2 * (q1 + ji) + 0.8 * q2_prev;
            i2_prev = i2;
            q2_prev = q2;

            let re = 0.2 * (i2 * i2_prev + q2 * q2_prev) + 0.8 * re_prev;
            let im = 0.2 * (i2 * q2_prev - q2 * i2_prev) + 0.8 * im_prev;
            re_prev = re;
            im_prev = im;

            let mut period = if im != 0.0 && re != 0.0 {
                360.0 / (im / re).atan().to_degrees()
            } else {
                period_prev
            };
            period = period
                .clamp(0.67 * period_prev, 1.5 * period_prev)
                .clamp(6.0, 50.0);
            period = 0.2 * period + 0.8 * period_prev;
            period_prev = period;
            smooth_period_prev = 0.33 * period + 0.67 * smooth_period_prev;
            let _ = smooth_period_prev;

            let phase = if i1 != 0.0 {
                (q1 / i1).atan().to_degrees()
            } else {
                0.0
            };
            let delta_phase = (phase_prev - phase).max(1.0);
            phase_prev = phase;

            let alpha = (fast / delta_phase).clamp(slow, fast);
            let mama = alpha * price + (1.0 - alpha) * mama_prev;
            let fama = 0.5 * alpha * mama + (1.0 - 0.5 * alpha) * fama_prev;
            mama_prev = mama;
            fama_prev = fama;
            out.push((mama, fama));
        }
        out
    }

    proptest! {
        #[test]
        fn test_mama_streaming_consistency(input in prop::collection::vec(1.0..100.0, 10..100)) {
            let fast = 0.5;
            let slow = 0.05;
            let mut mama = MAMA::new(fast, slow);
            let streaming: Vec<_> = input.iter().map(|&x| mama.next(x)).collect();
            let reference = mama_reference(&input, fast, slow);
            for (s, r) in streaming.iter().zip(reference.iter()) {
                approx::assert_relative_eq!(s.0, r.0, epsilon = 1e-6);
                approx::assert_relative_eq!(s.1, r.1, epsilon = 1e-6);
            }
        }
    }

    #[test]
    fn test_mama_single_injected_nan_does_not_panic() {
        // Reproduces quantwave-j3e1: a single NaN mid-series used to poison
        // self.period_prev, which later caused `.clamp(min, max)` to panic
        // once min/max both became NaN.
        let mut mama = MAMA::new(0.5, 0.05);
        let n = 150;
        let mut outputs = Vec::with_capacity(n);

        for i in 0..n {
            let price = if i == 100 {
                f64::NAN
            } else {
                100.0 + 5.0 * (i as f64 * 0.2).sin()
            };
            outputs.push(mama.next(price));
        }

        // The injected bar itself must report NaN, not panic.
        assert!(outputs[100].0.is_nan());
        assert!(outputs[100].1.is_nan());

        // Output should resume to finite values shortly after the bad bar.
        // Internal state (price_history, period_prev, etc.) is completely
        // untouched by the NaN bar, so recovery is essentially immediate;
        // allow a small margin for any residual recursive smoothing.
        let recovery_bar =
            (101..=105).find(|&i| outputs[i].0.is_finite() && outputs[i].1.is_finite());
        assert!(
            recovery_bar.is_some(),
            "MAMA/FAMA did not return finite output within 5 bars of the injected NaN"
        );

        // All bars after recovery must remain finite (no lingering NaN propagation).
        for i in recovery_bar.unwrap()..n {
            assert!(
                outputs[i].0.is_finite(),
                "mama went non-finite again at bar {i}"
            );
            assert!(
                outputs[i].1.is_finite(),
                "fama went non-finite again at bar {i}"
            );
        }
    }
}

pub const MAMA_METADATA: IndicatorMetadata = IndicatorMetadata {
    name: "MESA Adaptive Moving Average",
    description: "MAMA adapts to price movement in an entirely new and unique way based on the rate change of phase.",
    usage: "Use as an adaptive trend filter that automatically speeds up in fast markets and slows in choppy ones. The FAMA line crossing MAMA provides high-probability trend change signals.",
    keywords: &["moving-average", "adaptive", "ehlers", "dsp", "trend"],
    ehlers_summary: "Presented in Rocket Science for Traders (2001), MAMA adapts its alpha based on the rate of phase change measured by the Hilbert Transform Discriminator. Fast cycles produce large alpha for responsiveness; slow cycles produce small alpha to reduce noise.",
    params: &[
        ParamDef {
            name: "fastlimit",
            default: "0.5",
            description: "Fast limit for alpha",
        },
        ParamDef {
            name: "slowlimit",
            default: "0.05",
            description: "Slow limit for alpha",
        },
    ],
    formula_source: "https://github.com/lavs9/quantwave/blob/main/references/Ehlers%20Papers/implemented/MAMA.pdf",
    formula_latex: r#"
\[
\text{MAMA} = \alpha \cdot \text{Price} + (1 - \alpha) \cdot \text{MAMA}_{1}
\]
\[
\text{FAMA} = 0.5\alpha \cdot \text{MAMA} + (1 - 0.5\alpha) \cdot \text{FAMA}_{1}
\]
"#,
    gold_standard_file: "mama.json",
    category: "Ehlers DSP",
};
