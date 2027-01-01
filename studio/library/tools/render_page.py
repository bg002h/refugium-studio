#!/usr/bin/env python3
"""render_page(path, width, out): screenshot a whole HTML page (height measured from the page) with headless chromium."""
import re, subprocess, sys, hashlib
from pathlib import Path
import os as _env
LIB_CACHE = Path(_env.environ.get("XDG_CACHE_HOME") or Path.home() / ".cache") / "refugium-studio/library"
LIB_CACHE.mkdir(parents=True, exist_ok=True)
PROF = str(LIB_CACHE / "work/prof-page-")
MEASURE = """<script>window.addEventListener('load',function(){setTimeout(function(){var h=Math.max(document.documentElement.scrollHeight,document.body.scrollHeight);var w=Math.max(document.documentElement.scrollWidth,document.body.scrollWidth);document.title='@@'+w+'x'+h+'@@';},600)})</script>"""
def chromium(args, prof):
    return subprocess.run(["env", "-u", "DISPLAY", "-u", "WAYLAND_DISPLAY", "/usr/bin/chromium", "--headless=new", "--disable-gpu", "--no-sandbox",
                           f"--user-data-dir={PROF}{prof}", "--hide-scrollbars", "--virtual-time-budget=10000", *args], capture_output=True, text=True, timeout=180)
def measure(path, width, height=900, scale=1):
    path = Path(path).resolve()
    tmp = path.with_name("_m_" + path.name)
    s = path.read_text(encoding="utf-8"); tmp.write_text(s.replace("</body>", MEASURE + "</body>") if "</body>" in s else s + MEASURE, encoding="utf-8")
    try:
        r = chromium([f"--window-size={width},{height}", "--dump-dom", "file://" + str(tmp)], path.stem + hashlib.md5(str(path).encode()).hexdigest()[:6])
    finally: tmp.unlink(missing_ok=True)
    m = re.search(r"@@(\d+)x(\d+)@@", r.stdout)
    return (int(m.group(1)), int(m.group(2))) if m else (width, height)
def render_page(path, width, out, height=None, scale=1, transparent=False):
    path = Path(path).resolve()
    if height is None: _, height = measure(path, width)
    args = [f"--window-size={width},{height}", f"--force-device-scale-factor={scale}", f"--screenshot={out}", "file://" + str(path)]
    if transparent: args.insert(0, "--default-background-color=00000000")
    chromium(args, path.stem + "-s" + hashlib.md5(str(path).encode()).hexdigest()[:6])
    return width, height
if __name__ == "__main__":
    print(render_page(sys.argv[1], int(sys.argv[2]), sys.argv[3]))

RECTS = """<script>window.addEventListener('load',function(){setTimeout(function(){var out=[];document.querySelectorAll(%s).forEach(function(e){var r=e.getBoundingClientRect();out.push([r.left+scrollX,r.top+scrollY,r.width,r.height]);});document.title='@@'+JSON.stringify(out)+'@@';},700)})</script>"""
def rects(path, selector, width, height=900, css=""):
    """Bounding boxes of the elements matching a CSS selector (document pixels)."""
    import json
    path = Path(path).resolve(); tmp = path.with_name("_r_" + path.name)
    s = path.read_text(encoding="utf-8")
    inj = (f"<style>{css}</style>" if css else "") + RECTS % json.dumps(selector)
    tmp.write_text(s.replace("</body>", inj + "</body>") if "</body>" in s else s + inj, encoding="utf-8")
    try: r = chromium([f"--window-size={width},{height}", "--dump-dom", "file://" + str(tmp)], "rects-" + path.stem)
    finally: tmp.unlink(missing_ok=True)
    m = re.search(r"<title>@@(.*?)@@</title>", r.stdout, re.S)
    import html
    return json.loads(html.unescape(m.group(1))) if m else []
