# 2. Conventional Commits, one for each pull request

2026-12-29, accepted

**Context.** Messages had many styles, so release notes were written by hand. Commits went to `main` directly.

**Decision.** [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/) with a fixed list of types
and scopes, checked by a hook and by CI. A pull request is squashed: its title and description become the one commit on
`main`. Merge commits and rebasing were considered. The first keeps commits on `main` that fail on purpose, and the
second can't be signed by GitHub.

**Consequences.** Each commit on `main` passes, says why it was made, and can be taken back alone. Release notes are
made from them. The single steps stay visible in the pull request. The description has to be written with care, because
it stays.
