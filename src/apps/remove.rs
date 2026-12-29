// SPDX-License-Identifier: AGPL-3.0-or-later
//! Removing programs: finds out what an app came with, and has that taken away.

use super::App;
use crate::users::people::root;
use std::path::Path;
use std::process::{Command, Stdio};

/// What an app came with.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// A package of the system, and the command that removes it as root.
    Package(String, Vec<String>),
    /// Its id, and whether it is only this user's.
    Flatpak(String, bool),
    /// An entry the user has made or been given: only that goes, into the trash.
    Entry,
}

impl Source {
    /// Whether it needs the user's password.
    pub fn asks(&self) -> bool {
        matches!(self, Source::Package(..))
    }
}

/// What a package manager prints, when it knows.
fn told(argv: &[&str], file: &str) -> Option<String> {
    let o = Command::new(argv[0])
        .args(&argv[1..])
        .arg(file)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let t = String::from_utf8_lossy(&o.stdout).trim().to_owned();
    (o.status.success() && !t.is_empty()).then_some(t)
}

/// "foot: /usr/share/applications/foot.desktop", where several packages are told apart by commas.
fn of_dpkg(t: &str) -> Option<&str> {
    let (names, _) = t.lines().next()?.split_once(": /")?;
    (!names.contains(',') && !names.contains(' ')).then_some(names)
}
/// "/usr/share/applications/foot.desktop is owned by foot-1.16.2-r1"
fn of_apk(t: &str) -> Option<&str> {
    let all = t.lines().next()?.rsplit(' ').next()?;
    let (rest, build) = all.rsplit_once('-')?;
    if !build.starts_with('r') {
        return None;
    }
    rest.rsplit_once('-').map(|p| p.0)
}

/// The name of a package as every package manager allows it, so that it can't be taken for an option.
fn sound(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+-._:@".contains(c))
}

/// Where an app came from. This asks the package manager, which may take a moment.
pub fn source(a: &App) -> Result<Source, String> {
    let file = a.file.to_string_lossy();
    if a.file.as_os_str().is_empty() {
        return Err("It is a part of the shell, so it can only be hidden".into());
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let mine = !home.is_empty() && Path::new(&*file).starts_with(&home);
    if file.contains("/flatpak/exports/share/") {
        let id = a.file.file_stem().unwrap_or_default().to_string_lossy();
        return sound(&id)
            .then(|| Source::Flatpak(id.into_owned(), mine))
            .ok_or("Its name is not one of Flatpak's".into());
    }
    if mine {
        return Ok(Source::Entry);
    }
    let found = |name: &str, argv: &[&str]| {
        let mut argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
        argv.push(name.into());
        sound(name).then(|| Source::Package(name.to_owned(), argv))
    };
    let s = told(&["pacman", "-Qqo"], &file)
        .and_then(|t| found(t.lines().next()?, &["pacman", "-R", "--noconfirm"]))
        .or_else(|| {
            told(&["dpkg", "-S"], &file)
                .and_then(|t| found(of_dpkg(&t)?, &["apt-get", "remove", "--yes"]))
        })
        .or_else(|| {
            told(&["apk", "info", "--who-owns"], &file)
                .and_then(|t| found(of_apk(&t)?, &["apk", "del"]))
        })
        .or_else(|| {
            told(&["rpm", "-qf", "--qf", "%{NAME}\n"], &file)
                .and_then(|t| found(t.lines().next()?, &["dnf", "remove", "--assumeyes"]))
        });
    match s {
        Some(Source::Package(n, _)) if n.starts_with("pshell") => {
            Err("It is a part of the shell, so it can only be hidden".into())
        }
        Some(s) => Ok(s),
        None => Err("No package manager knows it, so it can only be hidden".into()),
    }
}

/// Takes it away. The password is the user's own, and only for packages.
pub fn remove(a: &App, from: &Source, password: &str) -> Result<(), String> {
    match from {
        Source::Package(name, argv) => {
            let argv: Vec<&str> = argv.iter().map(String::as_str).collect();
            root(password, &argv, "")?;
            // apk is content when something else still needs it, and leaves it there.
            if argv[0] == "apk" && told(&["apk", "info", "-e"], name).is_some() {
                return Err("Another package needs it, so it can only be hidden".into());
            }
            Ok(())
        }
        Source::Flatpak(id, mine) => {
            let whose = if *mine { "--user" } else { "--system" };
            let o = Command::new("flatpak")
                .args(["uninstall", whose, "--noninteractive", id])
                .env("LC_ALL", "C.UTF-8")
                .stdin(Stdio::null())
                .output()
                .map_err(|e| e.to_string())?;
            let e = String::from_utf8_lossy(&o.stderr);
            o.status.success().then_some(()).ok_or_else(|| {
                e.trim()
                    .lines()
                    .last()
                    .unwrap_or("It did not work")
                    .to_owned()
            })
        }
        Source::Entry => crate::native::storage::trash(&a.file).map_err(|e| e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_packages() {
        assert_eq!(
            of_dpkg("foot: /usr/share/applications/foot.desktop"),
            Some("foot")
        );
        assert_eq!(of_dpkg("libx:armhf: /usr/a.desktop"), Some("libx:armhf"));
        assert_eq!(of_dpkg("a, b: /usr/share/applications/x.desktop"), None);
        assert_eq!(of_dpkg("diversion by x from: /a"), None);
        let apk = "/usr/share/applications/foot.desktop is owned by foot-extra-1.16.2-r1";
        assert_eq!(of_apk(apk), Some("foot-extra"));
        assert_eq!(of_apk("ERROR: could not find"), None);
        assert!(sound("org.gnome.Maps") && sound("gtk+3.0") && sound("libx:armhf"));
        assert!(!sound("--root") && !sound("a b") && !sound("") && !sound("a;b"));
    }

    #[test]
    fn what_may_go() {
        let at = |f: &str| App {
            id: "x".into(),
            file: f.into(),
            ..App::default()
        };
        assert!(source(&at("")).is_err());
        let home = std::env::var("HOME").unwrap();
        let entry = format!("{home}/.local/share/applications/x.desktop");
        assert_eq!(source(&at(&entry)), Ok(Source::Entry));
        let f = "/var/lib/flatpak/exports/share/applications/org.x.Y.desktop";
        assert_eq!(source(&at(f)), Ok(Source::Flatpak("org.x.Y".into(), false)));
        let f = format!("{home}/.local/share/flatpak/exports/share/applications/org.x.Y.desktop");
        assert_eq!(source(&at(&f)), Ok(Source::Flatpak("org.x.Y".into(), true)));
        assert!(source(&at("/nonexistent/share/applications/x.desktop")).is_err());
    }
}
