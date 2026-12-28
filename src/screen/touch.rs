// SPDX-License-Identifier: AGPL-3.0-or-later
//! Touchscreens, touchpads, mice, buttons and keyboards, straight from the kernel, as they come and go. The pointer
//! of a virtual machine counts as a finger.

use crate::launcher::Touch;
use crate::launcher::nav::Go;
use std::fs::File;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, RawFd};

const EV_SYN: u16 = 0;
/// The kernel had no more room and threw events away.
const DROPPED: u16 = 3;
const EV_KEY: u16 = 1;
const EV_ABS: u16 = 3;
const EV_REL: u16 = 2;
const REL_X: u16 = 0;
const REL_Y: u16 = 1;
const REL_HWHEEL: u16 = 6;
const REL_WHEEL: u16 = 8;
const SLOT: u16 = 0x2f;
const X: u16 = 0x35;
const Y: u16 = 0x36;
const FINGER: u16 = 0x39;
const PEN_X: u16 = 0;
const PEN_Y: u16 = 1;
const KEY_A: usize = 30;
const BUTTON: u16 = 0x110;
const RIGHT_BUTTON: u16 = 0x111;
const ON_PAD: usize = 0x145;
const TOUCHING: u16 = 0x14a;
const KEY_POWER: u16 = 116;
/// The home button, as phones and as keyboards call it.
const KEY_HOMEPAGE: u16 = 172;
const KEY_HOME: u16 = 102;
/// What phones have beside it: back, a menu that nothing has any more, and two names for recent apps.
const KEY_BACK: u16 = 158;
const KEY_MENU: u16 = 139;
const KEY_RECENTS: u16 = 254;
const KEY_APPSELECT: u16 = 0x244;
const KEY_QUIETER: u16 = 114;
const KEY_LOUDER: u16 = 115;
/// The kernel's event: two machine words of time, then type, code and value.
const WORDS: usize = 2 * size_of::<usize>();
const SIZE: usize = WORDS + 8;
const FOLDER: &str = "/dev/input";

/// A touch on a touchpad is a click when it is this short, in seconds, and moves this little, in parts of the pad.
const TAP: f64 = 0.2;
const STILL: f32 = 0.02;
/// How far two fingers go on a touchpad for one step of a wheel, in parts of the pad.
const STEP: f32 = 0.04;

struct Device {
    file: File,
    /// Its name in /dev/input.
    name: std::ffi::OsString,
    range: Option<[(i32, i32); 2]>,
    keyboard: bool,
    /// It has a home button that isn't one of a keyboard's many.
    home: bool,
    /// One pointer instead of fingers.
    pointer: bool,
    /// A mouse: it moves by steps, and has buttons and a wheel.
    mouse: bool,
    rel: (i32, i32),
    wheel: (i32, i32),
    /// A touchpad: it moves the mouse's pointer.
    pad: Option<Pad>,
    slot: usize,
    fingers: [Finger; 10],
    /// The keys and buttons that are down.
    held: Vec<u16>,
    /// Events were lost: nothing counts until the next whole one.
    dropped: bool,
    /// When the event being read happened, in seconds.
    time: f64,
}

#[derive(Default)]
struct Pad {
    /// How many fingers are on it, and the most there were since the first came down.
    now: usize,
    most: usize,
    since: f64,
    /// How far they went since then, in parts of the pad.
    far: f32,
    /// The middle of the fingers, the last time.
    at: Option<(f32, f32)>,
    /// What is pressed with the pad itself: the left button, or the right one with two fingers.
    pressed: Option<u16>,
}

#[derive(Clone, Copy, Default)]
struct Finger {
    at: (i32, i32),
    down: bool,
    was: bool,
    moved: bool,
}

#[derive(Debug, PartialEq)]
pub enum Event {
    /// What, which finger, and where.
    Touch(Touch, i32, f32, f32),
    /// The power button, and whether it went down.
    Power(bool),
    /// The home button, and whether it went down.
    Home(bool),
    /// A button beside it was pressed.
    Go(Go),
    /// A volume button: -1 or 1 while it is held, then 0.
    Volume(i32),
    /// A key of a real keyboard: its code, and 0 for up, 1 for down, 2 while it repeats.
    Key(u16, i32),
    /// A mouse moved by this much.
    Move(f32, f32),
    /// A button of a mouse, by its kernel code, and whether it went down.
    Click(u16, bool),
    /// The wheel: steps down and to the right.
    Wheel(f32, f32),
    /// Where a mouse or a virtual machine's pointer is on the panel, and whether it is pressed, to show it.
    Pointer(f32, f32, bool),
}

fn range(f: &File, axis: u16) -> Option<(i32, i32)> {
    let mut v = [0i32; 6]; // value, minimum, maximum, fuzz, flat, resolution
    // EVIOCGABS(axis): read a struct input_absinfo.
    let ask =
        2u32 << 30 | (size_of_val(&v) as u32) << 16 | (b'E' as u32) << 8 | (0x40 + axis as u32);
    // SAFETY: the kernel writes one input_absinfo, which is these six numbers.
    let ok = unsafe { libc::ioctl(f.as_raw_fd(), ask as _, v.as_mut_ptr()) } >= 0;
    (ok && v[2] > v[1]).then_some((v[1], v[2]))
}

/// The keys and buttons a device has, as bits.
fn keys(f: &File) -> [u8; 96] {
    let mut v = [0u8; 96];
    // EVIOCGBIT(EV_KEY).
    let ask = 2u32 << 30 | (v.len() as u32) << 16 | (b'E' as u32) << 8 | (0x20 + EV_KEY as u32);
    // SAFETY: the kernel writes at most the length given.
    unsafe { libc::ioctl(f.as_raw_fd(), ask as _, v.as_mut_ptr()) };
    v
}

fn called(f: &File) -> String {
    let mut v = [0u8; 80];
    // EVIOCGNAME.
    let ask = 2u32 << 30 | (v.len() as u32) << 16 | (b'E' as u32) << 8 | 0x06;
    // SAFETY: the kernel writes at most the length given.
    unsafe { libc::ioctl(f.as_raw_fd(), ask as _, v.as_mut_ptr()) };
    let end = v.iter().position(|c| *c == 0).unwrap_or(v.len());
    String::from_utf8_lossy(&v[..end]).into_owned()
}

/// The touch keyboard for the text console of postmarketOS and Orchard. It types what is touched below our picture,
/// where nobody sees it, and is no keyboard that somebody has.
fn of_the_console(name: &str) -> bool {
    name.to_lowercase().contains("buffyboard")
}

/// Whether what touches it is right on the picture, as on a touchscreen.
fn direct(f: &File) -> bool {
    let mut v = [0u8; 4];
    // EVIOCGPROP.
    let ask = 2u32 << 30 | (v.len() as u32) << 16 | (b'E' as u32) << 8 | 0x09;
    // SAFETY: the kernel writes at most the length given.
    unsafe { libc::ioctl(f.as_raw_fd(), ask as _, v.as_mut_ptr()) };
    v[0] & 2 != 0
}

/// All input devices there are. New ones are found while the shell runs, and those that are gone are let go.
pub struct Inputs {
    all: Vec<Device>,
    /// Tells when something changes in /dev/input.
    watch: Option<File>,
}

impl Inputs {
    pub fn new() -> Inputs {
        // Before looking the first time, so that nothing is missed in between.
        let mut i = Inputs {
            all: vec![],
            watch: watch(),
        };
        if i.watch.is_none() {
            eprintln!("keyboards and mice are only found at the start");
        }
        i.look();
        i
    }

    /// Opens what isn't open yet. The rights often come a moment after the file, and tell again.
    fn look(&mut self) {
        for e in std::fs::read_dir(FOLDER).into_iter().flatten().flatten() {
            let name = e.file_name();
            if name.to_string_lossy().starts_with("event")
                && !self.all.iter().any(|d| d.name == name)
                && let Some(d) = Device::open(&e.path(), name)
            {
                self.all.push(d);
            }
        }
    }

    /// Whether there is a keyboard with letters.
    pub fn keyboard(&self) -> bool {
        self.all.iter().any(|d| d.keyboard)
    }
    /// Whether the device has a home button.
    pub fn home_button(&self) -> bool {
        self.all.iter().any(|d| d.home)
    }

    /// What to wait for, in the order that `read` wants the answers.
    pub fn fds(&self) -> impl Iterator<Item = RawFd> {
        let all = self.all.iter().map(|d| d.file.as_raw_fd());
        all.chain(self.watch.iter().map(|w| w.as_raw_fd()))
    }

    /// `polled` is what became of `fds`.
    pub fn read(&mut self, polled: &[libc::pollfd], w: i32, h: i32, out: &mut Vec<Event>) {
        let mut answers = polled.iter().map(|p| p.revents);
        self.all.retain_mut(|d| {
            let r = answers.next().unwrap_or(0);
            let gone = r & libc::POLLIN != 0 && !d.read(w, h, out)
                || r & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0;
            if gone {
                // Without this the poll would return at once, for ever.
                d.release(w, h, out);
            }
            !gone
        });
        if answers.next().is_some_and(|r| r != 0)
            && let Some(f) = &mut self.watch
        {
            let mut b = [0u8; 4096];
            while f.read(&mut b).is_ok_and(|n| n > 0) {}
            self.look();
        }
    }
}

fn watch() -> Option<File> {
    // SAFETY: a new descriptor, which nobody else has.
    let f = unsafe {
        let fd = libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC);
        (fd >= 0).then(|| File::from_raw_fd(fd))?
    };
    let folder = std::ffi::CString::new(FOLDER).ok()?;
    let what = libc::IN_CREATE | libc::IN_ATTRIB | libc::IN_MOVED_TO;
    // SAFETY: the name outlives the call.
    let ok = unsafe { libc::inotify_add_watch(f.as_raw_fd(), folder.as_ptr(), what) } >= 0;
    ok.then_some(f)
}

impl Device {
    fn open(path: &std::path::Path, name: std::ffi::OsString) -> Option<Device> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = File::options()
            .read(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(path)
            .ok()?;
        let bits = keys(&file);
        let has = |k: usize| bits[k / 8] >> (k % 8) & 1 == 1;
        let axes = |x, y| range(&file, x).zip(range(&file, y)).map(|(x, y)| [x, y]);
        let fingers = axes(X, Y);
        let pointer =
            fingers.is_none() && (has(BUTTON as usize) || has(TOUCHING as usize)) && !has(ON_PAD);
        let range = if pointer { axes(PEN_X, PEN_Y) } else { fingers };
        // Buttons but no place on the panel: it moves by steps.
        let mouse = pointer && range.is_none();
        let pad = has(ON_PAD) && fingers.is_some() && !direct(&file);
        let pointer = pointer && !mouse;
        let keyboard = has(KEY_A);
        if keyboard && of_the_console(&called(&file)) {
            return None;
        }
        // Otherwise what is typed, passwords too, also goes to the text console below. And that may have a keyboard
        // for touchscreens, which would type along. The kernel lets go of them when the shell ends, however it ends.
        if keyboard || fingers.is_some() && direct(&file) {
            // SAFETY: EVIOCGRAB takes a number.
            unsafe { libc::ioctl(file.as_raw_fd(), 0x4004_4590u32 as _, 1) };
        }
        Some(Device {
            pointer,
            mouse,
            keyboard,
            home: !keyboard && (has(KEY_HOMEPAGE as usize) || has(KEY_HOME as usize)),
            pad: pad.then(Pad::default),
            ..Device::new(file, name, range)
        })
    }

    /// One that does nothing yet.
    fn new(file: File, name: std::ffi::OsString, range: Option<[(i32, i32); 2]>) -> Device {
        Device {
            file,
            name,
            range,
            keyboard: false,
            home: false,
            pointer: false,
            mouse: false,
            rel: (0, 0),
            wheel: (0, 0),
            pad: None,
            slot: 0,
            fingers: Default::default(),
            held: vec![],
            dropped: false,
            time: 0.0,
        }
    }

    /// False when the device is gone.
    fn read(&mut self, w: i32, h: i32, out: &mut Vec<Event>) -> bool {
        let mut b = [0u8; SIZE * 64];
        loop {
            let n = match self.file.read(&mut b) {
                Ok(0) => return true,
                Ok(n) => n,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return e.kind() == std::io::ErrorKind::WouldBlock,
            };
            for e in b[..n].as_chunks::<SIZE>().0 {
                let (at, e) = e.split_at(WORDS);
                let (s, us) = at.split_at(size_of::<usize>());
                let word = |b: &[u8]| usize::from_ne_bytes(b.try_into().unwrap_or_default());
                self.time = word(s) as f64 + word(us) as f64 / 1e6;
                let (kind, code) = (
                    u16::from_ne_bytes([e[0], e[1]]),
                    u16::from_ne_bytes([e[2], e[3]]),
                );
                self.take(
                    kind,
                    code,
                    i32::from_ne_bytes([e[4], e[5], e[6], e[7]]),
                    w,
                    h,
                    out,
                );
            }
        }
    }

    /// Lets go of everything that is down: the device went away, or what happened to it is unknown.
    fn release(&mut self, w: i32, h: i32, out: &mut Vec<Event>) {
        if self.pad.is_none()
            && let Some([x, y]) = self.range
        {
            for (i, f) in self.fingers.iter().enumerate().filter(|(_, f)| f.was) {
                let (x, y) = (map(f.at.0, x, w), map(f.at.1, y, h));
                out.push(Event::Touch(Touch::Cancel, i as i32, x, y));
            }
        }
        self.fingers = Default::default();
        for code in std::mem::take(&mut self.held) {
            self.take(EV_KEY, code, 0, w, h, out);
        }
        if let Some(b) = self.pad.as_mut().and_then(|p| std::mem::take(p).pressed) {
            out.push(Event::Click(b, false));
        }
    }

    fn take(&mut self, kind: u16, code: u16, v: i32, w: i32, h: i32, out: &mut Vec<Event>) {
        if (kind, code) == (EV_SYN, DROPPED) {
            self.dropped = true;
            return;
        }
        if self.dropped {
            if (kind, code) == (EV_SYN, 0) {
                self.dropped = false;
                self.release(w, h, out);
            }
            return;
        }
        if kind == EV_KEY && v < 2 {
            self.held.retain(|k| *k != code);
            if v == 1 {
                self.held.push(code);
            }
        }
        match (kind, code) {
            (EV_KEY, KEY_POWER) if v < 2 => out.push(Event::Power(v == 1)),
            (EV_KEY, KEY_QUIETER | KEY_LOUDER) if v < 2 => out.push(Event::Volume(if v == 0 {
                0
            } else if code == KEY_LOUDER {
                1
            } else {
                -1
            })),
            (EV_KEY, KEY_HOMEPAGE) if v < 2 => out.push(Event::Home(v == 1)),
            (EV_KEY, KEY_HOME) if !self.keyboard && v < 2 => out.push(Event::Home(v == 1)),
            (EV_KEY, KEY_BACK) if !self.keyboard && v == 1 => out.push(Event::Go(Go::Back)),
            (EV_KEY, KEY_MENU | KEY_RECENTS | KEY_APPSELECT) if !self.keyboard && v == 1 => {
                out.push(Event::Go(Go::Recents))
            }
            (EV_KEY, BUTTON..=0x112) if self.mouse && v < 2 => out.push(Event::Click(code, v == 1)),
            (EV_REL, REL_X) if self.mouse => self.rel.0 += v,
            (EV_REL, REL_Y) if self.mouse => self.rel.1 += v,
            (EV_REL, REL_WHEEL) if self.mouse => self.wheel.0 -= v,
            (EV_REL, REL_HWHEEL) if self.mouse => self.wheel.1 += v,
            (EV_SYN, 0) if self.mouse => {
                let (rel, wheel) = (
                    std::mem::take(&mut self.rel),
                    std::mem::take(&mut self.wheel),
                );
                if rel != (0, 0) {
                    out.push(Event::Move(rel.0 as f32, rel.1 as f32));
                }
                if wheel != (0, 0) {
                    out.push(Event::Wheel(wheel.0 as f32, wheel.1 as f32));
                }
            }
            (EV_KEY, BUTTON..=0x112) if self.pad.is_some() && v < 2 => {
                let Some(p) = &mut self.pad else { return };
                if v == 1 {
                    let b = if code == BUTTON && p.now == 2 {
                        RIGHT_BUTTON
                    } else {
                        code
                    };
                    p.pressed = Some(b);
                    out.push(Event::Click(b, true));
                } else if let Some(b) = p.pressed.take() {
                    out.push(Event::Click(b, false));
                }
            }
            (EV_KEY, BUTTON | TOUCHING) if self.pointer => self.fingers[0].down = v > 0,
            (EV_ABS, PEN_X) if self.pointer => {
                (self.fingers[0].at.0, self.fingers[0].moved) = (v, true)
            }
            (EV_ABS, PEN_Y) if self.pointer => {
                (self.fingers[0].at.1, self.fingers[0].moved) = (v, true)
            }
            (EV_KEY, 1..=255) if self.keyboard => out.push(Event::Key(code, v)),
            (EV_ABS, SLOT) => self.slot = v.max(0) as usize,
            (EV_ABS, FINGER | X | Y) => {
                let Some(f) = self.fingers.get_mut(self.slot) else {
                    return;
                };
                match code {
                    FINGER => f.down = v >= 0,
                    X => (f.at.0, f.moved) = (v, true),
                    _ => (f.at.1, f.moved) = (v, true),
                }
            }
            (EV_SYN, 0) if self.pad.is_some() => self.pad_moved(w, out),
            (EV_SYN, 0) => {
                let Some([x, y]) = self.range else { return };
                let f = &self.fingers[0];
                if self.pointer && (f.moved || f.was != f.down) {
                    out.push(Event::Pointer(map(f.at.0, x, w), map(f.at.1, y, h), f.down));
                }
                for (i, f) in self.fingers.iter_mut().enumerate() {
                    let what = match (f.was, f.down) {
                        (false, true) => Touch::Down,
                        (true, false) => Touch::Up,
                        (true, true) if f.moved => Touch::Move,
                        _ => continue,
                    };
                    (f.was, f.moved) = (f.down, false);
                    out.push(Event::Touch(
                        what,
                        i as i32,
                        map(f.at.0, x, w),
                        map(f.at.1, y, h),
                    ));
                }
                self.fingers[0].moved = false;
            }
            _ => {}
        }
    }

    /// One finger on a touchpad moves the pointer, two turn the wheel, and a short touch is a click: with one
    /// finger the left button, with two the right.
    fn pad_moved(&mut self, w: i32, out: &mut Vec<Event>) {
        let (Some(p), Some([x, y])) = (&mut self.pad, self.range) else {
            return;
        };
        // Both ways in parts of the width, so that a circle stays one.
        let wide = (x.1 - x.0 + 1) as f32;
        let down = self.fingers.iter().filter(|f| f.down);
        let (n, sum) = down.fold((0, (0.0, 0.0)), |(n, s), f| {
            let at = ((f.at.0 - x.0) as f32, (f.at.1 - y.0) as f32);
            (n + 1, (s.0 + at.0 / wide, s.1 + at.1 / wide))
        });
        if n > 0 && p.now == 0 {
            (p.since, p.far, p.most) = (self.time, 0.0, 0);
        }
        p.most = p.most.max(n);
        let tapped = n == 0
            && p.now > 0
            && self.time - p.since < TAP
            && p.far < STILL
            && p.pressed.is_none();
        // With another number of fingers the middle is somewhere else, and nothing has moved.
        let last = p.at.take().filter(|_| n == p.now);
        p.now = n;
        if n > 0 {
            let at = (sum.0 / n as f32, sum.1 / n as f32);
            p.at = Some(at);
            if let Some((dx, dy)) = last.map(|l| (at.0 - l.0, at.1 - l.1)) {
                p.far += dx.hypot(dy);
                match n {
                    _ if (dx, dy) == (0.0, 0.0) => {}
                    // What is under the fingers goes with them.
                    2 if p.pressed.is_none() => out.push(Event::Wheel(-dy / STEP, -dx / STEP)),
                    1 | 2 => out.push(Event::Move(dx * w as f32, dy * w as f32)),
                    _ => {}
                }
            }
        }
        if let (true, Some(b)) = (tapped, [BUTTON, RIGHT_BUTTON].get(p.most.wrapping_sub(1))) {
            out.extend([Event::Click(*b, true), Event::Click(*b, false)]);
        }
    }
}

/// Where a place on the device is on a screen of this size.
fn map(v: i32, r: (i32, i32), size: i32) -> f32 {
    (v - r.0) as f32 / (r.1 - r.0 + 1) as f32 * size as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(most: Option<i32>) -> Device {
        let null = File::open("/dev/null").unwrap();
        Device::new(null, "event0".into(), most.map(|m| [(0, m), (0, m)]))
    }
    fn all(d: &mut Device, events: &[(u16, u16, i32)]) -> Vec<Event> {
        let mut out = vec![];
        for &(k, c, v) in events {
            d.take(k, c, v, 1280, 800, &mut out);
        }
        out
    }

    #[test]
    fn what_is_unplugged_lets_go() {
        // A finger on it, which must not count as a tap, and a second one that already left.
        let mut d = device(Some(1023));
        let touch = [(3, FINGER, 5), (3, X, 512), (3, Y, 256), (0, 0, 0)];
        all(&mut d, &touch);
        let mut out = vec![];
        d.release(1280, 800, &mut out);
        assert_eq!(out, [Event::Touch(Touch::Cancel, 0, 640.0, 200.0)]);
        // Keys and buttons that were down come up, once.
        let mut d = device(None);
        d.keyboard = true;
        all(
            &mut d,
            &[(1, 42, 1), (1, 30, 1), (1, 30, 0), (1, KEY_POWER, 1)],
        );
        let mut out = vec![];
        d.release(1280, 800, &mut out);
        d.release(1280, 800, &mut out);
        assert_eq!(out, [Event::Key(42, 0), Event::Power(false)]);
        let mut d = device(None);
        d.mouse = true;
        all(&mut d, &[(1, BUTTON, 1)]);
        let mut out = vec![];
        d.release(1280, 800, &mut out);
        assert_eq!(out, [Event::Click(BUTTON, false)]);
    }

    #[test]
    fn lost_events_leave_nothing_down() {
        let mut d = device(Some(1023));
        all(
            &mut d,
            &[(3, FINGER, 5), (3, X, 512), (3, Y, 256), (0, 0, 0)],
        );
        let lost = [(0, DROPPED, 0), (3, X, 9), (0, 0, 0), (3, X, 10), (0, 0, 0)];
        let out = all(&mut d, &lost);
        assert_eq!(out, [Event::Touch(Touch::Cancel, 0, 640.0, 200.0)]);
        // The next finger counts again.
        let out = all(&mut d, &[(3, FINGER, 6), (3, X, 0), (3, Y, 0), (0, 0, 0)]);
        assert_eq!(out, [Event::Touch(Touch::Down, 0, 0.0, 0.0)]);
    }

    #[test]
    fn a_touchpad() {
        let mut d = device(Some(999));
        d.pad = Some(Pad::default());
        let down = |slot, x, y| [(3, SLOT, slot), (3, FINGER, 5), (3, X, x), (3, Y, y)];
        let up = |slot| [(3, SLOT, slot), (3, FINGER, -1)];
        let sync = [(0, 0, 0)];
        // Where the finger comes down says nothing; only its way does.
        assert_eq!(all(&mut d, &[&down(0, 500, 500)[..], &sync].concat()), []);
        let out = all(&mut d, &[(3, X, 600), (0, 0, 0)]);
        assert!(matches!(out[..], [Event::Move(x, 0.0)] if (x - 128.0).abs() < 0.01));
        // It went too far to be a click.
        assert_eq!(all(&mut d, &[&up(0)[..], &sync].concat()), []);
        // A short touch is one, with two fingers of the right button.
        let click = |b| [Event::Click(b, true), Event::Click(b, false)];
        all(&mut d, &[&down(0, 500, 500)[..], &sync].concat());
        d.time += 0.1;
        assert_eq!(all(&mut d, &[&up(0)[..], &sync].concat()), click(BUTTON));
        all(
            &mut d,
            &[&down(0, 400, 500)[..], &down(1, 600, 500), &sync].concat(),
        );
        d.time += 0.1;
        let both = [&up(0)[..], &up(1), &sync].concat();
        assert_eq!(all(&mut d, &both), click(RIGHT_BUTTON));
        // A long one isn't.
        all(&mut d, &[&down(0, 500, 500)[..], &sync].concat());
        d.time += 1.0;
        assert_eq!(all(&mut d, &[&up(0)[..], &sync].concat()), []);
        // Two fingers up: what is under them goes up as well, so the wheel turns down.
        all(
            &mut d,
            &[&down(0, 400, 500)[..], &down(1, 600, 500), &sync].concat(),
        );
        let way = [
            (3, SLOT, 0),
            (3, Y, 460),
            (3, SLOT, 1),
            (3, Y, 460),
            (0, 0, 0),
        ];
        let out = all(&mut d, &way);
        assert!(
            matches!(out[..], [Event::Wheel(y, x)] if (y - 1.0).abs() < 0.01 && x.abs() < 0.01)
        );
        // Pressed with two fingers it is the right button, until it comes up again.
        assert_eq!(
            all(&mut d, &[(1, BUTTON, 1)]),
            [Event::Click(RIGHT_BUTTON, true)]
        );
        assert_eq!(
            all(&mut d, &[(1, BUTTON, 0)]),
            [Event::Click(RIGHT_BUTTON, false)]
        );
    }

    #[test]
    fn two_fingers() {
        let mut d = device(Some(1023));
        let mut out = vec![];
        for (k, c, v) in [
            (3, FINGER, 5),
            (3, X, 512),
            (3, Y, 256),
            (0, 0, 0),
            (3, SLOT, 1),
            (3, FINGER, 6),
            (3, X, 1),
            (0, 0, 0),
            (3, SLOT, 0),
            (3, X, 0),
            (0, 0, 0),
            (3, FINGER, -1),
            (0, 0, 0),
            (1, KEY_POWER, 1),
        ] {
            d.take(k, c, v, 1280, 800, &mut out);
        }
        assert_eq!(
            out,
            [
                Event::Touch(Touch::Down, 0, 640.0, 200.0),
                Event::Touch(Touch::Down, 1, 1.25, 0.0),
                Event::Touch(Touch::Move, 0, 0.0, 200.0),
                Event::Touch(Touch::Up, 0, 0.0, 200.0),
                Event::Power(true)
            ]
        );
    }

    #[test]
    fn a_mouse() {
        let mut d = device(None);
        d.mouse = true;
        let mut out = vec![];
        for (k, c, v) in [
            (EV_REL, REL_X, 5),
            (EV_REL, REL_Y, -3),
            (EV_SYN, 0, 0),
            (EV_KEY, BUTTON, 1),
            (EV_SYN, 0, 0),
            (EV_KEY, BUTTON, 0),
            (EV_KEY, 0x111, 1),
            (EV_REL, REL_WHEEL, -1),
            (EV_SYN, 0, 0),
            (EV_SYN, 0, 0),
        ] {
            d.take(k, c, v, 1280, 800, &mut out);
        }
        assert_eq!(
            out,
            [
                Event::Move(5.0, -3.0),
                Event::Click(0x110, true),
                Event::Click(0x110, false),
                Event::Click(0x111, true),
                // The wheel turned towards the user once: one step down.
                Event::Wheel(1.0, 0.0),
            ]
        );
    }

    #[test]
    fn a_virtual_machine() {
        let mut d = device(Some(1023));
        (d.keyboard, d.pointer) = (true, true);
        let mut out = vec![];
        for (k, c, v) in [
            (3, PEN_X, 512),
            (3, PEN_Y, 256),
            (0, 0, 0),
            (1, BUTTON, 1),
            (0, 0, 0),
            (1, BUTTON, 0),
            (0, 0, 0),
            (1, 30, 1),
        ] {
            d.take(k, c, v, 1280, 800, &mut out);
        }
        assert_eq!(
            out,
            [
                // Where the ring goes: moved, pressed and let go.
                Event::Pointer(640.0, 200.0, false),
                Event::Pointer(640.0, 200.0, true),
                Event::Touch(Touch::Down, 0, 640.0, 200.0),
                Event::Pointer(640.0, 200.0, false),
                Event::Touch(Touch::Up, 0, 640.0, 200.0),
                Event::Key(30, 1)
            ]
        );
    }

    #[test]
    fn the_keyboard_of_the_console_is_none() {
        assert!(of_the_console("buffyboard") && of_the_console("Buffyboard keyboard"));
        assert!(!of_the_console("Apple Wireless Keyboard") && !of_the_console(""));
    }

    #[test]
    fn the_buttons_of_a_phone() {
        // As on an iPhone 5: a few buttons, and none of a keyboard's letters.
        let mut d = device(None);
        let press = [
            (1, KEY_HOMEPAGE, 1),
            (1, KEY_HOMEPAGE, 2),
            (1, KEY_HOMEPAGE, 0),
            (1, KEY_BACK, 1),
            (1, KEY_BACK, 0),
            (1, KEY_APPSELECT, 1),
        ];
        let is = [
            Event::Home(true),
            Event::Home(false),
            Event::Go(Go::Back),
            Event::Go(Go::Recents),
        ];
        assert_eq!(all(&mut d, &press), is);
        // The Home key of a keyboard goes to the start of a line.
        d.keyboard = true;
        assert_eq!(all(&mut d, &[(1, KEY_HOME, 1)]), [Event::Key(KEY_HOME, 1)]);
        d.keyboard = false;
        assert_eq!(all(&mut d, &[(1, KEY_HOME, 1)]), [Event::Home(true)]);
        // Unplugged with the button down, it isn't held for ever.
        let mut out = vec![];
        d.release(1280, 800, &mut out);
        assert!(out.contains(&Event::Home(false)), "{out:?}");
    }
}
