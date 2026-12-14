#!/usr/bin/env python3
"""Build spec/galaxy-core/dag.json (+ per-tool params.json) from the two .ga workflows.

Static re-implementation of Galaxy 26.1 workflow map-over inference
(lib/galaxy/workflow/modules.py::_find_collections_to_match and
lib/galaxy/model/dataset_collections/{matching,structure}.py) for the tools
used in these two workflows.  Parameter kinds (data / multiple data /
data_collection) and output kinds were read from the tool XMLs
(galaxy release_26.1 for built-ins; toolshed XMLs at the pinned changesets
for the rest, see PROVENANCE.json).

Usage:  python3 -I build_dag.py <PROJ>
Only reads PROJ/galaxy/workflows/*.ga, writes PROJ/spec/galaxy-core/.
"""
import json
import os
import re
import sys
from collections import Counter, OrderedDict, defaultdict

PROJ = sys.argv[1] if len(sys.argv) > 1 else "."
WF_DIR = os.path.join(PROJ, "galaxy", "workflows")
OUT_DIR = os.path.join(PROJ, "spec", "galaxy-core")
WORKFLOWS = OrderedDict(
    [
        ("wf1", "wf1_msp2_genotyping_renaming_cov_threshold_20250628.ga"),
        ("wf2", "Fast_complete_wf2_msp2_csp_msp1_glurp_v3_FPR0_001_20250628.ga"),
    ]
)

# ---------------------------------------------------------------------------
# Input parameter kinds.  ("data", formats) = single dataset param (maps over
# any collection); ("multiple", formats) = data param multiple="true" (consumes
# a whole 'list' -> reduction; maps over outer level of list:list);
# ("collection", accepted_types) = data_collection param.
# Keys are the connection names used in the .ga (repeat indices -> '*').
# ---------------------------------------------------------------------------
P = {
    "Filter1": {"input": ("data", ["tabular"])},
    "Grouping1": {"input1": ("data", ["tabular"])},
    "cat1": {"input1": ("data", ["data"]), "queries_*|input2": ("data", ["data"])},
    "trimmer": {"input1": ("data", ["tabular", "txt"])},
    "__EXTRACT_DATASET__": {"input": ("collection", ["list", "paired", "paired_or_unpaired", "record"])},
    "__FILTER_EMPTY_DATASETS__": {"input": ("collection", ["list", "list:paired"]), "replacement": ("data", ["data"])},
    "__RELABEL_FROM_FILE__": {"input": ("collection", None), "how|labels": ("data", ["tabular"])},
    "tp_easyjoin_tool": {"infile1": ("data", ["tabular"]), "infile2": ("data", ["tabular"])},
    "filter_tabular": {"input": ("data", ["tabular"])},
    "addValue": {"input": ("data", ["tabular"])},
    "mergeCols1": {"input1": ("data", ["tabular"])},
    "tab2fasta": {"input": ("data", ["tabular"])},
    "EMBOSS: revseq82": {"input1": ("data", ["fasta"])},
    "EMBOSS: transeq101": {"input1": ("data", ["fasta"])},
    "tp_cat": {"inputs": ("multiple", ["txt", "fastq.gz", "fasta.gz", "genbank.gz", "tabular.gz"])},
    "fasta2tab": {"input": ("data", ["fasta"])},
    "ncbi_blastn_wrapper": {"query": ("data", ["fasta"]), "db_opts|subject": ("data", ["fasta"])},
    "tp_split_on_column": {"infile": ("data", ["tabular"])},
    "tp_sorted_uniq": {"infile": ("data", ["tabular"])},
    "Add_a_column1": {"input": ("data", ["tabular"])},
    "table_compute": {"singtabop|input": ("data", ["tsv", "tabular"]), "singtabop|tables_*|input": ("data", ["tsv", "tabular"])},
    "collapse_dataset": {"input_list": ("multiple", ["data"])},
    # mafft: input.mapping == "implicit" in every step -> single (non-multiple) data param
    "rbc_mafft": {"input|batches_*|inputs": ("data", ["fasta"])},
    "iqtree": {"general_options|s": ("data", ["txt", "fasta", "phylip", "nex", "clustal", "msf"])},
    "iedb_api": {"sequence|seq_fasta": ("data", ["fasta"])},
    "Digestor": {"in": ("data", ["fasta"])},
    "collection_column_join": {"input_tabular": ("multiple", ["tabular"])},
    "bg_uniq": {"input": ("data", ["tabular", "txt"])},
    "filter_by_fasta_ids": {"input": ("data", ["fasta"])},
    "fastq_to_fasta_python": {"input_file": ("data", ["fastq", "fastq.gz", "fastq.bz2"])},
}

# Output kinds: ("dataset", fmt_rule) / ("collection", coll_type_rule, fmt_rule)
# fmt_rule: explicit ext, or "source:<input name>" (format_source), "copy:<input>"
# coll_type_rule: explicit type or "source:<input>" (type_source)
O = {
    "Filter1": {"out_file1": ("dataset", "source:input")},
    "Grouping1": {"out_file1": ("dataset", "tabular")},
    "cat1": {"out_file1": ("dataset", "source:input1")},
    "trimmer": {"out_file1": ("dataset", "source:input1")},
    "__EXTRACT_DATASET__": {"output": ("dataset", "copy:input")},
    "__FILTER_EMPTY_DATASETS__": {"output": ("collection", "source:input", "source:input")},
    "__RELABEL_FROM_FILE__": {"output": ("collection", "source:input", "source:input")},
    "tp_easyjoin_tool": {"output": ("dataset", "source:infile1")},
    "filter_tabular": {"output": ("dataset", "tabular")},
    "addValue": {"out_file1": ("dataset", "source:input")},
    "mergeCols1": {"out_file1": ("dataset", "tabular")},
    "tab2fasta": {"output": ("dataset", "fasta")},
    "EMBOSS: revseq82": {"out_file1": ("dataset", "fasta")},
    "EMBOSS: transeq101": {"out_file1": ("dataset", "fasta")},
    "tp_cat": {"out_file1": ("dataset", "source:inputs")},
    "fasta2tab": {"output": ("dataset", "tabular")},
    "ncbi_blastn_wrapper": {"output1": ("dataset", "tabular")},
    # discover_datasets pattern="__name_and_ext__" directory="tmp_out"; files are "<value>.$infile.ext"
    "tp_split_on_column": {"split_output": ("collection", "list", "source:infile")},
    "tp_sorted_uniq": {"outfile": ("dataset", "source:infile")},
    "Add_a_column1": {"out_file1": ("dataset", "source:input")},
    "table_compute": {"table": ("dataset", "tabular")},
    "collapse_dataset": {"output": ("dataset", "source:input_list")},
    "rbc_mafft": {"outputAlignment": ("dataset", "fasta")},
    "iqtree": {
        "bionj": ("dataset", "nhx"),
        "iqtree": ("dataset", "iqtree"),
        "mldist": ("dataset", "mldist"),
        "splits": ("dataset", "nex"),
        "treefile": ("dataset", "nhx"),
    },
    "iedb_api": {"output": ("dataset", "tabular")},
    "Digestor": {"out": ("dataset", "fasta")},
    "collection_column_join": {"tabular_output": ("dataset", "tabular")},
    "bg_uniq": {"outfile": ("dataset", "source:input")},
    "filter_by_fasta_ids": {"output": ("dataset", "fasta"), "discarded": ("dataset", "fasta")},
    "fastq_to_fasta_python": {"output_file": ("dataset", "fasta")},
}

# datatype subclass relations needed for implicit-conversion checks
SUBCLASS = {
    "tabular": {"tabular", "txt", "data"},
    "fasta": {"fasta", "txt", "data"},
    "fastqsanger": {"fastqsanger", "fastq", "txt", "data"},
    "txt": {"txt", "data"},
    "nhx": {"nhx", "newick", "txt", "data"},
}

BUILTIN = {
    "Filter1",
    "Grouping1",
    "cat1",
    "trimmer",
    "__EXTRACT_DATASET__",
    "__FILTER_EMPTY_DATASETS__",
    "__RELABEL_FROM_FILE__",
}


def short_id(tool_id):
    if not tool_id:
        return None
    parts = tool_id.split("/")
    return parts[-2] if len(parts) > 2 else tool_id


def strip_state(o):
    """Drop Galaxy bookkeeping keys and ConnectedValue placeholders from tool_state."""
    if isinstance(o, dict):
        out = OrderedDict()
        for k, v in o.items():
            if k in ("__page__", "__rerun_remap_job_id__"):
                continue
            if isinstance(v, dict) and v.get("__class__") in ("ConnectedValue",):
                out[k] = "<connected>"
                continue
            if isinstance(v, dict) and v.get("__class__") == "RuntimeValue":
                out[k] = "<runtime>"
                continue
            out[k] = strip_state(v)
        return out
    if isinstance(o, list):
        return [strip_state(x) for x in o]
    return o


def param_kind(tool, conn_name):
    table = P.get(tool, {})
    if conn_name in table:
        return table[conn_name]
    generic = re.sub(r"_\d+\|", "_*|", conn_name)
    if generic in table:
        return table[generic]
    raise KeyError(f"no param definition for {tool}:{conn_name}")


def conn_sort_key(name):
    """Order connections the way Galaxy builds the command: repeat index numeric."""
    m = re.match(r"^(.*?)_(\d+)\|(.*)$", name)
    if m:
        return (m.group(1), int(m.group(2)), m.group(3))
    return (name, -1, "")


def multiply(outer, inner):
    if not outer:
        return inner
    if not inner:
        return outer
    return f"{outer}:{inner}"


def build(wf_key, path):
    d = json.load(open(path))
    steps = d["steps"]
    order = sorted(steps, key=lambda k: int(k))
    out_shape = {}  # (step_id, output_name) -> {"collection_type": str|None, "ext": str}
    nodes = []
    depth = {}
    for k in order:
        s = steps[k]
        sid = int(k)
        node = OrderedDict()
        node["id"] = sid
        node["label"] = s["label"]
        node["type"] = s["type"]
        node["name"] = s["name"]
        node["annotation"] = s["annotation"] or None
        node["tool_id"] = s["tool_id"]
        node["tool"] = short_id(s["tool_id"]) if s["type"] == "tool" else s["type"]
        node["tool_version"] = s["tool_version"]
        node["builtin"] = node["tool"] in BUILTIN
        node["tool_shed_repository"] = s.get("tool_shed_repository")
        state = json.loads(s["tool_state"]) if s["tool_state"] else {}
        node["params"] = strip_state(state)
        pjas = []
        for a in (s.get("post_job_actions") or {}).values():
            pjas.append(
                OrderedDict(
                    [
                        ("action_type", a["action_type"]),
                        ("output_name", a.get("output_name")),
                        ("action_arguments", a.get("action_arguments")),
                    ]
                )
            )
        node["post_job_actions"] = pjas
        node["workflow_outputs"] = [w.get("label") for w in s.get("workflow_outputs", [])]
        node["when"] = s.get("when")

        if s["type"] in ("data_input", "data_collection_input"):
            node["inputs"] = []
            node["map_over"] = None
            node["depth"] = 0
            fmt = state.get("format")
            if s["type"] == "data_collection_input":
                ctype = state.get("collection_type")
                node["outputs"] = [
                    OrderedDict(
                        [("name", "output"), ("kind", "collection"), ("collection_type", ctype), ("ext", "fastqsanger (expected; upload-sniffed/user-set)")]
                    )
                ]
                out_shape[(sid, "output")] = {"collection_type": ctype, "ext": "fastqsanger"}
            else:
                ext = fmt[0] if fmt else None
                node["input_format_restriction"] = fmt
                # Unrestricted inputs: wf2 steps 0/1 are wf1 outputs (tabular); wf2 step 5 (csp
                # reference) feeds cat1->mafft so must be fasta; wf1 step 1 is the relabel table (tabular).
                expected = ext or ("tabular" if (wf_key == "wf1" or sid in (0, 1)) else "fasta")
                node["outputs"] = [
                    OrderedDict(
                        [
                            ("name", "output"),
                            ("kind", "dataset"),
                            ("collection_type", None),
                            ("ext", ext or f"{expected} (expected; input step has no format restriction)"),
                        ]
                    )
                ]
                out_shape[(sid, "output")] = {"collection_type": None, "ext": expected}
            depth[sid] = 0
            nodes.append(node)
            continue

        tool = node["tool"]
        conns = []
        map_inputs = OrderedDict()
        reduce_inputs = []
        warnings = []
        in_ext = {}
        in_shape = {}
        for cname in sorted(s["input_connections"], key=conn_sort_key):
            c = s["input_connections"][cname]
            clist = c if isinstance(c, list) else [c]
            kind, accepted = param_kind(tool, cname)
            srcs = []
            for x in clist:
                sh = out_shape[(x["id"], x["output_name"])]
                srcs.append(
                    OrderedDict(
                        [
                            ("step", x["id"]),
                            ("output_name", x["output_name"]),
                            ("source_collection_type", sh["collection_type"]),
                            ("source_ext", sh["ext"]),
                        ]
                    )
                )
            ctypes = [sx["source_collection_type"] for sx in srcs]
            in_ext[cname] = srcs[0]["source_ext"]
            in_shape[cname] = ctypes[0]
            mapped = None
            consumed = None
            if kind == "data":
                if len(srcs) != 1:
                    warnings.append(f"{cname}: {len(srcs)} sources on single data param")
                if ctypes[0]:
                    mapped = ctypes[0]
            elif kind == "multiple":
                if len(srcs) > 1:
                    if any(ctypes):
                        warnings.append(f"{cname}: collection among multiple sources")
                    consumed = "list of %d datasets (connection order)" % len(srcs)
                else:
                    ct = ctypes[0]
                    if ct is None:
                        consumed = "single dataset"
                    elif ct == "list":
                        consumed = "whole list (reduction)"
                        reduce_inputs.append(cname)
                    elif ct.endswith(":list"):
                        mapped = ct[: -len(":list")]
                        consumed = "inner list per mapped element"
                    else:
                        mapped = ct
                        warnings.append(f"{cname}: unusual collection type {ct} on multiple param")
            elif kind == "collection":
                ct = ctypes[0]
                if ct is None:
                    warnings.append(f"{cname}: dataset connected to data_collection param")
                elif accepted is None or ct in accepted:
                    consumed = f"whole {ct} collection"
                else:
                    # map over outer levels until the remainder is accepted
                    parts = ct.split(":")
                    for i in range(1, len(parts)):
                        rest = ":".join(parts[i:])
                        if rest in accepted:
                            mapped = ":".join(parts[:i])
                            consumed = f"sub-collection {rest}"
                            break
                    if mapped is None:
                        warnings.append(f"{cname}: cannot match {ct} to {accepted}")
            # implicit datatype conversion check
            for sx in srcs:
                ext = sx["source_ext"]
                if accepted and kind != "collection" and ext and ext in SUBCLASS:
                    if not (set(accepted) & SUBCLASS[ext]):
                        warnings.append(f"{cname}: source ext {ext} not accepted by {accepted} -> implicit conversion")
            entry = OrderedDict(
                [
                    ("input", cname),
                    ("param_kind", {"data": "data", "multiple": "data multiple=true", "collection": "data_collection"}[kind]),
                    ("accepted", accepted),
                    ("sources", srcs),
                    ("maps_over", mapped),
                    ("consumes", consumed),
                ]
            )
            conns.append(entry)
            if mapped:
                map_inputs[cname] = mapped
        types = set(map_inputs.values())
        if len(types) > 1:
            warnings.append(f"inconsistent map-over types {dict(map_inputs)}")
        map_type = next(iter(types)) if types else None
        if map_inputs:
            # Galaxy: MatchingCollections.for_collections iterates sorted(input names);
            # the first one provides the linked structure => output element identifiers/order.
            id_source = sorted(map_inputs)[0]
            node["map_over"] = OrderedDict(
                [
                    ("collection_type", map_type),
                    ("inputs", list(map_inputs)),
                    ("linked", len(map_inputs) > 1),
                    ("identifier_source_input", id_source),
                ]
            )
        else:
            node["map_over"] = None
        node["inputs"] = conns
        node["reduces"] = reduce_inputs or None
        outs = []
        for oname_entry in s["outputs"]:
            oname = oname_entry["name"]
            spec = O[tool][oname]
            if spec[0] == "dataset":
                rule = spec[1]
                if rule.startswith("source:") or rule.startswith("copy:"):
                    ext = in_ext[rule.split(":", 1)[1]]
                else:
                    ext = rule
                ctype = map_type
                kind = "collection" if ctype else "dataset"
            else:
                trule, frule = spec[1], spec[2]
                inner = in_shape[trule.split(":", 1)[1]] if trule.startswith("source:") else trule
                if trule.startswith("source:") and map_type and inner and inner.startswith(map_type + ":"):
                    inner = inner[len(map_type) + 1 :]
                ext = in_ext[frule.split(":", 1)[1]] if frule.startswith("source:") else frule
                ctype = multiply(map_type, inner)
                kind = "collection"
            for p in pjas:
                if p["action_type"] == "ChangeDatatypeAction" and p["output_name"] == oname:
                    ext = p["action_arguments"]["newtype"]
            out_shape[(sid, oname)] = {"collection_type": ctype, "ext": ext}
            o = OrderedDict(
                [
                    ("name", oname),
                    ("kind", kind),
                    ("collection_type", ctype),
                    ("ext", ext),
                    ("implicit_map_over_output", bool(map_type)),
                ]
            )
            outs.append(o)
        node["outputs"] = outs
        node["warnings"] = warnings
        srcs_ids = [sx["step"] for e in conns for sx in e["sources"]]
        depth[sid] = 1 + max(depth[x] for x in srcs_ids) if srcs_ids else 0
        node["depth"] = depth[sid]
        nodes.append(node)
    return d, nodes


def main():
    dag = OrderedDict()
    dag["generated_by"] = "spec/galaxy-core/scripts/build_dag.py"
    dag["semantics_ref"] = "spec/galaxy-core/galaxy-metadata-and-collections.md"
    dag["galaxy_reference"] = "galaxyproject/galaxy release_26.1 @ e6dede47eb7a1c3866d5fec1649af8214d7b1fe9 (see PROVENANCE.json)"
    dag["notes"] = [
        "Step ids are the .ga step keys (== 'id').",
        "inputs[].sources are listed in Galaxy command order: repeat blocks sorted by numeric index; multiple-source lists in .ga list order.",
        "maps_over = collection type iterated implicitly for that input; node.map_over.identifier_source_input = input whose collection supplies output element identifiers and order (first input name in sorted order).",
        "outputs[].ext is the Galaxy datatype (after ChangeDatatypeAction PJAs); collection outputs of tp_split_on_column get ext from the file suffix = input ext.",
    ]
    dag["workflows"] = OrderedDict()
    per_tool_params = defaultdict(list)
    for key, fname in WORKFLOWS.items():
        d, nodes = build(key, os.path.join(WF_DIR, fname))
        wf = OrderedDict()
        wf["file"] = "galaxy/workflows/" + fname
        wf["name"] = d["name"]
        wf["uuid"] = d["uuid"]
        wf["version"] = d.get("version")
        wf["n_steps"] = len(nodes)
        wf["steps"] = nodes
        dag["workflows"][key] = wf
        for n in nodes:
            if n["builtin"]:
                per_tool_params[n["tool"]].append((key, n))
    with open(os.path.join(OUT_DIR, "dag.json"), "w") as fh:
        json.dump(dag, fh, indent=1)
        fh.write("\n")

    # per-tool distinct parameter sets for built-ins
    fname_map = {
        "Filter1": "Filter1",
        "Grouping1": "Grouping1",
        "cat1": "cat1",
        "trimmer": "trimmer",
        "__EXTRACT_DATASET__": "__EXTRACT_DATASET__",
        "__FILTER_EMPTY_DATASETS__": "__FILTER_EMPTY_DATASETS__",
        "__RELABEL_FROM_FILE__": "__RELABEL_FROM_FILE__",
    }
    for tool, items in per_tool_params.items():
        groups = OrderedDict()
        for wf_key, n in items:
            params = json.loads(json.dumps(n["params"]))
            # cat1: the number of repeat elements is part of the parameter set
            sig = json.dumps(params, sort_keys=True)
            g = groups.setdefault(sig, OrderedDict([("params", params), ("steps", [])]))
            g["steps"].append(
                OrderedDict(
                    [
                        ("workflow", wf_key),
                        ("step", n["id"]),
                        ("label", n["label"]),
                        ("map_over", n["map_over"]["collection_type"] if n["map_over"] else None),
                        (
                            "inputs",
                            [
                                OrderedDict(
                                    [
                                        ("input", e["input"]),
                                        ("from", [f'{sx["step"]}.{sx["output_name"]}' for sx in e["sources"]]),
                                    ]
                                )
                                for e in n["inputs"]
                            ],
                        ),
                    ]
                )
            )
        out = OrderedDict()
        out["tool_id"] = tool
        out["pinned_versions_in_ga"] = sorted({n["tool_version"] for _, n in items})
        out["n_steps"] = len(items)
        out["n_distinct_parameter_sets"] = len(groups)
        out["parameter_sets"] = list(groups.values())
        with open(os.path.join(OUT_DIR, f"{fname_map[tool]}.params.json"), "w") as fh:
            json.dump(out, fh, indent=1)
            fh.write("\n")

    # summary stats to stdout (used to write dag-summary.md)
    for key, wf in dag["workflows"].items():
        steps = wf["steps"]
        c = Counter(n["tool"] for n in steps)
        mo = [n for n in steps if n["map_over"]]
        red = [n for n in steps if n.get("reduces")]
        print(f"== {key}: {len(steps)} steps, max depth {max(n.get('depth', 0) for n in steps)}")
        print("  tools:", dict(c.most_common()))
        print("  map-over steps:", len(mo), Counter(n["tool"] for n in mo))
        print("  reduction steps:", [(n["id"], n["tool"]) for n in red])
        for n in steps:
            if n.get("warnings"):
                print("  WARN", n["id"], n["tool"], n["warnings"])


if __name__ == "__main__":
    main()
