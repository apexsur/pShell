// SPDX-License-Identifier: AGPL-3.0-or-later
//! Apps that say anything that comes to their mind, while somebody touches, types and looks. It is the same nonsense
//! every time. The shell may hang up on such an app, but it goes on, and so does everybody else.
//!
//! `SEED=1000 tools/dev test nonsense` says other nonsense, from the 1000th kind on.

use super::client::{App, Menu, Shell, Window};
use crate::draw::surface::Rect;
use crate::launcher::{Key, Touch};
use wayland_client::protocol::{
	wl_compositor::WlCompositor, wl_data_device::WlDataDevice, wl_data_device_manager,
	wl_data_device_manager::WlDataDeviceManager, wl_pointer::WlPointer, wl_seat::WlSeat, wl_shm,
	wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface, wl_surface::WlSurface,
};
use wayland_protocols::wp::viewporter::client::{
	wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols::xdg::shell::client::{
	xdg_positioner::{Anchor, ConstraintAdjustment, Gravity},
	xdg_wm_base::XdgWmBase,
};

/// Numbers that look random, and are the same each time.
struct Dice(u64);
impl Dice {
	fn roll(&mut self, sides: usize) -> usize {
		self.0 ^= self.0 << 13;
		self.0 ^= self.0 >> 7;
		self.0 ^= self.0 << 17;
		(self.0 >> 16) as usize % sides
	}
	fn pick<'a, T>(&mut self, of: &'a [T]) -> Option<&'a T> {
		(!of.is_empty()).then(|| &of[self.roll(of.len())])
	}
	/// Mostly sensible, and often not at all.
	fn number(&mut self) -> i32 {
		const ODD: [i32; 9] = [
			i32::MIN,
			i32::MIN + 1,
			-65_536,
			-1,
			0,
			1,
			1 << 24,
			i32::MAX - 1,
			i32::MAX,
		];
		if self.roll(3) == 0 {
			ODD[self.roll(ODD.len())]
		} else {
			self.roll(700) as i32 - 100
		}
	}
	fn place(&mut self) -> (f32, f32) {
		(
			self.roll(1500) as f32 - 100.0,
			self.roll(1500) as f32 - 100.0,
		)
	}
}

/// An app, and what it has made so far.
struct Babbler {
	app: App,
	surfaces: Vec<WlSurface>,
	windows: Vec<Window>,
	menus: Vec<Menu>,
	parts: Vec<WlSubsurface>,
	views: Vec<WpViewport>,
	mouse: WlPointer,
	device: WlDataDevice,
}

impl Babbler {
	fn new(sh: &mut Shell) -> Babbler {
		let app = sh.start("babbler");
		let seat = app.get::<WlSeat>();
		seat.get_touch(&app.hand(), ());
		seat.get_keyboard(&app.hand(), ());
		let mouse = seat.get_pointer(&app.hand(), ());
		let device = app
			.get::<WlDataDeviceManager>()
			.get_data_device(&seat, &app.hand(), ());
		let (surfaces, windows, menus) = (vec![], vec![], vec![]);
		let (parts, views) = (vec![], vec![]);
		Babbler {
			app,
			surfaces,
			windows,
			menus,
			parts,
			views,
			mouse,
			device,
		}
	}

	fn says(&mut self, d: &mut Dice) {
		let (hand, a) = (self.app.hand(), &mut self.app);
		let s = d.pick(&self.surfaces).cloned();
		match (d.roll(26), s) {
			(0, _) if self.surfaces.len() < 30 => self.surfaces.push(a.surface()),
			(1, _) if self.windows.len() < 6 => {
				let w = a.window();
				self.surfaces.push(w.surface.clone());
				self.windows.push(w);
			}
			(2, _) => {
				let Some(w) = d.pick(&self.windows) else {
					return;
				};
				let below = Rect::new(d.number(), d.number(), d.number(), d.number());
				let m = a.menu(w, below, (d.number().max(1), d.number().max(1)));
				self.surfaces.push(m.surface.clone());
				self.menus.push(m);
			}
			(3, Some(s)) if self.parts.len() < 20 => {
				let whole = d.pick(&self.surfaces).expect("there is one");
				let all = a.get::<WlSubcompositor>();
				self.parts.push(all.get_subsurface(&s, whole, &hand, ()));
			}
			(4, Some(s)) => self
				.views
				.push(a.get::<WpViewporter>().get_viewport(&s, &hand, ())),
			(5..=8, _) => {
				if let Some(w) = d.pick(&self.windows) {
					let size = (1 + d.roll(500) as i32, 1 + d.roll(500) as i32);
					a.show(w, size, d.number() as u32);
				}
			}
			(9, _) => {
				if let Some(m) = d.pick(&self.menus) {
					a.ack(&m.xdg);
					a.draw(
						&m.surface,
						(1 + d.roll(300) as i32, 1 + d.roll(300) as i32),
						!0,
					);
				}
			}
			(10, Some(s)) => a.draw(&s, (1 + d.roll(90) as i32, 1 + d.roll(90) as i32), !0),
			(11, Some(s)) => s.set_buffer_scale(d.number()),
			(12, Some(s)) => s.damage(d.number(), d.number(), d.number(), d.number()),
			(13, Some(s)) => s.damage_buffer(d.number(), d.number(), d.number(), d.number()),
			(14, Some(s)) => {
				let r = a.get::<WlCompositor>().create_region(&hand, ());
				r.add(d.number(), d.number(), d.number(), d.number());
				r.subtract(d.number(), d.number(), d.number(), d.number());
				s.set_input_region(Some(&r));
			}
			(15, Some(s)) => self.mouse.set_cursor(0, Some(&s), d.number(), d.number()),
			(16, Some(s)) => s.commit(),
			(17, Some(s)) => {
				s.attach(None, d.number(), d.number());
				s.commit();
			}
			(18, _) => {
				if let Some(p) = d.pick(&self.parts) {
					p.set_position(d.number(), d.number());
				}
			}
			(19, _) => {
				let Some(v) = d.pick(&self.views) else { return };
				if d.roll(2) == 0 {
					v.set_destination(d.number().max(1), d.number().max(1));
				} else {
					let (x, y) = (d.number().max(0) as f64, d.number().max(0) as f64);
					v.set_source(x, y, d.number().max(1) as f64, d.number().max(1) as f64);
				}
			}
			(20 | 21, _) => {
				let Some(w) = d.pick(&self.windows) else {
					return;
				};
				match d.roll(7) {
					0 | 1 => {
						w.xdg
							.set_window_geometry(d.number(), d.number(), d.number(), d.number())
					}
					2 => w.top.set_maximized(),
					3 => w.top.unset_maximized(),
					4 => w.top.set_fullscreen(None),
					5 => w.top.set_minimized(),
					_ => w.top.set_parent(d.pick(&self.windows).map(|w| &w.top)),
				}
			}
			(22, _) => {
				let Some(m) = d.pick(&self.menus) else { return };
				let p = a.get::<XdgWmBase>().create_positioner(&hand, ());
				p.set_size(d.number().max(1), d.number().max(1));
				p.set_anchor_rect(d.number(), d.number(), d.number(), d.number());
				p.set_offset(d.number(), d.number());
				p.set_anchor(
					*d.pick(&[Anchor::Top, Anchor::Left, Anchor::BottomRight])
						.expect("one"),
				);
				p.set_gravity(
					*d.pick(&[Gravity::Top, Gravity::None, Gravity::Right])
						.expect("one"),
				);
				p.set_constraint_adjustment(ConstraintAdjustment::all());
				m.popup.reposition(&p, 1);
			}
			(23, Some(s)) => {
				let all = a.get::<WlDataDeviceManager>();
				let source = all.create_data_source(&hand, ());
				source.offer("text/plain".into());
				source.set_actions(wl_data_device_manager::DndAction::all());
				self.device.start_drag(Some(&source), &s, None, 0);
			}
			(24, _) if d.roll(4) == 0 && !self.menus.is_empty() => {
				let m = self.menus.swap_remove(d.roll(self.menus.len()));
				m.popup.destroy();
			}
			(25, _) if d.roll(4) == 0 && !self.windows.is_empty() => {
				let w = self.windows.swap_remove(d.roll(self.windows.len()));
				w.top.destroy();
			}
			_ => {
				let format = wl_shm::Format::Xrgb8888;
				let (w, h) = (d.number(), d.number());
				if d.roll(20) == 0 {
					a.memory(&[0; 64]).create_buffer(
						d.number(),
						w,
						h,
						d.number(),
						format,
						&hand,
						(),
					);
				}
			}
		}
	}
}

/// What somebody does meanwhile.
fn somebody(sh: &mut Shell, d: &mut Dice) {
	let (x, y) = d.place();
	let wins = sh.server.s.windows();
	let win = d.pick(&wins).map_or(0, |w| w.task);
	let s = &mut sh.server.s;
	match d.roll(16) {
		0..=3 => s.pointer_on(win, x, y),
		4 => s.pointer_button(272, true),
		5 => s.pointer_button(272, false),
		6 => s.pointer_wheel(x / 100.0, y / 100.0),
		7 => s.finger_on(win, Touch::Down, 1, x, y),
		8 => s.finger_on(win, Touch::Move, 1, x, y),
		9 => s.finger_on(win, Touch::Up, 1, x, y),
		10 => s.typed(Key::Char('x')),
		11 => s.raise(win),
		12 => s.toggle_max(win),
		13 => s.place_win(win, Rect::new(x as i32, y as i32, 300, 200), d.roll(2) == 0),
		14 => s.minimize(win),
		_ => {
			s.look();
		}
	}
	s.news();
}

fn babble(mut sh: Shell, seed: u64, words: usize) {
	let mut d = Dice(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
	let mut good = sh.start("mail");
	let win = good.window();
	sh.talk(&mut good);
	good.show(&win, (300, 200), !0);
	sh.talk(&mut good);
	let mut b = Babbler::new(&mut sh);
	for _ in 0..words {
		b.says(&mut d);
		if d.roll(4) == 0 {
			sh.talk(&mut b.app);
			somebody(&mut sh, &mut d);
			sh.talk(&mut b.app);
		}
		if d.roll(12) == 0 {
			sh.picture();
		}
		if b.app.error().is_some() {
			b = Babbler::new(&mut sh);
		}
	}
	sh.ends(b.app);
	good.show(&win, (300, 200), !0);
	sh.talk(&mut good);
	assert_eq!(good.error(), None);
	assert_eq!(sh.server.s.surfs.len(), 1, "only the good one is left");
}

/// The first number of the nonsense, and those after it.
fn seeds() -> impl Iterator<Item = u64> {
	let from: u64 = std::env::var("SEED").map_or(1, |s| s.parse().unwrap());
	(from..from + 20).inspect(|n| eprintln!("seed {n}"))
}

#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn nonsense_harms_nobody_on_a_phone() {
	seeds().for_each(|n| babble(Shell::phone(), n, 400));
}
#[test]
#[cfg_attr(miri, ignore = "Miri has no memory files")]
fn nonsense_harms_nobody_on_the_desktop() {
	seeds().for_each(|n| babble(Shell::desktop(), n, 400));
}
