// SPDX-License-Identifier: AGPL-3.0-or-later
//! The alarms of the clock, and what shows while one rings. They share [`Alarms`](crate::services::alarms::Alarms)
//! in `Cx`.

use super::*;
use crate::services::alarms::{Alarm, until};
use crate::services::line::now;
use chrono::Timelike;

const ONE: u16 = 1; // switches it
const EDIT: u16 = 2;
const DO: u16 = 3;
const STEP: u16 = 4; // minutes more or less
const DAY: u16 = 5;
const HOUR: u16 = 6;
const MINUTE: u16 = 7;
const LABEL: u16 = 1;

fn time(h: u32, m: u32, cx: &Cx) -> String {
    if cx.cfg.on("clock24") {
        format!("{h:02}:{m:02}")
    } else {
        let half = if h < 12 { "AM" } else { "PM" };
        format!("{}:{m:02} {half}", (h + 11) % 12 + 1)
    }
}
fn big(text: impl Into<String>, size: f32, dim: bool) -> Item {
    Item::Text {
        text: text.into(),
        size,
        dim,
        middle: true,
    }
}

/// The list, and a page to change one.
#[derive(Default)]
pub struct List {
    edit: Option<Alarm>,
}
impl List {
    fn page(&self, a: &Alarm, cx: &Cx) -> View {
        let step = |by: i64, name: &str| Cell {
            text: name.into(),
            look: Look::Tonal,
            msg: Some((STEP, by)),
            ..Default::default()
        };
        let slide = |title: &str, v: u32, most: u32, kind| Item::Slide {
            glyph: "schedule",
            title: title.into(),
            shown: v.to_string(),
            value: v as f32 / most as f32,
            msg: (kind, 0),
        };
        let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        let mut buttons = vec![("Save".into(), Look::Filled, (DO, 1))];
        if a.id != 0 {
            buttons.insert(0, ("Delete".into(), Look::Danger, (DO, 2)));
        }
        View {
            title: if a.id == 0 { "New alarm" } else { "Alarm" }.into(),
            back: true,
            body: vec![
                big(time(a.hour, a.minute, cx), 52.0, false),
                Item::Cells {
                    cols: 4,
                    high: 48.0,
                    gap: 8.0,
                    list: vec![
                        step(-60, "−1 h"),
                        step(60, "+1 h"),
                        step(-1, "−1 min"),
                        step(1, "+1 min"),
                    ],
                },
                slide("Hour", a.hour, 23, HOUR),
                slide("Minute", a.minute, 59, MINUTE),
                Item::Chips {
                    title: format!("Repeat: {}", a.repeats()),
                    list: (days.iter().enumerate())
                        .map(|(i, d)| (d.to_string(), a.days & 1 << i != 0, (DAY, i as i64)))
                        .collect(),
                },
                Item::Field {
                    id: LABEL,
                    hint: "Label".into(),
                    text: a.label.clone(),
                    secret: false,
                    lines: 1,
                    digits: false,
                },
                Item::Buttons(buttons),
            ],
            ..Default::default()
        }
    }
}
impl App for List {
    fn opened(&mut self, _: &str, _: &mut Cx) {
        self.edit = None;
    }
    fn view(&mut self, cx: &Cx) -> View {
        if let Some(a) = &self.edit {
            return self.page(a, cx);
        }
        let row = |a: &Alarm| {
            let mut sub = match a.next() {
                Some(at) => format!("{}, {}", a.repeats(), until(at, now())),
                None => "Off".into(),
            };
            if !a.label.is_empty() {
                sub = format!("{} · {sub}", a.label);
            }
            Item::Row(Row {
                glyph: "schedule",
                title: time(a.hour, a.minute, cx),
                sub,
                end: End::Buttons(vec![("edit", (EDIT, a.id))]),
                msg: Some((ONE, a.id)),
                on: a.next().is_some(),
                tall: true,
                ..Default::default()
            })
        };
        View {
            title: "Alarms".into(),
            back: true,
            body: cx.alarms.all.iter().map(row).collect(),
            fab: Some(("add", (EDIT, 0))),
            empty: (cx.alarms.all.is_empty()).then(|| ("schedule", "No alarms yet".into())),
            ..Default::default()
        }
    }
    fn tap(&mut self, (kind, n): Msg, cx: &mut Cx) {
        match (kind, &mut self.edit) {
            (ONE, _) => cx.alarms.switch(n, now()),
            (EDIT, e) => {
                let old = cx.alarms.all.iter().find(|a| a.id == n).cloned();
                // A new one starts at the next full hour.
                *e = old.or_else(|| {
                    Some(Alarm {
                        hour: (chrono::Local::now().hour() + 1) % 24,
                        ..Default::default()
                    })
                });
                cx.out.push(Out::Top);
            }
            (STEP, Some(a)) => {
                let m = (a.hour * 60 + a.minute) as i64 + n;
                let m = m.rem_euclid(1440) as u32;
                (a.hour, a.minute) = (m / 60, m % 60);
            }
            (DAY, Some(a)) => a.days ^= 1 << n.clamp(0, 6),
            (DO, Some(a)) => {
                if n == 2 {
                    cx.alarms.drop_one(a.id);
                } else {
                    cx.alarms.keep(a.clone(), now());
                }
                self.edit = None;
                cx.focus(None);
            }
            _ => {}
        }
    }
    fn slide(&mut self, (kind, _): Msg, v: f32, _: bool, _: &mut Cx) {
        if let Some(a) = &mut self.edit {
            match kind {
                HOUR => a.hour = (v * 23.0).round().clamp(0.0, 23.0) as u32,
                _ => a.minute = (v * 59.0).round().clamp(0.0, 59.0) as u32,
            }
        }
    }
    fn text(&mut self, _: u16, t: String, _: &mut Cx) {
        if let Some(a) = &mut self.edit {
            a.label = t;
        }
    }
    fn back(&mut self, cx: &mut Cx) -> bool {
        cx.focus(None);
        if self.edit.take().is_none() {
            cx.out.push(Out::Go("clock", String::new()));
        }
        true
    }
    /// So that "in 5 min" stays true.
    fn every(&self) -> Option<f64> {
        Some(10.0)
    }
}

/// What shows while an alarm rings, over the lock screen too.
#[derive(Default)]
pub struct Ring;
impl App for Ring {
    fn view(&mut self, cx: &Cx) -> View {
        let t = chrono::Local::now();
        let label = cx.alarms.rings().map_or("", |a| a.label.as_str());
        let button = |text: &str, look, n| Cell {
            text: text.into(),
            look,
            msg: Some((DO, n)),
            ..Default::default()
        };
        View {
            body: vec![
                Item::Gap((cx.size.1 * 0.12).min(110.0)),
                big(time(t.hour(), t.minute(), cx), 64.0, false),
                big(if label.is_empty() { "Alarm" } else { label }, 20.0, true),
                // On a small phone the buttons have to fit below.
                Item::Gap((cx.size.1 * 0.6 - 240.0).clamp(12.0, 220.0)),
                Item::Cells {
                    cols: 2,
                    high: 76.0,
                    gap: 24.0,
                    list: vec![
                        button("Snooze", Look::Tonal, 0),
                        button("Stop", Look::Filled, 1),
                    ],
                },
            ],
            ..Default::default()
        }
    }
    fn tap(&mut self, (_, n): Msg, cx: &mut Cx) {
        if n == 1 {
            cx.alarms.stop();
        } else {
            cx.alarms.snooze(now());
        }
        cx.out.push(Out::Close);
    }
    /// Nobody came, and it gave up.
    fn beat(&mut self, cx: &mut Cx) {
        if cx.alarms.rings().is_none() {
            cx.out.push(Out::Close);
        }
    }
    /// Whatever else came in front: it rings again later, rather than being lost.
    fn left(&mut self, cx: &mut Cx) {
        cx.alarms.snooze(now());
    }
    fn every(&self) -> Option<f64> {
        Some(1.0)
    }
}
