#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
"""The English texts of the shell, as they are in the source, for whoever translates them:

tools/texts.py            all of them
tools/texts.py de         those that data/languages/de.txt doesn't have yet
tools/texts.py --check    whether each language's file is in order"""

import re
import sys
from pathlib import Path

HERE = Path(__file__).parent.parent
PLACES = ["launcher", "native", "services", "users"]
# Names, which are the same everywhere, and what only a log shows.
NAMES = re.compile(
	r"[A-Z0-9_ ]+$|[A-Z][a-z]+[A-Z]\w*$|.*(\\x|\\0|::|=\"|</|\.(so|rs|desktop|service)\b)|(Mozilla|HTTP|Content-|Name\[|Exec|Option)"
)


def texts():
	out = {}
	files = [f for p in PLACES for f in sorted((HERE / "src" / p).rglob("*.rs"))] + [HERE / "src/apps.rs"]
	for f in files:
		if not f.exists() or f.name == "tests.rs":
			continue
		s = f.read_text().split("#[cfg(test)]\nmod tests")[0]
		s = re.sub(r"^\s*//.*$", "", s, flags=re.MULTILINE)
		# A quotation mark by itself begins no text.
		s = s.replace("'\"'", "")
		s = re.sub(
			r"(eprintln|println|panic|expect|assert\w*|debug)!?\s*\((?:[^()\"]|\"(?:[^\"\\]|\\.)*\"|\([^()]*\))*\)",
			"",
			s,
		)
		for t in re.findall(r'"((?:[^"\\]|\\.)*)"', s, re.DOTALL):
			t = re.sub(r"\\\n\s*", "", t).replace('\\"', '"').replace("\\n", "\n")
			t = re.sub(r"\{[^{}]*\}", "{}", t)
			# One that begins small is a text if it has several words, but not the words that a search in Settings finds.
			small = re.match(r"[a-z0-9]", t) and " " in t and "/" not in t and "=" not in t and f.name != "settings.rs"
			large = re.match(r"[A-Z{(]", t) and re.search(r"[A-Z{(].*[a-z]{2}", t)
			if not (small or large) or "\n" in t or NAMES.match(t):
				continue
			if not re.search(r"[A-Za-z]{2}", t.replace("{}", "")):
				continue
			out.setdefault(t, str(f.relative_to(HERE / "src")))
	return out


def load(f):
	lines = [l.split("\t") for l in f.read_text().splitlines() if l and not l.startswith("#")]
	return lines


if __name__ == "__main__":
	what = sys.argv[1] if len(sys.argv) > 1 else ""
	all = texts()
	if what == "--check":
		bad = 0
		for f in sorted((HERE / "data/languages").glob("*.txt")):
			seen = set()
			for l in load(f):
				why = (
					"needs one tab"
					if len(l) != 2
					else "twice"
					if l[0] in seen
					else "other gaps"
					if l[0][0] != "@"
					and len(re.findall(r"\{~?\}", l[1])) != l[0].count("{}")
					and not re.search(r"\{~?\d\}", l[1])
					else ""
				)
				seen.add(l[0])
				if why:
					bad += 1
					print(f"{f.name}: {why}: {l[0]}")
			print(f"{f.name}: {len(seen)} of {len(all)}")
		sys.exit(bad > 0)
	have = {l[0] for l in load(HERE / f"data/languages/{what}.txt")} if what else set()
	last = ""
	for t, f in all.items():
		if t not in have:
			if f != last:
				print("#", f)
				last = f
			print(t)
