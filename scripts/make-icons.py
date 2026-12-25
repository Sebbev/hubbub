#!/usr/bin/env python3
"""Makes every icon from the logo below. Only needed when the logo changes.

Runs on macOS, with the sips and iconutil that come with it.
"""
import os, struct, subprocess, tempfile, zlib

OUT = os.path.join(os.path.dirname(__file__), "../crates/app/assets/logo")
MINT, CORAL, CREAM = "#6fdcbd", "#ff7a68", "#fff6e6"


def bubble(color):
    """Half of the H: a speech bubble with an arm that ends at the middle."""
    return (
        f'<path fill="{color}" d="M338 244a78 78 0 0 1 78 78V442H512a70 70 0 0 1 0 140H416V702'
        "a78 78 0 0 1-78 78H226c-16 0-22-14-12-26 30-36 46-74 46-122V322a78 78 0 0 1 78-78Z\"/>"
    )


def svg(box, body):
    return f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box}" width="1024" height="1024">{body}</svg>\n'


def halves(left, right):
    return bubble(left) + f'<g transform="rotate(180 512 512)">{bubble(right)}</g>'


LOGO = (
    '<defs><linearGradient id="back" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2c2f3a"/>'
    '<stop offset="1" stop-color="#15161b"/></linearGradient></defs>'
    '<rect x="100" y="100" width="824" height="824" rx="186" fill="url(#back)"/>'
    + halves(MINT, CORAL)
    + f'<circle cx="512" cy="512" r="70" fill="{CREAM}"/>'
)
# One color, with the hub as a hole. macOS colors it to fit the menu bar.
MENU = (
    '<defs><mask id="hub"><rect width="1024" height="1024" fill="#fff"/>'
    '<circle cx="512" cy="512" r="46" fill="#000"/></mask></defs>'
    f'<g mask="url(#hub)">{halves("#000", "#000")}</g>'
)


def render(source, size, to):
    subprocess.run(
        ["sips", "-s", "format", "png", "-z", str(size), str(size), source, "--out", to],
        check=True, capture_output=True, timeout=30,
    )
    return open(to, "rb").read()


def pixels(png):
    """The rows of an 8-bit RGBA picture."""
    at, data = 8, b""
    while at < len(png):
        length, kind = struct.unpack(">I4s", png[at : at + 8])
        body = png[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            width, height, depth, color = struct.unpack(">IIBB", body[:10])
            assert (depth, color) == (8, 6), "expected 8-bit RGBA"
        elif kind == b"IDAT":
            data += body
        at += length + 12
    data, step = zlib.decompress(data), width * 4
    rows, above = [], bytearray(step)
    for y in range(height):
        method, *row = data[y * (step + 1) : (y + 1) * (step + 1)]
        for x in range(step):
            a = row[x - 4] if x >= 4 else 0
            b, c = above[x], above[x - 4] if x >= 4 else 0
            p = a + b - c
            paeth = min((abs(p - a), 0, a), (abs(p - b), 1, b), (abs(p - c), 2, c))[2]
            row[x] = (row[x] + (0, a, b, (a + b) // 2, paeth)[method]) & 255
        above = bytearray(row)
        rows.append(above)
    return rows


def bitmap(png):
    """The older picture format that every Windows program can read from an .ico."""
    rows = pixels(png)
    size = len(rows)
    out = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    for row in reversed(rows):
        for x in range(0, len(row), 4):
            r, g, b, a = row[x : x + 4]
            out += bytes((b, g, r, a))
    return out + bytes((size + 31) // 32 * 4 * size)


def ico(images):
    head, body, at = struct.pack("<HHH", 0, 1, len(images)), b"", 6 + 16 * len(images)
    for size, data in images:
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), at + len(body))
        body += data
    return head + body


with tempfile.TemporaryDirectory() as tmp:
    path = lambda name: os.path.join(tmp, name)
    write = lambda to, text: open(to, "w").write(text)
    write(os.path.join(OUT, "hubbub.svg"), svg("0 0 1024 1024", LOGO))
    # Windows has no margin around its icons.
    write(path("full.svg"), svg("96 96 832 832", LOGO))
    write(path("menu.svg"), svg("132 132 760 760", MENU))

    os.mkdir(path("hubbub.iconset"))
    for size in (16, 32, 128, 256, 512):
        for scale, mark in ((1, ""), (2, "@2x")):
            name = path(f"hubbub.iconset/icon_{size}x{size}{mark}.png")
            render(os.path.join(OUT, "hubbub.svg"), size * scale, name)
    subprocess.run(
        ["iconutil", "-c", "icns", path("hubbub.iconset"), "-o", os.path.join(OUT, "hubbub.icns")],
        check=True,
    )
    images = []
    for size in (16, 20, 24, 32, 40, 48, 64, 256):
        png = render(path("full.svg"), size, path("one.png"))
        images.append((size, png if size == 256 else bitmap(png)))
    open(os.path.join(OUT, "hubbub.ico"), "wb").write(ico(images))
    render(path("full.svg"), 32, os.path.join(OUT, "tray.png"))
    render(path("menu.svg"), 36, os.path.join(OUT, "menu.png"))
print("Made the icons in crates/app/assets/logo")
