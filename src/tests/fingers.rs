// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fingerprints in Settings, with a reader that is made up here and answers over D-Bus as fprintd.

use super::held::Held;
use crate::services::bus::pretend::plug;
use crate::services::finger::{Verdict, verify};
use crate::users::lock::{Method, Vault};
use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedObjectPath;

const ROOT: &str = "/net/reactivated/Fprint";

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "net.reactivated.Fprint.Error")]
enum Wrong {
	#[zbus(error)]
	ZBus(zbus::Error),
	AlreadyInUse(String),
	NoEnrolledPrints(String),
	NoSuchDevice(String),
}
#[derive(Default)]
struct Reader {
	/// The names of the fingers that it knows.
	known: Vec<String>,
	/// What it says once it waits for a finger.
	says: Vec<&'static str>,
	claimed: bool,
	/// Another program has it.
	taken: bool,
	missing: bool,
}
type Shared = Arc<Mutex<Reader>>;
fn hold(s: &Shared) -> MutexGuard<'_, Reader> {
	s.lock().unwrap_or_else(|e| e.into_inner())
}

struct Manager(Shared);
#[zbus::interface(name = "net.reactivated.Fprint.Manager")]
impl Manager {
	fn get_default_device(&self) -> Result<OwnedObjectPath, Wrong> {
		if hold(&self.0).missing {
			return Err(Wrong::NoSuchDevice("No devices available".into()));
		}
		Ok(OwnedObjectPath::try_from(format!("{ROOT}/Device/0")).unwrap())
	}
}
/// As one connection sees it. The reader is free again when the one that claimed it closes.
struct Device(Shared, bool);
impl Drop for Device {
	fn drop(&mut self) {
		if self.1 {
			hold(&self.0).claimed = false;
		}
	}
}
#[zbus::interface(name = "net.reactivated.Fprint.Device")]
impl Device {
	fn list_enrolled_fingers(&self, _user: &str) -> Result<Vec<String>, Wrong> {
		let known = hold(&self.0).known.clone();
		if known.is_empty() {
			return Err(Wrong::NoEnrolledPrints("Failed to discover prints".into()));
		}
		Ok(known)
	}
	fn claim(&mut self, _user: &str) -> Result<(), Wrong> {
		let mut r = hold(&self.0);
		if r.taken || std::mem::replace(&mut r.claimed, true) {
			return Err(Wrong::AlreadyInUse("Device was already claimed".into()));
		}
		self.1 = true;
		Ok(())
	}
	fn release(&mut self) {
		hold(&self.0).claimed = false;
		self.1 = false;
	}
	fn delete_enrolled_fingers2(&self) {
		hold(&self.0).known.clear();
	}
	#[zbus(property, name = "num-enroll-stages")]
	fn stages(&self) -> i32 {
		4
	}
	async fn enroll_start(
		&self,
		finger: &str,
		#[zbus(signal_emitter)] out: SignalEmitter<'_>,
	) -> Result<(), Wrong> {
		let says = hold(&self.0).says.clone();
		for s in says {
			if s == GOOD {
				let mut r = hold(&self.0);
				// One finger is known once: the new one replaces it.
				r.known.retain(|k| k != finger);
				r.known.push(finger.into());
			}
			// After these it goes on waiting.
			let more = [PASSED, "enroll-swipe-too-short", "enroll-retry-scan"].contains(&s);
			Self::enroll_status(&out, s, !more).await?;
		}
		Ok(())
	}
	fn enroll_stop(&self) {}
	async fn verify_start(
		&self,
		_finger: &str,
		#[zbus(signal_emitter)] out: SignalEmitter<'_>,
	) -> Result<(), Wrong> {
		let says = hold(&self.0).says.clone();
		for (n, s) in says.iter().enumerate() {
			Self::verify_status(&out, s, n + 1 == says.len()).await?;
		}
		Ok(())
	}
	fn verify_stop(&self) {}
	#[zbus(signal)]
	async fn enroll_status(out: &SignalEmitter<'_>, result: &str, done: bool) -> zbus::Result<()>;
	#[zbus(signal)]
	async fn verify_status(out: &SignalEmitter<'_>, result: &str, done: bool) -> zbus::Result<()>;
}
fn reader(known: &[&str], says: &[&'static str]) -> Shared {
	let s = Shared::default();
	hold(&s).known = known.iter().map(|k| (*k).to_owned()).collect();
	hold(&s).says = says.to_vec();
	let shared = s.clone();
	plug(move |b| {
		b.serve_at(format!("{ROOT}/Manager"), Manager(shared.clone()))?
			.serve_at(format!("{ROOT}/Device/0"), Device(shared.clone(), false))
	});
	s
}
/// The page of Settings that has them, on a device with a PIN.
fn page() -> Held {
	let pin = |d: &Path| Vault::load(d).change("", Method::Pin, "1234").unwrap();
	let mut a = Held::settings("Security", pin);
	a.wait();
	a
}
/// Lets the page go on until this is so.
fn until(a: &mut Held, what: &str, so: impl Fn(&mut Held) -> bool) {
	let since = Instant::now();
	while !so(a) {
		assert!(since.elapsed().as_secs() < 60, "it never {what}");
		std::thread::sleep(Duration::from_millis(2));
		a.beat();
		a.wait();
	}
}
const PASSED: &str = "enroll-stage-passed";
const GOOD: &str = "enroll-completed";

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn without_a_reader_nothing_is_said_about_fingers() {
	let mut a = page();
	assert!(a.says("PIN") && !a.says("Fingerprints"), "without fprintd");
	let s = reader(&[], &[]);
	hold(&s).missing = true;
	assert!(!page().says("Fingerprints"));
	hold(&s).missing = false;
	let mut a = page();
	assert!(a.says("# Fingerprints") && a.says("Add a finger - None yet"));
	assert!(!a.offers("Remove all"));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_finger_is_added_step_by_step() {
	let s = reader(&[], &[PASSED, "enroll-swipe-too-short"]);
	let mut a = page();
	a.tap("Add a finger");
	until(&mut a, "says what is wrong", |a| {
		a.says("Too short, try again")
	});
	assert!(a.says("25%"), "one of four");
	// Going on is not possible in the middle of that. Stopping is.
	assert!(!a.offers("Add a finger"));
	a.tap("Stop");
	assert!(a.says("Add a finger - None yet"));
	// The reader is free again.
	let since = Instant::now();
	while hold(&s).claimed {
		assert!(since.elapsed().as_secs() < 60, "it keeps the reader");
		std::thread::sleep(Duration::from_millis(2));
	}
	hold(&s).says = vec![PASSED, PASSED, PASSED, PASSED, GOOD];
	a.tap("Add a finger");
	until(&mut a, "is added", |a| a.says("The finger was added"));
	assert!(a.says("Add a finger - One is known"));
	assert!(!hold(&s).claimed);
}

/// The reader knows each finger by its name, and a second one with that name replaces the first.
#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_new_finger_never_replaces_one_that_is_known() {
	let s = reader(
		&["left-index-finger", "right-thumb"],
		&[PASSED, PASSED, PASSED, PASSED, GOOD],
	);
	let mut a = page();
	for n in 3..=10 {
		a.tap("Add a finger");
		until(&mut a, "is added", |a| a.says("The finger was added"));
		let known = hold(&s).known.clone();
		assert_eq!(known.len(), n, "{known:?}");
		assert!(a.says(&format!("{n} are known")));
	}
	// There are no more than ten.
	assert!(!a.offers("Add a finger"));
	assert!(a.offers("Remove all"));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_finger_that_cant_be_added_says_why() {
	let s = reader(&["right-thumb"], &["enroll-duplicate"]);
	let mut a = page();
	// It says so while it still ends, and then it can be tried again.
	let told = |a: &mut Held, why: &str| a.says(why) && a.offers("Add a finger");
	a.tap("Add a finger");
	until(&mut a, "says so", |a| {
		told(a, "That finger is already added")
	});
	assert!(a.says("One is known") && !hold(&s).claimed);
	hold(&s).taken = true;
	a.tap("Add a finger");
	until(&mut a, "says so", |a| told(a, "Device was already claimed"));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn all_fingers_are_removed_only_when_sure() {
	let s = reader(&["right-thumb", "left-thumb"], &[]);
	let mut a = page();
	a.tap("Remove all");
	a.wait();
	assert_eq!(hold(&s).known.len(), 2);
	a.tap("Tap again to remove them all");
	a.wait();
	assert!(hold(&s).known.is_empty() && !hold(&s).claimed);
	assert!(a.says("Add a finger - None yet"));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn the_lock_screen_hears_of_every_try() {
	for (says, told) in [
		(&["verify-match"][..], vec![Verdict::Match]),
		(
			&["verify-too-fast", "verify-no-match"],
			vec![Verdict::Retry("Too fast, try again".into()), Verdict::No],
		),
		(&["verify-disconnected"], vec![Verdict::Off]),
	] {
		let s = reader(&["right-thumb"], says);
		let (send, hear) = channel();
		let job = verify(move |v| send.send(v).unwrap());
		let all: Vec<_> = (0..told.len())
			.map(|_| hear.recv_timeout(Duration::from_secs(60)).unwrap())
			.collect();
		assert_eq!(all, told);
		// It ends by itself, and then nobody holds the end of the channel.
		assert!(hear.recv_timeout(Duration::from_secs(60)).is_err());
		assert!(!hold(&s).claimed);
		drop(job);
	}
	// Somebody else has the reader.
	let s = reader(&["right-thumb"], &["verify-match"]);
	hold(&s).taken = true;
	let (send, hear) = channel();
	let _job = verify(move |v| send.send(v).unwrap());
	let v = hear.recv_timeout(Duration::from_secs(60)).unwrap();
	assert_eq!(v, Verdict::Off);
}
