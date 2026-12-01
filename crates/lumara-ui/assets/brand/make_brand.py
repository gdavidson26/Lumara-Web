"""Rebuilds Lumara's brand images from the two source files.

Usage (from the repository root, Python 3 with Pillow and NumPy):

    python crates/lumara-ui/assets/brand/make_brand.py

Reads  source/lumara-mark.webp      the small L on a transparent background
       source/lumara-logo-full.webp the L and the LUMARA wordmark on dark art
Writes every derived file in this folder (see README.md) and refreshes the
splash image inlined in both HTML shells (between the LUMARA-SPLASH markers),
so the shells always match the source art.
"""

import base64
import re
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
SHELLS = [
    ROOT / "crates/lumara-app/index.html",
    ROOT / "crates/lumara-app/tv/index.html",
]
# Lumara's dark background, behind the iOS icon (iOS fills transparency black).
DARK = (11, 12, 16, 255)


def load_mark() -> Image.Image:
    mark = Image.open(HERE / "source/lumara-mark.webp").convert("RGBA")
    # The export leaves a faint haze (alpha < 16) around the mark; clear it so
    # small icons don't get a grey smudge and the crop is tight.
    px = np.asarray(mark).copy()
    px[px[:, :, 3] < 16] = 0
    mark = Image.fromarray(px, "RGBA")
    return mark.crop(mark.getchannel("A").getbbox())


def square(img: Image.Image, pad: float, size: int, bg=(0, 0, 0, 0)) -> Image.Image:
    """Centres `img` on a square canvas with `pad` (share of the side) each side."""
    side = int(max(img.size) * (1 + 2 * pad))
    canvas = Image.new("RGBA", (side, side), bg)
    canvas.alpha_composite(img, ((side - img.width) // 2, (side - img.height) // 2))
    return canvas.resize((size, size), Image.LANCZOS)


def main() -> None:
    mark = load_mark()
    square(mark, 0.04, 1024).save(HERE / "lumara-mark-1024.png", optimize=True)
    square(mark, 0.04, 512).save(HERE / "icon-512.png", optimize=True)
    square(mark, 0.04, 192).save(HERE / "icon-192.png", optimize=True)
    square(mark, 0.03, 32).save(HERE / "favicon-32.png", optimize=True)
    square(mark, 0.02, 256).save(HERE / "favicon.ico", sizes=[(16, 16), (32, 32), (48, 48)])
    square(mark, 0.16, 180, DARK).save(HERE / "apple-touch-icon.png", optimize=True)
    height = 96
    width = round(mark.width * height / mark.height)
    mark.resize((width, height), Image.LANCZOS).save(HERE / "lumara-mark-96.png", optimize=True)

    full = Image.open(HERE / "source/lumara-logo-full.webp").convert("RGB")
    # Re-encoded for the web: about 22 KB and visually identical (PSNR > 50 dB).
    full.save(HERE / "lumara-splash.webp", quality=88, method=6)
    # TV launch screens want 1920x1080: scale to the width, crop the middle.
    scaled = full.resize((1920, round(full.height * 1920 / full.width)), Image.LANCZOS)
    top = (scaled.height - 1080) // 2
    scaled.crop((0, top, 1920, top + 1080)).save(HERE / "lumara-splash-1920x1080.png", optimize=True)

    uri = "data:image/webp;base64," + base64.b64encode(
        (HERE / "lumara-splash.webp").read_bytes()
    ).decode("ascii")
    marker = re.compile(r"(/\* LUMARA-SPLASH \*/ url\(\")[^\"]*(\"\))")
    for shell in SHELLS:
        text = shell.read_text(encoding="utf-8")
        new, n = marker.subn(lambda m: m.group(1) + uri + m.group(2), text)
        if n != 1:
            raise SystemExit(f"{shell}: expected one LUMARA-SPLASH marker, found {n}")
        shell.write_text(new, encoding="utf-8", newline="\n")
    print("brand images and HTML shells updated")


if __name__ == "__main__":
    main()
