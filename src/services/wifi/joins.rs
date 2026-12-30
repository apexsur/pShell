// SPDX-License-Identifier: AGPL-3.0-or-later
//! Joining and forgetting networks, with a NetworkManager that is made up here and answers over D-Bus as the real one.

use super::linux::{forget, join, look, password};
use super::*;
use crate::services::bus::pretend::plug;
use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, MutexGuard};
use zbus::ObjectServer;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

const ROOT: &str = "/org/freedesktop/NetworkManager";
pub const PSK: [u32; 3] = [1, 0, 0x188];
const SAE: [u32; 3] = [1, 0, 0x488];
pub const OPEN: [u32; 3] = [0, 0, 0];

type Part = HashMap<String, OwnedValue>;
type Settings = HashMap<String, Part>;

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.NetworkManager")]
enum Wrong {
	#[zbus(error)]
	ZBus(zbus::Error),
	PermissionDenied(String),
	UnknownConnection(String),
}

/// What there is on the air and in the settings.
#[derive(Default)]
pub struct Air {
	/// Name, flags and strength of each access point.
	pub points: Vec<(Vec<u8>, [u32; 3], u8)>,
	pub active: Option<usize>,
	pub saved: BTreeMap<u32, Settings>,
	/// The password that all of them take.
	pub right: String,
	/// Only what belongs to one user may be saved, or nothing at all.
	pub only_own: bool,
	pub locked: bool,
	pub scans: usize,
	/// How often somebody tried to connect.
	pub tries: u32,
	pub next: u32,
	pub no_radio: bool,
}
pub type Shared = Arc<Mutex<Air>>;
pub fn hold(s: &Shared) -> MutexGuard<'_, Air> {
	s.lock().unwrap_or_else(|e| e.into_inner())
}
fn path(what: &str, n: impl std::fmt::Display) -> OwnedObjectPath {
	OwnedObjectPath::try_from(format!("{ROOT}/{what}/{n}")).unwrap()
}
fn number(p: &ObjectPath<'_>) -> usize {
	let n = p.rsplit('/').next().unwrap();
	n.parse().unwrap()
}
fn own(v: impl Into<Value<'static>>) -> OwnedValue {
	v.into().try_into().unwrap()
}
fn text(c: &Settings, part: &str, key: &str) -> Option<String> {
	String::try_from(c.get(part)?.get(key)?.clone()).ok()
}

struct Manager(Shared);
impl Manager {
	/// It goes on for a moment, and then works or doesn't.
	async fn connect(&self, n: u32, point: usize, server: &ObjectServer) -> OwnedObjectPath {
		let (id, ends) = {
			let mut air = hold(&self.0);
			air.tries += 1;
			let given = text(&air.saved[&n], "802-11-wireless-security", "psk");
			let good = air.points[point].1 == OPEN && air.right != "nobody"
				|| given.as_ref() == Some(&air.right);
			if good {
				air.active = Some(point);
				let c = air.saved.get_mut(&n).unwrap();
				let c = c.get_mut("connection").unwrap();
				c.insert("timestamp".into(), own(2_000_000_000u64));
			}
			(air.tries, if good { 2 } else { 4 })
		};
		let p = path("ActiveConnection", id);
		let looks = Mutex::new(0);
		server.at(&p, Active { looks, ends }).await.unwrap();
		p
	}
	fn refused(&self, c: Option<&Settings>) -> Result<(), Wrong> {
		let air = hold(&self.0);
		let whose = c.is_none_or(|c| c["connection"].contains_key("permissions"));
		if air.locked || air.only_own && !whose {
			return Err(Wrong::PermissionDenied("Not authorized".into()));
		}
		Ok(())
	}
}
#[zbus::interface(name = "org.freedesktop.NetworkManager")]
impl Manager {
	fn get_devices(&self) -> Vec<OwnedObjectPath> {
		let radio = !hold(&self.0).no_radio;
		let all = [Some(1), radio.then_some(2)];
		all.into_iter()
			.flatten()
			.map(|n| path("Devices", n))
			.collect()
	}
	async fn activate_connection(
		&self,
		c: ObjectPath<'_>,
		_device: ObjectPath<'_>,
		point: ObjectPath<'_>,
		#[zbus(object_server)] server: &ObjectServer,
	) -> Result<OwnedObjectPath, Wrong> {
		self.refused(None)?;
		if number(&point) >= hold(&self.0).points.len() {
			return Err(Wrong::UnknownConnection("No access point".into()));
		}
		Ok(self
			.connect(number(&c) as u32, number(&point), server)
			.await)
	}
	async fn add_and_activate_connection(
		&self,
		c: Settings,
		_device: ObjectPath<'_>,
		point: ObjectPath<'_>,
		#[zbus(object_server)] server: &ObjectServer,
	) -> Result<(OwnedObjectPath, OwnedObjectPath), Wrong> {
		self.refused(Some(&c))?;
		if number(&point) >= hold(&self.0).points.len() {
			return Err(Wrong::UnknownConnection("No access point".into()));
		}
		let n = save(&self.0, c);
		let p = path("Settings", n);
		server.at(&p, Saved(self.0.clone(), n)).await?;
		let active = self.connect(n, number(&point), server).await;
		Ok((p, active))
	}
}
fn save(s: &Shared, c: Settings) -> u32 {
	let mut air = hold(s);
	air.next += 1;
	let n = air.next;
	air.saved.insert(n, c);
	n
}

struct List(Shared);
#[zbus::interface(name = "org.freedesktop.NetworkManager.Settings")]
impl List {
	fn list_connections(&self) -> Vec<OwnedObjectPath> {
		let air = hold(&self.0);
		air.saved.keys().map(|n| path("Settings", n)).collect()
	}
}
struct Saved(Shared, u32);
#[zbus::interface(name = "org.freedesktop.NetworkManager.Settings.Connection")]
impl Saved {
	/// Without the password, as the real one.
	fn get_settings(&self) -> Result<Settings, Wrong> {
		let air = hold(&self.0);
		let gone = || Wrong::UnknownConnection("gone".into());
		let mut c = air.saved.get(&self.1).ok_or_else(gone)?.clone();
		if let Some(s) = c.get_mut("802-11-wireless-security") {
			s.remove("psk");
		}
		Ok(c)
	}
	fn get_secrets(&self, part: &str) -> Result<Settings, Wrong> {
		let air = hold(&self.0);
		if air.locked {
			return Err(Wrong::PermissionDenied("Not authorized".into()));
		}
		let mut s = air.saved[&self.1].get(part).cloned().unwrap_or_default();
		s.retain(|k, _| k == "psk");
		Ok(HashMap::from([(part.to_owned(), s)]))
	}
	fn delete(&self) -> Result<(), Wrong> {
		let mut air = hold(&self.0);
		if air.locked {
			return Err(Wrong::PermissionDenied("Not authorized".into()));
		}
		air.saved.remove(&self.1);
		Ok(())
	}
}
struct Active {
	looks: Mutex<u32>,
	ends: u32,
}
#[zbus::interface(name = "org.freedesktop.NetworkManager.Connection.Active")]
impl Active {
	#[zbus(property)]
	fn state(&self) -> u32 {
		let mut n = self.looks.lock().unwrap();
		*n += 1;
		if *n < 3 { 1 } else { self.ends }
	}
}
struct Device(u32);
#[zbus::interface(name = "org.freedesktop.NetworkManager.Device")]
impl Device {
	#[zbus(property)]
	fn device_type(&self) -> u32 {
		self.0
	}
}
struct Wireless(Shared);
#[zbus::interface(name = "org.freedesktop.NetworkManager.Device.Wireless")]
impl Wireless {
	fn request_scan(&self, _how: Part) -> Result<(), Wrong> {
		hold(&self.0).scans += 1;
		// It has just done so. Nobody has to know.
		Err(Wrong::PermissionDenied("too soon".into()))
	}
	fn get_all_access_points(&self) -> Vec<OwnedObjectPath> {
		let n = hold(&self.0).points.len();
		// One went out of range meanwhile.
		(0..n)
			.chain([999])
			.map(|n| path("AccessPoint", n))
			.collect()
	}
	#[zbus(property)]
	fn active_access_point(&self) -> OwnedObjectPath {
		let n = hold(&self.0).active;
		n.map_or_else(
			|| ObjectPath::try_from("/").unwrap().into(),
			|n| path("AccessPoint", n),
		)
	}
}
struct Point(Shared, usize);
#[zbus::interface(name = "org.freedesktop.NetworkManager.AccessPoint")]
impl Point {
	#[zbus(property)]
	fn ssid(&self) -> Vec<u8> {
		hold(&self.0).points[self.1].0.clone()
	}
	#[zbus(property)]
	fn flags(&self) -> u32 {
		hold(&self.0).points[self.1].1[0]
	}
	#[zbus(property)]
	fn wpa_flags(&self) -> u32 {
		hold(&self.0).points[self.1].1[1]
	}
	#[zbus(property)]
	fn rsn_flags(&self) -> u32 {
		hold(&self.0).points[self.1].1[2]
	}
	#[zbus(property)]
	fn strength(&self) -> u8 {
		hold(&self.0).points[self.1].2
	}
}

/// A device with these around, and with these passwords saved for some of them, the newest last.
pub fn air(points: &[(&str, [u32; 3], u8)], saved: &[(&str, &str)]) -> Shared {
	let s = Shared::default();
	{
		let mut air = hold(&s);
		air.points = points.iter().map(|p| (p.0.into(), p.1, p.2)).collect();
		air.right = "correct horse".into();
	}
	for (n, (name, psk)) in saved.iter().enumerate() {
		let c = HashMap::from([
			("id".into(), own((*name).to_owned())),
			("timestamp".into(), own(1_000_000_000u64 + n as u64)),
		]);
		let w = HashMap::from([("ssid".into(), own(name.as_bytes().to_vec()))]);
		let k = HashMap::from([("psk".into(), own((*psk).to_owned()))]);
		let all = [
			("connection", c),
			("802-11-wireless", w),
			("802-11-wireless-security", k),
		];
		save(
			&s,
			all.into_iter().map(|(k, v)| (k.to_owned(), v)).collect(),
		);
	}
	let shared = s.clone();
	plug(move |mut b| {
		let s = || shared.clone();
		b = b
			.serve_at(ROOT, Manager(s()))?
			.serve_at(format!("{ROOT}/Settings"), List(s()))?
			.serve_at(path("Devices", 1), Device(1))?
			.serve_at(path("Devices", 2), Device(2))?
			.serve_at(path("Devices", 2), Wireless(s()))?;
		let (points, saved) = {
			let air = hold(&shared);
			(
				air.points.len(),
				air.saved.keys().copied().collect::<Vec<_>>(),
			)
		};
		for n in 0..points {
			b = b.serve_at(path("AccessPoint", n), Point(s(), n))?;
		}
		for n in saved {
			b = b.serve_at(path("Settings", n), Saved(s(), n))?;
		}
		Ok(b)
	});
	s
}
fn net(name: &str) -> Net {
	let all = look(false).expect("no radio").into_iter();
	let mut all = all.filter(|n| n.name() == name);
	all.next().unwrap_or_else(|| panic!("no {name}"))
}
/// The passwords that are saved for this one.
fn kept(s: &Shared, name: &str) -> Vec<String> {
	let air = hold(s);
	let of = |c: &&Settings| c["802-11-wireless"]["ssid"] == own(name.as_bytes().to_vec());
	let all = air.saved.values().filter(of);
	all.map(|c| text(c, "802-11-wireless-security", "psk").unwrap_or_default())
		.collect()
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn every_network_is_there_once_and_the_best_first() {
	let s = air(
		&[
			("Far", PSK, 10),
			("Café", OPEN, 60),
			("Home", PSK, 30),
			("Home", PSK, 90),
			("", PSK, 99),
		],
		&[("Home", "correct horse")],
	);
	let of = |n: &Net| (n.name(), n.bars(), n.known, n.active);
	let all: Vec<_> = look(true).unwrap().iter().map(of).collect();
	assert_eq!(
		all,
		[
			("Home".into(), 4, true, false),
			("Café".into(), 3, false, false),
			("Far".into(), 1, false, false)
		]
	);
	assert_eq!(hold(&s).scans, 1);
	// The one in use is the one that counts, also when another is stronger.
	hold(&s).active = Some(2);
	assert_eq!(of(&look(false).unwrap()[0]), ("Home".into(), 2, true, true));
	assert_eq!(hold(&s).scans, 1);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_new_network_is_joined_and_kept() {
	for (kind, name) in [(PSK, "wpa-psk"), (SAE, "sae")] {
		let s = air(&[("Home", kind, 90)], &[]);
		assert_eq!(join(&net("Home"), "correct horse"), Ok(()));
		assert_eq!(kept(&s, "Home"), ["correct horse"]);
		let c = hold(&s).saved[&1].clone();
		assert_eq!(
			text(&c, "802-11-wireless-security", "key-mgmt").unwrap(),
			name
		);
		assert_eq!(text(&c, "connection", "type").unwrap(), "802-11-wireless");
		assert!(
			!c["connection"].contains_key("permissions"),
			"for everybody"
		);
		let n = net("Home");
		assert!(n.active && n.known);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_wrong_password_isnt_kept() {
	let s = air(&[("Home", PSK, 90)], &[]);
	let r = join(&net("Home"), "wrong horse");
	assert_eq!(r.unwrap_err(), "Couldn't connect. Check the password");
	assert_eq!(kept(&s, "Home"), [""; 0]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn an_open_network_needs_none() {
	let s = air(&[("Café", OPEN, 90)], &[]);
	assert_eq!(join(&net("Café"), ""), Ok(()));
	assert!(!hold(&s).saved[&1].contains_key("802-11-wireless-security"));
	assert_eq!(password(&net("Café")), Ok(String::new()));
	hold(&s).right = "nobody".into();
	let s = air(&[("Café", OPEN, 90)], &[]);
	hold(&s).right = "nobody".into();
	assert_eq!(join(&net("Café"), "").unwrap_err(), "Couldn't connect");
	assert!(hold(&s).saved.is_empty());
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_known_network_uses_what_is_saved() {
	let s = air(&[("Home", PSK, 90)], &[("Home", "correct horse")]);
	assert_eq!(join(&net("Home"), ""), Ok(()));
	assert_eq!(kept(&s, "Home").len(), 1);
	// It fails, and stays saved: perhaps the other side is only broken today.
	hold(&s).right = "changed".into();
	assert!(join(&net("Home"), "").is_err());
	assert_eq!(kept(&s, "Home").len(), 1);
}

/// The router got another password. The old one stays saved beside it, and must not get in the way.
#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn the_password_that_worked_last_is_the_one() {
	// NetworkManager lists them in no order.
	let all = ["one", "two", "three"];
	for (n, right) in (1..).zip(all) {
		let s = air(&[("Home", PSK, 90)], &all.map(|p| ("Home", p)));
		{
			let mut air = hold(&s);
			air.right = right.into();
			let c = air.saved.get_mut(&n).unwrap().get_mut("connection");
			c.unwrap().insert("timestamp".into(), own(1_500_000_000u64));
		}
		assert_eq!(password(&net("Home")).as_deref(), Ok(right));
		assert_eq!(join(&net("Home"), ""), Ok(()), "{right}");
	}
	let s = air(&[("Home", PSK, 90)], &[("Home", "old")]);
	assert_eq!(join(&net("Home"), "correct horse"), Ok(()));
	assert_eq!(password(&net("Home")).as_deref(), Ok("correct horse"));
	assert_eq!(hold(&s).tries, 1);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_forgotten_network_is_gone_altogether() {
	let saved = [("Home", "old"), ("Home", "correct horse"), ("Work", "x")];
	let s = air(&[("Home", PSK, 90), ("Work", PSK, 50)], &saved);
	assert_eq!(forget(&net("Home")), Ok(()));
	assert_eq!(kept(&s, "Home"), [""; 0]);
	assert!(!net("Home").known && net("Work").known);
	assert!(password(&net("Home")).unwrap_err().contains("any more"));
	// Once more does no harm.
	assert_eq!(forget(&net("Home")), Ok(()));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn who_may_not_change_networks_is_told() {
	let s = air(&[("Home", PSK, 90)], &[]);
	hold(&s).only_own = true;
	// One of their own they may have.
	assert_eq!(join(&net("Home"), "correct horse"), Ok(()));
	assert!(hold(&s).saved[&1]["connection"].contains_key("permissions"));
	hold(&s).locked = true;
	let no = "You may not change networks";
	assert_eq!(join(&net("Home"), "other").unwrap_err(), no);
	assert_eq!(join(&net("Home"), "").unwrap_err(), no);
	assert_eq!(forget(&net("Home")).unwrap_err(), no);
	let r = password(&net("Home"));
	assert_eq!(r.unwrap_err(), "You may not read this password");
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_network_that_went_away() {
	air(&[("Home", PSK, 90)], &[]);
	let mut n = net("Home");
	n.path = path("AccessPoint", 77).to_string();
	let r = join(&n, "correct horse");
	assert_eq!(r.unwrap_err(), "That network is out of range");
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn without_networkmanager_or_a_radio_there_is_none() {
	let n = Net {
		raw: b"Home".to_vec(),
		kind: Kind::Psk,
		strength: 50,
		active: false,
		known: false,
		path: "/".into(),
	};
	assert_eq!(look(true), None);
	assert_eq!(join(&n, "x").unwrap_err(), "Wi-Fi is not available");
	assert_eq!(password(&n).unwrap_err(), "Wi-Fi is not available");
	assert_eq!(forget(&n).unwrap_err(), "Wi-Fi is not available");
	let s = air(&[], &[]);
	assert_eq!(look(false), Some(vec![]));
	hold(&s).no_radio = true;
	assert_eq!(look(false), None);
	assert_eq!(join(&n, "x").unwrap_err(), "Wi-Fi is not available");
}
