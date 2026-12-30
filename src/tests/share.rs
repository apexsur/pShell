// SPDX-License-Identifier: AGPL-3.0-or-later
//! What goes from one app to another: copied, marked, or dragged.

use super::client::{App, Heard, Shell, Window};
use super::{GREEN, RED, open};
use crate::launcher::Touch;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use wayland_client::WEnum;
use wayland_client::protocol::{
	wl_data_device, wl_data_device::WlDataDevice, wl_data_device_manager::DndAction,
	wl_data_device_manager::WlDataDeviceManager, wl_data_offer, wl_data_offer::WlDataOffer,
	wl_data_source, wl_data_source::WlDataSource, wl_seat::WlSeat,
};
use wayland_protocols::wp::primary_selection::zv1::client::{
	zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
	zwp_primary_selection_device_v1, zwp_primary_selection_offer_v1,
	zwp_primary_selection_source_v1,
};

const TEXT: &str = "text/plain";

fn device(app: &App) -> WlDataDevice {
	let all = app.get::<WlDataDeviceManager>();
	all.get_data_device(&app.get::<WlSeat>(), &app.hand(), ())
}
fn source(app: &App) -> WlDataSource {
	let s = app
		.get::<WlDataDeviceManager>()
		.create_data_source(&app.hand(), ());
	s.offer(TEXT.into());
	s
}
/// What an app was last told that it could paste, and whether anything.
fn pasteable(app: &App) -> Option<WlDataOffer> {
	app.last(|h| match h {
		Heard::Device(_, wl_data_device::Event::Selection { id }) => Some(id.clone()),
		_ => None,
	})
	.flatten()
}
/// The kinds that something comes in.
fn kinds(app: &App, of: &WlDataOffer) -> Vec<String> {
	app.heard(|h| match h {
		Heard::Offer(o, wl_data_offer::Event::Offer { mime_type }) if o == of => {
			Some(mime_type.clone())
		}
		_ => None,
	})
}
/// The app that has something writes it to whoever has asked.
fn gives(app: &App, text: &str) {
	let to = app.last(|h| match h {
		Heard::Source(_, wl_data_source::Event::Send { fd, .. }) => fd.try_clone().ok(),
		Heard::Mark(_, zwp_primary_selection_source_v1::Event::Send { fd, .. }) => {
			fd.try_clone().ok()
		}
		_ => None,
	});
	let mut f = std::fs::File::from(to.expect("it was asked"));
	f.write_all(text.as_bytes()).unwrap();
}
/// How often the app heard that nobody wants what it had.
fn cancelled(app: &App, what: &WlDataSource) -> usize {
	let gone = |h: &Heard| match h {
		Heard::Source(s, wl_data_source::Event::Cancelled) if s == what => Some(()),
		_ => None,
	};
	app.heard(gone).len()
}
/// All that is in a pipe of which every other end is closed.
fn all_of(mut from: std::io::PipeReader, app: App) -> String {
	// What the app has heard holds an end of it too.
	drop(app);
	let mut out = String::new();
	from.read_to_string(&mut out).unwrap();
	out
}

// --- the clipboard ------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn what_one_app_copies_another_can_paste() {
	let mut sh = Shell::phone();
	let (mut mail, _) = open(&mut sh, "mail", RED);
	device(&mail).set_selection(Some(&source(&mail)), 0);
	sh.talk(&mut mail);
	let (mut notes, _) = open(&mut sh, "notes", GREEN);
	device(&notes);
	sh.talk(&mut notes);
	assert!(pasteable(&notes).is_none(), "it asked too late");
	sh.server.s.set_front(Some(mail.task));
	sh.server.s.set_front(Some(notes.task));
	sh.talk(&mut notes);
	let offer = pasteable(&notes).expect("something to paste");
	assert_eq!(kinds(&notes, &offer), [TEXT]);
	let (from, to) = std::io::pipe().unwrap();
	offer.receive(TEXT.into(), to.as_fd());
	sh.talk(&mut notes);
	drop(to);
	sh.talk(&mut mail);
	gives(&mail, "hello");
	assert_eq!(all_of(from, mail), "hello");
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn what_the_shell_copied_can_be_pasted() {
	let mut sh = Shell::phone();
	let (mut app, _) = open(&mut sh, "mail", RED);
	device(&app);
	sh.talk(&mut app);
	sh.server
		.s
		.copy("image/png", b"a picture".as_slice().into());
	sh.talk(&mut app);
	let offer = pasteable(&app).expect("something to paste");
	assert_eq!(kinds(&app, &offer), ["image/png"]);
	for (kind, want) in [("image/png", "a picture"), (TEXT, "")] {
		let (mut from, to) = std::io::pipe().unwrap();
		offer.receive(kind.into(), to.as_fd());
		sh.talk(&mut app);
		drop(to);
		let mut got = String::new();
		from.read_to_string(&mut got).unwrap();
		assert_eq!(got, want, "as {kind}");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn only_the_app_in_front_changes_what_was_copied() {
	let mut sh = Shell::phone();
	let (mut mail, _) = open(&mut sh, "mail", RED);
	let (first, at) = (source(&mail), device(&mail));
	at.set_selection(Some(&first), 0);
	sh.talk(&mut mail);
	let (mut notes, _) = open(&mut sh, "notes", GREEN);
	let second = source(&mail);
	at.set_selection(Some(&second), 0);
	sh.talk(&mut mail);
	assert_eq!(cancelled(&mail, &first), 0, "it is still what was copied");
	let third = source(&notes);
	device(&notes).set_selection(Some(&third), 0);
	sh.talk(&mut notes);
	sh.talk(&mut mail);
	assert_eq!(cancelled(&mail, &first), 1);
	assert!(pasteable(&notes).is_some());
	// Something the shell copies takes its place too.
	sh.server.s.copy("image/png", b"".as_slice().into());
	sh.talk(&mut notes);
	assert_eq!(cancelled(&notes, &third), 1);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn what_is_marked_in_one_app_can_be_pasted_with_the_middle_button() {
	let mut sh = Shell::desktop();
	let (mut mail, _) = open(&mut sh, "mail", RED);
	let mark = |app: &App| {
		let all = app.get::<ZwpPrimarySelectionDeviceManagerV1>();
		(all.get_device(&app.get(), &app.hand(), ()), all)
	};
	let (at, all) = mark(&mail);
	let source = all.create_source(&mail.hand(), ());
	source.offer(TEXT.into());
	at.set_selection(Some(&source), 0);
	sh.talk(&mut mail);
	let mut notes = sh.start("notes");
	mark(&notes);
	let win = notes.window();
	sh.talk(&mut notes);
	notes.show(&win, (400, 300), GREEN);
	sh.talk(&mut notes);
	let offer = notes.last(|h| match h {
		Heard::MarkDevice(_, zwp_primary_selection_device_v1::Event::Selection { id }) => {
			Some(id.clone())
		}
		_ => None,
	});
	let offer = offer.flatten().expect("something to paste");
	let kinds = notes.heard(|h| match h {
		Heard::MarkOffer(_, zwp_primary_selection_offer_v1::Event::Offer { mime_type }) => {
			Some(mime_type.clone())
		}
		_ => None,
	});
	assert_eq!(kinds, [TEXT]);
	let (from, to) = std::io::pipe().unwrap();
	offer.receive(TEXT.into(), to.as_fd());
	sh.talk(&mut notes);
	drop(to);
	sh.talk(&mut mail);
	gives(&mail, "marked");
	assert_eq!(all_of(from, mail), "marked");
}

// --- dragging -----------------------------------------------------------

/// Two windows beside each other, and the number of each.
fn two(sh: &mut Shell) -> [(App, Window, u32); 2] {
	let (mail, a) = open(sh, "mail", RED);
	let (notes, b) = open(sh, "notes", GREEN);
	let ids: Vec<u32> = sh.server.s.windows().iter().map(|w| w.task).collect();
	for (id, x) in ids.iter().zip([50, 650]) {
		let r = crate::draw::surface::Rect::new(x, 100, 400, 300);
		sh.server.s.place_win(*id, r, false);
	}
	[(mail, a, ids[0]), (notes, b, ids[1])]
}
/// What an app heard about something that is dragged over it.
fn dragged(app: &App) -> Vec<String> {
	app.heard(|h| match h {
		Heard::Device(_, wl_data_device::Event::Enter { x, y, .. }) => Some(format!("in {x} {y}")),
		Heard::Device(_, wl_data_device::Event::Motion { x, y, .. }) => Some(format!("at {x} {y}")),
		Heard::Device(_, wl_data_device::Event::Leave) => Some("out".into()),
		Heard::Device(_, wl_data_device::Event::Drop) => Some("drop".into()),
		_ => None,
	})
}
fn over(app: &App) -> Option<WlDataOffer> {
	app.last(|h| match h {
		Heard::Device(_, wl_data_device::Event::Enter { id, .. }) => Some(id.clone()),
		_ => None,
	})
	.flatten()
}
/// What the app that something is dragged from heard about it.
fn progress(app: &App) -> Vec<String> {
	app.heard(|h| match h {
		Heard::Source(_, wl_data_source::Event::Target { mime_type }) => {
			Some(mime_type.clone().unwrap_or("nobody".into()))
		}
		Heard::Source(_, wl_data_source::Event::Action { dnd_action }) => {
			let one = [(DndAction::Copy, "copy"), (DndAction::Move, "move")];
			let is = |a: &&(DndAction, _)| *dnd_action == WEnum::Value(a.0);
			Some(one.iter().find(is).map_or("nothing", |a| a.1).into())
		}
		Heard::Source(_, wl_data_source::Event::DndDropPerformed) => Some("dropped".into()),
		Heard::Source(_, wl_data_source::Event::DndFinished) => Some("finished".into()),
		Heard::Source(_, wl_data_source::Event::Cancelled) => Some("cancelled".into()),
		_ => None,
	})
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn something_is_dragged_from_one_window_to_another() {
	let mut sh = Shell::desktop();
	let [(mut mail, from, a), (mut notes, _, b)] = two(&mut sh);
	device(&notes);
	sh.talk(&mut notes);
	sh.server.s.pointer_on(a, 100.0, 200.0);
	sh.server.s.pointer_button(272, true);
	let s = source(&mail);
	s.set_actions(DndAction::Copy | DndAction::Move);
	device(&mail).start_drag(Some(&s), &from.surface, None, 0);
	sh.talk(&mut mail);
	sh.server.s.pointer_on(b, 660.0, 120.0);
	sh.server.s.pointer_on(b, 670.0, 140.0);
	sh.talk(&mut notes);
	assert_eq!(dragged(&notes), ["in 10 20", "at 20 40"]);
	let offer = over(&notes).expect("something");
	assert_eq!(kinds(&notes, &offer), [TEXT]);
	offer.accept(0, Some(TEXT.into()));
	offer.set_actions(DndAction::Move | DndAction::Ask, DndAction::Move);
	sh.talk(&mut notes);
	sh.server.s.pointer_button(272, false);
	assert!(!sh.server.s.dragging());
	sh.talk(&mut notes);
	assert_eq!(dragged(&notes)[2..], ["drop", "out"]);
	offer.finish();
	sh.talk(&mut notes);
	sh.talk(&mut mail);
	assert_eq!(progress(&mail), [TEXT, "move", "dropped", "finished"]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn something_dropped_where_nobody_takes_it_goes_back() {
	// Beside every window, and on one that doesn't want it.
	for on in [false, true] {
		let mut sh = Shell::desktop();
		let [(mut mail, from, a), (mut notes, _, b)] = two(&mut sh);
		device(&notes);
		sh.talk(&mut notes);
		sh.server.s.finger_on(a, Touch::Down, 1, 100.0, 200.0);
		device(&mail).start_drag(Some(&source(&mail)), &from.surface, None, 0);
		sh.talk(&mut mail);
		let (win, x) = if on { (b, 660.0) } else { (0, 600.0) };
		sh.server.s.finger_on(win, Touch::Move, 1, x, 120.0);
		sh.server.s.finger_on(win, Touch::Up, 1, x, 120.0);
		assert!(!sh.server.s.dragging());
		sh.talk(&mut mail);
		sh.talk(&mut notes);
		assert_eq!(progress(&mail), ["cancelled"], "on a window: {on}");
		assert!(!dragged(&notes).contains(&"drop".into()));
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_app_can_drag_something_for_itself_alone() {
	let mut sh = Shell::desktop();
	let [(mut mail, from, a), (mut notes, _, b)] = two(&mut sh);
	device(&notes);
	sh.talk(&mut notes);
	sh.server.s.pointer_on(a, 100.0, 200.0);
	sh.server.s.pointer_button(272, true);
	device(&mail).start_drag(None, &from.surface, None, 0);
	sh.talk(&mut mail);
	sh.server.s.pointer_on(b, 660.0, 120.0);
	sh.server.s.pointer_on(a, 60.0, 120.0);
	sh.server.s.pointer_button(272, false);
	sh.talk(&mut notes);
	sh.talk(&mut mail);
	assert!(dragged(&notes).is_empty(), "it is none of its business");
	assert_eq!(dragged(&mail), ["in 10 20", "drop", "out"]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_drag_ends_with_the_app_it_came_from() {
	let mut sh = Shell::desktop();
	let [(mut mail, from, a), (mut notes, _, b)] = two(&mut sh);
	device(&notes);
	sh.talk(&mut notes);
	sh.server.s.pointer_on(a, 100.0, 200.0);
	sh.server.s.pointer_button(272, true);
	device(&mail).start_drag(Some(&source(&mail)), &from.surface, None, 0);
	sh.talk(&mut mail);
	sh.server.s.pointer_on(b, 660.0, 120.0);
	sh.ends(mail);
	sh.talk(&mut notes);
	assert!(!sh.server.s.dragging());
	assert_eq!(dragged(&notes), ["in 10 20", "out"]);
}
