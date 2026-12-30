// SPDX-License-Identifier: AGPL-3.0-or-later
//! Monitor and Converter. The kernel that Monitor asks is a folder with files, as they are in `/proc`.

use super::held::{Held, folder};
use crate::services::usage::ROOT;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Numbers that no real program has: the kernel gives none above four million.
const NOBODY: u32 = 5_000_000;
const MB: u64 = 1_000_000;

struct Kernel {
	root: PathBuf,
}
impl Drop for Kernel {
	fn drop(&mut self) {
		ROOT.set(None);
		let _ = fs::remove_dir_all(&self.root);
	}
}
impl Kernel {
	/// Two cores, 8 GB of memory and no swap.
	fn new() -> Kernel {
		let k = Kernel {
			root: folder("kernel"),
		};
		ROOT.set(Some(k.root.clone()));
		k.ticks(1000, 9000);
		k.memory(2000, 0);
		k
	}
	fn write(&self, p: impl AsRef<Path>, text: impl AsRef<[u8]>) {
		let p = self.root.join(p);
		fs::create_dir_all(p.parent().unwrap()).unwrap();
		fs::write(p, text).unwrap();
	}
	fn ticks(&self, busy: u64, idle: u64) {
		let text = format!("cpu  {busy} 0 0 {idle} 0 0 0 0 0 0\ncpu0 1 2\ncpu1 1 2\n");
		self.write("proc/stat", text);
	}
	/// Megabytes that are used, and how large the swap is, of which half is used.
	fn memory(&self, used: u64, swap: u64) {
		let of = |name: &str, n: u64| format!("{name}: {} kB\n", n * MB / 1024);
		let text = [
			of("MemTotal", 8000),
			of("MemAvailable", 8000 - used),
			of("SwapTotal", swap),
			of("SwapFree", swap / 2),
		];
		self.write("proc/meminfo", text.concat());
	}
	/// A program with so many ticks behind it and so much memory.
	fn program(&self, id: u32, name: &[u8], ticks: u64, memory: u64) {
		// SAFETY: it only reads a number of the system.
		let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as u64;
		let mut text = format!("{id} (").into_bytes();
		text.extend(name);
		let pages = memory * MB / page;
		text.extend(
			format!(") S 1 1 1 0 -1 0 0 0 0 0 {ticks} 0 0 0 20 0 1 0 100 1000 {pages} 0").bytes(),
		);
		self.write(format!("proc/{id}/stat"), text);
	}
}
fn monitor() -> Held {
	let mut a = Held::new("monitor");
	a.wait();
	a
}
/// The rows with the programs.
fn programs(a: &mut Held) -> Vec<String> {
	let page = a.page();
	let from = page.iter().position(|l| l.starts_with("Programs: "));
	page[from.unwrap() + 1..].to_vec()
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_works_most_comes_first() {
	let k = Kernel::new();
	k.program(NOBODY + 1, b"web (big) thing", 100, 300);
	k.program(NOBODY + 2, b"busy", 100, 20);
	// Parts of the kernel have no memory. And one is just gone.
	k.program(NOBODY + 3, b"kworker/0:1", 100, 0);
	k.write(format!("proc/{}/stat", NOBODY + 4), "");
	let mut a = monitor();
	assert_eq!(
		a.page()[..3],
		[
			"Monitor",
			"Processor, 2 cores: 0 %",
			"Memory, of 8.0 GB: 2.0 GB"
		]
	);
	k.ticks(1050, 9150);
	k.program(NOBODY + 1, b"web (big) thing", 110, 300);
	k.program(NOBODY + 2, b"busy", 140, 20);
	a.beat();
	a.wait();
	assert_eq!(a.page()[1], "Processor, 2 cores: 25 %");
	assert_eq!(
		programs(&mut a),
		["busy - 40 % · 20.0 MB", "web (big) thing - 10 % · 300 MB"]
	);
	a.tap("Most memory");
	a.wait();
	assert!(programs(&mut a)[0].starts_with("web (big) thing"));
	a.tap("Most work");
	a.wait();
	// Nothing happened since, so the larger one is first.
	assert!(programs(&mut a)[0].starts_with("web (big) thing"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn swap_and_heat_show_where_there_are_any() {
	let k = Kernel::new();
	k.memory(3000, 4000);
	for (n, t) in [
		(0, "41000\n"),
		(1, "63400\n"),
		(2, "-274000\n"),
		(3, "nothing"),
		(4, "200000\n"),
	] {
		k.write(format!("sys/class/thermal/thermal_zone{n}/temp"), t);
	}
	let mut a = monitor();
	assert_eq!(
		a.page()[1..5],
		[
			"Processor, 2 cores: 0 %",
			"Memory, of 8.0 GB: 3.0 GB",
			"Swap, of 4.0 GB: 2.0 GB",
			"Temperature: 63 °C"
		]
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_system_that_doesnt_say_is_no_trouble() {
	let k = Kernel::new();
	fs::remove_dir_all(k.root.join("proc")).unwrap();
	let mut a = monitor();
	assert_eq!(a.page(), ["Monitor", "This system doesn't say"]);
	a.beat();
	a.wait();
	assert!(!a.back());
}

#[test]
#[cfg_attr(miri, ignore = "Starts programs")]
fn a_program_is_ended_only_when_sure() {
	let k = Kernel::new();
	let mut child = Command::new("sleep").arg("60").spawn().unwrap();
	k.program(child.id(), b"sleep", 0, 1);
	k.program(NOBODY + 1, b"gone since", 0, 1);
	k.program(std::process::id(), b"pshell", 0, 500);
	let mut a = monitor();
	// Itself it doesn't end.
	a.tap("pshell");
	assert_eq!(
		a.page(),
		[
			"pshell",
			"This is the shell itself, with its own apps.",
			"<Cancel>"
		]
	);
	a.tap("Cancel");
	a.tap("sleep");
	assert_eq!(
		a.page(),
		[
			"sleep",
			"What isn't saved in it will be lost.",
			"<Cancel> <End> <Force>"
		]
	);
	assert!(a.back());
	a.tap("sleep");
	a.tap("Cancel");
	a.wait();
	assert!(child.try_wait().unwrap().is_none(), "it goes on");
	a.tap("sleep");
	a.tap("End");
	assert!(a.says("sleep was told to end"));
	assert!(!child.wait().unwrap().success());
	a.wait();
	a.tap("gone since");
	a.tap("Force");
	assert!(a.says("gone since can't be ended"));
}

/// The kernel cuts names after fifteen bytes, also in the middle of an ä.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_name_that_was_cut_is_still_listed() {
	let k = Kernel::new();
	k.program(
		NOBODY + 1,
		"Taschenrechnerä".as_bytes().split_last().unwrap().1,
		0,
		10,
	);
	let mut a = monitor();
	assert_eq!(programs(&mut a), ["Taschenrechner\u{fffd} - 0 % · 10.0 MB"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn names_of_programs_stay_as_they_are() {
	let k = Kernel::new();
	k.program(NOBODY + 1, b"Music", 0, 10);
	let mut a = monitor();
	let page = a.german();
	assert_eq!(page[1], "Prozessor, 2 Kerne: 0 %");
	assert_eq!(page.last().unwrap(), "Music - 0 % · 10.0 MB");
	a.tap("Music");
	assert_eq!(a.german()[0], "Music");
	a.tap("End");
	assert!(a.says("Music can't be ended"));
	let said = a.german().pop().unwrap();
	assert!(said.starts_with("Music "), "{said}");
}

// --- Converter ----------------------------------------------------------

const NUMBER: &str = "A number";

/// What stands behind this unit.
fn value(a: &mut Held, unit: &str) -> String {
	let page = a.page();
	let l = page
		.iter()
		.find(|l| l.trim_start_matches('*').starts_with(unit));
	let l = l.unwrap_or_else(|| panic!("no {unit}"));
	l.rsplit_once('(').unwrap().1.trim_end_matches(')').into()
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_number_is_turned_into_every_unit() {
	let mut a = Held::new("converter");
	assert!(a.says("*Metres - m (1)"));
	assert_eq!(value(&mut a, "Kilometres"), "0.001");
	a.tap("Miles");
	assert_eq!(value(&mut a, "Metres"), "1609.34");
	a.write(NUMBER, "2,5");
	assert_eq!(value(&mut a, "Kilometres"), "4.02336");
	a.tap("Temperature");
	// Another kind begins with its first unit, and keeps the number.
	assert!(a.says("*Celsius - °C (2.5)"));
	assert_eq!(value(&mut a, "Fahrenheit"), "36.5");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_pad_writes_what_the_keyboard_of_numbers_lacks() {
	let mut a = Held::new("converter");
	a.tap("Temperature");
	let field = |a: &mut Held| a.page()[2].clone();
	assert!(a.hold("backspace") && !a.hold("7"));
	assert_eq!(
		(field(&mut a), value(&mut a, "Kelvin")),
		("A number: ".into(), "–".into())
	);
	for k in ["4", "0", ".", "5", ".", "±"] {
		a.tap(k);
	}
	assert_eq!(field(&mut a), "A number: −40.5");
	assert_eq!(value(&mut a, "Fahrenheit"), "−40.9");
	a.tap("±");
	assert_eq!(field(&mut a), "A number: 40.5");
	a.tap("backspace");
	a.tap("backspace");
	assert_eq!(field(&mut a), "A number: 40");
	for _ in 0..30 {
		a.tap("9");
	}
	assert_eq!(field(&mut a).chars().count(), "A number: ".len() + 16);
	for no in ["", "-", ".", "x", "1 2", "inf", "NaN", "1e999"] {
		a.write(NUMBER, no);
		assert_eq!(value(&mut a, "Kelvin"), "–", "{no:?}");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn signs_of_units_are_the_same_in_every_language() {
	let mut a = Held::new("converter");
	for kind in [
		"Length", "Weight", "Volume", "Area", "Speed", "Time", "Data", "Energy", "Pressure",
	] {
		a.tap(kind);
		let sign = |l: &String| Some(l.split_once(" - ")?.1.to_owned());
		let signs: Vec<_> = a.page().iter().filter_map(sign).collect();
		assert_eq!(
			a.german().iter().filter_map(sign).collect::<Vec<_>>(),
			signs
		);
	}
	assert!(a.german().contains(&"*Hektopascal - hPa (1)".into()));
}
