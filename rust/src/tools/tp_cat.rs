//! Galaxy tool `tp_cat` 9.5+galaxy0 (bgruening/text_processing). Spec: spec/text-tools/tp_cat.md.
//!
//! `cat '$file' >> out` for every dataset of the `multiple="true"` input `inputs` (connection /
//! collection order), then for every `queries_N|inputs2` (numeric N order): raw byte
//! concatenation, no newline normalisation.
use crate::io::Job;
use crate::text::galaxy;
use anyhow::Result;

pub fn run(job: &Job) -> Result<()> {
    let mut out = Vec::new();
    for e in galaxy::datasets(job, "inputs") {
        out.extend(galaxy::read(&e.path)?);
    }
    for (_, paths) in galaxy::repeat_inputs(job, "queries", "inputs2") {
        for p in paths {
            out.extend(galaxy::read(&p)?);
        }
    }
    galaxy::write(job.output("out_file1")?, &out)
}

#[cfg(test)]
mod tests {
    use crate::text::testutil::JobBuilder;

    #[test]
    fn connection_order() {
        let b = JobBuilder::new(serde_json::json!({"queries": []}))
            .list(
                "inputs",
                &[
                    ("42_out_file1", b">r\nAC\n"),
                    ("56_output", b""),
                    ("x", b">t\nGG"),
                ],
            )
            .output("out_file1");
        super::run(&b.job).unwrap();
        assert_eq!(b.read_output("out_file1"), b">r\nAC\n>t\nGG".to_vec());
    }
}
