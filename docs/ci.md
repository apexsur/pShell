# What GitHub checks

Every pull request shows a list of checks. This page says what each one is for, and how to run it yourself. All of them
call `tools/dev` or `packaging/in.sh`, so what passes on your computer passes there.

A pull request can be merged when **All checks** and **Commit messages** are green. The first waits for all the others.

## For every pull request

| Check | What it is for | Yourself |
| --- | --- | --- |
| Commit messages | They follow Conventional Commits, and so do title and description, which end up on `main` | `tools/dev commits` |
| What this change needs | Decides which of the others run. A change of documents needs hardly any | `tools/dev plan` |
| Formatting and linters | Everything is formatted, and no linter warns | `tools/dev fmt`, `tools/dev lint` |
| Tests of the interface | What people see and touch: home, app list, lock screen, keyboard, desktop | `tools/dev test --interface` |
| Tests of apps, services, screen and tools | Everything behind it, also with pretend system services | `tools/dev test --rest` |
| Test first, replayed | If a commit says `Failing-test: ...`, that test really fails there, and passes at the end | `tools/dev tdd` |
| Screens before and after | Draws the main screens with and without the change, and compares looks, size and work. `look.html`, below the checks, shows them side by side | `tools/dev look` |
| Dependencies | If they changed: known holes, licences and where they come from | `tools/dev deps` |
| Sanitizers | [Below](#sanitizers) | |
| All checks | Nothing of its own: it is green if none of the others is red | `tools/dev check` runs most of them |

The tests are in two jobs only because two finish sooner than one.

## Sanitizers

A test can pass although the code did something forbidden: read memory that was already given back, say. On another day
it crashes. These run the same tests in ways that notice. Those of the interface take too long for that, and have
hardly any `unsafe` code, so they only run every night.

| Check | What it finds | Yourself |
| --- | --- | --- |
| Miri, 64-bit | Anything the rules of Rust forbid, even if it happens to work. Runs the tests in an interpreter | `tools/dev miri` |
| Miri, 32-bit ARM | The same as on an old phone, where numbers and addresses are smaller | `tools/dev miri --target armv7-unknown-linux-gnueabihf` |
| Address sanitizer | Memory used after it was freed, or beyond its end | `tools/dev sanitize address` |
| ARM address sanitizer | The same, on the processor that phones have | `tools/dev sanitize hwaddress`, on 64-bit ARM |
| Leak sanitizer | Memory that is never freed | `tools/dev sanitize leak` |
| Memory sanitizer | Memory read before anything was written to it | `tools/dev sanitize memory` |
| Thread sanitizer | Two threads at the same memory without a lock, and locks that can wait for each other | `tools/dev sanitize thread` |

They need the Rust in `tools/nightly/rust-toolchain.toml`: `(cd tools/nightly && rustup toolchain install)`.

## Before a merge

**Merge when ready** puts a pull request into a queue. There everything runs once more, on what `main` is going to be,
and every package is built and tried on its own system: **Packages**. What fails there never reaches `main`. A pull
request that changes packaging or dependencies builds them earlier.

| Check | Yourself, with Docker |
| --- | --- |
| Debian and Fedora | `packaging/in.sh program packaging/build.sh amd64`, then as in `packages.yml` |
| Arch Linux | `packaging/in.sh arch packaging/build-arch.sh` |
| Alpine | `packaging/in.sh alpine packaging/build-apk.sh` |
| Nix | `nix build` |

## Every night

`nightly.yml` runs all of that on `main`, and what takes too long for every change. If something fails, there is an issue
about it in the morning.

| Check | What it is for |
| --- | --- |
| Interface under each sanitizer | `tools/dev sanitize address --interface "1 of 3"`, and so on |
| Packages as in a release | Fully optimised, and built from nothing |
| Packages on the newest systems | Shows early what a new version of a system or of Rust breaks |

## The files

| In `.github/workflows` | Runs |
| --- | --- |
| `check.yml` | For every pull request, in the queue |
| `commits.yml` | For every pull request, also when only its title or description is edited |
| `sanitizers.yml`, `packages.yml` | Called by the others, or by hand under **Actions** |
| `nightly.yml` | Every night |
| `release.yml` | By hand, for a new version. An admin has to approve it |
