# bg_uniq — "Unique occurrences of each record" 0.3

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/bgruening/unique/bg_uniq/0.3` |
| Repository | `bgruening/unique` @ `7ce75adb93be` (hg rev 1, 2013-09-08, "Uploaded"; no upstream commit recorded) |
| Local copy | `spec/galaxy-tools/bgruening__unique/uniq.xml`, `uniq.py` |
| Requirements | **none declared.** `python` and `sort` come from whatever the job environment provides: the Galaxy server's default container or the compute-node host. Versions and locale are unknown. |
| Used in | 5 steps (wf2), 3 parameter sets |

## 1. Command line

```
python $TOOL_DIR/uniq.py false false <column_start> <column_end> <outfile> <input>
```

`uniq.py` builds and runs (`subprocess.call(..., shell=True)`, return code ignored):

```
sort -u   -t '<TAB>' -k<start>,<end> -o <outfile> <input>
```

(`is_numeric` and `ignore_case` are both `false` and become empty strings.) **No `LC_ALL` is set.** Paths
are unquoted.

## 2. Computation (GNU sort semantics)

* Key = from the start of field `start` to the end of field `end`, **including the TAB characters
  between them**. With `-t`, a field begins right after the preceding TAB.
* `-u`: output only the **first line in input order** of each run of lines with equal keys. There is
  no last-resort comparison.
* Output sorted by key. In the C locale that is memcmp, then shorter first. Every line is
  `\n`-terminated. Empty input → empty output.
* The sort's exit status is ignored (`subprocess.call`), so a sort failure would leave an empty or
  missing output without failing the Python step.

## 3. Parameter sets used

| set | key | steps (input) | input columns |
|---|---|---|---|
| #1 | `-k1,4` | 284, 289 (filter_tabular #25: cols 2,8,37,40) | 4 → key = whole line |
| #2 | `-k2,3` | 366 (filter_tabular #28: cols 39,10,2) | 3 → unique on (c2,c3), keep first c1 |
| #3 | `-k1,3` | 367 (#28), 368 (filter_tabular #30: cols 39,10,5) | 3 → key = whole line |

The outputs go to addValue `iterate=yes` (steps 288, 292, 369–371), which numbers the lines `-0`, `-1`, ….
**The sort order therefore determines the sequence-variant numbering** used in FASTA headers and
phylogenies.

## 4. Hazards

1. **Unknown locale and coreutils version.** This is the single largest reproducibility risk among these
   tools: the tool has no container pin. Under C, uppercase sorts before lowercase, digits before
   letters, and `_` (0x5F) between them, all byte-wise. Under en_US.UTF-8 (glibc), comparison is
   multi-level and nearly case-insensitive. Example keys:
   * C: `FC27R_10 < FC27R_2 < IC_1 < ic_1`, and `Ab < aa`.
   * en_US: `FC27R_10 < FC27R_2 < ic_1 < IC_1` (lowercase first at the tertiary level), and `aa < Ab`
     (primary letters compared first).
   For key `-k2,3` in set #2, the TAB inside the key also weighs differently.
   **Resolved for this dataset:** the C-locale `sort -u` semantics reproduce all 5 reference
   outputs (steps 284, 289, 366, 367, 368) byte-for-byte, and the downstream addValue numbering matches too.
   Order evidence: `109_…` precedes `10_…`, which modern glibc en_US would reverse. Implement C.
2. Which duplicate is kept (set #2) depends on input order, which comes from the upstream filter_tabular
   output order, itself coming from easyjoin's C-locale order.
