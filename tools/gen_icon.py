#!/usr/bin/env python3
"""Draws the app icon (assets/icon/icon_1024.png). Run from the repo root."""
import math
from PIL import Image, ImageDraw

S = 1024
img = Image.new("RGBA", (S, S), (0, 0, 0, 0))
d = ImageDraw.Draw(img)
# rounded square background with a sky gradient
mask = Image.new("L", (S, S), 0)
ImageDraw.Draw(mask).rounded_rectangle([40, 40, S - 40, S - 40], radius=200, fill=255)
bg = Image.new("RGBA", (S, S))
bd = ImageDraw.Draw(bg)
for y in range(S):
    t = y / S
    c = (int(64 + (250 - 64) * t), int(148 + (190 - 148) * t), int(196 + (150 - 196) * t), 255)
    bd.line([(0, y), (S, y)], fill=c)
# sun
bd.ellipse([620, 180, 820, 380], fill=(255, 240, 200, 255))
# ridge
pts = [(0, S)]
for x in range(0, S + 8, 8):
    y = 690 - 210 * math.exp(-((x - 430) / 230) ** 2) - 40 * math.sin(x / 90)
    pts.append((x, y))
pts.append((S, S))
bd.polygon(pts, fill=(122, 78, 46, 255))
bd.line(pts[1:-1], fill=(214, 168, 112, 255), width=18)
# bike silhouette in the air
cx, cy, a = 520, 360, -0.25
def r(px, py):
    return (cx + px * math.cos(a) - py * math.sin(a), cy + px * math.sin(a) + py * math.cos(a))
for wx in (-120, 125):
    x, y = r(wx, 70)
    bd.ellipse([x - 62, y - 62, x + 62, y + 62], outline=(25, 25, 28, 255), width=22)
bd.polygon([r(-100, 0), r(-150, -25), r(60, -40), r(110, -10), r(30, 40), r(-60, 40)], fill=(255, 138, 42, 255))
bd.line([r(95, -30), r(125, 70)], fill=(40, 40, 46, 255), width=20)
bd.line([r(-40, 30), r(-120, 70)], fill=(40, 40, 46, 255), width=20)
bd.line([r(-30, -40), r(10, -140)], fill=(40, 110, 190, 255), width=44)
hx, hy = r(25, -175)
bd.ellipse([hx - 38, hy - 38, hx + 38, hy + 38], fill=(245, 245, 245, 255))
img.paste(bg, (0, 0), mask)
img.save("assets/icon/icon_1024.png")
print("ok")
