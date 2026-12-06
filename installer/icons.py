"""Extract the PNG images of assets/app.ico for the macOS / Linux packages.

    python3 installer/icons.py <out_dir>             # <out_dir>/<size>.png
    python3 installer/icons.py <out_dir> --iconset   # macOS AppIcon.iconset names

app.ico (drawn from assets/logo.svg) holds PNG-encoded images 16-256 px;
the Windows exe embeds it (build.rs), the other platforms get the same
pixels from here, so the icon has one source.
"""

import os
import struct
import sys

ICO = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "assets", "app.ico")

# macOS iconset file name -> pixel size.
ICONSET = {
    "icon_16x16.png": 16,
    "icon_16x16@2x.png": 32,
    "icon_32x32.png": 32,
    "icon_32x32@2x.png": 64,
    "icon_128x128.png": 128,
    "icon_128x128@2x.png": 256,
    "icon_256x256.png": 256,
}


def images():
    data = open(ICO, "rb").read()
    count = struct.unpack_from("<H", data, 4)[0]
    out = {}
    for i in range(count):
        w, _h, _c, _r, _p, _b, size, offset = struct.unpack_from("<BBBBHHII", data, 6 + 16 * i)
        png = data[offset:offset + size]
        if not png.startswith(b"\x89PNG\r\n\x1a\n"):
            sys.exit(f"{ICO}: image {i} is not PNG-encoded")
        out[w or 256] = png
    return out


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    out_dir = sys.argv[1]
    os.makedirs(out_dir, exist_ok=True)
    pngs = images()
    names = ICONSET if "--iconset" in sys.argv[2:] else {f"{s}.png": s for s in pngs}
    for name, size in names.items():
        with open(os.path.join(out_dir, name), "wb") as f:
            f.write(pngs[size])


if __name__ == "__main__":
    main()
