<p align="center"><img src="data/logos/pshell.webp" width="168" alt="pShell's logo: the head of a harpy eagle, folded from steel"></p>
<h1 align="center">pShell</h1>
<p align="center">A quiet, solid home for Linux phones, tablets and laptops.</p>
<p align="center">
  <a href="docs/install.md"><b>Install</b></a> ·
  <a href="docs/guide.md">Guide</a> ·
  <a href="https://github.com/apexsur/pShell/releases/latest">Download</a> ·
  <a href="docs/install.md#what-it-cant-do-yet">Limitations</a> ·
  <a href="docs/design.md">How it works</a> ·
  <a href="https://fluxer.gg/WEYbeUX0">Chat on Fluxer</a>
</p>

![Lock screen, home screen, quick settings, app list and recent apps](docs/pictures/phone.webp)

pShell puts a home screen, app list, lock screen, quick settings, notifications, a touch
keyboard and its own apps on a Linux phone, in one small Rust program that is also its Wayland
server. It draws with the display hardware or the graphics chip where it can, and needs neither: on a 2011
Motorola Xoom it runs at 60 fps.

> **Early version.** It has run on one tablet and in virtual machines, not yet on a phone. See
> [what it can't do yet](docs/install.md#what-it-cant-do-yet).

## What's in it

### Icons that wear what you like

![The Icons panel in five looks: carved, glass, clear glass, tinted lines and a warm tint](docs/pictures/icons.webp)

Every app has an icon carved from steel, one of glass and one drawn in lines. Hold the wallpaper and choose
**Icons** to change the style, make them dark or clear, or tint them, and see it at once on your home screen.
Well-known apps get a matching picture, and other icons take the colours too.

### Wallpapers made for them

![Wallpapers: feathers, mountains by night and by day, the Southern Cross, glass, tiles, dunes, terraces, a sun, a tide, leaves, a dahlia, arcs and the moon](docs/pictures/wallpapers.webp)

Fourteen of our own, each tall for phones and wide for tablets and desktops, and more from other makers. The clock and
the labels turn dark on a bright picture. Pick a colour or let the wallpaper choose it: GTK, libadwaita, Qt and
KDE apps can follow it.

### Its own apps

![Settings, Clock, Calculator, Phone and Files](docs/pictures/apps.webp)

Settings, Phone, Messages, Camera, Gallery, Files, Music, Recorder, Flick (YouTube), Notes, Editor, Tasks,
Calendar, Contacts, Weather, Calculator, Converter, Clock, Monitor, Mines, and
[Arara](https://github.com/apexsur/arara), the terminal. Other Linux apps run beside them, and Android apps through
Waydroid. Flick uses an Invidious or Piped API, or YouTube directly with `yt-dlp` installed; then searches and
playback go to YouTube.

### Tablets and desktops

![The home screen and Settings on a tablet](docs/pictures/tablet.webp)

Everything fits larger screens, both ways round, and a tablet's dock keeps the apps you used last.

![Desktop mode: windows over a dark wallpaper, and a light one with everything in one bar and the quick settings open](docs/pictures/desktop.webp)

**Desktop mode** (Settings > Desktop and tablet) makes a laptop, or a tablet with a keyboard, a computer: windows
that snap side by side, several desktops, a dock, a start menu, all apps with a search, and notifications and quick settings at the top.
It works with a mouse, a touchpad, a finger or the [keyboard](docs/guide.md#desktop-mode). GTK, Qt and other Wayland
apps get matching frames and colours. A monitor plugged in beside the phone turns desktop mode on by itself and shows
the same picture, centered and without stretching it.

### And the rest

- **Getting around:** swipes, three buttons, or a real home button. See the [guide](docs/guide.md).
- **Lock screen:** PIN, password or fingerprint, and a sheet of glass that lifts with your finger.
- **Several users**, each with their own login, home screen and settings.
- **Screenshots** you can crop and draw on, widgets, folders, a search that calculates, and a volume for each app.
- **Made for small, slow devices:** it drives the display itself, moves layers with the display hardware or the
  graphics chip where it can, blurs only where memory allows, and leaves out what isn't installed.

## Install

**[Follow the install guide](docs/install.md).** It covers downloading, installing, starting the
shell at every boot, going back, and fixing common problems.

In short: download `pshell` and its terminal, `arara`, for your system from the
[releases](https://github.com/apexsur/pShell/releases/latest), install both,
add yourself to the `video` and `input` groups, and start it with greetd. Packages exist for:

| System | 64-bit ARM | 32-bit ARM | x86-64 |
| --- | :---: | :---: | :---: |
| Debian 13, Mobian | ✓ | ✓ | ✓ |
| postmarketOS edge, Alpine edge | ✓ | build it | ✓ |
| Arch, Arch Linux ARM | build it | build it | ✓ |
| Fedora | ✓ (terminal: build it) | – | ✓ |
| NixOS (flake) | ✓ | – | ✓ |

Until 26.12.6 it was called pShellMaterial. Installing `pshell` replaces that and keeps your settings and PIN.

Releases up to 26.12.0 are the older shell in Python and Qt, kept on the [python-shell](https://github.com/apexsur/pShell/tree/python-shell) branch.

## For developers

`tools/dev` has a command for everything that CI checks, and `tools/dev --help` lists them:

    tools/dev setup                   # once: switches on the Git hooks and says which programs are missing
    tools/dev fmt                     # formats everything
    tools/dev lint                    # runs every linter
    tools/dev test [words]            # all tests, or those with these words in their names
    tools/dev look                    # draws the main screens before and after your change
    tools/dev miri [words]            # the same tests, looking for undefined behaviour
    tools/dev sanitize address        # and for memory errors; also leak, memory, thread
    tools/dev check                   # what a pull request has to pass, but for packages, Miri and sanitizers

| Read | To |
| --- | --- |
| [CONTRIBUTING.md](CONTRIBUTING.md) | set up and send your first change |
| [AGENTS.md](AGENTS.md) | know the rules, for people and AIs alike |
| [TODO.md](TODO.md) | see what is planned |
| [docs/design.md](docs/design.md), [docs/decisions](docs/decisions/) | learn how it works, and why it is that way |
| [docs/testing.md](docs/testing.md), [docs/ci.md](docs/ci.md) | write tests, and know what each check on GitHub is for |
| [docs/protocols.md](docs/protocols.md) | see which Wayland protocols it has |
| [ACCESSIBILITY.md](ACCESSIBILITY.md) | make it work for everybody |
| [SECURITY.md](SECURITY.md) | report a security hole, in private |

Preview without a phone, on Linux or a Mac:

    cargo build --release --locked
    target/release/pshell --size 1080x2400 --picture home.png
    target/release/pshell --size 1280x800 --app-picture settings settings.png

Cross-compile one static file, which runs anywhere but can't use the graphics chip, or a Debian package. On 64-bit
Linux, for its own processor, the same commands make one that can:

    rustup target add aarch64-unknown-linux-musl
    packaging/build.sh arm64          # also armhf and amd64
    packaging/build-deb.sh arm64

With Docker, `packaging/in.sh` builds the packages in the same systems as CI:

    packaging/in.sh arch packaging/build-arch.sh
    packaging/in.sh alpine packaging/build-apk.sh

`vm/start` opens an Arch Linux ARM test machine in QEMU and `vm/sync` puts your build in it;
`vm/build.sh` makes its disk.

To release, run `packaging/bump.sh 26.12.4` (the next version) and get that into `main`. Then, on GitHub, open
**Actions > Release > Run workflow**. CI builds every package and waits for an admin to approve them. Then it makes
the tag `v26.12.4` and publishes them, with notes from the commits since the last version.

| Folder | Holds |
| --- | --- |
| `src/launcher/` | home, drawer, quick settings, keyboard, lock screen, recent apps |
| `src/native/` | the built-in apps |
| `src/screen/` | display, rotation, input and the Wayland server |
| `src/services/` | Wi-Fi, calls, media, sound and device information |
| `src/users/` | accounts, login and locking |
| `src/apps/` | finding apps, theming them, the terminal and Waydroid |
| `src/draw/` | icons; the rest of the drawing is in [pshell-kit](https://github.com/apexsur/pshell-kit) |
| `data/` | icons, wallpapers, logos, theme files, and a Wayland protocol |
| `session/` | files for greetd, PAM, udev and login screens |
| `packaging/` | Debian, Fedora, Arch, Alpine and Nix packages |
| `docs/` | the guides, how it works, and pictures |
| `tests/`, `vm/` | test stand-ins, the test machine |
| `tools/` | `dev` and what it uses, the Git hooks, the licence script, the README's pictures, the renderer of the logo, icons and wallpapers |
| `.github/` | CI, and GitHub's rules and settings as files |

## Licence

[AGPL-3.0-or-later](LICENSE). Google and LineageOS artwork is Apache-2.0, the Fossify Notes icon
GPL-3.0-only, and the [photos among the wallpapers](data/wallpapers/README.md) Apache-2.0, CC0 or public domain. See
[copyright](packaging/copyright), the [licence texts](LICENSES/) and the
[library notices](packaging/licences.txt); run `tools/licences.py` after changing dependencies.
