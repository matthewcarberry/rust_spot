"""Writes assets/rust_spot.ico (exe, installer and shortcut icon) from
assets/spotify_icon_256.png, Spotify's official icon.

assets/spotify_icon_*.png are Spotify_Primary_Logo_RGB_Green.png from
Spotify's 2024 icon download (developer.spotify.com/documentation/design),
squared with transparent padding and resized, with no other change.
Run: python tools/make_icon.py
"""
import sys
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).parent.parent


def main(out):
    img = Image.open(ROOT / "assets" / "spotify_icon_256.png").convert("RGBA")
    img.save(out, sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])


if __name__ == "__main__":
    main(Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "assets" / "rust_spot.ico")
