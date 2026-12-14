# tp_sorted_uniq — "Unique occurrences of each record" 9.5+galaxy0

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/bgruening/text_processing/tp_sorted_uniq/9.5+galaxy0` |
| Repository | `bgruening/text_processing` @ `6073bb457ec0` |
| Local copy | `spec/galaxy-tools/bgruening__text_processing/unsorted_uniq.xml`. The id `tp_sorted_uniq` lives in **unsorted_uniq.xml**. `sorted_uniq.xml` is a different tool (`tp_uniq_tool`). |
| Requirements | conda `coreutils=9.5` (`sort`) |
| Used in | 4 steps (77, 168, 172, 174), 1 parameter set |

## 1. Command line (the only parameter set)

```
sort -u -f  -t '<TAB>' -k1,1 -o '<outfile>' '<infile>'
```

(`ignore_case=true` → `-f`; `is_numeric=false` → empty; `adv_opts=advanced`, `column_start=column_end=1`.)
No `LC_ALL` is set by the wrapper, so the **locale is whatever the job environment had**.

## 2. Computation

* Key = field 1 (TAB-separated, from line start to the first TAB, or the whole line if there is no TAB).
* `-f`: compare after mapping lowercase to uppercase. In the C locale this is ASCII `a-z` → `A-Z` byte-wise.
* `-u`: the last-resort comparison is disabled. Among lines with *equal folded keys*, only the
  **first one in input order** is output. GNU sort's merge is stable when `-u` is in effect.
* Output order: increasing folded key (memcmp of uppercased key bytes, then the shorter key first). There
  are no ties in the output.
* Every output line ends with `\n`. A final input line without `\n` gets one.
* Empty input → empty output.

Reference algorithm (C locale):
```
lines = input lines
stable_sort(lines, key = ascii_upper(field1(line)))   # bytes
output first line of every run of equal keys
```

## 3. Inputs in the workflow

The input is the output of `tp_easyjoin_tool` set #2 (steps 73/163/167/169). That output is already
sorted by `sort -f -k1,1` in C locale, with ties in whole-line byte order. So with C collation the input
order of each duplicate run is the easyjoin output order, which makes the "first occurrence" deterministic.

## 4. Hazards

1. **Locale-dependent order and dedup.** Unlike easyjoin, this tool does not force `LANG=C`. In a
   biocontainer with `--cleanenv` (Galaxy default) the locale resolves to C/POSIX. In a host conda
   environment with `LANG=en_US.UTF-8`, `-f` keys are compared with strcoll, and both the order and
   possibly the set of "equal" keys change.
   Example (C): `ABC_1`, `ABC_10`, `ABC_2`, `abd` (folded: `ABC_1 < ABC_10 < ABC_2 < ABD`).
   In en_US.UTF-8 punctuation weighs differently and the order can change.
   **Resolved for this dataset:** the C-locale algorithm in §2 reproduces all 4 reference outputs
   (steps 77, 168, 172, 174 in `tests/reference/wf2/run1`) byte-for-byte. Implement C.
2. Because `-f` folds case, `Read1` and `READ1` count as duplicates. Only the first, in input order, survives.
