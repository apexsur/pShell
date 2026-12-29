// SPDX-License-Identifier: AGPL-3.0-or-later
//! Movements that belong to no single screen: one page pushing the other away, dialogs that rise from the
//! bottom, menus that shrink back into their icon, an icon that flies to its place, and the home screen that
//! comes closer behind an app. Nothing is drawn for them: layers that are there already are moved or scaled.

use super::*;

pub(crate) struct Moves {
    /// How far the page in front has come, from 0 to 1.
    page: Option<Spring>,
    /// The way back: the old page goes away to the right, and the new one was under it.
    back: bool,
    /// The page that was in front is kept on its layer.
    kept: bool,
    /// Something is being left at the moment.
    pub(super) leaving: bool,
    /// How far below its place a dialog is, where it belongs, and whether it is on its way out.
    rise: Option<(Spring, Rect, bool)>,
    /// A menu that was closed still shrinks.
    pub(super) fading: bool,
    /// An icon that was dropped, and where its middle is.
    pub(super) land: Option<(String, Spring, Spring)>,
    /// The bar or the notification on the small layer: 0 is out of sight, 1 is there.
    pub(super) peek: Spring,
    /// What it is, and how far a finger has pushed it.
    pub(super) what: Peek,
    pub(super) push: (f32, f32),
    pub(super) edge: Option<Edge>,
    /// The display can enlarge the home screen by itself.
    pub(crate) zooms: bool,
    /// The display puts the layers together itself. It can't enlarge a small one to the whole screen.
    pub(crate) planes: bool,
}

/// What the small layer shows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Peek {
    /// The volume, beside its buttons.
    Level,
    /// A notification, from above.
    Note,
    /// That the charger is in, from above as well.
    Charge,
    /// The arrow of a swipe that goes back.
    Back,
}
/// Where that arrow is.
#[derive(Clone, Copy)]
pub(super) struct Edge {
    pub(super) right: bool,
    pub(super) y: f32,
    pub(super) ready: bool,
    pub(super) held: bool,
}

impl Default for Moves {
    fn default() -> Self {
        Moves {
            page: None,
            back: false,
            kept: false,
            leaving: false,
            rise: None,
            fading: false,
            land: None,
            peek: Spring::new(0.0, 18.0, 0.004).bouncy(0.78),
            what: Peek::Level,
            edge: None,
            push: (0.0, 0.0),
            zooms: true,
            planes: false,
        }
    }
}

impl Moves {
    /// A dialog is on its way up, and drawn on the layer that moves.
    pub(super) fn dialog_rises(&self) -> bool {
        self.rise.as_ref().is_some_and(|r| !r.2)
    }
}

/// The part of a layer that is on the screen when it lies at `x`, `y`.
pub(super) fn seen(id: Id, from: Rect, x: i32, y: i32, on: Rect) -> Option<Put> {
    let to = Rect::new(x, y, from.w, from.h).clip(&on);
    (!to.empty()).then(|| Put {
        id,
        from: Rect::new(from.x + to.x - x, from.y + to.y - y, to.w, to.h),
        to,
    })
}

/// A layer that is shown at another size, as far as that is on the screen.
pub(super) fn scaled(id: Id, from: Rect, to: [f32; 4], on: Rect) -> Option<Put> {
    let axis = |a: f32, long: f32, from: i32, part: i32, lo: i32, end: i32| {
        let (a1, b1) = (a.max(lo as f32).round(), (a + long).min(end as f32).round());
        let k = part as f32 / long.max(1.0);
        let start = (from as f32 + (a1 - a) * k).round() as i32;
        let start = start.clamp(from, from + part - 1);
        let n = (((b1 - a1) * k).round() as i32).clamp(1, from + part - start);
        ((a1 as i32, (b1 - a1) as i32), (start, n))
    };
    let [x, y, w, h] = to;
    let ((tx, tw), (fx, fw)) = axis(x, w, from.x, from.w, on.x, on.x + on.w);
    let ((ty, th), (fy, fh)) = axis(y, h, from.y, from.h, on.y, on.y + on.h);
    (tw > 0 && th > 0).then(|| Put {
        id,
        from: Rect::new(fx, fy, fw, fh),
        to: Rect::new(tx, ty, tw, th),
    })
}

/// Brings everything closer, around the middle of the screen.
pub(super) fn closer(scene: &mut Vec<Put>, by: f32, w: i32, h: i32) {
    if by <= 1.001 {
        return;
    }
    let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
    // One axis: where it begins and ends on the screen now, and the part of the layer that is there.
    let axis = |to: i32, long: i32, from: i32, part: i32, c: f32, end: i32| {
        let a = c + (to as f32 - c) * by;
        let b = a + long as f32 * by;
        let (a1, b1) = (a.max(0.0).round(), b.min(end as f32).round());
        let k = part as f32 / (b - a).max(1.0);
        let start = from as f32 + (a1 - a) * k;
        (
            (a1 as i32, (b1 - a1) as i32),
            (start.round() as i32, ((b1 - a1) * k).round() as i32),
        )
    };
    scene.retain_mut(|p| {
        let ((x, tw), (fx, fw)) = axis(p.to.x, p.to.w, p.from.x, p.from.w, cx, w);
        let ((y, th), (fy, fh)) = axis(p.to.y, p.to.h, p.from.y, p.from.h, cy, h);
        let inside = Rect::new(fx, fy, fw, fh).clip(&p.from);
        (p.to, p.from) = (Rect::new(x, y, tw, th), inside);
        tw > 0 && th > 0 && !inside.empty()
    });
}

impl Launcher {
    // --- one page after another ---

    /// Keeps a picture of the page in front, for when another one pushes it away.
    pub(super) fn keep_page(&mut self) {
        if self.moves.kept
            || !self.settled()
            || self.desk.on
            || self.keys.up.x > 0.0
            || pshell_kit::draw::motion::scale() == 0.0
        {
            return;
        }
        self.page_there();
        self.stamp_list();
        self.stamp_host();
        let (low, high) = self.layers.split_at_mut(Id::Past as usize);
        let (app, past) = (&low[Id::App as usize].s, &mut high[0]);
        if (past.s.w, past.s.h) == (app.w, app.h) {
            past.s.px.copy_from_slice(&app.px);
        } else {
            past.s = app.clone();
        }
        past.opaque = true;
        past.touch(past.s.bounds());
        self.moves.kept = true;
    }
    /// The page in front is another one now: it comes in over the one before, or that one goes away.
    pub(super) fn turn_page(&mut self, back: bool) {
        if !std::mem::take(&mut self.moves.kept) || !self.settled() || self.keys.up.x > 0.0 {
            return;
        }
        self.stamp_list();
        self.stamp_host();
        let mut s = Spring::new(0.0, 13.5, 0.002);
        s.go(1.0, 0.0);
        (self.moves.page, self.moves.back) = (Some(s), back);
    }
    /// Nothing else can happen while pages move: whatever comes finds the new one at its place.
    pub(super) fn page_there(&mut self) {
        self.moves.page = None;
    }
    pub(super) fn page_turns(&self) -> bool {
        self.moves.page.is_some()
    }
    /// The strips above and below stay, what is between them moves.
    pub(super) fn page_scene(&self) -> Option<Vec<Put>> {
        let p = self.moves.page.as_ref()?.x.clamp(0.0, 1.0);
        let (w, all) = (self.w as f32, Rect::new(0, 0, self.w, self.h));
        let top = self.d.status;
        let room = Rect::new(0, top, self.w, self.h - top - self.nav());
        let (over, under, x, far) = if self.moves.back {
            (Id::Past, Id::App, p * w, (p - 1.0) * w * 0.3)
        } else {
            (Id::App, Id::Past, (1.0 - p) * w, -p * w * 0.3)
        };
        let x = x.round() as i32;
        let below = Rect::new(0, top, x, room.h);
        let mut out = vec![Put {
            id: Id::App,
            from: all,
            to: all,
        }];
        out.extend(seen(under, room, far.round() as i32, top, below));
        out.extend(seen(over, room, x, top, room));
        Some(out)
    }

    // --- dialogs ---

    /// How far its shadow reaches around a dialog.
    pub(super) fn dialog_room(&self) -> i32 {
        self.px(26.0)
    }
    /// A dialog that was drawn on the small layer comes up to `at`, or goes from there.
    pub(super) fn dialog_moves(&mut self, at: Rect, away: bool) {
        let far = (self.h - at.y + self.dialog_room()) as f32;
        let now = self.moves.rise.as_ref().map(|r| r.0.x);
        let mut s = if away {
            Spring::new(now.unwrap_or(0.0), 17.0, 1.0)
        } else {
            Spring::new(now.unwrap_or(far), 17.0, 0.5).bouncy(0.86)
        };
        s.go(if away { far } else { 0.0 }, 0.0);
        self.moves.rise = Some((s, at, away));
    }
    pub(super) fn dialog_put(&self) -> Option<Put> {
        let (y, at, _) = self.moves.rise.as_ref()?;
        let (m, s) = (self.dialog_room(), &self.layers[Id::Over as usize].s);
        let all = Rect::new(0, 0, self.w, self.h);
        let up = at.y - m + y.x.round() as i32;
        seen(Id::Over, s.bounds(), at.x - m, up, all)
    }
    /// It is part of the page from now on, or gone.
    pub(super) fn dialog_there(&mut self) {
        let Some((_, at, away)) = self.moves.rise.take() else {
            return;
        };
        if !away {
            let m = self.dialog_room();
            let (low, high) = self.layers.split_at_mut(Id::App as usize);
            let (card, app) = (&low[Id::Over as usize].s, &mut high[0]);
            app.s.draw(card, card.bounds(), at.x - m, at.y - m, 1.0);
            app.touch(Rect::new(at.x - m, at.y - m, card.w, card.h));
        }
        self.layers[Id::Over as usize].set(Surface::new(1, 1));
    }

    // --- the home screen ---

    /// How much closer home is: it steps back as an app or the lock screen leaves it.
    pub(super) fn home_nearer(&self, scene: &mut Vec<Put>, part: f32) {
        if self.moves.zooms {
            closer(scene, 1.0 + 0.09 * part.clamp(0.0, 1.0), self.w, self.h);
        }
    }

    /// A dropped icon goes the rest of the way by itself.
    pub(super) fn fly(&mut self, id: String, to: (f32, f32), v: (f32, f32)) {
        let (x, y) = self.over_at.middle();
        let mut s = (
            Spring::new(x, 19.0, 0.5).bouncy(0.8),
            Spring::new(y, 19.0, 0.5).bouncy(0.8),
        );
        s.0.go(to.0, v.0);
        s.1.go(to.1, v.1);
        self.moves.land = Some((id, s.0, s.1));
        self.moves.fading = false;
        // It was held a little larger than it is.
        self.zoom = Spring::new(self.zoom.x, 19.0, 0.004);
        self.zoom.go(10.0 / 11.0, 0.0);
    }

    pub(super) fn moves_tick(&mut self, dt: f32) -> bool {
        let mut busy = false;
        if let Some(p) = self.moves.page.as_mut() {
            p.step(dt);
            if p.moving() {
                busy = true;
            } else {
                self.page_there();
            }
        }
        if let Some(r) = self.moves.rise.as_mut() {
            r.0.step(dt);
            if r.0.moving() {
                busy = true;
            } else {
                self.dialog_there();
            }
        }
        if let Some((_, x, y)) = self.moves.land.as_mut() {
            x.step(dt);
            y.step(dt);
            let (at, moving) = ((x.x, y.x), x.moving() || y.moving());
            (self.over_at.x, self.over_at.y) = (
                at.0 as i32 - self.over_at.w / 2,
                at.1 as i32 - self.over_at.h / 2,
            );
            self.over_from = at;
            if moving {
                busy = true;
            } else {
                self.landed();
            }
        }
        // Over pages that move, a third layer is more than the first Tegras can mix.
        if self.moves.fading && (self.zoom.x < 0.3 || self.page.moving()) {
            self.moves.fading = false;
            self.zoom.jump(1.0);
        }
        self.moves.peek.step(dt);
        busy || self.moves.fading || self.moves.peek.moving()
    }
    /// The icon is part of its page again.
    pub(super) fn landed(&mut self) {
        if self.moves.land.take().is_some() {
            self.zoom.jump(1.0);
            self.draw_pages();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closer_fills_the_screen_from_the_middle() {
        let all = Rect::new(0, 0, 1000, 2000);
        let mut s = vec![Put {
            id: Id::Base,
            from: all,
            to: all,
        }];
        closer(&mut s, 1.1, 1000, 2000);
        assert_eq!(s[0].to, all);
        let f = s[0].from;
        assert!((f.x - 45).abs() <= 1 && (f.w - 909).abs() <= 1, "{f:?}");
        assert!((f.y - 91).abs() <= 1 && (f.h - 1818).abs() <= 1, "{f:?}");
        // Something small moves away from the middle and grows.
        let r = Rect::new(100, 100, 200, 200);
        let mut s = vec![Put {
            id: Id::Pages,
            from: Rect::new(0, 0, 200, 200),
            to: r,
        }];
        closer(&mut s, 1.1, 1000, 2000);
        assert_eq!(s[0].to, Rect::new(60, 10, 220, 220));
        assert_eq!(s[0].from, Rect::new(0, 0, 200, 200));
    }

    #[test]
    fn only_what_is_on_the_screen_is_shown() {
        let on = Rect::new(0, 0, 100, 100);
        let p = seen(Id::App, on, -30, 0, on).unwrap();
        assert_eq!(
            (p.from, p.to),
            (Rect::new(30, 0, 70, 100), Rect::new(0, 0, 70, 100))
        );
        assert_eq!(seen(Id::App, on, 100, 0, on), None);
        let p = scaled(Id::App, on, [-50.0, 20.0, 200.0, 50.0], on).unwrap();
        assert_eq!(
            (p.from, p.to),
            (Rect::new(25, 0, 50, 100), Rect::new(0, 20, 100, 50))
        );
        assert_eq!(scaled(Id::App, on, [100.0, 0.0, 20.0, 20.0], on), None);
    }
}
