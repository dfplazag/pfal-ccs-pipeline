//! Galaxy tool `bg_uniq` 0.3 (bgruening/unique). Spec: spec/text-tools/bg_uniq.md.
//!
//! `uniq.py` runs `sort -u [-n] [-f] -t TAB [-kS,E] -o out in` (C locale; the reference run
//! confirms byte collation).
use super::sorted_uniq::{adv_key, sort_unique};
use crate::io::Job;
use crate::text::galaxy;
use anyhow::Result;

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("input")?)?;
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
    use super::super::sorted_uniq::sort_unique;

    #[test]
    fn key_range_includes_tabs() {
        // -k2,3: unique on (c2,c3), first input occurrence kept, sorted by key bytes
        let got = sort_unique(
            b"z\tB\t1\na\tB\t1\nq\tA\t2\n109_x\tA\t1\n",
            Some((2, 3)),
            false,
            false,
        );
        assert_eq!(got, b"109_x\tA\t1\nq\tA\t2\nz\tB\t1\n".to_vec());
        // 109_ before 10_ in C order
        let got = sort_unique(b"10_a\n109_b\n", Some((1, 4)), false, false);
        assert_eq!(got, b"109_b\n10_a\n".to_vec());
    }
}
