// SPDX-License-Identifier: AGPL-3.0-or-later
//! What comes down from the top: switches, brightness, volume and notifications.

use super::moves::Peek;
use super::*;
use crate::display::{self, Display};
use crate::tongue;

/// What the device says about itself. Something it doesn't have is `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct System {
    pub wifi: Option<bool>,
    pub network: String,
    pub bluetooth: Option<bool>,
    /// The Bluetooth devices in use.
    pub gadget: String,
    pub airplane: Option<bool>,
    pub brightness: Option<f32>,
    pub volume: Option<f32>,
    pub can_sleep: bool,
    /// The colours of the screen can be made warmer.
    pub can_warm: bool,
    /// There is a sensor for the light around.
    pub can_see: bool,
    pub torch: Option<bool>,
    /// Said by the session, not by the services.
    pub display: Display,
}

/// The desktop shows its two parts by themselves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Side {
    #[default]
    Both,
    Notes,
    Controls,
}

/// Something to change about the device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    /// The words the keyboard learned.
    Forget,
    /// Puts a widget of this kind on the home screen.
    Widget(&'static str),
    /// Plays an event's sound once, as it was chosen.
    Hear(&'static str),
    Refresh,
    /// Another mode for the display, or its own; then whether to keep it.
    Mode(Option<display::Mode>),
    Keep(bool),
    Wifi(bool),
    Bluetooth(bool),
    Airplane(bool),
    Torch(bool),
    Brightness(f32),
    Volume(f32),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: u32,
    pub app: String,
    /// The id of the app it came from, where it says so.
    pub from: String,
    pub title: String,
    pub body: String,
    pub opens: bool,
    /// It may disturb.
    pub urgent: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Item {
    Wifi,
    Bluetooth,
    Airplane,
    Dark,
    Themed,
    Dnd,
    Torch,
    Rotate,
    /// Keeps the screen on.
    Awake,
    /// Warm colours.
    Night,
    Desktop,
    /// Apps in the background.
    Tray,
    Shot,
    Lock,
    Power,
    /// Which tiles there are.
    Edit,
    Media(&'static str),
    Light,
    Sound,
    Settings,
    Clear,
    Note(u32),
    // What is on the card of a tile that was held.
    QuickRow(usize),
    QuickMore,
    QuickCode(bool),
    QuickCard,
    /// Beside it.
    QuickShut,
}

impl Item {
    /// Holding it means something.
    fn holds(self) -> bool {
        use Item::*;
        matches!(
            self,
            Wifi | Bluetooth
                | Airplane
                | Dark
                | Themed
                | Dnd
                | Rotate
                | Awake
                | Night
                | Desktop
                | Lock
        )
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Hold {
    Nothing,
    Press,
    Pull,
    Slide(Item),
    Away(u32),
    /// Sideways, from notifications to controls or back.
    Across,
}

/// How far a finger pulls the arrow until it is all there.
const BACK_FAR: f32 = 60.0;
pub(super) const SCREENSHOT_NOTE: u32 = u32::MAX - 1;

pub struct Shade {
    screenshot: Option<std::path::PathBuf>,
    pub open: Spring,
    pub(super) side: Side,
    pub notes: Vec<Note>,
    pub(super) hits: Vec<(Rect, Item)>,
    card: Rect, // in its layer
    pub(super) hold: Hold,
    from: f32,
    /// What a slider had when the finger came down on it.
    slid: f32,
    since: f64,
    /// When volume down went down, and how loud it was until then.
    pub(super) quieter: Option<(f64, Option<f32>)>,
    /// A screenshot is wanted once it is closed.
    pub(super) shoot: bool,
    /// The wallpaper, blurred and dark, for what lies on it.
    pub(super) soft: Option<Surface>,
    /// What is under the finger, as it was before that.
    lit: Option<(Rect, Surface)>,
    /// A notification that was sent away, how far aside it is and how fast it goes.
    pub(super) away: Option<(u32, f32, f32)>,
    /// What was below it, where that began, and how far it still has to come up.
    pub(super) closes: Option<(Surface, Rect, Spring)>,
    /// When each notification came, as the clock showed it.
    pub(super) came: HashMap<u32, String>,
    /// The volume is shown until then, after a button was pressed.
    pub level_until: f64,
    pub(super) held: i32,
    again: f64,
    /// The card of a tile that was held.
    pub(super) quick: Option<radio::Quick>,
    /// The apps with an icon for the background.
    pub(super) tray: Vec<crate::services::tray::Item>,
    /// What moves over it at the moment.
    pub(super) slip: Option<slip::Slip>,
    /// The tiles as they were drawn, for which look of everything, and those of them that move.
    pub(super) shown: Vec<give::Shown>,
    pub(super) drawn: u32,
    pub(super) give: Vec<give::Give>,
}

impl Shade {
    pub fn new() -> Shade {
        Shade {
            open: Spring::new(0.0, 16.0, 0.002),
            side: Side::Both,
            notes: vec![],
            screenshot: None,
            quieter: None,
            hits: vec![],
            card: Rect::default(),
            hold: Hold::Nothing,
            from: 0.0,
            slid: 0.0,
            since: 0.0,
            shoot: false,
            soft: None,
            lit: None,
            away: None,
            closes: None,
            came: HashMap::new(),
            level_until: 0.0,
            held: 0,
            again: 0.0,
            quick: None,
            tray: vec![],
            slip: None,
            shown: vec![],
            drawn: 0,
            give: vec![],
        }
    }
}

/// What it does, its name, symbol, whether it is on (nothing where there is no such thing) and a detail.
type Tile = (Item, &'static str, &'static str, Option<bool>, String);

/// The column something is in.
#[derive(Clone, Copy)]
struct Column {
    x: i32,
    w: i32,
    k: f32,
}
impl Column {
    fn px(&self, v: f32) -> i32 {
        (v * self.k).round() as i32
    }
}
/// How high the parts are.
const HEAD: f32 = 66.0;
const UPPER: f32 = 164.0;
const PAIR: f32 = 74.0;
const SMALL: f32 = 94.0;
const NOTE: f32 = 74.0;

pub(super) fn solid(c: u32) -> u32 {
    0xff00_0000 | c
}

impl Launcher {
    pub(super) fn shade_wide(&self) -> bool {
        self.w > self.px(700.0)
    }
    /// Notifications and controls come down by themselves: from the left and from the right.
    pub(super) fn shade_split(&self) -> bool {
        self.desk.on || self.cfg.on("shadeSplit")
    }
    /// Where its layer is when it is open.
    pub(super) fn shade_at(&self) -> Rect {
        let (w, st) = (self.px(400.0), self.d.status);
        if self.desk.on {
            // Below the end of the bar that opened it, or above it.
            let m = self.px(8.0);
            let w = w.min(self.w - 2 * m);
            let left = self.shade.side == Side::Notes && !self.desk_low();
            let x = if left { m } else { self.w - w - m };
            let h = self.h - self.desk_top() - self.taskbar() - 2 * m;
            return Rect::new(x, self.desk_top() + m, w, h);
        }
        if self.shade_wide() && self.shade_split() {
            // At the side it was pulled from.
            let m = self.px(10.0);
            let x = if self.shade.side == Side::Notes {
                m
            } else {
                self.w - w - m
            };
            let h = self.h - st - self.px(if self.shade_low() { 8.0 } else { 40.0 });
            Rect::new(x, st + self.px(4.0), w, h)
        } else if self.shade_wide() && self.shade_low() {
            // Controls and notifications beside each other.
            let w = (self.w - self.px(20.0)).min(self.px(760.0));
            Rect::new((self.w - w) / 2, st, w, self.h - st - self.px(8.0))
        } else if self.shade_wide() {
            Rect::new(
                self.w - w - self.px(10.0),
                st + self.px(4.0),
                w,
                self.h - st - self.px(40.0),
            )
        } else {
            Rect::new(0, 0, self.w, self.h)
        }
    }
    /// It covers the whole screen, the status bar too.
    pub(super) fn shade_all(&self) -> bool {
        self.shade_at() == Rect::new(0, 0, self.w, self.h)
    }
    /// Where what is on it begins.
    pub(super) fn shade_top(&self) -> i32 {
        if self.shade_all() {
            self.d.status + self.px(10.0)
        } else {
            self.px(14.0)
        }
    }
    pub(super) fn shade_card(&self) -> Rect {
        self.shade.card
    }
    /// Too low for everything below each other: a phone on its side.
    fn shade_low(&self) -> bool {
        if self.desk.on {
            return false;
        }
        self.h < self.px(480.0) && self.w > self.px(560.0)
    }

    /// The tiles that are wanted and that this device has: what they do, name, symbol, state and a detail.
    fn tiles(&self) -> Vec<Tile> {
        let t = &self.theme;
        let y = &self.system;
        let listed = self
            .cfg
            .all
            .get("tiles")
            .and_then(|v| v.as_array())
            .cloned();
        let wanted = |k: &str| {
            listed
                .as_ref()
                .is_none_or(|l| l.iter().any(|v| v.as_str() == Some(k)))
        };
        [
            (
                "wifi",
                Item::Wifi,
                "Wi-Fi",
                "wifi",
                y.wifi,
                y.network.clone(),
            ),
            (
                "bluetooth",
                Item::Bluetooth,
                "Bluetooth",
                "bluetooth",
                y.bluetooth,
                y.gadget.clone(),
            ),
            (
                "airplane",
                Item::Airplane,
                "Airplane",
                "flight",
                y.airplane,
                String::new(),
            ),
            (
                "dnd",
                Item::Dnd,
                "Silence",
                "do_not_disturb_on",
                Some(self.cfg.on("dnd")),
                String::new(),
            ),
            (
                "torch",
                Item::Torch,
                "Torch",
                "bolt",
                y.torch,
                String::new(),
            ),
            (
                "rotate",
                Item::Rotate,
                "Rotate",
                "screen_rotation",
                self.rotates.then(|| self.cfg.on("autoRotate")),
                String::new(),
            ),
            (
                "dark",
                Item::Dark,
                "Dark",
                "dark_mode",
                Some(t.dark),
                String::new(),
            ),
            (
                "night",
                Item::Night,
                "Night light",
                "bedtime",
                y.can_warm.then(|| self.cfg.on("nightLight")),
                String::new(),
            ),
            (
                "awake",
                Item::Awake,
                "Stay awake",
                "light_mode",
                Some(self.cfg.on("awake")),
                String::new(),
            ),
            (
                "shot",
                Item::Shot,
                "Screenshot",
                "screenshot",
                Some(false),
                String::new(),
            ),
            (
                "lock",
                Item::Lock,
                "Lock",
                "lock",
                Some(false),
                String::new(),
            ),
            (
                "desktop",
                Item::Desktop,
                "Desktop",
                "computer",
                Some(self.cfg.on("desktop")),
                String::new(),
            ),
            (
                "themed",
                Item::Themed,
                "One color",
                "palette",
                Some(self.cfg.on("themedIcons")),
                String::new(),
            ),
        ]
        .into_iter()
        // Windows make no sense on a phone, unless a big screen is plugged in.
        .filter(|t| t.0 != "desktop" || self.desk.on || self.w.min(self.h) >= self.px(480.0))
        .filter(|t| wanted(t.0) && (!matches!(t.0, "torch" | "rotate" | "night") || t.4.is_some()))
        .map(|(_, i, n, g, on, d)| (i, n, g, on, d))
        .collect()
    }

    /// What the shade lies on: the wallpaper blurred and dark, or the page's own light where blur costs too much.
    fn shade_back(&mut self, at: Rect) -> Surface {
        if let Some(s) = self
            .shade
            .soft
            .as_ref()
            .filter(|s| (s.w, s.h) == (at.w, at.h))
        {
            return s.clone();
        }
        let mut s = Surface::new(at.w, at.h);
        // On a desktop there are windows behind it.
        let desk = &self.layers[Id::App as usize].s;
        let behind = if self.desk.on && !self.desk_covered() {
            desk
        } else {
            &self.wall
        };
        if self.blurs() && (behind.w, behind.h) == (self.w, self.h) {
            s = self.behind_glass(behind, at, Pane::Back, 0.0);
        } else {
            steel::page(
                &mut s,
                Rect::new(0, 0, at.w, at.h),
                at.h * 2 / 3,
                &self.theme,
            );
        }
        self.shade.soft = Some(s.clone());
        s
    }

    pub(super) fn draw_shade(&mut self) {
        self.shade.lit = None;
        let at = self.shade_at();
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let (pad, gap) = (px(18.0), px(12.0));
        // It covers the status bar where it is as wide as the screen, and shows that itself.
        let own = self.shade_all();
        let top = self.shade_top();
        let beside = self.shade_low() && !self.shade_split();
        let w = at.w - 2 * pad;
        let half = (w - px(26.0)) / 2;
        let left = Column {
            x: pad,
            w: if beside { half } else { w },
            k,
        };
        let right = Column {
            x: if beside { pad + w - half } else { pad },
            ..left
        };

        // First how high it gets, then the card, then what is on it.
        let (pair, small): (Vec<_>, Vec<_>) = self
            .tiles()
            .into_iter()
            .partition(|t| matches!(t.0, Item::Wifi | Item::Bluetooth));
        let side = if self.shade_split() {
            self.shade.side
        } else {
            Side::Both
        };
        let (notes, switches) = (side != Side::Controls, side != Side::Notes);
        let (pair, small) = if switches {
            (pair, small)
        } else {
            (vec![], vec![])
        };
        let sliders: Vec<(Item, f32)> = [
            (Item::Light, self.system.brightness),
            (Item::Sound, self.system.volume),
        ]
        .into_iter()
        .filter_map(|(i, v)| Some((i, v?)))
        .filter(|_| switches)
        .collect();
        let media = self.pop.media.is_some() && switches;
        let upper = media || !sliders.is_empty();
        // With nothing playing the two large tiles are where that would be.
        let below = !pair.is_empty() && (media || sliders.is_empty());
        let cols = (left.w / px(80.0)).clamp(4, 8);
        let rows = small.len().div_ceil(cols as usize) as i32;
        let mut controls = 0;
        if upper {
            controls += px(UPPER) + gap;
        }
        if below {
            controls += px(PAIR) + gap;
        }
        if rows > 0 {
            controls += px(6.0) + rows * px(SMALL);
        }
        let (note, foot) = (px(NOTE), px(26.0));
        let head = if switches { px(HEAD) + px(6.0) } else { 0 };
        let title = if notes { px(48.0) } else { 0 };
        let above = if beside {
            top + head
        } else {
            top + head + controls
        } + title;
        let room = ((at.h - above - foot) / (note + px(8.0))).max(0) as usize;
        let shown = if notes {
            self.shade.notes.len().min(room)
        } else {
            0
        };
        let h = (above + shown as i32 * (note + px(8.0)))
            .max(if beside { top + controls } else { 0 })
            .max(self.quick_high(at.h) - foot)
            .min(at.h - foot)
            + foot;
        // Over the whole of a phone's screen, as high as it must be elsewhere.
        let h = if own { at.h } else { h };
        self.shade.card = Rect::new(0, 0, at.w, h);

        let mut tiles: Vec<give::Shown> = (pair.iter().chain(&small))
            .map(|t| (t.0, Rect::default(), t.3, t.4.clone()))
            .collect();
        let kept = self.give_keep(&tiles);
        let mut s = std::mem::take(&mut self.layers[Id::Shade as usize].s);
        if (s.w, s.h) != (at.w, at.h) {
            s = Surface::new(at.w, at.h);
        }
        s.clear(s.bounds(), 0);
        // Round where it hangs free.
        let back = self.shade_back(at);
        s.draw(&back, Rect::new(0, 0, at.w, h), 0, 0, 1.0);
        if !own {
            let r = Rect::new(0, 0, at.w, h);
            s.cut_corners(r, round::by(34.0 * k));
            steel::frame(&mut s, r, round::by(34.0 * k), &self.theme, k);
        }

        let mut hits = vec![];
        let mut y = top;
        if switches {
            self.shade_head(&mut s, y, right, &mut hits);
        }
        if !beside {
            y += head;
        }
        if upper {
            let w = (left.w - gap) / 2;
            let first = Rect::new(left.x, y, w, px(UPPER));
            if media {
                let first = if sliders.is_empty() {
                    Rect::new(left.x, y, left.w, first.h)
                } else {
                    first
                };
                self.shade_media(&mut s, first, &mut hits);
            } else {
                let high = (first.h - gap) / 2;
                for (i, tile) in pair.iter().enumerate() {
                    let r = Rect::new(first.x, y + i as i32 * (high + gap), w, high);
                    self.shade_wide_tile(&mut s, r, tile);
                    hits.push((r, tile.0));
                }
            }
            let n = sliders.len() as i32;
            let from = if media || !pair.is_empty() {
                left.x + w + gap
            } else {
                left.x
            };
            let all = left.x + left.w - from;
            for (i, (item, v)) in sliders.into_iter().enumerate() {
                let sw = (all - (n - 1) * gap) / n;
                let r = Rect::new(from + i as i32 * (sw + gap), y, sw, px(UPPER));
                self.shade_slider(&mut s, r, item, v);
                hits.push((r, item));
            }
            y += px(UPPER) + gap;
        }
        if below {
            let n = pair.len() as i32;
            let w = (left.w - (n - 1) * gap) / n;
            for (i, tile) in pair.iter().enumerate() {
                let r = Rect::new(left.x + i as i32 * (w + gap), y, w, px(PAIR));
                self.shade_wide_tile(&mut s, r, tile);
                hits.push((r, tile.0));
            }
            y += px(PAIR) + gap;
        }
        if rows > 0 {
            y += px(6.0);
            self.shade_tiles(&mut s, y, left, cols, &small, &mut hits);
            y += rows * px(SMALL);
        }
        if beside {
            y = top + head;
        }
        if notes {
            self.shade_title(&mut s, y, right, shown, &mut hits);
        }
        y += title;
        // Those that move are on a layer of their own, with the one that just lost its place.
        let first = self.cards_first();
        if notes && first != usize::MAX {
            let r = Rect::new(right.x, y + first as i32 * self.note_step(), right.w, note);
            let all = self.shade.notes.len().min(shown + 1);
            let n = (all.saturating_sub(first), shown.saturating_sub(first));
            self.cards_draw(r, first, n.0, n.1);
        }
        for i in 0..shown {
            let r = Rect::new(right.x, y, right.w, note);
            if i < first {
                self.shade_note(&mut s, r, i);
            }
            hits.push((r, Item::Note(self.shade.notes[i].id)));
            y += note + px(8.0);
        }
        let bar = Rect::new((at.w - px(44.0)) / 2, h - px(14.0), px(44.0), px(4.0));
        s.round(bar, 2.0 * k, color(self.theme.text, 0.55));
        for t in &mut tiles {
            t.1 = hits
                .iter()
                .find(|h| h.1 == t.0)
                .map_or(t.1, |h: &(Rect, Item)| h.0);
        }
        self.shade.shown = tiles;
        self.layers[Id::Shade as usize].s = s;
        self.give_go(kept);
        if own {
            self.status_on(Id::Shade, 0, solid(self.theme.text), false);
        }
        let mut s = std::mem::take(&mut self.layers[Id::Shade as usize].s);
        self.draw_quick(&mut s, Rect::new(0, 0, at.w, h), &mut hits);
        self.shade.hits = hits;
        self.layers[Id::Shade as usize].s = s;
        self.drew(Id::Shade, Rect::new(0, 0, at.w, at.h));
    }

    /// The day, the date, and the ways to the tiles, to Settings and to the power menu.
    fn shade_head(&mut self, s: &mut Surface, y: i32, at: Column, hits: &mut Vec<(Rect, Item)>) {
        let k = at.k;
        let t = &self.theme;
        let d = at.px(42.0);
        let mut x = at.x + at.w;
        // Apps in the background, as long as there are any. Not for somebody who can't unlock it.
        let tray = !self.shade.tray.is_empty() && !self.lock.on;
        let calls = self.shade.tray.iter().any(|a| a.calls);
        for (glyph, item) in [
            ("power_settings_new", Item::Power),
            ("settings", Item::Settings),
            ("apps", Item::Tray),
            ("edit", Item::Edit),
        ] {
            // Four are too many for a narrow screen, and the tiles can be chosen in Settings too.
            let narrow = at.w < at.px(360.0);
            if (item == Item::Tray && !tray) || (item == Item::Edit && tray && narrow) {
                continue;
            }
            x -= d;
            let r = Rect::new(x, y + at.px(8.0), d, d);
            let ink = if item == Item::Tray && calls {
                steel::raised(s, r, d as f32 / 2.0, t, k);
                t.on_primary
            } else {
                steel::frost(s, r, [d as f32 / 2.0; 4], t, k);
                t.text
            };
            let g = icons::glyph(glyph, at.px(20.0), ink);
            s.draw(
                &g,
                g.bounds(),
                r.x + (d - g.w) / 2,
                r.y + (d - g.h) / 2,
                1.0,
            );
            hits.push((r, item));
            x -= at.px(8.0);
        }
        // Beside a clock of its own, the day; without one, the time.
        let room = (x - at.x) as f32;
        let (big, small) = if self.shade_wide() || self.date.0.is_empty() {
            (self.now.clone(), self.short_date())
        } else {
            (self.date.0.clone(), self.date.1.clone())
        };
        let mut size = 32.0 * k;
        let mut l = self.text.line(&big, size, Weight::Strong, f32::MAX);
        if l.width > room {
            size *= (room / l.width).max(0.6);
            l = self.text.line(&big, size, Weight::Strong, room);
        }
        let x = (at.x + at.px(2.0)) as f32;
        self.text
            .draw(s, &l, x, (y + at.px(32.0)) as f32, solid(t.text));
        let l = self.text.line(&small, 14.0 * k, Weight::Regular, room);
        self.text
            .draw(s, &l, x, (y + at.px(53.0)) as f32, solid(t.text_dim));
    }

    /// Wi-Fi and Bluetooth: large enough to say what they are connected to.
    fn shade_wide_tile(&mut self, s: &mut Surface, r: Rect, tile: &Tile) {
        let (k, t) = (self.k, &self.theme);
        let px = |v: f32| (v * k).round() as i32;
        let (_, name, glyph, on, detail) = tile;
        let lit = *on == Some(true);
        let radius = [round::end(r.h); 4];
        let d = (r.h - px(20.0)).min(px(48.0));
        let b = Rect::new(r.x + (r.h - d) / 2, r.y + (r.h - d) / 2, d, d);
        let (ink, dim, badge) = if lit {
            steel::lit(s, r, radius, t, k);
            s.round(b, d as f32 / 2.0, solid(t.on_primary));
            (t.on_primary, mix(t.on_primary, t.lit[1], 0.25), t.lit[0])
        } else {
            steel::frost(s, r, radius, t, k);
            steel::frost(s, b, [d as f32 / 2.0; 4], t, k);
            (t.text, t.text_dim, t.text)
        };
        let fade = if on.is_none() { 0.5 } else { 1.0 };
        let g = icons::glyph(glyph, px(22.0), badge);
        s.draw(
            &g,
            g.bounds(),
            b.x + (d - g.w) / 2,
            b.y + (d - g.h) / 2,
            fade,
        );
        let state = match on {
            None => "Unavailable",
            Some(false) => "Off",
            Some(true) if detail.is_empty() => "On",
            Some(true) => detail,
        };
        let x = b.x + d + px(11.0);
        let max = (r.x + r.w - x - px(12.0)) as f32;
        let mid = (r.y + r.h / 2) as f32;
        let l = self.text.line(name, 15.0 * k, Weight::Medium, max);
        self.text
            .draw(s, &l, x as f32, mid - 2.0 * k, color(ink, fade));
        let l = self.text.line(state, 12.5 * k, Weight::Regular, max);
        self.text
            .draw(s, &l, x as f32, mid + 15.0 * k, color(dim, fade));
    }

    fn shade_tiles(
        &mut self,
        s: &mut Surface,
        y: i32,
        at: Column,
        cols: i32,
        tiles: &[Tile],
        hits: &mut Vec<(Rect, Item)>,
    ) {
        let (k, t) = (at.k, &self.theme);
        let d = at.px(60.0);
        let cell = at.w / cols;
        for (i, (item, name, glyph, on, _)) in tiles.iter().enumerate() {
            let i = i as i32;
            let c = Rect::new(
                at.x + i % cols * cell,
                y + i / cols * at.px(SMALL),
                cell,
                at.px(SMALL),
            );
            let r = Rect::new(c.x + (cell - d) / 2, c.y, d, d);
            let ink = if *on == Some(true) {
                steel::raised(s, r, round::end(d), t, k);
                t.on_primary
            } else {
                steel::frost(s, r, [round::end(d); 4], t, k);
                t.text
            };
            let fade = if on.is_none() { 0.45 } else { 1.0 };
            let g = icons::glyph(glyph, at.px(25.0), ink);
            s.draw(
                &g,
                g.bounds(),
                r.x + (d - g.w) / 2,
                r.y + (d - g.h) / 2,
                fade,
            );
            let l = self
                .text
                .line(name, 12.0 * k, Weight::Medium, (cell - at.px(4.0)) as f32);
            self.text.draw(
                s,
                &l,
                c.x as f32 + (cell as f32 - l.width) / 2.0,
                (r.y + d + at.px(18.0)) as f32,
                color(t.text, fade),
            );
            hits.push((Rect::new(c.x, c.y, c.w, d + at.px(22.0)), *item));
        }
    }

    /// A tall bar that fills from below, its symbol at the foot.
    fn shade_slider(&mut self, s: &mut Surface, r: Rect, item: Item, v: f32) {
        let (k, t) = (self.k, &self.theme);
        let radius = round::by(30.0 * k).min(r.w as f32 / 2.0);
        steel::frost(s, r, [radius; 4], t, k);
        steel::filled(s, r, radius, v, t, k);
        let size = (24.0 * k).round() as i32;
        let y = r.y + r.h - size - (16.0 * k) as i32;
        let covered = (r.h as f32 * v) as i32 > r.y + r.h - y - size / 2;
        let glyph = match item {
            Item::Light => "light_mode",
            _ if v > 0.0 => "volume_up",
            _ => "volume_off",
        };
        let g = icons::glyph(glyph, size, if covered { t.on_primary } else { t.text });
        s.draw(&g, g.bounds(), r.x + (r.w - size) / 2, y, 1.0);
    }

    /// What is playing.
    fn shade_media(&mut self, s: &mut Surface, r: Rect, hits: &mut Vec<(Rect, Item)>) {
        let Some(m) = &self.pop.media else { return };
        let (k, t) = (self.k, &self.theme);
        let px = |v: f32| (v * k).round() as i32;
        steel::frost(s, r, [round::by(30.0 * k); 4], t, k);
        let d = px(48.0);
        let b = Rect::new(r.x + px(14.0), r.y + px(14.0), d, d);
        if let Some(a) = &m.art {
            let mut a = a.0.covering(d, d);
            a.cut_corners(a.bounds(), round::by(13.0 * k).min(d as f32 / 2.0));
            s.draw(&a, a.bounds(), b.x, b.y, 1.0);
        } else {
            steel::lit(s, b, [round::by(13.0 * k); 4], t, k);
            let g = icons::glyph("music_note", px(26.0), t.on_primary);
            s.draw(
                &g,
                g.bounds(),
                b.x + (d - g.w) / 2,
                b.y + (d - g.h) / 2,
                1.0,
            );
        }
        let x = b.x + d + px(10.0);
        let max = (r.x + r.w - x - px(12.0)) as f32;
        let down = if m.artist.is_empty() { 29.0 } else { 21.0 };
        let l = self.text.own(&m.title, 15.0 * k, Weight::Medium, max);
        self.text
            .draw(s, &l, x as f32, b.y as f32 + down * k, solid(t.text));
        let l = self.text.own(&m.artist, 13.0 * k, Weight::Regular, max);
        self.text
            .draw(s, &l, x as f32, b.y as f32 + 39.0 * k, solid(t.text_dim));
        let (big, y) = (px(50.0), r.y + r.h - px(14.0) - px(25.0));
        let step = ((r.w - px(28.0) - big) / 2).min(px(64.0));
        for (i, (glyph, what)) in [
            ("skip_previous", "Previous"),
            (if m.playing { "pause" } else { "play_arrow" }, "PlayPause"),
            ("skip_next", "Next"),
        ]
        .into_iter()
        .enumerate()
        {
            let cx = r.x + r.w / 2 + (i as i32 - 1) * step;
            let b = Rect::new(cx - big / 2, y - big / 2, big, big);
            let ink = if i == 1 {
                steel::raised(s, b, big as f32 / 2.0, t, k);
                t.on_primary
            } else {
                t.text
            };
            let g = icons::glyph(glyph, px(26.0), ink);
            s.draw(&g, g.bounds(), cx - g.w / 2, y - g.h / 2, 1.0);
            hits.push((b, Item::Media(what)));
        }
    }

    /// How many notifications there are, and the button that clears them.
    fn shade_title(
        &mut self,
        s: &mut Surface,
        y: i32,
        at: Column,
        shown: usize,
        hits: &mut Vec<(Rect, Item)>,
    ) {
        let (k, t) = (at.k, &self.theme);
        let n = self.shade.notes.len();
        let base = (y + at.px(29.0)) as f32;
        if n == 0 {
            let l = self
                .text
                .line("No notifications", 14.0 * k, Weight::Regular, at.w as f32);
            let x = at.x as f32 + (at.w as f32 - l.width) / 2.0;
            return self.text.draw(s, &l, x, base, solid(t.text_dim));
        }
        let l = self
            .text
            .line("Notifications", 19.0 * k, Weight::Strong, at.w as f32);
        let x = (at.x + at.px(2.0)) as f32;
        self.text.draw(s, &l, x, base, solid(t.text));
        if n > shown {
            let more = format!("{shown} of {n}");
            let m = self
                .text
                .line(&more, 13.0 * k, Weight::Regular, at.w as f32);
            self.text
                .draw(s, &m, x + l.width + 8.0 * k, base, solid(t.text_dim));
        }
        let d = at.px(36.0);
        let r = Rect::new(at.x + at.w - d, y + at.px(5.0), d, d);
        steel::frost(s, r, [d as f32 / 2.0; 4], t, k);
        let g = icons::glyph("close", at.px(18.0), t.text);
        s.draw(
            &g,
            g.bounds(),
            r.x + (d - g.w) / 2,
            r.y + (d - g.h) / 2,
            1.0,
        );
        hits.push((r, Item::Clear));
    }

    /// The picture for a notification: its app's icon, where the app is one of those here.
    pub(super) fn note_face(&mut self, n: &Note, size: i32) -> Surface {
        let from = n.from.strip_prefix("pshell.").unwrap_or(&n.from);
        let id = match from {
            "screenshot" => "gallery",
            "prefs" => "settings",
            "call" => "phone",
            id => id,
        };
        let id = self
            .apps
            .iter()
            .find(|a| a.id == id || !n.app.is_empty() && a.name == n.app)
            .map(|a| a.id.clone());
        if let Some(id) = id {
            return self.face(&id).resized(size, size);
        }
        let mut s = Surface::new(size, size);
        let t = &self.theme;
        let radius = [size as f32 * 0.32; 4];
        steel::plate(
            &mut s,
            Rect::new(0, 0, size, size),
            radius,
            t.container_highest,
            t,
            self.k,
        );
        let g = icons::glyph("notifications", size * 56 / 100, t.text);
        s.draw(&g, g.bounds(), (size - g.w) / 2, (size - g.h) / 2, 1.0);
        s
    }

    /// A notification as a card: its app, what it says, and when it came.
    pub(super) fn note_card(&mut self, s: &mut Surface, r: Rect, n: &Note, body: Option<&str>) {
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let d = px(42.0);
        let f = self.note_face(n, d);
        s.draw(&f, f.bounds(), r.x + px(14.0), r.y + (r.h - d) / 2, 1.0);
        let t = &self.theme;
        let x = r.x + px(14.0) + d + px(12.0);
        let mid = (r.y + r.h / 2) as f32;
        let one = |t: &str| t.replace('\n', " ");
        let when = self.shade.came.get(&n.id).cloned().unwrap_or_default();
        let w = self
            .text
            .line(&when, 12.0 * k, Weight::Regular, r.w as f32 / 3.0);
        let end = (r.x + r.w - px(16.0)) as f32;
        self.text
            .draw(s, &w, end - w.width, mid - 4.5 * k, solid(t.text_dim));
        let title = if n.title.is_empty() || body.is_some() {
            &n.app
        } else {
            &n.title
        };
        let max = end - x as f32 - w.width - 8.0 * k;
        let l = self.text.own(&one(title), 15.0 * k, Weight::Medium, max);
        self.text
            .draw(s, &l, x as f32, mid - 4.0 * k, solid(t.text));
        let body = body.map_or_else(|| one(&n.body), str::to_owned);
        let l = self
            .text
            .line(&body, 13.5 * k, Weight::Regular, end - x as f32);
        self.text
            .draw(s, &l, x as f32, mid + 15.0 * k, solid(t.text_dim));
    }

    /// From one notification to the next.
    pub(super) fn note_step(&self) -> i32 {
        self.px(NOTE) + self.px(8.0)
    }
    pub(super) fn shade_note(&mut self, s: &mut Surface, r: Rect, i: usize) {
        steel::frost(s, r, [round::by(24.0 * self.k); 4], &self.theme, self.k);
        let n = self.shade.notes[i].clone();
        self.note_card(s, r, &n, None);
    }

    /// Draws it again if somebody can see it. Otherwise that waits until it is pulled down.
    pub(super) fn shade_changed(&mut self) {
        if self.shade.open.x > 0.0 {
            self.draw_shade();
        }
    }

    pub fn set_system(&mut self, mut s: System) {
        s.can_sleep |= self.system.can_sleep; // said once, by another service
        s.can_warm |= self.system.can_warm;
        s.can_see |= self.system.can_see;
        s.display = self.system.display.clone();
        if s != self.system {
            // The finger knows better than a report that is already old.
            let held = self.shade.hold;
            let old = std::mem::replace(&mut self.system, s);
            match held {
                Hold::Slide(Item::Light) => self.system.brightness = old.brightness,
                Hold::Slide(_) => self.system.volume = old.volume,
                _ => {}
            }
            if self.front() == Some(settings::PANEL) {
                match self.panel.held {
                    Some((_, _, settings::Control::Brightness)) => {
                        self.system.brightness = old.brightness
                    }
                    Some((_, _, settings::Control::Volume)) => self.system.volume = old.volume,
                    _ => {}
                }
            }
            self.settings_slider(settings::Control::Brightness);
            self.settings_slider(settings::Control::Volume);
            self.shade_changed();
            self.draw_host();
        }
    }

    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn display(&self) -> &Display {
        &self.system.display
    }
    /// What Settings offers for the display, and whether it asks about a new mode.
    pub fn set_display(&mut self, d: Display) {
        if d == self.system.display {
            return;
        }
        self.system.display = d;
        self.draw_host();
        for t in self.desk.own.iter().map(|o| o.win.task).collect::<Vec<_>>() {
            self.in_pane(t, |l| l.draw_host());
        }
    }

    /// A new notification, or a new text for one that is there.
    pub fn note(&mut self, mut n: Note) {
        if self.pane {
            return self.passed.push(pane::Pass::Note(n));
        }
        // Other programs' names are kept, so that Settings can offer to silence them.
        // That of a hidden app says no more than that there is something.
        let from = (self.apps.iter()).find(|a| a.id == n.from || a.name == n.app);
        if from.is_some_and(|a| self.secret(&a.id)) {
            if self.cfg.list("muted").contains(&n.app) {
                return self.actions.push(Action::NoteGone(n.id));
            }
            n = Note {
                app: String::new(),
                from: String::new(),
                title: tongue::say("Notification"),
                body: tongue::say("From a hidden app"),
                ..n
            };
        }
        if !n.app.is_empty()
            && !matches!(n.from.as_str(), "prefs" | "clock" | "call" | "screenshot")
        {
            let mut known = self.cfg.list("notifiers");
            if !known.contains(&n.app) && known.len() < 100 {
                known.push(n.app.clone());
                known.sort();
                self.cfg.all.insert("notifiers".into(), known.into());
                self.actions.push(Action::Save(vec!["notifiers"]));
            }
            if self.cfg.list("muted").contains(&n.app) {
                return self.actions.push(Action::NoteGone(n.id));
            }
        }
        let new = !self
            .shade
            .notes
            .iter()
            .any(|o| (o.id, &o.title, &o.body) == (n.id, &n.title, &n.body));
        let there = self.shade.notes.len();
        self.shade.notes.retain(|o| o.id != n.id);
        let there = self.shade.notes.len() < there;
        if new {
            let now = clock_face(&self.now);
            self.shade.came.insert(n.id, now);
        }
        if new {
            self.announce(&n);
        }
        self.shade.notes.insert(0, n);
        self.shade.notes.truncate(50);
        let notes = &self.shade.notes;
        self.shade
            .came
            .retain(|id, _| notes.iter().any(|n| n.id == *id));
        if !there {
            self.cards_in();
        }
        self.notes_changed();
    }
    /// From one of our own apps.
    pub fn local_note(&mut self, app: &str, from: &str, title: &str, body: &str) {
        // Counts down from the top, clear of the ids other programs get.
        let id = self
            .shade
            .notes
            .iter()
            .map(|n| n.id)
            .filter(|i| *i > u32::MAX / 2 && *i < SCREENSHOT_NOTE)
            .min()
            .unwrap_or(u32::MAX - 1)
            - 1;
        self.note(Note {
            id,
            app: app.into(),
            from: from.into(),
            title: tongue::say(title),
            body: tongue::say(body),
            opens: !from.is_empty(),
            urgent: from == "phone",
        });
    }
    pub fn dismiss_screenshot_popup(&mut self) {
        self.shot_away();
        if self.moves.what == Peek::Note && self.pop.note == SCREENSHOT_NOTE {
            self.pop_gone(SCREENSHOT_NOTE);
            self.moves.peek.jump(0.0);
        }
        self.settle_home();
    }
    /// A picture was saved: tapping what is said about that shows it.
    pub(super) fn picture_kept(&mut self, title: &str, path: std::path::PathBuf) {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let body = name.into_owned();
        self.shade.screenshot = Some(path);
        self.note(Note {
            id: SCREENSHOT_NOTE,
            app: "Screenshots".into(),
            from: "screenshot".into(),
            title: tongue::say(title),
            body,
            opens: true,
            urgent: false,
        });
    }

    pub fn screenshot_finished(&mut self, result: std::io::Result<std::path::PathBuf>) {
        use std::io::ErrorKind;
        let (title, body) = match result {
            Ok(path) => {
                self.shot_kept(&path);
                return self.picture_kept("Screenshot saved", path);
            }
            Err(e) => {
                eprintln!("screenshot: {e}");
                self.shade.screenshot = None;
                self.shot_away();
                let reason = match e.kind() {
                    ErrorKind::PermissionDenied => "The Screenshots folder can't be written to.",
                    ErrorKind::StorageFull => "There is no space left.",
                    _ => "Check that the Pictures folder is writable.",
                };
                ("Couldn't save screenshot", tongue::say(reason))
            }
        };
        self.note(Note {
            id: SCREENSHOT_NOTE,
            app: "Screenshots".into(),
            from: "screenshot".into(),
            title: tongue::say(title),
            body,
            opens: false,
            urgent: false,
        });
    }

    pub fn note_gone(&mut self, id: u32) {
        // The last one leaves to the side, otherwise those below it come up.
        let at = self.shade.notes.iter().position(|n| n.id == id);
        let seen = |i: &usize| {
            self.shade
                .hits
                .iter()
                .any(|h| h.1 == Item::Note(self.shade.notes[*i].id))
        };
        if let Some(i) = at.filter(seen) {
            if i + 1 == self.shade.notes.len() {
                self.cards_leave(i);
            } else {
                self.cards_up(i);
            }
        }
        self.note_out(id);
    }
    fn note_out(&mut self, id: u32) {
        if id == SCREENSHOT_NOTE {
            self.shade.screenshot = None;
        }
        self.pop_gone(id);
        self.shade.notes.retain(|o| o.id != id);
        self.notes_changed();
    }
    fn notes_changed(&mut self) {
        self.shade_changed();
        self.status_changed();
    }

    /// A finger starts to pull it down.
    pub(super) fn pull_shade(&mut self, y: f32) {
        self.close_over();
        self.hide_keys(true);
        self.page.jump(self.page_now() as f32 * self.w as f32);
        if self.sheet.moving() {
            self.sheet.jump(self.sheet.to);
        }
        self.mode = Mode::Shade;
        self.grip = Grip::None;
        self.shade.hold = Hold::Pull;
        if self.shade_split() {
            let left = self.down.0 < self.w as f32 / 2.0;
            self.shade_side(if left { Side::Notes } else { Side::Controls });
        }
        self.draw_shade(); // first: it says how high it is
        self.shade.from = self.shade.open.x - y / self.shade_travel();
        self.actions.push(Action::Change(Change::Refresh));
    }
    fn shade_side(&mut self, side: Side) {
        if self.shade.side != side {
            self.shade.side = side;
            self.shade.quick = None;
            self.shade.soft = None; // it may be somewhere else now
        }
    }
    /// Where its card is while it is open.
    fn shade_seen(&self) -> Rect {
        let mut at = self.shade_at();
        if self.desk.on && self.desk_low() {
            at.y += at.h - self.shade.card.h;
        }
        at
    }
    /// A finger is on something that may be held.
    pub(super) fn shade_pressed(&self) -> bool {
        self.shade.hold == Hold::Press && self.shade.open.x > 0.0
    }
    fn shade_travel(&self) -> f32 {
        (self.shade.card.h.max(1) + self.shade_at().y) as f32
    }

    pub(super) fn shade_touch(&mut self, what: Touch, x: f32, y: f32, t: f64) {
        let at = self.shade_seen();
        let (lx, ly) = (x - at.x as f32, y - at.y as f32);
        match what {
            Touch::Down => {
                self.slip_there();
                if let Some((id, ..)) = self.shade.away.take() {
                    self.send_away(id);
                }
                if self.shade.closes.take().is_some() {
                    self.draw_shade();
                }
                (self.down, self.last) = ((x, y), (x, y));
                self.speed.start(t, x, y);
                self.shade.hold = Hold::Press;
                self.shade.since = t;
                if self.shade.open.moving() {
                    self.shade.open.jump(self.shade.open.x);
                    self.shade.hold = Hold::Pull;
                    self.shade.from = self.shade.open.x - y / self.shade_travel();
                } else if let Some(i) = self.shade_hit(lx, ly) {
                    if let Item::Light | Item::Sound = i {
                        // From where it is, wherever the finger comes down on it.
                        self.shade.hold = Hold::Slide(i);
                        self.shade.slid = match i {
                            Item::Light => self.system.brightness,
                            _ => self.system.volume,
                        }
                        .unwrap_or(0.0);
                    }
                    self.sink(i, lx, ly);
                }
            }
            Touch::Move => {
                self.speed.add(t, x, y);
                let (dx, dy) = (x - self.down.0, y - self.down.1);
                if self.shade.hold == Hold::Press && dx.hypot(dy) > 12.0 * self.k {
                    let hit = self.shade_hit(self.down.0 - at.x as f32, self.down.1 - at.y as f32);
                    self.give_there();
                    self.lift();
                    self.shade.hold = match hit {
                        Some(Item::Note(id)) if dx.abs() > dy.abs() => Hold::Away(id),
                        _ if dx.abs() > dy.abs() && self.shade_split() && !self.desk.on => {
                            Hold::Across
                        }
                        _ => {
                            self.shade.from = self.shade.open.x - y / self.shade_travel();
                            Hold::Pull
                        }
                    };
                }
                match self.shade.hold {
                    Hold::Pull => {
                        let p = (self.shade.from + y / self.shade_travel()).clamp(0.0, 1.0);
                        self.shade.open.jump(p);
                    }
                    Hold::Slide(i) => self.slide(i, y),
                    Hold::Away(id) => self.push_note(id, x - self.down.0),
                    _ => {}
                }
            }
            Touch::Up | Touch::Cancel => {
                if self.shade.hold == Hold::Press {
                    self.give_back();
                }
                self.lift();
                match std::mem::replace(&mut self.shade.hold, Hold::Nothing) {
                    Hold::Pull => {
                        let (_, vy) = if what == Touch::Cancel {
                            (0.0, 0.0)
                        } else {
                            self.speed.get(t)
                        };
                        let open = if vy.abs() > 450.0 * self.k {
                            vy > 0.0
                        } else {
                            self.shade.open.x > 0.5
                        };
                        self.shade
                            .open
                            .go(open as u8 as f32, vy / self.shade_travel());
                    }
                    // To the other half, which lies beside it.
                    Hold::Across if what == Touch::Up => {
                        let (by, vx) = (x - self.down.0, self.speed.get(t).0);
                        let flung = vx.abs() > 500.0 * self.k && vx * by > 0.0;
                        let to = if by > 0.0 {
                            Side::Notes
                        } else {
                            Side::Controls
                        };
                        if (flung || by.abs() > 60.0 * self.k) && to != self.shade.side {
                            self.shade_side(to);
                            self.draw_shade();
                        }
                    }
                    Hold::Away(id) => {
                        let (by, vx) = (x - self.down.0, self.speed.get(t).0);
                        let flung = vx.abs() > 500.0 * self.k && vx * by > 0.0;
                        if what == Touch::Up && (flung || by.abs() > 80.0 * self.k) {
                            // The rest of the way by itself.
                            let v = vx.abs().max(1600.0 * self.k) * by.signum();
                            self.shade.away = Some((id, by, v));
                        } else {
                            self.draw_shade();
                        }
                    }
                    Hold::Press if what == Touch::Up => match self.shade_hit(lx, ly) {
                        Some(i) => self.press(i),
                        None if self.shade.quick.is_some() => self.quick_shut(),
                        None if self.shade_all() || !self.shade.card.has(lx, ly) => {
                            self.shade.open.go(0.0, 0.0)
                        }
                        None => {}
                    },
                    _ => {}
                }
            }
        }
    }

    /// `by` is -1 or 1 when a volume button goes down, and 0 when it is let go.
    pub fn volume_button(&mut self, by: i32, t: f64) {
        self.clock = t;
        self.shade.held = by;
        if by == -1 {
            let power = self
                .lock
                .held
                .is_some_and(|h| t - h < super::locker::TOGETHER);
            self.shade.quieter = Some((t, self.system.volume.filter(|_| !power)));
            if power {
                return self.shot_by_buttons();
            }
        }
        if by != 0 {
            self.louder(by);
            self.shade.again = t + 0.45;
        }
    }

    /// As it was, and its bar is gone at once: it must not be in the picture.
    pub(super) fn volume_was(&mut self, v: f32) {
        self.system.volume = Some(v);
        self.settings_slider(settings::Control::Volume);
        self.actions.push(Action::Change(Change::Volume(v)));
        self.shade.level_until = 0.0;
        self.moves.peek.jump(0.0);
        self.shade_changed();
    }

    /// The arrow that follows a finger from the edge. Lit, it goes back.
    pub(super) fn back_shows(&mut self, right: bool, y: f32, pulled: f32) {
        let busy = self.moves.peek.x > 0.0 && self.moves.what != Peek::Back;
        if busy || pulled <= 0.0 && self.moves.edge.is_none() {
            return;
        }
        let ready = pulled > super::window::BACK * self.k;
        if self
            .moves
            .edge
            .is_none_or(|e| !e.held || (e.right, e.ready) != (right, ready))
        {
            let (d, m) = (self.px(44.0), self.px(8.0));
            let mut s = Surface::new(d + 2 * m, d + 2 * m);
            let r = Rect::new(m, m, d, d);
            let round = d as f32 / 2.0;
            s.soft_shadow(r, round, 7.0 * self.k, self.px(2.0), 0.3);
            let ink = if ready {
                steel::raised(&mut s, r, round, &self.theme, self.k);
                self.theme.on_primary
            } else {
                steel::groove(&mut s, r, round, &self.theme, self.k);
                self.theme.text
            };
            let g = icons::glyph("arrow_back", self.px(24.0), ink);
            s.draw(&g, g.bounds(), m + (d - g.w) / 2, m + (d - g.h) / 2, 1.0);
            self.layers[Id::Level as usize].set(s);
        }
        self.moves.edge = Some(moves::Edge {
            right,
            y,
            ready,
            held: true,
        });
        (self.moves.what, self.moves.push) = (Peek::Back, (0.0, 0.0));
        // Slower and slower, like something that is stretched.
        let far = (pulled / (BACK_FAR * self.k)).max(0.0);
        self.moves.peek.jump((1.0 - (-1.6 * far).exp()).max(0.001));
        self.shade_changed();
    }
    pub(super) fn back_lets_go(&mut self) {
        if let Some(e) = &mut self.moves.edge {
            e.held = false;
        }
    }

    fn louder(&mut self, by: i32) {
        let Some(old) = self.system.volume else {
            return;
        };
        // Fifteen steps, as on Android.
        let v = (((old * 15.0).round() + by as f32) / 15.0).clamp(0.0, 1.0);
        self.system.volume = Some(v);
        self.settings_slider(settings::Control::Volume);
        self.actions.push(Action::Change(Change::Volume(v)));
        self.shade.level_until = self.clock + 1.6;
        self.pop.until = 0.0;
        self.peeks(Peek::Level);
        self.sound("audio-volume-change");
        // Upright, beside the buttons, as thick as a thumb.
        let (w, h, m) = (self.px(56.0), self.px(200.0), self.px(10.0));
        let mut s = Surface::new(w + 2 * m, h + 2 * m);
        let r = Rect::new(m, m, w, h);
        let radius = round::by(24.0 * self.k).min(w as f32 / 2.0);
        s.soft_shadow(r, radius, 9.0 * self.k, self.px(2.0), 0.34);
        steel::groove(&mut s, r, radius, &self.theme, self.k);
        steel::filled(&mut s, r, radius, v, &self.theme, self.k);
        let size = self.px(24.0);
        let y = r.y + h - size - self.px(16.0);
        let covered = (h as f32 * v) as i32 > r.y + h - y - size / 2;
        let g = icons::glyph(
            match v {
                v if v <= 0.0 => "volume_off",
                v if v < 0.5 => "volume_down",
                _ => "volume_up",
            },
            size,
            if covered {
                self.theme.on_primary
            } else {
                self.theme.text
            },
        );
        s.draw(&g, g.bounds(), r.x + (w - size) / 2, y, 1.0);
        let l = self.text.line(
            &format!("{}", (v * 100.0).round()),
            13.0 * self.k,
            Weight::Medium,
            w as f32,
        );
        let covered = v > 0.9;
        let ink = if covered {
            self.theme.on_primary
        } else {
            self.theme.text_dim
        };
        self.text.draw(
            &mut s,
            &l,
            r.x as f32 + (w as f32 - l.width) / 2.0,
            r.y as f32 + 25.0 * self.k,
            solid(ink),
        );
        self.layers[Id::Level as usize].set(s);
        self.shade_changed();
    }

    /// True while a volume button is held or its bar is still shown.
    /// The small layer shows something: it comes in, unless the same kind of thing is there already.
    pub(super) fn peeks(&mut self, what: Peek) {
        let from = if self.moves.what == what {
            self.moves.peek.x
        } else {
            0.0
        };
        (self.moves.what, self.moves.push) = (what, (0.0, 0.0));
        self.moves.edge = None;
        self.moves.peek = Spring::new(from, 18.0, 0.004).bouncy(0.78);
        self.moves.peek.go(1.0, 0.0);
    }

    pub(super) fn level_tick(&mut self) -> bool {
        if self.shade.held != 0 && self.clock >= self.shade.again {
            self.shade.again = self.clock + 0.09;
            self.louder(self.shade.held);
        }
        let there = match self.moves.what {
            Peek::Note => self.pop.until > self.clock,
            Peek::Level => self.shade.level_until > self.clock,
            Peek::Charge => self.charge_tick(),
            Peek::Back => self.moves.edge.is_some_and(|e| e.held),
        };
        if !there && self.moves.peek.to > 0.0 {
            // Away as fast as it came, without swinging.
            self.moves.peek = Spring::new(self.moves.peek.x, 18.0, 0.004);
            self.moves.peek.go(0.0, 0.0);
        }
        there
    }

    pub(super) fn level_put(&self) -> Option<Put> {
        let (b, k) = (self.layers[Id::Level as usize].s.bounds(), self.k);
        let p = self.moves.peek.x;
        if p <= 0.0 || self.shade.open.x > 0.0 || self.lock.on && self.moves.what == Peek::Note {
            return None;
        }
        let all = Rect::new(0, 0, self.w, self.h);
        if self.moves.what == Peek::Back {
            let e = self.moves.edge?;
            let out = (b.w as f32 + 8.0 * k) * p;
            let x = if e.right {
                self.w as f32 - out
            } else {
                out - b.w as f32
            };
            let y = (e.y as i32 - b.h / 2).clamp(0, (self.h - b.h).max(0));
            return moves::seen(Id::Level, b, x.round() as i32, y, all);
        }
        if self.moves.what != Peek::Level {
            // From above, and wherever a finger pushes it.
            let to = (self.d.status as f32 + (4.0 - pop::RIM) * k) * p - b.h as f32 * (1.0 - p);
            let (dx, dy) = self.moves.push;
            let x = (self.w - b.w) / 2 + dx.round() as i32;
            return moves::seen(Id::Level, b, x, (to + dy).round() as i32, all);
        }
        // Beside the buttons, from the edge.
        let x = self.w as f32 - (b.w as f32 + 4.0 * k) * p;
        let y = (self.h / 4).min(self.h - b.h).max(0);
        moves::seen(Id::Level, b, x.round() as i32, y, all)
    }

    fn shade_hit(&self, x: f32, y: f32) -> Option<Item> {
        self.shade.hits.iter().find(|h| h.0.has(x, y)).map(|h| h.1)
    }

    /// A finger moves a slider: as far as it goes itself, and up is more.
    fn slide(&mut self, i: Item, y: f32) {
        let Some(&(r, _)) = self.shade.hits.iter().find(|h| h.1 == i) else {
            return;
        };
        let least = if i == Item::Light { 0.02 } else { 0.0 };
        let v = (self.shade.slid + (self.down.1 - y) / r.h as f32).clamp(least, 1.0);
        let (old, change, control) = match i {
            Item::Light => (
                &mut self.system.brightness,
                Change::Brightness(v),
                settings::Control::Brightness,
            ),
            _ => (
                &mut self.system.volume,
                Change::Volume(v),
                settings::Control::Volume,
            ),
        };
        if old.is_some_and(|o| (o - v).abs() < 0.005) {
            return;
        }
        *old = Some(v);
        self.settings_slider(control);
        self.actions.push(Action::Change(change));
        self.lift();
        let mut s = std::mem::take(&mut self.layers[Id::Shade as usize].s);
        self.shade_wipe(&mut s, r);
        self.shade_slider(&mut s, r, i, v);
        self.layers[Id::Shade as usize].s = s;
        self.drew(Id::Shade, r);
    }

    /// Puts back what a piece of the shade lies on.
    pub(super) fn shade_wipe(&self, s: &mut Surface, r: Rect) {
        match &self.shade.soft {
            Some(b) => s.draw(b, r, r.x, r.y, 1.0),
            None => s.clear(r, solid(self.theme.surface)),
        }
    }

    /// What a finger is on gives way a little.
    fn sink(&mut self, i: Item, x: f32, y: f32) {
        self.lift();
        let Some(&(r, _)) = self.shade.hits.iter().find(|h| h.1 == i && h.0.has(x, y)) else {
            return;
        };
        if matches!(i, Item::QuickCard | Item::QuickShut) && r.w > self.px(200.0) {
            return;
        }
        if self.give_in(i, r) {
            return;
        }
        let mut s = std::mem::take(&mut self.layers[Id::Shade as usize].s);
        let mut was = Surface::new(r.w, r.h);
        was.draw(&s, r, 0, 0, 1.0);
        if self.shade.quick.is_some() {
            // There is a card below it, not the wallpaper.
            let ink = if self.theme.dark { 0xffffff } else { 0 };
            s.sheen(
                r,
                round::by(18.0 * self.k).min(r.h as f32 / 2.0),
                color(ink, 0.12),
            );
            self.layers[Id::Shade as usize].s = s;
            self.shade.lit = Some((r, was));
            return self.drew(Id::Shade, r);
        }
        self.shade_wipe(&mut s, r);
        let by = self.px(3.0).min(r.w / 12).max(1);
        let small = was.resized(r.w - 2 * by, r.h - 2 * by);
        s.draw(&small, small.bounds(), r.x + by, r.y + by, 1.0);
        self.layers[Id::Shade as usize].s = s;
        self.shade.lit = Some((r, was));
        self.drew(Id::Shade, r);
    }
    fn lift(&mut self) {
        if let Some((r, was)) = self.shade.lit.take() {
            self.layers[Id::Shade as usize]
                .s
                .draw(&was, was.bounds(), r.x, r.y, 1.0);
            self.drew(Id::Shade, r);
        }
    }

    /// A notification follows the finger that pushes it out.
    fn push_note(&mut self, id: u32, by: f32) {
        let Some(&(r, _)) = self.shade.hits.iter().find(|h| h.1 == Item::Note(id)) else {
            return;
        };
        let Some(i) = self.shade.notes.iter().position(|n| n.id == id) else {
            return;
        };
        let all = Rect::new(0, r.y, self.shade.card.w, r.h);
        let mut card = Surface::new(r.w, r.h);
        self.shade_note(&mut card, Rect::new(0, 0, r.w, r.h), i);
        let mut s = std::mem::take(&mut self.layers[Id::Shade as usize].s);
        self.shade_wipe(&mut s, all);
        let fade = 1.0 - (by.abs() / self.w as f32).clamp(0.0, 0.8);
        s.draw(&card, card.bounds(), r.x + by as i32, r.y, fade);
        self.layers[Id::Shade as usize].s = s;
        self.drew(Id::Shade, all);
    }

    /// It is out of sight: those below it come up.
    fn send_away(&mut self, id: u32) {
        let place = |s: &Shade, id: u32| {
            let hit = s.hits.iter().find(|h| h.1 == Item::Note(id));
            hit.map(|h| h.0)
        };
        let below = self.shade.notes.iter().skip_while(|n| n.id != id).skip(1);
        let last = below.filter_map(|n| place(&self.shade, n.id)).last();
        let here = place(&self.shade, id);
        self.actions.push(Action::NoteGone(id));
        let rest = here.zip(last).map(|(r, last)| {
            let step = r.h + self.px(8.0);
            let from = Rect::new(r.x, r.y + step, r.w, last.y + last.h - r.y - step);
            let mut s = Surface::new(from.w, from.h);
            s.draw(&self.layers[Id::Shade as usize].s, from, 0, 0, 1.0);
            let mut up = Spring::new(step as f32, 18.0, 0.5);
            up.go(0.0, 0.0);
            (s, r, up)
        });
        self.note_out(id);
        self.shade.closes = rest;
    }
    /// What moves inside it by itself.
    pub(super) fn shade_tick(&mut self, dt: f32) -> bool {
        if self.shade.shoot && self.shade.open.x == 0.0 && !self.shade.open.moving() {
            self.shade.shoot = false;
            self.request_screenshot();
        }
        if self.shade.hold == Hold::Press && self.clock - self.shade.since > HOLD {
            let at = self.shade_seen();
            let (x, y) = (self.down.0 - at.x as f32, self.down.1 - at.y as f32);
            if self.shade.quick.is_none()
                && let Some(i) = self.shade_hit(x, y)
                && i.holds()
            {
                self.give_there();
                self.lift();
                self.shade.hold = Hold::Nothing;
                self.tile_held(i);
            }
        }
        let slips = self.slip_tick(dt) | self.give_tick(dt);
        if self.shade.open.x == 0.0 {
            if !self.shade.open.moving() {
                self.quick_shut();
            }
            if let Some((id, ..)) = self.shade.away.take() {
                self.send_away(id);
            }
            self.shade.closes = None;
            return false;
        }
        let part = dt / crate::draw::motion::scale().max(0.01);
        if let Some((id, by, v)) = self.shade.away {
            let by = by + v * part;
            if by.abs() < self.w as f32 {
                self.shade.away = Some((id, by, v * (1.0 + 3.0 * part)));
                self.push_note(id, by);
            } else {
                self.shade.away = None;
                self.send_away(id);
            }
            return true;
        }
        let Some((rest, r, mut up)) = self.shade.closes.take() else {
            return slips;
        };
        up.step(dt);
        if !up.moving() {
            self.draw_shade();
            return true;
        }
        let all = Rect::new(r.x, r.y, r.w, rest.h + r.h + self.px(8.0));
        let mut s = std::mem::take(&mut self.layers[Id::Shade as usize].s);
        self.shade_wipe(&mut s, all);
        s.draw(&rest, rest.bounds(), r.x, r.y + up.x.round() as i32, 1.0);
        self.layers[Id::Shade as usize].s = s;
        self.drew(Id::Shade, all);
        self.shade.closes = Some((rest, r, up));
        true
    }

    fn press(&mut self, i: Item) {
        let mut flip = |v: fn(&mut System) -> &mut Option<bool>, c: fn(bool) -> Change| {
            let s = v(&mut self.system);
            if let Some(on) = *s {
                *s = Some(!on);
                self.actions.push(Action::Change(c(!on)));
            }
        };
        match i {
            Item::Wifi => flip(|s| &mut s.wifi, Change::Wifi),
            Item::Bluetooth => flip(|s| &mut s.bluetooth, Change::Bluetooth),
            Item::Airplane => flip(|s| &mut s.airplane, Change::Airplane),
            Item::Torch => flip(|s| &mut s.torch, Change::Torch),
            Item::Media(what) => self.actions.push(Action::Play(what)),
            Item::Dnd => {
                let on = self.cfg.on("dnd");
                self.cfg.all.insert("dnd".into(), (!on).into());
                self.actions.push(Action::Save(vec!["dnd"]));
            }
            Item::Rotate => {
                let on = self.cfg.on("autoRotate");
                self.cfg.all.insert("autoRotate".into(), (!on).into());
                self.actions
                    .push(Action::Save(vec!["autoRotate", "turned"]));
            }
            Item::Dark | Item::Themed => {
                let k = if i == Item::Dark {
                    "dark"
                } else {
                    "themedIcons"
                };
                let on = self.cfg.on(k);
                self.cfg.all.insert(k.into(), (!on).into());
                self.actions.push(Action::Save(vec![k]));
                self.reload();
            }
            Item::Awake | Item::Desktop | Item::Night => {
                let k = match i {
                    Item::Awake => "awake",
                    Item::Night => "nightLight",
                    _ => "desktop",
                };
                let on = self.cfg.on(k);
                self.cfg.all.insert(k.into(), (!on).into());
                self.actions.push(Action::Save(vec![k]));
            }
            Item::Shot => {
                // Of what is below, once this is out of the way.
                self.shade.shoot = true;
                return self.shade.open.go(0.0, 0.0);
            }
            Item::Tray => return self.tile_held(i),
            Item::Lock => return self.lock_now(),
            Item::Power => return self.open_menu(),
            Item::Edit => return self.settings_shortcut("QuickSettings"),
            Item::Settings => {
                let at = self.shade_at();
                return self.launch_from("settings", Rect::new(at.x + at.w - 40, at.y + 30, 1, 1));
            }
            Item::Clear => {
                self.shade.screenshot = None;
                self.cards_leave(0);
                for n in std::mem::take(&mut self.shade.notes) {
                    self.actions.push(Action::NoteGone(n.id));
                }
                return self.notes_changed();
            }
            Item::Note(id) => return self.open_note(id),
            Item::Light | Item::Sound | Item::QuickCard => {}
            i => return self.quick_press(i),
        }
        self.shade_changed();
    }

    pub(super) fn open_note(&mut self, id: u32) {
        let Some(n) = self.shade.notes.iter().find(|n| n.id == id).cloned() else {
            return;
        };
        if id == SCREENSHOT_NOTE {
            let path = self.shade.screenshot.take();
            self.note_gone(id);
            if let Some(path) = path {
                self.shade.open.go(0.0, 0.0);
                self.show("gallery", &path.to_string_lossy());
            }
            return;
        }
        self.note_gone(id);
        if n.opens {
            self.actions.push(Action::NoteOpen(id));
        }
        self.actions.push(Action::NoteGone(id));
        let from = crate::apps::terminal::id(&n.from);
        let app = self
            .apps
            .iter()
            .find(|a| a.id == from || Some(a.id.as_str()) == from.strip_prefix("pshell."));
        match app {
            Some(a) if self.front() != Some(&a.id) => {
                self.launch_from(&a.id.clone(), self.shade_at());
            }
            _ => {
                self.shade.open.go(0.0, 0.0);
                self.shade_changed();
            }
        }
    }

    pub(super) fn shade_put(&self) -> Option<Put> {
        let (at, c) = (self.shade_at(), self.shade.card);
        let on = Rect::new(0, 0, self.w, self.h);
        if self.desk.on {
            if self.shade.open.x <= 0.0 {
                return None;
            }
            // Out from under the bar it belongs to.
            let gone = (1.0 - self.shade.open.x.clamp(0.0, 1.0)) * c.h as f32;
            let from = Rect::new(0, 0, at.w, c.h);
            let edge = Rect::new(0, self.desk_top(), self.w, self.dock_y() - self.desk_top());
            let y = if self.desk_low() {
                at.y + at.h - c.h + gone as i32
            } else {
                at.y - gone as i32
            };
            return super::moves::seen(Id::Shade, from, at.x, y, edge.clip(&on));
        }
        let y = (at.y as f32 - (1.0 - self.shade.open.x.clamp(0.0, 1.0)) * self.shade_travel())
            .round() as i32;
        let to = Rect::new(at.x, y, at.w, c.h).clip(&on);
        (self.shade.open.x > 0.0 && !to.empty()).then_some(Put {
            id: Id::Shade,
            from: Rect::new(0, to.y - y, to.w, to.h),
            to,
        })
    }
}

pub(super) use pshell_kit::pen::slider;
