//! Galaxy tool `tp_sorted_uniq` 9.5+galaxy0 (bgruening/text_processing, `unsorted_uniq.xml`).
//! Spec: spec/text-tools/tp_sorted_uniq.md.
//!
//! `sort -u [-f] [-n] -t TAB [-kS,E] -o out in` in the C locale (byte order; the reference run
//! confirms C collation).
use crate::io::Job;
use crate::text::galaxy;
use crate::text::gnu::{join_records, sort_lines, SortKey, SortOpts};
use crate::text::lines::byte_lines;
use anyhow::{bail, Result};

/// `sort -u` with the wrapper's options; shared with `bg_uniq`.
pub fn sort_unique(data: &[u8], key: Option<(usize, usize)>, fold: bool, numeric: bool) -> Vec<u8> {
    let keys = key
        .map(|(s, e)| {
            vec![SortKey {
                start: s,
                end: Some(e),
            }]
        })
        .unwrap_or_default();
    let mut o = SortOpts::tab_keys(keys);
    o.fold = fold;
    o.numeric = numeric;
    o.unique = true;
    let lines = byte_lines(data);
    join_records(&sort_lines(&lines, &o))
}

/// The optional `-kS,E` of the `adv_opts` conditional.
pub fn adv_key(job: &Job) -> Result<Option<(usize, usize)>> {
    if galaxy::s(job, "adv_opts|adv_opts_selector") != "advanced" {
        return Ok(None);
    }
    let s = galaxy::int(job, "adv_opts|column_start")?;
    let e = galaxy::int(job, "adv_opts|column_end")?;
    if s < 1 || e < 1 {
        bail!("sort: field number is zero / invalid");
    }
    Ok(Some((s as usize, e as usize)))
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("infile")?)?;
    let key = adv_key(job)?;
    let out = sort_unique(
        &data,
        key,
        galaxy::b(job, "ignore_case")?,
        galaxy::b(job, "is_numeric")?,
    );
    galaxy::write(job.output("outfile")?, &out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_unique_first_occurrence() {
        let got = sort_unique(
            b"abd\t1\nABC_2\t1\nabc_1\tx\nABC_1\ty\nABC_10\n",
            Some((1, 1)),
            true,
            false,
        );
        assert_eq!(got, b"abc_1\tx\nABC_10\nABC_2\t1\nabd\t1\n".to_vec());
        assert_eq!(sort_unique(b"", Some((1, 1)), true, false), b"".to_vec());
        // final line without newline gets one
        assert_eq!(sort_unique(b"b\na", None, false, false), b"a\nb\n".to_vec());
    }
}
