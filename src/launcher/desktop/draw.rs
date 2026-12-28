// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the desktop looks: the wallpaper with its icons and cards, the windows' frames, and the two bars.

use super::panel::app_id;
use super::*;
use crate::launcher::shade::solid;

/// How far a window's shadow reaches, in dp.
pub(super) const SHADOW: f32 = 40.0;
/// How round a window's corners are.
const ROUND: f32 = 14.0;

/// How round they are on this screen.
pub(super) fn round(l: &Launcher) -> i32 {
    l.px(round::by(ROUND))
}

impl Launcher {
    /// Draws what changed, and says where. `windows` draws one app's windows into the part given.
    pub fn desk_paint(
        &mut self,
        damage: &[Rect],
        windows: &mut dyn FnMut(&mut Surface, Rect, Show),
    ) -> Option<Rect> {
        // Something of the shell's is on the layer: the desktop is drawn again when it leaves.
        if self.window.is_some() {
            self.fly_there();
            self.fly_drawn();
            self.desk.all = true;
            self.desk.dirty.clear();
            return None;
        }
        if std::mem::take(&mut self.desk.view.want) {
            self.take_thumbs(windows);
            self.panel_draw();
        }
        self.fly_take(windows);
        let screen = Rect::new(0, 0, self.w, self.h);
        let mut rects: Vec<Rect> = std::mem::take(&mut self.desk.dirty);
        rects.extend(damage.iter().copied());
        if std::mem::take(&mut self.desk.all) {
            rects = vec![screen];
        }
        let (mut l, mut t, mut r, mut b) = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for d in rects.iter().map(|d| d.clip(&screen)).filter(|d| !d.empty()) {
            (l, t, r, b) = (l.min(d.x), t.min(d.y), r.max(d.x + d.w), b.max(d.y + d.h));
        }
        if l >= r {
            return None;
        }
        let d = self.with_glass(Rect::new(l, t, r - l, b - t));
        if std::mem::take(&mut self.desk.stale) {
            self.draw_back();
        }
        let mut s = std::mem::take(&mut self.layers[Id::App as usize].s);
        if (s.w, s.h) != (self.w, self.h) {
            s = Surface::new(self.w, self.h);
        }
        self.paint_desk(&mut s, d, windows);
        self.fly_drawn();
        self.redraws += (d.w * d.h) as u64;
        self.layers[Id::App as usize].s = s;
        self.layers[Id::App as usize].opaque = true;
        self.layers[Id::App as usize].touch(d);
        if std::mem::take(&mut self.desk.back) {
            self.glass_again();
        }
        Some(d)
    }

    /// The window of another app that is over all others, and its place, while nothing needs to look at its picture
    /// or lies between it and the screen. The chip can draw that one, if it can.
    pub fn desk_live(&self) -> Option<(u32, Rect)> {
        let rests = self.desk.on
            && self.desk.fly.is_none()
            && !self.desk_covered()
            && !self.lock.on
            && !self.recents.on
            && self.desk.panel == Panel::None
            && self.shade.open.x <= 0.0
            && !self.shade.open.moving();
        let top = self.desk.wins.iter().rev().find(|w| !w.min)?;
        let theirs = self.desk.others.iter().any(|o| o.task == top.task);
        (rests && theirs).then_some((top.task, top.rect))
    }
    pub fn desk_hole(&self) -> Option<u32> {
        self.desk.hole
    }
    /// Leaves a window out of the picture from now on, or none.
    pub fn desk_leave_out(&mut self, task: Option<u32>) {
        let old = std::mem::replace(&mut self.desk.hole, task);
        if old != task {
            self.desk.back = old.is_some();
            for t in [old, task].into_iter().flatten() {
                if let Some(r) = self.desk.wins.iter().find(|w| w.task == t).map(|w| w.rect) {
                    self.dirty(r);
                }
            }
        }
    }
    /// What opened while a window was missing in the picture shows it, now that it is back.
    fn glass_again(&mut self) {
        if std::mem::take(&mut self.desk.page).is_some() {
            self.panel_draw();
        }
        if self.shade.soft.take().is_some() && self.shade.open.to > 0.0 {
            self.draw_shade();
        }
    }
    /// What has to be painted for what other apps have drawn: nothing for the window that the chip draws, but now and
    /// then the glass of the dock that it shines through.
    pub fn desk_beyond(&mut self, mut damage: Vec<Rect>, t: f64) -> Vec<Rect> {
        let hole = self.desk.hole;
        let Some(w) = self.desk.wins.iter().find(|w| Some(w.task) == hole) else {
            self.desk.seen_through.1 = false;
            return damage;
        };
        if !w.menus.is_empty() {
            return damage;
        }
        let r = w.rect;
        let far = self.glass_reach();
        let low = self.h - self.taskbar() - far;
        let shines = far > 0 && !w.full && self.dock_y() < self.h;
        let near = r.clip(&Rect::new(0, low, self.w, self.h - low));
        damage.retain(|d| {
            let inside = d.clip(&r) == *d;
            self.desk.seen_through.1 |= inside && shines && !d.clip(&near).empty();
            !inside
        });
        if self.desk.seen_through.1 && t - self.desk.seen_through.0 >= GLASS_AGAIN {
            self.desk.seen_through = (t, false);
            damage.push(near);
        }
        damage
    }

    /// From how far away light gets into the dock's glass.
    fn glass_reach(&self) -> i32 {
        let far = steel::look(Pane::Bar, &self.theme, self.k).spread * 3.0;
        if self.blurs() {
            far.ceil() as i32 + 1
        } else {
            0
        }
    }
    /// What has to be drawn again when `d` changes: the dock too, where its glass shows some of that.
    fn with_glass(&mut self, d: Rect) -> Rect {
        let (far, y) = (self.glass_reach(), self.h - self.taskbar());
        if d.y + d.h <= y - far {
            return d;
        }
        self.desk.glass = None;
        if self.dock_y() >= self.h || self.full_win().is_some() {
            return d;
        }
        let l = (d.x - far).max(0);
        let r = (d.x + d.w + far).min(self.w);
        let t = d.y.min(self.dock_y());
        Rect::new(l, t, r - l, self.h - t)
    }
    /// Keeps what is behind the dock, before that is drawn.
    fn keep_under(
        &mut self,
        s: &Surface,
        d: Rect,
        windows: &mut dyn FnMut(&mut Surface, Rect, Show),
    ) {
        let h = (self.taskbar() + self.glass_reach()).min(self.h);
        if (self.desk.under.w, self.desk.under.h) != (self.w, h) {
            self.desk.under = Surface::new(self.w, h);
        }
        let top = self.h - h;
        let r = d.clip(&Rect::new(0, top, self.w, h));
        for y in r.y..r.y + r.h {
            let (i, o) = ((y * s.w + r.x) as usize, ((y - top) * s.w + r.x) as usize);
            let n = r.w as usize;
            self.desk.under.px[o..o + n].copy_from_slice(&s.px[i..i + n]);
        }
        let hole = self
            .desk
            .wins
            .iter()
            .find(|w| self.desk.hole == Some(w.task));
        let Some((task, r)) = hole.map(|w| (w.task, w.rect.clip(&r))) else {
            return;
        };
        if r.empty() || !self.blurs() {
            return;
        }
        // Here the window that is left out of the picture has to be in it.
        let mut pic = Surface::new(self.w, self.h);
        pic.clear(r, solid(self.theme.surface));
        windows(&mut pic, r, Show::Window(task));
        let from = Rect::new(r.x, r.y - top, r.w, r.h);
        pic.draw(&self.desk.under, from, r.x, r.y, 1.0);
        for y in r.y..r.y + r.h {
            let (i, o) = (
                (y * pic.w + r.x) as usize,
                ((y - top) * pic.w + r.x) as usize,
            );
            let n = r.w as usize;
            self.desk.under.px[o..o + n].copy_from_slice(&pic.px[i..i + n]);
        }
    }
    /// The glass that all apps and all windows lie on, for the whole screen.
    pub(super) fn page_glass(&mut self) -> &Surface {
        let desk = &self.layers[Id::App as usize].s;
        let from = if (desk.w, desk.h) == (self.w, self.h) {
            desk
        } else {
            &self.wall
        };
        if self.desk.page.is_none() {
            let all = Rect::new(0, 0, self.w, self.h);
            self.desk.page = Some(self.behind_glass(from, all, Pane::Page, 0.86));
        }
        self.desk.page.get_or_insert_default()
    }

    /// A small picture of each window, for the task view.
    fn take_thumbs(&mut self, windows: &mut dyn FnMut(&mut Surface, Rect, Show)) {
        let mut out = vec![];
        for w in &self.desk.wins {
            // No larger than it can be shown.
            let z = (900.0 / w.rect.w.max(w.rect.h).max(1) as f32).min(1.0);
            let (tw, th) = (
                ((w.rect.w as f32 * z) as i32).max(1),
                ((w.rect.h as f32 * z) as i32).max(1),
            );
            if let Some(o) = self.desk.own.iter().find(|o| o.win.task == w.task) {
                out.push((w.task, o.pic.resized(tw, th)));
                continue;
            }
            // Other apps draw where they are on the screen.
            let mut all = Surface::new(self.w, self.h);
            let r = w.rect.clip(&all.bounds());
            all.clear(r, solid(self.theme.surface));
            windows(&mut all, r, Show::Window(w.task));
            let mut own = Surface::new(w.rect.w.max(1), w.rect.h.max(1));
            own.clear(own.bounds(), solid(self.theme.surface));
            own.draw(&all, r, r.x - w.rect.x, r.y - w.rect.y, 1.0);
            out.push((w.task, own.resized(tw, th)));
        }
        self.desk.view.thumbs = out;
    }

    /// The wallpaper with the icons and cards on it, on a layer that is never shown by itself.
    fn draw_back(&mut self) {
        let (w, h) = (self.w, self.h);
        let l = &mut self.layers[Id::Pages as usize].s;
        if (l.w, l.h) != (w, h) {
            *l = Surface::new(w, h);
        }
        let all = l.bounds();
        if (self.wall.w, self.wall.h) == (w, h) {
            l.px.copy_from_slice(&self.wall.px);
        } else {
            l.clear(all, solid(self.theme.surface));
        }
        let ink = self.ink();
        for (id, r) in self.desk_icons() {
            let top = r.y + self.px(8.0);
            self.draw_app(Id::Pages, &id, r.x + r.w / 2, top, r.w, Some(ink));
        }
        for (kind, r) in self.desk_cards() {
            self.paint_widget(Id::Pages, kind, r, None);
        }
    }

    fn paint_desk(
        &mut self,
        s: &mut Surface,
        d: Rect,
        windows: &mut dyn FnMut(&mut Surface, Rect, Show),
    ) {
        let back = &self.layers[Id::Pages as usize].s;
        for y in d.y..d.y + d.h {
            let i = (y * back.w + d.x) as usize;
            let n = d.w as usize;
            s.px[i..i + n].copy_from_slice(&back.px[i..i + n]);
        }
        if let Part::Icon(i) = self.desk.hover
            && let Some((_, r)) = self.desk_icons().get(i)
        {
            let m = self.px(6.0);
            let r = Rect::new(r.x + m, r.y, r.w - 2 * m, r.h - self.px(4.0));
            if !r.clip(&d).empty() {
                self.in_part(s, d, r, |_, s, r| {
                    s.round(r, 14.0 * t_k(r), color(0xffffff, 0.12));
                });
            }
        }
        let wins = self.desk.wins.clone();
        let full = self.full_win().map(|w| w.task);
        // Nothing below a window that fills the screen is seen.
        let from = full
            .and_then(|t| wins.iter().position(|w| w.task == t))
            .unwrap_or(0);
        let out = self.fly_out();
        let there = |w: &&Win| !w.min && out != Some(w.task);
        for w in wins[from..].iter().filter(there) {
            self.paint_window(s, d, w, windows);
        }
        self.desk
            .chrome
            .retain(|task, _| wins.iter().any(|w| w.task == *task));
        if full.is_some() {
            return;
        }
        if let Some(z) = self.desk.hint {
            let (m, z) = (self.px(6.0), self.zone_rect(z));
            let r = Rect::new(z.x + m, z.y + m, z.w - 2 * m, z.h - 2 * m);
            self.in_part(s, d, r, |l, s, r| {
                let radius = round::by(l.px(16.0) as f32);
                s.round(r, radius, color(l.theme.primary, 0.20));
                steel::frame(s, r, radius, &l.theme, l.k);
            });
        }
        self.keep_under(s, d, windows);
        self.paint_top(s, d);
        self.paint_dock(s, d);
        for w in wins.iter().filter(|w| !w.min) {
            for m in &w.menus {
                let m = m.clip(&d);
                if !m.empty() {
                    windows(s, m, Show::Menus(w.task));
                }
            }
        }
    }

    /// Draws something as a whole that may reach out of the part that is drawn: only what is inside stays.
    fn in_part(
        &mut self,
        s: &mut Surface,
        d: Rect,
        r: Rect,
        f: impl FnOnce(&mut Launcher, &mut Surface, Rect),
    ) {
        let part = r.clip(&d);
        if part.empty() {
            return;
        }
        let mut own = Surface::new(r.w, r.h);
        let all = own.bounds();
        f(self, &mut own, all);
        let from = Rect::new(part.x - r.x, part.y - r.y, part.w, part.h);
        s.draw(&own, from, part.x, part.y, 1.0);
    }

    pub(super) fn paint_window(
        &mut self,
        s: &mut Surface,
        d: Rect,
        w: &Win,
        windows: &mut dyn FnMut(&mut Surface, Rect, Show),
    ) {
        let (f, m) = (self.frame_of(w), self.px(SHADOW));
        let near = Rect::new(f.x - m, f.y - m, f.w + 2 * m, f.h + 2 * m);
        let part = near.clip(&d);
        if part.empty() {
            return;
        }
        if !w.full {
            // The frame, from its picture, cut to what changed.
            let hover = match self.desk.hover {
                Part::Close(x) | Part::Max(x) | Part::Min(x) if x == w.task => self.desk.hover,
                _ => Part::Nothing,
            };
            let key = format!(
                "{}x{} {} {} {} {hover:?}",
                f.w, f.h, w.title, w.front, w.max
            );
            let cached = match self.desk.chrome.remove(&w.task) {
                Some((k, c)) if k == key => c,
                _ => self.chrome(w),
            };
            s.draw(
                &cached,
                Rect::new(part.x - near.x, part.y - near.y, part.w, part.h),
                part.x,
                part.y,
                1.0,
            );
            self.desk.chrome.insert(w.task, (key, cached));
        }
        let inside = w.rect.clip(&d);
        if inside.empty() {
            return;
        }
        // The app's picture is a plain rectangle. What is outside of the round corners comes back after it.
        let round = if w.max || w.full {
            0
        } else {
            self.px(round::by(ROUND))
        };
        let g = w.rect;
        let corners: Vec<(Rect, bool, bool)> = [(false, true), (true, true)]
            .into_iter()
            .chain(
                (!w.bar)
                    .then_some([(false, false), (true, false)])
                    .into_iter()
                    .flatten(),
            )
            .map(|(right, low)| {
                let x = if right { g.x + g.w - round } else { g.x };
                let y = if low { g.y + g.h - round } else { g.y };
                (Rect::new(x, y, round, round), right, low)
            })
            .filter(|c| round > 0 && !c.0.clip(&inside).empty())
            .collect();
        let kept: Vec<Surface> = corners
            .iter()
            .map(|(c, ..)| {
                let mut k = Surface::new(c.w, c.h);
                let seen = c.clip(&inside);
                k.draw(s, seen, seen.x - c.x, seen.y - c.y, 1.0);
                k
            })
            .collect();
        if let Some(o) = self.desk.own.iter().find(|o| o.win.task == w.task) {
            let from = Rect::new(inside.x - g.x, inside.y - g.y, inside.w, inside.h);
            // While its size changes, its last picture is all there is.
            if from.clip(&o.pic.bounds()) != from {
                s.fill(inside, solid(self.theme.surface));
            }
            s.draw(&o.pic, from.clip(&o.pic.bounds()), inside.x, inside.y, 1.0);
        } else if self.desk.hole == Some(w.task) {
            // The chip draws it below this picture.
            s.clear(inside, 0);
        } else {
            // In the colour of the surface until the app has drawn.
            s.fill(inside, solid(self.theme.surface));
            windows(s, inside, Show::Window(w.task));
        }
        for ((c, right, low), k) in corners.iter().zip(&kept) {
            restore_corner(s, k, *c, *right, *low, &inside);
        }
        if round > 0 {
            // A hair of light along the edge, which the app covered.
            let (theme, k) = (self.theme.clone(), self.k);
            let whole = Rect::new(f.x, f.y, f.w, f.h);
            rim(s, whole, &inside, round, &theme, k);
        }
    }

    /// A window's frame with its shadow, drawn on its own, with nothing where the app's picture goes.
    fn chrome(&mut self, w: &Win) -> Surface {
        let t = self.theme.clone();
        let (k, bar) = (self.k, self.title_bar());
        let m = self.px(SHADOW);
        let f = self.frame_of(w);
        let mut s = Surface::new(f.w + 2 * m, f.h + 2 * m);
        let local = Rect::new(m, m, f.w, f.h);
        let round = if w.max {
            0.0
        } else {
            self.px(round::by(ROUND)) as f32
        };
        if !w.max {
            let (blur, alpha) = if w.front { (24.0, 0.50) } else { (13.0, 0.28) };
            s.soft_shadow(local, round, self.px(blur) as f32, self.px(7.0), alpha);
        }
        if w.bar {
            let title = Rect::new(m, m, f.w, bar);
            let (back, ink) = if w.front {
                (t.container_high, t.text)
            } else {
                (t.container, t.text_dim)
            };
            steel::plate(&mut s, title, [round, round, 0.0, 0.0], back, &t, k);
            // The app's icon and the name at the left, as on the title bars this is made after.
            let icon = self.px(20.0);
            let face = self.face(app_id(&w.app)).resized(icon, icon);
            s.draw(
                &face,
                face.bounds(),
                m + self.px(11.0),
                m + (bar - icon) / 2,
                if w.front { 1.0 } else { 0.7 },
            );
            let room = f.w - self.px(40.0) * 3 - self.px(56.0);
            let line = self
                .text
                .line(&w.title, 13.0 * k, Weight::Medium, room.max(1) as f32);
            let x = (m + self.px(39.0)) as f32;
            self.text
                .draw(&mut s, &line, x, (m + bar / 2) as f32 + 4.6 * k, solid(ink));
            for (i, part) in [Part::Close(w.task), Part::Min(w.task), Part::Max(w.task)]
                .into_iter()
                .enumerate()
            {
                let b = self.button_rect(local, i as i32);
                let lit = self.desk.hover == part;
                let d = self.px(28.0);
                let c = Rect::new(b.x + (b.w - d) / 2, b.y + (b.h - d) / 2, d, d);
                let mut ink = ink;
                if lit {
                    let close = matches!(part, Part::Close(_));
                    let c1 = if close {
                        ink = 0xff_ffff;
                        0xffc8_3a34
                    } else {
                        color(t.text, 0.12)
                    };
                    s.round(c, d as f32 / 2.0, c1);
                }
                let sign = match part {
                    Part::Close(_) => {
                        "M6.4 5 12 10.6 17.6 5 19 6.4 13.4 12 19 17.6 17.6 19 12 13.4 6.4 19 5 17.6 10.6 12 5 6.4Z"
                    }
                    Part::Min(_) => "M5 11h14v2H5Z",
                    // Two arrows, away from each other or towards.
                    _ if w.max => {
                        "M20 5.4 15.4 10H19v2h-7V5h2v3.6L18.6 4ZM4 18.6 8.6 14H5v-2h7v7h-2v-3.6L5.4 20Z"
                    }
                    _ => {
                        "M13 4h7v7h-2V7.4l-4.3 4.3-1.4-1.4L16.6 6H13ZM11 20H4v-7h2v3.6l4.3-4.3 1.4 1.4L7.4 18H11Z"
                    }
                };
                let g = glyph(sign, self.px(17.0), ink);
                s.draw(
                    &g,
                    g.bounds(),
                    b.x + (b.w - g.w) / 2,
                    b.y + (b.h - g.h) / 2,
                    1.0,
                );
            }
        }
        // Where the app draws: nothing here, so that only what changed has to be put together again.
        let h = local.y + local.h - (w.rect.y - f.y + m);
        s.clear(Rect::new(m, local.y + local.h - h, f.w, h), 0);
        if round > 0.0 {
            // But the shadow behind its round corners stays.
            let r = round as i32;
            let mut under = Surface::new(s.w, s.h);
            let (blur, alpha) = if w.front { (24.0, 0.50) } else { (13.0, 0.28) };
            under.soft_shadow(local, round, self.px(blur) as f32, self.px(7.0), alpha);
            let low = local.y + local.h - r;
            for (x, y) in [(m, low), (m + f.w - r, low), (m, m), (m + f.w - r, m)] {
                if y == low || !w.bar {
                    s.clear(Rect::new(x, y, r, r), 0);
                    s.draw(&under, Rect::new(x, y, r, r), x, y, 1.0);
                }
            }
        }
        s
    }

    // --- the bars ----------------------------------------------------------

    /// The bar at the top: the time and date at the left, the signs at the right. The wallpaper shows through.
    fn paint_top(&mut self, s: &mut Surface, d: Rect) {
        let h = self.desk_top();
        let bar = Rect::new(0, 0, self.w, h);
        if h == 0 || bar.clip(&d).empty() {
            return;
        }
        // Over all apps or all windows it belongs to them.
        if matches!(self.desk.panel, Panel::All | Panel::Tasks)
            && (self.wall.w, self.wall.h) == (self.w, self.h)
        {
            let part = bar.clip(&d);
            s.draw(self.page_glass(), part, part.x, part.y, 1.0);
        }
        for (i, r) in self.space_dots().into_iter().enumerate() {
            let on = i == self.desk.space as usize;
            let full = self.space_holds(i as u8) > 0;
            let hover = self.desk.hover == Part::Space(i as u8);
            let (ink, _) = self.ink();
            self.in_part(s, d, r, |l, s, r| {
                let (w, h) = (l.px(if on { 15.0 } else { 6.0 }), l.px(6.0));
                let c = Rect::new(r.x + (r.w - w) / 2, r.y + (r.h - h) / 2, w, h);
                let much = match (on, hover, full) {
                    (true, ..) => 0.95,
                    (_, true, _) => 0.8,
                    (.., true) => 0.6,
                    _ => 0.3,
                };
                s.round(c, h as f32 / 2.0, color(ink, much));
            });
        }
        let (notes, control) = self.ends();
        for (part, r, right) in [(Part::Notes, notes, false), (Part::Control, control, true)] {
            if r.clip(&d).empty() {
                continue;
            }
            let (ink, shade) = self.ink();
            self.in_part(s, d, r, |l, s, r| {
                let k = l.k;
                let used = if right {
                    l.paint_signs(s, r, ink)
                } else {
                    let mut x = r.x + l.px(16.0);
                    let g = l.bell(ink);
                    s.draw(&g, g.bounds(), x, r.y + (r.h - g.h) / 2, 1.0);
                    x += g.w + l.px(9.0);
                    let base = (r.y + r.h / 2) as f32 + 4.8 * k;
                    let (now, date) = (l.now.clone(), l.short_date());
                    let a = l.text.line(&date, 13.0 * k, Weight::Medium, r.w as f32);
                    let b = l.text.line(&now, 13.0 * k, Weight::Strong, r.w as f32);
                    if shade {
                        let dark = color(0, 0.35);
                        l.text.draw(s, &a, x as f32, base + k, dark);
                        let x = x as f32 + a.width + 8.0 * k;
                        l.text.draw(s, &b, x, base + k, dark);
                    }
                    l.text.draw(s, &a, x as f32, base, ink);
                    l.text.draw(s, &b, x as f32 + a.width + 8.0 * k, base, ink);
                    (a.width + b.width + 8.0 * k) as i32 + x + l.px(10.0)
                };
                let on = l.desk.hover == part
                    || l.shade.open.to > 0.0 && (l.shade.side == shade::Side::Controls) == right;
                if on {
                    let m = l.px(4.0);
                    let lit = if right {
                        Rect::new(r.x + r.w - used, r.y + m, used - l.px(6.0), r.h - 2 * m)
                    } else {
                        Rect::new(r.x + l.px(6.0), r.y + m, used - l.px(6.0), r.h - 2 * m)
                    };
                    s.round(lit, lit.h as f32 / 2.0, color(ink, 0.14));
                }
            });
        }
    }
    /// The bell, with a dot when there is something new.
    fn bell(&self, ink: u32) -> Surface {
        let px = self.px(17.0);
        let mut g = icons::glyph(
            if self.cfg.on("dnd") {
                "do_not_disturb_on"
            } else {
                "notifications"
            },
            px,
            ink & 0xff_ffff,
        );
        if !self.shade.notes.is_empty() {
            let d = self.px(6.5);
            g.round(
                Rect::new(px - d, 0, d, d),
                d as f32 / 2.0,
                solid(self.theme.lit[1]),
            );
        }
        g
    }
    /// The signs from the right end on. Returns how much of it they take.
    fn paint_signs(&mut self, s: &mut Surface, r: Rect, ink: u32) -> i32 {
        let from = r.x + r.w;
        let g = icons::glyph("tune", self.px(17.0), ink & 0xff_ffff);
        let mut x = from - self.px(16.0) - g.w;
        s.draw(&g, g.bounds(), x, r.y + (r.h - g.h) / 2, 1.0);
        for g in self.signs_now(ink).into_iter().flatten() {
            if x - g.w - self.px(10.0) < r.x {
                break;
            }
            x -= g.w + self.px(10.0);
            s.draw(&g, g.bounds(), x, r.y + (r.h - g.h) / 2, 1.0);
        }
        from - x + self.px(10.0)
    }

    /// The bar at the bottom: the start button and the search, the dock in the middle, and at the right the
    /// time and the signs if there is no bar at the top.
    fn paint_dock(&mut self, s: &mut Surface, d: Rect) {
        let (y, h) = (self.dock_y(), self.taskbar());
        let bar = Rect::new(0, y, self.w, h);
        // The names of icons show above it.
        let over = Rect::new(0, y - self.px(44.0), self.w, h + self.px(44.0));
        if over.clip(&d).empty() || y >= self.h {
            return;
        }
        let t = self.theme.clone();
        let k = self.k;
        if !bar.clip(&d).empty() {
            // Frosted, from what is there.
            let u = &self.desk.under;
            let at = Rect::new(0, u.h - h, self.w, h);
            if self.desk.glass.is_none() {
                let mut g = self.behind_glass(u, at, Pane::Bar, 0.72);
                let line = Rect::new(0, 0, at.w, self.px(1.0).max(1));
                g.fill(line, color(0xffffff, if t.dark { 0.13 } else { 0.75 }));
                self.desk.glass = Some(g);
            }
            if let Some(g) = &self.desk.glass {
                let part = bar.clip(&d);
                let from = Rect::new(part.x, part.y - y, part.w, part.h);
                s.draw(g, from, part.x, part.y, 1.0);
            }
        }
        let lit = |l: &Launcher, s: &mut Surface, r: Rect| {
            let m = l.px(4.0);
            let r = Rect::new(r.x + m / 2, r.y + m, r.w - m, r.h - 2 * m);
            s.round(r, l.px(12.0) as f32, color(l.theme.text, 0.12));
        };
        let start = self.start_rect();
        let on = self.desk.panel == Panel::Start || self.desk.hover == Part::Start;
        self.in_part(s, d, start, |l, s, r| {
            // A ring of metal.
            let o = l.px(if on { 27.0 } else { 25.0 });
            let a = Rect::new(r.x + (r.w - o) / 2, r.y + (r.h - o) / 2, o, o);
            steel::lit(s, a, [o as f32 / 2.0; 4], &t, k);
            let i = o - 2 * l.px(5.0);
            let b = Rect::new(r.x + (r.w - i) / 2, r.y + (r.h - i) / 2, i, i);
            let face = if t.dark { 0xff14_191e } else { 0xfff2_f5f8 };
            s.round(b, i as f32 / 2.0, face);
        });
        let field = self.search_rect();
        let on = self.desk.hover == Part::Search;
        self.in_part(s, d, field, |l, s, r| {
            let radius = r.h as f32 / 2.0;
            s.round(r, radius, color(t.text, if on { 0.14 } else { 0.08 }));
            let g = icons::glyph("search", l.px(17.0), t.text_dim);
            s.draw(&g, g.bounds(), r.x + l.px(13.0), r.y + (r.h - g.h) / 2, 1.0);
            let line = l.text.line("Search", 13.5 * k, Weight::Regular, r.w as f32);
            let base = (r.y + r.h / 2) as f32 + 4.8 * k;
            let x = (r.x + l.px(38.0)) as f32;
            l.text.draw(s, &line, x, base, solid(t.text_dim));
        });
        let row = self.dock_row();
        for (i, (item, r)) in row.iter().enumerate() {
            let hover = self.desk.hover == Part::Dock(i);
            self.in_part(s, d, *r, |l, s, r| match item {
                Dock::Line => {
                    let h = l.px(28.0);
                    let c = Rect::new(r.x + r.w / 2, r.y + (r.h - h) / 2, l.px(1.0).max(1), h);
                    s.fill(c, color(t.text, 0.25));
                }
                Dock::All | Dock::Tasks => {
                    let on = l.desk.panel == Panel::All && *item == Dock::All
                        || l.desk.panel == Panel::Tasks && *item == Dock::Tasks;
                    if hover || on {
                        lit(l, s, r);
                    }
                    let px = l.px(40.0).min(r.w - l.px(6.0));
                    let c = Rect::new(r.x + (r.w - px) / 2, r.y + (r.h - px) / 2, px, px);
                    let radius = px as f32 * 0.3;
                    steel::plate(s, c, [radius; 4], t.container_highest, &t, k);
                    let sign = if *item == Dock::All {
                        "M5 5h3.6v3.6H5ZM10.2 5h3.6v3.6h-3.6ZM15.4 5H19v3.6h-3.6ZM5 10.2h3.6v3.6H5ZM10.2 10.2h3.6v3.6h-3.6ZM15.4 10.2H19v3.6h-3.6ZM5 15.4h3.6V19H5ZM10.2 15.4h3.6V19h-3.6ZM15.4 15.4H19V19h-3.6Z"
                    } else {
                        "M6 4h9a2 2 0 0 1 2 2v1h1a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H9a2 2 0 0 1-2-2v-1H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Zm11 5v6a2 2 0 0 1-2 2H9v1h9V9Z"
                    };
                    let g = glyph(sign, px * 6 / 10, t.text);
                    s.draw(
                        &g,
                        g.bounds(),
                        c.x + (px - g.w) / 2,
                        c.y + (px - g.h) / 2,
                        1.0,
                    );
                }
                Dock::App(id, task) => {
                    let on = task.is_some() && l.front_is(id);
                    if hover || on {
                        lit(l, s, r);
                    }
                    let px = l.px(40.0).min(r.w - l.px(6.0));
                    let f = l.face(app_id(id));
                    let starts = (l.desk.starting.as_ref()).is_some_and(|s| s.0 == *id);
                    let f = f.resized(px, px);
                    let alpha = if starts { 0.5 } else { 1.0 };
                    s.draw(
                        &f,
                        f.bounds(),
                        r.x + (r.w - px) / 2,
                        r.y + (r.h - px) / 2 - l.px(1.0),
                        alpha,
                    );
                    if task.is_some() {
                        // A dot under what runs, a longer one under what is in front.
                        let (w, h) = (l.px(if on { 14.0 } else { 4.0 }), l.px(3.0).max(2));
                        let c = Rect::new(r.x + (r.w - w) / 2, r.y + r.h - l.px(6.5), w, h);
                        let ink = if on { t.primary } else { t.text_dim };
                        s.round(c, h as f32 / 2.0, solid(ink));
                    }
                }
            });
        }
        if self.desk_low() {
            let (notes, control) = self.ends();
            let on = self.desk.hover == Part::Control;
            self.in_part(s, d, control, |l, s, r| {
                let used = l.paint_signs(s, r, solid(t.text));
                if on {
                    let c = Rect::new(r.x + r.w - used, r.y, used - l.px(4.0), r.h);
                    lit(l, s, c);
                }
            });
            let on = self.desk.hover == Part::Notes;
            self.in_part(s, d, notes, |l, s, r| {
                if on {
                    lit(l, s, r);
                }
                let g = l.bell(solid(t.text));
                let right = r.x + r.w - l.px(12.0) - g.w;
                s.draw(&g, g.bounds(), right, r.y + (r.h - g.h) / 2, 1.0);
                let (now, date) = (l.now.clone(), l.short_date());
                let max = (right - r.x) as f32;
                let a = l.text.line(&now, 13.5 * k, Weight::Medium, max);
                let b = l.text.line(&date, 11.0 * k, Weight::Regular, max);
                let x = (right - l.px(9.0)) as f32;
                let mid = (r.y + r.h / 2) as f32;
                l.text
                    .draw(s, &a, x - a.width, mid - 1.5 * k, solid(t.text));
                l.text
                    .draw(s, &b, x - b.width, mid + 14.0 * k, solid(t.text_dim));
            });
        }
        if let Part::Dock(i) = self.desk.hover
            && self.desk.panel == Panel::None
            && let Some((item, r)) = row.get(i)
        {
            self.paint_name(s, d, item, *r);
        }
    }

    /// The name of what the mouse is on, above the dock.
    fn paint_name(&mut self, s: &mut Surface, d: Rect, item: &Dock, r: Rect) {
        let name = match item {
            Dock::All => "All apps".into(),
            Dock::Tasks => "Open windows".into(),
            Dock::App(id, t) => match self.label(app_id(id)) {
                n if n.is_empty() => t
                    .and_then(|t| self.win(t))
                    .map(|w| w.title.clone())
                    .unwrap_or_default(),
                n => n,
            },
            Dock::Line => return,
        };
        let k = self.k;
        let l = self.text.line(&name, 12.5 * k, Weight::Medium, 170.0 * k);
        let (w, h) = (l.width as i32 + self.px(22.0), self.px(28.0));
        let x = (r.x + (r.w - w) / 2).clamp(self.px(4.0), self.w - w - self.px(4.0));
        let at = Rect::new(x, r.y - h - self.px(7.0), w, h);
        self.in_part(s, d, at, |me, s, r| {
            let t = me.theme.clone();
            steel::plate(s, r, [me.px(9.0) as f32; 4], t.container_highest, &t, k);
            let x = r.x as f32 + (r.w as f32 - l.width) / 2.0;
            let base = (r.y + r.h / 2) as f32 + 4.4 * k;
            me.text.draw(s, &l, x, base, solid(t.text));
        });
    }
}

/// How round something is that is as large as an icon's cell.
fn t_k(r: Rect) -> f32 {
    r.w as f32 / 88.0
}

/// A sign of the desktop's own, from its outline on a field of 24.
fn glyph(path: &str, px: i32, ink: u32) -> Surface {
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#{:06x}" fill-rule="evenodd" d="{path}"/></svg>"##,
        ink & 0xff_ffff
    );
    icons::svg(svg.as_bytes(), px).unwrap_or_else(|| Surface::new(px, px))
}

/// Puts back what was outside of a round corner, with a smooth edge.
fn restore_corner(s: &mut Surface, kept: &Surface, c: Rect, right: bool, low: bool, d: &Rect) {
    let r = c.w as f32;
    for y in 0..c.h {
        for x in 0..c.w {
            let at = (c.x + x, c.y + y);
            if at.0 < d.x || at.1 < d.y || at.0 >= d.x + d.w || at.1 >= d.y + d.h {
                continue;
            }
            // From the middle of the circle.
            let dx = if right {
                x as f32 + 0.5
            } else {
                r - x as f32 - 0.5
            };
            let dy = if low {
                y as f32 + 0.5
            } else {
                r - y as f32 - 0.5
            };
            let out = (dx.hypot(dy) - r + 0.5).clamp(0.0, 1.0);
            if out <= 0.0 {
                continue;
            }
            let i = (at.1 * s.w + at.0) as usize;
            let (a, b) = (s.px[i], kept.at(x, y));
            let t = (out * 256.0) as u32;
            let mix = |sh: u32| (((a >> sh & 255) * (256 - t) + (b >> sh & 255) * t) >> 8) << sh;
            s.px[i] = mix(24) | mix(16) | mix(8) | mix(0);
        }
    }
}

/// The light along the edge of a window, over the app's picture and only there.
fn rim(s: &mut Surface, f: Rect, inside: &Rect, round: i32, t: &Theme, k: f32) {
    let w = (k.round() as i32).max(1);
    let c = if t.dark {
        color(0xffffff, 0.10)
    } else {
        color(0x000000, 0.10)
    };
    let end = f.y + f.h - round;
    for r in [
        Rect::new(f.x, inside.y, w, end - inside.y),
        Rect::new(f.x + f.w - w, inside.y, w, end - inside.y),
        Rect::new(f.x + round, f.y + f.h - w, f.w - 2 * round, w),
    ] {
        let r = r.clip(inside);
        if !r.empty() {
            s.fill(r, c);
        }
    }
}
