//! Line splitting.
//!
//! Two worlds:
//! * **byte tools** (coreutils `sort`/`join`/`cat`, gawk, Perl): records end at `\n`; a final record
//!   without `\n` still counts; `\r` is ordinary data.
//! * **Python 3 text mode** (`open(path)` with the default `newline=None`): the file is decoded as
//!   UTF-8 (strict: invalid bytes raise `UnicodeDecodeError`, which fails the job) and `\r\n`, `\r`
//!   and `\n` all end a line (universal newlines).
use anyhow::{bail, Result};

/// Records as coreutils/awk/Perl read them: split on `\n`, the trailing empty piece after a final
/// `\n` is not a record. `b""` -> `[]`, `b"a"` -> `["a"]`, `b"a\n\nb\n"` -> `["a", "", "b"]`.
pub fn byte_lines(data: &[u8]) -> Vec<&[u8]> {
    let mut v: Vec<&[u8]> = data.split(|&b| b == b'\n').collect();
    if v.last().is_some_and(|l| l.is_empty()) {
        v.pop();
    }
    v
}

/// Decode as Python would for `open(path)` under a UTF-8 locale (strict errors).
pub fn py_decode(data: &[u8]) -> Result<&str> {
    match std::str::from_utf8(data) {
        Ok(s) => Ok(s),
        Err(e) => bail!(
            "UnicodeDecodeError: 'utf-8' codec can't decode byte 0x{:02x} in position {}",
            data[e.valid_up_to()],
            e.valid_up_to()
        ),
    }
}

/// Lines exactly as Python 3 iterates a text-mode file (`for line in open(path)`), with the line
/// terminator removed. Universal newlines: `\r\n`, a lone `\r` and `\n` each end a line, so the
/// returned lines never contain `\r` or `\n`. A final line without terminator is yielded when
/// non-empty. The number of items equals the number of Python iterations (physical lines).
pub fn py_text_lines(data: &[u8]) -> Result<Vec<String>> {
    let s = py_decode(data)?;
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\n' => {
                out.push(s[start..i].to_string());
                i += 1;
                start = i;
            }
            b'\r' => {
                out.push(s[start..i].to_string());
                i += if i + 1 < b.len() && b[i + 1] == b'\n' {
                    2
                } else {
                    1
                };
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < b.len() {
        out.push(s[start..].to_string());
    }
    Ok(out)
}

/// Like [`py_text_lines`] but keeps whether each line had a terminator (`readline()` semantics:
/// the returned string would end in `\n`).
pub fn py_text_lines_term(data: &[u8]) -> Result<Vec<(String, bool)>> {
    let s = py_decode(data)?;
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\n' => {
                out.push((s[start..i].to_string(), true));
                i += 1;
                start = i;
            }
            b'\r' => {
                out.push((s[start..i].to_string(), true));
                i += if i + 1 < b.len() && b[i + 1] == b'\n' {
                    2
                } else {
                    1
                };
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < b.len() {
        out.push((s[start..].to_string(), false));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn byte_lines_basic() {
        assert!(byte_lines(b"").is_empty());
        assert_eq!(byte_lines(b"a"), vec![&b"a"[..]]);
        assert_eq!(byte_lines(b"a\n"), vec![&b"a"[..]]);
        assert_eq!(
            byte_lines(b"a\n\nb\r\n"),
            vec![&b"a"[..], &b""[..], &b"b\r"[..]]
        );
        assert_eq!(byte_lines(b"\n"), vec![&b""[..]]);
    }

    #[test]
    fn py_lines_universal_newlines() {
        assert!(py_text_lines(b"").unwrap().is_empty());
        assert_eq!(
            py_text_lines(b"a\r\nb\rc\nd").unwrap(),
            vec!["a", "b", "c", "d"]
        );
        assert_eq!(py_text_lines(b"a\r\r\n").unwrap(), vec!["a", ""]);
        assert_eq!(py_text_lines(b"\n\n").unwrap(), vec!["", ""]);
        assert!(py_text_lines(b"a\xffb\n").is_err());
        let t = py_text_lines_term(b"x\ny").unwrap();
        assert_eq!(t, vec![("x".to_string(), true), ("y".to_string(), false)]);
    }
}
