---
name: test-first
description: Use when adding, changing or fixing any behaviour of pShell, before writing the code; when tools/dev tdd or the check "Test first, replayed" fails; or when tempted to write the test afterwards
---

# Test first

A test that never failed proves nothing. So a change of behaviour is two commits, and CI goes back to the first one to see
the test fail there. [docs/testing.md](../../../docs/testing.md) says where which test goes and which helpers there are.

## Steps

1. **Find a test close to yours** and copy its form: `grep -n "fn .*pin" src/tests/launcher.rs`.
2. **Write the test,** and just enough code for it to compile. One behaviour, named after what a person sees:
   `holding_the_clock_opens_the_alarms`.
3. **See it fail for the right reason:** `tools/dev test holding_the_clock`. It has to fail in your `assert`, with the old
   behaviour in the message. A crash or `unwrap` on `None` doesn't count.
4. **Commit it** as `test(scope): ...` with a footer for each test that fails, with its module:

   ```
   test(launcher): holding the clock opens the alarms

   Failing-test: launcher::tests::holding_the_clock_opens_the_alarms
   ```

5. **Write the least that makes it pass.** Leave the test alone. Then run `tools/dev test`, all of it.
6. **Commit** as `feat` or `fix`, and say why below the first line.
7. **Replay it as CI does:** `tools/dev tdd`.

## When it doesn't fit

| Case | Do |
| --- | --- |
| Moving code, documents, packaging, tools | No failing test needed: `refactor`, `docs`, `build`, `chore` |
| Only real hardware shows it | Footer `No-test: needs a real modem`, and say in the pull request what you tried |
| A Wayland protocol | The client in `src/tests/client.rs` plays the app: [docs/testing.md](../../../docs/testing.md#the-wayland-server) |
| The code is written already | Take it out (`git diff > /tmp/x.patch`, `git checkout -- src`), commit the test, put it back |
| The test turns out to be wrong | Correct it in a commit of its own that says so. Don't bend it to fit the code |

## Never

- Skip, ignore or loosen a test to get something through. If one fails that isn't yours, find out why and tell the user.
- Name a test in `Failing-test` that you haven't seen fail.
