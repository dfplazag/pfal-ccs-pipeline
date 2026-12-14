//! Galaxy built-in model operation `__FILTER_EMPTY_DATASETS__` (1.0.0 pinned, 1.1.0 run).
//! Spec: spec/galaxy-core/__FILTER_EMPTY_DATASETS__.md.
//!
//! Keeps the elements whose dataset has at least one byte of (decompressed) data, with the same
//! identifiers in the original order. With the 1.1.0 `replacement` input, empty elements are
//! replaced by a copy of it instead of being dropped.
use crate::io::{self, Job};
use crate::text::galaxy;
use crate::text::inflate;
use anyhow::Result;

/// `FilterEmptyDatasetsTool.element_is_valid`: has_data() and the first byte of
/// `get_fileobj_raw` (gzip transparently decompressed).
pub fn is_non_empty(data: &[u8]) -> bool {
    if data.is_empty() {
        return false;
    }
    if inflate::is_gzip(data) {
        return match inflate::gunzip(data) {
            Ok(d) => !d.is_empty(),
            Err(_) => true,
        };
    }
    true
}

pub fn run(job: &Job) -> Result<()> {
    let elements = job.input_list("input")?;
    let replacement = match job.inputs.get("replacement") {
        Some(p) => Some(galaxy::read(p)?),
        None => None,
    };
    let mut out = Vec::new();
    for e in elements {
        let data = galaxy::read(&e.path)?;
        let ext = e
            .path
            .extension()
            .map(|x| format!(".{}", x.to_string_lossy()))
            .unwrap_or_default();
        let bytes = if is_non_empty(&data) {
            data
        } else if let Some(r) = &replacement {
            r.clone()
        } else {
            continue;
        };
        let fname = galaxy::element_filename(out.len(), &e.identifier, &ext);
        out.push((e.identifier.clone(), fname, bytes));
    }
    io::write_collection(job.output_coll("output")?, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emptiness() {
        assert!(!is_non_empty(b""));
        assert!(is_non_empty(b"\n"));
        assert!(is_non_empty(b" "));
    }

    #[test]
    fn keeps_order_and_identifiers() {
        use crate::text::testutil::JobBuilder;
        let els: Vec<(&str, &[u8])> =
            vec![("S2", b"x\n"), ("S1 ", b""), ("S10", b"\n"), ("A", b"")];
        let b = JobBuilder::new(serde_json::json!({"input": "<connected>"}))
            .list("input", &els)
            .coll("output");
        run(&b.job).unwrap();
        assert_eq!(
            b.read_coll("output"),
            vec![
                ("S2".to_string(), b"x\n".to_vec()),
                ("S10".to_string(), b"\n".to_vec())
            ]
        );
        // all empty -> empty collection (downstream reductions then fail)
        let b = JobBuilder::new(serde_json::json!({}))
            .list("input", &[("a", b""), ("b", b"")])
            .coll("output");
        run(&b.job).unwrap();
        assert!(b.read_coll("output").is_empty());
        // 1.1.0 replacement
        let b = JobBuilder::new(serde_json::json!({}))
            .list("input", &[("a", b""), ("b", b"y")])
            .input("replacement", b"R")
            .coll("output");
        run(&b.job).unwrap();
        assert_eq!(
            b.read_coll("output"),
            vec![
                ("a".to_string(), b"R".to_vec()),
                ("b".to_string(), b"y".to_vec())
            ]
        );
    }
}
