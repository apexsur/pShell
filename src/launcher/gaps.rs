// SPDX-License-Identifier: AGPL-3.0-or-later
//! Icons that come and go: on the home screen they grow and shrink in their place, in the dock the others move
//! together or make room, and in the app list the gap runs down row by row. Only those places are drawn: one cell,
//! the dock, or about one row at a time.

use super::*;

#[derive(Default)]
pub(super) struct Gaps {
    /// The icons as they were drawn last, on the pages and in the dock, and for which look of everything.
    pages: Vec<(String, Place)>,
    dock: Vec<(String, i32)>,
    loads: u32,
    pops: Vec<Pop>,
    slide: Option<(Vec<(String, i32)>, Spring)>,
    list: Option<Closing>,
}

/// An icon with its name that grows or shrinks.
struct Pop {
    /// Its place on the layer of the pages, and how far that is from its place on the screen.
    r: Rect,
    off: (i32, i32),
    pic: Surface,
    z: Spring,
    /// It was drawn on the lowest layer as well, where the icons are while something lies over them.
    low: bool,
}

/// The rows of the app list below an app that is gone.
struct Closing {
    /// Where they are on its layer, as they were and as they will be.
    on: Rect,
    old: Surface,
    new: Surface,
    /// The column of the gap in the first of them.
    column: i32,
    /// How many rows are done.
    done: Spring,
    drawn: f32,
}

fn cut(s: &Surface, r: Rect) -> Surface {
    let mut p = Surface::new(r.w, r.h);
    p.draw(s, r, 0, 0, 1.0);
    p
}

impl Launcher {
    /// The home screen is what one sees, and it rests.
    fn home_seen(&self) -> bool {
        !self.pane
            && !self.desk.on
            && self.window.is_none()
            && !self.lock.on
            && !self.recents.on
            && !self.edit.on
            && self.shade.open.x == 0.0
            && self.sheet.x == 0.0
            && !self.sheet.moving()
            && !self.page.moving()
            && crate::draw::motion::scale() > 0.0
    }
    /// The same for the app list.
    fn list_seen(&self) -> bool {
        self.window.is_none()
            && !self.lock.on
            && !self.recents.on
            && self.shade.open.x == 0.0
            && self.sheet.x == self.h as f32
            && !self.sheet.moving()
            && !self.roll.moving()
            && crate::draw::motion::scale() > 0.0
    }

    /// The pages were drawn with these icons.
    pub(super) fn pages_drawn(&mut self, with: Vec<(String, Place)>) {
        (self.gaps.pages, self.gaps.loads) = (with, self.loads);
    }
    /// The dock was drawn: where each of its icons is.
    pub(super) fn dock_drawn(&mut self) {
        let all = self.dock_all().into_iter().enumerate();
        self.gaps.dock = all.map(|(i, id)| (id, self.dock_cell(i).x)).collect();
        self.gaps.slide = None;
    }

    /// Draws the pages with other icons than before: those that are new grow, those that are gone shrink.
    pub(super) fn pages_change(&mut self) {
        self.pops_there();
        let (was, first) = (std::mem::take(&mut self.gaps.pages), self.first);
        let page = self.page_now();
        let can = self.home_seen() && self.gaps.loads == self.loads && !was.is_empty();
        let here = |l: &[(String, Place)]| -> Vec<(String, Place)> {
            l.iter().filter(|p| p.1.page == page).cloned().collect()
        };
        let (old, now) = (here(&was), here(&self.placed));
        let gone: Vec<_> = (old.iter())
            .filter(|o| !now.iter().any(|n| n.0 == o.0 || n.1 == o.1))
            .map(|o| self.pop_at(o.1))
            .collect();
        let gone: Vec<_> = gone
            .into_iter()
            .map(|r| (r, cut(&self.layers[Id::Pages as usize].s, r)))
            .collect();
        self.draw_pages();
        let new: Vec<_> = (now.iter())
            .filter(|n| !self.in_the_air(&n.0) && !old.iter().any(|o| o.0 == n.0))
            .map(|n| self.pop_at(n.1))
            .collect();
        if !can || self.first != first || gone.len() + new.len() > 4 {
            return;
        }
        let off = ((page - first) as i32 * self.w, -self.d.pages.y);
        let mut add = |r, pic, from, to: f32| {
            let mut z = Spring::new(from, 22.0, 0.004);
            if to > 0.0 {
                z = z.bouncy(0.7);
            }
            z.go(to, 0.0);
            self.gaps.pops.push(Pop {
                r,
                off,
                pic,
                z,
                low: false,
            });
        };
        for (r, pic) in gone {
            add(r, pic, 1.0, 0.0);
        }
        for r in new {
            let pic = cut(&self.layers[Id::Pages as usize].s, r);
            add(r, pic, 0.5, 1.0);
        }
        self.pops_draw();
    }
    /// The place of an icon and its name, on the layer of the pages.
    fn pop_at(&self, p: Place) -> Rect {
        let (c, m) = (self.cell(p), self.px(4.0));
        let (y, x) = (
            self.icon_top(c),
            (p.page - self.first) as i32 * self.w + c.x,
        );
        let h = self.d.icon + self.px(28.0);
        Rect::new(x, y - m, c.w, h + m).clip(&Rect::new(x, c.y, c.w, c.h))
    }
    fn pops_draw(&mut self) {
        let mut pops = std::mem::take(&mut self.gaps.pops);
        for p in &mut pops {
            self.pop_draw(p);
        }
        self.gaps.pops = pops;
    }
    fn pop_draw(&mut self, p: &mut Pop) {
        // The name goes along with the icon, whose middle stays.
        let mut pic = Surface::new(p.r.w, p.r.h);
        let z = p.z.x;
        if z == 1.0 {
            pic = p.pic.clone();
        } else if z > 0.0 {
            let (w, h) = ((p.r.w as f32 * z) as i32, (p.r.h as f32 * z) as i32);
            let small = p.pic.resized(w.max(1), h.max(1));
            let mid = self.d.icon as f32 / 2.0 + self.px(4.0) as f32;
            let y = (mid * (1.0 - z)).round() as i32;
            pic.draw(&small, small.bounds(), (p.r.w - w) / 2, y, 1.0);
        }
        let s = &mut self.layers[Id::Pages as usize].s;
        s.clear(p.r, 0);
        s.draw(&pic, pic.bounds(), p.r.x, p.r.y, 1.0);
        self.behind_ok = false;
        self.drew(Id::Pages, p.r);
        let low = self.flat.is_some();
        if low || p.low {
            let r = Rect::new(p.r.x - p.off.0, p.r.y - p.off.1, p.r.w, p.r.h);
            self.wipe(r);
            if low {
                self.layers[0].s.draw(&pic, pic.bounds(), r.x, r.y, 1.0);
            }
            self.drew(Id::Base, r);
        }
        p.low = low;
    }
    fn pops_there(&mut self) {
        for mut p in std::mem::take(&mut self.gaps.pops) {
            let to = p.z.to;
            p.z.jump(to);
            self.pop_draw(&mut p);
        }
    }
    /// The pages are drawn again: whatever grew there is there.
    pub(super) fn pops_gone(&mut self) {
        for p in std::mem::take(&mut self.gaps.pops) {
            if p.low {
                let r = Rect::new(p.r.x - p.off.0, p.r.y - p.off.1, p.r.w, p.r.h);
                self.wipe(r);
                self.drew(Id::Base, r);
            }
        }
    }

    /// The dock was just drawn with other icons than before: from where they were they go to their places.
    pub(super) fn dock_change(&mut self, was: Vec<(String, i32)>) {
        self.gaps.slide = None;
        if !self.home_seen() || was.is_empty() || self.gaps.dock.is_empty() || was == self.gaps.dock
        {
            return;
        }
        // Glass is worked out for each place anew: too much for every frame.
        let face = self.face(&was[0].0);
        if self.icon_glass(&face, (0, 0), true).is_some() {
            return;
        }
        let mut p = Spring::new(0.0, 19.0, 0.004).bouncy(0.8);
        p.go(1.0, 0.0);
        self.gaps.slide = Some((was, p));
        self.dock_draw();
    }
    pub(super) fn dock_was(&self) -> Vec<(String, i32)> {
        self.gaps.dock.clone()
    }
    fn dock_draw(&mut self) {
        let slide = self.gaps.slide.take();
        let (d, m, icon) = (self.d.dock, self.px(4.0), self.d.icon);
        let top = d.y + self.px(8.0);
        let r = Rect::new(0, top - m, self.w, icon + 2 * m);
        self.wipe(r);
        self.dock_line();
        let part = slide.as_ref().map_or(1.0, |s| s.1.x);
        let was = slide.as_ref().map_or(&[][..], |s| &s.0);
        let now = self.gaps.dock.clone();
        let w = self.dock_cell(0).w;
        let wide = |n: usize| (d.w / n.max(1) as i32).min(self.px(112.0));
        // Where the cells were, their middle was elsewhere too.
        let shift = (wide(was.len()) - w) / 2;
        for (id, x) in was.iter().filter(|o| !now.iter().any(|n| n.0 == o.0)) {
            self.dock_icon(id, x + shift + w / 2, top, 1.0 - part);
        }
        for (id, x) in &now {
            match was.iter().find(|o| o.0 == *id) {
                Some((_, from)) if part != 1.0 => {
                    let from = from + shift;
                    let x = from + ((x - from) as f32 * part).round() as i32;
                    self.draw_app(Id::Base, id, x + w / 2, top, w, None);
                }
                None if part != 1.0 => self.dock_icon(id, x + w / 2, top, part),
                _ => self.draw_app(Id::Base, id, x + w / 2, top, w, None),
            }
        }
        self.behind_ok = false;
        self.drew(Id::Base, r);
        self.gaps.slide = slide;
    }
    /// One that comes or goes, at this part of its size.
    fn dock_icon(&mut self, id: &str, cx: i32, top: i32, z: f32) {
        let icon = self.d.icon;
        let n = ((icon as f32 * z) as i32).min(icon + self.px(4.0));
        if n > 1 {
            let f = self.face(id).resized(n, n);
            let y = top + (icon - n) / 2;
            self.layers[0].s.draw(&f, f.bounds(), cx - n / 2, y, 1.0);
        }
    }

    /// Before the app list is drawn without an app: how it looks. The place is that of the first row that changes.
    pub(super) fn list_was(&self) -> Option<(Vec<String>, Surface, i32, i32)> {
        if self.pane || self.desk.on || !self.list_seen() || self.stamped {
            return None;
        }
        let y = self.roll.x as i32;
        let r = Rect::new(0, y, self.w, self.h);
        let s = &self.layers[Id::Sheet as usize].s;
        let ids = self.listed.iter().map(|i| self.entry(*i).id.clone());
        Some((ids.collect(), cut(s, r.clip(&s.bounds())), y, self.d.dcols))
    }
    /// It was drawn again: if just one app is gone, the others close the gap.
    pub(super) fn list_change(&mut self, was: Option<(Vec<String>, Surface, i32, i32)>) {
        let Some((ids, old, y, cols)) = was else {
            return;
        };
        let now: Vec<_> = self.listed.iter().map(|i| &self.entry(*i).id).collect();
        let Some(at) = (0..ids.len()).find(|i| now.get(*i) != Some(&&ids[*i])) else {
            return;
        };
        let one = now.len() + 1 == ids.len()
            && now[at..].iter().zip(&ids[at + 1..]).all(|(a, b)| *a == b);
        if !one || !self.list_seen() || self.roll.x as i32 != y || self.d.dcols != cols {
            return;
        }
        let row = self.slot(at).y;
        let seen = Rect::new(
            0,
            y + self.d.head,
            self.w,
            self.h - self.d.head - self.foot(),
        );
        let s = &self.layers[Id::Sheet as usize].s;
        let end = self.slot(ids.len() - 1).y + self.d.cell;
        let on = Rect::new(0, row, self.w, end - row)
            .clip(&seen)
            .clip(&s.bounds());
        // One that is only half to be seen, or not at all.
        if on.y != row || on.empty() {
            return;
        }
        let rows = (on.h + self.d.cell - 1) / self.d.cell;
        let mut done = Spring::new(0.0, 15.0, 0.02);
        done.go(rows as f32, 0.0);
        let shown = Rect::new(0, on.y - y, on.w, on.h);
        self.gaps.list = Some(Closing {
            on,
            old: cut(&old, shown),
            new: cut(s, on),
            column: at as i32 % cols,
            done,
            drawn: -1.0,
        });
        // The rows below are still as they were.
        self.list_rows(0.0, true);
    }
    /// Draws the rows that moved since the last time, or all of them.
    fn list_rows(&mut self, to: f32, all: bool) {
        let Some(mut c) = self.gaps.list.take() else {
            return;
        };
        let (cell, on) = (self.d.cell, c.on);
        let side = self.d.margin;
        let wide = (self.w - 2 * side) / self.d.dcols;
        for i in 0..(on.h + cell - 1) / cell {
            let part = |v: f32| (v - i as f32).clamp(0.0, 1.0);
            let p = part(to);
            if !all && part(c.drawn) == p {
                continue;
            }
            let from = Rect::new(0, i * cell, on.w, cell.min(on.h - i * cell));
            let mut row = Surface::new(from.w, from.h);
            // What is left of the gap stays. Right of it all go one place to the left, and the first one leaves.
            let gap = if i == 0 { side + c.column * wide } else { 0 };
            let by = ((1.0 - p) * wide as f32).round() as i32;
            row.draw(
                &c.new,
                Rect::new(gap, from.y, from.w - gap, from.h),
                gap + by,
                0,
                1.0,
            );
            if i == 0 {
                row.clear(Rect::new(0, 0, gap, from.h), 0);
                row.draw(&c.new, Rect::new(0, from.y, gap, from.h), 0, 0, 1.0);
            } else {
                let first = Rect::new(side, from.y, wide, from.h);
                if p < 1.0 {
                    row.clear(Rect::new(0, 0, side + by, from.h), 0);
                    row.draw(&c.old, first, side + by - wide, 0, 1.0);
                }
            }
            let r = Rect::new(0, on.y + from.y, from.w, from.h);
            self.sheet_back(r);
            let s = &mut self.layers[Id::Sheet as usize].s;
            s.draw(&row, row.bounds(), r.x, r.y, 1.0);
            self.drew(Id::Sheet, r);
        }
        c.drawn = to;
        self.gaps.list = Some(c);
    }
    /// The list was drawn as a whole: nothing of it moves any more.
    pub(super) fn list_drawn(&mut self) {
        self.gaps.list = None;
    }

    /// All icons are at their places at once.
    pub(super) fn gaps_there(&mut self) {
        self.pops_there();
        if self.gaps.slide.take().is_some() {
            self.dock_draw();
        }
        if let Some(to) = self.gaps.list.as_ref().map(|c| c.done.to) {
            self.list_rows(to, false);
            self.gaps.list = None;
        }
    }
    #[cfg(test)]
    pub(super) fn gaps_move(&self) -> bool {
        let g = &self.gaps;
        !g.pops.is_empty() || g.slide.is_some() || g.list.is_some()
    }
    /// True while icons move together, or grow or shrink.
    pub(super) fn gaps_tick(&mut self, dt: f32) -> bool {
        let g = &self.gaps;
        if g.pops.is_empty() && g.slide.is_none() && g.list.is_none() {
            return false;
        }
        let seen = if g.list.is_some() {
            self.list_seen()
        } else {
            self.home_seen()
        };
        if !seen {
            self.gaps_there();
            return false;
        }
        for p in &mut self.gaps.pops {
            p.z.step(dt);
            if p.z.to == 0.0 && p.z.x < 0.12 {
                p.z.jump(0.0);
            }
        }
        self.pops_draw();
        self.gaps.pops.retain(|p| p.z.moving());
        if let Some((_, p)) = &mut self.gaps.slide {
            p.step(dt);
            let moves = p.moving();
            self.dock_draw();
            if !moves {
                self.gaps.slide = None;
            }
        }
        if let Some(c) = &mut self.gaps.list {
            c.done.step(dt);
            let (x, moves) = (c.done.x, c.done.moving());
            self.list_rows(x, false);
            if !moves {
                self.gaps.list = None;
            }
        }
        let g = &self.gaps;
        g.pops.iter().any(|p| p.z.moving()) || g.slide.is_some() || g.list.is_some()
    }
}
