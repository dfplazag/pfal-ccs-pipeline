# Add_a_column1 — "Compute on rows" (column_maker) 2.1

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/devteam/column_maker/Add_a_column1/2.1` |
| Repository | `devteam/column_maker` @ `aff5135563c6` (hg rev 10, 2024-08-22; upstream galaxyproject/tools-iuc `tools/column_maker` commit `06a92568f3409b035fd8a08725db20933d8d15e6`) |
| Local copy | `spec/galaxy-tools/devteam__column_maker/column_maker.xml`, `column_maker.py`, `test-data/` (18 fixtures) |
| Requirements | conda `python=3.12`, `numpy=2.1.0` (for `format_float_positional`) |
| Profile / errors | 23.0, `detect_errors="aggressive"`: non-zero exit, or stderr matching error/exception patterns, fails the job |
| Used in | 10 steps (wf2), 5 parameter sets |

## 1. Command line

```
python '$TOOL_DIR/column_maker.py' --column-types <T1,T2,...,Tn> [--avoid-scientific-notation] \
       --file '<expressions_file>' --fail-on-non-existent-columns --fail-on-non-computable '<input>' '<out_file1>'
```

* `<T…>` = **Galaxy metadata `column_types` of the input dataset**, comma-joined
  (`auto_col_types=true` in all steps). Each type is `int`, `float`, `list` or `str`. If the metadata is
  empty (empty dataset), `--column-types` gets no value, and the script writes an empty output and exits 0.
* `expressions_file` holds one line per expression, `EXPR;;` (append mode, no header).

## 2. Computation

1. `n = len(column_types)`. The expression is compiled as `lambda c1, …, cn: EXPR`, after a regex
   whitelist check.
2. For each input line (UTF-8, `line.rstrip('\n')`, so `\r` would be kept):
   * empty line or line starting with `#` → **dropped** from the output.
   * if `len(fields) == n`: cast each field with its type: `int(s)`, `float(s)`, `list` → `[p.strip(' ') for p in s.split(',')]`, `str`.
     A cast `ValueError` → `sys.exit` → **job fails**, for example `float('NA')`.
   * if `len(fields) != n`: the raw strings are passed. The call then fails with a wrong argument
     count, which counts as non-computable → **job fails** under `--fail-on-non-computable`.
   * evaluate `EXPR` with Python 3.12 semantics. `/` is true division and always returns a float.
     `ZeroDivisionError` → non-computable → **job fails**.
   * append the new value. **Original fields are written back verbatim** (the untouched strings).
     Only the new column is formatted:
     * `--avoid-scientific-notation` and the value is a Python `float` → `numpy.format_float_positional(v)`
       with defaults (shortest round-trip digits, positional, `trim='k'`). This **keeps a trailing
       decimal point for integral values**. Verified with numpy 2.1.0:
       `1.0 → "1."`, `-1.0 → "-1."`, `123.0 → "123."`, `0.5 → "0.5"`, `1e-07 → "0.0000001"`,
       `1e16 → "10000000000000000."`, `-0.0 → "-0."`, `inf → "inf"`, `nan → "nan"`.
     * otherwise → `str(v)`: ints → decimal digits; floats → Python repr (`12.0`, `0.1`, `1e-05`, `1e+16`); bools → `True`/`False`.
   * write `'\t'.join(fields) + '\n'`.
3. Empty input → empty output.

### Galaxy column-type metadata (needed for `--column-types`)

The column types are re-detected by Galaxy (`Tabular.set_meta`, identical in releases 24.2 and 25.0) on
the *content* of the input dataset once its producing job has finished:

```
types = []                     # per column: None|'int'|'float'|'list'|'str'
first_line_types = []
data_lines = 0
for i, line in enumerate(lines):           # line.rstrip('\r\n')
    if not line or line.startswith('#'): continue          # comment/blank
    data_lines += 1
    for k, field in enumerate(line.split('\t')):
        if k >= len(types): types.append(None)
        g = guess(field)                     # first of int, float, list, str that accepts the field; '' -> None
        if overrules(g, types[k]): types[k] = g     # generality order str > list > float > int
    if i == 0:                               # the FIRST physical line, only if it is a data line
        first_line_types = types; types = [None]*len(types)   # first line treated as a potential header
    if data_lines >= 100000: break           # MAX_DATA_LINES
pad types with first_line_types[len(types):]; replace None with first_line_types[k] or 'str'
guess: int  = '_' not in s and Python int(s) succeeds  (so ' 12', '+3', '-0' count as int)
       float= '_' not in s and (Python float(s) succeeds or s.strip().lower()=='na')
       list = ',' in s
       str  = s != ''
```

So the type of column k is the most general type seen in data lines 2…N (up to 100000 data lines). The
first line is used only for columns that are empty or absent in all other lines.
**Hazard:** a column detected as `float` because it contains `NA` makes column_maker crash on `float('NA')`.

## 3. Parameter sets used

| set | expression | avoid sci | steps | typical output value |
|---|---|---|---|---|
| #1 | `((((c10-c9)/abs(c10-c9))*(c20-c9))/(abs((c10-c9)/abs(c10-c9))))+4` | yes | 127 | float with an integral value → `"<n>."`, e.g. `"523."` |
| #2 | same with `+1` | yes | 130, 132 | `"<n>."` |
| #3 | `(c10-c9)/abs(c10-c9)` | yes | 131, 134, 136 | `"1."` or `"-1."` |
| #4 | `(c21-c20)/abs(c21-c20)` | yes | 135, 138, 140 | `"1."` or `"-1."` |
| #5 | `c24-c23` | **no** | 293 | int → `"-3"`. If either column was typed `float`, the output becomes `"-3.0"`. |

Inputs: easyjoin set #3 output (step 121), cat1 outputs (126, 128), chained column_maker outputs, and a
blastn output (290). In the joined BLAST tables c9/c10 = sstart/send of the first hit and c20/c21 =
sstart/send of the second. All are integers, so the arithmetic is exact. Note that in #1/#2 the sign
factor is `±1.0`, which makes the result a float.

Reference check: all 10 steps reproduce byte-for-byte. Columns 24–26 of the joined msp2 table show
`437.`, `-1.`, `1.`. `validation/conform_reference.py` contains a stdlib port of
`format_float_positional`, fuzz-tested against numpy on 60,008 values with 0 mismatches.

## 4. Hazards / Rust notes

1. **Float formatting.** Reproduce `format_float_positional` as: shortest round-trip digits (Rust `{}`
   Display for f64 gives the same digits and never uses an exponent), then append `.` if there is no `.`
   (and the value is finite). Map NaN to `nan`, not Rust's `NaN`.
   For `str(float)`, implement Python repr: switch to exponent form when exp10 < -4 or ≥ 16, with an
   exponent of at least 2 digits and an explicit sign.
2. **Type metadata dependence** (#5 int vs float formatting; crashes on `NA`). The Rust CLI must compute
   Galaxy's `column_types` for the input, or take them as an argument computed with the same algorithm.
3. **Fail-fast semantics.** Equal coordinates (`c10 == c9`) → ZeroDivisionError → the whole step fails
   in Galaxy. A ragged line → failure.
4. `#` and empty lines vanish from the output.
5. Python int arithmetic has no overflow. i64 is sufficient for BLAST coordinates.
