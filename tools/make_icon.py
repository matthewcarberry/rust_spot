"""Writes assets/rust_spot.ico, the installer, exe and shortcut icon.

Same design as app_icon() in src/main.rs: a blue rounded square with three
bars, drawn at 256 px so it stays sharp. It's deliberately not a circle or
Spotify green, because Spotify's design rules don't allow app icons that look
like their logo. Run: python tools/make_icon.py
"""
import math
import sys
from pathlib import Path

from PIL import Image

N = 256
S = N / 64  # main.rs draws on a 64 px grid
R, M = 14 * S, 1 * S  # corner radius and margin
BLUE = (64, 201, 255)
BARS = [(18, 26), (29, 16), (40, 32)]  # (left x, top y) on the 64 grid, down to y = 46


def main(out):
    img = Image.new("RGBA", (N, N))
    px = img.load()
    half = N / 2 - M
    for y in range(N):
        for x in range(N):
            fx, fy = x + 0.5, y + 0.5
            qx = abs(fx - N / 2) - (half - R)
            qy = abs(fy - N / 2) - (half - R)
            outside = math.hypot(max(qx, 0), max(qy, 0)) + min(max(qx, qy), 0) - R
            alpha = min(max(0.5 - outside, 0.0), 1.0)
            if alpha == 0:
                continue
            gx, gy = x / S, y / S
            bar = any(bx <= gx < bx + 7 and top <= gy <= 46 for bx, top in BARS)
            rgb = (0, 0, 0) if bar else BLUE
            px[x, y] = (*rgb, int(alpha * 255))
    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).parent.parent / "assets" / "rust_spot.ico")
