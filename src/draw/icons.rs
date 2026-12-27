// SPDX-License-Identifier: AGPL-3.0-or-later
//! The icons of installed apps and the device's logo; glyphs and plates come from pshell-kit.

use crate::apps::App;
use crate::draw::surface::Surface;
use crate::draw::theme::Theme;
use std::path::{Path, PathBuf};

pub use pshell_kit::draw::icons::*;
macro_rules! own {
    ($($n:literal),*) => { &[$(($n, include_str!(concat!("../../data/icons/", $n, ".svg")))),*] };
}
const OWN: &[(&str, &str)] = own!(
    "calculator",
    "calendar",
    "clock",
    "files",
    "flick",
    "gallery",
    "messages",
    "music",
    "notes",
    "phone",
    "settings"
);

/// The same apps as pictures: `own` gives each app a colour, the others keep to one.
macro_rules! sets {
    ($($set:literal),*) => { &[$(($set, sets!(@ $set, "calculator" "calendar" "clock" "files" "flick" "gallery"
        "messages" "music" "notes" "phone" "settings" "terminal"))),*] };
    (@ $set:literal, $($n:literal)*) => { &[$(($n, [
        include_bytes!(concat!("../../data/icons/", $set, "/small/", $n, ".webp")),
        include_bytes!(concat!("../../data/icons/", $set, "/", $n, ".webp")),
    ])),*] };
}
/// Every picture is there twice: 96 pixels wide, which a slow device unpacks in a third of the time, and 256.
type Set = [(&'static str, [&'static [u8]; 2])];
const SETS: &[(&str, &Set)] = sets!("own", "steel", "amber", "blue", "red", "green");

/// An app's picture from one of the sets, with the shape it was drawn in. Kept in the size it was asked for,
/// because unpacking one takes far longer than drawing it, and a new theme asks for all of them again.
fn from_set(set: &str, id: &str, px: i32) -> Option<Surface> {
    use std::sync::Mutex;
    type Made = (&'static str, &'static str, i32, Surface);
    static MADE: Mutex<Vec<Made>> = Mutex::new(vec![]);
    let id = if id == crate::apps::terminal::ID {
        "terminal"
    } else {
        id
    };
    let (set, all) = SETS.iter().find(|s| s.0 == set)?;
    let (id, art) = all.iter().find(|a| a.0 == id)?;
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = made.iter().find(|m| (m.0, m.1, m.2) == (*set, *id, px)) {
        return Some(m.3.clone());
    }
    let i = image::load_from_memory_with_format(art[(px > 96) as usize], image::ImageFormat::WebP)
        .ok()?
        .into_rgba8();
    let s = Surface::from_rgba(i.width() as i32, i.height() as i32, &i, false).resized(px, px);
    // Home and the settings each have their size. Older ones, and other sets, are not worth the memory.
    made.retain(|m| m.0 == *set);
    if made.len() >= 2 * all.len() {
        made.remove(0);
    }
    made.push((set, id, px, s.clone()));
    Some(s)
}

/// The project's logo for a kind of device: phone, tablet, laptop or desktop.
pub fn logo(form: &str, px: i32) -> Surface {
    let text = match form {
        "tablet" => include_str!("../../data/logos/tablet.svg"),
        "laptop" => include_str!("../../data/logos/laptop.svg"),
        "desktop" => include_str!("../../data/logos/desktop.svg"),
        _ => include_str!("../../data/logos/phone.svg"),
    };
    svg(text.as_bytes(), px).unwrap_or_else(|| Surface::new(px, px))
}

fn middle(on: &mut Surface, s: &Surface) {
    let (x, y) = ((on.w - s.w) / 2, (on.h - s.h) / 2);
    on.draw(s, s.bounds(), x, y, 1.0);
}

/// An image file, as large as fits in a square.
fn file(p: &Path, px: i32, cover: bool) -> Option<Surface> {
    if p.extension().is_some_and(|e| e == "svg") {
        return svg(&std::fs::read(p).ok()?, px);
    }
    let s = Surface::open(p)?;
    if cover {
        return Some(s.covering(px, px));
    }
    let k = px as f32 / s.w.max(s.h) as f32;
    Some(s.resized((s.w as f32 * k) as i32, (s.h as f32 * k) as i32))
}

/// Finds an icon by name in the icon themes.
fn themed(name: &str, theme: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    if name.starts_with('/') {
        return Some(PathBuf::from(name)).filter(|p| p.is_file());
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let roots = [
        format!("{home}/.local/share/icons"),
        format!("{home}/.local/share/flatpak/exports/share/icons"),
        "/var/lib/flatpak/exports/share/icons".into(),
        "/usr/share/icons".into(),
    ];
    for t in [theme, "hicolor", "breeze", "Adwaita"]
        .iter()
        .filter(|t| !t.is_empty())
    {
        for r in &roots {
            let base = Path::new(r).join(t);
            if !base.is_dir() {
                continue;
            }
            for size in [
                "scalable", "256x256", "192x192", "128x128", "512x512", "96x96", "64x64", "48x48",
                "64", "48",
            ] {
                for ext in ["svg", "png"] {
                    let f = format!("{name}.{ext}");
                    if let Some(p) = [
                        base.join(size).join("apps").join(&f),
                        base.join("apps").join(size).join(&f),
                    ]
                    .into_iter()
                    .find(|p| p.is_file())
                    {
                        return Some(p);
                    }
                }
            }
        }
    }
    ["svg", "png"]
        .iter()
        .map(|e| PathBuf::from(format!("/usr/share/pixmaps/{name}.{e}")))
        .find(|p| p.is_file())
}

/// What an app's icon looks like: the same rules as the Qt shell.
pub fn face(app: &App, cfg: &crate::config::Settings, th: &Theme, px: i32) -> Surface {
    let shape = cfg.str("iconShape");
    let pick = cfg.all["icons"].get(&app.id);
    let picked = |k: &str| {
        pick.and_then(|p| p.get(k))
            .and_then(|v| v.as_str())
            .filter(|v| !v.is_empty())
    };
    let crop = cfg.on("cropIcons");
    let clipped = |s: Surface| {
        let mut out = plate(shape, px, 0);
        let (x, y) = ((px - s.w) / 2, (px - s.h) / 2);
        for (i, p) in out.px.iter_mut().enumerate() {
            let (sx, sy) = (i as i32 % px - x, i as i32 / px - y);
            let c = if s.bounds().has(sx as f32, sy as f32) {
                s.at(sx, sy)
            } else {
                0
            };
            *p = crate::draw::surface::scale(c, (*p >> 24) + (*p >> 31));
        }
        out
    };
    if let Some(s) = picked("file").and_then(|f| file(Path::new(f), px, crop)) {
        return if crop { clipped(s) } else { s };
    }
    if cfg.on("themedIcons") {
        let (back, ink) = if th.dark {
            (th.secondary_container, th.on_secondary_container)
        } else {
            (th.primary_container, th.on_primary_container)
        };
        let mut s = plate(shape, px, back);
        middle(
            &mut s,
            &glyph(picked("glyph").unwrap_or(&app.glyph), px / 2, ink),
        );
        return s;
    }
    if pick.is_none()
        && let Some(s) = from_set(cfg.str("iconSet"), &app.id, px)
    {
        // Already a squircle: only a rounder shape has something to cut off.
        return if crop && matches!(shape, "circle" | "cookie") {
            clipped(s)
        } else {
            s
        };
    }
    if pick.is_none()
        && let Some(s) = OWN
            .iter()
            .find(|o| o.0 == app.id)
            .and_then(|o| svg(o.1.as_bytes(), px))
    {
        return if crop { clipped(s) } else { s };
    }
    let color = picked("color")
        .and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
        .or(app.color);
    if let Some(c) = color {
        let mut s = plate(shape, px, c);
        middle(
            &mut s,
            &glyph(picked("glyph").unwrap_or(&app.glyph), px / 2, 0xffffff),
        );
        return s;
    }
    let inner = if crop { px * 68 / 100 } else { px };
    let own = themed(&app.icon, cfg.str("iconTheme"))
        .and_then(|p| file(&p, inner, false))
        .unwrap_or_else(|| glyph(&app.glyph, inner, th.primary));
    if !crop {
        let mut s = Surface::new(px, px);
        middle(&mut s, &own);
        return s;
    }
    let mut s = plate(shape, px, 0xffffff);
    middle(&mut s, &own);
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_glyph_we_use_exists() {
        for g in [
            "search",
            "apps",
            "palette",
            "settings",
            "info",
            "close",
            "folder",
            "add",
            "home",
            "event",
            "calculate",
            "schedule",
            "image",
            "notes",
            "call",
            "chat",
            "mail",
            "language",
            "terminal",
            "music_note",
        ] {
            assert!(path(g).is_some(), "{g}");
            assert!(glyph(g, 24, 0xffffff).px.iter().any(|&p| p != 0), "{g}");
        }
        for (n, t) in OWN {
            assert!(svg(t.as_bytes(), 48).is_some(), "{n}");
        }
        assert_ne!(
            glyph("screenshot", 24, 0xffffff).px,
            glyph("apps", 24, 0xffffff).px
        );
    }

    #[test]
    fn every_set_has_every_app() {
        for (set, _) in SETS {
            let mut seen = vec![];
            for id in OWN.iter().map(|o| o.0).chain([crate::apps::terminal::ID]) {
                let large = from_set(set, id, 192)
                    .unwrap_or_else(|| panic!("{set}: {id}"))
                    .resized(48, 48);
                let s = from_set(set, id, 48).unwrap_or_else(|| panic!("{set}: {id}, small"));
                assert_eq!((s.w, s.h), (48, 48));
                // Both sizes show the same app.
                let far = |a: u32, b: u32| {
                    [0, 8, 16, 24]
                        .iter()
                        .map(|c| (a >> c & 255).abs_diff(b >> c & 255))
                        .sum::<u32>()
                };
                let apart = s.px.iter().zip(&large.px).map(|(a, b)| far(*a, *b));
                assert!(
                    apart.sum::<u32>() / (48 * 48) < 12,
                    "{set}: {id} differs in small"
                );
                // A corner is clear and the middle is not.
                assert_eq!(
                    (s.at(0, 0) >> 24, s.at(24, 24) >> 24),
                    (0, 255),
                    "{set}: {id}"
                );
                assert!(!seen.contains(&s.px), "{set}: {id} looks like another app");
                seen.push(s.px);
            }
        }
        assert!(from_set("classic", "clock", 48).is_none());
        assert!(from_set("own", "firefox", 48).is_none());
    }

    #[test]
    fn apps_wear_the_chosen_set() {
        let mut c = crate::config::Config::load(Path::new("/nonexistent"));
        let th = Theme::new(c.seed(), false, "tonal");
        let app = App {
            id: "clock".into(),
            glyph: "schedule".into(),
            color: Some(0x3f51b5),
            ..Default::default()
        };
        let own = face(&app, &c, &th, 96).px;
        assert_eq!(
            own,
            from_set("own", "clock", 96).unwrap().px,
            "from the start"
        );
        let mut looks = vec![own];
        for set in ["steel", "classic"] {
            c.all.insert("iconSet".into(), set.into());
            looks.push(face(&app, &c, &th, 96).px);
        }
        // A circle cuts the corners off, and someone's own choice for an app comes first.
        c.all.insert("iconSet".into(), "own".into());
        c.all.insert("iconShape".into(), "circle".into());
        looks.push(face(&app, &c, &th, 96).px);
        c.all.insert(
            "icons".into(),
            serde_json::json!({"clock": {"color": "#ff0000"}}),
        );
        looks.push(face(&app, &c, &th, 96).px);
        c.all.insert("themedIcons".into(), true.into());
        looks.push(face(&app, &c, &th, 96).px);
        for (i, l) in looks.iter().enumerate() {
            assert!(!looks[..i].contains(l), "{i}");
        }
    }
}
