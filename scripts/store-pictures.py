"""Puts pictures of the guide on a background for the page in the Microsoft Store.
Run scripts/screenshots.ps1 first. The result is in dist/store/pictures."""
import pathlib
from PIL import Image, ImageDraw, ImageFilter

ROOT = pathlib.Path(__file__).resolve().parent.parent
FROM, TO = ROOT / "screenshots" / "help", ROOT / "dist" / "store" / "pictures"
SIZE = (1920, 1080)
# Name for the Store, then the pictures of the guide from left to right.
PICTURES = [
    ("1-editor", ["editor"]),
    ("2-capture", ["capture"]),
    ("3-start", ["home", "panel"]),
    ("4-transcript", ["transcript"]),
    ("5-record", ["audio", "video"]),
    ("6-history", ["history"]),
    ("7-text", ["text"]),
    ("8-settings", ["settings"]),
]


def background():
    small = Image.new("RGB", (192, 108))
    a, b = (214, 236, 236), (120, 176, 188)
    small.putdata([tuple(round(p + (q - p) * (x / 191 + y / 107) / 2) for p, q in zip(a, b)) for y in range(108) for x in range(192)])
    return small.resize(SIZE, Image.BICUBIC)


def rounded(size, radius):
    mask = Image.new("L", (size[0] * 2, size[1] * 2))
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, size[0] * 2 - 1, size[1] * 2 - 1], radius * 2, fill=255)
    return mask.resize(size, Image.LANCZOS)


TO.mkdir(parents=True, exist_ok=True)
for name, parts in PICTURES:
    shots = [Image.open(FROM / f"{part}.png").convert("RGB") for part in parts]
    gap, room = 70, (1800, 990)
    scale = min(1, room[1] / max(s.height for s in shots), (room[0] - gap * (len(shots) - 1)) / sum(s.width for s in shots))
    shots = [s.resize((round(s.width * scale), round(s.height * scale)), Image.LANCZOS) if scale < 1 else s for s in shots]
    page = background()
    left = (SIZE[0] - sum(s.width for s in shots) - gap * (len(shots) - 1)) // 2
    for shot in shots:
        top, mask = (SIZE[1] - shot.height) // 2, rounded(shot.size, 12)
        shadow = Image.new("L", SIZE)
        shadow.paste(mask.point(lambda v: v * 90 // 255), (left, top + 14))
        page.paste((10, 40, 55), (0, 0), shadow.filter(ImageFilter.GaussianBlur(22)))
        page.paste(shot, (left, top), mask)
        left += shot.width + gap
    page.save(TO / f"{name}.png", optimize=True)
    print(name, page.size)
Image.open(ROOT / "assets" / "spyglass-256.png").resize((300, 300), Image.LANCZOS).save(TO / "tile-300.png")
