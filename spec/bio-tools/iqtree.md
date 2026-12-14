# IQ-TREE — `iqtree` 2.4.0+galaxy1

| Item | Value |
|---|---|
| Tool Shed repo | `iuc/iqtree` @ `18a61a9c1601` (rev 20, 2025-05-05) |
| Upstream source | https://github.com/galaxyproject/tools-iuc/tree/master/tools/iqtree/ commit `ed98c907217fd95aa455f4f74de74e9b3893c1d3` |
| Local copy | `spec/galaxy-tools/iuc__iqtree/src/iqtree-18a61a9c1601/iqtree.xml` (+ `iqtree_macros.xml`) |
| Tool profile | none (legacy), `detect_errors="exit_code"` |
| Requirement | `iqtree` = **2.4.0** (single requirement) |
| Container | `quay.io/biocontainers/iqtree:2.4.0--h503566f_0` — digest `sha256:604552032e25a7a8d30c8d2f6cbc72b576f2f8159b4d5a0bc17c28dfd9e55511`, created 2025-02-12, linux/amd64 only, 16.6 MB. This is the only 2.4.0 tag; the CVMFS copy is from 2025-02-12. |
| arm64 | no arm64 image. A bioconda `linux-aarch64` build exists (`iqtree 2.4.0 h80f0ee0_0`), but it is a different binary with different SIMD kernels. |

## Workflow steps (wf2) — all identical parameters

| Step | Label | `-s` ← | Renames | Hidden |
|---|---|---|---|---|
| 175 | csp_phylogeny | step 170 MAFFT_csp_w_root | iqtree→`csp_phylogeny_report`, treefile→`csp_phylogeny_MaxLikelihood` | — |
| 309 | glurp_phylogeny | step 305 | `glurp_phylogeny_report` / `_MaxLikelihood` | — |
| 317 | K1_MAD20_RO33_phylogeny | step 312 | `K1_MAD20_RO33_phylogeny_report` / `_MaxLikelihood` | — |
| 321 | msp1_K1_phylogeny | step 316 | `msp1_K1_phylogeny_report` / `_MaxLikelihood` | — |
| 323 | msp1_RO33_phylogeny | step 319 | … | — |
| 324 | msp1_MAD20_phylogeny | step 320 | … | — |
| 398 | msp2_IC_FC27_phylogeny | step 393 | `msp2_IC_FC27_phylogeny_report` / `_MaxLikelihood` | bionj, mldist, splits hidden |
| 400 | msp2_FC27_phylogeny | step 396 | … | — |
| 401 | msp2_IC_phylogeny | step 397 | … | — |

All inputs are nucleotide MAFFT alignments in FASTA format. Each step runs as one job on a single dataset.

### Relevant tool_state (shared by all 9 steps)

- **General:** `seqtype=DNA`, `keep_ident=true`, `short_alignments=false`, `safe=false`, `o=""`, **`seed=null`**, `epsilon=null`.
- **Model:** `cond_model.opt_custommodel="true"` with **`m=null`**, `merge=none`, `msub=nuclear`, `merit=AIC`, `cmin=2`, `cmax=10`. `mset`, `mfreq`, `mrate` and `madd` are `""`; `mtree`, `modelomatic` and `mix_opt` are false.
- **Tree search:** `ninit=100`, `ntop=20`, `nbest=5`, `nstop=100`, `radius=6`, `perturb=0.5`, `n=null`. All boolean switches are false.
- **Branch support:** `alrt=1000`, `abayes=false`, `lbp=null`. UFBoot: `ufboot=1000`, `nmax=1000`, `nstep=100`, `bcor=0.99`, `beps=0.5`, `bnni=false`, `boot_trees=false`, `wbtl=false`. The nonparametric bootstrap options are all null or false.
- **Other:** `sup_min=0.0`, `contree=false`, time tree `none`.
- Optional data params (`t`, `lmclust`, `mdef`, `tree_freq`, `g`, `trees`, `gcf`, `tree_dist*`, `support`) are `RuntimeValue` and are not connected. This assumes they were left empty at invocation (`None`).

## Resolved command line (all 9 steps)

```
iqtree --prefix PREF -T ${GALAXY_SLOTS:-10} --redo -s '<alignment.fasta>' --seqtype DNA --keep-ident \
  -m '' --msub 'nuclear' --cmin '2' --cmax '10' --merit 'AIC' \
  --ninit '100' --ntop '20' --nbest '5' --nstop '100' --radius '6' --perturb '0.5' \
  --alrt '1000' --sup-min '0.0' --ufboot '1000' --nmax '1000' --nstep '100' --bcor '0.99' --beps '0.5'
```

How the template produces this:
- **`-m ''`:** the select `opt_custommodel` value `"true"` is a non-empty string, so the `#if` branch is taken. The text param `m` is null, and in a legacy-profile tool null text renders as `""`.
- **What `-m ''` means:** IQ-TREE 2.4.0 sets `params.model_name = ""` (`utils/tools.cpp`, line ~3239). An empty model name triggers ModelFinder with FreeRate models (`main/phyloanalysis.cpp` ~87 and 1278, `main/phylotesting.cpp` ~793 and 1173). This is equivalent to the default `-m MFP`: ModelFinder Plus with AIC, `--cmin 2 --cmax 10`, then tree inference with the best model. `--msub nuclear` has no effect on DNA.
- **No `--seed`:** `str(seed)` is `""`. IQ-TREE then seeds from `gettimeofday().tv_usec` (`utils/tools.cpp` ~1466), so **every run differs**.
- The `-t`, `--date*`, `-g`, `--trees` and `--lmclust` blocks are all skipped because the inputs are `None`.

## Outputs and how Galaxy collects them

Galaxy collects outputs from the working directory with the first glob match.

| Galaxy output | Datatype | Collected from | Kept in workflow |
|---|---|---|---|
| `bionj` | nhx | `*.bionj` → `PREF.bionj` | yes |
| `treefile` | nhx | `*.treefile` → `PREF.treefile` | yes (renamed `*_MaxLikelihood`) |
| `mldist` | mldist | `*.mldist` → `PREF.mldist` | yes |
| `splits` | nex | `*.splits.nex` → `PREF.splits.nex` (written because of UFBoot) | yes |
| `iqtree` | iqtree | `*.iqtree` → `PREF.iqtree` | yes (renamed `*_report`) |

The following outputs are filtered out:
- `consensus_tree` (contree=false). Note that IQ-TREE still writes `PREF.contree`; it is simply not collected.
- `mlrate`, `timetree`, `lsd_report` and `ufboot_out`.

`PREF.log`, `PREF.ckp.gz` and `PREF.model.gz` are written but not collected.

## Byte-identity notes

**Byte-identical outputs are not achievable as configured.**
- **No seed.** The random seed comes from microseconds. Parsimony starting trees, the NNI search, UFBoot and SH-aLRT replicates are all seed-dependent. Model parameters, and therefore `mldist` and `bionj`, depend on the starting tree, so even those can differ in the last digits.
- **Threads:** `-T ${GALAXY_SLOTS}`. usegalaxy.eu's TPV shared DB gives `cores: 10`; the default is 10 if unset. IQ-TREE results are only reproducible with the same `--seed` **and** the same thread count.
- **CPU-dependent kernels:** IQ-TREE chooses SSE/AVX/AVX2/FMA/AVX-512 likelihood kernels at runtime from the host CPU. An amd64 image under emulation on Apple Silicon (no AVX), or the aarch64 conda build, uses different kernels. Floating-point results then differ, which can change likelihoods, branch lengths and topology.
- **`.iqtree` report:** contains the run date and time, the random seed, the host and CPU description, CPU and wall-clock times, and the input file path (Galaxy's `/…/dataset_*.dat`). It can never match byte-for-byte. Compare it structurally instead: model selected, log-likelihood, tree.
- **Sequence names:** IQ-TREE reads the full FASTA header line (`doReadFasta`). `renameString` (`utils/tools.cpp` ~599) then replaces every character that is not alphanumeric or one of `_ - . | /` with `_`. Spaces from MAFFT-preserved headers become `_` in all tree and matrix outputs.
- **Identical sequences:** `--keep-ident` keeps them, so no `PREF.uniqueseq.phy` is written.
- **Support labels:** treefile branch labels have the form `SH-aLRT/UFBoot` because both `--alrt` and `--ufboot` are set.
- **Small alignments:** UFBoot needs at least 4 sequences, and very short alignments with many threads can fail; the wrapper's `short_alignments` option forces `-T 1`. Both cases lead to job failure.
- **To reproduce Galaxy's distribution of results** (not its bytes), use the same image and flags. If a Nextflow run needs to be reproducible, adding `--seed N -T 1` changes behaviour relative to Galaxy. That is a decision for the pipeline owners and has not been made here.
