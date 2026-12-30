// SPDX-License-Identifier: AGPL-3.0-or-later
//! What other apps get from the shell, in a home folder that somebody has used before, and what is left of it when they
//! don't want it any more.

use super::*;
use crate::native::storage::HOME;
use crate::services::programs::pretend::{answer, ran};
use std::collections::BTreeMap;

const LOOKS: &str = "org.gnome.desktop.interface";

fn folder(name: &str) -> PathBuf {
	let d = crate::native::tests::held::folder(name);
	HOME.set(Some(d.clone()));
	d
}
fn put(file: PathBuf, text: &str) {
	std::fs::create_dir_all(file.parent().unwrap()).unwrap();
	std::fs::write(file, text).unwrap();
}
fn read(file: PathBuf) -> String {
	std::fs::read_to_string(&file).unwrap_or_else(|e| panic!("{}: {e}", file.display()))
}
/// Every file below a folder, and what is in it.
fn files(d: &Path) -> BTreeMap<PathBuf, String> {
	let mut all = BTreeMap::new();
	for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
		if e.path().is_dir() {
			all.extend(files(&e.path()));
		} else {
			all.insert(e.path(), read(e.path()));
		}
	}
	all
}
/// GNOME's settings, where somebody has chosen something before.
fn gnome() {
	answer(|line, _| {
		let l: Vec<_> = line.splitn(5, ' ').collect();
		(l[0] == "gsettings").then(|| {
			Ok(match l[1..] {
				["get", LOOKS, "gtk-theme"] => "'Yaru'\n".into(),
				["get", LOOKS, "color-scheme"] => "'prefer-light'\n".into(),
				["get", LOOKS, "font-name"] => "'Cantarell 12'\n".into(),
				["get", _, "button-layout"] => "'close,minimize:'\n".into(),
				_ => String::new(),
			})
		})
	});
}
fn on(dark: bool, font: &str) {
	apply(true, 0x4285f4, dark, "tonal", true, font);
}
fn off() {
	apply(false, 0x4285f4, true, "tonal", true, "");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn colours_come_and_go_without_a_trace() {
	let d = folder("colours");
	put(d.join(".config/gtk-3.0/gtk.css"), "window { color: red; }");
	put(
		d.join(".config/kdeglobals"),
		"[KDE]\nSingleClick=false\n\n\n[Colors:Window]\nBackgroundNormal=1,2,3\n",
	);
	let before = files(&d);
	gnome();
	on(true, "");
	let css = read(d.join(".config/gtk-3.0/gtk.css"));
	assert!(css.starts_with("@import") && css.contains("red"));
	assert!(!read(d.join(".config/kdeglobals")).contains("1,2,3"));
	assert!(d.join(".local/share/themes/pshell-dark").is_dir());
	let all = ran();
	for l in [
		"gsettings set org.gnome.desktop.interface gtk-theme pshell-dark",
		"gsettings set org.gnome.desktop.interface color-scheme prefer-dark",
		"gsettings set org.gnome.desktop.wm.preferences button-layout icon:maximize,minimize,close",
	] {
		assert!(all.contains(&l.into()), "no {l} in {all:?}");
	}
	on(false, "");
	assert!(ran().contains(&format!("gsettings set {LOOKS} color-scheme default")));
	off();
	assert_eq!(files(&d), before);
	ran();
	off();
	assert_eq!(ran(), [""; 0], "there is nothing left to do");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_somebody_changed_meanwhile_stays() {
	let d = folder("meanwhile");
	let (kde, gtk) = (
		d.join(".config/kdeglobals"),
		d.join(".config/gtk-4.0/gtk.css"),
	);
	let qt = d.join(".config/qt6ct/qt6ct.conf");
	put(
		kde.clone(),
		"[General]\nBrowser=firefox\nColorScheme=Breeze\n\n[KDE]\nSingleClick=false\n",
	);
	on(true, "Noto Serif");
	// KDE's own programs write there all the time.
	let new = read(kde.clone()).replace("SingleClick=false", "SingleClick=true");
	put(
		kde.clone(),
		&(new + "\n[KFileDialog Settings]\nShow hidden files=true\n"),
	);
	let new = read(gtk.clone()) + "button { margin: 1px; }\n";
	put(gtk.clone(), &new);
	let new = read(qt.clone()).replace("[Interface]", "[Interface]\nmenus_have_icons=false");
	put(qt.clone(), &new);
	off();
	assert_eq!(
		read(kde),
		"[General]\nBrowser=firefox\nColorScheme=Breeze\n\n[KDE]\nSingleClick=true\n\n[KFileDialog Settings]\nShow hidden files=true\n"
	);
	assert_eq!(read(gtk), "button { margin: 1px; }\n");
	assert_eq!(read(qt), "[Interface]\nmenus_have_icons=false\n");
	let left: Vec<_> = files(&d).into_keys().collect();
	assert_eq!(left.len(), 3, "{left:?}");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn files_that_are_no_text_are_left_alone() {
	let d = folder("bytes");
	let (kde, qt) = (
		d.join(".config/kdeglobals"),
		d.join(".config/qt6ct/qt6ct.conf"),
	);
	put(kde.clone(), "");
	std::fs::write(&kde, b"[KDE]\nname=\xff\n").unwrap();
	on(true, "");
	std::fs::write(&qt, b"[Interface]\nname=\xff\n").unwrap();
	off();
	assert_eq!(
		std::fs::read(kde).ok(),
		Some(b"[KDE]\nname=\xff\n".to_vec())
	);
	assert_eq!(
		std::fs::read(qt).ok(),
		Some(b"[Interface]\nname=\xff\n".to_vec())
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn gnomes_settings_are_as_they_were() {
	folder("gnome");
	gnome();
	on(true, "Noto Serif");
	assert!(ran().contains(&format!("gsettings set {LOOKS} font-name Noto Serif 11")));
	on(false, "Noto Serif");
	on(false, "");
	assert!(ran().contains(&format!("gsettings set {LOOKS} font-name 'Cantarell 12'")));
	off();
	let all = ran();
	for l in [
		"org.gnome.desktop.interface gtk-theme 'Yaru'",
		"org.gnome.desktop.interface color-scheme 'prefer-light'",
		"org.gnome.desktop.wm.preferences button-layout 'close,minimize:'",
	] {
		assert!(
			all.contains(&format!("gsettings set {l}")),
			"no {l} in {all:?}"
		);
	}
	assert!(!all.iter().any(|l| l.contains("reset")), "{all:?}");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_font_and_the_colours_go_together() {
	folder("both");
	answer(|line, _| line.starts_with("gsettings").then(|| Ok(String::new())));
	on(true, "Noto Serif");
	ran();
	off();
	// Nobody knows what they were before.
	let mut all = ran();
	all.sort();
	assert_eq!(
		all,
		[
			"gsettings reset org.gnome.desktop.interface color-scheme",
			"gsettings reset org.gnome.desktop.interface font-name",
			"gsettings reset org.gnome.desktop.interface gtk-theme",
			"gsettings reset org.gnome.desktop.wm.preferences button-layout",
		]
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_font_goes_and_the_colours_stay() {
	let d = folder("font");
	let kde = d.join(".config/kdeglobals");
	put(kde.clone(), "[General]\nfont=Hack,10\n");
	on(true, "Noto Serif");
	assert!(read(kde.clone()).contains("font=Noto Serif,10,"));
	on(true, "");
	let now = read(kde.clone());
	assert!(now.contains("font=Hack,10\n") && now.contains("[Colors:Window]"));
	assert!(!read(d.join(".config/qt6ct/qt6ct.conf")).contains("[Fonts]"));
	off();
	assert_eq!(read(kde), "[General]\nfont=Hack,10\n");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn files_with_the_old_name_go() {
	let d = folder("old");
	let c = d.join(".config");
	put(c.join("gtk-4.0/pshellmaterial.css"), "old");
	put(
		c.join("gtk-4.0/gtk.css"),
		"@import url(\"pshellmaterial.css\");\nmine\n",
	);
	put(c.join("gtk-4.0/gtk.css.before-pshellmaterial"), "mine\n");
	put(
		c.join("kdeglobals"),
		"[Colors:Window]\nBackgroundNormal=0,0,0\n",
	);
	put(c.join("kdeglobals.absent-before-pshellmaterial"), "");
	put(
		d.join(".local/share/themes/pshellmaterial-dark/index.theme"),
		"",
	);
	on(true, "");
	off();
	let left = files(&d);
	assert_eq!(
		left,
		BTreeMap::from([(c.join("gtk-4.0/gtk.css"), "mine\n".into())])
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn only_the_latest_wish_counts() {
	let d = folder("wishes");
	let mut cfg = crate::config::Config::load(&d.join("settings.json"));
	cfg.all.insert("themeApps".into(), true.into());
	for dark in [true, false, true, false] {
		cfg.all.insert("dark".into(), dark.into());
		follow(&cfg);
	}
	let since = std::time::Instant::now();
	let css = d.join(".local/share/themes/pshell-light/index.theme");
	while !css.exists() {
		assert!(since.elapsed().as_secs() < 60, "it never came");
		std::thread::sleep(std::time::Duration::from_millis(2));
	}
}
