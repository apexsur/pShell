# 6. Miri and every sanitizer that fits

2026-12-29, accepted

**Context.** About 150 lines are `unsafe`, because a shell talks to the kernel and the graphics chip. A test can pass
although such a line did something forbidden.

**Decision.** The tests run again under Miri, on 64 and on 32 bits, and under the sanitizers for addresses, leaks,
uninitialised memory and threads, each in a job of its own. They need a nightly Rust, which has a fixed version. pShell
itself is built with the stable one. Of the others that Rust has, some are for kernels, and some protect a program but
don't look for mistakes.

**Consequences.** Mistakes show before they crash somewhere. Tests that Miri can't run, such as those that ask the
kernel for something unusual, say so in the code. The tests of the interface are too slow for this, and only run that
way at night.
