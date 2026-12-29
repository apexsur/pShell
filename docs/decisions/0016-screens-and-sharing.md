# 16. Several screens, and sharing them

2026-12-29, accepted

**Context.** pShell shows one screen at a time, and apps can't record it.

**Decision.** A second monitor can show the same, be a desktop beside a phone that stays a phone, or extend the desktop.
For screenshots and sharing there is a portal of our own, which asks in pShell's look and shows a sign while it lasts,
and the protocols that tools use. The portal of wlroots was considered, but its chooser isn't made for touch.

**Consequences.** The extended desktop is the largest item of all, because windows, scale and frames then belong to a
screen each. The other two come first and prepare it.
