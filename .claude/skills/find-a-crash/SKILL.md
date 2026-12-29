---
name: find-a-crash
description: Use when pShell crashes, freezes, uses all of the processor, shows a black screen, or lands on the login screen; or when Miri or a sanitizer reports something
---

# Find a crash

Find out why before you change anything. A guess that makes it go away has hidden it.

## What happened?

| Where | What |
| --- | --- |
| Started by greetd, with systemd | `journalctl -b -u greetd` |
| Without systemd | As the user greetd runs as: `pshell --greeter --state /tmp/g`, and read what it says |
| The test machine | `vm/ssh`, then the same. `vm/sync` puts your build there |
| A picture is enough | `cargo run -- --app-picture settings target/x.png --hand "..."`, as in the skill `look-at-the-shell` |

Ask the person for the device, the version (**Settings > About**), and what they did last. Logs can hold names of networks,
contacts and files: don't put them into an issue unread.

## Make it happen again

Put the way there into a test, smaller each time, until it fails at will. Then go on with the skill `test-first`: that test
is the red commit.

| It | Try |
| --- | --- |
| panics | `RUST_BACKTRACE=1` |
| dies with SIGSEGV or SIGBUS, or only sometimes | `tools/dev sanitize address NAME`, `tools/dev miri NAME` |
| depends on timing | `tools/dev sanitize thread NAME` |
| shows rubbish | `tools/dev sanitize memory NAME` |
| grows | `tools/dev sanitize leak NAME` |
| only happens on one graphics chip | `PSHELL_GPU=0` draws on the processor. If that helps, it is in `src/screen/gpu` |
| freezes | Something waits in the main loop. `sudo gdb -p PID -ex "thread apply all bt" -batch` shows where |
| is slow | `--demo` moves by itself and measures the frames. With `PSHELL_PROF=1` it says what each part of one costs |

`NAME` is part of a test's name.

## A black screen

Usually the display wasn't given: another program has it, or the account isn't in the groups `video` and `input`. The
log says which. [docs/install.md](../../../docs/install.md) has a table of these.

## Before you say it is fixed

The test failed before and passes now, and you can say in one sentence why it crashed. If it was somebody else's device,
say that it still has to be tried there. A hole in security goes the way of [SECURITY.md](../../../SECURITY.md), not into
an issue.
