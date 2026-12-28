// SPDX-License-Identifier: AGPL-3.0-or-later
use super::files::{clean, may_show};
use super::*;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::os::unix::fs::symlink;
use std::path::Path;

#[derive(Default)]
struct Wire {
    /// Transfers from the computer, and to it.
    to: VecDeque<Vec<u8>>,
    from: Vec<Vec<u8>>,
    /// Locks the screen after this many writes.
    lock: Option<(usize, Arc<Shared>)>,
}
impl Pipe for Wire {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        let mut t = self.to.pop_front().ok_or(io::ErrorKind::WouldBlock)?;
        let n = t.len().min(b.len());
        b[..n].copy_from_slice(&t[..n]);
        if n < t.len() {
            self.to.push_front(t.split_off(n));
        }
        Ok(n)
    }
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.from.push(b.to_vec());
        if let Some((n, s)) = &self.lock
            && self.from.len() >= *n
        {
            s.locked.store(true, SeqCst);
        }
        Ok(b.len())
    }
    fn packet(&self) -> usize {
        512
    }
}

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
/// A home folder with music, and things beside it that are nobody's business.
fn home(name: &str) -> Dir {
    let d = std::env::temp_dir().join(format!("pshell-mtp-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let m = d.join("Music");
    std::fs::create_dir_all(m.join("Band/Album")).unwrap();
    std::fs::create_dir_all(m.join(".hidden")).unwrap();
    std::fs::write(d.join("secret.mp3"), b"secret").unwrap();
    std::fs::write(m.join("One.mp3"), b"0123456789").unwrap();
    std::fs::write(m.join("Band/Album/Two.flac"), vec![2; 100_000]).unwrap();
    std::fs::write(m.join(".hidden/x.mp3"), b"x").unwrap();
    std::fs::write(m.join(".x.mp3"), b"x").unwrap();
    symlink(d.join("secret.mp3"), m.join("link.mp3")).unwrap();
    symlink(&d, m.join("up")).unwrap();
    symlink("One.mp3", m.join("inside.mp3")).unwrap();
    Dir(d)
}

struct Host {
    r: Responder<Wire>,
    shared: Arc<Shared>,
    dir: Dir,
}
fn command(code: u16, p: &[u32]) -> Vec<u8> {
    let mut s = header(12 + 4 * p.len() as u32, COMMAND, code, 77);
    for v in p {
        s.u32(*v);
    }
    s.0
}
fn host(name: &str) -> Host {
    let dir = home(name);
    let shared = Arc::new(Shared::default());
    let names = Names {
        model: "Phone (pShell)".into(),
        serial: "00".into(),
    };
    let root = dir.0.join("Music");
    let r = Responder::new(Wire::default(), names, root, shared.clone());
    Host { r, shared, dir }
}
fn opened(name: &str) -> Host {
    let mut h = host(name);
    assert_eq!(h.ask(0x1002, &[1]).1, say::OK);
    h
}
impl Host {
    /// One transfer in, everything that comes out.
    fn raw(&mut self, t: Vec<u8>) -> Vec<Vec<u8>> {
        self.r.pipe.to.push_back(t);
        while !self.r.pipe.to.is_empty() {
            self.r.turn().unwrap();
        }
        std::mem::take(&mut self.r.pipe.from)
    }
    /// The data without its header, the answer, and the number with it.
    fn ask(&mut self, code: u16, p: &[u32]) -> (Vec<u8>, u16, Option<u32>) {
        let mut out = self.raw(command(code, p));
        let a = out.pop().unwrap();
        assert_eq!(a[..4], (a.len() as u32).to_le_bytes());
        assert_eq!((a[4], a[8]), (RESPONSE as u8, 77));
        // Each but the last piece is made of full packets, and the last packet isn't full.
        if let Some((last, others)) = out.split_last() {
            assert!(others.iter().all(|t| t.len() % 512 == 0));
            assert!(last.is_empty() || last.len() % 512 != 0);
        }
        let mut data = out.concat();
        if !data.is_empty() {
            assert_eq!(data[4..8], [2, 0, code as u8, (code >> 8) as u8]);
            if u16::from_le_bytes([a[6], a[7]]) == say::OK {
                assert_eq!(data[..4], (data.len() as u32).to_le_bytes());
            }
            data.drain(..12);
        }
        let v = a.get(12..16).map(|b| n32(b, 0));
        (data, u16::from_le_bytes([a[6], a[7]]), v)
    }
    fn handles(&mut self, parent: u32) -> Vec<u32> {
        let (d, code, _) = self.ask(0x1007, &[STORAGE, 0, parent]);
        assert_eq!(code, say::OK);
        assert_eq!(d.len(), 4 + 4 * n32(&d, 0) as usize);
        (1..d.len() / 4).map(|i| n32(&d, i * 4)).collect()
    }
    fn name(&mut self, h: u32) -> String {
        let (d, code, _) = self.ask(0x9803, &[h, 0xDC07]);
        assert_eq!(code, say::OK);
        text(&d)
    }
    fn find(&mut self, name: &str) -> u32 {
        let all = self.handles(0);
        all.into_iter().find(|h| self.name(*h) == name).unwrap()
    }
}
fn n32(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}
fn text(b: &[u8]) -> String {
    let n = b[0] as usize;
    assert!(b.len() >= 1 + 2 * n);
    let u: Vec<u16> = (0..n)
        .map(|i| u16::from_le_bytes([b[1 + 2 * i], b[2 + 2 * i]]))
        .collect();
    assert!(n == 0 || u[n - 1] == 0);
    String::from_utf16(&u[..n.saturating_sub(1)]).unwrap()
}

#[test]
fn a_computer_looks_around_and_copies() {
    let mut h = host("copy");
    let (d, code, _) = h.ask(0x1001, &[]);
    assert_eq!(code, say::OK);
    assert_eq!(d[..2], [100, 0]);
    // Nothing that writes is on offer.
    for op in SENDS
        .iter()
        .chain(&[0x100B, 0x100F, 0x1010, 0x1019, 0x101A])
    {
        assert!(!OPERATIONS.contains(op), "{op:x}");
    }
    assert_eq!(h.ask(0x1004, &[]).1, say::NO_SESSION);
    assert_eq!(h.ask(0x1002, &[0]).1, say::BAD_NUMBER);
    assert_eq!(h.ask(0x1002, &[1]).1, say::OK);
    assert_eq!(h.ask(0x1002, &[1]).1, say::OPEN);
    let (d, ..) = h.ask(0x1004, &[]);
    assert_eq!((n32(&d, 0), n32(&d, 4)), (1, STORAGE));
    let (d, ..) = h.ask(0x1005, &[STORAGE]);
    assert_eq!(d[..6], [3, 0, 2, 0, 1, 0], "read-only");
    assert_eq!(h.ask(0x1005, &[5]).1, say::BAD_STORAGE);

    let top = h.handles(ALL);
    let names: Vec<_> = top.iter().map(|t| h.name(*t)).collect();
    assert_eq!(names, ["Band", "One.mp3"]);
    assert_eq!(h.handles(0).len(), 4);
    assert_eq!(h.ask(0x1006, &[STORAGE, 0, 0]).2, Some(4));
    assert_eq!(h.ask(0x1006, &[STORAGE, 0xB906, 0]).2, Some(1));
    assert_eq!(h.handles(ALL), top, "numbers stay");

    let one = h.find("One.mp3");
    assert_eq!(h.ask(0x1009, &[one]).0, b"0123456789");
    let (d, code, n) = h.ask(0x101B, &[one, 3, 4]);
    assert_eq!((&d[..], code, n), (&b"3456"[..], say::OK, Some(4)));
    assert_eq!(h.ask(0x101B, &[one, 8, ALL]).0, b"89");
    assert_eq!(h.ask(0x101B, &[one, 99, 4]).2, Some(0));
    let two = h.find("Two.flac");
    assert_eq!(h.ask(0x1009, &[two]).0, vec![2; 100_000]);

    let (d, ..) = h.ask(0x1008, &[two]);
    assert_eq!((n32(&d, 0), n32(&d, 8)), (STORAGE, 100_000));
    assert_eq!(d[4..8], [0x06, 0xB9, 1, 0]);
    assert_eq!(n32(&d, 38), h.find("Album"));
    assert_eq!(text(&d[52..]), "Two.flac");
    assert_eq!(h.ask(0x1003, &[]).1, say::OK);
    assert_eq!(h.ask(0x1003, &[]).1, say::NO_SESSION);
}

#[test]
fn facts_about_many_files_at_once() {
    let mut h = opened("props");
    let (d, code, _) = h.ask(0x9805, &[ALL, 0, ALL, 0, 0]);
    assert_eq!(code, say::OK);
    assert_eq!(n32(&d, 0) as usize, 4 * PROPS.len());
    let one = h.find("One.mp3");
    let (d, ..) = h.ask(0x9805, &[one, 0, 0xDC04, 0, 0]);
    assert_eq!((n32(&d, 0), n32(&d, 4), n32(&d, 12)), (1, one, 10));
    assert_eq!(n32(&h.ask(0x9805, &[0, 0, 0xDC07, 0, 1]).0, 0), 2);
    assert_eq!(h.ask(0x9805, &[one, 0, 0, 1, 0]).1, say::NO_GROUPS);
    assert_eq!(h.ask(0x9805, &[one, 0, ALL, 0, 5]).1, say::NO_DEPTH);
    assert_eq!(h.ask(0x9805, &[999, 0, ALL, 0, 0]).1, say::BAD_HANDLE);
    for (p, _) in PROPS {
        assert_eq!(h.ask(0x9802, &[p as u32]).1, say::OK);
        assert_eq!(h.ask(0x9803, &[one, p as u32]).1, say::OK);
    }
    assert_eq!(h.ask(0x9803, &[one, 0xDC01 + 0x10000]).1, 0xA801);
    let (d, ..) = h.ask(0x1015, &[0xD402]);
    assert_eq!(text(&d), "Phone (pShell)");
    assert_eq!(h.ask(0x1014, &[0x5001]).1, say::BAD_PROP);
}

#[test]
fn nothing_leads_out_of_the_folder() {
    let mut h = opened("out");
    let all = h.handles(0);
    let names: Vec<_> = all.iter().map(|t| h.name(*t)).collect();
    assert_eq!(names, ["Band", "One.mp3", "Album", "Two.flac"]);
    for bad in [0, 5, 99, 0x7FFF_FFFF, ALL] {
        assert_eq!(h.ask(0x1009, &[bad]).1, say::BAD_HANDLE, "{bad}");
        assert_eq!(h.ask(0x1008, &[bad]).1, say::BAD_HANDLE, "{bad}");
    }
    assert_eq!(h.ask(0x1009, &[all[0]]).1, say::BAD_HANDLE, "a folder");
    assert_eq!(h.ask(0x1007, &[STORAGE, 0, all[1]]).1, say::BAD_PARENT);

    // What was a file or folder becomes a link after the computer saw it.
    let m = h.dir.0.join("Music");
    std::fs::remove_file(m.join("One.mp3")).unwrap();
    symlink(h.dir.0.join("secret.mp3"), m.join("One.mp3")).unwrap();
    std::fs::rename(m.join("Band"), h.dir.0.join("Band")).unwrap();
    symlink(h.dir.0.join("Band"), m.join("Band")).unwrap();
    for x in all {
        let (d, code, _) = h.ask(0x1009, &[x]);
        assert_eq!((d.len(), code), (0, say::BAD_HANDLE));
        assert_eq!(h.ask(0x1007, &[STORAGE, 0, x]).1, say::BAD_PARENT);
    }
    assert!(h.handles(0).is_empty());
    // A pipe would make it wait for ever.
    let c = std::ffi::CString::new(m.join("pipe.mp3").to_str().unwrap()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
    assert!(h.handles(0).is_empty());
}

#[test]
fn never_the_home_folder() {
    let d = home("home");
    let ok = |p: &Path| may_show(p, &d.0).is_ok();
    assert!(ok(&d.0.join("Music")));
    assert!(ok(&d.0.join("Music/Band")));
    assert!(!ok(&d.0));
    assert!(!ok(&d.0.join("Music/..")));
    assert!(!ok(&d.0.join("Music/up")), "a link to it");
    assert!(!ok(d.0.parent().unwrap()));
    assert!(!ok(Path::new("/")));
    assert!(!ok(&d.0.join("Music/.hidden")));
    assert!(!ok(&d.0.join("nowhere")));
    assert!(!ok(&d.0.join("secret.mp3")));
}

#[test]
fn large_and_odd_names() {
    let c = |s: &str| clean(OsStr::new(s));
    assert_eq!(c("a/b\\c:d*?\"<>|\n.mp3"), "a_b_c_d_______.mp3");
    assert_eq!(c("song\u{202e}3pm.exe"), "song_3pm.exe");
    assert_eq!(c("Ä 音楽 🎵.mp3"), "Ä 音楽 🎵.mp3");
    let long = c(&("🎵".repeat(300) + ".flac"));
    assert!(long.ends_with("🎵.flac") && long.encode_utf16().count() <= 254);
    let bad = <OsStr as std::os::unix::ffi::OsStrExt>::from_bytes(b"\xff\xfe.mp3");
    assert_eq!(clean(bad), "\u{fffd}\u{fffd}.mp3");
    // Half a sign never goes out, and neither does more than a length can say.
    let mut s = Set::default();
    s.text(&("a".to_owned() + &"🎵".repeat(300)));
    assert_eq!(s.0[0], 254);
    assert_eq!(text(&s.0).chars().count(), 127);

    let mut h = opened("names");
    let name = "x".repeat(251) + ".mp3";
    let odd = " -rf $(x) ü%n.mp3";
    for n in [&name[..], odd] {
        std::fs::write(h.dir.0.join("Music").join(n), n).unwrap();
    }
    let x = h.find(&name[1..]);
    assert_eq!(h.ask(0x1009, &[x]).0, name.as_bytes());
    let x = h.find(odd);
    assert_eq!(h.ask(0x1009, &[x]).0, odd.as_bytes());
}

#[test]
fn sizes_around_a_packet() {
    let mut h = opened("sizes");
    // The header takes 12 bytes, and a piece is 32 KiB.
    for n in [
        0,
        1,
        499,
        500,
        501,
        PIECE - 13,
        PIECE - 12,
        PIECE - 11,
        2 * PIECE - 12,
    ] {
        let data: Vec<u8> = (0..n).map(|i| i as u8).collect();
        std::fs::write(h.dir.0.join("Music/One.mp3"), &data).unwrap();
        let one = h.find("One.mp3");
        let out = h.raw(command(0x1009, &[one]));
        assert_eq!(out[out.len() - 2].is_empty(), (n + 12) % 512 == 0, "{n}");
        assert_eq!(h.ask(0x1009, &[one]).0, data);
    }
    // Larger than a length can say. The file has no content, only a size.
    let f = std::fs::File::create(h.dir.0.join("Music/One.mp3")).unwrap();
    f.set_len(5 << 30).unwrap();
    let one = h.find("One.mp3");
    assert_eq!(n32(&h.ask(0x1008, &[one]).0, 8), ALL);
    let (d, ..) = h.ask(0x9803, &[one, 0xDC04]);
    assert_eq!(d, (5u64 << 30).to_le_bytes());
    // Its first piece says so, and then the screen locks.
    h.r.pipe.lock = Some((1, h.shared.clone()));
    let out = h.raw(command(0x1009, &[one]));
    assert_eq!(n32(&out[0], 0), ALL);
}

#[test]
fn broken_requests() {
    let mut h = opened("broken");
    let whole = command(0x1007, &[STORAGE, 0, 0]);
    for n in 0..whole.len() {
        let out = h.raw(whole[..n].to_vec());
        // Too short for a header: nothing to answer to. Otherwise an error, and no data.
        assert_eq!(out.len(), (n >= 12) as usize, "{n}");
        assert!(out.iter().all(|a| a[6..8] == say::ERROR.to_le_bytes()));
    }
    let mut long = whole.clone();
    long[0] = 255;
    assert_eq!(h.raw(long).len(), 1);
    let mut six = command(0x1007, &[STORAGE, 0, 0, 0, 0, 0]);
    assert_eq!(h.raw(six.clone())[0][6..8], say::ERROR.to_le_bytes());
    six[4] = 9; // no such kind
    assert!(h.raw(six).is_empty());
    // Without its numbers.
    assert_eq!(h.ask(0x1009, &[]).1, say::BAD_HANDLE);
    assert_eq!(h.ask(0xFFFF, &[]).1, say::UNKNOWN);
    // Noise of every length: it goes on.
    let mut x = 1u32;
    for n in 0..1500 {
        let noise: Vec<u8> = (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        h.raw(noise);
    }
    assert_eq!(h.handles(0).len(), 4);
}

#[test]
fn writing_is_refused_and_what_comes_is_thrown_away() {
    let mut h = opened("write");
    let m = h.dir.0.join("Music");
    for op in SENDS {
        for n in [0, 100, 500, 1012, 5000, 70_000] {
            let mut data = header(12 + n, DATA, op, 77);
            data.0.resize(12 + n as usize, 1);
            h.r.pipe.to.push_back(command(op, &[1, 1]));
            let out = h.raw(data.0);
            assert_eq!(out.len(), 1, "{op:x} {n}");
            assert_eq!(out[0][6..8], say::UNKNOWN.to_le_bytes());
        }
    }
    for op in [0x100B, 0x100F, 0x1010, 0x1019, 0x101A] {
        assert_eq!(h.ask(op, &[ALL, 0, 0]).1, say::UNKNOWN);
    }
    assert_eq!(std::fs::read(m.join("One.mp3")).unwrap(), b"0123456789");
    assert_eq!(std::fs::read_dir(&m).unwrap().count(), 7);
}

#[test]
fn nothing_while_the_screen_is_locked() {
    let mut h = opened("lock");
    let (one, two) = (h.find("One.mp3"), h.find("Two.flac"));
    h.shared.locked.store(true, SeqCst);
    let (d, code, _) = h.ask(0x1004, &[]);
    assert_eq!((n32(&d, 0), code), (0, say::OK), "no storage");
    let asks: [(u16, &[u32]); 9] = [
        (0x1005, &[STORAGE]),
        (0x1006, &[STORAGE, 0, 0]),
        (0x1007, &[STORAGE, 0, 0]),
        (0x1008, &[one]),
        (0x1009, &[one]),
        (0x101B, &[one, 0, 5]),
        (0x9803, &[one, 0xDC07]),
        (0x9805, &[ALL, 0, ALL, 0, 0]),
        (0x9810, &[one]),
    ];
    for (op, p) in asks {
        assert_eq!(h.ask(op, p), (vec![], say::NO_STORAGE, None), "{op:x}");
    }
    // Also with a connection made while it is locked.
    assert_eq!(h.ask(0x1003, &[]).1, say::OK);
    assert_eq!(h.ask(0x1002, &[1]).1, say::OK);
    assert_eq!(h.ask(0x1007, &[STORAGE, 0, 0]).1, say::NO_STORAGE);
    h.shared.locked.store(false, SeqCst);
    assert_eq!(h.handles(0).len(), 4);

    // Locked in the middle of a file: not another byte of it.
    h.r.pipe.lock = Some((1, h.shared.clone()));
    let out = h.raw(command(0x1009, &[two]));
    assert_eq!(
        out.iter().map(|t| t.len()).collect::<Vec<_>>(),
        [PIECE, 0, 12]
    );
    assert_eq!(out[2][6..8], say::NO_STORAGE.to_le_bytes());
}

#[test]
fn a_file_that_gets_shorter() {
    let mut h = opened("shorter");
    let mut from = &[5u8; 100][..];
    let r = h.r.send((0x1009, 1), 70_000, &mut from, true).unwrap();
    assert_eq!(r, Err(say::NOT_ALL));
    assert_eq!(h.r.pipe.from.concat().len(), 112);
}

#[test]
fn a_cancelled_file_ends_without_an_answer() {
    let mut h = opened("cancel");
    let two = h.find("Two.flac");
    h.shared.cancel.store(true, SeqCst);
    h.r.pipe.to.push_back(command(0x1009, &[two]));
    let e = h.r.turn().unwrap_err();
    assert_eq!(e.kind(), io::ErrorKind::Interrupted);
    assert!(h.r.pipe.from.is_empty());
    h.shared.cancel.store(false, SeqCst);
    assert_eq!(h.ask(0x1009, &[two]).0.len(), 100_000);
}
