# SPDX-License-Identifier: AGPL-3.0-or-later
"""Run by tools/dev test."""

import unittest

import sanitize


class Commands(unittest.TestCase):
	def test_the_nightly_is_a_certain_one(self):
		self.assertRegex(sanitize.nightly(), r"^nightly-\d{4}-\d\d-\d\d$")

	def test_each_sanitizer_builds_in_a_folder_of_its_own(self):
		folders = set()
		for kind in sanitize.KINDS:
			command, env = sanitize.command(kind, "aarch64-unknown-linux-gnu", "target")
			self.assertIn(f"-Zsanitizer={kind}", env["RUSTFLAGS"].split())
			folders.add(command[command.index("--target-dir") + 1])
		self.assertEqual(len(folders), len(sanitize.KINDS))

	def test_the_standard_library_is_built_along_but_not_on_arm(self):
		for kind in sanitize.KINDS:
			command, env = sanitize.command(kind, "aarch64-unknown-linux-gnu", "target")
			ready_made = "-Cunsafe-allow-abi-mismatch=sanitizer" in env["RUSTFLAGS"].split()
			self.assertEqual(("-Zbuild-std" in command, ready_made), (kind != "hwaddress", kind == "hwaddress"))

	def test_only_the_leak_sanitizer_looks_for_leaks(self):
		for kind, name in (("address", "ASAN_OPTIONS"), ("hwaddress", "HWASAN_OPTIONS")):
			_, env = sanitize.command(kind, "aarch64-unknown-linux-gnu", "target")
			self.assertIn("detect_leaks=0", env[name].split(":"))

	def test_flags_of_the_person_are_kept(self):
		_, env = sanitize.command("thread", "x86_64-unknown-linux-gnu", "target", {"RUSTFLAGS": "-Cdebuginfo=2"})
		self.assertEqual(env["RUSTFLAGS"], "-Cdebuginfo=2 -Zsanitizer=thread")

	def test_what_only_runs_on_arm_says_so(self):
		with self.assertRaisesRegex(ValueError, "ARM"):
			sanitize.command("hwaddress", "x86_64-unknown-linux-gnu", "target")
		sanitize.command("hwaddress", "aarch64-unknown-linux-gnu", "target")

	def test_the_newest_symbolizer(self):
		found = ["/usr/bin/llvm-symbolizer-9", "/usr/bin/llvm-symbolizer-18", "/usr/bin/llvm-symbolizer-17"]
		self.assertEqual(sanitize.newest(found), "/usr/bin/llvm-symbolizer-18")
		self.assertEqual(sanitize.newest([*found, "/usr/bin/llvm-symbolizer"]), "/usr/bin/llvm-symbolizer")
		self.assertIsNone(sanitize.newest([]))


if __name__ == "__main__":
	unittest.main()
