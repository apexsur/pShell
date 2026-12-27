#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""Draws pShell's logo flat, as SVG: tools/render/logo.py [mono COLOUR]. The numbers are those of logo.metal."""
import math
import sys

K, DOWN = 0.88, -0.045
TILE = "M500 12C975.8 12 988 24.2 988 500S975.8 988 500 988 12 975.8 12 500 24.2 12 500 12Z"


def at(x, y):
    return f"{500 + 488 * K * x:.1f} {500 - 488 * (K * y + DOWN):.1f}"


def halves(a, b, w):
    """The two sides of a feather, from its fold to its edge."""
    h = math.hypot(b[0] - a[0], b[1] - a[1]) / 2
    r = (h * h + w * w) / (2 * w) * 488 * K
    return [f"M{at(*a)}A{r:.1f} {r:.1f} 0 0 {way} {at(*b)}Z" for way in (1, 0)]


# From below to above: from, to, half the width, and its colours: left and right of the middle, light and dark side.
FEATHERS = [
    ((-0.02, -0.14), (0.345, 0.80), 0.145, ("#a9b2bc", "#8b949e", "#f0f3f5", "#59626c")),
    ((-0.03, -0.58), (0.56, -0.05), 0.135, ("#5d6974", "#333b44", "#8b97a3", "#2a3139")),
    None,
    ((-0.10, -0.15), (0.78, 0.34), 0.160, ("#a3adb7", "#3d454d", "#dde2e7", "#343b43")),
]
BEAK = ((0, 0.38), (0, -0.72), 0.215)


def picture(ink=None):
    out = []
    if not ink:
        out.append(f'<path d="{TILE}" fill="#16191d"/>')
    for f in FEATHERS:
        if f is None:
            for d, c in zip(halves(*BEAK), ("#f9a21c", "#ffb73d")):
                out.append(f'<path d="{d}" fill="{ink or c}" clip-path="url(#low)"/>')
            continue
        a, b, w, c = f
        for side in (0, 1):
            turn = ' transform="matrix(-1 0 0 1 1000 0)"' if side == 0 else ""
            out.append(f'<g{turn} clip-path="url(#half)">')
            for n, d in enumerate(halves(a, b, w)):
                out.append(f'<path d="{d}" fill="{ink or c[side * 2 + n]}"/>')
            out.append("</g>")
    y = 500 - 488 * (K * -0.10 + DOWN)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000" width="1000" height="1000"><title>pShell</title>'
        f'<defs><clipPath id="half"><path d="M499.5 0H1000V1000H499.5Z"/></clipPath><clipPath id="low"><path d="M0 {y:.1f}H1000V1000H0Z"/></clipPath></defs>'
        + "".join(out) + "</svg>\n"
    )


if __name__ == "__main__":
    sys.stdout.write(picture(sys.argv[2] if sys.argv[1:2] == ["mono"] else None))
