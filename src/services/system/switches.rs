// SPDX-License-Identifier: AGPL-3.0-or-later
//! The device's switches, buttons and notifications, on a device that is made up: the files of its kernel, the programs
//! that it has, and what is on its bus.

use super::*;
use crate::native::storage::HOME;
use crate::services::blue::pairs::{self, Dev, FIRST, buds, room};
use crate::services::bus::pretend::{plug, plug_and_meet};
use crate::services::programs::pretend::{answer, ran};
use crate::services::wifi::joins::{PSK, air};
use std::sync::{Arc, Mutex, MutexGuard, mpsc};
use std::time::Instant;
use zbus::blocking::{Connection, Proxy};

/// Something on the device that can be switched, and what it is set to.
#[derive(Clone, Default)]
struct Set {
	wifi: bool,
	blue: bool,
	blocked: bool,
	volume: String,
}
type Shared = Arc<Mutex<Set>>;
fn hold(s: &Shared) -> MutexGuard<'_, Set> {
	s.lock().unwrap()
}

/// A home folder of its own, where the kernel's files are too.
fn folder(name: &str) -> PathBuf {
	let d = crate::native::tests::held::folder(name);
	HOME.set(Some(d.clone()));
	d
}
fn put(file: PathBuf, what: &str) -> PathBuf {
	std::fs::create_dir_all(file.parent().unwrap()).unwrap();
	std::fs::write(&file, what).unwrap();
	file
}
/// The programs that switch something, and a chip each for Wi-Fi and Bluetooth.
fn tools(set: Set) -> Shared {
	put(sys("class/net/wlan0/phy80211/name"), "phy0");
	put(sys("class/bluetooth/hci0/address"), "");
	let s = Arc::new(Mutex::new(set));
	let shared = s.clone();
	answer(move |line, _| {
		let mut s = hold(&shared);
		let yes = |on| if on { "yes" } else { "no" };
		let words: Vec<_> = line.split(' ').collect();
		Some(Ok(match words[..] {
			["nmcli", "radio", "wifi", v] => {
				s.wifi = v == "on";
				String::new()
			}
			["nmcli", .., "WIFI", "radio"] if s.wifi => "enabled\n".into(),
			["nmcli", .., "WIFI", "radio"] => "disabled\n".into(),
			["nmcli", .., "list", "--rescan", "no"] => " :Other\n*:My\\:Net\n".into(),
			["bluetoothctl", "power", v] => {
				s.blue = v == "on";
				String::new()
			}
			["bluetoothctl", "show"] => {
				format!("Controller 00:11 (public)\n\tPowered: {}\n", yes(s.blue))
			}
			["rfkill", what @ ("block" | "unblock"), "all"] => {
				s.blocked = what == "block";
				String::new()
			}
			["rfkill", ..] if s.blocked => "blocked\nblocked\n".into(),
			["rfkill", ..] => "unblocked\nblocked\n".into(),
			["wpctl", "get-volume", _] => format!("Volume: {}\n", s.volume),
			["wpctl", "set-volume", _, v] => {
				s.volume = v.into();
				String::new()
			}
			["wpctl", "set-mute", _, v] => {
				if v == "1" {
					s.volume += " [MUTED]";
				}
				String::new()
			}
			_ => return None,
		}))
	});
	s
}
/// The first report that this makes something of.
fn told<T>(d: &Device, mut what: impl FnMut(Report) -> Option<T>) -> T {
	let end = Instant::now() + Duration::from_secs(60);
	loop {
		let left = end.saturating_duration_since(Instant::now());
		let r = d.reports.recv_timeout(left).expect("nothing was reported");
		if let Some(t) = what(r) {
			return t;
		}
	}
}
fn state(d: &Device) -> System {
	told(d, |r| match r {
		Report::System(s) => Some(s),
		_ => None,
	})
}
fn until(what: &str, mut is: impl FnMut() -> bool) {
	let since = Instant::now();
	while !is() {
		assert!(since.elapsed().as_secs() < 60, "{what} never came");
		std::thread::sleep(Duration::from_millis(2));
	}
}

// --- what can be switched ----------------------------------------------

#[test]
fn a_device_without_anything_offers_nothing() {
	folder("bare");
	let s = look();
	let all = (s.wifi, s.bluetooth, s.airplane, s.torch, s.volume);
	assert_eq!(all, (None, None, None, None, None));
	assert_eq!((s.network, s.gadget), (String::new(), String::new()));
	// The programs alone don't make a radio.
	tools(Set::default());
	std::fs::remove_dir_all(sys("class")).unwrap();
	assert_eq!((look().wifi, look().bluetooth), (None, None));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn what_is_on_and_in_use() {
	folder("on");
	let set = Set {
		wifi: true,
		blue: true,
		volume: "0.40".into(),
		..Default::default()
	};
	let set = tools(set);
	let on = |name| Dev {
		name,
		paired: true,
		connected: true,
		..buds()
	};
	let off = Dev {
		connected: false,
		..on("Mouse")
	};
	room(&[(FIRST, on("Buds")), (FIRST, on("Keys")), (FIRST, off)]);
	let s = look();
	assert_eq!((s.wifi, s.network.as_str()), (Some(true), "My:Net"));
	assert_eq!(s.bluetooth, Some(true));
	let mut names: Vec<_> = s.gadget.split(", ").collect();
	names.sort();
	assert_eq!(names, ["Buds", "Keys"]);
	assert_eq!((s.airplane, s.volume), (Some(false), Some(0.4)));
	*hold(&set) = Set {
		blocked: true,
		volume: "0.40 [MUTED]".into(),
		..Default::default()
	};
	let s = look();
	assert_eq!((s.wifi, s.bluetooth), (Some(false), Some(false)));
	assert_eq!((s.network, s.gadget), (String::new(), String::new()));
	assert_eq!((s.airplane, s.volume), (Some(true), Some(0.0)));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_switch_is_followed_by_how_things_are_then() {
	folder("switches");
	let set = tools(Set::default());
	let d = Device::new().unwrap();
	d.change(Change::Wifi(true));
	assert_eq!(state(&d).wifi, Some(true));
	d.change(Change::Bluetooth(true));
	assert_eq!(state(&d).bluetooth, Some(true));
	d.change(Change::Airplane(true));
	assert_eq!(state(&d).airplane, Some(true));
	d.change(Change::Airplane(false));
	assert_eq!(state(&d).airplane, Some(false));
	d.change(Change::Wifi(false));
	d.change(Change::Bluetooth(false));
	until("both off", || !hold(&set).wifi && !hold(&set).blue);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_finger_on_the_slider_sets_only_the_last_volume() {
	folder("volume");
	let set = tools(Set::default());
	let d = Device::new().unwrap();
	{
		// The first switch hangs for as long as this is held.
		let _held = hold(&set);
		d.change(Change::Refresh);
		for v in [0.1, 0.2, 0.3] {
			d.change(Change::Volume(v));
		}
	}
	d.change(Change::Refresh);
	until("the volume", || hold(&set).volume == "0.30");
	d.change(Change::Volume(0.0));
	until("silence", || hold(&set).volume == "0.00 [MUTED]");
	let sets = |l: &String| l.contains("set-volume");
	let all: Vec<_> = ran().into_iter().filter(sets).collect();
	assert!(all.len() <= 3, "{all:?}");
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn the_torch_shines_as_brightly_as_it_can() {
	folder("torch");
	let led = put(sys("class/leds/white:torch/brightness"), "0\n");
	put(sys("class/leds/white:torch/max_brightness"), "120\n");
	put(sys("class/leds/capslock/brightness"), "1\n");
	assert_eq!(look().torch, Some(false));
	let d = Device::new().unwrap();
	d.change(Change::Torch(true));
	assert_eq!(state(&d).torch, Some(true));
	assert_eq!(read(&led), "120");
	d.change(Change::Torch(false));
	assert_eq!(state(&d).torch, Some(false));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn the_screen_never_gets_all_dark() {
	folder("light");
	assert_eq!(Device::new().unwrap().brightness(), None);
	let light = put(sys("class/backlight/panel/brightness"), "50\n");
	put(sys("class/backlight/panel/max_brightness"), "200\n");
	let d = Device::new().unwrap();
	assert_eq!(d.brightness(), Some(0.25));
	for (set, is) in [(0.5, "100"), (1.0, "200"), (0.0, "4")] {
		d.change(Change::Brightness(set));
		assert_eq!(read(&light), is);
	}
	// One with few steps, and one that is broken.
	put(sys("class/backlight/panel/max_brightness"), "10\n");
	let d = Device::new().unwrap();
	d.change(Change::Brightness(0.0));
	assert_eq!(read(&light), "1");
	put(sys("class/backlight/panel/max_brightness"), "0\n");
	assert_eq!(Device::new().unwrap().brightness(), None);
}

// --- the card for networks and devices ----------------------------------

fn news(d: &Device) -> News {
	told(d, |r| match r {
		Report::Radio(n) if !matches!(n, News::Tray(_)) => Some(n),
		_ => None,
	})
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn the_card_shows_networks_and_joins_one() {
	folder("networks");
	air(&[("Home", PSK, 90)], &[("Home", "correct horse")]);
	let mut d = Device::new().unwrap();
	d.radio(Radio::Watch(Which::Wifi));
	let News::Nets(all) = news(&d) else {
		panic!("no networks")
	};
	assert_eq!((all[0].name().as_str(), all[0].active), ("Home", false));
	d.radio(Radio::Join(all[0].clone()));
	let News::Nets(all) = news(&d) else {
		panic!("no networks")
	};
	assert!(all[0].active, "it shows what became of it");
	assert_eq!(news(&d), News::Done(Ok(())));
	state(&d); // and the tile hears of it
	d.radio(Radio::Rest);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn the_card_connects_and_disconnects_a_device() {
	let _turn = pairs::turn();
	folder("devices");
	let known = Dev {
		paired: true,
		..buds()
	};
	let s = room(&[(FIRST, known)]);
	let mut d = Device::new().unwrap();
	d.radio(Radio::Watch(Which::Bluetooth));
	let gadget = |d: &Device| loop {
		if let News::Gadgets(mut l) = news(d) {
			break l.remove(0);
		}
	};
	let g = gadget(&d);
	assert!(pairs::hold(&s).radios[FIRST].1, "it searches");
	assert!(!g.connected);
	d.radio(Radio::Switch(g));
	let g = gadget(&d);
	assert!(g.connected);
	d.radio(Radio::Switch(g));
	assert!(!gadget(&d).connected);
	d.radio(Radio::Rest);
	until("the end of the search", || !pairs::hold(&s).radios[FIRST].1);
}

// --- sleep and the power button -----------------------------------------

/// What logind was asked for.
#[derive(Clone, Default)]
struct Login(Arc<Mutex<Vec<String>>>);
#[zbus::interface(name = "org.freedesktop.login1.Manager")]
impl Login {
	fn inhibit(&self, what: &str, _who: &str, _why: &str, mode: &str) -> zbus::zvariant::OwnedFd {
		self.0.lock().unwrap().push(format!("{mode} {what}"));
		let file = std::fs::File::open("/dev/null").unwrap();
		std::os::fd::OwnedFd::from(file).into()
	}
	fn can_suspend(&self) -> &str {
		"yes"
	}
	fn suspend(&self, asks: bool) {
		self.0.lock().unwrap().push(format!("Suspend {asks}"));
	}
	fn reboot(&self, asks: bool) {
		self.0.lock().unwrap().push(format!("Reboot {asks}"));
	}
	fn power_off(&self, asks: bool) {
		self.0.lock().unwrap().push(format!("PowerOff {asks}"));
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_press_that_wakes_the_device_is_noticed() {
	folder("sleep");
	let count = put(sys("class/wakeup/wakeup3/event_count"), "5\n");
	put(sys("class/wakeup/wakeup3/name"), "gpio-keys\n");
	put(sys("class/wakeup/wakeup4/event_count"), "9\n");
	put(sys("class/wakeup/wakeup4/name"), "alarmtimer\n");
	let login = Login::default();
	let l = login.clone();
	let met = plug_and_meet(move |b| b.serve_at("/org/freedesktop/login1", l.clone()));
	let d = Device::new().unwrap();
	let can = told(&d, |r| match r {
		Report::CanSleep(can) => Some(can),
		_ => None,
	});
	assert!(can);
	assert_eq!(
		*login.0.lock().unwrap(),
		["block handle-power-key:handle-suspend-key"]
	);
	let all: Vec<Connection> = met.try_iter().collect();
	let sleeps = |going: bool| {
		// It listens a moment after it asked, and only one of these connections does.
		loop {
			for c in &all {
				let (path, face) = ("/org/freedesktop/login1", "org.freedesktop.login1.Manager");
				let _ = c.emit_signal(None::<&str>, path, face, "PrepareForSleep", &going);
			}
			let end = Instant::now() + Duration::from_millis(200);
			while let Ok(r) = d
				.reports
				.recv_timeout(end.saturating_duration_since(Instant::now()))
			{
				if let Report::Sleeps(is, button) = r
					&& is == going
				{
					return button;
				}
			}
		}
	};
	assert!(!sleeps(true));
	assert!(!sleeps(false), "something else woke it");
	assert!(!sleeps(true));
	std::fs::write(&count, "6\n").unwrap();
	assert!(sleeps(false), "the button did");
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn the_menu_of_the_power_button_does_what_it_says() {
	let login = Login::default();
	let l = login.clone();
	plug(move |b| b.serve_at("/org/freedesktop/login1", l.clone()));
	for (what, done) in [
		(Leave::Sleep, "Suspend false"),
		(Leave::Restart, "Reboot false"),
		(Leave::Off, "PowerOff false"),
	] {
		leave(what);
		until(done, || !login.0.lock().unwrap().is_empty());
		assert_eq!(*login.0.lock().unwrap(), [done]);
		login.0.lock().unwrap().clear();
	}
	// The shell does these by itself.
	leave(Leave::Lock);
	leave(Leave::Out);
	assert!(login.0.lock().unwrap().is_empty());
}

// --- notifications ------------------------------------------------------

/// A program that sends notifications, and the shell that gets them.
struct Program(Device, Proxy<'static>);
impl Program {
	fn new() -> Program {
		folder("notes");
		let mut d = Device::new().unwrap();
		// Only now is there a bus, so that nothing else of the shell connects to it.
		let met = plug_and_meet(Ok);
		d.bus = Some(listen(d.out.clone()).unwrap());
		let c = met.recv().unwrap();
		Program(d, Proxy::new(&c, NAME, PATH, NAME).unwrap())
	}
	fn says(&self, replaces: u32, title: &str, body: &str, actions: &[&str], urgency: u8) -> u32 {
		let hints = HashMap::from([
			("urgency", zbus::zvariant::Value::from(urgency)),
			("desktop-entry", "org.x.Mail.desktop".into()),
		]);
		self.1
			.call(
				"Notify",
				&("Mail", replaces, "", title, body, actions, hints, -1i32),
			)
			.unwrap()
	}
	fn note(&self) -> Note {
		told(&self.0, |r| match r {
			Report::Note(n) => Some(n),
			_ => None,
		})
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_notification_arrives_as_it_was_meant() {
	let p = Program::new();
	let id = p.says(
		0,
		"Ana &amp; Bo",
		"<b>Hi</b> &lt;3",
		&["default", "Open"],
		2,
	);
	let n = p.note();
	assert_eq!((n.id, n.app.as_str()), (id, "Mail"));
	assert_eq!(n.from, "org.x.Mail");
	assert_eq!((n.title.as_str(), n.body.as_str()), ("Ana & Bo", "Hi <3"));
	assert!(n.urgent && n.opens);
	let other = p.says(0, "Later", "", &["reply", "default"], 1);
	let n = p.note();
	assert!(
		other != id && !n.urgent && !n.opens,
		"\"default\" is a label"
	);
	assert_eq!(p.says(id, "Newer", "", &[], 0), id);
	assert_eq!(p.note().id, id);
	p.1.call::<_, _, ()>("CloseNotification", &id).unwrap();
	let gone = told(&p.0, |r| match r {
		Report::NoteGone(n) => Some(n),
		_ => None,
	});
	assert_eq!(gone, id);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_new_notification_never_replaces_another_one() {
	let p = Program::new();
	// It was sent before the shell started anew, and its program still knows its number.
	assert_eq!(p.says(2, "Song 1", "", &[], 1), 2);
	let ids = [0; 3].map(|_| p.says(0, "New", "", &[], 1));
	assert!(!ids.contains(&2), "{ids:?}");
	assert_eq!(p.says(u32::MAX, "Odd", "", &[], 1), u32::MAX);
	let next = p.says(0, "New", "", &[], 1);
	assert!(
		next != 0 && next != u32::MAX && !ids.contains(&next),
		"{next}"
	);
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_program_hears_what_became_of_its_notification() {
	let p = Program::new();
	let (tell, heard) = mpsc::channel();
	for name in ["ActionInvoked", "NotificationClosed"] {
		let (all, tell) = (p.1.receive_signal(name).unwrap(), tell.clone());
		std::thread::spawn(move || {
			for s in all {
				let b = s.body();
				let id = match name {
					"ActionInvoked" => b.deserialize::<(u32, String)>().map(|b| (b.0, b.1)),
					_ => b
						.deserialize::<(u32, u32)>()
						.map(|b| (b.0, b.1.to_string())),
				};
				let _ = tell.send((name, id.unwrap()));
			}
		});
	}
	let long = Duration::from_secs(60);
	p.0.note(3, true);
	let r = heard.recv_timeout(long).unwrap();
	assert_eq!(r, ("ActionInvoked", (3, "default".into())));
	p.0.note(4, false);
	let r = heard.recv_timeout(long).unwrap();
	assert_eq!(r, ("NotificationClosed", (4, "2".into())), "2: by the user");
}
