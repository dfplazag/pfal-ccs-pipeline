//! Python 3 `int(str)` and `float(str)` grammars (CPython `PyLong_FromUnicodeObject`,
//! `PyFloat_FromString`), for ASCII digits.
//!
//! Surrounding whitespace: ASCII `" \t\n\x0b\x0c\r"` (C `Py_ISSPACE`) plus non-ASCII Unicode
//! spaces (mapped to ' ' by `_PyUnicode_TransformDecimalAndSpaceToASCII`). Unlike `str.strip()`,
//! U+001C..U+001F are *not* stripped. That is exactly Rust's `char::is_whitespace`.

/// Whitespace accepted around numbers by `int(str)` / `float(str)`.
pub fn is_num_space(c: char) -> bool {
    c.is_whitespace()
}

/// CPython >= 3.11 refuses `int()` of decimal strings with more than 4300 digits (`sys.int_info`).
pub const INT_MAX_STR_DIGITS: usize = 4300;

/// Outcome of Python `int(s)` (base 10).
#[derive(Debug, Clone, PartialEq)]
pub enum PyInt {
    /// Value fits in i128.
    Small(i128),
    /// Valid Python int literal whose value does not fit in i128.
    Big,
}

/// Python `int(s)`: optional surrounding whitespace, optional sign, ASCII digits with single
/// underscores allowed between digits. `None` = `ValueError`.
pub fn py_int(s: &str) -> Option<PyInt> {
    let t = s.trim_matches(is_num_space);
    let b = t.as_bytes();
    let mut i = 0;
    let mut neg = false;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        neg = b[i] == b'-';
        i += 1;
    }
    if i >= b.len() || !b[i].is_ascii_digit() {
        return None;
    }
    let mut digits = 0usize;
    let mut val: Option<i128> = Some(0);
    let mut prev_us = false;
    while i < b.len() {
        let c = b[i];
        if c == b'_' {
            if prev_us {
                return None;
            }
            prev_us = true;
        } else if c.is_ascii_digit() {
            prev_us = false;
            digits += 1;
            val = val.and_then(|v| v.checked_mul(10)).and_then(|v| {
                let d = (c - b'0') as i128;
                if neg {
                    v.checked_sub(d)
                } else {
                    v.checked_add(d)
                }
            });
        } else {
            return None;
        }
        i += 1;
    }
    if prev_us {
        return None;
    }
    if digits > INT_MAX_STR_DIGITS {
        // leading zeros count too in CPython's check (it counts the whole digit string)
        return None;
    }
    Some(match val {
        Some(v) => PyInt::Small(v),
        None => PyInt::Big,
    })
}

/// CPython `_Py_string_to_number_with_underscores`: underscores only between digits; removed.
fn strip_underscores(s: &str) -> Option<String> {
    if !s.contains('_') {
        return Some(s.to_string());
    }
    let mut out = String::with_capacity(s.len());
    let mut prev = '\0';
    for c in s.chars() {
        if c == '_' {
            if !prev.is_ascii_digit() {
                return None;
            }
        } else {
            if prev == '_' && !c.is_ascii_digit() {
                return None;
            }
            out.push(c);
        }
        prev = c;
    }
    if prev == '_' {
        return None;
    }
    Some(out)
}

/// Python `float(s)` for a `str` argument. `None` = `ValueError`.
pub fn py_float(s: &str) -> Option<f64> {
    let t = s.trim_matches(is_num_space);
    if t.is_empty() || !t.is_ascii() {
        return None;
    }
    let t = strip_underscores(t)?;
    // Python grammar: [sign] (digits [. digits*] | . digits) [e [sign] digits] | [sign] (inf|infinity|nan)
    // Rust's f64::from_str accepts exactly this language (case-insensitive inf/infinity/nan).
    let b = t.as_bytes();
    // reject forms Rust might accept but Python does not (none known), and guard odd chars early
    if b.iter()
        .any(|&c| !(c.is_ascii_alphanumeric() || c == b'.' || c == b'+' || c == b'-'))
    {
        return None;
    }
    t.parse::<f64>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ints() {
        assert_eq!(py_int(" 12 "), Some(PyInt::Small(12)));
        assert_eq!(py_int("+3"), Some(PyInt::Small(3)));
        assert_eq!(py_int("-0"), Some(PyInt::Small(0)));
        assert_eq!(py_int("007"), Some(PyInt::Small(7)));
        assert_eq!(py_int("1_000"), Some(PyInt::Small(1000)));
        assert_eq!(py_int("1__0"), None);
        assert_eq!(py_int("_1"), None);
        assert_eq!(py_int("1_"), None);
        assert_eq!(py_int("1.0"), None);
        assert_eq!(py_int("1e3"), None);
        assert_eq!(py_int("0x10"), None);
        assert_eq!(py_int(""), None);
        assert_eq!(py_int("- 1"), None);
        assert_eq!(py_int("\u{a0}5\t"), Some(PyInt::Small(5)));
        assert_eq!(py_int("98\u{1c}"), None); // str.isspace() but not stripped by int()
        assert_eq!(
            py_int("170141183460469231731687303715884105728"),
            Some(PyInt::Big)
        );
        assert_eq!(py_int(&"9".repeat(4300)), Some(PyInt::Big));
        assert_eq!(py_int(&"9".repeat(4301)), None);
    }

    #[test]
    fn floats() {
        assert_eq!(py_float("1e3"), Some(1000.0));
        assert_eq!(py_float(".5"), Some(0.5));
        assert_eq!(py_float("1."), Some(1.0));
        assert_eq!(py_float(" 1.5 "), Some(1.5));
        assert_eq!(py_float("+.5E-1"), Some(0.05));
        assert_eq!(py_float("inf"), Some(f64::INFINITY));
        assert_eq!(py_float("-Infinity"), Some(f64::NEG_INFINITY));
        assert!(py_float("nan").unwrap().is_nan());
        assert!(py_float("-NaN").unwrap().is_nan());
        assert_eq!(py_float("1_0.5"), Some(10.5));
        assert_eq!(py_float("1_0.5_"), None);
        assert_eq!(py_float("1._5"), None);
        assert_eq!(py_float("1e"), None);
        assert_eq!(py_float("."), None);
        assert_eq!(py_float("NA"), None);
        assert_eq!(py_float(""), None);
        assert_eq!(py_float("1e400"), Some(f64::INFINITY));
        assert_eq!(py_float("0x1p3"), None);
        assert_eq!(py_float("infinit"), None);
    }
}
