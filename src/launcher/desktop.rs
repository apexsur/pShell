// SPDX-License-Identifier: AGPL-3.0-or-later
//! Desktop mode: windows, a bar at the top, a dock at the bottom, a mouse and a keyboard.
//!
//! The Wayland server keeps where the windows of other apps are, `pane.rs` has those of our own. This file puts
//! both in one order, finds out what the mouse is on, and says what to do about it. `draw.rs` draws it all onto one
//! layer; `panel.rs` has what opens over that, on a layer of its own.

use super::pane::{LEAST, OWN, Own};
use super::*;

mod draw;
mod fly;
mod panel;
pub(super) use panel::Panel;

/// One window.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Win {
    pub task: u32,
    /// The app of the list that it belongs to, and what it calls itself.
    pub app: String,
    pub class: String,
    pub title: String,
    /// Where the app's own picture is, below its title bar.
    pub rect: Rect,
    /// Where it was before it was made as large as the screen.
    pub free: Rect,
    pub max: bool,
    pub min: bool,
    /// The whole screen, without a frame or bars around it: a film or a game.
    pub full: bool,
    pub front: bool,
    /// It gets a title bar from us. Otherwise the app draws its own.
    pub bar: bool,
    /// The window it was opened from, or 0. It stays above that, and if it is `modal`, that one waits for it.
    pub parent: u32,
    pub modal: bool,
    /// Menus that are open, which may reach out of the window.
    pub menus: Vec<Rect>,
}

/// What the mouse is on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Part {
    #[default]
    Nothing,
    Content(u32),
    Title(u32),
    Close(u32),
    Max(u32),
    Min(u32),
    /// A border or corner: 1 left, 2 right, 4 top, 8 bottom, added together.
    Edge(u32, u8),
    /// A bar, where nothing is on it.
    Bar,
    Start,
    Search,
    /// One of the dock's icons.
    Dock(usize),
    /// The time and date: notifications.
    Notes,
    /// The signs beside it: the control centre.
    Control,
    /// One of the dots for the desktops, in the bar at the top.
    Space(u8),
    /// An icon, or a card, on the desktop itself.
    Icon(usize),
    Card(usize),
    /// Something on the panel that is open, the panel itself, and beside it.
    Panel(usize),
    Inside,
    Outside,
}

/// What the server should do.
#[derive(Clone, Debug, PartialEq)]
pub enum Mouse {
    Raise(u32),
    /// None of its windows is in front.
    Blur,
    Min(u32),
    Max(u32),
    Close(u32),
    Place(u32, Rect),
    /// The same, for a window that gets a part of the desktop: it fills that.
    Tile(u32, Rect),
    /// Open menus close: something else was pressed.
    Menus,
    /// The pointer is over this window at this place on the screen, or over none (0) while a button is down.
    Point(u32, f32, f32),
    /// The pointer is over the shell's own parts.
    Away,
    /// A button of the mouse, by its kernel code, to the app under it.
    Button(u32, bool),
    /// The wheel, in steps down and to the right.
    Wheel(f32, f32),
    /// A finger on the screen, on this window.
    Finger(u32, Touch, i32, f32, f32),
}

/// What to draw of a window of another app.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Show {
    /// Its windows, also while it is minimised.
    Window(u32),
    /// Its open menus.
    Menus(u32),
}

/// How often the dock's glass follows a window that the chip draws. Each time the processor has to wait for the chip.
const GLASS_AGAIN: f64 = 0.1;

pub const LEFT: u32 = 0x110;
pub const RIGHT: u32 = 0x111;

#[derive(Clone, Copy, Debug)]
enum Drag {
    /// How far from the window's corner the mouse took hold.
    Move(u32, i32, i32),
    /// Which edges, the frame as it was, where the mouse was, and the window on the other side of the edge.
    Size(u32, u8, Rect, (i32, i32), Option<(u32, Rect)>),
}

/// A part of the desktop for a window, in fractions of it.
pub(super) type Zone = [f32; 4];
/// How the desktop can be divided: in halves, in two thirds and one, and in quarters.
pub(super) const ZONES: [&[Zone]; 4] = [
    &[[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 1.0]],
    &[[0.0, 0.0, 0.66, 1.0], [0.66, 0.0, 0.34, 1.0]],
    &[[0.0, 0.0, 0.34, 1.0], [0.34, 0.0, 0.66, 1.0]],
    &[
        [0.0, 0.0, 0.5, 0.5],
        [0.5, 0.0, 0.5, 0.5],
        [0.0, 0.5, 0.5, 0.5],
        [0.5, 0.5, 0.5, 0.5],
    ],
];

/// One thing in the dock.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Dock {
    All,
    Tasks,
    Line,
    /// An app and its window, if it has one.
    App(String, Option<u32>),
}

/// A finger on the desktop: which one, on what, since when, and whether it moved.
#[derive(Clone, Copy, Debug)]
struct Finger {
    id: i32,
    from: (f32, f32),
    since: f64,
    /// It rested long enough to be a right button.
    held: bool,
    /// It is on something of the shell's own, not in another app.
    ours: bool,
}

pub(super) struct Desk {
    pub on: bool,
    pub cursor: (f32, f32),
    /// All windows, bottom to top, and those of them that are the server's.
    pub wins: Vec<Win>,
    pub others: Vec<Win>,
    pub own: Vec<Own>,
    order: Vec<u32>,
    /// The desktop that is seen, which one each window is on, and the windows of those one doesn't see.
    pub space: u8,
    spaces: HashMap<u32, u8>,
    pub far: Vec<Win>,
    pub next: u32,
    /// Which window is in front as far as the server knows.
    known: Option<u32>,
    pub loading: bool,
    /// An app that was started and has no window yet, and since when.
    pub starting: Option<(String, f64)>,
    /// The apps that were opened, the last first.
    pub used: Vec<String>,

    hover: Part,
    /// Since when it is on that.
    since: f64,
    pressed: Part,
    drag: Option<Drag>,
    /// Where the window that is dragged would go.
    hint: Option<Zone>,
    /// Windows that were put into a zone: how large they were, and where they are.
    snapped: HashMap<u32, (Rect, Rect)>,
    /// The last click on a title: which, and when.
    clicked: (u32, f64),
    /// The button that is down went to an app of the server's, or to this window of ours.
    forward: bool,
    held: Option<u32>,
    finger: Option<Finger>,

    pub panel: Panel,
    pub view: panel::View,
    /// How far the dock is out of the way: 0 it is there, 1 it isn't.
    away: Spring,
    /// The window that moves by itself, the one that gets a part of the desktop now, and whether that is another one.
    fly: Option<fly::Fly>,
    snaps: Option<u32>,
    hops: bool,

    /// Modifier keys that are down: Ctrl, Alt, the one with the logo; and whether that was all since it went down.
    keys: (bool, bool, bool, bool),
    /// There is no real keyboard.
    pub touch: bool,

    pub dirty: Vec<Rect>,
    /// Everything is drawn again at the next chance.
    pub all: bool,
    /// What is behind the windows has to be drawn again.
    stale: bool,
    /// Each window's frame, drawn once: what it was drawn for, and the picture.
    chrome: HashMap<u32, (String, Surface)>,
    /// The glass of the dock, for what is behind it now.
    glass: Option<Surface>,
    /// What is behind the dock and around it: the lowest rows of the screen, without the dock.
    under: Surface,
    /// The glass under all apps or all windows, from how the desktop looked when they opened.
    page: Option<Surface>,
    /// The window that is left out of the picture, because the chip draws it below that.
    hole: Option<u32>,
    /// It is back in the picture: what lies over that has to look again.
    back: bool,
    /// When the dock's glass last showed what is in that window, and whether there is something newer.
    seen_through: (f64, bool),
    /// The mouse pointer is drawn here, because the display has no layer for it. And which one that is.
    pub mark: bool,
    marked: Option<cursor::Shape>,
    todo: Vec<Mouse>,
}
impl Default for Desk {
    fn default() -> Desk {
        Desk {
            on: false,
            cursor: (0.0, 0.0),
            wins: vec![],
            others: vec![],
            own: vec![],
            order: vec![],
            space: 0,
            spaces: HashMap::new(),
            far: vec![],
            next: 0,
            known: None,
            loading: false,
            starting: None,
            used: vec![],
            hover: Part::Nothing,
            since: 0.0,
            pressed: Part::Nothing,
            drag: None,
            hint: None,
            snapped: HashMap::new(),
            clicked: (0, 0.0),
            forward: false,
            held: None,
            finger: None,
            panel: Panel::None,
            view: Default::default(),
            away: Spring::new(0.0, 18.0, 0.004),
            fly: None,
            snaps: None,
            hops: false,
            keys: (false, false, false, false),
            touch: false,
            dirty: vec![],
            all: false,
            stale: true,
            chrome: HashMap::new(),
            glass: None,
            under: Surface::default(),
            page: None,
            hole: None,
            back: false,
            seen_through: (0.0, false),
            mark: false,
            marked: None,
            todo: vec![],
        }
    }
}

use crate::draw::cursor;

impl Launcher {
    // --- where things are ------------------------------------------------

    pub(super) fn title_bar(&self) -> i32 {
        self.px(38.0)
    }
    /// The bar at the top, unless everything is in the one at the bottom.
    pub(super) fn desk_top(&self) -> i32 {
        if self.desk_low() { 0 } else { self.px(32.0) }
    }
    /// Everything is in one bar at the bottom.
    pub(super) fn desk_low(&self) -> bool {
        self.cfg.str("deskLayout") == "bottom"
    }
    pub(super) fn taskbar(&self) -> i32 {
        self.px(60.0)
    }
    /// Where windows go. Under a dock that makes room, that is all the way down.
    pub fn desk_area(&self) -> Rect {
        let low = if self.cfg.on("dockHides") {
            0
        } else {
            self.taskbar()
        };
        let top = self.desk_top();
        Rect::new(0, top, self.w, self.h - top - low)
    }
    /// How high the title bar is that windows get.
    pub fn desk_bar(&self) -> i32 {
        self.title_bar()
    }
    pub fn desktop(&self) -> bool {
        self.desk.on
    }
    /// Something other than the desktop has the screen.
    pub(super) fn desk_covered(&self) -> bool {
        self.window.is_some() || self.lock.menu || self.locked() || self.edit.on
    }
    /// The mouse acts as a finger: there are no windows to point at, or something lies over them.
    pub fn mouse_taps(&self) -> bool {
        !self.desk.on
            || self.desk_covered()
            || self.shade.open.x > 0.0
            || self.shot_has(self.desk.cursor.0, self.desk.cursor.1)
            || self.keys.up.x > 0.0 && self.desk.cursor.1 >= self.h as f32 - self.keys.up.x
    }
    /// The right button, where there are no menus for it: back, as on Android.
    pub fn mouse_back(&mut self) {
        match self.window.as_ref().map(|w| w.id.starts_with('@')) {
            _ if self.locked() => {}
            _ if self.desk.on && self.shade.open.x > 0.0 => self.shade.open.go(0.0, 0.0),
            Some(false) if self.shade.open.x == 0.0 && !self.recents.on => {
                self.actions.push(Action::Back)
            }
            _ => {
                self.hard_key(1, 1);
                self.hard_key(1, 0);
            }
        }
    }
    /// The wheel over something of the shell's own that scrolls. False when it is for another app.
    pub fn mouse_wheel(&mut self, down: f32) -> bool {
        if self.locked() || self.shade.open.x > 0.0 || self.recents.on || self.lock.menu {
            return true;
        }
        let by = down * self.px(56.0) as f32;
        let on = |r: &mut Roll| {
            let to = r.to.unwrap_or(r.x) + by;
            (r.v, r.to) = (0.0, Some(to.clamp(0.0, r.max)));
        };
        match self.window.as_ref().map(|w| w.id.starts_with('@')) {
            Some(false) => return !self.settled(),
            Some(true) => {
                if let Some(at) = self.host_at() {
                    if !self.host_wheel(at, by) {
                        on(&mut self.hosts.all[at].roll);
                    }
                }
            }
            None if self.opened() => on(&mut self.roll),
            None => {}
        }
        true
    }
    pub fn desk_cursor(&self) -> (f32, f32) {
        self.desk.cursor
    }
    /// The mouse moves by this much without anything under it being looked at.
    pub fn desk_step(&mut self, dx: f32, dy: f32) -> (f32, f32) {
        let (x, y) = self.desk.cursor;
        self.desk.cursor = (
            (x + dx).clamp(0.0, self.w as f32 - 1.0),
            (y + dy).clamp(0.0, self.h as f32 - 1.0),
        );
        self.desk.cursor
    }

    pub fn set_desktop(&mut self, on: bool) {
        if self.desk.on == on {
            return;
        }
        self.home();
        if on {
            self.close_recents();
            self.window_leaves();
            self.window = None;
        } else {
            for t in self.desk.own.iter().map(|o| o.win.task).collect::<Vec<_>>() {
                self.pane_close(t);
            }
            self.desk_shut();
        }
        self.fly_there();
        self.desk.on = on;
        self.desk.cursor = (self.w as f32 / 2.0, self.h as f32 / 2.0);
        self.layers[Id::App as usize].opaque = true;
        self.reload();
        let all = Rect::new(0, 0, self.w, self.h);
        for l in &mut self.layers {
            l.touch(all);
        }
    }

    /// What is behind the windows looks different now.
    pub(super) fn desk_again(&mut self) {
        (self.desk.stale, self.desk.all, self.desk.glass) = (true, true, None);
        self.desk.page = None;
        self.desk.chrome.clear();
        self.desk.marked = None;
        if self.desk.panel != Panel::None {
            self.panel_draw();
        }
    }
    /// How things look has changed, for the windows too.
    pub(super) fn desk_reload(&mut self) {
        if self.desk.on && !self.desk.loading {
            self.panes_reload();
        }
    }

    pub(super) fn frame_of(&self, w: &Win) -> Rect {
        let bar = if w.bar && !w.full {
            self.title_bar()
        } else {
            0
        };
        Rect::new(w.rect.x, w.rect.y - bar, w.rect.w, w.rect.h + bar)
    }
    fn win(&self, task: u32) -> Option<&Win> {
        self.desk.wins.iter().find(|w| w.task == task)
    }
    /// The buttons at the right end of a title bar: 0 closes, 1 minimises, 2 makes it as large as the screen.
    fn button_rect(&self, f: Rect, from_right: i32) -> Rect {
        let w = self.px(40.0);
        Rect::new(
            f.x + f.w - self.px(4.0) - w * (from_right + 1),
            f.y,
            w,
            self.title_bar(),
        )
    }
    /// A window that takes the whole screen, with nothing over it.
    pub(super) fn full_win(&self) -> Option<&Win> {
        self.desk
            .wins
            .iter()
            .rev()
            .find(|w| !w.min)
            .filter(|w| w.full)
    }

    /// Where a window of this size opens: in the middle, a little lower and further right than the one before.
    pub(super) fn desk_first(&self, dp: (f32, f32)) -> Rect {
        let (a, bar) = (self.desk_area(), self.title_bar());
        let low = if self.cfg.on("dockHides") {
            self.taskbar()
        } else {
            0
        };
        let room = (a.w - self.px(24.0), a.h - bar - low - self.px(20.0));
        let (w, h) = (self.px(dp.0).min(room.0), self.px(dp.1).min(room.1));
        let n = (self.desk.wins.iter().filter(|w| !w.min).count() % 7) as i32;
        let step = n * self.px(28.0);
        let x = a.x + (a.w - w) / 2 + step - self.px(40.0);
        let y = a.y + bar + (room.1 - h) / 2 + self.px(10.0) + step - self.px(20.0);
        Rect::new(
            x.clamp(a.x, (a.x + a.w - w).max(a.x)),
            y.clamp(a.y + bar, (a.y + a.h - low - h).max(a.y + bar)),
            w,
            h,
        )
    }

    // --- the dock ----------------------------------------------------------

    /// What is in the dock, from left to right.
    pub(super) fn dock_list(&self) -> Vec<Dock> {
        let mut out = vec![Dock::All, Dock::Tasks];
        let of = |id: &str| {
            let here = self.desk.wins.iter().rev();
            here.chain(self.desk.far.iter().rev())
                .find(|w| same_app(&w.app, id))
                .map(|w| w.task)
        };
        let pinned: Vec<String> = self
            .cfg
            .list("dock")
            .into_iter()
            .filter(|a| self.app(a).is_some())
            .take(12)
            .collect();
        for a in &pinned {
            let t = of(a);
            out.push(Dock::App(a.clone(), t));
        }
        // Then those that are open and have no place of their own, in the order they came.
        let mut wins: Vec<&Win> = self.desk.wins.iter().chain(&self.desk.far).collect();
        wins.sort_by_key(|w| (w.task & (OWN - 1), w.task));
        let mut more: Vec<&str> = vec![];
        for w in wins {
            if !more.contains(&w.app.as_str()) && !pinned.iter().any(|p| same_app(&w.app, p)) {
                more.push(&w.app);
            }
        }
        if !more.is_empty() {
            out.push(Dock::Line);
            out.extend(more.iter().map(|a| Dock::App((*a).into(), of(a))));
        }
        out
    }
    /// Where each of these is.
    pub(super) fn dock_row(&self) -> Vec<(Dock, Rect)> {
        let list = self.dock_list();
        let line = self.px(14.0);
        let lines = list.iter().filter(|d| **d == Dock::Line).count() as i32;
        let icons = list.len() as i32 - lines;
        let (left, right) = self.dock_ends();
        let room = self.w - 2 * left.max(right);
        let cell = ((room - lines * line) / icons.max(1)).clamp(self.px(30.0), self.px(54.0));
        let all = icons * cell + lines * line;
        // In the middle of the screen, unless the right end needs the room.
        let mut x = ((self.w - all) / 2).min(self.w - right - all).max(left);
        let (y, h) = (self.dock_y(), self.taskbar());
        list.into_iter()
            .map(|d| {
                let w = if d == Dock::Line { line } else { cell };
                let r = Rect::new(x, y, w, h);
                x += w;
                (d, r)
            })
            .collect()
    }
    /// How much room the start button and the clock need at the ends.
    fn dock_ends(&self) -> (i32, i32) {
        let left = self.start_rect().w
            + if self.search_wide() {
                self.px(168.0)
            } else {
                0
            };
        let right = if self.desk_low() {
            self.px(236.0)
        } else {
            self.px(12.0)
        };
        (left, right)
    }
    fn search_wide(&self) -> bool {
        self.w >= self.px(1000.0)
    }
    /// The upper edge of the bar at the bottom.
    pub(super) fn dock_y(&self) -> i32 {
        self.h - (self.taskbar() as f32 * (1.0 - self.desk.away.x)).round() as i32
    }
    fn start_rect(&self) -> Rect {
        Rect::new(0, self.dock_y(), self.px(60.0), self.taskbar())
    }
    fn search_rect(&self) -> Rect {
        let s = self.start_rect();
        let h = self.px(36.0);
        Rect::new(
            s.x + s.w,
            s.y + (s.h - h) / 2,
            if self.search_wide() {
                self.px(156.0)
            } else {
                0
            },
            h,
        )
    }
    /// Where the time and the signs are: they open the notifications and the control centre.
    pub(super) fn ends(&self) -> (Rect, Rect) {
        if self.desk_low() {
            let (y, h) = (self.dock_y(), self.taskbar());
            let clock = self.px(112.0);
            let notes = Rect::new(self.w - clock, y, clock, h);
            let w = self.px(116.0);
            (notes, Rect::new(notes.x - w, y, w, h))
        } else {
            let h = self.desk_top();
            let w = self.px(220.0);
            (Rect::new(0, 0, w, h), Rect::new(self.w - w, 0, w, h))
        }
    }

    /// The signs beside the clock are others now.
    pub(super) fn desk_signs_changed(&mut self) {
        if self.desk.on {
            let (a, b) = self.ends();
            self.dirty(a);
            self.dirty(b);
        }
    }

    // --- the desktop itself ------------------------------------------------

    /// The apps and folders on the desktop, in columns from the top left.
    pub(super) fn desk_icons(&self) -> Vec<(String, Rect)> {
        let a = self.desk_area();
        let (w, h) = (self.px(100.0), self.px(98.0));
        let top = a.y + self.px(12.0);
        let rows = ((self.h - self.taskbar() - top) / h).max(1);
        // The cards at the right keep their place.
        let cols = ((self.w - self.px(340.0)) / w).max(1);
        self.cfg
            .list("home")
            .into_iter()
            .filter(|i| self.app(i).is_some() || self.cfg.folder(i).is_some())
            .take((rows * cols) as usize)
            .enumerate()
            .map(|(i, id)| {
                let i = i as i32;
                let (c, r) = (i / rows, i % rows);
                (id, Rect::new(self.px(10.0) + c * w, top + r * h, w, h))
            })
            .collect()
    }
    /// The cards at the right.
    pub(super) fn desk_cards(&self) -> Vec<(widgets::Kind, Rect)> {
        let a = self.desk_area();
        let w = self.px(300.0);
        let mut y = a.y + self.px(16.0);
        let low = self.h - self.taskbar();
        if self.w < self.px(760.0) {
            return vec![];
        }
        self.cfg
            .list("deskCards")
            .iter()
            .filter_map(|k| widgets::Kind::named(k))
            .map_while(|k| {
                let h = self.px(match k {
                    widgets::Kind::Clock => 132.0,
                    k if k.square() => 156.0,
                    widgets::Kind::Agenda | widgets::Kind::Tasks => 156.0,
                    _ => 84.0,
                });
                let r = Rect::new(self.w - w - self.px(20.0), y, w, h);
                y += h + self.px(12.0);
                (y < low).then_some((k, r))
            })
            .collect()
    }

    /// What is at this place, the top window first.
    pub fn desk_part(&self, x: f32, y: f32) -> Part {
        let full = self.full_win().map(|w| w.task);
        if self.desk.panel != Panel::None {
            return self.panel_part(x, y);
        }
        if let Some(t) = full {
            return Part::Content(t);
        }
        let on_bar = |r: Rect| r.has(x, y);
        let (notes, control) = self.ends();
        let bars = y < self.desk_top() as f32 || y >= self.dock_y() as f32;
        // A menu may reach over a bar.
        if let Some(w) = self.desk.wins.iter().rev().find(|w| !w.min)
            && w.menus.iter().any(|m| m.has(x, y))
        {
            return Part::Content(w.task);
        }
        if bars {
            return if let Some(i) = self.space_dots().iter().position(|r| on_bar(*r)) {
                Part::Space(i as u8)
            } else if on_bar(notes) {
                Part::Notes
            } else if on_bar(control) {
                Part::Control
            } else if on_bar(self.start_rect()) {
                Part::Start
            } else if on_bar(self.search_rect()) {
                Part::Search
            } else {
                self.dock_row()
                    .iter()
                    .position(|(d, r)| *d != Dock::Line && r.has(x, y))
                    .map_or(Part::Bar, Part::Dock)
            };
        }
        let grip = self.px(6.0);
        for w in self.desk.wins.iter().rev().filter(|w| !w.min) {
            let f = self.frame_of(w);
            let wide = Rect::new(f.x - grip, f.y - grip, f.w + 2 * grip, f.h + 2 * grip);
            if !wide.has(x, y) {
                continue;
            }
            if w.bar && f.has(x, y) {
                for (i, part) in [Part::Close(w.task), Part::Min(w.task), Part::Max(w.task)]
                    .into_iter()
                    .enumerate()
                {
                    if self.button_rect(f, i as i32).has(x, y) {
                        return part;
                    }
                }
            }
            if !w.max {
                // Outside of the frame, and a hair inside: more would be the app's own.
                let (xi, yi, near) = (x as i32, y as i32, self.px(2.0));
                let edges = (xi < f.x + near) as u8
                    | ((xi >= f.x + f.w - near) as u8) << 1
                    | ((yi < f.y + near) as u8) << 2
                    | ((yi >= f.y + f.h - near) as u8) << 3;
                if edges != 0 {
                    return Part::Edge(w.task, self.near_corner(f, xi, yi, edges));
                }
            }
            return if y < w.rect.y as f32 {
                Part::Title(w.task)
            } else {
                Part::Content(w.task)
            };
        }
        if let Some(i) = self.desk_cards().iter().position(|c| c.1.has(x, y)) {
            return Part::Card(i);
        }
        let icon = |r: &Rect| {
            let m = self.px(8.0);
            Rect::new(r.x + m, r.y, r.w - 2 * m, r.h - m).has(x, y)
        };
        (self.desk_icons().iter())
            .position(|(_, r)| icon(r))
            .map_or(Part::Nothing, Part::Icon)
    }
    /// Close to a corner, an edge is that corner.
    fn near_corner(&self, f: Rect, x: i32, y: i32, edges: u8) -> u8 {
        let c = self.px(18.0);
        let mut e = edges;
        if edges & 3 != 0 {
            e |= ((y < f.y + c) as u8) << 2 | ((y >= f.y + f.h - c) as u8) << 3;
        }
        if edges & 12 != 0 {
            e |= (x < f.x + c) as u8 | ((x >= f.x + f.w - c) as u8) << 1;
        }
        e
    }

    /// What has to be drawn again when the mouse comes to a part or leaves it.
    fn part_rect(&self, p: Part) -> Rect {
        let none = Rect::default();
        match p {
            Part::Close(t) | Part::Max(t) | Part::Min(t) => self.win(t).map_or(none, |w| {
                let f = self.frame_of(w);
                Rect::new(f.x, f.y, f.w, self.title_bar())
            }),
            Part::Start => self.start_rect(),
            Part::Search => self.search_rect(),
            Part::Notes => self.ends().0,
            Part::Control => self.ends().1,
            Part::Space(_) => Rect::new(0, 0, self.w, self.desk_top()),
            // The name shows above it.
            Part::Dock(i) => self.dock_row().get(i).map_or(none, |(_, r)| {
                let m = self.px(90.0);
                Rect::new(
                    r.x - m,
                    r.y - self.px(44.0),
                    r.w + 2 * m,
                    r.h + self.px(44.0),
                )
            }),
            Part::Icon(i) => self.desk_icons().get(i).map_or(none, |i| i.1),
            _ => none,
        }
    }

    pub(super) fn dirty(&mut self, r: Rect) {
        let r = r.clip(&Rect::new(0, 0, self.w, self.h));
        if !r.empty() {
            self.desk.dirty.push(r);
        }
    }
    /// A window with its shadow.
    fn dirty_win(&mut self, w: &Win) {
        let (f, m) = (self.frame_of(w), self.px(draw::SHADOW));
        self.dirty(Rect::new(f.x - m, f.y - m, f.w + 2 * m, f.h + 2 * m));
        for m in &w.menus {
            self.dirty(*m);
        }
    }

    // --- the windows ---------------------------------------------------------

    /// The server's windows have changed.
    pub fn desk_windows(&mut self, mut wins: Vec<Win>) {
        for w in &mut wins {
            // What it calls itself says more than who started it: a terminal starts many.
            if self.app(&w.class).is_some() {
                w.app = w.class.clone();
            }
            if w.title.is_empty() {
                w.title = match self.label(&w.app) {
                    n if n.is_empty() => w.class.clone(),
                    n => n,
                };
            }
        }
        if wins == self.desk.others {
            return;
        }
        // One that is new, or that the server brought forward itself, comes to the front.
        let front = wins.iter().find(|w| w.front).map(|w| w.task);
        for w in &wins {
            if !self.desk.others.iter().any(|o| o.task == w.task) {
                self.desk.order.retain(|t| *t != w.task);
                self.desk.order.push(w.task);
                let app = w.app.clone();
                self.desk_used(&app);
                self.desk.starting = None;
            }
        }
        if front.is_some() && front != self.desk.known {
            let t = front.unwrap_or(0);
            self.desk.order.retain(|o| *o != t);
            self.desk.order.push(t);
            // An app that comes forward by itself is shown, wherever it is. One that was in front before has only
            // not heard yet that its desktop was left.
            let was = self.desk.others.iter().any(|o| o.task == t && o.front);
            if let Some(n) = self.desk.spaces.get(&t).filter(|_| !was) {
                self.desk.space = *n;
            }
        }
        self.desk.known = front;
        self.desk.others = wins;
        self.desk_merge();
    }

    /// Puts all windows in one order, and has drawn again what that changes.
    pub(super) fn desk_merge(&mut self) {
        let area = self.desk_area();
        let bar = self.title_bar();
        for o in &mut self.desk.own {
            if o.win.max {
                o.win.rect = Rect::new(area.x, area.y + bar, area.w, area.h - bar);
            }
        }
        let mut wins: Vec<Win> = vec![];
        for t in &self.desk.order {
            let own = self.desk.own.iter().find(|o| o.win.task == *t && !o.gone);
            let w = own
                .map(|o| &o.win)
                .or_else(|| self.desk.others.iter().find(|w| w.task == *t));
            wins.extend(w.cloned());
        }
        self.desk
            .order
            .retain(|t| wins.iter().any(|w| w.task == *t));
        // Those of the other desktops wait. What a window opens is where that is.
        let last = self.spaces() - 1;
        self.desk.space = self.desk.space.min(last);
        let (space, spaces) = (self.desk.space, &mut self.desk.spaces);
        spaces.retain(|t, _| wins.iter().any(|w| w.task == *t));
        for w in &wins {
            let new = spaces.get(&w.parent).copied().unwrap_or(space);
            let of = spaces.entry(w.task).or_insert(new);
            *of = (*of).min(last);
        }
        let at = |w: &Win| spaces.get(&w.parent).or(spaces.get(&w.task)).copied();
        let (mut wins, far): (Vec<Win>, Vec<Win>) =
            wins.into_iter().partition(|w| at(w) == Some(space));
        let others = std::mem::replace(&mut self.desk.far, far);
        if others.len() != self.desk.far.len() {
            // The dock and the dots show them too.
            self.dirty(Rect::new(0, 0, self.w, self.desk_top()));
            self.dirty(Rect::new(
                0,
                self.h - self.taskbar(),
                self.w,
                self.taskbar(),
            ));
        }
        let mut top = wins.iter().rev().find(|w| !w.min).map(|w| w.task);
        // A question goes before the window that asks it.
        for _ in 0..4 {
            let asks = |w: &&Win| w.modal && !w.min && Some(w.parent) == top;
            match wins.iter().rev().find(asks) {
                Some(w) => top = Some(w.task),
                None => break,
            }
        }
        family(&mut wins);
        for w in &mut wins {
            w.front = Some(w.task) == top;
        }
        // The server hears which one is in front, or that none of its own is.
        let theirs = top.filter(|t| *t < OWN);
        if self.desk.known != theirs {
            self.desk.known = theirs;
            self.desk
                .todo
                .push(theirs.map_or(Mouse::Blur, Mouse::Raise));
        }
        if wins == self.desk.wins {
            return;
        }
        let old = std::mem::replace(&mut self.desk.wins, wins);
        self.fly_starts(&old);
        let new = self.desk.wins.clone();
        let order = |l: &[Win]| l.iter().map(|w| (w.task, w.min)).collect::<Vec<_>>();
        let moved = order(&old) != order(&new);
        for w in old.iter().chain(&new) {
            let same = old.iter().any(|o| o == w) && new.iter().any(|n| n == w);
            if !same || moved {
                self.dirty_win(w);
            }
        }
        if moved {
            let bar = Rect::new(0, self.h - self.taskbar(), self.w, self.taskbar());
            self.dirty(bar);
            let front = self.desk_front().filter(|t| *t >= OWN);
            if front.is_none() {
                self.hide_app_keys();
            }
        }
        if old.iter().any(|w| w.full) != new.iter().any(|w| w.full) {
            self.desk.all = true;
        }
        self.desk.snapped.retain(|t, _| self.desk.order.contains(t));
        if self.desk.panel == Panel::Tasks && moved {
            self.panel_stale();
        }
    }

    /// The window in front, which gets the keys.
    pub(super) fn desk_front(&self) -> Option<u32> {
        self.desk.wins.iter().find(|w| w.front).map(|w| w.task)
    }
    /// What the server should do, for whatever was decided since.
    pub fn desk_orders(&mut self) -> Vec<Mouse> {
        std::mem::take(&mut self.desk.todo)
    }

    /// How many desktops there are.
    pub(super) fn spaces(&self) -> u8 {
        self.cfg.int("deskSpaces", 1, 6) as u8
    }
    /// How many windows are on one of them.
    pub(super) fn space_holds(&self, n: u8) -> usize {
        let all = self.desk.wins.iter().chain(&self.desk.far);
        all.filter(|w| w.parent == 0 && self.desk.spaces.get(&w.task) == Some(&n))
            .count()
    }
    /// Another desktop, with its own windows.
    pub(super) fn desk_go(&mut self, n: u8) {
        if n >= self.spaces() || n == self.desk.space {
            return;
        }
        (self.desk.drag, self.desk.hint, self.desk.finger) = (None, None, None);
        self.desk.space = n;
        self.desk.view.put_away.clear();
        (self.desk.all, self.desk.hops) = (true, true);
        self.desk_merge();
    }
    /// Puts a window on another desktop, with what it opened.
    pub(super) fn desk_send(&mut self, task: u32, n: u8) {
        if n < self.spaces() {
            self.desk.spaces.insert(task, n);
            self.desk_merge();
        }
    }
    /// The dots for them, in the middle of the bar at the top.
    pub(super) fn space_dots(&self) -> Vec<Rect> {
        let (n, h, w) = (self.spaces() as i32, self.desk_top(), self.px(20.0));
        if n < 2 || h == 0 || self.w < self.px(640.0) {
            return vec![];
        }
        let x = (self.w - n * w) / 2;
        (0..n).map(|i| Rect::new(x + i * w, 0, w, h)).collect()
    }

    pub(super) fn desk_raise(&mut self, task: u32) {
        if let Some(n) = self.desk.spaces.get(&task).copied() {
            self.desk_go(n);
        }
        self.desk.order.retain(|t| *t != task);
        self.desk.order.push(task);
        if let Some(o) = self.own_mut(task) {
            o.win.min = false;
        } else {
            if let Some(w) = self.desk.others.iter_mut().find(|w| w.task == task) {
                w.min = false;
            }
        }
        self.desk_merge();
    }
    fn own_mut(&mut self, task: u32) -> Option<&mut Own> {
        self.desk.own.iter_mut().find(|o| o.win.task == task)
    }
    pub(super) fn desk_min(&mut self, task: u32) {
        match self.own_mut(task) {
            Some(o) => o.win.min = true,
            None => {
                self.desk.todo.push(Mouse::Min(task));
                if self.desk.known == Some(task) {
                    self.desk.known = None;
                }
                if let Some(w) = self.desk.others.iter_mut().find(|w| w.task == task) {
                    w.min = true;
                }
            }
        }
        self.desk_merge();
    }
    pub(super) fn desk_max(&mut self, task: u32) {
        match self.own_mut(task) {
            Some(o) => {
                let w = &mut o.win;
                w.max ^= true;
                if w.max {
                    w.free = w.rect;
                } else {
                    w.rect = w.free;
                }
            }
            None => self.desk.todo.push(Mouse::Max(task)),
        }
        self.desk.snapped.remove(&task);
        self.desk_merge();
    }
    pub(super) fn desk_close(&mut self, task: u32) {
        if task >= OWN {
            self.pane_close(task);
        } else {
            self.desk.todo.push(Mouse::Close(task));
        }
    }
    /// Closes a window of ours for good: the next one comes forward.
    pub(super) fn desk_gone(&mut self, task: u32) {
        self.desk.order.retain(|t| *t != task);
        if self.desk.held == Some(task) {
            self.desk.held = None;
        }
        self.desk_merge();
    }
    /// A window's own place, below its title bar.
    /// `tiled`: it is a part of the desktop.
    pub(super) fn desk_place(&mut self, task: u32, r: Rect, tiled: bool) {
        match self.own_mut(task) {
            Some(o) => (o.win.rect, o.win.max) = (r, false),
            None => {
                self.desk.todo.push(if tiled {
                    Mouse::Tile(task, r)
                } else {
                    Mouse::Place(task, r)
                });
                if let Some(w) = self.desk.others.iter_mut().find(|w| w.task == task) {
                    (w.rect, w.max) = (r, false);
                }
            }
        }
        self.desk_merge();
    }

    /// The frame of a window in this part of the desktop.
    pub(super) fn zone_rect(&self, z: Zone) -> Rect {
        let a = self.desk_area();
        let at = |v: f32, n: i32| (v * n as f32).round() as i32;
        let (x, y) = (at(z[0], a.w), at(z[1], a.h));
        let (r, b) = (at(z[0] + z[2], a.w), at(z[1] + z[3], a.h));
        Rect::new(a.x + x, a.y + y, r - x, b - y)
    }
    pub(super) fn desk_snap(&mut self, task: u32, z: Zone) {
        let Some(w) = self.win(task).cloned() else {
            return;
        };
        let free = match self.desk.snapped.get(&task) {
            Some((free, now)) if *now == w.rect => *free,
            _ if w.max => w.free,
            _ => w.rect,
        };
        let mut r = self.zone_rect(z);
        if w.bar {
            r.y += self.title_bar();
            r.h -= self.title_bar();
        }
        self.desk_raise(task);
        self.desk.snaps = Some(task);
        self.desk_place(task, r, true);
        self.desk.snaps = None;
        self.desk.snapped.insert(task, (free, r));
    }

    // --- the mouse -------------------------------------------------------------

    /// The mouse moved by this much (a real mouse), or went to this place (a finger or a virtual machine's).
    pub fn desk_moved_by(&mut self, dx: f32, dy: f32) -> Vec<Mouse> {
        let (x, y) = self.desk.cursor;
        self.desk_move(
            (x + dx).clamp(0.0, self.w as f32 - 1.0),
            (y + dy).clamp(0.0, self.h as f32 - 1.0),
        )
    }

    pub fn desk_move(&mut self, x: f32, y: f32) -> Vec<Mouse> {
        self.desk.cursor = (x, y);
        if let Some(t) = self.desk.held {
            self.pane_finger(t, Touch::Move, x, y);
            return self.desk_orders();
        }
        if let Some(d) = self.desk.drag {
            self.dragged(d, x, y);
            return self.desk_orders();
        }
        let p = self.desk_part(x, y);
        let theirs = match p {
            Part::Content(t) if t < OWN => t,
            _ => 0,
        };
        if self.desk.forward {
            // Until it is let go, everything is for the app where that began.
            self.desk.todo.push(Mouse::Point(theirs, x, y));
            return self.desk_orders();
        }
        if p != self.desk.hover {
            self.hovers(p);
        }
        self.desk.todo.push(if theirs != 0 {
            Mouse::Point(theirs, x, y)
        } else {
            Mouse::Away
        });
        self.desk_orders()
    }
    fn hovers(&mut self, p: Part) {
        let was = std::mem::replace(&mut self.desk.hover, p);
        self.desk.since = self.clock;
        for r in [self.part_rect(was), self.part_rect(p)] {
            self.dirty(r);
        }
        if matches!(was, Part::Panel(_)) || matches!(p, Part::Panel(_)) {
            self.panel_hover();
        }
    }

    fn dragged(&mut self, d: Drag, x: f32, y: f32) {
        // It is not the first half of a double click.
        self.desk.clicked = (0, 0.0);
        let area = self.desk_area();
        let bar = self.title_bar();
        match d {
            Drag::Move(t, ox, oy) => {
                let Some(w) = self.win(t).cloned() else {
                    return;
                };
                // One that fills the screen or a part of it gets its own size back, under the mouse.
                let snapped = self.desk.snapped.get(&t).filter(|s| s.1 == w.rect);
                let free = snapped.map(|s| s.0).or_else(|| w.max.then_some(w.free));
                if let Some(free) = free.filter(|f| !f.empty()) {
                    let part = (ox as f32 / w.rect.w.max(1) as f32).clamp(0.0, 1.0);
                    let nx = (free.w as f32 * part) as i32;
                    self.desk.snapped.remove(&t);
                    self.desk.drag = Some(Drag::Move(t, nx, oy));
                    let r = Rect::new(x as i32 - nx, y as i32 - oy, free.w, free.h);
                    return self.desk_place(t, r, false);
                }
                let nx = (x as i32 - ox).clamp(self.px(80.0) - w.rect.w, area.w - self.px(80.0));
                let top = if w.bar { bar } else { 0 };
                let ny =
                    (y as i32 - oy).clamp(area.y + top, self.h - self.taskbar() - self.px(8.0));
                self.desk_place(t, Rect::new(nx, ny, w.rect.w, w.rect.h), false);
                let hint = self.zone_at(x, y);
                if hint != self.desk.hint {
                    self.desk.hint = hint;
                    self.desk.all = true;
                }
            }
            Drag::Size(t, edges, from, at, other) => {
                let own = t >= OWN;
                let min = if own {
                    (self.px(LEAST.0), self.px(LEAST.1) + bar)
                } else {
                    (self.px(200.0), self.px(120.0))
                };
                let (dx, dy) = (x as i32 - at.0, y as i32 - at.1);
                let (mut l, mut r) = (from.x, from.x + from.w);
                let (mut top, mut b) = (from.y, from.y + from.h);
                if edges & 1 != 0 {
                    l = (from.x + dx).min(r - min.0);
                }
                if edges & 2 != 0 {
                    r = (r + dx).max(l + min.0);
                }
                if edges & 4 != 0 {
                    top = (from.y + dy).max(area.y).min(b - min.1);
                }
                if edges & 8 != 0 {
                    b = (b + dy).min(area.y + area.h).max(top + min.1);
                }
                let Some(w) = self.win(t).cloned() else {
                    return;
                };
                // The one on the other side of the edge makes room, down to a size it can have.
                if let Some((o, f)) = other {
                    let least = self.px(LEAST.0);
                    let (ol, or) = if edges & 2 != 0 {
                        r = r.min(f.x + f.w - least);
                        (r, f.x + f.w)
                    } else {
                        l = l.max(f.x + least);
                        (f.x, l)
                    };
                    if let Some(ow) = self.win(o).cloned() {
                        let now = Rect::new(ol, ow.rect.y, or - ol, ow.rect.h);
                        self.keep_snapped(o, now);
                        self.desk_place(o, now, true);
                    }
                }
                // What a window is told is the app's own place, below the title bar.
                let h = if w.bar { bar } else { 0 };
                let now = Rect::new(l, top + h, r - l, b - top - h);
                if other.is_some() {
                    self.keep_snapped(t, now);
                }
                self.desk_place(t, now, other.is_some());
            }
        }
    }
    fn keep_snapped(&mut self, t: u32, now: Rect) {
        if let Some(s) = self.desk.snapped.get_mut(&t) {
            s.1 = now;
        }
    }
    /// Where a window that is dragged here goes when it is let go: a half, a quarter or all of the desktop.
    fn zone_at(&self, x: f32, y: f32) -> Option<Zone> {
        let (a, near) = (self.desk_area(), self.px(3.0) as f32);
        let (left, right) = (x <= near, x >= self.w as f32 - 1.0 - near);
        let (up, low) = (y < (a.y + a.h / 5) as f32, y > (a.y + a.h * 4 / 5) as f32);
        let x0 = if right { 0.5 } else { 0.0 };
        match (left || right, up, low) {
            (true, true, _) => Some([x0, 0.0, 0.5, 0.5]),
            (true, _, true) => Some([x0, 0.5, 0.5, 0.5]),
            (true, ..) => Some([x0, 0.0, 0.5, 1.0]),
            _ if y <= a.y as f32 + near => Some([0.0, 0.0, 1.0, 1.0]),
            _ => None,
        }
    }

    pub fn desk_button(&mut self, code: u32, down: bool) -> Vec<Mouse> {
        let (x, y) = self.desk.cursor;
        if code == LEFT
            && (if down {
                self.popped().is_some_and(|r| r.has(x, y))
            } else {
                self.pop.from.is_some()
            })
        {
            self.pop_touch(if down { Touch::Down } else { Touch::Up }, x, y);
            return self.desk_orders();
        }
        if down {
            // A finger has no way to it: it is there at once.
            let p = self.desk_part(x, y);
            if p != self.desk.hover {
                self.hovers(p);
            }
            self.press_at(code, p, x, y);
        } else {
            self.lift_at(code, x, y);
        }
        self.desk_orders()
    }

    fn press_at(&mut self, code: u32, p: Part, x: f32, y: f32) {
        // Whatever is pressed, the key with the logo was not alone.
        self.desk.keys.3 = false;
        self.fly_there();
        if !matches!(p, Part::Content(t) if t < OWN) {
            self.desk.todo.push(Mouse::Menus);
        }
        if p == Part::Outside {
            // Beside a panel: it closes, and nothing else happens.
            self.desk.pressed = Part::Nothing;
            return self.desk_shut();
        }
        if code == RIGHT && !matches!(p, Part::Content(_) | Part::Inside) {
            return self.context(p, x, y);
        }
        if let Part::Content(t) = p {
            if self.desk_front() != Some(t) {
                self.desk_raise(t);
            }
            if t >= OWN {
                match code {
                    LEFT => {
                        self.desk.held = Some(t);
                        self.pane_finger(t, Touch::Down, x, y);
                    }
                    RIGHT => {
                        let r = self.win(t).map(|w| w.rect).unwrap_or_default();
                        self.pane_menu(t, x - r.x as f32, y - r.y as f32);
                    }
                    // The button at the side of a mouse goes back.
                    0x113 | 0x116 => drop(self.in_pane(t, |l| {
                        l.hard_key(1, 1);
                        l.hard_key(1, 0);
                    })),
                    _ => {}
                }
            } else {
                self.desk.forward = true;
                self.desk.todo.push(Mouse::Point(t, x, y));
                self.desk.todo.push(Mouse::Button(code, true));
            }
            return;
        }
        if code != LEFT {
            return;
        }
        self.desk.pressed = p;
        match p {
            Part::Title(t) => {
                self.desk_raise(t);
                let (last, when) = std::mem::replace(&mut self.desk.clicked, (t, self.clock));
                if last == t && self.clock - when < 0.4 {
                    self.desk.clicked = (0, 0.0);
                    return self.desk_max(t);
                }
                self.desk_carry(t);
            }
            Part::Edge(t, e) => {
                self.desk_raise(t);
                self.desk_stretch(t, e);
            }
            _ => {}
        }
        self.dirty(self.part_rect(p));
    }

    /// The mouse takes hold of a window. Apps that draw their own title bar ask for this too.
    pub fn desk_carry(&mut self, t: u32) {
        let (x, y) = self.desk.cursor;
        if let Some(w) = self.win(t) {
            let at = Drag::Move(t, x as i32 - w.rect.x, y as i32 - w.rect.y);
            self.desk.drag = Some(at);
            self.desk.forward = false;
        }
    }
    /// The mouse takes hold of a window's edges.
    pub fn desk_stretch(&mut self, t: u32, e: u8) {
        let (x, y) = self.desk.cursor;
        let Some(w) = self.win(t).cloned() else {
            return;
        };
        // The frame's top is where the title bar starts, so sizing keeps the content's place.
        let f = self.frame_of(&w);
        // Two that share the desktop share the edge between them.
        let snapped = |t: u32, r: Rect| self.desk.snapped.get(&t).is_some_and(|s| s.1 == r);
        let near = self.px(3.0);
        let other = (snapped(t, w.rect) && matches!(e, 1 | 2))
            .then(|| {
                self.desk.wins.iter().rev().find_map(|o| {
                    let g = self.frame_of(o);
                    let touch = if e == 2 {
                        g.x - (f.x + f.w)
                    } else {
                        f.x - (g.x + g.w)
                    };
                    let beside = touch.abs() <= near && (g.y, g.h) == (f.y, f.h);
                    (o.task != t && !o.min && beside && snapped(o.task, o.rect))
                        .then_some((o.task, g))
                })
            })
            .flatten();
        self.desk.drag = Some(Drag::Size(t, e, f, (x as i32, y as i32), other));
        self.desk.forward = false;
    }

    fn lift_at(&mut self, code: u32, x: f32, y: f32) {
        if let Some(t) = self.desk.held.filter(|_| code == LEFT) {
            self.desk.held = None;
            return self.pane_finger(t, Touch::Up, x, y);
        }
        if std::mem::take(&mut self.desk.forward) {
            self.desk.todo.push(Mouse::Button(code, false));
        }
        if code != LEFT {
            return;
        }
        let drag = self.desk.drag.take();
        if let Some(z) = self.desk.hint.take() {
            self.desk.all = true;
            if let Some(Drag::Move(t, ..)) = drag {
                if z[2] == 1.0 {
                    return self.desk_max(t);
                }
                return self.desk_snap(t, z);
            }
        }
        let p = self.desk_part(x, y);
        let was = std::mem::take(&mut self.desk.pressed);
        if drag.is_some() || was != p {
            return;
        }
        match p {
            Part::Close(t) => self.desk_close(t),
            Part::Max(t) => self.desk_max(t),
            Part::Min(t) => self.desk_min(t),
            Part::Start => self.desk_show(Panel::Start),
            Part::Search => self.desk_show(Panel::All),
            Part::Notes => self.desk_shade(shade::Side::Notes),
            Part::Control => self.desk_shade(shade::Side::Controls),
            Part::Space(n) => self.desk_go(n),
            Part::Dock(i) => self.dock_press(i),
            Part::Icon(i) => {
                if let Some((id, r)) = self.desk_icons().get(i).cloned() {
                    if self.cfg.folder(&id).is_some() {
                        self.desk.view.folder = (id, r);
                        self.desk_show(Panel::Folder);
                    } else {
                        self.desk_open(&id, "");
                    }
                }
            }
            Part::Card(i) => {
                if let Some((k, r)) = self.desk_cards().get(i).copied() {
                    self.down = (x, y);
                    self.open_kind(k, r, y);
                }
            }
            Part::Panel(i) => self.panel_press(i),
            _ => {}
        }
        self.dirty(self.part_rect(p));
    }

    fn dock_press(&mut self, i: usize) {
        let Some((d, _)) = self.dock_row().get(i).cloned() else {
            return;
        };
        match d {
            Dock::All => self.desk_show(Panel::All),
            Dock::Tasks => self.desk_show(Panel::Tasks),
            Dock::App(id, None) => self.desk_open(&id, ""),
            // The one in front makes room, any other comes forward. An app with several shows one after another.
            Dock::App(id, Some(t)) if self.front_is(&id) => {
                let next = |w: &&Win| same_app(&w.app, &id) && !w.min && w.parent == 0;
                match self.desk.wins.iter().find(next).map(|w| w.task) {
                    Some(low) if self.desk_front() != Some(low) && low != t => self.desk_raise(low),
                    _ => self.desk_min(t),
                }
            }
            Dock::App(_, Some(t)) => self.desk_raise(t),
            Dock::Line => {}
        }
    }

    /// Whether the window in front is of this app.
    pub(super) fn front_is(&self, id: &str) -> bool {
        let front = self.desk.wins.iter().find(|w| w.front);
        front.is_some_and(|w| same_app(&w.app, id))
    }

    /// The right button on something of the desktop's own.
    fn context(&mut self, p: Part, x: f32, y: f32) {
        let rows = match p {
            Part::Title(t) | Part::Close(t) | Part::Min(t) | Part::Max(t) => {
                self.desk_raise(t);
                self.window_rows(t)
            }
            Part::Dock(i) => match self.dock_row().get(i).map(|d| d.0.clone()) {
                Some(Dock::App(id, t)) => self.dock_rows(&id, t),
                _ => return,
            },
            Part::Icon(i) => match self.desk_icons().get(i) {
                Some((id, _)) => self.icon_rows(&id.clone()),
                None => return,
            },
            // An app in the start menu or among all apps.
            Part::Panel(i) => match self.desk.view.hits.get(i) {
                Some((_, panel::Tap::Open(id))) => self.app_rows(&id.clone()),
                _ => return,
            },
            Part::Bar | Part::Start => self.bar_rows(),
            Part::Nothing | Part::Card(_) => self.desktop_rows(),
            _ => return,
        };
        self.desk_menu(rows, x, y);
    }

    /// A finger or button on one of our own windows, at a place of the screen.
    fn pane_finger(&mut self, task: u32, what: Touch, x: f32, y: f32) {
        let Some(r) = self.win(task).map(|w| w.rect) else {
            return;
        };
        let t = self.clock;
        self.in_pane(task, |l| {
            l.finger(what, 0, x - r.x as f32, y - r.y as f32, t)
        });
    }

    /// The wheel: over an app it goes to the app, over a panel it scrolls that.
    pub fn desk_wheel(&mut self, down: f32, right: f32) -> Vec<Mouse> {
        let (x, y) = self.desk.cursor;
        match self.desk_part(x, y) {
            Part::Panel(_) | Part::Inside => self.panel_wheel(down),
            Part::Content(t) if t >= OWN => {
                let r = self.win(t).map(|w| w.rect).unwrap_or_default();
                self.in_pane(t, |l| {
                    l.desk.cursor = (x - r.x as f32, y - r.y as f32);
                    l.mouse_wheel(down)
                });
            }
            Part::Content(_) => self.desk.todo.push(Mouse::Wheel(down, right)),
            // Louder and quieter, where the volume shows.
            Part::Control if down != 0.0 => {
                let t = self.clock;
                self.volume_button(if down > 0.0 { -1 } else { 1 }, t);
                self.volume_button(0, t);
            }
            _ => {}
        }
        self.desk_orders()
    }

    /// A finger on a screen with windows. It is a mouse with one button that also rests, for the other button;
    /// and other apps get it as the finger that it is.
    pub fn desk_finger(&mut self, what: Touch, id: i32, x: f32, y: f32) -> Vec<Mouse> {
        let on = match self.desk_part(x, y) {
            Part::Content(t) if t < OWN => t,
            _ => 0,
        };
        let theirs = Mouse::Finger(on, what, id, x, y);
        match what {
            Touch::Down => {
                self.fly_there();
                let mut out = vec![];
                if self.desk.finger.is_none() {
                    self.desk.finger = Some(Finger {
                        id,
                        from: (x, y),
                        since: self.clock,
                        held: false,
                        ours: on == 0,
                    });
                    self.desk.cursor = (x, y);
                    if on != 0 {
                        if self.desk_front() != Some(on) {
                            self.desk_raise(on);
                        }
                        self.desk.todo.push(theirs);
                        return self.desk_orders();
                    }
                    out = self.desk_move(x, y);
                    out.extend(self.desk_button(LEFT, true));
                } else if on != 0 {
                    out.push(theirs);
                }
                out
            }
            _ if self.desk.finger.is_none_or(|f| f.id != id) => {
                vec![theirs]
            }
            _ => {
                // What began in an app is the app's, until that asks for its window to be moved.
                let busy = self.desk.finger.is_some_and(|f| f.ours) || self.desk.drag.is_some();
                let held = self.desk.finger.is_some_and(|f| f.held);
                if what != Touch::Move {
                    self.desk.finger = None;
                }
                if held {
                    return vec![];
                }
                if !busy {
                    return vec![theirs];
                }
                let mut out = self.desk_move(x, y);
                if what != Touch::Move {
                    out.extend(self.desk_button(LEFT, false));
                    // It is nowhere now.
                    if self.desk.hover != Part::Nothing {
                        self.hovers(Part::Nothing);
                    }
                }
                out
            }
        }
    }

    // --- the keyboard ------------------------------------------------------------

    /// A text field of another app wants the keyboard of the screen, or no longer.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn desk_wants_keys(&mut self, on: bool) {
        if on && self.desk.touch {
            self.show_keys(Typing::App);
        } else if !on && self.desk_front().is_none_or(|t| t < OWN) {
            self.hide_app_keys();
        }
    }
    /// Whether there is a keyboard with keys. Without one, that of the screen comes up for text fields.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn desk_keyboard(&mut self, there: bool) {
        let was = std::mem::replace(&mut self.desk.touch, !there);
        if was == there && self.cfg.str("kbdShow") == "auto" {
            self.keys_again();
        }
    }

    /// A key of a real keyboard, while the desktop is what is on the screen.
    pub(super) fn desk_key(&mut self, code: u16, v: i32) {
        const ESC: u16 = 1;
        const TAB: u16 = 15;
        const ENTER: u16 = 28;
        const F4: u16 = 62;
        let down = v > 0;
        if !down {
            // Whoever is in front by now: the server knows who saw it go down.
            self.actions.push(Action::Key(code, v));
        }
        match code {
            29 | 97 => self.desk.keys.0 = down,
            56 | 100 if !self.keys.board.alt_gr(code) => {
                self.desk.keys.1 = down;
                if !down && self.desk.panel == Panel::Tasks && self.desk.view.by_key {
                    // Alt is let go: the one that was chosen comes forward.
                    self.panel_enter();
                }
            }
            125 | 126 => {
                self.desk.keys.2 = down;
                if v == 1 {
                    self.desk.keys.3 = true;
                } else if v == 0 && std::mem::take(&mut self.desk.keys.3) {
                    let on = self.desk.panel != Panel::None || self.shade.open.to > 0.0;
                    self.desk_shut();
                    self.shade.open.go(0.0, 0.0);
                    if !on {
                        self.desk_show(Panel::Start);
                    }
                }
                return;
            }
            _ if down => self.desk.keys.3 = false,
            _ => {}
        }
        let (ctrl, alt, logo, _) = self.desk.keys;
        let front = self.desk_front();
        if logo {
            if v == 1 {
                self.logo_key(code, front);
            }
            return;
        }
        if alt && code == TAB {
            if down {
                self.next_task();
            }
            return;
        }
        if alt && code == F4 {
            if let (1, Some(t)) = (v, front) {
                self.desk_close(t);
            }
            return;
        }
        if self.shade.open.to > 0.0 {
            if v == 1 && code == ESC {
                self.shade.open.go(0.0, 0.0);
            }
            return;
        }
        if self.desk.panel != Panel::None {
            if !down {
                return;
            }
            return match code {
                ESC => self.desk_shut(),
                ENTER | 96 => self.panel_enter(),
                103 | 105 | 106 | 108 => self.panel_arrow(code),
                14 => self.panel_type(None),
                _ if !ctrl && !alt => {
                    if let Some(c) = self.written(code).filter(|c| !c.is_control()) {
                        self.panel_type(Some(c));
                    }
                }
                _ => {}
            };
        }
        if v == 1 && code == ESC && self.desk.drag.is_some() {
            (self.desk.drag, self.desk.hint, self.desk.all) = (None, None, true);
            return;
        }
        match front {
            Some(t) if t >= OWN => {
                // W and Q, as everywhere.
                if ctrl && matches!(code, 16 | 17) {
                    if v == 1 {
                        self.desk_close(t);
                    }
                    return;
                }
                let modifier = matches!(code, 42 | 54 | 58);
                if ctrl || alt {
                    return;
                }
                if v == 1 && !modifier {
                    self.hide_app_keys();
                }
                // The windows type on the same keyboard.
                let (layout, plain) = (self.keys.board.layout, self.keys.board.plain);
                self.in_pane(t, |l| {
                    (l.keys.board.layout, l.keys.board.plain) = (layout, plain);
                    l.hard_key(code, v);
                });
            }
            _ if down => self.actions.push(Action::Key(code, v)),
            _ => {}
        }
    }

    /// A key together with the one with the logo.
    fn logo_key(&mut self, code: u16, front: Option<u32>) {
        const HALF: [Zone; 2] = [[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 0.5, 1.0]];
        let win = front.and_then(|t| self.win(t)).cloned();
        match (code, win) {
            (15, _) => {
                if self.desk.panel == Panel::Tasks {
                    self.desk_shut();
                } else {
                    self.desk_show(Panel::Tasks);
                }
            }
            // With Ctrl to the desktop beside this one, with Shift too the window comes along.
            (105 | 106, _) if self.desk.keys.0 => {
                let by = if code == 105 { -1 } else { 1 };
                let to = self.desk.space as i32 + by;
                if !(0..self.spaces() as i32).contains(&to) {
                    return;
                }
                let along = front.filter(|_| self.keys.hard.0);
                if let Some(t) = along {
                    self.desk_send(t, to as u8);
                }
                self.desk_go(to as u8);
                if let Some(t) = along {
                    self.desk_raise(t);
                }
            }
            // The arrows: left, right, up and down.
            (105, Some(w)) => self.desk_snap(w.task, HALF[0]),
            (106, Some(w)) => self.desk_snap(w.task, HALF[1]),
            (103, Some(w)) if !w.max => self.desk_max(w.task),
            (108, Some(w)) => match self.desk.snapped.get(&w.task).copied() {
                _ if w.max => self.desk_max(w.task),
                Some((free, now)) if now == w.rect => {
                    self.desk.snapped.remove(&w.task);
                    self.desk_place(w.task, free, false);
                }
                _ => self.desk_min(w.task),
            },
            (57, _) => self.board_other(),             // the space bar
            (32, _) => self.show_desktop(),            // D
            (18, _) => self.desk_open("files", ""),    // E
            (23, _) => self.desk_open("settings", ""), // I
            (30, _) => self.desk_shade(shade::Side::Controls), // A
            (49, _) => self.desk_shade(shade::Side::Notes), // N
            (31, _) => self.desk_show(Panel::All),     // S
            (38, _) => self.lock_now(),                // L
            (20, _) if self.app(crate::apps::terminal::ID).is_some() => {
                self.desk_open(crate::apps::terminal::ID, "") // T
            }
            // 1 to 9: what is in the dock.
            (2..=10, _) => {
                let apps: Vec<usize> = (self.dock_list().iter().enumerate())
                    .filter(|(_, d)| matches!(d, Dock::App(..)))
                    .map(|(i, _)| i)
                    .collect();
                if let Some(i) = apps.get(code as usize - 2) {
                    self.dock_press(*i);
                }
            }
            _ => {}
        }
    }

    /// All windows out of the way, or back.
    pub(super) fn show_desktop(&mut self) {
        let shown: Vec<u32> = (self.desk.wins.iter().filter(|w| !w.min))
            .map(|w| w.task)
            .collect();
        if shown.is_empty() {
            for t in std::mem::take(&mut self.desk.view.put_away) {
                if self.win(t).is_some() {
                    self.desk_raise(t);
                }
            }
        } else {
            for t in shown.iter().rev() {
                self.desk_min(*t);
            }
            self.desk.view.put_away = shown;
        }
    }

    /// An app was opened: it is among the recent ones.
    pub(super) fn desk_used(&mut self, id: &str) {
        let id = if id == "prefs" { "settings" } else { id };
        if self.app(id).is_some() {
            self.desk.used.retain(|u| u != id);
            self.desk.used.insert(0, id.into());
            self.desk.used.truncate(16);
        }
    }

    /// The notifications, or the control centre.
    pub(super) fn desk_shade(&mut self, side: shade::Side) {
        self.desk_shut();
        if self.shade.open.to > 0.0 {
            return self.shade.open.go(0.0, 0.0);
        }
        self.shade.side = side;
        self.shade.soft = None;
        self.draw_shade();
        self.actions.push(Action::Change(Change::Refresh));
        self.shade.open.go(1.0, 0.0);
    }

    // --- time ----------------------------------------------------------------------

    /// True while something on the desktop moves, or waits to be drawn.
    pub(super) fn desk_tick(&mut self, t: f64, dt: f32) -> bool {
        let moves = self.panes_tick(t, dt) | self.fly_tick(dt);
        self.desk.view.zoom.step(dt);
        // Resting on the button that makes it large shows how the desktop can be divided.
        if let Part::Max(task) = self.desk.hover
            && self.desk.panel == Panel::None
            && self.desk.pressed == Part::Nothing
            && self.desk.finger.is_none()
            && t - self.desk.since > 0.55
        {
            self.desk.since = f64::MAX;
            self.desk.view.task = task;
            self.desk_show(Panel::Snap);
        }
        // A finger that rests is the right button.
        if let Some(f) = self.desk.finger
            && !f.held
            && self.desk.held.is_none()
            && t - f.since > HOLD
            && f.ours
            && !matches!(self.desk.drag, Some(Drag::Size(..)))
            && (self.desk.cursor.0 - f.from.0).hypot(self.desk.cursor.1 - f.from.1) < 8.0 * self.k
        {
            self.desk.finger = Some(Finger { held: true, ..f });
            self.desk.pressed = Part::Nothing;
            self.desk.drag = None;
            let p = self.desk_part(f.from.0, f.from.1);
            if !matches!(p, Part::Edge(..)) {
                self.context(p, f.from.0, f.from.1);
            }
        }
        if self.desk.starting.as_ref().is_some_and(|s| t - s.1 > 12.0) {
            self.desk.starting = None;
        }
        self.dock_goes();
        if self.desk.away.moving() {
            let r = Rect::new(0, self.h - self.taskbar(), self.w, self.taskbar());
            self.dirty(r);
            self.desk.away.step(dt);
        }
        self.keys_for_pane();
        let waits = self.desk.finger.is_some_and(|f| f.ours && !f.held)
            || matches!(self.desk.hover, Part::Max(_)) && self.desk.since < f64::MAX;
        moves
            || waits
            || self.desk.view.zoom.moving()
            || self.desk.away.moving()
            || self.desk.all
            || !self.desk.dirty.is_empty()
    }

    /// A dock that makes room goes when a window reaches it, and comes back with the mouse.
    fn dock_goes(&mut self) {
        let edge = self.h - self.taskbar();
        let covered = self.cfg.on("dockHides")
            && self.desk.wins.iter().any(|w| {
                let f = self.frame_of(w);
                !w.min && f.y + f.h > edge && f.x < self.w && f.x + f.w > 0
            });
        let y = self.desk.cursor.1;
        let there = if self.desk.away.to == 0.0 {
            y >= edge as f32
        } else {
            y >= self.h as f32 - 2.0
        };
        let busy = !matches!(self.desk.panel, Panel::None | Panel::Snap);
        let to = (covered && !there && !busy) as u8 as f32;
        if to != self.desk.away.to {
            self.desk.away.go(to, 0.0);
        }
    }

    /// The keyboard on the screen comes for a text field in one of our windows, if there is no other.
    fn keys_for_pane(&mut self) {
        if !self.desk.touch {
            return;
        }
        let front = self.desk_front().filter(|t| *t >= OWN);
        let Some(t) = front else { return };
        let Some(o) = self.desk.own.iter().find(|o| o.win.task == t) else {
            return;
        };
        let (wants, digits) = (o.l.keys.to != Typing::Nobody, o.l.keys.digits);
        let shown = self.keys.to == Typing::App;
        if wants && !shown {
            self.show_keys(Typing::App);
            if digits {
                self.keys.digits = true;
                self.desk_keys_again();
            }
        } else if !wants && shown {
            self.hide_app_keys();
        }
    }

    /// Time until something here has to be looked at again.
    pub(super) fn desk_wait(&self) -> f64 {
        if !self.desk.on {
            return 1.0;
        }
        let glass = if self.desk.seen_through.1 {
            GLASS_AGAIN
        } else {
            1.0
        };
        self.panes_wait().min(glass)
    }

    // --- the pointer -----------------------------------------------------------------

    /// Pixels per dp.
    pub fn scale(&self) -> f32 {
        self.k
    }
    /// How the mouse pointer looks now. None: as the app under it wants.
    pub fn desk_shape(&self) -> Option<cursor::Shape> {
        use cursor::Shape;
        if self.mouse_taps() {
            return Some(Shape::Arrow);
        }
        let edge = |e: u8| match e {
            1 | 2 => Shape::Wide,
            4 | 8 => Shape::High,
            5 | 10 => Shape::Falling,
            _ => Shape::Rising,
        };
        Some(match (self.desk.drag, self.desk.hover) {
            (Some(Drag::Size(_, e, ..)), _) => edge(e),
            (Some(Drag::Move(..)), _) => Shape::Move,
            (_, Part::Edge(_, e)) => edge(e),
            (_, Part::Content(t)) if t < OWN => return None,
            _ => Shape::Arrow,
        })
    }
    /// The pointer on a layer, where the display has none of its own.
    pub(super) fn desk_mark(&mut self) -> Option<Put> {
        if !self.desk.mark {
            return None;
        }
        let shape = self.desk_shape().unwrap_or(cursor::Shape::Arrow);
        let (pic, hot) = cursor::picture(shape, self.k);
        if self.desk.marked != Some(shape) {
            self.desk.marked = Some(shape);
            self.layers[Id::Thumb as usize].set(pic.clone());
        }
        let (x, y) = self.desk.cursor;
        let to = Rect::new(x as i32 - hot.0, y as i32 - hot.1, pic.w, pic.h);
        let seen = to.clip(&Rect::new(0, 0, self.w, self.h));
        (!seen.empty()).then_some(Put {
            id: Id::Thumb,
            from: Rect::new(seen.x - to.x, seen.y - to.y, seen.w, seen.h),
            to: seen,
        })
    }
    /// The display can't show a pointer by itself.
    pub fn desk_draws_pointer(&mut self) {
        self.desk.mark = true;
    }
}

/// Puts windows that belong together on top of each other: the one that others were opened from below those.
fn family(wins: &mut [Win]) {
    let up = |mut t: u32| {
        let mut deep = 0;
        while let Some(w) = wins.iter().find(|w| w.task == t)
            && w.parent != 0
            && deep < 8
            && wins.iter().any(|p| p.task == w.parent)
        {
            (t, deep) = (w.parent, deep + 1);
        }
        (t, deep)
    };
    let of: Vec<(u32, i32)> = wins.iter().map(|w| up(w.task)).collect();
    // A family is where the highest of them is.
    let top = |root: u32| of.iter().rposition(|o| o.0 == root);
    let mut keys: HashMap<u32, (Option<usize>, i32, usize)> = HashMap::new();
    for (i, w) in wins.iter().enumerate() {
        keys.insert(w.task, (top(of[i].0), of[i].1, i));
    }
    wins.sort_by_key(|w| keys.get(&w.task).copied());
}

/// Whether a window belongs to an app of the list: Settings has two names.
fn same_app(win: &str, id: &str) -> bool {
    win == id || win == "prefs" && id == "settings"
}

#[cfg(test)]
#[path = "../tests/desktop.rs"]
mod tests;
