# Filter1: "Filter data on any column using simple expressions" (built-in)

* Pinned in `.ga`: **1.1.1** (33 steps, all in wf2). The server has 1.1.1 (`tools/stats/filtering.xml`,
  profile 24.2, `python 3.13`). 1.1.0 (`filtering_1_1_0.xml`) is also loaded. Both run the **same**
  `filtering.py`; they differ only in the requirement/profile.
* Upstream: `upstream/galaxy-release_26.1/tools/stats/filtering.{xml,py}` (commit e6dede47).
* Parameter sets: `Filter1.params.json` (15 distinct conditions, `header_lines` is always 0).

## Command

```
python filtering.py '$input' '$out_file1' '$inputs' ${input.metadata.columns} "${input.metadata.column_types}" $header_lines
```

* `$inputs` is a JSON config file holding the tool state. `cond` is read from it as `inputs["cond"]`,
  so the value is not shell-quoted. The legacy escapes `__lt__ __le__ __eq__ __ne__ __gt__ __ge__ __sq__ __dq__ __ob__ __cb__`
  are turned back into `< <= == != > >= ' " [ ]`.
* `columns` and `column_types` come from Galaxy metadata, computed from the input file
  (`galaxy-metadata-and-collections.md` §2). **This is the key to byte identity.**
* Output: `format_source=input`, `metadata_source=input`. The output keeps the input's ext; its metadata
  is recomputed after the job.

## Algorithm (exact)

1. `argv[4]` must parse as an int, and `argv[5]` (the column_types string) must be non-empty. Otherwise:
   `stop_err("Data does not appear to be tabular…")`. `stop_err` = write stderr + **`sys.exit()` (exit code 0)**.
   This happens for an empty input (`column_types=[]` → `""`). **The output file is never opened**, so
   Galaxy keeps its pre-created 0-byte file (`job_execution/setup.py::compute_outputs` creates output
   paths with `open(path, "ab")`): the job is ok and the output is empty.
2. Safety checks, all `stop_err` (exit 0, empty output if they fire):
   * operands after removing operator tokens must not equal a module-level name;
   * `check_expression`: a single `Expr` whose AST nodes are in the whitelist; names must be `c<digits>`
     or whitelisted functions; only whitelisted calls and attributes are allowed.
   All 15 conditions used pass (`cN op number`).
3. `used_cols` = all integers N in matches of `c(\d)+` in the condition text. `largest = max(used_cols)`.
   For col 1..largest, the column type is `in_column_types[col-1]`.
   **If `largest > len(column_types)`, this raises `IndexError` outside any try, giving exit 1 and a failed
   job** (for example `c26==…` on a file whose widest line has fewer than 26 columns).
4. Generated code, for `c2>=113` with types `str,int`:
   ```
   c1, c2, = line.split('\t')[:2]
   c1, c2 = c1, int(c2)            # only *used* columns are cast; others stay str
   if c2>=113: keep
   ```
   The cast function is the metadata type name: `int`, `float`, `str` or `list` (`list("ab")` → `['a','b']`).
5. Loop over `enumerate(open(in_fname))`: Python text mode, UTF-8, **universal newlines**:
   * `total_lines += 1`; `line = line.rstrip('\r\n')`
   * if `i < header_lines`: write `line + "\n"` (kept without evaluation). Always 0 here.
   * elif `line == ""` or `line.startswith('#')`: **dropped** (`skipped_lines += 1`), never written.
   * else `try:` unpack, cast, evaluate; if true write `line + "\n"`.
     `except Exception`: **dropped** (`invalid_lines += 1`; the first one is remembered for the message).
     Exceptions that cause this:
     - fewer than `largest` tab-separated fields (unpack `ValueError`);
     - a failed cast: `int("0.5")`, `int("")`, `float("NA")`, `float("")`, …;
     - Python 3 `TypeError` for ordering comparisons between str/list and a number, for example `"abc" > 0`.
       Note that `==`/`!=` between str and number do **not** raise: they evaluate to False/True, so the line
       is dropped (or kept) silently as *valid*.
6. Output = the kept lines, in input order, each terminated by `\n`. CRLF becomes LF, and a missing final
   newline is added. A lone `\r` inside a line splits it in two (universal newlines).
7. stdout (Galaxy puts this in the dataset *info*, **not in the file**):
   ```
   Filtering with <cond>, 
   kept %4.2f%% of %d valid lines (%d total lines).
   Skipped %d invalid line(s) starting at line #%d: "<line>"
   Skipped %i comment (starting with #) or blank line(s)
   ```
   valid = total − skipped (comment/blank). If valid == 0, it prints
   `Possible invalid filter condition "<cond>" or non-existent column referenced…`.
8. If the whole `exec` raises (only possible for errors outside the per-line try, such as a UTF-8 decode
   error while iterating): it closes the output, which keeps the lines written so far, then `stop_err(str(e))` (exit 0).

## Python semantics for the conditions used

All 15 conditions have the shape `c<N> <op> <number>`, with op ∈ {`>=`, `>`, `<`, `<=`, `==`} and an int
or float literal (unary minus allowed: `c26==-3`). For a cell value `v` and metadata type `T` of column N:

| T       | cast             | result                                                                                                                                 |
|---------|------------------|----------------------------------------------------------------------------------------------------------------------------------------|
| `int`   | Python `int(v)`  | exact integer compare. `int` vs float literal (`c2>=0.16`) is an exact real comparison. Cast fails (invalid → dropped) if `v` is not an int literal |
| `float` | `float(v)`       | IEEE double compare. `nan` compares false. `inf` works                                                                                   |
| `str`   | `v`              | `==`: False (dropped, valid). `!=`: True. `< <= > >=`: TypeError (dropped, invalid)                                                     |
| `list`  | `list(v)`        | same as `str`                                                                                                                          |

A column is typed `int` only if every typed cell is an int literal, so the cast normally succeeds. The
exceptions are physical line 1 (typed only as a fallback), empty cells, and lines past the first
100,000 data lines. See metadata §2. Examples relevant here:

* Filters on table_compute outputs (`c2>=0.16`, `c2>=0.14`; steps 137, 209, 211, 213, 254, 256, 258,
  326, 345, each **mapped over a per-sample list**). table_compute writes `%.10f`/`%.6f` floats with row
  names and no header row (`out_opts=["output_headers_row"]` means `index=True`, `header=False`). So
  column 2 is `float` and every line is evaluated. Each element is filtered independently, with its own
  metadata.
* Step 9 `c2>=113` on `Reads_per_sample_prefilter_wf1` (the wf1 Grouping1 output `sample\tcount`).
  Column 2 is `int`.
* Steps 139-160 and 296-301 filter column_maker (`Add_a_column1`) outputs on `c5`, `c16`, `c24`, `c25`,
  `c26`. The type of each of these columns depends on how column_maker formatted the values in *that
  file*. Use the inference algorithm. Do not assume.
* Steps 194 and 394 `c10<=1` on IEDB "Consensus" rows. Column 10 may contain non-numeric text: if any
  typed line has text there, the type is `str` and **every** line raises TypeError, giving an empty output.

## Rust implementation checklist

1. Read bytes; split lines on `\n`, `\r\n` and `\r`.
2. Compute `column_types` with the Galaxy algorithm (metadata §2) over the same input.
3. If `column_types` is empty → write an empty file and exit 0.
4. If the max referenced column > `len(column_types)` → fail (the Galaxy job errors).
5. For each line: drop blank lines and lines starting with `#`. Split on `\t`. If fewer than `largest`
   fields → drop. Cast the referenced columns with Python semantics (implement Python `int()`/`float()`
   grammars: strip whitespace incl. Unicode spaces, optional sign, `_` between digits accepted by Python
   (Galaxy typing never produces `int` for such cells, but `float`-typed casts accept `1_0.5`), `inf`,
   `nan`, `infinity`, exponent). Evaluate the comparison. Write `line\n` if true.
6. Ignore the stdout statistics (not part of the dataset).
