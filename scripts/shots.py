"""Lay the rendered pieces out into the README's pictures.

    python3 scripts/shots.py target/shots docs/shots [picture ...]

Reads what scripts/shots.sh rendered and writes the moving hero, the wall of
views and one picture for each page the README talks about. Needs Pillow.
"""

import os
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

RAW, OUT = sys.argv[1], sys.argv[2]
SS = 4  # supersampling for masks
MARGIN = 28  # the 14 pt around a display, at 2x

# One flat colour behind everything: pale behind dark windows, dusk behind
# light ones.
PALE = (213, 218, 238)
DUSK = (52, 58, 88)
INK = (44, 48, 70)

VIEWS = ["wave", "bars", "aura", "scope", "waterfall", "pixel", "ridge", "rings",
         "lissa", "swarm", "plasma", "warp"]


def font(size):
    for path in ["/System/Library/Fonts/HelveticaNeue.ttc", "/System/Library/Fonts/Helvetica.ttc"]:
        if os.path.exists(path):
            try:
                return ImageFont.truetype(path, size, index=10 if "Neue" in path else 0)
            except OSError:
                continue
    return ImageFont.load_default()


def load(name):
    return Image.open(os.path.join(RAW, name + ".png")).convert("RGBA")


def rounded(im, radius):
    """The same picture with round corners."""
    w, h = im.size
    mask = Image.new("L", (w * SS, h * SS), 0)
    ImageDraw.Draw(mask).rounded_rectangle((0, 0, w * SS - 1, h * SS - 1), radius * SS, fill=255)
    im = im.copy()
    im.putalpha(mask.resize((w, h), Image.LANCZOS))
    return im


def display(im):
    """A display without the black around it."""
    return rounded(im.crop((MARGIN, MARGIN, im.width - MARGIN, im.height - MARGIN)), 40)


def scaled(im, f):
    return im.resize((max(1, round(im.width * f)), max(1, round(im.height * f))), Image.LANCZOS)


def on(ground, size, pieces):
    """`pieces`, each an image and where it goes, over a flat colour with a
    soft shadow under each."""
    out = Image.new("RGBA", size, ground + (255,))
    under = Image.new("RGBA", size, (0, 0, 0, 0))
    for im, (x, y) in pieces:
        under.paste((0, 0, 0, 90), (x, y + 18), im.getchannel("A"))
    out.alpha_composite(under.filter(ImageFilter.GaussianBlur(24)))
    for im, at in pieces:
        out.alpha_composite(im, at)
    return out


def save(im, name):
    path = os.path.join(OUT, name)
    im.convert("RGB").save(path, optimize=True)
    print(f"{name}: {im.width}x{im.height}, {os.path.getsize(path) // 1024} KB")


def page(name, box, ground, out):
    """Part of a page, in points, as a card of its own: the sidebar and the
    empty space stay out, so the words are readable on a phone."""
    im = load(name).crop(tuple(v * 2 for v in box))
    pad = 56
    save(on(ground, (im.width + 2 * pad, im.height + 2 * pad), [(rounded(im, 28), (pad, pad))]), out)


def views():
    """All twelve views, each in other colours."""
    cols, pad, gap, line, width = 3, 60, 36, 62, 540
    pieces, names = [], []
    for i, view in enumerate(VIEWS):
        im = display(load("view-" + view))
        im = scaled(im, width / im.width)
        x = pad + (i % cols) * (width + gap)
        y = pad + (i // cols) * (im.height + line + gap)
        pieces.append((im, (x, y)))
        names.append((view.capitalize(), (x + width // 2, y + im.height + 18)))
    rows = len(VIEWS) // cols
    size = (2 * pad + cols * width + (cols - 1) * gap,
            2 * pad + rows * (pieces[0][0].height + line) + (rows - 1) * gap - 10)
    out = on(PALE, size, pieces)
    for name, at in names:
        ImageDraw.Draw(out).text(at, name, font=font(34), fill=INK, anchor="ma")
    save(out, "views.png")


# Seconds into the take: when the view changes, and where the loop starts, so
# that whoever sees only the first frame sees words on it.
CUTS = [("take-a", 5.0), ("take-b", 9.0), ("take-c", 99.0)]
START, FPS = 4.0, 15


def hero():
    """A whole take on the display, its view and colours changed twice."""
    count = len(os.listdir(os.path.join(RAW, "take-a")))
    first, pad = int(START * FPS), 60
    ground, frames = None, []
    for i in range(count):
        n = (first + i) % count
        take = next(name for name, until in CUTS if n / FPS < until)
        im = display(load(f"{take}/frame_{n:04d}"))
        if ground is None:
            size = (im.width + 2 * pad, im.height + 2 * pad)
            ground = on(PALE, size, [(im, (pad, pad))])
        frame = ground.copy()
        frame.alpha_composite(im, (pad, pad))
        frames.append(frame.convert("RGB"))
    path = os.path.join(OUT, "hero.webp")
    # A GIF of this is three times the size, in 256 colours.
    frames[0].save(path, save_all=True, append_images=frames[1:], loop=0,
                   duration=round(1000 / FPS), quality=75, method=4)
    print(f"hero.webp: {size[0]}x{size[1]}, {count} frames, {os.path.getsize(path) // 1024} KB")


PICTURES = {
    "hero": hero,
    "views": views,
    "setup": lambda: page("setup", (30, 115, 610, 485), DUSK, "setup.png"),
    "meeting": lambda: page("meeting", (180, 10, 640, 487), DUSK, "meeting.png"),
    "cleanup": lambda: page("cleanup", (180, 262, 640, 938), PALE, "post-processing.png"),
    "file": lambda: page("file", (180, 505, 640, 805), DUSK, "file.png"),
    "history": lambda: page("history", (180, 10, 640, 450), PALE, "history.png"),
}

if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    for picture in sys.argv[3:] or PICTURES:
        PICTURES[picture]()
