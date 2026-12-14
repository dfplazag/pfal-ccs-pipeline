//! GNU coreutils `sort` and `join` semantics in the C locale (byte order), ported from
//! coreutils `sort.c` (`begfield`/`limfield`/`keycompare`/`compare`, `numcompare`) and `join.c`
//! (`xfields`, `keycmp`, `join`, `prjoin`, `check_order`) for the option subsets used by the
//! Galaxy wrappers: `-t TAB`, `-k S[,E]`, `-f`, `-n`, `-u`; `join -t TAB -1 -2 -e -o auto -a -v -i
//! --header`.
use std::cmp::Ordering;

pub const TAB: u8 = b'\t';

// ----------------------------------------------------------------------------------------------
// sort
// ----------------------------------------------------------------------------------------------

/// One `-k S[,E]` key (1-based field numbers, no character offsets, no per-key options).
#[derive(Clone, Copy, Debug)]
pub struct SortKey {
    pub start: usize,
    pub end: Option<usize>,
}

/// Global `sort` options (they apply to every key, as the wrappers pass them globally).
#[derive(Clone, Debug, Default)]
pub struct SortOpts {
    /// `-k` keys in order; empty = whole line is the key.
    pub keys: Vec<SortKey>,
    /// `-f`: fold lowercase to uppercase (C locale: ASCII a-z only).
    pub fold: bool,
    /// `-n`: numeric comparison (C locale: `.` decimal point, no thousands separator).
    pub numeric: bool,
    /// `-u`: output only the first of each run of equal keys (no last-resort comparison).
    pub unique: bool,
    /// Field separator (`-t`); always TAB here.
    pub tab: u8,
}

impl SortOpts {
    pub fn tab_keys(keys: Vec<SortKey>) -> SortOpts {
        SortOpts {
            keys,
            tab: TAB,
            ..Default::default()
        }
    }
}

/// `begfield`: start of field `start` (1-based) with separator `tab`; end of line if missing.
fn begfield(line: &[u8], start: usize, tab: u8) -> usize {
    let lim = line.len();
    let mut ptr = 0;
    let mut sword = start - 1;
    while ptr < lim && sword > 0 {
        sword -= 1;
        while ptr < lim && line[ptr] != tab {
            ptr += 1;
        }
        if ptr < lim {
            ptr += 1;
        }
    }
    ptr
}

/// `limfield` for `-k ..,E` (echar = 0): end of field `end`; end of line when `end` is None.
fn limfield(line: &[u8], end: Option<usize>, tab: u8) -> usize {
    let lim = line.len();
    let Some(e) = end else { return lim };
    let mut ptr = 0;
    let mut eword = e; // eword (= E-1) + 1 because echar == 0
    while ptr < lim && eword > 0 {
        eword -= 1;
        while ptr < lim && line[ptr] != tab {
            ptr += 1;
        }
        if ptr < lim && eword > 0 {
            ptr += 1;
        }
    }
    ptr
}

/// The bytes of key `k` in `line` (as `sort` sees them, before translation).
pub fn key_bytes<'a>(line: &'a [u8], k: &SortKey, tab: u8) -> &'a [u8] {
    let b = begfield(line, k.start, tab);
    let l = limfield(line, k.end, tab);
    if l <= b {
        &line[b..b]
    } else {
        &line[b..l]
    }
}

#[inline]
fn c_toupper(c: u8) -> u8 {
    c.to_ascii_uppercase()
}

fn is_digit(c: u8) -> bool {
    c.is_ascii_digit()
}

/// sort's `blanks[]` table in the C locale: isblank() plus newline.
fn sort_blank(c: u8) -> bool {
    c == b' ' || c == b'\t' || c == b'\n'
}

/// gnulib `strnumcmp-in.h` `fraccompare` (decimal point '.'). Strings are NUL-terminated in C;
/// `at` returns 0 past the end.
fn fraccompare(a: &[u8], b: &[u8]) -> i32 {
    let at = |s: &[u8], i: usize| -> u8 { s.get(i).copied().unwrap_or(0) };
    let (mut ia, mut ib) = (0usize, 0usize);
    if at(a, ia) == b'.' && at(b, ib) == b'.' {
        loop {
            ia += 1;
            ib += 1;
            if at(a, ia) != at(b, ib) {
                break;
            }
            if !is_digit(at(a, ia)) {
                return 0;
            }
        }
        let (ca, cb) = (at(a, ia), at(b, ib));
        if is_digit(ca) && is_digit(cb) {
            return ca as i32 - cb as i32;
        }
        if is_digit(ca) {
            while at(a, ia) == b'0' {
                ia += 1;
            }
            return is_digit(at(a, ia)) as i32;
        }
        if is_digit(cb) {
            while at(b, ib) == b'0' {
                ib += 1;
            }
            return -(is_digit(at(b, ib)) as i32);
        }
        return 0;
    }
    if at(a, ia) == b'.' {
        ia += 1;
        while at(a, ia) == b'0' {
            ia += 1;
        }
        return is_digit(at(a, ia)) as i32;
    }
    if at(b, ib) == b'.' {
        ib += 1;
        while at(b, ib) == b'0' {
            ib += 1;
        }
        return -(is_digit(at(b, ib)) as i32);
    }
    0
}

/// gnulib `numcompare` (strnumcmp-in.h) with decimal point '.' and no thousands separator.
fn strnumcmp(a: &[u8], b: &[u8]) -> i32 {
    let at = |s: &[u8], i: usize| -> u8 { s.get(i).copied().unwrap_or(0) };
    let (mut ia, mut ib) = (0usize, 0usize);
    let mut ta = at(a, ia);
    let mut tb = at(b, ib);
    if ta == b'-' {
        loop {
            ia += 1;
            ta = at(a, ia);
            if ta != b'0' {
                break;
            }
        }
        if tb != b'-' {
            if ta == b'.' {
                loop {
                    ia += 1;
                    ta = at(a, ia);
                    if ta != b'0' {
                        break;
                    }
                }
            }
            if is_digit(ta) {
                return -1;
            }
            while tb == b'0' {
                ib += 1;
                tb = at(b, ib);
            }
            if tb == b'.' {
                loop {
                    ib += 1;
                    tb = at(b, ib);
                    if tb != b'0' {
                        break;
                    }
                }
            }
            return -(is_digit(tb) as i32);
        }
        loop {
            ib += 1;
            tb = at(b, ib);
            if tb != b'0' {
                break;
            }
        }
        while ta == tb && is_digit(ta) {
            ia += 1;
            ta = at(a, ia);
            ib += 1;
            tb = at(b, ib);
        }
        if (ta == b'.' && !is_digit(tb)) || (tb == b'.' && !is_digit(ta)) {
            return fraccompare(&b[ib..], &a[ia..]);
        }
        let tmp = tb as i32 - ta as i32;
        let mut log_a = 0;
        while is_digit(ta) {
            log_a += 1;
            ia += 1;
            ta = at(a, ia);
        }
        let mut log_b = 0;
        while is_digit(tb) {
            log_b += 1;
            ib += 1;
            tb = at(b, ib);
        }
        if log_a != log_b {
            return if log_a < log_b { 1 } else { -1 };
        }
        if log_a == 0 {
            return 0;
        }
        tmp
    } else if tb == b'-' {
        loop {
            ib += 1;
            tb = at(b, ib);
            if tb != b'0' {
                break;
            }
        }
        if tb == b'.' {
            loop {
                ib += 1;
                tb = at(b, ib);
                if tb != b'0' {
                    break;
                }
            }
        }
        if is_digit(tb) {
            return 1;
        }
        while ta == b'0' {
            ia += 1;
            ta = at(a, ia);
        }
        if ta == b'.' {
            loop {
                ia += 1;
                ta = at(a, ia);
                if ta != b'0' {
                    break;
                }
            }
        }
        is_digit(ta) as i32
    } else {
        while ta == b'0' {
            ia += 1;
            ta = at(a, ia);
        }
        while tb == b'0' {
            ib += 1;
            tb = at(b, ib);
        }
        while ta == tb && is_digit(ta) {
            ia += 1;
            ta = at(a, ia);
            ib += 1;
            tb = at(b, ib);
        }
        if (ta == b'.' && !is_digit(tb)) || (tb == b'.' && !is_digit(ta)) {
            return fraccompare(&a[ia..], &b[ib..]);
        }
        let tmp = ta as i32 - tb as i32;
        let mut log_a = 0;
        while is_digit(ta) {
            log_a += 1;
            ia += 1;
            ta = at(a, ia);
        }
        let mut log_b = 0;
        while is_digit(tb) {
            log_b += 1;
            ib += 1;
            tb = at(b, ib);
        }
        if log_a != log_b {
            return if log_a < log_b { -1 } else { 1 };
        }
        if log_a == 0 {
            return 0;
        }
        tmp
    }
}

/// sort's `numcompare`: skip leading blanks, then strnumcmp. A NUL byte ends the C string.
fn sort_numcompare(a: &[u8], b: &[u8]) -> i32 {
    let cut = |s: &[u8]| -> Vec<u8> {
        let s = match s.iter().position(|&c| c == 0) {
            Some(p) => &s[..p],
            None => s,
        };
        let skip = s.iter().take_while(|&&c| sort_blank(c)).count();
        s[skip..].to_vec()
    };
    strnumcmp(&cut(a), &cut(b))
}

fn ord_of(d: i32) -> Ordering {
    d.cmp(&0)
}

/// Compare one key's text the way `keycompare` does (translate = fold table, numeric).
fn compare_key_text(a: &[u8], b: &[u8], opts: &SortOpts) -> Ordering {
    if opts.numeric {
        if opts.fold {
            let ta: Vec<u8> = a.iter().map(|&c| c_toupper(c)).collect();
            let tb: Vec<u8> = b.iter().map(|&c| c_toupper(c)).collect();
            return ord_of(sort_numcompare(&ta, &tb));
        }
        return ord_of(sort_numcompare(a, b));
    }
    if a.is_empty() {
        return if b.is_empty() {
            Ordering::Equal
        } else {
            Ordering::Less
        };
    }
    if b.is_empty() {
        return Ordering::Greater;
    }
    if opts.fold {
        for (&x, &y) in a.iter().zip(b.iter()) {
            let d = c_toupper(x).cmp(&c_toupper(y));
            if d != Ordering::Equal {
                return d;
            }
        }
        a.len().cmp(&b.len())
    } else {
        a.cmp(b)
    }
}

/// `keycompare`: compare all keys in order (whole line when there are no `-k` keys).
pub fn key_compare(a: &[u8], b: &[u8], opts: &SortOpts) -> Ordering {
    if opts.keys.is_empty() {
        return compare_key_text(a, b, opts);
    }
    for k in &opts.keys {
        let ka = key_bytes(a, k, opts.tab);
        let kb = key_bytes(b, k, opts.tab);
        let d = compare_key_text(ka, kb, opts);
        if d != Ordering::Equal {
            return d;
        }
    }
    Ordering::Equal
}

/// sort's `compare`: keys, then (unless `-u`) the last-resort whole-line memcmp.
pub fn sort_compare(a: &[u8], b: &[u8], opts: &SortOpts) -> Ordering {
    let d = key_compare(a, b, opts);
    if d != Ordering::Equal || opts.unique {
        return d;
    }
    a.cmp(b)
}

/// GNU `sort` (C locale) of records; with `-u`, the first record (input order) of each run of
/// equal keys is kept (GNU sort's merge is stable when `-u` disables the last-resort comparison).
pub fn sort_lines<'a>(lines: &[&'a [u8]], opts: &SortOpts) -> Vec<&'a [u8]> {
    let mut v: Vec<&[u8]> = lines.to_vec();
    v.sort_by(|a, b| sort_compare(a, b, opts)); // stable
    if opts.unique {
        let mut out: Vec<&[u8]> = Vec::with_capacity(v.len());
        for l in v {
            if out
                .last()
                .is_none_or(|p| key_compare(p, l, opts) != Ordering::Equal)
            {
                out.push(l);
            }
        }
        return out;
    }
    v
}

/// Serialize records the way `sort -o`/`join` write them: every record ends with `\n`.
pub fn join_records(lines: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::with_capacity(lines.iter().map(|l| l.len() + 1).sum());
    for l in lines {
        out.extend_from_slice(l);
        out.push(b'\n');
    }
    out
}

// ----------------------------------------------------------------------------------------------
// join
// ----------------------------------------------------------------------------------------------

/// `join` options (fields are 0-based here; the CLI's `-1 N` is `N-1`).
#[derive(Clone, Debug)]
pub struct JoinOpts {
    pub field1: usize,
    pub field2: usize,
    /// `-e`: printed for empty and missing fields (None = option absent).
    pub filler: Option<Vec<u8>>,
    /// `-a 1` / `-v 1`.
    pub unpaired1: bool,
    /// `-a 2` / `-v 2`.
    pub unpaired2: bool,
    /// False when any `-v` is given.
    pub pairables: bool,
    /// `-i` / `--ignore-case`.
    pub ignore_case: bool,
    /// `--header`.
    pub header: bool,
    /// `-o auto` (otherwise the default format: join field + all other fields).
    pub auto_format: bool,
}

impl JoinOpts {
    /// Options from the wrapper's `jointype` select (`" "`, `-a 1`, `-v 1 -v 2`, ...).
    pub fn from_jointype(jointype: &str, field1: usize, field2: usize) -> JoinOpts {
        let toks: Vec<&str> = jointype.split_whitespace().collect();
        let mut o = JoinOpts {
            field1,
            field2,
            filler: None,
            unpaired1: false,
            unpaired2: false,
            pairables: true,
            ignore_case: false,
            header: false,
            auto_format: true,
        };
        let mut i = 0;
        while i + 1 < toks.len() {
            match (toks[i], toks[i + 1]) {
                ("-a", "1") => o.unpaired1 = true,
                ("-a", "2") => o.unpaired2 = true,
                ("-v", "1") => {
                    o.unpaired1 = true;
                    o.pairables = false
                }
                ("-v", "2") => {
                    o.unpaired2 = true;
                    o.pairables = false
                }
                _ => {}
            }
            i += 2;
        }
        o
    }
}

/// A record split into fields as `join`'s `xfields` does with `-t TAB`: an empty record has
/// **zero** fields; otherwise every TAB separates fields (empty fields are kept).
struct JLine<'a> {
    fields: Vec<&'a [u8]>,
}

impl<'a> JLine<'a> {
    fn new(line: &'a [u8], tab: u8) -> JLine<'a> {
        if line.is_empty() {
            return JLine { fields: Vec::new() };
        }
        JLine {
            fields: line.split(|&c| c == tab).collect(),
        }
    }
}

fn memcasecmp(a: &[u8], b: &[u8]) -> Ordering {
    for (&x, &y) in a.iter().zip(b.iter()) {
        let d = c_toupper(x).cmp(&c_toupper(y));
        if d != Ordering::Equal {
            return d;
        }
    }
    Ordering::Equal
}

fn keycmp(l1: &JLine, l2: &JLine, jf1: usize, jf2: usize, icase: bool) -> Ordering {
    let k1: &[u8] = l1.fields.get(jf1).copied().unwrap_or(b"");
    let k2: &[u8] = l2.fields.get(jf2).copied().unwrap_or(b"");
    if k1.is_empty() {
        return if k2.is_empty() {
            Ordering::Equal
        } else {
            Ordering::Less
        };
    }
    if k2.is_empty() {
        return Ordering::Greater;
    }
    let n = k1.len().min(k2.len());
    let d = if icase {
        memcasecmp(&k1[..n], &k2[..n])
    } else {
        k1[..n].cmp(&k2[..n])
    };
    if d != Ordering::Equal {
        return d;
    }
    k1.len().cmp(&k2.len())
}

/// Result of [`gnu_join`]: the bytes written to stdout and whether join would exit non-zero
/// ("input is not in sorted order").
pub struct JoinResult {
    pub out: Vec<u8>,
    pub disorder: bool,
}

struct Joiner<'a, 'b> {
    lines: [&'b [JLine<'a>]; 2],
    pos: [usize; 2],
    prev: [Option<usize>; 2],
    seen_unpairable: bool,
    disorder: [bool; 2],
    o: &'b JoinOpts,
    auto: [usize; 2],
    out: Vec<u8>,
}

impl<'a, 'b> Joiner<'a, 'b> {
    /// `get_line` + `check_order` (default order checking: only once an unpairable line was seen).
    fn get_line(&mut self, w: usize) -> Option<usize> {
        if self.pos[w] >= self.lines[w].len() {
            return None;
        }
        let idx = self.pos[w];
        self.pos[w] += 1;
        if let Some(p) = self.prev[w] {
            if self.seen_unpairable && !self.disorder[w] {
                let jf = if w == 0 { self.o.field1 } else { self.o.field2 };
                if keycmp(
                    &self.lines[w][p],
                    &self.lines[w][idx],
                    jf,
                    jf,
                    self.o.ignore_case,
                ) == Ordering::Greater
                {
                    self.disorder[w] = true;
                }
            }
        }
        self.prev[w] = Some(idx);
        Some(idx)
    }

    fn prfield(&mut self, n: usize, line: Option<&JLine>) {
        match line.and_then(|l| l.fields.get(n)) {
            Some(f) if !f.is_empty() => self.out.extend_from_slice(f),
            _ => {
                if let Some(e) = &self.o.filler {
                    self.out.extend_from_slice(e);
                }
            }
        }
    }

    fn prfields(&mut self, line: Option<&JLine>, jf: usize, autocount: usize) {
        let nfields = if self.o.auto_format {
            autocount
        } else {
            line.map_or(0, |l| l.fields.len())
        };
        let mut i = 0;
        while i < jf && i < nfields {
            self.out.push(TAB);
            self.prfield(i, line);
            i += 1;
        }
        let mut i = jf + 1;
        while i < nfields {
            self.out.push(TAB);
            self.prfield(i, line);
            i += 1;
        }
    }

    fn prjoin(&mut self, l1: Option<usize>, l2: Option<usize>) {
        let lines = self.lines;
        let line1 = l1.map(|i| &lines[0][i]);
        let line2 = l2.map(|i| &lines[1][i]);
        if line1.is_none() {
            self.prfield(self.o.field2, line2);
        } else {
            self.prfield(self.o.field1, line1);
        }
        let (a1, a2) = (self.auto[0], self.auto[1]);
        self.prfields(line1, self.o.field1, a1);
        self.prfields(line2, self.o.field2, a2);
        self.out.push(b'\n');
    }

    fn cmp(&self, i: usize, j: usize) -> Ordering {
        keycmp(
            &self.lines[0][i],
            &self.lines[1][j],
            self.o.field1,
            self.o.field2,
            self.o.ignore_case,
        )
    }

    fn run(mut self) -> JoinResult {
        let mut seq1: Vec<usize> = Vec::new();
        let mut seq2: Vec<usize> = Vec::new();
        if let Some(i) = self.get_line(0) {
            seq1.push(i);
        }
        if let Some(i) = self.get_line(1) {
            seq2.push(i);
        }
        if self.o.auto_format {
            self.auto[0] = seq1.first().map_or(0, |&i| self.lines[0][i].fields.len());
            self.auto[1] = seq2.first().map_or(0, |&i| self.lines[1][i].fields.len());
        }
        if self.o.header && (!seq1.is_empty() || !seq2.is_empty()) {
            self.prjoin(seq1.first().copied(), seq2.first().copied());
            self.prev = [None, None];
            if !seq1.is_empty() {
                seq1.clear();
                if let Some(i) = self.get_line(0) {
                    seq1.push(i);
                }
            }
            if !seq2.is_empty() {
                seq2.clear();
                if let Some(i) = self.get_line(1) {
                    seq2.push(i);
                }
            }
        }
        while !seq1.is_empty() && !seq2.is_empty() {
            let diff = self.cmp(seq1[0], seq2[0]);
            if diff == Ordering::Less {
                if self.o.unpaired1 {
                    self.prjoin(Some(seq1[0]), None);
                }
                seq1.clear();
                if let Some(i) = self.get_line(0) {
                    seq1.push(i);
                }
                self.seen_unpairable = true;
                continue;
            }
            if diff == Ordering::Greater {
                if self.o.unpaired2 {
                    self.prjoin(None, Some(seq2[0]));
                }
                seq2.clear();
                if let Some(i) = self.get_line(1) {
                    seq2.push(i);
                }
                self.seen_unpairable = true;
                continue;
            }
            // Equal keys: extend both groups.
            let mut eof1 = false;
            loop {
                match self.get_line(0) {
                    None => {
                        eof1 = true;
                        break;
                    }
                    Some(i) => {
                        seq1.push(i);
                        if self.cmp(i, seq2[0]) != Ordering::Equal {
                            break;
                        }
                    }
                }
            }
            let mut eof2 = false;
            loop {
                match self.get_line(1) {
                    None => {
                        eof2 = true;
                        break;
                    }
                    Some(j) => {
                        seq2.push(j);
                        if self.cmp(seq1[0], j) != Ordering::Equal {
                            break;
                        }
                    }
                }
            }
            let m1 = if eof1 { seq1.len() } else { seq1.len() - 1 };
            let m2 = if eof2 { seq2.len() } else { seq2.len() - 1 };
            if self.o.pairables {
                for a in 0..m1 {
                    for b in 0..m2 {
                        self.prjoin(Some(seq1[a]), Some(seq2[b]));
                    }
                }
            }
            if !eof1 {
                let last = *seq1.last().unwrap();
                seq1.clear();
                seq1.push(last);
            } else {
                seq1.clear();
            }
            if !eof2 {
                let last = *seq2.last().unwrap();
                seq2.clear();
                seq2.push(last);
            } else {
                seq2.clear();
            }
        }
        let checktail = !(self.disorder[0] && self.disorder[1]);
        if (self.o.unpaired1 || checktail) && !seq1.is_empty() {
            if self.o.unpaired1 {
                self.prjoin(Some(seq1[0]), None);
            }
            if !seq2.is_empty() {
                self.seen_unpairable = true;
            }
            while let Some(i) = self.get_line(0) {
                if self.o.unpaired1 {
                    self.prjoin(Some(i), None);
                }
                if self.disorder[0] && !self.o.unpaired1 {
                    break;
                }
            }
        }
        if (self.o.unpaired2 || checktail) && !seq2.is_empty() {
            if self.o.unpaired2 {
                self.prjoin(None, Some(seq2[0]));
            }
            if !seq1.is_empty() {
                self.seen_unpairable = true;
            }
            while let Some(j) = self.get_line(1) {
                if self.o.unpaired2 {
                    self.prjoin(None, Some(j));
                }
                if self.disorder[1] && !self.o.unpaired2 {
                    break;
                }
            }
        }
        JoinResult {
            disorder: self.disorder[0] || self.disorder[1],
            out: self.out,
        }
    }
}

/// GNU `join -t TAB` (C locale) of two already-sorted record lists.
pub fn gnu_join(file1: &[&[u8]], file2: &[&[u8]], o: &JoinOpts) -> JoinResult {
    let l1: Vec<JLine> = file1.iter().map(|l| JLine::new(l, TAB)).collect();
    let l2: Vec<JLine> = file2.iter().map(|l| JLine::new(l, TAB)).collect();
    let j = Joiner {
        lines: [&l1, &l2],
        pos: [0, 0],
        prev: [None, None],
        seen_unpairable: false,
        disorder: [false, false],
        o,
        auto: [0, 0],
        out: Vec::new(),
    };
    j.run()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&[u8]], o: &SortOpts) -> Vec<Vec<u8>> {
        sort_lines(v, o).into_iter().map(|x| x.to_vec()).collect()
    }

    #[test]
    fn keys_and_fields() {
        let k = SortKey {
            start: 2,
            end: Some(3),
        };
        assert_eq!(key_bytes(b"a\tb\tc\td", &k, TAB), b"b\tc");
        assert_eq!(key_bytes(b"a\tb", &k, TAB), b"b");
        assert_eq!(key_bytes(b"a", &k, TAB), b"");
        let k1 = SortKey {
            start: 1,
            end: Some(1),
        };
        assert_eq!(key_bytes(b"abc", &k1, TAB), b"abc");
        assert_eq!(key_bytes(b"\tx", &k1, TAB), b"");
        let kn = SortKey {
            start: 1,
            end: None,
        };
        assert_eq!(key_bytes(b"a\tb", &kn, TAB), b"a\tb");
    }

    #[test]
    fn c_locale_order_mixed_case() {
        // C locale: uppercase < '_' < lowercase; ties broken by the whole line (not input order).
        let o = SortOpts::tab_keys(vec![SortKey {
            start: 1,
            end: Some(1),
        }]);
        let got = s(
            &[
                b"ic_1\tz", b"IC_1\tb", b"Ab\t1", b"aa\t2", b"IC_1\ta", b"_x",
            ],
            &o,
        );
        let want: Vec<&[u8]> = vec![
            b"Ab\t1", b"IC_1\ta", b"IC_1\tb", b"_x", b"aa\t2", b"ic_1\tz",
        ];
        assert_eq!(got, want.iter().map(|x| x.to_vec()).collect::<Vec<_>>());
        // -f folds case for the key but the last resort stays raw bytes.
        let mut of = o.clone();
        of.fold = true;
        let got = s(&[b"abc\t2", b"ABC\t1", b"Abd\t0", b"ab_\t9"], &of);
        let want: Vec<&[u8]> = vec![b"ABC\t1", b"abc\t2", b"Abd\t0", b"ab_\t9"];
        assert_eq!(got, want.iter().map(|x| x.to_vec()).collect::<Vec<_>>());
    }

    #[test]
    fn unique_keeps_first_input_occurrence() {
        let mut o = SortOpts::tab_keys(vec![SortKey {
            start: 1,
            end: Some(1),
        }]);
        o.fold = true;
        o.unique = true;
        let got = s(
            &[
                b"read1\tz",
                b"ABC_10\tq",
                b"READ1\ta",
                b"abc_1\tx",
                b"ABC_2",
            ],
            &o,
        );
        let want: Vec<&[u8]> = vec![b"abc_1\tx", b"ABC_10\tq", b"ABC_2", b"read1\tz"];
        assert_eq!(got, want.iter().map(|x| x.to_vec()).collect::<Vec<_>>());
    }

    #[test]
    fn numeric_compare() {
        assert_eq!(sort_numcompare(b"10", b"9"), 1);
        assert!(sort_numcompare(b"-1", b"0.5") < 0);
        assert_eq!(sort_numcompare(b"  007", b"7"), 0);
        assert!(sort_numcompare(b"1.25", b"1.3") < 0);
        assert!(sort_numcompare(b"abc", b"0.0") == 0);
        assert!(sort_numcompare(b"-2", b"-10") > 0);
    }

    fn j(f1: &[&[u8]], f2: &[&[u8]], o: &JoinOpts) -> String {
        String::from_utf8(gnu_join(f1, f2, o).out).unwrap()
    }

    #[test]
    fn join_filler_and_auto() {
        let mut o = JoinOpts::from_jointype(" ", 0, 0);
        o.filler = Some(b"0".to_vec());
        // empty field present in data -> filler; extra fields truncated by -o auto.
        assert_eq!(
            j(&[b"k\t\tx"], &[b"k\ty\textra?"], &o),
            "k\t0\tx\ty\textra?\n"
        );
        assert_eq!(
            j(&[b"k\ta\tb", b"m\tz"], &[b"k\ty", b"m\tw\tq"], &o),
            "k\ta\tb\ty\nm\tz\t0\tw\n"
        );
        // cross product, file1 outer
        assert_eq!(
            j(&[b"k\t1", b"k\t2"], &[b"k\ta", b"k\tb"], &o),
            "k\t1\ta\nk\t1\tb\nk\t2\ta\nk\t2\tb\n"
        );
    }

    #[test]
    fn join_outer_and_v() {
        let mut o = JoinOpts::from_jointype("-a 1 -a 2", 0, 0);
        o.filler = Some(b"NA".to_vec());
        assert_eq!(
            j(&[b"a\t1", b"c\t3"], &[b"b\t2", b"c\t4"], &o),
            "a\t1\tNA\nb\tNA\t2\nc\t3\t4\n"
        );
        // empty file2 -> autocount_2 = 0
        assert_eq!(j(&[b"a\t1"], &[], &o), "a\t1\n");
        let mut v = JoinOpts::from_jointype("-v 1", 0, 1);
        v.filler = Some(b"0".to_vec());
        assert_eq!(j(&[b"a\t1", b"b\t2"], &[b"x\tb\ty"], &v), "a\t1\t0\t0\n");
        // ignore case: key printed with file1 spelling
        let mut i = JoinOpts::from_jointype(" ", 0, 0);
        i.ignore_case = true;
        assert_eq!(j(&[b"AbC\t1"], &[b"abc\t2"], &i), "AbC\t1\t2\n");
        // empty key lines pair with each other and sort first
        let o2 = JoinOpts::from_jointype("-a 1 -a 2", 0, 0);
        assert_eq!(j(&[b"\tx"], &[b"\ty"], &o2), "\tx\ty\n");
    }

    #[test]
    fn join_disorder_detected() {
        let o = JoinOpts::from_jointype("-a 1 -a 2", 0, 0);
        // The line read in the same step that first sets seen_unpairable is not checked (as in
        // join.c, where seen_unpairable is assigned after advance_seq).
        let r = gnu_join(&[b"b", b"a"], &[b"c"], &o);
        assert!(!r.disorder);
        let r = gnu_join(&[b"a", b"c", b"b"], &[b"z"], &o);
        assert!(r.disorder);
        let r = gnu_join(&[b"a", b"b"], &[b"c"], &o);
        assert!(!r.disorder);
    }
}
