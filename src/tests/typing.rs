// SPDX-License-Identifier: AGPL-3.0-or-later
//! Text fields: what the touch keyboard learns about them, and how letters get there. There are two versions of the
//! protocol: Qt speaks the older one.

use super::client::text2::{zwp_text_input_manager_v2::ZwpTextInputManagerV2, zwp_text_input_v2};
use super::client::{App, Heard, Shell, text2};
use super::{GREEN, RED, keys, open};
use crate::launcher::Key;
use wayland_client::WEnum;
use wayland_client::protocol::{wl_keyboard::WlKeyboard, wl_seat::WlSeat};
use wayland_protocols::wp::text_input::zv3::client::{
	zwp_text_input_manager_v3::ZwpTextInputManagerV3,
	zwp_text_input_v3::{self, ContentHint, ContentPurpose, ZwpTextInputV3},
};

type Field2 = zwp_text_input_v2::ZwpTextInputV2;
use text2::zwp_text_input_v2::{ContentHint as Hint2, ContentPurpose as Purpose2};

fn field(app: &App) -> ZwpTextInputV3 {
	let all = app.get::<ZwpTextInputManagerV3>();
	all.get_text_input(&app.get::<WlSeat>(), &app.hand(), ())
}
fn field2(app: &App) -> Field2 {
	let all = app.get::<ZwpTextInputManagerV2>();
	all.get_text_input(&app.get::<WlSeat>(), &app.hand(), ())
}
fn keyboard(app: &App) -> WlKeyboard {
	app.get::<WlSeat>().get_keyboard(&app.hand(), ())
}
/// What the touch keyboard was told since the last time.
fn told(sh: &mut Shell) -> Vec<String> {
	let news = sh.server.s.news().into_iter().map(|n| format!("{n:?}"));
	let about = |n: &String| n.starts_with("Keys") || n.starts_with("Sort");
	news.filter(about).collect()
}
/// All that was written into the fields of an app, and what it was told about being in one.
fn written(app: &App) -> Vec<String> {
	app.heard(|h| match h {
		Heard::Text(_, zwp_text_input_v3::Event::CommitString { text }) => text.clone(),
		Heard::Text(_, zwp_text_input_v3::Event::Done { serial }) => Some(format!("done {serial}")),
		Heard::Text(_, zwp_text_input_v3::Event::Enter { .. }) => Some("in".into()),
		Heard::Text(_, zwp_text_input_v3::Event::Leave { .. }) => Some("out".into()),
		Heard::Text2(_, zwp_text_input_v2::Event::CommitString { text }) => Some(text.clone()),
		Heard::Text2(_, zwp_text_input_v2::Event::Enter { .. }) => Some("in".into()),
		Heard::Text2(_, zwp_text_input_v2::Event::Leave { .. }) => Some("out".into()),
		Heard::Text2(_, zwp_text_input_v2::Event::InputPanelState { state, .. }) => {
			let WEnum::Value(s) = state else { return None };
			Some(format!("{s:?}"))
		}
		_ => None,
	})
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_text_field_brings_the_keyboard_and_gets_its_letters() {
	let mut sh = Shell::phone();
	let (mut app, _) = open(&mut sh, "mail", RED);
	keyboard(&app);
	let f = field(&app);
	sh.talk(&mut app);
	told(&mut sh);
	f.enable();
	sh.talk(&mut app);
	assert!(told(&mut sh).is_empty(), "it hasn't said everything yet");
	f.commit();
	sh.talk(&mut app);
	assert_eq!(told(&mut sh), ["Sort(Plain)", "Keys(true)"]);
	// Also those that no American keyboard has.
	for c in ['h', 'é', '👋'] {
		sh.server.s.typed(Key::Char(c));
	}
	sh.server.s.typed(Key::Back);
	sh.talk(&mut app);
	let want = ["in", "h", "done 1", "é", "done 1", "👋", "done 1"];
	assert_eq!(written(&app), want);
	assert_eq!(keys(&app), [(14, true), (14, false)]);
	f.disable();
	f.commit();
	sh.talk(&mut app);
	assert_eq!(told(&mut sh), ["Sort(Plain)", "Keys(false)"]);
	sh.server.s.typed(Key::Char('h'));
	sh.talk(&mut app);
	assert_eq!(written(&app), want);
	assert_eq!(keys(&app)[2..], [(35, true), (35, false)]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_older_text_field_brings_the_keyboard_and_gets_its_letters() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	keyboard(&app);
	let f = field2(&app);
	f.enable(&win.surface);
	sh.talk(&mut app);
	told(&mut sh);
	f.show_input_panel();
	sh.talk(&mut app);
	assert_eq!(told(&mut sh), ["Sort(Plain)", "Keys(true)"]);
	sh.server.s.typed(Key::Char('é'));
	sh.server.s.typed(Key::Enter);
	f.hide_input_panel();
	sh.talk(&mut app);
	assert_eq!(told(&mut sh), ["Sort(Plain)", "Keys(false)"]);
	sh.talk(&mut app);
	assert_eq!(written(&app), ["in", "Visible", "é", "Hidden"]);
	assert_eq!(keys(&app), [(28, true), (28, false)]);
	f.show_input_panel();
	f.disable(&win.surface);
	sh.talk(&mut app);
	let want = ["Sort(Plain)", "Keys(true)", "Sort(Plain)", "Keys(false)"];
	assert_eq!(told(&mut sh), want);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn the_keyboard_learns_what_a_field_is_for() {
	let mut sh = Shell::phone();
	let (mut app, _) = open(&mut sh, "mail", RED);
	let f = field(&app);
	told(&mut sh);
	use {ContentHint as H, ContentPurpose as P};
	for (hint, purpose, want) in [
		(H::None, P::Normal, "Plain"),
		(H::Spellcheck, P::Email, "Plain"),
		(H::None, P::Password, "Quiet"),
		(H::None, P::Pin, "Quiet"),
		(H::None, P::Digits, "Quiet"),
		(H::None, P::Phone, "Quiet"),
		(H::None, P::Date, "Quiet"),
		(H::HiddenText, P::Normal, "Quiet"),
		(H::SensitiveData, P::Terminal, "Quiet"),
		(H::None, P::Terminal, "Terminal"),
	] {
		f.enable();
		f.set_content_type(hint, purpose);
		f.commit();
		sh.talk(&mut app);
		let want = [&format!("Sort({want})"), "Keys(true)"];
		assert_eq!(told(&mut sh)[..], want, "{hint:?}, {purpose:?}");
	}
	// The next one says nothing about itself.
	f.enable();
	f.commit();
	sh.talk(&mut app);
	assert_eq!(told(&mut sh), ["Sort(Plain)", "Keys(true)"]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn the_keyboard_learns_what_an_older_field_is_for() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let f = field2(&app);
	for (hint, purpose, want) in [
		(Hint2::None, Purpose2::Normal, "Plain"),
		(Hint2::None, Purpose2::Url, "Plain"),
		(Hint2::None, Purpose2::Password, "Quiet"),
		(Hint2::None, Purpose2::Digits, "Quiet"),
		(Hint2::HiddenText, Purpose2::Normal, "Quiet"),
		(Hint2::None, Purpose2::Terminal, "Terminal"),
	] {
		f.enable(&win.surface);
		f.set_content_type(hint, purpose);
		told(&mut sh);
		f.show_input_panel();
		sh.talk(&mut app);
		let news = told(&mut sh);
		let want = [&format!("Sort({want})"), "Keys(true)"];
		assert!(
			news.ends_with(&want.map(String::from)),
			"{hint:?}, {purpose:?}: {news:?}"
		);
		f.disable(&win.surface);
		sh.talk(&mut app);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_field_that_turns_into_a_password_is_one_at_once() {
	let mut sh = Shell::phone();
	let (mut app, _) = open(&mut sh, "mail", RED);
	let f = field(&app);
	f.enable();
	f.commit();
	sh.talk(&mut app);
	told(&mut sh);
	f.set_content_type(ContentHint::HiddenText, ContentPurpose::Password);
	f.commit();
	sh.talk(&mut app);
	assert_eq!(told(&mut sh), ["Sort(Quiet)"]);
	// Where the cursor is changes with every letter, and isn't worth a word.
	f.set_cursor_rectangle(1, 2, 3, 4);
	f.commit();
	sh.talk(&mut app);
	assert_eq!(told(&mut sh), [""; 0]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_older_field_that_turns_into_a_password_is_one_at_once() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let f = field2(&app);
	f.enable(&win.surface);
	f.show_input_panel();
	sh.talk(&mut app);
	told(&mut sh);
	f.set_content_type(Hint2::HiddenText, Purpose2::Password);
	sh.talk(&mut app);
	assert_eq!(told(&mut sh), ["Sort(Quiet)"]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_field_out_of_sight_neither_gets_letters_nor_the_keyboard() {
	let mut sh = Shell::phone();
	let (mut mail, win) = open(&mut sh, "mail", RED);
	let (one, two) = (field(&mail), field2(&mail));
	one.enable();
	one.commit();
	sh.talk(&mut mail);
	assert!(told(&mut sh).contains(&"Keys(true)".into()));
	let (mut notes, _) = open(&mut sh, "notes", GREEN);
	assert_eq!(told(&mut sh).last().unwrap(), "Keys(false)");
	one.enable();
	one.set_content_type(ContentHint::None, ContentPurpose::Password);
	one.commit();
	two.enable(&win.surface);
	two.show_input_panel();
	sh.talk(&mut mail);
	assert_eq!(told(&mut sh), [""; 0]);
	field(&notes);
	sh.talk(&mut notes);
	sh.server.s.typed(Key::Char('x'));
	sh.talk(&mut mail);
	sh.talk(&mut notes);
	assert_eq!(written(&notes), ["in"], "its field isn't in use");
	assert!(!written(&mail).contains(&"x".into()));
	assert_eq!(
		written(&mail)[..4],
		["in", "in", "out", "out"],
		"both of its fields"
	);
	// A field that was closed is forgotten.
	one.destroy();
	two.destroy();
	sh.talk(&mut mail);
	sh.server.s.set_front(Some(mail.task));
	sh.server.s.typed(Key::Char('x'));
	sh.talk(&mut mail);
	assert!(!written(&mail).contains(&"x".into()));
}
