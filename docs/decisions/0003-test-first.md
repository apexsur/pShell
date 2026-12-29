# 3. A failing test first, and CI replays it

2026-12-29, accepted

**Context.** Tests that are written afterwards often pass for the wrong reason, and nobody notices. That goes for AIs
above all.

**Decision.** A change in behaviour begins with a commit of type `test` that names the tests that fail, in a footer
`Failing-test:`. CI goes back there and runs them. What no test can show says so in a footer `No-test:`.

**Consequences.** A test is known to notice the mistake it is for. It costs a commit more, and a few minutes in CI.
Whether a test is worth anything still takes somebody to judge.
