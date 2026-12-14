//! Galaxy tool `Add_a_column1` 2.1 ("Compute on rows", `column_maker.py`). Spec:
//! spec/text-tools/Add_a_column1.md.
//!
//! Faithful to the script: `--column-types` from Galaxy metadata (auto_col_types) or all `str`,
//! Galaxy's text sanitizer on each expression, the regex whitelist, `lambda c1..cN: EXPR` with
//! Append/Insert/Replace specs (later expressions see the new columns), optional header line,
//! blank/`#` lines dropped, per-row casts (`ValueError` → job fails), and all non-computable modes
//! (fail / skip / keep / blank / default). Original fields are written back verbatim; new values with
//! `str()` or numpy `format_float_positional` (`--avoid-scientific-notation`).
use crate::io::Job;
use crate::numeric::coltypes;
use crate::numeric::gparam;
use crate::numeric::pyexpr::{self, EvalError, Expr, FuncEnv, Scope, Value};
use crate::numeric::pyfmt::format_float_positional;
use crate::numeric::pyparse::{py_float, py_int, PyInt};
use crate::numeric::pytext::{py_strip, universal_lines};
use crate::tools::filter1::STRING_AND_LIST_METHODS;
use anyhow::{anyhow, bail, Result};

const BUILTINS: &str = "abs|all|any|ascii|bin|bool|chr|complex|divmod|float|format|hex|int|len|list|map|max|min|oct|ord|pow|range|reversed|round|set|sorted|str|sum|type";
const MATH: &str = "acos|acosh|asin|asinh|atan|atan2|atanh|cbrt|ceil|comb|copysign|cos|cosh|degrees|dist|erf|erfc|exp|exp2|expm1|fabs|factorial|floor|fmod|frexp|fsum|gamma|gcd|hypot|inf|isclose|isfinite|isinf|isnan|isqrt|ldexp|lgamma|log|log10|log1p|log2|modf|nextafter|perm|pi|pow|prod|remainder|sin|sqrt|tan|tanh|tau|trunc|ulp";

fn whitelist() -> regex::Regex {
    let pat = format!(
        r#"^(?:[c0-9+\-*/().'"><=,:! ]|is|not|or|and|{BUILTINS}|{MATH}|format_float_positional|{})*$"#,
        STRING_AND_LIST_METHODS.join("|")
    );
    regex::Regex::new(&pat).expect("whitelist regex")
}

/// Galaxy `ToolParameterSanitizer` for the `cond` text parameter: default valid characters plus
/// `< > " '`; no mapping element, so every other character becomes 'X'.
fn sanitize(s: &str) -> String {
    const VALID: &str = " -=_.()/+*^,:?!<>\"'";
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || VALID.contains(c) {
                c
            } else {
                'X'
            }
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Append,
    Insert,
    Replace,
}

struct Action {
    expr: Expr,
    arity: usize,
    col_idx: i64,
    mode: Mode,
    text: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NonComputable {
    Fail,
    Skip,
    Keep,
    Blank,
    Default,
}

fn to_str(v: &Value, avoid: bool) -> String {
    match v {
        Value::List(items) => items
            .iter()
            .map(|x| to_str(x, avoid))
            .collect::<Vec<_>>()
            .join(","),
        Value::Float(f) if avoid => format_float_positional(*f),
        other => other.py_str(),
    }
}

/// Python `list.insert(i, x)`.
fn py_insert<T>(v: &mut Vec<T>, i: i64, x: T) {
    let n = v.len() as i64;
    let j = if i < 0 { (i + n).max(0) } else { i.min(n) };
    v.insert(j as usize, x);
}

fn cast(t: &str, s: &str) -> Result<Value, String> {
    match t {
        "int" => match py_int(s) {
            Some(PyInt::Small(v)) => Ok(Value::Int(v)),
            Some(PyInt::Big) => Err("integer beyond 128 bits (unsupported)".into()),
            None => Err(format!("invalid literal for int() with base 10: '{s}'")),
        },
        "float" => py_float(s)
            .map(Value::Float)
            .ok_or_else(|| format!("could not convert string to float: '{s}'")),
        "list" => Ok(Value::List(
            s.split(',')
                .map(|p| Value::Str(p.trim_matches(' ').to_string()))
                .collect(),
        )),
        _ => Ok(Value::Str(s.to_string())),
    }
}

fn is_col_name(n: &str) -> bool {
    n.len() > 1 && n.starts_with('c') && n[1..].bytes().all(|b| b.is_ascii_digit())
}

pub fn run(job: &Job) -> Result<()> {
    let bytes = std::fs::read(job.input("input")?)?;
    let out_path = job.output("out_file1")?;
    let avoid = gparam::boolean(job, "avoid_scientific_notation");
    let auto = gparam::boolean(job, "error_handling|auto_col_types");
    let fail_nonexistent = gparam::boolean(job, "error_handling|fail_on_non_existent_columns");
    let nc = match gparam::opt_str(job, "error_handling|non_computable|action").as_deref() {
        Some("--skip-non-computable") => NonComputable::Skip,
        Some("--keep-non-computable") => NonComputable::Keep,
        Some("--non-computable-blank") => NonComputable::Blank,
        Some("--non-computable-default") => NonComputable::Default,
        _ => NonComputable::Fail,
    };
    let nc_default =
        gparam::opt_str(job, "error_handling|non_computable|default_value").unwrap_or_default();
    let header = gparam::opt_str(job, "ops|header_lines_select").as_deref() == Some("yes");

    // --column-types
    let meta = coltypes::column_types(&bytes);
    let col_types = if auto {
        coltypes::join(&meta)
    } else {
        coltypes::join(&meta)
            .split(',')
            .map(|_| "str")
            .collect::<Vec<_>>()
            .join(",")
    };
    if col_types.is_empty() {
        // argparse gives None: empty input -> empty output, otherwise sys.exit(...)
        if bytes.is_empty() {
            std::fs::write(out_path, b"")?;
            return Ok(());
        }
        bail!("Add_a_column1: Missing column types. ... This tool can only be used with tab-delimited data.");
    }
    let in_types: Vec<String> = col_types
        .split(',')
        .map(|t| py_strip(t).to_string())
        .collect();
    let in_columns = in_types.len();

    // the expressions config file, one `EXPR;[POS][MODE];[NAME]` line each (stripped, non-empty)
    let mut lines = Vec::new();
    if let Some(serde_json::Value::Array(exprs)) = gparam::opt(job, "ops|expressions") {
        for e in exprs {
            let get = |path: &[&str]| -> String {
                let mut v = e;
                for p in path {
                    match v.get(*p) {
                        Some(x) => v = x,
                        None => return String::new(),
                    }
                }
                if v.is_null() {
                    String::new()
                } else {
                    gparam::scalar_str(v)
                }
            };
            let cond = sanitize(&get(&["cond"]));
            let spec = format!(
                "{}{}",
                get(&["add_column", "pos"]),
                get(&["add_column", "mode"])
            );
            let name = if header {
                sanitize(&get(&["new_column_name"]))
            } else {
                String::new()
            };
            let text = format!("{cond};{spec};{name}");
            for l in text.split(['\n', '\r']) {
                let l = py_strip(l);
                if !l.is_empty() {
                    lines.push(l.to_string());
                }
            }
        }
    }
    let re = whitelist();
    let mut actions = Vec::new();
    let mut names = Vec::new();
    let mut num_cols = in_columns;
    for ac in &lines {
        let parts: Vec<&str> = ac.split(';').collect();
        if parts.len() != 3 {
            bail!("Add_a_column1: Invalid Action: \"{ac}\".  Required format: EXPR;[COL_ADD_SPEC];[COL_NAME]");
        }
        let (expr_string, spec, new_name) = (parts[0], parts[1], parts[2]);
        if !re.is_match(expr_string) {
            bail!("Add_a_column1: Invalid expression: \"{expr_string}\"");
        }
        let expr = pyexpr::parse_expression(expr_string)
            .map_err(|e| anyhow!("Add_a_column1: Expression \"{expr_string}\" caused a syntax error during parsing ({e})"))?;
        let idx_part = &spec[..spec
            .len()
            .saturating_sub(spec.chars().last().map_or(0, |c| c.len_utf8()))];
        let col_idx = if idx_part.is_empty() {
            -1
        } else {
            match py_int(idx_part) {
                Some(PyInt::Small(v)) => v as i64 - 1,
                _ => bail!("Add_a_column1: COL_ADD_SPECS need to start with a (1-based) column index: {spec:?}"),
            }
        };
        let mode = match spec.chars().last() {
            None => Mode::Append,
            Some('I') => Mode::Insert,
            Some('R') => Mode::Replace,
            Some(_) => bail!("Add_a_column1: Could not parse a valid identifier from \"{spec}\""),
        };
        if mode == Mode::Replace && (col_idx < 0 || col_idx >= num_cols as i64) {
            bail!("Add_a_column1: Cannot replace the contents of column {} as specified by action \"{ac}\"", col_idx + 1);
        }
        if new_name.is_empty() && header {
            bail!("Add_a_column1: A name is required for any new columns when using an existing header line");
        }
        actions.push(Action {
            expr,
            arity: num_cols,
            col_idx,
            mode,
            text: expr_string.to_string(),
        });
        names.push(new_name.to_string());
        if mode != Mode::Replace {
            num_cols += 1;
        }
    }

    let text = std::str::from_utf8(&bytes)
        .map_err(|_| anyhow!("Add_a_column1: UnicodeDecodeError reading the input"))?;
    let mut all_lines = universal_lines(text).into_iter();
    let mut out = String::new();
    if header {
        let first = all_lines.next().unwrap_or("");
        let mut cols: Vec<String> = first
            .trim_matches('\n')
            .split('\t')
            .map(|s| s.to_string())
            .collect();
        for (a, name) in actions.iter().zip(&names) {
            match a.mode {
                Mode::Insert => py_insert(&mut cols, a.col_idx, name.clone()),
                Mode::Replace => {
                    let n = cols.len() as i64;
                    let j = if a.col_idx < 0 {
                        a.col_idx + n
                    } else {
                        a.col_idx
                    };
                    if j < 0 || j >= n {
                        bail!("Add_a_column1: IndexError: list assignment index out of range (header)");
                    }
                    cols[j as usize] = name.clone();
                }
                Mode::Append => cols.push(name.clone()),
            }
        }
        out.push_str(&cols.join("\t"));
        out.push('\n');
    }
    for (i, line) in all_lines.enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut fields: Vec<Value> = line
            .split('\t')
            .map(|s| Value::Str(s.to_string()))
            .collect();
        let mut typed: Vec<Value> = if fields.len() == in_columns {
            let mut t = Vec::with_capacity(in_columns);
            for (s, ty) in line.split('\t').zip(&in_types) {
                match cast(ty, s) {
                    Ok(v) => t.push(v),
                    Err(e) => bail!(
                        "Add_a_column1: Failed to convert some of the columns in line #{i} to their expected types.  The error was: \"{e}\" for the line: \"{line}\""
                    ),
                }
            }
            t
        } else {
            fields.clone()
        };
        let mut write = true;
        for a in &actions {
            let result: Result<Value, EvalError> = if typed.len() != a.arity {
                Err(EvalError::Py(
                    "TypeError",
                    format!(
                        "<lambda>() takes {} positional arguments but {} were given",
                        a.arity,
                        typed.len()
                    ),
                ))
            } else {
                let lookup = |n: &str| -> Option<Value> {
                    if is_col_name(n) {
                        let k: usize = n[1..].parse().ok()?;
                        if k >= 1 && k <= a.arity {
                            return Some(typed[k - 1].clone());
                        }
                    }
                    None
                };
                pyexpr::eval(
                    &a.expr,
                    &Scope {
                        vars: &lookup,
                        env: FuncEnv::ColumnMaker,
                    },
                )
            };
            let new_val = match result {
                Ok(v) => v,
                Err(EvalError::Unsupported(m)) => {
                    bail!("Add_a_column1: cannot evaluate \"{}\": {m}", a.text)
                }
                Err(err) => {
                    if let EvalError::Name(n) = &err {
                        if !(is_col_name(n) && !fail_nonexistent) {
                            bail!("Add_a_column1: While parsing expression \"{}\" the following problem occured: \"{err}\"", a.text);
                        }
                    }
                    match nc {
                        NonComputable::Skip => {
                            write = false;
                            break;
                        }
                        NonComputable::Keep => {
                            out.push_str(line);
                            out.push('\n');
                            write = false;
                            break;
                        }
                        NonComputable::Blank => Value::Str(String::new()),
                        NonComputable::Default => Value::Str(nc_default.clone()),
                        NonComputable::Fail => bail!(
                            "Add_a_column1: Could not compute a new column value using \"{}\" on line #{i}: \"{line}\".  Error was \"{err}\"",
                            a.text
                        ),
                    }
                }
            };
            match a.mode {
                Mode::Insert => {
                    py_insert(&mut fields, a.col_idx, new_val.clone());
                    py_insert(&mut typed, a.col_idx, new_val);
                }
                Mode::Replace => {
                    let j = a.col_idx as usize;
                    if j > fields.len() {
                        bail!("Add_a_column1: Cannot replace column #{} in line with {} columns: \"{line}\"", j + 1, fields.len());
                    }
                    if j == fields.len() {
                        fields.push(new_val.clone());
                    } else {
                        fields[j] = new_val.clone();
                    }
                    if j >= typed.len() {
                        typed.push(new_val);
                    } else {
                        typed[j] = new_val;
                    }
                }
                Mode::Append => {
                    fields.push(new_val.clone());
                    typed.push(new_val);
                }
            }
        }
        if write {
            out.push_str(
                &fields
                    .iter()
                    .map(|f| to_str(f, avoid))
                    .collect::<Vec<_>>()
                    .join("\t"),
            );
            out.push('\n');
        }
    }
    std::fs::write(out_path, out.as_bytes())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regex_whitelist() {
        let re = whitelist();
        assert!(re.is_match("((((c10-c9)/abs(c10-c9))*(c20-c9))/(abs((c10-c9)/abs(c10-c9))))+4"));
        assert!(re.is_match("c24-c23"));
        assert!(re.is_match("format_float_positional(c1)"));
        assert!(!re.is_match("c1 if c2 else c3"));
        assert!(!re.is_match("__import__('os')"));
        assert!(!re.is_match("c1[0]"));
    }

    #[test]
    fn formatting() {
        assert_eq!(to_str(&Value::Float(437.0), true), "437.");
        assert_eq!(to_str(&Value::Float(-1.0), true), "-1.");
        assert_eq!(to_str(&Value::Float(-3.0), false), "-3.0");
        assert_eq!(to_str(&Value::Int(-3), true), "-3");
        assert_eq!(to_str(&Value::Float(1e16), false), "1e+16");
        assert_eq!(to_str(&Value::Float(1e-05), false), "1e-05");
        assert_eq!(to_str(&Value::Float(1e-05), true), "0.00001");
        assert_eq!(to_str(&Value::Bool(true), true), "True");
        assert_eq!(
            to_str(
                &Value::List(vec![Value::Float(1.0), Value::Str("a".into())]),
                true
            ),
            "1.,a"
        );
    }

    #[test]
    fn sanitizer() {
        assert_eq!(sanitize("c1[0]%2"), "c1X0XX2");
        assert_eq!(sanitize("c1>='x'"), "c1>='x'");
    }

    use crate::numeric::testutil::run_tool;
    use serde_json::json;

    fn cm(expr: &str, avoid: bool, input: &str) -> (Result<()>, String) {
        let params = json!({"avoid_scientific_notation": avoid,
            "error_handling": {"auto_col_types": true, "fail_on_non_existent_columns": true,
                               "non_computable": {"action": "--fail-on-non-computable", "__current_case__": 0}},
            "ops": {"header_lines_select": "no", "__current_case__": 0,
                    "expressions": [{"__index__": 0, "cond": expr, "add_column": {"mode": "", "__current_case__": 0, "pos": ""}}]}});
        let (r, o) = run_tool(run, params, &[("input", input.as_bytes())], &["out_file1"]);
        (r, String::from_utf8(o[0].clone()).unwrap())
    }

    #[test]
    fn end_to_end() {
        // int columns: "-3"; a float-typed column turns the result into "-3.0"
        assert_eq!(cm("c2-c1", false, "5\t2\n1\t4\n").1, "5\t2\t-3\n1\t4\t3\n");
        assert_eq!(
            cm("c2-c1", false, "5\t2\n1.0\t4\n7\t4\n").1,
            "5\t2\t-3.0\n1.0\t4\t3.0\n7\t4\t-3.0\n"
        );
        // sign factor with --avoid-scientific-notation: "1." / "-1."; originals verbatim
        assert_eq!(
            cm("(c2-c1)/abs(c2-c1)", true, "1\t05\n9\t2\n3\t4\n").1,
            "1\t05\t1.\n9\t2\t-1.\n3\t4\t1.\n"
        );
        // equal coordinates: ZeroDivisionError -> job fails
        assert!(cm("(c2-c1)/abs(c2-c1)", true, "1\t5\n3\t3\n").0.is_err());
        // ragged line -> wrong lambda arity -> non-computable -> fails
        assert!(cm("c2-c1", false, "1\t5\n3\n4\t5\n").0.is_err());
        // NA types a column float; float('NA') fails the job
        assert!(cm("c2*2", false, "a\t1.5\nb\tNA\nc\t2\n").0.is_err());
        // blank and comment lines vanish; CRLF normalised
        assert_eq!(cm("c1*2", false, "#c\r\n2\r\n\r\n3\r\n").1, "2\t4\n3\t6\n");
        // empty input -> empty output; comment-only input -> missing column types -> fails
        let (r, o) = cm("c1", false, "");
        assert!(r.is_ok() && o.is_empty());
        assert!(cm("c1", false, "#only\n").0.is_err());
        // referencing a column beyond the input with --fail-on-non-existent-columns
        assert!(cm("c3+1", false, "1\t2\n").0.is_err());
        // Python repr for floats without --avoid-scientific-notation
        assert_eq!(cm("c1/100000", false, "1\n").1, "1\t1e-05\n");
    }
}
