#!/usr/bin/env python3
"""The PS5 tile's art, from kiu/ps5/title-art/: icon-source.* -> icon0.png (512x512)
and background-source.* -> pic0.dds and pic1.dds (3840x2160, BC7 in a DX10 DDS),
the formats PS5 ReXGlue Template's tools/title-art.py makes. link-probe.sh copies
them into the title's sce_sys.

    python3 kiu/ps5/title-art.py

Needs Pillow and etcpak. The art is the user's own copy of the game's, so like the
game's files it stays on the machine that builds the title.
"""

import struct
from pathlib import Path

import etcpak
from PIL import Image

HERE = Path(__file__).resolve().parent
ART = HERE / "title-art"
WIDTH, HEIGHT = 3840, 2160


def source(stem):
    found = sorted(ART.glob(stem + ".*"))
    if not found:
        raise SystemExit(f"title-art.py: no {ART / stem}.*")
    return found[0]


def cover(image, width, height):
    """Scaled to fill width x height, the overflow cut evenly from both sides."""
    scale = max(width / image.width, height / image.height)
    resized = image.resize((round(image.width * scale), round(image.height * scale)), Image.LANCZOS)
    left = (resized.width - width) // 2
    top = (resized.height - height) // 2
    return resized.crop((left, top, left + width, top + height))


def dds_bc7(image):
    rgba = image.convert("RGBA")
    blocks = etcpak.compress_bc7(rgba.tobytes(), rgba.width, rgba.height)
    linear_size = (rgba.width // 4) * (rgba.height // 4) * 16
    assert len(blocks) == linear_size
    flags = 0x1 | 0x2 | 0x4 | 0x1000 | 0x20000 | 0x80000
    header = struct.pack("<4sIIIIIII11I", b"DDS ", 124, flags, rgba.height, rgba.width, linear_size, 1, 1, *([0] * 11))
    pixel_format = struct.pack("<II4sIIIII", 32, 0x4, b"DX10", 0, 0, 0, 0, 0)
    caps = struct.pack("<IIIII", 0x1000, 0, 0, 0, 0)
    dx10 = struct.pack("<IIIII", 98, 3, 0, 1, 1)  # BC7_UNORM, 2D, one image, straight alpha
    return header + pixel_format + caps + dx10 + blocks


def main():
    icon = cover(Image.open(source("icon-source")).convert("RGB"), 512, 512)
    icon.save(HERE / "icon0.png", optimize=True)
    print(f"wrote {HERE / 'icon0.png'}")
    data = dds_bc7(cover(Image.open(source("background-source")).convert("RGB"), WIDTH, HEIGHT))
    for name in ("pic0.dds", "pic1.dds"):
        (HERE / name).write_bytes(data)
        print(f"wrote {HERE / name} ({len(data)} bytes)")


if __name__ == "__main__":
    main()
