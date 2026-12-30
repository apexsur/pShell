# How it works

The goal: LineageOS's launcher, Trebuchet, as smooth as the hardware allows, on phones and tablets with
Linux. The Xoom (Tegra 2, 1 GB, no usable GPU) is the slowest device we care about.

## Drawing

Here the screen is made of **layers**, such as the wallpaper, the icons and a sheet above them, of which at
most three show at a time. A layer is drawn once, and after that an animation only changes where it is.

- Where the display controller has planes, as on the Xoom, each layer is one: the hardware blends and moves
  them without the CPU.
- Elsewhere the graphics chip does, with GBM, EGL and OpenGL ES 2 from Mesa (`src/screen/gpu.rs`). Each layer is a
  texture, and only the parts of it that were drawn again are uploaded.
- Without either, the CPU puts the same layers together, row by row, straight into the display's memory.

Text, icons, blur and pages are always drawn by the CPU, once. The shell isn't linked to Mesa: it looks for it when it starts, and goes on without it when it is
missing, fails, or only pretends to be a chip (llvmpipe). Of several cards, those that only write into the boot loader's
picture (simpledrm) are tried last. One static file can't load it at all. `PSHELL_GPU=0` never
uses the chip, `PSHELL_GPU=1` always, even before planes. The ignored test `on_a_card` compares what both draw.

Other apps may draw with the chip too, and hand over the buffer itself (linux-dmabuf, `src/screen/wl/chip.rs`). While
such an app fills its place and nothing of the shell moves, the chip draws its buffers straight to the screen. For all
else the picture is copied to the app's layer: as soon as a finger comes down, for a screenshot, and on planes. On the
desktop the window over all others is drawn that way: the desktop's picture has a hole there, and the chip draws the
window below it, so round corners and menus stay right. An open panel needs the picture, and the glass of the dock
takes a look at it ten times a second. The other windows are copied. Frames that come through shared memory are drawn by the CPU, as before. The chip is looked for when the first
app starts, and only real ones are offered. What is not a plain 32-bit format is refused.

After a moment without movement, pictures that only the last movement needed are given back.

So opening the app list, turning a page and scrolling must not draw anything. `Launcher::redraws` counts
what was drawn, and a test keeps it at zero for those three.

Measured on the Xoom (`pshell --demo`, 1280x800, 60 Hz): 60.0 fps with no late frame and 0.11 ms of
work per frame, in 22 MB. With the CPU putting the layers together: 17 fps.

## Glass

`frosted` in pshell-kit (`src/draw/frost.rs`) is the blur: a Gauss with a sigma of 28 dp, then more
saturation, then a tint that gets denser the further the light is from it, so that text can be read on any
picture. It is worked out with fractions on a small copy and rounded once, with a grain, so there are no
bands. It is drawn once, as something opens, on up to four cores; moving it costs nothing.

Something that is part of a layer at rest gets one of its own (`Id::Slip`) while it moves: the card of a held tile and
the notifications in the open shade (`slip.rs`), and a window of the desktop (`desktop/fly.rs`). It is drawn there once,
and once more where it belongs when it arrives. Only small things are drawn for each frame: an icon or a tile under a
finger (`give.rs`), one cell, the dock, or about two rows of the app list where an icon comes or goes (`gaps.rs`). A touch
puts all of that at its place at once.

The lock screen (`src/launcher/glass.rs`) is the exception to drawing nothing while things move. As it lifts,
its lower 66 dp are drawn for each frame, from the layers below. The PIN pad and the time draw the whole
layer, line by line from two pictures. `glass_speed`, an ignored test, says what a frame of each costs. Without
NEON, or with **Glass** off, the lock screen only slides.

## Icons

Our own icons are files without colours: `tools/render` traces the light on them once and keeps apart which part
of the icon each point belongs to. `src/draw/art.rs` puts colours on, which takes well under a millisecond, so a
tint can follow a finger. The panel (`src/launcher/dress.rs`) draws the home screen again at most eight times a
second while a slider is held.

`tools/render/icons.sh` and `tools/render/walls.sh` make the pictures again, on a Mac. They need only Xcode's
command line tools and ImageMagick.

## Parts

| Source directory | Responsibility |
|---|---|
| `src/draw/` | Surfaces, text, icons, Material colours and motion |
| `src/apps/` | App discovery, GTK and Qt themes, terminal and Waydroid |
| `src/launcher/` | Gestures and buttons, panels, lock screen, recent apps, calculator and clock |
| `src/native/` | Built-in app toolkit, setup, settings and other apps |
| `src/screen/` | Display planes, rotation, touch, keyboard, buttons and Wayland |
| `src/services/` | Device information and D-Bus services |
| `src/users/` | Unlocking, login and accounts |

`src/config.rs` defines settings and defaults. `src/launcher/mod.rs` takes input and time
and returns actions for `src/screen/kms.rs`. This separation lets the tests and
`--picture` run without display hardware.

## Rotation

The kernel's accelerometer (IIO) says which way is up. Layers are turned once, when they are copied to the
display, so a sideways shell moves as smoothly as an upright one. The processor draws only the moment of
turning. Without a sensor, `PSHELL_TURN=FILE` reads the quarter turns, 0 to 3, from a file.

Upright, the status bar goes around a camera cutout. Sideways, only a deep one, such as a notch, gets a strip
of the screen to itself.

## Desktop mode

`src/launcher/desktop.rs` decides where windows are, what is on top and what the mouse is on. It answers with orders
(`Mouse`) for the Wayland server, which knows only about other apps' windows. The shell's own apps each run in a small
`Launcher` of their own (`src/launcher/pane.rs`) that draws into the window.

The server (`src/screen/wl/`) gives apps frames from the shell, unless they draw their own title bar. It supports
fractional scaling, cursor shapes, dragging between apps, the middle button's clipboard, modal dialogs, activation and
keeping the screen on during a film.
A phone always has a whole scale, so apps draw exactly its pixels.

To see how an app looks and behaves on Linux, without a display:

    pshell --desktop --size 1440x900 --hand "run gtk4-widget-factory; wait 3; list" --picture window.png

## Built-in apps

They run inside the shell. An app describes what it shows as a `View`: a title and a list of rows, cells,
switches and fields. The toolkit lays that out, draws it, scrolls it and reports taps. Anything slow goes
through `cx.work(...)`, on a thread, and comes back through `App::done`. A crash on such a thread doesn't end
the shell.

An app that shows something live asks for a `beat`. With `only_seen` it rests while the lock screen or a panel covers
it, and that is how the camera goes off.

The camera (`src/services/camera.rs`) speaks Video4Linux with the driver itself. It takes devices that give finished
pictures: MJPEG, YUYV, UYVY, NV12 or RGB. Many phones give only the raw data of the sensor, which needs libcamera
and isn't supported. To try it without one: `modprobe vivid`, then the ignored test `on_a_camera`.

## Music over USB

While Music is open, a computer at the other end of the cable can see the music folder as an MTP media player.

**Is it possible?** Yes, where the device already is a USB gadget with one configuration, in configfs, and the kernel
has FunctionFS. Orchard's gadget is like that: a network (`ncm.usb0`) and a serial console (`acm.usb0`). Ours is added
as the third function. A USB stick would need the mass storage function, which wasn't seen there, and would hand over
a whole file system. An iPod is out: iTunes and Finder want Apple's own protocol and proof of being Apple's.

**Is it safe?** Changing a gadget means unbinding it, so the network over USB, and SSH through it, stops for some
seconds, at the start and at the end. The network device itself stays meanwhile, with its address. A controller
may also have too few endpoints, which only shows once the computer has chosen the configuration, and then nothing of
the gadget would work. So the function counts as added only when the kernel reports it enabled. If that doesn't happen
within 12 seconds, all is put back.

**Why our own responder?** [uMTP-Responder](https://github.com/viveris/uMTP-Responder) is good, and its licence (GPL-3)
would do for a program beside ours. But it is made to run as root with a settings file in `/etc`. It can write, rename
and delete, and we would have to follow the lock, the app and the cable from outside. Debian and
Alpine have packages of it; we found none for Arch. Ours only reads, has no new dependencies, and runs as the user.

It has three parts:

- `src/bin/pshell-usb/` runs as root and does one thing. D-Bus starts it, polkit lets only somebody logged in at the
  device use it, and `Start` has no parameters. It makes `ffs.pshell`, writes fixed descriptors, puts the function last
  in the configuration, and hands over the open endpoints and a socket. It never sees a path or file of the user. When
  the socket closes, because of the switch or a crash of the shell, or when the connection is gone for 10 seconds (30
  if there is only silence), it takes the function out and binds the gadget again. What to undo is in
  `/run/pshell-usb/state`: systemd runs `pshell-usb --restore` after each end, and without systemd the next start does.
- `src/services/mtp/` speaks MTP. A computer gets numbers, never paths. Each file is opened from the music folder on,
  name by name, without following links. Hidden files, pipes and devices don't exist for it. A music folder that is or
  contains the home folder isn't shown. There is no operation that writes: adding songs would need free space, names
  and half-copied files to be handled, and isn't there yet.
- `src/services/usb.rs` connects the two and ends it a minute after Music was left. `Launcher::keeps_music` tells it
  about the lock. While that is on with a PIN or password, there is no storage, and a file on its way stops at the
  next piece (32 KB). The device's name can still be seen, as with other phones.

## Limits

- The shell opens the display and input devices itself, so it needs a seat of its own, and an account in the
  groups `video` and `input`.
- Automatic rotation requires a supported motion sensor.
- The timer runs while the shell does. It doesn't wake a sleeping device.
- `packaging/build.sh armhf` relies on Rust's plain ARMv7 target. Flags that name the processor produce
  instructions a Tegra 2 doesn't have.

## Screenshots

The power menu and Print Screen capture the compositor's current scene in its logical orientation.
They use the same layers as scanout, including Wayland app buffers. Only a capture needs to compose
the layers on the CPU when scanout normally uses hardware planes. A background worker encodes and
saves the PNG. Completed images are available through Gallery, including from the capture notification.

For development, `SIGUSR1` writes the latest capture to `$XDG_RUNTIME_DIR/pshell.png`
in an unlocked session outside setup.

## Pictures

    pshell --size 1440x3040 --app-picture files out.png --hand "tap 300,900; wait 1"

`--hand` plays steps first: `tap`, `hold`, `drag`, `type`, `show APP`, `icons`, `widgets`, `recents`, `lock`, `button`, `ring`,
`sms`, `note`, `music`, `wait`.

## Languages

The source is in English. `data/languages` has a file for each other language, with a line for each text: the English
one, a tab, and the translation. `src/tongue.rs` looks them up in the two places through which all text goes, and says
how gaps and dates are written. `tools/texts.py` lists the texts, `tools/texts.py de` those that German doesn't have yet,
and `tools/texts.py --check` finds mistakes in all files. For a new language, add its file and a line in `ALL`.
What people wrote themselves has to be marked with `tongue::mine`, or drawn with `Letters::own`, so that it stays as it is.
The text of a field stays as it is without a mark, and has to be without one: it is what goes on being written.
