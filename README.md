# pfal-ccs-pipeline

The two Galaxy workflows of the *Plasmodium falciparum* long-read amplicon platform, linked into
one pipeline and rewritten as **Nextflow** (orchestration) + **Rust** (every data-munging step).
Outputs are byte-identical to the published Galaxy run, with the exceptions in
[docs/validation.md](docs/validation.md).

Papers: Cell Reports Methods 2023, [10.1016/j.crmeth.2023.100574](https://doi.org/10.1016/j.crmeth.2023.100574) ·
STAR Protocols 2025, [10.1016/j.xpro.2025.104093](https://doi.org/10.1016/j.xpro.2025.104093).
The pinned `.ga` files and reference FASTAs are in [galaxy/](galaxy/), with their upstream commit
and license.

## What changed, and what deliberately did not

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/img/architecture-dark.svg">
  <img alt="Row-by-row comparison of the published Galaxy setup and this rewrite. Inputs, the 11 steps of workflow 1, and the external bio tools are the same on both sides. Different: workflow 2 becomes one 412-step DAG instead of 403 steps run separately, 366 Galaxy tool jobs become one static Rust binary, Galaxy's job queue becomes Nextflow and Docker, and 19 samples take 2 minutes 12 seconds instead of hours. Fixed: the hand-off between the workflows is automatic rather than manual, and the epitope branch produces 64 CSP and 20 MSP2 binders instead of being empty. Outputs are byte-identical, 654 of 654 per-step and 678 of 678 end-to-end outside IQ-TREE and IEDB." src="docs/img/architecture-light.svg">
</picture>

The same comparison in text:

| | Galaxy (published) | Here |
|---|---|---|
| Workflows | two, run separately | one DAG, 412 steps |
| Hand-off between them | manual: read the threshold off a table, paste the PacBio movie name | automatic (`--read_count_threshold`, `--read_name_prefix` to override) |
| Text/table steps | 366 Galaxy tool jobs (Python, awk, GNU coreutils, pandas) | one static Rust binary, `pgt` |
| Bio tools | BLAST+, EMBOSS, MAFFT, IQ-TREE, OpenMS, IEDB | unchanged, same BioContainers images pinned by digest |
| Epitope branch | empty (IEDB transport broken, then a stale filter) | produces results; `--faithful_iedb` restores the published behaviour |
| Scheduling | Galaxy server | Nextflow, Docker, local or any Nextflow executor |
| Full run (19 samples) | hours | **2 min 12 s** on an M-series laptop |

The 403rd step and its neighbours are not reimplemented or "improved": the rewrite reproduces
Galaxy's behaviour including its quirks (column type re-detection, rows silently dropped on a
failed cast, split elements ordered by sorted filename, pandas' float formatting, C-locale sort).
Where Galaxy fails, this fails the same way. That is what makes the comparison meaningful.

## Run it

Requirements: a JDK 21 or newer, Nextflow 26.10 or newer, and Docker. Nothing else —
every tool runs in a container.

```bash
docker build -f docker/pgt.Dockerfile -t pgt:0.1 .
```

```bash
nextflow run nextflow/main.nf --fastq_dir DIR --renaming_table TSV --outdir results
```

Bio-tool images are linux/amd64 only and run under emulation on Apple Silicon; the first
run pulls ~3 GB.

### Try it on the validation dataset

`-profile test` runs the 19-sample lib12 subset of ENA study
[PRJEB46950](https://www.ebi.ac.uk/ena/browser/view/PRJEB46950). Fetch it first — about
20 MB, checksum-verified against
[`tests/inputs/lib12_subset/input_manifest.json`](tests/inputs/lib12_subset/input_manifest.json),
which records every download URL, the ENA md5 and the sha256 of each file:

```bash
tests/fetch_inputs.sh
```

```bash
nextflow run nextflow/main.nf -profile test
```

The Galaxy reference outputs that `tests/golden/` and `tests/e2e/compare.py` compare
against are ~1.4 GB and are not redistributed here; regenerate them by running the
pinned `.ga` workflows in [galaxy/](galaxy/) on the same inputs. Everything else —
unit tests, the generator check, the lint and preview, the IEDB guards — runs from a
clean clone with no extra data.

Outputs land in `<outdir>/<wf>/step<NNN>_<label>/<output>.<ext>`, collections as a directory plus
`manifest.tsv`, and `index.json` lists every published file.

## Layout

| Path | What |
|---|---|
| `galaxy/` | pinned `.ga` workflows, reference FASTAs, upstream license |
| `spec/` | the behavioural spec the rewrite was built against: per-tool semantics, pinned wrapper sources, `galaxy-core/dag.json` (the machine-readable DAG), and a Python oracle |
| `rust/` | the `pgt` crate — 23 Galaxy tools, 94 unit tests |
| `nextflow/` | generated pipeline (`generate.py --check` proves it is regenerable from `dag.json`) |
| `tests/golden/` | per-step comparison against the Galaxy reference outputs |
| `tests/e2e/compare.py` | whole-run comparison; non-zero exit on any regression |
| `docs/` | [decisions.md](docs/decisions.md), [nextflow-design.md](docs/nextflow-design.md), [validation.md](docs/validation.md) |

The bulk test data is git-ignored — the FASTQs and the 1.4 GB of Galaxy reference outputs are
downloads, not sources. Their manifests are committed, so what to fetch and what it should
hash to is part of the repository.

## Licence

Apache-2.0 ([LICENSE](LICENSE)), covering the original work here. Third-party components are
redistributed unmodified under their own licences — MIT, Apache-2.0, AFL-3.0, BSD-3-Clause
and CC0 — each listed with its upstream source, exact revision and licence in
[THIRD-PARTY.md](THIRD-PARTY.md). None of them is executed by the pipeline; the Galaxy wrapper
sources are vendored as the specification this port was written against.

## Validation in one line

654/654 per-step outputs byte-identical, and 678/678 end-to-end files outside IQ-TREE and IEDB
byte-identical in each of two full runs; 0 differences; the same 5 steps fail as in Galaxy.
IQ-TREE usually reproduces model and topology but is unseeded, so not always. The epitope branch
now produces results (64 CSP and 20 MSP2 strong binders) against today's IEDB, which is a
deliberate, documented deviation rather than a reproduction of the paper's numbers.
Details and caveats: [docs/validation.md](docs/validation.md).
