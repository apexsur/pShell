@AGENTS.md

## Claude Code

`.claude/settings.json` formats every file after an edit, and refuses force-pushes, changes to GitHub's rules, and
approvals. If something is refused, tell the user: don't look for another way.

The project's skills are in `.claude/skills/`. Use them when they fit:

- `test-first`: add, change or fix any behaviour
- `look-at-the-shell`: see a screen, or check that a change looks right
- `add-protocol`: offer a Wayland protocol, or a newer version of one
- `add-app-or-setting`: add a built-in app or a setting
- `find-a-crash`: a crash, a freeze or a screen that stays black
- `open-a-pull-request`: finished work, or work the user wants submitted
- `prepare-a-release`: bring out a new version

Features in TODO.md that still have to be discussed get no code before the user has approved a design.
