//! Galaxy built-in `cat1` 1.0.0. Spec: spec/galaxy-core/cat1.md.
//!
//! `cat '$input1' '${queries_0.input2}' '${queries_1.input2}' ... > out`: raw byte concatenation
//! in the order input1, then the repeat in numeric index order.
use crate::io::Job;
use crate::text::galaxy;
use anyhow::Result;

pub fn run(job: &Job) -> Result<()> {
    let mut out = galaxy::read(job.input("input1")?)?;
    for (_, paths) in galaxy::repeat_inputs(job, "queries", "input2") {
        for p in paths {
            out.extend(galaxy::read(&p)?);
        }
    }
    galaxy::write(job.output("out_file1")?, &out)
}

#[cfg(test)]
mod tests {
    use crate::text::testutil::JobBuilder;

    #[test]
    fn numeric_repeat_order_and_raw_bytes() {
        let mut b = JobBuilder::new(serde_json::json!({})).input("input1", b"one");
        for (k, d) in [(10usize, &b"ten\n"[..]), (2, b"two\n"), (1, b"\n")] {
            b = b.input(&format!("queries_{k}|input2"), d);
        }
        let b = b.output("out_file1");
        super::run(&b.job).unwrap();
        assert_eq!(b.read_output("out_file1"), b"one\ntwo\nten\n".to_vec());
    }
}
