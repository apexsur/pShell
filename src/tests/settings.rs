// SPDX-License-Identifier: AGPL-3.0-or-later
//! The pages of Settings, used by somebody who can only read and tap. The accounts, networks, programs and drives of the
//! device are made up: nothing here reaches the real ones.

use super::held::Held;
use crate::display::{Display, Mode};
use crate::native::storage::{Drive, Usage};
use crate::native::{Able, Droid, Facts, Room};
use crate::services::about::{Fact, Overview};
use crate::services::blue::pairs::{self, Dev, FIRST, buds, room};
use crate::services::programs::pretend::{answer, ran};
use crate::services::wifi::joins::{self, OPEN, PSK, air};
use crate::users::lock::{Method, Vault};
use std::path::Path;

/// A page of Settings on a device of Ann's, which Bo uses too.
fn page(name: &str) -> Held {
	let mut a = Held::at_home("prefs", "");
	let all = "me:x:1000:1000:Ann Lee,,,:/home/me:/bin/sh\nbo:x:1001:1001:Bo:/home/bo:/bin/sh\n";
	std::fs::write(a.dir.join("home/passwd"), all).unwrap();
	a.wait();
	a.open(name);
	a.wait();
	a.asked();
	a
}
fn with_pin(name: &str) -> Held {
	let mut a = page("Keys");
	Vault::load(&a.dir).change("", Method::Pin, "1234").unwrap();
	a.open(name);
	a.wait();
	a.asked();
	a
}
fn put(file: &Path, size: usize) {
	std::fs::create_dir_all(file.parent().unwrap()).unwrap();
	std::fs::write(file, vec![b'x'; size]).unwrap();
}
fn app(id: &str, name: &str, file: &str) -> crate::apps::App {
	let mut a = crate::apps::all(false).remove(0);
	(a.id, a.name, a.file) = (id.into(), name.into(), file.into());
	a
}

// --- where things lead --------------------------------------------------

#[test]
fn back_leads_to_where_one_came_from() {
	for (first, tap, then) in [
		("Display", "Font", "Font"),
		("Keys", "Real keyboard", "Real keyboard"),
		("Apps", "Hidden apps", "Hidden apps"),
	] {
		let mut a = page(first);
		let before = a.page();
		a.tap(tap);
		a.wait();
		assert_eq!(a.page()[0], then);
		a.back();
		assert_eq!(a.page(), before, "back from {then}");
		a.back();
		assert_eq!(a.asked(), ["go settings"]);
	}
}

#[test]
fn an_icon_leads_back_to_the_icons() {
	let mut a = page("IconPicker");
	a.tap("Notes");
	assert_eq!(a.page()[0], "Icon");
	a.back();
	assert_eq!(a.page()[0], "Choose an app");
	a.back();
	assert_eq!(a.page()[0], "Icons");
	// From the menu of the app.
	a.open("Icon:notes");
	assert!(a.says("Notes"));
	a.back();
	assert_eq!(a.page()[0], "Icons");
}

#[test]
fn a_page_is_found_beside_the_others() {
	let mut a = page("Display");
	a.wide = true;
	assert!(a.says("Ann Lee - Account"));
	a.write("Search", "kernel");
	assert!(a.offers("About this device") && !a.offers("Language"));
	a.write("Search", "zzz");
	assert!(a.says("No settings match"));
	// Back leaves the search first, and then Settings.
	a.back();
	assert!(a.offers("Language"));
	assert_eq!(a.asked(), [""; 0]);
	a.write("Search", "pair");
	a.enter("Search");
	assert!(a.says("*Bluetooth"));
	a.write("Search", "");
	a.tap("Language");
	assert!(a.says("*Language"));
	a.back();
	assert_eq!(a.asked().last().unwrap(), "close");
}

// --- names that belong to somebody --------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn names_of_networks_stay() {
	let s = air(
		&[("Home", PSK, 90), ("Music", PSK, 60), ("Notes", OPEN, 30)],
		&[("Home", "correct horse")],
	);
	joins::hold(&s).active = Some(0);
	let mut a = page("Network");
	a.sys.wifi = Some(true);
	let p = a.german();
	for l in ["*Home - Verbunden", "Music (Gut)", "Notes - "] {
		assert!(p.iter().any(|p| p.starts_with(l)), "no {l} in {p:?}");
	}
	a.tap("Music");
	assert_eq!(a.german()[0], "Music");
	a.back();
	a.tap("grid_view of Home");
	a.wait();
	assert_eq!(a.german()[0], "Home");
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn names_of_bluetooth_devices_stay() {
	let music = Dev {
		name: "Music",
		..buds()
	};
	room(&[(FIRST, music)]);
	let mut a = page("Bluetooth");
	a.sys.bluetooth = Some(true);
	assert!(a.german().contains(&"Music".into()), "{:?}", a.german());
}

#[test]
fn names_of_people_stay() {
	let mut a = page("Keys");
	let all = "me:x:1000:1000:Home:/home/me:/bin/sh\nbo:x:1001:1001:Today:/home/bo:/bin/sh\n";
	std::fs::write(a.dir.join("home/passwd"), all).unwrap();
	a.open("Users");
	a.wait();
	let p = a.german();
	assert!(p.iter().any(|l| l.starts_with("Home - ")), "{p:?}");
	assert!(p.contains(&"Today - bo".into()), "{p:?}");
	a.tap("delete of Today");
	assert_eq!(a.german()[0], "Today entfernen?");
	a.back();
	a.wide = true;
	assert!(a.german().contains(&"*Home - Konto".into()));
}

#[test]
fn names_of_folders_and_fonts_stay() {
	answer(|line, _| {
		let one = "/usr/share/fonts/n.ttf\tNotes\t80\t0\t100\t0\n";
		line.starts_with("fc-list").then(|| Ok(one.into()))
	});
	let mut a = page("Font");
	assert!(a.german().contains(&"Notes".into()), "{:?}", a.german());
	a.open("Folder:notes");
	a.write("Name", "Home");
	a.tap("Create");
	a.open("Folder:files");
	assert!(
		a.german().iter().any(|l| l.starts_with("Home - ")),
		"{:?}",
		a.german()
	);
}

#[test]
fn names_of_drives_and_of_the_device_stay() {
	let mut a = page("Storage");
	let drive = |name: &str, path: &str| Drive {
		name: name.into(),
		path: path.into(),
		free: 1000,
		all: 2000,
	};
	a.told(Room(Usage {
		drives: vec![
			drive("This device", "/home/me"),
			drive("System", "/"),
			drive("Music", "/media/me/Music"),
		],
		..Default::default()
	}));
	let p = a.german();
	assert!(
		p[1].ends_with("Dieses Gerät") && p.contains(&"# Music".into()),
		"{p:?}"
	);
	a.open("About");
	a.wait();
	let name = Fact {
		name: "Name",
		value: "home".into(),
		private: false,
	};
	let own = Overview {
		name: "home".into(),
		..Default::default()
	};
	a.told(Facts(vec![("Device", vec![name])], own));
	let p = a.german();
	assert!(p.contains(&"Gerätename: home".into()), "{p:?}");
	assert!(p.contains(&"Name - home".into()), "{p:?}");
}

// --- the lock -----------------------------------------------------------

#[test]
fn a_pin_is_set_changed_and_removed() {
	let mut a = page("Security");
	a.tap("PIN");
	a.write("New PIN, 4 to 16 digits", "1234");
	a.write("The same again", "1243");
	a.tap("Set");
	assert!(a.says("The two PINs differ"));
	a.write("New PIN, 4 to 16 digits", "123");
	a.write("The same again", "123");
	a.tap("Set");
	a.wait();
	assert!(a.says("Use 4 to 16 digits"));
	a.enter("New PIN, 4 to 16 digits");
	assert_eq!(a.focus, Some(2), "on to the next field");
	a.write("New PIN, 4 to 16 digits", "1234");
	a.write("The same again", "1234");
	a.enter("The same again");
	assert!(a.says("One moment…"));
	a.wait();
	assert!(a.says("Done") && a.says("*PIN - 4 to 16 digits [x]"));
	assert_eq!(Vault::load(&a.dir).method(), Method::Pin);

	a.tap("Swipe");
	assert_eq!(a.page()[0], "Remove the lock?");
	a.write("Your PIN now", "9999");
	a.tap("Remove");
	a.wait();
	assert!(a.says("That isn't your current PIN"));
	assert!(a.says("Your PIN now: "), "it can be typed again");
	a.write("Your PIN now", "1234");
	a.tap("Remove");
	a.wait();
	assert_eq!(Vault::load(&a.dir).method(), Method::Swipe);
	assert!(!a.says("While locked"));
}

#[test]
fn the_accounts_password_unlocks_only_where_it_can_be_checked() {
	let mut a = page("Security");
	a.told(Able(Err("Your account has no password".into())));
	assert!(a.says("Can't be used here") && a.says("Your account has no password."));
	a.tap("Your phone's password");
	assert!(a.says("Your account has no password. You can use a PIN."));
	a.told(Able(Ok(())));
	a.tap("Your phone's password");
	a.write("Your phone's password", "wrong");
	a.tap("Set");
	a.wait();
	assert!(a.says("That is not your phone's password"));
	a.write("Your phone's password", "secret");
	a.tap("Set");
	a.wait();
	assert_eq!(Vault::load(&a.dir).method(), Method::Password);
}

#[test]
fn what_the_lock_asks_for_can_be_chosen() {
	let mut a = with_pin("Security");
	let on = |a: &Held, k: &str| a.cfg.on(k);
	let before = (on(&a, "lockNotes"), on(&a, "lockOnStart"));
	a.tap("Show what notifications say");
	a.tap("Lock when the device starts");
	assert_eq!(
		(on(&a, "lockNotes"), on(&a, "lockOnStart")),
		(!before.0, !before.1)
	);
	assert_eq!(a.asked(), ["save lockNotes", "save lockOnStart"]);
	a.tap("After 5 minutes");
	assert_eq!(a.cfg.num("lockDelay"), 300.0);
	assert!(a.says("Until then a swipe is enough"));
	a.tap("Use your phone's password");
	assert_eq!(a.page()[0], "Use your phone's password");
}

#[test]
fn what_ends_late_leaves_the_next_question_alone() {
	let mut a = page("Security");
	a.tap("PIN");
	a.write("New PIN, 4 to 16 digits", "1234");
	a.write("The same again", "1234");
	a.tap("Set");
	// It takes a moment, and somebody goes on meanwhile.
	a.open("Users");
	a.tap("Add a user");
	a.write("Name", "Cleo");
	a.wait();
	assert_eq!(Vault::load(&a.dir).method(), Method::Pin);
	assert_eq!(a.page()[0], "New user");
	assert!(a.says("Name: Cleo"));
}

#[test]
fn what_was_typed_stays_when_something_ends_late() {
	let mut a = with_pin("Apps");
	a.tap("visibility_off of Notes");
	a.open("Hidden");
	a.tap("Ask for the lock");
	a.open("Apps");
	a.open("Hidden");
	a.tap("Show them");
	a.write("Your PIN", "4321");
	a.tap("Show");
	a.open("Users");
	a.tap("Add a user");
	a.write("Name", "Cleo");
	a.wait();
	assert!(a.says("Name: Cleo"), "{:?}", a.page());
	assert!(!a.says("That was wrong"), "nobody asked for a PIN here");
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn forgetting_a_network_leaves_the_next_question_alone() {
	air(
		&[("Home", PSK, 90), ("Work", PSK, 60)],
		&[("Home", "correct horse")],
	);
	let mut a = page("Network");
	a.sys.wifi = Some(true);
	a.tap("delete of Home");
	a.tap("Work");
	a.write("Password", "battery");
	a.wait();
	assert_eq!(a.page()[0], "Work");
	assert!(a.says("Password: battery"), "{:?}", a.page());
}

// --- hidden apps --------------------------------------------------------

#[test]
fn hidden_apps_show_after_the_pin() {
	let mut a = with_pin("Apps");
	a.tap("visibility_off of Notes");
	assert!(a.says("Hidden apps - 1") && !a.offers("visibility_off of Notes"));
	a.tap("Hidden apps");
	assert!(a.offers("Notes"));
	a.tap("Ask for the lock");
	assert!(a.offers("Notes"), "whoever turned it on sees them");
	a.tap("Notes");
	assert_eq!(a.asked().last().unwrap(), "go app notes");
	a.back();
	assert!(a.says("Hidden apps - Behind your lock"));
	a.open("IconPicker");
	assert!(!a.offers("Notes"));

	a.open("Apps");
	a.tap("Hidden apps");
	assert_eq!(a.page()[0], "Hidden apps");
	a.back();
	assert!(!a.offers("Notes"));
	a.tap("Show them");
	a.write("Your PIN", "4321");
	a.tap("Show");
	a.wait();
	assert!(a.says("That was wrong"));
	a.write("Your PIN", "1234");
	a.enter("Your PIN");
	a.wait();
	assert!(a.offers("Notes"));
	a.leave();
	assert!(!a.offers("Notes"), "only until one leaves");
}

// --- people -------------------------------------------------------------

#[test]
fn a_user_is_added_with_ones_own_password() {
	answer(|line, input| {
		let right = input.starts_with("mine\n");
		line.starts_with("sudo").then(|| match right {
			true => Ok(String::new()),
			false => Err("Sorry, try again.\nsudo: 1 incorrect password attempt\n".into()),
		})
	});
	let mut a = page("Users");
	assert!(a.says("Ann Lee - You"));
	a.tap("Add a user");
	a.add("Name", "Cleo B");
	assert!(a.says("Login name: cleo"), "{:?}", a.page());
	let mut say = |login: &str, password: &str, mine: &str, says: &str| {
		a.write("Login name", login);
		a.write("Their password", password);
		a.write("Your own password", mine);
		a.tap("Add");
		a.wait();
		assert!(a.says(says), "{says:?} isn't in {:?}", a.page());
	};
	say("Cleo", "word", "mine", "Start the login name with a letter");
	say("bo", "word", "mine", "That login name is taken");
	say("cleo", "abc", "mine", "at least 4 characters");
	assert_eq!(ran(), [""; 0]);
	say("cleo", "word", "wrong", "That is not your password");
	assert_eq!(ran().len(), 1);
	say("cleo", "word", "mine", "Done");
	let all = ran();
	assert!(all[0].contains("Cleo B") && all[0].ends_with(" cleo"));
	assert!(all[1].contains("chpasswd"));
	assert!(
		!all.iter()
			.any(|l| l.contains("word\n") || l.contains("mine"))
	);
}

#[test]
fn a_user_is_removed_with_all_their_files() {
	answer(|line, _| line.starts_with("sudo").then(|| Ok(String::new())));
	let mut a = page("Users");
	assert!(!a.offers("delete of Ann Lee"), "nobody removes themselves");
	a.tap("delete of Bo");
	assert_eq!(a.page()[0], "Remove Bo?");
	assert!(a.says("This deletes their files for good."));
	a.tap("Cancel");
	assert_eq!(ran(), [""; 0]);
	a.tap("delete of Bo");
	a.write("Your own password", "mine");
	a.tap("Delete user and files");
	a.wait();
	let all = ran();
	assert!(all.len() == 1 && all[0].contains("del") && all[0].ends_with(" bo"));
}

// --- networks -----------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_network_is_joined_shared_and_forgotten() {
	let s = air(&[("Home", PSK, 90), ("Café", OPEN, 30)], &[]);
	let mut a = page("Network");
	assert!(a.says("Wi-Fi - Not available"));
	a.sys.wifi = Some(false);
	assert!(!a.says("Wi-Fi networks"));
	a.tap("Wi-Fi");
	assert_eq!(a.asked(), ["Wifi(true)"]);
	a.sys.wifi = Some(true);
	assert!(a.says("Café - Open: others can read what is sent (Fair)"));
	a.tap("Home");
	a.write("Password", "short");
	a.tap("Connect");
	assert!(a.says("It has at least 8 characters"));
	a.write("Password", "wrong horse");
	a.tap("Connect");
	a.wait();
	assert!(a.says("Couldn't connect. Check the password"));
	a.write("Password", "correct horse");
	a.enter("Password");
	a.wait();
	assert!(a.says("*Home - Connected"));
	a.tap("grid_view of Home");
	a.wait();
	assert!(a.says("Point another phone's camera at it"));
	a.tap("Done");
	a.tap("delete of Home");
	assert!(a.says("Forgetting Home"));
	a.wait();
	assert!(joins::hold(&s).saved.is_empty());
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_password_is_shared_only_after_the_pin() {
	air(&[("Home", PSK, 90)], &[("Home", "correct horse")]);
	let mut a = with_pin("Network");
	a.sys.wifi = Some(true);
	a.tap("grid_view of Home");
	assert_eq!(a.page()[0], "Share Home");
	a.write("Your PIN", "9999");
	a.tap("Show");
	a.wait();
	assert!(a.says("That was wrong") && !a.says("Point another"));
	a.write("Your PIN", "1234");
	a.tap("Show");
	a.wait();
	assert!(a.says("Point another phone's camera at it"));
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_network_chosen_in_the_panel_asks_for_its_password() {
	air(&[("Home", PSK, 90), ("Café", OPEN, 30)], &[]);
	let mut a = page("Network:Home");
	assert_eq!(a.page()[0], "Home");
	a.back();
	a.open("Network:Gone");
	a.wait();
	assert_eq!(a.page()[0], "Network");
}

#[test]
#[cfg_attr(miri, ignore = "Miri can't use sockets")]
fn a_bluetooth_device_is_paired_and_forgotten() {
	let _turn = pairs::turn();
	let s = room(&[(FIRST, buds())]);
	let mut a = page("Bluetooth");
	assert!(a.says("Bluetooth - Not available"));
	a.sys.bluetooth = Some(true);
	a.tap("Buds");
	assert!(a.says("One moment…"));
	a.wait();
	assert!(pairs::hold(&s).devices.values().all(|d| d.connected));
	assert!(a.says("*Buds - Connected"), "{:?}", a.page());
	a.tap("Buds");
	a.wait();
	assert!(a.says("Buds - Paired"), "{:?}", a.page());
	a.tap("delete of Buds");
	a.wait();
	assert!(pairs::hold(&s).devices.is_empty());
	a.tap("Bluetooth");
	assert!(a.asked().contains(&"Bluetooth(false)".into()));
}

// --- the screen ---------------------------------------------------------

#[test]
fn a_resolution_goes_back_unless_it_is_kept() {
	let mut a = page("Display");
	let mode = |w, h| Mode { w, h, hz: 60 };
	a.sys.display = Display {
		sizes: vec![0.9, 1.0, 1.15],
		modes: vec![mode(1920, 1080), mode(1280, 720)],
		mode: Some(mode(1920, 1080)),
		..Default::default()
	};
	let before = a.page();
	assert!(before.iter().any(|l| l.contains("90%")), "{before:?}");
	a.tap("90%");
	assert_eq!(a.cfg.num("displaySize"), 0.9);
	a.asked();
	a.tap("1280 × 720, 60 Hz");
	assert_eq!(a.asked().len(), 1);
	a.sys.display.left = Some(12);
	assert_eq!(
		a.page()[..2],
		[
			"Keep this resolution?",
			"It goes back by itself in 12 seconds."
		]
	);
	a.sys.display.left = Some(1);
	assert!(a.says("in 1 second."));
	a.tap("Keep");
	a.tap("Go back");
	a.back();
	assert_eq!(a.asked(), ["Keep(true)", "Keep(false)", "Keep(false)"]);
}

#[test]
fn sliders_keep_whole_steps() {
	let mut a = page("Display");
	a.slide("Turn the screen off after", 0.5);
	assert_eq!(a.cfg.all["screenTimeout"], 300);
	assert!(a.says("Turn the screen off after: 5 min"));
	a.slide("Turn the screen off after", 0.0);
	assert!(a.says("Turn the screen off after: Never"));
	assert_eq!(a.asked(), ["save screenTimeout", "save screenTimeout"]);
	let dark = a.cfg.on("dark");
	a.tap("Dark theme");
	assert_eq!(a.cfg.on("dark"), !dark);
}

#[test]
fn a_font_is_chosen_and_taken_back() {
	let mut a = page("Display");
	a.tap("Font");
	a.wait();
	assert!(a.says("None were found."));
	let file = a.dir.join("n.ttf");
	put(&file, 9);
	let line = format!("{}\tSerif\t80\t0\t100\t0\n", file.display());
	answer(move |l, _| l.starts_with("fc-list").then(|| Ok(line.clone())));
	a.open("Font");
	a.wait();
	assert!(a.says("*Automatic"));
	a.tap("Serif");
	a.wait();
	assert!(a.says("*Serif"), "{:?}", a.page());
	assert_eq!(a.cfg.str("font"), "Serif");
	a.tap("Automatic");
	a.wait();
	assert_eq!(a.cfg.str("font"), "");
}

// --- sounds -------------------------------------------------------------

#[test]
fn each_app_has_its_own_volume() {
	let stream = r#"[{"index": 7, "mute": false, "volume": {"mono": {"value": 32768}},
		"properties": {"application.name": "Radio"}}]"#;
	answer(move |l, _| l.starts_with("pactl").then(|| Ok(stream.into())));
	let mut a = page("Notifications");
	assert!(a.says("Radio: 50%"), "{:?}", a.page());
	ran();
	a.slide("Radio", 0.8);
	a.wait();
	assert!(a.says("Radio: 80%"));
	let all = ran();
	assert!(all.contains(&"pactl set-sink-input-volume 7 80%".into()));
	assert!(all.contains(&"pactl set-sink-input-mute 7 0".into()));
	a.slide("Radio", 0.0);
	a.wait();
	assert!(ran().contains(&"pactl set-sink-input-mute 7 1".into()));
	answer(|l, _| l.starts_with("pactl").then(|| Ok("[]".into())));
	a.open("Notifications");
	assert!(a.says("Looking for apps playing sound…"));
	a.wait();
	assert!(a.says("Apps playing sound show here"));
}

#[test]
fn notifications_of_an_app_can_be_silenced() {
	let mut a = page("Notifications");
	a.cfg
		.all
		.insert("notifiers".into(), serde_json::json!(["Mail", "Chat"]));
	a.tap("Mail");
	assert_eq!(a.cfg.list("muted"), ["Mail"]);
	assert!(a.says("Mail [off]") && a.says("Chat [on]"));
	a.tap("Mail");
	assert!(a.cfg.list("muted").is_empty());
	a.asked();
	a.tap("Send a test notification");
	let note = "note Test notification: This is how notifications look.";
	assert_eq!(a.asked(), [note]);
}

// --- apps ---------------------------------------------------------------

#[test]
fn an_app_goes_the_way_it_came() {
	answer(|line, input| {
		Some(match line {
			"pacman -Qqo /usr/share/applications/foot.desktop" => Ok("foot\n".into()),
			l if l.starts_with("flatpak uninstall --system") => Ok(String::new()),
			l if l.contains("pacman -R --noconfirm foot") && input == "mine\n" => Ok(String::new()),
			l if l.starts_with("sudo") => Err("sudo: 1 incorrect password attempt".into()),
			_ => return None,
		})
	});
	let mut a = page("Apps");
	let flat = "/var/lib/flatpak/exports/share/applications/org.x.Paint.desktop";
	a.apps.extend([
		app("foot", "Foot", "/usr/share/applications/foot.desktop"),
		app("org.x.Paint", "Paint", flat),
		app("odd", "Odd", "/usr/share/applications/odd.desktop"),
	]);
	assert!(!a.offers("delete of Notes"), "it is a part of the shell");
	a.tap("delete of Foot");
	assert_eq!(
		a.page()[..2],
		["Remove Foot?", "Looking where it came from…"]
	);
	a.tap("Remove");
	assert!(
		a.says("Looking where it came from…"),
		"not before that is known"
	);
	a.wait();
	assert!(a.says("This removes the package foot for everyone on this device."));
	a.tap("Remove");
	assert!(a.says("Type your password first"));
	a.write("Your own password", "wrong");
	a.tap("Remove");
	a.wait();
	assert!(a.says("That is not your password"));
	a.write("Your own password", "mine");
	a.enter("Your own password");
	a.wait();
	assert!(a.says("Done"));

	a.tap("delete of Paint");
	a.wait();
	assert!(a.says("This removes the Flatpak. Your files stay."));
	a.tap("Remove");
	a.wait();
	let last = ran().pop().unwrap();
	assert_eq!(
		last,
		"flatpak uninstall --system --noninteractive org.x.Paint"
	);

	a.tap("delete of Odd");
	a.wait();
	assert!(a.says("No package manager knows it"));
	a.tap("Hide it");
	assert_eq!(a.cfg.list("hidden"), ["odd"]);
	// From the menu of an app that belongs to the shell.
	a.open("Apps:notes");
	a.wait();
	assert!(a.says("It is a part of the shell"));
}

#[test]
fn apps_are_put_into_folders() {
	let mut a = page("Folder:notes");
	a.tap("Create");
	assert!(a.says("Type a name first"));
	a.write("Name", "  Work ");
	a.enter("Name");
	assert_eq!(a.asked(), ["save folders", "close"]);
	a.open("Folder:files");
	assert!(a.says("Work - 1 app"));
	a.tap("Work");
	a.open("Folder:files");
	assert!(a.says("*Work - 2 apps"));
	a.tap("In no folder");
	a.asked();

	let id = crate::config::groups(&a.cfg)[0].0.clone();
	let at = format!("Folder:{id}");
	a.open(&at);
	assert!(a.says("Name: Work") && a.says("Notes [on]") && a.says("Files [off]"));
	a.tap("Files");
	assert_eq!(a.asked(), ["save folders"], "one goes on choosing");
	a.tap("Files");
	a.asked();
	a.tap("Notes");
	assert_eq!(
		a.asked(),
		["save folders", "close"],
		"nothing is left in it"
	);

	a.open("Folder:notes");
	a.write("Name", "Play");
	a.tap("Create");
	let id = crate::config::groups(&a.cfg).last().unwrap().0.clone();
	a.open(&format!("Folder:{id}"));
	a.write("Name", "Fun");
	a.tap("Rename");
	a.open(&format!("Folder:{id}"));
	assert!(a.says("Name: Fun"));
	a.tap("Remove folder");
	assert!(!crate::config::groups(&a.cfg).iter().any(|g| g.0 == id));
}

// --- what takes up space ------------------------------------------------

#[test]
fn the_trash_goes_after_a_second_tap() {
	let mut a = page("Keys");
	let home = a.dir.join("home");
	put(&home.join(".local/share/Trash/files/old.txt"), 5000);
	// A file manager keeps there how it shows the folder.
	put(&home.join(".local/share/Trash/.directory"), 50);
	put(&home.join(".cache/pshell/music/song.webm"), 7000);
	put(&home.join("Music/mine.mp3"), 3000);
	a.open("Storage");
	assert!(a.says("Counting…"));
	a.wait();
	assert!(!a.says("Trash (0 B)") && !a.says("Songs from the web (0 B)"));
	a.tap("Music");
	let music = format!("go files {}", home.join("Music").display());
	assert_eq!(a.asked(), [music]);
	a.tap("Empty the trash");
	assert!(home.join(".local/share/Trash/files/old.txt").exists());
	a.tap("Delete for good");
	assert!(a.says("One moment…"));
	a.wait();
	assert!(!home.join(".local/share/Trash/files/old.txt").exists());
	assert!(a.says("Trash (0 B)") && !a.offers("Empty the trash"));
	assert!(home.join(".local/share/Trash/.directory").exists());
	a.tap("Remove songs");
	a.wait();
	assert!(!home.join(".cache/pshell/music/song.webm").exists());
	assert!(!a.offers("Remove songs"));
	assert!(
		home.join("Music/mine.mp3").exists(),
		"that isn't from the web"
	);
}

// --- the rest -----------------------------------------------------------

#[test]
fn android_starts_and_stops() {
	let mut a = page("Android");
	for (stage, says) in [
		("kernel", "This kernel can't run Android apps"),
		("missing", "Waydroid is not installed"),
		("init", "Waydroid needs its Android system"),
		("sound", "Sound is not running"),
	] {
		a.told(Droid(stage, String::new()));
		assert!(a.says(says) && !a.offers("Start"));
	}
	a.told(Droid("stopped", String::new()));
	a.tap("Start");
	assert!(a.offers("Starting"));
	a.told(Droid("stopped", String::new()));
	assert!(a.offers("Starting"), "it takes a moment");
	a.told(Droid("running", "13".into()));
	assert!(a.says("Running - 13"));
	a.tap("Open the Android screen");
	a.tap("Give each app its own window");
	a.tap("Stop");
	assert_eq!(
		a.asked(),
		[
			"run waydroid session start",
			"run waydroid show-full-ui",
			"run waydroid prop set persist.waydroid.multi_windows true",
			"run waydroid session stop"
		]
	);
}

#[test]
fn settings_go_back_after_a_second_tap() {
	let mut a = page("About");
	a.cfg.all.insert("seed".into(), "#123456".into());
	a.tap("Reset settings");
	assert_eq!(a.cfg.str("seed"), "#123456");
	a.tap("Tap again to reset every setting");
	assert_ne!(a.cfg.str("seed"), "#123456");
	assert!(a.says("Settings are as they were at first") && a.offers("Reset settings"));
	a.asked();
	a.tap("Run the setup again");
	assert_eq!(a.asked(), ["go setup"]);
}

#[test]
fn a_language_is_chosen() {
	answer(|l, _| (l == "locale -a").then(|| Ok("C\nde_AT.utf8\nit_IT.utf8\n".into())));
	let mut a = page("Language");
	assert!(a.says("*Same as the system [x]") && a.says("Italiano (IT) [ ]"));
	a.tap("Deutsch (AT)");
	assert_eq!(a.cfg.str("language"), "de_AT.utf8");
	assert!(a.says("*Deutsch (AT) [x]"));
	a.tap("Same as the system");
	assert_eq!(a.cfg.str("language"), "");
}

#[test]
fn an_icon_gets_a_colour_and_a_symbol() {
	let mut a = page("Icon:notes");
	let of = |a: &Held, k: &str| a.cfg.all["icons"]["notes"][k].clone();
	a.tap("Teal");
	assert!(of(&a, "color").as_str().unwrap().starts_with('#'));
	a.tap("mail");
	assert_eq!(of(&a, "glyph"), "mail");
	a.open("IconPicker");
	assert!(a.says("Notes - Changed"));
	a.open("Icon:notes");
	a.tap("Use its own icon");
	assert!(a.cfg.all["icons"].get("notes").is_none());
}
