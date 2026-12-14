#!/usr/bin/env python3
"""Generate the Galaxy-vs-rewrite architecture comparison for the README.

Writes a light and a dark variant; the README picks between them with <picture>
and prefers-color-scheme. Self-contained SVG: styles are inlined, there is no
script and no external font, so GitHub renders it as-is.

    python3 -I docs/img/make_architecture_svg.py

Regenerate after changing any figure in the table below, and keep those figures
in step with README.md and docs/validation.md.
"""
import os

# (label, galaxy, rewrite, kind)
#   kind: "same"    -> identical on both sides
#         "changed" -> the rewrite does it differently
#         "fixed"   -> was broken or manual in Galaxy
ROWS = [
    ("Inputs",  # noqa: E501 -- short labels keep the left gutter to one line
     ("FASTQs + renaming table", "uploaded to a Galaxy history"),
     ("the same files", "--fastq_dir or a samplesheet"),
     "same"),
    ("Workflow 1",
     ("11 steps", "read counts, mean + 2 SD"),
     ("the same 11 steps", "as one sub-workflow"),
     "same"),
    ("Hand-off",
     ("manual", "read the threshold, paste the movie name"),
     ("automatic", "both detected; flags to override"),
     "fixed"),
    ("Workflow 2",
     ("403 steps, run separately", "depth 90, 35 map-over"),
     ("the same DAG, one run", "412 steps end to end"),
     "changed"),
    ("Text steps",
     ("366 Galaxy tool jobs", "Python, awk, coreutils, pandas"),
     ("one static Rust binary", "pgt, 23 tools, 94 unit tests"),
     "changed"),
    ("Bio tools",
     ("BLAST+, EMBOSS, MAFFT,", "IQ-TREE, OpenMS, IEDB"),
     ("unchanged", "same images, pinned by digest"),
     "same"),
    ("Epitopes",
     ("empty", "stale filter against today's IEDB"),
     ("64 CSP, 20 MSP2 binders", "--faithful_iedb restores the old path"),
     "fixed"),
    ("Scheduling",
     ("Galaxy server", "a queue per job"),
     ("Nextflow + Docker", "laptop, cluster or cloud"),
     "changed"),
    ("Runtime",
     ("hours", "550 ok, 5 error"),
     ("2 min 12 s", "the same 5 fail, byte-identical rest"),
     "changed"),
]

LIGHT = dict(
    bg="#ffffff", ink="#1f2328", muted="#59636e", panel="#d8dee4", rule="#eaeef2",
    same_f="#f3f6f9", same_s="#cdd7e0", chg_f="#eaf3fb", chg_s="#a6cdea",
    fix_f="#eaf6ee", fix_s="#9ed0b0", gut="#8c959f", head="#1f2328",
)
DARK = dict(
    bg="#0d1117", ink="#e6edf3", muted="#9198a1", panel="#30363d", rule="#21262d",
    same_f="#161b22", same_s="#30363d", chg_f="#11202e", chg_s="#2a4f6e",
    fix_f="#0f2a1a", fix_s="#2b5e3c", gut="#7d8590", head="#e6edf3",
)

W = 952
LBL_X, LBL_W = 32, 130
GX, COL_W, GUT = 175, 350, 45
RX = GX + COL_W + GUT
ROW_Y0, ROW_H, ROW_GAP = 126, 56, 10
PITCH = ROW_H + ROW_GAP
H = ROW_Y0 + len(ROWS) * PITCH - ROW_GAP + 46
FONT = ('-apple-system,BlinkMacSystemFont,"Segoe UI",Helvetica,Arial,sans-serif')


def esc(s):
    return (s.replace("&", "&amp;").replace("<", "&lt;").replace(">", "&gt;"))


def build(p):
    o = []
    a = o.append
    a('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 %d %d" width="%d" '
      'height="%d" role="img" aria-labelledby="t d">' % (W, H, W, H))
    a('<title id="t">The published Galaxy workflows compared with the Nextflow '
      'and Rust rewrite</title>')
    a('<desc id="d">Two columns, row by row. Left: the published setup, two Galaxy '
      'workflows run separately on usegalaxy.eu with a manual hand-off between them, '
      '366 text and table steps as Galaxy tool jobs, and an empty epitope branch. '
      'Right: the rewrite, one Nextflow DAG of 412 steps in Docker, the hand-off '
      'automatic, every text and table step reimplemented in one Rust binary, the '
      'external bioinformatics tools unchanged and pinned by digest, and the epitope '
      'branch producing results. Inputs, bio tools and outputs are the same on both '
      'sides; 19 samples take hours on Galaxy and 2 minutes 12 seconds here.</desc>')
    a('<style>'
      'text{font-family:%s;}'
      '.h{font-size:15px;font-weight:600;fill:%s}'
      '.hs{font-size:11.5px;fill:%s}'
      '.rl{font-size:10.5px;font-weight:600;fill:%s;letter-spacing:.04em;'
      'text-transform:uppercase}'
      '.a{font-size:13px;font-weight:600;fill:%s}'
      '.b{font-size:11px;fill:%s}'
      '.g{font-size:12px;font-weight:600;fill:%s}'
      '</style>' % (FONT, p["head"], p["muted"], p["muted"], p["ink"],
                    p["muted"], p["gut"]))
    a('<rect width="%d" height="%d" fill="%s"/>' % (W, H, p["bg"]))

    # column headers, over their own columns
    a('<text class="h" x="%d" y="40">Published: Galaxy</text>' % GX)
    a('<text class="hs" x="%d" y="58">usegalaxy.eu, two workflows run one after '
      'the other</text>' % GX)
    a('<text class="h" x="%d" y="40">Rewrite: Nextflow + Rust</text>' % RX)
    a('<text class="hs" x="%d" y="58">one pipeline, Docker, any Nextflow '
      'executor</text>' % RX)
    a('<line x1="%d" y1="74" x2="%d" y2="74" stroke="%s" stroke-width="1"/>'
      % (LBL_X, W - LBL_X, p["panel"]))

    # legend
    lx = GX
    for fill, stroke, lab in ((p["same_f"], p["same_s"], "same on both sides"),
                              (p["chg_f"], p["chg_s"], "done differently"),
                              (p["fix_f"], p["fix_s"], "manual or broken before")):
        a('<rect x="%.1f" y="92" width="11" height="11" rx="3" fill="%s" '
          'stroke="%s"/>' % (lx, fill, stroke))
        a('<text class="b" x="%.1f" y="101.5">%s</text>' % (lx + 17, lab))
        lx += 17 + len(lab) * 5.6 + 28

    for i, (label, left, right, kind) in enumerate(ROWS):
        y = ROW_Y0 + i * PITCH
        fill, stroke = {
            "same": (p["same_f"], p["same_s"]),
            "changed": (p["chg_f"], p["chg_s"]),
            "fixed": (p["fix_f"], p["fix_s"]),
        }[kind]

        # row label in its own gutter, vertically centred on the pair of boxes
        a('<text class="rl" x="%d" y="%.1f">%s</text>'
          % (LBL_X, y + ROW_H / 2 + 4, esc(label.upper())))

        for x, (a1, b1) in ((GX, left), (RX, right)):
            a('<rect x="%d" y="%d" width="%d" height="%d" rx="7" fill="%s" '
              'stroke="%s" stroke-width="1"/>' % (x, y, COL_W, ROW_H, fill, stroke))
            a('<text class="a" x="%d" y="%d">%s</text>' % (x + 14, y + 23, esc(a1)))
            a('<text class="b" x="%d" y="%d">%s</text>' % (x + 14, y + 41, esc(b1)))

        cx = GX + COL_W + GUT / 2
        mark = "=" if kind == "same" else "→"
        a('<text class="g" x="%.1f" y="%.1f" text-anchor="middle">%s</text>'
          % (cx, y + ROW_H / 2 + 4, mark))

    a('<line x1="%d" y1="%d" x2="%d" y2="%d" stroke="%s" stroke-width="1"/>'
      % (LBL_X, H - 34, W - LBL_X, H - 34, p["panel"]))
    a('<text class="b" x="%d" y="%d">Outputs are byte-identical: 654 of 654 '
      'per-step comparisons, and 678 of 678 end-to-end files outside IQ-TREE and '
      'IEDB.</text>' % (LBL_X, H - 14))
    a('</svg>')
    return "\n".join(o) + "\n"


here = os.path.dirname(os.path.abspath(__file__))
for name, pal in (("architecture-light.svg", LIGHT), ("architecture-dark.svg", DARK)):
    path = os.path.join(here, name)
    with open(path, "w") as fh:
        fh.write(build(pal))
    print("wrote %s (%d bytes)" % (name, os.path.getsize(path)))
