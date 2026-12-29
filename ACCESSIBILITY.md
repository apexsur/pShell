# Accessibility

pShell should work for everybody. It doesn't yet, and this page says plainly what works and what doesn't.

## What works

All of it is in Settings, under Display, Sound and Keyboard:

- **Text and everything else can be larger,** each on its own.
- **Movement can be slower, faster or off.** Without it, everything is at its place at once. A test makes sure of that.
- **Dark and light,** a night light that takes out the blue, and blur that can be switched off.
- **The touch keyboard can be taller,** with borders around the keys, clicks and vibration.
- **Desktop mode works with a real keyboard:** opening, moving and closing windows, the start menu and desktops. The
  [guide](docs/guide.md#desktop-mode) lists the keys.
- **The PIN can be a password,** or a fingerprint.

## What doesn't work yet

- **There is no screen reader.** Nothing in the shell says what it shows, and nothing is read out. If you can't see the
  screen, you can't use pShell today.
- There is no magnifier, and no high contrast.
- Home screen, quick settings and lock screen can't be used with a keyboard alone.
- Swipes have no other way everywhere. **Buttons** instead of gestures helps with getting around.
- There are no sticky keys, and no way to change how long a long press is.
- Apps aren't told if you want more contrast or less movement.

Screen reader support, a magnifier and more contrast are [planned](TODO.md).

## For everything new

Whoever designs or writes something people see or operate checks this before it is finished:

- **Without a swipe:** everything can also be reached with taps, and with a keyboard where there is one.
- **Without precision:** what you tap is at least 48 dp large. Nothing needs dragging only.
- **Without colour:** what is on, chosen or wrong shows by shape or words too.
- **Readable:** text has a contrast of at least 4.5 to 1 on its ground, on any wallpaper, also when it is large.
- **Still:** with movement off, nothing moves. Nothing flashes more than three times a second.
- **Without sound:** whatever makes a sound also shows.
- **In words:** every picture you can tap has a name, so that a screen reader can say it once there is one.

## Tell us

If something keeps you from using pShell, open an
[issue](https://github.com/apexsur/pShell/issues/new?template=barrier.yml). Say what you wanted to do, and what you use
to do it, such as a switch, a screen reader or large text. We treat it as a bug, not as a wish.
