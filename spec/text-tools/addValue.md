# addValue — "Add column to an existing dataset" 1.0.1

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/devteam/add_value/addValue/1.0.1` |
| Repository | `devteam/add_value` @ `023f0a3760b3` (hg rev 4, 2023-09-29; upstream tools-devteam `tools/add_value` commit `4066016ffafd7918ba9826db4f3c6fb41315e942`) |
| Local copy | `spec/galaxy-tools/devteam__add_value/fixedValueColumn.xml`, `fixedValueColumn.pl` |
| Requirements | conda `perl=5.26` |
| Used in | 7 steps, 2 parameter sets |

## 1. Command line

```
perl $TOOL_DIR/fixedValueColumn.pl "<input>" "<out_file1>" "<exp>" "<iterate>"
```

## 2. Computation (fixedValueColumn.pl)

```
numeric = (exp =~ /^\d+$/);  i = numeric ? exp : 0
for each input line ($_ read with <DATA>, newline-terminated except possibly the last):
    chop              # removes the LAST CHARACTER, whatever it is
    iterate == "no":  print "$_\t$exp\n"
    iterate == "yes": print numeric ? "$_\t$i\n" : "$_\t$exp-$i\n";  i++
```

* `chop` removes exactly one character. Normally that is `\n`. A `\r` from CRLF input stays, ending up
  before the new TAB. **If the last line has no trailing `\n`, its last real character is deleted.**
  Upstream producers (filter_tabular, bg_uniq/sort) always end with `\n`, so this does not happen here.
  A port should still mirror it.
* Comment and empty lines are **not** skipped: an empty line `\n` becomes `\t<value>\n`.
* Output: TAB + value + `\n` on every line. Empty input → empty output.
* Counter (`iterate=yes`): starts at 0 for a non-numeric `exp`, or at `int(exp)` for a numeric one, and
  increments per line, including empty lines.

## 3. Parameter sets used

| set | exp | iterate | steps | resulting new column |
|---|---|---|---|---|
| #1 | `_` | no | 12, 13 | `_` on every line |
| #2 | `` (empty string) | yes | 288, 292, 369, 370, 371 | `-0`, `-1`, `-2`, … The empty exp is non-numeric, so the value is `"" . "-" . i`. |

Set #2 numbers the lines of `bg_uniq` outputs (steps 284, 289, 366, 367, 368). The number attached to each
unique sequence therefore depends on the **sort order produced by bg_uniq**, which is locale-dependent
(see `bg_uniq.md`).

## 4. Hazards

* `-0`, `-1`… The leading hyphen is intended: the column is later concatenated into FASTA headers by
  mergeCols.
* Galaxy's default text sanitizer does not alter `_` or the empty string.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

All 7 reference outputs reproduce byte-for-byte, including `-0`, `-1`, … numbering on the C-ordered bg_uniq outputs.
