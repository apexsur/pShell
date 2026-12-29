// SPDX-License-Identifier: AGPL-3.0-or-later
//! What opens over the desktop: the start menu, all apps, the open windows, menus, and how to divide the screen.
//! There is one at a time, on a layer of its own.

use super::super::calculator::answer;
use super::*;
use crate::launcher::shade::solid;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Panel {
    #[default]
    None,
    /// What was used last, who is logged in, and how to leave.
    Start,
    /// All apps, with a field to search in.
    All,
    /// All windows beside each other.
    Tasks,
    /// The apps of a folder on the desktop.
    Folder,
    /// A menu where the mouse is.
    Menu,
    /// How the desktop can be divided.
    Snap,
}

/// What something on a panel does.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Tap {
    Open(String),
    Field,
    All,
    Lock,
    Power,
    Settings(&'static str),
    Dress,
    Raise(u32),
    Close(u32),
    Min(u32),
    Max(u32),
    Snap(u32, Zone),
    Pin(String),
    Unpin(String),
    Hide(String),
    Uninstall(String),
    /// Onto the desktop, or off it.
    Put(String),
    Away(String),
    Card(&'static str),
    Tasks,
    Desktop,
    /// Another of the desktops, and a window on it.
    Space(u8),
    Send(u32, u8),
    /// Everything in one bar at the bottom, or a second one at the top.
    Layout,
    /// The dock makes room for windows, or doesn't.
    Hides,
}

/// A line of a menu: a symbol, what it says, and what it does.
pub(crate) type Row = (&'static str, String, Tap);

#[derive(Default)]
pub(crate) struct View {
    /// Where the panel is on the screen, with room for its shadow, and without.
    pub at: Rect,
    pub card: Rect,
    /// What can be pressed, on the screen.
    pub hits: Vec<(Rect, Tap)>,
    /// How it was drawn, without anything under the mouse.
    clean: Surface,
    lit: Option<usize>,
    pub zoom: Zoom,
    /// Where it grows from.
    from: (f32, f32),
    pub query: String,
    /// The first line of apps that is seen, and how many there are too many.
    scroll: (i32, i32),
    /// The one the keyboard is on.
    pick: usize,
    rows: Vec<Row>,
    /// Where the mouse was when a menu was opened.
    point: (f32, f32),
    pub folder: (String, Rect),
    /// The window the zones are for.
    pub task: u32,
    /// Alt and Tab opened it, and letting go of Alt chooses.
    pub by_key: bool,
    /// Pictures of the windows, and whether they have to be taken.
    pub thumbs: Vec<(u32, Surface)>,
    pub want: bool,
    /// The windows that made room for the desktop.
    pub put_away: Vec<u32>,
}

/// How far a panel has opened.
pub(crate) struct Zoom(Spring);
impl Default for Zoom {
    fn default() -> Self {
        Zoom(Spring::new(1.0, 26.0, 0.002).bouncy(0.85))
    }
}
impl Zoom {
    pub fn step(&mut self, dt: f32) {
        self.0.step(dt);
    }
    pub fn moving(&self) -> bool {
        self.0.moving()
    }
}

/// The width of a column of apps, and the height of a line of them.
const CELL: (f32, f32) = (116.0, 112.0);

impl Launcher {
    pub(crate) fn desk_show(&mut self, p: Panel) {
        let again = self.desk.panel == p && p != Panel::Menu;
        self.desk_shut();
        if again {
            return;
        }
        self.shade.open.go(0.0, 0.0);
        self.desk.panel = p;
        let v = &mut self.desk.view;
        (v.scroll, v.pick, v.by_key) = ((0, 0), 0, false);
        v.query.clear();
        self.desk.hover = Part::Nothing;
        if p == Panel::Tasks {
            // Their pictures are taken when the desktop is drawn next.
            self.panel_stale();
        } else {
            self.panel_draw();
        }
        self.desk.view.zoom.0.jump(match p {
            Panel::All | Panel::Tasks => 0.97,
            _ => 0.9,
        });
        self.desk.view.zoom.0.go(1.0, 0.0);
        self.dirty_bars();
        if self.desk.touch && p == Panel::All {
            self.show_keys(Typing::App);
        }
    }
    pub(crate) fn desk_menu(&mut self, rows: Vec<Row>, x: f32, y: f32) {
        if rows.is_empty() {
            return;
        }
        (self.desk.view.rows, self.desk.view.point) = (rows, (x, y));
        self.desk_show(Panel::Menu);
    }
    fn dirty_bars(&mut self) {
        let bar = Rect::new(0, self.dock_y(), self.w, self.taskbar());
        self.dirty(bar);
        self.dirty(Rect::new(0, 0, self.w, self.desk_top()));
    }
    /// Closes whatever is open.
    pub(crate) fn desk_shut(&mut self) {
        if std::mem::take(&mut self.desk.panel) == Panel::None {
            return;
        }
        self.desk.page = None;
        let v = &mut self.desk.view;
        v.hits.clear();
        v.thumbs.clear();
        (v.clean, v.lit, v.want) = (Surface::default(), None, false);
        self.desk.hover = Part::Nothing;
        self.dirty_bars();
        self.hide_app_keys();
    }
    /// The windows are others now, or it was just opened.
    pub(super) fn panel_stale(&mut self) {
        self.desk.view.want = true;
        self.desk.all = true;
    }

    pub(super) fn panel_part(&self, x: f32, y: f32) -> Part {
        let v = &self.desk.view;
        if let Some(i) = v.hits.iter().rposition(|h| h.0.has(x, y)) {
            return Part::Panel(i);
        }
        let all = matches!(self.desk.panel, Panel::All | Panel::Tasks);
        if v.card.has(x, y) && !all {
            Part::Inside
        } else {
            Part::Outside
        }
    }

    pub(crate) fn desk_put(&self) -> Option<Put> {
        let v = &self.desk.view;
        if self.desk.panel == Panel::None || v.at.empty() {
            return None;
        }
        let z = v.zoom.0.x;
        let a = v.at;
        let (from, on) = (Rect::new(0, 0, a.w, a.h), Rect::new(0, 0, self.w, self.h));
        if z == 1.0 {
            return moves::seen(Id::Sheet, from, a.x, a.y, on);
        }
        // It grows out of the point it was opened from.
        let x = v.from.0 + (a.x as f32 - v.from.0) * z;
        let y = v.from.1 + (a.y as f32 - v.from.1) * z;
        moves::scaled(Id::Sheet, from, [x, y, a.w as f32 * z, a.h as f32 * z], on)
    }

    // --- what is on them ---------------------------------------------------

    /// The apps that fit what was typed.
    fn found(&self) -> Vec<String> {
        let q = self.desk.view.query.to_lowercase();
        let hidden = self.cfg.list("hidden");
        let mut all: Vec<&App> = (self.apps.iter())
            .filter(|a| !hidden.contains(&a.id))
            .filter(|a| {
                q.is_empty()
                    || a.name.to_lowercase().contains(&q)
                    || (crate::apps::also(&a.id).split(' ')).any(|w| w.starts_with(&q))
            })
            .collect();
        all.sort_by_key(|a| {
            (
                !a.name.to_lowercase().starts_with(&q),
                a.name.to_lowercase(),
            )
        });
        all.into_iter().map(|a| a.id.clone()).collect()
    }
    /// The apps used last, and then those that are always at hand.
    fn recent(&self) -> Vec<String> {
        let hidden = self.cfg.list("hidden");
        let mut out: Vec<String> = vec![];
        for id in (self.desk.used.iter().cloned())
            .chain(self.cfg.list("dock"))
            .chain(self.cfg.list("home"))
            .chain(self.apps.iter().map(|a| a.id.clone()))
        {
            if !out.contains(&id) && !hidden.contains(&id) && self.app(&id).is_some() {
                out.push(id);
            }
        }
        out.truncate(8);
        out
    }

    pub(super) fn window_rows(&self, t: u32) -> Vec<Row> {
        let Some(w) = self.desk.wins.iter().find(|w| w.task == t) else {
            return vec![];
        };
        let max = if w.max { "Restore" } else { "Maximise" };
        let mut rows = vec![
            ("crop_square", max.into(), Tap::Max(t)),
            ("remove", "Minimise".into(), Tap::Min(t)),
            ("arrow_back", "Left half".into(), Tap::Snap(t, ZONES[0][0])),
            (
                "arrow_forward",
                "Right half".into(),
                Tap::Snap(t, ZONES[0][1]),
            ),
        ];
        for n in (0..self.spaces()).filter(|n| *n != self.desk.space && w.parent == 0) {
            rows.push(("computer", format!("To desktop {}", n + 1), Tap::Send(t, n)));
        }
        rows.push(("close", "Close".into(), Tap::Close(t)));
        rows
    }
    pub(super) fn dock_rows(&self, id: &str, t: Option<u32>) -> Vec<Row> {
        let id = if id == "prefs" { "settings" } else { id };
        let mut out: Vec<Row> = match t {
            Some(t) => vec![("north_east", "Show".into(), Tap::Raise(t))],
            None => vec![("north_east", "Open".into(), Tap::Open(id.into()))],
        };
        if self.app(id).is_some() {
            out.push(if self.cfg.list("dock").iter().any(|d| d == id) {
                ("remove", "Remove from dock".into(), Tap::Unpin(id.into()))
            } else {
                ("add", "Keep in dock".into(), Tap::Pin(id.into()))
            });
        }
        if let Some(t) = t {
            out.push(("close", "Close".into(), Tap::Close(t)));
        }
        out
    }
    pub(super) fn icon_rows(&self, id: &str) -> Vec<Row> {
        let mut out: Vec<Row> = vec![];
        if self.app(id).is_some() {
            out.push(("north_east", "Open".into(), Tap::Open(id.into())));
            if !self.cfg.list("dock").iter().any(|d| d == id) {
                out.push(("add", "Keep in dock".into(), Tap::Pin(id.into())));
            }
        }
        out.push(("close", "Remove from desktop".into(), Tap::Away(id.into())));
        out
    }
    pub(super) fn app_rows(&self, id: &str) -> Vec<Row> {
        let mut out = self.dock_rows(id, None);
        if !self.cfg.list("home").iter().any(|a| a == id) {
            out.push(("crop_square", "Put on desktop".into(), Tap::Put(id.into())));
        }
        if id != "settings" {
            out.push(("visibility_off", "Hide app".into(), Tap::Hide(id.into())));
        }
        if self.app(id).is_some_and(|a| !a.file.as_os_str().is_empty()) {
            out.push(("delete", "Remove app".into(), Tap::Uninstall(id.into())));
        }
        out
    }
    pub(super) fn bar_rows(&self) -> Vec<Row> {
        let mut out: Vec<Row> = vec![
            ("grid_view", "Open windows".into(), Tap::Tasks),
            ("computer", "Show desktop".into(), Tap::Desktop),
        ];
        out.extend(
            self.desktop_rows()
                .into_iter()
                .filter(|r| matches!(r.2, Tap::Layout | Tap::Hides | Tap::Settings("Desktop"))),
        );
        out
    }
    pub(super) fn desktop_rows(&self) -> Vec<Row> {
        let cards = self.cfg.list("deskCards");
        let there = |k: &str| {
            if cards.iter().any(|c| c == k) {
                "check"
            } else {
                "add"
            }
        };
        let check = |on: bool, or: &'static str| if on { "check" } else { or };
        vec![
            (
                "palette",
                "Wallpaper and colour".into(),
                Tap::Settings("Colour"),
            ),
            ("star", "Icons".into(), Tap::Dress),
            (there("clock"), "Clock".into(), Tap::Card("clock")),
            (there("agenda"), "Calendar".into(), Tap::Card("agenda")),
            (there("weather"), "Weather".into(), Tap::Card("weather")),
            (there("tasks"), "Tasks".into(), Tap::Card("tasks")),
            (there("music"), "Music".into(), Tap::Card("music")),
            (there("battery"), "Battery".into(), Tap::Card("battery")),
            (
                check(self.desk_low(), "view_list"),
                "One bar at the bottom".into(),
                Tap::Layout,
            ),
            (
                check(self.cfg.on("dockHides"), "visibility_off"),
                "Hide the dock behind windows".into(),
                Tap::Hides,
            ),
            (
                "settings",
                "Desktop settings".into(),
                Tap::Settings("Desktop"),
            ),
        ]
    }

    // --- drawing -------------------------------------------------------------

    pub(crate) fn panel_draw(&mut self) {
        let area = Rect::new(
            0,
            self.desk_top(),
            self.w,
            self.h - self.desk_top() - self.taskbar(),
        );
        let m = self.px(28.0);
        let card = match self.desk.panel {
            Panel::None => return,
            Panel::All | Panel::Tasks => area,
            Panel::Start => {
                let (w, h) = (self.px(372.0), self.px(424.0).min(area.h - self.px(16.0)));
                Rect::new(self.px(10.0), area.y + area.h - h - self.px(8.0), w, h)
            }
            Panel::Folder => {
                let (_, r) = &self.desk.view.folder;
                let n = self.folder_apps().len().max(1) as i32;
                let cols = n.min(4);
                let w = cols * self.px(CELL.0 - 12.0) + self.px(24.0);
                let h = (n + cols - 1) / cols * self.px(CELL.1 - 8.0) + self.px(56.0);
                let y = r.y.min(area.y + area.h - h - self.px(8.0)).max(area.y);
                Rect::new((r.x + r.w).min(self.w - w), y, w, h)
            }
            Panel::Menu => {
                let rows = &self.desk.view.rows;
                let wide = (rows.iter())
                    .map(|r| {
                        let l = self
                            .text
                            .line(&r.1, 14.0 * self.k, Weight::Regular, f32::MAX);
                        l.width as i32
                    })
                    .max()
                    .unwrap_or(0);
                let w = (wide + self.px(72.0)).max(self.px(180.0));
                let h = rows.len() as i32 * self.px(38.0) + self.px(12.0);
                let (x, y) = self.desk.view.point;
                let (x, y) = (x as i32, y as i32);
                // Upwards where there is no room below.
                let y = if y + h > self.h - self.px(6.0) {
                    y - h
                } else {
                    y
                };
                Rect::new(x.min(self.w - w - self.px(6.0)), y.max(self.px(4.0)), w, h)
            }
            Panel::Snap => {
                let t = self.desk.view.task;
                let Some(w) = self.desk.wins.iter().find(|w| w.task == t).cloned() else {
                    return self.desk_shut();
                };
                let b = self.button_rect(self.frame_of(&w), 2);
                let (w, h) = (self.px(300.0), self.px(152.0));
                let x = (b.x + b.w / 2 - w / 2).clamp(self.px(6.0), self.w - w - self.px(6.0));
                Rect::new(x, b.y + b.h, w, h)
            }
        };
        let whole = matches!(self.desk.panel, Panel::All | Panel::Tasks);
        let at = if whole {
            card
        } else {
            Rect::new(card.x - m, card.y - m, card.w + 2 * m, card.h + 2 * m)
        };
        let mut s = Surface::new(at.w, at.h);
        let r = Rect::new(card.x - at.x, card.y - at.y, card.w, card.h);
        if whole {
            let wall = (self.wall.w, self.wall.h) == (self.w, self.h);
            if wall {
                s.draw(self.page_glass(), at, 0, 0, 1.0);
            } else {
                s.clear(r, solid(self.theme.surface));
            }
        } else {
            let radius = round::by(self.px(if self.desk.panel == Panel::Menu {
                14.0
            } else {
                22.0
            }) as f32);
            let t = &self.theme;
            s.soft_shadow(r, radius, self.px(18.0) as f32, self.px(6.0), 0.42);
            let face = if t.dark { t.container_high } else { t.plate };
            steel::plate(&mut s, r, [radius; 4], face, t, self.k);
        }
        let from = match self.desk.panel {
            Panel::Start => (card.x as f32, (card.y + card.h) as f32),
            Panel::Menu => self.desk.view.point,
            Panel::Snap => ((card.x + card.w / 2) as f32, card.y as f32),
            Panel::Folder => (card.x as f32, (card.y + card.h / 2) as f32),
            _ => (self.w as f32 / 2.0, (area.y + area.h) as f32),
        };
        let mut hits = vec![];
        match self.desk.panel {
            Panel::Start => self.draw_start(&mut s, r, &mut hits),
            Panel::All => self.draw_all_apps(&mut s, r, &mut hits),
            Panel::Folder => self.draw_folder(&mut s, r, &mut hits),
            Panel::Tasks => self.draw_tasks(&mut s, r, &mut hits),
            Panel::Menu => self.draw_menu_rows(&mut s, r, &mut hits),
            Panel::Snap => self.draw_zones(&mut s, r, &mut hits),
            Panel::None => {}
        }
        for h in &mut hits {
            (h.0.x, h.0.y) = (h.0.x + at.x, h.0.y + at.y);
        }
        let v = &mut self.desk.view;
        (v.at, v.card, v.hits, v.from, v.lit) = (at, card, hits, from, None);
        v.clean = s.clone();
        let l = &mut self.layers[Id::Sheet as usize];
        l.opaque = false;
        l.set(s);
        self.redraws += (at.w * at.h) as u64;
        // Where the mouse is now, or the keyboard.
        let (x, y) = self.desk.cursor;
        self.desk.hover = self.panel_part(x, y);
        self.panel_hover();
    }

    /// Lights what the mouse is on, or else what the keyboard is on.
    pub(super) fn panel_hover(&mut self) {
        let keyed = match self.desk.panel {
            Panel::Tasks if self.desk.view.by_key => self.tap_of_pick(),
            Panel::All if !self.desk.view.query.is_empty() || self.desk.view.pick > 0 => {
                self.tap_of_pick()
            }
            _ => None,
        };
        let on = match self.desk.hover {
            Part::Panel(i) if !self.desk.view.by_key => Some(i),
            _ => None,
        };
        let on = on.or(keyed);
        if on == self.desk.view.lit {
            return;
        }
        let v = &self.desk.view;
        let at = v.at;
        let local = |i: usize| {
            let r = v.hits.get(i)?.0;
            Some(Rect::new(r.x - at.x, r.y - at.y, r.w, r.h))
        };
        let (old, new) = (v.lit.and_then(local), on.and_then(local));
        let radius = self.px(if self.desk.panel == Panel::Menu {
            9.0
        } else {
            14.0
        }) as f32;
        let c = color(self.theme.text, 0.10);
        let l = &mut self.layers[Id::Sheet as usize];
        if let Some(r) = old {
            l.s.clear(r, 0);
            l.s.draw(&self.desk.view.clean, r, r.x, r.y, 1.0);
            l.touch(r);
        }
        if let Some(r) = new {
            l.s.sheen(r, radius.min(r.h as f32 / 2.0), c);
            l.touch(r);
        }
        self.desk.view.lit = on;
    }
    /// The place on the panel of what the keyboard is on.
    fn tap_of_pick(&self) -> Option<usize> {
        let v = &self.desk.view;
        let main = |t: &Tap| matches!(t, Tap::Open(_) | Tap::Raise(_));
        let all = v.hits.iter().enumerate().filter(|(_, h)| main(&h.1));
        all.map(|(i, _)| i).nth(v.pick)
    }

    /// An app's icon with its name below, in a cell.
    fn app_cell(&mut self, s: &mut Surface, id: &str, r: Rect, icon: i32) {
        let f = self.face(id).resized(icon, icon);
        let k = self.k;
        let y = r.y + self.px(12.0);
        s.draw(&f, f.bounds(), r.x + (r.w - icon) / 2, y, 1.0);
        let name = self.label(id);
        let l = self
            .text
            .line(&name, 12.5 * k, Weight::Regular, r.w as f32 - 10.0 * k);
        let x = r.x as f32 + (r.w as f32 - l.width) / 2.0;
        let ink = solid(self.theme.text);
        self.text.draw(s, &l, x, (y + icon) as f32 + 19.0 * k, ink);
    }
    /// A line of text on a panel.
    fn say(&mut self, s: &mut Surface, what: &str, size: f32, w: Weight, at: (i32, i32), max: i32) {
        let l = self.text.line(what, size * self.k, w, max as f32);
        let ink = solid(self.theme.text);
        self.text.draw(s, &l, at.0 as f32, at.1 as f32, ink);
    }
    /// The field to search in.
    fn draw_query(&mut self, s: &mut Surface, r: Rect) {
        let (k, t) = (self.k, self.theme.clone());
        steel::groove(s, r, r.h as f32 / 2.0, &t, k);
        let g = icons::glyph("search", self.px(18.0), t.text_dim);
        s.draw(
            &g,
            g.bounds(),
            r.x + self.px(14.0),
            r.y + (r.h - g.h) / 2,
            1.0,
        );
        let q = self.desk.view.query.clone();
        let empty = q.is_empty();
        let what = if empty {
            "Search apps, or 5 km in miles"
        } else {
            &q
        };
        let x = r.x + self.px(42.0);
        let max = (r.w - self.px(60.0)) as f32;
        let l = self.text.line(what, 14.5 * k, Weight::Regular, max);
        let ink = if empty { t.text_dim } else { t.text };
        let base = r.y as f32 + r.h as f32 / 2.0 + 5.0 * k;
        self.text.draw(s, &l, x as f32, base, solid(ink));
        if let Some(a) = answer(&q) {
            let room = max - l.width - 16.0 * k;
            let a = (self.text).line(&format!("= {a}"), 14.5 * k, Weight::Strong, room.max(1.0));
            let x = (r.x + r.w - self.px(18.0)) as f32 - a.width;
            self.text.draw(s, &a, x, base, solid(t.primary));
        }
        if !empty {
            let c = Rect::new(
                x + l.width as i32 + self.px(2.0),
                r.y + self.px(10.0),
                self.px(1.5).max(1),
                r.h - self.px(20.0),
            );
            s.fill(c, solid(t.primary));
        }
    }

    fn draw_start(&mut self, s: &mut Surface, r: Rect, hits: &mut Vec<(Rect, Tap)>) {
        let (k, pad) = (self.k, self.px(18.0));
        let field = Rect::new(r.x + pad, r.y + pad, r.w - 2 * pad, self.px(40.0));
        self.draw_query(s, field);
        hits.push((field, Tap::Field));
        let y = field.y + field.h + self.px(30.0);
        self.say(s, "Recent", 14.0, Weight::Strong, (r.x + pad, y), r.w);
        let all = "All apps";
        let l = self.text.line(all, 13.0 * k, Weight::Medium, r.w as f32);
        let w = l.width as i32;
        let b = Rect::new(
            r.x + r.w - pad - w - self.px(22.0),
            y - self.px(20.0),
            w + self.px(24.0),
            self.px(28.0),
        );
        let ink = solid(self.theme.primary);
        let x = (b.x + self.px(12.0)) as f32;
        self.text.draw(s, &l, x, y as f32, ink);
        hits.push((b, Tap::All));
        // Eight of them, four beside each other.
        let foot = self.px(68.0);
        let top = y + self.px(8.0);
        let (cw, ch) = ((r.w - 2 * self.px(10.0)) / 4, self.px(102.0));
        let rows = ((r.y + r.h - foot - top) / ch).clamp(0, 2);
        for (i, id) in (self.recent().into_iter())
            .take(rows as usize * 4)
            .enumerate()
        {
            let i = i as i32;
            let c = Rect::new(
                r.x + self.px(10.0) + i % 4 * cw,
                top + i / 4 * ch,
                cw,
                ch - self.px(4.0),
            );
            self.app_cell(s, &id, c, self.px(48.0));
            hits.push((c, Tap::Open(id)));
        }
        // Who this is, and the ways out.
        let t = self.theme.clone();
        let y = r.y + r.h - foot;
        s.fill(
            Rect::new(r.x + pad, y, r.w - 2 * pad, 1),
            color(t.outline, 0.35),
        );
        let name = self.my_name();
        let d = self.px(36.0);
        let (cx, cy) = (r.x + pad, y + (foot - d) / 2);
        steel::lit(s, Rect::new(cx, cy, d, d), [d as f32 / 2.0; 4], &t, k);
        let first: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
        let l = self.text.line(&first, 16.0 * k, Weight::Strong, d as f32);
        self.text.draw(
            s,
            &l,
            cx as f32 + (d as f32 - l.width) / 2.0,
            (cy + d / 2) as f32 + 5.5 * k,
            solid(t.on_primary),
        );
        self.say(
            s,
            &name,
            14.0,
            Weight::Medium,
            (cx + d + self.px(12.0), y + foot / 2 + self.px(5.0)),
            r.w / 2,
        );
        let who = Rect::new(
            cx - self.px(6.0),
            cy - self.px(6.0),
            r.w / 2,
            d + self.px(12.0),
        );
        hits.push((who, Tap::Settings("Users")));
        let mut x = r.x + r.w - pad;
        for (g, tap) in [
            ("power_settings_new", Tap::Power),
            ("lock", Tap::Lock),
            ("settings", Tap::Settings("")),
        ] {
            x -= self.px(40.0);
            let b = Rect::new(
                x,
                y + (foot - self.px(40.0)) / 2,
                self.px(40.0),
                self.px(40.0),
            );
            let g = icons::glyph(g, self.px(20.0), t.text);
            s.draw(
                &g,
                g.bounds(),
                b.x + (b.w - g.w) / 2,
                b.y + (b.h - g.h) / 2,
                1.0,
            );
            hits.push((b, tap));
            x -= self.px(4.0);
        }
    }

    fn my_name(&self) -> String {
        // The same picture every time.
        if std::env::var_os("PSHELL_STILL").is_some() {
            return "Maya".into();
        }
        let me = (crate::users::people::everyone().into_iter()).find(|p| p.me);
        me.map(|p| if p.full.is_empty() { p.name } else { p.full })
            .unwrap_or_else(|| "This device".into())
    }

    fn draw_all_apps(&mut self, s: &mut Surface, r: Rect, hits: &mut Vec<(Rect, Tap)>) {
        let fw = self.px(420.0).min(r.w - self.px(48.0));
        let field = Rect::new(r.x + (r.w - fw) / 2, r.y + self.px(26.0), fw, self.px(44.0));
        self.draw_query(s, field);
        hits.push((field, Tap::Field));
        let apps = self.found();
        let (cw, ch) = (self.px(CELL.0), self.px(CELL.1 + 8.0));
        let cols = ((r.w - self.px(80.0)) / cw).clamp(2, 9);
        let top = field.y + field.h + self.px(26.0);
        let rows = ((r.y + r.h - top) / ch).max(1);
        let lines = (apps.len() as i32 + cols - 1) / cols;
        let most = (lines - rows).max(0);
        let first = self.desk.view.scroll.0.clamp(0, most);
        self.desk.view.scroll = (first, most);
        let left = r.x + (r.w - cols * cw) / 2;
        if apps.is_empty() {
            let k = self.k;
            let text = match answer(&self.desk.view.query) {
                Some(_) => "Enter goes on with the result",
                None => "Nothing found",
            };
            let l = (self.text).line(text, 15.0 * k, Weight::Regular, r.w as f32);
            let ink = solid(self.theme.text_dim);
            let x = r.x as f32 + (r.w as f32 - l.width) / 2.0;
            self.text.draw(s, &l, x, top as f32 + 40.0 * k, ink);
        }
        for (i, id) in (apps.into_iter())
            .skip((first * cols) as usize)
            .take((rows * cols) as usize)
            .enumerate()
        {
            let i = i as i32;
            let c = Rect::new(
                left + i % cols * cw + self.px(4.0),
                top + i / cols * ch,
                cw - self.px(8.0),
                ch - self.px(6.0),
            );
            self.app_cell(s, &id, c, self.px(56.0));
            hits.push((c, Tap::Open(id)));
        }
        if most > 0 {
            // How far down this is.
            let h = r.y + r.h - top - self.px(16.0);
            let bar = (h * rows / lines).max(self.px(24.0));
            let y = top + (h - bar) * first / most;
            let b = Rect::new(r.x + r.w - self.px(12.0), y, self.px(4.0), bar);
            s.round(b, b.w as f32 / 2.0, color(self.theme.text, 0.35));
        }
    }

    fn folder_apps(&self) -> Vec<String> {
        let (_, apps) = self
            .cfg
            .folder(&self.desk.view.folder.0)
            .unwrap_or_default();
        apps.into_iter().filter(|a| self.app(a).is_some()).collect()
    }
    fn draw_folder(&mut self, s: &mut Surface, r: Rect, hits: &mut Vec<(Rect, Tap)>) {
        let name = self.label(&self.desk.view.folder.0.clone());
        let at = (r.x + self.px(20.0), r.y + self.px(32.0));
        self.say(s, &name, 15.0, Weight::Strong, at, r.w - self.px(40.0));
        let (cw, ch) = (self.px(CELL.0 - 12.0), self.px(CELL.1 - 8.0));
        let cols = ((r.w - self.px(24.0)) / cw).max(1);
        for (i, id) in self.folder_apps().into_iter().enumerate() {
            let i = i as i32;
            let (x, y) = (r.x + self.px(12.0), r.y + self.px(44.0));
            let c = Rect::new(x + i % cols * cw, y + i / cols * ch, cw, ch);
            self.app_cell(s, &id, c, self.px(48.0));
            hits.push((c, Tap::Open(id)));
        }
    }

    fn draw_menu_rows(&mut self, s: &mut Surface, r: Rect, hits: &mut Vec<(Rect, Tap)>) {
        let (k, t, h) = (self.k, self.theme.clone(), self.px(38.0));
        for (i, (glyph, what, tap)) in self.desk.view.rows.clone().into_iter().enumerate() {
            let m = self.px(6.0);
            let c = Rect::new(r.x + m, r.y + m + i as i32 * h, r.w - 2 * m, h);
            let ink = if matches!(tap, Tap::Close(_)) {
                if t.dark { 0xf0_8078 } else { 0xb3_2f28 }
            } else {
                t.text
            };
            let g = icons::glyph(
                glyph,
                self.px(18.0),
                if ink == t.text { t.text_dim } else { ink },
            );
            let y = c.y + (h - g.h) / 2;
            s.draw(&g, g.bounds(), c.x + self.px(12.0), y, 1.0);
            let l = self.text.line(&what, 14.0 * k, Weight::Regular, c.w as f32);
            let x = (c.x + self.px(42.0)) as f32;
            self.text
                .draw(s, &l, x, (c.y + h / 2) as f32 + 5.0 * k, solid(ink));
            hits.push((c, tap));
        }
    }

    /// Small pictures of the desktop, divided in different ways. Each part can be pressed.
    fn draw_zones(&mut self, s: &mut Surface, r: Rect, hits: &mut Vec<(Rect, Tap)>) {
        let (k, t, task) = (self.k, self.theme.clone(), self.desk.view.task);
        let (pad, gap) = (self.px(14.0), self.px(12.0));
        let (w, h) = ((r.w - 2 * pad - gap) / 2, (r.h - 2 * pad - gap) / 2);
        for (i, zones) in ZONES.iter().enumerate() {
            let i = i as i32;
            let (x, y) = (r.x + pad + i % 2 * (w + gap), r.y + pad + i / 2 * (h + gap));
            for z in *zones {
                let at = |v: f32, n: i32| (v * n as f32).round() as i32;
                let c = Rect::new(
                    x + at(z[0], w),
                    y + at(z[1], h),
                    at(z[2], w) - self.px(3.0),
                    at(z[3], h) - self.px(3.0),
                );
                steel::plate(s, c, [self.px(6.0) as f32; 4], t.container_highest, &t, k);
                hits.push((c, Tap::Snap(task, *z)));
            }
        }
    }

    /// The windows to choose from: not those that only ask something for another.
    fn tasks(&self) -> Vec<Win> {
        let all = &self.desk.wins;
        let alone = |w: &&Win| !all.iter().any(|p| p.task == w.parent);
        all.iter().filter(alone).cloned().collect()
    }

    /// All windows, each as large as there is room for.
    fn draw_tasks(&mut self, s: &mut Surface, r: Rect, hits: &mut Vec<(Rect, Tap)>) {
        let (k, t) = (self.k, self.theme.clone());
        // The desktops, and how much is on each.
        let mut r = r;
        let n = self.spaces();
        if n > 1 {
            let (w, h, gap) = (self.px(118.0), self.px(34.0), self.px(8.0));
            let w = w.min((r.w - gap) / n as i32 - gap);
            let mut x = r.x + (r.w - n as i32 * (w + gap) + gap) / 2;
            for i in 0..n {
                let c = Rect::new(x, r.y + self.px(14.0), w, h);
                x += w + gap;
                let on = i == self.desk.space;
                let round = h as f32 / 2.0;
                if on {
                    steel::lit(s, c, [round; 4], &t, k);
                } else {
                    steel::plate(s, c, [round; 4], t.container_high, &t, k);
                }
                let text = match self.space_holds(i) {
                    0 => format!("Desktop {}", i + 1),
                    m => format!("Desktop {} · {m}", i + 1),
                };
                let l = (self.text).line(&text, 13.0 * k, Weight::Medium, w as f32 - 12.0 * k);
                let ink = if on { t.on_primary } else { t.text };
                let at = c.x as f32 + (w as f32 - l.width) / 2.0;
                let base = (c.y + h / 2) as f32 + 4.6 * k;
                self.text.draw(s, &l, at, base, solid(ink));
                hits.push((c, Tap::Space(i)));
            }
            let used = self.px(48.0);
            (r.y, r.h) = (r.y + used, r.h - used);
        }
        // The one in front comes first, and after it the one that was there before.
        let mut wins = self.tasks();
        wins.sort_by_key(|w| w.min);
        let shown = wins.iter().filter(|w| !w.min).count();
        wins[..shown].reverse();
        if wins.is_empty() {
            let l = (self.text).line("No open windows", 16.0 * k, Weight::Regular, r.w as f32);
            let x = r.x as f32 + (r.w as f32 - l.width) / 2.0;
            let y = (r.y + r.h / 2) as f32;
            return self.text.draw(s, &l, x, y, solid(t.text_dim));
        }
        let n = wins.len() as i32;
        let (gap, head) = (self.px(26.0), self.px(34.0));
        // As many columns as make them largest.
        let size = |c: i32| {
            let rows = (n + c - 1) / c;
            let w = (r.w - gap * (c + 1)) / c;
            let h = (r.h - gap * (rows + 1)) / rows - head;
            (w.min(h * 8 / 5), c)
        };
        let (_, cols) = (1..=n).map(size).max().unwrap_or((0, 1));
        let rows = (n + cols - 1) / cols;
        let cw = (r.w - gap * (cols + 1)) / cols;
        let ch = (r.h - gap * (rows + 1)) / rows;
        for (i, w) in wins.iter().enumerate() {
            let i = i as i32;
            // A last line that isn't full is in the middle.
            let here = (n - i / cols * cols).min(cols);
            let x0 = r.x + (r.w - here * cw - (here - 1) * gap) / 2;
            let cell = Rect::new(
                x0 + i % cols * (cw + gap),
                r.y + gap + i / cols * (ch + gap),
                cw,
                ch,
            );
            let room = (cell.w, cell.h - head);
            let z = (room.0 as f32 / w.rect.w.max(1) as f32)
                .min(room.1 as f32 / w.rect.h.max(1) as f32)
                .min(0.72);
            let (tw, th) = (
                ((w.rect.w as f32 * z) as i32)
                    .max(self.px(120.0))
                    .min(room.0.max(1)),
                ((w.rect.h as f32 * z) as i32).max(1),
            );
            let c = Rect::new(
                cell.x + (cell.w - tw) / 2,
                cell.y + (cell.h - head - th) / 2,
                tw,
                th + head,
            );
            let radius = round::by(self.px(14.0) as f32);
            s.soft_shadow(c, radius, self.px(14.0) as f32, self.px(5.0), 0.4);
            steel::plate(s, c, [radius; 4], t.container_high, &t, k);
            let f = self
                .face(app_id(&w.app))
                .resized(self.px(20.0), self.px(20.0));
            s.draw(
                &f,
                f.bounds(),
                c.x + self.px(10.0),
                c.y + (head - f.h) / 2,
                if w.min { 0.6 } else { 1.0 },
            );
            self.say(
                s,
                &w.title,
                13.0,
                Weight::Medium,
                (c.x + self.px(38.0), c.y + head / 2 + self.px(4.5)),
                (c.w - self.px(76.0)).max(1),
            );
            let inner = Rect::new(c.x, c.y + head, tw, th);
            if let Some((_, p)) = self.desk.view.thumbs.iter().find(|p| p.0 == w.task) {
                // Only its lower corners are round.
                let over = 2 * radius as i32;
                let mut low = Surface::new(tw, th + over);
                low.draw(&p.resized(tw, th), Rect::new(0, 0, tw, th), 0, over, 1.0);
                low.cut_corners(low.bounds(), radius);
                s.draw(&low, Rect::new(0, over, tw, th), inner.x, inner.y, 1.0);
            }
            steel::frame(s, c, radius, &t, k);
            hits.push((c, Tap::Raise(w.task)));
            let b = Rect::new(c.x + c.w - head, c.y, head, head);
            let g = icons::glyph("close", self.px(16.0), t.text_dim);
            s.draw(
                &g,
                g.bounds(),
                b.x + (b.w - g.w) / 2,
                b.y + (b.h - g.h) / 2,
                1.0,
            );
            let m = self.px(4.0);
            let b = Rect::new(b.x + m, b.y + m, b.w - 2 * m, b.h - 2 * m);
            hits.push((b, Tap::Close(w.task)));
        }
    }

    // --- what they do ----------------------------------------------------------

    pub(super) fn panel_press(&mut self, i: usize) {
        let Some((_, tap)) = self.desk.view.hits.get(i).cloned() else {
            return;
        };
        let stays = matches!(tap, Tap::Field | Tap::Close(_));
        let (menu, start) = (
            self.desk.panel == Panel::Menu,
            self.desk.panel == Panel::Start,
        );
        if !stays || menu {
            self.desk_shut();
        }
        match tap {
            Tap::Open(id) => self.desk_open(&id, ""),
            Tap::Field if start => self.desk_show(Panel::All),
            Tap::Field if self.desk.touch => self.show_keys(Typing::App),
            Tap::Field => {}
            Tap::All => self.desk_show(Panel::All),
            Tap::Lock => self.lock_now(),
            Tap::Power => self.open_menu(),
            Tap::Settings(page) => self.desk_open("settings", page),
            Tap::Dress => self.desk_open("settings", "Icons"),
            Tap::Raise(t) => self.desk_raise(t),
            Tap::Close(t) => self.desk_close(t),
            Tap::Min(t) => self.desk_min(t),
            Tap::Max(t) => self.desk_max(t),
            Tap::Snap(t, z) => self.desk_snap(t, z),
            Tap::Pin(id) => {
                let mut l = self.cfg.list("dock");
                l.push(id);
                self.desk_set("dock", l.into());
            }
            Tap::Hide(id) => {
                self.cfg.hide(&id, true);
                self.apps_again();
                self.actions.push(Action::Save(vec![
                    "hidden", "home", "homeAt", "folders", "dock",
                ]));
            }
            Tap::Uninstall(id) => self.show("prefs", &format!("Apps:{id}")),
            Tap::Unpin(id) => {
                let mut l = self.cfg.list("dock");
                l.retain(|a| *a != id);
                self.desk_set("dock", l.into());
            }
            Tap::Put(id) => {
                let mut l = self.cfg.list("home");
                l.push(id);
                self.desk_set("home", l.into());
            }
            Tap::Away(id) => {
                let mut l = self.cfg.list("home");
                l.retain(|a| *a != id);
                self.desk_set("home", l.into());
            }
            Tap::Card(kind) => {
                let mut l = self.cfg.list("deskCards");
                if l.iter().any(|c| c == kind) {
                    l.retain(|c| c != kind);
                } else {
                    l.push(kind.into());
                }
                self.desk_set("deskCards", l.into());
            }
            Tap::Tasks => self.desk_show(Panel::Tasks),
            Tap::Desktop => self.show_desktop(),
            Tap::Space(n) => {
                self.desk_go(n);
                // Its windows, to choose from.
                if self.desk.panel != Panel::Tasks {
                    self.desk_show(Panel::Tasks);
                }
            }
            Tap::Send(t, n) => self.desk_send(t, n),
            Tap::Layout => {
                let to = if self.desk_low() { "top" } else { "bottom" };
                self.desk_set("deskLayout", to.into());
            }
            Tap::Hides => {
                let on = self.cfg.on("dockHides");
                self.desk_set("dockHides", (!on).into());
            }
        }
    }
    /// A setting of the desktop, which shows at once.
    fn desk_set(&mut self, key: &'static str, to: serde_json::Value) {
        self.cfg.all.insert(key.into(), to);
        self.actions.push(Action::Save(vec![key]));
        self.measure();
        self.refresh_widgets();
        self.desk_again();
        self.desk_merge();
    }

    pub(super) fn panel_wheel(&mut self, down: f32) {
        if self.desk.panel != Panel::All || down == 0.0 {
            return;
        }
        let (at, most) = self.desk.view.scroll;
        let to = (at + down.signum() as i32).clamp(0, most);
        if to != at {
            self.desk.view.scroll.0 = to;
            self.panel_draw();
        }
    }
    /// A letter for the field, or the last one away.
    pub(crate) fn panel_type(&mut self, c: Option<char>) {
        match (self.desk.panel, c) {
            // Typing in the start menu searches.
            (Panel::Start, Some(_)) => self.desk_show(Panel::All),
            (Panel::All, _) => {}
            _ => return,
        }
        let v = &mut self.desk.view;
        match c {
            Some(c) => v.query.push(c),
            None => drop(v.query.pop()),
        }
        (v.scroll.0, v.pick) = (0, 0);
        self.panel_draw();
    }
    pub(crate) fn panel_enter(&mut self) {
        if let Some(i) = self.tap_of_pick() {
            self.panel_press(i);
        } else if self.desk.panel == Panel::All
            && let Some(a) = answer(&self.desk.view.query)
        {
            self.desk.view.query = a;
            self.panel_draw();
        }
    }
    pub(super) fn panel_arrow(&mut self, code: u16) {
        let v = &self.desk.view;
        let main = (v.hits.iter())
            .filter(|h| matches!(h.1, Tap::Open(_) | Tap::Raise(_)))
            .collect::<Vec<_>>();
        let n = main.len();
        if n == 0 {
            return;
        }
        // How many there are beside each other.
        let cols = main.iter().take_while(|h| h.0.y == main[0].0.y).count();
        let to = match code {
            105 => v.pick.checked_sub(1),
            106 => Some(v.pick + 1),
            103 => v.pick.checked_sub(cols),
            _ => Some(v.pick + cols),
        };
        match to {
            Some(to) if to < n => {
                self.desk.view.pick = to;
                self.desk.hover = Part::Nothing;
                self.panel_hover();
            }
            Some(_) if code == 108 => self.panel_wheel(1.0),
            None if code == 103 => self.panel_wheel(-1.0),
            _ => {}
        }
    }
    /// Opens a panel by its name, for pictures.
    pub fn desk_panel(&mut self, name: &str) {
        self.desk_show(match name {
            "start" => Panel::Start,
            "tasks" => Panel::Tasks,
            "notes" => return self.desk_shade(shade::Side::Notes),
            "control" => return self.desk_shade(shade::Side::Controls),
            _ => Panel::All,
        });
    }
    /// Writes into whatever takes letters now, for pictures.
    pub fn desk_write(&mut self, text: &str) {
        for c in text.chars() {
            if self.desk.panel != Panel::None {
                self.panel_type(Some(c));
            } else {
                self.desk_typed(Key::Char(c));
            }
        }
    }
    /// Alt and Tab: the windows, and in them the next one.
    pub(super) fn next_task(&mut self) {
        let n = self.tasks().len();
        if n == 0 {
            return;
        }
        if self.desk.panel != Panel::Tasks {
            self.desk_show(Panel::Tasks);
            self.desk.view.by_key = true;
            self.desk.view.pick = 1.min(n - 1);
        } else {
            self.desk.view.pick = (self.desk.view.pick + 1) % n;
            self.panel_hover();
        }
    }
}

/// The app of the list that a window belongs to.
pub(super) fn app_id(win: &str) -> &str {
    if win == "prefs" { "settings" } else { win }
}
