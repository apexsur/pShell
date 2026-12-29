// SPDX-License-Identifier: AGPL-3.0-or-later
//! Native settings with a cached scrolling layer and a row for every page (native/prefs.rs).
use super::*;

pub(super) const PANEL: &str = "@settings";
/// Each page: its name in prefs, symbol, title and what it holds.
pub const PAGES: [(&str, &str, &str, &str); 20] = [
    (
        "Network",
        "wifi",
        "Network",
        "Wi-Fi, airplane mode and mobile data",
    ),
    (
        "Bluetooth",
        "bluetooth",
        "Bluetooth",
        "Headphones, keyboards and more",
    ),
    (
        "Display",
        "light_mode",
        "Display",
        "Brightness, text size and sleep",
    ),
    (
        "Notifications",
        "notifications",
        "Sound and notifications",
        "Sounds, alerts and Do not disturb",
    ),
    (
        "Colour",
        "palette",
        "Wallpaper and colour",
        "Background, accent and style",
    ),
    ("Home", "home", "Home screen", "Grid, dock and search bar"),
    ("Apps", "apps", "Apps", "Hide or remove apps"),
    (
        "Desktop",
        "computer",
        "Desktop and tablet",
        "Windows, bars and the dock",
    ),
    ("Icons", "star", "Icons", "Size, shape and icon packs"),
    (
        "StatusBar",
        "smartphone",
        "Status bar",
        "Clock, battery and signal",
    ),
    (
        "QuickSettings",
        "apps",
        "Quick settings",
        "Choose tiles for the shade",
    ),
    (
        "Security",
        "fingerprint",
        "Lock screen",
        "PIN, password and fingerprint",
    ),
    ("Users", "group", "Users", "Accounts on this device"),
    ("Keys", "keyboard", "Keyboard", "Appearance and key size"),
    (
        "Gestures",
        "smartphone",
        "Gestures",
        "Back edges and navigation pill",
    ),
    ("Language", "language", "Language", "Apps and dates"),
    (
        "Terminal",
        "terminal",
        "Terminal",
        "Text size, extra keys and updates",
    ),
    ("Android", "android", "Android apps", "Waydroid"),
    (
        "Storage",
        "storage",
        "Storage",
        "What takes up space, and the trash",
    ),
    (
        "About",
        "info",
        "About this device",
        "Hardware, software and battery",
    ),
];
/// Where a new card starts.
pub const GROUPS: [&str; 6] = ["Display", "Home", "Security", "Keys", "Terminal", "Storage"];

/// Whether a search, in lower case, finds a page: by its name, what it holds, or words for what is on it.
pub fn finds(page: &str, name: &str, sub: &str, query: &str) -> bool {
    let tags = match page {
        "StatusBar" => {
            "battery percent number pill seconds time clock notch camera cutout punch hole s10 island"
        }
        "Desktop" => "taskbar mouse pointer laptop monitor start menu recent split",
        "Apps" => "uninstall delete hidden show programs packages",
        "Colour" => "accent material theme background corners round radius",
        "Home" => "labels apps rows columns date glance",
        "Display" => {
            "font family letters scale zoom display size resolution refresh rate hz mode monitor dark theme sleep timeout animations motion"
        }
        "Notifications" => "volume mute dnd",
        "Network" => "wifi cellular internet airplane",
        "Bluetooth" => "pair connect devices speaker mouse",
        "Keys" => "height borders typing show hide off never physical",
        "Gestures" => "swipe pill edges navigation three buttons home button back",
        "Security" => "security unlock fingerprint password pin",
        "Storage" => "disk space free full memory card sd usb trash delete clean cache",
        "About" => "reset serial kernel version storage memory",
        _ => "",
    };
    let (own, more) = (crate::tongue::say(name), crate::tongue::say(sub));
    format!("{page} {name} {sub} {tags} {own} {more}")
        .to_lowercase()
        .contains(&query)
}

/// Each page's own colour, as One UI gives them.
pub fn page_colour(page: &str, dark: bool) -> u32 {
    let c = match page {
        "Network" => 0x3e7bf6,
        "Bluetooth" => 0x2f6fe0,
        "Display" => 0xf0a630,
        "Notifications" => 0xe2574c,
        "Colour" => 0xd65aa6,
        "Home" => 0x5e8e3e,
        "Apps" => 0x7c6bd0,
        "Desktop" => 0x4f86a8,
        "Icons" => 0x8a63d2,
        "StatusBar" => 0x3d9c94,
        "QuickSettings" => 0x5b74d6,
        "Security" => 0x2e9e6b,
        "Users" => 0xe07a3f,
        "Keys" => 0x6b7a8f,
        "Gestures" => 0x4a90c2,
        "Language" => 0x2f8fb5,
        "Terminal" => 0x4a4f5a,
        "Android" => 0x3ddc84,
        "Storage" => 0x5f8f9e,
        _ => 0x7a7f88,
    };
    if dark { mix(c, 0x000000, 0.12) } else { c }
}

/// The plate below a page's symbol, in the page's own colour.
pub fn badge(s: &mut Surface, r: Rect, hue: u32, k: f32) {
    let radius = r.h as f32 * 0.32;
    steel::metal(s, r, [radius; 4], steel::tint(hue), false, k);
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Control {
    Page(&'static str),
    /// The list itself, to scroll it.
    List,
    Brightness,
    Volume,
    Back,
    Find,
}
use Control::*;
#[derive(Default)]
pub(super) struct Panel {
    pub(super) hits: Vec<(Rect, Control)>,
    pub(super) held: Option<(i32, Rect, Control)>,
    query: String,
    search: bool,
    pub(super) list_at: usize,
    pub(super) viewport: Rect,
    pub(super) roll: Roll,
    speed: Speed,
    last: f32,
    start: f32,
    dragging: bool,
    /// Where the list was before a page was opened.
    pub(super) saved: f32,
}

struct Row(&'static str, &'static str, String, Control);
impl Launcher {
    pub fn open_settings(&mut self) -> bool {
        self.launch("settings");
        self.front() == Some(PANEL)
    }
    /// Room for the list beside the page, as on Samsung's tablets.
    pub(super) fn two_panes(&self) -> bool {
        self.w as f32 / self.k >= 700.0 && self.h as f32 / self.k >= 600.0
    }
    pub(super) fn settings_shortcut(&mut self, page: &'static str) {
        if self.two_panes() {
            self.show("prefs", page);
        } else if self.open_settings() {
            self.visit(page);
        }
    }
    fn rows(&self) -> Vec<Row> {
        let query = self.panel.query.trim().to_lowercase();
        PAGES
            .iter()
            .filter(|(page, _, name, sub)| finds(page, name, sub, &query))
            .map(|&(p, i, n, s)| Row(i, n, s.into(), Page(p)))
            .collect()
    }
    fn visit(&mut self, page: &'static str) {
        self.hide_keys(true);
        let at = self.panel.roll.x;
        self.show("prefs", page);
        self.panel.saved = at;
    }
    pub(super) fn settings_back(&mut self) {
        if self.keys.to == Typing::Settings {
            let shown = self.keys_shown();
            self.hide_keys(false);
            if shown {
                return;
            }
        }
        if self.panel.search {
            self.panel.search = false;
            self.panel.query.clear();
            self.panel.roll = Roll::default();
        } else {
            self.stamp_list();
            return self.window_gone(PANEL);
        }
        self.draw_settings();
    }
    pub(super) fn settings_key(&mut self, k: Key) {
        if self.front() != Some(PANEL) {
            return;
        }
        match k {
            Key::Char(c) if self.panel.query.len() < 64 => self.panel.query.push(c),
            Key::Back => {
                self.panel.query.pop();
            }
            Key::Enter => {
                self.hide_keys(false);
                if let [Row(_, _, _, Page(p))] = self.rows().as_slice() {
                    self.visit(p)
                }
                return;
            }
            _ => return,
        }
        self.panel.roll = Roll::default();
        self.draw_settings();
    }
    pub(super) fn draw_settings(&mut self) {
        if self.front() != Some(PANEL) {
            return;
        }
        let area = self.app_area();
        let search = self.panel.search;
        let home = !search;
        let rows = self.rows();
        let k = self.k;
        let dp = |x: f32| (x * k).round() as i32;
        let fs = k * self.cfg.all["fontScale"]
            .as_f64()
            .unwrap_or(1.)
            .clamp(0.8, 1.5) as f32;
        let wide = self.w >= dp(880.);
        let pad = dp(if wide { 32. } else { 16. });
        let width = area.w - 2 * pad;
        let top = area.y;
        let t = &self.theme;
        let solid = |c| 0xff000000 | c;
        let mut list = std::mem::take(&mut self.layers[Id::List as usize].s);
        let s = &mut self.layers[Id::App as usize].s;
        if (s.w, s.h) != (self.w, self.h) {
            *s = Surface::new(self.w, self.h)
        }
        let hits = &mut self.panel.hits;
        hits.clear();
        let mut label =
            |s: &mut Surface, x: i32, y: i32, w: i32, size: f32, word: &str, ink: u32, weight| {
                let line = self.text.line(word, size * fs, weight, w as f32);
                self.text.draw(s, &line, x as f32, y as f32, solid(ink));
            };
        // Everything in one column, centred on wide screens.
        let col = width.min(dp(720.));
        let cx0 = (width - col) / 2;
        let mut left = pad;
        let tall = home && !wide && area.h >= dp(560.);
        let begin = if !home {
            80.
        } else if tall {
            154.
        } else {
            130.
        };
        self.head_fade = top + dp(begin);
        steel::page(s, area, self.head_fade, t);
        if !home {
            let back = Rect::new(pad + cx0, top + dp(12.), dp(44.), dp(44.));
            steel::plate(s, back, [round::by(22. * k); 4], t.container_high, t, k);
            let g = icons::glyph("arrow_back", dp(20.), t.text);
            s.draw(
                &g,
                g.bounds(),
                back.x + (back.w - g.w) / 2,
                back.y + (back.h - g.h) / 2,
                1.,
            );
            hits.push((back, Back));
            left += cx0 + back.w + dp(12.);
        }
        // One UI: a large title, low in a tall header on phones, then search and the account.
        let mut y = top + dp(8.);
        if home {
            label(
                s,
                pad + cx0 + dp(4.),
                top + dp(if tall { 62. } else { 44. }),
                width,
                if tall { 38. } else { 30. },
                "Settings",
                t.text,
                Weight::Strong,
            );
            y = top + dp(if tall { 88. } else { 64. });
        }
        {
            let inset = if home { 0 } else { left - pad - cx0 };
            let r = Rect::new(pad + cx0 + inset, y, col - inset, dp(52.));
            steel::groove(s, r, round::by(26. * k).min(r.h as f32 / 2.), t, k);
            let g = icons::glyph("search", dp(22.), t.text_dim);
            s.draw(&g, g.bounds(), r.x + dp(16.), r.y + dp(15.), 1.);
            label(
                s,
                r.x + dp(52.),
                r.y + dp(32.),
                r.w - dp(64.),
                16.,
                if self.panel.query.is_empty() {
                    "Search"
                } else {
                    &self.panel.query
                },
                if self.panel.query.is_empty() {
                    t.text_dim
                } else {
                    t.text
                },
                Weight::Regular,
            );
            hits.push((r, Find));
            y += r.h + dp(14.);
        }
        self.panel.list_at = hits.len();
        let viewport = Rect::new(pad, y, width, (area.y + area.h - y - dp(8.)).max(1));
        self.panel.viewport = viewport;
        // One column of cards, a group of pages on each, as One UI has it.
        let row = dp(68.).max((52. * fs) as i32);
        let between = dp(16.);
        let mut places = vec![];
        // Who is using the device comes first, as in One UI, and moves with the list.
        let card = Rect::new(cx0, 0, col, dp(84.));
        let mut at = if home { card.h + dp(14.) } else { 0 };
        for (i, r) in rows.iter().enumerate() {
            let Page(p) = r.3 else { continue };
            if i > 0 && GROUPS.contains(&p) {
                at += between;
            }
            places.push(at);
            at += row;
        }
        let height = (at + dp(8.)).max(viewport.h).min(MAX_SIDE);
        self.panel.roll.max = (height - viewport.h) as f32;
        self.panel.roll.x = self.panel.roll.x.clamp(0., self.panel.roll.max);
        // Short lists can be painted straight into the app. Search needs a
        // movable layer because the rising keyboard reduces the visible area.
        let scroll = height > viewport.h || search;
        let (ox, oy) = if scroll {
            (0, 0)
        } else {
            (viewport.x, viewport.y)
        };
        let canvas = if scroll {
            if (list.w, list.h) != (width, height) {
                list = Surface::new(width, height)
            }
            list.clear(list.bounds(), solid(t.surface));
            &mut list
        } else {
            &mut *s
        };
        if home {
            let me = crate::users::people::everyone().into_iter().find(|p| p.me);
            let picture = me.as_ref().and_then(crate::users::people::face);
            let name = me
                .map(|p| if p.full.is_empty() { p.name } else { p.full })
                .or_else(|| std::env::var("USER").ok())
                .unwrap_or_else(|| "You".into());
            let r = Rect::new(ox + card.x, oy, card.w, card.h);
            steel::plate(canvas, r, [round::by(26. * k); 4], t.plate, t, k);
            let d = dp(54.);
            let face = Rect::new(r.x + dp(16.), r.y + (r.h - d) / 2, d, d);
            steel::raised(canvas, face, d as f32 / 2., t, k);
            let picture = picture.and_then(|p| crate::native::pictures::round(&p, d));
            if let Some(p) = &picture {
                canvas.draw(p, p.bounds(), face.x, face.y, 1.);
            }
            let ink = if picture.is_some() { 0 } else { t.on_primary };
            let g = icons::glyph("person", dp(30.), ink);
            canvas.draw(
                &g,
                g.bounds(),
                face.x + (d - g.w) / 2,
                face.y + (d - g.h) / 2,
                1.,
            );
            for (y, size, word, ink, weight) in [
                (39., 20., name.as_str(), t.text, Weight::Strong),
                (
                    60.,
                    13.5,
                    "Account · Users and lock screen",
                    t.text_dim,
                    Weight::Regular,
                ),
            ] {
                let room = r.w - d - dp(72.);
                label(
                    canvas,
                    r.x + d + dp(32.),
                    r.y + dp(y),
                    room,
                    size,
                    word,
                    ink,
                    weight,
                );
            }
            let g = icons::glyph("chevron_right", dp(20.), t.text_dim);
            canvas.draw(
                &g,
                g.bounds(),
                r.x + r.w - dp(16.) - g.w,
                r.y + (r.h - g.h) / 2,
                1.,
            );
            let there = Rect::new(viewport.x + card.x, viewport.y, card.w, card.h);
            hits.push((there, Page("Users")));
        }
        if rows.is_empty() {
            label(
                canvas,
                dp(12.),
                dp(42.),
                width - dp(24.),
                16.,
                "No matching settings",
                t.text_dim,
                Weight::Regular,
            )
        }
        let n = rows.len();
        for (i, Row(icon, name, sub, control)) in rows.into_iter().enumerate() {
            let first = i == 0 || places[i] != places[i - 1] + row;
            let last = i + 1 == n || places[i + 1] != places[i] + row;
            let (x, y) = (ox + cx0, oy + places[i]);
            let r = Rect::new(x, y, col, row);
            steel::row(canvas, r, round::by(24. * k), (first, last), t.plate, t, k);
            let mid = y + r.h / 2;
            let d = dp(38.);
            let hue = page_colour(
                match control {
                    Page(p) => p,
                    _ => "",
                },
                self.cfg.on("dark"),
            );
            badge(canvas, Rect::new(x + dp(14.), mid - d / 2, d, d), hue, k);
            let g = icons::glyph(icon, dp(20.), 0xffffff);
            canvas.draw(
                &g,
                g.bounds(),
                x + dp(14.) + (d - g.w) / 2,
                mid - g.h / 2,
                1.,
            );
            if !last {
                canvas.fill(
                    Rect::new(x + dp(66.), y + r.h - 1, col - dp(84.), dp(0.6).max(1)),
                    color(t.text, if t.dark { 0.075 } else { 0.10 }),
                );
            }
            let g = icons::glyph("chevron_right", dp(20.), t.text_dim);
            canvas.draw(&g, g.bounds(), x + col - dp(14.) - g.w, mid - g.h / 2, 1.);
            let room = col - dp(106.);
            label(
                canvas,
                x + dp(66.),
                mid - (3. * fs) as i32,
                room,
                16.,
                name,
                t.text,
                Weight::Medium,
            );
            label(
                canvas,
                x + dp(66.),
                mid + (17. * fs) as i32,
                room,
                13.,
                &sub,
                t.text_dim,
                Weight::Regular,
            );
            hits.push((
                Rect::new(viewport.x + x - ox, viewport.y + y - oy, r.w, r.h),
                control,
            ));
        }
        if scroll {
            // Keep an opening snapshot. During search the list is already on its own plane.
            if !search || self.panel.roll.max == 0. {
                let start = self.panel.roll.x.round() as i32;
                for i in 0..viewport.h {
                    let dst = ((viewport.y + i) * s.w + pad) as usize;
                    let src = ((start + i) * width) as usize;
                    s.px[dst..dst + width as usize]
                        .copy_from_slice(&list.px[src..src + width as usize]);
                }
            }
            self.layers[Id::List as usize].set(list);
            self.bare = false;
        } else {
            self.layers[Id::List as usize].damage.clear();
        }
        self.drew(Id::App, area);
        self.draw_frame();
        self.settings_slider(Brightness);
        self.settings_slider(Volume);
    }
    pub(super) fn settings_slider(&mut self, c: Control) {
        if self.front() != Some(PANEL) {
            return;
        }
        let Some(&(r, _)) = self.panel.hits.iter().find(|h| h.1 == c) else {
            return;
        };
        let (v, g) = if c == Volume {
            (self.system.volume, "volume_up")
        } else {
            (self.system.brightness, "light_mode")
        };
        let s = &mut self.layers[Id::App as usize].s;
        s.clear(r, 0xff000000 | self.theme.surface);
        if let Some(v) = v {
            shade::slider(s, r, v, g, &self.theme, self.k);
        } else {
            let msg = if c == Volume {
                "Volume unavailable"
            } else {
                "Brightness unavailable"
            };
            let line = self
                .text
                .line(msg, 16. * self.k, Weight::Regular, r.w as f32);
            self.text.draw(
                s,
                &line,
                r.x as f32,
                (r.y + r.h * 2 / 3) as f32,
                0xff000000 | self.theme.text_dim,
            );
        }
        self.drew(Id::App, r);
    }

    pub(super) fn stamp_list(&mut self) {
        // Keep the visible slice while the whole app shrinks on the way home.
        let Some(p) = self.settings_list() else {
            return;
        };
        let (lower, upper) = self.layers.split_at_mut(Id::List as usize);
        let s = &mut lower[Id::App as usize].s;
        let list = &upper[0].s;
        for i in 0..p.to.h {
            let src = ((p.from.y + i) * list.w) as usize;
            let dst = ((p.to.y + i) * s.w + p.to.x) as usize;
            s.px[dst..dst + p.to.w as usize].copy_from_slice(&list.px[src..src + p.to.w as usize]);
        }
        self.drew(Id::App, p.to);
        self.bare = false;
    }
    fn list_height(&self) -> i32 {
        let v = self.panel.viewport;
        let bottom = self.h - self.keys.up.x.round() as i32;
        v.h.min(bottom - v.y).max(0)
    }
    /// Where the list is on the screen, and how long all of it is.
    pub(super) fn settings_whole(&self) -> Option<(Rect, i32)> {
        self.settings_list()?;
        Some((self.panel.viewport, self.layers[Id::List as usize].s.h))
    }
    pub(super) fn settings_list(&self) -> Option<Put> {
        if self.front() != Some(PANEL) || self.panel.roll.max == 0. {
            return None;
        }
        let v = self.panel.viewport;
        let height = self.list_height();
        // Past an end the list itself moves on, and the page shows where it was.
        let x = self.panel.roll.x.round() as i32;
        let y = x.min(self.layers[Id::List as usize].s.h - height).max(0);
        let past = (x - x.clamp(0, self.panel.roll.max as i32)).clamp(-height / 2, height / 2);
        let part = height - past.abs();
        (part > 0).then_some(Put {
            id: Id::List,
            from: Rect::new(0, y + past.max(0), v.w, part),
            to: Rect::new(v.x, v.y - past.min(0), v.w, part),
        })
    }
    pub(super) fn settings_tick(&mut self, dt: f32) -> bool {
        if self.front() != Some(PANEL) {
            return false;
        }
        let h = self.list_height();
        let p = &mut self.panel;
        if p.roll.max > 0. || p.search {
            p.roll.max = (self.layers[Id::List as usize].s.h - h).max(0) as f32;
            if p.held.is_none() {
                p.roll.step(dt)
            }
        }
        let (past, v) = (p.roll.x < 0. || p.roll.x > p.roll.max, p.viewport);
        let moving = p.roll.moving();
        if past {
            self.bare_page(v);
        }
        moving
    }
    pub(super) fn settings_touch(&mut self, what: Touch, id: i32, x: f32, y: f32) {
        let p = &mut self.panel;
        if what == Touch::Down && p.held.is_none() {
            let list = p.viewport.has(x, y);
            let dy = if list { p.roll.x.round() as i32 } else { 0 };
            let hit = p
                .hits
                .iter()
                .enumerate()
                .find(|(i, (r, _))| (*i >= p.list_at) == list && r.has(x, y + dy as f32));
            p.held = hit
                .map(|(_, &(r, c))| (id, Rect::new(r.x, r.y - dy, r.w, r.h), c))
                .or_else(|| list.then_some((id, p.viewport, List)));
            p.dragging = false;
            p.start = y;
            p.last = y;
            p.speed.start(self.clock, x, y);
            p.dragging = p.roll.x < -1. || p.roll.x > p.roll.max + 1.;
            p.roll.v = 0.;
        }
        let Some((finger, r, c)) = p.held else { return };
        if id != finger {
            return;
        }
        if matches!(what, Touch::Up | Touch::Cancel) {
            p.held = None
        }
        if what == Touch::Cancel {
            return;
        }
        if matches!(c, Brightness | Volume) {
            let v = ((x - r.x as f32 - r.h as f32 / 2.) / (r.w - r.h) as f32).clamp(0., 1.);
            let (slot, change) = if c == Volume {
                (&mut self.system.volume, Change::Volume(v))
            } else {
                (&mut self.system.brightness, Change::Brightness(v))
            };
            if slot.is_some_and(|old| (old - v).abs() > 0.001) {
                *slot = Some(v);
                self.actions.push(Action::Change(change));
                self.settings_slider(c);
            }
            return;
        }
        if p.start >= p.viewport.y as f32 && what == Touch::Move {
            p.speed.add(self.clock, x, y);
            p.dragging |= (p.start - y).abs() > 7. * self.k;
            if p.dragging {
                p.roll.drag(p.last - y);
                p.last = y;
            }
        }
        if what != Touch::Up {
            return;
        }
        if p.dragging {
            p.roll.v = if p.roll.max > 0. {
                -p.speed.get(self.clock).1
            } else {
                0.
            };
            return;
        }
        if !r.has(x, y) {
            return;
        }
        match c {
            Find => {
                self.panel.search = true;
                self.panel.roll = Roll::default();
                self.show_keys(Typing::Settings);
                self.draw_settings();
            }
            Back => self.settings_back(),
            Page(page) => self.visit(page),
            _ => {}
        }
    }
}
