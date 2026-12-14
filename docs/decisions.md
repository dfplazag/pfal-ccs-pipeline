# Design decisions

## D1 Architecture (user, 2026-12-13)
One Nextflow (DSL2) pipeline; the Galaxy text-processing steps are reimplemented as subcommands of a single Rust CLI; external bioinformatics tools run unchanged in the BioContainers images Galaxy uses.

## D2 Fidelity (user, 2026-12-13)
Target: byte-identical outputs to the usegalaxy.eu reference runs on the 19-sample ENA PRJEB46950 lib12 subset (tests/reference). Exceptions known up front: IQ-TREE (no seed, ModelFinder, CPU-dependent; .iqtree report embeds timestamps/paths) compared by input alignment, model and topology; IEDB (see D4).

## D3 Runtime (user, 2026-12-13)
Docker containers (Docker Desktop on Apple Silicon). All pinned tool images are linux/amd64 only and run under emulation on arm64.

## D4 IEDB endpoint (user, 2026-12-13)
Use the corrected https endpoint. The pinned wrapper iedb_api 2.15.2 posts to http://tools-cluster-interface.iedb.org/tools_api/mhcii/, which now answers 308 -> https://...; urllib does not follow 308 on POST, so the pinned tool writes 0-byte tables (the Galaxy reference epitope tables are empty). The rewrite takes the upstream fix (iedb_api 2.15.3+galaxy1, https) instead of a home-made change, and records this as a deliberate deviation from the pinned workflow. Consequence: epitope tables cannot be byte-compared with the Galaxy reference; they will be validated separately (e.g. against a Galaxy run of the fixed wrapper version on the same inputs, if available on usegalaxy.eu, or against direct IEDB API responses).

## D5 Linking workflow 1 -> workflow 2 (coordinator, 2026-12-13)
The two manual edits become automatic with overrides: the read-count threshold is wf1's mean + 2 sample SD of the water controls (for integer counts, c2>=112.66... keeps the same samples as the published c2>=113); the read-name prefix (PacBio movie name) is detected from the read identifiers, with a parameter to override either value.

### D4 outcome (2026-12-14)
The fixed wrapper works: both prediction steps return real tables (CSP 1.6 MB, MSP2 710 KB; 1 960
peptides per allele over the 7 DRB alleles). But IEDB's `recommended` method no longer returns the
consensus column layout the workflow's next step filters on, so the final epitope tables are empty
again — for a new reason. Reproducing the paper's Table S5 needs `method=consensus`, and IEDB now
rejects `DRB3*02:02`, so the paper's exact allele set is no longer available. Checked against IEDB
with their public example peptide only, no project data. See docs/validation.md §4.2.

## D6 Scope of the Rust tool interface (implementers A/B, 2026-12-14)
`pgt` reproduces Galaxy's behaviour for the inputs these two workflows produce, and fails loudly
rather than guessing outside them. Known edges, none of which this dataset reaches:
- Datatype is not part of the `pgt` interface: `tp_split_on_column` names its elements `.tabular`,
  and gzip is detected from magic bytes (bz2 is not supported).
- Element identifiers containing a quote or a carriage return are rejected rather than mangled;
  Galaxy allows them and `collapse_dataset`/`collection_column_join` would differ.
- `filter_tabular`'s `*_dataset_name` fields need `__input_element_identifier` to be passed.
- Integers are 128-bit; `Grouping1`'s `random` aggregation is refused (it is unreproducible).
- Unsupported tool-state branches abort instead of falling back to a default.

## D7 Making the epitope branch produce results (user, 2026-12-14)
"Fix the rewritten workflow so that it produces a complete, correct list of T cell epitope
predictions."

**Diagnosis.** The predictions were never the problem. With the D4 https fix the IEDB step returns
the complete set: 5 sequences x 1 960 15-mer windows x 7 DRB alleles = 13 720 rows, no gaps. What
was broken is the step after it. The workflow asks IEDB for `method=recommended` and then keeps
lines matching the regex `Consensus`. In 2022 "recommended" for MHC-II *was* the consensus method
and every row carried a `method` column reading e.g. "Consensus (smm/nn/sturniolo)". IEDB's
recommended method is now NetMHCIIpan-style (`core_peptide, peptide, score, rank`), the word
never appears, 0 of 13 720 rows match, and the epitope tables come out empty.

**Why not just ask for `method=consensus`.** It still exists, but IEDB no longer accepts
`DRB3*02:02` for it (checked with IEDB's own public example peptide; the other 6 alleles are
accepted). That would drop one of the paper's 7 alleles, which is exactly the "complete" the
request asks for. Keeping `recommended` is also the more faithful reading of the authors' intent:
they delegated the method choice to IEDB, and this is IEDB's current choice. Mixing consensus for
6 alleles with NetMHCIIpan for the 7th was rejected outright: the ranks would not be comparable.

**Decision.** Keep `method=recommended` and replace the stale regex with a step that selects rows
by table layout: `nextflow/bin/iedb_select_prediction_rows.py` (wf2 steps 189/389). It recognises
the consensus layout (keep rows whose `method` says Consensus; column 10 is `adjusted_rank`) and
the current recommended layout (every row is the prediction; column 10 is `rank`), and **fails the
step on any other header** rather than guessing. The next step, `Filter1 c10<=1`, is untouched and
still the verified Galaxy tool; the new step's contract is that column 10 is the percentile rank,
which it asserts (name, numeric, 0-100) or fails. It also fails if a consensus table yields no
selected rows, so this class of silent breakage cannot recur.

Verified before use: column 10 of the current layout is a percentile rank over 0.2-100 in which
the lowest rank carries the highest score, i.e. lower = stronger, the same direction as the
`adjusted_rank` the paper filtered on.

`--faithful_iedb` restores the published regex and its empty tables, for exact reproduction of
what the workflow does today on Galaxy. Default is off, i.e. the branch produces results.

**What this does not claim.** These are today's IEDB predictions, not the paper's numbers. The
IEDB API pins no method version, so the predictor can change under the same request; the workflow
never pinned it either. Values will not match the paper's Table S5, which was produced by the
2022 consensus predictor.

## D8 Separate repository, Apache-2.0, third-party sources kept in tree (2026-12-14)

**Context.** The paper's code is deposited at
[dfplazag/CCS-Pfal-msp2](https://github.com/dfplazag/CCS-Pfal-msp2) and cited in the Cell
Reports Methods key resources table as Zenodo record 8177047. The question was whether this
rewrite belongs there or in a repository of its own.

**Decision.** Its own repository. Four reasons, in order of weight:

1. **Licence.** The deposit is CC0-1.0, a public-domain dedication. This repository
   redistributes third-party sources under MIT, Apache-2.0, AFL-3.0, BSD-3-Clause and CC0
   (see [THIRD-PARTY.md](../THIRD-PARTY.md)). All but CC0 require that copyright and licence
   notices be preserved, which a CC0 dedication does not do, and none of them can be
   dedicated to the public domain by anyone but their authors.
2. **The deposit is a citable artifact.** Record 8177047 is described in the paper as
   "Analysis pipeline for Galaxy ... and accessory files". If the Zenodo-GitHub webhook is
   still enabled, a release there mints a new version under the same concept DOI, and the
   concept DOI stops describing what the citation says it describes.
3. **Version skew.** The deposit's wf2 is `Wf2_msp2_csp_msp1_glurp_v3_FPR0_001.ga`
   (uploaded 2023). This port targets `Fast_complete_wf2_..._20250628.ga`. They are
   different files, so the rewrite is not an update of what is deposited.
4. **Different maintenance.** The deposit is frozen (5 commits, last 2023). This needs CI,
   issues and releases.

**Licence chosen: Apache-2.0**, covering only the original work here (the `pgt` crate, the
generator and its output, the spec, tests, docs). Apache-2.0 over MIT for the explicit
patent grant and because its NOTICE convention fits a repository that redistributes several
third-party licences. One file to change if the institution requires otherwise.

**Third-party sources stay in tree.** `spec/galaxy-tools/` holds an `hg archive` of each
Galaxy wrapper at the changeset the reference run used. None of it is executed or linked --
`pgt` is a clean reimplementation and these are the specification it was written against.
They are kept because the Tool Shed archive endpoints now require authentication, so a
future reader cannot otherwise retrieve the exact revision. Every directory carries a
`PROVENANCE.json` with the changeset node and a deterministic content manifest.

**Correction to an earlier claim in this project's notes:** these wrappers were described as
GPL-licensed. They are not. Checked per repository on 2026-12-14: tools-iuc MIT,
tools-devteam AFL-3.0 (pre-2024-12-01 contributions), bgruening/galaxytools MIT,
tools-galaxyp MIT, phac-nml/galaxy_tools Apache-2.0. No GPL component is redistributed. The
CC0 conflict in (1) stands regardless, since attribution-preserving licences are still
incompatible with a public-domain dedication.
