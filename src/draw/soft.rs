// SPDX-License-Identifier: AGPL-3.0-or-later
//! The kit's soft shadow, to the last bit, for a fraction of the work: a menu's took a phone 46 ms, which is seen.

use super::surface::{Rect, Surface, over, scale};

pub trait Soft {
    /// A soft shadow around a rounded rectangle.
    fn soft_shadow(&mut self, r: Rect, radius: f32, blur: f32, dy: i32, alpha: f32);
}

impl Soft for Surface {
    fn soft_shadow(&mut self, r: Rect, radius: f32, blur: f32, dy: i32, alpha: f32) {
        let b = blur.ceil() as i32;
        let area = Rect::new(r.x - b, r.y - b + dy, r.w + 2 * b, r.h + 2 * b).clip(&self.bounds());
        if area.empty() {
            return;
        }
        let (cx, cy) = (
            r.x as f32 + r.w as f32 / 2.0,
            (r.y + dy) as f32 + r.h as f32 / 2.0,
        );
        let (hw, hh) = (r.w as f32 / 2.0 - radius, r.h as f32 / 2.0 - radius);
        // How far each column is into the round ends, and what a row looks like: the black, and how much of what
        // is there it leaves. Only near the corners do these differ from one to the next.
        let ends: Vec<f32> = (area.x..area.x + area.w)
            .map(|x| ((x as f32 + 0.5 - cx).abs() - hw).max(0.0))
            .collect();
        let mut row = vec![0; ends.len()];
        let mut last = None;
        for y in area.y..area.y + area.h {
            let qy = ((y as f32 + 0.5 - cy).abs() - hh).max(0.0);
            if last != Some(qy) {
                last = Some(qy);
                let mut before = (f32::NAN, 0);
                for (c, &qx) in row.iter_mut().zip(&ends) {
                    if qx != before.0 {
                        let far = (qx * qx + qy * qy).sqrt() - radius;
                        let t = (0.5 - far / (2.0 * blur)).clamp(0.0, 1.0);
                        let cover = t * t * (3.0 - 2.0 * t) * alpha;
                        before = (qx, scale(0xff00_0000, (cover * 256.0) as u32));
                    }
                    *c = before.1;
                }
            }
            let i = (y * self.w + area.x) as usize;
            for (d, &c) in self.px[i..i + row.len()].iter_mut().zip(&row) {
                *d = over(c, *d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_the_shadow_of_the_kit() {
        for (r, radius, blur, dy, alpha) in [
            (Rect::new(32, 32, 200, 120), 44.0, 28.8, 6, 0.36),
            (Rect::new(20, 9, 101, 77), 12.5, 9.0, 2, 0.5),
            (Rect::new(-30, 100, 90, 90), 45.0, 18.0, 0, 1.0),
            (Rect::new(60, 60, 40, 10), 9.0, 6.0, 3, 0.4),
            (Rect::new(500, 60, 40, 10), 5.0, 6.0, 3, 0.4),
        ] {
            let mut a = Surface::new(261, 187);
            for (i, p) in a.px.iter_mut().enumerate() {
                *p = [0, 0xff40_80c0, 0x8020_4010][i / 7 % 3];
            }
            let mut b = a.clone();
            a.shadow(r, radius, blur, dy, alpha);
            b.soft_shadow(r, radius, blur, dy, alpha);
            assert!(a == b, "{r:?}");
        }
    }
}
