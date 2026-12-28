// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shell in a window of another Wayland compositor, to try it out beside the desktop there is. It stands in
//! for the real screen (`kms.rs`) and the real input devices (`touch.rs`), and leaves both alone.

use crate::display::{self, Listed};
use crate::draw::surface::{Rect, Surface};
use crate::launcher::{Id, Launcher, Put, Snap, Touch};
use crate::screen::gpu::{self, Gpu, Live, Shared};
use crate::screen::touch::Event;
use crate::screen::turn::{Spin, Turn};
use serde_json::Value;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, RawFd};
use std::sync::OnceLock;
use std::time::{Duration, Instant};
use wayland_client::protocol::{
    wl_buffer, wl_callback, wl_compositor, wl_keyboard, wl_output, wl_pointer, wl_registry,
    wl_seat, wl_shm, wl_shm_pool, wl_surface, wl_touch,
};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

const LEFT: u32 = 0x110;
/// The mouse is a finger too, with a number that no real one has.
const MOUSE: i32 = -1;
/// More are only needed when the compositor holds on to them; then a frame is left out.
const BUFFERS: usize = 4;

fn text(e: impl std::fmt::Display) -> String {
    format!("window: {e}")
}

#[derive(Default)]
struct State {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    wm: Option<xdg_wm_base::XdgWmBase>,
    /// The scale of each output.
    outputs: Vec<(wl_output::WlOutput, i32)>,
    /// The size that the compositor wants, in its own units.
    size: (i32, i32),
    configured: bool,
    closed: bool,
    /// Frames that were shown since the last time.
    flips: Vec<u32>,
    count: u32,
    events: Vec<Event>,
    /// Which finger of the compositor is which of ours, and where it is.
    fingers: [Option<(i32, f32, f32)>; 10],
    mouse: (f32, f32),
}

impl State {
    fn scale(&self) -> i32 {
        self.outputs.iter().map(|o| o.1).max().unwrap_or(1).max(1)
    }
    fn pixels(&self) -> (i32, i32) {
        let k = self.scale();
        (self.size.0 * k, self.size.1 * k)
    }
    fn finger(&mut self, what: Touch, id: i32, at: Option<(f64, f64)>) {
        let k = self.scale() as f32;
        let have = (self.fingers.iter()).position(|f| f.is_some_and(|f| f.0 == id));
        let slot = match have {
            Some(i) => Some(i),
            None if what == Touch::Down => self.fingers.iter().position(|f| f.is_none()),
            None => None,
        };
        let Some(i) = slot else { return };
        let (x, y) = match (at, self.fingers[i]) {
            (Some((x, y)), _) => (x as f32 * k, y as f32 * k),
            (None, Some((_, x, y))) => (x, y),
            _ => return,
        };
        self.fingers[i] = matches!(what, Touch::Down | Touch::Move).then_some((id, x, y));
        self.events.push(Event::Touch(what, i as i32, x, y));
    }
    fn let_go(&mut self) {
        for (id, ..) in self.fingers.into_iter().flatten() {
            self.finger(Touch::Cancel, id, None);
        }
    }
}

/// Memory that the compositor reads a picture from.
struct Picture {
    buffer: wl_buffer::WlBuffer,
    busy: std::sync::Arc<std::sync::atomic::AtomicBool>,
    at: *mut u8,
    len: usize,
}

impl Picture {
    fn new(shm: &wl_shm::WlShm, qh: &QueueHandle<State>, w: i32, h: i32) -> io::Result<Picture> {
        let len = w as usize * h as usize * 4;
        // SAFETY: a new descriptor, which nobody else has.
        let file = unsafe {
            let fd = libc::memfd_create(c"pshell".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            File::from_raw_fd(fd)
        };
        file.set_len(len as u64)?;
        // SAFETY: a new mapping of a file of this length; the kernel chooses the address.
        let at = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if at == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let busy = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let pool = shm.create_pool(file.as_fd(), len as i32, qh, ());
        let format = wl_shm::Format::Xrgb8888;
        let buffer = pool.create_buffer(0, w, h, w * 4, format, qh, busy.clone());
        pool.destroy();
        Ok(Picture {
            buffer,
            busy,
            at: at.cast(),
            len,
        })
    }
    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: mapped for this long until it is dropped, and only this process writes to it.
        unsafe { std::slice::from_raw_parts_mut(self.at, self.len) }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        self.buffer.destroy();
        // SAFETY: exactly what mmap gave us, and nobody uses it any more.
        unsafe { libc::munmap(self.at.cast(), self.len) };
    }
}

pub struct Screen {
    /// None: the processor puts the layers together.
    chip: Option<Shared>,
    pub w: i32,
    pub h: i32,
    pub mm: Option<(u32, u32)>,
    pub turn: Turn,
    /// A window has no modes to choose from.
    pub name: String,
    pub modes: Vec<Listed>,
    pub refused: Option<display::Mode>,
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    shm: wl_shm::WlShm,
    surface: wl_surface::WlSurface,
    _window: (xdg_surface::XdgSurface, xdg_toplevel::XdgToplevel),
    pictures: Vec<Picture>,
    composite: Surface,
    prof: Prof,
}

/// With PSHELL_PROF set: what the parts of a frame cost, by which layers it had. Told at the end.
#[derive(Default)]
struct Prof(std::collections::BTreeMap<String, Vec<[f64; 3]>>);

impl Prof {
    fn on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("PSHELL_PROF").is_some())
    }
    /// Something else than a frame.
    fn note(&mut self, name: &str, begin: Instant) {
        if Prof::on() {
            let ms = begin.elapsed().as_secs_f64() * 1000.0;
            self.0.entry(name.into()).or_default().push([0.0, 0.0, ms]);
        }
    }
    fn add(&mut self, scene: &[Put], parts: [Duration; 3]) {
        if !Prof::on() {
            return;
        }
        let one = |p: &Put| {
            let scaled = (p.from.w, p.from.h) != (p.to.w, p.to.h);
            format!("{:?}{}", p.id, if scaled { "*" } else { "" })
        };
        let name = scene.iter().map(one).collect::<Vec<_>>().join("+");
        let ms = parts.map(|d| d.as_secs_f64() * 1000.0);
        self.0.entry(name).or_default().push(ms);
    }
}

impl Drop for Prof {
    fn drop(&mut self) {
        for (name, all) in &self.0 {
            let of = |i: usize| {
                let mut v: Vec<f64> = all.iter().map(|a| a[i]).collect();
                v.sort_by(f64::total_cmp);
                format!("{:.2}/{:.2}", v[v.len() / 2], v[v.len() - 1])
            };
            eprintln!(
                "PROF {name}: {} frames, ms usual/worst: scene {} compose {} show {}",
                all.len(),
                of(0),
                of(1),
                of(2)
            );
        }
    }
}

fn whole(w: i32, h: i32) -> Turn {
    Turn {
        n: 0,
        on: Rect::new(0, 0, w, h),
    }
}

impl Screen {
    pub fn wait(_: Option<&mut super::plugs::Plugs>, _: &Value) -> Result<Screen, String> {
        let conn = Connection::connect_to_env().map_err(text)?;
        let mut queue = conn.new_event_queue::<State>();
        let qh = queue.handle();
        let mut state = State {
            size: (414, 800),
            ..State::default()
        };
        conn.display().get_registry(&qh, ());
        // What there is, and then what that says about itself.
        queue.roundtrip(&mut state).map_err(text)?;
        queue.roundtrip(&mut state).map_err(text)?;
        let missing = "window: the compositor lacks something";
        let shm = state.shm.clone().ok_or(missing)?;
        let surface = (state.compositor.as_ref().ok_or(missing)?).create_surface(&qh, ());
        let role = (state.wm.as_ref().ok_or(missing)?).get_xdg_surface(&surface, &qh, ());
        let top = role.get_toplevel(&qh, ());
        top.set_title("pShell".into());
        top.set_app_id("pshell".into());
        top.set_maximized();
        surface.commit();
        while !state.configured {
            queue.blocking_dispatch(&mut state).map_err(text)?;
        }
        let (w, h) = state.pixels();
        eprintln!("a window of {w}x{h}, scale {}", state.scale());
        let chip = (gpu::wanted() != Some(false)).then(|| Gpu::in_window(&conn, &surface, (w, h)));
        let chip = chip.and_then(|g| {
            g.inspect_err(|e| eprintln!("without the graphics chip: {e}"))
                .ok()
        });
        if let Some(g) = &chip {
            eprintln!("{} draws, and blurs: {}", g.name, g.blurs());
        }
        Ok(Screen {
            chip: chip.map(|g| std::rc::Rc::new(g.into())),
            w,
            h,
            mm: None,
            turn: whole(w, h),
            name: "window".into(),
            modes: vec![],
            refused: None,
            conn,
            queue,
            state,
            shm,
            surface,
            _window: (role, top),
            pictures: vec![],
            composite: Surface::default(),
            prof: Prof::default(),
        })
    }

    /// Pixels per dp: what the compositor uses for everything else.
    pub fn scale(&self) -> f32 {
        self.state.scale() as f32
    }
    pub fn closed(&self) -> bool {
        self.state.closed
    }
    /// Whether the window has another size now.
    pub fn resized(&self) -> bool {
        self.state.pixels() != (self.w, self.h)
    }
    pub fn look_again(&mut self, _: &Value) -> Result<bool, String> {
        if !self.resized() {
            return Ok(false);
        }
        (self.w, self.h) = self.state.pixels();
        self.turn = whole(self.w, self.h);
        self.pictures.clear();
        if let Some(g) = &self.chip {
            g.borrow_mut().resize(self.w, self.h);
        }
        Ok(true)
    }

    pub fn fd(&self) -> RawFd {
        self.conn.as_fd().as_raw_fd()
    }
    /// Reads what the compositor said, and gives the frames that were shown.
    pub fn flips(&mut self) -> Result<Vec<u32>, String> {
        self.queue.dispatch_pending(&mut self.state).map_err(text)?;
        if let Some(r) = self.queue.prepare_read() {
            match r.read() {
                Err(wayland_client::backend::WaylandError::Io(e))
                    if e.kind() == io::ErrorKind::WouldBlock => {}
                r => drop(r.map_err(text)?),
            }
        }
        self.queue.dispatch_pending(&mut self.state).map_err(text)?;
        self.flush().map_err(text)?;
        Ok(std::mem::take(&mut self.state.flips))
    }
    /// Whether something came that nobody will wake up for: the graphics driver reads the same connection.
    pub fn pending(&self) -> bool {
        !self.state.flips.is_empty() || !self.state.events.is_empty()
    }

    pub fn mode(&self) -> display::Mode {
        display::Mode {
            w: self.w,
            h: self.h,
            hz: 0,
        }
    }
    /// The graphics chip, for buffers of apps.
    pub fn for_apps(&self) -> Option<Shared> {
        self.chip.clone()
    }
    /// Whether the chip can show the buffers of the app in front without a copy.
    pub fn draws_apps(&self) -> bool {
        self.chip.is_some()
    }
    /// What the app in front shows from now on instead of what is on its layer.
    pub fn live(&mut self, what: Option<Live>) {
        if let Some(g) = &self.chip {
            g.borrow_mut().live = what;
        }
    }
    /// Whether the chip can blur, too.
    pub fn blurs(&self) -> bool {
        self.chip.as_ref().is_some_and(|g| g.borrow().blurs())
    }
    /// Reads what it blurred, while nothing moves: a tap may need it.
    pub fn fetch_behind(&mut self, l: &mut Launcher) {
        const REST: Duration = Duration::from_millis(300);
        let rests = |s: &Snap| s.drawn.is_some_and(|d| d.elapsed() > REST);
        if let Some(g) = &self.chip
            && l.snap.as_ref().is_some_and(rests)
        {
            let begin = Instant::now();
            g.borrow_mut().fetch_behind(l);
            self.prof.note("fetch behind", begin);
        }
    }

    pub fn take_events(&mut self, out: &mut Vec<Event>) {
        out.append(&mut self.state.events);
    }
    fn flush(&self) -> io::Result<()> {
        match self.conn.flush() {
            Err(wayland_client::backend::WaylandError::Io(e))
                if e.kind() == io::ErrorKind::WouldBlock =>
            {
                Ok(())
            }
            r => r.map_err(io::Error::other),
        }
    }

    pub fn turned(&self, _: u8, _: &crate::config::Settings) -> Turn {
        whole(self.w, self.h)
    }
    /// The compositor turns the window, not the shell.
    pub fn spin(&mut self, _: &Spin) -> io::Result<()> {
        Err(io::Error::from_raw_os_error(libc::EBUSY))
    }
    /// Sends the layers that aren't shown as well, while there is time. What stays unsent counts as something new to
    /// show, and would keep the shell drawing for ever.
    pub fn prepare(&mut self, l: &mut Launcher) -> Result<(), String> {
        let Some(g) = &self.chip else { return Ok(()) };
        // Of that one the chip has more than the processor.
        let behind = l.snap.is_some();
        for i in 0..l.layers.len() {
            if !(behind && i == Id::Behind as usize) {
                g.borrow_mut().upload(l, i);
            }
        }
        Ok(())
    }
    pub fn warms(&self) -> bool {
        false
    }
    pub fn warm(&self, _: f32) -> io::Result<()> {
        Ok(())
    }
    pub fn pointer(&mut self, _: f32, _: f32, _: bool) {}
    pub fn no_pointer(&mut self) {}
    pub fn point(
        &mut self,
        _: i32,
        _: i32,
        _: u64,
        _: impl FnOnce() -> (Surface, (i32, i32)),
    ) -> bool {
        true // the compositor has its own
    }

    /// Off is only a black window: the backlight belongs to the desktop around it.
    pub fn light(&mut self, on: bool) {
        if on {
            return;
        }
        let r = if self.chip.is_some() {
            self.on_chip(|g| g.black())
        } else {
            self.put(|b, _| b.fill(0))
        };
        if let Err(e) = r {
            eprintln!("window: {e}");
        }
    }

    /// A frame that the graphics chip draws.
    fn on_chip(&mut self, draw: impl FnOnce(&mut Gpu) -> Result<(), String>) -> io::Result<()> {
        let Some(g) = &self.chip else { return Ok(()) };
        self.surface.set_buffer_scale(self.state.scale());
        self.surface.frame(&self.queue.handle(), ());
        draw(&mut g.borrow_mut()).map_err(io::Error::other)?;
        // The driver may have read what was for us.
        (self.queue.dispatch_pending(&mut self.state)).map_err(io::Error::other)?;
        self.flush()
    }

    pub fn show(&mut self, l: &mut Launcher) -> io::Result<()> {
        l.moves.planes = false;
        if self.chip.is_some() {
            let begin = Instant::now();
            let scene = l.scene();
            let (drawn, turn) = (Instant::now(), self.turn);
            let r = self.on_chip(|g| {
                g.settle();
                g.draw(l, &scene, &turn);
                g.show()
            });
            let Err(e) = r else {
                let none = Duration::ZERO;
                self.prof
                    .add(&scene, [drawn - begin, none, drawn.elapsed()]);
                return Ok(());
            };
            eprintln!("the graphics chip failed, so the processor draws: {e}");
            (self.chip, l.chip) = (None, false);
            if l.snap.is_some() {
                l.snap_here();
            }
        }
        let all = Rect::new(0, 0, self.w, self.h);
        let begin = Instant::now();
        let scene = l.scene();
        let drawn = Instant::now();
        let app =
            matches!(scene.as_slice(), [p] if p.id == Id::App && p.from == all && p.to == all);
        if !app {
            if (self.composite.w, self.composite.h) != (self.w, self.h) {
                self.composite = Surface::new(self.w, self.h);
            }
            l.compose_scene(&mut self.composite, &scene);
        }
        let put = Instant::now();
        let layer = &l.layers[Id::App as usize].s;
        self.put(|to, composite| {
            let from = if app { layer } else { composite };
            to.copy_from_slice(bytemuck::cast_slice(&from.px));
        })?;
        self.prof
            .add(&scene, [drawn - begin, put - drawn, put.elapsed()]);
        for layer in &mut l.layers {
            layer.damage.clear();
        }
        Ok(())
    }

    /// Gives the compositor a picture that `draw` makes.
    fn put(&mut self, draw: impl FnOnce(&mut [u8], &Surface)) -> io::Result<()> {
        use std::sync::atomic::Ordering::Relaxed;
        let qh = self.queue.handle();
        let free = self.pictures.iter().position(|p| !p.busy.load(Relaxed));
        let i = match free {
            Some(i) => i,
            None if self.pictures.len() < BUFFERS => {
                let p = Picture::new(&self.shm, &qh, self.w, self.h)?;
                self.pictures.push(p);
                self.pictures.len() - 1
            }
            None => return Err(io::Error::from_raw_os_error(libc::EBUSY)),
        };
        let p = &mut self.pictures[i];
        draw(p.bytes(), &self.composite);
        p.busy.store(true, Relaxed);
        self.surface.set_buffer_scale(self.state.scale());
        self.surface.attach(Some(&p.buffer), 0, 0);
        self.surface.damage_buffer(0, 0, self.w, self.h);
        self.surface.frame(&qh, ());
        self.surface.commit();
        self.flush()
    }
}

/// No input devices: everything comes through the window.
pub struct Inputs;
impl Inputs {
    pub fn new() -> Inputs {
        Inputs
    }
    /// Never, so that the touch keyboard shows.
    pub fn keyboard(&self) -> bool {
        false
    }
    pub fn home_button(&self) -> bool {
        false
    }
    pub fn fds(&self) -> impl Iterator<Item = RawFd> {
        std::iter::empty()
    }
    pub fn read(&mut self, _: &[libc::pollfd], _: i32, _: i32, _: &mut Vec<Event>) {}
}

// --- what the compositor says ---------------------------------------------

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(
        s: &mut State,
        r: &wl_registry::WlRegistry,
        e: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<State>,
    ) {
        let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = e
        else {
            return;
        };
        match interface.as_str() {
            "wl_compositor" => s.compositor = Some(r.bind(name, version.min(4), qh, ())),
            "wl_shm" => s.shm = Some(r.bind(name, 1, qh, ())),
            "xdg_wm_base" => s.wm = Some(r.bind(name, 1, qh, ())),
            "wl_seat" => drop(r.bind::<wl_seat::WlSeat, _, _>(name, version.min(5), qh, ())),
            "wl_output" => s.outputs.push((r.bind(name, version.min(2), qh, ()), 1)),
            _ => {}
        }
    }
}

impl Dispatch<wl_output::WlOutput, ()> for State {
    fn event(
        s: &mut State,
        o: &wl_output::WlOutput,
        e: wl_output::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wl_output::Event::Scale { factor } = e
            && let Some(o) = s.outputs.iter_mut().find(|x| x.0 == *o)
        {
            o.1 = factor;
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(
        _: &mut State,
        wm: &xdg_wm_base::XdgWmBase,
        e: xdg_wm_base::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(
        s: &mut State,
        x: &xdg_surface::XdgSurface,
        e: xdg_surface::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let xdg_surface::Event::Configure { serial } = e {
            x.ack_configure(serial);
            s.configured = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(
        s: &mut State,
        _: &xdg_toplevel::XdgToplevel,
        e: xdg_toplevel::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match e {
            // The launcher needs some room to draw in.
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                s.size = (width.max(240), height.max(240));
            }
            xdg_toplevel::Event::Close => s.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_callback::WlCallback, ()> for State {
    fn event(
        s: &mut State,
        _: &wl_callback::WlCallback,
        e: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wl_callback::Event::Done { .. } = e {
            s.count = s.count.wrapping_add(1);
            s.flips.push(s.count);
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, std::sync::Arc<std::sync::atomic::AtomicBool>> for State {
    fn event(
        _: &mut State,
        _: &wl_buffer::WlBuffer,
        e: wl_buffer::Event,
        busy: &std::sync::Arc<std::sync::atomic::AtomicBool>,
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wl_buffer::Event::Release = e {
            busy.store(false, std::sync::atomic::Ordering::Relaxed);
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        _: &mut State,
        seat: &wl_seat::WlSeat,
        e: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<State>,
    ) {
        // Told again whenever a device comes or goes: each kind is asked for once.
        use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
        static HAVE: AtomicU32 = AtomicU32::new(0);
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = e
        {
            let new = c.bits() & !HAVE.fetch_or(c.bits(), Relaxed);
            let new = wl_seat::Capability::from_bits_truncate(new);
            if new.contains(wl_seat::Capability::Touch) {
                seat.get_touch(qh, ());
            }
            if new.contains(wl_seat::Capability::Pointer) {
                seat.get_pointer(qh, ());
            }
            if new.contains(wl_seat::Capability::Keyboard) {
                seat.get_keyboard(qh, ());
            }
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for State {
    fn event(
        s: &mut State,
        _: &wl_touch::WlTouch,
        e: wl_touch::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        match e {
            wl_touch::Event::Down { id, x, y, .. } => s.finger(Touch::Down, id, Some((x, y))),
            wl_touch::Event::Motion { id, x, y, .. } => s.finger(Touch::Move, id, Some((x, y))),
            wl_touch::Event::Up { id, .. } => s.finger(Touch::Up, id, None),
            wl_touch::Event::Cancel => s.let_go(),
            _ => {}
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        s: &mut State,
        _: &wl_pointer::WlPointer,
        e: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        let at = |s: &State| Some((s.mouse.0 as f64, s.mouse.1 as f64));
        match e {
            wl_pointer::Event::Enter {
                surface_x: x,
                surface_y: y,
                ..
            }
            | wl_pointer::Event::Motion {
                surface_x: x,
                surface_y: y,
                ..
            } => {
                s.mouse = (x as f32, y as f32);
                s.finger(Touch::Move, MOUSE, at(s));
            }
            wl_pointer::Event::Button {
                button: LEFT,
                state: WEnum::Value(b),
                ..
            } => {
                let down = b == wl_pointer::ButtonState::Pressed;
                let what = if down { Touch::Down } else { Touch::Up };
                s.finger(what, MOUSE, at(s));
            }
            wl_pointer::Event::Axis {
                axis: WEnum::Value(a),
                value,
                ..
            } => {
                let v = value as f32 / 15.0;
                s.events.push(match a {
                    wl_pointer::Axis::VerticalScroll => Event::Wheel(v, 0.0),
                    _ => Event::Wheel(0.0, v),
                });
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        s: &mut State,
        _: &wl_keyboard::WlKeyboard,
        e: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<State>,
    ) {
        if let wl_keyboard::Event::Key {
            key,
            state: WEnum::Value(k),
            ..
        } = e
            && (1..=255).contains(&key)
        {
            let down = k == wl_keyboard::KeyState::Pressed;
            s.events.push(Event::Key(key as u16, down as i32));
        }
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);
