#!/usr/bin/env python3
"""Render each board of each canvas.json at its own canvas size with headless chromium (no window).
render_boards.py WORK OUT [project ...]   -> OUT/<project>/<board>.png and OUT/report.json"""
import json, subprocess, sys, os
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)
from concurrent.futures import ThreadPoolExecutor
WORK = Path(sys.argv[1]).resolve(); OUT = Path(sys.argv[2]).resolve(); only = sys.argv[3:]
jobs = []
for c in sorted(WORK.glob("*/project/canvas.json")):
    proj = c.parts[-3]
    if only and proj not in only: continue
    d = json.loads(c.read_text())
    for name, b in d["boards"].items():
        if (c.parent / name).exists(): jobs.append((proj, name, int(b["w"]), int(b["h"]), c.parent))
def go(j):
    proj, name, w, h, root = j
    out = OUT / proj / (name.replace(".dc.html", "") + ".png"); out.parent.mkdir(parents=True, exist_ok=True)
    prof = str(LIB_CACHE / "work" / f"prof-{proj}-{name}")
    subprocess.run(["env", "-u", "DISPLAY", "-u", "WAYLAND_DISPLAY", "/usr/bin/chromium", "--headless=new", "--disable-gpu", "--no-sandbox",
                    f"--user-data-dir={prof}", "--hide-scrollbars", f"--window-size={w},{h}", "--virtual-time-budget=10000",
                    f"--screenshot={out}", "file://" + str(root / name)], capture_output=True, timeout=180)
    return proj, name, w, h, out.exists()
with ThreadPoolExecutor(6) as ex: res = list(ex.map(go, jobs))
(OUT / "report.json").write_text(json.dumps(res))
print(len(res), "rendered;", sum(1 for r in res if not r[4]), "missing")
