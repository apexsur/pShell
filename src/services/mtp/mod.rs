// SPDX-License-Identifier: AGPL-3.0-or-later
//! A small MTP responder: a computer asks over USB, and gets lists of the music folder and the files in it. It can
//! only read. The numbers are those of PTP (ISO 15740) and MTP 1.1.

pub mod files;
#[cfg(test)]
mod tests;

use files::{Files, Info};
use std::io::{self, Read};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

/// The two bulk endpoints. A read gives one transfer, or as much of it as there is room.
pub trait Pipe {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize>;
    fn write(&mut self, b: &[u8]) -> io::Result<usize>;
    /// The size of a packet. A transfer ends with a smaller one.
    fn packet(&self) -> usize;
}

/// What others may see and change while it works.
#[derive(Default)]
pub struct Shared {
    /// The screen is locked: nothing of the folder leaves the device.
    pub locked: AtomicBool,
    /// The computer doesn't want the rest of a file.
    pub cancel: AtomicBool,
    /// Counts up with every piece of a file that was sent.
    pub sent: AtomicU64,
}

pub struct Names {
    pub model: String,
    pub serial: String,
}

const COMMAND: u16 = 1;
const DATA: u16 = 2;
const RESPONSE: u16 = 3;

mod say {
    pub const OK: u16 = 0x2001;
    pub const ERROR: u16 = 0x2002;
    pub const NO_SESSION: u16 = 0x2003;
    pub const UNKNOWN: u16 = 0x2005;
    pub const NOT_ALL: u16 = 0x2007;
    pub const BAD_STORAGE: u16 = 0x2008;
    pub const BAD_HANDLE: u16 = 0x2009;
    pub const BAD_PROP: u16 = 0x200A;
    pub const NO_STORAGE: u16 = 0x2013;
    pub const BAD_PARENT: u16 = 0x201A;
    pub const BAD_NUMBER: u16 = 0x201D;
    pub const OPEN: u16 = 0x201E;
    pub const NO_GROUPS: u16 = 0xA807;
    pub const NO_DEPTH: u16 = 0xA808;
}

const OPERATIONS: [u16; 17] = [
    0x1001, 0x1002, 0x1003, 0x1004, 0x1005, 0x1006, 0x1007, 0x1008, 0x1009, 0x1014, 0x1015, 0x101B,
    0x9801, 0x9802, 0x9803, 0x9805, 0x9810,
];
/// Those where the computer sends something along. All of them would write, so what comes is thrown away.
const SENDS: [u16; 8] = [
    0x100C, 0x100D, 0x1016, 0x9804, 0x9806, 0x9808, 0x9811, 0x95C2,
];
pub const STORE_ADDED: u16 = 0x4004;
pub const STORE_REMOVED: u16 = 0x4005;
const EVENTS: [u16; 2] = [STORE_ADDED, STORE_REMOVED];
const FRIENDLY_NAME: u16 = 0xD402;

pub const STORAGE: u32 = 0x0001_0001;
const ALL: u32 = 0xFFFF_FFFF;
const FOLDER: u16 = 0x3001;
const FORMATS: [u16; 11] = [
    0x3000, FOLDER, 0x3008, 0x3009, 0x3801, 0x380B, 0xB901, 0xB902, 0xB903, 0xB906, 0xB982,
];

/// How much of a file is read at once.
const PIECE: usize = 32 * 1024;

const U16: u16 = 4;
const U32: u16 = 6;
const U64: u16 = 8;
const U128: u16 = 10;
const TEXT: u16 = 0xFFFF;
/// What there is to know about a file: number and type.
const PROPS: [(u16, u16); 9] = [
    (0xDC01, U32),  // the storage
    (0xDC02, U16),  // format
    (0xDC03, U16),  // protection
    (0xDC04, U64),  // size
    (0xDC07, TEXT), // file name
    (0xDC09, TEXT), // changed
    (0xDC0B, U32),  // folder
    (0xDC41, U128), // the same for ever
    (0xDC44, TEXT), // name
];

fn format(i: &Info) -> u16 {
    if i.dir {
        return FOLDER;
    }
    let end = i.name.rsplit_once('.').map_or("", |n| n.1).to_lowercase();
    match end.as_str() {
        "wav" => 0x3008,
        "mp3" => 0x3009,
        "jpg" | "jpeg" => 0x3801,
        "png" => 0x380B,
        "wma" => 0xB901,
        "ogg" | "oga" | "opus" => 0xB902,
        "aac" => 0xB903,
        "flac" => 0xB906,
        "m4a" | "mp4" => 0xB982,
        _ => 0x3000,
    }
}

/// A dataset: numbers with the small end first.
#[derive(Default)]
struct Set(Vec<u8>);
impl Set {
    fn u8(&mut self, v: u8) -> &mut Self {
        self.0.push(v);
        self
    }
    fn u16(&mut self, v: u16) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u32(&mut self, v: u32) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u64(&mut self, v: u64) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    fn u128(&mut self, v: u128) -> &mut Self {
        self.0.extend(v.to_le_bytes());
        self
    }
    /// How many units with the zero at the end, then the units. Nothing at all is only the number 0.
    fn text(&mut self, s: &str) -> &mut Self {
        let mut u: Vec<u16> = s.encode_utf16().filter(|u| *u != 0).take(254).collect();
        // Not half a sign at the end.
        if u.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
            u.pop();
        }
        if u.is_empty() {
            return self.u8(0);
        }
        self.u8(u.len() as u8 + 1);
        for v in u {
            self.u16(v);
        }
        self.u16(0)
    }
    fn list16(&mut self, l: &[u16]) -> &mut Self {
        self.u32(l.len() as u32);
        for v in l {
            self.u16(*v);
        }
        self
    }
    fn list32(&mut self, l: &[u32]) -> &mut Self {
        self.u32(l.len() as u32);
        for v in l {
            self.u32(*v);
        }
        self
    }
}

fn header(len: u32, kind: u16, code: u16, tx: u32) -> Set {
    let mut s = Set::default();
    s.u32(len).u16(kind).u16(code).u32(tx);
    s
}
/// For the third endpoint: something changed.
pub fn event(code: u16, param: u32) -> Vec<u8> {
    let mut s = header(16, 4, code, 0);
    s.u32(param);
    s.0
}

fn date(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0)
        .map(|d| d.with_timezone(&chrono::Local))
        .map(|d| d.format("%Y%m%dT%H%M%S").to_string())
        .filter(|d| d.len() == 15)
        .unwrap_or_default()
}

/// An answer: a code, and perhaps a number with it.
type Reply = Result<Option<u32>, u16>;

pub struct Responder<P> {
    pipe: P,
    names: Names,
    root: PathBuf,
    shared: Arc<Shared>,
    files: Option<Files>,
    session: bool,
    buf: Vec<u8>,
}

impl<P: Pipe> Responder<P> {
    pub fn new(pipe: P, names: Names, root: PathBuf, shared: Arc<Shared>) -> Responder<P> {
        Responder {
            pipe,
            names,
            root,
            shared,
            files: None,
            session: false,
            buf: vec![0; PIECE],
        }
    }

    /// The connection starts anew.
    pub fn reset(&mut self) {
        self.session = false;
        self.files = None;
    }

    /// Waits for a request and answers it. What makes no sense is passed over.
    pub fn turn(&mut self) -> io::Result<()> {
        let n = self.pipe.read(&mut self.buf[..1024])?;
        let Some((len, kind, code, tx)) = self.head(n) else {
            return Ok(());
        };
        match kind {
            // Something nobody asked for.
            DATA => return self.skip(len, n, 1024),
            COMMAND => {}
            _ => return Ok(()),
        }
        if len as usize != n || n > 32 || n % 4 != 0 {
            return self.answer(say::ERROR, tx, None);
        }
        let mut p = [0; 5];
        for (p, b) in p.iter_mut().zip(self.buf[12..n].chunks_exact(4)) {
            *p = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        }
        if SENDS.contains(&code) {
            // The computer goes on sending before it listens.
            let n = self.pipe.read(&mut self.buf[..1024])?;
            if let Some((len, DATA, ..)) = self.head(n) {
                self.skip(len, n, 1024)?;
            }
            return self.answer(say::UNKNOWN, tx, None);
        }
        match self.command(code, tx, p)? {
            Ok(v) => self.answer(say::OK, tx, v),
            Err(why) => self.answer(why, tx, None),
        }
    }
    /// Length, kind, code and transaction of what was just read.
    fn head(&self, n: usize) -> Option<(u32, u16, u16, u32)> {
        let b = self.buf[..n].first_chunk::<12>()?;
        Some((
            u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            u16::from_le_bytes([b[4], b[5]]),
            u16::from_le_bytes([b[6], b[7]]),
            u32::from_le_bytes([b[8], b[9], b[10], b[11]]),
        ))
    }
    /// Reads the rest of something and forgets it. `n` of it came, with room for `room`.
    fn skip(&mut self, len: u32, mut n: usize, mut room: usize) -> io::Result<()> {
        let mut got = n as u64;
        while n == room && (got < len as u64 || len == ALL) {
            room = self.buf.len();
            n = self.pipe.read(&mut self.buf)?;
            got += n as u64;
        }
        Ok(())
    }

    fn answer(&mut self, code: u16, tx: u32, v: Option<u32>) -> io::Result<()> {
        let mut s = header(12 + 4 * v.is_some() as u32, RESPONSE, code, tx);
        if let Some(v) = v {
            s.u32(v);
        }
        self.write(&s.0)
    }
    fn write(&mut self, b: &[u8]) -> io::Result<()> {
        if self.pipe.write(b)? == b.len() {
            Ok(())
        } else {
            Err(io::ErrorKind::WriteZero.into())
        }
    }

    fn locked(&self) -> bool {
        self.shared.locked.load(SeqCst)
    }

    /// Sends data. Of the folder nothing goes out once the screen is locked, not even the rest of a file.
    fn send(
        &mut self,
        (code, tx): (u16, u32),
        size: u64,
        from: &mut dyn Read,
        ours: bool,
    ) -> io::Result<Reply> {
        if ours && self.locked() {
            return Ok(Err(say::NO_STORAGE));
        }
        let len = u32::try_from(size + 12).unwrap_or(ALL);
        let mut buf = std::mem::take(&mut self.buf);
        let r = self.pieces(&mut buf, header(len, DATA, code, tx), size, from, ours);
        self.buf = buf;
        r
    }
    fn pieces(
        &mut self,
        buf: &mut [u8],
        head: Set,
        size: u64,
        from: &mut dyn Read,
        ours: bool,
    ) -> io::Result<Reply> {
        let (mut have, mut left, mut end) = (head.0.len(), size, Ok(None));
        buf[..have].copy_from_slice(&head.0);
        loop {
            while left > 0 && have < buf.len() {
                let most = left.min((buf.len() - have) as u64) as usize;
                match from.read(&mut buf[have..have + most]) {
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    // The file got shorter, or can't be read any more.
                    Ok(0) | Err(_) => {
                        end = Err(say::NOT_ALL);
                        break;
                    }
                    Ok(n) => {
                        have += n;
                        left -= n as u64;
                    }
                }
            }
            if self.shared.cancel.load(SeqCst) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            if ours && self.locked() {
                end = Err(say::NO_STORAGE);
                have = 0;
            } else {
                self.write(&buf[..have])?;
                self.shared.sent.fetch_add(ours as u64, SeqCst);
            }
            if left == 0 || end.is_err() {
                // A last packet that is full doesn't look like the last one.
                if have % self.pipe.packet().max(1) == 0 {
                    self.write(&[])?;
                }
                return Ok(end);
            }
            have = 0;
        }
    }
    fn set(&mut self, at: (u16, u32), s: &Set, ours: bool) -> io::Result<Reply> {
        self.send(at, s.0.len() as u64, &mut &s.0[..], ours)
    }

    fn command(&mut self, code: u16, tx: u32, p: [u32; 5]) -> io::Result<Reply> {
        let at = (code, tx);
        if !OPERATIONS.contains(&code) {
            return Ok(Err(say::UNKNOWN));
        }
        match code {
            0x1001 => {
                let s = self.device();
                return self.set(at, &s, false);
            }
            0x1002 => {
                return Ok(match p[0] {
                    0 => Err(say::BAD_NUMBER),
                    _ if self.session => Err(say::OPEN),
                    _ => {
                        self.session = true;
                        self.files = Files::new(&self.root).ok();
                        Ok(None)
                    }
                });
            }
            _ if !self.session => return Ok(Err(say::NO_SESSION)),
            0x1003 => {
                self.reset();
                return Ok(Ok(None));
            }
            0x1009 | 0x101B => return self.file(at, p),
            0x1006 => {
                return Ok(self.handles(p).map(|l| Some(l.len() as u32)));
            }
            _ => {}
        }
        // Lists of what is there are secret as well; what a device like this can do is not.
        let ours = !matches!(code, 0x1004 | 0x1014 | 0x1015 | 0x9801 | 0x9802);
        match self.ask(code, p) {
            Ok(s) => self.set(at, &s, ours),
            Err(why) => Ok(Err(why)),
        }
    }

    fn ask(&mut self, code: u16, p: [u32; 5]) -> Result<Set, u16> {
        let mut s = Set::default();
        match code {
            0x1004 => {
                let there = self.files.is_some() && !self.locked();
                s.list32(if there { &[STORAGE] } else { &[] });
            }
            0x1005 => {
                self.files()?;
                if p[0] != STORAGE {
                    return Err(say::BAD_STORAGE);
                }
                let (free, all) = crate::native::storage::space(&self.root).unwrap_or_default();
                // Built in, with folders, read-only.
                s.u16(3).u16(2).u16(1).u64(all).u64(free).u32(ALL);
                s.text("Music").text("Music");
            }
            0x1007 => {
                s.list32(&self.handles(p)?);
            }
            0x1008 => {
                let i = self.info(p[0])?;
                let size = u32::try_from(i.size).unwrap_or(ALL);
                s.u32(STORAGE).u16(format(&i)).u16(1).u32(size);
                // No small picture, and no size of a picture.
                s.u16(0).u32(0).u32(0).u32(0).u32(0).u32(0).u32(0);
                s.u32(i.parent).u16(i.dir as u16).u32(0).u32(0);
                s.text(&i.name).text("").text(&date(i.time)).text("");
            }
            0x1014 | 0x1015 => {
                if p[0] != FRIENDLY_NAME as u32 {
                    return Err(say::BAD_PROP);
                }
                if code == 0x1014 {
                    s.u16(FRIENDLY_NAME).u16(TEXT).u8(0);
                    s.text(&self.names.model).text(&self.names.model).u8(0);
                } else {
                    s.text(&self.names.model);
                }
            }
            0x9801 => {
                s.list16(&PROPS.map(|p| p.0));
            }
            0x9802 => {
                let (n, kind) = prop(p[0])?;
                s.u16(n).u16(kind).u8(0);
                match kind {
                    U16 => s.u16(0),
                    U32 => s.u32(0),
                    U64 => s.u64(0),
                    U128 => s.u128(0),
                    _ => s.u8(0),
                };
                s.u32(0).u8(0);
            }
            0x9803 => {
                let (n, _) = prop(p[1])?;
                value(&mut s, n, &self.info(p[0])?);
            }
            0x9805 => self.props(&mut s, p)?,
            // Nothing belongs to anything else.
            0x9810 => {
                self.info(p[0])?;
                s.u32(0);
            }
            _ => return Err(say::UNKNOWN),
        }
        Ok(s)
    }

    fn device(&self) -> Set {
        let mut s = Set::default();
        s.u16(100)
            .u32(6)
            .u16(100)
            .text("microsoft.com: 1.0;")
            .u16(0);
        s.list16(&OPERATIONS)
            .list16(&EVENTS)
            .list16(&[FRIENDLY_NAME]);
        s.list16(&[]).list16(&FORMATS);
        s.text("pShell").text(&self.names.model);
        s.text(env!("CARGO_PKG_VERSION")).text(&self.names.serial);
        s
    }

    fn files(&mut self) -> Result<&mut Files, u16> {
        if self.locked() {
            return Err(say::NO_STORAGE);
        }
        self.files.as_mut().ok_or(say::NO_STORAGE)
    }
    fn info(&mut self, handle: u32) -> Result<Info, u16> {
        self.files()?.info(handle).map_err(|_| say::BAD_HANDLE)
    }

    fn handles(&mut self, [storage, kind, parent, ..]: [u32; 5]) -> Result<Vec<u32>, u16> {
        let f = self.files()?;
        if storage != STORAGE && storage != ALL {
            return Err(say::BAD_STORAGE);
        }
        // Here 0 is everything, and all ones is the top.
        let l = match parent {
            0 => f.list_all(),
            ALL => f.list(0),
            h => f.list(h),
        };
        let mut l = l.map_err(|_| say::BAD_PARENT)?;
        if kind != 0 && kind != ALL {
            l.retain(|h| f.info(*h).is_ok_and(|i| format(&i) as u32 == kind));
        }
        Ok(l)
    }

    /// Many facts about many files at once.
    fn props(&mut self, s: &mut Set, p: [u32; 5]) -> Result<(), u16> {
        let [handle, kind, which, group, depth] = p;
        if which == 0 {
            return Err(say::NO_GROUPS);
        }
        let _ = group;
        let which = match which {
            ALL => PROPS.to_vec(),
            n => vec![prop(n)?],
        };
        let f = self.files()?;
        let l = match (handle, depth) {
            (ALL, _) | (0, 0 | ALL) => f.list_all().map_err(|_| say::BAD_HANDLE)?,
            (h, 0) => vec![h],
            (h, 1) => f.list(h).map_err(|_| say::BAD_HANDLE)?,
            _ => return Err(say::NO_DEPTH),
        };
        let one = l.len() == 1 && depth == 0 && handle != ALL && handle != 0;
        let mut n = 0;
        s.u32(0);
        for h in l {
            let Ok(i) = f.info(h) else {
                if one {
                    return Err(say::BAD_HANDLE);
                }
                continue; // gone since the list was made
            };
            if kind != 0 && kind != ALL && format(&i) as u32 != kind {
                continue;
            }
            for (code, kind) in &which {
                s.u32(h).u16(*code).u16(*kind);
                value(s, *code, &i);
                n += 1;
            }
        }
        s.0[..4].copy_from_slice(&u32::to_le_bytes(n));
        Ok(())
    }

    /// A file, or a part of one.
    fn file(&mut self, at: (u16, u32), p: [u32; 5]) -> io::Result<Reply> {
        let part = at.0 == 0x101B;
        let open = |r: &mut Self| {
            let i = r.info(p[0])?;
            if i.dir {
                return Err(say::BAD_HANDLE);
            }
            let f = r.files()?.open(p[0]).map_err(|_| say::BAD_HANDLE)?;
            let size = f.metadata().map_err(|_| say::BAD_HANDLE)?.len();
            Ok((f, size))
        };
        let (mut f, mut size) = match open(self) {
            Ok(v) => v,
            Err(why) => return Ok(Err(why)),
        };
        if part {
            let from = (p[1] as u64).min(size);
            size = (size - from).min(p[2] as u64);
            if io::Seek::seek(&mut f, io::SeekFrom::Start(from)).is_err() {
                return Ok(Err(say::ERROR));
            }
        }
        let r = self.send(at, size, &mut f, true)?;
        Ok(r.map(|_| part.then_some(size as u32)))
    }
}

fn prop(n: u32) -> Result<(u16, u16), u16> {
    let found = PROPS.iter().find(|p| p.0 as u32 == n);
    found.copied().ok_or(0xA801)
}
fn value(s: &mut Set, prop: u16, i: &Info) {
    match prop {
        0xDC01 => s.u32(STORAGE),
        0xDC02 => s.u16(format(i)),
        0xDC03 => s.u16(1), // read-only
        0xDC04 => s.u64(i.size),
        0xDC09 => s.text(&date(i.time)),
        0xDC0B => s.u32(i.parent),
        0xDC41 => s.u128(i.id),
        _ => s.text(&i.name),
    };
}
