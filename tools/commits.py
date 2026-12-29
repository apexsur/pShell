# SPDX-License-Identifier: AGPL-3.0-or-later
"""Commit messages: Conventional Commits 1.0.0 with pShell's own types, scopes and footers.

https://www.conventionalcommits.org/en/v1.0.0/
"""

import re
from dataclasses import dataclass, field

# What each type is for. The standard only defines feat and fix.
TYPES = {
	"feat": "something people can newly do",
	"fix": "something that was wrong and now works",
	"perf": "the same, but faster, smaller or with less power",
	"refactor": "other code that does the same",
	"test": "only tests",
	"docs": "only documents and comments",
	"style": "only layout of the code",
	"build": "Cargo, packaging and dependencies",
	"ci": "GitHub's workflows, rules and settings",
	"chore": "anything else that people who use pShell don't notice",
	"revert": "takes an earlier commit back",
}
# These have to say why, below the first line.
EXPLAINED = ("feat", "fix", "perf", "refactor", "revert")
# These need a test that failed first: see tdd.py.
TESTED = ("feat", "fix")
SCOPES = {
	"launcher": "home screen, app list, folders, widgets, recent apps",
	"shade": "quick settings and notifications",
	"keyboard": "the touch keyboard and typing",
	"desktop": "desktop mode: windows, dock, start menu",
	"lock": "lock screen, PIN, password, fingerprints, accounts, login screen",
	"apps": "the built-in apps, also Settings",
	"icons": "icons, wallpapers and logos",
	"theme": "colours, fonts and the themes for GTK and Qt",
	"wayland": "the Wayland server and its protocols",
	"screen": "display, graphics chip, rotation, planes, nested window",
	"input": "touch, mouse, hardware keys, gestures",
	"services": "D-Bus services, network, sound, media, calls, sensors",
	"usb": "pshell-usb, the helper that runs as root",
	"text": "wording and translations",
	"packaging": "the packages and what they install",
	"vm": "the test machine",
	"tools": "tools/, hooks and Claude's skills and settings",
	"deps": "versions of dependencies",
	"release": "a new version",
}
TITLE = 72

HEADER = re.compile(r"(?P<type>[a-z]+)(?:\((?P<scope>[a-z0-9-]+)\))?(?P<breaking>!)?: (?P<text>\S.*)")
FOOTER = re.compile(r"(?P<token>BREAKING CHANGE|[A-Za-z][A-Za-z0-9-]*)(?:: | (?=#))(?P<value>\S.*)")
BREAKING = re.compile(r"breaking[ -]changes?\s*:", re.IGNORECASE)


@dataclass
class Commit:
	type: str = ""
	scope: str = ""
	breaking: bool = False
	text: str = ""
	body: str = ""
	trailers: list = field(default_factory=list)

	def footers(self, token):
		return [v for t, v in self.trailers if t.lower() == token.lower()]


def parse(message):
	"""The parts of a message, or None if its first line isn't a conventional one."""
	first, _, rest = message.strip().partition("\n")
	m = HEADER.fullmatch(first)
	if not m:
		return None
	c = Commit(m["type"], m["scope"] or "", bool(m["breaking"]), m["text"])
	paragraphs = [p for p in re.split(r"\n\s*\n", rest.strip()) if p.strip()]
	# The footers are the last paragraphs that start with one. Lines without a token belong to the one before.
	while paragraphs and FOOTER.match(paragraphs[-1]):
		found = []
		for line in paragraphs.pop().split("\n"):
			if f := FOOTER.fullmatch(line):
				found.append([f["token"], f["value"].strip()])
			else:
				found[-1][1] += " " + line.strip()
		c.trailers[:0] = [tuple(f) for f in found]
	c.body = "\n\n".join(paragraphs)
	# On main the message is the pull request's description, where more text can follow.
	c.trailers += re.findall(r"^(BREAKING[ -]CHANGE): (\S.*)$", c.body, re.MULTILINE)
	c.breaking |= bool(c.footers("BREAKING CHANGE") or c.footers("BREAKING-CHANGE"))
	return c


def is_merge(message):
	return message.startswith("Merge ")


def problems(message, robot=False):
	"""What is wrong with a message, as sentences. A robot, such as Dependabot, may write long lines."""
	first, _, rest = message.rstrip("\n").partition("\n")
	if is_merge(message):
		return []  # GitHub's "Update branch" makes these, and squashing drops them
	if re.match(r"(fixup|squash|amend)! ", first):
		return ["squash this into the commit it belongs to: git rebase --autosquash origin/main"]
	c = parse(message)
	if not c:
		return [f"the first line must look like type(scope): description, with a type of {', '.join(TYPES)}"]
	found = []
	if c.type not in TYPES:
		found.append(f"unknown type {c.type!r}: use one of {', '.join(TYPES)}")
	if c.scope and c.scope not in SCOPES:
		found.append(f"unknown scope {c.scope!r}: use one of {', '.join(SCOPES)}, or none")
	if c.text.endswith("."):
		found.append("leave out the full stop at the end of the first line")
	if len(first) > TITLE and not robot:
		found.append(f"the first line has {len(first)} characters, and {TITLE} is the most")
	if rest and not rest.startswith("\n"):
		found.append("leave a blank line after the first line")
	elif c.type in EXPLAINED and not c.body and not robot:
		found.append(f"say why, below the first line: a {c.type} commit needs a body")
	for line in rest.split("\n"):
		if BREAKING.match(line) and not re.match(r"BREAKING[ -]CHANGE: \S", line):
			found.append("write it as BREAKING CHANGE: what people have to know")
	return found


def notes(commits):
	"""Release notes from (hash, message) pairs, grouped by type. What only developers notice is left out."""
	groups = {"Changes to know about": [], "New": [], "Fixed": [], "Faster": [], "Other": []}
	for _, message in commits:
		first = message.split("\n", 1)[0]
		c = parse(message)
		if not c:
			groups["Other"].append(f"- {first}")
			continue
		number = m[0] if (m := re.search(r" \(#\d+\)$", c.text)) else ""
		where = f"**{c.scope}:** " if c.scope else ""
		if c.breaking:
			what = (c.footers("BREAKING CHANGE") + c.footers("BREAKING-CHANGE") + [c.text.removesuffix(number)])[0]
			groups["Changes to know about"].append(f"- {where}{what}{number}")
		name = {"feat": "New", "fix": "Fixed", "perf": "Faster"}.get(c.type)
		if name:
			groups[name].append(f"- {where}{c.text}")
	return "\n".join(
		f"## {name}\n\n" + "\n".join(dict.fromkeys(lines)) + "\n" for name, lines in groups.items() if lines
	)
