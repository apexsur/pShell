// SPDX-License-Identifier: AGPL-3.0-or-later
//! Installing and updating Arara, from a GitHub that is made up. Its packages are real ones, with a program in them that
//! says its version.

use super::*;
use crate::native::tests::held::Held;
use crate::services::programs::pretend::{answer, ran};
use serde_json::json;
use std::sync::{Arc, Mutex, MutexGuard};

const ARCH: [(&str, &str); 3] = [("x86_64", "amd64"), ("aarch64", "arm64"), ("arm", "armhf")];

/// What GitHub has, and what goes wrong.
struct Hub {
	/// The releases, the newest first.
	versions: Vec<&'static str>,
	id: u64,
	/// What the downloaded file turns out to be.
	checksum: &'static str,
	/// What a version says instead of its own when it is started.
	says: Option<&'static str>,
	there: bool,
}
type Shared = Arc<Mutex<Hub>>;
fn hold(h: &Shared) -> MutexGuard<'_, Hub> {
	h.lock().unwrap()
}

fn arch() -> &'static str {
	let here = std::env::consts::ARCH;
	ARCH.iter().find(|a| a.0 == here).map_or(here, |a| a.1)
}
/// The package of one version, as a release has it.
fn deb(home: &Path, version: &str) -> Vec<u8> {
	let tree = home.join("tree").join(version);
	let usr = tree.join("usr");
	std::fs::create_dir_all(usr.join("bin")).unwrap();
	std::fs::create_dir_all(usr.join("share/applications")).unwrap();
	std::fs::write(usr.join("bin/ara"), version).unwrap();
	let entry = "[Desktop Entry]\nName=Arara\nTryExec=ara\nExec=ara %u\nIcon=arara\n";
	std::fs::write(usr.join("share/applications/arara.desktop"), entry).unwrap();
	package(&tree)
}
/// Settings' page for the terminal, and the GitHub it asks.
fn page() -> (Held, Shared) {
	let mut a = Held::at_home("prefs", "");
	let hub = Arc::new(Mutex::new(Hub {
		versions: vec!["26.12.7"],
		id: REPO_ID,
		checksum: "ab",
		says: None,
		there: true,
	}));
	let (h, home) = (hub.clone(), storage::home());
	answer(move |line, _| {
		let h = hold(&h);
		let words: Vec<_> = line.split(' ').collect();
		let last = *words.last().unwrap();
		Some(match words[0] {
			"curl" if !h.there => Err("curl: (6) Could not resolve host".into()),
			"curl" if last.ends_with("/repos/apexsur/arara") => {
				Ok(json!({"full_name": "apexsur/arara", "id": h.id}).to_string())
			}
			"curl" if last.contains("/releases?") => {
				let all = h.versions.iter().map(|v| {
					let file = format!("arara_{v}-1_{}.deb", arch());
					release(&format!("v{v}"), &[&file])
				});
				Ok(json!(all.collect::<Vec<_>>()).to_string())
			}
			"curl" => {
				let to = words[words.iter().position(|w| *w == "-o")? + 1];
				let v = last.split('/').rev().nth(1)?.trim_start_matches('v');
				std::fs::write(to, deb(&home, v)).unwrap();
				Ok(String::new())
			}
			"sha256sum" => Ok(format!("{}  {last}\n", h.checksum)),
			p if p.ends_with("/bin/ara") => match h.says {
				Some(s) => Ok(s.into()),
				None => Ok(format!("arara {}\n", std::fs::read_to_string(p).ok()?)),
			},
			_ => return None,
		})
	});
	a.open("Terminal");
	a.wait();
	(a, hub)
}
fn entry() -> String {
	let e = data().join("applications/arara.desktop");
	std::fs::read_to_string(e).unwrap_or_default()
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't start programs")]
fn the_terminal_is_installed_updated_and_taken_back() {
	let (mut a, hub) = page();
	assert!(a.says("Terminal app - Not installed"), "{:?}", a.page());
	a.tap("Install");
	assert!(a.says("Installing. This can take a while"));
	assert!(!a.offers("Install"), "not twice");
	a.wait();
	assert!(a.says("Terminal app - Version 26.12.7"), "{:?}", a.page());
	let current = root(&data()).join("current");
	assert!(entry().contains(&format!("Exec={}/bin/ara %u\n", current.display())));
	assert!(!a.says("Go back to"));

	a.tap("Look for an update");
	a.wait();
	assert!(a.says("This is the newest version"));
	hold(&hub).versions = vec!["26.12.10", "26.12.7"];
	a.tap("Look for an update");
	a.wait();
	assert!(a.says("Version 26.12.10"), "{:?}", a.page());
	assert_eq!(
		std::fs::read_to_string(current.join("bin/ara")).unwrap(),
		"26.12.10"
	);

	a.tap("Go back to 26.12.7");
	a.wait();
	assert!(a.says("Version 26.12.7") && !a.says("Go back to"));
	assert_eq!(
		std::fs::read_to_string(current.join("bin/ara")).unwrap(),
		"26.12.7"
	);
	assert_eq!(rollback(), Err("There is no older version".into()));
	// And forward again. Only the last two are kept.
	hold(&hub).versions = vec!["26.12.11", "26.12.10", "26.12.7"];
	assert_eq!(install(), Ok(()));
	assert_eq!(versions(&data()), ["26.12.10", "26.12.11"]);
	assert!(!root(&data()).join(".new").exists());
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't start programs")]
fn what_goes_wrong_leaves_the_version_that_is_there() {
	let (mut a, hub) = page();
	assert_eq!(install(), Ok(()));
	hold(&hub).versions = vec!["26.12.8"];
	let mut fails = |what: &dyn Fn(&mut Hub), says: &str| {
		what(&mut hold(&hub));
		a.open("Terminal");
		a.wait();
		a.tap("Look for an update");
		a.wait();
		assert!(a.says(says), "{says:?} isn't in {:?}", a.page());
		assert!(a.says("Version 26.12.7"));
		assert!(!root(&data()).join(".new").exists(), "nothing is left over");
	};
	fails(&|h| h.there = false, "Couldn't reach GitHub");
	fails(
		&|h| (h.there, h.id) = (true, 7),
		"Arara's releases have moved",
	);
	fails(
		&|h| (h.id, h.checksum) = (REPO_ID, "cd"),
		"does not match its checksum",
	);
	fails(
		&|h| (h.checksum, h.says) = ("ab", Some("arara 26.12.7\n")),
		"did not start: it said 26.12.7",
	);
	fails(&|h| h.says = Some(""), "did not start: it said nothing");
	fails(
		&|h| (h.says, h.versions) = (None, vec![]),
		"no release for this processor",
	);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't start programs")]
fn a_terminal_from_a_package_is_not_touched() {
	let (mut a, _hub) = page();
	answer(|line, _| match line {
		"ara --version" => Some(Ok("ara 1.7.2\n".into())),
		"poopterm --version" => Some(Ok("poopterm 26.12.6\n".into())),
		_ => None,
	});
	a.open("Terminal");
	a.wait();
	assert!(a.says("Version 26.12.6, from your system's packages"));
	assert!(!a.offers("Install") && !a.offers("Look for an update"));
	// Without curl, and where glibc's programs can't start.
	assert_eq!(install(), Err("This needs curl".into()));
	std::fs::create_dir_all(storage::home().join("lib")).unwrap();
	std::fs::write(storage::home().join("lib/ld-musl-aarch64.so.1"), "").unwrap();
	assert!(install().unwrap_err().contains("this one has musl"));
	assert!(ran().iter().all(|l| l.ends_with("--version")));
}

#[test]
fn the_shells_colours_are_only_written_when_they_change() {
	let a = Held::at_home("notes", "");
	let mut cfg = crate::config::Config::load(&a.dir.join("settings.json"));
	let theme = crate::draw::theme::Theme::new(0x4285f4, true, "tonal");
	cfg.all.insert("termColors".into(), true.into());
	cfg.all.insert("termSize".into(), 13.into());
	configure(&cfg, &theme).unwrap();
	let file = config(cfg.dir());
	let text = std::fs::read_to_string(&file).unwrap();
	assert!(text.contains("theme = \"custom\"\n") && text.contains("font_size = 13\n"));
	for line in text.lines().filter(|l| !l.starts_with('#')) {
		assert!(
			line.split_once(" = ").is_some_and(|l| !l.1.is_empty()),
			"{line}"
		);
	}
	let old = std::fs::File::open(&file).unwrap();
	configure(&cfg, &theme).unwrap();
	use std::os::unix::fs::MetadataExt;
	let ino = |m: std::fs::Metadata| m.ino();
	assert_eq!(ino(old.metadata().unwrap()), ino(file.metadata().unwrap()));
	cfg.all.insert("termColors".into(), false.into());
	configure(&cfg, &theme).unwrap();
	assert!(!std::fs::read_to_string(&file).unwrap().contains("custom"));
}
