"""Draws assets/spyglass.ico and assets/spyglass-256.png. Same shapes as assets/spyglass.svg."""
import math, pathlib
from PIL import Image, ImageDraw

S = 4
N = 256 * S
def mix(a, b, t): return tuple(round(x + (y - x) * t) for x, y in zip(a, b))
def scaled(*v): return [x * S for x in v]

grad = Image.new("RGB", (256, 256))
grad.putdata([mix((23, 56, 88), (8, 23, 47), (x + y) / 510) for y in range(256) for x in range(256)])
mask = Image.new("L", (N, N)); ImageDraw.Draw(mask).rounded_rectangle([0, 0, N - 1, N - 1], 56 * S, fill=255)
icon = Image.new("RGBA", (N, N)); icon.paste(grad.resize((N, N)), (0, 0), mask)
d = ImageDraw.Draw(icon)
d.line(scaled(152, 152, 202, 202), fill="white", width=28 * S)
d.ellipse(scaled(188, 188, 216, 216), fill="white")
d.ellipse(scaled(40, 40, 180, 180), fill="white")
d.ellipse(scaled(60, 60, 160, 160), fill=(13, 37, 64))
water = Image.new("L", (N, N)); w = ImageDraw.Draw(water)
top = [(x * S, (118 - 10 * math.sin((x - 64) / 46 * math.pi)) * S) for x in range(60, 161)]
w.polygon(top + [(160 * S, 170 * S), (60 * S, 170 * S)], fill=255)
lens = Image.new("L", (N, N)); ImageDraw.Draw(lens).ellipse(scaled(63, 63, 157, 157), fill=255)
teal = Image.new("RGB", (1, 256)); teal.putdata([mix((136, 255, 220), (23, 213, 201), min(1, max(0, (y - 105) / 50))) for y in range(256)])
icon.paste(teal.resize((N, N)), (0, 0), Image.composite(water, Image.new("L", (N, N)), lens))
out = pathlib.Path(__file__).resolve().parent.parent / "assets"
big = icon.resize((256, 256), Image.LANCZOS); big.save(out / "spyglass-256.png")
big.save(out / "spyglass.ico", sizes=[(s, s) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)])
