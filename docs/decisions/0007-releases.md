# 7. Built by CI, approved by an admin

2026-12-29, accepted

**Context.** Releases were built by CI, but whoever could write to the repository could publish one.

**Decision.** Somebody starts a release under **Actions**. CI builds everything from nothing, an admin approves it, and
only then it is published, with a signed proof of where each file comes from. Every commit is signed, and nobody can
move or delete the tag of a version.

**Consequences.** Who has taken over one account can't publish a release alone. A release takes an admin who has time.
