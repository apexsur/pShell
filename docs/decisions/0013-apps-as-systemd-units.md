# 13. One systemd unit for each app, where there is systemd

2026-12-29, accepted

**Context.** pShell starts apps as its own children, on a message bus of its own. One that runs out of memory can take
others along.

**Decision.** Where systemd runs, each app gets a unit of its own, and pShell uses the message bus of the login.
Elsewhere, such as on Alpine, it starts apps itself, as now. Logging out asks apps to close, waits 5 seconds and ends
what is left.

**Consequences.** Memory and processor time can be seen and limited for each app. Both ways need tests, and nothing may
only work with systemd.
