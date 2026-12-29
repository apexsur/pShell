// SPDX-License-Identifier: AGPL-3.0-or-later
//! Accounts on this device.

use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::MetadataExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::null_mut;

#[derive(Clone, Debug, PartialEq)]
pub struct Person {
    pub name: String,
    pub full: String,
    pub me: bool,
}

/// People's accounts: not system ones, and able to log in.
pub fn everyone() -> Vec<Person> {
    read(
        &std::fs::read_to_string("/etc/passwd").unwrap_or_default(),
        crate::users::lock::user().as_deref().unwrap_or(""),
    )
}
fn read(passwd: &str, me: &str) -> Vec<Person> {
    let one = |l: &str| {
        let f: Vec<&str> = l.split(':').collect();
        let [name, _, uid, _, about, _, shell] = f[..] else {
            return None;
        };
        let uid: u32 = uid.parse().ok()?;
        if !(1000..60000).contains(&uid) || shell.ends_with("nologin") || shell.ends_with("false") {
            return None;
        }
        let full = about
            .split(',')
            .next()
            .filter(|f| !f.is_empty())
            .map_or_else(|| name[..1].to_uppercase() + &name[1..], String::from);
        Some(Person {
            name: name.into(),
            full,
            me: name == me,
        })
    };
    let mut all: Vec<Person> = passwd.lines().filter_map(one).collect();
    all.sort_by_key(|p| (!p.me, p.full.to_lowercase()));
    all
}

/// Somebody's picture: the usual file at home, or what the system keeps for its login screens.
pub fn face(p: &Person) -> Option<PathBuf> {
    let own = p.me.then(|| crate::native::storage::home().join(".face"));
    own.into_iter()
        .chain([Path::new("/var/lib/AccountsService/icons").join(&p.name)])
        .find(|f| std::fs::File::open(f).is_ok() && f.is_file())
}
/// Another picture for oneself, or none. The system gets it too, where it keeps them.
pub fn set_face(from: Option<&Path>) -> Result<(), String> {
    let file = crate::native::storage::home().join(".face");
    match from {
        Some(p) => crate::native::pictures::portrait(p, &file)?,
        None => match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err("The picture can't be removed".into());
            }
            _ => {}
        },
    }
    #[cfg(all(target_os = "linux", not(test)))]
    if let Ok(b) = zbus::blocking::Connection::system() {
        // SAFETY: getuid takes nothing and can't fail.
        let me = format!("/org/freedesktop/Accounts/User{}", unsafe {
            libc::getuid()
        });
        let file = from.map(|_| file.to_string_lossy().into_owned());
        let _ = b.call_method(
            Some("org.freedesktop.Accounts"),
            me.as_str(),
            Some("org.freedesktop.Accounts.User"),
            "SetIconFile",
            &(file.unwrap_or_default(),),
        );
    }
    Ok(())
}

/// A program by its name, also where only root's own are.
fn program(name: &str) -> Option<PathBuf> {
    let path = std::env::var("PATH").unwrap_or_default();
    path.split(':')
        .chain(["/usr/sbin", "/sbin", "/usr/bin", "/bin"])
        .filter(|d| d.starts_with('/'))
        .map(|d| Path::new(d).join(name))
        .find(|p| p.is_file())
}

/// Runs a command as root with sudo or doas. The password goes through a pipe or a terminal of its own,
/// never the command line. The command gets `input`, with sudo perhaps after a line that isn't its own.
pub(crate) fn root(password: &str, argv: &[&str], input: &str) -> Result<(), String> {
    let real = |p: &PathBuf| p.metadata().is_ok_and(|m| m.mode() & 0o4000 != 0);
    // Alpine has doas, and may have a script named sudo that only passes everything on to it.
    match program("doas") {
        Some(doas) if !program("sudo").is_some_and(|s| real(&s)) => {
            with_doas(&doas, password, argv, input)
        }
        _ => with_sudo(password, argv, input),
    }
}

fn with_sudo(password: &str, argv: &[&str], input: &str) -> Result<(), String> {
    let mut c = Command::new("sudo")
        .args(["-S", "-k", "-p", "", "--"])
        .args(argv)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "This needs sudo or doas")?;
    if let Some(mut i) = c.stdin.take() {
        let _ = i.write_all(format!("{password}\n{input}").as_bytes());
    }
    let o = c.wait_with_output().map_err(|e| e.to_string())?;
    ended(o.status.success(), &o.stderr)
}

/// What to tell about how it ended.
fn ended(well: bool, errors: &[u8]) -> Result<(), String> {
    if well {
        return Ok(());
    }
    let e = String::from_utf8_lossy(errors);
    if ["incorrect password", "no password", "Authentication fail"]
        .iter()
        .any(|w| e.contains(w))
    {
        return Err("That is not your password".into());
    }
    if e.trim() == "doas: Operation not permitted" {
        return Err("doas doesn't let this account do that".into());
    }
    Err(e.trim().lines().last().unwrap_or("It did not work").into())
}

/// doas takes a password only from a terminal, so it gets one of its own.
fn with_doas(doas: &Path, password: &str, argv: &[&str], input: &str) -> Result<(), String> {
    let (mut ours, mut its) = (-1, -1);
    // SAFETY: both numbers are ours to write, and the rest may be null.
    if unsafe { libc::openpty(&mut ours, &mut its, null_mut(), null_mut(), null_mut()) } != 0 {
        return Err(std::io::Error::last_os_error().to_string());
    }
    // SAFETY: they were just opened, and nothing else closes them.
    let (ours, its) = unsafe { (OwnedFd::from_raw_fd(ours), OwnedFd::from_raw_fd(its)) };
    for f in [&ours, &its] {
        // SAFETY: an open file. Other programs started meanwhile don't need it.
        unsafe { libc::fcntl(f.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    let mut c = Command::new(doas);
    c.arg("--")
        .args(argv)
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let tty = its.as_raw_fd();
    // SAFETY: only calls that are allowed between fork and exec.
    unsafe {
        c.pre_exec(move || {
            if libc::setsid() < 0 || libc::ioctl(tty, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let mut c = c.spawn().map_err(|e| format!("doas: {e}"))?;
    if let Some(mut i) = c.stdin.take() {
        let _ = i.write_all(input.as_bytes());
    }
    let mut errors = c.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut all = vec![];
        if let Some(e) = &mut errors {
            let _ = e.read_to_end(&mut all);
        }
        all
    });
    let mut terminal = std::fs::File::from(ours);
    let (mut said, mut told) = (String::new(), false);
    let status = loop {
        if let Some(s) = c.try_wait().map_err(|e| e.to_string())? {
            break s;
        }
        let mut p = libc::pollfd {
            fd: terminal.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one entry, as said.
        if unsafe { libc::poll(&mut p, 1, 50) } <= 0 {
            continue;
        }
        let mut b = [0; 256];
        match terminal.read(&mut b) {
            Ok(n) if n > 0 && !told => {
                said += &String::from_utf8_lossy(&b[..n]);
                // Not before it asks: what was typed by then is thrown away.
                if said.to_lowercase().contains("password") {
                    told = true;
                    let _ = terminal.write_all(format!("{password}\n").as_bytes());
                }
            }
            Ok(n) if n > 0 => {}
            _ => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    };
    // Until here, or what was typed is lost whenever nobody has the terminal open.
    drop(its);
    ended(status.success(), &errors.join().unwrap_or_default())
}

/// A login name made of a person's name.
pub fn login(full: &str) -> String {
    let plain = |c: char| match c {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' => 'o',
        'ù'..='ü' => 'u',
        c => c,
    };
    full.to_lowercase()
        .chars()
        .map(plain)
        .filter(char::is_ascii_alphanumeric)
        .skip_while(char::is_ascii_digit)
        .take(30)
        .collect()
}

pub fn add(mine: &str, name: &str, full: &str, password: &str) -> Result<(), String> {
    if !name.starts_with(|c: char| c.is_ascii_lowercase())
        || name.len() > 31
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_".contains(&b))
    {
        return Err(
            "Start the login name with a letter; use small letters, digits, - and _".into(),
        );
    }
    if std::fs::read_to_string("/etc/passwd")
        .unwrap_or_default()
        .lines()
        .any(|l| l.split(':').next() == Some(name))
    {
        return Err("That login name is taken".into());
    }
    if password.chars().count() < 4 || password.contains(['\n', '\0']) {
        return Err("Use a password of at least 4 characters".into());
    }
    let full = full.replace([':', ',', '\n', '\0'], " ");
    let shell = ["/bin/bash", "/bin/ash"]
        .into_iter()
        .find(|s| Path::new(s).exists())
        .unwrap_or("/bin/sh");
    let full = full.trim();
    let new: &[&str] = if program("useradd").is_some() {
        &[
            "useradd",
            "--create-home",
            "--shell",
            shell,
            "--comment",
            full,
            name,
        ]
    } else {
        // Alpine's, from BusyBox.
        &["adduser", "-D", "-s", shell, "-g", full, name]
    };
    root(mine, new, "")?;
    // sudo may need no password, and then its first line would reach chpasswd: only the right line may.
    let set =
        r#"while IFS= read -r l; do case $l in "$1":*) printf "%s\n" "$l";; esac; done | chpasswd"#;
    root(
        mine,
        &["sh", "-c", set, "sh", name],
        &format!("{name}:{password}\n"),
    )
    .inspect_err(|_| {
        let _ = root(mine, &gone(name), "");
    })
}

fn gone(name: &str) -> [&str; 3] {
    if program("userdel").is_some() {
        ["userdel", "--remove", name]
    } else {
        ["deluser", "--remove-home", name]
    }
}

/// Deletes the account and its files.
pub fn remove(mine: &str, name: &str) -> Result<(), String> {
    if !everyone().iter().any(|p| p.name == name && !p.me) {
        return Err("That user can't be removed here".into());
    }
    root(mine, &gone(name), "")
}

#[cfg(test)]
#[test]
fn people_not_services() {
    let l = read(
        "root:x:0:0:root:/root:/bin/bash\nbo:x:1001:1001:,,,:/home/bo:/bin/sh\nann:x:1000:1000:Ann Lee,,,:/home/ann:/bin/bash\nwww:x:1002:1:w:/:/usr/sbin/nologin\n",
        "bo",
    );
    assert_eq!(
        l.iter()
            .map(|p| (p.full.as_str(), p.me))
            .collect::<Vec<_>>(),
        [("Bo", true), ("Ann Lee", false)]
    );
    assert_eq!(login("2 Zoë Müller"), "zoemuller");
}

/// With a stand-in for doas, which asks on its terminal as the real one does.
#[cfg(test)]
#[test]
fn doas_asks_on_a_terminal() {
    use std::os::unix::fs::PermissionsExt;
    let d = std::env::temp_dir().join(format!("pshell-doas-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let doas = d.join("doas");
    let script = r#"#!/bin/sh
shift
stty -echo </dev/tty
printf 'doas (me@here) password: ' >/dev/tty
IFS= read -r p </dev/tty
[ "$p" = "se cret" ] || { echo 'doas: Authentication failed' >&2; exit 1; }
exec "$@"
"#;
    std::fs::write(&doas, script).unwrap();
    std::fs::set_permissions(&doas, std::fs::Permissions::from_mode(0o755)).unwrap();
    let out = d.join("out");
    let run = |word: &str, what: &str| {
        let argv = ["sh", "-c", what, "sh", out.to_str().unwrap()];
        with_doas(&doas, word, &argv, "a line\n")
    };
    assert_eq!(run("se cret", "cat > \"$1\""), Ok(()));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), "a line\n");
    assert_eq!(
        run("wrong", "true"),
        Err("That is not your password".into())
    );
    assert_eq!(
        run("se cret", "echo no such thing >&2; false"),
        Err("no such thing".into())
    );
    std::fs::remove_dir_all(d).unwrap();
}
