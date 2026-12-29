# 5. One command, and the same versions everywhere

2026-12-29, accepted

**Context.** CI had its commands in its own files, so nobody could run them, and new versions of tools broke it
overnight.

**Decision.** `tools/dev` has every check. CI, the Git hooks and AIs call it. The compiler, the linters, the actions and
the systems packages are built on have fixed versions, and Dependabot proposes newer ones each week, once they are a
week old.

**Consequences.** What passes on your computer passes in CI. Nothing changes by itself, except in the nightly run, which
also tries the newest version of every system and opens an issue if something breaks.
