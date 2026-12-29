// SPDX-License-Identifier: AGPL-3.0-or-later
//! Alarms: when they ring, snoozing, and waking a sleeping device in time.

use chrono::{Datelike, Duration, Local, NaiveDateTime, TimeZone};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// How long snoozing lasts, and how late an alarm may still ring, such as after the device was off.
const SNOOZE: i64 = 10 * 60;
const LATE: i64 = 10 * 60;
/// It gives up after ringing this long.
const RINGS: i64 = 10 * 60;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Alarm {
    pub id: i64,
    pub hour: u32,
    pub minute: u32,
    /// One bit per weekday, Monday first. None: only once.
    pub days: u8,
    pub on: bool,
    pub label: String,
    /// It counts from here: when it was switched on, or last rang.
    pub(crate) since: i64,
    /// Snoozed until then.
    pub(crate) again: Option<i64>,
}

fn local(t: i64) -> Option<NaiveDateTime> {
    Local.timestamp_opt(t, 0).single().map(|t| t.naive_local())
}

impl Alarm {
    /// When it rings next, snoozing included.
    pub fn next(&self) -> Option<i64> {
        let usual = self.on.then(|| self.after(self.since)).flatten();
        [usual, self.again].into_iter().flatten().min()
    }
    fn after(&self, since: i64) -> Option<i64> {
        let from = local(since)?;
        (0..=8).find_map(|d| {
            let day = from.date() + Duration::days(d);
            let bit = 1 << day.weekday().num_days_from_monday();
            if self.days != 0 && self.days & bit == 0 {
                return None;
            }
            let t = day.and_hms_opt(self.hour, self.minute, 0)?;
            // Where the clock is put forward over it, it rings an hour later.
            let at = (Local.from_local_datetime(&t).earliest())
                .or_else(|| (Local.from_local_datetime(&(t + Duration::hours(1)))).earliest())?
                .timestamp();
            (at > since).then_some(at)
        })
    }
    /// "Every day", "Mon, Tue" or "Once".
    pub fn repeats(&self) -> String {
        const NAMES: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
        match self.days & 127 {
            0 => "Once".into(),
            127 => "Every day".into(),
            0b001_1111 => "Weekdays".into(),
            0b110_0000 => "Weekends".into(),
            d => (0..7)
                .filter(|i| d & 1 << i != 0)
                .map(|i| NAMES[i])
                .collect::<Vec<_>>()
                .join(", "),
        }
    }
}

/// "in 7 h 20 min", as people count: a started minute is one.
pub fn until(at: i64, now: i64) -> String {
    let m = (at - now).max(0).div_euclid(60) + i64::from((at - now).max(0) % 60 > 0);
    match (m / 1440, m / 60 % 24, m % 60) {
        (0, 0, m) => format!("in {m} min"),
        (0, h, 0) => format!("in {h} h"),
        (0, h, m) => format!("in {h} h {m} min"),
        (d, 0, _) => format!("in {d} d"),
        (d, h, _) => format!("in {d} d {h} h"),
    }
}

/// What happened since the last look.
#[derive(Debug, PartialEq)]
pub enum News {
    Rings(Alarm),
    /// The device was off, or nobody came.
    Missed(Alarm),
}

#[derive(Default)]
pub struct Alarms {
    file: PathBuf,
    pub all: Vec<Alarm>,
    /// The one that rings, and since when.
    pub ringing: Option<(i64, i64)>,
    /// Couldn't be read, so it isn't overwritten.
    broken: bool,
}

impl Alarms {
    pub fn load(state: &Path) -> Alarms {
        let file = state.join("apps/alarms.json");
        let mut a = Alarms {
            file,
            ..Default::default()
        };
        let text = match std::fs::read(&a.file) {
            Ok(t) => t,
            Err(e) => {
                a.broken = e.kind() != std::io::ErrorKind::NotFound;
                return a;
            }
        };
        let Ok(Value::Array(all)) = serde_json::from_slice(&text) else {
            a.broken = true;
            eprintln!("{}: not readable, so alarms aren't saved", a.file.display());
            return a;
        };
        let n = |v: &Value, k: &str| v[k].as_i64().unwrap_or(0);
        a.all = all
            .iter()
            .filter(|v| (0..24).contains(&n(v, "hour")) && (0..60).contains(&n(v, "minute")))
            .map(|v| Alarm {
                id: n(v, "id"),
                hour: n(v, "hour") as u32,
                minute: n(v, "minute") as u32,
                days: n(v, "days") as u8 & 127,
                on: v["on"].as_bool().unwrap_or(false),
                label: v["label"].as_str().unwrap_or("").into(),
                since: n(v, "since"),
                again: v["again"].as_i64(),
            })
            .collect();
        a.sort();
        a
    }
    fn save(&self) {
        if self.broken || self.file.as_os_str().is_empty() {
            return;
        }
        let one = |a: &Alarm| {
            json!({ "id": a.id, "hour": a.hour, "minute": a.minute, "days": a.days, "on": a.on,
                "label": a.label, "since": a.since, "again": a.again })
        };
        let all: Vec<Value> = self.all.iter().map(one).collect();
        if let Err(e) = crate::native::write(&self.file, Value::from(all).to_string().as_bytes()) {
            eprintln!("{}: {e}", self.file.display());
        }
    }
    fn sort(&mut self) {
        self.all.sort_by_key(|a| (a.hour, a.minute, a.id));
    }

    /// Keeps a new alarm (its id is 0) or a changed one, and switches it on.
    pub fn keep(&mut self, mut a: Alarm, now: i64) {
        if a.id == 0 {
            a.id = self.all.iter().map(|a| a.id).max().unwrap_or(0) + 1;
        }
        self.all.retain(|o| o.id != a.id);
        (a.on, a.since, a.again) = (true, now, None);
        a.label = a.label.trim().chars().take(80).collect();
        self.all.push(a);
        self.sort();
        self.save();
    }
    pub fn drop_one(&mut self, id: i64) {
        self.all.retain(|a| a.id != id);
        self.ringing = self.ringing.filter(|r| r.0 != id);
        self.save();
    }
    pub fn switch(&mut self, id: i64, now: i64) {
        if let Some(a) = self.all.iter_mut().find(|a| a.id == id) {
            // A snoozed one is still going to ring, so the switch ends that.
            a.on = !(a.on || a.again.is_some());
            (a.since, a.again) = (now, None);
            self.save();
        }
    }

    /// When the next one rings.
    pub fn soonest(&self) -> Option<i64> {
        self.all.iter().filter_map(Alarm::next).min()
    }

    /// Looks whether it is time. Called about once a second.
    pub fn look(&mut self, now: i64) -> Vec<News> {
        let mut news = vec![];
        if let Some((id, since)) = self.ringing
            && !(0..RINGS).contains(&(now - since))
        {
            self.ringing = None;
            news.extend(
                self.all
                    .iter()
                    .find(|a| a.id == id)
                    .cloned()
                    .map(News::Missed),
            );
        }
        let mut changed = false;
        for a in &mut self.all {
            // The clock was set back, such as when the network told the time: count from now.
            if a.since > now + 86_400 {
                (a.since, changed) = (now, true);
            }
            let Some(at) = a.next().filter(|at| *at <= now) else {
                continue;
            };
            (a.since, a.again, changed) = (now, None, true);
            a.on &= a.days != 0;
            // Of two at the same time one rings, for both.
            if now - at > LATE {
                news.push(News::Missed(a.clone()));
            } else if self.ringing.is_none() {
                self.ringing = Some((a.id, now));
                news.push(News::Rings(a.clone()));
            }
        }
        if changed {
            self.save();
        }
        news
    }
    pub fn rings(&self) -> Option<&Alarm> {
        let (id, _) = self.ringing?;
        self.all.iter().find(|a| a.id == id)
    }
    pub fn stop(&mut self) {
        self.ringing = None;
    }
    pub fn snooze(&mut self, now: i64) {
        if let Some((id, _)) = self.ringing.take()
            && let Some(a) = self.all.iter_mut().find(|a| a.id == id)
        {
            a.again = Some(now + SNOOZE);
            self.save();
        }
    }
}

/// Has the device's clock wake it a little before `at`, or not at all. This works while it sleeps, and with
/// some hardware when it is off.
#[cfg(target_os = "linux")]
pub fn wake(at: Option<i64>) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SAID: AtomicBool = AtomicBool::new(false);
    let clocks = std::fs::read_dir("/sys/class/rtc").into_iter().flatten();
    let Some(file) = (clocks.flatten().map(|e| e.path().join("wakealarm")))
        .filter(|p| p.exists())
        .min()
    else {
        return;
    };
    // Seconds from now, because that clock may be set to another time zone. An old one has to go first.
    let r = std::fs::write(&file, "0").and_then(|()| match at {
        Some(at) => {
            let now = crate::services::line::now();
            std::fs::write(&file, format!("+{}", (at - now - 15).max(2)))
        }
        None => Ok(()),
    });
    if let Err(e) = r
        && at.is_some()
        && !SAID.swap(true, Ordering::Relaxed)
    {
        eprintln!("alarms can't wake the device: {}: {e}", file.display());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(day: u32, h: u32, m: u32) -> i64 {
        // June has no change of the clocks anywhere that matters here. The 1st of June 2026 is a Monday.
        let t = chrono::NaiveDate::from_ymd_opt(2026, 6, day).unwrap();
        (Local.from_local_datetime(&t.and_hms_opt(h, m, 0).unwrap()))
            .earliest()
            .unwrap()
            .timestamp()
    }
    fn alarm(hour: u32, days: u8) -> Alarm {
        Alarm {
            hour,
            minute: 30,
            days,
            ..Default::default()
        }
    }

    #[test]
    fn when_it_rings() {
        let mut a = Alarms::default();
        a.keep(alarm(7, 0), at(1, 8, 0));
        assert_eq!(
            a.soonest(),
            Some(at(2, 7, 30)),
            "tomorrow, as today is over"
        );
        a.keep(alarm(9, 0b1_0000), at(1, 8, 0));
        assert_eq!(a.all[1].next(), Some(at(5, 9, 30)), "on Friday");
        a.keep(alarm(7, 1), at(1, 7, 30));
        assert_eq!(a.all[1].next(), Some(at(8, 7, 30)), "a week later");
        assert_eq!(until(at(2, 7, 30), at(1, 8, 0)), "in 23 h 30 min");
        assert_eq!(until(61, 0), "in 2 min");
        assert_eq!(alarm(1, 0b100_0001).repeats(), "Mon, Sun");
    }

    #[test]
    fn it_rings_once_or_every_week() {
        let mut a = Alarms::default();
        a.keep(alarm(7, 0), at(1, 7, 0));
        a.keep(alarm(7, 127), at(1, 7, 0));
        assert!(a.look(at(1, 7, 29)).is_empty());
        let n = a.look(at(1, 7, 30));
        assert!(matches!(&n[..], [News::Rings(_)]), "one of them: {n:?}");
        assert!(a.look(at(1, 7, 31)).is_empty() && a.rings().is_some());
        a.stop();
        assert_eq!((a.all[0].on, a.all[1].on), (false, true));
        assert_eq!(a.soonest(), Some(at(2, 7, 30)));
    }

    #[test]
    fn snoozing_and_nobody_there() {
        let mut a = Alarms::default();
        a.keep(alarm(7, 0), at(1, 7, 0));
        a.look(at(1, 7, 30));
        a.snooze(at(1, 7, 32));
        assert_eq!((a.soonest(), a.rings()), (Some(at(1, 7, 42)), None));
        assert!(matches!(a.look(at(1, 7, 42))[..], [News::Rings(_)]));
        assert!(matches!(a.look(at(1, 7, 52))[..], [News::Missed(_)]));
        assert_eq!((a.soonest(), a.rings()), (None, None));
        // Switching a snoozed one off ends it.
        a.switch(1, at(1, 8, 0));
        a.look(at(2, 7, 30));
        a.snooze(at(2, 7, 30));
        a.switch(1, at(2, 7, 31));
        assert_eq!(a.soonest(), None);
    }

    #[test]
    fn off_while_it_should_have_rung() {
        let mut a = Alarms::default();
        a.keep(alarm(7, 127), at(1, 7, 0));
        assert!(matches!(a.look(at(3, 12, 0))[..], [News::Missed(_)]));
        assert_eq!(a.soonest(), Some(at(4, 7, 30)));
        // A few minutes late is better than never.
        assert!(matches!(a.look(at(4, 7, 35))[..], [News::Rings(_)]));
    }

    #[test]
    fn alarms_stay() {
        let d = std::env::temp_dir().join(format!("pshell-alarms-{}", std::process::id()));
        let mut a = Alarms::load(&d);
        a.keep(
            Alarm {
                label: " Work ".into(),
                ..alarm(7, 3)
            },
            at(1, 8, 0),
        );
        assert_eq!(Alarms::load(&d).all, a.all);
        assert_eq!(a.all[0].label, "Work");
        std::fs::write(d.join("apps/alarms.json"), "{oops").unwrap();
        let mut b = Alarms::load(&d);
        b.keep(alarm(1, 0), 0);
        let kept = std::fs::read_to_string(d.join("apps/alarms.json")).unwrap();
        assert_eq!(kept, "{oops", "not overwritten");
        std::fs::remove_dir_all(d).unwrap();
    }
}
