# 10. Screen, touch and keys through logind

2026-12-29, accepted

**Context.** pShell opens devices itself, so your account must be in the groups `video` and `input`. Then every program
you start can read every key.

**Decision.** pShell asks logind or elogind for them, over D-Bus, which it speaks already. Where there is neither, it
goes on as now. libseat was considered: it also knows seatd, but it is a C library, and the static build for old devices
can't load any.

**Consequences.** The groups aren't needed on most systems, and changing to another session works. There are two ways to
test.
