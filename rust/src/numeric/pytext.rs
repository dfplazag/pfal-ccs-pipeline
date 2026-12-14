//! Python 3 text-mode reading semantics: UTF-8 decoding, universal newlines, `str.isspace()`.

/// `str.isspace()` for one character (Unicode White_Space plus the bidi B/S/WS separators U+001C..U+001F).
pub fn is_py_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// Python `str.strip()` with no argument.
pub fn py_strip(s: &str) -> &str {
    s.trim_matches(is_py_space)
}

/// Lines of `text` as Python yields them when iterating a file opened in text mode with universal
/// newlines (`\n`, `\r\n` and a lone `\r` all end a line), with the line terminator removed.
/// A final line without terminator is included; no empty line is produced after a final terminator.
pub fn universal_lines(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'\n' => {
                out.push(&text[start..i]);
                i += 1;
                start = i;
            }
            b'\r' => {
                out.push(&text[start..i]);
                i += 1;
                if i < b.len() && b[i] == b'\n' {
                    i += 1;
                }
                start = i;
            }
            _ => i += 1,
        }
    }
    if start < b.len() {
        out.push(&text[start..]);
    }
    out
}

/// Result of decoding a file the way CPython's `TextIOWrapper` iterates it (UTF-8, strict).
pub struct PyText {
    /// Text whose complete lines are yielded before any decoding error is raised.
    pub text: String,
    /// True if a `UnicodeDecodeError` is raised after the lines in `text` were yielded.
    pub error: bool,
}

/// Decode like a Python 3 text-mode file object (`open(path)` under a UTF-8 locale, strict errors).
///
/// CPython reads and decodes 8192-byte chunks (`_CHUNK_SIZE`, one `read1()` per chunk). On an invalid
/// sequence, the error is raised when the chunk containing it is decoded: only lines completed in the
/// earlier chunks have been yielded. This returns that prefix (only its terminated lines are seen: a
/// trailing partial line or a trailing `\r` is still pending when the error is raised).
pub fn decode_like_python(bytes: &[u8]) -> PyText {
    match std::str::from_utf8(bytes) {
        Ok(s) => PyText {
            text: s.to_string(),
            error: false,
        },
        Err(e) => {
            let bad = e.valid_up_to();
            let chunk_start = (bad / 8192) * 8192;
            // bytes [0, chunk_start) were decoded; an incomplete trailing sequence stays pending
            let mut end = chunk_start;
            while end > 0 && std::str::from_utf8(&bytes[..end]).is_err() {
                end -= 1;
            }
            let decoded = std::str::from_utf8(&bytes[..end]).unwrap_or("");
            // keep only terminated lines; a trailing '\r' is held back (it may start a "\r\n")
            let mut cut = decoded.len();
            let db = decoded.as_bytes();
            while cut > 0 && db[cut - 1] != b'\n' && db[cut - 1] != b'\r' {
                cut -= 1;
            }
            if cut > 0 && db[cut - 1] == b'\r' {
                cut -= 1;
                // the lines before this '\r' are complete
                while cut > 0 && db[cut - 1] != b'\n' && db[cut - 1] != b'\r' {
                    cut -= 1;
                }
            }
            PyText {
                text: decoded[..cut].to_string(),
                error: true,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn universal_newlines() {
        assert_eq!(universal_lines("a\nb\r\nc\rd"), vec!["a", "b", "c", "d"]);
        assert_eq!(universal_lines("a\n\nb\n"), vec!["a", "", "b"]);
        assert_eq!(universal_lines(""), Vec::<&str>::new());
        assert_eq!(universal_lines("\n"), vec![""]);
        assert_eq!(universal_lines("x\r\r\n"), vec!["x", ""]);
    }

    #[test]
    fn py_whitespace() {
        assert_eq!(py_strip("\u{1f} 1 \u{a0}\u{3000}"), "1");
        assert!(is_py_space('\u{85}'));
        assert!(!is_py_space('\u{200b}'));
    }

    #[test]
    fn decode_error_chunking() {
        let mut b = Vec::new();
        for _ in 0..1000 {
            b.extend_from_slice(b"line\tx\n"); // 7000 bytes
        }
        b.extend_from_slice(b"ab\xffcd\n");
        let t = decode_like_python(&b);
        assert!(t.error);
        assert_eq!(t.text, ""); // the bad byte is in the first 8192-byte chunk
        let mut b = vec![b'a'; 8190];
        b.extend_from_slice(b"\nxyz\n");
        b.extend_from_slice(&[b'q'; 9000]);
        b.push(0xff);
        let t = decode_like_python(&b);
        assert!(t.error);
        assert_eq!(t.text.len(), 8195);
    }
}
