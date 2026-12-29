# 15. All but sandboxed apps may use powerful protocols

2026-12-29, accepted

**Context.** Some protocols let a program read the clipboard, record the screen or type. pShell offers none of them yet,
but sharing the screen and automation need some.

**Decision.** Every program may use them, except those in a sandbox such as Flatpak. Those see a list of harmless
protocols and ask for the rest through a portal. What is new isn't on the list by itself, and a test makes sure of that.
Asking for every program was considered, and so were portals alone.

**Consequences.** Tools such as `wl-clipboard` and `grim` work. A program outside a sandbox could read your files
anyway, so asking would only look safe.
