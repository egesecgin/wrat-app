"""Lay the rendered pieces out into the README's pictures.

    python3 scripts/shots.py target/shots docs/shots

Reads what scripts/shots.sh rendered (every page, the capsule and the display
in every view and palette, a run of frames) and writes the hero, the palette
wall, the tour, the setup strip, the feature pictures and the moving capsule.
Needs Pillow; ffmpeg for the animation.
"""

import math
import os
import random
import shutil
import subprocess
import sys
import tempfile

from PIL import Image, ImageChops, ImageDraw, ImageFilter, ImageFont

RAW, OUT = sys.argv[1], sys.argv[2]
SS = 4  # supersampling for masks

PALETTES = ["magma", "aurora", "synthwave", "ember", "ice", "spectrum", "rose",
            "citrus", "graphite", "custom"]
VIEWS = ["wave", "bars", "aura", "scope", "waterfall", "pixel", "ridge", "rings",
         "lissa", "swarm", "plasma", "warp"]
# Soft colour for the backdrops, from the palettes themselves.
GLOW = {
    "magma": (255, 92, 120), "aurora": (60, 220, 160), "synthwave": (190, 80, 255),
    "ember": (255, 140, 40), "ice": (70, 160, 255), "rose": (255, 90, 150),
    "citrus": (190, 230, 60), "custom": (77, 157, 255),
}
BG = (11, 11, 16)
INK = (236, 233, 228)
DIM = (150, 148, 158)


def font(size, bold=False):
    for path in ["/System/Library/Fonts/HelveticaNeue.ttc", "/System/Library/Fonts/Helvetica.ttc"]:
        if os.path.exists(path):
            try:
                # Helvetica Neue: 1 is Bold, 10 Medium.
                return ImageFont.truetype(path, size, index=(1 if bold else 10) if "Neue" in path else int(bold))
            except OSError:
                continue
    return ImageFont.load_default()


def load(name):
    return Image.open(os.path.join(RAW, name + ".png")).convert("RGBA")


def rounded_mask(size, radius):
    w, h = size
    m = Image.new("L", (w * SS, h * SS), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, w * SS - 1, h * SS - 1), radius * SS, fill=255)
    return m.resize((w, h), Image.LANCZOS)


def cut(name, radius=None):
    """A capsule or display without the black around it."""
    im = load(name)
    m = 28  # the 14 pt margin, at 2x
    im = im.crop((m, m, im.width - m, im.height - m))
    r = im.height / 2 if radius is None else radius
    im.putalpha(rounded_mask(im.size, r))
    return im


def window(name, crop_h=None, radius=22):
    """A page as a window: rounded corners and a hairline edge."""
    im = load(name)
    if crop_h and im.height > crop_h:
        im = im.crop((0, 0, im.width, crop_h))
    mask = rounded_mask(im.size, radius)
    edge = Image.new("RGBA", im.size, (0, 0, 0, 0))
    light = sum(im.getpixel((im.width - 20, im.height // 2))[:3]) > 380
    ImageDraw.Draw(edge).rounded_rectangle(
        (0, 0, im.width - 1, im.height - 1), radius,
        outline=(0, 0, 0, 40) if light else (255, 255, 255, 34), width=2)
    im = Image.alpha_composite(im, edge)
    im.putalpha(mask)
    return im


def scaled(im, f):
    return im.resize((max(1, round(im.width * f)), max(1, round(im.height * f))), Image.LANCZOS)


def shadow(canvas, im, xy, blur=40, offset=(0, 24), alpha=150):
    """Paste `im` at `xy` with a soft shadow under it."""
    pad = blur * 3
    sh = Image.new("RGBA", (im.width + pad * 2, im.height + pad * 2), (0, 0, 0, 0))
    a = im.getchannel("A").point(lambda v: v * alpha // 255)
    sh.paste((0, 0, 0, 255), (pad, pad), a)
    sh = sh.filter(ImageFilter.GaussianBlur(blur))
    canvas.alpha_composite(sh, (xy[0] - pad + offset[0], xy[1] - pad + offset[1]))
    canvas.alpha_composite(im, xy)


def backdrop(w, h, blobs, base=BG, seed=7):
    """Dark, with soft pools of colour and a fine grain so nothing bands."""
    small = Image.new("RGB", (w // 8, h // 8), base)
    layer = Image.new("RGB", small.size, (0, 0, 0))
    d = ImageDraw.Draw(layer)
    for (x, y, r, color) in blobs:
        cx, cy, rr = x * small.width, y * small.height, r * small.width
        d.ellipse((cx - rr, cy - rr, cx + rr, cy + rr), fill=color)
    layer = layer.filter(ImageFilter.GaussianBlur(small.width / 10))
    small = ImageChops.add(small, ImageChops.multiply(layer, Image.new("RGB", small.size, (62, 62, 62))))
    out = small.resize((w, h), Image.BICUBIC)
    rnd = random.Random(seed)
    grain = Image.frombytes("L", (w, h), bytes(rnd.getrandbits(8) for _ in range(w * h)))
    grain = grain.point(lambda v: 128 + (v - 128) // 24)
    out = ImageChops.add(out, Image.merge("RGB", [grain] * 3), 1, -128)
    return out.convert("RGBA")


def label(canvas, text, xy, size=22, color=DIM, anchor="la", bold=False):
    ImageDraw.Draw(canvas).text(xy, text, font=font(size, bold), fill=color, anchor=anchor)


def save(im, name, colors=None, max_bytes=1_000_000):
    """PNG, made smaller until it fits: a palette first, then a smaller size."""
    path = os.path.join(OUT, name)
    im = im.convert("RGB")
    scale = 1.0
    while True:
        cur = im if scale == 1.0 else scaled(im, scale)
        if colors:
            cur = cur.quantize(colors, method=Image.Quantize.MEDIANCUT, dither=Image.Dither.FLOYDSTEINBERG)
        cur.save(path, optimize=True)
        size = os.path.getsize(path)
        if size <= max_bytes:
            break
        if not colors:
            colors = 256
        else:
            scale *= 0.9
    print(f"{name}: {cur.width}x{cur.height}, {size // 1024} KB")


# ── hero ────────────────────────────────────────────────────────────────────
def hero():
    W, H = 2400, 1360
    c = backdrop(W, H, [
        (0.18, 0.25, 0.30, GLOW["synthwave"]), (0.85, 0.20, 0.28, GLOW["magma"]),
        (0.70, 0.95, 0.30, GLOW["aurora"]), (0.08, 0.95, 0.22, GLOW["ice"]),
        (0.50, 0.55, 0.20, GLOW["ember"]),
    ])
    win = scaled(window("page-home-dark"), 0.74)
    shadow(c, win, (150, 250), blur=50, offset=(0, 40), alpha=210)

    # Two displays on the right, each in its own colours.
    for name, (x, y) in [("display-rings-spectrum", (1440, 300)),
                         ("display-aura-synthwave", (1700, 640))]:
        d = scaled(cut(name, radius=40), 0.8)
        shadow(c, d, (x, y), blur=40, offset=(0, 30), alpha=200)

    # The capsule, big, over everything: a take in progress.
    cap = scaled(cut("capsule-wave-custom"), 1.5)
    shadow(c, cap, ((W - cap.width) // 2, 70), blur=36, offset=(0, 22), alpha=210)

    # A row of capsules along the bottom, in other palettes and views.
    row = ["capsule-wave-aurora", "capsule-scope-ice", "capsule-wave-ember",
           "capsule-scope-rose", "capsule-wave-citrus"]
    ks = [scaled(cut(n), 0.66) for n in row]
    step = (W - 300 - ks[0].width) / (len(ks) - 1)
    for i, k in enumerate(ks):
        shadow(c, k, (150 + round(i * step), 1215), blur=22, offset=(0, 12), alpha=190)
    save(c, "hero.png")


# ── palette wall ────────────────────────────────────────────────────────────
def wall():
    W = 2400
    pad, gap = 70, 34
    cols = 5
    dw = (W - 2 * pad - (cols - 1) * gap) // cols
    pairs = list(zip(PALETTES, ["rings", "plasma", "aura", "ridge", "bars", "lissa",
                                "wave", "swarm", "scope", "warp"]))
    first = scaled(cut("display-rings-magma", radius=40), dw / (816 - 56))
    dh = first.height
    caps_views = [["wave", "waterfall"], ["scope", "aura"], ["bars", "swarm"],
                  ["wave", "rings"], ["aura", "scope"], ["waterfall", "wave"],
                  ["scope", "bars"], ["wave", "aura"], ["swarm", "wave"], ["wave", "scope"]]
    k0 = scaled(cut("capsule-wave-magma"), dw / (568 - 56))
    ch = k0.height
    rows_d = 2
    H = pad + rows_d * (dh + 56 + gap) + 4 * (ch + gap) + pad - gap + 10
    c = backdrop(W, H, [(0.1, 0.1, 0.25, GLOW["synthwave"]), (0.9, 0.3, 0.25, GLOW["magma"]),
                        (0.3, 0.85, 0.25, GLOW["aurora"]), (0.85, 0.9, 0.22, GLOW["ice"])])
    for i, (pal, view) in enumerate(pairs):
        x = pad + (i % cols) * (dw + gap)
        y = pad + (i // cols) * (dh + 56 + gap)
        d = scaled(cut(f"display-{view}-{pal}", radius=40), dw / (816 - 56))
        shadow(c, d, (x, y), blur=22, offset=(0, 12), alpha=170)
        label(c, f"{pal.capitalize()}", (x + 6, y + dh + 14), 26, INK, bold=True)
        label(c, view, (x + dw - 6, y + dh + 16), 23, DIM, anchor="ra")
    y0 = pad + rows_d * (dh + 56 + gap) + 10
    for i, pal in enumerate(PALETTES):
        for j, view in enumerate(caps_views[i]):
            n = i * 2 + j
            x = pad + (n % cols) * (dw + gap)
            y = y0 + (n // cols) * (ch + gap)
            k = scaled(cut(f"capsule-{view}-{pal}"), dw / (568 - 56))
            shadow(c, k, (x, y), blur=16, offset=(0, 8), alpha=160)
    save(c, "palettes.png")


# ── tour ────────────────────────────────────────────────────────────────────
PAGES = [("home", "Dictate", "dark"), ("history", "History", "light"),
         ("look", "Look", "dark"), ("speech", "Speech", "light"),
         ("cleanup", "Post-processing", "dark"), ("shortcuts", "Shortcuts", "light"),
         ("permissions", "Permissions", "dark"), ("about", "About", "light")]


def tour():
    W, pad, gap, cols = 2400, 70, 44, 4
    tw = (W - 2 * pad - (cols - 1) * gap) // cols
    th = round(1240 * tw / 1600)
    H = pad + 2 * (th + 70 + gap) + pad - gap
    c = backdrop(W, H, [(0.15, 0.3, 0.3, GLOW["ice"]), (0.6, 0.8, 0.3, GLOW["synthwave"]),
                        (0.95, 0.2, 0.25, GLOW["ember"])])
    for i, (page, title, look) in enumerate(PAGES):
        x = pad + (i % cols) * (tw + gap)
        y = pad + (i // cols) * (th + 70 + gap)
        w = scaled(window(f"page-{page}-{look}", crop_h=1240, radius=26), tw / 1600)
        shadow(c, w, (x, y), blur=26, offset=(0, 14), alpha=170)
        label(c, title, (x + 4, y + th + 20), 27, INK, bold=True)
    save(c, "tour.png")


def setup():
    """The four first-run steps, cropped to what they show, two by two."""
    W, pad, gap = 2400, 60, 40
    steps = []
    for i in range(4):
        im = load(f"setup{i}-dark")
        rgb = im.convert("RGB")
        bg = rgb.getpixel((5, rgb.height - 5))
        diff = ImageChops.difference(rgb, Image.new("RGB", rgb.size, bg)).convert("L")
        box = diff.point(lambda v: 255 if v > 10 else 0).getbbox()
        steps.append((im, bg, box))
    left = min(b[0] for _, _, b in steps) - 90
    right = max(b[2] for _, _, b in steps) + 90
    rows = [max(steps[0][2][3], steps[1][2][3]) + 80, max(steps[2][2][3], steps[3][2][3]) + 80]
    tw = (W - 2 * pad - gap) // 2
    f = tw / (right - left)
    H = round(sum(rows) * f) + gap + 2 * pad
    c = backdrop(W, H, [(0.15, 0.3, 0.3, GLOW["magma"]), (0.85, 0.7, 0.3, GLOW["aurora"]),
                        (0.6, 0.1, 0.2, GLOW["synthwave"])])
    for i, (im, bg, _) in enumerate(steps):
        bottom = rows[i // 2]
        card = Image.new("RGBA", (right - left, bottom), bg + (255,))
        card.alpha_composite(im.crop((left, 0, right, min(bottom, im.height))), (0, 0))
        edge = Image.new("RGBA", card.size, (0, 0, 0, 0))
        ImageDraw.Draw(edge).rounded_rectangle((0, 0, card.width - 1, card.height - 1), 26,
                                               outline=(255, 255, 255, 34), width=2)
        card = Image.alpha_composite(card, edge)
        card.putalpha(rounded_mask(card.size, 26))
        w = scaled(card, f)
        y = pad + (0 if i < 2 else round(rows[0] * f) + gap)
        shadow(c, w, (pad + (i % 2) * (tw + gap), y), blur=24, offset=(0, 12), alpha=180)
    save(c, "setup.png")


# ── feature pictures ────────────────────────────────────────────────────────
def states():
    """What the capsule says: the states of a take, and where it goes."""
    W, pad = 2400, 64
    names = ["state-recording", "state-styled", "state-marked", "state-locked",
             "state-transcribing", "state-polishing", "state-pasted"]
    words = ["Recording", "Will be written as Email", "Marked to be cleaned", "Hands-free, locked",
             "Transcribing", "Cleaning up", "Pasted"]
    caps = [scaled(cut(n), 0.92) for n in names]
    disp = [cut("display-routed", radius=40), cut("display-routed-cloud", radius=40)]
    colw0 = round(512 * 0.92)
    room = W - pad - (pad + 2 * (colw0 + 50) + 20) - 60
    disp = [scaled(d, room / 2 / d.width) for d in disp]
    colw = caps[0].width
    rowh = caps[0].height + 64
    left_h = 4 * rowh
    H = max(left_h, disp[0].height) + 2 * pad
    c = backdrop(W, H, [(0.1, 0.3, 0.3, GLOW["magma"]), (0.75, 0.6, 0.35, GLOW["synthwave"]),
                        (0.4, 0.95, 0.25, GLOW["aurora"])])
    for i, (k, word) in enumerate(zip(caps, words)):
        col, row = divmod(i, 4)
        x = pad + col * (colw + 50)
        y = pad + row * rowh
        shadow(c, k, (x, y), blur=18, offset=(0, 8), alpha=170)
        label(c, word, (x + 12, y + k.height + 12), 24, DIM)
    xd = pad + 2 * (colw + 50) + 20
    gap = (W - pad - xd - 2 * disp[0].width)
    for i, d in enumerate(disp):
        shadow(c, d, (xd + i * (d.width + gap), (H - d.height) // 2 - 10), blur=26, offset=(0, 12), alpha=180)
    save(c, "capsule-states.png")


def two(left, right, out, crop=1240, f=0.66):
    a = window(left, crop_h=crop)
    b = window(right, crop_h=crop)
    a, b = scaled(a, f), scaled(b, f)
    pad, gap = 60, 50
    W = a.width + b.width + 2 * pad + gap
    H = max(a.height, b.height) + 2 * pad + 20
    c = backdrop(W, H, [(0.2, 0.4, 0.4, GLOW["ice"]), (0.8, 0.6, 0.4, GLOW["rose"])])
    shadow(c, a, (pad, pad), blur=26, offset=(0, 14), alpha=170)
    shadow(c, b, (pad + a.width + gap, pad), blur=26, offset=(0, 14), alpha=170)
    save(c, out)


def cleanup():
    """The post-processing page is long: its top as a window, and its lower
    half (style per app, dictionary, replacements) as a card beside it."""
    im = load("page-cleanup-dark")
    a = window("page-cleanup-dark", crop_h=1240)
    lower = im.crop((352, 1575, im.width, 3140))
    bg = im.getpixel((im.width - 10, 1610))
    card = Image.new("RGBA", lower.size, bg)
    card.alpha_composite(lower)
    edge = Image.new("RGBA", card.size, (0, 0, 0, 0))
    ImageDraw.Draw(edge).rounded_rectangle((0, 0, card.width - 1, card.height - 1), 22,
                                           outline=(255, 255, 255, 34), width=2)
    card = Image.alpha_composite(card, edge)
    card.putalpha(rounded_mask(card.size, 22))
    h = 1160
    a, card = scaled(a, h / a.height), scaled(card, h / card.height)
    pad, gap = 70, 60
    W = a.width + card.width + 2 * pad + gap
    c = backdrop(W, h + 2 * pad + 20,
                 [(0.2, 0.3, 0.35, GLOW["aurora"]), (0.85, 0.7, 0.35, GLOW["synthwave"])])
    shadow(c, a, (pad, pad), blur=30, offset=(0, 16), alpha=180)
    shadow(c, card, (pad + a.width + gap, pad), blur=30, offset=(0, 16), alpha=180)
    save(c, "post-processing.png")


def single(name, out, crop=None, f=0.75):
    w = scaled(window(name, crop_h=crop), f)
    pad = 56
    c = backdrop(w.width + 2 * pad, w.height + 2 * pad + 20,
                 [(0.2, 0.3, 0.45, GLOW["custom"]), (0.85, 0.75, 0.4, GLOW["magma"])])
    shadow(c, w, (pad, pad), blur=28, offset=(0, 16), alpha=180)
    save(c, out)


def sheet():
    a = scaled(cut("sheet-dark", radius=28), 0.9)
    b = scaled(cut("sheet-light", radius=28), 0.9)
    pad, gap = 60, 50
    c = backdrop(a.width + b.width + 2 * pad + gap, a.height + 2 * pad + 20,
                 [(0.2, 0.5, 0.4, GLOW["ember"]), (0.8, 0.5, 0.4, GLOW["ice"])])
    shadow(c, a, (pad, pad), blur=24, offset=(0, 12), alpha=180)
    shadow(c, b, (pad + a.width + gap, pad), blur=24, offset=(0, 12), alpha=180)
    save(c, "shortcut-sheet.png")


# ── the moving capsule ──────────────────────────────────────────────────────
def animation():
    if not shutil.which("ffmpeg"):
        print("no ffmpeg: skipping the animation")
        return
    frames = sorted(f[len("frame-a-"):-4] for f in os.listdir(RAW) if f.startswith("frame-a-"))
    if not frames:
        return
    tmp = tempfile.mkdtemp()
    first = cut("frame-a-" + frames[0])
    f = 0.75
    kw, kh = round(first.width * f), round(first.height * f)
    pad, gap = 40, 26
    W, H = kw + 2 * pad, 3 * kh + 2 * gap + 2 * pad
    base = backdrop(W, H, [(0.2, 0.2, 0.5, GLOW["magma"]), (0.8, 0.5, 0.5, GLOW["custom"]),
                           (0.3, 0.9, 0.5, GLOW["aurora"])])
    for i, n in enumerate(frames):
        c = base.copy()
        for j, lane in enumerate("abc"):
            k = scaled(cut(f"frame-{lane}-{n}"), f)
            shadow(c, k, (pad, pad + j * (kh + gap)), blur=14, offset=(0, 6), alpha=170)
        c.convert("RGB").save(os.path.join(tmp, f"{i:03d}.png"))
    out = os.path.join(OUT, "capsule.gif")
    subprocess.run([
        "ffmpeg", "-y", "-loglevel", "error", "-framerate", "12", "-i", os.path.join(tmp, "%03d.png"),
        "-filter_complex",
        "[0:v]split[a][b];[a]palettegen=max_colors=128:stats_mode=full[p];[b][p]paletteuse=dither=sierra2_4a",
        "-loop", "0", out,
    ], check=True)
    shutil.rmtree(tmp)
    print(f"capsule.gif: {W}x{H}, {os.path.getsize(out) // 1024} KB")


if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True)
    only = sys.argv[3:] or ["hero", "wall", "tour", "setup", "states", "cleanup", "speech",
                            "history", "sheet", "animation"]
    for job in only:
        {
            "hero": hero, "wall": wall, "tour": tour, "setup": setup, "states": states,
            "cleanup": cleanup, "sheet": sheet, "animation": animation,
            "speech": lambda: single("page-speech-dark", "speech.png", crop=1640, f=0.7),
            "history": lambda: two("page-history-dark", "page-history-light", "history.png", crop=900),
        }[job]()
