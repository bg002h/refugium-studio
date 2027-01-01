#!/usr/bin/env python3
"""Phase 3: design boards (kind=design). Needs the board renders from render_boards.py
(work/render/<proj>/<board>.png at canvas.json w x h) and the design-system previews (work/rv/ds-*.png)."""
import json, subprocess, sys, shutil
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)
sys.path.insert(0, str(Path(__file__).parent))
from libtools import *

W = Path(str(LIB_CACHE / "work"))
RENDER, RV = W / "render", W / "rv"
idx = Index()
idx.items = [i for i in idx.items if i["kind"] != "design"]
(LIB / "designs").mkdir(exist_ok=True)
for d in (LIB / "designs").glob("*"):
    if d.is_dir():
        for f in d.glob("*"): f.unlink()

START, CREATE, DASH, WALLET, SEND, RECV = "Start", "Create", "Dashboard", "Wallet", "Send", "Receive"
MOVE, PLATES, OTHER = "Move forward and Refresh", "Plates and Signers", "Other"
SHORT = {"chosen-screens": "chosen", "design-directions": "directions", "grid-directions": "grid-directions",
         "plane-mock": "plane-mock", "wait-progress": "wait-progress", "wait-vs-date": "wait-vs-date", "wallet-ui": "wallet-ui"}

def design_thumb(file, id):
    out = LIB / "thumbs" / (id + ".png")
    run("magick", str(LIB / file), "-resize", "320x", "-gravity", "north", "-crop", "320x240+0+0", "+repage", "-strip", "PNG32:" + str(out))
    return "thumbs/" + id + ".png"

names_used = {i["name"] for i in idx.items}
def add(id, name, group, source, src_png, older, jpeg=True):
    ext = "jpg" if jpeg else "png"
    f = Path("designs") / slug(group) / f"{id}.{ext}"
    (LIB / f).parent.mkdir(parents=True, exist_ok=True)
    if jpeg:
        run("magick", str(src_png), "-background", "#000", "-alpha", "remove", "-strip", "-quality", "74", "-sampling-factor", "4:4:4", str(LIB / f))
    else:
        shutil.copy(src_png, LIB / f)
    n = name
    if n in names_used: n = f"{name} [{id}]"
    names_used.add(n)
    idx.add(id, n, "design", group, source, str(f), older=older, thumb=design_thumb(str(f), id))

# (group, name) per project/board; older is decided per project below.
def by_rule(proj, b, title):
    t = title
    if proj == "chosen-screens":
        g = {"SynthGrid": DASH, "SynthGridRowB-ruled": DASH, "RingAlign": DASH, "D1-grid": DASH, "D2-grid-states": DASH, "R3-recheck-balance": DASH,
             "SynthWallet": WALLET, "D3-wait-wallet": WALLET,
             "SynthConfirm": MOVE, "D5-confirm-step1": MOVE, "R5-refresh-older-epoch": MOVE, "DarkRefresh": MOVE,
             "D7-entry-links": START, "D8-plates-signers": PLATES, "R1-send": SEND}.get(b, OTHER)
        return g, t, False
    if proj == "design-directions":
        scr = b.split("-")[0].replace("Main", "Start")
        g = {"Start": START, "Wallet": WALLET, "Grid": DASH, "Send": SEND, "Receive": RECV}[scr]
        return g, f"{scr} direction: {t}", True
    if proj == "grid-directions":
        if b.startswith("D") and b[1].isdigit():
            g = {"D1": DASH, "D2": DASH, "D3": WALLET, "D4": WALLET, "D5": MOVE, "D6": MOVE, "D7": START, "D8": PLATES, "D9": OTHER}[b[:2]]
        elif b.startswith("Variant") or b.startswith("Hover"): g = OTHER
        elif b.endswith("Wallet"): g = WALLET
        elif b.endswith("Confirm"): g = MOVE
        else: g = DASH
        return g, f"{t} (earlier)", True
    if proj == "plane-mock": return (START if b == "Explainer" else DASH), f"Plane mock: {t}", True
    if proj == "wait-progress":
        return (WALLET if b in ("Main", "NoRing") else DASH), f"Wait progress: {t}", True
    if proj == "wait-vs-date": return (MOVE if b == "Refresh" else OTHER), f"Wait vs date: {t}", True
    if proj == "wallet-ui":
        return (DASH if b == "Main" else CREATE), (f"Wallet UI: {t}" if b == "Main" else t), True
    raise SystemExit("no rule " + proj)

SKIP = {("wait-vs-date", "DarkWait"), ("wait-vs-date", "DarkRefresh")}  # same boards as chosen-screens; loaded once
# Only these boards from the three collections belong in the public library.
PUBLIC_BOARDS = {
    "wallet-ui": {"Create", "Engrave", "Main"},
    "chosen-screens": {"D2-grid-states", "RingAlign", "SynthGrid", "DarkRefresh", "SynthConfirm",
                       "DarkWait", "D8-plates-signers", "SynthWallet"},
    "grid-directions": {"HorizonGrid", "InstrumentGrid", "SynthGridRowA", "SynthGridRowC", "SynthGridRowD",
                        "ShelvesGrid", "HorizonConfirm", "InstrumentConfirm", "LedgerConfirm", "ShelvesConfirm",
                        "D9-narrow", "HorizonWallet", "InstrumentWallet", "LedgerWallet", "ShelvesWallet"},
}
for proj in SHORT:
    cv = json.loads((SRC / proj / "project/canvas.json").read_text())["boards"]
    for key, v in cv.items():
        b = key[:-len(".dc.html")]
        if (proj, b) in SKIP: continue
        if proj in PUBLIC_BOARDS and b not in PUBLIC_BOARDS[proj]: continue
        png = RENDER / proj / (b + ".png")
        if not png.exists():  # listed on the canvas, html not on disk (the four "Current build" boards)
            print("MISSING", proj, b); continue
        got = run("magick", "identify", "-format", "%wx%h", str(png)).stdout.decode()
        assert got == f"{v['w']}x{v['h']}", (proj, b, got, v["w"], v["h"])
        g, name, older = by_rule(proj, b, v["title"])
        add(f"{SHORT[proj]}-{slug(b)}", name, g, f"studio-lib/src/{proj}/project/{key}", png, older)

# design-system component previews
DS = {"BalanceTile": "Balance tile", "Button": "Buttons", "Callout": "Callouts", "Card": "Card", "Checklist": "Checklist", "EpochCard": "Epoch card",
      "Icon": "Icons", "PlateFace": "Plate face", "PlateQueueRow": "Plate queue row", "PresetCard": "Preset cards", "Progress": "Progress", "StatusTag": "Status tags", "StepRail": "Step rail"}
for k, n in DS.items():
    add(f"design-system-{slug(k)}", f"Design system: {n}", OTHER, f"studio-lib/src/design-system/project/components/{k}/preview.html", RV / f"ds-{k}.png", False, jpeg=False)

add("plate-map", "Plate map (reference)", PLATES, "studio-lib/src/plate-map/index.html", RV / "plate-map.png", False)

D = REPO / "design"
for f, n, g in (("mockups/start-ledger.png", "Start, Ledger look (mockup)", START), ("mockups/send-ledger.png", "Send, Ledger look (mockup)", SEND)):
    add("mockup-" + slug(Path(f).stem), n, g, "design/" + f, D / f, False, jpeg=False)
for f, n in (("visual-concepts/atlas.png", "Visual concept: Atlas (timeline, wallet, move forward)"), ("visual-concepts/folio.png", "Visual concept: Folio (timeline, wallet, move forward)"),
             ("visual-concepts/signal.png", "Visual concept: Signal (timeline, wallet, move forward)"),
             ("interaction-studies/guide.png", "Interaction study: guide"), ("interaction-studies/map.png", "Interaction study: map"),
             ("interaction-studies/move-review.png", "Interaction study: move review"), ("interaction-studies/register.png", "Interaction study: register")):
    tmp = RV / ("clean-" + Path(f).name)
    run("magick", str(D / f), "+repage", str(tmp))
    add(slug(f.replace("/", "-").removesuffix(".png")), n, OTHER, "design/" + f, tmp, True, jpeg=False)
idx.save()
print(len([i for i in idx.items if i["kind"] == "design"]), "designs")
