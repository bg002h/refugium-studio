#!/usr/bin/env python3
"""Convert simple <text> elements (x, y, font-family, font-size, font-weight,
text-anchor, fill) in an SVG into <path> outlines, so the picture needs no
fonts. Usage: svg_text_to_path.py [--font "FAMILY:WEIGHT=PATH"]... in.svg out.svg
--font gives the file to use for one family and weight as the SVG names them,
whatever the file is called (IBM Plex or Refugium)."""
import os, re, sys, html
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen

FD = "/usr/share/fonts/"
FONTS = {
    ("DejaVu Sans", False): FD + "TTF/DejaVuSans.ttf",
    ("DejaVu Sans", True): FD + "TTF/DejaVuSans-Bold.ttf",
    ("Liberation Serif", False): FD + "liberation/LiberationSerif-Regular.ttf",
    ("Liberation Serif", True): FD + "liberation/LiberationSerif-Bold.ttf",
    ("sans-serif", False): FD + "liberation/LiberationSans-Regular.ttf",
    ("sans-serif", True): FD + "liberation/LiberationSans-Bold.ttf",
}
UI = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../../crates/mr-gui-ui/ui/fonts/")
def ui_font(family, bold, weight):
    f = family.lower()
    if f == "cinzel": return UI + ("Cinzel-700.ttf" if weight >= 700 else "Cinzel-600.ttf")
    if f in ("ibm plex mono", "refugium mono"):
        return UI + ("RefugiumMono-Medium.ttf" if weight >= 500 else "RefugiumMono-Regular.ttf")
    if f in ("ibm plex sans", "refugium sans", "inter"):  # Inter is not bundled: Refugium Sans stands in
        return UI + ("RefugiumSans-600.ttf" if weight >= 600 else "RefugiumSans-500.ttf" if weight >= 500 else "RefugiumSans-400.ttf")
    return None
_cache = {}
GIVEN = {}  # (family in lower case, weight) -> font file, from --font
def font(fam, bold, weight=400):
    path = GIVEN.get((fam.lower(), weight)) or ui_font(fam, bold, weight) or FONTS.get((fam, bold))
    if not path or not os.path.isfile(path):
        raise SystemExit(f'no font found for "{fam}" weight {weight}' + (f" (no file {path})" if path else "")
                         + f'; give one with --font "{fam}:{weight}=PATH"')
    k = path
    if k not in _cache:
        f = TTFont(path); _cache[k] = (f, f.getGlyphSet(), f.getBestCmap(), f["head"].unitsPerEm, f["hmtx"])
    return _cache[k]

def kern_pairs(f):
    return {}

def text_path(txt, x, y, size, fam, bold, anchor, weight=400, spacing=0.0):
    f, gs, cmap, upm, hmtx = font(fam, bold, weight)
    s = size / upm
    names = [cmap.get(ord(c), ".notdef") for c in txt]
    width = sum(hmtx[n][0] for n in names) * s + spacing * len(names)
    if anchor == "middle": x -= width / 2
    elif anchor == "end": x -= width
    out = []; pen_x = x
    for n in names:
        pen = SVGPathPen(gs, ntos=lambda v: ("%.2f" % v).rstrip("0").rstrip("."))
        gs[n].draw(TransformPen(pen, (s, 0, 0, -s, pen_x, y)))
        d = pen.getCommands()
        if d: out.append(d)
        pen_x += hmtx[n][0] * s + spacing
    return "".join(out)

TEXT = re.compile(r"<text\b([^>]*)>(.*?)</text>", re.S)
def attr(a, n, d=None):
    m = re.search(r'\b' + n + r'="([^"]*)"', a)
    return m.group(1) if m else d

def conv(m):
    a, body = m.group(1), m.group(2)
    if "<" in body: raise SystemExit("nested markup in <text>: unsupported")
    txt = html.unescape(body)
    fw = attr(a, "font-weight", "normal")
    weight = 700 if fw == "bold" else 400 if fw == "normal" else int(fw)
    fam = attr(a, "font-family", "sans-serif").split(",")[0].strip().replace("&quot;", "").strip("'\"")
    if fam in ("serif", "Georgia"): fam = "Liberation Serif"
    ls = attr(a, "letter-spacing", "0")
    ls = 0.0 if ls in ("normal", "") else float(ls.replace("px", ""))
    size = float(attr(a, "font-size", "16").replace("px", ""))
    d = text_path(txt, float(attr(a, "x", 0)), float(attr(a, "y", 0)), size, fam, weight >= 600, attr(a, "text-anchor", "start"), weight, ls)
    fill = attr(a, "fill", "#000")
    extra = ""
    fo = attr(a, "fill-opacity"); op = attr(a, "opacity")
    if fo and fo != "1": extra += ' fill-opacity="%s"' % fo
    if op and op != "1": extra += ' opacity="%s"' % op
    return '<path d="%s" fill="%s"%s/>' % (d, fill, extra)

def main(i, o):
    s = open(i, encoding="utf-8").read()
    s = TEXT.sub(conv, s)
    s = re.sub(r'\s*font-family="[^"]*"', "", s)
    open(o, "w", encoding="utf-8").write(s)

def run(argv):
    args = list(argv)
    GIVEN.clear()
    while args and args[0] == "--font":
        if len(args) < 2 or "=" not in args[1] or ":" not in args[1].split("=", 1)[0]:
            raise SystemExit('--font takes "FAMILY:WEIGHT=PATH"')
        name, path = args[1].split("=", 1)
        family, weight = name.rsplit(":", 1)
        GIVEN[(family.lower(), int(weight))] = path
        del args[:2]
    main(*args[:2])

if __name__ == "__main__": run(sys.argv[1:])
