# SPDX-License-Identifier: AGPL-3.0-or-later
"""Run by tools/dev test."""

import json
import unittest
from pathlib import Path
from unittest import mock

import github
from running import Failed

SETTINGS = Path(__file__).parents[2] / ".github" / "settings"


class Differences(unittest.TestCase):
	def test_only_what_the_file_says(self):
		self.assertEqual(github.differences({"a": 1}, {"a": 1, "b": 2}), [])
		self.assertEqual(github.differences({"a": {"b": 1}}, {"a": {"b": 2}}), ["a: b: 2, not 1"])

	def test_lists_in_any_order(self):
		self.assertEqual(github.differences({"a": ["x", "y"]}, {"a": ["y", "x"]}), [])
		self.assertEqual(github.differences({"a": ["x"]}, {"a": ["x", "y"]}), ['a: ["x", "y"], not ["x"]'])

	def test_rules_by_their_type(self):
		wanted = {"rules": [{"type": "deletion"}, {"type": "queue", "parameters": {"most": 5}}]}
		there = {"rules": [{"type": "queue", "parameters": {"most": 5, "other": 1}}, {"type": "deletion"}]}
		self.assertEqual(github.differences(wanted, there), [])
		there["rules"].append({"type": "creation"})
		self.assertEqual(github.differences(wanted, there), ["rule creation is there, but not in the file"])
		self.assertEqual(
			github.differences(wanted, {"rules": [{"type": "deletion"}]}), ['rules: queue: null, not {"most": 5}']
		)


class Applying(unittest.TestCase):
	def apply(self, late):
		"""Applies one setting. GitHub answers with the old value this many times after it was written."""
		answers = iter([{"a": 1}] * (late + 1))
		one = ("one", {"a": 2}, lambda: next(answers, {"a": 2}), lambda _: None)
		with (
			mock.patch.object(github, "settings", lambda _: [one]),
			mock.patch.object(github, "say") as said,
			mock.patch("time.sleep") as slept,
		):
			try:
				github.main(Path(), True)
			finally:
				self.said = [c.args[0] for c in said.call_args_list]
				self.slept = sum(c.args[0] for c in slept.call_args_list)

	def test_github_may_answer_with_the_old_value_for_a_moment(self):
		self.apply(late=2)
		self.assertEqual(self.said, ["set  one"])

	def test_what_never_changes_is_told(self):
		with self.assertRaises(Failed):
			self.apply(late=1000)
		self.assertEqual(self.said, ["FAIL one", "       a: 1, not 2"])
		self.assertLess(self.slept, 30)


class Files(unittest.TestCase):
	def test_nobody_gets_past_the_rules(self):
		for file in (SETTINGS / "rulesets").glob("*.json"):
			rules = json.loads(file.read_text())
			self.assertEqual((rules["enforcement"], rules["bypass_actors"]), ("active", []), file.name)

	def test_the_checks_main_waits_for_exist(self):
		main = json.loads((SETTINGS / "rulesets" / "main.json").read_text())
		checks = github.rules(main["rules"])["required_status_checks"]["required_status_checks"]
		workflows = "".join(f.read_text() for f in (SETTINGS.parent / "workflows").glob("*.yml"))
		for check in checks:
			self.assertIn(f"\n    name: {check['context']}\n", workflows)


if __name__ == "__main__":
	unittest.main()
