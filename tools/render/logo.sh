#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Renders data/logos: tools/render/logo.sh, on a Mac with ImageMagick. pshell.webp is the logo with depth, for the
# shell itself and the README, pshell.svg the same drawn flat, for icon themes.
set -eu
cd "$(dirname "$0")"
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
swiftc -O main.swift -o "$tmp/trace"
"$tmp/trace" 1024 1024 "${SAMPLES:-900}" 0,0,1,7,0,0,1.1 "$tmp/a.png" shapes.metal logo.metal trace.metal
# The tile alone, as src/draw/art.rs cuts it.
echo '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1000 1000"><path fill="#fff" d="'"$(python3 -c '
import math
p = []
for i in range(720):
    a = i * math.pi / 360; c, s = math.cos(a), math.sin(a)
    r = .968 / (abs(c) ** 5 + abs(s) ** 5) ** .2
    p.append(f"{500 + 500 * r * c:.2f} {500 + 500 * r * s:.2f}")
print("M" + "L".join(p) + "Z")')"'"/></svg>' > "$tmp/m.svg"
magick -background none "$tmp/m.svg" -alpha extract "$tmp/m.png"
magick "$tmp/a.png" "$tmp/m.png" -alpha off -compose CopyOpacity -composite -resize 512x512 -quality 92 ../../data/logos/pshell.webp
python3 logo.py > ../../data/logos/pshell.svg
