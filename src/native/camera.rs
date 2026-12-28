// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the camera sees, and a button that keeps it.
use super::storage as disk;
use super::*;
use crate::services::camera::{self, Camera, Facing, Stream};

const DO: u16 = 1;
const SHOOT: i64 = 0;
const OTHER: i64 = 1;
const TIMER: i64 = 2;
const PHOTOS: i64 = 3;
const AGAIN: i64 = 4;
const WAITS: [u8; 3] = [0, 3, 10];

#[derive(Default)]
pub struct Cam {
    all: Vec<Camera>,
    /// Whether it was looked for cameras yet.
    ready: bool,
    now: usize,
    stream: Option<Stream>,
    seen: Option<Pic>,
    failed: Option<String>,
    said: String,
    /// Which of the waits, and since when it counts down.
    wait: usize,
    since: Option<std::time::Instant>,
}
struct Found(Vec<Camera>);

/// A name that isn't there yet, with the time in it.
fn name(folder: &std::path::Path) -> PathBuf {
    let now = chrono::Local::now().format("IMG_%Y%m%d_%H%M%S.jpg");
    disk::free_name(folder, &now.to_string())
}

impl Cam {
    fn start(&mut self, cx: &Cx) {
        self.failed = None;
        // No more than the screen shows.
        let side = (cx.size.0.max(cx.size.1) * cx.k) as usize;
        self.stream = (self.all.get(self.now)).map(|c| Stream::start(c, side.clamp(320, 1280)));
    }
    fn find(&mut self, cx: &mut Cx) {
        cx.work(|| Found(camera::all()));
    }
    fn shoot(&mut self) {
        let folder = disk::pictures_dir().join("Camera");
        match (std::fs::create_dir_all(&folder), &self.stream) {
            (Ok(()), Some(s)) => s.shoot(name(&folder)),
            (Err(e), _) => self.said = format!("Can't save photos: {e}"),
            _ => {}
        }
    }
    fn left_to_wait(&self) -> Option<f32> {
        let s = self.since?;
        Some(WAITS[self.wait] as f32 - s.elapsed().as_secs_f32())
    }
}

impl App for Cam {
    fn opened(&mut self, _: &str, cx: &mut Cx) {
        self.said.clear();
        self.find(cx);
    }
    fn view(&mut self, _: &Cx) -> View {
        let mut v = View {
            title: "Camera".into(),
            said: self.said.clone(),
            actions: vec![("image", (DO, PHOTOS)), ("timer", (DO, TIMER))],
            ..Default::default()
        };
        if self.all.len() > 1 {
            v.actions.push(("replay", (DO, OTHER)));
        }
        if let Some(n) = self.left_to_wait() {
            v.said = format!("{}", n.ceil().max(1.0));
        }
        if let Some(e) = &self.failed {
            v.empty = Some(("photo_camera", e.clone()));
            v.foot = vec![("Try again".into(), Look::Tonal, (DO, AGAIN))];
        } else if let Some(p) = &self.seen {
            v.picture = Some(p.clone());
            let what = if self.since.is_some() {
                "Stop"
            } else {
                "Take photo"
            };
            v.foot = vec![(what.into(), Look::Filled, (DO, SHOOT))];
        } else {
            let none = self.ready && self.all.is_empty();
            let what = if none { "No camera was found" } else { "" };
            v.empty = Some(("photo_camera", what.into()));
            if none {
                v.foot = vec![("Look again".into(), Look::Tonal, (DO, AGAIN))];
            }
        }
        v
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            (DO, SHOOT) if self.since.take().is_some() => {}
            (DO, SHOOT) if WAITS[self.wait] > 0 => self.since = Some(std::time::Instant::now()),
            (DO, SHOOT) => self.shoot(),
            (DO, OTHER) => {
                self.now = (self.now + 1) % self.all.len().max(1);
                self.said = match self.all.get(self.now) {
                    Some(c) if c.facing == Facing::Front => "Front".into(),
                    Some(c) if c.facing == Facing::Back => "Back".into(),
                    Some(c) => c.name.clone(),
                    None => String::new(),
                };
                self.start(cx);
            }
            (DO, TIMER) => {
                self.since = None;
                self.wait = (self.wait + 1) % WAITS.len();
                self.said = match WAITS[self.wait] {
                    0 => "Timer off".into(),
                    n => format!("Timer: {n} seconds"),
                };
            }
            (DO, PHOTOS) => cx.out.push(Out::Go("gallery", String::new())),
            (DO, AGAIN) => {
                (self.failed, self.ready) = (None, false);
                self.find(cx);
            }
            _ => {}
        }
    }
    fn done(&mut self, r: Done, cx: &mut Cx) {
        if let Ok(f) = r.downcast::<Found>() {
            let last = self.all.get(self.now).map(|c| c.path.clone());
            self.all = f.0;
            let same = self.all.iter().position(|c| Some(&c.path) == last.as_ref());
            (self.now, self.ready) = (same.unwrap_or(0), true);
            self.start(cx);
        }
    }
    fn every(&self) -> Option<f64> {
        self.stream.is_some().then_some(1.0 / 30.0)
    }
    fn only_seen(&self) -> bool {
        true
    }
    fn beat(&mut self, cx: &mut Cx) {
        let Some(s) = &self.stream else { return };
        if let Some(p) = s.take() {
            self.seen = Some(Pic(p.into()));
        }
        match s.shot() {
            Some(Ok(_)) => self.said = "Photo saved".into(),
            Some(Err(e)) => self.said = format!("Couldn't save: {e}"),
            None => {}
        }
        if !s.on() {
            self.failed = s.failed();
            (self.stream, self.since) = (None, None);
            if self.failed.is_none() {
                // The screen was off, or locked.
                self.start(cx);
            } else {
                self.seen = None;
            }
        }
        if self.left_to_wait().is_some_and(|n| n <= 0.0) {
            self.since = None;
            self.shoot();
        }
    }
    fn left(&mut self, _: &mut Cx) {
        // Off, and nothing of it stays.
        (self.stream, self.seen, self.since) = (None, None, None);
    }
}
