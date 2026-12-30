# SPDX-License-Identifier: AGPL-3.0-or-later
"""Tests for tools/licences.py, with a small program and libraries that are made up."""

import contextlib
import tempfile
import unittest
from pathlib import Path

import licences


def crate(folder, name, more=""):
	d = Path(folder) / name
	(d / "src").mkdir(parents=True)
	(d / "src/lib.rs").write_text("", encoding="utf-8")
	about = f'[package]\nname = "{name}"\nversion = "1.0.0"\nedition = "2024"\n{more}'
	(d / "Cargo.toml").write_text(about, encoding="utf-8")
	return d


class Libraries(unittest.TestCase):
	def test_only_what_the_program_is_linked_with(self):
		with tempfile.TemporaryDirectory() as t:
			crate(t, "deep")
			crate(t, "for-tests")
			crate(t, "helper")
			crate(t, "used", '[features]\nmore = ["dep:helper"]\n[dependencies]\ndeep = { path = "../deep" }\n')
			with (Path(t) / "used/Cargo.toml").open("a", encoding="utf-8") as f:
				f.write('helper = { path = "../helper", optional = true }\n')
			# Only the tests switch on what needs the helper.
			d = crate(
				t,
				"program",
				'[dependencies]\nused = { path = "../used" }\n[dev-dependencies]\n'
				'used = { path = "../used", features = ["more"] }\nfor-tests = { path = "../for-tests" }\n',
			)
			(d / "Cargo.lock").write_text(
				"version = 4\n\n"
				'[[package]]\nname = "deep"\nversion = "1.0.0"\n\n'
				'[[package]]\nname = "for-tests"\nversion = "1.0.0"\n\n'
				'[[package]]\nname = "helper"\nversion = "1.0.0"\n\n'
				'[[package]]\nname = "program"\nversion = "1.0.0"\ndependencies = [\n "for-tests",\n "used",\n]\n\n'
				'[[package]]\nname = "used"\nversion = "1.0.0"\ndependencies = [\n "deep",\n "helper",\n]\n',
				encoding="utf-8",
			)
			with contextlib.chdir(d):
				self.assertEqual([p["name"] for p in licences.libraries()], ["deep", "used"])


if __name__ == "__main__":
	unittest.main()
