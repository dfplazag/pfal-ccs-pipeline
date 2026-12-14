#!/usr/bin/env bash
# Build pgt (release) and run the golden tests inside the dev container.
# usage: tests/golden/run_golden.sh [golden.py options, e.g. --tool Filter1 --wf wf2]
set -euo pipefail
PROJ="$(cd "$(dirname "$0")/../.." && pwd)"
CRATE="${CRATE:-rust}"          # crate dir relative to PROJ (dev copies: dev/A/rust, dev/B/rust)
TARGET_VOL="${TARGET_VOL:-pgt-target}"
docker run --rm -v "$PROJ":/proj -v pgt-cargo-registry:/usr/local/cargo/registry -v "$TARGET_VOL":/proj/$CRATE/target -e CRATE="$CRATE" \
  -w /proj pgt-dev:0.1 bash -c 'cd "$CRATE" && cargo build --release -q && cd /proj && python3 tests/golden/golden.py /proj --pgt /proj/$CRATE/target/release/pgt "$@"' _ "$@"
