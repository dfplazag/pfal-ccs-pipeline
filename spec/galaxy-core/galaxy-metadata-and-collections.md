# Galaxy 26.1 dataset metadata, datatypes and collection / map-over semantics

Source: `galaxyproject/galaxy` branch `release_26.1`, commit `e6dede47eb7a1c3866d5fec1649af8214d7b1fe9`.
The relevant code is the same at tags v26.1.0, v26.1.1 and v26.1.2 (see `PROVENANCE.json`). Code quoted
below is in `upstream/` (full copies) and `upstream/galaxy-release_26.1-excerpts/` (exact line ranges).

This file covers how Galaxy's behaviour, outside the tool scripts themselves, changes what ends up in
output files. Each section ends with a **Rewrite rule**: what the Nextflow/Rust pipeline must do to get
byte-identical output.

---------------------------------------------------------------------------------------------------

## 1. When metadata is computed

* When a job is created, every output dataset is initialised with `init_meta()`. If the output declares
  `metadata_source="X"` (Filter1, cat1, trimmer, tp_easyjoin, column_maker, …), the metadata is
  copied from input X instead (`tools/actions/__init__.py` L669-677).
* **After every job**, `set_metadata.py::set_meta_with_tool_provided` calls
  `datatype.set_meta(dataset)` on every fixed (non-discovered) output (L128-165). For discovered
  outputs, such as `tp_split_on_column` elements, `set_meta` runs during discovery. Each
  `ChangeDatatypeAction` post-job action also re-runs `set_meta` for the new type.
  `Tabular.set_meta` documents that *"we treat 'overwrite' as always True"*.
* So `metadata_source` has **no lasting effect** on `columns` or `column_types`: these are always
  recomputed from the bytes of the output file. Only metadata keys that `set_meta` does not set
  survive from the source. For plain `tabular`, that is `column_names`, which no tool here reads.
* The model-operation tools (`__EXTRACT_DATASET__`, `__FILTER_EMPTY_DATASETS__`,
  `__RELABEL_FROM_FILE__`) run no job. Their output HDAs are `HDA.copy()` objects: they share the
  same file and copy the metadata (`hda.metadata = self.metadata`), so the copy's `column_types` are
  the source's.

**Rewrite rule:** column metadata is a pure function of the file bytes. Compute it from the actual
input file each time a tool needs it (Filter1, column_maker `auto_col_types`, filter_tabular `skip`).

## 2. `tabular` metadata: `columns`, `column_types`, `comment_lines`, `data_lines`

Algorithm: `Tabular.set_meta` (`upstream/galaxy-release_26.1/lib/galaxy/datatypes/tabular.py`, class
`Tabular`), called with `skip=None` and `max_data_lines=100000`.

```
types  = []          # per column: None | "int" | "float" | "list" | "str"
first  = []          # types guessed from physical line 1 (only if line 1 is a data line)
data_lines = comment_lines = 0
for i, raw in enumerate(lines):                  # Python text mode, universal newlines (\n, \r\n, \r)
    line = raw.rstrip("\r\n")
    if line == "" or line.startswith("#"):       # blank or '#'-lines are "comments": never typed
        comment_lines += 1
    else:
        data_lines += 1
        for k, field in enumerate(line.split("\t")):
            if k >= len(types): types.append(None)
            t = guess(field)
            if rank(t) > rank(types[k]): types[k] = t      # rank: None < int < float < list < str
        if i == 0:                                # physical line 1 is a data line:
            first = types; types = [None]*len(first)      # use it only as a fallback ("header")
    if data_lines >= 100000:                      # stop after 100,000 data lines
        if not at EOF: data_lines = comment_lines = None
        break
# finalise
if len(first) > len(types): types += first[len(types):]
for k in range(len(types)):
    if types[k] is None:
        types[k] = first[k] if k < len(first) and first[k] else "str"
columns = len(types)            # = max #fields over data lines (incl. line 1)
```

`guess(field)` returns the first predicate that holds, in this order:

| type    | predicate (Python semantics)                                                                                                                          |
|---------|-------------------------------------------------------------------------------------------------------------------------------------------------------|
| `int`   | `"_" not in f` and `int(f)` succeeds. Surrounding whitespace, a leading `+`/`-` and Unicode decimal digits are allowed; `"1.0"`, `"1e3"` and `"0x10"` fail. |
| `float` | `"_" not in f` and `float(f)` succeeds (`"1e3"`, `".5"`, `"inf"`, `"nan"`, `" 1.5 "`), **or** `f.strip().lower() == "na"`                              |
| `list`  | `"," in f`                                                                                                                                            |
| `str`   | `f != ""`                                                                                                                                             |
| `None`  | `f == ""` (an empty cell gives no information)                                                                                                         |

Consequences you must reproduce:

1. A column's type is the **most general** type seen in any data line except physical line 1:
   str > list > float > int. One `"1.5"` among integers makes the column `float`. One `"x"` makes it `str`.
2. **Physical line 1 is ignored for typing** whenever a later data line gives that column a type. It is
   used only as a fallback for columns that are empty or missing in every other line. A file with only one
   data line takes its types from that line.
   - This is why a header-less file whose first row is more general than the rest can end up with the
     cast **failing on line 1** in Filter1. Example: line 1 has `c24=0.5`, all other lines are integers,
     so the type is `int` and `int("0.5")` raises, so Filter1 drops line 1 as "invalid".
3. Only the first 100,000 *data* lines are typed. A non-conforming value after that never changes the type.
4. `"NA"`/`"na"` counts as `float` for typing, but `float("NA")` raises at use time. Filter1 drops such
   lines as invalid.
5. An empty file (or one with only blank/`#` lines) gets `column_types = []` and `columns = 0`. On the
   command line this renders as `""` and `0`.
6. `comment_lines` counts blank and `#` lines. filter_tabular uses it only for a `skip` filter with an
   empty count, which no step here uses.

How a tool sees it: `${input.metadata.column_types}` renders through
`ColumnTypesParameter.to_string` = `",".join(types)`, for example `str,int`. `${input.metadata.columns}`
renders as `str(columns)`. Users: Filter1, column_maker (`--column-types`, `auto_col_types` is `on` in all
10 Add_a_column1 steps), filter_tabular (`comment_lines`).

**Rewrite rule:** implement `infer_column_types(bytes) -> Vec<Type>` exactly as above, in the Rust CLI.
Use the Python `int()`/`float()` grammars, including whitespace stripping, `inf`/`nan`, and the
"line 1 is a fallback" rule. Share it between the Filter1 and column_maker implementations.

## 3. `fasta`, `fastqsanger` and other datatypes

* **Where the datatype (extension) comes from.**
  - `format="fasta"` / `format="tabular"`: fixed (tab2fasta, revseq, transeq, mafft, filter_by_fasta_ids,
    Digestor, fastq_to_fasta → `fasta`; Grouping1, mergeCols1, filter_tabular, fasta2tab, blastn,
    table_compute, collection_column_join → `tabular`).
  - `format_source="X"`: the ext of input X. For a `multiple="true"` input, the first dataset.
    (Filter1 ← input, cat1 ← input1, trimmer ← input1, tp_easyjoin ← infile1, tp_cat ← inputs,
    tp_sorted_uniq ← infile, addValue/column_maker ← input, collapse_dataset ← input_list.)
    Legacy `format="input"` (bg_uniq) also takes the first data input's ext.
  - Discovered collection elements (`tp_split_on_column`): the ext comes from the file suffix captured by
    `__name_and_ext__`. That suffix is `$infile.ext`, so here it is always `tabular`.
  - Model operations copy the ext of the element they copy.
  - Workflow inputs keep the ext they were uploaded with. The `.ga` `format` list on `data_input` steps
    (wf2 steps 2-4, 6-8 = `fasta`) only restricts which datasets can be selected; it does not convert.
  - `ChangeDatatypeAction` PJAs override the ext after the job. wf2 has 29 of them: steps 16, 17 and 78-103
    → `tabular`, step 384 → `fasta`. Each is a no-op on bytes: the ext was already that type.
* **Implicit conversion.** If an input's ext is not the accepted format or a subclass of it, Galaxy
  inserts a hidden converter job. `scripts/build_dag.py` checks every connection against the accepted
  formats: **there are no implicit conversions in either workflow.** Subclass facts used:
  `tabular ⊂ txt ⊂ data`, `fasta ⊂ txt`, `fastqsanger ⊂ fastq ⊂ txt`.
* **Metadata of `fasta`** (`Fasta.set_meta`): `sequences` = number of lines starting with `>`, and
  `data_lines` = number of non-empty lines. rbc_mafft reads `$input.metadata.sequences` in its command.
* **Metadata of `fastqsanger`** (`BaseFastq.set_meta`): `sequences` and `data_lines`. They are counted
  only when the file is at most `max_optional_metadata_filesize` (otherwise `None`). No tool here reads them.
* No tool in these workflows changes its bytes based on fasta/fastq metadata, except mafft through
  `sequences`.

**Rewrite rule:** carry an `ext` tag with every channel item, using the table in `dag.json`
(`outputs[].ext`). Only `tabular` needs metadata recomputed (§2), plus `sequences` for mafft.

## 4. Map-over (implicit iteration): when it happens

Implementation: `workflow/modules.py::_find_collections_to_match` (excerpt L731-830), then
`model/dataset_collections/matching.py`. For each connected input whose replacement is a collection:

| param kind                                                     | connected value                     | result                                                                                                  |
|----------------------------------------------------------------|-------------------------------------|---------------------------------------------------------------------------------------------------------|
| `type="data"` (single)                                         | any collection                      | **map over the whole collection**: one job per leaf dataset                                              |
| `type="data" multiple="true"`                                  | `list`                              | **direct match**: one job gets the whole list (a *reduction*)                                            |
| `type="data" multiple="true"`                                  | `list:list`                         | map over the outer `list`; each job gets one inner list                                                  |
| `type="data" multiple="true"`                                  | several connections                 | one job; datasets in connection order (§7)                                                               |
| `type="data_collection" collection_type="T1,T2"`               | collection of type Ti               | direct match                                                                                             |
| `type="data_collection"`                                       | `list:Ti`                           | map over the outer `list`                                                                                |

Param kinds for the tools in these workflows (from the XMLs):

* single data: Filter1, Grouping1, cat1 (input1 and each `queries_N|input2`), trimmer, tp_easyjoin,
  filter_tabular, addValue, mergeCols1, tab2fasta, revseq, transeq, fasta2tab, blastn, tp_split_on_column,
  tp_sorted_uniq, column_maker, table_compute, iqtree, iedb_api, Digestor, bg_uniq, filter_by_fasta_ids,
  fastq_to_fasta. rbc_mafft is single data too, because every step uses `input.mapping = implicit`.
* `multiple="true"`: **collapse_dataset `input_list`** (note: *not* a `data_collection` param),
  collection_column_join `input_tabular`, tp_cat `inputs`.
* `data_collection`: `__EXTRACT_DATASET__` (list, paired, paired_or_unpaired, record),
  `__FILTER_EMPTY_DATASETS__` (list, list:paired), `__RELABEL_FROM_FILE__` (any type).

In these two workflows all collections are flat `list`s (no `list:list` ever occurs). Every map-over is
1-D, with exactly one mapped input per step, so there is no linked/dot-product matching. That gives:
wf1 = 2 map-over steps and 1 reduction; wf2 = 35 map-over steps and 28 reductions
(9 collapse_dataset + 19 collection_column_join). See `dag-summary.md`.

**Rewrite rule:** a step that maps over is a per-element process. Emit `(element_identifier, file)`
tuples and keep the element order (§5). A reduction step must receive the list **in collection order**.
In Nextflow, use `toSortedList` with the stored element index, never `collect()`, whose arrival order is
nondeterministic.

## 5. Element identifiers and element order

* A `DatasetCollection`'s `elements` are ordered by `element_index`
  (`model/__init__.py` L7574-7578). All iteration (Cheetah loops over a `multiple` param, model
  operations, map-over slicing) uses this order.
* **Map-over output**: the implicit output collection takes its structure from the mapped input
  (`MatchingCollections.structure`, `Tree.for_dataset_collection`). Output element *i* has the **same
  identifier and the same position** as input element *i*. If several inputs were linked, the structure
  comes from the input whose *name sorts first* (`for input_key, to_match in sorted(...)`), and elements are
  paired **by position, not by identifier**. No step here has linked inputs.
  `RenameDatasetAction` on a mapped step renames the HDCA only, never element identifiers. Element HDA
  *names* come from the tool's output label template (for example "Filter on data 12"). They are not the
  identifiers, and no tool here prints them.
* **Inside a job**: `$f.element_identifier` is the DCE identifier when the dataset arrived through a
  collection (map-over slice, or element of a `multiple` param fed a list). For a plain dataset it is the
  **HDA name** (`wrappers.py` L423-430). For a step with a `RenameDatasetAction`, that name is the PJA's
  `newname`. It is not sanitised: raw characters are pasted into the Cheetah template.
  Users here: collapse_dataset (prepends it), collection_column_join (header cells), Digestor (input
  filename only), filter_tabular (stored, not printed).
* **`tp_split_on_column` 0.6** (`discover_datasets pattern="__name_and_ext__" directory="tmp_out"`):
  - each distinct value *v* of the split column becomes a file `tmp_out/<v>.tabular` (lines appended in
    input order);
  - pattern `(?P<name>.*)\.(?P<ext>[^\.]+)?` (`re.match`), so identifier = everything before the **last**
    `.`, and ext = `tabular`. A value `a.b` gives identifier `a.b`;
  - **order = Python `sorted()` of the file *names* `"<v>.tabular"`** (`DatasetCollector.sort`, default
    `sort_by="filename"`, lexical). That is a code-point (byte, for ASCII/UTF-8) sort of `v + ".tabular"`,
    **not** of `v`. Because `.` (0x2E) sits between `-` (0x2D) and `_` (0x5F)/letters:
    `S1-2` < `S1` < `S1_2` < `a.b` < `a` (`"a.b.tabular" < "a.tabular"`); also `10` < `2`, and
    uppercase < lowercase.
  - The discovered element HDA name = the identifier.
* **`__FILTER_EMPTY_DATASETS__`**: keeps the surviving elements with the same identifiers in the same
  relative order (it iterates `elements`, inserting into an ordered dict).
* **`__RELABEL_FROM_FILE__`**: keeps the **input collection order**. Only identifiers change. The mapping
  file's line order does not matter.
* **`__EXTRACT_DATASET__`**: returns a plain dataset whose HDA name = the element identifier. wf2 then
  renames it through a PJA (for example `msp2_Sizevar_blast_ICF_IT_hits`).
* **collapse_dataset 5.1.0** (`add_name=true, place_name=same_multiple, one_header=false`, used in all
  10 steps): for each element in collection order it runs
  `awk '{print "<id>\t"$0} END { if (NR == 0 && NF == 0) { print "<id>\t" } }'`. Effects:
  - every line, including blank lines, becomes `<id>\t<line>\n`. awk adds a final newline if missing;
    `\r` is kept;
  - **an empty element still produces one line `"<id>\t\n"`**;
  - output = concatenation in element order, with ext = first element's ext.
* **wf1 input list order** is whatever order the `fastq_collection_postLIMA` list had in the Galaxy
  history. It is preserved through relabel → fastq_to_fasta → fasta2tab → collapse, and it **is visible
  in the bytes of `collapsed_collection_wf1`**. Grouping1 re-sorts afterwards, so later outputs do not
  depend on it.

**Rewrite rule:** keep `(index, identifier)` with every element. Define the split order as
`sort_by_bytes(value + "." + ext)`. Pass identifiers verbatim to collapse and collection_column_join.
The wf1 input order must be supplied explicitly (a samplesheet whose row order is the Galaxy list order).

## 6. Dataset states, empty datasets and failure propagation

* A job that exits 0 with an empty output gives an `ok` dataset of 0 bytes. Filter1's `stop_err` calls
  `sys.exit()`, so it **exits 0**: an "invalid condition" or "not tabular" error gives an ok, empty
  dataset (the message goes to the dataset info). Grouping1, trimmer and cat1 exit non-zero on error, and
  the job fails.
* `__FILTER_EMPTY_DATASETS__` (both 1.0.0 and 1.1.0) has `require_dataset_ok=True`: **every** input
  element must be `ok`, otherwise the step cannot run. An element is "empty" iff the file has 0 bytes (or is
  a compressed archive that decompresses to 0 bytes). A file holding just `"\n"` is *not* empty.
* `__EXTRACT_DATASET__` with `by_identifier` raises `RequestParameterInvalidException` if the identifier
  is absent. That fails the workflow invocation at scheduling time, with no partial output. For wf2 steps
  78-103, the 26 primer/oligo names (§ `dag-summary.md`) must all appear as values of blast column 1
  (`qseqid`).
* Mapping over an empty list makes an empty list with no jobs. Feeding an empty list to collapse_dataset
  makes the Cheetah command `( ) > out`, a bash syntax error, so the job fails. collection_column_join
  references the undefined `$i`, so the job fails. Not verified on a live server; treat
  "all samples filtered out" as a failure condition.

## 7. Ordering of multi-source inputs

* Repeat blocks (`cat1` `queries_N|input2`, `table_compute` `tables_N|input`) are rendered in **numeric
  index order**. The `.ga` dict keys sort lexicographically (`queries_0, queries_1, queries_10, …`). Use
  the numeric order, as `dag.json` does.
* A `multiple="true"` input with several connections (wf2 tp_cat steps 62-65) gets a list in
  `step.input_connections` order. That is the `.ga` list order, persisted in insertion order; the ORM
  relationship has no explicit `order_by`. `dag.json` keeps the `.ga` order.

## 8. Job environment that can change bytes

* Galaxy's default Singularity/Apptainer invocation uses `--cleanenv`
  (`tool_util/deps/singularity_util.py`, `DEFAULT_CLEANENV = True`). Biocontainer/mulled images ship no
  locale data beyond C/POSIX, so **`sort` inside Grouping1 runs in the C locale (byte order)**. This is
  inferred, not observed. Validate it against one real Grouping1 output whose keys mix case or
  punctuation.
* Python tools (Filter1 on python 3.13, trimmer on python 3.8, Grouping1 on python ≤3.7 with numpy
  1.15.4) run under the C locale. PEP 538/540 then make text I/O UTF-8. All reads use universal newlines:
  `\r\n` and a lone `\r` both end a line, and every output line is written with `\n`.
* Tool profiles ≥ 20.09 (Filter1, Grouping1 and cat1 at 24.2) run the command with `set -e`. Profile ≥ 16.04 detects
  errors by exit code. trimmer (no profile) declares `detect_errors="exit_code"`.
