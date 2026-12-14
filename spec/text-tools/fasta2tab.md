# fasta2tab — "FASTA-to-Tabular converter" 1.1.1

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/devteam/fasta_to_tabular/fasta2tab/1.1.1` |
| Repository | `devteam/fasta_to_tabular` @ `e7ed3c310b74` (hg rev 3, 2020-03-02; upstream tools-devteam `tools/fasta_to_tabular` commit `34a6c9f94a5722bb7d2f887618aafa410a770e91`) |
| Local copy | `spec/galaxy-tools/devteam__fasta_to_tabular/fasta_to_tabular.xml`, `fasta_to_tabular.py`, `test-data/` (11 fixtures) |
| Requirements | conda `python=3.7` |
| Used in | 9 steps (8 in wf2 + wf1 step 4), 1 parameter set: `descr_columns=1`, `keep_first=0` |

## 1. Command line

```
python '$TOOL_DIR/fasta_to_tabular.py' '<input>' '<output>' 0 1
```

## 2. Computation for `keep_first=0`, `descr_columns=1` (the only set used)

```
with open(output,'w') as out, open(input) as fh:          # text mode
    for i, line in enumerate(fh):                         # i counts ALL physical lines
        line = line.rstrip('\r\n')
        if not line or line.startswith('#'): continue     # blank and '#' lines skipped (anywhere)
        if line.startswith('>'):
            line = line.replace('\t', ' ')                # TABs in header -> single spaces
            if i > 0: out.write('\n')
            out.write(line[1:])                           # whole header minus '>' (keep_first=0 -> None)
            out.write('\t')
        else:
            out.write(line)                               # sequence lines concatenated verbatim
    if i > 0: out.write('\n')
```

Output for a normal FASTA: `header-without->` TAB `concatenated-sequence` `\n` per record.

Edge behaviour, reproduced exactly:
* **The leading-newline quirk.** The newline before a header is written when the header's *physical
  line index* `i > 0`. If the file begins with blank or `#` lines, the output starts with an **empty line**.
* **The final newline is written only if the file has ≥ 2 physical lines.** A one-line file containing
  just `>id` gives `id\t` with no `\n`.
* **Empty input file → crash** (`UnboundLocalError: i`) → exit 1 → Galaxy job **fails**.
  The Rust port should return an error, mirroring the downstream paused/failed state.
* Sequence text before the first header is written immediately, with no header and no newline.
* Case is preserved and whitespace inside sequence lines is kept (only `\r\n` is stripped at line end).
* Header: the TAB → space replacement happens before writing. Spaces and the rest of the description are kept.

## 3. Inputs in the workflows

tp_cat outputs (62–65 → 66, 68, 70, 72), EMBOSS transeq (166 → 171), OpenMS Digestor (185 → 190,
384 → 390), filter_by_fasta_ids `discarded` (359 → 360), and FASTQ-to-FASTA (wf1 step 3 → 4). Wrapped
FASTA (transeq wraps at 60 columns, Digestor may wrap) is unwrapped by concatenation.

## 4. Hazards

The empty-input crash, and the i>0 newline logic. Otherwise trivial.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

All 8 wf2 reference outputs reproduce byte-for-byte. The wf1 step cannot be checked because element data is not stored.
