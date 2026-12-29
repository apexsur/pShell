# Contributing

Thank you for helping. [TODO.md](TODO.md) lists what is planned and what is free to take, and the
[Fluxer community](https://fluxer.gg/WEYbeUX0) is there for questions. By taking part you agree to the
[code of conduct](CODE_OF_CONDUCT.md).

## Set up

You need Linux or a Mac, [Rust through rustup](https://rustup.rs), Python 3.10 or newer, and Git.

```sh
git clone https://github.com/apexsur/pShell && cd pShell
tools/dev setup
tools/dev test
```

`setup` switches on the Git hooks and says which other programs are missing, and where to get them. What needs a
missing one is skipped on your computer, but not in CI. The hooks format and lint what you commit, check the message,
and run all tests before a push.

`git blame` skips the commit that changed all indentation, once `setup` has run.

### Sign your commits

`main` only takes signed commits. With an SSH key:

1. Add your public key on GitHub under **Settings > SSH and GPG keys > New SSH key**, with **Signing Key** as its type.
   A key that is there for logging in doesn't count: add it once more.
2. Tell Git to use it:

   ```sh
   git config --global gpg.format ssh
   git config --global user.signingkey ~/.ssh/id_ed25519.pub
   git config --global commit.gpgsign true
   ```

`git log --format='%h %G? %s' -5` shows `N` beside a commit that isn't signed. For commits you made earlier on your
branch, `git rebase --exec 'git commit --amend --no-edit -S' origin/main` signs them, as long as nobody else uses the
branch.

## Make a change

1. **Look whether it is wanted.** A fix needs no question. For something new that isn't in [TODO.md](TODO.md), open an
   issue first, so that you don't write it in vain.
2. **Branch** from `main`.
3. **Write a test that fails,** and commit it. Then make it pass. [docs/testing.md](docs/testing.md) has an example.
4. **Look at it:** `tools/dev look` compares the main screens before and after your change.
5. **Run `tools/dev check`.**

[AGENTS.md](AGENTS.md) has all the rules. They are the same for people and AIs. Contributions made with AI are welcome,
and you needn't say so: you answer for what you hand in, however it was made.

## Commit messages

They follow [Conventional Commits 1.0.0](https://www.conventionalcommits.org/en/v1.0.0/):

```
fix(lock): count a wrong PIN once

It was counted twice when typed on a real keyboard, so the wait came after
three tries instead of five.
```

`tools/dev commits --list` lists the types and scopes.

## Open a pull request

- The title and description become the commit on `main`, and the release notes are made from it. So the title is a
  commit message, and the description says why.
- CI runs the quick checks. If a screen looks different, open `look.html`
  from **Screens before and after** to see both.
- Changes to workflows, packaging, login and the lock screen, or the helper that runs as root wait for an admin.
  Everything else needs no approval.
- Choose **Merge when ready**. The merge queue then builds all packages on what `main` is going to be, and merges by
  itself. You needn't update your branch when `main` moves on, unless GitHub shows a conflict.

## Translate

`data/languages/` has a file for each language, with the English text, a tab and the translation on each line.
`tools/texts.py de` lists what German still lacks, and `tools/texts.py --check` finds mistakes.

## Report something

- **A bug or an idea:** open an [issue](https://github.com/apexsur/pShell/issues/new/choose).
- **A security hole:** never in an issue. [SECURITY.md](SECURITY.md) says how.
- **Something you can't use because of a disability:** see [ACCESSIBILITY.md](ACCESSIBILITY.md). We treat it as a bug.
