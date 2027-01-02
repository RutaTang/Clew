#!/usr/bin/env python3
"""The README's contributors and its two charts, drawn from what GitHub says of
the project today: contributors.svg, a wall of who has committed;
star-history.svg and download-history.svg, each for GitHub's light theme and
for its dark one. Each chart is drawn on a ground of its own, the theme's
page: where a reader's device asks for dark and the page stays light (or the
other way round), the one shown is still ink on its own ground, never pale
ink on a white page. And where the browser can tell it the page's theme, it
takes that one's colours (`Colours` in readme-drawings.py says which can).

A job draws them every day (.github/workflows/readme-charts.yml), through
readme-charts.sh. To see them without putting them anywhere:

    python3 scripts/readme-community.py /path/to/ComicNeue-Bold.otf /a/folder

Needs fontTools, Pillow and `gh`, signed in; and Comic Neue, the charts'
handwriting (SIL Open Font License; `fonts-comic-neue` on Debian and Ubuntu).

GitHub dates every star, but keeps of the downloads only how many there have
been of each file, so what they were on a day is written down, each time this
runs, in the folder's download-history.json. Its first lines, from before
there was one, are each release's day with the downloads of the releases
before it: what they had been downloaded by then, give or take the late ones.

The words are drawn as outlines, as readme-drawings.py draws them and for the
same reason.
"""

import base64
import datetime
import io
import json
import math
import random
import subprocess
import sys
import urllib.request
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from PIL import Image

REPO = "RutaTang/Clew"

# The wall: how many across, how large each is, and from one to the next.
ACROSS, FACE, STEP = 20, 46, 50
# How many pixels a face has: sharp on a screen of three to a point.
FACE_PIXELS = 3 * FACE

# A chart, in points: two stand side by side in the README, whose page is 830
# wide on GitHub.
WIDTH, HEIGHT = 410, 296
LEFT, RIGHT, TOP, FOOT = 58, 396, 50, 238
# The suffix of each theme's file, its ink, and the ground under it: GitHub's
# page in that theme, so that on its own page the ground is not seen.
THEMES = [("", "#1f2328", "#ffffff"), (".dark", "#e6edf3", "#0d1117")]
# How round the ground's corners are, and how far the words keep from its
# edge.
CORNER, EDGE = 12, 10

Day = datetime.date
Spot = tuple[float, float]


def gh(path: str, *more: str) -> list:
    """What GitHub's API has at `path`, every page of it."""
    out = subprocess.run(
        ["gh", "api", "--paginate", "--slurp", *more, path],
        check=True,
        capture_output=True,
        text=True,
    )
    return [item for page in json.loads(out.stdout) for item in page]


def day(stamp: str) -> Day:
    return Day.fromisoformat(stamp[:10])


def short(v: float) -> str:
    return f"{v:.1f}".rstrip("0").rstrip(".")


class Hand:
    """A font's letters as outlines."""

    def __init__(self, path: str) -> None:
        self.font = TTFont(path)
        self.glyphs = self.font.getGlyphSet()
        self.cmap = self.font.getBestCmap()
        self.upm = self.font["head"].unitsPerEm

    def width(self, text: str, size: float) -> float:
        return sum(self.glyphs[self.cmap[ord(c)]].width for c in text) * size / self.upm

    def write(self, text: str, x: float, y: float, size: float, anchor: float = 0.0) -> str:
        """`text` with its baseline at `y`, `x` at `anchor` of its width."""
        scale, path = size / self.upm, ""
        x -= self.width(text, size) * anchor
        for c in text:
            glyph = self.glyphs[self.cmap[ord(c)]]
            pen = SVGPathPen(self.glyphs, ntos=short)
            glyph.draw(TransformPen(pen, (scale, 0, 0, -scale, x, y)))
            path += pen.getCommands()
            x += glyph.width * scale
        return path


def face(url: str, pixels: int) -> str:
    """The picture at `url`, square and small, as what an SVG embeds."""
    with urllib.request.urlopen(f"{url}&s={2 * pixels}", timeout=60) as got:
        picture = Image.open(io.BytesIO(got.read())).convert("RGBA")
    # On white, as GitHub shows one with nothing behind it.
    ground = Image.new("RGBA", picture.size, "white")
    ground.alpha_composite(picture)
    small = ground.convert("RGB").resize((pixels, pixels), Image.LANCZOS)
    out = io.BytesIO()
    small.save(out, "JPEG", quality=90)
    return "data:image/jpeg;base64," + base64.b64encode(out.getvalue()).decode()


def round_face(n: int, name: str, data: str, x: float, y: float, size: float) -> str:
    """A face in a circle, whole inside its place, with a thin rim: a white
    one has an edge on a white page."""
    r, cx, cy = size / 2, x + size / 2, y + size / 2
    return (
        f'  <clipPath id="face{n}"><circle cx="{short(cx)}" cy="{short(cy)}" r="{short(r)}"/></clipPath>\n'
        f'  <image x="{short(x)}" y="{short(y)}" width="{short(size)}" height="{short(size)}" '
        f'clip-path="url(#face{n})" href="{data}"><title>{name}</title></image>\n'
        f'  <circle cx="{short(cx)}" cy="{short(cy)}" r="{short(r - 0.5)}" fill="none" '
        'stroke="#7f7f7f" stroke-opacity=".35"/>\n'
    )


def save(out: Path, name: str, width: int, height: int, said: str, body: str) -> None:
    (out / name).write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" '
        f'viewBox="0 0 {width} {height}" role="img" aria-label="{said}">\n'
        f"  <title>{said}</title>\n{body}</svg>\n",
        encoding="utf-8",
    )
    print(name, f"{width}x{height}", (out / name).stat().st_size)


def wall(out: Path, people: list[dict]) -> None:
    """Everyone who has committed, the most first."""
    body = ""
    for n, person in enumerate(people):
        x, y = n % ACROSS * STEP, n // ACROSS * STEP
        picture = face(person["avatar_url"], FACE_PIXELS)
        body += round_face(n, person["login"], picture, x, y, FACE)
    across, down = min(len(people), ACROSS), math.ceil(len(people) / ACROSS)
    gap = STEP - FACE
    save(out, "contributors.svg", across * STEP - gap, down * STEP - gap, "Contributors", body)


def smooth(points: list[Spot]) -> list[Spot]:
    """A curve through `points`, which never falls between two of them where
    they do not (Fritsch and Carlson's monotone cubic)."""
    points = [p for i, p in enumerate(points) if i == 0 or p[0] - points[i - 1][0] > 0.01]
    if len(points) < 3:
        return points
    slopes = [(b[1] - a[1]) / (b[0] - a[0]) for a, b in zip(points, points[1:])]
    tangents = [slopes[0]]
    for before, after in zip(slopes, slopes[1:]):
        tangents.append(0.0 if before * after <= 0 else 2 * before * after / (before + after))
    tangents.append(slopes[-1])
    curve = []
    for i, (a, b) in enumerate(zip(points, points[1:])):
        wide = b[0] - a[0]
        steps = max(2, math.ceil(math.dist(a, b) / 3))
        for k in range(steps):
            t = k / steps
            curve.append(
                (
                    a[0] + wide * t,
                    a[1] * (1 + 2 * t) * (1 - t) ** 2
                    + wide * tangents[i] * t * (1 - t) ** 2
                    + b[1] * t * t * (3 - 2 * t)
                    + wide * tangents[i + 1] * t * t * (t - 1),
                )
            )
    return [*curve, points[-1]]


def by_hand(points: list[Spot], seed: int, shake: float = 0.9) -> str:
    """The line through `points` as a hand draws it: the same each time for
    one `seed`."""
    chance = random.Random(seed)
    waves = [(chance.uniform(0.05, 0.28), chance.uniform(0, math.tau)) for _ in range(4)]
    path, gone = "", 0.0
    for a, b in zip(points, points[1:]):
        long = math.dist(a, b)
        if long == 0:
            continue
        steps = max(1, math.ceil(long / 4))
        across = (-(b[1] - a[1]) / long, (b[0] - a[0]) / long)
        for k in range(steps):
            at = long * k / steps
            off = shake * sum(math.sin((gone + at) * f + p) for f, p in waves) / 2
            x = a[0] + (b[0] - a[0]) * k / steps + across[0] * off
            y = a[1] + (b[1] - a[1]) * k / steps + across[1] * off
            path += f"{'L' if path else 'M'}{short(x)} {short(y)}"
        gone += long
    return path + f"L{short(points[-1][0])} {short(points[-1][1])}"


def counts(most: int) -> list[int]:
    """The numbers up the side: round ones, up to five of them."""
    step = 1
    while most / step > 5:
        step = {"1": 2, "2": 5, "5": 10}[str(step)[0]] * 10 ** (len(str(step)) - 1)
    return list(range(step, most + 1, step))


def said_short(n: int) -> str:
    return f"{n / 1000:.1f}".rstrip("0").rstrip(".") + "K" if n >= 1000 else str(n)


def months(first: Day, last: Day) -> list[tuple[Day, str]]:
    """The months along the foot, and the years where they turn: as many as
    have room."""
    starts = [
        Day(y, m, 1)
        for y in range(first.year, last.year + 1)
        for m in range(1, 13)
        if first < Day(y, m, 1) <= last
    ]
    every = next(n for n in (1, 2, 3, 6, 12, 24, 60, 120) if len(starts) / n <= 6)
    kept = [d for d in starts if ((d.year * 12) + d.month - 1) % every == 0]
    return [(d, str(d.year) if d.month == 1 else d.strftime("%B")) for d in kept]


def chart(
    out: Path,
    hand: Hand,
    name: str,
    title: str,
    side: str,
    colour: str,
    owner: str,
    days: list[tuple[Day, int]],
) -> None:
    """What `days` counts, over time, as if drawn by hand."""
    first, last, most = days[0][0], days[-1][0], max(1, *(n for _, n in days))
    span = max(1, (last - first).days)
    across = lambda d: LEFT + (RIGHT - LEFT) * (d - first).days / span
    up = lambda n: FOOT - (FOOT - TOP) * n / most
    # One point a day: the day's last.
    line = smooth([(across(d), up(n)) for d, n in dict(days).items()])

    wide = hand.width(title, 20)
    start = (WIDTH - wide - 28) / 2
    words = hand.write(title, start + 28, 31, 20)
    for d, month in months(first, last):
        # One begun just now has no room for its name yet.
        if across(d) + hand.width(month, 12) / 2 <= WIDTH - EDGE:
            words += hand.write(month, across(d), FOOT + 19, 12, 0.5)
    for n in counts(most):
        words += hand.write(said_short(n), LEFT - 8, up(n) + 4, 12, 1.0)
    words += hand.write("Date", (LEFT + RIGHT) / 2, FOOT + 43, 13, 0.5)
    upright = hand.write(side, -(TOP + FOOT) / 2, 20, 13, 0.5)

    box = hand.width(REPO, 13) + 36
    x, y = LEFT + 9, TOP + 4
    # A box with round corners, its line begun and ended along the top.
    turn = [(5 - 5 * math.cos(a), 5 - 5 * math.sin(a)) for a in (0, math.pi / 6, math.pi / 3, math.pi / 2)]
    corners = [(x + a, y + b) for a, b in turn]
    corners += [(x + box - a, y + b) for a, b in reversed(turn)]
    corners += [(x + box - a, y + 26 - b) for a, b in turn]
    corners += [(x + a, y + 26 - b) for a, b in reversed(turn)]
    said = f"{title}: {days[-1][1]:,} by {last:%B} {last.day}, {last.year}"
    for (theme, ink, ground), (_, ink_there, ground_there) in zip(THEMES, reversed(THEMES)):
        rules = f".g{{fill:{ground_there}}}.i{{fill:{ink_there}}}.l{{stroke:{ink_there}}}"
        body = (
            "  <style>@supports not (font:-apple-system-body)"
            f"{{@media(prefers-color-scheme:{'light' if theme else 'dark'}){{{rules}}}}}</style>\n"
            f'  <rect class="g" width="{WIDTH}" height="{HEIGHT}" rx="{CORNER}" fill="{ground}"/>\n'
        )
        body += round_face(0, REPO, owner, start, 14, 21)
        pen = f'class="l" fill="none" stroke="{ink}" stroke-width="2.4" stroke-linecap="round"'
        body += f'  <path {pen} d="{by_hand([(LEFT, TOP), (LEFT, FOOT)], 1)}"/>\n'
        body += f'  <path {pen} d="{by_hand([(LEFT, FOOT), (RIGHT, FOOT)], 2)}"/>\n'
        body += (
            f'  <path class="l" fill="none" stroke="{ink}" stroke-width="1.8" stroke-linejoin="round" '
            f'd="{by_hand(corners, 3, 0.6)}Z"/>\n'
            f'  <rect x="{x + 10}" y="{y + 9}" width="9" height="9" rx="2" fill="{colour}"/>\n'
            f'  <path class="i" fill="{ink}" d="{words}{hand.write(REPO, x + 26, y + 17.5, 13)}"/>\n'
            f'  <path class="i" fill="{ink}" transform="rotate(-90)" d="{upright}"/>\n'
            f'  <path fill="none" stroke="{colour}" stroke-width="3" stroke-linecap="round" '
            f'stroke-linejoin="round" d="{by_hand(line, 4)}"/>\n'
        )
        save(out, f"{name}{theme}.svg", WIDTH, HEIGHT, said, body)


def downloads(out: Path, today: Day) -> list[tuple[Day, int]]:
    """How many downloads there had been by each day written down, and by
    today, which is written down too."""
    releases = sorted(
        (day(r["published_at"]), sum(a["download_count"] for a in r["assets"]))
        for r in gh(f"repos/{REPO}/releases?per_page=100")
        if not r["draft"]
    )
    kept = out / "download-history.json"
    if kept.exists():
        days = {Day.fromisoformat(d): n for d, n in json.loads(kept.read_text()).items()}
    else:
        days, before = {}, 0
        for released, n in releases:
            days.setdefault(released, before)
            before += n
    days[today] = sum(n for _, n in releases)
    rows = ",\n".join(f'  "{d}": {n}' for d, n in sorted(days.items()))
    kept.write_text(f"{{\n{rows}\n}}\n", encoding="utf-8")
    return sorted(days.items())


def stars(today: Day) -> list[tuple[Day, int]]:
    """How many stars there had been by each day one was given, and today.
    One taken back is not counted: GitHub lists those there are."""
    given = sorted(
        day(s["starred_at"])
        for s in gh(
            f"repos/{REPO}/stargazers?per_page=100",
            "-H",
            "Accept: application/vnd.github.star+json",
        )
    )
    days = {d: n for n, d in enumerate(given, 1)}
    days[today] = len(given)
    return sorted(days.items())


def main() -> None:
    if len(sys.argv) != 3:
        sys.exit("usage: readme-community.py /path/to/ComicNeue-Bold.otf /a/folder")
    hand, out = Hand(sys.argv[1]), Path(sys.argv[2])
    today = datetime.datetime.now(datetime.timezone.utc).date()
    people = [p for p in gh(f"repos/{REPO}/contributors?per_page=100") if p["type"] != "Bot"]
    wall(out, people)
    owner = REPO.split("/")[0]
    picture = face(next(p["avatar_url"] for p in people if p["login"] == owner), 63)
    chart(out, hand, "star-history", "Star History", "GitHub Stars", "#dd4528", picture, stars(today))
    chart(out, hand, "download-history", "Download History", "Downloads", "#2f9ae0", picture, downloads(out, today))


if __name__ == "__main__":
    main()
