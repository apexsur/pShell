// SPDX-License-Identifier: AGPL-3.0-or-later
//! Camera, with cameras that only exist in a test. They all see the same: red on the left, blue on the right.

use super::super::camera::LATER;
use super::held::Held;
use crate::draw::surface::Surface;
use crate::services::camera::pretend::{self, Does};
use crate::services::camera::{Camera, Facing, Stream};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// Camera, on a device with these: a name and which way each looks.
fn camera(all: &[(&str, Facing)]) -> Held {
	LATER.set(Duration::ZERO);
	let mut a = Held::at_home("camera", "");
	a.wait();
	plug(&a, all);
	a.open("");
	a.wait();
	a
}
fn plug(a: &Held, all: &[(&str, Facing)]) {
	let one = |(name, facing): &(&str, Facing)| {
		let mut c = Camera::default();
		(c.path, c.name, c.facing) = (at(a, name), (*name).into(), *facing);
		c
	};
	pretend::ALL.set(all.iter().map(one).collect());
}
/// Where a camera would be. No two tests have the same.
fn at(a: &Held, name: &str) -> PathBuf {
	a.dir.join("dev").join(name)
}
fn photos(a: &Held) -> Vec<PathBuf> {
	let all = fs::read_dir(a.dir.join("home/Pictures/Camera"));
	let mut all: Vec<_> = all
		.into_iter()
		.flatten()
		.flatten()
		.map(|e| e.path())
		.collect();
	all.sort();
	all
}
/// Lets the app go on until this is so.
fn until(a: &mut Held, what: &str, so: impl Fn(&mut Held) -> bool) {
	let since = Instant::now();
	while !so(a) {
		assert!(since.elapsed().as_secs() < 60, "it never {what}");
		std::thread::sleep(Duration::from_millis(2));
		a.beat();
	}
}
fn sees(a: &mut Held) {
	until(a, "shows a picture", |a| a.view().picture.is_some());
}
fn off(a: &Held, name: &str) {
	let since = Instant::now();
	while pretend::on(&at(a, name)) {
		assert!(since.elapsed().as_secs() < 60, "{name} stays on");
		std::thread::sleep(Duration::from_millis(2));
	}
}
/// Whether the left side of it is red.
fn red_first(s: &Surface) -> bool {
	let (p, w) = (s.px[0], s.w as usize);
	let q = s.px[w - 1];
	let red = |p: u32| p >> 16 & 255 > 150 && p & 255 < 100;
	assert_ne!(red(p), red(q), "{p:x} {q:x}");
	red(p)
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_photo_is_taken_and_kept() {
	let mut a = camera(&[("Back camera", Facing::Back)]);
	sees(&mut a);
	assert_eq!(a.page(), ["Camera", "<Take photo>"]);
	// There is nothing to change to.
	assert!(!a.offers("replay"));
	a.tap("Take photo");
	until(&mut a, "says so", |a| a.says("Photo saved"));
	let all = photos(&a);
	assert_eq!(all.len(), 1);
	let name = all[0].file_name().unwrap().to_str().unwrap();
	assert!(name.starts_with("IMG_20") && name.ends_with(".jpg"));
	assert!(red_first(&Surface::open(&all[0]).unwrap()));
	a.tap("image");
	assert_eq!(a.asked(), ["go gallery"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_front_shows_a_mirror_but_keeps_what_others_see() {
	let mut a = camera(&[("Front camera", Facing::Front)]);
	sees(&mut a);
	assert!(!red_first(&a.view().picture.unwrap().0));
	a.tap("Take photo");
	until(&mut a, "says so", |a| a.says("Photo saved"));
	assert!(red_first(&Surface::open(&photos(&a)[0]).unwrap()));
}

/// Both have the same name when they are taken in the same second.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_photo_never_replaces_another() {
	let a = camera(&[("Back camera", Facing::Back)]);
	let s = Stream::start(&pretend::ALL.take()[0], 640);
	let to = a.dir.join("IMG.jpg");
	let mut all = vec![];
	for _ in 0..3 {
		s.shoot(to.clone());
		let since = Instant::now();
		all.push(loop {
			let _ = s.take();
			if let Some(r) = s.shot() {
				break r.unwrap();
			}
			assert!(since.elapsed().as_secs() < 60, "no photo");
			std::thread::sleep(Duration::from_millis(1));
		});
	}
	assert_eq!(all[0], to);
	all.dedup();
	assert_eq!(all.len(), 3);
	assert!(all.iter().all(|p| p.exists()));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn without_a_camera_it_says_so_and_looks_again() {
	let mut a = camera(&[]);
	assert_eq!(a.page(), ["Camera", "No camera was found", "<Look again>"]);
	plug(&a, &[("Webcam", Facing::Unknown)]);
	a.tap("Look again");
	a.wait();
	sees(&mut a);
	assert!(a.offers("Take photo"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_timer_counts_down() {
	let mut a = camera(&[("Back camera", Facing::Back)]);
	sees(&mut a);
	a.tap("timer");
	assert!(a.says("Timer: 3 seconds"));
	a.tap("Take photo");
	assert_eq!(a.page(), ["Camera", "<Stop>", "3"]);
	LATER.set(Duration::from_millis(1500));
	a.beat();
	assert_eq!(a.page()[2], "2");
	LATER.set(Duration::from_millis(3100));
	until(&mut a, "says so", |a| a.says("Photo saved"));
	assert_eq!(photos(&a).len(), 1);
	assert!(a.offers("Take photo"));
	// It can be stopped, and turned off again.
	LATER.set(Duration::ZERO);
	a.tap("timer");
	assert!(a.says("Timer: 10 seconds"));
	a.tap("Take photo");
	assert!(a.says("10"));
	a.tap("Stop");
	LATER.set(Duration::from_secs(20));
	for _ in 0..20 {
		a.beat();
	}
	assert_eq!(photos(&a).len(), 1);
	a.tap("timer");
	assert!(a.says("Timer off"));
	a.tap("Take photo");
	until(&mut a, "takes another", |a| photos(a).len() == 2);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn every_camera_gets_its_turn() {
	let mut a = camera(&[
		("One", Facing::Back),
		("Two", Facing::Front),
		("Music", Facing::Unknown),
	]);
	sees(&mut a);
	assert!(pretend::on(&at(&a, "One")));
	a.tap("replay");
	assert!(a.says("Front"));
	// Never two at once for longer than it takes.
	off(&a, "One");
	a.tap("replay");
	assert!(a.says("Music"));
	assert_eq!(a.german().last().unwrap(), "Music");
	a.tap("replay");
	assert!(a.says("Back"));
	assert_eq!(a.german().last().unwrap(), "Hinten");
	off(&a, "Music");
	// The one that was chosen last is still chosen when somebody comes back.
	a.tap("replay");
	a.leave();
	a.open("");
	a.wait();
	until(&mut a, "shows Two", |a| pretend::on(&at(a, "Two")));
	// The one before takes a moment to stop.
	off(&a, "One");
	assert!(!pretend::on(&at(&a, "One")));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_camera_that_fails_says_why_and_can_be_tried_again() {
	let mut a = camera(&[("Webcam", Facing::Unknown)]);
	sees(&mut a);
	pretend::does(
		&at(&a, "Webcam"),
		Does::Fail("The camera stopped: no such device"),
	);
	until(&mut a, "says so", |a| a.offers("Try again"));
	assert_eq!(
		a.page(),
		[
			"Camera",
			"The camera stopped: no such device",
			"<Try again>"
		]
	);
	assert!(a.view().picture.is_none());
	pretend::does(&at(&a, "Webcam"), Does::Work);
	a.tap("Try again");
	a.wait();
	sees(&mut a);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn it_is_off_as_soon_as_somebody_leaves() {
	let mut a = camera(&[("Webcam", Facing::Unknown)]);
	sees(&mut a);
	a.leave();
	off(&a, "Webcam");
	assert!(a.view().picture.is_none(), "nothing of it stays");
	// Also when they leave before the cameras are found.
	a.open("");
	a.leave();
	a.wait();
	assert_eq!(a.every(), None, "it asks for pictures");
	a.open("");
	a.wait();
	sees(&mut a);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn it_goes_off_when_nobody_looks_and_comes_back() {
	let mut a = camera(&[("Webcam", Facing::Unknown)]);
	sees(&mut a);
	// The device is locked: the app isn't asked for anything.
	off(&a, "Webcam");
	let was = pretend::starts(&at(&a, "Webcam"));
	until(&mut a, "goes on again", |a| pretend::on(&at(a, "Webcam")));
	assert_eq!(pretend::starts(&at(&a, "Webcam")), was + 1);
	sees(&mut a);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_photo_that_cant_be_kept_is_said() {
	let mut a = camera(&[("Webcam", Facing::Unknown)]);
	sees(&mut a);
	// There is a file where the folder should be.
	fs::write(a.dir.join("home/Pictures"), "").unwrap();
	a.tap("Take photo");
	assert!(a.says("Can't save photos: "));
	let german = a.german().pop().unwrap();
	assert!(german.starts_with("Fotos können nicht"), "{german}");
}
