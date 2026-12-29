// SPDX-License-Identifier: AGPL-3.0-or-later
//! Clock, timer and stopwatch share one monotonic time source. No background animation.
use super::*;
use chrono::Timelike;
pub(super) const ID: &str = "@clock";

/// Not a page of the clock itself: it opens the list.
const ALARMS: usize = 3;

#[derive(Clone, Copy, PartialEq)]
enum Button {
    Tab(usize),
    Adjust(i32),
    Start,
    Reset,
}
use Button::*;

pub(super) struct Clock {
    tab: usize,
    minutes: i32,
    pub(super) end: Option<f64>,
    paused: Option<f64>,
    rang: bool,
    pub(super) start: Option<f64>,
    elapsed: f64,
    hits: Vec<(Rect, Button)>,
    held: Option<(i32, Button)>,
    display: Rect,
    last: String,
    face: Surface,
}
impl Default for Clock {
    fn default() -> Self {
        Self {
            tab: 0,
            minutes: 5,
            end: None,
            paused: None,
            rang: false,
            start: None,
            elapsed: 0.,
            hits: vec![],
            held: None,
            display: Rect::default(),
            last: String::new(),
            face: Surface::default(),
        }
    }
}
fn duration(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h == 0 {
        format!("{m:02}:{s:02}")
    } else {
        format!("{h}:{m:02}:{s:02}")
    }
}
impl Clock {
    fn press(&mut self, b: Button, t: f64) {
        match b {
            Tab(i) => self.tab = i,
            Adjust(by) => {
                self.minutes = (self.minutes + by).clamp(1, 1439);
                self.rang = false
            }
            Start if self.tab == 1 => {
                self.rang = false;
                if let Some(end) = self.end.take() {
                    self.paused = Some((end - t).max(0.))
                } else {
                    self.end = Some(t + self.paused.take().unwrap_or((self.minutes * 60) as f64))
                }
            }
            Start => {
                if let Some(at) = self.start.take() {
                    self.elapsed += t - at
                } else {
                    self.start = Some(t)
                }
            }
            Reset if self.tab == 1 => {
                self.end = None;
                self.paused = None;
                self.rang = false
            }
            Reset => {
                self.elapsed = 0.;
                self.start = None
            }
        }
    }
    fn read(&self, t: f64) -> String {
        if self.tab == 1 {
            if self.rang {
                return "Time’s up".into();
            }
            let left = self
                .end
                .map(|e| e - t)
                .or(self.paused)
                .unwrap_or((self.minutes * 60) as f64);
            duration(left.ceil() as u64)
        } else {
            let ds = ((self.elapsed + self.start.map_or(0., |a| t - a)) * 10.) as u64;
            format!("{:02}:{:02}.{}", ds / 600, ds / 10 % 60, ds % 10)
        }
    }
}
/// What is known about the alarms already.
#[derive(Default)]
pub(super) struct Bell {
    looked: f64,
    rings: bool,
    next: Option<i64>,
}
/// The sound of an alarm, which goes on until it is stopped.
const RING: &str = crate::services::sounds::ALARM;

impl Launcher {
    /// Whether an alarm is due, about once a second.
    pub(super) fn alarm_tick(&mut self, now: i64) {
        if (0.0..1.0).contains(&(self.clock - self.bell.looked)) && self.bell.looked > 0.0 {
            return;
        }
        self.bell.looked = self.clock;
        self.alarms_look(now);
    }
    pub(super) fn alarms_look(&mut self, now: i64) {
        use crate::services::alarms::News;
        for n in self.alarms.look(now) {
            match n {
                News::Rings(_) => {
                    self.stay_lit();
                    // Opened again it would be left first, and that snoozes.
                    if self.front() != Some("@ring") {
                        self.show("ring", "");
                    }
                }
                News::Missed(a) => {
                    let time = format!("{}:{:02}", a.hour, a.minute);
                    let body = if a.label.is_empty() {
                        time
                    } else {
                        format!("{time} · {}", a.label)
                    };
                    self.local_note("Clock", "clock", "Missed alarm", &body);
                }
            }
        }
        let rings = self.alarms.rings().is_some();
        if rings {
            self.stay_lit();
        }
        if rings != self.bell.rings {
            self.bell.rings = rings;
            // It is there to wake somebody: not even Do not disturb keeps it quiet.
            self.actions.push(if rings {
                Action::Sound(RING, true)
            } else {
                Action::Quiet(RING)
            });
        }
        let next = self.alarms.soonest();
        if next != self.bell.next {
            self.bell.next = next;
            self.actions.push(Action::Wake(next));
        }
    }
    #[cfg(target_os = "linux")]
    pub fn clock_wait(&self) -> f64 {
        if self.front() == Some(ID) && self.watch.tab == 2 && self.watch.start.is_some() {
            0.1
        } else {
            self.host_wait().min(self.lock_wait()).min(self.desk_wait())
        }
    }
    pub(super) fn timepiece_tick(&mut self, t: f64) {
        if self.watch.end.is_some_and(|e| t >= e) {
            self.watch.end = None;
            self.watch.rang = true;
            self.note(Note {
                urgent: true,
                id: u32::MAX,
                app: "Clock".into(),
                from: "clock".into(),
                title: crate::tongue::say("Timer finished"),
                body: crate::tongue::say(&duration((self.watch.minutes * 60) as u64)),
                opens: false,
            });
            if self.front() == Some(ID) && self.watch.tab == 1 {
                self.draw_clock()
            }
        }
        if self.front() == Some(ID) && (self.watch.tab != 0 || self.watch.last != self.now) {
            self.clock_display(t)
        }
    }
    pub(super) fn clock_touch(&mut self, event: Touch, id: i32, x: f32, y: f32) {
        let hit = self
            .watch
            .hits
            .iter()
            .find(|(r, _)| r.has(x, y))
            .map(|&(_, b)| (id, b));
        if event == Touch::Down {
            self.watch.held = hit
        }
        if matches!(event, Touch::Cancel | Touch::Up)
            && let Some((finger, b)) = self.watch.held
            && finger == id
        {
            self.watch.held = None;
            if event == Touch::Up && hit == Some((id, b)) {
                if b == Tab(ALARMS) {
                    return self.show("alarms", "");
                }
                self.watch.press(b, self.clock);
                self.draw_clock();
            }
        }
    }
    pub(super) fn draw_clock(&mut self) {
        if self.front() != Some(ID) {
            return;
        }
        let area = self.app_area();
        let k = self.k;
        let dp = |x: f32| (x * k).round() as i32;
        let watch = &mut self.watch;
        let t = &self.theme;
        let s = &mut self.layers[Id::App as usize].s;
        if (s.w, s.h) != (self.w, self.h) {
            *s = Surface::new(self.w, self.h)
        }
        self.head_fade = area.y + area.h / 2;
        steel::page(s, area, self.head_fade, t);
        watch.hits.clear();
        watch.last.clear();
        let w = (area.w - dp(28.)).min(dp(480.));
        let x = (area.w - w) / 2;
        let bottom = area.y + area.h - dp(64.);
        let bar = Rect::new(x, bottom - dp(4.), w, dp(56.));
        steel::plate(s, bar, [bar.h as f32 / 2.; 4], t.container_high, t, k);
        let mut button = |r: Rect, title: &str, button: Button, active: bool| {
            let round = [r.h as f32 / 2.; 4];
            let fg = match (button, active) {
                (Tab(_), false) => t.text_dim,
                (Tab(_), true) => {
                    steel::lit(s, r, round, t, k);
                    t.on_primary
                }
                (_, true) => {
                    steel::raised(s, r, round[0], t, k);
                    t.on_primary
                }
                _ => {
                    steel::plate(s, r, round, t.plate, t, k);
                    t.text
                }
            };
            let size = (14. * k).min(r.w as f32 / 5.8);
            let line = self.text.line(title, size, Weight::Medium, r.w as f32);
            let (cx, cy) = r.middle();
            self.text.draw(
                s,
                &line,
                cx - line.width / 2.,
                cy + size * 0.35,
                0xff000000 | fg,
            );
            watch.hits.push((r, button));
        };
        let tabs = [
            ("Clock", 0),
            ("Alarm", ALARMS),
            ("Timer", 1),
            ("Stopwatch", 2),
        ];
        for (at, (title, i)) in tabs.into_iter().enumerate() {
            button(
                Rect::new(
                    x + dp(4.) + at as i32 * (w - dp(8.)) / 4,
                    bottom,
                    (w - dp(8.)) / 4,
                    dp(48.),
                ),
                title,
                Tab(i),
                watch.tab == i,
            )
        }
        let mut limit = bottom - dp(10.);
        if watch.tab != 0 {
            let running = if watch.tab == 1 {
                watch.end.is_some()
            } else {
                watch.start.is_some()
            };
            limit -= dp(58.);
            button(
                Rect::new(x, limit, w / 2 - dp(4.), dp(50.)),
                if running { "Pause" } else { "Start" },
                Start,
                true,
            );
            button(
                Rect::new(x + w / 2 + dp(4.), limit, w / 2 - dp(4.), dp(50.)),
                "Reset",
                Reset,
                false,
            );
            if watch.tab == 1 && watch.end.is_none() && watch.paused.is_none() {
                limit -= dp(56.);
                for (i, by) in [-1, 1, 5, 15].into_iter().enumerate() {
                    button(
                        Rect::new(x + i as i32 * w / 4, limit, w / 4 - dp(4.), dp(48.)),
                        &format!("{by:+} min"),
                        Adjust(by),
                        false,
                    );
                }
            }
        }
        let h = limit - area.y;
        if watch.tab == 0 {
            let d = (h - dp(118.)).min(w - dp(32.)).min(dp(330.)).max(0);
            let y = area.y + (h - d - dp(92.)) / 2;
            watch.display = Rect::new(x, y, w, d + dp(92.));
            if d > 0 {
                watch.face = dial(d, t)
            } else {
                watch.face = Surface::default()
            }
        } else {
            let dh = (h - dp(24.)).min(dp(210.)).max(h.min(dp(60.)));
            watch.display = Rect::new(x, area.y + (h - dh) / 2, w, dh);
        }
        self.clock_display(self.clock);
        self.draw_frame();
        self.drew(Id::App, area);
    }
    fn clock_display(&mut self, now: f64) {
        let watch = &mut self.watch;
        let value = if watch.tab == 0 {
            self.now.clone()
        } else {
            watch.read(now)
        };
        if watch.last == value {
            return;
        }
        watch.last = value.clone();
        let r = watch.display;
        let s = &mut self.layers[Id::App as usize].s;
        let t = &self.theme;
        let k = self.k;
        steel::page(s, r, self.head_fade, t);
        let (cx, cy) = r.middle();
        let mut y = cy;
        if watch.tab == 0 {
            let d = watch.face.w;
            if d > 0 {
                s.draw(&watch.face, watch.face.bounds(), (self.w - d) / 2, r.y, 1.);
                let n = chrono::Local::now();
                let (hour, minute) = if std::env::var_os("PSHELL_STILL").is_some() {
                    // In a picture, the time that the rest of it shows.
                    let (h, m) = self.now.split_once(':').unwrap_or(("12", "0"));
                    (h.parse().unwrap_or(12), m.parse().unwrap_or(0))
                } else {
                    (n.hour(), n.minute())
                };
                let mid = (r.y + d / 2) as f32;
                let d = d as f32;
                for (turn, from, to, thick, c) in [
                    (
                        (hour as f32 + minute as f32 / 60.) / 12.,
                        0.0,
                        0.23,
                        0.040,
                        t.text,
                    ),
                    (minute as f32 / 60., 0.0, 0.345, 0.028, t.text),
                ] {
                    hand(
                        s,
                        (cx, mid),
                        turn,
                        (from * d, to * d),
                        thick * d,
                        0xff000000 | c,
                    );
                }
                let r = (0.035 * d) as i32;
                let b = Rect::new(cx as i32 - r, mid as i32 - r, 2 * r, 2 * r);
                steel::lit(s, b, [r as f32; 4], t, k);
            }
            y = (r.y + d) as f32 + 40. * k;
            let date = format!("{}, {}", self.date.0, self.date.1);
            let line = self.text.line(&date, 16. * k, Weight::Regular, r.w as f32);
            self.text.draw(
                s,
                &line,
                cx - line.width / 2.,
                y + 46. * k,
                0xff000000 | t.text_dim,
            );
        }
        if watch.tab == 0 {
            let size = 46. * k;
            let line = self.text.line(&value, size, Weight::Strong, r.w as f32);
            self.text.draw(
                s,
                &line,
                cx - line.width / 2.,
                y + size * 0.35,
                0xff000000 | t.text,
            );
        } else {
            let high = (r.h as f32 - 12. * k).max(1.);
            let wide = (high / 5.2).min((r.w as f32 - 12. * k) / steel::digits_width(&value, 1.));
            let all = steel::digits_width(&value, wide);
            let (c, drop) = metal_ink(t, false);
            steel::digits(
                s,
                &value,
                (cx - all / 2., cy - high / 2.),
                wide,
                high,
                c,
                drop,
            );
        }
        self.drew(Id::App, r);
    }
}
/// The clock's face: a ring of steel around a plate, with a mark for every hour.
fn dial(d: i32, t: &Theme) -> Surface {
    let mut s = Surface::new(d, d);
    let k = d as f32 / 300.;
    let m = (10. * k) as i32;
    let ring = Rect::new(m, m, d - 2 * m, d - 2 * m);
    s.soft_shadow(
        ring,
        ring.w as f32 / 2.,
        9. * k,
        (3. * k) as i32,
        if t.dark { 0.5 } else { 0.2 },
    );
    steel::lit(&mut s, ring, [ring.w as f32 / 2.; 4], t, k);
    let w = (13. * k) as i32;
    let face = Rect::new(m + w, m + w, ring.w - 2 * w, ring.h - 2 * w);
    steel::groove(&mut s, face, face.w as f32 / 2., t, k);
    let inner = Rect::new(face.x + 1, face.y + 1, face.w - 2, face.h - 2);
    steel::plate(&mut s, inner, [inner.w as f32 / 2.; 4], t.plate, t, k);
    let mid = d as f32 / 2.;
    for i in 0..12 {
        let long = if i % 3 == 0 { 0.075 } else { 0.045 };
        let c = if i % 3 == 0 { t.text } else { t.outline };
        let far = 0.395 * d as f32;
        let line = (if i % 3 == 0 { 0.022 } else { 0.014 }) * d as f32;
        hand(
            &mut s,
            (mid, mid),
            i as f32 / 12.,
            (far - long * d as f32, far),
            line,
            0xff000000 | c,
        );
    }
    s
}
/// A line with round ends that points to a part of a turn, from one distance to another.
fn hand(s: &mut Surface, mid: (f32, f32), turn: f32, along: (f32, f32), thick: f32, c: u32) {
    let (sin, cos) = (turn * std::f32::consts::TAU).sin_cos();
    let at = |r: f32| (mid.0 + sin * r, mid.1 - cos * r);
    let (a, b) = (at(along.0), at(along.1));
    let (dx, dy, r) = (b.0 - a.0, b.1 - a.1, thick / 2.);
    let long = (dx * dx + dy * dy).max(1e-3);
    let area = Rect::new(
        (a.0.min(b.0) - r) as i32 - 1,
        (a.1.min(b.1) - r) as i32 - 1,
        (dx.abs() + thick) as i32 + 4,
        (dy.abs() + thick) as i32 + 4,
    )
    .clip(&s.bounds());
    for y in area.y..area.y + area.h {
        for x in area.x..area.x + area.w {
            let (px, py) = (x as f32 + 0.5 - a.0, y as f32 + 0.5 - a.1);
            let t = ((px * dx + py * dy) / long).clamp(0., 1.);
            let d = (px - dx * t).hypot(py - dy * t) - r;
            let cover = (0.5 - d).clamp(0., 1.);
            if cover > 0. {
                let i = (y * s.w + x) as usize;
                s.px[i] = crate::draw::surface::over(color(c, cover), s.px[i]);
            }
        }
    }
}
#[test]
fn pause_resume() {
    let mut c = Clock::default();
    c.press(Tab(1), 0.);
    c.press(Start, 1.);
    c.press(Start, 21.);
    assert_eq!(c.read(80.), "04:40");
    c.press(Start, 90.);
    assert_eq!(c.read(100.), "04:30");
    c.press(Tab(2), 100.);
    c.press(Start, 100.);
    c.press(Start, 102.5);
    assert_eq!(c.read(150.), "00:02.5");
}
