// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the computer sees of the music folder: files and folders by number, never by path. Each one is opened from
//! the folder itself, one name after the other, and links are not followed: nothing leads out of it.

use std::collections::HashMap;
use std::ffi::{CStr, CString, OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::os::unix::fs::MetadataExt;
use std::path::Path;

// On 32-bit glibc the plain ones fail for large files.
#[cfg(not(all(target_os = "linux", target_env = "gnu")))]
use libc::{fstatat, openat, readdir, stat};
#[cfg(all(target_os = "linux", target_env = "gnu"))]
use libc::{fstatat64 as fstatat, openat64 as openat, readdir64 as readdir, stat64 as stat};

/// How many folders deep, and how much altogether, so that no folder takes all the memory.
const DEEP: usize = 12;
const MOST: usize = 50_000;

struct Entry {
    parent: u32,
    name: OsString,
    dir: bool,
}

pub struct Files {
    root: File,
    /// Number n is at n - 1. Numbers stay the same as long as this lives.
    all: Vec<Entry>,
    known: HashMap<(u32, OsString, bool), u32>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    pub handle: u32,
    pub parent: u32,
    pub name: String,
    pub dir: bool,
    pub size: u64,
    /// Seconds since 1970.
    pub time: i64,
    /// The same file has the same one next time.
    pub id: u128,
}

/// The music folder may be shown: it is a folder, and neither the home folder nor anything that has it inside.
pub fn may_show(root: &Path, home: &Path) -> Result<(), String> {
    let real = root
        .canonicalize()
        .map_err(|_| format!("There is no folder {}.", root.display()))?;
    if !real.is_dir() {
        return Err(format!("{} is not a folder.", root.display()));
    }
    let home = home.canonicalize().unwrap_or_else(|_| home.to_owned());
    if home.starts_with(&real) {
        return Err("Your folder for music is your whole home folder, so it isn't shown.".into());
    }
    if real.strip_prefix(&home).is_ok_and(hidden) {
        return Err("Your folder for music is a hidden one, so it isn't shown.".into());
    }
    Ok(())
}
fn hidden(p: &Path) -> bool {
    p.iter().any(|n| n.as_bytes().starts_with(b"."))
}

fn open_at(dir: &File, name: &OsStr, folder: bool) -> io::Result<File> {
    // Names come from the folder's own list, so these can't be there. It costs nothing to be sure.
    if name.is_empty() || name == "." || name == ".." || name.as_bytes().contains(&b'/') {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let name = CString::new(name.as_bytes())?;
    let mut flags = libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK;
    if folder {
        flags |= libc::O_DIRECTORY;
    }
    // SAFETY: the folder is open, the name ends with a zero, and what comes back is nobody else's.
    let f = unsafe {
        let fd = openat(dir.as_raw_fd(), name.as_ptr(), flags);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        File::from_raw_fd(fd)
    };
    // No pipes and devices.
    let m = f.metadata()?;
    if folder && m.is_dir() || !folder && m.is_file() {
        Ok(f)
    } else {
        Err(io::ErrorKind::InvalidInput.into())
    }
}

/// The names in a folder that may be shown, and whether each is a folder.
fn names(dir: File) -> io::Result<Vec<(OsString, bool)>> {
    let mut out = vec![];
    // SAFETY: fdopendir takes the descriptor over, and closedir closes it. Each entry is read before the next call.
    unsafe {
        let fd = dir.into_raw_fd();
        let d = libc::fdopendir(fd);
        if d.is_null() {
            let e = io::Error::last_os_error();
            libc::close(fd);
            return Err(e);
        }
        loop {
            let e = readdir(d);
            if e.is_null() || out.len() >= MOST {
                break;
            }
            let name = CStr::from_ptr((*e).d_name.as_ptr()).to_bytes().to_vec();
            if name.starts_with(b".") {
                continue;
            }
            let name = OsString::from_vec(name);
            match (*e).d_type {
                libc::DT_REG => out.push((name, false)),
                libc::DT_DIR => out.push((name, true)),
                // Some file systems don't say. Links do.
                libc::DT_UNKNOWN => {
                    let c = CString::new(name.as_bytes())?;
                    let mut s: stat = std::mem::zeroed();
                    let flag = libc::AT_SYMLINK_NOFOLLOW;
                    if fstatat(libc::dirfd(d), c.as_ptr(), &mut s, flag) == 0 {
                        match s.st_mode & libc::S_IFMT {
                            libc::S_IFREG => out.push((name, false)),
                            libc::S_IFDIR => out.push((name, true)),
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        libc::closedir(d);
    }
    out.sort();
    Ok(out)
}

impl Files {
    pub fn new(root: &Path) -> io::Result<Files> {
        let root = File::open(root)?;
        if !root.metadata()?.is_dir() {
            return Err(io::ErrorKind::NotADirectory.into());
        }
        Ok(Files {
            root,
            all: vec![],
            known: HashMap::new(),
        })
    }

    fn entry(&self, handle: u32) -> Option<&Entry> {
        self.all.get((handle as usize).checked_sub(1)?)
    }
    /// The numbers from the first folder to this one. Parents always have smaller numbers, so this ends.
    fn way(&self, handle: u32) -> Option<Vec<u32>> {
        let (mut out, mut h) = (vec![], handle);
        while h != 0 {
            out.push(h);
            h = self.entry(h)?.parent;
        }
        out.reverse();
        Some(out)
    }
    /// Opens a file or folder; 0 is the music folder.
    pub fn open(&self, handle: u32) -> io::Result<File> {
        let way = self.way(handle).ok_or(io::ErrorKind::NotFound)?;
        let mut at = open_dot(&self.root)?;
        for h in way {
            let e = self.entry(h).ok_or(io::ErrorKind::NotFound)?;
            at = open_at(&at, &e.name, e.dir)?;
        }
        Ok(at)
    }

    pub fn info(&self, handle: u32) -> io::Result<Info> {
        let e = self.entry(handle).ok_or(io::ErrorKind::NotFound)?;
        let m = self.open(handle)?.metadata()?;
        Ok(Info {
            handle,
            parent: e.parent,
            name: clean(&e.name),
            dir: e.dir,
            size: if e.dir { 0 } else { m.len() },
            time: m.mtime(),
            id: self.id(handle),
        })
    }
    /// FNV-1a over the names on the way.
    fn id(&self, handle: u32) -> u128 {
        let mut n = 0x6c62272e07bb014262b821756295c58d_u128;
        for h in self.way(handle).unwrap_or_default() {
            for b in self.all[h as usize - 1].name.as_bytes().iter().chain(b"/") {
                n = (n ^ *b as u128).wrapping_mul(0x1000000000000000000013b);
            }
        }
        n
    }

    /// What is in a folder; 0 is the music folder.
    pub fn list(&mut self, parent: u32) -> io::Result<Vec<u32>> {
        let deep = self.way(parent).ok_or(io::ErrorKind::NotFound)?.len();
        let found = names(self.open(parent)?)?;
        let mut out = vec![];
        for (name, dir) in found {
            if dir && deep + 1 >= DEEP {
                continue;
            }
            let key = (parent, name, dir);
            let h = match self.known.get(&key) {
                Some(h) => *h,
                None if self.all.len() >= MOST => break,
                None => {
                    self.all.push(Entry {
                        parent,
                        name: key.1.clone(),
                        dir,
                    });
                    self.known.insert(key, self.all.len() as u32);
                    self.all.len() as u32
                }
            };
            out.push(h);
        }
        Ok(out)
    }
    /// Everything, folders before what is in them.
    pub fn list_all(&mut self) -> io::Result<Vec<u32>> {
        let mut out = self.list(0)?;
        let mut i = 0;
        while i < out.len() {
            if self.entry(out[i]).is_some_and(|e| e.dir) {
                // One that can't be read doesn't hide the others.
                let l = self.list(out[i]).unwrap_or_default();
                out.extend(l);
            }
            i += 1;
        }
        Ok(out)
    }
}

/// The folder again, with a place of its own for reading its list.
fn open_dot(dir: &File) -> io::Result<File> {
    let flags = libc::O_RDONLY | libc::O_DIRECTORY | libc::O_CLOEXEC;
    // SAFETY: the folder is open, the name ends with a zero, and what comes back is nobody else's.
    unsafe {
        let fd = openat(dir.as_raw_fd(), c".".as_ptr(), flags);
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_fd(fd))
    }
}

/// A name that any computer can write down: no signs that mean something in a path, and at most 254 units of
/// UTF-16, which is what MTP has room for. The end stays, because it says what kind of file it is.
pub fn clean(name: &OsStr) -> String {
    const ROOM: usize = 254;
    let s: String = name
        .to_string_lossy()
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            // Also the signs that turn the direction of writing around, which can hide what a file is.
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let units = |s: &str| s.encode_utf16().count();
    if units(&s) <= ROOM {
        return s;
    }
    let end = s.rfind('.').map_or("", |i| &s[i..]);
    let end = if units(end) <= 16 { end } else { "" };
    let mut left = ROOM - units(end);
    let mut out = String::new();
    for c in s.chars() {
        if c.len_utf16() > left {
            break;
        }
        left -= c.len_utf16();
        out.push(c);
    }
    out + end
}
