# fastq_to_fasta_python — "FASTQ to FASTA converter" 1.1.5+galaxy2

| | |
|---|---|
| Tool id | `toolshed.g2.bx.psu.edu/repos/devteam/fastqtofasta/fastq_to_fasta_python/1.1.5+galaxy2` |
| Repository | `devteam/fastqtofasta` @ `ac3fed111eb6` (hg rev 5, 2024-10-04; upstream galaxyproject/tools-iuc `tool_collections/galaxy_sequence_utils/fastqtofasta` commit `bb5df9e62585e12f08dfc0a9f86eec8e205b4845`) |
| Local copy | `spec/galaxy-tools/devteam__fastqtofasta/fastq_to_fasta.xml`, `macros.xml`, `test-data/`. The relevant library sources of the requirement are in `_requirements/galaxy_sequence_utils-1.1.5/` (PyPI sdist, sha256 recorded). |
| Requirements | conda `galaxy_sequence_utils=1.1.5` (entry point `gx-fastq-to-fasta` = `galaxy_utils.sequence.scripts.fastq_to_fasta:main`) |
| Used in | 1 step (wf1 step 3, mapped over the relabelled FASTQ collection), 1 parameter set |

## 1. Command line

```
gx-fastq-to-fasta '<input_file>' '<output_file>' '<ext minus leading "fastq">'
```

The third argument is `sanger` for `fastqsanger`, `sanger.gz` for `fastqsanger.gz`, `''` for `fastq`
(then `'sanger'`), and so on. It only selects gzip/bz2 decompression and the quality-encoding class,
which does not affect the FASTA output.

## 2. Computation (galaxy_utils 1.1.5 `fastqReader` + `fastaWriter`)

For each record:
1. Header: skip blank lines (after `rstrip('\n\r')`). The line must start with `@`, otherwise
   `fastqFormatError` → job fails. `identifier` = the full line (`\n\r` stripped, other trailing spaces kept).
2. Sequence: read lines (`rstrip('\n\r')`) until one starts with `+`. **Multi-line sequences are
   concatenated.** The `+` line must be `+` or `+` followed by the same text as the header after `@`;
   otherwise → error.
3. Quality: read lines until the quality length ≥ sequence length. The length counts characters, or
   whitespace-separated tokens if the quality contains a space or TAB. Then assert the lengths are
   equal → otherwise error.
4. Write `">" + identifier[1:] + "\n" + sequence + "\n"`.

* No line wrapping, no case change, no validation of sequence characters.
* Empty input → empty output (prints "No valid FASTQ reads could be processed." to stdout; exit 0).
* Output is plain text even for `.gz` input.

## 3. Hazards

None for well-formed PacBio HiFi FASTQ. The read name (e.g., `m64204e_230211_145125/123/ccs[/fwd]`)
including everything after the first space is kept verbatim in the FASTA header.

## Validation (tests/reference/*/run1, via `validation/conform_reference.py`)

Not checkable against `tests/reference`, because element data is not stored for the wf1 collections.
