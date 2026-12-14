//! Galaxy tool `tab2fasta` 1.1.1 (devteam/tabular_to_fasta). Spec: spec/text-tools/tab2fasta.md.
//!
//! `tabular_to_fasta.py`: for each non-empty, non-`#` line, `>` + `_`.join(title fields) + `\n` +
//! sequence field + `\n`; one leading `>` is removed from the first title field; lines with a
//! missing column are skipped.
use crate::io::Job;
use crate::text::galaxy;
use crate::text::lines::py_text_lines;
use crate::text::py;
use anyhow::{bail, Result};

pub fn tab2fasta(data: &[u8], title_col: &str, seq_col: &str) -> Result<Vec<u8>> {
    if title_col == "None" || seq_col == "None" {
        bail!("tab2fasta: Columns not specified.");
    }
    let Some(sc) = py::int(seq_col) else {
        bail!("tab2fasta: Invalid Sequence Column: {seq_col}.")
    };
    let sc = sc - 1;
    let titles: Vec<&str> = title_col.split(',').collect();
    let mut out = String::new();
    for line in py_text_lines(data)? {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        let mut title: Vec<&str> = Vec::with_capacity(titles.len());
        let mut ok = true;
        for j in &titles {
            match py::int(j).and_then(|j| py::index(&fields, j - 1)) {
                Some(f) => title.push(f),
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if !ok {
            continue;
        }
        let Some(seq) = py::index(&fields, sc) else {
            continue;
        };
        if let Some(t) = title[0].strip_prefix('>') {
            title[0] = t;
        }
        out.push('>');
        out.push_str(&title.join("_"));
        out.push('\n');
        out.push_str(seq);
        out.push('\n');
    }
    Ok(out.into_bytes())
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("input")?)?;
    // multiple data_column: Galaxy renders the list comma-joined ("1,2"; ["6"] -> "6").
    let title_col = galaxy::opt(job, "title_col").map_or("None".to_string(), galaxy::render);
    let seq_col = galaxy::opt(job, "seq_col").map_or("None".to_string(), galaxy::render);
    let out = tab2fasta(&data, &title_col, &seq_col)?;
    galaxy::write(job.output("output")?, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic() {
        let got = tab2fasta(b">a\tb\tACGT\n#x\n\nshort\n>>c\td\t\n", "1,2", "3").unwrap();
        assert_eq!(got, b">a_b\nACGT\n>>c_d\n\n".to_vec());
        assert_eq!(tab2fasta(b"", "1", "2").unwrap(), b"".to_vec());
    }
}
