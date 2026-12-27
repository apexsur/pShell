// SPDX-License-Identifier: AGPL-3.0-or-later
//! Between the units of apps and the pixels of the screen, also when there are one and a half of these to a unit.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use super::surface::{Rect, Surface};

/// Pixels per unit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scale(f64);

impl Scale {
    /// Whole steps: apps draw exactly the screen's pixels, whatever they know.
    pub fn whole(k: f32) -> Scale {
        Scale(k.round().max(1.0) as f64)
    }
    /// As it is, in the steps of a 120th that apps can be told. Nearly whole is whole, which is sharper.
    pub fn exact(k: f32) -> Scale {
        let k = k.max(1.0) as f64;
        if (k - k.round()).abs() < 0.07 {
            Scale(k.round())
        } else {
            Scale((k * 120.0).round() / 120.0)
        }
    }
    pub fn get(self) -> f64 {
        self.0
    }
    pub fn in_120ths(self) -> u32 {
        (self.0 * 120.0).round() as u32
    }
    /// For apps that only know whole steps: they draw larger than needed.
    pub fn over(self) -> i32 {
        self.0.ceil() as i32
    }
    pub fn pixels(self, units: i32) -> i32 {
        (units as f64 * self.0).round() as i32
    }
    /// The nearest number of units. For what `pixels` returned, it is the number that went in.
    pub fn units(self, pixels: i32) -> i32 {
        (pixels as f64 / self.0).round() as i32
    }
    /// As many as fit.
    pub fn fits(self, pixels: i32) -> i32 {
        (pixels as f64 / self.0 + 1e-6).floor() as i32
    }
    /// So many that nothing stays uncovered.
    pub fn covers(self, pixels: i32) -> i32 {
        (pixels as f64 / self.0 - 1e-6).ceil() as i32
    }
}

/// A colour with its opacity already in it, over another that lets nothing through.
pub fn over(c: u32, under: u32) -> u32 {
    let a = c >> 24;
    match a {
        255 => c,
        0 => under,
        _ => {
            let k = 256 - a - (a >> 7);
            let rb = ((under & 0xff_00ff) * k >> 8) & 0xff_00ff;
            let g = ((under >> 8 & 0xff) * k >> 8) << 8;
            0xff00_0000 | ((c & 0xff_ffff).wrapping_add(rb | g) & 0xff_ffff)
        }
    }
}

/// For every pixel of a side: which ones of the picture it is made of, and how much of each, of 256.
fn spans(
    from: f64,
    len: f64,
    max: i32,
    n: i32,
    part: std::ops::Range<i32>,
) -> Vec<(usize, Vec<u32>)> {
    let s = len / n as f64;
    let (least, most) = (
        (from.floor() as i32).max(0),
        ((from + len).ceil() as i32).min(max),
    );
    part.map(|i| {
        // Larger, a pixel lies between two; smaller, it covers some.
        let (a, b) = if s <= 1.0 {
            let m = from + (i as f64 + 0.5) * s;
            (m - 0.5, m + 0.5)
        } else {
            (from + i as f64 * s, from + (i + 1) as f64 * s)
        };
        let first = (a.floor() as i32).clamp(least, (most - 1).max(least));
        let last = ((b.ceil() as i32).max(first + 1)).clamp(first + 1, most.max(first + 1));
        let size = b - a;
        let mut w: Vec<u32> = (first..last)
            .map(|j| {
                // What is beside the picture counts for its edge.
                let lo = if j == first { a } else { a.max(j as f64) };
                let hi = if j + 1 == last {
                    b
                } else {
                    b.min(j as f64 + 1.0)
                };
                ((hi - lo).max(0.0) / size * 256.0).round() as u32
            })
            .collect();
        let sum: u32 = w.iter().sum();
        let big = (0..w.len()).max_by_key(|i| w[*i]).unwrap_or(0);
        w[big] = (w[big] + 256).saturating_sub(sum);
        (first as usize, w)
    })
    .collect()
}

/// Draws `from`, a part of a picture in its own pixels, as large as `to`, and of that only what is in `area`.
/// `row` gives a row of the picture, whose size is `size`; its colours have their opacity in them.
pub fn stretch<'a>(
    on: &mut Surface,
    area: Rect,
    to: Rect,
    row: impl Fn(usize) -> Option<&'a [[u8; 4]]>,
    size: (i32, i32),
    from: [f64; 4],
    alpha: bool,
) {
    let r = area.clip(&to).clip(&on.bounds());
    if r.empty() || size.0 <= 0 || size.1 <= 0 || from[2] <= 0.0 || from[3] <= 0.0 {
        return;
    }
    let xs = spans(from[0], from[2], size.0, to.w, r.x - to.x..r.x - to.x + r.w);
    let ys = spans(from[1], from[3], size.1, to.h, r.y - to.y..r.y - to.y + r.h);
    for (i, (top, down)) in ys.iter().enumerate() {
        let rows: Vec<(&[[u8; 4]], u32)> = down
            .iter()
            .enumerate()
            .filter_map(|(j, w)| Some((row(top + j)?, *w)))
            .collect();
        if rows.len() != down.len() {
            return;
        }
        let at = ((r.y + i as i32) * on.w + r.x) as usize;
        for (o, (left, side)) in on.px[at..at + r.w as usize].iter_mut().zip(&xs) {
            let mut sum = [0u32; 4];
            for (row, wy) in &rows {
                for (c, wx) in row.iter().skip(*left).zip(side) {
                    let w = wx * wy;
                    for (s, v) in sum.iter_mut().zip(c) {
                        *s += *v as u32 * w;
                    }
                }
            }
            let c = u32::from_le_bytes(sum.map(|s| ((s + 0x8000) >> 16) as u8));
            *o = over(if alpha { c } else { c | 0xff00_0000 }, *o);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_come_back_as_they_went() {
        for k in [1.0, 1.07, 1.1, 1.25, 1.4, 1.5, 1.75, 2.0, 2.6, 3.0] {
            let k = Scale::exact(k);
            for n in 0..3000 {
                assert_eq!(k.units(k.pixels(n)), n, "{k:?}");
                assert!(
                    k.pixels(k.covers(n)) >= n && k.pixels(k.fits(n)) <= n,
                    "{k:?} {n}"
                );
            }
        }
        assert_eq!(Scale::exact(1.25).in_120ths(), 150);
        assert_eq!(
            (Scale::exact(1.96), Scale::exact(0.8)),
            (Scale(2.0), Scale(1.0))
        );
        assert_eq!((Scale::exact(1.4).over(), Scale::exact(2.0).over()), (2, 2));
        assert_eq!(Scale::whole(1.4), Scale(1.0));
    }

    /// A picture of these numbers, drawn into the middle of a grey screen.
    fn drawn(px: &[u32], w: i32, to: Rect, from: [f64; 4], area: Rect, alpha: bool) -> Surface {
        let bytes: Vec<[u8; 4]> = px.iter().map(|c| c.to_le_bytes()).collect();
        let mut s = Surface::new(8, 8);
        s.fill(s.bounds(), 0xff80_8080);
        let row = |y: usize| bytes.get(y * w as usize..(y + 1) * w as usize);
        stretch(&mut s, area, to, row, (w, px.len() as i32 / w), from, alpha);
        s
    }

    #[test]
    fn half_as_large_is_the_middle_of_four() {
        let (a, b) = (0xff00_0000, 0xffff_ffff);
        let all = Rect::new(0, 0, 8, 8);
        let to = Rect::new(2, 2, 2, 2);
        let px = [a, b, a, a, b, a, a, a, b, b, b, b, b, b, b, b];
        let s = drawn(&px, 4, to, [0.0, 0.0, 4.0, 4.0], all, true);
        assert_eq!(s.at(2, 2), 0xff80_8080);
        assert_eq!((s.at(3, 2), s.at(2, 3), s.at(3, 3)), (a, b, b));
        assert_eq!((s.at(1, 2), s.at(4, 2)), (0xff80_8080, 0xff80_8080));
    }

    #[test]
    fn any_part_looks_as_it_does_in_the_whole() {
        let px: Vec<u32> = (0..49u32).map(|i| 0xff00_0000 | i * 0x05_0301).collect();
        let (to, from) = (Rect::new(1, 1, 5, 5), [0.0, 0.0, 7.0, 7.0]);
        let whole = drawn(&px, 7, to, from, Rect::new(0, 0, 8, 8), false);
        for y in 0..8 {
            for x in 0..8 {
                let one = drawn(&px, 7, to, from, Rect::new(x, y, 1, 1), false);
                assert_eq!(one.at(x, y), whole.at(x, y));
            }
        }
    }

    #[test]
    fn one_colour_stays_that_colour_at_any_size() {
        for (w, h) in [(1, 1), (3, 5), (7, 7), (8, 6)] {
            let (all, to) = (Rect::new(0, 0, 8, 8), Rect::new(0, 0, w, h));
            for from in [[0.0, 0.0, 5.0, 5.0], [1.5, 0.25, 3.0, 4.0]] {
                let s = drawn(&[0xff12_3456; 25], 5, to, from, all, true);
                assert!((0..h).all(|y| (0..w).all(|x| s.at(x, y) == 0xff12_3456)));
            }
        }
        // Half see-through lets half through.
        let all = Rect::new(0, 0, 8, 8);
        let s = drawn(&[0x8000_0000; 4], 2, all, [0.0, 0.0, 2.0, 2.0], all, true);
        assert!((0x3e..=0x41).contains(&(s.at(4, 4) & 0xff)));
    }
}
