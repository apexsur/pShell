// SPDX-License-Identifier: AGPL-3.0-or-later
//! Apps as programs: how they are started, brought back, asked to close, and noticed when they end.

use super::super::{App as Program, parent_of};
use super::client::{App, Heard, Shell};
use super::{BLUE, EMPTY, GREEN, RED, colours, learns, open};
use std::collections::HashMap;
use wayland_protocols::xdg::shell::client::xdg_toplevel;

/// Something to tap on.
fn program(id: &str, argv: &[&str]) -> Program {
	Program {
		id: id.into(),
		name: id.into(),
		icon: String::new(),
		glyph: String::new(),
		color: None,
		argv: argv.iter().map(|a| a.to_string()).collect(),
		env: vec![],
		shelf: 0,
		file: Default::default(),
	}
}
/// Waits until the program that was started last has ended.
fn ends(sh: &mut Shell) {
	let t = sh.server.s.tasks.last_mut().unwrap();
	t.child.as_mut().unwrap().wait().unwrap();
}
/// What a program that is started now finds in its environment, and the folder it is in.
fn surroundings(sh: &mut Shell, own: &[(&'static str, &str)]) -> (HashMap<String, String>, String) {
	let name = format!("pshell-env-{}-{:p}", std::process::id(), &sh.server);
	let file = std::env::temp_dir().join(name);
	let mut p = program("env", &["sh", "-c", r#"env -0 > "$0"; pwd >> "$0""#]);
	p.argv.push(file.to_str().unwrap().into());
	p.env = own.iter().map(|(k, v)| (*k, v.to_string())).collect();
	sh.server.open(&p).unwrap();
	ends(sh);
	let all = std::fs::read_to_string(&file).unwrap();
	std::fs::remove_file(file).unwrap();
	let mut parts: Vec<_> = all.split('\0').collect();
	let folder = parts.pop().unwrap().trim().to_owned();
	let vars = parts.iter().filter_map(|p| p.split_once('='));
	let vars = vars.map(|(k, v)| (k.to_owned(), v.to_owned()));
	(vars.collect(), folder)
}
/// Which apps have ended since the last time.
fn gone(sh: &mut Shell) -> Vec<String> {
	let news = sh.server.s.news().into_iter().map(|n| format!("{n:?}"));
	news.filter(|n| n.starts_with("Gone")).collect()
}

#[test]
#[cfg_attr(miri, ignore = "Miri starts no programs")]
fn a_program_is_told_where_the_shell_is() {
	let mut sh = Shell::phone();
	sh.server.name = "pshell-7".into();
	let (vars, folder) = surroundings(&mut sh, &[("XDG_SESSION_TYPE", "its own")]);
	let var = |k: &str| vars.get(k).map(|v| v.as_str());
	assert_eq!(var("WAYLAND_DISPLAY"), Some("pshell-7"));
	assert_eq!(var("XDG_CURRENT_DESKTOP"), Some("pShell"));
	assert_eq!(var("QT_QPA_PLATFORM"), Some("wayland"));
	assert_eq!(var("XDG_SESSION_TYPE"), Some("its own"), "it knows better");
	// Those would take it to another display, or past our keyboard.
	assert_eq!((var("DISPLAY"), var("GTK_IM_MODULE")), (None, None));
	if let Ok(home) = std::env::var("HOME") {
		assert_eq!(folder, home);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri starts no programs")]
fn gtk_does_without_vulkan_where_the_chip_isnt_shared() {
	let mut sh = Shell::phone();
	assert!(!sh.server.s.has_chip());
	let (vars, _) = surroundings(&mut sh, &[]);
	let without = vars.get("GDK_DISABLE").cloned().unwrap_or_default();
	assert!(without.split(',').any(|w| w == "vulkan"), "{without:?}");
}

#[test]
#[cfg_attr(miri, ignore = "Miri starts no programs")]
fn a_program_that_ends_without_a_window_is_gone() {
	let mut sh = Shell::phone();
	sh.server.open(&program("brief", &["true"])).unwrap();
	assert_eq!(sh.server.s.front_app(), Some("brief"));
	ends(&mut sh);
	assert_eq!(gone(&mut sh), [r#"Gone("brief")"#]);
	assert_eq!(sh.server.s.front_app(), None);
	assert_eq!(gone(&mut sh), [""; 0], "once");
}

#[test]
#[cfg_attr(miri, ignore = "Miri starts no programs")]
fn a_program_that_goes_on_in_another_process_is_still_there() {
	let mut sh = Shell::phone();
	let p = program("web", &["sh", "-c", "sleep 60 & exit"]);
	sh.server.open(&p).unwrap();
	ends(&mut sh);
	assert_eq!(gone(&mut sh), [""; 0]);
	assert_eq!(sh.server.s.front_app(), Some("web"));
	let group = -sh.server.s.tasks[0].pid;
	assert!(group < -1);
	// SAFETY: only the group that was started above gets the signal.
	unsafe { libc::kill(group, libc::SIGKILL) };
	// Whoever takes in the orphan does so when it likes.
	let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
	let mut heard = vec![];
	while heard.is_empty() && std::time::Instant::now() < end {
		std::thread::sleep(std::time::Duration::from_millis(5));
		heard = gone(&mut sh);
	}
	assert_eq!(heard, [r#"Gone("web")"#]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri starts no programs")]
fn a_program_that_isnt_there_says_so_and_leaves_nothing() {
	let mut sh = Shell::phone();
	for argv in [&[][..], &["/nowhere/at-all"]] {
		assert!(sh.server.open(&program("lost", argv)).is_err());
		assert!(sh.server.s.tasks.is_empty());
		assert_eq!(sh.server.s.front_app(), None);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn tapping_an_app_that_runs_brings_it_back() {
	let mut sh = Shell::phone();
	let (_mail, _) = open(&mut sh, "mail", RED);
	let (_notes, _) = open(&mut sh, "notes", GREEN);
	sh.server.s.news();
	// It isn't started again: this program doesn't exist.
	sh.server.open(&program("mail", &["/nowhere"])).unwrap();
	assert_eq!(sh.server.s.tasks.len(), 2);
	assert_eq!(sh.server.s.front_app(), Some("mail"));
	assert!(learns(&mut sh, r#"Ready("mail")"#));
	assert_eq!(colours(&mut sh, [(9, 99)]), [RED]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn on_the_desktop_it_brings_the_last_window_back() {
	let mut sh = Shell::desktop();
	let (mut mail, _) = open(&mut sh, "mail", RED);
	let two = mail.window();
	sh.talk(&mut mail);
	mail.show(&two, (300, 200), BLUE);
	sh.talk(&mut mail);
	let (_notes, _) = open(&mut sh, "notes", GREEN);
	let second = sh.server.s.windows()[1].task;
	sh.server.s.minimize(second);
	sh.server.open(&program("mail", &["/nowhere"])).unwrap();
	let w = sh.server.s.windows();
	assert_eq!(w.len(), 3);
	assert!(w[1].front && !w[1].min);
}

fn asked_to_close(app: &App) -> bool {
	let close = |h: &Heard| match h {
		Heard::Toplevel(_, xdg_toplevel::Event::Close) => Some(()),
		_ => None,
	};
	app.last(close).is_some()
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn the_app_that_was_away_longest_makes_room() {
	let mut sh = Shell::phone();
	let (mut mail, _) = open(&mut sh, "mail", RED);
	// Alone in front, it stays.
	sh.server.s.close_oldest();
	sh.talk(&mut mail);
	assert!(!asked_to_close(&mail));
	let (mut notes, _) = open(&mut sh, "notes", GREEN);
	let (mut films, _) = open(&mut sh, "films", BLUE);
	sh.server.s.set_front(Some(mail.task));
	sh.server.s.close_oldest();
	for app in [&mut mail, &mut notes, &mut films] {
		sh.talk(app);
	}
	let all = [&mail, &notes, &films].map(asked_to_close);
	assert_eq!(all, [false, true, false]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn closing_an_app_asks_all_its_windows_and_no_others() {
	let mut sh = Shell::phone();
	let (mut mail, _) = open(&mut sh, "mail", RED);
	let (mut notes, _) = open(&mut sh, "notes", GREEN);
	sh.server.s.close_app("mail");
	sh.talk(&mut mail);
	sh.talk(&mut notes);
	assert_eq!(
		(asked_to_close(&mail), asked_to_close(&notes)),
		(true, false)
	);
	// It may ask whether to save, so it is still there.
	assert_eq!(sh.server.s.tasks.len(), 2);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_phone_that_goes_home_shows_nothing_of_its_apps() {
	let mut sh = Shell::phone();
	let (_mail, _) = open(&mut sh, "mail", RED);
	assert_eq!(colours(&mut sh, [(9, 99)]), [RED]);
	sh.server.s.go_home();
	assert_eq!(colours(&mut sh, [(9, 99)]), [EMPTY]);
	assert_eq!(sh.server.s.front_app(), None);
}

#[test]
#[cfg_attr(miri, ignore = "Miri knows no parents")]
fn whose_child_a_process_is() {
	let me = std::process::id() as i32;
	let parent = std::os::unix::process::parent_id() as i32;
	assert_eq!(parent_of(me), Some(parent));
	assert_eq!(parent_of(-5), None);
}
