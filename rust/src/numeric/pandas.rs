//! Minimal pandas 1.2.4 / numpy 1.19 emulation for Galaxy `table_compute` 1.2.4+galaxy1
//! (spec/text-tools/table_compute.md, pandas `tokenizer.c` under spec/galaxy-tools/_requirements).
//!
//! * `read_csv(sep='\t', header=None|0, index_col=0|False, keep_default_na, skip_blank_lines)` with the
//!   C tokenizer state machine, low_memory chunked dtype inference (int64 → uint64 → float64 via
//!   `precise_xstrtod` → bool → object) and numpy chunk concatenation;
//! * reductions over axis 0 (`count`, `mean`, `std`, `var`, `sum`) with block-wise failure handling;
//! * elementwise arithmetic between frames, series and scalars (outer alignment);
//! * `to_csv(sep='\t', float_format='%.Nf', header=False)` through Python's csv writer rules.
use super::npsum::{add_reduce, add_reduce_buffered};
use super::pyexpr::{BinOp, Expr, UnOp};
use super::pyfmt::{py_float_repr, py_percent_f};
use super::pyparse::py_float;
use anyhow::{anyhow, bail, Result};

// ------------------------------------------------------------------------------------------------
// Data model
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    /// NaN / None (missing).
    Null,
    Int(i64),
    UInt(u64),
    Float(f64),
    Bool(bool),
    Str(String),
}

impl Cell {
    pub fn is_na(&self) -> bool {
        matches!(self, Cell::Null) || matches!(self, Cell::Float(f) if f.is_nan())
    }
    fn as_f64(&self) -> Option<f64> {
        match self {
            Cell::Int(i) => Some(*i as f64),
            Cell::UInt(u) => Some(*u as f64),
            Cell::Float(f) => Some(*f),
            Cell::Bool(b) => Some(*b as i64 as f64),
            Cell::Null => Some(f64::NAN),
            Cell::Str(_) => None,
        }
    }
    /// Python `str(obj)` of the object a cell holds (object columns / object index).
    fn py_str(&self) -> String {
        match self {
            Cell::Null => "nan".into(),
            Cell::Int(i) => i.to_string(),
            Cell::UInt(u) => u.to_string(),
            Cell::Float(f) => py_float_repr(*f),
            Cell::Bool(b) => {
                if *b {
                    "True".into()
                } else {
                    "False".into()
                }
            }
            Cell::Str(s) => s.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DType {
    Int64,
    UInt64,
    Float64,
    Bool,
    Object,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Column {
    pub dtype: DType,
    pub cells: Vec<Cell>,
}

impl Column {
    pub fn len(&self) -> usize {
        self.cells.len()
    }
}

#[derive(Debug, Clone, PartialEq, PartialOrd)]
pub enum Label {
    Int(i64),
    Str(String),
}

impl Label {
    fn to_cell(&self) -> Cell {
        match self {
            Label::Int(i) => Cell::Int(*i),
            Label::Str(s) => Cell::Str(s.clone()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Index {
    /// RangeIndex(0..n).
    Range(usize),
    /// Typed values (Int64Index / UInt64Index / Float64Index / object Index).
    Values(Column),
}

impl Index {
    pub fn len(&self) -> usize {
        match self {
            Index::Range(n) => *n,
            Index::Values(c) => c.len(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    pub labels: Vec<Label>,
    pub cols: Vec<Column>,
    pub index: Index,
}

/// A pandas Series: index labels and one value column.
#[derive(Debug, Clone, PartialEq)]
pub struct Series {
    pub index: Vec<Label>,
    pub values: Column,
}

impl Series {
    /// `Series.to_frame()` (the column name is irrelevant: headers are never written here).
    pub fn to_frame(&self) -> Frame {
        let idx = index_from_labels(&self.index);
        Frame {
            labels: vec![Label::Int(0)],
            cols: vec![self.values.clone()],
            index: idx,
        }
    }
}

fn index_from_labels(labels: &[Label]) -> Index {
    let cells: Vec<Cell> = labels.iter().map(|l| l.to_cell()).collect();
    let all_int = labels.iter().all(|l| matches!(l, Label::Int(_)));
    Index::Values(Column {
        dtype: if all_int && !labels.is_empty() {
            DType::Int64
        } else {
            DType::Object
        },
        cells,
    })
}

// ------------------------------------------------------------------------------------------------
// Number parsing (tokenizer.c)
// ------------------------------------------------------------------------------------------------

fn isspace_ascii(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c')
}

/// tokenizer.c's static table `e[] = {1., 1e1, ..., 1e308}`: each entry is the correctly rounded
/// double of the literal, which Rust's correctly rounded parser reproduces.
fn e10(k: usize) -> f64 {
    static TABLE: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| {
        (0..309)
            .map(|i| format!("1e{i}").parse::<f64>().unwrap())
            .collect()
    })[k]
}

/// pandas 1.2.4 `precise_xstrtod(str, &end, '.', 'e', '\0', skip_trailing=1, &error, NULL)`.
/// Returns (value, bytes consumed, error flag).
pub fn precise_xstrtod(s: &[u8]) -> (f64, usize, bool) {
    let mut p = 0usize;
    let at = |i: usize| -> u8 {
        if i < s.len() {
            s[i]
        } else {
            0
        }
    };
    while isspace_ascii(at(p)) {
        p += 1;
    }
    let mut negative = false;
    match at(p) {
        b'-' => {
            negative = true;
            p += 1;
        }
        b'+' => p += 1,
        _ => {}
    }
    let mut number = 0.0f64;
    let mut exponent: i32 = 0;
    let mut num_digits = 0;
    let mut num_decimals = 0;
    let max_digits = 17;
    while at(p).is_ascii_digit() {
        if num_digits < max_digits {
            number = number * 10.0 + (at(p) - b'0') as f64;
            num_digits += 1;
        } else {
            exponent = exponent.wrapping_add(1);
        }
        p += 1;
    }
    if at(p) == b'.' {
        p += 1;
        while num_digits < max_digits && at(p).is_ascii_digit() {
            number = number * 10.0 + (at(p) - b'0') as f64;
            p += 1;
            num_digits += 1;
            num_decimals += 1;
        }
        if num_digits >= max_digits {
            while at(p).is_ascii_digit() {
                p += 1;
            }
        }
        exponent = exponent.wrapping_sub(num_decimals);
    }
    if num_digits == 0 {
        return (0.0, p, true);
    }
    if negative {
        number = -number;
    }
    if at(p) == b'e' || at(p) == b'E' {
        let mut neg_e = false;
        p += 1;
        match at(p) {
            b'-' => {
                neg_e = true;
                p += 1;
            }
            b'+' => p += 1,
            _ => {}
        }
        let mut nd = 0;
        let mut n: i32 = 0;
        while nd < max_digits && at(p).is_ascii_digit() {
            n = n.wrapping_mul(10).wrapping_add((at(p) - b'0') as i32);
            nd += 1;
            p += 1;
        }
        exponent = if neg_e {
            exponent.wrapping_sub(n)
        } else {
            exponent.wrapping_add(n)
        };
        if nd == 0 {
            p -= 1;
        }
    }
    if exponent > 308 {
        return (
            if negative {
                f64::NEG_INFINITY
            } else {
                f64::INFINITY
            },
            p,
            true,
        );
    } else if exponent > 0 {
        number *= e10(exponent as usize);
    } else if exponent < -308 {
        if exponent < -616 {
            number = 0.0;
        } else {
            number /= e10((-308 - exponent) as usize);
            number /= e10(308);
        }
    } else {
        number /= e10((-exponent) as usize);
    }
    let mut error = false;
    if number.is_infinite() {
        error = true;
    }
    while isspace_ascii(at(p)) {
        p += 1;
    }
    (number, p, error)
}

/// `_try_double` acceptance of one word (incl. the inf spellings pandas special-cases).
fn parse_double_word(w: &[u8]) -> Option<f64> {
    let (v, end, err) = precise_xstrtod(w);
    if !err && end > 0 && end == w.len() {
        return Some(v);
    }
    let lw = w.to_ascii_lowercase();
    match lw.as_slice() {
        b"inf" | b"+inf" | b"infinity" | b"+infinity" => Some(f64::INFINITY),
        b"-inf" | b"-infinity" => Some(f64::NEG_INFINITY),
        _ => None,
    }
}

#[derive(Debug, PartialEq)]
enum IntErr {
    Invalid,
    Overflow,
}

/// `str_to_int64` (no thousands separator).
fn str_to_int64(w: &[u8]) -> Result<i64, IntErr> {
    let mut p = 0;
    while p < w.len() && isspace_ascii(w[p]) {
        p += 1;
    }
    let mut neg = false;
    if p < w.len() && w[p] == b'-' {
        neg = true;
        p += 1;
    } else if p < w.len() && w[p] == b'+' {
        p += 1;
    }
    if p >= w.len() || !w[p].is_ascii_digit() {
        return Err(IntErr::Invalid);
    }
    let mut number: i64 = 0;
    while p < w.len() && w[p].is_ascii_digit() {
        let d = (w[p] - b'0') as i64;
        number = if neg {
            number.checked_mul(10).and_then(|n| n.checked_sub(d))
        } else {
            number.checked_mul(10).and_then(|n| n.checked_add(d))
        }
        .ok_or(IntErr::Overflow)?;
        p += 1;
    }
    while p < w.len() && isspace_ascii(w[p]) {
        p += 1;
    }
    if p < w.len() {
        return Err(IntErr::Invalid);
    }
    Ok(number)
}

#[derive(Default)]
struct UintState {
    seen_sint: bool,
    seen_uint: bool,
    seen_null: bool,
}

/// `str_to_uint64`.
fn str_to_uint64(st: &mut UintState, w: &[u8]) -> Result<u64, IntErr> {
    let mut p = 0;
    while p < w.len() && isspace_ascii(w[p]) {
        p += 1;
    }
    if p < w.len() && w[p] == b'-' {
        st.seen_sint = true;
        return Ok(0);
    } else if p < w.len() && w[p] == b'+' {
        p += 1;
    }
    if p >= w.len() || !w[p].is_ascii_digit() {
        return Err(IntErr::Invalid);
    }
    let mut number: u64 = 0;
    while p < w.len() && w[p].is_ascii_digit() {
        let d = (w[p] - b'0') as u64;
        number = number
            .checked_mul(10)
            .and_then(|n| n.checked_add(d))
            .ok_or(IntErr::Overflow)?;
        p += 1;
    }
    while p < w.len() && isspace_ascii(w[p]) {
        p += 1;
    }
    if p < w.len() {
        return Err(IntErr::Invalid);
    }
    if number > i64::MAX as u64 {
        st.seen_uint = true;
    }
    Ok(number)
}

/// pandas 1.2.4 `STR_NA_VALUES`.
pub const STR_NA_VALUES: &[&str] = &[
    "-1.#IND", "1.#QNAN", "1.#IND", "-1.#QNAN", "#N/A N/A", "#N/A", "N/A", "n/a", "NA", "<NA>",
    "#NA", "NULL", "null", "NaN", "-NaN", "nan", "-nan", "",
];

fn is_na_word(w: &[u8], na: bool) -> bool {
    na && STR_NA_VALUES.iter().any(|s| s.as_bytes() == w)
}

fn decode(w: &[u8]) -> Result<String> {
    String::from_utf8(w.to_vec())
        .map_err(|_| anyhow!("UnicodeDecodeError: 'utf-8' codec can't decode the input"))
}

// ------------------------------------------------------------------------------------------------
// Tokenizer (tokenizer.c tokenize_bytes / end_line / parser_handle_eof, sep='\t', quotechar='"')
// ------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum TState {
    StartRecord,
    StartField,
    InField,
    InQuotedField,
    QuoteInQuotedField,
    EatCrnl,
    EatCrnlNop,
    WhitespaceLine,
}

struct Tokenizer {
    lines: Vec<Vec<Vec<u8>>>,
    cur: Vec<Vec<u8>>,
    field: Vec<u8>,
    file_lines: u64,
    header_end: i64,
}

impl Tokenizer {
    fn end_field(&mut self) {
        let mut f = std::mem::take(&mut self.field);
        // words are NUL-terminated C strings
        if let Some(z) = f.iter().position(|&c| c == 0) {
            f.truncate(z);
        }
        self.cur.push(f);
    }
    fn end_line(&mut self) -> Result<()> {
        let fields = self.cur.len() as i64;
        let nlines = self.lines.len() as i64;
        let ex_fields: i64 = if nlines > 0 {
            self.lines[self.lines.len() - 1].len() as i64
        } else {
            -1
        };
        if !(nlines <= self.header_end + 1) && fields > ex_fields {
            bail!(
                "pandas.errors.ParserError: Error tokenizing data. C error: Expected {} fields in line {}, saw {}",
                ex_fields,
                self.file_lines + 1,
                fields
            );
        }
        if nlines >= self.header_end + 1 && fields < ex_fields {
            for _ in fields..ex_fields {
                self.cur.push(Vec::new());
            }
        }
        self.file_lines += 1;
        let line = std::mem::take(&mut self.cur);
        self.lines.push(line);
        Ok(())
    }
}

fn tokenize(data: &[u8], header_end: i64, skip_blank: bool) -> Result<Vec<Vec<Vec<u8>>>> {
    let mut t = Tokenizer {
        lines: Vec::new(),
        cur: Vec::new(),
        field: Vec::new(),
        file_lines: 0,
        header_end,
    };
    let mut i = if data.starts_with(b"\xef\xbb\xbf") {
        3
    } else {
        0
    };
    let mut state = TState::StartRecord;
    let mut line_start = i;
    while i < data.len() {
        let c = data[i];
        match state {
            TState::WhitespaceLine => {
                if c == b'\n' {
                    t.file_lines += 1;
                    state = TState::StartRecord;
                } else if c == b'\r' {
                    t.file_lines += 1;
                    state = TState::EatCrnlNop;
                } else if c == b' ' {
                } else {
                    // backtrack to the beginning of the line and parse it as a record
                    i = line_start;
                    state = TState::StartField;
                    continue;
                }
                i += 1;
            }
            TState::StartRecord => {
                line_start = i;
                if c == b'\n' {
                    if skip_blank {
                        t.file_lines += 1;
                    } else {
                        t.end_line()?;
                    }
                    i += 1;
                } else if c == b'\r' {
                    if skip_blank {
                        t.file_lines += 1;
                        state = TState::EatCrnlNop;
                    } else {
                        state = TState::EatCrnl;
                    }
                    i += 1;
                } else if c == b' ' && skip_blank {
                    state = TState::WhitespaceLine;
                    i += 1;
                } else {
                    state = TState::StartField; // reprocess c
                }
            }
            TState::StartField => {
                match c {
                    b'\n' => {
                        t.end_field();
                        t.end_line()?;
                        state = TState::StartRecord;
                    }
                    b'\r' => {
                        t.end_field();
                        state = TState::EatCrnl;
                    }
                    b'"' => state = TState::InQuotedField,
                    b'\t' => t.end_field(),
                    _ => {
                        t.field.push(c);
                        state = TState::InField;
                    }
                }
                i += 1;
            }
            TState::InField => {
                match c {
                    b'\n' => {
                        t.end_field();
                        t.end_line()?;
                        state = TState::StartRecord;
                    }
                    b'\r' => {
                        t.end_field();
                        state = TState::EatCrnl;
                    }
                    b'\t' => {
                        t.end_field();
                        state = TState::StartField;
                    }
                    _ => t.field.push(c),
                }
                i += 1;
            }
            TState::InQuotedField => {
                if c == b'"' {
                    state = TState::QuoteInQuotedField;
                } else {
                    t.field.push(c);
                }
                i += 1;
            }
            TState::QuoteInQuotedField => {
                match c {
                    b'"' => {
                        t.field.push(c);
                        state = TState::InQuotedField;
                    }
                    b'\t' => {
                        t.end_field();
                        state = TState::StartField;
                    }
                    b'\n' => {
                        t.end_field();
                        t.end_line()?;
                        state = TState::StartRecord;
                    }
                    b'\r' => {
                        t.end_field();
                        state = TState::EatCrnl;
                    }
                    _ => {
                        t.field.push(c);
                        state = TState::InField;
                    }
                }
                i += 1;
            }
            TState::EatCrnl => {
                if c == b'\n' {
                    t.end_line()?;
                    state = TState::StartRecord;
                    i += 1;
                } else if c == b'\t' {
                    t.end_line()?;
                    t.end_field();
                    state = TState::StartField;
                    i += 1;
                } else {
                    t.end_line()?;
                    state = TState::StartRecord; // reprocess c
                }
            }
            TState::EatCrnlNop => {
                state = TState::StartRecord;
                if c == b'\n' || c == b'\t' {
                    i += 1;
                }
            }
        }
    }
    match state {
        TState::StartRecord | TState::WhitespaceLine | TState::EatCrnlNop => {}
        TState::InQuotedField => bail!("pandas.errors.ParserError: Error tokenizing data. C error: EOF inside string starting at row {}", t.file_lines),
        TState::InField | TState::StartField | TState::QuoteInQuotedField => {
            t.end_field();
            t.end_line()?;
        }
        TState::EatCrnl => t.end_line()?,
    }
    Ok(t.lines)
}

// ------------------------------------------------------------------------------------------------
// Column conversion (parsers.pyx _convert_tokens) and chunk concatenation
// ------------------------------------------------------------------------------------------------

fn obj_column(words: &[&[u8]], na: bool) -> Result<Column> {
    let mut cells = Vec::with_capacity(words.len());
    for w in words {
        cells.push(if is_na_word(w, na) {
            Cell::Null
        } else {
            Cell::Str(decode(w)?)
        });
    }
    Ok(Column {
        dtype: DType::Object,
        cells,
    })
}

/// Infer and convert one column of one chunk.
fn convert_tokens(words: &[&[u8]], na: bool) -> Result<Column> {
    // int64
    let mut ints = Vec::with_capacity(words.len());
    let mut na_count = 0usize;
    let mut outcome: Result<(), IntErr> = Ok(());
    for w in words {
        if is_na_word(w, na) {
            na_count += 1;
            ints.push(None);
            continue;
        }
        match str_to_int64(w) {
            Ok(v) => ints.push(Some(v)),
            Err(e) => {
                outcome = Err(e);
                break;
            }
        }
    }
    match outcome {
        Ok(()) => {
            if na_count > 0 {
                // _maybe_upcast: float64 with NaN; the INT64_MIN sentinel also becomes NaN
                let cells = ints
                    .into_iter()
                    .map(|v| match v {
                        Some(x) if x != i64::MIN => Cell::Float(x as f64),
                        _ => Cell::Float(f64::NAN),
                    })
                    .collect();
                return Ok(Column {
                    dtype: DType::Float64,
                    cells,
                });
            }
            return Ok(Column {
                dtype: DType::Int64,
                cells: ints.into_iter().map(|v| Cell::Int(v.unwrap())).collect(),
            });
        }
        Err(IntErr::Overflow) => {
            let mut st = UintState::default();
            let mut uints = Vec::with_capacity(words.len());
            let mut failed = false;
            for w in words {
                if is_na_word(w, na) {
                    st.seen_null = true;
                    uints.push(0);
                    continue;
                }
                match str_to_uint64(&mut st, w) {
                    Ok(v) => uints.push(v),
                    Err(IntErr::Overflow) => return obj_column(words, na),
                    Err(IntErr::Invalid) => {
                        failed = true;
                        break;
                    }
                }
            }
            if !failed {
                if st.seen_uint && (st.seen_sint || st.seen_null) {
                    return obj_column(words, false); // ValueError path: na_filter=0
                }
                if st.seen_sint {
                    return obj_column(words, na); // OverflowError path
                }
                return Ok(Column {
                    dtype: DType::UInt64,
                    cells: uints.into_iter().map(Cell::UInt).collect(),
                });
            }
        }
        Err(IntErr::Invalid) => {}
    }
    // float64
    let mut floats = Vec::with_capacity(words.len());
    let mut ok = true;
    for w in words {
        if is_na_word(w, na) {
            floats.push(Cell::Float(f64::NAN));
            continue;
        }
        match parse_double_word(w) {
            Some(v) => floats.push(Cell::Float(v)),
            None => {
                ok = false;
                break;
            }
        }
    }
    if ok {
        return Ok(Column {
            dtype: DType::Float64,
            cells: floats,
        });
    }
    // bool
    let mut bools = Vec::with_capacity(words.len());
    let mut bool_na = false;
    let mut ok = true;
    for w in words {
        if is_na_word(w, na) {
            bool_na = true;
            bools.push(Cell::Null);
            continue;
        }
        if w.eq_ignore_ascii_case(b"true") {
            bools.push(Cell::Bool(true));
        } else if w.eq_ignore_ascii_case(b"false") {
            bools.push(Cell::Bool(false));
        } else {
            ok = false;
            break;
        }
    }
    if ok {
        return Ok(Column {
            dtype: if bool_na { DType::Object } else { DType::Bool },
            cells: bools,
        });
    }
    obj_column(words, na)
}

/// `np.concatenate` of chunk arrays of possibly different dtypes.
fn concat_chunks(chunks: Vec<Column>) -> Column {
    if chunks.len() == 1 {
        return chunks.into_iter().next().unwrap();
    }
    let has = |d: DType| chunks.iter().any(|c| c.dtype == d);
    let dtype = if has(DType::Object) {
        DType::Object
    } else if has(DType::Float64) || (has(DType::Int64) && has(DType::UInt64)) {
        DType::Float64
    } else if has(DType::UInt64) {
        DType::UInt64
    } else if has(DType::Int64) {
        DType::Int64
    } else {
        DType::Bool
    };
    let mut cells = Vec::new();
    for ch in chunks {
        for c in ch.cells {
            cells.push(match dtype {
                DType::Object => c,
                DType::Float64 => Cell::Float(c.as_f64().unwrap_or(f64::NAN)),
                DType::UInt64 => match c {
                    Cell::Bool(b) => Cell::UInt(b as u64),
                    other => other,
                },
                DType::Int64 => match c {
                    Cell::Bool(b) => Cell::Int(b as i64),
                    other => other,
                },
                DType::Bool => c,
            });
        }
    }
    Column { dtype, cells }
}

/// `TextReader.buffer_lines` for a table width.
fn buffer_lines(table_width: usize) -> usize {
    let heuristic = (1usize << 20) / table_width.max(1);
    let mut b = 1usize;
    while b * 2 < heuristic {
        b *= 2;
    }
    b
}

/// Rebuild an index from a list of Python objects (`data.index = [row.strip() if str ...]`).
fn rebuild_index(col: Column) -> Index {
    let cells: Vec<Cell> = col
        .cells
        .into_iter()
        .map(|c| match c {
            Cell::Str(s) => Cell::Str(super::pytext::py_strip(&s).to_string()),
            other => other,
        })
        .collect();
    let all_int = !cells.is_empty()
        && cells
            .iter()
            .all(|c| matches!(c, Cell::Int(_) | Cell::UInt(_)));
    let all_num = !cells.is_empty()
        && cells.iter().all(|c| {
            matches!(
                c,
                Cell::Int(_) | Cell::UInt(_) | Cell::Float(_) | Cell::Null
            )
        });
    let dtype = if all_int {
        if cells.iter().any(|c| matches!(c, Cell::UInt(_))) {
            DType::UInt64
        } else {
            DType::Int64
        }
    } else if all_num {
        DType::Float64
    } else {
        DType::Object
    };
    let cells = if dtype == DType::Float64 {
        cells
            .into_iter()
            .map(|c| Cell::Float(c.as_f64().unwrap_or(f64::NAN)))
            .collect()
    } else {
        cells
    };
    Index::Values(Column { dtype, cells })
}

/// `pd.read_csv` options used by table_compute.
#[derive(Debug, Clone)]
pub struct ReadOpts {
    /// `header=0` (true) or `header=None` (false).
    pub header: bool,
    /// `index_col=0` (true) or `index_col=False` (false).
    pub index_col: bool,
    pub keep_default_na: bool,
    pub skip_blank_lines: bool,
}

fn mangle_names(names: Vec<String>) -> Vec<String> {
    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut out = Vec::with_capacity(names.len());
    for name in names {
        let mut col = name;
        let mut cur = *counts.get(&col).unwrap_or(&0);
        while cur > 0 {
            counts.insert(col.clone(), cur + 1);
            col = format!("{col}.{cur}");
            cur = *counts.get(&col).unwrap_or(&0);
        }
        counts.insert(col.clone(), cur + 1);
        out.push(col);
    }
    out
}

/// `Utils.readcsv` of table_compute.py: `pd.read_csv(...)` then strip str column names and index values.
pub fn read_csv(data: &[u8], o: &ReadOpts) -> Result<Frame> {
    let header_end: i64 = if o.header { 0 } else { -1 };
    let lines = tokenize(data, header_end, o.skip_blank_lines)?;
    if lines.is_empty() {
        bail!("pandas.errors.EmptyDataError: No columns to parse from file");
    }
    let (names, rows): (Vec<Label>, &[Vec<Vec<u8>>]) = if o.header {
        let hdr = &lines[0];
        if lines.len() > 1 && lines[1].len() > hdr.len() {
            bail!("unsupported: data rows wider than the header (pandas implicit index)");
        }
        let mut raw = Vec::new();
        for (i, w) in hdr.iter().enumerate() {
            let n = decode(w)?;
            raw.push(if n.is_empty() {
                format!("Unnamed: {i}")
            } else {
                n
            });
        }
        (
            mangle_names(raw).into_iter().map(Label::Str).collect(),
            &lines[1..],
        )
    } else {
        (
            (0..lines[0].len() as i64).map(Label::Int).collect(),
            &lines[..],
        )
    };
    let width = names.len();
    let table_width = if !rows.is_empty() {
        rows[0].len()
    } else {
        width
    };
    let nrows = rows.len();
    // convert per chunk (low_memory=True)
    let mut columns: Vec<Column> = Vec::with_capacity(width);
    if nrows == 0 {
        for _ in 0..width {
            columns.push(Column {
                dtype: DType::Object,
                cells: vec![],
            });
        }
    } else {
        let b = buffer_lines(table_width);
        let mut per_col: Vec<Vec<Column>> = vec![Vec::new(); width];
        let mut start = 0;
        while start < nrows {
            let end = (start + b).min(nrows);
            for (j, slot) in per_col.iter_mut().enumerate() {
                let words: Vec<&[u8]> = rows[start..end]
                    .iter()
                    .map(|r| r.get(j).map(|w| w.as_slice()).unwrap_or(b""))
                    .collect();
                slot.push(convert_tokens(&words, o.keep_default_na)?);
            }
            start = end;
        }
        for chunks in per_col {
            columns.push(concat_chunks(chunks));
        }
    }
    let (labels, cols, index) = if o.index_col {
        if width == 0 {
            bail!("index_col=0 on a table without columns");
        }
        let mut cols = columns;
        let idx_col = cols.remove(0);
        let mut labels = names;
        labels.remove(0);
        (labels, cols, rebuild_index(idx_col))
    } else {
        (names, columns, Index::Range(nrows))
    };
    let labels = labels
        .into_iter()
        .map(|l| match l {
            Label::Str(s) => Label::Str(super::pytext::py_strip(&s).to_string()),
            other => other,
        })
        .collect();
    Ok(Frame {
        labels,
        cols,
        index,
    })
}

// ------------------------------------------------------------------------------------------------
// Reductions over axis 0
// ------------------------------------------------------------------------------------------------

/// `DataFrame.count(axis=0)`.
pub fn count(f: &Frame) -> Series {
    let cells = f
        .cols
        .iter()
        .map(|c| Cell::Int(c.cells.iter().filter(|x| !x.is_na()).count() as i64))
        .collect();
    Series {
        index: f.labels.clone(),
        values: Column {
            dtype: DType::Int64,
            cells,
        },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reduction {
    Mean,
    Std,
    Var,
    Sum,
}

/// nanops on one numeric (non-object) column; returns the result cell.
fn reduce_numeric(c: &Column, op: Reduction) -> Cell {
    let n = c.len();
    match op {
        Reduction::Sum => match c.dtype {
            DType::Int64 => Cell::Int(c.cells.iter().fold(0i64, |a, x| {
                a.wrapping_add(if let Cell::Int(v) = x { *v } else { 0 })
            })),
            DType::UInt64 => Cell::UInt(c.cells.iter().fold(0u64, |a, x| {
                a.wrapping_add(if let Cell::UInt(v) = x { *v } else { 0 })
            })),
            DType::Bool => Cell::Int(
                c.cells
                    .iter()
                    .filter(|x| matches!(x, Cell::Bool(true)))
                    .count() as i64,
            ),
            _ => {
                let v: Vec<f64> = c
                    .cells
                    .iter()
                    .map(|x| x.as_f64().filter(|f| !f.is_nan()).unwrap_or(0.0))
                    .collect();
                Cell::Float(add_reduce(&v))
            }
        },
        Reduction::Mean => {
            let v: Vec<f64> = c
                .cells
                .iter()
                .map(|x| x.as_f64().unwrap_or(f64::NAN))
                .collect();
            let (sum, count) = match c.dtype {
                DType::Int64 | DType::UInt64 => (add_reduce_buffered(&v), n as f64),
                DType::Bool => (
                    c.cells
                        .iter()
                        .filter(|x| matches!(x, Cell::Bool(true)))
                        .count() as f64,
                    n as f64,
                ),
                _ => {
                    let cnt = v.iter().filter(|f| !f.is_nan()).count();
                    let filled: Vec<f64> = v
                        .iter()
                        .map(|f| if f.is_nan() { 0.0 } else { *f })
                        .collect();
                    (add_reduce(&filled), cnt as f64)
                }
            };
            Cell::Float(if count > 0.0 { sum / count } else { f64::NAN })
        }
        Reduction::Std | Reduction::Var => {
            let v: Vec<f64> = c
                .cells
                .iter()
                .map(|x| x.as_f64().unwrap_or(f64::NAN))
                .collect();
            let mask: Vec<bool> = v.iter().map(|f| f.is_nan()).collect();
            let vals: Vec<f64> = v
                .iter()
                .map(|f| if f.is_nan() { 0.0 } else { *f })
                .collect();
            let cnt = mask.iter().filter(|m| !**m).count();
            let (count, d) = if cnt <= 1 {
                (f64::NAN, f64::NAN)
            } else {
                (cnt as f64, cnt as f64 - 1.0)
            };
            let s = if c.dtype == DType::Bool {
                add_reduce_buffered(&vals)
            } else {
                add_reduce(&vals)
            };
            let avg = s / count;
            let sqr: Vec<f64> = vals
                .iter()
                .zip(&mask)
                .map(|(x, m)| if *m { 0.0 } else { (avg - x) * (avg - x) })
                .collect();
            let var = add_reduce(&sqr) / d;
            Cell::Float(if op == Reduction::Std {
                var.sqrt()
            } else {
                var
            })
        }
    }
}

/// Outcome of reducing a block of object columns.
enum ObjReduce {
    Values(Vec<Cell>),
    Dropped,
}

fn reduce_object_block(cols: &[&Column], op: Reduction) -> Result<ObjReduce> {
    let has_str = cols
        .iter()
        .any(|c| c.cells.iter().any(|x| matches!(x, Cell::Str(_))));
    match op {
        Reduction::Mean => {
            if has_str {
                return Ok(ObjReduce::Dropped);
            }
        }
        Reduction::Std | Reduction::Var => {
            if has_str {
                // values.sum(dtype=float64) casts every object with float(): ValueError escapes
                for c in cols {
                    for x in &c.cells {
                        if let Cell::Str(s) = x {
                            if py_float(s).is_none() {
                                bail!("ValueError: could not convert string to float: '{s}'");
                            }
                        }
                    }
                }
                return Ok(ObjReduce::Dropped); // then (avg - values) raises TypeError
            }
        }
        Reduction::Sum => {
            // Python + over the objects of each column (NaN filled with 0 first)
            let mut out = Vec::new();
            for c in cols {
                let mut acc: Option<Cell> = None;
                for x in &c.cells {
                    let x = if x.is_na() { Cell::Int(0) } else { x.clone() };
                    acc = Some(match acc {
                        None => x,
                        Some(a) => match (a, x) {
                            (Cell::Str(p), Cell::Str(q)) => Cell::Str(p + &q),
                            (Cell::Str(_), _) | (_, Cell::Str(_)) => return Ok(ObjReduce::Dropped),
                            (p, q) => {
                                let (pf, qf) = (p.as_f64().unwrap(), q.as_f64().unwrap());
                                match (p, q) {
                                    (Cell::Float(_), _) | (_, Cell::Float(_)) => {
                                        Cell::Float(pf + qf)
                                    }
                                    (p, q) => Cell::Int(cell_i64(&p).wrapping_add(cell_i64(&q))),
                                }
                            }
                        },
                    });
                }
                out.push(acc.unwrap_or(Cell::Int(0)));
            }
            return Ok(ObjReduce::Values(out));
        }
    }
    // object block holding only numbers / NaN: computed like floats
    let mut out = Vec::new();
    for c in cols {
        let fc = Column {
            dtype: DType::Float64,
            cells: c
                .cells
                .iter()
                .map(|x| Cell::Float(x.as_f64().unwrap_or(f64::NAN)))
                .collect(),
        };
        out.push(reduce_numeric(&fc, op));
    }
    Ok(ObjReduce::Values(out))
}

fn cell_i64(c: &Cell) -> i64 {
    match c {
        Cell::Int(i) => *i,
        Cell::UInt(u) => *u as i64,
        Cell::Bool(b) => *b as i64,
        _ => 0,
    }
}

/// `DataFrame.<op>(axis=0)` with numeric_only=None (blocks whose reduction raises TypeError are dropped).
pub fn reduce(f: &Frame, op: Reduction) -> Result<Series> {
    let obj_idx: Vec<usize> = (0..f.cols.len())
        .filter(|&j| f.cols[j].dtype == DType::Object)
        .collect();
    let obj_cols: Vec<&Column> = obj_idx.iter().map(|&j| &f.cols[j]).collect();
    let obj_res = if obj_cols.is_empty() {
        ObjReduce::Values(vec![])
    } else {
        reduce_object_block(&obj_cols, op)?
    };
    let mut labels = Vec::new();
    let mut cells = Vec::new();
    let mut k_obj = 0;
    for (j, c) in f.cols.iter().enumerate() {
        if c.dtype == DType::Object {
            if let ObjReduce::Values(v) = &obj_res {
                labels.push(f.labels[j].clone());
                cells.push(v[k_obj].clone());
            }
            k_obj += 1;
        } else {
            labels.push(f.labels[j].clone());
            cells.push(reduce_numeric(c, op));
        }
    }
    // the result row is interleaved to a common dtype
    let any_obj = cells.iter().any(|c| matches!(c, Cell::Str(_)));
    let any_float = cells.iter().any(|c| matches!(c, Cell::Float(_)));
    let any_int = cells.iter().any(|c| matches!(c, Cell::Int(_)));
    let any_uint = cells.iter().any(|c| matches!(c, Cell::UInt(_)));
    let dtype = if any_obj {
        DType::Object
    } else if any_float || (any_int && any_uint) {
        DType::Float64
    } else if any_uint {
        DType::UInt64
    } else if any_int || cells.is_empty() {
        if cells.is_empty() {
            DType::Float64
        } else {
            DType::Int64
        }
    } else {
        DType::Float64
    };
    let cells = if dtype == DType::Float64 {
        cells
            .into_iter()
            .map(|c| Cell::Float(c.as_f64().unwrap_or(f64::NAN)))
            .collect()
    } else {
        cells
    };
    Ok(Series {
        index: labels,
        values: Column { dtype, cells },
    })
}

// ------------------------------------------------------------------------------------------------
// Elementwise arithmetic
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub enum DfVal {
    Frame(Frame),
    Series(Series),
    Scalar(Cell),
}

fn arith_cell(op: BinOp, a: &Cell, b: &Cell) -> Result<Cell> {
    if a.is_na() || b.is_na() {
        return Ok(Cell::Float(f64::NAN));
    }
    match (a, b) {
        (Cell::Str(x), Cell::Str(y)) if op == BinOp::Add => {
            return Ok(Cell::Str(format!("{x}{y}")))
        }
        (Cell::Str(x), Cell::Int(n)) | (Cell::Int(n), Cell::Str(x)) if op == BinOp::Mul => {
            return Ok(Cell::Str(x.repeat((*n).max(0) as usize)))
        }
        (Cell::Str(_), _) | (_, Cell::Str(_)) => {
            bail!("TypeError: unsupported operand type(s) for {op:?} between str and a number")
        }
        _ => {}
    }
    let fa = a.as_f64().unwrap();
    let fb = b.as_f64().unwrap();
    let both_int =
        matches!(a, Cell::Int(_) | Cell::Bool(_)) && matches!(b, Cell::Int(_) | Cell::Bool(_));
    Ok(match op {
        BinOp::Add if both_int => Cell::Int(cell_i64(a).wrapping_add(cell_i64(b))),
        BinOp::Sub if both_int => Cell::Int(cell_i64(a).wrapping_sub(cell_i64(b))),
        BinOp::Mul if both_int => Cell::Int(cell_i64(a).wrapping_mul(cell_i64(b))),
        BinOp::Add => Cell::Float(fa + fb),
        BinOp::Sub => Cell::Float(fa - fb),
        BinOp::Mul => Cell::Float(fa * fb),
        BinOp::Div => Cell::Float(fa / fb),
        _ => bail!("unsupported table operator {op:?}"),
    })
}

/// Result dtype of a numpy binary op between column dtypes (scalar operands as their kind).
fn result_dtype(op: BinOp, a: DType, b: DType, cells: &[Cell]) -> DType {
    use DType::*;
    if a == Object || b == Object {
        return Object;
    }
    if op == BinOp::Div {
        return Float64;
    }
    if cells.iter().any(|c| matches!(c, Cell::Float(_)))
        && (a == Float64 || b == Float64 || a == UInt64 || b == UInt64)
    {
        return Float64;
    }
    match (a, b) {
        (Float64, _) | (_, Float64) => Float64,
        (UInt64, Int64) | (Int64, UInt64) => Float64,
        (UInt64, _) | (_, UInt64) => UInt64,
        (Int64, _) | (_, Int64) => Int64,
        _ => Int64, // bool + bool etc. handled by the caller
    }
}

fn scalar_dtype(c: &Cell) -> DType {
    match c {
        Cell::Int(_) => DType::Int64,
        Cell::UInt(_) => DType::UInt64,
        Cell::Float(_) | Cell::Null => DType::Float64,
        Cell::Bool(_) => DType::Bool,
        Cell::Str(_) => DType::Object,
    }
}

fn col_op(op: BinOp, a: &Column, b: &Column) -> Result<Column> {
    if a.dtype == DType::Bool && b.dtype == DType::Bool && op != BinOp::Div {
        bail!("unsupported: numpy boolean {op:?}");
    }
    let mut cells = Vec::with_capacity(a.len());
    for (x, y) in a.cells.iter().zip(&b.cells) {
        let x = if a.dtype == DType::UInt64 {
            if let Cell::UInt(u) = x {
                Cell::Float(*u as f64)
            } else {
                x.clone()
            }
        } else {
            x.clone()
        };
        let y = if b.dtype == DType::UInt64 {
            if let Cell::UInt(u) = y {
                Cell::Float(*u as f64)
            } else {
                y.clone()
            }
        } else {
            y.clone()
        };
        cells.push(arith_cell(op, &x, &y)?);
    }
    let dtype = result_dtype(op, a.dtype, b.dtype, &cells);
    let cells = match dtype {
        DType::Float64 => cells
            .into_iter()
            .map(|c| Cell::Float(c.as_f64().unwrap_or(f64::NAN)))
            .collect(),
        DType::UInt64 => cells
            .into_iter()
            .map(|c| match c {
                Cell::Int(i) => Cell::UInt(i as u64),
                Cell::Float(f) => Cell::UInt(f as u64),
                o => o,
            })
            .collect(),
        _ => cells,
    };
    Ok(Column { dtype, cells })
}

fn broadcast(c: &Cell, n: usize) -> Column {
    Column {
        dtype: scalar_dtype(c),
        cells: vec![c.clone(); n],
    }
}

fn reindex_col(c: &Column, pos: &[Option<usize>]) -> Column {
    let missing = pos.iter().any(|p| p.is_none());
    let mut cells: Vec<Cell> = pos
        .iter()
        .map(|p| p.map(|i| c.cells[i].clone()).unwrap_or(Cell::Null))
        .collect();
    let dtype = if !missing {
        c.dtype
    } else {
        match c.dtype {
            DType::Int64 | DType::UInt64 | DType::Float64 => {
                cells = cells
                    .into_iter()
                    .map(|x| Cell::Float(x.as_f64().unwrap_or(f64::NAN)))
                    .collect();
                DType::Float64
            }
            _ => DType::Object,
        }
    };
    Column { dtype, cells }
}

fn labels_union(a: &[Label], b: &[Label]) -> Result<Vec<Label>> {
    if a == b {
        return Ok(a.to_vec());
    }
    let mut u: Vec<Label> = a.to_vec();
    for l in b {
        if !u.contains(l) {
            u.push(l.clone());
        }
    }
    let homogeneous = u.iter().all(|l| matches!(l, Label::Int(_)))
        || u.iter().all(|l| matches!(l, Label::Str(_)));
    if !homogeneous {
        bail!("unsupported: aligning tables with mixed-type labels");
    }
    u.sort_by(|x, y| x.partial_cmp(y).unwrap());
    Ok(u)
}

fn frame_frame(op: BinOp, a: &Frame, b: &Frame) -> Result<Frame> {
    let (ia, ib) = match (&a.index, &b.index) {
        (Index::Range(n), Index::Range(m)) => (*n, *m),
        _ => {
            if a.index != b.index {
                bail!("unsupported: aligning tables on non-range indexes");
            }
            (a.index.len(), b.index.len())
        }
    };
    let n = ia.max(ib);
    let rows_a: Vec<Option<usize>> = (0..n)
        .map(|i| if i < ia { Some(i) } else { None })
        .collect();
    let rows_b: Vec<Option<usize>> = (0..n)
        .map(|i| if i < ib { Some(i) } else { None })
        .collect();
    let labels = labels_union(&a.labels, &b.labels)?;
    let mut cols = Vec::new();
    for l in &labels {
        let ca = a.labels.iter().position(|x| x == l);
        let cb = b.labels.iter().position(|x| x == l);
        let empty = Column {
            dtype: DType::Float64,
            cells: vec![Cell::Float(f64::NAN); n],
        };
        let xa = ca
            .map(|j| reindex_col(&a.cols[j], &rows_a))
            .unwrap_or_else(|| empty.clone());
        let xb = cb
            .map(|j| reindex_col(&b.cols[j], &rows_b))
            .unwrap_or(empty);
        cols.push(col_op(op, &xa, &xb)?);
    }
    let index = if ia == ib {
        a.index.clone()
    } else {
        Index::Range(n)
    };
    Ok(Frame {
        labels,
        cols,
        index,
    })
}

fn binop_df(op: BinOp, a: DfVal, b: DfVal) -> Result<DfVal> {
    if !matches!(op, BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div) {
        bail!("unsupported table operator {op:?}");
    }
    Ok(match (a, b) {
        (DfVal::Scalar(x), DfVal::Scalar(y)) => DfVal::Scalar(arith_cell(op, &x, &y)?),
        (DfVal::Frame(f), DfVal::Scalar(s)) => {
            let cols = f
                .cols
                .iter()
                .map(|c| col_op(op, c, &broadcast(&s, c.len())))
                .collect::<Result<_>>()?;
            DfVal::Frame(Frame {
                labels: f.labels.clone(),
                cols,
                index: f.index.clone(),
            })
        }
        (DfVal::Scalar(s), DfVal::Frame(f)) => {
            let cols = f
                .cols
                .iter()
                .map(|c| col_op(op, &broadcast(&s, c.len()), c))
                .collect::<Result<_>>()?;
            DfVal::Frame(Frame {
                labels: f.labels.clone(),
                cols,
                index: f.index.clone(),
            })
        }
        (DfVal::Frame(a), DfVal::Frame(b)) => DfVal::Frame(frame_frame(op, &a, &b)?),
        (DfVal::Frame(f), DfVal::Series(s)) => {
            // align the series index with the frame columns (outer), broadcast row-wise
            let labels = labels_union(&f.labels, &s.index)?;
            let n = f.index.len();
            let mut cols = Vec::new();
            for l in &labels {
                let left = match f.labels.iter().position(|x| x == l) {
                    Some(j) => f.cols[j].clone(),
                    None => Column {
                        dtype: DType::Float64,
                        cells: vec![Cell::Float(f64::NAN); n],
                    },
                };
                let sv = match s.index.iter().position(|x| x == l) {
                    Some(k) => s.values.cells[k].clone(),
                    None => Cell::Float(f64::NAN),
                };
                // the broadcast right operand carries the series dtype
                let right = Column {
                    dtype: if sv.is_na() {
                        DType::Float64
                    } else {
                        s.values.dtype
                    },
                    cells: vec![sv; n],
                };
                cols.push(col_op(op, &left, &right)?);
            }
            DfVal::Frame(Frame {
                labels,
                cols,
                index: f.index.clone(),
            })
        }
        _ => bail!("unsupported operand combination in table expression"),
    })
}

/// Evaluate a table_compute custom expression (`table / table.sum(0)`, `table1 + (table2 * 2)`, ...).
pub fn eval_df(e: &Expr, lookup: &dyn Fn(&str) -> Option<Frame>) -> Result<DfVal> {
    match e {
        Expr::Int(i) => Ok(DfVal::Scalar(Cell::Int(
            i64::try_from(*i).map_err(|_| anyhow!("integer literal out of range"))?,
        ))),
        Expr::Float(f) => Ok(DfVal::Scalar(Cell::Float(*f))),
        Expr::Name(n) => lookup(n)
            .map(DfVal::Frame)
            .ok_or_else(|| anyhow!("NameError: name '{n}' is not defined")),
        Expr::Unary(UnOp::Neg, x) => binop_df(
            BinOp::Mul,
            eval_df(x, lookup)?,
            DfVal::Scalar(Cell::Int(-1)),
        ),
        Expr::Unary(UnOp::Pos, x) => eval_df(x, lookup),
        Expr::Bin(a, op, b) => {
            let x = eval_df(a, lookup)?;
            let y = eval_df(b, lookup)?;
            binop_df(*op, x, y)
        }
        Expr::Call(func, args, kw) => {
            if let Expr::Attr(obj, name) = func.as_ref() {
                let axis = match (args.as_slice(), kw.as_slice()) {
                    ([], []) => 0,
                    ([Expr::Int(a)], []) => *a,
                    ([], [(k, Expr::Int(a))]) if k == "axis" => *a,
                    _ => bail!("unsupported arguments to .{name}()"),
                };
                if axis != 0 {
                    bail!("unsupported: .{name}(axis={axis})");
                }
                let op = match name.as_str() {
                    "sum" => Reduction::Sum,
                    "mean" => Reduction::Mean,
                    "std" => Reduction::Std,
                    "var" => Reduction::Var,
                    "count" => {
                        return match eval_df(obj, lookup)? {
                            DfVal::Frame(f) => Ok(DfVal::Series(count(&f))),
                            _ => bail!("unsupported .count() receiver"),
                        }
                    }
                    other => bail!("unsupported table method .{other}()"),
                };
                return match eval_df(obj, lookup)? {
                    DfVal::Frame(f) => Ok(DfVal::Series(reduce(&f, op)?)),
                    _ => bail!("unsupported .{name}() receiver"),
                };
            }
            bail!("unsupported function call in table expression")
        }
        other => bail!("unsupported table expression node {}", other.class_name()),
    }
}

// ------------------------------------------------------------------------------------------------
// Positional selection (iloc)
// ------------------------------------------------------------------------------------------------

fn resolve_positions(idx: &[i64], n: usize) -> Result<Vec<usize>> {
    idx.iter()
        .map(|&i| {
            let j = if i < 0 { i + n as i64 } else { i };
            if j < 0 || j >= n as i64 {
                bail!("IndexError: positional indexers are out-of-bounds")
            } else {
                Ok(j as usize)
            }
        })
        .collect()
}

/// `data.iloc[rows, cols]` with integer lists.
pub fn iloc(f: &Frame, rows: &[i64], cols: &[i64]) -> Result<Frame> {
    let n = f.index.len();
    let r = resolve_positions(rows, n)?;
    let c = resolve_positions(cols, f.cols.len())?;
    let labels = c.iter().map(|&j| f.labels[j].clone()).collect();
    let new_cols = c
        .iter()
        .map(|&j| Column {
            dtype: f.cols[j].dtype,
            cells: r.iter().map(|&i| f.cols[j].cells[i].clone()).collect(),
        })
        .collect();
    let index = match &f.index {
        Index::Range(_) => {
            if r.iter().enumerate().all(|(k, &i)| k == i) && r.len() == n {
                Index::Range(n)
            } else {
                Index::Values(Column {
                    dtype: DType::Int64,
                    cells: r.iter().map(|&i| Cell::Int(i as i64)).collect(),
                })
            }
        }
        Index::Values(col) => Index::Values(Column {
            dtype: col.dtype,
            cells: r.iter().map(|&i| col.cells[i].clone()).collect(),
        }),
    };
    Ok(Frame {
        labels,
        cols: new_cols,
        index,
    })
}

// ------------------------------------------------------------------------------------------------
// to_csv
// ------------------------------------------------------------------------------------------------

fn format_cell(dtype: DType, c: &Cell, prec: usize) -> String {
    if c.is_na() {
        return String::new();
    }
    match (dtype, c) {
        (DType::Float64, Cell::Float(f)) => py_percent_f(*f, prec),
        (_, other) => other.py_str(),
    }
}

fn csv_row(out: &mut Vec<u8>, fields: &[String], quote_none: bool) -> Result<()> {
    let mut rec = String::new();
    for (k, f) in fields.iter().enumerate() {
        if k > 0 {
            rec.push('\t');
        }
        let special = f.contains(['\t', '"', '\n']);
        if special {
            if quote_none {
                bail!("_csv.Error: need to escape, but no escapechar set");
            }
            rec.push('"');
            rec.push_str(&f.replace('"', "\"\""));
            rec.push('"');
        } else {
            rec.push_str(f);
        }
    }
    if !fields.is_empty() && rec.is_empty() {
        if quote_none {
            bail!("_csv.Error: single empty field record must be quoted");
        }
        rec.push_str("\"\"");
    }
    rec.push('\n');
    out.extend_from_slice(rec.as_bytes());
    Ok(())
}

/// `DataFrame.to_csv(sep='\t', float_format='%.<prec>f', header=False, index=<index>, quoting=...)`.
pub fn to_csv(f: &Frame, index: bool, prec: usize, quote_none: bool) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let n = f.index.len();
    for r in 0..n {
        let mut fields = Vec::with_capacity(f.cols.len() + 1);
        if index {
            fields.push(match &f.index {
                Index::Range(_) => r.to_string(),
                Index::Values(col) => format_cell(col.dtype, &col.cells[r], prec),
            });
        }
        for c in &f.cols {
            fields.push(format_cell(c.dtype, &c.cells[r], prec));
        }
        csv_row(&mut out, &fields, quote_none)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rd(s: &str, header: bool, index_col: bool, na: bool) -> Result<Frame> {
        read_csv(
            s.as_bytes(),
            &ReadOpts {
                header,
                index_col,
                keep_default_na: na,
                skip_blank_lines: true,
            },
        )
    }

    #[test]
    fn xstrtod_truncates_to_17_digits() {
        let (v, end, err) = precise_xstrtod(b"0.10000000000000000555");
        assert!(!err && end == 22);
        assert_eq!(v, 1e15 / 1e16);
        assert_eq!(v, 0.1);
        // 19 integer digits: the last two are dropped (exponent += 2), not rounded
        let (v, _, _) = precise_xstrtod(b"1234567890123456789");
        assert_eq!(v, 12345678901234567.0 * 1e2);
        // 17 significant digits accumulated with f64 arithmetic (not correctly rounded in general)
        let (v, _, _) = precise_xstrtod(b"35.26810578574196597401");
        let mut n = 0.0f64;
        for d in b"3526810578574196" {
            n = n * 10.0 + (d - b'0') as f64;
        }
        n = n * 10.0 + 5.0;
        assert_eq!(v, n / 1e15);
        let (v, _, err) = precise_xstrtod(b" 1.5 ");
        assert!(!err && v == 1.5);
        assert!(precise_xstrtod(b"1e309").2);
        assert!(precise_xstrtod(b".").2);
        let (v, end, _) = precise_xstrtod(b"1e");
        assert_eq!((v, end), (1.0, 1)); // the 'e' is un-consumed
        let (v, _, err) = precise_xstrtod(b"1e-320");
        assert!(!err && v == 1.0 / 1e12 / 1e308);
        assert_eq!(parse_double_word(b"-Infinity"), Some(f64::NEG_INFINITY));
        assert_eq!(parse_double_word(b"nan"), None);
        assert_eq!(parse_double_word(b"1e400"), None);
    }

    #[test]
    fn dtype_inference() {
        let w = |v: &[&str]| v.iter().map(|s| s.as_bytes().to_vec()).collect::<Vec<_>>();
        let conv = |v: &[&str], na: bool| {
            let ws = w(v);
            let refs: Vec<&[u8]> = ws.iter().map(|x| x.as_slice()).collect();
            convert_tokens(&refs, na).unwrap()
        };
        assert_eq!(conv(&["1", " 2 ", "+3"], false).dtype, DType::Int64);
        assert_eq!(conv(&["1", "2.5"], false).dtype, DType::Float64);
        assert_eq!(conv(&["1", ""], false).dtype, DType::Object);
        assert_eq!(conv(&["1", ""], true).dtype, DType::Float64);
        assert_eq!(conv(&["18446744073709551615"], false).dtype, DType::UInt64);
        assert_eq!(conv(&["18446744073709551616"], false).dtype, DType::Object);
        assert_eq!(
            conv(&["-1", "18446744073709551615"], false).dtype,
            DType::Object
        );
        assert_eq!(
            conv(&["1.5", "18446744073709551616"], false).dtype,
            DType::Float64
        );
        assert_eq!(conv(&["tRuE", "FALSE"], false).dtype, DType::Bool);
        assert_eq!(conv(&["true", "NA"], true).dtype, DType::Object);
        assert_eq!(
            conv(&["inf", "-inf", "+Infinity"], false).dtype,
            DType::Float64
        );
        assert_eq!(conv(&["1e309"], false).dtype, DType::Object);
        // uint64 conflict with NA keeps the NA strings (na_filter=0)
        let c = conv(&["18446744073709551615", "NA"], true);
        assert_eq!(c.cells[1], Cell::Str("NA".into()));
    }

    #[test]
    fn tokenizer_rules() {
        // blank and whitespace-only lines skipped; short rows padded; quotes
        let f = rd("a\t1\n\n   \nb\t\"x\ty\"\n", false, false, false).unwrap();
        assert_eq!(f.index.len(), 2);
        assert_eq!(f.cols[1].cells[1], Cell::Str("x\ty".into()));
        let f = rd("a\t1\t2\nb\n", false, false, false).unwrap();
        assert_eq!(f.cols[2].cells[1], Cell::Str("".into()));
        assert!(rd("a\nb\t1\n", false, false, false).is_err()); // more fields than the first line
        assert!(rd("", false, false, false).is_err());
        assert!(rd("\n\n", false, false, false).is_err());
        // CR and CRLF line ends
        let f = rd("a\t1\rb\t2\r\nc\t3", false, true, false).unwrap();
        assert_eq!(f.index.len(), 3);
        assert_eq!(f.cols[0].dtype, DType::Int64);
    }

    #[test]
    fn header_names() {
        let f = rd("#KEY\ts1 \t\ts1\nk\t1\t\t2\n", true, true, true).unwrap();
        assert_eq!(
            f.labels,
            vec![
                Label::Str("s1".into()),
                Label::Str("Unnamed: 2".into()),
                Label::Str("s1".into())
            ]
        );
        let c = count(&f);
        assert_eq!(
            c.values.cells,
            vec![Cell::Int(1), Cell::Int(0), Cell::Int(1)]
        );
    }

    #[test]
    fn std_of_one_control_writes_quoted_empty_field() {
        let f = rd("H2O_1\t40\n", false, true, false).unwrap();
        let s = reduce(&f, Reduction::Std).unwrap();
        assert!(matches!(s.values.cells[0], Cell::Float(v) if v.is_nan()));
        let out = to_csv(&s.to_frame(), false, 20, false).unwrap();
        assert_eq!(out, b"\"\"\n");
        // QUOTE_NONE would refuse that record
        assert!(to_csv(&s.to_frame(), false, 20, true).is_err());
        // and the threshold step then fails (float + str)
        let t1 = rd("40.00000000000000000000\n", false, false, false).unwrap();
        let t2 = rd("\"\"\n", false, false, false).unwrap();
        assert_eq!(t2.cols[0].dtype, DType::Object);
        let e = super::super::pyexpr::parse_expression("table1 + (table2 * 2)").unwrap();
        let tabs = vec![("table1", t1), ("table2", t2)];
        let lk = |n: &str| tabs.iter().find(|(k, _)| *k == n).map(|(_, f)| f.clone());
        assert!(eval_df(&e, &lk).is_err());
    }

    #[test]
    fn mean_sd_threshold_reference() {
        let data = "a\t113\nb\t2\nc\t5\nd\t40\ne\t1\nf\t50\ng\t12\nh\t114\n";
        let f = rd(data, false, true, false).unwrap();
        let m = reduce(&f, Reduction::Mean).unwrap();
        assert_eq!(
            to_csv(&m.to_frame(), false, 20, false).unwrap(),
            b"42.12500000000000000000\n"
        );
    }

    #[test]
    fn pairwise_mean_with_nine_rows() {
        // nine controls: numpy's 8-accumulator pairwise sum (buffered int64->float64 cast)
        let vals = [9007199254740993i64, 1, 1, 1, 1, 1, 1, 1, -9007199254740992];
        let data: String = vals
            .iter()
            .enumerate()
            .map(|(i, v)| format!("s{i}\t{v}\n"))
            .collect();
        let f = rd(&data, false, true, false).unwrap();
        let m = reduce(&f, Reduction::Mean).unwrap();
        let x: Vec<f64> = vals.iter().map(|&v| v as f64).collect();
        let r: Vec<f64> = x[..8].to_vec();
        let pw = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7])) + x[8];
        assert_eq!(m.values.cells[0], Cell::Float((0.0 + pw) / 9.0));
    }

    #[test]
    fn csv_quoting() {
        let mut o = Vec::new();
        csv_row(&mut o, &["a\"b".into(), "c".into()], false).unwrap();
        assert_eq!(o, b"\"a\"\"b\"\tc\n");
        assert!(csv_row(&mut Vec::new(), &["a\"b".into()], true).is_err());
        let mut o = Vec::new();
        csv_row(&mut o, &["".into(), "".into()], true).unwrap();
        assert_eq!(o, b"\t\n");
    }

    #[test]
    fn select_reformats_floats() {
        let f = rd(
            "r1\t100.000\t3.17e-11\t437.\tx\t7\nr2\t98.765\t1e-150\t-1.\ty\t8\n",
            false,
            false,
            false,
        )
        .unwrap();
        let s = iloc(&f, &[0, 1], &[0, 1, 2, 3, 4, 5]).unwrap();
        let out = String::from_utf8(to_csv(&s, false, 6, true).unwrap()).unwrap();
        assert_eq!(out, "r1\t100.000000\t0.000000\t437.000000\tx\t7\nr2\t98.765000\t0.000000\t-1.000000\ty\t8\n");
    }

    #[test]
    fn normalisation() {
        let f = rd("k1\t1\nk2\t2\n", false, true, false).unwrap();
        let e = super::super::pyexpr::parse_expression("table / table.sum(0)").unwrap();
        let lk = |n: &str| if n == "table" { Some(f.clone()) } else { None };
        let r = match eval_df(&e, &lk).unwrap() {
            DfVal::Frame(fr) => fr,
            _ => panic!(),
        };
        assert_eq!(
            String::from_utf8(to_csv(&r, true, 10, true).unwrap()).unwrap(),
            "k1\t0.3333333333\nk2\t0.6666666667\n"
        );
        // numeric row names are re-printed as ints / floats
        let f = rd("007\t1\n1.5\t3\n", false, true, false).unwrap();
        assert_eq!(
            f.index,
            Index::Values(Column {
                dtype: DType::Float64,
                cells: vec![Cell::Float(7.0), Cell::Float(1.5)]
            })
        );
    }
}
