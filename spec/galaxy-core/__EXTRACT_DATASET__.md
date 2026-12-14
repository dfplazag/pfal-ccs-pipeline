# __EXTRACT_DATASET__: "Extract dataset from a collection by index or identifier" (built-in model operation)

* Pinned in `.ga`: **1.0.1** (26 steps, wf2 78-103). Galaxy 26.1 ships **only 1.0.2**
  (`lib/galaxy/tools/extract_dataset.xml`). When the exact version is missing, Galaxy's toolbox falls back
  to the available version, which is what usegalaxy.eu ran.
* Upstream: `upstream/galaxy-release_26.1/lib/galaxy/tools/extract_dataset.xml`; Python class
  `ExtractDatasetCollectionTool` in
  `upstream/galaxy-release_26.1-excerpts/lib__galaxy__tools____init__.py.L4421-L4463.txt`.
  1.0.1 for comparison: `upstream/historical/extract_dataset.xml@acec4f6de36f` and
  `upstream/historical/tools__init__.py@acec4f6de36f.ExtractDatasetCollectionTool…txt`.

## 1.0.1 → 1.0.2 differences

| aspect | 1.0.1 | 1.0.2 (server) |
|---|---|---|
| accepted `collection_type` | `list,paired` | `list,paired,paired_or_unpaired,record` |
| `first` on a collection with no dataset elements | `AttributeError` (unhandled) | `RequestParameterInvalidException("Input collection has no dataset elements.")` |
| missing identifier/index error class | `MessageException` | `RequestParameterInvalidException` |
| identifier sanitizer (`invalid_char=""`, allowed `[A-Za-z0-9_\-#]`) | same | same |
| selection logic, copy semantics, output name | same | same |

**For a flat `list` input, as in wf2, the two versions behave identically.**

## Semantics

It runs no job: it executes in the Galaxy server at workflow-scheduling time (`ModelOperationToolAction`).

* Input: one `list` collection. Every use in wf2 is a `tp_split_on_column` output split on blast
  column 1 (qseqid = primer/oligo name), with elements ordered by `sorted("<name>.tabular")`.
* `require_dataset_ok=False` and `require_terminal_states=False`: element states are not checked.
* `which_dataset`:
  * `first` → `collection.first_dataset_element` (the first element by `element_index`, descending into
    sub-collections);
  * `by_index` → `collection.elements[int(index)]` (a Python list index, so negative values count from the
    end; out of range → error);
  * **`by_identifier`** (used in all 26 steps) → the first element whose `element_identifier == identifier`
    (exact, case-sensitive string compare). The identifier is sanitised first: characters outside
    `[A-Za-z0-9_\-#]` are **deleted**. All 26 identifiers here are already clean.
    **If no element matches → `RequestParameterInvalidException("Dataset collection has no element_identifier with key X.")`
    → the invocation fails.** There is no empty-output fallback.
* Output: `extracted.copy(copy_tags=…, new_name=element_identifier)`. It is a new visible HDA that
  **shares the same file** (byte-identical), with the same ext and the same metadata. Its name is the
  element identifier. In wf2 every one of these steps also has a `ChangeDatatypeAction → tabular`
  (no-op) and a `RenameDatasetAction` (HDA name only; no effect on bytes, and no downstream tool prints
  it).

## The 26 extractions (wf2)

| step | source split | identifier |
|---|---|---|
| 78-95 | 74 `msp2_Blastres_split_by_oligo` | ICF_IT, ICF_SD01, ICF4, ICF_ML01, ICF_GB4, ICR, ICF3, ICF2, FC27F_KE01, ICF_GN01, FC27F_Dd2, ICF_TG01, FC27R, FC27F_CD01_SN01, FC27F1, ICF1, FC27F2, FC27F_HB3 |
| 96-97 | 75 `glurp_Blastres_split_by_oligo` | GF4, GNF |
| 98-103 | 76 `msp1_Blastres_split_by_oligo` | K1F, K1R, MAD20F, MAD20R, RO33F, RO33R |

These names must be blast `qseqid`s, i.e. FASTA ids in the oligo inputs: wf2 inputs 4 `msp2_genotyping_oligos`,
2 `glurp_size_genotyping_oligos` and 3 `msp1_genotyping_oligos`. Each must have at least one blast hit,
otherwise its split file does not exist and the step fails.
Checked: all 26 are exact FASTA ids in `galaxy/reference_fastas/{genotyping_oligos_dimorphism_msp2,glurp_size_genotyping_oligos,msp1_genotyping_oligos}.fasta`
(18 + 2 + 6, so every oligo is extracted).

## Rust / Nextflow

`extract(list, id)`: find the element with an exactly equal identifier and pass its file through unchanged
(a hard error if absent). With the split implemented as files named by value, this is just
"take `<id>.tabular` from the split output; fail if missing".
