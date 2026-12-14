//! Galaxy built-in `trimmer` 0.0.2. Spec: spec/galaxy-core/trimmer.md.
//!
//! `trimmer.py -a -f in -c COL -s START -e END -i IGNORE [-q]`: Python text-mode lines, blank
//! lines dropped, Python (code point) slicing of the whole line (col 0) or of one column; a
//! column past the line end exits 1 (job fails).
use crate::io::Job;
use crate::text::galaxy;
use crate::text::lines::py_text_lines;
use crate::text::py;
use anyhow::{anyhow, bail, Result};
use std::collections::HashSet;

pub fn trim(
    data: &[u8],
    col: i64,
    start: i64,
    end: i64,
    ignore: &str,
    fastq: bool,
) -> Result<Vec<u8>> {
    let mut invalid: HashSet<char> = HashSet::new();
    if !ignore.is_empty() && ignore != "None" {
        for c in ignore.split(',') {
            // -a: ASCII codes
            let code = py::int(c).ok_or_else(|| anyhow!("trimmer: invalid ignore code {c:?}"))?;
            invalid.insert(
                char::from_u32(code as u32)
                    .ok_or_else(|| anyhow!("trimmer: chr({code}) out of range"))?,
            );
        }
    }
    let slice = |s: &str| -> String {
        if end == 0 {
            py::str_slice(s, Some(start - 1), None)
        } else {
            py::str_slice(s, Some(start - 1), Some(end))
        }
    };
    let mut out = String::new();
    for (i, line) in py_text_lines(data)?.into_iter().enumerate() {
        if line.is_empty() {
            continue;
        }
        if fastq && i % 2 == 0 {
            out.push_str(&line);
            out.push('\n');
            continue;
        }
        let first = line.chars().next().unwrap();
        let line = if invalid.contains(&first) {
            line
        } else if col == 0 {
            slice(&line)
        } else {
            let mut fields: Vec<String> = line.split('\t').map(|s| s.to_string()).collect();
            if col > fields.len() as i64 {
                bail!("trimmer: Column {col} does not exist. Check input parameters (exit 1)");
            }
            // fields[col - 1] with Python indexing (col < 0 counts from the end)
            let n = fields.len() as i64;
            let idx = if col - 1 < 0 { col - 1 + n } else { col - 1 };
            if idx < 0 {
                bail!("trimmer: IndexError: list index out of range");
            }
            let idx = idx as usize;
            fields[idx] = slice(&fields[idx]);
            fields.join("\t")
        };
        out.push_str(&line);
        out.push('\n');
    }
    Ok(out.into_bytes())
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("input1")?)?;
    let col = galaxy::opt(job, "col").map_or(Ok(0), |_| galaxy::int(job, "col"))?;
    let start = galaxy::opt(job, "start").map_or(Ok(0), |_| galaxy::int(job, "start"))?;
    let end = galaxy::opt(job, "end").map_or(Ok(0), |_| galaxy::int(job, "end"))?;
    // `-i '$ignore'`: an unset select renders as 'None'
    let ignore = galaxy::opt(job, "ignore").map_or("None".to_string(), galaxy::render);
    let fastq = !galaxy::s(job, "fastq").is_empty();
    let out_path = job.output("out_file1")?;
    match trim(&data, col, start, end, &ignore, fastq) {
        Ok(out) => galaxy::write(out_path, &out),
        Err(e) => {
            galaxy::write(out_path, b"")?;
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn step361() {
        let got = trim(b"read_1\tMK*\n\nr2_1\tAA\r\nx\n", 1, 1, -2, "None", false).unwrap();
        assert_eq!(got, b"read\tMK*\nr2\tAA\n\n".to_vec());
        assert!(trim(b"a\tb\n", 3, 1, -2, "None", false).is_err());
        // ignored first characters (ASCII codes) pass unchanged
        assert_eq!(
            trim(b">abc\nabc\n", 0, 2, 0, "62", false).unwrap(),
            b">abc\nbc\n".to_vec()
        );
    }
}
