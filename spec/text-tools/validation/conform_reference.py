#!/usr/bin/env python3
"""Spec-conformance oracle for the Galaxy text-processing tools.

Each tool is re-implemented from spec/text-tools/<tool>.md (NOT from the Galaxy scripts) and its output is
compared byte-for-byte with the usegalaxy.eu reference outputs under tests/reference/<wf>/<run>/.
Pure standard library (Python >= 3.8). Reads data files only.

usage: python3 -I conform_reference.py <PROJ> wf2|wf1 [run1|replay]
"""
import sys, os, glob, json, re, math, gzip


def ffp(v):
    """numpy.format_float_positional(v) with defaults (unique=True, trim='k'), per Add_a_column1.md:
    shortest round-trip digits, positional notation, keep a trailing '.' for integral values."""
    if math.isnan(v): return 'nan'
    if math.isinf(v): return '-inf' if v < 0 else 'inf'
    r = repr(v)
    if 'e' in r or 'E' in r:
        mant, exp = r.lower().split('e'); exp = int(exp)
        neg = mant.startswith('-'); mant = mant.lstrip('-')
        ip, _, fp = mant.partition('.'); digits = (ip + fp).lstrip('0') or '0'
        point = len(ip) + exp
        if point <= 0: s = '0.' + '0' * (-point) + digits
        elif point >= len(digits): s = digits + '0' * (point - len(digits)) + '.'
        else: s = digits[:point] + '.' + digits[point:]
        r = ('-' if neg else '') + s
    if r.endswith('.0'): r = r[:-1]
    return r

PROJ, WF = sys.argv[1], sys.argv[2]
RUN = sys.argv[3] if len(sys.argv) > 3 else 'run1'
R = os.path.join(PROJ, 'tests/reference', WF, RUN)
wf = json.load(open([f for f in glob.glob(os.path.join(PROJ, 'galaxy/workflows', '*.ga'))
                     if os.path.basename(f).startswith('Fast' if WF == 'wf2' else 'wf1')][0]))
S = wf['steps']
W = 3 if WF == 'wf2' else 2

def locate(step, out):
    c = [p for p in glob.glob(os.path.join(R, 'step%0*d_*__%s*' % (W, int(step), out))) if not p.endswith('__element_identifiers.txt')]
    c = [p for p in c if re.search(r'__%s(\.[A-Za-z0-9]+)?$' % re.escape(out), p)]
    return c[0] if c else None

def read(p):
    return open(p, 'rb').read()

def as_inputs(p):
    """dataset -> ('ds', path); collection dir -> ('coll', [(id, path)...]) in element order"""
    if p is None: return None
    if os.path.isdir(p):
        ids = [i for i in open(p + '__element_identifiers.txt').read().split('\n') if i]
        files = {os.path.splitext(f)[0]: os.path.join(p, f) for f in os.listdir(p)}
        return ('coll', [(i, files.get(i, files.get(i.strip()))) for i in ids])
    return ('ds', p)

def lines_b(b):
    L = b.split(b'\n')
    if L and L[-1] == b'': L.pop()
    return L

# ---------------- tools ----------------
def up(b): return bytes(c - 32 if 97 <= c <= 122 else c for c in b)
def fld(l, n):
    f = l.split(b'\t'); return f[n - 1] if n - 1 < len(f) else b''
def c_sort_key(n, fold):
    return lambda l: ((up(fld(l, n)) if fold else fld(l, n)), l)

def gnu_join(L1, L2, j1, j2, filler, a1, a2, v1, v2, icase):
    j1 -= 1; j2 -= 1
    F1 = [l.split(b'\t') for l in L1]; F2 = [l.split(b'\t') for l in L2]
    ac1 = len(F1[0]) if F1 else 0; ac2 = len(F2[0]) if F2 else 0
    def key(f, j):
        k = f[j] if j < len(f) else b''
        return up(k) if icase else k
    def cmp(x, y):
        if len(x) == 0: return 0 if len(y) == 0 else -1
        if len(y) == 0: return 1
        return (x > y) - (x < y)
    def pf(f, i): 
        if f is not None and i < len(f) and f[i] != b'': return f[i]
        return filler
    def rest(f, j, ac):
        return [pf(f, i) for i in range(ac) if i != j]
    def out(f1, f2):
        k = pf(f1, j1) if f1 is not None else pf(f2, j2)
        return b'\t'.join([k] + rest(f1, j1, ac1) + rest(f2, j2, ac2))
    res = []; i = k = 0
    pairs = not (v1 or v2)
    while i < len(F1) and k < len(F2):
        d = cmp(key(F1[i], j1), key(F2[k], j2))
        if d < 0:
            if a1 or v1: res.append(out(F1[i], None))
            i += 1
        elif d > 0:
            if a2 or v2: res.append(out(None, F2[k]))
            k += 1
        else:
            ke = key(F1[i], j1); i2 = i; k2 = k
            while i2 < len(F1) and cmp(key(F1[i2], j1), ke) == 0: i2 += 1
            while k2 < len(F2) and cmp(key(F2[k2], j2), ke) == 0: k2 += 1
            if pairs:
                for a in range(i, i2):
                    for b in range(k, k2): res.append(out(F1[a], F2[b]))
            i, k = i2, k2
    while i < len(F1):
        if a1 or v1: res.append(out(F1[i], None))
        i += 1
    while k < len(F2):
        if a2 or v2: res.append(out(None, F2[k]))
        k += 1
    return b''.join(r + b'\n' for r in res)

def easyjoin(p, f1, f2):
    jt = p['jointype'].split()
    flags = list(zip(jt[::2], jt[1::2]))
    a1 = ('-a', '1') in flags; a2 = ('-a', '2') in flags; v1 = ('-v', '1') in flags; v2 = ('-v', '2') in flags
    c1, c2, ic = int(p['column1']), int(p['column2']), p['ignore_case']
    L1 = sorted(lines_b(read(f1)), key=c_sort_key(c1, ic)); L2 = sorted(lines_b(read(f2)), key=c_sort_key(c2, ic))
    return gnu_join(L1, L2, c1, c2, p['empty_string_filler'].encode(), a1, a2, v1, v2, ic)

def sorted_uniq(p, f, key=None):
    a = p['adv_opts']; s, e = int(a['column_start']), int(a['column_end'])
    fold = p['ignore_case']
    def k(l):
        kk = b'\t'.join(l.split(b'\t')[s - 1:e]); return up(kk) if fold else kk
    L = sorted(lines_b(read(f)), key=k)  # stable
    out = []; last = None
    for l in L:
        kk = k(l)
        if kk != last: out.append(l); last = kk
    return b''.join(l + b'\n' for l in out)

def text_lines(f):  # python universal-newline text mode
    return read(f).decode('utf-8').replace('\r\n', '\n').replace('\r', '\n').split('\n')

def filter_tabular(p, f):
    fl = json.loads(RES['filter_tabular'][json.dumps(p, sort_keys=True)]['filter_json'])
    L = text_lines(f)
    if L and L[-1] == '': L.pop()
    stream = [l.rstrip('\r\n') for l in L]
    stream = [l for l in stream if l]
    if p['comment_char']: stream = [l for l in stream if not l.startswith('#')]
    for d in fl:
        new = []; n = 0
        for l in stream:
            n += 1
            t = d['filter']
            if t == 'regex':
                m = re.search(d['pattern'], l) if d['action'].endswith('find') else re.match(d['pattern'], l)
                r = l if (bool(m) == d['action'].startswith('include')) else None
            elif t == 'select_columns':
                fs = l.split('\t'); r = '\t'.join(fs[c - 1] for c in d['columns'])
            elif t == 'replace':
                c = d['column'] - 1; r = '\t'.join(re.sub(d['pattern'], d['replace'], x) if j == c else x for j, x in enumerate(l.split('\t')))
            elif t == 'append_text': r = l + '\t' + d['column_text']
            elif t == 'append_line_num': r = '%s\t%d' % (l, n)
            else: raise Exception(t)
            if r: new.append(r)
        stream = new
    return ''.join('\t'.join(l.split('\t')) + '\n' for l in stream).encode()

def addValue(p, f):
    exp, it = p['exp'], p['iterate']
    num = re.match(r'^\d+$', exp) is not None
    i = int(exp) if num else 0
    out = []
    for l in read(f).split(b'\n')[:-1] if read(f).endswith(b'\n') else read(f).split(b'\n'):
        if it == 'no': out.append(l + b'\t' + exp.encode())
        else:
            out.append(l + b'\t' + (str(i).encode() if num else (exp + '-' + str(i)).encode())); i += 1
    return b''.join(x + b'\n' for x in out)

def mergeCols(p, f):
    cols = [p['col1'], p['col2']] + [c['datacol'] for c in p['columns']]
    out = []
    for l in text_lines(f):
        l = l.rstrip('\r\n')
        if l and not l.startswith('#'):
            fs = l.split('\t'); s = l + '\t'
            for c in cols:
                try: s += fs[int(c) - 1]
                except IndexError: pass
            out.append(s)
    return ''.join(x + '\n' for x in out).encode()

def tab2fasta(p, f):
    t = p['title_col']; t = t if isinstance(t, list) else t.split(','); sc = int(p['seq_col']) - 1
    out = []
    for l in text_lines(f):
        l = l.rstrip('\r\n')
        if l and not l.startswith('#'):
            fs = l.split('\t')
            try:
                title = [fs[int(j) - 1] for j in t]; seq = fs[sc]
            except IndexError: continue
            if title[0].startswith('>'): title[0] = title[0][1:]
            out.append('>%s\n%s\n' % ('_'.join(title), seq))
    return ''.join(out).encode()

def fasta2tab(p, f):
    L = read(f).decode().replace('\r\n', '\n').replace('\r', '\n').split('\n')
    if L and L[-1] == '': L.pop()
    if not L: return 'CRASH'
    o = []
    for i, l in enumerate(L):
        l = l.rstrip('\r\n')
        if not l or l.startswith('#'): continue
        if l.startswith('>'):
            l = l.replace('\t', ' ')
            if i > 0: o.append('\n')
            o.append(l[1:]); o.append('\t')
        else: o.append(l)
    if len(L) - 1 > 0: o.append('\n')
    return ''.join(o).encode()

def split_on_column(p, f):
    c = int(p['column']); groups = {}
    for l in lines_b(read(f)):
        groups.setdefault(fld(l, c).decode(), []).append(l)
    order = sorted(groups, key=lambda v: (v + '.tabular').encode())
    return ('coll', [(k, b''.join(x + b'\n' for x in groups[k])) for k in order])

def galaxy_column_types(b):
    def guess(s):
        if '_' not in s:
            try: int(s); return 'int'
            except ValueError: pass
            try: float(s); return 'float'
            except ValueError:
                if s.strip().lower() == 'na': return 'float'
        if ',' in s: return 'list'
        return 'str' if s != '' else None
    order = ['str', 'list', 'float', 'int']
    def over(new, old):
        if new is None or new == old: return False
        if old is None: return True
        return order.index(new) < order.index(old)
    types = []; first = []
    for i, line in enumerate(b.decode().split('\n')):
        if i == len(b.decode().split('\n')) - 1 and line == '': break
        line = line.rstrip('\r\n')
        if not line or line.startswith('#'): continue
        for k, x in enumerate(line.split('\t')):
            if k >= len(types): types.append(None)
            g = guess(x)
            if over(g, types[k]): types[k] = g
        if i == 0: first = types; types = [None] * len(first)
    if len(first) > len(types): types += first[len(types):]
    return [t if t is not None else (first[k] if k < len(first) and first[k] is not None else 'str') for k, t in enumerate(types)]

def column_maker(p, f):
    b = read(f); types = galaxy_column_types(b)
    conv = {'int': int, 'float': float, 'str': str, 'list': lambda s: [q.strip(' ') for q in s.split(',')]}
    expr = p['ops']['expressions'][0]['cond']; avoid = p['avoid_scientific_notation']
    n = len(types); fn = eval('lambda %s: %s' % (', '.join('c%d' % (i + 1) for i in range(n)), expr))
    out = []
    for l in b.decode('utf-8').split('\n')[:-1]:
        if not l or l.startswith('#'): continue
        fs = l.split('\t')
        if len(fs) != n: return 'FAIL'
        v = fn(*[conv[t](x) for t, x in zip(types, fs)])
        out.append('\t'.join(fs + [ffp(v) if (avoid and type(v) is float) else str(v)]))
    return ''.join(x + '\n' for x in out).encode()

def collapse(p, coll):
    o = b''
    for ident, path in coll:
        L = lines_b(read(path))
        if not L: o += ident.encode() + b'\t\n'
        for l in L: o += ident.encode() + b'\t' + l + b'\n'
    return o

def ccj(p, coll):
    fill = p['fill_char'].encode(); hdr = [b'#KEY']; acc = None
    for i, (ident, path) in enumerate(coll):
        L = lines_b(read(path))
        nf = len(L[0].split(b'\t')) if L else 0
        hdr += [ident.encode()] * max(nf - 1, 0)
        Ls = sorted(L)
        acc = Ls if i == 0 else lines_b(gnu_join(acc, Ls, 1, 1, fill, True, True, False, False, False))
    return b'\t'.join(hdr) + b'\n' + b''.join(l + b'\n' for l in acc)

def bg_uniq(p, f): return sorted_uniq(p, f)

def fbfi(p, f, which):
    L = read(f).decode().split('\n')
    recs = []; i = 0
    lines = [x + '\n' for x in L[:-1]] + ([L[-1]] if L[-1] else [])
    while i < len(lines):
        h = lines[i].rstrip(); parts = []; i += 1
        while i < len(lines) and lines[i][0] != '>': parts.append(lines[i].rstrip()); i += 1
        recs.append((h, parts))
    out = []; disc = []; used = set()
    hc, sc = p['header_criteria'], p['sequence_criteria']
    for h, parts in recs:
        seq = ''.join(parts); keep = True
        if hc['header_criteria_select'] == 'regexp' and not re.search(hc['regexp'], h): keep = False
        if sc['sequence_criteria_select'] == 'regexp' and not re.search(sc['regexp'], seq): keep = False
        txt = h + '\n' + ''.join(x + '\n' for x in parts)
        if keep:
            if p['dedup']:
                if seq in used: continue
                used.add(seq)
            out.append(txt)
        else: disc.append(txt)
    return (''.join(out) if which == 'output' else ''.join(disc)).encode()

def fq2fa(p, f):
    b = read(f)
    if b[:2] == b'\x1f\x8b': b = gzip.decompress(b)
    L = b.decode().split('\n'); o = []; i = 0
    while i < len(L):
        h = L[i].rstrip('\n\r'); i += 1
        if not h: continue
        seq = ''
        while not L[i].startswith('+'): seq += L[i].rstrip('\r'); i += 1
        i += 1; q = ''
        while len(q) < len(seq): q += L[i].rstrip('\r'); i += 1
        o.append('>%s\n%s\n' % (h[1:], seq))
    return ''.join(o).encode()

TOOLS = {'tp_easyjoin_tool': ('2in', easyjoin, ['infile1', 'infile2']), 'tp_sorted_uniq': ('1in', sorted_uniq, ['infile']),
         'filter_tabular': ('1in', filter_tabular, ['input']), 'addValue': ('1in', addValue, ['input']), 'mergeCols1': ('1in', mergeCols, ['input1']),
         'tab2fasta': ('1in', tab2fasta, ['input']), 'fasta2tab': ('1in', fasta2tab, ['input']), 'tp_split_on_column': ('split', split_on_column, ['infile']),
         'Add_a_column1': ('1in', column_maker, ['input']), 'collapse_dataset': ('reduce', collapse, ['input_list']),
         'collection_column_join': ('reduce', ccj, ['input_tabular']), 'bg_uniq': ('1in', bg_uniq, ['input']),
         'filter_by_fasta_ids': ('fbfi', fbfi, ['input']), 'fastq_to_fasta_python': ('1in', fq2fa, ['input_file']), 'tp_cat': ('cat', None, ['inputs'])}
RES = {'filter_tabular': {}}
for s in json.load(open(os.path.join(PROJ, 'spec/text-tools/filter_tabular.params.json')))['distinct_parameter_sets']:
    RES['filter_tabular'][json.dumps(s['params'], sort_keys=True)] = s['resolved']

def clean(v):
    if isinstance(v, dict):
        if v.get('__class__') == 'ConnectedValue': return '<connected>'
        return {k: clean(x) for k, x in sorted(v.items()) if k not in ('__page__', '__rerun_remap_job_id__')}
    if isinstance(v, list): return [clean(x) for x in v]
    return v

stats = {}
def record(tool, ok, msg=None):
    s = stats.setdefault(tool, [0, 0, 0, []])
    s[0 if ok is True else (2 if ok is None else 1)] += 1
    if ok is False and len(s[3]) < 4: s[3].append(msg)

for sid, st in sorted(S.items(), key=lambda kv: int(kv[0])):
    tid = st.get('tool_id') or ''
    short = tid.split('/')[-2] if '/' in tid else tid
    if short not in TOOLS: continue
    kind, fn, innames = TOOLS[short]
    p = clean(json.loads(st['tool_state']))
    conns = st['input_connections']
    def src(name):
        c = conns[name]; c = c if isinstance(c, list) else [c]
        return [as_inputs(locate(x['id'], x['output_name'])) for x in c]
    try:
        if kind == 'cat':
            ins = src('inputs')
            if any(i is None for i in ins): record(short, None); continue
            if all(i[0] == 'ds' for i in ins):
                exp = b''.join(read(i[1]) for i in ins); got = read(locate(sid, 'out_file1'))
                record(short, exp == got, (sid, 'cat'))
            continue
        outname = {'tp_easyjoin_tool': 'output', 'tp_sorted_uniq': 'outfile', 'filter_tabular': 'output', 'addValue': 'out_file1', 'mergeCols1': 'out_file1',
                   'tab2fasta': 'output', 'fasta2tab': 'output', 'tp_split_on_column': 'split_output', 'Add_a_column1': 'out_file1', 'collapse_dataset': 'output',
                   'collection_column_join': 'tabular_output', 'bg_uniq': 'outfile', 'fastq_to_fasta_python': 'output_file'}.get(short)
        if kind == 'fbfi':
            ins = src('input')[0]
            for which in (['output', 'discarded'] if p['output_discarded'] else ['output']):
                gp = locate(sid, which)
                if ins is None or gp is None: record(short, None); continue
                record(short, fbfi(p, ins[1], which) == read(gp), (sid, which))
            continue
        gp = as_inputs(locate(sid, outname))
        if kind == 'reduce':
            ins = src(innames[0])[0]
            if ins is None or gp is None: record(short, None); continue
            record(short, fn(p, ins[1]) == read(gp[1]), (sid,))
            continue
        if kind == '2in':
            a, b = src(innames[0])[0], src(innames[1])[0]
            if a is None or b is None or gp is None: record(short, None); continue
            if a[0] == 'ds' and b[0] == 'ds':
                record(short, fn(p, a[1], b[1]) == read(gp[1]), (sid,))
            else:
                A = dict(a[1]) if a[0] == 'coll' else None; B = dict(b[1]) if b[0] == 'coll' else None
                for ident, path in gp[1]:
                    fa = A[ident] if A else a[1]; fb = B[ident] if B else b[1]
                    record(short, fn(p, fa, fb) == read(path), (sid, ident))
            continue
        ins = src(innames[0])[0]
        if ins is None or gp is None: record(short, None); continue
        pairs = [(None, ins[1], gp[1])] if ins[0] == 'ds' else None
        if kind == 'split':
            items = [ins[1]] if ins[0] == 'ds' else [p_ for _, p_ in ins[1]]
            if ins[0] == 'ds':
                exp = fn(p, ins[1]); got = [(i, read(pp)) for i, pp in gp[1]]
                ok_ = exp[1] == got
                if not ok_: print('SPLITDIFF', sid, [x[0] for x in exp[1]][:6], [x[0] for x in got][:6])
                record(short, ok_, (sid,))
            else:
                record(short, None)
            continue
        if ins[0] == 'ds' and gp[0] == 'ds':
            r = fn(p, ins[1]); record(short, r == read(gp[1]), (sid,))
        elif ins[0] == 'coll' and gp[0] == 'coll':
            G = dict(gp[1])
            for ident, path in ins[1]:
                if ident not in G: continue
                r = fn(p, path); record(short, r == read(G[ident]), (sid, ident))
        else: record(short, None)
    except Exception as e:
        record(short, False, (sid, 'EXC', repr(e)[:200]))
for k, v in sorted(stats.items()):
    print('%-24s match=%d diff=%d skipped=%d %s' % (k, v[0], v[1], v[2], v[3] if v[3] else ''))

# ---------------- table_compute (pandas 1.2.4 semantics per table_compute.md) ----------------
E10 = [float('1e%d' % k) for k in range(309)]
NA_DEFAULT = {'', '#N/A', '#N/A N/A', '#NA', '-1.#IND', '-1.#QNAN', '-NaN', '-nan', '1.#IND', '1.#QNAN', '<NA>',
              'N/A', 'NA', 'NULL', 'NaN', 'n/a', 'nan', 'null'}


def precise_xstrtod(s):
    m = re.fullmatch(r'\s*([+-]?)(\d*)(?:\.(\d*))?(?:[eE]([+-]?\d+))?\s*', s)
    if not m or (m.group(2) == '' and (m.group(3) or '') == ''):
        t = s.strip().lower()
        if t.lstrip('+-') in ('inf', 'infinity'): return float('-inf') if t.startswith('-') else float('inf')
        raise ValueError(s)
    number = 0.0; nd = 0; exponent = 0; ndec = 0
    for ch in m.group(2):
        if nd < 17: number = number * 10.0 + (ord(ch) - 48); nd += 1
        else: exponent += 1
    for ch in (m.group(3) or ''):
        if nd >= 17: break
        number = number * 10.0 + (ord(ch) - 48); nd += 1; ndec += 1
    exponent -= ndec
    if m.group(1) == '-': number = -number
    if m.group(4): exponent += int(m.group(4))
    if exponent > 308: return math.copysign(float('inf'), number)
    if exponent > 0: number *= E10[exponent]
    elif exponent < -308: number = 0.0 if exponent < -616 else number / E10[-308 - exponent] / E10[308]
    elif exponent < 0: number /= E10[-exponent]
    return number


def np_pairwise_sum(a):
    n = len(a)
    if n < 8:
        s = 0.0
        for v in a: s += v
        return s
    if n <= 128:
        r = list(a[:8]); i = 8
        while i < n - (n % 8):
            for j in range(8): r[j] += a[i + j]
            i += 8
        s = ((r[0] + r[1]) + (r[2] + r[3])) + ((r[4] + r[5]) + (r[6] + r[7]))
        while i < n: s += a[i]; i += 1
        return s
    n2 = n // 2; n2 -= n2 % 8
    return np_pairwise_sum(a[:n2]) + np_pairwise_sum(a[n2:])


def infer_and_format(col, prec):
    """pandas C-parser dtype inference (NA disabled) + to_csv('%.Nf') re-formatting of one column."""
    if all(re.fullmatch(r'\s*[+-]?\d+\s*', v) for v in col): return [str(int(v)) for v in col]
    try: return ['%.*f' % (prec, precise_xstrtod(v)) for v in col]
    except ValueError: pass
    if all(v in ('True', 'TRUE', 'true', 'False', 'FALSE', 'false') for v in col): return ['True' if v.lower() == 'true' else 'False' for v in col]
    return list(col)


def table_compute_checks():
    def coll_dir(step):
        return [x for x in glob.glob(os.path.join(R, 'step%0*d_*' % (W, int(step)))) if os.path.isdir(x)][0]
    def one(step, out):
        return locate(step, out)
    for sid, st in sorted(S.items(), key=lambda kv: int(kv[0])):
        if 'table_compute' not in (st.get('tool_id') or ''): continue
        p = clean(json.loads(st['tool_state'])); sing = p['singtabop']; prec = int(p['precision'])
        try:
            if sing['use_type'] == 'single':
                inp = as_inputs(locate(sing and st['input_connections']['singtabop|input']['id'], st['input_connections']['singtabop|input']['output_name']))
                outp = as_inputs(locate(sid, 'table'))
                if inp is None or outp is None: record('table_compute', None); continue
                mode = sing['user']['mode']
                def run(path):
                    L = [l for l in open(path).read().split('\n')[:-1] if l != '']
                    rows = [l.split('\t') for l in L]
                    if mode == 'fulltable':   # table / table.sum(0), index = col1, header=None
                        tot = sum(int(r[1]) for r in rows)
                        return ''.join('%s\t%.*f\n' % (r[0].strip(), prec, int(r[1]) / tot) for r in rows)
                    if mode == 'matrixapply' and sing['user']['matrixapply_func']['vector_op'] == 'count':
                        hdr = rows[0]
                        return ''.join('%s\t%d\n' % (hdr[j].strip(), sum(1 for r in rows[1:] if j < len(r) and r[j] not in NA_DEFAULT)) for j in range(1, len(hdr)))
                    if mode == 'matrixapply':   # mean / std over column 2 (index = col1)
                        x = [float(int(r[1])) for r in rows]; n = len(x)
                        avg = np_pairwise_sum(x) / n
                        if sing['user']['matrixapply_func']['vector_op'] == 'mean': return '%.*f\n' % (prec, avg)
                        if n - 1 <= 0: return '""\n'
                        return '%.*f\n' % (prec, math.sqrt(np_pairwise_sum([(avg - v) ** 2 for v in x]) / (n - 1)))
                    if mode == 'select':        # cols 1:35, all rows, index=False
                        cols = list(zip(*[r[:35] for r in rows]))
                        fcols = [infer_and_format(c, prec) for c in cols]
                        return ''.join('\t'.join(v) + '\n' for v in zip(*fcols))
                    raise Exception(mode)
                if inp[0] == 'ds':
                    record('table_compute', run(inp[1]).encode() == read(outp[1]), (sid,))
                else:
                    G = dict(outp[1])
                    for ident, path in inp[1]:
                        if ident in G: record('table_compute', run(path).encode() == read(G[ident]), (sid, ident))
            else:   # multiple: table1 + (table2 * 2)
                c = st['input_connections']
                t1 = open(locate(c['singtabop|tables_0|input']['id'], c['singtabop|tables_0|input']['output_name'])).read().split()
                t2 = open(locate(c['singtabop|tables_1|input']['id'], c['singtabop|tables_1|input']['output_name'])).read().split()
                exp = ''.join('%.*f\n' % (prec, precise_xstrtod(a) + precise_xstrtod(b) * 2) for a, b in zip(t1, t2))
                record('table_compute', exp.encode() == read(locate(sid, 'table')), (sid,))
        except Exception as e:
            record('table_compute', False, (sid, 'EXC', repr(e)[:200]))


table_compute_checks()
print('--- table_compute')
v = stats.get('table_compute', [0, 0, 0, []])
print('%-24s match=%d diff=%d skipped=%d %s' % ('table_compute', v[0], v[1], v[2], v[3] if v[3] else ''))
