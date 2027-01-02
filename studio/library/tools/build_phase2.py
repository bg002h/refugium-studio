#!/usr/bin/env python3
"""Phase 2: art extracted from the design boards (inline SVGs with computed colours, HTML panels, the icon set)."""
import json, re, subprocess, sys
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)
sys.path.insert(0, str(Path(__file__).parent))
from libtools import *
import harvest, render_page, ds_preview

WORK = Path(str(LIB_CACHE / "work"))
HARV = WORK / "harv"
idx = Index()
_cache = {}
def board_svgs(proj, board):
    k = (proj, board)
    if k not in _cache:
        f = HARV / f"{proj}__{board}.json"
        _cache[k] = json.loads(f.read_text()) if f.exists() else harvest.harvest(WORK / "src" / proj / "project" / (board + ".dc.html"))
    return {it["i"]: it for it in _cache[k]}

def group_dir(g): return slug(g)

def add_svg(id, name, group, proj, board, i, src_note, recolor=False, crop=True):
    it = board_svgs(proj, board)[i]
    s = ensure_viewbox(clean_svg(it["svg"]))
    f = Path("art") / group_dir(group) / (id + ".svg")
    svg_art(s, LIB / f, crop=crop, bg=True)
    idx.add(id, name, "art", group, f"studio-lib/src/{proj}/project/{board}.dc.html (inline svg #{i})", str(f), recolor=recolor, thumb=make_thumb(str(f), id))

G_WD, G_RF, G_PR, G_MK, G_IC, G_PN, G_PL = "Wait and date", "Refresh and move forward", "Progress", "Status marks", "Line icons", "Panels", "Plates"
# wait dial, calendar page, opens-after-a-wait and opens-on-a-date marks (dark = chosen board, light = the first board)
for th, proj, board in (("dark", "wait-vs-date", "DarkWait"), ("light", "wait-vs-date", "Main")):
    if th == "dark": dial, cal, wmarks, dmarks = 0, 5, (2, 3, 4), (7, 8, 9)
    else: dial, cal, wmarks, dmarks = 0, 4, (1, 2, 3), (5, 6, 7)
    T = f" ({th})"
    add_svg(f"wait-dial-{th}", "Wait dial with blocks left" + T, G_WD, proj, board, dial, "")
    add_svg(f"calendar-page-{th}", "Calendar page with a date" + T, G_WD, proj, board, cal, "")
    for i, nm in zip(wmarks, ("plenty of time", "refresh soon", "open to heir")):
        add_svg(f"opens-after-wait-{slug(nm)}-{th}", f"Opens after a wait: {nm}" + T, G_WD, proj, board, i, "")
    for i, nm in zip(dmarks, ("locked", "move soon", "open to heir")):
        add_svg(f"opens-on-date-{slug(nm)}-{th}", f"Opens on a date: {nm}" + T, G_WD, proj, board, i, "")
# before / after wait, Origin and Epoch I calendars, refresh and move-forward pictures
for th, proj, board, ids in (("dark", "chosen-screens", "DarkRefresh", dict(b=0, a=2, o=4, e=6, r=1, m=5)),
                             ("light", "wait-vs-date", "Refresh", dict(b=0, a=2, o=4, e=6, r=1, m=5))):
    T = f" ({th})"
    add_svg(f"wait-before-{th}", "Before: wait nearly run (N blocks left)" + T, G_RF, proj, board, ids["b"], "")
    add_svg(f"wait-after-{th}", "After refresh: full wait (M blocks left)" + T, G_RF, proj, board, ids["a"], "")
    if th == "dark":
        add_svg("calendar-origin-dark", "Origin calendar: opens soon" + T, G_RF, proj, board, ids["o"], "")
        add_svg("calendar-epoch-1-dark", "Epoch I calendar: later date" + T, G_RF, proj, board, ids["e"], "")
    else:  # the first (light) board draws Epoch I and Epoch II
        add_svg("calendar-epoch-1-light", "Epoch I calendar, March 2028" + T, G_RF, proj, board, ids["o"], "")
        add_svg("calendar-epoch-2-light", "Epoch II calendar, March 2030" + T, G_RF, proj, board, ids["e"], "")
    add_svg(f"picture-refresh-{th}", "Refresh picture" + T, G_RF, proj, board, ids["r"], "")
    add_svg(f"picture-move-forward-{th}", "Move forward picture" + T, G_RF, proj, board, ids["m"], "")
add_svg("timeline-wait-moves", "Timeline: the wait moves to a later point", G_RF, "chosen-screens", "SynthConfirm", 11, "")
# marks
add_svg("mark-origin", "Origin mark", G_MK, "chosen-screens", "D1-grid", 30, "")
add_svg("mark-warning", "Warning mark", G_MK, "chosen-screens", "D1-grid", 9, "", recolor=True)
# progress rings
add_svg("ring-amber-nearly-over", "Progress ring: amber, nearly over", G_PR, "wait-progress", "RingAlign", 0, "")
add_svg("ring-blue-most-left", "Progress ring: blue, most of the wait left", G_PR, "wait-progress", "RingAlign", 1, "")
add_svg("ring-blue-part-left", "Progress ring: blue, part of the wait left", G_PR, "wait-progress", "RingAlign", 2, "")
add_svg("ring-wallet-size", "Progress ring: wallet screen size", G_PR, "wait-progress", "GridRing", 3, "")

# the nine line icons, straight from the design-system Icon table
bundle = (SRC / "design-system/project/components/bundle.js").read_text()
tbl = re.search(r"var ICONS = (\{.*?\n  \});", bundle, re.S).group(1)
alias = re.search(r"  (ICONS\.epochs = .*?;)\n", bundle).group(1)
js = ("const ICONS=%s;" % tbl) + alias + "const names=%s;for(const n of names){let o='';for(const [t,a] of ICONS[n]){o+='<'+t+' '+Object.entries(a).map(([k,v])=>k+'=\"'+v+'\"').join(' ')+'/>';}console.log(n+'\\t'+o);}" % (json.dumps(["overview", "epochs", "setups", "plates", "signers", "manual", "scan", "keyboard", "check"]))
out = subprocess.run(["node", "-e", js], capture_output=True, text=True, check=True).stdout
TITLES = dict(overview="Overview", epochs="Epochs", setups="Setups", plates="Plates", signers="Signers", manual="Manual", scan="Scan", keyboard="Keyboard", check="Check")
for line in out.strip().split("\n"):
    n, body = line.split("\t")
    s = ('<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="none" stroke="#cfe9ff" stroke-width="1.8" '
         'stroke-linecap="round" stroke-linejoin="round">%s</svg>' % body)
    f = Path("art/line-icons") / (f"icon-{n}.svg"); (LIB / f).parent.mkdir(parents=True, exist_ok=True)
    (LIB / f).write_text(s)
    idx.add(f"icon-{n}", f"Icon: {TITLES[n]}", "art", G_IC, "studio-lib/src/design-system/project/components/bundle.js (ICONS." + n + ")", str(f), recolor=True, thumb=make_thumb(str(f), f"icon-{n}"))

# HTML pieces: the three explainer panels and the plate faces (raster, transparent, 2x)
def crop_png(page, sel, width, height, pad, names, group, src, css=""):
    rs = render_page.rects(page, sel, width, css=css)
    big = WORK / "shot.png"
    render_page.render_page(page, width, big, height=height, scale=2, transparent=True)
    for (x, y, w, h), (id, name) in zip(rs, names):
        f = Path("art") / group_dir(group) / (id + ".png"); (LIB / f).parent.mkdir(parents=True, exist_ok=True)
        X, Y = max(0, int((x - pad) * 2)), max(0, int((y - pad) * 2))
        subprocess.run(["magick", str(big), "-crop", f"{int((w + 2*pad) * 2)}x{int((h + 2*pad) * 2)}+{X}+{Y}", "+repage", "-strip", "PNG32:" + str(LIB / f)], check=True)
        idx.add(id, name, "art", group, src, str(f), thumb=make_thumb(str(f), id))
EXPL = WORK / "src/plane-mock/project/Explainer.dc.html"
crop_png(EXPL, 'div[style*="border-radius: 16px"][style*="padding: 22px"]', 1360, 560, 1,
         [("explainer-one-backup", "Explainer panel 1: one backup, many wallets"), ("explainer-each-row", "Explainer panel 2: each row is a refuge"),
          ("explainer-each-column", "Explainer panel 3: each column is an epoch")], G_PN,
         "studio-lib/src/plane-mock/project/Explainer.dc.html (three panels)", css="x-dc>div{background:none!important} body{background:transparent!important}")
PF = ds_preview.make(WORK / "src/design-system/project/components/PlateFace/preview.html")
crop_png(PF, ".rf-plate", 640, 260, 2, [("plate-face-seed", "Steel plate face: seed plate (MS1)"), ("plate-face-key", "Steel plate face: key plate (MK1)")], G_PL,
         "studio-lib/src/design-system/project/components/PlateFace", css="body{background:transparent!important}")
idx.save()
print(len(idx.items), "entries")
