// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the picture editor does to a picture: lines, arrows and frames on it, parts of it hidden, the edges cut
//! off, and the whole turned. Everything is kept as it was drawn, in the picture's own pixels, and only put
//! together at the end, so each step can be taken back.

use super::surface::{Rect, Surface, over, scale};
use std::sync::Arc;

pub type Point = (f32, f32);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tool {
    Pen,
    /// Wide, and what is below shines through.
    Marker,
    Arrow,
    Frame,
    /// Makes what is below unreadable.
    Hide,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub tool: Tool,
    pub color: u32,
    /// Of the line. For [`Tool::Hide`], how large its squares are.
    pub width: f32,
    pub points: Vec<Point>,
    /// Which way the squares of [`Tool::Hide`] are mixed up.
    pub seed: u64,
}
/// Another one each time, that nobody can guess.
pub fn seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::hash::RandomState::new().build_hasher().finish()
}

/// How much of each pixel is covered, in a part of a picture.
struct Cover {
    r: Rect,
    a: Vec<u8>,
}
impl Cover {
    fn new(r: Rect) -> Cover {
        Cover {
            r,
            a: vec![0; (r.w.max(0) * r.h.max(0)) as usize],
        }
    }
    /// A line with round ends. Where lines meet nothing is counted twice.
    fn line(&mut self, a: Point, b: Point, radius: f32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let long = dx * dx + dy * dy;
        let on = Rect::new(
            (a.0.min(b.0) - radius).floor() as i32 - 1,
            (a.1.min(b.1) - radius).floor() as i32 - 1,
            (dx.abs() + 2.0 * radius).ceil() as i32 + 3,
            (dy.abs() + 2.0 * radius).ceil() as i32 + 3,
        )
        .clip(&self.r);
        for y in on.y..on.y + on.h {
            let row = ((y - self.r.y) * self.r.w - self.r.x) as isize;
            for x in on.x..on.x + on.w {
                let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
                let t = if long > 0.0 {
                    ((px * dx + py * dy) / long).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let (ex, ey) = (px - dx * t, py - dy * t);
                let far = ex * ex + ey * ey;
                if far >= (radius + 0.5) * (radius + 0.5) {
                    continue;
                }
                let c = ((radius + 0.5 - far.sqrt()).min(1.0) * 255.0) as u8;
                let o = &mut self.a[(row + x as isize) as usize];
                *o = c.max(*o);
            }
        }
    }
}

impl Mark {
    /// The same somewhere else: `to` says where a point goes, and `k` how much larger everything is.
    pub fn moved(&self, to: impl Fn(Point) -> Point, k: f32) -> Mark {
        Mark {
            width: self.width * k,
            points: self.points.iter().map(|p| to(*p)).collect(),
            ..self.clone()
        }
    }

    fn ends(&self) -> Option<(Point, Point)> {
        Some((*self.points.first()?, *self.points.last()?))
    }
    /// The part of the picture it can touch.
    pub fn bounds(&self) -> Rect {
        let fold = |f: fn(f32, f32) -> f32, start: f32| {
            self.points
                .iter()
                .fold((start, start), |o, p| (f(o.0, p.0), f(o.1, p.1)))
        };
        if self.points.is_empty() {
            return Rect::default();
        }
        let (a, b) = (fold(f32::min, f32::MAX), fold(f32::max, f32::MIN));
        // The point of an arrow is wider than its line.
        let m = match self.tool {
            Tool::Hide => 1.0,
            Tool::Arrow => self.width * 3.2 + 2.0,
            _ => self.width / 2.0 + 2.0,
        };
        let (x, y) = ((a.0 - m).floor(), (a.1 - m).floor());
        Rect::new(
            x as i32,
            y as i32,
            (b.0 + m - x).ceil() as i32 + 1,
            (b.1 + m - y).ceil() as i32 + 1,
        )
    }
    /// Too small to have been meant.
    pub fn nothing(&self) -> bool {
        match (self.tool, self.ends()) {
            (_, None) => true,
            (Tool::Pen | Tool::Marker, _) => false,
            (_, Some((a, b))) => (a.0 - b.0).hypot(a.1 - b.1) < self.width,
        }
    }

    pub fn draw(&self, s: &mut Surface) {
        self.draw_in(s, s.bounds());
    }
    /// Only what falls within `on`.
    pub fn draw_in(&self, s: &mut Surface, on: Rect) {
        let Some((from, to)) = self.ends() else {
            return;
        };
        if self.tool == Tool::Hide {
            let r = Rect::new(
                from.0.min(to.0).floor() as i32,
                from.1.min(to.1).floor() as i32,
                (from.0 - to.0).abs().ceil() as i32,
                (from.1 - to.1).abs().ceil() as i32,
            );
            return hide(
                s,
                r.clip(&on),
                self.width.round().max(2.0) as i32,
                self.seed,
            );
        }
        let mut c = Cover::new(self.bounds().clip(&on).clip(&s.bounds()));
        if c.r.empty() {
            return;
        }
        let half = self.width / 2.0;
        match self.tool {
            Tool::Arrow => {
                let (dx, dy) = (to.0 - from.0, to.1 - from.1);
                let long = dx.hypot(dy).max(0.01);
                let side = (self.width * 3.2).min(long * 0.6);
                c.line(from, to, half);
                for turn in [0.62f32, -0.62] {
                    let (sin, cos) = turn.sin_cos();
                    let (ux, uy) = (-dx / long, -dy / long);
                    let b = (
                        to.0 + (ux * cos - uy * sin) * side,
                        to.1 + (ux * sin + uy * cos) * side,
                    );
                    c.line(to, b, half);
                }
            }
            Tool::Frame => {
                let (a, b) = (from, to);
                for (p, q) in [
                    ((a.0, a.1), (b.0, a.1)),
                    ((b.0, a.1), (b.0, b.1)),
                    ((b.0, b.1), (a.0, b.1)),
                    ((a.0, b.1), (a.0, a.1)),
                ] {
                    c.line(p, q, half);
                }
            }
            _ => smooth(&self.points, |a, b| c.line(a, b, half)),
        }
        let alpha = if self.tool == Tool::Marker { 0.45 } else { 1.0 };
        let ink = 0xff00_0000 | self.color;
        for y in 0..c.r.h {
            let at = ((c.r.y + y) * s.w + c.r.x) as usize;
            let row = &c.a[(y * c.r.w) as usize..][..c.r.w as usize];
            for (o, &cover) in s.px[at..].iter_mut().zip(row) {
                if cover > 0 {
                    let a = (cover as f32 / 255.0 * alpha * 256.0) as u32;
                    *o = over(scale(ink, a), *o);
                }
            }
        }
    }
}

/// A line through the middles between the points, bent towards each point: a finger's path without corners.
fn smooth(p: &[Point], mut line: impl FnMut(Point, Point)) {
    let mid = |a: Point, b: Point| ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
    match p {
        [] => {}
        [a] => line(*a, *a),
        [a, b] => line(*a, *b),
        _ => {
            let mut at = p[0];
            for i in 1..p.len() {
                let (bend, to) = if i + 1 < p.len() {
                    (p[i], mid(p[i], p[i + 1]))
                } else {
                    (mid(at, p[i]), p[i])
                };
                let steps = ((at.0 - to.0).hypot(at.1 - to.1) / 6.0).clamp(1.0, 16.0) as i32;
                let from = at;
                for n in 1..=steps {
                    let t = n as f32 / steps as f32;
                    let q = |a: f32, b: f32, c: f32| {
                        a * (1.0 - t) * (1.0 - t) + 2.0 * b * t * (1.0 - t) + c * t * t
                    };
                    let next = (q(from.0, bend.0, to.0), q(from.1, bend.1, to.1));
                    line(at, next);
                    at = next;
                }
            }
        }
    }
}

/// Large squares of one colour each. From squares alone the text below can be guessed, by trying which letters
/// would give the same ones, so each square takes the colour of another one near it, and only roughly.
fn hide(s: &mut Surface, r: Rect, side: i32, seed: u64) {
    let r = r.clip(&s.bounds());
    if r.empty() {
        return;
    }
    let (cols, rows) = ((r.w + side - 1) / side, (r.h + side - 1) / side);
    let cell = |c: i32, l: i32| Rect::new(r.x + c * side, r.y + l * side, side, side).clip(&r);
    let mut mean = Vec::with_capacity((cols * rows) as usize);
    for l in 0..rows {
        for c in 0..cols {
            let b = cell(c, l);
            let mut sum = [0u64; 3];
            for y in b.y..b.y + b.h {
                for p in &s.px[(y * s.w + b.x) as usize..][..b.w as usize] {
                    for (n, v) in sum.iter_mut().enumerate() {
                        *v += (p >> (n * 8) & 255) as u64;
                    }
                }
            }
            let n = (b.w * b.h).max(1) as u64;
            mean.push((0..3).fold(0xff00_0000u32, |o, i| {
                o | ((sum[i] / n) as u32 & 0xf8 | 4) << (i * 8)
            }));
        }
    }
    let mut dice = seed | 1;
    for l in 0..rows {
        for c in 0..cols {
            let mut step = || {
                // xorshift64
                dice ^= dice << 13;
                dice ^= dice >> 7;
                dice ^= dice << 17;
                (dice >> 32) as i32 & 0xffff
            };
            let near = |v: i32, by: i32, n: i32| (v + by % 5 - 2).clamp(0, n - 1);
            let from = (near(c, step(), cols), near(l, step(), rows));
            s.clear(cell(c, l), mean[(from.1 * cols + from.0) as usize]);
        }
    }
}

/// Where a point goes when a picture of this size is turned to the right this many times.
pub fn turned(p: Point, (w, h): (f32, f32), turns: u8) -> Point {
    match turns % 4 {
        0 => p,
        1 => (h - p.1, p.0),
        2 => (w - p.0, h - p.1),
        _ => (p.1, w - p.0),
    }
}
/// The size it has then.
pub fn turned_size((w, h): (f32, f32), turns: u8) -> (f32, f32) {
    if turns % 2 == 1 { (h, w) } else { (w, h) }
}
/// Part of a picture, turned.
pub fn part(s: &Surface, r: Rect, turns: u8) -> Surface {
    let r = r.clip(&s.bounds());
    let (w, h) = if turns % 2 == 1 {
        (r.h, r.w)
    } else {
        (r.w, r.h)
    };
    let mut out = Surface::new(w, h);
    if turns % 4 == 0 {
        out.draw(s, r, 0, 0, 1.0);
        return out;
    }
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = match turns % 4 {
                1 => (y, r.h - 1 - x),
                2 => (r.w - 1 - x, r.h - 1 - y),
                _ => (r.w - 1 - y, x),
            };
            out.px[(y * w + x) as usize] = s.px[((r.y + fy) * s.w + r.x + fx) as usize];
        }
    }
    out
}

/// Which pixels of a picture go into one of the screen, and how much of each: 256 in all.
fn spans(from: i32, n: i32, at: f32, z: f32, max: i32) -> Vec<(i32, Vec<u32>)> {
    let each = 1.0 / z;
    (from..from + n)
        .map(|i| {
            let (mut a, mut b) = ((i as f32 - at) * each, (i as f32 + 1.0 - at) * each);
            if each < 1.0 {
                // Larger than it is: between the two nearest.
                let mid = (a + b) / 2.0;
                (a, b) = (mid - 0.5, mid + 0.5);
            }
            let first = (a + 0.001).floor();
            let last = ((b - 0.001).floor()).max(first);
            let mut w: Vec<u32> = (first as i32..=last as i32)
                .map(|j| {
                    let part = (b.min(j as f32 + 1.0) - a.max(j as f32)).max(0.0);
                    (part / (b - a) * 256.0) as u32
                })
                .collect();
            let sum: u32 = w.iter().sum();
            let most = (0..w.len()).max_by_key(|i| w[*i]).unwrap_or(0);
            w[most] += 256 - sum.min(256);
            // What lies outside counts as the pixel at the edge.
            let (lo, hi) = (first as i32, last as i32);
            if lo < 0 || hi >= max {
                let start = lo.clamp(0, max - 1);
                let mut c = vec![0; (hi.clamp(0, max - 1) - start + 1) as usize];
                for (n, v) in w.iter().enumerate() {
                    c[((lo + n as i32).clamp(0, max - 1) - start) as usize] += v;
                }
                return (start, c);
            }
            (lo, w)
        })
        .collect()
}

/// Draws a picture `z` times as large with its corner at `at`, as far as that is within `on`. Each pixel is the
/// mean of all that fall on it, so letters stay as smooth as they can be.
pub fn show(s: &mut Surface, on: Rect, pic: &Surface, at: Point, z: f32) {
    let place = |a: f32, long: i32| {
        let (b, e) = (a.round() as i32, (a + long as f32 * z).round() as i32);
        (b, (e - b).max(1))
    };
    let ((x, w), (y, h)) = (place(at.0, pic.w), place(at.1, pic.h));
    let r = Rect::new(x, y, w, h).clip(&on).clip(&s.bounds());
    if r.empty() {
        return;
    }
    let (xs, ys) = (
        spans(r.x, r.w, at.0, z, pic.w),
        spans(r.y, r.h, at.1, z, pic.h),
    );
    const EVEN: u32 = 0x00ff_00ff;
    let across = |j: i32| -> Vec<u32> {
        let row = &pic.px[(j * pic.w) as usize..][..pic.w as usize];
        xs.iter()
            .map(|(from, w)| {
                let (mut rb, mut g) = (0u32, 0u32);
                for (p, w) in row[*from as usize..].iter().zip(w) {
                    rb += (p & EVEN) * w;
                    g += (p >> 8 & 255) * w;
                }
                rb >> 8 & EVEN | g & 0xff00
            })
            .collect()
    };
    // The rows that the next one of the screen may need as well.
    let mut rows: std::collections::VecDeque<(i32, Vec<u32>)> = Default::default();
    for (n, (from, w)) in ys.iter().enumerate() {
        while rows.front().is_some_and(|r| r.0 < *from) {
            rows.pop_front();
        }
        for j in *from..*from + w.len() as i32 {
            if rows.back().is_none_or(|r| r.0 < j) {
                rows.push_back((j, across(j)));
            }
        }
        let out = &mut s.px[((r.y + n as i32) * s.w + r.x) as usize..][..r.w as usize];
        for (i, o) in out.iter_mut().enumerate() {
            let (mut rb, mut g) = (0u32, 0u32);
            for ((_, row), w) in rows.iter().zip(w) {
                rb += (row[i] & EVEN) * w;
                g += (row[i] >> 8 & 255) * w;
            }
            *o = 0xff00_0000 | rb >> 8 & EVEN | g & 0xff00;
        }
    }
}

/// Everything that was done to a picture.
#[derive(Clone, Debug, PartialEq)]
pub struct Edit {
    pub marks: Vec<Arc<Mark>>,
    /// What is left of it: left, top, right and bottom, in its own pixels.
    pub crop: [f32; 4],
    /// How often it is turned to the right.
    pub turns: u8,
}
impl Edit {
    pub fn new(w: i32, h: i32) -> Edit {
        Edit {
            marks: vec![],
            crop: [0.0, 0.0, w as f32, h as f32],
            turns: 0,
        }
    }
    pub fn rect(&self) -> Rect {
        let [x0, y0, x1, y1] = self.crop.map(|v| v.round() as i32);
        Rect::new(x0, y0, (x1 - x0).max(1), (y1 - y0).max(1))
    }
    /// The picture as it is with all of that.
    pub fn finish(&self, pic: &Surface) -> Surface {
        if self.marks.is_empty() {
            return part(pic, self.rect(), self.turns);
        }
        let mut s = pic.clone();
        self.marks.iter().for_each(|m| m.draw(&mut s));
        part(&s, self.rect(), self.turns)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(w: i32, h: i32) -> Surface {
        let mut s = Surface::new(w, h);
        s.clear(s.bounds(), 0xffff_ffff);
        s
    }
    fn mark(tool: Tool, width: f32, points: &[Point]) -> Mark {
        Mark {
            tool,
            color: 0xff0000,
            width,
            points: points.to_vec(),
            seed: 7,
        }
    }

    #[test]
    fn lines_stay_in_their_bounds() {
        for tool in [
            Tool::Pen,
            Tool::Marker,
            Tool::Arrow,
            Tool::Frame,
            Tool::Hide,
        ] {
            let m = mark(tool, 6.0, &[(20.0, 30.0), (60.0, 25.0), (70.0, 80.0)]);
            let mut s = white(100, 100);
            for i in 0..s.px.len() {
                // Something to hide.
                s.px[i] = if i % 3 == 0 { 0xff00_0000 } else { 0xffff_ffff };
            }
            let old = s.clone();
            m.draw(&mut s);
            let b = m.bounds();
            let mut n = 0;
            for y in 0..100 {
                for x in 0..100 {
                    if s.at(x, y) != old.at(x, y) {
                        n += 1;
                        assert!(
                            b.has(x as f32, y as f32),
                            "{tool:?} at {x} {y}, not in {b:?}"
                        );
                    }
                }
            }
            assert!(n > 200, "{tool:?} drew {n}");
        }
    }

    #[test]
    fn a_marker_is_even_where_its_line_crosses_itself() {
        let mut s = white(80, 80);
        let m = mark(
            Tool::Marker,
            12.0,
            &[(10.0, 40.0), (70.0, 40.0), (40.0, 40.0), (40.0, 70.0)],
        );
        m.draw(&mut s);
        assert_eq!(s.at(40, 40), s.at(20, 40));
        assert!(s.at(40, 40) != 0xffff_ffff && s.at(40, 40) & 0xff > 0x60);
    }

    #[test]
    fn hidden_text_leaves_one_colour_a_square() {
        let mut s = white(64, 64);
        for i in (0..s.px.len()).step_by(5) {
            s.px[i] = 0xff12_3456;
        }
        mark(Tool::Hide, 16.0, &[(48.0, 48.0), (0.0, 0.0)]).draw(&mut s);
        for (x, y) in [(0, 0), (16, 0), (32, 32)] {
            let c = s.at(x, y);
            assert!((0..16).all(|i| s.at(x + i, y + 15 - i) == c));
        }
        assert_eq!(
            s.at(60, 60),
            if (60 * 64 + 60) % 5 == 0 {
                0xff12_3456
            } else {
                0xffff_ffff
            }
        );
    }

    #[test]
    fn turning_and_cropping_agree_with_points() {
        let mut s = white(7, 5);
        s.px[2 * 7 + 6] = 0xff00_0001; // x 6, y 2
        for turns in 0..5 {
            let mut e = Edit::new(7, 5);
            e.turns = turns;
            let out = e.finish(&s);
            let size = turned_size((7.0, 5.0), turns);
            assert_eq!((out.w as f32, out.h as f32), size);
            let p = turned((6.5, 2.5), (7.0, 5.0), turns);
            assert_eq!(out.at(p.0 as i32, p.1 as i32), 0xff00_0001, "{turns}");
            assert_eq!(turned(p, size, (8 - turns) % 4), (6.5, 2.5));
        }
        let mut e = Edit::new(7, 5);
        e.crop = [5.0, 1.0, 7.0, 4.0];
        let out = e.finish(&s);
        assert_eq!((out.w, out.h, out.at(1, 1)), (2, 3, 0xff00_0001));
    }

    #[test]
    fn pictures_are_shown_at_any_size() {
        let mut p = white(40, 30);
        for (i, c) in p.px.iter_mut().enumerate() {
            *c = 0xff00_0000 | (i as u32 * 7919) & 0xff_ffff;
        }
        // As it is.
        let mut s = Surface::new(60, 60);
        show(&mut s, Rect::new(0, 0, 60, 60), &p, (5.0, 9.0), 1.0);
        assert_eq!(part(&s, Rect::new(5, 9, 40, 30), 0).px, p.px);
        assert_eq!(s.px.iter().filter(|c| **c != 0).count(), 1200);
        // One colour stays that colour, right up to the edge, smaller and larger, and wherever it lies.
        let mut one = Surface::new(33, 21);
        one.clear(one.bounds(), 0xff12_7fc3);
        for z in [0.31, 0.5, 0.77, 1.0, 1.6, 4.0] {
            for at in [(0.0, 0.0), (3.4, -2.7)] {
                let mut s = Surface::new(150, 100);
                show(&mut s, Rect::new(0, 0, 150, 100), &one, at, z);
                let n = s.px.iter().filter(|c| **c != 0).count();
                assert!(
                    n > 40 && s.px.iter().all(|c| matches!(*c, 0 | 0xff12_7fc3)),
                    "{z} {at:?}"
                );
            }
        }
        // Half as large, a pixel is the mean of four.
        let mut two = Surface::new(2, 2);
        two.px = vec![0xff00_0000, 0xff40_4040, 0xff40_4040, 0xff80_8080];
        let mut s = Surface::new(1, 1);
        show(&mut s, Rect::new(0, 0, 1, 1), &two, (0.0, 0.0), 0.5);
        assert_eq!(s.px[0], 0xff40_4040);
    }

    #[test]
    fn a_mark_looks_the_same_at_another_size() {
        let m = mark(Tool::Arrow, 3.0, &[(10.0, 10.0), (40.0, 30.0)]);
        let big = m.moved(|p| (p.0 * 2.0 + 5.0, p.1 * 2.0), 2.0);
        assert_eq!((big.width, big.points[1]), (6.0, (85.0, 60.0)));
    }
}
