"""Draws the Klipp app icon in the macOS 26 "Liquid Glass" style.

Two stacked clippings with one clip on an indigo tile: the stack says "history".
Each layer is a translucent sheet with a vertical gradient, a directional rim light
(bright top-left, dim bottom-right), a broad reflection and a soft drop shadow.
Small sizes are drawn with their own, simpler detail instead of being shrunk:

    16 px: two heavy lines, opaque colours, no shadows or reflections
    32 px: two thick lines, one soft shadow, no reflections
    64 px and up: three lines, full rendering

All geometry is in a 1024 x 1024 grid. Shapes are anti-aliased with signed distance
fields; shadows use the exact blur of a straight edge (erfc). Standard library only.

Usage:
  python3 scripts/make_icon.py OUT.png SIZE      # one PNG
  python3 scripts/make_icon.py --all app/icons   # every PNG Tauri needs, plus an
                                                 # .iconset folder for `iconutil`
  python3 scripts/make_icon.py --tray OUT.png    # 44 px menu-bar template icon
  python3 scripts/make_icon.py --trays DIR       # every menu-bar variant (update dot, Linux white)
"""

import math
import os
import struct
import sys
import zlib


def hex_rgb(h):
    h = h.lstrip("#")
    return tuple(int(h[i : i + 2], 16) / 255 for i in (0, 2, 4))


def lerp(a, b, t):
    return a + (b - a) * t


def lerp_rgb(c0, c1, t):
    return tuple(lerp(x, y, t) for x, y in zip(c0, c1))


def clamp01(v):
    return 0.0 if v < 0 else 1.0 if v > 1 else v


class RRect:
    """Rounded rectangle in 1024-space."""

    def __init__(self, x0, y0, x1, y1, r):
        self.x0, self.y0, self.x1, self.y1, self.r = x0, y0, x1, y1, r
        self.cx, self.cy = (x0 + x1) / 2, (y0 + y1) / 2
        self.hx, self.hy = (x1 - x0) / 2 - r, (y1 - y0) / 2 - r

    def shifted(self, dx, dy):
        return RRect(self.x0 + dx, self.y0 + dy, self.x1 + dx, self.y1 + dy, self.r)

    def sdf(self, x, y):
        """(signed distance, outward normal x, outward normal y). Negative inside."""
        qx = abs(x - self.cx) - self.hx
        qy = abs(y - self.cy) - self.hy
        sx = 1.0 if x >= self.cx else -1.0
        sy = 1.0 if y >= self.cy else -1.0
        if qx > 0 and qy > 0:
            length = math.hypot(qx, qy)
            return length - self.r, sx * qx / length, sy * qy / length
        # On a straight edge (or inside): distance to the nearest side.
        if qx > qy:
            return qx - self.r, sx, 0.0
        return qy - self.r, 0.0, sy

    def t(self, y):
        """0 at the top edge, 1 at the bottom edge."""
        return clamp01((y - self.y0) / (self.y1 - self.y0))


def coverage(d, px_per_unit):
    """Anti-aliased coverage of a pixel whose centre is `d` units from an edge."""
    return clamp01(0.5 - d * px_per_unit)


def shadow(d, sigma):
    """Coverage of a shape blurred by a Gaussian of `sigma` units, at distance d."""
    return 0.5 * math.erfc(d / (sigma * math.sqrt(2)))


def ellipse_glow(x, y, cx, cy, rx, ry):
    v = 1 - ((x - cx) / rx) ** 2 - ((y - cy) / ry) ** 2
    return v * v if v > 0 else 0.0


def light(nx, ny):
    """1 for edges facing the top-left light, 0 for edges facing away."""
    return clamp01((-nx - ny) / math.sqrt(2))


# --- artwork ----------------------------------------------------------------

TILE = RRect(64, 64, 960, 960, 200)
BACK = RRect(352, 168, 808, 760, 64)
FRONT = RRect(216, 272, 688, 872, 64)
CLIP = RRect(336, 208, 568, 336, 52)
CLIP_GLINT = RRect(360, 220, 544, 238, 9)

TILE_STOPS = [hex_rgb("#777AFF"), hex_rgb("#5146DF"), hex_rgb("#342A9C")]


def detail_for(size):
    if size <= 16:
        return dict(
            lines=[(520, 300, 96), (700, 300, 96)], front_alpha=1.0, back_alpha=0.90,
            shadows=False, reflections=False, bevels=False, solid_marks=True, front_shadow=None,
        )
    if size <= 32:
        return dict(
            lines=[(500, 320, 64), (660, 220, 64)], front_alpha=0.98, back_alpha=0.86,
            shadows=False, reflections=False, bevels=True, solid_marks=True,
            front_shadow=(8, 8, 0.14),
        )
    return dict(
        lines=[(470, 320, 40), (570, 320, 40), (670, 210, 40)], front_alpha=1.0, back_alpha=1.0,
        shadows=True, reflections=True, bevels=True, solid_marks=False, front_shadow=(16, 18, 0.22),
    )


def make_painter(size):
    d = detail_for(size)
    lines = [RRect(288, y - t / 2, 288 + w, y + t / 2, t / 2) for y, w, t in d["lines"]]
    tile_shadow = TILE.shifted(0, 16)
    back_shadow = BACK.shifted(0, 12)
    clip_shadow = CLIP.shifted(0, 8)
    front_shadow = FRONT.shifted(0, d["front_shadow"][0]) if d["front_shadow"] else None

    def paint(x, y, k):
        """Premultiplied (r, g, b, a) of the sample at (x, y) in 1024-space."""
        r = g = b = a = 0.0

        def over(colour, alpha):
            nonlocal r, g, b, a
            if alpha <= 0:
                return
            inv = 1 - alpha
            r = colour[0] * alpha + r * inv
            g = colour[1] * alpha + g * inv
            b = colour[2] * alpha + b * inv
            a = alpha + a * inv

        def ring(shape_d, nx, ny, width, inset, lo, hi, colour, clip_cov):
            # Band between `inset` and `inset + width` units inside the edge.
            band = coverage(shape_d + inset, k) - coverage(shape_d + inset + width, k)
            if band > 0:
                over(colour, band * lerp(lo, hi, light(nx, ny)) * clip_cov)

        td, tnx, tny = TILE.sdf(x, y)
        if d["shadows"]:
            sd, _, _ = tile_shadow.sdf(x, y)
            over(hex_rgb("#17113F"), 0.18 * shadow(sd, 18))
        tile_cov = coverage(td, k)
        if tile_cov <= 0:
            return r, g, b, a

        # Tile: diagonal three-stop gradient, glow, rim, bevel, lower edge.
        t = clamp01(((x - 64) + (y - 64)) / 1792)
        base = lerp_rgb(TILE_STOPS[0], TILE_STOPS[1], t * 2) if t < 0.5 else lerp_rgb(
            TILE_STOPS[1], TILE_STOPS[2], (t - 0.5) * 2
        )
        over(base, tile_cov)
        if d["reflections"]:
            over(hex_rgb("#DCDFFF"), 0.24 * ellipse_glow(x, y, 278, 210, 460, 340) * tile_cov)
        if d["bevels"]:
            ring(td, tnx, tny, 3, 0, 0.10, 0.48, (1, 1, 1), tile_cov)
            ring(td, tnx, tny, 6, 4, 0.14, 0.14, hex_rgb("#C3C7FF"), tile_cov)
            lower = coverage(td, k) - coverage(td + 3, k)
            over(hex_rgb("#1F185F"), 0.24 * lower * clamp01(tny))

        # Back card.
        if d["shadows"]:
            sd, _, _ = back_shadow.sdf(x, y)
            over(hex_rgb("#201A66"), 0.18 * shadow(sd, 14) * tile_cov)
        bd, bnx, bny = BACK.sdf(x, y)
        bcov = coverage(bd, k)
        if bcov > 0:
            bt = BACK.t(y)
            colour = lerp_rgb(hex_rgb("#DFE7FF"), hex_rgb("#A6B5FF"), bt)
            alpha = lerp(0.80, 0.66, bt) if not d["solid_marks"] else d["back_alpha"]
            over(colour, alpha * bcov)
            if d["reflections"]:
                over((1, 1, 1), 0.18 * ellipse_glow(x, y, 430, 198, 280, 110) * bcov)
            if d["bevels"]:
                ring(bd, bnx, bny, 3, 0, 0.18, 0.64, (1, 1, 1), bcov)

        # Front card.
        if front_shadow is not None:
            offset, sigma, peak = d["front_shadow"]
            sd, _, _ = front_shadow.sdf(x, y)
            over(hex_rgb("#201A66"), peak * shadow(sd, sigma) * tile_cov)
        fd, fnx, fny = FRONT.sdf(x, y)
        fcov = coverage(fd, k)
        if fcov > 0:
            ft = FRONT.t(y)
            colour = lerp_rgb(hex_rgb("#FFFFFF"), hex_rgb("#E8EDFF"), ft)
            alpha = lerp(0.96, 0.90, ft) * d["front_alpha"] if not d["solid_marks"] else d["front_alpha"]
            over(colour, alpha * fcov)
            if d["reflections"]:
                over((1, 1, 1), 0.16 * ellipse_glow(x, y, 300, 300, 300, 130) * fcov)
            if d["bevels"]:
                ring(fd, fnx, fny, 3, 0, 0.32, 0.90, (1, 1, 1), fcov)
                lower = coverage(fd, k) - coverage(fd + 3, k)
                over(hex_rgb("#7068B5"), 0.20 * lower * clamp01(fny))

            # Text lines.
            for line in lines:
                ld, _, _ = line.sdf(x, y)
                lcov = coverage(ld, k)
                if lcov > 0:
                    if d["solid_marks"]:
                        over(hex_rgb("#5146C7"), lcov)
                    else:
                        over(lerp_rgb(hex_rgb("#6259DB"), hex_rgb("#4940B7"), line.t(y)), lcov)

        # Clip.
        if d["shadows"]:
            sd, _, _ = clip_shadow.sdf(x, y)
            over(hex_rgb("#181245"), 0.24 * shadow(sd, 6) * tile_cov)
        cd, cnx, cny = CLIP.sdf(x, y)
        ccov = coverage(cd, k)
        if ccov > 0:
            if d["solid_marks"]:
                over(hex_rgb("#30296F"), ccov)
            else:
                over(lerp_rgb(hex_rgb("#51499E"), hex_rgb("#292365"), CLIP.t(y)), ccov)
                ring(cd, cnx, cny, 2, 0, 0.12, 0.54, hex_rgb("#C4BEFF"), ccov)
                gd, _, _ = CLIP_GLINT.sdf(x, y)
                over((1, 1, 1), 0.16 * coverage(gd, k))
        return r, g, b, a

    return paint


def draw(size):
    """PNG bytes of the icon at `size` x `size` pixels."""
    # Small icons get 4x4 supersampling; larger ones rely on SDF anti-aliasing.
    ss = 4 if size <= 32 else 1
    k = size * ss / 1024  # samples per 1024-space unit
    paint = make_painter(size)
    n = ss * ss
    rows = []
    for py in range(size):
        row = bytearray([0])  # PNG filter type: none
        for px in range(size):
            r = g = b = a = 0.0
            for sy in range(ss):
                for sx in range(ss):
                    x = ((px * ss + sx) + 0.5) / k
                    y = ((py * ss + sy) + 0.5) / k
                    pr, pg, pb, pa = paint(x, y, k)
                    r += pr
                    g += pg
                    b += pb
                    a += pa
            r, g, b, a = r / n, g / n, b / n, a / n
            if a > 0:  # un-premultiply for PNG
                row += bytes((round(255 * clamp01(r / a)), round(255 * clamp01(g / a)),
                              round(255 * clamp01(b / a)), round(255 * a)))
            else:
                row += b"\x00\x00\x00\x00"
        rows.append(bytes(row))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b""))


def draw_tray(size=44, badge=False, ink=(0, 0, 0)):
    """Menu-bar icon: a clipboard with a sheet behind it, as 1.5 pt outlines.

    With `badge`, a 4 pt dot at the top right says an update needs attention; a
    1 pt clear halo keeps it apart from the outline. `ink` is the colour: black
    for macOS (a template image it tints itself), white for Linux top bars.

    Drawn on a 22 pt canvas (44 px at 2x), black on transparent: macOS treats it as
    a template image and tints it for light, dark and highlighted menu bars. The
    artwork stays within 16 x 18 pt with 2 pt clearance, strokes are 1.5 pt and
    gaps at least 1.5 pt, so nothing merges at actual size.
    """
    k = size / 44 * 4  # samples per px of the 44 px design grid (4x4 supersampling)
    ss = 4
    stroke = 3.0
    gap = 3.0
    front = RRect(6, 8, 32, 40, 4)
    back = RRect(12, 4, 38, 36, 4)
    clip = RRect(12, 4, 26, 12, 3)
    lines = [RRect(12, 19.5, 26, 22.5, 1.5), RRect(12, 26.5, 22, 29.5, 1.5)]

    def ring(shape, x, y):
        d, _, _ = shape.sdf(x, y)
        return coverage(d, k) - coverage(d + stroke, k)

    def alpha_at(x, y):
        fd, _, _ = front.sdf(x, y)
        cd, _, _ = clip.sdf(x, y)
        # The sheet behind shows only where it is clear of the front clipboard.
        back_part = ring(back, x, y) * (1 - coverage(fd - gap, k)) * (1 - coverage(cd - gap, k))
        # The front outline breaks around the clip, which sits across its top edge.
        front_part = ring(front, x, y) * (1 - coverage(cd - gap + 1, k))
        clip_part = ring(clip, x, y)
        mark = max(coverage(line.sdf(x, y)[0], k) for line in lines)
        art = clamp01(max(back_part, front_part, clip_part, mark))
        if badge:
            dot = math.hypot(x - 36.0, y - 10.0) - 4.0
            art = max(art * (1 - coverage(dot - 2.0, k)), coverage(dot, k))
        return art

    rows = []
    for py in range(size):
        row = bytearray([0])
        for px in range(size):
            a = 0.0
            for sy in range(ss):
                for sx in range(ss):
                    x = ((px * ss + sx) + 0.5) / k
                    y = ((py * ss + sy) + 0.5) / k
                    a += alpha_at(x, y)
            row += bytes((*ink, round(255 * a / (ss * ss))))
        rows.append(bytes(row))

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(b"".join(rows), 9)) + chunk(b"IEND", b""))


def write_all(out_dir):
    cache = {}

    def png(size):
        if size not in cache:
            cache[size] = draw(size)
        return cache[size]

    tauri = {"32x32.png": 32, "128x128.png": 128, "128x128@2x.png": 256, "icon.png": 512}
    for name, size in tauri.items():
        with open(os.path.join(out_dir, name), "wb") as f:
            f.write(png(size))

    iconset = os.path.join(out_dir, "klipp.iconset")
    os.makedirs(iconset, exist_ok=True)
    for base in (16, 32, 128, 256, 512):
        for scale, suffix in ((1, ""), (2, "@2x")):
            with open(os.path.join(iconset, f"icon_{base}x{base}{suffix}.png"), "wb") as f:
                f.write(png(base * scale))


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--all":
        write_all(sys.argv[2])
    elif len(sys.argv) == 3 and sys.argv[1] == "--tray":
        with open(sys.argv[2], "wb") as f:
            f.write(draw_tray())
    elif len(sys.argv) == 3 and sys.argv[1] == "--trays":
        # Every menu-bar variant into one folder: black (macOS template) and white
        # (Linux), each plain and with the update dot.
        for name, badge, ink in (
            ("tray.png", False, (0, 0, 0)),
            ("tray-update.png", True, (0, 0, 0)),
            ("tray-light.png", False, (255, 255, 255)),
            ("tray-light-update.png", True, (255, 255, 255)),
        ):
            with open(os.path.join(sys.argv[2], name), "wb") as f:
                f.write(draw_tray(badge=badge, ink=ink))
    elif len(sys.argv) == 3:
        with open(sys.argv[1], "wb") as f:
            f.write(draw(int(sys.argv[2])))
    else:
        sys.exit(__doc__)
