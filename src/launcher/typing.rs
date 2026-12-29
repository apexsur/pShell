// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the keyboard on the screen does beyond single letters: words to choose from, words drawn with one finger,
//! and keys such as Tab and Ctrl. Passwords and terminals get none of the words, and nothing typed there is kept.

use super::keys::{Key, Typing, key_for};
use super::*;
use crate::services::words::{self, Learned, Words};
use std::sync::{Arc, OnceLock};

/// What an app says about the text field somebody is in.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Sort {
    /// It said nothing: it may be a password.
    #[default]
    Unknown,
    Plain,
    /// A password, or only numbers.
    Quiet,
    Terminal,
}

/// How long after a touch in an app the keyboard may come up, where only that brings it.
const SOON: f64 = 1.0;
pub(super) const CTRL: u8 = 4;
pub(super) const ALT: u8 = 8;

#[derive(Default)]
pub struct More {
    pub(super) sort: Sort,
    /// The word up to the cursor, unless that was moved.
    word: String,
    lost: bool,
    /// The last thing that was typed.
    after: Option<char>,
    /// The word was drawn: Back takes all of it, and what comes next begins another one.
    whole: bool,
    pub(super) offers: Vec<String>,
    /// A finger that draws a word, and where it was.
    trail: Option<(i32, Vec<(f32, f32)>)>,
    /// Where the finger on a letter went down.
    from: (f32, f32),
    /// The words of this language, once they are loaded.
    all: Arc<OnceLock<Words>>,
    lang: Option<String>,
    learned: Option<Learned>,
    /// When a finger last touched an app, and whether that is why the keyboard is there.
    pub(super) touched: f64,
    pub(super) by_finger: bool,
    /// Ctrl and Alt, until the next key.
    pub(super) mods: u8,
    /// What was drawn above the letters: the words, and the row of other keys.
    pub(super) shape: (bool, bool),
}

impl Launcher {
    /// What kind of text field this is, before it asks for the keyboard.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn set_sort(&mut self, sort: Sort) {
        self.keys.more.sort = sort;
    }
    pub(super) fn app_touched(&mut self) {
        self.keys.more.touched = self.clock;
        if self.keys.to != Typing::Nobody {
            // The cursor may be anywhere now.
            self.cursor_moved();
        }
    }
    pub(super) fn cursor_moved(&mut self) {
        let m = &mut self.keys.more;
        if m.word.is_empty() && m.after.is_none() && !m.lost {
            return; // nothing was typed yet
        }
        m.word.clear();
        (m.lost, m.after, m.whole) = (true, None, false);
        self.offer(vec![]);
    }
    pub(super) fn finger_asks(&mut self) {
        let m = &mut self.keys.more;
        m.by_finger |= self.clock - m.touched < SOON;
    }
    /// Another field, or none.
    pub(super) fn words_end(&mut self) {
        if let Some(l) = &mut self.keys.more.learned {
            l.save();
        }
        let m = std::mem::take(&mut self.keys.more);
        self.keys.more = More {
            sort: m.sort,
            all: m.all,
            lang: m.lang,
            learned: m.learned,
            touched: m.touched,
            shape: m.shape,
            ..Default::default()
        };
    }

    fn in_terminal(&self) -> bool {
        const NAMES: [&str; 11] = [
            "terminal",
            "console",
            "konsole",
            "foot",
            "kitty",
            "alacritty",
            "wezterm",
            "ghostty",
            "arara",
            "xterm",
            "ptyxis",
        ];
        let named = |f: &str| {
            let f = f.to_lowercase();
            !f.starts_with('@') && NAMES.iter().any(|n| f.contains(n))
        };
        self.keys.to == Typing::App
            && (self.keys.more.sort == Sort::Terminal
                || !self.desk.on && self.front().is_some_and(named))
    }
    /// Whether words are offered here.
    pub(super) fn predicts(&self) -> bool {
        self.cfg.on("kbdWords")
            && !self.keys.digits
            && match self.keys.to {
                Typing::App => self.keys.more.sort == Sort::Plain && !self.in_terminal(),
                Typing::Native => self.field_is_plain(),
                _ => false,
            }
    }
    /// Whether the row with Tab, Ctrl and the arrows is there.
    pub(super) fn more_keys(&self) -> bool {
        self.keys.to == Typing::App
            && !self.keys.digits
            && match &*self.cfg.str("kbdExtra") {
                "always" => true,
                "terminal" => self.in_terminal(),
                _ => false,
            }
    }
    /// How high the words and the other keys are.
    pub(super) fn above_letters(&self) -> (i32, i32) {
        let part = |on, h| if on { self.px(h) } else { 0 };
        (part(self.predicts(), 38.0), part(self.more_keys(), 42.0))
    }

    /// Loads the words in the background, the first time they are needed.
    pub(super) fn words_come(&mut self) {
        if !self.predicts() {
            return;
        }
        let mut lang = self.cfg.str("language").to_owned();
        for k in ["LC_ALL", "LC_CTYPE", "LANG"] {
            if lang.is_empty() && !cfg!(test) {
                lang = std::env::var(k).unwrap_or_default();
            }
        }
        let m = &mut self.keys.more;
        if m.learned.is_none() {
            m.learned = Some(Learned::load());
        }
        if m.lang.as_ref() == Some(&lang) {
            return;
        }
        m.lang = Some(lang.clone());
        m.all = Default::default();
        let to = m.all.clone();
        let load = move || drop(to.set(Words::load(&lang)));
        if cfg!(test) {
            load()
        } else {
            std::thread::spawn(load);
        }
    }
    /// Nothing that was learned is known any more.
    pub(super) fn forget_words(&mut self) {
        self.keys.more.learned = None;
    }

    /// Other words to choose from. The likeliest is in the middle.
    fn offer(&mut self, list: Vec<String>) {
        if self.keys.more.offers == list {
            return;
        }
        self.keys.more.offers = list;
        for i in 0..self.keys.list.len() {
            if matches!(self.keys.list[i].1, Key::Offer(_)) {
                self.draw_key(i, false);
            }
        }
    }
    fn offer_for_word(&mut self) {
        let m = &self.keys.more;
        let list = match (m.all.get(), &m.learned) {
            (Some(w), Some(l)) if !m.lost && !m.word.is_empty() => words::like(w, l, &m.word, 3),
            _ => vec![],
        };
        self.offer(list);
    }
    /// The word is complete. It is remembered, if that is wanted.
    fn word_done(&mut self) {
        let keep = self.cfg.on("kbdLearn");
        let m = &mut self.keys.more;
        let word = std::mem::take(&mut m.word);
        (m.whole, m.lost) = (false, false);
        if let (true, Some(l), Some(all)) = (keep, &mut m.learned, m.all.get()) {
            // A capital at the start of a sentence isn't part of it.
            let small = word.to_lowercase();
            l.add(if !all.knows(&word) && all.knows(&small) {
                &small
            } else {
                &word
            });
        }
    }

    /// A key that was let go, on its way to whoever is typed to.
    pub(super) fn strike(&mut self, k: Key) {
        let mods = self.keys.more.mods;
        if mods > 0 {
            let with = match k {
                Key::Char(c) => key_for(c).map(|(code, shift)| (code as u16, shift as u8)),
                Key::Code(code, _) => Some((code, 0)),
                Key::Back => Some((14, 0)),
                Key::Enter => Some((28, 0)),
                _ => None,
            };
            self.keys.more.mods = 0;
            self.draw_mods();
            if let Some((code, shift)) = with {
                self.cursor_moved();
                return self.typed(Key::Code(code, mods | shift));
            }
        }
        if !self.predicts() {
            return self.typed(k);
        }
        match k {
            Key::Char(c) if words::letter(c) => {
                if self.keys.more.whole {
                    self.word_done();
                    self.typed(Key::Char(' '));
                }
                self.typed(k);
                let m = &mut self.keys.more;
                m.after = Some(c);
                if !m.lost {
                    m.word.push(c);
                }
            }
            Key::Char(c) => {
                self.word_done();
                self.typed(k);
                self.keys.more.after = Some(c);
            }
            Key::Enter => {
                self.word_done();
                self.typed(k);
                self.keys.more.after = None;
            }
            Key::Back if self.keys.more.whole => {
                let n = std::mem::take(&mut self.keys.more.word).chars().count();
                (self.keys.more.whole, self.keys.more.after) = (false, Some(' '));
                (0..n).for_each(|_| self.typed(k));
            }
            Key::Back => {
                self.typed(k);
                let m = &mut self.keys.more;
                m.after = None;
                if m.word.pop().is_none() {
                    m.lost = true; // it is at the end of some other word now
                }
            }
            _ => {
                self.cursor_moved();
                self.typed(k)
            }
        }
        self.offer_for_word();
    }
    /// One of the words above the keys: it takes the place of what was typed, with a space.
    pub(super) fn take_offer(&mut self, slot: u8) {
        let Some(w) = self.keys.more.offers.get(slot as usize).cloned() else {
            return;
        };
        let was = std::mem::take(&mut self.keys.more.word);
        let same = was
            .chars()
            .zip(w.chars())
            .take_while(|(a, b)| a == b)
            .count();
        for _ in same..was.chars().count() {
            self.typed(Key::Back);
        }
        for c in w.chars().skip(same) {
            self.typed(Key::Char(c));
        }
        self.keys.more.word = w;
        self.word_done();
        self.typed(Key::Char(' '));
        self.keys.more.after = Some(' ');
        self.offer(vec![]);
    }
    /// Ctrl or Alt, for the next key.
    pub(super) fn turn_mod(&mut self, bit: u8) {
        self.keys.more.mods ^= bit;
        self.draw_mods();
    }
    fn draw_mods(&mut self) {
        for i in 0..self.keys.list.len() {
            if matches!(self.keys.list[i].1, Key::Mod(_)) {
                self.draw_key(i, false);
            }
        }
    }

    // --- a word drawn with one finger ---

    pub(super) fn trail_from(&mut self, x: f32, y: f32) {
        self.keys.more.from = (x, y);
    }
    /// True while the finger draws: then it presses no key.
    pub(super) fn trail_goes(&mut self, id: i32, x: f32, y: f32) -> bool {
        if let Some((finger, path)) = &mut self.keys.more.trail {
            if *finger == id {
                let last = path[path.len() - 1];
                if (last.0 - x).hypot(last.1 - y) > 2.0 {
                    path.push((x, y));
                    self.draw_trail(last, (x, y));
                }
            }
            return true;
        }
        let from = self.keys.more.from;
        let unit = self.keys.unit;
        let begins = self.predicts()
            && self.cfg.on("kbdSwipe")
            && self.keys.letters_only()
            && self.keys.more.all.get().is_some()
            && (from.0 - x).hypot(from.1 - y) > 0.85 * unit;
        if begins {
            self.keys.more.trail = Some((id, vec![from, (x, y)]));
            self.keys.forget_fingers();
            self.draw_keys();
            self.draw_trail(from, (x, y));
        }
        begins
    }
    fn draw_trail(&mut self, a: (f32, f32), b: (f32, f32)) {
        let d = self.px(5.0).max(2);
        let n = ((a.0 - b.0).hypot(a.1 - b.1) / (d as f32 / 2.0))
            .ceil()
            .max(1.0) as i32;
        let ink = 0xff00_0000 | self.theme.primary;
        let mut all = Rect::default();
        let s = &mut self.layers[Id::Keys as usize].s;
        for i in 0..=n {
            let k = i as f32 / n as f32;
            let (x, y) = (a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k);
            let r = Rect::new(x as i32 - d / 2, y as i32 - d / 2, d, d);
            s.round(r, d as f32 / 2.0, ink);
            all = if i == 0 { r } else { union(all, r) };
        }
        let on = all.clip(&s.bounds());
        self.drew(Id::Keys, on);
    }
    /// The finger left. True if it drew something.
    pub(super) fn trail_ends(&mut self, id: i32, counts: bool) -> bool {
        let Some((_, path)) = self.keys.more.trail.take_if(|t| t.0 == id) else {
            return false;
        };
        let unit = self.keys.unit.max(1.0);
        let small = |p: (f32, f32)| (p.0 / unit, p.1 / unit);
        let path: Vec<_> = path.into_iter().map(small).collect();
        let list = &self.keys.list;
        let keys = |c: char| {
            let r = list.iter().find(|k| k.1 == Key::Char(c))?.0;
            Some(small(r.middle()))
        };
        let m = &self.keys.more;
        let mut found = match (m.all.get(), &m.learned) {
            (Some(w), Some(l)) if counts => words::drawn(w, l, &path, &keys, 4),
            _ => vec![],
        };
        let shift = std::mem::take(&mut self.keys.shift);
        for w in &mut found {
            match shift {
                1 => *w = words::capitalised(w),
                2 => *w = w.to_uppercase(),
                _ => {}
            }
        }
        self.draw_keys();
        if found.is_empty() {
            return true;
        }
        let word = found.remove(0);
        let after = self.keys.more.after;
        if !self.keys.more.word.is_empty() {
            self.word_done();
            self.typed(Key::Char(' '));
        } else if after.is_some_and(|c| ",.!?;:)".contains(c)) {
            self.typed(Key::Char(' '));
        }
        word.chars().for_each(|c| self.typed(Key::Char(c)));
        let m = &mut self.keys.more;
        m.after = word.chars().last();
        (m.word, m.whole, m.lost) = (word, true, false);
        self.offer(found);
        true
    }
    pub(super) fn draws_word(&self) -> bool {
        self.keys.more.trail.is_some()
    }
}

fn union(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    let (r, l) = ((a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h));
    Rect::new(x, y, r - x, l - y)
}
