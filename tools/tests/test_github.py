# SPDX-License-Identifier: AGPL-3.0-or-later
"""Run by tools/dev test."""

import json
import unittest
from pathlib import Path

import github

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
			self.assertTrue(f"\n  {check['context']}:\n" in workflows, f"no job {check['context']}")


if __name__ == "__main__":
	unittest.main()
