// SPDX-License-Identifier: AGPL-3.0-or-later
//! Gives GTK and Qt apps the shell's colours, and takes them away again.
//!
//! Existing files are never replaced outright: ours are separate files that one line pulls in, and what we must
//! edit is backed up the first time.

use crate::draw::theme::{Theme, colour, hue};
use crate::native::storage::xdg;
use pshell_kit::pen::mix;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

const ID: &str = "pshell";
/// What they were called when the shell was pShellMaterial.
const OLD: &str = "pshellmaterial";
type Scheme = HashMap<&'static str, u32>;

/// Role, palette, light tone, dark tone. Palettes: primary, secondary, tertiary, error, neutral, neutral variant.
const ROLES: [(&str, usize, f64, f64); 36] = [
    ("primary", 0, 40., 80.),
    ("onPrimary", 0, 100., 20.),
    ("primaryContainer", 0, 90., 30.),
    ("onPrimaryContainer", 0, 30., 90.),
    ("inversePrimary", 0, 80., 40.),
    ("secondary", 1, 40., 80.),
    ("onSecondary", 1, 100., 20.),
    ("secondaryContainer", 1, 90., 30.),
    ("onSecondaryContainer", 1, 30., 90.),
    ("tertiary", 2, 40., 80.),
    ("onTertiary", 2, 100., 20.),
    ("tertiaryContainer", 2, 90., 30.),
    ("onTertiaryContainer", 2, 30., 90.),
    ("error", 3, 40., 80.),
    ("onError", 3, 100., 20.),
    ("errorContainer", 3, 90., 30.),
    ("onErrorContainer", 3, 30., 90.),
    ("surface", 4, 98., 6.),
    ("surfaceDim", 4, 87., 6.),
    ("surfaceBright", 4, 98., 24.),
    ("surfaceContainerLowest", 4, 100., 4.),
    ("surfaceContainerLow", 4, 96., 10.),
    ("surfaceContainer", 4, 94., 12.),
    ("surfaceContainerHigh", 4, 92., 17.),
    ("surfaceContainerHighest", 4, 90., 22.),
    ("onSurface", 4, 10., 90.),
    ("onSurfaceVariant", 5, 30., 80.),
    ("outline", 5, 50., 60.),
    ("outlineVariant", 5, 80., 30.),
    ("inverseSurface", 4, 20., 90.),
    ("inverseOnSurface", 4, 95., 20.),
    ("shadow", 4, 0., 0.),
    // Only Harpia has these apart: bright metal where the light hits it and at its far end, a card, and
    // the light on an upper edge.
    ("primaryLit", 0, 40., 80.),
    ("primaryDeep", 0, 40., 80.),
    ("plate", 4, 92., 17.),
    ("edge", 5, 80., 30.),
];

fn scheme(seed: u32, dark: bool, style: &str) -> Scheme {
    if style == "harpia" {
        return harpia(dark);
    }
    let h = hue(seed);
    let p: [(f64, f64); 5] = match style {
        "vibrant" => [(0., 200.), (15., 24.), (30., 32.), (0., 10.), (0., 12.)],
        "expressive" => [(240., 40.), (0., 24.), (0., 32.), (15., 8.), (15., 12.)],
        "neutral" => [(0., 12.), (0., 8.), (0., 16.), (0., 2.), (0., 2.)],
        "mono" => [(0., 0.); 5],
        _ => [(0., 36.), (0., 16.), (60., 24.), (0., 6.), (0., 8.)],
    };
    let of = |i: usize| match i {
        3 => (25., 84.),
        i => {
            let (shift, chroma) = p[if i > 3 { i - 1 } else { i }];
            ((h + shift) % 360., chroma)
        }
    };
    ROLES
        .iter()
        .map(|&(name, i, light, night)| {
            (
                name,
                colour(of(i).0, of(i).1, if dark { night } else { light }),
            )
        })
        .collect()
}
/// The shell's own colours for its look of steel. Those come from no wallpaper, so the ones above would not match.
fn harpia(dark: bool) -> Scheme {
    let (t, other) = (
        Theme::new(0, dark, "harpia"),
        Theme::new(0, !dark, "harpia"),
    );
    let (white, black) = (0xff_ffff, 0);
    let mut s = scheme(0, dark, "neutral"); // for the red of a mistake
    s.extend([
        ("primary", t.primary),
        ("onPrimary", t.on_primary),
        ("primaryContainer", t.primary_container),
        ("onPrimaryContainer", t.on_primary_container),
        ("inversePrimary", other.primary),
        ("secondary", t.text_dim),
        ("onSecondary", t.surface),
        ("secondaryContainer", t.secondary_container),
        ("onSecondaryContainer", t.on_secondary_container),
        ("tertiary", t.tertiary),
        ("onTertiary", t.surface),
        ("tertiaryContainer", t.tertiary_container),
        ("onTertiaryContainer", t.text),
        ("surface", t.surface),
        ("surfaceDim", mix(t.surface, black, 0.12)),
        (
            "surfaceBright",
            if dark { t.container_highest } else { white },
        ),
        (
            "surfaceContainerLowest",
            if dark {
                mix(t.surface, black, 0.3)
            } else {
                white
            },
        ),
        ("surfaceContainerLow", mix(t.surface, t.container, 0.5)),
        ("surfaceContainer", t.container),
        ("surfaceContainerHigh", t.container_high),
        ("surfaceContainerHighest", t.container_highest),
        ("onSurface", t.text),
        ("onSurfaceVariant", t.text_dim),
        // Other apps write with it, so it has to be readable, unlike the shell's thin lines.
        ("outline", mix(t.text_dim, t.surface, 0.3)),
        ("outlineVariant", t.outline),
        ("inverseSurface", other.surface),
        ("inverseOnSurface", other.text),
        ("primaryLit", t.lit[0]),
        ("primaryDeep", t.lit[2]),
        ("plate", t.plate),
        (
            "edge",
            if dark {
                mix(t.container_highest, white, 0.10)
            } else {
                mix(t.outline, white, 0.5)
            },
        ),
    ]);
    s
}
fn hex(c: u32) -> String {
    format!("#{c:06x}")
}

// --- GTK

/// What libadwaita and GTK 3's Adwaita call these colours.
const NAMES: [(&str, &str); 59] = [
    ("window_bg_color", "surface"),
    ("window_fg_color", "onSurface"),
    ("view_bg_color", "surface"),
    ("view_fg_color", "onSurface"),
    ("headerbar_bg_color", "surface"),
    ("headerbar_fg_color", "onSurface"),
    ("sidebar_bg_color", "surfaceContainerLow"),
    ("sidebar_fg_color", "onSurface"),
    ("secondary_sidebar_bg_color", "surfaceContainerLow"),
    ("secondary_sidebar_fg_color", "onSurface"),
    ("card_bg_color", "surfaceContainerHigh"),
    ("card_fg_color", "onSurface"),
    ("dialog_bg_color", "surfaceContainerHigh"),
    ("dialog_fg_color", "onSurface"),
    ("popover_bg_color", "surfaceContainer"),
    ("popover_fg_color", "onSurface"),
    ("thumbnail_bg_color", "surfaceContainerHigh"),
    ("thumbnail_fg_color", "onSurface"),
    ("accent_bg_color", "primary"),
    ("accent_fg_color", "onPrimary"),
    ("destructive_bg_color", "error"),
    ("destructive_fg_color", "onError"),
    ("error_bg_color", "error"),
    ("error_fg_color", "onError"),
    ("success_bg_color", "tertiary"),
    ("success_fg_color", "onTertiary"),
    ("warning_bg_color", "tertiary"),
    ("warning_fg_color", "onTertiary"),
    ("accent_color", "primary"),
    ("destructive_color", "error"),
    ("error_color", "error"),
    ("success_color", "tertiary"),
    ("warning_color", "tertiary"),
    ("headerbar_backdrop_color", "surface"),
    ("sidebar_backdrop_color", "surfaceContainerLow"),
    ("headerbar_border_color", "outlineVariant"),
    ("theme_bg_color", "surface"),
    ("theme_fg_color", "onSurface"),
    ("theme_base_color", "surface"),
    ("theme_text_color", "onSurface"),
    ("theme_selected_bg_color", "primary"),
    ("theme_selected_fg_color", "onPrimary"),
    ("theme_unfocused_bg_color", "surface"),
    ("theme_unfocused_fg_color", "onSurface"),
    ("theme_unfocused_base_color", "surface"),
    ("theme_unfocused_text_color", "onSurface"),
    ("theme_unfocused_selected_bg_color", "primary"),
    ("theme_unfocused_selected_fg_color", "onPrimary"),
    ("borders", "outlineVariant"),
    ("unfocused_borders", "outlineVariant"),
    ("insensitive_bg_color", "surfaceContainer"),
    ("insensitive_fg_color", "outline"),
    ("insensitive_base_color", "surfaceContainer"),
    ("wm_bg", "surface"),
    ("wm_title", "onSurface"),
    ("wm_border", "outlineVariant"),
    ("content_view_bg", "surface"),
    ("text_view_bg", "surface"),
    ("link_color", "primary"),
];
fn defines(s: &Scheme) -> String {
    let roles = ROLES
        .iter()
        .filter(|r| r.0 != "shadow")
        .map(|r| format!("@define-color m3_{} {};\n", r.0, hex(s[r.0])));
    roles
        .chain(
            NAMES
                .iter()
                .map(|(n, r)| format!("@define-color {n} {};\n", hex(s[r]))),
        )
        .collect()
}

// --- Qt

/// The order of QPalette's roles in qt5ct and qt6ct; the last is new in Qt 6.6.
const PALETTE: [&str; 22] = [
    "onSurface",
    "secondaryContainer",
    "surfaceContainerHighest",
    "surfaceContainerHigh",
    "outlineVariant",
    "outline",
    "onSurface",
    "onPrimary",
    "onSecondaryContainer",
    "surface",
    "surface",
    "shadow",
    "primary",
    "onPrimary",
    "primary",
    "tertiary",
    "surfaceContainerLow",
    "shadow",
    "inverseSurface",
    "inverseOnSurface",
    "outline",
    "primary",
];
fn palette(s: &Scheme, six: bool) -> String {
    let roles = &PALETTE[..if six { 22 } else { 21 }];
    let line = |off: bool| {
        let one = |(i, r): (usize, &&str)| {
            let role = if !off {
                r
            } else if matches!(i, 0 | 6 | 8 | 13) {
                "outline"
            } else if i == 12 {
                "surfaceContainerHighest"
            } else {
                r
            };
            format!("#ff{:06x}", s[role])
        };
        roles
            .iter()
            .enumerate()
            .map(one)
            .collect::<Vec<_>>()
            .join(", ")
    };
    format!(
        "[ColorScheme]\nactive_colors={}\ndisabled_colors={}\ninactive_colors={}\n",
        line(false),
        line(true),
        line(false)
    )
}
type Section = (String, Vec<(String, String)>);
fn kde(s: &Scheme) -> Vec<Section> {
    let rgb = |r: &str| format!("{},{},{}", s[r] >> 16, s[r] >> 8 & 255, s[r] & 255);
    let group = |name: &str, back: &str, other: &str, ink: &str| {
        let chosen = name == "Selection";
        let v = [
            ("BackgroundNormal", back),
            ("BackgroundAlternate", other),
            ("ForegroundNormal", ink),
            (
                "ForegroundInactive",
                if chosen { ink } else { "onSurfaceVariant" },
            ),
            ("ForegroundActive", if chosen { ink } else { "primary" }),
            ("ForegroundLink", if chosen { ink } else { "primary" }),
            ("ForegroundVisited", "tertiary"),
            ("ForegroundNegative", "error"),
            ("ForegroundNeutral", "tertiary"),
            ("ForegroundPositive", "primary"),
            ("DecorationFocus", "primary"),
            ("DecorationHover", "primary"),
        ];
        (
            format!("Colors:{name}"),
            v.map(|(k, r)| (k.to_owned(), rgb(r))).to_vec(),
        )
    };
    vec![
        group("Window", "surface", "surfaceContainer", "onSurface"),
        group("View", "surface", "surfaceContainerLow", "onSurface"),
        group(
            "Button",
            "secondaryContainer",
            "surfaceContainerHigh",
            "onSecondaryContainer",
        ),
        group("Header", "surface", "surfaceContainer", "onSurface"),
        group(
            "Tooltip",
            "inverseSurface",
            "inverseSurface",
            "inverseOnSurface",
        ),
        group(
            "Complementary",
            "surfaceContainer",
            "surfaceContainerHigh",
            "onSurface",
        ),
        group("Selection", "primary", "primaryContainer", "onPrimary"),
        (
            "General".into(),
            vec![
                ("ColorScheme".into(), ID.into()),
                ("AccentColor".into(), rgb("primary")),
            ],
        ),
    ]
}
fn controls(s: &Scheme, dark: bool) -> String {
    // This style always puts white text on the accent, so that stays in the middle.
    let accent = if dark {
        colour(hue(s["primary"]), 36.0, 50.0)
    } else {
        s["primary"]
    };
    format!(
        "[Controls]\nStyle=Material\n\n[Material]\nTheme={}\nVariant=Normal\nAccent={}\nPrimary={}\nForeground={}\nBackground={}\n",
        if dark { "Dark" } else { "Light" },
        hex(accent),
        hex(s["surfaceContainer"]),
        hex(s["onSurface"]),
        hex(s["surface"])
    )
}

// --- files

fn with(p: &Path, end: &str) -> PathBuf {
    let mut n = p.file_name().unwrap_or_default().to_owned();
    n.push(end);
    p.with_file_name(n)
}
/// Where the user's original is, and the note that there was none.
fn kept(p: &Path, id: &str) -> (PathBuf, PathBuf) {
    (
        with(p, &format!(".before-{id}")),
        with(p, &format!(".absent-before-{id}")),
    )
}
/// Keeps the user's original once, or notes that there was none.
fn remember(p: &Path) -> io::Result<()> {
    let (kept, none) = kept(p, ID);
    if kept.exists() || none.exists() {
        Ok(())
    } else if p.exists() {
        std::fs::copy(p, kept).map(drop)
    } else {
        crate::native::write(&none, b"")
    }
}
fn restore(p: &Path, id: &str) {
    let (kept, none) = kept(p, id);
    if kept.exists() {
        let _ = std::fs::rename(kept, p);
    } else if none.exists() {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(none);
    }
}
/// Sets keys in an ini file and leaves everything else as it is, comments too.
fn merge(old: &str, sections: &[Section]) -> String {
    let mut lines: Vec<String> = old.lines().map(String::from).collect();
    let name = |l: &str| {
        l.trim()
            .strip_prefix('[')
            .and_then(|l| l.strip_suffix(']'))
            .map(String::from)
    };
    for (section, values) in sections {
        let start = match lines
            .iter()
            .position(|l| name(l).as_deref() == Some(section))
        {
            Some(i) => i + 1,
            None => {
                if lines.last().is_some_and(|l| !l.trim().is_empty()) {
                    lines.push(String::new());
                }
                lines.push(format!("[{section}]"));
                lines.len()
            }
        };
        for (k, v) in values {
            let end = lines[start..]
                .iter()
                .position(|l| name(l).is_some())
                .map_or(lines.len(), |n| start + n);
            let new = format!("{k}={v}");
            match lines[start..end]
                .iter()
                .position(|l| l.split_once('=').is_some_and(|l| l.0.trim() == k))
            {
                Some(i) => lines[start + i] = new,
                None => {
                    let at = lines[start..end]
                        .iter()
                        .rposition(|l| !l.trim().is_empty())
                        .map_or(start, |n| start + n + 1);
                    lines.insert(at, new);
                }
            }
        }
    }
    lines.join("\n") + "\n"
}
fn merge_file(p: &Path, sections: &[Section]) -> io::Result<()> {
    remember(p)?;
    put(
        p,
        &merge(&std::fs::read_to_string(p).unwrap_or_default(), sections),
    )
}
fn put(p: &Path, text: &str) -> io::Result<()> {
    if std::fs::read_to_string(p).is_ok_and(|t| t == text) {
        Ok(())
    } else {
        crate::native::write(p, text.as_bytes())
    }
}
fn gsettings(args: &[&str]) {
    let _ = std::process::Command::new("gsettings")
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// What Qt programs need to find it.
pub fn env() -> Vec<(&'static str, String)> {
    let c = xdg("XDG_CONFIG_HOME", ".config")
        .join(ID)
        .join("qtquickcontrols2.conf");
    vec![
        ("QT_QPA_PLATFORMTHEME", "qt6ct".into()),
        ("QT_QUICK_CONTROLS_CONF", c.to_string_lossy().into_owned()),
    ]
}

fn write_all(c: &Path, data: &Path, s: &Scheme, dark: bool, steel: bool) -> io::Result<()> {
    // What Harpia changes comes after the rest.
    let more = |css: &'static str| if steel { css } else { "" };
    let name = format!("{ID}-{}", if dark { "dark" } else { "light" });
    let base = if dark {
        "gtk-contained-dark.css"
    } else {
        "gtk-contained.css"
    };
    let gtk3 = format!(
        "@import url(\"resource:///org/gtk/libgtk/theme/Adwaita/{base}\");\n{}\n{}{}",
        defines(s),
        include_str!("../../data/theming/gtk3.css"),
        more(include_str!("../../data/theming/harpia-gtk3.css"))
    );
    put(
        &data.join("themes").join(&name).join("gtk-3.0/gtk.css"),
        &gtk3,
    )?;
    let mode = if dark { "dark" } else { "light" };
    put(
        &data.join("themes").join(&name).join("gtk-4.0/gtk.css"),
        &format!(
            "@import url(\"resource:///org/gtk/libgtk/theme/Default/Default-{mode}.css\");\n{}\n{}",
            defines(s),
            include_str!("../../data/theming/gtk4-plain.css"),
        ),
    )?;
    put(
        &data.join("themes").join(&name).join("index.theme"),
        &format!(
            "[Desktop Entry]\nType=X-GNOME-Metatheme\nName={name}\n\n[X-GNOME-Metatheme]\nGtkTheme={name}\n"
        ),
    )?;
    // GTK 3 apps with colours of their own still see ours; libadwaita only reads this file.
    put(&c.join("gtk-3.0").join(format!("{ID}.css")), &defines(s))?;
    put(
        &c.join("gtk-4.0").join(format!("{ID}.css")),
        &format!(
            "{}\n{}{}",
            defines(s),
            include_str!("../../data/theming/gtk4.css"),
            more(include_str!("../../data/theming/harpia-gtk4.css"))
        ),
    )?;
    for v in ["gtk-3.0", "gtk-4.0"] {
        let (p, line) = (
            c.join(v).join("gtk.css"),
            format!("@import url(\"{ID}.css\");"),
        );
        let old = std::fs::read_to_string(&p).unwrap_or_default();
        if !old.contains(&line) {
            remember(&p)?;
            put(&p, &format!("{line}\n{old}"))?; // an import must come first
        }
    }
    for v in ["qt5ct", "qt6ct"] {
        let (colours, sheet, tick) = (
            c.join(v).join("colors").join(format!("{ID}.conf")),
            c.join(v).join("qss").join(format!("{ID}.qss")),
            c.join(v).join("qss").join(format!("{ID}-check.svg")),
        );
        put(&colours, &palette(s, v == "qt6ct"))?;
        put(
            &tick,
            &format!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="{}" d="M9 16.17L4.83 12l-1.42 1.41L9 19 21 7l-1.41-1.41z"/></svg>"#,
                hex(s["onPrimary"])
            ),
        )?;
        let mut qss = format!(
            "{}{}",
            include_str!("../../data/theming/qt.qss"),
            more(include_str!("../../data/theming/harpia-qt.qss"))
        )
        .replace("{check}", &tick.to_string_lossy());
        for (r, ..) in ROLES {
            qss = qss.replace(&format!("{{{r}}}"), &hex(s[r]));
        }
        put(&sheet, &qss)?;
        let one = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        merge_file(
            &c.join(v).join(format!("{v}.conf")),
            &[
                (
                    "Appearance".into(),
                    vec![
                        one("color_scheme_path", &colours.to_string_lossy()),
                        one("custom_palette", "true"),
                        one("style", "Fusion"),
                    ],
                ),
                (
                    "Interface".into(),
                    vec![one("stylesheets", &sheet.to_string_lossy())],
                ),
            ],
        )?;
    }
    merge_file(&c.join("kdeglobals"), &kde(s))?;
    put(
        &c.join(ID).join("qtquickcontrols2.conf"),
        &controls(s, dark),
    )?;
    put(
        &c.join("environment.d").join(format!("60-{ID}.conf")),
        &env()
            .iter()
            .map(|(k, v)| format!("{k}={v}\n"))
            .collect::<String>(),
    )
}
fn remove_all(c: &Path, data: &Path, id: &str) {
    for p in [
        "gtk-3.0/gtk.css",
        "gtk-4.0/gtk.css",
        "kdeglobals",
        "qt5ct/qt5ct.conf",
        "qt6ct/qt6ct.conf",
    ] {
        restore(&c.join(p), id);
    }
    let ours = [
        "gtk-3.0/ID.css",
        "gtk-4.0/ID.css",
        "environment.d/60-ID.conf",
        "ID/qtquickcontrols2.conf",
        "qt5ct/colors/ID.conf",
        "qt6ct/colors/ID.conf",
        "qt5ct/qss/ID.qss",
        "qt6ct/qss/ID.qss",
        "qt5ct/qss/ID-check.svg",
        "qt6ct/qss/ID-check.svg",
    ];
    for p in ours {
        let _ = std::fs::remove_file(c.join(p.replace("ID", id)));
    }
    for m in ["light", "dark"] {
        let _ = std::fs::remove_dir_all(data.join("themes").join(format!("{id}-{m}")));
    }
}

type Wish = (bool, u32, bool, String, bool, String);

/// Brings other apps in line with the settings, on a thread of its own. Only the latest wish counts.
pub fn follow(cfg: &crate::config::Config) {
    static WISH: Mutex<(Option<Wish>, bool)> = Mutex::new((None, false));
    let new = (
        cfg.on("themeApps"),
        cfg.seed(),
        cfg.on("dark"),
        cfg.str("style").to_owned(),
        cfg.on("desktop"),
        cfg.str("font").to_owned(),
    );
    let mut w = WISH.lock().unwrap_or_else(|e| e.into_inner());
    if w.0.as_ref() == Some(&new) {
        return;
    }
    w.0 = Some(new);
    if std::mem::replace(&mut w.1, true) {
        return; // the thread sees it when it is done with the one before
    }
    std::thread::spawn(|| {
        let mut done = None;
        loop {
            let next = {
                let mut w = WISH.lock().unwrap_or_else(|e| e.into_inner());
                if w.0 == done {
                    w.1 = false;
                    return;
                }
                w.0.clone()
            };
            if let Some((on, seed, dark, style, desktop, font)) = &next {
                apply(*on, *seed, *dark, style, *desktop, font);
            }
            done = next;
        }
    });
}
const BUTTONS: [&str; 2] = ["org.gnome.desktop.wm.preferences", "button-layout"];
fn there(c: &Path, id: &str) -> bool {
    c.join("gtk-4.0").join(format!("{id}.css")).exists()
}
/// The same font for other apps. Qt writes one down as its name, size and much that nobody chose.
fn write_font(c: &Path, font: &str) -> io::Result<()> {
    let one = |k: &str, v: String| vec![(k.to_owned(), v)];
    let qt = |weight: &str| format!("\"{font},10,-1,5,{weight},0,0,0,0,0\"");
    for (v, weight) in [("qt5ct", "50"), ("qt6ct", "400")] {
        let to = c.join(v).join(format!("{v}.conf"));
        merge_file(&to, &[("Fonts".into(), one("general", qt(weight)))])?;
    }
    let kde = qt("50").replace('"', "");
    merge_file(
        &c.join("kdeglobals"),
        &[("General".into(), one("font", kde))],
    )?;
    put(&c.join(ID).join("font"), font)
}
fn apply(on: bool, seed: u32, dark: bool, style: &str, desktop: bool, font: &str) {
    let (c, data) = (
        xdg("XDG_CONFIG_HOME", ".config"),
        xdg("XDG_DATA_HOME", ".local/share"),
    );
    let schema = "org.gnome.desktop.interface";
    // Those with the old name go, and the user's originals are back before any are written.
    if there(&c, OLD) {
        remove_all(&c, &data, OLD);
        gsettings(&["reset", schema, "gtk-theme"]);
        gsettings(&["reset", schema, "color-scheme"]);
    }
    let (chosen, key) = (c.join(ID).join("font"), "font-name");
    if chosen.exists() && (!on || font.is_empty()) {
        // The user's own files come back, and with them their fonts.
        remove_all(&c, &data, ID);
        let _ = std::fs::remove_file(&chosen);
        gsettings(&["reset", schema, key]);
    }
    if on {
        if let Err(e) = write_all(
            &c,
            &data,
            &scheme(seed, dark, style),
            dark,
            style == "harpia",
        ) {
            eprintln!("colours for other apps: {e}");
        }
        if !font.is_empty() {
            match write_font(&c, font) {
                Ok(()) => gsettings(&["set", schema, key, &format!("{font} 11")]),
                Err(e) => eprintln!("font for other apps: {e}"),
            }
        }
        gsettings(&[
            "set",
            schema,
            "gtk-theme",
            &format!("{ID}-{}", if dark { "dark" } else { "light" }),
        ]);
        gsettings(&[
            "set",
            schema,
            "color-scheme",
            if dark { "prefer-dark" } else { "default" },
        ]);
        // Apps with title bars of their own have the buttons where the shell's windows have them.
        let layout = if desktop {
            "icon:maximize,minimize,close"
        } else {
            "icon:close"
        };
        gsettings(&["set", BUTTONS[0], BUTTONS[1], layout]);
    } else if there(&c, ID) {
        remove_all(&c, &data, ID);
        gsettings(&["reset", schema, "gtk-theme"]);
        gsettings(&["reset", schema, "color-scheme"]);
        gsettings(&["reset", BUTTONS[0], BUTTONS[1]]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_for_qt_and_kde() {
        let c = std::env::temp_dir().join(format!("pshell-fonts-{}", std::process::id()));
        write_font(&c, "Noto Serif").unwrap();
        let read = |f: &str| std::fs::read_to_string(c.join(f)).unwrap();
        assert!(
            read("qt6ct/qt6ct.conf")
                .contains("[Fonts]\ngeneral=\"Noto Serif,10,-1,5,400,0,0,0,0,0\"")
        );
        assert!(read("kdeglobals").contains("[General]\nfont=Noto Serif,10,"));
        std::fs::remove_dir_all(c).unwrap();
    }

    #[test]
    fn ini_files_keep_the_rest() {
        let one = |k: &str, v: &str| (k.to_owned(), v.to_owned());
        let s = [
            ("A".to_owned(), vec![one("x", "1"), one("new", "2")]),
            ("B".to_owned(), vec![one("y", "3")]),
        ];
        let m = merge("# mine\n[A]\nx = 0\nkeep=me\n\n[C]\nz=9\n", &s);
        assert_eq!(
            m,
            "# mine\n[A]\nx=1\nkeep=me\nnew=2\n\n[C]\nz=9\n\n[B]\ny=3\n"
        );
        assert_eq!(merge(&m, &s), m);
    }

    #[test]
    fn comes_and_goes_without_a_trace() {
        let d = std::env::temp_dir().join(format!("pshell-theming-{}", std::process::id()));
        let (c, data) = (d.join("config"), d.join("data"));
        std::fs::create_dir_all(c.join("gtk-3.0")).unwrap();
        std::fs::write(c.join("gtk-3.0/gtk.css"), "window { color: red; }\n").unwrap();
        for (dark, style) in [
            (true, "tonal"),
            (false, "tonal"),
            (true, "harpia"),
            (false, "harpia"),
        ] {
            let steel = style == "harpia";
            write_all(&c, &data, &scheme(0x4285f4, dark, style), dark, steel).unwrap();
            // Every colour that is used is there.
            for file in [
                "config/gtk-4.0/pshell.css",
                "data/themes/pshell-dark/gtk-3.0/gtk.css",
            ] {
                let css = std::fs::read_to_string(d.join(file)).unwrap();
                for used in css.split("@m3_").skip(1) {
                    let n: String = used.chars().take_while(|c| c.is_alphanumeric()).collect();
                    assert!(
                        css.contains(&format!("@define-color m3_{n} ")),
                        "{file}: {n}"
                    );
                }
                assert_eq!(css.matches('{').count(), css.matches('}').count());
            }
        }
        let qss = std::fs::read_to_string(c.join("qt6ct/qss/pshell.qss")).unwrap();
        assert!(!ROLES.iter().any(|r| qss.contains(&format!("{{{}}}", r.0))) && qss.contains("#"));
        let css = std::fs::read_to_string(c.join("gtk-3.0/gtk.css")).unwrap();
        assert!(
            css.starts_with("@import")
                && css.contains("red")
                && css.matches("@import").count() == 1
        );
        remove_all(&c, &data, ID);
        assert_eq!(
            std::fs::read_to_string(c.join("gtk-3.0/gtk.css")).unwrap(),
            "window { color: red; }\n"
        );
        assert!(!c.join("kdeglobals").exists() && !c.join("gtk-4.0/gtk.css").exists());
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn harpia_is_the_shells_own_and_can_be_read() {
        let light = |c: u32| {
            let one = |v: u32| {
                let v = v as f64 / 255.0;
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * one(c >> 16) + 0.7152 * one(c >> 8 & 255) + 0.0722 * one(c & 255)
        };
        for dark in [true, false] {
            let (s, t) = (
                scheme(0x4285f4, dark, "harpia"),
                Theme::new(0, dark, "harpia"),
            );
            assert_eq!((s["surface"], s["primary"]), (t.surface, t.primary));
            assert_eq!(s.len(), ROLES.len());
            for (ink, on, least) in [
                ("onSurface", "surface", 7.0),
                ("onSurface", "surfaceContainerHighest", 7.0),
                ("onSurfaceVariant", "surfaceContainerHigh", 4.5),
                ("onPrimary", "primary", 7.0),
                ("onPrimary", "primaryLit", 4.5),
                ("onPrimary", "primaryDeep", 4.5),
                ("onTertiary", "tertiary", 4.5),
                ("onErrorContainer", "errorContainer", 4.5),
                ("inverseOnSurface", "inverseSurface", 7.0),
                ("outline", "surface", 3.0),
            ] {
                let (a, b) = (light(s[ink]), light(s[on]));
                let c = (a.max(b) + 0.05) / (a.min(b) + 0.05);
                assert!(c >= least, "{ink} on {on}, dark {dark}: {c:.1}");
            }
        }
    }

    /// Run with OUT=folder to compare with other versions.
    #[test]
    #[ignore]
    fn write_it() {
        let d = PathBuf::from(std::env::var("OUT").unwrap());
        write_all(
            &d.join("c"),
            &d.join("d"),
            &scheme(0x00897b, true, "harpia"),
            true,
            true,
        )
        .unwrap();
    }
}
