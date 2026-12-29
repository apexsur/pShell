# 9. A parent process restarts the shell

2026-12-29, accepted

**Context.** If pShell crashes, the login screen comes and all apps are gone. Only the log of greetd says why.

**Decision.** A small parent process starts pShell again in the same session. If there is a PIN or a password, it starts
locked. After several crashes in a row it starts in a safe mode. A record of each crash stays on the device. Keeping
only records was considered.

**Consequences.** Services and the session survive. Apps still close, because their connection was to the program that
is gone. The parent has to be so small that it doesn't crash itself.
