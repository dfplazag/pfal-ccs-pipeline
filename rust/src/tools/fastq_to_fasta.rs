//! Galaxy tool `fastq_to_fasta_python` 1.1.5+galaxy2 (devteam/fastqtofasta).
//! Spec: spec/text-tools/fastq_to_fasta_python.md.
//!
//! `gx-fastq-to-fasta` (galaxy_sequence_utils 1.1.5 `fastqReader` + `fastaWriter`): records read in
//! Python text mode; header = first non-blank line (must start with `@`), multi-line sequence
//! until a `+` line (bare or repeating the header), quality lines until their length reaches the
//! sequence length (characters, or whitespace-separated tokens for decimal qualities); lengths
//! must match. Output `>` + header[1:] + `\n` + sequence + `\n`. Gzip input (`fastqsanger.gz`) is
//! detected by its magic bytes and decompressed, as the `.gz` ext would make the tool do.
use crate::io::Job;
use crate::text::galaxy;
use crate::text::inflate;
use crate::text::lines::py_text_lines_term;
use anyhow::{bail, Result};

fn quality_len(q: &str) -> usize {
    if q.contains(' ') || q.contains('\t') {
        crate::text::py::split_ws(crate::text::py::rstrip(q), -1).len()
    } else {
        q.chars().count()
    }
}

pub fn fastq_to_fasta(raw: &[u8]) -> Result<Vec<u8>> {
    let data = if inflate::is_gzip(raw) {
        inflate::gunzip(raw)?
    } else {
        raw.to_vec()
    };
    // readline(): every line before EOF is non-empty (it ends in '\n' unless it is the last)
    let lines = py_text_lines_term(&data)?;
    let mut out = String::new();
    let mut i = 0;
    loop {
        // header: skip blank lines
        let mut header = None;
        while i < lines.len() {
            let l = &lines[i].0;
            i += 1;
            if !l.is_empty() {
                header = Some(l.clone());
                break;
            }
        }
        let Some(id_line) = header else { break };
        if !id_line.starts_with('@') {
            bail!("fastq_to_fasta: fastqFormatError: Invalid FASTQ header: {id_line}");
        }
        let mut seq = String::new();
        loop {
            if i >= lines.len() {
                bail!("fastq_to_fasta: fastqFormatError: Invalid FASTQ file: could not find quality score of sequence identifier {id_line}.");
            }
            let l = &lines[i].0;
            i += 1;
            if !l.starts_with('+') {
                seq.push_str(l);
            } else if l.chars().count() == 1 || l[1..] == id_line[1..] {
                break;
            } else {
                bail!("fastq_to_fasta: fastqFormatError: quality score identifier ({l}) does not match sequence identifier ({id_line}).");
            }
        }
        let seq_len = seq.chars().count();
        let mut qual = String::new();
        while quality_len(&qual) < seq_len {
            if i >= lines.len() {
                break;
            }
            qual.push_str(&lines[i].0);
            i += 1;
        }
        let ql = quality_len(&qual);
        if ql != seq_len {
            bail!("fastq_to_fasta: AssertionError: Invalid FASTQ file: quality score length ({ql}) does not match sequence length ({seq_len})");
        }
        out.push('>');
        out.push_str(&id_line[1..]);
        out.push('\n');
        out.push_str(&seq);
        out.push('\n');
    }
    Ok(out.into_bytes())
}

pub fn run(job: &Job) -> Result<()> {
    let raw = galaxy::read(job.input("input_file")?)?;
    let out_path = job.output("output_file")?;
    match fastq_to_fasta(&raw) {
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
    fn records() {
        let fq = b"@m64204e/1/ccs fwd\nACGT\n+\nIIII\n\n@r2\r\nAC\r\nGT\r\n+r2\r\nII\r\nII\r\n";
        let got = fastq_to_fasta(fq).unwrap();
        assert_eq!(got, b">m64204e/1/ccs fwd\nACGT\n>r2\nACGT\n".to_vec());
        assert_eq!(fastq_to_fasta(b"").unwrap(), b"".to_vec());
        assert!(fastq_to_fasta(b">x\nAC\n").is_err());
        assert!(fastq_to_fasta(b"@x\nAC\n+y\nII\n").is_err());
        assert!(fastq_to_fasta(b"@x\nACG\n+\nII\n").is_err());
    }
}
