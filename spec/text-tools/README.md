# Galaxy Tool Shed text-processing tools: behavioural spec for byte-identical reproduction

Scope: the 16 Tool Shed text-processing tools (14 repositories) used by
`galaxy/workflows/Fast_complete_wf2_msp2_csp_msp1_glurp_v3_FPR0_001_20250628.ga` (wf2) and
`galaxy/workflows/wf1_msp2_genotyping_renaming_cov_threshold_20250628.ga` (wf1). These are the steps the
Rust CLI must reproduce.

Out of scope (covered elsewhere):
* Galaxy built-ins: `Filter1`, `Grouping1`, `cat1`, `trimmer`, `__FILTER_EMPTY_DATASETS__`, `__EXTRACT_DATASET__`, `__RELABEL_FROM_FILE__`.
* Bioinformatics tools: BLAST, EMBOSS, MAFFT, IQ-TREE, IEDB, OpenMS.

## Provenance

* The Tool Shed archive endpoint (`/repos/<owner>/<name>/archive/<cs>.tar.gz`) and the raw-file
  endpoints now return **HTTP 403 (login required)**. The anonymous Mercurial wire protocol still works.
  Each repository was therefore `hg clone`d from `https://toolshed.g2.bx.psu.edu/repos/<owner>/<name>`.
  **All 14 pinned changesets were found** and exported with `hg archive`. No GitHub fallback was needed.
* The upstream git commit of each changeset (from the planemo commit message) is recorded in
  `spec/galaxy-tools/<owner>__<name>/PROVENANCE.json`, together with the full node, per-file sha256, and
  a deterministic `content_manifest_sha256`.
* Upstream sources of two requirements are saved under `_requirements/` for exact porting:
  * `galaxy_sequence_utils` 1.1.5 from PyPI.
  * pandas 1.2.4 `tokenizer.c`, which contains `precise_xstrtod`.
* No downloaded script was executed. The only things run were stock numpy 2.1.0 (from PyPI), to
  confirm the `format_float_positional` outputs quoted in `Add_a_column1.md`, and the independent
  oracle described below.

## Validation against the usegalaxy.eu reference run (tests/reference, Galaxy 26.1, 2026-11-27)

`validation/conform_reference.py` re-implements every tool **from these spec documents** (pure Python
stdlib; it does not use the Galaxy scripts). It then compares byte-for-byte with the downloaded Galaxy outputs:

```
python3 -I spec/text-tools/validation/conform_reference.py <PROJ> wf2 run1    # and: ... wf1 run1
```

Results (`run1`):

**wf2: 328/328 compared outputs are byte-identical.** Per tool (datasets or collection elements):

| tool | identical outputs |
|---|---|
| filter_tabular | 77 |
| table_compute | 61 (54 normalisation elements, 6 counts, select `1:35` incl. float re-formatting) |
| tp_easyjoin_tool | 43 |
| mergeCols1 | 36 |
| tab2fasta | 22 |
| collection_column_join | 17 |
| tp_split_on_column | 14 (incl. element order) |
| filter_by_fasta_ids | 11 |
| Add_a_column1 | 10 |
| collapse_dataset | 9 |
| fasta2tab | 8 |
| addValue | 7 |
| bg_uniq | 5 |
| tp_cat | 4 |
| tp_sorted_uniq | 4 |

**wf1: 4/4.** filter_tabular 1, plus table_compute mean/SD/threshold: `42.12500000000000000000`,
`35.26810578574196597401`, `112.66121157148393194802`, from n = 8 water controls.

Not verifiable:
* wf1 `fastq_to_fasta`, `fasta2tab` and `collapse_dataset`: the reference stores only element
  identifiers for those collections, not the element data.
* wf2 `collection_column_join` steps 237 and 240: these **errored in Galaxy** because their input
  collections were empty (see `collection_column_join.md`).

What the reference settles:
* **C/byte collation reproduces all sort-dependent outputs**, including tp_sorted_uniq and bg_uniq.
  `109_…` sorts before `10_…`, which rules out glibc ≥ 2.28 en_US. The data here would not
  distinguish C from old-glibc en_US, so C is safe.
* The `"437."` / `"-1."` column_maker format.
* The `%.6f` re-formatting in the table_compute select step (`3.17e-11` → `0.000000`).
* The filename-sorted split order.
* Element identifiers may carry **trailing spaces**: Digestor headers give `…_E1_1_1 `, and these
  propagate into collection_column_join headers.

## Files

* `<tool>.md`: command line, computation, byte-level output rules, edge cases, hazards.
* `<tool>.params.json`: every distinct parameter set from the `.ga` `tool_state` (cleaned), with
  step ids, labels, input connections (in order), post-job actions, and `resolved` (the command line
  and config files Galaxy renders for that set).
* `validation/conform_reference.py`: executable oracle of this spec (see above). Usable as a test
  generator for the Rust CLI.

## Summary table

| tool (short id) | version | repo @ changeset | runtime | steps / sets | key output rules | hard parts |
|---|---|---|---|---|---|---|
| [tp_easyjoin_tool](tp_easyjoin_tool.md) | 9.5+galaxy0 | bgruening/text_processing @ 6073bb457ec0 | Perl 5.32 wrapper → GNU `sort` + `join` (coreutils 9.5), `LANG=C` | 43 / 10 | `-o auto` column count from the first sorted line; **empty fields → filler**; cross product; key order = bytes, ties = whole-line bytes | locale (LC_ALL would override); tie order; filler substitution; `-v 1` padding |
| [tp_cat](tp_cat.md) | 9.5+galaxy0 | bgruening/text_processing @ 6073bb457ec0 | `cat` | 4 / 1 | raw concatenation in `input_connections` order | input order only |
| [tp_sorted_uniq](tp_sorted_uniq.md) | 9.5+galaxy0 | bgruening/text_processing @ 6073bb457ec0 (`unsorted_uniq.xml`) | `sort -u -f -t TAB -k1,1` | 4 / 1 | first occurrence per case-folded key; output sorted by folded key | **no LC_ALL**: collation depends on job env (reference matches C) |
| [filter_tabular](filter_tabular.md) | 3.3.1 | iuc/filter_tabular @ 90f657745fea | Python 3.7 (`re`) | 58 / 31 | `#` and empty lines dropped; **filter result `''` drops the line**; `'\t'.join + '\n'` | missing column → job failure; Python `re` (simple patterns, Rust-compatible) |
| [addValue](addValue.md) | 1.0.1 | devteam/add_value @ 023f0a3760b3 | Perl 5.26 | 7 / 2 | `chop` + `\t<value>\n`; counter `-0,-1,…` for empty exp | `chop` eats the last char when there is no final `\n`; numbering inherits bg_uniq order |
| [mergeCols1](mergeCols1.md) | 1.0.2 | devteam/merge_cols @ dd40b1e9eebe | Python 3.7 | 36 / 11 | line + TAB + concatenation (no separator); `#`/empty lines dropped | none |
| [tab2fasta](tab2fasta.md) | 1.1.1 | devteam/tabular_to_fasta @ 0a7799698fe5 | Python 3.7 | 22 / 8 | `>t1_t2…\nSEQ\n`; one leading `>` stripped from the first title field | none |
| [fasta2tab](fasta2tab.md) | 1.1.1 | devteam/fasta_to_tabular @ e7ed3c310b74 | Python 3.7 | 9 / 1 | `header\tSEQ\n`; header TABs → spaces | **empty input → crash (job fails)**; newline logic keyed on physical line index |
| [tp_split_on_column](tp_split_on_column.md) | 0.6 | bgruening/split_file_on_column @ ff2a81aa3f08 | gawk 5.1.0 | 14 / 4 | one file per value, lines verbatim | **collection order = sorted filenames `"<value>.tabular"`** |
| [Add_a_column1](Add_a_column1.md) | 2.1 | devteam/column_maker @ aff5135563c6 | Python 3.12 `eval`, numpy 2.1.0 | 10 / 5 | originals verbatim; new col `format_float_positional` (**`1.0 → "1."`**) or `str()` | needs **Galaxy column_types metadata**; Python semantics (true division, ZeroDivision → failure) |
| [table_compute](table_compute.md) | 1.2.4+galaxy1 | iuc/table_compute @ 56a8da1f2243 | pandas 1.2.4 / numpy 1.19.2 | 19 / 7 | `to_csv` with `float_format='%.Nf'` (N = 6/10/20), no header; index only when `output_headers_row` | **dtype inference reformats floats (select 1:35)**; `precise_xstrtod`; numpy summation; `""` single-empty-field rows; NaN/empty → failure |
| [collapse_dataset](collapse_dataset.md) | 5.1.0 | nml/collapse_collections @ 90981f86000f | gawk 5.1.0 | 10 / 1 | `"<identifier>\t" + line` for each element in collection order; empty element → `"<id>\t\n"` | element order and identifiers must be supplied |
| [collection_column_join](collection_column_join.md) | 0.0.3 | iuc/collection_column_join @ 3ddd99c7efee | sh + coreutils 8.25 (`LC_ALL=C sort/join`, `paste`) | 19 / 2 | header `#KEY` + identifier per column; outer-join fold with `-o auto`, filler `0` or `""` | column order = collection order; empty cells → filler |
| [bg_uniq](bg_uniq.md) | 0.3 | bgruening/unique @ 7ce75adb93be | Python → `sort -u -t TAB -kA,B` (unpinned host sort) | 5 / 3 | first occurrence per key; sorted by key | **no requirements and no LC_ALL** → locale and version unknown (reference matches C); drives variant numbering |
| [filter_by_fasta_ids](filter_by_fasta_ids.md) | 2.3 | galaxyp/filter_by_fasta_ids @ dff7df6fcab5 | Python 3.6.5 | 6 / 5 | records copied with original wrapping, lines `rstrip()`ed; regex `search` on header/sequence; dedup on sequence | none (literal patterns) |
| [fastq_to_fasta_python](fastq_to_fasta_python.md) | 1.1.5+galaxy2 | devteam/fastqtofasta @ ac3fed111eb6 | galaxy_sequence_utils 1.1.5 | 1 / 1 | `>` + header[1:] + `\n` + seq + `\n` (multi-line seq joined) | none |

Total: 267 tool steps, 260 in wf2 and 7 in wf1 (fastq_to_fasta, fasta2tab, collapse_dataset,
filter_tabular, 3× table_compute). There are 93 distinct parameter sets in all.

## Cross-cutting reproduction hazards (ranked)

1. **Collation and locale of `sort`.**
   * `collection_column_join` forces `LC_ALL=C`.
   * `easyjoin` forces only `LANG=C`, so an inherited `LC_ALL` would win.
   * `tp_sorted_uniq` and `bg_uniq` force nothing. `bg_uniq` also has no container and an unknown
     coreutils.
   Galaxy itself sets no locale, and Singularity runs with `--cleanenv`, so C/byte order is the
   working assumption.
   Byte order vs en_US.UTF-8 differs, e.g. `Ab < aa` vs `aa < Ab`, and `IC_1 < ic_1` vs `ic_1 < IC_1`.
   This changes row order and the **`-0/-1/…` sequence-variant numbering** (bg_uniq → addValue → FASTA
   headers → MAFFT/IQ-TREE).
   *Checked against the reference run: C reproduces every output. Implement C and do not emulate
   locales.* Inputs with mixed-case leading characters could still reveal an old-glibc en_US job
   environment; the reference data contain none.
2. **pandas (table_compute).**
   * `'%.Nf'` fixed decimals; precision 20 exposes every bit.
   * Per-column dtype inference makes the "select columns 1:35" step re-print float columns
     (`98.765 → 98.765000`, `1e-150 → 0.000000`).
   * Floats are read with `precise_xstrtod`: 17-digit truncation, not correctly rounded.
   * mean/std use the numpy two-pass variance with pairwise summation.
   * The csv writer emits `""` for a row holding a single empty field (NaN). The re-read then fails.
3. **Python expression evaluation (column_maker).** Python 3 true division, `abs`, int/float typing from
   **Galaxy `column_types` metadata**. That metadata comes from Galaxy's `Tabular.set_meta`: the type is
   the most general seen in lines 2…N, and the first line is used only as a fallback. Formatting uses
   numpy `format_float_positional` (trailing `.`) or Python `repr`.
4. **GNU join details.** `-o auto` (from the first line after sorting), **every empty field printed as the
   filler**, cross products for duplicate keys, ties broken by whole-line byte order (not input order).
5. **Galaxy collection semantics.**
   * `tp_split_on_column` element order is `sorted(filenames)`, which include the `.tabular` suffix.
   * collapse/column-join follow the collection order and print element identifiers.
   * `tp_cat` multi-inputs follow the `input_connections` order.
6. **Failure semantics.** In Galaxy a failed job stops downstream steps, so the Rust CLI should exit
   non-zero in the same situations:
   * fasta2tab on empty input;
   * filter_tabular `select_columns` beyond the line length;
   * column_maker division by zero, ragged lines, or `float('NA')`;
   * table_compute with empty input or a single water control (NaN std → `""` → TypeError);
   * pandas `ParserError` on ragged lines;
   * collection_column_join on an **empty collection**. This is observed in the reference: steps 237
     and 240 errored, and downstream steps were skipped.
7. **Line-level normalisation.**
   * Python tools read in universal-newline text mode (`\r` alone splits a line).
   * filter_tabular, mergeCols, tab2fasta, column_maker and fasta2tab drop `#` and empty lines.
   * All tools emit `\n` line endings and add a final newline, except fasta2tab on a one-line file.

## Gaps / open questions

* **Effective job locale** on usegalaxy.eu is not recorded. The reference run is consistent with C
  (above), but it cannot rule out old-glibc en_US for inputs it does not contain, such as mixed-case
  leading characters.
* The reference run used **Galaxy 26.1** (`tests/reference/wf2/run1/invocation.json`). The spec was
  read against release_24.2/25.0 sources (`Tabular.set_meta`; discovery sorts by filename). The
  matches above show no behavioural drift for these steps.
* bg_uniq's runtime (`python`, `sort` binary and version) is unpinned. The reference outputs match GNU
  `sort -u` semantics in C.
* table_compute's Python version is unpinned (3.7–3.9 from the pandas 1.2.4 container); no effect expected.
* The pandas 1.2.4 behaviour is derived from source (tokenizer.c, parsers.pyx, nanops, csv writer).
  pandas was not executed: there is no arm64 wheel. The behaviours that matter here are confirmed by
  the reference outputs. Two paths are **not exercised** by the reference data:
  * the `precise_xstrtod` vs correctly-rounded difference (both give the same threshold here);
  * pairwise vs sequential summation for n ≥ 9.
  The Rust port should still implement the pandas algorithms.
* wf1 collection-internal steps (fastq→fasta→tabular→collapse) cannot be checked because element data is
  not in `tests/reference`. Element identifiers and order come from the input collection plus the
  renaming table, and the Nextflow layer must pass them explicitly.
