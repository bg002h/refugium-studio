#!/usr/bin/env python3
"""Copy the board sources to a work tree, patched so they render: missing support.js stubbed,
ds/refugium/components added where absent, /_blob/ pictures (not on disk) replaced by the logo / shield."""
import shutil, sys
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)
SRC = Path(str(LIB_CACHE / "src")); W = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(str(LIB_CACHE / "work/src"))
REPO = Path(__file__).resolve().parent.parent.parent.parent
BLOB = {"7ec2749c4e7695be4f4a94696b0a33bb": REPO / "crates/mr-gui/ui/img/logo.png",
        "90a48f0ab8d7c4bddf411ac54f880e3b": SRC / "disk/wallpapers/shield.png"}
W.mkdir(parents=True, exist_ok=True)
shutil.copytree(SRC, W, dirs_exist_ok=True)
DS = SRC / "design-system/project/components"
for proj in W.iterdir():
    for root in (proj / "project", proj):
        if not root.is_dir(): continue
        shutil.copy(Path(__file__).parent / "dc-support.js", root / "support.js")
        d = root / "ds/refugium/components"
        d.mkdir(parents=True, exist_ok=True)
        for f in ("bundle.css", "bundle.js"):
            if not (d / f).exists(): shutil.copy(DS / f, d / f)
        for h in list(root.glob("*.html")) + list(root.glob("**/preview.html")):
            s = h.read_text(encoding="utf-8")
            for k, v in BLOB.items(): s = s.replace("/_blob/" + k, "file://" + str(v))
            h.write_text(s, encoding="utf-8")
print("ok")
