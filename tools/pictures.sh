#!/bin/bash
# SPDX-License-Identifier: AGPL-3.0-or-later
# Takes the README's pictures, docs/pictures: tools/pictures.sh [PSHELL], with ImageMagick. PSHELL_FONTS may name a
# folder with Inter. The shell runs with an empty home folder and a user called Maya, so nothing of yours is in them.
set -eu
cd "$(dirname "$0")/.."
shell=$(realpath "${1:-target/release/pshell}")
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/home/.local/share/applications" "$tmp/home/"{Documents,Downloads,Music,Pictures} "$tmp/bin" docs/pictures
printf '[Desktop Entry]\nType=Application\nName=Arara\nExec=ara\nIcon=arara\nCategories=System;TerminalEmulator;\n' \
    > "$tmp/home/.local/share/applications/arara.desktop"
printf '#!/bin/sh\n' > "$tmp/bin/ara"; chmod +x "$tmp/bin/ara"
export HOME=$tmp/home USER=Maya PSHELL_STILL=1 PSHELL_WALLPAPERS=$PWD/data/wallpapers PATH=$PATH:$tmp/bin
unset XDG_DATA_HOME XDG_CONFIG_HOME XDG_STATE_HOME XDG_PICTURES_DIR
base='"setupDone":true,"knowsRecents":true,"blur":true,"home":["calculator","calendar","clock","files","gallery","music","notes","settings"],"dock":["phone","messages","arara"]'

shot() { # name, size, app, steps, wallpaper, more settings
    mkdir -p "$tmp/$1"
    echo "{$base,\"wallpaper\":\"$5\"${6:-}}" > "$tmp/$1/settings.json"
    "$shell" --state "$tmp/$1" --size "$2" --hand "status 88,0,4,4;clock;$4" --app-picture "$3" "$tmp/$1.png" > "$tmp/$1.log" 2>&1 \
        || { cat "$tmp/$1.log"; return 1; }
}
desk() { # name, steps, wallpaper, more settings
    mkdir -p "$tmp/$1"
    echo "{$base,\"wallpaper\":\"$3\"${4:-}}" > "$tmp/$1/settings.json"
    "$shell" --state "$tmp/$1" --size 1800x1125 --scale 1.25 --desktop --hand "$2" --picture "$tmp/$1.png" > "$tmp/$1.log" 2>&1 \
        || { cat "$tmp/$1.log"; return 1; }
}
phone() { shot "$1" 780x1688 "${@:2}"; }
# Several side by side, each on a device with a thin frame, on nothing, for light and dark pages.
row() { # name, width of one, radius, names...
    local out=$1 w=$2 r=$3 f=(); shift 3
    for n in "$@"; do
        local h; h=$(magick identify -format "%[fx:round(h*$w/w)]" "$tmp/$n.png")
        magick -size "$((w + 16))x$((h + 16))" xc:none -fill '#3a4149' -draw "roundrectangle 0,0 $((w + 15)),$((h + 15)) $((r + 8)),$((r + 8))" \
            -fill '#07090b' -draw "roundrectangle 2,2 $((w + 13)),$((h + 13)) $((r + 6)),$((r + 6))" \
            \( "$tmp/$n.png" -alpha off -resize "${w}x$h!" \( -size "${w}x$h" xc:black -fill white -draw "roundrectangle 0,0 $((w - 1)),$((h - 1)) $r,$r" -alpha off \) \
               -compose CopyOpacity -composite \) -compose Over -geometry +8+8 -composite "$tmp/$n-framed.png"
        f+=("$tmp/$n-framed.png")
    done
    magick montage "${f[@]}" -background none -tile "${COLS:-$#}x" -geometry +10+10 "$tmp/row.png"
    magick "$tmp/row.png" -quality 88 -define webp:method=6 "docs/pictures/$out.webp"
}
home='home 0.05;wait 1.2'
steel=harpia
phone lock settings "music;note;lock;wait 1" picture:southern-cross &
phone home settings "$home" picture:plumage &
phone shade settings "music;note;$home;drag 390,5,390,1300;wait 1" picture:andes &
phone list settings "$home;flick 390,1300,390,500,1.5" picture:terraces &
wait
phone recents settings "show files;show clock;recents;wait 1" $steel &
phone day settings "music;note;lock;wait 1" picture:andes-day ',"dark":false' &
phone panel1 settings "$home;icons" picture:sol ',"dark":false' &
phone panel2 settings "$home;icons" picture:mosaic ',"iconForm":"glass"' &
wait
phone panel3 settings "$home;icons" picture:lenses ',"iconForm":"glass","iconWear":"clear"' &
phone panel4 settings "$home;icons" picture:terraces ',"iconForm":"line","iconWear":"tint","iconHue":235,"iconDeep":92' &
phone panel5 settings "$home;icons" picture:andes-day ',"dark":false,"iconWear":"tint","iconHue":80,"iconDeep":14' &
phone settings settings "wait 1" $steel &
wait
phone clock clock "wait 1" $steel &
phone calculator calculator "wait 1" $steel &
phone keypad phone "wait 1" $steel &
phone files files "wait 1" $steel ',"dark":false' &
wait
shot tablet1 1800x1125 settings "$home" picture:lenses ',"iconForm":"glass","iconWear":"clear"' &
shot tablet2 1800x1125 settings "wait 1" $steel &
desk desk1 "open calendar;drag 700,162,640,150;open calculator;drag 900,203,1270,330;move 1700,900;wait 1" $steel &
desk desk2 "open clock;key 125,105;panel control;wait 1" picture:andes-day ',"dark":false,"deskLayout":"bottom"' &
wait
row phone 380 46 lock home shade list recents
row icons 380 46 panel1 panel2 panel3 panel4 panel5
row apps 380 46 settings clock calculator keypad files
row tablet 1000 24 tablet1 tablet2
row desktop 1000 14 desk1 desk2
i=0
for n in plumage andes andes-day southern-cross lenses mosaic dunes terraces sol tide leaves dahlia arcs moonrise; do
    magick "data/wallpapers/$n-tall.jpg" "$tmp/wall$((i += 1)).png"
done
COLS=7 row wallpapers 270 32 wall{1..14}
