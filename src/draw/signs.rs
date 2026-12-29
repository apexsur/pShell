// SPDX-License-Identifier: AGPL-3.0-or-later
//! The small signs of the status bar: Wi-Fi, mobile signal and battery, each in several styles. They are shapes
//! and not pictures, so they are sharp at every size and show exactly how much there is.

use super::icons;
use super::surface::{Rect, Surface, color, over, scale};
use super::text::{Text, Weight};

/// What the settings call them, and their names there.
pub const WIFI: [(&str, &str); 5] = [
    ("arcs", "Arcs"),
    ("round", "Round"),
    ("fan", "Fan"),
    ("dots", "Dots"),
    ("blades", "Blades"),
];
pub const CELL: [(&str, &str); 4] = [
    ("steps", "Steps"),
    ("wedge", "Wedge"),
    ("dots", "Dots"),
    ("blades", "Blades"),
];
pub const BATTERY: [(&str, &str); 9] = [
    ("pill", "Number"),
    ("icon", "Two-tone"),
    ("outline", "Outline"),
    ("beside", "Beside"),
    ("ring", "Ring"),
    ("upright", "Upright"),
    ("blades", "Blades"),
    ("dots", "Dots"),
    ("percent", "Percent"),
];

/// What isn't reached is still there, only faint.
const FAINT: f32 = 0.28;

/// A shape of this size, in units of `k` pixels. `f` says how much there is at a place.
fn paint(w: f32, h: f32, k: f32, rgb: u32, f: impl Fn(f32, f32) -> f32) -> Surface {
    let (pw, ph) = ((w * k).ceil() as i32, (h * k).ceil() as i32);
    let mut s = Surface::new(pw, ph);
    const N: i32 = 4;
    let at = |i: i32, n: i32| (i as f32 + (n as f32 + 0.5) / N as f32) / k;
    for y in 0..ph {
        for x in 0..pw {
            let mut sum = 0.0;
            for yy in 0..N {
                for xx in 0..N {
                    sum += f(at(x, xx), at(y, yy));
                }
            }
            s.px[(y * pw + x) as usize] = color(rgb, (sum / (N * N) as f32).min(1.0));
        }
    }
    s
}

/// A ring of `px` pixels, lit from the top on for this part. The thickness is a part of its size.
pub fn ring(part: f32, px: i32, thick: f32, rgb: u32) -> Surface {
    use std::f32::consts::TAU;
    let (r, w) = (0.5, thick);
    let part = part.clamp(0.0, 1.0);
    // Its ends are round: a dot at each.
    let end = |turn: f32| {
        let a = turn * TAU;
        (0.5 + (r - w / 2.0) * a.sin(), 0.5 - (r - w / 2.0) * a.cos())
    };
    let (a, b) = (end(0.0), end(part));
    paint(1.0, 1.0, px as f32, rgb, |x, y| {
        let (dx, dy) = (x - 0.5, y - 0.5);
        let on = (r - w..=r).contains(&dx.hypot(dy));
        let near = |p: (f32, f32)| (x - p.0).hypot(y - p.1) <= w / 2.0;
        let turn = dx.atan2(-dy).rem_euclid(TAU) / TAU;
        let lit = part > 0.0 && (on && turn <= part || near(a) || near(b));
        if lit {
            1.0
        } else if on {
            0.16
        } else {
            0.0
        }
    })
}

/// The marks of a dial, or its two hands.
pub fn dial(px: i32, rgb: u32) -> Surface {
    use std::f32::consts::TAU;
    paint(1.0, 1.0, px as f32, rgb, |x, y| {
        let (dx, dy) = (x - 0.5, y - 0.5);
        let far = dx.hypot(dy);
        let turn = dx.atan2(-dy).rem_euclid(TAU) / TAU * 12.0;
        let n = turn.round();
        let beside = ((turn - n) / 12.0 * TAU).sin().abs() * far;
        let main = n as i32 % 3 == 0;
        let (from, wide) = if main { (0.40, 0.012) } else { (0.43, 0.007) };
        match (from..=0.475).contains(&far) && beside <= wide {
            true if main => 1.0,
            true => 0.45,
            false => 0.0,
        }
    })
}
/// `turn` from 0 to 1, and how long and thick it is, as parts of the dial's size.
pub fn pointer(px: i32, turn: f32, long: f32, thick: f32, rgb: u32) -> Surface {
    let a = turn * std::f32::consts::TAU;
    let (sx, sy) = (a.sin(), -a.cos());
    paint(1.0, 1.0, px as f32, rgb, |x, y| {
        let (dx, dy) = (x - 0.5, y - 0.5);
        let along = (dx * sx + dy * sy).clamp(-0.07, long);
        let off = (dx - along * sx).hypot(dy - along * sy);
        if off <= thick { 1.0 } else { 0.0 }
    })
}

/// Whether a point is in a rectangle with round corners.
fn in_round(x: f32, y: f32, [l, t, w, h]: [f32; 4], r: f32) -> bool {
    let r = r.min(w / 2.0).min(h / 2.0);
    let dx = (l + r - x).max(x - (l + w - r)).max(0.0);
    let dy = (t + r - y).max(y - (t + h - r)).max(0.0);
    x >= l && x <= l + w && y >= t && y <= t + h && dx * dx + dy * dy <= r * r
}
fn there(on: bool, lit: bool) -> f32 {
    match (on, lit) {
        (true, true) => 1.0,
        (true, false) => FAINT,
        _ => 0.0,
    }
}

/// `level` is from 0 to 4.
pub fn wifi(style: &str, level: u8, k: f32, rgb: u32) -> Surface {
    let n = level.min(4) as i32;
    // Everything opens upwards from one place.
    let (w, h, cx, cy) = (17.0, 12.5, 8.5, 11.4);
    let polar = |x: f32, y: f32| ((x - cx).hypot(cy - y), (x - cx).atan2(cy - y).abs());
    let half = std::f32::consts::FRAC_PI_4;
    match style {
        "round" => paint(w, h, k, rgb, |x, y| {
            let (r, a) = polar(x, y);
            (0..4)
                .map(|i| {
                    let (big, thick) = (3.5 * i as f32, if i == 0 { 1.55 } else { 0.85 });
                    let far = if i == 0 || a <= half {
                        (r - big).abs()
                    } else {
                        let end = (
                            cx + big * half.sin() * (x - cx).signum(),
                            cy - big * half.cos(),
                        );
                        (x - end.0).hypot(y - end.1)
                    };
                    there(far <= thick, i < n)
                })
                .fold(0.0, f32::max)
        }),
        "fan" => {
            let to = [0.0, 5.0, 7.4, 9.5, 11.6][n as usize];
            paint(w, h, k, rgb, |x, y| {
                let (r, a) = polar(x, y);
                there(a <= half && r <= 11.6, r <= to)
            })
        }
        "dots" => paint(w, h, k, rgb, |x, y| {
            for i in 0..4 {
                for j in 0..=i {
                    let a = if i == 0 {
                        0.0
                    } else {
                        half * (2.0 * j as f32 / i as f32 - 1.0)
                    };
                    let r = 3.45 * i as f32;
                    let (px, py) = (cx + r * a.sin(), cy - 0.35 - r * a.cos());
                    if (x - px).hypot(y - py) <= 1.3 {
                        return there(true, i < n);
                    }
                }
            }
            0.0
        }),
        "blades" => paint(w, h, k, rgb, |x, y| {
            for i in 0..4 {
                let wide = [1.4, 3.7, 6.0, 8.1][i as usize];
                let top = 9.2 - 3.05 * i as f32;
                let d = (x - cx).abs();
                let line = top + d * 0.52;
                if d <= wide && (line..=line + 2.05).contains(&y) {
                    return there(true, i < n);
                }
            }
            0.0
        }),
        _ => {
            // Three parts, as on an iPhone.
            let lit = [0, 1, 2, 3, 3][n as usize];
            paint(w, h, k, rgb, |x, y| {
                let (r, a) = polar(x, y);
                let i = match r {
                    r if r <= 3.5 => 0,
                    r if (4.9..=7.5).contains(&r) => 1,
                    r if (8.9..=11.4).contains(&r) => 2,
                    _ => return 0.0,
                };
                there(a <= half, i < lit)
            })
        }
    }
}

/// `level` is from 0 to 4.
pub fn cell(style: &str, level: u8, k: f32, rgb: u32) -> Surface {
    let n = level.min(4) as i32;
    match style {
        "wedge" => paint(13.0, 12.5, k, rgb, |x, y| {
            let on = y <= 12.0 && x <= 12.4 && x + y >= 12.4;
            there(on, x <= [0.0, 6.2, 8.4, 10.4, 13.0][n as usize])
        }),
        "dots" => paint(17.4, 12.5, k, rgb, |x, y| {
            let i = (x / 4.4).floor().min(3.0);
            there((x - i * 4.4 - 2.0).hypot(y - 6.2) <= 1.75, (i as i32) < n)
        }),
        "blades" => paint(17.0, 12.5, k, rgb, |x, y| {
            for i in 0..4 {
                let high = 4.0 + 2.8 * i as f32;
                let left = 4.0 * i as f32 + (12.2 - y) * 0.2;
                if (12.2 - high..=12.2).contains(&y) && (left..=left + 2.5).contains(&x) {
                    return there(true, i < n);
                }
            }
            0.0
        }),
        _ => paint(16.4, 12.5, k, rgb, |x, y| {
            let i = (x / 4.4).floor().min(3.0);
            let high = 4.0 + 2.7 * i;
            there(
                in_round(x, y, [i * 4.4, 12.2 - high, 3.1, high], 0.9),
                (i as i32) < n,
            )
        }),
    }
}

fn light(c: u32) -> bool {
    ((c >> 16) & 255) * 213 + ((c >> 8) & 255) * 715 + (c & 255) * 72 > 127500
}
/// Green while it charges, yellow and red when there is little left, otherwise as everything beside it.
fn fill(n: u8, charging: bool, ink: u32) -> u32 {
    match (charging, n, light(ink)) {
        (true, _, true) => 0x4ade80,
        (true, _, false) => 0x1f9d4d,
        (_, 0..=15, true) => 0xff6b5e,
        (_, 0..=15, false) => 0xd93025,
        (_, 16..=30, true) => 0xfacc15,
        (_, 16..=30, false) => 0xe6a700,
        _ => ink,
    }
}
/// One beside the other, in the middle of the line.
fn beside(a: &Surface, b: &Surface, gap: i32) -> Surface {
    let h = a.h.max(b.h);
    let mut s = Surface::new(a.w + gap + b.w, h);
    s.draw(a, a.bounds(), 0, (h - a.h) / 2, 1.0);
    s.draw(b, b.bounds(), a.w + gap, (h - b.h) / 2, 1.0);
    s
}
/// A flash in the middle, with a little room cut around it so that it shows on any level.
fn flash(s: &mut Surface, px: i32, k: f32, rgb: u32) {
    let g = icons::glyph("bolt", px, 0xffffff);
    let (x0, y0) = ((s.w - g.w) / 2, (s.h - g.h) / 2);
    let room = (1.2 * k).round().max(1.0) as i32;
    let cover = |x: i32, y: i32| {
        if (0..g.w).contains(&x) && (0..g.h).contains(&y) {
            g.at(x, y) >> 24
        } else {
            0
        }
    };
    for y in 0..s.h {
        for x in 0..s.w {
            let (gx, gy) = (x - x0, y - y0);
            let near = (-room..=room)
                .flat_map(|dy| (-room..=room).map(move |dx| (dx, dy)))
                .filter(|(dx, dy)| dx * dx + dy * dy <= room * room)
                .map(|(dx, dy)| cover(gx + dx, gy + dy))
                .max()
                .unwrap_or(0);
            if near > 0 {
                let i = (y * s.w + x) as usize;
                let under = scale(s.px[i], 256 - near);
                s.px[i] = over(scale(0xff00_0000 | rgb, cover(gx, gy)), under);
            }
        }
    }
}

/// How full the battery is, `n` percent.
pub fn battery(text: &mut Text, style: &str, n: u8, charging: bool, k: f32, ink: u32) -> Surface {
    let s = drawn(text, style, n, charging, k, ink);
    // Without the empty room beside it, so that the signs in the status bar are evenly apart.
    let seen = |x: &i32| (0..s.h).any(|y| s.at(*x, y) >> 24 > 20);
    match (0..s.w).find(seen).zip((0..s.w).rev().find(seen)) {
        Some((a, b)) if b - a + 1 < s.w => {
            let part = Rect::new(a, 0, b - a + 1, s.h);
            let mut o = Surface::new(part.w, s.h);
            o.draw(&s, part, 0, 0, 1.0);
            o
        }
        _ => s,
    }
}
fn drawn(text: &mut Text, style: &str, n: u8, charging: bool, k: f32, ink: u32) -> Surface {
    let n = n.min(100);
    let ink = ink & 0xff_ffff;
    let rgb = fill(n, charging, ink);
    let part = n as f32 / 100.0;
    match style {
        "outline" | "beside" => {
            let mut s = paint(27.0, 12.5, k, rgb, |x, y| {
                let shell = in_round(x, y, [0.0, 0.0, 24.0, 12.5], 4.0);
                let hole = in_round(x, y, [1.1, 1.1, 21.8, 10.3], 3.0);
                let full = in_round(x, y, [2.2, 2.2, (19.6 * part).max(1.6), 8.1], 2.0);
                let nub = in_round(x, y, [24.9, 4.1, 1.7, 4.3], 0.85);
                match () {
                    _ if full => 1.0,
                    _ if shell && !hole || nub => 0.45,
                    _ => 0.0,
                }
            });
            if charging {
                flash(&mut s, (12.0 * k).round() as i32, k, ink);
            }
            if style == "beside" {
                return beside(&number(text, n, 13.0, k, ink), &s, (4.0 * k) as i32);
            }
            s
        }
        "ring" => {
            let mut s = paint(15.0, 15.0, k, rgb, |x, y| {
                let (dx, dy) = (x - 7.5, y - 7.5);
                let turn = dx.atan2(-dy).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU;
                there((4.7..=7.3).contains(&dx.hypot(dy)), turn <= part)
            });
            if charging {
                let g = icons::glyph("bolt", (9.0 * k).round() as i32, rgb);
                s.draw(&g, g.bounds(), (s.w - g.w) / 2, (s.h - g.h) / 2, 1.0);
            }
            s
        }
        "upright" => {
            let mut s = paint(9.6, 15.0, k, rgb, |x, y| {
                let on = in_round(x, y, [0.0, 1.7, 9.6, 13.3], 2.0)
                    || in_round(x, y, [2.8, 0.0, 4.0, 3.0], 0.9);
                there(on, y >= 15.0 * (1.0 - part))
            });
            if charging {
                flash(&mut s, (11.0 * k).round() as i32, k, ink);
            }
            s
        }
        "blades" | "dots" => {
            let lit = (part * 5.0).ceil();
            let s = if style == "dots" {
                paint(21.0, 12.5, k, rgb, |x, y| {
                    let i = (x / 4.3).floor().min(4.0);
                    there((x - i * 4.3 - 1.9).hypot(y - 6.2) <= 1.7, i < lit)
                })
            } else {
                paint(24.6, 12.5, k, rgb, |x, y| {
                    let u = x - (12.0 - y) * 0.26;
                    let i = (u / 4.4).floor();
                    let on = (0.0..5.0).contains(&i) && u - i * 4.4 <= 3.1;
                    there(on && (0.9..=11.7).contains(&y), i < lit)
                })
            };
            if charging {
                return beside(
                    &icons::glyph("bolt", (11.0 * k).round() as i32, rgb),
                    &s,
                    k as i32,
                );
            }
            s
        }
        _ => filled(text, style, n, charging, k, ink, rgb),
    }
}

fn number(text: &mut Text, n: u8, size: f32, k: f32, ink: u32) -> Surface {
    let line = text.line(&n.to_string(), size * k, Weight::Medium, 1e4);
    let mut s = Surface::new(line.width.ceil() as i32, (16.0 * k).round() as i32);
    let y = s.h as f32 / 2.0 + size * k * 0.36;
    text.draw(&mut s, &line, 0.0, y, 0xff00_0000 | ink);
    s
}

/// Expressive battery with a two-tone face. The number changes ink at the fill edge.
fn filled(
    text: &mut Text,
    style: &str,
    n: u8,
    charging: bool,
    k: f32,
    ink: u32,
    fill: u32,
) -> Surface {
    let solid = |c| 0xff000000 | c;
    let dp = |x: f32| (x * k).round() as i32;
    let h = dp(16.).max(8);
    let number = style != "icon";
    let percent = style == "percent";
    let word = if percent {
        format!("{n}%")
    } else if number {
        n.to_string()
    } else {
        String::new()
    };
    let size = if percent { 13. } else { 11.5 } * k;
    let line = text.line(&word, size, Weight::Medium, dp(52.) as f32);
    let bolt = if charging {
        dp(if number && !percent { 11. } else { 14. })
    } else {
        0
    };
    let content = line.width.ceil() as i32 + bolt;
    let w = if percent {
        content
    } else {
        dp(if number && charging { 37. } else { 28. })
    };
    let mut img = Surface::new(if percent { w } else { w + dp(4.) }, h);
    let edge = ((w as f32 * n as f32 / 100.).round() as i32).max(dp(3.));
    if !percent {
        let rad = 5. * k;
        let end = if n >= 94 { rad } else { 1.5 * k };
        img.round(Rect::new(0, 0, w, h), rad, color(fill, 0.32));
        img.round_corners(Rect::new(0, 0, edge, h), [rad, end, end, rad], solid(fill));
        img.round(
            Rect::new(w + dp(1.), (h - dp(6.)) / 2, dp(2.), dp(6.)),
            k,
            if n >= 99 {
                solid(fill)
            } else {
                color(fill, 0.45)
            },
        );
    }
    for (x, width, c) in if percent {
        [(0, w, ink), (0, 0, ink)]
    } else {
        [
            (0, edge, if light(fill) { 0x101510 } else { 0xffffff }),
            (edge, w - edge, ink),
        ]
    } {
        if width <= 0 {
            continue;
        }
        let mut face = Surface::new(w, h);
        let left = (w - content) / 2;
        text.draw(
            &mut face,
            &line,
            left as f32,
            h as f32 / 2. + size * 0.36,
            solid(c),
        );
        if charging {
            let g = icons::glyph("bolt", bolt, c);
            face.draw(&g, g.bounds(), left + content - bolt, (h - bolt) / 2, 1.);
        }
        img.draw(&face, Rect::new(x, 0, width, h), x, 0, 1.);
    }
    img
}

/// Letters beside the signal: how fast the network can be.
pub fn word(text: &mut Text, what: &str, k: f32, ink: u32) -> Surface {
    let size = 10.5 * k;
    let line = text.line(what, size, Weight::Strong, 1e4);
    let mut s = Surface::new(line.width.ceil() as i32, (12.5 * k).round() as i32);
    let y = s.h as f32 - 1.6 * k;
    text.draw(&mut s, &line, 0.0, y, 0xff00_0000 | ink & 0xff_ffff);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much ink there is.
    fn sum(s: &Surface) -> u64 {
        s.px.iter().map(|p| (p >> 24) as u64).sum()
    }

    #[test]
    fn more_is_always_more() {
        for k in [1.0, 2.0, 3.3] {
            for (style, _) in WIFI {
                let all: Vec<_> = (0..=4).map(|n| sum(&wifi(style, n, k, 0xffffff))).collect();
                // Three parts can't show four levels.
                let steps = if style == "arcs" { 3 } else { 4 };
                assert!(
                    all[0] > 0 && (1..=steps).all(|i| all[i] > all[i - 1]),
                    "{style} {all:?}"
                );
            }
            for (style, _) in CELL {
                let all: Vec<_> = (0..=4).map(|n| sum(&cell(style, n, k, 0xffffff))).collect();
                assert!(
                    all[0] > 0 && all.windows(2).all(|w| w[1] > w[0]),
                    "{style} {all:?}"
                );
            }
            let mut t = Text::new().unwrap();
            for (style, _) in BATTERY
                .iter()
                .filter(|b| b.0 != "percent" && b.0 != "beside")
            {
                let mut ink = |n| sum(&battery(&mut t, style, n, false, k, 0xffffff));
                let all = [40, 60, 80, 100].map(&mut ink);
                assert!(all.windows(2).all(|w| w[1] > w[0]), "{style} {all:?}");
            }
        }
    }

    #[test]
    fn signs_fit_into_a_line_and_fill_it() {
        let mut t = Text::new().unwrap();
        let mut all = vec![];
        for n in [0, 5, 50, 100] {
            for on in [false, true] {
                all.extend(BATTERY.map(|b| (b.0, n, on, battery(&mut t, b.0, n, on, 2.0, 0))));
            }
        }
        all.extend(WIFI.map(|w| (w.0, 4, false, wifi(w.0, 4, 2.0, 0))));
        all.extend(CELL.map(|c| (c.0, 4, false, cell(c.0, 4, 2.0, 0))));
        for (style, n, on, s) in all {
            let what = format!("{style} {n} {on}: {} x {}", s.w, s.h);
            assert!(s.h <= 32 && s.w <= 110 && s.w > 8, "{what}");
            // Something reaches the sides, so that the room between two of them is even.
            let col = |x: i32| (0..s.h).any(|y| s.at(x, y) >> 24 > 20);
            let ends = [(0..s.w).find(|x| col(*x)), (0..s.w).rev().find(|x| col(*x))];
            assert!(
                (0..8).any(col) && (s.w - 8..s.w).any(col),
                "{what} {ends:?}"
            );
        }
    }
}
