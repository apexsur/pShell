---
name: look-at-the-shell
description: Use when a change of pShell can be seen, when asked for a screenshot or how a screen looks, or when tools/dev look or the check "Screens before and after" says that screens differ
---

# Look at the shell

pShell draws into a file without a display. Never start it on the display somebody is using.

## One screen

```sh
cargo run --quiet -- --size 1080x2400 --picture target/home.png
```

Then open the picture with the Read tool. Beside it are `home-apps.png`, `home-shade.png` and a few more. Other options,
which can be combined:

| Option | Shows |
| --- | --- |
| `--app-picture settings target/x.png` | An app, instead of `--picture`. The names are in `src/apps/mod.rs` |
| `--app-picture files target/x.png --open /tmp` | That app with something to show, such as a folder |
| `--desktop --size 1440x900` | Desktop mode |
| `--hand "tap 200,300; wait 1"` | The screen after touches. Only with `--app-picture` or `--desktop`, otherwise it does nothing. The words are in `fn hand` in `src/main.rs` |
| `--state FOLDER` | With other settings: a `settings.json` in there. Never use the person's own |
| `--scale 2` | On a sharper screen |

Touches on the home screen begin in an app and go home first:

```sh
cargo run --quiet -- --size 1080x2400 --app-picture settings target/x.png --hand "home 0.05; wait 1.2; tap 162,1300; wait 1"
```

`PSHELL_STILL=1` holds the clock, weather and free space still, so that two pictures can be compared.

## All of them, before and after

```sh
tools/dev look
```

Draws 38 screens with the program before this branch and with yours, and writes `target/look/look.html`. It says which
differ. `--only lock` takes a few.

- **It should look different:** look at both pictures. Then add a footer to the commit: `New-look: what and why`.
- **It shouldn't:** you changed more than you meant. Find out what before you go on.

## Look for

- a phone (1080x2400), a small one (480x800), a tablet (1280x800), and the desktop if it is there too
- dark and light, and text at its largest
- long words: German is the longest language
- the rules in [ACCESSIBILITY.md](../../../ACCESSIBILITY.md)

Say in the pull request which of these you looked at. A picture says nothing about how something moves or feels.
