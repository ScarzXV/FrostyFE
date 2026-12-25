"""Draws the installer's two pictures (side.bmp, head.bmp). Only needed to change them."""
from PIL import Image, ImageDraw, ImageFilter
import math

def sky(w, h):
    s = Image.new("RGB", (w, h), (20, 26, 43))
    for x, y, r, c in [(.15, .9, .75, (58, 74, 140)), (.95, .15, .6, (120, 74, 150)), (.2, .1, .45, (40, 110, 140))]:
        b = Image.new("L", (w, h)); R = r * max(w, h) * .6
        ImageDraw.Draw(b).ellipse([x * w - R, y * h - R, x * w + R, y * h + R], fill=170)
        s.paste(Image.new("RGB", (w, h), c), (0, 0), b.filter(ImageFilter.GaussianBlur(R * .55)))
    return s
def flake(im, cx, cy, r, w):
    d = ImageDraw.Draw(im)
    for k in range(6):
        a = math.radians(60 * k + 90); p = lambda t, da=0, l=0: (cx + math.cos(a) * r * t + math.cos(a + da) * l, cy + math.sin(a) * r * t + math.sin(a + da) * l)
        d.line([(cx, cy), p(1)], fill=(214, 236, 255), width=w)
        for da in (.8, -.8):
            d.line([p(.58), p(.58, da, r * .32)], fill=(214, 236, 255), width=w)
def make(name, w, h, box, at, r):
    S = 4; im = sky(w * S, h * S)
    m = Image.new("L", im.size); ImageDraw.Draw(m).rounded_rectangle([v * S for v in box], (box[2] - box[0]) * S * .28, fill=255)
    im.paste(Image.blend(im, Image.new("RGB", im.size, (255, 255, 255)), .13), (0, 0), m)
    flake(im, at[0] * S, at[1] * S, r * S, max(5, int(r * S * .085)))
    im.resize((w, h), Image.LANCZOS).save(name)
make("side.bmp", 164, 314, (37, 97, 127, 187), (82, 142), 29)
make("head.bmp", 150, 57, (101, 8, 142, 49), (121.5, 28.5), 13)
