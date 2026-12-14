//! numpy (1.15–2.x) float64 add-reduction: pairwise summation, identity-seeded, and the 8192-element
//! chunking that happens when the reduction needs a dtype cast (buffered iteration).

/// numpy's `@TYPE@_pairwise_sum` (PW_BLOCKSIZE = 128, unroll 8).
pub fn pairwise_sum(a: &[f64]) -> f64 {
    let n = a.len();
    if n < 8 {
        let mut res = 0.0;
        for &v in a {
            res += v;
        }
        res
    } else if n <= 128 {
        let mut r = [a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7]];
        let mut i = 8;
        while i < n - (n % 8) {
            for j in 0..8 {
                r[j] += a[i + j];
            }
            i += 8;
        }
        let mut res = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]));
        while i < n {
            res += a[i];
            i += 1;
        }
        res
    } else {
        let mut n2 = n / 2;
        n2 -= n2 % 8;
        pairwise_sum(&a[..n2]) + pairwise_sum(&a[n2..])
    }
}

/// `np.add.reduce` of a contiguous float64 array (no cast): identity 0.0 plus one pairwise pass.
pub fn add_reduce(a: &[f64]) -> f64 {
    0.0 + pairwise_sum(a)
}

/// numpy's default buffer size (`np.getbufsize()`).
pub const NP_BUFSIZE: usize = 8192;

/// `np.add.reduce(x, dtype=float64)` where x needs a cast (int64/bool → float64): the buffered
/// iterator feeds the inner loop 8192 elements at a time, each chunk summed pairwise into the
/// accumulator.
pub fn add_reduce_buffered(a: &[f64]) -> f64 {
    let mut acc = 0.0;
    for chunk in a.chunks(NP_BUFSIZE) {
        acc += pairwise_sum(chunk);
    }
    acc
}

/// Two-pass variance as pandas `nanops.nanvar` computes it on float64 values without NaN:
/// `avg = sum(x)/n; var = sum((avg - x)**2) / (n - ddof)`; NaN when n <= ddof.
/// (`pandas::reduce` applies the same formula with NaN masking.)
#[allow(dead_code)]
pub fn two_pass_var(x: &[f64], ddof: usize) -> f64 {
    let n = x.len();
    if n <= ddof {
        return f64::NAN;
    }
    let count = n as f64;
    let avg = add_reduce(x) / count;
    let sq: Vec<f64> = x.iter().map(|&v| (avg - v) * (avg - v)).collect();
    add_reduce(&sq) / (count - ddof as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_is_sequential() {
        let a = [0.1, 0.2, 0.3];
        assert_eq!(pairwise_sum(&a), ((0.0 + 0.1) + 0.2) + 0.3);
    }

    #[test]
    fn nine_values_use_eight_accumulators() {
        // with 9 values numpy computes ((a0+a1)+(a2+a3))+((a4+a5)+(a6+a7)) + a8, not a left fold
        let a = [1e16, 1.0, -1e16, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0];
        let expected = ((a[0] + a[1]) + (a[2] + a[3])) + ((a[4] + a[5]) + (a[6] + a[7])) + a[8];
        let seq = a.iter().fold(0.0, |s, v| s + v);
        assert_eq!(pairwise_sum(&a), expected);
        assert_ne!(expected, seq); // the summation order is observable here
                                   // 17 values: accumulators strided by 8, remainder added sequentially
        let b: Vec<f64> = (0..17).map(|i| 0.1 * i as f64 + 1e-3).collect();
        let mut r = [0.0; 8];
        r.copy_from_slice(&b[..8]);
        for j in 0..8 {
            r[j] += b[8 + j];
        }
        let exp = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7])) + b[16];
        assert_eq!(pairwise_sum(&b), exp);
    }

    #[test]
    fn recursion_above_128() {
        let a: Vec<f64> = (0..300).map(|i| 1.0 / (i as f64 + 1.0)).collect();
        // n2 = 150 - 150 % 8 = 144
        assert_eq!(
            pairwise_sum(&a),
            pairwise_sum(&a[..144]) + pairwise_sum(&a[144..])
        );
    }

    #[test]
    fn buffered_chunks() {
        let a: Vec<f64> = (0..20000).map(|i| (i % 7) as f64 * 0.1).collect();
        let exp = ((0.0 + pairwise_sum(&a[..8192])) + pairwise_sum(&a[8192..16384]))
            + pairwise_sum(&a[16384..]);
        assert_eq!(add_reduce_buffered(&a), exp);
    }

    #[test]
    fn variance() {
        assert!(two_pass_var(&[5.0], 1).is_nan());
        let x = [113.0, 2.0, 5.0, 40.0, 1.0, 50.0, 12.0, 114.0];
        let avg = add_reduce(&x) / 8.0;
        assert_eq!(avg, 42.125);
        let v = two_pass_var(&x, 1);
        assert_eq!(v, add_reduce(&x.map(|t| (avg - t) * (avg - t))) / 7.0);
    }
}
