#!/usr/bin/env python3
"""Check studio/library/index.json against the files. Exit 0 = clean.
Needs: resvg (env RESVG), magick."""
import json, os, re, subprocess, sys, hashlib, tempfile
import xml.etree.ElementTree as ET
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)

LIB = Path(__file__).resolve().parent.parent
RESVG = os.environ.get("RESVG", "resvg")
errs = []
def err(m): errs.append(m)

idx = json.loads((LIB / "index.json").read_text())
KEYS = {"id", "name", "kind", "group", "source", "file", "thumb", "recolor", "older"}
ids, seen_files, hashes = set(), set(), {}
BAD = [r"var\(", r"currentColor", r"<foreignObject", r"<text\b", r"font-family", r"<style\b", r"<image\b", r"\bclass="]
tmp = Path(tempfile.mkdtemp(prefix="libchk", dir=os.environ.get("TMPDIR_LIB", str(LIB_CACHE))))

def render(f):
    out = tmp / "r.png"
    if f.suffix == ".svg":
        subprocess.run([RESVG, "-w", "128", str(f), str(out)], check=True, capture_output=True)
    else:
        subprocess.run(["magick", str(f), "-resize", "128x128>", "PNG32:" + str(out)], check=True, capture_output=True)
    return out

def blank(png):
    r = subprocess.run(["magick", str(png), "-format", "%[fx:maxima.a] %[fx:standard_deviation]", "info:"], capture_output=True, text=True, check=True).stdout.split()
    a, sd = float(r[0]), float(r[1])
    return a == 0 or (sd == 0 and a == 1 and False) or sd < 1e-6 and a == 0

for e in idx:
    i = e.get("id", "?")
    if set(e) != KEYS: err(f"{i}: keys {sorted(set(e) ^ KEYS)}")
    if i in ids: err(f"duplicate id {i}")
    ids.add(i)
    if e["kind"] not in ("art", "design"): err(f"{i}: kind")
    if not isinstance(e["recolor"], bool) or not isinstance(e["older"], bool): err(f"{i}: bool fields")
    if e["kind"] == "design" and e["recolor"]: err(f"{i}: design with recolor")
    for k in ("file", "thumb"):
        p = LIB / e[k]
        seen_files.add(e[k])
        if not p.is_file(): err(f"{i}: missing {k} {e[k]}"); continue
        if p.suffix.lower() not in (".svg", ".png", ".jpg", ".jpeg"): err(f"{i}: type {e[k]}")
        if k == "thumb":
            w = int(subprocess.run(["magick", "identify", "-format", "%w", str(p)], capture_output=True, text=True).stdout)
            if w > 320: err(f"{i}: thumb {w}px wide")
    p = LIB / e["file"]
    if not p.is_file(): continue
    try:
        if p.suffix == ".svg":
            txt = p.read_text(encoding="utf-8")
            ET.fromstring(txt)
            for b in BAD:
                if re.search(b, txt): err(f"{i}: svg has {b}")
        r = render(p)
        if blank(r): err(f"{i}: blank render")
        h = hashlib.sha256(r.read_bytes()).hexdigest()
        if h in hashes: err(f"{i}: renders same as {hashes[h]}")
        hashes[h] = i
    except Exception as ex:
        err(f"{i}: does not parse/render: {ex}")
for sub in ("art", "designs", "thumbs"):
    for p in (LIB / sub).rglob("*"):
        if p.is_file() and str(p.relative_to(LIB)) not in seen_files:
            err(f"file not in index: {p.relative_to(LIB)}")
tot = sum(p.stat().st_size for p in LIB.rglob("*") if p.is_file())
if tot > 40 * 1024 * 1024: err(f"library is {tot/1e6:.1f} MB (limit 40)")
print(f"{len(idx)} entries, {tot/1e6:.1f} MB, {len(errs)} problems")
for e in errs: print("  -", e)
sys.exit(1 if errs else 0)
