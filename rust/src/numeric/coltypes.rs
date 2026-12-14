//! Galaxy `Tabular.set_meta` column-type inference (galaxy-metadata-and-collections.md §2).
//!
//! Galaxy recomputes `column_types` from the bytes of every tabular dataset after the job that
//! produced it; Filter1 and column_maker read them on their command line.
use super::pyparse::{py_float, py_int};
use super::pytext::{py_strip, universal_lines};

/// Galaxy metadata column type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ColType {
    Int,
    Float,
    List,
    Str,
}

impl ColType {
    pub fn name(self) -> &'static str {
        match self {
            ColType::Int => "int",
            ColType::Float => "float",
            ColType::List => "list",
            ColType::Str => "str",
        }
    }
    /// Generality rank: int < float < list < str.
    fn rank(self) -> u8 {
        match self {
            ColType::Int => 1,
            ColType::Float => 2,
            ColType::List => 3,
            ColType::Str => 4,
        }
    }
}

/// `MAX_DATA_LINES` used by `Tabular.set_meta`.
pub const MAX_DATA_LINES: usize = 100_000;

/// `guess_column_type`: the first of int, float, list, str whose predicate holds; `None` for "".
pub fn guess(field: &str) -> Option<ColType> {
    if !field.contains('_') {
        if py_int(field).is_some() {
            return Some(ColType::Int);
        }
        if py_float(field).is_some() {
            return Some(ColType::Float);
        }
    }
    // is_float's except-branch: "na" (any case, stripped) is a float, also when '_' is absent
    if !field.contains('_') && py_strip(field).to_lowercase() == "na" {
        return Some(ColType::Float);
    }
    if field.contains(',') {
        return Some(ColType::List);
    }
    if !field.is_empty() {
        return Some(ColType::Str);
    }
    None
}

fn overrules(new: Option<ColType>, old: Option<ColType>) -> bool {
    match (new, old) {
        (None, _) => false,
        (Some(n), Some(o)) if n == o => false,
        (Some(_), None) => true,
        (Some(n), Some(o)) => n.rank() > o.rank(),
    }
}

/// Column types of a tabular file's bytes (decoded as UTF-8, invalid bytes replaced).
pub fn column_types(bytes: &[u8]) -> Vec<ColType> {
    let text = String::from_utf8_lossy(bytes);
    column_types_of_text(&text)
}

/// Column types of already-decoded text.
pub fn column_types_of_text(text: &str) -> Vec<ColType> {
    let mut types: Vec<Option<ColType>> = Vec::new();
    let mut first: Vec<Option<ColType>> = Vec::new();
    let mut data_lines = 0usize;
    for (i, line) in universal_lines(text).into_iter().enumerate() {
        if !(line.is_empty() || line.starts_with('#')) {
            data_lines += 1;
            for (k, field) in line.split('\t').enumerate() {
                if k >= types.len() {
                    types.push(None);
                }
                let g = guess(field);
                if overrules(g, types[k]) {
                    types[k] = g;
                }
            }
            if i == 0 {
                first = std::mem::take(&mut types);
                types = vec![None; first.len()];
            }
        }
        if data_lines >= MAX_DATA_LINES {
            break;
        }
    }
    if first.len() > types.len() {
        let extra: Vec<Option<ColType>> = first[types.len()..].to_vec();
        types.extend(extra);
    }
    types
        .iter()
        .enumerate()
        .map(|(k, t)| match t {
            Some(t) => *t,
            None => match first.get(k) {
                Some(Some(f)) => *f,
                _ => ColType::Str,
            },
        })
        .collect()
}

/// `",".join(column_types)` as rendered by `${input.metadata.column_types}`.
pub fn join(types: &[ColType]) -> String {
    types.iter().map(|t| t.name()).collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ColType::*;

    #[test]
    fn guesses() {
        assert_eq!(guess("12"), Some(Int));
        assert_eq!(guess(" -3 "), Some(Int));
        assert_eq!(guess("1.0"), Some(Float));
        assert_eq!(guess("1e3"), Some(Float));
        assert_eq!(guess("inf"), Some(Float));
        assert_eq!(guess("NA"), Some(Float));
        assert_eq!(guess(" na "), Some(Float));
        assert_eq!(guess("1_000"), Some(Str));
        assert_eq!(guess("1,2"), Some(List));
        assert_eq!(guess("abc"), Some(Str));
        assert_eq!(guess(""), None);
        assert_eq!(guess("437."), Some(Float));
    }

    #[test]
    fn first_line_is_fallback() {
        // line 1 more general than the rest: ignored for typing
        assert_eq!(column_types(b"a\t0.5\nb\t1\nc\t2\n"), vec![Str, Int]);
        // one data line: types from it
        assert_eq!(column_types(b"x\t1.5\n"), vec![Str, Float]);
        // column empty in all later lines -> first line's type
        assert_eq!(column_types(b"1\t2\t3\n4\t\n"), vec![Int, Int, Int]);
        // empty everywhere -> str
        assert_eq!(column_types(b"1\t\n2\t\n"), vec![Int, Str]);
        // comment first line is not a fallback header
        assert_eq!(column_types(b"#h\nx\t1\ny\t2.5\n"), vec![Str, Float]);
        assert_eq!(column_types(b""), Vec::<ColType>::new());
        assert_eq!(column_types(b"#only\n\n"), Vec::<ColType>::new());
        // CRLF and lone CR are line ends
        assert_eq!(column_types(b"h\th\r\n1\t2\r3\t4.5\r\n"), vec![Int, Float]);
        // ragged: widest data line decides the count
        assert_eq!(column_types(b"a\nb\t1\t2\nc\n"), vec![Str, Int, Int]);
    }
}
