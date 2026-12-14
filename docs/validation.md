# Validation: the Nextflow + Rust pipeline against the Galaxy reference

Everything below is from runs on this machine (Apple Silicon, Docker Desktop, amd64 tool images
under emulation). The reference is the usegalaxy.eu run of the two published Galaxy workflows on
the 19-sample lib12 subset of ENA PRJEB46950 (`tests/reference/`, 488 downloaded datasets and
collections, invocation metadata in `tests/reference/wf2/checks.json`).

## 1. Summary

| Layer | What was checked | Result |
|---|---|---|
| Rust tools, unit level | `cargo test` | 94 / 94 pass |
| Rust tools, golden level | every text/numeric step instance of both workflows against the Galaxy output | **654 identical, 0 different, 0 errors**, 8 not testable |
| Rust tools, differential | random inputs vs. CPython / coreutils / mawk / perl | 214 550 cases, 0 mismatches |
| Bio tools in containers | 24 reference outputs (blastn, revseq, transeq, MAFFT, Digestor) | 24 / 24 byte-identical |
| **Whole pipeline, end to end** | 834 published files vs. the Galaxy reference | **678 / 678 byte-identical** outside IQ-TREE and IEDB, in each of two runs; 0 different |

Two full runs were compared: `runs/e2e1` (published epitope filter) and `runs/e2e3` (the D7 fix).
All 678 outputs that are neither IQ-TREE nor part of the IEDB branch are byte-identical to Galaxy
in **both** runs, and none changed category between them.

The pipeline runs both workflows as one DAG. Wall clock for the full run on this laptop:
**2 min 12 s** (601 tasks). The Galaxy reference run of workflow 2 alone took hours, most of it
queueing and ~25 min per IEDB step spent sleeping between failed retries.

## 2. Golden tests of the Rust steps

`tests/golden/run_golden.sh` drives every instance of every text/numeric step in `dag.json`
(wf1 and wf2, map-over elements included) with the Galaxy inputs and compares the bytes.

```
Add_a_column1 10   Filter1 78   Grouping1 65   table_compute 64
__EXTRACT_DATASET__ 26   __FILTER_EMPTY_DATASETS__ 64   addValue 7   bg_uniq 5
cat1 12   collapse_dataset 9   collection_column_join 17   fasta2tab 8
filter_by_fasta_ids 11   filter_tabular 78   mergeCols1 36   tab2fasta 22
tp_cat 4   tp_easyjoin_tool 43   tp_sorted_uniq 4   tp_split_on_column 90   trimmer 1
TOTAL 654 match / 0 diff / 0 error / 8 skipped
```

The 8 skipped instances have no comparable reference output; each was checked another way:

- `__RELABEL_FROM_FILE__` (wf1 step 2), `fastq_to_fasta_python` (step 3) and the first
  `collapse_dataset`/`fasta2tab` instances: Galaxy stored only element identifiers, not the data.
  The identifiers match, and the downstream step 5/6 outputs — which do have stored data — are
  byte-identical, so the chain through them is verified.
- wf2 steps 230/233: both sides produce empty collections.
- wf2 steps 237/240 (`collection_column_join`): exit 1 in Galaxy and exit 1 here, for the same
  reason (joining collections whose element sets differ).

## 3. End-to-end run

```
nextflow run nextflow/main.nf -profile test --publish_all
601 tasks, 596 succeeded, 5 failed — the same 5 steps that failed in Galaxy
```

Galaxy reported `ok 550, error 5, paused 2`. The 5 failures are identical in identity and cause:

| Step | Tool | Why it fails in both |
|---|---|---|
| 237, 240 | collection_column_join | element sets of the joined collections differ after thresholding |
| 319, 320 | MAFFT (msp1 RO33 / MAD20 with root) | fewer than 2 sequences to align |
| 400 | IQ-TREE (msp2 FC27 phylogeny) | alignment too small for ModelFinder + bootstrap |

The 2 Galaxy "paused" steps are the descendants of those failures; Nextflow simply never runs
them. No step fails here that succeeded in Galaxy.

`tests/e2e/compare.py` then compares every published file with the reference. Both runs:

```
                      e2e1   e2e3   (e2e3 = with the D7 epitope fix)
identical              682    679
identical_ids_only       3      3   reference stored identifiers only; identifiers and order match
iqtree_same_topo        12     10   see 4.1
iqtree_diff_topo         0      2   see 4.1 — step 309, unseeded model choice
iqtree_derived          11     14   see 4.1
iedb_deviation           6      6   see 4.2
DIFFERENT                0      0
order_mismatch           0      0   collection element order matches everywhere
only_reference           0      0   nothing in the reference is missing here
only_pipeline            0      0   nothing extra is produced
```

Every difference between the two columns is an IQ-TREE output. Excluding IQ-TREE steps and the
IEDB branch leaves **678 outputs, byte-identical to Galaxy in both runs, none changing category**.

Collection ordering was the main risk in the rewrite — Galaxy orders split elements by sorted
filename, not by arrival — and it is right in all 66 collections.

## 4. The documented exceptions

### 4.1 IQ-TREE (decision D2)

IQ-TREE is unseeded and picks its model by AIC over a thread pool, so bytes cannot match. The 6
phylogeny steps that run (175, 309, 317, 321, 398, 401) are compared by substance instead.

**Run `e2e1`:** best-fit model identical in all 6, and unrooted topology identical in all 6
(Robinson–Foulds distance 0 against the reference in every case).

**Correction, from run `e2e3`:** that is not stable. On the same input alignment — verified
byte-identical between the two runs — step 309 chose `GTR+F+I` where run `e2e1` and Galaxy chose
`TIM2+F+I`, and its tree moved by RF = 2 of 22. The other 5 steps matched again. So the honest
claim is **"model and topology usually reproduce, but ModelFinder's choice is not deterministic
here"**, not "always identical". Nested models with close AIC scores are exactly where this is
expected, and Galaxy would show the same instability on a rerun.

If you need reproducible phylogenies, pass a seed to IQ-TREE; the published workflow does not,
so this pipeline does not either.

The `iqtree_derived` files (`.splits.nex`, `.mldist`, `.bionj`) carry run-specific support and
distance values. A few of them happen to be byte-identical in any given run, which is why that
count moves between runs.

### 4.2 IEDB (decisions D4 and D7)

Two separate problems, fixed in turn.

**D4, the transport.** The pinned wrapper posts to an http endpoint that now answers 308 → https,
and Python's urllib does not follow a 308 on POST, so the Galaxy reference epitope tables are
**0 bytes**. The pipeline uses the upstream fix (2.15.3+galaxy1, https) and gets real responses.

**D7, the stale filter.** With the transport fixed the predictions arrived but the final tables
were still empty, because the next step keeps only rows matching the regex `Consensus`. IEDB's
recommended method no longer emits a `method` column at all, so 0 of 13 720 rows matched. That
step is now `nextflow/bin/iedb_select_prediction_rows.py`, which selects rows by recognising the
table layout and fails on an unknown one. See D7 for why `method=consensus` was rejected.

**Result (run `e2e3`).** The branch produces a complete, internally consistent list:

| | CSP | MSP2 |
|---|---|---|
| input protein sequences | 5 | 5 |
| 15-mer windows × 7 alleles | 1 960 × 7 = **13 720** | 1 299 × 7 = **9 093** |
| prediction rows returned | 13 720 ✓ | 9 093 ✓ |
| alleles covered | all 7 | all 7 |
| **strong binders (rank ≤ 1)** | **64** | **20** |
| distinct peptides among them | 21 | 4 |
| rank range of binders | 0.20 – 0.99 | 0.26 – 0.99 |

Checks run on these tables: every window of every input sequence is present for every allele
(no gaps); every selected row appears verbatim in the prediction table; every selected rank is
≤ 1. `DRB3*02:02` is among the binding alleles — the allele that `method=consensus` would have
dropped, which is the concrete reason D7 kept `method=recommended`.

**These are today's predictions, not the paper's.** IEDB pins no method version, so the predictor
can change under an unchanged request. The values will not match Table S5, which came from the
2022 consensus predictor. Treat them as a current-IEDB answer to the paper's question, not as a
reproduction of the paper's numbers.

`--faithful_iedb` restores the published regex and its empty tables.

## 5. What is not covered

- **One dataset, one machine.** Byte-identity is established for the lib12 subset on this Mac.
  The Rust tools are platform-independent by construction (no locale or float-format dependence
  left), but that is argued, not measured on another architecture.
- **Galaxy's stderr heuristics.** Galaxy marks some jobs failed on stderr content even at exit 0
  (blastn, transeq). The pipeline uses exit codes only. No step in this dataset is affected.
- **`--sample_order`.** Galaxy's element order came from the renaming table. The default here is
  filename byte order; `-profile test` and `--sample_order renaming_table` pin the reference order.
  On a different dataset, confirm the order you want.
- **IQ-TREE**, by nature, will not reproduce support values run to run — in Galaxy either.

## 6. Reproducing this

With a JDK 21+, Nextflow 26.10+ and Docker on `PATH`, and the inputs fetched
(`tests/fetch_inputs.sh`):
```
docker build -f docker/pgt.Dockerfile -t pgt:0.1 .
tests/golden/run_golden.sh                                    # 654/0/8/0
nextflow run nextflow/main.nf -profile test --publish_all --outdir results
python3 -I tests/e2e/compare.py . results                     # exit 0 when nothing regressed
```

`compare.py` exits non-zero on any `DIFFERENT`, `order_mismatch`, `only_reference` or
`only_pipeline`, so it works as a regression gate.

## 7. Provenance of these numbers

| Artifact | Where |
|---|---|
| End-to-end run log, trace, timeline | `runs/e2e1/` (`nextflow.log`, `trace.tsv`, `report.html`) |
| Per-file comparison, machine-readable | `runs/e2e1/compare_all.json` |
| Published outputs of the run | `runs/e2e1/results_all/` (1.5 GB, git-ignored) |
| Galaxy reference | `tests/reference/`, invocation metadata in `wf2/checks.json` |

Run date 2026-12-13/14, Docker 29.10.1, Nextflow 26.10.7, JDK 21.0.13.1, Rust 1.85,
macOS 15 on arm64.
