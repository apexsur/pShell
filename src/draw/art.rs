// SPDX-License-Identifier: AGPL-3.0-or-later
//! The pictures of our own apps. They come without colours: `tools/render` keeps apart how light falls on each
//! point and which part of the icon it belongs to, so that one picture can be put in any colours, or in none.

use crate::config::Settings;
use crate::draw::surface::Surface;
use crate::draw::theme::colour;
use std::sync::{LazyLock, Mutex};

/// What icons wear: their own colours, those on a dark tile, clear glass, or one colour for all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Wear {
    Own,
    Dark,
    Clear,
    Tint { hue: Option<f32>, deep: f32 },
}

/// `iconHue` goes from 0 to 390. The first 30 are grey, or on their slider nobody could go back to steel.
pub const HUES: i32 = 390;
const GREY: i32 = 30;

impl Wear {
    pub fn of(cfg: &Settings) -> Wear {
        match cfg.str("iconWear") {
            "dark" => Wear::Dark,
            "clear" => Wear::Clear,
            "tint" => Wear::Tint {
                hue: hue_at(cfg.int("iconHue", 0, HUES as i64)),
                deep: cfg.int("iconDeep", 0, 100) as f32 / 100.0,
            },
            _ => Wear::Own,
        }
    }
}

pub fn hue_at(v: i32) -> Option<f32> {
    (v >= GREY).then(|| (v - GREY) as f32)
}

/// The colours of one icon: the tile above and below, what matters, the second, dark and paper.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colours {
    pub tile: [u32; 2],
    pub main: u32,
    pub second: u32,
    pub dark: u32,
    pub paper: u32,
}

const fn c(tile: [u32; 2], main: u32, second: u32, dark: u32, paper: u32) -> Colours {
    Colours {
        tile,
        main,
        second,
        dark,
        paper,
    }
}
const INK: u32 = 0x1d2126;
const NIGHT: [u32; 2] = [0x2c3138, 0x14171b];

/// Each app in its own colours: carved, as glass, and the two it keeps on a dark tile.
struct Look {
    id: &'static str,
    carved: Colours,
    glass: Colours,
    dark: [u32; 2],
}
#[rustfmt::skip]
const LOOKS: &[Look] = &[
    Look { id: "calculator", carved: c([0xefe9dd, 0xe6dfd1], 0x30363d, 0xf08c1e, 0xf4f6f8, 0xf4f6f8), glass: c([0x59626d, 0x262b31], 0xdfe6ee, 0xff9a1f, 0x20252b, 0xffffff), dark: [0x515a65, 0xff9a2e] },
    Look { id: "calendar", carved: c([0xeceff3, 0xdfe4e9], 0xffffff, 0xe0382a, INK, 0xffffff), glass: c([0xffffff, 0xd5dce4], 0xffffff, 0xf0402f, 0x4a535e, 0xffffff), dark: [0xe9edf1, 0xff5546] },
    Look { id: "camera", carved: c([0x37474f, 0x263238], 0xf4f6f8, 0x4aa8e0, INK, 0xffffff), glass: c([0x7b8fa3, 0x2c3a48], 0xffffff, 0x9adcff, 0x1c2733, 0xffffff), dark: [0xe9edf1, 0x5cc0f5] },
    Look { id: "clock", carved: c([0x282d34, 0x1c2025], 0xf4f6f8, 0xe0382a, INK, 0xffffff), glass: c([0x4b5563, 0x14171c], 0xf2f6fa, 0xff5a3c, 0x15181c, 0xffffff), dark: [0xe9edf1, 0xff5546] },
    Look { id: "files", carved: c([0x3a68f4, 0x2553e6], 0xf2f5ff, 0x8fabff, INK, 0xffffff), glass: c([0x58a6ff, 0x1746e0], 0xffffff, 0xcfe0ff, 0x1746e0, 0xffffff), dark: [0x5b86ff, 0xb9ccff] },
    Look { id: "flick", carved: c([0xf26437, 0xe85229], 0xfff7f2, 0x9a3116, 0xd8431c, 0xffffff), glass: c([0xff9a4d, 0xe0301e], 0xffffff, 0xffe0cc, 0xe8461f, 0xffffff), dark: [0xff6a3c, 0xffc2a8] },
    Look { id: "gallery", carved: c([0xc4dcf8, 0xb3cff0], 0x1f8f63, 0x7cc9a6, INK, 0xf8b133), glass: c([0x7cc4ff, 0x2a62e8], 0xffffff, 0xd8f0ff, 0x1746e0, 0xffd34d), dark: [0x35c48d, 0x2c7f64] },
    Look { id: "messages", carved: c([0xdff5e7, 0xd0ecdb], 0x1fa06d, 0x8fdcbb, 0xf4fffa, 0xffffff), glass: c([0x6fe39a, 0x0f9e5c], 0xffffff, 0xdcffe9, 0x12a05e, 0xffffff), dark: [0x35cf8c, 0xb4f0d3] },
    Look { id: "monitor", carved: c([0x12a08c, 0x078575], 0xf2fffc, 0x067a6b, INK, 0xffffff), glass: c([0x5fe0c8, 0x08796c], 0xffffff, 0x056457, 0x056457, 0xffffff), dark: [0x2fcbb4, 0xeafffb] },
    Look { id: "music", carved: c([0xe23a46, 0xd42532], 0xfff4f3, 0xffb3ad, INK, 0xffffff), glass: c([0xff7a7a, 0xd3163c], 0xffffff, 0xffd8d8, 0xd3163c, 0xffffff), dark: [0xff5562, 0xffb3ad] },
    Look { id: "notes", carved: c([0xf8b338, 0xf0a221], 0xfffaf0, 0x3a2a18, 0xc9a878, 0xffe2b0), glass: c([0xffd451, 0xf28a14], 0xffffff, 0x4a2c10, 0xe08a1c, 0xffffff), dark: [0xf7b53c, 0xe9edf1] },
    Look { id: "phone", carved: c([0x26b267, 0x1a9a57], 0xf3fff8, 0xa4ecce, INK, 0xffffff), glass: c([0x7bea8c, 0x0d9b4e], 0xffffff, 0xd9ffe3, 0x0d9b4e, 0xffffff), dark: [0x2fd07a, 0xa4ecce] },
    Look { id: "recorder", carved: c([0xf4f1ee, 0xe8e3de], 0xd9342b, 0x59626d, 0xffe3e0, 0xffffff), glass: c([0xff8a7a, 0xc21f2b], 0xffffff, 0xffdcd8, 0xc21f2b, 0xffffff), dark: [0xff5a4f, 0xe9edf1] },
    Look { id: "settings", carved: c([0xb1bdca, 0x9fadbb], 0x2a3037, 0x66788a, INK, 0xffffff), glass: c([0xb5c2d0, 0x5d6a79], 0xffffff, 0xf4f8fc, 0x38424d, 0xffffff), dark: [0xb9c5d1, 0x7f8f9f] },
    Look { id: "weather", carved: c([0x4aa3f0, 0x2b86e0], 0xf6faff, 0xd6e8fb, INK, 0xffc233), glass: c([0x7cc8ff, 0x1d62dc], 0xffffff, 0xd8f0ff, 0x1746e0, 0xffd34d), dark: [0xe9edf1, 0x7cc4ff] },
    Look { id: "contacts", carved: c([0x1799a6, 0x0a7f8c], 0xf2fdff, 0x0b7f8c, INK, 0xffc24a), glass: c([0x5fdfe6, 0x087a88], 0xffffff, 0xc4f7fa, 0x087a88, 0xffd34d), dark: [0x35c4d2, 0xb9f1f6] },
    Look { id: "tasks", carved: c([0x7a5cf0, 0x6242dd], 0xf7f4ff, 0x5a37d6, INK, 0xffffff), glass: c([0xa58bff, 0x4c25cf], 0xffffff, 0x4c25cf, 0x4c25cf, 0xffffff), dark: [0x9a80ff, 0x1d2126] },
    Look { id: "editor", carved: c([0x37474f, 0x263238], 0xf4f6f8, 0x4ddbb5, INK, 0xffffff), glass: c([0x7d95a5, 0x22323b], 0xffffff, 0x7dffdd, 0x22323b, 0xffffff), dark: [0xe9edf1, 0x4ddbb5] },
    Look { id: "converter", carved: c([0xf4f1ee, 0xe8e3de], 0x2f6fe4, 0xf08c1e, INK, 0xffffff), glass: c([0xffb37a, 0xc4521a], 0xffffff, 0xffe6b8, 0xc4521a, 0xffffff), dark: [0x5b9bff, 0xff9a2e] },
    Look { id: "mines", carved: c([0x9fb0bf, 0x8c9eae], 0x262b31, 0xe0382a, INK, 0xffffff), glass: c([0xaebdca, 0x4d5c6b], 0x20262c, 0xff5a3c, 0x15181c, 0xffffff), dark: [0xb9c5d1, 0xff5546] },
    Look { id: "browser", carved: c([0x3b86f0, 0x1f69dc], 0xf4f8ff, 0x2a6fe0, INK, 0xffffff), glass: c([0x72b6ff, 0x1650d8], 0xffffff, 0x1650d8, 0x1650d8, 0xffffff), dark: [0x5b9bff, 0x1d2126] },
    Look { id: "mail", carved: c([0x2f7fe8, 0x1a66d0], 0xf4f8ff, 0x7fb0f2, INK, 0xffffff), glass: c([0x72b6ff, 0x1650d8], 0xffffff, 0x3b7de8, 0x1650d8, 0xffffff), dark: [0x5b9bff, 0x1d2126] },
    Look { id: "video", carved: c([0x6f55c8, 0x5a3fb5], 0xf6f3ff, 0xe3dbfb, 0x2a1c5c, 0xffffff), glass: c([0xa58bff, 0x4c25cf], 0xffffff, 0xe3d9ff, 0x4c25cf, 0xffffff), dark: [0x9a80ff, 0xe9edf1] },
    Look { id: "writer", carved: c([0x2f86de, 0x1a6cc6], 0xf6faff, 0x8cc0f5, 0x44546a, 0xffffff), glass: c([0x72bcff, 0x1558c8], 0xffffff, 0x3d8cf0, 0x1558c8, 0xffffff), dark: [0x5bb0ff, 0x1d2126] },
    Look { id: "sheet", carved: c([0x2ca05a, 0x1c8848], 0xf5fff9, 0x7fd3a0, 0x44546a, 0xffffff), glass: c([0x6fe39a, 0x0c8a48], 0xffffff, 0x24b063, 0x0c8a48, 0xffffff), dark: [0x35cf7c, 0x1d2126] },
    Look { id: "slides", carved: c([0xec6a35, 0xd85220], 0xfff8f4, 0xd85220, INK, 0xffb52e), glass: c([0xffa35c, 0xd8431c], 0xffffff, 0xd8431c, 0xd8431c, 0xffb52e), dark: [0xff7a45, 0x1d2126] },
    Look { id: "store", carved: c([0x3f8cf0, 0x246fdc], 0xf5f9ff, 0x9cc6fb, INK, 0xffffff), glass: c([0x7cc0ff, 0x1a55d8], 0xffffff, 0xd8ebff, 0x1a55d8, 0xffffff), dark: [0x5b9bff, 0xb9d4ff] },
    Look { id: "games", carved: c([0x9a4bc4, 0x8234ad], 0xfaf4ff, 0xff7a5c, 0x3a2150, 0x4fd1a5), glass: c([0xd08bff, 0x7a22b8], 0xffffff, 0xff6a4a, 0x5c1690, 0x2fc48f), dark: [0xc07af0, 0xff7a5c] },
    Look { id: "paint", carved: c([0x5c5346, 0x494136], 0xfbf4e8, 0xe8452f, 0x2f6fe4, 0xf5b02e), glass: c([0xb59f80, 0x4a3d2c], 0xffffff, 0xf0503a, 0x2f6fe4, 0xffc233), dark: [0xe9edf1, 0xff6a4a] },
    Look { id: "code", carved: c([0x2f7fd6, 0x1b66bd], 0xf4f9ff, 0x9fd0ff, INK, 0xffffff), glass: c([0x66b4ff, 0x1450b8], 0xffffff, 0xcfe8ff, 0x1450b8, 0xffffff), dark: [0x5bb0ff, 0xe9edf1] },
    Look { id: "books", carved: c([0x9a6233, 0x824e24], 0xfff8ec, 0x5f3615, INK, 0xe0382a), glass: c([0xe0a56a, 0x7a4418], 0xffffff, 0xffe2c0, 0x7a4418, 0xff5a3c), dark: [0xe0a56a, 0xe9edf1] },
    Look { id: "key", carved: c([0x2c8f57, 0x1c7844], 0xfff6dc, 0xffd873, INK, 0xffffff), glass: c([0x72dc9c, 0x0d7a42], 0xffffff, 0xd9ffe3, 0x0d7a42, 0xffffff), dark: [0xf5c95a, 0xe9edf1] },
    Look { id: "maps", carved: c([0x3aa85c, 0x269048], 0xe8452f, 0xf0fbf2, 0x5a1a10, 0xffffff), glass: c([0x7fe39a, 0x149048], 0xf0452f, 0xffffff, 0xffffff, 0xffffff), dark: [0xff6a55, 0x9fe0b4] },
    Look { id: "download", carved: c([0x2f86de, 0x1a6cc6], 0xf6faff, 0xa9d2f8, INK, 0xffffff), glass: c([0x72bcff, 0x1558c8], 0xffffff, 0xd8ebff, 0x1558c8, 0xffffff), dark: [0x5bb0ff, 0xe9edf1] },
    Look { id: "terminal", carved: c(NIGHT, 0xe4eaf0, 0xf5b02e, INK, 0xffffff), glass: c([0x3b434e, 0x0e1013], 0xe4ebf2, 0xffa928, INK, 0xffffff), dark: [0xe4eaf0, 0xf5b02e] },
];

/// One hue from light to dark. What lies on the tile is always far from it.
/// All icons ask for the same one, and finding a colour takes longer than drawing with it: the last is kept.
pub fn tinted(hue: Option<f32>, deep: f32) -> Colours {
    type Last = (Option<f32>, f32, Colours);
    static LAST: Mutex<Option<Last>> = Mutex::new(None);
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((h, d, c)) = *last
        && (h, d) == (hue, deep)
    {
        return c;
    }
    let c = mixed(hue, deep);
    *last = Some((hue, deep, c));
    c
}

fn of(hue: Option<f32>, tone: f32, strong: f32) -> u32 {
    let chroma = hue.map_or(5.0, |_| 44.0 * strong);
    colour(hue.unwrap_or(245.0) as f64, chroma as f64, tone as f64)
}
/// The lower end of its tile alone.
pub fn tile_of(hue: Option<f32>, deep: f32) -> u32 {
    of(hue, (87.0 - 80.0 * deep).max(6.0), 1.0)
}

fn mixed(hue: Option<f32>, deep: f32) -> Colours {
    let of = |tone, strong| of(hue, tone, strong);
    let tone = 92.0 - 80.0 * deep.clamp(0.0, 1.0);
    let tile = [of(tone + 4.0, 0.9), tile_of(hue, deep.clamp(0.0, 1.0))];
    if tone > 54.0 {
        // The closer to the middle, the darker the sign has to be.
        let near = ((76.0 - tone) / 22.0).clamp(0.0, 1.0);
        c(
            tile,
            of(27.0 - 15.0 * near, 1.0),
            of(50.0 - 20.0 * near, 1.1),
            of(95.0, 0.4),
            of(97.0, 0.2),
        )
    } else {
        // On a dark tile the colour is in what lies on it.
        let far = (40.0 - tone).max(0.0) / 28.0;
        c(
            tile,
            of(95.0 - 13.0 * far, 0.35 + 0.75 * far),
            of(74.0 - 14.0 * far, 1.0),
            of(16.0, 0.6),
            of(96.0, 0.25),
        )
    }
}

fn look_of(id: &str) -> Option<&'static Look> {
    LOOKS.iter().find(|l| l.id == id)
}

fn colours(form: &str, l: &Look, wear: Wear) -> Colours {
    match wear {
        Wear::Tint { hue, deep } => {
            let t = tinted(hue, deep);
            // White lines would be lost on a light tile.
            let paper = if form == "line" { t.second } else { t.paper };
            Colours { paper, ..t }
        }
        Wear::Dark => Colours {
            tile: NIGHT,
            main: l.dark[0],
            second: l.dark[1],
            dark: 0x14171b,
            paper: 0xf4f6f8,
        },
        _ => match form {
            "carved" => l.carved,
            "glass" => l.glass,
            // Lines are light on dark steel, with one thing in the app's colour.
            _ => {
                let grey = matches!(
                    l.id,
                    "calculator" | "calendar" | "clock" | "settings" | "terminal"
                );
                c(
                    NIGHT,
                    0xe9eef3,
                    if grey { l.dark[1] } else { l.dark[0] },
                    0xe9eef3,
                    0xffc24a,
                )
            }
        },
    }
}

macro_rules! forms {
    ($($form:literal: $($n:literal)*;)*) => { &[$(($form, &[$(($n, [
        include_bytes!(concat!("../../data/icons/", $form, "/small/", $n, ".webp")),
        include_bytes!(concat!("../../data/icons/", $form, "/", $n, ".webp")),
    ])),*])),*] };
}
/// Every picture is there twice: 128 pixels wide, which a slow device unpacks in a quarter of the time, and 256.
type Form = [(&'static str, [&'static [u8]; 2])];
pub const FORMS: &[(&str, &Form)] = forms!(
    "carved": "calculator" "calendar" "camera" "clock" "files" "flick" "gallery" "messages" "monitor" "music" "notes" "phone" "recorder" "settings" "weather" "contacts" "tasks" "editor" "converter" "mines" "browser" "mail" "video" "writer" "sheet" "slides" "store" "games" "paint" "code" "books" "key" "maps" "download";
    "glass": "calculator" "calendar" "camera" "clock" "files" "flick" "gallery" "messages" "monitor" "music" "notes" "phone" "recorder" "settings" "terminal" "weather" "contacts" "tasks" "editor" "converter" "mines" "browser" "mail" "video" "writer" "sheet" "slides" "store" "games" "paint" "code" "books" "key" "maps" "download";
    "line": "calculator" "calendar" "camera" "clock" "files" "flick" "gallery" "messages" "monitor" "music" "notes" "phone" "recorder" "settings" "terminal" "weather" "contacts" "tasks" "editor" "converter" "mines" "browser" "mail" "video" "writer" "sheet" "slides" "store" "games" "paint" "code" "books" "key" "maps" "download";
);
const ARARA: [&[u8]; 2] = [
    include_bytes!("../../data/icons/arara-small.webp"),
    include_bytes!("../../data/icons/arara.webp"),
];

/// A picture in one size: light, shine, and how much is of the main, second, dark and paper part, one byte each.
type Parts = std::sync::Arc<Vec<[u8; 6]>>;

fn parts(form: &str, id: &str, px: i32) -> Option<Parts> {
    type Made = (&'static str, &'static str, i32, Parts);
    static MADE: Mutex<Vec<Made>> = Mutex::new(vec![]);
    let (form, all) = FORMS.iter().find(|f| f.0 == form)?;
    let (id, art) = all.iter().find(|a| a.0 == id)?;
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(m) = made.iter().find(|m| (m.0, m.1, m.2) == (*form, *id, px)) {
        return Some(m.3.clone());
    }
    let i = image::load_from_memory_with_format(art[(px > 128) as usize], image::ImageFormat::WebP)
        .ok()?
        .into_luma8();
    let (w, n) = (i.width(), px as u32);
    let mut out = vec![[0; 6]; (px * px) as usize];
    for k in 0..6 {
        use image::imageops::{FilterType::Triangle, crop_imm, resize};
        let one = resize(&crop_imm(&i, 0, w * k, w, w).to_image(), n, n, Triangle);
        for (o, p) in out.iter_mut().zip(one.pixels()) {
            o[k as usize] = p.0[0];
        }
    }
    // Home and the settings each have their size, and there is one of each style to choose from.
    if made.len() >= 48 {
        made.remove(0);
    }
    let out = Parts::new(out);
    made.push((form, id, px, out.clone()));
    Some(out)
}

fn light(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| {
        let v = (c >> s & 255) as f32 / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    })
}
const STEPS: usize = 4096;
/// From light to a byte: as it is, and as film sees it, which never burns out.
static BYTES: LazyLock<[Vec<u8>; 2]> = LazyLock::new(|| {
    let byte = |v: f32| {
        let v = v.clamp(0.0, 1.0);
        let v = if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        };
        (v * 255.0 + 0.5) as u8
    };
    let film = |x: f32| x * (2.51 * x + 0.03) / (x * (2.43 * x + 0.59) + 0.14);
    let at = |i: usize| i as f32 / (STEPS - 1) as f32;
    [
        (0..STEPS).map(|i| byte(at(i))).collect(),
        // Up to three times white, with more of the steps where it is dark.
        (0..STEPS)
            .map(|i| byte(film(at(i) * at(i) * 3.0)))
            .collect(),
    ]
});

/// How far a point is inside the tile, in halves of its width, and how much its edge there looks at the light.
fn tile(x: i32, y: i32, px: i32) -> (f32, f32) {
    let at = |v: i32| (v as f32 + 0.5) / px as f32 * 2.0 - 1.0;
    let (qx, qy) = (at(x), at(y));
    let (u, v) = (qx.abs().powi(4) * qx.abs(), qy.abs().powi(4) * qy.abs());
    let r = (u + v).powf(0.2);
    let (gx, gy) = (qx.powi(3) * qx.abs(), qy.powi(3) * qy.abs());
    let long = gx.hypot(gy).max(1e-6);
    (0.968 - r, ((-0.45 * gx - 0.89 * gy) / long).abs())
}

/// How glass lies on what is behind it: a little darker, or white signs would be lost on snow.
const VEIL: (u32, f32) = (0x39424d, 0.34);

/// One of our apps in a form and in what it wears. None when there is no such picture.
pub fn draw(form: &str, id: &str, wear: Wear, px: i32) -> Option<Surface> {
    draw_in(form, id, wear, px, None)
}
/// The same on a tile of another colour: two browsers have one picture and are still told apart.
pub fn draw_in(form: &str, id: &str, wear: Wear, px: i32, own: Option<u32>) -> Option<Surface> {
    let id = if id == crate::apps::terminal::ID {
        "terminal"
    } else {
        id
    };
    let l = look_of(id)?;
    if form == "carved" && id == "terminal" && own.is_none() {
        // Arara has its own.
        let i = image::load_from_memory_with_format(
            ARARA[(px > 128) as usize],
            image::ImageFormat::WebP,
        )
        .ok()?
        .into_rgba8();
        let mut s =
            Surface::from_rgba(i.width() as i32, i.height() as i32, &i, false).resized(px, px);
        // Its steel is as bright as the others' white, and its tile gets the light theirs get.
        let flat = |c: u32| {
            light(c).iter().fold(0, |all, v| {
                let v = (v * FLAT * 1.12 / 3.0).min(1.0).sqrt();
                all << 8 | BYTES[1][(v * (STEPS - 1) as f32) as usize] as u32
            })
        };
        let from_to = match wear {
            Wear::Tint { hue, deep } => {
                let t = tinted(hue, deep);
                Some((flat(t.tile[1]), flat(t.main)))
            }
            Wear::Clear => Some((0, 0)),
            _ => None,
        };
        if let Some(c) = from_to {
            recolour(&mut s, c, wear == Wear::Clear, 1.5);
        }
        shape(&mut s);
        return Some(s);
    }
    let parts = parts(form, id, px)?;
    if wear == Wear::Clear {
        return Some(clear(&parts, form, px));
    }
    let film = form == "carved";
    let mut c = colours(form, l, wear);
    if let (Some(own), Wear::Own | Wear::Dark) = (own, wear) {
        coloured(&mut c, form, own, wear, l.id);
    }
    let of = [c.main, c.second, c.dark, c.paper].map(light);
    let (top, low) = (light(c.tile[0]), light(c.tile[1]));
    let table = &BYTES[film as usize];
    let mut out = Surface::new(px, px);
    for (i, (o, p)) in out.px.iter_mut().zip(parts.iter()).enumerate() {
        let down = (i as i32 / px) as f32 / px as f32;
        let root = |v: u8| (v as f32 / 255.0).powi(2);
        let (lit, shine) = (root(p[0]) * 2.5, root(p[1]));
        let part = [p[2], p[3], p[4], p[5]].map(|v| v as f32 / 255.0);
        let rest = (1.0 - part.iter().sum::<f32>()).max(0.0);
        let mut c = 0xff;
        for k in 0..3 {
            let own = rest * (top[k] + (low[k] - top[k]) * down)
                + part.iter().zip(&of).map(|(p, o)| p * o[k]).sum::<f32>();
            let v = if film {
                ((own * lit + shine) * 1.12 / 3.0).min(1.0).sqrt()
            } else {
                let v = (own * lit).min(1.0);
                v + shine * (1.0 - v)
            };
            c = c << 8 | table[(v.min(1.0) * (STEPS - 1) as f32) as usize] as u32;
        }
        *o = c;
    }
    shape(&mut out);
    Some(out)
}

/// Puts a colour under a picture, and lets what is on it be seen there.
fn coloured(c: &mut Colours, form: &str, own: u32, wear: Wear, id: &str) {
    use pshell_kit::pen::mix;
    let bright = mix(own, 0xffffff, 0.35);
    if form == "line" {
        return c.second = bright;
    }
    if wear == Wear::Dark {
        return (c.main, c.second) = (bright, 0xe9edf1);
    }
    let before = c.tile[1];
    c.tile = match form {
        "glass" => [mix(own, 0xffffff, 0.38), mix(own, 0, 0.12)],
        _ => [mix(own, 0xffffff, 0.10), own],
    };
    // White lies well on all of these, and what was the tile's own colour is the new one's.
    let near = |a: u32, b: u32| {
        [16, 8, 0]
            .iter()
            .all(|s| (a >> s & 255).abs_diff(b >> s & 255) < 40)
    };
    if id != "maps" && [16, 8, 0].iter().map(|s| c.main >> s & 255).sum::<u32>() < 600 {
        c.main = 0xf4f6f8;
    }
    if near(c.second, before) || near(c.second, own) {
        c.second = own;
    }
    if near(c.dark, before) {
        c.dark = own;
    }
}

/// Cuts a picture to the tile all of these have.
fn shape(s: &mut Surface) {
    let px = s.w;
    for (i, p) in s.px.iter_mut().enumerate() {
        let (inside, _) = tile(i as i32 % px, i as i32 / px, px);
        let a = (inside * px as f32 * 0.5 + 0.5).clamp(0.0, 1.0);
        *p = crate::draw::surface::scale(*p, (a * 256.0) as u32);
    }
}

/// White and black light on glass, as one premultiplied pixel.
fn pane(rgb: [f32; 3], a: f32) -> u32 {
    let a = a.clamp(0.0, 1.0);
    let byte = |v: f32| (v.clamp(0.0, a) * 255.0 + 0.5) as u32;
    byte(a) << 24 | byte(rgb[0]) << 16 | byte(rgb[1]) << 8 | byte(rgb[2])
}

fn clear(parts: &Parts, form: &str, px: i32) -> Surface {
    let slate = [16, 8, 0].map(|s| (VEIL.0 >> s & 255) as f32 / 255.0);
    let carved = form == "carved";
    let mut out = Surface::new(px, px);
    for (i, (o, p)) in out.px.iter_mut().zip(parts.iter()).enumerate() {
        let (inside, facing) = tile(i as i32 % px, i as i32 / px, px);
        let [lit, shine, main, second, dark, paper] = p.map(|v| v as f32 / 255.0);
        // What a flat place gets is 1: less is shade and more is light.
        let lit = lit * lit * 2.5 / if carved { FLAT } else { 1.0 };
        let sign = 0.96 * main + 0.58 * second + paper;
        let bare = (1.0 - main - second - dark - paper).max(0.0);
        let shade = (1.0 - lit).clamp(0.0, 1.0);
        // The rim, brighter where it looks at the light.
        let edge = (1.0 - inside * px as f32 * 0.5 / (px as f32 * 0.016).max(1.0)).clamp(0.0, 1.0);
        let gleam =
            (edge * (0.12 + 0.62 * facing.powi(3))).max(if carved { 0.0 } else { shine * 0.8 });
        let under = bare * (VEIL.1 + (1.0 - VEIL.1) * 0.55 * shade) + dark * 0.62;
        let white = sign * (1.0 - 0.55 * shade);
        let a = under + sign;
        let (a, g) = (a + gleam * (1.0 - a), gleam);
        *o = pane(
            slate.map(|s| (under * s * (1.0 - shade) + white) * (1.0 - g) + g),
            a,
        );
    }
    shape(&mut out);
    out
}
/// How much light a flat place of a carved picture gets.
const FLAT: f32 = 0.52;

/// Puts one colour, or none, on a picture that comes with its own: from its dark to its light.
pub fn worn(s: &mut Surface, wear: Wear) {
    let c = match wear {
        Wear::Own | Wear::Dark => return,
        Wear::Clear => (0, 0),
        Wear::Tint { hue, deep } => {
            let c = tinted(hue, deep);
            (c.tile[1], c.main)
        }
    };
    recolour(s, c, wear == Wear::Clear, 1.0);
}

fn recolour(s: &mut Surface, (from, to): (u32, u32), clear: bool, gain: f32) {
    for p in s.px.iter_mut() {
        let a = *p >> 24;
        if a == 0 {
            continue;
        }
        let (r, g, b) = (*p >> 16 & 255, *p >> 8 & 255, *p & 255);
        let y = (((r * 54 + g * 183 + b * 19) / a) as f32 * gain).min(256.0) as u32;
        if clear {
            let (a, y) = (a as f32 / 255.0, y as f32 / 256.0);
            let v = VEIL.1 + (0.97 - VEIL.1) * y;
            let slate = [16, 8, 0].map(|s| (VEIL.0 >> s & 255) as f32 / 255.0);
            *p = pane(slate.map(|s| a * v * (s + (1.0 - s) * y)), a * v);
        } else {
            let mix =
                |s: u32| ((from >> s & 255) * (256 - y) + (to >> s & 255) * y) / 256 * a / 255;
            *p = a << 24 | mix(16) << 16 | mix(8) << 8 | mix(0);
        }
    }
}

/// The colours of a plate and of the sign on it, for apps that only have a symbol or a picture without a tile.
/// The first says how much one sees of the plate.
pub fn plate(wear: Wear, own: u32, sign: u32) -> (f32, u32, u32) {
    match wear {
        Wear::Own => (1.0, own, sign),
        Wear::Dark => (1.0, 0x20252b, if own == 0xffffff { sign } else { own }),
        Wear::Clear => (VEIL.1, VEIL.0, 0xffffff),
        Wear::Tint { hue, deep } => {
            let c = tinted(hue, deep);
            (1.0, c.tile[0], c.main)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_has_every_app() {
        assert!(draw("carved", "unheard", Wear::Own, 48).is_none());
        assert!(draw("classic", "clock", Wear::Own, 48).is_none());
        for (form, _) in FORMS {
            let mut seen = vec![];
            for l in LOOKS {
                let what = format!("{form}: {}", l.id);
                let of = |px| draw(form, l.id, Wear::Own, px).unwrap_or_else(|| panic!("{what}"));
                let (s, large) = (of(48), of(192).resized(48, 48));
                assert_eq!((s.w, s.h), (48, 48));
                // Both sizes show the same app.
                let far = |a: u32, b: u32| {
                    let one = |c: u32| (a >> c & 255).abs_diff(b >> c & 255);
                    one(0) + one(8) + one(16) + one(24)
                };
                let apart: u32 = s.px.iter().zip(&large.px).map(|(a, b)| far(*a, *b)).sum();
                // Thin lines are never quite the same.
                let most = if *form == "line" { 28 } else { 16 };
                let apart = apart / (48 * 48);
                assert!(apart < most, "{what} differs in small: {apart}");
                // A corner is clear and the middle is not.
                assert_eq!((s.at(0, 0) >> 24, s.at(24, 24) >> 24), (0, 255), "{what}");
                assert!(!seen.contains(&s.px), "{what} looks like another app");
                seen.push(s.px);
            }
        }
    }

    #[test]
    fn glass_lets_through() {
        for (form, _) in FORMS {
            for l in LOOKS {
                let s = draw(form, l.id, Wear::Clear, 64).unwrap();
                let a: Vec<u32> = s.px.iter().map(|p| p >> 24).collect();
                let part = |f: &dyn Fn(u32) -> bool| {
                    a.iter().filter(|a| f(**a)).count() as f32 / a.len() as f32
                };
                assert!(part(&|a| a > 60 && a < 170) > 0.2, "{form}: {}", l.id);
                assert!(part(&|a| a > 175) > 0.03, "{form}: {} has no sign", l.id);
                // No channel is more than its opacity, or it would not be a colour.
                assert!(s.px.iter().all(|p| {
                    let a = p >> 24;
                    (p >> 16 & 255) <= a && (p >> 8 & 255) <= a && (p & 255) <= a
                }));
            }
        }
    }

    /// What lies on a tile can be told from it, in every tint.
    #[test]
    fn a_tint_can_be_read() {
        let bright = |c: u32| {
            let [r, g, b] = light(c);
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        for hue in (0..=HUES).step_by(15) {
            for deep in 0..=20 {
                let c = tinted(hue_at(hue), deep as f32 / 20.0);
                for tile in c.tile {
                    let (a, b) = (bright(tile), bright(c.main));
                    let far = a.max(b) / a.min(b);
                    assert!(far > 2.9, "hue {hue}, {deep} of 20: {far:.2}");
                }
            }
        }
    }
}
