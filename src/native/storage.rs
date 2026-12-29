// SPDX-License-Identifier: AGPL-3.0-or-later
//! Folders and files, for Files and Gallery.
use std::ffi::CString;
use std::io;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Folder,
    Picture,
    Music,
    Film,
    Other,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub path: PathBuf,
    pub name: String,
    pub kind: Kind,
    pub size: u64,
    pub at: SystemTime,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Order {
    Name,
    New,
    Large,
}

pub fn kind(name: &str) -> Kind {
    let end = name
        .rsplit_once('.')
        .map(|e| e.1.to_lowercase())
        .unwrap_or_default();
    match end.as_str() {
        "jpg" | "jpeg" | "png" | "webp" => Kind::Picture,
        "mp3" | "ogg" | "flac" | "opus" | "m4a" | "wav" => Kind::Music,
        "mp4" | "mkv" | "webm" | "avi" | "mov" => Kind::Film,
        _ => Kind::Other,
    }
}

/// Whether the text editor opens this. A web page or a book belongs to other programs.
pub fn is_text(name: &str) -> bool {
    const ENDS: [&str; 34] = [
        "txt", "md", "markdown", "log", "ini", "conf", "cfg", "toml", "yaml", "yml", "json", "csv",
        "tsv", "srt", "tex", "sh", "bash", "zsh", "fish", "py", "rs", "c", "h", "cpp", "hpp", "js",
        "ts", "css", "lua", "go", "java", "patch", "diff", "service",
    ];
    let end = name.rsplit_once('.').map(|e| e.1.to_lowercase());
    end.is_some_and(|e| ENDS.contains(&e.as_str()))
}

/// Everything in a folder, folders first. With words: what matches them, in the folders inside too.
pub fn listing(folder: &Path, order: Order, hidden: bool, words: &str) -> io::Result<Vec<Entry>> {
    let words: Vec<String> = words
        .to_lowercase()
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut found = vec![];
    let mut waiting = vec![folder.to_owned()];
    let mut first = true;
    while let Some(dir) = waiting.pop().filter(|_| found.len() < 5000) {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if first => return Err(e),
            Err(_) => continue,
        };
        first = false;
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') && !hidden {
                continue;
            }
            let path = e.path();
            // A link to nowhere is still there.
            let Ok(m) = std::fs::metadata(&path).or_else(|_| std::fs::symlink_metadata(&path))
            else {
                continue;
            };
            let low = name.to_lowercase();
            if words.iter().all(|w| low.contains(w)) {
                found.push(Entry {
                    kind: if m.is_dir() {
                        Kind::Folder
                    } else {
                        kind(&name)
                    },
                    size: if m.is_dir() { 0 } else { m.len() },
                    at: m.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    path: path.clone(),
                    name,
                });
            }
            // Searching everything: what the kernel makes up has no end.
            let made_up = folder == Path::new("/")
                && ["/proc", "/sys", "/dev", "/run"].contains(&path.to_str().unwrap_or(""));
            if !words.is_empty() && !made_up && e.file_type().is_ok_and(|t| t.is_dir()) {
                waiting.push(path);
            }
        }
    }
    found.sort_by_cached_key(|e| {
        let (a, b) = match order {
            Order::Name => (0, String::new()),
            Order::New => (
                u64::MAX
                    - e.at
                        .duration_since(SystemTime::UNIX_EPOCH)
                        .map_or(0, |d| d.as_secs()),
                String::new(),
            ),
            Order::Large => (u64::MAX - e.size, String::new()),
        };
        (
            e.kind != Kind::Folder,
            a,
            b,
            e.name.to_lowercase(),
            e.name.clone(),
        )
    });
    Ok(found)
}

/// Tests tap around at random, so they never get to see the real one.
#[cfg(test)]
pub fn home() -> PathBuf {
    let d = std::env::temp_dir().join(format!("pshell-home-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}
#[cfg(not(test))]
pub fn home() -> PathBuf {
    std::env::var_os("HOME").map_or_else(|| "/".into(), PathBuf::from)
}
/// One of the XDG folders, which are in the home folder unless told otherwise.
pub fn xdg(key: &str, usual: &str) -> PathBuf {
    std::env::var_os(key)
        .filter(|v| !cfg!(test) && !v.is_empty())
        .map_or_else(|| home().join(usual), PathBuf::from)
}

/// The shell's own folder in one of the above. It was called pshellmaterial before: what is in there comes along,
/// and a link stays behind for whatever still looks for the old name. Where that can't be done, the old
/// folder stays in use, because it has the lock's PIN in it.
pub fn own(base: PathBuf) -> PathBuf {
    let (new, old) = (base.join("pshell"), base.join("pshellmaterial"));
    if new.exists() || !old.is_dir() {
        return new;
    }
    if let Err(e) = std::fs::rename(&old, &new) {
        eprintln!("{}: {e}", old.display());
        return old;
    }
    let _ = std::os::unix::fs::symlink("pshell", &old);
    new
}

fn user_dirs() -> String {
    std::fs::read_to_string(xdg("XDG_CONFIG_HOME", ".config").join("user-dirs.dirs"))
        .unwrap_or_default()
}

fn user_dir(text: &str, home: &Path, key: &str) -> Option<PathBuf> {
    let key = format!("XDG_{key}_DIR=");
    let value = text.lines().find_map(|l| l.trim().strip_prefix(&key))?;
    let value = value.trim_matches('"');
    let path = if value == "$HOME" {
        home.to_owned()
    } else if let Some(rest) = value.strip_prefix("$HOME/") {
        home.join(rest)
    } else {
        PathBuf::from(value)
    };
    path.is_absolute().then_some(path)
}

fn pictures_dir_in(text: &str, home: &Path) -> PathBuf {
    user_dir(text, home, "PICTURES")
        .filter(|p| p != home)
        .unwrap_or_else(|| home.join("Pictures"))
}

pub fn pictures_dir() -> PathBuf {
    pictures_dir_in(&user_dirs(), &home())
}

/// The usual folders, wherever xdg-user-dirs put them: name, glyph, folder.
pub fn shelves(home: &Path) -> Vec<(&'static str, &'static str, PathBuf)> {
    let text = user_dirs();
    [
        ("Downloads", "download", "DOWNLOAD"),
        ("Pictures", "image", "PICTURES"),
        ("Documents", "draft", "DOCUMENTS"),
        ("Music", "music_note", "MUSIC"),
        ("Videos", "movie", "VIDEOS"),
    ]
    .into_iter()
    .map(|(name, glyph, key)| {
        (
            name,
            glyph,
            user_dir(&text, home, key).unwrap_or_else(|| home.join(name)),
        )
    })
    .filter(|(_, _, p)| p != home && p.is_dir())
    .collect()
}

/// Where other drives are, from the kernel's list of mounts. Those of the system itself are left out.
fn mounts(info: &str) -> Vec<PathBuf> {
    const REAL: [&str; 6] = ["cifs", "smb3", "nfs", "nfs4", "fuse.sshfs", "fuse.rclone"];
    const OURS: [&str; 14] = [
        "/boot", "/efi", "/usr", "/var", "/etc", "/nix", "/gnu", "/snap", "/sys", "/proc", "/dev",
        "/tmp", "/opt", "/root",
    ];
    let mut out: Vec<PathBuf> = info
        .lines()
        .filter_map(|l| {
            let (left, right) = l.split_once(" - ")?;
            let mut right = right.split(' ');
            let (kind, from) = (right.next()?, right.next()?);
            // A space is written as \040.
            let at = left
                .split(' ')
                .nth(4)?
                .replace("\\040", " ")
                .replace("\\011", "\t")
                .replace("\\134", "\\");
            let system = at == "/"
                || at == "/home"
                || OURS.iter().any(|o| {
                    at.strip_prefix(o)
                        .is_some_and(|r| r.is_empty() || r.starts_with('/'))
                });
            let real = from.starts_with("/dev/") && !from.starts_with("/dev/loop");
            ((real || REAL.contains(&kind)) && !system).then(|| at.into())
        })
        .collect();
    out.sort();
    out.dedup();
    out
}
#[cfg(test)]
#[test]
fn drives_are_found_where_they_are_mounted() {
    let info = "\
22 1 179:2 / / rw,relatime shared:1 - ext4 /dev/mmcblk0p2 rw
30 22 179:1 / /boot rw shared:2 - vfat /dev/mmcblk0p1 rw
31 22 179:3 / /home rw shared:3 - ext4 /dev/mmcblk0p3 rw
33 22 0:21 / /run rw shared:5 - tmpfs tmpfs rw
40 22 8:1 / /mnt/My\\040disk rw shared:9 - ext4 /dev/sda1 rw
41 22 8:2 / /run/media/me/STICK rw shared:9 - vfat /dev/sdb1 rw
42 22 7:1 / /snap/core/1 ro shared:9 - squashfs /dev/loop1 ro
43 22 0:50 / /srv/nas rw shared:9 - nfs4 nas:/all rw
44 22 8:3 / /usrlocal rw shared:9 - ext4 /dev/sda3 rw";
    let found: Vec<_> = mounts(info)
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        found,
        [
            "/mnt/My disk",
            "/run/media/me/STICK",
            "/srv/nas",
            "/usrlocal"
        ]
    );
}

/// Memory cards, USB drives and whatever else is mounted.
pub fn cards(user: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = ["/media", "/run/media"]
        .iter()
        .flat_map(|t| {
            std::fs::read_dir(Path::new(t).join(user))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
        })
        .filter(|p| device(p).is_ok() && device(p).ok() != p.parent().and_then(|d| device(d).ok()))
        .collect();
    out.extend(mounts(
        &std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default(),
    ));
    out.sort();
    out.dedup();
    out
}
fn device(p: &Path) -> io::Result<u64> {
    Ok(std::fs::metadata(p)?.dev())
}

/// Free and all bytes of the drive a folder is on.
pub fn space(p: &Path) -> Option<(u64, u64)> {
    let c = CString::new(p.as_os_str().as_bytes()).ok()?;
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::statvfs(c.as_ptr(), &mut s) } == 0;
    #[allow(clippy::unnecessary_cast)]
    ok.then(|| {
        (
            s.f_bavail as u64 * s.f_frsize as u64,
            s.f_blocks as u64 * s.f_frsize as u64,
        )
    })
}

pub fn bytes(n: u64) -> String {
    let (mut v, mut i) = (n as f64, 0);
    while v >= 1000.0 && i < 4 {
        (v, i) = (v / 1000.0, i + 1);
    }
    let unit = ["B", "kB", "MB", "GB", "TB"][i];
    if i > 0 && v < 100.0 {
        format!("{v:.1} {unit}")
    } else {
        format!("{v:.0} {unit}")
    }
}

pub fn fits(name: &str) -> bool {
    !name.trim().is_empty()
        && !name.contains(['/', '\0'])
        && name != "."
        && name != ".."
        && name.len() <= 255
}
fn there(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// The name, or "name (2)" and so on when it is taken.
pub fn free_name(folder: &Path, name: &str) -> PathBuf {
    let p = Path::new(name);
    let (stem, end) = match (p.file_stem(), p.extension()) {
        (Some(s), Some(e)) => (
            s.to_string_lossy().into_owned(),
            format!(".{}", e.to_string_lossy()),
        ),
        _ => (name.to_owned(), String::new()),
    };
    (1..)
        .map(|n| {
            folder.join(if n == 1 {
                name.to_owned()
            } else {
                format!("{stem} ({n}){end}")
            })
        })
        .find(|p| !there(p))
        .unwrap_or_else(|| folder.join(name))
}

fn copy_all(from: &Path, to: &Path) -> io::Result<()> {
    let m = std::fs::symlink_metadata(from)?;
    if m.is_symlink() {
        return std::os::unix::fs::symlink(std::fs::read_link(from)?, to);
    }
    if m.is_dir() {
        std::fs::create_dir(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            copy_all(&e.path(), &to.join(e.file_name()))?;
        }
        return std::fs::set_permissions(to, m.permissions());
    }
    if !m.is_file() {
        return Err(io::Error::other("not a file")); // reading a pipe would wait forever
    }
    // `create_new`: never over something that appeared meanwhile.
    let mut out = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(to)?;
    io::copy(&mut std::fs::File::open(from)?, &mut out)?;
    out.set_permissions(m.permissions())?;
    out.set_modified(m.modified()?)?;
    out.sync_all()
}
fn remove(p: &Path) -> io::Result<()> {
    if std::fs::symlink_metadata(p)?.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// Copies or moves into a folder. Never replaces anything. The error is a sentence for the user.
pub fn transfer(paths: &[PathBuf], folder: &Path, moving: bool) -> Result<(), String> {
    for p in paths {
        let name = p
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        let into_itself = std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir())
            && match (folder.canonicalize(), p.canonicalize()) {
                (Ok(f), Ok(p)) => f.starts_with(p),
                _ => true,
            };
        if into_itself {
            return Err(format!("{name} can't go inside itself"));
        }
        if moving && p.parent() == Some(folder) {
            continue;
        }
        let to = free_name(folder, &name);
        let trouble = |e: io::Error| {
            if e.kind() == io::ErrorKind::StorageFull {
                format!("{name} doesn't fit")
            } else {
                format!(
                    "{name} couldn't be {}",
                    if moving { "moved" } else { "copied" }
                )
            }
        };
        if moving {
            match std::fs::rename(p, &to) {
                Ok(()) => continue,
                Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {} // another drive: copy, and only then delete
                Err(e) => return Err(trouble(e)),
            }
        }
        // Under another name until it is whole.
        let part = free_name(folder, &format!(".{name}.part"));
        if let Err(e) = copy_all(p, &part).and_then(|_| std::fs::rename(&part, &to)) {
            let _ = remove(&part);
            return Err(trouble(e));
        }
        if moving && remove(p).is_err() {
            return Err(format!(
                "{name} was copied, but the original couldn't be removed"
            ));
        }
    }
    Ok(())
}

pub fn rename(p: &Path, name: &str) -> bool {
    let to = p.with_file_name(name);
    fits(name) && !there(&to) && std::fs::rename(p, to).is_ok()
}
pub fn make(folder: &Path, name: &str) -> bool {
    fits(name) && std::fs::create_dir(folder.join(name)).is_ok()
}

/// Into the trash of its drive, as other programs do it (the freedesktop.org trash specification).
pub fn trash(p: &Path) -> io::Result<()> {
    let data = xdg("XDG_DATA_HOME", ".local/share");
    std::fs::create_dir_all(&data)?;
    let here = std::fs::symlink_metadata(p)?.dev();
    let parent = p
        .parent()
        .ok_or(io::ErrorKind::InvalidInput)?
        .canonicalize()?;
    let full = parent.join(p.file_name().ok_or(io::ErrorKind::InvalidInput)?);
    let (dir, said) = if device(&data)? == here {
        (data.join("Trash"), full.clone())
    } else {
        let mut top = parent.clone();
        while let Some(up) = top.parent().filter(|u| device(u).is_ok_and(|d| d == here)) {
            top = up.to_owned();
        }
        let inside = full
            .strip_prefix(&top)
            .map_err(io::Error::other)?
            .to_owned();
        (
            top.join(format!(".Trash-{}", unsafe { libc::getuid() })),
            inside,
        )
    };
    if full.starts_with(&dir) || dir.starts_with(&full) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let (files, info) = (dir.join("files"), dir.join("info"));
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let name = p
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let written: String = said
        .as_os_str()
        .as_bytes()
        .iter()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"/-_.~".contains(b) {
                (*b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let text = format!(
        "[Trash Info]\nPath={written}\nDeletionDate={}\n",
        chrono::Local::now().format("%Y-%m-%dT%H:%M:%S")
    );
    for n in 1..10000 {
        let name = if n == 1 {
            name.clone()
        } else {
            format!("{name}.{n}")
        };
        let note = info.join(format!("{name}.trashinfo"));
        // Whoever creates this file owns the name.
        let mut f = match std::fs::File::options()
            .write(true)
            .create_new(true)
            .open(&note)
        {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let done = io::Write::write_all(&mut f, text.as_bytes()).and_then(|_| {
            if there(&files.join(&name)) {
                Err(io::ErrorKind::AlreadyExists.into())
            } else {
                std::fs::rename(p, files.join(&name))
            }
        });
        if done.is_err() {
            let _ = std::fs::remove_file(&note);
            if done
                .as_ref()
                .is_err_and(|e| e.kind() == io::ErrorKind::AlreadyExists)
            {
                continue;
            }
        }
        return done;
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// One drive, and how much of it is free.
#[derive(Clone, Debug)]
pub struct Drive {
    pub name: String,
    pub path: PathBuf,
    pub free: u64,
    pub all: u64,
}
#[derive(Clone, Debug)]
pub struct Shelf {
    pub name: &'static str,
    pub glyph: &'static str,
    pub path: PathBuf,
    pub size: u64,
}
/// What takes up space, for the settings.
#[derive(Clone, Debug, Default)]
pub struct Usage {
    pub drives: Vec<Drive>,
    pub shelves: Vec<Shelf>,
    pub trash: u64,
    /// Songs from the web that are kept.
    pub songs: u64,
    /// The rest of the home folder.
    pub rest: u64,
}

/// What a folder takes up, without those in `but`. It follows no links and stays on its drive.
fn size(folder: &Path, but: &[PathBuf]) -> u64 {
    let Ok(on) = device(folder) else {
        return 0;
    };
    // A file with several names counts once.
    let mut seen = std::collections::HashSet::new();
    let mut waiting = vec![folder.to_owned()];
    let mut sum = 0;
    while let Some(d) = waiting.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let Ok(m) = e.metadata() else { continue };
            if m.dev() != on || m.nlink() > 1 && !m.is_dir() && !seen.insert(m.ino()) {
                continue;
            }
            // What it takes on the drive, not how long it says it is.
            sum += m.blocks() * 512;
            if m.is_dir() && !but.contains(&e.path()) {
                waiting.push(e.path());
            }
        }
    }
    sum
}

fn trash_dir() -> PathBuf {
    xdg("XDG_DATA_HOME", ".local/share").join("Trash")
}

/// Counts everything, which takes a while in a full home folder.
pub fn usage() -> Usage {
    let home = home();
    let drive = |name: &str, path: PathBuf| {
        let (free, all) = space(&path)?;
        Some(Drive {
            name: name.into(),
            path,
            free,
            all,
        })
    };
    let mut drives: Vec<Drive> = drive("This device", home.clone()).into_iter().collect();
    // Where the home folder has a drive of its own, the system's fills up by itself.
    if device(Path::new("/")).ok() != device(&home).ok() {
        drives.extend(drive("System", "/".into()));
    }
    let user = home.file_name().unwrap_or_default().to_string_lossy();
    for c in cards(&user) {
        let name = c.file_name().unwrap_or_default().to_string_lossy();
        drives.extend(drive(&name, c.clone()));
    }
    let songs = crate::services::player::cache();
    let mut apart = vec![trash_dir(), songs.clone()];
    let shelves: Vec<Shelf> = shelves(&home)
        .into_iter()
        .map(|(name, glyph, path)| Shelf {
            name,
            glyph,
            size: size(&path, &[]),
            path,
        })
        .collect();
    apart.extend(shelves.iter().map(|s| s.path.clone()));
    Usage {
        drives,
        trash: size(&trash_dir(), &[]),
        songs: size(&songs, &[]),
        rest: size(&home, &apart),
        shelves,
    }
}

/// Deletes what is in a folder, but not the folder. Links go, not what they lead to.
pub fn clear(folder: &Path) {
    // Never through a link that somebody put in its place.
    if !std::fs::symlink_metadata(folder).is_ok_and(|m| m.is_dir()) {
        return;
    }
    for e in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let p = e.path();
        let r = if e.file_type().is_ok_and(|t| t.is_dir()) {
            std::fs::remove_dir_all(&p)
        } else {
            std::fs::remove_file(&p)
        };
        if let Err(e) = r {
            eprintln!("{}: {e}", p.display());
        }
    }
}

/// Deletes for good what is in the home folder's trash.
pub fn empty_trash() {
    for part in ["files", "info", "expunged"] {
        clear(&trash_dir().join(part));
    }
    let _ = std::fs::remove_file(trash_dir().join("directorysizes"));
}

/// Every picture in the usual places, newest first.
pub fn pictures(home: &Path) -> Vec<Entry> {
    let user = home
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut waiting: Vec<PathBuf> = shelves(home)
        .into_iter()
        .filter(|s| matches!(s.0, "Downloads" | "Pictures"))
        .map(|s| s.2)
        .chain([
            home.join("DCIM"),
            home.join("Download"),
            pictures_dir_in(&user_dirs(), home).join("Screenshots"),
        ])
        .chain(cards(&user))
        .collect();
    let (mut seen, mut out) = (std::collections::HashSet::new(), vec![]);
    while let Some(d) = waiting.pop().filter(|_| out.len() < 5000) {
        if !d.canonicalize().is_ok_and(|r| seen.insert(r)) {
            continue;
        }
        for e in listing(&d, Order::Name, false, "").unwrap_or_default() {
            match e.kind {
                Kind::Folder => waiting.push(e.path),
                Kind::Picture => out.push(e),
                _ => {}
            }
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.at));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pshell-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn copying_never_replaces() {
        let d = place("copy");
        std::fs::create_dir_all(d.join("a/in")).unwrap();
        std::fs::create_dir(d.join("b")).unwrap();
        std::fs::write(d.join("a/one.txt"), "1").unwrap();
        std::fs::write(d.join("a/in/two"), "2").unwrap();
        std::fs::write(d.join("b/one.txt"), "other").unwrap();
        std::os::unix::fs::symlink("nowhere", d.join("a/link")).unwrap();
        transfer(&[d.join("a/one.txt")], &d.join("b"), false).unwrap();
        assert_eq!(
            std::fs::read_to_string(d.join("b/one.txt")).unwrap(),
            "other"
        );
        assert_eq!(
            std::fs::read_to_string(d.join("b/one (2).txt")).unwrap(),
            "1"
        );
        transfer(&[d.join("a")], &d.join("b"), true).unwrap();
        assert!(
            !there(&d.join("a")) && d.join("b/a/in/two").is_file() && there(&d.join("b/a/link"))
        );
        assert!(
            transfer(&[d.join("b")], &d.join("b/a"), true)
                .unwrap_err()
                .contains("inside itself")
        );
        assert!(transfer(&[d.join("gone")], &d, false).is_err());
        assert_eq!(
            std::fs::read_dir(&d).unwrap().count(),
            1,
            "nothing half copied stays"
        );
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn lists_and_names() {
        let d = place("list");
        for (f, n) in [("b.txt", 3), ("A.JPG", 1), (".hidden", 9), ("z.mp3", 2)] {
            std::fs::write(d.join(f), vec![0; n]).unwrap();
        }
        std::fs::create_dir_all(d.join("Zoo/deep")).unwrap();
        std::fs::write(d.join("Zoo/deep/b2.txt"), "").unwrap();
        let names = |o, h, w| {
            listing(&d, o, h, w)
                .unwrap()
                .into_iter()
                .map(|e| e.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(Order::Name, false, ""),
            ["Zoo", "A.JPG", "b.txt", "z.mp3"]
        );
        assert_eq!(
            names(Order::Large, true, ""),
            ["Zoo", ".hidden", "b.txt", "z.mp3", "A.JPG"]
        );
        assert_eq!(names(Order::Name, false, "B .tx"), ["b.txt", "b2.txt"]);
        assert!(listing(&d.join("none"), Order::Name, false, "").is_err());
        assert!(
            !rename(&d.join("b.txt"), "z.mp3")
                && !rename(&d.join("b.txt"), "a/b")
                && rename(&d.join("b.txt"), "c.txt")
        );
        assert!(make(&d, "new") && !make(&d, "new") && !make(&d, ".."));
        assert_eq!(
            (bytes(999), bytes(1500), bytes(123_456_789)),
            ("999 B".into(), "1.5 kB".into(), "123 MB".into())
        );
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[cfg(test)]
mod own_tests {
    use super::own;

    #[test]
    fn the_old_folder_comes_along_with_the_lock() {
        let d = std::env::temp_dir().join(format!("pshell-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("pshellmaterial")).unwrap();
        std::fs::write(d.join("pshellmaterial/lock.json"), "pin").unwrap();
        for _ in 0..2 {
            assert_eq!(own(d.clone()), d.join("pshell"));
        }
        let pin = |of: &str| std::fs::read_to_string(d.join(of).join("lock.json")).unwrap();
        assert_eq!(
            (pin("pshell"), pin("pshellmaterial")),
            ("pin".into(), "pin".into())
        );
        // Somebody new has no old folder, and gets none.
        let new = d.join("new");
        std::fs::create_dir_all(&new).unwrap();
        assert_eq!(own(new.clone()), new.join("pshell"));
        assert!(!new.join("pshellmaterial").exists());
        // What can't be moved is used where it is: never a shell without its lock.
        use std::os::unix::fs::PermissionsExt;
        let shut = d.join("shut");
        std::fs::create_dir_all(shut.join("pshellmaterial")).unwrap();
        let mode = |m| std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(m));
        mode(0o500).unwrap();
        let used = own(shut.clone());
        let moved = shut.join("pshell").exists();
        mode(0o700).unwrap();
        assert!(moved || used == shut.join("pshellmaterial")); // root can always
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[cfg(test)]
#[test]
fn what_takes_up_space() {
    let d = std::env::temp_dir().join(format!("pshell-usage-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("in/deep")).unwrap();
    std::fs::create_dir_all(d.join("away")).unwrap();
    std::fs::write(d.join("in/deep/a"), vec![1; 100_000]).unwrap();
    std::fs::write(d.join("away/b"), vec![1; 300_000]).unwrap();
    std::fs::hard_link(d.join("in/deep/a"), d.join("in/twice")).unwrap();
    std::os::unix::fs::symlink(d.join("away"), d.join("in/link")).unwrap();
    let n = size(&d.join("in"), &[]);
    assert!((100_000..200_000).contains(&n), "{n}");
    let n = size(&d, &[d.join("away")]);
    assert!((100_000..200_000).contains(&n), "{n}");
    // Emptied, with what the link leads to still there.
    clear(&d.join("in"));
    assert_eq!(std::fs::read_dir(d.join("in")).unwrap().count(), 0);
    assert!(d.join("away/b").exists());
    std::os::unix::fs::symlink(d.join("away"), d.join("in2")).unwrap();
    clear(&d.join("in2"));
    assert!(d.join("away/b").exists());
    std::fs::remove_dir_all(d).unwrap();
}
