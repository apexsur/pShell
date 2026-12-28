# Using pShell

How to get around, and what can be changed. To install it, see the [install guide](install.md).

## Getting around

**Settings > Gestures** has three ways, and *Automatic* picks one: the home button where the device
has one, swipes everywhere else.

| Way | Does |
| --- | --- |
| Swipes | A pill at the bottom, and the gestures below |
| Three buttons | Back, home and recent apps, always there. Recent apps twice: the app before this one |
| Home button | Nothing on the screen. Press for home, twice or held for recent apps; pull the keyboard up from the lower edge |

The keys a device has always work, whichever is chosen.

## Gestures

| Gesture | Does |
| --- | --- |
| Swipe up on the home screen | App drawer |
| Swipe up from the bottom of an app | Home |
| Swipe up from the bottom and pause | Recent apps; swipe a card up to close it |
| Swipe along the bottom bar | The app before this one |
| Pull down from the top | Quick settings and notifications |
| Swipe in from a side, or Esc | Back |
| Hold an icon or the wallpaper | Home settings, widgets and icon actions |
| Hold an icon on home, then move | Move it; drop it on another for a folder |
| Press the power button | Screen off |
| Hold the power button | Screenshot, lock, sleep, switch user, restart, power off |
| Press Print Screen | Take a screenshot |

Screenshots go to **Pictures/Screenshots** (using your configured Pictures folder). Tap the saved
notification to open that image in Gallery. Capture is available in an unlocked session after leaving setup.

## Desktop mode

**Settings > Desktop and tablet** turns it on, and so does the **Desktop** tile in the quick settings on larger
screens. Every app gets a window, the shell's own too.

- **Dock:** the ring at its left end opens the start menu. Then come all apps, open windows, the apps you keep there
  and those that are open. A click with the right button keeps or removes one.
- **Bars:** one at the top and one at the bottom, or everything at the bottom. The dock can hide behind windows.
- **Windows:** drag one to a side or a corner to snap it, or to the top to make it as large as the screen. Rest on the
  large button in its title bar to choose from more layouts. Two windows side by side share the edge between them.
- **Notifications** are at the left end of the bar, **quick settings** at the right.
- A finger that rests is the right button.

| Keys | Do |
| --- | --- |
| Logo | Start menu; type to search |
| Logo + arrow | Snap left or right, make larger, make smaller |
| Alt + Tab, Logo + Tab | Choose a window |
| Logo + 1 to 9 | The apps in the dock |
| Logo + D | Show the desktop, and the windows again |
| Logo + S, A, N | All apps, quick settings, notifications |
| Logo + E, I, T | Files, Settings, the terminal |
| Logo + L | Lock |
| Alt + F4 | Close the window; Ctrl + Q or W does it in the shell's own |

On a tablet without desktop mode, the dock shows the last three apps you used behind a thin line. The same page turns
that off.

## Other apps' looks

With **Settings > Wallpaper and colour > Colour other apps too** on, GTK 3, GTK 4, libadwaita, Qt and KDE apps take the
shell's colours. In the Harpia style they also take its shapes. Your own theme files are kept and come back when you
turn it off. Qt Widgets apps need `qt6ct`.

## Home widgets

Hold the wallpaper, choose **Widgets**, then select **Clock** or **Calendar Agenda**. Hold a
widget to move, resize or remove it. Drag it by its body to move it, or choose **Resize** and
drag or tap the new bottom-right cell. Hold a moving widget by a side of the screen to change
pages. A highlighted rectangle shows a valid destination. Tap outside the grid to cancel.

The Clock opens the Clock app. The Agenda shows events from the built-in Calendar and opens
the selected event on tap. Positions and sizes are saved per user. If rotation temporarily
leaves less room, the widgets fit the available grid and recover their saved layout when you
rotate back.

## Icons and wallpapers

![The Icons panel in different styles and colours](pictures/icons.webp)

Hold the wallpaper and choose **Icons**. The panel changes the icons above it as you touch it:

- **Style:** carved, glass, line, classic or Material.
- **Colours:** the original ones, dark, clear or tinted. Clear icons are glass, with the wallpaper frosted behind
  them where the shell blurs. The two sliders choose a tint, from light to dark, with plain steel at the left end.

Colours also apply to the icons of other apps. **Settings > Icons** has the same, with shape, size and an icon for
one app.

Nine wallpapers are made for these icons, each in a tall version for phones and a wide one for tablets and
desktops. The one that fits is shown, also after turning the device.

## Camera, Recorder and Monitor

- **Camera:** photos go to `Camera` in your folder for pictures. Two fingers enlarge what you see, not the photo. The
  buttons at the top open Gallery, set a timer, and change to another camera if there is one. The camera is off
  whenever something covers it.
- **Recorder:** goes on while you use other apps; tap the button again to stop. Recordings go to `Recordings` in your
  folder for music. Tap one to play it.
- **Monitor:** processor, memory, heat, and the programs behind them. Tap one of yours to end it.

## Settings worth knowing

- **Wallpaper and colour > Text on the wallpaper:** *Automatic* writes dark on bright pictures and white on others.
- **Status bar:** date, network speed, and camera cutout presets (punch holes, notches, islands).
- **Home:** the dock as a plate, or edge to edge as on phones with a home button.
- **Lock screen:** clock position and size, notification style, shortcuts in its corners. With
  **Glass** it lifts like a sheet of glass, and the PIN pad follows your finger.
- **Sound:** a volume for each app (needs `pactl`).
- **Display > Blur:** off by default below 2 GB of memory.
- **Keyboard:** QWERTY, QWERTZ or AZERTY; hold a key for accents and numbers; an emoji page.
- **Terminal:** install a newer Arara for yourself, and undo it.
- `PSHELL_SCALE=2` in `/etc/environment` overrides the automatic size;
  `--skip-setup` or `PSHELL_SKIP_SETUP=1` skips first-start setup for the session.
  You can also skip from the Welcome screen or run setup again from **Settings > About this device**.

## What it uses

Only D-Bus and a font (Inter, Noto Sans or DejaVu Sans) are required. Everything else is optional,
and the shell hides what's missing:

| For | Install |
| --- | --- |
| Wi-Fi, calls, SMS | NetworkManager, ModemManager |
| Fingerprint unlock | fprintd |
| Vibration and sounds | feedbackd, or `pw-play` and a sound theme |
| Camera | A webcam, or a phone's camera whose driver gives finished pictures; an account in the group `video` |
| Recorder | `pw-record`, `parecord` or `arecord` |
| Drawing on the graphics chip, also for apps | Mesa: `libegl1`, `libgles2` and `libgbm1` on Debian |
| Music | `pw-cat`, `pacat` or `aplay`; `curl` for YouTube |
| Videos | mpv, Celluloid, VLC, `gst-play-1.0` or `ffplay` |
| A volume for each app | `pactl` |
| Emoji in colour | Noto Color Emoji |
| Several users and a login screen | greetd |
| Firefox with its address bar at the bottom | `firefox-esr-mobile-config` or `mobile-config-firefox` |
| Android apps | Waydroid, a kernel with binder, and PipeWire or PulseAudio |
| Theming Qt Widgets apps | `qt6ct` |
