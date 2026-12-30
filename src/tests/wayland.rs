// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Wayland server, as apps see it: what they are told, and what of theirs is shown.

mod client;
mod nonsense;
mod share;
mod starting;
mod typing;
mod wishes;

use super::{Look, Region, key_for};
use crate::draw::cursor::Shape;
use crate::draw::surface::Rect;
use crate::launcher::{Key, Touch};
use client::{App, EMPTY, Heard, Shell, Window};
use wayland_client::protocol::{
	wl_callback, wl_data_device_manager::WlDataDeviceManager, wl_keyboard, wl_seat::WlSeat, wl_shm,
	wl_subcompositor, wl_subcompositor::WlSubcompositor, wl_touch,
};
use wayland_client::{Proxy, WEnum};
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use wayland_protocols::xdg::shell::client::{
	xdg_popup, xdg_surface,
	xdg_toplevel::{
		ResizeEdge,
		State::{Activated, Maximized},
	},
	xdg_wm_base,
	xdg_wm_base::XdgWmBase,
};

const RED: u32 = 0xffff_0000;
const GREEN: u32 = 0xff00_ff00;
const BLUE: u32 = 0xff00_00ff;

/// An app that was tapped and has drawn its window, all in one colour. It fills a phone's screen between the bars.
fn open(sh: &mut Shell, name: &str, colour: u32) -> (App, Window) {
	let mut app = sh.start(name);
	let win = app.window();
	sh.talk(&mut app);
	let (w, h, _) = app.told(&win).expect("a size");
	let size = if (w, h) == (0, 0) { (400, 300) } else { (w, h) };
	app.show(&win, size, colour);
	sh.talk(&mut app);
	(app, win)
}
/// Whether the shell learned this since it was last asked, such as `Gone("mail")`.
fn learns(sh: &mut Shell, what: &str) -> bool {
	let news = sh.server.s.news();
	news.iter().any(|n| format!("{n:?}") == what)
}
/// The colours at these places of a phone's screen.
fn colours<const N: usize>(sh: &mut Shell, at: [(i32, i32); N]) -> [u32; N] {
	let p = sh.picture();
	at.map(|(x, y)| p.px[(y * p.w + x) as usize])
}
/// How often it heard that it may draw again.
fn frames(app: &App) -> usize {
	let done = |h: &Heard| match h {
		Heard::Callback(_, wl_callback::Event::Done { .. }) => Some(()),
		_ => None,
	};
	app.heard(done).len()
}
/// The keys that went down (`true`) and up.
fn keys(app: &App) -> Vec<(u32, bool)> {
	app.heard(|h| match h {
		Heard::Keyboard(_, wl_keyboard::Event::Key { key, state, .. }) => {
			Some((*key, *state == WEnum::Value(wl_keyboard::KeyState::Pressed)))
		}
		_ => None,
	})
}
/// Where fingers went down, on which surface, and which finger came up.
fn fingers(app: &App) -> Vec<String> {
	app.heard(|h| match h {
		Heard::Touch(_, wl_touch::Event::Down { id, x, y, .. }) => {
			Some(format!("{id} down at {x}, {y}"))
		}
		Heard::Touch(_, wl_touch::Event::Up { id, .. }) => Some(format!("{id} up")),
		_ => None,
	})
}

/// Where the shell put menus, and how large.
fn places(app: &App) -> Vec<(i32, i32, i32, i32)> {
	app.heard(|h| match h {
		Heard::Popup(
			_,
			xdg_popup::Event::Configure {
				x,
				y,
				width,
				height,
			},
		) => Some((*x, *y, *width, *height)),
		_ => None,
	})
}
/// The app says that something is dragged out of this window.
fn drag(app: &App, from: &Window) {
	let all = app.get::<WlDataDeviceManager>();
	let device = all.get_data_device(&app.get(), &app.hand(), ());
	let source = all.create_data_source(&app.hand(), ());
	source.offer("text/plain".into());
	device.start_drag(Some(&source), &from.surface, None, 0);
}
/// What `App::error` says after this mistake.
fn wrong(about: &impl Proxy, what: impl Into<u32>) -> Option<(String, u32)> {
	Some((about.id().interface().name.into(), what.into()))
}

// --- a phone ------------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_app_fills_the_screen_between_the_bars() {
	let mut sh = Shell::phone();
	let mut app = sh.start("mail");
	let win = app.window();
	sh.talk(&mut app);
	assert_eq!(app.told(&win), Some((360, 648, vec![Maximized, Activated])));
	assert!(!learns(&mut sh, r#"Ready("mail")"#), "it hasn't drawn");
	app.show(&win, (360, 648), RED);
	sh.talk(&mut app);
	assert!(learns(&mut sh, r#"Ready("mail")"#));
	let corners = [(0, 48), (719, 48), (0, 1343), (719, 1343)];
	assert_eq!(colours(&mut sh, corners), [RED; 4]);
	assert_eq!(colours(&mut sh, [(0, 47), (0, 1344)]), [0; 2], "the bars");
	assert_eq!(app.error(), None);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_app_that_nobody_sees_isnt_told_to_draw() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	assert_eq!(frames(&app), 0, "nothing was on the screen yet");
	sh.picture();
	sh.talk(&mut app);
	assert_eq!(frames(&app), 1);
	sh.server.s.go_home();
	app.show(&win, (360, 648), GREEN);
	sh.talk(&mut app);
	assert_eq!(colours(&mut sh, [(9, 99)]), [EMPTY]);
	sh.talk(&mut app);
	assert_eq!(frames(&app), 1);
	// Back in front, it goes on.
	sh.server.s.set_front(Some(app.task));
	assert_eq!(colours(&mut sh, [(9, 99)]), [GREEN]);
	sh.talk(&mut app);
	assert_eq!(frames(&app), 2);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_finger_lands_where_it_is_on_the_window() {
	let mut sh = Shell::phone();
	let (mut app, _) = open(&mut sh, "mail", RED);
	app.get::<WlSeat>().get_touch(&app.hand(), ());
	sh.talk(&mut app);
	sh.server.s.finger(Touch::Down, 7, 100.0, 248.0);
	sh.server.s.finger(Touch::Up, 7, 100.0, 248.0);
	// On the status bar it is none of the app's business.
	sh.server.s.finger(Touch::Down, 8, 100.0, 20.0);
	sh.talk(&mut app);
	assert_eq!(fingers(&app), ["7 down at 50, 100", "7 up"]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn only_the_app_in_front_hears_what_is_typed() {
	let mut sh = Shell::phone();
	let (mut mail, _) = open(&mut sh, "mail", RED);
	mail.get::<WlSeat>().get_keyboard(&mail.hand(), ());
	sh.talk(&mut mail);
	sh.server.s.typed(Key::Char('a'));
	let (mut notes, _) = open(&mut sh, "notes", GREEN);
	notes.get::<WlSeat>().get_keyboard(&notes.hand(), ());
	sh.talk(&mut notes);
	sh.server.s.typed(Key::Char('b'));
	sh.talk(&mut mail);
	sh.talk(&mut notes);
	assert_eq!(keys(&mail), [(30, true), (30, false)]);
	assert_eq!(keys(&notes), [(48, true), (48, false)]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_menu_opens_below_its_button_and_a_tap_beside_it_closes_it() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	app.get::<WlSeat>().get_touch(&app.hand(), ());
	let menu = app.menu(&win, Rect::new(10, 20, 30, 10), (100, 50));
	sh.talk(&mut app);
	assert_eq!(places(&app), [(10, 30, 100, 50)]);
	app.ack(&menu.xdg);
	app.draw(&menu.surface, (100, 50), BLUE);
	sh.talk(&mut app);
	// From 10 to 110, and from 30 to 80, both twice as many pixels, below the status bar.
	let edges = [(20, 108), (219, 207), (19, 108), (220, 207), (20, 107)];
	assert_eq!(colours(&mut sh, edges), [BLUE, BLUE, RED, RED, RED]);
	sh.server.s.finger(Touch::Down, 1, 600.0, 1200.0);
	sh.talk(&mut app);
	let closed = |h: &Heard| match h {
		Heard::Popup(p, xdg_popup::Event::PopupDone) => Some(*p == menu.popup),
		_ => None,
	};
	assert_eq!(app.heard(closed), [true]);
	assert!(fingers(&app).is_empty(), "the window isn't meant");
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_part_of_a_window_is_drawn_on_it() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "films", RED);
	let film = app.surface();
	let parts = app.get::<WlSubcompositor>();
	let part = parts.get_subsurface(&film, &win.surface, &app.hand(), ());
	part.set_position(10, 20);
	app.draw(&film, (30, 40), BLUE);
	win.surface.commit();
	sh.talk(&mut app);
	let edges = [(20, 88), (79, 167), (19, 88), (80, 167)];
	assert_eq!(colours(&mut sh, edges), [BLUE, BLUE, RED, RED]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_app_ends_with_its_last_window() {
	let mut sh = Shell::phone();
	let (mut app, one) = open(&mut sh, "mail", RED);
	let two = app.window();
	sh.talk(&mut app);
	app.show(&two, (360, 648), GREEN);
	sh.talk(&mut app);
	for (win, left) in [(two, RED), (one, EMPTY)] {
		assert!(!learns(&mut sh, r#"Gone("mail")"#));
		win.top.destroy();
		win.xdg.destroy();
		win.surface.destroy();
		sh.talk(&mut app);
		assert_eq!(colours(&mut sh, [(9, 99)]), [left]);
	}
	assert!(learns(&mut sh, r#"Gone("mail")"#));
	assert_eq!(sh.server.s.front_app(), None);
}

// --- apps that go wrong -------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_app_that_crashes_leaves_nothing_behind() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let seat = app.get::<WlSeat>();
	seat.get_keyboard(&app.hand(), ());
	seat.get_touch(&app.hand(), ());
	seat.get_pointer(&app.hand(), ());
	let menu = app.menu(&win, Rect::new(10, 20, 30, 10), (100, 50));
	sh.talk(&mut app);
	app.ack(&menu.xdg);
	app.draw(&menu.surface, (100, 50), BLUE);
	let part = app.surface();
	let parts = app.get::<WlSubcompositor>();
	parts.get_subsurface(&part, &win.surface, &app.hand(), ());
	app.draw(&part, (30, 40), GREEN);
	sh.talk(&mut app);
	// In the middle of everything, with a finger on it, the pointer over it, and the keys.
	sh.server.s.pointer_to(30.0, 120.0);
	sh.server.s.finger(Touch::Down, 1, 30.0, 120.0);
	let s = &sh.server.s;
	assert_eq!((s.surfs.len(), s.order.len(), s.fingers.len()), (3, 2, 1));
	assert!(s.focus.is_some() && s.over.is_some());
	drop(app);
	sh.server.read();
	assert!(learns(&mut sh, r#"Gone("mail")"#));
	let s = &sh.server.s;
	assert_eq!((s.surfs.len(), s.order.len(), s.fingers.len()), (0, 0, 0));
	assert_eq!((s.keyboards.len(), s.touches.len()), (0, 0));
	assert_eq!((s.pointers.len(), s.tasks.len()), (0, 0));
	assert!(s.focus.is_none() && s.over.is_none());
	assert_eq!(colours(&mut sh, [(9, 99)]), [EMPTY]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_picture_that_cant_be_ends_its_app_and_no_other() {
	let mut sh = Shell::phone();
	let (mut mail, win) = open(&mut sh, "mail", RED);
	let (mut bad, _) = open(&mut sh, "bad", GREEN);
	// Its rows are shorter than it is wide.
	let format = wl_shm::Format::Argb8888;
	(bad.memory(&[BLUE; 100])).create_buffer(0, 10, 10, 36, format, &bad.hand(), ());
	sh.talk(&mut bad);
	let number = wl_shm::Error::InvalidStride as u32;
	assert_eq!(bad.error(), Some(("wl_shm_pool".into(), number)));
	sh.server.read();
	assert!(learns(&mut sh, r#"Gone("bad")"#));
	sh.server.s.set_front(Some(mail.task));
	mail.show(&win, (360, 648), BLUE);
	sh.talk(&mut mail);
	assert_eq!(colours(&mut sh, [(9, 99)]), [BLUE]);
	assert_eq!(mail.error(), None);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_picture_that_is_larger_than_its_memory_shows_what_there_is() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	// Memory for the upper half.
	let format = wl_shm::Format::Argb8888;
	let half = app.memory(&vec![BLUE; 720 * 648]);
	let picture = half.create_buffer(0, 720, 1296, 720 * 4, format, &app.hand(), ());
	win.surface.attach(Some(&picture), 0, 0);
	win.surface.damage_buffer(0, 0, 720, 1296);
	win.surface.commit();
	sh.talk(&mut app);
	let [above, below] = colours(&mut sh, [(9, 48 + 647), (9, 48 + 648)]);
	assert_eq!(above, BLUE);
	assert_ne!(below, BLUE);
}

// --- a surface is one thing at a time -----------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn nothing_is_a_part_twice() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let (s, parts) = (app.surface(), app.get::<WlSubcompositor>());
	parts.get_subsurface(&s, &win.surface, &app.hand(), ());
	parts.get_subsurface(&s, &win.surface, &app.hand(), ());
	sh.talk(&mut app);
	assert_eq!(
		app.error(),
		wrong(&parts, wl_subcompositor::Error::BadSurface)
	);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn nothing_is_a_part_of_itself() {
	for between in [0, 1, 3] {
		let mut sh = Shell::phone();
		let mut app = sh.start("mail");
		let parts = app.get::<WlSubcompositor>();
		let first = app.surface();
		let mut last = first.clone();
		for _ in 0..between {
			let next = app.surface();
			parts.get_subsurface(&next, &last, &app.hand(), ());
			last = next;
		}
		sh.talk(&mut app);
		assert_eq!(app.error(), None);
		parts.get_subsurface(&first, &last, &app.hand(), ());
		sh.talk(&mut app);
		let want = wrong(&parts, wl_subcompositor::Error::BadParent);
		assert_eq!(app.error(), want, "{between} between");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_window_that_was_closed_isnt_a_part_of_its_menu() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let menu = app.menu(&win, Rect::new(10, 20, 30, 10), (100, 50));
	win.top.destroy();
	let parts = app.get::<WlSubcompositor>();
	parts.get_subsurface(&win.surface, &menu.surface, &app.hand(), ());
	sh.talk(&mut app);
	assert_eq!(
		app.error(),
		wrong(&parts, wl_subcompositor::Error::BadParent)
	);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_menu_isnt_opened_from_one_of_its_own() {
	for between in [0, 1] {
		let mut sh = Shell::phone();
		let (mut app, win) = open(&mut sh, "mail", RED);
		let wm = app.get::<XdgWmBase>();
		let place = wm.create_positioner(&app.hand(), ());
		place.set_size(100, 50);
		let menu = app.menu(&win, Rect::new(10, 20, 30, 10), (100, 50));
		let mut last = menu.xdg.clone();
		for _ in 0..between {
			let next = wm.get_xdg_surface(&app.surface(), &app.hand(), ());
			next.get_popup(Some(&last), &place, &app.hand(), ());
			last = next;
		}
		menu.popup.destroy();
		sh.talk(&mut app);
		assert_eq!(app.error(), None);
		menu.xdg.get_popup(Some(&last), &place, &app.hand(), ());
		sh.talk(&mut app);
		let want = wrong(&wm, xdg_wm_base::Error::InvalidPopupParent);
		assert_eq!(app.error(), want, "{between} between");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_window_isnt_a_part_as_well() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let parts = app.get::<WlSubcompositor>();
	parts.get_subsurface(&win.surface, &app.surface(), &app.hand(), ());
	sh.talk(&mut app);
	assert_eq!(
		app.error(),
		wrong(&parts, wl_subcompositor::Error::BadSurface)
	);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_part_isnt_a_window_as_well() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let (s, parts) = (app.surface(), app.get::<WlSubcompositor>());
	parts.get_subsurface(&s, &win.surface, &app.hand(), ());
	let wm = app.get::<XdgWmBase>();
	wm.get_xdg_surface(&s, &app.hand(), ());
	sh.talk(&mut app);
	assert_eq!(app.error(), wrong(&wm, xdg_wm_base::Error::Role));
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_part_isnt_made_a_window_or_a_menu_later() {
	for menu in [false, true] {
		let mut sh = Shell::phone();
		let (mut app, win) = open(&mut sh, "mail", RED);
		let (s, wm) = (app.surface(), app.get::<XdgWmBase>());
		let xdg = wm.get_xdg_surface(&s, &app.hand(), ());
		let parts = app.get::<WlSubcompositor>();
		parts.get_subsurface(&s, &win.surface, &app.hand(), ());
		if menu {
			let place = wm.create_positioner(&app.hand(), ());
			xdg.get_popup(Some(&win.xdg), &place, &app.hand(), ());
		} else {
			xdg.get_toplevel(&app.hand(), ());
		}
		sh.talk(&mut app);
		let want = wrong(&xdg, xdg_surface::Error::AlreadyConstructed);
		assert_eq!(app.error(), want, "a menu: {menu}");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_part_that_was_taken_away_can_go_elsewhere() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let (s, parts) = (app.surface(), app.get::<WlSubcompositor>());
	let first = parts.get_subsurface(&s, &win.surface, &app.hand(), ());
	app.draw(&s, (10, 10), BLUE);
	win.surface.commit();
	sh.talk(&mut app);
	assert_eq!(colours(&mut sh, [(0, 48), (40, 88)]), [BLUE, RED]);
	first.destroy();
	let again = parts.get_subsurface(&s, &win.surface, &app.hand(), ());
	again.set_position(20, 20);
	app.draw(&s, (10, 10), BLUE);
	win.surface.commit();
	sh.talk(&mut app);
	assert_eq!(app.error(), None);
	assert_eq!(colours(&mut sh, [(0, 48), (40, 88)]), [RED, BLUE]);
}

// --- numbers beyond any screen ------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_part_that_is_far_away_is_out_of_sight() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let (s, parts) = (app.surface(), app.get::<WlSubcompositor>());
	let part = parts.get_subsurface(&s, &win.surface, &app.hand(), ());
	app.draw(&s, (400, 700), BLUE);
	for (x, y) in [(i32::MAX, 0), (i32::MIN, 0), (0, i32::MAX), (0, i32::MIN)] {
		part.set_position(x, y);
		win.surface.commit();
		sh.talk(&mut app);
		let corners = [(0, 48), (719, 48), (0, 1343), (719, 1343)];
		assert_eq!(colours(&mut sh, corners), [RED; 4], "at {x}, {y}");
	}
	part.set_position(0, 0);
	win.surface.commit();
	sh.talk(&mut app);
	assert_eq!(colours(&mut sh, [(0, 48)]), [BLUE]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_menu_stays_on_the_screen_wherever_its_button_is() {
	const FAR: i32 = i32::MAX;
	for (x, y) in [(FAR, FAR), (-FAR, -FAR), (FAR, -FAR)] {
		let mut sh = Shell::phone();
		let (mut app, win) = open(&mut sh, "mail", RED);
		app.menu(&win, Rect::new(x, y, FAR, FAR), (100, 50));
		sh.talk(&mut app);
		let at = places(&app);
		let [(x, y, 100, 50)] = at[..] else {
			panic!("{at:?}")
		};
		assert!((0..=260).contains(&x) && (0..=598).contains(&y), "{x}, {y}");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_window_is_as_large_as_its_picture_whatever_it_says() {
	const FAR: i32 = i32::MAX;
	let mut sh = Shell::desktop();
	let mut app = sh.start("mail");
	let win = app.window();
	sh.talk(&mut app);
	for (x, y, w, h) in [
		(FAR, FAR, FAR, FAR),
		(-FAR, -FAR, FAR, FAR),
		(0, 0, FAR, FAR),
	] {
		win.xdg.set_window_geometry(x, y, w, h);
		app.show(&win, (400, 300), RED);
		sh.talk(&mut app);
		let r = sh.server.s.windows()[0].rect;
		assert_eq!((r.w, r.h), (400, 300));
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_piece_beyond_the_picture_shows_nothing() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let all = app.get::<WpViewporter>();
	let view = all.get_viewport(&win.surface, &app.hand(), ());
	view.set_destination(360, 648);
	for (x, y, scale) in [
		(720.0, 0.0, 1),
		(0.0, 1296.0, 1),
		(8_000_000.0, 0.0, 1 << 20),
	] {
		view.set_source(x, y, 1.0, 1.0);
		win.surface.set_buffer_scale(scale);
		win.surface.commit();
		sh.talk(&mut app);
		let seen = colours(&mut sh, [(0, 48), (719, 1343)]);
		assert_eq!(seen, [EMPTY; 2], "from {x}, {y} at {scale}");
	}
	view.set_source(0.0, 0.0, 1.0, 1.0);
	win.surface.set_buffer_scale(2);
	win.surface.commit();
	sh.talk(&mut app);
	assert_eq!(colours(&mut sh, [(0, 48), (719, 1343)]), [RED; 2]);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_pointer_is_never_larger_than_the_screen() {
	let mut sh = Shell::desktop();
	let (mut app, _) = open(&mut sh, "mail", RED);
	let mouse = app.get::<WlSeat>().get_pointer(&app.hand(), ());
	sh.talk(&mut app);
	let w = sh.server.s.windows()[0].clone();
	let (x, y) = w.rect.middle();
	sh.server.s.pointer_on(w.task, x, y);
	let (s, all) = (app.surface(), app.get::<WpViewporter>());
	let view = all.get_viewport(&s, &app.hand(), ());
	app.draw(&s, (2, 2), BLUE);
	mouse.set_cursor(0, Some(&s), 1, 1);
	sh.talk(&mut app);
	assert!(matches!(sh.server.s.look(), Look::Picture(p, (1, 1)) if (p.w, p.h) == (2, 2)));
	// The two pixels are stretched, so this costs the app nothing, but the shell the memory for all of it.
	view.set_destination(1281, 2);
	s.commit();
	sh.talk(&mut app);
	assert!(matches!(sh.server.s.look(), Look::Shape(Shape::Arrow)));
}

// --- what somebody presses on -------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn only_the_app_that_is_pressed_can_drag_something_out() {
	for finger in [false, true] {
		let mut sh = Shell::phone();
		let (mut other, behind) = open(&mut sh, "other", GREEN);
		let (mut mail, win) = open(&mut sh, "mail", RED);
		mail.get::<WlSeat>().get_pointer(&mail.hand(), ());
		if finger {
			sh.server.s.finger(Touch::Down, 1, 100.0, 200.0);
		} else {
			sh.server.s.pointer_to(100.0, 200.0);
			sh.server.s.pointer_button(272, true);
		}
		drag(&other, &behind);
		sh.talk(&mut other);
		assert!(!sh.server.s.dragging(), "a finger: {finger}");
		drag(&mail, &win);
		sh.talk(&mut mail);
		assert!(sh.server.s.dragging(), "a finger: {finger}");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn only_the_window_that_is_pressed_can_be_carried() {
	let mut sh = Shell::desktop();
	let (mut other, behind) = open(&mut sh, "other", GREEN);
	let (mut mail, win) = open(&mut sh, "mail", RED);
	let w = sh.server.s.windows()[1].clone();
	let (x, y) = w.rect.middle();
	sh.server.s.pointer_on(w.task, x, y);
	sh.server.s.pointer_button(272, true);
	sh.server.s.news();
	behind.top._move(&other.get(), 0);
	(behind.top).resize(&other.get(), 0, ResizeEdge::Left);
	sh.talk(&mut other);
	let news = sh.server.s.news();
	assert!(news.is_empty(), "{news:?}");
	win.top._move(&mail.get(), 0);
	sh.talk(&mut mail);
	assert!(learns(&mut sh, &format!("Carry({})", w.task)));
}

// --- the desktop --------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_window_on_the_desktop_has_the_size_it_wants() {
	let mut sh = Shell::desktop();
	let mut app = sh.start("mail");
	let win = app.window();
	sh.talk(&mut app);
	assert_eq!(app.told(&win), Some((0, 0, vec![])), "it may choose");
	assert!(sh.server.s.windows().is_empty(), "it hasn't drawn");
	win.top.set_title("Inbox".into());
	app.show(&win, (400, 300), RED);
	sh.talk(&mut app);
	let all = sh.server.s.windows();
	let [w] = &all[..] else {
		panic!("{} windows", all.len())
	};
	assert_eq!((w.app.as_str(), w.title.as_str()), ("mail", "Inbox"));
	assert_eq!((w.rect.w, w.rect.h), (400, 300));
	assert!(w.front && w.bar && !w.max);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_new_window_on_the_desktop_gets_the_keys() {
	let mut sh = Shell::desktop();
	let (mut mail, one) = open(&mut sh, "mail", RED);
	mail.get::<WlSeat>().get_keyboard(&mail.hand(), ());
	sh.talk(&mut mail);
	assert_eq!(mail.told(&one).unwrap().2, [Activated]);
	let (mut notes, two) = open(&mut sh, "notes", GREEN);
	notes.get::<WlSeat>().get_keyboard(&notes.hand(), ());
	sh.talk(&mut notes);
	sh.talk(&mut mail);
	assert_eq!(mail.told(&one).unwrap().2, []);
	assert_eq!(notes.told(&two).unwrap().2, [Activated]);
	sh.server.s.hard_key(30, 1);
	sh.server.s.hard_key(30, 0);
	sh.talk(&mut mail);
	sh.talk(&mut notes);
	assert_eq!((keys(&mail), keys(&notes).len()), (vec![], 2));
	// The launcher raises the other one.
	let first = sh.server.s.windows()[0].task;
	sh.server.s.raise(first);
	sh.server.s.hard_key(30, 1);
	sh.talk(&mut mail);
	assert_eq!(mail.told(&one).unwrap().2, [Activated]);
	assert_eq!(keys(&mail), [(30, true)]);
}

// --- parts of it --------------------------------------------------------

#[test]
fn where_an_app_takes_fingers() {
	let mut r = Region::default();
	assert!(!r.has(5.0, 5.0));
	r.0.push((Rect::new(0, 0, 100, 100), true));
	r.0.push((Rect::new(20, 20, 40, 40), false));
	r.0.push((Rect::new(30, 30, 10, 10), true));
	let at = |x| r.has(x, x);
	assert!(at(5.0) && !at(25.0) && at(35.0) && !at(50.0) && at(70.0) && !at(100.5));
}
#[test]
fn keys_of_an_american_keyboard() {
	assert_eq!(
		(key_for('a'), key_for('A'), key_for('?'), key_for(' ')),
		(
			Some((30, false)),
			Some((30, true)),
			Some((53, true)),
			Some((57, false))
		)
	);
	assert_eq!(
		(key_for('m'), key_for('`'), key_for('\\'), key_for('é')),
		(
			Some((50, false)),
			Some((41, false)),
			Some((43, false)),
			None
		)
	);
}
