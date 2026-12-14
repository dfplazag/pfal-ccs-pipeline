# EMBOSS revseq — `EMBOSS: revseq82` 5.0.0

| Item | Value |
|---|---|
| Tool Shed repo | `devteam/emboss_5` @ `ce385837c160` (rev 17, 2020-11-20) |
| Upstream source | https://github.com/galaxyproject/tools-iuc/tree/master/tools/emboss_5 commit `4812c313fd8762b11f7fd002436e3a93b4c67f00` |
| Local copy | `spec/galaxy-tools/devteam__emboss_5/src/emboss_5-ce385837c160/emboss_revseq.xml` (+ `macros.xml`, `emboss_format_corrector.py`) |
| Tool profile | none (legacy). No `detect_errors`, no `<stdio>` (the macro `stdio` exists but is not expanded) |
| Requirements | `emboss` = **5.0.0**, `perl` = **5.26**, so a multi-requirement mulled-v2 image is used |
| Container (Galaxy resolution) | `quay.io/biocontainers/mulled-v2-d7b6982b52f20b35fcbe3a2dcac917d683d5f7d9:141d853a536dd1614dcc5311f82f5dc0eb17e776-1` (see the build note below) |

Mulled name derivation (galaxy-tool-util `v2_image_name`): targets are sorted by package
(`emboss`, `perl`). The repo part is `sha1("emboss\nperl")` = `d7b6982b52f20b35fcbe3a2dcac917d683d5f7d9`,
and the tag part is `sha1("5.0.0\n5.26")` = `141d853a536dd1614dcc5311f82f5dc0eb17e776`, followed by `-<image_build>`.

| Tag | Digest | Created | Platform | Notes |
|---|---|---|---|---|
| `…141d853a…-1` | `sha256:0c23d55ead1606e0fb7c81753f45473db4898cc1a5bda08e13e98fe17c941bd3` | 2025-07-04 | linux/amd64 only | Rebuild on a Debian 12 / glibc 2.36 bioconda base. On CVMFS since 2025-07-04. Galaxy prefers it (highest build number). |
| `…141d853a…-0` | `sha256:6b0c4d1892d505d81e497a78c6a9f777f499124702b1a112e70a8fa4acd9513c` | 2020-02-01 | linux/amd64 only | Original build. Base `bgruening/busybox-bash:0.1` per BioContainers/multi-package-containers `combinations/…-0.tsv` (targets `perl=5.26,emboss=5.0.0`). |

**Which build applies:** a Galaxy job run before 2025-07-04 used `-0`; jobs from that date onward use `-1`. The workflow file is dated 2025-06-28, so check the job's "Job Dependencies / container" info to pin the right one. Both images contain EMBOSS 5.0.0, but the exact conda build inside each could not be confirmed without pulling layers. Single-package `quay.io/biocontainers/emboss:5.0.0--*` images also exist, for example `--hdff8610_6` and `--h362c646_6`. Galaxy does **not** use them, because the wrapper also requires perl.

**arm64:** there is no arm64 image. Bioconda has no `linux-aarch64` build of emboss 5.0.0 (only linux-64 and osx-64), so on Apple Silicon or arm64 hosts the image runs under amd64 emulation.

## Workflow steps (all in wf2; one parameter set)

tool_state: `reverse=yes`, `complement=yes`, `out_format1=fasta`.

| Step | Label | input1 ← | Rename (`out_file1`) |
|---|---|---|---|
| 42 | (none) | step 26 (tab2fasta) | — |
| 57 | (none) | step 45 `msp2_neg_strand_fasta` (tab2fasta) | — |
| 58 | revseq_glurp_oligo1 | step 49 (tab2fasta) | `revseq_msp1_oligo1` (sic) |
| 59 | revseq_glurp_oligo2 | step 50 (tab2fasta) | `revseq_msp1_oligo2` (sic) |
| 60 | msp1_revseq_msp1_oligo2 | step 52 (tab2fasta) | `msp1_revseq_msp1_oligo2` |
| 61 | msp1_revseq_msp1_oligo1 | step 54 (tab2fasta) | `msp1_revseq_msp1_oligo1` |

Steps 58 and 59 are labelled `glurp` but renamed `revseq_msp1_*`. This label/rename mismatch is in the published workflow. Their outputs feed step 64, `glurp_all_seqs_in_pos_strand_fasta`.
Every step runs as one job on a single dataset.

## Resolved command line (identical for all six steps)

```
revseq -sequence '<input1.fasta>' -outseq '<out_file1>' -reverse yes -complement yes -osformat2 fasta -auto
```

## Output naming and collection

The output is `out_file1`, written directly by `-outseq`. `emboss_format_corrector.py` (`exec_before_job`) sets the datatype from `out_format1`, here `fasta`. The content is not changed.

## Format and byte-identity notes

- **FASTA layout:** EMBOSS 5.0.0 writes 60 residues per line with no spaces, and the last line is shorter. See `test-data/emboss_revseq_out.fasta`: the input is in GenBank-style 10-column blocks and the output has 60 characters per line.
- **Header:** the header is `>` + ID + (` ` + description, if any). revseq in 5.0.0 does not add a "Reversed:" tag. The test data shows the description copied verbatim, e.g. `>Sequence 561 BP; …`.
- **Case:** case is preserved, so lowercase input gives lowercase reverse complement. IUPAC ambiguity codes are complemented by EMBOSS rules, for example R↔Y, K↔M, B↔V, D↔H, while N, S and W are unchanged.
- **Header parsing:** EMBOSS parses the FASTA header. IDs with `|` are treated as NCBI-style and can be rewritten. A second token that looks like an accession is re-emitted as accession/SV. Plain IDs round-trip unchanged. Compare headers byte-for-byte on the real data.
- **Input format:** EMBOSS auto-detects the input format because no `-sformat` is given. Galaxy dataset paths end in `.dat`.
- **No randomness and no threads.** The output is deterministic, but use EMBOSS 5.0.0, not 6.x. In 6.x, revseq gained a `-tag` qualifier that can change the description line, and other output details may differ. This is unverified, so do not substitute 6.x.
