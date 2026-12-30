// SPDX-License-Identifier: AGPL-3.0-or-later
//! What apps ask the shell for: title bars, a size, sharp pictures, to stay awake, and to come to the front.

use super::client::{App, Heard, Shell, Window};
use super::{BLUE, GREEN, RED, colours, open};
use crate::draw::cursor::Shape;
use crate::draw::surface::Rect;
use wayland_client::protocol::{wl_output, wl_seat::WlSeat};
use wayland_protocols::wp::cursor_shape::v1::client::{
	wp_cursor_shape_device_v1::Shape as Their, wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
	wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1, wp_fractional_scale_v1,
};
use wayland_protocols::wp::idle_inhibit::zv1::client::zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1;
use wayland_protocols::wp::viewporter::client::wp_viewporter::WpViewporter;
use wayland_protocols::xdg::activation::v1::client::{
	xdg_activation_token_v1, xdg_activation_v1::XdgActivationV1,
};
use wayland_protocols::xdg::decoration::zv1::client::{
	zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
	zxdg_toplevel_decoration_v1::{self, Mode, ZxdgToplevelDecorationV1},
};
use wayland_protocols::xdg::dialog::v1::client::xdg_wm_dialog_v1::XdgWmDialogV1;
use wayland_protocols::xdg::shell::client::xdg_toplevel::State::{
	Activated, Fullscreen, Maximized, TiledBottom, TiledLeft, TiledRight, TiledTop,
};

// --- title bars ---------------------------------------------------------

fn title_bar(app: &App, win: &Window) -> ZxdgToplevelDecorationV1 {
	let all = app.get::<ZxdgDecorationManagerV1>();
	all.get_toplevel_decoration(&win.top, &app.hand(), ())
}
/// Who the app was last told draws its title bar.
fn who(app: &App) -> Option<Mode> {
	app.last(|h| match h {
		Heard::Decoration(_, zxdg_toplevel_decoration_v1::Event::Configure { mode }) => {
			mode.into_result().ok()
		}
		_ => None,
	})
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_window_on_the_desktop_says_who_draws_its_title_bar() {
	let mut sh = Shell::desktop();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let bar = |sh: &Shell| sh.server.s.windows()[0].bar;
	// It says nothing about title bars, but which part of its picture is the window: around that is its own shadow.
	win.xdg.set_window_geometry(10, 10, 380, 280);
	win.surface.commit();
	sh.talk(&mut app);
	assert!(!bar(&sh));
	let d = title_bar(&app, &win);
	sh.talk(&mut app);
	assert_eq!((who(&app), bar(&sh)), (Some(Mode::ServerSide), true));
	d.set_mode(Mode::ClientSide);
	sh.talk(&mut app);
	assert_eq!((who(&app), bar(&sh)), (Some(Mode::ClientSide), false));
	d.unset_mode();
	sh.talk(&mut app);
	assert_eq!((who(&app), bar(&sh)), (Some(Mode::ServerSide), true));
	d.destroy();
	sh.talk(&mut app);
	assert!(!bar(&sh));
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn no_app_on_a_phone_draws_a_title_bar() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	title_bar(&app, &win).set_mode(Mode::ClientSide);
	sh.talk(&mut app);
	assert_eq!(who(&app), Some(Mode::ServerSide));
}

// --- places and sizes ---------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_window_fills_the_desktop_and_goes_back_to_its_place() {
	let mut sh = Shell::desktop();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let rect = |sh: &Shell| sh.server.s.windows()[0].rect;
	let before = rect(&sh);
	win.top.set_maximized();
	sh.talk(&mut app);
	// Below its title bar.
	assert_eq!(
		app.told(&win),
		Some((1280, 668, vec![Maximized, Activated]))
	);
	assert_eq!(rect(&sh), Rect::new(0, 64, 1280, 668));
	win.top.set_fullscreen(None);
	sh.talk(&mut app);
	let both = vec![Maximized, Fullscreen, Activated];
	assert_eq!(app.told(&win), Some((1280, 800, both)));
	assert_eq!(rect(&sh), Rect::new(0, 0, 1280, 800));
	win.top.unset_fullscreen();
	win.top.unset_maximized();
	sh.talk(&mut app);
	assert_eq!(app.told(&win), Some((400, 300, vec![Activated])));
	assert_eq!(rect(&sh), before);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_window_that_makes_room_takes_its_dialogs_along() {
	let mut sh = Shell::desktop();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let ask = app.window();
	ask.top.set_parent(Some(&win.top));
	let all = app.get::<XdgWmDialogV1>();
	all.get_xdg_dialog(&ask.top, &app.hand(), ()).set_modal();
	sh.talk(&mut app);
	app.show(&ask, (200, 100), BLUE);
	sh.talk(&mut app);
	let w = sh.server.s.windows();
	assert_eq!((w[1].parent, w[1].modal), (w[0].task, true));
	assert_eq!((w[0].parent, w[0].modal), (0, false));
	assert_eq!(w[1].rect.middle(), w[0].rect.middle());
	win.top.set_minimized();
	sh.talk(&mut app);
	let w = sh.server.s.windows();
	assert_eq!((w[0].min, w[1].min), (true, true));
	assert!(!w[1].front, "nobody can type into what isn't there");
	sh.server.s.raise(w[1].task);
	let w = sh.server.s.windows();
	assert_eq!((w[0].min, w[1].min), (false, false));
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_window_in_a_part_of_the_desktop_has_exactly_that_size() {
	let mut sh = Shell::desktop();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let id = sh.server.s.windows()[0].task;
	let half = Rect::new(0, 64, 640, 668);
	sh.server.s.place_win(id, half, true);
	sh.talk(&mut app);
	let all = vec![Activated, TiledLeft, TiledRight, TiledTop, TiledBottom];
	assert_eq!(app.told(&win), Some((640, 668, all)));
	// A terminal only has room for whole letters.
	app.show(&win, (632, 660), RED);
	sh.talk(&mut app);
	assert_eq!(sh.server.s.windows()[0].rect, half);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn the_edge_that_isnt_pulled_stays_where_it_is() {
	let mut sh = Shell::desktop();
	let (mut app, win) = open(&mut sh, "mail", RED);
	// It has the keys now, and shows that.
	app.show(&win, (400, 300), RED);
	sh.talk(&mut app);
	let w = sh.server.s.windows()[0].clone();
	let r = w.rect;
	// The left edge goes 50 pixels to the left, but the app only grows in steps of 20.
	let wide = Rect::new(r.x - 50, r.y, r.w + 50, r.h);
	sh.server.s.place_win(w.task, wide, false);
	sh.talk(&mut app);
	assert_eq!(app.told(&win).unwrap().0, 450);
	assert_eq!(sh.server.s.windows()[0].rect, r, "it hasn't drawn yet");
	app.show(&win, (440, 300), RED);
	sh.talk(&mut app);
	assert_eq!(
		sh.server.s.windows()[0].rect,
		Rect::new(r.x - 40, r.y, 440, 300)
	);
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_phone_that_becomes_a_desktop_gives_every_window_a_place() {
	let mut sh = Shell::phone();
	let (mut mail, one) = open(&mut sh, "mail", RED);
	let (mut notes, two) = open(&mut sh, "notes", GREEN);
	sh.server.s.set_desktop(true, 32);
	sh.talk(&mut mail);
	sh.talk(&mut notes);
	let w = sh.server.s.windows();
	assert_eq!(w.len(), 2);
	assert_ne!((w[0].rect.x, w[0].rect.y), (w[1].rect.x, w[1].rect.y));
	for (app, win) in [(&mail, &one), (&notes, &two)] {
		// Two thirds of the screen, which has 360 units.
		let (w, h, states) = app.told(win).unwrap();
		assert_eq!((w, states), (240, vec![]), "and {h}");
	}
	sh.server.s.set_desktop(false, 32);
	sh.talk(&mut mail);
	assert_eq!(mail.told(&one).unwrap().0, 360);
	assert!(mail.told(&one).unwrap().2.contains(&Maximized));
}

// --- the scale ----------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn apps_hear_how_large_to_draw() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "mail", RED);
	let all = app.get::<WpFractionalScaleManagerV1>();
	let mine = all.get_fractional_scale(&win.surface, &app.hand(), ());
	let heard = |app: &App| {
		let exact = app.last(|h| match h {
			Heard::Scale(_, wp_fractional_scale_v1::Event::PreferredScale { scale }) => {
				Some(*scale)
			}
			_ => None,
		});
		let whole = app.last(|h| match h {
			Heard::Output(_, wl_output::Event::Scale { factor }) => Some(*factor),
			_ => None,
		});
		(exact.unwrap(), whole.unwrap())
	};
	sh.talk(&mut app);
	assert_eq!(heard(&app), (240, 2));
	// Another display size: those that can only do whole steps draw larger, and are made smaller.
	sh.server.s.set_scale(1.5, true);
	sh.talk(&mut app);
	assert_eq!(heard(&app), (180, 2));
	mine.destroy();
	sh.talk(&mut app);
	assert!(sh.server.s.scalers.is_empty());
	sh.server.s.set_scale(3.0, true);
	sh.talk(&mut app);
	assert_eq!(heard(&app), (180, 3), "it no longer asks");
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_app_shows_a_piece_of_its_picture_in_another_size() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "films", RED);
	let film = app.surface();
	let parts = app.get::<super::WlSubcompositor>();
	parts.get_subsurface(&film, &win.surface, &app.hand(), ());
	let view = app.get::<WpViewporter>();
	let view = view.get_viewport(&film, &app.hand(), ());
	// Four pixels, each in its own colour, of which only the lower right one is shown.
	let all = app.memory(&[RED, GREEN, RED, BLUE]);
	let format = wayland_client::protocol::wl_shm::Format::Argb8888;
	let four = all.create_buffer(0, 2, 2, 8, format, &app.hand(), ());
	view.set_source(1.0, 1.0, 1.0, 1.0);
	view.set_destination(30, 40);
	film.attach(Some(&four), 0, 0);
	film.damage_buffer(0, 0, 2, 2);
	film.commit();
	win.surface.commit();
	sh.talk(&mut app);
	assert_eq!(app.error(), None);
	let edges = [(0, 48), (59, 127), (60, 127), (59, 128)];
	assert_eq!(colours(&mut sh, edges), [BLUE, BLUE, RED, RED]);
	view.destroy();
	film.commit();
	win.surface.commit();
	sh.talk(&mut app);
	let all = [(0, 48), (3, 51), (4, 48)];
	let want = [RED, BLUE, RED];
	assert_eq!(colours(&mut sh, all), want, "all of it, as it is");
}

// --- staying awake ------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_film_keeps_the_screen_on_while_somebody_sees_it() {
	let mut sh = Shell::phone();
	let (mut app, win) = open(&mut sh, "films", RED);
	assert!(!sh.server.s.keeps_awake());
	let all = app.get::<ZwpIdleInhibitManagerV1>();
	let wish = all.create_inhibitor(&win.surface, &app.hand(), ());
	sh.talk(&mut app);
	assert!(sh.server.s.keeps_awake());
	sh.server.s.go_home();
	assert!(!sh.server.s.keeps_awake());
	sh.server.s.set_front(Some(app.task));
	assert!(sh.server.s.keeps_awake());
	wish.destroy();
	sh.talk(&mut app);
	assert!(!sh.server.s.keeps_awake());
	all.create_inhibitor(&win.surface, &app.hand(), ());
	sh.talk(&mut app);
	drop(app);
	sh.server.read();
	assert!(!sh.server.s.keeps_awake(), "it ended");
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn a_film_that_made_room_lets_the_screen_go_dark() {
	let mut sh = Shell::desktop();
	let (mut app, win) = open(&mut sh, "films", RED);
	let all = app.get::<ZwpIdleInhibitManagerV1>();
	all.create_inhibitor(&win.surface, &app.hand(), ());
	sh.talk(&mut app);
	assert!(sh.server.s.keeps_awake());
	win.top.set_minimized();
	sh.talk(&mut app);
	assert!(!sh.server.s.keeps_awake());
}

// --- coming to the front ------------------------------------------------

/// The word with which an app may bring a window to the front, if it is let.
fn token(sh: &mut Shell, app: &mut App) -> String {
	let all = app.get::<XdgActivationV1>();
	all.get_activation_token(&app.hand(), ()).commit();
	sh.talk(app);
	let word = app.last(|h| match h {
		Heard::Token(_, xdg_activation_token_v1::Event::Done { token }) => Some(token.clone()),
		_ => None,
	});
	word.unwrap()
}
fn in_front(sh: &Shell) -> String {
	let all = sh.server.s.windows();
	let front = all.into_iter().find(|w| w.front);
	front.map_or(String::new(), |w| w.app)
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn the_app_in_front_can_hand_over_to_another_once() {
	let mut sh = Shell::desktop();
	let (mut web, page) = open(&mut sh, "web", RED);
	let (mut mail, inbox) = open(&mut sh, "mail", GREEN);
	assert_eq!(in_front(&sh), "mail");
	// Somebody taps a link in a mail.
	let word = token(&mut sh, &mut mail);
	let all = web.get::<XdgActivationV1>();
	all.activate(word.clone(), &page.surface);
	sh.talk(&mut web);
	assert_eq!(in_front(&sh), "web");
	let back = mail.get::<XdgActivationV1>();
	back.activate(word, &inbox.surface);
	sh.talk(&mut mail);
	assert_eq!(in_front(&sh), "web", "it was used");
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_app_behind_cant_push_itself_to_the_front() {
	let mut sh = Shell::desktop();
	let (mut web, page) = open(&mut sh, "web", RED);
	let (_mail, _) = open(&mut sh, "mail", GREEN);
	let word = token(&mut sh, &mut web);
	let all = web.get::<XdgActivationV1>();
	all.activate(word, &page.surface);
	all.activate("anything".into(), &page.surface);
	sh.talk(&mut web);
	assert_eq!(in_front(&sh), "mail");
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn an_app_behind_cant_guess_the_word_of_the_one_in_front() {
	let mut sh = Shell::desktop();
	let (mut web, page) = open(&mut sh, "web", RED);
	let (mut mail, _) = open(&mut sh, "mail", GREEN);
	// It gets one that is of no use, but looks like the others.
	let mine = token(&mut sh, &mut web);
	token(&mut sh, &mut mail);
	let digits = mine.trim_start_matches(|c: char| !c.is_ascii_digit());
	let start = &mine[..mine.len() - digits.len()];
	let all = web.get::<XdgActivationV1>();
	for n in 0..1000 {
		all.activate(format!("{start}{n}"), &page.surface);
	}
	sh.talk(&mut web);
	assert_eq!(in_front(&sh), "mail");
}

// --- the pointer --------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn the_pointer_looks_as_the_app_under_it_says() {
	let mut sh = Shell::desktop();
	let (mut mail, _) = open(&mut sh, "mail", RED);
	let mouse = mail.get::<WlSeat>().get_pointer(&mail.hand(), ());
	sh.talk(&mut mail);
	let look = |sh: &Shell| match sh.server.s.look() {
		super::Look::Shape(s) => Some(s),
		_ => None,
	};
	let all = mail.get::<WpCursorShapeManagerV1>();
	let mine = all.get_pointer(&mouse, &mail.hand(), ());
	mine.set_shape(0, Their::Text);
	sh.talk(&mut mail);
	assert_eq!(look(&sh), Some(Shape::Arrow), "it is elsewhere");
	let w = sh.server.s.windows()[0].clone();
	let (x, y) = w.rect.middle();
	sh.server.s.pointer_on(w.task, x, y);
	for (their, want) in [
		(Their::Text, Shape::Text),
		(Their::Pointer, Shape::Hand),
		(Their::Default, Shape::Arrow),
	] {
		mine.set_shape(0, their);
		sh.talk(&mut mail);
		assert_eq!(look(&sh), Some(want), "{their:?}");
	}
	mine.set_shape(0, Their::Text);
	sh.talk(&mut mail);
	// The next app hasn't said anything yet.
	open(&mut sh, "notes", GREEN);
	let next = sh.server.s.windows()[1].task;
	sh.server.s.pointer_on(next, x, y);
	assert_eq!(look(&sh), Some(Shape::Arrow));
}
