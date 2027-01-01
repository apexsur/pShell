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
| Pull down from the top | Quick settings and notifications. **Settings > Quick settings > In two halves** gives notifications the left and controls the right; swipe sideways for the other |
| Swipe in from a side, or Esc | Back. The arrow lights up where letting go is enough |
| Hold an icon or the wallpaper | Home settings, widgets and icon actions |
| Tap the squares at the top of the quick settings | Apps that go on in the background, with their menus. The button is only there while there are any; on a narrow screen it takes the place of the pencil |
| Hold a tile in the quick settings | Networks or Bluetooth devices to choose from; for other tiles, their settings |
| Hold an icon on home, then move | Move it; drop it on another for a folder |
| Press the power button | Screen off |
| Hold the power button | Screenshot, lock, sleep, switch user, restart, power off |
| Press Print Screen, or power and volume down together | Take a screenshot |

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
- **Desktops:** there are four, each with its own windows. The dots in the middle of the bar at the top show them and
  change between them, and so does **All windows**. The menu of a title bar sends a window to another one. **Settings >
  Desktop and tablet** has their number.
- **Cards** on the desktop show the time, the weather, tasks, the agenda or music. Click the desktop with the right
  button to choose.
- **Notifications** are at the left end of the bar, **quick settings** at the right.
- A finger that rests is the right button.

| Keys | Do |
| --- | --- |
| Logo | Start menu; type to search |
| Logo + arrow | Snap left or right, make larger, make smaller |
| Logo + Ctrl + left or right | The desktop beside this one; with Shift the window comes along |
| Alt + Tab, Logo + Tab | Choose a window |
| Logo + 1 to 9 | The apps in the dock |
| Logo + D | Show the desktop, and the windows again |
| Logo + S, A, N | All apps, quick settings, notifications |
| Logo + E, I, T | Files, Settings, the terminal |
| Logo + L | Lock |
| Alt + F4 | Close the window; Ctrl + Q or W does it in the shell's own |

On a tablet without desktop mode, the dock shows the last three apps you used behind a thin line. The same page turns
that off.

## Apps

Apps that are installed or removed appear and disappear by themselves, within a few seconds. Hold one in the app drawer to
hide it, to put it in a folder or, if it isn't part of the shell, to remove it. **Settings > Apps** has the same, and
**Hidden apps** there opens them or shows them again.

Folders come first in the app drawer. Hold one to change its name and what is in it. A search also finds the apps in
folders.

**Hidden apps > Ask for the lock** wants your PIN or password before it shows which apps are hidden. They also stay out
of the recent apps, and their notifications only say that there is one. Their files are not encrypted.

Removing a package asks for your password, and needs `sudo` or `doas`.

Hold an icon and drag it to put it elsewhere, also into the dock, out of it and within it. The dock holds five.

## Sounds

**Settings > Sound and notifications** chooses between the sound themes that are installed and pShell's own sounds,
which are also there where no theme is. Notifications, messages, calls and alarms can each have a file instead: Ogg,
FLAC, WAV or MP3. The keyboard and the PIN pad can click. Where `feedbackd` runs, it still vibrates.

## Lock screen

What is playing shows above the shortcuts, with its buttons and a line to drag. This works for Music and for every
player that speaks MPRIS. The other way round, `playerctl`, KDE Connect and headphones can control Music.

**Settings > Lock screen** can shuffle the digits of the PIN pad. **Settings > Display > Wake by touch** turns the
screen on with one or two taps, on devices whose screen feels touch while it is dark.

**Settings > Users** has a picture for you. It is kept as `~/.face`, and AccountsService gets it too where it is there.

## Files

Files shows your folders, drives and cards wherever they are mounted, and the whole system. **Go to a folder** takes a
path. It changes only what your account may change.

## Bluetooth

**Settings > Bluetooth** lists your devices and those around you. Set a new one to pairing mode, then tap it. If a code
appears, compare it or type it on the other device. The list needs BlueZ.

## Other apps' looks

With **Settings > Wallpaper and colour > Colour other apps too** on, GTK 3, GTK 4, libadwaita, Qt and KDE apps take the
shell's colours. In the Harpia style they also take its shapes. Your own theme files are kept and come back when you
turn it off. Qt Widgets apps need `qt6ct`.

**Corner roundness**, on the same page, goes from square to rounder than usual. Cards inside the shell's own apps keep
their shape.

## What apps ask the system

Flatpak apps and some others don't open files themselves: they ask through `xdg-desktop-portal`. pShell tells them
whether it is dark or light and its accent colour, also when **Colour other apps too** is off. Choosing files and
most other questions need `xdg-desktop-portal-gtk`. They open on top of the app you use, and closing them shows it again.

Debian and Fedora install that package along with pShell. Elsewhere, do it yourself, then log in again:

| System | Do this |
| --- | --- |
| Arch | `sudo pacman -S xdg-desktop-portal-gtk` |
| Alpine, postmarketOS | `sudo apk add xdg-desktop-portal-gtk` |
| NixOS | set `xdg.portal.enable = true;` and `xdg.portal.extraPortals = [ pkgs.xdg-desktop-portal-gtk ];` |

Sharing the screen and taking screenshots through the portal don't work: pShell has no way yet to give apps its picture.
Its own screenshots do.

## Home widgets

Hold the wallpaper, choose **Widgets**, then tap one of the pictures: clock, dial clock, weather, agenda, month,
tasks, now playing, photos, note, battery, or storage and memory. Most show more when they are larger: weather its next
hours and days, now playing a line to seek with. Hold a
widget to move, resize or remove it. Drag it by its body to move it, or choose **Resize** and
drag or tap the new bottom-right cell. Hold a moving widget by a side of the screen to change
pages. A highlighted rectangle shows a valid destination. Tap outside the grid to cancel.

The ring before a task ticks it off. Photos takes another of your pictures every hour, and Note shows the first of your
notes. The Clock opens the Clock app. The Agenda shows events from the built-in Calendar and opens
the selected event on tap. Weather asks for news now and then while it is shown. Positions and sizes are saved per user. If rotation temporarily
leaves less room, the widgets fit the available grid and recover their saved layout when you
rotate back.

## Icons and wallpapers

![The Icons panel in different styles and colours](pictures/icons.webp)

Hold the wallpaper and choose **Icons**. The panel changes the icons above it as you touch it:

- **Style:** carved, glass, line, classic or Material.
- **Colours:** the original ones, dark, clear or tinted. Clear icons are glass, with the wallpaper frosted behind
  them where the shell blurs. The two sliders choose a tint, from light to dark, with plain steel at the left end.

More than 200 well-known apps, such as browsers, mail, office, games and chats, also get a picture in the carved, glass or
line style. It shows what they are for, in a colour of their own. **Settings > Icons > Known apps in this style too**
turns that off.

Colours also apply to the icons of other apps. **Settings > Icons** has the same, with shape, size and an icon for
one app.

Fourteen wallpapers are made for these icons, each in a tall version for phones and a wide one for tablets and
desktops. The one that fits is shown, also after turning the device. **Settings > Wallpaper and colour >
Another one each day** lets them take turns.

## Search

The search in the app drawer and in desktop mode's start menu finds apps. It also calculates, `12 * 3.5`, and converts,
`5 km in miles`. Enter goes on with the result.

## Wi-Fi for another phone

**Settings > Network** shows a QR code for a saved network with the squares button beside it. Another phone's camera
joins with it. The code contains the password, so your PIN or password is asked for first, where there is one.

## Automatic brightness

Devices with a light sensor have **Settings > Display > Automatic**. Moving the brightness slider corrects it, and it
remembers that.

## Weather, Tasks, Contacts, Editor, Converter and Mines

- **Weather:** the next hours and days for places you look up. The forecast comes from [Open-Meteo](https://open-meteo.com),
  which gets the coordinates of the place. Nothing is asked before you add one.
- **Tasks:** with a day and a star. Those for today are listed in a notification at nine in the morning.
- **Contacts:** the same people Phone and Messages know, with an email address and a note. It reads and writes vCards
  (`.vcf`).
- **Editor:** for text files up to 256 KB. Files opens them in it.
- **Clock:** alarms, a timer and a stopwatch. An alarm rings over the lock screen, also with Do not disturb, and
  snoozes for ten minutes. It wakes a sleeping device if its hardware clock can and your account is in the `video` group.
- **Converter:** in the Calculator, with the arrows at the top. It knows length, weight, temperature, volume, area, speed, time, data, energy and pressure.
- **Mines:** the game, in three sizes. Hold a place to put a flag.

## Music on a computer

With the device on a computer's USB port, open **Music** and turn on **Show over USB**. The computer then finds a music
player with the name of your device and *(pShell)*, and can copy what is in your folder for music. It can't add, change
or delete anything.

- **The USB network stops for some seconds** each time this goes on or off, and SSH over the same cable with it. Then
  both come back.
- It is off until you turn it on, and ends when you turn it off, close Music, stay away from it for a minute, or pull
  out the cable (after up to half a minute).
- While the screen is locked with a PIN or password the computer sees nothing, and a copy that is under way stops. The
  screen stays on by itself while something is copied.
- Everything in that folder can be seen, also `Recordings` from the Recorder. Hidden files and links can't.
- Windows and most Linux desktops show such players in their file manager. **macOS doesn't**: it needs an extra program
  for MTP. It isn't an iPod, so iTunes, Finder and Apple Music don't know it.
  Copy the files to the computer first, then add them to iTunes.

The switch is only there on devices that can be plugged into a computer. It needs a system that set up USB for that, as
Orchard does, a kernel with FunctionFS, and polkit. If the network over USB doesn't come back, unplug the cable and plug
it in again, then run `sudo /usr/lib/pshell/pshell-usb --restore` on the device, or restart it.

## Camera, Recorder and Monitor

- **Camera:** photos go to `Camera` in your folder for pictures. Two fingers enlarge what you see, not the photo. The
  buttons at the top open Gallery, set a timer, and change to another camera if there is one. The camera is off
  whenever something covers it.
- **Recorder:** goes on while you use other apps; tap the button again to stop. Recordings go to `Recordings` in your
  folder for music. Tap one to play it.
- **Monitor:** processor, memory, heat, and the programs behind them. Tap one of yours to end it.

## Settings worth knowing

- **Wallpaper and colour > Style:** *Harpia* is always steel and *Monochrome* always grey. The others take the colour
  you choose or the wallpaper's. Choosing a colour while Harpia is on changes the style to *Tonal*.
- **Wallpaper and colour > Text on the wallpaper:** *Automatic* writes dark on bright pictures and white on others.
- **Status bar:** date, network speed, and camera cutout presets (punch holes, notches, islands).
- **Storage:** how full each drive is, what your folders take up, and buttons to empty the trash and to remove songs
  kept from the web.
- **Home:** the dock as a plate, or edge to edge as on phones with a home button.
- **Lock screen:** clock position and size, notification style, shortcuts in its corners. With
  **Glass** it lifts like a sheet of glass, and the PIN pad follows your finger.
- **Lock screen > Unlock with:** your phone's password (the one of your account), a PIN only for this screen, or a
  swipe. The password is typed once before it counts, so you can't choose one that doesn't open the screen. Somebody
  with a PIN keeps it until they choose *Use your phone's password*, which asks for the PIN first. Without
  `unix_chkpwd` (a part of PAM), or with an account that has no password, only a PIN or a swipe can be chosen.
- **Lock screen > Ask for the password:** every time the screen locks, or only 1, 5, 15, 30 minutes or an hour after
  the screen went off. Until then a swipe, the home button or Enter opens it. Time asleep counts, and changing the date
  makes no difference. It always asks after a restart, after you chose **Lock** yourself (also with Logo+L or two
  taps), and after a wrong try. What notifications say stays hidden all that time if you turned it off.
- **Sound:** a volume for each app (needs `pactl`).
- **Display > Display size:** how large everything is drawn, also in open apps. It follows at once. Only steps that leave
  room for Settings are offered, so a small screen may have fewer. **Text size** changes only the letters.
- **Display > Resolution:** for monitors with more than one mode. A new one goes back by itself after 15 seconds unless
  you keep it. Each display remembers its own; *Automatic* is the one it prefers.
- **Monitors:** a monitor plugged in beside the phone turns desktop mode on by itself and shows the same picture,
  centered and without stretching it, in its preferred mode. Unplugging it returns to the phone layout unless Desktop
  mode was already chosen.
- **Display > Blur:** off by default below 2 GB of memory.
- **Display > Font:** any font that is installed, for the shell and for GTK and Qt apps. *Automatic* takes Inter,
  Noto Sans or DejaVu Sans.
- **Home screen > All apps:** *In a list* is the app drawer. *Sorted by purpose* shows them on cards, your own folders
  first: a large icon opens its app, the small ones and the name open the card. *On the home screen* gives every app a
  place on the pages, new ones too, and swiping up searches. Each way keeps its own home screen.
- **Home screen > Dock:** *Only the icons* takes away what is behind them, with a wide search bar below as on a Pixel.
  Turn the search bar off as well for the look of One UI. *None* takes the icons away too; they come back with the dock.
- **Language:** the shell is in English, German, Spanish, French and Portuguese, and other programs use the same
  language from their next start. A few rare messages are still in English.
- **Keyboard > Real keyboard:** the layout of a keyboard with a cable or over Bluetooth, with its dead keys and AltGr.
  *Automatic* takes the one the system was set up with. Super and the space bar change to the American
  layout and back.
- **Keyboard:** QWERTY, QWERTZ or AZERTY; hold a key for accents and numbers; an emoji page.
  Words to choose from are above the letters, and a word can be drawn from letter to letter without lifting the finger.
  Neither works for passwords or in terminals, and what is learned stays in `~/.local/share/pshell/words.json`.
  English comes along; other languages need their hunspell dictionary. Terminals get a row with Esc, Tab, Ctrl, Alt and
  arrows, and so can every app.
  **Show the keyboard** can wait until you touch a field, keep it down while a real one is connected, or never show it. A password on
  the lock screen always gets it, and programs other than the shell's own can have it pulled up by hand.
- **Terminal:** install a newer Arara for yourself, and undo it.
- `PSHELL_SCALE=2` in `/etc/environment` overrides the automatic size, and **Display size** starts from there;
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
| Camera | For webcams, an account in the group `video`. For the cameras of phones: PipeWire with libcamera, `pw-dump`, and GStreamer's `gst-launch-1.0` with the plugin for PipeWire (on Debian `libspa-0.2-libcamera`, `pipewire-bin`, `gstreamer1.0-tools`, `gstreamer1.0-plugins-base` and `gstreamer1.0-pipewire`) |
| Recorder | `pw-record`, `parecord` or `arecord` |
| Drawing on the graphics chip, also for apps | Mesa: `libegl1`, `libgles2` and `libgbm1` on Debian |
| Music | `pw-cat`, `pacat` or `aplay`; `curl` for YouTube |
| Music on a computer over USB | polkit, and a kernel with FunctionFS |
| Weather | `curl` |
| Videos | mpv, Celluloid, VLC, `gst-play-1.0` or `ffplay` |
| A volume for each app | `pactl` |
| Emoji in colour | Noto Color Emoji |
| Several users and a login screen | greetd |
| Firefox with its address bar at the bottom | `firefox-esr-mobile-config` or `mobile-config-firefox` |
| Android apps | Waydroid, a kernel with binder, and PipeWire or PulseAudio |
| Choosing files in Flatpak and some other apps | `xdg-desktop-portal-gtk` |
| Theming Qt Widgets apps | `qt6ct` |
