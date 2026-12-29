# SPDX-License-Identifier: AGPL-3.0-or-later
"""Running other programs, several at a time, and saying how that went."""

import os
import shutil
import subprocess
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
CI = bool(os.environ.get("CI"))
# Where to get what isn't part of Rust or the system.
GET = {
	"ruff": "https://docs.astral.sh/ruff/installation/",
	"shfmt": "https://github.com/mvdan/sh/releases",
	"prettier": "npm install --global prettier",
	"shellcheck": "https://www.shellcheck.net",
	"actionlint": "https://github.com/rhysd/actionlint/releases",
	"cargo-deny": "cargo install --locked cargo-deny",
	"dbus-run-session": "the package dbus of your system",
	"valgrind": "the package valgrind of your system",
	"gh": "https://cli.github.com",
}


class Failed(Exception):
	pass


class Skipped(Exception):
	pass


def say(*words):
	print(*words, file=sys.stderr, flush=True)


def need(program):
	if not shutil.which(program):
		raise Failed(f"{program} is missing: {GET[program]}") if CI else Skipped(f"no {program}: {GET[program]}")


def run(*command, env=None):
	"""Runs a program quietly. If it fails, what it said is in the exception."""
	if command[0] in GET:
		need(command[0])
	more = {**os.environ, **(env or {})}
	if command[0] != "git":
		# Git tells its hooks which repository they are for. Others use it for their own.
		more = {k: v for k, v in more.items() if k not in ("GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_PREFIX")}
	done = subprocess.run(
		command, check=False, cwd=ROOT, env=more, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True
	)
	if done.returncode:
		raise Failed(done.stdout.strip() or f"{command[0]} ended with {done.returncode}")
	return done.stdout


def steps(*all_steps):
	"""Does all of these at the same time: (name, function) pairs. Fails at the end if one did."""
	bad = []

	def one(step):
		name, work = step
		start = time.monotonic()
		try:
			work()
			how, more = "ok  ", ""
		except Skipped as why:
			how, more = "skip", f": {why}"
		except Failed as why:
			how, more = "FAIL", f"\n{why}\n"
			bad.append(name)
		say(f"{how} {name}, {time.monotonic() - start:.1f} s{more}")

	with ThreadPoolExecutor(len(all_steps)) as pool:
		list(pool.map(one, all_steps))
	if bad:
		raise Failed(f"failed: {', '.join(sorted(bad))}")
