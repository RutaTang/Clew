#!/usr/bin/env python3
"""The README's pictures (assets/readme), made from the frames the probe
`probe_the_readme_pictures` (src/ui/tests.rs) draws of Tea Shop.

To make them again:

    README_PICS=/absolute/frames/dir \
        cargo test --offline --bin clew probe_the_readme_pictures -- --ignored --nocapture
    python3 scripts/readme-pictures.py /absolute/frames/dir [overview.gif ...]

Needs Pillow. Writes hero.png (the window at 2x, its corners rounded, on a
soft shadow over transparency) and one looping GIF per feature, at 1280x800
(one palette per GIF, no dithering): overview.gif, weak-spots.gif,
call-graph.gif, import-graph.gif and fake-run.gif show one press, and
architecture.gif, roadmap.gif, walkthrough.gif and ask.gif two, the pointer
drawn here; jump.gif and speak.gif show the keys typed, drawn here too; the
others hold each frame 2 s. Names after the directory make those pictures
alone.
"""

import sys
from collections.abc import Callable
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

ASSETS = Path(__file__).resolve().parent.parent / "assets"
OUT = ASSETS / "readme"

# Each GIF of frames held one after another, and its frames, in order.
GIFS = {
    "follow.gif": ["follow-1", "follow-2", "follow-3", "follow-4"],
    "run.gif": ["run-1", "run-2"],
}

HOLD_MS = 2000
# How many of a palette's 256 colours are the frames' commonest, as they are.
EXACT = 112
# A macOS window's corner, at 2x.
RADIUS = 20
# The room around the window for its shadow, at 2x.
MARGIN = 96


def hero(frames: Path) -> None:
    """The window with rounded corners on a soft shadow, at full size."""
    window = Image.open(frames / "hero.png").convert("RGBA")
    w, h = window.size
    mask = Image.new("L", (w, h), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, w - 1, h - 1), RADIUS, fill=255)
    window.putalpha(ImageChops.multiply(window.getchannel("A"), mask))

    size = (w + 2 * MARGIN, h + 2 * MARGIN)
    shadow = Image.new("L", size, 0)
    ImageDraw.Draw(shadow).rounded_rectangle(
        (MARGIN, MARGIN + 16, MARGIN + w - 1, MARGIN + h - 1 + 16), RADIUS, fill=110
    )
    shadow = shadow.filter(ImageFilter.GaussianBlur(36))
    canvas = Image.new("RGBA", size, (0, 0, 0, 0))
    canvas.putalpha(shadow)
    canvas.alpha_composite(window, (MARGIN, MARGIN))
    canvas.save(OUT / "hero.png", optimize=True)
    print(f"hero.png {canvas.size[0]}x{canvas.size[1]}")


def shot(frames: Path, name: str) -> Image.Image:
    """A frame at the size the GIFs are: half the 2x it was drawn at."""
    image = Image.open(frames / f"{name}.png").convert("RGB")
    return image.resize((image.width // 2, image.height // 2), Image.LANCZOS)


def palette_of(counts: list[tuple[int, tuple]]) -> list[tuple]:
    """The 256 colours pictures of these are drawn in, the commonest first:
    the flat ones exactly, so a grey chip is not a purple one, and the rest
    chosen to reach every colour left, so the window's few red and yellow
    pixels stay red and yellow."""
    exact = [colour for _, colour in counts[:EXACT]]
    rest = [colour for _, colour in counts[EXACT:]]
    if rest:
        others = Image.new("RGB", (len(rest), 1))
        others.putdata(rest)
        reach = others.quantize(colors=256 - EXACT, method=Image.Quantize.MAXCOVERAGE)
        flat = reach.getpalette()[: 3 * (256 - EXACT)]
        exact += [tuple(flat[i : i + 3]) for i in range(0, len(flat), 3)]
    return exact


def save(name: str, images: list[Image.Image], holds: list[int]) -> None:
    """`images` joined into a looping GIF, each held its milliseconds."""
    # One palette from every frame, so a colour does not shift between them.
    w, h = images[0].size
    sheet = Image.new("RGB", (w, h * len(images)))
    for i, image in enumerate(images):
        sheet.paste(image, (0, h * i))
    counts = sorted(sheet.getcolors(sheet.width * sheet.height), reverse=True)
    palette = palette_of(counts)
    # Each colour's nearest, found here: Pillow's own look-up rounds a colour
    # first, and the page's ground came out another grey.
    nearest = {
        (r, g, b): min(
            range(len(palette)),
            key=lambda i: (palette[i][0] - r) ** 2
            + (palette[i][1] - g) ** 2
            + (palette[i][2] - b) ** 2,
        )
        for _, (r, g, b) in counts
    }
    quantized = []
    for image in images:
        drawn = Image.new("P", image.size)
        drawn.putpalette([channel for colour in palette for channel in colour])
        drawn.putdata([nearest[colour] for colour in image.getdata()])
        quantized.append(drawn)
    # Whole at once in its place: a page open on it reads it as it is written.
    part = OUT / f"{name}.part"
    quantized[0].save(
        part,
        format="GIF",
        save_all=True,
        append_images=quantized[1:],
        duration=holds,
        loop=0,
        optimize=True,
        disposal=1,
    )
    part.replace(OUT / name)
    kb = (OUT / name).stat().st_size / 1024
    print(f"{name} {w}x{h}, {len(images)} frames, {sum(holds) / 1000:.1f} s, {kb:.0f} KB")


def slides(frames: Path, name: str, shots: list[str]) -> None:
    """`shots` one after another."""
    save(name, [shot(frames, each) for each in shots], [HOLD_MS] * len(shots))


# The arrow pointer's outline, its tip at the origin, in points.
ARROW = [(0, 0), (0, 16.4), (3.8, 12.9), (6.3, 18.6), (9.0, 17.4), (6.6, 11.9), (11.7, 11.6)]


def pointed(image: Image.Image, at: tuple[float, float], ring: float = 0.0) -> Image.Image:
    """`image` with the pointer's tip `at` a point of it, and, `ring` of the
    way through a press, the ring that shows it."""
    k = 8  # drawn this many times larger, for smooth edges
    reach = 32
    left, top = round(at[0]) - reach, round(at[1]) - reach
    side = 2 * reach * k
    x, y = (at[0] - left) * k, (at[1] - top) * k
    layer = Image.new("RGBA", (side, side), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    if ring > 0:
        r = (7 + 11 * ring) * k
        shade = (255, 255, 255, round(150 * (1 - ring)))
        draw.ellipse((x - r, y - r, x + r, y + r), outline=shade, width=2 * k)
    arrow = [(x + px * k, y + py * k) for px, py in ARROW]
    # A dark arrow with a light edge, as the Mac's is.
    draw.line(arrow + arrow[:2], fill=(255, 255, 255, 255), width=round(2.6 * k), joint="curve")
    draw.polygon(arrow, fill=(0, 0, 0, 255))
    layer = layer.resize((2 * reach, 2 * reach), Image.LANCZOS)
    out = image.copy()
    out.paste(layer, (left, top), layer)
    return out


# The middle of the keys shown, in points: over lines with nothing written so
# far across, and near what they act on.
KEYS_AT = (820, 548)


def typed(image: Image.Image, keys: list[str]) -> Image.Image:
    """`image` with `keys` shown over it as pressed: each on its cap."""
    k = 4  # drawn this many times larger, for smooth edges
    side, gap, pad = 40, 6, 10
    width = len(keys) * side + (len(keys) - 1) * gap + 2 * pad
    height = side + 2 * pad
    room = 28  # for its shadow
    size = ((width + 2 * room) * k, (height + 2 * room) * k)
    shadow = Image.new("L", size, 0)
    ImageDraw.Draw(shadow).rounded_rectangle(
        (room * k, (room + 6) * k, (room + width) * k, (room + 6 + height) * k), 14 * k, fill=150
    )
    layer = Image.new("RGBA", size, (0, 0, 0, 0))
    layer.putalpha(shadow.filter(ImageFilter.GaussianBlur(9 * k)))
    draw = ImageDraw.Draw(layer)
    draw.rounded_rectangle(
        (room * k, room * k, (room + width) * k, (room + height) * k),
        14 * k,
        fill=(44, 44, 48, 255),
        outline=(74, 74, 80, 255),
        width=k,
    )
    font = ImageFont.truetype(str(ASSETS / "fonts" / "Inter-Medium.otf"), 20 * k)
    for i, key in enumerate(keys):
        left, top = (room + pad + i * (side + gap)) * k, (room + pad) * k
        draw.rounded_rectangle(
            (left, top, left + side * k, top + side * k), 8 * k, fill=(72, 72, 78, 255)
        )
        middle = (left + side * k / 2, top + side * k / 2)
        # Letters by their capitals' middle, a sign by its own.
        box = draw.textbbox((0, 0), "H" if key.isalnum() else key, font=font)
        wide = draw.textbbox((0, 0), key, font=font)
        at = (middle[0] - (wide[0] + wide[2]) / 2, middle[1] - (box[1] + box[3]) / 2)
        draw.text(at, key, font=font, fill=(245, 245, 247, 255))
    layer = layer.resize((size[0] // k, size[1] // k), Image.LANCZOS)
    out = image.copy()
    out.paste(layer, (KEYS_AT[0] - layer.width // 2, KEYS_AT[1] - layer.height // 2), layer)
    return out


Spot = tuple[float, float]


class Film:
    """What a GIF shows, one frame after another, and for how long each."""

    def __init__(self) -> None:
        self.images: list[Image.Image] = []
        self.holds: list[int] = []

    def show(self, image: Image.Image, hold: int) -> None:
        self.images.append(image)
        self.holds.append(hold)

    def glide(self, start: Spot, end: Spot, under: Callable[[Spot], Image.Image], rest: int) -> None:
        """The pointer from `start` to `end` over what is `under` it, and
        there for `rest` milliseconds."""
        steps = 16
        for i in range(1, steps + 1):
            # Easing at both ends.
            t = i / steps
            t = t * t * (3 - 2 * t)
            at = (start[0] + (end[0] - start[0]) * t, start[1] + (end[1] - start[1]) * t)
            self.show(pointed(under(at), at), 40)
        self.holds[-1] = rest

    def press(self, page: Image.Image, at: Spot) -> None:
        for ring in (0.1, 0.35, 0.6, 0.85):
            self.show(pointed(page, at, ring), 50)


def targets(frames: Path, name: str) -> list[tuple[Spot, list[float]]]:
    """What is pressed in the frames `name`, as `name`-press.txt has it: where
    each is pressed, and its corners, where it lights."""
    lines = (frames / f"{name}-press.txt").read_text().splitlines()
    numbers = [list(map(float, line.split())) for line in lines]
    return [((x, y), corners) for x, y, *corners in numbers]


def over(page: Image.Image, lit: Image.Image, corners: list[float]) -> Callable[[Spot], Image.Image]:
    """`page`, and where the pointer is on the thing in `corners`, `lit`."""
    left, top, right, bottom = corners
    return lambda at: lit if left <= at[0] <= right and top <= at[1] <= bottom else page


def pressed(
    frames: Path, name: str, start: Spot, read: int, again: bool = False, picks: bool = False
) -> None:
    """A page read for `read` milliseconds, what the pointer goes to on it
    from `start` pressed, and what that opens: the frames `name`-1 and the
    last. With one between them, it is the page with the thing pointed at,
    shown from where the pointer is over it; any after that are seen on the
    way to the last — or, with `again`, each is what one more press there
    opens, read before the next. With `picks`, the pointer over the thing
    lights nothing: a press picks it — the frame between, read — and a
    second there opens the last."""
    shots = [shot(frames, each.stem) for each in sorted(frames.glob(f"{name}-[0-9].png"))]
    page, lit, between, opened = shots[0], shots[1:2], shots[2:-1], shots[-1]
    if len(shots) == 2:
        lit = []
    [(at, corners)] = targets(frames, name)
    film = Film()
    film.show(pointed(page, start), read)
    if picks:
        [picked] = lit
        film.glide(start, at, lambda _: page, 450)
        film.press(page, at)
        # What the press lit is there to be read too.
        film.show(pointed(picked, at), 1600)
        film.press(picked, at)
        film.show(opened, 4000)
        save(f"{name}.gif", film.images, film.holds)
        return
    # What lit under the pointer is there to be read too.
    rest = 1600 if lit and not again else 450
    under = over(page, lit[0], corners) if lit else lambda _: page
    film.glide(start, at, under, rest)
    film.press(lit[0] if lit else page, at)
    for each in between:
        film.show(pointed(each, at) if again else each, 3600 if again else 1500)
        if again:
            film.press(each, at)
    film.show(pointed(opened, at) if again else opened, 4000 if lit else 3600)
    save(f"{name}.gif", film.images, film.holds)


def question(frames: Path) -> None:
    """Ask: a question pressed, what is read for it, its answer coming in,
    and a line it cites pressed, which opens it."""
    page, lit, reading, *coming, answer, cited, opened = (
        shot(frames, f"ask-{n}") for n in range(1, 9)
    )
    first, then = targets(frames, "ask")
    aside = (742, 712)
    film = Film()
    film.show(pointed(page, aside), 2600)
    film.glide(aside, first[0], over(page, lit, first[1]), 600)
    film.press(lit, first[0])
    # Out of the way of what is written where it was.
    film.glide(first[0], aside, lambda _: reading, 1100)
    for each in coming:
        film.show(pointed(each, aside), 900)
    film.show(pointed(answer, aside), 3800)
    film.glide(aside, then[0], over(answer, cited, then[1]), 600)
    film.press(cited, then[0])
    film.show(pointed(opened, then[0]), 3600)
    save("ask.gif", film.images, film.holds)


def jump(frames: Path) -> None:
    """Jump Mode: its shortcut typed, the codes read, one of them typed, and
    the file its row opens."""
    page, codes, narrowed, opened = (shot(frames, f"jump-{n}") for n in range(1, 5))
    first, second = (frames / "jump-keys.txt").read_text().strip()
    film = Film()
    film.show(page, 2400)
    film.show(typed(page, ["⌘", "J"]), 500)
    film.show(typed(codes, ["⌘", "J"]), 700)
    film.show(codes, 2800)
    film.show(typed(narrowed, [first]), 1300)
    film.show(typed(narrowed, [first, second]), 500)
    film.show(typed(opened, [first, second]), 700)
    film.show(opened, 3400)
    save("jump.gif", film.images, film.holds)


def speak(frames: Path) -> None:
    """Speak Mode: its shortcut typed; a file opened by its name said; a
    question said and its answer read aloud; and Ask opened on it."""

    def voiced(name: str, levels: str) -> None:
        for level in levels:
            film.show(shot(frames, f"speak-{name}-{level}"), 130)

    page, ran, answering, lit, opened = (
        shot(frames, f"speak-{name}") for name in ("page", "ran", "answering", "lit", "open")
    )
    [(at, corners)] = targets(frames, "speak")
    film = Film()
    film.show(page, 1800)
    film.show(typed(page, ["⇧", "⌘", "S"]), 500)
    film.show(typed(shot(frames, "speak-listen-1"), ["⇧", "⌘", "S"]), 600)
    voiced("listen", "1112323213211")
    film.show(ran, 2600)
    voiced("hear", "1112321323123213211")
    film.show(answering, 1500)
    voiced("aloud", "123213231232132")
    aloud = shot(frames, "speak-aloud-2")
    aside = (900, 600)
    film.glide(aside, at, over(aloud, lit, corners), 500)
    film.press(lit, at)
    film.show(pointed(opened, at), 4200)
    save("speak.gif", film.images, film.holds)


def main() -> None:
    if len(sys.argv) < 2:
        sys.exit("usage: readme-pictures.py <frames dir> [picture ...]")
    frames, asked = Path(sys.argv[1]), sys.argv[2:]
    pictures = {
        "hero.png": lambda: hero(frames),
        "overview.gif": lambda: pressed(frames, "overview", (748, 665), 3200),
        "architecture.gif": lambda: pressed(frames, "architecture", (800, 712), 3000, picks=True),
        "roadmap.gif": lambda: pressed(frames, "roadmap", (800, 712), 3000, picks=True),
        "weak-spots.gif": lambda: pressed(frames, "weak-spots", (900, 560), 3000),
        "call-graph.gif": lambda: pressed(frames, "call-graph", (800, 690), 3000),
        "import-graph.gif": lambda: pressed(frames, "import-graph", (800, 690), 3000),
        "fake-run.gif": lambda: pressed(frames, "fake-run", (760, 610), 3000),
        "walkthrough.gif": lambda: pressed(frames, "walkthrough", (900, 440), 3600, again=True),
        "ask.gif": lambda: question(frames),
        "jump.gif": lambda: jump(frames),
        "speak.gif": lambda: speak(frames),
    }
    for name, shots in GIFS.items():
        pictures[name] = lambda name=name, shots=shots: slides(frames, name, shots)
    for name in asked or pictures:
        if name not in pictures:
            sys.exit(f"no picture {name}: {', '.join(pictures)}")
        pictures[name]()


if __name__ == "__main__":
    main()
