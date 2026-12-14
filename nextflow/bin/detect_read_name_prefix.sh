#!/usr/bin/env bash
# Detect the PacBio movie name(s) that prefix the CCS read names, for wf2 step 11
# (removes_trash_from_seqname, filter_tabular `replace` on column 2; the pinned .ga hard-codes
# `m64204e_230211_145125/`, i.e. the movie of the published sequencing run).
#
# usage: detect_read_name_prefix.sh <collapsed_collection_wf1.tabular> <out.txt>
#
# Input: wf1 step 5 output = wf2 input 0 (`<sample>\t<read name>\t<sequence>` per read).
# Rule : movie = column 2 up to and including the first '/' (CCS names are <movie>/<zmw>/ccs[/fwd|/rev]).
#        Lines whose column 2 has no '/' contribute nothing.
# Output (no trailing newline): one movie -> that movie, regex-escaped; several distinct movies ->
#        `m1|m2|...` (each escaped, byte-sorted, LC_ALL=C), which `re.sub` treats as an alternation.
# Escaping reproduces Python 3.7+ `re.escape` (escapes only ()[]{}?*+-|^$\.&~# and whitespace),
# so the single-movie result is byte-identical to the literal in the .ga (`_` and `/` stay as is).
# Fails (exit 2) if no read name contains '/': then pass --read_name_prefix explicitly.
set -euo pipefail
export LC_ALL=C
in="$1"
out="$2"
cut -f2 -- "$in" | { grep -o '^[^/]*/' || true; } | sort -u > movies.txt
if [ ! -s movies.txt ]; then
  echo "detect_read_name_prefix: no read name in column 2 of $in contains '/'; set --read_name_prefix" >&2
  exit 2
fi
sed 's/[][(){}?*+|^$\\.&~# -]/\\&/g' movies.txt | paste -sd'|' - | tr -d '\n' > "$out"
echo "detect_read_name_prefix: $(wc -l < movies.txt | tr -d ' ') movie name(s): $(tr '\n' ' ' < movies.txt)" >&2
