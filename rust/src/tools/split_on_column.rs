//! Galaxy tool `tp_split_on_column` 0.6 (bgruening/split_file_on_column).
//! Spec: spec/text-tools/tp_split_on_column.md, galaxy-metadata-and-collections.md §5.
//!
//! `awk -F'\t' '{print >> "tmp_out/"$N".tabular"}'` (or the header-repeating variant), then
//! Galaxy discovery with `__name_and_ext__`: identifier = file name before the last `.`, element
//! order = Python `sorted()` of the file names `<value>.tabular` (byte order).
use crate::io::{self, Job};
use crate::text::galaxy;
use crate::text::lines::byte_lines;
use anyhow::{bail, Result};
use std::collections::HashMap;

/// Galaxy extension of the input (the CLI does not carry it; every input here is `tabular`).
const EXT: &str = "tabular";

/// awk `$n` with FS = TAB (an empty record has NF = 0).
fn awk_field(rec: &[u8], n: usize) -> &[u8] {
    if rec.is_empty() {
        return b"";
    }
    rec.split(|&c| c == b'\t').nth(n - 1).unwrap_or(b"")
}

/// Returns (identifier, bytes) in Galaxy element order.
pub fn split(data: &[u8], column: usize, include_header: bool) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
    let recs = byte_lines(data);
    let mut groups: HashMap<Vec<u8>, Vec<u8>> = HashMap::new();
    let (hdr, body): (Option<&[u8]>, &[&[u8]]) = if include_header && !recs.is_empty() {
        (Some(recs[0]), &recs[1..])
    } else {
        (None, &recs[..])
    };
    for rec in body {
        let v = awk_field(rec, column);
        if v.contains(&b'/') {
            bail!("tp_split_on_column: awk: can't redirect to `tmp_out/{}.{EXT}' (value contains '/') - job fails", String::from_utf8_lossy(v));
        }
        if v.contains(&0) {
            bail!("tp_split_on_column: value contains a NUL byte - job fails");
        }
        let entry = groups.entry(v.to_vec()).or_insert_with(|| {
            let mut e = Vec::new();
            if include_header {
                // `if (!seen[f]++) print hdr>f` : hdr is the first record (empty if none)
                e.extend_from_slice(hdr.unwrap_or(b""));
                e.push(b'\n');
            }
            e
        });
        entry.extend_from_slice(rec);
        entry.push(b'\n');
    }
    let mut names: Vec<(Vec<u8>, Vec<u8>)> = groups
        .into_iter()
        .map(|(v, content)| {
            let mut fname = v.clone();
            fname.push(b'.');
            fname.extend_from_slice(EXT.as_bytes());
            (fname, content)
        })
        .collect();
    names.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Vec::with_capacity(names.len());
    for (fname, content) in names {
        // (?P<name>.*)\.(?P<ext>[^\.]+)? -> name = everything before the last '.'
        let dot = fname.iter().rposition(|&c| c == b'.').unwrap();
        let ident = fname[..dot].to_vec();
        if ident.is_empty() {
            bail!("tp_split_on_column: empty split value gives the file '.{EXT}' with an empty element identifier - job fails");
        }
        out.push((ident, content));
    }
    Ok(out)
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("infile")?)?;
    let column = galaxy::column(job, "column")?;
    let include_header = galaxy::b(job, "include_header")?;
    let parts = split(&data, column, include_header)?;
    let mut elements = Vec::with_capacity(parts.len());
    for (i, (ident, content)) in parts.into_iter().enumerate() {
        let ident = String::from_utf8(ident)
            .map_err(|_| anyhow::anyhow!("tp_split_on_column: split value is not UTF-8"))?;
        let fname = galaxy::element_filename(i, &ident, &format!(".{EXT}"));
        elements.push((ident, fname, content));
    }
    io::write_collection(job.output_coll("split_output")?, &elements)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(v: &[(Vec<u8>, Vec<u8>)]) -> Vec<String> {
        v.iter()
            .map(|(i, _)| String::from_utf8(i.clone()).unwrap())
            .collect()
    }

    #[test]
    fn order_is_sorted_filenames() {
        let data = b"S1\ta\nS1-2\tb\nS1_2\tc\na.b\td\na\te\nS10\tf\nS2\tg\nS1\th";
        let got = split(data, 1, false).unwrap();
        assert_eq!(
            ids(&got),
            vec!["S1-2", "S1", "S10", "S1_2", "S2", "a.b", "a"]
        );
        assert_eq!(got[1].1, b"S1\ta\nS1\th\n".to_vec());
    }

    #[test]
    fn trailing_space_and_errors() {
        let got = split(b"x\tid \nx\tid\n", 2, false).unwrap();
        // "id .tabular" < "id.tabular" because ' ' (0x20) < '.' (0x2e)
        assert_eq!(ids(&got), vec!["id ", "id"]);
    }

    #[test]
    fn errors() {
        assert!(split(b"a/b\t1\n", 1, false).is_err());
        assert!(split(b"x\n", 2, false).is_err()); // empty value
        assert!(split(b"", 1, false).unwrap().is_empty());
    }
}
