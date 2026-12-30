// SPDX-License-Identifier: AGPL-3.0-or-later
//! Files, and the texts in them.

use super::super::storage as disk;
use super::held::{Held, folder};
use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Files, in a folder with these in it. A name with a slash at its end is a folder.
fn files(all: &[&str]) -> (Held, PathBuf) {
	let d = folder("files-in");
	for n in all {
		match n.strip_suffix('/') {
			Some(n) => fs::create_dir_all(d.join(n)).unwrap(),
			None => fs::write(d.join(n), format!("this is {n}")).unwrap(),
		}
	}
	let mut a = Held::new("files");
	show(&mut a, &d);
	(a, d)
}
fn show(a: &mut Held, d: &Path) {
	a.open(d.to_str().unwrap());
	a.wait();
}
/// The names on the page, as they are listed.
fn names(a: &mut Held) -> Vec<String> {
	let rows = a.page();
	let name = |l: &String| l.split(" - ").next().unwrap().to_owned();
	rows[1..].iter().map(name).collect()
}
/// What is really there.
fn there(d: &Path) -> Vec<String> {
	let all = fs::read_dir(d).unwrap().flatten();
	let mut all: Vec<_> = all
		.map(|e| e.file_name().to_string_lossy().into_owned())
		.collect();
	all.sort();
	all
}
fn read(p: impl AsRef<Path>) -> String {
	fs::read_to_string(p).unwrap()
}
/// Written so many seconds ago.
fn aged(p: &Path, seconds: u64) {
	let f = fs::File::options().write(true).open(p).unwrap();
	let then = SystemTime::now() - Duration::from_secs(seconds);
	f.set_modified(then).unwrap();
}

// --- files --------------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn folders_come_first_and_open_with_a_tap() {
	let (mut a, d) = files(&["b.txt", "A.txt", "sub/", ".secret", "sub/inside.txt"]);
	assert_eq!(names(&mut a), ["sub", "A.txt", "b.txt"]);
	assert!(a.page()[2].starts_with("A.txt - 13 B · "));
	a.tap("sub");
	a.wait();
	assert_eq!(a.page()[0], "sub");
	assert_eq!(names(&mut a), ["inside.txt"]);
	assert!(a.back());
	a.wait();
	assert_eq!(names(&mut a), ["sub", "A.txt", "b.txt"]);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_places_come_before_the_folders() {
	fs::create_dir_all(disk::home().join("Pictures")).unwrap();
	let mut a = Held::new("files");
	assert_eq!(a.page()[0], "Files");
	assert!(a.says("Pictures") && a.says("# Storage"));
	assert!(a.says("Home folder - ") && a.says(" free of "));
	assert!(!a.back(), "there is nothing before them");
	assert!(a.german().contains(&"Bilder".into()));
	a.tap("Pictures");
	a.wait();
	assert_eq!(
		(a.page()[0].as_str(), a.german()[0].as_str()),
		("Pictures", "Bilder")
	);
	assert!(a.back());
	assert_eq!(a.page()[0], "Files");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn each_file_opens_with_what_can_show_it() {
	let all = ["a.JPG", "b.md", "c.vcf", "d.mp3", "e.pdf", "f"];
	let (mut a, d) = files(&all);
	all.iter().for_each(|n| a.tap(n));
	let at = |n: &str| d.join(n).display().to_string();
	let want = [
		format!("go gallery {}", at("a.JPG")),
		format!("go editor {}", at("b.md")),
		format!("go contacts {}", at("c.vcf")),
		format!("go music {}", at("d.mp3")),
		format!("open {}", at("e.pdf")),
		format!("open {}", at("f")),
	];
	assert_eq!(a.asked(), want);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_folder_is_made_where_one_is() {
	let (mut a, d) = files(&["old/"]);
	a.tap("create_new_folder");
	for bad in ["", "old", "a/b", ".."] {
		a.write("Name", bad);
		a.tap("Create");
		a.wait();
		assert!(a.says("That name is taken or not allowed"), "{bad:?}");
	}
	a.write("Name", " New one ");
	assert!(
		!a.says("not allowed"),
		"it goes once something else is typed"
	);
	a.enter("Name");
	a.wait();
	assert_eq!(names(&mut a), ["New one", "old"]);
	assert_eq!(a.focus, None);
	a.tap("create_new_folder");
	a.write("Name", "never");
	assert!(a.back());
	assert_eq!(there(&d), ["New one", "old"]);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_file_gets_another_name_but_not_one_that_is_taken() {
	let (mut a, d) = files(&["a.txt", "b.txt"]);
	assert!(a.hold("a.txt"));
	assert_eq!(a.page()[0], "1 selected");
	a.tap("edit");
	assert!(a.says("Name: a.txt"));
	a.write("Name", "b.txt");
	a.tap("Rename");
	assert!(a.says("That name is taken"));
	assert_eq!(read(d.join("b.txt")), "this is b.txt");
	a.write("Name", "c.txt");
	a.tap("Rename");
	a.wait();
	assert_eq!(names(&mut a), ["b.txt", "c.txt"]);
	assert_eq!(read(d.join("c.txt")), "this is a.txt");
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn several_are_picked_and_thrown_away() {
	let (mut a, d) = files(&["one-gone", "two-gone", "stays"]);
	a.hold("one-gone");
	a.tap("two-gone");
	a.tap("stays");
	a.tap("stays");
	assert_eq!(a.page()[0], "2 selected");
	assert!(!a.offers("edit"), "two can't get one name");
	a.tap("delete");
	assert_eq!(a.page()[0], "Move 2 items to the trash?");
	a.tap("Cancel");
	assert_eq!(a.page()[0], "2 selected");
	a.tap("delete");
	a.tap("Move to trash");
	a.wait();
	assert_eq!(names(&mut a), ["stays"]);
	let trash = disk::home().join(".local/share/Trash");
	assert_eq!(read(trash.join("files/one-gone")), "this is one-gone");
	let info = read(trash.join("info/two-gone.trashinfo"));
	assert!(info.contains(&format!("Path={}", d.join("two-gone").display())));
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn back_lets_go_of_what_is_picked_first() {
	let (mut a, d) = files(&["a", "b"]);
	a.hold("a");
	a.hold("b");
	assert!(a.back());
	assert_eq!(a.page()[0], d.file_name().unwrap().to_str().unwrap());
	a.hold("a");
	a.hold("a");
	assert!(a.offers("sort"), "nothing is picked any more");
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn files_are_copied_and_moved_and_replace_nothing() {
	let (mut a, d) = files(&["a.txt", "b.txt", "sub/", "sub/a.txt"]);
	fs::write(d.join("sub/a.txt"), "another").unwrap();
	let put = |a: &mut Held, what: &str, how: &str, here: &str| {
		a.hold(what);
		a.tap(how);
		a.tap("sub");
		a.wait();
		a.tap(here);
		assert!(a.says("Working on it…"));
		a.wait();
	};
	put(&mut a, "a.txt", "content_copy", "Copy here");
	assert_eq!(names(&mut a), ["a (2).txt", "a.txt"]);
	assert_eq!(read(d.join("sub/a.txt")), "another");
	a.back();
	a.wait();
	put(&mut a, "b.txt", "drive_file_move", "Move here");
	assert_eq!(names(&mut a), ["a (2).txt", "a.txt", "b.txt"]);
	assert_eq!(there(&d), ["a.txt", "sub"]);
	// Or not after all.
	a.hold("b.txt");
	a.tap("content_copy");
	a.tap("Cancel");
	assert!(!a.offers("Copy here"));
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_folder_cant_go_into_itself() {
	let (mut a, d) = files(&["sub/", "sub/deep/"]);
	a.hold("sub");
	a.tap("drive_file_move");
	a.tap("sub");
	a.wait();
	a.tap("Move here");
	a.wait();
	assert!(a.says("sub can't go inside itself"));
	assert_eq!(there(&d.join("sub")), ["deep"]);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_name_as_long_as_can_be_is_copied_too() {
	let long = format!("{}.txt", "n".repeat(251));
	let (mut a, d) = files(&[&long, "sub/"]);
	a.hold(&long);
	a.tap("content_copy");
	a.tap("sub");
	a.wait();
	a.tap("Copy here");
	a.wait();
	assert_eq!(names(&mut a), [long.as_str()]);
	// Beside itself there is no room for " (2)" in its name.
	a.hold(&long);
	a.tap("content_copy");
	a.tap("Copy here");
	a.wait();
	assert_eq!(there(&d.join("sub")).len(), 2);
	assert!(there(&d.join("sub")).iter().all(|n| n.ends_with(".txt")));
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn sorted_by_name_time_or_size_and_it_stays_so() {
	let (mut a, d) = files(&["a", "bbbb", "cc", "sub/"]);
	for (n, ago) in [("a", 5000), ("bbbb", 9000), ("cc", 1000)] {
		aged(&d.join(n), ago);
	}
	let sort = |a: &mut Held, by: &str| {
		a.tap("sort");
		assert!(a.says("Sort by"));
		a.tap(by);
		a.wait();
		names(a)
	};
	assert_eq!(sort(&mut a, "Newest first"), ["sub", "cc", "a", "bbbb"]);
	assert_eq!(sort(&mut a, "Largest first"), ["sub", "bbbb", "cc", "a"]);
	a.again();
	show(&mut a, &d);
	assert_eq!(names(&mut a), ["sub", "bbbb", "cc", "a"]);
	assert_eq!(sort(&mut a, "Name"), ["sub", "a", "bbbb", "cc"]);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn hidden_files_show_when_wanted() {
	let (mut a, d) = files(&["a", ".b"]);
	fs::create_dir_all(a.dir.join("apps")).unwrap();
	fs::write(a.dir.join("apps/files.json"), r#"{"later": 7}"#).unwrap();
	a.tap("sort");
	a.tap("Hidden files");
	a.wait();
	assert!(a.says("Hidden files [on]"));
	a.back();
	assert_eq!(names(&mut a), [".b", "a"]);
	let kept = read(a.dir.join("apps/files.json"));
	assert!(
		kept.contains("\"later\":7"),
		"what a newer version wrote stays"
	);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_search_looks_into_the_folders_too() {
	let (mut a, d) = files(&["Summer Trip.txt", "sub/", "sub/trip in summer", "other"]);
	a.tap("search");
	let hint = format!("Search in {}", d.file_name().unwrap().to_str().unwrap());
	a.write(&hint, "SUMMER trip");
	a.wait();
	assert_eq!(names(&mut a)[1..], ["Summer Trip.txt", "trip in summer"]);
	a.write(&hint, "nowhere");
	a.wait();
	assert_eq!(a.page().last().unwrap(), "No files match");
	assert!(a.back());
	a.wait();
	assert_eq!(names(&mut a), ["sub", "other", "Summer Trip.txt"]);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn one_can_go_to_a_folder_by_typing_it() {
	let (_, d) = files(&["here"]);
	let mut a = Held::new("files");
	a.tap("Go to a folder…");
	assert!(a.says("/mnt/disk: /"));
	a.write("/mnt/disk", "/no/such/place");
	a.tap("Open");
	assert!(a.says("There is no such folder"));
	a.write("/mnt/disk", &format!(" {} ", d.display()));
	a.enter("/mnt/disk");
	a.wait();
	assert_eq!(names(&mut a), ["here"]);
	a.back();
	a.tap("Go to a folder…");
	a.write("/mnt/disk", "~");
	a.tap("Open");
	a.wait();
	assert_eq!(a.page()[0], "Home folder");
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_folder_one_may_not_look_into_says_so() {
	let (mut a, d) = files(&["shut/", "empty/"]);
	a.tap("empty");
	a.wait();
	assert_eq!(a.page()[1..], ["This folder is empty"]);
	a.back();
	a.wait();
	fs::set_permissions(d.join("shut"), PermissionsExt::from_mode(0o000)).unwrap();
	// Root may look anywhere.
	if fs::read_dir(d.join("shut")).is_err() {
		a.tap("shut");
		a.wait();
		assert_eq!(a.page()[1..], ["You may not look into this folder"]);
	}
	fs::set_permissions(d.join("shut"), PermissionsExt::from_mode(0o700)).unwrap();
	// One that goes while it is open.
	a.back();
	a.wait();
	a.tap("empty");
	a.wait();
	fs::remove_dir(d.join("empty")).unwrap();
	a.beat();
	a.wait();
	assert_eq!(a.page()[1..], ["This folder can't be opened"]);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_another_program_adds_appears() {
	let (mut a, d) = files(&["a"]);
	aged_folder(&d);
	a.beat();
	a.wait();
	fs::write(d.join("b"), "").unwrap();
	a.beat();
	a.wait();
	assert_eq!(names(&mut a), ["a", "b"]);
	// But not while something is picked: it would be let go.
	a.hold("a");
	fs::write(d.join("c"), "").unwrap();
	a.beat();
	a.wait();
	assert_eq!(a.page()[0], "1 selected");
	let _ = fs::remove_dir_all(d);
}
/// Changed long ago, so that the next change has another time.
fn aged_folder(d: &Path) {
	let f = fs::File::open(d).unwrap();
	f.set_modified(SystemTime::UNIX_EPOCH).unwrap();
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn settings_gets_the_sound_that_was_picked() {
	let (mut a, d) = files(&["a.ogg", "b.txt", "c.WAV", "sub/"]);
	a.open("choose:sound:Notifications:message-new-sms");
	a.wait();
	// It begins in the folder for music, if there is one.
	while !a.says("Go to a folder…") {
		a.back();
		a.wait();
	}
	assert_eq!(a.page()[0], "Pick a sound");
	a.tap("Go to a folder…");
	a.write("/mnt/disk", d.to_str().unwrap());
	a.tap("Open");
	a.wait();
	assert_eq!(names(&mut a), ["sub", "a.ogg", "c.WAV"]);
	assert!(!a.hold("a.ogg") && !a.offers("create_new_folder"));
	a.asked();
	a.tap("a.ogg");
	let want = format!(
		"go prefs Notifications:message-new-sms={}",
		d.join("a.ogg").display()
	);
	assert_eq!(a.asked(), [want]);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn names_of_files_are_never_translated() {
	let (mut a, d) = files(&["Music/", "Today"]);
	assert!(a.german()[1].starts_with("Music - "));
	a.hold("Today");
	a.tap("delete");
	assert_eq!(a.german()[0], "Today in den Papierkorb legen?");
	a.back();
	a.back();
	a.tap("sort");
	a.tap("As a grid");
	a.back();
	assert_eq!(a.german()[1..], ["Music", "Today"]);
	a.tap("Music");
	a.wait();
	assert_eq!(a.german()[0], "Music");
	a.tap("search");
	assert_eq!(a.german()[1], "In Music suchen: ");
	let _ = fs::remove_dir_all(d);
}

// --- texts --------------------------------------------------------------

const PAPER: &str = "Write something";

/// The editor with a file that has this in it.
fn editor(name: &str, text: &str) -> (Held, PathBuf) {
	let p = folder("texts").join(name);
	fs::write(&p, text).unwrap();
	aged(&p, 5000);
	let mut a = Held::new("editor");
	a.open(p.to_str().unwrap());
	a.wait();
	(a, p)
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_text_is_changed_and_saved() {
	let (mut a, p) = editor("list.txt", "milk\neggs");
	assert_eq!(
		a.page(),
		[
			"list.txt",
			"Write something: milk\neggs",
			"2 words, 2 lines"
		]
	);
	a.add(PAPER, " and");
	assert_eq!(a.page()[0], "list.txt •");
	assert_eq!(read(&p), "milk\neggs");
	a.tap("check");
	assert_eq!(a.page()[0], "list.txt");
	assert!(a.says("Saved"));
	assert_eq!(read(&p), "milk\neggs and");
	assert!(a.back());
	assert_eq!(a.page()[1], "# Last opened");
	assert!(a.page()[2].starts_with("list.txt - "));
	assert!(!a.back());
	a.again();
	a.tap("list.txt");
	a.wait();
	assert!(a.says("milk\neggs and"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_new_text_is_named_after_its_first_line() {
	let mut a = Held::new("editor");
	assert_eq!(a.page(), ["Editor", "Texts you open or save show here."]);
	a.tap("add");
	assert_eq!(a.page()[0], "New text");
	let first = format!("  To do: {}  ", std::process::id());
	a.write(PAPER, &format!("\n{first}\nmilk"));
	a.tap("check");
	let name = format!("To do {}.txt", std::process::id());
	assert!(a.says(&format!("Name: {name}")));
	for bad in ["", "a/b", ".hidden"] {
		a.write("Name", bad);
		a.enter("Name");
		assert!(a.says("That name is not allowed"), "{bad}");
	}
	a.write("Name", &name);
	a.tap("Save");
	let p = disk::home().join("Documents").join(&name);
	assert_eq!(read(&p), format!("\n{first}\nmilk"));
	// Another one can't take its name.
	a.back();
	a.tap("add");
	a.write(PAPER, "other");
	a.tap("check");
	assert!(a.says("Name: other.txt"));
	a.write("Name", &name);
	a.tap("Save");
	assert!(a.says("There is a file with that name"));
	assert_ne!(read(&p), "other");
	fs::remove_file(p).unwrap();
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn changes_arent_lost_by_going_back() {
	let (mut a, p) = editor("a.txt", "one");
	a.write(PAPER, "two");
	assert!(a.back());
	assert_eq!(a.page()[0], "Save the changes?");
	assert!(a.back(), "back again means not to go");
	assert!(a.says("Write something: two"));
	a.back();
	a.tap("Cancel");
	assert!(a.says("Write something: two"));
	a.back();
	a.tap("Save");
	assert_eq!((read(&p).as_str(), a.page()[0].as_str()), ("two", "Editor"));
	a.tap("a.txt");
	a.wait();
	a.write(PAPER, "three");
	a.back();
	a.tap("Don't save");
	assert_eq!((read(&p).as_str(), a.page()[0].as_str()), ("two", "Editor"));
	// Nothing was written into a new one.
	a.tap("add");
	a.write(PAPER, " ");
	a.back();
	assert_eq!(a.page()[0], "Editor");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_another_program_saved_isnt_overwritten_unasked() {
	let (mut a, p) = editor("a.txt", "one");
	a.write(PAPER, "mine");
	fs::write(&p, "theirs").unwrap();
	a.tap("check");
	assert_eq!(a.page()[0], "Save over it?");
	a.tap("Cancel");
	assert_eq!(read(&p), "theirs");
	assert!(a.says("Write something: mine"));
	a.tap("check");
	a.tap("Save over it");
	assert_eq!(read(&p), "mine");
	a.write(PAPER, "mine too");
	a.tap("check");
	assert_eq!(read(&p), "mine too", "once is enough");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_text_opened_again_is_as_it_is_now() {
	let (mut a, p) = editor("a.txt", "one");
	a.leave();
	fs::write(&p, "theirs").unwrap();
	a.open(p.to_str().unwrap());
	a.wait();
	assert!(a.says("Write something: theirs"));
	// Unless something was written that isn't saved.
	a.write(PAPER, "mine");
	fs::write(&p, "theirs again").unwrap();
	a.open(p.to_str().unwrap());
	a.wait();
	assert!(a.says("Write something: mine"));
	let other = p.with_file_name("b.txt");
	fs::write(&other, "other").unwrap();
	a.open(other.to_str().unwrap());
	a.wait();
	assert!(a.says("Save this text before you open another") && a.says(": mine"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_ends_of_lines_stay_as_they_are() {
	for (before, after) in [
		("one\r\ntwo\r\n", "one\r\ntwo\r\n!"),
		("one\ntwo\n", "one\ntwo\n!"),
		// Written on two kinds of computers.
		("one\r\ntwo\nthree\r\n", "one\r\ntwo\nthree\r\n!"),
	] {
		let (mut a, p) = editor("a.txt", before);
		a.add(PAPER, "!");
		a.tap("check");
		assert_eq!(read(&p), after);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_is_no_text_isnt_opened() {
	let d = folder("texts");
	fs::write(d.join("picture"), [0xff, 0xd8, 0, 1]).unwrap();
	fs::write(d.join("book"), "a".repeat(300 << 10)).unwrap();
	symlink(d.join("nowhere"), d.join("gone")).unwrap();
	let mut a = Held::new("editor");
	for (name, says) in [
		("picture", "This isn't a text file"),
		("book", "Only files up to 262 kB can be edited"),
		("gone", "This file can't be opened"),
		("", "This is no file"),
	] {
		a.open(d.join(name).to_str().unwrap());
		a.wait();
		assert!(a.says(says), "{name}");
		assert_eq!(a.page()[0], "Editor");
	}
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_text_that_cant_be_saved_stays_open() {
	let (mut a, p) = editor("a.txt", "one");
	a.write(PAPER, "two");
	fs::remove_dir_all(p.parent().unwrap()).unwrap();
	a.back();
	a.tap("Save");
	assert!(a.says("Couldn't save: ") && a.says("Write something: two"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_editor_speaks_german_but_the_files_dont() {
	let (mut a, p) = editor("Today", "one");
	assert_eq!(a.german()[0], "Today");
	assert_eq!(a.german()[2], "1 Wort, 1 Zeile");
	a.write(PAPER, "one\ntwo");
	assert_eq!(a.german()[2], "2 Wörter, 2 Zeilen");
	a.tap("check");
	a.back();
	assert!(a.german()[2].starts_with("Today - "));
	a.tap("add");
	a.write(PAPER, "x");
	assert_eq!(a.german()[0], "Neuer Text •");
	let _ = fs::remove_dir_all(p.parent().unwrap());
}

// --- the usual folders --------------------------------------------------

/// A German one: people find there what they save, not beside it in a folder "Documents" that nobody made.
const GERMAN: &str = "XDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\nXDG_PICTURES_DIR=\"$HOME/Bilder\"\n";

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_new_text_goes_into_the_folder_for_documents() {
	let mut a = Held::at_home("editor", GERMAN);
	a.tap("add");
	a.write(PAPER, "milk");
	a.tap("check");
	a.write("Name", "list.txt");
	a.tap("Save");
	let home = a.dir.join("home");
	assert_eq!(there(&home), [".config", "Dokumente"]);
	assert_eq!(read(home.join("Dokumente/list.txt")), "milk");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn contacts_go_into_the_folder_for_documents() {
	let mut a = Held::at_home("contacts", GERMAN);
	a.line.keep_all(vec![crate::services::line::Contact {
		name: "Ana".into(),
		number: "555".into(),
		..Default::default()
	}]);
	a.tap("download");
	a.wait();
	let docs = a.dir.join("home/Dokumente");
	assert!(docs.is_dir(), "{:?}", there(&a.dir.join("home")));
	assert_eq!(there(&docs).len(), 1);
	assert!(read(docs.join(&there(&docs)[0])).contains("FN:Ana"));
}

/// Somebody who doesn't want such a folder has their home folder there. That is no place for all of this.
#[test]
fn without_a_folder_for_documents() {
	let off = "XDG_DOCUMENTS_DIR=\"$HOME/\"\n";
	let a = Held::at_home("notes", off);
	assert_eq!(
		disk::usual("DOCUMENTS", "Documents"),
		a.dir.join("home/Documents")
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn wallpapers_come_from_the_folder_for_pictures() {
	let a = Held::at_home("notes", GERMAN);
	let mine = a.dir.join("home/Bilder/Wallpapers");
	fs::create_dir_all(&mine).unwrap();
	fs::write(mine.join("sea.jpg"), "").unwrap();
	let all = crate::launcher::wallpapers();
	assert!(all.contains(&mine.join("sea.jpg")), "{all:?}");
}

// --- small pictures -----------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn pictures_show_what_is_in_them() {
	let d = folder("files-in");
	let mut s = crate::draw::surface::Surface::new(8, 8);
	s.clear(s.bounds(), 0xff33_6699);
	fs::write(d.join("a.png"), crate::screen::screenshot::png(&s).unwrap()).unwrap();
	fs::write(d.join("b.txt"), "text").unwrap();
	fs::write(d.join("c.png"), "no picture").unwrap();
	let mut a = Held::new("files");
	show(&mut a, &d);
	assert_eq!(a.small(), [false; 3], "nobody saw them yet");
	a.look();
	a.wait();
	assert_eq!(a.small(), [true, false, false]);
	// Side by side too, and several fit into a row.
	a.tap("sort");
	a.tap("As a grid");
	a.tap("Name");
	a.look();
	a.wait();
	assert_eq!(a.small(), [true, false, false]);
	a.wide = true;
	assert_eq!(a.small(), [true, false, false]);
	let _ = fs::remove_dir_all(d);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_text_isnt_lost_by_opening_another() {
	let (mut a, p) = editor("a.txt", "one");
	let other = p.with_file_name("b.txt");
	fs::write(&other, "two").unwrap();
	a.write(PAPER, "changed");
	a.open(other.to_str().unwrap());
	assert!(!a.busy());
	assert!(a.says("Save this text before you open another"));
	assert!(a.says("Write something: changed"));
	// The same one again is no other.
	a.write(PAPER, "changed twice");
	a.open(p.to_str().unwrap());
	assert!(!a.busy() && a.says("Write something: changed twice"));
	a.tap("check");
	a.open(other.to_str().unwrap());
	a.wait();
	assert_eq!(a.page()[..2], ["b.txt", "Write something: two"]);
	a.back();
	a.tap("folder");
	assert_eq!(a.asked(), ["go files"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_program_isnt_opened_as_a_text() {
	let (mut a, _) = editor("tool", "ELF\0\u{1}");
	assert!(a.says("This isn't a text file"));
	assert_eq!(a.page()[0], "Editor");
}
