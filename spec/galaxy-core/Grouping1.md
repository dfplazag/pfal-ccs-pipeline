# Grouping1: "Group data by a column and perform aggregate operations" (built-in)

* Pinned: **2.1.4** (wf1 step 6; wf2 steps 129, 199, 202, 205, 207, 247, 250, 252, 322, 343, 399).
  The server has 2.1.4: `tools/stats/grouping.xml`, profile 24.2,
  requirements `numpy 1.15.4`, `coreutils 8.31`, `detect_errors="exit_code"`.
* Upstream: `upstream/galaxy-release_26.1/tools/stats/grouping.{xml,py}`.
* Parameter sets: `Grouping1.params.json`. **Every** step uses one operation, `length` (Count), with
  `ignorecase=false`, `ignorelines=null` and `opround=no`. Only `groupcol`/`opcol` vary:
  (1,1) wf1; (2,2) step 129; (2,1) steps 199/399; (31,1); (32,1); (39,1).
* Every wf2 Grouping1 step **maps over a per-sample (or per-protein-variant) list** produced by
  `tp_split_on_column`. wf1 step 6 runs on a single dataset (the collapsed collection).

## Command

```
python grouping.py '$out_file1' '$input1' '$groupcol' '$ignorecase' '$ignorelines' '<optype>,<opcol>,<opround>,<opdefault>' ...
```
`ignorecase` renders `1`/`0`. An unselected `ignorelines` renders the literal `None`. An empty `opdefault`
renders as an empty string, so the op argument looks like `length,1,no,`.

## Algorithm (exact)

1. `ignorelines`: if `argv[5] != "None"` and non-empty, lines whose **first character** is one of
   the given ASCII codes are removed (into `input_cleaned.tsv`). Not used here.
2. Ops are parsed from `argv[6:]`: `op,col,round,default` (`default` → float or None).
3. **Sort**: `sort -t '\t' -k<g>,<g> -o <tmp> <input>` (plus `-f` if ignorecase), run via
   `subprocess` with the job environment (§Locale). No `-s`, so lines with equal keys are ordered by
   whole-line comparison (last-resort compare). That only affects order *within* a group.
   A non-zero exit from sort → `stop_err` → exit 1 → job failed.
4. Python reads the sorted temp file in text mode (UTF-8, universal newlines) and runs
   `itertools.groupby(lines, key)` with
   `key(line) = line.rstrip("\r\n").split("\t")[g-1]` (`.lower()` if ignorecase).
   **If a line has fewer than g fields → `stop_err` → exit 1 → job fails.** This includes empty lines when
   g > 1: GNU sort puts them first (empty key).
5. For each group, in sorted order:
   * `out = key` (the raw field, *not* stripped. If ignorecase, it is the **lower-cased** key, unlike the
     help text example);
   * for each op, collect `fields[col-1].strip()` from every line of the group (`IndexError` → stderr message,
     exit 1);
   * `length` → `len(values)`, i.e. the number of lines in the group, printed with `%s`;
   * the other ops, for reference: `mode` → all modes joined by `,` in first-seen order; `random` →
     `random.choice` (not reproducible); `cat` → `,`.join(values in sorted-file order); `cat_uniq` →
     `,`.join(`numpy.unique` = sorted unique); `unique` → number of distinct values; numeric ops
     (`mean median max min sum std` = `numpy.<op>` over floats, `opdefault` replaces non-floats,
     otherwise exit 1) → `"%g" % v` (6 significant digits, e.g. `0.123457`, `1.23457e+06`), or
     `int(round(v))` if opround=yes (round half to even);
   * write `out + "\t" + "\t".join(results) + "\n"`.
6. Empty input → no groups → **0-byte output**, and the job is ok.
7. stdout `--Group by c<g>: count[c<col>] ` → dataset info, not in the file.

So for every step in these workflows, the output is:

```
for each distinct value k of column g, in sort order:   k \t <number of lines with column g == k> \n
```

## Locale / ordering (critical for byte identity)

The order of output lines is GNU `sort -t '\t' -k g,g` order under the job's locale. Galaxy runs the
tool in its biocontainer/mulled image through Singularity/Apptainer with `--cleanenv` (Galaxy's default,
`singularity_util.DEFAULT_CLEANENV = True`). These images contain no locales other than C/POSIX, so the
effective collation is **C = unsigned byte order**. Under C, `-k g,g` compares the bytes of field g
(memcmp; on a common prefix the shorter field comes first). Grouping/equality is exact byte equality.

* Byte order puts digits < uppercase < `_` < lowercase. For example `FC27R_…` < `ICR_…` < `K1R_…`, and
  `S10` < `S2`.
* **Gap:** confirmed only by reasoning (container env + `--cleanenv`), not by an observed usegalaxy.eu
  output. Verify on one real output that has mixed-case or punctuation keys. If the server ran with
  `en_US.UTF-8`, the order would be locale collation instead (case-insensitive first pass, punctuation
  ignored).

## Rust implementation

```
read lines (split on \n, \r\n, \r); for each line: key = field[g-1] (fail if missing)
count[key] += 1 (key compared as exact bytes, without '\r\n')
emit keys sorted by byte order: "{key}\t{count}\n"
```
Edge-case parity: GNU sort's key for the *last* field includes a trailing `\r` (CRLF input) but the
Python key strips it. Ignore this unless the inputs contain CR. tp_split_on_column outputs are LF-only.
