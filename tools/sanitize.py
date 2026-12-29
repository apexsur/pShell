# SPDX-License-Identifier: AGPL-3.0-or-later
"""Miri and the sanitizers: the tests again, each time in a way that shows mistakes which passing tests hide.

They need a nightly Rust, the one in tools/nightly/rust-toolchain.toml. The standard library is built along, because
the one that comes with Rust doesn't tell the sanitizers what it does. Only hwaddress has to take that one: it uses
parts of the library before it is ready to watch them, and crashes at the start.
"""

import glob
import os
import re
import subprocess
from pathlib import Path

from running import CI, ROOT, Failed, Skipped

# What each one finds, as it is called in Rust, with its flags and its options while the tests run.
KINDS = {
	"address": ("memory used after it was freed, or beyond its end", [], "detect_leaks=0:strict_string_checks=1"),
	"hwaddress": (
		"the same as address, on 64-bit ARM",
		["-Clink-arg=-fuse-ld=lld", "-Cunsafe-allow-abi-mismatch=sanitizer"],
		"detect_leaks=0",
	),
	"leak": ("memory that is never freed", [], ""),
	# Without the cfg, rustix asks the kernel itself, and the sanitizer doesn't see what the kernel writes.
	"memory": (
		"memory read before anything was written to it",
		["-Zsanitizer-memory-track-origins", "--cfg=rustix_use_libc"],
		"",
	),
	"thread": ("two threads at the same memory, and locks that can wait for each other", [], "second_deadlock_stack=1"),
}

# As in ASAN_OPTIONS.
SHORT = {"address": "A", "hwaddress": "HWA", "leak": "L", "memory": "M", "thread": "T"}


def nightly():
	text = (ROOT / "tools" / "nightly" / "rust-toolchain.toml").read_text()
	return re.search(r'^channel = "(.+)"', text, re.MULTILINE)[1]


def need_nightly():
	there = subprocess.run(
		["rustup", "component", "list", "--installed", "--toolchain", nightly()],
		check=False,
		capture_output=True,
		text=True,
	).stdout
	if "miri" not in there or "rust-src" not in there:
		how = "(cd tools/nightly && rustup toolchain install)"
		raise (Failed if CI else Skipped)(f"{nightly()} with miri and rust-src is missing: {how}")


def newest(symbolizers):
	"""Of llvm-symbolizer and those with a version in their name. It turns addresses into names of functions."""

	def version(path):
		m = re.search(r"-(\d+)$", path)
		return int(m[1]) if m else 1000

	return max(symbolizers, key=version, default=None)


def command(kind, host, target, env=None):
	"""The cargo command that runs tests under a sanitizer, and its environment."""
	if kind == "hwaddress" and not host.startswith("aarch64"):
		raise ValueError("hwaddress only runs on 64-bit ARM. Elsewhere, address finds the same")
	_, flags, options = KINDS[kind]
	more = {"RUSTFLAGS": " ".join([*(env or {}).get("RUSTFLAGS", "").split(), f"-Zsanitizer={kind}", *flags])}
	if options:
		more[f"{SHORT[kind]}SAN_OPTIONS"] = options
	symbolizer = newest(glob.glob("/usr/bin/llvm-symbolizer*"))
	if symbolizer:
		more |= {f"{k}SAN_SYMBOLIZER_PATH": symbolizer for k in SHORT.values()}
	std = [] if kind == "hwaddress" else ["-Zbuild-std"]
	cargo = ["cargo", f"+{nightly()}", "test", *std, "--quiet", "--locked", "--target", host]
	return [*cargo, "--target-dir", str(Path(target, f"sanitizer-{kind}"))], more


def miri(target, env=None):
	"""The same for Miri. It is told that files, the clock and addresses made from numbers are fine."""
	flags = [*(env or {}).get("MIRIFLAGS", "").split(), "-Zmiri-disable-isolation", "-Zmiri-permissive-provenance"]
	cargo = ["cargo", f"+{nightly()}", "miri", "test", "--quiet", "--locked"]
	return [*cargo, "--target-dir", str(Path(target, "miri"))], {"MIRIFLAGS": " ".join(flags)}


def target_dir():
	return os.environ.get("CARGO_TARGET_DIR") or "target"
