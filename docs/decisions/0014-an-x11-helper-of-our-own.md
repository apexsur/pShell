# 14. An X11 helper of our own

2026-12-29, accepted

**Context.** Older games, Wine and some other apps need X11. `xwayland-satellite` would do it, with gaps in dragging,
scaling and the placing of windows.

**Decision.** We write our own in Rust, after the design of tero's, with clipboard and dragging in both directions. It
only starts when an X11 app does.

**Consequences.** X11 apps feel like the others. It is a lot of work: tero's has about 5,300 lines of C. It is a process
of its own, so a mistake in it doesn't take the shell along.
