# Wayland protocols

What apps can ask pShell for, every protocol there is, and what is planned for it. As of 29 December 2026, with
wayland-protocols 1.50.

- **Yes:** pShell offers it, with this version. The number behind it is the newest there is.
- **Planned:** settled in [TODO.md](../TODO.md). It may still need a design.
- **Open:** still to be discussed.
- **No:** replaced by another one, or made for something pShell isn't.

"Powerful" ones let a program watch or control others. Sandboxed apps don't see those:
[decision 15](decisions/0015-powerful-protocols.md).

## Wayland itself

| Interface | pShell | Newest | |
| --- | --- | --- | --- |
| `wl_compositor` | 5 | 7 | Turned pictures (`set_buffer_transform`) aren't drawn turned yet. Planned |
| `wl_subcompositor` | 1 | 1 | Parts of a window don't wait for each other yet. Planned |
| `wl_shm` | 1 | 3 | |
| `wl_output` | 4 | 4 | Always says 60 Hz. Planned: the real rate |
| `wl_seat` | 7 | 11 | |
| `wl_data_device_manager` | 3 | 4 | Clipboard and dragging |
| `wl_fixes` | | 2 | Open |

## wayland-protocols

### Stable

| Protocol | pShell | What it is for |
| --- | --- | --- |
| xdg-shell | Yes: 5 of 7 | Windows. Planned: telling hidden ones, and asking whether an app still answers |
| linux-dmabuf | Yes: 4 of 6 | Pictures from the graphics chip, without copying |
| viewporter | Yes: 1 | Cropping and scaling |
| presentation-time | Planned | When a frame was really shown, for smooth video |
| tablet | Planned | Pens |

### Staging

| Protocol | pShell | What it is for |
| --- | --- | --- |
| cursor-shape | Yes: 1 of 2 | Pointers by name |
| fractional-scale | Yes: 1 | Sharp at 1.5 and the like |
| xdg-activation | Yes: 1 | Bringing a window forward. Planned: tokens nobody can guess |
| xdg-dialog | Yes: 1 | Dialogs that block their window |
| commit-timing, fifo | Planned | Frames at the right moment |
| ext-background-effect | Planned | Blur behind a window |
| ext-data-control | Planned, powerful | Clipboard tools |
| ext-idle-notify | Planned | Knowing when nobody is there |
| ext-image-capture-source, ext-image-copy-capture | Planned, powerful | Screenshots and sharing the screen |
| security-context | Planned | Saying that an app is in a sandbox |
| tearing-control | Planned | Games that would rather tear than wait |
| xdg-session-management | Planned | Windows come back where they were. The Rust crate doesn't have it yet |
| xdg-system-bell | Planned | A bell you can also see |
| xdg-toplevel-drag | Planned | Tabs dragged out of a window |
| xdg-toplevel-icon | Planned | Icons set by apps |
| xwayland-shell | Planned | Only for the X11 helper |
| color-management, color-representation | Planned, much later | Colours and HDR |
| alpha-modifier | Open | See-through without drawing again |
| content-type | Open | Whether it is a video, a game or a photo |
| drm-lease | Open | A headset gets a screen of its own |
| ext-foreign-toplevel-list | Open, powerful | A list of the windows, for docks and tools |
| ext-session-lock | Open, powerful | Lock screens of others. pShell has its own |
| ext-transient-seat | Open, powerful | A pointer and keys of its own for somebody who is connected from afar |
| ext-workspace | Open, powerful | Desktops, for docks and tools |
| linux-drm-syncobj | Open | Saying exactly when a picture is ready |
| pointer-warp | Open | Moving the pointer within a window |
| single-pixel-buffer | Open | A plain colour without memory |
| xdg-toplevel-tag | Open | Names for windows, for rules |

### Unstable

| Protocol | pShell | What it is for |
| --- | --- | --- |
| idle-inhibit | Yes: 1 | The screen stays on during a video |
| primary-selection | Yes: 1 | Pasting with the middle button |
| text-input v3, and v2 of KDE | Yes: 1 of 2, and 1 | Typing with the touch keyboard. v2 is for older Qt |
| xdg-decoration | Yes: 1 of 2 | Who draws the title bar |
| keyboard-shortcuts-inhibit | Planned | A virtual machine gets Logo + L |
| pointer-constraints, relative-pointer | Planned | The mouse in games |
| pointer-gestures | Planned | Pinching on a touchpad |
| xdg-foreign v2 | Planned | A dialog on another app's window |
| xwayland-keyboard-grab | Planned | Only for the X11 helper |
| input-timestamps | Open | More exact times of keys and touches |
| xdg-output | Open | Position and size of screens. Older tools and the X11 helper want it |
| fullscreen-shell, input-method v1, linux-explicit-synchronization, tablet v1, text-input v1, xdg-foreign v1, xdg-shell v5 and v6 | No | Replaced |

### Experimental

These may change or vanish at any time.

| Protocol | pShell | What it is for |
| --- | --- | --- |
| xx-cutouts | Open | Where the camera and the round corners are. Made for phones |
| xx-fractional-scale v2 | Open | Scaling without rounding |
| xx-hotkey | Open, powerful | Shortcuts that work everywhere |
| xx-image-capture-color-management | Open | The colours of screenshots |
| xx-input-method v2, xx-text-input v3 | Open | What may follow for typing |
| xx-keyboard-filter | Open, powerful | Keys go through a program first |
| xx-session-management | No | xdg-session-management replaced it |
| xx-zones | Open | Apps that place several windows beside each other |

## Outside wayland-protocols

Many programs rely on these, although they belong to one desktop.

| From | Protocol | pShell | What it is for |
| --- | --- | --- | --- |
| Many | input-method v2 | Planned, powerful | fcitx5 and IBus: Chinese, Japanese, Korean |
| Many | virtual-keyboard | Planned, powerful | Tools that type, such as wtype |
| wlroots | virtual-pointer | Planned, powerful | Tools that click |
| wlroots | screencopy | Planned, powerful | Screenshots with older tools, such as grim |
| wlroots | data-control | Open, powerful | Clipboard tools that don't know ext-data-control |
| wlroots | layer-shell | Open | Panels, docks and notifications of others |
| wlroots | foreign-toplevel-management | Open, powerful | Docks and window lists of others |
| wlroots | gamma-control | Open, powerful | Night light of others. pShell has its own |
| wlroots | output-management, output-power-management | Open, powerful | Setting up monitors with tools such as kanshi |
| wlroots | export-dmabuf, input-inhibitor | No | Replaced |
| KDE | blur, contrast, shadow, slide | Open | Effects behind and around windows |
| KDE | server-decoration | Open | Title bars for older GTK |
| KDE | server-decoration-palette, appmenu | Open | Colours of the title bar, and menus outside the window |
| KDE | fake-input, keystate, screencast | Open, powerful | Typing for you, Caps Lock, recording. For KDE Connect and its like |
| KDE | external-brightness, screen-edge, lockscreen-overlay | Open | Brightness of monitors, edges, and calls above the lock screen |
| KDE | plasma-shell, plasma-window-management, plasma-virtual-desktop, output-device and output-management v2, output-order, primary-output | Open, powerful | What Plasma's own panels need |
| KDE | dpms, idle, fullscreen-shell, output-device and output-management v1, remote-access, surface-extension, text-input, eglstream-controller | No | Replaced, or only for KWin |
| COSMIC | a11y | Open | Magnifier and changed colours, set by a program |
| COSMIC | corner-radius | Open | How round a window is, so that blur and shadow fit |
| COSMIC | keyboard-layout, overlap-notify, panel-applet, session-lock-layer, image-capture-source, output-management, toplevel-info, toplevel-management, workspace | Open, powerful | What COSMIC's own panels need |
| Hyprland | global-shortcuts | Open, powerful | Shortcuts that work everywhere |
| Hyprland | input-capture | Open, powerful | One mouse and keyboard for several computers |
| Hyprland | focus-grab | Open | Menus that close when you tap elsewhere |
| Hyprland | surface | Open | See-through windows |
| Hyprland | ctm-control, lock-notify, toplevel-export, toplevel-mapping, workspace-image-capture-source | Open, powerful | Colours of the screen, whether it is locked, recording |

## Adding one

The skill in `.claude/skills/add-protocol` has the steps, for people too. In short: a failing test in
`src/tests/wayland.rs` first, then `src/screen/wl/`, then this table.
