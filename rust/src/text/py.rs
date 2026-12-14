//! Python 3 semantics needed by the ported scripts: `int()`, `str.isspace`/`strip`/`split()`,
//! sequence indexing and slicing (code points), and the `re` operations the tools use
//! (`search`, `match`, `sub` with Python replacement templates and 3.7+ empty-match rules).
use anyhow::{anyhow, bail, Result};
use regex::Regex;

/// `str.isspace()` for one character (Unicode White_Space plus the ASCII separators
/// U+001C..U+001F, which Python also treats as whitespace).
pub fn is_space(c: char) -> bool {
    c.is_whitespace() || ('\u{1c}'..='\u{1f}').contains(&c)
}

/// `str.strip()` (no argument).
pub fn strip(s: &str) -> &str {
    s.trim_matches(is_space)
}

/// `str.rstrip()` (no argument).
pub fn rstrip(s: &str) -> &str {
    s.trim_end_matches(is_space)
}

/// `str.split(None, maxsplit)`; `maxsplit < 0` means unlimited.
pub fn split_ws(s: &str, maxsplit: i64) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = s.trim_start_matches(is_space);
    while !rest.is_empty() {
        if maxsplit >= 0 && out.len() as i64 >= maxsplit {
            out.push(rest.to_string());
            break;
        }
        match rest.find(is_space) {
            Some(p) => {
                out.push(rest[..p].to_string());
                rest = rest[p..].trim_start_matches(is_space);
            }
            None => {
                out.push(rest.to_string());
                break;
            }
        }
    }
    out
}

/// `int(s)` for a str: surrounding whitespace, optional sign, ASCII digits with single
/// underscores between digits. Returns None where Python raises ValueError.
pub fn int(s: &str) -> Option<i64> {
    let t = strip(s);
    let (neg, digits) = match t.as_bytes().first() {
        Some(b'+') => (false, &t[1..]),
        Some(b'-') => (true, &t[1..]),
        _ => (false, t),
    };
    if digits.is_empty()
        || digits.starts_with('_')
        || digits.ends_with('_')
        || digits.contains("__")
    {
        return None;
    }
    let mut v: i64 = 0;
    for c in digits.chars() {
        if c == '_' {
            continue;
        }
        let d = c.to_digit(10)? as i64;
        v = v.checked_mul(10)?.checked_add(d)?;
    }
    Some(if neg { -v } else { v })
}

/// Python sequence indexing `seq[i]` (negative counts from the end); None = IndexError.
pub fn index<T>(seq: &[T], i: i64) -> Option<&T> {
    let n = seq.len() as i64;
    let j = if i < 0 { i + n } else { i };
    if j < 0 || j >= n {
        None
    } else {
        seq.get(j as usize)
    }
}

/// Python slice bounds `[start:stop]` (step 1) for a sequence of length `n`.
pub fn slice_bounds(n: usize, start: Option<i64>, stop: Option<i64>) -> (usize, usize) {
    let n = n as i64;
    let norm = |v: Option<i64>, default: i64| -> i64 {
        match v {
            None => default,
            Some(x) if x < 0 => (x + n).max(0),
            Some(x) => x.min(n),
        }
    };
    let a = norm(start, 0);
    let b = norm(stop, n);
    if b <= a {
        (a as usize, a as usize)
    } else {
        (a as usize, b as usize)
    }
}

/// `s[start:stop]` on a str (code points).
pub fn str_slice(s: &str, start: Option<i64>, stop: Option<i64>) -> String {
    let chars: Vec<char> = s.chars().collect();
    let (a, b) = slice_bounds(chars.len(), start, stop);
    chars[a..b].iter().collect()
}

/// Translate a Python `re` pattern to the Rust `regex` dialect (the few spellings that differ).
fn translate_pattern(p: &str) -> String {
    let mut out = String::with_capacity(p.len());
    let mut it = p.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('Z') => out.push_str(r"\z"),
                Some(n) => {
                    out.push('\\');
                    out.push(n);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A compiled Python regular expression (str pattern, no flags).
pub struct PyRe {
    re: Regex,
    anchored: Regex,
}

/// One piece of a parsed `re.sub` replacement template.
enum Piece {
    Lit(String),
    Group(usize),
    Named(String),
}

impl PyRe {
    pub fn new(pattern: &str) -> Result<PyRe> {
        let t = translate_pattern(pattern);
        let re = Regex::new(&t).map_err(|e| anyhow!("re.error: bad pattern {pattern:?}: {e}"))?;
        let anchored = Regex::new(&format!(r"\A(?:{t})"))
            .map_err(|e| anyhow!("re.error: bad pattern {pattern:?}: {e}"))?;
        Ok(PyRe { re, anchored })
    }

    /// `re.search(p, s) is not None`
    pub fn search(&self, s: &str) -> bool {
        self.re.is_match(s)
    }

    /// `re.match(p, s) is not None` (anchored at the start only).
    pub fn is_match_start(&self, s: &str) -> bool {
        self.anchored.is_match(s)
    }

    pub fn captures_len(&self) -> usize {
        self.re.captures_len()
    }

    /// Group `n` of the first match (`re.search(...).group(n)`), None if no match.
    pub fn search_group(&self, s: &str, n: usize) -> Option<Option<String>> {
        self.re
            .captures(s)
            .map(|c| c.get(n).map(|m| m.as_str().to_string()))
    }

    fn parse_template(&self, repl: &str) -> Result<Vec<Piece>> {
        let mut pieces = Vec::new();
        let mut lit = String::new();
        let chars: Vec<char> = repl.chars().collect();
        let mut i = 0;
        let ngroups = self.re.captures_len(); // includes group 0
        while i < chars.len() {
            let c = chars[i];
            if c != '\\' {
                lit.push(c);
                i += 1;
                continue;
            }
            i += 1;
            let Some(&n) = chars.get(i) else {
                bail!("re.error: bad escape (end of pattern)")
            };
            match n {
                'g' => {
                    if chars.get(i + 1) != Some(&'<') {
                        bail!("re.error: missing <");
                    }
                    let end = chars[i + 2..]
                        .iter()
                        .position(|&x| x == '>')
                        .ok_or_else(|| anyhow!("re.error: missing >"))?;
                    let name: String = chars[i + 2..i + 2 + end].iter().collect();
                    if !lit.is_empty() {
                        pieces.push(Piece::Lit(std::mem::take(&mut lit)));
                    }
                    if let Ok(g) = name.parse::<usize>() {
                        if g >= ngroups {
                            bail!("re.error: invalid group reference {g}");
                        }
                        pieces.push(Piece::Group(g));
                    } else {
                        if !self.re.capture_names().any(|x| x == Some(name.as_str())) {
                            bail!("IndexError: unknown group name '{name}'");
                        }
                        pieces.push(Piece::Named(name));
                    }
                    i += 3 + end;
                }
                '0' => {
                    // octal escape: \0, \0o, \0oo
                    let mut v = 0u32;
                    let mut j = i + 1;
                    while j < chars.len() && j < i + 3 && ('0'..='7').contains(&chars[j]) {
                        v = v * 8 + chars[j].to_digit(8).unwrap();
                        j += 1;
                    }
                    lit.push(char::from_u32(v).unwrap_or('\0'));
                    i = j;
                }
                '1'..='9' => {
                    // \ooo octal (three octal digits) or group reference (1-2 digits)
                    if i + 2 < chars.len()
                        && ('0'..='7').contains(&n)
                        && ('0'..='7').contains(&chars[i + 1])
                        && ('0'..='7').contains(&chars[i + 2])
                    {
                        let v = n.to_digit(8).unwrap() * 64
                            + chars[i + 1].to_digit(8).unwrap() * 8
                            + chars[i + 2].to_digit(8).unwrap();
                        if v > 0o377 {
                            bail!("re.error: octal escape value outside of range 0-0o377");
                        }
                        lit.push(char::from_u32(v).unwrap());
                        i += 3;
                        continue;
                    }
                    let mut g = n.to_digit(10).unwrap() as usize;
                    i += 1;
                    if i < chars.len() && chars[i].is_ascii_digit() {
                        g = g * 10 + chars[i].to_digit(10).unwrap() as usize;
                        i += 1;
                    }
                    if g >= ngroups {
                        bail!("re.error: invalid group reference {g}");
                    }
                    if !lit.is_empty() {
                        pieces.push(Piece::Lit(std::mem::take(&mut lit)));
                    }
                    pieces.push(Piece::Group(g));
                }
                'n' => {
                    lit.push('\n');
                    i += 1;
                }
                't' => {
                    lit.push('\t');
                    i += 1;
                }
                'r' => {
                    lit.push('\r');
                    i += 1;
                }
                'f' => {
                    lit.push('\x0c');
                    i += 1;
                }
                'v' => {
                    lit.push('\x0b');
                    i += 1;
                }
                'a' => {
                    lit.push('\x07');
                    i += 1;
                }
                'b' => {
                    lit.push('\x08');
                    i += 1;
                }
                '\\' => {
                    lit.push('\\');
                    i += 1;
                }
                x if x.is_ascii_alphabetic() => bail!("re.error: bad escape \\{x}"),
                x => {
                    lit.push('\\');
                    lit.push(x);
                    i += 1;
                }
            }
        }
        if !lit.is_empty() {
            pieces.push(Piece::Lit(lit));
        }
        Ok(pieces)
    }

    /// `re.sub(pattern, repl, s)` (count=0) with Python 3.7+ semantics: an empty match directly
    /// after a previous match is allowed, but an empty match may not repeat at the same position.
    pub fn sub(&self, repl: &str, s: &str) -> Result<String> {
        let pieces = self.parse_template(repl)?;
        let mut out = String::with_capacity(s.len());
        let mut last = 0usize; // end of text copied so far
        let mut pos = 0usize;
        let mut must_advance = false;
        while pos <= s.len() {
            let Some(caps) = self.re.captures_at(s, pos) else {
                break;
            };
            let m = caps.get(0).unwrap();
            if must_advance && m.start() == pos && m.end() == pos {
                // empty match at the same position as the previous empty match: retry one char later
                match s[pos..].chars().next() {
                    Some(c) => {
                        pos += c.len_utf8();
                        must_advance = false;
                        // A match found from the new position must not be empty at `pos - c`.
                        continue;
                    }
                    None => break,
                }
            }
            out.push_str(&s[last..m.start()]);
            for p in &pieces {
                match p {
                    Piece::Lit(l) => out.push_str(l),
                    Piece::Group(g) => {
                        if let Some(x) = caps.get(*g) {
                            out.push_str(x.as_str())
                        }
                    }
                    Piece::Named(n) => {
                        if let Some(x) = caps.name(n) {
                            out.push_str(x.as_str())
                        }
                    }
                }
            }
            last = m.end();
            must_advance = m.start() == m.end();
            pos = m.end();
        }
        out.push_str(&s[last..]);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ints_and_slices() {
        assert_eq!(int(" 12 "), Some(12));
        assert_eq!(int("-3"), Some(-3));
        assert_eq!(int("1_0"), Some(10));
        assert_eq!(int("c5"), None);
        assert_eq!(int(""), None);
        assert_eq!(str_slice("read_1", Some(0), Some(-2)), "read");
        assert_eq!(str_slice("a", Some(0), Some(-2)), "");
        assert_eq!(str_slice("héllo", Some(1), None), "éllo");
        assert_eq!(index(&[1, 2, 3], -1), Some(&3));
        assert_eq!(index(&[1, 2, 3], 3), None);
    }

    #[test]
    fn whitespace_split() {
        assert_eq!(split_ws("  a b  c  ", 1), vec!["a", "b  c  "]);
        assert_eq!(split_ws("a   ", 1), vec!["a"]);
        assert_eq!(split_ws("", 1), Vec::<String>::new());
        assert_eq!(rstrip("x \t\r\n"), "x");
    }

    #[test]
    fn re_sub_semantics() {
        let r = PyRe::new("x*").unwrap();
        assert_eq!(r.sub("-", "abxd").unwrap(), "-a-b--d-");
        let r = PyRe::new("/ccs").unwrap();
        assert_eq!(r.sub("", "m1/12/ccs/ccs").unwrap(), "m1/12");
        let r = PyRe::new(r"(\d+)/(\d+)").unwrap();
        assert_eq!(r.sub(r"\2-\1\g<1>", "a 12/34 b").unwrap(), "a 34-1212 b");
        let r = PyRe::new("^CGT.*ATG").unwrap();
        assert_eq!(r.sub("ATG", "CGTxATGyATGz").unwrap(), "ATGz");
        assert!(PyRe::new("a").unwrap().sub(r"\q", "a").is_err());
        let r = PyRe::new("#").unwrap();
        assert!(r.is_match_start("#x"));
        assert!(!r.is_match_start("x#"));
        assert!(r.search("x#"));
    }
}
