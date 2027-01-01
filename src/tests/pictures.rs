// SPDX-License-Identifier: AGPL-3.0-or-later
//! Gallery, with pictures that a test painted.

use super::super::storage as disk;
use super::held::Held;
use crate::draw::surface::Surface;
use crate::launcher::Launcher;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const DAY: u64 = 24 * 60 * 60;

/// A picture in one colour, written so many days ago.
fn paint(p: &Path, colour: u32, days: u64) {
	let mut s = Surface::new(8, 8);
	s.clear(s.bounds(), 0xff00_0000 | colour);
	fs::create_dir_all(p.parent().unwrap()).unwrap();
	fs::write(p, crate::screen::screenshot::png(&s).unwrap()).unwrap();
	made(p, days);
}
/// Files that are written right after each other can have the same time. So each gets its own.
fn made(p: &Path, days: u64) {
	let f = fs::File::options().write(true).open(p).unwrap();
	let then = SystemTime::now() - Duration::from_secs(days * DAY);
	f.set_modified(then).unwrap();
}
/// The gallery, with these in the home folder. Each is a day older than the one before.
fn gallery(names: &[&str]) -> Held {
	let mut a = Held::at_home("gallery", "");
	// Let the first look end, or it could still replace the one that finds the pictures.
	a.wait();
	for (n, name) in names.iter().enumerate() {
		paint(&home(&a).join(name), 0x33_66_99, n as u64);
	}
	a.open("");
	a.wait();
	a
}
fn home(a: &Held) -> PathBuf {
	a.dir.join("home")
}
/// How many pictures the page with all of them offers.
fn count(a: &mut Held) -> usize {
	(1..)
		.take_while(|n| a.offers(&format!("picture {n}")))
		.count()
}
fn shows(a: &mut Held, name: &str) {
	a.wait();
	assert_eq!(a.page()[0], name);
	assert!(a.view().picture.is_some(), "{name} isn't on the screen");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn every_picture_is_there_the_newest_first() {
	let mut a = gallery(&[
		"Pictures/new.png",
		"Downloads/from a friend.png",
		"Pictures/Trips/Rome/old.png",
		"DCIM/oldest.png",
		"Documents/not here.png",
	]);
	fs::write(home(&a).join("Pictures/text.txt"), "no picture").unwrap();
	assert_eq!(count(&mut a), 4);
	a.tap("picture 1");
	shows(&mut a, "new.png");
	assert!(a.back());
	a.tap("picture 4");
	shows(&mut a, "oldest.png");
	assert!(a.back());
	assert_eq!(a.page()[0], "Gallery");
	assert!(!a.back());
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn only_what_is_on_the_screen_is_read() {
	let names: Vec<_> = (0..7).map(|n| format!("Pictures/{n}.png")).collect();
	let mut a = gallery(&names.iter().map(String::as_str).collect::<Vec<_>>());
	assert_eq!(a.small(), [false; 7]);
	a.look();
	a.wait();
	assert_eq!(a.small(), [true; 7]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn each_month_has_its_own_part() {
	let mut a = gallery(&[]);
	assert!(a.says("No pictures in Pictures or Downloads"));
	for (n, days) in [("a.png", 0), ("b.png", 0), ("c.png", 62), ("d.png", 400)] {
		paint(&home(&a).join("Pictures").join(n), 0, days);
	}
	a.files_changed();
	a.wait();
	let parts = a.page().iter().filter(|l| l.starts_with("# ")).count();
	assert_eq!((parts, count(&mut a)), (3, 4));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn swiping_goes_through_them_and_stops_at_the_ends() {
	let mut a = gallery(&["Pictures/a.png", "Pictures/b.png", "Pictures/c.png"]);
	// There is nothing to swipe through yet.
	a.swipe(1);
	assert_eq!(a.page()[0], "Gallery");
	a.tap("picture 1");
	shows(&mut a, "a.png");
	for (by, name) in [
		(-1, "a.png"),
		(1, "b.png"),
		(1, "c.png"),
		(1, "c.png"),
		(-1, "b.png"),
	] {
		a.swipe(by);
		shows(&mut a, name);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_picture_is_deleted_only_when_sure() {
	let mut a = gallery(&["Pictures/a.png", "Pictures/b.png", "Pictures/c.png"]);
	let there = |a: &Held, n: &str| home(a).join("Pictures").join(n).exists();
	a.tap("picture 3");
	a.wait();
	for no in ["Cancel", "back"] {
		a.tap("delete");
		assert_eq!(a.page()[0], "Move this picture to the trash?");
		if no == "back" {
			assert!(a.back());
		} else {
			a.tap(no);
		}
		shows(&mut a, "c.png");
	}
	assert!(there(&a, "c.png"));
	// The last one goes, and the one before it comes.
	a.tap("delete");
	a.tap("Move to trash");
	shows(&mut a, "b.png");
	assert!(!there(&a, "c.png") && there(&a, "a.png"));
	let trash = home(&a).join(".local/share/Trash/files/c.png");
	assert!(trash.exists());
	// Those after it move up.
	a.swipe(-1);
	a.wait();
	a.tap("delete");
	a.tap("Move to trash");
	shows(&mut a, "b.png");
	a.tap("delete");
	a.tap("Move to trash");
	assert_eq!(
		a.page(),
		["Gallery", "No pictures in Pictures or Downloads"]
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_is_gone_already_cant_be_deleted() {
	let mut a = gallery(&["Pictures/a.png", "Pictures/b.png"]);
	a.tap("picture 1");
	a.wait();
	fs::remove_file(home(&a).join("Pictures/a.png")).unwrap();
	a.tap("delete");
	a.tap("Move to trash");
	assert!(a.says("This picture can't be deleted"));
	// Then somebody tells that the folder changed.
	a.files_changed();
	a.wait();
	assert_eq!((a.page()[0].as_str(), count(&mut a)), ("Gallery", 1));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_new_picture_doesnt_change_the_one_that_is_open() {
	let mut a = gallery(&["Pictures/a.png", "Pictures/b.png"]);
	a.tap("picture 2");
	shows(&mut a, "b.png");
	paint(&home(&a).join("Pictures/new.png"), 0, 0);
	a.files_changed();
	shows(&mut a, "b.png");
	a.swipe(-1);
	shows(&mut a, "a.png");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_picture_from_files_goes_back_there() {
	let mut a = gallery(&["Pictures/a.png", "Pictures/b.png"]);
	let p = home(&a).join("Documents/plan.png");
	paint(&p, 0, 0);
	a.open(p.to_str().unwrap());
	shows(&mut a, "plan.png");
	a.swipe(1);
	shows(&mut a, "plan.png");
	assert!(a.back());
	assert_eq!(a.asked(), ["go files"]);
	// Also once it is deleted.
	a.open(p.to_str().unwrap());
	a.wait();
	a.tap("delete");
	a.tap("Move to trash");
	assert_eq!(a.asked(), ["go files"]);
	assert!(!p.exists());
	a.open("");
	a.wait();
	assert_eq!(count(&mut a), 2);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_picture_that_is_none_is_neither_edited_nor_a_wallpaper() {
	let mut a = gallery(&["Pictures/a.png"]);
	let broken = home(&a).join("Pictures/broken.png");
	fs::write(&broken, "no picture").unwrap();
	made(&broken, 0);
	a.files_changed();
	a.wait();
	let before = a.cfg.str("wallpaper").to_owned();
	a.tap("picture 1");
	a.wait();
	assert_eq!(a.page(), ["broken.png", "This picture can't be opened"]);
	a.tap("edit");
	a.tap("palette");
	assert_eq!(a.asked(), [""; 0]);
	assert_eq!(a.cfg.str("wallpaper"), before);
	assert!(!a.says("Wallpaper changed"));
	// The next one is fine again.
	a.swipe(1);
	shows(&mut a, "a.png");
	a.tap("edit");
	let p = home(&a).join("Pictures/a.png");
	assert_eq!(a.asked(), [format!("go edit {}", p.display())]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn any_picture_can_be_the_wallpaper_whatever_its_name() {
	for name in [
		"beach.png",
		"on the beach.png",
		"100%.png",
		"a%20b.png",
		"Grüße #1?.png",
	] {
		let mut a = gallery(&[&format!("Pictures/{name}")]);
		a.tap("picture 1");
		a.wait();
		a.tap("palette");
		assert!(a.says("Wallpaper changed"));
		a.again();
		let cfg = crate::config::Config::load(&a.dir.join("settings.json"));
		let l = Launcher::new(400, 800, 1.0, cfg, vec![]).unwrap();
		let p = home(&a).join("Pictures").join(name);
		assert_eq!(l.wallpaper_from(), Some(p));
	}
}

/// As other programs and older versions write them.
#[test]
fn addresses_of_files() {
	for (url, file) in [
		("file:///a/b.png", Some("/a/b.png")),
		("file:///a/Gr%C3%BC%c3%9fe%201.png", Some("/a/Grüße 1.png")),
		("file:///a/100%2520.png", Some("/a/100%20.png")),
		// They forgot to write the sign itself as %25.
		("file:///a/100%.png", Some("/a/100%.png")),
		("file:///a/5%zz%+1%2", Some("/a/5%zz%+1%2")),
		("file://localhost/a/b.png", Some("/a/b.png")),
		("https://example.org/a.png", None),
		("/a/b.png", None),
		("", None),
	] {
		assert_eq!(disk::from_url(url), file.map(PathBuf::from), "{url}");
	}
	use std::os::unix::ffi::OsStrExt;
	let odd = std::ffi::OsStr::from_bytes(b"/a/\xff b.png");
	assert_eq!(disk::from_url(&disk::url(Path::new(odd))).unwrap(), odd);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn names_of_pictures_stay_as_they_are() {
	let mut a = gallery(&["Pictures/Playing football.png"]);
	assert_eq!(a.german()[0], "Galerie");
	a.tap("picture 1");
	a.wait();
	assert_eq!(a.german()[0], "Playing football.png");
}
