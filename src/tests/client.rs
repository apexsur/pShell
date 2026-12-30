// SPDX-License-Identifier: AGPL-3.0-or-later
//! A shell for tests, and apps that connect to it as real ones do: through a socket, with windows, pictures and
//! menus. They keep everything that they hear.
//!
//! Shell and apps take turns in one thread. Nothing waits, and nothing depends on how busy the computer is.

use super::super::{Server, Task};
use crate::draw::surface::{Rect, Surface};
use std::fs::File;
use std::io::Write;
use std::os::fd::{AsFd, FromRawFd};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use wayland_client::protocol::{
	wl_buffer::WlBuffer, wl_callback::WlCallback, wl_compositor::WlCompositor,
	wl_data_device::WlDataDevice, wl_data_device_manager::WlDataDeviceManager,
	wl_data_offer::WlDataOffer, wl_data_source::WlDataSource, wl_keyboard::WlKeyboard, wl_output,
	wl_output::WlOutput, wl_pointer::WlPointer, wl_region::WlRegion, wl_registry,
	wl_registry::WlRegistry, wl_seat::WlSeat, wl_shm, wl_shm::WlShm, wl_shm_pool::WlShmPool,
	wl_subcompositor::WlSubcompositor, wl_subsurface::WlSubsurface, wl_surface::WlSurface,
	wl_touch::WlTouch,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle};
use wayland_protocols::wp::cursor_shape::v1::client::{
	wp_cursor_shape_device_v1::WpCursorShapeDeviceV1,
	wp_cursor_shape_manager_v1::WpCursorShapeManagerV1,
};
use wayland_protocols::wp::fractional_scale::v1::client::{
	wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
	wp_fractional_scale_v1::WpFractionalScaleV1,
};
use wayland_protocols::wp::idle_inhibit::zv1::client::{
	zwp_idle_inhibit_manager_v1::ZwpIdleInhibitManagerV1, zwp_idle_inhibitor_v1::ZwpIdleInhibitorV1,
};
use wayland_protocols::wp::primary_selection::zv1::client::{
	zwp_primary_selection_device_manager_v1::ZwpPrimarySelectionDeviceManagerV1,
	zwp_primary_selection_device_v1::ZwpPrimarySelectionDeviceV1,
	zwp_primary_selection_offer_v1::ZwpPrimarySelectionOfferV1,
	zwp_primary_selection_source_v1::ZwpPrimarySelectionSourceV1,
};
use wayland_protocols::wp::text_input::zv3::client::{
	zwp_text_input_manager_v3::ZwpTextInputManagerV3, zwp_text_input_v3::ZwpTextInputV3,
};
use wayland_protocols::wp::viewporter::client::{
	wp_viewport::WpViewport, wp_viewporter::WpViewporter,
};
use wayland_protocols::xdg::activation::v1::client::{
	xdg_activation_token_v1::XdgActivationTokenV1, xdg_activation_v1::XdgActivationV1,
};
use wayland_protocols::xdg::decoration::zv1::client::{
	zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
	zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1,
};
use wayland_protocols::xdg::dialog::v1::client::{
	xdg_dialog_v1::XdgDialogV1, xdg_wm_dialog_v1::XdgWmDialogV1,
};
use wayland_protocols::xdg::shell::client::{
	xdg_popup::XdgPopup,
	xdg_positioner::{Anchor, Gravity, XdgPositioner},
	xdg_surface,
	xdg_surface::XdgSurface,
	xdg_toplevel,
	xdg_toplevel::XdgToplevel,
	xdg_wm_base::XdgWmBase,
};
use wayland_server::{ListeningSocket, Resource};

/// The second version of the text field protocol, as Qt speaks it.
#[allow(
	dead_code,
	non_camel_case_types,
	unused,
	non_upper_case_globals,
	missing_docs,
	clippy::all
)]
pub mod text2 {
	use wayland_client;
	use wayland_client::protocol::*;
	pub mod __interfaces {
		use wayland_client::protocol::__interfaces::*;
		wayland_scanner::generate_interfaces!("data/protocols/text-input-unstable-v2.xml");
	}
	use self::__interfaces::*;
	wayland_scanner::generate_client_code!("data/protocols/text-input-unstable-v2.xml");
}
use text2::{zwp_text_input_manager_v2::ZwpTextInputManagerV2, zwp_text_input_v2::ZwpTextInputV2};

// --- the shell ----------------------------------------------------------

/// Where no app has drawn.
pub const EMPTY: u32 = 0xff00_0000;

/// The server, with a screen that nobody sees.
pub struct Shell {
	pub server: Server,
	socket: PathBuf,
}

impl Shell {
	/// One app at a time, with 2 pixels to each unit, and 24 units for the status bar.
	pub fn phone() -> Shell {
		Shell::new(720, 1440, 2.0, Rect::new(0, 48, 720, 1296))
	}
	/// Windows, with title bars that are 32 pixels high.
	pub fn desktop() -> Shell {
		let mut s = Shell::new(1280, 800, 1.0, Rect::new(0, 32, 1280, 700));
		s.server.s.set_desktop(true, 32);
		s
	}
	fn new(w: i32, h: i32, scale: f32, area: Rect) -> Shell {
		static NEXT: AtomicU32 = AtomicU32::new(0);
		let n = NEXT.fetch_add(1, Ordering::Relaxed);
		let name = format!("pshell-test-{}-{n}", std::process::id());
		let socket = std::env::temp_dir().join(name);
		let listening = ListeningSocket::bind_absolute(socket.clone()).unwrap();
		let server = Server::on(listening, w, h, scale, area).unwrap();
		Shell { server, socket }
	}

	/// Somebody taps an app: it connects, and hasn't shown anything yet.
	pub fn start(&mut self, name: &str) -> App {
		let s = &mut self.server.s;
		let id = s.next;
		s.next += 1;
		s.tasks.push(Task {
			id,
			app: name.into(),
			pid: 0,
			child: None,
			ours: false,
			shown: false,
			asked: false,
		});
		if !s.desktop {
			s.set_front(Some(id));
		}
		let stream = UnixStream::connect(&self.socket).unwrap();
		let conn = Connection::from_socket(stream).unwrap();
		let queue = conn.new_event_queue();
		let mut app = App {
			task: id,
			registry: conn.display().get_registry(&queue.handle(), ()),
			conn,
			queue,
			ears: Ears(vec![]),
			acked: vec![],
		};
		self.talk(&mut app);
		app.get::<WlOutput>();
		self.talk(&mut app);
		app
	}

	/// The app sends what it has to say, and hears everything the shell has told it since.
	pub fn talk(&mut self, app: &mut App) {
		// The shell knows apps by their process, and here all are in the same one: this app has it for now.
		for t in &mut self.server.s.tasks {
			let its = t.id == app.task;
			t.pid = if its { std::process::id() as i32 } else { 0 };
		}
		// After a mistake the shell has hung up, which `App::error` tells.
		let _ = app.conn.flush();
		self.server.read();
		self.server.flush();
		loop {
			let read = app.queue.prepare_read().map(|r| r.read());
			// Also what came just before the shell hung up.
			app.queue.dispatch_pending(&mut app.ears).unwrap();
			if !matches!(read, Some(Ok(1..))) {
				break;
			}
		}
	}

	/// The app ends, and the shell has noticed. It does when the connection closes, which can take a moment: a program
	/// that another test starts just then has a copy of it at first.
	pub fn ends(&mut self, app: App) {
		let there = |s: &Shell| s.server.s.outputs.iter().filter(|o| o.is_alive()).count();
		let (before, since) = (there(self), Instant::now());
		assert_eq!(app.error(), None, "the shell has hung up already");
		drop(app);
		self.server.read();
		while there(self) == before {
			assert!(since.elapsed().as_secs() < 60, "the shell didn't notice");
			std::thread::sleep(Duration::from_millis(1));
			self.server.read();
		}
	}

	/// What a phone shows now. Apps that can be seen may draw again.
	pub fn picture(&mut self) -> Surface {
		let s = &mut self.server.s;
		let mut on = Surface::new(s.size.0, s.size.1);
		s.all_again();
		s.draw(&mut on, EMPTY);
		s.frames_done();
		on
	}
}

// --- apps ---------------------------------------------------------------

pub struct Ears(Vec<Heard>);

/// What an app can hear, each with the object it is about. Another protocol needs its objects here, and no more. Behind
/// an arrow is what the shell itself makes with the first event of an object, such as an offer to paste.
macro_rules! hears {
	($($name:ident: $i:ty $(=> $child:ty)?),* $(,)?) => {
		pub enum Heard { $($name($i, <$i as Proxy>::Event)),* }
		impl std::fmt::Debug for Heard {
			fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
				match self { $(Heard::$name(about, what) => write!(f, "{} {what:?}", about.id())),* }
			}
		}
		$(impl Dispatch<$i, ()> for Ears {
			fn event(
				ears: &mut Ears,
				about: &$i,
				what: <$i as Proxy>::Event,
				_: &(),
				_: &Connection,
				_: &QueueHandle<Ears>,
			) {
				ears.0.push(Heard::$name(about.clone(), what));
			}
			$(wayland_client::event_created_child!(Ears, $i, [0 => ($child, ())]);)?
		})*
	};
}
hears!(
	Activation: XdgActivationV1,
	Buffer: WlBuffer,
	Callback: WlCallback,
	Compositor: WlCompositor,
	Decoration: ZxdgToplevelDecorationV1,
	Decorations: ZxdgDecorationManagerV1,
	Device: WlDataDevice => WlDataOffer,
	DeviceManager: WlDataDeviceManager,
	Dialog: XdgDialogV1,
	Dialogs: XdgWmDialogV1,
	Inhibitor: ZwpIdleInhibitorV1,
	Inhibitors: ZwpIdleInhibitManagerV1,
	Keyboard: WlKeyboard,
	Mark: ZwpPrimarySelectionSourceV1,
	MarkDevice: ZwpPrimarySelectionDeviceV1 => ZwpPrimarySelectionOfferV1,
	MarkManager: ZwpPrimarySelectionDeviceManagerV1,
	MarkOffer: ZwpPrimarySelectionOfferV1,
	Offer: WlDataOffer,
	Output: WlOutput,
	Pointer: WlPointer,
	Popup: XdgPopup,
	Positioner: XdgPositioner,
	Region: WlRegion,
	Registry: WlRegistry,
	Scale: WpFractionalScaleV1,
	Scales: WpFractionalScaleManagerV1,
	Seat: WlSeat,
	Shape: WpCursorShapeDeviceV1,
	Shapes: WpCursorShapeManagerV1,
	Shm: WlShm,
	ShmPool: WlShmPool,
	Source: WlDataSource,
	Subcompositor: WlSubcompositor,
	Subsurface: WlSubsurface,
	Surface: WlSurface,
	Text: ZwpTextInputV3,
	Text2: ZwpTextInputV2,
	Texts: ZwpTextInputManagerV3,
	Texts2: ZwpTextInputManagerV2,
	Token: XdgActivationTokenV1,
	Toplevel: XdgToplevel,
	Touch: WlTouch,
	Viewport: WpViewport,
	Viewporter: WpViewporter,
	WmBase: XdgWmBase,
	XdgSurface: XdgSurface,
);

/// Dropping it is what the shell sees when an app crashes.
pub struct App {
	/// Its number in the shell.
	pub task: u32,
	conn: Connection,
	queue: EventQueue<Ears>,
	registry: WlRegistry,
	ears: Ears,
	acked: Vec<u32>,
}
pub struct Window {
	pub surface: WlSurface,
	pub xdg: XdgSurface,
	pub top: XdgToplevel,
}
pub struct Menu {
	pub surface: WlSurface,
	pub xdg: XdgSurface,
	pub popup: XdgPopup,
}

impl Drop for App {
	/// If the test has failed, what the app has heard says why.
	fn drop(&mut self) {
		if std::thread::panicking() {
			eprintln!("What app {} has heard:", self.task);
			for h in &self.ears.0 {
				eprintln!("\t{h:?}");
			}
		}
	}
}

impl App {
	pub fn hand(&self) -> QueueHandle<Ears> {
		self.queue.handle()
	}
	/// Everything it heard so far that this finds an answer for, in order.
	pub fn heard<T>(&self, find: impl FnMut(&Heard) -> Option<T>) -> Vec<T> {
		self.ears.0.iter().filter_map(find).collect()
	}
	/// The same, but only the last one.
	pub fn last<T>(&self, find: impl FnMut(&Heard) -> Option<T>) -> Option<T> {
		self.ears.0.iter().rev().find_map(find)
	}
	/// What it did wrong, so that the shell hung up: the interface, and the number of the mistake there.
	pub fn error(&self) -> Option<(String, u32)> {
		let e = self.conn.protocol_error()?;
		Some((e.object_interface, e.code))
	}

	/// Something the shell offers, in the newest version that both know.
	pub fn get<I: Proxy + 'static>(&self) -> I
	where
		Ears: Dispatch<I, ()>,
	{
		let i = I::interface();
		let offer = self.last(|h| match h {
			Heard::Registry(
				_,
				wl_registry::Event::Global {
					name,
					interface,
					version,
				},
			) if interface == i.name => Some((*name, *version)),
			_ => None,
		});
		let (name, version) = offer.unwrap_or_else(|| panic!("the shell has no {}", i.name));
		let version = version.min(i.version);
		self.registry.bind(name, version, &self.hand(), ())
	}

	pub fn surface(&self) -> WlSurface {
		self.get::<WlCompositor>().create_surface(&self.hand(), ())
	}
	/// Asks for a window. It is there once the app has heard its size, and drawn.
	pub fn window(&self) -> Window {
		let surface = self.surface();
		let wm = self.get::<XdgWmBase>();
		let xdg = wm.get_xdg_surface(&surface, &self.hand(), ());
		let top = xdg.get_toplevel(&self.hand(), ());
		surface.commit();
		Window { surface, xdg, top }
	}
	/// Asks for a menu of this size, below something in the window and in line with its left side.
	pub fn menu(&self, on: &Window, below: Rect, (w, h): (i32, i32)) -> Menu {
		let (surface, wm) = (self.surface(), self.get::<XdgWmBase>());
		let p = wm.create_positioner(&self.hand(), ());
		p.set_size(w, h);
		p.set_anchor_rect(below.x, below.y, below.w, below.h);
		p.set_anchor(Anchor::BottomLeft);
		p.set_gravity(Gravity::BottomRight);
		let xdg = wm.get_xdg_surface(&surface, &self.hand(), ());
		let popup = xdg.get_popup(Some(&on.xdg), &p, &self.hand(), ());
		surface.commit();
		Menu {
			surface,
			xdg,
			popup,
		}
	}

	/// The size and the states that the shell last told a window.
	pub fn told(&self, w: &Window) -> Option<(i32, i32, Vec<xdg_toplevel::State>)> {
		self.last(|h| match h {
			Heard::Toplevel(
				top,
				xdg_toplevel::Event::Configure {
					width,
					height,
					states,
				},
			) if *top == w.top => {
				let states = states.as_chunks::<4>().0.iter();
				let states = states.map(|s| u32::from_ne_bytes(*s).try_into().unwrap());
				Some((*width, *height, states.collect()))
			}
			_ => None,
		})
	}
	/// Says that it has seen the last size, as apps have to before they draw in it.
	pub fn ack(&mut self, xdg: &XdgSurface) {
		let serial = self.last(|h| match h {
			Heard::XdgSurface(x, xdg_surface::Event::Configure { serial }) if x == xdg => {
				Some(*serial)
			}
			_ => None,
		});
		if let Some(s) = serial.filter(|s| !self.acked.contains(s)) {
			xdg.ack_configure(s);
			self.acked.push(s);
		}
	}

	/// Draws all of a window in one colour, in its own size.
	pub fn show(&mut self, on: &Window, size: (i32, i32), colour: u32) {
		self.ack(&on.xdg);
		self.draw(&on.surface, size, colour);
	}
	/// The same for anything else. Sizes are in units, and the picture has as many pixels as the screen.
	pub fn draw(&self, on: &WlSurface, (w, h): (i32, i32), colour: u32) {
		let k = self.last(|h| match h {
			Heard::Output(_, wl_output::Event::Scale { factor }) => Some(*factor),
			_ => None,
		});
		let k = k.unwrap_or(1);
		let (w, h) = (w * k, h * k);
		let picture = self.memory(&vec![colour; (w * h) as usize]).create_buffer(
			0,
			w,
			h,
			w * 4,
			wl_shm::Format::Argb8888,
			&self.hand(),
			(),
		);
		on.attach(Some(&picture), 0, 0);
		on.set_buffer_scale(k);
		on.damage_buffer(0, 0, w, h);
		on.frame(&self.hand(), ());
		on.commit();
	}
	/// Memory that the shell sees too, with these pixels in it.
	pub fn memory(&self, px: &[u32]) -> WlShmPool {
		// SAFETY: the name is a C string, and the result is checked before it is used.
		let fd = unsafe { libc::memfd_create(c"picture".as_ptr(), libc::MFD_CLOEXEC) };
		assert!(fd >= 0, "{}", std::io::Error::last_os_error());
		// SAFETY: a new descriptor that nothing else owns.
		let mut f = unsafe { File::from_raw_fd(fd) };
		let bytes: Vec<u8> = px.iter().flat_map(|p| p.to_le_bytes()).collect();
		f.write_all(&bytes).unwrap();
		let shm = self.get::<WlShm>();
		shm.create_pool(f.as_fd(), bytes.len() as i32, &self.hand(), ())
	}
}
