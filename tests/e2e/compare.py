#!/usr/bin/env python3
"""Compare a Nextflow pipeline run with the usegalaxy.eu reference run, output by output.

usage: compare.py PROJ RESULTS_DIR [--json OUT] [--show N]

Categories
  identical          bytes equal (expected for every deterministic output)
  DIFFERENT          bytes differ and no documented reason applies  -> investigate
  iqtree_same_topo   IQ-TREE output (unseeded, decision D2): same model and unrooted topology
  iqtree_diff_topo   IQ-TREE output: model or topology differs
  iqtree_derived     output computed from an IQ-TREE result (support values etc. vary by design)
  iedb_deviation     IEDB output or anything downstream of it (decision D4: https endpoint; the
                     Galaxy reference tables are empty because the pinned wrapper got HTTP 308)
  both_absent        step failed/paused in Galaxy and produced nothing here either
  only_reference     Galaxy produced it, the pipeline did not                -> investigate
  only_pipeline      the pipeline produced it, Galaxy did not                -> investigate
  order_mismatch     a collection's element identifiers/order differ        -> investigate
"""
import argparse
import json
import os
import re
import sys

ap = argparse.ArgumentParser()
ap.add_argument('proj')
ap.add_argument('results')
ap.add_argument('--json')
ap.add_argument('--show', type=int, default=15)
a = ap.parse_args()

PROJ = os.path.abspath(a.proj)
RES = os.path.abspath(a.results)
DAG = json.load(open(os.path.join(PROJ, 'spec/galaxy-core/dag.json')))
INDEX = json.load(open(os.path.join(RES, 'index.json')))


def ref_dir(wf):
    return os.path.join(PROJ, 'tests/reference', wf, 'run1')


def locate(wf, step, out):
    width = 3 if wf == 'wf2' else 2
    rd = ref_dir(wf)
    prefix = 'step%0*d_' % (width, int(step))
    pat = re.compile(r'__%s(\.[A-Za-z0-9]+)?$' % re.escape(out))
    for f in sorted(os.listdir(rd)):
        if f.startswith(prefix) and not f.endswith('__element_identifiers.txt') and pat.search(f):
            return os.path.join(rd, f)
    return None


def ref_collection(p):
    ids_file = p + '__element_identifiers.txt'
    ids = [i for i in open(ids_file, encoding='utf-8').read().split('\n') if i] if os.path.exists(ids_file) else []
    files = {os.path.splitext(f)[0]: os.path.join(p, f) for f in os.listdir(p)} if os.path.isdir(p) else {}
    return ids, files


# --- which steps are IQ-TREE / IEDB, and what lies downstream of them -----------------------------
steps = {(wf, s['id']): s for wf in ('wf1', 'wf2') for s in DAG['workflows'][wf]['steps']}
children = {}
for (wf, sid), s in steps.items():
    for inp in s.get('inputs', []):
        for src in inp['sources']:
            children.setdefault((wf, src['step']), set()).add((wf, sid))


def descendants(roots):
    seen, todo = set(), list(roots)
    while todo:
        k = todo.pop()
        for c in children.get(k, ()):
            if c not in seen:
                seen.add(c); todo.append(c)
    return seen


iqtree_steps = {k for k, s in steps.items() if s.get('tool') == 'iqtree'}
iedb_steps = {k for k, s in steps.items() if s.get('tool') == 'iedb_api'}
iqtree_down = descendants(iqtree_steps)
iedb_down = descendants(iedb_steps) | iedb_steps


# --- newick topology ------------------------------------------------------------------------------
def bipartitions(newick):
    """Leaf set and non-trivial unrooted splits of a Newick tree (branch lengths and support ignored)."""
    s = re.sub(r'\[[^\]]*\]', '', newick.strip().rstrip(';'))
    tokens = re.findall(r"\(|\)|,|:[^,()]*|'[^']*'|[^(),:]+", s)
    leaves, stack, splits = [], [[]], []
    for idx, t in enumerate(tokens):
        if t == '(':
            stack.append([])
        elif t == ')':
            group = stack.pop()
            splits.append(frozenset(group))
            stack[-1].extend(group)
        elif t == ',' or t.startswith(':') or not t.strip():
            continue
        elif idx > 0 and tokens[idx - 1] == ')':
            continue          # internal node label / support value
        else:
            leaves.append(t.strip().strip("'"))
            stack[-1].append(t.strip().strip("'"))
    allset = frozenset(leaves)
    out = set()
    for sp in splits:
        if 1 < len(sp) < len(allset) - 1:
            side = sp if sorted(sp)[0] == sorted(allset)[0] else allset - sp
            out.add(frozenset(side))
    return allset, out


def iqtree_model(text):
    m = re.search(r'Best-fit model(?: according to [A-Z]+)?:\s*(\S+)', text)
    return m.group(1) if m else None


# --- compare ----------------------------------------------------------------------------------------
results = []           # (category, wf, step, output, identifier, detail)
seen_outputs = set()


def add(cat, wf, step, output, ident=None, detail=''):
    results.append((cat, wf, step, output, ident, detail))


by_output = {}
for rec in INDEX:
    if rec.get('kind') == 'collection_manifest':
        continue        # order is checked through element_index
    by_output.setdefault((rec['wf'], rec['step'], rec['output']), []).append(rec)


def ref_ids_only(wf, step, out):
    """Reference collections stored as identifiers only (no element files), e.g. wf1 steps 2-4."""
    width = 3 if wf == 'wf2' else 2
    prefix = 'step%0*d_' % (width, int(step))
    for f in sorted(os.listdir(ref_dir(wf))):
        if f.startswith(prefix) and f.endswith('__%s__element_identifiers.txt' % out):
            return [i for i in open(os.path.join(ref_dir(wf), f), encoding='utf-8').read().split('\n') if i]
    return None

for (wf, step, output), recs in sorted(by_output.items()):
    seen_outputs.add((wf, step, output))
    key = (wf, step)
    tool = steps[key].get('tool')
    rp = locate(wf, step, output)
    is_coll = any(r.get('identifier') is not None for r in recs)
    if rp is None:
        ids_only = ref_ids_only(wf, step, output)
        if ids_only is not None and is_coll:
            got_ids = [r['identifier'] for r in sorted(recs, key=lambda r: r.get('element_index') or 0)]
            add('identical_ids_only' if got_ids == ids_only else 'order_mismatch', wf, step, output, None,
                'reference stores identifiers only (%d elements)' % len(ids_only))
            continue
        cat = 'iedb_deviation' if key in iedb_down else 'only_pipeline'
        add(cat, wf, step, output, None, 'no reference file')
        continue
    pairs = []
    if is_coll:
        ids, files = ref_collection(rp)
        got_ids = [r['identifier'] for r in sorted(recs, key=lambda r: r.get('element_index') or 0)]
        if got_ids != ids and not (key in iedb_down):
            add('order_mismatch', wf, step, output, None, 'got %s... ref %s...' % (got_ids[:4], ids[:4]))
        for r in recs:
            pairs.append((r['identifier'], os.path.join(RES, r['rel']), files.get(r['identifier'], files.get((r['identifier'] or '').strip()))))
    else:
        pairs.append((None, os.path.join(RES, recs[0]['rel']), rp))
    for ident, gp, refp in pairs:
        if refp is None:
            add('iedb_deviation' if key in iedb_down else 'only_pipeline', wf, step, output, ident, 'element missing in reference')
            continue
        g, r = open(gp, 'rb').read(), open(refp, 'rb').read()
        if g == r and key in iedb_down and key not in iedb_steps:
            add('iedb_deviation', wf, step, output, ident,
                'bytes equal (%d) but not comparable: downstream of IEDB, whose current output differs from the 2022 consensus format' % len(g))
            continue
        if g == r:
            add('identical', wf, step, output, ident); continue
        if key in iedb_down:
            add('iedb_deviation', wf, step, output, ident, 'pipeline %d bytes, reference %d bytes' % (len(g), len(r))); continue
        if tool == 'iqtree':
            if output == 'treefile':
                ga, gs = bipartitions(g.decode()); ra, rs = bipartitions(r.decode())
                same = ga == ra and gs == rs
                add('iqtree_same_topo' if same else 'iqtree_diff_topo', wf, step, output, ident,
                    'RF=%d of %d' % (len(gs ^ rs), len(gs) + len(rs)))
            elif output == 'iqtree':
                gm, rm = iqtree_model(g.decode(errors='replace')), iqtree_model(r.decode(errors='replace'))
                add('iqtree_same_topo' if gm == rm else 'iqtree_diff_topo', wf, step, output, ident, 'model %s vs %s' % (gm, rm))
            else:
                add('iqtree_derived', wf, step, output, ident, 'support/distances vary without a seed')
            continue
        if key in iqtree_down:
            add('iqtree_derived', wf, step, output, ident, 'downstream of unseeded IQ-TREE'); continue
        add('DIFFERENT', wf, step, output, ident, 'pipeline %d bytes, reference %d bytes' % (len(g), len(r)))

# Galaxy workflow outputs the pipeline did not publish
for wf in ('wf1', 'wf2'):
    for s in DAG['workflows'][wf]['steps']:
        if s['type'] in ('data_input', 'data_collection_input', 'parameter_input'):
            continue    # workflow inputs: wf2 inputs 0/1 are wf1 outputs (compared there); 2-8 are repository FASTAs
        for o in s.get('outputs', []):
            k = (wf, s['id'], o['name'])
            if k in seen_outputs:
                continue
            rp = locate(wf, s['id'], o['name'])
            if rp is None:
                continue
            if os.path.isdir(rp):
                ids, files = ref_collection(rp)
                if not files:
                    add('both_absent', wf, s['id'], o['name'], None, 'empty reference collection')
                    continue
            if (wf, s['id']) in iedb_down:
                add('iedb_deviation', wf, s['id'], o['name'], None, 'not published by pipeline'); continue
            add('only_reference', wf, s['id'], o['name'], None, 'Galaxy output not published by the pipeline')

counts = {}
for r in results:
    counts[r[0]] = counts.get(r[0], 0) + 1
order = ['identical', 'identical_ids_only', 'DIFFERENT', 'order_mismatch', 'only_reference', 'only_pipeline', 'iqtree_same_topo',
         'iqtree_diff_topo', 'iqtree_derived', 'iedb_deviation', 'both_absent']
for c in order:
    if c in counts:
        print('%-18s %6d' % (c, counts[c]))
bad = [r for r in results if r[0] in ('DIFFERENT', 'order_mismatch', 'only_reference', 'only_pipeline', 'iqtree_diff_topo')]
for r in bad[:a.show]:
    print('  %-16s %s step %s %s %s %s' % r)
if a.json:
    json.dump([dict(zip(['category', 'wf', 'step', 'output', 'identifier', 'detail'], r)) for r in results], open(a.json, 'w'), indent=1)
sys.exit(1 if any(r[0] in ('DIFFERENT', 'order_mismatch', 'only_reference', 'only_pipeline') for r in bad) else 0)
