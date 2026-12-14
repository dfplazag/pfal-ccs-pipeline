# __FILTER_EMPTY_DATASETS__: "Filter empty datasets from a collection" (built-in model operation)

* Pinned in `.ga`: **1.0.0** (14 steps, wf2: 141, 212, 214, 218, 230, 231, 233, 257, 259, 263, 327,
  333, 334, 346). Galaxy 26.1 ships **both** `filter_empty_collection.xml` (1.0.0) and
  `filter_empty_collection_1.1.0.xml` (1.1.0); both are listed in `tool_conf.xml.sample`. usegalaxy.eu
  reports 1.1.0 for these steps.
* Upstream: `upstream/galaxy-release_26.1/lib/galaxy/tools/filter_empty_collection{,_1.1.0}.xml`;
  Python `FilterDatasetsTool` / `FilterEmptyDatasetsTool` in
  `upstream/galaxy-release_26.1-excerpts/lib__galaxy__tools____init__.py.L4552-L4695.txt`.
* One parameter set (`__FILTER_EMPTY_DATASETS__.params.json`): only `input` is connected.

## 1.0.0 vs 1.1.0

| aspect | 1.0.0 | 1.1.0 |
|---|---|---|
| inputs | `input` (data_collection `list,list:paired`) | same, plus optional `replacement` (data) |
| Python class | `FilterEmptyDatasetsTool` | **same class** |
| behaviour with `replacement` unset | drop empty elements | **identical** |
| behaviour with `replacement` set | n/a | empty `list` elements are replaced by a copy of `replacement` (keeping the identifier and position); error for `list:paired` |

The `.ga` state has no `replacement` key, and `incoming.get("replacement")` returns None, so **the
outputs are identical** whichever version ran. The only other differences are help text, description and
a macro import.

## Semantics (exact)

It runs no job: it executes at scheduling time (`ModelOperationToolAction`).

1. **Readiness**: `require_terminal_states=True` and `require_dataset_ok=True` (FilterEmptyDatasetsTool
   overrides the parent's False). Every element of the input collection must be in state **ok**. If any
   element is new, queued or running (`ToolInputsNotReadyException`), the step waits. A paused element
   also raises "not ready", so the step waits forever. An errored element raises
   `ToolInputsNotOKException` and the step fails.
2. `elements` = `input.collection.elements`, in `element_index` order. Allowed collection types:
   `list`, `list:paired` (plus `sample_sheet[:paired]`). A deeper collection would map over its outer
   levels.
3. For a `list`: element *e* is **kept** iff `element_is_valid(e)`:
   ```
   if hda.has_data():                      # not new and file_size > 0
       fh = get_fileobj_raw(path, "rb")    # transparently gunzips/bunzips/unzips
       if len(fh.read(1)): return True
   return False
   ```
   So **empty = 0 bytes** (or a compressed file that expands to 0 bytes). A file containing only `\n`,
   only a header, or only whitespace is **kept**.
   For `list:paired`, a pair is kept only if both members are non-empty.
4. Kept elements are copied (`hda.copy(copy_tags=…)`; same file, ext and metadata) under the **same
   identifiers, in the original relative order**. They go into a new collection of the same type
   (`type_source=input`, `format_source=input`). The new datasets are hidden. `propagate_hda_tags=False`.
5. If nothing survives, the result is an **empty list**. See `galaxy-metadata-and-collections.md` §6 for
   what happens downstream.

## Use in wf2

Every instance filters a per-sample list just after a mapped `Filter1` (coverage threshold) or a mapped
`filter_tabular` (regex). A sample whose filtered table has **no rows** (0 bytes; Filter1 writes nothing
when no line passes) disappears from the list. The survivors feed collapse_dataset /
collection_column_join (reductions) or further map-over steps.

## Rust / Nextflow

`filter(list) = [ (id, f) for (id, f) in list if size(f) > 0 ]`, keeping order and identifiers.
(Decompress-first only matters for compressed inputs, and there are none here.)
