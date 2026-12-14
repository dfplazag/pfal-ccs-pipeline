# collapse_dataset — "Collapse Collection into single dataset in order of the collection" 5.1.0

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/nml/collapse_collections/collapse_dataset/5.1.0` |
| Repository | `nml/collapse_collections` @ `90981f86000f` (hg rev 7, 2020-08-13; planemo upload commit `a4a44618ffd955909c0d21d12d73659e9086bdb9`) |
| Local copy | `spec/galaxy-tools/nml__collapse_collections/merge.xml`, `test-data/` |
| Requirements | conda `gawk=5.1.0` |
| Used in | 10 steps (9 in wf2: 149, 216, 219, 225, 260, 264, 267, 331, 348; wf1 step 5), 1 parameter set |

## 1. Command line (only set: `one_header=false`, `add_name=true`, `place_name=same_multiple`)

```
(
  awk '{print "<id_1>\t"$0} END { if (NR == 0 && NF == 0) { print "<id_1>\t" } }' "<file_1>";
  awk '{print "<id_2>\t"$0} END { if (NR == 0 && NF == 0) { print "<id_2>\t" } }' "<file_2>";
  ...
) > <output>
```

`input_list` is a `multiple="true"` data parameter fed with a whole **list collection**. Galaxy expands
it in **collection element order**. `<id_k>` = `element_identifier` of element k, pasted literally into
the awk program text.

## 2. Computation / formatting

* For each element, in order, and each line of its file: `"<identifier>\t" + line + "\n"`. awk treats a
  final line without `\n` as a normal record and terminates it. `\r` stays.
* **Empty element file → one line `"<identifier>\t\n"`.** In the wf2 inputs this is rare, because the
  inputs pass through `__FILTER_EMPTY_DATASETS__`. Step 149's input (145) is filter_tabular output mapped
  over such a filtered collection, and could still yield an empty file.
* No header handling. Lines starting with `#` are kept.
* Identifier characters that are special inside an awk string literal (`\`, `"`) would be
  mis-rendered. Sample names here are plain `[A-Za-z0-9_-]`.

## 3. Element order (critical)

The output order equals the upstream collection order:
* wf1 step 5: the collection after `__RELABEL_FROM_FILE__` (step 2). Galaxy's relabel keeps element
  order and changes only identifiers. So the order is the original input collection order
  (`fastq_collection_postLIMA`, as uploaded/built by the user). Identifiers are the new names from the
  renaming table (`strict=false`: unmapped elements keep their old identifier).
* wf2: collections derived from `tp_split_on_column`, which are sorted by filename `"<value>.tabular"`
  (see `tp_split_on_column.md`). Order is preserved through mapping, `__FILTER_EMPTY_DATASETS__`, and
  `__EXTRACT_DATASET__`.

## 4. Hazards

Element ordering and identifiers must be passed explicitly to the Rust CLI, for example as an ordered
list of `(identifier, path)` pairs.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

All 9 wf2 reference outputs reproduce byte-for-byte, with element order taken from the `__element_identifiers.txt` files. The wf1 step cannot be checked.
