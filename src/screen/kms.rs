// SPDX-License-Identifier: AGPL-3.0-or-later
//! The real screen. Each layer of the launcher becomes a plane of the display controller where that is
//! possible. Where it isn't, the graphics chip puts them together, and without one the processor does.

use crate::display::{self, Listed};
use crate::draw::surface::{Rect, Surface};
use crate::launcher::{Id, LAYERS, Launcher, Put};
use crate::screen::backlight;
use crate::screen::gpu::{self, Frame, Gpu, Live, Shared};
use crate::screen::turn::{self, Spin, Turn};
use drm::buffer::{Buffer, DrmFourcc};
use drm::control::{
	AtomicCommitFlags as Flags, Device as _, Event as Flip, Mode, ModeFlags, ModeTypeFlags,
	PlaneType, atomic::AtomicModeReq, connector, crtc, dumbbuffer::DumbBuffer, framebuffer, plane,
	property,
};
use drm::{ClientCapability, Device as _, control};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, RawFd};

struct Card(File);
impl AsFd for Card {
	fn as_fd(&self) -> BorrowedFd<'_> {
		self.0.as_fd()
	}
}
impl Card {
	/// The same open file once more.
	fn again(&self) -> Result<Card, String> {
		self.0.try_clone().map(Card).map_err(text)
	}
}
impl drm::Device for Card {}
impl drm::control::Device for Card {}

type Props = HashMap<String, property::Handle>;

struct Plane {
	id: plane::Handle,
	props: Props,
}

/// Another monitor beside the first: it shows the same picture, fitted and centered.
struct Mirror {
	con: connector::Handle,
	crtc: crtc::Handle,
	plane: Plane,
	/// Its connector's name, for the log.
	name: String,
	mode: Mode,
	w: i32,
	h: i32,
	/// Where the shared picture sits on its mode.
	area: Rect,
	dpms: Option<property::Handle>,
}

impl Mirror {
	/// A point of the first screen, on this one.
	fn point(&self, x: i32, y: i32, (w, h): (i32, i32)) -> (i32, i32) {
		let a = self.area;
		let x = a.x + (i64::from(x) * i64::from(a.w) / i64::from(w.max(1))) as i32;
		let y = a.y + (i64::from(y) * i64::from(a.h) / i64::from(h.max(1))) as i32;
		(x.clamp(a.x, a.x + a.w - 1), y.clamp(a.y, a.y + a.h - 1))
	}
}

struct Picture {
	buffer: DumbBuffer,
	fb: framebuffer::Handle,
	/// The same memory, with the opacity ignored.
	solid: framebuffer::Handle,
}

/// The graphics chip, and what the display knows of the buffers it draws into.
struct Chip {
	gpu: Shared,
	known: Vec<(Frame, framebuffer::Handle)>,
}

/// A buffer of the graphics chip, as the display wants to hear of it.
struct Drawn(Frame, (u32, u32), control::RawResourceHandle);
impl Buffer for Drawn {
	fn size(&self) -> (u32, u32) {
		self.1
	}
	fn format(&self) -> DrmFourcc {
		DrmFourcc::Xrgb8888
	}
	fn pitch(&self) -> u32 {
		self.0.pitch
	}
	fn handle(&self) -> drm::buffer::Handle {
		self.2.into()
	}
}

/// How large the picture of a pointer is: every display that has a plane for one can show this.
const MARK: i32 = 64;

type Mark = ([DumbBuffer; 2], Option<u64>, (i32, i32));

pub struct Screen {
	/// None without a chip, or once it failed.
	chip: Option<Chip>,
	/// The chip, once it was looked for: apps may use it where the display has layers of its own, too.
	any: Option<Option<Shared>>,
	card: Card,
	pub w: i32,
	pub h: i32,
	/// Its width and height in millimetres, where the monitor says.
	pub mm: Option<(u32, u32)>,
	crtc: crtc::Handle,
	con: connector::Handle,
	mode: Mode,
	/// Which display it is, what modes that has, and one that it didn't take.
	pub name: String,
	pub modes: Vec<Listed>,
	pub refused: Option<display::Mode>,
	/// What it hangs on was unplugged and nothing else is there: the picture goes on for nobody.
	lost: bool,
	planes: Vec<Plane>,
	/// Other monitors that show the same picture.
	mirrors: Vec<Mirror>,
	/// Monitors that were tried and refused, so that hotplug does not retry them on every event.
	skipped: Vec<(connector::Handle, display::Mode)>,
	/// The display controller wants colours that aren't multiplied with their opacity.
	straight: bool,
	/// Layers as planes. Off when the hardware refuses.
	layered: bool,
	pictures: [Option<Picture>; LAYERS],
	whole: Vec<Picture>,
	/// The pointer on the cursor plane: two pictures by turns, the number of the one that is shown, and which
	/// point of it points. Phones' touchscreens need none.
	mark: Option<Mark>,
	/// Where it was put last.
	marked: Option<(i32, i32)>,
	no_mark: bool,
	/// How the picture lies on the panel.
	pub turn: Turn,
	/// For turning: half the size, where the display can enlarge it.
	halves: Vec<Picture>,
	can_grow: bool,
	composite: Surface,
	front: usize,
}

fn text(e: impl std::fmt::Display) -> String {
	format!("screen: {e}")
}

/// The properties of a part of the display controller, by name, with their values.
type Named = HashMap<String, (property::Handle, u64)>;
fn named(card: &Card, set: drm::control::PropertyValueSet) -> Named {
	let one = |(&id, &v): (&property::Handle, &u64)| {
		let name = card.get_property(id).ok()?.name().to_str().ok()?.to_owned();
		Some((name, (id, v)))
	};
	set.iter().filter_map(one).collect()
}

/// The monitor to use: the one in use as long as it is connected, otherwise the first that is.
fn monitor(
	card: &Card,
	keep: Option<connector::Handle>,
) -> Result<Option<connector::Info>, String> {
	let res = card.resource_handles().map_err(text)?;
	let mut all: Vec<_> = res
		.connectors()
		.iter()
		.filter_map(|c| card.get_connector(*c, false).ok())
		.filter(|c| c.state() == connector::State::Connected && !c.modes().is_empty())
		.collect();
	all.sort_by_key(|c| Some(c.handle()) != keep);
	Ok(all.into_iter().next())
}

/// A controller that can drive this connector and no other output yet.
fn free_crtc(
	card: &Card,
	res: &control::ResourceHandles,
	con: &connector::Info,
	taken: &[crtc::Handle],
) -> Option<crtc::Handle> {
	let free = |c: crtc::Handle| !taken.contains(&c);
	let current = con
		.current_encoder()
		.and_then(|e| card.get_encoder(e).ok())
		.and_then(|e| e.crtc());
	current.filter(|c| free(*c)).or_else(|| {
		con.encoders()
			.iter()
			.filter_map(|e| card.get_encoder(*e).ok())
			.flat_map(|e| res.filter_crtcs(e.possible_crtcs()))
			.find(|c| free(*c))
	})
}

/// Monitors other than the first that are connected, in a stable order.
fn other_monitors(card: &Card, primary: connector::Handle) -> Result<Vec<connector::Info>, String> {
	let res = card.resource_handles().map_err(text)?;
	let mut all: Vec<_> = res
		.connectors()
		.iter()
		.filter_map(|c| card.get_connector(*c, false).ok())
		.filter(|c| {
			c.handle() != primary
				&& c.state() == connector::State::Connected
				&& !c.modes().is_empty()
				&& !matches!(c.interface(), connector::Interface::Writeback)
		})
		.collect();
	all.sort_by_key(|c| u32::from(c.handle()));
	Ok(all)
}

/// What it takes to show the first screen's picture on every other connected monitor.
fn plan_mirrors(
	card: &Card,
	primary: connector::Handle,
	primary_crtc: crtc::Handle,
	primary_plane: plane::Handle,
	primary_size: (i32, i32),
) -> Result<Vec<Mirror>, String> {
	let res = card.resource_handles().map_err(text)?;
	let driver = card
		.get_driver()
		.map(|d| d.name().to_string_lossy().into_owned())
		.unwrap_or_default();
	let mut taken_crtcs = vec![primary_crtc];
	let mut taken_planes = vec![primary_plane];
	let mut out = vec![];
	for c in other_monitors(card, primary)? {
		let Some(crtc) = free_crtc(card, &res, &c, &taken_crtcs) else {
			eprintln!("{c}: no display controller is free for it");
			continue;
		};
		let mut choices = vec![];
		for id in card.plane_handles().map_err(text)? {
			if taken_planes.contains(&id) {
				continue;
			}
			let Ok(info) = card.get_plane(id) else {
				continue;
			};
			if !res.filter_crtcs(info.possible_crtcs()).contains(&crtc) {
				continue;
			}
			let Ok(props) = card.get_properties(id) else {
				continue;
			};
			let p = named(card, props);
			let kind = p.get("type").map_or(0, |t| t.1);
			if kind == PlaneType::Cursor as u32 as u64 && driver != "tegra" {
				continue;
			}
			let needed = [
				"FB_ID", "CRTC_ID", "SRC_X", "SRC_Y", "SRC_W", "SRC_H", "CRTC_X", "CRTC_Y",
				"CRTC_W", "CRTC_H",
			];
			if !needed.iter().all(|k| p.contains_key(*k)) {
				continue;
			}
			let props = p.into_iter().map(|(k, v)| (k, v.0)).collect();
			choices.push((
				kind != PlaneType::Primary as u32 as u64,
				Plane { id, props },
			));
		}
		choices.sort_by_key(|p| p.0);
		let Some((_, plane)) = choices.into_iter().next() else {
			eprintln!("{c}: no plane is free for it");
			continue;
		};
		let all = listed(&c);
		let mode = c.modes()[display::choose(&all, None, None)];
		let (w, h) = (mode.size().0 as i32, mode.size().1 as i32);
		let area = display::mirror_area(primary_size, (w, h));
		let dpms = card
			.get_properties(c.handle())
			.ok()
			.and_then(|p| named(card, p).get("DPMS").map(|v| v.0));
		let id = plane.id;
		out.push(Mirror {
			con: c.handle(),
			crtc,
			plane,
			name: c.to_string(),
			mode,
			w,
			h,
			area,
			dpms,
		});
		taken_crtcs.push(crtc);
		taken_planes.push(id);
	}
	Ok(out)
}
fn plain(m: &Mode) -> display::Mode {
	let (w, h) = m.size();
	display::Mode {
		w: w as i32,
		h: h as i32,
		hz: m.vrefresh(),
	}
}
/// Its modes, in its own order.
fn listed(con: &connector::Info) -> Vec<Listed> {
	let one = |m: &Mode| Listed {
		mode: plain(m),
		odd: (m.flags()).intersects(ModeFlags::INTERLACE | ModeFlags::DBLSCAN),
		preferred: m.mode_type().contains(ModeTypeFlags::PREFERRED),
	};
	con.modes().iter().map(one).collect()
}
/// What a choice of mode is kept under: the display itself, or what it hangs on if it doesn't say.
fn name(card: &Card, con: &connector::Info) -> String {
	let edid = (card.get_properties(con.handle()).ok())
		.and_then(|p| Some(named(card, p).get("EDID")?.1))
		.filter(|id| *id != 0)
		.and_then(|id| card.get_property_blob(id).ok());
	edid.and_then(|e| display::identity(&e))
		.unwrap_or_else(|| con.to_string())
}

/// What [`Screen::open`] says when only a monitor is missing.
const NONE: &str = "nothing is connected";

/// Drivers that only write into the picture that the boot loader has set up: no chip draws there.
fn left_by_firmware(driver: &str) -> bool {
	["simpledrm", "efidrm", "vesadrm", "ofdrm"].contains(&driver)
}

impl Screen {
	/// The same, but a device that starts before its monitor is on waits for that.
	pub fn wait(plugs: Option<&mut super::plugs::Plugs>, modes: &Value) -> Result<Screen, String> {
		let first = Screen::open(modes);
		let (Some(plugs), Err(e)) = (plugs, &first) else {
			return first;
		};
		if e == NONE {
			eprintln!("{NONE}, so this waits for a monitor");
		}
		let mut now = first;
		while now.as_ref().is_err_and(|e| e == NONE) {
			plugs.wait();
			now = Screen::open(modes);
		}
		now
	}
	/// `modes` are those that were chosen, by display.
	pub fn open(modes: &Value) -> Result<Screen, String> {
		let mut last = "no screen found".to_string();
		let open = |i| {
			let mut how = File::options();
			let f = how.read(true).write(true);
			f.open(format!("/dev/dri/card{i}")).ok().map(Card)
		};
		let mut cards: Vec<Card> = (0..4).filter_map(open).collect();
		// The same screen can be there twice: as the boot loader left it, and with the driver of its chip.
		cards.sort_by_key(|c| {
			c.get_driver()
				.is_ok_and(|d| left_by_firmware(&d.name().to_string_lossy()))
		});
		for card in cards {
			match Self::start(card, &[], modes, None) {
				Ok(s) => return Ok(s),
				// Another card may fail for another reason, but a monitor can still come to this one.
				Err(e) if last != NONE => last = e,
				Err(_) => {}
			}
		}
		Err(last)
	}

	/// Something about the monitors changed. True when the picture has another size or place now, and everything
	/// has to be shown again.
	pub fn look_again(&mut self, modes: &Value) -> Result<bool, String> {
		let Some(con) = monitor(&self.card, Some(self.con))? else {
			self.lost = true;
			return Ok(false);
		};
		let (name, all) = (name(&self.card, &con), listed(&con));
		// Another display may take what this one didn't.
		let refused = self.refused.filter(|_| name == self.name);
		let mode = con.modes()[display::choose(&all, display::wish(modes, &name), refused)];
		if con.handle() == self.con && mode == self.mode && !self.lost {
			let beside = plan_mirrors(
				&self.card,
				self.con,
				self.crtc,
				self.planes[0].id,
				(self.w, self.h),
			);
			let same = beside.is_ok_and(|plan| {
				let mut want: Vec<_> = plan
					.iter()
					.map(|m| (u32::from(m.con), plain(&m.mode)))
					.collect();
				let mut have: Vec<_> = self
					.mirrors
					.iter()
					.map(|m| (u32::from(m.con), plain(&m.mode)))
					.chain(self.skipped.iter().map(|(c, m)| (u32::from(*c), *m)))
					.collect();
				want.sort_by_key(|m| m.0);
				have.sort_by_key(|m| m.0);
				want == have
			});
			if same {
				(self.name, self.modes, self.refused) = (name, all, refused);
				return Ok(false);
			}
		}
		// The same open file: a second one couldn't change what is shown.
		let card = self.card.again()?;
		let old: Vec<_> = std::iter::once((self.con, self.crtc))
			.chain(self.mirrors.iter().map(|m| (m.con, m.crtc)))
			.collect();
		let new = Self::start(card, &old, modes, refused)?;
		std::mem::replace(self, new).free();
		Ok(true)
	}

	/// Gives the memory back that the display used.
	fn free(mut self) {
		self.no_chip();
		let mark = self.mark.take().into_iter().flat_map(|m| m.0);
		for b in mark {
			let _ = self.card.destroy_dumb_buffer(b);
		}
		let pictures = std::mem::take(&mut self.pictures);
		let rest = std::mem::take(&mut self.whole).into_iter();
		for p in rest
			.chain(std::mem::take(&mut self.halves))
			.chain(pictures.into_iter().flatten())
		{
			if let Err(e) = self.discard(p) {
				eprintln!("{e}");
			}
		}
	}
	fn discard(&self, p: Picture) -> Result<(), String> {
		if p.solid != p.fb {
			self.card.destroy_framebuffer(p.solid).map_err(text)?;
		}
		self.card.destroy_framebuffer(p.fb).map_err(text)?;
		self.card.destroy_dumb_buffer(p.buffer).map_err(text)
	}

	/// Whether another monitor is showing the same picture.
	pub fn mirrored(&self) -> bool {
		!self.mirrors.is_empty()
	}
	/// The mode in use.
	pub fn mode(&self) -> display::Mode {
		plain(&self.mode)
	}
	pub fn fd(&self) -> RawFd {
		self.card.0.as_raw_fd()
	}
	/// The frames that are on the screen since the last time: the number of the refresh of each.
	pub fn flips(&self) -> Result<Vec<u32>, String> {
		let all = self.card.receive_events().map_err(text)?;
		let one = |e| match e {
			Flip::PageFlip(f) if f.crtc == self.crtc => Some(f.frame),
			_ => None,
		};
		Ok(all.filter_map(one).collect())
	}
	/// Copies the layers that aren't shown as well, while there is time.
	pub fn prepare(&mut self, l: &mut Launcher) -> Result<(), String> {
		for i in 0..LAYERS {
			if self.layered {
				if l.layers[i].s.w > 1 {
					self.upload(l, i)?;
				} else if let Some(p) = self.pictures[i].take() {
					// The layer is gone, and nothing has shown it since the last frame.
					self.discard(p)?;
				}
			} else if let Some(c) = &mut self.chip {
				c.gpu.borrow_mut().upload(l, i);
			}
		}
		Ok(())
	}

	/// Shows the first picture, in the mode that was chosen or, if the display doesn't take that, in its own.
	/// `old` are the outputs used until now, and what drove them.
	fn start(
		card: Card,
		old: &[(connector::Handle, crtc::Handle)],
		modes: &Value,
		mut refused: Option<display::Mode>,
	) -> Result<Screen, String> {
		let con = monitor(&card, old.first().map(|w| w.0))?.ok_or(NONE)?;
		let (name, all) = (name(&card, &con), listed(&con));
		let wish = display::wish(modes, &name);
		let own = display::choose(&all, None, None);
		loop {
			let at = display::choose(&all, wish, refused);
			match Self::on(card.again()?, old, &con, con.modes()[at]) {
				Err(e) if at != own => {
					eprintln!("{} doesn't work, so the display chooses: {e}", all[at].mode);
					refused = Some(all[at].mode);
				}
				s => {
					return s.map(|s| Screen {
						name,
						modes: all,
						refused,
						..s
					});
				}
			}
		}
	}
	fn on(
		card: Card,
		old: &[(connector::Handle, crtc::Handle)],
		con: &connector::Info,
		mode: Mode,
	) -> Result<Screen, String> {
		card.set_client_capability(ClientCapability::UniversalPlanes, true)
			.map_err(text)?;
		card.set_client_capability(ClientCapability::Atomic, true)
			.map_err(text)?;
		let res = card.resource_handles().map_err(text)?;
		// Stay with the controller that shows the picture now, if there is one.
		let crtc = free_crtc(&card, &res, con, &[]).ok_or("nothing drives this screen")?;
		let driver = card
			.get_driver()
			.map(|d| d.name().to_string_lossy().into_owned())
			.unwrap_or_default();
		let mut planes = vec![];
		for id in card.plane_handles().map_err(text)? {
			let info = card.get_plane(id).map_err(text)?;
			if !res.filter_crtcs(info.possible_crtcs()).contains(&crtc) {
				continue;
			}
			let p = named(&card, card.get_properties(id).map_err(text)?);
			let kind = p.get("type").map_or(0, |t| t.1);
			// Real cursor planes are small. On the first Tegras the third ordinary plane only has that name.
			if kind != PlaneType::Cursor as u32 as u64 || driver == "tegra" {
				planes.push((
					kind != PlaneType::Primary as u32 as u64,
					Plane {
						id,
						props: p.into_iter().map(|(k, v)| (k, v.0)).collect(),
					},
				));
			}
		}
		planes.sort_by_key(|p| p.0);
		let planes: Vec<Plane> = planes.into_iter().map(|p| p.1).collect();
		if planes.is_empty() {
			return Err("the screen has no planes".into());
		}
		let (w, h) = (mode.size().0 as i32, mode.size().1 as i32);
		let planned =
			plan_mirrors(&card, con.handle(), crtc, planes[0].id, (w, h)).unwrap_or_else(|e| {
				eprintln!("monitors beside it: {e}");
				vec![]
			});
		// A second screen shows one picture, so the layers are put together where both can have it.
		let layered = planes.len() >= 3
			&& std::env::var_os("PSHELL_NO_PLANES").is_none()
			&& gpu::wanted() != Some(true)
			&& planned.is_empty();
		let mut s = Screen {
			chip: None,
			any: None,
			w,
			h,
			mm: con.size().filter(|(w, h)| *w > 0 && *h > 0),
			crtc,
			con: con.handle(),
			mode,
			name: String::new(),
			modes: vec![],
			refused: None,
			lost: false,
			planes,
			mirrors: vec![],
			skipped: vec![],
			straight: driver == "tegra",
			layered,
			card,
			pictures: Default::default(),
			mark: None,
			marked: None,
			no_mark: driver == "tegra",
			whole: vec![],
			turn: Turn {
				n: 0,
				on: Rect::new(0, 0, w, h),
			},
			halves: vec![],
			can_grow: layered,
			composite: Surface::default(),
			front: 0,
		};
		let first = s.picture(w, h, true)?;
		s.whole.push(first);
		// Light the screen with an empty picture; everything after this only changes planes.
		let mut r = AtomicModeReq::new();
		let cp = named(&s.card, s.card.get_properties(con.handle()).map_err(text)?);
		let rp = named(&s.card, s.card.get_properties(crtc).map_err(text)?);
		let blob = s.card.create_property_blob(&mode).map_err(text)?;
		r.add_property(
			con.handle(),
			cp.get("CRTC_ID").ok_or("no CRTC_ID")?.0,
			property::Value::CRTC(Some(crtc)),
		);
		r.add_property(crtc, rp.get("MODE_ID").ok_or("no MODE_ID")?.0, blob);
		r.add_property(
			crtc,
			rp.get("ACTIVE").ok_or("no ACTIVE")?.0,
			property::Value::Boolean(true),
		);
		for was in old {
			s.leave(&mut r, *was)?;
		}
		let all = Rect::new(0, 0, w, h);
		s.plane(&mut r, 0, Some((s.whole[0].fb, all, all)))?;
		for i in 1..s.planes.len() {
			s.plane(&mut r, i, None)?;
		}
		if let Err(e) = s.card.atomic_commit(Flags::ALLOW_MODESET, r) {
			s.free();
			return Err(format!("can't take over the screen: {e}"));
		}
		if !s.layered {
			s.find_chip();
		}
		let how = match &s.chip {
			_ if s.layered => "layers in hardware".into(),
			Some(c) => format!("layers put together by {}", c.gpu.borrow().name),
			None => "layers put together by the processor".into(),
		};
		eprintln!("{driver} {w}x{h}, {} planes, {how}", s.planes.len());
		s.start_mirrors(planned);
		Ok(s)
	}

	/// Turns on each extra monitor, one at a time, so that one that refuses does not take the others down.
	fn start_mirrors(&mut self, planned: Vec<Mirror>) {
		for m in planned {
			let fb = self.whole[0].fb;
			match self.connect_mirror(&m, fb) {
				Ok(()) => {
					eprintln!(
						"{} shows the same picture: {}x{} in {}x{}",
						m.name, m.area.w, m.area.h, m.w, m.h
					);
					self.mirrors.push(m);
				}
				Err(e) => {
					eprintln!("{} stays dark: {e}", m.name);
					self.skipped.push((m.con, plain(&m.mode)));
				}
			}
		}
	}
	fn connect_mirror(&self, m: &Mirror, fb: framebuffer::Handle) -> Result<(), String> {
		let mut r = AtomicModeReq::new();
		let cp = named(&self.card, self.card.get_properties(m.con).map_err(text)?);
		r.add_property(
			m.con,
			cp.get("CRTC_ID").ok_or("no CRTC_ID")?.0,
			property::Value::CRTC(Some(m.crtc)),
		);
		if let Some(id) = m.dpms {
			r.add_property(m.con, id, property::Value::UnsignedRange(0));
		}
		let rp = named(&self.card, self.card.get_properties(m.crtc).map_err(text)?);
		let blob = self.card.create_property_blob(&m.mode).map_err(text)?;
		r.add_property(m.crtc, rp.get("MODE_ID").ok_or("no MODE_ID")?.0, blob);
		r.add_property(
			m.crtc,
			rp.get("ACTIVE").ok_or("no ACTIVE")?.0,
			property::Value::Boolean(true),
		);
		let from = Rect::new(0, 0, self.w, self.h);
		self.set_plane(&mut r, &m.plane, m.crtc, Some((fb, from, m.area)))?;
		self.card
			.atomic_commit(Flags::ALLOW_MODESET, r)
			.map_err(|e| format!("can't take it over: {e}"))
	}

	/// Looks for a graphics chip to put the layers together.
	fn find_chip(&mut self) {
		if gpu::wanted() == Some(false) || self.chip.is_some() {
			return;
		}
		if let Some(gpu) = self.for_apps() {
			self.chip = Some(Chip { gpu, known: vec![] });
		}
	}
	/// The graphics chip, for buffers of apps.
	pub fn for_apps(&mut self) -> Option<Shared> {
		if gpu::wanted() == Some(false) {
			return None;
		}
		if self.any.is_none() {
			let card = self.card.0.try_clone().map_err(|e| e.to_string());
			let new = card.and_then(|c| Gpu::new(c.into(), self.w, self.h));
			let new = new.inspect_err(|e| eprintln!("without the graphics chip: {e}"));
			self.any = Some(new.ok().map(|g| std::rc::Rc::new(g.into())));
		}
		self.any.clone().flatten()
	}
	/// Whether the chip can show the buffers of the app in front without a copy.
	pub fn draws_apps(&self) -> bool {
		self.chip.is_some() && !self.layered
	}
	/// What the app in front shows from now on instead of what is on its layer.
	pub fn live(&mut self, what: Option<Live>) {
		if let Some(c) = &self.chip {
			c.gpu.borrow_mut().live = what;
		}
	}

	/// Gives back all that the graphics chip had.
	fn no_chip(&mut self) {
		let Some(c) = self.chip.take() else { return };
		for (_, fb) in &c.known {
			let _ = self.card.destroy_framebuffer(*fb);
		}
	}

	/// Lets the graphics chip draw, and shows that. False when it can't: then it isn't asked again.
	fn by_chip(&mut self, draw: impl FnOnce(&mut Gpu)) -> io::Result<bool> {
		let Some(c) = &mut self.chip else {
			return Ok(false);
		};
		let mut gpu = c.gpu.borrow_mut();
		gpu.settle();
		draw(&mut gpu);
		let taken = gpu.take();
		drop(gpu);
		let shown = taken.and_then(|f| {
			if let Some((_, fb)) = c.known.iter().find(|k| k.0 == f) {
				return Ok(*fb);
			}
			let raw = control::RawResourceHandle::new(f.handle).ok_or("a buffer without a name")?;
			let size = (self.w as u32, self.h as u32);
			let fb = (self.card)
				.add_framebuffer(&Drawn(f, size, raw), 24, 32)
				.map_err(text)?;
			c.known.push((f, fb));
			Ok(fb)
		});
		let all = Rect::new(0, 0, self.w, self.h);
		let sent = shown.and_then(|fb| {
			let mut r = AtomicModeReq::new();
			self.plane(&mut r, 0, Some((fb, all, all)))?;
			self.clear_other_planes(&mut r)?;
			self.mirror_planes(&mut r, fb, all)?;
			Ok(r)
		});
		let sent =
			sent.map(|r| (self.card).atomic_commit(Flags::NONBLOCK | Flags::PAGE_FLIP_EVENT, r));
		let e = match sent {
			Ok(Ok(())) => {
				// The empty picture that lit the screen, once two others were shown after it.
				if self.chip.as_ref().is_some_and(|c| c.known.len() > 1) {
					for p in std::mem::take(&mut self.whole) {
						let _ = self.discard(p);
					}
				}
				return Ok(true);
			}
			Ok(Err(e)) if e.raw_os_error() == Some(libc::EBUSY) => {
				if let Some(c) = &mut self.chip {
					c.gpu.borrow_mut().refused();
				}
				return Err(e);
			}
			Ok(Err(e)) => e.to_string(),
			Err(e) => e,
		};
		eprintln!(
			"the graphics chip failed: {e}. The processor puts the layers together from now on."
		);
		self.no_chip();
		Ok(false)
	}

	/// Switches off the monitor used before, and what drove it, unless they are still in use.
	fn leave(
		&self,
		r: &mut AtomicModeReq,
		(con, crtc): (connector::Handle, crtc::Handle),
	) -> Result<(), String> {
		if con != self.con {
			let p = named(&self.card, self.card.get_properties(con).map_err(text)?);
			if let Some(id) = p.get("CRTC_ID") {
				r.add_property(con, id.0, property::Value::CRTC(None));
			}
		}
		if crtc != self.crtc {
			let p = named(&self.card, self.card.get_properties(crtc).map_err(text)?);
			if let Some((mode, on)) = p.get("MODE_ID").zip(p.get("ACTIVE")) {
				r.add_property(crtc, mode.0, property::Value::Blob(0));
				r.add_property(crtc, on.0, property::Value::Boolean(false));
			}
		}
		Ok(())
	}

	/// Whether the colours can be shifted.
	pub fn warms(&self) -> bool {
		self.card
			.get_crtc(self.crtc)
			.is_ok_and(|c| c.gamma_length() > 1)
	}
	/// Takes away blue, and a little green: 0 is as the panel is, 1 is candle light.
	pub fn warm(&self, much: f32) -> io::Result<()> {
		self.gamma(self.crtc, much)?;
		for m in &self.mirrors {
			let _ = self.gamma(m.crtc, much);
		}
		Ok(())
	}
	fn gamma(&self, crtc: crtc::Handle, much: f32) -> io::Result<()> {
		let n = self.card.get_crtc(crtc)?.gamma_length() as usize;
		let ramp = |part: f32| -> Vec<u16> {
			let step = 65535.0 * part / (n.max(2) - 1) as f32;
			(0..n).map(|i| (i as f32 * step) as u16).collect()
		};
		let (r, g, b) = (ramp(1.0), ramp(1.0 - 0.33 * much), ramp(1.0 - 0.68 * much));
		self.card.set_gamma(crtc, &r, &g, &b)
	}

	/// The backlight, where there is one. A screen without one is told to show nothing.
	pub fn light(&self, on: bool) {
		if !backlight::set(backlight::ALL.as_ref(), on) {
			self.dpms(self.con, on);
		}
		for m in &self.mirrors {
			self.dpms(m.con, on);
		}
	}
	fn dpms(&self, con: connector::Handle, on: bool) {
		let Ok(props) = self.card.get_properties(con) else {
			return;
		};
		for (&id, _) in props.iter() {
			if self
				.card
				.get_property(id)
				.is_ok_and(|p| p.name().to_bytes() == b"DPMS")
				&& let Err(e) = self.card.set_property(con, id, if on { 0 } else { 3 })
			{
				eprintln!(
					"the screen doesn't turn {}: {e}",
					if on { "on" } else { "off" }
				);
			}
		}
	}

	/// Shows where a mouse points when it acts as a finger: a ring, filled while pressed.
	pub fn pointer(&mut self, x: f32, y: f32, down: bool) {
		// Far from the numbers that the desktop uses.
		self.point(x as i32, y as i32, u64::MAX - down as u64, || {
			let mut s = Surface::new(MARK, MARK);
			let c = MARK / 2;
			let mut ring =
				|r: i32, rgb: u32| s.round(Rect::new(c - r, c - r, 2 * r, 2 * r), r as f32, rgb);
			if down {
				ring(17, 0x5000_0000);
				ring(15, 0xb0ff_ffff);
			} else {
				ring(11, 0xa000_0000);
				ring(9, 0xffff_ffff);
				ring(6, 0xa000_0000);
				ring(5, 0);
			}
			(s, (c, c))
		});
	}

	/// Shows a picture where a mouse points, on the cursor plane, which needs no layer of the shell's own and no
	/// redrawing. `key` is another number for each picture, `draw` makes it and says which point of it points.
	/// False when the display has no such plane.
	// The old cursor calls leave the cursor plane out of every atomic commit, which is what is wanted.
	#[allow(deprecated)]
	pub fn point(
		&mut self,
		x: i32,
		y: i32,
		key: u64,
		draw: impl FnOnce() -> (Surface, (i32, i32)),
	) -> bool {
		if self.no_mark {
			return false;
		}
		if self.mark.as_ref().is_none_or(|m| m.1 != Some(key)) && self.draw_mark(key, draw).is_err()
		{
			self.no_mark = true;
			let _ = self
				.card
				.set_cursor2(self.crtc, None::<&DumbBuffer>, (0, 0));
			for m in &self.mirrors {
				let _ = self.card.set_cursor2(m.crtc, None::<&DumbBuffer>, (0, 0));
			}
			return false;
		}
		let hot = self.mark.as_ref().map_or((0, 0), |m| m.2);
		if self.marked != Some((x, y)) {
			self.marked = Some((x, y));
			let _ = (self.card).move_cursor(self.crtc, (x - hot.0, y - hot.1));
			for m in &self.mirrors {
				let (x, y) = m.point(x, y, (self.w, self.h));
				let _ = (self.card).move_cursor(m.crtc, (x - hot.0, y - hot.1));
			}
		}
		true
	}
	/// No pointer: a finger was used last.
	pub fn no_pointer(&mut self) {
		if self.mark.as_ref().is_some_and(|m| m.1 != Some(0)) {
			self.point(0, 0, 0, || (Surface::new(MARK, MARK), (0, 0)));
		}
	}
	#[allow(deprecated)]
	fn draw_mark(
		&mut self,
		key: u64,
		draw: impl FnOnce() -> (Surface, (i32, i32)),
	) -> io::Result<()> {
		if self.mark.is_none() {
			let size = (MARK as u32, MARK as u32);
			let make = || self.card.create_dumb_buffer(size, DrmFourcc::Argb8888, 32);
			self.mark = Some(([make()?, make()?], None, (0, 0)));
		}
		let Some((pics, shown, at)) = &mut self.mark else {
			return Ok(());
		};
		let (mut s, mut hot) = draw();
		let most = s.w.max(s.h);
		if most > MARK {
			// No display has to show larger ones.
			let small = |v: i32| v * MARK / most;
			s = s.resized(small(s.w).max(1), small(s.h).max(1));
			hot = (small(hot.0), small(hot.1));
		}
		// The one that isn't on the screen gets the new picture.
		pics.swap(0, 1);
		let b = &mut pics[0];
		let pitch = b.pitch() as usize;
		let mut map = self.card.map_dumb_buffer(b)?;
		for y in 0..MARK as usize {
			map[y * pitch..][..MARK as usize * 4].fill(0);
		}
		super::turn::turned(&s, s.bounds(), self.turn, |x, y, row| {
			let line = &mut map[y as usize * pitch + x as usize * 4..];
			for (o, p) in line.as_chunks_mut::<4>().0.iter_mut().zip(row) {
				o.copy_from_slice(&p.to_le_bytes());
			}
		});
		drop(map);
		let p = (self.turn).inside(Rect::new(hot.0, hot.1, 1, 1), s.w, s.h);
		self.card.set_cursor2(self.crtc, Some(&*b), (p.x, p.y))?;
		for m in &self.mirrors {
			let _ = self.card.set_cursor2(m.crtc, Some(&*b), (p.x, p.y));
		}
		(*shown, *at, self.marked) = (Some(key), (p.x, p.y), None);
		Ok(())
	}

	fn picture(&self, w: i32, h: i32, only_solid: bool) -> Result<Picture, String> {
		let buffer = self
			.card
			.create_dumb_buffer((w as u32, h as u32), DrmFourcc::Argb8888, 32)
			.map_err(|e| format!("no memory for a {w}x{h} layer: {e}"))?;
		let solid = self.card.add_framebuffer(&buffer, 24, 32).map_err(text)?;
		let fb = if only_solid {
			solid
		} else {
			self.card.add_framebuffer(&buffer, 32, 32).map_err(text)?
		};
		Ok(Picture { buffer, fb, solid })
	}

	fn plane(
		&self,
		r: &mut AtomicModeReq,
		i: usize,
		show: Option<(framebuffer::Handle, Rect, Rect)>,
	) -> Result<(), String> {
		self.set_plane(r, &self.planes[i], self.crtc, show)
	}
	fn set_plane(
		&self,
		r: &mut AtomicModeReq,
		plane: &Plane,
		crtc: crtc::Handle,
		show: Option<(framebuffer::Handle, Rect, Rect)>,
	) -> Result<(), String> {
		let mut set = |k: &str, v: property::Value<'static>| {
			plane
				.props
				.get(k)
				.map(|id| r.add_property(plane.id, *id, v))
				.ok_or(format!("the screen has no {k}"))
		};
		let Some((fb, from, to)) = show else {
			set("FB_ID", property::Value::Framebuffer(None))?;
			return set("CRTC_ID", property::Value::CRTC(None));
		};
		let u = property::Value::UnsignedRange;
		set("FB_ID", property::Value::Framebuffer(Some(fb)))?;
		set("CRTC_ID", property::Value::CRTC(Some(crtc)))?;
		for (k, v) in [
			("SRC_X", from.x),
			("SRC_Y", from.y),
			("SRC_W", from.w),
			("SRC_H", from.h),
		] {
			set(k, u((v as u64) << 16))?;
		}
		for (k, v) in [("CRTC_X", to.x), ("CRTC_Y", to.y)] {
			set(k, property::Value::SignedRange(v as i64))?;
		}
		for (k, v) in [("CRTC_W", to.w), ("CRTC_H", to.h)] {
			set(k, u(v as u64))?;
		}
		Ok(())
	}
	/// Switches off the primary planes that no layer and no mirror uses.
	fn clear_other_planes(&self, r: &mut AtomicModeReq) -> Result<(), String> {
		for i in 1..self.planes.len() {
			if self.mirrors.iter().any(|m| m.plane.id == self.planes[i].id) {
				continue;
			}
			self.plane(r, i, None)?;
		}
		Ok(())
	}
	/// Puts `fb` on every extra monitor, fitted and centered.
	fn mirror_planes(
		&self,
		r: &mut AtomicModeReq,
		fb: framebuffer::Handle,
		from: Rect,
	) -> Result<(), String> {
		for m in &self.mirrors {
			self.set_plane(r, &m.plane, m.crtc, Some((fb, from, m.area)))?;
		}
		Ok(())
	}

	/// The part of the panel to use for a turn. Beside a camera nothing is drawn.
	pub fn turned(&self, n: u8, cfg: &crate::config::Settings) -> Turn {
		let d = if n % 2 == 1 {
			crate::launcher::cutout::depth(cfg, self.w, self.h)
		} else {
			0
		};
		Turn {
			n,
			on: Rect::new(0, d, self.w, self.h - d),
		}
	}

	/// Shows one moment of turning.
	pub fn spin(&mut self, s: &Spin) -> io::Result<()> {
		let bad = |e: String| io::Error::other(e);
		let all = Rect::new(0, 0, self.w, self.h);
		if self.by_chip(|g| g.draw_spin(s))? {
			return Ok(());
		}
		loop {
			let (w, h) = if self.can_grow {
				(self.w / 2, self.h / 2)
			} else {
				(self.w, self.h)
			};
			while self.halves.len() < 2 {
				let p = self.picture(w, h, true).map_err(bad)?;
				self.halves.push(p);
			}
			self.front ^= 1;
			if (self.composite.w, self.composite.h) != (w, h) {
				self.composite = Surface::new(w, h);
			}
			s.draw(&mut self.composite, (self.w, self.h));
			copy(
				&self.card,
				&mut self.halves[self.front],
				&self.composite,
				Rect::new(0, 0, w, h),
				false,
				None,
			)?;
			let mut r = AtomicModeReq::new();
			let from = Rect::new(0, 0, w, h);
			let fb = self.halves[self.front].fb;
			self.plane(&mut r, 0, Some((fb, from, all))).map_err(bad)?;
			self.clear_other_planes(&mut r).map_err(bad)?;
			self.mirror_planes(&mut r, fb, from).map_err(bad)?;
			match self
				.card
				.atomic_commit(Flags::NONBLOCK | Flags::PAGE_FLIP_EVENT, r)
			{
				Err(e) if e.raw_os_error() != Some(libc::EBUSY) && self.can_grow => {
					self.can_grow = false;
					self.forget_halves().map_err(bad)?;
				}
				r => return r,
			}
		}
	}
	fn forget_halves(&mut self) -> Result<(), String> {
		for p in std::mem::take(&mut self.halves) {
			self.discard(p)?;
		}
		Ok(())
	}

	/// Copies what changed of a layer into the memory the display reads.
	fn upload(&mut self, l: &mut Launcher, i: usize) -> Result<(), String> {
		let layer = &mut l.layers[i];
		let t = self.turn;
		let (w, h) = if t.n % 2 == 0 {
			(layer.s.w, layer.s.h)
		} else {
			(layer.s.h, layer.s.w)
		};
		let size = (w as u32, h as u32);
		if self.pictures[i]
			.as_ref()
			.is_some_and(|p| p.buffer.size() != size)
		{
			// Not freed while it may still be on the screen: the kernel keeps it until then.
			if let Some(p) = self.pictures[i].take() {
				self.discard(p)?;
			}
		}
		if self.pictures[i].is_none() {
			self.pictures[i] = Some(self.picture(w, h, false)?);
			layer.damage = vec![layer.s.bounds()];
		}
		let Some(p) = self.pictures[i].as_mut() else {
			return Ok(());
		};
		for r in std::mem::take(&mut layer.damage) {
			copy(
				&self.card,
				p,
				&layer.s,
				r,
				self.straight && !layer.opaque,
				Some(t),
			)
			.map_err(text)?;
		}
		Ok(())
	}

	pub fn show(&mut self, l: &mut Launcher) -> io::Result<()> {
		l.moves.planes = self.layered;
		let scene = l.scene();
		let flags = Flags::NONBLOCK | Flags::PAGE_FLIP_EVENT;
		let bad = |e: String| io::Error::other(e);
		if self.layered {
			for p in &scene {
				self.upload(l, p.id as usize).map_err(bad)?;
			}
			let r = self.request(l, &scene).map_err(bad)?;
			match self.card.atomic_commit(flags, r) {
				Err(e) if e.raw_os_error() == Some(libc::EBUSY) => return Err(e),
				// Some displays can't shrink a layer. Then only this is the processor's work.
				Err(_)
					if scene
						.iter()
						.any(|p| (p.from.w, p.from.h) != (p.to.w, p.to.h)) =>
				{
					// From now on the home screen fades instead of growing.
					l.moves.zooms = false;
				}
				Err(e) => {
					eprintln!(
						"the display refused {scene:?}: {e}. It gets one picture from now on."
					);
					self.layered = false;
					// What was sent to the display's layers has to go to the chip as well.
					for i in 0..LAYERS {
						if let Some(p) = self.pictures[i].take() {
							self.discard(p).map_err(bad)?;
						}
					}
					self.find_chip();
				}
				Ok(()) => return Ok(()),
			}
		}
		let t = self.turn;
		if !self.layered && self.by_chip(|g| g.draw(l, &scene, &t))? {
			return Ok(());
		}
		// Allocate the second scanout buffer only when we actually need software composition.
		while self.whole.len() < 2 {
			let next = self.picture(self.w, self.h, true).map_err(bad)?;
			self.whole.push(next);
		}
		self.front ^= 1;
		let panel = Rect::new(0, 0, self.w, self.h);
		let (w, h) = self.turn.size();
		let all = Rect::new(0, 0, w, h);
		let t = Some(self.turn);
		if let [p] = scene.as_slice()
			&& p.id == Id::App
			&& p.from == all
			&& p.to == all
		{
			copy(
				&self.card,
				&mut self.whole[self.front],
				&l.layers[Id::App as usize].s,
				all,
				false,
				t,
			)?;
		} else if self.turn.n == 0 {
			// Straight to where the display reads it. It only writes there: reading back is slow.
			self.composite = Surface::default();
			let (dx, dy) = (self.turn.on.x as usize, self.turn.on.y as usize);
			let buffer = &mut self.whole[self.front].buffer;
			let pitch = buffer.pitch() as usize;
			let mut map = self.card.map_dumb_buffer(buffer)?;
			l.compose_rows(w, h, &scene, |y, row| {
				let out = &mut map[(y as usize + dy) * pitch + dx * 4..][..row.len() * 4];
				if cfg!(target_endian = "little") {
					out.copy_from_slice(bytemuck::cast_slice(row));
				} else {
					for (o, p) in out.as_chunks_mut::<4>().0.iter_mut().zip(row) {
						*o = p.to_le_bytes();
					}
				}
			});
		} else {
			if (self.composite.w, self.composite.h) != (w, h) {
				self.composite = Surface::new(w, h);
			}
			l.compose_scene(&mut self.composite, &scene);
			copy(
				&self.card,
				&mut self.whole[self.front],
				&self.composite,
				all,
				false,
				t,
			)?;
		}
		// Software composition always consumes the complete scene.
		if !self.layered {
			for layer in &mut l.layers {
				layer.damage.clear();
			}
		}
		let mut r = AtomicModeReq::new();
		let fb = self.whole[self.front].fb;
		self.plane(&mut r, 0, Some((fb, panel, panel)))
			.map_err(bad)?;
		self.clear_other_planes(&mut r).map_err(bad)?;
		self.mirror_planes(&mut r, fb, panel).map_err(bad)?;
		self.card.atomic_commit(flags, r)
	}

	fn request(&self, l: &Launcher, scene: &[Put]) -> Result<AtomicModeReq, String> {
		let mut r = AtomicModeReq::new();
		for i in 0..self.planes.len() {
			let show = scene.get(i).and_then(|p| {
				self.pictures[p.id as usize].as_ref().map(|i| {
					let s = &l.layers[p.id as usize].s;
					(
						if l.solid(p.id) { i.solid } else { i.fb },
						self.turn.inside(p.from, s.w, s.h),
						self.turn.place(p.to),
					)
				})
			});
			self.plane(&mut r, i, show)?;
		}
		Ok(r)
	}
}

/// With a turn, the picture is turned on the way. One that is as large as the screen then goes to its place there.
fn copy(
	card: &Card,
	p: &mut Picture,
	s: &Surface,
	r: Rect,
	straight: bool,
	t: Option<Turn>,
) -> io::Result<()> {
	let pitch = p.buffer.pitch() as usize;
	let size = p.buffer.size();
	let mut map = card.map_dumb_buffer(&mut p.buffer)?;
	if let Some(t) = t.filter(|t| t.n > 0) {
		// Only the picture of the whole screen can be larger than what goes onto it.
		let own = if t.n % 2 == 0 {
			(s.w as u32, s.h as u32)
		} else {
			(s.h as u32, s.w as u32)
		};
		let (dx, dy) = if own == size {
			(0, 0)
		} else {
			(t.on.x, t.on.y)
		};
		turn::turned(s, r, t, |x, y, px| {
			let at = (y + dy) as usize * pitch + (x + dx) as usize * 4;
			for (o, c) in map[at..at + px.len() * 4]
				.as_chunks_mut::<4>()
				.0
				.iter_mut()
				.zip(px)
			{
				*o = (if straight { unmultiplied(*c) } else { *c }).to_le_bytes();
			}
		});
		return Ok(());
	}
	// The opaque app layer is already in scanout format. Avoid a scratch row
	// and a second copy for every row of every client frame.
	if cfg!(target_endian = "little") && !straight {
		let src: &[u8] = bytemuck::cast_slice(&s.px);
		let stride = s.w as usize * 4;
		let len = r.w as usize * 4;
		if len == stride && stride == pitch {
			let start = r.y as usize * stride;
			let end = start + r.h as usize * stride;
			map[start..end].copy_from_slice(&src[start..end]);
		} else {
			for y in r.y as usize..(r.y + r.h) as usize {
				let x = r.x as usize * 4;
				let (from, to) = (y * stride + x, y * pitch + x);
				map[to..to + len].copy_from_slice(&src[from..from + len]);
			}
		}
		return Ok(());
	}
	let mut line = vec![0u8; r.w as usize * 4];
	for y in r.y..r.y + r.h {
		let i = (y * s.w + r.x) as usize;
		for (o, &c) in line
			.as_chunks_mut::<4>()
			.0
			.iter_mut()
			.zip(&s.px[i..i + r.w as usize])
		{
			*o = (if straight { unmultiplied(c) } else { c }).to_le_bytes();
		}
		let at = y as usize * pitch + r.x as usize * 4;
		map[at..at + line.len()].copy_from_slice(&line);
	}
	Ok(())
}

fn unmultiplied(c: u32) -> u32 {
	let a = c >> 24;
	if a == 0 || a == 255 {
		return c;
	}
	let up = |s: u32| ((c >> s & 255) * 255 / a).min(255) << s;
	a << 24 | up(16) | up(8) | up(0)
}
