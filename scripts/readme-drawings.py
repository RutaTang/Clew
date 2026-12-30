#!/usr/bin/env python3
"""The README's drawings (assets/readme/*.svg), each for GitHub's light theme
and for its dark one: the languages Clew supports, as blocks of a logo over a
name (languages*.svg), and the download buttons, one per language the README
is in (download-macos*.svg).

To make the languages again, and, with a folder of Noto's fonts, the buttons:

    python3 scripts/readme-drawings.py [/folder/with/noto/fonts]

Needs fontTools and HarfBuzz's `hb-shape`, and, for the buttons in languages
Inter has no letters for, NotoSansSC-Bold, NotoSansKR-Bold and NotoSansJP-Bold
(.otf or .ttf) in the folder named.

The logos are those of the icon font the app ships, whose licenses are in
assets/NERDFONT-LICENSE.md; each is its project's own mark. One the font has
not is drawn here, as the app draws it (Blood's drop, Rattle's R with its
dot). The words are drawn as outlines, not as text: an image on GitHub may load no
font, so text in it came out in whatever face the reader's browser fell back
to.
"""

import json
import math
import subprocess
import sys
from pathlib import Path

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

ASSETS = Path(__file__).resolve().parent.parent / "assets"

# Each README's suffix, what its button says, and the font of the letters
# Inter does not have.
BUTTONS = [
    ("", "Download for macOS", None),
    (".zh-CN", "下载 macOS 版", "NotoSansSC-Bold"),
    (".fr", "Télécharger pour macOS", None),
    (".ko", "macOS용 다운로드", "NotoSansKR-Bold"),
    (".ja", "macOS 版をダウンロード", "NotoSansJP-Bold"),
]
# The suffix of each theme's file, the button's colour and its words'.
THEMES = [("", "#1d1d1f", "#fff"), (".dark", "#f5f5f7", "#1d1d1f")]

HEIGHT = 48
SIZE = 17
PAD = 26
GAP = 10
APPLE = 0xF179
APPLE_HEIGHT = 21


# The blocks of the languages' picture, seven across, in its points: as wide
# as the README's other pictures. A last row with fewer stands in the middle.
WIDTH, ACROSS, BETWEEN = 1000, 7, 15
BLOCK = (WIDTH - (ACROSS - 1) * BETWEEN) / ACROSS
TALL = 124
# The middle of a block's logo, and its name's baseline, from its top.
LOGO_AT, NAME_AT = 48, 101
NAME_SIZE = 18
# How large a logo reads: the side of the square as large as it. A wide or a
# tall one is held to `REACH` the long way.
READS, REACH = 44, 58
# Each theme's block, its edge, the ink of names and of marks with no colour.
BLOCKS = [("", "#f6f8fa", "#d1d9e0", "#1f2328"), (".dark", "#151b23", "#3d444d", "#f0f6fc")]
INK = "ink"
# Every outline of a mark after its first: a badge's letters.
REST = "rest"
def arc(cx, cy, r, start, end):
    """An arc round (cx, cy), from the angle `start` to `end` in degrees, as
    curves: none longer than a quarter turn."""
    pieces = max(1, math.ceil(abs(end - start) / 90))
    steps = []
    for n in range(pieces):
        a = math.radians(start + (end - start) * n / pieces)
        b = math.radians(start + (end - start) * (n + 1) / pieces)
        k = 4 / 3 * math.tan((b - a) / 4) * r
        ax, ay = cx + r * math.cos(a), cy + r * math.sin(a)
        bx, by = cx + r * math.cos(b), cy + r * math.sin(b)
        steps.append(
            (
                "curveTo",
                (
                    (ax - k * math.sin(a), ay + k * math.cos(a)),
                    (bx + k * math.sin(b), by - k * math.cos(b)),
                    (bx, by),
                ),
            )
        )
    return steps


def blood(_face=None):
    """Blood's mark, which the icon font has not: the drop of the language's
    own site and README (anomalyco/blood, MIT) — a round under a small
    rounded tip, joined by the two lines that touch both. As the app draws it
    (`BLOOD_DROP` in src/ui/file_icon.rs)."""
    round, tip, rise = 158, 20, 272.52
    # Where the lines touch each circle, from its middle.
    touch = math.degrees(math.asin((round - tip) / rise))
    first = math.radians(touch)
    return [
        [
            ("moveTo", ((round * math.cos(first), round * math.sin(first)),)),
            *arc(0, 0, round, touch, -180 - touch),
            ("lineTo", ((-tip * math.cos(first), rise + tip * math.sin(first)),)),
            *arc(0, rise, tip, 180 - touch, touch),
            ("closePath", ()),
        ]
    ]


def rattle(face):
    """Rattle's mark, which the icon font has not: the R with its dot on a
    dark tile, the mark of rattlelang.net (the language's own repository has
    none). As the app draws it (`rattle_mark` in src/ui/file_icon.rs): the
    tile, the letter and the dot, in a square of 64, y up."""
    side, corner, k = 64, 14, 0.5523
    c = corner * (1 - k)
    tile = [
        ("moveTo", ((corner, 0),)),
        ("lineTo", ((side - corner, 0),)),
        ("curveTo", ((side - c, 0), (side, c), (side, corner))),
        ("lineTo", ((side, side - corner),)),
        ("curveTo", ((side, side - c), (side - c, side), (side - corner, side))),
        ("lineTo", ((corner, side),)),
        ("curveTo", ((c, side), (0, side - c), (0, side - corner))),
        ("lineTo", ((0, corner),)),
        ("curveTo", ((0, c), (c, 0), (corner, 0))),
        ("closePath", ()),
    ]
    # The letter 28 high, its middle at 29 across, its foot 17 up.
    outlines = face.parts(ord("R"))
    x0, y0, x1, y1 = extent(outlines)
    scale = 28 / (y1 - y0)
    pen = DecomposingRecordingPen(None)
    play(outlines, TransformPen(pen, (scale, 0, 0, scale, 29 - (x0 + x1) / 2 * scale, 17 - y0 * scale)))
    cx, cy, r = 49, 20, 5
    dot = [
        ("moveTo", ((cx + r, cy),)),
        ("curveTo", ((cx + r, cy + k * r), (cx + k * r, cy + r), (cx, cy + r))),
        ("curveTo", ((cx - k * r, cy + r), (cx - r, cy + k * r), (cx - r, cy))),
        ("curveTo", ((cx - r, cy - k * r), (cx - k * r, cy - r), (cx, cy - r))),
        ("curveTo", ((cx + k * r, cy - r), (cx + r, cy - k * r), (cx + r, cy))),
        ("closePath", ()),
    ]
    return [tile, pen.value, dot]


# Each language: its name, its logo in the icon font, how large it is drawn
# beside the others, and its colours: which of the logo's outlines, in what on
# light ground, in what on dark. With a last colour, that is what shows
# through it: the letters cut out of a badge. In place of a logo's number,
# what draws a mark the icon font has not (Blood's drop, Rattle's R with its
# dot), or letters: a language with no mark to draw is a round badge with
# them, as its files are in the app's tree (Dafny).
LANGUAGES = [
    ("Rust", 0xE7A8, 1.06, [(None, INK, INK)], None),
    ("Python", 0xE73C, 1.0, [((0, 1), "#3776ab", "#4b8bc8"), ((2, 3), "#f2bf27", "#ffd43b")], None),
    ("Lean 4", None, 1.0, [(None, INK, INK)], None),
    ("Blood", blood, 0.96, [(None, "#dc1f3a", "#dc1f3a")], None),
    (
        "Rattle",
        rattle,
        0.94,
        [((0,), "#17181c", "#2e3038"), ((1,), "#f0875a", "#f0875a"), ((2,), "#5cc8a8", "#5cc8a8")],
        None,
    ),
    ("TypeScript", 0xE8CA, 0.94, [(None, "#3178c6", "#3178c6")], "#fff"),
    ("JavaScript", 0xE781, 0.94, [(None, "#f7df1e", "#f7df1e")], "#1d1d1f"),
    ("Dart", 0xE798, 1.0, [((0, 1), "#13b9fd", "#13b9fd"), ((2, 3, 4, 5), "#0175c2", "#2a94dd")], None),
    ("Java", 0xE738, 1.06, [((2, 6), "#e76f00", "#f58219"), ((0, 1, 3, 4, 5, 7), "#4c7a9b", "#79a8c9")], None),
    ("Kotlin", 0xE81B, 0.9, [(None, "kotlin", "kotlin")], None),
    ("Swift", 0xE755, 1.0, [(None, "#f05138", "#f05138")], None),
    ("C", 0xE771, 1.02, [(None, "#5c8dbc", "#5c8dbc")], "#fff"),
    ("C++", 0xE7A3, 1.02, [(None, "#00599c", "#1a6fb3")], "#fff"),
    ("C#", 0xE7B2, 1.02, [(None, "#813084", "#9a4b9d")], "#fff"),
    ("Scala", 0xE737, 0.9, [(None, "#dc322f", "#e5504d")], None),
    ("Ruby", 0xE739, 1.0, [(None, "#cc342d", "#e0514a")], None),
    ("Erlang", 0xE7B1, 0.96, [(None, "#a90533", "#d63a64")], None),
    ("Elixir", 0xE62D, 0.96, [(None, "#6e4a7e", "#a87cbd")], None),
    (
        "Haskell",
        0xE777,
        1.0,
        [((0,), "#453a62", "#8375b3"), ((1,), "#5e5086", "#a292d4"), ((2, 3), "#8f4e8b", "#c57fc0")],
        None,
    ),
    ("Zig", 0xE8EF, 1.0, [(None, "#f7a41d", "#f7a41d")], None),
    ("Go", 0xF07D3, 1.0, [(None, "#00add8", "#00add8")], None),
    ("SQL", 0xE706, 0.96, [(None, "#64748b", "#94a3b8")], None),
    ("Dafny", "Df", 0.98, [((0,), "#d9a520", "#e3b341"), (REST, "#1d1d1f", "#1d1d1f")], None),
    ("Solidity", 0xE8A6, 1.0, [(None, INK, INK)], None),
    ("Lua", 0xE826, 1.0, [(None, "#000080", "#6f86e8")], None),
    ("PHP", 0xE73D, 1.06, [(None, "#777bb4", "#777bb4")], "#fff"),
    ("LaTeX", 0xE81F, 1.0, [(None, INK, INK)], None),
    ("Typst", 0xF37F, 0.92, [(None, "#239dad", "#35b2c2")], None),
]


def short(v):
    """A number as an outline has it: two places, and no zeros after."""
    return f"{v:.2f}".rstrip("0").rstrip(".")


def play(parts, pen):
    for part in parts:
        for step, points in part:
            getattr(pen, step)(*points)


def extent(parts):
    pen = BoundsPen(None)
    play(parts, pen)
    return pen.bounds


def drawn(parts, matrix):
    pen = SVGPathPen(None, ntos=short)
    play(parts, TransformPen(pen, matrix))
    return pen.getCommands()


def badge(face, letters):
    """A round badge and, after it, `letters` set in its middle."""
    parts, x = [], 0
    for letter in letters:
        glyph = face.glyphs[face.cmap[ord(letter)]]
        pen = DecomposingRecordingPen(None)
        play(face.parts(ord(letter)), TransformPen(pen, (1, 0, 0, 1, x, 0)))
        parts.append(pen.value)
        x += glyph.width
    x0, y0, x1, y1 = extent(parts)
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    # Round the letters with room to spare, by four arcs.
    r, k = 0.66 * ((x1 - x0) ** 2 + (y1 - y0) ** 2) ** 0.5, 0.5523
    disc = [
        ("moveTo", ((cx + r, cy),)),
        ("curveTo", ((cx + r, cy + k * r), (cx + k * r, cy + r), (cx, cy + r))),
        ("curveTo", ((cx - k * r, cy + r), (cx - r, cy + k * r), (cx - r, cy))),
        ("curveTo", ((cx - r, cy - k * r), (cx - k * r, cy - r), (cx, cy - r))),
        ("curveTo", ((cx + k * r, cy - r), (cx + r, cy - k * r), (cx + r, cy))),
        ("closePath", ()),
    ]
    return [disc, *parts]


def lean(inter):
    """Lean's mark, the one the icon font has not: LEAN with its E turned to
    face back and its A on its head, the signs for "there is" and "for all"."""
    parts, x = [], 0
    # Each letter, which way it faces, and the room after it: less beside the
    # A, whose slopes leave some of their own.
    for letter, across, up, room in [("L", 1, 1, 230), ("E", -1, 1, 90), ("A", 1, -1, 90), ("N", 1, 1, 0)]:
        letter = inter.parts(ord(letter))
        left, bottom, right, top = extent(letter)
        pen = DecomposingRecordingPen(None)
        at = x - left if across > 0 else x + right
        play(letter, TransformPen(pen, (across, 0, 0, up, at, 0 if up > 0 else top + bottom)))
        parts.append(pen.value)
        x += right - left + room
    return parts


class Face:
    """A font's letters as SVG outlines, placed as HarfBuzz sets them."""

    def __init__(self, path):
        self.path = path
        self.font = TTFont(path)
        self.glyphs = self.font.getGlyphSet()
        self.cmap = self.font.getBestCmap()
        self.upm = self.font["head"].unitsPerEm

    def outline(self, glyph, scale, x, y):
        pen = SVGPathPen(self.glyphs, ntos=short)
        self.glyphs[glyph].draw(TransformPen(pen, (scale, 0, 0, -scale, x, y)))
        return pen.getCommands()

    def parts(self, code):
        """The closed outlines a glyph is made of, in the font's order."""
        pen = DecomposingRecordingPen(self.glyphs)
        self.glyphs[self.cmap[code]].draw(pen)
        parts = [[]]
        for step in pen.value:
            parts[-1].append(step)
            if step[0] == "closePath":
                parts.append([])
        return parts[:-1]

    def set(self, text, x, y, size=SIZE):
        shaped = subprocess.run(
            ["hb-shape", "--output-format=json", "--no-glyph-names", str(self.path), text],
            check=True,
            capture_output=True,
            text=True,
        )
        scale, path = size / self.upm, ""
        for g in json.loads(shaped.stdout):
            glyph = self.font.getGlyphName(g["g"])
            path += self.outline(glyph, scale, x + g["dx"] * scale, y - g["dy"] * scale)
            x += g["ax"] * scale
        return path, x


def runs(text, inter):
    """`text` cut where the font changes: (whether Inter has it, the run)."""
    cut = []
    for char in text:
        ours = ord(char) in inter.cmap
        if cut and cut[-1][0] == ours:
            cut[-1][1] += char
        else:
            cut.append([ours, char])
    return cut


def languages(icons):
    """The languages Clew supports, each a block: its logo over its name."""
    inter = Face(ASSETS / "fonts" / "Inter-Medium.otf")
    semi = Face(ASSETS / "fonts" / "Inter-SemiBold.otf")
    rows = -(-len(LANGUAGES) // ACROSS)
    height = rows * TALL + (rows - 1) * BETWEEN
    said = ", ".join(name for name, *_ in LANGUAGES)
    for theme, ground, edge, ink in BLOCKS:
        dark = bool(theme)
        body = ""
        for n, (name, code, size, colours, under) in enumerate(LANGUAGES):
            short_of = ACROSS * rows - len(LANGUAGES) if n // ACROSS == rows - 1 else 0
            left = (n % ACROSS + short_of / 2) * (BLOCK + BETWEEN)
            top = n // ACROSS * (TALL + BETWEEN)
            middle = left + BLOCK / 2
            if isinstance(code, str):
                parts = badge(semi, code)
            elif callable(code):
                parts = code(semi)
            else:
                parts = icons.parts(code) if code else lean(semi)
            x0, y0, x1, y1 = extent(parts)
            wide, high = x1 - x0, y1 - y0
            scale = min(READS * size / (wide * high) ** 0.5, REACH / max(wide, high))
            matrix = (
                scale,
                0,
                0,
                -scale,
                middle - (x0 + x1) / 2 * scale,
                top + LOGO_AT + (y0 + y1) / 2 * scale,
            )
            mark = ""
            if under:
                # What shows through, the badge's shape a little smaller.
                inset = scale * 0.96
                within = (inset, 0, 0, -inset, middle - (x0 + x1) / 2 * inset)
                within += (top + LOGO_AT + (y0 + y1) / 2 * inset,)
                mark += f'<path fill="{under}" d="{drawn(parts[:1], within)}"/>'
            for which, light, night in colours:
                if which == REST:
                    chosen = parts[1:]
                else:
                    chosen = parts if which is None else [parts[i] for i in which]
                colour = night if dark else light
                colour = {INK: ink, "kotlin": "url(#kotlin)"}.get(colour, colour)
                mark += f'<path fill="{colour}" d="{drawn(chosen, matrix)}"/>'
            _, end = inter.set(name, 0, 0, NAME_SIZE)
            word, _ = inter.set(name, middle - end / 2, top + NAME_AT, NAME_SIZE)
            body += (
                f'  <rect x="{short(left + 0.5)}" y="{top + 0.5}" width="{short(BLOCK - 1)}" '
                f'height="{TALL - 1}" rx="12" fill="{ground}" stroke="{edge}"/>\n'
                f'  {mark}<path fill="{ink}" d="{word}"/>\n'
            )
        out = ASSETS / "readme" / f"languages{theme}.svg"
        out.write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" '
            f'viewBox="0 0 {WIDTH} {height}" role="img" aria-label="{said}">\n'
            f"  <title>{said}</title>\n"
            '  <linearGradient id="kotlin" x1="1" y1="0" x2="0" y2="1">'
            '<stop offset="0" stop-color="#e44857"/><stop offset=".47" stop-color="#c711e1"/>'
            '<stop offset="1" stop-color="#7f52ff"/></linearGradient>\n'
            f"{body}</svg>\n",
            encoding="utf-8",
        )
        print(out.name, f"{WIDTH}x{height}", out.stat().st_size)


def main():
    icons = Face(ASSETS / "SymbolsNerdFontMono-Regular.ttf")
    languages(icons)
    if len(sys.argv) > 1:
        buttons(icons, Path(sys.argv[1]))


def buttons(icons, noto):
    """The download buttons, one per language the README is in."""
    inter = Face(ASSETS / "fonts" / "Inter-SemiBold.otf")
    apple = icons.cmap[APPLE]
    bounds = BoundsPen(icons.glyphs)
    icons.glyphs[apple].draw(bounds)
    left, bottom, right, top = bounds.bounds
    scale = APPLE_HEIGHT / (top - bottom)
    # A little above the middle: the leaf is light, and the fruit under it is
    # what the eye centres.
    foot = HEIGHT / 2 - 0.8 + APPLE_HEIGHT / 2
    mark = icons.outline(apple, scale, PAD - left * scale, foot + bottom * scale)
    baseline = HEIGHT / 2 + inter.font["OS/2"].sCapHeight / inter.upm * SIZE / 2

    for language, text, other in BUTTONS:
        if other:
            found = [p for e in (".otf", ".ttf") if (p := noto / (other + e)).is_file()]
            if not found:
                sys.exit(f"{other} is not in the folder named; see the top of this script")
            other = Face(found[0])
        x, words = PAD + (right - left) * scale + GAP, ""
        for ours, run in runs(text, inter):
            path, x = (inter if ours else other).set(run, x, baseline)
            words += path
        width = round(x + PAD + 2)
        for theme, ground, ink in THEMES:
            out = ASSETS / "readme" / f"download-macos{language}{theme}.svg"
            out.write_text(
                f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{HEIGHT}" '
                f'viewBox="0 0 {width} {HEIGHT}" role="img" aria-label="{text}">\n'
                f"  <title>{text}</title>\n"
                f'  <rect width="{width}" height="{HEIGHT}" rx="{HEIGHT // 2}" fill="{ground}"/>\n'
                f'  <path fill="{ink}" d="{mark}{words}"/>\n'
                "</svg>\n",
                encoding="utf-8",
            )
            print(out.name, width, out.stat().st_size)


if __name__ == "__main__":
    main()
