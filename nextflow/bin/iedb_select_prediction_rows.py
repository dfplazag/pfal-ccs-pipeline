#!/usr/bin/env python3
"""Select the prediction rows to carry forward from an IEDB MHC-II table.

Replaces the workflow's `filter_tabular` step "Consensus MHC-II binding only" (wf2 steps 189/389)
when `--faithful_iedb` is off. See docs/decisions.md D7.

Why this step exists
--------------------
The published workflow calls IEDB with `method=recommended` and then keeps only the lines matching
the regex `Consensus`. In 2022 "recommended" for MHC-II *was* the consensus method, and every row
carried a `method` column reading e.g. "Consensus (smm/nn/sturniolo)". IEDB's recommended method is
now NetMHCIIpan-style: one row per peptide/allele, columns `core_peptide, peptide, score, rank`,
and the word "Consensus" appears nowhere. The regex therefore matches nothing and the workflow's
epitope tables come out empty even though the predictions themselves are complete.

This step does what that regex was *for* -- select the rows that are the recommended prediction --
in a way that states which layout it is looking at instead of pattern-matching on a method name.

Contract with the next step
---------------------------
wf2 steps 194/394 are an unmodified Galaxy `Filter1` with `c10<=1`, i.e. "percentile rank <= 1".
This script guarantees that **column 10 of its output is that percentile rank**, or fails. It does
not reorder, rewrite or add columns: rows are passed through byte-for-byte, minus the `#` header
(which Galaxy's `comment_char=true` also dropped).

Layouts
-------
consensus    `#ID allele seq_num start end length method peptide percentile_rank adjusted_rank ...`
             keep rows whose `method` contains "Consensus"; column 10 is `adjusted_rank`.
recommended  `#ID allele seq_num start end length core_peptide peptide score rank`
             every row is the single recommended prediction, so all are kept; column 10 is `rank`.

Any other header is a hard error: a changed IEDB response must stop the run, not quietly produce a
different answer.
"""
import argparse
import sys

RANK_COLUMNS = ('adjusted_rank', 'rank')   # permitted names for column 10
RANK_INDEX = 9                             # 0-based; Filter1 uses c10


def die(msg):
    sys.stderr.write('iedb_select_prediction_rows: %s\n' % msg)
    raise SystemExit(1)


def detect_layout(header):
    """Return ('consensus'|'recommended', rank_column_name) for a known header, else fail."""
    if header[:1] != ['#ID']:
        die('unexpected first column %r; an IEDB table starts with #ID' % (header[:1] or [''])[0])
    if 'method' in header and 'adjusted_rank' in header:
        return 'consensus'
    if header == ['#ID', 'allele', 'seq_num', 'start', 'end', 'length',
                  'core_peptide', 'peptide', 'score', 'rank']:
        return 'recommended'
    die('unrecognised IEDB table layout.\n'
        '  header seen: %s\n'
        '  known: consensus (has method + adjusted_rank) or recommended '
        '(#ID allele seq_num start end length core_peptide peptide score rank)\n'
        '  IEDB has changed its response format; this step refuses to guess which column is the '
        'percentile rank. Update this script deliberately.' % '\t'.join(header))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--in', dest='inp', required=True)
    ap.add_argument('--out', dest='out', required=True)
    a = ap.parse_args()

    with open(a.inp, encoding='utf-8') as fh:
        lines = fh.read().split('\n')
    while lines and lines[-1] == '':
        lines.pop()

    if not lines:
        # No predictions at all (upstream produced no sequences). Empty in, empty out.
        open(a.out, 'w').close()
        sys.stderr.write('iedb_select_prediction_rows: empty input, empty output\n')
        return

    header = lines[0].split('\t')
    layout = detect_layout(header)

    rank_name = header[RANK_INDEX] if len(header) > RANK_INDEX else '<missing>'
    if rank_name not in RANK_COLUMNS:
        die('column %d of this %s table is %r, not a percentile rank (%s). The next step filters '
            'c10<=1, so carrying these rows forward would filter the wrong column.'
            % (RANK_INDEX + 1, layout, rank_name, ' or '.join(RANK_COLUMNS)))

    method_index = header.index('method') if layout == 'consensus' else None

    kept, data_rows = [], 0
    for n, line in enumerate(lines[1:], start=2):
        if line == '' or line.startswith('#'):
            continue
        data_rows += 1
        fields = line.split('\t')
        if len(fields) != len(header):
            die('line %d has %d fields, the header has %d' % (n, len(fields), len(header)))
        if layout == 'consensus' and 'Consensus' not in fields[method_index]:
            continue
        try:
            rank = float(fields[RANK_INDEX])
        except ValueError:
            die('line %d: column %d (%s) is %r, which is not a number'
                % (n, RANK_INDEX + 1, rank_name, fields[RANK_INDEX]))
        if not 0.0 <= rank <= 100.0:
            die('line %d: %s is %g, outside 0-100, so it is not a percentile rank'
                % (n, rank_name, rank))
        kept.append(line)

    if data_rows and not kept:
        die('%d prediction rows, none selected. For a consensus table that means no row is marked '
            '"Consensus" -- the condition this step exists to detect. Refusing to emit an empty '
            'epitope table silently.' % data_rows)

    with open(a.out, 'w', encoding='utf-8') as fh:
        for line in kept:
            fh.write(line + '\n')

    sys.stderr.write('iedb_select_prediction_rows: layout=%s rank_column=%s(c%d) '
                     'rows_in=%d rows_kept=%d\n'
                     % (layout, rank_name, RANK_INDEX + 1, data_rows, len(kept)))


if __name__ == '__main__':
    main()
