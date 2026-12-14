# OpenMS Digestor — `Digestor` 3.1+galaxy0

| Item | Value |
|---|---|
| Tool Shed repo | `galaxyp/openms_digestor` @ `74db964d4818` (rev 15, 2024-06-14) |
| Upstream source | https://github.com/galaxyproteomics/tools-galaxyp/tree/master/tools/openms commit `5c080b1e2b99f1c88f4557e9fec8c45c9d23b906` |
| Local copy | `spec/galaxy-tools/galaxyp__openms_digestor/src/openms_digestor-74db964d4818/Digestor.xml` (+ `macros.xml`, `fill_ctd.py`) |
| Tool profile | 21.05, `detect_errors="exit_code"` (plus OOM regexes) |
| Requirements | `openms` = **3.1**, `openms-thirdparty` = **3.1**, `blast` = **2.14.1**, `ctdopts` = **1.5** |
| Container | `quay.io/biocontainers/mulled-v2-28021a96b7c1ebebbaa6891a5241ba0983671929:bd7d2995506cab179bbca4badd8ee7486b5d5f37-0` — digest `sha256:cf0c1b654a6896c5a1e1d3fde9f917c3c25cc7d8dd8d14169ada1876c4e3e8bd`, created 2024-06-15, **linux/amd64 only**, 1.60 GB compressed. This is the only tag. BioContainers combination: `ctdopts=1.5,openms=3.1,blast=2.14.1,openms-thirdparty=3.1` on `quay.io/bioconda/base-glibc-busybox-bash:latest`. |
| Mulled derivation | Packages sorted: `blast`, `ctdopts`, `openms`, `openms-thirdparty`. `sha1("blast\nctdopts\nopenms\nopenms-thirdparty")` = `28021a96…`; `sha1("2.14.1\n1.5\n3.1\n3.1")` = `bd7d2995…`; build `-0`. |
| Binary | OpenMS 3.1.0. The conda package version is `3.1.0`; the requirement string is `3.1`. The build inside the image was not confirmed; it is probably `openms 3.1.0 h191ead1_4` (the latest linux-64 build in May 2024). |
| arm64 | **none.** openms 3.1.0 and openms-thirdparty 3.1.0 have only linux-64 conda builds (openms also has osx-64), and there is no aarch64 build. On arm64 hosts the image must run under amd64 emulation. |

## Workflow steps (wf2; one parameter set)

tool_state: `out_type=fasta`, `enzyme="unspecific cleavage"`, `min_length=13`, `max_length=13`, `missed_cleavages=1`, `FASTA.ID=parent`, `FASTA.description=keep`, `adv_opts.force=false`, `adv_opts.test="False"`, `OPTIONAL_OUTPUTS=null`. The tool_state also has a stale `adv_opts_cond` block from an older wrapper; Galaxy ignores it.

| Step | Label | in ← | Post-job actions |
|---|---|---|---|
| 185 | csp_fasta_13mers_12aa_overlap | step 180 `csp_protseqs_fasta_no_ds_aaseq` (tab2fasta) | rename `out` → `csp_fasta_13mers_12aa_overlap` |
| 384 | msp2_fasta_13mers_12aa_overlap | step 379 `msp2_fasta_protseqs_pre_MAFFT_wo_root` (tab2fasta) | ChangeDatatype `out`→fasta (no-op); rename → `msp2_fasta_13mers_12aa_overlap` |

## Resolved command line (both steps)

```
mkdir in && cp '<in.dat>' 'in/<ELEMID>.fa' && mkdir out && set -o pipefail &&
Digestor -write_ctd ./ &&
python3 '<tool_dir>/fill_ctd.py' 'Digestor.ctd' '<args_json>' '<hardcoded_json>' &&
Digestor -ini Digestor.ctd -in 'in/<ELEMID>.fa' -out 'out/output.fasta'
&& mv 'out/output.fasta' '<out.dat>'
```
- `<ELEMID>` is the input's element identifier (the dataset name) with every character outside `[\w\-_]` replaced by `_`. It only names the temporary input file.
- The `ctd_out` move is skipped because `OPTIONAL_OUTPUTS` is null.

`fill_ctd.py` merges the inputs and writes them into the CTD (ini). In effect, Digestor runs with:
```
-in in/<ELEMID>.fa  -out out/output.fasta  -out_type fasta
-missed_cleavages 1  -min_length 13  -max_length 13  -enzyme "unspecific cleavage"
-FASTA:ID parent  -FASTA:description keep
-force false  -test false  -log log.txt  -threads 1  -no_progress true
```
- `args_json` is Galaxy's `<inputs data_style="paths">` JSON. `hardcoded_json` is `{"log": "log.txt", "threads": "${GALAXY_SLOTS:-1}", "no_progress": true}`.
- **Threads are always 1:** `fill_ctd.py`'s regex captures `{GALAXY_SLOTS` including the brace, so the env lookup always falls back to `1`. This does not affect the output.
- `-test` comes from the hidden param value `"False"`, which becomes the bool false.

## Algorithm (OpenMS 3.1.0 source checked: `src/topp/Digestor.cpp`, `CHEMISTRY/ProteaseDigestion.cpp`, `FORMAT/FASTAFile.cpp`, `share/OpenMS/CHEMISTRY/Enzymes.xml`)

- **Cleavage:** the `unspecific cleavage` regex is `(?<=[A-Z])`, which cuts after every residue. For unspecific cleavage, missed cleavages are forced to `max(Size)`, so the `missed_cleavages=1` setting is ignored.
- **Products:** with `min_length = max_length = 13`, the output is every contiguous 13-mer, ordered by start position 0…L−13 (L−12 peptides per protein). This is the "13mers, 12 aa overlap" in the step labels. **Duplicates are not removed**, either within or across proteins.
- **Short proteins:** if a protein is shorter than 13 residues, `max_length` is capped to L and no product is written. Proteins are processed in input order.
- **Reading:** `FASTAFile::readEntry_` splits the header. The ID is the text up to the first space or tab; the description is the rest of the line, with `\t` and `\r` removed. Sequence lines are concatenated with spaces, tabs and CRs dropped. `AASequence::fromString` must parse each sequence: `X` is accepted, but characters such as `*` or `-` would make the tool fail.
- **Writing:** `FASTAFile::writeNext` writes `">" + id + " " + description + "\n"`, then the sequence in 80-character chunks. 13-mers always fit on one line. With `FASTA:ID parent`, every peptide gets the parent protein's ID, repeated. With `description keep`, the parent description is appended. **If the parent has no description, the header ends with a trailing space (`>ID \n`).**

## Output naming and collection

The output is `out`, with datatype `fasta` (`change_format` only applies to idXML). It is OpenMS's `out/output.fasta`, moved to the dataset path.

## Byte-identity notes

The output is deterministic, with no randomness and no thread effect. To keep it identical:
- Preserve the header rule exactly: trailing space when there is no description, tabs and CRs stripped from descriptions.
- Do not deduplicate peptides.
- Keep the start-position order.
- Use OpenMS 3.1.0: FASTA I/O and `AASequence` parsing changed in other releases.
- The input proteins come from transeq with `-clean`, so stops are `X` and parsing succeeds.
