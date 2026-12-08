#!/usr/bin/env python3
"""Generate the deterministic Photo Sort City application icon."""

from __future__ import annotations

import argparse
import math
import struct
import zlib
from pathlib import Path

SIZE = 1024

# Logical coordinates are in the 1024x1024 icon space.
TILE_LEFT = 48
TILE_TOP = 48
TILE_RIGHT = 976
TILE_BOTTOM = 976
TILE_RADIUS = 208

CARD_LEFT = 136
CARD_TOP = 228
CARD_RIGHT = 888
CARD_BOTTOM = 796
CARD_RADIUS = 78

PHOTO_LEFT = 182
PHOTO_TOP = 272
PHOTO_RIGHT = 842
PHOTO_BOTTOM = 750
PHOTO_RADIUS = 48

SKYLINE = (
    (208, 498, 294),
    (314, 404, 408),
    (430, 538, 500),
    (520, 458, 620),
    (640, 378, 728),
    (742, 516, 820),
)


def clamp(value: float, low: float = 0.0, high: float = 1.0) -> float:
    return max(low, min(high, value))


def rounded_coverage(
    x: float,
    y: float,
    left: float,
    top: float,
    right: float,
    bottom: float,
    radius: float,
) -> float:
    """Return an approximate pixel coverage for an anti-aliased rounded rect."""
    inner_x = clamp(x, left + radius, right - radius)
    inner_y = clamp(y, top + radius, bottom - radius)
    distance = math.hypot(x - inner_x, y - inner_y) - radius
    return clamp(0.5 - distance)


def mix(first: tuple[int, int, int], second: tuple[int, int, int], amount: float) -> tuple[int, int, int]:
    return tuple(
        round(first[index] + (second[index] - first[index]) * amount)
        for index in range(3)
    )


def icon_pixel(x: float, y: float) -> tuple[int, int, int, int]:
    tile = rounded_coverage(
        x,
        y,
        TILE_LEFT,
        TILE_TOP,
        TILE_RIGHT,
        TILE_BOTTOM,
        TILE_RADIUS,
    )
    if tile <= 0.0:
        return (0, 0, 0, 0)

    gradient = clamp((x + y) / (SIZE * 2 - 96))
    blue = mix((56, 132, 246), (8, 19, 48), gradient)

    card = rounded_coverage(
        x,
        y,
        CARD_LEFT,
        CARD_TOP,
        CARD_RIGHT,
        CARD_BOTTOM,
        CARD_RADIUS,
    )
    photo = rounded_coverage(
        x,
        y,
        PHOTO_LEFT,
        PHOTO_TOP,
        PHOTO_RIGHT,
        PHOTO_BOTTOM,
        PHOTO_RADIUS,
    )

    if card > 0.0:
        white = (248, 251, 255)
        color = mix(blue, white, card)
        if photo > 0.0:
            sky_amount = clamp((y - PHOTO_TOP) / (PHOTO_BOTTOM - PHOTO_TOP))
            sky = mix((191, 228, 255), (125, 205, 250), sky_amount)
            color = mix(color, sky, photo)

            sun_x = PHOTO_RIGHT - 108
            sun_y = PHOTO_TOP + 96
            sun = clamp(0.5 - (math.hypot(x - sun_x, y - sun_y) - 38))
            if sun > 0.0:
                color = mix(color, (255, 222, 138), sun)

            for left, top, right in SKYLINE:
                building = rounded_coverage(
                    x,
                    y,
                    left,
                    top,
                    right,
                    PHOTO_BOTTOM,
                    7,
                )
                if building > 0.0:
                    color = mix(color, (9, 24, 54), building)

        return (*color, round(tile * 255))

    return (*blue, round(tile * 255))


def render_rgba() -> bytes:
    output = bytearray(SIZE * SIZE * 4)
    cursor = 0
    for y in range(SIZE):
        for x in range(SIZE):
            red, green, blue, alpha = icon_pixel(x + 0.5, y + 0.5)
            output[cursor : cursor + 4] = bytes((red, green, blue, alpha))
            cursor += 4
    return bytes(output)


def png_chunk(kind: bytes, payload: bytes) -> bytes:
    return (
        struct.pack(">I", len(payload))
        + kind
        + payload
        + struct.pack(">I", zlib.crc32(kind + payload) & 0xFFFFFFFF)
    )


def write_png(path: Path, rgba: bytes) -> None:
    raw_lines = b"".join(
        b"\x00" + rgba[row * SIZE * 4 : (row + 1) * SIZE * 4]
        for row in range(SIZE)
    )
    header = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)
    payload = (
        png_chunk(b"IHDR", header)
        + png_chunk(b"IDAT", zlib.compress(raw_lines, 9))
        + png_chunk(b"IEND", b"")
    )
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + payload)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--output",
        type=Path,
        default=Path(__file__).with_name("icon.png"),
    )
    args = parser.parse_args()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    write_png(args.output, render_rgba())


if __name__ == "__main__":
    main()
