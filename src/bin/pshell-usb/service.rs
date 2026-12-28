// SPDX-License-Identifier: AGPL-3.0-or-later
//! The D-Bus service, and watching over the function while it is there.

use crate::ffs::{self, Answer, Event, Setup};
use crate::gadget::{self, Gadget, Places};
use std::collections::HashMap;
use std::ffi::CString;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd as Std};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::time::{Duration, Instant};
use zbus::fdo::{self, Error};
use zbus::zvariant::{OwnedFd, Value};

const NAME: &str = "io.github.apexsur.pShell.Usb";
const PATH: &str = "/io/github/apexsur/pShell/Usb";
/// What polkit knows it as.
const ACTION: &str = "io.github.apexsur.pshell.usb";

/// How long the computer may take to find the device again.
const FIND: Duration = Duration::from_secs(12);
/// Without a connection for this long, the cable is out. Some controllers only see silence then, as when the computer
/// sleeps, so that gets a bit longer.
const OUT: Duration = Duration::from_secs(10);
const QUIET: Duration = Duration::from_secs(30);

/// Asked to end by a signal.
static END: AtomicBool = AtomicBool::new(false);
/// Somebody uses it, or did.
static USED: AtomicBool = AtomicBool::new(false);

pub fn main() -> Result<(), String> {
    // SAFETY: geteuid only reads, and the handler only stores.
    unsafe {
        if libc::geteuid() != 0 {
            return Err("this is started by the system, as root".into());
        }
        extern "C" fn end(_: libc::c_int) {
            END.store(true, SeqCst);
        }
        for s in [libc::SIGTERM, libc::SIGINT] {
            libc::signal(s, end as *const () as libc::sighandler_t);
        }
    }
    let mut args = std::env::args().skip(1);
    match (args.next().as_deref(), args.next()) {
        (None, _) => {}
        (Some("--restore"), None) => return undo(&Places::real()),
        _ => return Err("usage: pshell-usb [--restore]".into()),
    }
    // One that was killed may have left something.
    undo(&Places::real())?;
    let fail = |e: zbus::Error| e.to_string();
    let _bus = zbus::blocking::connection::Builder::system()
        .and_then(|b| b.serve_at(PATH, Usb))
        .and_then(|b| b.name(NAME))
        .and_then(|b| b.build())
        .map_err(fail)?;
    // Nobody wants anything: it goes, and D-Bus starts it again when it is needed. Once used, it ends with that use.
    let start = Instant::now();
    while USED.load(SeqCst) || start.elapsed() < Duration::from_secs(20) && !END.load(SeqCst) {
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(())
}

struct Usb;

#[zbus::interface(name = "io.github.apexsur.pShell.Usb")]
impl Usb {
    /// A socket that ends it, then the endpoints: to the computer, from it, and news.
    async fn start(
        &self,
        #[zbus(header)] h: zbus::message::Header<'_>,
        #[zbus(connection)] bus: &zbus::Connection,
    ) -> fdo::Result<(OwnedFd, OwnedFd, OwnedFd, OwnedFd)> {
        let who = h
            .sender()
            .ok_or_else(|| Error::AccessDenied("Who asks?".into()))?;
        allowed(bus, who.as_str()).await?;
        if USED.swap(true, SeqCst) {
            return Err(Error::Failed("It is in use already.".into()));
        }
        let at = Places::real();
        match begin(&at) {
            Ok((watch, [to, from, news])) => {
                let (ours, theirs) = UnixStream::pair().map_err(|e| {
                    drop(watch.end(&at));
                    USED.store(false, SeqCst);
                    Error::Failed(e.to_string())
                })?;
                std::thread::spawn(move || {
                    let why = watch.run(&ours);
                    let bad = watch.end(&at);
                    // The last words, then the socket closes.
                    let _ = (&ours).write_all(format!("x{why}").as_bytes());
                    drop(ours);
                    if let Err(e) = bad {
                        eprintln!("pshell-usb: {e}");
                        std::process::exit(1);
                    }
                    std::process::exit(0);
                });
                let fd = |f: File| OwnedFd::from(Std::from(f));
                Ok((Std::from(theirs).into(), fd(to), fd(from), fd(news)))
            }
            Err(e) => {
                if let Err(e) = undo(&at) {
                    eprintln!("pshell-usb: {e}");
                }
                USED.store(false, SeqCst);
                Err(Error::Failed(e))
            }
        }
    }
}

/// Only who sits in front of the device, as polkit sees it. Without polkit, nobody.
async fn allowed(bus: &zbus::Connection, who: &str) -> fdo::Result<()> {
    let subject = (
        "system-bus-name",
        HashMap::from([("name", Value::from(who))]),
    );
    let details: HashMap<&str, &str> = HashMap::new();
    let no = || Error::AccessDenied("This account may not change USB.".into());
    let m = bus
        .call_method(
            Some("org.freedesktop.PolicyKit1"),
            "/org/freedesktop/PolicyKit1/Authority",
            Some("org.freedesktop.PolicyKit1.Authority"),
            "CheckAuthorization",
            &(subject, ACTION, details, 0u32, ""),
        )
        .await
        .map_err(|e| {
            eprintln!("pshell-usb: polkit: {e}");
            Error::AccessDenied("This needs polkit, which didn't answer.".into())
        })?;
    let r: (bool, bool, HashMap<String, String>) = m.body().deserialize().map_err(|_| no())?;
    if r.0 { Ok(()) } else { Err(no()) }
}

fn mount_point(at: &Places) -> PathBuf {
    at.run.join("ffs")
}
fn c(p: &Path) -> io::Result<CString> {
    Ok(CString::new(p.as_os_str().as_bytes())?)
}
fn mount(at: &Path) -> io::Result<()> {
    let to = c(at)?;
    let flags = libc::MS_NOSUID | libc::MS_NODEV | libc::MS_NOEXEC;
    // With no_disconnect the rest of the gadget, such as the network, goes on when everybody has closed the files.
    let with = c"no_disconnect=1,rmode=0700,fmode=0600";
    // SAFETY: all of these are strings that end with a zero.
    let r = unsafe {
        libc::mount(
            c"pshell".as_ptr(),
            to.as_ptr(),
            c"functionfs".as_ptr(),
            flags,
            with.as_ptr().cast(),
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}
fn undo(at: &Places) -> Result<(), String> {
    if let Ok(p) = c(&mount_point(at)) {
        // SAFETY: the string ends with a zero. It fails when nothing is mounted there, which is fine.
        unsafe { libc::umount2(p.as_ptr(), libc::MNT_DETACH) };
    }
    gadget::restore(at)
}

struct Watch {
    ep0: File,
}

/// Adds the function and waits until the computer has it. Whoever calls this undoes everything after an error.
fn begin(at: &Places) -> Result<(Watch, [File; 3]), String> {
    let g = gadget::find(at)?;
    if at.port_state(&g.port) != "configured" {
        return Err("Connect the device to a computer first.".into());
    }
    let (watch, ends) = prepare(at, &g).map_err(|e| {
        eprintln!("pshell-usb: {e}");
        "This system's kernel can't do it (it needs FunctionFS).".to_owned()
    })?;
    g.add().map_err(|e| {
        eprintln!("pshell-usb: {e}");
        "The USB port has no room for a music player.".to_owned()
    })?;
    // Only now the kernel really switches the endpoints on, and it may have too few. Then the computer would have
    // no network either.
    let start = Instant::now();
    while start.elapsed() < FIND && !END.load(SeqCst) {
        for e in watch.events(None, 200) {
            match e {
                Event::Enable => return Ok((watch, ends)),
                Event::Setup(s) => drop(watch.setup(s, false)),
                _ => {}
            }
        }
    }
    Err("The computer didn't accept the music player. USB is back as it was.".into())
}
/// All that can be done before the network has to stop.
fn prepare(at: &Places, g: &Gadget) -> io::Result<(Watch, [File; 3])> {
    g.make(at)?;
    let dir = mount_point(at);
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&dir)?;
    mount(&dir)?;
    let mut ep0 = OpenOptions::new()
        .read(true)
        .write(true)
        .open(dir.join("ep0"))?;
    ep0.write_all(&ffs::descriptors())?;
    ep0.write_all(&ffs::strings())?;
    // They don't wait for a computer that isn't there.
    let open = |n: &str, read: bool| {
        OpenOptions::new()
            .read(read)
            .write(!read)
            .custom_flags(libc::O_NONBLOCK)
            .open(dir.join(n))
    };
    let ends = [open("ep1", false)?, open("ep2", true)?, open("ep3", false)?];
    Ok((Watch { ep0 }, ends))
}

impl Watch {
    /// Waits for events, and for the socket when there is one.
    fn events(&self, line: Option<&UnixStream>, ms: i32) -> Vec<Event> {
        let fd = |fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut p = [
            fd(self.ep0.as_raw_fd()),
            fd(line.map_or(-1, |l| l.as_raw_fd())),
        ];
        // SAFETY: both are ours, or -1, which poll passes over.
        let n = unsafe { libc::poll(p.as_mut_ptr(), 2, ms) };
        if n <= 0 || p[0].revents == 0 {
            return vec![];
        }
        if p[0].revents & libc::POLLIN == 0 {
            // Nothing to read, only trouble: don't spin.
            std::thread::sleep(Duration::from_millis(100));
            return vec![];
        }
        let mut b = [0; 4 * ffs::EVENT];
        let n = (&self.ep0).read(&mut b).unwrap_or(0);
        let all = b[..n].as_chunks::<{ ffs::EVENT }>().0;
        all.iter().map(ffs::event).collect()
    }

    /// Answers a request on endpoint 0. True when the computer wants to cancel.
    fn setup(&self, s: Setup, busy: bool) -> bool {
        let mut b = [0; 64];
        match ffs::answer(s, busy) {
            Answer::Cancel => {
                let _ = (&self.ep0).read(&mut b[..s.len as usize]);
                return true;
            }
            Answer::Status(v) => drop((&self.ep0).write(&v)),
            // FunctionFS refuses when it is used the wrong way round.
            Answer::Refuse if s.kind & 0x80 != 0 => drop((&self.ep0).read(&mut [])),
            Answer::Refuse => drop((&self.ep0).write(&[])),
        }
        false
    }

    /// Until the shell or the cable goes. Says why, if the user doesn't know.
    fn run(&self, line: &UnixStream) -> &'static str {
        let _ = line.set_nonblocking(true);
        let (mut busy, mut out) = (false, None);
        let after = |d| Some(Instant::now() + d);
        loop {
            for e in self.events(Some(line), 500) {
                match e {
                    Event::Enable | Event::Resume => out = None,
                    Event::Disable | Event::Unbind => out = after(OUT),
                    Event::Suspend => out = after(QUIET),
                    Event::Setup(s) => {
                        if self.setup(s, busy) {
                            busy = (&*line).write_all(b"c").is_ok();
                        }
                    }
                    Event::Other => {}
                }
            }
            let mut b = [0; 16];
            match (&*line).read(&mut b) {
                Ok(0) => return "",
                Ok(_) => busy = false,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => return "",
            }
            if END.load(SeqCst) {
                return "The system ended it.";
            }
            if out.is_some_and(|t| Instant::now() > t) {
                return "The computer isn't connected any more.";
            }
        }
    }

    /// USB as it was before. Endpoint 0 stays open until then, or the kernel would stop the whole gadget.
    fn end(&self, at: &Places) -> Result<(), String> {
        undo(at)
    }
}
