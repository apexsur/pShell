// SPDX-License-Identifier: AGPL-3.0-or-later
//! The music folder as a music player (MTP) for a computer at the other end of the USB cable, while Music is open.
//!
//! What needs root is in a program of its own, `pshell-usb`. It adds one function to the USB gadget and hands over
//! that function's endpoints and a socket. When either side closes the socket or ends, the helper takes the function
//! away again.

use super::mtp::{self, Names, Pipe, Responder, Shared, files};
use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::thread::JoinHandleExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// How long Music may be away before this ends: a look at something else doesn't cut the network twice.
const AWAY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Now {
    #[default]
    Off,
    Starting,
    On,
}

/// Whether this can be done here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Able {
    Yes,
    /// The device can't be the one that is plugged in.
    NoPort,
    NoHelper,
}

#[derive(Default)]
struct Inner {
    now: Now,
    /// Counts the starts: what an older one still has to say doesn't matter.
    turn: u64,
    /// Why it ended, or didn't start.
    why: String,
    /// The line to the helper.
    line: Option<UnixStream>,
    away: Option<Instant>,
    /// What was sent, and when that last changed.
    sent: (u64, Option<Instant>),
}

#[derive(Default)]
struct Usb {
    inner: Mutex<Inner>,
    shared: Arc<Shared>,
}

fn usb() -> &'static Arc<Usb> {
    static U: OnceLock<Arc<Usb>> = OnceLock::new();
    U.get_or_init(Default::default)
}

pub fn state() -> (Now, String) {
    let i = usb().lock();
    (i.now, i.why.clone())
}
/// The screen is locked, or open again.
pub fn set_locked(on: bool) {
    usb().shared.locked.store(on, SeqCst);
}
/// Music came to the front, or isn't there any more.
pub fn in_front(on: bool) {
    usb().lock().away = (!on).then(Instant::now);
}
/// A computer copies something: the screen should stay on, because the lock would cut it off.
pub fn copying() -> bool {
    let u = usb();
    let mut i = u.lock();
    let sent = u.shared.sent.load(SeqCst);
    if i.sent.0 != sent {
        i.sent = (sent, Some(Instant::now()));
    }
    i.now == Now::On && i.sent.1.is_some_and(|t| t.elapsed().as_secs() < 10)
}
pub fn stop() {
    usb().stop("");
}
/// Shows this folder. Slow things happen on a thread.
pub fn start(root: PathBuf) {
    let u = usb().clone();
    let Some(turn) = u.starts() else { return };
    std::thread::spawn(move || {
        let home = crate::native::storage::home();
        let got = files::may_show(&root, &home).and_then(|()| bus::ask());
        match got {
            Err(why) => u.over(turn, &why),
            Ok((line, ends)) => {
                let names = names();
                u.run(turn, line, ends, names, root);
            }
        }
    });
}
pub use bus::able;

/// Three endpoints: from the device, to the device, and news.
pub struct Ends<I, O, E> {
    pub to: I,
    pub from: O,
    pub news: E,
}

/// The bulk endpoints as files.
struct Bulk<I, O> {
    to: I,
    from: O,
    size: fn(&I) -> usize,
}
impl<I: Write, O: Read> Pipe for Bulk<I, O> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.from.read(b)
    }
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.to.write(b)
    }
    fn packet(&self) -> usize {
        (self.size)(&self.to)
    }
}

impl Usb {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn starts(&self) -> Option<u64> {
        let mut i = self.lock();
        if i.now != Now::Off {
            return None;
        }
        i.now = Now::Starting;
        i.turn += 1;
        i.why.clear();
        Some(i.turn)
    }
    fn stop(&self, why: &str) {
        let mut i = self.lock();
        if i.now != Now::Off {
            i.now = Now::Off;
            i.why = why.into();
            i.turn += 1;
        }
        if let Some(l) = i.line.take() {
            let _ = l.shutdown(std::net::Shutdown::Both);
        }
    }
    /// The start with this number is over.
    fn over(&self, turn: u64, why: &str) {
        if self.lock().turn == turn {
            self.stop(why);
        }
    }

    /// Answers the computer until the line to the helper ends.
    fn run<I, O, E>(
        &self,
        turn: u64,
        line: UnixStream,
        e: Ends<I, O, E>,
        names: Names,
        root: PathBuf,
    ) where
        I: Write + Size + Send + 'static,
        O: Read + Send + 'static,
        E: Write + Send + 'static,
    {
        let Ok(kept) = line.try_clone() else {
            return self.over(turn, "Couldn't start.");
        };
        {
            let mut i = self.lock();
            if i.turn != turn {
                return; // switched off meanwhile: closing the line is all it takes
            }
            (i.now, i.line) = (Now::On, Some(kept));
        }
        self.shared.cancel.store(false, SeqCst);
        let ended = Arc::new(AtomicBool::new(false));
        let bulk = Bulk {
            to: e.to,
            from: e.from,
            size: I::size,
        };
        let talk = {
            let r = Responder::new(bulk, names, root, self.shared.clone());
            let (shared, ended) = (self.shared.clone(), ended.clone());
            let ready = line.try_clone();
            std::thread::spawn(move || talk(r, &shared, &ended, ready.ok()))
        };
        let news = tell(e.news, ended.clone());
        // With musl this is a pointer, elsewhere already the same number.
        #[allow(clippy::unnecessary_cast)]
        let number = talk.as_pthread_t() as libc::pthread_t;
        let why = self.watch(line, &news, number);
        ended.store(true, SeqCst);
        self.over(turn, &why);
        // The helper takes the endpoints away, which wakes whoever still waits at one.
        while !talk.is_finished() {
            wake(number);
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Listens to the helper, and looks at what else ends it. Says why it ended.
    fn watch(&self, mut line: UnixStream, news: &Sender<Vec<u8>>, talk: libc::pthread_t) -> String {
        let _ = line.set_read_timeout(Some(Duration::from_millis(250)));
        let mut locked = self.shared.locked.load(SeqCst);
        let mut b = [0; 256];
        loop {
            match line.read(&mut b) {
                Ok(0) => {
                    // Not by us: then the helper is gone.
                    if self.lock().line.is_some() {
                        bus::tidy();
                    }
                    return String::new();
                }
                // Its last words.
                Ok(n) if b[0] == b'x' => {
                    return String::from_utf8_lossy(&b[1..n]).into_owned();
                }
                Ok(_) => {
                    self.shared.cancel.store(true, SeqCst);
                    wake(talk);
                }
                Err(e) if would_wait(&e) => {}
                Err(_) => return String::new(),
            }
            if self.shared.cancel.load(SeqCst) {
                wake(talk); // again, in case it wasn't waiting yet
            }
            let now = self.shared.locked.load(SeqCst);
            if now != locked {
                locked = now;
                let code = if now {
                    mtp::STORE_REMOVED
                } else {
                    mtp::STORE_ADDED
                };
                let _ = news.send(mtp::event(code, mtp::STORAGE));
            }
            if self.lock().away.is_some_and(|t| t.elapsed() > AWAY) {
                let _ = line.shutdown(std::net::Shutdown::Both);
                return String::new();
            }
        }
    }
}

fn would_wait(e: &io::Error) -> bool {
    use io::ErrorKind::*;
    matches!(e.kind(), WouldBlock | TimedOut | Interrupted)
}

/// The size of a packet on an endpoint.
trait Size {
    fn size(&self) -> usize;
}
impl Size for std::fs::File {
    #[cfg(target_os = "linux")]
    fn size(&self) -> usize {
        // The kernel's descriptor of an endpoint, as it is at the speed in use.
        let mut d = [0u8; 9];
        const ENDPOINT_DESC: u32 = 0x8009_6782;
        // SAFETY: the kernel writes 9 bytes, which is how much there is.
        let r = unsafe {
            libc::ioctl(
                std::os::fd::AsRawFd::as_raw_fd(self),
                ENDPOINT_DESC as _,
                d.as_mut_ptr(),
            )
        };
        let n = u16::from_le_bytes([d[4], d[5]]) as usize;
        if r < 0 || n == 0 { 512 } else { n }
    }
    #[cfg(not(target_os = "linux"))]
    fn size(&self) -> usize {
        512
    }
}

fn talk<P: Pipe>(
    mut r: Responder<P>,
    shared: &Shared,
    ended: &AtomicBool,
    ready: Option<UnixStream>,
) {
    while !ended.load(SeqCst) {
        let done = r.turn();
        if shared.cancel.swap(false, SeqCst) {
            // Whatever went wrong, it was because of that, and the connection is still there. The helper tells the
            // computer that there is room for the next request.
            if let Some(mut l) = ready.as_ref() {
                let _ = l.write_all(b"r");
            }
        } else if done.is_err_and(|e| e.kind() != io::ErrorKind::Interrupted) {
            // Not connected at the moment, or not any more. The next one starts anew.
            r.reset();
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
/// The computer may not listen for news, so they have a thread of their own.
fn tell(mut to: impl Write + Send + 'static, ended: Arc<AtomicBool>) -> Sender<Vec<u8>> {
    let (send, get) = channel::<Vec<u8>>();
    std::thread::spawn(move || {
        for v in get {
            if ended.load(SeqCst) {
                break;
            }
            let _ = to.write(&v);
        }
    });
    send
}

/// Gets a thread out of waiting for the computer: a signal that does nothing else.
fn wake(t: libc::pthread_t) {
    extern "C" fn nothing(_: libc::c_int) {}
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: the handler does nothing. The thread was not joined yet, so its number is still its own.
    unsafe {
        ONCE.call_once(|| {
            let mut a: libc::sigaction = std::mem::zeroed();
            a.sa_sigaction = nothing as *const () as usize;
            // Without SA_RESTART, or the waiting would go on.
            libc::sigaction(libc::SIGUSR2, &a, std::ptr::null_mut());
        });
        libc::pthread_kill(t, libc::SIGUSR2);
    }
}

/// "iPhone 5 (pShell)", and a number that is always the same but says nothing else about the device.
fn names() -> Names {
    let id = std::fs::read("/etc/machine-id").unwrap_or_default();
    let mut out = [0; 16];
    let hashed = scrypt::Params::new(4, 8, 1, 16)
        .is_ok_and(|p| scrypt::scrypt(&id, b"pshell music over usb", &p, &mut out).is_ok());
    if !hashed {
        out = [0; 16];
    }
    Names {
        model: named(&super::about::model()),
        serial: out.iter().map(|b| format!("{b:02X}")).collect(),
    }
}
fn named(model: &str) -> String {
    let m = files::clean(Path::new(model.trim_start_matches("Apple ")).as_os_str());
    format!("{} (pShell)", m.chars().take(60).collect::<String>())
}

#[cfg(target_os = "linux")]
mod bus {
    use super::*;
    use std::fs::File;
    use std::os::fd::OwnedFd as Std;
    use zbus::blocking::{Connection, Proxy, fdo::DBusProxy};
    use zbus::zvariant::OwnedFd;

    const NAME: &str = "io.github.apexsur.pShell.Usb";
    const PATH: &str = "/io/github/apexsur/pShell/Usb";

    pub fn able() -> Able {
        let port = std::fs::read_dir("/sys/class/udc").is_ok_and(|mut d| d.next().is_some());
        if !port {
            return Able::NoPort;
        }
        let there = || -> zbus::Result<bool> {
            let b = Connection::system()?;
            let all = DBusProxy::new(&b)?.list_activatable_names()?;
            Ok(all.iter().any(|n| n.as_str() == NAME))
        };
        if there().unwrap_or(false) {
            Able::Yes
        } else {
            Able::NoHelper
        }
    }

    pub fn ask() -> Result<(UnixStream, Ends<File, File, File>), String> {
        let go = || -> zbus::Result<_> {
            let b = Connection::system()?;
            let m = Proxy::new(&b, NAME, PATH, NAME)?.call_method("Start", &())?;
            let (line, to, from, news): (OwnedFd, OwnedFd, OwnedFd, OwnedFd) =
                m.body().deserialize()?;
            let file = |f: OwnedFd| File::from(Std::from(f));
            let ends = Ends {
                to: file(to),
                from: file(from),
                news: file(news),
            };
            Ok((UnixStream::from(Std::from(line)), ends))
        };
        go().map_err(|e| match e {
            zbus::Error::MethodError(n, _, _) if n.ends_with("ServiceUnknown") => {
                "The helper pshell-usb isn't installed.".into()
            }
            zbus::Error::MethodError(_, Some(text), _) => text,
            e => format!("The helper pshell-usb didn't answer: {e}"),
        })
    }

    /// The helper ended without a word. Should it have been killed, starting it again puts USB in order.
    pub fn tidy() {
        std::thread::spawn(|| {
            let b = Connection::system()?;
            let p = Proxy::new(&b, NAME, PATH, "org.freedesktop.DBus.Peer")?;
            p.call_method("Ping", &()).map(drop)
        });
    }
}
#[cfg(not(target_os = "linux"))]
mod bus {
    use super::*;
    use std::fs::File;

    pub fn able() -> Able {
        Able::NoPort
    }
    pub fn ask() -> Result<(UnixStream, Ends<File, File, File>), String> {
        Err("Only on Linux.".into())
    }
    pub fn tidy() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Size for UnixStream {
        fn size(&self) -> usize {
            512
        }
    }

    struct Computer {
        usb: Arc<Usb>,
        helper: UnixStream,
        to: UnixStream,
        from: UnixStream,
        news: UnixStream,
        run: std::thread::JoinHandle<()>,
        dir: PathBuf,
    }
    /// As if the helper had said yes, with sockets for endpoints.
    fn computer(name: &str) -> Computer {
        let dir = std::env::temp_dir().join(format!("pshell-usb-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mp3"), vec![7; 3_000_000]).unwrap();
        let usb = Arc::new(Usb::default());
        let turn = usb.starts().unwrap();
        let pair = || UnixStream::pair().unwrap();
        let ((helper, line), (from, i), (to, o), (news, e)) = (pair(), pair(), pair(), pair());
        for s in [&from, &news, &helper] {
            s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        }
        let (u, d) = (usb.clone(), dir.clone());
        let run = std::thread::spawn(move || {
            let names = Names {
                model: "Test".into(),
                serial: "0".into(),
            };
            let ends = Ends {
                to: i,
                from: o,
                news: e,
            };
            u.run(turn, line, ends, names, d);
        });
        while usb.lock().now != Now::On {
            std::thread::sleep(Duration::from_millis(5));
        }
        Computer {
            usb,
            helper,
            to,
            from,
            news,
            run,
            dir,
        }
    }
    impl Computer {
        fn ask(&mut self, code: u16, p: &[u32]) {
            let mut b = (12 + 4 * p.len() as u32).to_le_bytes().to_vec();
            b.extend(1u16.to_le_bytes());
            b.extend(code.to_le_bytes());
            b.extend(9u32.to_le_bytes());
            p.iter().for_each(|v| b.extend(v.to_le_bytes()));
            self.to.write_all(&b).unwrap();
        }
        /// The next header: kind and code.
        fn head(&mut self) -> (u32, u16, u16) {
            let mut b = [0; 12];
            self.from.read_exact(&mut b).unwrap();
            let two = |i| u16::from_le_bytes([b[i], b[i + 1]]);
            (u32::from_le_bytes([b[0], b[1], b[2], b[3]]), two(4), two(6))
        }
        fn over(self) {
            self.run.join().unwrap();
            assert_eq!(self.usb.lock().now, Now::Off);
            assert!(self.usb.lock().line.is_none());
            std::fs::remove_dir_all(&self.dir).unwrap();
        }
    }

    #[test]
    fn it_ends_when_it_is_switched_off() {
        let mut c = computer("off");
        c.ask(0x1002, &[1]);
        assert_eq!(c.head(), (12, 3, 0x2001));
        assert!(c.usb.starts().is_none(), "only one at a time");
        c.usb.stop("");
        // The helper hears of it.
        assert_eq!(c.helper.read(&mut [0; 9]).unwrap(), 0);
        c.over();
    }

    #[test]
    fn it_ends_with_the_helper_and_says_why() {
        let mut c = computer("cable");
        c.helper.write_all(b"xThe cable is out.").unwrap();
        c.helper.shutdown(std::net::Shutdown::Both).unwrap();
        while c.usb.lock().now != Now::Off {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(c.usb.lock().why, "The cable is out.");
        c.over();
    }

    #[test]
    fn it_ends_when_music_stays_away() {
        let mut c = computer("away");
        c.usb.lock().away = Some(Instant::now());
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(c.usb.lock().now, Now::On, "a short look elsewhere");
        c.usb.lock().away = Instant::now().checked_sub(AWAY * 2);
        assert_eq!(c.helper.read(&mut [0; 9]).unwrap(), 0);
        c.over();
    }

    #[test]
    fn switched_off_before_it_began() {
        let u = Usb::default();
        let turn = u.starts().unwrap();
        u.stop("");
        let (mut helper, line) = UnixStream::pair().unwrap();
        let (i, _a) = UnixStream::pair().unwrap();
        let (o, _b) = UnixStream::pair().unwrap();
        let (e, _c) = UnixStream::pair().unwrap();
        let ends = Ends {
            to: i,
            from: o,
            news: e,
        };
        let names = Names {
            model: String::new(),
            serial: String::new(),
        };
        u.run(turn, line, ends, names, "/nowhere".into());
        assert_eq!(helper.read(&mut [0; 9]).unwrap(), 0);
        // What the old one says doesn't end a new one.
        let new = u.starts().unwrap();
        u.over(turn, "old");
        assert_eq!(u.lock().now, Now::Starting);
        u.over(new, "new");
        let i = u.lock();
        assert_eq!((i.now, i.why.as_str()), (Now::Off, "new"));
    }

    #[test]
    fn the_lock_is_news_and_cancelling_stops_a_file() {
        let mut c = computer("lock");
        c.ask(0x1002, &[1]);
        c.head();
        let mut b = [0; 16];
        for (on, code) in [(true, mtp::STORE_REMOVED), (false, mtp::STORE_ADDED)] {
            c.usb.shared.locked.store(on, SeqCst);
            c.news.read_exact(&mut b).unwrap();
            assert_eq!(b[..], mtp::event(code, mtp::STORAGE));
        }
        c.ask(0x1006, &[mtp::STORAGE, 0, 0]);
        assert_eq!(c.head(), (16, 3, 0x2001));
        c.from.read_exact(&mut [0; 4]).unwrap();
        // The computer asks for the file, doesn't read it, and gives up.
        c.ask(0x1009, &[1]);
        assert_eq!(c.head(), (3_000_012, 2, 0x1009));
        std::thread::sleep(Duration::from_millis(100));
        c.helper.write_all(b"c").unwrap();
        c.helper.read_exact(&mut b[..1]).unwrap();
        assert_eq!(b[0], b'r');
        // What was on its way is thrown away, as a real endpoint does. Then it answers again.
        c.from.set_nonblocking(true).unwrap();
        while c.from.read(&mut [0; 4096]).is_ok() {}
        c.from.set_nonblocking(false).unwrap();
        c.ask(0x1003, &[]);
        assert_eq!(c.head(), (12, 3, 0x2001));
        c.usb.stop("");
        c.over();
    }

    /// A write that a cancel broke off half-way is no lost connection: the session goes on.
    #[test]
    fn half_a_write_when_cancelling() {
        struct Half(
            Vec<Vec<u8>>,
            Arc<Shared>,
            Arc<AtomicBool>,
            Arc<Mutex<Vec<u16>>>,
        );
        impl Pipe for Half {
            fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
                let Some(t) = self.0.pop() else {
                    self.2.store(true, SeqCst);
                    return Ok(0);
                };
                b[..t.len()].copy_from_slice(&t);
                Ok(t.len())
            }
            fn write(&mut self, b: &[u8]) -> io::Result<usize> {
                if b.len() > 1000 {
                    self.1.cancel.store(true, SeqCst);
                    return Ok(b.len() / 2);
                }
                let code = u16::from_le_bytes([b[6], b[7]]);
                self.3.lock().unwrap().push(code);
                Ok(b.len())
            }
            fn packet(&self) -> usize {
                512
            }
        }
        let dir = std::env::temp_dir().join(format!("pshell-usb-half-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.mp3"), vec![7; 9000]).unwrap();
        let ask = |code: u16, p: &[u32]| {
            let head = [12 + 4 * p.len() as u32, 1 | (code as u32) << 16, 9];
            let all = head.iter().chain(p);
            all.flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>()
        };
        // From the last to the first: connect, count, copy, and disconnect.
        let asks = vec![
            ask(0x1003, &[]),
            ask(0x1009, &[1]),
            ask(0x1006, &[mtp::STORAGE, 0, 0]),
            ask(0x1002, &[1]),
        ];
        let (shared, ended) = (
            Arc::new(Shared::default()),
            Arc::new(AtomicBool::new(false)),
        );
        let said = Arc::new(Mutex::new(vec![]));
        let names = Names {
            model: String::new(),
            serial: String::new(),
        };
        let pipe = Half(asks, shared.clone(), ended.clone(), said.clone());
        let r = Responder::new(pipe, names, dir.clone(), shared.clone());
        let (mut helper, line) = UnixStream::pair().unwrap();
        talk(r, &shared, &ended, Some(line));
        assert_eq!(*said.lock().unwrap(), [0x2001; 3]);
        let mut b = [0; 9];
        assert_eq!((helper.read(&mut b).unwrap(), b[0]), (1, b'r'));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_name_for_the_device() {
        assert_eq!(named("Apple iPhone 5"), "iPhone 5 (pShell)");
        assert_eq!(named("A/B\u{7}"), "A_B_ (pShell)");
        assert_eq!(names().serial.len(), 32);
    }
}
