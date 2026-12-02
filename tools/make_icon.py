"""Writes assets/rust_spot.ico, the installer and shortcut icon.

Same design as app_icon() in src/main.rs (a blue disc with three bars),
drawn at 256 px so it stays sharp. Run: python tools/make_icon.py
"""
import math
import sys
from pathlib import Path

from PIL import Image

N = 256
S = N / 64  # main.rs draws on a 64 px grid
BLUE = (64, 201, 255)
BARS = [(19, 26), (29, 18), (39, 30)]  # (left x, top y), down to y = 44


def main(out):
    img = Image.new("RGBA", (N, N))
    px = img.load()
    c = (N - 1) / 2
    for y in range(N):
        for x in range(N):
            d = math.hypot(x - c, y - c)
            alpha = min(max(c + 0.5 - d, 0.0), 1.0)
            if alpha == 0:
                continue
            gx, gy = x / S, y / S
            bar = any(bx <= gx < bx + 6 and top <= gy <= 44 for bx, top in BARS)
            rgb = (0, 0, 0) if bar else BLUE
            px[x, y] = (*rgb, int(alpha * 255))
    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent.parent / "assets" / "rust_spot.ico")
