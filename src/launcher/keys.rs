// SPDX-License-Identifier: AGPL-3.0-or-later
//! The on-screen keyboard.

use super::*;
use crate::services::boards::Board;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Key {
    Char(char),
    Back,
    Enter,
    Shift,
    Symbols,
    Hide,
    /// To the page of emoji.
    Emoji,
    /// One kind of emoji.
    Kind(u8),
    /// Any other key, by the kernel's code, and which of Shift, Ctrl and Alt go with it.
    Code(u16, u8),
    /// Ctrl or Alt, for the next key.
    Mod(u8),
    /// One of the words above the letters.
    Offer(u8),
}
/// The row above the letters, for terminals and whoever wants it.
const MORE: [(Key, &str, &str); 8] = [
    (Key::Code(1, 0), "Esc", ""),
    (Key::Code(15, 0), "Tab", ""),
    (Key::Mod(super::typing::CTRL), "Ctrl", ""),
    (Key::Mod(super::typing::ALT), "Alt", ""),
    (Key::Code(105, 0), "", "arrow_back"),
    (Key::Code(108, 0), "", "down"),
    (Key::Code(103, 0), "", "up"),
    (Key::Code(106, 0), "", "arrow_forward"),
];

/// The kernel's codes of the keys that write something, on an American keyboard.
const ROWS: [(u16, &str, &str); 4] = [
    (2, "1234567890-=", "!@#$%^&*()_+"),
    (16, "qwertyuiop[]", "QWERTYUIOP{}"),
    (30, "asdfghjkl;'`", "ASDFGHJKL:\"~"),
    (43, "\\zxcvbnm,./", "|ZXCVBNM<>?"),
];
/// The key for a letter, and whether it needs Shift.
pub fn key_for(c: char) -> Option<(u32, bool)> {
    let find = |(from, plain, shifted): (u16, &str, &str)| {
        [(plain, false), (shifted, true)]
            .into_iter()
            .find_map(|(row, shift)| Some(((from as usize + row.find(c)?) as u32, shift)))
    };
    if c == ' ' {
        Some((57, false))
    } else {
        ROWS.into_iter().find_map(find)
    }
}
fn char_for(code: u16, shift: bool) -> Option<char> {
    let find = |(from, plain, shifted): (u16, &str, &str)| {
        if shift { shifted } else { plain }
            .chars()
            .nth(code.checked_sub(from)? as usize)
    };
    if code == 57 {
        Some(' ')
    } else {
        ROWS.into_iter().find_map(find)
    }
}

/// Who gets what is typed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typing {
    Nobody,
    Settings,
    Search,
    App,
    /// One of the shell's own apps.
    Native,
    /// The password on the lock screen.
    Lock,
}

pub struct Keys {
    /// How many pixels of it are on the screen.
    pub up: Spring,
    pub to: Typing,
    /// Pulled up by hand, which counts more than the setting.
    by_hand: bool,
    pub(super) list: Vec<(Rect, Key)>,
    pub(super) shift: u8, // 1: for one letter, 2: until pressed again
    shift_at: f64,
    page: usize,
    /// Shift and Caps Lock of a real keyboard.
    pub(super) hard: (bool, bool),
    /// Its layout, and what the key that just went down wrote.
    pub board: Board,
    /// The key with the logo is down, and nothing was pressed with it.
    logo: (bool, bool),
    wrote: Option<char>,
    down: Vec<(i32, usize, f64)>, // finger, key, when it does its thing again
    /// A number pad instead of letters, for a PIN.
    pub digits: bool,
    /// Which kind of emoji the emoji page shows.
    kind: usize,
    /// A letter held down that has others behind it: finger, key, and when they show.
    pub(super) held: Option<(i32, usize, f64)>,
    /// Those others, showing: which key, the letters, where each is, and the one chosen.
    pub(super) alts: Option<(usize, Vec<char>, Vec<Rect>, usize)>,
    /// How wide a letter is.
    pub(super) unit: f32,
    pub(super) more: super::typing::More,
}

impl Keys {
    pub fn new() -> Keys {
        Keys {
            up: Spring::new(0.0, 22.0, 0.5),
            to: Typing::Nobody,
            by_hand: false,
            list: vec![],
            shift: 0,
            shift_at: -1.0,
            page: 0,
            hard: (false, false),
            board: Board::default(),
            logo: (false, false),
            wrote: None,
            down: vec![],
            digits: false,
            kind: 0,
            held: None,
            alts: None,
            unit: 1.0,
            more: Default::default(),
        }
    }
    /// One finger, on a letter.
    pub(super) fn letters_only(&self) -> bool {
        let letter =
            |i: usize| matches!(self.list[i].1, Key::Char(c) if crate::services::words::letter(c));
        self.page == 0 && self.alts.is_none() && self.down.len() == 1 && letter(self.down[0].1)
    }
    /// What they touch isn't typed.
    pub(super) fn forget_fingers(&mut self) {
        self.down.clear();
        self.held = None;
    }
}

/// The accented letters behind a letter that is held. Keys of the top row also have their number.
fn others(c: char) -> &'static str {
    match c {
        'e' => "éèêëē",
        'y' => "ýÿ",
        'u' => "úùûüū",
        'i' => "íìîïī",
        'o' => "óòôöõøœ",
        'a' => "áàâäãåæā",
        's' => "ßśš",
        'd' => "ð",
        'g' => "ğ",
        'l' => "ł",
        'z' => "žźż",
        'c' => "çćč",
        'n' => "ñń",
        _ => "",
    }
}

/// The emoji page: faces, hands, hearts and a few things, as the keyboards of phones start with.
/// Kinds of emoji, three rows each: faces, hands and people, animals and plants, food, things to do and have,
/// and hearts and signs. The bottom row chooses between them by their first.
const EMOJI: [[&str; 3]; 6] = [
    ["😀😃😄😁😆😅😂🤣", "😊😇🙂😉😌😍🥰😘", "😎🤔🤨😐😴😢😭😡"],
    ["👍👎👌🤞🤟🤘👏🙌", "👋🤚🖐🙏💪🤝👀🧠", "👶🧒👦👧🧑👨👩🧓"],
    ["🐶🐱🐭🐹🐰🦊🐻🐼", "🐨🐯🦁🐮🐷🐸🐵🐔", "🌸🌹🌻🌲🍀🍁🌈🌙"],
    ["🍏🍎🍐🍊🍋🍌🍉🍇", "🍓🍒🍑🥭🍍🥥🥝🍅", "🍕🍔🍟🌭🍿🍩🍪🎂"],
    ["🏀🏈🎾🏐🎱🏓🎮🎲", "🎉🎁🎈🎄🎃🎵🎸📷", "💡📱💻📚🔑🚗🚲🏠"],
    ["💙💚💛🧡💜🖤🤍💔", "💯🔥💥💫💤💢💬💭", "🆗🆒🆕🆙🔴🟢🔵🟣"],
];

/// The letters of each layout, by the name Settings stores.
fn letters(layout: &str) -> [&'static str; 3] {
    match layout {
        "qwertz" => ["qwertzuiop", "asdfghjkl", "yxcvbnm"],
        "azerty" => ["azertyuiop", "qsdfghjklm", "wxcvbn'"],
        _ => ["qwertyuiop", "asdfghjkl", "zxcvbnm"],
    }
}

/// A quarter to the right.
fn turned(s: &Surface) -> Surface {
    let mut out = Surface::new(s.h, s.w);
    for y in 0..s.h {
        for x in 0..s.w {
            out.px[(x * s.h + s.h - 1 - y) as usize] = s.at(x, y);
        }
    }
    out
}

const PAGES: [[&str; 3]; 3] = [
    ["qwertyuiop", "asdfghjkl", "zxcvbnm"],
    ["1234567890", "@#$%&-+()", "*\"':;!?"],
    ["~`|<>[]{}^", "€£¥°§_=/\\", "«»¿¡…–•"],
];

impl Launcher {
    fn key_row(&self) -> i32 {
        let factor = self.cfg.all["kbdHeight"]
            .as_f64()
            .unwrap_or(1.)
            .clamp(0.8, 1.3) as f32;
        let (words, more) = self.above_letters();
        let room = self.h - self.d.status - self.nav() - self.px(132.) - words - more;
        self.px(56. * factor).min((room / 4).max(self.px(30.)))
    }

    pub(super) fn keys_height(&self) -> i32 {
        if self.pane {
            return 0; // the desktop has one for all of them
        }
        let (words, more) = self.above_letters();
        4 * self.key_row() + words + more + self.px(8.0) + self.nav()
    }

    /// For a field of a window that only takes numbers.
    pub(super) fn desk_keys_again(&mut self) {
        self.draw_keys();
    }
    /// Draws all keys: when it comes up and when they change.
    pub(super) fn draw_keys(&mut self) {
        if self.pane {
            return;
        }
        let (w, h, row) = (self.w, self.keys_height(), self.key_row());
        let digits = self.keys.digits;
        // A number pad is no wider than a phone.
        let side = if digits {
            (w - self.px(420.0)).max(0) / 2 + self.px(4.0)
        } else {
            self.px(4.0)
        };
        let unit = (w - 2 * side) as f32 / 10.0;
        self.keys.unit = unit;
        self.keys.list.clear();
        let (words, more) = self.above_letters();
        self.keys.more.shape = (words > 0, more > 0);
        let third = (w - 2 * side) / 3;
        for slot in 0..if words > 0 { 3 } else { 0 } {
            // The likeliest is in the middle.
            let at = [1, 0, 2][slot as usize];
            let r = Rect::new(side + at * third, 0, third, words);
            self.keys.list.push((r, Key::Offer(slot)));
        }
        let one = (w - 2 * side) / MORE.len() as i32;
        for (i, k) in MORE.iter().enumerate().filter(|_| more > 0) {
            let r = Rect::new(side + i as i32 * one, words, one, more);
            self.keys.list.push((r, k.0));
        }
        let top = self.k.round() as i32 * 6 + words + more;
        let mut put = |line: i32, at: &mut f32, wide: f32, k: Key| {
            let x = side + (*at * unit) as i32;
            *at += wide;
            self.keys.list.push((
                Rect::new(x, top + line * row, side + (*at * unit) as i32 - x, row),
                k,
            ));
        };
        if digits {
            for (i, l) in ["123", "456", "789"].iter().enumerate() {
                let mut at = 0.0;
                for c in l.chars() {
                    put(i as i32, &mut at, 2.5, Key::Char(c));
                }
                if i == 0 {
                    put(0, &mut at, 2.5, Key::Back);
                }
            }
            put(3, &mut 0.0, 2.5, Key::Hide);
            put(3, &mut 2.5, 2.5, Key::Char('0'));
            put(3, &mut 7.5, 2.5, Key::Enter);
        }
        let emoji = !digits && self.keys.page == 3;
        let kind = self.keys.kind.min(EMOJI.len() - 1);
        let abc = letters(&self.cfg.str("kbdLayout"));
        if emoji {
            for (i, l) in EMOJI[kind].iter().enumerate() {
                let mut at = 0.0;
                for c in l.chars() {
                    put(i as i32, &mut at, 1.25, Key::Char(c));
                }
            }
            let mut at = 0.0;
            put(3, &mut at, 1.5, Key::Symbols);
            for k in 0..EMOJI.len() {
                put(3, &mut at, 1.0, Key::Kind(k as u8));
            }
            put(3, &mut at, 2.5, Key::Back);
        }
        let faces = self.text.has_emoji();
        let rows = if self.keys.page == 0 {
            abc
        } else {
            PAGES[self.keys.page.min(2)]
        };
        for (i, l) in rows.iter().enumerate().filter(|_| !digits && !emoji) {
            // Rows of ten fill the width; shorter ones sit in the middle, the last between Shift and Back.
            let n = l.chars().count() as f32;
            let mut at = if i == 2 {
                1.5 + (7.0 - n) / 2.0
            } else {
                (10.0 - n) / 2.0
            };
            if i == 2 {
                put(2, &mut 0.0, 1.5, Key::Shift);
            }
            for c in l.chars() {
                put(i as i32, &mut at, 1.0, Key::Char(c));
            }
            if i == 2 {
                put(2, &mut at, 1.5, Key::Back);
            }
        }
        let mut at = 0.0;
        for (wide, k) in if digits || emoji {
            vec![]
        } else if faces {
            // Room for the emoji key: a shorter space bar.
            vec![
                (1.5, Key::Symbols),
                (1.0, Key::Emoji),
                (1.0, Key::Hide),
                (1.0, Key::Char(',')),
                (3.0, Key::Char(' ')),
                (1.0, Key::Char('.')),
                (1.5, Key::Enter),
            ]
        } else {
            vec![
                (1.5, Key::Symbols),
                (1.0, Key::Hide),
                (1.0, Key::Char(',')),
                (4.0, Key::Char(' ')),
                (1.0, Key::Char('.')),
                (1.5, Key::Enter),
            ]
        } {
            put(3, &mut at, wide, k);
        }
        let back = 0xff00_0000 | self.theme.surface;
        if !self.blurs() {
            self.keys_back = None;
        } else if self.keys_back.as_ref().is_none_or(|f| (f.w, f.h) != (w, h)) {
            self.keys_back = Some(self.frost(h));
        }
        let l = &mut self.layers[Id::Keys as usize];
        if (l.s.w, l.s.h) != (w, h) {
            l.s = Surface::new(w, h);
        }
        let all = Rect::new(0, 0, w, h);
        match &self.keys_back {
            Some(f) => l.s.draw(f, all, 0, 0, 1.0),
            None => l.s.clear(all, back),
        }
        for i in 0..self.keys.list.len() {
            self.draw_key(i, false);
        }
        self.draw_strip(Id::Keys, h - self.nav(), 0xff00_0000 | self.theme.text);
        self.drew(Id::Keys, Rect::new(0, 0, w, h));
    }

    pub(super) fn draw_key(&mut self, i: usize, pressed: bool) {
        let Some(&(all, key)) = self.keys.list.get(i) else {
            return;
        };
        if let Key::Offer(slot) = key {
            return self.draw_offer(all, slot, pressed);
        }
        let (gx, gy) = (self.px(3.0), self.px(4.0));
        let r = Rect::new(all.x + gx, all.y + gy, all.w - 2 * gx, all.h - 2 * gy);
        let t = self.theme.clone();
        let plain = matches!(key, Key::Char(_));
        let lit = key == Key::Shift && self.keys.shift > 0 && self.keys.page == 0
            || matches!(key, Key::Mod(m) if self.keys.more.mods & m != 0);
        // Letters are a little brighter than the keys beside them, and what is on is bright steel.
        let bright = key == Key::Enter || lit || pressed && plain;
        let bare = plain && !pressed && !self.cfg.on("kbdBorders");
        let ink = if bright { t.on_primary } else { t.text };
        let under = 0xff00_0000 | t.surface;
        let drop = self.px(1.2).max(1);
        let (word, glyph) = match key {
            Key::Char(' ') => (String::new(), ""),
            Key::Char(c) => (self.cased(c).to_string(), ""),
            Key::Symbols => (if self.keys.page == 0 { "?123" } else { "ABC" }.into(), ""),
            Key::Shift if self.keys.page == 0 => (
                String::new(),
                if self.keys.shift == 2 {
                    "keyboard_capslock"
                } else {
                    "shift"
                },
            ),
            Key::Shift => (if self.keys.page == 1 { "=\\<" } else { "?123" }.into(), ""),
            Key::Code(..) | Key::Mod(_) => MORE
                .iter()
                .find(|m| m.0 == key)
                .map_or((String::new(), ""), |m| (m.1.into(), m.2)),
            Key::Offer(_) => return,
            Key::Back => (String::new(), "backspace"),
            Key::Hide => (String::new(), "keyboard_hide"),
            Key::Emoji => (String::new(), "insert_emoticon"),
            Key::Kind(k) => (
                EMOJI[k as usize][0]
                    .chars()
                    .next()
                    .unwrap_or(' ')
                    .to_string(),
                "",
            ),
            Key::Enter => (
                String::new(),
                if self.keys.to == Typing::Search {
                    "search"
                } else {
                    "keyboard_return"
                },
            ),
        };
        let number = match key {
            Key::Char(c) => self.number(c),
            _ => None,
        };
        let s = &mut self.layers[Id::Keys as usize].s;
        s.clear(all, under);
        if let Some(f) = &self.keys_back {
            s.draw(f, all, all.x, all.y, 1.0);
        }
        let radius = round::by(9.0 * self.k).min(r.h as f32 / 2.0);
        if bright {
            steel::lit(s, r, [radius; 4], &t, self.k);
        } else if !bare {
            let face = match (plain, t.dark) {
                (true, true) => color(0xdeeaf6, 0.20),
                (false, true) => color(0xdeeaf6, if pressed { 0.22 } else { 0.09 }),
                (true, false) => color(0xffffff, 0.94),
                (false, false) => color(0xffffff, if pressed { 0.94 } else { 0.40 }),
            };
            // Its lower edge is in the dark, as a real one's.
            let low = Rect::new(r.x, r.y + drop, r.w, r.h);
            s.round(low, radius, color(0, if t.dark { 0.42 } else { 0.22 }));
            if let Some(f) = &self.keys_back {
                let mut top = Surface::new(r.w, r.h);
                top.draw(f, r, 0, 0, 1.0);
                top.cut_corners(top.bounds(), radius);
                s.draw(&top, top.bounds(), r.x, r.y, 1.0);
            } else {
                s.round(r, radius, under);
            }
            s.round(r, radius, face);
        }
        if !word.is_empty() {
            // Pressed, the letter grows, so that it shows past the thumb.
            let picture = word.chars().next().is_some_and(|c| c as u32 >= 0x1F000);
            let size = if plain && (pressed || picture) {
                27.0
            } else if plain {
                22.5
            } else {
                15.0
            } * self.k;
            if let Key::Char(_) = key
                && self.keys.page == 0
                && !self.keys.digits
                && let Some(n) = number
            {
                let small = 10.0 * self.k;
                let l = self
                    .text
                    .line(&n.to_string(), small, Weight::Regular, r.w as f32);
                self.text.draw(
                    s,
                    &l,
                    (r.x + r.w) as f32 - l.width - 5.0 * self.k,
                    r.y as f32 + small + 3.0 * self.k,
                    0xff00_0000 | self.theme.text_dim,
                );
            }
            let l = self.text.own(&word, size, Weight::Regular, r.w as f32);
            self.text.draw(
                s,
                &l,
                r.x as f32 + (r.w as f32 - l.width) / 2.0,
                r.y as f32 + r.h as f32 / 2.0 + size * 0.35,
                0xff00_0000 | ink,
            );
        } else if !glyph.is_empty() {
            let size = (22.0 * self.k) as i32;
            let g = match glyph {
                "up" => turned(&icons::glyph("arrow_back", size, ink)),
                "down" => turned(&icons::glyph("arrow_forward", size, ink)),
                g => icons::glyph(g, size, ink),
            };
            s.draw(
                &g,
                g.bounds(),
                r.x + (r.w - g.w) / 2,
                r.y + (r.h - g.h) / 2,
                1.0,
            );
        }
        self.drew(Id::Keys, all);
    }

    /// A word to choose, or its empty place.
    fn draw_offer(&mut self, all: Rect, slot: u8, pressed: bool) {
        let s = &mut self.layers[Id::Keys as usize].s;
        s.clear(all, 0xff00_0000 | self.theme.surface);
        if let Some(f) = &self.keys_back {
            s.draw(f, all, all.x, all.y, 1.0);
        }
        if let Some(word) = self.keys.more.offers.get(slot as usize) {
            let (k, ink) = (self.k, self.theme.text);
            if pressed {
                let r = Rect::new(all.x + 2, all.y + 2, all.w - 4, all.h - 4);
                s.round(r, round::by(9.0 * k), color(ink, 0.14));
            }
            let (weight, ink) = if slot == 0 {
                (Weight::Medium, ink)
            } else {
                (Weight::Regular, self.theme.text_dim)
            };
            let l = self
                .text
                .line(word, 16.0 * k, weight, all.w as f32 - 12.0 * k);
            self.text.draw(
                s,
                &l,
                all.x as f32 + (all.w as f32 - l.width) / 2.0,
                all.y as f32 + all.h as f32 / 2.0 + 6.0 * k,
                0xff00_0000 | ink,
            );
        }
        self.drew(Id::Keys, all);
    }

    /// The bottom `h` rows of what is behind the keyboard, blurred under a veil of its colour. During the setup
    /// and on the lock screen that is the wallpaper: a plain page gives no frost, and nothing behind the lock may show.
    fn frost(&mut self, h: i32) -> Surface {
        let w = self.w;
        self.frosting = true;
        self.frost_at = self.clock;
        let mut all = Surface::new(w, self.h);
        if self.lock_put().is_some() || !self.cfg.on("setupDone") || self.wall.w != w {
            if self.wall.w == w && self.wall.h == self.h {
                all = self.wall.clone();
            } else {
                all.clear(all.bounds(), 0xff00_0000 | self.theme.container);
            }
        } else {
            let scene = self.scene_below(None);
            self.snap_for(&scene);
            self.compose_scene(&mut all, &scene);
        }
        let part = Rect::new(0, self.h - h, w, h);
        let s = self.behind_glass(&all, part, Pane::Bar, 0.0);
        self.redraws += (w * h) as u64;
        self.frosting = false;
        s
    }

    fn cased(&self, c: char) -> char {
        if self.keys.shift > 0 && self.keys.page == 0 {
            c.to_uppercase().next().unwrap_or(c)
        } else {
            c
        }
    }

    /// Letters or a number pad; drawn again at once if it is showing.
    pub(super) fn set_digits(&mut self, digits: bool) {
        if self.keys.digits != digits {
            self.keys.digits = digits;
            self.keys.page = 0;
            if self.keys.up.to > 0.0 {
                self.draw_keys();
            }
        }
    }

    pub fn show_keys(&mut self, to: Typing) {
        if to != Typing::Native {
            // Only our own apps' fields ask for numbers.
            self.keys.digits = false;
        }
        let was = std::mem::replace(&mut self.keys.to, to);
        if was != to || to == Typing::Native {
            self.words_end();
        }
        self.finger_asks();
        self.words_come();
        self.raise_keys(was != to);
        if to == Typing::Search {
            self.draw_field();
        }
    }
    /// From the lower edge or its sign, whatever the setting says.
    pub(super) fn pull_keys(&mut self) {
        self.keys.by_hand = true;
        self.show_keys(Typing::App);
    }
    /// Whether the setting lets it come up. A password on the lock screen always gets it.
    fn keys_wanted(&self) -> bool {
        self.keys.to == Typing::Lock
            || self.keys.by_hand
            || match &*self.cfg.str("kbdShow") {
                "never" => false,
                "auto" => self.desk.touch,
                "touch" => self.keys.to != Typing::App || self.keys.more.by_finger,
                _ => true,
            }
    }
    /// It is up or on its way there. That of a window on the desktop is the desktop's.
    pub(super) fn keys_shown(&self) -> bool {
        self.keys.to != Typing::Nobody && (self.pane || self.keys.up.to > 0.0)
    }
    /// A real keyboard came or went while something is being typed.
    pub(super) fn keys_again(&mut self) {
        if self.keys.to != Typing::Nobody && self.keys_shown() != self.keys_wanted() {
            self.raise_keys(false);
        }
    }

    /// Up, or down where it isn't wanted: a real keyboard still types there.
    fn raise_keys(&mut self, fresh: bool) {
        if !self.pane && !self.keys_wanted() {
            self.keys.down.clear();
            return self.keys.up.go(0.0, 0.0);
        }
        let (words, more) = self.above_letters();
        let other = self.keys.more.shape != (words > 0, more > 0) && self.keys.up.to > 0.0;
        if other {
            self.draw_keys();
        }
        if fresh || self.keys.up.to == 0.0 {
            (self.keys.page, self.keys.shift) = (0, 0);
            if self.keys.up.x < 1.0 {
                // Coming up: what is behind it now.
                self.keys_back = None;
            }
            self.draw_keys();
        }
        if self.pane {
            self.keys.up.jump(0.0);
        } else {
            self.keys.up.go(self.keys_height() as f32, self.keys.up.v);
        }
    }

    pub fn hide_keys(&mut self, at_once: bool) {
        self.keys.by_hand = false;
        if self.keys.to == Typing::Nobody && self.keys.up.x == 0.0 {
            return;
        }
        let was = std::mem::replace(&mut self.keys.to, Typing::Nobody);
        self.keys.down.clear();
        self.words_end();
        self.keys.more.sort = Default::default();
        if at_once {
            self.keys.up.jump(0.0);
        } else {
            self.keys.up.go(0.0, 0.0);
        }
        if was == Typing::Search {
            self.draw_field();
        }
        if was == Typing::Native {
            self.host_blur();
        }
    }

    pub(super) fn keys_touch(&mut self, what: Touch, id: i32, x: f32, y: f32) {
        let y = y - (self.h as f32 - self.keys.up.x);
        match what {
            Touch::Down if self.draws_word() => {}
            Touch::Down => {
                let Some(i) = self.keys.list.iter().position(|k| k.0.has(x, y)) else {
                    return;
                };
                self.trail_from(x, y);
                let repeats = matches!(self.keys.list[i].1, Key::Back | Key::Code(103..=108, _));
                let again = if repeats { self.clock + 0.4 } else { f64::MAX };
                // Two thumbs: the first key counts as soon as the second goes down; letters behind it go.
                if self.keys.alts.take().is_some() {
                    self.keys.down.clear();
                    self.draw_keys();
                }
                for (_, k, _) in std::mem::take(&mut self.keys.down) {
                    self.let_go(k);
                }
                self.keys.down.push((id, i, again));
                self.keys.held = match self.keys.list[i].1 {
                    Key::Char(c)
                        if self.keys.page == 0
                            && (!others(c).is_empty() || self.number(c).is_some()) =>
                    {
                        Some((id, i, self.clock + 0.4))
                    }
                    _ => None,
                };
                self.draw_key(i, true);
                self.click();
                if repeats {
                    self.strike(self.keys.list[i].1);
                }
            }
            Touch::Move => {
                if self.trail_goes(id, x, y) {
                    return;
                }
                if let Some((key, _, boxes, pick)) = &self.keys.alts
                    && self.keys.down.iter().any(|d| d.0 == id && d.1 == *key)
                {
                    let near = (0..boxes.len())
                        .min_by_key(|&j| ((boxes[j].x + boxes[j].w / 2) as f32 - x).abs() as i32)
                        .unwrap_or(0);
                    if near != *pick {
                        self.keys.alts.as_mut().unwrap().3 = near;
                        self.draw_alts();
                    }
                }
            }
            Touch::Up => {
                if self.trail_ends(id, true) {
                    return;
                }
                if self.keys.held.is_some_and(|h| h.0 == id) {
                    self.keys.held = None;
                }
                let mine = self
                    .keys
                    .alts
                    .as_ref()
                    .is_some_and(|al| self.keys.down.iter().any(|d| d.0 == id && d.1 == al.0));
                if let Some((key, list, _, pick)) = self.keys.alts.take_if(|_| mine) {
                    // The letter chosen instead of the one held.
                    self.keys.down.retain(|d| d.1 != key);
                    let c = self.cased(list[pick]);
                    self.draw_keys();
                    self.strike(Key::Char(c));
                    if self.keys.shift == 1 {
                        self.keys.shift = 0;
                        self.draw_keys();
                    }
                    return;
                }
                if let Some(n) = self.keys.down.iter().position(|k| k.0 == id) {
                    let k = self.keys.down.remove(n).1;
                    self.let_go(k);
                }
            }
            Touch::Cancel => {
                self.trail_ends(id, false);
                self.keys.held = None;
                if self.keys.alts.take().is_some() {
                    self.draw_keys();
                }
                for (_, k, _) in std::mem::take(&mut self.keys.down) {
                    self.draw_key(k, false);
                }
            }
        }
    }

    fn let_go(&mut self, i: usize) {
        self.draw_key(i, false);
        let Some(&(_, key)) = self.keys.list.get(i) else {
            return;
        };
        match key {
            Key::Back | Key::Code(103..=108, _) => {} // already did it
            Key::Code(..) => self.strike(key),
            Key::Mod(m) => self.turn_mod(m),
            Key::Offer(n) => self.take_offer(n),
            Key::Shift if self.keys.page > 0 => {
                self.keys.page = 3 - self.keys.page;
                self.draw_keys();
            }
            Key::Shift => {
                let twice = self.clock - self.keys.shift_at < 0.35;
                self.keys.shift = if self.keys.shift == 0 {
                    1
                } else if twice && self.keys.shift == 1 {
                    2
                } else {
                    0
                };
                self.keys.shift_at = self.clock;
                self.draw_keys();
            }
            Key::Symbols => {
                self.keys.page = (self.keys.page == 0) as usize;
                self.draw_keys();
            }
            Key::Hide => self.hide_keys(false),
            Key::Emoji => {
                self.keys.page = 3;
                self.draw_keys();
            }
            Key::Kind(k) => {
                self.keys.kind = k as usize;
                self.draw_keys();
            }
            Key::Char(c) => {
                let c = self.cased(c);
                self.strike(Key::Char(c));
                if self.keys.shift == 1 && self.keys.page == 0 {
                    self.keys.shift = 0;
                    self.draw_keys();
                }
            }
            Key::Enter => self.strike(Key::Enter),
        }
    }

    pub fn typed(&mut self, k: Key) {
        match (self.keys.to, k) {
            (Typing::Settings, _) => self.settings_key(k),
            (Typing::Native, _) => self.host_key(k),
            (Typing::Lock, _) => self.lock_key(k),
            (Typing::App, _) if self.desk.on => self.desk_typed(k),
            (Typing::App, _) => self.actions.push(Action::Type(k)),
            (Typing::Search, Key::Char(c)) => {
                self.query.push(c);
                self.search();
            }
            (Typing::Search, Key::Back) => {
                if self.query.pop().is_some() {
                    self.search();
                }
            }
            (Typing::Search, Key::Enter) => {
                self.launch_first_result();
            }
            _ => {}
        }
    }

    pub(super) fn launch_first_result(&mut self) {
        if let Some(&i) = self.listed.first().filter(|_| !self.query.is_empty()) {
            let id = self.apps[i].id.clone();
            self.launch_from(&id, self.slot(0));
        } else if let Some(a) = super::calculator::answer(&self.query) {
            self.query = a;
            self.search();
        } else {
            self.hide_keys(false);
        }
    }

    /// Another layout may have been chosen.
    pub(super) fn board_again(&mut self) {
        let new = Board::new(self.cfg.str("hardLayout"));
        if self.keys.board.layout.map(|l| l.id) != new.layout.map(|l| l.id) {
            self.keys.board = new;
            self.actions.push(self.board_told());
        }
    }
    /// What the server has to know of the keyboard.
    pub fn board_told(&self) -> Action {
        Action::Board(
            self.keys.board.layout.map(|l| l.id),
            self.keys.board.now().is_some(),
        )
    }
    /// To the American layout and back.
    pub(super) fn board_other(&mut self) {
        if self.keys.board.layout.is_some() {
            self.keys.board.plain ^= true;
            self.actions.push(self.board_told());
        }
    }

    pub(super) fn written(&self, code: u16) -> Option<char> {
        if self.keys.board.now().is_some() {
            return self.keys.wrote;
        }
        let (shift, caps) = self.keys.hard;
        let c = char_for(code, shift)?;
        Some(if caps && c.is_ascii_alphabetic() {
            (c as u8 ^ 32) as char
        } else {
            c
        })
    }
    /// A key of a real keyboard.
    pub fn hard_key(&mut self, code: u16, v: i32) {
        // Linux sends either KEY_SYSRQ or KEY_PRINT for Print Screen.
        if matches!(code, 99 | 210) {
            if v == 1 {
                self.request_screenshot();
            }
            return;
        }
        const ESC: u16 = 1;
        const META: u16 = 125;
        let down = v > 0;
        match code {
            42 | 54 => self.keys.hard.0 = down,
            58 if v == 1 => self.keys.hard.1 ^= true,
            _ => {}
        }
        self.keys.board.hold(code, down);
        if down {
            // Once for each key, or a dead one would meet itself.
            let (shift, caps) = self.keys.hard;
            self.keys.wrote = self.keys.board.write(code, shift, caps, v > 1);
        }
        if v == 1 {
            self.set_screen(true);
        }
        if self.edit.on && !self.locked() {
            if v == 1 && code == ESC {
                self.edit_back();
            }
            return;
        }
        if self.desk.on && self.window.is_none() && !self.locked() {
            return self.desk_key(code, v);
        }
        if code == META {
            if v == 1 {
                self.keys.logo = (true, true);
            }
            if v == 0 {
                let alone = std::mem::take(&mut self.keys.logo) == (true, true);
                if alone && !self.locked() {
                    if self.window.is_some() {
                        self.leave_window()
                    } else {
                        self.home()
                    }
                }
            }
            return;
        }
        if self.keys.logo.0 && down {
            // On the lock screen too: a password may need the other layout.
            self.keys.logo.1 = false;
            if code == 57 && v == 1 {
                self.board_other();
            }
            return;
        }
        let app = self.window.as_ref().is_some_and(|w| !w.id.starts_with('@'))
            && !self.locked()
            && self.shade.open.x == 0.0
            && !self.recents.on;
        if app {
            if v == 1 {
                self.hide_app_keys(); // no need for two
            }
            return self.actions.push(Action::Key(code, v));
        }
        if !down {
            return;
        }
        if self.locked() {
            let k = match code {
                14 => Key::Back,
                28 | 96 => Key::Enter,
                _ => match self.written(code) {
                    Some(c) => Key::Char(c),
                    None => return,
                },
            };
            return self.lock_hard(k);
        }
        if self.opened()
            && self.window.is_none()
            && !self.recents.on
            && self.shade.open.x == 0.0
            && matches!(self.over, Over::None)
            && (self.keys.to == Typing::Search || self.keys.to == Typing::Nobody)
        {
            match (code, self.written(code)) {
                (ESC, _) if !self.query.is_empty() => return self.clear_query(),
                (14, _) if !self.query.is_empty() => {
                    self.query.pop();
                    return self.search();
                }
                (28 | 96, _) if !self.query.is_empty() => return self.launch_first_result(),
                (_, Some(c)) if !c.is_control() => {
                    self.query.push(c);
                    return self.search();
                }
                _ => {}
            }
        }
        if self.front() == Some(super::calculator::ID) && self.shade.open.to == 0.0 {
            // The keys beside the letters count too.
            const PAD: [(u16, char); 15] = [
                (71, '7'),
                (72, '8'),
                (73, '9'),
                (74, '-'),
                (75, '4'),
                (76, '5'),
                (77, '6'),
                (78, '+'),
                (79, '1'),
                (80, '2'),
                (81, '3'),
                (82, '0'),
                (83, '.'),
                (55, '*'),
                (98, '/'),
            ];
            let pad = PAD.iter().find(|p| p.0 == code).map(|p| p.1);
            let key = match code {
                14 => Some(Key::Back),
                28 | 96 => Some(Key::Enter),
                _ => pad.or_else(|| self.written(code)).map(Key::Char),
            };
            if key.is_some_and(|k| self.calc_typed(k)) {
                return;
            }
        }
        match (code, self.keys.to) {
            (ESC, _) if self.shade.open.to > 0.0 => self.shade.open.go(0.0, 0.0),
            (ESC, _) => match self.window.as_ref().map(|w| w.id.as_str()) {
                Some(super::settings::PANEL) => self.settings_back(),
                Some(id) if id.starts_with('@') => self.host_back(),
                _ => self.home(),
            },
            (14, _) => self.typed(Key::Back),
            (28 | 96, _) => self.typed(Key::Enter),
            _ => {
                if let Some(c) = self.written(code) {
                    self.typed(Key::Char(c));
                }
            }
        }
    }

    /// True while something moves or a key repeats.
    pub(super) fn keys_tick(&mut self, dt: f32) -> bool {
        self.keys.up.step(dt);
        let mut again = None;
        for i in 0..self.keys.down.len() {
            if self.clock >= self.keys.down[i].2 {
                self.keys.down[i].2 = self.clock + 0.05;
                again = self.keys.list.get(self.keys.down[i].1).map(|k| k.1);
            }
        }
        if let Some(k) = again {
            self.strike(k);
        }
        // Twice a second at most, and not while a key is held.
        if self.frost_stale
            && self.clock - self.frost_at > 0.5
            && self.keys.down.is_empty()
            && !self.draws_word()
        {
            self.frost_stale = false;
            self.keys_back = None;
            self.draw_keys();
        }
        if let Some((_, i, when)) = self.keys.held
            && self.clock >= when
        {
            self.keys.held = None;
            self.open_alts(i);
        }
        self.keys.up.moving()
            || self.frost_stale
            || self.keys.held.is_some()
            || self.keys.down.iter().any(|k| k.2 < f64::MAX)
    }

    /// The letters behind a held one, in a strip over the row next to it.
    /// The number a letter of the top row has behind it, in the layout chosen.
    fn number(&self, c: char) -> Option<char> {
        let at = letters(&self.cfg.str("kbdLayout"))[0].find(c)?;
        "1234567890".chars().nth(at)
    }

    fn open_alts(&mut self, i: usize) {
        let Some(&(r, Key::Char(c))) = self.keys.list.get(i) else {
            return;
        };
        let list: Vec<char> = self
            .number(c)
            .into_iter()
            .chain(others(c).chars())
            .collect();
        let row = self.key_row();
        let y = if r.y >= row { r.y - row } else { r.y + row };
        let n = list.len() as i32;
        let (left, right) = (self.px(4.0), self.w - self.px(4.0));
        let x = (r.x - (n - 1) * r.w / 2).clamp(left, (right - n * r.w).max(left));
        let boxes = (0..n)
            .map(|j| Rect::new(x + j * r.w, y, r.w, row))
            .collect();
        // The accented letters first, where there are any: the number is already on the key.
        // As on phones, letting go without sliding gives the number, or else the first accent.
        let pick = 0;
        self.keys.alts = Some((i, list, boxes, pick));
        self.draw_alts();
    }

    fn draw_alts(&mut self) {
        let Some((_, list, boxes, pick)) = self.keys.alts.clone() else {
            return;
        };
        let t = self.theme.clone();
        let (a, z) = (boxes[0], boxes[boxes.len() - 1]);
        let all = Rect::new(a.x, a.y, z.x + z.w - a.x, a.h);
        let words: Vec<String> = list.iter().map(|c| self.cased(*c).to_string()).collect();
        let pad = self.px(2.0);
        let s = &mut self.layers[Id::Keys as usize].s;
        let back = Rect::new(all.x - pad, all.y - pad, all.w + 2 * pad, all.h + 2 * pad);
        let face = if t.dark { t.container_highest } else { t.plate };
        steel::plate(s, back, [12.0 * self.k; 4], face, &t, self.k);
        for (j, (b, c)) in boxes.iter().zip(&words).enumerate() {
            let ink = if j == pick { t.on_primary } else { t.text };
            let r = Rect::new(b.x + pad, b.y + pad, b.w - 2 * pad, b.h - 2 * pad);
            if j == pick {
                steel::lit(s, r, [9.0 * self.k; 4], &t, self.k);
            }
            let size = 22.0 * self.k;
            let l = self.text.own(c, size, Weight::Regular, r.w as f32);
            self.text.draw(
                s,
                &l,
                r.x as f32 + (r.w as f32 - l.width) / 2.0,
                r.y as f32 + r.h as f32 / 2.0 + size * 0.35,
                0xff00_0000 | ink,
            );
        }
        self.drew(
            Id::Keys,
            back.clip(&self.layers[Id::Keys as usize].s.bounds()),
        );
    }

    // --- searching -------------------------------------------------------

    /// Which apps the list shows for what was typed: names that start with it first, then words that do, then any part.
    pub(super) fn search(&mut self) {
        self.relist();
        (self.roll.x, self.roll.v, self.roll.to) = (0.0, 0.0, None);
        self.draw_sheet();
    }
    /// Which apps the list has now.
    pub(super) fn relist(&mut self) {
        let q = self.query.trim().to_lowercase();
        let hidden = self.cfg.list("hidden");
        let words: Vec<_> = q.split_whitespace().collect();
        // In a folder they are only there. A search finds them all the same, and no folders.
        self.groups.clear();
        let mut inside: Vec<String> = vec![];
        self.sort_library(&hidden);
        let way = self.way_to_apps();
        if q.is_empty() && way != super::library::Way::List {
            // The library has its cards, and with every app on the home screen there is only the search.
            self.listed.clear();
            return self.unlight();
        }
        if q.is_empty() {
            for (id, name, apps) in crate::config::groups(&self.cfg) {
                if apps.iter().any(|a| self.app(a).is_some()) {
                    inside.extend(apps);
                    self.groups.push(App {
                        id,
                        name,
                        ..Default::default()
                    });
                }
            }
        }
        let mut found: Vec<(u8, usize)> = self
            .apps
            .iter()
            .enumerate()
            .filter(|(_, a)| !hidden.contains(&a.id) && !inside.contains(&a.id))
            .filter_map(|(i, a)| {
                let n = a.name.to_lowercase();
                let rank = if n.starts_with(&q) {
                    0
                } else if n.split_whitespace().any(|w| w.starts_with(&q)) {
                    1
                } else if n.contains(&q) {
                    2
                } else if words
                    .iter()
                    .all(|q| n.split_whitespace().any(|w| w.starts_with(q)))
                {
                    3
                } else if words.iter().all(|q| {
                    a.id.to_lowercase().contains(q)
                        || (crate::apps::also(&a.id).split(' ')).any(|w| w.starts_with(q))
                }) {
                    4
                } else {
                    return None;
                };
                Some((rank, i))
            })
            .collect();
        found.sort();
        let folders = self.apps.len()..self.apps.len() + self.groups.len();
        self.listed = folders.chain(found.into_iter().map(|f| f.1)).collect();
        self.unlight();
    }

    pub(super) fn draw_field(&mut self) {
        if !self.stamped {
            self.draw_head(0);
            self.drew(Id::Sheet, Rect::new(0, 0, self.w, self.d.head));
        }
    }

    pub(super) fn clear_query(&mut self) {
        if !self.query.is_empty() {
            self.query.clear();
            self.search();
        }
    }
}
