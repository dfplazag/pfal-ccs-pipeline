# __RELABEL_FROM_FILE__: "Relabel identifiers of collection elements from a file" (built-in model operation)

* Pinned: **1.1.0** (wf1 step 2). The server has 1.1.0 (`lib/galaxy/tools/relabel_from_file.xml`). Since the
  2024-10 change ("Enhance relabel_from_file to work with any column pair", which added
  `tabular_extended` while keeping 1.1.0 compatibility), the mode used here has the same logic.
* Upstream: `upstream/galaxy-release_26.1/lib/galaxy/tools/relabel_from_file.xml`;
  `RelabelFromFileTool` in `upstream/galaxy-release_26.1-excerpts/lib__galaxy__tools____init__.py.L4968-L5050.txt`.
* Parameters (`__RELABEL_FROM_FILE__.params.json`): `how.how_select = "tabular"`, `how.strict = false`;
  `input` ← wf1 step 0 (`fastq_collection_postLIMA`, a `list`); `how|labels` ← wf1 step 1
  (`Sample_renaming_tab_C1_oldnames_C2_newnames`, format `tabular`).

## Semantics (exact, mode `tabular`, strict=false)

It runs no job: it executes at scheduling time. `require_dataset_ok=True` (the DatabaseOperationTool
default), so every input element and the labels dataset must be ok.

1. Read the labels file: `fh.readlines(10_000_000)` (text, UTF-8; lines up to roughly 10 MB in total;
   non-UTF-8 is an error).
2. `strict` is false, so the line count is not checked.
3. For each line `i` (1-based): `cols = line.strip().split("\t")`. `strip()` removes **all** leading and
   trailing whitespace, including the newline, CR and spaces.
   **`len(cols)` must be exactly 2, otherwise the step fails** with "Relabel mapping file contains N
   columns on line i, but 2 are required". This applies to *every* line: a blank line, a trailing empty
   line (a final `"\n\n"`), a header row with three columns, or a 3-column row all **fail** the
   invocation. A header row with exactly two columns is accepted and treated as a mapping.
   `map[cols[0]] = cols[1]`. A later duplicate of the same old name overwrites the earlier one.
4. For each element of the input collection **in collection order**:
   `new = map.get(old_identifier, old_identifier)` (strict=false keeps unmapped identifiers unchanged).
   Then `new = new.strip()`. It must match `^[\w\- \.,]+$` (Unicode word characters, `-`, space, `.`, `,`),
   otherwise the step fails with "Invalid new collection identifier". It must also be unique in the result
   ("appears twice" error).
5. Output: a new collection of the same type (`list`) whose elements are copies of the original datasets
   (same files, ext and metadata), **in the original order**, with the new identifiers. The order of the
   mapping file is irrelevant. Unused mapping rows are ignored.

## Consequences for the rewrite

* The sample identifiers used everywhere downstream in wf1 (collapse_dataset `same_multiple` prefixes,
  Grouping1 keys and therefore wf2's sample names) are the **new** labels. Galaxy applies `strip()` to
  them, and only the characters `[\w\- .,]` are allowed.
* The order of the output list = the order of the input list = the Galaxy history collection order. You
  must supply it explicitly; it is visible in `collapsed_collection_wf1`.
* Validate the mapping file exactly like Galaxy does: every line has 2 tab-separated fields after
  `strip()`, there are no blank lines, and the new labels are unique and valid. Galaxy would refuse
  anything else.
