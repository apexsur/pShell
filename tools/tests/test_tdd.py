# SPDX-License-Identifier: AGPL-3.0-or-later
"""Run by tools/dev test. The replay itself is tried on a tiny crate with a history of its own."""

import os
import subprocess
import tempfile
import unittest
from pathlib import Path

import tdd

WHY = "\n\nBecause."


class Rules(unittest.TestCase):
	def wrong(self, messages, part, title=None):
		found = tdd.plan([(f"c{i}", m) for i, m in enumerate(messages)], title)[1]
		self.assertTrue(any(part in p for p in found), f"{part!r} not in {found}")

	def test_what_needs_a_failing_test(self):
		self.wrong(["feat: a" + WHY], "Failing-test")
		self.wrong(["fix: a" + WHY], "Failing-test")
		# The title becomes the commit on main, so it counts as well.
		self.wrong(["chore: a"], "Failing-test", title="fix: a")
		for m in ["docs: a", "refactor: a" + WHY, "ci: a"]:
			self.assertEqual(tdd.plan([("c", m)], None), ([], []))

	def test_saying_why_there_is_none(self):
		self.assertEqual(tdd.plan([("c", "feat: a" + WHY + "\n\nNo-test: needs a real modem")], None), ([], []))
		self.wrong(["feat: a" + WHY + "\n\nNo-test: x"], "No-test")

	def test_only_test_commits_name_failing_ones(self):
		self.wrong(["feat: a" + WHY + "\n\nFailing-test: t::a"], "commit of type test")

	def test_what_is_replayed(self):
		plan, wrong = tdd.plan(
			[("r", "test: a\n\nFailing-test: t::a\nFailing-test: t::b"), ("g", "feat: a" + WHY)], None
		)
		self.assertEqual((plan, wrong), ([("r", ["t::a", "t::b"])], []))

	def test_results(self):
		out = "test t::a ... ok\ntest t::b ... FAILED\ntest t::c ... ignored, needs a camera\n"
		self.assertEqual(tdd.results(out), {"t::a": "ok", "t::b": "FAILED", "t::c": "ignored"})


class Replay(unittest.TestCase):
	def setUp(self):
		self.box = tempfile.TemporaryDirectory()
		self.addCleanup(self.box.cleanup)
		self.top = Path(self.box.name, "crate")
		(self.top / "src").mkdir(parents=True)
		(self.top / "Cargo.toml").write_text('[package]\nname = "tiny"\nversion = "0.1.0"\nedition = "2024"\n')
		(self.top / ".gitignore").write_text("/target/\n")
		self.git("init", "-q", "-b", "main")
		self.write("1", [])
		subprocess.run(["cargo", "generate-lockfile", "--offline"], cwd=self.top, check=True, capture_output=True)
		self.commit("chore: start")
		self.git("switch", "-q", "-c", "work")

	def git(self, *args):
		keep = {k: v for k, v in os.environ.items() if not k.startswith("GIT_")}
		me = ["-c", "user.name=T", "-c", "user.email=t@example.org", "-c", "commit.gpgsign=false"]
		hooks = ["-c", "core.hooksPath=/dev/null"]
		subprocess.run(["git", *me, *hooks, *args], cwd=self.top, check=True, capture_output=True, env=keep)

	def write(self, value, tests):
		body = "".join(f"\t#[test]\n\tfn {n}() {{ assert_eq!(super::one(), {v}); }}\n" for n, v in tests)
		text = f"pub fn one() -> u32 {{ {value} }}\n#[cfg(test)]\nmod tests {{\n{body}}}\n"
		(self.top / "src" / "lib.rs").write_text(text)

	def commit(self, message):
		self.git("add", "-A")
		self.git("commit", "-q", "-m", message)

	def check(self):
		return tdd.check(self.top, "main", None, quiet=True)

	def test_red_then_green(self):
		self.write("1", [("two", 2)])
		self.commit("test: two\n\nFailing-test: tests::two")
		self.write("2", [("two", 2)])
		self.commit("feat: two" + WHY)
		self.assertEqual(self.check(), [])

	def test_a_test_that_never_failed(self):
		self.write("1", [("one", 1)])
		self.commit("test: one\n\nFailing-test: tests::one")
		self.commit_empty("fix: one" + WHY)
		self.assertIn("already passes", "\n".join(self.check()))

	def test_a_test_that_still_fails(self):
		self.write("1", [("two", 2)])
		self.commit("test: two\n\nFailing-test: tests::two")
		self.commit_empty("fix: two" + WHY)
		self.assertIn("still fails", "\n".join(self.check()))

	def every_third(self):
		"""A test that fails each third time, as one that two threads have to meet for."""
		count = self.top.parent / "count"
		count.touch()
		(self.top / "src" / "lib.rs").write_text(
			"#[test]\nfn meets() {\n"
			f'\tlet n = std::fs::read("{count}").unwrap().len() + 1;\n'
			f'\tstd::fs::write("{count}", vec![0; n]).unwrap();\n'
			"\tassert!(n % 3 != 0);\n}\n"
		)
		self.commit("test: meets\n\nFailing-test: meets")

	def test_a_race_that_only_shows_sometimes(self):
		self.every_third()
		(self.top / "src" / "lib.rs").write_text("#[test]\nfn meets() {}\n")
		self.commit("fix: meets" + WHY)
		self.assertEqual(self.check(), [])

	def test_a_race_that_is_still_there(self):
		self.every_third()
		self.commit_empty("fix: meets" + WHY)
		self.assertIn("still fails", "\n".join(self.check()))

	def test_a_commit_that_does_not_compile(self):
		(self.top / "src" / "lib.rs").write_text("#[test]\nfn two() { assert_eq!(missing(), 2); }\n")
		self.commit("test: two\n\nFailing-test: two")
		self.write("2", [("two", 2)])
		self.commit("feat: two" + WHY)
		self.assertIn("doesn't compile", "\n".join(self.check()))

	def test_a_name_that_is_not_there(self):
		self.write("1", [("two", 2)])
		self.commit("test: two\n\nFailing-test: tests::tow")
		self.write("2", [("two", 2)])
		self.commit("feat: two" + WHY)
		self.assertIn("no test of that name", "\n".join(self.check()))

	def commit_empty(self, message):
		self.git("commit", "-q", "--allow-empty", "-m", message)


if __name__ == "__main__":
	unittest.main()
