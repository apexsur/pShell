# 12. Hidden apps rest

2026-12-29, accepted

**Context.** Apps that nobody sees go on drawing and working, which costs battery and memory on weak devices.

**Decision.** Four steps: they are told that they are hidden, after some minutes they are frozen, the app in front gets
the processor first, and on the desktop windows without the focus draw less often. Calls, music, downloads, chats,
videos and what people choose are excepted.

**Consequences.** The battery lasts longer. Freezing is the risky part: what is forgotten among the exceptions stops
working while it is hidden, so there has to be a way to see and change them.
