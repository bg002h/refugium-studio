#!/usr/bin/env python3
"""The artwork taken out of the design boards (recon A1 to A12), and the font
argument of svg_text_to_path.py. Run: python3 test_board_art.py"""
import json
import re
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
LIB = TOOLS.parent
sys.path.insert(0, str(TOOLS))
import svg_text_to_path  # noqa: E402

FONTS = LIB.parent.parent / "crates/mr-gui-ui/ui/fonts"
# The sans file under whichever of its two names this tree has.
FONT = next((FONTS / n for n in ("RefugiumSans-600.ttf", "IBMPlexSans-600.ttf")
             if (FONTS / n).is_file()), FONTS / "IBMPlexSans-600.ttf")

# group -> (recolourable ids, ids with colours of their own)
WANT = {
    "Variants": (["stack-icon"], ["stack-shelves", "count-chip", "stack-card-two-shelves"]),
    "Panels": ([], ["popup-card-pointed"]),
    "Status marks": ([], ["rail-mark-open", "rail-mark-funded", "rail-mark-empty", "rail-mark-deposit-today",
                          "tag-open-to-heir", "tag-move-soon", "tag-refresh-soon", "tag-funded", "tag-empty"]),
    "Progress": ([], ["balance-bar-ice", "balance-bar-amber", "wait-lane-ice", "wait-lane-amber",
                      "cell-dial-numeral", "cell-dial-numeral-waiting"]),
    "Line icons": (["icon-nav-dashboard", "icon-nav-signers", "icon-nav-node", "icon-nav-settings",
                    "icon-receive", "icon-send", "icon-recheck", "icon-how-it-works", "icon-copy",
                    "icon-psbt-file", "icon-sort-order", "icon-drag-grip", "icon-date-refuge",
                    "icon-wait-refuge", "icon-open-lock"], []),
}
# Already in the library under another id.
DOUBLES = ["icon-nav-plates", "cell-dial-origin-shield"]


def index():
    return {e["id"]: e for e in json.loads((LIB / "index.json").read_text())}


class BoardArt(unittest.TestCase):
    def test_every_piece_is_in_the_list(self):
        have = index()
        got, want = {}, {}
        for group, (one, many) in WANT.items():
            for ids, recolor in ((one, True), (many, False)):
                for i in ids:
                    want[i] = (group, "art", recolor, True, True)
                    e = have.get(i)
                    if e:
                        got[i] = (e["group"], e["kind"], e["recolor"],
                                  (LIB / e["file"]).is_file(), (LIB / e["thumb"]).is_file())
        self.assertEqual(len(want), 35)
        self.assertEqual(got, want)

    def test_no_piece_is_in_twice(self):
        have = index()
        self.assertEqual([i for i in DOUBLES if i in have], [])
        self.assertIn("icon-plates", have)
        self.assertIn("mark-origin", have)

    def test_a_recolourable_piece_has_one_colour(self):
        have = index()
        for group, (one, _) in WANT.items():
            for i in one:
                self.assertIn(i, have)
                svg = (LIB / have[i]["file"]).read_text()
                paints = set(re.findall(r'(?:fill|stroke)="([^"]*)"', svg)) - {"none"}
                self.assertEqual(len(paints), 1, f"{i}: {paints}")

    def test_the_font_file_is_an_argument(self):
        svg = ('<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20" viewBox="0 0 40 20">'
               '<text x="2" y="15" font-family="Refugium Sans" font-weight="600" font-size="12">Ab</text></svg>')
        with tempfile.TemporaryDirectory(dir=LIB.parent.parent) as d:
            d = Path(d)
            (d / "in.svg").write_text(svg)
            out = []
            for name in ("RefugiumSans-600.ttf", "IBMPlexSans-600.ttf"):
                shutil.copy(FONT, d / name)
                svg_text_to_path.run(["--font", f"Refugium Sans:600={d / name}",
                                      str(d / "in.svg"), str(d / "out.svg")])
                out.append((d / "out.svg").read_text())
            self.assertIn("<path d=\"M", out[0])
            self.assertNotIn("<text", out[0])
            self.assertEqual(out[0], out[1])


if __name__ == "__main__":
    unittest.main()
