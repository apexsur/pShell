# 4. A merge queue that runs everything

2026-12-29, accepted

**Context.** Tests take minutes, all packages far longer. Two pull requests that pass alone can break `main` together.

**Decision.** Pull requests get the quick checks. A merge queue then tests each one on what `main` is going to be, with
all packages, and merges it. Running everything on every pull request, or only tests, was considered.

**Consequences.** `main` always builds on every system. Nobody has to bring a branch up to date. A merge takes about 20
minutes, during which nobody has to wait for it.
