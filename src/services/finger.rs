// SPDX-License-Identifier: AGPL-3.0-or-later
//! Fingerprints through fprintd. A reader belongs to one connection at a time, and gives itself free when that closes.

use crate::native::{Cx, Item};
use crate::services::bus::{self, Bus};
use std::sync::{Arc, Mutex};

#[derive(Clone, Debug, PartialEq)]
pub enum Verdict {
	Match,
	/// Not a finger it knows.
	No,
	/// Something to do better.
	Retry(String),
	Off,
}

fn explain(status: &str) -> &'static str {
	match status.split_once('-').map_or(status, |s| s.1) {
		"retry-scan" => "Try again",
		"swipe-too-short" => "Too short, try again",
		"too-fast" => "Too fast, try again",
		"finger-not-centered" => "Centre your finger",
		"remove-and-retry" => "Lift your finger and try again",
		"disconnected" => "The reader was disconnected",
		"data-full" => "The reader has no room left",
		"duplicate" => "That finger is already added",
		_ => "Not recognised",
	}
}

/// How adding a finger goes.
#[derive(Clone, Debug, Default)]
struct Progress {
	part: f32,
	done: bool,
	hint: String,
}

#[cfg(target_os = "linux")]
pub use reader::{Job, known};
#[cfg(target_os = "linux")]
use reader::{forget, watch};
#[cfg(target_os = "linux")]
mod reader {
	use super::*;

	/// Something the reader is doing. It stops when this goes.
	pub struct Job(Arc<Mutex<Option<zbus::blocking::Connection>>>);
	impl Drop for Job {
		fn drop(&mut self) {
			if let Some(c) = self.0.lock().ok().and_then(|mut c| c.take()) {
				// Closing waits for what is on its way.
				std::thread::spawn(move || c.close());
			}
		}
	}

	const DEVICE: &str = "net.reactivated.Fprint.Device";
	fn reader(b: &zbus::blocking::Connection) -> zbus::Result<zbus::blocking::Proxy<'static>> {
		let m = zbus::blocking::Proxy::new(
			b,
			"net.reactivated.Fprint",
			"/net/reactivated/Fprint/Manager",
			"net.reactivated.Fprint.Manager",
		)?;
		let path: zbus::zvariant::OwnedObjectPath = m.call("GetDefaultDevice", &())?;
		zbus::blocking::Proxy::new(b, "net.reactivated.Fprint", path, DEVICE)
	}
	/// The names of the fingers that are known; nothing without a reader.
	pub fn known(bus: &Bus) -> Option<Vec<String>> {
		let r = reader(&bus.connect().ok()?).ok()?;
		// "None enrolled" comes as an error too.
		Some(
			r.call(
				"ListEnrolledFingers",
				&(crate::users::lock::user().unwrap_or_default(),),
			)
			.unwrap_or_default(),
		)
	}
	pub fn forget(bus: &Bus) -> zbus::Result<()> {
		let r = reader(&bus.connect()?)?;
		r.call::<_, _, ()>("Claim", &("",))?;
		let done = r.call::<_, _, ()>("DeleteEnrolledFingers2", &());
		let _ = r.call::<_, _, ()>("Release", &());
		done
	}

	/// Claims the reader, starts something, and hands over what it says until `each` is done with it.
	pub fn watch(
		start: &'static str,
		finger: String,
		signal: &'static str,
		stages: bool,
		mut each: impl FnMut(&str, bool, i32) -> bool + Send + 'static,
		failed: impl FnOnce(String) + Send + 'static,
	) -> Job {
		let slot = Arc::new(Mutex::new(None));
		let (mine, bus) = (Arc::downgrade(&slot), bus::here());
		std::thread::spawn(move || {
			let go = || -> zbus::Result<()> {
				let b = bus.connect()?;
				match mine.upgrade() {
					Some(s) => *s.lock().unwrap_or_else(|e| e.into_inner()) = Some(b.clone()),
					None => return Ok(()), // stopped already
				}
				let r = reader(&b)?;
				let said = r.receive_signal(signal)?;
				r.call::<_, _, ()>("Claim", &("",))?;
				let n = if stages {
					r.get_property("num-enroll-stages").unwrap_or(1)
				} else {
					1
				};
				r.call::<_, _, ()>(start, &(finger,))?;
				for s in said {
					let (result, done): (String, bool) = s.body().deserialize()?;
					if each(&result, done, n) {
						break;
					}
				}
				let _ = r.call::<_, _, ()>(if stages { "EnrollStop" } else { "VerifyStop" }, &());
				let _ = r.call::<_, _, ()>("Release", &());
				Ok(())
			};
			if let Err(e) = go() {
				failed(match e {
					zbus::Error::MethodError(_, Some(text), _) => text,
					_ => "The reader doesn't answer".into(),
				});
			}
		});
		Job(slot)
	}
}

#[cfg(not(target_os = "linux"))]
pub struct Job;
#[cfg(not(target_os = "linux"))]
pub fn known(_: &Bus) -> Option<Vec<String>> {
	None
}
#[cfg(not(target_os = "linux"))]
fn forget(_: &Bus) -> Result<(), String> {
	Ok(())
}
#[cfg(not(target_os = "linux"))]
fn watch(
	_: &'static str,
	_: String,
	_: &'static str,
	_: bool,
	_: impl FnMut(&str, bool, i32) -> bool + Send + 'static,
	failed: impl FnOnce(String) + Send + 'static,
) -> Job {
	failed("There is no reader".into());
	Job
}

/// Waits for a finger. `told` hears of every try; after `Match`, `No` or `Off` it is over.
pub fn verify(told: impl Fn(Verdict) + Send + Clone + 'static) -> Job {
	let off = told.clone();
	let each = move |result: &str, done: bool, _: i32| {
		told(match result {
			"verify-match" => Verdict::Match,
			"verify-no-match" => Verdict::No,
			"verify-disconnected" | "verify-unknown-error" => Verdict::Off,
			r => Verdict::Retry(explain(r).into()),
		});
		done
	};
	watch(
		"VerifyStart",
		"any".into(),
		"VerifyStatus",
		false,
		each,
		move |_| off(Verdict::Off),
	)
}

/// The part of Settings about it.
#[derive(Default)]
pub struct Fingers {
	known: Option<Vec<String>>,
	adding: Option<(Job, Arc<Mutex<Progress>>)>,
	note: String,
	sure: bool,
}
pub struct Told(Option<Vec<String>>);

/// A reader knows each finger by one of these names. A second one with the same name would replace the first.
const NAMES: [&str; 10] = [
	"right-index-finger",
	"left-index-finger",
	"right-thumb",
	"left-thumb",
	"right-middle-finger",
	"left-middle-finger",
	"right-ring-finger",
	"left-ring-finger",
	"right-little-finger",
	"left-little-finger",
];

impl Fingers {
	pub fn look(&mut self, cx: &mut Cx) {
		let bus = bus::here();
		cx.work(move || Told(known(&bus)));
	}
	pub fn busy(&self) -> bool {
		self.adding.is_some()
	}
	pub fn stop(&mut self) {
		self.adding = None;
	}
	pub fn view(&self, body: &mut Vec<Item>, kind: u16) {
		let Some(n) = self.known.as_ref().map(Vec::len) else {
			return;
		};
		body.push(Item::Head("Fingerprints".into()));
		if let Some((_, p)) = &self.adding {
			let p = p.lock().map(|p| p.clone()).unwrap_or_default();
			body.push(Item::text(if p.hint.is_empty() {
				"Touch the reader, lift your finger, and again".into()
			} else {
				p.hint
			}));
			body.push(Item::Meter(p.part));
			body.push(Item::row("close", "Stop", "", (kind, 2)));
		} else {
			let sub = match n {
				0 => "None yet".into(),
				1 => "One is known".into(),
				n => format!("{n} are known"),
			};
			if self.free().is_some() {
				body.push(Item::row("fingerprint", "Add a finger", sub, (kind, 0)));
			} else {
				body.push(Item::text(sub));
			}
			if n > 0 {
				body.push(Item::row(
					"delete",
					if self.sure {
						"Tap again to remove them all"
					} else {
						"Remove all"
					},
					"",
					(kind, 1),
				));
			}
			if !self.note.is_empty() {
				body.push(Item::text(self.note.clone()));
			}
		}
	}
	/// The name for the next finger.
	fn free(&self) -> Option<&'static str> {
		let taken = |n: &str| self.known.iter().flatten().any(|k| k == n);
		NAMES.into_iter().find(|n| !taken(n))
	}
	pub fn tap(&mut self, n: i64, cx: &mut Cx) {
		match n {
			0 => {
				let Some(name) = self.free() else { return };
				self.note.clear();
				let p = Arc::new(Mutex::new(Progress::default()));
				let (a, b) = (p.clone(), p.clone());
				let mut passed = 0;
				let each = move |r: &str, done: bool, stages: i32| {
					passed += (r == "enroll-stage-passed") as i32;
					let good = r == "enroll-completed";
					if let Ok(mut p) = a.lock() {
						*p = Progress {
							part: if good {
								1.0
							} else {
								(passed as f32 / stages.max(1) as f32).min(0.95)
							},
							done,
							hint: if good || r == "enroll-stage-passed" {
								String::new()
							} else {
								explain(r).into()
							},
						};
					}
					done
				};
				let failed = move |e| {
					drop(b.lock().map(|mut p| {
						*p = Progress {
							part: 0.0,
							done: true,
							hint: e,
						}
					}))
				};
				self.adding = Some((
					watch(
						"EnrollStart",
						name.into(),
						"EnrollStatus",
						true,
						each,
						failed,
					),
					p,
				));
			}
			1 if self.sure => {
				self.sure = false;
				let bus = bus::here();
				cx.work(move || {
					if let Err(e) = forget(&bus) {
						eprintln!("fingerprints: {e}");
					}
					Told(known(&bus))
				});
			}
			1 => self.sure = true,
			_ => self.stop(),
		}
	}
	pub fn beat(&mut self, cx: &mut Cx) {
		let Some(p) = self
			.adding
			.as_ref()
			.and_then(|a| a.1.lock().ok().map(|p| p.clone()))
		else {
			return;
		};
		if p.done {
			self.note = if p.part >= 1.0 {
				"The finger was added".into()
			} else {
				p.hint
			};
			self.adding = None;
			self.look(cx);
		}
	}
	pub fn told(&mut self, t: Told, _: &mut Cx) {
		self.known = t.0;
	}
}
