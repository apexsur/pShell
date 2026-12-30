---
name: add-protocol
description: Use when pShell should offer a Wayland protocol or a newer version of one, when an app says that the compositor lacks something, or when working in src/screen/wl.rs or src/screen/wl/
---

# Add a Wayland protocol

## Before any code

1. Look it up in [docs/protocols.md](../../../docs/protocols.md). **Open** means that the user has to decide first.
   **Planned** may need a design, which [TODO.md](../../../TODO.md) says.
2. Read the protocol's XML from the source of the `wayland-protocols` crate, all of it, errors and versions included:
   `find ~/.cargo/registry/src -path "*wayland-protocols*" -name "*.xml" | grep NAME`
3. Can it watch or control other apps? Then it is powerful, and sandboxed apps mustn't see it:
   [decision 15](../../../docs/decisions/0015-powerful-protocols.md).

## Where it goes

| File | Holds |
| --- | --- |
| `src/screen/wl.rs` | The server: `State`, surfaces, seat, output, and the oldest globals in `Server::new` |
| `src/screen/wl/windows.rs` | xdg-shell |
| `src/screen/wl/scale.rs` | viewporter, fractional-scale: a short example to copy |
| `src/screen/wl/chip.rs` | Pictures from the graphics chip |
| `src/screen/wl/extras.rs` | Small ones, each a few lines |

Each file has `offer(dh)`, which makes the globals, and uses `bind!(…)` for what only has to be bound. A new protocol
of more than about 100 lines gets a file of its own.

## Steps

1. **A failing test** in `src/tests/wayland.rs`, as in the skill `test-first`: what an app sends, and what it gets back.
2. **Say the version you really have.** With version 3 you promise all requests and events up to 3.
3. **Don't trust the app.** Sizes, numbers and order can be anything. Post the errors that the XML names. Nothing an app
   sends may crash the shell, make it wait, or grow without limit. Test at least one app that does it wrong.
4. **Give everything back** when the app is gone: a client that disconnects halfway leaves nothing behind.
5. **Try a real app,** and say which one, with which version.
6. **Memory:** `tools/dev sanitize address wl::` if there is anything `unsafe`.
7. Change the table in `docs/protocols.md`, and tick the box in `TODO.md`.
