//! Galaxy tool `mergeCols1` 1.0.2 (devteam/merge_cols). Spec: spec/text-tools/mergeCols1.md.
//!
//! `mergeCols.py`: for each non-empty, non-`#` line (Python text mode), append TAB + the plain
//! concatenation of the selected fields (`fields[int(col)-1]`, Python indexing; a failing
//! column is silently skipped for that line).
use crate::io::Job;
use crate::text::galaxy;
use crate::text::lines::py_text_lines;
use crate::text::py;
use anyhow::Result;
use serde_json::Value;

pub fn merge_cols(data: &[u8], cols: &[String]) -> Result<Vec<u8>> {
    let mut out = String::new();
    for line in py_text_lines(data)? {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        out.push_str(&line);
        out.push('\t');
        for c in cols {
            if let Some(f) = py::int(c).and_then(|i| py::index(&fields, i - 1)) {
                out.push_str(f);
            }
        }
        out.push('\n');
    }
    Ok(out.into_bytes())
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("input1")?)?;
    let mut cols = vec![galaxy::req(job, "col1")?, galaxy::req(job, "col2")?];
    if let Some(Value::Array(reps)) = galaxy::opt(job, "columns") {
        for r in reps {
            cols.push(r.get("datacol").map(galaxy::render).unwrap_or_default());
        }
    }
    let out = merge_cols(&data, &cols)?;
    galaxy::write(job.output("out_file1")?, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_basic() {
        let cols: Vec<String> = ["1", "5", "2"].iter().map(|s| s.to_string()).collect();
        let got = merge_cols(b"#c\nA\tB\tx\ty\t_\r\n\nC\tD\n", &cols).unwrap();
        // missing column 5 on the last line is skipped; CRLF normalised; '#' and empty dropped
        assert_eq!(got, b"A\tB\tx\ty\t_\tA_B\nC\tD\tCD\n".to_vec());
    }
}
