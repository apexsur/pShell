// SPDX-License-Identifier: AGPL-3.0-or-later
//! Holding Wi-Fi or Bluetooth in the shade: a card with what is around, to change over without the settings.

use super::shade::{Item, solid};
use super::*;
use crate::services::blue::Gadget;
use crate::services::wifi::{Kind, Net};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    Wifi,
    Bluetooth,
}

/// What the shade wants done, all of which takes a while.
#[derive(Clone, Debug, PartialEq)]
pub enum Radio {
    /// Look around again and again, until `Rest`.
    Watch(Which),
    Rest,
    Join(Net),
    /// Connects it, or disconnects it when it is.
    Switch(Gadget),
    /// Whether a pairing code is right.
    Answer(bool),
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Nets(Vec<Net>),
    Gadgets(Vec<Gadget>),
    Code(Option<(String, bool)>),
    Done(Result<(), String>),
}

/// The card.
pub(super) struct Quick {
    pub(super) which: Which,
    /// The tile it came out of, and where the card was drawn last.
    pub(super) tile: Rect,
    pub(super) card: Rect,
    nets: Option<Vec<Net>>,
    gadgets: Option<Vec<Gadget>>,
    code: Option<(String, bool)>,
    /// The row that something is being done with.
    busy: Option<String>,
    note: String,
}

/// How dark it gets behind the card.
pub(super) const DARK: f32 = 0.45;
const HEAD: f32 = 64.0;
const ROW: f32 = 54.0;
pub(super) const FOOT: f32 = 58.0;
const MOST: usize = 6;

/// One row: its key, symbol, name, what is below that, and whether it is in use.
type Line = (String, &'static str, String, String, bool);

impl Quick {
    fn rows(&self) -> Vec<Line> {
        let mut all: Vec<Line> = match self.which {
            Which::Wifi => (self.nets.iter().flatten())
                .map(|n| {
                    let sub = match (n.active, n.known, n.kind) {
                        (true, ..) => "Connected",
                        (_, true, _) => "Saved",
                        (_, _, Kind::Open) => "Open",
                        _ => "",
                    };
                    let glyph = if n.kind == Kind::Open || n.known {
                        "wifi"
                    } else {
                        "lock"
                    };
                    (n.path.clone(), glyph, n.name(), sub.into(), n.active)
                })
                .collect(),
            Which::Bluetooth => (self.gadgets.iter().flatten())
                .map(|g| {
                    (
                        g.path.clone(),
                        g.glyph,
                        g.name.clone(),
                        g.state(),
                        g.connected,
                    )
                })
                .collect(),
        };
        if let Some(b) = &self.busy {
            for r in all.iter_mut().filter(|r| r.0 == *b) {
                r.3 = "One moment…".into();
            }
        }
        all
    }
    fn page(&self) -> &'static str {
        match self.which {
            Which::Wifi => "Network",
            Which::Bluetooth => "Bluetooth",
        }
    }
}

impl Launcher {
    fn radio_on(&self, which: Which) -> bool {
        Some(true)
            == match which {
                Which::Wifi => self.system.wifi,
                Which::Bluetooth => self.system.bluetooth,
            }
    }

    /// A tile was held: the card where there is something to choose, or else its page of the settings.
    pub(super) fn tile_held(&mut self, i: Item) {
        // Nothing of this is for somebody who can't unlock it.
        if self.lock.on {
            return;
        }
        let which = match i {
            Item::Wifi if self.system.wifi.is_some() => Which::Wifi,
            Item::Bluetooth if self.system.bluetooth.is_some() => Which::Bluetooth,
            Item::Airplane => return self.settings_shortcut("Network"),
            Item::Rotate | Item::Night | Item::Awake => return self.settings_shortcut("Display"),
            Item::Dnd => return self.settings_shortcut("Notifications"),
            Item::Dark => return self.settings_shortcut("Colour"),
            Item::Themed => return self.settings_shortcut("Icons"),
            Item::Desktop => return self.settings_shortcut("Desktop"),
            Item::Lock => return self.settings_shortcut("Security"),
            _ => return,
        };
        let from = self.shade.hits.iter().find(|h| h.1 == i).map(|h| h.0);
        self.shade.quick = Some(Quick {
            which,
            tile: from.unwrap_or_default(),
            card: Rect::default(),
            nets: None,
            gadgets: None,
            code: None,
            busy: None,
            note: String::new(),
        });
        self.actions.push(Action::Radio(Radio::Watch(which)));
        self.quick_grows();
    }
    pub(super) fn quick_shut(&mut self) {
        if self.shade.quick.is_some() {
            self.quick_shrinks();
            self.shade.quick = None;
            self.actions.push(Action::Radio(Radio::Rest));
            self.shade_changed();
        }
    }

    pub fn radio_news(&mut self, n: News) {
        let Some(q) = &mut self.shade.quick else {
            return;
        };
        match n {
            News::Nets(l) if q.nets.as_ref() != Some(&l) => q.nets = Some(l),
            News::Gadgets(l) if q.gadgets.as_ref() != Some(&l) => q.gadgets = Some(l),
            News::Code(c) if q.code != c => q.code = c,
            News::Done(r) => {
                (q.busy, q.code) = (None, None);
                q.note = r.err().unwrap_or_default();
            }
            _ => return,
        }
        self.quick_news();
    }

    pub(super) fn quick_press(&mut self, i: Item) {
        let Some(q) = &mut self.shade.quick else {
            return;
        };
        match i {
            Item::QuickShut => return self.quick_shut(),
            Item::QuickMore => {
                let page = q.page();
                self.quick_shut();
                return self.settings_shortcut(page);
            }
            Item::QuickCode(yes) => {
                q.code = None;
                self.actions.push(Action::Radio(Radio::Answer(yes)));
            }
            Item::QuickRow(at) if q.busy.is_none() => {
                q.note.clear();
                match q.which {
                    Which::Wifi => {
                        let Some(n) = q.nets.as_ref().and_then(|l| l.get(at)).cloned() else {
                            return;
                        };
                        if n.active {
                            return;
                        }
                        if n.known || n.kind == Kind::Open {
                            q.busy = Some(n.path.clone());
                            self.actions.push(Action::Radio(Radio::Join(n)));
                        } else if n.kind == Kind::Other {
                            q.note = "Needs more than a password, so not from here".into();
                        } else {
                            // There it asks for the password.
                            self.quick_shut();
                            self.shade.open.go(0.0, 0.0);
                            return self.show("prefs", &format!("Network:{}", n.name()));
                        }
                    }
                    Which::Bluetooth => {
                        let Some(g) = q.gadgets.as_ref().and_then(|l| l.get(at)).cloned() else {
                            return;
                        };
                        q.busy = Some(g.path.clone());
                        self.actions.push(Action::Radio(Radio::Switch(g)));
                    }
                }
            }
            _ => return,
        }
        self.shade_changed();
    }

    /// How many rows there is room for, and how high the card is with them.
    fn quick_size(&self, q: &Quick, room: i32) -> (usize, i32) {
        let fixed = self.px(HEAD) + self.px(FOOT) + self.px(16.0);
        let most = ((room - fixed) / self.px(ROW)).max(1) as usize;
        let n = if self.radio_on(q.which) && q.code.is_none() {
            q.rows().len().clamp(1, MOST.min(most))
        } else {
            1
        };
        let note = if q.note.is_empty() { 0 } else { self.px(26.0) };
        (n, fixed + n as i32 * self.px(ROW) + note)
    }
    /// How high the shade has to be for it.
    pub(super) fn quick_high(&self, room: i32) -> i32 {
        let m = self.px(28.0);
        let q = self.shade.quick.as_ref();
        q.map_or(0, |q| self.quick_size(q, room - 2 * m).1 + 2 * m)
    }

    /// Where the card belongs now, and how many rows it shows.
    pub(super) fn quick_card(&self) -> Option<(usize, Rect)> {
        let (all, top) = (self.shade_card(), self.shade_top());
        let q = self.shade.quick.as_ref()?;
        let (shown, h) = self.quick_size(q, all.h - top - self.px(20.0));
        let w = (all.w - self.px(36.0)).min(self.px(380.0));
        let y = (top + (all.h - top - h) / 3).max(top);
        Some((shown, Rect::new((all.w - w) / 2, y, w, h)))
    }

    /// Over everything else in the shade, which is `all`. Only what is on the card can be touched then.
    pub(super) fn draw_quick(&mut self, s: &mut Surface, all: Rect, hits: &mut Vec<(Rect, Item)>) {
        let Some((shown, card)) = self.quick_card() else {
            return;
        };
        hits.clear();
        if let Some(q) = &mut self.shade.quick {
            q.card = card;
        }
        if self.slip_dims() {
            s.sheen(all, 0.0, color(0, DARK));
        }
        if self.shade.slip.is_some() {
            // It is on its way, on a layer of its own.
            let m = self.slip_rim();
            let mut own = Surface::new(card.w + 2 * m, card.h + 2 * m);
            self.paint_quick(&mut own, Rect::new(m, m, card.w, card.h), shown, hits);
            for h in hits.iter_mut() {
                (h.0.x, h.0.y) = (h.0.x + card.x - m, h.0.y + card.y - m);
            }
            self.slip_set(
                own,
                Rect::new(card.x - m, card.y - m, card.w + 2 * m, card.h + 2 * m),
            );
        } else {
            self.paint_quick(s, card, shown, hits);
        }
        hits.push((all, Item::QuickShut));
    }

    /// The card itself.
    fn paint_quick(
        &mut self,
        s: &mut Surface,
        card: Rect,
        shown: usize,
        hits: &mut Vec<(Rect, Item)>,
    ) {
        let Some(q) = self.shade.quick.take() else {
            return;
        };
        let (k, t) = (self.k, self.theme.clone());
        let px = |v: f32| (v * k).round() as i32;
        let (w, h) = (card.w, card.h);
        let radius = round::by(30.0 * k);
        s.soft_shadow(card, radius, 22.0 * k, px(6.0), 0.5);
        let face = if t.dark { t.container_high } else { t.plate };
        steel::plate(s, card, [radius; 4], face, &t, k);

        let on = self.radio_on(q.which);
        let left = card.x + px(20.0);
        let title = if q.which == Which::Wifi {
            "Wi-Fi"
        } else {
            "Bluetooth"
        };
        let l = self.text.line(title, 20.0 * k, Weight::Strong, w as f32);
        let mid = card.y + px(HEAD) / 2 + px(4.0);
        self.text
            .draw(s, &l, left as f32, mid as f32 + 7.0 * k, solid(t.text));
        let sw = Rect::new(
            card.x + w - px(20.0) - px(52.0),
            mid - px(16.0),
            px(52.0),
            px(32.0),
        );
        steel::switch(s, sw, on, &t, k);
        let item = if q.which == Which::Wifi {
            Item::Wifi
        } else {
            Item::Bluetooth
        };
        let around = px(8.0);
        hits.push((
            Rect::new(
                sw.x - around,
                sw.y - around,
                sw.w + 2 * around,
                sw.h + 2 * around,
            ),
            item,
        ));

        let mut y = card.y + px(HEAD) + px(4.0);
        let room = (w - px(40.0)) as f32;
        let rows = q.rows();
        let say = if let Some((code, true)) = &q.code {
            Some(format!("Does it show {code} as well?"))
        } else if let Some((code, false)) = &q.code {
            Some(format!("Type {code} on it, then Enter"))
        } else if !on {
            Some("It is off".into())
        } else if rows.is_empty() {
            let looked = match q.which {
                Which::Wifi => q.nets.is_some(),
                Which::Bluetooth => q.gadgets.is_some(),
            };
            Some(
                if looked {
                    "Nothing in range"
                } else {
                    "Looking around…"
                }
                .into(),
            )
        } else {
            None
        };
        if let Some(say) = say {
            let l = self.text.line(&say, 15.0 * k, Weight::Regular, room);
            let at = y as f32 + 32.0 * k;
            self.text.draw(s, &l, left as f32, at, solid(t.text_dim));
            y += px(ROW);
        } else {
            for (i, (_, glyph, name, sub, used)) in rows.iter().take(shown).enumerate() {
                let r = Rect::new(card.x + px(10.0), y, w - px(20.0), px(ROW));
                let ink = if *used {
                    let round = round::by(18.0 * k).min(r.h as f32 / 2.0);
                    steel::lit(s, r, [round; 4], &t, k);
                    t.on_primary
                } else {
                    t.text
                };
                let g = icons::glyph(glyph, px(22.0), ink);
                s.draw(&g, g.bounds(), r.x + px(14.0), r.y + (r.h - g.h) / 2, 1.0);
                let x = (r.x + px(50.0)) as f32;
                let max = (r.w - px(64.0)) as f32;
                let mid = (r.y + r.h / 2) as f32;
                let l = self.text.line(name, 16.0 * k, Weight::Medium, max);
                let up = if sub.is_empty() { 5.5 } else { -2.0 };
                self.text.draw(s, &l, x, mid + up * k, solid(ink));
                if !sub.is_empty() {
                    let l = self.text.line(sub, 12.5 * k, Weight::Regular, max);
                    let dim = if *used { ink } else { t.text_dim };
                    self.text.draw(s, &l, x, mid + 15.0 * k, solid(dim));
                }
                hits.push((r, Item::QuickRow(i)));
                y += px(ROW);
            }
        }
        if !q.note.is_empty() {
            let l = self.text.line(&q.note, 13.5 * k, Weight::Regular, room);
            let at = y as f32 + 18.0 * k;
            self.text.draw(s, &l, left as f32, at, solid(t.text));
        }
        // What can be done at its foot, from the right.
        let mut x = card.x + w - px(12.0);
        let foot = match &q.code {
            Some((_, true)) => vec![
                ("Yes, pair", Item::QuickCode(true)),
                ("No", Item::QuickCode(false)),
            ],
            Some(_) => vec![("Cancel", Item::QuickCode(false))],
            None => vec![("Done", Item::QuickShut), ("All settings", Item::QuickMore)],
        };
        for (word, item) in foot {
            let l = self.text.line(word, 15.0 * k, Weight::Medium, room);
            let r = Rect::new(0, 0, l.width.ceil() as i32 + px(28.0), px(42.0));
            x -= r.w;
            let r = Rect::new(x, card.y + h - px(12.0) - r.h, r.w, r.h);
            steel::frost(s, r, [round::end(r.h); 4], &t, k);
            let at = (r.x + px(14.0)) as f32;
            self.text
                .draw(s, &l, at, r.y as f32 + 26.0 * k, solid(t.text));
            hits.push((r, item));
            x -= px(8.0);
        }
        hits.push((card, Item::QuickCard));
        self.shade.quick = Some(q);
    }
}
