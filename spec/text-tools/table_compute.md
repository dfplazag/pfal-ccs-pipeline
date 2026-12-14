# table_compute — "Table Compute" 1.2.4+galaxy1

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/iuc/table_compute/table_compute/1.2.4+galaxy1` |
| Repository | `iuc/table_compute` @ `56a8da1f2243` (hg rev 6, 2025-02-14; upstream galaxyproject/tools-iuc `tools/table_compute` commit `68bec02f3dbf1d7eaaa8d7577e361f635ba14fac`) |
| Local copy | `spec/galaxy-tools/iuc__table_compute/table_compute.xml`, `scripts/table_compute.py` (v0.9.2), `scripts/safety.py`, `allowed_functions.xml`, `test-data/` |
| Requirements | conda **`pandas=1.2.4`**, **`numpy=1.19.2`**. No explicit python pin; the mulled container resolves a CPython 3.7–3.9. |
| Used in | 19 steps (16 wf2 + 3 wf1), 7 parameter sets |

## 1. Command line

```
cp '<userconf>' ./userconfig.py && cp '$TOOL_DIR/scripts/safety.py' ./safety.py &&
cp '$TOOL_DIR/scripts/table_compute.py' ./table_compute.py && python ./table_compute.py
```

All parameters reach the script through the generated `userconfig.py` (`Default` and `Data` dicts).
`table_compute.params.json` → `resolved.userconfig.*` has them per set. Common skeleton:

```python
data = pd.read_csv(file, header=H, index_col=R, keep_default_na=NARM, nrows=None,
                   skipfooter=0, skip_blank_lines=True, sep='\t')
data.columns = [c.strip() if str else c ...];  data.index = [r.strip() if str else r ...]
out_table = <operation>(data)
out_table.to_csv(outfile, sep='\t', float_format='%.<precision>f',
                 header=<'output_headers_col' in out_opts>, index=<'output_headers_row' in out_opts>,
                 [quoting=csv.QUOTE_NONE unless mode is matrixapply or multiple])
```

Note the option mapping. **`output_headers_row` controls `index=`** (writing row names).
**`output_headers_col` controls `header=`**. No step here selects `output_headers_col`, so **no step
writes a header line**.

## 2. Parameter sets used

| set | steps | read (H / R / NA) | operation | output |
|---|---|---|---|---|
| #1 | 133 | `header=None`, `index_col=0`, `keep_default_na=False` | fulltable custom `table / table.sum(0)` | index + values, `%.6f`, QUOTE_NONE |
| #2 | 206, 208, 210, 251, 253, 255, 325, 344 | same | same | index + values, `%.10f`, QUOTE_NONE |
| #3 | 221, 234, 266, 274, 336, 350 | `header=0`, `index_col=0`, **`keep_default_na=True`** (ignore_nas) | matrixapply `count`, axis 0 | Series: `colname\t<int>`, QUOTE_MINIMAL |
| #4 | 313 | `header=None`, `index_col=False`, NA off | select cols `1:35`, all rows | 35 columns, no index, `%.6f`, QUOTE_NONE |
| #5 | wf1 8 (Mean_negative) | `header=None`, `index_col=0`, NA off | matrixapply `mean`, axis 0 | values only, `%.20f`, QUOTE_MINIMAL |
| #6 | wf1 9 (SD_negative) | same | matrixapply `std` (ddof=1), axis 0 | values only, `%.20f`, QUOTE_MINIMAL |
| #7 | wf1 10 | two tables, `header=None`, `index_col=False`, NA off | multiple: `table1 + (table2 * 2)` | values only, `%.20f`, QUOTE_MINIMAL |

Data shapes in these workflows:
* #1/#2: input = Grouping1 output, 2 columns `key<TAB>count` (count = int). Index = key (string), one
  int64 column. `table.sum(0)` = column total. Output line = `key\t(count/total formatted)`.
* #3: input = collection_column_join output with header `#KEY<TAB>id1<TAB>id2…`, filler `""`. Output =
  one line per data column (sample) in header order: `<sample>\t<number of non-NA cells>`.
* #4: input = easyjoin `-v 1` output (35 msp2 columns plus padding `0` columns). It keeps the first 35 columns.
* #5/#6/#7 (wf1): input = Grouping1 counts filtered to `H2O` lines (`sample\tcount`). mean/std of the
  count column, then threshold = mean + 2·SD. Each output is a single line.

## 3. Byte-level semantics to reproduce

### 3.1 Parsing (pandas 1.2.4 C parser)
* Fields split on TAB. `"` is the default quotechar, so a field starting with `"` is parsed as quoted.
  Blank lines are skipped. Lines with **more** fields than the first data line → `ParserError` → job fails.
* Per-column dtype inference, in order:
  1. **int64**: every value matches `^\s*[+-]?\d+\s*$` (overflow → uint64 → else float/object).
  2. **float64**: every value parses with **`precise_xstrtod`** (pandas 1.2 made this the default
     converter). `inf`, `+inf`, `-inf`, `infinity` (any case) are accepted.
  3. **bool**: every value is in {True, TRUE, true, False, FALSE, false}.
  4. **object** (raw strings).
* NA handling: with `keep_default_na=False` (#1, #2, #4–#7) **no string is NA**. An empty field is the
  empty string, which makes the column object dtype. With `keep_default_na=True` (#3) these strings
  become NaN: `''`, `#N/A`, `#N/A N/A`, `#NA`, `-1.#IND`, `-1.#QNAN`, `-NaN`, `-nan`, `1.#IND`,
  `1.#QNAN`, `<NA>`, `N/A`, `NA`, `NULL`, `NaN`, `n/a`, `nan`, `null`.
* `index_col=0`: the first column becomes the index and is type-inferred the same way. Numeric-looking
  row names become ints, so `007` would print as `7`. String names are `.strip()`-ed.
* `precise_xstrtod(s)` (tokenizer.c, pandas v1.2.4). Port this exactly; it is **not** correctly rounded:
  ```
  skip ASCII whitespace; sign
  number = 0.0 (f64); exponent = 0; nd = 0; ndec = 0
  while digit: if nd < 17 { number = number*10.0 + d; nd += 1 } else { exponent += 1 }
  if '.': while nd < 17 && digit { number = number*10.0 + d; nd += 1; ndec += 1 }
          skip remaining digits;  exponent -= ndec
  if nd == 0 -> error
  if negative: number = -number
  if 'e'/'E': read optional sign and up to 17 digits as int n; exponent += ±n (if no digits, un-read the 'e')
  if exponent > 308 -> ERANGE(inf); elif exponent > 0: number *= 10^exponent
  elif exponent < -308: number = (exponent < -616) ? 0 : number / 10^(-308-exponent) / 1e308
  else: number /= 10^(-exponent)            # 10^k taken from an exact table of f64 literals 1e0..1e308
  skip trailing whitespace
  ```
  Leading zeros count toward the 17 digits. Digits beyond 17 are **truncated**, not rounded. Each
  `number*10+d` is an f64 operation, so it rounds once the value exceeds 2^53. Use plain f64 mul/add/div
  in this order, with no FMA. Example: `"0.10000000000000000555"` gives digits `0` + `1000000000000000`,
  then `1e15 / 1e16` → `0.1`.

### 3.2 Arithmetic
* #1/#2: int64 column / int64 sum → numpy true division, giving the correctly rounded f64 of
  `count/total`. The sum is exact.
* #3: `DataFrame.count(axis=0)` → int64 per column.
* #5 `mean`: `sum(float64(x_i)) / n` (pandas nanops). The sum of ints is exact below 2^53, so the result
  is the correctly rounded quotient.
* #6 `std`: `nanvar` two-pass:
  `avg = Σx/n; sq_i = (avg - x_i)**2; var = Σsq_i / (n-1); std = sqrt(var)`.
  The Σ over float64 uses numpy pairwise summation: **sequential for n < 8**. For 8 ≤ n ≤ 128, 8
  accumulators r[0..7] seeded with a[0..7] and strided by 8, then
  `((r0+r1)+(r2+r3))+((r4+r5)+(r6+r7))` plus a sequential remainder. Above that, recursive halving
  with n2 = n/2 rounded down to a multiple of 8. (numpy 1.19 most likely seeds the reduction with the
  identity 0.0; this is not verified. For n < 8 the seeding does not change the result. The number of
  water-control rows is expected to be < 8.)
  n = 1 → `n-1 = 0` → **NaN**. bottleneck is not installed in the container, so this numpy path is the one used.
* #7: re-read the #5 and #6 output files (single float column, via precise_xstrtod), then `t1 + (t2*2)`
  in f64. Rows are aligned on a RangeIndex.

### 3.3 Writing (`DataFrame/Series.to_csv`, pandas 1.2.4, Python `csv` writer)
* Separator TAB, line terminator `\n`, no header line (all sets), index per the table above.
* **float64 cells → `'%.Nf' % value`** with N = precision (6, 10 or 20) → fixed decimals, Python
  correctly-rounded printf with ties-to-even. Examples:
  `0.5` → `0.500000`; `1/3` at precision 10 → `0.3333333333`; `0.1` at precision 20 →
  `0.10000000000000000555`; `inf` → `inf`.
  Rust `format!("{:.N}", x)` matches this (exact, ties-to-even since Rust 1.67). Verify with a test.
* NaN → `''` (na_rep).
* int64 → `str(int)`. object → the string as-is. bool → `True`/`False`.
* QUOTE_NONE (#1, #2, #4): a field containing TAB, `"` or newline raises "need to escape" → **job fails**.
  A row consisting of a *single empty field* raises "single empty field record must be quoted".
* QUOTE_MINIMAL (#3, #5–#7): such fields are quoted (`"..."`, with `"` doubled). A row consisting of a
  **single empty field is written as `""`**. That is exactly what #6 writes when std is NaN.

## 4. Hazards (concrete)

Reference check (`tests/reference`, see README): §3 reproduces all 61 wf2 outputs and the 3 wf1
outputs byte-for-byte. Step 313 shows the float re-formatting of hazard 1 on real data:
`100.000` → `100.000000`, `3.17e-11` → `0.000000`, `60.0` → `60.000000`, `437.` → `437.000000`,
`-1.` → `-1.000000`. wf1 gives mean `42.12500000000000000000`, SD `35.26810578574196597401` and
threshold `112.66121157148393194802` from n = 8 controls.


1. **#4 rewrites numbers.** It is meant to just keep columns 1–35, but every column that pandas infers as
   float64 is re-printed with `%.6f`. A Rust port must run per-column type inference and reformat.
   Examples:
   * BLAST pident `98.765` → `98.765000`, and `100.000` → `100.000000`.
   * evalue `1e-150` → `0.000000`, and `0.0` → `0.000000`.
   * bitscore `1.234e+04` → `12340.000000`.
   * An int column is unchanged.
   * Any column with one non-numeric (or empty, NA disabled) value stays verbatim.
   * A column containing only `TRUE`/`false`-type words would become `True`/`False`.
   Downstream steps (318, 340…) see these reformatted values.
2. **Float parsing (#7)** must use precise_xstrtod (17-digit truncation). Otherwise `%.20f` output can
   differ in the last printed digits.
3. **`%.20f` prints far beyond double precision.** Every bit of the mean/std/threshold computation must
   match: the summation order (pairwise vs sequential), the two-pass variance, and sqrt.
4. **Single water control:** std = NaN → #6 writes `""` → #7 reads `''` (an object column, since NA is
   off) → `float + str` → TypeError → **job fails**. Zero H2O rows → empty file → `EmptyDataError` →
   failure. The port should fail identically.
5. #3 counts empty cells as NA because of `keep_default_na=True`. A literal `NA`/`nan`/`null` cell would
   also not be counted.
6. Row-name type inference (#1/#2): a numeric index is re-printed via `str(int)`, and a float index via
   the float_format. Here the keys are alphanumeric, so they are expected verbatim.
7. Python version is unpinned (3.7–3.9). That has no effect on `%`-formatting or float arithmetic.
