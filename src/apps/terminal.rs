// SPDX-License-Identifier: AGPL-3.0-or-later
//! The Terminal app's engine, Arara: installing and updating it without root. Up to 26.12.6 it was called
//! Poopterm, and either version works.
//!
//! Every version gets its own folder and `current` points at one of them. So an update only takes effect once
//! the new build has started, and can be undone. Downloads go through `curl`, which every distribution has.

use crate::native::{Item, storage};
use crate::services::about::run;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Where its releases are. GitHub forwards a repository that was renamed, and its number stays the same.
const REPO: &str = "apexsur/arara";
const REPO_ID: u64 = 1_419_241_437;

/// What the launcher and the settings call it, whichever version is there.
pub const ID: &str = "arara";
/// What it was called up to 26.12.6.
pub const OLD: &str = "poopterm";
/// Its names, the newest first, each with its program.
const NAMES: [(&str, &str); 2] = [(ID, "ara"), (OLD, OLD)];

/// The app a name stands for, here and in settings from before the rename.
pub fn id(name: &str) -> &str {
    if name == OLD { ID } else { name }
}
/// The name and the program of the version unpacked in a folder.
fn inside(usr: &Path) -> Option<(&'static str, PathBuf)> {
    NAMES
        .iter()
        .map(|&(name, program)| (name, usr.join("bin").join(program)))
        .find(|(_, program)| program.exists())
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub version: String,
    /// We installed it and can update it.
    pub ours: bool,
    pub before: String,
    pub error: String,
}

fn data() -> PathBuf {
    storage::xdg("XDG_DATA_HOME", ".local/share")
}
/// The versions we installed. The folder keeps its name from before the rename, and so what is in it.
fn root(data: &Path) -> PathBuf {
    storage::own(data.to_owned()).join(OLD)
}
fn parts(v: &str) -> Vec<u32> {
    v.trim_start_matches('v')
        .split('.')
        .filter_map(|p| p.parse().ok())
        .collect()
}
fn is_version(v: &str) -> bool {
    v.split('.').count() == 3
        && v.split('.')
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}
/// The version in what `--version` says. ARA Records Ansible has a program called `ara` as well.
fn said(name: &str, out: &str) -> String {
    if name == ID && out.split_whitespace().next() != Some(ID) {
        return String::new();
    }
    out.split_whitespace()
        .map(|w| w.trim_start_matches('v'))
        .find(|w| is_version(w))
        .unwrap_or_default()
        .to_owned()
}
fn versions(data: &Path) -> Vec<String> {
    let mut all: Vec<String> = std::fs::read_dir(root(data))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| inside(&e.path()).is_some())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| is_version(n))
        .collect();
    all.sort_by_key(|v| parts(v));
    all
}

pub fn state() -> State {
    ours(&data()).unwrap_or_else(|| State {
        version: NAMES
            .iter()
            .map(|&(name, program)| said(name, &run(&[program, "--version"])))
            .find(|v| !v.is_empty())
            .unwrap_or_default(),
        ..State::default()
    })
}
/// The one we installed, if we did.
fn ours(data: &Path) -> Option<State> {
    let current = root(data).join("current");
    inside(&current)?;
    let version = std::fs::read_link(current)
        .map(|l| l.to_string_lossy().into_owned())
        .unwrap_or_default();
    let before = versions(data)
        .into_iter()
        .rfind(|v| parts(v) < parts(&version))
        .unwrap_or_default();
    Some(State {
        version,
        ours: true,
        before,
        error: String::new(),
    })
}

impl State {
    pub fn view(&self, body: &mut Vec<Item>, kind: u16, busy: bool) {
        body.push(Item::Head("Arara".into()));
        let sub = match (self.version.as_str(), self.ours) {
            ("", _) => "Not installed".to_owned(),
            (v, true) => format!("Version {v}"),
            (v, false) => format!("Version {v}, from your system's packages"),
        };
        body.push(Item::info("terminal", "Terminal app", sub));
        if busy {
            return;
        }
        if self.ours || self.version.is_empty() {
            body.push(Item::row(
                "download",
                if self.version.is_empty() {
                    "Install"
                } else {
                    "Look for an update"
                },
                "From its releases on GitHub",
                (kind, 0),
            ));
        }
        if !self.before.is_empty() {
            body.push(Item::row(
                "replay",
                format!("Go back to {}", self.before),
                "",
                (kind, 1),
            ));
        }
    }
}

fn curl(args: &[&str]) -> Result<String, String> {
    let o = Command::new("curl")
        .args([
            "-fsSL",
            "--proto",
            "=https",
            "--max-time",
            "600",
            "-A",
            "updater",
        ])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|_| "This needs curl")?;
    if o.status.success() {
        Ok(String::from_utf8_lossy(&o.stdout).into_owned())
    } else {
        Err("Couldn't reach GitHub".into())
    }
}

/// Whether the system's C library is musl: a program built for glibc can't start there.
fn musl() -> bool {
    std::fs::read_dir("/lib")
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| e.file_name().to_string_lossy().starts_with("ld-musl-"))
}

/// Where the repository is now. Someone else's under the old name has another number.
fn place(answer: &Value) -> Result<&str, String> {
    answer["full_name"]
        .as_str()
        .filter(|_| answer["id"].as_u64() == Some(REPO_ID))
        .ok_or_else(|| "Arara's releases have moved. A newer pShell may know where".into())
}

/// The newest release with a package for this processor: not every release has one for each.
fn newest<'a>(list: &'a Value, arch: &str) -> Option<(&'a str, &'a Value)> {
    let end = format!("_{arch}.deb");
    list.as_array()?
        .iter()
        .filter(|r| r["draft"].as_bool() != Some(true) && r["prerelease"].as_bool() != Some(true))
        .find_map(|r| {
            let version = r["tag_name"].as_str()?.strip_prefix('v')?;
            let asset = r["assets"]
                .as_array()?
                .iter()
                .find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(&end)))?;
            is_version(version).then_some((version, asset))
        })
}

/// The checksum and the address of a package.
fn download<'a>(asset: &'a Value, repo: &str) -> Result<(&'a str, &'a str), String> {
    let digest = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .ok_or("The release has no checksum, so it was not installed")?;
    let url = asset["browser_download_url"]
        .as_str()
        .filter(|u| u.starts_with(&format!("https://github.com/{repo}/")))
        .ok_or("The release has an unexpected address")?;
    Ok((digest, url))
}

/// Gets the newest version, unless it is there already.
pub fn install() -> Result<(), String> {
    if musl() {
        return Err(
            "Arara's downloads are for systems with glibc, and this one has musl (Alpine, postmarketOS). \
             Install the package from the pShell release instead: sudo apk add --allow-untrusted ./arara-*.apk"
                .into(),
        );
    }
    let arch = match std::env::consts::ARCH {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "arm" => "armhf",
        a => a,
    };
    let ask = |path: &str| -> Result<Value, String> {
        serde_json::from_str(&curl(&[&format!("https://api.github.com/repos/{path}")])?)
            .map_err(|_| "GitHub answered something unexpected".into())
    };
    let about = ask(REPO)?;
    let repo = place(&about)?;
    let list = ask(&format!("{repo}/releases?per_page=20"))?;
    let (new, asset) = newest(&list, arch).ok_or(format!(
        "Arara has no release for this processor ({arch}) yet. A package from your system works too"
    ))?;
    let data = data();
    if ours(&data).is_some_and(|now| parts(&now.version) >= parts(new)) {
        return Err("This is the newest version".into());
    }
    let (want, url) = download(asset, repo)?;

    let tmp = root(&data).join(".new");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).map_err(|e| e.to_string())?;
    let done = (|| {
        let deb = tmp.join("terminal.deb").to_string_lossy().into_owned();
        curl(&["-o", &deb, url])?;
        if run(&["sha256sum", &deb]).split_whitespace().next() != Some(want) {
            return Err("The download does not match its checksum".into());
        }
        unpack(Path::new(&deb), &tmp.join("deb"))?;
        let got = inside(&tmp.join("deb/usr"))
            .map(|(name, program)| said(name, &run(&[&program.to_string_lossy(), "--version"])))
            .unwrap_or_default();
        if got != new {
            return Err(format!(
                "The new version did not start: it said {}",
                if got.is_empty() { "nothing" } else { &got }
            ));
        }
        let to = root(&data).join(new);
        let _ = std::fs::remove_dir_all(&to);
        std::fs::rename(tmp.join("deb/usr"), to).map_err(|e| e.to_string())?;
        switch(&data, new).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    done
}

/// Unpacks a Debian package's files: with dpkg-deb where there is one, otherwise by reading its ar
/// archive here and handing the files' tarball to tar, which every system has.
fn unpack(deb: &Path, out: &Path) -> Result<(), String> {
    let ok = |c: &mut Command| c.status().is_ok_and(|s| s.success());
    if ok(Command::new("dpkg-deb")
        .arg("-x")
        .arg(deb)
        .arg(out)
        .stderr(Stdio::null()))
    {
        return Ok(());
    }
    let bad = || "The package couldn't be opened".to_string();
    let data = std::fs::read(deb).map_err(|e| e.to_string())?;
    let mut at = 8;
    if !data.starts_with(b"!<arch>\n") {
        return Err(bad());
    }
    while at + 60 <= data.len() {
        let head = &data[at..at + 60];
        let name = String::from_utf8_lossy(&head[..16])
            .trim()
            .trim_end_matches('/')
            .to_owned();
        let size: usize = String::from_utf8_lossy(&head[48..58])
            .trim()
            .parse()
            .map_err(|_| bad())?;
        let body = data.get(at + 60..at + 60 + size).ok_or_else(bad)?;
        if name.starts_with("data.tar") {
            let tar = out.with_file_name(&name);
            std::fs::write(&tar, body).map_err(|e| e.to_string())?;
            std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
            let done = ok(Command::new("tar").arg("-xf").arg(&tar).arg("-C").arg(out));
            let _ = std::fs::remove_file(&tar);
            return if done { Ok(()) } else { Err(bad()) };
        }
        at += 60 + size + size % 2;
    }
    Err(bad())
}

pub fn rollback() -> Result<(), String> {
    let v = state().before;
    if v.is_empty() {
        Err("There is no older version".into())
    } else {
        switch(&data(), &v).map_err(|e| e.to_string())
    }
}

fn switch(data: &Path, v: &str) -> std::io::Result<()> {
    let root = root(data);
    let new = root.join("current.new");
    let _ = std::fs::remove_file(&new);
    std::os::unix::fs::symlink(v, &new)?;
    std::fs::rename(new, root.join("current"))?; // at once: the launcher never points at nothing
    let all = versions(data);
    for old in &all[..all.len().saturating_sub(2)] {
        if old != v {
            std::fs::remove_dir_all(root.join(old))?;
        }
    }
    let here = root.join("current");
    let (name, program) = inside(&here).ok_or(std::io::ErrorKind::NotFound)?;
    let text = std::fs::read_to_string(here.join(format!("share/applications/{name}.desktop")))?;
    let line = |l: &str| match l.split_once('=') {
        Some((k @ ("Exec" | "TryExec"), c)) => {
            let rest = c
                .split_once(' ')
                .map(|r| format!(" {}", r.1))
                .unwrap_or_default();
            format!("{k}={}{rest}", program.display())
        }
        Some(("Icon", _)) => format!(
            "Icon={}",
            here.join(format!("share/icons/hicolor/512x512/apps/{name}.png"))
                .display()
        ),
        _ => l.to_owned(),
    };
    // Where that was while the shell was called pShellMaterial.
    let before = data.join("pshellmaterial/poopterm/current");
    let entry = |name: &str| data.join(format!("applications/{name}.desktop"));
    crate::native::write(
        &entry(name),
        (text.lines().map(line).collect::<Vec<_>>().join("\n") + "\n").as_bytes(),
    )?;
    // The entry we made for a version with the other name starts nothing now.
    for (other, _) in NAMES.iter().filter(|n| n.0 != name) {
        let old = entry(other);
        let ours = |t: String| {
            [&here, &before]
                .iter()
                .any(|h| t.contains(&*h.to_string_lossy()))
        };
        if std::fs::read_to_string(&old).is_ok_and(ours) {
            std::fs::remove_file(old)?;
        }
    }
    Ok(())
}

/// The settings the Terminal app runs with. The user's own Arara settings are left alone.
pub fn config(state: &Path) -> PathBuf {
    state.join("terminal.toml")
}
pub fn configure(
    cfg: &crate::config::Config,
    t: &crate::draw::theme::Theme,
) -> std::io::Result<()> {
    let mut out = String::from("# Written by the shell. Change these in Settings > Terminal.\n");
    if cfg.on("termColors") {
        out += "theme = \"custom\"\n";
        for (k, c) in colours(t) {
            out += &format!("{k} = \"#{c:06x}\"\n");
        }
    }
    out += &format!(
        "font_size = {}\npadding = 6\ntouch_ui = \"on\"\nrestore_sessions = false\n",
        cfg.num("termSize")
    );
    for k in [
        "show_tabs",
        "show_new_tab_button",
        "show_settings_button",
        "show_bottom_bar",
    ] {
        out += &format!("{k} = false\n");
    }
    // What a phone has no use for, or the shell does itself. A key that doesn't exist turns a shortcut off.
    for k in [
        "new_tab",
        "close_tab",
        "next_tab",
        "previous_tab",
        "command_palette",
        "cycle_theme",
        "quick_select",
        "split_right",
        "split_down",
        "focus_pane_left",
        "focus_pane_right",
        "focus_pane_up",
        "focus_pane_down",
        "next_pane",
        "previous_pane",
    ] {
        out += &format!("shortcut_{k} = \"none\"\n");
    }
    let file = config(cfg.dir());
    if std::fs::read_to_string(&file).is_ok_and(|t| t == out) {
        Ok(())
    } else {
        crate::native::write(&file, out.as_bytes())
    }
}

/// The shell's colours for a terminal: familiar hues that lean towards the accent.
fn colours(t: &crate::draw::theme::Theme) -> Vec<(String, u32)> {
    let mut out: Vec<(String, u32)> = [
        ("foreground", t.text),
        ("background", t.surface),
        ("border", t.outline),
    ]
    .into_iter()
    .map(|(k, c)| (k.to_owned(), c))
    .collect();
    let accent = crate::draw::theme::hue(t.primary);
    for (bright, tone) in [
        (0, if t.dark { 78.0 } else { 42.0 }),
        (8, if t.dark { 88.0 } else { 35.0 }),
    ] {
        for (i, h) in [25.0, 145.0, 90.0, 265.0, 330.0, 200.0]
            .into_iter()
            .enumerate()
        {
            let d = (accent - h + 540.0).rem_euclid(360.0) - 180.0;
            out.push((
                format!("color{}", bright + 1 + i),
                crate::draw::theme::colour(
                    (h + (d * 0.25).clamp(-12.0, 12.0)).rem_euclid(360.0),
                    48.0,
                    tone,
                ),
            ));
        }
    }
    out.extend(
        [
            (0, if t.dark { t.container_highest } else { t.text }),
            (7, t.text_dim),
            (8, t.outline),
            (15, t.text),
        ]
        .map(|(i, c)| (format!("color{i}"), c)),
    );
    out
}

#[cfg(test)]
#[test]
fn versions_compare_as_numbers() {
    assert!(
        parts("v0.10.2") > parts("0.9.9")
            && is_version("1.2.3")
            && !is_version("1.2")
            && !is_version("1.2.x")
    );
}

#[test]
fn only_arara_may_be_called_ara() {
    assert_eq!(said(ID, "arara 26.12.7"), "26.12.7");
    assert_eq!(said(OLD, "poopterm 26.12.6"), "26.12.6");
    // ARA Records Ansible, which has a program of that name as well.
    assert_eq!(said(ID, "ara 1.7.3"), "");
    assert_eq!(said(ID, ""), "");
}

#[test]
fn a_renamed_repository_is_followed() {
    let answer = |id: u64| serde_json::json!({"id": id, "full_name": "someone/something"});
    assert_eq!(place(&answer(REPO_ID)).unwrap(), "someone/something");
    // Whoever takes the old name has another repository.
    assert!(place(&answer(1)).is_err());
    assert!(place(&serde_json::json!({"message": "Not Found"})).is_err());
}

#[cfg(test)]
fn release(tag: &str, files: &[&str]) -> serde_json::Value {
    let assets: Vec<_> = files
        .iter()
        .map(|f| {
            serde_json::json!({"name": f, "digest": "sha256:ab",
                "browser_download_url": format!("https://github.com/apexsur/arara/releases/download/{tag}/{f}")})
        })
        .collect();
    serde_json::json!({"tag_name": tag, "draft": false, "prerelease": false, "assets": assets})
}

#[test]
fn the_newest_release_for_the_processor_is_found_under_either_name() {
    let mut early = release("v26.12.9", &["arara_26.12.9-1_arm64.deb"]);
    early["prerelease"] = true.into();
    let list = serde_json::json!([
        early,
        release("v26.12.8", &["arara_26.12.8-1_amd64.deb"]),
        release(
            "v26.12.7",
            &["poopterm_26.12.7-1_all.deb", "arara_26.12.7-1_arm64.deb"]
        ),
        release(
            "v26.12.6",
            &[
                "poopterm_26.12.6-1_arm64.deb",
                "poopterm_26.12.6-1_armhf.deb"
            ]
        ),
    ]);
    let found = |arch| newest(&list, arch).map(|(v, a)| (v, a["name"].as_str().unwrap()));
    assert_eq!(
        found("arm64"),
        Some(("26.12.7", "arara_26.12.7-1_arm64.deb"))
    );
    assert_eq!(
        found("armhf"),
        Some(("26.12.6", "poopterm_26.12.6-1_armhf.deb"))
    );
    assert_eq!(found("riscv64"), None);
}

#[test]
fn downloads_come_from_the_repository_with_a_checksum() {
    let mut r = release("v26.12.7", &["arara_26.12.7-1_arm64.deb"]);
    let asset = &mut r["assets"][0];
    let url =
        "https://github.com/apexsur/arara/releases/download/v26.12.7/arara_26.12.7-1_arm64.deb";
    assert_eq!(download(asset, "apexsur/arara"), Ok(("ab", url)));
    assert!(download(asset, "apexsur/ara").is_err());
    asset["digest"] = serde_json::Value::Null;
    assert!(download(asset, "apexsur/arara").is_err());
}

#[test]
fn the_app_changes_its_name_with_the_version() {
    let data = std::env::temp_dir().join(format!("pshell-term-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    let apps = data.join("applications");
    std::fs::create_dir_all(&apps).unwrap();
    for (v, name, program) in [
        ("26.12.5", OLD, OLD),
        ("26.12.6", OLD, OLD),
        ("26.12.7", ID, "ara"),
    ] {
        let usr = root(&data).join(v);
        std::fs::create_dir_all(usr.join("bin")).unwrap();
        std::fs::create_dir_all(usr.join("share/applications")).unwrap();
        std::fs::write(usr.join("bin").join(program), "").unwrap();
        std::fs::write(
            usr.join(format!("share/applications/{name}.desktop")),
            format!("[Desktop Entry]\nTryExec=/usr/bin/{program}\nExec=/usr/bin/{program} -x\nIcon={name}\n"),
        )
        .unwrap();
    }
    let entry = |name: &str| std::fs::read_to_string(apps.join(format!("{name}.desktop"))).ok();
    let here = root(&data).join("current").display().to_string();
    let made = |name: &str, program: &str| {
        Some(format!(
            "[Desktop Entry]\nTryExec={here}/bin/{program}\nExec={here}/bin/{program} -x\n\
             Icon={here}/share/icons/hicolor/512x512/apps/{name}.png\n"
        ))
    };

    switch(&data, "26.12.6").unwrap();
    assert_eq!((entry(OLD), entry(ID)), (made(OLD, OLD), None));
    switch(&data, "26.12.7").unwrap();
    assert_eq!((entry(OLD), entry(ID)), (None, made(ID, "ara")));
    let s = ours(&data).unwrap();
    assert_eq!(
        (s.version.as_str(), s.before.as_str(), s.ours),
        ("26.12.7", "26.12.6", true)
    );
    switch(&data, &s.before).unwrap();
    assert_eq!((entry(OLD), entry(ID)), (made(OLD, OLD), None));

    // One from while the shell was called pShellMaterial goes as well.
    let old = data.join("pshellmaterial/poopterm/current/bin/poopterm");
    std::fs::write(
        apps.join("poopterm.desktop"),
        format!("Exec={}", old.display()),
    )
    .unwrap();
    switch(&data, "26.12.7").unwrap();
    assert_eq!((entry(OLD), entry(ID)), (None, made(ID, "ara")));

    // An entry someone else made stays.
    std::fs::write(apps.join("poopterm.desktop"), "mine").unwrap();
    switch(&data, "26.12.7").unwrap();
    assert_eq!(
        (entry(OLD).as_deref(), entry(ID)),
        (Some("mine"), made(ID, "ara"))
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn packages_open_without_dpkg() {
    let dir = std::env::temp_dir().join(format!("pshell-deb-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("tree/usr/bin")).unwrap();
    std::fs::write(dir.join("tree/usr/bin/poopterm"), "hi").unwrap();
    let tar = dir.join("data.tar");
    assert!(
        Command::new("tar")
            .arg("-cf")
            .arg(&tar)
            .arg("-C")
            .arg(dir.join("tree"))
            .arg("usr")
            .status()
            .unwrap()
            .success()
    );
    let tar = std::fs::read(&tar).unwrap();
    let member = |name: &str, body: &[u8]| {
        let mut m = format!(
            "{:<16}{:<12}{:<6}{:<6}{:<8}{:<10}`\n",
            name,
            0,
            0,
            0,
            100644,
            body.len()
        )
        .into_bytes();
        m.extend_from_slice(body);
        if body.len() % 2 == 1 {
            m.push(b'\n');
        }
        m
    };
    let mut deb = b"!<arch>\n".to_vec();
    deb.extend(member("debian-binary", b"2.0\n"));
    deb.extend(member("control.tar", b"x"));
    deb.extend(member("data.tar", &tar));
    std::fs::write(dir.join("p.deb"), deb).unwrap();
    unpack(&dir.join("p.deb"), &dir.join("out")).unwrap();
    assert_eq!(
        std::fs::read_to_string(dir.join("out/usr/bin/poopterm")).unwrap(),
        "hi"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
