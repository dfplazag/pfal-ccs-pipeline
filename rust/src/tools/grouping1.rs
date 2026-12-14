//! Galaxy tool `Grouping1` 2.1.4 (`tools/stats/grouping.py`). Spec: spec/galaxy-core/Grouping1.md.
//!
//! `sort -t '\t' -k<g>,<g> [-f]` under the C locale (byte order, whole-line last-resort comparison),
//! then Python reads the sorted file (UTF-8, universal newlines) and runs `itertools.groupby` on
//! field g. Every aggregate of the tool is implemented except `random` (not reproducible): length,
//! mode, cat, cat_uniq, unique, and the numpy ops mean/median/max/min/sum/std (`'%g'` or
//! `int(round(v))`). Errors that make the script exit 1 (missing columns, non-numeric values without a
//! default, sort failure, undecodable bytes) are returned as errors (failed job).
use crate::io::Job;
use crate::numeric::gparam;
use crate::numeric::npsum::add_reduce;
use crate::numeric::pyfmt::py_percent_g;
use crate::numeric::pyparse::{py_float, py_int, PyInt};
use crate::numeric::pytext::{py_strip, universal_lines};
use anyhow::{anyhow, bail, Result};

/// GNU sort key for `-t '\t' -k g,g` (begfield/limfield with sword = eword-1 = g-1, no blanks skipping).
fn sort_key(line: &[u8], g: usize) -> &[u8] {
    let lim = line.len();
    // begfield: skip g-1 fields
    let mut ptr = 0;
    let mut sword = g - 1;
    while ptr < lim && sword > 0 {
        while ptr < lim && line[ptr] != b'\t' {
            ptr += 1;
        }
        if ptr < lim {
            ptr += 1;
        }
        sword -= 1;
    }
    let beg = ptr;
    // limfield: eword = g (echar == 0), stop at the tab ending field g
    let mut ptr = 0;
    let mut eword = g;
    while ptr < lim && eword > 0 {
        eword -= 1;
        while ptr < lim && line[ptr] != b'\t' {
            ptr += 1;
        }
        if ptr < lim && eword > 0 {
            ptr += 1;
        }
    }
    let end = ptr.max(beg);
    &line[beg..end]
}

fn fold(b: u8) -> u8 {
    b.to_ascii_uppercase()
}

/// `sort -t '\t' -k g,g [-f]` in the C locale: records are '\n'-terminated byte strings.
fn gnu_sort(data: &[u8], g: usize, ignorecase: bool) -> Vec<u8> {
    let mut recs: Vec<&[u8]> = data.split(|&c| c == b'\n').collect();
    if recs.last().map_or(false, |r| r.is_empty()) {
        recs.pop();
    }
    let mut keyed: Vec<(Vec<u8>, &[u8])> = recs
        .into_iter()
        .map(|r| {
            let k = sort_key(r, g);
            (
                if ignorecase {
                    k.iter().map(|&c| fold(c)).collect()
                } else {
                    k.to_vec()
                },
                r,
            )
        })
        .collect();
    // key comparison (memcmp, then length), then the last-resort whole-line comparison
    keyed.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
    let recs: Vec<&[u8]> = keyed.into_iter().map(|(_, r)| r).collect();
    let mut out = Vec::with_capacity(data.len() + 1);
    for r in recs {
        out.extend_from_slice(r);
        out.push(b'\n');
    }
    out
}

struct Op {
    kind: String,
    col: i64,
    round: bool,
    default: Option<f64>,
}

/// Python list indexing (negative indices count from the end).
fn py_get<'a>(v: &[&'a str], i: i64) -> Option<&'a str> {
    let j = if i < 0 { i + v.len() as i64 } else { i };
    if j < 0 || j >= v.len() as i64 {
        None
    } else {
        Some(v[j as usize])
    }
}

fn numeric_op(kind: &str, vals: &[f64]) -> Result<f64> {
    let n = vals.len() as f64;
    let any_nan = vals.iter().any(|v| v.is_nan());
    Ok(match kind {
        "mean" => add_reduce(vals) / n,
        "sum" => add_reduce(vals),
        "max" | "min" => {
            if any_nan {
                f64::NAN
            } else if kind == "max" {
                vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max)
            } else {
                vals.iter().cloned().fold(f64::INFINITY, f64::min)
            }
        }
        "median" => {
            if any_nan {
                f64::NAN
            } else {
                let mut s = vals.to_vec();
                s.sort_by(|a, b| a.partial_cmp(b).unwrap());
                let m = s.len();
                if m % 2 == 1 {
                    s[m / 2]
                } else {
                    add_reduce(&s[m / 2 - 1..m / 2 + 1]) / 2.0
                }
            }
        }
        "std" => {
            let mean = add_reduce(vals) / n;
            let sq: Vec<f64> = vals.iter().map(|v| (v - mean) * (v - mean)).collect();
            (add_reduce(&sq) / n).sqrt()
        }
        other => bail!("Grouping1: unknown numpy operation {other:?}"),
    })
}

fn aggregate(op: &Op, data: Vec<&str>) -> Result<String> {
    Ok(match op.kind.as_str() {
        "length" => data.len().to_string(),
        "mode" => {
            let mut counts: Vec<(&str, usize)> = Vec::new();
            for x in &data {
                match counts.iter_mut().find(|(k, _)| k == x) {
                    Some(e) => e.1 += 1,
                    None => counts.push((x, 1)),
                }
            }
            let max = counts.iter().map(|e| e.1).max().unwrap_or(0);
            counts
                .iter()
                .filter(|e| e.1 == max)
                .map(|e| e.0)
                .collect::<Vec<_>>()
                .join(",")
        }
        "random" => bail!("Grouping1: the 'random' operation is not reproducible"),
        "cat" => data.join(","),
        "cat_uniq" => {
            let mut u: Vec<&str> = data.clone();
            u.sort();
            u.dedup();
            u.join(",")
        }
        "unique" => {
            let mut u: Vec<&str> = data.clone();
            u.sort();
            u.dedup();
            u.len().to_string()
        }
        kind => {
            let mut vals = Vec::with_capacity(data.len());
            for x in &data {
                match py_float(x) {
                    Some(v) => vals.push(v),
                    None => match op.default {
                        Some(d) => vals.push(d),
                        None => bail!(
                            "Grouping1: non float value '{x}' found in colum {}",
                            op.col + 1
                        ),
                    },
                }
            }
            let r = numeric_op(kind, &vals)?;
            if op.round {
                if r.is_nan() {
                    bail!("Grouping1: ValueError: cannot convert float NaN to integer");
                }
                if r.is_infinite() {
                    bail!("Grouping1: OverflowError: cannot convert float infinity to integer");
                }
                let i = r.round_ties_even();
                if i.abs() < 1e18 {
                    format!("{}", i as i64)
                } else {
                    format!("{:.0}", i)
                }
            } else {
                py_percent_g(r)
            }
        }
    })
}

pub fn run(job: &Job) -> Result<()> {
    let input = std::fs::read(job.input("input1")?)?;
    let out_path = job.output("out_file1")?;
    let gs = job.param_str("groupcol")?;
    let g: i64 = match py_int(&gs) {
        Some(PyInt::Small(v)) => v as i64,
        _ => bail!("Grouping1: Group column not specified."),
    };
    let ignorecase = gparam::boolean(job, "ignorecase");
    let ignorelines = gparam::opt_str(job, "ignorelines");
    let mut ops = Vec::new();
    if let Some(serde_json::Value::Array(arr)) = gparam::opt(job, "operations") {
        for o in arr {
            let get = |k: &str| {
                o.get(k)
                    .filter(|v| !v.is_null())
                    .map(gparam::scalar_str)
                    .unwrap_or_default()
            };
            let col = match py_int(&get("opcol")) {
                Some(PyInt::Small(v)) => v as i64 - 1,
                _ => bail!("Grouping1: invalid operation column {:?}", get("opcol")),
            };
            let d = get("opdefault");
            let default = if d.is_empty() {
                None
            } else {
                Some(py_float(&d).ok_or_else(|| {
                    anyhow!("Grouping1: ValueError: could not convert string to float: {d:?}")
                })?)
            };
            ops.push(Op {
                kind: get("optype"),
                col,
                round: get("opround") == "yes",
                default,
            });
        }
    }
    // remove lines starting with the selected ASCII characters (Python text-mode rewrite)
    let data: Vec<u8> = match ignorelines.filter(|s| !s.is_empty() && s != "None") {
        Some(codes) => {
            let mut del = Vec::new();
            for c in codes.split(',') {
                match py_int(c) {
                    Some(PyInt::Small(v)) => del.push(
                        char::from_u32(v as u32)
                            .ok_or_else(|| anyhow!("Grouping1: bad character code {c}"))?,
                    ),
                    _ => bail!("Grouping1: bad character code {c:?}"),
                }
            }
            let text = std::str::from_utf8(&input)
                .map_err(|_| anyhow!("Grouping1: UnicodeDecodeError reading the input"))?;
            let mut cleaned = String::new();
            let b = text.as_bytes();
            let mut start = 0;
            let mut i = 0;
            let push = |line: &str, term: bool, cleaned: &mut String| {
                let first = line
                    .chars()
                    .next()
                    .unwrap_or(if term { '\n' } else { '\0' });
                if !del.contains(&first) {
                    cleaned.push_str(line);
                    if term {
                        cleaned.push('\n');
                    }
                }
            };
            while i < b.len() {
                if b[i] == b'\n' || b[i] == b'\r' {
                    let line = &text[start..i];
                    let crlf = b[i] == b'\r' && i + 1 < b.len() && b[i + 1] == b'\n';
                    i += if crlf { 2 } else { 1 };
                    push(line, true, &mut cleaned);
                    start = i;
                } else {
                    i += 1;
                }
            }
            if start < b.len() {
                push(&text[start..], false, &mut cleaned);
            }
            cleaned.into_bytes()
        }
        None => input,
    };
    if g < 1 {
        bail!("Grouping1: Sorting input dataset resulted in error: sort: field number is zero or invalid");
    }
    let g = g as usize;
    let sorted = gnu_sort(&data, g, ignorecase);
    let text = String::from_utf8(sorted)
        .map_err(|_| anyhow!("Grouping1: UnicodeDecodeError reading the sorted file"))?;
    let lines = universal_lines(&text);
    let mut out = String::new();
    let mut k = 0;
    while k < lines.len() {
        let key_of = |line: &str| -> Result<String> {
            let f: Vec<&str> = line.split('\t').collect();
            match f.get(g - 1) {
                Some(x) => Ok(if ignorecase {
                    x.to_lowercase()
                } else {
                    x.to_string()
                }),
                None => bail!("Grouping1: The following line didn't have {g} columns: {line}"),
            }
        };
        let key = key_of(lines[k])?;
        let mut end = k + 1;
        while end < lines.len() && key_of(lines[end])? == key {
            end += 1;
        }
        let mut row = key.clone();
        for op in &ops {
            let mut vals = Vec::with_capacity(end - k);
            for line in &lines[k..end] {
                let fields: Vec<&str> = line.split('\t').collect();
                match py_get(&fields, op.col) {
                    Some(v) => vals.push(py_strip(v)),
                    None => bail!(
                        "Grouping1: Could not access the value for column {} on line: \"{line}\"",
                        op.col + 1
                    ),
                }
            }
            row.push('\t');
            row.push_str(&aggregate(op, vals)?);
        }
        out.push_str(&row);
        out.push('\n');
        k = end;
    }
    std::fs::write(out_path, out.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(sort_key(b"a\tb\tc", 2), b"b");
        assert_eq!(sort_key(b"a\tb\tc", 3), b"c");
        assert_eq!(sort_key(b"a\tb", 3), b"");
        assert_eq!(sort_key(b"a\t", 2), b"");
        assert_eq!(sort_key(b"abc", 1), b"abc");
    }

    #[test]
    fn c_locale_order() {
        let s = gnu_sort(b"b\t1\nB\t2\n_\t3\n10\t4\n9\t5\nb\t0\n", 1, false);
        assert_eq!(s, b"10\t4\n9\t5\nB\t2\n_\t3\nb\t0\nb\t1\n");
        let s = gnu_sort(b"b\nB\na\n", 1, true);
        assert_eq!(s, b"a\nB\nb\n");
        assert_eq!(gnu_sort(b"", 1, false), b"");
        assert_eq!(gnu_sort(b"x", 1, false), b"x\n");
    }

    #[test]
    fn aggregates() {
        let op = |k: &str| Op {
            kind: k.into(),
            col: 0,
            round: false,
            default: None,
        };
        assert_eq!(aggregate(&op("length"), vec!["a", "b"]).unwrap(), "2");
        assert_eq!(
            aggregate(&op("mode"), vec!["b", "a", "b", "a", "c"]).unwrap(),
            "b,a"
        );
        assert_eq!(
            aggregate(&op("cat_uniq"), vec!["b", "a", "b"]).unwrap(),
            "a,b"
        );
        assert_eq!(aggregate(&op("mean"), vec!["1", "2"]).unwrap(), "1.5");
        assert_eq!(
            aggregate(&op("std"), vec!["1", "2", "3", "4"]).unwrap(),
            "1.11803"
        );
        assert_eq!(
            aggregate(&op("median"), vec!["3", "1", "2", "10"]).unwrap(),
            "2.5"
        );
        assert_eq!(
            aggregate(&op("sum"), vec!["1e6", "234567"]).unwrap(),
            "1.23457e+06"
        );
        assert!(aggregate(&op("mean"), vec!["x"]).is_err());
        let r = Op {
            kind: "mean".into(),
            col: 0,
            round: true,
            default: Some(0.0),
        };
        assert_eq!(aggregate(&r, vec!["x", "5"]).unwrap(), "2"); // 2.5 rounds half to even
    }

    use crate::numeric::testutil::run_tool;
    use serde_json::json;

    fn grp(groupcol: &str, opcol: &str, input: &str) -> (Result<()>, String) {
        let params = json!({"groupcol": groupcol, "ignorecase": false, "ignorelines": null,
            "operations": [{"__index__": 0, "optype": "length", "opcol": opcol, "opround": "no", "opdefault": null}]});
        let (r, o) = run_tool(run, params, &[("input1", input.as_bytes())], &["out_file1"]);
        (r, String::from_utf8(o[0].clone()).unwrap())
    }

    #[test]
    fn end_to_end() {
        assert_eq!(
            grp("1", "1", "b\nB\nb\n_x\n10\n9\n").1,
            "10\t1\n9\t1\nB\t1\n_x\t1\nb\t2\n"
        );
        assert_eq!(
            grp("2", "1", "r1\tS2\nr2\tS10\nr3\tS2\n").1,
            "S10\t1\nS2\t2\n"
        );
        assert_eq!(grp("1", "1", "").1, "");
        // a line without the group column: exit 1
        assert!(grp("2", "1", "a\tb\nc\n").0.is_err());
        // an empty line sorts first and has no 2nd field: exit 1
        assert!(grp("2", "1", "a\tb\n\n").0.is_err());
        // the key keeps surrounding spaces; CRLF input is grouped like LF input
        assert_eq!(grp("1", "1", " a\r\n a\r\n").1, " a\t2\n");
    }
}
