"""Draws the app's icon in every size: two arrows press a film strip flat, on 1.x's green tile.

    py -3 scripts/icons.py

The small ones (tray, title bar, taskbar) are drawn on the pixel grid of their size: shafts and strip fill whole pixels,
the tile goes to the edge, and the strip's holes appear only where there is room for them.
"""
from pathlib import Path

from PIL import Image, ImageDraw

ICONS = Path(__file__).resolve().parent.parent / "src-tauri" / "icons"
TOP, BOTTOM = (0, 146, 124), (0, 82, 68)
STRIP, HOLE = (178, 235, 224), (0, 92, 78)
SS = 16  # drawn this much larger, then averaged

# size: stroke, height of the strip, side margin of the strip, gap between tip and strip, half width of the head,
#       top of the shaft, radius of the holes (0 = none)
GRID = {
    16: (2, 2, 2, 1, 3.0, 1.5, 0),
    20: (2, 2, 3, 1.5, 3.4, 2.5, 0),
    24: (2, 4, 3, 1.5, 4.0, 2.5, 0),
    32: (3, 4, 5, 2, 5.4, 4.0, 0),
    40: (4, 6, 6, 2.5, 6.6, 5.0, 1.0),
    48: (4, 6, 8, 3, 7.8, 6.5, 1.1),
    64: (5, 8, 11, 4, 10.0, 9.5, 1.5),
    128: (9, 16, 23, 8, 19.0, 20.0, 3.0),
    256: (18, 32, 46, 16, 38.0, 40.0, 6.0),
}


def tile(size: int) -> Image.Image:
    big = size * SS
    line = Image.linear_gradient("L").resize((big * 2, big * 2)).rotate(45, resample=Image.BICUBIC)
    line = line.crop((big // 2, big // 2, big // 2 + big, big // 2 + big))
    low, high = line.getextrema()
    line = line.point(lambda v: round((v - low) * 255 / (high - low)))
    shade = Image.composite(Image.new("RGB", (big, big), BOTTOM), Image.new("RGB", (big, big), TOP), line)
    mask = Image.new("L", (big, big), 0)
    inset = 0 if size <= 64 else round(big * 0.04)
    ImageDraw.Draw(mask).rounded_rectangle((inset, inset, big - 1 - inset, big - 1 - inset), radius=round(big * 0.24), fill=255)
    shade.putalpha(mask)
    return shade


def draw(size: int) -> Image.Image:
    stroke, height, margin, gap, half, top, hole = GRID[size]
    picture = tile(size)
    d = ImageDraw.Draw(picture)
    middle = size / 2
    s = lambda *v: tuple(x * SS for x in v)  # noqa: E731

    def line(x0: float, y0: float, x1: float, y1: float) -> None:
        d.line(s(x0, y0, x1, y1), fill="white", width=round(stroke * SS))
        r = stroke / 2
        for x, y in ((x0, y0), (x1, y1)):
            d.ellipse(s(x - r, y - r, x + r, y + r), fill="white")

    def arrow(flip: bool) -> None:
        y = lambda v: size - v if flip else v  # noqa: E731
        tip = middle - height / 2 - gap - stroke * 0.5
        line(middle, y(top + stroke / 2), middle, y(tip))
        for side in (-1, 1):
            line(middle, y(tip), middle + side * (half - stroke / 2), y(tip - half + stroke / 2))

    arrow(False)
    arrow(True)
    box = s(margin, middle - height / 2, size - margin, middle + height / 2)
    d.rounded_rectangle((box[0], box[1], box[2] - 1, box[3] - 1), radius=round(min(height / 2, size * 0.035) * SS), fill=STRIP)
    if hole:
        width = size - 2 * margin
        for n in range(4):
            x = margin + width * (n + 0.5) / 4
            d.ellipse(s(x - hole, middle - hole, x + hole, middle + hole), fill=HOLE)
    return picture.resize((size, size), Image.BOX)


def main() -> None:
    drawn = {size: draw(size) for size in GRID}
    for size in (16, 20, 24, 32, 40, 48):
        drawn[size].save(ICONS / f"tray_{size}.png", optimize=True)
    drawn[32].save(ICONS / "32x32.png", optimize=True)
    drawn[64].save(ICONS / "64x64.png", optimize=True)
    drawn[128].save(ICONS / "128x128.png", optimize=True)
    drawn[256].save(ICONS / "128x128@2x.png", optimize=True)
    drawn[256].save(ICONS / "icon.png", optimize=True)
    frames = [drawn[s] for s in sorted(drawn)]
    frames[-1].save(ICONS / "icon.ico", sizes=[f.size for f in frames], append_images=frames[:-1])


if __name__ == "__main__":
    main()
