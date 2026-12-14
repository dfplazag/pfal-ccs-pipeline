# tp_cat — "Concatenate datasets tail-to-head (cat)" 9.5+galaxy0

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/bgruening/text_processing/tp_cat/9.5+galaxy0` |
| Repository | `bgruening/text_processing` @ `6073bb457ec0` (see `spec/galaxy-tools/bgruening__text_processing/PROVENANCE.json`) |
| Local copy | `spec/galaxy-tools/bgruening__text_processing/cat.xml` |
| Requirements | conda `coreutils=9.5` (`cat`) |
| Used in | 4 steps (62, 63, 64, 65 in `Fast_complete_wf2…`), 1 parameter set |

## 1. Command line

```
cat '<inputs[0]>' >> '<out_file1>' && cat '<inputs[1]>' >> '<out_file1>' && ... && exit 0
```

`inputs` is a `multiple="true"` data parameter. The `queries` repeat is empty in all steps.

## 2. Computation / formatting

* Raw byte concatenation, with no newline normalisation. If an input lacks a final `\n`, its last line is
  glued to the first line of the next input. Here the inputs are `tab2fasta` and EMBOSS `revseq`
  outputs, which always end with `\n`.
* **Order = order of the connections in the `.ga` `input_connections["inputs"]` list.** Galaxy creates
  the step connections in this order on import and feeds multi-input data parameters in connection
  order. This is assumed, not tested; confirm with one real output (the first FASTA record tells which
  input came first). The order per step is:

| step | label | inputs in order |
|---|---|---|
| 62 | csp_all_seqs_in_pos_strand_fasta | 42 (revseq), 56 (tab2fasta) |
| 63 | msp2_all_seqs_in_pos_strand_fasta | 44 (tab2fasta), 57 (revseq) |
| 64 | glurp_all_seqs_in_pos_strand_fasta | 48, 51 (tab2fasta), 58, 59 (revseq) |
| 65 | msp1_all_seqs_in_pos_strand_fasta | 53, 55 (tab2fasta), 60, 61 (revseq) |

  Step 62 puts revseq *before* tab2fasta. The other steps put tab2fasta first. Keep this exact order.
* Empty inputs contribute 0 bytes. If all inputs are empty, the output is empty.
* Output datatype comes from the first input (format_source).

## 3. Hazards

None in the computation. The only risk is input ordering. Also, a missing trailing newline in an upstream
EMBOSS output would merge two lines.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

All 4 reference outputs reproduce byte-for-byte using the `input_connections` order, which confirms the ordering assumption.
