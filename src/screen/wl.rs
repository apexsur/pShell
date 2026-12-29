// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Wayland server: where apps draw. One app fills the screen at a time, with its dialogs and menus on top.
//!
//! Apps draw into shared memory. What changed is copied into the launcher's `App` layer, and nothing else is.

use crate::apps::App;
use crate::draw::fit::{Scale, over};
use crate::draw::surface::{Rect, Surface};
use crate::launcher::typing::Sort;
use crate::launcher::{ASKED, Key, Touch, key_for};
use crate::services::boards;
use crate::services::portal;
use std::collections::HashMap;
use std::os::fd::{AsFd, AsRawFd, OwnedFd, RawFd};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use wayland_protocols::wp::text_input::zv3::server::{
    zwp_text_input_manager_v3::{self, ZwpTextInputManagerV3},
    zwp_text_input_v3::{self, ZwpTextInputV3},
};
use wayland_protocols::xdg::decoration::zv1::server::{
    zxdg_decoration_manager_v1::{self, ZxdgDecorationManagerV1},
    zxdg_toplevel_decoration_v1::{self, ZxdgToplevelDecorationV1},
};
use wayland_protocols::xdg::shell::server::{
    xdg_popup::{self, XdgPopup},
    xdg_positioner::{self, Anchor, Gravity, XdgPositioner},
    xdg_surface::{self, XdgSurface},
    xdg_toplevel::{self, XdgToplevel},
    xdg_wm_base::{self, XdgWmBase},
};
use wayland_server::backend::{ClientData, ClientId, ObjectId};
use wayland_server::protocol::{
    wl_buffer::WlBuffer,
    wl_callback::WlCallback,
    wl_compositor::{self, WlCompositor},
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{self, WlDataDeviceManager},
    wl_data_offer::{self, WlDataOffer},
    wl_data_source::{self, WlDataSource},
    wl_keyboard::{self, WlKeyboard},
    wl_output::{self, WlOutput},
    wl_pointer::{self, WlPointer},
    wl_region::{self, WlRegion},
    wl_seat::{self, WlSeat},
    wl_shm::{self, WlShm},
    wl_shm_pool::{self, WlShmPool},
    wl_subcompositor::{self, WlSubcompositor},
    wl_subsurface::{self, WlSubsurface},
    wl_surface::{self, WlSurface},
    wl_touch::{self, WlTouch},
};
use wayland_server::{
    Client, DataInit, Dispatch, Display, DisplayHandle, GlobalDispatch, ListeningSocket, New,
    Resource, WEnum,
};

/// The second version of the text field protocol. Qt's apps say nothing useful in the third one when a field
/// goes away, and here they ask for the keyboard and send it away themselves.
#[allow(
    dead_code,
    non_camel_case_types,
    unused,
    non_upper_case_globals,
    missing_docs,
    clippy::all
)]
mod text2 {
    use wayland_server;
    use wayland_server::protocol::*;
    pub mod __interfaces {
        use wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("data/protocols/text-input-unstable-v2.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_server_code!("data/protocols/text-input-unstable-v2.xml");
}
macro_rules! bind {
    ($($i:ty),*) => { $(impl GlobalDispatch<$i, ()> for State {
        fn bind(_: &mut State, _: &DisplayHandle, _: &Client, new: New<$i>, _: &(), init: &mut DataInit<'_, State>) {
            init.init(new, ());
        }
    })* };
}
mod chip;
mod extras;
mod scale;
mod windows;
use super::pool::Pool;
use crate::draw::cursor::Shape;
pub use extras::Look;
use scale::View;
use text2::{
    zwp_text_input_manager_v2::{self, ZwpTextInputManagerV2},
    zwp_text_input_v2::{self, ZwpTextInputV2},
};
use wayland_protocols::wp::fractional_scale::v1::server::wp_fractional_scale_v1::WpFractionalScaleV1;
use windows::Spot;

pub struct Picture {
    source: Source,
    w: i32,
    h: i32,
    alpha: bool,
}
/// Where an app has put its picture.
enum Source {
    Memory {
        pool: Arc<Pool>,
        offset: usize,
        stride: usize,
    },
    Chip(Arc<super::gpu::Foreign>),
}

impl Picture {
    /// Its rows, where they are in memory. The chip's pictures have none here.
    fn with(&self, f: impl FnOnce(&[u8], usize, usize)) {
        if let Source::Memory {
            pool,
            offset,
            stride,
        } = &self.source
        {
            pool.with(|data| f(data, *offset, *stride));
        }
    }
    /// All of it as it is, with what is see-through in it.
    fn copy(&self) -> Surface {
        let mut s = Surface::new(self.w, self.h);
        self.with(|data, offset, stride| {
            for y in 0..self.h as usize {
                let from = offset + y * stride;
                let Some(src) = data.get(from..from + self.w as usize * 4) else {
                    return;
                };
                let at = y * s.w as usize;
                for (o, c) in s.px[at..].iter_mut().zip(src.as_chunks::<4>().0) {
                    let c = u32::from_le_bytes(*c);
                    *o = if self.alpha { c } else { c | 0xff00_0000 };
                }
            }
        });
        s
    }
    /// Copies `area` of the screen out of this picture, whose top left corner is at `x`, `y` there.
    fn blit(&self, on: &mut Surface, area: Rect, x: i32, y: i32) {
        let r = area
            .clip(&Rect::new(x, y, self.w, self.h))
            .clip(&on.bounds());
        if r.empty() {
            return;
        }
        self.with(|data, offset, stride| {
            for row in r.y..r.y + r.h {
                let from = offset + (row - y) as usize * stride + (r.x - x) as usize * 4;
                let Some(src) = data.get(from..from + r.w as usize * 4) else {
                    return;
                };
                let at = (row * on.w + r.x) as usize;
                let out = &mut on.px[at..at + r.w as usize];
                for (o, s) in out.iter_mut().zip(src.as_chunks::<4>().0) {
                    let c = u32::from_le_bytes(*s);
                    *o = over(if self.alpha { c } else { c | 0xff00_0000 }, *o);
                }
            }
        });
    }
}

// --- what apps have made ------------------------------------------------

#[derive(Default)]
struct Pending {
    buffer: Option<Option<WlBuffer>>,
    /// Each with whether it is in the picture's own pixels.
    damage: Vec<(Rect, bool)>,
    frames: Vec<WlCallback>,
    scale: Option<i32>,
    from: Option<Option<[f64; 4]>>,
    size: Option<Option<(i32, i32)>>,
    geometry: Option<Rect>,
    takes: Option<Option<Region>>,
}

/// What an app put together from rectangles: each was added, or taken away again.
#[derive(Clone, Default)]
struct Region(Vec<(Rect, bool)>);
impl Region {
    fn has(&self, x: f32, y: f32) -> bool {
        let last = self.0.iter().rev().find(|(r, _)| r.has(x, y));
        last.is_some_and(|(_, added)| *added)
    }
}

#[derive(Clone, PartialEq)]
enum Role {
    None,
    Window {
        xdg: XdgSurface,
        top: XdgToplevel,
        parent: Option<ObjectId>,
        title: String,
        configured: bool,
    },
    Popup {
        xdg: XdgSurface,
        popup: XdgPopup,
        parent: Option<ObjectId>,
        at: Rect,
        configured: bool,
    },
    Part {
        parent: ObjectId,
        at: (i32, i32),
    },
}

struct Surf {
    res: WlSurface,
    role: Role,
    pending: Pending,
    buffer: Option<WlBuffer>,
    frames: Vec<WlCallback>,
    scale: i32,
    view: View,
    /// It was told on which screen it is.
    told: bool,
    /// The part that counts as the window. The rest is shadow.
    geometry: Option<Rect>,
    /// Where it takes fingers and the mouse, if not everywhere. Firefox draws on a part that takes none, so that they
    /// go to its window below.
    takes: Option<Region>,
    parts: Vec<ObjectId>,
    task: u32,
    /// A window of the portal, such as the one for choosing a file. It gets its task when it first draws.
    asks: bool,
    /// Desktop mode: where a window is.
    spot: Spot,
}

impl Surf {
    fn window(&self) -> Rect {
        let (w, h) = self.size();
        self.geometry
            .map(|g| g.clip(&Rect::new(0, 0, w, h)))
            .filter(|g| !g.empty())
            .unwrap_or(Rect::new(0, 0, w, h))
    }
    fn is_window(&self) -> bool {
        matches!(self.role, Role::Window { .. })
    }
}

/// The variable that tells which app a program belongs to.
const MARK: &str = "PSHELL_APP";

/// One running app, with all its windows.
struct Task {
    id: u32,
    app: String,
    pid: i32,
    child: Option<Child>,
    ours: bool,  // we started it
    shown: bool, // has drawn something
    asked: bool, // the portal has, for it
}

#[derive(Debug)]
pub enum News {
    /// This app has something to show.
    Ready(String),
    /// Its last window closed, or it ended.
    Gone(String),
    /// A text field wants the keyboard, or no longer.
    Keys(bool),
    /// What kind of field that is.
    Sort(Sort),
    /// The pointer took hold of a window's own title bar, or of these edges: 1 left, 2 right, 4 top, 8 bottom.
    Carry(u32),
    Stretch(u32, u8),
}

#[derive(Default, Clone)]
struct Positioner {
    size: (i32, i32),
    anchor: Rect,
    edge: u32,
    gravity: u32,
    offset: (i32, i32),
    /// What may be done when it doesn't fit.
    adjust: u32,
}

#[derive(Clone, PartialEq)]
enum Field {
    V2(ZwpTextInputV2),
    V3(ZwpTextInputV3),
}

impl Field {
    fn id(&self) -> ObjectId {
        match self {
            Field::V2(t) => t.id(),
            Field::V3(t) => t.id(),
        }
    }
    fn enter(&self, serial: u32, s: &WlSurface) {
        match self {
            Field::V2(t) => t.enter(serial, s),
            Field::V3(t) => t.enter(s),
        }
    }
    fn leave(&self, serial: u32, s: &WlSurface) {
        match self {
            Field::V2(t) => t.leave(serial, s),
            Field::V3(t) => t.leave(s),
        }
    }
}

struct TextInput {
    res: Field,
    enabled: bool,
    wanted: Option<bool>,
    commits: u32,
    sort: Sort,
}

pub struct State {
    dh: DisplayHandle,
    k: Scale,
    /// The shell's own scale, which on a desktop is the apps' too.
    wish: f32,
    /// The scale isn't in whole steps, and it is new, so that every window needs another size.
    exact: bool,
    scaled: bool,
    scalers: Vec<WpFractionalScaleV1>,
    size: (i32, i32),
    outputs: Vec<WlOutput>,
    /// Where apps are on the screen, in its pixels.
    area: Rect,
    surfs: HashMap<ObjectId, Surf>,
    order: Vec<ObjectId>, // windows and popups, bottom to top
    tasks: Vec<Task>,
    next: u32,
    front: Option<u32>,
    /// A window of the portal waits to be shown, and no app is in front to show it on.
    asks: bool,
    focus: Option<ObjectId>,
    damage: Vec<Rect>,
    news: Vec<News>,
    serial: u32,
    keyboards: Vec<WlKeyboard>,
    touches: Vec<WlTouch>,
    texts: Vec<TextInput>,
    devices: Vec<WlDataDevice>,
    clipboard: Option<Copied>,
    fingers: HashMap<i32, (ObjectId, (f32, f32))>,
    keymap: Option<(OwnedFd, u32)>,
    /// The layout beside the American one, and which of the two real keyboards write with: 0 is the American one.
    layout: Option<&'static str>,
    group: u32,
    /// Keys like Shift that are down on a real keyboard, and Caps Lock.
    mods: (u32, u32),
    /// Several windows at once, each with its own place, instead of one app on the whole screen.
    desktop: bool,
    /// The height of the strip the shell draws above each window, in pixels.
    bar: i32,
    pointers: Vec<WlPointer>,
    /// The surface the pointer is over, and where the pointer is.
    over: Option<ObjectId>,
    /// A button is down: whatever happens is for the surface where that was.
    grab: bool,
    /// The window of the desktop that the pointer or a finger is on, as the launcher says.
    aim: u32,
    /// The window that gets the keys on the desktop.
    active: Option<ObjectId>,
    /// Keys that are down for the app.
    held: Vec<u16>,
    /// How the app under the pointer wants it to look, and a number that changes with it.
    look: extras::Pointing,
    extras: extras::Extras,
    /// The graphics chip, once apps may draw with it.
    chip: Option<chip::Chip>,
}

struct Visitor;
impl ClientData for Visitor {
    fn initialized(&self, _: ClientId) {}
    fn disconnected(&self, _: ClientId, _: wayland_server::backend::DisconnectReason) {}
}

const KEY_BACK: u32 = 158;
const SHIFT: u32 = 42;
const CTRL: u32 = 29;
const ALT: u32 = 56;

/// The two versions of the protocol have the same numbers, but for the last few: there `terminal` differs, and what is
/// between a password and that is a date or a time in both.
fn sort(hint: u32, purpose: u32, terminal: u32) -> Sort {
    const HIDDEN: u32 = 0x40 | 0x80;
    match purpose {
        _ if hint & HIDDEN != 0 => Sort::Quiet,
        t if t == terminal => Sort::Terminal,
        2..=4 | 8..=12 => Sort::Quiet,
        _ => Sort::Plain,
    }
}

fn keymap(layout: Option<&str>) -> Option<(OwnedFd, u32)> {
    use std::io::Write;
    use std::os::fd::FromRawFd;
    // SAFETY: the name is a C string, and the result is checked before it is used.
    let fd = unsafe { libc::memfd_create(c"keymap".as_ptr(), libc::MFD_CLOEXEC) };
    if fd < 0 {
        return None;
    }
    // SAFETY: a new descriptor that nothing else owns.
    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
    let text = boards::keymap(layout.and_then(boards::find));
    f.write_all(text.as_bytes()).ok()?;
    f.write_all(&[0]).ok()?;
    Some((f.into(), text.len() as u32 + 1))
}

/// The key that makes this character on a US keyboard, and whether with shift.
fn now() -> u32 {
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the kernel fills in the one struct given.
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    (t.tv_sec as u64 * 1000 + t.tv_nsec as u64 / 1_000_000) as u32
}

fn parent_of(pid: i32) -> Option<i32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    s.rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

// --- the server ---------------------------------------------------------

pub struct Server {
    display: Display<State>,
    socket: ListeningSocket,
    pub name: String,
    pub s: State,
}

impl Server {
    pub fn new(w: i32, h: i32, scale: f32, area: Rect) -> Result<Server, String> {
        let display = Display::<State>::new().map_err(|e| format!("Wayland: {e}"))?;
        let socket =
            ListeningSocket::bind_auto("pshell", 0..32).map_err(|e| format!("Wayland: {e}"))?;
        let name = socket
            .socket_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let dh = display.handle();
        dh.create_global::<State, WlCompositor, ()>(5, ());
        dh.create_global::<State, WlSubcompositor, ()>(1, ());
        dh.create_global::<State, WlShm, ()>(1, ());
        dh.create_global::<State, WlOutput, ()>(4, ());
        dh.create_global::<State, WlSeat, ()>(7, ());
        dh.create_global::<State, WlDataDeviceManager, ()>(3, ());
        dh.create_global::<State, XdgWmBase, ()>(5, ());
        dh.create_global::<State, ZxdgDecorationManagerV1, ()>(1, ());
        dh.create_global::<State, ZwpTextInputManagerV3, ()>(1, ());
        dh.create_global::<State, ZwpTextInputManagerV2, ()>(1, ());
        extras::offer(&dh);
        scale::offer(&dh);
        let s = State {
            dh,
            k: Scale::whole(scale),
            wish: scale,
            exact: false,
            scaled: false,
            scalers: vec![],
            size: (w, h),
            outputs: vec![],
            area,
            surfs: HashMap::new(),
            order: vec![],
            tasks: vec![],
            next: 1,
            front: None,
            asks: false,
            focus: None,
            damage: vec![],
            news: vec![],
            serial: 1,
            keyboards: vec![],
            touches: vec![],
            texts: vec![],
            devices: vec![],
            clipboard: None,
            fingers: HashMap::new(),
            keymap: keymap(None),
            layout: None,
            group: 0,
            mods: (0, 0),
            desktop: false,
            bar: 0,
            pointers: vec![],
            over: None,
            grab: false,
            aim: 0,
            active: None,
            held: vec![],
            look: Default::default(),
            extras: Default::default(),
            chip: None,
        };
        Ok(Server {
            display,
            socket,
            name,
            s,
        })
    }

    pub fn fds(&mut self) -> [RawFd; 2] {
        [
            self.socket.as_raw_fd(),
            self.display.backend().poll_fd().as_raw_fd(),
        ]
    }

    pub fn read(&mut self) {
        while let Ok(Some(stream)) = self.socket.accept() {
            if let Err(e) = self
                .display
                .handle()
                .insert_client(stream, Arc::new(Visitor))
            {
                eprintln!("an app could not connect: {e}");
            }
        }
        if let Err(e) = self.display.dispatch_clients(&mut self.s) {
            eprintln!("Wayland: {e}");
        }
    }
    pub fn flush(&mut self) {
        if let Err(e) = self.display.flush_clients() {
            eprintln!("Wayland: {e}");
        }
    }

    /// Brings an app to the front, and starts it if it doesn't run yet.
    pub fn open(&mut self, a: &App) -> std::io::Result<()> {
        if let Some(t) = self.s.tasks.iter().find(|t| t.app == a.id) {
            let (id, shown) = (t.id, t.shown);
            if self.s.desktop {
                if let Some(o) = self.s.windows_of(Some(id)).last().cloned() {
                    let n = self.s.surfs.get(&o).map_or(0, |x| x.spot.id);
                    self.s.raise(n);
                }
                return Ok(());
            }
            self.s.set_front(Some(id));
            if shown {
                self.s.news.push(News::Ready(a.id.clone()));
            }
            return Ok(());
        }
        if a.argv.is_empty() {
            return Err(std::io::Error::other("it is gone"));
        }
        self.s.make_room();
        let mut c = Command::new(&a.argv[0]);
        c.args(&a.argv[1..]).stdin(Stdio::null());
        for (k, v) in [
            ("WAYLAND_DISPLAY", self.name.as_str()),
            ("QT_QPA_PLATFORM", "wayland"),
            ("GDK_BACKEND", "wayland"),
            ("MOZ_ENABLE_WAYLAND", "1"),
            ("ELECTRON_OZONE_PLATFORM_HINT", "wayland"),
            ("XDG_SESSION_TYPE", "wayland"),
            ("XDG_CURRENT_DESKTOP", "pShell"),
            ("QT_WAYLAND_TEXT_INPUT_PROTOCOL", "zwp_text_input_v2"),
            ("QT_WAYLAND_DISABLE_WINDOWDECORATION", "1"),
        ] {
            c.env(k, v);
        }
        c.env(MARK, &a.id);
        c.envs(a.env.iter().map(|(k, v)| (*k, v.as_str())));
        for k in ["DISPLAY", "QT_IM_MODULE", "QT_IM_MODULES", "GTK_IM_MODULE"] {
            c.env_remove(k);
        }
        if let Ok(h) = std::env::var("HOME") {
            c.current_dir(h);
        }
        {
            use std::os::unix::process::CommandExt;
            c.process_group(0);
        }
        let child = c.spawn()?;
        let id = self.s.next;
        self.s.next += 1;
        self.s.tasks.push(Task {
            id,
            app: a.id.clone(),
            pid: child.id() as i32,
            child: Some(child),
            ours: true,
            shown: false,
            asked: false,
        });
        if !self.s.desktop {
            self.s.set_front(Some(id));
        }
        Ok(())
    }
}

/// Whether another app may not fit: less than an eighth of the memory is left, or 220 MB where there is much.
fn is_short(meminfo: &str) -> bool {
    let kb = |name: &str| {
        let l = meminfo.lines().find_map(|l| l.strip_prefix(name))?;
        l.split_whitespace().next()?.parse::<u64>().ok()
    };
    kb("MemAvailable:")
        .zip(kb("MemTotal:"))
        .is_some_and(|(free, all)| free < (all / 8).min(220_000))
}

#[cfg(test)]
#[test]
fn apps_stay_while_there_is_memory() {
    let m = |all: u32, free: u32| {
        format!("MemTotal: {all} kB\nMemFree: 9 kB\nMemAvailable: {free} kB\n")
    };
    // A phone with 1 GB, then a computer with 8.
    assert!(!is_short(&m(1_003_332, 200_000)) && is_short(&m(1_003_332, 110_000)));
    assert!(!is_short(&m(8_000_000, 230_000)) && is_short(&m(8_000_000, 210_000)));
    assert!(!is_short(""));
}

impl State {
    pub fn news(&mut self) -> Vec<News> {
        // Apps that ended without ever showing a window, or after their last one.
        let mut gone = vec![];
        for t in &mut self.tasks {
            if let Some(c) = &mut t.child
                && let Ok(Some(_)) = c.try_wait()
            {
                t.child = None;
            }
            // Some, such as Firefox on its first start, go on in a new process.
            // SAFETY: signal 0 only asks whether the group has anybody in it.
            if t.child.is_none() && !t.shown && t.ours && unsafe { libc::kill(-t.pid, 0) } != 0 {
                gone.push(t.id);
            }
        }
        for id in gone {
            self.task_gone(id);
        }
        std::mem::take(&mut self.news)
    }

    fn task_gone(&mut self, id: u32) {
        if let Some(i) = self.tasks.iter().position(|t| t.id == id) {
            let mut t = self.tasks.remove(i);
            self.asks &= t.app != ASKED;
            if self.front == Some(id) && !self.desktop {
                self.set_front(None);
            }
            self.news.push(News::Gone(t.app.clone()));
            if let Some(mut c) = t.child.take() {
                // It has no window any more but may still be busy ending.
                std::thread::spawn(move || c.wait());
            }
        }
    }

    /// Before another app starts: when memory is short, the one that was away longest is asked to close.
    fn make_room(&mut self) {
        let short = std::fs::read_to_string("/proc/meminfo").is_ok_and(|m| is_short(&m));
        if !short {
            return;
        }
        if let Some(id) = self
            .tasks
            .iter()
            .find(|t| Some(t.id) != self.front)
            .map(|t| t.id)
        {
            self.close(id);
        }
    }
    pub fn close_app(&mut self, app: &str) {
        if let Some(id) = self.tasks.iter().find(|t| t.app == app).map(|t| t.id) {
            self.close(id);
        }
    }
    fn close(&mut self, task: u32) {
        for s in self.surfs.values().filter(|s| s.task == task) {
            if let Role::Window { top, .. } = &s.role {
                top.close();
            }
        }
    }

    pub fn front_app(&self) -> Option<&str> {
        self.tasks
            .iter()
            .find(|t| Some(t.id) == self.front)
            .map(|t| t.app.as_str())
    }

    /// A window of the portal wants to come to the front, where no app is. `open` with `ASKED` does that.
    pub fn asks(&self) -> bool {
        self.asks && !self.desktop
    }

    pub fn go_home(&mut self) {
        if !self.desktop {
            self.set_front(None);
        }
    }

    fn set_front(&mut self, task: Option<u32>) {
        self.fingers_away();
        self.front = task;
        self.asks &= self.front_app() != Some(ASKED);
        // The list is in the order of use.
        if let Some(i) = task.and_then(|t| self.tasks.iter().position(|x| x.id == t)) {
            let t = self.tasks.remove(i);
            self.tasks.push(t);
        }
        self.over = None;
        self.damage = vec![self.area];
        self.refocus();
    }

    /// Where apps may draw has changed: the keyboard came or went.
    pub fn set_area(&mut self, a: Rect) {
        let scaled = std::mem::take(&mut self.scaled);
        if a == self.area && !scaled {
            return;
        }
        self.area = a;
        self.damage = vec![a];
        let ids: Vec<ObjectId> = self
            .surfs
            .iter()
            .filter(|s| s.1.is_window())
            .filter(|s| self.desktop || scaled || Some(s.1.task) == self.front)
            .map(|s| s.0.clone())
            .collect();
        for id in ids {
            self.configure(&id);
        }
    }

    // --- desktop mode ----

    /// The device was turned, or has another monitor.
    pub fn set_size(&mut self, w: i32, h: i32) {
        self.size = (w, h);
        self.outputs.retain(|o| o.is_alive());
        for o in &self.outputs {
            self.describe(o);
        }
    }
    fn describe(&self, o: &WlOutput) {
        let (w, h) = self.size;
        // About 150 dots an inch per step of scale, which is what one dp is.
        let mm = |v: i32| (v as f64 * 25.4 / (160.0 * self.k.get())) as i32;
        o.geometry(
            0,
            0,
            mm(w),
            mm(h),
            wl_output::Subpixel::Unknown,
            "pShell".into(),
            "screen".into(),
            wl_output::Transform::Normal,
        );
        o.mode(
            wl_output::Mode::Current | wl_output::Mode::Preferred,
            w,
            h,
            60_000,
        );
        if o.version() >= 2 {
            o.scale(self.k.over());
        }
        if o.version() >= 4 {
            o.name("screen".into());
        }
        if o.version() >= 2 {
            o.done();
        }
    }

    fn serial(&mut self) -> u32 {
        self.serial = self.serial.wrapping_add(1);
        self.serial
    }

    /// The window that gets keys: the topmost one of the app in front.
    fn refocus(&mut self) {
        let desktop = self.desktop;
        let gets = |id: &&ObjectId| {
            self.surfs.get(id).is_some_and(|s| {
                let here = if desktop {
                    self.active.as_ref() == Some(id)
                } else {
                    Some(s.task) == self.front
                };
                s.is_window() && here && s.buffer.is_some()
            })
        };
        let top = self.order.iter().rev().find(gets).cloned();
        if top == self.focus {
            return;
        }
        let serial = self.serial();
        self.held.clear();
        let mods = self.mods;
        if let Some(s) = self.focus.take().and_then(|o| self.surfs.get(&o)) {
            for k in self
                .keyboards
                .iter()
                .filter(|k| k.id().same_client_as(&s.res.id()))
            {
                k.leave(serial, &s.res);
            }
            for t in self
                .texts
                .iter_mut()
                .filter(|t| t.res.id().same_client_as(&s.res.id()))
            {
                t.enabled = false;
                t.res.leave(serial, &s.res);
            }
        }
        self.focus = top;
        self.news.push(News::Keys(false));
        if let Some(s) = self.focus.as_ref().and_then(|o| self.surfs.get(o)) {
            for k in self
                .keyboards
                .iter()
                .filter(|k| k.id().same_client_as(&s.res.id()))
            {
                k.enter(serial, &s.res, vec![]);
                k.modifiers(serial, mods.0, 0, mods.1, self.group);
            }
            for t in self
                .texts
                .iter()
                .filter(|t| t.res.id().same_client_as(&s.res.id()))
            {
                t.res.enter(serial, &s.res);
            }
        }
        self.offer_clipboard();
    }

    /// Something the shell itself copied.
    pub fn copy(&mut self, kind: &'static str, data: Arc<[u8]>) {
        if let Some(Copied::App(old)) = self.clipboard.replace(Copied::Own(kind, data)) {
            old.cancelled();
        }
        self.offer_clipboard();
    }

    fn offer_clipboard(&self) {
        let Some(f) = self.focus.as_ref().and_then(|o| self.surfs.get(o)) else {
            return;
        };
        for d in self
            .devices
            .iter()
            .filter(|d| d.id().same_client_as(&f.res.id()))
        {
            let Some(src) = self.clipboard.as_ref().filter(|s| s.there()) else {
                d.selection(None);
                continue;
            };
            let Some(c) = d.client() else { continue };
            if let Ok(o) =
                c.create_resource::<WlDataOffer, Copied, State>(&self.dh, d.version(), src.clone())
            {
                d.data_offer(&o);
                src.kinds().into_iter().for_each(|m| o.offer(m));
                d.selection(Some(&o));
            }
        }
        self.offer_marked();
    }

    // --- where things are ----

    /// The screen position of a surface's own corner, in pixels.
    fn place(&self, id: &ObjectId, deep: u8) -> (i32, i32) {
        let Some(s) = self.surfs.get(id).filter(|_| deep < 16) else {
            return (self.area.x, self.area.y);
        };
        let a = if self.desktop {
            self.box_on(id)
        } else {
            self.area
        };
        let (k, g) = (self.k, s.window());
        match &s.role {
            Role::Window {
                parent: Some(_), ..
            } if !self.desktop => {
                // A dialog, in the middle.
                (
                    a.x + ((a.w - k.pixels(g.w)) / 2).max(0) - k.pixels(g.x),
                    a.y + ((a.h - k.pixels(g.h)) / 2).max(0) - k.pixels(g.y),
                )
            }
            Role::Popup {
                parent: Some(p),
                at,
                ..
            } => {
                let (x, y) = self.place(p, deep + 1);
                let pg = self.surfs.get(p).map(|p| p.window()).unwrap_or_default();
                (
                    x + k.pixels(pg.x + at.x - g.x),
                    y + k.pixels(pg.y + at.y - g.y),
                )
            }
            Role::Part { parent, at } => {
                let (x, y) = self.place(parent, deep + 1);
                (x + k.pixels(at.0), y + k.pixels(at.1))
            }
            _ => (a.x - k.pixels(g.x), a.y - k.pixels(g.y)),
        }
    }

    /// Everything the app in front shows, bottom to top.
    fn stack(&self) -> Vec<ObjectId> {
        if self.desktop {
            return self.pile();
        }
        let mut out = vec![];
        for id in &self.order {
            if self
                .surfs
                .get(id)
                .is_some_and(|s| Some(s.task) == self.front)
            {
                self.with_parts(id, &mut out, 0);
            }
        }
        out
    }
    /// A surface, and what is on it.
    fn with_parts(&self, id: &ObjectId, out: &mut Vec<ObjectId>, deep: u8) {
        out.push(id.clone());
        if let Some(x) = self.surfs.get(id).filter(|_| deep < 16) {
            for p in &x.parts {
                self.with_parts(p, out, deep + 1);
            }
        }
    }

    /// The frame around it was drawn again, and with it the app's place.
    pub fn all_again(&mut self) {
        self.damage = vec![self.area];
    }

    pub fn dirty(&self) -> bool {
        !self.damage.is_empty()
            && self
                .tasks
                .iter()
                .any(|t| Some(t.id) == self.front && (t.shown || t.asked))
    }

    /// Draws what changed, and says where that was.
    pub fn draw(&mut self, on: &mut Surface, back: u32) -> Vec<Rect> {
        let mut damage: Vec<Rect> = vec![];
        for d in std::mem::take(&mut self.damage) {
            let d = d.clip(&self.area);
            if !d.empty() && !damage.iter().any(|o| o.clip(&d) == d) {
                damage.retain(|o| o.clip(&d) != *o);
                damage.push(d);
            }
        }
        if damage.len() > 12 {
            let (x, y) = (
                damage.iter().map(|d| d.x).min().unwrap_or(0),
                damage.iter().map(|d| d.y).min().unwrap_or(0),
            );
            let (r, b) = (
                damage.iter().map(|d| d.x + d.w).max().unwrap_or(0),
                damage.iter().map(|d| d.y + d.h).max().unwrap_or(0),
            );
            damage = vec![Rect::new(x, y, r - x, b - y)];
        }
        let stack: Vec<(ObjectId, (i32, i32))> = self
            .stack()
            .into_iter()
            .map(|id| {
                let p = self.place(&id, 0);
                (id, p)
            })
            .collect();
        for &d in &damage {
            // Nothing below a picture that covers all of it without letting anything through needs drawing.
            let full = stack.iter().rposition(|(id, (x, y))| {
                self.surfs.get(id).is_some_and(|s| {
                    let (w, h, _) = s.extent(self.k);
                    s.picture().is_some_and(|p| !p.alpha) && Rect::new(*x, *y, w, h).clip(&d) == d
                })
            });
            if full.is_none() {
                on.clear(d, back);
            }
            for (id, (x, y)) in &stack[full.unwrap_or(0)..] {
                self.blit_surf(on, d, id, *x, *y);
            }
        }
        damage
    }

    /// What changed on the screen since last asked.
    pub fn take_damage(&mut self) -> Vec<Rect> {
        std::mem::take(&mut self.damage)
    }

    /// Whether an app waits to be told that it may draw again.
    pub fn waiting(&self) -> bool {
        self.surfs
            .iter()
            .any(|(o, s)| !s.frames.is_empty() && self.moves_on(o))
    }
    pub fn frames_done(&mut self) {
        let t = now();
        let shown: Vec<ObjectId> = self
            .surfs
            .iter()
            .filter(|(o, s)| !s.frames.is_empty() && self.moves_on(o))
            .map(|(o, _)| o.clone())
            .collect();
        for o in shown {
            if let Some(s) = self.surfs.get_mut(&o) {
                s.frames.drain(..).for_each(|f| f.done(t));
            }
        }
    }
    /// Whether a surface can be seen, so that it makes sense to draw the next picture of it.
    fn moves_on(&self, id: &ObjectId) -> bool {
        self.seen(id) || self.look.is(id)
    }

    // --- fingers and keys ----

    fn under(&self, x: f32, y: f32) -> Option<(ObjectId, (f32, f32))> {
        let k = self.k.get() as f32;
        self.stack().into_iter().rev().find_map(|id| {
            let s = self.surfs.get(&id)?;
            let (px, py) = self.place(&id, 0);
            let (lx, ly) = ((x - px as f32) / k, (y - py as f32) / k);
            let (w, h) = s.size();
            let r = if s.geometry.is_some() {
                s.window()
            } else {
                Rect::new(0, 0, w, h)
            };
            (r.has(lx, ly) && s.takes.as_ref().is_none_or(|t| t.has(lx, ly)))
                .then_some((id, (px as f32, py as f32)))
        })
    }

    /// The same on the desktop, on this window.
    pub fn finger_on(&mut self, win: u32, what: Touch, id: i32, x: f32, y: f32) {
        self.aim = win;
        self.finger(what, id, x, y);
    }
    pub fn finger(&mut self, what: Touch, id: i32, x: f32, y: f32) {
        if self.dragging() && what != Touch::Down {
            if what == Touch::Move {
                self.dragged(x, y);
            } else {
                self.drops();
            }
            return;
        }
        let k = self.k.get();
        let (time, serial) = (now(), self.serial());
        if what == Touch::Down {
            let hit = self.under(x, y);
            // Beside an open menu: it closes, and nothing else happens.
            let menu = self
                .order
                .iter()
                .rev()
                .find(|o| {
                    self.surfs.get(o).is_some_and(|s| {
                        matches!(s.role, Role::Popup { .. })
                            && (self.desktop || Some(s.task) == self.front)
                    })
                })
                .cloned();
            if let Some(m) = menu
                && hit.as_ref().is_none_or(|h| !self.belongs(&h.0, &m))
            {
                if let Some(Surf {
                    role: Role::Popup { popup, .. },
                    ..
                }) = self.surfs.get(&m)
                {
                    popup.popup_done();
                }
                return;
            }
            let Some(h) = hit else { return };
            self.fingers.insert(id, h);
        }
        let Some((on, at)) = self.fingers.get(&id).cloned() else {
            return;
        };
        let Some(s) = self.surfs.get(&on) else { return };
        let (lx, ly) = ((x - at.0) as f64 / k, (y - at.1) as f64 / k);
        for t in self
            .touches
            .iter()
            .filter(|t| t.id().same_client_as(&s.res.id()))
        {
            match what {
                Touch::Down => t.down(serial, time, &s.res, id, lx, ly),
                Touch::Move => t.motion(time, id, lx, ly),
                Touch::Up => t.up(serial, time, id),
                Touch::Cancel => t.cancel(),
            }
            if what != Touch::Cancel {
                t.frame();
            }
        }
        match what {
            Touch::Up => drop(self.fingers.remove(&id)),
            Touch::Cancel => self.fingers.clear(),
            _ => {}
        }
    }

    // --- the pointer ----

    /// The pointer is at x, y on the screen. Apps under it are told; over the shell's own parts nobody is.
    /// On the desktop, `win` is the window that is under it, or 0.
    pub fn pointer_on(&mut self, win: u32, x: f32, y: f32) {
        self.aim = win;
        self.pointer_to(x, y);
    }
    pub fn pointer_to(&mut self, x: f32, y: f32) {
        if self.dragged(x, y) {
            return;
        }
        // While a button is down, everything is for the surface it went down on.
        let held = self.over.clone().filter(|_| self.grab).map(|id| {
            let (px, py) = self.place(&id, 0);
            (id, (px as f32, py as f32))
        });
        let Some((id, at)) = held.or_else(|| self.under(x, y)) else {
            return self.pointer_away();
        };
        let k = self.k.get();
        let (lx, ly) = ((x - at.0) as f64 / k, (y - at.1) as f64 / k);
        let fresh = self.over.as_ref() != Some(&id);
        if fresh {
            self.pointer_away();
        }
        let (time, serial) = (now(), self.serial());
        let Some(s) = self.surfs.get(&id) else { return };
        for p in self
            .pointers
            .iter()
            .filter(|p| p.id().same_client_as(&s.res.id()))
        {
            if fresh {
                p.enter(serial, &s.res, lx, ly);
            } else {
                p.motion(time, lx, ly);
            }
            if p.version() >= 5 {
                p.frame();
            }
        }
        self.over = Some(id);
        if fresh {
            // Until the app says how it should look.
            self.look.set(Shape::Arrow);
        }
    }

    /// The pointer is over nothing of any app.
    pub fn pointer_away(&mut self) {
        let Some(id) = self.over.take() else { return };
        let serial = self.serial();
        let Some(s) = self.surfs.get(&id) else { return };
        for p in self
            .pointers
            .iter()
            .filter(|p| p.id().same_client_as(&s.res.id()))
        {
            p.leave(serial, &s.res);
            if p.version() >= 5 {
                p.frame();
            }
        }
    }

    /// A button of the mouse, by its kernel code.
    pub fn pointer_button(&mut self, button: u32, down: bool) {
        if down
            && self.desktop
            && let Some(o) = self.over.clone()
        {
            // Menus of other windows close. The app closes its own.
            let root = self.root(&o);
            self.close_menus(Some(&root));
        }
        if !down && self.drops() {
            return;
        }
        self.grab = down;
        let serial = self.serial();
        let Some(s) = self.over.as_ref().and_then(|o| self.surfs.get(o)) else {
            return;
        };
        let time = now();
        let state = if down {
            wl_pointer::ButtonState::Pressed
        } else {
            wl_pointer::ButtonState::Released
        };
        for p in self
            .pointers
            .iter()
            .filter(|p| p.id().same_client_as(&s.res.id()))
        {
            p.button(serial, time, button, state);
            if p.version() >= 5 {
                p.frame();
            }
        }
    }

    /// The wheel: steps down (positive) or up, and sideways.
    pub fn pointer_wheel(&mut self, down: f32, right: f32) {
        let Some(s) = self.over.as_ref().and_then(|o| self.surfs.get(o)) else {
            return;
        };
        let time = now();
        for p in self
            .pointers
            .iter()
            .filter(|p| p.id().same_client_as(&s.res.id()))
        {
            for (axis, v) in [
                (wl_pointer::Axis::VerticalScroll, down),
                (wl_pointer::Axis::HorizontalScroll, right),
            ] {
                if v != 0.0 {
                    if p.version() >= 5 {
                        p.axis_source(wl_pointer::AxisSource::Wheel);
                        if v.fract() == 0.0 {
                            p.axis_discrete(axis, v as i32);
                        }
                    }
                    p.axis(time, axis, v as f64 * 15.0);
                }
            }
            if p.version() >= 5 {
                p.frame();
            }
        }
    }

    fn fingers_away(&mut self) {
        if let Some(&id) = self.fingers.keys().next() {
            self.finger(Touch::Cancel, id, 0.0, 0.0);
        }
    }

    /// Whether a surface is part of a menu, or of one opened from it.
    fn belongs(&self, id: &ObjectId, menu: &ObjectId) -> bool {
        let mut at = id.clone();
        for _ in 0..16 {
            if at == *menu
                || matches!(
                    self.surfs.get(&at).map(|s| &s.role),
                    Some(Role::Popup { .. })
                )
            {
                return true;
            }
            match self.surfs.get(&at).map(|s| &s.role) {
                Some(Role::Part { parent, .. }) => at = parent.clone(),
                _ => return false,
            }
        }
        false
    }

    /// `mods` are Shift, Ctrl and Alt, as the bits 1, 4 and 8.
    fn press(&mut self, code: u32, mods: u32) {
        let Some(f) = self
            .focus
            .as_ref()
            .and_then(|o| self.surfs.get(o))
            .map(|s| s.res.id())
        else {
            return;
        };
        let t = now();
        let with: Vec<u32> = [(1, SHIFT), (4, CTRL), (8, ALT)]
            .into_iter()
            .filter(|(bit, _)| mods & bit != 0)
            .map(|m| m.1)
            .collect();
        for (what, down) in [(0, true), (1, true), (1, false), (0, false)] {
            let serial = self.serial();
            for k in self.keyboards.iter().filter(|k| k.id().same_client_as(&f)) {
                // These are the keys of the American layout, whatever a real keyboard has.
                if (what, down) == (0, true) && self.group != 0 {
                    k.modifiers(serial, 0, 0, 0, 0);
                }
                let state = if down {
                    wl_keyboard::KeyState::Pressed
                } else {
                    wl_keyboard::KeyState::Released
                };
                if what == 1 {
                    k.key(serial, t, code, state);
                } else if mods != 0 {
                    for m in &with {
                        k.key(serial, t, *m, state);
                    }
                    k.modifiers(serial, if down { mods } else { 0 }, 0, 0, 0);
                }
                if (what, down) == (0, false) && self.group != 0 {
                    k.modifiers(serial, self.mods.0, 0, self.mods.1, self.group);
                }
            }
        }
    }

    /// Another layout for real keyboards. Apps hear of it at once.
    pub fn set_board(&mut self, layout: Option<&'static str>, on: bool) {
        if layout != self.layout {
            self.layout = layout;
            self.keymap = keymap(layout);
            if let Some((fd, size)) = &self.keymap {
                for k in &self.keyboards {
                    k.keymap(wl_keyboard::KeymapFormat::XkbV1, fd.as_fd(), *size);
                }
            }
        }
        self.group = (layout.is_some() && on) as u32;
        let (serial, mods) = (self.serial(), self.mods);
        let front = (self.focus.as_ref())
            .and_then(|o| self.surfs.get(o))
            .map(|s| s.res.id());
        for k in &self.keyboards {
            if front.as_ref().is_some_and(|f| k.id().same_client_as(f)) {
                k.modifiers(serial, mods.0, 0, mods.1, self.group);
            }
        }
    }

    /// A key of a real keyboard, as it is.
    pub fn hard_key(&mut self, code: u16, v: i32) {
        let bit = match code {
            42 | 54 => 1,
            29 | 97 => 4,
            56 => 8,
            125 | 126 => 64,
            100 => 128,
            _ => 0,
        };
        if v == 1 && code == 58 {
            self.mods.1 ^= 2;
        }
        if v == 1 {
            self.mods.0 |= bit
        } else if v == 0 {
            self.mods.0 &= !bit
        }
        if v > 1 {
            return; // apps repeat keys themselves
        }
        if v == 1 {
            self.held.push(code);
        } else if !self.held.contains(&code) {
            return; // it went down for somebody else
        } else {
            self.held.retain(|k| *k != code);
        }
        let Some(f) = self
            .focus
            .as_ref()
            .and_then(|o| self.surfs.get(o))
            .map(|s| s.res.id())
        else {
            return;
        };
        let (t, mods) = (now(), self.mods);
        let serial = self.serial();
        for k in self.keyboards.iter().filter(|k| k.id().same_client_as(&f)) {
            k.key(
                serial,
                t,
                code as u32,
                if v == 1 {
                    wl_keyboard::KeyState::Pressed
                } else {
                    wl_keyboard::KeyState::Released
                },
            );
            if bit != 0 || code == 58 {
                k.modifiers(serial, mods.0, 0, mods.1, self.group);
            }
        }
    }

    pub fn back(&mut self) {
        self.press(KEY_BACK, 0);
    }

    pub fn typed(&mut self, k: Key) {
        match k {
            Key::Back => self.press(14, 0),
            Key::Code(code, mods) => self.press(code as u32, mods as u32),
            Key::Enter => self.press(28, 0),
            Key::Char(c) => {
                let f = self
                    .focus
                    .as_ref()
                    .and_then(|o| self.surfs.get(o))
                    .map(|s| s.res.id());
                if let Some(t) = self
                    .texts
                    .iter()
                    .find(|t| t.enabled && f.as_ref().is_some_and(|f| t.res.id().same_client_as(f)))
                {
                    match &t.res {
                        Field::V2(x) => x.commit_string(c.to_string()),
                        Field::V3(x) => {
                            x.commit_string(Some(c.to_string()));
                            x.done(t.commits);
                        }
                    }
                } else if let Some((code, shift)) = key_for(c) {
                    self.press(code, shift as u32);
                }
            }
            _ => {}
        }
    }

    // --- windows ----

    /// Which app a connection belongs to: the one we started, or a child of it.
    fn task_of(&mut self, c: &Client) -> u32 {
        let pid = c.get_credentials(&self.dh).map(|c| c.pid).unwrap_or(0);
        let mut at = Some(pid);
        for _ in 0..8 {
            let Some(p) = at.filter(|p| *p > 1) else {
                break;
            };
            if let Some(t) = self.tasks.iter().find(|t| t.pid == p) {
                return t.id;
            }
            at = parent_of(p);
        }
        // Or it lost its parents: what we start carries a mark, and passes it on.
        let app = std::fs::read(format!("/proc/{pid}/environ"))
            .ok()
            .and_then(|e| {
                let mark = e
                    .split(|b| *b == 0)
                    .find_map(|v| v.strip_prefix(MARK.as_bytes())?.strip_prefix(b"="))?;
                String::from_utf8(mark.to_vec()).ok()
            });
        if let Some(t) = self.tasks.iter().find(|t| Some(&t.app) == app.as_ref()) {
            return t.id;
        }
        // Started by something else. It gets a place of its own, but doesn't push itself to the front.
        let id = self.next;
        self.next += 1;
        self.tasks.insert(
            0,
            Task {
                id,
                app: app.unwrap_or_else(|| format!("pid-{pid}")),
                pid,
                child: None,
                ours: false,
                shown: false,
                asked: false,
            },
        );
        id
    }

    /// Finds a place for a window of the portal that is about to be seen: on the app that has asked, or as an app of
    /// its own.
    fn settle(&mut self, id: &ObjectId) {
        let from = self.above(id).and_then(|p| self.surfs.get(p));
        let runs = |t| self.tasks.iter().any(|x| x.id == t);
        let task = portal::host(from.map(|p| p.task), self.front, runs);
        let own = self.tasks.iter().find(|t| t.app == ASKED).map(|t| t.id);
        let task = task.or(own).unwrap_or_else(|| {
            let id = self.next;
            self.next += 1;
            self.tasks.push(Task {
                id,
                app: ASKED.into(),
                pid: 0,
                child: None,
                ours: false,
                shown: false,
                asked: false,
            });
            id
        });
        if self.front != Some(task)
            && let Some(t) = self.tasks.iter().find(|t| t.id == task)
        {
            self.asks |= t.app == ASKED;
        }
        let mut all: Vec<ObjectId> = self.surfs.keys().cloned().collect();
        all.retain(|o| self.root(o) == *id);
        for o in all {
            if let Some(s) = self.surfs.get_mut(&o) {
                s.task = task;
            }
        }
        if !self.desktop {
            // The keyboard may have come or gone since it was told its size.
            self.configure(id);
        }
    }

    fn configure(&mut self, id: &ObjectId) {
        if self.desktop {
            return self.configure_win(id);
        }
        let serial = self.serial();
        let (k, a) = (self.k, self.area);
        let Some(Surf {
            role:
                Role::Window {
                    xdg,
                    top,
                    parent,
                    configured,
                    ..
                },
            ..
        }) = self.surfs.get_mut(id)
        else {
            return;
        };
        let states = |l: &[xdg_toplevel::State]| {
            l.iter()
                .flat_map(|s| (*s as u32).to_ne_bytes())
                .collect::<Vec<u8>>()
        };
        if parent.is_some() {
            top.configure(0, 0, states(&[xdg_toplevel::State::Activated]));
        } else {
            let st = [
                xdg_toplevel::State::Maximized,
                xdg_toplevel::State::Activated,
            ];
            // Between whole steps, over the edge rather than short of it.
            let whole = k.get().fract() == 0.0;
            let units = |v| if whole { k.fits(v) } else { k.covers(v) };
            top.configure(units(a.w), units(a.h), states(&st));
        }
        xdg.configure(serial);
        *configured = true;
    }

    fn all_of(&self, id: &ObjectId) -> Rect {
        let (x, y) = self.place(id, 0);
        let (w, h, _) = (self.surfs.get(id)).map_or((0, 0, true), |s| s.extent(self.k));
        Rect::new(x, y, w, h)
    }

    fn commit(&mut self, id: &ObjectId) {
        let before = self.all_of(id);
        let Some(s) = self.surfs.get_mut(id) else {
            return;
        };
        let p = std::mem::take(&mut s.pending);
        s.frames.extend(p.frames);
        if let Some(k) = p.scale {
            s.scale = k.max(1);
        }
        let view = s.view;
        s.view.from = p.from.unwrap_or(view.from);
        s.view.size = p.size.unwrap_or(view.size);
        let turned = s.view != view;
        if p.geometry.is_some() {
            s.geometry = p.geometry;
        }
        if let Some(t) = p.takes {
            s.takes = t;
        }
        let had = s.buffer.is_some();
        if let Some(b) = p.buffer {
            let old = std::mem::replace(&mut s.buffer, b);
            if let Some(o) = old.filter(|o| Some(o) != s.buffer.as_ref()) {
                o.release();
            }
        }
        let (has, mut task, top) = (s.buffer.is_some(), s.task, s.role != Role::None);
        let asks = s.asks && s.is_window();
        let fresh = match &s.role {
            Role::Window { configured, .. } | Role::Popup { configured, .. } => !configured && !has,
            _ => false,
        };
        if fresh {
            if let Role::Popup {
                xdg,
                popup,
                at,
                configured,
                ..
            } = &mut s.role
            {
                let (xdg, popup, at) = (xdg.clone(), popup.clone(), *at);
                *configured = true;
                popup.configure(at.x, at.y, at.w, at.h);
                xdg.configure(self.serial());
            } else {
                self.configure(id);
            }
            return;
        }
        if !top {
            self.look.drew(id);
            return;
        }
        if asks && has && !self.tasks.iter().any(|t| t.id == task) {
            self.settle(id);
            task = self.surfs.get(id).map_or(0, |s| s.task);
        }
        // Some apps draw in the scale of the screen that they are on, and wait to hear which one that is.
        if has
            && let Some(s) = self.surfs.get_mut(id)
            && !std::mem::replace(&mut s.told, true)
        {
            for o in &self.outputs {
                if o.id().same_client_as(id) {
                    s.res.enter(o);
                }
            }
        }
        if self.desktop && has && self.surfs.get(id).is_some_and(|s| s.is_window()) {
            self.follow(id);
        }
        let after = self.all_of(id);
        if self.seen(id) || had && !has {
            if had != has || before != after || turned {
                self.damage.extend([before, after]);
            } else if has {
                let part = |s: &Surf| -> Vec<Rect> {
                    let one = |&(d, own): &(Rect, bool)| self.changed(s, d, own, after);
                    p.damage.iter().map(one).collect()
                };
                let parts = self.surfs.get(id).map(part).unwrap_or_default();
                self.damage.extend(parts);
            }
        }
        if had != has && self.surfs.get(id).is_some_and(|s| s.is_window()) {
            if has {
                let front = self.front;
                // On an app that is still starting it doesn't count as the app's own.
                if let Some(t) = self.tasks.iter_mut().find(|t| t.id == task)
                    && !if asks && t.app != ASKED {
                        std::mem::replace(&mut t.asked, true) || t.shown
                    } else {
                        std::mem::replace(&mut t.shown, true)
                    }
                {
                    let app = t.app.clone();
                    if front == Some(task) {
                        self.damage = vec![self.area];
                    }
                    self.news.push(News::Ready(app));
                }
            }
            if self.desktop && has {
                // A new window gets the keys.
                self.activate(Some(id.clone()));
            } else if self.active.as_ref() == Some(id) {
                self.activate(None);
            }
            self.refocus();
        }
    }

    fn forget(&mut self, id: &ObjectId) {
        let (r, seen) = (self.all_of(id), self.seen(id));
        let Some(s) = self.surfs.remove(id) else {
            return;
        };
        self.lost(id);
        self.order.retain(|o| o != id);
        if let Some(b) = &s.buffer {
            b.release();
        }
        for x in self.surfs.values_mut() {
            x.parts.retain(|p| p != id);
        }
        self.fingers.retain(|_, f| f.0 != *id);
        if seen {
            self.damage.push(r);
        }
        self.after_window(s.task);
    }

    /// A window closed: was it the app's last?
    fn after_window(&mut self, task: u32) {
        if self
            .focus
            .as_ref()
            .is_some_and(|f| self.surfs.get(f).is_none_or(|s| !s.is_window()))
        {
            self.focus = None;
        }
        self.refocus();
        if self.tasks.iter().any(|t| t.id == task && t.shown)
            && !self.surfs.values().any(|s| s.task == task && s.is_window())
        {
            self.task_gone(task);
        }
    }

    /// Where a menu goes: beside its anchor, on the other side when there is more room, and moved back onto the
    /// screen when it doesn't fit there either.
    fn popup_at(&self, parent: &ObjectId, p: &Positioner) -> Rect {
        let (r, out) = self.popup_side(parent, p);
        if out == (false, false) {
            return r;
        }
        let turn = |e: u32, (x, y): (bool, bool)| {
            let e = match e {
                1 if y => 2,
                2 if y => 1,
                3 if x => 4,
                4 if x => 3,
                5 => [[5, 6], [7, 8]][x as usize][y as usize],
                6 => [[6, 5], [8, 7]][x as usize][y as usize],
                7 => [[7, 8], [5, 6]][x as usize][y as usize],
                8 => [[8, 7], [6, 5]][x as usize][y as usize],
                e => e,
            };
            e as u32
        };
        // Only if the app wants that.
        let may = (out.0 && p.adjust & 4 != 0, out.1 && p.adjust & 8 != 0);
        let mut other = p.clone();
        (other.edge, other.gravity) = (turn(p.edge, may), turn(p.gravity, may));
        if may.0 {
            other.offset.0 = -other.offset.0;
        }
        if may.1 {
            other.offset.1 = -other.offset.1;
        }
        let (turned, still) = self.popup_side(parent, &other);
        if still.0 as u8 + (still.1 as u8) < out.0 as u8 + out.1 as u8 {
            turned
        } else {
            r
        }
    }
    /// Beside its anchor, and whether it was too wide or too high for that.
    fn popup_side(&self, parent: &ObjectId, p: &Positioner) -> (Rect, (bool, bool)) {
        let (a, g) = (p.anchor, p.gravity);
        let left = |e: u32| matches!(e, 3 | 5 | 6);
        let right = |e: u32| matches!(e, 4 | 7 | 8);
        let up = |e: u32| matches!(e, 1 | 5 | 7);
        let down = |e: u32| matches!(e, 2 | 6 | 8);
        let x = if left(p.edge) {
            a.x
        } else if right(p.edge) {
            a.x + a.w
        } else {
            a.x + a.w / 2
        };
        let y = if up(p.edge) {
            a.y
        } else if down(p.edge) {
            a.y + a.h
        } else {
            a.y + a.h / 2
        };
        let x = if left(g) {
            x - p.size.0
        } else if right(g) {
            x
        } else {
            x - p.size.0 / 2
        } + p.offset.0;
        let y = if up(g) {
            y - p.size.1
        } else if down(g) {
            y
        } else {
            y - p.size.1 / 2
        } + p.offset.1;
        let (px, py) = self.place(parent, 0);
        let pg = self
            .surfs
            .get(parent)
            .map(|p| p.window())
            .unwrap_or_default();
        let k = self.k;
        let (ox, oy) = (
            k.units(px - self.area.x) + pg.x,
            k.units(py - self.area.y) + pg.y,
        );
        let (w, h) = (k.fits(self.area.w), k.fits(self.area.h));
        let fx = (x + ox).min(w - p.size.0).max(0) - ox;
        let fy = (y + oy).min(h - p.size.1).max(0) - oy;
        let r = Rect::new(fx, fy, p.size.0, p.size.1);
        (r, (fx != x, fy != y))
    }
}

// --- the protocol -------------------------------------------------------

bind!(
    WlCompositor,
    WlSubcompositor,
    WlDataDeviceManager,
    XdgWmBase,
    ZxdgDecorationManagerV1,
    ZwpTextInputManagerV3,
    ZwpTextInputManagerV2
);

/// For objects whose requests need no answer.
macro_rules! ignore {
    ($($i:ty, $d:ty);*) => { $(impl Dispatch<$i, $d> for State {
        fn request(_: &mut State, _: &Client, _: &$i, _: <$i as Resource>::Request, _: &$d, _: &DisplayHandle, _: &mut DataInit<'_, State>) {}
    })* };
}
ignore!(WlCallback, (); WlOutput, ());

impl GlobalDispatch<WlShm, ()> for State {
    fn bind(
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlShm>,
        _: &(),
        init: &mut DataInit<'_, State>,
    ) {
        let s = init.init(new, ());
        s.format(wl_shm::Format::Argb8888);
        s.format(wl_shm::Format::Xrgb8888);
    }
}

impl GlobalDispatch<WlOutput, ()> for State {
    fn bind(
        st: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlOutput>,
        _: &(),
        init: &mut DataInit<'_, State>,
    ) {
        let o = init.init(new, ());
        st.describe(&o);
        st.outputs.push(o);
    }
}

impl GlobalDispatch<WlSeat, ()> for State {
    fn bind(
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<WlSeat>,
        _: &(),
        init: &mut DataInit<'_, State>,
    ) {
        let s = init.init(new, ());
        s.capabilities(
            wl_seat::Capability::Touch
                | wl_seat::Capability::Keyboard
                | wl_seat::Capability::Pointer,
        );
        if s.version() >= 2 {
            s.name("seat0".into());
        }
    }
}

impl Dispatch<WlCompositor, ()> for State {
    fn request(
        st: &mut State,
        c: &Client,
        _: &WlCompositor,
        r: wl_compositor::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            wl_compositor::Request::CreateSurface { id } => {
                let res = init.init(id, ());
                let _ = c;
                st.surfs.insert(
                    res.id(),
                    Surf {
                        res,
                        role: Role::None,
                        pending: Pending::default(),
                        buffer: None,
                        frames: vec![],
                        scale: 1,
                        view: View::default(),
                        told: false,
                        geometry: None,
                        takes: None,
                        parts: vec![],
                        task: 0,
                        asks: false,
                        spot: Spot::default(),
                    },
                );
            }
            wl_compositor::Request::CreateRegion { id } => {
                init.init(id, Mutex::new(Region::default()));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlRegion, Mutex<Region>> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &WlRegion,
        r: wl_region::Request,
        all: &Mutex<Region>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        let (x, y, w, h, added) = match r {
            wl_region::Request::Add {
                x,
                y,
                width,
                height,
            } => (x, y, width, height, true),
            wl_region::Request::Subtract {
                x,
                y,
                width,
                height,
            } => (x, y, width, height, false),
            _ => return,
        };
        if let Ok(mut all) = all.lock() {
            // More than anybody needs. "Everywhere" comes as the largest numbers there are.
            if all.0.len() < 4096 {
                let (at, long) = (
                    |n: i32| n.clamp(-1 << 24, 1 << 24),
                    |n: i32| n.clamp(0, 1 << 25),
                );
                all.0
                    .push((Rect::new(at(x), at(y), long(w), long(h)), added));
            }
        }
    }
}

impl Dispatch<WlSurface, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        s: &WlSurface,
        r: wl_surface::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        let id = s.id();
        if let wl_surface::Request::Commit = r {
            return st.commit(&id);
        }
        let Some(x) = st.surfs.get_mut(&id) else {
            return;
        };
        match r {
            wl_surface::Request::Attach { buffer, .. } => x.pending.buffer = Some(buffer),
            wl_surface::Request::Damage {
                x: a,
                y: b,
                width,
                height,
            } => {
                x.pending
                    .damage
                    .push((Rect::new(a, b, width, height), false));
            }
            wl_surface::Request::DamageBuffer {
                x: a,
                y: b,
                width,
                height,
            } => x
                .pending
                .damage
                .push((Rect::new(a, b, width, height), true)),
            wl_surface::Request::Frame { callback } => {
                let c = init.init(callback, ());
                x.pending.frames.push(c);
            }
            wl_surface::Request::SetBufferScale { scale } => x.pending.scale = Some(scale),
            wl_surface::Request::SetInputRegion { region } => {
                x.pending.takes = Some(region.and_then(|r| {
                    let r = r.data::<Mutex<Region>>()?.lock().ok()?;
                    Some(r.clone())
                }));
            }
            _ => {}
        }
    }
    fn destroyed(st: &mut State, _: ClientId, s: &WlSurface, _: &()) {
        st.forget(&s.id());
    }
}

impl Dispatch<WlSubcompositor, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &WlSubcompositor,
        r: wl_subcompositor::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let wl_subcompositor::Request::GetSubsurface {
            id,
            surface,
            parent,
        } = r
        {
            let (s, p) = (surface.id(), parent.id());
            init.init(id, s.clone());
            let task = st.surfs.get(&p).map_or(0, |p| p.task);
            if let Some(x) = st.surfs.get_mut(&s) {
                (x.role, x.task) = (
                    Role::Part {
                        parent: p.clone(),
                        at: (0, 0),
                    },
                    task,
                );
            }
            if let Some(x) = st.surfs.get_mut(&p) {
                x.parts.push(s);
            }
        }
    }
}

impl Dispatch<WlSubsurface, ObjectId> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &WlSubsurface,
        r: wl_subsurface::Request,
        id: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        match r {
            wl_subsurface::Request::SetPosition { x, y } => {
                let before = st.all_of(id);
                if let Some(Surf {
                    role: Role::Part { at, .. },
                    ..
                }) = st.surfs.get_mut(id)
                {
                    *at = (x, y);
                }
                let after = st.all_of(id);
                if st.seen(id) {
                    st.damage.extend([before, after]);
                }
            }
            wl_subsurface::Request::PlaceAbove { sibling }
            | wl_subsurface::Request::PlaceBelow { sibling } => {
                for x in st.surfs.values_mut() {
                    if let (Some(a), Some(b)) = (
                        x.parts.iter().position(|p| p == id),
                        x.parts.iter().position(|p| *p == sibling.id()),
                    ) {
                        let me = x.parts.remove(a);
                        x.parts.insert(b.min(x.parts.len()), me);
                    }
                }
            }
            _ => {}
        }
    }
    fn destroyed(st: &mut State, _: ClientId, _: &WlSubsurface, id: &ObjectId) {
        let (r, seen) = (st.all_of(id), st.seen(id));
        for x in st.surfs.values_mut() {
            x.parts.retain(|p| p != id);
        }
        if let Some(s) = st.surfs.get_mut(id) {
            s.role = Role::None;
        }
        if seen {
            st.damage.push(r);
        }
    }
}

impl Dispatch<WlShm, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        shm: &WlShm,
        r: wl_shm::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let wl_shm::Request::CreatePool { id, fd, size } = r {
            match Pool::new(fd, size.max(0) as usize) {
                Some(p) => drop(init.init(id, Arc::new(p))),
                None => shm.post_error(wl_shm::Error::InvalidFd, "can't map this memory"),
            }
        }
    }
}

impl Dispatch<WlShmPool, Arc<Pool>> for State {
    fn request(
        _: &mut State,
        _: &Client,
        res: &WlShmPool,
        r: wl_shm_pool::Request,
        pool: &Arc<Pool>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            wl_shm_pool::Request::CreateBuffer {
                id,
                offset,
                width,
                height,
                stride,
                format,
            } => {
                let right = offset >= 0
                    && width > 0
                    && height > 0
                    && width <= 1 << 14
                    && height <= 1 << 14
                    && stride >= width * 4;
                let alpha = format == WEnum::Value(wl_shm::Format::Argb8888);
                if !right || (!alpha && format != WEnum::Value(wl_shm::Format::Xrgb8888)) {
                    return res.post_error(
                        wl_shm::Error::InvalidStride,
                        "a picture like this can't be shown",
                    );
                }
                init.init(
                    id,
                    Picture {
                        source: Source::Memory {
                            pool: pool.clone(),
                            offset: offset as usize,
                            stride: stride as usize,
                        },
                        w: width,
                        h: height,
                        alpha,
                    },
                );
            }
            wl_shm_pool::Request::Resize { size } if !pool.remap(size.max(0) as usize) => {
                res.post_error(wl_shm::Error::InvalidFd, "can't map this memory")
            }
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &WlSeat,
        r: wl_seat::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            wl_seat::Request::GetKeyboard { id } => {
                let k = init.init(id, ());
                if let Some((fd, size)) = &st.keymap {
                    k.keymap(wl_keyboard::KeymapFormat::XkbV1, fd.as_fd(), *size);
                }
                if k.version() >= 4 {
                    k.repeat_info(25, 500);
                }
                if let Some(s) = st
                    .focus
                    .as_ref()
                    .and_then(|f| st.surfs.get(f))
                    .filter(|s| s.res.id().same_client_as(&k.id()))
                {
                    k.enter(st.serial, &s.res, vec![]);
                    k.modifiers(st.serial, st.mods.0, 0, st.mods.1, st.group);
                }
                st.keyboards.push(k);
            }
            wl_seat::Request::GetTouch { id } => {
                let t = init.init(id, ());
                st.touches.push(t);
            }
            wl_seat::Request::GetPointer { id } => {
                let p = init.init(id, ());
                st.pointers.push(p);
            }
            _ => {}
        }
    }
}
impl Dispatch<WlKeyboard, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &WlKeyboard,
        _: wl_keyboard::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
    fn destroyed(st: &mut State, _: ClientId, k: &WlKeyboard, _: &()) {
        st.keyboards.retain(|o| o != k);
    }
}
impl Dispatch<WlPointer, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        p: &WlPointer,
        r: wl_pointer::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let wl_pointer::Request::SetCursor {
            surface,
            hotspot_x,
            hotspot_y,
            ..
        } = r
            && st.points(&p.id())
        {
            match surface {
                Some(s) => st.look.picture(s.id(), (hotspot_x, hotspot_y)),
                None => st.look.set(Shape::Hidden),
            }
        }
    }
    fn destroyed(st: &mut State, _: ClientId, p: &WlPointer, _: &()) {
        st.pointers.retain(|o| o != p);
    }
}
impl Dispatch<WlTouch, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &WlTouch,
        _: wl_touch::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
    fn destroyed(st: &mut State, _: ClientId, t: &WlTouch, _: &()) {
        st.touches.retain(|o| o != t);
    }
}

// --- copy and paste ----

/// What was copied last: an app has it, or the shell itself.
#[derive(Clone)]
enum Copied {
    App(WlDataSource),
    Own(&'static str, Arc<[u8]>),
}
impl Copied {
    fn there(&self) -> bool {
        match self {
            Copied::App(s) => s.is_alive(),
            Copied::Own(..) => true,
        }
    }
    fn kinds(&self) -> Vec<String> {
        match self {
            Copied::App(s) => s
                .data::<Mutex<Vec<String>>>()
                .and_then(|m| m.lock().ok().map(|m| m.clone()))
                .unwrap_or_default(),
            Copied::Own(kind, _) => vec![(*kind).into()],
        }
    }
    fn send(&self, kind: String, to: OwnedFd) {
        match self {
            Copied::App(s) => s.send(kind, to.as_fd()),
            Copied::Own(own, data) if kind == *own => {
                // An app may take its time to read it.
                let data = data.clone();
                let write = move || {
                    let _ = std::io::Write::write_all(&mut std::fs::File::from(to), &data);
                };
                drop(
                    std::thread::Builder::new()
                        .name("paste".into())
                        .spawn(write),
                );
            }
            Copied::Own(..) => {}
        }
    }
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &WlDataDeviceManager,
        r: wl_data_device_manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            wl_data_device_manager::Request::CreateDataSource { id } => {
                drop(init.init(id, Mutex::new(vec![])))
            }
            wl_data_device_manager::Request::GetDataDevice { id, .. } => {
                let d = init.init(id, ());
                st.devices.push(d);
            }
            _ => {}
        }
    }
}
impl Dispatch<WlDataSource, Mutex<Vec<String>>> for State {
    fn request(
        st: &mut State,
        _: &Client,
        s: &WlDataSource,
        r: wl_data_source::Request,
        types: &Mutex<Vec<String>>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        match r {
            wl_data_source::Request::Offer { mime_type } => {
                if let Ok(mut t) = types.lock() {
                    t.push(mime_type);
                }
            }
            wl_data_source::Request::SetActions { dnd_actions } => {
                if let Ok(a) = dnd_actions.into_result() {
                    st.drag_allows(s, a);
                }
            }
            _ => {}
        }
    }
    fn destroyed(st: &mut State, _: ClientId, s: &WlDataSource, _: &Mutex<Vec<String>>) {
        st.source_gone(s);
        if matches!(&st.clipboard, Some(Copied::App(o)) if o == s) {
            st.clipboard = None;
        }
    }
}
impl Dispatch<WlDataDevice, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        d: &WlDataDevice,
        r: wl_data_device::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let wl_data_device::Request::StartDrag { source, origin, .. } = r {
            return st.drag_starts(source, origin.id());
        }
        if let wl_data_device::Request::SetSelection { source, .. } = r {
            // Only the app in front may change what was copied.
            if st.focus.as_ref().is_none_or(|f| !f.same_client_as(&d.id())) {
                return;
            }
            let new = source.map(Copied::App);
            let same = matches!((&st.clipboard, &new), (Some(Copied::App(a)), Some(Copied::App(b))) if a == b);
            if let Some(Copied::App(old)) = std::mem::replace(&mut st.clipboard, new)
                && !same
            {
                old.cancelled();
            }
            st.offer_clipboard();
        }
    }
    fn destroyed(st: &mut State, _: ClientId, d: &WlDataDevice, _: &()) {
        st.devices.retain(|o| o != d);
    }
}
impl Dispatch<WlDataOffer, Copied> for State {
    fn request(
        st: &mut State,
        _: &Client,
        o: &WlDataOffer,
        r: wl_data_offer::Request,
        src: &Copied,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let wl_data_offer::Request::Receive { mime_type, fd } = r {
            src.send(mime_type, fd);
        } else {
            st.drag_answer(o, r);
        }
    }
}

// --- windows and menus ----

impl Dispatch<XdgWmBase, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &XdgWmBase,
        r: xdg_wm_base::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            xdg_wm_base::Request::CreatePositioner { id } => {
                drop(init.init(id, Mutex::new(Positioner::default())))
            }
            xdg_wm_base::Request::GetXdgSurface { id, surface } => {
                drop(init.init(id, surface.id()))
            }
            _ => {}
        }
    }
}

impl Dispatch<XdgPositioner, Mutex<Positioner>> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &XdgPositioner,
        r: xdg_positioner::Request,
        p: &Mutex<Positioner>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        let Ok(mut p) = p.lock() else { return };
        match r {
            xdg_positioner::Request::SetSize { width, height } => {
                p.size = (width.clamp(1, 1 << 14), height.clamp(1, 1 << 14))
            }
            xdg_positioner::Request::SetAnchorRect {
                x,
                y,
                width,
                height,
            } => p.anchor = Rect::new(x, y, width, height),
            xdg_positioner::Request::SetAnchor { anchor } => {
                p.edge = anchor.into_result().unwrap_or(Anchor::None) as u32
            }
            xdg_positioner::Request::SetGravity { gravity } => {
                p.gravity = gravity.into_result().unwrap_or(Gravity::None) as u32
            }
            xdg_positioner::Request::SetOffset { x, y } => p.offset = (x, y),
            xdg_positioner::Request::SetConstraintAdjustment {
                constraint_adjustment: a,
            } => p.adjust = a.into(),
            _ => {}
        }
    }
}

impl Dispatch<XdgSurface, ObjectId> for State {
    fn request(
        st: &mut State,
        c: &Client,
        xdg: &XdgSurface,
        r: xdg_surface::Request,
        id: &ObjectId,
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            xdg_surface::Request::GetToplevel { id: new } => {
                let top = init.init(new, id.clone());
                let pid = c.get_credentials(&st.dh).map_or(0, |c| c.pid);
                let asks = portal::is_portal(pid);
                let task = if asks { 0 } else { st.task_of(c) };
                if let Some(s) = st.surfs.get_mut(id) {
                    s.role = Role::Window {
                        xdg: xdg.clone(),
                        top,
                        parent: None,
                        title: String::new(),
                        configured: false,
                    };
                    (s.task, s.asks) = (task, asks);
                    s.spot = Spot::new(st.next);
                    st.next += 1;
                    st.order.push(id.clone());
                    st.able(id);
                }
            }
            xdg_surface::Request::AckConfigure { serial } => st.heard(id, serial),
            xdg_surface::Request::GetPopup {
                id: new,
                parent,
                positioner,
            } => {
                let popup = init.init(new, id.clone());
                let parent = parent.and_then(|p| p.data::<ObjectId>().cloned());
                let p = positioner
                    .data::<Mutex<Positioner>>()
                    .and_then(|p| p.lock().ok().map(|p| p.clone()))
                    .unwrap_or_default();
                let at = parent
                    .as_ref()
                    .map(|o| st.popup_at(o, &p))
                    .unwrap_or_default();
                let task = parent
                    .as_ref()
                    .and_then(|p| st.surfs.get(p))
                    .map_or(0, |p| p.task);
                if let Some(s) = st.surfs.get_mut(id) {
                    s.role = Role::Popup {
                        xdg: xdg.clone(),
                        popup,
                        parent,
                        at,
                        configured: false,
                    };
                    s.task = task;
                    st.order.push(id.clone());
                }
            }
            xdg_surface::Request::SetWindowGeometry {
                x,
                y,
                width,
                height,
            } => {
                if let Some(s) = st.surfs.get_mut(id) {
                    s.pending.geometry = Some(Rect::new(x, y, width, height));
                }
            }
            _ => {}
        }
    }
}

impl State {
    /// The app took a window or menu away but may still use its surface.
    fn unrole(&mut self, id: &ObjectId) {
        let (r, seen) = (self.all_of(id), self.seen(id));
        self.order.retain(|o| o != id);
        if self.active.as_ref() == Some(id) {
            self.activate(None);
        }
        let Some(s) = self.surfs.get_mut(id) else {
            return;
        };
        s.role = Role::None;
        let task = s.task;
        if seen {
            self.damage.push(r);
        }
        self.after_window(task);
    }
}

impl Dispatch<XdgToplevel, ObjectId> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &XdgToplevel,
        r: xdg_toplevel::Request,
        id: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        match r {
            xdg_toplevel::Request::SetParent { parent: p } => {
                let p = p.and_then(|p| p.data::<ObjectId>().cloned());
                if let Some(Surf {
                    role: Role::Window { parent, .. },
                    ..
                }) = st.surfs.get_mut(id)
                {
                    *parent = p.filter(|p| p != id);
                }
            }
            xdg_toplevel::Request::SetTitle { title: t } => {
                if let Some(Surf {
                    role: Role::Window { title, .. },
                    ..
                }) = st.surfs.get_mut(id)
                {
                    *title = t;
                }
            }
            xdg_toplevel::Request::SetAppId { app_id } => {
                if let Some(s) = st.spot(id) {
                    s.class = app_id;
                }
            }
            xdg_toplevel::Request::Move { .. } => st.carried(id, None),
            xdg_toplevel::Request::Resize { edges, .. } => {
                let edges = edges.into_result().map_or(0, |e| e as u32);
                if edges != 0 {
                    st.carried(id, Some(edges));
                }
            }
            xdg_toplevel::Request::SetMinimized if st.desktop => {
                let n = st.spot(id).map_or(0, |s| s.id);
                st.minimize(n);
            }
            xdg_toplevel::Request::SetMaximized if st.desktop => st.set_max(id, true),
            xdg_toplevel::Request::UnsetMaximized if st.desktop => st.set_max(id, false),
            xdg_toplevel::Request::SetFullscreen { .. } if st.desktop => st.set_full(id, true),
            xdg_toplevel::Request::UnsetFullscreen if st.desktop => st.set_full(id, false),
            // Apps fill the screen already; they only need an answer.
            xdg_toplevel::Request::SetMaximized
            | xdg_toplevel::Request::UnsetMaximized
            | xdg_toplevel::Request::SetFullscreen { .. }
            | xdg_toplevel::Request::UnsetFullscreen => {
                if matches!(
                    st.surfs.get(id).map(|s| &s.role),
                    Some(Role::Window {
                        configured: true,
                        ..
                    })
                ) {
                    st.configure(id);
                }
            }
            _ => {}
        }
    }
    fn destroyed(st: &mut State, _: ClientId, _: &XdgToplevel, id: &ObjectId) {
        st.unrole(id);
    }
}

impl Dispatch<XdgPopup, ObjectId> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &XdgPopup,
        r: xdg_popup::Request,
        id: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        if let xdg_popup::Request::Reposition { positioner, token } = r {
            let p = positioner
                .data::<Mutex<Positioner>>()
                .and_then(|p| p.lock().ok().map(|p| p.clone()))
                .unwrap_or_default();
            let Some(Surf {
                role: Role::Popup {
                    parent: Some(o), ..
                },
                ..
            }) = st.surfs.get(id)
            else {
                return;
            };
            let (new, before, serial) = (st.popup_at(o, &p), st.all_of(id), st.serial);
            if let Some(Surf {
                role: Role::Popup { at, popup, xdg, .. },
                ..
            }) = st.surfs.get_mut(id)
            {
                *at = new;
                popup.repositioned(token);
                popup.configure(new.x, new.y, new.w, new.h);
                xdg.configure(serial);
            }
            let after = st.all_of(id);
            st.damage.extend([before, after]);
        }
    }
    fn destroyed(st: &mut State, _: ClientId, _: &XdgPopup, id: &ObjectId) {
        st.unrole(id);
    }
}

impl Dispatch<ZxdgDecorationManagerV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &ZxdgDecorationManagerV1,
        r: zxdg_decoration_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let zxdg_decoration_manager_v1::Request::GetToplevelDecoration { id, toplevel } = r {
            let on = toplevel.data::<ObjectId>().cloned();
            let d = init.init(id, on.clone());
            d.configure(zxdg_toplevel_decoration_v1::Mode::ServerSide);
            if let Some(s) = on.and_then(|o| st.surfs.get_mut(&o)) {
                (s.spot.deco, s.spot.own_bar) = (Some(d), false);
            }
        }
    }
}
impl Dispatch<ZxdgToplevelDecorationV1, Option<ObjectId>> for State {
    fn request(
        st: &mut State,
        _: &Client,
        d: &ZxdgToplevelDecorationV1,
        r: zxdg_toplevel_decoration_v1::Request,
        on: &Option<ObjectId>,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use zxdg_toplevel_decoration_v1::{Mode, Request};
        let own = match r {
            Request::SetMode { mode } => mode == WEnum::Value(Mode::ClientSide),
            Request::UnsetMode => false,
            _ => return,
        };
        let on = on.as_ref().and_then(|o| Some((o, st.surfs.get_mut(o)?)));
        let Some((id, s)) = on.filter(|_| st.desktop) else {
            // One app at a time has no title bar at all.
            return d.configure(Mode::ServerSide);
        };
        s.spot.own_bar = own;
        if matches!(
            s.role,
            Role::Window {
                configured: true,
                ..
            }
        ) {
            st.configure(id);
        } else {
            d.configure(if own {
                Mode::ClientSide
            } else {
                Mode::ServerSide
            });
        }
    }
    fn destroyed(st: &mut State, _: ClientId, d: &ZxdgToplevelDecorationV1, on: &Option<ObjectId>) {
        if let Some(s) = on.as_ref().and_then(|o| st.surfs.get_mut(o))
            && s.spot.deco.as_ref() == Some(d)
        {
            s.spot.deco = None;
        }
    }
}

// --- text fields ----

impl Dispatch<ZwpTextInputManagerV3, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &ZwpTextInputManagerV3,
        r: zwp_text_input_manager_v3::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let zwp_text_input_manager_v3::Request::GetTextInput { id, .. } = r {
            let res = init.init(id, ());
            if let Some(s) = st
                .focus
                .as_ref()
                .and_then(|f| st.surfs.get(f))
                .filter(|s| s.res.id().same_client_as(&res.id()))
            {
                res.enter(&s.res);
            }
            st.texts.push(TextInput {
                res: Field::V3(res),
                enabled: false,
                wanted: None,
                commits: 0,
                sort: Sort::Plain,
            });
        }
    }
}
impl Dispatch<ZwpTextInputV3, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        res: &ZwpTextInputV3,
        r: zwp_text_input_v3::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        let focused = st
            .focus
            .as_ref()
            .is_some_and(|f| f.same_client_as(&res.id()));
        let Some(t) = st.texts.iter_mut().find(|t| t.res.id() == res.id()) else {
            return;
        };
        match r {
            // Every field says anew what it is.
            zwp_text_input_v3::Request::Enable => (t.wanted, t.sort) = (Some(true), Sort::Plain),
            zwp_text_input_v3::Request::SetContentType { hint, purpose } => {
                t.sort = sort(hint.into(), purpose.into(), 13)
            }
            zwp_text_input_v3::Request::Disable => t.wanted = Some(false),
            zwp_text_input_v3::Request::Commit => {
                t.commits = t.commits.wrapping_add(1);
                if let Some(on) = t.wanted.take() {
                    t.enabled = on;
                    if focused {
                        st.news.extend([News::Sort(t.sort), News::Keys(on)]);
                    }
                }
            }
            _ => {}
        }
    }
    fn destroyed(st: &mut State, _: ClientId, res: &ZwpTextInputV3, _: &()) {
        st.texts.retain(|t| t.res.id() != res.id());
    }
}

impl Dispatch<ZwpTextInputManagerV2, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &ZwpTextInputManagerV2,
        r: zwp_text_input_manager_v2::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let zwp_text_input_manager_v2::Request::GetTextInput { id, .. } = r {
            let res = init.init(id, ());
            if let Some(s) = st
                .focus
                .as_ref()
                .and_then(|f| st.surfs.get(f))
                .filter(|s| s.res.id().same_client_as(&res.id()))
            {
                res.enter(st.serial, &s.res);
            }
            st.texts.push(TextInput {
                res: Field::V2(res),
                enabled: false,
                wanted: None,
                commits: 0,
                sort: Sort::Plain,
            });
        }
    }
}
impl Dispatch<ZwpTextInputV2, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        res: &ZwpTextInputV2,
        r: zwp_text_input_v2::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        use zwp_text_input_v2::{InputPanelVisibility, Request};
        let focused = st
            .focus
            .as_ref()
            .is_some_and(|f| f.same_client_as(&res.id()));
        let Some(t) = st.texts.iter_mut().find(|t| t.res.id() == res.id()) else {
            return;
        };
        let mut keys = |on: bool| {
            if focused {
                st.news.extend([News::Sort(t.sort), News::Keys(on)]);
            }
            let state = if on {
                InputPanelVisibility::Visible
            } else {
                InputPanelVisibility::Hidden
            };
            // Where it is doesn't matter to apps: they get a smaller window instead.
            res.input_panel_state(state, 0, 0, 0, 0);
        };
        match r {
            Request::Enable { .. } => t.enabled = true,
            Request::SetContentType { hint, purpose } => {
                t.sort = sort(hint.into(), purpose.into(), 12)
            }
            Request::Disable { .. } => {
                t.enabled = false;
                keys(false);
            }
            Request::ShowInputPanel => keys(true),
            Request::HideInputPanel => keys(false),
            _ => {}
        }
    }
    fn destroyed(st: &mut State, _: ClientId, res: &ZwpTextInputV2, _: &()) {
        st.texts.retain(|t| t.res.id() != res.id());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn keys() {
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
}
