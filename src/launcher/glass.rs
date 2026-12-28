// SPDX-License-Identifier: AGPL-3.0-or-later
//! How the lock screen moves: a sheet of glass.
//!
//! Pushed up, its lower edge is seen to be thick. What comes out below it is bent there, and a light runs along
//! it. As the finger pulls, what is on it goes, and only then does the PIN pad come up, its keys with a little
//! too much. When the screen wakes, or a notification needs room, the time stretches like something soft. The
//! wallpaper never moves.
//!
//! Only the edge is drawn for each frame, from the layers that are below it anyway. The other two draw the
//! whole layer from pictures that are there already, for a fraction of a second.

use super::*;
use crate::draw::surface::{over, scale};
use pshell_kit::draw::motion;

/// How high the part of the sheet is through which what is below it shows, in dp.
const EDGE: f32 = 66.0;
/// How wide the curve at its rim is, and how round its corners are.
const CURVE: f32 = 24.0;
const ROUND: f32 = 40.0;
/// How far a finger goes for the whole PIN pad, in dp.
pub(super) const PULL: f32 = 170.0;

/// The lower edge of the lock screen while it is lifted.
pub(super) struct Edge {
    /// What the layer has there.
    under: Surface,
    /// For which place and which layers below it was last drawn.
    drawn: Option<(i32, Vec<Put>)>,
}

/// From the lock screen to its PIN pad and back.
pub(super) struct Fade {
    /// The lock screen, the pad, and the pad before anything of it is there.
    pub(super) from: Surface,
    pub(super) to: Surface,
    pub(super) calm: Surface,
    /// 0 is the one, 1 is the other.
    pub(super) t: Spring,
}

/// The time grows or shrinks to its place.
pub(super) struct Stretch {
    /// How high it is, in parts of what it will be.
    high: Spring,
    /// How bright the screen is, and how far the shine has run over the time.
    light: Spring,
    shine: Option<Spring>,
}

/// The tall time by itself, which stands between the wallpaper and its first blade.
pub(super) struct Clock {
    /// The digits with their shadow, on nothing.
    pic: Surface,
    /// The row of the screen the picture begins at, and those the digits take.
    from: i32,
    rows: (i32, i32),
    /// Where the blade begins in each column. Empty without one.
    ridge: Vec<f32>,
    /// Nothing of it goes further down than this, and it is gone over so many rows before.
    floor: i32,
    soft: f32,
}

impl Clock {
    /// `at` is its place, how wide a digit is and how high.
    pub(super) fn new(
        time: &str,
        at: (f32, f32, f32, f32),
        (ink, drop): ([u32; 3], f32),
        (w, h): (i32, i32),
        ridge: Option<f32>,
        floor: i32,
        k: f32,
    ) -> Clock {
        let (x, y, wide, high) = at;
        // As far as its shadow goes.
        let room = (wide * 0.4).ceil() as i32 + 3;
        let from = (y as i32 - room).max(0);
        let mut pic = Surface::new(w, high.ceil() as i32 + y as i32 - from + room);
        steel::digits(&mut pic, time, (x, y - from as f32), wide, high, ink, drop);
        let top = |r: f32| {
            (0..w)
                .map(|x| steel::blade_top(w as f32, h as f32, r, x as f32 + 0.5))
                .collect()
        };
        Clock {
            pic,
            from,
            rows: (y as i32, (y + high) as i32),
            ridge: ridge.map_or(vec![], top),
            floor: floor.min(h),
            soft: 12.0 * k,
        }
    }
    /// Draws it `high` times as high as it is, from the same upper edge.
    pub(super) fn draw(&self, s: &mut Surface, high: f32) {
        let w = self.pic.w;
        if s.w != w {
            return;
        }
        let (top, low) = (self.rows.0 as f32, self.rows.1 as f32);
        for y in self.from..self.floor.min(s.h) {
            let row = row_of(y as f32 + 0.5, (top, low), high) as i32 - self.from;
            if row >= self.pic.h {
                break;
            }
            let part = ((self.floor - y) as f32 / self.soft).min(1.0);
            let out = &mut s.px[(y * w) as usize..][..w as usize];
            for (x, (o, p)) in out.iter_mut().zip(self.pic.row_at(row.max(0))).enumerate() {
                if *p == 0 {
                    continue;
                }
                let seen = self
                    .ridge
                    .get(x)
                    .map_or(1.0, |r| (r + 0.5 - y as f32).clamp(0.0, 1.0));
                let part = (part * seen * 256.0) as u32;
                *o = over(scale(*p, part), *o) | 0xff00_0000;
            }
        }
    }
}

/// Two colours, both without opacity, mixed in 256ths.
fn mixed(a: u32, b: u32, t: u32) -> u32 {
    let lo = ((a & 0xff_00ff) * (256 - t) + (b & 0xff_00ff) * t) >> 8 & 0xff_00ff;
    let hi = ((a >> 8 & 0xff_00ff) * (256 - t) + (b >> 8 & 0xff_00ff) * t) & 0xff00_ff00;
    lo | hi
}
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Adds `part` 256ths of what is different between two pictures.
fn plus(on: u32, from: u32, to: u32, part: u32) -> u32 {
    let one = |at: u32| {
        let v = |c: u32| (c >> at & 255) as i32;
        let v = v(on) + ((v(to) - v(from)) * part as i32 >> 8);
        (v.clamp(0, 255) as u32) << at
    };
    0xff00_0000 | one(16) | one(8) | one(0)
}
/// How much of the lock screen has gone, and how much of the pad has come. They are hardly ever both seen:
/// two times, or a button behind the keys, look broken.
fn parts(t: f32) -> (f32, f32) {
    (smooth(t / 0.46), smooth((t - 0.38) / 0.62))
}

/// Which row of the time is seen at one of the screen, where it is `high` times as high.
fn row_of(y: f32, (top, low): (f32, f32), high: f32) -> f32 {
    let now = top + (low - top) * high;
    if y <= top {
        y
    } else if y < now {
        top + (y - top) / high
    } else {
        low + y - now
    }
}

/// Bends the picture `below` in the last rows of the sheet. `under` is what the sheet has there itself, `lift`
/// how much of a sheet it is by now and `run` where along it the light is, both from 0 to 1. `below` begins
/// `more` rows further up than `under`.
pub(super) fn bend(
    under: &Surface,
    below: &Surface,
    more: i32,
    lift: f32,
    run: f32,
    k: f32,
) -> Surface {
    let (w, h) = (under.w, under.h);
    let mut out = Surface::new(w, h);
    let (curve, round) = (CURVE * k, (ROUND * k * lift).min(h as f32));
    let line = (1.3 * k).max(1.0);
    // Along the sheet everything is the same but the corners and the light.
    let shine: Vec<f32> = (0..w)
        .map(|x| {
            let d = x as f32 / w as f32 - (run * 1.5 - 0.25);
            0.30 + 0.70 * (-d * d * 22.0).exp()
        })
        .collect();
    for y in 0..h {
        let up = h as f32 - y as f32 - 0.5;
        // The wallpaper of the sheet thins out downwards, and is all there while it lies.
        let clear = smooth(1.0 - (up - curve * 0.5) / (h as f32 - curve * 0.5)) * lift;
        let own = under.row_at(y);
        for x in 0..w {
            let side = (x as f32 + 0.5).min(w as f32 - x as f32 - 0.5);
            let right = 2 * x > w;
            // How far inside the sheet, and which way its rim is from here.
            let (inside, nx, ny) = if side < round && up < round {
                let (dx, dy) = (round - side, round - up);
                let d = dx.hypot(dy).max(0.001);
                (round - d, if right { dx / d } else { -dx / d }, dy / d)
            } else {
                (up, 0.0, 1.0)
            };
            let cover = (inside + 0.5).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            // Near the rim the glass curves away and shows what is further in, upside down at the very end.
            let q = (1.0 - inside / curve).clamp(0.0, 1.0) * lift;
            let bent = q * q * curve * 1.7;
            let at = |part: f32| {
                let (sx, sy) = (
                    x as f32 - nx * bent * part,
                    (y + more) as f32 - ny * bent * part,
                );
                below.at(
                    (sx as i32).clamp(0, below.w - 1),
                    (sy as i32).clamp(0, below.h - 1),
                )
            };
            let mut c = at(1.0);
            if bent > 1.0 {
                // Colours part a little there.
                c = c & 0xff00_ff00 | at(0.90) & 0x00ff_0000 | at(1.10) & 0x0000_00ff;
            }
            let body = 0.10 + 0.10 * q;
            c = mixed(c | 0xff00_0000, 0xffff_ffff, (body * lift * 256.0) as u32);
            c = mixed(own[x as usize] | 0xff00_0000, c, (clear * 256.0) as u32);
            // The rim itself, and a softer light inside it.
            let rim = (1.0 - (inside - line * 0.5).abs() / line).clamp(0.0, 1.0);
            let glow = (1.0 - inside / (curve * 0.45)).clamp(0.0, 1.0);
            let a = (rim * 0.85 + glow * glow * 0.22) * shine[x as usize] * lift;
            c = mixed(c, 0xffff_ffff, (a.min(1.0) * 256.0) as u32);
            out.px[(y * w + x) as usize] = scale(c, (cover * 256.0) as u32);
        }
    }
    out
}

trait Rows {
    fn row_at(&self, y: i32) -> &[u32];
}
impl Rows for Surface {
    fn row_at(&self, y: i32) -> &[u32] {
        &self.px[(y * self.w) as usize..][..self.w as usize]
    }
}

impl Launcher {
    /// Whether the lock screen moves this way, and not only up.
    pub(super) fn glassy(&self) -> bool {
        self.cfg.on("lockGlass") && motion::scale() > 0.0
    }

    // --- the edge ---

    /// The sheet is on its way, and something shows below it.
    pub(super) fn lock_lifts(&self) -> bool {
        self.lock.on && self.lock.up.x > 0.0 && self.glassy()
    }

    /// The lower edge of the lock screen, over what is below it now.
    pub(super) fn draw_edge(&mut self, up: i32, below: &[Put]) {
        let (w, h, k) = (self.w, self.h, self.k);
        let high = self.px(EDGE).min(h / 3);
        let from = Rect::new(0, h - high, w, high);
        let edge = self.lock.edge.get_or_insert_with(|| {
            let mut under = Surface::new(w, high);
            under.draw(&self.layers[Id::Lock as usize].s, from, 0, 0, 1.0);
            Edge { under, drawn: None }
        });
        let now = Some((up, below.to_vec()));
        if edge.drawn == now {
            return;
        }
        edge.drawn = now;
        // What the rim shows is further in, and what is below the sheet there isn't needed at all.
        let more = (CURVE * k * 1.9) as i32;
        let top = h - up - high - more;
        let mut back = Surface::new(w, high + more);
        let moved: Vec<Put> = below
            .iter()
            .map(|p| Put {
                to: Rect::new(p.to.x, p.to.y - top, p.to.w, p.to.h),
                ..*p
            })
            .collect();
        self.snap_for(&moved);
        self.compose_scene(&mut back, &moved);
        let lift = smooth(up as f32 / (EDGE * k * 1.3));
        let run = up as f32 / h as f32;
        let Some(edge) = &self.lock.edge else { return };
        let pic = bend(&edge.under, &back, more, lift, run, k);
        let l = &mut self.layers[Id::Lock as usize];
        l.opaque = false;
        for y in 0..high {
            let i = ((from.y + y) * w) as usize;
            l.s.px[i..i + w as usize].copy_from_slice(pic.row_at(y));
        }
        self.drew(Id::Lock, from);
    }
    /// It lies on the screen again, and has no edge.
    pub(super) fn drop_edge(&mut self) {
        let Some(e) = self.lock.edge.take() else {
            return;
        };
        let l = &mut self.layers[Id::Lock as usize];
        l.opaque = true;
        if l.s.w == e.under.w && l.s.h >= e.under.h {
            let from = l.s.h - e.under.h;
            let i = (from * l.s.w) as usize;
            l.s.px[i..i + e.under.px.len()].copy_from_slice(&e.under.px);
            let r = Rect::new(0, from, e.under.w, e.under.h);
            self.drew(Id::Lock, r);
        }
    }

    /// The home screen as the sheet leaves it: the icons fly in from close by, the rest only comes a little
    /// closer. `part` of the screen is still covered.
    pub(super) fn home_flies_in(&self, scene: &mut Vec<Put>, part: f32) {
        if !self.moves.zooms {
            return;
        }
        let part = part.clamp(0.0, 1.0);
        let (mut icons, mut rest): (Vec<Put>, Vec<Put>) =
            scene.drain(..).partition(|p| p.id == Id::Pages);
        moves::closer(&mut rest, 1.0 + 0.10 * part, self.w, self.h);
        moves::closer(&mut icons, 1.0 + 0.42 * part * part, self.w, self.h);
        scene.extend(rest);
        scene.extend(icons);
    }

    // --- the PIN pad ---

    /// The finger begins to pull the pad up, or it goes by itself.
    pub(super) fn fade_begin(&mut self) {
        if self.lock.fade.is_some() {
            return;
        }
        self.still();
        let was = self.lock.asking;
        let mut draw = |asking: bool| {
            self.lock.asking = asking;
            self.draw_lock();
            self.layers[Id::Lock as usize].s.clone()
        };
        let (from, to) = (draw(false), draw(true));
        let t = Spring::new(if was { 1.0 } else { 0.0 }, 17.0, 0.003).bouncy(0.62);
        self.lock.asking = was;
        self.lock.fade = Some(Fade {
            from,
            to,
            calm: std::mem::take(&mut self.lock.calm),
            t,
        });
        self.show_fade();
    }
    /// Draws where it is now.
    pub(super) fn show_fade(&mut self) {
        let Some(f) = &self.lock.fade else { return };
        let (w, h) = (self.w, self.h);
        let l = &mut self.layers[Id::Lock as usize];
        if [&f.from, &f.to, &f.calm, &l.s]
            .iter()
            .any(|s| (s.w, s.h) != (w, h))
        {
            self.lock.fade = None;
            return;
        }
        let (gone, come) = parts(f.t.x);
        let (gone, come) = ((gone * 256.0) as u32, (come * 256.0) as u32);
        // The pad comes from a little further down, and goes a little too far.
        let up = if w > h {
            0.0
        } else {
            (1.0 - f.t.x) * 40.0 * self.k
        };
        let up = up.round() as i32;
        for y in 0..h {
            let out = &mut l.s.px[(y * w) as usize..][..w as usize];
            let (from, calm) = (f.from.row_at(y), f.calm.row_at(y));
            match gone {
                0 => out.copy_from_slice(from),
                256 => out.copy_from_slice(calm),
                _ => {
                    for ((o, a), b) in out.iter_mut().zip(from).zip(calm) {
                        *o = mixed(*a, *b, gone);
                    }
                }
            }
            if come == 0 || !(0..h).contains(&(y - up)) {
                continue;
            }
            // Only the pad itself moves, not what it lies on.
            let (calm, to) = (f.calm.row_at(y - up), f.to.row_at(y - up));
            for ((o, a), b) in out.iter_mut().zip(calm).zip(to) {
                if a != b {
                    *o = plus(*o, *a, *b, come);
                }
            }
        }
        self.drew(Id::Lock, Rect::new(0, 0, w, h));
    }

    // --- the time ---

    /// The rows the tall time takes changed from `old` to `new`, or the screen just woke.
    pub(super) fn stretch(&mut self, old: Option<(i32, i32)>, new: (i32, i32)) {
        let wakes = old.is_none();
        let long = (new.1 - new.0).max(1) as f32;
        let high = old.map_or(0.62, |o| ((o.1 - new.0) as f32 / long).clamp(0.4, 2.2));
        let mut s = Stretch {
            high: Spring::new(high, 13.0, 0.002).bouncy(0.58),
            light: Spring::new(if wakes { 0.0 } else { 1.0 }, 11.0, 0.004),
            shine: wakes.then(|| {
                let mut s = Spring::new(0.0, 5.5, 0.01);
                s.go(1.0, 0.0);
                s
            }),
        };
        s.high.go(1.0, 0.0);
        s.light.go(1.0, 0.0);
        self.lock.stretch = Some(s);
        self.show_stretch();
    }
    fn show_stretch(&mut self) {
        let (Some(s), Some(clock)) = (&self.lock.stretch, &self.lock.clock) else {
            self.lock.stretch = None;
            return;
        };
        let (w, h) = (self.w, self.h);
        let l = &mut self.layers[Id::Lock as usize];
        if (self.lock.bare.w, self.lock.bare.h, l.s.w, l.s.h) != (w, h, w, h) {
            self.lock.stretch = None;
            return;
        }
        l.s.px.copy_from_slice(&self.lock.bare.px);
        clock.draw(&mut l.s, s.high.x);
        let light = (s.light.x.clamp(0.0, 1.0) * 256.0) as u32;
        let top = clock.rows.0 as f32;
        let now = top + (clock.rows.1 as f32 - top) * s.high.x;
        // A band of light, leaning as the light everywhere does.
        let wide = w as f32 * 0.16;
        let shine = s.shine.map(|s| s.x * (w as f32 * 1.5 + 2.0 * wide) - wide);
        for y in 0..h {
            let out = &mut l.s.px[(y * w) as usize..][..w as usize];
            if light < 256 {
                for o in out.iter_mut() {
                    *o = scale(*o, light) | 0xff00_0000;
                }
            }
            let Some(at) = shine.filter(|_| (top..now).contains(&(y as f32))) else {
                continue;
            };
            let at = at - (y as f32 - top) * 0.42;
            let (a, b) = ((at - wide) as i32, (at + wide) as i32);
            for x in a.clamp(0, w)..b.clamp(0, w) {
                let o = &mut out[x as usize];
                // Only what is bright already is metal.
                let bright = (*o >> 8 & 255).saturating_sub(96);
                let near = 1.0 - ((x as f32 - at) / wide).abs();
                let a = near * near * bright as f32 / 159.0 * 0.9;
                *o = over(color(0xffffff, a), *o);
            }
        }
        self.drew(Id::Lock, Rect::new(0, 0, w, h));
    }
    /// Everything is at its place at once: a finger came.
    pub(super) fn still(&mut self) {
        if self.lock.stretch.take().is_none() {
            return;
        }
        let (l, bare) = (&mut self.layers[Id::Lock as usize], &self.lock.bare);
        if let Some(clock) = &self.lock.clock
            && (l.s.w, l.s.h) == (bare.w, bare.h)
        {
            l.s.px.copy_from_slice(&bare.px);
            clock.draw(&mut l.s, 1.0);
            self.drew(Id::Lock, Rect::new(0, 0, self.w, self.h));
        }
    }

    /// True while anything of this moves.
    pub(super) fn glass_tick(&mut self, dt: f32) -> bool {
        if let Some(s) = &mut self.lock.stretch {
            s.high.step(dt);
            s.light.step(dt);
            let mut on = s.high.moving() || s.light.moving();
            if let Some(shine) = &mut s.shine {
                shine.step(dt);
                on |= shine.moving();
            }
            if on {
                self.show_stretch();
            } else {
                self.still();
            }
            return true;
        }
        let held = self.lock.from.is_some();
        let Some(f) = self.lock.fade.as_mut().filter(|_| !held) else {
            return false;
        };
        f.t.step(dt);
        if f.t.moving() {
            self.show_fade();
        } else {
            f.t.x = f.t.to;
            self.show_fade();
            self.lock.fade = None;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stretched_time_has_no_gap() {
        let clock = (100.0, 300.0);
        for high in [0.5, 0.8, 1.0, 1.3] {
            assert_eq!(row_of(40.0, clock, high), 40.0);
            let now = 100.0 + 200.0 * high;
            assert!((row_of(now, clock, high) - 300.0).abs() < 0.01);
            assert!((row_of(now + 9.0, clock, high) - 309.0).abs() < 0.01);
            let mut last = 0.0;
            for y in 0..500 {
                let r = row_of(y as f32, clock, high);
                assert!(
                    r >= last && r - last < (1.0 / high).max(1.0) + 0.01,
                    "{high} at {y}"
                );
                last = r;
            }
        }
        assert_eq!(row_of(222.0, clock, 1.0), 222.0);
    }

    #[test]
    fn the_lock_screen_has_gone_before_the_pad_comes() {
        assert_eq!((parts(0.0), parts(1.0)), ((0.0, 0.0), (1.0, 1.0)));
        for i in 0..=130 {
            let (gone, come) = parts(i as f32 / 100.0);
            assert!((1.0 - gone).min(come) < 0.06, "{gone} {come} at {i}");
        }
    }

    fn plain(w: i32, h: i32, c: u32) -> Surface {
        let mut s = Surface::new(w, h);
        s.clear(s.bounds(), c);
        s
    }

    #[test]
    fn a_sheet_that_lies_has_no_edge() {
        let (own, below) = (plain(200, 60, 0xff20_3040), plain(200, 100, 0xffc0_8040));
        let s = bend(&own, &below, 40, 0.0, 0.0, 1.0);
        assert!(s.px == own.px);
    }

    #[test]
    fn lifted_it_is_clear_at_the_rim_and_itself_further_up() {
        let (own, below) = (plain(200, 66, 0xff00_0000), plain(200, 106, 0xff00_8000));
        let s = bend(&own, &below, 40, 1.0, 0.5, 1.0);
        let green = |x: i32, y: i32| s.at(x, y) >> 8 & 255;
        assert!(green(100, 0) < 8, "{}", green(100, 0));
        assert!(green(100, 50) > 100);
        for y in 1..50 {
            assert!(green(100, y) + 2 >= green(100, y - 1), "at {y}");
        }
        // Round corners, and nothing shines through anywhere else.
        assert_eq!((s.at(0, 65), s.at(199, 65)), (0, 0));
        assert!((40..160).all(|x| s.at(x, 60) >> 24 == 255));
        // The light on the rim is where it has run to.
        let bright = |x: i32| (60..66).map(|y| s.at(x, y) & 255).max().unwrap();
        assert!(
            bright(100) > bright(45) + 40,
            "{} {}",
            bright(100),
            bright(45)
        );
    }

    #[test]
    fn the_rim_bends_what_is_below_it() {
        // A line across, below the sheet: near the rim it is seen somewhere else.
        let own = plain(200, 66, 0xff00_0000);
        let mut below = plain(200, 106, 0xff00_0000);
        below.clear(Rect::new(0, 68, 200, 6), 0xff00_ff00);
        let s = bend(&own, &below, 40, 1.0, 9.0, 1.0);
        let rows: Vec<i32> = (0..66).filter(|y| s.at(100, *y) >> 8 & 255 > 150).collect();
        assert!(rows.iter().any(|y| *y > 58), "again at the rim: {rows:?}");
        assert!(!rows.iter().any(|y| (40..55).contains(y)), "{rows:?}");
    }
}
