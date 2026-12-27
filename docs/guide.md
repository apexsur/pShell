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
| Music | `pw-cat`, `pacat` or `aplay`; `curl` for YouTube |
| Videos | mpv, Celluloid, VLC, `gst-play-1.0` or `ffplay` |
| A volume for each app | `pactl` |
| Emoji in colour | Noto Color Emoji |
| Several users and a login screen | greetd |
| Firefox with its address bar at the bottom | `firefox-esr-mobile-config` or `mobile-config-firefox` |
| Android apps | Waydroid, a kernel with binder, and PipeWire or PulseAudio |
| Theming Qt Widgets apps | `qt6ct` |
