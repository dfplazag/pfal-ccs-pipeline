# cat1: "Concatenate multiple datasets or collections" (built-in)

* Pinned: **1.0.0** (12 steps, wf2). The server has `tools/filters/catWrapper.xml` 1.0.0, profile 24.2,
  `coreutils 8.31`. The XML was modernised in 2025-09 and still says version 1.0.0. The old version
  (`upstream/historical/catWrapper.{xml,py}@3481880c41f3`) used a python wrapper that ran
  `cat in1 in2 … > out` (or `shutil.copyfile` for one input). The bytes are identical.
* Parameter sets: `cat1.params.json` (4 sets, differing only in the number of `queries` repeats:
  1, 2, 5 or 15).

## Command (profile 24.2 → runs under `set -e`)

```
cat '$input1' '${queries_0.input2}' '${queries_1.input2}' … > '$out_file1'
```

* `input1` and every `queries_N|input2` are **single** `data` params (`format="data"`, not multiple).
  A collection connected to any of them would make the step map over it. In wf2 every cat1 input is a
  plain dataset, so there is no map-over (verified in `dag.json`).
* Output = **raw byte concatenation** in the order input1, queries_0, queries_1, … (numeric repeat
  index, *not* the lexicographic `.ga` key order `queries_0, queries_1, queries_10, …`). No newline is
  inserted: if a file lacks a trailing `\n`, its last line runs into the next file's first line.
  Empty inputs contribute nothing.
* `format_source="input1"`, so the ext is input1's ext. `metadata_source="input1"`, but metadata is
  recomputed after the job anyway.

## wf2 cat1 steps (source order as used in the command)

| step | label | input1 | queries (in order) |
|---|---|---|---|
| 126 | msp2_All_PCR_products | 118 | 111, 110, 107, 119, 117, 114, 108, 112, 105, 106, 113, 109, 120, 115, 116 |
| 128 | All_msp1_PCR_products | 122 | 123, 124 |
| 165 | csp_fasta_pre_MAFFT_w_root | 5 (input csp_PpraefalciparumG01) | 161 |
| 302 | glurp_fasta_pre_MAFFT_GNF_w_root | 294 | 6 |
| 304 | msp2_concatenates_reads_… | 301 | 299, 297, 298, 300, 296 |
| 307 | msp1_fasta_pre_MAFFT_K1_MAD20_RO33_w_root | 303 | 7 |
| 311 | msp1_fasta_pre_MAFFT_K1_w_root | 306.output | 7 |
| 314 | msp1_fasta_pre_MAFFT_RO33_w_root | 310.discarded | 7 |
| 315 | msp1_fasta_pre_MAFFT_MAD20_w_root | 310.output | 7 |
| 386 | msp2_fasta_pre_MAFFT_FC27_IC_w_root | 380 | 8 |
| 391 | msp2_fasta_pre_MAFFT_FC27_w_root | 385.output | 8 |
| 392 | msp2_fasta_pre_MAFFT_IC_w_root | 385.discarded | 8 |

(The exact `from` strings are in `cat1.params.json` / `dag.json`.)

## Rust / Nextflow

`cat` the files in the listed order. Do not normalise line endings or add newlines.
