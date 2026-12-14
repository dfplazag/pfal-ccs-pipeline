//! Galaxy built-in model operation `__EXTRACT_DATASET__` (1.0.1 pinned, 1.0.2 run).
//! Spec: spec/galaxy-core/__EXTRACT_DATASET__.md.
//!
//! `first` / `by_index` (Python list index) / `by_identifier` (identifier sanitized to
//! `[A-Za-z0-9_\-#]`, first exact match); the extracted dataset is a copy of the element's
//! file. A missing element fails the invocation.
use crate::io::Job;
use crate::text::galaxy;
use crate::text::py;
use anyhow::{anyhow, bail, Result};

pub fn run(job: &Job) -> Result<()> {
    let elements = job.input_list("input")?;
    let how = galaxy::s(job, "which|which_dataset");
    let el = match how.as_str() {
        "first" => elements.first().ok_or_else(|| {
            anyhow!("__EXTRACT_DATASET__: Input collection has no dataset elements.")
        })?,
        "by_identifier" => {
            let raw = galaxy::s(job, "which|identifier");
            // <sanitizer invalid_char=""> valid: ascii letters, digits, _ - #
            let ident: String = raw
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || "_-#".contains(*c))
                .collect();
            elements
                .iter()
                .find(|e| e.identifier == ident)
                .ok_or_else(|| anyhow!("__EXTRACT_DATASET__: Dataset collection has no element_identifier with key {ident}."))?
        }
        "by_index" => {
            let idx = galaxy::int(job, "which|index")?;
            py::index(elements, idx).ok_or_else(|| {
                anyhow!("__EXTRACT_DATASET__: IndexError: list index out of range ({idx})")
            })?
        }
        other => bail!("__EXTRACT_DATASET__: Invalid tool parameters (which_dataset = {other:?})."),
    };
    let data = galaxy::read(&el.path)?;
    galaxy::write(job.output("output")?, &data)
}

#[cfg(test)]
mod tests {
    use crate::text::testutil::JobBuilder;
    use serde_json::json;

    fn els() -> Vec<(&'static str, &'static [u8])> {
        vec![("ICF_IT", b"a\n"), ("K1R", b"b\n"), ("K1R", b"dup\n")]
    }

    #[test]
    fn by_identifier_index_first() {
        let b = JobBuilder::new(
            json!({"which": {"which_dataset": "by_identifier", "identifier": "K1R"}}),
        )
        .list("input", &els())
        .output("output");
        super::run(&b.job).unwrap();
        assert_eq!(b.read_output("output"), b"b\n".to_vec());
        // the identifier sanitizer deletes characters outside [A-Za-z0-9_-#]
        let b = JobBuilder::new(
            json!({"which": {"which_dataset": "by_identifier", "identifier": "ICF_IT "}}),
        )
        .list("input", &els())
        .output("output");
        super::run(&b.job).unwrap();
        assert_eq!(b.read_output("output"), b"a\n".to_vec());
        let b = JobBuilder::new(json!({"which": {"which_dataset": "by_index", "index": "-1"}}))
            .list("input", &els())
            .output("output");
        super::run(&b.job).unwrap();
        assert_eq!(b.read_output("output"), b"dup\n".to_vec());
        let b = JobBuilder::new(json!({"which": {"which_dataset": "first"}}))
            .list("input", &els())
            .output("output");
        super::run(&b.job).unwrap();
        assert_eq!(b.read_output("output"), b"a\n".to_vec());
    }

    #[test]
    fn missing_identifier_fails() {
        let b = JobBuilder::new(
            json!({"which": {"which_dataset": "by_identifier", "identifier": "GNF"}}),
        )
        .list("input", &els())
        .output("output");
        assert!(super::run(&b.job).is_err());
        let b = JobBuilder::new(json!({"which": {"which_dataset": "first"}}))
            .list("input", &[])
            .output("output");
        assert!(super::run(&b.job).is_err());
    }
}
