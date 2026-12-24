"""Draws assets/panorama.ico and assets/icon.png. Needs Pillow. Only run it to change the icon."""
from pathlib import Path
from PIL import Image, ImageDraw

BACK, EDGE, SIDE, MIDDLE = "#15181D", "#414954", "#2C7F6E", "#55CDB1"  # as in src/paint.rs
ASSETS = Path(__file__).parent.parent / "assets"


def rounded(d, k, points, grow, fill):
    """A polygon with round corners, `grow` bigger on every side."""
    points = [(x * k, y * k) for x, y in points]
    r = grow * k
    d.polygon(points, fill=fill)
    d.line(points + points[:1], fill=fill, width=round(r * 2))
    for x, y in points:
        d.ellipse((x - r, y - r, x + r, y + r), fill=fill)


def large(size):
    """Laid out on a 256 grid."""
    over = 8 if size < 256 else 4
    k = size * over / 256
    im = Image.new("RGBA", (size * over,) * 2)
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([8 * k, 8 * k, 248 * k, 248 * k], 54 * k, fill=BACK, outline=EDGE, width=round(6 * k))
    rounded(d, k, [(40, 72), (76, 88), (76, 168), (40, 184)], 5, SIDE)
    rounded(d, k, [(216, 72), (180, 88), (180, 168), (216, 184)], 5, SIDE)
    rounded(d, k, [(98, 90), (158, 90), (158, 166), (98, 166)], 5, MIDDLE)
    return im.resize((size, size), Image.LANCZOS)


def small(size):
    """Laid out on a 16 grid, with no outline and bigger screens, so the gaps between them survive."""
    over = 16
    k = size * over / 16
    im = Image.new("RGBA", (size * over,) * 2)
    d = ImageDraw.Draw(im)
    d.rounded_rectangle([0, 0, 16 * k - 1, 16 * k - 1], 3.5 * k, fill=BACK)
    d.polygon([(x * k, y * k) for x, y in [(1, 3), (4, 4.5), (4, 11.5), (1, 13)]], fill=SIDE)
    d.polygon([(x * k, y * k) for x, y in [(15, 3), (12, 4.5), (12, 11.5), (15, 13)]], fill=SIDE)
    d.rectangle([5 * k, 5 * k, 11 * k - 1, 11 * k - 1], fill=MIDDLE)
    return im.resize((size, size), Image.BOX)


images = [small(s) for s in (16, 20, 24, 32)] + [large(s) for s in (40, 48, 64, 128, 256)]
images[-1].save(ASSETS / "panorama.ico", sizes=[i.size for i in images], append_images=images[:-1])
images[-1].save(ASSETS / "icon.png")
