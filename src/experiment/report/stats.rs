//! The statistics validation needs: a confidence interval for a rate, and a goodness of fit test
//! of runs until failure against the geometric distribution.

/// The 97.5th percentile of the standard normal, for two sided 95% intervals
const Z_95: f64 = 1.959_963_984_540_054;

/// A bin of the goodness of fit test needs at least this many expected observations for the chi
/// square approximation to hold. Also how many gaps each initial bin gets.
const MIN_EXPECTED: f64 = 5.0;

/// The Wilson score interval for `successes` out of `trials`, at 95%.
///
/// Unlike the normal (Wald) interval, it stays inside `[0, 1]` and behaves well near 0, where most
/// of our `p_b` are.
#[expect(clippy::cast_precision_loss, reason = "counts are far below 2^52")]
pub fn wilson(successes: u64, trials: u64) -> (f64, f64) {
    if trials == 0 {
        return (0.0, 1.0);
    }
    let n = trials as f64;
    let p = successes as f64 / n;
    let z2 = Z_95 * Z_95;
    let centre = (p + z2 / (2.0 * n)) / (1.0 + z2 / n);
    let half = Z_95 / (1.0 + z2 / n) * (p * (1.0 - p) / n + z2 / (4.0 * n * n)).sqrt();
    // set the ends exactly, since rounding could leave them slightly off 0 or 1
    let low = if successes == 0 {
        0.0
    } else {
        (centre - half).max(0.0)
    };
    let high = if successes == trials {
        1.0
    } else {
        (centre + half).min(1.0)
    };
    (low, high)
}

/// The result of a chi square goodness of fit test
#[derive(Debug, Clone, Copy)]
pub struct ChiSquare {
    pub statistic: f64,
    pub df: usize,
    pub p_value: f64,
}

/// Tests whether `gaps`, the number of runs up to and including each failure, are geometric with
/// success probability `p`. `p` is the exact `p_b`, not estimated from the gaps, so the test has
/// one degree of freedom fewer than bins.
///
/// Bins are cut at quantiles of the geometric so each expects about the same count, then merged
/// until each expects at least [`MIN_EXPECTED`]. Returns `None` when fewer than two bins survive,
/// which happens when there are too few gaps or `p` is so close to one that nearly every gap is 1.
#[expect(clippy::cast_precision_loss, reason = "counts are far below 2^52")]
pub fn geometric_fit(gaps: &[u64], p: f64) -> Option<ChiSquare> {
    if gaps.is_empty() || !(0.0 < p && p < 1.0) {
        return None;
    }
    let n = gaps.len() as f64;
    // P(G <= g) = 1 - (1 - p)^g
    let cdf = |g: u64| 1.0 - (1.0 - p).powf(g as f64);

    // right edges (inclusive) of each bin; the last bin is open ended
    let wanted = (gaps.len() / 5).clamp(1, 20);
    let mut edges: Vec<u64> = Vec::new();
    for j in 1..wanted {
        let q = j as f64 / wanted as f64;
        // the smallest g with cdf(g) >= q, at least 1 and far below u64::MAX for any p we see
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "positive and small"
        )]
        let g = (1.0 - q).log(1.0 - p).ceil().max(1.0) as u64;
        if edges.last() != Some(&g) {
            edges.push(g);
        }
    }

    // expected probability and observed count per bin
    let mut bins: Vec<(f64, u64)> = Vec::new();
    let mut previous = 0.0;
    for &edge in &edges {
        let c = cdf(edge);
        bins.push((c - previous, 0));
        previous = c;
    }
    bins.push((1.0 - previous, 0));
    for &gap in gaps {
        let i = edges.partition_point(|&edge| edge < gap);
        bins[i].1 += 1;
    }

    // merge each bin that expects too little into the next one, and a short last bin backwards
    let mut merged: Vec<(f64, u64)> = Vec::new();
    let mut carry = (0.0, 0);
    for (prob, count) in bins {
        carry = (carry.0 + prob, carry.1 + count);
        if carry.0 * n >= MIN_EXPECTED {
            merged.push(carry);
            carry = (0.0, 0);
        }
    }
    if carry.0 > 0.0 || carry.1 > 0 {
        match merged.last_mut() {
            Some(last) => *last = (last.0 + carry.0, last.1 + carry.1),
            None => merged.push(carry),
        }
    }
    if merged.len() < 2 {
        return None;
    }

    let statistic = merged
        .iter()
        .map(|&(prob, count)| {
            let expected = prob * n;
            (count as f64 - expected).powi(2) / expected
        })
        .sum();
    let df = merged.len() - 1;
    Some(ChiSquare {
        statistic,
        df,
        p_value: chi_square_survival(statistic, df),
    })
}

/// `P(X >= x)` for `X` chi square with `df` degrees of freedom
#[expect(
    clippy::cast_precision_loss,
    reason = "a handful of degrees of freedom"
)]
fn chi_square_survival(x: f64, df: usize) -> f64 {
    upper_gamma(df as f64 / 2.0, x / 2.0)
}

/// The regularized upper incomplete gamma function `Q(a, x)`, by its series below `a + 1` and its
/// continued fraction above (Numerical Recipes 6.2)
#[expect(
    clippy::many_single_char_names,
    reason = "named as in Numerical Recipes"
)]
fn upper_gamma(a: f64, x: f64) -> f64 {
    const EPS: f64 = 1e-14;
    const MAX_ITER: usize = 1_000;
    if x <= 0.0 {
        return 1.0;
    }
    let log_prefix = a.mul_add(x.ln(), -x) - ln_gamma(a);

    if x < a + 1.0 {
        let mut term = 1.0 / a;
        let mut sum = term;
        let mut ap = a;
        for _ in 0..MAX_ITER {
            ap += 1.0;
            term *= x / ap;
            sum += term;
            if term.abs() < sum.abs() * EPS {
                break;
            }
        }
        return sum.mul_add(-log_prefix.exp(), 1.0);
    }

    // modified Lentz
    let tiny = 1e-300;
    let mut b = x + 1.0 - a;
    let mut c = 1.0 / tiny;
    let mut d = 1.0 / b;
    let mut h = d;
    for i in 1..MAX_ITER {
        #[expect(clippy::cast_precision_loss, reason = "a few hundred iterations")]
        let i = i as f64;
        let an = -i * (i - a);
        b += 2.0;
        d = an.mul_add(d, b);
        if d.abs() < tiny {
            d = tiny;
        }
        c = b + an / c;
        if c.abs() < tiny {
            c = tiny;
        }
        d = 1.0 / d;
        let delta = d * c;
        h *= delta;
        if (delta - 1.0).abs() < EPS {
            break;
        }
    }
    log_prefix.exp() * h
}

/// `ln Γ(x)` for `x > 0`, by the Lanczos approximation (g = 7, n = 9)
fn ln_gamma(x: f64) -> f64 {
    const G: f64 = 7.0;
    const COEFFICIENTS: [f64; 9] = [
        0.999_999_999_999_809_9,
        676.520_368_121_885_1,
        -1_259.139_216_722_402_8,
        771.323_428_777_653_1,
        -176.615_029_162_140_6,
        12.507_343_278_686_905,
        -0.138_571_095_265_720_12,
        9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7,
    ];
    if x < 0.5 {
        // reflection
        let pi = std::f64::consts::PI;
        return (pi / (pi * x).sin()).ln() - ln_gamma(1.0 - x);
    }
    let x = x - 1.0;
    let mut sum = COEFFICIENTS[0];
    for (i, &c) in COEFFICIENTS.iter().enumerate().skip(1) {
        #[expect(clippy::cast_precision_loss, reason = "i < 9")]
        let i = i as f64;
        sum += c / (x + i);
    }
    let t = x + G + 0.5;
    0.5f64.mul_add((2.0 * std::f64::consts::PI).ln(), (x + 0.5) * t.ln()) - t + sum.ln()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() < tol
    }

    #[test]
    fn ln_gamma_matches_factorials() {
        // Γ(n) = (n - 1)!
        assert!(close(ln_gamma(1.0), 0.0, 1e-12));
        assert!(close(ln_gamma(5.0), 24f64.ln(), 1e-12));
        assert!(close(
            ln_gamma(0.5),
            std::f64::consts::PI.sqrt().ln(),
            1e-12
        ));
    }

    #[test]
    fn chi_square_matches_tables() {
        // 95th percentiles of chi square
        assert!(close(chi_square_survival(3.841_459, 1), 0.05, 1e-6));
        assert!(close(chi_square_survival(11.070_498, 5), 0.05, 1e-6));
        assert!(close(chi_square_survival(18.307_038, 10), 0.05, 1e-6));
        // df = 2 is exponential: Q = exp(-x / 2)
        assert!(close(chi_square_survival(4.0, 2), (-2.0f64).exp(), 1e-12));
    }

    #[test]
    fn wilson_matches_a_known_interval() {
        // 10 out of 100: Wilson gives [0.0552, 0.1744]
        let (lo, hi) = wilson(10, 100);
        assert!(
            close(lo, 0.055_2, 1e-4) && close(hi, 0.174_4, 1e-4),
            "{lo} {hi}"
        );
        let (lo, hi) = wilson(0, 1000);
        assert!(lo == 0.0 && hi < 0.004, "{lo} {hi}");
    }

    #[test]
    fn geometric_fit_accepts_geometric_and_rejects_constant_gaps() {
        use rand::{RngExt, SeedableRng, rngs::ChaCha8Rng};
        let p = 0.05;
        let mut rng = ChaCha8Rng::seed_from_u64(1);
        let gaps: Vec<u64> = (0..2_000)
            .map(|_| {
                let mut g = 1;
                while !rng.random_bool(p) {
                    g += 1;
                }
                g
            })
            .collect();
        let fit = geometric_fit(&gaps, p).unwrap();
        assert!(fit.p_value > 0.001, "{fit:?}");

        // the right mean, the wrong shape
        let fit = geometric_fit(&[20; 2_000], p).unwrap();
        assert!(fit.p_value < 1e-6, "{fit:?}");
    }
}
