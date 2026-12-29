# SPDX-License-Identifier: AGPL-3.0-or-later
"""Run by tools/dev test."""

import unittest

import ci


class Needs(unittest.TestCase):
	def needs(self, changed, event="pull_request", messages=()):
		return {k for k, yes in ci.needs(event, changed, [("c", m) for m in messages]).items() if yes}

	def test_documents_need_nothing(self):
		self.assertEqual(self.needs(["README.md", "docs/guide.md", ".claude/skills/a/SKILL.md"]), set())
		self.assertEqual(self.needs(["README.md"], "merge_group"), set())

	def test_code_is_tested_and_looked_at(self):
		self.assertEqual(self.needs(["src/main.rs"]), {"code"})
		self.assertEqual(self.needs(["data/keyboards.txt"]), {"code"})

	def test_the_queue_does_everything(self):
		self.assertEqual(self.needs(["src/main.rs"], "merge_group"), {"code", "packages"})

	def test_failing_tests_are_replayed_once(self):
		red = ["test: a\n\nFailing-test: t::a", "fix: a\n\nWhy."]
		self.assertEqual(self.needs(["src/main.rs"], messages=red), {"code", "replay"})
		self.assertNotIn("replay", self.needs(["src/main.rs"], "merge_group", red))

	def test_packaging_is_tried_early(self):
		for name in ["packaging/build.sh", "session/pshell-session", "flake.lock", ".github/workflows/packages.yml"]:
			self.assertIn("packages", self.needs([name]), name)

	def test_dependencies(self):
		self.assertEqual(self.needs(["Cargo.lock"]), {"code", "deps", "packages"})
		self.assertEqual(self.needs(["deny.toml"]), {"deps"})

	def test_workflows_and_tools_check_themselves(self):
		for name in [
			".github/workflows/check.yml",
			".github/workflows/sanitizers.yml",
			".github/actions/prepare/action.yml",
			"tools/dev",
			"tools/nightly/rust-toolchain.toml",
		]:
			self.assertIn("code", self.needs([name]), name)

	def test_everything_without_a_change_to_look_at(self):
		for event in ["push", "schedule", "workflow_dispatch"]:
			self.assertEqual(self.needs([], event), {"code", "deps", "packages"})


class Parts(unittest.TestCase):
	LIST = (
		"a::one: test\na::two: test\nb::three: test\n\n3 tests, 0 benchmarks\nc::four: test\n\n1 test, 0 benchmarks\n"
	)

	def test_each_test_is_in_one_part(self):
		parts = [ci.part(self.LIST, f"{i}/3") for i in (1, 2, 3)]
		self.assertEqual(parts, [["a::one", "c::four"], ["a::two"], ["b::three"]])
		self.assertEqual(ci.part(self.LIST, "2 of 3"), ["a::two"])

	def test_a_part_that_isnt_there(self):
		for bad in ("0/2", "3/2", "2", "a/b", "0 of 3"):
			with self.assertRaises(ValueError):
				ci.part(self.LIST, bad)


if __name__ == "__main__":
	unittest.main()
