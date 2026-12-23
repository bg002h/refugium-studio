#!/usr/bin/env python3
"""Contact sheet per (kind, group): contact_sheets.py OUTDIR. Looks at thumbs on a mid-grey ground."""
import json, subprocess, sys
from pathlib import Path
LIB = Path(__file__).resolve().parent.parent
out = Path(sys.argv[1]); out.mkdir(parents=True, exist_ok=True)
idx = json.loads((LIB / "index.json").read_text())
groups = {}
for e in idx: groups.setdefault((e["kind"], e["group"]), []).append(e)
for (k, g), es in sorted(groups.items()):
    for n in range(0, len(es), 12):
        part = es[n:n+12]
        args = []
        for e in part: args += ["-label", e["name"][:38] + (" [older]" if e["older"] else ""), str(LIB / e["thumb"])]
        name = f"{k}-{g.lower().replace(' ', '-')}-{n//12}.png"
        subprocess.run(["magick", "montage", "-background", "#6a7480", "-fill", "white", "-pointsize", "13", *args,
                        "-tile", "4x", "-geometry", "320x240+8+8", str(out / name)], check=True)
        print(name)
