// SPDX-License-Identifier: AGPL-3.0-or-later
//! Windows that open, close, are put away or get another place move there. A picture of the window is taken once
//! and moves on a layer of its own; the desktop is drawn without it meanwhile, and with it when it is there.

use super::*;

pub(super) struct Fly {
    task: u32,
    /// The part of the screen its picture was taken of, and its frame in that. None until it is taken.
    pic: Option<(Rect, Rect)>,
    /// Its frame where it started and where it goes, and how far it is.
    from: [f32; 4],
    to: [f32; 4],
    way: Spring,
    /// It isn't there any more when it arrives.
    leaves: bool,
    /// It is there: it moves until the desktop is drawn with it.
    there: bool,
}

fn floats(r: Rect) -> [f32; 4] {
    [r.x as f32, r.y as f32, r.w as f32, r.h as f32]
}

impl Fly {
    fn now(&self) -> [f32; 4] {
        let p = if self.there { 1.0 } else { self.way.x };
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * p)
    }
}

impl Launcher {
    /// Nothing lies over the windows, and no window follows the mouse.
    fn flies(&self) -> bool {
        self.desk.on
            && !self.desk.loading
            && !self.desk_covered()
            && !self.lock.on
            && !self.recents.on
            && self.desk.panel == Panel::None
            && self.desk.drag.is_none()
            && self.shade.open.x <= 0.0
            && !self.shade.open.moving()
            && self.keys.up.x == 0.0
            && crate::draw::motion::scale() > 0.0
    }
    /// Where a window comes from and is put away: its app in the dock.
    fn fly_home(&self, w: &Win) -> [f32; 4] {
        let row = self.dock_row();
        let icon = row
            .iter()
            .find(|d| matches!(&d.0, Dock::App(id, _) if same_app(&w.app, id)));
        match icon {
            Some((_, r)) if w.parent == 0 => {
                let ((x, y), d) = (r.middle(), self.px(40.0) as f32);
                [x - d / 2.0, y - d / 2.0, d, d]
            }
            _ => self.fly_small(w),
        }
    }
    /// It gets small where it is.
    fn fly_small(&self, w: &Win) -> [f32; 4] {
        let [x, y, w, h] = floats(self.frame_of(w));
        [x + w * 0.35, y + h * 0.35, w * 0.3, h * 0.3]
    }

    /// The windows are others now. If that is one that came, went or got another place, it moves.
    pub(super) fn fly_starts(&mut self, old: &[Win]) {
        let (snaps, hops) = (self.desk.snaps.take(), std::mem::take(&mut self.desk.hops));
        let new = self.desk.wins.clone();
        let top = |l: &[Win]| l.iter().rev().find(|w| !w.min).cloned();
        let seen = |l: &[Win], t: u32| l.iter().any(|w| w.task == t && !w.min);
        let came = new.iter().filter(|w| !w.min && !seen(old, w.task)).count();
        let left = old.iter().filter(|w| !w.min && !seen(&new, w.task)).count();
        let (was, is) = (top(old), top(&new));
        if hops || !self.flies() || old.iter().chain(&new).any(|w| w.full && !w.min) {
            return self.fly_there();
        }
        let now = |l: &Launcher, w: &Win| {
            let f = l.desk.fly.as_ref().filter(|f| f.task == w.task);
            f.map(Fly::now)
        };
        match (came, left) {
            (1, 0) => {
                let Some(w) = is.filter(|w| !seen(old, w.task)) else {
                    return self.fly_there();
                };
                let from = now(self, &w).unwrap_or_else(|| self.fly_home(&w));
                let to = floats(self.frame_of(&w));
                self.fly_go(w.task, from, to, false);
            }
            (0, 1) => {
                let Some(w) = was.filter(|w| !seen(&new, w.task) && w.menus.is_empty()) else {
                    return self.fly_there();
                };
                let there = new.iter().any(|n| n.task == w.task);
                let from = now(self, &w).unwrap_or_else(|| floats(self.frame_of(&w)));
                if there {
                    let to = self.fly_home(&w);
                    return self.fly_go(w.task, from, to, true);
                }
                // Its app may be gone already: what the desktop shows of it is all there is.
                let pic = match self.desk.fly.take().filter(|f| f.task == w.task) {
                    Some(f) => f.pic,
                    None => self.fly_cut(&w),
                };
                let to = self.fly_small(&w);
                if pic.is_some() {
                    self.fly_go(w.task, from, to, true);
                }
                if let Some(f) = &mut self.desk.fly {
                    f.pic = pic;
                }
            }
            (0, 0) => {
                let Some(w) = is else { return };
                let before = old.iter().find(|o| o.task == w.task);
                let other = before
                    .filter(|o| o.rect != w.rect && (o.max != w.max || snaps == Some(w.task)));
                if let Some(o) = other {
                    let from = now(self, &w).unwrap_or_else(|| floats(self.frame_of(o)));
                    let to = floats(self.frame_of(&w));
                    self.fly_go(w.task, from, to, false);
                } else if (self.desk.fly.as_ref()).is_some_and(|f| !f.leaves && f.task != w.task) {
                    self.fly_there();
                }
            }
            _ => self.fly_there(),
        }
    }
    fn fly_go(&mut self, task: u32, from: [f32; 4], to: [f32; 4], leaves: bool) {
        // One that is still on its way is at its place at once.
        self.fly_there();
        let mut way = if leaves {
            Spring::new(0.0, 21.0, 0.004)
        } else {
            Spring::new(0.0, 18.0, 0.002).bouncy(0.85)
        };
        way.go(1.0, 0.0);
        self.desk.fly = Some(Fly {
            task,
            pic: None,
            from,
            to,
            way,
            leaves,
            there: false,
        });
    }
    /// A window as the desktop shows it, with its frame.
    fn fly_cut(&mut self, w: &Win) -> Option<(Rect, Rect)> {
        let all = Rect::new(0, 0, self.w, self.h);
        let (f, app) = (self.frame_of(w), &self.layers[Id::App as usize].s);
        if self.desk.hole == Some(w.task)
            || !self.desk.chrome.contains_key(&w.task)
            || app.bounds() != all
        {
            return None;
        }
        let at = f.clip(&all);
        let mut own = Surface::new(f.w, f.h);
        own.draw(app, at, at.x - f.x, at.y - f.y, 1.0);
        if !w.max {
            own.cut_corners(own.bounds(), draw::round(self) as f32);
        }
        let mut s = Surface::new(at.w, at.h);
        let from = Rect::new(at.x - f.x, at.y - f.y, at.w, at.h);
        s.draw(&own, from, 0, 0, 1.0);
        self.redraws += (at.w * at.h) as u64;
        self.layers[Id::Slip as usize].set(s);
        Some((at, f))
    }
    /// Before the desktop is drawn: takes the picture of a window that has none yet.
    pub(super) fn fly_take(&mut self, windows: &mut dyn FnMut(&mut Surface, Rect, Show)) {
        let task = match &self.desk.fly {
            Some(f) if f.pic.is_none() && !f.there => f.task,
            _ => return,
        };
        let Some(w) = self.win(task).cloned() else {
            return self.fly_gone();
        };
        let all = Rect::new(0, 0, self.w, self.h);
        let (f, m) = (self.frame_of(&w), self.px(draw::SHADOW));
        let at = Rect::new(f.x - m, f.y - m, f.w + 2 * m, f.h + 2 * m).clip(&all);
        if at.empty() {
            return self.fly_gone();
        }
        let mut s = Surface::new(self.w, self.h);
        // The chip doesn't draw it now.
        let hole = self.desk.hole.take();
        self.paint_window(&mut s, at, &w, windows);
        self.desk.hole = hole;
        let mut pic = Surface::new(at.w, at.h);
        pic.draw(&s, at, 0, 0, 1.0);
        self.redraws += (at.w * at.h) as u64;
        self.layers[Id::Slip as usize].set(pic);
        if let Some(fly) = &mut self.desk.fly {
            fly.pic = Some((at, f));
        }
    }
    /// The window that is not drawn with the others now.
    pub(super) fn fly_out(&self) -> Option<u32> {
        let f = self.desk.fly.as_ref()?;
        (f.pic.is_some() && !f.there && !f.leaves).then_some(f.task)
    }

    /// It is at its place at once. It stays on its layer until the desktop is drawn with it.
    pub(super) fn fly_there(&mut self) {
        let Some(f) = &mut self.desk.fly else { return };
        if f.leaves || f.pic.is_none() {
            return self.fly_gone();
        }
        if !std::mem::replace(&mut f.there, true) {
            let task = f.task;
            if let Some(w) = self.win(task).cloned() {
                self.dirty_win(&w);
            }
            // Glass that was made meanwhile doesn't show it.
            self.desk.back |= self.desk.panel != Panel::None || self.shade.open.to > 0.0;
        }
    }
    fn fly_gone(&mut self) {
        if self.desk.fly.take().is_some() {
            self.layers[Id::Slip as usize].set(Surface::new(1, 1));
        }
    }
    /// The desktop was drawn.
    pub(super) fn fly_drawn(&mut self) {
        if self.desk.fly.as_ref().is_some_and(|f| f.there) {
            self.fly_gone();
        }
    }
    /// True while a window moves.
    pub(super) fn fly_tick(&mut self, dt: f32) -> bool {
        if self.desk.fly.is_none() {
            return false;
        }
        let fits = self.flies();
        let task = self.desk.fly.as_ref().map(|f| f.task);
        let to = task.and_then(|t| self.win(t)).map(|w| self.frame_of(w));
        let Some(f) = &mut self.desk.fly else {
            return false;
        };
        if f.pic.is_some() {
            f.way.step(dt);
        }
        if let Some(to) = to.filter(|_| !f.leaves) {
            f.to = floats(to); // its app may want another place than it got
        }
        if !fits || !f.way.moving() || f.leaves && f.way.x > 0.93 {
            self.fly_there();
        }
        self.desk.fly.is_some()
    }
    pub(crate) fn fly_put(&self) -> Option<Put> {
        let f = self.desk.fly.as_ref()?;
        let (at, frame) = f.pic?;
        let [x, y, w, h] = f.now();
        let all = Rect::new(0, 0, self.w, self.h);
        let from = Rect::new(0, 0, at.w, at.h);
        let (zx, zy) = (w / frame.w.max(1) as f32, h / frame.h.max(1) as f32);
        let to = [
            x + (at.x - frame.x) as f32 * zx,
            y + (at.y - frame.y) as f32 * zy,
            at.w as f32 * zx,
            at.h as f32 * zy,
        ];
        if zx == 1.0 && zy == 1.0 {
            return moves::seen(
                Id::Slip,
                from,
                to[0].round() as i32,
                to[1].round() as i32,
                all,
            );
        }
        moves::scaled(Id::Slip, from, to, all)
    }
    #[cfg(test)]
    pub(crate) fn fly_moves(&self) -> bool {
        self.desk.fly.is_some()
    }
}
