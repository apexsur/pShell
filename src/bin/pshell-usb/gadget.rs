// SPDX-License-Identifier: AGPL-3.0-or-later
//! The USB gadget in configfs: puts our function in as the last one, and takes it out again. Nothing else in it is
//! changed. All names here are fixed, or come from the kernel's own folders.

use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Our function: FunctionFS, with this name.
pub const FUNCTION: &str = "ffs.pshell";

pub struct Places {
    pub gadgets: PathBuf,
    /// The device controllers.
    pub ports: PathBuf,
    /// Ours, for root only.
    pub run: PathBuf,
}
impl Places {
    pub fn real() -> Places {
        Places {
            gadgets: "/sys/kernel/config/usb_gadget".into(),
            ports: "/sys/class/udc".into(),
            run: "/run/pshell-usb".into(),
        }
    }
    fn note(&self) -> PathBuf {
        self.run.join("state")
    }
    /// How the port is doing, such as "configured": a computer uses it.
    pub fn port_state(&self, port: &str) -> String {
        line(&self.ports.join(port).join("state"))
    }
}

/// The one gadget in use.
#[derive(Clone, Debug, PartialEq)]
pub struct Gadget {
    dir: PathBuf,
    config: PathBuf,
    pub port: String,
}

fn line(p: &Path) -> String {
    fs::read_to_string(p).unwrap_or_default().trim().to_owned()
}
fn folders(p: &Path) -> Vec<PathBuf> {
    let all = fs::read_dir(p).into_iter().flatten().flatten();
    let mut all: Vec<_> = all.map(|e| e.path()).filter(|p| p.is_dir()).collect();
    all.sort();
    all
}

/// The gadget that is in use. More than one, or one with several configurations, is nothing we know how to change.
pub fn find(at: &Places) -> Result<Gadget, &'static str> {
    let mut used: Vec<_> = folders(&at.gadgets)
        .into_iter()
        .filter(|g| !line(&g.join("UDC")).is_empty())
        .collect();
    let dir = match (used.pop(), used.is_empty()) {
        (Some(g), true) => g,
        (None, _) => return Err("USB isn't set up as a gadget on this device."),
        _ => return Err("This device has more than one USB gadget."),
    };
    let mut configs = folders(&dir.join("configs"));
    match (configs.pop(), configs.is_empty()) {
        (Some(config), true) => Ok(Gadget {
            port: line(&dir.join("UDC")),
            dir,
            config,
        }),
        _ => Err("This device's USB gadget is of a kind that can't be changed."),
    }
}

fn bind(dir: &Path, port: &str) -> io::Result<()> {
    fs::write(dir.join("UDC"), format!("{port}\n"))
}
fn unbind(dir: &Path) -> io::Result<()> {
    if line(&dir.join("UDC")).is_empty() {
        return Ok(());
    }
    fs::write(dir.join("UDC"), "\n")
}

impl Gadget {
    /// Makes the function, which isn't part of anything yet. From here on `restore` knows what to undo.
    pub fn make(&self, at: &Places) -> io::Result<()> {
        let name = self.dir.file_name().unwrap_or_default().to_string_lossy();
        fs::create_dir_all(&at.run)?;
        fs::write(at.note(), format!("{name}\n{}\n", self.port))?;
        fs::create_dir(self.dir.join("functions").join(FUNCTION))
    }
    /// Puts it in. The computer sees the device go and come back.
    pub fn add(&self) -> io::Result<()> {
        unbind(&self.dir)?;
        let f = self.dir.join("functions").join(FUNCTION);
        symlink(f, self.config.join(FUNCTION))?;
        bind(&self.dir, &self.port)
    }
}

/// Takes our function out of every gadget and binds the one it was in again. Does nothing where nothing is left
/// over, so it can always be called: at the end, at the start, and by systemd after a crash.
pub fn restore(at: &Places) -> Result<(), String> {
    restore_with(at, 50, || std::thread::sleep(Duration::from_millis(100)))
}
fn restore_with(at: &Places, tries: u32, wait: impl Fn()) -> Result<(), String> {
    let note = fs::read_to_string(at.note()).unwrap_or_default();
    let (name, port) = note.split_once('\n').unwrap_or_default();
    let mut bad = vec![];
    for dir in folders(&at.gadgets) {
        let ours = dir.file_name().is_some_and(|n| n.to_string_lossy() == name);
        let links: Vec<_> = folders(&dir.join("configs"))
            .into_iter()
            .map(|c| c.join(FUNCTION))
            .filter(|l| l.symlink_metadata().is_ok())
            .collect();
        let mut port = if ours { port.trim() } else { "" }.to_owned();
        if !links.is_empty() {
            let now = line(&dir.join("UDC"));
            if !now.is_empty() {
                port = now;
            }
            if let Err(e) = unbind(&dir) {
                bad.push(format!("unbind: {e}"));
            }
            for l in links {
                if let Err(e) = fs::remove_file(&l) {
                    bad.push(format!("unlink: {e}"));
                }
            }
        }
        // The network first, then the rest. A controller that is gone comes back with the cable, and whoever set the
        // gadget up binds it then.
        for i in 0..=tries {
            let gone = port.is_empty() || !at.ports.join(&port).exists();
            if gone || !line(&dir.join("UDC")).is_empty() {
                break;
            }
            match bind(&dir, &port) {
                Err(e) if i == tries => bad.push(format!("bind: {e}")),
                Err(_) => wait(),
                Ok(()) => {}
            }
        }
        let f = dir.join("functions").join(FUNCTION);
        if f.exists()
            && let Err(e) = fs::remove_dir(&f)
        {
            bad.push(format!("remove: {e}"));
        }
    }
    if bad.is_empty() {
        let _ = fs::remove_file(at.note());
        Ok(())
    } else {
        Err(bad.join(", "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Places, PathBuf);
    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.1);
        }
    }
    /// Folders like those of an iPhone 5 with Orchard.
    fn fake(name: &str) -> Fake {
        let d = std::env::temp_dir().join(format!("pshell-gadget-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        let at = Places {
            gadgets: d.join("usb_gadget"),
            ports: d.join("udc"),
            run: d.join("run"),
        };
        let g = at.gadgets.join("orchard-system");
        fs::create_dir_all(at.ports.join("36100000.usb")).unwrap();
        fs::write(at.ports.join("36100000.usb/state"), "configured\n").unwrap();
        for f in ["ncm.usb0", "acm.usb0"] {
            fs::create_dir_all(g.join("functions").join(f)).unwrap();
            fs::create_dir_all(g.join("configs/c.1/strings/0x409")).unwrap();
            symlink(g.join("functions").join(f), g.join("configs/c.1").join(f)).unwrap();
        }
        fs::write(g.join("UDC"), "36100000.usb\n").unwrap();
        fs::write(g.join("idVendor"), "0x05ac\n").unwrap();
        Fake(at, d)
    }
    fn tree(d: &Path) -> Vec<String> {
        let mut out = vec![];
        let mut todo = vec![d.to_owned()];
        while let Some(p) = todo.pop() {
            let m = p.symlink_metadata().unwrap();
            let what = if m.is_symlink() {
                format!("-> {}", fs::read_link(&p).unwrap().display())
            } else if m.is_dir() {
                todo.extend(fs::read_dir(&p).unwrap().map(|e| e.unwrap().path()));
                String::new()
            } else {
                fs::read_to_string(&p).unwrap()
            };
            out.push(format!("{} {what}", p.display()));
        }
        out.sort();
        out
    }
    fn undo(f: &Fake) -> Result<(), String> {
        restore_with(&f.0, 1, || {})
    }

    #[test]
    fn everything_is_as_it_was() {
        let f = fake("round");
        let before = tree(&f.0.gadgets);
        undo(&f).unwrap();
        assert_eq!(tree(&f.0.gadgets), before, "nothing to do");
        let g = find(&f.0).unwrap();
        assert_eq!(g.port, "36100000.usb");
        assert_eq!(f.0.port_state(&g.port), "configured");
        g.make(&f.0).unwrap();
        g.add().unwrap();
        let link = g.config.join(FUNCTION);
        assert_eq!(
            fs::read_link(&link).unwrap(),
            g.dir.join("functions/ffs.pshell")
        );
        assert_eq!(line(&g.dir.join("UDC")), "36100000.usb");
        assert_eq!(tree(&f.0.gadgets).len(), before.len() + 2);
        undo(&f).unwrap();
        assert_eq!(tree(&f.0.gadgets), before);
        assert!(!f.0.note().exists());
    }

    #[test]
    fn a_crash_at_any_moment() {
        let f = fake("crash");
        let before = tree(&f.0.gadgets);
        for step in 0..5 {
            let g = find(&f.0).unwrap();
            g.make(&f.0).unwrap();
            if step > 0 {
                unbind(&g.dir).unwrap();
            }
            if step > 1 {
                symlink(g.dir.join("functions/ffs.pshell"), g.config.join(FUNCTION)).unwrap();
            }
            if step > 2 {
                bind(&g.dir, &g.port).unwrap();
            }
            if step > 3 {
                // While it was being undone.
                unbind(&g.dir).unwrap();
                fs::remove_file(g.config.join(FUNCTION)).unwrap();
                fs::remove_dir(g.dir.join("functions/ffs.pshell")).unwrap();
            }
            undo(&f).unwrap();
            assert_eq!(tree(&f.0.gadgets), before, "{step}");
        }
    }

    #[test]
    fn a_controller_that_went_with_the_cable() {
        let f = fake("gone");
        let g = find(&f.0).unwrap();
        g.make(&f.0).unwrap();
        g.add().unwrap();
        fs::remove_dir_all(f.0.ports.join("36100000.usb")).unwrap();
        undo(&f).unwrap();
        assert_eq!(line(&g.dir.join("UDC")), "");
        assert!(!g.dir.join("functions/ffs.pshell").exists());
    }

    #[test]
    fn only_a_gadget_it_understands() {
        let f = fake("odd");
        let g = f.0.gadgets.join("orchard-system");
        fs::create_dir_all(g.join("configs/c.2")).unwrap();
        assert!(find(&f.0).unwrap_err().contains("can't be changed"));
        fs::remove_dir(g.join("configs/c.2")).unwrap();
        // One that isn't in use is not in the way, and is left alone.
        let other = f.0.gadgets.join("other");
        fs::create_dir_all(&other).unwrap();
        fs::write(other.join("UDC"), "\n").unwrap();
        assert!(find(&f.0).is_ok());
        undo(&f).unwrap();
        assert_eq!(line(&other.join("UDC")), "");
        fs::write(other.join("UDC"), "x.usb\n").unwrap();
        assert!(find(&f.0).unwrap_err().contains("more than one"));
        fs::write(other.join("UDC"), "").unwrap();
        fs::write(g.join("UDC"), "\n").unwrap();
        assert!(find(&f.0).unwrap_err().contains("isn't set up"));
    }
}
