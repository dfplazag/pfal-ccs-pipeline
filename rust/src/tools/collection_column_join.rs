//! Galaxy tool `collection_column_join` 0.0.3 (iuc). Spec: spec/text-tools/collection_column_join.md.
//!
//! Replays the generated shell script: per element (collection order) an awk header fragment,
//! `LC_ALL=C sort -t TAB -k IDCOL`, a fold of `LC_ALL=C join -o auto -a 1 -a 2 -1 L -2 IDCOL -t TAB
//! -e FILL`, and `paste -d TAB` of the header files; output = header + table.
use crate::io::Job;
use crate::text::galaxy;
use crate::text::gnu::{gnu_join, join_records, sort_lines, JoinOpts, SortKey, SortOpts};
use crate::text::lines::byte_lines;
use anyhow::{bail, Result};

/// awk `printf(fmt, args...)` for formats whose only conversions are `%s`/`%d`/`%%`
/// (the format is an awk string literal body; escapes are resolved first).
fn awk_printf(fmt_literal: &str, args: &[&[u8]]) -> Vec<u8> {
    let fmt = galaxy::awk_unescape(fmt_literal);
    let mut out = Vec::new();
    let mut ai = 0;
    let mut i = 0;
    while i < fmt.len() {
        if fmt[i] == b'%' && i + 1 < fmt.len() {
            match fmt[i + 1] {
                b'%' => {
                    out.push(b'%');
                    i += 2;
                    continue;
                }
                b's' | b'd' => {
                    if let Some(a) = args.get(ai) {
                        out.extend_from_slice(a);
                    }
                    ai += 1;
                    i += 2;
                    continue;
                }
                _ => {}
            }
        }
        out.push(fmt[i]);
        i += 1;
    }
    out
}

/// awk `split($0, arr, "\t")` field list (an empty record has no fields).
fn awk_split_tab(rec: &[u8]) -> Vec<&[u8]> {
    if rec.is_empty() {
        Vec::new()
    } else {
        rec.split(|&c| c == b'\t').collect()
    }
}

/// The awk header program for one record: fields != idcol, TAB-separated, one printf each.
fn header_fragment(rec: &[u8], idcol: usize, ident: &str, old_col_in_header: bool) -> Vec<u8> {
    let arr = awk_split_tab(rec);
    let mut out = Vec::new();
    let mut ctr = 1;
    for (k, field) in arr.iter().enumerate() {
        let i = k + 1;
        if i != idcol {
            if ctr > 1 {
                out.push(b'\t');
            }
            if old_col_in_header {
                // printf("ID_%s", arr[i])
                out.extend(awk_printf(&format!("{ident}_%s"), &[field]));
            } else {
                out.extend(awk_printf(ident, &[]));
            }
            ctr += 1;
        }
    }
    out
}

/// GNU `paste -d TAB a b` (parallel mode, two files).
pub fn paste2(a: &[u8], b: &[u8]) -> Vec<u8> {
    let files = [a, b];
    let mut pos = [0usize; 2];
    let mut open = [true, true];
    let mut files_open = 2;
    let mut out = Vec::new();
    let delim = b'\t';
    while files_open > 0 {
        let mut somedone = false;
        let mut delims_saved = 0usize;
        for i in 0..2 {
            if files_open == 0 {
                break;
            }
            let mut chars_read = 0usize;
            if open[i] {
                let f = files[i];
                let mut chr = f.get(pos[i]).copied();
                if chr.is_some() && delims_saved > 0 {
                    out.extend(std::iter::repeat_n(delim, delims_saved));
                    delims_saved = 0;
                }
                while let Some(c) = chr {
                    pos[i] += 1;
                    chars_read += 1;
                    if c == b'\n' {
                        break;
                    }
                    out.push(c);
                    chr = f.get(pos[i]).copied();
                }
            }
            if chars_read == 0 {
                if open[i] {
                    open[i] = false;
                    files_open -= 1;
                }
                if i + 1 == 2 {
                    if somedone {
                        out.extend(std::iter::repeat_n(delim, delims_saved));
                        delims_saved = 0;
                        out.push(b'\n');
                    }
                } else {
                    delims_saved += 1;
                }
            } else {
                somedone = true;
                // Except for the last file, the newline becomes the delimiter; the last file's
                // line always ends with a newline (POSIX), present or not.
                if i + 1 != 2 {
                    out.push(delim);
                } else {
                    out.push(b'\n');
                }
            }
        }
    }
    out
}

/// The full tool on (identifier, bytes) elements in collection order.
pub fn column_join(
    elements: &[(String, Vec<u8>)],
    idcol: usize,
    has_header: usize,
    old_col_in_header: bool,
    fill: &str,
) -> Result<Vec<u8>> {
    if elements.is_empty() {
        bail!("collection_column_join: empty input collection (Cheetah: $i undefined) - job fails");
    }
    if idcol == 0 {
        bail!("collection_column_join: sort: field number is zero");
    }
    let sopts = SortOpts::tab_keys(vec![SortKey {
        start: idcol,
        end: None,
    }]);
    let mut header: Vec<u8> = Vec::new();
    let mut acc: Vec<u8> = Vec::new();
    let mut left = idcol;
    for (i, (ident, data)) in elements.iter().enumerate() {
        if ident.contains('"') || ident.contains('\'') {
            bail!("collection_column_join: element identifier {ident:?} contains a quote; the generated awk program would break");
        }
        let recs = byte_lines(data);
        // input_header.tmp
        let input_header: Vec<u8> = if has_header > 0 {
            let mut h = Vec::new();
            for r in recs.iter().take(has_header) {
                h.extend(header_fragment(r, idcol, ident, old_col_in_header));
                h.push(b'\n');
            }
            h
        } else if old_col_in_header {
            // printf("ID_%s", i): column numbers
            match recs.first() {
                None => Vec::new(),
                Some(r) => {
                    let arr = awk_split_tab(r);
                    let mut out = Vec::new();
                    let mut ctr = 1;
                    for k in 1..=arr.len() {
                        if k != idcol {
                            if ctr > 1 {
                                out.push(b'\t');
                            }
                            let num = k.to_string();
                            out.extend(awk_printf(&format!("{ident}_%s"), &[num.as_bytes()]));
                            ctr += 1;
                        }
                    }
                    out
                }
            }
        } else {
            match recs.first() {
                None => Vec::new(),
                Some(r) => header_fragment(r, idcol, ident, false),
            }
        };
        // input_file.tmp
        let body: Vec<&[u8]> = if has_header > 0 {
            recs.iter().skip(has_header).copied().collect()
        } else {
            recs.clone()
        };
        let sorted = sort_lines(&body, &sopts);
        if i == 0 {
            acc = join_records(&sorted);
            header = if has_header > 0 {
                match recs.first() {
                    None => Vec::new(),
                    Some(r) => {
                        let arr = awk_split_tab(r);
                        let fmt = arr
                            .get(idcol - 1)
                            .map(|f| String::from_utf8_lossy(f).into_owned())
                            .unwrap_or_default();
                        // printf $IDCOL: the field is used as the format string
                        awk_printf(&fmt.replace('\\', "\\\\"), &[])
                    }
                }
            } else {
                b"#KEY\n".to_vec()
            };
        } else {
            let acc_lines = byte_lines(&acc);
            let mut o = JoinOpts::from_jointype("-a 1 -a 2", left - 1, idcol - 1);
            o.filler = Some(fill.as_bytes().to_vec());
            let r = gnu_join(&acc_lines, &sorted, &o);
            if r.disorder {
                bail!("collection_column_join: join: input is not in sorted order (exit 1) - job fails");
            }
            acc = r.out;
            left = 1;
        }
        header = paste2(&header, &input_header);
    }
    let mut out = header;
    out.extend_from_slice(&acc);
    Ok(out)
}

pub fn run(job: &Job) -> Result<()> {
    let elements = job.input_list("input_tabular")?;
    let idcol = galaxy::opt(job, "identifier_column")
        .map_or(Ok(1), |_| galaxy::int(job, "identifier_column"))?;
    let has_header =
        galaxy::opt(job, "has_header").map_or(Ok(0), |_| galaxy::int(job, "has_header"))?;
    let old_col_in_header = galaxy::b(job, "old_col_in_header")?;
    // fill_char has no <sanitizer>: Galaxy's default sanitizer applies when rendered.
    let fill = galaxy::sanitize_default(&galaxy::s(job, "fill_char"));
    if idcol < 0 || has_header < 0 {
        bail!("collection_column_join: negative identifier_column / has_header");
    }
    let mut data = Vec::with_capacity(elements.len());
    for e in elements {
        data.push((e.identifier.clone(), galaxy::read(&e.path)?));
    }
    let out = column_join(
        &data,
        idcol as usize,
        has_header as usize,
        old_col_in_header,
        &fill,
    )?;
    galaxy::write(job.output("tabular_output")?, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cj(els: &[(&str, &str)], fill: &str) -> Result<String> {
        let v: Vec<(String, Vec<u8>)> = els
            .iter()
            .map(|(i, d)| (i.to_string(), d.as_bytes().to_vec()))
            .collect();
        column_join(&v, 1, 0, false, fill).map(|b| String::from_utf8(b).unwrap())
    }

    #[test]
    fn fold_outer_join_with_fill() {
        let got = cj(&[("S2", "b\t2\na\t1\n"), ("S1 ", "c\t3\na\t\n")], "0").unwrap();
        // trailing-space identifier kept; empty cell -> filler; keys in byte order
        assert_eq!(got, "#KEY\tS2\tS1 \na\t1\t0\nb\t2\t0\nc\t0\t3\n");
        let got = cj(&[("A", "k\t0.25\n"), ("B", "j\t0.5\n")], "").unwrap();
        assert_eq!(got, "#KEY\tA\tB\nj\t\t0.5\nk\t0.25\t\n");
    }

    #[test]
    fn single_and_empty_elements() {
        assert_eq!(
            cj(&[("X", "b\t1\nB\t2\n")], "0").unwrap(),
            "#KEY\tX\nB\t2\nb\t1\n"
        );
        // an empty element adds an empty header field (paste) and no columns
        assert_eq!(
            cj(&[("X", "a\t1\n"), ("E", "")], "0").unwrap(),
            "#KEY\tX\t\na\t1\n"
        );
        assert!(cj(&[], "0").is_err());
    }

    #[test]
    fn paste_semantics() {
        assert_eq!(paste2(b"#KEY\n", b"A\tA"), b"#KEY\tA\tA\n".to_vec());
        assert_eq!(paste2(b"#KEY\n", b""), b"#KEY\t\n".to_vec());
        assert_eq!(paste2(b"", b"x\n"), b"\tx\n".to_vec());
    }
}
