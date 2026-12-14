# DAG summary of the two Galaxy workflows

Machine-readable graph: `dag.json`, regenerated with `python3 -I scripts/build_dag.py <PROJ>`.
Per step it lists: id, label, tool id/version, built-in or toolshed (with changeset), stripped tool state,
PJAs, input connections in **command order** (source step + output name + source collection type and
ext), map-over decision (collection type, mapped input, identifier source), reductions, and outputs
(name, dataset or collection, collection type, ext). For the semantics see
`galaxy-metadata-and-collections.md`.

## Counts

| | wf1 `wf1_msp2_genotyping_renaming_cov_threshold` | wf2 `Fast_complete_wf2_msp2_csp_msp1_glurp_v3_FPR0_001` |
|---|---|---|
| steps | 11 | 403 |
| inputs | 2 (1 `list` collection of fastqsanger, 1 tabular) | 9 datasets (2 tabular from wf1, 7 fasta) |
| tool steps | 9 (2 built-in, 7 toolshed) | 394 (97 built-in, 297 toolshed) |
| built-in steps | `__RELABEL_FROM_FILE__` 1, `Grouping1` 1 | `Filter1` 33, `__EXTRACT_DATASET__` 26, `__FILTER_EMPTY_DATASETS__` 14, `cat1` 12, `Grouping1` 11, `trimmer` 1 |
| connections (edges) | 11 | 480 |
| max depth (edges on longest input→sink path) | 8 (1→2→3→4→5→6→7→8→10) | 90 (1→9→10→11→19→…→395→399→402; full path below) |
| sink steps | 1 (step 10 `Sample_read_cov_threshold`) | 31 |
| map-over steps | 2 (3 fastq_to_fasta, 4 fasta2tab) | 35 (Grouping1 11, table_compute 9, Filter1 9, filter_tabular 6) |
| reductions (list → 1 dataset) | 1 (5 collapse_dataset) | 28 (collapse_dataset 9, collection_column_join 19) |
| collection producers (not mapped) | 1 (2 relabel) | 28 (tp_split_on_column 14, `__FILTER_EMPTY_DATASETS__` 14) |
| collection → dataset extraction | 0 | 26 (`__EXTRACT_DATASET__` by identifier) |
| collection types seen | `list` only | `list` only (never nested; all map-overs are 1-D with a single mapped input, so nothing is linked) |
| implicit datatype conversions | none | none |
| PJAs | 5 Rename | 391 Rename, 29 ChangeDatatype (no-op on bytes), 4 Hide |

wf2 critical path (91 steps): 1, 9, 10, 11, 19, 29, 45, 57, 63, 67, 74, 83, 118, 126, 130, 134, 138, 142, 146, 150,
154, 158, 162, 167, 172, 177, 181, 186, 191, 196, 200, 205, 208, 211, 214, 219, 228, 235, 241, 245, 250, 253,
256, 259, 264, 270, 275, 279, 283, 287, 290, 293, 301, 304, 308, 313, 318, 322, 325, 326, 327, 331, 335, 339,
340, 341, 343, 344, 345, 346, 348, 351, 353, 355, 357, 358, 359, 360, 361, 362, 363, 367, 370, 373, 376, 379,
384, 390, 395, 399, 402.

wf2 sinks: 175, 194, 204, 215, 224, 237, 238, 240, 261, 269, 280, 286, 309, 317, 321, 323, 324, 328, 337, 338,
349, 356, 364, 381, 387, 388, 394, 398, 400, 401, 402.

## Collection flow (every collection in both workflows)

M = map-over (per-element job), C = model operation on the whole collection, R = reduction.

**wf1**: input 0 `fastq_collection_postLIMA` (list) → 2 relabel (C, identifiers become sample names, order
kept) → 3 fastq_to_fasta (M) → 4 fasta2tab (M) → 5 collapse_dataset `same_multiple` (R) → dataset
`collapsed_collection_wf1` → 6 Grouping1 (count reads per sample, sorted) → 7 filter_tabular (`H2O`
rows) → 8 mean, 9 SD → 10 `table1 + table2*2` = read-count threshold.

**wf2**: collections come only from `tp_split_on_column` (14 steps). Each is a `list` whose identifiers
are the values of the split column, ordered by `sorted("<value>.tabular")`.

| split step (label) | split column → identifiers | downstream (M/C/R) |
|---|---|---|
| 74 msp2_Blastres_split_by_oligo | c1 = blast qseqid (oligo) | 78-95 extract by id (C) |
| 75 glurp_Blastres_split_by_oligo | c1 oligo | 96-97 extract (C) |
| 76 msp1_Blastres_split_by_oligo | c1 oligo | 98-103 extract (C) |
| 125 splits_csp_seqs_by_sample | c3 sample | 129 Grouping1 M → 133 table_compute M → 137 Filter1 `c2>=0.16` M → 141 filter-empty C → 145 filter_tabular M → 149 collapse R |
| 195 csp_split_by_all_protvars_in_lib | c1 protein variant | 199 Grouping1 M → 204 collection_column_join R |
| 197 glurp_split_by_sample_r2 | c28 sample | 202 M → 206 M → 209 Filter1 `c2>=0.14` M → 212 C → 215 R, 216 R, 217 R |
| 200 msp2_split_by_sample | c28 sample | 205 M → 208 M → 211 Filter1 `c2>=0.14` M → 214 C → 219 R |
| 203 msp1_split_by_sample_r2 | c28 sample | 207 M → 210 M → 213 Filter1 `c2>=0.14` M → 218 C → 224 R, 225 R, 227 R; 222/223/226 filter_tabular M → 230/231/233 C → 237/238/240 R |
| 242 glurp_split_by_sample_postsizevar… | c2 sample | 247 M → 251 M → 254 Filter1 `c2>=0.16` M → 257 C → 260 R, 261 R, 262 R |
| 245 msp2_split_by_sample_postsizevar… | c2 sample | 250 M → 253 M → 256 Filter1 `c2>=0.16` M → 259 C → 264 R |
| 248 msp1_split_by_sample_postsizevar… | c2 sample | 252 M → 255 M → 258 Filter1 `c2>=0.16` M → 263 C → 267 R, 268 R, 269 R |
| 318 msp2_split_by_sample_r2 | c28 sample | 322 M → 325 M → 326 Filter1 `c2>=0.14` M → 327 C → 328 R, 331 R, 332 R; 329/330 filter_tabular M → 333/334 C → 337/338 R |
| 341 msp2_split_by_sample_postsizevar…_r2 | c2 sample | 343 M → 344 M → 345 Filter1 `c2>=0.16` M → 346 C → 347 R, 348 R, 349 R |
| 395 msp2_split_by_all_protvars_in_lib | c1 protein variant | 399 Grouping1 M → 402 collection_column_join R |

All 35 wf2 map-over steps: Grouping1 129, 199, 202, 205, 207, 247, 250, 252, 322, 343, 399;
table_compute 133, 206, 208, 210, 251, 253, 255, 325, 344; Filter1 137, 209, 211, 213, 254, 256, 258, 326,
345; filter_tabular 145, 222, 223, 226, 329, 330.

Byte-relevant consequences:

* The identifiers of the reduction inputs are sample names (or protein-variant / oligo names) taken
  from the split column. collapse_dataset writes them as column 1, and collection_column_join writes them
  as header cells. Their **order is the split order** (byte sort of `value + ".tabular"`), with emptied
  samples removed by `__FILTER_EMPTY_DATASETS__`.
* Each mapped Filter1/Grouping1 sees one element file. Galaxy metadata (`column_types`) is computed
  **per element**.

## Steps whose parameters are dataset-specific

| wf | step | tool | parameter | why it is dataset-specific |
|---|---|---|---|---|
| wf2 | **9** `Sample_cov_thresholding` | Filter1 1.1.1 | `cond = "c2>=113"` on `Reads_per_sample_prefilter_wf1` (wf1 step 6 output `sample\tread_count`) | 113 is the read-count threshold that wf1 step 10 (`Sample_read_cov_threshold` = mean + 2·SD of the read counts of the `H2O` water-control samples) produced for **this sequencing run**. It was typed in by hand, not connected. Only samples with ≥ 113 reads go on to wf2 (step 10 joins them with `collapsed_collection_wf1`). For byte-identical replay keep `c2>=113`; for a new run, set it from wf1's output. Column 2 is typed `int` by Galaxy metadata, so the comparison is an integer compare. |
| wf2 | **11** `removes_trash_from_seqname` | filter_tabular 3.3.1 | 4 `replace` filters on column 2: regex `m64204e_230211_145125/` → `""`, then `/ccs` → `""`, `/fwd` → `""`, `/rev` → `""` | `m64204e_230211_145125` is the **PacBio movie name** (instrument m64204e, run 2023-02-11 14:51:25) prefixed to every CCS read name. It only matches reads from this run; for another run the prefix stays in the read names and changes every downstream identifier. The other three patterns are generic. They are applied as regexes (`re.sub`) but contain no regex metacharacters (`/` and `_` are literal). |
| wf1 | 7 | filter_tabular 3.3.1 | regex `H2O`, `include_find` | depends on the sample-naming convention of the renaming table (water controls contain `H2O`) |
| wf1 | 1 (input) | — | `Sample_renaming_tab_C1_oldnames_C2_newnames` | run-specific barcode → sample mapping; sets all sample identifiers |
| wf2 | 78-103 | `__EXTRACT_DATASET__` | 26 oligo identifiers (ICF_IT, …, RO33R) | assay-specific: they must equal FASTA ids of the oligo inputs, and every one must have ≥ 1 blast hit, or the invocation fails |

Method constants (not run-specific, but tuning parameters): coverage thresholds `c2>=0.14` (size
variants) and `c2>=0.16` (sequence variants) on per-sample relative abundances (FPR 0.001 in the
workflow name); primer/flank regexes in filter_tabular steps 16-19, 32-39 and 104; Filter1 `c10<=1`
(IEDB consensus percentile rank, steps 194/394); `c26==±1/2/3` length-difference filters (296-301).

## Things the rewrite must reproduce (cross-reference)

1. Filter1 casts columns with Galaxy-inferred `column_types` (most general type over all data lines;
   line 1 only as a fallback; first 100k data lines). See `Filter1.md` and metadata §2.
2. Grouping1 output order = GNU `sort` order in (most likely) the C locale. See `Grouping1.md`.
3. Collection order: split = byte-sorted filenames; relabel/filter-empty/map-over preserve order;
   reductions consume in collection order. See metadata §5.
4. collapse_dataset prints `<identifier>\t` on every line, and a lone `<identifier>\t` line for an empty
   element.
5. cat1 is raw `cat` in numeric repeat order. trimmer drops blank lines.
6. `__EXTRACT_DATASET__` must fail hard on a missing identifier. `__FILTER_EMPTY_DATASETS__` removes only
   0-byte elements.
