// SPDX-License-Identifier: AGPL-3.0-or-later
//! The tiles of the control centre give way under a finger and spring back, and fade when they go on or off. Only
//! the tile is drawn for that.

use super::shade::Item;
use super::*;

pub(super) struct Give {
    item: Item,
    r: Rect,
    /// How it looked and how it will, and how far it is from one to the other.
    old: Surface,
    new: Surface,
    mix: Spring,
    /// How far it is pressed in, from 0 to 1.
    sink: Spring,
}
/// How a tile was drawn: where, whether it was on, and what it said.
pub(super) type Shown = (Item, Rect, Option<bool>, String);

impl Give {
    fn now(&self) -> Surface {
        if self.mix.x >= 1.0 {
            return self.new.clone();
        }
        let mut s = self.old.clone();
        s.draw(&self.new, self.new.bounds(), 0, 0, self.mix.x.max(0.0));
        s
    }
    fn moving(&self) -> bool {
        self.mix.moving() || self.sink.moving()
    }
}
fn part(s: &Surface, r: Rect) -> Surface {
    let mut p = Surface::new(r.w, r.h);
    p.draw(s, r, 0, 0, 1.0);
    p
}

impl Launcher {
    /// Tiles can move: they are at rest otherwise, and nothing lies on them.
    fn gives(&self) -> bool {
        self.shade.open.x == 1.0
            && !self.shade.open.moving()
            && self.shade.quick.is_none()
            && self.shade.slip.is_none()
            && crate::draw::motion::scale() > 0.0
    }

    /// A finger comes down on a tile. False when it doesn't move by itself.
    pub(super) fn give_in(&mut self, item: Item, r: Rect) -> bool {
        if !self.gives() || !self.shade.shown.iter().any(|s| (s.0, s.1) == (item, r)) {
            return false;
        }
        if !self.shade.give.iter().any(|g| g.item == item) {
            let pic = part(&self.layers[Id::Shade as usize].s, r);
            self.shade.give.push(Give {
                item,
                r,
                old: Surface::default(),
                new: pic,
                mix: Spring::new(1.0, 22.0, 0.01),
                sink: Spring::new(0.0, 32.0, 0.02).bouncy(0.65),
            });
        }
        for g in self.shade.give.iter_mut().filter(|g| g.item == item) {
            g.sink.go(1.0, g.sink.v);
        }
        true
    }
    /// The finger is gone: they spring back.
    pub(super) fn give_back(&mut self) {
        for g in &mut self.shade.give {
            g.sink.go(0.0, g.sink.v);
        }
    }
    /// All of them are as they will be, at once.
    pub(super) fn give_there(&mut self) {
        for mut g in std::mem::take(&mut self.shade.give) {
            g.mix.jump(1.0);
            g.sink.jump(0.0);
            self.give_draw(&g);
        }
    }
    pub(super) fn give_tick(&mut self, dt: f32) -> bool {
        if self.shade.give.is_empty() {
            return false;
        }
        if !self.gives() {
            self.give_there();
            return false;
        }
        let mut all = std::mem::take(&mut self.shade.give);
        for g in all.iter_mut().filter(|g| g.moving()) {
            g.mix.step(dt);
            g.sink.step(dt);
            self.give_draw(g);
        }
        // One that is held stays.
        all.retain(|g| g.moving() || g.sink.x != 0.0);
        self.shade.give = all;
        self.shade.give.iter().any(Give::moving)
    }
    fn give_draw(&mut self, g: &Give) {
        let far = self.px(5.0).min(g.r.w / 12).max(1) as f32;
        let by = (far * g.sink.x).round().max(0.0) as i32;
        let mut pic = g.now();
        let mut s = std::mem::take(&mut self.layers[Id::Shade as usize].s);
        if by > 0 {
            self.shade_wipe(&mut s, g.r);
            pic = pic.resized(g.r.w - 2 * by, g.r.h - 2 * by);
        }
        s.draw(&pic, pic.bounds(), g.r.x + by, g.r.y + by, 1.0);
        self.layers[Id::Shade as usize].s = s;
        self.drew(Id::Shade, g.r);
    }

    /// Before the shade is drawn again: the tiles that will look different, as they are now, and those that move.
    pub(super) fn give_keep(&mut self, tiles: &[Shown]) -> Vec<Give> {
        let was = std::mem::take(&mut self.shade.give);
        let same = std::mem::replace(&mut self.shade.drawn, self.loads) == self.loads;
        if !same || !self.gives() {
            return vec![];
        }
        let mut out = vec![];
        for (item, r, on, what) in &self.shade.shown {
            let old = was.iter().find(|g| g.item == *item);
            let other = tiles
                .iter()
                .any(|t| t.0 == *item && (&t.2, &t.3) != (on, what));
            if old.is_none() && !other {
                continue;
            }
            let mut mix = Spring::new(0.0, 22.0, 0.01);
            mix.go(1.0, 0.0);
            let layer = &self.layers[Id::Shade as usize].s;
            out.push(Give {
                item: *item,
                r: *r,
                old: old.map_or_else(|| part(layer, *r), Give::now),
                new: Surface::default(),
                mix,
                sink: old.map_or(Spring::new(0.0, 32.0, 0.02).bouncy(0.65), |g| g.sink),
            });
        }
        out
    }
    /// After that: from there on to how they look now.
    pub(super) fn give_go(&mut self, kept: Vec<Give>) {
        for mut g in kept {
            let same = |s: &Shown| (s.0, s.1) == (g.item, g.r);
            if !self.shade.shown.iter().any(same) {
                continue;
            }
            g.new = part(&self.layers[Id::Shade as usize].s, g.r);
            self.give_draw(&g);
            self.shade.give.push(g);
        }
    }
}
