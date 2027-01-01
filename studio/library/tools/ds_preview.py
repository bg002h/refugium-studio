#!/usr/bin/env python3
"""Make a design-system component preview renderable: add bundle.css, React (dev copies fetched into
work/vendor), bundle.js and the fonts ahead of the preview body. Returns the new path."""
import json, re
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)
VENDOR = Path(str(LIB_CACHE / "work/vendor"))
def tokens_css(comps):
    d = json.loads((comps.parent / "tokens.json").read_text())
    vals = {t["name"]: t["value"] for t in d["color"]["tokens"]}
    css = ":root{"
    for k, v in vals.items():
        if v.startswith("{"): v = vals[v.strip("{}")]
        css += f"--{k}:{v};"
    fam = d["type"]["families"]
    css += f'--font-display:{fam["display"]};--font-sans:{fam["sans"]};--font-mono:{fam["mono"]};}}'
    return "<style>" + css.replace('"', "'") + "</style>"
def make(preview: Path) -> Path:
    preview = Path(preview).resolve()
    comps = preview.parent.parent
    s = preview.read_text(encoding="utf-8")
    head = ('<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=Cinzel:wght@500;600;700&family=IBM+Plex+Sans:wght@400;500;600&family=IBM+Plex+Mono:wght@400;500&display=swap">'
            + tokens_css(comps) + f'<link rel="stylesheet" href="{comps}/bundle.css"><script src="{VENDOR}/react.js"></script><script src="{VENDOR}/react-dom.js"></script><script src="{comps}/bundle.js"></script>')
    s = re.sub(r"(<head[^>]*>)", r"\1" + head.replace("\\", "\\\\"), s, 1)
    out = preview.with_name("_render.html"); out.write_text(s, encoding="utf-8")
    return out
def dscard(preview: Path):
    m = re.search(r'@dsCard group="([^"]*)"(?: height=(\d+))?(?: subtitle="([^"]*)")?', Path(preview).read_text(encoding="utf-8"))
    return m.groups() if m else (None, None, None)
