# External bioinformatics tools — pinned Galaxy wrappers, binaries, containers

**Scope:** the external tools used by `galaxy/workflows/Fast_complete_wf2_msp2_csp_msp1_glurp_v3_FPR0_001_20250628.ga`. wf1 uses none of them.

**Sources:**
- **Wrappers:** retrieved from the official Tool Shed Mercurial repositories at the pinned changesets. They are stored, with `PROVENANCE.json` files, in `spec/galaxy-tools/<owner>__<name>/`.
- **Commands:** resolved from each step's `tool_state` against the wrapper's Cheetah template.
- **Containers:** names derived with galaxy-tool-util's mulled-v2 rules (`v2_image_name`) and Galaxy's tag selection (`version_sorted`: highest version, then build number). Each was checked against quay.io's tag API, the registry manifests and the `/cvmfs/singularity.galaxyproject.org/all` listing (`depot.galaxyproject.org/singularity`).
- **usegalaxy.eu resolver order** (infrastructure-playbook `container_resolvers_conf.yml.j2`): `explicit`, then `cached_mulled_singularity` (CVMFS), then the local cache, then `mulled_singularity`. The Singularity image names match the quay Docker tags below.

Checked 2026-12-13.

## Summary

| Tool (spec file) | Wrapper (Tool Shed changeset) | Binary | Container image:tag (digest) | arm64 image? | Main byte-identity risks |
|---|---|---|---|---|---|
| NCBI BLAST+ blastn ([ncbi_blastn_wrapper.md](ncbi_blastn_wrapper.md)) | 2.16.0+galaxy0 (`devteam/ncbi_blast_plus` `fc35ffc8c548`) | blast 2.16.0 | `quay.io/biocontainers/blast:2.16.0--h66d330f_5` (`sha256:9dfc69f9…959c`) | **No** (amd64 only; bioconda aarch64 build `h6a93c2d_5` exists) | Low. Deterministic; `-subject` mode ignores threads. Two parameter sets: steps 67/69/71 `blastn-short -outfmt 6 -ungapped qcov100`; step 290 `blastn` with 25-column `ext` format, qcov 95. Pin the exact version: number formatting and E-values in bl2seq mode depend on it. |
| EMBOSS revseq ([emboss_revseq.md](emboss_revseq.md)) | 5.0.0 (`devteam/emboss_5` `ce385837c160`) | EMBOSS 5.0.0 (+perl 5.26) | `quay.io/biocontainers/mulled-v2-d7b6982b52f20b35fcbe3a2dcac917d683d5f7d9:141d853a536dd1614dcc5311f82f5dc0eb17e776-1` (`sha256:0c23d55e…41bd3`, 2025-07-04). Before 2025-07-04 it was `-0` (`sha256:6b0c4d18…9513c`, 2020). | **No** (no aarch64 EMBOSS 5.0.0 build at all) | Low. FASTA at 60 columns, case preserved, header kept (no "Reversed:"). EMBOSS header parsing: `\|` IDs are NCBI-parsed. Which image build was used depends on the run date. |
| EMBOSS transeq ([emboss_transeq.md](emboss_transeq.md)) | 5.0.0 (same repo) | EMBOSS 5.0.0 | same as revseq | **No** | Low. `_1` appended to IDs; uppercase protein at 60 columns; `-clean` turns `*` into `X`; `-trim` drops trailing X and `*`; partial or ambiguous codon rules are EMBOSS-internal. |
| MAFFT ([rbc_mafft.md](rbc_mafft.md)) | 7.526+galaxy1 (`rnateam/mafft` `1233363389c1`) | mafft 7.526 (+fasta3 36.3.8, unused) | `quay.io/biocontainers/mulled-v2-027f30e88c6da4ab4b0170ff590dbab158b07243:43ff19c348e21674cd51004463f1ea0b2e5f2336-0` (`sha256:9734f824…22c9`) | **No** (conda-forge aarch64 mafft 7.526 exists; fasta3 has none) | Low. `mafft-fftns --reorder --thread N --threadit 0` is deterministic and independent of thread count. Output is guide-tree order, lowercase for DNA, 60 columns. Titles are truncated at about 253 characters. Type is auto-detected. |
| IQ-TREE ([iqtree.md](iqtree.md)) | 2.4.0+galaxy1 (`iuc/iqtree` `18a61a9c1601`) | iqtree 2.4.0 | `quay.io/biocontainers/iqtree:2.4.0--h503566f_0` (`sha256:60455203…5511`) | **No** (bioconda aarch64 build `h80f0ee0_0` exists, but it is a different binary) | **High, not reproducible as configured.** There is **no `--seed`** (seed taken from `tv_usec`). `-T ${GALAXY_SLOTS}` is 10 on EU. `-m ''` means ModelFinder (MFP) with AIC. UFBoot 1000 and SH-aLRT 1000 are stochastic. Likelihood kernels depend on the CPU's SIMD support (emulation changes results). The `.iqtree` report contains date, seed, timings and the input path. Names are sanitized to `[A-Za-z0-9_.\-\|/]`. |
| OpenMS Digestor ([openms_digestor.md](openms_digestor.md)) | 3.1+galaxy0 (`galaxyp/openms_digestor` `74db964d4818`) | OpenMS 3.1.0 (+openms-thirdparty 3.1, blast 2.14.1, ctdopts 1.5) | `quay.io/biocontainers/mulled-v2-28021a96b7c1ebebbaa6891a5241ba0983671929:bd7d2995506cab179bbca4badd8ee7486b5d5f37-0` (`sha256:cf0c1b65…e8bd`, 1.6 GB) | **No** (no aarch64 OpenMS 3.1 build) | Low. Unspecific cleavage at 13–13 gives every 13-mer in start order, with no deduplication. Each header is `>parentID description` (**trailing space** if there is no description) and the sequence is on a single line. Thread count is irrelevant (always 1). |
| IEDB API ([iedb_api.md](iedb_api.md)) | 2.15.2 (`iuc/iedb_api` `7ed6dda64a81`) | python 3.7 (stdlib) plus the remote IEDB service | `quay.io/biocontainers/python:3.7--1` (`sha256:e3f9dc2c…c3dd`) | **No** (tool is arch-neutral) | **External, time-varying service.** The hard-coded `http://tools-cluster-interface.iedb.org/tools_api/mhcii/` now returns **308**, redirecting to `https://…/tools_api/mhcii/`. Python's urllib does not follow a 308 on POST, so the wrapper retries 5×300 s, then exits 0 with a **0-byte output**: this is the cause of the empty MHC-II tables. Upstream fixed it in 2.15.3+galaxy1 (Tool Shed rev 5/6) by switching to https. Any non-empty output depends on the IEDB server's current method version. |

## Cross-cutting notes for the Nextflow rewrite

- **Use the exact image digests above**, pulled from quay.io. They are the Docker equivalents of the CVMFS Singularity images that usegalaxy.eu uses.
- **All six distinct images (EMBOSS revseq and transeq share one) are linux/amd64-only single-platform manifests.** The development host is an Apple M5 (arm64), and Docker is not installed. Running them needs amd64 emulation or an amd64 machine. Emulation is fine for the deterministic tools, but **IQ-TREE results will differ** under emulation (different SIMD kernel). arm64 conda builds would be different binaries and are not byte-identical substitutes.
- **EMBOSS image ambiguity:** the `-1` rebuild appeared on 2025-07-04, after the workflow date of 2025-06-28. Confirm from the Galaxy job metadata ("Job Dependencies") which build produced the reference outputs.
- **Galaxy-side thread counts** (`GALAXY_SLOTS`, TPV shared DB on 2026-12-13):

  | Tool | Cores |
  |---|---|
  | blastn | 10 |
  | MAFFT | 8 |
  | IQ-TREE | 10 |
  | Digestor | 4 (wrapper forces 1) |
  | EMBOSS, IEDB | none set |

  Only IQ-TREE's output depends on the thread count.
- **Output bytes:** Galaxy writes these tools' output files without modification. Dataset renames (`RenameDatasetAction`) only change names, never content.
- **Not executed:** no downloaded wrapper code was run. The sources quoted for behaviour are IQ-TREE v2.4.0, OpenMS Release3.1.0, MAFFT v7.526 and galaxy-tool-util release_25.0, all read only.
