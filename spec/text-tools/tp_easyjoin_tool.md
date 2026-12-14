# tp_easyjoin_tool — "Join two files" 9.5+galaxy0

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/bgruening/text_processing/tp_easyjoin_tool/9.5+galaxy0` |
| Repository | `bgruening/text_processing` @ `6073bb457ec0` (hg rev 23, 2025-03-25; upstream bgruening/galaxytools commit `7cdafed6c6a1387395e5a869186518f129aa3132`) |
| Local copy | `spec/galaxy-tools/bgruening__text_processing/easyjoin.xml`, `easyjoin` (Perl), `sort-header` (Perl), `macros.xml` |
| Requirements | conda `coreutils=9.5` (`sort`, `join`), `perl=5.32` |
| Wrapper profile | 23.1; stdio: exit code ≠ 0 → failure; also fails if stderr matches `Error:` or `Exception:` |
| Used in | 43 steps, all in `Fast_complete_wf2…` — 10 distinct parameter sets (`tp_easyjoin_tool.params.json`) |

## 1. Command line Galaxy generates

```
cp '$TOOL_DIR/sort-header' ./ && chmod +x sort-header &&
perl '$TOOL_DIR/easyjoin' <jointype> -t $'\t' <header> -e '<empty_string_filler>' -o auto <ignore_case> -1 '<column1>' -2 '<column2>' '<infile1>' '<infile2>' > '<output>'
```

* `<jointype>`: `" "` (inner join, default), `-v 1`, `-v 2`, `-a 1`, `-a 2`, `-a 1 -a 2`, `-v 1 -v 2`.
* `<header>`: `--header` or empty. `<ignore_case>`: `-i` or empty.
* `-e` is **always** passed (default `0`).

`easyjoin` (v0.6.1, A. Gordon) then runs, with `$ENV{LANG}="C"`:

```
sort [-f] -k<c1>,<c1> --output <tmp1> -t <TAB> <infile1>        # ./sort-header instead of sort when --header
sort [-f] -k<c2>,<c2> --output <tmp2> -t <TAB> <infile2>
join [--header] [--ignore-case] -t <TAB> -1 <c1> -2 <c2> -e <filler> -o auto [-a N | -v N ...] <tmp1> <tmp2>   > output
```

`easyjoin` exits with join's exit code; the two temp files are deleted. `sort-header` (only with `--header`)
copies the first input line verbatim to the output and pipes the rest through GNU `sort` with the same
options (`--key`, `--field-separator`, `--ignore-case` long forms). No `--header` is used in these workflows.

## 2. Computation (exact semantics, coreutils 9.5, C locale)

**Locale.** easyjoin sets only `LANG=C`. `LC_ALL`/`LC_COLLATE` in the job environment would override it.
Galaxy does not set any locale variable in job scripts (checked `DEFAULT_JOB_FILE_TEMPLATE.sh`,
`command_factory.py`, release_24.2), and Singularity runs with `--cleanenv` by default. So the effective
locale is almost certainly `C`, which means byte comparison (memcmp). Reproduce with byte comparison.

**Field splitting.** `-t TAB`: every TAB separates fields, so empty fields are kept. The trailing `\n` is
not part of the last field. A `\r` before `\n` *is* part of the last field. A final line with no `\n` is
handled as if it had one.

**Sorting** (`sort -kN,N -t TAB`, C locale):
1. Primary key: the bytes of field N. A missing field (line has < N fields) counts as an empty key.
   Comparison is memcmp over min(len), then the shorter key sorts first.
   With `-f` (when `ignore_case=true`), bytes `a-z` are mapped to `A-Z` before comparing (ASCII only).
2. Ties (equal keys) are broken by the **last-resort comparison**, which compares the whole raw lines
   (memcmp, then length). `-f` does **not** apply here.
   `sort` is therefore fully deterministic: output = lines ordered by (key', whole_line).

**Joining** (`join`, C locale):
* Keys are compared like in sort. An empty key is equal to another empty key and smaller than any
  non-empty key. With `--ignore-case`, `memcasecmp` is used (ASCII case folding).
* Groups of equal keys: for each pair, every line of the file1 group is output against every line of the
  file2 group. The loop order is file1 outer, file2 inner, both in sorted order.
* **`-o auto`.** The output format is fixed from the **first line of each (sorted) file**:
  `autocount_1 = NF(first line of tmp1)` and `autocount_2 = NF(first line of tmp2)` (0 if that file is empty).
  Each output line = join field, then fields `0..autocount_1-1` of file1 except the join field, then fields
  `0..autocount_2-1` of file2 except the join field.
  Lines with more fields than autocount are **truncated**. Lines with fewer fields are **padded with the filler**.
* **Filler `-e`.** `prfield()` prints the filler for (a) missing fields, (b) all fields of the absent side
  for unpaired lines, **and (c) any EMPTY field that is present**. So with `-e '0'`, every empty cell in
  any output line becomes `0`. Example: file1 line `k\t\tx` joined with file2 `k\ty` gives `k\t0\tx\ty`.
* Join field printed: from file1's line for paired lines and `-a 1`/`-v 1` lines; from file2's line for
  `-a 2`/`-v 2` lines. With `-i`, the key keeps the **file1 spelling** in paired lines.
* `-v 1` with `-o auto`: unpaired file1 lines are printed as key, the other file1 fields, then
  `autocount_2 - 1` filler fields for the missing file2 (assuming the join field index < autocount_2).
  Step 308 depends on this (it later drops these filler columns with table_compute `select 1:35`).
* Output separator TAB. Every output line ends with `\n`.
* Order check: input is sorted by the same comparator, so the "not sorted" warning and exit status 1 do
  not happen. A Rust port must still sort with exactly this comparator. Otherwise unpaired lines are
  emitted in a different order, or would be rejected by GNU join.

**Output line order.** This is the merge order of the two sorted files: increasing key, with groups and
unpaired lines interleaved in key order.

## 3. Output formatting checklist (byte-identical)

* TAB separator, `\n` line endings, final newline always present.
* Field count per line is exactly `1 + (autocount_1-1) + (autocount_2-1)`, even for ragged input.
* Empty → filler substitution applies to *all* fields (see above).
* With empty input files:
  * inner join → empty output (0 bytes).
  * `-a 1 -a 2` with file2 empty → file1 lines (sorted). They gain no file2 columns because autocount_2 = 0.
* Galaxy does not post-process the file. Datatype comes from infile1 (format_source/metadata_source).

## 4. Parameter sets used (see `tp_easyjoin_tool.params.json` for step lists/inputs)

| set | jointype | -1 | -2 | -i | -e | steps |
|---|---|---|---|---|---|---|
| #1 | inner | 1 | 1 | no | `0` | 10 |
| #2 | inner | 1 | 3 | **yes** | `0` | 73, 163, 167, 169 |
| #3 | inner | 2 | 2 | no | `0` | 105–124 (20 BLAST-hit joins) |
| #4 | inner | 1 | 1 | **yes** | `0` | 159, 162, 164 |
| #5 | inner | 5 | 32 | no | `0` | 236, 241, 244, 340 |
| #6 | `-a 1 -a 2` | 1 | 1 | no | `NA` | 272, 278, 352 (MOI tables) |
| #7 | inner | 5 | 40 | no | `0` | 276, 279, 282, 355 |
| #8 | `-v 1` | 1 | 2 | no | `0` | 308 |
| #9 | `-a 1 -a 2` | 1 | 1 | no | `0` | 354, 356 (MOI tables chained) |
| #10 | inner | 1 | 11 | no | `0` | 362 |

`header` is false everywhere.

## 5. Reproduction hazards

1. **Locale.** If the original jobs had `LC_ALL` set to a UTF-8 locale, both the order and the pairing would
   differ, because glibc strcoll is not byte order. Examples: in C `"S10" < "S2"`, `"Z" < "_" < "a"`, and
   `"ICR" < "IT01" < "ic"`. en_US.UTF-8 orders roughly case-insensitively and ignores punctuation at the
   first level. Assume C, and confirm on one real Galaxy output: are uppercase-initial keys all before
   lowercase ones?
2. **The tie-break is part of the output order.** Duplicate keys appear in whole-line byte order. They do
   *not* keep input order, because there is no `-s`.
3. **Ignore-case sets (#2, #4).** The case-folded comparison is ASCII-only. The printed key comes from
   file1. Ties are still broken by raw-byte whole-line comparison.
4. **Empty-field → filler substitution** (for example, empty BLAST columns become `0`).
5. **`-o auto` truncation/padding** is driven by the *first line after sorting*, not the first input line.
6. MOI chains (#6 then #9): the filler differs (`NA` vs `0`), so missing values in the final MOI table
   are a mix of `NA` and `0`. Reproduce exactly.

## 6. Validation

The semantics above (C sort with whole-line tie-break, GNU join merge, `-o auto`, filler for
empty fields, `-a`/`-v`) reproduce all **43** reference outputs in `tests/reference/wf2/run1` byte-for-byte.

## 7. Test fixtures in the repo

`test-data/easyjoin1.tabular`, `easyjoin2.tabular` → `easyjoin_result1.tabular` (uses `--header`, `-a 1 -a 2`, `-e 0`).
