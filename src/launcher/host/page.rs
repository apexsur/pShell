// SPDX-License-Identifier: AGPL-3.0-or-later
//! Draws what one of the shell's own apps shows: the title bar, the side, the foot, the body, a dialog and the
//! round button each have a function here. [`Launcher::draw_host`] puts them together.

use super::*;
use crate::draw::steel;
use crate::draw::theme::Theme;
use pshell_kit::page::foot_line;
use pshell_kit::pen::{gap, head};

/// Where the parts of a page are, and its colours.
#[derive(Clone, Copy)]
struct Plan {
    area: Rect,
    wide: bool,
    /// Pixels per dp, and the same for text.
    k: f32,
    f: f32,
    pad: i32,
    top: i32,
    foot: i32,
    side: i32,
    viewport: Rect,
    /// A picture is shown on black.
    dark: bool,
    back: u32,
    ink: u32,
}
impl Plan {
    fn new(v: &View, area: Rect, wide: bool, k: f32, f: f32, t: &Theme) -> Plan {
        let px = |v: f32| (v * k).round() as i32;
        let pad = px(if wide { 24.0 } else { 16.0 });
        let title = px(head(v, area.h as f32 / k));
        let top = area.y + title;
        let foot = if v.foot.is_empty() && v.said.is_empty() {
            0
        } else {
            px(68.0)
        };
        let side = if v.side.is_empty() {
            0
        } else {
            area.w
                * if v.side_part == 0 {
                    54
                } else {
                    v.side_part as i32
                }
                / 100
        };
        let room = area.w - side;
        let w = if v.full {
            room - 2 * pad
        } else {
            (room - 2 * pad).min(px(680.0))
        };
        let viewport = if v.picture.is_some() {
            Rect::new(0, top, area.w, area.h - title - foot)
        } else {
            Rect::new(side + (room - w) / 2, top, w, area.h - title - foot)
        };
        let dark = v.picture.is_some();
        let (back, ink) = if dark {
            (0xff00_0000, 0xffffff)
        } else {
            (solid(t.surface), t.text)
        };

        Plan {
            area,
            wide,
            k,
            f,
            pad,
            top,
            foot,
            side,
            viewport,
            dark,
            back,
            ink,
        }
    }
    fn px(&self, v: f32) -> i32 {
        (v * self.k).round() as i32
    }
}

/// Everything but the body looks the same.
fn same(a: &View, b: &View) -> bool {
    (
        &a.title,
        a.back,
        &a.actions,
        &a.side,
        &a.foot,
        a.steps,
        &a.said,
        &a.empty,
        &a.dialog,
        a.picture.is_some(),
        a.body.is_empty(),
    ) == (
        &b.title,
        b.back,
        &b.actions,
        &b.side,
        &b.foot,
        b.steps,
        &b.said,
        &b.empty,
        &b.dialog,
        b.picture.is_some(),
        b.body.is_empty(),
    )
}

/// What lies over a page while a dialog asks something.
pub(in crate::launcher) const VEIL: u32 = 0x8c00_0000;

/// Whether these are two pages of an app, one after the other, and whether that is the way back. Two panes stay
/// where they are, and so does a page that only asks something.
fn page_changed(a: &View, b: &View) -> (bool, bool) {
    let alone = |v: &View| v.side.is_empty() && v.dialog.is_none() && v.picture.is_none();
    let step = a.steps.1 > 0 && b.steps.1 > 0 && a.steps.0 != b.steps.0;
    let other = a.back != b.back || a.back && b.back && a.title != b.title;
    (
        alone(a) && alone(b) && (step || other),
        a.back && !b.back || step && b.steps.0 < a.steps.0,
    )
}

/// Which way a switch went, when that is all that changed.
fn switched(a: &Item, b: &Item) -> Option<bool> {
    match (a, b) {
        (Item::Row(a), Item::Row(b)) if a.title == b.title => match (&a.end, &b.end) {
            (native::End::Switch(x), native::End::Switch(y)) if x != y => Some(*y),
            _ => None,
        },
        _ => None,
    }
}

/// First and last of the items that are drawn as one card.
fn ends(all: &[Item], i: usize) -> (bool, bool) {
    (
        i == 0 || !joins(&all[i - 1]),
        all.get(i + 1).is_none_or(|n| !joins(n)),
    )
}

/// The list beside the body, drawn whole on a picture of its own, of which the screen shows a part.
fn aside(pen: &mut Pen, h: &mut Host, at: Plan, high: i32) {
    let Plan {
        side, pad, back, ..
    } = at;
    let px = |v: f32| at.px(v);
    let v = &h.view;
    let w = side - pad - px(8.0);
    let gap = |it: &Item, last: bool| px(gap(it, last));
    let ends = |i: usize| ends(&v.side, i);
    let mut total = 0;
    for (i, it) in v.side.iter().enumerate() {
        total += pen.height(it, w) + gap(it, ends(i).1);
    }
    let mut pic = Surface::new(side, total.max(high));
    pic.clear(pic.bounds(), back);
    let mut side_hits = vec![];
    let mut y = 0;
    for (i, it) in v.side.iter().enumerate() {
        let tall = pen.height(it, w);
        pen.draw(
            &mut pic,
            it,
            Rect::new(pad, y, w, tall),
            ends(i),
            &mut side_hits,
            false,
            true,
        );
        y += tall + gap(it, ends(i).1);
    }
    h.side_hits = side_hits;
    h.side_pic = pic;
    h.side_y = h.side_y.clamp(0.0, (h.side_pic.h - high).max(0) as f32);
}

/// What stays at the bottom: a short text, buttons, and the dots of the setup.
fn foot(pen: &mut Pen, s: &mut Surface, v: &View, at: Plan, frame: bool, hits: &mut Vec<Hit>) {
    let Plan {
        area,
        pad,
        foot,
        dark,
        ink,
        f,
        ..
    } = at;
    let px = |v: f32| at.px(v);
    let r = Rect::new(0, area.y + area.h - foot, area.w, foot);
    let steps = v.steps.1 > 0;
    if frame && !dark && !steps {
        foot_line(s, r, pen.t, at.k);
    }
    let w = if v.foot.is_empty() { 0 } else { r.w - 2 * pad };
    if frame && !v.said.is_empty() {
        let room = r.w - 2 * pad - if v.foot.is_empty() { 0 } else { r.w / 2 };
        pen.say(
            s,
            pad,
            r.y + foot / 2 + (5.0 * f) as i32,
            room,
            15.0,
            &v.said,
            ink,
            Weight::Regular,
            false,
        );
    }
    let (quiet, rest): (Vec<_>, Vec<_>) = v
        .foot
        .iter()
        .cloned()
        .partition(|b| steps && b.1 == Look::Quiet);
    if steps {
        let (on, n) = (v.steps.0 as i32, v.steps.1 as i32);
        let (d, gap) = (px(8.0), px(6.0));
        let all = n * d + (n - 1) * gap + px(16.0);
        let mut x = area.w / 2 - all / 2;
        let y = r.y + px(6.0) + px(28.0) - d / 2;
        for i in 0..n {
            let wide = if i == on { px(24.0) } else { d };
            if frame {
                let c = if i == on {
                    pen.t.primary
                } else {
                    pen.t.outline
                };
                s.round(Rect::new(x, y, wide, d), d as f32 / 2.0, solid(c));
            }
            x += wide + gap;
        }
        for (i, b) in quiet.into_iter().enumerate() {
            let bw = pen
                .text
                .line(&b.0, 15.0 * f, Weight::Medium, w as f32)
                .width as i32
                + px(44.0);
            pen.draw(
                s,
                &Item::Buttons(vec![b]),
                Rect::new(pad - px(12.0) + i as i32 * bw, r.y + px(6.0), bw, px(56.0)),
                (true, true),
                hits,
                false,
                frame,
            );
        }
    }
    pen.draw(
        s,
        &Item::Buttons(rest),
        Rect::new(pad, r.y + px(6.0), w, px(56.0)),
        (true, true),
        hits,
        false,
        frame,
    );
}

/// The body, on a layer of its own. Returns how many pixels were drawn.
fn body(
    pen: &mut Pen,
    layer: &mut Layer,
    h: &mut Host,
    old: &View,
    at: Plan,
    hits: &mut Vec<Hit>,
) -> u64 {
    let Plan { viewport, back, .. } = at;
    let px = |v: f32| at.px(v);
    let v = &h.view;
    let mut redraws = 0;
    let mut y = px(4.0);
    let mut places = Vec::with_capacity(v.body.len());
    let mut edges = Vec::with_capacity(v.body.len());
    // Items that didn't change are as tall as they were.
    let kept = h.drawn && h.viewport.w == viewport.w;
    for (i, it) in v.body.iter().enumerate() {
        let known = if kept && old.body.get(i) == Some(it) {
            h.places.get(i).map(|r| r.h)
        } else {
            None
        };
        let high = known.unwrap_or_else(|| pen.height(it, viewport.w));
        let e = ends(&v.body, i);
        places.push(Rect::new(0, y, viewport.w, high));
        edges.push(e);
        y += high + px(gap(it, e.1));
    }
    let total = if v.body.is_empty() { 0 } else { y + px(12.0) };
    let fresh = !kept || v.picture.is_some() != old.picture.is_some();
    let was_end = h.roll.x >= h.roll.max - 2.0;
    let max = std::mem::replace(&mut h.roll.max, (total - viewport.h).max(0) as f32);
    if v.bottom && (fresh || was_end) {
        h.roll.x = h.roll.max;
    }
    if fresh || max != h.roll.max {
        h.roll.x = h.roll.x.clamp(0.0, h.roll.max);
    }
    if let Some(p) = &v.picture {
        if old.picture.as_ref() != Some(p) || fresh {
            if (layer.s.w, layer.s.h) == (p.0.w, p.0.h) {
                layer.s.px.copy_from_slice(&p.0.px);
                layer.touch(layer.s.bounds());
            } else {
                layer.set((*p.0).clone());
            }
            // What a camera sees stays enlarged; another photo starts whole.
            if fresh || !h.app.only_seen() {
                (h.zoom, h.centre) = (1.0, (0.5, 0.5));
            }
        }
        hits.push(Hit {
            r: viewport,
            what: What::Wall,
            body: false,
            radius: 0.0,
        });
    } else {
        let high = total.max(viewport.h).min(MAX_SIDE);
        let l = &mut layer.s;
        let mut all = fresh;
        if (l.w, l.h) != (viewport.w, high) {
            *l = Surface::new(viewport.w, high);
            all = true;
        }
        // Only part of a very long body is there. Draw it again when that part runs out.
        let at = h.roll.x.clamp(0.0, h.roll.max) as i32;
        let mut first = h.first.clamp(0, (total - high).max(0));
        if at < first || at + viewport.h > first + high {
            first = (at + viewport.h / 2 - high / 2).clamp(0, (total - high).max(0));
        }
        all |= first != h.first;
        h.first = first;
        if all {
            l.clear(l.bounds(), back);
        }
        let mut damage = vec![];
        for (i, it) in v.body.iter().enumerate() {
            let p = places[i];
            let on = Rect::new(0, p.y - first, p.w, p.h);
            let cursor = matches!(it, Item::Field { .. });
            let paint = (all
                || h.places.get(i) != Some(&p)
                || old.body.get(i) != Some(it)
                || cursor
                || ends_of(&old.body, i) != edges[i])
                && on.y < high
                && on.y + on.h > 0;
            if paint && !all {
                l.clear(on.clip(&l.bounds()), back);
                damage.push(on);
            }
            let mut mine = vec![];
            pen.draw(l, it, on, edges[i], &mut mine, true, paint);
            hits.extend(mine.into_iter().map(|mut h| {
                h.r.y += first;
                h
            }));
        }
        if !all {
            // What was there before, between and below the new items.
            let mut y = 0;
            for p in places
                .iter()
                .map(|p| Rect::new(0, p.y - first, p.w, p.h))
                .chain([Rect::new(0, high, 1, 1)])
            {
                if p.y > y && h.places != places {
                    let r = Rect::new(0, y, viewport.w, p.y - y).clip(&l.bounds());
                    if !r.empty() {
                        l.clear(r, back);
                        damage.push(r);
                    }
                }
                y = p.y + p.h;
            }
        } else {
            damage.push(l.bounds());
        }
        for r in damage {
            redraws += (r.w * r.h.min(high)) as u64;
            layer.touch(r);
        }
    }
    h.places = places;
    h.total = total;
    h.viewport = viewport;

    redraws
}

/// Where a dialog lies: at the bottom of a phone, above the keyboard when it asks for something to be typed, and
/// in the middle of anything wider.
fn dialog_place(pen: &mut Pen, q: &native::Dialog, at: Plan, low: i32) -> Rect {
    let Plan { area, f, .. } = at;
    let px = |v: f32| at.px(v);
    let w = (area.w - 2 * px(12.0)).min(px(440.0));
    let inner = w - 2 * px(24.0);
    let rows: i32 = (0..q.body.len())
        .map(|i| pen.height(&q.body[i], inner) + px(gap(&q.body[i], ends(&q.body, i).1)))
        .sum();
    let high = px(24.0 + 20.0) + (28.0 * f) as i32 + rows;
    let y = if at.wide {
        area.y + (low.min(area.y + area.h) - area.y - high) / 2
    } else {
        low - high - px(12.0)
    };
    Rect::new((area.w - w) / 2, y.max(area.y), w, high)
}

/// Something to answer first. `r` is where on `s` it is drawn.
fn dialog(
    pen: &mut Pen,
    s: &mut Surface,
    q: &native::Dialog,
    at: Plan,
    r: Rect,
    hits: &mut Vec<Hit>,
    paint: bool,
) {
    let Plan { area, f, .. } = at;
    let px = |v: f32| at.px(v);
    let inner = r.w - 2 * px(24.0);
    let mut y = r.y + px(24.0);
    if paint {
        pen.sheet(s, r);
        pen.say(
            s,
            r.x + px(24.0),
            y + (20.0 * f) as i32,
            inner,
            21.0,
            &q.title,
            pen.t.text,
            Weight::Strong,
            false,
        );
    }
    hits.push(Hit {
        r: area,
        what: What::Leave,
        body: false,
        radius: 0.0,
    });
    hits.push(Hit {
        r,
        what: What::Wall,
        body: false,
        radius: 0.0,
    });
    y += (28.0 * f) as i32 + px(8.0);
    for (i, it) in q.body.iter().enumerate() {
        let (high, e) = (pen.height(it, inner), ends(&q.body, i));
        let on = Rect::new(r.x + px(24.0), y, inner, high);
        pen.draw(s, it, on, e, hits, false, paint);
        y += high + px(gap(it, e.1));
    }
}

/// The round button over the body.
fn fab(
    pen: &mut Pen,
    l: &mut Layer,
    (g, m): (&'static str, native::Msg),
    at: Plan,
    fresh: bool,
) -> Hit {
    let Plan { area, foot, .. } = at;
    let px = |v: f32| at.px(v);
    let d = px(60.0);
    let m2 = px(12.0);
    let r = Rect::new(
        area.w - d - px(20.0),
        area.y + area.h - d - px(16.0) - foot,
        d,
        d,
    );
    let size = d + 2 * m2;
    if fresh || l.s.w != size {
        let mut s = Surface::new(size, size);
        pen.floating(&mut s, g, Rect::new(m2, m2, d, d));
        l.set(s);
    }
    Hit {
        r,
        what: What::Tap(m),
        body: false,
        radius: -1.0,
    }
}

impl Launcher {
    /// Draws one row of the body again, with its switch part of the way.
    pub(in crate::launcher) fn host_row(&mut self, at: usize, i: usize, knob: Option<f32>) {
        let f = self.k * self.cfg.num("fontScale").clamp(0.8, 1.5);
        let h = &self.hosts.all[at];
        let (Some(it), Some(p)) = (h.view.body.get(i), h.places.get(i)) else {
            return;
        };
        let layer = &mut self.layers[Id::List as usize];
        let on = Rect::new(0, p.y - h.first, p.w, p.h);
        if h.view.picture.is_some() || layer.s.w != p.w || on.clip(&layer.s.bounds()).empty() {
            return;
        }
        let mut pen = Pen {
            logo: Some(crate::draw::icons::logo),
            text: &mut self.text,
            t: &self.theme,
            k: self.k,
            f,
            focus: None,
            cursor: 0,
            knob,
        };
        layer
            .s
            .clear(on.clip(&layer.s.bounds()), solid(self.theme.surface));
        let row = ends(&h.view.body, i);
        pen.draw(&mut layer.s, it, on, row, &mut vec![], true, true);
        layer.touch(on);
    }

    /// Asks the app in front what it shows and draws what differs.
    pub(in crate::launcher) fn draw_host(&mut self) {
        let Some(at) = self.host_at() else { return };
        if self.hosts.all[at].id == "@prefs" {
            self.draw_signs();
        }
        self.host_dark();
        let area = self.app_area();
        let size = (area.w as f32 / self.k, area.h as f32 / self.k);
        let wide = size.0 >= 700.0;
        let f = self.k * self.cfg.num("fontScale").clamp(0.8, 1.5);
        let k = self.k;
        let room = self.dialog_room();
        // Nothing moves before the page is at its place.
        let still = !self.settled() || crate::draw::motion::scale() == 0.0;
        let (low, screen) = (self.h - self.keys_height(), self.h - self.nav());
        let h = &mut self.hosts.all[at];
        let mut new = {
            let cx = Cx {
                kit: pshell_kit::app::Cx {
                    cfg: &mut self.cfg,
                    wide,
                    size,
                    k,
                    out: vec![],
                    jobs: &self.hosts.send,
                    id: h.id,
                    started: 0,
                },
                line: &mut self.line,
                alarms: &mut self.alarms,
                sys: &self.system,
                apps: &self.apps,
                signs: &self.signs,
            };
            h.app.view(&cx)
        };
        crate::tongue::view(&mut new);
        let (turned, back) = page_changed(&h.view, &new);
        let turned = turned && h.drawn;
        if turned {
            self.keep_page();
        }
        let h = &mut self.hosts.all[at];
        let old = std::mem::replace(&mut h.view, new);
        h.knobs
            .retain(|k| old.body.len() == h.view.body.len() && k.0 < old.body.len());
        if !still && h.drawn && !turned && old.body.len() == h.view.body.len() {
            for (i, (a, b)) in old.body.iter().zip(&h.view.body).enumerate() {
                if let Some(on) = switched(a, b) {
                    let from = h.knobs.iter().find(|k| k.0 == i).map(|k| k.1.x);
                    let mut s = Spring::new(from.unwrap_or(!on as u8 as f32), 24.0, 0.01);
                    s.go(on as u8 as f32, 0.0);
                    h.knobs.retain(|k| k.0 != i);
                    h.knobs.push((i, s));
                }
            }
        }
        // The cursor may have been left behind by a change of the text.
        let v = &h.view;
        let asked = h.focus.and_then(|f| {
            v.body
                .iter()
                .chain(v.dialog.iter().flat_map(|d| &d.body))
                .chain(&v.side)
                .find_map(|i| {
                    if let Item::Field { id, text, .. } = i {
                        (*id == f).then_some(text)
                    } else {
                        None
                    }
                })
        });
        if let Some(t) = asked {
            h.cursor = h.cursor.min(t.len());
            while !t.is_char_boundary(h.cursor) {
                h.cursor -= 1;
            }
        }
        let mut pen = Pen {
            logo: Some(crate::draw::icons::logo),
            text: &mut self.text,
            t: &self.theme,
            k,
            f,
            focus: h.focus,
            cursor: h.cursor,
            knob: None,
        };
        let plan = Plan::new(&h.view, area, wide, k, f, &self.theme);
        let v = &h.view;
        let frame = !h.drawn
            || plan.viewport != h.viewport
            || !same(&old, v)
            || v.dialog.is_some()
            || v.side.iter().any(|i| matches!(i, Item::Field { .. }));
        let mut hits = vec![];

        // A page that changes while it is still opening gets its new corners cut, not the old ones back.
        let card = frame && self.card.mend(&mut self.layers[Id::App as usize]);

        // --- what stays in place
        let s = &mut self.layers[Id::App as usize].s;
        if (s.w, s.h) != (self.w, self.h) {
            *s = Surface::new(self.w, self.h);
        }
        if frame {
            if plan.dark {
                self.head_fade = -1;
                s.clear(area, 0xff00_0000);
            } else {
                self.head_fade = plan.top;
                steel::page(s, area, plan.top, &self.theme);
            }
        }
        hits.extend(pen.bar(s, v, area, plan.pad, None, frame).0);
        let (side, top) = (plan.side, plan.top);
        h.side_view = Rect::new(0, top, side, area.y + area.h - plan.foot - top);
        if side == 0 {
            h.side_hits.clear();
        } else if frame {
            aside(&mut pen, h, plan, h.side_view.h);
            let y = h.side_y.round() as i32;
            s.clear(h.side_view, plan.back);
            s.draw(
                &h.side_pic,
                Rect::new(0, y, side, h.side_view.h),
                0,
                top,
                1.0,
            );
        }
        let v = &h.view;
        if plan.foot > 0 {
            foot(&mut pen, s, v, plan, frame, &mut hits);
        }
        if let Some((g, t)) = v.empty.as_ref().filter(|_| frame) {
            pen.nothing(s, g, t, plan.viewport);
        }
        if frame {
            self.redraws += (area.w * area.h) as u64;
            self.layers[Id::App as usize].touch(area);
        }

        // --- what scrolls, and what is over it
        let list = &mut self.layers[Id::List as usize];
        self.redraws += body(&mut pen, list, h, &old, plan, &mut hits);
        let asked = |v: &View| {
            let typed = |i: &Item| matches!(i, Item::Field { .. });
            if v.dialog.as_ref().is_some_and(|d| d.body.iter().any(typed)) {
                low
            } else {
                screen
            }
        };
        // What the small layer shows of a dialog, and which way that moves.
        let mut goes = None;
        if let (Some(q), None, false) = (&old.dialog, &h.view.dialog, still) {
            let r = dialog_place(&mut pen, q, plan, asked(&old));
            let mut card = Surface::new(r.w + 2 * room, r.h + 2 * room);
            let own = Rect::new(room, room, r.w, r.h);
            dialog(&mut pen, &mut card, q, plan, own, &mut vec![], true);
            self.layers[Id::Over as usize].set(card);
            goes = Some((r, true));
        }
        if let Some(q) = &h.view.dialog {
            hits.clear();
            // What it is about stays behind it, dark.
            let (low, high) = self.layers.split_at_mut(Id::List as usize);
            let (low, app) = low.split_at_mut(Id::App as usize);
            let layer = &mut app[0];
            if h.view.empty.is_none() && h.view.picture.is_none() {
                let (v, y) = (h.viewport, h.roll.x.round() as i32 - h.first);
                layer
                    .s
                    .draw(&high[0].s, Rect::new(0, y, v.w, v.h), v.x, v.y, 1.0);
            }
            layer.s.fill(area, VEIL);
            let r = dialog_place(&mut pen, q, plan, asked(&h.view));
            let rises = self.moves.dialog_rises() || old.dialog.is_none() && !still;
            if rises {
                let mut card = Surface::new(r.w + 2 * room, r.h + 2 * room);
                let own = Rect::new(room, room, r.w, r.h);
                dialog(&mut pen, &mut layer.s, q, plan, r, &mut hits, false);
                dialog(&mut pen, &mut card, q, plan, own, &mut vec![], true);
                low[Id::Over as usize].set(card);
                goes = Some((r, false));
            } else {
                dialog(&mut pen, &mut layer.s, q, plan, r, &mut hits, true);
            }
            layer.touch(area);
        } else if let Some(b) = h.view.fab {
            let fresh = !h.drawn || old.fab != h.view.fab;
            hits.push(fab(
                &mut pen,
                &mut self.layers[Id::Fab as usize],
                b,
                plan,
                fresh,
            ));
        }
        h.hits = hits;
        h.drawn = true;
        // A field may have asked for the keyboard before it was there to look at.
        if self.keys.to == Typing::Native {
            self.keys_for_field();
        }
        if let Some((r, away)) = goes {
            self.dialog_moves(r, away);
        }
        if frame {
            self.bare = false;
            self.draw_frame();
        }
        if turned {
            self.turn_page(back || self.moves.leaving);
        } else if self.page_turns() || !self.settled() {
            self.stamp_host();
        }
        if card {
            self.cut();
        }
    }
}
