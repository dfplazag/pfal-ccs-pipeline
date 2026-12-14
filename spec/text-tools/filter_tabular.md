# filter_tabular — "Filter Tabular" 3.3.1

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/iuc/filter_tabular/filter_tabular/3.3.1` |
| Repository | `iuc/filter_tabular` @ `90f657745fea` (hg rev 15, 2024-06-27; upstream galaxyproject/tools-iuc `tools/query_tabular` commit `dd35055c76d86fe98985b5825c1751efb8208242`) |
| Local copy | `spec/galaxy-tools/iuc__filter_tabular/filter_tabular.xml`, `filter_tabular.py`, `filters.py`, `macros.xml` (other `.py` files belong to query_tabular and are not used) |
| Requirements | conda `python=3.7` (standard library only: `re`, `json`, `optparse`) |
| Used in | 58 steps (57 in wf2, 1 in wf1), 31 distinct parameter sets (`filter_tabular.params.json`) |

## 1. Command line

```
python '$TOOL_DIR/filter_tabular.py' -i '<input>' [--comment_char '#'] -j '<filter_json>' -o '<output>'
```

* `--comment_char '#'` is present when `comment_char=true`. That is all wf2 steps; wf1 step 7 has it `false`.
  The optparse option is actually declared as `--comment_char)`, with a stray parenthesis. optparse
  prefix-matching makes `--comment_char` resolve to it, so the effective value is `'#'`.
* `filter_json` is a configfile rendered from the `linefilters` repeat by the `@LINEFILTERS@` macro.
  The exact JSON per step is in `filter_tabular.params.json` → `resolved.filter_json`.

## 2. Processing model (filters.py), exact

The input is opened in **text mode** (Python 3.7, `open(path,'r')`: universal newlines, so `\r\n` and a
lone `\r` both end a line; decoded with the locale encoding, UTF-8 in practice).
Lines flow through a chain of `LineFilter` objects:

1. **Base filter**: `line.rstrip('\r\n')`.
2. **Comment filter** (if `--comment_char '#'`): `re.match('#', line)` → drop lines **starting with `#`**.
3. User filters in repeat order.

**Drop rule, important:** a filter result is kept only if it is *truthy*. Any filter that returns an
**empty string drops the line**. Consequences:
* empty input lines are always dropped (the base filter yields `''`).
* `select_columns` of a single column whose value is empty drops the row.
  A multi-column selection is never empty: at least one TAB is present.

Per-filter semantics (the `line` passed in has no line terminator):

| filter | behaviour |
|---|---|
| `regex include_find` | keep the line iff `re.search(pattern, line)` |
| `regex exclude_find` | keep iff not `re.search` |
| (`include_match`/`exclude_match`) | same with `re.match` (anchored at start); not used except by the comment filter |
| `select_columns [c…]` | `'\t'.join(fields[c-1] for c in cols)`, with `fields = line.split('\t')`. Columns may repeat or be reordered. **IndexError if a column is missing** → caught by `filter_file` → `exit('Error: …')` → exit 1 → **Galaxy job fails**. Lines already written stay in the file, but the dataset is in error state. |
| `replace` (no `add`) | `'\t'.join(re.sub(p, r, x) if j == c-1 else x for j, x in enumerate(line.split('\t')))`. Replaces **all** non-overlapping matches in that one field. Nothing happens if the column does not exist. |
| `append_text s` | `line.rstrip('\r\n') + '\t' + s` |
| `append_line_num` | `line + '\t' + str(n)`. `n` is the 1-based count of lines this filter has *received from upstream*: after earlier filters and comment removal, before its own decision. Here it is the only filter, so n = 1,2,3… over the non-empty, non-`#` lines. |

**Output:** every surviving line is re-split on TAB and written as `'\t'.join(fields) + '\n'`. Every line
gets `\n`, including the last. CR characters inside a line (other than a trailing `\r`) are preserved.
An empty input, or one where every line is filtered out, gives an empty output (0 bytes).

Python `re` (3.7) specifics that matter here:
* `re.sub(p, '', x)` with literal patterns such as `/ccs`, `/fwd`, `/rev`, `m64204e_230211_145125/`
  removes every occurrence in column 2.
* None of the patterns contain backslashes or groups, and none of the replacement strings contain
  backslashes. A Rust port can use `regex::Regex::replace_all` with `NoExpand(replacement)`.
* Greedy `.*` with leftmost-first semantics (set #16) is identical in Rust's `regex` crate.
* `$` without MULTILINE matches at the end of the string or before a final `\n`. Fields and lines never
  contain `\n`, so plain `$` is equivalent.

## 3. Parameter sets used (exact filter JSON)

| set | steps | comment | filter JSON (in order) |
|---|---|---|---|
| 1 | 11 | # | `[{"filter": "replace", "column": 2, "pattern": "m64204e_230211_145125/", "replace": ""}, {"filter": "replace", "column": 2, "pattern": "/ccs", "replace": ""}, {"filter": "replace", "column": 2, "pattern": "/fwd", "replace": ""}, {"filter": "replace", "column": 2, "pattern": "/rev", "replace": ""}]` |
| 2 | 14, 15, 20, 21, 27, 153, 173, 177, 179, 220, 228, 232, 265, 270, 273, 335, 351, 372, 373, 374 | # | `[{"filter": "append_text", "column_text": "_"}]` |
| 3 | 16 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 3]}, {"filter": "regex", "pattern": "^GTAGTATATATTTTTATAAATATTGTACAACTC", "action": "include_find"}, {"filter": "regex", "pattern": "CGTGGTTTCTACTTATTTTTACACG$", "action": "include_find"}, {"filter": "select_columns", "columns": [2, 3, 5, 4]}]` |
| 4 | 17 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 3]}, {"filter": "regex", "pattern": "^CGTGTAAAAATAAGTAGAAACCACG", "action": "include_find"}, {"filter": "regex", "pattern": "GAGTTGTACAATATTTATAAAAATATATACTAC$", "action": "include_find"}, {"filter": "select_columns", "columns": [2, 3, 5, 4]}]` |
| 5 | 18 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 3]}, {"filter": "regex", "pattern": "^AATTTCTTTATTTTTGTTACC", "action": "include_find"}, {"filter": "regex", "pattern": "GTTTTAATTTCAGCAACAC$", "action": "include_find"}, {"filter": "select_columns", "columns": [2, 3, 5, 4]}, {"filter": "append_text", "column_text": "_"}]` |
| 6 | 19 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 3]}, {"filter": "regex", "pattern": "^GTGTTGCTGAAATTAAAAC", "action": "include_find"}, {"filter": "regex", "pattern": "GGTAACAAAAATAAAGAAATT$", "action": "include_find"}, {"filter": "select_columns", "columns": [2, 3, 5, 4]}, {"filter": "append_text", "column_text": "_"}]` |
| 7 | 32 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 6, 3]}, {"filter": "regex", "pattern": "^ACATGCAAGTGTTGATTCTGAA", "action": "include_find"}, {"filter": "regex", "pattern": "CACAAGAACCCGTGGTACCT$", "action": "include_find"}, {"filter": "select_columns", "columns": [5, 6]}, {"filter": "replace", "column": 2, "pattern": "ACATGCAAGTGTTGATTCTGAA", "replace": ""}]` |
| 8 | 33 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 6, 3]}, {"filter": "regex", "pattern": "^AGGTACCACGGGTTCTTGTG", "action": "include_find"}, {"filter": "regex", "pattern": "TTCAGGATCAACACTTGCATGT$", "action": "include_find"}, {"filter": "select_columns", "columns": [5, 6]}, {"filter": "replace", "column": 2, "pattern": "TTCAGGATCAACACTTGCATGT", "replace": ""}]` |
| 9 | 34 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 6, 3]}, {"filter": "regex", "pattern": "^AGGTACCACGGGTTCTTGTG", "action": "include_find"}, {"filter": "regex", "pattern": "TTCAGAATCAACACTTGCATGT$", "action": "include_find"}, {"filter": "select_columns", "columns": [5, 6]}, {"filter": "replace", "column": 2, "pattern": "TTCAGAATCAACACTTGCATGT", "replace": ""}]` |
| 10 | 35 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 6, 3]}, {"filter": "regex", "pattern": "^ACATGCAAGTGTTGATCCTGAA", "action": "include_find"}, {"filter": "regex", "pattern": "CACAAGAACCCGTGGTACCT$", "action": "include_find"}, {"filter": "select_columns", "columns": [5, 6]}, {"filter": "replace", "column": 2, "pattern": "ACATGCAAGTGTTGATCCTGAA", "replace": ""}]` |
| 11 | 36 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 6, 3]}, {"filter": "regex", "pattern": "^CTTAAATAGTATTCTAATTCAAGTGGATC", "action": "include_find"}, {"filter": "regex", "pattern": "CAATACTGCATCTTCTAAAGCTTCT$", "action": "include_find"}, {"filter": "select_columns", "columns": [5, 6]}, {"filter": "replace", "column": 2, "pattern": "CTTAAATAGTATTCTAATTCAAGTGGATC", "replace": ""}]` |
| 12 | 37 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 6, 3]}, {"filter": "regex", "pattern": "^AGAAGCTTTAGAAGATGCAGTATTG", "action": "include_find"}, {"filter": "regex", "pattern": "GATCCACTTGAATTAGAATACTATTTAAG$", "action": "include_find"}, {"filter": "select_columns", "columns": [5, 6]}, {"filter": "replace", "column": 2, "pattern": "GATCCACTTGAATTAGAATACTATTTAAG", "replace": ""}]` |
| 13 | 38 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 6, 3]}, {"filter": "regex", "pattern": "^CTTAAATAATATTCTAATTCAAGTGGATC", "action": "include_find"}, {"filter": "regex", "pattern": "CAATACTGCATCTTCTAAAGCTTCT$", "action": "include_find"}, {"filter": "select_columns", "columns": [5, 6]}, {"filter": "replace", "column": 2, "pattern": "CTTAAATAATATTCTAATTCAAGTGGATC", "replace": ""}]` |
| 14 | 39 | # | `[{"filter": "select_columns", "columns": [3, 1, 2, 4, 6, 3]}, {"filter": "regex", "pattern": "^AGAAGCTTTAGAAGATGCAGTATTG", "action": "include_find"}, {"filter": "regex", "pattern": "GATCCACTTGAATTAGAATATTATTTAAG$", "action": "include_find"}, {"filter": "select_columns", "columns": [5, 6]}, {"filter": "replace", "column": 2, "pattern": "GATCCACTTGAATTAGAATATTATTTAAG", "replace": ""}]` |
| 15 | 40, 41, 46, 47 | # | `[{"filter": "select_columns", "columns": [1, 2, 6]}]` |
| 16 | 104 | # | `[{"filter": "replace", "column": 2, "pattern": "^CGTGTAAAAATAAGTAGAAACCACGTATAT.*ATGATGAGAAAATTAGCTATT", "replace": "ATGATGAGAAAATTAGCTATT"}, {"filter": "replace", "column": 2, "pattern": "TCCTTCTTGTTCCTTAATTAG.*GAGTTGTACAATATTTATAAAAATATATACTAC$", "replace": "TCCTTCTTGTTCCTTAATTAG"}, {"filter": "select_columns", "columns": [2, 1, 3, 4, 2]}, {"filter": "regex", "pattern": "^ATGATGAGAAAATTAGCTATT.*TCCTTCTTGTTCCTTAATTAG$", "action": "include_find"}, {"filter": "select_columns", "columns": [2, 1, 3, 4]}]` |
| 17 | 145 | # | `[{"filter": "append_line_num"}]` |
| 18 | 176 | # | `[{"filter": "regex", "pattern": "X", "action": "exclude_find"}]` |
| 19 | 187, 191, 193 | # | `[{"filter": "append_text", "column_text": "ATGAAGGTAATTAAAACATTGTCTATTATA"}, {"filter": "append_text", "column_text": "TTGTTTTATCTTTTGCCATATTCATATAA"}]` |
| 20 | 189, 389 | # | `[{"filter": "regex", "pattern": "Consensus", "action": "include_find"}]` |
| 21 | 222 | # | `[{"filter": "regex", "pattern": "RO33R", "action": "include_find"}]` |
| 22 | 223 | # | `[{"filter": "regex", "pattern": "K1R", "action": "include_find"}]` |
| 23 | 226 | # | `[{"filter": "regex", "pattern": "MAD20R", "action": "include_find"}]` |
| 24 | 280, 286 | # | `[{"filter": "select_columns", "columns": [11, 8, 9, 7, 39, 40, 37, 4]}]` |
| 25 | 281, 285 | # | `[{"filter": "select_columns", "columns": [2, 8, 37, 40]}]` |
| 26 | 329 | # | `[{"filter": "regex", "pattern": "FC27R", "action": "include_find"}]` |
| 27 | 330 | # | `[{"filter": "regex", "pattern": "ICR", "action": "include_find"}]` |
| 28 | 363 | # | `[{"filter": "select_columns", "columns": [39, 10, 2]}]` |
| 29 | 364 | # | `[{"filter": "select_columns", "columns": [1, 10, 11, 39, 40, 7, 2, 5, 6]}]` |
| 30 | 365 | # | `[{"filter": "select_columns", "columns": [39, 10, 5]}]` |
| 31 | wf1 step 7 | none | `[{"filter": "regex", "pattern": "H2O", "action": "include_find"}]` |

Notes on the patterns:
* Sets 3–14 use the "duplicate the sequence column at both ends" trick (`3,1,2,4,3` or `3,1,2,4,6,3`).
  `^PRIMER` then tests the *start* and `PRIMER$` the *end* of the sequence. The second
  `select_columns` drops the helper copies.
* Set 16: the first replace keeps everything from the **last** `ATGATGAGAAAATTAGCTATT` that follows
  the 5' UTR prefix, because greedy `.*` backtracks to the last occurrence. The second replace starts at
  the **leftmost** `TCCTTCTTGTTCCTTAATTAG` from which `.*GAG…TAC$` can match.
* Sets 20–23, 26, 27, 31 are plain substring tests anywhere in the whole TAB-joined line, not only in one
  column. For example, `ICR` also matches inside other columns.

## 4. Hazards

1. **Empty-result drop rule** (above). This is easy to miss in a port.
2. **Hard failure on missing columns** in `select_columns`. A Rust port must fail the step, not skip the
   line, to mirror Galaxy, where the job goes red and downstream steps stop.
3. **`#` lines are dropped** in all wf2 steps (`comment_char=true`), so input lines beginning with `#`
   vanish silently.
4. **Universal newlines.** A lone `\r` inside a line splits it into two lines in Python. Not expected in
   this data.
5. `append_line_num` counts after comment and empty-line removal.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

All 77 wf2 reference outputs (57 steps, incl. collection elements) and the wf1 step reproduce byte-for-byte with the semantics above.
