#!/usr/bin/env python3
"""Golden tests: run `pgt` on the real inputs of every Galaxy step it supports and compare bytes
with the usegalaxy.eu reference outputs (tests/reference/<wf>/run1).

The harness is generic: inputs, per-sample map-over, reductions and collection outputs come from
spec/galaxy-core/dag.json, so no tool needs special handling here.

usage: golden.py PROJ --pgt PATH [--wf wf1|wf2|all] [--tool ID ...] [--step N ...]
                      [--workdir DIR] [--show N] [--keep]
Exit status 0 only if no compared output differs and no supported step errored.
"""
import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile

ap = argparse.ArgumentParser()
ap.add_argument('proj')
ap.add_argument('--pgt', required=True)
ap.add_argument('--wf', default='all', choices=['wf1', 'wf2', 'all'])
ap.add_argument('--tool', action='append', default=[])
ap.add_argument('--step', action='append', type=int, default=[])
ap.add_argument('--workdir')
ap.add_argument('--show', type=int, default=5)
ap.add_argument('--keep', action='store_true')
a = ap.parse_args()

PROJ = os.path.abspath(a.proj)
DAG = json.load(open(os.path.join(PROJ, 'spec/galaxy-core/dag.json')))
SUPPORTED = set(subprocess.run([a.pgt, 'tools'], capture_output=True, text=True, check=True).stdout.split())
WORK = a.workdir or tempfile.mkdtemp(prefix='pgt-golden-')
os.makedirs(WORK, exist_ok=True)

stats = {}          # tool -> [match, diff, skipped, error]
problems = []       # (tool, wf, step, detail)


def note(tool, kind, detail=None):
    s = stats.setdefault(tool, [0, 0, 0, 0])
    s[{'match': 0, 'diff': 1, 'skip': 2, 'error': 3}[kind]] += 1
    if kind in ('diff', 'error'):
        problems.append((tool, detail))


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


def as_ref(p):
    """dataset -> ('ds', path); collection dir -> ('coll', [(identifier, path or None)]) in element order."""
    if p is None:
        return None
    if os.path.isdir(p):
        ids_file = p + '__element_identifiers.txt'
        ids = [i for i in open(ids_file, encoding='utf-8').read().split('\n') if i] if os.path.exists(ids_file) else []
        files = {os.path.splitext(f)[0]: os.path.join(p, f) for f in os.listdir(p)}
        return ('coll', [(i, files.get(i, files.get(i.strip()))) for i in ids])
    return ('ds', p)


def write_manifest(path, elements):
    with open(path, 'w', encoding='utf-8') as fh:
        for ident, p in elements:
            fh.write('%s\t%s\n' % (ident, p))


def read_bytes(p):
    with open(p, 'rb') as fh:
        return fh.read()


def run_pgt(tool, params_path, ins, in_lists, outs, out_colls):
    cmd = [a.pgt, 'run', '--tool', tool, '--params', params_path]
    for k, v in ins: cmd += ['--in', '%s=%s' % (k, v)]
    for k, v in in_lists: cmd += ['--in-list', '%s=%s' % (k, v)]
    for k, v in outs: cmd += ['--out', '%s=%s' % (k, v)]
    for k, v in out_colls: cmd += ['--out-coll', '%s=%s' % (k, v)]
    r = subprocess.run(cmd, capture_output=True, text=True)
    return r.returncode, (r.stderr or r.stdout).strip()[-400:]


def compare_coll(tool, where, got_dir, ref):
    man = os.path.join(got_dir, 'manifest.tsv')
    got = []
    if os.path.exists(man):
        for line in open(man, encoding='utf-8').read().split('\n'):
            if line:
                ident, fn = line.split('\t', 1)
                got.append((ident, os.path.join(got_dir, fn)))
    got_ids, ref_ids = [g[0] for g in got], [r[0] for r in ref[1]]
    if got_ids != ref_ids:
        note(tool, 'diff', '%s: element order/identifiers differ: got %s... ref %s...' % (where, got_ids[:5], ref_ids[:5]))
        return
    for (ident, gp), (_, rp) in zip(got, ref[1]):
        if rp is None:
            note(tool, 'skip'); continue
        note(tool, 'match' if read_bytes(gp) == read_bytes(rp) else 'diff', '%s element %r' % (where, ident))


for wf in (['wf1', 'wf2'] if a.wf == 'all' else [a.wf]):
    for st in DAG['workflows'][wf]['steps']:
        tool = st.get('tool')
        if st['type'] != 'tool' or tool not in SUPPORTED:
            continue
        if a.tool and tool not in a.tool:
            continue
        if a.step and st['id'] not in a.step:
            continue
        sid = st['id']
        where = '%s step %d %s' % (wf, sid, st.get('label') or '')
        sdir = os.path.join(WORK, wf, 'step%03d' % sid)
        shutil.rmtree(sdir, ignore_errors=True)
        os.makedirs(sdir)
        params_path = os.path.join(sdir, 'params.json')
        json.dump(st['params'], open(params_path, 'w'), indent=1)

        mapped = set((st.get('map_over') or {}).get('inputs') or [])
        ins, in_lists, mapped_src, missing = [], [], None, False
        for inp in st['inputs']:
            name = inp['input']
            refs = [as_ref(locate(wf, s['step'], s['output_name'])) for s in inp['sources']]
            if any(r is None for r in refs):
                missing = True; break
            is_list = inp['param_kind'] == 'data_collection' or 'multiple=true' in inp['param_kind'] or bool(inp.get('consumes'))
            if name in mapped:
                mapped_src = (name, refs[0])
            elif is_list:
                elements = []
                for s, r in zip(inp['sources'], refs):
                    if r[0] == 'coll':
                        elements += r[1]
                    else:
                        elements.append(('%s_%s' % (s['step'], s['output_name']), r[1]))
                if any(p is None for _, p in elements):
                    missing = True; break
                mpath = os.path.join(sdir, 'in_%s.tsv' % re.sub(r'[^A-Za-z0-9]+', '_', name))
                write_manifest(mpath, elements)
                in_lists.append((name, mpath))
            else:
                if refs[0][0] != 'ds':
                    missing = True; break
                ins.append((name, refs[0][1]))
        out_refs = {o['name']: (o, as_ref(locate(wf, sid, o['name']))) for o in st['outputs']}
        if missing or any(r is None for _, r in out_refs.values()):
            note(tool, 'skip'); continue

        if mapped_src:
            name, coll = mapped_src
            if coll[0] != 'coll':
                note(tool, 'skip'); continue
            for ident, epath in coll[1]:
                if epath is None:
                    note(tool, 'skip'); continue
                edir = os.path.join(sdir, 'el_%s' % re.sub(r'[^A-Za-z0-9._-]+', '_', ident))
                os.makedirs(edir, exist_ok=True)
                outs = [(o, os.path.join(edir, o)) for o in out_refs]
                rc, err = run_pgt(tool, params_path, ins + [(name, epath)], in_lists, outs, [])
                if rc != 0:
                    note(tool, 'error', '%s element %r: %s' % (where, ident, err)); continue
                for oname, (o, ref) in out_refs.items():
                    refmap = dict(ref[1]) if ref[0] == 'coll' else {}
                    rp = refmap.get(ident)
                    if rp is None:
                        note(tool, 'skip'); continue
                    note(tool, 'match' if read_bytes(os.path.join(edir, oname)) == read_bytes(rp) else 'diff',
                         '%s output %s element %r' % (where, oname, ident))
            continue

        outs, out_colls = [], []
        for oname, (o, ref) in out_refs.items():
            if o['kind'] == 'collection':
                out_colls.append((oname, os.path.join(sdir, 'out_' + oname)))
            else:
                outs.append((oname, os.path.join(sdir, 'out_' + oname)))
        rc, err = run_pgt(tool, params_path, ins, in_lists, outs, out_colls)
        if rc != 0:
            note(tool, 'error', '%s: %s' % (where, err)); continue
        for oname, gp in outs:
            ref = out_refs[oname][1]
            note(tool, 'match' if read_bytes(gp) == read_bytes(ref[1]) else 'diff', '%s output %s' % (where, oname))
        for oname, gdir in out_colls:
            compare_coll(tool, '%s output %s' % (where, oname), gdir, out_refs[oname][1])

print('%-28s %7s %6s %7s %6s' % ('tool', 'match', 'diff', 'skipped', 'error'))
for t in sorted(stats):
    m, d, s, e = stats[t]
    print('%-28s %7d %6d %7d %6d' % (t, m, d, s, e))
tot = [sum(v[i] for v in stats.values()) for i in range(4)]
print('%-28s %7d %6d %7d %6d' % ('TOTAL', *tot))
for tool, detail in problems[:a.show]:
    print('  [%s] %s' % (tool, detail))
if not a.keep and not a.workdir:
    shutil.rmtree(WORK, ignore_errors=True)
sys.exit(1 if tot[1] or tot[3] else 0)
