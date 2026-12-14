# MAFFT — `rbc_mafft` 7.526+galaxy1

| Item | Value |
|---|---|
| Tool Shed repo | `rnateam/mafft` @ `1233363389c1` (rev 17, 2025-03-05) |
| Upstream source | https://github.com/bgruening/galaxytools/tree/master/tools/mafft commit `16082a6848975215c251a4440c7c3c359fc7d34c` |
| Local copy | `spec/galaxy-tools/rnateam__mafft/src/mafft-1233363389c1/mafft.xml` (+ `macros.xml`) |
| Tool profile | 22.01, `detect_errors="exit_code"` |
| Requirements | `mafft` = **7.526**, `fasta3` = **36.3.8**. fasta3 is only used for `--fastapair`/`--fastaparttree`, which these steps do not use. |
| Container | `quay.io/biocontainers/mulled-v2-027f30e88c6da4ab4b0170ff590dbab158b07243:43ff19c348e21674cd51004463f1ea0b2e5f2336-0` — digest `sha256:9734f8242e1c2f4534e1b0bf18d5ca9bf032f7608c1fa1fef31f67340c3f22c9`, created 2024-08-23, linux/amd64 only, 29.6 MB. This is the only tag. BioContainers combination: `fasta3=36.3.8,mafft=7.526` on `quay.io/bioconda/base-glibc-busybox-bash:latest`. |
| Mulled derivation | Packages sorted: `fasta3`, `mafft`. `sha1("fasta3\nmafft")` = `027f30e8…`; `sha1("36.3.8\n7.526")` = `43ff19c3…`; build `-0`. |
| arm64 | no arm64 image. mafft 7.526 has a `linux-aarch64` build on conda-forge (`h68df207_0`); fasta3 36.3.8 has no aarch64 build, though it is not needed here. |

## Workflow steps (wf2) — all identical parameters

tool_state:
- `input.mapping=implicit`, with one batch.
- `flavour.type=mafft-fftns` (FFT-NS-2).
- `datatype_selection.datatype=""` (auto-detect).
- `anysymbol=false`, `reorder=true`, `outputFormat=""` (FASTA), `treeout=false`.

Step 312 stores the batch input as `RuntimeValue` instead of `ConnectedValue`, but it is connected. The command is identical.

| Step | Label | input ← | Rename (`outputAlignment`) |
|---|---|---|---|
| 170 | MAFFT_csp_w_root | step 165 `csp_fasta_pre_MAFFT_w_root` (cat1) | `MAFFT_csp_w_root` |
| 305 | glurp_MAFFT_GNF_w_root | step 302 (cat1) | `glurp_MAFFT_GNF_w_root` |
| 312 | MAFFT_K1_MAD20_RO33_w_root | step 307 (cat1) | same as label |
| 316 | msp1_MAFFT_K1_w_root | step 311 (cat1) | same |
| 319 | msp1_MAFFT_RO33_w_root | step 314 (cat1) | same |
| 320 | msp1_MAFFT_MAD20_w_root | step 315 (cat1) | same |
| 381 | msp2_protseq_MAFFT_all_unique | step 378 (tab2fasta, protein) | same |
| 387 | msp2_protseq_MAFFT_FC27 | step 382 `output` (filter_by_fasta_ids, protein) | same |
| 388 | msp2_protseq_MAFFT_IC | step 382 `discarded` (protein) | same |
| 393 | msp2_MAFFT_FC27_IC_w_root | step 386 (cat1) | same |
| 396 | msp2_MAFFT_FC27_w_root | step 391 (cat1) | same |
| 397 | msp2_MAFFT_IC_w_root | step 392 (cat1) | same |

The `*_w_root` steps align nucleotide sequences and feed IQ-TREE. Steps 381, 387 and 388 align proteins, which come from the transeq-derived chain. Every step runs as one job on a single dataset.

## Resolved command line (all 12 steps)

The configfile `inputs.sh` contains one line:
```
cat <input.fasta> >> input.fa
```
The command is:
```
bash inputs.sh && mafft-fftns --reorder --thread ${GALAXY_SLOTS:-1} --threadit 0 input.fa > '<outputAlignment>'
```
How the template renders:
- `$datatype_selection.datatype`, `$anysymbol`, `$outputFormat` and `$treeout` all render `""`.
- The scoring-matrix block is skipped because the datatype is `""`.
- No `FASTA_4_MAFFT` export or groupsize warning is emitted, because the flavour is not custom.
- The Cheetah `#set sequence_count` loop reads `metadata.sequences` but emits nothing.
- `mafft-fftns` is the MAFFT script alias for FFT-NS-2. Per `mafft.tmpl` that means `defaultfft=1`, `defaultcycle=2` (`--retree 2`), 6mer/ktuples distance and `--maxiterate 0`.

## Output naming and collection

The output `outputAlignment` is MAFFT's stdout redirected to the dataset, with datatype `fasta`. `outputTree` is not produced (`treeout=false`).

## Byte-identity notes

- **Determinism:** FFT-NS-2 has no iterative refinement, and `--threadit 0` disables threaded refinement. Results are therefore deterministic and independent of `--thread`. usegalaxy.eu's TPV shared DB gives `cores: 8`, so `GALAXY_SLOTS=8`. There is no seed.
- **Output order:** `--reorder` writes sequences in guide-tree order, not input order.
- **Sequence type:** auto-detected because there is no `--nuc`/`--amino`. Nucleotide input uses MAFFT defaults: 200PAM/kimura scoring, gap opening `--op 1.53`. Protein input uses BLOSUM62.
- **Case:** MAFFT writes nucleotide alignments in lowercase and amino-acid alignments in uppercase by default (no `--preservecase`), so DNA output is lowercase even if the input is uppercase.
- **Line width:** sequence lines are wrapped at 60 characters, as in the wrapper test data (`test-data/mafft_default.aln`, `mafft_amino_withU.aln`).
- **Headers:** title lines are `>` followed by the full original header. MAFFT stores titles in a `B=256` buffer (`core/mltaln.h`, read with `fgets(name+1, B-2)`), so titles longer than about 253 characters are truncated.
- **Protein characters:** `X` is a normal amino-acid character. `*`, `U` and other unusual symbols would need `--anysymbol`, which is off. The transeq step uses `-clean`, so stops become `X` and no `*` is present.
- **Version:** pin MAFFT 7.526. Guide-tree and FFT details change between releases.
