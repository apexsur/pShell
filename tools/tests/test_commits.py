# SPDX-License-Identifier: AGPL-3.0-or-later
"""Run by tools/dev test."""

import unittest

import commits


class Messages(unittest.TestCase):
	def fine(self, message, **more):
		self.assertEqual(commits.problems(message, **more), [])

	def wrong(self, message, part, **more):
		found = commits.problems(message, **more)
		self.assertTrue(any(part in p for p in found), f"{part!r} not in {found}")

	def test_ordinary_ones(self):
		self.fine("docs: say where the logs are")
		self.fine("fix(lock): count a wrong PIN once\n\nIt was counted twice when typed on a keyboard.")
		self.fine("feat(wayland)!: drop text-input v2\n\nQt 6.7 no longer needs it.")
		self.fine("test(shade): a held tile\n\nFailing-test: launcher::tests::a_held_tile")

	def test_the_first_line(self):
		self.wrong("Fingers reach Firefox", "type(scope): description")
		self.wrong("fix: ", "type(scope): description")
		self.wrong("Fix: say why", "type(scope): description")
		self.wrong("bug: say why", "unknown type")
		self.wrong("docs(nowhere): say why", "unknown scope")
		self.wrong("docs: say why.", "full stop")
		self.wrong("docs: " + "a" * 80, "72")

	def test_robots_write_long_lines(self):
		self.fine("build(deps): bump " + "a" * 80, robot=True)

	def test_the_body(self):
		self.wrong("fix(lock): count a wrong PIN once", "why")
		self.wrong("fix(lock): count once\nBecause.", "blank line")
		# A footer isn't a reason.
		self.wrong("fix(lock): count once\n\nCo-Authored-By: A <a@b.c>", "why")

	def test_breaking_changes(self):
		self.fine("feat: new names\n\nThey were unclear.\n\nBREAKING CHANGE: settings.json has other keys")
		self.wrong("feat: new names\n\nThey were unclear.\n\nBreaking change: other keys", "BREAKING CHANGE")

	def test_fixups_and_merges(self):
		self.wrong("fixup! docs: say why", "squash")
		self.fine("Merge branch 'main' into tabs")

	def test_parts(self):
		c = commits.parse("feat(lock)!: a new clock\n\nWhy.\n\nFailing-test: a::b\nFailing-test: c::d\nNo-test: e\n f")
		self.assertEqual((c.type, c.scope, c.breaking, c.text), ("feat", "lock", True, "a new clock"))
		self.assertEqual(c.footers("Failing-test"), ["a::b", "c::d"])
		self.assertEqual(c.footers("no-test"), ["e f"])
		self.assertEqual(c.body, "Why.")
		self.assertTrue(commits.parse("fix: a\n\nb\n\nBREAKING CHANGE: c").breaking)

	def test_a_description_as_the_message(self):
		# What GitHub makes of a pull request: more text may follow what would be the footers.
		c = commits.parse("feat: a (#7)\n\nWhy.\n\nBREAKING CHANGE: other keys\n\nMore.\n\nGenerated with a tool")
		self.assertEqual((c.breaking, c.footers("BREAKING CHANGE")), (True, ["other keys"]))


class Notes(unittest.TestCase):
	def test_grouped_by_type(self):
		got = commits.notes(
			[
				("aaa", "feat(lock): a new clock (#5)\n\nWhy."),
				("bbb", "ci: faster"),
				("ccc", "fix(wayland)!: no more v2 (#6)\n\nWhy.\n\nBREAKING CHANGE: old Qt apps lose the keyboard"),
				("ddd", "An old title"),
				("eee", "An old title"),
			]
		)
		self.assertEqual(
			got,
			"## Changes to know about\n\n- **wayland:** old Qt apps lose the keyboard (#6)\n\n"
			"## New\n\n- **lock:** a new clock (#5)\n\n"
			"## Fixed\n\n- **wayland:** no more v2 (#6)\n\n"
			"## Other\n\n- An old title\n",
		)


if __name__ == "__main__":
	unittest.main()
