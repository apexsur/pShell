# TODO

What is planned, and what you can take. The order is a plan, not a promise. Much of this comes from
[tero](https://github.com/apexsur/tero), a compositor for laptops that is no longer developed.

## Take a task

1. **Check that it is free:** look through the [open pull requests](https://github.com/apexsur/pShell/pulls).
2. **Check that it may start.** Each part below says how far it is:
   - *Ready:* start. Small, or its design is there.
   - *Needs a design:* it is settled that we want it, and roughly how. Write down what exactly you would build, as a
     file in `docs/superpowers/specs/` or in an issue, and wait for an admin's yes. No code before that.
   - *To be discussed:* it isn't settled whether we want it.
3. **Do it,** as [CONTRIBUTING.md](CONTRIBUTING.md) says, and tick its box in the same pull request.

Everything people see or operate also has to follow [ACCESSIBILITY.md](ACCESSIBILITY.md).

## First

*Ready.* The rest builds on these.

- [ ] **A test client for the Wayland server:** a helper in the tests that connects as an app does, opens a window, and
  sees what comes back. Nothing tests the server that way today, so no protocol can start with a failing test
- [ ] **Replace `chrono`,** which nobody maintains any more, with `jiff` or `time`. Then take its exception out of
  `deny.toml`
- [ ] **ISC among the licences** of the Arch, Alpine and Nix packages, if `libloading` ends up in them

## Reliability

*Needs a design.*

- [ ] **A crash costs less:** a small parent process starts pShell again in the same session. It is locked then if there
  is a PIN or a password. After several crashes in a row it starts in a safe mode, and a record of each crash stays on
  the device. Open apps still close. [Decision 9](docs/decisions/0009-a-parent-restarts-the-shell.md)
- [ ] **Screen, touch and keys through logind** or elogind, over D-Bus. Then your account needn't be in the groups
  `video` and `input`, and Ctrl + Alt + F2 works. Without such a service it goes on as now.
  [Decision 10](docs/decisions/0010-devices-through-logind.md)
- [ ] **Locked before sleep:** sleep waits until the lock screen is drawn, so that nothing shows on waking
- [ ] **Clean logout:** apps are asked to close and get 5 seconds to save. What is left then is ended

## Apps

*Needs a design.*

- [ ] **Who gets the focus:** an app can only bring a window forward with a token that nobody can guess and that a tap
  led to. Links open their app in the phone view too. On the desktop nothing takes the keys from the window you type in:
  the dock marks who wants to be seen. A window opens on the desktop where its app was started.
  [Decision 11](docs/decisions/0011-focus-needs-a-token.md)
- [ ] **Hidden apps rest.** [Decision 12](docs/decisions/0012-hidden-apps-rest.md)
  - [ ] They are told that nobody sees them, so that they stop drawing
  - [ ] After some minutes they are frozen, except for calls, music, downloads, chats and what you choose
  - [ ] The app in front gets the processor first
  - [ ] In desktop mode, windows without the focus draw less often, except for videos
- [ ] **Autostart:** what is in the usual folders starts along
- [ ] **One systemd unit for each app,** where systemd runs, and the message bus of the login. Shows what each app uses,
  and one that runs out of memory doesn't take others with it.
  [Decision 13](docs/decisions/0013-apps-as-systemd-units.md)
- [ ] **Apps started elsewhere show:** from a terminal or by another app
- [ ] **X11 apps** through a helper of our own, with clipboard and dragging in both directions.
  [Decision 14](docs/decisions/0014-an-x11-helper-of-our-own.md)

## Clipboard

*Needs a design.*

- [ ] **What you copied stays** when its app closes, up to a certain size
- [ ] **History:** choose from the last things you copied, on the touch keyboard or with a shortcut. What apps mark as
  secret is left out

## Desktop

*Needs a design.*

- [ ] **More than one screen.** [Decision 16](docs/decisions/0016-screens-and-sharing.md)
  - [ ] The same picture on both
  - [ ] The phone stays a phone, and the monitor is a desktop
  - [ ] Windows on every monitor, each with its own scale and desktops. They return when a monitor comes back
- [ ] **Screenshots and sharing the screen** for apps: pShell asks in its own look which screen or window, and shows a
  sign while it lasts. Tools such as `grim` and OBS work too
- [ ] **Tiling, for each desktop:** new windows divide the space, and tiles can be dragged, swapped and resized
- [ ] **Better snapping:** thirds, more shared edges, and a suggestion for the other half
- [ ] **Laptop lid:** choose whether closing it sleeps, locks, or goes on with a monitor
- [ ] **Admin prompts:** a polkit agent, so that graphical tools can ask for your password
- [ ] **Password store,** as browsers and mail programs expect one
- [ ] **VPN** through NetworkManager, with a tile in the quick settings
- [ ] **Printers:** adding them, and what is being printed

## Input

*Needs a design.*

- [ ] **Chinese, Japanese and Korean** through fcitx5 or IBus
- [ ] **Touchpad gestures:** three fingers change desktops or show all windows, and apps get pinching
- [ ] **Pens** with pressure. Needs a device to try it on
- [ ] **Automation:** tools such as `wtype` can type and click
- [ ] **Virtual machines** can get shortcuts such as Logo + L while they have the focus

## Accessibility

*Needs a design.* What there is, and what isn't, is in [ACCESSIBILITY.md](ACCESSIBILITY.md).

- [ ] **Screen reader:** pShell says what it shows, for Orca and others
- [ ] **Magnifier**
- [ ] **More contrast,** and apps are told about it and about less movement
- [ ] **Everything with a keyboard,** also home screen, quick settings and lock screen

## Protocols

[docs/protocols.md](docs/protocols.md) has every protocol there is, what pShell offers, and what is planned for it.
Which programs may use the powerful ones is [decision 15](docs/decisions/0015-powerful-protocols.md).

*Ready,* once there is a test client:

- [ ] **The real refresh rate** instead of always 60 Hz
- [ ] **Parts of a window change together:** `sync` of subsurfaces
- [ ] **Turned pictures:** `wl_surface.set_buffer_transform`
- [ ] **Does an app still answer?** `xdg_wm_base.ping`, and an offer to end it

*Needs a design:*

- [ ] **Dialogs of another app's window:** xdg-foreign, for the file chooser of Flatpak
- [ ] **Small conveniences:** icons set by apps, a bell you can see, tabs dragged out of a window, blur behind windows
- [ ] **Windows come back** where they were after a restart: xdg-session-management
- [ ] **Mouse in games:** pointer-constraints and relative-pointer
- [ ] **Smooth video:** presentation-time, fifo and commit-timing
- [ ] **Fast monitors:** the fastest mode, variable refresh rate and tearing. Needs such a monitor
- [ ] **For tools:** ext-data-control and ext-idle-notify
- [ ] **What sandboxed apps see:** security-context, with a list of what is harmless, and a test that anything new isn't
  on it by itself
- [ ] **Colours and HDR:** much later. pShell draws with OpenGL ES 2 or on the processor

*To be discussed:* all the others, whether stable, staging or experimental, and those of wlroots, KDE, COSMIC and
Hyprland. The table says which.

## Ideas of our own

*To be discussed.* They were planned for tero, because we haven't found them in others, or only in part.

- [ ] **Undo:** a shortcut takes back what was done to windows, step by step: moved, resized, or sent away
- [ ] **Peek:** hold Logo and a digit to look at another desktop, and let go to be back
- [ ] **Keys you can see:** hold Logo for a moment, and each window shows the key that leads to it, and each digit what
  is on its desktop
- [ ] **Watch a window:** mark one, and pShell tells when it goes quiet or starts to change, such as a long build
- [ ] **Macros:** record what you do with windows under a letter, and play it again
- [ ] **At home with [Arara](https://github.com/apexsur/arara):** at least 80 columns where there is room, and a new
  terminal in the same folder. An app started from a terminal takes its place, and gives it back
- [ ] **Panic key:** blurs all windows and turns the sound off, without locking. The same key ends it
- [ ] **Window inspector:** the processes, memory, frames and protocols behind a window. From there, limit, pause or end
  it
- [ ] **Latency meter:** the time from a key to the new picture, for each app
- [ ] **Protocol trace:** the Wayland messages of an app while it runs, without restarting it
- [ ] **Changes that happen together or not at all:** a script sends several at once, or asks where each window would end
  up, and nothing moves
- [ ] **Pipe a window:** hand its picture, or the text of a terminal, to any command
- [ ] **Projects as files:** a text file says which apps a desktop has, and where. One command opens all of it, and
  another one writes the file from what is open
- [ ] **Desktops with surroundings of their own:** a folder, variables and a network, such as a VPN or none at all, for
  every app that is opened there
- [ ] **Processor and video memory for the app in front first**
- [ ] **Frame limit** for windows without the focus
