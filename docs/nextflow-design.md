# Nextflow pipeline: design, run instructions, known gaps

Owner: implementer C. Scope: `nextflow/` and `docker/pgt.Dockerfile`. Decisions D1-D5 are in
`docs/decisions.md`.

## 1. What is generated, and from what

`nextflow/generate.py` reads `spec/galaxy-core/dag.json` and the two pinned `.ga` files that
dag.json names. It needs the `.ga` files for `workflow_outputs`, because dag.json lists those
labels without their output names. It then writes every pipeline file. Nothing generated is
edited by hand.

```
python3 nextflow/generate.py           # regenerate
python3 nextflow/generate.py --check   # fail if the committed files differ from a fresh generation
```

| file | content |
|---|---|
| `main.nf` | Entry workflow plus sub-workflows `WF1_PART01` and `WF2_PART01..14`. Each Galaxy tool step is **one** process alias (`W<wf>_S<step>`) invoked once, in topological order: 9 + 394 = 403 tool steps (366 `pgt`, 37 bio-tool). The 11 + 9 input steps are channels in the entry workflow. |
| `modules/pgt.nf` | Generic `PGT` process: one task = one Galaxy job, run as `pgt run …` in `pgt:0.1`. |
| `modules/{blastn,emboss,mafft,iqtree,openms,iedb}.nf` | One process per bio-tool family, in the pinned BioContainers image (by digest). |
| `modules/helpers.nf` | `DETECT_READ_NAME_PREFIX` (D5). |
| `modules/galaxy.nf` | Channel helper functions that implement Galaxy dataset/collection semantics (§3). |
| `params/wf<N>_step<NNN>.json` | The step's tool state (dag.json `params`), passed as `pgt run --params`. Exactly as `tests/golden/golden.py` passes it. For bio steps there is also a `.rendered.json` with the rendered command (review only). |
| `galaxy_outputs.json` | Static list of every publishable output: wf, step, label, output, kind, ext, path. |
| `smoke_biotools.nf` | Generated smoke test: runs each bio-tool step on its reference inputs and byte-compares the result (§7). |
| `test/lib12_subset.samplesheet.csv` | The wf1 list order of the usegalaxy.eu reference run, taken from `tests/reference/wf1/run1/invocation.json`. |
| `nextflow.config` | Params, containers, resources, profiles, publishing. |

Copied in unchanged, not generated (`nextflow/bin/`, provenance in `bin/PROVENANCE.json`):
- `iedb_api-2.15.3+galaxy1/iedb_api.py` (D4). This is Tool Shed `iuc/iedb_api` rev 6 `8c6526a46319`, taken from the spec agent's hg clone. Its diff against the pinned 2.15.2 is the http→https line only; see `iedb_api.py.diff_vs_pinned_2.15.2`.
- `openms_digestor-3.1+galaxy0/fill_ctd.py`, from the pinned wrapper.
- `detect_read_name_prefix.sh`, written for this pipeline.

Why sub-workflows: a single entry-workflow body with ~400 steps exceeds the JVM's 64 KB
method limit ("Method too large"). The generator therefore groups at most 30 consecutive steps
(in topological order) into each named sub-workflow. It computes each group's `take:` and
`emit:` lists from the channel variables the group uses and defines.

## 2. Step → process mapping

- **pgt steps.** Covers every tool in `SUPPORTED` of `rust/src/tools/mod.rs`. The pipeline calls `pgt run --tool <dag 'tool'> --params params.json`, then for each input:
  - `--in NAME=FILE` for a single-dataset or mapped input;
  - `--in-list NAME=MANIFEST` for a `data_collection` or `multiple="true"` input. The manifest is `identifier<TAB>file`, one line per element in Galaxy order. Several dataset sources go in connection order, which is how tp_cat is fed.

  Outputs are `--out NAME=outputs/NAME` for datasets, or `--out-coll NAME=outputs/NAME` for collections (`__RELABEL_FROM_FILE__`, `tp_split_on_column`, `__FILTER_EMPTY_DATASETS__`). A collection output is read back from its `manifest.tsv`. Inputs are staged as `f00001`, `f00002`, … and manifests refer to these names. Every declared list input gets a manifest, even when its collection is empty, and every declared output is checked for existence after the run. This is the same argument mapping that golden.py uses.
- **Bio-tool steps.** `generate.py` renders each wrapper's Cheetah template from the step's tool state. It implements only the branches these tool states take. Every parameter that would select another branch is asserted to hold its inert value, so a changed `.ga` stops generation instead of being silently ignored. Floats render as Python `str(float)` and integers as `str(int)`, as Galaxy renders them. The rendered command lines equal those in `spec/bio-tools/*.md` except for file names:
  - blastn set A (steps 67, 69, 71) and set B (step 290);
  - revseq (6 steps), transeq (2), MAFFT (12), IQ-TREE (9), Digestor (2), IEDB (2).

  Staged names imitate Galaxy's `.dat` dataset paths (`query.dat`, `input1.dat`, …).
  - EMBOSS writes `out_file1.dat`, which is then moved.
  - MAFFT gets the `inputs.sh` configfile.
  - Digestor runs the Galaxy sequence: `Digestor -write_ctd`, then `fill_ctd.py args_json hardcoded_json`, then `Digestor -ini`. `args_json` approximates Galaxy's `<inputs data_style="paths">`: the tool state with `__current_case__` and the stale `adv_opts_cond` dropped. fill_ctd only reads CTD parameter keys.
  - IQ-TREE copies the first match of each `from_work_dir` glob, as Galaxy does. A missing file becomes an empty output.
  - IEDB writes the `entered_alleles` configfile.
  - `GALAXY_SLOTS` is exported per family with usegalaxy.eu's values (blastn 10, MAFFT 8, IQ-TREE 10, OpenMS 4). These are `params.galaxy_slots_*`, independent of `cpus`.

## 3. Channels, element order, map-over, reductions, failures

Representation (`modules/galaxy.nf`):

| Galaxy object | channel item | notes |
|---|---|---|
| dataset | `[ident, path]` | `ident` is the HDA name: the PJA rename, else the input label, else `<step>_<output>`. It is only used for Digestor's temporary input file name, never in output bytes. |
| collection (`list`) | **one** item `[[ident, path], …]` in Galaxy element order | Possibly empty. |
| map-over job | one task per element, key `idx` (Galaxy element_index), `n` (size), `ident` | |

- **Map-over (37 steps, 1-D, one mapped input each).** `mapArg` emits one job per element and combines it with the step's other single-dataset inputs. Results are regrouped with `groupKey(step, n)` + `groupTuple`, then **sorted by `idx`**. Arrival order is therefore never used, and identifiers and positions equal the input's, as in Galaxy's implicit output collections. An empty input collection gives an empty output collection with no jobs.
- **Reductions (29) and model operations.** The pipeline passes the whole collection item as a manifest. There is no `collect()` or arrival-order dependence anywhere.
- **Failures follow Galaxy semantics.** `errorStrategy 'ignore'` (default, `--fail_fast` to stop on the first error): a failed task emits nothing, so every dependant simply does not run, which matches Galaxy's paused jobs. Independent branches continue, and the run ends with exit status 0 and failed tasks listed. A map-over collection with a failed element is never emitted (incomplete `groupKey` groups are dropped). Its successful elements are still published, as Galaxy keeps them. The reference wf2 run has 5 failed jobs (steps 237, 240, 319, 320, 400) and 2 paused (323, 324). The same pattern is expected here.

## 4. Linking wf1 → wf2 (D5)

- wf2 input 0 `collapsed_collection_wf1` ← wf1 step 5 `output`; wf2 input 1 `Reads_per_sample_prefilter_wf1` ← wf1 step 6 `out_file1`.
- To run wf2 alone, use `--collapsed_collection F --reads_per_sample F --read_count_threshold N`. This skips wf1.
- wf2 inputs 2-8 come from `params.<label>`. Each defaults to `galaxy/reference_fastas/<file>`. The label→file mapping is read from `tests/reference/wf2/inputs/input_manifest.json`: every file is `<label>.fasta` except `msp2_genotyping_oligos` → `genotyping_oligos_dimorphism_msp2.fasta`.
- **wf2 step 9 `cond`.** The generator writes `params/wf2_step009.json` with `"cond": "c2>=@@READ_COUNT_THRESHOLD@@"`, after asserting the pinned value `c2>=113`. At run time `fillParams` substitutes, in this order:
  1. `params.read_count_threshold`, if given;
  2. otherwise the exact text of wf1 step 10's output, minus its final newline, which must be one tab-free line. On the test data this is `c2>=112.66121157148393194802`.
- **wf2 step 11 first regex.** `params.read_name_prefix` is used verbatim as the regex. Otherwise `DETECT_READ_NAME_PREFIX` (in `pgt:0.1`, script `bin/detect_read_name_prefix.sh`) builds it from column 2 of wf2 input 0:
  1. take the text up to and including the first `/` of each read name;
  2. keep the distinct values, `LC_ALL=C` byte-sorted;
  3. escape each one with Python 3.7+ `re.escape` rules and join them with `|`. A single movie gives exactly the `.ga` literal.

  The step fails if no read name contains `/`. On the reference input the result is `m64204e_230211_145125/`, and the filled step-11 params equal the pinned tool state byte for byte. The filled files are created with `collectFile` and stay stable under `-resume`.

## 5. wf1 input list: identifiers and order (assumption)

Identifiers are the FASTQ file names (e.g. `ERR11479068.fastq`), matching column 1 of the
renaming table. Element order is visible in the bytes of `collapsed_collection_wf1`, so it is
configurable, in this precedence:

1. `--samplesheet` CSV with header `identifier,path`. Row order is the list order; relative paths resolve against the CSV's directory.
2. `--fastq_dir DIR` (with `--fastq_glob`, default `*.{fastq,fq,fastqsanger}`) or `--fastq_dir 'glob'`, ordered by `--sample_order`:
   - `name` (default): byte/code-point order of the file names. This is the assumed order of a list built from files picked in name order. Galaxy's list builder keeps the order in which datasets are presented and lets the user reorder them, so the true order of a past run is whatever its user had.
   - `renaming_table`: order of the renaming table's column 1.

The usegalaxy.eu reference run used neither byte order nor anything automatic: it used the
renaming-table order (water controls first). `-profile test` therefore pins it with
`test/lib12_subset.samplesheet.csv`; `--sample_order renaming_table` gives the same order.

## 6. Publishing layout

The pipeline uses the Nextflow workflow-output block (`publish:` / `output {}`, `workflow.output.mode = 'copy'`),
with `outputDir = params.outdir`.

```
<outdir>/<wf>/step<NN|NNN>_<label or tool name>/<output>.<ext>                 dataset
<outdir>/<wf>/step<NN|NNN>_<label>/<output>/<identifier>.<ext> + manifest.tsv  collection
<outdir>/index.json        one record per published file:
                           wf, step, label, output, kind, identifier, element_index, rel, file
```

- Step numbers are 2 digits for wf1 and 3 for wf2. The label is sanitized; unlabelled steps use the tool name, as the reference download names do (e.g. `step02_Relabel_identifiers`). A reference file `stepNNN_<label>__<output>.<ext>` therefore maps to `<wf>/stepNNN_<label>/<output>.<ext>`.
- `manifest.tsv` is `identifier<TAB>file`, in Galaxy order. It is written only for complete collections.
- An element file is named after its identifier when that identifier is a safe and case-insensitively unique file name, else `element_<index>`.
- Published by default: every output the `.ga` marks as a workflow output (9 in wf1, 415 in wf2). `--publish_all` adds the other 20.

## 7. Containers, how to run, what was validated

Build and pull (all bio-tool images are linux/amd64-only; `containerOptions '--platform linux/amd64'` is set via label `biocontainer`):
Needs a JDK 21+, Nextflow 26.10+ and Docker on `PATH`.
```
docker build -f docker/pgt.Dockerfile -t pgt:0.1 .     # multi-stage: rust:1.85-slim-bookworm -> debian:bookworm-slim (+procps), host arch
nextflow run nextflow/main.nf -profile test             # wf1+wf2 on tests/inputs/lib12_subset -> results_test/
nextflow run nextflow/main.nf -profile test_wf2         # wf2 alone on the reference wf2 inputs, c2>=113
nextflow run nextflow/main.nf --fastq_dir DIR --renaming_table T [--read_count_threshold N] [--read_name_prefix RE] --outdir out
nextflow run nextflow/smoke_biotools.nf [--steps 67,290]   # bio-tool processes vs. reference
```
Images (digests are in `generate.py` `IMAGES`): blast 2.16.0--h66d330f_5, EMBOSS mulled …-1 (2025-07-04 rebuild, the build current at
the 2026-11 reference run), MAFFT mulled …-0, iqtree 2.4.0--h503566f_0, OpenMS mulled …-0, python 3.7--1.
Each image was pulled for amd64 and checked to contain the binaries: blastn 2.16.0+, revseq/transeq (EMBOSS 5.0.0), mafft-fftns v7.526,
IQ-TREE 2.4.0, Digestor (openms 3.1.0 h191ead1_4) + CTDopts 1.5, python 3.7.10. Each also has `bash` and `ps`.

Validation done (2026-12-13, Nextflow 26.10.7, Docker Desktop arm64 with amd64 emulation):
- `nextflow lint nextflow/` is clean (12 files).
- `-preview` succeeds for `-profile test`, `-profile test_wf2` and `--fastq_dir`. The DAG contains all 403 tool-step aliases, and `nextflow inspect` resolves the intended container for every process.
- `smoke_biotools.nf`: **24/24 outputs byte-identical** to the usegalaxy.eu reference:
  - blastn 67, 69, 71, 290;
  - revseq 42, 57-61;
  - transeq 166, 358;
  - MAFFT 170, 305, 312, 316, 381, 387, 388, 393, 396, 397;
  - Digestor 185, 384.

  MAFFT 319/320 fail as they did in Galaxy, with the same stderr. IQ-TREE 401 selects the same model (TIM3+F), topology and branch lengths as the reference, with different support values (D2). IQ-TREE 400 fails as in Galaxy ("bootstrap with less than 4 sequences").
- Plumbing test (scratch only): the generated `WF1_PART01` was driven by a **mock** pgt implementing wf1's text steps. `collapsed_collection_wf1` (42 MB) and `Reads_per_sample_prefilter` came out byte-identical to the reference, and the map-over manifests equal the reference element identifiers and order. This exercises relabel → 2 map-overs → reduction, plus publishing and index.json.
- Edge test: an empty collection through `__FILTER_EMPTY_DATASETS__`, then a map-over, then a manifest, behaves as Galaxy does (empty list, no jobs).
- The D5 fill was checked on reference data: step 9 `c2>=112.66121157148393194802`, step 11 identical to the pinned state.
- The `pgt:0.1` image builds. It compiles the current `rust/`, whose tools are still stubs.

## 8. Known gaps and risks

1. **Full pipeline not run.** pgt tools are stubs, so no end-to-end comparison has been done. Expect element-level debugging once pgt works, e.g. pgt must exit non-zero on Galaxy job errors.
2. **Galaxy `detect_errors="aggressive"`** (blastn, transeq) also fails a job when stderr contains "error" or "exception". Here only the exit code counts.
3. **`__EXTRACT_DATASET__` with a missing identifier** fails the whole Galaxy invocation at scheduling time. Here only that step fails (if pgt exits non-zero) and its dependants are skipped.
4. **IEDB (D4)** needs network access. The script posts the protein sequences to tools-cluster-interface.iedb.org. Its output is time-varying, and the reference tables are 0 bytes. It was not smoke-tested (it would send data to the service); validate it separately.
5. **IQ-TREE** is not byte-reproducible (no seed, emulated SIMD, `.iqtree` report has timestamps and paths). No `--seed` was added (D2).
6. **wf1 default order** (`--sample_order name`) is an assumption (§5); use a samplesheet for byte-identity with a known Galaxy run.
7. **Dataset `ident`** for plain datasets approximates the HDA name (§3). It only matters for Digestor's temporary file name. golden.py uses `<step>_<output>` for plain datasets in lists; for tp_cat the identifier is unused.
8. **Corner case:** if a map-over step's collection is empty while one of its other inputs never arrived, an empty output collection is still emitted. Galaxy would pause instead.
9. **Resources** are conservative defaults: 1 CPU per task, IQ-TREE 4 CPUs, MAFFT 2. `GALAXY_SLOTS` follows usegalaxy.eu, not `cpus`.
10. **`nextflowVersion >= 25.10`** is required for the workflow-output block. Runs are launched from any directory; `work/` and `results*` are created there.
