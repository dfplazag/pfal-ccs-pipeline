# mergeCols1 — "Merge Columns together" 1.0.2

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/devteam/merge_cols/mergeCols1/1.0.2` |
| Repository | `devteam/merge_cols` @ `dd40b1e9eebe` (hg rev 2, 2020-06-03; upstream tools-devteam `tools/merge_cols` commit `dc2e3b631f515e905d5645baa4fb49df8e8cc0d5`) |
| Local copy | `spec/galaxy-tools/devteam__merge_cols/mergeCols.xml`, `mergeCols.py` |
| Requirements | conda `python=3.7` (legacy `interpreter="python"` → `python $TOOL_DIR/mergeCols.py`) |
| Used in | 36 steps, 11 parameter sets |

## 1. Command line

```
python $TOOL_DIR/mergeCols.py "<input1>" "<out_file1>" "<col1>" "<col2>" <col3> <col4> ...
```

## 2. Computation

```
for line in open(input1, 'r'):              # text mode, universal newlines
    line = line.rstrip('\r\n')
    if line and not line.startswith('#'):
        fields = line.split('\t')
        out = line + '\t'
        for col in cols: out += fields[int(col)-1]    # IndexError -> that column silently skipped
        print(out)                                   # '\n'
```

* The new last column is the **plain concatenation, with no separator**, of the selected fields in
  argument order (col1, col2, then the repeat columns). Original columns are untouched.
* **Empty lines and lines starting with `#` are dropped** from the output.
* A missing column is skipped for that line, which still gets the TAB and the remaining pieces. The
  count goes to stdout only ("Skipped N invalid lines").
* Each output line ends with `\n`. Empty input → empty output.

## 3. Parameter sets used (new column = concatenation)

| set | columns (in order) | steps |
|---|---|---|
| #1 | c1 c5 c2 | 22, 23, 24, 25, 28, 29, 30, 31, 43 |
| #2 | c1 c5 c4 | 157 |
| #3 | c2 c30 c24 | 178, 181, 183 |
| #4 | c28 c30 c31 | 182, 186, 188 |
| #5 | c33 c27 c34 | 192, 196, 198 |
| #6 | c1 c4 c2 | 229, 235, 239, 271, 275, 277, 339, 353 |
| #7 | c2 c5 c32 | 243, 249 |
| #8 | c2 c5 c39 | 246, 342 |
| #9 | c1 c4 c2 c5 | 291, 295 |
| #10 | c2 c5 c4 | 375 |
| #11 | c1 c5 c2 c5 c4 | 376, 377 |

Typical use: c5 is a `_` column added by addValue or filter_tabular `append_text`, so `c1 c5 c2` builds
`<c1>_<c2>` identifiers. Set #5 rebuilds a full amplicon as fwd primer + sequence + rev primer.

## 4. Hazards

None in the arithmetic. Watch the `#`/empty-line removal. Also, text mode splits a line at a lone `\r`.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

All 36 reference outputs reproduce byte-for-byte.
