//! Galaxy tool `filter_tabular` 3.3.1 (iuc). Spec: spec/text-tools/filter_tabular.md.
//!
//! The `linefilters` repeat is rendered to the filter JSON exactly as the `@LINEFILTERS@` macro
//! does, then the `filters.py` LineFilter chain is replayed: base filter (`rstrip('\r\n')`,
//! falsy results drop the line), optional `#` comment filter (`re.match`), user filters in order;
//! output lines are `'\t'.join(line.rstrip('\r\n').split('\t')) + '\n'`.
use crate::io::Job;
use crate::text::galaxy;
use crate::text::lines::py_text_lines;
use crate::text::py::{self, PyRe};
use anyhow::{anyhow, bail, Result};
use serde_json::Value;
use std::collections::HashMap;

/// One rendered filter dict (`filter_json` entry).
enum Filter {
    Regex {
        re: PyRe,
        action: String,
    },
    SelectColumns(Vec<i64>),
    SelectSlices(Vec<ColSel>),
    Replace {
        re: PyRe,
        repl: String,
        col: i64,
        add: Option<String>,
    },
    PrependLineNum,
    AppendLineNum,
    PrependText(String),
    AppendText(String),
    Skip(i64),
    Normalize {
        cols: Vec<i64>,
        sep: String,
    },
}

enum ColSel {
    Index(i64),
    Slice(Option<i64>, Option<i64>, Option<i64>),
}

fn fstr(f: &Value, k: &str) -> String {
    match f.get(k) {
        None | Some(Value::Null) => String::new(),
        Some(v) => galaxy::render(v),
    }
}

/// `xint` of filters.py: int if parseable, None for "", otherwise the string (unusable as a
/// slice bound -> TypeError at use time).
fn xint(s: &str) -> Result<Option<i64>> {
    if let Some(v) = py::int(s) {
        return Ok(Some(v));
    }
    if s.is_empty() {
        Ok(None)
    } else {
        bail!("TypeError: slice indices must be integers or None (got {s:?})")
    }
}

/// Galaxy `Tabular.set_meta` `comment_lines` (blank or `#` lines within the first 100000 data
/// lines; None when the file is longer).
fn comment_lines(text_lines: &[String]) -> Option<i64> {
    let (mut data, mut comments) = (0i64, 0i64);
    for (i, l) in text_lines.iter().enumerate() {
        if l.is_empty() || l.starts_with('#') {
            comments += 1;
        } else {
            data += 1;
        }
        if data >= 100_000 {
            return if i + 1 < text_lines.len() {
                None
            } else {
                Some(comments)
            };
        }
    }
    Some(comments)
}

/// Render the `linefilters` repeat as `@LINEFILTERS@` does.
fn build_filters(job: &Job, text_lines: &[String]) -> Result<Vec<Filter>> {
    let mut out = Vec::new();
    let lfs = match galaxy::opt(job, "linefilters") {
        None => return Ok(out),
        Some(Value::Array(a)) => a.clone(),
        Some(other) => bail!("linefilters: expected a list, got {other}"),
    };
    for lf in &lfs {
        let f = lf
            .get("filter")
            .ok_or_else(|| anyhow!("linefilters entry without 'filter'"))?;
        let ftype = fstr(f, "filter_type");
        match ftype.as_str() {
            "skip" => {
                let sl = fstr(f, "skip_lines");
                let n = if sl.is_empty() || sl == "None" {
                    match comment_lines(text_lines) {
                        Some(c) if c > 0 => Some(c),
                        _ => None,
                    }
                } else {
                    Some(
                        py::int(&sl)
                            .ok_or_else(|| anyhow!("skip_lines: invalid integer {sl:?}"))?,
                    )
                };
                if let Some(n) = n {
                    out.push(Filter::Skip(n));
                }
            }
            "comment" => {
                let chars = fstr(f, "comment_char");
                let mut alts = Vec::new();
                for x in chars.split(',') {
                    let code = py::int(x).ok_or_else(|| anyhow!("comment_char: invalid {x:?}"))?;
                    let c = char::from_u32(code as u32)
                        .ok_or_else(|| anyhow!("comment_char: invalid code {code}"))?;
                    alts.push(c.to_string().replace('|', "[|]"));
                }
                let pattern = format!("^({}).*$", alts.join("|"));
                out.push(Filter::Regex {
                    re: PyRe::new(&pattern)?,
                    action: "exclude_match".into(),
                });
            }
            "regex" => {
                // regex_pattern has sanitize="False": used verbatim.
                let pattern = fstr(f, "regex_pattern");
                let action = fstr(f, "regex_action");
                out.push(Filter::Regex {
                    re: PyRe::new(&pattern)?,
                    action,
                });
            }
            "select_columns" => {
                let cols = fstr(f, "columns");
                let mut v = Vec::new();
                for c in cols.replace('c', "").split(',') {
                    v.push(
                        py::int(c)
                            .ok_or_else(|| anyhow!("select_columns: invalid column {c:?}"))?,
                    );
                }
                out.push(Filter::SelectColumns(v));
            }
            "select_column_slices" => {
                let cols = fstr(f, "columns");
                let mut v = Vec::new();
                for c in cols.split(',') {
                    if let Some(i) = py::int(c) {
                        v.push(ColSel::Index(i));
                    } else if c.is_empty() {
                        bail!("select_column_slices: empty column spec");
                    } else {
                        let parts: Vec<&str> = c.split(':').collect();
                        let g = |k: usize| -> Result<Option<i64>> {
                            parts.get(k).map_or(Ok(None), |p| xint(p))
                        };
                        v.push(ColSel::Slice(g(0)?, g(1)?, g(2)?));
                    }
                }
                out.push(Filter::SelectSlices(v));
            }
            "replace" => {
                let col_s = fstr(f, "column").replace('c', "");
                let col =
                    py::int(&col_s).ok_or_else(|| anyhow!("replace: invalid column {col_s:?}"))?;
                let pattern = fstr(f, "regex_pattern");
                let repl = fstr(f, "regex_replace");
                let add = match f.get("add") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(galaxy::render(v)).filter(|a| !a.is_empty()),
                };
                out.push(Filter::Replace {
                    re: PyRe::new(&pattern)?,
                    repl,
                    col: col - 1,
                    add,
                });
            }
            "prepend_line_num" => out.push(Filter::PrependLineNum),
            "append_line_num" => out.push(Filter::AppendLineNum),
            "prepend_text" | "append_text" => {
                // column_text has no <sanitizer>: Galaxy's default sanitizer applies on str().
                let txt = galaxy::sanitize_default(&fstr(f, "column_text"));
                out.push(if ftype == "prepend_text" {
                    Filter::PrependText(txt)
                } else {
                    Filter::AppendText(txt)
                });
            }
            "prepend_dataset_name" | "append_dataset_name" => {
                // `$input.element_identifier` is not part of the pgt interface; accept it as an
                // optional extra parameter.
                let name = match galaxy::opt(job, "__input_element_identifier") {
                    Some(v) => galaxy::render(v),
                    None => bail!("filter_tabular: {ftype} needs the input element identifier (param __input_element_identifier)"),
                };
                out.push(if ftype.starts_with("prepend") {
                    Filter::PrependText(name)
                } else {
                    Filter::AppendText(name)
                });
            }
            "normalize" => {
                let cols = fstr(f, "columns");
                let mut v = Vec::new();
                for c in cols.split(',') {
                    let c2 = c.replace('c', "");
                    v.push(
                        py::int(&c2).ok_or_else(|| anyhow!("normalize: invalid column {c:?}"))? - 1,
                    );
                }
                out.push(Filter::Normalize {
                    cols: v,
                    sep: fstr(f, "separator"),
                });
            }
            _ => {}
        }
    }
    Ok(out)
}

fn rstrip_crlf(s: &str) -> &str {
    s.trim_end_matches(['\r', '\n'])
}

/// `one(s)`: a str result, dropped when empty (falsy).
fn one(s: String) -> Vec<String> {
    if s.is_empty() {
        vec![]
    } else {
        vec![s]
    }
}

/// Apply one LineFilter's `func(i, line)`; `Ok(vec![])` = dropped (falsy result).
fn apply(f: &Filter, i: i64, line: &str) -> Result<Vec<String>> {
    Ok(match f {
        Filter::Regex { re, action } => {
            let keep = match action.as_str() {
                "exclude_match" => !re.is_match_start(line),
                "include_match" => re.is_match_start(line),
                "exclude_find" => !re.search(line),
                "include_find" => re.search(line),
                // unknown action: LineFilter keeps its default func
                _ => return Ok(one(rstrip_crlf(line).to_string())),
            };
            if keep {
                one(line.to_string())
            } else {
                vec![]
            }
        }
        Filter::SelectColumns(cols) => {
            let fields: Vec<&str> = line.split('\t').collect();
            let mut sel = Vec::with_capacity(cols.len());
            for &c in cols {
                match py::index(&fields, c - 1) {
                    Some(x) => sel.push(*x),
                    None => bail!("Error: list index out of range"),
                }
            }
            one(sel.join("\t"))
        }
        Filter::SelectSlices(cols) => {
            let fields: Vec<&str> = line.split('\t').collect();
            let n = fields.len() as i64;
            let mut sel: Vec<&str> = Vec::new();
            for c in cols {
                match c {
                    ColSel::Index(i) => match py::index(&fields, *i) {
                        Some(x) => sel.push(*x),
                        None => bail!("Error: list index out of range"),
                    },
                    ColSel::Slice(a, b, st) => {
                        let step = st.unwrap_or(1);
                        if step == 0 {
                            bail!("Error: slice step cannot be zero");
                        }
                        if step > 0 {
                            let (lo, hi) = py::slice_bounds(fields.len(), *a, *b);
                            let mut k = lo as i64;
                            while k < hi as i64 {
                                sel.push(fields[k as usize]);
                                k += step;
                            }
                        } else {
                            let norm = |v: i64| if v < 0 { v + n } else { v };
                            let mut k = match a {
                                None => n - 1,
                                Some(x) => norm(*x).min(n - 1),
                            };
                            let stop = match b {
                                None => -1,
                                Some(x) => norm(*x).max(-1),
                            };
                            while k > stop && k >= 0 {
                                sel.push(fields[k as usize]);
                                k += step;
                            }
                        }
                    }
                }
            }
            one(sel.join("\t"))
        }
        Filter::Replace { re, repl, col, add } => match add.as_deref() {
            Some(a @ ("prepend" | "append" | "before" | "after")) => {
                let fields: Vec<&str> = rstrip_crlf(line).split('\t').collect();
                let n = fields.len();
                // a = 0 | min(0, c - 1) (sic) | c + 1 | None (append)
                let i = match a {
                    "prepend" => 0,
                    "before" => py::slice_bounds(n, None, Some((*col - 1).min(0))).1,
                    "after" => py::slice_bounds(n, None, Some(*col + 1)).1,
                    _ => n,
                };
                let mut val = String::new();
                if *col >= 0 && (*col as usize) < n && re.search(fields[*col as usize]) {
                    val = re.sub(repl, fields[*col as usize])?.replace('\t', " ");
                }
                let mut v: Vec<String> = fields[..i].iter().map(|s| s.to_string()).collect();
                v.push(val);
                v.extend(fields[i..].iter().map(|s| s.to_string()));
                one(v.join("\t"))
            }
            _ => {
                let mut v = Vec::new();
                for (j, x) in line.split('\t').enumerate() {
                    if j as i64 == *col {
                        v.push(re.sub(repl, x)?);
                    } else {
                        v.push(x.to_string());
                    }
                }
                one(v.join("\t"))
            }
        },
        Filter::PrependLineNum => one(format!("{i}\t{line}")),
        Filter::AppendLineNum => one(format!("{}\t{i}", rstrip_crlf(line))),
        Filter::PrependText(s) => one(format!("{s}\t{line}")),
        Filter::AppendText(s) => one(format!("{}\t{s}", rstrip_crlf(line))),
        Filter::Skip(n) => {
            if i > *n {
                one(line.to_string())
            } else {
                vec![]
            }
        }
        Filter::Normalize { cols, sep } => {
            let fields: Vec<&str> = rstrip_crlf(line).split('\t').collect();
            let mut split: HashMap<usize, Vec<String>> = HashMap::new();
            let mut cnt = 0usize;
            for &c in cols {
                if c >= 0 && (c as usize) < fields.len() {
                    if sep.is_empty() {
                        bail!("Error: empty separator");
                    }
                    let parts: Vec<String> = fields[c as usize]
                        .split(sep.as_str())
                        .map(|s| s.to_string())
                        .collect();
                    cnt = cnt.max(parts.len());
                    split.insert(c as usize, parts);
                }
            }
            if cnt == 0 {
                // A list result is truthy even when it holds one empty string.
                vec![fields.join("\t")]
            } else {
                let mut lines = Vec::new();
                for n in 0..cnt {
                    let flds: Vec<String> = fields
                        .iter()
                        .enumerate()
                        .map(|(c, x)| {
                            if cols.contains(&(c as i64)) {
                                split
                                    .get(&c)
                                    .and_then(|p| p.get(n))
                                    .cloned()
                                    .unwrap_or_default()
                            } else {
                                x.to_string()
                            }
                        })
                        .collect();
                    lines.push(flds.join("\t"));
                }
                lines
            }
        }
    })
}

/// Run the whole filter chain over the decoded input lines; Err = job failure.
fn filter_lines(text_lines: Vec<String>, chain: &[Filter]) -> Result<Vec<String>> {
    // Base filter: rstrip('\r\n'); empty -> dropped.
    let mut stream: Vec<String> = text_lines.into_iter().filter(|l| !l.is_empty()).collect();
    for f in chain {
        let mut next = Vec::with_capacity(stream.len());
        for (k, l) in stream.iter().enumerate() {
            next.extend(apply(f, k as i64 + 1, l)?);
        }
        stream = next;
    }
    Ok(stream)
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("input")?)?;
    let out_path = job.output("output")?;
    let text_lines = py_text_lines(&data)?;
    let mut chain: Vec<Filter> = Vec::new();
    // comment_char: boolean, checked="true" by default in the XML
    let comment = match galaxy::opt(job, "comment_char") {
        None => true,
        Some(_) => galaxy::b(job, "comment_char")?,
    };
    if comment {
        chain.push(Filter::Regex {
            re: PyRe::new("#")?,
            action: "exclude_match".into(),
        });
    }
    chain.extend(build_filters(job, &text_lines)?);
    match filter_lines(text_lines, &chain) {
        Ok(stream) => {
            let mut out = String::new();
            for l in &stream {
                out.push_str(rstrip_crlf(l));
                out.push('\n');
            }
            galaxy::write(out_path, out.as_bytes())
        }
        Err(e) => {
            // filters.py: exception -> exit('Error: ...') -> exit 1 -> Galaxy job fails.
            galaxy::write(out_path, b"")?;
            Err(e.context("filter_tabular: job fails (exit 1)"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_chain(input: &str, chain: Vec<Filter>) -> Result<String> {
        let lines = py_text_lines(input.as_bytes())?;
        let mut full = vec![Filter::Regex {
            re: PyRe::new("#").unwrap(),
            action: "exclude_match".into(),
        }];
        full.extend(chain);
        let s = filter_lines(lines, &full)?;
        Ok(s.iter().map(|l| format!("{l}\n")).collect())
    }

    #[test]
    fn drop_rules_and_line_numbers() {
        // empty lines and '#' lines dropped; CRLF normalised; line numbers count surviving lines
        let got = run_chain("#h\r\na\tb\r\n\r\nc\td", vec![Filter::AppendLineNum]).unwrap();
        assert_eq!(got, "a\tb\t1\nc\td\t2\n");
        // select of a single empty column drops the row
        let got = run_chain("x\t\ny\tz\n", vec![Filter::SelectColumns(vec![2])]).unwrap();
        assert_eq!(got, "z\n");
        // missing column -> failure
        assert!(run_chain("x\ty\nz\n", vec![Filter::SelectColumns(vec![2])]).is_err());
    }

    #[test]
    fn replace_all_occurrences_in_one_column() {
        let f = Filter::Replace {
            re: PyRe::new("/ccs").unwrap(),
            repl: String::new(),
            col: 1,
            add: None,
        };
        let got = run_chain("a/ccs\tm/1/ccs/ccs\n", vec![f]).unwrap();
        assert_eq!(got, "a/ccs\tm/1\n");
    }
}
