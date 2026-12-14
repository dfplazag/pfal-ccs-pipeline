//! A small Python 3 expression engine: tokenizer, parser (full expression grammar, so that Galaxy's
//! AST whitelists can be applied exactly) and an evaluator for the value types the Galaxy text tools
//! see (int, float, bool, str, list, tuple, None).
//!
//! Evaluation errors distinguish Python exceptions (which the tools catch or report) from constructs
//! this engine does not implement (`Unsupported`), which callers turn into a hard failure instead of
//! guessing.
use super::pyfmt::{format_float_positional, py_float_repr};
use super::pyparse::{py_float, py_int, PyInt};
use std::cmp::Ordering;

// ------------------------------------------------------------------------------------------------
// AST
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UnOp {
    Not,
    Neg,
    Pos,
    Invert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BinOp {
    Add,
    Sub,
    Mul,
    Div,
    FloorDiv,
    Mod,
    Pow,
    MatMul,
    LShift,
    RShift,
    BitAnd,
    BitOr,
    BitXor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Eq,
    NotEq,
    Lt,
    LtE,
    Gt,
    GtE,
    In,
    NotIn,
    Is,
    IsNot,
}

/// Constants that parse (Python `Constant` nodes) but that this engine cannot evaluate.
#[derive(Debug, Clone, PartialEq)]
pub enum OddConst {
    Complex,
    Bytes,
    Ellipsis,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Int(i128),
    /// Integer literal beyond i128 (decimal digits).
    BigInt(String),
    Float(f64),
    Str(String),
    Bool(bool),
    NoneLit,
    Odd(OddConst),
    Name(String),
    List(Vec<Expr>),
    Tuple(Vec<Expr>),
    Unary(UnOp, Box<Expr>),
    Bin(Box<Expr>, BinOp, Box<Expr>),
    /// `and` (true) / `or` (false) with two or more operands.
    BoolOp(bool, Vec<Expr>),
    Compare(Box<Expr>, Vec<(CmpOp, Expr)>),
    Call(Box<Expr>, Vec<Expr>, Vec<(String, Expr)>),
    Attr(Box<Expr>, String),
    Subscript(Box<Expr>, Box<Expr>),
    Slice(Option<Box<Expr>>, Option<Box<Expr>>, Option<Box<Expr>>),
    IfExp(Box<Expr>, Box<Expr>, Box<Expr>),
    /// Node kinds outside the supported value model; the string is the Python AST class name
    /// (Lambda, Dict, Set, ListComp, Starred, JoinedStr, NamedExpr, ...).
    Other(&'static str),
}

impl Expr {
    /// Python `ast` class name of this node.
    pub fn class_name(&self) -> &'static str {
        match self {
            Expr::Int(_)
            | Expr::BigInt(_)
            | Expr::Float(_)
            | Expr::Str(_)
            | Expr::Bool(_)
            | Expr::NoneLit
            | Expr::Odd(_) => "Constant",
            Expr::Name(_) => "Name",
            Expr::List(_) => "List",
            Expr::Tuple(_) => "Tuple",
            Expr::Unary(..) => "UnaryOp",
            Expr::Bin(..) => "BinOp",
            Expr::BoolOp(..) => "BoolOp",
            Expr::Compare(..) => "Compare",
            Expr::Call(..) => "Call",
            Expr::Attr(..) => "Attribute",
            Expr::Subscript(..) => "Subscript",
            Expr::Slice(..) => "Slice",
            Expr::IfExp(..) => "IfExp",
            Expr::Other(n) => n,
        }
    }

    /// Visit this node and all descendants (pre-order), like `ast.walk` over expression nodes.
    pub fn walk<'a>(&'a self, f: &mut dyn FnMut(&'a Expr)) {
        f(self);
        match self {
            Expr::List(v) | Expr::Tuple(v) | Expr::BoolOp(_, v) => v.iter().for_each(|e| e.walk(f)),
            Expr::Unary(_, e) | Expr::Attr(e, _) => e.walk(f),
            Expr::Bin(a, _, b) | Expr::Subscript(a, b) => {
                a.walk(f);
                b.walk(f);
            }
            Expr::Compare(a, rest) => {
                a.walk(f);
                rest.iter().for_each(|(_, e)| e.walk(f));
            }
            Expr::Call(func, args, kw) => {
                func.walk(f);
                args.iter().for_each(|e| e.walk(f));
                kw.iter().for_each(|(_, e)| e.walk(f));
            }
            Expr::Slice(a, b, c) => [a, b, c].into_iter().flatten().for_each(|e| e.walk(f)),
            Expr::IfExp(a, b, c) => {
                a.walk(f);
                b.walk(f);
                c.walk(f);
            }
            _ => {}
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Tokenizer
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Name(String),
    Int(i128),
    BigInt(String),
    Float(f64),
    Imag,
    Str(String),
    Bytes,
    FStr,
    Op(&'static str),
    Newline,
    End,
}

const OPS: &[&str] = &[
    "**=", "//=", ">>=", "<<=", "...", "!=", "==", "<=", ">=", "**", "//", "<<", ">>", "->", ":=",
    "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "@=", "+", "-", "*", "/", "%", "@", "&", "|",
    "^", "~", "<", ">", "(", ")", "[", "]", "{", "}", ",", ":", ".", ";", "=",
];

pub type ParseError = String;

fn lex_number(b: &[u8], mut i: usize) -> Result<(Tok, usize), ParseError> {
    let start = i;
    let is_digit_us = |c: u8, radix: u32| c == b'_' || (c as char).is_digit(radix);
    // underscore rule: single underscores between digits
    let check_us =
        |s: &str| -> bool { !s.starts_with('_') && !s.ends_with('_') && !s.contains("__") };
    if b[i] == b'0'
        && i + 1 < b.len()
        && matches!(b[i + 1], b'x' | b'X' | b'o' | b'O' | b'b' | b'B')
    {
        let radix = match b[i + 1] {
            b'x' | b'X' => 16,
            b'o' | b'O' => 8,
            _ => 2,
        };
        i += 2;
        let ds = i;
        while i < b.len() && is_digit_us(b[i], radix) {
            i += 1;
        }
        let s = std::str::from_utf8(&b[ds..i]).unwrap();
        // "0x_1" is valid (underscore directly after the prefix)
        let s2 = s.strip_prefix('_').unwrap_or(s);
        if s2.is_empty() || !check_us(s2) {
            return Err("invalid number literal".into());
        }
        let clean: String = s2.chars().filter(|c| *c != '_').collect();
        return Ok((
            match i128::from_str_radix(&clean, radix) {
                Ok(v) => Tok::Int(v),
                Err(_) => Tok::BigInt(clean),
            },
            i,
        ));
    }
    let mut is_float = false;
    while i < b.len() && is_digit_us(b[i], 10) {
        i += 1;
    }
    let int_part = std::str::from_utf8(&b[start..i]).unwrap().to_string();
    if !int_part.is_empty() && !check_us(&int_part) {
        return Err("invalid decimal literal".into());
    }
    let mut frac = String::new();
    if i < b.len() && b[i] == b'.' {
        is_float = true;
        i += 1;
        let fs = i;
        while i < b.len() && is_digit_us(b[i], 10) {
            i += 1;
        }
        frac = std::str::from_utf8(&b[fs..i]).unwrap().to_string();
        if !frac.is_empty() && !check_us(&frac) {
            return Err("invalid decimal literal".into());
        }
    }
    let mut exp = String::new();
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        if j < b.len() && b[j].is_ascii_digit() {
            let es = j;
            while j < b.len() && is_digit_us(b[j], 10) {
                j += 1;
            }
            let digits = std::str::from_utf8(&b[es..j]).unwrap();
            if !check_us(digits) {
                return Err("invalid decimal literal".into());
            }
            exp = std::str::from_utf8(&b[i..j]).unwrap().to_string();
            is_float = true;
            i = j;
        } else {
            return Err("invalid decimal literal".into());
        }
    }
    if i < b.len() && (b[i] == b'j' || b[i] == b'J') {
        return Ok((Tok::Imag, i + 1));
    }
    if is_float {
        let s: String = format!(
            "{}.{}{}",
            if int_part.is_empty() { "0" } else { &int_part },
            frac,
            exp
        )
        .chars()
        .filter(|c| *c != '_')
        .collect();
        let v: f64 = s.parse().map_err(|_| "invalid float literal".to_string())?;
        return Ok((Tok::Float(v), i));
    }
    let clean: String = int_part.chars().filter(|c| *c != '_').collect();
    if clean.len() > 1 && clean.starts_with('0') && clean.bytes().any(|c| c != b'0') {
        return Err("leading zeros in decimal integer literals are not permitted".into());
    }
    Ok((
        match clean.parse::<i128>() {
            Ok(v) => Tok::Int(v),
            Err(_) => Tok::BigInt(clean),
        },
        i,
    ))
}

fn lex_string(s: &str, i: usize, prefix: &str) -> Result<(Tok, usize), ParseError> {
    let b = s.as_bytes();
    let raw = prefix.contains(['r', 'R']);
    let bytes = prefix.contains(['b', 'B']);
    let fstr = prefix.contains(['f', 'F']);
    let q = b[i];
    let triple = i + 2 < b.len() && b[i + 1] == q && b[i + 2] == q;
    let mut j = if triple { i + 3 } else { i + 1 };
    let mut out = String::new();
    loop {
        if j >= b.len() {
            return Err("unterminated string literal".into());
        }
        let c = b[j];
        if c == q && (!triple || (j + 2 < b.len() && b[j + 1] == q && b[j + 2] == q)) {
            j += if triple { 3 } else { 1 };
            break;
        }
        if c == b'\n' && !triple {
            return Err("unterminated string literal".into());
        }
        if c == b'\\' {
            if j + 1 >= b.len() {
                return Err("unterminated string literal".into());
            }
            let n = b[j + 1];
            if raw {
                out.push('\\');
                let ch = s[j + 1..].chars().next().unwrap();
                out.push(ch);
                j += 1 + ch.len_utf8();
                continue;
            }
            j += 2;
            match n {
                b'\n' => {}
                b'\\' => out.push('\\'),
                b'\'' => out.push('\''),
                b'"' => out.push('"'),
                b'a' => out.push('\x07'),
                b'b' => out.push('\x08'),
                b'f' => out.push('\x0c'),
                b'n' => out.push('\n'),
                b'r' => out.push('\r'),
                b't' => out.push('\t'),
                b'v' => out.push('\x0b'),
                b'0'..=b'7' => {
                    let mut v = (n - b'0') as u32;
                    let mut k = 0;
                    while k < 2 && j < b.len() && (b'0'..=b'7').contains(&b[j]) {
                        v = v * 8 + (b[j] - b'0') as u32;
                        j += 1;
                        k += 1;
                    }
                    out.push(char::from_u32(v).ok_or("bad escape")?);
                }
                b'x' | b'u' | b'U' => {
                    let len = match n {
                        b'x' => 2,
                        b'u' => 4,
                        _ => 8,
                    };
                    if j + len > b.len() {
                        return Err("truncated escape".into());
                    }
                    let h = std::str::from_utf8(&b[j..j + len]).map_err(|_| "bad escape")?;
                    let v = u32::from_str_radix(h, 16).map_err(|_| "truncated escape")?;
                    out.push(char::from_u32(v).ok_or("bad escape")?);
                    j += len;
                }
                b'N' => return Err("\\N escapes are not supported".into()),
                _ => {
                    out.push('\\');
                    let ch = s[j - 1..].chars().next().unwrap();
                    out.push(ch);
                    j += ch.len_utf8() - 1;
                }
            }
            continue;
        }
        let ch = s[j..].chars().next().unwrap();
        out.push(ch);
        j += ch.len_utf8();
    }
    let tok = if fstr {
        Tok::FStr
    } else if bytes {
        Tok::Bytes
    } else {
        Tok::Str(out)
    };
    Ok((tok, j))
}

fn tokenize(s: &str) -> Result<Vec<Tok>, ParseError> {
    let b = s.as_bytes();
    let mut toks = Vec::new();
    let mut i = 0;
    let mut depth = 0i32;
    while i < b.len() {
        let c = b[i];
        if c == b' ' || c == b'\t' || c == b'\x0c' {
            i += 1;
            continue;
        }
        if c == b'\\' && i + 1 < b.len() && b[i + 1] == b'\n' {
            i += 2;
            continue;
        }
        if c == b'#' {
            while i < b.len() && b[i] != b'\n' && b[i] != b'\r' {
                i += 1;
            }
            continue;
        }
        if c == b'\n' || c == b'\r' {
            if depth == 0 && toks.last().map_or(false, |t| *t != Tok::Newline) {
                toks.push(Tok::Newline);
            }
            i += 1;
            continue;
        }
        if c.is_ascii_digit() || (c == b'.' && i + 1 < b.len() && b[i + 1].is_ascii_digit()) {
            let (t, j) = lex_number(b, i)?;
            toks.push(t);
            i = j;
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        if ch.is_alphabetic() || ch == '_' {
            let mut j = i;
            while j < b.len() {
                let cj = s[j..].chars().next().unwrap();
                if cj.is_alphanumeric() || cj == '_' {
                    j += cj.len_utf8();
                } else {
                    break;
                }
            }
            let word = &s[i..j];
            if j < b.len() && (b[j] == b'\'' || b[j] == b'"') {
                let lw = word.to_ascii_lowercase();
                if ["r", "u", "b", "f", "br", "rb", "fr", "rf"].contains(&lw.as_str()) {
                    let (t, k) = lex_string(s, j, word)?;
                    toks.push(t);
                    i = k;
                    continue;
                }
            }
            toks.push(Tok::Name(word.to_string()));
            i = j;
            continue;
        }
        if c == b'\'' || c == b'"' {
            let (t, k) = lex_string(s, i, "")?;
            toks.push(t);
            i = k;
            continue;
        }
        let mut matched = None;
        for op in OPS {
            if s[i..].starts_with(op) {
                matched = Some(*op);
                break;
            }
        }
        match matched {
            Some(op) => {
                match op {
                    "(" | "[" | "{" => depth += 1,
                    ")" | "]" | "}" => depth -= 1,
                    _ => {}
                }
                toks.push(Tok::Op(op));
                i += op.len();
            }
            None => return Err(format!("invalid character {:?}", ch)),
        }
    }
    if depth != 0 {
        return Err("unbalanced brackets".into());
    }
    while toks.last() == Some(&Tok::Newline) {
        toks.pop();
    }
    toks.push(Tok::End);
    Ok(toks)
}

// ------------------------------------------------------------------------------------------------
// Parser
// ------------------------------------------------------------------------------------------------

const KEYWORDS: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "async", "await", "break", "class", "continue",
    "def", "del", "elif", "else", "except", "finally", "for", "from", "global", "if", "import",
    "in", "is", "lambda", "nonlocal", "not", "or", "pass", "raise", "return", "try", "while",
    "with", "yield",
];

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    depth: usize,
}

impl Parser {
    fn peek(&self) -> &Tok {
        &self.toks[self.pos]
    }
    fn peek2(&self) -> &Tok {
        self.toks.get(self.pos + 1).unwrap_or(&Tok::End)
    }
    fn next(&mut self) -> Tok {
        let t = self.toks[self.pos].clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }
    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Tok::Op(o) if *o == op)
    }
    fn is_kw(&self, kw: &str) -> bool {
        matches!(self.peek(), Tok::Name(n) if n == kw)
    }
    fn eat_op(&mut self, op: &str) -> bool {
        if self.is_op(op) {
            self.next();
            true
        } else {
            false
        }
    }
    fn eat_kw(&mut self, kw: &str) -> bool {
        if self.is_kw(kw) {
            self.next();
            true
        } else {
            false
        }
    }
    fn expect_op(&mut self, op: &str) -> Result<(), ParseError> {
        if self.eat_op(op) {
            Ok(())
        } else {
            Err(format!("expected {op:?}, found {:?}", self.peek()))
        }
    }
    fn enter(&mut self) -> Result<(), ParseError> {
        self.depth += 1;
        if self.depth > 200 {
            return Err("expression too deeply nested".into());
        }
        Ok(())
    }

    /// expressions: expression (',' expression)* [','] -> Tuple if a comma is present
    fn expressions(&mut self) -> Result<Expr, ParseError> {
        let first = self.star_or_expr()?;
        if !self.is_op(",") {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.at_expr_end() {
                break;
            }
            items.push(self.star_or_expr()?);
        }
        Ok(Expr::Tuple(items))
    }

    fn at_expr_end(&self) -> bool {
        matches!(self.peek(), Tok::End | Tok::Newline)
            || self.is_op(")")
            || self.is_op("]")
            || self.is_op("}")
            || self.is_op(";")
            || self.is_op("=")
            || self.is_op(":")
    }

    fn star_or_expr(&mut self) -> Result<Expr, ParseError> {
        if self.eat_op("*") {
            self.bitwise_or()?;
            return Ok(Expr::Other("Starred"));
        }
        self.named_expr()
    }

    fn named_expr(&mut self) -> Result<Expr, ParseError> {
        if matches!(self.peek(), Tok::Name(_)) && matches!(self.peek2(), Tok::Op(":=")) {
            self.next();
            self.next();
            self.expression()?;
            return Ok(Expr::Other("NamedExpr"));
        }
        self.expression()
    }

    fn expression(&mut self) -> Result<Expr, ParseError> {
        self.enter()?;
        let r = (|| {
            if self.eat_kw("lambda") {
                // parameters up to ':'
                while !self.is_op(":") {
                    if matches!(self.peek(), Tok::End) {
                        return Err("invalid lambda".to_string());
                    }
                    self.next();
                }
                self.next();
                self.expression()?;
                return Ok(Expr::Other("Lambda"));
            }
            let body = self.disjunction()?;
            if self.eat_kw("if") {
                let test = self.disjunction()?;
                if !self.eat_kw("else") {
                    return Err("expected 'else'".to_string());
                }
                let orelse = self.expression()?;
                return Ok(Expr::IfExp(
                    Box::new(test),
                    Box::new(body),
                    Box::new(orelse),
                ));
            }
            Ok(body)
        })();
        self.depth -= 1;
        r
    }

    fn disjunction(&mut self) -> Result<Expr, ParseError> {
        let first = self.conjunction()?;
        if !self.is_kw("or") {
            return Ok(first);
        }
        let mut v = vec![first];
        while self.eat_kw("or") {
            v.push(self.conjunction()?);
        }
        Ok(Expr::BoolOp(false, v))
    }

    fn conjunction(&mut self) -> Result<Expr, ParseError> {
        let first = self.inversion()?;
        if !self.is_kw("and") {
            return Ok(first);
        }
        let mut v = vec![first];
        while self.eat_kw("and") {
            v.push(self.inversion()?);
        }
        Ok(Expr::BoolOp(true, v))
    }

    fn inversion(&mut self) -> Result<Expr, ParseError> {
        if self.eat_kw("not") {
            self.enter()?;
            let e = self.inversion();
            self.depth -= 1;
            return Ok(Expr::Unary(UnOp::Not, Box::new(e?)));
        }
        self.comparison()
    }

    fn comp_op(&mut self) -> Option<CmpOp> {
        let op = match self.peek() {
            Tok::Op("==") => CmpOp::Eq,
            Tok::Op("!=") => CmpOp::NotEq,
            Tok::Op("<") => CmpOp::Lt,
            Tok::Op("<=") => CmpOp::LtE,
            Tok::Op(">") => CmpOp::Gt,
            Tok::Op(">=") => CmpOp::GtE,
            Tok::Name(n) if n == "in" => CmpOp::In,
            Tok::Name(n) if n == "not" && matches!(self.peek2(), Tok::Name(m) if m == "in") => {
                self.next();
                CmpOp::NotIn
            }
            Tok::Name(n) if n == "is" => {
                if matches!(self.peek2(), Tok::Name(m) if m == "not") {
                    self.next();
                    CmpOp::IsNot
                } else {
                    CmpOp::Is
                }
            }
            _ => return None,
        };
        self.next();
        Some(op)
    }

    fn comparison(&mut self) -> Result<Expr, ParseError> {
        let first = self.bitwise_or()?;
        let mut rest = Vec::new();
        while let Some(op) = self.comp_op() {
            rest.push((op, self.bitwise_or()?));
        }
        if rest.is_empty() {
            Ok(first)
        } else {
            Ok(Expr::Compare(Box::new(first), rest))
        }
    }

    fn binary_level(&mut self, level: usize) -> Result<Expr, ParseError> {
        // levels: 0 '|', 1 '^', 2 '&', 3 shifts, 4 '+ -', 5 '* / // % @'
        const LEVELS: &[&[(&str, BinOp)]] = &[
            &[("|", BinOp::BitOr)],
            &[("^", BinOp::BitXor)],
            &[("&", BinOp::BitAnd)],
            &[("<<", BinOp::LShift), (">>", BinOp::RShift)],
            &[("+", BinOp::Add), ("-", BinOp::Sub)],
            &[
                ("*", BinOp::Mul),
                ("/", BinOp::Div),
                ("//", BinOp::FloorDiv),
                ("%", BinOp::Mod),
                ("@", BinOp::MatMul),
            ],
        ];
        if level >= LEVELS.len() {
            return self.factor();
        }
        let mut left = self.binary_level(level + 1)?;
        'outer: loop {
            for (sym, op) in LEVELS[level] {
                if self.is_op(sym) {
                    self.next();
                    let right = self.binary_level(level + 1)?;
                    left = Expr::Bin(Box::new(left), *op, Box::new(right));
                    continue 'outer;
                }
            }
            break;
        }
        Ok(left)
    }

    fn bitwise_or(&mut self) -> Result<Expr, ParseError> {
        self.binary_level(0)
    }

    fn factor(&mut self) -> Result<Expr, ParseError> {
        let op = if self.is_op("-") {
            Some(UnOp::Neg)
        } else if self.is_op("+") {
            Some(UnOp::Pos)
        } else if self.is_op("~") {
            Some(UnOp::Invert)
        } else {
            None
        };
        if let Some(op) = op {
            self.next();
            self.enter()?;
            let e = self.factor();
            self.depth -= 1;
            return Ok(Expr::Unary(op, Box::new(e?)));
        }
        self.power()
    }

    fn power(&mut self) -> Result<Expr, ParseError> {
        if self.is_kw("await") {
            return Err("await is not supported".into());
        }
        let base = self.primary()?;
        if self.eat_op("**") {
            self.enter()?;
            let e = self.factor();
            self.depth -= 1;
            return Ok(Expr::Bin(Box::new(base), BinOp::Pow, Box::new(e?)));
        }
        Ok(base)
    }

    fn primary(&mut self) -> Result<Expr, ParseError> {
        let mut e = self.atom()?;
        loop {
            if self.eat_op(".") {
                match self.next() {
                    Tok::Name(n) if !KEYWORDS.contains(&n.as_str()) => {
                        e = Expr::Attr(Box::new(e), n)
                    }
                    t => return Err(format!("invalid attribute {t:?}")),
                }
            } else if self.eat_op("(") {
                let (args, kw) = self.call_args()?;
                e = Expr::Call(Box::new(e), args, kw);
            } else if self.eat_op("[") {
                let idx = self.slices()?;
                self.expect_op("]")?;
                e = Expr::Subscript(Box::new(e), Box::new(idx));
            } else {
                break;
            }
        }
        Ok(e)
    }

    fn call_args(&mut self) -> Result<(Vec<Expr>, Vec<(String, Expr)>), ParseError> {
        let mut args = Vec::new();
        let mut kw = Vec::new();
        loop {
            if self.eat_op(")") {
                break;
            }
            if self.eat_op("**") {
                self.expression()?;
                args.push(Expr::Other("keyword"));
            } else if self.eat_op("*") {
                self.expression()?;
                args.push(Expr::Other("Starred"));
            } else if matches!(self.peek(), Tok::Name(_)) && matches!(self.peek2(), Tok::Op("=")) {
                let name = match self.next() {
                    Tok::Name(n) => n,
                    _ => unreachable!(),
                };
                self.next();
                kw.push((name, self.expression()?));
            } else {
                let e = self.named_expr()?;
                if self.is_kw("for") || self.is_kw("async") {
                    return Err("generator expressions are not supported".into());
                }
                args.push(e);
            }
            if !self.eat_op(",") {
                self.expect_op(")")?;
                break;
            }
        }
        Ok((args, kw))
    }

    fn slice_item(&mut self) -> Result<Expr, ParseError> {
        let lower = if self.is_op(":") {
            None
        } else {
            Some(Box::new(self.expression()?))
        };
        if !self.eat_op(":") {
            return Ok(*lower.unwrap());
        }
        let upper = if self.is_op(":") || self.is_op("]") || self.is_op(",") {
            None
        } else {
            Some(Box::new(self.expression()?))
        };
        let step = if self.eat_op(":") {
            if self.is_op("]") || self.is_op(",") {
                None
            } else {
                Some(Box::new(self.expression()?))
            }
        } else {
            None
        };
        Ok(Expr::Slice(lower, upper, step))
    }

    fn slices(&mut self) -> Result<Expr, ParseError> {
        let first = self.slice_item()?;
        if !self.is_op(",") {
            return Ok(first);
        }
        let mut items = vec![first];
        while self.eat_op(",") {
            if self.is_op("]") {
                break;
            }
            items.push(self.slice_item()?);
        }
        Ok(Expr::Tuple(items))
    }

    fn atom(&mut self) -> Result<Expr, ParseError> {
        match self.next() {
            Tok::Name(n) => match n.as_str() {
                "True" => Ok(Expr::Bool(true)),
                "False" => Ok(Expr::Bool(false)),
                "None" => Ok(Expr::NoneLit),
                k if KEYWORDS.contains(&k) => Err(format!("invalid syntax at keyword {k:?}")),
                _ => Ok(Expr::Name(n)),
            },
            Tok::Int(v) => Ok(Expr::Int(v)),
            Tok::BigInt(s) => Ok(Expr::BigInt(s)),
            Tok::Float(v) => Ok(Expr::Float(v)),
            Tok::Imag => Ok(Expr::Odd(OddConst::Complex)),
            Tok::Str(s) => {
                // implicit concatenation of adjacent string literals
                let mut s = s;
                let mut kind_other: Option<Expr> = None;
                loop {
                    match self.peek().clone() {
                        Tok::Str(t) => {
                            self.next();
                            s.push_str(&t);
                        }
                        Tok::FStr => {
                            self.next();
                            kind_other = Some(Expr::Other("JoinedStr"));
                        }
                        Tok::Bytes => return Err("cannot mix bytes and nonbytes literals".into()),
                        _ => break,
                    }
                }
                Ok(kind_other.unwrap_or(Expr::Str(s)))
            }
            Tok::FStr => {
                while matches!(self.peek(), Tok::Str(_) | Tok::FStr) {
                    self.next();
                }
                Ok(Expr::Other("JoinedStr"))
            }
            Tok::Bytes => {
                while matches!(self.peek(), Tok::Bytes) {
                    self.next();
                }
                if matches!(self.peek(), Tok::Str(_) | Tok::FStr) {
                    return Err("cannot mix bytes and nonbytes literals".into());
                }
                Ok(Expr::Odd(OddConst::Bytes))
            }
            Tok::Op("...") => Ok(Expr::Odd(OddConst::Ellipsis)),
            Tok::Op("(") => {
                if self.eat_op(")") {
                    return Ok(Expr::Tuple(vec![]));
                }
                self.enter()?;
                let first = self.star_or_expr()?;
                if self.is_kw("for") || self.is_kw("async") {
                    return Err("generator expressions are not supported".into());
                }
                let e = if self.is_op(",") {
                    let mut items = vec![first];
                    while self.eat_op(",") {
                        if self.is_op(")") {
                            break;
                        }
                        items.push(self.star_or_expr()?);
                    }
                    Expr::Tuple(items)
                } else {
                    first
                };
                self.depth -= 1;
                self.expect_op(")")?;
                Ok(e)
            }
            Tok::Op("[") => {
                let mut items = Vec::new();
                if self.eat_op("]") {
                    return Ok(Expr::List(items));
                }
                self.enter()?;
                items.push(self.star_or_expr()?);
                if self.is_kw("for") || self.is_kw("async") {
                    return Err("list comprehensions are not supported".into());
                }
                while self.eat_op(",") {
                    if self.is_op("]") {
                        break;
                    }
                    items.push(self.star_or_expr()?);
                }
                self.depth -= 1;
                self.expect_op("]")?;
                Ok(Expr::List(items))
            }
            Tok::Op("{") => {
                // dict / set displays: parse loosely and report the node kind
                let mut depth = 1;
                let mut is_dict = false;
                let mut empty = true;
                while depth > 0 {
                    match self.next() {
                        Tok::Op("{") | Tok::Op("(") | Tok::Op("[") => depth += 1,
                        Tok::Op("}") | Tok::Op(")") | Tok::Op("]") => depth -= 1,
                        Tok::Op(":") if depth == 1 => is_dict = true,
                        Tok::End => return Err("unbalanced braces".into()),
                        _ => {}
                    }
                    if depth > 0 {
                        empty = false;
                    }
                }
                Ok(Expr::Other(if is_dict || empty { "Dict" } else { "Set" }))
            }
            t => Err(format!("invalid syntax near {t:?}")),
        }
    }
}

/// Parse a complete Python *module* consisting of exactly one expression statement (what
/// `ast.parse(text).body == [Expr(...)]` accepts). Leading indentation is an IndentationError;
/// a trailing `;` is allowed.
pub fn parse_expr_statement(text: &str) -> Result<Expr, ParseError> {
    // leading blank lines are fine; an indented first statement is not
    let first_line = text
        .split(['\n', '\r'])
        .find(|l| !l.trim().is_empty() && !l.trim_start().starts_with('#'));
    if let Some(l) = first_line {
        if l.starts_with([' ', '\t', '\x0c']) {
            return Err("unexpected indent".into());
        }
    }
    let toks = tokenize(text)?;
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
    };
    while matches!(p.peek(), Tok::Newline) {
        p.next();
    }
    let e = p.expressions()?;
    if p.is_op("=") || p.is_op("+=") || p.is_op(":") {
        return Err("not an expression statement".into());
    }
    p.eat_op(";");
    while matches!(p.peek(), Tok::Newline) {
        p.next();
    }
    if !matches!(p.peek(), Tok::End) {
        return Err(format!("unexpected token {:?}", p.peek()));
    }
    Ok(e)
}

/// Parse a single Python `expression` (as in `lambda ...: <expression>` or `return(<expression>)`).
pub fn parse_expression(text: &str) -> Result<Expr, ParseError> {
    let toks = tokenize(text)?;
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
    };
    let e = p.expression()?;
    if !matches!(p.peek(), Tok::End) {
        return Err(format!("unexpected token {:?}", p.peek()));
    }
    Ok(e)
}

// ------------------------------------------------------------------------------------------------
// Values
// ------------------------------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Int(i128),
    Float(f64),
    Bool(bool),
    Str(String),
    List(Vec<Value>),
    Tuple(Vec<Value>),
    None,
    /// A builtin/math function object referenced by name (not called).
    Func(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum EvalError {
    /// A Python exception: (exception class, message).
    Py(&'static str, String),
    /// `NameError: name '<name>' is not defined`.
    Name(String),
    /// Valid Python this engine does not implement.
    Unsupported(String),
}

impl std::fmt::Display for EvalError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            EvalError::Py(k, m) => write!(f, "{k}: {m}"),
            EvalError::Name(n) => write!(f, "NameError: name '{n}' is not defined"),
            EvalError::Unsupported(m) => write!(f, "unsupported Python construct: {m}"),
        }
    }
}

type R<T> = Result<T, EvalError>;

fn type_err<T>(msg: impl Into<String>) -> R<T> {
    Err(EvalError::Py("TypeError", msg.into()))
}
fn value_err<T>(msg: impl Into<String>) -> R<T> {
    Err(EvalError::Py("ValueError", msg.into()))
}
fn zero_div<T>(msg: &str) -> R<T> {
    Err(EvalError::Py("ZeroDivisionError", msg.into()))
}
fn overflow<T>(msg: &str) -> R<T> {
    Err(EvalError::Py("OverflowError", msg.into()))
}
fn unsupported<T>(msg: impl Into<String>) -> R<T> {
    Err(EvalError::Unsupported(msg.into()))
}
fn big<T>() -> R<T> {
    unsupported("integer value beyond 128 bits")
}

impl Value {
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Bool(_) => "bool",
            Value::Str(_) => "str",
            Value::List(_) => "list",
            Value::Tuple(_) => "tuple",
            Value::None => "NoneType",
            Value::Func(_) => "builtin_function_or_method",
        }
    }

    pub fn truthy(&self) -> bool {
        match self {
            Value::Int(i) => *i != 0,
            Value::Float(f) => *f != 0.0,
            Value::Bool(b) => *b,
            Value::Str(s) => !s.is_empty(),
            Value::List(v) | Value::Tuple(v) => !v.is_empty(),
            Value::None => false,
            Value::Func(_) => true,
        }
    }

    /// Python `str(value)`.
    pub fn py_str(&self) -> String {
        match self {
            Value::Str(s) => s.clone(),
            other => other.py_repr(),
        }
    }

    /// Python `repr(value)`.
    pub fn py_repr(&self) -> String {
        match self {
            Value::Int(i) => i.to_string(),
            Value::Float(f) => py_float_repr(*f),
            Value::Bool(b) => {
                if *b {
                    "True".into()
                } else {
                    "False".into()
                }
            }
            Value::Str(s) => py_str_repr(s),
            Value::List(v) => format!(
                "[{}]",
                v.iter().map(|x| x.py_repr()).collect::<Vec<_>>().join(", ")
            ),
            Value::Tuple(v) => {
                if v.len() == 1 {
                    format!("({},)", v[0].py_repr())
                } else {
                    format!(
                        "({})",
                        v.iter().map(|x| x.py_repr()).collect::<Vec<_>>().join(", ")
                    )
                }
            }
            Value::None => "None".into(),
            Value::Func(n) => format!("<built-in function {n}>"),
        }
    }
}

/// Python `repr(str)`.
pub fn py_str_repr(s: &str) -> String {
    let q = if s.contains('\'') && !s.contains('"') {
        '"'
    } else {
        '\''
    };
    let mut out = String::new();
    out.push(q);
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c == q => {
                out.push('\\');
                out.push(c);
            }
            c if (c as u32) < 0x20 || c as u32 == 0x7f => {
                out.push_str(&format!("\\x{:02x}", c as u32))
            }
            c if is_unprintable(c) => {
                let v = c as u32;
                if v <= 0xff {
                    out.push_str(&format!("\\x{v:02x}"));
                } else if v <= 0xffff {
                    out.push_str(&format!("\\u{v:04x}"));
                } else {
                    out.push_str(&format!("\\U{v:08x}"));
                }
            }
            c => out.push(c),
        }
    }
    out.push(q);
    out
}

fn is_unprintable(c: char) -> bool {
    let v = c as u32;
    (0x80..0xa0).contains(&v)
        || v == 0xad
        || (0xd800..0xe000).contains(&v)
        || c == '\u{2028}'
        || c == '\u{2029}'
}

/// Numeric view of int-like values.
enum Num {
    I(i128),
    F(f64),
}

fn num(v: &Value) -> Option<Num> {
    match v {
        Value::Int(i) => Some(Num::I(*i)),
        Value::Bool(b) => Some(Num::I(*b as i128)),
        Value::Float(f) => Some(Num::F(*f)),
        _ => None,
    }
}

/// Exact comparison of an integer with a float (Python semantics; None if the float is NaN).
pub fn cmp_int_float(i: i128, f: f64) -> Option<Ordering> {
    if f.is_nan() {
        return None;
    }
    if f.is_infinite() {
        return Some(if f > 0.0 {
            Ordering::Less
        } else {
            Ordering::Greater
        });
    }
    const TWO127: f64 = 1.7014118346046923e38;
    if f >= TWO127 {
        return Some(Ordering::Less);
    }
    if f < -TWO127 {
        return Some(Ordering::Greater);
    }
    let fl = f.floor();
    let fi = fl as i128; // exact: |fl| < 2^127 and integral
    match i.cmp(&fi) {
        Ordering::Equal => Some(if f > fl {
            Ordering::Less
        } else {
            Ordering::Equal
        }),
        o => Some(o),
    }
}

fn num_cmp(a: &Num, b: &Num) -> Option<Ordering> {
    match (a, b) {
        (Num::I(x), Num::I(y)) => Some(x.cmp(y)),
        (Num::F(x), Num::F(y)) => x.partial_cmp(y),
        (Num::I(x), Num::F(y)) => cmp_int_float(*x, *y),
        (Num::F(x), Num::I(y)) => cmp_int_float(*y, *x).map(|o| o.reverse()),
    }
}

/// Python `==`.
pub fn py_eq(a: &Value, b: &Value) -> bool {
    if let (Some(x), Some(y)) = (num(a), num(b)) {
        return num_cmp(&x, &y) == Some(Ordering::Equal);
    }
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::List(x), Value::List(y)) | (Value::Tuple(x), Value::Tuple(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| py_eq(p, q))
        }
        (Value::None, Value::None) => true,
        (Value::Func(x), Value::Func(y)) => x == y,
        _ => false,
    }
}

/// Python ordering comparison (`<` etc.); TypeError for unorderable types; None if unordered (NaN).
fn py_order(a: &Value, b: &Value) -> R<Option<Ordering>> {
    if let (Some(x), Some(y)) = (num(a), num(b)) {
        return Ok(num_cmp(&x, &y));
    }
    match (a, b) {
        (Value::Str(x), Value::Str(y)) => Ok(Some(x.cmp(y))),
        (Value::List(x), Value::List(y)) | (Value::Tuple(x), Value::Tuple(y)) => {
            for (p, q) in x.iter().zip(y) {
                if !py_eq(p, q) {
                    return py_order(p, q);
                }
            }
            Ok(Some(x.len().cmp(&y.len())))
        }
        _ => type_err(format!(
            "'<' not supported between instances of '{}' and '{}'",
            a.type_name(),
            b.type_name()
        )),
    }
}

fn compare(op: CmpOp, a: &Value, b: &Value) -> R<bool> {
    Ok(match op {
        CmpOp::Eq => py_eq(a, b),
        CmpOp::NotEq => !py_eq(a, b),
        CmpOp::Lt => py_order(a, b)? == Some(Ordering::Less),
        CmpOp::LtE => matches!(py_order(a, b)?, Some(Ordering::Less | Ordering::Equal)),
        CmpOp::Gt => py_order(a, b)? == Some(Ordering::Greater),
        CmpOp::GtE => matches!(py_order(a, b)?, Some(Ordering::Greater | Ordering::Equal)),
        CmpOp::In | CmpOp::NotIn => {
            let found = match b {
                Value::Str(h) => match a {
                    Value::Str(n) => h.contains(n.as_str()),
                    _ => {
                        return type_err(format!(
                            "'in <string>' requires string as left operand, not {}",
                            a.type_name()
                        ))
                    }
                },
                Value::List(v) | Value::Tuple(v) => v.iter().any(|x| py_eq(a, x)),
                _ => {
                    return type_err(format!(
                        "argument of type '{}' is not iterable",
                        b.type_name()
                    ))
                }
            };
            if op == CmpOp::In {
                found
            } else {
                !found
            }
        }
        CmpOp::Is | CmpOp::IsNot => {
            let same = match (a, b) {
                (Value::None, Value::None) => true,
                (Value::Bool(x), Value::Bool(y)) => x == y,
                (Value::None | Value::Bool(_), _) | (_, Value::None | Value::Bool(_)) => false,
                _ => return unsupported("'is' on non-singleton objects"),
            };
            if op == CmpOp::Is {
                same
            } else {
                !same
            }
        }
    })
}

fn int_result(v: Option<i128>) -> R<Value> {
    v.map(Value::Int).ok_or(EvalError::Unsupported(
        "integer value beyond 128 bits".into(),
    ))
}

/// Python float floor division and modulo (CPython `float_divmod`).
fn float_divmod(vx: f64, wx: f64) -> R<(f64, f64)> {
    if wx == 0.0 {
        return zero_div("float divmod()");
    }
    let mut m = vx % wx; // C fmod
    let mut div = (vx - m) / wx;
    if m != 0.0 {
        if (wx < 0.0) != (m < 0.0) {
            m += wx;
            div -= 1.0;
        }
    } else {
        m = 0.0f64.copysign(wx);
    }
    let floordiv = if div != 0.0 {
        let mut f = div.floor();
        if div - f > 0.5 {
            f += 1.0;
        }
        f
    } else {
        0.0f64.copysign(vx / wx)
    };
    Ok((floordiv, m))
}

/// Python float `**`.
fn float_pow(x: f64, y: f64) -> R<f64> {
    if y == 0.0 {
        return Ok(1.0);
    }
    if x.is_nan() {
        return Ok(if y == 0.0 { 1.0 } else { x });
    }
    if y.is_nan() {
        return Ok(if x == 1.0 { 1.0 } else { y });
    }
    if x == 0.0 && y < 0.0 && y.is_finite() {
        return zero_div("zero to a negative power");
    }
    if x < 0.0 && x.is_finite() && y.is_finite() && y.fract() != 0.0 {
        return unsupported("negative number to a fractional power (complex result)");
    }
    let r = x.powf(y);
    if r.is_infinite() && x.is_finite() && y.is_finite() {
        return overflow("(34, 'Numerical result out of range')");
    }
    Ok(r)
}

fn binop(op: BinOp, a: &Value, b: &Value) -> R<Value> {
    use BinOp::*;
    // bool & bool etc. stay bool
    if let (Value::Bool(x), Value::Bool(y)) = (a, b) {
        match op {
            BitAnd => return Ok(Value::Bool(x & y)),
            BitOr => return Ok(Value::Bool(x | y)),
            BitXor => return Ok(Value::Bool(x ^ y)),
            _ => {}
        }
    }
    if let (Some(x), Some(y)) = (num(a), num(b)) {
        return match (x, y) {
            (Num::I(x), Num::I(y)) => match op {
                Add => int_result(x.checked_add(y)),
                Sub => int_result(x.checked_sub(y)),
                Mul => int_result(x.checked_mul(y)),
                Div => {
                    if y == 0 {
                        return zero_div("division by zero");
                    }
                    const P53: i128 = 1 << 53;
                    if x.abs() <= P53 && y.abs() <= P53 {
                        Ok(Value::Float(x as f64 / y as f64))
                    } else {
                        unsupported("true division of integers beyond 2**53")
                    }
                }
                FloorDiv | Mod => {
                    if y == 0 {
                        return zero_div("integer division or modulo by zero");
                    }
                    let q = x.div_euclid(y);
                    let r = x.rem_euclid(y);
                    // Python: floor division; remainder has the sign of the divisor
                    let (q, r) = if r != 0 && y < 0 {
                        (q - 1, r + y)
                    } else {
                        (q, r)
                    };
                    Ok(Value::Int(if op == FloorDiv { q } else { r }))
                }
                Pow => {
                    if y < 0 {
                        if x == 0 {
                            return zero_div("0.0 cannot be raised to a negative power");
                        }
                        Ok(Value::Float(float_pow(x as f64, y as f64)?))
                    } else {
                        let e: u32 = y
                            .try_into()
                            .map_err(|_| EvalError::Unsupported("huge exponent".into()))?;
                        int_result(x.checked_pow(e))
                    }
                }
                LShift => {
                    if y < 0 {
                        return value_err("negative shift count");
                    }
                    if x == 0 {
                        return Ok(Value::Int(0));
                    }
                    if y >= 127 {
                        return big();
                    }
                    let r = x.checked_shl(y as u32).filter(|r| r >> y == x);
                    int_result(r)
                }
                RShift => {
                    if y < 0 {
                        return value_err("negative shift count");
                    }
                    Ok(Value::Int(if y >= 127 {
                        if x < 0 {
                            -1
                        } else {
                            0
                        }
                    } else {
                        x >> y
                    }))
                }
                BitAnd => Ok(Value::Int(x & y)),
                BitOr => Ok(Value::Int(x | y)),
                BitXor => Ok(Value::Int(x ^ y)),
                MatMul => type_err("unsupported operand type(s) for @: 'int' and 'int'"),
            },
            (x, y) => {
                let xf = match x {
                    Num::I(i) => i as f64,
                    Num::F(f) => f,
                };
                let yf = match y {
                    Num::I(i) => i as f64,
                    Num::F(f) => f,
                };
                match op {
                    Add => Ok(Value::Float(xf + yf)),
                    Sub => Ok(Value::Float(xf - yf)),
                    Mul => Ok(Value::Float(xf * yf)),
                    Div => {
                        if yf == 0.0 {
                            zero_div("float division by zero")
                        } else {
                            Ok(Value::Float(xf / yf))
                        }
                    }
                    FloorDiv => Ok(Value::Float(float_divmod(xf, yf)?.0)),
                    Mod => Ok(Value::Float(float_divmod(xf, yf)?.1)),
                    Pow => Ok(Value::Float(float_pow(xf, yf)?)),
                    _ => type_err(format!(
                        "unsupported operand type(s) for {:?}: '{}' and '{}'",
                        op,
                        a.type_name(),
                        b.type_name()
                    )),
                }
            }
        };
    }
    match (op, a, b) {
        (Add, Value::Str(x), Value::Str(y)) => Ok(Value::Str(format!("{x}{y}"))),
        (Add, Value::List(x), Value::List(y)) => {
            Ok(Value::List(x.iter().chain(y).cloned().collect()))
        }
        (Add, Value::Tuple(x), Value::Tuple(y)) => {
            Ok(Value::Tuple(x.iter().chain(y).cloned().collect()))
        }
        (Mul, Value::Str(_) | Value::List(_) | Value::Tuple(_), Value::Int(_) | Value::Bool(_))
        | (Mul, Value::Int(_) | Value::Bool(_), Value::Str(_) | Value::List(_) | Value::Tuple(_)) =>
        {
            let (seq, n) = if let Some(Num::I(n)) = num(b) {
                (a, n)
            } else if let Some(Num::I(n)) = num(a) {
                (b, n)
            } else {
                unreachable!()
            };
            let n = n.max(0) as usize;
            if n > 100_000_000 {
                return unsupported("huge sequence repetition");
            }
            Ok(match seq {
                Value::Str(s) => Value::Str(s.repeat(n)),
                Value::List(v) => {
                    Value::List(v.iter().cloned().cycle().take(v.len() * n).collect())
                }
                Value::Tuple(v) => {
                    Value::Tuple(v.iter().cloned().cycle().take(v.len() * n).collect())
                }
                _ => unreachable!(),
            })
        }
        (Mod, Value::Str(_), _) => unsupported("printf-style string formatting"),
        _ => type_err(format!(
            "unsupported operand type(s) for {:?}: '{}' and '{}'",
            op,
            a.type_name(),
            b.type_name()
        )),
    }
}

fn unop(op: UnOp, v: &Value) -> R<Value> {
    match op {
        UnOp::Not => Ok(Value::Bool(!v.truthy())),
        UnOp::Neg => match num(v) {
            Some(Num::I(i)) => int_result(i.checked_neg()),
            Some(Num::F(f)) => Ok(Value::Float(-f)),
            None => type_err(format!("bad operand type for unary -: '{}'", v.type_name())),
        },
        UnOp::Pos => match num(v) {
            Some(Num::I(i)) => Ok(Value::Int(i)),
            Some(Num::F(f)) => Ok(Value::Float(f)),
            None => type_err(format!("bad operand type for unary +: '{}'", v.type_name())),
        },
        UnOp::Invert => match v {
            Value::Int(i) => Ok(Value::Int(!i)),
            Value::Bool(b) => Ok(Value::Int(!(*b as i128))),
            _ => type_err(format!("bad operand type for unary ~: '{}'", v.type_name())),
        },
    }
}

// ------------------------------------------------------------------------------------------------
// Evaluation environment
// ------------------------------------------------------------------------------------------------

/// Which callables a name may resolve to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuncEnv {
    /// Galaxy `filtering.py` (Python 3.13 builtins only: `log`, `sqrt`, ... are *not* imported).
    Filter1,
    /// `column_maker.py` 2.1 (Python 3.12 builtins + `from math import ...` + numpy
    /// `format_float_positional`; `pow` is `math.pow`).
    ColumnMaker,
}

const BUILTINS: &[&str] = &[
    "abs", "all", "any", "ascii", "bin", "bool", "chr", "complex", "divmod", "float", "format",
    "hex", "int", "len", "list", "map", "max", "min", "oct", "ord", "pow", "range", "reversed",
    "round", "set", "sorted", "str", "sum", "type", "tuple",
];
const MATH_FUNCS: &[&str] = &[
    "acos",
    "acosh",
    "asin",
    "asinh",
    "atan",
    "atan2",
    "atanh",
    "cbrt",
    "ceil",
    "comb",
    "copysign",
    "cos",
    "cosh",
    "degrees",
    "dist",
    "erf",
    "erfc",
    "exp",
    "exp2",
    "expm1",
    "fabs",
    "factorial",
    "floor",
    "fmod",
    "frexp",
    "fsum",
    "gamma",
    "gcd",
    "hypot",
    "isclose",
    "isfinite",
    "isinf",
    "isnan",
    "isqrt",
    "ldexp",
    "lgamma",
    "log",
    "log10",
    "log1p",
    "log2",
    "modf",
    "nextafter",
    "perm",
    "pow",
    "prod",
    "remainder",
    "sin",
    "sinh",
    "sqrt",
    "tan",
    "tanh",
    "trunc",
    "ulp",
];

pub struct Scope<'a> {
    /// Variables (column values). Returns None if unbound.
    pub vars: &'a dyn Fn(&str) -> Option<Value>,
    pub env: FuncEnv,
}

impl<'a> Scope<'a> {
    fn lookup(&self, name: &str) -> R<Value> {
        if let Some(v) = (self.vars)(name) {
            return Ok(v);
        }
        if self.env == FuncEnv::ColumnMaker {
            match name {
                "pi" => return Ok(Value::Float(std::f64::consts::PI)),
                "tau" => return Ok(Value::Float(std::f64::consts::TAU)),
                "inf" => return Ok(Value::Float(f64::INFINITY)),
                _ => {}
            }
            if MATH_FUNCS.contains(&name) || name == "format_float_positional" {
                return Ok(Value::Func(name.to_string()));
            }
        }
        if BUILTINS.contains(&name) {
            return Ok(Value::Func(name.to_string()));
        }
        Err(EvalError::Name(name.to_string()))
    }
}

fn iter_values(v: &Value) -> R<Vec<Value>> {
    match v {
        Value::List(x) | Value::Tuple(x) => Ok(x.clone()),
        Value::Str(s) => Ok(s.chars().map(|c| Value::Str(c.to_string())).collect()),
        _ => type_err(format!("'{}' object is not iterable", v.type_name())),
    }
}

fn to_f64(v: &Value, fname: &str) -> R<f64> {
    match num(v) {
        Some(Num::I(i)) => Ok(i as f64),
        Some(Num::F(f)) => Ok(f),
        None => type_err(format!(
            "must be real number, not {} (in {fname})",
            v.type_name()
        )),
    }
}

fn to_int(v: &Value, what: &str) -> R<i128> {
    match v {
        Value::Int(i) => Ok(*i),
        Value::Bool(b) => Ok(*b as i128),
        _ => type_err(format!(
            "'{}' object cannot be interpreted as an integer ({what})",
            v.type_name()
        )),
    }
}

fn float_to_int(f: f64) -> R<Value> {
    if f.is_nan() {
        return value_err("cannot convert float NaN to integer");
    }
    if f.is_infinite() {
        return overflow("cannot convert float infinity to integer");
    }
    if f.abs() >= 1.7014118346046923e38 {
        return big();
    }
    Ok(Value::Int(f as i128))
}

fn math_domain<T>() -> R<T> {
    value_err("math domain error")
}

fn check_math(r: f64, inputs_finite: bool) -> R<f64> {
    if r.is_nan() && inputs_finite {
        return math_domain();
    }
    if r.is_infinite() && inputs_finite {
        return overflow("math range error");
    }
    Ok(r)
}

/// Python 3.12+ builtin `sum()` (int fast path, then Neumaier-compensated float summation).
fn py_sum(items: Vec<Value>, start: Value) -> R<Value> {
    let mut acc = start;
    let mut it = items.into_iter().peekable();
    // generic phase until the accumulator is a float
    while let Some(x) = it.peek() {
        if matches!(acc, Value::Float(_)) {
            break;
        }
        let x = x.clone();
        it.next();
        acc = binop(BinOp::Add, &acc, &x)?;
    }
    if let Value::Float(f0) = acc {
        let mut f = f0;
        let mut c = 0.0f64;
        let mut rest: Vec<Value> = Vec::new();
        while let Some(x) = it.next() {
            match x {
                Value::Float(xv) => {
                    let t = f + xv;
                    if f.abs() >= xv.abs() {
                        c += (f - t) + xv;
                    } else {
                        c += (xv - t) + f;
                    }
                    f = t;
                }
                Value::Int(i) if i64::try_from(i).is_ok() => f += i as f64,
                Value::Bool(b) => f += b as i64 as f64,
                other => {
                    rest.push(other);
                    rest.extend(it.by_ref());
                    break;
                }
            }
        }
        if c != 0.0 && c.is_finite() {
            f += c;
        }
        let mut acc = Value::Float(f);
        for x in rest {
            acc = binop(BinOp::Add, &acc, &x)?;
        }
        return Ok(acc);
    }
    Ok(acc)
}

/// Python `round(x[, n])`.
fn py_round(x: &Value, n: Option<&Value>) -> R<Value> {
    match (num(x), n) {
        (Some(Num::I(i)), None) => Ok(Value::Int(i)),
        (Some(Num::I(i)), Some(n)) => {
            let n = to_int(n, "round")?;
            if n >= 0 {
                Ok(Value::Int(i))
            } else {
                unsupported("round(int, negative ndigits)")
            }
        }
        (Some(Num::F(f)), None) => float_to_int(f.round_ties_even()),
        (Some(Num::F(f)), Some(Value::None)) => float_to_int(f.round_ties_even()),
        (Some(Num::F(f)), Some(n)) => {
            let n = to_int(n, "round")?;
            if !f.is_finite() {
                return Ok(Value::Float(f));
            }
            if (0..=320).contains(&n) {
                let s = format!("{:.*}", n as usize, f);
                Ok(Value::Float(s.parse::<f64>().unwrap_or(f)))
            } else if n > 320 {
                Ok(Value::Float(f))
            } else {
                unsupported("round(float, negative ndigits)")
            }
        }
        _ => type_err(format!(
            "type {} doesn't define __round__ method",
            x.type_name()
        )),
    }
}

fn min_max(args: Vec<Value>, want_max: bool, fname: &str) -> R<Value> {
    let items = if args.len() == 1 {
        iter_values(&args[0])?
    } else {
        args
    };
    let mut it = items.into_iter();
    let mut best = match it.next() {
        Some(v) => v,
        None => return value_err(format!("{fname}() iterable argument is empty")),
    };
    for v in it {
        let o = py_order(&v, &best)?;
        let better = if want_max {
            o == Some(Ordering::Greater)
        } else {
            o == Some(Ordering::Less)
        };
        if better {
            best = v;
        }
    }
    Ok(best)
}

fn call_builtin(name: &str, args: Vec<Value>, env: FuncEnv) -> R<Value> {
    let argc = |n: usize| -> R<()> {
        if args.len() == n {
            Ok(())
        } else {
            type_err(format!(
                "{name}() takes exactly {n} argument(s) ({} given)",
                args.len()
            ))
        }
    };
    let math = env == FuncEnv::ColumnMaker;
    // math functions (column_maker only); `pow` is math.pow there
    if math && MATH_FUNCS.contains(&name) {
        let f1 = |args: &Vec<Value>| -> R<f64> { to_f64(&args[0], name) };
        return match name {
            "sqrt" => {
                argc(1)?;
                let x = f1(&args)?;
                if x < 0.0 {
                    math_domain()
                } else {
                    Ok(Value::Float(x.sqrt()))
                }
            }
            "exp" => {
                argc(1)?;
                let x = f1(&args)?;
                Ok(Value::Float(check_math(x.exp(), x.is_finite())?))
            }
            "exp2" => {
                argc(1)?;
                let x = f1(&args)?;
                Ok(Value::Float(check_math(x.exp2(), x.is_finite())?))
            }
            "expm1" => {
                argc(1)?;
                let x = f1(&args)?;
                Ok(Value::Float(check_math(x.exp_m1(), x.is_finite())?))
            }
            "log" => {
                if args.is_empty() || args.len() > 2 {
                    return type_err("log expected 1 or 2 arguments");
                }
                let x = f1(&args)?;
                if x <= 0.0 {
                    return math_domain();
                }
                if args.len() == 2 {
                    let b = to_f64(&args[1], name)?;
                    if b <= 0.0 {
                        return math_domain();
                    }
                    let d = b.ln();
                    if d == 0.0 {
                        return zero_div("float division by zero");
                    }
                    Ok(Value::Float(x.ln() / d))
                } else {
                    Ok(Value::Float(x.ln()))
                }
            }
            "log10" | "log2" | "log1p" => {
                argc(1)?;
                let x = f1(&args)?;
                let bad = if name == "log1p" { x <= -1.0 } else { x <= 0.0 };
                if bad {
                    return math_domain();
                }
                Ok(Value::Float(match name {
                    "log10" => x.log10(),
                    "log2" => x.log2(),
                    _ => x.ln_1p(),
                }))
            }
            "floor" | "ceil" | "trunc" => {
                argc(1)?;
                match num(&args[0]) {
                    Some(Num::I(i)) => Ok(Value::Int(i)),
                    Some(Num::F(f)) => float_to_int(match name {
                        "floor" => f.floor(),
                        "ceil" => f.ceil(),
                        _ => f.trunc(),
                    }),
                    None => type_err(format!("must be real number, not {}", args[0].type_name())),
                }
            }
            "fabs" => {
                argc(1)?;
                Ok(Value::Float(f1(&args)?.abs()))
            }
            "pow" => {
                argc(2)?;
                let x = f1(&args)?;
                let y = to_f64(&args[1], name)?;
                if x == 0.0 && y < 0.0 && y.is_finite() {
                    return math_domain();
                }
                if x < 0.0 && x.is_finite() && y.is_finite() && y.fract() != 0.0 {
                    return math_domain();
                }
                let r = x.powf(y);
                Ok(Value::Float(check_math(r, x.is_finite() && y.is_finite())?))
            }
            "fmod" => {
                argc(2)?;
                let x = f1(&args)?;
                let y = to_f64(&args[1], name)?;
                if y == 0.0 || x.is_infinite() {
                    return math_domain();
                }
                Ok(Value::Float(x % y))
            }
            "copysign" => {
                argc(2)?;
                Ok(Value::Float(f1(&args)?.copysign(to_f64(&args[1], name)?)))
            }
            "atan2" => {
                argc(2)?;
                Ok(Value::Float(f1(&args)?.atan2(to_f64(&args[1], name)?)))
            }
            "hypot" => {
                if args.len() == 2 {
                    Ok(Value::Float(f1(&args)?.hypot(to_f64(&args[1], name)?)))
                } else {
                    unsupported("math.hypot with other than 2 arguments")
                }
            }
            "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "sinh" | "cosh" | "tanh"
            | "asinh" | "acosh" | "atanh" | "degrees" | "cbrt" => {
                argc(1)?;
                let x = f1(&args)?;
                let r = match name {
                    "sin" => x.sin(),
                    "cos" => x.cos(),
                    "tan" => x.tan(),
                    "asin" => x.asin(),
                    "acos" => x.acos(),
                    "atan" => x.atan(),
                    "sinh" => x.sinh(),
                    "cosh" => x.cosh(),
                    "tanh" => x.tanh(),
                    "asinh" => x.asinh(),
                    "acosh" => x.acosh(),
                    "atanh" => x.atanh(),
                    "degrees" => x.to_degrees(),
                    _ => x.cbrt(),
                };
                if x.is_infinite() && matches!(name, "sin" | "cos" | "tan") {
                    return math_domain();
                }
                if name == "atanh" && x.abs() == 1.0 {
                    return math_domain();
                }
                Ok(Value::Float(check_math(r, x.is_finite())?))
            }
            "isnan" | "isinf" | "isfinite" => {
                argc(1)?;
                let x = f1(&args)?;
                Ok(Value::Bool(match name {
                    "isnan" => x.is_nan(),
                    "isinf" => x.is_infinite(),
                    _ => x.is_finite(),
                }))
            }
            "gcd" => {
                let mut g: i128 = 0;
                for a in &args {
                    let mut x = to_int(a, "gcd")?.abs();
                    let mut y = g;
                    while y != 0 {
                        let t = x % y;
                        x = y;
                        y = t;
                    }
                    g = x;
                }
                Ok(Value::Int(g))
            }
            "factorial" => {
                argc(1)?;
                let n = to_int(&args[0], "factorial")?;
                if n < 0 {
                    return value_err("factorial() not defined for negative values");
                }
                let mut r: i128 = 1;
                for k in 2..=n {
                    r = r.checked_mul(k).ok_or(EvalError::Unsupported(
                        "integer value beyond 128 bits".into(),
                    ))?;
                }
                Ok(Value::Int(r))
            }
            "isqrt" => {
                argc(1)?;
                let n = to_int(&args[0], "isqrt")?;
                if n < 0 {
                    return value_err("isqrt() argument must be nonnegative");
                }
                let mut r = (n as f64).sqrt() as i128;
                while r * r > n {
                    r -= 1;
                }
                while (r + 1) * (r + 1) <= n {
                    r += 1;
                }
                Ok(Value::Int(r))
            }
            other => unsupported(format!("math.{other}")),
        };
    }
    match name {
        "format_float_positional" if math => {
            argc(1)?;
            Ok(Value::Str(format_float_positional(to_f64(&args[0], name)?)))
        }
        "abs" => {
            argc(1)?;
            match num(&args[0]) {
                Some(Num::I(i)) => int_result(i.checked_abs()),
                Some(Num::F(f)) => Ok(Value::Float(f.abs())),
                None => type_err(format!(
                    "bad operand type for abs(): '{}'",
                    args[0].type_name()
                )),
            }
        }
        "int" => {
            if args.is_empty() {
                return Ok(Value::Int(0));
            }
            if args.len() > 1 {
                return unsupported("int() with a base");
            }
            match &args[0] {
                Value::Str(s) => match py_int(s) {
                    Some(PyInt::Small(i)) => Ok(Value::Int(i)),
                    Some(PyInt::Big) => big(),
                    None => value_err(format!("invalid literal for int() with base 10: {}", py_str_repr(s))),
                },
                Value::Int(i) => Ok(Value::Int(*i)),
                Value::Bool(b) => Ok(Value::Int(*b as i128)),
                Value::Float(f) => float_to_int(f.trunc()),
                v => type_err(format!("int() argument must be a string, a bytes-like object or a real number, not '{}'", v.type_name())),
            }
        }
        "float" => {
            if args.is_empty() {
                return Ok(Value::Float(0.0));
            }
            argc(1)?;
            match &args[0] {
                Value::Str(s) => match py_float(s) {
                    Some(f) => Ok(Value::Float(f)),
                    None => value_err(format!(
                        "could not convert string to float: {}",
                        py_str_repr(s)
                    )),
                },
                v => match num(v) {
                    Some(Num::I(i)) => Ok(Value::Float(i as f64)),
                    Some(Num::F(f)) => Ok(Value::Float(f)),
                    None => type_err(format!(
                        "float() argument must be a string or a real number, not '{}'",
                        v.type_name()
                    )),
                },
            }
        }
        "str" => {
            if args.is_empty() {
                return Ok(Value::Str(String::new()));
            }
            argc(1)?;
            Ok(Value::Str(args[0].py_str()))
        }
        "bool" => {
            if args.is_empty() {
                return Ok(Value::Bool(false));
            }
            argc(1)?;
            Ok(Value::Bool(args[0].truthy()))
        }
        "list" | "tuple" => {
            if args.is_empty() {
                return Ok(if name == "list" {
                    Value::List(vec![])
                } else {
                    Value::Tuple(vec![])
                });
            }
            argc(1)?;
            let v = iter_values(&args[0])?;
            Ok(if name == "list" {
                Value::List(v)
            } else {
                Value::Tuple(v)
            })
        }
        "len" => {
            argc(1)?;
            match &args[0] {
                Value::Str(s) => Ok(Value::Int(s.chars().count() as i128)),
                Value::List(v) | Value::Tuple(v) => Ok(Value::Int(v.len() as i128)),
                v => type_err(format!("object of type '{}' has no len()", v.type_name())),
            }
        }
        "round" => {
            if args.is_empty() || args.len() > 2 {
                return type_err("round() takes 1 or 2 arguments");
            }
            py_round(&args[0], args.get(1))
        }
        "min" | "max" => {
            if args.is_empty() {
                return type_err(format!("{name} expected at least 1 argument, got 0"));
            }
            min_max(args, name == "max", name)
        }
        "sum" => {
            if args.is_empty() || args.len() > 2 {
                return type_err("sum() takes 1 or 2 arguments");
            }
            let items = iter_values(&args[0])?;
            let start = args.get(1).cloned().unwrap_or(Value::Int(0));
            if matches!(start, Value::Str(_)) {
                return type_err("sum() can't sum strings [use ''.join(seq) instead]");
            }
            py_sum(items, start)
        }
        "pow" => {
            if args.len() == 2 {
                binop(BinOp::Pow, &args[0], &args[1])
            } else {
                unsupported("pow() with 3 arguments")
            }
        }
        "divmod" => {
            argc(2)?;
            let q = binop(BinOp::FloorDiv, &args[0], &args[1])?;
            let r = binop(BinOp::Mod, &args[0], &args[1])?;
            Ok(Value::Tuple(vec![q, r]))
        }
        "all" | "any" => {
            argc(1)?;
            let v = iter_values(&args[0])?;
            Ok(Value::Bool(if name == "all" {
                v.iter().all(|x| x.truthy())
            } else {
                v.iter().any(|x| x.truthy())
            }))
        }
        "sorted" => {
            argc(1)?;
            let mut v = iter_values(&args[0])?;
            let mut err = None;
            // insertion-stable merge sort using Python ordering
            v.sort_by(|a, b| match py_order(a, b) {
                Ok(Some(o)) => o,
                Ok(None) => Ordering::Equal,
                Err(e) => {
                    err.get_or_insert(e);
                    Ordering::Equal
                }
            });
            if let Some(e) = err {
                return Err(e);
            }
            Ok(Value::List(v))
        }
        "chr" => {
            argc(1)?;
            let i = to_int(&args[0], "chr")?;
            match u32::try_from(i).ok().and_then(char::from_u32) {
                Some(c) => Ok(Value::Str(c.to_string())),
                None => {
                    if (0..=0x10ffff).contains(&i) {
                        unsupported("chr() of a surrogate")
                    } else {
                        value_err("chr() arg not in range(0x110000)")
                    }
                }
            }
        }
        "ord" => {
            argc(1)?;
            match &args[0] {
                Value::Str(s) if s.chars().count() == 1 => {
                    Ok(Value::Int(s.chars().next().unwrap() as i128))
                }
                Value::Str(s) => type_err(format!(
                    "ord() expected a character, but string of length {} found",
                    s.chars().count()
                )),
                v => type_err(format!(
                    "ord() expected string of length 1, but {} found",
                    v.type_name()
                )),
            }
        }
        "hex" | "oct" | "bin" => {
            argc(1)?;
            let i = to_int(&args[0], name)?;
            let (p, body) = match name {
                "hex" => ("0x", format!("{:x}", i.unsigned_abs())),
                "oct" => ("0o", format!("{:o}", i.unsigned_abs())),
                _ => ("0b", format!("{:b}", i.unsigned_abs())),
            };
            Ok(Value::Str(format!(
                "{}{p}{body}",
                if i < 0 { "-" } else { "" }
            )))
        }
        other => unsupported(format!("builtin {other}()")),
    }
}

fn py_index(len: usize, i: i128) -> Option<usize> {
    let j = if i < 0 { i + len as i128 } else { i };
    if j < 0 || j >= len as i128 {
        None
    } else {
        Some(j as usize)
    }
}

fn split_whitespace_py(s: &str, maxsplit: i128) -> Vec<Value> {
    let mut out = Vec::new();
    let mut rest = s.trim_start_matches(super::pytext::is_py_space);
    let mut n = 0;
    while !rest.is_empty() {
        if maxsplit >= 0 && n >= maxsplit {
            out.push(Value::Str(rest.to_string()));
            return out;
        }
        let end = rest.find(super::pytext::is_py_space).unwrap_or(rest.len());
        out.push(Value::Str(rest[..end].to_string()));
        rest = rest[end..].trim_start_matches(super::pytext::is_py_space);
        n += 1;
    }
    out
}

fn call_method(obj: &Value, name: &str, args: Vec<Value>) -> R<Value> {
    let str_arg = |i: usize| -> R<String> {
        match args.get(i) {
            Some(Value::Str(s)) => Ok(s.clone()),
            Some(v) => type_err(format!("must be str, not {}", v.type_name())),
            None => type_err(format!("{name}() missing argument")),
        }
    };
    match obj {
        Value::Str(s) => match name {
            "split" | "rsplit" => {
                let sep = match args.first() {
                    None | Some(Value::None) => None,
                    Some(Value::Str(x)) => Some(x.clone()),
                    Some(v) => {
                        return type_err(format!("must be str or None, not {}", v.type_name()))
                    }
                };
                let maxsplit = match args.get(1) {
                    Some(v) => to_int(v, "maxsplit")?,
                    None => -1,
                };
                match sep {
                    None => {
                        if name == "rsplit" && maxsplit >= 0 {
                            return unsupported("str.rsplit(None, maxsplit)");
                        }
                        Ok(Value::List(split_whitespace_py(s, maxsplit)))
                    }
                    Some(sep) => {
                        if sep.is_empty() {
                            return value_err("empty separator");
                        }
                        let parts: Vec<Value> = if maxsplit < 0 {
                            s.split(sep.as_str())
                                .map(|p| Value::Str(p.to_string()))
                                .collect()
                        } else if name == "split" {
                            s.splitn(maxsplit as usize + 1, sep.as_str())
                                .map(|p| Value::Str(p.to_string()))
                                .collect()
                        } else {
                            let mut v: Vec<Value> = s
                                .rsplitn(maxsplit as usize + 1, sep.as_str())
                                .map(|p| Value::Str(p.to_string()))
                                .collect();
                            v.reverse();
                            v
                        };
                        Ok(Value::List(parts))
                    }
                }
            }
            "strip" | "lstrip" | "rstrip" => {
                let r = match args.first() {
                    None | Some(Value::None) => match name {
                        "strip" => s.trim_matches(super::pytext::is_py_space),
                        "lstrip" => s.trim_start_matches(super::pytext::is_py_space),
                        _ => s.trim_end_matches(super::pytext::is_py_space),
                    }
                    .to_string(),
                    Some(Value::Str(chars)) => {
                        let set: Vec<char> = chars.chars().collect();
                        let f = |c: char| set.contains(&c);
                        match name {
                            "strip" => s.trim_matches(f),
                            "lstrip" => s.trim_start_matches(f),
                            _ => s.trim_end_matches(f),
                        }
                        .to_string()
                    }
                    Some(v) => {
                        return type_err(format!(
                            "strip arg must be None or str, not {}",
                            v.type_name()
                        ))
                    }
                };
                Ok(Value::Str(r))
            }
            "lower" | "upper" => {
                if !s.is_ascii() {
                    return unsupported("non-ASCII case mapping");
                }
                Ok(Value::Str(if name == "lower" {
                    s.to_ascii_lowercase()
                } else {
                    s.to_ascii_uppercase()
                }))
            }
            "startswith" | "endswith" => {
                if args.len() != 1 {
                    return unsupported("startswith/endswith with start/end");
                }
                let pats: Vec<String> = match &args[0] {
                    Value::Str(p) => vec![p.clone()],
                    Value::Tuple(v) => v
                        .iter()
                        .map(|x| match x {
                            Value::Str(p) => Ok(p.clone()),
                            o => type_err(format!(
                                "tuple for {name} must only contain str, not {}",
                                o.type_name()
                            )),
                        })
                        .collect::<R<_>>()?,
                    v => {
                        return type_err(format!(
                            "{name} first arg must be str or a tuple of str, not {}",
                            v.type_name()
                        ))
                    }
                };
                Ok(Value::Bool(pats.iter().any(|p| {
                    if name == "startswith" {
                        s.starts_with(p.as_str())
                    } else {
                        s.ends_with(p.as_str())
                    }
                })))
            }
            "replace" => {
                if args.len() != 2 {
                    return unsupported("str.replace with count");
                }
                Ok(Value::Str(s.replace(str_arg(0)?.as_str(), &str_arg(1)?)))
            }
            "find" | "index" | "rfind" | "rindex" | "count" => {
                if args.len() != 1 {
                    return unsupported(format!("str.{name} with start/end"));
                }
                if !s.is_ascii() {
                    return unsupported("str index arithmetic on non-ASCII text");
                }
                let sub = str_arg(0)?;
                if name == "count" {
                    if sub.is_empty() {
                        return Ok(Value::Int(s.chars().count() as i128 + 1));
                    }
                    return Ok(Value::Int(s.matches(sub.as_str()).count() as i128));
                }
                let pos = if name.starts_with('r') {
                    s.rfind(sub.as_str())
                } else {
                    s.find(sub.as_str())
                };
                match pos {
                    Some(p) => Ok(Value::Int(p as i128)),
                    None if name.ends_with("find") => Ok(Value::Int(-1)),
                    None => value_err("substring not found"),
                }
            }
            "join" => {
                if args.len() != 1 {
                    return type_err("join() takes exactly one argument");
                }
                let items = iter_values(&args[0])?;
                let mut parts = Vec::new();
                for (k, it) in items.iter().enumerate() {
                    match it {
                        Value::Str(p) => parts.push(p.clone()),
                        o => {
                            return type_err(format!(
                                "sequence item {k}: expected str instance, {} found",
                                o.type_name()
                            ))
                        }
                    }
                }
                Ok(Value::Str(parts.join(s)))
            }
            "isdigit" | "isalpha" | "isalnum" | "isspace" | "islower" | "isupper" => {
                if !s.is_ascii() {
                    return unsupported("non-ASCII character classes");
                }
                let b = s.as_bytes();
                Ok(Value::Bool(match name {
                    "isdigit" => !b.is_empty() && b.iter().all(|c| c.is_ascii_digit()),
                    "isalpha" => !b.is_empty() && b.iter().all(|c| c.is_ascii_alphabetic()),
                    "isalnum" => !b.is_empty() && b.iter().all(|c| c.is_ascii_alphanumeric()),
                    "isspace" => {
                        !b.is_empty()
                            && b.iter().all(|c| {
                                matches!(
                                    c,
                                    b' ' | b'\t' | b'\n' | b'\r' | b'\x0b' | b'\x0c' | b'\x1c'
                                        ..=b'\x1f'
                                )
                            })
                    }
                    "islower" => {
                        b.iter().any(|c| c.is_ascii_lowercase())
                            && !b.iter().any(|c| c.is_ascii_uppercase())
                    }
                    _ => {
                        b.iter().any(|c| c.is_ascii_uppercase())
                            && !b.iter().any(|c| c.is_ascii_lowercase())
                    }
                }))
            }
            other => unsupported(format!("str.{other}()")),
        },
        Value::List(v) | Value::Tuple(v) => match name {
            "count" => {
                if args.len() != 1 {
                    return type_err("count() takes exactly one argument");
                }
                Ok(Value::Int(
                    v.iter().filter(|x| py_eq(x, &args[0])).count() as i128
                ))
            }
            "index" => {
                if args.len() != 1 {
                    return unsupported("list.index with start/end");
                }
                match v.iter().position(|x| py_eq(x, &args[0])) {
                    Some(p) => Ok(Value::Int(p as i128)),
                    None => value_err(format!("{} is not in list", args[0].py_repr())),
                }
            }
            other => unsupported(format!("{}.{other}()", obj.type_name())),
        },
        _ => Err(EvalError::Py(
            "AttributeError",
            format!("'{}' object has no attribute '{name}'", obj.type_name()),
        )),
    }
}

fn subscript(obj: &Value, idx: &Value) -> R<Value> {
    match (obj, idx) {
        (Value::Str(s), Value::Int(_) | Value::Bool(_)) => {
            let i = to_int(idx, "index")?;
            let chars: Vec<char> = s.chars().collect();
            match py_index(chars.len(), i) {
                Some(j) => Ok(Value::Str(chars[j].to_string())),
                None => Err(EvalError::Py(
                    "IndexError",
                    "string index out of range".into(),
                )),
            }
        }
        (Value::List(v) | Value::Tuple(v), Value::Int(_) | Value::Bool(_)) => {
            let i = to_int(idx, "index")?;
            match py_index(v.len(), i) {
                Some(j) => Ok(v[j].clone()),
                None => Err(EvalError::Py(
                    "IndexError",
                    format!("{} index out of range", obj.type_name()),
                )),
            }
        }
        (Value::Str(_) | Value::List(_) | Value::Tuple(_), _) => type_err(format!(
            "{} indices must be integers or slices, not {}",
            obj.type_name(),
            idx.type_name()
        )),
        _ => type_err(format!("'{}' object is not subscriptable", obj.type_name())),
    }
}

fn slice_bounds(len: usize, lo: Option<i128>, hi: Option<i128>, step: i128) -> Vec<usize> {
    // CPython PySlice_AdjustIndices
    let n = len as i128;
    let adj = |v: i128, lo_b: i128, hi_b: i128| -> i128 {
        let v = if v < 0 { v + n } else { v };
        v.clamp(lo_b, hi_b)
    };
    let mut out = Vec::new();
    if step > 0 {
        let start = lo.map_or(0, |v| adj(v, 0, n));
        let stop = hi.map_or(n, |v| adj(v, 0, n));
        let mut i = start;
        while i < stop {
            out.push(i as usize);
            i += step;
        }
    } else {
        let start = lo.map_or(n - 1, |v| adj(v, -1, n - 1));
        let stop = hi.map_or(-1, |v| adj(v, -1, n - 1));
        let mut i = start;
        while i > stop {
            out.push(i as usize);
            i += step;
        }
    }
    out
}

/// Evaluate an expression.
pub fn eval(e: &Expr, scope: &Scope) -> R<Value> {
    match e {
        Expr::Int(i) => Ok(Value::Int(*i)),
        Expr::BigInt(_) => big(),
        Expr::Float(f) => Ok(Value::Float(*f)),
        Expr::Str(s) => Ok(Value::Str(s.clone())),
        Expr::Bool(b) => Ok(Value::Bool(*b)),
        Expr::NoneLit => Ok(Value::None),
        Expr::Odd(k) => unsupported(format!("{k:?} constant")),
        Expr::Name(n) => scope.lookup(n),
        Expr::List(v) => Ok(Value::List(
            v.iter().map(|x| eval(x, scope)).collect::<R<_>>()?,
        )),
        Expr::Tuple(v) => Ok(Value::Tuple(
            v.iter().map(|x| eval(x, scope)).collect::<R<_>>()?,
        )),
        Expr::Unary(op, x) => unop(*op, &eval(x, scope)?),
        Expr::Bin(a, op, b) => {
            let x = eval(a, scope)?;
            let y = eval(b, scope)?;
            binop(*op, &x, &y)
        }
        Expr::BoolOp(is_and, v) => {
            let mut last = Value::None;
            for x in v {
                last = eval(x, scope)?;
                if last.truthy() != *is_and {
                    return Ok(last);
                }
            }
            Ok(last)
        }
        Expr::Compare(first, rest) => {
            let mut left = eval(first, scope)?;
            for (op, rhs) in rest {
                let right = eval(rhs, scope)?;
                if !compare(*op, &left, &right)? {
                    return Ok(Value::Bool(false));
                }
                left = right;
            }
            Ok(Value::Bool(true))
        }
        Expr::IfExp(test, body, orelse) => {
            if eval(test, scope)?.truthy() {
                eval(body, scope)
            } else {
                eval(orelse, scope)
            }
        }
        Expr::Attr(obj, name) => {
            let o = eval(obj, scope)?;
            match o {
                Value::Str(_) | Value::List(_) | Value::Tuple(_) => {
                    unsupported(format!("bound method {name} used as a value"))
                }
                _ => Err(EvalError::Py(
                    "AttributeError",
                    format!("'{}' object has no attribute '{name}'", o.type_name()),
                )),
            }
        }
        Expr::Call(func, args, kw) => {
            if !kw.is_empty() {
                return unsupported("keyword arguments");
            }
            if let Expr::Attr(obj, name) = func.as_ref() {
                let o = eval(obj, scope)?;
                let argv = args.iter().map(|x| eval(x, scope)).collect::<R<Vec<_>>>()?;
                return call_method(&o, name, argv);
            }
            let f = eval(func, scope)?;
            let argv = args.iter().map(|x| eval(x, scope)).collect::<R<Vec<_>>>()?;
            match f {
                Value::Func(name) => call_builtin(&name, argv, scope.env),
                other => type_err(format!("'{}' object is not callable", other.type_name())),
            }
        }
        Expr::Subscript(obj, idx) => {
            let o = eval(obj, scope)?;
            if let Expr::Slice(lo, hi, st) = idx.as_ref() {
                let get = |x: &Option<Box<Expr>>| -> R<Option<i128>> {
                    match x {
                        None => Ok(None),
                        Some(e) => match eval(e, scope)? {
                            Value::None => Ok(None),
                            v => Ok(Some(to_int(&v, "slice index")?)),
                        },
                    }
                };
                let (lo, hi, st) = (get(lo)?, get(hi)?, get(st)?.unwrap_or(1));
                if st == 0 {
                    return value_err("slice step cannot be zero");
                }
                return match &o {
                    Value::Str(s) => {
                        let chars: Vec<char> = s.chars().collect();
                        Ok(Value::Str(
                            slice_bounds(chars.len(), lo, hi, st)
                                .into_iter()
                                .map(|i| chars[i])
                                .collect(),
                        ))
                    }
                    Value::List(v) => Ok(Value::List(
                        slice_bounds(v.len(), lo, hi, st)
                            .into_iter()
                            .map(|i| v[i].clone())
                            .collect(),
                    )),
                    Value::Tuple(v) => Ok(Value::Tuple(
                        slice_bounds(v.len(), lo, hi, st)
                            .into_iter()
                            .map(|i| v[i].clone())
                            .collect(),
                    )),
                    _ => type_err(format!("'{}' object is not subscriptable", o.type_name())),
                };
            }
            let i = eval(idx, scope)?;
            subscript(&o, &i)
        }
        Expr::Slice(..) => unsupported("slice outside subscript"),
        Expr::Other(k) => unsupported(*k),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(src: &str, env: FuncEnv, vars: &[(&str, Value)]) -> R<Value> {
        let e = parse_expression(src).expect("parse");
        let vars: Vec<(String, Value)> = vars
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect();
        let f = move |n: &str| vars.iter().find(|(k, _)| k == n).map(|(_, v)| v.clone());
        eval(&e, &Scope { vars: &f, env })
    }

    #[test]
    fn parse_shapes() {
        assert!(parse_expr_statement("c2>=113").is_ok());
        assert!(parse_expr_statement("c26==-3").is_ok());
        assert!(parse_expr_statement(" c2>5").is_err()); // IndentationError
        assert!(parse_expr_statement("c2>5;").is_ok());
        assert!(parse_expr_statement("c2=5").is_err());
        assert!(parse_expr_statement("c1 c2").is_err());
        assert_eq!(
            parse_expr_statement("c1, c2").unwrap().class_name(),
            "Tuple"
        );
        assert_eq!(
            parse_expr_statement("c1[0:2]").unwrap(),
            Expr::Subscript(
                Box::new(Expr::Name("c1".into())),
                Box::new(Expr::Slice(
                    Some(Box::new(Expr::Int(0))),
                    Some(Box::new(Expr::Int(2))),
                    None
                ))
            )
        );
        assert!(parse_expr_statement("007").is_err());
        assert!(parse_expr_statement("0.07 + 1_000 + 0x_1f").is_ok());
        assert_eq!(
            parse_expr_statement("lambda x: x").unwrap().class_name(),
            "Lambda"
        );
        assert_eq!(parse_expr_statement("{1: 2}").unwrap().class_name(), "Dict");
        assert_eq!(
            parse_expr_statement("-x**2").unwrap(),
            Expr::Unary(
                UnOp::Neg,
                Box::new(Expr::Bin(
                    Box::new(Expr::Name("x".into())),
                    BinOp::Pow,
                    Box::new(Expr::Int(2))
                ))
            )
        );
    }

    #[test]
    fn filter_semantics() {
        let f = FuncEnv::Filter1;
        // int vs float exact comparison beyond 2**53
        assert_eq!(
            ev(
                "c1 > 9007199254740992.0",
                f,
                &[("c1", Value::Int(9007199254740993))]
            ),
            Ok(Value::Bool(true))
        );
        assert_eq!(
            ev("c1 >= 0.16", f, &[("c1", Value::Float(0.16))]),
            Ok(Value::Bool(true))
        );
        assert_eq!(
            ev("c1 >= 113", f, &[("c1", Value::Int(112))]),
            Ok(Value::Bool(false))
        );
        // str == number is False, ordering raises TypeError
        assert_eq!(
            ev("c1 == 0", f, &[("c1", Value::Str("x".into()))]),
            Ok(Value::Bool(false))
        );
        assert!(matches!(
            ev("c1 <= 1", f, &[("c1", Value::Str("x".into()))]),
            Err(EvalError::Py("TypeError", _))
        ));
        // NaN compares false
        assert_eq!(
            ev("c1 < 1", f, &[("c1", Value::Float(f64::NAN))]),
            Ok(Value::Bool(false))
        );
        // math functions are not defined in filtering.py
        assert_eq!(
            ev("sqrt(c1) > 1", f, &[("c1", Value::Int(4))]),
            Err(EvalError::Name("sqrt".into()))
        );
        assert_eq!(
            ev(
                "c1=='chr1' and c3-c2>=2000",
                f,
                &[
                    ("c1", Value::Str("chr1".into())),
                    ("c2", Value::Int(1)),
                    ("c3", Value::Int(3000))
                ]
            ),
            Ok(Value::Bool(true))
        );
        assert_eq!(
            ev(
                "len(c1.split(',')) < 4",
                f,
                &[("c1", Value::Str("a,b".into()))]
            ),
            Ok(Value::Bool(true))
        );
        assert_eq!(
            ev(
                "c1.split(',')[1] == '1'",
                f,
                &[("c1", Value::Str("a,1".into()))]
            ),
            Ok(Value::Bool(true))
        );
    }

    #[test]
    fn column_maker_semantics() {
        let cm = FuncEnv::ColumnMaker;
        let v = |a: i128, b: i128, c: i128| {
            vec![
                ("c9", Value::Int(a)),
                ("c10", Value::Int(b)),
                ("c20", Value::Int(c)),
            ]
        };
        let e = "((((c10-c9)/abs(c10-c9))*(c20-c9))/(abs((c10-c9)/abs(c10-c9))))+4";
        assert_eq!(ev(e, cm, &v(527, 498, 91)), Ok(Value::Float(440.0)));
        assert!(matches!(
            ev("(c10-c9)/abs(c10-c9)", cm, &v(5, 5, 0)),
            Err(EvalError::Py("ZeroDivisionError", _))
        ));
        assert_eq!(
            ev(
                "c24-c23",
                cm,
                &[("c24", Value::Int(2)), ("c23", Value::Int(5))]
            ),
            Ok(Value::Int(-3))
        );
        assert_eq!(ev("pow(2, 3)", cm, &[]), Ok(Value::Float(8.0)));
        assert_eq!(ev("pow(2, 3)", FuncEnv::Filter1, &[]), Ok(Value::Int(8)));
        assert_eq!(ev("floor(-2.5)", cm, &[]), Ok(Value::Int(-3)));
        assert_eq!(ev("round(2.5)", cm, &[]), Ok(Value::Int(2)));
        assert_eq!(ev("round(0.125, 2)", cm, &[]), Ok(Value::Float(0.12)));
        assert_eq!(ev("7 // -2", cm, &[]), Ok(Value::Int(-4)));
        assert_eq!(ev("7 % -2", cm, &[]), Ok(Value::Int(-1)));
        assert_eq!(ev("-7.5 % 2", cm, &[]), Ok(Value::Float(0.5)));
        assert_eq!(ev("sum([0.1, 0.2, 0.3])", cm, &[]), Ok(Value::Float(0.6)));
        assert!(matches!(
            ev("sqrt(-1)", cm, &[]),
            Err(EvalError::Py("ValueError", _))
        ));
        assert_eq!(ev("c99", cm, &[]), Err(EvalError::Name("c99".into())));
    }

    #[test]
    fn reprs() {
        assert_eq!(
            Value::List(vec![Value::Int(1), Value::Str("a'b".into())]).py_repr(),
            "[1, \"a'b\"]"
        );
        assert_eq!(Value::Tuple(vec![Value::Float(1.0)]).py_repr(), "(1.0,)");
        assert_eq!(Value::Bool(true).py_str(), "True");
    }
}
