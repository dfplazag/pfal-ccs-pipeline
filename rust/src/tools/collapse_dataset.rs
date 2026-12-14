//! Galaxy tool `collapse_dataset` 5.1.0 (nml/collapse_collections).
//! Spec: spec/text-tools/collapse_dataset.md.
//!
//! Replays the Cheetah/awk command for every option combination; the workflows use
//! `one_header=false, add_name=true, place_name=same_multiple`:
//! `awk '{print "<id>\t"$0} END { if (NR == 0 && NF == 0) { print "<id>\t" } }'` per element in
//! collection order (an empty element yields one `<id>\t` line). An empty collection renders
//! `( ) > out`, a bash syntax error (job fails).
use crate::io::Job;
use crate::text::galaxy;
use crate::text::lines::byte_lines;
use anyhow::{bail, Result};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place {
    SameOnce,
    SameMultiple,
    Above,
}

/// awk `print $0` of every record (a final record without `\n` gets one).
fn awk_records(data: &[u8], prefix: &[u8], skip_first: bool, out: &mut Vec<u8>) -> usize {
    let recs = byte_lines(data);
    for (k, r) in recs.iter().enumerate() {
        if skip_first && k == 0 {
            continue;
        }
        out.extend_from_slice(prefix);
        out.extend_from_slice(r);
        out.push(b'\n');
    }
    recs.len()
}

/// `tail -q -n +2`: bytes after the first line (verbatim, no newline added).
fn tail_from_2(data: &[u8]) -> &[u8] {
    match data.iter().position(|&c| c == b'\n') {
        Some(p) => &data[p + 1..],
        None => b"",
    }
}

pub fn collapse(
    elements: &[(String, Vec<u8>)],
    one_header: bool,
    add_name: Option<Place>,
) -> Result<Vec<u8>> {
    if elements.is_empty() {
        bail!("collapse_dataset: empty input list renders `( ) > out` (bash syntax error) - job fails");
    }
    for (id, _) in elements {
        if add_name.is_some() && (id.contains('"') || id.contains('\'')) {
            bail!("collapse_dataset: element identifier {id:?} contains a quote; the generated awk/shell command would break");
        }
    }
    let mut out = Vec::new();
    if one_header {
        let first = byte_lines(&elements[0].1);
        if let Some(l) = first.first() {
            if add_name.is_some() {
                out.extend_from_slice(b"Sample\t");
            }
            out.extend_from_slice(l);
            out.push(b'\n');
        }
    }
    for (id, data) in elements {
        // identifier inside an awk string literal / shell printf format
        let lit = galaxy::awk_unescape(id);
        match add_name {
            Some(Place::SameMultiple) => {
                let mut prefix = lit.clone();
                prefix.push(b'\t');
                if one_header {
                    awk_records(data, &prefix, true, &mut out);
                } else {
                    let nr = awk_records(data, &prefix, false, &mut out);
                    if nr == 0 {
                        out.extend_from_slice(&prefix);
                        out.push(b'\n');
                    }
                }
            }
            Some(Place::SameOnce) => {
                out.extend(galaxy::printf_literal(&lit));
                out.push(b'\t');
                if one_header {
                    out.extend_from_slice(tail_from_2(data));
                } else {
                    let nr = awk_records(data, b"", false, &mut out);
                    if nr == 0 {
                        out.push(b'\n');
                    }
                }
            }
            Some(Place::Above) => {
                out.extend(galaxy::printf_literal(&lit));
                out.push(b'\n');
                if one_header {
                    out.extend_from_slice(tail_from_2(data));
                } else {
                    out.extend_from_slice(data);
                }
            }
            None => {
                if one_header {
                    awk_records(data, b"", true, &mut out);
                } else {
                    out.extend_from_slice(data);
                }
            }
        }
    }
    Ok(out)
}

pub fn run(job: &Job) -> Result<()> {
    let elements = job.input_list("input_list")?;
    let one_header = galaxy::b(job, "one_header")?;
    let add_name = if galaxy::b(job, "filename|add_name")? {
        Some(match galaxy::s(job, "filename|place_name").as_str() {
            "same_once" => Place::SameOnce,
            "same_multiple" => Place::SameMultiple,
            "above" => Place::Above,
            other => bail!("collapse_dataset: unknown place_name {other:?}"),
        })
    } else {
        None
    };
    let mut data = Vec::with_capacity(elements.len());
    for e in elements {
        data.push((e.identifier.clone(), galaxy::read(&e.path)?));
    }
    let out = collapse(&data, one_header, add_name)?;
    galaxy::write(job.output("output")?, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn els(v: &[(&str, &str)]) -> Vec<(String, Vec<u8>)> {
        v.iter()
            .map(|(i, d)| (i.to_string(), d.as_bytes().to_vec()))
            .collect()
    }

    #[test]
    fn same_multiple() {
        let e = els(&[("S1", "a\tb\n#c\n\nd"), ("S2 ", ""), ("S3", "x\r\n")]);
        let got = collapse(&e, false, Some(Place::SameMultiple)).unwrap();
        assert_eq!(
            got,
            b"S1\ta\tb\nS1\t#c\nS1\t\nS1\td\nS2 \t\nS3\tx\r\n".to_vec()
        );
        assert!(collapse(&[], false, Some(Place::SameMultiple)).is_err());
    }

    #[test]
    fn other_modes() {
        let e = els(&[("A", "h\n1\n"), ("B", "h\n2")]);
        assert_eq!(
            collapse(&e, true, Some(Place::SameMultiple)).unwrap(),
            b"Sample\th\nA\t1\nB\t2\n".to_vec()
        );
        assert_eq!(
            collapse(&e, false, Some(Place::Above)).unwrap(),
            b"A\nh\n1\nB\nh\n2".to_vec()
        );
        assert_eq!(collapse(&e, false, None).unwrap(), b"h\n1\nh\n2".to_vec());
        assert_eq!(
            collapse(&e, false, Some(Place::SameOnce)).unwrap(),
            b"A\th\n1\nB\th\n2\n".to_vec()
        );
    }
}
