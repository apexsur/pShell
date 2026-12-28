// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cameras that the kernel offers as Video4Linux devices, which give finished pictures as webcams do, and those of
//! phones through PipeWire. A thread of its own takes the pictures, so the shell never waits for one.

mod pipe;

use crate::draw::surface::Surface;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Facing {
    Front,
    Back,
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Camera {
    pub path: PathBuf,
    pub name: String,
    pub facing: Facing,
    /// Quarter turns clockwise that make its pictures upright.
    pub turns: u8,
    /// Set for one that PipeWire has. The others are the kernel's.
    node: Option<pipe::Node>,
}

/// How the bytes of a picture are laid out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    Jpeg,
    Yuyv,
    Uyvy,
    Nv12,
    /// Light, then the two colours, each a quarter as large.
    I420,
    Rgb,
    Bgr,
}

/// A picture as the camera gave it.
#[derive(Clone, Copy)]
pub struct Raw<'a> {
    pub format: Format,
    pub w: usize,
    pub h: usize,
    /// Bytes from one row to the next.
    pub stride: usize,
    pub data: &'a [u8],
}

fn colour(y: u8, u: u8, v: u8) -> u32 {
    // BT.601 with the short range, as nearly all cameras give it.
    let (y, u, v) = ((y as i32 - 16).max(0) * 298, u as i32 - 128, v as i32 - 128);
    let c = |v: i32| ((v + 128) >> 8).clamp(0, 255) as u32;
    0xff00_0000 | c(y + 409 * v) << 16 | c(y - 100 * u - 208 * v) << 8 | c(y + 516 * u)
}

impl Raw<'_> {
    /// The picture, with only each `step`th pixel. None when bytes are missing.
    pub fn surface(&self, step: usize) -> Option<Surface> {
        let step = step.max(1);
        if self.format == Format::Jpeg {
            let i =
                image::load_from_memory_with_format(self.data, image::ImageFormat::Jpeg).ok()?;
            let i = i.into_rgb8();
            let (w, h) = (i.width() as usize, i.height() as usize);
            let raw = Raw {
                format: Format::Rgb,
                w,
                h,
                stride: w * 3,
                data: &i,
            };
            return raw.surface(step);
        }
        let (w, h) = (self.w / step, self.h / step);
        let (each, rows) = match self.format {
            Format::Rgb | Format::Bgr => (3, self.h),
            Format::Nv12 | Format::I420 => (1, self.h + self.h / 2),
            _ => (2, self.h),
        };
        if w == 0 || h == 0 || self.stride < self.w * each || self.data.len() < self.stride * rows {
            return None;
        }
        let mut s = Surface::new(w as i32, h as i32);
        for (y, out) in s.px.chunks_exact_mut(w).enumerate() {
            let y = y * step;
            let row = &self.data[y * self.stride..][..self.stride];
            match self.format {
                Format::Nv12 => {
                    let uv = &self.data[(self.h + y / 2) * self.stride..][..self.stride];
                    for (x, o) in out.iter_mut().enumerate() {
                        let x = x * step;
                        *o = colour(row[x], uv[x & !1], uv[(x & !1) + 1]);
                    }
                }
                Format::I420 => {
                    let half = self.stride / 2;
                    let u = self.h * self.stride + y / 2 * half;
                    let v = u + self.h / 2 * half;
                    let (u, v) = (&self.data[u..][..half], &self.data[v..][..half]);
                    for (x, o) in out.iter_mut().enumerate() {
                        let x = x * step;
                        *o = colour(row[x], u[x / 2], v[x / 2]);
                    }
                }
                Format::Rgb | Format::Bgr => {
                    let (r, b) = if self.format == Format::Rgb {
                        (0, 2)
                    } else {
                        (2, 0)
                    };
                    for (o, p) in out.iter_mut().zip(row.chunks_exact(3).step_by(step)) {
                        let c = |i: usize| p[i] as u32;
                        *o = 0xff00_0000 | c(r) << 16 | c(1) << 8 | c(b);
                    }
                }
                _ => {
                    // Two pixels share their colour.
                    let (luma, chroma) = if self.format == Format::Yuyv {
                        (0, 1)
                    } else {
                        (1, 0)
                    };
                    for (x, o) in out.iter_mut().enumerate() {
                        let x = x * step;
                        let two = &row[(x & !1) * 2..][..4];
                        *o = colour(two[(x & 1) * 2 + luma], two[chroma], two[chroma + 2]);
                    }
                }
            }
        }
        Some(s)
    }
}

/// Quarter turns clockwise, and then left and right the other way round as in a mirror.
pub fn turned(s: Surface, turns: u8, mirror: bool) -> Surface {
    if turns % 4 == 0 && !mirror {
        return s;
    }
    let (w, h) = if turns % 2 == 0 {
        (s.w, s.h)
    } else {
        (s.h, s.w)
    };
    let mut out = Surface::new(w, h);
    for (y, row) in (0..).zip(out.px.chunks_exact_mut(w as usize)) {
        for (x, o) in (0..).zip(row) {
            let x = if mirror { w - 1 - x } else { x };
            let (sx, sy) = match turns % 4 {
                1 => (y, s.h - 1 - x),
                2 => (s.w - 1 - x, s.h - 1 - y),
                3 => (s.w - 1 - y, x),
                _ => (x, y),
            };
            *o = s.px[(sy * s.w + sx) as usize];
        }
    }
    out
}

/// Writes a photo: whole or not at all.
fn save(s: &Surface, to: &std::path::Path) -> Result<(), String> {
    let rgb: Vec<u8> = (s.px.iter())
        .flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8])
        .collect();
    let mut data = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut data, 92)
        .encode(&rgb, s.w as u32, s.h as u32, image::ExtendedColorType::Rgb8)
        .map_err(|e| e.to_string())?;
    crate::native::write(to, &data).map_err(|e| e.to_string())
}

/// Gives a picture to whoever waits for one, for the screen or as a photo. True when somebody looks.
fn hand_on(
    raw: &Raw,
    bad: bool,
    cam: &Camera,
    step: usize,
    shared: &Mutex<Shared>,
) -> Result<bool, String> {
    let (free, shoot) = {
        let mut s = shared.lock().map_err(|e| e.to_string())?;
        // With a bad one, the photo waits for the next.
        let shoot = if bad { None } else { s.shoot.take() };
        (s.seen.is_none(), shoot)
    };
    if let Some(to) = shoot {
        // As others see it, also from the front.
        let r = (raw.surface(1).ok_or("the picture is broken".to_owned()))
            .and_then(|s| save(&turned(s, cam.turns, false), &to))
            .map(|()| to);
        shared.lock().map_err(|e| e.to_string())?.shot = Some(r);
    }
    // One that nobody would see isn't worth the work.
    if free
        && !bad
        && let Some(s) = raw.surface(step)
    {
        let s = turned(s, cam.turns, cam.facing == Facing::Front);
        shared.lock().map_err(|e| e.to_string())?.seen = Some(s);
    }
    Ok(free)
}

#[derive(Default)]
struct Shared {
    /// The newest picture for the screen, until it is taken.
    seen: Option<Surface>,
    /// Where the next one goes as a photo, and what became of the last.
    shoot: Option<PathBuf>,
    shot: Option<Result<PathBuf, String>>,
    failed: Option<String>,
}

/// A camera that is on. It goes off when this is dropped, or when nobody looked for two seconds.
pub struct Stream {
    shared: Arc<Mutex<Shared>>,
    on: Arc<AtomicBool>,
}

impl Stream {
    /// Pictures come at most `side` pixels wide or high.
    pub fn start(cam: &Camera, side: usize) -> Stream {
        let (shared, on) = (Arc::new(Mutex::default()), Arc::new(AtomicBool::new(true)));
        let s = Stream {
            shared: shared.clone(),
            on: on.clone(),
        };
        let cam = cam.clone();
        let work = move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match &cam.node {
                Some(n) => pipe::run(&cam, n, side, &shared, &on),
                None => device::run(&cam, side, &shared, &on),
            }));
            let r = r.unwrap_or_else(|_| Err("Its pictures can't be read".into()));
            on.store(false, Relaxed);
            if let (Err(e), Ok(mut s)) = (r, shared.lock()) {
                s.failed = Some(e);
            }
        };
        let named = std::thread::Builder::new().name(crate::native::WORK.into());
        if named.spawn(work).is_err() {
            s.on.store(false, Relaxed);
        }
        s
    }
    pub fn on(&self) -> bool {
        self.on.load(Relaxed)
    }
    pub fn take(&self) -> Option<Surface> {
        self.shared.lock().ok()?.seen.take()
    }
    pub fn shoot(&self, to: PathBuf) {
        if let Ok(mut s) = self.shared.lock() {
            s.shoot = Some(to);
        }
    }
    pub fn shot(&self) -> Option<Result<PathBuf, String>> {
        self.shared.lock().ok()?.shot.take()
    }
    pub fn failed(&self) -> Option<String> {
        self.shared.lock().ok()?.failed.clone()
    }
}
impl Drop for Stream {
    fn drop(&mut self) {
        self.on.store(false, Relaxed);
    }
}

/// Every camera there is, the one at the back first.
pub fn all() -> Vec<Camera> {
    let mut all = device::all();
    // libcamera has webcams as well: those are here already.
    let webcams = !all.is_empty();
    let theirs = pipe::all().into_iter();
    all.extend(theirs.filter(|c| !webcams || c.facing != Facing::Unknown));
    all.sort_by_key(|c| (c.facing == Facing::Front, c.path.clone()));
    all
}

#[cfg(not(target_os = "linux"))]
mod device {
    use super::*;
    pub fn all() -> Vec<Camera> {
        vec![]
    }
    pub(super) fn run(
        _: &Camera,
        _: usize,
        _: &Mutex<Shared>,
        _: &AtomicBool,
    ) -> Result<(), String> {
        Err("Cameras only work on Linux".into())
    }
}

#[cfg(target_os = "linux")]
mod device {
    //! The kernel's side, as linux/videodev2.h has it.
    use super::*;
    use std::fs::File;
    use std::io;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::time::Instant;

    const CAPTURE: u32 = 1;
    const MMAP: u32 = 1;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Capability {
        driver: [u8; 16],
        card: [u8; 32],
        bus: [u8; 32],
        version: u32,
        all: u32,
        here: u32,
        reserved: [u32; 3],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Described {
        index: u32,
        kind: u32,
        flags: u32,
        text: [u8; 32],
        code: u32,
        bus: u32,
        reserved: [u32; 3],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Size {
        index: u32,
        code: u32,
        kind: u32,
        /// One size, or the smallest, the largest and the step of each side.
        of: [u32; 6],
        reserved: [u32; 2],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Interval {
        index: u32,
        code: u32,
        w: u32,
        h: u32,
        kind: u32,
        of: [u32; 6],
        reserved: [u32; 2],
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Picture {
        w: u32,
        h: u32,
        code: u32,
        field: u32,
        stride: u32,
        size: u32,
        rest: [u32; 6],
    }
    /// The kernel's union has 200 bytes, and pointers in it that decide where it begins.
    #[repr(C)]
    #[derive(Clone, Copy)]
    union Any {
        pic: Picture,
        raw: [u8; 200],
        pointer: *mut libc::c_void,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Shape {
        kind: u32,
        of: Any,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Request {
        count: u32,
        kind: u32,
        memory: u32,
        can: u32,
        flags: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    union Place {
        offset: u32,
        pointer: usize,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Buffer {
        index: u32,
        kind: u32,
        used: u32,
        flags: u32,
        field: u32,
        at: libc::timeval,
        code: [u32; 4],
        sequence: u32,
        memory: u32,
        place: Place,
        length: u32,
        reserved: u32,
        request: u32,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Control {
        id: u32,
        value: i32,
    }

    /// One call to the driver. `way`: 1 the kernel reads, 2 it writes, 3 both.
    fn ask<T>(f: &File, way: u32, number: u32, with: &mut T) -> io::Result<()> {
        let code = way << 30 | (size_of::<T>() as u32) << 16 | (b'V' as u32) << 8 | number;
        loop {
            // SAFETY: the code says how large `with` is, and the kernel touches no more than that.
            if unsafe { libc::ioctl(f.as_raw_fd(), code as _, with as *mut T) } == 0 {
                return Ok(());
            }
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
    }
    fn zeroed<T: Copy>() -> T {
        // SAFETY: only for the plain structs above, for which zero is a valid value of every field.
        unsafe { std::mem::zeroed() }
    }
    fn open(p: &std::path::Path) -> io::Result<File> {
        File::options()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC)
            .open(p)
    }
    fn words(b: &[u8]) -> String {
        let end = b.iter().position(|c| *c == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..end]).trim().to_owned()
    }

    fn format(code: u32) -> Option<Format> {
        Some(match &code.to_le_bytes() {
            b"MJPG" | b"JPEG" => Format::Jpeg,
            b"YUYV" => Format::Yuyv,
            b"UYVY" => Format::Uyvy,
            b"NV12" => Format::Nv12,
            b"RGB3" => Format::Rgb,
            b"BGR3" => Format::Bgr,
            _ => return None,
        })
    }
    fn formats(f: &File) -> Vec<u32> {
        let one = |index| {
            let mut d: Described = zeroed();
            (d.index, d.kind) = (index, CAPTURE);
            ask(f, 3, 2, &mut d).ok().map(|()| d.code)
        };
        let known = |c: &u32| format(*c).is_some();
        (0..64).map_while(one).filter(known).collect()
    }

    pub fn all() -> Vec<Camera> {
        let mut nodes: Vec<PathBuf> = std::fs::read_dir("/dev")
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.to_string_lossy().starts_with("/dev/video"))
            .collect();
        nodes.sort_by_key(|p| (p.as_os_str().len(), p.clone()));
        nodes.iter().filter_map(|p| look(p)).collect()
    }
    fn look(p: &std::path::Path) -> Option<Camera> {
        let f = open(p).ok()?;
        let mut c: Capability = zeroed();
        ask(&f, 2, 0, &mut c).ok()?;
        // A device has several nodes, and says for each what that one can.
        let can = if c.all >> 31 == 1 { c.here } else { c.all };
        // With 0x2000_0000 the driver only moves what a sensor sends: libcamera knows how to set such a one up.
        let parts = can & 0x2000_0000 != 0;
        if parts || can & 1 == 0 || can & 0x0400_0000 == 0 || formats(&f).is_empty() {
            return None;
        }
        let control = |id| {
            let mut c = Control { id, value: 0 };
            ask(&f, 3, 27, &mut c).ok().map(|()| c.value)
        };
        let facing = match control(0x009a_0922) {
            Some(0) => Facing::Front,
            Some(1) => Facing::Back,
            _ => Facing::Unknown,
        };
        // The kernel counts the other way round.
        let turns = control(0x009a_0923).map_or(0, |d| (4 - (d / 90).rem_euclid(4)) % 4) as u8;
        Some(Camera {
            path: p.into(),
            name: words(&c.card),
            facing,
            turns,
            node: None,
        })
    }

    /// The sizes of a format, no larger than what a phone can still turn into a picture in time.
    fn sizes(f: &File, code: u32) -> Vec<(u32, u32)> {
        let mut out = vec![];
        for index in 0..256 {
            let mut s: Size = zeroed();
            (s.index, s.code) = (index, code);
            if ask(f, 3, 74, &mut s).is_err() {
                break;
            }
            if s.kind == 1 {
                out.push((s.of[0], s.of[1]));
                continue;
            }
            // Any size within limits: a usual one that fits.
            let [w0, w1, dw, h0, h1, dh] = s.of;
            let fits = |v, a, b, d: u32| (a..=b).contains(&v) && (v - a) % d.max(1) == 0;
            out.extend(
                [(1920, 1080), (1280, 720), (640, 480)]
                    .into_iter()
                    .filter(|(w, h)| fits(*w, w0, w1, dw) && fits(*h, h0, h1, dh)),
            );
            break;
        }
        out.retain(|(w, h)| *w <= 1920 && *h <= 1920 && *w >= 160 && *h >= 120);
        out
    }
    /// How often a second at best, where the driver says.
    fn rate(f: &File, code: u32, (w, h): (u32, u32)) -> Option<f32> {
        let mut i: Interval = zeroed();
        (i.code, i.w, i.h) = (code, w, h);
        ask(f, 3, 75, &mut i).ok()?;
        (i.of[0] > 0).then(|| i.of[1] as f32 / i.of[0] as f32)
    }
    /// The largest that moves, and of those the one that takes the least work.
    fn best(f: &File) -> Option<(u32, (u32, u32))> {
        let mut all = vec![];
        for code in formats(f) {
            for size in sizes(f, code) {
                let moves = rate(f, code, size).is_none_or(|r| r >= 14.0);
                let easy = format(code) != Some(Format::Jpeg);
                all.push(((moves, size.0 * size.1, easy), code, size));
            }
        }
        all.into_iter().max_by_key(|a| a.0).map(|a| (a.1, a.2))
    }

    /// The driver's buffers, seen from here.
    struct Maps(Vec<(*mut libc::c_void, usize)>);
    impl Drop for Maps {
        fn drop(&mut self) {
            for (at, len) in &self.0 {
                // SAFETY: exactly what mmap gave, and nothing borrows it any more.
                unsafe { libc::munmap(*at, *len) };
            }
        }
    }

    pub(super) fn run(
        cam: &Camera,
        side: usize,
        shared: &Mutex<Shared>,
        on: &AtomicBool,
    ) -> Result<(), String> {
        let say = |what: &str| {
            let what = what.to_owned();
            move |e: io::Error| match e.raw_os_error() {
                Some(libc::EBUSY) => "Another app uses the camera".to_owned(),
                Some(libc::EACCES) => "Your account isn't in the group video".to_owned(),
                _ => format!("{what} ({})", e.raw_os_error().unwrap_or(0)),
            }
        };
        let f = open(&cam.path).map_err(say("The camera doesn't open"))?;
        let (code, (w, h)) = best(&f).ok_or("Its pictures can't be read")?;
        let mut shape: Shape = zeroed();
        shape.kind = CAPTURE;
        shape.of.pic = Picture {
            w,
            h,
            code,
            field: 1,
            ..zeroed()
        };
        ask(&f, 3, 5, &mut shape).map_err(say("The camera doesn't start"))?;
        // SAFETY: the kernel filled in the member for this kind of device.
        let pic = unsafe { shape.of.pic };
        // It may have chosen something else.
        let format = format(pic.code).ok_or("Its pictures can't be read")?;
        let mut r = Request {
            count: 4,
            kind: CAPTURE,
            memory: MMAP,
            can: 0,
            flags: 0,
        };
        ask(&f, 3, 8, &mut r).map_err(say("No memory for the camera"))?;
        let mut maps = Maps(vec![]);
        let buffer = |index| Buffer {
            index,
            kind: CAPTURE,
            memory: MMAP,
            ..zeroed()
        };
        for i in 0..r.count {
            let mut b = buffer(i);
            ask(&f, 3, 9, &mut b).map_err(say("No memory for the camera"))?;
            // SAFETY: the kernel said where this buffer is and how long.
            let at = unsafe {
                libc::mmap(
                    std::ptr::null_mut(),
                    b.length as usize,
                    libc::PROT_READ,
                    libc::MAP_SHARED,
                    f.as_raw_fd(),
                    b.place.offset as _,
                )
            };
            if at == libc::MAP_FAILED {
                return Err(say("No memory for the camera")(io::Error::last_os_error()));
            }
            maps.0.push((at, b.length as usize));
            ask(&f, 3, 15, &mut b).map_err(say("The camera doesn't start"))?;
        }
        let mut kind = CAPTURE as i32;
        ask(&f, 1, 18, &mut kind).map_err(say("The camera doesn't start"))?;

        let (mut looked, mut came) = (Instant::now(), Instant::now());
        let step = (pic.w.max(pic.h) as usize).div_ceil(side.max(1)).max(1);
        while on.load(Relaxed) && looked.elapsed().as_secs() < 2 {
            let mut p = libc::pollfd {
                fd: f.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one descriptor, which outlives the call.
            unsafe { libc::poll(&mut p, 1, 200) };
            let mut b = buffer(0);
            match ask(&f, 3, 17, &mut b) {
                Ok(()) => came = Instant::now(),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    if came.elapsed().as_secs() >= 5 {
                        return Err("The camera sends no pictures".into());
                    }
                    if p.revents & !libc::POLLIN != 0 {
                        // Poll comes back at once then.
                        std::thread::sleep(std::time::Duration::from_millis(50));
                    }
                    continue;
                }
                Err(e) => return Err(say("The camera stopped")(e)),
            }
            let bad = b.flags & 0x40 != 0;
            let (at, len) = *(maps.0.get(b.index as usize)).ok_or("The camera stopped")?;
            // SAFETY: the kernel doesn't write to this buffer until it is given back below.
            let data = unsafe { std::slice::from_raw_parts(at as *const u8, len) };
            let used = if b.used == 0 {
                len
            } else {
                len.min(b.used as usize)
            };
            let raw = Raw {
                format,
                w: pic.w as usize,
                h: pic.h as usize,
                stride: pic.stride as usize,
                data: &data[..used],
            };
            if hand_on(&raw, bad, cam, step, shared)? {
                looked = Instant::now();
            }
            ask(&f, 3, 15, &mut b).map_err(say("The camera stopped"))?;
        }
        ask(&f, 1, 19, &mut kind).map_err(say("The camera doesn't stop"))
    }

    #[test]
    fn as_large_as_the_kernel_has_them() {
        let wide = size_of::<usize>() == 8;
        assert_eq!(size_of::<Capability>(), 104);
        assert_eq!(size_of::<Described>(), 64);
        assert_eq!((size_of::<Size>(), size_of::<Interval>()), (44, 52));
        assert_eq!(size_of::<Shape>(), if wide { 208 } else { 204 });
        assert_eq!(size_of::<Request>(), 20);
        if wide {
            assert_eq!(size_of::<Buffer>(), 88);
        }
    }

    /// `modprobe vivid`, then `cargo test with_a_camera -- --ignored`. `CAMERA=1` takes the second one.
    #[test]
    #[ignore = "needs a camera"]
    fn with_a_camera_photos_are_taken() {
        let cams = super::all();
        eprintln!("{cams:?}");
        let which = std::env::var("CAMERA").map_or(0, |n| n.parse().unwrap());
        let s = Stream::start(cams.get(which).expect("no camera"), 640);
        let to = std::env::temp_dir().join(format!("pshell-{}.jpg", std::process::id()));
        let (mut frames, mut shot) = (0, None);
        let start = Instant::now();
        while start.elapsed().as_secs_f32() < 4.0 && (shot.is_none() || frames < 10) {
            if let Some(p) = s.take() {
                assert!(p.w.max(p.h) <= 640 && p.px.iter().any(|c| *c != p.px[0]));
                if frames == 0 {
                    eprintln!("the first after {:?}", start.elapsed());
                }
                frames += 1;
                if frames == 3 {
                    s.shoot(to.clone());
                }
            }
            shot = shot.or_else(|| s.shot());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(s.failed(), None);
        assert!(frames >= 10, "{frames}");
        assert_eq!(shot, Some(Ok(to.clone())));
        let photo = Surface::open(&to).unwrap();
        let mean = |at: u32| {
            let all: u64 = photo.px.iter().map(|p| (p >> at & 255) as u64).sum();
            all / photo.px.len() as u64
        };
        eprintln!(
            "{frames} frames until {:?}, a photo of {}x{}, red {} green {} blue {}",
            start.elapsed(),
            photo.w,
            photo.h,
            mean(16),
            mean(8),
            mean(0)
        );
        std::fs::remove_file(to).unwrap();
        // Nobody looks any more: it goes off by itself.
        std::thread::sleep(std::time::Duration::from_millis(2600));
        assert!(!s.on());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(format: Format, w: usize, h: usize, stride: usize, data: &[u8]) -> Raw<'_> {
        Raw {
            format,
            w,
            h,
            stride,
            data,
        }
    }
    #[test]
    fn colours_come_out_right() {
        let near =
            |a: u32, b: u32| (0..3).all(|i| (a >> (i * 8) & 255).abs_diff(b >> (i * 8) & 255) <= 3);
        // Red, in every layout: Y 81, U 90, V 240.
        let red = 0xffff_0000;
        for (f, stride, data) in [
            (
                Format::Yuyv,
                10,
                [[81, 90, 81, 240, 81, 90, 81, 240, 0, 0]; 2].concat(),
            ),
            (
                Format::Uyvy,
                8,
                [[90, 81, 240, 81, 90, 81, 240, 81]; 2].concat(),
            ),
            (
                Format::Nv12,
                4,
                [[81; 4], [81; 4], [90, 240, 90, 240]].concat(),
            ),
            (
                Format::I420,
                4,
                [[81; 4], [81; 4], [90, 90, 240, 240]].concat(),
            ),
            (Format::Rgb, 12, [[255, 0, 0]; 8].concat()),
            (Format::Bgr, 12, [[0, 0, 255]; 8].concat()),
        ] {
            let r = raw(f, 4, 2, stride, &data);
            let s = r.surface(1).unwrap();
            assert_eq!((s.w, s.h), (4, 2));
            assert!(s.px.iter().all(|p| near(*p, red)), "{f:?} {:x}", s.px[0]);
            assert_eq!(r.surface(2).unwrap().px.len(), 2);
            // A camera that stopped in the middle.
            assert!(
                raw(f, 4, 2, stride, &data[..data.len() - 1])
                    .surface(1)
                    .is_none()
            );
        }
        assert!(
            raw(Format::Jpeg, 4, 2, 0, b"no picture")
                .surface(1)
                .is_none()
        );
    }

    #[test]
    fn upright_and_in_the_mirror() {
        let s = Surface {
            w: 3,
            h: 2,
            px: vec![1, 2, 3, 4, 5, 6],
        };
        let t = |n, m| turned(s.clone(), n, m).px;
        assert_eq!(t(0, false), [1, 2, 3, 4, 5, 6]);
        assert_eq!(t(1, false), [4, 1, 5, 2, 6, 3]);
        assert_eq!(t(2, false), [6, 5, 4, 3, 2, 1]);
        assert_eq!(t(3, false), [3, 6, 2, 5, 1, 4]);
        assert_eq!(t(0, true), [3, 2, 1, 6, 5, 4]);
    }
}
