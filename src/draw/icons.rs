// SPDX-License-Identifier: AGPL-3.0-or-later
//! The icons of installed apps and the shell's logo; glyphs and plates come from pshell-kit.

use crate::apps::App;
use crate::draw::art::{self, Wear};
use crate::draw::family;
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
    "camera",
    "clock",
    "contacts",
    "converter",
    "editor",
    "files",
    "flick",
    "gallery",
    "messages",
    "mines",
    "monitor",
    "music",
    "notes",
    "phone",
    "recorder",
    "settings",
    "tasks",
    "weather"
);

/// pShell's logo: a harpy eagle. Every kind of device has the same. The toolkit asks for it in the size of a sign
/// on a bright tile; this one has a tile of its own, which covers that.
pub fn logo(_form: &str, px: i32) -> Surface {
    let px = px * 148 / 100;
    let art = include_bytes!("../../data/logos/pshell.webp");
    image::load_from_memory_with_format(art, image::ImageFormat::WebP).map_or_else(
        |_| Surface::new(px, px),
        |i| {
            let i = i.into_rgba8();
            Surface::from_rgba(i.width() as i32, i.height() as i32, &i, false).resized(px, px)
        },
    )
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

/// The icon a running program shows for itself: a file, a name in the folder it brings along, or one of the themes.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn of_a_program(name: &str, folder: &str, px: i32) -> Option<Surface> {
    if name.is_empty() {
        return None;
    }
    let own = (!folder.is_empty() && !name.contains('/')).then(|| {
        let base = Path::new(folder);
        let mut dirs = vec![base.to_owned()];
        for size in ["scalable", "64x64", "48x48", "32x32", "24x24", "22x22"] {
            for kind in ["apps", "status"] {
                dirs.push(base.join("hicolor").join(size).join(kind));
            }
        }
        (dirs.iter())
            .flat_map(|d| ["svg", "png"].map(|e| d.join(format!("{name}.{e}"))))
            .find(|p| p.is_file())
    });
    let there = || {
        ["apps", "status", "panel", "devices"]
            .iter()
            .find_map(|kind| themed_as(name, "", kind))
    };
    file(&own.flatten().or_else(there)?, px, false)
}

/// Finds an icon by name in the icon themes.
fn themed(name: &str, theme: &str) -> Option<PathBuf> {
    themed_as(name, theme, "apps")
}
fn themed_as(name: &str, theme: &str, kind: &str) -> Option<PathBuf> {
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
                        base.join(size).join(kind).join(&f),
                        base.join(kind).join(size).join(&f),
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
    let wear = Wear::of(cfg);
    // A plate in one colour, and with glass in hardly any.
    let plated = |own: u32, sign: u32| {
        let (a, back, sign) = art::plate(wear, own, sign);
        let mut s = plate(shape, px, back);
        for p in s.px.iter_mut() {
            *p = crate::draw::surface::scale(*p, (a * 256.0) as u32);
        }
        (s, sign)
    };
    if let Some(mut s) = picked("file").and_then(|f| file(Path::new(f), px, crop)) {
        art::worn(&mut s, wear);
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
    // A program of someone else's may be called like a picture of ours: only our own wear those by name.
    let ours = app.id == crate::apps::terminal::ID || OWN.iter().any(|o| o.0 == app.id);
    let family = |w: Option<family::Wears>| {
        let (picture, colour) = w.filter(|_| cfg.on("iconFamily"))?;
        art::draw_in(cfg.str("iconForm"), picture, wear, px, colour)
    };
    let art = if pick.is_some() {
        None
    } else if ours {
        art::draw(cfg.str("iconForm"), &app.id, wear, px)
    } else {
        family(family::known(app))
    };
    if let Some(s) = art {
        // Already a squircle: only a rounder shape has something to cut off.
        return if crop && matches!(shape, "circle" | "cookie") {
            clipped(s)
        } else {
            s
        };
    }
    if pick.is_none()
        && let Some(mut s) = OWN
            .iter()
            .find(|o| o.0 == app.id)
            .and_then(|o| svg(o.1.as_bytes(), px))
    {
        art::worn(&mut s, wear);
        return if crop { clipped(s) } else { s };
    }
    let color = picked("color")
        .and_then(|c| u32::from_str_radix(c.trim_start_matches('#'), 16).ok())
        .or(app.color);
    if let Some(c) = color {
        let (mut s, ink) = plated(c, 0xffffff);
        middle(
            &mut s,
            &glyph(picked("glyph").unwrap_or(&app.glyph), px / 2, ink),
        );
        return s;
    }
    let inner = if crop { px * 68 / 100 } else { px };
    let found = themed(&app.icon, cfg.str("iconTheme")).and_then(|p| file(&p, inner, false));
    if found.is_none()
        && pick.is_none()
        && let Some(s) = family(family::guessed(app))
    {
        return if crop && matches!(shape, "circle" | "cookie") {
            clipped(s)
        } else {
            s
        };
    }
    let mut own = found.unwrap_or_else(|| glyph(&app.glyph, inner, th.primary));
    art::worn(&mut own, wear);
    if !crop {
        let mut s = Surface::new(px, px);
        middle(&mut s, &own);
        return s;
    }
    let (mut s, _) = plated(0xffffff, 0);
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
    fn apps_wear_what_was_chosen() {
        let mut c = crate::config::Config::load(Path::new("/nonexistent"));
        let th = Theme::new(c.seed(), false, "tonal");
        let clock = App {
            id: "clock".into(),
            glyph: "schedule".into(),
            color: Some(0x3f51b5),
            ..Default::default()
        };
        // One with only a symbol, and one with nothing at all.
        let sign = App {
            id: "x".into(),
            ..clock.clone()
        };
        let bare = App {
            color: None,
            ..sign.clone()
        };
        assert_eq!(
            face(&clock, &c, &th, 96).px,
            art::draw("carved", "clock", Wear::Own, 96).unwrap().px,
            "from the start"
        );
        let mut looks = vec![];
        let mut look = |c: &crate::config::Config, apps: &[&App]| {
            for app in apps {
                let px = face(app, c, &th, 96).px;
                assert!(!looks.contains(&px), "{} {}", looks.len(), app.id);
                looks.push(px);
            }
        };
        for form in ["carved", "glass", "line", "classic"] {
            c.all.insert("iconForm".into(), form.into());
            for wear in ["own", "clear", "tint"] {
                c.all.insert("iconWear".into(), wear.into());
                look(&c, &[&clock]);
            }
        }
        for wear in ["own", "dark", "clear", "tint"] {
            c.all.insert("iconWear".into(), wear.into());
            look(&c, &[&sign]);
            // A dark plate behind its picture, or a clear one, or one with the tint.
            look(&c, &[&bare]);
        }
        // A circle cuts the corners off, and someone's own choice for an app comes first.
        c.all.insert("iconForm".into(), "carved".into());
        c.all.insert("iconWear".into(), "own".into());
        c.all.insert("iconShape".into(), "circle".into());
        look(&c, &[&clock]);
        c.all.insert(
            "icons".into(),
            serde_json::json!({"clock": {"color": "#ff0000"}}),
        );
        look(&c, &[&clock]);
        c.all.insert("themedIcons".into(), true.into());
        look(&c, &[&clock]);
    }
}
