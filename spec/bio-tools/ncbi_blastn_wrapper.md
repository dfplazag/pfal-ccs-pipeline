# NCBI BLAST+ blastn — `ncbi_blastn_wrapper` 2.16.0+galaxy0

| Item | Value |
|---|---|
| Tool Shed repo | `devteam/ncbi_blast_plus` @ `fc35ffc8c548` (rev 36, 2025-03-26) |
| Upstream source | https://github.com/peterjc/galaxy_blast/tree/master/tools/ncbi_blast_plus commit `eb397ba9bd3d2f3db13757f3bce094a89c4de9b3` |
| Local copy | `spec/galaxy-tools/devteam__ncbi_blast_plus/src/ncbi_blast_plus-fc35ffc8c548/tools/ncbi_blast_plus/ncbi_blastn_wrapper.xml` (+ `ncbi_macros.xml`) |
| Tool profile | 22.01 (`detect_errors="aggressive"`) |
| Requirement | `blast` = **2.16.0** (single requirement) |
| Container (Galaxy resolution) | `quay.io/biocontainers/blast:2.16.0--h66d330f_5` — digest `sha256:9dfc69f990c0aeb936276ee591ed32919a79f46dfa34060055e05a050a17959c`, linux/amd64 only, 248.8 MB |
| Other 2.16.0 builds on quay | `--h66d330f_4` (sha256:e6cc1db1…), `--hc155240_3`, `--hc155240_2`, `--h6f7f691_0` (all amd64 only) |
| arm64 | no arm64 image. A bioconda `linux-aarch64` build exists (`blast 2.16.0 h6a93c2d_5`, a different build) |

On usegalaxy.eu the container is the Singularity image
`/cvmfs/singularity.galaxyproject.org/all/blast:2.16.0--h66d330f_5`. It is picked by the
`cached_mulled_singularity` resolver, and Galaxy's `version_sorted` puts the highest build number
first. The CVMFS copy has been there since 2025-03-31.

## Workflow steps (Fast_complete_wf2…20250628.ga)

| Param set | Step | Label | query ← | subject ← | Rename |
|---|---|---|---|---|---|
| A | 67 | msp2_Sizevar_blast_12columns_alloligos | step 4 `msp2_genotyping_oligos` (input) | step 63 `msp2_all_seqs_in_pos_strand_fasta` (tp_cat) | output1 → `msp2_Sizevar_blast_12columns_alloligos` |
| A | 69 | glurp_Sizevar_blast_12columns_alloligos | step 2 `glurp_size_genotyping_oligos` | step 64 `glurp_all_seqs_in_pos_strand_fasta` | output1 → same as label |
| A | 71 | msp1_Sizevar_blast_12columns_alloligos | step 3 `msp1_genotyping_oligos` | step 65 `msp1_all_seqs_in_pos_strand_fasta` | output1 → same as label |
| B | 290 | msp2_blast_noise_reduction | step 287 (filter_by_fasta_ids) | step 201 `msp2_Fasta_pre_blastn_noise_reduction` (tab2fasta) | output1 → same as label |

Every step runs as one job on single datasets; none is mapped over a collection. The datasets are `fasta`, not `fasta.gz`, so the template's gunzip branches are never used.

### tool_state

Both sets share: `db_opts_selector=file` (FASTA subject from the history), `evalue_cutoff=0.001`,
`adv_opts_selector=advanced`, `filter_query=false`, `strand="-strand both"`, `max_hits=1000000`,
`identity_cutoff=95.0`, `parse_deflines=false`, `adv_optional_id_files_opts_selector=none`, and
`word_size`, `max_hsps`, `window_size`, `gapopen` and `gapextend` all null.

| | Set A (67, 69, 71) | Set B (290) |
|---|---|---|
| `blast_type` | `blastn-short` | `blastn` |
| `output.out_format` | `6` (standard 12 columns) | `ext` (extended 25 columns) |
| `ungapped` | true → `-ungapped` | false → (nothing) |
| `qcov_hsp_perc` | 100.0 | 95.0 |

## Resolved command lines

Galaxy turns template newlines into spaces. The order below is the template's order.
Null optional params render as `""` and emit nothing; float params render as Python
`str(float)` (`95.0`, `0.001`).

**Set A** (steps 67, 69, 71):
```
blastn -query '<query.fasta>' -subject '<subject.fasta>' -task 'blastn-short' -evalue '0.001' \
  -out '<output1>' -outfmt 6 -num_threads "${GALAXY_SLOTS:-8}" \
  -strand both -dust no -max_target_seqs '1000000' -perc_identity '95.0' -ungapped -qcov_hsp_perc '100.0'
```

**Set B** (step 290):
```
blastn -query '<query.fasta>' -subject '<subject.fasta>' -task 'blastn' -evalue '0.001' \
  -out '<output1>' -outfmt '6 std sallseqid score nident positive gaps ppos qframe sframe qseq sseq qlen slen salltitles' \
  -num_threads "${GALAXY_SLOTS:-8}" \
  -strand both -dust no -max_target_seqs '1000000' -perc_identity '95.0' -qcov_hsp_perc '95.0'
```

How each token renders:
- `@ADV_WORD_SIZE@` → nothing; `parse_deflines=false` renders `""`.
- `@ADV_ID_LIST_FILTER@` → nothing.
- `-window_size` is only emitted for dc-megablast, so neither set gets it.
- `max_hsps`, `gapopen` and `gapextend` → nothing.
- `-max_target_seqs` is used rather than `-num_descriptions`/`-num_alignments` because the output formats are 6 and ext.

## Output columns

- **Set A** (`-outfmt 6`): `qseqid sseqid pident length mismatch gapopen qstart qend sstart send evalue bitscore`. There are 12 columns, with no header line.
- **Set B** (`ext`): the 12 standard columns, then `sallseqid score nident positive gaps ppos qframe sframe qseq sseq qlen slen salltitles`. There are 25 columns, with no header line.

## Output naming and collection

There is a single output, `output1`, of datatype `tabular`. `change_format` only applies to formats 0, 2, 4 and 5. BLAST writes it directly through `-out`, and Galaxy stores those bytes unchanged. The default label `"<task> <query name> vs '<subject name>'"` is overridden by the workflow `RenameDatasetAction` (see table). Dataset names have no effect on content.

## Byte-identity notes

- **Binary version:** number formatting (pident, evalue, bitscore) and hit/HSP ordering depend on the BLAST+ version, so pin exactly 2.16.0. Using the same image digest is safest.
- **`-subject` (bl2seq) mode:** E-values use the size of each subject sequence, not a database search space. Do not swap in `makeblastdb` + `-db`, because evalue/bitscore filtering and ordering would change.
- **Threads:** usegalaxy.eu's TPV shared DB gives `cores: 10` for this tool, so `GALAXY_SLOTS=10`. In `-subject` mode BLAST+ ignores `-num_threads` (it prints a warning), so output does not depend on threads. On stderr, only `Error`/`Exception` lines fail the job under `aggressive` detection.
- **No randomness and no seed.** The output is deterministic for identical inputs and binary.
- **IDs:** with `parse_deflines=false`, `qseqid`/`sseqid` are the first whitespace-delimited token of each defline. `salltitles` in set B is the full subject title.
- **Empty result:** if there are no hits, the file is 0 bytes.
