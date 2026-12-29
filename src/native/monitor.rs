// SPDX-License-Identifier: AGPL-3.0-or-later
//! What keeps the device busy: processor, memory and heat, and the programs behind it.
use super::storage::bytes;
use super::*;
use crate::services::usage::{self, Counter, Process, Usage};
use crate::tongue::mine;
use std::sync::Mutex;

const SORT: u16 = 1;
const PICK: u16 = 2;
const DO: u16 = 3;
const CANCEL: i64 = 0;
const END: i64 = 1;
const KILL: i64 = 2;

#[derive(Default)]
pub struct Monitor {
    now: Option<Usage>,
    counter: Arc<Mutex<Counter>>,
    busy: bool,
    /// The most memory first, not the most work.
    by_memory: bool,
    /// Asks what to do with this one.
    asked: Option<Process>,
    said: String,
}
struct Looked(Usage);

impl Monitor {
    fn look(&mut self, cx: &mut Cx) {
        if std::mem::replace(&mut self.busy, true) {
            return;
        }
        let c = self.counter.clone();
        cx.work(move || Looked(c.lock().unwrap_or_else(|e| e.into_inner()).look()));
    }
}

impl App for Monitor {
    fn opened(&mut self, _: &str, cx: &mut Cx) {
        (self.asked, self.busy) = (None, false);
        self.said.clear();
        self.look(cx);
    }
    fn every(&self) -> Option<f64> {
        // The first has nothing to compare with.
        Some(if self.now.as_ref().is_some_and(|n| n.busy > 0.0) {
            2.0
        } else {
            0.4
        })
    }
    fn only_seen(&self) -> bool {
        true
    }
    fn beat(&mut self, cx: &mut Cx) {
        self.look(cx);
    }
    fn done(&mut self, r: Done, _: &mut Cx) {
        self.busy = false;
        let Ok(l) = r.downcast::<Looked>() else {
            return;
        };
        let mut u = l.0;
        if self.by_memory {
            u.all.sort_by_key(|p| std::cmp::Reverse(p.memory));
        } else {
            u.all
                .sort_by(|a, b| b.busy.total_cmp(&a.busy).then(b.memory.cmp(&a.memory)));
        }
        u.all.truncate(40);
        self.now = Some(u);
    }
    fn view(&mut self, _: &Cx) -> View {
        let mut v = View {
            title: "Monitor".into(),
            said: self.said.clone(),
            ..Default::default()
        };
        let Some(u) = self.now.as_ref().filter(|u| u.memory.1 > 0) else {
            v.empty = Some((
                "speed",
                if self.busy {
                    ""
                } else {
                    "This system doesn't say"
                }
                .into(),
            ));
            return v;
        };
        let part = |(a, b): (u64, u64)| (b > 0).then(|| a as f32 / b as f32);
        let mut tiles = vec![
            Tile {
                glyph: "speed",
                title: format!("Processor, {} cores", u.cores),
                value: format!("{:.0} %", u.busy * 100.0),
                meter: Some(u.busy),
            },
            Tile {
                glyph: "memory",
                title: format!("Memory, of {}", bytes(u.memory.1)),
                value: bytes(u.memory.0),
                meter: part(u.memory),
            },
        ];
        if u.swap.1 > 0 {
            tiles.push(Tile {
                glyph: "swap_vert",
                title: format!("Swap, of {}", bytes(u.swap.1)),
                value: bytes(u.swap.0),
                meter: part(u.swap),
            });
        }
        if let Some(t) = u.heat {
            tiles.push(Tile {
                glyph: "bolt",
                title: "Temperature".into(),
                value: format!("{t:.0} °C"),
                meter: Some((t / 100.0).min(1.0)),
            });
        }
        v.body = vec![
            Item::Tiles(tiles),
            Item::Chips {
                title: "Programs".into(),
                list: vec![
                    ("Most work".into(), !self.by_memory, (SORT, 0)),
                    ("Most memory".into(), self.by_memory, (SORT, 1)),
                ],
            },
        ];
        v.body.extend(u.all.iter().map(|p| {
            Item::Row(Row {
                glyph: if p.mine { "person" } else { "settings" },
                title: mine(&p.name),
                sub: format!("{:.0} % · {}", p.busy, bytes(p.memory)),
                msg: Some((PICK, p.id as i64)),
                ..Default::default()
            })
        }));
        if let Some(p) = &self.asked {
            let own = p.id == std::process::id() as i32;
            let (text, buttons) = if own {
                ("This is the shell itself, with its own apps.", vec![])
            } else if !p.mine {
                ("It belongs to the system or to another user.", vec![])
            } else {
                let ways = vec![
                    ("End".into(), Look::Filled, (DO, END)),
                    ("Force".into(), Look::Danger, (DO, KILL)),
                ];
                ("What isn't saved in it will be lost.", ways)
            };
            let mut all = vec![("Cancel".into(), Look::Quiet, (DO, CANCEL))];
            all.extend(buttons);
            v.dialog = Some(Dialog {
                title: mine(&p.name),
                body: vec![Item::text(text), Item::Buttons(all)],
            });
        }
        v
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        self.said.clear();
        match m {
            (SORT, n) => {
                self.by_memory = n == 1;
                self.look(cx);
            }
            (PICK, id) => {
                let all = self.now.iter().flat_map(|u| &u.all);
                self.asked = all.into_iter().find(|p| p.id as i64 == id).cloned();
            }
            (DO, what) => {
                if let Some(p) = self.asked.take().filter(|p| what != CANCEL && p.mine) {
                    let done = usage::end(&p, what == KILL);
                    let how = if done {
                        "was told to end"
                    } else {
                        "can't be ended"
                    };
                    self.said = format!("{} {how}", p.name);
                    self.look(cx);
                }
            }
            _ => self.asked = None,
        }
    }
    fn back(&mut self, _: &mut Cx) -> bool {
        self.asked.take().is_some()
    }
}
