#!/usr/bin/env python3
"""Phase 1: art that is already in the repo or on disk (marks, diagrams, key-status, wallpapers, logo)."""
import subprocess, sys
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)
sys.path.insert(0, str(Path(__file__).parent))
from libtools import *

idx = Index()
SM = REPO / "design/assets/small-marks"
MS = REPO / "design/assets/map-stations"
DISK = SRC / "disk"

def svg(id, name, group, src, srcrel, recolor=False, fix=None, texttopath=True, crop=True, bg=False):
    s = Path(src).read_text()
    if fix: s = fix(s)
    f = Path("art") / group_dir(group) / (id + ".svg")
    svg_art(s, LIB / f, texttopath=texttopath, crop=crop, bg=bg)
    idx.add(id, name, "art", group, srcrel, str(f), recolor=recolor, thumb=make_thumb(str(f), id))

def group_dir(g): return slug(g)

G_BRAND, G_STATION, G_DIAG, G_PAPER = "Marks", "Map stations", "Diagrams", "Wallpapers"
svg("faceted-shield", "Faceted shield", G_BRAND, SM / "faceted-shield.svg", "design/assets/small-marks/faceted-shield.svg")
svg("flat-shield", "Flat shield", G_BRAND, DISK / "refugium-shield.svg", "studio-lib/src/disk/refugium-shield.svg")
svg("clock-shield", "Clock shield", G_BRAND, SM / "clock-shield.svg", "design/assets/small-marks/clock-shield.svg")
svg("countdown-clock-shield-blue", "Countdown clock shield (blue)", G_BRAND, SM / "countdown-clock-shield.svg", "design/assets/small-marks/countdown-clock-shield.svg")
svg("countdown-clock-shield-amber", "Countdown clock shield (amber)", G_BRAND, SM / "countdown-clock-shield-amber.svg", "design/assets/small-marks/countdown-clock-shield-amber.svg")
svg("calendar-shield", "Calendar shield", G_BRAND, SM / "calendar-shield.svg", "design/assets/small-marks/calendar-shield.svg")
svg("calendar-shield-ink", "Calendar shield (ink)", G_BRAND, SM / "calendar-shield-ink.svg", "design/assets/small-marks/calendar-shield-ink.svg", recolor=True)
svg("inline-wordmark", "Inline wordmark", G_BRAND, SM / "inline-refugium.svg", "design/assets/small-marks/inline-refugium.svg", recolor=True,
    fix=lambda s: s.replace("currentColor", "#9bdcff"))
svg("station-calendar", "Map station: calendar", G_STATION, MS / "calendar.svg", "design/assets/map-stations/calendar.svg", recolor=True)
svg("station-stopwatch", "Map station: stopwatch", G_STATION, MS / "stopwatch.svg", "design/assets/map-stations/stopwatch.svg", recolor=True)

svg("before-your-sitting", "Before your sitting", G_DIAG, DISK / "refugium-before-sitting.svg", "studio-lib/src/disk/refugium-before-sitting.svg")
svg("before-your-sitting-plates", "Before your sitting (with plates)", G_DIAG, REPO / "crates/mr-gui/ui/img/refugium-before-sitting-plates.svg", "crates/mr-gui/ui/img/refugium-before-sitting-plates.svg")
KS = [("01-root-checked", "Key status 1: Root 1 backup verified"),
      ("02-b-awaiting-check", "Key status 2: Seed B backed up, not verified"),
      ("02-b-checked", "Key status 3: Seed B backup verified"),
      ("03-c-checked", "Key status 4: Seed C backup verified"),
      ("04-final", "Key status 5: all three backups verified"),
      ("05-b-drawn", "Key status 6: Seed B backup verified (drawn)")]
for f, n in KS:
    svg("key-status-" + f, n, G_DIAG, DISK / "key-status" / (f + ".svg"), "studio-lib/src/disk/key-status/%s.svg" % f)

# full logo: luminance to alpha, cropped (same fade the wallpaper script uses)
logo = LIB / "art/marks/full-logo.png"; logo.parent.mkdir(parents=True, exist_ok=True)
L = REPO / "crates/mr-gui/ui/img/logo.png"
T = Path(str(LIB_CACHE / "tmp")); T.mkdir(parents=True, exist_ok=True)
# M: white where the dark ground reaches in from the border (the interior of the shield is not reached)
subprocess.run(["magick", str(L), "-fuzz", "22%", "-fill", "#ff00ff", "-draw", "color 0,0 floodfill", "-draw", "color 1253,0 floodfill",
                "-draw", "color 0,1253 floodfill", "-draw", "color 1253,1253 floodfill", "-fuzz", "0", "-fill", "black", "+opaque", "#ff00ff",
                "-fill", "white", "-opaque", "#ff00ff", "-colorspace", "gray", str(T / "m0.png")], check=True)
subprocess.run(["magick", str(L), "-colorspace", "gray", "-level", "9%,24%", str(T / "lum.png")], check=True)
# alpha = lum inside the reached ground (so the glow fades out), fully opaque elsewhere
subprocess.run(["magick", str(L), "(", str(T / "lum.png"), "(", str(T / "m0.png"), "-negate", "-blur", "0x2", ")", "-compose", "lighten", "-composite", ")",
                "-alpha", "off", "-compose", "CopyOpacity", "-composite", "-trim", "+repage", "-strip", "PNG32:" + str(logo)], check=True)
idx.add("full-logo", "Full logo", "art", G_BRAND, "crates/mr-gui/ui/img/logo.png", "art/marks/full-logo.png", thumb=make_thumb("art/marks/full-logo.png", "full-logo"))

# wallpapers: base + shield, the same composition the wallpaper render script makes
W = DISK / "wallpapers"
for n in ("online", "offline"):
    f = LIB / "art/wallpapers" / (n + ".jpg"); f.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run(["magick", str(W / (n + "-base.png")), str(W / "shield.png"), "-geometry", "+2073-22", "-compose", "over", "-composite",
                    "-strip", "-quality", "90", str(f)], check=True)
    idx.add("wallpaper-" + n, "Wallpaper: %s" % n, "art", G_PAPER, "studio-lib/src/disk/wallpapers/%s-base.png + shield.png" % n,
            "art/wallpapers/%s.jpg" % n, thumb=make_thumb("art/wallpapers/%s.jpg" % n, "wallpaper-" + n))
idx.save()
print(len(idx.items), "entries")
