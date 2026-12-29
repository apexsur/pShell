# Working on pShell

pShell is a shell for Linux phones, tablets and laptops in one Rust program, which is also its own Wayland server.
This file has the rules for working on it, for people and AIs alike. [CONTRIBUTING.md](CONTRIBUTING.md) says how to
set up, [docs/design.md](docs/design.md) how the shell works, and [TODO.md](TODO.md) what is planned.

## Commands

Use `tools/dev` for everything. CI and the Git hooks run the same commands, so what passes here passes there.

| Command | Does |
| --- | --- |
| `tools/dev setup` | Once per clone: switches on the Git hooks, and says which programs are missing |
| `tools/dev fmt [files]` | Formats everything, or these files |
| `tools/dev lint` | Runs every linter. A warning is a failure |
| `tools/dev test [words]` | Runs all tests, or those with these words in their names |
| `tools/dev tdd` | Replays the commits that say which tests fail |
| `tools/dev look` | Draws the main screens before and after this branch, and compares looks, size and work |
| `tools/dev miri [words]` | Runs tests in Miri, which finds undefined behaviour |
| `tools/dev sanitize KIND [words]` | The same with a sanitizer: `address`, `leak`, `memory`, `thread` |
| `tools/dev commits` | Checks the commit messages of this branch. `--list` lists the types and scopes |
| `tools/dev deps` | Looks for known holes and unfitting licences among the dependencies |
| `tools/dev check` | Commits, format, linters, tests and replay in one. **Has to pass before a pull request** |
| `tools/dev notes` | Writes release notes from the commits since the last version |
| `tools/dev github` | Compares GitHub's settings with `.github/settings`. Only an admin adds `--apply` |

`cargo run -- --size 1080x2400 --picture home.png` draws the home screen into a file, without a display.

## Where things are

| Folder | Holds |
| --- | --- |
| `src/launcher/` | Home, app list, quick settings, touch keyboard, lock screen, desktop mode |
| `src/native/` | The built-in apps, Settings too |
| `src/screen/` | Display, graphics chip, touch and keys. `wl.rs` and `wl/` are the Wayland server |
| `src/services/` | D-Bus services, network, sound, calls, media, portals |
| `src/users/` | Unlocking, login, accounts |
| `src/apps/` | Finding and starting apps, themes for GTK and Qt |
| `src/draw/` | Icons and what draws them. The rest of the drawing is in [pshell-kit](https://github.com/apexsur/pshell-kit) |
| `src/bin/pshell-usb/` | The helper that runs as root |
| `src/tests/`, `tests/` | Tests of the whole interface, and pretend system services |
| `tools/`, `packaging/`, `vm/` | Commands and hooks, packages, the test machine |

`src/launcher/mod.rs` takes input and time and returns actions. It knows no display, no clock and no D-Bus, so tests
can drive all of it. Keep it that way.

## Test first

A change in behaviour starts with a test that fails. [docs/testing.md](docs/testing.md) shows how.

1. **Red:** commit the test, with just enough code for it to compile, as `test: ...`. Name each test that fails in a
   footer: `Failing-test: launcher::tests::a_held_tile_opens`.
2. **Green:** commit the change as `feat: ...` or `fix: ...`.

CI goes back to the red commit and checks that those tests really fail there, and that they pass at the end. If no
test can show it, such as with a real modem, say so in the commit: `No-test: needs a real modem`.

Never skip a test, weaken what it asks for or silence a warning to make something pass.

## Code

- **Tabs, never spaces,** for indentation in every language. YAML can't have tabs, and gets two spaces.
- Every source file begins with `SPDX-License-Identifier: AGPL-3.0-or-later`.
- Every `unsafe` block has a `// SAFETY:` comment that says why it is sound. After changing one, run Miri and the
  address sanitizer with its tests.
- The slowest device we care about is a 2011 tablet, the Motorola Xoom: two cores, 1 GB, no usable graphics chip.
  Opening the app list, turning a page and scrolling must not draw anything: they only move layers.
- What can be slow goes on a thread: `cx.work(...)` in apps, a worker in services. The main loop never waits.
- The shell starts and works without any optional service: without NetworkManager there is no Wi-Fi, but a home screen.
- It has to build for musl and glibc, on x86-64, 64-bit ARM and 32-bit ARM without NEON.
- A new dependency needs a reason in the pull request. After any change of dependencies, run `tools/licences.py`.
- Follow the code around you: short names in plain words, comments that say why and not what.

## Text

Everything people read is in plain, short English, in the interface as in the documents: say what somebody can do, not
how it works inside. Interface texts are written in English in the source, and translated in `data/languages/`.
`tools/texts.py de` lists what German still lacks.

## Commits and pull requests

- `main` only takes pull requests that pass the checks. Work on a branch.
- Messages follow [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/):
  `type(scope): description`, at most 72 characters, no full stop. The types and scopes are a fixed list.
- `feat`, `fix`, `perf`, `refactor` and `revert` say why below the first line.
- Something people have to know when they update gets `!` before the colon and a footer `BREAKING CHANGE: what to do`.
- A screen that looks different on purpose gets a footer `New-look: what and why`.
- **The title and description of a pull request become the one commit on `main`,** and the release notes come from
  those. They follow the same rules.
- Every commit is signed. Never use `--no-verify`, `--no-gpg-sign` or a force-push.
- Files listed in [CODEOWNERS](.github/CODEOWNERS), such as workflows, packaging, login and the root helper, need the
  approval of an admin who didn't write the change. Never approve for somebody else.

## Don't

- Don't start pShell on the display somebody is using. Use `--picture`, a nested window (`--features nested`) or the
  test machine in `vm/`.
- Don't reopen what is settled in [docs/decisions](docs/decisions/). Bring new facts, or follow it.
- Don't publish details of a security hole, in an issue, a commit or a document. See [SECURITY.md](SECURITY.md).
- Don't claim what you haven't seen. Say what was tried and what wasn't.

## Done means

`tools/dev check` passes, the documents match the change, its box in [TODO.md](TODO.md) is ticked, and the pull
request says what wasn't tested.
