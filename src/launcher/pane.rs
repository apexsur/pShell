// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shell's own apps as windows of the desktop.
//!
//! Each window has a small launcher of its own, as large as the window and with nothing around the app. What there
//! is only one of, such as the settings and the fonts, belongs to the desktop, which lends it to a window whenever
//! that has something to do.

use super::desktop::Win;
use super::*;
use crate::tongue;
use std::ops::{Deref, DerefMut};

/// The fonts, or nothing while somebody else has them.
#[derive(Default)]
pub(super) struct Letters(Option<Box<Text>>);
impl Letters {
    pub fn new() -> Result<Letters, String> {
        Ok(Letters(Some(Box::new(Text::new()?))))
    }
    /// A line of the shell's own text, in its language.
    pub fn line(
        &mut self,
        text: &str,
        size: f32,
        weight: Weight,
        max: f32,
    ) -> crate::draw::text::Line {
        let other = tongue::drawn(text);
        self.own(other.as_deref().unwrap_or(text), size, weight, max)
    }
    /// A line of what somebody wrote, as it is.
    pub fn own(
        &mut self,
        text: &str,
        size: f32,
        weight: Weight,
        max: f32,
    ) -> crate::draw::text::Line {
        Text::line(self, tongue::bare(text), size, weight, max)
    }
}
impl Deref for Letters {
    type Target = Text;
    fn deref(&self) -> &Text {
        self.0.as_ref().expect("the fonts are lent")
    }
}
impl DerefMut for Letters {
    fn deref_mut(&mut self) -> &mut Text {
        self.0.as_mut().expect("the fonts are lent")
    }
}

/// What a window asks of the desktop.
pub(super) enum Pass {
    /// Another app, and something for it to show.
    Go(String, String),
    /// A picture for the editor.
    Edit(std::path::PathBuf),
    Note(Note),
    Close,
}

/// The tasks of our own windows are numbered from here, those of the server from 1.
pub(super) const OWN: u32 = 1 << 30;

pub(super) struct Own {
    pub win: Win,
    pub l: Box<Launcher>,
    /// What it shows, and the scene that was put together for it.
    pub pic: Surface,
    scene: Vec<Put>,
    /// Closed, but still busy with something.
    pub gone: bool,
}

/// How large a window is at first, and whether there is one of these at all.
fn size(id: &str) -> Option<(f32, f32)> {
    Some(match id {
        "calculator" => (340.0, 560.0),
        "clock" => (440.0, 660.0),
        "call" | "ring" => (380.0, 640.0),
        "alarms" => (420.0, 680.0),
        "phone" | "monitor" | "recorder" | "contacts" | "tasks" | "converter" => (420.0, 680.0),
        "mines" => (400.0, 700.0),
        "weather" => (460.0, 760.0),
        "editor" => (760.0, 600.0),
        "camera" => (720.0, 620.0),
        "setup" => (440.0, 740.0),
        "notes" | "messages" | "music" | "calendar" => (880.0, 620.0),
        "files" | "gallery" | "prefs" => (940.0, 640.0),
        _ if crate::native::make(id).is_some() => (960.0, 660.0),
        _ => return None,
    })
}
/// No smaller than this, in dp: the size of a small phone.
pub(super) const LEAST: (f32, f32) = (320.0, 360.0);

impl Launcher {
    /// Swaps what there is only one of with a window. Called twice: before and after it does something.
    fn lend(&mut self, to: &mut Launcher) {
        use std::mem::swap;
        swap(&mut self.text, &mut to.text);
        swap(&mut self.cfg, &mut to.cfg);
        swap(&mut self.line, &mut to.line);
        swap(&mut self.alarms, &mut to.alarms);
        swap(&mut self.apps, &mut to.apps);
        swap(&mut self.system, &mut to.system);
        swap(&mut self.signs, &mut to.signs);
        swap(&mut self.watch, &mut to.watch);
        swap(&mut self.calc, &mut to.calc);
        swap(&mut self.now, &mut to.now);
        swap(&mut self.date, &mut to.date);
        to.rotates = self.rotates;
        to.clock = self.clock;
    }

    /// Lets one of our windows do something, and then does what it asked for.
    pub(super) fn in_pane<R>(
        &mut self,
        task: u32,
        f: impl FnOnce(&mut Launcher) -> R,
    ) -> Option<R> {
        let i = self.desk.own.iter().position(|o| o.win.task == task)?;
        let mut own = self.desk.own.swap_remove(i);
        let loads = own.l.loads;
        self.lend(&mut own.l);
        let r = f(&mut own.l);
        self.lend(&mut own.l);
        let again = own.l.loads != loads;
        let passed = std::mem::take(&mut own.l.passed);
        let done = std::mem::take(&mut own.l.actions);
        self.desk.own.push(own);
        // Which app is in front is the desktop's to say, and the rest is for everybody.
        self.actions.extend(done.into_iter().filter(|a| {
            !matches!(
                a,
                Action::Home | Action::Back | Action::Launch(_) | Action::Finger(..)
            )
        }));
        if again && !self.desk.loading {
            // It changed how things look.
            self.reload();
        }
        for p in passed {
            match p {
                Pass::Go(id, what) => self.open_with(&id, Rect::new(0, 0, 1, 1), &what),
                Pass::Edit(path) => self.edit_file(path),
                Pass::Note(n) => self.note(n),
                Pass::Close => self.pane_close(task),
            }
        }
        Some(r)
    }

    /// Opens an app: one of ours in a window here, any other through the server.
    pub(super) fn desk_open(&mut self, id: &str, what: &str) {
        self.desk_shut();
        self.shade.open.go(0.0, 0.0);
        let own = if id == "settings" { "prefs" } else { id };
        let Some(first) = size(own) else {
            let Some(mut a) = self.app(id).cloned() else {
                return;
            };
            // The theme, the terminal's colours and the language, as on a phone.
            a.env = self.app_env(id);
            self.desk.starting = Some((id.into(), self.clock));
            return self.actions.push(Action::Launch(a));
        };
        self.desk_used(own);
        if let Some(t) = self.pane_task(own) {
            self.desk_raise(t);
            if !what.is_empty() {
                self.in_pane(t, |l| {
                    l.host_open(own, what);
                    l.host_again();
                });
            }
            return;
        }
        let nobody = Config::load(std::path::Path::new(""));
        let mut l = Box::new(Self::blank(8, 8, self.k, nobody, vec![]));
        l.pane = true;
        l.theme = self.theme.clone();
        let task = OWN + self.desk.next;
        self.desk.next += 1;
        let name = match own {
            "prefs" => "Settings".into(),
            "call" => "Call".into(),
            "ring" => "Alarm".into(),
            "alarms" => "Alarms".into(),
            "setup" => "Welcome".into(),
            _ => self.label(own),
        };
        let rect = self.desk_first(first);
        self.desk.own.push(Own {
            win: Win {
                task,
                app: own.into(),
                title: name,
                rect,
                bar: true,
                ..Default::default()
            },
            l,
            pic: Surface::default(),
            scene: vec![],
            gone: false,
        });
        let (id, what) = (own.to_owned(), what.to_owned());
        self.in_pane(task, |l| {
            l.resize(rect.w, rect.h, 0);
            l.open_with(&id, Rect::new(rect.w / 2, rect.h / 2, 1, 1), &what);
            // It is there at once: on the desktop it is the window that comes.
            l.window_moved();
        });
        self.desk_raise(task);
    }

    pub(super) fn pane_task(&self, id: &str) -> Option<u32> {
        let own = |o: &&Own| !o.gone && o.win.app == id;
        self.desk.own.iter().find(own).map(|o| o.win.task)
    }

    /// Closes one of our windows. What it is still doing goes on without it.
    pub(super) fn pane_close(&mut self, task: u32) {
        let Some(i) = self
            .desk
            .own
            .iter()
            .position(|o| o.win.task == task && !o.gone)
        else {
            return;
        };
        self.desk.own[i].gone = true;
        self.in_pane(task, |l| l.host_left());
        self.desk_gone(task);
    }

    /// Everything looks different now.
    pub(super) fn panes_reload(&mut self) {
        let all: Vec<u32> = self.desk.own.iter().map(|o| o.win.task).collect();
        self.desk.loading = true;
        for t in all {
            self.in_pane(t, |l| {
                l.reload();
                l.window_moved();
            });
        }
        self.desk.loading = false;
    }

    /// The screen has another size or scale: windows stay on it, and ours are drawn in the new scale.
    pub(super) fn desk_fit(&mut self) {
        let (a, bar) = (self.desk_area(), self.title_bar());
        let least = (self.px(LEAST.0), self.px(LEAST.1));
        let fit = |r: Rect, bar: i32, least: (i32, i32)| {
            let (w, h) = (r.w.max(least.0).min(a.w), r.h.max(least.1).min(a.h - bar));
            let x = r.x.min(a.x + a.w - w).max(a.x);
            Rect::new(x, r.y.min(a.y + a.h - h).max(a.y + bar), w, h)
        };
        let k = self.k;
        for t in self.desk.own.iter().map(|o| o.win.task).collect::<Vec<_>>() {
            self.in_pane(t, |l| {
                let (w, h) = (l.w, l.h);
                l.set_scale(k);
                l.resize(w, h, 0);
            });
        }
        let own = self.desk.own.iter().map(|o| (&o.win, least));
        let all = own.chain(self.desk.others.iter().map(|w| (w, (0, 0))));
        let moved: Vec<(u32, Rect)> = all
            .filter(|(w, _)| !(w.max || w.full))
            .map(|(w, least)| (w, fit(w.rect, if w.bar { bar } else { 0 }, least)))
            .filter(|(w, r)| w.rect != *r)
            .map(|(w, r)| (w.task, r))
            .collect();
        for (t, r) in moved {
            self.desk_place(t, r, false);
        }
        self.desk_merge();
    }

    /// Time passes in all of our windows. True while something moves in one of them.
    pub(super) fn panes_tick(&mut self, t: f64, dt: f32) -> bool {
        self.desk
            .own
            .retain(|o| !o.gone || o.l.hosts.all.iter().any(|h| h.waits()));
        let all: Vec<u32> = self.desk.own.iter().map(|o| o.win.task).collect();
        let mut moves = false;
        for task in all {
            moves |= self.in_pane(task, |l| l.tick(t, dt)).unwrap_or(false);
            self.pane_compose(task);
        }
        moves
    }
    pub(super) fn pane_tick(&mut self, t: f64, dt: f32) -> bool {
        self.timepiece_tick(t);
        self.keys_tick(dt)
            | self.window_tick(dt)
            | self.moves_tick(dt)
            | self.settings_tick(dt)
            | self.host_tick(dt)
    }

    /// Puts together what a window shows, if that changed.
    pub(super) fn pane_compose(&mut self, task: u32) {
        let Some(i) = self.desk.own.iter().position(|o| o.win.task == task) else {
            return;
        };
        let (rect, min) = (self.desk.own[i].win.rect, self.desk.own[i].win.min);
        if min || self.desk.own[i].gone {
            return;
        }
        let o = &mut self.desk.own[i];
        if (o.l.w, o.l.h) != (rect.w, rect.h) {
            self.in_pane(task, |l| l.resize(rect.w, rect.h, 0));
        }
        let Some(o) = self.desk.own.iter_mut().find(|o| o.win.task == task) else {
            return;
        };
        let fresh = (o.pic.w, o.pic.h) != (rect.w, rect.h);
        if fresh {
            o.pic = Surface::new(rect.w, rect.h);
        }
        let scene = o.l.scene();
        let mut changed = fresh || scene != o.scene;
        for p in &scene {
            changed |= !o.l.layers[p.id as usize].damage.is_empty();
        }
        for l in &mut o.l.layers {
            l.damage.clear();
        }
        if changed {
            o.l.compose_scene(&mut o.pic, &scene);
            o.scene = scene;
            self.dirty(rect);
        }
    }

    /// Time until one of our windows has something to do again.
    pub(super) fn panes_wait(&self) -> f64 {
        let own = self.desk.own.iter().map(|o| o.l.host_wait());
        own.fold(1.0, f64::min)
    }

    /// The right button in one of our windows is a finger that rests there.
    pub(super) fn pane_menu(&mut self, task: u32, x: f32, y: f32) {
        let t = self.clock;
        self.in_pane(task, |l| {
            l.finger(Touch::Down, 0, x, y, t);
            l.host_press();
            l.finger(Touch::Up, 0, x, y, t);
        });
    }

    /// A key of the keyboard on the screen, for the window in front.
    pub(super) fn desk_typed(&mut self, k: Key) {
        match self.desk_front().filter(|t| *t >= OWN) {
            Some(t) => drop(self.in_pane(t, |l| l.typed(k))),
            None => self.actions.push(Action::Type(k)),
        }
    }
}
