#!/usr/bin/env python3
"""Tests for nextflow/bin/iedb_select_prediction_rows.py (decision D7).

The point of that step is that it cannot silently produce an empty epitope table again, so most
of these tests assert that it *fails* rather than that it succeeds.

usage: python3 -I tests/e2e/test_iedb_select.py
"""
import os
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
SCRIPT = os.path.join(HERE, '..', '..', 'nextflow', 'bin', 'iedb_select_prediction_rows.py')

CONSENSUS_HDR = ['#ID', 'allele', 'seq_num', 'start', 'end', 'length', 'method', 'peptide',
                 'percentile_rank', 'adjusted_rank']
RECOMMENDED_HDR = ['#ID', 'allele', 'seq_num', 'start', 'end', 'length', 'core_peptide',
                   'peptide', 'score', 'rank']


def row(hdr, **kw):
    base = {'#ID': 'seq1', 'allele': 'HLA-DRB1*07:01', 'seq_num': '1', 'start': '1', 'end': '15',
            'length': '15', 'method': 'Consensus (smm/nn/sturniolo)', 'peptide': 'A' * 15,
            'percentile_rank': '0.5', 'adjusted_rank': '0.5', 'core_peptide': 'AAAAAAAAA',
            'score': '0.8', 'rank': '0.5'}
    base.update(kw)
    return '\t'.join(base[c] for c in hdr)


def run(text):
    d = tempfile.mkdtemp()
    inp, out = os.path.join(d, 'in.tsv'), os.path.join(d, 'out.tsv')
    with open(inp, 'w') as fh:
        fh.write(text)
    p = subprocess.run([sys.executable, '-I', SCRIPT, '--in', inp, '--out', out],
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, universal_newlines=True)
    got = open(out).read() if os.path.exists(out) else None
    return p.returncode, got, p.stderr


def table(hdr, rows):
    return '\n'.join(['\t'.join(hdr)] + rows) + '\n'


FAILURES = []


def check(name, cond, detail=''):
    print('%-4s %s%s' % ('ok' if cond else 'FAIL', name, '' if cond else '  <- ' + detail))
    if not cond:
        FAILURES.append(name)


# 1. consensus layout: keep Consensus rows, drop the others and the header
rc, out, _ = run(table(CONSENSUS_HDR, [
    row(CONSENSUS_HDR),
    row(CONSENSUS_HDR, method='NetMHCIIpan', adjusted_rank='0.1'),
    row(CONSENSUS_HDR, adjusted_rank='40'),
]))
check('consensus: keeps only Consensus rows', rc == 0 and out is not None and len(out.strip().split('\n')) == 2, repr(out))
check('consensus: drops the # header', rc == 0 and out is not None and not out.startswith('#'))

# 2. recommended layout: keep every row
rc, out, err = run(table(RECOMMENDED_HDR, [row(RECOMMENDED_HDR), row(RECOMMENDED_HDR, rank='99')]))
check('recommended: keeps every prediction row', rc == 0 and out is not None and len(out.strip().split('\n')) == 2, repr(out))
check('recommended: reports the layout it used', 'layout=recommended' in err, err)

# 3. column 10 must be the percentile rank in both layouts
for hdr, name in ((CONSENSUS_HDR, 'consensus'), (RECOMMENDED_HDR, 'recommended')):
    check('%s: column 10 is the rank column' % name, hdr[9] in ('adjusted_rank', 'rank'))

# 4. the failures that matter
rc, _, err = run('#ID\tfoo\tbar\n1\t2\t3\n')
check('unknown layout fails', rc == 1 and 'unrecognised' in err, err)

swapped = ['#ID', 'allele', 'seq_num', 'start', 'end', 'length', 'core_peptide', 'peptide', 'rank', 'score']
rc, _, err = run(table(swapped, []))
check('rank not in column 10 fails', rc == 1, err)

rc, _, err = run(table(CONSENSUS_HDR, [row(CONSENSUS_HDR, method='NetMHCIIpan')]))
check('consensus table with no Consensus row fails', rc == 1 and 'none selected' in err, err)

rc, _, err = run(table(RECOMMENDED_HDR, [row(RECOMMENDED_HDR, rank='not-a-number')]))
check('non-numeric rank fails', rc == 1, err)

rc, _, err = run(table(RECOMMENDED_HDR, [row(RECOMMENDED_HDR, rank='500')]))
check('rank outside 0-100 fails', rc == 1, err)

rc, _, err = run('\t'.join(RECOMMENDED_HDR) + '\nonly\ttwo\n')
check('wrong field count fails', rc == 1, err)

# 5. genuinely empty input is not an error (upstream produced no sequences)
rc, out, _ = run('')
check('empty input gives empty output, exit 0', rc == 0 and out == '')

print()
if FAILURES:
    print('%d FAILED: %s' % (len(FAILURES), ', '.join(FAILURES)))
    raise SystemExit(1)
print('all checks passed')
