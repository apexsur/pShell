// SPDX-License-Identifier: AGPL-3.0-or-later
//! The panel at the bottom of the home screen that dresses the icons: their style, what they wear, and the
//! colour. The icons above it change along with the finger.

use super::*;
use crate::draw::art::{self, Wear};
use crate::draw::theme;

/// The styles as they are called in the settings. Material is a switch of its own there.
const FORMS: [(&str, &str); 5] = [
    ("carved", "Carved"),
    ("glass", "Glass"),
    ("line", "Line"),
    ("classic", "Classic"),
    ("material", "Material"),
];
const WEARS: [(&str, &str); 4] = [
    ("own", "Original"),
    ("dark", "Dark"),
    ("clear", "Clear"),
    ("tint", "Tinted"),
];
const KEYS: [&str; 5] = ["themedIcons", "iconForm", "iconWear", "iconHue", "iconDeep"];

/// What a finger can take hold of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Part {
    Form(usize),
    Wear(usize),
    Hue,
    Deep,
    More,
    Done,
    Inside,
    Outside,
}

#[derive(Default)]
pub(super) struct Dress {
    /// Frosted glass with nothing on it yet.
    back: Option<Surface>,
    held: Option<Part>,
    /// The panel, and the icons behind it, are to be drawn again.
    stale: (bool, bool),
    drawn: f64,
    changed: bool,
    /// The colours on the two bars, the second for one hue. Finding them takes far longer than drawing them.
    hues: Vec<u32>,
    deeps: (i32, Vec<u32>),
}
/// How many of them.
const HUES: i32 = 48;
const DEEPS: i32 = 16;

struct Rows {
    card: Rect,
    title: Rect,
    forms: Rect,
    wears: Rect,
    hue: Rect,
    deep: Rect,
}

impl Launcher {
    /// Where everything is, in the layer.
    fn dress_rows(&self) -> Rows {
        let (m, pad) = (self.px(16.0), self.px(16.0));
        let w = (self.w - 2 * self.px(8.0)).min(self.px(440.0));
        let (x, wide) = (m + pad, w - 2 * pad);
        let title = Rect::new(x, m + self.px(8.0), wide, self.px(36.0));
        let forms = Rect::new(x, title.y + title.h + self.px(6.0), wide, self.px(72.0));
        let wears = Rect::new(x, forms.y + forms.h + self.px(10.0), wide, self.px(36.0));
        let hue = Rect::new(x, wears.y + wears.h + self.px(14.0), wide, self.px(28.0));
        let deep = Rect::new(x, hue.y + hue.h + self.px(12.0), wide, self.px(28.0));
        let h = deep.y + deep.h + self.px(16.0) - m;
        Rows {
            card: Rect::new(m, m, w, h),
            title,
            forms,
            wears,
            hue,
            deep,
        }
    }

    pub fn open_dress(&mut self) {
        let r = self.dress_rows();
        let (m, w, h) = (r.card.x, r.card.w + 2 * r.card.x, r.card.h + 2 * r.card.y);
        let low = self.h - self.nav().max(self.px(8.0));
        let at = Rect::new((self.w - w) / 2, low - r.card.h - m, w, h);
        let radius = round::by(28.0 * self.k);
        let mut back = Surface::new(w, h);
        back.soft_shadow(r.card, radius, m as f32 * 0.9, self.px(3.0), 0.36);
        if self.blurs() {
            let part = Rect::new(at.x + r.card.x, at.y + r.card.y, r.card.w, r.card.h);
            let mut pane = self.behind_glass(&self.wall, part, steel::Pane::Back, 0.0);
            pane.cut_corners(pane.bounds(), radius);
            back.draw(&pane, pane.bounds(), r.card.x, r.card.y, 1.0);
            steel::frost(&mut back, r.card, [radius; 4], &self.theme, self.k);
        } else {
            let t = &self.theme;
            let face = if t.dark { t.container_high } else { t.plate };
            steel::plate(&mut back, r.card, [radius; 4], face, t, self.k);
        }
        self.dress = Dress {
            back: Some(back),
            hues: std::mem::take(&mut self.dress.hues),
            ..Default::default()
        };
        let s = self.dress_picture();
        self.over = Over::Dress;
        self.shown_over(s, at, (self.w as f32 / 2.0, low as f32));
    }

    /// The panel is about to go. Whatever shows icons elsewhere hears of it now.
    pub(super) fn dress_done(&mut self) {
        self.dress.back = None;
        self.dress.held = None;
        if std::mem::take(&mut self.dress.changed) {
            self.redress();
            self.draw_sheet();
            self.shade_changed();
            self.actions.push(Action::Save(KEYS.to_vec()));
        }
    }

    fn redress(&mut self) {
        self.faces.clear();
        self.draw_base();
        self.draw_pages();
        self.dress.stale.1 = false;
        self.dress.drawn = self.clock;
    }

    fn form(&self) -> &str {
        if self.cfg.on("themedIcons") {
            "material"
        } else {
            self.cfg.str("iconForm")
        }
    }

    fn put_form(&mut self, form: &str) {
        self.cfg
            .all
            .insert("themedIcons".into(), (form == "material").into());
        if form != "material" {
            self.cfg.all.insert("iconForm".into(), form.into());
        }
    }

    fn dress_picture(&mut self) -> Surface {
        let r = self.dress_rows();
        let mut s = self
            .dress
            .back
            .clone()
            .unwrap_or_else(|| Surface::new(1, 1));
        let k = self.k;
        let ink = 0xff00_0000 | self.theme.text;
        let line =
            |t: &mut Text, s: &mut Surface, text: &str, size: f32, w, r: Rect, side: f32, c| {
                let l = t.line(text, size * k, w, r.w as f32);
                let x = r.x as f32 + (r.w as f32 - l.width) * side;
                t.draw(s, &l, x, r.y as f32 + r.h as f32 / 2.0 + size * k * 0.35, c);
            };
        line(
            &mut self.text,
            &mut s,
            "Icons",
            19.0,
            Weight::Strong,
            r.title,
            0.5,
            ink,
        );
        let accent = 0xff00_0000 | self.theme.primary;
        line(
            &mut self.text,
            &mut s,
            "More",
            15.0,
            Weight::Medium,
            r.title,
            0.0,
            accent,
        );
        line(
            &mut self.text,
            &mut s,
            "Done",
            15.0,
            Weight::Strong,
            r.title,
            1.0,
            accent,
        );

        // One icon in each style, in the colours of now.
        let was = self.form().to_owned();
        let app = App {
            id: "messages".into(),
            glyph: "chat".into(),
            ..Default::default()
        };
        let side = self.px(44.0).min(r.forms.w / 5 - self.px(8.0));
        for (i, (form, name)) in FORMS.iter().enumerate() {
            let cell = cell(r.forms, i, FORMS.len());
            self.put_form(form);
            let f = icons::face(&app, &self.cfg, &self.theme, side);
            let on = *form == was;
            let (x, y) = (cell.x + (cell.w - side) / 2, cell.y + self.px(5.0));
            if on {
                let n = self.px(4.0);
                let ring = Rect::new(x - n, y - n, side + 2 * n, side + 2 * n);
                let rim = steel::Rim {
                    width: 2.0 * k,
                    light: self.theme.primary,
                    lit: 1.0,
                    shade: self.theme.primary,
                    dark: 1.0,
                };
                s.piece(ring, [side as f32 * 0.32 + n as f32; 4], |_, _| 0, rim);
            }
            s.draw(&f, f.bounds(), x, y, 1.0);
            let below = Rect::new(cell.x, y + side + self.px(5.0), cell.w, self.px(16.0));
            let (w, c) = if on {
                (Weight::Strong, ink)
            } else {
                (Weight::Medium, color(self.theme.text, 0.72))
            };
            line(&mut self.text, &mut s, name, 11.5, w, below, 0.5, c);
        }
        self.put_form(&was);

        // Material icons have the colours of the theme and nothing to choose.
        let plain = was == "material";
        let now = self.cfg.str("iconWear").to_owned();
        steel::groove(&mut s, r.wears, r.wears.h as f32 / 2.0, &self.theme, k);
        for (i, (wear, name)) in WEARS.iter().enumerate() {
            let cell = cell(r.wears, i, WEARS.len());
            let on = *wear == now && !plain;
            if on {
                let n = self.px(3.0);
                let pill = Rect::new(cell.x + n, cell.y + n, cell.w - 2 * n, cell.h - 2 * n);
                steel::lit(&mut s, pill, [pill.h as f32 / 2.0; 4], &self.theme, k);
            }
            let c = if on {
                0xff00_0000 | self.theme.on_primary
            } else {
                color(self.theme.text, if plain { 0.35 } else { 0.85 })
            };
            line(
                &mut self.text,
                &mut s,
                name,
                13.0,
                Weight::Medium,
                cell,
                0.5,
                c,
            );
        }

        let (hue, deep) = (
            self.cfg.int("iconHue", 0, art::HUES as i64),
            self.cfg.int("iconDeep", 0, 100),
        );
        let part = if now == "tint" && !plain { 1.0 } else { 0.38 };
        if self.dress.hues.is_empty() {
            let one = |i: i32| {
                let hue = art::hue_at(art::HUES * i / HUES);
                let chroma = if hue.is_some() { 52.0 } else { 4.0 };
                theme::colour(hue.unwrap_or(245.0) as f64, chroma, 62.0)
            };
            self.dress.hues = (0..=HUES).map(one).collect();
        }
        if self.dress.deeps.0 != hue || self.dress.deeps.1.is_empty() {
            let one = |i: i32| art::tile_of(art::hue_at(hue), i as f32 / DEEPS as f32);
            self.dress.deeps = (hue, (0..=DEEPS).map(one).collect());
        }
        let (at, of) = (hue as f32 / art::HUES as f32, &self.dress.hues);
        self.track(&mut s, r.hue, part, at, of);
        self.track(
            &mut s,
            r.deep,
            part,
            deep as f32 / 100.0,
            &self.dress.deeps.1,
        );
        s
    }

    /// A bar showing what can be chosen on it, with a ring where it stands.
    fn track(&self, s: &mut Surface, r: Rect, part: f32, at: f32, of: &[u32]) {
        let half = r.h as f32 / 2.0;
        let mut bar = Surface::new(r.w, r.h);
        let steps = of.len() - 1;
        let of = |v: f32| {
            let v = v.clamp(0.0, 1.0) * steps as f32;
            let i = (v as usize).min(steps - 1);
            0xff00_0000 | mix(of[i], of[i + 1], v - i as f32)
        };
        for x in 0..r.w {
            let c = of((x as f32 - half) / (r.w as f32 - 2.0 * half));
            bar.fill(Rect::new(x, 0, 1, r.h), c);
        }
        bar.cut_corners(bar.bounds(), half);
        let mid = half + at.clamp(0.0, 1.0) * (r.w as f32 - 2.0 * half);
        let knob = Rect::new((mid - half) as i32, 0, r.h, r.h);
        let n = self.px(3.0);
        bar.round(knob, half, 0xffff_ffff);
        let inner = Rect::new(knob.x + n, n, r.h - 2 * n, r.h - 2 * n);
        bar.round(inner, half - n as f32, of(at));
        s.draw(&bar, bar.bounds(), r.x, r.y, part);
    }

    fn dress_at(&self, x: f32, y: f32) -> Part {
        let r = self.dress_rows();
        let (x, y) = (x - self.over_at.x as f32, y - self.over_at.y as f32);
        let wide = |r: Rect, n: i32| Rect::new(r.x - n, r.y - n, r.w + 2 * n, r.h + 2 * n);
        let near = |r: Rect, count: usize| {
            (((x - r.x as f32) / r.w as f32 * count as f32).max(0.0) as usize).min(count - 1)
        };
        let n = self.px(5.0);
        if !r.card.has(x, y) {
            Part::Outside
        } else if wide(r.title, n).has(x, y) {
            match near(r.title, 4) {
                0 => Part::More,
                3 => Part::Done,
                _ => Part::Inside,
            }
        } else if wide(r.forms, n).has(x, y) {
            Part::Form(near(r.forms, FORMS.len()))
        } else if wide(r.wears, n).has(x, y) {
            Part::Wear(near(r.wears, WEARS.len()))
        } else if wide(r.hue, n).has(x, y) {
            Part::Hue
        } else if wide(r.deep, n).has(x, y) {
            Part::Deep
        } else {
            Part::Inside
        }
    }

    fn dress_put(&mut self, key: &str, v: serde_json::Value) {
        if self.cfg.all.get(key) != Some(&v) {
            self.cfg.all.insert(key.into(), v);
            self.dress.stale = (true, true);
            self.dress.changed = true;
        }
    }

    pub(super) fn dress_touch(&mut self, what: Touch, x: f32, y: f32) {
        let part = match what {
            Touch::Down => {
                (self.down, self.grip) = ((x, y), Grip::Dead);
                let part = self.dress_at(x, y);
                self.dress.held = Some(part);
                part
            }
            _ => match self.dress.held {
                Some(p) => p,
                None => return,
            },
        };
        // A slider follows from the first touch on, wherever the finger goes.
        if matches!(part, Part::Hue | Part::Deep) && what != Touch::Cancel {
            if self.cfg.on("themedIcons") {
                return;
            }
            let r = self.dress_rows().hue;
            let half = r.h as f32 / 2.0;
            let at = x - (self.over_at.x + r.x) as f32 - half;
            let v = (at / (r.w as f32 - 2.0 * half)).clamp(0.0, 1.0);
            // Whoever picks a colour wants to see it.
            self.dress_put("iconWear", "tint".into());
            if part == Part::Hue {
                self.dress_put("iconHue", ((v * art::HUES as f32) as i32).into());
            } else {
                self.dress_put("iconDeep", ((v * 100.0).round() as i32).into());
            }
        }
        if !matches!(what, Touch::Up | Touch::Cancel) {
            return;
        }
        self.dress.held = None;
        self.grip = Grip::None;
        let far = (x - self.down.0).hypot(y - self.down.1) > 24.0 * self.k;
        if part == Part::Inside && y - self.down.1 > 48.0 * self.k {
            return self.close_over();
        }
        if what == Touch::Cancel || far {
            return;
        }
        match part {
            Part::Form(i) if self.form() != FORMS[i].0 => {
                self.put_form(FORMS[i].0);
                self.dress.stale = (true, true);
                self.dress.changed = true;
            }
            Part::Wear(i) if !self.cfg.on("themedIcons") => {
                self.dress_put("iconWear", WEARS[i].0.into())
            }
            Part::More => {
                self.close_over();
                self.settings_shortcut("Icons");
            }
            Part::Done | Part::Outside => self.close_over(),
            _ => {}
        }
    }

    /// The panel follows at once. The home screen has far more to draw: under a finger it does so eight times
    /// a second, and then once more.
    pub(super) fn dress_tick(&mut self) -> bool {
        if self.over != Over::Dress {
            return false;
        }
        if std::mem::take(&mut self.dress.stale.0) {
            let s = self.dress_picture();
            self.redraws += (s.w * s.h) as u64;
            self.layers[Id::Over as usize].set(s);
        }
        if self.dress.stale.1
            && (self.dress.held.is_none() || self.clock - self.dress.drawn > 0.125)
        {
            self.redress();
        }
        self.dress.stale.1
    }

    /// Clear icons on the home screen are glass on the wallpaper: a frosted piece of it, in the icon's shape.
    /// `at` is where the icon is on the screen when its page is in front.
    pub(super) fn icon_glass(
        &self,
        face: &Surface,
        at: (i32, i32),
        docked: bool,
    ) -> Option<Surface> {
        if Wear::of(&self.cfg) != Wear::Clear || self.cfg.on("themedIcons") || !self.blurs() {
            return None;
        }
        let from = if docked {
            &self.layers[Id::Base as usize].s
        } else {
            self.wall_under.as_ref().unwrap_or(&self.wall)
        };
        let look = pshell_kit::draw::frost::Look {
            spread: 7.0 * self.k,
            saturate: 1.5,
            tint: 0xffffff,
            cover: 0.10,
            calm: 0.0,
        };
        let mut s = from.frosted(Rect::new(at.0, at.1, face.w, face.h), &look);
        for (p, f) in s.px.iter_mut().zip(&face.px) {
            // A quarter of the way to solid is the glass itself: all of it lets the frosted piece show.
            *p = crate::draw::surface::scale(*p, ((f >> 24) * 4).min(256));
        }
        Some(s)
    }
}

fn cell(r: Rect, i: usize, n: usize) -> Rect {
    let w = r.w / n as i32;
    Rect::new(r.x + (r.w - w * n as i32) / 2 + i as i32 * w, r.y, w, r.h)
}
