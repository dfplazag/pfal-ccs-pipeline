# trimmer: "Trim leading or trailing characters" (built-in)

* Pinned: **0.0.2** (wf2 step 361 `msp2_protseqs_tabular_no_frame_in_seqname`). The server has the same:
  `tools/filters/trimmer.xml` 0.0.2, `python 3.8`, `detect_errors="exit_code"`, no profile.
* Upstream: `upstream/galaxy-release_26.1/tools/filters/trimmer.{xml,py}`. Unchanged since 2020-08.
* Parameters (only one set, `trimmer.params.json`): `col=1`, `start=1`, `end=-2`, `fastq=""` (No),
  `ignore=null`.

## Command

```
python trimmer.py -a -f '$input1' -c $col -s $start -e $end -i '$ignore' $fastq > '$out_file1'
```
With `ignore` unset, Cheetah renders `-i 'None'`, which the script treats as "no ignored prefixes".
`fastq=""` passes no `-q`.

## Algorithm (exact)

For `i, line in enumerate(open(file))` (text mode, UTF-8, universal newlines):

1. `line = line.rstrip("\r\n")`.
2. **If `line` is empty, nothing is printed: blank lines are dropped.**
3. If `-q` and `i % 2 == 0`, print unchanged. Not used here.
4. If `line[0]` is in the ignored set (ASCII codes with `-a`), print unchanged. The set is empty here.
5. `col == 0`: `line = line[start-1:]` if `end == 0`, else `line[start-1:end]` (Python slice; a negative
   `end` counts from the end).
   `col > 0`: `fields = line.split("\t")`. If `col > len(fields)`, exit with the message
   `"Column %d does not exist…"` (exit 1, job fails). Otherwise
   `fields[col-1] = fields[col-1][start-1:]` (end == 0) or `[start-1:end]`, and `line = "\t".join(fields)`.
6. `print(line)` adds `\n`.

Python slices count **code points** (UTF-8 decoded), not bytes, and never fail. A cell shorter than
`|end|` becomes empty.

## Step 361 effect

Input = fasta2tab output (`id\tseq`, from transeq frame-1 translations whose ids end in `_1`).
Each non-empty line becomes `id[0:-2] \t rest…`: **the last 2 characters of column 1 are removed**
(`"read_1"` → `"read"`). Other columns are unchanged, empty lines are removed, line endings become LF, and a
final newline is guaranteed. Output ext = input ext (`tabular`). The output metadata is recomputed.

## Rust

```
for line in lines(input):            # \n, \r\n, \r terminators
    if line.is_empty(): continue
    f = line.split('\t'); if col > f.len(): error
    f[col-1] = py_slice(f[col-1], start-1, end)    # char-based, end==0 => to end, negative => from end
    write(join(f,'\t') + "\n")
```
