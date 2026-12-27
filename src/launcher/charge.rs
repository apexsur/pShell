// SPDX-License-Identifier: AGPL-3.0-or-later
//! The charger is in: for a moment it says how full the battery is, and the ring fills up to there.

use super::shade::solid;
use super::*;

/// How long it is there, and how long the ring takes.
const STAYS: f64 = 3.2;
const FILLS: f64 = 1.1;

#[derive(Default)]
pub(super) struct Charge {
    pub(super) until: f64,
    from: f64,
    /// What the ring shows at the moment, in percent.
    drawn: u8,
}

impl Launcher {
    pub(super) fn charge_begins(&mut self, level: u8) {
        // A call or an alarm on the small layer is more important.
        let busy = self.pop.until > self.clock || self.shade.open.x > 0.0 || self.lock.dark;
        if busy || !self.cfg.on("chargeShow") {
            return;
        }
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let (w, h) = ((self.w - px(40.0)).min(px(264.0)), px(76.0));
        let t = self.theme.clone();
        let mut s = Surface::new(w, h);
        let all = s.bounds();
        let face = if t.dark { t.container_high } else { t.plate };
        steel::plate(&mut s, all, [h as f32 / 2.0; 4], face, &t, k);
        let number = level.to_string();
        let high = 38.0 * k;
        let one = 9.0 * k;
        let wide = steel::digits_width(&number, one);
        let x = w as f32 - 40.0 * k - wide;
        let (c, drop) = metal_ink(&t, false);
        steel::digits(
            &mut s,
            &number,
            (x, (h as f32 - high) / 2.0),
            one,
            high,
            c,
            drop,
        );
        let l = self.text.line("%", 13.0 * k, Weight::Medium, 20.0 * k);
        self.text.draw(
            &mut s,
            &l,
            x + wide + 5.0 * k,
            h as f32 / 2.0 + 18.0 * k,
            solid(t.text_dim),
        );
        let word = if level >= 100 { "Full" } else { "Charging" };
        let l = self.text.line(word, 16.0 * k, Weight::Strong, x - 86.0 * k);
        self.text.draw(
            &mut s,
            &l,
            78.0 * k,
            h as f32 / 2.0 + 5.5 * k,
            solid(t.text),
        );
        self.pop_set(s, h as f32 / 2.0);
        self.shade.level_until = 0.0;
        self.charge = Charge {
            until: self.clock + STAYS,
            from: self.clock,
            drawn: 255,
        };
        self.charge_ring(if crate::draw::motion::scale() == 0.0 {
            level
        } else {
            0
        });
        self.peeks(moves::Peek::Charge);
    }

    fn charge_ring(&mut self, n: u8) {
        if self.charge.drawn == n {
            return;
        }
        self.charge.drawn = n;
        let (k, face) = (
            self.k,
            if self.theme.dark {
                self.theme.container_high
            } else {
                self.theme.plate
            },
        );
        let ink = self.theme.text;
        let ring = signs::battery(&mut self.text, "ring", n, true, k * 3.3, ink);
        let h = self.layers[Id::Level as usize].s.h;
        let r = Rect::new((h - ring.w) / 2, (h - ring.h) / 2, ring.w, ring.h);
        let s = &mut self.layers[Id::Level as usize].s;
        s.clear(r, solid(face));
        s.draw(&ring, ring.bounds(), r.x, r.y, 1.0);
        self.drew(Id::Level, r);
    }

    /// True as long as it is there.
    pub(super) fn charge_tick(&mut self) -> bool {
        if self.charge.until <= self.clock {
            return false;
        }
        if let Some((level, _)) = self.battery {
            let t = ((self.clock - self.charge.from) / FILLS).clamp(0.0, 1.0) as f32;
            // Quick at first, and slow into its place.
            let part = 1.0 - (1.0 - t).powi(3);
            self.charge_ring((level as f32 * part).round() as u8);
        }
        true
    }
}
