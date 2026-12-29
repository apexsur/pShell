# 11. Focus needs a token nobody can guess

2026-12-29, accepted

**Context.** The tokens for bringing a window forward are serial numbers. New windows always take the keys, and links do
nothing in the phone view if their app is open already.

**Decision.** A token is random, comes from something the person did, and works once. In the phone view it brings the
app forward. On the desktop nothing takes the keys from a window somebody types in: the dock marks it. Apps get a token
when they are started, and their window opens where that was.

**Consequences.** No password ends up in a window that has just popped up. Apps that don't use tokens are only marked.
