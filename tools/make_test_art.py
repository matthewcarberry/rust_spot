#!/usr/bin/env python3
"""Writes ten 640x640 JPEG covers to the given folder for the CI memory test."""
import os, random, sys
from PIL import Image, ImageDraw

out = sys.argv[1] if len(sys.argv) > 1 else "art"
os.makedirs(out, exist_ok=True)
random.seed(1)
for i in range(10):
    im = Image.new("RGB", (640, 640), tuple(random.randrange(255) for _ in range(3)))
    d = ImageDraw.Draw(im)
    for _ in range(200):
        x, y = random.randrange(600), random.randrange(600)
        d.ellipse([x, y, x + random.randrange(20, 120), y + random.randrange(20, 120)],
                  fill=tuple(random.randrange(255) for _ in range(3)))
    im.save(os.path.join(out, f"{i}.jpg"), quality=88)
