// SPDX-License-Identifier: AGPL-3.0-or-later
//! Recorder. The programs that record are small scripts: no test listens to a real microphone.

use super::super::recorder::PRETEND;
use super::held::Held;
use crate::services::player::pretend::until;
use crate::services::player::{From, state, stop};
use crate::tongue;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant, SystemTime};

/// Two seconds of silence, and then it goes on until it is asked to end.
const GOOD: &[&str] = &[
	"sh",
	"-c",
	"head -c 192044 /dev/zero > \"$0\"; trap 'exit 0' INT; while :; do sleep 0.01; done",
];
/// There is no such program.
const MISSING: &[&str] = &["pshell-test-no-such-recorder"];

fn recorder(ways: &'static [&'static [&'static str]]) -> Held {
	PRETEND.set(ways);
	Held::at_home("recorder", "")
}
fn folder(a: &Held) -> PathBuf {
	a.dir.join("home/Music/Recordings")
}
/// The names of the files that are there.
fn files(a: &Held) -> Vec<String> {
	let all = fs::read_dir(folder(a)).into_iter().flatten().flatten();
	let mut all: Vec<_> = all.map(|e| e.file_name().into_string().unwrap()).collect();
	all.sort();
	all
}
/// Puts a recording there that was made so many minutes ago. It is silent, and like those of the real programs.
fn put(a: &Held, name: &str, seconds: u32, minutes: u64) {
	fs::create_dir_all(folder(a)).unwrap();
	let p = folder(a).join(name);
	let size = seconds * 96_000;
	let mut wav = b"RIFF".to_vec();
	wav.extend((size + 36).to_le_bytes());
	wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
	wav.extend(48_000u32.to_le_bytes());
	wav.extend(96_000u32.to_le_bytes());
	wav.extend(b"\x02\0\x10\0data");
	wav.extend(size.to_le_bytes());
	wav.resize(44 + size as usize, 0);
	fs::write(&p, wav).unwrap();
	let f = fs::File::options().write(true).open(p).unwrap();
	let then = SystemTime::now() - Duration::from_secs(minutes * 60);
	f.set_modified(then).unwrap();
}
/// Until the scripts have written what they write, into so many files.
fn written(a: &Held, count: usize) {
	let since = Instant::now();
	loop {
		let sizes = files(a)
			.into_iter()
			.map(|n| fs::metadata(folder(a).join(n)));
		if sizes.flatten().filter(|m| m.len() == 192_044).count() == count {
			return;
		}
		assert!(since.elapsed().as_secs() < 60, "nothing was recorded");
		std::thread::sleep(Duration::from_millis(5));
	}
}
/// Until it notices that the program ended by itself.
fn ended(a: &mut Held) {
	let since = Instant::now();
	while a.offers("pause") {
		assert!(since.elapsed().as_secs() < 60, "it goes on");
		std::thread::sleep(Duration::from_millis(5));
		a.beat();
	}
}

#[test]
#[cfg_attr(miri, ignore = "Starts programs")]
fn a_recording_is_made_and_kept() {
	let mut a = recorder(&[MISSING, GOOD]);
	assert_eq!(a.page(), ["Recorder", "No recordings yet"]);
	a.tap("mic");
	assert_eq!(
		a.page()[1],
		"Recording | 0:00 | It goes on while you use other apps"
	);
	written(&a, 1);
	a.tap("pause");
	let page = a.page();
	assert_eq!(page.len(), 2, "{page:?}");
	assert!(page[1].starts_with("Recording 20") && page[1].ends_with(" - 0:02"));
	assert_eq!(files(&a).len(), 1);
	assert!(files(&a)[0].ends_with(".wav"));
	// It is there the next time too, and a second one doesn't replace it.
	a.again();
	a.tap("mic");
	written(&a, 2);
	a.tap("pause");
	assert_eq!((files(&a).len(), a.page().len()), (2, 3));
}

#[test]
#[cfg_attr(miri, ignore = "Starts programs")]
fn what_is_being_recorded_isnt_in_the_list_yet() {
	let mut a = recorder(&[GOOD]);
	put(&a, "Old.wav", 65, 10);
	a.open("");
	a.tap("mic");
	written(&a, 1);
	a.files_changed();
	assert_eq!(a.page()[2..], ["Old - 1:05"]);
	// Nor when somebody comes back to it.
	a.leave();
	a.open("");
	assert_eq!(a.page()[2..], ["Old - 1:05"]);
	a.tap("pause");
	assert_eq!(a.page().len(), 3);
}

#[test]
#[cfg_attr(miri, ignore = "Starts programs")]
fn without_a_program_it_says_what_is_missing() {
	let mut a = recorder(&[MISSING]);
	a.tap("mic");
	assert!(a.says("Install PipeWire's tools to record"));
	assert!(a.offers("mic") && files(&a).is_empty());
}

#[test]
#[cfg_attr(miri, ignore = "Starts programs")]
fn a_program_that_ends_by_itself_is_noticed() {
	const ENDS: &[&[&str]] = &[&["true"]];
	const EMPTY: &[&[&str]] = &[&["sh", "-c", "head -c 44 /dev/zero > \"$0\""]];
	const SOME: &[&[&str]] = &[&["sh", "-c", "head -c 192044 /dev/zero > \"$0\""]];
	for (way, left) in [(ENDS, 0), (EMPTY, 0), (SOME, 1)] {
		let mut a = recorder(way);
		a.tap("mic");
		ended(&mut a);
		assert!(a.says("It stopped. Is there a microphone?"));
		// What has sound in it is kept.
		assert_eq!(files(&a).len(), left, "{way:?}");
		assert_eq!(a.says("0:02"), left == 1);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Starts programs")]
fn a_recording_ends_with_the_shell() {
	let mut a = recorder(&[GOOD]);
	a.tap("mic");
	written(&a, 1);
	a.again();
	assert_eq!(files(&a).len(), 1);
	assert!(a.offers("mic") && a.says("0:02"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_newest_is_first_and_can_be_heard() {
	let mut a = recorder(&[]);
	put(&a, "Old.wav", 3, 60);
	put(&a, "Talk.with.Ann.wav", 3, 1);
	fs::create_dir(folder(&a).join("a folder")).unwrap();
	a.open("");
	assert_eq!(a.page()[1..], ["Talk.with.Ann - 0:03", "Old - 0:03"]);
	a.tap("Old");
	assert!(a.says("Playing Old"));
	let s = until("plays", |s| s.playing && s.len > 0.0);
	assert_eq!(s.song().unwrap().title, "Old");
	assert_eq!(
		s.song().unwrap().from,
		From::File(folder(&a).join("Old.wav"))
	);
	stop();
}

#[test]
#[cfg_attr(miri, ignore = "Starts programs")]
fn it_doesnt_hear_its_own_music() {
	let mut a = recorder(&[GOOD]);
	put(&a, "Old.wav", 60, 1);
	a.open("");
	a.tap("Old");
	until("plays", |s| s.playing && s.len > 0.0);
	a.tap("mic");
	until("is silent", |s| !s.playing);
	// While it records, nothing else plays.
	a.tap("Old");
	assert!(!a.says("Playing Old") && !state().playing);
	a.tap("pause");
	stop();
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_recording_is_deleted_only_when_sure() {
	let mut a = recorder(&[]);
	put(&a, "One.wav", 3, 2);
	put(&a, "Two.wav", 3, 1);
	a.open("");
	a.tap("delete of One");
	assert_eq!(a.page()[0], "Move this recording to the trash?");
	assert!(a.back());
	a.tap("delete of One");
	a.tap("Cancel");
	assert_eq!(files(&a), ["One.wav", "Two.wav"]);
	a.tap("delete of One");
	a.tap("Move to trash");
	assert_eq!(files(&a), ["Two.wav"]);
	assert_eq!(a.page()[1..], ["Two - 0:03"]);
	let trash = a.dir.join("home/.local/share/Trash/files/One.wav");
	assert!(trash.exists());
	// Somebody else was faster.
	a.tap("delete of Two");
	fs::remove_file(folder(&a).join("Two.wav")).unwrap();
	a.tap("Move to trash");
	assert!(a.says("This recording can't be deleted") && a.says("No recordings yet"));
	assert!(!a.back());
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn names_of_recordings_stay_as_they_are() {
	let mut a = recorder(&[]);
	put(&a, "Music.wav", 3, 1);
	a.open("");
	assert_eq!(a.german(), ["Rekorder", "Music - 0:03"]);
	tongue::set("de");
	a.tap("Music");
	tongue::set("");
	assert!(a.german().contains(&"Music wird abgespielt".into()));
	// Music shows this one as it is.
	let s = until("has it", |s| s.song().is_some());
	assert!(s.song().unwrap().artist.ends_with("Rekorder"));
	stop();
}
