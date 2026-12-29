// SPDX-License-Identifier: AGPL-3.0-or-later
//! Things to do. Kept in `apps/tasks.json` as `[{"text": …, "done": …, "star": …, "due": "2026-12-31"}]`; the widget
//! reads the same file.
use super::*;
use crate::tongue::mine;
use chrono::{Datelike, NaiveDate, TimeDelta};
use serde_json::{Value, json};
use std::path::Path;

const SHOW: u16 = 1;
const TICK: u16 = 2;
const OPEN: u16 = 3;
const DO: u16 = 4;
const DUE: u16 = 5;
const NEW: u16 = 1;
const TEXT: u16 = 2;

const DELETE: i64 = 0;
const STAR: i64 = 1;
const CLEAR: i64 = 2;
const SURE: i64 = 3;
const NOT: i64 = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct Task {
    pub text: String,
    pub done: bool,
    star: bool,
    pub due: Option<NaiveDate>,
}

/// None when that is no list of tasks.
pub fn read(text: &str) -> Option<Vec<Task>> {
    let all: Vec<Value> = serde_json::from_str(text).ok()?;
    let on = |v: &Value, k: &str| v[k].as_bool().unwrap_or(false);
    Some(
        all.iter()
            .filter_map(|v| {
                Some(Task {
                    text: Some(v["text"].as_str()?.trim().to_owned()).filter(|t| !t.is_empty())?,
                    done: on(v, "done"),
                    star: on(v, "star"),
                    due: v["due"].as_str().and_then(|d| d.parse().ok()),
                })
            })
            .collect(),
    )
}
/// What is still to do: the oldest day first, then what has none, and what matters before the rest.
pub fn open(all: &[Task]) -> Vec<usize> {
    let mut l: Vec<usize> = (0..all.len()).filter(|i| !all[*i].done).collect();
    l.sort_by_key(|i| (all[*i].due.unwrap_or(NaiveDate::MAX), !all[*i].star));
    l
}
/// The same for the widget, from the file.
pub fn left(dir: &Path) -> Option<Vec<Task>> {
    let all = read(&std::fs::read_to_string(dir.join("apps/tasks.json")).ok()?)?;
    Some(open(&all).into_iter().map(|i| all[i].clone()).collect())
}
/// Ticks one off, from the widget. What this app doesn't know in the file stays as it is.
pub fn tick(dir: &Path, task: &Task) -> std::io::Result<()> {
    let file = dir.join("apps/tasks.json");
    let mut all: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(&file)?)?;
    let one = |v: &Value| read(&json!([v]).to_string()).is_some_and(|l| l.first() == Some(task));
    if let Some(v) = all.iter_mut().find(|v| one(v)) {
        v["done"] = true.into();
        super::write(&file, Value::Array(all).to_string().as_bytes())?;
    }
    Ok(())
}
/// "Today", "Friday" or "4 Jan".
pub fn when(d: NaiveDate, today: NaiveDate) -> String {
    match (d - today).num_days() {
        i64::MIN..=-2 => format!("Late, {}", d.format("%-d %b")),
        -1 => "Yesterday".into(),
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        2..=6 => d.format("%A").to_string(),
        _ if d.year() == today.year() => d.format("%-d %b").to_string(),
        _ => d.format("%-d %b %Y").to_string(),
    }
}

#[derive(Default)]
pub struct Tasks {
    all: Vec<Task>,
    read: bool,
    /// The file makes no sense: then it isn't touched.
    broken: bool,
    /// 0 everything, 1 today, 2 what matters, 3 what is done.
    show: i64,
    new: String,
    now: Option<usize>,
    changed: bool,
    sure: bool,
}

impl Tasks {
    fn load(&mut self, cx: &Cx) {
        if std::mem::replace(&mut self.read, true) {
            return;
        }
        if let Some(t) = cx.load("tasks") {
            match read(&t) {
                Some(l) => self.all = l,
                None => self.broken = true,
            }
        }
    }
    fn save(&mut self, cx: &mut Cx) {
        if !std::mem::take(&mut self.changed) || self.broken {
            return;
        }
        let v: Vec<Value> = (self.all.iter().filter(|t| !t.text.trim().is_empty()))
            .map(|t| {
                let mut v = json!({"text": t.text, "done": t.done, "star": t.star});
                if let Some(d) = t.due {
                    v["due"] = d.to_string().into();
                }
                v
            })
            .collect();
        cx.store("tasks", &Value::Array(v).to_string());
    }
    fn close(&mut self, cx: &mut Cx) {
        if let Some(i) = self.now.take()
            && self.all[i].text.trim().is_empty()
        {
            self.all.remove(i);
            self.changed = true;
        }
        self.sure = false;
        cx.focus(None);
        self.save(cx);
    }
    fn shown(&self, today: NaiveDate) -> Vec<usize> {
        match self.show {
            3 => (0..self.all.len())
                .rev()
                .filter(|i| self.all[*i].done)
                .collect(),
            n => open(&self.all)
                .into_iter()
                .filter(|i| {
                    let t = &self.all[*i];
                    n == 0 || n == 1 && t.due.is_some_and(|d| d <= today) || n == 2 && t.star
                })
                .collect(),
        }
    }
    /// The days one can choose with a tap.
    fn days(today: NaiveDate) -> [(&'static str, Option<NaiveDate>); 5] {
        let add = |n| Some(today + TimeDelta::days(n));
        // Saturday, and on a weekend the one after it.
        let end = match today.weekday().num_days_from_monday() as i64 {
            n @ 0..=4 => 5 - n,
            n => 12 - n,
        };
        [
            ("No day", None),
            ("Today", add(0)),
            ("Tomorrow", add(1)),
            ("Weekend", add(end)),
            ("In a week", add(7)),
        ]
    }
    fn one(&self, i: usize, today: NaiveDate) -> View {
        let t = &self.all[i];
        View {
            back: true,
            actions: vec![("delete", (DO, DELETE))],
            body: vec![
                Item::Field {
                    id: TEXT,
                    hint: "What is to do".into(),
                    text: t.text.clone(),
                    secret: false,
                    lines: 4,
                    digits: false,
                },
                Item::switch("check", "Done", "", t.done, (TICK, i as i64)),
                Item::switch(
                    "star",
                    "Important",
                    "Comes before the rest of its day",
                    t.star,
                    (DO, STAR),
                ),
                Item::Chips {
                    title: "Day".into(),
                    list: (Self::days(today).iter().enumerate())
                        .map(|(n, (name, d))| ((*name).into(), *d == t.due, (DUE, n as i64)))
                        .collect(),
                },
                Item::text(
                    t.due
                        .map_or_else(String::new, |d| d.format("%A, %-d %B %Y").to_string()),
                ),
            ],
            ..Default::default()
        }
    }
}

impl App for Tasks {
    fn opened(&mut self, _: &str, cx: &mut Cx) {
        // The widget may have ticked one off meanwhile.
        if self.now.is_none() && !self.changed {
            self.read = false;
        }
        self.load(cx);
    }
    fn view(&mut self, cx: &Cx) -> View {
        self.load(cx);
        let today = agenda::now().date();
        if let Some(i) = self.now {
            return self.one(i, today);
        }
        let mut v = View {
            title: "Tasks".into(),
            ..Default::default()
        };
        if self.broken {
            v.empty = Some((
                "check",
                "The file with the tasks can't be read. It was left as it is.".into(),
            ));
            return v;
        }
        v.body.push(Item::Field {
            id: NEW,
            hint: "Add a task".into(),
            text: self.new.clone(),
            secret: false,
            lines: 1,
            digits: false,
        });
        v.body.push(Item::Chips {
            title: String::new(),
            list: ["All", "Today", "Important", "Done"]
                .iter()
                .enumerate()
                .map(|(i, n)| ((*n).into(), self.show == i as i64, (SHOW, i as i64)))
                .collect(),
        });
        let shown = self.shown(today);
        for i in &shown {
            let t = &self.all[*i];
            v.body.push(Item::Row(Row {
                glyph: if t.star { "star" } else { "" },
                title: mine(t.text.lines().next().unwrap_or("")),
                sub: t.due.map(|d| when(d, today)).unwrap_or_default(),
                end: End::Buttons(vec![(
                    if t.done { "undo" } else { "check" },
                    (TICK, *i as i64),
                )]),
                msg: Some((OPEN, *i as i64)),
                ..Default::default()
            }));
        }
        if shown.is_empty() {
            v.body.push(Item::Gap(24.0));
            v.body.push(Item::Text {
                text: [
                    "Nothing to do",
                    "Nothing for today",
                    "Nothing important",
                    "Nothing is done yet",
                ][self.show.clamp(0, 3) as usize]
                    .into(),
                size: 16.0,
                dim: true,
                middle: true,
            });
        } else if self.show == 3 {
            v.actions = vec![("delete", (DO, CLEAR))];
        }
        if self.sure {
            let n = self.all.iter().filter(|t| t.done).count();
            v.dialog = Some(Dialog {
                title: "Remove what is done?".into(),
                body: vec![
                    Item::text(match n {
                        1 => "One task goes for good.".into(),
                        n => format!("{n} tasks go for good."),
                    }),
                    Item::Buttons(vec![
                        ("Cancel".into(), Look::Quiet, (DO, NOT)),
                        ("Remove".into(), Look::Danger, (DO, SURE)),
                    ]),
                ],
            });
        }
        v
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        let here = |i: i64| usize::try_from(i).ok().filter(|i| *i < self.all.len());
        match m {
            (SHOW, n) => {
                self.show = n.clamp(0, 3);
                cx.out.push(Out::Top);
            }
            (TICK, i) => {
                if let Some(i) = here(i) {
                    self.all[i].done ^= true;
                    self.changed = true;
                }
            }
            (OPEN, i) => {
                self.now = here(i);
                cx.focus(None);
                cx.out.push(Out::Top);
            }
            (DUE, n) => {
                if let (Some(i), Some(d)) = (
                    self.now,
                    Self::days(agenda::now().date()).get(n.max(0) as usize),
                ) {
                    self.all[i].due = d.1;
                    self.changed = true;
                }
            }
            (DO, STAR) => {
                if let Some(i) = self.now {
                    self.all[i].star ^= true;
                    self.changed = true;
                }
            }
            (DO, DELETE) => {
                if let Some(i) = self.now.take() {
                    self.all.remove(i);
                    self.changed = true;
                }
                cx.focus(None);
            }
            (DO, CLEAR) => self.sure = true,
            (DO, NOT) => self.sure = false,
            (DO, SURE) => {
                self.all.retain(|t| !t.done);
                (self.sure, self.changed) = (false, true);
            }
            _ => {}
        }
        self.save(cx);
    }
    fn text(&mut self, f: u16, t: String, _: &mut Cx) {
        if f == NEW {
            self.new = t;
        } else if let Some(i) = self.now {
            self.all[i].text = t;
            self.changed = true;
        }
    }
    fn enter(&mut self, _: u16, cx: &mut Cx) {
        // The field stays: a list is written in one go.
        let text = std::mem::take(&mut self.new).trim().to_owned();
        if text.is_empty() {
            return cx.focus(None);
        }
        self.all.push(Task {
            text,
            done: false,
            star: self.show == 2,
            due: (self.show == 1).then(|| agenda::now().date()),
        });
        if self.show == 3 {
            self.show = 0;
        }
        self.changed = true;
        self.save(cx);
    }
    fn back(&mut self, cx: &mut Cx) -> bool {
        if std::mem::take(&mut self.sure) {
            return true;
        }
        let was = self.now.is_some();
        self.close(cx);
        was
    }
    fn every(&self) -> Option<f64> {
        self.changed.then_some(0.5)
    }
    fn beat(&mut self, cx: &mut Cx) {
        self.save(cx);
    }
    fn left(&mut self, cx: &mut Cx) {
        self.save(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_first() {
        let l = read(
            r#"[{"text":"c"},{"text":"b","due":"2027-01-02"},{"text":"x","done":true},{"text":"a","due":"2026-12-28"},
                {"text":"b1","due":"2027-01-02","star":true},{"text":"  "},{"due":"2026-12-28"}]"#,
        )
        .unwrap();
        assert_eq!(l.len(), 5);
        let names: Vec<&str> = open(&l).iter().map(|i| l[*i].text.as_str()).collect();
        assert_eq!(names, ["a", "b1", "b", "c"]);
        assert!(read("{}").is_none());
    }
    #[test]
    fn days_have_names() {
        let d = |m, d| NaiveDate::from_ymd_opt(2026, m, d).unwrap();
        let today = d(12, 28); // a Monday
        assert_eq!(when(today, today), "Today");
        assert_eq!(when(d(12, 27), today), "Yesterday");
        assert_eq!(when(d(12, 20), today), "Late, 20 Dec");
        assert_eq!(when(d(12, 31), today), "Thursday");
        assert_eq!(
            when(NaiveDate::from_ymd_opt(2027, 1, 9).unwrap(), today),
            "9 Jan 2027"
        );
        // The weekend is ahead, also on one.
        assert_eq!(Tasks::days(today)[3].1, NaiveDate::from_ymd_opt(2027, 1, 2));
        assert_eq!(
            Tasks::days(d(12, 26))[3].1,
            NaiveDate::from_ymd_opt(2027, 1, 2)
        );
        assert_eq!(
            Tasks::days(d(12, 27))[3].1,
            NaiveDate::from_ymd_opt(2027, 1, 2)
        );
    }
}
