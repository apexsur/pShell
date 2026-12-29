# SPDX-License-Identifier: AGPL-3.0-or-later
"""What CI has to do for a change, and how it splits the tests between machines."""

import re

import commits

DOCUMENT = re.compile(r".*\.md|docs/.*")
CODE = re.compile(
	r"(src|data|tests|tools)/.*|Cargo\..*|rust-toolchain\.toml|\.github/(workflows/check\.yml|actions/.*)"
)
PACKAGES = re.compile(
	r"(packaging|session)/.*|flake\..*|Cargo\..*|rust-toolchain\.toml|\.github/workflows/packages\.yml"
)
DEPS = re.compile(r"Cargo\..*|deny\.toml")


def needs(event, changed, history):
	"""Which groups of jobs run, for the files that changed and the (commit, message) pairs of the branch.

	A pull request gets what is quick, and the packages if it is about them. The merge queue does the rest. Any other
	event looks at main as a whole."""

	def any_of(kind):
		return any(kind.fullmatch(name) and not DOCUMENT.fullmatch(name) for name in changed)

	if event not in ("pull_request", "merge_group"):
		return {"code": True, "deps": True, "packages": True, "memory": True, "replay": False}
	code, queue = any_of(CODE), event == "merge_group"
	red = any(c.footers("Failing-test") for _, m in history if (c := commits.parse(m)))
	return {
		"code": code,
		"deps": any_of(DEPS),
		"packages": any_of(PACKAGES) or (queue and code),
		"memory": queue and code,
		"replay": red and not queue,
	}


def part(listing, which):
	"""The names of one part of the tests, such as "2/3", from what --list prints."""
	m = re.fullmatch(r"(\d+)/(\d+)", which)
	if not m or not 1 <= int(m[1]) <= int(m[2]):
		raise ValueError(f"{which!r} isn't a part such as 2/3")
	return re.findall(r"^(\S+): test$", listing, re.MULTILINE)[int(m[1]) - 1 :: int(m[2])]
