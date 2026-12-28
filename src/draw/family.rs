// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pictures in our style for programs that come from elsewhere, so that a home screen looks like one thing. They show
//! what a program is for, in a colour people know it by, and never its logo. Which programs are worth a line here
//! was looked up in the list of names of the Papirus icon theme; all artwork is our own.

use crate::apps::App;

/// The picture and its tile's colour, if it isn't the usual one.
pub type Wears = (&'static str, Option<u32>);

/// The last part of a program's name, in small letters: "org.gnome.Epiphany" is "epiphany".
const KNOWN: &[(&str, &[(&str, u32)])] = &[
    (
        "browser",
        &[
            ("firefox", 0xe8590c),
            ("firefox-esr", 0xe8590c),
            ("librewolf", 0x1c7ed6),
            ("waterfox", 0x1098ad),
            ("chromium", 0x3b7ddd),
            ("chromium-browser", 0x3b7ddd),
            ("google-chrome", 0x2f9e44),
            ("chrome", 0x2f9e44),
            ("brave-browser", 0xd9480f),
            ("brave", 0xd9480f),
            ("vivaldi-stable", 0xc92a2a),
            ("vivaldi", 0xc92a2a),
            ("opera", 0xe03131),
            ("microsoft-edge", 0x0c8599),
            ("epiphany", 0x1971c2),
            ("falkon", 0x4263eb),
            ("angelfish", 0x0b7285),
            ("torbrowser", 0x7048e8),
            ("tor-browser", 0x7048e8),
            ("qutebrowser", 0x1864ab),
            ("midori", 0x2b8a3e),
            ("zen", 0x495057),
        ],
    ),
    (
        "mail",
        &[
            ("thunderbird", 0x1864ab),
            ("thunderbird-esr", 0x1864ab),
            ("betterbird", 0x5f3dc4),
            ("geary", 0xd9480f),
            ("evolution", 0x364fc7),
            ("kmail2", 0x1c7ed6),
            ("claws-mail", 0x5c940d),
            ("mailspring", 0x0b7285),
            ("sylpheed", 0x0ca678),
        ],
    ),
    (
        "video",
        &[
            ("vlc", 0xe8590c),
            ("mpv", 0x6741d9),
            ("celluloid", 0x1971c2),
            ("totem", 0x495057),
            ("showtime", 0x343a40),
            ("clapper", 0x1c7ed6),
            ("haruna", 0xc2255c),
            ("dragonplayer", 0xc92a2a),
            ("kdenlive", 0x1864ab),
            ("shotcut", 0x0b7285),
            ("openshot-qt", 0x1971c2),
            ("obs", 0x343a40),
            ("studio", 0x343a40),
            ("freetube", 0xe03131),
        ],
    ),
    (
        "writer",
        &[
            ("libreoffice-writer", 0x1971c2),
            ("libreoffice.writer", 0x1971c2),
            ("libreoffice-startcenter", 0x2b8a3e),
            ("abiword", 0x364fc7),
            ("okular", 0x1098ad),
            ("evince", 0xc92a2a),
            ("papers", 0xc92a2a),
            ("zathura", 0x495057),
            ("desktopeditors", 0xd9480f),
            ("onlyoffice-desktopeditors", 0xd9480f),
        ],
    ),
    (
        "sheet",
        &[
            ("libreoffice-calc", 0x2b8a3e),
            ("libreoffice.calc", 0x2b8a3e),
            ("gnumeric", 0x5c940d),
        ],
    ),
    (
        "slides",
        &[
            ("libreoffice-impress", 0xd9480f),
            ("libreoffice.impress", 0xd9480f),
        ],
    ),
    (
        "store",
        &[
            ("software", 0x1c7ed6),
            ("discover", 0x4263eb),
            ("plasma-discover", 0x4263eb),
            ("bazaar", 0x7048e8),
            ("synaptic", 0x5f3dc4),
            ("pamac-manager", 0x2b8a3e),
            ("warehouse", 0xe67700),
        ],
    ),
    (
        "games",
        &[
            ("steam", 0x1b2838),
            ("lutris", 0xe67700),
            ("heroic", 0x364fc7),
            ("heroicgameslauncher", 0x364fc7),
            ("bottles", 0x1971c2),
            ("retroarch", 0x343a40),
            ("ppsspp", 0x1864ab),
            ("prismlauncher", 0x2b8a3e),
            ("games", 0x9c36b5),
            ("highscore", 0x9c36b5),
        ],
    ),
    (
        "paint",
        &[
            ("gimp", 0x5c5346),
            ("krita", 0xc2255c),
            ("inkscape", 0x343a40),
            ("libreoffice-draw", 0xe67700),
            ("libreoffice.draw", 0xe67700),
            ("mypaint", 0x1971c2),
            ("pinta", 0x2b8a3e),
            ("kolourpaint", 0x1098ad),
            ("drawing", 0xd9480f),
            ("darktable", 0x495057),
            ("rawtherapee", 0x2b8a3e),
            ("blender", 0xe8590c),
        ],
    ),
    (
        "code",
        &[
            ("code", 0x1971c2),
            ("vscode", 0x1971c2),
            ("code-oss", 0x1971c2),
            ("codium", 0x1c7ed6),
            ("vscodium", 0x1c7ed6),
            ("builder", 0x364fc7),
            ("kdevelop", 0x1864ab),
            ("geany", 0xe67700),
            ("emacs", 0x7048e8),
            ("vim", 0x2b8a3e),
            ("nvim", 0x2b8a3e),
            ("sublime_text", 0x495057),
            ("dev.zed.zed", 0x1864ab),
            ("zed", 0x1864ab),
            ("jetbrains-idea-ce", 0xc2255c),
            ("pycharm-community", 0x2b8a3e),
            ("android-studio", 0x2f9e44),
            ("godot", 0x1c7ed6),
            ("arduino-ide", 0x0b7285),
        ],
    ),
    (
        "books",
        &[
            ("calibre-gui", 0x7f4f24),
            ("foliate", 0x2b8a3e),
            ("fbreader", 0xc92a2a),
            ("koreader", 0x495057),
            ("arianna", 0x9c36b5),
            ("komikku", 0xd9480f),
            ("books", 0xe67700),
        ],
    ),
    (
        "key",
        &[
            ("keepassxc", 0x2b8a3e),
            ("keepass2", 0x1971c2),
            ("bitwarden", 0x1864ab),
            ("secrets", 0x364fc7),
            ("passwordsafe", 0x364fc7),
            ("seahorse", 0xe67700),
            ("1password", 0x1c7ed6),
            ("authenticator", 0x5f3dc4),
        ],
    ),
    (
        "maps",
        &[
            ("maps", 0x2f9e44),
            ("puremaps", 0x1971c2),
            ("organicmaps", 0x2b8a3e),
            ("marble", 0x1864ab),
            ("googleearth-pro", 0x343a40),
        ],
    ),
    (
        "download",
        &[
            ("transmission-gtk", 0xc92a2a),
            ("transmission-qt", 0xc92a2a),
            ("qbittorrent", 0x1971c2),
            ("fragments", 0x1c7ed6),
            ("deluge", 0x364fc7),
            ("ktorrent", 0x1864ab),
            ("filezilla", 0xc92a2a),
            ("parabolic", 0x7048e8),
            ("kget", 0x2b8a3e),
        ],
    ),
    (
        "messages",
        &[
            ("telegram", 0x1c7ed6),
            ("desktop", 0x1c7ed6),
            ("telegramdesktop", 0x1c7ed6),
            ("signal-desktop", 0x364fc7),
            ("signal", 0x364fc7),
            ("discord", 0x5865f2),
            ("vesktop", 0x5865f2),
            ("element", 0x0ca678),
            ("element-desktop", 0x0ca678),
            ("fractal", 0x1971c2),
            ("nheko", 0x495057),
            ("slack", 0x862e9c),
            ("dino", 0xe67700),
            ("gajim", 0x2b8a3e),
            ("hexchat", 0x5c940d),
            ("polari", 0x5f3dc4),
            ("chatty", 0x2f9e44),
            ("whatsapp", 0x2b8a3e),
            ("pidgin", 0x862e9c),
        ],
    ),
    (
        "music",
        &[
            ("spotify", 0x2b8a3e),
            ("rhythmbox", 0xe67700),
            ("lollypop", 0xc2255c),
            ("elisa", 0x1971c2),
            ("amberol", 0x5f3dc4),
            ("strawberry", 0xc92a2a),
            ("clementine", 0xe8590c),
            ("audacious", 0x1864ab),
            ("music", 0xd9480f),
            ("decibels", 0x9c36b5),
        ],
    ),
];

/// Those that do what one of our own apps does wear the same picture in a quieter colour.
const ALIKE: &[(&str, u32, &[&str])] = &[
    (
        "files",
        0x5c6b7a,
        &[
            "nautilus",
            "dolphin",
            "thunar",
            "nemo",
            "pcmanfm",
            "pcmanfm-qt",
            "caja",
            "portfolio",
        ],
    ),
    (
        "terminal",
        0x343a40,
        &[
            "console",
            "konsole",
            "terminal",
            "ptyxis",
            "kitty",
            "alacritty",
            "foot",
            "ghostty",
            "xfce4-terminal",
            "wezterm",
            "tilix",
            "xterm",
            "cool-retro-term",
        ],
    ),
    (
        "calculator",
        0x5c6b7a,
        &["calculator", "kcalc", "kalk", "galculator", "qalculate-gtk"],
    ),
    (
        "calendar",
        0x5c6b7a,
        &["calendar", "kalendar", "merkuro.calendar", "korganizer2"],
    ),
    ("clock", 0x5c6b7a, &["clocks", "kclock"]),
    (
        "gallery",
        0x5c6b7a,
        &[
            "loupe",
            "eog",
            "gwenview",
            "photos",
            "shotwell",
            "gthumb",
            "digikam",
            "ristretto",
            "nomacs",
        ],
    ),
    (
        "camera",
        0x5c6b7a,
        &["snapshot", "cheese", "megapixels", "kamoso", "webcamoid"],
    ),
    (
        "editor",
        0x5c6b7a,
        &[
            "texteditor",
            "gedit",
            "kate",
            "kwrite",
            "mousepad",
            "xed",
            "pluma",
            "featherpad",
            "leafpad",
            "ghostwriter",
            "apostrophe",
        ],
    ),
    (
        "notes",
        0x8a7350,
        &[
            "notes", "bijiben", "tomboy", "gnote", "iotas", "obsidian", "joplin", "logseq",
        ],
    ),
    (
        "monitor",
        0x5c6b7a,
        &[
            "systemmonitor",
            "plasma-systemmonitor",
            "htop",
            "btop",
            "usage",
            "missioncenter",
            "resources",
        ],
    ),
    (
        "recorder",
        0x5c6b7a,
        &["soundrecorder", "krecorder", "vocalis", "audacity"],
    ),
    ("weather", 0x5c6b7a, &["weather", "kweather"]),
    ("contacts", 0x5c6b7a, &["contacts", "kaddressbook"]),
    (
        "tasks",
        0x5c6b7a,
        &["todo", "endeavour", "errands", "planify"],
    ),
    (
        "settings",
        0x5c6b7a,
        &["settings", "systemsettings", "tweaks", "control-center"],
    ),
    ("mines", 0x5c6b7a, &["mines", "kmines"]),
    ("phone", 0x2b8a3e, &["calls", "plasmaphonedialer", "dialer"]),
];

/// The picture for a program with a name we know.
pub fn known(app: &App) -> Option<Wears> {
    // Ours have their own, and a window without a program has nothing to go by.
    if app.argv.is_empty() {
        return None;
    }
    let id = app.id.to_lowercase();
    let last = id.rsplit('.').next().unwrap_or(&id);
    // "org.telegram.desktop" and "com.valvesoftware.Steam": the last word isn't always a name.
    let vague = matches!(
        last,
        "desktop" | "studio" | "music" | "books" | "games" | "notes"
    );
    let of = |name: &str| {
        let own =
            (KNOWN.iter()).find_map(|(p, l)| Some((*p, Some(l.iter().find(|a| a.0 == name)?.1))));
        own.or_else(|| {
            let a = ALIKE.iter().find(|a| a.2.contains(&name))?;
            Some((a.0, Some(a.1)))
        })
    };
    if vague && last != id {
        let whole = ["org.telegram.", "com.obsproject.", "org.gnome.", "org.kde."];
        return of(last).filter(|_| whole.iter().any(|w| id.starts_with(w)));
    }
    of(&id).or_else(|| of(last))
}

/// For one that nobody knows and that has no icon: what its categories say, by the sign they gave it.
pub fn guessed(app: &App) -> Option<Wears> {
    if app.argv.is_empty() {
        return None;
    }
    let picture = match app.glyph.as_str() {
        "call" => "phone",
        "chat" => "messages",
        "mail" => "mail",
        "language" => "browser",
        "folder" => "files",
        "calculate" => "calculator",
        "schedule" => "clock",
        "notes" => "editor",
        "settings" => "settings",
        "movie" | "video_library" => "video",
        "photo_camera" => "camera",
        "event" => "calendar",
        "draft" => "writer",
        "terminal" => "code",
        "image" => "paint",
        "music_note" => "music",
        _ => return None,
    };
    Some((picture, None))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str) -> App {
        App {
            id: id.into(),
            argv: vec!["x".into()],
            ..Default::default()
        }
    }
    #[test]
    fn programs_are_known_by_their_names() {
        for (id, picture) in [
            ("firefox-esr", "browser"),
            ("org.mozilla.firefox", "browser"),
            ("org.gnome.Epiphany", "browser"),
            ("org.telegram.desktop", "messages"),
            ("com.obsproject.Studio", "video"),
            ("org.libreoffice.LibreOffice.calc", ""),
            ("libreoffice-calc", "sheet"),
            ("com.valvesoftware.Steam", "games"),
            ("org.gnome.Nautilus", "files"),
            ("org.gnome.Music", "music"),
            ("code", "code"),
            // Some studio, desktop or notes of someone else.
            ("com.example.Studio", ""),
            ("com.example.desktop", ""),
            ("com.example.Unheard", ""),
        ] {
            assert_eq!(known(&app(id)).map_or("", |w| w.0), picture, "{id}");
        }
        // Our own apps are never taken for somebody else's.
        assert!(
            known(&App {
                id: "music".into(),
                ..Default::default()
            })
            .is_none()
        );
    }
    #[test]
    fn every_picture_there_is_can_be_drawn() {
        let all = KNOWN.iter().map(|k| k.0).chain(ALIKE.iter().map(|a| a.0));
        for p in all {
            for form in ["carved", "glass", "line"] {
                let s = crate::draw::art::draw(form, p, crate::draw::art::Wear::Own, 48);
                assert!(s.is_some(), "{form} {p}");
            }
        }
        let mut names: Vec<&str> = (KNOWN.iter().flat_map(|k| k.1.iter().map(|a| a.0)))
            .chain(ALIKE.iter().flat_map(|a| a.2.iter().copied()))
            .collect();
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "one is there twice");
    }

    /// PSHELL_SHEET=out.png cargo test icon_sheet -- --ignored: all of them, to look at.
    #[test]
    #[ignore = "writes a picture"]
    fn icon_sheet() {
        use crate::draw::art::{Wear, draw, draw_in};
        let new = "weather contacts tasks editor converter mines browser mail video writer sheet slides store games paint code books key maps download messages music";
        let new: Vec<&str> = new.split(' ').collect();
        let px = 96;
        let mut all = vec![];
        for (form, wear) in [
            ("carved", Wear::Own),
            ("glass", Wear::Own),
            ("line", Wear::Own),
            ("carved", Wear::Dark),
        ] {
            all.push(
                new.iter()
                    .map(|n| draw(form, n, wear, px))
                    .collect::<Vec<_>>(),
            );
        }
        for form in ["carved", "glass"] {
            let of = |n: &&str| {
                let k = KNOWN.iter().find(|k| k.0 == *n)?;
                draw_in(form, n, Wear::Own, px, Some(k.1.first()?.1))
            };
            all.push(new.iter().map(of).collect());
        }
        let step = px + 12;
        let mut s =
            crate::draw::surface::Surface::new(new.len() as i32 * step, all.len() as i32 * step);
        s.px.fill(0xff30_3840);
        for (y, row) in all.iter().enumerate() {
            for (x, i) in row.iter().enumerate() {
                if let Some(i) = i {
                    s.draw(i, i.bounds(), x as i32 * step + 6, y as i32 * step + 6, 1.0);
                }
            }
        }
        s.save(&std::env::var("PSHELL_SHEET").unwrap()).unwrap();
    }
}
