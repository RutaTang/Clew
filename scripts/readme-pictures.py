#!/usr/bin/env python3
"""The README's pictures (assets/readme), made from the frames the probe
`probe_the_readme_pictures` (src/ui/tests.rs) draws of Tea Shop.

To make them again:

    README_PICS=/absolute/frames/dir \
        cargo test --offline --bin clew probe_the_readme_pictures -- --ignored --nocapture
    python3 scripts/readme-pictures.py /absolute/frames/dir

Needs Pillow. Writes hero.png (the window at 2x, its corners rounded, on a
soft shadow over transparency) and one looping GIF per feature (each frame
halved to 1280x800 and held 2 s, one palette per GIF, no dithering).
"""

import sys
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

OUT = Path(__file__).resolve().parent.parent / "assets" / "readme"

# Each GIF and its frames, in order.
GIFS = {
    "overview.gif": ["overview-1", "overview-2", "overview-3", "overview-4"],
    "follow.gif": ["follow-1", "follow-2", "follow-3", "follow-4"],
    "ask.gif": ["ask-1", "ask-2", "ask-3"],
    "voice.gif": ["voice-1", "voice-2", "voice-3"],
    "jump.gif": ["jump-1", "jump-2", "jump-3", "jump-4"],
    "run.gif": ["run-1", "run-2"],
}

HOLD_MS = 2000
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


def gif(frames: Path, name: str, shots: list[str]) -> None:
    """`shots` halved and joined into a looping GIF on one shared palette."""
    images = []
    for shot in shots:
        path = frames / f"{shot}.png"
        if not path.exists():
            print(f"{name}: skipped, no {path.name}")
            return
        image = Image.open(path).convert("RGB")
        images.append(image.resize((image.width // 2, image.height // 2), Image.LANCZOS))
    # One palette from every frame, so a colour does not shift between them.
    w, h = images[0].size
    sheet = Image.new("RGB", (w, h * len(images)))
    for i, image in enumerate(images):
        sheet.paste(image, (0, h * i))
    palette = sheet.quantize(colors=256, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.NONE)
    quantized = [im.quantize(palette=palette, dither=Image.Dither.NONE) for im in images]
    quantized[0].save(
        OUT / name,
        save_all=True,
        append_images=quantized[1:],
        duration=HOLD_MS,
        loop=0,
        optimize=True,
        disposal=1,
    )
    kb = (OUT / name).stat().st_size / 1024
    print(f"{name} {w}x{h}, {len(images)} frames, {kb:.0f} KB")


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit("usage: readme-pictures.py <frames dir>")
    frames = Path(sys.argv[1])
    hero(frames)
    for name, shots in GIFS.items():
        gif(frames, name, shots)


if __name__ == "__main__":
    main()
