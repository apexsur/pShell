# Installing pShell

This guide gets the shell onto a phone or tablet that already runs Linux, and starts it at every
boot. It takes about ten minutes. Read [what it can't do yet](#what-it-cant-do-yet) first.

## Before you start

You need:

- A phone or tablet with **Linux already installed**: postmarketOS, Mobian, Debian, Arch Linux ARM,
  Fedora, Alpine, or NixOS. pShell is a shell, not a whole system: it replaces Phosh or
  Plasma Mobile, not Android.
- A way to type commands on it: its own terminal, or SSH from a computer.
- Your user name on it. Type `whoami` if you're not sure.

Find your processor with `uname -m`:

| `uname -m` says | It is | Package name has |
| --- | --- | --- |
| `aarch64` | 64-bit ARM, most phones since 2015 | `arm64` (Debian), `aarch64` (others) |
| `armv7l` | 32-bit ARM, older phones and tablets | `armhf` (Debian only) |
| `x86_64` | a PC or tablet with Intel or AMD | `amd64` (Debian), `x86_64` (others) |

## 1. Download

Open the [newest release](https://github.com/apexsur/pShell/releases/latest)
and download two files for your system and processor: the shell (`pshell…`) and the
terminal (`arara…`).

On the device itself you can use `wget` with each file's link, copied from that page.

## 2. Install

In the folder with the two files:

| System | Command |
| --- | --- |
| Debian, Mobian, Ubuntu | `sudo apt install ./pshell_*.deb ./arara_*.deb` |
| Fedora | `sudo dnf install ./pshell-*.rpm ./arara-*.rpm` |
| Arch, Arch Linux ARM | `sudo pacman -U pshell-*.pkg.tar.zst arara-*.pkg.tar.zst` |
| postmarketOS, Alpine | `sudo apk add --allow-untrusted ./pshell-*.apk ./arara-*.apk` |
| NixOS | add the flake and turn on `nixosModules.default` |

No package for yours? See [building it yourself](#building-it-yourself).

## 3. Let it use the screen

The shell drives the display and touchscreen itself, so the accounts that run it need two groups: yours, and
the one greetd uses for its login screen (step 4 says which that is on your system).

| System | Command (YOUR_NAME is you, GREETD_USER is from the table in step 4) |
| --- | --- |
| Debian, Mobian, Arch, Fedora | `sudo usermod -aG video,input YOUR_NAME; sudo usermod -aG video,input GREETD_USER` |
| postmarketOS, Alpine | `for u in YOUR_NAME GREETD_USER; do sudo addgroup $u video; sudo addgroup $u input; done` |

## 4. Start it at every boot

Installing doesn't start it. greetd, a small login manager, starts it for you.

Install greetd:

| System | Command |
| --- | --- |
| Debian, Mobian | `sudo apt install greetd` |
| Fedora | `sudo dnf install greetd` |
| Arch | `sudo pacman -S greetd` |
| postmarketOS, Alpine | `sudo apk add greetd` |

greetd runs its login screen as an account of its own, and its name depends on the system:

| System | That account (GREETD_USER) |
| --- | --- |
| postmarketOS, Alpine, Fedora | `greetd` |
| Debian, Mobian, Ubuntu | `_greetd` |
| Arch | `greeter` |

(Not sure? `grep -A3 default_session /etc/greetd/config.toml` shows the one your greetd came with.)

Make the folder where the login screen keeps its settings, then open greetd's own settings with
`sudo nano /etc/greetd/config.toml`, replace everything with this, and put your user name in place of
`YOUR_NAME` and greetd's account in place of `GREETD_USER`:

    sudo install -d -o GREETD_USER /var/lib/pshell-greeter

    [terminal]
    vt = 7

    # Straight into the shell at boot. It opens on its lock screen, so your
    # password or PIN still protects it, once you have set one up there.
    [initial_session]
    command = "pshell-session"
    user = "YOUR_NAME"

    # After logging out: the shell's own login screen.
    [default_session]
    command = "pshell --greeter --state /var/lib/pshell-greeter"
    user = "GREETD_USER"

Save with Ctrl+O, Enter, then Ctrl+X. Switch the old login screen off and greetd on, then restart:

| System | Command |
| --- | --- |
| postmarketOS | `sudo rc-update del tinydm; sudo rc-update add greetd; sudo reboot` |
| Mobian, Debian with Phosh | `sudo systemctl disable phosh; sudo systemctl enable greetd; sudo reboot` |
| Others with systemd | `sudo systemctl disable display-manager; sudo systemctl enable greetd; sudo reboot` |

The phone starts in pShell. A short setup asks about Wi-Fi, colours, gestures and how to unlock;
every step can be skipped. To unlock with your phone's password, the account needs one (`passwd` sets it) and the
system needs `unix_chkpwd`, which comes with PAM. Without them you can use a PIN.

**Just trying it?** Skip this step: log out, and pick **pShell** on your login screen
instead.

## Updating

Download the two files of the [newest release](https://github.com/apexsur/pShell/releases/latest)
and run the command from step 2 again, then restart.

Up to 26.12.6 the shell was called pShellMaterial, and up to 26.12.5 its terminal was called Poopterm.
pShell and Arara take their places, with your settings and your PIN. Two systems need a little help with
that, once:

| System | What to do |
| --- | --- |
| postmarketOS, Alpine | Run `sudo apk del pshellmaterial poopterm` first. A package that is needed stays until the new one is there |
| Arch, Arch Linux ARM | Answer `y` when pacman asks whether to remove `pshellmaterial` or `poopterm` |

The command `pshellmaterial` still starts the shell, so greetd's settings can stay as they are.

## Going back

Do step 4 the other way round. On postmarketOS:

    sudo rc-update del greetd; sudo rc-update add tinydm; sudo reboot

On systemd: `sudo systemctl disable greetd`, then enable your old one (`phosh`, `gdm`, `sddm`…) and
reboot. To remove the shell too, uninstall `pshell` with your package manager.

## If something goes wrong

| What happens | Try |
| --- | --- |
| Black screen, or straight back to the login screen | Check step 3 (both accounts in `video` and `input`) and the account name in step 4. Then restart. On systemd, `journalctl -b -u greetd` shows the error. Without systemd, stop greetd (`sudo rc-service greetd stop`), SSH in, and run `sudo -u GREETD_USER pshell --greeter --state /tmp/g` to see it. |
| Apps won't open | The shell makes its own runtime folder when the login doesn't (26.12.4 and later); on older versions add `export XDG_RUNTIME_DIR=/tmp/runtime-$(id -u); mkdir -m700 -p $XDG_RUNTIME_DIR` to `/etc/profile.d/pshell.sh`. |
| Settings > Terminal can't install Arara | Systems with musl (postmarketOS, Alpine) can't run its downloads: `sudo apk add --allow-untrusted ./arara-*.apk` from the release page instead. On other systems, versions up to 26.12.5 look for it under its old name: install a newer pShell. |
| Touch doesn't work | Your account isn't in `input` yet (step 3). |
| Everything is tiny or huge | Add `PSHELL_SCALE=2` (or `1`, `1.5`, `3`) to `/etc/environment`. |
| No Wi-Fi or calls | Install NetworkManager, and ModemManager for calls. |
| No blur | It starts off on devices with less than 2 GB of memory. Turn it on in Settings > Display > Blur. |
| Emoji in black and white | Install Noto Color Emoji. |
| Stuck and can't type | From another computer, `ssh` in and undo step 4. |

## What it can't do yet

pShell is early. Before you put it on the only phone you have:

- **Tested on one tablet only**, the Motorola Xoom, and in virtual machines. No phone has run it yet,
  so calls, texts, fingerprints and vibration have only been tried against stand-ins.
- **Cameras of phones are new.** They come through PipeWire and libcamera, as in GNOME's Camera, and have not been
  tried on a phone yet. Camera takes no videos.
- **No X11 apps.** Wayland apps work: GTK, Qt, Firefox, and Android apps through Waydroid.
- **Apps it didn't start don't show.** Open apps from its home screen or drawer. Windows for choosing files, from
  `xdg-desktop-portal-gtk`, do.
- **No screen sharing**, and no screenshots by other apps.
- **No picture messages** (MMS), and no mobile data settings.
- **Desktop mode is new** (Settings > Desktop and tablet, or `pshell --desktop`). It has one desktop at a time, and
  a monitor plugged in beside the phone turns it on by itself and shows the same picture, fitted and centered. Apps
  that don't know fractional scaling are drawn larger and made smaller, which is a little softer. There is no picture
  under the pointer while something is dragged from one app to another.
- **Five languages:** English, German, Spanish, French and Portuguese.
- **Drawing on the graphics chip is new**, and has only been tried on an iPhone 5 and in virtual machines. If the screen stays black or
  looks wrong, add `PSHELL_GPU=0` to `/etc/environment`. Blur and text are still drawn by the
  processor, and so are other apps' windows behind the front one in desktop mode, or when they don't use the chip. The 32-bit ARM package never uses the chip.
- **No 32-bit ARM packages** for Alpine, postmarketOS, Arch or Fedora, only for Debian. Build it
  yourself on those.

## Building it yourself

With [Rust](https://rustup.rs) installed:

    git clone https://github.com/apexsur/pShell
    cd pShell
    cargo build --release --locked
    sudo PREFIX=/usr packaging/install.sh

`pshell-usb`, the helper that shows music to a computer over USB, comes along if it is beside the program. D-Bus and polkit
only find it with `PREFIX=/usr`.

Build Arara the same way from [its repository](https://github.com/apexsur/arara),
then carry on from step 3.
