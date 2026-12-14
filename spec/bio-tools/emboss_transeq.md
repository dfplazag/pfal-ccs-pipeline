# EMBOSS transeq — `EMBOSS: transeq101` 5.0.0

| Item | Value |
|---|---|
| Tool Shed repo | `devteam/emboss_5` @ `ce385837c160`. This is the same repository as revseq; see `emboss_revseq.md` for provenance. |
| Local copy | `spec/galaxy-tools/devteam__emboss_5/src/emboss_5-ce385837c160/emboss_transeq.xml` |
| Tool profile | none (legacy). `detect_errors="aggressive"` |
| Requirements | `emboss` = **5.0.0**, `perl` = **5.26** |
| Container | `quay.io/biocontainers/mulled-v2-d7b6982b52f20b35fcbe3a2dcac917d683d5f7d9:141d853a536dd1614dcc5311f82f5dc0eb17e776-1` (digest `sha256:0c23d55e…41bd3`, 2025-07-04). The `-0` build (`sha256:6b0c4d18…9513c`, 2020) applies to runs before 2025-07-04. Both are linux/amd64 only. Details are in `emboss_revseq.md`. |
| arm64 | none (image or conda) |

## Workflow steps (wf2; one parameter set)

tool_state: `frame=1`, `table=0` (Standard), `regions=""`, `trim=yes`, `clean=yes`, `alternative=no`, `out_format1=fasta`.

| Step | Label | input1 ← | Rename / workflow output |
|---|---|---|---|
| 166 | csp_protseqs | step 161 `csp_fasta_dnaseqs_pre_MAFFT_wo_root` (tab2fasta) | `out_file1` → `csp_protseqs` (workflow output label `csp_protseqs`) |
| 358 | msp2_protseqs_fasta | step 357 `msp2_fasta_reads_postsizevar_postseqvar_thresholding_r2` (tab2fasta) | `out_file1` → `msp2_protseqs_fasta` |

Both steps run as one job on a single dataset.

## Resolved command line (both steps)

```
transeq -sequence '<input1.fasta>' -outseq '<out_file1>' -frame 1 -table 0 -trim yes -clean yes -alternative no -osformat2 'fasta' -auto
```
`-regions` is omitted because `str(regions).strip()` is empty.

## Output naming and collection

The output is `out_file1`, written directly by `-outseq`. Its datatype is `fasta`, set by `emboss_format_corrector.py`.

## Format and byte-identity notes

- **IDs:** the output ID is the input ID with `_1` appended (the frame suffix), and the description is copied. See `test-data/emboss_transeq_out.fasta`, where `>Sequence 561 BP; …` becomes `>Sequence_1 561 BP; …`. Downstream tools see the `_1` IDs.
- **Layout:** the protein is written in uppercase, 60 residues per line.
- **`-clean yes`:** every stop codon (`*`) becomes `X`.
- **`-trim yes`:** trailing `X` and `*` characters are removed from the right end. So a terminal stop, which becomes X after cleaning, and trailing unknowns are dropped, while internal stops stay as `X`.
- **Ambiguous codons:** codons containing N or IUPAC codes translate to `X` unless they are unambiguous under table 0. Trailing partial codons (length not divisible by 3) are handled by EMBOSS's `ajTrn` code. Do not reimplement translation; run the same EMBOSS 5.0.0 binary.
- **Header parsing:** as with revseq, a `|` in IDs triggers NCBI-style parsing, and accession-like second tokens are re-emitted.
- **No randomness and no threads.** The output is deterministic for the same binary.
