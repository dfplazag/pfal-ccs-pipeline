# collection_column_join — "Column join on multiple datasets" 0.0.3

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/iuc/collection_column_join/collection_column_join/0.0.3` |
| Repository | `iuc/collection_column_join` @ `3ddd99c7efee` (hg rev 5, 2021-07-28; upstream galaxyproject/tools-iuc `tools/collection_column_join` commit `485fa52d23ca015fc2d5e03791849469ce73ef50`) |
| Local copy | `spec/galaxy-tools/iuc__collection_column_join/collection_column_join.xml`, `test-data/` (10 fixtures) |
| Requirements | conda **`coreutils=8.25`** (`sort`, `join`, `paste`, `head`, `tail`). `awk` and `sh` are not declared and come from the container (busybox/bash image). |
| Used in | 19 steps (wf2), 2 parameter sets: identical except `fill_char` |

## 1. Generated script (`identifier_column=1`, `has_header=0`, `old_col_in_header=false`)

```sh
touch header0.tmp && touch output0.tmp &&
# for element i = 0..n-1 (collection order), file F_i, identifier ID_i:
awk '{ n = split($0,arr,"<TAB>"); ctr=1; for(i=1;i<=n;i++){ if( i != 1 ){ if( ctr > 1) {printf("<TAB>")}; printf( "ID_i"); ctr++ } }; exit }' "F_i" > input_header.tmp &&
LC_ALL=C sort -t "<TAB>" -k 1 "F_i" > input_file.tmp &&
#   i == 0:
mv input_file.tmp output1.tmp && echo "#KEY" > header0.tmp &&
#   i  > 0:
LC_ALL=C join -o auto -a 1 -a 2 -1 1 -2 1 -t "<TAB>" -e "<fill_char>" output<i%2>.tmp input_file.tmp > output<(i+1)%2>.tmp &&
paste -d "<TAB>" header<i%2>.tmp input_header.tmp > header<(i+1)%2>.tmp &&
# end
cat header<n%2>.tmp output<n%2>.tmp > "<tabular_output>"
```

(`#set $delimiter = '\t'` is a Python string literal in Cheetah, so `<TAB>` is a real TAB character.)

## 2. Computation

1. **Header line** = `#KEY`, then, for each element in collection order, the element identifier repeated
   `(NF_first_line - 1)` times (one per non-key column of that file's *first line*), TAB-separated,
   ending with `\n`. `input_header.tmp` itself has no newline; `paste` adds it.
   An empty element contributes nothing, but `paste` still appends an empty field, i.e. a trailing TAB.
2. **Each file is sorted** with `LC_ALL=C sort -t TAB -k 1`. Key = from field 1 to the **end of the
   line**, then the last-resort whole-line comparison. Both are byte comparisons, so this equals
   plain byte-wise sorting of whole lines.
3. **Fold with GNU join** (C locale): `acc = sorted(F_0)`, then for i ≥ 1:
   `acc = join -o auto -a1 -a2 -e FILL acc sorted(F_i)`. The semantics are the same as in
   `tp_easyjoin_tool.md` §2:
   * full outer join on field 1, cross product for duplicate keys;
   * `-o auto` column counts come from the first line of `acc` and of `F_i`;
   * missing cells → FILL;
   * **empty cells present in the data → FILL too**;
   * output in key order. A key compares by bytes, and an empty key is smallest.
   The sort comparator (whole line) and the join comparator (field 1) agree, because TAB (0x09) sorts
   below every printable byte. Keys containing bytes < 0x09 would break this; not expected.
4. Output = header line + accumulated table. TAB separated, `\n` terminated.
   With a single element, the output is header + that file sorted bytewise.

## 3. Parameter sets used

| set | fill_char | steps |
|---|---|---|
| #1 | `0` | 204, 215, 224, 237, 238, 240, 261, 269, 328, 337, 338, 349, 402 (read-coverage / 13-mer count matrices) |
| #2 | `` (empty) | 217, 227, 262, 268, 332, 347 (MOI matrices → table_compute #3 counts non-empty cells) |

Inputs are 2-column tables, so each element contributes one data column and the header has one
identifier per element:
* steps 204/402: Grouping1 outputs (`key\tcount`).
* all others: per-sample `key\tfraction` tables. These come from table_compute #2 (`%.10f`), then
  Filter1 (`c2>=0.14` or `c2>=0.16`), then `__FILTER_EMPTY_DATASETS__`, with an optional
  filter_tabular in between.

join never reformats cells, so the fractions appear verbatim, e.g. `0.2500000000`.

## 4. Hazards

1. **Column order = collection element order.** Usually that is the filename-sorted order from
   `tp_split_on_column` (see that file). Row order = byte order of keys.
2. With `fill_char=""` the joined rows contain empty cells. Downstream table_compute treats them as NA
   (`keep_default_na=True`).
3. Duplicate keys inside one element produce cross-product rows (Grouping1 output has unique keys, so this is not expected).
4. coreutils 8.25 vs 9.5: same `sort`/`join` semantics for these options in the C locale.
5. **Empty input collection → job error.** The Cheetah template references `$i` after a `#for` loop that
   never ran, so command building fails. This was observed in the reference run: steps 237 and 240
   (inputs 230/233 were empty after `__FILTER_EMPTY_DATASETS__`) are in `error` state. The Rust/Nextflow
   port should fail or skip identically.
6. Element identifiers are printed verbatim, **including trailing spaces**. Example: steps 204/402,
   whose identifiers come from Digestor FASTA headers via split, give header cells like
   `101_…_E1_1_1 `.
7. Validated: the algorithm above reproduces all 17 non-failed reference outputs byte-for-byte.
