---
name: prepare-a-release
description: Use when a new version of pShell should come out, when asked for release notes or a changelog, or when a release failed halfway
---

# Prepare a release

CI builds releases and an admin approves them. You prepare, and the person starts it. Never make a tag or a release
yourself.

## Steps

1. **Is `main` fine?** `gh run list --branch main --limit 5`, and no open issue "The nightly checks fail".
2. **What is new:** `tools/dev notes` writes the notes from the commits since the last version. Read them as somebody who
   uses pShell would. A line that says nothing to them came from a bad title: tell the user.
3. **Breaking changes** stand at the top, with what people have to do. Is it true, and enough?
4. **The number:** year, month and count, such as 26.12.9. `packaging/bump.sh 27.1.0` changes it everywhere.
5. **Open a pull request** for that: `build(release): 27.1.0`, skill `open-a-pull-request`.
6. **After the merge, the person starts it:** **Actions > Release > Run workflow**. It builds everything from nothing and
   then waits until an admin approves it.
7. **Afterwards:** `gh release view`, every package is there, and one of them installs.

## If it fails

Nothing is published before the approval, so it can be started again. If the reason is in the code, it needs a pull request
first. A version that is out stays as it is: a mistake in it gets a new version.
