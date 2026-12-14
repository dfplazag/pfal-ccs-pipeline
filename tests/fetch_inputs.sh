#!/usr/bin/env bash
# Fetch the 19-sample lib12 test subset from ENA study PRJEB46950.
#
# Everything this needs is in tests/inputs/lib12_subset/input_manifest.json, which is
# committed: download URLs, the ENA submitted-file md5, and the sha256 of both the
# compressed and the uncompressed file. Nothing is taken on trust -- a file that does
# not match its recorded checksum is deleted and the script fails.
#
#   tests/fetch_inputs.sh              # fetch what is missing, verify everything
#   tests/fetch_inputs.sh --verify     # verify what is there, download nothing
#   tests/fetch_inputs.sh --force      # re-download even if present
#
# Total download is about 20 MB; the uncompressed FASTQs come to about 75 MB.
set -euo pipefail

here=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
base="$here/inputs/lib12_subset"
manifest="$base/input_manifest.json"

mode=fetch
case "${1-}" in
    --verify) mode=verify ;;
    --force)  mode=force ;;
    "")       ;;
    *) echo "usage: $(basename "$0") [--verify|--force]" >&2; exit 2 ;;
esac

[ -f "$manifest" ] || { echo "no manifest at $manifest" >&2; exit 1; }
command -v curl >/dev/null || { echo "curl is required" >&2; exit 1; }
command -v python3 >/dev/null || { echo "python3 is required" >&2; exit 1; }

sha256_of() {
    if command -v sha256sum >/dev/null; then sha256sum "$1" | cut -d' ' -f1
    else shasum -a 256 "$1" | cut -d' ' -f1; fi
}
md5_of() {
    if command -v md5sum >/dev/null; then md5sum "$1" | cut -d' ' -f1
    else md5 -q "$1"; fi
}

# accession <TAB> url <TAB> submitted_md5 <TAB> gz_sha256 <TAB> fastq_sha256 <TAB> fastq_bytes
rows=$(python3 -I -c '
import json, sys
with open(sys.argv[1]) as fh:
    m = json.load(fh)
for s in m["samples"]:
    print("\t".join([
        s["run_accession"], s["download_url"], s["submitted_md5"],
        s["gz_sha256"], s["fastq_sha256"], str(s["fastq_bytes"]),
    ]))
' "$manifest")

mkdir -p "$base/submitted_gz" "$base/fastq"
total=$(printf '%s\n' "$rows" | wc -l | tr -d ' ')
n=0; fetched=0; failed=0

while IFS=$'\t' read -r acc url md5 gzsha fqsha fqbytes; do
    n=$((n + 1))
    gz="$base/submitted_gz/$acc.gz"
    fq="$base/fastq/$acc.fastq"
    printf '[%2d/%2d] %s ' "$n" "$total" "$acc"

    if [ "$mode" = verify ]; then
        if [ ! -f "$fq" ]; then echo "MISSING"; failed=$((failed + 1)); continue; fi
        if [ "$(sha256_of "$fq")" = "$fqsha" ]; then echo "ok"; else
            echo "SHA256 MISMATCH"; failed=$((failed + 1)); fi
        continue
    fi

    if [ "$mode" != force ] && [ -f "$fq" ] && [ "$(sha256_of "$fq")" = "$fqsha" ]; then
        echo "ok (cached)"; continue
    fi

    if [ "$mode" = force ] || [ ! -f "$gz" ] || [ "$(sha256_of "$gz")" != "$gzsha" ]; then
        printf 'downloading... '
        if ! curl -fsSL --retry 3 --retry-delay 2 -o "$gz.part" "$url"; then
            echo "DOWNLOAD FAILED"; rm -f "$gz.part"; failed=$((failed + 1)); continue
        fi
        mv "$gz.part" "$gz"
        fetched=$((fetched + 1))
    fi

    got_md5=$(md5_of "$gz")
    if [ "$got_md5" != "$md5" ]; then
        echo "ENA md5 MISMATCH (got $got_md5, want $md5)"; rm -f "$gz"
        failed=$((failed + 1)); continue
    fi
    got_sha=$(sha256_of "$gz")
    if [ "$got_sha" != "$gzsha" ]; then
        echo "gz sha256 MISMATCH"; rm -f "$gz"; failed=$((failed + 1)); continue
    fi

    gzip -dc "$gz" > "$fq.part"
    mv "$fq.part" "$fq"
    got_sha=$(sha256_of "$fq")
    if [ "$got_sha" != "$fqsha" ]; then
        echo "fastq sha256 MISMATCH"; rm -f "$fq"; failed=$((failed + 1)); continue
    fi
    echo "ok ($fqbytes bytes)"
done <<< "$rows"

echo
if [ "$failed" -ne 0 ]; then
    echo "$failed of $total failed." >&2
    exit 1
fi
if [ "$mode" = verify ]; then
    echo "all $total inputs present and matching."
else
    echo "all $total inputs ready in $base/fastq ($fetched downloaded this run)."
    echo "now: nextflow run nextflow/main.nf -profile test"
fi
