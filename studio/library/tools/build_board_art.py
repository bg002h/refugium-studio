#!/usr/bin/env python3
"""The artwork that was left in the design boards (recon 12-23, A1 to A12).

Every number here is a board's own: CSS rules and the sizes the boards render
at, and the inline SVGs verbatim. Writes art/, thumbs/ and the entries of
index.json; it leaves the other entries as they are.

Left out as already in the library: the plates icon of the boards' rail
(icon-plates) and the cell dial with the Origin shield (mark-origin).
"""
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from libtools import LIB, REPO, Index, make_thumb  # noqa: E402
import svg_text_to_path  # noqa: E402

FONTS = REPO / "crates/mr-gui-ui/ui/fonts"
TMP = LIB / "tools"
CHOSEN = "studio-lib/src/chosen-screens/project/"
D1 = CHOSEN + "D1-grid.dc.html"
D3 = CHOSEN + "D3-wait-wallet.dc.html"
V3 = CHOSEN + "VariantsRuledV3.dc.html"


def font(plex, weight_name):
    """The font file under its Refugium name or its IBM Plex name."""
    kind = "Mono" if "Mono" in plex else "Sans"
    for name in (f"Refugium{kind}-{weight_name}.ttf", f"{plex}-{weight_name}.ttf"):
        if (FONTS / name).is_file():
            return FONTS / name
    raise SystemExit(f"no {kind} {weight_name} font in {FONTS}")


def font_args():
    return ["--font", f"IBM Plex Sans:600={font('IBMPlexSans', '600')}",
            "--font", f"IBM Plex Mono:500={font('IBMPlexMono', 'Medium')}",
            "--font", f"Cinzel:700={FONTS / 'Cinzel-700.ttf'}"]


def n(v):
    return ("%.2f" % v).rstrip("0").rstrip(".")


def svg(w, h, body, defs="", root=""):
    d = f"<defs>{defs}</defs>" if defs else ""
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{n(w)}" height="{n(h)}" '
            f'viewBox="0 0 {n(w)} {n(h)}"{root}>{d}{body}</svg>\n')


def text(x, y, size, family, weight, fill, label, extra=""):
    return (f'<text x="{n(x)}" y="{n(y)}" font-family="{family}" font-weight="{weight}" '
            f'font-size="{n(size)}" fill="{fill}"{extra}>{label}</text>')


# ---- the variants card (VariantsRuledV3 .sh, VariantA .cnt) ----
def shelf(x, y, w):
    """.sh: 12 px tall, 1.5 px border without a top edge, bottom radius 12."""
    def shape(x, w, r, h):
        return (f"M{n(x)} {n(y)}H{n(x + w)}A{n(r)} {n(r)} 0 0 1 {n(x + w - r)} {n(y + h)}"
                f"H{n(x + r)}A{n(r)} {n(r)} 0 0 1 {n(x)} {n(y)}Z")
    return (f'<path d="{shape(x, w, 12, 12)}" fill="#5F80AE"/>'
            f'<path d="{shape(x + 1.5, w - 3, 10.5, 10.5)}" fill="#12284A"/>')


def stack(colour):
    return (f'<g fill="none" stroke="{colour}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">'
            '<path d="M12 3.5 3 8.2l9 4.7 9-4.7z"/><path d="M3 12.6l9 4.7 9-4.7"/>'
            '<path d="M3 16.6l9 4.7 9-4.7"/></g>')


def chip(x, y, count):
    """.cnt: a pill, the stack icon at 11 px, 3 px, the count."""
    return (f'<rect x="{n(x + .5)}" y="{n(y + .5)}" width="31.6" height="17.3" rx="8.65" '
            'fill="#081121" stroke="#5F80AE"/>'
            f'<g transform="translate({n(x + 6)} {n(y + 3.65)}) scale({11 / 24:.6f})">{stack("#9DD3FF")}</g>'
            + text(x + 20, y + 13.3, 11, "IBM Plex Mono", 500, "#E8F3FF", count))


def variants():
    face = '<rect x="0.5" y="0.5" width="115" height="189" rx="13.5" fill="#0D1A30" stroke="#5F80AE"/>'
    # The narrow strip first: the board draws the wide one over it.
    yield ("stack-shelves", "Variant shelves", False, V3 + " (.sh, two)",
           svg(102, 17, shelf(7, 5, 88) + shelf(0, 0, 102)))
    yield ("count-chip", "Variant count chip", False, D1 + " (.cnt)", svg(32.6, 18.3, chip(0, 0, "2")))
    yield ("stack-icon", "Stack icon", True, D1 + " (.cnt, inline svg)",
           svg(11, 11, stack("#9DD3FF")).replace('viewBox="0 0 11 11"', 'viewBox="0 0 24 24"'))
    yield ("stack-card-two-shelves", "Wallet card with variants", False, V3 + " (.cell, .sh), " + D1 + " (.cnt)",
           svg(116, 200, shelf(14, 188, 88) + shelf(7, 183, 102) + face + chip(77.4, 6, "2")))


# ---- the popup card (D1 .tip and .tip:before) ----
def panels():
    body = ('<path transform="translate(0 8.7)" d="M12 0.5H49.31L57.8 -7.99L66.29 0.5H186'
            'A11.5 11.5 0 0 1 197.5 12V71A11.5 11.5 0 0 1 186 82.5H12A11.5 11.5 0 0 1 0.5 71V12'
            'A11.5 11.5 0 0 1 12 0.5Z" fill="#0D1A30" stroke="#2A4A75"/>')
    yield ("popup-card-pointed", "Popup card with its point", False, D1 + " (.tip, .tip:before)",
           svg(198, 91.7, body))


# ---- status marks: the rail marks and the state tags ----
def marks():
    key = D1 + " (inline svg, rail key)"
    yield ("rail-mark-open", "Rail mark: open", False, key,
           svg(14, 14, '<circle cx="7" cy="7" r="7" fill="#0B1628"/><path d="M3 3L11 11M11 3L3 11" '
                       'stroke="#F2B35B" stroke-width="2.6" stroke-linecap="round"/>'))
    for i, name, fill in (("rail-mark-funded", "funded", "#9DD3FF"), ("rail-mark-empty", "empty", "#2A3E5E")):
        yield (i, f"Rail mark: {name}", False, key,
               svg(12, 12, f'<circle cx="6" cy="6" r="5" fill="{fill}" stroke="#0B1628" stroke-width="2"/>'))
    yield ("rail-mark-deposit-today", "Rail mark: deposit today", False, D1 + " (inline svg, dashed dot)",
           svg(12, 12, '<circle cx="6" cy="6" r="4.5" fill="#0B1628" stroke="#8FA8C8" stroke-width="1.5" '
                       'stroke-dasharray="2 2"/>'))
    # label, rule, the width the board sets it at without its border, border, fill, border colour, ink
    for i, label, rule, wide, bw, fill, line, ink in (
            ("tag-open-to-heir", "Open to heir", "t-open", 92.77, 0, "#F2B35B", None, "#2A1A04"),
            ("tag-move-soon", "Move soon", "t-soon", 81.23, 1.5, "none", "#F2B35B", "#FFD9A0"),
            ("tag-refresh-soon", "Refresh soon", "t-soon", 97.11, 1.5, "none", "#F2B35B", "#FFD9A0"),
            ("tag-funded", "Funded", "t-fund", 62.16, 0, "#9DD3FF", None, "#05213F"),
            ("tag-empty", "Empty", "t-empty", 55.38, 1, "none", "#2A3E5E", "#8FA8C8")):
        w, h = wide + 2 * bw, 21.6 + 2 * bw
        stroke = f' stroke="{line}" stroke-width="{n(bw)}"' if line else ""
        pill = (f'<rect x="{n(bw / 2)}" y="{n(bw / 2)}" width="{n(w - bw)}" height="{n(h - bw)}" '
                f'rx="{n((h - bw) / 2)}" fill="{fill}"{stroke}/>')
        words = text(8 + bw, 15.3 + bw, 12, "IBM Plex Sans", 600, ink, label, ' letter-spacing="0.72"')
        yield (i, f"State tag: {label}", False, f"{D1} (.tag.{rule})", svg(w, h, pill + words))


# ---- progress: balance bars, wait lanes, cell dials ----
def gradient(a, b, down):
    to = 'x2="0" y2="1"' if down else 'x2="1" y2="0"'
    return (f'<linearGradient id="g" x1="0" y1="0" {to}><stop offset="0" stop-color="{a}"/>'
            f'<stop offset="1" stop-color="{b}"/></linearGradient>')


DIAL = ('<rect x="20.6" y="3.2" width="6.7" height="3.0" rx="1.5" fill="#2A4A75"/>'
        '<rect x="22.7" y="5.7" width="2.7" height="2.5" fill="#2A4A75"/>'
        '<circle cx="24.0" cy="25.9" r="18.7" fill="#081121" stroke="#2A4A75" stroke-width="1.2"/>'
        '<circle cx="24.0" cy="25.9" r="14.28" fill="none" stroke="#16294A" stroke-width="4"/>')
ARC = ('<circle cx="24.0" cy="25.9" r="14.28" fill="none" stroke="#9DD3FF" stroke-width="4" '
       'stroke-linecap="round" stroke-dasharray="40.9 89.7" transform="rotate(-81.98 24.0 25.9)"/>')


def progress():
    well = '<rect y="58" width="102" height="1" fill="#1C3354"/>'
    bar = "M35 58V5A5 5 0 0 1 40 0H62A5 5 0 0 1 67 5V58Z"
    yield ("balance-bar-ice", "Balance bar: ice", False, D1 + " (.well, .bar.ice)",
           svg(102, 59, f'<path d="{bar}" fill="url(#g)"/>{well}', gradient("#CFE9FF", "#3D8BFF", True)))
    yield ("balance-bar-amber", "Balance bar: amber", False, D1 + " (.well, .bar.amb)",
           svg(102, 59, f'<path d="{bar}" fill="#F2B35B"/>{well}'))
    # done width, start of the live part, live width: from the done part's left edge
    for i, name, done, at, live, a, b in (
            ("wait-lane-ice", "ice", 145.8, 145.8, 104.2, "#CFE9FF", "#3D8BFF"),
            ("wait-lane-amber", "amber", 229.2, 229.2, 20.8, "#FFD9A0", "#F2B35B")):
        body = (f'<rect x="0.5" y="25.5" width="{n(done - 1)}" height="9" rx="4.5" fill="#16294A" stroke="#2A4A75"/>'
                f'<rect x="{n(at)}" y="25" width="{n(live)}" height="10" rx="5" fill="url(#g)"/>'
                f'<rect x="{n(at - 1)}" width="2" height="60" fill="#7CC4FF"/>')
        yield (i, f"Wait lane: {name}", False, D3 + " (.seg.done, .seg, .wtoday)",
               svg(250, 60, body, gradient(a, b, False)))
    numeral = text(24, 30.2, 12, "Cinzel", 700, "#E8F3FF", "I", ' text-anchor="middle"')
    yield ("cell-dial-numeral", "Cell dial: Epoch I", False, D1 + " (inline svg, cell dial)",
           svg(48, 48, DIAL + ARC + numeral))
    yield ("cell-dial-numeral-waiting", "Cell dial: Epoch I, open now", False, V3 + " (inline svg, cell dial)",
           svg(48, 48, DIAL + numeral))


# ---- line icons: the boards' inline SVGs, in the colour of the library's icons ----
INK = "#cfe9ff"
ICONS = (
    ("nav-dashboard", "Dashboard", 24, D1,
     '<rect x="3.5" y="3.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="3.5" width="7" height="7" rx="1.5"/>'
     '<rect x="3.5" y="13.5" width="7" height="7" rx="1.5"/><rect x="13.5" y="13.5" width="7" height="7" rx="1.5"/>'),
    ("nav-signers", "Signers (key)", 24, D1, '<circle cx="8" cy="12" r="4"/><path d="M12 12h8.5M17 12v3.5M20 12v2.5"/>'),
    ("nav-node", "Node", 24, D1,
     '<rect x="4" y="4" width="16" height="7" rx="1.5"/><rect x="4" y="13" width="16" height="7" rx="1.5"/>'
     '<path d="M8 7.5h.01M8 16.5h.01"/>'),
    ("nav-settings", "Settings", 24, D1,
     '<path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>'),
    ("receive", "Receive", 18, D1, '<path d="M18 6 6 18M15 18H6V9"/>'),
    ("send", "Send", 18, D3, '<path d="M6 18 18 6M9 6h9v9"/>'),
    ("recheck", "Re-check", 18, D1, '<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3"/><path d="M19.5 4v4.5H15"/>'),
    ("how-it-works", "How it works", 18, D1,
     '<path d="M4 19V5.5a2 2 0 0 1 2-2h13v14H6a2 2 0 0 0-2 2 2 2 0 0 0 2 2h13"/><path d="M8.5 8h6"/>'),
    ("copy", "Copy", 18, D3,
     '<rect x="8.5" y="8.5" width="11" height="11" rx="2"/>'
     '<path d="M15.5 8.5V6a1.5 1.5 0 0 0-1.5-1.5H6A1.5 1.5 0 0 0 4.5 6v8A1.5 1.5 0 0 0 6 15.5h2.5"/>'),
    ("psbt-file", "PSBT file", 28, CHOSEN + "D5-confirm-step1.dc.html",
     '<path d="M14 3.5H7A1.5 1.5 0 0 0 5.5 5v14A1.5 1.5 0 0 0 7 20.5h10a1.5 1.5 0 0 0 1.5-1.5V8z"/>'
     '<path d="M14 3.5V8h4.5M9 13h6M9 16.5h4"/>'),
    ("sort-order", "Sort order", 18, D1, '<path d="M7 4v16M3.5 16.5 7 20l3.5-3.5M13 6h8M13 12h6M13 18h4"/>'),
    ("date-refuge", "Opens on a date", 20, D1,
     '<rect x="3.5" y="5" width="17" height="15" rx="2"/><path d="M3.5 10h17M8 3v4M16 3v4"/>'),
    ("wait-refuge", "Opens after a wait", 20, D1,
     '<circle cx="12" cy="13.5" r="7.5"/><path d="M12 13.5V9.5M10 2.5h4M12 2.5V6"/>'),
    ("open-lock", "Open lock", 24, V3,
     '<rect x="5" y="11" width="14" height="9.5" rx="2"/><path d="M8 11V7.6a4 4 0 0 1 7.7-1.5"/>'),
)


def icons():
    line = (f' fill="none" stroke="{INK}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"')
    for key, name, size, board, body in ICONS:
        yield (f"icon-{key}", f"Icon: {name}", True, board + " (inline svg)",
               svg(size, size, body, root=line).replace(f'viewBox="0 0 {size} {size}"', 'viewBox="0 0 24 24"'))
    dots = "".join(f'<circle cx="{x}" cy="{y}" r="2"/>' for y in (3, 11, 19) for x in (3, 11))
    yield ("icon-drag-grip", "Icon: Drag grip", True, D1 + " (inline svg)",
           svg(14, 22, dots, root=f' fill="{INK}"'))


GROUPS = (("Variants", "variants", variants), ("Panels", "panels", panels),
          ("Status marks", "status-marks", marks), ("Progress", "progress", progress),
          ("Line icons", "line-icons", icons))


def main():
    idx = Index()
    made = 0
    raw, out = TMP / "_board_in.svg", TMP / "_board_out.svg"
    try:
        for group, folder, pieces in GROUPS:
            for ident, name, recolor, source, drawing in pieces():
                if "<text" in drawing:
                    raw.write_text(drawing, encoding="utf-8")
                    svg_text_to_path.run(font_args() + [str(raw), str(out)])
                    drawing = out.read_text(encoding="utf-8")
                file = f"art/{folder}/{ident}.svg"
                (LIB / file).parent.mkdir(parents=True, exist_ok=True)
                (LIB / file).write_text(drawing, encoding="utf-8")
                idx.add(ident, name, "art", group, source, file, recolor=recolor,
                        thumb=make_thumb(file, ident))
                made += 1
    finally:
        raw.unlink(missing_ok=True)
        out.unlink(missing_ok=True)
    idx.save()
    print(made, "pieces,", len(idx.items), "entries")


if __name__ == "__main__":
    main()
