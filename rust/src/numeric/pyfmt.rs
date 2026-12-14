//! Number formatting with Python / numpy semantics.

/// Shortest round-trip decimal digits of a finite, non-zero |x|: (digits, decpt) with
/// x = 0.d1d2...dn × 10^decpt, as CPython's `repr` (dtoa mode 0) and numpy's Dragon4 produce them:
/// among the shortest strings that round-trip, the one closest to x, ties broken towards an even
/// last digit. Rust's shortest formatter breaks exact ties upwards, so ties are detected from the
/// exact decimal expansion of x and corrected.
pub fn shortest_digits(x: f64) -> (String, i32) {
    let ax = x.abs();
    let s = format!("{:e}", ax); // e.g. "1.2345e-5", "1e16"
    let (mant, exp) = s.split_once('e').expect("LowerExp has an exponent");
    let exp: i32 = exp.parse().expect("exponent");
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let digits = digits.trim_end_matches('0').to_string();
    let digits = if digits.is_empty() {
        "0".to_string()
    } else {
        digits
    };
    let n = digits.len();
    // exact expansion of x (at most 767 significant digits for an f64)
    let exact = format!("{:.800e}", ax);
    let (em, ee) = exact.split_once('e').unwrap();
    let ee: i32 = ee.parse().unwrap();
    let ed: String = em.chars().filter(|c| *c != '.').collect();
    let ed = ed.trim_end_matches('0');
    if ed.len() == n + 1 && ed.ends_with('5') {
        // x lies exactly halfway between D1 = ed[..n] and D2 = D1 + 1 ulp (in the n-th digit)
        let d1 = ed[..n].to_string();
        let last = d1.as_bytes()[n - 1] - b'0';
        let pick = if last % 2 == 0 {
            (d1.clone(), ee + 1)
        } else {
            // increment D1 in the last place
            let mut b: Vec<u8> = d1.clone().into_bytes();
            let mut k = n;
            let mut carry = true;
            while carry && k > 0 {
                k -= 1;
                if b[k] == b'9' {
                    b[k] = b'0';
                } else {
                    b[k] += 1;
                    carry = false;
                }
            }
            let mut e = ee + 1;
            if carry {
                b.insert(0, b'1');
                e += 1;
            }
            let st = String::from_utf8(b).unwrap();
            let st = st.trim_end_matches('0').to_string();
            (if st.is_empty() { "0".into() } else { st }, e)
        };
        let (pd, pe) = &pick;
        let back: f64 = format!("0.{}e{}", pd, pe).parse().unwrap();
        if back == ax {
            return pick;
        }
    }
    (digits, exp + 1)
}

/// Python `repr(float)` / `str(float)` (float_repr_style 'short').
pub fn py_float_repr(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf".into() } else { "inf".into() };
    }
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0.0".into()
        } else {
            "0.0".into()
        };
    }
    let sign = if x < 0.0 { "-" } else { "" };
    let (d, decpt) = shortest_digits(x);
    let n = d.len() as i32;
    let body = if decpt <= -4 || decpt > 16 {
        let e = decpt - 1;
        let mant = if n > 1 {
            format!("{}.{}", &d[..1], &d[1..])
        } else {
            d.clone()
        };
        format!("{}e{}{:02}", mant, if e < 0 { '-' } else { '+' }, e.abs())
    } else if decpt <= 0 {
        format!("0.{}{}", "0".repeat((-decpt) as usize), d)
    } else if decpt >= n {
        format!("{}{}.0", d, "0".repeat((decpt - n) as usize))
    } else {
        format!("{}.{}", &d[..decpt as usize], &d[decpt as usize..])
    };
    format!("{sign}{body}")
}

/// numpy `format_float_positional(x)` with defaults (unique=True, trim='k'): shortest round-trip
/// digits in positional notation, keeping a trailing '.' for integral values.
pub fn format_float_positional(x: f64) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x == 0.0 {
        return format!("{sign}0.");
    }
    let (d, decpt) = shortest_digits(x);
    let n = d.len() as i32;
    let body = if decpt <= 0 {
        format!("0.{}{}", "0".repeat((-decpt) as usize), d)
    } else if decpt >= n {
        format!("{}{}.", d, "0".repeat((decpt - n) as usize))
    } else {
        format!("{}.{}", &d[..decpt as usize], &d[decpt as usize..])
    };
    format!("{sign}{body}")
}

/// Python `'%.Nf' % x` (correctly rounded, ties-to-even on exact ties).
pub fn py_percent_f(x: f64, prec: usize) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf".into() } else { "inf".into() };
    }
    format!("{:.*}", prec, x)
}

/// Python `'%g' % x` (precision 6).
pub fn py_percent_g(x: f64) -> String {
    py_percent_g_prec(x, 6)
}

/// Python `'%.<p>g' % x`.
pub fn py_percent_g_prec(x: f64, p: usize) -> String {
    if x.is_nan() {
        return "nan".into();
    }
    if x.is_infinite() {
        return if x < 0.0 { "-inf".into() } else { "inf".into() };
    }
    let p = p.max(1);
    if x == 0.0 {
        return if x.is_sign_negative() {
            "-0".into()
        } else {
            "0".into()
        };
    }
    let s = format!("{:.*e}", p - 1, x); // correctly rounded to p significant digits
    let (mant, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    if exp < -4 || exp >= p as i32 {
        let mant = if mant.contains('.') {
            mant.trim_end_matches('0').trim_end_matches('.')
        } else {
            mant
        };
        format!(
            "{}e{}{:02}",
            mant,
            if exp < 0 { '-' } else { '+' },
            exp.abs()
        )
    } else {
        let decimals = (p as i32 - 1 - exp).max(0) as usize;
        let f = format!("{:.*}", decimals, x);
        if f.contains('.') {
            f.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            f
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repr() {
        assert_eq!(py_float_repr(1e-05), "1e-05");
        assert_eq!(py_float_repr(0.0001), "0.0001");
        assert_eq!(py_float_repr(1e16), "1e+16");
        assert_eq!(py_float_repr(1e15), "1000000000000000.0");
        assert_eq!(py_float_repr(12.0), "12.0");
        assert_eq!(py_float_repr(0.1), "0.1");
        assert_eq!(py_float_repr(-3.0), "-3.0");
        assert_eq!(py_float_repr(-0.0), "-0.0");
        assert_eq!(py_float_repr(1.5e-7), "1.5e-07");
        assert_eq!(
            py_float_repr(123456789012345680.0),
            "1.2345678901234568e+17"
        );
        assert_eq!(
            py_float_repr(1.7976931348623157e308),
            "1.7976931348623157e+308"
        );
        assert_eq!(py_float_repr(5e-324), "5e-324");
        assert_eq!(py_float_repr(0.30000000000000004), "0.30000000000000004");
        assert_eq!(py_float_repr(f64::NAN), "nan");
        assert_eq!(py_float_repr(f64::NEG_INFINITY), "-inf");
        assert_eq!(py_float_repr(9999999999999998.0), "9999999999999998.0");
        // exact decimal tie between two 17-digit candidates: CPython picks the even digit
        assert_eq!(
            py_float_repr(f64::from_bits(0x431402b467596e55)),
            "1408118346374037.2"
        );
        assert_eq!(
            format_float_positional(f64::from_bits(0x431402b467596e55)),
            "1408118346374037.2"
        );
    }

    #[test]
    fn positional() {
        assert_eq!(format_float_positional(1.0), "1.");
        assert_eq!(format_float_positional(-1.0), "-1.");
        assert_eq!(format_float_positional(123.0), "123.");
        assert_eq!(format_float_positional(437.0), "437.");
        assert_eq!(format_float_positional(0.5), "0.5");
        assert_eq!(format_float_positional(1e-07), "0.0000001");
        assert_eq!(format_float_positional(1e16), "10000000000000000.");
        assert_eq!(format_float_positional(-0.0), "-0.");
        assert_eq!(format_float_positional(f64::INFINITY), "inf");
        assert_eq!(format_float_positional(f64::NAN), "nan");
        assert_eq!(format_float_positional(0.1 + 0.2), "0.30000000000000004");
    }

    #[test]
    fn percent_f() {
        assert_eq!(py_percent_f(0.5, 6), "0.500000");
        assert_eq!(py_percent_f(1.0 / 3.0, 10), "0.3333333333");
        assert_eq!(py_percent_f(0.1, 20), "0.10000000000000000555");
        assert_eq!(py_percent_f(0.125, 2), "0.12");
        assert_eq!(py_percent_f(0.375, 2), "0.38");
        assert_eq!(py_percent_f(2.5, 0), "2");
        assert_eq!(py_percent_f(3.5, 0), "4");
        assert_eq!(py_percent_f(0.5, 0), "0");
        assert_eq!(py_percent_f(-0.0, 6), "-0.000000");
        assert_eq!(py_percent_f(-1e-10, 6), "-0.000000");
        assert_eq!(py_percent_f(3.17e-11, 6), "0.000000");
        assert_eq!(py_percent_f(f64::INFINITY, 6), "inf");
        assert_eq!(py_percent_f(f64::NAN, 6), "nan");
        assert_eq!(py_percent_f(42.125, 20), "42.12500000000000000000");
        assert_eq!(py_percent_f(1e22, 2), "10000000000000000000000.00");
    }

    #[test]
    fn percent_g() {
        assert_eq!(py_percent_g(0.1234567), "0.123457");
        assert_eq!(py_percent_g(1234567.0), "1.23457e+06");
        assert_eq!(py_percent_g(123456.0), "123456");
        assert_eq!(py_percent_g(100.0), "100");
        assert_eq!(py_percent_g(0.0001), "0.0001");
        assert_eq!(py_percent_g(0.00001), "1e-05");
        assert_eq!(py_percent_g(2.5), "2.5");
        assert_eq!(py_percent_g(0.0), "0");
        assert_eq!(py_percent_g(-0.0), "-0");
        assert_eq!(py_percent_g(999999.5), "1e+06");
        assert_eq!(py_percent_g(f64::NAN), "nan");
    }
}
