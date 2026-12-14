//! Galaxy-side helpers: typed access to the step's tool-state parameters, the parameter
//! sanitizers applied when Cheetah renders a text parameter, and shell/awk literal handling for
//! values pasted into command lines (element identifiers).
use crate::io::{Element, Job};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::path::PathBuf;

/// Parameter at `path`, or None when absent / null.
pub fn opt<'a>(job: &'a Job, path: &str) -> Option<&'a Value> {
    match job.param(path) {
        Ok(Value::Null) | Err(_) => None,
        Ok(v) => Some(v),
    }
}

/// Render a parameter as Cheetah would (`str(value)`): strings verbatim, lists comma-joined,
/// booleans `True`/`False`, null `None`.
pub fn render(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => "None".to_string(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => a.iter().map(render).collect::<Vec<_>>().join(","),
        Value::Object(_) => v.to_string(),
    }
}

/// String parameter (`""` when absent/null).
pub fn s(job: &Job, path: &str) -> String {
    match opt(job, path) {
        None => String::new(),
        Some(v) => render(v),
    }
}

/// Required string parameter.
pub fn req(job: &Job, path: &str) -> Result<String> {
    Ok(render(job.param(path)?))
}

/// Boolean parameter (Galaxy stores true/false, sometimes as strings); absent = false.
pub fn b(job: &Job, path: &str) -> Result<bool> {
    match opt(job, path) {
        None => Ok(false),
        Some(Value::Bool(x)) => Ok(*x),
        Some(Value::String(x)) => match x.to_ascii_lowercase().as_str() {
            "true" | "yes" | "1" | "on" => Ok(true),
            "false" | "no" | "0" | "off" | "" => Ok(false),
            other => bail!("parameter {path:?}: not a boolean: {other:?}"),
        },
        Some(Value::Number(n)) => Ok(n.as_f64().unwrap_or(0.0) != 0.0),
        Some(other) => bail!("parameter {path:?}: not a boolean: {other}"),
    }
}

/// Integer parameter (number or numeric string, optionally with a leading `c` as data_column
/// values sometimes carry).
pub fn int(job: &Job, path: &str) -> Result<i64> {
    let v = job.param(path)?;
    let txt = render(v);
    let t = txt.trim();
    let t = t.strip_prefix('c').unwrap_or(t);
    t.parse::<i64>()
        .map_err(|_| anyhow!("parameter {path:?}: not an integer: {txt:?}"))
}

/// Positive 1-based column number parameter.
pub fn column(job: &Job, path: &str) -> Result<usize> {
    let c = int(job, path)?;
    if c < 1 {
        bail!("parameter {path:?}: column must be >= 1, got {c}");
    }
    Ok(c as usize)
}

// ----------------------------------------------------------------------------------------------
// Sanitizers (galaxy.util.sanitize_param and <sanitizer> elements)
// ----------------------------------------------------------------------------------------------

fn default_valid(c: char) -> bool {
    c.is_ascii_alphanumeric() || " -=_.()/+*^,:?!".contains(c)
}

fn default_mapped(c: char) -> Option<&'static str> {
    Some(match c {
        '>' => "__gt__",
        '<' => "__lt__",
        '\'' => "__sq__",
        '"' => "__dq__",
        '[' => "__ob__",
        ']' => "__cb__",
        '{' => "__oc__",
        '}' => "__cc__",
        '@' => "__at__",
        '\n' => "__cn__",
        '\r' => "__cr__",
        '\t' => "__tc__",
        '#' => "__pd__",
        _ => return None,
    })
}

/// Galaxy's default text-parameter sanitizer (`sanitize_param`): valid characters pass, the
/// mapped ones become `__gt__`-style tokens, everything else becomes `X`.
pub fn sanitize_default(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if default_valid(c) {
            out.push(c);
        } else if let Some(m) = default_mapped(c) {
            out.push_str(m);
        } else {
            out.push('X');
        }
    }
    out
}

/// Python `string.printable`.
pub fn is_printable(c: char) -> bool {
    c.is_ascii_alphanumeric() || c.is_ascii_punctuation() || " \t\n\r\x0b\x0c".contains(c)
}

/// `<sanitizer><valid initial="string.printable"><remove value="'"/></valid></sanitizer>`
/// (no mapping): `'` and non-printable characters become `invalid` (default `X`).
pub fn sanitize_printable_no_quote(s: &str, invalid: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if is_printable(c) && c != '\'' {
            out.push(c);
        } else {
            out.push_str(invalid);
        }
    }
    out
}

// ----------------------------------------------------------------------------------------------
// awk / printf literals
// ----------------------------------------------------------------------------------------------

/// Value of an awk string literal body (`"..."` contents) as gawk parses it: `\\ \" \/ \a \b \f
/// \n \r \t \v`, octal `\ooo`, hex `\xhh`; other escapes yield the character itself.
pub fn awk_unescape(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'\\' || i + 1 >= b.len() {
            out.push(b[i]);
            i += 1;
            continue;
        }
        let c = b[i + 1];
        i += 2;
        match c {
            b'n' => out.push(b'\n'),
            b't' => out.push(b'\t'),
            b'r' => out.push(b'\r'),
            b'a' => out.push(7),
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'v' => out.push(11),
            b'0'..=b'7' => {
                let mut v = (c - b'0') as u32;
                let mut k = 0;
                while k < 2 && i < b.len() && (b'0'..=b'7').contains(&b[i]) {
                    v = v * 8 + (b[i] - b'0') as u32;
                    i += 1;
                    k += 1;
                }
                out.push(v as u8);
            }
            b'x' => {
                let mut v = 0u32;
                let mut k = 0;
                while k < 2 && i < b.len() && b[i].is_ascii_hexdigit() {
                    v = v * 16 + (b[i] as char).to_digit(16).unwrap();
                    i += 1;
                    k += 1;
                }
                if k == 0 {
                    out.extend_from_slice(b"\\x");
                } else {
                    out.push(v as u8);
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// Output of a printf format that contains no conversions other than `%%` (awk printf / shell
/// printf with a literal format): backslash escapes are expected to be already resolved.
pub fn printf_literal(fmt: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(fmt.len());
    let mut i = 0;
    while i < fmt.len() {
        if fmt[i] == b'%' && i + 1 < fmt.len() && fmt[i + 1] == b'%' {
            out.push(b'%');
            i += 2;
        } else {
            out.push(fmt[i]);
            i += 1;
        }
    }
    out
}

/// Elements of a dataset input that may arrive either as one `--in NAME=` or as a
/// `--in-list NAME=` manifest (multiple="true" inputs).
pub fn datasets(job: &Job, name: &str) -> Vec<Element> {
    if let Some(l) = job.input_lists.get(name) {
        return l.clone();
    }
    if let Some(p) = job.inputs.get(name) {
        return vec![Element {
            identifier: name.to_string(),
            path: p.clone(),
        }];
    }
    Vec::new()
}

/// All inputs named `<prefix>_<N>|<suffix>` (repeat blocks) in numeric N order.
pub fn repeat_inputs(job: &Job, prefix: &str, suffix: &str) -> Vec<(usize, Vec<PathBuf>)> {
    let mut v: Vec<(usize, Vec<PathBuf>)> = Vec::new();
    let pre = format!("{prefix}_");
    let suf = format!("|{suffix}");
    for (k, p) in job.inputs.iter() {
        if let Some(n) = k
            .strip_prefix(&pre)
            .and_then(|r| r.strip_suffix(&suf))
            .and_then(|n| n.parse::<usize>().ok())
        {
            v.push((n, vec![p.clone()]));
        }
    }
    for (k, l) in job.input_lists.iter() {
        if let Some(n) = k
            .strip_prefix(&pre)
            .and_then(|r| r.strip_suffix(&suf))
            .and_then(|n| n.parse::<usize>().ok())
        {
            v.push((n, l.iter().map(|e| e.path.clone()).collect()));
        }
    }
    v.sort_by_key(|x| x.0);
    v
}

/// Read a whole input file.
pub fn read(path: &std::path::Path) -> Result<Vec<u8>> {
    std::fs::read(path).map_err(|e| anyhow!("reading {}: {e}", path.display()))
}

/// Write a whole output file.
pub fn write(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    std::fs::write(path, bytes).map_err(|e| anyhow!("writing {}: {e}", path.display()))
}

/// A filesystem-safe file name for a collection element (identifiers may contain spaces etc.).
pub fn element_filename(index: usize, identifier: &str, ext: &str) -> String {
    let safe: String = identifier
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .take(100)
        .collect();
    format!("{index:05}_{safe}{ext}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizers() {
        assert_eq!(sanitize_default("_"), "_");
        assert_eq!(sanitize_default(""), "");
        assert_eq!(
            sanitize_default("a'b\"c#\t$"),
            "a__sq__b__dq__c__pd____tc__X"
        );
        assert_eq!(sanitize_printable_no_quote("N'A\u{e9}", "X"), "NXAX");
    }

    #[test]
    fn awk_literals() {
        assert_eq!(awk_unescape(r"a\tb\\c\101\x41\q"), b"a\tb\\cAAq".to_vec());
        assert_eq!(printf_literal(b"50%% x"), b"50% x".to_vec());
    }
}
