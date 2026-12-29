---
name: open-a-pull-request
description: Use when work on pShell is finished or the user wants it submitted, when writing a commit message or the title or description of a pull request, or when a check on GitHub is red
---

# Open a pull request

Its title and description become the one commit on `main`, and release notes are made from them. Write them for somebody
who reads the history in two years.

## Steps

1. **Be on a branch:** `git switch -c what-it-does`. Nobody can push to `main`.
2. **Check everything:** `tools/dev check`. It has to pass, all of it.
3. **Read your own change:** `git diff origin/main...`. Nothing left over, no names or paths of the person's computer.
4. **Documents:** does the change make one wrong? Tick its box in `TODO.md`.
5. **Push, and open it as a draft:** `gh pr create --draft --title "..." --body-file FILE`.
6. **Watch the checks:** `gh pr checks`. [docs/ci.md](../../../docs/ci.md) says what each one is for, and how to run it
   here.
7. **Tell the user** that it is there, what it does, and what nobody has tried. They mark it as ready and merge it.

## Title and description

```
feat(shade): hold a tile to open its settings

People looked for the Wi-Fi networks in the tile and didn't find them.

Tried on a PinePhone, and with a mouse. Not tried on a tablet.
```

- `type(scope): description`, 72 characters at most, no full stop. `tools/dev commits --list` has the types and scopes.
- Why first, then what is worth knowing. What wasn't tested goes in, always.
- Footers in the last paragraph: `BREAKING CHANGE:`, `New-look:`, `No-test:`, `Closes #12`.
- No headings, no list of files, no line that says which tool made it.

## If a check is red

Read what it says: `gh run view --log-failed`. Run the same here, find the reason and correct it. Never run it again in
the hope that it passes, loosen a check, or use `--no-verify`. If GitHub itself had a hiccup, say so and then run it again.

A change to files in [CODEOWNERS](../../../.github/CODEOWNERS) waits for the other admin. Tell the user which files those
are. Don't look for a way around it.
