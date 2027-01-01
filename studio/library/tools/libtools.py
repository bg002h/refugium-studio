"""Helpers shared by the library build scripts. Needs: resvg, rsvg-convert, magick."""
import json, os, re, subprocess, hashlib, shutil, html
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)

LIB = Path(__file__).resolve().parent.parent
RESVG = os.environ.get("RESVG", "resvg")
SRC = Path(os.environ.get("STUDIO_LIB_SRC", str(LIB_CACHE / "src")))
REPO = LIB.parent.parent
sys_path = str(Path(__file__).parent)
import sys
sys.path.insert(0, sys_path)
import svg_text_to_path

def run(*a, **k):
    return subprocess.run(a, check=True, capture_output=True, **k)

def svg_size(s):
    m = re.search(r'viewBox="([-\d. ]+)"', s)
    vb = [float(v) for v in m.group(1).split()]
    return vb

def trim_viewbox(svg_text, pad=0.01, tmp="/tmp/_trim"):
    """Return svg text with viewBox/width/height cropped to the painted area."""
    vb = svg_size(svg_text)
    scale = max(1.0, 1600.0 / max(vb[2], vb[3]))
    d = Path(os.environ.get("TMPDIR_LIB", str(LIB_CACHE / "tmp"))); d.mkdir(parents=True, exist_ok=True)
    meas = re.sub(r'(<svg[^>]*?)\s(width|height)="[^"]*"', r"\1", svg_text, count=2)
    meas = re.sub(r'(<svg[^>]*?)\s(width|height)="[^"]*"', r"\1", meas, count=2)
    p = d / "trim.svg"; p.write_text(meas)
    out = d / "trim.png"
    subprocess.run([RESVG, "-w", str(int(vb[2] * scale)), str(p), str(out)], check=True, capture_output=True)
    r = run("magick", str(out), "-format", "%@", "info:").stdout.decode().strip()
    m = re.match(r"(\d+)x(\d+)\+(\d+)\+(\d+)", r)
    w, h, x, y = map(int, m.groups())
    padpx = max(1, round(pad * max(w, h)))
    x0, y0 = max(0, x - padpx), max(0, y - padpx)
    tw = min(int(vb[2] * scale), x + w + padpx) - x0
    th = min(int(vb[3] * scale), y + h + padpx) - y0
    nvb = [vb[0] + x0 / scale, vb[1] + y0 / scale, tw / scale, th / scale]
    f = lambda v: ("%.3f" % v).rstrip("0").rstrip(".")
    mw = re.search(r'<svg[^>]*\swidth="([\d.]+)"', svg_text)
    k = (float(mw.group(1)) / vb[2]) if mw else 1.0
    head_end = svg_text.index(">", svg_text.index("<svg"))
    head = svg_text[:head_end]
    head = re.sub(r'\sviewBox="[^"]*"', "", head)
    head = re.sub(r'\s(width|height)="[^"]*"', "", head)
    head += ' width="%s" height="%s" viewBox="%s"' % (f(nvb[2] * k), f(nvb[3] * k), " ".join(f(v) for v in nvb))
    return head + svg_text[head_end:]

def drop_background(svg_text):
    """Remove a first full-canvas <rect> (the paper background)."""
    vb = svg_size(svg_text)
    def isbg(m):
        t = m.group(0)
        g = lambda n: re.search(r'\b' + n + r'="([-\d.]+)', t)
        return g("width") and g("height") and abs(float(g("width").group(1)) - vb[2]) < 1 and abs(float(g("height").group(1)) - vb[3]) < 1 \
            and (not g("x") or float(g("x").group(1)) == vb[0])
    m = re.search(r"<rect\b[^>]*/>", svg_text)
    if m and isbg(m):
        return svg_text[:m.start()] + svg_text[m.end():]
    return svg_text

def png_hash(svgfile):
    out = Path(str(LIB_CACHE / "tmp/h.png"))
    subprocess.run([RESVG, "-w", "256", str(svgfile), str(out)], check=True, capture_output=True)
    return hashlib.sha256(out.read_bytes()).hexdigest()

def slug(s):
    return re.sub(r"[^a-z0-9]+", "-", s.lower()).strip("-")

class Index:
    def __init__(self):
        self.path = LIB / "index.json"
        self.items = json.loads(self.path.read_text()) if self.path.exists() else []
    def add(self, id, name, kind, group, source, file, recolor=False, older=False, thumb=None):
        self.items = [i for i in self.items if i["id"] != id]
        self.items.append(dict(id=id, name=name, kind=kind, group=group, source=source, file=file,
                               thumb=thumb, recolor=recolor, older=older))
    def save(self):
        self.items.sort(key=lambda i: (i["kind"], i["group"], i["name"]))
        self.path.write_text(json.dumps(self.items, indent=1, ensure_ascii=False) + "\n")

def make_thumb(file, id):
    """Thumbnail PNG, at most 320 px wide (and 240 tall). Returns relative path."""
    out = LIB / "thumbs" / (id + ".png"); out.parent.mkdir(exist_ok=True)
    f = LIB / file
    if f.suffix == ".svg":
        vb = svg_size(f.read_text()); w = 320 if vb[2] >= vb[3] * 4/3 else max(1, int(240 * vb[2] / vb[3]))
        w = min(w, 320)
        subprocess.run([RESVG, "-w", str(w), str(f), str(out)], check=True, capture_output=True)
    else:
        run("magick", str(f), "-background", "none", "-resize", "320x240>", "-strip", "PNG32:" + str(out))
    return "thumbs/" + id + ".png"

def svg_art(src_text, dest, *, texttopath=True, bg=False, crop=True):
    s = src_text
    if texttopath and "<text" in s:
        tmp = Path(str(LIB_CACHE / "tmp/t.svg")); tmp.parent.mkdir(exist_ok=True, parents=True)
        tmp.write_text(s); out = tmp.with_name("t2.svg")
        svg_text_to_path.main(str(tmp), str(out)); s = out.read_text()
    if not bg: s = drop_background(s)
    if crop: s = trim_viewbox(s)
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(s)

# ---- cleaning of harvested (computed-style) SVG ----
def _hex(m):
    r, g, b = int(m.group(1)), int(m.group(2)), int(m.group(3))
    return "#%02x%02x%02x" % (r, g, b)
_DEFAULTS = {"fill-opacity": "1", "stroke-opacity": "1", "opacity": "1", "stroke-dasharray": "none", "stroke-dashoffset": "0px",
             "stroke-linecap": "butt", "stroke-linejoin": "miter", "letter-spacing": "normal", "stop-opacity": "1"}
def clean_svg(s):
    s = re.sub(r"rgb\(\s*(\d+),\s*(\d+),\s*(\d+)\s*\)", _hex, s)
    # rgba(r,g,b,a) on fill/stroke/stop-color: hex plus an opacity attribute
    def rgba(m):
        name, r, g, b, a = m.group(1), m.group(2), m.group(3), m.group(4), m.group(5)
        op = {"fill": "fill-opacity", "stroke": "stroke-opacity", "stop-color": "stop-opacity"}[name]
        return '%s="#%02x%02x%02x" %s="%s"' % (name, int(r), int(g), int(b), op, a)
    s = re.sub(r'\b(fill|stroke|stop-color)="rgba\(\s*(\d+),\s*(\d+),\s*(\d+),\s*([\d.]+)\s*\)"', rgba, s)
    # when the same element then also carries the computed fill-opacity="1", keep the rgba one (the last wins for us): drop duplicates
    def dedupe(m):
        tag = m.group(0); seen = {}
        for a in re.finditer(r'\s([a-z-]+)="([^"]*)"', tag): seen.setdefault(a.group(1), []).append(a.group(2))
        for k, vals in seen.items():
            if len(vals) > 1:
                keep = [v for v in vals if v != "1"] or vals[:1]
                first = True
                def sub(mm):
                    nonlocal first
                    if mm.group(1) != k: return mm.group(0)
                    if first: first = False; return ' %s="%s"' % (k, keep[0])
                    return ""
                tag = re.sub(r'\s([a-z-]+)="([^"]*)"', sub, tag)
        return tag
    s = re.sub(r"<[a-zA-Z][^>]*>", dedupe, s)
    for k, v in _DEFAULTS.items(): s = s.replace(' %s="%s"' % (k, v), "")
    s = re.sub(r'\sstroke-width="[\d.]+(px)?"(?=[^>]*\sstroke="none")', "", s)
    s = re.sub(r'(stroke-width|stroke-dashoffset|font-size|stroke-dasharray)="([^"]*)"', lambda m: '%s="%s"' % (m.group(1), re.sub(r"(\d)px", r"\1", m.group(2)).replace(", ", " ")), s)
    s = re.sub(r'\s(role|focusable|aria-[a-z]+|data-[a-z-]+)="[^"]*"', "", s)
    root_end = s.index(">")
    s = re.sub(r'\s(fill|stroke)="currentColor"', "", s[:root_end]) + s[root_end:]  # children carry computed colours
    if "xmlns=" not in s[:300]: s = s.replace("<svg", '<svg xmlns="http://www.w3.org/2000/svg"', 1)
    return s

def ensure_viewbox(s):
    if re.search(r'<svg[^>]*\sviewBox=', s): return s
    w = re.search(r'<svg[^>]*\swidth="([\d.]+)', s); h = re.search(r'<svg[^>]*\sheight="([\d.]+)', s)
    return s.replace("<svg", '<svg viewBox="0 0 %s %s"' % (w.group(1), h.group(1)), 1)
