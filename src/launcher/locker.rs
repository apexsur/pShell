// SPDX-License-Identifier: AGPL-3.0-or-later
//! The lock screen, the menu of the power button, and when the screen goes off.

use super::*;
use crate::users::lock::{Method, Vault};
use std::sync::mpsc::{Receiver, channel};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Press {
    /// A button of what is playing, and the line below it.
    Media(&'static str),
    Seek,
    Digit(char),
    Back,
    Enter,
    /// Between PIN and password.
    Other,
    /// The next person, on the login screen.
    Who,
    Field,
    /// A shortcut in a corner: 0 left, 1 right.
    Corner(u8),
}

/// What the power button's menu offers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Leave {
    Lock,
    Sleep,
    /// Back to the login screen, where others can come in.
    Out,
    Restart,
    Off,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum MenuChoice {
    Leave(Leave),
    Screenshot,
}

/// Seconds since the device started, also those it slept. No change of the date moves it.
fn uptime() -> Option<f64> {
    // On a Mac, where only the tests run, the plain one counts sleep too.
    #[cfg(target_os = "linux")]
    let id = libc::CLOCK_BOOTTIME;
    #[cfg(not(target_os = "linux"))]
    let id = libc::CLOCK_MONOTONIC;
    let mut t = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: the kernel fills in the one struct given.
    let good = unsafe { libc::clock_gettime(id, &mut t) } == 0;
    good.then(|| t.tv_sec as f64 + t.tv_nsec as f64 / 1e9)
}

/// Seconds from turning the screen off by the button to sleeping.
const NAP: f64 = 6.0;

/// How many pixels of the line are lit.
pub(super) fn line_lit(r: Rect, part: f32, k: f32) -> i32 {
    let knob = (12.0 * k).round() as i32;
    knob + ((r.w - knob) as f32 * part).round() as i32
}
/// How much of a song is over. Returns how wide it is lit.
pub(super) fn song_line(
    s: &mut Surface,
    r: Rect,
    part: f32,
    t: &crate::draw::theme::Theme,
    k: f32,
) -> i32 {
    let (high, knob) = ((4.0 * k).round() as i32, (12.0 * k).round() as i32);
    let mid = r.y + r.h / 2;
    let line = Rect::new(r.x, mid - high / 2, r.w, high);
    s.round(line, high as f32 / 2.0, color(t.text, 0.24));
    let w = line_lit(r, part, k);
    let ink = 0xff00_0000 | t.primary;
    s.round(Rect { w, ..line }, high as f32 / 2.0, ink);
    let r = Rect::new(r.x + w - knob, mid - knob / 2, knob, knob);
    s.round(r, knob as f32 / 2.0, ink);
    w
}

/// How close together two buttons go down to mean both, in seconds.
pub(super) const TOGETHER: f64 = 0.4;

/// Another order, which can't be guessed.
fn shuffle(d: &mut [char]) {
    use std::hash::{BuildHasher, Hasher};
    for i in (1..d.len()).rev() {
        // The standard library seeds each of these from the system.
        let n = std::hash::RandomState::new().build_hasher().finish();
        d.swap(i, (n % (i as u64 + 1)) as usize);
    }
}
const DIGITS: [char; 10] = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];

pub(super) struct Locker {
    pub(super) on: bool,
    pub(super) vault: Vault,
    pub(super) asking: bool,
    /// Typing the account's password.
    account: bool,
    pub(super) typed: String,
    /// How many characters are being checked, or were wrong a moment ago.
    count: usize,
    wrong: bool,
    /// Where the dots for them are, a picture of that, and for how long it has been shaking.
    dots: Rect,
    /// The line that shows how much of a song is over: where it is, what is below it, and how wide it is lit.
    line: Option<(Rect, Surface, i32)>,
    /// A finger on that line, as a part of the song.
    seek: Option<f32>,
    /// The digits as they are on the pad.
    pub(super) order: [char; 10],
    shake: Option<(Surface, f32)>,
    pub(super) hint: String,
    pub(super) busy: Option<Receiver<(Vault, bool, String)>>,
    /// It was locked again since that was asked: the answer lets nobody in.
    late: bool,
    /// When the screen went off without anybody locking it. For a while after that a swipe is enough, if the
    /// settings say so. Nothing: it asks.
    off: Option<f64>,
    /// What tells that time.
    pub(super) uptime: fn() -> Option<f64>,
    pub(super) hits: Vec<(Rect, Press)>,
    /// How far it is pushed up.
    pub(super) up: Spring,
    pub(super) from: Option<(f32, f32)>,
    /// Unlocked, and only still on its way up: it is in nobody's way any more.
    pub(super) leaves: bool,
    lit: Option<Press>,
    /// When the finger came down, to hold a shortcut rather than brush it.
    down_at: f64,
    /// The reader waits for a finger, and the earliest time to ask it again.
    scan: bool,
    again: f64,
    misses: u8,
    /// On the login screen: everybody, and who it is for.
    people: Vec<crate::users::people::Person>,
    who: usize,
    /// The last second that was counted down.
    waited: i64,

    // --- the screen
    pub(super) dark: bool,
    seen: f64,
    since: f64,
    nap: Option<f64>,
    pub(super) held: Option<f64>,
    /// When a finger last touched it in the dark.
    tapped: f64,
    was_on: bool,
    woke: f64,
    /// When the device was last back from sleeping.
    back: f64,
    /// An app wants the screen to stay on.
    pub(super) awake: bool,

    // --- the menu
    pub(super) menu: bool,
    sure: Option<Leave>,
    pub(super) choices: Vec<(Rect, MenuChoice)>,
    /// What its buttons lie on.
    under: Surface,
    /// What the lock screen lies on, and for what it was drawn; and the same behind the PIN pad, once that was seen.
    pub(super) wall: Option<(String, Surface, Option<Surface>)>,

    // --- how it moves: see glass.rs
    pub(super) edge: Option<glass::Edge>,
    pub(super) fade: Option<glass::Fade>,
    pub(super) stretch: Option<glass::Stretch>,
    /// The rows the tall time takes.
    pub(super) tall: Option<(i32, i32)>,
    /// The tall time by itself, and the lock screen without it.
    pub(super) clock: Option<glass::Clock>,
    pub(super) bare: Surface,
    /// The PIN pad before anything of it is there: what both have, on its ground.
    pub(super) calm: Surface,
}

impl Locker {
    pub(super) fn new(vault: Vault) -> Locker {
        Locker {
            on: false,
            vault,
            asking: false,
            account: false,
            typed: String::new(),
            count: 0,
            wrong: false,
            dots: Rect::default(),
            line: None,
            seek: None,
            order: DIGITS,
            shake: None,
            hint: String::new(),
            busy: None,
            late: false,
            off: None,
            uptime,
            hits: vec![],
            up: Spring::new(0.0, 16.0, 0.5),
            from: None,
            leaves: false,
            lit: None,
            down_at: 0.0,
            scan: false,
            again: 0.0,
            misses: 0,
            people: vec![],
            who: 0,
            waited: 0,
            dark: false,
            seen: 0.0,
            since: 0.0,
            nap: None,
            held: None,
            tapped: -9.0,
            was_on: true,
            woke: -9.0,
            back: -9.0,
            awake: false,
            menu: false,
            sure: None,
            choices: vec![],
            under: Surface::default(),
            wall: None,
            edge: None,
            fade: None,
            stretch: None,
            tall: None,
            clock: None,
            bare: Surface::default(),
            calm: Surface::default(),
        }
    }
}

#[cfg(test)]
#[test]
fn the_uptime_counts_sleep() {
    let t = uptime().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(20));
    assert!((0.02..5.0).contains(&(uptime().unwrap() - t)));
    // The kernel's own number, which has sleep in it. A container may say something else there.
    #[cfg(target_os = "linux")]
    if !std::path::Path::new("/run/.containerenv").exists()
        && !std::path::Path::new("/.dockerenv").exists()
    {
        let s = std::fs::read_to_string("/proc/uptime").unwrap();
        let s: f64 = s.split(' ').next().unwrap().parse().unwrap();
        assert!((s - uptime().unwrap()).abs() < 5.0);
    }
}

/// How high a notification is here.
const NOTE_HIGH: f32 = 70.0;
const MEDIA_HIGH: f32 = 108.0;

impl Launcher {
    /// What the lock screen lies on, without the time. `ridge` is where the first blade of our own wallpaper
    /// begins. Kept until something of it changes.
    pub(super) fn lock_back(&mut self, asking: bool, ridge: f32, picture: bool) -> Surface {
        let (w, h) = (self.w, self.h);
        let key = format!("{w} {h} {ridge} {:?}", self.theme.lit);
        if let Some((k, plain, calm)) = &mut self.lock.wall
            && *k == key
        {
            if !asking {
                return plain.clone();
            }
            if let Some(s) = calm {
                return s.clone();
            }
            // Calm behind the digits, and readable on any picture.
            let plain = std::mem::take(plain);
            let s = self.behind_glass(&plain, plain.bounds(), Pane::Page, 0.70);
            self.lock.wall = Some((key, plain, Some(s.clone())));
            return s;
        }
        let mut s = Surface::new(w, h);
        if self.cfg.str("wallpaper") == BLADES {
            steel::blades(&mut s, &self.theme, ridge, 0.186);
        } else {
            if (self.wall.w, self.wall.h) == (w, h) {
                s.draw(&self.wall, self.wall.bounds(), 0, 0, 1.0);
            }
            if picture {
                s.veil(Rect::new(0, 0, w, h / 3), 0, 0.30, 0.0);
                s.veil(Rect::new(0, h - h / 4, w, h / 4), 0, 0.0, 0.34);
            }
        }
        if !asking {
            self.lock.wall = Some((key, s.clone(), None));
            return s;
        }
        self.lock.wall = Some((key, s, None));
        self.lock_back(asking, ridge, picture)
    }

    #[cfg(test)]
    pub(super) fn lock_pictures(&self) -> Vec<(String, &Surface)> {
        let l = &self.lock;
        let wall = l.wall.iter().map(|w| ("lock.wall".into(), &w.1));
        wall.chain([("lock.bare".into(), &l.bare), ("lock.calm".into(), &l.calm)])
            .collect()
    }

    /// A call or an alarm is the only thing that shows over the lock, and nothing is seen behind it as it comes and goes.
    pub(super) fn locked(&self) -> bool {
        !self.lock.leaves && self.lock_shows()
    }
    fn over_lock(&self) -> bool {
        matches!(self.front(), Some("@call" | "@ring"))
    }
    /// Locked with a PIN or password: a computer on the USB cable sees no music. Also under a call, and while a swipe
    /// would still open it.
    pub(super) fn keeps_music(&self) -> bool {
        self.lock.on && !self.lock.leaves && self.lock.vault.secure()
    }
    fn tell_usb(&self) {
        // A window of the desktop has no lock of its own.
        if !self.pane {
            crate::services::usb::set_locked(self.keeps_music());
        }
    }
    /// Also while it leaves.
    fn lock_shows(&self) -> bool {
        self.lock.on && !(self.over_lock() && self.settled())
    }
    /// At the start of the session.
    pub fn lock_at_start(&mut self) {
        if self.cfg.on("lockOnStart") && self.lock.vault.secure() {
            self.lock_now();
        }
    }
    /// Somebody wants it locked: it asks at once.
    pub fn lock_now(&mut self) {
        self.lock.off = None;
        self.lock_up();
    }
    /// Locked by hand with the screen on: it comes down over what is there. It is locked from the start.
    pub(super) fn lock_softly(&mut self) {
        let open = !self.lock.on;
        self.lock_now();
        if open && self.lock_shows() {
            self.lock.up.jump(self.h as f32 - 1.0);
            self.lock.up.go(0.0, 0.0);
        }
    }
    /// The screen goes off, or the device sleeps. What was locked already gets no more time by that.
    fn lock_off(&mut self) {
        let open = !self.lock.on || self.lock.leaves;
        self.lock_up();
        if open {
            self.lock.off = (self.lock.uptime)().filter(|_| !self.lock.vault.tried());
        }
    }
    /// Whether it takes more than a swipe now. Once it does, that stays until it is unlocked.
    fn lock_asks(&mut self) -> bool {
        if let Some(off) = self.lock.off {
            // At most the longest one there is to choose, whatever the file says.
            let delay = (self.cfg.num("lockDelay") as f64).min(3600.0);
            let gone = (self.lock.uptime)().map(|t| t - off);
            if !gone.is_some_and(|g| g >= 0.0 && g < delay) {
                self.lock_strict();
            }
        }
        self.lock.vault.secure() && self.lock.off.is_none()
    }
    /// From now on it asks, also a finger that is lifting it already.
    fn lock_strict(&mut self) {
        if self.lock.off.take().is_some() && self.lock.vault.secure() && self.lock.up.x > 0.0 {
            self.lock.from = None;
            self.lock.up.go(0.0, 0.0);
        }
    }
    fn lock_up(&mut self) {
        self.lock.vault = Vault::load(self.cfg.dir());
        if self.greeting() {
            return;
        }
        // While it leaves, something may have been opened below it already.
        if !self.lock.on || self.lock.leaves {
            self.shade.open.jump(0.0);
            if !self.over_lock() {
                self.hide_keys(true);
            }
            self.close_over();
            self.close_recents();
            self.owners.clear();
        }
        (self.lock.on, self.lock.leaves) = (true, false);
        (self.lock.again, self.lock.misses) = (0.0, 0);
        self.lock.late = self.lock.busy.is_some();
        self.lock.up.jump(0.0);
        self.tell_usb();
        self.lock_reset();
    }
    /// Makes this the login screen. It stays until somebody is logged in.
    pub fn greet(&mut self, people: Vec<crate::users::people::Person>) {
        self.lock.people = people;
        (self.lock.on, self.lock.asking, self.lock.leaves) = (true, true, false);
        self.draw_lock();
    }
    fn greeting(&self) -> bool {
        !self.lock.people.is_empty()
    }

    fn lock_reset(&mut self) {
        if self.greeting() {
            return;
        }
        let l = &mut self.lock;
        l.typed.clear();
        l.hint.clear();
        (l.asking, l.from, l.lit) = (false, None, None);
        (l.count, l.wrong, l.shake) = (0, false, None);
        (l.fade, l.stretch) = (None, None);
        l.calm = Surface::default();
        l.account = l.vault.method() == Method::Password;
        if self.keys.to == Typing::Lock {
            self.hide_keys(true);
        }
        self.draw_lock();
    }
    pub(super) fn unlock(&mut self) {
        if !self.lock.on || self.lock.leaves {
            return;
        }
        // A finger that is still on it has nothing to hold any more.
        self.lock.leaves = true;
        self.lock.off = None;
        (self.lock.from, self.lock.lit) = (None, None);
        self.owners.retain(|o| o.1 != Owner::Lock);
        if self.lock.asking && self.glassy() && !self.greeting() {
            // The pad goes up with the sheet, all of it there, and nothing on it is pressed any more.
            if let Some(f) = &mut self.lock.fade {
                f.t.jump(1.0);
            }
            self.show_fade();
            self.lock.fade = None;
            self.lock.hits.clear();
            self.lock.typed.clear();
            if self.keys.to == Typing::Lock {
                self.hide_keys(true);
            }
        } else {
            self.lock_reset();
        }
        self.lock.up.go(self.h as f32, self.lock.up.v.max(0.0));
    }

    /// Time, notifications or the battery changed.
    pub(super) fn lock_changed(&mut self) {
        if !self.lock.on || self.lock.up.to > 0.0 && self.lock.asking {
            return; // a pad that goes away stays as it is
        }
        let old = self.lock.tall;
        // Before it is drawn, or its old picture would come back.
        self.lock.stretch = None;
        self.draw_lock();
        let moves = self.lock_rests() && !self.lock.asking && self.lock.up.x == 0.0;
        if let (Some(old), Some(new)) = (old, self.lock.tall)
            && old != new
            && old.0 == new.0
            && moves
            && !self.lock.dark
            && self.glassy()
        {
            self.stretch(Some(old), new);
        }
    }

    fn lock_pad(&self) -> Rect {
        // Beside the clock where the screen is wide, below it elsewhere.
        let (w, h) = (self.w, self.h);
        if w > h {
            // In the middle, unless the keyboard needs the lower half.
            let spare = h - self.d.status - self.px(410.0);
            let y = self.d.status
                + if self.lock.account {
                    0
                } else {
                    (spare / 2).max(0)
                };
            Rect::new(w / 2, y, w / 2, h - y)
        } else {
            Rect::new(0, h * 36 / 100, w, h - h * 36 / 100)
        }
    }

    pub(super) fn draw_lock(&mut self) {
        let (w, h, k) = (self.w, self.h, self.k);
        let px = |v: f32| (v * k).round() as i32;
        let asking = self.lock.asking;
        let wide = w > h;
        let left = self.cfg.str("lockClockPos") == "left" && !asking;
        let tall = self.cfg.str("lockClock") == "tall" && !asking;
        let size = self.cfg.num("lockClockSize").clamp(0.6, 1.5);
        let room = if wide { w / 2 } else { w };
        let notes = self.shade.notes.len();
        let shown = self.cfg.str("lockNotesShow").to_owned();
        // Notifications lie at the bottom, above the shortcuts, and the time gives way to them.
        let (card, gap) = (px(NOTE_HIGH), px(8.0));
        let plays = self.pop.media.is_some() && self.cfg.on("lockMedia") && !asking;
        let song = if plays { px(MEDIA_HIGH) } else { 0 };
        let floor = h - px(118.0);
        // What is playing has its place below them.
        let foot = floor - if plays { song + gap } else { 0 };
        // The tall one can shrink to half.
        let least = h * if tall && !wide { 36 } else { 46 } / 100;
        let fits = ((foot - least) / (card + gap)).clamp(0, 4) as usize;
        let list = if asking && !wide || matches!(shown.as_str(), "count" | "none") {
            0
        } else {
            notes.min(fits)
        };
        let (_, shade) = self.ink();
        let date_y = if wide && asking && !self.lock.account {
            (h / 2 - px(50.0)).max(self.d.status + px(58.0))
        } else {
            self.d.status
                + if wide {
                    px(58.0)
                } else {
                    (h as f32 * 0.062) as i32
                }
        };
        let clock_y = date_y + px(18.0);
        let time = clock_face(&self.now);
        // Where the tall one is, with so many notifications below it.
        let place_tall = |list: usize, more: bool, clock_y: i32| {
            let max = room as f32 - 56.0 * k;
            let most = if wide {
                ((h - clock_y) as f32 - 96.0 * k).min(h as f32 * 0.56)
            } else {
                let cards = list as i32 * (card + gap) + if more { px(10.0) } else { 0 };
                let room = foot - cards - clock_y - px(if list > 0 { 26.0 } else { 0.0 });
                (h as f32 * 0.40).min(room as f32)
            };
            let high = (most * size.min(1.0)).max(h as f32 * 0.15);
            let dw = (max * size.min(1.12) / steel::digits_width(&time, 1.0)).min(high / 4.2);
            let all = steel::digits_width(&time, dw);
            let x = if left {
                26.0 * k
            } else {
                (room as f32 - all) / 2.0
            };
            (x, clock_y as f32, dw, high)
        };
        let digits = tall.then(|| place_tall(list, notes > list, clock_y));
        self.lock.tall = digits.map(|d| (d.1 as i32, (d.1 + d.3) as i32));
        // The wallpaper stays where it is, whatever comes and goes on it: a tall time stands behind its first
        // blade when it has all the room.
        let unit = (w as f32).min(h as f32 * 0.62);
        let ridge = if self.cfg.str("lockClock") == "tall" {
            let y = self.d.status
                + if wide {
                    px(58.0)
                } else {
                    (h as f32 * 0.062) as i32
                };
            let d = place_tall(0, false, y + px(18.0));
            (d.1 + d.3 * 0.735) / unit
        } else {
            h as f32 * 0.455 / unit
        };
        self.lock.clock = digits.map(|d| {
            // They rise too far at the sides of a wide screen to stand in front of it.
            let before = self.cfg.str("wallpaper") == BLADES && !wide;
            let floor = if wide {
                h
            } else {
                foot - list as i32 * (card + gap) - if list > 0 { px(6.0) } else { 0 }
            };
            let ink = self.wall_metal();
            glass::Clock::new(&time, d, ink, (w, h), before.then_some(ridge), floor, k)
        });
        let s = self.lock_back(asking, ridge, shade);
        let (ink, shade) = if asking {
            (0xff00_0000 | self.theme.text, false)
        } else {
            self.ink()
        };
        let dim = if asking {
            0xff00_0000 | self.theme.text_dim
        } else {
            ink
        };
        let layer = &mut self.layers[Id::Lock as usize];
        layer.opaque = true;
        layer.set(s);
        self.status_on(Id::Lock, 0, ink, shade);
        let mut s = std::mem::take(&mut self.layers[Id::Lock as usize].s);
        let place = |width: f32| {
            if left {
                26.0 * k
            } else {
                (room as f32 - width) / 2.0
            }
        };
        let date = format!("{}, {}", self.date.0, self.date.1);
        let mut y = date_y;
        // As large above the pad as it was, since it stays there.
        let date_size = if self.cfg.str("lockClock") == "tall" {
            18.0
        } else {
            17.0
        };
        let l = self
            .text
            .line(&date, date_size * k, Weight::Medium, room as f32);
        self.text
            .draw_shaded(&mut s, &l, place(l.width), y as f32, dim, shade);
        if asking && self.glassy() {
            self.lock.calm = s.clone();
        }
        if !tall {
            let big = if asking && !wide {
                58.0
            } else {
                88.0 * if asking { 1.0 } else { size }
            };
            y += px(big * 0.86);
            let l = self.text.line(
                &self.now,
                big * k * if self.now.len() > 5 { 0.7 } else { 1.0 },
                Weight::Strong,
                room as f32,
            );
            self.text
                .draw_shaded(&mut s, &l, place(l.width), y as f32, ink, shade);
        }
        // Beside each other on a wide screen, where the time has the left half.
        let area = if wide {
            Rect::new(w / 2, self.d.status, w / 2, foot - self.d.status)
        } else {
            Rect::new(0, 0, w, foot)
        };
        let cw = (area.w - px(28.0)).min(px(440.0));
        let cx = area.x + (area.w - cw) / 2;
        if (!asking || wide) && shown == "count" && notes > 0 {
            // Only how many, for a lock screen others may see.
            let l = self.text.line(
                &format!("{notes} notification{}", if notes == 1 { "" } else { "s" }),
                14.0 * k,
                Weight::Medium,
                room as f32,
            );
            let (pw, ph) = (l.width.ceil() as i32 + px(32.0), px(34.0));
            let r = Rect::new(area.x + (area.w - pw) / 2, foot - ph, pw, ph);
            self.glass()(&mut s, r, ph as f32 / 2.0, &self.theme, k);
            self.text.draw(
                &mut s,
                &l,
                (r.x + px(16.0)) as f32,
                (r.y + px(22.0)) as f32,
                0xff00_0000 | self.theme.text,
            );
        } else if list > 0 && !(asking && wide) {
            let hide = self.lock.vault.secure() && !self.cfg.on("lockNotes");
            let mut y = foot - list as i32 * (card + gap) + gap;
            if notes > list {
                y -= px(10.0);
                // The edge of the ones below shows under the last.
                let r = Rect::new(cx + px(12.0), foot - px(24.0), cw - px(24.0), px(22.0));
                self.glass()(
                    &mut s,
                    r,
                    round::by(18.0 * k).min(r.h as f32 / 2.0),
                    &self.theme,
                    k,
                );
            }
            for i in 0..list {
                let r = Rect::new(cx, y, cw, card);
                s.soft_shadow(r, round::by(24.0 * k), 10.0 * k, px(2.0), 0.16);
                self.glass()(&mut s, r, round::by(24.0 * k), &self.theme, k);
                let n = self.shade.notes[i].clone();
                self.note_card(&mut s, r, &n, hide.then_some("Unlock to read"));
                y += card + gap;
            }
        }
        self.lock.hits.clear();
        self.lock.line = None;
        if plays {
            self.draw_song(&mut s, Rect::new(cx, floor - song, cw, song));
        }
        self.lock.edge = None;
        if asking {
            self.draw_pad(&mut s);
        } else {
            let by_key = self.way() == nav::Way::Key;
            let l = self.text.line(
                if self.lock.hint.is_empty() {
                    if by_key {
                        "Press home to open"
                    } else {
                        "Swipe up to open"
                    }
                } else {
                    &self.lock.hint
                },
                14.0 * k,
                Weight::Regular,
                w as f32,
            );
            self.draw_corners(&mut s);
            let y = (h - px(34.0)) as f32;
            // A picture may be bright above and dark down here.
            let (ink, shade) = if ink == super::DARK_INK
                && !bright(&s, Rect::new(w / 4, h - px(56.0), w / 2, px(32.0)))
            {
                (0xffff_ffff, true)
            } else {
                (ink, shade)
            };
            let g = icons::glyph("lock", px(16.0), ink & 0xff_ffff);
            let x = (w as f32 - l.width) / 2.0;
            self.text.draw_shaded(&mut s, &l, x, y, ink, shade);
            if self.lock.vault.secure() {
                s.draw(
                    &g,
                    g.bounds(),
                    x as i32 - g.w - px(8.0),
                    y as i32 - g.h + px(3.0),
                    1.0,
                );
            }
        }
        if let Some(clock) = &self.lock.clock {
            if self.glassy() {
                self.lock.bare = s.clone();
            }
            clock.draw(&mut s, 1.0);
        }
        // On its way between the two, only that one of them is new.
        if let Some(f) = &mut self.lock.fade {
            if asking {
                f.to = s.clone();
                f.calm = std::mem::take(&mut self.lock.calm);
            } else {
                f.from = s.clone();
            }
        }
        self.layers[Id::Lock as usize].set(s);
        self.show_fade();
    }

    /// What is playing: its picture and name, then a line with how far it is between the songs before and after.
    fn draw_song(&mut self, s: &mut Surface, r: Rect) {
        let Some(m) = self.pop.media.clone() else {
            return;
        };
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        s.soft_shadow(r, round::by(24.0 * k), 10.0 * k, px(2.0), 0.16);
        self.glass()(s, r, round::by(24.0 * k), &self.theme, k);
        let t = self.theme.clone();
        let d = px(44.0);
        let art = Rect::new(r.x + px(14.0), r.y + px(12.0), d, d);
        if let Some(a) = &m.art {
            let mut a = a.0.covering(d, d);
            a.cut_corners(a.bounds(), round::by(12.0 * k).min(d as f32 / 2.0));
            s.draw(&a, a.bounds(), art.x, art.y, 1.0);
        } else {
            steel::lit(s, art, [round::by(12.0 * k); 4], &t, k);
            let g = icons::glyph("music_note", px(24.0), t.on_primary);
            let at = (art.x + (d - g.w) / 2, art.y + (d - g.h) / 2);
            s.draw(&g, g.bounds(), at.0, at.1, 1.0);
        }
        let play = Rect::new(r.x + r.w - px(14.0) - d, art.y, d, d);
        let x = (art.x + d + px(12.0)) as f32;
        let max = play.x as f32 - x - 10.0 * k;
        let solid = |c: u32| 0xff00_0000 | c;
        let down = if m.artist.is_empty() { 28.0 } else { 19.0 };
        let l = self.text.line(&m.title, 15.0 * k, Weight::Medium, max);
        let y = art.y as f32;
        self.text.draw(s, &l, x, y + down * k, solid(t.text));
        let l = self.text.line(&m.artist, 13.0 * k, Weight::Regular, max);
        self.text.draw(s, &l, x, y + 37.0 * k, solid(t.text_dim));
        let low = r.y + r.h - px(28.0);
        let small = px(40.0);
        let side = |x: i32| Rect::new(x, low - small / 2, small, small);
        let (first, last) = (side(r.x + px(8.0)), side(r.x + r.w - px(8.0) - small));
        for (b, glyph, what) in [
            (first, "skip_previous", "Previous"),
            (
                play,
                if m.playing { "pause" } else { "play_arrow" },
                "PlayPause",
            ),
            (last, "skip_next", "Next"),
        ] {
            let press = Press::Media(what);
            let ink = if what == "PlayPause" {
                steel::raised(s, b, d as f32 / 2.0, &t, k);
                t.on_primary
            } else {
                if self.lock.lit == Some(press) {
                    s.round(b, small as f32 / 2.0, color(t.text, 0.16));
                }
                t.text
            };
            let g = icons::glyph(glyph, px(24.0), ink);
            let at = (b.x + (b.w - g.w) / 2, b.y + (b.h - g.h) / 2);
            s.draw(&g, g.bounds(), at.0, at.1, 1.0);
            self.lock.hits.push((b, press));
        }
        if let Some(part) = self.lock.seek.or_else(|| self.song_part()) {
            let x = first.x + small + px(8.0);
            let line = Rect::new(x, low - px(12.0), last.x - px(8.0) - x, px(24.0));
            let mut under = Surface::new(line.w, line.h);
            under.draw(s, line, 0, 0, 1.0);
            let lit = song_line(s, line, part, &t, k);
            self.lock.hits.push((line, Press::Seek));
            self.lock.line = Some((line, under, lit));
        }
    }
    /// The line again, if it is longer than it was. The rest of the lock screen stays.
    fn song_goes(&mut self) {
        let part = self.lock.seek.or_else(|| self.song_part());
        let (Some(part), Some((r, under, was))) = (part, self.lock.line.take()) else {
            return;
        };
        let k = self.k;
        if (line_lit(r, part, k) - was).abs() < 1 {
            self.lock.line = Some((r, under, was));
            return;
        }
        let s = &mut self.layers[Id::Lock as usize].s;
        for y in 0..r.h {
            let (to, from) = (((r.y + y) * s.w + r.x) as usize, (y * r.w) as usize);
            s.px[to..to + r.w as usize].copy_from_slice(&under.px[from..from + r.w as usize]);
        }
        let lit = song_line(s, r, part, &self.theme, k);
        self.drew(Id::Lock, r);
        self.lock.line = Some((r, under, lit));
    }
    fn seek_at(&mut self, x: f32) {
        if let Some((r, ..)) = &self.lock.line {
            self.lock.seek = Some(((x - r.x as f32) / r.w as f32).clamp(0.0, 1.0));
            self.song_goes();
        }
    }

    /// Whether what is shown is all there: neither the pad nor the time is on its way.
    fn lock_rests(&self) -> bool {
        self.lock.fade.is_none() && self.lock.stretch.is_none()
    }

    /// To the PIN pad, as if a finger had pulled it up.
    fn lock_ask(&mut self, v: f32) {
        if self.glassy() && self.lock.on {
            self.fade_begin();
        }
        self.lock.asking = true;
        self.lock.order = DIGITS;
        if self.cfg.on("scramblePin") {
            shuffle(&mut self.lock.order);
        }
        if self.lock.account {
            self.show_keys(Typing::Lock);
        }
        self.draw_lock();
        if let Some(f) = &mut self.lock.fade {
            f.t.go(1.0, v.clamp(0.0, 9.0));
        }
    }
    /// From the pad back to the time.
    pub(super) fn lock_back_out(&mut self) {
        if !self.lock.asking || self.greeting() || self.lock.up.to > 0.0 {
            return;
        }
        if !self.glassy() {
            return self.lock_reset();
        }
        self.fade_begin();
        let fade = self.lock.fade.take();
        self.lock_reset();
        self.lock.fade = fade;
        if let Some(f) = &mut self.lock.fade {
            f.t.go(0.0, 0.0);
        }
        self.show_fade();
    }
    /// The home button: in, or to what lets one in.
    pub(super) fn lock_home(&mut self) {
        if self.greeting() || self.lock.up.to > 0.0 {
        } else if !self.lock_asks() {
            self.still();
            self.unlock();
        } else if !self.lock.asking {
            self.lock_ask(0.0);
        }
    }

    /// What it wants, above the pad.
    pub(super) fn pad_says(&self) -> String {
        let wait = self.lock.vault.wait();
        if self.lock.busy.is_some() {
            "Checking…".into()
        } else if wait > 90 {
            format!("Try again in {} minutes", (wait + 59) / 60)
        } else if wait > 0 {
            format!("Try again in {wait} seconds")
        } else if !self.lock.hint.is_empty() {
            self.lock.hint.clone()
        } else if let Some(p) = self.lock.people.get(self.lock.who) {
            format!("Password of {}", p.full)
        } else if self.lock.account {
            "Your phone's password".into()
        } else {
            "Your PIN".into()
        }
    }
    fn draw_pad(&mut self, s: &mut Surface) {
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let a = self.lock_pad();
        let t = &self.theme;
        let solid = |c: u32| 0xff00_0000 | c;
        let say = self.pad_says();
        let mid = a.x + a.w / 2;
        let l = self.text.line(&say, 15.0 * k, Weight::Medium, a.w as f32);
        let mut y = a.y + px(22.0);
        self.text.draw(
            s,
            &l,
            mid as f32 - l.width / 2.0,
            y as f32,
            solid(t.text_dim),
        );
        y += px(18.0);
        let mut hits = vec![];
        let dots = self.lock.typed.chars().count().max(self.lock.count);
        if self.lock.account {
            let r = Rect::new(
                mid - px(150.0).min(a.w / 2 - px(16.0)),
                y,
                px(300.0).min(a.w - px(32.0)),
                px(54.0),
            );
            steel::groove(s, r, r.h as f32 / 2.0, t, k);
            let l = self.text.line(
                &"•".repeat(dots.min(24)),
                18.0 * k,
                Weight::Regular,
                (r.w - px(40.0)) as f32,
            );
            self.text.draw(
                s,
                &l,
                (r.x + px(22.0)) as f32,
                (r.y + px(34.0)) as f32,
                solid(t.text),
            );
            hits.push((r, Press::Field));
            y += r.h + px(14.0);
        } else {
            // As many dots as digits were typed.
            let (d, gap) = (px(12.0), px(10.0));
            let n = dots.min(16) as i32;
            let mut x = mid - (n * d + (n - 1) * gap) / 2;
            for _ in 0..n {
                let r = Rect::new(x, y, d, d);
                if self.lock.wrong {
                    s.round(r, d as f32 / 2.0, 0xffff_6b5e);
                } else {
                    steel::lit(s, r, [d as f32 / 2.0; 4], t, k);
                }
                x += d + gap;
            }
            let wide = (n * (d + gap) + px(48.0)).min(a.w - px(32.0));
            self.lock.dots = Rect::new(mid - wide / 2, y - px(2.0), wide, d + px(4.0));
            y += px(28.0);
            let gap = px(12.0);
            let foot = px(58.0);
            let size = ((a.y + a.h - foot - y - 3 * gap) / 4)
                .min((a.w - px(48.0) - 2 * gap) / 3)
                .min(px(76.0));
            let d = self.lock.order;
            let keys = [
                d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7], d[8], '<', d[9], '>',
            ];
            for (i, c) in keys.into_iter().enumerate() {
                let r = Rect::new(
                    mid - (3 * size + 2 * gap) / 2 + i as i32 % 3 * (size + gap),
                    y + i as i32 / 3 * (size + gap),
                    size,
                    size,
                );
                let press = match c {
                    '<' => Press::Back,
                    '>' => Press::Enter,
                    c => Press::Digit(c),
                };
                let lit = self.lock.lit == Some(press);
                let round = [size as f32 / 2.0; 4];
                let ink = match press {
                    Press::Enter => {
                        steel::raised(s, r, size as f32 / 2.0, t, k);
                        t.on_primary
                    }
                    Press::Back => t.text,
                    _ if lit => {
                        steel::lit(s, r, round, t, k);
                        t.on_primary
                    }
                    _ => {
                        steel::frost(s, r, round, t, k);
                        t.text
                    }
                };
                if let Press::Digit(c) = press {
                    let l = self
                        .text
                        .line(&c.to_string(), 28.0 * k, Weight::Medium, size as f32);
                    self.text.draw(
                        s,
                        &l,
                        r.x as f32 + (size as f32 - l.width) / 2.0,
                        r.y as f32 + size as f32 / 2.0 + 10.0 * k,
                        solid(ink),
                    );
                } else {
                    let g = icons::glyph(
                        if press == Press::Back {
                            "backspace"
                        } else {
                            "arrow_forward"
                        },
                        px(26.0),
                        ink,
                    );
                    s.draw(
                        &g,
                        g.bounds(),
                        r.x + (size - g.w) / 2,
                        r.y + (size - g.h) / 2,
                        1.0,
                    );
                }
                hits.push((r, press));
            }
            y += 4 * (size + gap);
        }
        let more = if self.greeting() {
            if self.lock.account {
                "Number keys"
            } else {
                "Letters"
            }
        } else if self.lock.account {
            "Use PIN"
        } else {
            "Use password"
        };
        if self.lock.vault.method() == Method::Pin || self.greeting() {
            let l = self.text.line(more, 14.5 * k, Weight::Medium, a.w as f32);
            let r = Rect::new(
                mid - l.width as i32 / 2 - px(20.0),
                y,
                l.width as i32 + px(40.0),
                px(44.0),
            );
            self.text.draw(
                s,
                &l,
                (r.x + px(20.0)) as f32,
                (r.y + px(27.0)) as f32,
                solid(t.primary),
            );
            hits.push((r, Press::Other));
            if self.lock.people.len() > 1 {
                // Above, beside the name of who it is for.
                let r = Rect::new(a.x + a.w - px(76.0), a.y - px(6.0), px(48.0), px(48.0));
                let g = icons::glyph("group", px(24.0), t.primary);
                s.draw(
                    &g,
                    g.bounds(),
                    r.x + (r.w - g.w) / 2,
                    r.y + (r.h - g.h) / 2,
                    1.0,
                );
                hits.push((r, Press::Who));
            }
        }
        self.lock.hits = hits;
    }

    pub(super) fn lock_touch(&mut self, what: Touch, x: f32, y: f32) {
        let k = self.k;
        match what {
            Touch::Down => {
                self.still();
                self.speed.start(self.clock, x, y);
                // Still on its way down, and no finger may hold it open.
                if !self.lock.leaves && self.lock.up.x > 0.0 && self.lock_asks() {
                    self.lock.up.jump(0.0);
                }
                self.lock.from = Some((x, y));
                self.lock.down_at = self.clock;
                let press = self.lock.hits.iter().find(|h| h.0.has(x, y)).map(|h| h.1);
                if press.is_some() {
                    self.lock.lit = press;
                    self.draw_lock();
                    if press == Some(Press::Seek) {
                        self.seek_at(x);
                    }
                }
            }
            Touch::Move if self.lock.lit == Some(Press::Seek) => self.seek_at(x),
            Touch::Up | Touch::Cancel if self.lock.lit == Some(Press::Seek) => {
                (self.lock.lit, self.lock.from) = (None, None);
                if let (Some(p), Some(m)) = (self.lock.seek.take(), &mut self.pop.media)
                    && what == Touch::Up
                {
                    m.pos = p as f64 * m.len;
                    self.pop.told = self.clock;
                    self.actions.push(Action::Seek(m.pos));
                }
                self.draw_lock();
            }
            Touch::Move => {
                self.speed.add(self.clock, x, y);
                let asks = self.lock_asks();
                let Some((_, y0)) = self.lock.from else {
                    return;
                };
                if !asks && !self.greeting() {
                    self.lock.up.jump((y0 - y).clamp(0.0, self.h as f32));
                } else if self.glassy()
                    && !self.lock.asking
                    && (y0 - y > 10.0 * k || self.lock.fade.is_some())
                {
                    // The pad comes along with the finger.
                    self.fade_begin();
                    let t = ((y0 - y - 10.0 * k) / (glass::PULL * k)).max(0.0);
                    if let Some(f) = &mut self.lock.fade {
                        f.t.jump(if t > 1.0 { 1.0 + (t - 1.0) * 0.12 } else { t });
                    }
                    self.show_fade();
                } else if y0 - y > 60.0 * k && !self.lock.asking {
                    self.lock.from = None;
                    self.lock_ask(0.0);
                } else if y - y0 > 90.0 * k && self.lock.asking && !self.greeting() {
                    self.lock.from = None;
                    self.lock.lit = None;
                    self.lock_back_out();
                }
            }
            Touch::Up | Touch::Cancel => {
                let asks = self.lock_asks();
                let from = self.lock.from.take();
                let press = self.lock.lit.take();
                if press.is_some() {
                    self.draw_lock();
                }
                if !asks && !self.greeting() {
                    let up = -self.speed.get(self.clock).1;
                    if self.lock.up.x > self.h as f32 / 4.0
                        || up > 600.0 * k && self.lock.up.x > 0.0
                    {
                        self.lock.up.v = up;
                        self.unlock();
                    } else {
                        self.lock.up.go(0.0, up);
                    }
                } else if !self.lock.asking && self.lock.fade.is_some() {
                    let part = self.lock.fade.as_ref().map_or(0.0, |f| f.t.x);
                    let fast = -self.speed.get(self.clock).1 / (glass::PULL * k);
                    if what == Touch::Up && (part > 0.4 || fast > 2.5) && fast > -1.5 {
                        self.lock_ask(fast);
                    } else {
                        if let Some(f) = &mut self.lock.fade {
                            f.t.go(0.0, fast.min(0.0));
                        }
                        // What can be pressed is that of the lock screen again.
                        self.draw_lock();
                    }
                    return;
                }
                let Some((x0, y0)) =
                    from.filter(|f| what == Touch::Up && (f.0 - x).hypot(f.1 - y) < 24.0 * k)
                else {
                    return;
                };
                if let Some(p) =
                    press.filter(|p| self.lock.hits.iter().any(|h| h.1 == *p && h.0.has(x0, y0)))
                {
                    self.lock_press(p);
                }
            }
        }
    }

    /// What a corner of the lock screen does: nothing, the torch or Do not disturb.
    fn corner(&self, n: u8) -> &str {
        self.cfg.str(if n == 0 { "lockLeft" } else { "lockRight" })
    }

    fn draw_corners(&mut self, s: &mut Surface) {
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let size = px(54.0);
        for n in 0..2u8 {
            let (glyph, on) = match self.corner(n) {
                "torch" if self.system.torch.is_some() => ("bolt", self.system.torch == Some(true)),
                "dnd" => ("do_not_disturb_on", self.cfg.on("dnd")),
                _ => continue,
            };
            let x = if n == 0 {
                px(28.0)
            } else {
                self.w - px(28.0) - size
            };
            let r = Rect::new(x, self.h - px(52.0) - size, size, size);
            let lit = self.lock.lit == Some(Press::Corner(n));
            let glass = self.glass();
            let t = &self.theme;
            // Held, it grows a little, to say it heard.
            let r = if lit {
                Rect::new(r.x - px(4.0), r.y - px(4.0), r.w + px(8.0), r.h + px(8.0))
            } else {
                r
            };
            let ink = if on {
                steel::raised(s, r, r.w as f32 / 2.0, t, k);
                t.on_primary
            } else {
                glass(s, r, r.w as f32 / 2.0, t, k);
                t.text
            };
            let g = icons::glyph(glyph, px(24.0), ink);
            s.draw(
                &g,
                g.bounds(),
                r.x + (r.w - g.w) / 2,
                r.y + (r.h - g.h) / 2,
                1.0,
            );
            self.lock.hits.push((r, Press::Corner(n)));
        }
    }

    fn lock_press(&mut self, p: Press) {
        if let Press::Corner(n) = p {
            // Held, not brushed: a pocket should not light the torch.
            if self.clock - self.lock.down_at < 0.35 {
                self.lock.hint = "Hold to use".into();
                return self.draw_lock();
            }
            match self.corner(n) {
                "torch" => {
                    if let Some(on) = self.system.torch {
                        self.system.torch = Some(!on);
                        self.actions.push(Action::Change(Change::Torch(!on)));
                    }
                }
                "dnd" => {
                    let on = self.cfg.on("dnd");
                    self.cfg.all.insert("dnd".into(), (!on).into());
                    self.actions.push(Action::Save(vec!["dnd"]));
                }
                _ => {}
            }
            self.lock.hint.clear();
            return self.draw_lock();
        }
        match p {
            Press::Media(what) => self.actions.push(Action::Play(what)),
            Press::Seek => {}
            Press::Who => {
                self.lock.who = (self.lock.who + 1) % self.lock.people.len();
                self.lock.typed.clear();
                self.lock.hint.clear();
            }
            Press::Field => return self.show_keys(Typing::Lock),
            Press::Other => {
                self.lock.account = !self.lock.account;
                self.lock.typed.clear();
                self.lock.hint.clear();
                if self.lock.account {
                    self.show_keys(Typing::Lock)
                } else {
                    self.hide_keys(false)
                }
            }
            _ if self.lock.busy.is_some() || self.lock.vault.wait() > 0 => {}
            Press::Digit(c) if self.lock.typed.len() < 32 => {
                self.click();
                self.lock.hint.clear();
                self.lock.typed.push(c);
            }
            Press::Back => drop(self.lock.typed.pop()),
            Press::Enter => self.lock_check(),
            _ => {}
        }
        self.draw_lock();
    }
    pub(super) fn lock_key(&mut self, k: Key) {
        if self.lock.busy.is_some() || self.lock.vault.wait() > 0 {
            return;
        }
        match k {
            Key::Enter => self.lock_check(),
            Key::Back => drop(self.lock.typed.pop()),
            Key::Char(c) if self.lock.typed.len() < 200 => self.lock.typed.push(c),
            _ => return,
        }
        self.draw_lock();
    }
    /// From a real keyboard: no need to swipe first.
    pub(super) fn lock_hard(&mut self, k: Key) {
        if self.lock.menu {
            return;
        }
        if !self.lock.asking && !self.greeting() {
            if !self.lock_asks() {
                // Somebody may type a password out of habit: none of it may reach what is below.
                if !self.lock.vault.secure() || k == Key::Enter {
                    self.unlock();
                }
                return;
            }
            self.lock_ask(0.0);
        }
        self.lock_key(k);
    }
    fn lock_check(&mut self) {
        if self.lock.typed.is_empty() {
            return;
        }
        let (secret, account) = (std::mem::take(&mut self.lock.typed), self.lock.account);
        self.lock.count = secret.chars().count();
        let mut vault = Vault::load(self.cfg.dir());
        let (send, got) = channel();
        (self.lock.busy, self.lock.late) = (Some(got), false);
        let person = self.lock.people.get(self.lock.who).map(|p| p.name.clone());
        std::thread::spawn(move || {
            let r = match person {
                Some(p) => crate::users::greetd::login(&p, &secret, &["pshell-session"]),
                None if vault.verify(&secret, account) => Ok(()),
                None => Err(if !account && vault.method() == Method::Pin {
                    "Wrong PIN. Try again."
                } else {
                    "Wrong password. Try again."
                }
                .into()),
            };
            let _ = send.send((vault, r.is_ok(), r.err().unwrap_or_default()));
        });
    }

    /// The fingerprint reader has news.
    pub fn finger_said(&mut self, v: crate::services::finger::Verdict) {
        use crate::services::finger::Verdict;
        if !self.lock.scan || self.lock.leaves {
            return;
        }
        let hint = match v {
            Verdict::Match => {
                self.lock.scan = false;
                self.actions.push(Action::Scan(false));
                return self.unlock();
            }
            Verdict::No => {
                self.lock_strict();
                // Starts again in a moment; a few wrong ones and it takes the PIN.
                (self.lock.scan, self.lock.misses) = (false, self.lock.misses + 1);
                self.lock.again = self.clock + if self.lock.misses < 5 { 0.8 } else { f64::MAX };
                "Finger not recognised".into()
            }
            Verdict::Retry(h) => h,
            Verdict::Off => {
                (self.lock.scan, self.lock.again) = (false, f64::MAX);
                return;
            }
        };
        self.lock.hint = hint;
        self.draw_lock();
    }

    // --- the screen and its button

    /// The user did something. False when it only woke the screen.
    fn touched(&mut self) -> bool {
        self.lock.seen = self.clock;
        !self.lock.dark
    }
    /// A hand is about to do something, and it is this late now. Without that a desk where nothing moved would take a
    /// tap for a long press, and a screen would turn off while a mouse is in use. False for a mouse that only wakes
    /// the screen: that must not press anything.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn hand_at(&mut self, t: f64, mouse: bool) -> bool {
        self.clock = t;
        if !self.lock.dark {
            self.lock.seen = t;
        } else if mouse {
            // Not by letting go of it after the screen was turned off.
            if t - self.lock.since > 1.5 {
                self.set_screen(true);
            }
            return false;
        }
        true
    }
    pub(super) fn wakes(&mut self, what: Touch) -> bool {
        if self.lock.dark && what == Touch::Down {
            let twice = self.clock - self.lock.tapped < 0.45;
            self.lock.tapped = self.clock;
            let taps = self.cfg.num("wakeTaps");
            if taps == 1.0 || taps > 1.0 && twice {
                self.lock.tapped = -9.0;
                self.set_screen(true);
                return true; // that touch must not press anything
            }
        }
        !self.touched()
    }
    pub(super) fn set_screen(&mut self, on: bool) {
        self.lock.seen = self.clock;
        if on != self.lock.dark {
            return;
        }
        (self.lock.dark, self.lock.since, self.lock.nap) = (!on, self.clock, None);
        self.actions.push(Action::Screen(on));
        if !on {
            self.lock.menu = false;
            self.lock_off();
        } else if self.locked() && self.glassy() && !self.lock.asking && self.lock_rests() {
            // The light comes on, and the time grows into its place.
            if let Some(rows) = self.lock.tall {
                self.stretch(None, rows);
            }
        }
    }
    /// Something rings: the screen comes on, and stays on.
    pub(super) fn stay_lit(&mut self) {
        self.set_screen(true);
        self.lock.seen = self.clock;
    }
    pub fn is_dark(&self) -> bool {
        self.lock.dark
    }
    /// Power and volume down at once: a picture, and nothing of what either does alone.
    pub(super) fn shot_by_buttons(&mut self) {
        self.lock.held = None;
        self.shade.held = 0;
        if let Some((_, Some(v))) = self.shade.quieter.take() {
            self.volume_was(v);
        }
        self.request_screenshot();
    }
    pub fn power_button(&mut self, down: bool, t: f64) {
        self.clock = t;
        if down {
            // Not the press that just woke it: that one can arrive late.
            // Several presses while it was still waking up all mean the same.
            self.lock.was_on =
                !self.lock.dark && t - self.lock.woke > 5.0 && t - self.lock.back > 1.5;
            self.lock.woke = -9.0;
            self.set_screen(true);
            self.lock.held = Some(t);
            if self.shade.quieter.is_some_and(|q| t - q.0 < TOGETHER) {
                self.shot_by_buttons();
            }
        } else if self.lock.held.take().is_some() && self.lock.was_on {
            self.set_screen(false);
            if self.system.can_sleep && self.cfg.on("powerSleeps") {
                // Falling asleep takes seconds in which no button works: only once nobody seems to want it back.
                self.lock.nap = Some(t + NAP);
                // What isn't on the disk yet would keep it from sleeping for seconds more.
                // SAFETY: sync takes nothing and can't fail.
                std::thread::spawn(|| unsafe { libc::sync() });
            }
        }
    }
    /// The whole device is about to sleep, or woke up, perhaps by a button.
    pub fn sleeps(&mut self, going: bool, button: bool) {
        if going {
            self.lock_off();
            return;
        }
        (self.lock.since, self.lock.back) = (self.clock, self.clock);
        if button && self.lock.dark {
            self.set_screen(true);
            self.lock.woke = self.clock;
        }
    }
    pub fn set_can_sleep(&mut self, can: bool) {
        self.system.can_sleep = can;
    }
    /// An app shows a film, or something else that nobody touches. On the lock screen that counts for nothing.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn keep_awake(&mut self, on: bool) {
        let on = on && !self.lock.on;
        if self.lock.awake != on {
            (self.lock.awake, self.lock.seen) = (on, self.clock);
        }
    }

    pub(super) fn lock_tick(&mut self, dt: f32) -> bool {
        let t = self.clock;
        self.tell_usb();
        if self.lock.seen == 0.0 {
            self.lock.seen = t;
        }
        if self.lock.held.is_some_and(|h| t - h > 0.55) {
            self.lock.held = None;
            self.open_menu();
        }
        // Sleep would cut these off.
        let busy =
            self.line.call.is_some() || self.watch.start.is_some() || self.watch.end.is_some();
        let limit = self.cfg.num("screenTimeout") as f64;
        if !self.lock.dark
            && limit > 0.0
            && !self.cfg.on("awake")
            && !self.lock.awake
            && self.line.call.is_none()
            && t - self.lock.seen > limit
            && !crate::services::usb::copying()
        {
            self.set_screen(false);
        }
        let rest = self.cfg.num("sleepAfter") as f64;
        if self.lock.dark
            && self.system.can_sleep
            && !busy
            && (self.lock.nap.is_some_and(|n| t > n) || rest > 0.0 && t - self.lock.since > rest)
        {
            (self.lock.nap, self.lock.since) = (None, t);
            self.actions.push(Action::Leave(Leave::Sleep));
        }
        if let Some(Ok((vault, good, why))) = self.lock.busy.as_ref().map(|b| b.try_recv()) {
            self.lock.busy = None;
            self.lock.vault = vault;
            if std::mem::take(&mut self.lock.late) {
                self.draw_lock();
            } else if good && self.greeting() {
                self.actions.push(Action::Leave(Leave::Out));
            } else if good {
                self.lock.count = 0;
                self.unlock();
            } else {
                self.lock.hint = why;
                self.lock.wrong = !self.lock.account;
                self.draw_lock();
                self.lock_shakes();
            }
        }
        let shaking = self.lock_shake(dt) | self.glass_tick(dt);
        let scan = self.lock.on
            && !self.lock.dark
            && self.lock.vault.secure()
            && self.lock.busy.is_none()
            && self.lock.up.to == 0.0
            && t >= self.lock.again
            && self.lock.vault.wait() == 0;
        if scan != self.lock.scan {
            self.lock.scan = scan;
            self.actions.push(Action::Scan(scan));
        }
        if !self.lock.on {
            return false;
        }
        if !self.lock.dark && self.lock_rests() && self.lock.up.x == 0.0 {
            self.song_goes();
        }
        let wait = self.lock.vault.wait();
        if wait != self.lock.waited {
            self.lock.waited = wait;
            if self.lock.asking {
                self.draw_lock();
            }
        }
        self.lock_asks(); // the time may be over by now
        if self.lock.from.is_none() {
            self.lock.up.step(dt);
        }
        if self.lock.leaves && !self.lock.up.moving() {
            (self.lock.on, self.lock.leaves) = (false, false);
            self.lock.asking = false;
            self.lock.up.jump(0.0);
            (self.lock.edge, self.lock.fade, self.lock.stretch) = (None, None, None);
            self.layers[Id::Lock as usize].opaque = true;
            // It is as large as the screen: give the memory back.
            self.layers[Id::Lock as usize].set(Surface::new(1, 1));
            self.lock.wall = None;
            (self.lock.bare, self.lock.calm) = Default::default();
        }
        self.lock.up.moving() || shaking
    }
    /// The dots of a wrong PIN shake as a head does.
    fn lock_shakes(&mut self) {
        let r = self.lock.dots;
        let mut pic = Surface::new(r.w, r.h);
        if self.lock.wrong && !r.empty() {
            pic.draw(&self.layers[Id::Lock as usize].s, r, 0, 0, 1.0);
        }
        self.lock.shake = Some((pic, 0.0));
    }
    fn lock_shake(&mut self, dt: f32) -> bool {
        let Some((pic, t)) = self.lock.shake.take() else {
            return false;
        };
        let t = t + dt;
        // Something new was typed, or it is over.
        if t > 0.55 || !self.lock.typed.is_empty() || crate::draw::motion::scale() == 0.0 {
            (self.lock.count, self.lock.wrong) = (0, false);
            self.draw_lock();
            return true;
        }
        let r = self.lock.dots;
        let by = ((t * 42.0).sin() * (-6.0 * t).exp() * 16.0 * self.k).round() as i32;
        let m = self.px(16.0).min(r.w / 2);
        let s = &mut self.layers[Id::Lock as usize].s;
        // The glass is the same all along, so what the dots leave behind is only more of it.
        s.draw(
            &pic,
            Rect::new(m + by, 0, r.w - 2 * m, r.h),
            r.x + m,
            r.y,
            1.0,
        );
        self.drew(Id::Lock, r);
        self.lock.shake = Some((pic, t));
        true
    }
    /// How long nothing can happen by itself.
    pub(super) fn lock_wait(&self) -> f64 {
        if self.lock.busy.is_some() || self.lock.held.is_some() {
            0.04
        } else if self.lock.nap.is_some() {
            0.2
        } else {
            1.0
        }
    }

    pub(super) fn lock_put(&self) -> Option<Put> {
        let up = self.lock.up.x.round().clamp(0.0, self.h as f32) as i32;
        (self.lock_shows() && up < self.h).then(|| Put {
            id: Id::Lock,
            from: Rect::new(0, up, self.w, self.h - up),
            to: Rect::new(0, 0, self.w, self.h - up),
        })
    }

    pub fn can_screenshot(&self) -> bool {
        !self.lock.on && !self.lock.dark && !self.greeting() && self.front() != Some("@setup")
    }

    pub(super) fn request_screenshot(&mut self) {
        if self.can_screenshot() && !self.lock.menu {
            self.actions.push(Action::Screenshot);
        }
    }

    // --- the menu

    /// Over a picture of what is there, which stands still meanwhile: one layer is all it takes.
    pub(super) fn open_menu(&mut self) {
        if self.lock.menu {
            return;
        }
        self.set_screen(true);
        let mut s = Surface::new(self.w, self.h);
        self.compose(&mut s);
        s = self.behind_glass(&s, s.bounds(), Pane::Page, 0.66);
        let l = &mut self.layers[Id::Cover as usize];
        l.opaque = true;
        l.set(s);
        (self.lock.menu, self.lock.sure) = (true, None);
        self.owners.clear();
        self.draw_menu();
    }
    fn draw_menu(&mut self) {
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let mut list = vec![(Leave::Lock, "Lock", "lock")];
        if self.system.can_sleep {
            list.push((Leave::Sleep, "Sleep", "bedtime"));
        }
        if self.greeting() {
            list.remove(0);
        } else if crate::users::people::everyone().len() > 1 {
            list.push((Leave::Out, "Switch user", "group"));
        }
        list.extend([
            (Leave::Restart, "Restart", "restart_alt"),
            (Leave::Off, "Power off", "power_settings_new"),
        ]);
        let mut list: Vec<_> = list
            .into_iter()
            .map(|(what, name, glyph)| (MenuChoice::Leave(what), name, glyph))
            .collect();
        if self.can_screenshot() {
            list.insert(1, (MenuChoice::Screenshot, "Screenshot", "screenshot"));
        }
        let cols = if self.w > self.h {
            list.len() as i32
        } else {
            2
        };
        let rows = (list.len() as i32 + cols - 1) / cols;
        let d = px(78.0).min((self.h / rows - px(48.0)).max(px(34.0)));
        let (cw, ch) = (px(132.0).min(self.w / cols), d + px(48.0));
        let area = Rect::new(
            (self.w - cols * cw) / 2,
            (self.h - rows * ch) / 2,
            cols * cw,
            rows * ch,
        );
        let l = &mut self.layers[Id::Cover as usize];
        // What it lies on is kept beside it, since a button may change.
        if self.lock.choices.is_empty() {
            let mut under = Surface::new(area.w, area.h);
            under.draw(&l.s, area, 0, 0, 1.0);
            self.lock.under = under;
        } else {
            l.s.draw(
                &self.lock.under,
                self.lock.under.bounds(),
                area.x,
                area.y,
                1.0,
            );
        }
        let (s, t) = (&mut l.s, &self.theme);
        self.lock.choices.clear();
        for (i, (what, name, glyph)) in list.into_iter().enumerate() {
            let i = i as i32;
            let c = Rect::new(area.x + i % cols * cw, area.y + i / cols * ch, cw, ch);
            let r = Rect::new(c.x + (cw - d) / 2, c.y + px(4.0), d, d);
            let sure = self.lock.sure.map(MenuChoice::Leave) == Some(what);
            let round = [d as f32 / 2.0; 4];
            let ink = if sure {
                steel::metal(s, r, round, steel::tint(0xc9342b), true, k);
                0xffffff
            } else {
                steel::frost(s, r, round, t, k);
                t.text
            };
            let g = icons::glyph(glyph, px(30.0), ink);
            s.draw(
                &g,
                g.bounds(),
                r.x + (d - g.w) / 2,
                r.y + (d - g.h) / 2,
                1.0,
            );
            let l = self.text.line(
                if sure { "Tap again" } else { name },
                14.0 * k,
                Weight::Medium,
                cw as f32,
            );
            self.text.draw(
                s,
                &l,
                c.x as f32 + (cw as f32 - l.width) / 2.0,
                (r.y + d + px(23.0)) as f32,
                0xff00_0000 | t.text,
            );
            self.lock.choices.push((c, what));
        }
        self.layers[Id::Cover as usize].touch(area);
    }
    pub(super) fn menu_close(&mut self) {
        self.lock.menu = false;
        self.lock.choices.clear();
        self.lock.under = Surface::default();
        self.layers[Id::Cover as usize].set(Surface::new(1, 1));
    }
    pub(super) fn menu_touch(&mut self, what: Touch, x: f32, y: f32) {
        if what != Touch::Up {
            return;
        }
        let hit = self
            .lock
            .choices
            .iter()
            .find(|c| c.0.has(x, y))
            .map(|c| c.1);
        if let Some(MenuChoice::Leave(c @ (Leave::Out | Leave::Restart | Leave::Off))) = hit
            && self.lock.sure != Some(c)
        {
            self.lock.sure = Some(c);
            return self.draw_menu();
        }
        self.menu_close();
        match hit {
            Some(MenuChoice::Screenshot) => self.request_screenshot(),
            Some(MenuChoice::Leave(Leave::Lock)) => self.lock_now(),
            Some(MenuChoice::Leave(c)) => {
                if c == Leave::Sleep {
                    self.set_screen(false);
                }
                self.actions.push(Action::Leave(c));
            }
            None => {}
        }
    }
}
