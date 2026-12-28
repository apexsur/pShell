// SPDX-License-Identifier: AGPL-3.0-or-later
//! A field with mines. A tap opens a place, holding it puts a flag there. The first one is never a mine, and a
//! number with all its flags opens the rest around it.
use super::*;
use serde_json::{Value, json};
use std::time::Instant;

const OPEN: u16 = 1;
const DO: u16 = 2;
const SIZE: u16 = 3;
const AGAIN: i64 = 0;
const FLAG: i64 = 1;

/// Name, columns, rows, mines.
const SIZES: [(&str, usize, usize, usize); 3] = [
    ("Small", 8, 10, 10),
    ("Medium", 10, 14, 22),
    ("Large", 12, 18, 40),
];

#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Spot {
    mine: bool,
    open: bool,
    flag: bool,
    near: u8,
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    New,
    Going,
    Won,
    Lost(usize),
}
pub struct Mines {
    size: usize,
    all: Vec<Spot>,
    state: State,
    /// Taps put flags.
    flags: bool,
    since: Option<Instant>,
    /// Seconds before the last break, and the best time of each size.
    gone: f64,
    best: [Option<u32>; 3],
    seed: u64,
    read: bool,
}
impl Default for Mines {
    fn default() -> Self {
        let mut m = Mines {
            size: 0,
            all: vec![],
            state: State::New,
            flags: false,
            since: None,
            gone: 0.0,
            best: [None; 3],
            seed: chrono::Utc::now().timestamp_nanos_opt().unwrap_or(1) as u64 | 1,
            read: false,
        };
        m.again();
        m
    }
}
impl Mines {
    fn again(&mut self) {
        let (_, c, r, _) = SIZES[self.size];
        self.all = vec![Spot::default(); c * r];
        (self.state, self.since, self.gone) = (State::New, None, 0.0);
    }
    fn around(&self, i: usize) -> Vec<usize> {
        let (_, c, r, _) = SIZES[self.size];
        let (x, y) = ((i % c) as i32, (i / c) as i32);
        let mut out = vec![];
        for (dx, dy) in (-1..=1).flat_map(|y| (-1..=1).map(move |x| (x, y))) {
            let (x, y) = (x + dx, y + dy);
            if (dx, dy) != (0, 0) && (0..c as i32).contains(&x) && (0..r as i32).contains(&y) {
                out.push(y as usize * c + x as usize);
            }
        }
        out
    }
    /// Lays the mines, not where the first tap was nor beside it.
    fn lay(&mut self, first: usize) {
        let mut free: Vec<usize> = (0..self.all.len())
            .filter(|i| *i != first && !self.around(first).contains(i))
            .collect();
        for _ in 0..SIZES[self.size].3 {
            // Xorshift: a game needs no better chance.
            self.seed ^= self.seed << 13;
            self.seed ^= self.seed >> 7;
            self.seed ^= self.seed << 17;
            let i = free.swap_remove((self.seed % free.len() as u64) as usize);
            self.all[i].mine = true;
        }
        for i in 0..self.all.len() {
            let near = self.around(i).into_iter().filter(|n| self.all[*n].mine);
            self.all[i].near = near.count() as u8;
        }
    }
    fn open(&mut self, i: usize) {
        if self.state == State::New {
            self.lay(i);
            (self.state, self.since) = (State::Going, Some(Instant::now()));
        }
        if self.state != State::Going || self.all[i].flag {
            return;
        }
        let mut wait = vec![i];
        if self.all[i].open {
            let round = self.around(i);
            let flags = round.iter().filter(|n| self.all[**n].flag).count();
            if flags != self.all[i].near as usize {
                return;
            }
            wait = round;
        }
        while let Some(i) = wait.pop() {
            let s = &mut self.all[i];
            if s.open || s.flag {
                continue;
            }
            s.open = true;
            if s.mine {
                self.gone = self.seconds();
                (self.state, self.since) = (State::Lost(i), None);
                return;
            }
            if s.near == 0 {
                wait.extend(self.around(i));
            }
        }
        if self.all.iter().all(|s| s.open != s.mine) {
            self.gone = self.seconds();
            (self.state, self.since) = (State::Won, None);
        }
    }
    fn flag(&mut self, i: usize) {
        if matches!(self.state, State::New | State::Going) && !self.all[i].open {
            self.all[i].flag ^= true;
        }
    }
    fn seconds(&self) -> f64 {
        self.gone + self.since.map_or(0.0, |s| s.elapsed().as_secs_f64())
    }
    fn done_with(&mut self, cx: &mut Cx) {
        let t = self.seconds() as u32;
        if self.state == State::Won && self.best[self.size].is_none_or(|b| t < b) {
            self.best[self.size] = Some(t);
            self.save(cx);
        }
    }
    fn save(&self, cx: &mut Cx) {
        cx.store(
            "mines",
            &json!({"size": self.size, "best": self.best}).to_string(),
        );
    }
}
fn clock(s: u32) -> String {
    format!("{}:{:02}", s / 60, s % 60)
}

impl App for Mines {
    fn opened(&mut self, _: &str, cx: &mut Cx) {
        if !std::mem::replace(&mut self.read, true)
            && let Some(v) = cx
                .load("mines")
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        {
            self.size = (v["size"].as_u64().unwrap_or(0) as usize).min(SIZES.len() - 1);
            for (i, b) in self.best.iter_mut().enumerate() {
                *b = v["best"][i].as_u64().map(|b| b as u32);
            }
            self.again();
        }
    }
    fn view(&mut self, cx: &Cx) -> View {
        let (_, cols, rows, mines) = SIZES[self.size];
        let over = matches!(self.state, State::Won | State::Lost(_));
        let flags = self.all.iter().filter(|s| s.flag).count();
        let list = (self.all.iter().enumerate())
            .map(|(i, s)| {
                let msg = Some((OPEN, i as i64));
                let (glyph, text, look) = match s {
                    _ if self.state == State::Lost(i) => ("close", String::new(), Look::Danger),
                    // Where they were.
                    s if over && s.mine => (
                        if s.flag { "star" } else { "close" },
                        String::new(),
                        Look::Tonal,
                    ),
                    s if s.flag => ("star", String::new(), Look::Filled),
                    s if !s.open => ("", " ".into(), Look::Tonal),
                    s if s.near == 0 => ("", " ".into(), Look::Plain),
                    s => ("", s.near.to_string(), Look::Plain),
                };
                Cell {
                    glyph,
                    text,
                    look,
                    msg,
                    ..Default::default()
                }
            })
            .collect();
        // As large as fits without scrolling.
        let head = if cx.wide { 96.0 } else { 236.0 };
        let high = ((cx.size.1 - head) / rows as f32 - 3.0).clamp(24.0, 56.0);
        let field = Item::Cells {
            cols: cols as i32,
            high,
            gap: 3.0,
            list,
        };
        let said = match self.state {
            State::New => "Tap to begin. Hold a place to put a flag.".into(),
            State::Going => format!("{} mines left", mines as i64 - flags as i64),
            State::Won => format!("Cleared in {}", clock(self.seconds() as u32)),
            State::Lost(_) => "That was a mine".into(),
        };
        let best = self.best[self.size];
        let mut about = vec![
            Item::Text {
                text: format!("{}   {said}", clock(self.seconds() as u32)),
                size: 17.0,
                dim: false,
                middle: true,
            },
            Item::Chips {
                title: String::new(),
                list: (SIZES.iter().enumerate())
                    .map(|(i, s)| (s.0.into(), i == self.size, (SIZE, i as i64)))
                    .collect(),
            },
        ];
        let mut v = View {
            title: "Mines".into(),
            actions: vec![
                (if self.flags { "star" } else { "marker" }, (DO, FLAG)),
                ("replay", (DO, AGAIN)),
            ],
            ..Default::default()
        };
        if cx.wide {
            if let Some(b) = best {
                about.push(Item::info("timer", "Best time", clock(b)));
            }
            about.push(Item::switch(
                "star",
                "Taps put flags",
                "Holding a place always does",
                self.flags,
                (DO, FLAG),
            ));
            (v.body, v.side, v.side_part) = (vec![field], about, 36);
        } else {
            about.push(field);
            if let Some(b) = best {
                about.push(Item::text(format!("Best time {}", clock(b))));
            }
            v.body = about;
        }
        v
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            (OPEN, i) if (i as usize) < self.all.len() => {
                let i = i as usize;
                if self.flags && !self.all[i].open {
                    self.flag(i);
                } else {
                    self.open(i);
                    self.done_with(cx);
                }
            }
            (DO, AGAIN) => self.again(),
            (DO, FLAG) => self.flags ^= true,
            (SIZE, n) if (n as usize) < SIZES.len() => {
                self.size = n as usize;
                self.again();
                self.save(cx);
            }
            _ => {}
        }
    }
    fn hold(&mut self, m: Msg, _: &mut Cx) -> bool {
        let (OPEN, i) = m else { return false };
        let here = (i as usize) < self.all.len();
        if here {
            self.flag(i as usize);
        }
        here
    }
    /// The clock stands still while nobody looks.
    fn left(&mut self, _: &mut Cx) {
        self.gone = self.seconds();
        self.since = None;
    }
    fn every(&self) -> Option<f64> {
        (self.state == State::Going).then_some(1.0)
    }
    fn beat(&mut self, _: &mut Cx) {
        self.since.get_or_insert_with(Instant::now);
    }
    fn only_seen(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_is_never_a_mine() {
        for seed in 1..200 {
            for size in 0..SIZES.len() {
                let mut m = Mines {
                    size,
                    seed,
                    ..Default::default()
                };
                m.again();
                let first = seed as usize * 7 % m.all.len();
                m.open(first);
                assert!(m.all[first].open && m.all[first].near == 0);
                assert_eq!(m.all.iter().filter(|s| s.mine).count(), SIZES[size].3);
                assert!(!matches!(m.state, State::Lost(_)));
            }
        }
    }
    #[test]
    fn won_and_lost() {
        let mut m = Mines {
            seed: 5,
            ..Default::default()
        };
        m.open(0);
        let mine = m.all.iter().position(|s| s.mine).unwrap();
        // A flag protects, and goes again.
        m.flag(mine);
        m.open(mine);
        assert_eq!(m.state, State::Going);
        m.flag(mine);
        let mut lost = Mines {
            all: m.all.clone(),
            state: State::Going,
            ..Default::default()
        };
        lost.open(mine);
        assert_eq!(lost.state, State::Lost(mine));
        for i in 0..m.all.len() {
            if !m.all[i].mine && !m.all[i].open {
                m.open(i);
            }
        }
        assert_eq!(m.state, State::Won);
    }
    #[test]
    fn a_number_opens_what_is_around_it() {
        let mut m = Mines {
            seed: 9,
            ..Default::default()
        };
        m.open(0);
        let i = (0..m.all.len())
            .find(|i| {
                let s = m.all[*i];
                s.open
                    && s.near > 0
                    && m.around(*i)
                        .iter()
                        .any(|n| !m.all[*n].open && !m.all[*n].mine)
            })
            .unwrap();
        let shut = |m: &Mines| m.around(i).iter().filter(|n| !m.all[**n].open).count();
        let before = shut(&m);
        m.open(i);
        assert_eq!(shut(&m), before, "not without its flags");
        for n in m.around(i) {
            if m.all[n].mine {
                m.flag(n);
            }
        }
        m.open(i);
        assert_eq!(shut(&m), m.all[i].near as usize);
    }
}
