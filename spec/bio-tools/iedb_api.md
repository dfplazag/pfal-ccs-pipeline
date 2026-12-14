# IEDB MHC binding prediction — `iedb_api` 2.15.2

| Item | Value |
|---|---|
| Tool Shed repo | `iuc/iedb_api` @ `7ed6dda64a81` (rev 4, 2021-02-13) |
| Upstream source | https://github.com/galaxyproject/tools-iuc/tree/master/tools/iedb_api commit `6aeacd9ee8abb962fd7037cc374598caa87e63b3` |
| Local copy | `spec/galaxy-tools/iuc__iedb_api/src/iedb_api-7ed6dda64a81/iedb_api.xml` + `iedb_api.py` |
| Tool profile | none (legacy), `detect_errors="exit_code"` |
| Requirement | `python` = **3.7**. The script uses only the standard library (`urllib`). |
| Container | `quay.io/biocontainers/python:3.7--1` — digest `sha256:e3f9dc2c04fcd82a77c7bdef470fb6697388d6ce86fcb45de901a870cdb1c3dd`, created 2021-06-29, linux/amd64 only. Galaxy's resolver matches tags whose version part is `3.7`; between `3.7` (2020, `sha256:a4aa8af8…`) and `3.7--1`, `version_sorted` picks build 1. CVMFS has both. |
| arm64 | no arm64 image. Python 3.7 exists for linux-aarch64 on conda-forge. The tool is network-bound and architecture-neutral. |
| External service | IEDB Tools API. The URL is hard-coded in `iedb_api.py`: `http://tools-cluster-interface.iedb.org/tools_api/%s/`, giving `…/tools_api/mhcii/` for these steps. |

## Workflow steps (wf2; one parameter set)

tool_state: `prediction.tool=mhcii`, `method=recommended`, `alleles.allelesrc=entry`,
`allele_text="DRB1*03:01 DRB1*07:01 DRB1*15:01 DRB3*01:01 DRB3*02:02 DRB4*01:01 DRB5*01:01"`,
`lengths=["15"]`, `sequence.seqsrc=fasta`.

| Step | Label | seq_fasta ← | Rename (`output`) |
|---|---|---|---|
| 184 | csp_MHC_II_epitope_prediction | step 180 `csp_protseqs_fasta_no_ds_aaseq` (tab2fasta, transeq-derived) | `csp_MHC_II_epitope_prediction` (workflow output label "IEDB mhci recommended") |
| 383 | msp2_MHC_II_epitope_prediction | step 378 `msp2_protseq_fasta_pre_MAFFT` (tab2fasta) | `msp2_MHC_II_epitope_prediction` |

## Resolved command line (both steps)

```
python '<tool_dir>/iedb_api.py' --prediction=mhcii --method=recommended -A '<entered_alleles>' -l '15' -i '<seq_fasta>' -o '<output>'
```
The configfile `entered_alleles` has one line per whitespace-separated allele, each with `,15` appended:
```
DRB1*03:01,15
DRB1*07:01,15
DRB1*15:01,15
DRB3*01:01,15
DRB3*02:02,15
DRB4*01:01,15
DRB5*01:01,15
```
The script is called with no `-t`, `-r` or `-S`, so the defaults apply: `timeout=600` s, `retries=5`, `sleep=300` s.

## What the script does (per FASTA record)

1. **Parse the FASTA.** `seqid` is the full header line without `>`, stripped. `seq` is the sequence lines concatenated and stripped.
2. **Build the allele and length lists.** `parse_alleles` gives `allele="DRB1*03:01,DRB1*07:01,DRB1*15:01,DRB3*01:01,DRB3*02:02,DRB4*01:01,DRB5*01:01"` and `length="15,15,15,15,15,15,15"`. Pairs where `15 > len(seq)` are dropped. If none remain, no request is made for that record.
3. **Send the request.** It is an HTTP **POST** made with `urllib.request.urlopen(url, data=…, timeout=600)`. The body is form-urlencoded with keys in this order:
   `method=recommended&sequence_text=<SEQ>&allele=DRB1%2A03%3A01%2CDRB1%2A07%3A01%2CDRB1%2A15%3A01%2CDRB3%2A01%3A01%2CDRB3%2A02%3A02%2CDRB4%2A01%3A01%2CDRB5%2A01%3A01&length=15%2C15%2C15%2C15%2C15%2C15%2C15`
   No proteasome is sent.
4. **Handle the response** (on HTTP 200, reading the text lines with their newlines):
   - If any line contains `invalid` (case-insensitive) or `tools_api.html`, the script writes the response to stderr and exits 1, so the job fails.
   - A line where `'eptide'` is found at an index above 0 is the header. The stored header becomes `"#ID\t" + line`, overwritten on each request, so the last one wins.
   - Every other line is appended as `"<seqid>\t" + line`.
5. **Write the output.** The header is written if one was captured, then all entries, in the order of FASTA records and then server response lines. If no request succeeded, the output file is **0 bytes**.

Error paths:
- **`HTTPError`:** prints `"<n> of 6 Error connecting to IEDB server <e>"`, sleeps 300 s and retries, for 5 attempts in all. `code` stays `None` for every attempt, so the script **never exits non-zero** and returns with no results.
- **Any other exception:** exit 3, so the job fails.

## The HTTP 308 problem on usegalaxy.eu (checked 2026-12-13)

- `POST http://tools-cluster-interface.iedb.org/tools_api/mhcii/` returns `HTTP/1.1 308 Permanent Redirect` with `Location: https://tools-cluster-interface.iedb.org/tools_api/mhcii/`. The redirect keeps the path and only changes the scheme to https.
- **Why urllib does not follow it:** Python 3.7 `HTTPRedirectHandler` does not handle 308 at all (308 support arrived in 3.11). Even in 3.11+, it refuses to redirect a POST on 307/308. The result is `HTTPError 308`, which the script catches.
- **Consequence for each record of 15 aa or more:** 5 × 300 s of sleeping, about 25 minutes. The job then "succeeds" (exit 0) with a **0-byte output**. This is why every MHC-II epitope table is empty.
- **Current endpoint:** `https://tools-cluster-interface.iedb.org/tools_api/mhcii/` (TLS 1.2, certificate `*.iedb.org` from GeoTrust TLS RSA CA G1 → DigiCert Global Root G2, valid until 2027-02-27). `GET`/`HEAD` return 405 (`Allow: POST, OPTIONS`). A POST of the IEDB documentation example returns 200, `text/tsv`.
- **Wrapper-style allele names work:** the names without the `HLA-` prefix (`DRB1*03:01`, … `DRB5*01:01`) are accepted over https. The server echoes them as `HLA-DRB1*03:01` and so on. Tested with the public IEDB example peptide `SLYNTVATLYCVHQRIDV`; no project data was sent.
- **Current `recommended` MHC-II response columns** (tab-separated, header row first, sorted by rank ascending, ends with `\n`):
  `allele  seq_num  start  end  length  core_peptide  peptide  score  rank`
  The header contains `core_peptide`, so the wrapper's `'eptide'` header detection still works. With the fix, the output would be:
  `#ID\tallele\tseq_num\tstart\tend\tlength\tcore_peptide\tpeptide\tscore\trank`
  followed by `<fasta header>\t<row>` lines.

### What would have to change in the request (documented only — no change decided)

1. **Minimal fix:** change the scheme in `iedb_api.py` to
   `url = 'https://tools-cluster-interface.iedb.org/tools_api/%s/' % args.prediction`.
   The method, body, keys and response parsing stay the same. **Upstream already did exactly this:** Tool Shed `iuc/iedb_api` rev 5 `1911ec100221` (2025-11-07, tools-iuc commit `6007a6fe7005df2f7fd1de85ce63156511534b6e`) and tip rev 6 `8c6526a46319` (2025-11-23, tools-iuc commit `69cdfd826c760c5b091703919ddaee9c9f90d530`). That is tool version **2.15.3+galaxy1**, profile 24.2, still `python 3.7`. Relative to the pinned 2.15.2, the `iedb_api.py` diff is only that one line. The XML changes allele regexes for mhci, processing and DPA1 (not the DRB entries used here) and adds tests.
2. **Alternative:** catch 307/308 and re-POST the same body to the `Location` header. This is equivalent today.
3. **Whatever is chosen, record the trade-off:** the Galaxy run being reproduced produced **empty files**. A working client produces non-empty tables whose values depend on the IEDB server's current `recommended` method version and are not stable over time. Byte-identity with the published Galaxy outputs therefore means 0-byte outputs.

## Byte-identity notes

- **Output is external and time-varying.** IEDB's "recommended" method (currently the NetMHCIIpan-based score and rank) and its column set change between IEDB releases. Neither Galaxy nor this pipeline pins it.
- **Header row:** comes from the last successful request.
- **Row order:** follows the server's ranking within each sequence.
- **Line endings:** each line ends with the server's line ending.
- **`seqid`:** the full FASTA header, including any description.
- **Short records:** sequences shorter than 15 aa produce no request and no rows.
