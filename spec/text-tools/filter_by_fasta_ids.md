# filter_by_fasta_ids — "Filter FASTA on the headers and/or the sequences" 2.3

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/galaxyp/filter_by_fasta_ids/filter_by_fasta_ids/2.3` |
| Repository | `galaxyp/filter_by_fasta_ids` @ `dff7df6fcab5` (hg rev 5, 2019-05-15; upstream galaxyproteomics/tools-galaxyp `tools/filter_by_fasta_ids` commit `f608f41d45664d04d3124c6ebc791bf8a566b3c5`) |
| Local copy | `spec/galaxy-tools/galaxyp__filter_by_fasta_ids/filter_by_fasta_ids.xml`, `filter_by_fasta_ids.py`, `test-data/` (18 fixtures) |
| Requirements | conda `python=3.6.5` |
| Used in | 6 steps (wf2), 5 parameter sets |

## 1. Command lines

| set | command (after `python '$TOOL_DIR/filter_by_fasta_ids.py' -i '<input>'`) | steps |
|---|---|---|
| #1 | `--dedup -o '<output>'` | 287 |
| #2 | `--header_regexp 'K1R' -o '<output>' -d '<discarded>'` | 306 |
| #3 | `--header_regexp 'MAD20R' -o '<output>' -d '<discarded>'` | 310 (input = 306 `discarded`) |
| #4 | `--sequence_regexp 'X' -o '<output>' -d '<discarded>'` | 359 (downstream uses `discarded`) |
| #5 | `--header_regexp 'FC27R' -o '<output>' -d '<discarded>'` | 382, 385 |

## 2. Computation

FASTA reader (text mode):
* The first line must start with `>`; otherwise `AssertionError` → job fails. Empty file → no records.
* `header = line.rstrip()`. That strips **all** trailing whitespace, including spaces and TABs.
* Sequence lines: each line until the next `>` line, stored as `line.rstrip()`. **Blank lines are kept
  as empty parts.** `sequence = ''.join(parts)`.

Per record, in input order:
* `--header_regexp P`: keep iff `re.search(P, header)`. The header includes the leading `>`.
* `--sequence_regexp P`: keep iff `re.search(P, sequence)` on the joined sequence.
* `--dedup` (only checked for kept records): skip the record if an identical `sequence` (exact,
  case-sensitive) was already **output**. It is not written to `discarded`.
* Kept → `output`. Not kept → `discarded` (if `-d`).
* Writing: `header + '\n'`, then each original part + `'\n'`. **The original line wrapping is
  preserved.** Blank lines are reproduced, and trailing whitespace is removed from each line.
* Summary counts go to stdout only.

## 3. Hazards

* Patterns are plain literals (`K1R`, `MAD20R`, `FC27R`, `X`), so Python `re` and Rust `regex` agree.
  Matching is substring, anywhere in the header (or sequence).
* Set #4: transeq writes `*` for stop codons and `X` for unknown/ambiguous codons. The step keeps
  records **containing `X`** in `output`. The workflow uses `discarded` (records without `X`).
* The Galaxy sanitizer removes `'` from the regexp. Not relevant here.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

All 11 reference outputs (`output` and `discarded`) reproduce byte-for-byte.
