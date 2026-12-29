// SPDX-License-Identifier: AGPL-3.0-or-later
//! What makes itself noticed: notifications that pop up, sounds, what is playing, and the activity in the status bar.

use super::*;
use crate::native::Pic;

/// The room for a shadow around what comes from above.
pub(super) const RIM: f32 = 14.0;

#[derive(Clone, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub art: Option<Pic>,
    /// Where in the song it was when this was told, and how long that is, in seconds. 0 is unknown.
    pub pos: f64,
    pub len: f64,
}
/// Where it is changes all the time, and makes nothing new.
impl PartialEq for Media {
    fn eq(&self, o: &Media) -> bool {
        (
            &self.title,
            &self.artist,
            self.playing,
            &self.art,
            self.len as i64,
        ) == (&o.title, &o.artist, o.playing, &o.art, o.len as i64)
    }
}
impl std::fmt::Debug for Media {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{} {} {}", self.title, self.artist, self.playing)
    }
}

#[derive(Default)]
pub(super) struct Pop {
    pub(super) until: f64,
    pub(super) note: u32,
    pub(super) from: Option<(f32, f32)>,
    /// Something that goes on, its symbol, and the app for it.
    pub(super) doing: Option<(&'static str, String, &'static str)>,
    /// Where that is in the status bar.
    pub(super) chip: Rect,
    pub(super) media: Option<Media>,
    /// When it was told.
    pub(super) told: f64,
    ringing: bool,
    plugged: Option<bool>,
    warned: bool,
}

impl Launcher {
    /// Names follow the freedesktop sound naming specification.
    pub(super) fn sound(&mut self, event: &'static str) {
        let loud = self.cfg.on("sounds") && (!self.cfg.on("dnd") || event == "alarm-clock-elapsed");
        self.actions.push(Action::Sound(event, loud));
    }

    /// Something was pressed.
    pub(super) fn click(&mut self) {
        if self.cfg.on("clicks") {
            self.sound("button-pressed");
        }
    }

    /// A new notification: it makes a sound and pops up, if it may.
    pub(super) fn announce(&mut self, n: &Note) {
        let screenshot = n.id == super::shade::SCREENSHOT_NOTE;
        let quiet = self.cfg.on("dnd") && !n.urgent;
        // Its picture is in the corner already, and made its sound.
        let shown = screenshot && self.shot.pic.is_some();
        if !quiet && !screenshot {
            self.sound(match n.from.as_str() {
                "clock" => "alarm-clock-elapsed",
                "messages" => "message-new-sms",
                _ => "message-new-instant",
            });
        }
        let own = self
            .front()
            .is_some_and(|f| f.trim_start_matches('@') == n.from);
        if (!screenshot && (quiet || own || !self.cfg.on("headsUp")))
            || shown
            || self.lock.on
            || self.lock.dark
            || self.shade.open.x > 0.0
        {
            return;
        }
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let (w, h) = ((self.w - px(20.0)).min(px(430.0)), px(76.0));
        let mut s = Surface::new(w, h);
        let face = if self.theme.dark {
            self.theme.container_high
        } else {
            self.theme.plate
        };
        steel::plate(
            &mut s,
            Rect::new(0, 0, w, h),
            [round::by(28.0 * k); 4],
            face,
            &self.theme,
            k,
        );
        self.note_card(&mut s, Rect::new(0, 0, w, h), n, None);
        self.pop_set(s, round::by(28.0 * k));
        self.shade.level_until = 0.0;
        (self.pop.until, self.pop.note) = (self.clock + if n.urgent { 15.0 } else { 5.0 }, n.id);
        self.peeks(moves::Peek::Note);
    }
    pub(super) fn pop_gone(&mut self, id: u32) {
        if self.pop.note == id {
            self.pop.until = 0.0;
        }
    }
    /// Over everything else that may be there at the moment.
    pub(super) fn popped(&self) -> Option<Rect> {
        let b = self.layers[Id::Level as usize].s.bounds();
        (self.pop.until > self.clock && self.shade.open.x <= 0.0 && !self.lock.on).then(|| {
            let m = 2 * self.px(RIM);
            let x = (self.w - b.w + m) / 2;
            Rect::new(x, self.d.status + self.px(4.0), b.w - m, b.h - m)
        })
    }
    /// Puts a plate on the small layer, with its shadow around it.
    pub(super) fn pop_set(&mut self, plate: Surface, radius: f32) {
        let m = self.px(RIM);
        let mut s = Surface::new(plate.w + 2 * m, plate.h + 2 * m);
        let at = Rect::new(m, m, plate.w, plate.h);
        s.soft_shadow(
            at,
            radius,
            11.0 * self.k,
            self.px(3.0),
            if self.theme.dark { 0.5 } else { 0.2 },
        );
        s.draw(&plate, plate.bounds(), m, m, 1.0);
        self.layers[Id::Level as usize].set(s);
    }
    pub(super) fn pop_touch(&mut self, what: Touch, x: f32, y: f32) {
        match what {
            Touch::Down => {
                self.pop.from = Some((x, y));
                self.pop.until = self.pop.until.max(self.clock + 3.0);
            }
            Touch::Move => {
                if let Some((x0, y0)) = self.pop.from {
                    // Up or aside takes it away; down only a little.
                    let (dx, dy) = (x - x0, y - y0);
                    self.moves.push = if dx.abs() > dy.abs() && dx.abs() > 8.0 * self.k {
                        (dx, 0.0)
                    } else {
                        (0.0, if dy > 0.0 { dy * 0.15 } else { dy })
                    };
                }
            }
            _ => {
                let Some((x0, y0)) = self.pop.from.take() else {
                    return;
                };
                let (dx, dy) = (x - x0, y - y0);
                let far = dx.hypot(dy) > 20.0 * self.k;
                if far && dy > dx.abs() {
                    // Pulled down: that is no way to send it away.
                    self.moves.push = (0.0, 0.0);
                    return;
                }
                self.pop.until = 0.0;
                if dx.abs() > self.w as f32 * 0.25 {
                    self.moves.peek.jump(0.0);
                }
                if !far && what == Touch::Up && self.pop.note != 0 {
                    self.open_note(self.pop.note);
                }
            }
        }
    }

    pub fn set_media(&mut self, m: Option<Media>) {
        self.pop.told = self.clock;
        let new = self.pop.media != m;
        self.pop.media = m;
        if new {
            if self.lock.on && self.cfg.on("lockMedia") {
                self.draw_lock();
            }
            self.activity();
            self.widgets_show(widgets::Kind::Music);
            self.shade_changed();
        }
    }

    /// How much of the song is over, from 0 to 1, where that is known.
    pub(super) fn song_part(&self) -> Option<f32> {
        let m = self.pop.media.as_ref().filter(|m| m.len > 0.0)?;
        let since = if m.playing {
            (self.clock - self.pop.told).max(0.0)
        } else {
            0.0
        };
        Some(((m.pos + since) / m.len).clamp(0.0, 1.0) as f32)
    }

    /// Looks what is going on, for the status bar. Called every second.
    pub(super) fn activity(&mut self) {
        let left = self
            .watch
            .end
            .map(|e| (e - self.clock).max(0.0).ceil() as i64);
        let clock = |s: i64| {
            if s < 3600 {
                format!("{}:{:02}", s / 60, s % 60)
            } else {
                format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
            }
        };
        let now = if !self.cfg.on("island") {
            None
        } else if let Some(c) = &self.line.call {
            (self.front() != Some("@call")).then(|| ("call", self.line.who(&c.number), "call"))
        } else if let Some(s) = left {
            (self.front() != Some(timepiece::ID)).then(|| ("timer", clock(s), "clock"))
        } else {
            self.pop
                .media
                .as_ref()
                .filter(|m| m.playing)
                .map(|m| ("music_note", m.title.clone(), ""))
        };
        if now != self.pop.doing {
            self.pop.doing = now;
            self.status_changed();
        }
        let ringing = self
            .line
            .call
            .as_ref()
            .is_some_and(|c| c.state == crate::services::line::State::Incoming);
        if ringing != self.pop.ringing {
            self.pop.ringing = ringing;
            if ringing {
                self.sound("phone-incoming-call")
            } else {
                self.actions.push(Action::Quiet("phone-incoming-call"))
            }
        }
    }
    /// A tap on the status bar.
    pub(super) fn status_tap(&mut self, x: f32, y: f32) {
        if !self.pop.chip.has(x, y) {
            return self.to_top();
        }
        match self.pop.doing.as_ref().map(|d| d.2) {
            Some("") => {
                self.pull_shade(0.0);
                self.shade.open.go(1.0, 0.0);
                self.mode = Mode::Home;
            }
            Some(app) => self.show(app, ""),
            None => {}
        }
    }

    /// Whatever is in front goes back to its beginning.
    fn to_top(&mut self) {
        let up = |r: &mut Roll| (r.v, r.to) = (0.0, Some(0.0));
        if self.recents.on || self.edit.on {
            return;
        }
        if self.front() == Some(settings::PANEL) {
            up(&mut self.panel.roll)
        } else if let Some(at) = self.host_at() {
            up(&mut self.hosts.all[at].roll)
        } else if self.window.is_none() && self.opened() {
            up(&mut self.roll)
        }
    }

    /// The charger came or went, or the battery runs low.
    pub(super) fn power_changed(&mut self) {
        let Some((level, plugged)) = self.battery else {
            return;
        };
        let new = self.pop.plugged.is_some_and(|p| p != plugged);
        if self
            .pop
            .plugged
            .replace(plugged)
            .is_some_and(|p| p != plugged)
        {
            self.sound(if plugged {
                "power-plug"
            } else {
                "power-unplug"
            });
        }
        if new && plugged {
            self.charge_begins(level);
        } else if new {
            self.charge.until = 0.0;
        }
        if plugged || level > 20 {
            self.pop.warned = false;
        } else if level <= 15 && !self.pop.warned {
            self.pop.warned = true;
            self.local_note(
                "Battery",
                "",
                &format!("{level}% left"),
                "Connect the charger soon",
            );
        }
    }
}
