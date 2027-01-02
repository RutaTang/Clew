#!/usr/bin/env python3
"""The README's drawings (assets/readme/*.svg), each for GitHub's light theme
and for its dark one: the languages Clew supports, as blocks of a logo over a
name (languages*.svg), and, in every language the README is in, the download
buttons, one for each system (download-macos*.svg, download-windows*.svg,
download-linux*.svg), and the note that Clew edits nothing (note*.svg, with a
narrower one for phones).

The README asks for the dark one where the reader's system is dark, and the
page may be light all the same: GitHub has a theme of its own, which may be a
light one at night. So each stands on a ground of its own, never pale ink on
a white page, and follows the page where the browser can tell it (`Colours`).

To make the languages again, and, with a folder of fonts, the others:

    python3 scripts/readme-drawings.py [/folder/with/fonts]

Needs fontTools and HarfBuzz's `hb-shape`, and, for the languages Inter has no
letters for, a bold face of each (`FACES`; .otf or .ttf) in the
folder named.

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
from itertools import groupby
from pathlib import Path

from fontTools.pens.boundsPen import BoundsPen
from fontTools.pens.recordingPen import DecomposingRecordingPen
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.svgLib.path import parse_path
from fontTools.ttLib import TTFont

ASSETS = Path(__file__).resolve().parent.parent / "assets"

# The open fonts with the letters Inter does not have, by what they are for:
# the first of each that is in the folder named is used.
FACES = {
    "Simplified": ("NotoSansSC-Bold", "FandolHei-Bold"),
    "Traditional": ("NotoSansTC-Bold", "NotoSansJP-Bold"),
    "Japanese": ("NotoSansJP-Bold",),
    "Korean": ("NotoSansKR-Bold", "NanumGothic-Bold"),
}
# Each README's suffix, what its button says, that a system is one to come, as
# its picture is read out and as the ribbon over its corner has room to say it,
# and the letters they need besides Inter's.
BUTTONS = [
    ("", "Download for macOS", "Coming Soon", "SOON", None),
    (".zh-CN", "下载 macOS 版", "即将推出", "即将推出", "Simplified"),
    (".zh-Hant", "下載 macOS 版", "即將推出", "即將推出", "Traditional"),
    (".fr", "Télécharger pour macOS", "Bientôt", "BIENTÔT", None),
    (".ko", "macOS용 다운로드", "출시 예정", "출시 예정", "Korean"),
    (".ja", "macOS 版をダウンロード", "近日公開", "近日公開", "Japanese"),
]
# The suffix of each theme's file, the button's colour and its words'.
THEMES = [("", "#1d1d1f", "#fff"), (".dark", "#f5f5f7", "#1d1d1f")]
# The same for a system to come: an outline, as there is nothing to press, the
# colour of its name and of the ribbon over its corner, and that of the
# ribbon's words and of the ground in the outline: GitHub's page in that theme,
# so that on its own page the ground is not seen.
SOON = [("", "#d1d9e0", "#1f2328", "#fff"), (".dark", "#3d444d", "#f0f6fc", "#0d1117")]

HEIGHT = 48
SIZE = 17
PAD = 26
GAP = 10
# The marks in the icon font, and how tall each is drawn to read as large as
# the others.
APPLE, APPLE_HEIGHT = 0xF179, 21
COMING = [("windows", "Windows", 0xE62A, 17), ("linux", "Linux", 0xE712, 21)]
# In a button to come: the room before the mark, how large the name is, and the
# room the ribbon has after it.
BEFORE, NAMED, BESIDE = 22, 16, 38
# The ribbon across its top right corner, as Flutter's banner lies across a
# window's: how broad it is, how far its middle is from the middle of the
# button's round end, and how large its words are and how long, at most.
BROAD, AWAY = 12, 12
RIBBON_SIZE, RIBBON_LONG = 8.5, 31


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


class Colours:
    """The colours of a drawing in one theme (`theme` is its file's suffix),
    which are its shapes' own attributes, and what they are in the other one,
    as a style for a page that turns out to be in that.

    Chrome and Firefox tell a picture the theme of the page it is on. Safari
    tells it the system's, which is what the README has gone by already: there
    the style could only undo a right choice, so it is kept from Safari, by a
    font no other browser knows. Clew's own Markdown view reads no such rules,
    and goes by the file."""

    def __init__(self, theme):
        self.dark, self.rules = bool(theme), []

    def __call__(self, **kinds):
        """The attributes of a shape whose `fill`, `stroke` or both are these
        in the light theme and in the dark one."""
        ours = " ".join(f'{kind}="{pair[self.dark]}"' for kind, pair in kinds.items())
        theirs = ";".join(f"{kind}:{pair[not self.dark]}" for kind, pair in kinds.items() if pair[0] != pair[1])
        if not theirs:
            return ours
        if theirs not in self.rules:
            self.rules.append(theirs)
        return f'class="c{self.rules.index(theirs)}" {ours}'

    def style(self):
        """The line that goes before the shapes."""
        rules = "".join(f".c{n}{{{rule}}}" for n, rule in enumerate(self.rules))
        other = "light" if self.dark else "dark"
        return (
            "  <style>@supports not (font:-apple-system-body)"
            f"{{@media(prefers-color-scheme:{other}){{{rules}}}}}</style>\n"
        )

# The note that Clew edits nothing, in the languages of `BUTTONS` and in their
# order: what it says, and the steps under it.
NOTES = [
    (
        "Clew is not designed to be another editor or IDE, so we intentionally disable direct editing in Clew. "
        "Instead, the workflow is as follows:",
        "Use your coding agent to write code.",
        "Clew automatically detects any changes.",
        "Use Clew to understand the codebase.",
    ),
    (
        "Clew 并非设计为另一个编辑器或 IDE，因此我们有意禁用了在 Clew 中直接编辑的功能。工作流程如下：",
        "用你的编程智能体编写代码。",
        "Clew 自动检测所有更改。",
        "用 Clew 理解代码库。",
    ),
    (
        "Clew 並非設計為另一個編輯器或 IDE，因此我們刻意停用了在 Clew 中直接編輯的功能。工作流程如下：",
        "用你的 AI 代理程式撰寫程式碼。",
        "Clew 自動偵測所有變更。",
        "用 Clew 理解程式碼庫。",
    ),
    (
        "Clew n’est pas conçu pour être un éditeur ou un IDE de plus, nous avons donc volontairement désactivé la "
        "modification directe dans Clew. Voici plutôt comment travailler :",
        "Utilisez votre agent de code pour écrire le code.",
        "Clew détecte automatiquement tous les changements.",
        "Utilisez Clew pour comprendre la base de code.",
    ),
    (
        "Clew는 또 하나의 편집기나 IDE로 설계된 것이 아니므로, Clew 안에서의 직접 편집을 의도적으로 막아 두었습니다. "
        "대신 작업 흐름은 다음과 같습니다.",
        "코딩 에이전트로 코드를 작성합니다.",
        "Clew가 모든 변경을 자동으로 감지합니다.",
        "Clew로 코드베이스를 이해합니다.",
    ),
    (
        "Clew はもう一つのエディタや IDE として設計されたものではないので、Clew の中での直接編集は意図的に無効にしています。"
        "代わりに、ワークフローは次のとおりです。",
        "コーディングエージェントでコードを書きます。",
        "Clew がすべての変更を自動的に検知します。",
        "Clew を使ってコードベースを理解します。",
    ),
]
# Each theme's box for it: its ground, its edge, its mark and its words.
CALLED = [("", "#eef6ff", "#b6d7ff", "#0969da", "#1f2328"), (".dark", "#121d2f", "#24456e", "#4493f8", "#f0f6fc")]
# The box as it is on a computer and, narrower, on a phone, where the wide one's
# words would be too small to read: its width, its words' size and their lines'
# height, the room at its sides and over and under its words, and its mark's size
# and the room after it.
WIDE = (WIDTH, 19, 29, 26, 22, 30, 20)
NARROW = (400, 15.5, 23.5, 16, 16, 22, 12)
# An i in a ring, as strokes on a grid of 24.
INFO = "M21 12a9 9 0 1 1-18 0a9 9 0 0 1 18 0zM12 11.200v5M12 7.700v.01"
# What may not begin a line.
TRAILS = "，。、！？；：）」』》ーぁぃぅぇぉっゃゅょァィゥェォッャュョ,.!?;:)"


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
    themes, grounds, edges, inks = zip(*BLOCKS)
    for theme in themes:
        colours = Colours(theme)
        body = ""
        for n, (name, code, size, tones, under) in enumerate(LANGUAGES):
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
            for which, *pair in tones:
                if which == REST:
                    chosen = parts[1:]
                else:
                    chosen = parts if which is None else [parts[i] for i in which]
                pair = [{INK: ink, "kotlin": "url(#kotlin)"}.get(tone, tone) for tone, ink in zip(pair, inks)]
                mark += f'<path {colours(fill=pair)} d="{drawn(chosen, matrix)}"/>'
            _, end = inter.set(name, 0, 0, NAME_SIZE)
            word, _ = inter.set(name, middle - end / 2, top + NAME_AT, NAME_SIZE)
            body += (
                f'  <rect x="{short(left + 0.5)}" y="{top + 0.5}" width="{short(BLOCK - 1)}" '
                f'height="{TALL - 1}" rx="12" {colours(fill=grounds, stroke=edges)}/>\n'
                f'  {mark}<path {colours(fill=inks)} d="{word}"/>\n'
            )
        out = ASSETS / "readme" / f"languages{theme}.svg"
        out.write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{WIDTH}" height="{height}" '
            f'viewBox="0 0 {WIDTH} {height}" role="img" aria-label="{said}">\n'
            f"  <title>{said}</title>\n"
            '  <linearGradient id="kotlin" x1="1" y1="0" x2="0" y2="1">'
            '<stop offset="0" stop-color="#e44857"/><stop offset=".47" stop-color="#c711e1"/>'
            '<stop offset="1" stop-color="#7f52ff"/></linearGradient>\n'
            f"{colours.style()}{body}</svg>\n",
            encoding="utf-8",
        )
        print(out.name, f"{WIDTH}x{height}", out.stat().st_size)


def main():
    icons = Face(ASSETS / "SymbolsNerdFontMono-Regular.ttf")
    languages(icons)
    if len(sys.argv) > 1:
        buttons(icons, Path(sys.argv[1]))
        note(Path(sys.argv[1]))


def letters(needs, folder):
    """The face with the letters a language `needs` besides Inter's, if any."""
    if not needs:
        return None
    tried = [folder / (name + end) for name in FACES[needs] for end in (".otf", ".ttf")]
    found = next((path for path in tried if path.is_file()), None)
    if not found:
        sys.exit(f"none of {FACES[needs]} is in the folder named; see the top of this script")
    return Face(found)


def words(inter, text, other, x, size, middle=HEIGHT / 2):
    """`text` from `x` on, about the height `middle`: its capitals, or, in
    a script with none, the whole of it, as each font has its letters at a
    height of its own."""
    baseline = middle + inter.font["OS/2"].sCapHeight / inter.upm * size / 2
    if not any(ord(char) in inter.cmap for char in text if char != " "):
        bounds = BoundsPen(None)
        parse_path(other.set(text, 0, 0, size)[0], bounds)
        baseline = middle - (bounds.bounds[1] + bounds.bounds[3]) / 2
    path = ""
    for ours, run in runs(text, inter):
        drawn, x = (inter if ours else other).set(run, x, baseline, size)
        path += drawn
    return path, x


def pieces(text):
    """`text` cut where a line may end: at its spaces, between any two letters
    of Chinese, and, in Japanese, where a word most likely begins: after
    hiragana or a mark, and before anything but hiragana."""
    japanese = any("\u3040" < char < "\u3097" for char in text)
    cut = []
    for char in text:
        last = cut[-1][-1] if cut else " "
        if char in TRAILS or char == " ":
            begins = False
        elif japanese:
            begins = not "\u3040" < char < "\u3097" and (last in " 、。" or "\u3040" < last < "\u3097")
        else:
            begins = last == " " or "\u3000" <= char <= "\u9fff" or "\u3000" <= last <= "\u9fff"
        if begins or not cut:
            cut.append(char)
        else:
            cut[-1] += char
    return cut


def lines(text, room, long):
    """`text` in lines no longer than `room`, as many as it needs and as even
    as a last one of a word or two asks for. `long` measures a piece."""
    sizes = [(piece, long(piece)) for piece in pieces(text)]

    def within(room):
        set_, at = [""], 0
        for piece, size in sizes:
            bare = size - (long(" ") if piece.endswith(" ") else 0)
            if set_[-1] and at + bare > room:
                set_.append("")
                at = 0
            set_[-1] += piece
            at += size
        return [line.rstrip() for line in set_]

    best = within(room)
    while len(best) > 1 and long(best[-1]) < room / 4:
        room -= 4
        if len(tried := within(room)) > len(best):
            break
        best = tried
    return best


def note(folder):
    """The note that Clew edits nothing, as a box with its words in it: for a
    computer in each theme, and for a phone in one that follows the theme."""
    inter = Face(ASSETS / "fonts" / "Inter-SemiBold.otf")
    for (language, *_, needs), (text, *steps) in zip(BUTTONS, NOTES):
        whole = " ".join([text] + [f"{n}. {step}" for n, step in enumerate(steps, 1)])
        other = letters(needs, folder)
        # FandolHei's own marks are thin in its bold face too.
        marks = letters("Japanese", folder) if needs == "Simplified" else other

        def face(char):
            return inter if ord(char) in inter.cmap else marks if char in TRAILS else other

        def long(piece, size=1):
            """How long `piece` is, near enough to cut a line by."""
            of = ((face(char), ord(char)) for char in piece)
            return sum(f.font["hmtx"][f.cmap[code]][0] / f.upm for f, code in of) * size

        for wide, size, leading, side, over, mark, after in (WIDE, NARROW):
            left = side + mark + after
            room = wide - left - side

            def cut(text, room):
                return lines(text, room, lambda piece: long(piece, size))

            # Each line: how far down it is, from where on, and what it says.
            top, said = over, []
            for line in cut(text, room):
                said.append((top, left, line))
                top += leading
            top += leading * 0.3
            # The steps' numbers end at one place, and their words begin at one.
            number = max(long(f"{n}.", size) for n in range(1, len(steps) + 1))
            indent = number + size * 0.5
            for n, step in enumerate(steps, 1):
                said.append((top, left + number - long(f"{n}.", size), f"{n}."))
                for line in cut(step, room - indent):
                    said.append((top, left + indent, line))
                    top += leading
            height = round(top + over)
            path = ""
            for top, x, line in said:
                # About one middle in every script: that of Inter's capitals.
                baseline = top + leading / 2 + inter.font["OS/2"].sCapHeight / inter.upm * size / 2
                for of, run in groupby(line, face):
                    drawn, x = of.set("".join(run), x, baseline, size)
                    path += drawn
            # The mark goes with the first line.
            at = over + (leading - mark) / 2
            scale = mark / 24

            def box(ground, blue, ink):
                return (
                    f'  <rect x=".5" y=".5" width="{wide - 1}" height="{height - 1}" rx="12" {ground}/>\n'
                    f'  <path transform="translate({side} {short(at)}) scale({short(scale)})" fill="none" '
                    f'stroke-width="2" stroke-linecap="round" stroke-linejoin="round" {blue} d="{INFO}"/>\n'
                    f'  <path {ink} d="{path}"/>\n'
                )

            if wide == WIDTH:
                themes, grounds, edges, blues, inks = zip(*CALLED)
                made = []
                for theme in themes:
                    colours = Colours(theme)
                    body = box(colours(fill=grounds, stroke=edges), colours(stroke=blues), colours(fill=inks))
                    made.append((theme, wide, colours.style() + body))
            else:
                rules = [f".g{{fill:{g};stroke:{e}}}.b{{stroke:{b}}}.i{{fill:{i}}}" for _, g, e, b, i in CALLED]
                style = f"  <style>{rules[0]}@media(prefers-color-scheme:dark){{{rules[1]}}}</style>\n"
                # Larger than it is drawn for, to fill a phone held sideways too.
                made = [(".small", 560, style + box('class="g"', 'class="b"', 'class="i"'))]
            for suffix, shown, body in made:
                out = ASSETS / "readme" / f"note{language}{suffix}.svg"
                out.write_text(
                    f'<svg xmlns="http://www.w3.org/2000/svg" width="{shown}" height="{short(height * shown / wide)}" '
                    f'viewBox="0 0 {wide} {height}" role="img" aria-label="{whole}">\n'
                    f"  <title>{whole}</title>\n{body}</svg>\n",
                    encoding="utf-8",
                )
                print(out.name, f"{wide}x{height}", out.stat().st_size)


def buttons(icons, folder):
    """The download buttons, one for each system per language the README is
    in: macOS's, and those to come."""
    inter = Face(ASSETS / "fonts" / "Inter-SemiBold.otf")

    def mark(code, tall, at=PAD, above=0.0):
        """A system's mark from `at` on, `above` the button's middle, and
        where it ends."""
        bounds = BoundsPen(icons.glyphs)
        icons.glyphs[icons.cmap[code]].draw(bounds)
        left, bottom, right, top = bounds.bounds
        scale = tall / (top - bottom)
        foot = HEIGHT / 2 - above + tall / 2
        path = icons.outline(icons.cmap[code], scale, at - left * scale, foot + bottom * scale)
        return path, at + (right - left) * scale

    def save(name, said, width, colours, shapes):
        out = ASSETS / "readme" / name
        out.write_text(
            f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{HEIGHT}" '
            f'viewBox="0 0 {width} {HEIGHT}" role="img" aria-label="{said}">\n'
            f"  <title>{said}</title>\n{colours.style()}" + "".join(f"  {shape}\n" for shape in shapes) + "</svg>\n",
            encoding="utf-8",
        )
        print(out.name, width, out.stat().st_size)

    for language, text, soon, ribbon, needs in BUTTONS:
        other = letters(needs, folder)
        # A little above the middle: the leaf is light, and the fruit under it
        # is what the eye centres.
        apple, x = mark(APPLE, APPLE_HEIGHT, above=0.8)
        said, x = words(inter, text, other, x + GAP, SIZE)
        width = round(x + PAD + 2)
        themes, grounds, inks = zip(*THEMES)
        for theme in themes:
            colours = Colours(theme)
            save(
                f"download-macos{language}{theme}.svg",
                text,
                width,
                colours,
                [
                    f'<rect width="{width}" height="{HEIGHT}" rx="{HEIGHT // 2}" {colours(fill=grounds)}/>',
                    f'<path {colours(fill=inks)} d="{apple}{said}"/>',
                ],
            )

        # The ribbon's words, about its middle.
        long = words(inter, ribbon, other, 0, RIBBON_SIZE, 0)[1]
        size = min(RIBBON_SIZE, RIBBON_SIZE * RIBBON_LONG / long)
        long = words(inter, ribbon, other, 0, size, 0)[1]
        over, _ = words(inter, ribbon, other, -long / 2, size, 0)
        # Those to come are all as wide as the widest.
        drawn = []
        for system, name, code, tall in COMING:
            logo, x = mark(code, tall, BEFORE)
            said, x = words(inter, name, other, x + GAP, NAMED)
            drawn.append((system, name, logo + said, x))
        width = round(max(x for *_, x in drawn) + BESIDE)
        aside = AWAY * math.sqrt(0.5)
        middle = f"{short(width - HEIGHT / 2 + aside)} {short(HEIGHT / 2 - aside)}"
        themes, edges, inks, grounds = zip(*SOON)
        for system, name, shape, _ in drawn:
            for theme in themes:
                colours = Colours(theme)
                save(
                    f"download-{system}{language}{theme}.svg",
                    f"{name}: {soon}",
                    width,
                    colours,
                    [
                        f'<clipPath id="button"><rect width="{width}" height="{HEIGHT}" rx="{HEIGHT // 2}"/></clipPath>',
                        f'<rect x=".5" y=".5" width="{width - 1}" height="{HEIGHT - 1}" '
                        f'rx="{short((HEIGHT - 1) / 2)}" {colours(fill=grounds, stroke=edges)}/>',
                        f'<path {colours(fill=inks)} d="{shape}"/>',
                        f'<g clip-path="url(#button)"><g transform="translate({middle}) rotate(45)">'
                        f'<path {colours(fill=inks)} d="M{-HEIGHT} {-BROAD // 2}h{2 * HEIGHT}v{BROAD}h{-2 * HEIGHT}z"/>'
                        f'<path {colours(fill=grounds)} d="{over}"/></g></g>',
                    ],
                )


if __name__ == "__main__":
    main()
