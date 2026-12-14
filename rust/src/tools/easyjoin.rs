//! Galaxy tool `tp_easyjoin_tool` 9.5+galaxy0 (bgruening/text_processing).
//! Spec: spec/text-tools/tp_easyjoin_tool.md.
//!
//! `easyjoin` = `sort [-f] -kN,N -t TAB` of both files (or `sort-header` with `--header`), then
//! `join [--header] [-i] -t TAB -1 c1 -2 c2 -e FILL -o auto <jointype>`, all in the C locale.
use crate::io::Job;
use crate::text::galaxy;
use crate::text::gnu::{gnu_join, sort_lines, JoinOpts, SortKey, SortOpts};
use crate::text::lines::byte_lines;
use anyhow::{bail, Result};

/// `sort` (or `sort-header`, which keeps the first line in place) of one input.
fn sort_input<'a>(lines: &[&'a [u8]], col: usize, fold: bool, header: bool) -> Vec<&'a [u8]> {
    let mut o = SortOpts::tab_keys(vec![SortKey {
        start: col,
        end: Some(col),
    }]);
    o.fold = fold;
    if header && !lines.is_empty() {
        let mut v = vec![lines[0]];
        v.extend(sort_lines(&lines[1..], &o));
        v
    } else {
        sort_lines(lines, &o)
    }
}

/// The whole easyjoin computation: (stdout bytes, join exit status != 0).
pub fn easyjoin(
    in1: &[u8],
    in2: &[u8],
    c1: usize,
    c2: usize,
    jointype: &str,
    filler: &str,
    ignore_case: bool,
    header: bool,
) -> (Vec<u8>, bool) {
    let l1 = byte_lines(in1);
    let l2 = byte_lines(in2);
    let s1 = sort_input(&l1, c1, ignore_case, header);
    let s2 = sort_input(&l2, c2, ignore_case, header);
    let mut o = JoinOpts::from_jointype(jointype, c1 - 1, c2 - 1);
    o.filler = Some(filler.as_bytes().to_vec());
    o.ignore_case = ignore_case;
    o.header = header;
    let r = gnu_join(&s1, &s2, &o);
    (r.out, r.disorder)
}

pub fn run(job: &Job) -> Result<()> {
    let in1 = galaxy::read(job.input("infile1")?)?;
    let in2 = galaxy::read(job.input("infile2")?)?;
    let c1 = galaxy::column(job, "column1")?;
    let c2 = galaxy::column(job, "column2")?;
    let jointype = galaxy::s(job, "jointype");
    let header = galaxy::b(job, "header")?;
    let ignore_case = galaxy::b(job, "ignore_case")?;
    // <sanitizer><valid initial="string.printable"><remove value="'"/></valid></sanitizer>
    let filler = match galaxy::opt(job, "empty_string_filler") {
        None => "0".to_string(),
        Some(v) => galaxy::sanitize_printable_no_quote(&galaxy::render(v), "X"),
    };
    let (out, failed) = easyjoin(&in1, &in2, c1, c2, &jointype, &filler, ignore_case, header);
    galaxy::write(job.output("output")?, &out)?;
    if failed {
        bail!("tp_easyjoin_tool: join: input is not in sorted order (exit 1)");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ej(a: &str, b: &str, c1: usize, c2: usize, jt: &str, fill: &str, ic: bool) -> String {
        String::from_utf8(easyjoin(a.as_bytes(), b.as_bytes(), c1, c2, jt, fill, ic, false).0)
            .unwrap()
    }

    #[test]
    fn inner_join_with_ties_in_whole_line_order() {
        // duplicates on both sides: cross product; ties ordered by whole line bytes, not input order
        let a = "k\tz\nk\ta\nb\t1\n";
        let b = "k\t2\nk\t1\n";
        assert_eq!(
            ej(a, b, 1, 1, " ", "0", false),
            "k\ta\t1\nk\ta\t2\nk\tz\t1\nk\tz\t2\n"
        );
    }

    #[test]
    fn mixed_case_keys_c_locale() {
        // C locale: "IT01" < "ic"; with -i, keys fold and file1 spelling is printed
        let a = "ic\t1\nIT01\t2\n";
        let b = "IC\tx\nit01\ty\n";
        assert_eq!(ej(a, b, 1, 1, " ", "0", false), "");
        assert_eq!(ej(a, b, 1, 1, " ", "0", true), "ic\t1\tx\nIT01\t2\ty\n");
    }

    #[test]
    fn outer_join_empty_and_crlf() {
        assert_eq!(ej("a\t1\n", "", 1, 1, "-a 1 -a 2", "NA", false), "a\t1\n");
        assert_eq!(ej("", "", 1, 1, " ", "0", false), "");
        // CR is part of the last field; empty fields become the filler
        assert_eq!(ej("a\t\r\n", "a\tb\n", 1, 1, " ", "0", false), "a\t\r\tb\n");
        assert_eq!(
            ej("a\t\tc\n", "a\t\n", 1, 1, " ", "0", false),
            "a\t0\tc\t0\n"
        );
        // -v 1 pads the missing file2 columns with the filler (autocount_2 - 1 of them)
        assert_eq!(
            ej("x\t1\n", "q\tz\tw\n", 1, 2, "-v 1", "0", false),
            "x\t1\t0\t0\n"
        );
    }
}
