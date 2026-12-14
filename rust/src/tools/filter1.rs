//! Galaxy tool `Filter1` 1.1.1 (`tools/stats/filtering.py`). Spec: spec/galaxy-core/Filter1.md.
//!
//! Reproduces the script step by step: the metadata guard (empty `column_types` → `stop_err`, exit 0,
//! output never opened → empty dataset), legacy unescaping, the "secured operand" check and
//! `check_expression` AST whitelist (both `stop_err`), the `c(\d)+` column scan (`max()` of nothing
//! or a column beyond the metadata → uncaught exception → failed job), then per line: header lines
//! copied, blank/`#` lines dropped, `cN` unpacked from `line.split('\t')[:largest]`, used columns cast
//! with the metadata type (`int`/`float`/`str`/`list`), any exception → line dropped as invalid.
use crate::io::Job;
use crate::numeric::coltypes::{self, ColType};
use crate::numeric::pyexpr::{self, BinOp, CmpOp, EvalError, Expr, FuncEnv, Scope, UnOp, Value};
use crate::numeric::pyparse::{py_float, py_int, PyInt};
use crate::numeric::pytext::{decode_like_python, universal_lines};
use anyhow::{bail, Context, Result};
use std::collections::BTreeSet;

const BUILTIN_AND_MATH_FUNCTIONS: &[&str] = &[
    "abs", "all", "any", "bin", "chr", "cmp", "complex", "divmod", "float", "hex", "int", "len",
    "long", "max", "min", "oct", "ord", "pow", "range", "reversed", "round", "sorted", "str",
    "sum", "type", "unichr", "unicode", "log", "exp", "sqrt", "ceil", "floor",
];

/// `[name for name in dir("") + dir([]) if not name.startswith("_")]` on CPython 3.12/3.13.
pub const STRING_AND_LIST_METHODS: &[&str] = &[
    "capitalize",
    "casefold",
    "center",
    "count",
    "encode",
    "endswith",
    "expandtabs",
    "find",
    "format",
    "format_map",
    "index",
    "isalnum",
    "isalpha",
    "isascii",
    "isdecimal",
    "isdigit",
    "isidentifier",
    "islower",
    "isnumeric",
    "isprintable",
    "isspace",
    "istitle",
    "isupper",
    "join",
    "ljust",
    "lower",
    "lstrip",
    "maketrans",
    "partition",
    "removeprefix",
    "removesuffix",
    "replace",
    "rfind",
    "rindex",
    "rjust",
    "rpartition",
    "rsplit",
    "rstrip",
    "split",
    "splitlines",
    "startswith",
    "strip",
    "swapcase",
    "title",
    "translate",
    "upper",
    "zfill",
    "append",
    "clear",
    "copy",
    "count",
    "extend",
    "index",
    "insert",
    "pop",
    "remove",
    "reverse",
    "sort",
];

/// Module globals of filtering.py at the time of the operand check (`secured = dir()`).
const SECURED: &[&str] = &[
    "AST_NODE_TYPE_WHITELIST",
    "BUILTIN_AND_MATH_FUNCTIONS",
    "STRING_AND_LIST_METHODS",
    "VALID_FUNCTIONS",
    "__annotations__",
    "__builtins__",
    "__cached__",
    "__check_attribute",
    "__check_call",
    "__check_name",
    "__doc__",
    "__file__",
    "__loader__",
    "__name__",
    "__package__",
    "__spec__",
    "check_expression",
    "cond_text",
    "division",
    "f",
    "get_operands",
    "in_column_types",
    "in_columns",
    "in_fname",
    "inputs",
    "json",
    "key",
    "mapped_str",
    "num_header_lines",
    "out_fname",
    "parse",
    "print_function",
    "re",
    "stop_err",
    "sys",
    "value",
    "walk",
];

const AST_NODE_TYPE_WHITELIST: &[&str] = &[
    "Expr",
    "Load",
    "Str",
    "Num",
    "BoolOp",
    "Compare",
    "And",
    "Eq",
    "NotEq",
    "Or",
    "GtE",
    "LtE",
    "Lt",
    "Gt",
    "BinOp",
    "Add",
    "Div",
    "Sub",
    "Mult",
    "Mod",
    "Pow",
    "LShift",
    "GShift",
    "BitAnd",
    "BitOr",
    "BitXor",
    "UnaryOp",
    "Invert",
    "Not",
    "UAdd",
    "USub",
    "NotIn",
    "In",
    "Is",
    "IsNot",
    "List",
    "Index",
    "Subscript",
    "Constant",
    "Name",
    "Call",
    "Attribute",
];

fn binop_class(op: BinOp) -> &'static str {
    match op {
        BinOp::Add => "Add",
        BinOp::Sub => "Sub",
        BinOp::Mul => "Mult",
        BinOp::Div => "Div",
        BinOp::FloorDiv => "FloorDiv",
        BinOp::Mod => "Mod",
        BinOp::Pow => "Pow",
        BinOp::MatMul => "MatMult",
        BinOp::LShift => "LShift",
        BinOp::RShift => "RShift",
        BinOp::BitAnd => "BitAnd",
        BinOp::BitOr => "BitOr",
        BinOp::BitXor => "BitXor",
    }
}

fn cmp_class(op: CmpOp) -> &'static str {
    match op {
        CmpOp::Eq => "Eq",
        CmpOp::NotEq => "NotEq",
        CmpOp::Lt => "Lt",
        CmpOp::LtE => "LtE",
        CmpOp::Gt => "Gt",
        CmpOp::GtE => "GtE",
        CmpOp::In => "In",
        CmpOp::NotIn => "NotIn",
        CmpOp::Is => "Is",
        CmpOp::IsNot => "IsNot",
    }
}

fn is_col_name(n: &str) -> bool {
    n.len() > 1 && n.starts_with('c') && n[1..].bytes().all(|b| b.is_ascii_digit())
}

/// `check_expression` from filtering.py, applied to our AST (all node classes `ast.walk` visits).
pub fn check_expression(text: &str) -> Option<Expr> {
    let e = pyexpr::parse_expr_statement(text).ok()?;
    let mut ok = true;
    let valid_name = |n: &str| {
        is_col_name(n)
            || BUILTIN_AND_MATH_FUNCTIONS.contains(&n)
            || STRING_AND_LIST_METHODS.contains(&n)
    };
    e.walk(&mut |node| {
        if !ok {
            return;
        }
        if !AST_NODE_TYPE_WHITELIST.contains(&node.class_name()) {
            ok = false;
            return;
        }
        // operator nodes visited by ast.walk
        let op_classes: Vec<&str> = match node {
            Expr::Bin(_, op, _) => vec![binop_class(*op)],
            Expr::Unary(op, _) => vec![match op {
                UnOp::Not => "Not",
                UnOp::Neg => "USub",
                UnOp::Pos => "UAdd",
                UnOp::Invert => "Invert",
            }],
            Expr::BoolOp(is_and, _) => vec![if *is_and { "And" } else { "Or" }],
            Expr::Compare(_, rest) => rest.iter().map(|(op, _)| cmp_class(*op)).collect(),
            Expr::Call(_, _, kw) if !kw.is_empty() => vec!["keyword"],
            _ => vec![],
        };
        if op_classes
            .iter()
            .any(|c| !AST_NODE_TYPE_WHITELIST.contains(c))
        {
            ok = false;
            return;
        }
        match node {
            Expr::Name(n) => {
                if !valid_name(n) {
                    ok = false;
                }
            }
            Expr::Call(func, _, _) => match func.as_ref() {
                Expr::Name(n) => {
                    if !BUILTIN_AND_MATH_FUNCTIONS.contains(&n.as_str()) {
                        ok = false;
                    }
                }
                Expr::Attr(_, a) => {
                    if !STRING_AND_LIST_METHODS.contains(&a.as_str()) {
                        ok = false;
                    }
                }
                _ => ok = false,
            },
            Expr::Attr(_, a) => {
                if !STRING_AND_LIST_METHODS.contains(&a.as_str()) {
                    ok = false;
                }
            }
            _ => {}
        }
    });
    if ok {
        Some(e)
    } else {
        None
    }
}

/// `get_operands` + the `secured` membership test.
fn operand_is_secured(cond: &str) -> bool {
    const ITEMS: &[&str] = &[
        "+", "-", "**", "*", "//", "/", "%", "<<", ">>", "&", "|", "^", "~", "<=", "<", ">=", ">",
        "==", "!=", "<>", " and ", " or ", " not ", " is ", " is not ", " in ", " not in ",
    ];
    let mut s = cond.to_string();
    for it in ITEMS {
        if s.contains(it) {
            s = s.replace(it, " ");
        }
    }
    s.split(' ')
        .any(|op| py_int(op).is_none() && SECURED.contains(&op))
}

/// Legacy Galaxy escapes undone by the script (in dict order).
fn unescape(cond: &str) -> String {
    let mut s = cond.to_string();
    for (k, v) in [
        ("__lt__", "<"),
        ("__le__", "<="),
        ("__eq__", "=="),
        ("__ne__", "!="),
        ("__gt__", ">"),
        ("__ge__", ">="),
        ("__sq__", "'"),
        ("__dq__", "\""),
        ("__ob__", "["),
        ("__cb__", "]"),
    ] {
        s = s.replace(k, v);
    }
    s
}

/// Columns referenced: every `c(\d)+` match in the condition text.
fn used_columns(cond: &str) -> Result<BTreeSet<usize>> {
    let b = cond.as_bytes();
    let mut out = BTreeSet::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'c' && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
            let mut j = i + 1;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let n: usize = cond[i + 1..j]
                .parse()
                .with_context(|| format!("column number {:?} too large", &cond[i + 1..j]))?;
            out.insert(n);
            i = j;
        } else {
            i += 1;
        }
    }
    Ok(out)
}

fn cast(t: ColType, s: &str) -> Result<Option<Value>> {
    Ok(match t {
        ColType::Str => Some(Value::Str(s.to_string())),
        ColType::List => Some(Value::List(
            s.chars().map(|c| Value::Str(c.to_string())).collect(),
        )),
        ColType::Int => match py_int(s) {
            Some(PyInt::Small(v)) => Some(Value::Int(v)),
            Some(PyInt::Big) => {
                bail!("Filter1: integer cell beyond 128 bits is not supported: {s:?}")
            }
            None => None,
        },
        ColType::Float => py_float(s).map(Value::Float),
    })
}

pub fn run(job: &Job) -> Result<()> {
    let out_path = job.output("out_file1")?;
    let bytes = std::fs::read(job.input("input")?)?;
    let cond_raw = job.param_str("cond")?;
    let header_lines = job.param_str("header_lines")?;

    let types = coltypes::column_types(&bytes);
    if types.is_empty() {
        // stop_err("Data does not appear to be tabular...") before the output is opened:
        // Galaxy keeps its pre-created 0-byte dataset and the job is ok.
        std::fs::write(out_path, b"")?;
        return Ok(());
    }
    let num_header_lines: i128 = match py_int(&header_lines) {
        Some(PyInt::Small(v)) => v,
        _ => bail!("Filter1: invalid header_lines {header_lines:?} (int() raises)"),
    };
    let cond = unescape(&cond_raw);
    let ast = if operand_is_secured(&cond) {
        None
    } else {
        check_expression(&cond)
    };
    let ast = match ast {
        Some(a) => a,
        None => {
            // stop_err: exit 0, output never opened
            std::fs::write(out_path, b"")?;
            return Ok(());
        }
    };
    let used = used_columns(&cond)?;
    let largest = match used.iter().max() {
        Some(&m) => m,
        None => bail!("Filter1: ValueError: max() arg is an empty sequence (no column referenced in {cond:?})"),
    };
    if largest > types.len() {
        bail!(
            "Filter1: IndexError: c{largest} referenced but the input has {} column(s)",
            types.len()
        );
    }
    // from here on the output file exists (opened for writing)
    std::fs::write(out_path, b"")?;
    if largest == 0 {
        // the generated unpacking statement is a SyntaxError -> stop_err, empty output
        return Ok(());
    }
    let decoded = decode_like_python(&bytes);
    let mut out = String::new();
    for (i, line) in universal_lines(&decoded.text).into_iter().enumerate() {
        if (i as i128) < num_header_lines {
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < largest {
            continue; // unpack ValueError -> invalid line
        }
        let mut vals: Vec<Value> = Vec::with_capacity(largest);
        let mut ok = true;
        for col in 1..=largest {
            let raw = fields[col - 1];
            if used.contains(&col) {
                match cast(types[col - 1], raw)? {
                    Some(v) => vals.push(v),
                    None => {
                        ok = false;
                        break;
                    }
                }
            } else {
                vals.push(Value::Str(raw.to_string()));
            }
        }
        if !ok {
            continue;
        }
        let lookup = |n: &str| -> Option<Value> {
            if is_col_name(n) {
                let k: usize = n[1..].parse().ok()?;
                if k >= 1 && k <= vals.len() {
                    return Some(vals[k - 1].clone());
                }
            }
            None
        };
        match pyexpr::eval(
            &ast,
            &Scope {
                vars: &lookup,
                env: FuncEnv::Filter1,
            },
        ) {
            Ok(v) => {
                if v.truthy() {
                    out.push_str(line);
                    out.push('\n');
                }
            }
            Err(EvalError::Py(..)) | Err(EvalError::Name(_)) => {} // invalid line
            Err(e @ EvalError::Unsupported(_)) => bail!("Filter1: cannot evaluate {cond:?}: {e}"),
        }
    }
    // a decoding error aborts the loop: lines written so far are kept (stop_err, exit 0)
    std::fs::write(out_path, out.as_bytes())?;
    if decoded.error {
        eprintln!(
            "Filter1: 'utf-8' codec can't decode the input (stop_err: partial output kept, exit 0)"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitelist() {
        assert!(check_expression("c2>=113").is_some());
        assert!(check_expression("c26==-3").is_some());
        assert!(check_expression("c1=='chr1' and c3-c2>=2000 and c6=='+'").is_some());
        assert!(check_expression("eval('1+1')").is_none());
        assert!(check_expression("[].__str__").is_none());
        assert!(check_expression("__builtins__").is_none());
        assert!(check_expression("'x' in globals").is_none());
        assert!(check_expression("'x' in [1,2,3]").is_some());
        assert!(check_expression("c3=='chr1' and c5>-5 and c5<+5").is_some());
        assert!(check_expression("c3=='chr1' and d5>5").is_none());
        assert!(check_expression("type(c1) != type(1)").is_some());
        assert!(check_expression("c1.split(',')[1] == '1'").is_some());
        assert!(check_expression("exec 1").is_none());
        assert!(check_expression("c1 // 2 > 1").is_none()); // FloorDiv is not whitelisted
        assert!(check_expression("c1 >> 2 > 1").is_none()); // RShift ("GShift" typo)
        assert!(check_expression("c1[0:2] == 'ab'").is_none()); // Slice
        assert!(check_expression("(c1, c2)").is_none()); // Tuple
        assert!(check_expression(" c1 > 2").is_none()); // IndentationError
    }

    #[test]
    fn operands() {
        assert!(!operand_is_secured("c2>=113"));
        assert!(operand_is_secured("c1 == 'a json b'"));
        assert!(!operand_is_secured("c1=='json'"));
        assert_eq!(
            used_columns("c1=='abc12' and c3>0")
                .unwrap()
                .into_iter()
                .collect::<Vec<_>>(),
            vec![1, 3, 12]
        );
        assert_eq!(
            unescape("c1__ge__5 and c2 __eq__ __sq__x__sq__"),
            "c1>=5 and c2 == 'x'"
        );
    }

    use crate::numeric::testutil::run_tool;
    use serde_json::json;

    fn filt(cond: &str, input: &str) -> (Result<()>, String) {
        let (r, o) = run_tool(
            run,
            json!({"cond": cond, "header_lines": "0"}),
            &[("input", input.as_bytes())],
            &["out_file1"],
        );
        (r, String::from_utf8(o[0].clone()).unwrap())
    }

    #[test]
    fn end_to_end() {
        // line 1 is only a typing fallback: c2 is int, so int("0.5") fails and line 1 is dropped
        assert_eq!(filt("c2>0", "a\t0.5\nb\t1\nc\t2\n").1, "b\t1\nc\t2\n");
        // a text cell in a filtered column makes the column str: ordering raises on every line
        assert_eq!(filt("c2<=1", "a\t0.5\nb\tx\nc\t2\n").1, "");
        // NA types the column float but float("NA") raises: that line is dropped
        assert_eq!(
            filt("c2>=0.14", "a\t0.2\nb\tNA\nc\t0.1\nd\t0.5\n").1,
            "a\t0.2\nd\t0.5\n"
        );
        // int vs float literal compares exactly; CRLF/lone CR become LF; final newline added
        assert_eq!(
            filt("c2>=113", "s1\t113\r\ns2\t112\rs3\t200").1,
            "s1\t113\ns3\t200\n"
        );
        // comments, blank and short lines are dropped
        assert_eq!(
            filt("c3==-3", "#h\n\na\tb\nx\ty\t-3\nz\tw\t3\n").1,
            "x\ty\t-3\n"
        );
        // empty input: stop_err, exit 0, empty output
        let (r, o) = filt("c2>1", "");
        assert!(r.is_ok() && o.is_empty());
        // invalid condition: stop_err, exit 0, empty output
        let (r, o) = filt("c2>1 and import", "a\t1\n");
        assert!(r.is_ok() && o.is_empty());
        // a column beyond the metadata: IndexError -> failed job
        assert!(filt("c26==1", "a\t1\n").0.is_err());
        // == between str and number is False, != True (no exception)
        assert_eq!(filt("c1!=0", "a\t1\nb\t2\n").1, "a\t1\nb\t2\n");
    }
}
