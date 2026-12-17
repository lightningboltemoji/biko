#!/usr/bin/env python3
"""Draws bikō's mark, ※ (kome-jirushi, the mark Japanese text puts before a
note) on a vermilion seal, and writes it out as:

  Resources/AppIcon.icon     the Mac app's icon (Icon Composer): disc, cross
                             and dots as three Liquid Glass layers, on washi,
                             or on sumi in Dark mode
  ../web/public/favicon.svg  the mark in colour, cropped to the disc

    python3 scripts/make-icon.py                 # or `make icon`
    python3 scripts/make-icon.py --renders DIR   # also every appearance as PNGs

The geometry is on Icon Composer's 1024 grid, y down. The apps draw the same
mark in their interfaces: web/src/ui/Mark.tsx and Sources/Biko/Mark.swift.
"""

import argparse
import json
import os
import shutil
import subprocess

HERE = os.path.dirname(os.path.abspath(__file__))
APPLE = os.path.dirname(HERE)

# ---------------------------------------------------------------- geometry
C = 512                 # centre of the canvas
DISC_R = 300            # the seal
ARM = 145               # half the cross's span: 290, 48% of the disc
LINE = 46               # the cross's stroke: 8% of the disc
DOT_R = 37              # the dots: 12% of the disc across
DOT_D = 116             # dot centres from the middle: halfway out, and never
                        # nearer a line than 22 (4% of the disc)
# The app icon draws the ※ heavier, keeping the 22 gap: Liquid Glass's rim and
# shadows eat into thin shapes, and at Dock size a 46 stroke reads as a hairline.
ICON_LINE, ICON_DOT_R, ICON_DOT_D = 56, 40, 127
ICON_SCALE = 1.25       # the app icon scales the mark up, about
                        # the centre, to a disc 750 across: 73% of the icon,
                        # a little inside the big circle of Apple's grid (80%,
                        # as in Safari, Time Machine and Find My). The favicon
                        # keeps it at 600.

# ---------------------------------------------------------------- colour
WASHI = ("#F4EEE3", "#E4D9C6")          # the light ground, top to bottom
SUMI = ("#1B1C1F", "#0B0B0D")           # the dark ground
SHU = "#D43D27"                         # the seal
# The icon's seal, as glass lit from above: coral at the top, the seal's own
# vermilion by 45%, deepening below. (offset, colour), top to bottom.
SHU_LIT = ((0, "#F26A4B"), (0.45, SHU), (1, "#B02A15"))
CREAM = "#F4EEE3"                       # the cross
AMBER = "#F5B544"                       # the dots: Console's accent

ICTOOL = ("/Applications/Xcode.app/Contents/Applications/Icon Composer.app"
          "/Contents/Executables/ictool")
APPEARANCES = ["Default", "Dark", "ClearLight", "ClearDark", "TintedLight", "TintedDark"]


def svg(body, view=(0, 0, 1024, 1024)):
    x, y, w, h = view
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" '
            f'viewBox="{x} {y} {w} {h}">{body}</svg>\n')


def disc(fill):
    return f'<circle cx="{C}" cy="{C}" r="{DISC_R}" fill="{fill}"/>'


def lit_disc(stops):
    s = "".join(f'<stop offset="{o}" stop-color="{c}"/>' for o, c in stops)
    return (f'<defs><linearGradient id="lit" x1="0" y1="0" x2="0" y2="1">{s}</linearGradient></defs>'
            + disc("url(#lit)"))


def cross(stroke, line=LINE):
    a, b = C - ARM, C + ARM
    return (f'<path d="M{a} {a}L{b} {b}M{b} {a}L{a} {b}" fill="none" stroke="{stroke}" '
            f'stroke-width="{line}" stroke-linecap="round"/>')


def dots(fill, r=DOT_R, d=DOT_D):
    at = [(C, C - d), (C + d, C), (C, C + d), (C - d, C)]
    return "".join(f'<circle cx="{x}" cy="{y}" r="{r}" fill="{fill}"/>' for x, y in at)


def srgb(hexstr):
    h = hexstr.lstrip("#")
    r, g, b = (int(h[i:i + 2], 16) / 255 for i in (0, 2, 4))
    return f"srgb:{r:.5f},{g:.5f},{b:.5f},1.00000"


def gradient(pair):
    return {"linear-gradient": [srgb(pair[0]), srgb(pair[1])]}


def group(name, shadow, translucency, shadow_kind="neutral"):
    return {
        "blend-mode": "normal", "blur-material": None, "hidden": False,
        "layers": [{"blend-mode": "normal", "glass": True, "hidden": False,
                    "image-name": f"{name}.svg", "name": name, "opacity": 1.0,
                    "position": {"scale": ICON_SCALE, "translation-in-points": [0, 0]}}],
        "lighting": "individual", "opacity": 1.0,
        "shadow": {"kind": shadow_kind, "opacity": shadow},
        "specular": True,
        "translucency": {"enabled": translucency > 0, "value": translucency},
    }


def write_icon(path):
    if os.path.exists(path):
        shutil.rmtree(path)
    os.makedirs(os.path.join(path, "Assets"))
    for name, body in (("dots", dots(AMBER, ICON_DOT_R, ICON_DOT_D)), ("cross", cross(CREAM, ICON_LINE)),
                       ("disc", lit_disc(SHU_LIT))):
        with open(os.path.join(path, "Assets", f"{name}.svg"), "w") as f:
            f.write(svg(body))
    doc = {
        "fill-specializations": [{"value": gradient(WASHI)},
                                 {"appearance": "dark", "value": gradient(SUMI)}],
        # Front to back. The seal lets a little of the ground through and casts a
        # red-tinted shadow, as light through red glass would. The cross is
        # frosted; the dots stay opaque, since translucent amber goes dull over red.
        "groups": [group("dots", 0.35, 0), group("cross", 0.35, 0.3),
                   group("disc", 0.7, 0.18, shadow_kind="layer-color")],
        "supported-platforms": {"squares": ["macOS"]},
    }
    with open(os.path.join(path, "icon.json"), "w") as f:
        json.dump(doc, f, indent=2)
        f.write("\n")


def write_favicon(path):
    with open(path, "w") as f:
        f.write(svg(disc(SHU) + cross(CREAM) + dots(AMBER),
                    (C - DISC_R, C - DISC_R, 2 * DISC_R, 2 * DISC_R)))


def render(icon, out):
    os.makedirs(out, exist_ok=True)
    for a in APPEARANCES:
        subprocess.run([ICTOOL, icon, "--export-image", "--output-file", os.path.join(out, f"{a}.png"),
                        "--platform", "macOS", "--rendition", a, "--width", "1024", "--height", "1024",
                        "--scale", "1"], check=True, capture_output=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--renders", metavar="DIR", help="also render every appearance into DIR (needs Xcode)")
    args = parser.parse_args()
    icon = os.path.join(APPLE, "Resources", "AppIcon.icon")
    favicon = os.path.join(APPLE, "..", "web", "public", "favicon.svg")
    write_icon(icon)
    write_favicon(favicon)
    print(f"wrote {os.path.relpath(icon)} and {os.path.relpath(favicon)}")
    if args.renders:
        render(icon, args.renders)
        print(f"rendered {os.path.relpath(args.renders)}")


if __name__ == "__main__":
    main()
