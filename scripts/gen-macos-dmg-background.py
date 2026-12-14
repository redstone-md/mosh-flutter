#!/usr/bin/env python3
"""Generates macos/packaging/dmg-background.png.

The DMG installer window background: create-dmg lays out the app icon
(left) and the Applications symlink (right) over this image. Palette comes
from the app's dark theme in lib/src/app/mosh_palette.dart
(surfaceContainerLowest #1e1b18 to surface #282421, primaryContainer
saffron #f2b34c) so the installer matches the app and its icon.

Standard library only: the image is encoded with zlib, so regeneration
needs nothing beyond python3.
"""

import pathlib
import struct
import zlib

# @2x of create-dmg's 660x400 window (retina rendering on macOS).
W, H = 1320, 800

# The app's dark palette.
TOP = (0x1E, 0x1B, 0x18)
BOTTOM = (0x28, 0x24, 0x21)
SAFFRON = (0xF2, 0xB3, 0x4C)
GLOW_ALPHA = 0.14
ARROW_ALPHA = 0.9

# Layout, in @2x coordinates: app icon slot at (180, 190) in 1x, the
# Applications drop link at (480, 190). The 128 pt icons end at x = 488 and
# start at x = 832, so the arrow keeps clear of both.
ARROW_Y = 380
ARROW_X0 = 596
ARROW_X1 = 724
ARROW_HEAD = 34
ARROW_HALF = 4
# The strokes of the arrow: the shaft and the two arms of an open head.
ARROW_STROKES = (
    (ARROW_X0, ARROW_Y, ARROW_X1, ARROW_Y),
    (ARROW_X1 - ARROW_HEAD, ARROW_Y - ARROW_HEAD, ARROW_X1, ARROW_Y),
    (ARROW_X1 - ARROW_HEAD, ARROW_Y + ARROW_HEAD, ARROW_X1, ARROW_Y),
)
GLOW_CENTER = (360, 380)
GLOW_RADIUS = 360


def lerp(a, b, t):
    return a + (b - a) * t


def background(x, y):
    """Base pixel: vertical dark gradient + one soft saffron glow."""
    t = y / (H - 1)
    r = lerp(TOP[0], BOTTOM[0], t)
    g = lerp(TOP[1], BOTTOM[1], t)
    b = lerp(TOP[2], BOTTOM[2], t)

    dx = x - GLOW_CENTER[0]
    dy = y - GLOW_CENTER[1]
    dist = (dx * dx + dy * dy) ** 0.5
    if dist < GLOW_RADIUS:
        falloff = 1 - dist / GLOW_RADIUS
        a = GLOW_ALPHA * falloff * falloff
        r = r * (1 - a) + SAFFRON[0] * a
        g = g * (1 - a) + SAFFRON[1] * a
        b = b * (1 - a) + SAFFRON[2] * a

    return r, g, b


def stroke_distance(x, y, stroke):
    """Distance from a pixel to one stroke's centre line."""
    x0, y0, x1, y1 = stroke
    dx, dy = x1 - x0, y1 - y0
    t = ((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy)
    t = min(1.0, max(0.0, t))
    return ((x - x0 - t * dx) ** 2 + (y - y0 - t * dy) ** 2) ** 0.5


def arrow_blend(x, y, r, g, b):
    """Draws the saffron arrow pointing at the Applications slot: round
    caps and joins, with one pixel of smoothing at the edge."""
    if not (
        ARROW_X0 - 8 <= x <= ARROW_X1 + 8
        and abs(y - ARROW_Y) <= ARROW_HEAD + 8
    ):
        return r, g, b
    dist = min(stroke_distance(x, y, stroke) for stroke in ARROW_STROKES)
    a = ARROW_ALPHA * min(1.0, max(0.0, ARROW_HALF + 0.5 - dist))
    return (
        r * (1 - a) + SAFFRON[0] * a,
        g * (1 - a) + SAFFRON[1] * a,
        b * (1 - a) + SAFFRON[2] * a,
    )


def png_chunk(tag, data):
    payload = tag + data
    return (
        struct.pack(">I", len(data))
        + payload
        + struct.pack(">I", zlib.crc32(payload) & 0xFFFFFFFF)
    )


def encode(pixels):
    """pixels: flat RGBA buffer, W*H*4 bytes."""
    stride = W * 4
    raw = b"".join(
        b"\x00" + pixels[y * stride : (y + 1) * stride] for y in range(H)
    )
    ihdr = struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0)
    return b"".join(
        (
            b"\x89PNG\r\n\x1a\n",
            png_chunk(b"IHDR", ihdr),
            png_chunk(b"IDAT", zlib.compress(raw, 9)),
            png_chunk(b"IEND", b""),
        )
    )


def main():
    pixels = bytearray()
    for y in range(H):
        for x in range(W):
            r, g, b = background(x, y)
            r, g, b = arrow_blend(x, y, r, g, b)
            pixels += bytes(
                (int(r + 0.5), int(g + 0.5), int(b + 0.5), 0xFF)
            )

    out = pathlib.Path(__file__).resolve().parents[1] / "macos" / "packaging"
    out.mkdir(parents=True, exist_ok=True)
    target = out / "dmg-background.png"
    target.write_bytes(encode(pixels))
    print(f"wrote {target} ({W}x{H})")


if __name__ == "__main__":
    main()
