// SPDX-License-Identifier: AGPL-3.0-or-later
//! What moves over the open shade: the card of a tile that is held grows out of that tile and goes back into it,
//! and notifications make room for a new one, close the gap of one that is gone, or leave together. It is drawn once, on a layer of its own that is then moved and scaled. At rest it is part of the shade again,
//! so everything else finds only that one layer.

use super::moves::{scaled, seen};
use super::shade::{Hold, Item, Shade};
use super::*;

pub(super) struct Slip {
    /// Where its layer belongs, in the shade.
    at: Rect,
    /// How large it is, and the point it comes from.
    zoom: Spring,
    from: (f32, f32),
    /// It goes away.
    out: bool,
    /// The dark behind it has a layer too, and comes and goes with it.
    dims: bool,
    /// The card gets longer: where it began and how high it was, and how far that has come.
    longer: Option<(i32, i32, Spring)>,
    /// These are notifications instead.
    cards: Option<Cards>,
}
#[derive(Clone, Copy)]
struct Cards {
    /// From this one on they are on the layer that moves, and not in the shade.
    first: usize,
    /// How far they are from their place, up and down.
    by: Spring,
    /// They leave to the side: how far they are.
    leave: Option<Spring>,
}

/// Smaller than this it is gone.
const GONE: f32 = 0.2;

impl Launcher {
    /// The room for the shadow around the card.
    pub(super) fn slip_rim(&self) -> i32 {
        self.px(30.0)
    }
    /// Whether something can move over the shade: it is open, covers all else, and has two more layers then.
    fn slips(&self) -> bool {
        self.shade_all()
            && !self.desk.on
            && !self.lock.on
            && self.shade.open.x == 1.0
            && !self.shade.open.moving()
            && crate::draw::motion::scale() > 0.0
    }
    /// The shade itself is dark behind the card.
    pub(super) fn slip_dims(&self) -> bool {
        self.shade.slip.as_ref().is_none_or(|s| !s.dims)
    }

    /// The card of a tile that is held comes out of it.
    pub(super) fn quick_grows(&mut self) {
        self.slip_there();
        let Some(q) = self.shade.quick.as_ref().filter(|_| self.slips()) else {
            return self.draw_shade();
        };
        let mut zoom = Spring::new(0.4, 21.0, 0.004).bouncy(0.76);
        zoom.go(1.0, 0.0);
        self.shade.slip = Some(Slip {
            at: Rect::default(),
            zoom,
            from: q.tile.middle(),
            out: false,
            dims: self.blurs() && !self.moves.planes,
            longer: None,
            cards: None,
        });
        if self.slip_dims() {
            self.draw_shade();
        } else {
            self.slip_card();
        }
        self.slip_dark();
    }
    /// It goes back. What is below can be touched at once.
    pub(super) fn quick_shrinks(&mut self) {
        let Some(from) = self.shade.quick.as_ref().map(|q| q.tile.middle()) else {
            return;
        };
        if !self.slips() {
            return self.slip_gone();
        }
        if self.shade.slip.is_none() {
            // It was part of the shade: onto its own layer again.
            self.shade.slip = Some(Slip {
                at: Rect::default(),
                zoom: Spring::new(1.0, 24.0, 0.004),
                from,
                out: false,
                dims: self.blurs() && !self.moves.planes,
                longer: None,
                cards: None,
            });
            self.slip_card();
        }
        if let Some(s) = &mut self.shade.slip {
            s.zoom = Spring::new(s.zoom.x.min(1.0), 24.0, 0.004);
            s.zoom.go(0.0, 0.0);
            (s.out, s.longer) = (true, None);
        }
        self.slip_dark();
    }
    /// There is something new on the card. More rows come out from behind its foot.
    pub(super) fn quick_news(&mut self) {
        let was = self.shade.quick.as_ref().map(|q| q.card);
        let grows = self.shade.slip.as_ref().is_some_and(|s| s.longer.is_none());
        if grows || !self.slips() {
            // On its way already: nobody sees that it gets longer meanwhile.
            return self.shade_changed();
        }
        // Again before the last ones were there: on from where it is.
        let was = self
            .shade
            .slip
            .as_ref()
            .map_or(was, |s| Some(s.card_now(self.slip_rim())));
        let mut long = Spring::new(0.0, 20.0, 0.004);
        long.go(1.0, 0.0);
        self.shade.slip = Some(Slip {
            at: Rect::default(),
            zoom: Spring::new(1.0, 21.0, 0.004),
            from: (0.0, 0.0),
            out: false,
            dims: false,
            longer: was.map(|r| (r.y, r.h, long)),
            cards: None,
        });
        let to = self.quick_card();
        if was.zip(to).is_none_or(|(a, (_, b))| a.h >= b.h) {
            self.slip_gone();
        }
        self.draw_shade();
    }

    /// Draws the card onto the layer that moves, and nothing else.
    fn slip_card(&mut self) {
        let all = self.shade_card();
        let (mut none, mut hits) = (Surface::new(1, 1), vec![]);
        self.draw_quick(&mut none, all, &mut hits);
        self.shade.hits = hits;
    }
    /// The layer that moves has another picture now, which belongs there.
    pub(super) fn slip_set(&mut self, pic: Surface, at: Rect) {
        self.redraws += (pic.w * pic.h) as u64;
        self.layers[Id::Slip as usize].set(pic);
        if let Some(s) = &mut self.shade.slip {
            s.at = at;
        }
    }
    /// The dark behind it, as far as it has come. A few points are enough: all of them are the same.
    fn slip_dark(&mut self) {
        let Some(s) = self.shade.slip.as_ref().filter(|s| s.dims) else {
            return;
        };
        let part = ((s.zoom.x - GONE) / (1.0 - GONE)).clamp(0.0, 1.0);
        let mut dark = Surface::new(8, 8);
        dark.clear(dark.bounds(), color(0, radio::DARK * part));
        self.redraws += 64;
        self.layers[Id::Dim as usize].set(dark);
    }

    /// Whatever moves over the shade is at its place at once, and part of it.
    pub(super) fn slip_there(&mut self) {
        if let Some(s) = &self.shade.slip {
            let part = s.cards.is_some_and(|c| c.leave.is_none());
            self.slip_gone();
            if part || self.shade.quick.is_some() {
                self.draw_shade();
            }
        }
    }
    fn slip_gone(&mut self) {
        if self.shade.slip.take().is_some() {
            for id in [Id::Slip, Id::Dim] {
                self.layers[id as usize].set(Surface::new(1, 1));
            }
        }
    }
    /// True while something moves there.
    pub(super) fn slip_tick(&mut self, dt: f32) -> bool {
        let fits = self.slips();
        let Some(s) = &mut self.shade.slip else {
            return false;
        };
        s.zoom.step(dt);
        if let Some((_, _, p)) = &mut s.longer {
            p.step(dt);
        }
        let mut moves = s.zoom.moving() || s.longer.is_some_and(|l| l.2.moving());
        if let Some(c) = &mut s.cards {
            c.by.step(dt);
            moves |= c.by.moving();
            if let Some(p) = &mut c.leave {
                p.step(dt);
                moves |= s.at.x as f32 + p.x < self.w as f32;
            }
        }
        if !fits || !moves || s.out && s.zoom.x < GONE {
            self.slip_there();
            return false;
        }
        self.slip_dark();
        true
    }

    /// Notifications can move: they rest otherwise, and no finger has one.
    fn cards_move(&self) -> bool {
        self.slips()
            && self.shade.quick.is_none()
            && self.shade.hold == Hold::Nothing
            && self.shade.away.is_none()
            && self.shade.closes.is_none()
    }
    fn cards_go(&mut self, cards: Cards) {
        self.slip_gone();
        self.shade.slip = Some(Slip {
            at: Rect::default(),
            zoom: Spring::new(1.0, 21.0, 0.004),
            from: (0.0, 0.0),
            out: false,
            dims: false,
            longer: None,
            cards: Some(cards),
        });
    }
    /// A new one is the first of them now: before they are drawn again, the others make room.
    pub(super) fn cards_in(&mut self) {
        if !self.cards_move() {
            return;
        }
        // Another one right after it: on from where they are.
        let was = self.shade.slip.as_ref().and_then(|s| s.cards);
        let was = was.filter(|c| c.first == 0 && c.leave.is_none());
        let (x, v) = was.map_or((0.0, 0.0), |c| (c.by.x, c.by.v));
        let mut by = Spring::new(x - self.note_step() as f32, 18.0, 0.5).bouncy(0.8);
        by.go(0.0, v);
        self.cards_go(Cards {
            first: 0,
            by,
            leave: None,
        });
    }
    /// The one at this place is gone: before they are drawn again, those below it come up.
    pub(super) fn cards_up(&mut self, first: usize) {
        if self.cards_move() {
            let mut by = Spring::new(self.note_step() as f32, 18.0, 0.5);
            by.go(0.0, 0.0);
            self.cards_go(Cards {
                first,
                by,
                leave: None,
            });
        }
    }
    /// All from this place on leave to the side. They are still in the list.
    pub(super) fn cards_leave(&mut self, first: usize) {
        let place = |s: &Shade, i: usize| {
            let id = s.notes.get(i)?.id;
            Some(s.hits.iter().find(|h| h.1 == Item::Note(id))?.0)
        };
        let here = place(&self.shade, first).filter(|_| self.cards_move());
        let Some(r) = here else {
            return;
        };
        let n = (first..).map_while(|i| place(&self.shade, i)).count();
        let mut p = Spring::new(0.0, 13.0, 0.5);
        p.go(self.w as f32 * 1.4, 900.0 * self.k);
        self.cards_go(Cards {
            first: usize::MAX,
            by: Spring::new(0.0, 18.0, 0.5),
            leave: Some(p),
        });
        self.cards_draw(r, first, n, n);
    }
    /// From which notification on they are not part of the shade now.
    pub(super) fn cards_first(&self) -> usize {
        let cards = self.shade.slip.as_ref().and_then(|s| s.cards);
        cards.map_or(usize::MAX, |c| c.first)
    }
    /// Draws them for the layer that moves. The first belongs at `r`; `seen` of them have a place.
    pub(super) fn cards_draw(&mut self, r: Rect, first: usize, n: usize, seen: usize) {
        if seen == 0 {
            return self.slip_gone();
        }
        let step = self.note_step();
        let mut pic = Surface::new(r.w, n as i32 * step);
        for i in 0..n {
            let r = Rect::new(0, i as i32 * step, r.w, r.h);
            self.shade_note(&mut pic, r, first + i);
        }
        self.slip_set(pic, Rect::new(r.x, r.y, r.w, seen as i32 * step));
    }

    /// The shade fills the screen, so nothing below it is needed while something moves over it.
    pub(super) fn slip_alone(&self) -> Option<Vec<Put>> {
        let s = self.shade.slip.as_ref().filter(|_| self.slips())?;
        let all = Rect::new(0, 0, self.w, self.h);
        let mut out = vec![self.shade_put()?];
        if s.dims {
            out.push(Put {
                id: Id::Dim,
                from: self.layers[Id::Dim as usize].s.bounds(),
                to: all,
            });
        }
        let pic = self.layers[Id::Slip as usize].s.bounds();
        if let Some(c) = &s.cards {
            let x = c.leave.map_or(0, |p| p.x.round() as i32);
            let y = s.at.y + c.by.x.round() as i32;
            // Not over what is above them, and no lower than they will be.
            let on = Rect::new(0, s.at.y, self.w, s.at.h);
            out.extend(seen(Id::Slip, pic, s.at.x + x, y, on));
        } else if s.longer.is_some() {
            // Its foot goes down, and uncovers what is new.
            let m = self.slip_rim();
            let (now, foot) = (s.card_now(m), self.px(radio::FOOT) + m);
            let high = now.h + 2 * m - foot;
            let (x, y) = (s.at.x, now.y - m);
            out.extend(seen(Id::Slip, Rect::new(0, 0, pic.w, high), x, y, all));
            let low = Rect::new(0, pic.h - foot, pic.w, foot);
            out.extend(seen(Id::Slip, low, x, y + high, all));
        } else if s.zoom.x == 1.0 {
            out.extend(seen(Id::Slip, pic, s.at.x, s.at.y, all));
        } else {
            let (z, (cx, cy)) = (s.zoom.x, s.from);
            let to = [
                cx + (s.at.x as f32 - cx) * z,
                cy + (s.at.y as f32 - cy) * z,
                s.at.w as f32 * z,
                s.at.h as f32 * z,
            ];
            out.extend(scaled(Id::Slip, pic, to, all));
        }
        Some(out)
    }
}

impl Slip {
    /// Where the card is without its shadow, which is `m` wide, while it gets longer.
    fn card_now(&self, m: i32) -> Rect {
        let to = Rect::new(
            self.at.x + m,
            self.at.y + m,
            self.at.w - 2 * m,
            self.at.h - 2 * m,
        );
        let Some((y, h, p)) = self.longer else {
            return to;
        };
        let part = p.x.clamp(0.0, 1.0);
        let on = |a: i32, b: i32| a + ((b - a) as f32 * part).round() as i32;
        Rect::new(to.x, on(y, to.y), to.w, on(h, to.h))
    }
}
