Icons of the bundled apps.

Rendered for pShell with [`tools/render`](../../tools/render), AGPL-3.0-or-later. `small/` has the same pictures
at 128 pixels.

- `carved/`: reliefs, path-traced
- `glass/`: panes of glass on one another
- `line/`: lines on a tile

The first twenty are our own apps. browser, mail, video, writer, sheet, slides, store, games, paint, code, books, key,
maps and download are for apps from elsewhere: `src/draw/family.rs` knows which app wears which. They show what an app
is for and are nobody's logo. The names to cover were chosen from the list of the Papirus icon theme; no artwork of it
is used.

They have no colours of their own. Each file is six grey pictures below one another: how much light a point gets
and how much it shines (both as square roots), then how much of it belongs to the main, the second, the dark and
the paper part. The rest is the tile. `src/draw/art.rs` puts the colours on, so one file does for every tint.

- `arara.webp`: the icon of Arara, which the terminal wears when it is carved

The classic ones, as SVG:

- calculator, calendar, clock, files, gallery, messages, phone, settings: the LineageOS Project, Apache License 2.0
  (the matching `android_packages_apps_*` repositories, branch lineage-24.0)
- notes: the symbol of Fossify Notes, GPL 3.0, on a plain background
- camera, contacts, converter, editor, flick, mines, monitor, music, recorder, tasks and weather: original pShell artwork, AGPL-3.0-or-later
