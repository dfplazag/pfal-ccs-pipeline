//! Galaxy built-in model operation `__RELABEL_FROM_FILE__` 1.1.0.
//! Spec: spec/galaxy-core/__RELABEL_FROM_FILE__.md.
//!
//! `RelabelFromFileTool.produce_outputs`: read the labels file (`readlines(10_000_000)`, text
//! mode), `tabular`: every line `strip().split("\t")` must have exactly 2 columns (map old ->
//! new; later duplicates win); `tabular_extended`: columns `from`/`to`; `txt`: line i labels
//! element i. Each new label is `strip()`ped, must match `^[\w\- \.,]+$` and be unique; element
//! order is the input collection order. Any violation fails the step.
use crate::io::{self, Job};
use crate::text::galaxy;
use crate::text::lines::py_text_lines_term;
use crate::text::py;
use anyhow::{bail, Result};
use regex::Regex;
use std::collections::{HashMap, HashSet};

/// `fh.readlines(hint)` in text mode: whole lines until the total length reaches `hint`.
fn readlines(data: &[u8], hint: usize) -> Result<Vec<String>> {
    let mut out = Vec::new();
    let mut n = 0usize;
    for (l, term) in py_text_lines_term(data)? {
        let len = l.chars().count() + term as usize;
        let mut s = l;
        if term {
            s.push('\n');
        }
        out.push(s);
        n += len;
        if n >= hint {
            break;
        }
    }
    Ok(out)
}

pub struct How {
    pub select: String,
    pub strict: bool,
    pub from: i64,
    pub to: i64,
}

/// New identifiers in input order.
pub fn relabel(identifiers: &[String], labels: &[u8], how: &How) -> Result<Vec<String>> {
    // DatabaseOperationTool._read_text_file_lines
    let new_labels = readlines(labels, 10_000_000)?;
    if how.strict && identifiers.len() != new_labels.len() {
        bail!(
            "__RELABEL_FROM_FILE__: Relabel mapping file contains incorrect number of identifiers"
        );
    }
    let valid = Regex::new(r"^[\w\- \.,]+$").unwrap();
    let mut result: Vec<String> = Vec::with_capacity(identifiers.len());
    let mut seen: HashSet<String> = HashSet::new();
    let mut add = |label: &str| -> Result<()> {
        let l = py::strip(label).to_string();
        if !valid.is_match(&l) {
            bail!("__RELABEL_FROM_FILE__: Invalid new collection identifier [{l}]");
        }
        if !seen.insert(l.clone()) {
            bail!("__RELABEL_FROM_FILE__: New identifier [{l}] appears twice in resulting collection, these values must be unique.");
        }
        result.push(l);
        Ok(())
    };
    if how.select == "tabular" || how.select == "tabular_extended" {
        let (fi, ti) = if how.select == "tabular" {
            (0, 1)
        } else {
            (how.from - 1, how.to - 1)
        };
        if fi < 0 || ti < 0 {
            bail!("__RELABEL_FROM_FILE__: Column < 1 specified for relabel mapping file. Column count starts at 1.");
        }
        let mut map: HashMap<String, String> = HashMap::new();
        for (i, line) in new_labels.iter().enumerate() {
            let cols: Vec<&str> = py::strip(line).split('\t').collect();
            if how.select == "tabular" && cols.len() != 2 {
                bail!("__RELABEL_FROM_FILE__: Relabel mapping file contains {} columns on line {}, but 2 are required", cols.len(), i + 1);
            }
            let (Some(k), Some(v)) = (cols.get(fi as usize), cols.get(ti as usize)) else {
                bail!("__RELABEL_FROM_FILE__: Specified column number > number of columns [{}] on line {} of relabel mapping file.", cols.len(), i + 1);
            };
            map.insert(k.to_string(), v.to_string());
        }
        for id in identifiers {
            let new = match map.get(id) {
                Some(v) => Some(v.clone()),
                None if how.strict => None,
                None => Some(id.clone()),
            };
            match new {
                Some(v) if !v.is_empty() => add(&v)?,
                _ => bail!("__RELABEL_FROM_FILE__: Failed to find original identifier [{id}]"),
            }
        }
    } else {
        if identifiers.len() > new_labels.len() {
            bail!("__RELABEL_FROM_FILE__: Relabel mapping file contains less lines than there are collection elements to relabel.");
        }
        for (i, _) in identifiers.iter().enumerate() {
            add(&new_labels[i])?;
        }
    }
    Ok(result)
}

pub fn run(job: &Job) -> Result<()> {
    let elements = job.input_list("input")?;
    let labels = galaxy::read(job.input("how|labels")?)?;
    let how = How {
        select: galaxy::s(job, "how|how_select"),
        strict: galaxy::b(job, "how|strict")?,
        from: galaxy::opt(job, "how|from").map_or(Ok(1), |_| galaxy::int(job, "how|from"))?,
        to: galaxy::opt(job, "how|to").map_or(Ok(2), |_| galaxy::int(job, "how|to"))?,
    };
    let ids: Vec<String> = elements.iter().map(|e| e.identifier.clone()).collect();
    let new_ids = relabel(&ids, &labels, &how)?;
    let mut out = Vec::with_capacity(elements.len());
    for (i, (e, new)) in elements.iter().zip(new_ids).enumerate() {
        let ext = e
            .path
            .extension()
            .map(|x| format!(".{}", x.to_string_lossy()))
            .unwrap_or_default();
        let fname = galaxy::element_filename(i, &new, &ext);
        out.push((new, fname, galaxy::read(&e.path)?));
    }
    io::write_collection(job.output_coll("output")?, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab() -> How {
        How {
            select: "tabular".into(),
            strict: false,
            from: 1,
            to: 2,
        }
    }

    fn ids(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn mapping_keeps_order_and_unmapped() {
        let got = relabel(
            &ids(&["bc1", "bc2", "bc3"]),
            b"bc3\tS3 \nbc1\t S1\nbc1\tS1b\r\n",
            &tab(),
        )
        .unwrap();
        assert_eq!(got, vec!["S1b", "bc2", "S3"]);
    }

    #[test]
    fn malformed_mapping_fails() {
        assert!(relabel(&ids(&["a"]), b"a\tb\tc\n", &tab()).is_err());
        assert!(relabel(&ids(&["a"]), b"a\tb\n\n", &tab()).is_err()); // trailing blank line
        assert!(relabel(&ids(&["a", "b"]), b"a\tx\nb\tx\n", &tab()).is_err()); // duplicate
        assert!(relabel(&ids(&["a"]), b"a\tx/y\n", &tab()).is_err()); // invalid char
        let strict = How {
            strict: true,
            ..tab()
        };
        assert!(relabel(&ids(&["a", "b"]), b"a\tx\nc\ty\n", &strict).is_err());
    }

    #[test]
    fn txt_mode_and_collection_output() {
        let txt = How {
            select: "txt".into(),
            strict: false,
            from: 1,
            to: 2,
        };
        assert_eq!(
            relabel(&ids(&["a", "b"]), b" x \ny\nz\n", &txt).unwrap(),
            vec!["x", "y"]
        );
        assert!(relabel(&ids(&["a", "b", "c"]), b"x\ny\n", &txt).is_err());
        use crate::text::testutil::JobBuilder;
        let b =
            JobBuilder::new(serde_json::json!({"how": {"how_select": "tabular", "strict": false}}))
                .list("input", &[("bc2", b"2"), ("bc1", b"1")])
                .input("how|labels", b"bc1\tS1\nbc2\tS 2\n")
                .coll("output");
        run(&b.job).unwrap();
        assert_eq!(
            b.read_coll("output"),
            vec![
                ("S 2".to_string(), b"2".to_vec()),
                ("S1".to_string(), b"1".to_vec())
            ]
        );
    }
}
