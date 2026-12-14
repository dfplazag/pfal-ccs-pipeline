//! Galaxy tool `filter_by_fasta_ids` 2.3 (galaxyp). Spec: spec/text-tools/filter_by_fasta_ids.md.
//!
//! `filter_by_fasta_ids.py`: FASTA records read in Python text mode (`header = line.rstrip()`,
//! sequence parts `line.rstrip()`, blank lines kept as empty parts; the first line must start
//! with `>`); header criteria (id list / regexp search), sequence criteria (length / regexp
//! search), `--dedup` on the joined sequence of kept records; records are re-written with their
//! original wrapping.
use crate::io::Job;
use crate::text::galaxy;
use crate::text::lines::py_text_lines_term;
use crate::text::py::{self, PyRe};
use anyhow::{anyhow, bail, Result};
use std::collections::HashSet;

struct Record {
    header: String,
    parts: Vec<String>,
}

impl Record {
    fn sequence(&self) -> String {
        self.parts.concat()
    }
    fn write(&self, out: &mut String) {
        out.push_str(&self.header);
        out.push('\n');
        for p in &self.parts {
            out.push_str(p);
            out.push('\n');
        }
    }
}

/// `FASTAReader_gen`; Err when a record does not start with `>` (AssertionError).
fn read_fasta(data: &[u8]) -> Result<Vec<Record>> {
    let lines = py_text_lines_term(data)?;
    let mut recs = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        let (l, _) = &lines[i];
        if !l.starts_with('>') {
            bail!(
                "filter_by_fasta_ids: AssertionError: FASTA headers must start with > - job fails"
            );
        }
        let header = py::rstrip(l).to_string();
        let mut parts = Vec::new();
        i += 1;
        // `while line and line[0] != '>'`: a readline() result is never empty before EOF
        while i < lines.len() {
            let (l, term) = &lines[i];
            let first = l.chars().next().or(if *term { Some('\n') } else { None });
            if first == Some('>') {
                break;
            }
            parts.push(py::rstrip(l).to_string());
            i += 1;
        }
        recs.push(Record { header, parts });
    }
    Ok(recs)
}

pub struct Criteria {
    pub id_list: Option<(Vec<String>, PyRe)>,
    pub header_regexp: Option<PyRe>,
    pub min_max_length: Option<(i64, i64)>,
    pub sequence_regexp: Option<PyRe>,
    pub dedup: bool,
}

/// Returns (output, discarded) bytes.
pub fn filter(data: &[u8], c: &Criteria) -> Result<(Vec<u8>, Vec<u8>)> {
    let recs = read_fasta(data)?;
    let mut out = String::new();
    let mut disc = String::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut targets: Option<HashSet<String>> =
        c.id_list.as_ref().map(|(t, _)| t.iter().cloned().collect());
    for r in &recs {
        let mut keep = true;
        if let Some((_, pattern)) = &c.id_list {
            // target_match: search on the upper-cased header, last group, must be a target
            let entry = r.header.to_uppercase();
            let ng = pattern.captures_len() - 1;
            let t = targets.as_mut().unwrap();
            match pattern.search_group(&entry, ng) {
                Some(Some(target)) if t.contains(&target) => {
                    t.remove(&target);
                }
                _ => keep = false,
            }
        } else if let Some(re) = &c.header_regexp {
            if !re.search(&r.header) {
                keep = false;
            }
        }
        if let Some((min, max)) = c.min_max_length {
            let n = r.sequence().chars().count() as i64;
            if !(min <= n && n <= max) {
                keep = false;
            }
        } else if let Some(re) = &c.sequence_regexp {
            if !re.search(&r.sequence()) {
                keep = false;
            }
        }
        if keep {
            if c.dedup {
                let s = r.sequence();
                if used.contains(&s) {
                    continue;
                }
                used.insert(s);
            }
            r.write(&mut out);
        } else {
            r.write(&mut disc);
        }
    }
    Ok((out.into_bytes(), disc.into_bytes()))
}

/// `^.*[(](?![?]:).*[)].*$` (Python `re.match`, `.` excludes newline).
fn has_capture_group(p: &str) -> bool {
    let body = p.strip_suffix('\n').unwrap_or(p);
    if body.contains('\n') {
        return false;
    }
    let b = body.as_bytes();
    (0..b.len())
        .any(|i| b[i] == b'(' && !b[i + 1..].starts_with(b"?:") && b[i + 1..].contains(&b')'))
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("input")?)?;
    let hsel = galaxy::s(job, "header_criteria|header_criteria_select");
    let ssel = galaxy::s(job, "sequence_criteria|sequence_criteria_select");
    let mut c = Criteria {
        id_list: None,
        header_regexp: None,
        min_max_length: None,
        sequence_regexp: None,
        dedup: galaxy::b(job, "dedup")?,
    };
    match hsel.as_str() {
        "id_list" => {
            let ids = galaxy::read(job.input("header_criteria|identifiers")?)?;
            let pattern = if galaxy::s(job, "header_criteria|id_regex|find") == "pattern" {
                // sanitize="False"
                galaxy::s(job, "header_criteria|id_regex|pattern")
            } else {
                ">([^| ]+)".to_string()
            };
            if !has_capture_group(&pattern) {
                bail!("filter_by_fasta_ids: pattern: \"{pattern}\" did not include capture group \"()\" in regex");
            }
            let mut targets = Vec::new();
            for l in crate::text::lines::py_text_lines(&ids)? {
                targets.push(py::strip(&l).to_uppercase());
            }
            c.id_list = Some((targets, PyRe::new(&pattern)?));
        }
        "regexp" => {
            c.header_regexp = Some(PyRe::new(&regexp_param(job, "header_criteria|regexp"))?);
        }
        _ => {}
    }
    match ssel.as_str() {
        "seq_length" => {
            let min = galaxy::int(job, "sequence_criteria|min_length")?;
            let max_s = galaxy::s(job, "sequence_criteria|max_length");
            let max = if max_s.is_empty() || max_s == "None" {
                i64::MAX
            } else {
                py::int(&max_s).ok_or_else(|| anyhow!("max_length: invalid integer {max_s:?}"))?
            };
            c.min_max_length = Some((min, max));
        }
        "regexp" => {
            c.sequence_regexp = Some(PyRe::new(&regexp_param(job, "sequence_criteria|regexp"))?);
        }
        _ => {}
    }
    let out_path = job.output("output")?;
    let disc_path = if galaxy::b(job, "output_discarded")? {
        Some(job.output("discarded")?)
    } else {
        None
    };
    match filter(&data, &c) {
        Ok((out, disc)) => {
            galaxy::write(out_path, &out)?;
            if let Some(p) = disc_path {
                galaxy::write(p, &disc)?;
            }
            Ok(())
        }
        Err(e) => {
            galaxy::write(out_path, b"")?;
            if let Some(p) = disc_path {
                galaxy::write(p, b"")?;
            }
            Err(e)
        }
    }
}

/// The regexp as the script receives it: the `<sanitizer>` keeps `string.printable` except `'`,
/// which it maps to the shell sequence `'"'"'` (so the single-quoted argument holds a literal
/// `'`); any other character becomes `X`.
fn regexp_param(job: &Job, path: &str) -> String {
    galaxy::s(job, path)
        .chars()
        .map(|c| {
            if c == '\'' || galaxy::is_printable(c) {
                c
            } else {
                'X'
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crit() -> Criteria {
        Criteria {
            id_list: None,
            header_regexp: None,
            min_max_length: None,
            sequence_regexp: None,
            dedup: false,
        }
    }

    #[test]
    fn header_regexp_and_wrapping() {
        let mut c = crit();
        c.header_regexp = Some(PyRe::new("K1R").unwrap());
        let (o, d) = filter(b">a_K1R  \nAC \n\nGT\n>b\nTT\n", &c).unwrap();
        assert_eq!(o, b">a_K1R\nAC\n\nGT\n".to_vec());
        assert_eq!(d, b">b\nTT\n".to_vec());
    }

    #[test]
    fn dedup_and_sequence_regexp() {
        let mut c = crit();
        c.dedup = true;
        let (o, _) = filter(b">a\nAC\nGT\n>b\nACGT\n>c\nAAA\n", &c).unwrap();
        assert_eq!(o, b">a\nAC\nGT\n>c\nAAA\n".to_vec());
        let mut c = crit();
        c.sequence_regexp = Some(PyRe::new("X").unwrap());
        let (o, d) = filter(b">a\nMKX\n>b\nMK*\n", &c).unwrap();
        assert_eq!((o, d), (b">a\nMKX\n".to_vec(), b">b\nMK*\n".to_vec()));
        assert!(filter(b"AC\n>a\n", &crit()).is_err());
        assert_eq!(filter(b"", &crit()).unwrap(), (vec![], vec![]));
    }

    #[test]
    fn capture_group_check() {
        assert!(has_capture_group(">([^| ]+)"));
        assert!(!has_capture_group(">(?:x)"));
        assert!(!has_capture_group("abc"));
    }
}
