//! Galaxy tool `fasta2tab` 1.1.1 (devteam/fasta_to_tabular). Spec: spec/text-tools/fasta2tab.md.
//!
//! `fasta_to_tabular.py` replayed on Python text-mode lines, including the quirks: the newline
//! before a header depends on its physical line index (`i > 0`), the final newline is written
//! only when the file has >= 2 physical lines, and an empty input crashes (UnboundLocalError ->
//! job fails).
use crate::io::Job;
use crate::text::galaxy;
use crate::text::lines::py_text_lines;
use crate::text::py;
use anyhow::{bail, Result};

pub fn fasta2tab(data: &[u8], keep_first: i64, descr_split: i64) -> Result<Vec<u8>> {
    let keep_first: Option<i64> = if keep_first == 0 {
        None
    } else if descr_split == 1 {
        Some(keep_first + 1)
    } else {
        Some(keep_first)
    };
    if descr_split < 1 {
        bail!("fasta2tab: Bad description split value (should be 1 or more)");
    }
    let lines = py_text_lines(data)?;
    if lines.is_empty() {
        bail!("fasta2tab: UnboundLocalError: local variable 'i' referenced before assignment (empty input) - job fails");
    }
    let mut out = String::new();
    for (i, line) in lines.iter().enumerate() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('>') {
            let line = line.replace('\t', " ");
            if i > 0 {
                out.push('\n');
            }
            if descr_split == 1 {
                out.push_str(&py::str_slice(&line, Some(1), keep_first));
            } else {
                let rest = py::str_slice(&line, Some(1), None);
                let mut words = py::split_ws(&rest, descr_split - 1);
                if words.is_empty() {
                    bail!(
                        "fasta2tab: IndexError: list index out of range (empty header) - job fails"
                    );
                }
                words[0] = py::str_slice(&words[0], Some(0), keep_first);
                while (words.len() as i64) < descr_split {
                    words.push(String::new());
                }
                out.push_str(&words.join("\t"));
            }
            out.push('\t');
        } else {
            out.push_str(line);
        }
    }
    if lines.len() > 1 {
        out.push('\n');
    }
    Ok(out.into_bytes())
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("input")?)?;
    let keep_first =
        galaxy::opt(job, "keep_first").map_or(Ok(0), |_| galaxy::int(job, "keep_first"))?;
    let descr =
        galaxy::opt(job, "descr_columns").map_or(Ok(1), |_| galaxy::int(job, "descr_columns"))?;
    let out_path = job.output("output")?;
    match fasta2tab(&data, keep_first, descr) {
        Ok(out) => galaxy::write(out_path, &out),
        Err(e) => {
            galaxy::write(out_path, b"")?; // the script opened the output before crashing
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quirks() {
        assert_eq!(
            fasta2tab(b">a b\tc\nAC\nGT\n>d\nTT\n", 0, 1).unwrap(),
            b"a b c\tACGT\nd\tTT\n".to_vec()
        );
        // single physical line: no final newline
        assert_eq!(fasta2tab(b">id\n", 0, 1).unwrap(), b"id\t".to_vec());
        // leading blank line -> output starts with an empty line
        assert_eq!(
            fasta2tab(b"\n>id\nA\n", 0, 1).unwrap(),
            b"\nid\tA\n".to_vec()
        );
        assert!(fasta2tab(b"", 0, 1).is_err());
        // CRLF input
        assert_eq!(
            fasta2tab(b">x\r\nAC\r\n", 0, 1).unwrap(),
            b"x\tAC\n".to_vec()
        );
        // descr_columns = 2, keep_first = 3
        assert_eq!(
            fasta2tab(b">abcdef gh ij\nA\n", 3, 2).unwrap(),
            b"abc\tgh ij\tA\n".to_vec()
        );
    }
}
