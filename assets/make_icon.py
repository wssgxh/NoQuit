"""Generates the NoQuit app icon: dark rounded square, white progress ring, "⌘Q".

Usage: python3 assets/make_icon.py   ->  writes assets/AppIcon.icns
"""

import math
import os
import shutil
import subprocess
import sys

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
SIZE = 1024
SS = 4  # supersampling factor for anti-aliasing


def draw(size: int) -> Image.Image:
    s = size * SS
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))

    # macOS icon grid: content area ~824/1024, corner radius ~185/1024
    pad = round(s * 100 / 1024)
    radius = round(s * 185 / 1024)
    box = (pad, pad, s - pad, s - pad)

    # Vertical gradient background
    grad = Image.new("RGBA", (s, s))
    gd = ImageDraw.Draw(grad)
    top, bottom = (58, 64, 82), (22, 24, 32)
    for y in range(s):
        t = y / (s - 1)
        c = tuple(round(top[i] + (bottom[i] - top[i]) * t) for i in range(3))
        gd.line([(0, y), (s, y)], fill=c + (255,))
    mask = Image.new("L", (s, s), 0)
    ImageDraw.Draw(mask).rounded_rectangle(box, radius=radius, fill=255)
    img.paste(grad, (0, 0), mask)

    # Draw the foreground on separate layers and composite them: drawing a translucent
    # color straight onto RGBA replaces pixels instead of blending
    fg = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    track = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(fg)
    cx = cy = s / 2
    r = s * 0.27
    w = round(s * 0.055)
    ring = (cx - r, cy - r, cx + r, cy + r)
    # Track + progress (300° clockwise from 12 o'clock)
    ImageDraw.Draw(track).arc(ring, 0, 360, fill=(255, 255, 255, 50), width=w)
    d.arc(ring, -90, 210, fill=(255, 255, 255, 245), width=w)
    # Round caps

    for deg in (-90, 210):
        a = math.radians(deg)
        rr = w / 2 - 1
        # PIL arcs grow inward, so the cap centers sit at r - w/2
        px = cx + (r - w / 2) * math.cos(a)
        py = cy + (r - w / 2) * math.sin(a)
        d.ellipse((px - rr, py - rr, px + rr, py + rr), fill=(255, 255, 255, 245))

    # "⌘Q" in the middle
    font = ImageFont.truetype("/System/Library/Fonts/SFNSRounded.ttf", round(s * 0.17))
    try:
        font.set_variation_by_name("Semibold")
    except Exception:
        pass
    text = "⌘Q"
    tb = d.textbbox((0, 0), text, font=font)
    tw, th = tb[2] - tb[0], tb[3] - tb[1]
    d.text((cx - tw / 2 - tb[0], cy - th / 2 - tb[1]), text, font=font, fill=(255, 255, 255, 245))

    img = Image.alpha_composite(img, track)
    img = Image.alpha_composite(img, fg)
    return img.resize((size, size), Image.LANCZOS)


def main() -> None:
    iconset = os.path.join(HERE, "AppIcon.iconset")
    shutil.rmtree(iconset, ignore_errors=True)
    os.makedirs(iconset)
    big = draw(SIZE)
    for pt in (16, 32, 128, 256, 512):
        for scale in (1, 2):
            px = pt * scale
            name = f"icon_{pt}x{pt}{'@2x' if scale == 2 else ''}.png"
            big.resize((px, px), Image.LANCZOS).save(os.path.join(iconset, name))
    big.save(os.path.join(HERE, "AppIcon.png"))
    out = os.path.join(HERE, "AppIcon.icns")
    subprocess.run(["iconutil", "-c", "icns", iconset, "-o", out], check=True)
    shutil.rmtree(iconset)
    print(f"Wrote {out}")


if __name__ == "__main__":
    sys.exit(main())
