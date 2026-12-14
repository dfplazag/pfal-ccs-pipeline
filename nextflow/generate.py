#!/usr/bin/env python3
"""Generate the Nextflow (DSL2) pipeline from the two pinned Galaxy workflows.

Source of truth: spec/galaxy-core/dag.json (built from the pinned .ga files by
spec/galaxy-core/scripts/build_dag.py) plus the .ga files themselves (for `workflow_outputs`,
which dag.json lists without their output names). Every Galaxy step becomes exactly one
statement in main.nf; nothing in main.nf / modules / params is edited by hand.

usage: python3 nextflow/generate.py [--check]
    --check   regenerate into a temp dir and fail if the committed files differ

Writes (all under nextflow/):
    main.nf                    entry workflow: wf1 -> wf2, one block per Galaxy step
    nextflow.config            params, containers, resources, profiles, publishing
    modules/*.nf               PGT (generic Rust CLI step), one process per bio-tool family,
                               DETECT_READ_NAME_PREFIX, channel helper functions (galaxy.nf)
    params/wf<N>_step<NNN>.json  the step's Galaxy tool state (dag.json `params`), as given to
                               `pgt run --params`; steps 9 and 11 of wf2 contain @@...@@
                               placeholders filled at run time (see RUNTIME_PARAMS)
    galaxy_outputs.json        every published output: wf, step, label, output, kind, ext, dir
    test/lib12_subset.samplesheet.csv  wf1 list order of the usegalaxy.eu reference run
"""
import argparse
import filecmp
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
PROJ = os.path.dirname(HERE)
DAG_PATH = os.path.join(PROJ, 'spec/galaxy-core/dag.json')

# ---------------------------------------------------------------------------------------------
# Containers (spec/bio-tools/README.md; all linux/amd64-only BioContainers, pinned by digest).
# EMBOSS: the -1 rebuild (2025-07-04) is what usegalaxy.eu resolves for the 2026-11-27
# reference run (Galaxy's version_sorted prefers the highest build).
# ---------------------------------------------------------------------------------------------
IMAGES = {
    'blast': 'quay.io/biocontainers/blast:2.16.0--h66d330f_5@sha256:9dfc69f990c0aeb936276ee591ed32919a79f46dfa34060055e05a050a17959c',
    'emboss': 'quay.io/biocontainers/mulled-v2-d7b6982b52f20b35fcbe3a2dcac917d683d5f7d9:141d853a536dd1614dcc5311f82f5dc0eb17e776-1@sha256:0c23d55ead1606e0fb7c81753f45473db4898cc1a5bda08e13e98fe17c941bd3',
    'mafft': 'quay.io/biocontainers/mulled-v2-027f30e88c6da4ab4b0170ff590dbab158b07243:43ff19c348e21674cd51004463f1ea0b2e5f2336-0@sha256:9734f8242e1c2f4534e1b0bf18d5ca9bf032f7608c1fa1fef31f67340c3f22c9',
    'iqtree': 'quay.io/biocontainers/iqtree:2.4.0--h503566f_0@sha256:604552032e25a7a8d30c8d2f6cbc72b576f2f8159b4d5a0bc17c28dfd9e55511',
    'openms': 'quay.io/biocontainers/mulled-v2-28021a96b7c1ebebbaa6891a5241ba0983671929:bd7d2995506cab179bbca4badd8ee7486b5d5f37-0@sha256:cf0c1b654a6896c5a1e1d3fde9f917c3c25cc7d8dd8d14169ada1876c4e3e8bd',
    'python37': 'quay.io/biocontainers/python:3.7--1@sha256:e3f9dc2c04fcd82a77c7bdef470fb6697388d6ce86fcb45de901a870cdb1c3dd',
}

# Galaxy short tool id -> (process name, module file, [galaxy input names in process order], label)
BIO = {
    'ncbi_blastn_wrapper': ('BLASTN', 'blastn', ['query', 'db_opts|subject'], 'blastn'),
    'EMBOSS: revseq82': ('EMBOSS_REVSEQ', 'emboss', ['input1'], 'emboss'),
    'EMBOSS: transeq101': ('EMBOSS_TRANSEQ', 'emboss', ['input1'], 'emboss'),
    'rbc_mafft': ('MAFFT', 'mafft', ['input|batches_0|inputs'], 'mafft'),
    'iqtree': ('IQTREE', 'iqtree', ['general_options|s'], 'iqtree'),
    'Digestor': ('OPENMS_DIGESTOR', 'openms', ['in'], 'openms'),
    'iedb_api': ('IEDB_API', 'iedb', ['sequence|seq_fasta'], 'iedb'),
}

# Dataset-specific parameters filled at run time (decision D5). (wf, step) -> list of
# (param path, value in the pinned .ga, placeholder template).
RUNTIME_PARAMS = {
    ('wf2', 9): [(['cond'], 'c2>=113', 'c2>=@@READ_COUNT_THRESHOLD@@')],
    ('wf2', 11): [(['linefilters', 0, 'filter', 'regex_pattern'], 'm64204e_230211_145125/',
                   '@@READ_NAME_PREFIX_REGEX@@')],
}

# wf1 -> wf2 linking (D5): wf2 data inputs fed by wf1 outputs.
WF2_FROM_WF1 = {0: (5, 'output'), 1: (6, 'out_file1')}
WF1_THRESHOLD_STEP = (10, 'table')


def die(msg):
    sys.exit('generate.py: ' + msg)


def sha256(path):
    with open(path, 'rb') as fh:
        return hashlib.sha256(fh.read()).hexdigest()


def gq(s):
    """Groovy single-quoted string literal (no interpolation; backslash escapes)."""
    s = str(s).replace('\\', '\\\\').replace("'", "\\'").replace('\n', '\\n').replace('\t', '\\t').replace('\r', '\\r')
    return "'" + s + "'"


def sh_q(s):
    """POSIX shell single quoting."""
    return "'" + str(s).replace("'", "'\\''") + "'"


def safe_name(s):
    return re.sub(r'[^A-Za-z0-9._-]+', '_', s.strip()).strip('_') or 'step'


def get_path(d, path):
    for p in path:
        d = d[p]
    return d


def set_path(d, path, v):
    for p in path[:-1]:
        d = d[p]
    d[path[-1]] = v


def pgt_supported():
    """Galaxy tool ids implemented by pgt (rust/src/tools/mod.rs SUPPORTED)."""
    src = open(os.path.join(PROJ, 'rust/src/tools/mod.rs'), encoding='utf-8').read()
    m = re.search(r'pub const SUPPORTED: &\[&str\] = &\[(.*?)\];', src, re.S)
    if not m:
        die('cannot find SUPPORTED in rust/src/tools/mod.rs')
    return re.findall(r'"([^"]+)"', m.group(1))


# ---------------------------------------------------------------------------------------------
# Bio-tool command rendering: each function renders the Galaxy wrapper's Cheetah template for
# the step's tool state (the branches the template would take), with the staged file names the
# module uses in place of Galaxy's dataset paths, and asserts that every parameter that would
# change the command (a template branch not implemented here) has its inert value. Float params
# render as Python str(float), integers as str(int), as Galaxy does.
# ---------------------------------------------------------------------------------------------

def fstr(v):
    return str(float(v))


def istr(v):
    return str(int(v))


def is_blank(v):
    return v is None or v == '' or v == '<runtime>'


def need(cond, step, what):
    if not cond:
        die('wf2 step %s: unsupported parameter value (%s); extend the renderer' % (step['id'], what))


def render_blastn(step):
    p = step['params']
    a = p['adv_opts']
    need(p['db_opts']['db_opts_selector'] == 'file', step, 'db_opts_selector')
    need(a['adv_opts_selector'] == 'advanced', step, 'adv_opts_selector')
    fmt = str(p['output']['out_format'])
    if fmt == 'ext':
        outfmt = "-outfmt '6 std sallseqid score nident positive gaps ppos qframe sframe qseq sseq qlen slen salltitles'"
    else:
        need(fmt not in ('cols',), step, 'out_format cols')
        outfmt = '-outfmt %s' % fmt
    t = ["blastn", "-query 'query.dat'", "-subject 'subject.dat'",
         "-task %s" % sh_q(p['blast_type']), "-evalue %s" % sh_q(fstr(p['evalue_cutoff'])),
         "-out 'outputs/output1'", outfmt, '-num_threads "${GALAXY_SLOTS:-8}"', a['strand'],
         '-dust yes' if a['filter_query'] else '-dust no']
    if str(a['max_hits']) and int(a['max_hits']) > 0:
        need(fmt in ('6', 'ext', 'cols', '5'), step, 'max_hits with text output')
        t.append("-max_target_seqs %s" % sh_q(istr(a['max_hits'])))
    need(is_blank(a['max_hsps']) and is_blank(a['word_size']) and not a['parse_deflines'], step,
         'max_hsps/word_size/parse_deflines')
    if not is_blank(a['identity_cutoff']) and float(a['identity_cutoff']) > 0:
        t.append("-perc_identity %s" % sh_q(fstr(a['identity_cutoff'])))
    if a['ungapped']:
        t.append('-ungapped')
    need(a['adv_optional_id_files_opts']['adv_optional_id_files_opts_selector'] == 'none', step, 'id list filter')
    if float(a['qcov_hsp_perc']) > 0:
        t.append("-qcov_hsp_perc %s" % sh_q(fstr(a['qcov_hsp_perc'])))
    need(p['blast_type'] != 'dc-megablast', step, 'window_size (dc-megablast)')
    need(is_blank(a['gapopen']) and is_blank(a['gapextend']), step, 'gapopen/gapextend')
    return {'cmd': ' '.join(t)}


def render_revseq(step):
    p = step['params']
    cmd = "revseq -sequence 'input1.dat' -outseq 'out_file1.dat' -reverse %s -complement %s -osformat2 %s -auto" % (
        p['reverse'], p['complement'], p['out_format1'])
    return {'cmd': cmd}


def render_transeq(step):
    p = step['params']
    t = ["transeq", "-sequence 'input1.dat'", "-outseq 'out_file1.dat'", "-frame %s" % p['frame'],
         "-table %s" % p['table']]
    if str(p['regions']).strip():
        t.append("-regions %s" % sh_q(p['regions']))
    t += ["-trim %s" % p['trim'], "-clean %s" % p['clean'], "-alternative %s" % p['alternative'],
          "-osformat2 %s" % sh_q(p['out_format1']), "-auto"]
    return {'cmd': ' '.join(t)}


def render_mafft(step):
    p = step['params']
    need(p['input']['mapping'] == 'implicit' and len(p['input']['batches']) == 1, step, 'input mapping')
    need(p['flavour']['type'] in ('mafft-fftns', 'mafft-fftnsi', 'mafft-nwns', 'mafft --auto'), step, 'flavour')
    need(p['datatype_selection']['datatype'] == '' and not p['anysymbol'], step, 'datatype/anysymbol')
    need(p['outputFormat'] == '' and not p['treeout'], step, 'outputFormat/treeout')
    t = ['bash inputs.sh', '&&', p['flavour']['type']]
    if p['reorder']:
        t.append('--reorder')
    t += ['--thread ${GALAXY_SLOTS:-1} --threadit 0', "input.fa > 'outputs/outputAlignment'"]
    # configfile inputs.sh (implicit mapping, one batch): `cat $batch.inputs >> input.fa`
    return {'cmd': ' '.join(t), 'inputs_sh': 'cat input.dat >> input.fa'}


def render_iqtree(step):
    p = step['params']
    g, tp = p['general_options'], p['tree_parameters']
    mp, bp, mo = p['modelling_parameters'], p['bootstrap_parameters'], p['miscellaneous_options']
    am = mp['automatic_model']
    t = ['iqtree', '--prefix PREF']
    t.append('-T 1' if g['short_alignments'] else '-T ${GALAXY_SLOTS:-10}')
    t += ['--redo', "-s 'alignment.dat'"]
    need(is_blank(g['o']), step, '-o')
    t.append('--seqtype %s' % g['seqtype'])
    need(is_blank(g['t']), step, '-t (consensus/RF/ancestral/cf/symtest block)')
    need(p['time_tree']['date_source']['select_source'] == 'none', step, 'time tree')
    need(is_blank(g['epsilon']) and is_blank(g['seed']), step, 'epsilon/seed')
    if g['keep_ident']:
        t.append('--keep-ident')
    if g['safe']:
        t.append('--safe')
    lm = p['likelihood_mapping']
    need(is_blank(lm['lmap']) and is_blank(lm['lmclust']) and not lm['quartetlh'], step, 'likelihood mapping')
    cm = am['cond_model']
    need(cm['opt_custommodel'] == 'true', step, 'opt_custommodel')
    t.append("-m %s" % sh_q('' if cm['m'] is None else cm['m']))
    need(am['merge_strategy']['merge'] == 'none', step, 'merge')
    for k, flag in (('mset', '--mset'), ('msub', '--msub'), ('mfreq', '--mfreq'), ('mrate', '--mrate'),
                    ('cmin', '--cmin'), ('cmax', '--cmax'), ('merit', '--merit')):
        if not is_blank(am[k]):
            t.append('%s %s' % (flag, sh_q(am[k])))
    need(not am['mtree'] and is_blank(am['madd']) and is_blank(am['mdef']) and not am['modelomatic'], step, 'mtree/madd/mdef/modelomatic')
    need(not mp['specifying_substitution']['mix_opt'], step, 'mix_opt')
    rh = mp['rate_heterogeneity']
    need(is_blank(rh['alpha_min']) and not rh['gamma_median'] and is_blank(rh['i']) and not rh['opt_gamma_inv']
         and not rh['rate'], step, 'rate heterogeneity')
    need(mp['partition_model']['model_selection']['model'] == 'none', step, 'partition model')
    sf = mp['site_specific_frequency']
    need(is_blank(sf['tree_freq']) and is_blank(sf['site_freq']) and not sf['freq_max'], step, 'site frequency')
    ts = tp['tree_search']
    for k, flag, conv in (('ninit', '--ninit', istr), ('ntop', '--ntop', istr), ('nbest', '--nbest', istr),
                          ('nstop', '--nstop', istr), ('n', '-n', istr), ('radius', '--radius', istr),
                          ('perturb', '--perturb', fstr)):
        if not is_blank(ts[k]):
            t.append('%s %s' % (flag, sh_q(conv(ts[k]))))
    need(not any(ts[k] for k in ('allnni', 'tree_fix', 'fast', 'polytomy', 'treels', 'show_lh', 'terrace'))
         and is_blank(ts['g']), step, 'tree search switches / -g')
    sb = tp['single_branch']
    if not is_blank(sb['alrt']):
        t.append('--alrt %s' % sh_q(istr(sb['alrt'])))
    need(not sb['abayes'] and is_blank(sb['lbp']), step, 'abayes/lbp')
    tt = tp['tree_topology']
    need(is_blank(tt['trees']) and is_blank(tt['test']) and not tt['test_weight'] and not tt['test_au'], step, 'tree topology tests')
    cc = tp['constructing_consensus']
    if not is_blank(cc['sup_min']):
        t.append('--sup-min %s' % sh_q(fstr(cc['sup_min'])))
    gr = tp['generating_random']
    need(all(is_blank(gr[k]) for k in ('r', 'rand', 'branch_min', 'branch_mean', 'branch_max')), step, 'random trees')
    ub = bp['ultrafast_bootstrap']
    for k, flag, conv in (('ufboot', '--ufboot', istr), ('ufjack', '--ufjack', istr),
                          ('jack_prop', '--jack-prop', fstr), ('sampling', '--sampling', str)):
        if not is_blank(ub[k]):
            t.append('%s %s' % (flag, sh_q(conv(ub[k]))))
    need(not ub['boot_trees'] and not ub['wbtl'], step, 'boot_trees/wbtl')
    for k, flag, conv in (('nmax', '--nmax', istr), ('nstep', '--nstep', istr), ('bcor', '--bcor', fstr),
                          ('beps', '--beps', fstr)):
        if not is_blank(ub[k]):
            t.append('%s %s' % (flag, sh_q(conv(ub[k]))))
    need(not ub['bnni'], step, 'bnni')
    nb = bp['nonparametric_bootstrap']
    need(all(is_blank(nb[k]) for k in ('boot', 'jack', 'jack_prop', 'bcon', 'bonly')) and not nb['tbe'], step, 'nonparametric bootstrap')
    need(is_blank(mo['fconst']) and is_blank(mo['blmin']) and is_blank(mo['blmax']), step, 'misc options')
    return {'cmd': ' '.join(t)}


def galaxy_args_json(params, input_paths, drop=()):
    """Approximation of Galaxy's <inputs data_style="paths"> JSON (Digestor args_json):
    connected data params -> staged path, `__current_case__` keys and stale tool-state keys dropped.
    fill_ctd.py only reads keys that are CTD parameters, so extra keys are inert."""
    def walk(v, path):
        if isinstance(v, dict):
            return {k: walk(x, path + [k]) for k, x in v.items() if not k.startswith('__') and k not in drop}
        if isinstance(v, list):
            return [walk(x, path + [i]) for i, x in enumerate(v)]
        if v == '<connected>':
            return input_paths['|'.join(path)]
        return v
    return walk(params, [])


def render_digestor(step, elemid):
    p = step['params']
    need(p['OPTIONAL_OUTPUTS'] is None, step, 'OPTIONAL_OUTPUTS')
    need(p['out_type'] == 'fasta', step, 'out_type')
    # adv_opts_cond is a stale block from an older wrapper version (spec/bio-tools/openms_digestor.md);
    # Galaxy drops tool-state keys that are not tool inputs.
    args = galaxy_args_json(p, {'in': 'in.dat'}, drop=('adv_opts_cond',))
    eid = re.sub(r'[^\w\-_]', '_', elemid)
    fa = 'in/%s.fa' % eid          # gxy2omsext('fasta') == 'fa'
    cmd = ("mkdir in && cp 'in.dat' %s && mkdir out && set -o pipefail && Digestor -write_ctd ./ && "
           "python3 'fill_ctd.py' 'Digestor.ctd' 'args_json' 'hardcoded_json' && "
           "Digestor -ini Digestor.ctd -in %s -out 'out/output.%s' && mv 'out/output.%s' 'outputs/out'") % (
        sh_q(fa), sh_q(fa), p['out_type'], p['out_type'])
    return {'cmd': cmd, 'args_json': json.dumps(args),
            'hardcoded_json': '{"log": "log.txt", "threads": "${GALAXY_SLOTS:-1}", "no_progress": true}'}


def render_iedb(step):
    p = step['params']
    pr, sq = p['prediction'], p['sequence']
    need(pr['tool'] in ('mhcii', 'mhci'), step, 'prediction tool')
    need(pr['alleles']['allelesrc'] == 'entry', step, 'allelesrc')
    need(sq['seqsrc'] == 'fasta', step, 'seqsrc')
    lengths = ','.join(pr['lengths']) if isinstance(pr['lengths'], list) else str(pr['lengths'])
    # configfile entered_alleles (#slurp; one line per whitespace-separated allele, ',<lengths>' appended
    # unless the allele already carries lengths)
    alleles = ''
    for word in str(pr['alleles']['allele_text']).strip().split():
        alleles += (word if word.find(',') > 0 else word + ',' + lengths) + '\n'
    cmd = "python 'iedb_api.py' --prediction=%s --method=%s -A 'entered_alleles' -l %s -i 'seq_fasta.dat' -o 'outputs/output'" % (
        pr['tool'], pr['method'], sh_q(lengths))
    return {'cmd': cmd, 'entered_alleles': alleles}


RENDER = {
    'ncbi_blastn_wrapper': render_blastn,
    'EMBOSS: revseq82': render_revseq,
    'EMBOSS: transeq101': render_transeq,
    'rbc_mafft': render_mafft,
    'iqtree': render_iqtree,
    'iedb_api': render_iedb,
}


# ---------------------------------------------------------------------------------------------
# Static module / config sources
# ---------------------------------------------------------------------------------------------
HEADER = '// GENERATED by nextflow/generate.py -- do not edit; edit the generator and regenerate.\n'

GALAXY_NF = HEADER + r'''//
// Channel helpers that reproduce Galaxy's dataset / collection semantics.
//
// Representation (every channel emits AT MOST ONE item per Galaxy dataset or collection, so a
// failed producer -- errorStrategy 'ignore' -- simply never emits and downstream steps do not run,
// like Galaxy's paused jobs):
//   dataset    : [ident, path]                  ident = Galaxy HDA name (only Digestor's temp
//                                                file name depends on it; never in output bytes)
//   collection : [[ident, path], ...]           ONE item; Galaxy element order (element_index)
//   mapped job : one task per element; key carries idx (Galaxy element_index), n (collection
//                size) and ident; outputs are regrouped with groupKey(n) and sorted by idx, so
//                arrival order never matters and an incomplete collection is never emitted.

// ---- input arguments: each helper returns a channel of [entries: [...]] (maps are not spread
// ---- by `combine`, lists are)
def dsArg(String name, ch) {
    return ch.map { ident, p -> [entries: [[kind: 'in', name: name, ident: ident, path: p]], lists: []] }
}

def listArgColl(String name, ch) {
    return ch.map { els -> [entries: els.collect { e -> [kind: 'list', name: name, ident: e[0], path: e[1]] }, lists: [name]] }
}

def listArgDs(String name, List chs) {
    def wrapped = chs.collect { c -> c.map { ident, p -> [entries: [[kind: 'list', name: name, ident: ident, path: p]]] } }
    def acc = wrapped.drop(1).inject(wrapped[0]) { a, c -> a.combine(c) }
    return acc.map { x -> [entries: ((x instanceof List) ? x : [x]).collectMany { m -> m.entries }, lists: [name]] }
}

// map-over input: one item per element, carrying Galaxy's element index and the collection size
def mapArg(String name, ch) {
    return ch.flatMap { els ->
        def bases = elementBaseNames(els.collect { e -> e[0] })
        els.withIndex().collect { e, i ->
            [entries: [[kind: 'in', name: name, ident: e[0], path: e[1]]], lists: [],
             el: [idx: i, n: els.size(), ident: e[0], base: bases[i]]]
        }
    }
}

def mergeArgs(List chs) {
    def acc = chs.drop(1).inject(chs[0]) { a, c -> a.combine(c) }
    return acc.map { x ->
        def ms = (x instanceof List) ? x : [x]
        def el = ms.find { m -> m.el != null }
        [entries: ms.collectMany { m -> m.entries }, lists: ms.collectMany { m -> m.lists }, el: (el != null ? el.el : null)]
    }
}

// job tuple for the generic PGT process: [key, inspec, files, io]; io.lists declares every list
// input (so an empty collection still gets an empty manifest), io.outs the outputs
def pgtJob(Map key0, List outspec, args) {
    return args.map { a ->
        def key = a.el != null ? key0 + a.el : key0
        [key, a.entries.collect { e -> [e.kind, e.name, e.ident] }, a.entries.collect { e -> e.path }, [lists: a.lists, outs: outspec]]
    }
}

// job tuple for bio-tool processes: [key, path1, ..., pathN, opts]
def bioJob(Map key, args, Map opts) {
    return args.map { a -> [key] + a.entries.collect { e -> e.path } + [opts] }
}

// ---- outputs (processes emit [key, outputs_dir]; outputs_dir/<galaxy output name>)
def dsOut(ch, String name, String ident) {
    return ch.map { _k, d -> [ident, d.resolve(name)] }
}

def collOut(ch, String name) {
    return ch.map { _k, d -> readManifest(d.resolve(name)) }
}

def readManifest(d) {
    def lines = d.resolve('manifest.tsv').text.split('\n').findAll { l -> l != '' }
    return lines.collect { l ->
        def i = l.indexOf('\t')
        [l.substring(0, i), d.resolve(l.substring(i + 1))]
    }
}

// per-element output stream of a mapped step: [idx, ident, path, n, base]
def mappedEls(ch, String name) {
    return ch.map { k, d -> [k.idx, k.ident, d.resolve(name), k.n, k.base] }
}

// regroup a mapped step's elements into one collection item, in Galaxy element order; an empty
// input collection maps to an empty output collection (no jobs)
def gatherMapped(els, String gkey, inColl) {
    def full = els
        .map { idx, ident, p, n, _base -> [groupKey(gkey, n), idx, ident, p] }
        .groupTuple()
        .map { _k, idxs, ids, ps ->
            [idxs, ids, ps].transpose().sort { a, b -> a[0] <=> b[0] }.collect { t -> [t[1], t[2]] }
        }
    def empty = inColl.filter { xs -> xs.isEmpty() }.map { _xs -> [] }
    return full.mix(empty)
}

// ---- element file names for publishing: the identifier when it is a safe, case-insensitively
// ---- unique file name, else element_<index>
def elementBaseNames(List idents) {
    def seen = [:]
    idents.each { s -> def l = s.toLowerCase(); seen[l] = (seen[l] ?: 0) + 1 }
    return idents.withIndex().collect { s, i ->
        (s ==~ /[A-Za-z0-9][A-Za-z0-9._+-]*/ && seen[s.toLowerCase()] == 1) ? s : String.format('element_%05d', i)
    }
}

// ---- publish records (consumed by the `output { galaxy { ... } }` block in main.nf)
def pubDs(ch, Map info, String rel) {
    return ch.map { _ident, p -> info + [kind: 'dataset', identifier: null, element_index: null, rel: rel, file: p] }
}

def pubColl(ch, Map info, String dir, String ext) {
    return ch.flatMap { els ->
        def bases = elementBaseNames(els.collect { e -> e[0] })
        els.withIndex().collect { e, i ->
            info + [kind: 'collection_element', identifier: e[0], element_index: i,
                    rel: "${dir}/${bases[i]}.${ext}", file: e[1]]
        }
    }
}

def pubMappedEls(els, Map info, String dir, String ext) {
    return els.map { idx, ident, p, _n, base ->
        info + [kind: 'collection_element', identifier: ident, element_index: idx, rel: "${dir}/${base}.${ext}", file: p]
    }
}

// manifest.tsv (identifier<TAB>file name, Galaxy order) next to the published elements; only for
// complete collections
def pubManifest(collCh, Map info, String dir, String ext, String fname) {
    return collCh
        .map { els ->
            def bases = elementBaseNames(els.collect { e -> e[0] })
            els.withIndex().collect { e, i -> "${e[0]}\t${bases[i]}.${ext}\n" }.join('')
        }
        .collectFile(name: fname, newLine: false)
        .map { f -> info + [kind: 'collection_manifest', identifier: null, element_index: null, rel: "${dir}/manifest.tsv", file: f] }
}

// ---- runtime parameters (D5)
def thresholdFromTable(p) {
    def t = p.text
    if (t.endsWith('\n')) {
        t = t.substring(0, t.length() - 1)
    }
    if (t.contains('\n') || t.contains('\t') || t.trim().isEmpty()) {
        error "wf1 step 10 output is not a single value: ${p}"
    }
    return t
}

def jsonEsc(String s) {
    def q = groovy.json.JsonOutput.toJson(s)
    return q.substring(1, q.length() - 1)
}

def fillParams(ch, String templatePath, String placeholder, String fname) {
    def tpl = file(templatePath, checkIfExists: true).text
    return ch.map { v -> tpl.replace(placeholder, jsonEsc(v.toString())) }.collectFile(name: fname, newLine: false)
}

// ---- wf1 input list collection (Galaxy step 0)
def wf1InputCollection(params) {
    def els = []
    if (params.samplesheet) {
        def ss = file(params.samplesheet, checkIfExists: true)
        def rows = ss.text.split('\n').collect { l -> l.endsWith('\r') ? l.substring(0, l.length() - 1) : l }.findAll { l -> l != '' }
        if (rows.isEmpty() || rows[0] != 'identifier,path') {
            error "samplesheet ${ss}: first line must be 'identifier,path'"
        }
        rows.drop(1).each { l ->
            def i = l.indexOf(',')
            if (i <= 0) {
                error "samplesheet ${ss}: bad line '${l}'"
            }
            def p = l.substring(i + 1)
            def f = p.startsWith('/') ? file(p, checkIfExists: true) : file(ss.parent.resolve(p).toString(), checkIfExists: true)
            els << [l.substring(0, i), f]
        }
    } else {
        if (!params.fastq_dir) {
            error 'give --samplesheet or --fastq_dir (and --renaming_table)'
        }
        def pat = params.fastq_dir.toString()
        if (!(pat.contains('*') || pat.contains('?') || pat.contains('{'))) {
            pat = pat.replaceAll('/+$', '') + '/' + params.fastq_glob
        }
        def fs = file(pat)
        fs = (fs instanceof List) ? fs : [fs]
        fs = fs.findAll { f -> f.exists() }
        if (fs.isEmpty()) {
            error "no FASTQ files match ${pat}"
        }
        els = fs.collect { f -> [f.name, f] }
        if (params.sample_order == 'name') {
            els = els.sort { a, b -> a[0] <=> b[0] }
        } else if (params.sample_order == 'renaming_table') {
            def order = file(params.renaming_table, checkIfExists: true).text.split('\n')
                .findAll { l -> l != '' && !l.startsWith('#') }.collect { l -> l.split('\t', 2)[0] }
            def pos = [:]
            order.eachWithIndex { id, i -> if (!pos.containsKey(id)) { pos[id] = i } }
            def missing = els.findAll { e -> !pos.containsKey(e[0]) }.collect { e -> e[0] }
            if (missing) {
                error "sample_order=renaming_table: not in column 1 of the renaming table: ${missing}"
            }
            els = els.sort { a, b -> pos[a[0]] <=> pos[b[0]] }
        } else {
            error "unknown --sample_order ${params.sample_order} (name | renaming_table)"
        }
    }
    def ids = els.collect { e -> e[0] }
    if (ids.unique(false).size() != ids.size()) {
        error 'duplicate element identifiers in the wf1 input collection'
    }
    return els
}
'''

PGT_NF = HEADER + r'''//
// Generic Galaxy text-tool step: one task = one Galaxy job, run by the Rust CLI `pgt`
// (rust/src/main.rs). Inputs are staged as f00001, f00002, ... in `inspec` order; list inputs
// get a manifest `identifier<TAB>file` in Galaxy element order.

def shq(s) {
    return "'" + s.toString().replace("'", "'\\''") + "'"
}

process PGT {
    tag "${key.wf}:${key.step} ${key.tool}${key.ident != null ? ' [' + key.ident + ']' : ''}"
    label 'pgt'

    input:
    tuple val(key), val(inspec), path(infiles, stageAs: 'f?????'), val(io), path(params_json, stageAs: 'params.json')

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    def files = (infiles instanceof List) ? infiles : [infiles]
    def args = []
    def manifests = [:]
    io.lists.each { name ->
        manifests[name] = []
        args << '--in-list ' + shq("${name}=list_${manifests.size()}.tsv")
    }
    inspec.eachWithIndex { s, i ->
        if (s[0] == 'in') {
            args << '--in ' + shq("${s[1]}=${files[i]}")
        } else {
            manifests[s[1]] << "${s[2]}\t${files[i]}"
        }
    }
    def mtext = ''
    manifests.eachWithIndex { e, j ->
        mtext += "cat > list_${j + 1}.tsv <<'__PGT_MANIFEST__'\n" + e.value.collect { l -> l + '\n' }.join('') + "__PGT_MANIFEST__\n"
    }
    def checks = []
    io.outs.each { o ->
        if (o[1] == 'dataset') {
            args << '--out ' + shq("${o[0]}=outputs/${o[0]}")
            checks << "test -f ${shq('outputs/' + o[0])}"
        } else {
            args << '--out-coll ' + shq("${o[0]}=outputs/${o[0]}")
            checks << "test -f ${shq('outputs/' + o[0] + '/manifest.tsv')}"
        }
    }
    """
    mkdir -p outputs
    ${mtext}
    pgt run --tool ${shq(key.tool)} --params params.json ${args.join(' ')}
    ${checks.join('\n')}
    """
}
'''

BLASTN_NF = HEADER + r'''//
// NCBI BLAST+ blastn, Galaxy wrapper ncbi_blastn_wrapper 2.16.0+galaxy0 (devteam/ncbi_blast_plus
// fc35ffc8c548). `opts.cmd` is the wrapper's command rendered from the step's tool state by
// nextflow/generate.py (spec/bio-tools/ncbi_blastn_wrapper.md: parameter sets A and B).

process BLASTN {
    tag "${key.wf}:${key.step} ${key.label}"
    label 'biocontainer'
    label 'blastn'
    container '@BLAST@'

    input:
    tuple val(key), path(query, stageAs: 'query.dat'), path(subject, stageAs: 'subject.dat'), val(opts)

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    """
    export GALAXY_SLOTS=${task.ext.galaxy_slots ?: task.cpus}
    mkdir -p outputs
    ${opts.cmd}
    """
}
'''

EMBOSS_NF = HEADER + r'''//
// EMBOSS 5.0.0 revseq / transeq, Galaxy wrappers devteam/emboss_5 ce385837c160 (`EMBOSS: revseq82`,
// `EMBOSS: transeq101` 5.0.0). Galaxy passes `dataset_N.dat` paths; the same `.dat` names are
// used here. `opts.cmd` is rendered from the tool state by nextflow/generate.py.

process EMBOSS_REVSEQ {
    tag "${key.wf}:${key.step} ${key.label}"
    label 'biocontainer'
    label 'emboss'
    container '@EMBOSS@'

    input:
    tuple val(key), path(input1, stageAs: 'input1.dat'), val(opts)

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    """
    mkdir -p outputs
    ${opts.cmd}
    mv out_file1.dat outputs/out_file1
    """
}

process EMBOSS_TRANSEQ {
    tag "${key.wf}:${key.step} ${key.label}"
    label 'biocontainer'
    label 'emboss'
    container '@EMBOSS@'

    input:
    tuple val(key), path(input1, stageAs: 'input1.dat'), val(opts)

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    """
    mkdir -p outputs
    ${opts.cmd}
    mv out_file1.dat outputs/out_file1
    """
}
'''

MAFFT_NF = HEADER + r'''//
// MAFFT 7.526, Galaxy wrapper rbc_mafft 7.526+galaxy1 (rnateam/mafft 1233363389c1):
// configfile inputs.sh concatenates the input into input.fa, then mafft-fftns (FFT-NS-2).

process MAFFT {
    tag "${key.wf}:${key.step} ${key.label}"
    label 'biocontainer'
    label 'mafft'
    container '@MAFFT@'

    input:
    tuple val(key), path(input, stageAs: 'input.dat'), val(opts)

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    """
    export GALAXY_SLOTS=${task.ext.galaxy_slots ?: task.cpus}
    mkdir -p outputs
    cat > inputs.sh <<'__INPUTS_SH__'
${opts.inputs_sh}
__INPUTS_SH__
    ${opts.cmd}
    """
}
'''

IQTREE_NF = HEADER + r'''//
// IQ-TREE 2.4.0, Galaxy wrapper iqtree 2.4.0+galaxy1 (iuc/iqtree 18a61a9c1601). No --seed in the
// workflow (decision D2: compared by model/topology, not bytes). Galaxy collects outputs with
// from_work_dir globs (first match); a missing file becomes an empty dataset.

process IQTREE {
    tag "${key.wf}:${key.step} ${key.label}"
    label 'biocontainer'
    label 'iqtree'
    container '@IQTREE@'

    input:
    tuple val(key), path(alignment, stageAs: 'alignment.dat'), val(opts)

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    """
    export GALAXY_SLOTS=${task.ext.galaxy_slots ?: task.cpus}
    mkdir -p outputs
    ${opts.cmd}
    collect() {  # <galaxy output name> <from_work_dir glob>: first match, else an empty dataset
        local f
        f=\$(ls -1 \$2 2>/dev/null | head -n 1 || true)
        if [ -n "\$f" ]; then cp "\$f" "outputs/\$1"; else : > "outputs/\$1"; echo "IQTREE: no \$2 for output \$1" >&2; fi
    }
    collect bionj '*.bionj'
    collect treefile '*.treefile'
    collect mldist '*.mldist'
    collect splits '*.splits.nex'
    collect iqtree '*.iqtree'
    """
}
'''

OPENMS_NF = HEADER + r'''//
// OpenMS 3.1 Digestor, Galaxy wrapper Digestor 3.1+galaxy0 (galaxyp/openms_digestor 74db964d4818).
// Same sequence as the Galaxy command: write the CTD, fill it with the wrapper's fill_ctd.py from
// the args JSON (rendered from the tool state by generate.py) and the hard-coded JSON, run.

process OPENMS_DIGESTOR {
    tag "${key.wf}:${key.step} ${key.label}"
    label 'biocontainer'
    label 'openms'
    container '@OPENMS@'

    input:
    tuple val(key), path(input, stageAs: 'in.dat'), val(opts), path(fill_ctd, stageAs: 'fill_ctd.py')

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    """
    export GALAXY_SLOTS=${task.ext.galaxy_slots ?: task.cpus}
    export HOME="\$PWD/home"; mkdir -p "\$HOME"
    mkdir -p outputs
    cat > args_json <<'__ARGS_JSON__'
${opts.args_json}
__ARGS_JSON__
    cat > hardcoded_json <<'__HC_JSON__'
${opts.hardcoded_json}
__HC_JSON__
    ${opts.cmd}
    """
}
'''

IEDB_NF = HEADER + r'''//
// IEDB MHC binding prediction. Decision D4: runs the upstream iedb_api 2.15.3+galaxy1 script
// (https endpoint; nextflow/bin/iedb_api-2.15.3+galaxy1/, provenance in nextflow/bin/PROVENANCE.json)
// instead of the pinned 2.15.2 (http -> 308 -> 0-byte output). Needs network access to
// tools-cluster-interface.iedb.org. Command and configfile rendered from the tool state.

process IEDB_API {
    tag "${key.wf}:${key.step} ${key.label}"
    label 'biocontainer'
    label 'iedb'
    container '@PYTHON37@'

    input:
    tuple val(key), path(seq_fasta, stageAs: 'seq_fasta.dat'), val(opts), path(script, stageAs: 'iedb_api.py')

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    """
    mkdir -p outputs
    printf '%s' ${shq(opts.entered_alleles)} > entered_alleles
    ${opts.cmd}
    """
}

def shq(s) {
    return "'" + s.toString().replace("'", "'\\''") + "'"
}
'''

EPITOPE_NF = HEADER + r'''//
// D7: selects the IEDB prediction rows to carry forward, in place of the workflow's
// `filter_tabular` regex "Consensus" (wf2 steps 189/389), which matches nothing against IEDB's
// current recommended-method output. Guarantees that column 10 of its output is the percentile
// rank, which the untouched Filter1 `c10<=1` of the next step relies on, or fails the step.
// See nextflow/bin/iedb_select_prediction_rows.py and docs/decisions.md D7.
// Disabled by params.faithful_iedb, which restores the published (now empty-result) filter.

process IEDB_SELECT_ROWS {
    tag "${key.wf}:${key.step} ${key.label}"
    // the pgt runtime image is a slim Debian with no interpreter; reuse the python image already
    // pinned by digest for the IEDB step itself
    label 'biocontainer'
    container '@PYTHON37@'

    input:
    tuple val(key), path(input, stageAs: 'input.dat'), val(opts), path(script, stageAs: 'iedb_select_prediction_rows.py')

    output:
    tuple val(key), path('outputs', type: 'dir'), emit: res

    script:
    """
    mkdir -p outputs
    python3 iedb_select_prediction_rows.py --in input.dat --out outputs/${opts.out_name}
    """
}
'''

HELPERS_NF = HEADER + r'''//
// D5: derive wf2 step 11's read-name prefix regex (PacBio movie name) from the reads.
// See nextflow/bin/detect_read_name_prefix.sh for the exact rule.

process DETECT_READ_NAME_PREFIX {
    tag "wf2 input 0"
    label 'pgt'

    input:
    tuple val(ident), path(collapsed, stageAs: 'collapsed.tabular'), path(script, stageAs: 'detect_read_name_prefix.sh')

    output:
    path 'read_name_prefix_regex.txt', emit: regex

    script:
    """
    bash detect_read_name_prefix.sh collapsed.tabular read_name_prefix_regex.txt
    """
}
'''


def is_epitope_select(dag, wf, st):
    """A filter_tabular step whose only input comes from an iedb_api step, i.e. the workflow's
    "Consensus MHC-II binding only". Identified structurally so a renumbered .ga still matches."""
    if st['tool'] != 'filter_tabular':
        return False
    steps = {x['id']: x for x in dag['workflows'][wf]['steps']}
    srcs = [src['step'] for i in st.get('inputs', []) for src in i['sources']]
    return len(srcs) == 1 and steps[srcs[0]]['tool'] == 'iedb_api'


def module_sources():
    rep = {'@BLAST@': IMAGES['blast'], '@EMBOSS@': IMAGES['emboss'], '@MAFFT@': IMAGES['mafft'],
           '@IQTREE@': IMAGES['iqtree'], '@OPENMS@': IMAGES['openms'], '@PYTHON37@': IMAGES['python37']}
    out = {}
    for name, src in (('galaxy.nf', GALAXY_NF), ('pgt.nf', PGT_NF), ('blastn.nf', BLASTN_NF),
                      ('emboss.nf', EMBOSS_NF), ('mafft.nf', MAFFT_NF), ('iqtree.nf', IQTREE_NF),
                      ('openms.nf', OPENMS_NF), ('iedb.nf', IEDB_NF), ('helpers.nf', HELPERS_NF),
                      ('epitope.nf', EPITOPE_NF)):
        for k, v in rep.items():
            src = src.replace(k, v)
        out[name] = src
    return out


# ---------------------------------------------------------------------------------------------
# Main generation
# ---------------------------------------------------------------------------------------------
class Gen:
    def __init__(self, dag):
        self.dag = dag
        self.pgt_tools = set(pgt_supported())
        self.lines = []
        self.includes = []
        self.pubs = []           # groovy expressions yielding publish-record channels
        self.outputs_index = []  # static description of published outputs
        self.params_files = {}   # relpath -> text
        self.chan = {}           # (wf, step, output) -> (groovy var, kind 'dataset'|'collection', ident)
        self.wf_outputs = {}
        self.ref_fastas = {}     # wf2 input step -> (param name, label, default rel path)

    # --- helpers
    def emit(self, s=''):
        self.lines.append(s)

    @staticmethod
    def var(wf, sid, out):
        return 'w%ss%03d_%s' % (wf[-1], sid, re.sub(r'\W', '_', out))

    @staticmethod
    def alias(wf, sid):
        return 'W%s_S%03d' % (wf[-1], sid)

    def stepdir(self, wf, st):
        width = 2 if wf == 'wf1' else 3
        return '%s/step%0*d_%s' % (wf, width, st['id'], safe_name(st['label'] or st['name']))

    def hda_name(self, st, out):
        for pja in st.get('post_job_actions') or []:
            if pja['action_type'] == 'RenameDatasetAction' and pja['output_name'] == out:
                return pja['action_arguments']['newname']
        if st['type'] in ('data_input', 'data_collection_input'):
            return st['label']
        return '%s_%s' % (st['id'], out)

    def load_ga_outputs(self, wf):
        w = self.dag['workflows'][wf]
        ga = json.load(open(os.path.join(PROJ, w['file']), encoding='utf-8'))
        res = {}
        for k, s in ga['steps'].items():
            for wo in s.get('workflow_outputs') or []:
                res.setdefault(int(k), []).append(wo['output_name'])
        # consistency with dag.json
        for st in w['steps']:
            if len(st['workflow_outputs']) != len(res.get(st['id'], [])):
                die('%s step %s: workflow_outputs differ between .ga and dag.json' % (wf, st['id']))
        self.wf_outputs[wf] = res

    @staticmethod
    def topo(steps):
        by_id = {s['id']: s for s in steps}
        deps = {s['id']: {src['step'] for i in s.get('inputs', []) for src in i['sources']} for s in steps}
        done, order = set(), []
        while len(order) < len(steps):
            ready = [sid for sid in sorted(by_id) if sid not in done and deps[sid] <= done]
            if not ready:
                die('cycle in DAG')
            for sid in ready:
                done.add(sid)
                order.append(by_id[sid])
        return order

    # --- inputs
    def gen_inputs(self):
        e = self.emit
        e('    // ===== workflow inputs ======================================================')
        e('    run_wf1 = !(params.collapsed_collection || params.reads_per_sample)')
        e('    if (!run_wf1 && !(params.collapsed_collection && params.reads_per_sample)) {')
        e("        error '--collapsed_collection and --reads_per_sample must be given together'")
        e('    }')
        e('    if (!run_wf1 && params.read_count_threshold == null) {')
        e("        error 'wf1 is skipped (--collapsed_collection/--reads_per_sample): give --read_count_threshold'")
        e('    }')
        w1 = {s['id']: s for s in self.dag['workflows']['wf1']['steps']}
        s0, s1 = w1[0], w1[1]
        assert s0['type'] == 'data_collection_input' and s1['type'] == 'data_input'
        v0, v1 = self.var('wf1', 0, 'output'), self.var('wf1', 1, 'output')
        e('    // wf1 step 0 %s (list collection; order = samplesheet rows or --sample_order)' % gq(s0['label']))
        e('    %s = run_wf1 ? channel.of(wf1InputCollection(params)) : channel.empty()' % v0)
        e('    // wf1 step 1 %s' % gq(s1['label']))
        e('    if (run_wf1 && !params.renaming_table) {')
        e("        error 'give --renaming_table (wf1 input 1: c1 = FASTQ identifier, c2 = sample name)'")
        e('    }')
        e('    %s = run_wf1 ? channel.of(file(params.renaming_table, checkIfExists: true)).map { f -> [f.name, f] } : channel.empty()' % v1)
        self.chan[('wf1', 0, 'output')] = (v0, 'collection', None)
        self.chan[('wf1', 1, 'output')] = (v1, 'dataset', None)

    def gen_wf2_inputs(self):
        e = self.emit
        e('')
        e('    // ===== wf2 inputs (D5: linked to wf1) =========================================')
        manifest_path = os.path.join(PROJ, 'tests/reference/wf2/inputs/input_manifest.json')
        ref_names = {}
        if os.path.exists(manifest_path):
            for i in json.load(open(manifest_path, encoding='utf-8'))['inputs']:
                ref_names[i['step_index']] = os.path.basename(i['path'])
        for st in self.dag['workflows']['wf2']['steps']:
            if st['type'] != 'data_input':
                continue
            sid, label = st['id'], st['label']
            v = self.var('wf2', sid, 'output')
            if sid in WF2_FROM_WF1:
                src_step, src_out = WF2_FROM_WF1[sid]
                sv = self.chan[('wf1', src_step, src_out)][0]
                pname = {0: 'collapsed_collection', 1: 'reads_per_sample'}[sid]
                e('    // wf2 step %d %s <- wf1 step %d %s (or --%s)' % (sid, gq(label), src_step, src_out, pname))
                e('    %s = run_wf1 ? %s.map { _ident, p -> [%s, p] } : channel.of(file(params.%s, checkIfExists: true)).map { f -> [%s, f] }'
                  % (v, sv, gq(label), pname, gq(label)))
            else:
                fname = ref_names.get(sid, label + '.fasta')
                fpath = os.path.join(PROJ, 'galaxy/reference_fastas', fname)
                if not os.path.exists(fpath):
                    die('wf2 input %d %s: no reference FASTA %s' % (sid, label, fpath))
                self.ref_fastas[sid] = (label, label, '../galaxy/reference_fastas/' + fname)
                e('    // wf2 step %d %s <- --%s' % (sid, gq(label), label))
                e('    %s = channel.of(file(params.%s, checkIfExists: true)).map { f -> [%s, f] }' % (v, label, gq(label)))
            self.chan[('wf2', sid, 'output')] = (v, 'dataset', label)

    # --- runtime params (D5)
    def gen_runtime(self):
        e = self.emit
        thr_step, thr_out = WF1_THRESHOLD_STEP
        tv = self.chan[('wf1', thr_step, thr_out)][0]
        e('')
        e('    // ===== D5: dataset-specific wf2 parameters ======================================')
        e('    // wf2 step 9 Filter1 cond = c2>=<threshold>: --read_count_threshold, else the exact text of')
        e('    // wf1 step 10 (mean + 2 SD of the H2O controls)')
        e('    read_count_threshold = params.read_count_threshold != null ? channel.value(params.read_count_threshold.toString())'
          ' : %s.map { _ident, p -> thresholdFromTable(p) }' % tv)
        e('    // wf2 step 11 first replace regex: --read_name_prefix (used verbatim as the regex), else the')
        e('    // regex-escaped PacBio movie name(s) detected from column 2 of wf2 input 0')
        e("    DETECT_READ_NAME_PREFIX((params.read_name_prefix ? channel.empty() : %s)"
          ".combine(channel.value(file(\"${projectDir}/bin/detect_read_name_prefix.sh\", checkIfExists: true))))"
          % self.chan[('wf2', 0, 'output')][0])
        e('    read_name_prefix_regex = params.read_name_prefix ? channel.value(params.read_name_prefix.toString())'
          ' : DETECT_READ_NAME_PREFIX.out.regex.map { f -> f.text }')
        self.includes.append("include { DETECT_READ_NAME_PREFIX } from './modules/helpers.nf'")

    def params_channel(self, wf, st):
        rel = 'params/%s_step%03d.json' % (wf, st['id'])
        p = json.loads(json.dumps(st['params']))
        rt = RUNTIME_PARAMS.get((wf, st['id']))
        if rt:
            for path, pinned, tpl in rt:
                cur = get_path(p, path)
                if cur != pinned:
                    die('%s step %s: %s is %r, expected the pinned %r' % (wf, st['id'], path, cur, pinned))
                set_path(p, path, tpl)
        self.params_files[rel] = json.dumps(p, indent=1, ensure_ascii=False) + '\n'
        if not rt:
            return 'channel.value(file("${projectDir}/%s", checkIfExists: true))' % rel
        (path, pinned, tpl), = rt
        ph = re.search(r'@@\w+@@', tpl).group(0)
        src = {'@@READ_COUNT_THRESHOLD@@': 'read_count_threshold',
               '@@READ_NAME_PREFIX_REGEX@@': 'read_name_prefix_regex'}[ph]
        return 'fillParams(%s, "${projectDir}/%s", %s, %s)' % (src, rel, gq(ph), gq('%s_step%03d.params.json' % (wf, st['id'])))

    # --- steps
    def arg_exprs(self, wf, st):
        """Groovy expressions for each input, in dag.json command order."""
        mapped = set((st.get('map_over') or {}).get('inputs') or [])
        args, mapped_coll = [], None
        for inp in st['inputs']:
            name = inp['input']
            srcs = [self.chan[(wf, s['step'], s['output_name'])] for s in inp['sources']]
            is_list = inp['param_kind'] == 'data_collection' or 'multiple=true' in inp['param_kind']
            if name in mapped:
                assert len(srcs) == 1 and srcs[0][1] == 'collection'
                args.append('mapArg(%s, %s)' % (gq(name), srcs[0][0]))
                mapped_coll = srcs[0][0]
            elif is_list:
                if len(srcs) == 1 and srcs[0][1] == 'collection':
                    args.append('listArgColl(%s, %s)' % (gq(name), srcs[0][0]))
                else:
                    assert all(s[1] == 'dataset' for s in srcs), (wf, st['id'], name)
                    args.append('listArgDs(%s, [%s])' % (gq(name), ', '.join(s[0] for s in srcs)))
            else:
                assert len(srcs) == 1 and srcs[0][1] == 'dataset', (wf, st['id'], name)
                args.append('dsArg(%s, %s)' % (gq(name), srcs[0][0]))
        if mapped:
            # the mapped input first, so its element key is kept by mergeArgs (order is irrelevant
            # to pgt: every argument is named)
            args.sort(key=lambda a: not a.startswith('mapArg('))
        return args, mapped_coll

    def gen_step(self, wf, st):
        e = self.emit
        sid = st['id']
        tool = st['tool']
        alias = self.alias(wf, sid)
        e('')
        e('    // ---- %s step %d %s  [%s %s]' % (wf, sid, gq(st['label'] or st['name']), st['tool_id'], st['tool_version']))
        key = '[wf: %s, step: %d, tool: %s, label: %s]' % (gq(wf), sid, gq(tool), gq(st['label'] or st['name']))
        if is_epitope_select(self.dag, wf, st):
            # D7: two implementations of this one step; params.faithful_iedb picks at run time.
            (out,) = st['outputs']
            self.includes.append("include { IEDB_SELECT_ROWS as %s } from './modules/epitope.nf'" % (alias + '_SEL'))
            self.includes.append("include { PGT as %s } from './modules/pgt.nf'" % alias)
            args, _ = self.arg_exprs(wf, st)
            outspec = "[[%s, %s]]" % (gq(out['name']), gq(out['kind']))
            (src,) = st['inputs'][0]['sources']
            inchan = self.chan[(wf, src['step'], src['output_name'])][0]
            v = self.var(wf, sid, out['name'])
            # declared before the branch: a variable first assigned inside an if-block is not
            # visible to the sub-workflow's emit: list
            e('    %s = null' % v)
            e('    if (params.faithful_iedb) {')
            e('        %s(pgtJob(%s, %s, mergeArgs([' % (alias, key, outspec))
            for a in args:
                e('            %s,' % a)
            e('        ])).combine(%s))' % self.params_channel(wf, st))
            e('        %s = dsOut(%s.out.res, %s, %s)' % (v, alias, gq(out['name']), gq(self.hda_name(st, out['name']))))
            e('    } else {')
            e('        %s(bioJob(%s, mergeArgs([dsArg(%s, %s)]), [out_name: %s])'
              % (alias + '_SEL', key, gq('input'), inchan, gq(out['name'])))
            e('            .combine(channel.value(file("${projectDir}/bin/iedb_select_prediction_rows.py", checkIfExists: true))))')
            e('        %s = dsOut(%s.out.res, %s, %s)' % (v, alias + '_SEL', gq(out['name']), gq(self.hda_name(st, out['name']))))
            e('    }')
            self.chan[(wf, sid, out['name'])] = (v, 'dataset', self.hda_name(st, out['name']))
            self.params_files['params/%s_step%03d.json' % (wf, sid)] = json.dumps(st['params'], indent=1, ensure_ascii=False) + '\n'
        elif tool in self.pgt_tools:
            self.includes.append("include { PGT as %s } from './modules/pgt.nf'" % alias)
            args, mapped_coll = self.arg_exprs(wf, st)
            outspec = '[%s]' % ', '.join('[%s, %s]' % (gq(o['name']), gq(o['kind'] if not o.get('implicit_map_over_output') else 'dataset'))
                                       for o in st['outputs'])
            e('    %s(pgtJob(%s, %s, mergeArgs([' % (alias, key, outspec))
            for a in args:
                e('        %s,' % a)
            e('    ])).combine(%s))' % self.params_channel(wf, st))
            for o in st['outputs']:
                v = self.var(wf, sid, o['name'])
                if o.get('implicit_map_over_output'):
                    e('    %s_els = mappedEls(%s.out.res, %s)' % (v, alias, gq(o['name'])))
                    e('    %s = gatherMapped(%s_els, %s, %s)' % (v, v, gq('%s:%d:%s' % (wf, sid, o['name'])), mapped_coll))
                    self.chan[(wf, sid, o['name'])] = (v, 'collection', None)
                elif o['kind'] == 'collection':
                    e('    %s = collOut(%s.out.res, %s)' % (v, alias, gq(o['name'])))
                    self.chan[(wf, sid, o['name'])] = (v, 'collection', None)
                else:
                    e('    %s = dsOut(%s.out.res, %s, %s)' % (v, alias, gq(o['name']), gq(self.hda_name(st, o['name']))))
                    self.chan[(wf, sid, o['name'])] = (v, 'dataset', self.hda_name(st, o['name']))
        elif tool in BIO:
            proc, module, order, _ = BIO[tool]
            assert not st.get('map_over'), (wf, sid)
            self.includes.append("include { %s as %s } from './modules/%s.nf'" % (proc, alias, module))
            byname = {i['input']: i for i in st['inputs']}
            if set(byname) != set(order):
                die('%s step %d: inputs %s, module expects %s' % (wf, sid, sorted(byname), order))
            srcs = []
            for name in order:
                (src,) = byname[name]['sources']
                srcs.append(self.chan[(wf, src['step'], src['output_name'])])
            if tool == 'Digestor':
                opts = render_digestor(st, srcs[0][2] or 'input')
            else:
                opts = RENDER[tool](st)
            # tool state and the rendered command, for review (not read at run time)
            self.params_files['params/%s_step%03d.json' % (wf, sid)] = json.dumps(st['params'], indent=1, ensure_ascii=False) + '\n'
            self.params_files['params/%s_step%03d.rendered.json' % (wf, sid)] = json.dumps(opts, indent=1, ensure_ascii=False) + '\n'
            args = ', '.join('dsArg(%s, %s)' % (gq(n), s[0]) for n, s in zip(order, srcs))
            opts_g = '[%s]' % ', '.join('%s: %s' % (k, gq(v)) for k, v in opts.items())
            job = 'bioJob(%s, mergeArgs([%s]), %s)' % (key, args, opts_g)
            if tool == 'Digestor':
                job += '.combine(channel.value(file("${projectDir}/bin/openms_digestor-3.1+galaxy0/fill_ctd.py", checkIfExists: true)))'
            if tool == 'iedb_api':
                job += '.combine(channel.value(file("${projectDir}/bin/iedb_api-2.15.3+galaxy1/iedb_api.py", checkIfExists: true)))'
            e('    %s(%s)' % (alias, job))
            for o in st['outputs']:
                v = self.var(wf, sid, o['name'])
                e('    %s = dsOut(%s.out.res, %s, %s)' % (v, alias, gq(o['name']), gq(self.hda_name(st, o['name']))))
                self.chan[(wf, sid, o['name'])] = (v, 'dataset', self.hda_name(st, o['name']))
        else:
            die('%s step %d: tool %r is neither a pgt tool nor a bio-tool family' % (wf, sid, tool))
        self.gen_publish(wf, st)

    def gen_publish(self, wf, st):
        wo = set(self.wf_outputs[wf].get(st['id'], []))
        d = self.stepdir(wf, st)
        for o in st['outputs']:
            name, ext = o['name'], o['ext'].split()[0]
            v = self.var(wf, st['id'], name)
            info = '[wf: %s, step: %d, label: %s, output: %s, workflow_output: %s]' % (
                gq(wf), st['id'], gq(st['label'] or ''), gq(name), 'true' if name in wo else 'false')
            cond = '' if name in wo else '.filter { _r -> params.publish_all }'
            if o.get('implicit_map_over_output'):
                kind = 'collection (map-over)'
                self.pubs.append('pubMappedEls(%s_els, %s, %s, %s)%s' % (v, info, gq(d + '/' + name), gq(ext), cond))
                self.pubs.append('pubManifest(%s, %s, %s, %s, %s)%s' % (v, info, gq(d + '/' + name), gq(ext),
                                                                    gq('%s_step%03d_%s.manifest.tsv' % (wf, st['id'], name)), cond))
            elif o['kind'] == 'collection':
                kind = 'collection'
                self.pubs.append('pubColl(%s, %s, %s, %s)%s' % (v, info, gq(d + '/' + name), gq(ext), cond))
                self.pubs.append('pubManifest(%s, %s, %s, %s, %s)%s' % (v, info, gq(d + '/' + name), gq(ext),
                                                                    gq('%s_step%03d_%s.manifest.tsv' % (wf, st['id'], name)), cond))
            else:
                kind = 'dataset'
                self.pubs.append('pubDs(%s, %s, %s)%s' % (v, info, gq('%s/%s.%s' % (d, name, ext)), cond))
            self.outputs_index.append({
                'wf': wf, 'step': st['id'], 'label': st['label'], 'tool': st['tool'], 'output': name,
                'kind': kind, 'ext': ext, 'workflow_output': name in wo,
                'path': ('%s/%s.%s' % (d, name, ext)) if kind == 'dataset' else (d + '/' + name + '/'),
            })

    def step_block(self, wf, st):
        """Generate one Galaxy step into its own buffer: (lines, publish expressions)."""
        saved_lines, saved_pubs = self.lines, self.pubs
        self.lines, self.pubs = [], []
        self.gen_step(wf, st)
        block = {'wf': wf, 'step': st['id'], 'lines': self.lines, 'pubs': self.pubs}
        self.lines, self.pubs = saved_lines, saved_pubs
        return block

    def generate(self):
        for wf in ('wf1', 'wf2'):
            self.load_ga_outputs(wf)
        self.entry_pre, self.entry_mid = [], []
        self.lines = self.entry_pre
        self.gen_inputs()
        n_steps = {'wf1': 0, 'wf2': 0}
        self.blocks = {'wf1': [], 'wf2': []}
        for st in self.topo(self.dag['workflows']['wf1']['steps']):
            n_steps['wf1'] += 1
            if st['type'] == 'tool':
                self.blocks['wf1'].append(self.step_block('wf1', st))
        self.lines = self.entry_mid
        self.gen_wf2_inputs()
        self.gen_runtime()
        for st in self.topo(self.dag['workflows']['wf2']['steps']):
            n_steps['wf2'] += 1
            if st['type'] == 'tool':
                self.blocks['wf2'].append(self.step_block('wf2', st))
        for wf in ('wf1', 'wf2'):
            if n_steps[wf] != self.dag['workflows'][wf]['n_steps']:
                die('%s: %d steps generated, dag.json has %d' % (wf, n_steps[wf], self.dag['workflows'][wf]['n_steps']))
        return n_steps

    # The entry workflow cannot hold ~400 steps (JVM 64 KB method limit), so consecutive steps (in
    # topological order) are grouped into named sub-workflows; channels crossing a group boundary
    # become take:/emit: entries (computed from the variable names used in each group).
    CHUNK = 30
    VAR_RE = re.compile(r'\b(w[12]s\d{3}_[A-Za-z0-9_]+|read_count_threshold|read_name_prefix_regex)\b')
    DEF_RE = re.compile(r'^    (w[12]s\d{3}_[A-Za-z0-9_]+) = ')

    def chunks(self):
        groups = []
        for wf in ('wf1', 'wf2'):
            bl = self.blocks[wf]
            n = max(1, -(-len(bl) // self.CHUNK))
            size = -(-len(bl) // n)
            for i in range(n):
                part = bl[i * size:(i + 1) * size]
                if part:
                    groups.append({'name': '%s_PART%02d' % (wf.upper(), i + 1), 'wf': wf, 'blocks': part})
        for g in groups:
            lines = [l for b in g['blocks'] for l in b['lines']]
            pubs = [p for b in g['blocks'] for p in b['pubs']]
            text = '\n'.join(lines + pubs)
            g['defs'] = [m.group(1) for l in lines for m in [self.DEF_RE.match(l)] if m]
            used = []
            for v in self.VAR_RE.findall(text):
                if v not in g['defs'] and v not in used:
                    used.append(v)
            g['takes'] = used
            g['lines'], g['pubs'] = lines, pubs
        entry_uses = set(self.VAR_RE.findall('\n'.join(self.entry_mid)))
        for i, g in enumerate(groups):
            later = set(v for h in groups[i + 1:] for v in h['takes'])
            if g['wf'] == 'wf1':
                later |= entry_uses
            g['emits'] = [v for v in g['defs'] if v in later]
        return groups

    def main_nf(self):
        groups = self.chunks()
        out = [HEADER,
               '// Galaxy workflows (pinned): %s ; %s' % (self.dag['workflows']['wf1']['file'], self.dag['workflows']['wf2']['file']),
               '// Spec: %s (sha256 %s)' % (os.path.relpath(DAG_PATH, PROJ), sha256(DAG_PATH)[:16]),
               '// One block per Galaxy tool step, in topological order, grouped into sub-workflows of <= %d steps' % self.CHUNK,
               '// (JVM method-size limit). Inputs, linking and channel conventions: docs/nextflow-design.md.',
               '']
        out += sorted(set(self.includes), key=lambda s: (('PGT as' not in s), s))
        out.append("include { dsArg; listArgColl; listArgDs; mapArg; mergeArgs; pgtJob; bioJob; dsOut; collOut; "
                   "mappedEls; gatherMapped; pubDs; pubColl; pubMappedEls; pubManifest; thresholdFromTable; "
                   "fillParams; wf1InputCollection } from './modules/galaxy.nf'")
        out += ['', 'workflow {', '    main:']
        out += self.entry_pre
        def call(g):
            r = ['', '    // %s: %s steps %d-%d' % (g['name'], g['wf'], g['blocks'][0]['step'], g['blocks'][-1]['step']),
                 '    %s(%s)' % (g['name'], ', '.join(g['takes']))]
            r += ['    %s = %s.out.%s' % (v, g['name'], v) for v in g['emits']]
            return r
        for g in groups:
            if g['wf'] == 'wf1':
                out += call(g)
        out += self.entry_mid
        for g in groups:
            if g['wf'] == 'wf2':
                out += call(g)
        out += ['', '    // ===== publishing (every .ga workflow output; --publish_all adds the rest) ====',
                '    published = channel.empty().mix(']
        out += ['        %s.out.published%s' % (g['name'], ',' if i < len(groups) - 1 else '') for i, g in enumerate(groups)]
        out += ['    )', '', '    publish:', '    galaxy = published', '}', '',
                'output {',
                '    galaxy {',
                '        path { r -> r.file >> r.rel }',
                "        index {",
                "            path 'index.json'",
                "        }",
                '    }',
                '}']
        for g in groups:
            out += ['', '// ' + '=' * 96,
                    'workflow %s {' % g['name']]
            if g['takes']:
                out += ['    take:'] + ['    %s' % v for v in g['takes']] + ['']
            out += ['    main:']
            out += g['lines']
            out += ['', '    published = channel.empty()']
            for i in range(0, len(g['pubs']), 40):
                chunk = g['pubs'][i:i + 40]
                out.append('    published = published.mix(')
                out += ['        %s%s' % (p, ',' if j < len(chunk) - 1 else '') for j, p in enumerate(chunk)]
                out.append('    )')
            out += ['', '    emit:'] + ['    %s = %s' % (v, v) for v in g['emits']] + ['    published = published', '}']
        out.append('')
        return '\n'.join(out)

    def config(self):
        refs = '\n'.join('    %-30s = "${projectDir}/%s"' % (label, rel) for _, (label, _, rel) in sorted(self.ref_fastas.items()))
        return HEADER + CONFIG_TEMPLATE.replace('@REF_FASTAS@', refs)


CONFIG_TEMPLATE = r'''// Galaxy -> Nextflow port of the P. falciparum multi-antigen CCS amplicon workflows (wf1 + wf2).
// See docs/nextflow-design.md.

params {
    // ---- wf1 inputs
    samplesheet          = null      // CSV `identifier,path` (header required); row order = Galaxy list order
    fastq_dir            = null      // directory (with fastq_glob) or a glob; identifiers = file names
    fastq_glob           = '*.{fastq,fq,fastqsanger}'
    sample_order         = 'name'    // without samplesheet: 'name' (byte order of file names) | 'renaming_table'
    renaming_table       = null      // wf1 input 1: c1 = FASTQ identifier, c2 = new sample name

    // ---- wf2 reference inputs 2-8 (default: the FASTAs of the published workflow)
@REF_FASTAS@

    // ---- wf1 -> wf2 link (D5)
    read_count_threshold = null      // wf2 step 9 `c2>=<value>`; default = text of wf1 step 10 output
    read_name_prefix     = null      // wf2 step 11 first regex; default = detected PacBio movie name(s)
    collapsed_collection = null      // run wf2 only: file for wf2 input 0 (needs the next two)
    reads_per_sample     = null      // run wf2 only: file for wf2 input 1

    // ---- outputs / execution
    outdir               = 'results'
    publish_all          = false     // also publish outputs that the .ga does not mark as workflow outputs
    // D7: false = select the IEDB prediction rows by table layout, so the epitope tables are
    // populated against today's IEDB. true = the published regex "Consensus", which matches
    // nothing against the current response format and yields empty tables, as Galaxy now does.
    faithful_iedb        = false
    fail_fast            = false     // false = Galaxy semantics: a failed job only stops its dependants
    pgt_container        = 'pgt:0.1'
    // GALAXY_SLOTS seen by the wrappers on usegalaxy.eu (spec/bio-tools/README.md)
    galaxy_slots_blastn  = 10
    galaxy_slots_mafft   = 8
    galaxy_slots_iqtree  = 10
    galaxy_slots_openms  = 4
}

outputDir = params.outdir
workflow.output.mode = 'copy'

docker {
    enabled    = true
    runOptions = '-u $(id -u):$(id -g)'
}

process {
    errorStrategy = { params.fail_fast ? 'terminate' : 'ignore' }
    cpus   = 1
    memory = '1 GB'

    withLabel: 'pgt' {
        container = params.pgt_container
        memory    = '2 GB'
    }
    // All BioContainers images are linux/amd64-only (emulated on Apple Silicon).
    withLabel: 'biocontainer' {
        containerOptions = '--platform linux/amd64'
    }
    withLabel: 'blastn' {
        ext.galaxy_slots = params.galaxy_slots_blastn   // -subject mode ignores threads
    }
    withLabel: 'mafft' {
        cpus = 2
        ext.galaxy_slots = params.galaxy_slots_mafft    // FFT-NS-2 --threadit 0: thread-independent
    }
    withLabel: 'iqtree' {
        cpus   = 4
        memory = '2 GB'
        ext.galaxy_slots = params.galaxy_slots_iqtree   // -T; IQ-TREE output depends on it (D2)
    }
    withLabel: 'openms' {
        memory = '2 GB'
        ext.galaxy_slots = params.galaxy_slots_openms   // fill_ctd.py forces -threads 1 anyway
    }
}

profiles {
    // 19-sample ENA PRJEB46950 lib12 subset; samplesheet = list order of the usegalaxy.eu reference run
    test {
        params.samplesheet    = "${projectDir}/test/lib12_subset.samplesheet.csv"
        params.renaming_table = "${projectDir}/../tests/inputs/lib12_subset/renaming_table.tsv"
        params.outdir         = 'results_test'
    }
    // wf2 alone on the exact wf2 inputs of the reference run, with the published threshold
    test_wf2 {
        params.collapsed_collection = "${projectDir}/../tests/reference/wf2/inputs/step05_collapsed_collection_wf1__output.tabular"
        params.reads_per_sample     = "${projectDir}/../tests/reference/wf2/inputs/step06_Reads_per_sample_prefilter__out_file1.tabular"
        params.read_count_threshold = 113
        params.outdir               = 'results_test_wf2'
    }
    // no containers (needs pgt and the tools on PATH) -- for structure checks only
    nodocker {
        docker.enabled = false
    }
}

manifest {
    name            = 'pfal-ccs-pipeline'
    description     = 'Galaxy wf1 + wf2 (P. falciparum multi-antigen long-read amplicon genotyping) as one Nextflow pipeline'
    mainScript      = 'main.nf'
    nextflowVersion = '>=25.10.0'
}
'''


REF_RUN = os.path.join(PROJ, 'tests/reference/wf2/run1')


def ref_locate(step, out):
    """Reference output file of wf2 step/output (same rule as tests/golden/golden.py)."""
    if not os.path.isdir(REF_RUN):
        return None
    prefix = 'step%03d_' % step
    pat = re.compile(r'__%s(\.[A-Za-z0-9]+)?$' % re.escape(out))
    for f in sorted(os.listdir(REF_RUN)):
        if f.startswith(prefix) and not f.endswith('__element_identifiers.txt') and pat.search(f):
            return os.path.join(REF_RUN, f)
    return None


def smoke_nf(gen):
    """nextflow/smoke_biotools.nf: run each bio-tool step on its usegalaxy.eu reference inputs and
    byte-compare every output with the reference output (IQ-TREE: run only, D2; IEDB: excluded
    unless selected, needs network and the reference tables are 0 bytes, D4)."""
    dag = gen.dag
    inc, body, rows = [], [], []
    default = []
    for st in dag['workflows']['wf2']['steps']:
        if st.get('tool') not in BIO:
            continue
        proc, module, order, _ = BIO[st['tool']]
        sid = st['id']
        byname = {i['input']: i for i in st['inputs']}
        refs_in = []
        for name in order:
            (src,) = byname[name]['sources']
            refs_in.append(ref_locate(src['step'], src['output_name']))
        if any(r is None for r in refs_in):
            continue
        alias = 'S%03d' % sid
        inc.append("include { %s as %s } from './modules/%s.nf'" % (proc, alias, module))
        if st['tool'] == 'Digestor':
            src_st = {x['id']: x for x in dag['workflows']['wf2']['steps']}[byname['in']['sources'][0]['step']]
            opts = render_digestor(st, gen.hda_name(src_st, byname['in']['sources'][0]['output_name']))
        else:
            opts = RENDER[st['tool']](st)
        key = '[wf: %s, step: %d, tool: %s, label: %s]' % (gq('wf2'), sid, gq(st['tool']), gq(st['label'] or st['name']))
        opts_g = '[%s]' % ', '.join('%s: %s' % (k, gq(v)) for k, v in opts.items())
        files = ', '.join('file("${projectDir}/%s", checkIfExists: true)' % os.path.relpath(r, HERE) for r in refs_in)
        extra = ''
        if st['tool'] == 'Digestor':
            extra = ', file("${projectDir}/bin/openms_digestor-3.1+galaxy0/fill_ctd.py", checkIfExists: true)'
        if st['tool'] == 'iedb_api':
            extra = ', file("${projectDir}/bin/iedb_api-2.15.3+galaxy1/iedb_api.py", checkIfExists: true)'
        body.append('    %s(sel.contains(%d) ? channel.of([%s, %s, %s%s]) : channel.empty())' % (alias, sid, key, files, opts_g, extra))
        outs = []
        for o in st['outputs']:
            r = ref_locate(sid, o['name'])
            outs.append('[%s, %s]' % (gq(o['name']), ('file("${projectDir}/%s")' % os.path.relpath(r, HERE)) if r else 'null'))
        rows.append('    results = results.mix(%s.out.res.flatMap { k, d -> [%s].collect { o -> [k, o[0], d.resolve(o[0]), o[1]] } })' % (alias, ', '.join(outs)))
        if st['tool'] not in ('iedb_api', 'iqtree'):
            default.append(sid)
    lines = [HEADER, '// Smoke test of the bio-tool processes on the reference inputs of wf2 run1.',
             '// usage: nextflow run nextflow/smoke_biotools.nf [--steps 67,290] [--outdir smoke]',
             '// Default steps: all except IQ-TREE (not byte-reproducible, D2) and IEDB (network, D4).',
             '// Prints one line per output: MATCH / DIFF / NOREF (reference step failed or has no output).', '']
    lines += inc
    lines += ['', 'params.steps = null', "params.outdir = 'smoke'", '',
              'workflow {', '    main:',
              '    sel = params.steps ? params.steps.toString().tokenize(",").collect { x -> x.trim().toInteger() } : [%s]' % ', '.join(map(str, default))]
    lines += body
    lines += ['    results = channel.empty()'] + rows
    lines += ['    report = results.map { k, name, got, ref ->',
              "        def status = ref == null ? 'NOREF' : (k.tool == 'iqtree' ? 'RAN' : (got.bytes == ref.bytes ? 'MATCH' : 'DIFF'))",
              '        "${status}\twf2\t${k.step}\t${k.tool}\t${name}\t${got.size()}\t${ref == null ? \'\' : ref.size()}"',
              '    }',
              '    report.view()',
              "    report_file = report.collectFile(name: 'smoke_biotools.tsv', newLine: true, sort: true)",
              '', '    publish:', '    report = report_file', '}', '',
              'output {', '    report {', "        path '.'", '    }', '}', '']
    return '\n'.join(lines)


def test_samplesheet():
    inv = os.path.join(PROJ, 'tests/reference/wf1/run1/invocation.json')
    if not os.path.exists(inv):
        return None
    ids = json.load(open(inv, encoding='utf-8'))['input_collection']['element_identifiers']
    fq = os.path.join(PROJ, 'tests/inputs/lib12_subset/fastq')
    rows = ['identifier,path']
    for i in ids:
        if not os.path.exists(os.path.join(fq, i)):
            die('test samplesheet: %s missing in %s' % (i, fq))
        rows.append('%s,../../tests/inputs/lib12_subset/fastq/%s' % (i, i))
    return '\n'.join(rows) + '\n'


def write_all(dest):
    dag = json.load(open(DAG_PATH, encoding='utf-8'))
    g = Gen(dag)
    n = g.generate()
    files = {'main.nf': g.main_nf(), 'nextflow.config': g.config()}
    for k, v in module_sources().items():
        files['modules/' + k] = v
    files.update(g.params_files)
    files['galaxy_outputs.json'] = json.dumps(g.outputs_index, indent=1) + '\n'
    files['smoke_biotools.nf'] = smoke_nf(g)
    ss = test_samplesheet()
    if ss:
        files['test/lib12_subset.samplesheet.csv'] = ss
    for rel, text in files.items():
        p = os.path.join(dest, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, 'w', encoding='utf-8', newline='\n') as fh:
            fh.write(text)
    return files, n


def main():
    ap = argparse.ArgumentParser(description=__doc__.split('\n')[0])
    ap.add_argument('--check', action='store_true')
    a = ap.parse_args()
    if a.check:
        tmp = tempfile.mkdtemp(prefix='nfgen-')
        files, _ = write_all(tmp)
        bad = [r for r in files if not os.path.exists(os.path.join(HERE, r)) or not filecmp.cmp(os.path.join(tmp, r), os.path.join(HERE, r), shallow=False)]
        stale = [os.path.relpath(os.path.join(dp, f), HERE) for dp, _, fs in os.walk(os.path.join(HERE, 'params')) for f in fs
                 if os.path.relpath(os.path.join(dp, f), HERE) not in files]
        shutil.rmtree(tmp)
        if bad or stale:
            die('generated files out of date: %s %s' % (bad[:10], stale[:10]))
        print('generated files are up to date (%d files)' % len(files))
        return
    shutil.rmtree(os.path.join(HERE, 'params'), ignore_errors=True)
    files, n = write_all(HERE)
    tools = {}
    for wf in ('wf1', 'wf2'):
        for st in json.load(open(DAG_PATH))['workflows'][wf]['steps']:
            if st['type'] == 'tool':
                tools[st['tool']] = tools.get(st['tool'], 0) + 1
    print('wrote %d files; steps wf1=%d wf2=%d; tool steps: %d pgt, %d bio' % (
        len(files), n['wf1'], n['wf2'], sum(v for k, v in tools.items() if k not in BIO), sum(v for k, v in tools.items() if k in BIO)))


if __name__ == '__main__':
    main()
