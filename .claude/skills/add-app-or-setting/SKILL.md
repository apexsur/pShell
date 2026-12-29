---
name: add-app-or-setting
description: Use when adding, renaming or removing one of pShell's built-in apps, or adding or changing a setting, a default or a page in Settings
---

# Add a built-in app or a setting

These touch many files, and forgetting one shows only later. Go through the whole list. The behaviour itself begins with
a failing test: skill `test-first`.

## An app

Copy a small one, such as `src/native/tasks.rs`.

- [ ] `src/native/NAME.rs`: the app. What can be slow goes into `cx.work(...)`
- [ ] `src/native/mod.rs`: `pub mod`, and its line in `make()`
- [ ] `src/apps/mod.rs`: the list of built-in apps: id, name, sign, colour, order
- [ ] `src/draw/art.rs`, `src/draw/icons.rs`, `src/draw/family.rs`: its icon, in every form
- [ ] `src/launcher/pane.rs`: the size of its window in desktop mode
- [ ] `src/config.rs`: only if it is on the home screen or in the dock from the start
- [ ] Tests: what it does, and that it opens without what it needs (`apps_open_without_what_they_need`)
- [ ] `tools/look.py`: `APPS`, and `packaging/smoke.sh`
- [ ] `docs/guide.md`, and the list in `README.md`

## A setting

- [ ] `src/config.rs`: `defaults()`. The default is what suits a slow phone. What protects somebody belongs in the list of
  guarded settings there too, as `lockOnStart` does
- [ ] `src/native/prefs.rs`: where people find it. Is it needed at all? The best setting is a good default
- [ ] The place that reads it: at once, without a restart
- [ ] Tests: the default, and the change
- [ ] `docs/guide.md`, under "Settings worth knowing"

## Both

- [ ] Texts in English in the code, then translated: `tools/texts.py de` lists what is missing in German, and `es`, `fr`,
  `pt` likewise. `tools/texts.py --check` is part of `tools/dev lint`
- [ ] [ACCESSIBILITY.md](../../../ACCESSIBILITY.md)
- [ ] How it looks: skill `look-at-the-shell`
