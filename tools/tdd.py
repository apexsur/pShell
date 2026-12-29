# SPDX-License-Identifier: AGPL-3.0-or-later
"""Test first, checked: replays the commits whose tests were said to fail.

A commit of type test names them in footers, "Failing-test: launcher::tests::name". There each of them has to
compile and fail, and at the end of the branch each has to pass. A branch with a feat or fix commit needs at least
one, or a footer "No-test: reason" for what no test can show.

A mistake that depends on timing doesn't show every time. So a test that passes there is tried again, and failing once
is enough. In return it has to pass at the end as many times.
"""

import os
import re
import shutil
import subprocess
from pathlib import Path

import commits

RESULT = re.compile(r"^test (?P<name>\S+)(?: - should panic)? \.\.\. (?P<result>ok|FAILED|ignored)", re.MULTILINE)

TRIES = 10


def plan(history, title):
	"""What to replay, as (commit, tests), and what breaks the rules, for (commit, message) pairs, oldest first."""
	replay, wrong, kinds, excuses = [], [], set(), []
	for commit, message in history:
		c = commits.parse(message)
		if not c:
			continue
		kinds.add(c.type)
		excuses += c.footers("No-test")
		if tests := c.footers("Failing-test"):
			if c.type != "test":
				wrong.append(f"{commit[:9]}: Failing-test belongs in a commit of type test, before the change")
			replay.append((commit, tests))
	if title and (c := commits.parse(title)):
		kinds.add(c.type)
	for e in excuses:
		if len(e.split()) < 3:
			wrong.append(f"No-test: {e!r} doesn't say why no test can show it")
	need = [t for t in commits.TESTED if t in kinds]
	if need and not replay and not excuses:
		wrong.append(
			f"this is a {need[0]}, so commit a failing test first, with a footer such as\n"
			"  Failing-test: launcher::tests::the_name\n"
			"or say in a footer why no test can show it: No-test: needs a real modem"
		)
	return replay, wrong


def results(output):
	return {m["name"]: m["result"] for m in RESULT.finditer(output)}


def git(top, *args):
	return subprocess.run(["git", *args], cwd=top, check=True, capture_output=True, text=True).stdout


def history(top, base):
	"""The commits since the base, oldest first, without merges."""
	out = git(top, "log", "--reverse", "--no-merges", "--format=%H%x00%B%x01", f"{base}..HEAD")
	return [tuple(entry.strip("\n").split("\0", 1)) for entry in out.split("\x01") if entry.strip()]


def run_tests(tree, names, target, quiet=False):
	"""The result of each of these tests in a checkout, or None if it doesn't compile there."""
	env = {**os.environ, "CARGO_TARGET_DIR": str(target)}
	build = subprocess.run(
		["cargo", "test", "--locked", "--no-run"], check=False, cwd=tree, env=env, capture_output=quiet, text=True
	)
	if build.returncode:
		return None
	command = ["cargo", "test", "--locked", "--no-fail-fast", "--", "--exact", "--include-ignored", *names]
	if any(n.rsplit("::", 1)[-1].startswith("with_") for n in names):
		command = with_fakes(tree, command, env)
	return results(subprocess.run(command, check=False, cwd=tree, env=env, capture_output=True, text=True).stdout)


def with_fakes(tree, command, env):
	"""For tests against pretend system services: gives them a bus of their own."""
	env["FAKES"] = str(Path(tree, "tests", "fakes.py"))
	inner = 'DBUS_SYSTEM_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS exec "$@"'
	return ["dbus-run-session", "--", "sh", "-c", inner, "sh", *command, "--test-threads=1"]


def check(top, base, title, quiet=False):
	"""Replays the branch. Returns what is wrong, as sentences."""
	replay, wrong = plan(history(top, base), title)
	if not replay:
		return wrong
	target = Path(os.environ.get("CARGO_TARGET_DIR") or Path(top, "target")).absolute()
	tree = target / "tdd"
	last = git(top, "rev-parse", "HEAD").strip()
	every = sorted({t for _, tests in replay for t in tests})
	sometimes = set()

	def at(commit, names):
		if tree.exists():
			git(tree, "checkout", "-q", "--detach", "--force", commit)
		else:
			git(top, "worktree", "prune")
			target.mkdir(parents=True, exist_ok=True)
			git(top, "worktree", "add", "-q", "--detach", str(tree), commit)
		return run_tests(tree, names, target, quiet)

	try:
		for commit, tests in replay:
			got = at(commit, tests)
			for _ in range(TRIES - 1):
				if not (lucky := [t for t in tests if got and got.get(t) == "ok"]):
					break
				sometimes.update(lucky)
				got |= run_tests(tree, lucky, target, quiet) or {}
			for t in tests:
				if got is None:
					wrong.append(f"{commit[:9]} doesn't compile, so {t} can't fail there: add what it calls, empty")
				elif got.get(t) is None:
					wrong.append(f"{commit[:9]}: there is no test of that name: {t}")
				elif got[t] != "FAILED":
					wrong.append(f"{commit[:9]}: {t} already passes there, so it doesn't show the change")
		got = at(last, every)
		if got is None:
			return [*wrong, "the end of the branch doesn't compile"]
		for _ in range(TRIES - 1):
			if again := sorted(t for t in sometimes if got.get(t) == "ok"):
				got |= run_tests(tree, again, target, quiet) or {}
		wrong += [f"{t} still fails at the end of the branch" for t in every if got.get(t) == "FAILED"]
		wrong += [f"{t} isn't there at the end of the branch" for t in every if got.get(t) is None]
	finally:
		if tree.exists():
			subprocess.run(
				["git", "worktree", "remove", "--force", str(tree)], check=False, cwd=top, capture_output=True
			)
			shutil.rmtree(tree, ignore_errors=True)
	return wrong
