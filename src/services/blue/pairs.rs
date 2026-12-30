// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pairing and connecting, with a BlueZ that is made up here and answers over D-Bus as the real one.

use super::linux::{forget, join, leave, look, rest};
use super::*;
use crate::services::bus::pretend::{here, plug};
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const AGENT: &str = "org.bluez.Agent1";
pub const FIRST: &str = "/org/bluez/hci0";
pub const SECOND: &str = "/org/bluez/hci1";
type Part = HashMap<String, OwnedValue>;

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum Wrong {
	#[zbus(error)]
	ZBus(zbus::Error),
	AlreadyExists(String),
	AuthenticationFailed(String),
	DoesNotExist(String),
	Failed(String),
	NotReady(String),
}

/// What a device asks when it is paired.
#[derive(Clone, Copy, Default, PartialEq)]
pub enum Asks {
	#[default]
	Nothing,
	/// The old way: four digits that never change.
	Pin,
	/// Is this the same number on both?
	Same(u32),
	/// Type this on the keyboard. It is typed at once.
	Typed(u32),
}
#[derive(Clone, Default)]
pub struct Dev {
	pub name: &'static str,
	pub icon: &'static str,
	pub paired: bool,
	pub connected: bool,
	pub trusted: bool,
	pub near: bool,
	pub battery: Option<u8>,
	pub uuids: Vec<&'static str>,
	pub asks: Asks,
	/// It refuses to connect.
	pub busy: bool,
}
#[derive(Default)]
pub struct Room {
	/// Each radio, and whether it is on and searches.
	pub radios: BTreeMap<&'static str, (bool, bool)>,
	pub devices: BTreeMap<String, Dev>,
	/// Which PIN the agent gave.
	pub pin: String,
	pub agent: String,
	pub cancelled: usize,
}
pub type Shared = Arc<Mutex<Room>>;
pub fn hold(s: &Shared) -> MutexGuard<'_, Room> {
	s.lock().unwrap_or_else(|e| e.into_inner())
}
fn own(v: impl Into<Value<'static>>) -> OwnedValue {
	v.into().try_into().unwrap()
}

struct Root(Shared);
#[zbus::interface(name = "org.freedesktop.DBus.ObjectManager")]
impl Root {
	fn get_managed_objects(&self) -> HashMap<OwnedObjectPath, HashMap<String, Part>> {
		let room = hold(&self.0);
		let part = |all: Vec<(&str, OwnedValue)>| -> Part {
			all.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
		};
		let radios = room.radios.iter().map(|(p, (on, searches))| {
			let a = part(vec![("Powered", own(*on)), ("Discovering", own(*searches))]);
			(
				(*p).to_owned(),
				HashMap::from([("org.bluez.Adapter1".to_owned(), a)]),
			)
		});
		let devices = room.devices.iter().map(|(p, d)| {
			let uuids: Vec<String> = d.uuids.iter().map(|u| (*u).to_owned()).collect();
			let mut all = vec![
				("Alias", own(d.name)),
				("Paired", own(d.paired)),
				("Connected", own(d.connected)),
				("UUIDs", own(uuids)),
			];
			if !d.icon.is_empty() {
				all.push(("Icon", own(d.icon)));
			}
			if d.near {
				all.push(("RSSI", own(-60i16)));
			}
			let mut i = HashMap::from([("org.bluez.Device1".to_owned(), part(all))]);
			if let Some(n) = d.battery {
				i.insert(
					"org.bluez.Battery1".into(),
					part(vec![("Percentage", own(n))]),
				);
			}
			(p.clone(), i)
		});
		let all = radios.chain(devices);
		all.map(|(p, i)| (OwnedObjectPath::try_from(p).unwrap(), i))
			.collect()
	}
}
struct Agents(Shared);
#[zbus::interface(name = "org.bluez.AgentManager1")]
impl Agents {
	fn register_agent(&self, agent: ObjectPath<'_>, _can: &str) {
		hold(&self.0).agent = agent.to_string();
	}
}
struct Radio(Shared, &'static str);
#[zbus::interface(name = "org.bluez.Adapter1")]
impl Radio {
	fn start_discovery(&self) {
		hold(&self.0).radios.get_mut(self.1).unwrap().1 = true;
	}
	fn stop_discovery(&self) {
		hold(&self.0).radios.get_mut(self.1).unwrap().1 = false;
	}
	fn remove_device(&self, d: ObjectPath<'_>) -> Result<(), Wrong> {
		let mine = d.starts_with(self.1);
		let gone = hold(&self.0).devices.remove(d.as_str()).filter(|_| mine);
		gone.map(drop)
			.ok_or(Wrong::DoesNotExist("Does Not Exist".into()))
	}
}
struct Thing(Shared, String);
impl Thing {
	fn with<T>(&self, f: impl FnOnce(&mut Dev) -> T) -> Result<T, Wrong> {
		let mut room = hold(&self.0);
		let d = room.devices.get_mut(&self.1);
		Ok(f(d.ok_or(Wrong::DoesNotExist("gone".into()))?))
	}
}
#[zbus::interface(name = "org.bluez.Device1")]
impl Thing {
	/// Asks the agent of whoever wants to pair, on their connection.
	async fn pair(&self, #[zbus(connection)] c: &zbus::Connection) -> Result<(), Wrong> {
		let (asks, paired) = self.with(|d| (d.asks, d.paired))?;
		if paired {
			return Err(Wrong::AlreadyExists("Already Exists".into()));
		}
		let me = ObjectPath::try_from(self.1.as_str()).unwrap();
		let agent = hold(&self.0).agent.clone();
		let agent = agent.as_str();
		let no = |_| Wrong::AuthenticationFailed("Authentication Failed".into());
		match asks {
			Asks::Nothing => {}
			Asks::Pin => {
				let what = "RequestPinCode";
				let r = c
					.call_method(None::<()>, agent, Some(AGENT), what, &(me,))
					.await;
				let pin: String = r.map_err(no)?.body().deserialize()?;
				hold(&self.0).pin = pin;
			}
			Asks::Same(n) => {
				let what = "RequestConfirmation";
				let r = c
					.call_method(None::<()>, agent, Some(AGENT), what, &(me, n))
					.await;
				r.map_err(no)?;
			}
			Asks::Typed(n) => {
				let what = "DisplayPasskey";
				let with = (me, n, 0u16);
				let r = c
					.call_method(None::<()>, agent, Some(AGENT), what, &with)
					.await;
				r.map_err(no)?;
			}
		}
		self.with(|d| d.paired = true)
	}
	fn cancel_pairing(&self) {
		hold(&self.0).cancelled += 1;
	}
	fn connect(&self) -> Result<(), Wrong> {
		if hold(&self.0).radios.values().all(|r| !r.0) {
			return Err(Wrong::NotReady("Resource Not Ready".into()));
		}
		self.with(|d| {
			if d.busy {
				return Err(Wrong::Failed("br-connection-busy".into()));
			}
			d.connected = true;
			Ok(())
		})?
	}
	fn disconnect(&self) -> Result<(), Wrong> {
		self.with(|d| d.connected = false)
	}
	#[zbus(property)]
	fn trusted(&self) -> bool {
		self.with(|d| d.trusted).unwrap_or(false)
	}
	#[zbus(property)]
	fn set_trusted(&self, on: bool) {
		let _ = self.with(|d| d.trusted = on);
	}
}

/// A room with one radio that is on, and with these around: which radio hears them, and what they are.
pub fn room(devices: &[(&str, Dev)]) -> Shared {
	let s = Shared::default();
	{
		let mut room = hold(&s);
		room.radios.insert(FIRST, (true, false));
		let of = |(n, (radio, d)): (usize, &(&str, Dev))| (format!("{radio}/dev_{n}"), d.clone());
		room.devices = devices.iter().enumerate().map(of).collect();
	}
	let shared = s.clone();
	plug(move |b| {
		let s = || shared.clone();
		let mut b = b
			.serve_at("/", Root(s()))?
			.serve_at("/org/bluez", Agents(s()))?
			.serve_at(FIRST, Radio(s(), FIRST))?
			.serve_at(SECOND, Radio(s(), SECOND))?;
		for p in hold(&shared).devices.keys() {
			b = b.serve_at(p.clone(), Thing(s(), p.clone()))?;
		}
		Ok(b)
	});
	s
}
pub fn buds() -> Dev {
	Dev {
		name: "Buds",
		icon: "audio-headset",
		near: true,
		..Default::default()
	}
}
fn gadget(name: &str) -> Gadget {
	let all = look(false).expect("no radio");
	let names: Vec<_> = all.iter().map(|g| g.name.clone()).collect();
	let mut all = all.into_iter().filter(|g| g.name == name);
	all.next()
		.unwrap_or_else(|| panic!("no {name}, only {names:?}"))
}
/// Pairs and connects on a thread, as the shell does, and gives the question meanwhile.
fn asked(g: Gadget, then: impl FnOnce((String, bool))) -> Result<(), String> {
	let bus = here();
	let t = std::thread::spawn(move || {
		bus.stay();
		join(&g)
	});
	let since = Instant::now();
	let q = loop {
		if let Some(q) = question() {
			break q;
		}
		assert!(!t.is_finished(), "nobody was asked: {:?}", t.join());
		assert!(since.elapsed().as_secs() < 60, "nobody was asked");
		std::thread::sleep(Duration::from_millis(2));
	};
	then(q);
	t.join().unwrap()
}
/// There is one question at a time in the whole program, so tests with one take turns.
pub fn turn() -> MutexGuard<'static, ()> {
	static ONE: Mutex<()> = Mutex::new(());
	ONE.lock().unwrap_or_else(|e| e.into_inner())
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn what_is_around_and_what_it_is() {
	let s = room(&[
		(FIRST, buds()),
		(
			FIRST,
			Dev {
				name: "Speaker",
				uuids: vec!["0000110b-0000-1000-8000-00805f9b34fb"],
				paired: true,
				connected: true,
				battery: Some(80),
				..Default::default()
			},
		),
		(
			FIRST,
			Dev {
				name: "Gone",
				..Default::default()
			},
		),
	]);
	let all = look(false).unwrap();
	let of = |g: &Gadget| (g.name.clone(), g.glyph, g.state(), g.sound);
	assert_eq!(
		all.iter().map(of).collect::<Vec<_>>(),
		[
			(
				"Speaker".into(),
				"bluetooth",
				"Connected, battery 80%".into(),
				true
			),
			("Buds".into(), "headphones", String::new(), true)
		]
	);
	// It searches only when asked to, and stops again.
	assert!(!hold(&s).radios[FIRST].1);
	look(true);
	assert!(hold(&s).radios[FIRST].1);
	rest();
	assert!(!hold(&s).radios[FIRST].1);
	// Not with a radio that is off.
	hold(&s).radios.insert(FIRST, (false, false));
	look(true);
	assert!(!hold(&s).radios[FIRST].1);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_new_one_is_paired_and_connected() {
	let _turn = turn();
	for asks in [Asks::Nothing, Asks::Pin] {
		let s = room(&[(FIRST, Dev { asks, ..buds() })]);
		assert_eq!(join(&gadget("Buds")), Ok(()));
		let g = gadget("Buds");
		assert!(g.paired && g.connected);
		let room = hold(&s);
		assert!(room.devices.values().all(|d| d.trusted), "it comes back");
		assert_eq!(room.pin, if asks == Asks::Pin { "0000" } else { "" });
		assert_eq!(question(), None);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_number_is_compared_before_pairing() {
	let _turn = turn();
	let phone = Dev {
		name: "Phone",
		icon: "phone",
		near: true,
		asks: Asks::Same(1234),
		..Default::default()
	};
	room(&[(FIRST, phone)]);
	let r = asked(gadget("Phone"), |q| {
		assert_eq!(q, ("001234".into(), true));
		answer(false);
	});
	let no = "The other device didn't agree, or the code was wrong";
	assert_eq!(r.unwrap_err(), no);
	assert!(!gadget("Phone").paired);
	assert_eq!(question(), None);
	let r = asked(gadget("Phone"), |_| answer(true));
	assert_eq!(r, Ok(()));
	assert!(gadget("Phone").connected);
	assert_eq!(question(), None);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_code_to_type_is_shown_and_goes_away() {
	let _turn = turn();
	let keys = Dev {
		name: "Keys",
		icon: "input-keyboard",
		near: true,
		asks: Asks::Typed(42),
		..Default::default()
	};
	room(&[(FIRST, keys)]);
	assert_eq!(join(&gadget("Keys")), Ok(()));
	// The code is of no use any more.
	assert_eq!(question(), None);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_known_one_is_only_connected() {
	let s = room(&[(
		FIRST,
		Dev {
			paired: true,
			// It would ask if it were paired again.
			asks: Asks::Same(1),
			..buds()
		},
	)]);
	assert_eq!(join(&gadget("Buds")), Ok(()));
	assert_eq!(leave(&gadget("Buds")), Ok(()));
	let g = gadget("Buds");
	assert!(g.paired && !g.connected);
	hold(&s).devices.values_mut().for_each(|d| d.busy = true);
	let r = join(&gadget("Buds"));
	assert_eq!(
		r.unwrap_err(),
		"Couldn't connect. Is it on, near and ready to pair?"
	);
	hold(&s).radios.insert(FIRST, (false, false));
	assert_eq!(
		join(&gadget("Buds")).unwrap_err(),
		"Turn Bluetooth on first"
	);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_forgotten_one_is_gone() {
	let known = Dev {
		paired: true,
		..buds()
	};
	let s = room(&[(FIRST, known)]);
	let g = gadget("Buds");
	assert_eq!(forget(&g), Ok(()));
	assert_eq!(look(false), Some(vec![]));
	assert!(hold(&s).devices.is_empty());
	assert_eq!(forget(&g).unwrap_err(), "It is out of range");
}

/// The laptop has its own radio, and somebody put in a better one.
#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_second_radio_works_as_the_first() {
	let known = Dev {
		paired: true,
		..buds()
	};
	let s = room(&[(SECOND, known)]);
	// The first is switched off, or can't be used.
	hold(&s).radios.insert(FIRST, (false, false));
	hold(&s).radios.insert(SECOND, (true, false));
	look(true);
	assert!(
		hold(&s).radios[SECOND].1,
		"it searches with the one that is on"
	);
	rest();
	assert!(!hold(&s).radios[SECOND].1);
	assert_eq!(forget(&gadget("Buds")), Ok(()));
	assert!(hold(&s).devices.is_empty());
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn without_bluez_or_a_radio_there_is_nothing() {
	assert_eq!(look(true), None);
	rest();
	let g = Gadget {
		path: format!("{FIRST}/dev_0"),
		paired: true,
		..Default::default()
	};
	assert!(join(&g).is_err() && leave(&g).is_err() && forget(&g).is_err());
	let s = room(&[]);
	assert_eq!(look(false), Some(vec![]));
	hold(&s).radios.clear();
	assert_eq!(look(true), None);
}
