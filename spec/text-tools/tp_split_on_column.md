# tp_split_on_column — "Split by group" 0.6

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/bgruening/split_file_on_column/tp_split_on_column/0.6` |
| Repository | `bgruening/split_file_on_column` @ `ff2a81aa3f08` (hg rev 6, 2022-07-19; upstream bgruening/galaxytools `tools/text_processing/split_file_on_column` commit `6a2deb2f38472a2845123bd54e73b6bd115b3a0b`) |
| Local copy | `spec/galaxy-tools/bgruening__split_file_on_column/split_file_on_column.xml`, `test-data/` |
| Requirements | conda `gawk=5.1.0` |
| Used in | 14 steps, 4 parameter sets (all `include_header=false`) |

## 1. Command line (`include_header=false`, the only form used)

```
mkdir tmp_out && awk -F'\t' '{print >> "tmp_out/"$<column>".<ext>" }' '<infile>'
```

`<ext>` = Galaxy extension of the input dataset. Every input here is `tabular`: blastn output,
fasta2tab, filter_tabular, mergeCols, table_compute, and easyjoin (whose format comes from infile1, a
mergeCols output).

## 2. Computation

* For each input line, with `FS = TAB`: append the line (`$0` + `\n`) to the file `tmp_out/<value of column N>.tabular`.
  Line content is unchanged. A final line without `\n` gets one. `\r` stays part of the line.
* A line with fewer than N fields has an empty value, so it goes to `tmp_out/.tabular`. See hazards.
* Within each output file, lines keep input order.

## 3. Galaxy collection assembly (part of the observable output)

`<discover_datasets pattern="__name_and_ext__" directory="tmp_out"/>` inside a `list` collection:
* pattern `(?P<name>.*)\.(?P<ext>[^\.]+)?`, applied with `re.match` to each filename. The element
  identifier is everything before the **last** `.`, and the extension is `tabular`.
* **Element order = Python `sorted()` of the *filenames*** (Galaxy default `sort_by="filename"`,
  `sort_comp="lexical"`). It is **not** sorted by identifier and **not** in first-seen order.
  Because `.tabular` is part of the sort key, `A-B.tabular` (0x2D) sorts **before** `A.tabular`
  (0x2E) even though `A` < `A-B`. Likewise `S10.tabular` < `S2.tabular`.
  For byte-identical downstream outputs (collapse_dataset, collection_column_join column order), sort by
  the full filename string `<value>.tabular` with code-point (byte) order.
* Empty input → empty collection.

## 4. Parameter sets used

| set | column | steps (input) |
|---|---|---|
| #1 | 1 | 74, 75, 76 (blastn outputs → split by query/oligo), 195, 395 (fasta2tab of Digestor peptides) |
| #2 | 3 | 125 (csp seqs by sample) |
| #3 | 28 | 197, 200, 203, 318 (by sample) |
| #4 | 2 | 242, 245, 248, 341 (by sample after size-variant thresholding) |

## 5. Hazards

1. **Collection ordering** as above. This is the most important thing to replicate.
2. A value containing `/` makes awk fail ("can't redirect"), and then the job fails. An empty value
   gives a file `.tabular` with an empty identifier, which Galaxy would reject or mis-handle. Neither is
   expected with this data. A Rust port should error in both cases.
3. Values containing `.` are fine. The identifier keeps everything up to the last `.`.
4. **Trailing spaces are kept** in values, filenames and element identifiers. Steps 195/395 split
   fasta2tab output of Digestor FASTA headers that end in a space, giving identifiers such as
   `101_Nyamisati_1999_Tanzania_lib12_Plate2_E1_1_1 `. The space (0x20) also takes part in the
   filename sort.
5. Validated: element content and order match the reference for all 14 steps.
