//! Shared numeric helpers (owner A): Galaxy column-type inference, Python/numpy/pandas number parsing
//! and formatting, a small Python-expression evaluator and a minimal pandas 1.2.4 emulation.
//!
//! * `pytext`   – Python text-mode reading (UTF-8, universal newlines), `str.strip()` whitespace.
//! * `pyparse`  – Python `int(str)` / `float(str)` grammars.
//! * `pyfmt`    – Python `repr(float)`, `'%.Nf'`, `'%g'`, numpy `format_float_positional`.
//! * `coltypes` – Galaxy `Tabular.set_meta` column-type inference (`column_types` metadata).
//! * `npsum`    – numpy pairwise summation (incl. buffered casts), two-pass variance.
//! * `pyexpr`   – Python expression tokenizer/parser/evaluator (Filter1, column_maker, table_compute).
//! * `pandas`   – pandas 1.2.4 C-parser `read_csv`, dtype inference, frame ops, `to_csv`.
//! * `gparam`   – reading Galaxy tool_state parameters as Galaxy renders them.
pub mod coltypes;
pub mod gparam;
pub mod npsum;
pub mod pandas;
pub mod pyexpr;
pub mod pyfmt;
pub mod pyparse;
pub mod pytext;
#[cfg(test)]
pub mod testutil;
