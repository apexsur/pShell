// SPDX-License-Identifier: AGPL-3.0-or-later
//! Holding Wi-Fi or Bluetooth in the shade: a card with what is around, to change over without the settings.

use super::shade::{Item, solid};
use super::*;
use crate::services::blue::Gadget;
use crate::services::tray;
use crate::services::wifi::{Kind, Net};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    Wifi,
    Bluetooth,
    /// Apps in the background.
    Tray,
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
    Tray(tray::Ask),
}

#[derive(Clone, Debug, PartialEq)]
pub enum News {
    Nets(Vec<Net>),
    Gadgets(Vec<Gadget>),
    Code(Option<(String, bool)>),
    Done(Result<(), String>),
    Tray(Vec<tray::Item>),
    /// A menu, or the part of it below one row.
    Rows(String, i32, Vec<tray::Row>),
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
    /// The apps in the background, and the one whose menu is open, with the rows on the way down to this part of it.
    apps: Vec<tray::Item>,
    at: Option<(tray::Item, Vec<i32>)>,
    menu: Option<Vec<tray::Row>>,
    /// How many rows were passed with "More".
    from: usize,
}

/// How dark it gets behind the card.
pub(super) const DARK: f32 = 0.45;
const HEAD: f32 = 64.0;
const ROW: f32 = 54.0;
pub(super) const FOOT: f32 = 58.0;
const MOST: usize = 6;

/// One row: its key, symbol, name, what is below that, and whether it is in use.
type Line = (String, &'static str, String, String, bool);
const OPEN: &str = "open";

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
            Which::Tray => match &self.at {
                None => (self.apps.iter())
                    .map(|a| {
                        let sub = if a.calls { "Wants attention" } else { "" };
                        (a.key.clone(), "apps", a.name.clone(), sub.into(), false)
                    })
                    .collect(),
                Some((_, path)) => {
                    let open = (
                        OPEN.into(),
                        "north_east",
                        "Open".into(),
                        String::new(),
                        false,
                    );
                    let rows = self.menu.iter().flatten().map(|r| {
                        let glyph = match r {
                            r if r.more => "chevron_right",
                            r if r.tick == Some(true) => "check",
                            _ => "",
                        };
                        (
                            r.id.to_string(),
                            glyph,
                            r.text.clone(),
                            String::new(),
                            false,
                        )
                    });
                    path.is_empty()
                        .then_some(open)
                        .into_iter()
                        .chain(rows)
                        .collect()
                }
            },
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
            _ => "Bluetooth",
        }
    }
    /// The rows for so many places. Where there are more, the last one goes on to them.
    fn part(&self, places: usize) -> (Vec<Line>, bool) {
        let mut rows = self.rows();
        if self.which != Which::Tray {
            rows.truncate(places);
            return (rows, false);
        }
        rows.drain(..self.from.min(rows.len()));
        let more = rows.len() > places && places > 1;
        if more {
            rows.truncate(places - 1);
            let l = (
                "".into(),
                "expand_more",
                "More".into(),
                String::new(),
                false,
            );
            rows.push(l);
        }
        (rows, more)
    }
    /// Whether this row can be used.
    fn may(&self, key: &str) -> bool {
        let row = |r: &&tray::Row| r.id.to_string() == key;
        self.at.is_none() || (self.menu.iter().flatten()).find(row).is_none_or(|r| r.on)
    }
}

impl Launcher {
    fn radio_on(&self, which: Which) -> bool {
        Some(true)
            == match which {
                Which::Wifi => self.system.wifi,
                Which::Bluetooth => self.system.bluetooth,
                Which::Tray => Some(true),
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
            Item::Tray => Which::Tray,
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
            apps: self.shade.tray.clone(),
            at: None,
            menu: None,
            from: 0,
        });
        if which != Which::Tray {
            self.actions.push(Action::Radio(Radio::Watch(which)));
        }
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

    /// Which apps are in the background.
    fn tray_news(&mut self, all: Vec<tray::Item>) {
        let had = std::mem::replace(&mut self.shade.tray, all);
        let Some(q) = (self.shade.quick.as_mut()).filter(|q| q.which == Which::Tray) else {
            // The button comes with the first of them and goes with the last.
            if had.is_empty() != self.shade.tray.is_empty() {
                self.shade_changed();
            }
            return;
        };
        q.apps = self.shade.tray.clone();
        q.from = 0;
        let gone = (q.at.as_ref()).is_some_and(|a| !q.apps.iter().any(|x| x.key == a.0.key));
        if gone {
            (q.at, q.menu, q.busy) = (None, None, None);
        }
        if q.apps.is_empty() {
            self.quick_shut();
        } else if q.at.is_none() {
            self.quick_news();
        }
    }
    /// A row of the card with the apps in the background.
    fn tray_press(&mut self, i: usize) {
        let places = self.quick_card().map_or(1, |c| c.0);
        let Some(q) = &mut self.shade.quick else {
            return;
        };
        let (rows, more) = q.part(places);
        let Some((key, ..)) = rows.get(i).filter(|r| q.may(&r.0)) else {
            return;
        };
        if more && i + 1 == rows.len() {
            q.from += rows.len() - 1;
            return self.quick_news();
        }
        q.from = 0;
        let ask = match &mut q.at {
            None => {
                let Some(app) = q.apps.iter().find(|a| a.key == *key).cloned() else {
                    return;
                };
                (q.at, q.menu) = (Some((app.clone(), vec![])), None);
                self.quick_news();
                tray::Ask::Rows(app, 0)
            }
            Some((app, _)) if key == OPEN => {
                q.busy = Some(key.clone());
                tray::Ask::Open(app.clone())
            }
            Some((app, path)) => {
                let id = key.parse().unwrap_or(0);
                let app = app.clone();
                if (q.menu.iter().flatten()).any(|r| r.id == id && r.more) {
                    path.push(id);
                    q.menu = None;
                    self.quick_news();
                    tray::Ask::Rows(app, id)
                } else {
                    q.busy = Some(key.clone());
                    tray::Ask::Click(app, id)
                }
            }
        };
        self.actions.push(Action::Radio(Radio::Tray(ask)));
        self.shade_changed();
    }
    /// From a menu to where it was opened.
    fn tray_back(&mut self) {
        let Some(q) = &mut self.shade.quick else {
            return;
        };
        if std::mem::take(&mut q.from) == 0 {
            let up = q.at.as_mut().and_then(|a| a.1.pop().map(|_| a));
            q.menu = None;
            match up {
                Some((app, path)) => {
                    let id = path.last().copied().unwrap_or(0);
                    let ask = tray::Ask::Rows(app.clone(), id);
                    self.actions.push(Action::Radio(Radio::Tray(ask)));
                }
                None => q.at = None,
            }
        }
        self.quick_news();
    }

    pub fn radio_news(&mut self, n: News) {
        if let News::Tray(all) = n {
            return self.tray_news(all);
        }
        let Some(q) = &mut self.shade.quick else {
            return;
        };
        match n {
            News::Nets(l) if q.nets.as_ref() != Some(&l) => q.nets = Some(l),
            News::Gadgets(l) if q.gadgets.as_ref() != Some(&l) => q.gadgets = Some(l),
            News::Code(c) if q.code != c => q.code = c,
            News::Rows(key, below, rows) => {
                let here = q.at.as_ref();
                let here = here.map(|(a, path)| (&a.key, path.last().copied().unwrap_or(0)));
                if here != Some((&key, below)) || q.menu.as_ref() == Some(&rows) {
                    return;
                }
                q.menu = Some(rows);
            }
            // It did what it was asked for, and what comes of that is below the shade.
            News::Done(Ok(())) if q.which == Which::Tray => {
                self.quick_shut();
                return self.shade.open.go(0.0, 0.0);
            }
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
            Item::QuickMore if q.which == Which::Tray => return self.tray_back(),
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
                    Which::Tray => return self.tray_press(at),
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
            (q.rows().len().saturating_sub(q.from)).clamp(1, MOST.min(most))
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
        let radio = q.which != Which::Tray;
        let size = 20.0 * k;
        let l = match (q.which, &q.at) {
            (Which::Wifi, _) => self.text.line("Wi-Fi", size, Weight::Strong, w as f32),
            (Which::Bluetooth, _) => self.text.line("Bluetooth", size, Weight::Strong, w as f32),
            (_, Some((app, _))) => {
                let room = (w - px(40.0)) as f32;
                self.text.own(&app.name, size, Weight::Strong, room)
            }
            _ => (self.text).line("In the background", size, Weight::Strong, w as f32),
        };
        let mid = card.y + px(HEAD) / 2 + px(4.0);
        self.text
            .draw(s, &l, left as f32, mid as f32 + 7.0 * k, solid(t.text));
        let sw = Rect::new(
            card.x + w - px(20.0) - px(52.0),
            mid - px(16.0),
            px(52.0),
            px(32.0),
        );
        if radio {
            steel::switch(s, sw, on, &t, k);
        }
        let item = if q.which == Which::Wifi {
            Item::Wifi
        } else {
            Item::Bluetooth
        };
        let around = px(8.0);
        if radio {
            hits.push((
                Rect::new(
                    sw.x - around,
                    sw.y - around,
                    sw.w + 2 * around,
                    sw.h + 2 * around,
                ),
                item,
            ));
        }

        let mut y = card.y + px(HEAD) + px(4.0);
        let room = (w - px(40.0)) as f32;
        let (rows, more) = q.part(shown);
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
                Which::Tray => q.menu.is_some(),
            };
            Some(
                if looked {
                    if radio {
                        "Nothing in range"
                    } else {
                        "Nothing here"
                    }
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
            for (i, (key, glyph, name, sub, used)) in rows.iter().enumerate() {
                let r = Rect::new(card.x + px(10.0), y, w - px(20.0), px(ROW));
                let ink = if *used {
                    let round = round::by(18.0 * k).min(r.h as f32 / 2.0);
                    steel::lit(s, r, [round; 4], &t, k);
                    t.on_primary
                } else if q.may(key) {
                    t.text
                } else {
                    mix(t.text_dim, face, 0.45)
                };
                let app = q.apps.iter().find(|a| q.at.is_none() && a.key == *key);
                let side = px(26.0);
                let g = match app.and_then(|a| Some((a.icon.as_ref()?, a.plain))) {
                    Some((p, plain)) => {
                        let long = p.0.w.max(p.0.h);
                        let mut g = (p.0).resized(p.0.w * side / long, p.0.h * side / long);
                        if plain {
                            for c in g.px.iter_mut() {
                                *c = crate::draw::surface::scale(
                                    solid(ink),
                                    (*c >> 24) + (*c >> 31),
                                );
                            }
                        }
                        g
                    }
                    None if glyph.is_empty() => Surface::new(1, 1),
                    None => icons::glyph(glyph, px(22.0), ink),
                };
                let x = r.x + px(14.0) + (px(22.0) - g.w) / 2;
                s.draw(&g, g.bounds(), x, r.y + (r.h - g.h) / 2, 1.0);
                let x = (r.x + px(50.0)) as f32;
                let max = (r.w - px(64.0)) as f32;
                let mid = (r.y + r.h / 2) as f32;
                // Its own words, except for the two rows that are ours.
                let theirs = !radio && key != OPEN && !(more && i + 1 == rows.len());
                let l = if theirs {
                    self.text.own(name, 16.0 * k, Weight::Medium, max)
                } else {
                    self.text.line(name, 16.0 * k, Weight::Medium, max)
                };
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
            None if radio => vec![("Done", Item::QuickShut), ("All settings", Item::QuickMore)],
            None if q.at.is_some() || q.from > 0 => {
                vec![("Done", Item::QuickShut), ("Go back", Item::QuickMore)]
            }
            None => vec![("Done", Item::QuickShut)],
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
