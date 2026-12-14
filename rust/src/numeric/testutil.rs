//! Test helper: run a tool on in-memory inputs through a real `Job` (temporary files).
use crate::io::Job;
use anyhow::Result;
use indexmap::IndexMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Run `tool` with `params`, dataset inputs `(name, bytes)` and dataset outputs `names`.
/// Returns the tool result and the bytes of each output (empty if it was not written).
pub fn run_tool(
    tool: fn(&Job) -> Result<()>,
    params: serde_json::Value,
    inputs: &[(&str, &[u8])],
    outputs: &[&str],
) -> (Result<()>, Vec<Vec<u8>>) {
    let dir = std::env::temp_dir().join(format!(
        "pgt-a-test-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst)
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut ins = IndexMap::new();
    for (k, (name, data)) in inputs.iter().enumerate() {
        let p = dir.join(format!("in{k}"));
        std::fs::write(&p, data).unwrap();
        ins.insert(name.to_string(), p);
    }
    let mut outs: IndexMap<String, PathBuf> = IndexMap::new();
    for (k, name) in outputs.iter().enumerate() {
        outs.insert(name.to_string(), dir.join(format!("out{k}")));
    }
    let job = Job {
        params,
        inputs: ins,
        input_lists: IndexMap::new(),
        outputs: outs.clone(),
        output_colls: IndexMap::new(),
    };
    let r = tool(&job);
    let bytes = outs
        .values()
        .map(|p| std::fs::read(p).unwrap_or_default())
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    (r, bytes)
}

fn unescape_py(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(k @ ('x' | 'u' | 'U')) => {
                let n = match k {
                    'x' => 2,
                    'u' => 4,
                    _ => 8,
                };
                let h: String = (0..n).filter_map(|_| it.next()).collect();
                out.push(char::from_u32(u32::from_str_radix(&h, 16).unwrap()).unwrap());
            }
            other => panic!("unexpected escape {other:?}"),
        }
    }
    out
}

/// Compare the Python-semantics helpers with CPython reference values produced by
/// `src/numeric/fuzz_cpython.py` (set PGT_FUZZ=<file>; skipped otherwise):
///   python3 -I src/numeric/fuzz_cpython.py /tmp/fuzz.tsv && PGT_FUZZ=/tmp/fuzz.tsv cargo test fuzz
/// Covers repr, numpy format_float_positional (oracle port), '%g', '%.Nf', int()/float() grammars,
/// Galaxy's column-type guess, and precise_xstrtod (oracle port from conform_reference.py).
#[test]
fn fuzz_against_cpython() {
    use super::coltypes::guess;
    use super::pyfmt::*;
    use super::pyparse::{py_float, py_int, PyInt};
    let Ok(path) = std::env::var("PGT_FUZZ") else {
        return;
    };
    let text = std::fs::read_to_string(path).unwrap();
    let f = |h: &str| f64::from_bits(u64::from_str_radix(h, 16).unwrap());
    let (mut n, mut bad) = (0usize, Vec::new());
    for line in text.lines() {
        let mut p = line.splitn(3, '\t');
        let (kind, input, exp) = (p.next().unwrap(), p.next().unwrap(), p.next().unwrap());
        let got = match kind {
            "repr" => py_float_repr(f(input)),
            "ffp" => format_float_positional(f(input)),
            "g" => py_percent_g(f(input)),
            k if k.starts_with("pf") => py_percent_f(f(input), k[2..].parse().unwrap()),
            "int" => match py_int(&unescape_py(input)) {
                Some(PyInt::Small(v)) => v.to_string(),
                Some(PyInt::Big) => "BIG".into(),
                None => "ERR".into(),
            },
            "float" => match py_float(&unescape_py(input)) {
                Some(v) if v.is_nan() => {
                    if exp != "ERR" && f(exp).is_nan() {
                        exp.to_string()
                    } else {
                        "nan".into()
                    }
                }
                Some(v) => format!("{:016x}", v.to_bits()),
                None => "ERR".into(),
            },
            "guess" => {
                guess(&unescape_py(input)).map_or("None".to_string(), |t| t.name().to_string())
            }
            "pxs" => {
                let (v, end, err) = super::pandas::precise_xstrtod(input.as_bytes());
                if err || end == 0 || end != input.len() {
                    "ERR".into()
                } else {
                    format!("{:016x}", v.to_bits())
                }
            }
            other => panic!("kind {other}"),
        };
        n += 1;
        if got != exp {
            bad.push(format!("{kind} {input:?}: got {got:?} expected {exp:?}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {n} mismatches, e.g.:\n{}",
        bad.len(),
        bad[..bad.len().min(15)].join("\n")
    );
    eprintln!("fuzz_against_cpython: {n} cases, 0 mismatches");
}
