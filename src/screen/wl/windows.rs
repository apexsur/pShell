// SPDX-License-Identifier: AGPL-3.0-or-later
//! Desktop mode: every window of every app has a place, a size and a state of its own.
//!
//! Which one is on top of which is the launcher's to say. Here is what the apps are told, and what they asked for.

use super::*;
use crate::launcher::{Mouse, Show, Win};

/// A window's own place on the desktop.
#[derive(Default)]
pub(super) struct Spot {
    pub id: u32,
    /// Where its content is, in the screen's pixels.
    pub rect: Rect,
    /// Where it goes back to when it is no longer as large as the screen.
    free: Rect,
    /// Where it should be, until the app has drawn itself in that size.
    want: Rect,
    /// Its right or lower edge stays where it is while the size changes.
    right: bool,
    low: bool,
    /// It has a part of the desktop: its size is what it was told, whatever the app makes of it.
    tiled: bool,
    pub max: bool,
    pub min: bool,
    pub full: bool,
    /// It has drawn, and has a place.
    pub placed: bool,
    /// The size it was last told, the number of that message, when it was, and whether the app has seen it.
    told: (i32, i32),
    serial: Option<u32>,
    when: u32,
    seen: bool,
    /// Who draws the title bar: the app says so here, or it never does.
    pub deco: Option<ZxdgToplevelDecorationV1>,
    pub own_bar: bool,
    /// Nothing else of the app works while it is there.
    pub modal: bool,
    /// What the app calls itself.
    pub class: String,
}

impl Spot {
    pub fn new(id: u32) -> Spot {
        Spot {
            id,
            ..Default::default()
        }
    }
    /// The size it should have, in the units apps use.
    fn units(&self, k: Scale) -> (i32, i32) {
        let (w, h) = (self.want.w, self.want.h);
        if self.tiled {
            // Over the edge rather than short of it.
            (k.covers(w), k.covers(h))
        } else {
            (k.units(w), k.units(h))
        }
    }
}

impl State {
    fn win(&self, id: u32) -> Option<ObjectId> {
        let mut all = self.surfs.iter();
        all.find(|(_, s)| s.is_window() && s.spot.id == id)
            .map(|(o, _)| o.clone())
    }
    pub(super) fn spot(&mut self, id: &ObjectId) -> Option<&mut Spot> {
        self.surfs.get_mut(id).map(|s| &mut s.spot)
    }
    /// The window that a surface, a menu or a part of one belongs to.
    pub(super) fn root(&self, id: &ObjectId) -> ObjectId {
        let mut at = id;
        for _ in 0..16 {
            match self.surfs.get(at).map(|s| &s.role) {
                Some(
                    Role::Popup {
                        parent: Some(p), ..
                    }
                    | Role::Part { parent: p, .. },
                ) => at = p,
                _ => break,
            }
        }
        at.clone()
    }
    /// The window that this one was opened from.
    fn above(&self, id: &ObjectId) -> Option<&ObjectId> {
        match self.surfs.get(id).map(|s| &s.role) {
            Some(Role::Window { parent, .. }) => parent.as_ref(),
            _ => None,
        }
    }
    /// A window that made room takes those opened from it along.
    fn away(&self, id: &ObjectId) -> bool {
        let mut at = Some(id);
        for _ in 0..8 {
            let Some(s) = at.and_then(|a| self.surfs.get(a)) else {
                return false;
            };
            if s.spot.min {
                return true;
            }
            at = at.and_then(|a| self.above(a));
        }
        false
    }
    /// Whether a surface is on the screen now.
    pub(super) fn seen(&self, id: &ObjectId) -> bool {
        let Some(s) = self.surfs.get(id) else {
            return false;
        };
        if !self.desktop {
            return Some(s.task) == self.front;
        }
        let root = self.root(id);
        self.surfs
            .get(&root)
            .is_some_and(|s| s.is_window() && s.buffer.is_some())
            && !self.away(&root)
    }

    /// Whether the shell draws a title bar for it.
    fn has_bar(&self, s: &Surf) -> bool {
        // An app that knows about title bars says who draws them. One that doesn't draws its own, and says
        // which part of its picture is the window. If it does neither, it has none.
        !s.spot.full
            && if s.spot.deco.is_some() {
                !s.spot.own_bar
            } else {
                s.geometry.is_none()
            }
    }
    /// Where a window's content goes on the desktop.
    pub(super) fn box_on(&self, id: &ObjectId) -> Rect {
        let Some(s) = self.surfs.get(&self.root(id)) else {
            return self.area;
        };
        if s.spot.full {
            return Rect::new(0, 0, self.size.0, self.size.1);
        }
        if !s.spot.max {
            return s.spot.rect;
        }
        let (a, bar) = (self.area, if self.has_bar(s) { self.bar } else { 0 });
        Rect::new(a.x, a.y + bar, a.w, a.h - bar)
    }

    /// Turns the desktop on or off. `bar` is the height of the title bars, in pixels.
    pub fn set_desktop(&mut self, on: bool, bar: i32) {
        if on == self.desktop && bar == self.bar {
            return;
        }
        let changed = on != self.desktop;
        (self.desktop, self.bar) = (on, bar);
        self.chip_for(on);
        self.rescale();
        self.pointer_away();
        self.fingers_away();
        self.damage = vec![self.area];
        self.active = None;
        for (n, id) in self.windows_of(None).into_iter().enumerate() {
            let Some(s) = self.surfs.get(&id) else {
                continue;
            };
            if changed && on && s.buffer.is_some() {
                // It filled the screen until now.
                let a = self.area;
                let r = self.first(n, (a.w * 2 / 3, (a.h - bar) * 2 / 3));
                if let Some(s) = self.spot(&id) {
                    (s.rect, s.want, s.free, s.placed) = (r, r, r, true);
                    (s.max, s.tiled, s.full, s.min) = (false, false, false, false);
                }
            }
            self.able(&id);
            self.configure(&id);
        }
        self.refocus();
    }
    /// All windows, or those of one app, in the order they came.
    pub(super) fn windows_of(&self, task: Option<u32>) -> Vec<ObjectId> {
        let mine = |s: &Surf| s.is_window() && task.is_none_or(|t| t == s.task);
        self.order
            .iter()
            .filter(|o| self.surfs.get(o).is_some_and(mine))
            .cloned()
            .collect()
    }

    /// Where the n-th window of this size opens: a little lower and further right than the one before.
    fn first(&self, n: usize, (w, h): (i32, i32)) -> Rect {
        let (a, k) = (self.area, self.k);
        let (w, h) = (w.min(a.w), h.min(a.h - self.bar));
        let step = k.pixels((n % 7) as i32 * 28);
        let x = a.x + (a.w - w) / 2 + step - k.pixels(60);
        let y = a.y + self.bar + (a.h - self.bar - h) / 3 + step - k.pixels(20);
        Rect::new(
            x.min(a.x + a.w - w).max(a.x),
            y.min(a.y + a.h - h).max(a.y + self.bar),
            w,
            h,
        )
    }

    /// The windows of the desktop. Their order is the one they came in.
    pub fn windows(&self) -> Vec<Win> {
        let id_of = |o: &ObjectId| self.surfs.get(o).map_or(0, |s| s.spot.id);
        self.order
            .iter()
            .filter_map(|o| Some((o, self.surfs.get(o)?)))
            .filter(|(_, s)| s.is_window() && s.buffer.is_some() && s.spot.placed)
            .map(|(o, s)| {
                let app = self.tasks.iter().find(|t| t.id == s.task);
                let app = app.map(|t| t.app.clone()).unwrap_or_default();
                let title = match &s.role {
                    Role::Window { title, .. } if !title.is_empty() => title.clone(),
                    _ => String::new(),
                };
                Win {
                    task: s.spot.id,
                    app,
                    class: s.spot.class.clone(),
                    title,
                    rect: self.box_on(o),
                    free: s.spot.free,
                    max: s.spot.max,
                    min: self.away(o),
                    full: s.spot.full,
                    front: self.active.as_ref() == Some(o),
                    bar: self.has_bar(s),
                    parent: self.above(o).map_or(0, id_of),
                    modal: s.spot.modal,
                    menus: self.menus_of(o).iter().map(|m| self.menu_rect(m)).collect(),
                }
            })
            .collect()
    }
    fn menus_of(&self, win: &ObjectId) -> Vec<ObjectId> {
        let menu = |o: &&ObjectId| {
            let s = self.surfs.get(o);
            s.is_some_and(|s| matches!(s.role, Role::Popup { .. }) && s.buffer.is_some())
                && self.root(o) == *win
        };
        self.order.iter().filter(menu).cloned().collect()
    }
    /// A menu with its shadow.
    fn menu_rect(&self, id: &ObjectId) -> Rect {
        self.all_of(id)
    }

    /// Draws a window, or its menus, cut to `d`.
    pub fn draw_show(&self, on: &mut Surface, d: Rect, what: Show) {
        let (Show::Window(id) | Show::Menus(id)) = what;
        let Some(win) = self.win(id) else { return };
        let mut all = vec![];
        if let Show::Window(_) = what {
            self.with_parts(&win, &mut all, 0);
        } else {
            for m in self.menus_of(&win) {
                self.with_parts(&m, &mut all, 0);
            }
        }
        for id in all {
            let (x, y) = self.place(&id, 0);
            self.blit_surf(on, d, &id, x, y);
        }
    }
    /// What a finger or the pointer can be on, on the desktop: the menus of a window, and it itself.
    pub(super) fn pile(&self) -> Vec<ObjectId> {
        let mut all = vec![];
        if let Some(win) = self.win(self.aim) {
            self.with_parts(&win, &mut all, 0);
            for m in self.menus_of(&win) {
                self.with_parts(&m, &mut all, 0);
            }
        }
        all
    }

    // --- what the launcher decided ------------------------------------------

    /// What the desktop decided about windows and the mouse.
    pub fn obey(&mut self, acts: Vec<Mouse>) {
        for m in acts {
            match m {
                Mouse::Raise(t) => self.raise(t),
                Mouse::Min(t) => self.minimize(t),
                Mouse::Max(t) => self.toggle_max(t),
                Mouse::Close(t) => self.close_win(t),
                Mouse::Place(t, r) => self.place_win(t, r, false),
                Mouse::Tile(t, r) => self.place_win(t, r, true),
                Mouse::Blur => self.blur(),
                Mouse::Menus => self.close_menus(None),
                Mouse::Point(t, x, y) => self.pointer_on(t, x, y),
                Mouse::Finger(t, what, id, x, y) => self.finger_on(t, what, id, x, y),
                Mouse::Away => self.pointer_away(),
                Mouse::Button(c, d) => self.pointer_button(c, d),
                Mouse::Wheel(d, r) => self.pointer_wheel(d, r),
            }
        }
    }
    /// Which window gets the keys.
    pub fn raise(&mut self, id: u32) {
        let Some(o) = self.win(id) else { return };
        let task = self.surfs.get(&o).map(|s| s.task);
        // It comes back with the ones that it was opened from.
        let mut at = Some(o.clone());
        for _ in 0..8 {
            let Some(a) = at else { break };
            if let Some(s) = self.spot(&a) {
                s.min = false;
            }
            at = self.above(&a).cloned();
        }
        self.activate(Some(o));
        // The list is in the order of use.
        if let Some(i) = self.tasks.iter().position(|t| Some(t.id) == task) {
            let t = self.tasks.remove(i);
            self.tasks.push(t);
        }
    }
    /// None of the windows here gets them.
    pub fn blur(&mut self) {
        self.activate(None);
    }
    pub(super) fn activate(&mut self, id: Option<ObjectId>) {
        self.front = id.as_ref().and_then(|o| self.surfs.get(o)).map(|s| s.task);
        let old = std::mem::replace(&mut self.active, id.clone());
        if old != id {
            self.close_menus(id.as_ref());
            for o in [old, id].into_iter().flatten() {
                self.configure(&o);
            }
        }
        self.refocus();
    }
    pub fn minimize(&mut self, id: u32) {
        let Some(o) = self.win(id) else { return };
        if let Some(s) = self.spot(&o) {
            s.min = true;
        }
        if self.active.as_ref().is_some_and(|a| !self.seen(a)) {
            // The launcher says which one is next.
            self.activate(None);
        }
    }
    pub fn toggle_max(&mut self, id: u32) {
        let Some(o) = self.win(id) else { return };
        let max = self.surfs.get(&o).is_some_and(|s| s.spot.max);
        self.set_max(&o, !max);
    }
    pub(super) fn set_max(&mut self, id: &ObjectId, on: bool) {
        let Some(s) = self.spot(id).filter(|s| s.max != on) else {
            return self.configure(id);
        };
        (s.max, s.min) = (on, false);
        if on {
            s.free = s.rect;
        } else if s.placed {
            (s.rect, s.want, s.tiled) = (s.free, s.free, false);
        }
        self.configure(id);
    }
    pub(super) fn set_full(&mut self, id: &ObjectId, on: bool) {
        if let Some(s) = self.spot(id) {
            s.full = on;
        }
        self.configure(id);
    }
    /// Moves a window, and asks for another size if it changed. `tiled`: it has a part of the desktop.
    pub fn place_win(&mut self, id: u32, r: Rect, tiled: bool) {
        let Some(o) = self.win(id) else { return };
        let Some(s) = self.spot(&o) else { return };
        let old = s.want;
        s.right = r.x != old.x && r.x + r.w == old.x + old.w;
        s.low = r.y != old.y && r.y + r.h == old.y + old.h;
        let states = s.max || s.tiled != tiled;
        (s.max, s.tiled, s.want) = (false, tiled, r);
        if tiled || (r.w, r.h) == (s.rect.w, s.rect.h) {
            s.rect = r;
        }
        if states {
            self.configure(&o);
        } else {
            self.ask_size(&o);
        }
    }
    pub fn close_win(&mut self, id: u32) {
        if let Some(Role::Window { top, .. }) = self
            .win(id)
            .and_then(|o| self.surfs.get(&o))
            .map(|s| &s.role)
        {
            top.close();
        }
    }

    /// Asks for the size that a window should have now, unless the app is still busy with the last one.
    fn ask_size(&mut self, id: &ObjectId) {
        let (k, now) = (self.k, now());
        let Some(s) = self.spot(id) else { return };
        let busy = s.serial.is_some() && now.wrapping_sub(s.when) < 120;
        if s.placed && !busy && s.told != s.units(k) {
            self.configure(id);
        }
    }
    /// The app has seen this message.
    pub(super) fn heard(&mut self, id: &ObjectId, serial: u32) {
        if let Some(s) = self.spot(id)
            && s.serial == Some(serial)
        {
            s.seen = true;
        }
    }

    /// A window has drawn: it gets its place with the first picture, and later follows the app's own size.
    pub(super) fn follow(&mut self, id: &ObjectId) {
        let (k, area, bar) = (self.k, self.area, self.bar);
        let Some(s) = self.surfs.get(id) else { return };
        let g = s.window();
        let (w, h) = (k.pixels(g.w), k.pixels(g.h));
        if !s.spot.placed {
            let shown = |s: &&Surf| s.is_window() && s.spot.placed && !s.spot.min;
            let n = self.surfs.values().filter(shown).count();
            let mut r = self.first(n, (w, h));
            // One that was opened from another is in the middle of that.
            if let Some(p) = self.above(id).and_then(|p| self.surfs.get(p)) {
                let b = self.box_on(&p.res.id());
                let x = b.x + (b.w - r.w) / 2;
                let y = b.y + (b.h - r.h) / 2;
                r.x = x.min(area.x + area.w - r.w).max(area.x);
                r.y = y.min(area.y + area.h - r.h).max(area.y + bar);
            }
            if let Some(s) = self.spot(id) {
                (s.rect, s.want, s.free, s.placed) = (r, r, r, true);
                s.told = (g.w, g.h);
                s.serial = None;
            }
            // Larger than the desktop.
            self.ask_size(id);
            return;
        }
        let Some(s) = self.spot(id) else { return };
        if std::mem::take(&mut s.seen) {
            s.serial = None;
        }
        if !(s.max || s.full || s.tiled) {
            let settled = s.serial.is_none() && s.told == s.units(k);
            s.rect = Rect::new(
                if s.right {
                    s.want.x + s.want.w - w
                } else {
                    s.want.x
                },
                if s.low {
                    s.want.y + s.want.h - h
                } else {
                    s.want.y
                },
                w,
                h,
            );
            if settled {
                // This is the size that the app wants, or the least it can do with.
                (s.want, s.right, s.low) = (s.rect, false, false);
                s.told = (g.w, g.h);
                return;
            }
        }
        self.ask_size(id);
    }

    /// Tells a window its size and state.
    pub(super) fn configure_win(&mut self, id: &ObjectId) {
        let serial = self.serial();
        let (k, r, active) = (self.k, self.box_on(id), self.active.as_ref() == Some(id));
        let area = self.area;
        let Some(s) = self.surfs.get_mut(id) else {
            return;
        };
        let Role::Window {
            xdg,
            top,
            configured,
            ..
        } = &mut s.role
        else {
            return;
        };
        let p = &mut s.spot;
        let size = if p.max || p.full {
            // Over the edge rather than short of it.
            (k.covers(r.w), k.covers(r.h))
        } else if p.placed {
            p.units(k)
        } else {
            // The app knows best how large it wants to be.
            (0, 0)
        };
        use xdg_toplevel::State as S;
        let mut st = vec![];
        if p.max {
            st.push(S::Maximized);
        }
        if p.full {
            st.push(S::Fullscreen);
        }
        if active {
            st.push(S::Activated);
        }
        if p.tiled && !p.max && top.version() >= 2 {
            st.extend([S::TiledLeft, S::TiledRight, S::TiledTop, S::TiledBottom]);
        }
        if top.version() >= 4 {
            top.configure_bounds(k.fits(area.w), k.fits(area.h - self.bar));
        }
        if let Some(d) = &p.deco {
            d.configure(if p.own_bar {
                zxdg_toplevel_decoration_v1::Mode::ClientSide
            } else {
                zxdg_toplevel_decoration_v1::Mode::ServerSide
            });
        }
        let st = st.iter().flat_map(|s| (*s as u32).to_ne_bytes()).collect();
        top.configure(size.0, size.1, st);
        xdg.configure(serial);
        *configured = true;
        (p.told, p.serial, p.when, p.seen) = (size, Some(serial), now(), false);
    }

    /// Which buttons make sense in a title bar that the app draws.
    pub(super) fn able(&self, id: &ObjectId) {
        if let Some(Role::Window { top, .. }) = self.surfs.get(id).map(|s| &s.role)
            && top.version() >= 5
        {
            use xdg_toplevel::WmCapabilities as Can;
            let can: &[Can] = if self.desktop {
                &[Can::Maximize, Can::Minimize, Can::Fullscreen]
            } else {
                &[Can::Fullscreen]
            };
            let can = can.iter().flat_map(|c| (*c as u32).to_ne_bytes());
            top.wm_capabilities(can.collect());
        }
    }

    // --- what the apps ask for ------------------------------------------------

    /// The app's own title bar was taken hold of, or its edges.
    pub(super) fn carried(&mut self, id: &ObjectId, edges: Option<u32>) {
        if !self.desktop || !(self.grab || !self.fingers.is_empty()) {
            return;
        }
        let Some(n) = self.surfs.get(id).map(|s| s.spot.id) else {
            return;
        };
        // From here on the hand is the launcher's.
        self.grab = false;
        self.pointer_away();
        self.fingers_away();
        self.news.push(match edges {
            None => News::Carry(n),
            // Theirs: 1 top, 2 bottom, 4 left, 8 right. Ours: 1 left, 2 right, 4 top, 8 bottom.
            Some(e) => News::Stretch(n, (e >> 2 | (e & 3) << 2) as u8),
        });
    }

    /// Closes all menus, but not those of this window.
    pub fn close_menus(&mut self, but: Option<&ObjectId>) {
        let open: Vec<ObjectId> = self
            .order
            .iter()
            .rev()
            .filter(|o| {
                matches!(self.surfs.get(o).map(|s| &s.role), Some(Role::Popup { .. }))
                    && but != Some(&self.root(o))
            })
            .cloned()
            .collect();
        for o in open {
            if let Some(Role::Popup { popup, .. }) = self.surfs.get(&o).map(|s| &s.role) {
                popup.popup_done();
            }
        }
    }
}
