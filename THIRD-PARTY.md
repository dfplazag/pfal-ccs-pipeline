# Third-party components

Everything listed here is redistributed unmodified and keeps its own licence.
The Apache License 2.0 in [LICENSE](LICENSE) covers only the original work in
this repository: the Rust `pgt` crate, the Nextflow generator and its output,
the behavioural spec written for this port, the tests and the docs.


Nothing here is executed by the pipeline. The Galaxy wrapper sources are
vendored as the *specification* the Rust reimplementation was written against --
`pgt` links none of them. They are kept in tree so the spec can be checked
against the code it describes without network access, and because the Tool Shed
archive endpoints now require authentication (see any `PROVENANCE.json`).


## Galaxy Tool Shed wrapper sources (`spec/galaxy-tools/`)


Each directory holds an `hg archive` of one Tool Shed repository at the exact
changeset the reference Galaxy run used, plus a `PROVENANCE.json` recording the
changeset node, retrieval method, date and a deterministic content manifest.


| Vendored as | Shed owner | Repository | Changeset | Licence |
| --- | --- | --- | --- | --- |
| `bgruening__split_file_on_column` | bgruening | split_file_on_column | `ff2a81aa3f08` | MIT |
| `bgruening__text_processing` | bgruening | text_processing | `6073bb457ec0` | MIT |
| `bgruening__unique` | bgruening | unique | `7ce75adb93be` | MIT |
| `devteam__add_value` | devteam | add_value | `023f0a3760b3` | AFL-3.0 |
| `devteam__column_maker` | devteam | column_maker | `aff5135563c6` | AFL-3.0 |
| `devteam__emboss_5` | devteam | emboss_5 | `ce385837c160` | AFL-3.0 |
| `devteam__fasta_to_tabular` | devteam | fasta_to_tabular | `e7ed3c310b74` | AFL-3.0 |
| `devteam__fastqtofasta` | devteam | fastqtofasta | `ac3fed111eb6` | AFL-3.0 |
| `devteam__merge_cols` | devteam | merge_cols | `dd40b1e9eebe` | AFL-3.0 |
| `devteam__ncbi_blast_plus` | devteam | ncbi_blast_plus | `fc35ffc8c548` | AFL-3.0 |
| `devteam__tabular_to_fasta` | devteam | tabular_to_fasta | `0a7799698fe5` | AFL-3.0 |
| `galaxyp__filter_by_fasta_ids` | galaxyp | filter_by_fasta_ids | `dff7df6fcab5` | CC0-1.0 |
| `galaxyp__openms_digestor` | galaxyp | openms_digestor | `74db964d4818` | MIT |
| `iuc__collection_column_join` | iuc | collection_column_join | `3ddd99c7efee` | MIT |
| `iuc__filter_tabular` | iuc | filter_tabular | `90f657745fea` | MIT |
| `iuc__iedb_api` | iuc | iedb_api | `7ed6dda64a81` | MIT |
| `iuc__iqtree` | iuc | iqtree | `18a61a9c1601` | MIT |
| `iuc__table_compute` | iuc | table_compute | `56a8da1f2243` | MIT |
| `nml__collapse_collections` | nml | collapse_collections | `90981f86000f` | Apache-2.0 |
| `rnateam__mafft` | rnateam | mafft | `1233363389c1` | MIT |

### Licence sources


The Tool Shed archives carry no licence file of their own except where noted.
The licence above is the one declared by the upstream repository the wrapper is
developed in, each read from the GitHub API on 2026-12-14:


| Shed owner | Upstream repository | Licence |
| --- | --- | --- |
| bgruening | https://github.com/bgruening/galaxytools | MIT |
| devteam | https://github.com/galaxyproject/tools-devteam | AFL-3.0 |
| galaxyp | https://github.com/galaxyproteomics/tools-galaxyp | MIT |
| iuc | https://github.com/galaxyproject/tools-iuc | MIT |
| nml | https://github.com/phac-nml/galaxy_tools | Apache-2.0 |
| rnateam | https://github.com/bgruening/galaxytools | MIT |

`galaxyproject/tools-devteam` states: *"Work contributed from 2024-12-01
onwards is licensed under the MIT License. Work contributed before this date is
licensed under the Academic Free License version 3.0."* Every `devteam__*`
changeset vendored here predates that cutover, so AFL-3.0 is the operative
licence for those wrappers.


Per-directory notes:

- `devteam__add_value` -- repository LICENSE.txt: AFL-3.0 for work contributed before 2024-12-01, MIT after
- `devteam__column_maker` -- repository LICENSE.txt: AFL-3.0 for work contributed before 2024-12-01, MIT after
- `devteam__emboss_5` -- repository LICENSE.txt: AFL-3.0 for work contributed before 2024-12-01, MIT after
- `devteam__fasta_to_tabular` -- repository LICENSE.txt: AFL-3.0 for work contributed before 2024-12-01, MIT after
- `devteam__fastqtofasta` -- repository LICENSE.txt: AFL-3.0 for work contributed before 2024-12-01, MIT after
- `devteam__merge_cols` -- repository LICENSE.txt: AFL-3.0 for work contributed before 2024-12-01, MIT after
- `devteam__ncbi_blast_plus` -- repository LICENSE.txt: AFL-3.0 for work contributed before 2024-12-01, MIT after
- `devteam__tabular_to_fasta` -- repository LICENSE.txt: AFL-3.0 for work contributed before 2024-12-01, MIT after
- `galaxyp__filter_by_fasta_ids` -- licence file in tree: galaxyp__filter_by_fasta_ids/COPYING
- `iuc__filter_tabular` -- licence file in tree: iuc__filter_tabular/LICENSE
- `rnateam__mafft` -- mafft wrapper lives in bgruening/galaxytools/tools/mafft


## Bundled requirement sources (`spec/galaxy-tools/*/_requirements/`)


| Component | Version | Licence | Licence file |
| --- | --- | --- | --- |
| pandas | 1.2.4 | BSD-3-Clause | `spec/galaxy-tools/iuc__table_compute/_requirements/pandas-1.2.4/LICENSE` |
| galaxy_sequence_utils | 1.1.5 | AFL-3.0 | `spec/galaxy-tools/devteam__fastqtofasta/_requirements/galaxy_sequence_utils-1.1.5/LICENSE` |

These are present because two Rust tools reproduce their exact numeric and
parsing behaviour (pandas 1.2.4 `precise_xstrtod` and `%.20f` formatting;
`fastq_to_fasta` sequence handling). They are reference sources, not dependencies.


## Galaxy workflow exports and reference FASTAs (`galaxy/`)


The `.ga` exports and the reference FASTAs come from the published platform and
are covered by `galaxy/LICENSE-STAR_protocols_multiantigen_Pfalciparum`. They are
pinned here so the port has a fixed target; see [docs/decisions.md](docs/decisions.md).


## Container images


The pipeline pulls BioContainers images at run time; they are not redistributed
here. Each is pinned in `nextflow/nextflow.config` or by digest in the generated
modules, and each carries the licence of the tool it packages (BLAST+, EMBOSS,
MAFFT, IQ-TREE, OpenMS, Python).
