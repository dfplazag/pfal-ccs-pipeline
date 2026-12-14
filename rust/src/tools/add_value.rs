//! Galaxy tool `addValue` 1.0.1 (devteam/add_value). Spec: spec/text-tools/addValue.md.
//!
//! `fixedValueColumn.pl`: for every input record (bytes, `\n`-terminated except maybe the last),
//! `chop` (drops the last byte, whatever it is), then print `$_\t<value>\n`. With iterate=yes the
//! value is a counter: `"$exp-$i"` (i = 0, 1, ...) for a non-numeric exp, or Perl's magic string
//! increment of a numeric exp (`"007"`, `"008"`, ...).
use crate::io::Job;
use crate::text::galaxy;
use anyhow::Result;

/// Perl `++` on a string matching /^[0-9]+$/ that was only used in string context.
fn perl_incr_digits(s: &mut Vec<u8>) {
    let mut i = s.len();
    loop {
        if i == 0 {
            s.insert(0, b'1');
            return;
        }
        i -= 1;
        if s[i] == b'9' {
            s[i] = b'0';
        } else {
            s[i] += 1;
            return;
        }
    }
}

pub fn add_value(data: &[u8], exp: &str, iterate: &str) -> Vec<u8> {
    // Perl `m/^\d+$/` on a byte string (exp cannot contain a newline after sanitizing).
    let numeric = !exp.is_empty() && exp.bytes().all(|c| c.is_ascii_digit());
    let mut counter_str: Vec<u8> = exp.as_bytes().to_vec();
    let mut counter_num: u64 = 0;
    let mut out = Vec::with_capacity(data.len() + data.len() / 4);
    let mut rest = data;
    while !rest.is_empty() {
        let (rec, next) = match rest.iter().position(|&c| c == b'\n') {
            Some(p) => (&rest[..=p], &rest[p + 1..]),
            None => (rest, &rest[rest.len()..]),
        };
        rest = next;
        out.extend_from_slice(&rec[..rec.len() - 1]); // chop
        out.push(b'\t');
        if iterate == "no" {
            out.extend_from_slice(exp.as_bytes());
        } else if numeric {
            out.extend_from_slice(&counter_str);
            perl_incr_digits(&mut counter_str);
        } else {
            out.extend_from_slice(exp.as_bytes());
            out.push(b'-');
            out.extend_from_slice(counter_num.to_string().as_bytes());
            counter_num += 1;
        }
        out.push(b'\n');
    }
    out
}

pub fn run(job: &Job) -> Result<()> {
    let data = galaxy::read(job.input("input")?)?;
    // exp is a text param without <sanitizer>: Galaxy's default sanitizer applies.
    let exp = galaxy::sanitize_default(&galaxy::s(job, "exp"));
    let iterate = galaxy::s(job, "iterate");
    galaxy::write(job.output("out_file1")?, &add_value(&data, &exp, &iterate))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixed_and_counter() {
        assert_eq!(
            add_value(b"a\tb\n\nc\n", "_", "no"),
            b"a\tb\t_\n\t_\nc\t_\n".to_vec()
        );
        assert_eq!(add_value(b"x\ny\n", "", "yes"), b"x\t-0\ny\t-1\n".to_vec());
        assert_eq!(add_value(b"", "", "yes"), b"".to_vec());
        // chop eats the last real character when the final newline is missing; CR is kept
        assert_eq!(
            add_value(b"ab\r\ncd", "_", "no"),
            b"ab\r\t_\nc\t_\n".to_vec()
        );
        // numeric exp: Perl magic string increment keeps leading zeros
        assert_eq!(
            add_value(b"a\nb\nc\n", "08", "yes"),
            b"a\t08\nb\t09\nc\t10\n".to_vec()
        );
        assert_eq!(add_value(b"a\nb\n", "9", "yes"), b"a\t9\nb\t10\n".to_vec());
    }
}
