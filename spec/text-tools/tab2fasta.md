# tab2fasta — "Tabular-to-FASTA" 1.1.1

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/devteam/tabular_to_fasta/tab2fasta/1.1.1` |
| Repository | `devteam/tabular_to_fasta` @ `0a7799698fe5` (hg rev 1, 2020-02-05; upstream tools-devteam `tools/tabular_to_fasta` commit `01140c0ac1a926856c55853a0028e5d44935d9e6`) |
| Local copy | `spec/galaxy-tools/devteam__tabular_to_fasta/tabular_to_fasta.xml`, `tabular_to_fasta.py`, `test-data/` |
| Requirements | conda `python=3.7` |
| Used in | 22 steps, 8 parameter sets |

## 1. Command line

```
python '$TOOL_DIR/tabular_to_fasta.py' '<input>' <title_col> <seq_col> '<output>'
```

`title_col` is a multi-select `data_column`. Galaxy renders it comma-joined in the stored order. The `.ga`
stores both `"1,2"` and `["6"]`, which render as `1,2` and `6`.

## 2. Computation

```
for i, line in enumerate(open(input)):          # text mode
    line = line.rstrip('\r\n')
    if line and not line.startswith('#'):
        fields = line.split('\t')
        title = [fields[int(j)-1] for j in title_col.split(',')]   # IndexError -> line skipped
        seq   = fields[seq_col-1]                                   # IndexError -> line skipped
        if title[0].startswith('>'): title[0] = title[0][1:]        # only ONE leading '>' and only on the first title field
        write('>' + '_'.join(title) + '\n' + seq + '\n')
```

* Sequence is written on one line. No wrapping, no case change. An empty sequence gives an empty line.
* Empty lines, `#` lines, and lines with missing columns are skipped. A summary goes to stdout only.
* Empty input → empty output (0 bytes).

## 3. Parameter sets used

| set | title cols | seq col | header produced | steps |
|---|---|---|---|---|
| #1 | 1,2 | 3 | `>c1_c2` | 26 |
| #2 | 6 | 3 | `>c6` | 44, 45, 294, 303, 378, 379, 380 |
| #3 | 1 | 2 | `>c1` | 48–55 |
| #4 | 6 (list form) | 3 | `>c6` | 56 |
| #5 | 6 | 2 | `>c6` | 161 |
| #6 | 1 (list form) | 2 | `>c1` | 180 |
| #7 | 1 | 35 | `>c1` | 201 |
| #8 | 11 | 3 | `>c11` | 283, 357 |

Sets #2 and #4 (and #3/#6) differ only in how the `.ga` serialises the value. They behave the same.

## 4. Hazards

None significant. Only the first title field loses a leading `>`, and only one `>` character.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

All 22 reference outputs reproduce byte-for-byte.
