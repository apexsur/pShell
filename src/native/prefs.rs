// SPDX-License-Identifier: AGPL-3.0-or-later
//! The pages of Settings. Most of them are only a table: see [`page`].

use super::storage::{self as disk, bytes};
use super::*;
use crate::apps::App as Program;
use crate::apps::remove::{self, Source};
use crate::config;
use crate::display::Mode;
use crate::draw::signs;
use crate::draw::surface::Rect;
use crate::draw::theme::Theme;
use crate::launcher::{Change, cutout};
use crate::services::about::{self, Group};
use crate::services::blue::{self, Gadget};
use crate::services::boards;
use crate::services::fonts::{self, Family};
use crate::services::mixer;
use crate::services::sounds;
use crate::services::wifi::{self, Kind, Net};
use crate::tongue;
use crate::users::lock::{Method, Vault};
use crate::users::people::{self, Person};
use std::collections::HashSet;

/// What a page is made of.
enum P {
    Head(&'static str),
    Say(&'static str),
    /// Setting, glyph, title, text below.
    Switch(&'static str, &'static str, &'static str, &'static str),
    /// Setting, title, and what it can be.
    Pick(
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
    ),
    /// Setting, title, smallest, largest, step, unit.
    Range(&'static str, &'static str, f32, f32, f32, Unit),
    Light,
    /// The way to the page with the fonts, and to the one with the layouts of real keyboards.
    Fonts,
    Boards,
    /// How large everything is drawn, and the modes of the display.
    Sizes,
    Modes,
    Volume,
    Sounds,
    Seeds,
    Wallpapers,
    Cutouts,
    Tiles,
    /// Setting, and the signs of the status bar it can be.
    Signs(&'static str, &'static [(&'static str, &'static str)]),
    Page(&'static str, &'static str, &'static str, &'static str),
}
#[derive(Clone, Copy)]
enum Unit {
    Percent,
    Dp,
    Plain,
    Time,
}
use P::*;
use Unit::*;

const SLEEP: &[(&str, &str)] = &[
    ("0", "Never"),
    ("30", "30 seconds"),
    ("120", "2 minutes"),
    ("300", "5 minutes"),
    ("900", "15 minutes"),
];
/// Seconds after the screen went off.
const DELAYS: [(i64, &str); 6] = [
    (0, "Every time"),
    (60, "After 1 minute"),
    (300, "After 5 minutes"),
    (900, "After 15 minutes"),
    (1800, "After 30 minutes"),
    (3600, "After an hour"),
];
const SEEDS: [(&str, u32); 10] = [
    ("Blue", 0x4285f4),
    ("Teal", 0x00897b),
    ("Green", 0x3c7d3f),
    ("Lime", 0x827717),
    ("Amber", 0xb26a00),
    ("Orange", 0xe37400),
    ("Red", 0xc5221f),
    ("Rose", 0xd81b60),
    ("Purple", 0x8e24aa),
    ("Indigo", 0x3f51b5),
];
/// Quick settings tiles: name in the settings, name on the screen, glyph.
const TILES: [(&str, &str, &str); 13] = [
    ("wifi", "Wi-Fi", "wifi"),
    ("bluetooth", "Bluetooth", "bluetooth"),
    ("airplane", "Airplane mode", "flight"),
    ("dnd", "Do not disturb", "do_not_disturb_on"),
    ("torch", "Torch", "bolt"),
    ("rotate", "Auto-rotate", "screen_rotation"),
    ("night", "Night light", "bedtime"),
    ("awake", "Stay awake", "light_mode"),
    ("shot", "Screenshot", "screenshot"),
    ("lock", "Lock", "lock"),
    ("desktop", "Desktop mode", "computer"),
    ("dark", "Dark theme", "dark_mode"),
    ("themed", "Themed icons", "palette"),
];
/// Glyphs offered for an app's icon.
const GLYPHS: [&str; 36] = [
    "apps",
    "home",
    "search",
    "settings",
    "folder",
    "image",
    "notes",
    "event",
    "calculate",
    "schedule",
    "call",
    "chat",
    "mail",
    "language",
    "terminal",
    "music_note",
    "photo_camera",
    "android",
    "star",
    "palette",
    "bolt",
    "lock",
    "person",
    "group",
    "keyboard",
    "smartphone",
    "wifi",
    "bluetooth",
    "notifications",
    "flight",
    "light_mode",
    "dark_mode",
    "timer",
    "favorite",
    "play_arrow",
    "info",
];

fn page(name: &str) -> (&'static str, &'static [P]) {
    match name {
        "Display" => (
            "Display",
            &[
                Head("Brightness"),
                Light,
                Switch(
                    "autoBright",
                    "light_mode",
                    "Automatic",
                    "Follows the light around. Move the slider to correct it.",
                ),
                Head("Size"),
                Sizes,
                Modes,
                Head("Screen"),
                Range(
                    "screenTimeout",
                    "Turn the screen off after",
                    0.0,
                    600.0,
                    15.0,
                    Time,
                ),
                Pick("sleepAfter", "Sleep after the screen turns off", SLEEP),
                Switch(
                    "powerSleeps",
                    "power_settings_new",
                    "Sleep with the power button",
                    "Otherwise it only turns the screen off",
                ),
                Pick(
                    "wakeTaps",
                    "Wake by touch",
                    &[("0", "Off"), ("1", "One tap"), ("2", "Two taps")],
                ),
                Say("Only where the screen still feels touch while it is dark."),
                Switch(
                    "autoRotate",
                    "screen_rotation",
                    "Auto-rotate",
                    "Turn the picture with the device. Off keeps it as it is now.",
                ),
                Switch("dark", "dark_mode", "Dark theme", ""),
                Switch(
                    "blur",
                    "blur_on",
                    "Blur",
                    "Behind the app list. Off is faster on older devices",
                ),
                Head("Night light"),
                Switch(
                    "nightLight",
                    "bedtime",
                    "Warm colours",
                    "Less blue, easier on the eyes in the evening",
                ),
                Switch(
                    "nightAuto",
                    "schedule",
                    "Every evening",
                    "On at 20:00 and off at 7:00",
                ),
                Range("nightWarmth", "How warm", 0.1, 1.0, 0.05, Percent),
                Head("Text and motion"),
                Range("fontScale", "Text size", 0.8, 1.5, 0.05, Percent),
                Fonts,
                Pick(
                    "animScale",
                    "Animations",
                    &[
                        ("0", "Off"),
                        ("0.5", "Fast"),
                        ("1", "Normal"),
                        ("1.5", "Slow"),
                    ],
                ),
            ],
        ),
        "Notifications" => (
            "Sound and notifications",
            &[
                Head("Volume"),
                Volume,
                Head("Sounds"),
                Switch(
                    "sounds",
                    "music_note",
                    "Play sounds",
                    "Notifications, timers, calls and the charger. Quiet while Do not disturb is on.",
                ),
                Switch(
                    "clicks",
                    "keyboard",
                    "Sound when typing",
                    "On the keyboard and the PIN pad",
                ),
                Sounds,
                Head("Notifications"),
                Switch("headsUp", "notifications", "Pop up on screen", ""),
                Switch(
                    "dnd",
                    "do_not_disturb_on",
                    "Do not disturb",
                    "Only urgent notifications pop up",
                ),
                Switch(
                    "showNotifIcons",
                    "smartphone",
                    "Icons in the status bar",
                    "",
                ),
            ],
        ),
        "Colour" => (
            "Wallpaper and colour",
            &[
                Head("Shape"),
                Range("corners", "Corner roundness", 0.0, 1.6, 0.1, Percent),
                Head("Wallpaper"),
                Wallpapers,
                Switch(
                    "wallpaperDaily",
                    "event",
                    "Another one each day",
                    "Ours take turns, and the colours follow",
                ),
                Pick(
                    "wallpaperInk",
                    "Text on the wallpaper",
                    &[("", "Automatic"), ("light", "Light"), ("dark", "Dark")],
                ),
                Head("Colours"),
                Switch("dark", "dark_mode", "Dark theme", ""),
                Seeds,
                Pick(
                    "style",
                    "Style",
                    &[
                        ("harpia", "Harpia"),
                        ("tonal", "Tonal"),
                        ("expressive", "Expressive"),
                        ("vibrant", "Vibrant"),
                        ("neutral", "Neutral"),
                        ("mono", "Monochrome"),
                    ],
                ),
                Say(
                    "Harpia is always steel, and Monochrome grey. Choosing a colour leaves Harpia for Tonal.",
                ),
                Switch(
                    "themeApps",
                    "palette",
                    "Colour other apps too",
                    "Programs made with GTK and Qt follow from their next start",
                ),
            ],
        ),
        "Home" => (
            "Home screen",
            &[
                Pick(
                    "appList",
                    "All apps",
                    &[
                        ("list", "In a list"),
                        ("library", "Sorted by purpose"),
                        ("home", "On the home screen"),
                    ],
                ),
                Say(
                    "On the home screen, every app has a place on the pages and swiping up searches. Your current pages are kept for when you change back.",
                ),
                Head("Grid"),
                Range("columns", "Columns", 3.0, 8.0, 1.0, Plain),
                Range("rows", "Rows", 3.0, 8.0, 1.0, Plain),
                Range(
                    "drawerColumns",
                    "Columns in the app list",
                    3.0,
                    8.0,
                    1.0,
                    Plain,
                ),
                Head("Show"),
                Switch("labels", "chat", "App labels", ""),
                Pick(
                    "dockShape",
                    "Dock",
                    &[
                        ("plate", "A plate"),
                        ("edge", "Edge to edge"),
                        ("float", "Only the icons"),
                        ("none", "None"),
                    ],
                ),
                Say(
                    "With only the icons, or with none, the search bar is wide and at the very bottom.",
                ),
                Switch("showGlance", "event", "Time and date", ""),
                Switch("showSearch", "search", "Search bar", ""),
                Say("Hold an app to move it. Drop one app on another to make a folder."),
            ],
        ),
        "Desktop" => (
            "Desktop and tablet",
            &[
                Switch(
                    "desktop",
                    "computer",
                    "Desktop mode",
                    "Windows, a dock and a mouse, for laptops, big screens and tablets with a keyboard",
                ),
                Head("Desktop"),
                Pick(
                    "deskLayout",
                    "Bars",
                    &[("top", "Top and bottom"), ("bottom", "Only at the bottom")],
                ),
                Switch(
                    "dockHides",
                    "visibility_off",
                    "Hide the dock behind windows",
                    "It comes back when the pointer is at the lower edge",
                ),
                Range("deskSpaces", "Desktops", 1.0, 6.0, 1.0, Plain),
                Head("Tablet"),
                Switch(
                    "dockRecent",
                    "schedule",
                    "Recent apps in the dock",
                    "Where the home screen has room for them",
                ),
                Say(
                    "A click with the right button on the desktop, on the dock or on a title bar has more.",
                ),
            ],
        ),
        "StatusBar" => (
            "Status bar",
            &[
                Head("Camera cutout"),
                Cutouts,
                Range("statusPad", "Space at the corners", 4.0, 60.0, 1.0, Dp),
                Head("Clock"),
                Pick(
                    "clockPos",
                    "Position",
                    &[("left", "Left"), ("center", "Centre"), ("right", "Right")],
                ),
                Switch("clock24", "schedule", "24-hour clock", ""),
                Switch(
                    "clockSeconds",
                    "schedule",
                    "Show seconds",
                    "When there is room",
                ),
                Switch("clockDate", "event", "Show the date", "Beside the clock"),
                Head("Icons"),
                Switch("showNotifIcons", "notifications", "Notification icons", ""),
                Switch(
                    "netSpeed",
                    "swap_vert",
                    "Network speed",
                    "How fast things come in and go out",
                ),
                Head("Battery"),
                Signs("batteryStyle", &signs::BATTERY),
                Say("Green while charging, yellow under 30%, red under 15%."),
                Switch(
                    "chargeShow",
                    "bolt",
                    "Show when it charges",
                    "How full it is, for a moment, when the charger is plugged in",
                ),
                Head("Wi-Fi"),
                Switch("showWifi", "wifi", "Show Wi-Fi", ""),
                Signs("wifiStyle", &signs::WIFI),
                Head("Mobile network"),
                Switch(
                    "showMobile",
                    "signal",
                    "Show the signal",
                    "On devices with a modem",
                ),
                Switch(
                    "signalWord",
                    "speed",
                    "Name the network",
                    "5G or LTE beside it, without Wi-Fi",
                ),
                Signs("signalStyle", &signs::CELL),
            ],
        ),
        "QuickSettings" => (
            "Quick settings",
            &[
                Head("Pulling it down"),
                Switch(
                    "shadeSplit",
                    "view_list",
                    "In two halves",
                    "Pull down on the left for notifications and on the right for controls. Swipe sideways for the other.",
                ),
                Head("Tiles"),
                Tiles,
            ],
        ),
        "Keys" => (
            "Keyboard",
            &[
                Pick(
                    "kbdShow",
                    "Show the keyboard",
                    &[
                        ("always", "For every text field"),
                        ("touch", "When I touch one"),
                        ("auto", "Without a real keyboard"),
                        ("never", "Never"),
                    ],
                ),
                Pick(
                    "kbdLayout",
                    "Layout",
                    &[
                        ("qwerty", "QWERTY"),
                        ("qwertz", "QWERTZ"),
                        ("azerty", "AZERTY"),
                    ],
                ),
                Range("kbdHeight", "Height", 0.8, 1.3, 0.05, Percent),
                Switch("kbdBorders", "keyboard", "Key borders", ""),
                Pick(
                    "kbdExtra",
                    "Esc, Tab, Ctrl, Alt and arrows",
                    &[
                        ("terminal", "In terminals"),
                        ("always", "In every app"),
                        ("never", "Never"),
                    ],
                ),
                Boards,
                Head("Words"),
                Switch(
                    "kbdWords",
                    "notes",
                    "Suggest words",
                    "Above the letters. Never for passwords or in terminals.",
                ),
                Switch(
                    "kbdSwipe",
                    "edit",
                    "Swipe to type",
                    "Draw a word from letter to letter without lifting the finger",
                ),
                Switch(
                    "kbdLearn",
                    "star",
                    "Learn from what I type",
                    "Only on this device",
                ),
            ],
        ),
        "Gestures" => (
            "Gestures",
            &[
                Head("Getting around"),
                Pick(
                    "nav",
                    "Home, back and recent apps",
                    &[
                        ("auto", "Automatic"),
                        ("swipes", "Swipes"),
                        ("buttons", "Three buttons"),
                        ("key", "Home button"),
                    ],
                ),
                Say(
                    "Home button is for devices that have one: press it for home, twice for recent apps, and pull the keyboard up from the lower edge. Without one it stays with swipes.",
                ),
                Pick(
                    "navBack",
                    "Back button, of the three",
                    &[("left", "On the left"), ("right", "On the right")],
                ),
                Head("Swipes"),
                Pick(
                    "backEdge",
                    "Swipe from the edge to go back",
                    &[
                        ("both", "Both edges"),
                        ("left", "Left"),
                        ("right", "Right"),
                        ("off", "Off"),
                    ],
                ),
                Switch(
                    "pill",
                    "smartphone",
                    "Show the navigation pill",
                    "Flick it up for home. Swipe up and stop, or hold it, for recent apps. Swipe along it for the last app.",
                ),
                Switch(
                    "threeFingers",
                    "screenshot",
                    "Three-finger screenshot",
                    "Swipe down with three fingers, anywhere",
                ),
                Switch(
                    "tapToLock",
                    "lock",
                    "Tap twice to lock",
                    "On an empty place of the home screen",
                ),
            ],
        ),
        "Icons" => (
            "Icons",
            &[
                Switch(
                    "themedIcons",
                    "palette",
                    "Material icons",
                    "One style in your colours. Off shows the icons apps come with.",
                ),
                Pick(
                    "iconForm",
                    "Style of our apps",
                    &[
                        ("carved", "Carved"),
                        ("glass", "Glass"),
                        ("line", "Line"),
                        ("classic", "Classic"),
                    ],
                ),
                Pick(
                    "iconWear",
                    "Colours",
                    &[
                        ("own", "Original"),
                        ("dark", "Dark"),
                        ("clear", "Clear"),
                        ("tint", "Tinted"),
                    ],
                ),
                Range("iconHue", "Tint", 0.0, 390.0, 5.0, Plain),
                Range("iconDeep", "Depth of the tint", 0.0, 100.0, 5.0, Plain),
                Switch(
                    "iconFamily",
                    "star",
                    "Known apps in this style too",
                    "Browsers, mail, office, games and more. Off shows the icons they come with.",
                ),
                Pick(
                    "iconShape",
                    "Shape",
                    &[
                        ("circle", "Circle"),
                        ("squircle", "Squircle"),
                        ("rounded", "Rounded"),
                        ("square", "Square"),
                        ("cookie", "Cookie"),
                    ],
                ),
                Range("iconSize", "Size", 40.0, 76.0, 2.0, Dp),
                Switch(
                    "cropIcons",
                    "image",
                    "Fit all icons to the shape",
                    "Off shows pictures as they are",
                ),
                Page(
                    "IconPicker",
                    "star",
                    "Change one app's icon",
                    "Its symbol and colour",
                ),
            ],
        ),
        "Network" => ("Network", &[]),
        "Security" => (
            "Lock screen",
            &[
                Head("Look"),
                Pick(
                    "lockClock",
                    "Digits",
                    &[("tall", "Tall steel"), ("plain", "Plain")],
                ),
                Pick(
                    "lockClockPos",
                    "Clock",
                    &[("center", "In the middle"), ("left", "On the left")],
                ),
                Range("lockClockSize", "Clock size", 0.7, 1.4, 0.05, Percent),
                Switch(
                    "lockGlass",
                    "blur_on",
                    "Glass",
                    "It lifts like a sheet of glass, and the time stretches",
                ),
                Pick(
                    "lockNotesShow",
                    "Notifications",
                    &[
                        ("cards", "Cards"),
                        ("count", "How many"),
                        ("none", "Hidden"),
                    ],
                ),
                Switch(
                    "lockMedia",
                    "music_note",
                    "What is playing",
                    "With its controls, above the shortcuts",
                ),
                Head("PIN pad"),
                Switch(
                    "scramblePin",
                    "lock",
                    "Shuffle the digits",
                    "Elsewhere each time, so that nobody learns the PIN from your hand",
                ),
                Head("Shortcuts"),
                Say("Hold a shortcut to use it, without unlocking."),
                Pick(
                    "lockLeft",
                    "Left corner",
                    &[
                        ("none", "None"),
                        ("torch", "Torch"),
                        ("dnd", "Do not disturb"),
                    ],
                ),
                Pick(
                    "lockRight",
                    "Right corner",
                    &[
                        ("none", "None"),
                        ("torch", "Torch"),
                        ("dnd", "Do not disturb"),
                    ],
                ),
            ],
        ),
        "Users" => ("Users", &[]),
        "Language" => ("Language", &[]),
        "Terminal" => (
            "Terminal",
            &[
                Head("Text"),
                Range("termSize", "Text size", 8.0, 24.0, 1.0, Plain),
                Switch("termColors", "palette", "Use the theme's colours", ""),
            ],
        ),
        "Android" => ("Android apps", &[]),
        "Storage" => ("Storage", &[]),
        "Font" => ("Font", &[]),
        "Hidden" => ("Hidden apps", &[]),
        "Folder" => ("Folder", &[]),
        "Widgets" => ("Widgets", &[]),
        "Layout" => ("Real keyboard", &[]),
        "IconPicker" => ("Choose an app", &[]),
        "Apps" => ("Apps", &[]),
        "Bluetooth" => ("Bluetooth", &[]),
        _ => ("About this device", &[]),
    }
}

fn shown(v: f32, u: Unit) -> String {
    match u {
        Percent => format!("{}%", (v * 100.0).round()),
        Dp => format!("{v} dp"),
        Plain => v.to_string(),
        Time if v <= 0.0 => "Never".into(),
        Time if v < 60.0 => format!("{v} seconds"),
        Time => format!(
            "{} min{}",
            (v / 60.0) as i32,
            if v % 60.0 > 0.0 {
                format!(" {} s", v % 60.0)
            } else {
                String::new()
            }
        ),
    }
}
/// What a choice in a table stands for.
fn value(t: &str, now: &serde_json::Value) -> serde_json::Value {
    if now.is_number() {
        t.parse::<f64>().unwrap_or(0.0).into()
    } else {
        t.into()
    }
}

// What was touched.
const ITEM: u16 = 1; // of the page's table
const CHOICE: u16 = 2; // item * 100 + which
const SEED: u16 = 3;
const PAPER: u16 = 4;
const TILE: u16 = 5;
const CUT: u16 = 6;
const CUTS: u16 = 7;
const RADIO: u16 = 8;
const NET: u16 = 9;
const FORGET: u16 = 10;
const SHARE: u16 = 90;
const FONTS: u16 = 91;
const FONT: u16 = 92;
const HIDDEN: u16 = 93; // 0 the page, 1 asks for the lock, 2 whether it asks at all
const LAUNCH: u16 = 94;
const GROUP: u16 = 95; // a folder for the app; -1 is none
const NAMED: u16 = 96; // the name is typed
const MEMBER: u16 = 97; // an app, in the folder or not
const UNGROUP: u16 = 98;
const WIDGET: u16 = 99;
const BOARDS: u16 = 100;
const BOARD: u16 = 101; // -1 is what the system says, -2 the American one
const OK: u16 = 11;
const CANCEL: u16 = 12;
const METHOD: u16 = 13; // from 20 on, when it asks
const USER: u16 = 14;
const LANG: u16 = 15;
const DROID: u16 = 16;
const FACT: u16 = 17;
const RESET: u16 = 18;
const APP: u16 = 19;
const GLYPH: u16 = 20;
const TINT: u16 = 21;
const PLAIN: u16 = 22;
const MUTE: u16 = 23;
const TEST: u16 = 24;
const TERM: u16 = 25;
const FINGER: u16 = 26;
const SIDE: u16 = 27; // a page in the list beside it
const BLUE: u16 = 31; // a Bluetooth device
const UNPAIR: u16 = 32;
const CODE: u16 = 33; // whether a pairing code is right
const HIDE: u16 = 29; // an app, whether it is shown
const AWAY: u16 = 30; // an app, to remove
const MIX: u16 = 28; // one app's volume
const SIZE: u16 = 34;
const MODE: u16 = 35; // -1 is the display's own
const KEEP: u16 = 36; // whether the new mode stays
/// The search field above that list.
const SHELF: u16 = 37; // a folder, to look into
const EMPTY: u16 = 38; // the trash
const CACHED: u16 = 39; // songs from the web
const THEME: u16 = 40; // of sounds; -1 is automatic, -2 ours
const SOUND: u16 = 41; // a file for this event
const HEAR: u16 = 42;
const UNSOUND: u16 = 43;
const FACE: u16 = 44; // 0 chooses a picture, 1 removes it
const UNLEARN: u16 = 45;
const FIND: u16 = 9;
const SETUP: u16 = 60;

#[derive(Default)]
enum Ask {
    #[default]
    Nothing,
    Join(Net),
    /// Its password for another phone: asks for the lock first, then shows it as a picture.
    Share(Net, Option<Pic>),
    /// The hidden apps.
    Reveal,
    Lock(Method),
    Add,
    Remove(Person),
    /// An app, and what it came with once that is known.
    Uninstall(Program, Option<Result<Source, String>>),
}

/// Results of slow work.
struct Nets(Option<Vec<Net>>);
struct Streams(Vec<mixer::Stream>);
struct Mixed;
struct Blues(Option<Vec<Gadget>>);
struct Blued(Result<(), String>);
struct From(String, Result<Source, String>);
struct Joined(Result<(), String>);
struct Shared(Result<Pic, String>);
struct Revealed(Result<(), String>);
/// Whether the account's password can unlock.
pub(crate) struct Able(pub(crate) Result<(), String>);
struct Did(Result<(), String>);
struct Langs(Vec<(String, String)>);
struct Droid(&'static str, String);
struct Facts(Vec<Group>, about::Overview);
struct Papers(Vec<PathBuf>);
struct Themes(Vec<String>);
struct Families(Vec<Family>);
/// The font that lies ready now, or why it doesn't.
struct Lettered(Result<String, String>);
struct Face(Option<Pic>);
struct Faced(Result<(), String>);
struct Room(disk::Usage);
struct Term(crate::apps::terminal::State);

#[derive(Default)]
pub struct Prefs {
    page: &'static str,
    /// The page to go back to; nothing is the overview.
    from: &'static str,
    note: String,
    busy: bool,
    ask: Ask,
    fields: [String; 4],
    nets: Option<Vec<Net>>,
    blues: Option<Vec<Gadget>>,
    /// The one that is being paired or connected, and the code for it.
    joins: String,
    /// A network somebody chose elsewhere, to ask for its password.
    wants: String,
    code: Option<(String, bool)>,
    people: Vec<Person>,
    langs: Vec<(String, String)>,
    droid: (&'static str, String),
    facts: Vec<Group>,
    overview: about::Overview,
    /// What takes up space, once that was counted.
    room: Option<disk::Usage>,
    open: HashSet<&'static str>,
    papers: Vec<PathBuf>,
    /// The sound themes there are.
    themes: Vec<String>,
    /// The fonts there are, once that is known.
    fonts: Option<Vec<Family>>,
    /// The lock was opened for the hidden apps, until the page is left.
    revealed: bool,
    /// My own picture.
    face: Option<Pic>,
    small: pictures::Small,
    sure: bool,
    app: String,
    term: crate::apps::terminal::State,
    fingers: crate::services::finger::Fingers,
    /// Whether the account's password can unlock, once that is known.
    able: Option<Result<(), String>>,
    /// The name on the account card beside the page.
    me: String,
    /// Shown by the setup, which has its own frame around the page.
    pub inside: bool,
    /// The apps playing sound, once asked.
    streams: Option<Vec<mixer::Stream>>,
    /// What the list beside the page is searched for.
    query: String,
    /// Each page's round coloured badge, and for which size and theme they were made.
    badges: Vec<Pic>,
    badges_for: (i32, bool),
}

pub const PAGES: [&str; 27] = [
    "Network",
    "Bluetooth",
    "Display",
    "Notifications",
    "Colour",
    "Home",
    "Apps",
    "Desktop",
    "Icons",
    "StatusBar",
    "QuickSettings",
    "Security",
    "Users",
    "Keys",
    "Gestures",
    "Language",
    "Terminal",
    "Android",
    "Storage",
    "About",
    "IconPicker",
    "Icon",
    "Font",
    "Hidden",
    "Folder",
    "Widgets",
    "Layout",
];

fn press(title: &str, look: Look, m: Msg) -> (String, Look, Msg) {
    (title.into(), look, m)
}
fn field(id: u16, hint: &str, text: &str, secret: bool) -> Item {
    Item::Field {
        id,
        hint: hint.into(),
        text: text.into(),
        secret,
        lines: 1,
        digits: false,
    }
}

/// Whether this unlocks the phone. Slow on purpose.
fn opens(dir: &std::path::Path, secret: &str) -> Result<(), String> {
    let mut v = Vault::load(dir);
    if !v.secure() || v.verify(secret, false) {
        return Ok(());
    }
    Err(match v.wait() {
        0 => "That was wrong".into(),
        s => format!("Try again in {s} seconds"),
    })
}

/// A QR code as a picture: always dark on light, with the light edge that cameras need.
fn code(text: &[u8]) -> Result<Pic, String> {
    const DOT: i32 = 10;
    let c = crate::services::qr::encode(text).ok_or("Its name and password are too long")?;
    let n = c.size as i32;
    let mut s = Surface::new((n + 8) * DOT, (n + 8) * DOT);
    s.clear(s.bounds(), 0xffff_ffff);
    for y in 0..n {
        for x in 0..n {
            if c.dark(x as usize, y as usize) {
                s.clear(
                    Rect::new((x + 4) * DOT, (y + 4) * DOT, DOT, DOT),
                    0xff00_0000,
                );
            }
        }
    }
    Ok(Pic(s.into()))
}

/// A field for a PIN, typed on a number pad.
fn pin(mut f: Item) -> Item {
    if let Item::Field { digits, .. } = &mut f {
        *digits = true;
    }
    f
}

impl Prefs {
    fn go(&mut self, page: &'static str, cx: &mut Cx) {
        self.blue_rests(page);
        *self = Prefs {
            from: if page == "Font" {
                "Display"
            } else if page == "Hidden" {
                "Apps"
            } else if page == "Layout" {
                "Keyboard"
            } else if page == "IconPicker" {
                "Icons"
            } else if page == "Icon" {
                "IconPicker"
            } else {
                ""
            },
            small: std::mem::take(&mut self.small),
            app: std::mem::take(&mut self.app),
            me: std::mem::take(&mut self.me),
            inside: self.inside,
            streams: self.streams.take(),
            query: std::mem::take(&mut self.query),
            badges: std::mem::take(&mut self.badges),
            badges_for: self.badges_for,
            page,
            ..Default::default()
        };
        cx.out.push(Out::Top);
        self.look(cx);
    }
    /// Finds out what the page shows.
    fn look(&mut self, cx: &mut Cx) {
        match self.page {
            "Network" => {
                cx.change(Change::Refresh);
                cx.work(|| Nets(wifi::look(true)));
            }
            "Bluetooth" => {
                cx.change(Change::Refresh);
                cx.work(|| Blues(blue::look(true)));
            }
            "Notifications" => {
                self.streams = None;
                cx.work(|| Streams(mixer::streams()));
                cx.work(|| Themes(sounds::themes()));
            }
            "Users" => {
                self.people = people::everyone();
                let me = self.people.iter().find(|p| p.me).cloned();
                cx.work(move || {
                    let file = me.as_ref().and_then(people::face);
                    let s = file.and_then(|f| pictures::square(&f, 144));
                    Face(s.map(|s| Pic(s.into())))
                });
            }
            "Language" => cx.work(|| Langs(languages(&about::run(&["locale", "-a"])))),
            "Android" => self.droid_look(cx),
            "About" => cx.work(|| Facts(about::all(), about::overview())),
            "Storage" => cx.work(|| Room(disk::usage())),
            "Font" => cx.work(|| Families(fonts::installed())),
            "Colour" => cx.work(|| Papers(crate::launcher::wallpapers())),
            "Terminal" => cx.work(|| Term(crate::apps::terminal::state())),
            "Security" => {
                self.fingers.look(cx);
                let dir = cx.cfg.dir().to_owned();
                cx.work(move || Able(Vault::load(&dir).able()));
            }
            _ => {}
        }
    }
    /// Settings' list beside the page, where there is room for both; not inside the setup.
    fn two_panes(&self, cx: &Cx) -> bool {
        cx.wide && cx.size.1 >= 520.0 && !self.inside
    }
    /// A white symbol on the page's own colour, as the first page of Settings has them.
    fn badges(&mut self, cx: &Cx) {
        use crate::launcher::settings::{PAGES as LIST, badge, page_colour};
        let (d, dark) = ((44.0 * cx.k).round() as i32, cx.cfg.on("dark"));
        if self.badges_for == (d, dark) && self.badges.len() == LIST.len() {
            return;
        }
        let r = (36.0 * cx.k).round() as i32;
        let at = crate::draw::surface::Rect::new((d - r) / 2, (d - r) / 2, r, r);
        self.badges = LIST
            .iter()
            .map(|(p, glyph, _, _)| {
                let mut s = Surface::new(d, d);
                badge(&mut s, at, page_colour(p, dark), cx.k);
                let g = crate::draw::icons::glyph(glyph, (18.0 * cx.k).round() as i32, 0xffffff);
                s.draw(&g, g.bounds(), (d - g.w) / 2, (d - g.h) / 2, 1.0);
                Pic(std::sync::Arc::new(s))
            })
            .collect();
        self.badges_for = (d, dark);
    }
    fn side(&self) -> Vec<Item> {
        use crate::launcher::settings::{GROUPS, PAGES as LIST, finds};
        let now = match self.page {
            "IconPicker" | "Icon" => "Icons",
            p => p,
        };
        let users = LIST.iter().position(|p| p.0 == "Users").unwrap_or(0);
        let query = self.query.trim().to_lowercase();
        let mut out = vec![field(FIND, "Search", &self.query, false)];
        if !query.is_empty() {
            let found: Vec<_> = LIST
                .iter()
                .enumerate()
                .filter(|(_, (p, _, n, s))| finds(p, n, s, &query))
                .map(|(i, (p, _, title, _))| {
                    Item::Row(Row {
                        pic: self.badges.get(i).cloned(),
                        title: (*title).into(),
                        msg: Some((SIDE, i as i64)),
                        on: now == *p,
                        ..Default::default()
                    })
                })
                .collect();
            if found.is_empty() {
                out.push(Item::text("No settings match"));
            }
            out.extend(found);
            return out;
        }
        out.extend([
            Item::Row(Row {
                glyph: "person",
                title: self.me.clone(),
                sub: "Account".into(),
                msg: Some((SIDE, users as i64)),
                on: now == "Users",
                ..Default::default()
            }),
            Item::Gap(4.0),
        ]);
        for (i, (p, glyph, title, _)) in LIST.iter().enumerate() {
            if *p == "Users" {
                continue;
            }
            if GROUPS.contains(p) {
                out.push(Item::Gap(4.0));
            }
            out.push(Item::Row(Row {
                pic: self.badges.get(i).cloned(),
                glyph: if self.badges.is_empty() { glyph } else { "" },
                title: (*title).into(),
                msg: Some((SIDE, i as i64)),
                on: now == *p,
                ..Default::default()
            }));
        }
        out
    }
    fn droid_look(&mut self, cx: &mut Cx) {
        cx.work(|| {
            let (stage, v) = crate::apps::waydroid::state();
            Droid(stage, v)
        });
    }
    fn set(&mut self, key: &'static str, v: impl Into<serde_json::Value>, cx: &mut Cx) {
        cx.set(key, v);
        if crate::config::Config::shows(key) {
            cx.out.push(Out::Reload);
        }
    }
    /// A file for an event, or what the theme has.
    fn sound(&mut self, event: &str, file: Option<&std::path::Path>, cx: &mut Cx) {
        let mut all = cx.cfg.all["soundFiles"].clone();
        if !all.is_object() {
            all = serde_json::json!({});
        }
        if let Some(m) = all.as_object_mut() {
            match file {
                Some(f) => drop(m.insert(event.into(), f.to_string_lossy().into())),
                None => drop(m.remove(event)),
            }
        }
        self.set("soundFiles", all, cx);
    }
    fn hide(&mut self, id: &str, on: bool, cx: &mut Cx) {
        crate::config::hide(cx.cfg, id, on);
        cx.out.extend([
            Out::Save(vec!["hidden", "home", "homeAt", "folders", "dock"]),
            Out::Reload,
        ]);
    }
    fn uninstall(&mut self, a: Program, cx: &mut Cx) {
        let b = a.clone();
        self.ask(Ask::Uninstall(a, None), None, cx);
        cx.work(move || From(b.id.clone(), remove::source(&b)));
    }
    fn ask(&mut self, a: Ask, focus: Option<u16>, cx: &mut Cx) {
        (self.ask, self.fields, self.note) = (a, Default::default(), String::new());
        cx.focus(focus);
    }
    pub fn asking(&self) -> bool {
        !matches!(self.ask, Ask::Nothing)
    }
    fn secure(&self, cx: &Cx) -> Method {
        Vault::load(cx.cfg.dir()).method()
    }

    fn table(&self, body: &mut Vec<Item>, cx: &Cx) {
        let c = &*cx.cfg;
        for (i, p) in page(self.page).1.iter().enumerate() {
            let i = i as i64;
            let item = match *p {
                Head("Night light")
                | Switch("nightLight" | "nightAuto", ..)
                | Range("nightWarmth", ..)
                    if !cx.sys.can_warm =>
                {
                    continue;
                }
                Head(t) => Item::Head(t.into()),
                Say(t) => Item::text(t),
                Switch("powerSleeps", ..) | Pick("sleepAfter", ..) if !cx.sys.can_sleep => continue,
                Switch("autoBright", ..) if !cx.sys.can_see => continue,
                // A tablet decides this by itself.
                Range("columns" | "drawerColumns", ..) if cx.wide => continue,
                Switch(k, g, t, s) => Item::switch(g, t, s, c.on(k), (ITEM, i)),
                Pick(k, t, l) => {
                    let now = &c.all[k];
                    let on = |v: &str| {
                        now.as_str() == Some(v) || now.is_number() && now.as_f64() == v.parse().ok()
                    };
                    Item::Chips {
                        title: t.into(),
                        list: l
                            .iter()
                            .enumerate()
                            .map(|(n, (v, name))| {
                                (name.to_string(), on(v), (CHOICE, i * 100 + n as i64))
                            })
                            .collect(),
                    }
                }
                Range(k, t, a, b, _, u) => Item::Slide {
                    glyph: "",
                    title: t.into(),
                    shown: shown(c.num(k), u),
                    value: ((c.num(k) - a) / (b - a)).clamp(0.0, 1.0),
                    msg: (ITEM, i),
                },
                Light => match cx.sys.brightness {
                    Some(v) => Item::Slide {
                        glyph: "light_mode",
                        title: String::new(),
                        shown: String::new(),
                        value: v,
                        msg: (ITEM, i),
                    },
                    None => Item::text("This screen's brightness can't be changed."),
                },
                Boards => {
                    let set = c.str("hardLayout");
                    let name = |id| boards::find(id).map_or("American", |l| l.name);
                    Item::row(
                        "keyboard",
                        "Real keyboard",
                        if set.is_empty() {
                            format!("Automatic: {}", name(boards::system()))
                        } else {
                            name(set).into()
                        },
                        (BOARDS, 0),
                    )
                }
                Fonts => Item::row(
                    "draft",
                    "Font",
                    match c.str("font") {
                        "" => "Automatic",
                        f => f,
                    },
                    (FONTS, 0),
                ),
                Sizes => {
                    let d = &cx.sys.display;
                    if d.sizes.len() < 2 {
                        Item::text("This screen only has room for one display size.")
                    } else {
                        let one = |(n, s): (usize, &f32)| {
                            let name = if *s == 1.0 {
                                "Automatic".into()
                            } else {
                                shown(*s, Percent)
                            };
                            (name, *s == d.size, (SIZE, n as i64))
                        };
                        Item::Chips {
                            title: "Display size".into(),
                            list: d.sizes.iter().enumerate().map(one).collect(),
                        }
                    }
                }
                Modes => {
                    let d = &cx.sys.display;
                    if d.modes.len() < 2 {
                        continue;
                    }
                    let one = |(n, m): (usize, &Mode)| {
                        (m.to_string(), d.mode == Some(*m), (MODE, n as i64))
                    };
                    let own = ("Automatic".to_owned(), d.mode.is_none(), (MODE, -1));
                    let all = d.modes.iter().enumerate().map(one);
                    Item::Chips {
                        title: "Resolution".into(),
                        list: std::iter::once(own).chain(all).collect(),
                    }
                }
                Volume => match cx.sys.volume {
                    Some(v) => Item::Slide {
                        glyph: "volume_up",
                        title: String::new(),
                        shown: String::new(),
                        value: v,
                        msg: (ITEM, i),
                    },
                    None => Item::text("No sound output was found."),
                },
                Sounds => {
                    let now = c.str("soundTheme");
                    let mut list = vec![
                        ("Automatic".into(), now.is_empty(), (THEME, -1)),
                        ("pShell".into(), now == sounds::OWN, (THEME, -2)),
                    ];
                    list.extend(self.themes.iter().enumerate().map(|(n, t)| {
                        let mut name = t.clone();
                        name[..1].make_ascii_uppercase();
                        (name, now == t, (THEME, n as i64))
                    }));
                    body.push(Item::Chips {
                        title: "Which sounds".into(),
                        list,
                    });
                    for (n, (event, name, glyph)) in sounds::EVENTS.into_iter().enumerate() {
                        let n = n as i64;
                        let file = sounds::Voice::of(c, event, true).file;
                        let own = std::path::Path::new(&file).file_name();
                        let mut end = vec![("play_arrow", (HEAR, n))];
                        if own.is_some() {
                            end.push(("close", (UNSOUND, n)));
                        }
                        body.push(Item::Row(Row {
                            glyph,
                            title: name.into(),
                            sub: own.map_or("From the choice above".into(), |f| {
                                f.to_string_lossy().into_owned()
                            }),
                            msg: Some((SOUND, n)),
                            end: End::Buttons(end),
                            ..Default::default()
                        }));
                    }
                    Item::text("Tap one to choose a file: Ogg, FLAC, WAV or MP3.")
                }
                Seeds => {
                    let now = (c.str("style") != "harpia").then(|| c.seed());
                    let one = |(n, (name, s)): (usize, &(&str, u32))| {
                        // The colour its name says. Styles such as Expressive turn the hue on the way to
                        // the theme, which made Blue look green here.
                        let t = Theme::new(*s, c.on("dark"), "tonal");
                        Cell {
                            pic: Some(dot(t.primary, cx.k)),
                            label: name.to_string(),
                            on: now == Some(*s),
                            msg: Some((SEED, n as i64)),
                            ..Default::default()
                        }
                    };
                    Item::Cells {
                        cols: if cx.wide { 10 } else { 5 },
                        high: 84.0,
                        gap: 4.0,
                        list: SEEDS.iter().enumerate().map(one).collect(),
                    }
                }
                Wallpapers => {
                    let now = c.str("wallpaper");
                    let mut list: Vec<_> = [("Blades", "harpia", -1), ("Bloom", "bloom", -3)]
                        .into_iter()
                        .map(|(label, name, n)| Cell {
                            glyph: "palette",
                            label: label.into(),
                            on: now == name,
                            msg: Some((PAPER, n)),
                            ..Default::default()
                        })
                        .collect();
                    // Any picture: Gallery opens, where one becomes the wallpaper.
                    list.push(Cell {
                        glyph: "add",
                        label: "From Gallery".into(),
                        msg: Some((PAPER, -2)),
                        ..Default::default()
                    });
                    list.push(Cell {
                        glyph: "folder",
                        label: "From Files".into(),
                        msg: Some((PAPER, -4)),
                        ..Default::default()
                    });
                    list.extend(self.papers.iter().enumerate().map(|(n, p)| Cell {
                        glyph: "image",
                        pic: self.small.get(p),
                        on: paper(p) == now,
                        msg: Some((PAPER, n as i64)),
                        ..Default::default()
                    }));
                    Item::Cells {
                        cols: if cx.wide { 7 } else { 4 },
                        high: 0.0,
                        gap: 6.0,
                        list,
                    }
                }
                Signs(k, all) => {
                    let now = c.str(k);
                    let hidden = (k == "batteryStyle").then(|| Cell {
                        glyph: "visibility_off",
                        label: "Hidden".into(),
                        on: now == "none",
                        msg: Some((CHOICE, i * 100 + all.len() as i64)),
                        ..Default::default()
                    });
                    let one = |(n, (style, name)): (usize, &(&str, &str))| Cell {
                        pic: {
                            // The one in use is lit, as everything that is on.
                            let on = if now == *style { " on" } else { "" };
                            cx.signs.get(&format!("{k} {style}{on}")).cloned()
                        },
                        label: name.to_string(),
                        msg: Some((CHOICE, i * 100 + n as i64)),
                        ..Default::default()
                    };
                    Item::Cells {
                        cols: if cx.wide { 6 } else { 4 },
                        high: 86.0,
                        gap: 8.0,
                        list: all.iter().enumerate().map(one).chain(hidden).collect(),
                    }
                }
                Cutouts => {
                    let on = cutout::chosen(c);
                    body.push(Item::Chips {
                        title: "Your phone".into(),
                        list: cutout::PHONES
                            .iter()
                            .enumerate()
                            .map(|(n, p)| (p.0.to_string(), on == Some(n), (CUT, n as i64)))
                            .collect(),
                    });
                    if c.str("cutout") == "none" {
                        continue;
                    }
                    for (n, (k, t, a, b)) in cutout::SLIDES.into_iter().enumerate() {
                        let v = c.num(k);
                        let say = if k == "cutX" {
                            format!("{:.1}%", v * 100.0)
                        } else {
                            format!("{v:.1}")
                        };
                        body.push(Item::Slide {
                            glyph: "",
                            title: t.into(),
                            shown: say,
                            value: ((v - a) / (b - a)).clamp(0.0, 1.0),
                            msg: (CUTS, n as i64),
                        });
                    }
                    Item::switch(
                        "photo_camera",
                        "Outline the cutout",
                        "Move it until the line surrounds your camera",
                        c.on("cutOutline"),
                        (CUTS, 9),
                    )
                }
                Tiles => {
                    let on = c.list("tiles");
                    body.extend(TILES.iter().enumerate().map(|(n, (k, name, g))| {
                        Item::switch(g, *name, "", on.iter().any(|t| t == k), (TILE, n as i64))
                    }));
                    continue;
                }
                Page(_, g, t, s) => Item::row(g, t, s, (ITEM, i)),
            };
            body.push(item);
        }
    }

    /// Searching takes power: only while the list is there.
    fn blue_rests(&self, next: &str) {
        if self.page == "Bluetooth" && next != "Bluetooth" {
            blue::answer(false);
            std::thread::spawn(blue::rest);
        }
    }
    fn bluetooth(&self, body: &mut Vec<Item>, cx: &Cx) {
        match cx.sys.bluetooth {
            Some(on) => body.push(Item::switch("bluetooth", "Bluetooth", "", on, (RADIO, 1))),
            None => {
                body.push(Item::info("bluetooth", "Bluetooth", "Not available"));
                return;
            }
        }
        if cx.sys.bluetooth != Some(true) {
            return;
        }
        let Some(all) = &self.blues else {
            body.push(Item::text("Looking for devices…"));
            return;
        };
        let row = |(i, g): (usize, &Gadget)| {
            let i = i as i64;
            Item::Row(Row {
                glyph: g.glyph,
                title: g.name.clone(),
                sub: if self.busy && self.joins == g.path {
                    "One moment…".into()
                } else {
                    g.state()
                },
                end: if g.paired {
                    End::Buttons(vec![("delete", (UNPAIR, i))])
                } else {
                    End::None
                },
                on: g.connected,
                msg: Some((BLUE, i)),
                ..Default::default()
            })
        };
        let some = |known: bool| {
            let of = move |g: &(usize, &Gadget)| (g.1.paired || g.1.connected) == known;
            all.iter().enumerate().filter(of).map(row)
        };
        if some(true).next().is_some() {
            body.push(Item::Head("Your devices".into()));
            body.extend(some(true));
        }
        body.push(Item::Head("Around you".into()));
        body.extend(some(false));
        if let Some(whole) = all.iter().find_map(|g| g.half_of()) {
            body.push(Item::text(format!(
                "Headphones can show up twice, and the one with LE in its name plays no sound. Set them to pairing \
                 mode and choose “{whole}”."
            )));
        }
        body.push(Item::text(
            "Tap one of yours to connect or disconnect it. To pair something new, set it to pairing \
             mode, then tap it here.",
        ));
    }

    fn hidden_page(&self, body: &mut Vec<Item>, cx: &Cx) {
        let (locks, safe) = (cx.cfg.on("hideLock"), self.secure(cx) != Method::Swipe);
        if locks && safe && !self.revealed {
            body.push(Item::row(
                "lock",
                "Show them",
                "With what unlocks your phone",
                (HIDDEN, 1),
            ));
            return;
        }
        let hidden = cx.cfg.list("hidden");
        let row = |(i, a): (usize, &Program)| {
            let i = i as i64;
            Item::Row(Row {
                glyph: (GLYPHS.iter().copied())
                    .find(|g| *g == a.glyph)
                    .unwrap_or("apps"),
                title: a.name.clone(),
                end: End::Buttons(vec![("add", (HIDE, i))]),
                msg: Some((LAUNCH, i)),
                ..Default::default()
            })
        };
        let there = cx.apps.iter().enumerate();
        body.extend(there.filter(|a| hidden.contains(&a.1.id)).map(row));
        body.push(Item::text(if hidden.is_empty() {
            "No app is hidden. Hold one in the app list to hide it."
        } else {
            "Tap one to open it. The plus puts it back into the app list."
        }));
        body.push(Item::switch(
            "lock",
            "Ask for the lock",
            if safe {
                "Before this page shows them. They also stay out of recent apps, and their notifications don't say what they are."
            } else {
                "Set a PIN or password under Lock screen first."
            },
            locks && safe,
            (HIDDEN, 2),
        ));
        body.push(Item::text(
            "This hides them from someone who holds your unlocked phone. Their files are not encrypted.",
        ));
    }

    /// For an app: in which folder of the app list it is. For a folder: its name and what is in it.
    fn folder_page(&self, body: &mut Vec<Item>, cx: &Cx) {
        let all = config::groups(cx.cfg);
        if !self.app.starts_with("folder-") {
            for (i, (_, name, apps)) in all.iter().enumerate() {
                let on = apps.contains(&self.app);
                body.push(Item::Row(Row {
                    glyph: "folder",
                    title: name.clone(),
                    sub: match apps.len() {
                        1 => "1 app".into(),
                        n => format!("{n} apps"),
                    },
                    on,
                    msg: Some((GROUP, i as i64)),
                    ..Default::default()
                }));
            }
            if all.iter().any(|g| g.2.contains(&self.app)) {
                body.push(Item::row(
                    "close",
                    "In no folder",
                    "Back into the list",
                    (GROUP, -1),
                ));
            }
            body.push(Item::Head("New folder".into()));
        }
        body.push(field(0, "Name", &self.fields[0], false));
        let own = all.iter().find(|g| g.0 == self.app);
        let ok = if self.app.starts_with("folder-") {
            "Rename"
        } else {
            "Create"
        };
        let mut b = vec![press(ok, Look::Filled, (NAMED, 0))];
        if own.is_some() {
            b.insert(0, press("Remove folder", Look::Quiet, (UNGROUP, 0)));
        }
        body.push(Item::Buttons(b));
        if let Some((_, _, apps)) = own {
            body.push(Item::Head("Apps in it".into()));
            let hidden = cx.cfg.list("hidden");
            let there = cx.apps.iter().enumerate();
            body.extend(there.filter(|a| !hidden.contains(&a.1.id)).map(|(i, a)| {
                let g = GLYPHS.iter().copied().find(|g| *g == a.glyph);
                Item::switch(
                    g.unwrap_or("apps"),
                    a.name.clone(),
                    "",
                    apps.contains(&a.id),
                    (MEMBER, i as i64),
                )
            }));
        }
    }
    /// The folders changed. `ends`: that was all there is to do here.
    fn regrouped(&mut self, ends: bool, cx: &mut Cx) {
        cx.out.extend([Out::Save(vec!["folders"]), Out::Reload]);
        if ends {
            cx.out.push(Out::Close);
        }
    }
    fn name_folder(&mut self, cx: &mut Cx) {
        let name = self.fields[0].trim().to_owned();
        if name.is_empty() {
            self.note = "Type a name first".into();
            return;
        }
        if self.app.starts_with("folder-") {
            config::rename_folder(cx.cfg, &self.app, &name);
        } else {
            config::new_group(cx.cfg, &name, &self.app);
        }
        self.regrouped(true, cx);
    }

    fn font_page(&self, body: &mut Vec<Item>, cx: &Cx) {
        let now = cx.cfg.str("font");
        let row = |name: &str, sub: &str, on: bool, n: i64| {
            Item::Row(Row {
                glyph: if on { "check" } else { "draft" },
                title: name.into(),
                sub: sub.into(),
                on,
                msg: Some((FONT, n)),
                ..Default::default()
            })
        };
        let auto = "Inter, Noto Sans or DejaVu Sans, whichever is there first";
        body.push(row("Automatic", auto, now.is_empty(), -1));
        body.push(Item::Head("Installed".into()));
        match &self.fonts {
            None => body.push(Item::text("Looking for fonts…")),
            Some(l) if l.is_empty() => body.push(Item::text(
                "None were found. This needs fontconfig, and fonts in ~/.local/share/fonts or from a package.",
            )),
            Some(l) => {
                body.extend((l.iter().enumerate()).map(|(i, f)| {
                    row(&f.name, "", f.name == now, i as i64)
                }));
                body.push(Item::text(
                    "Programs made with GTK and Qt use it too, from their next start, if they follow the shell's colours.",
                ));
            }
        }
    }

    fn network(&self, body: &mut Vec<Item>, cx: &Cx) {
        let y = cx.sys;
        let mut radio = |g, name, on: Option<bool>, n| {
            body.push(match on {
                Some(on) => Item::switch(g, name, "", on, (RADIO, n)),
                None => Item::info(g, name, "Not available"),
            });
        };
        radio("wifi", "Wi-Fi", y.wifi, 0);
        radio("flight", "Airplane mode", y.airplane, 2);
        if y.wifi != Some(true) {
            return;
        }
        body.push(Item::Head("Wi-Fi networks".into()));
        match &self.nets {
            None => body.push(Item::text("Looking for networks…")),
            Some(l) if l.is_empty() => body.push(Item::text("No networks in range.")),
            Some(l) => body.extend(l.iter().enumerate().map(|(i, n)| {
                let sub = match (n.active, n.known, n.kind) {
                    (true, ..) => "Connected",
                    (_, true, _) => "Saved",
                    (_, _, Kind::Other) => "Needs more than a password, so not from here",
                    (_, _, Kind::Open) => "Open: others can read what is sent",
                    _ => "",
                };
                // In words: not every font has signs for it.
                let bars = ["Weak", "Fair", "Good", "Strong"][n.bars() as usize - 1];
                let end = if n.known {
                    let mut b = vec![("delete", (FORGET, i as i64))];
                    if n.kind != Kind::Other {
                        b.insert(0, ("grid_view", (SHARE, i as i64)));
                    }
                    End::Buttons(b)
                } else {
                    End::Text(bars.into())
                };
                Item::Row(Row {
                    glyph: if n.kind == Kind::Open { "wifi" } else { "lock" },
                    title: n.name(),
                    sub: sub.into(),
                    end,
                    on: n.active,
                    msg: (n.kind != Kind::Other || n.known).then_some((NET, i as i64)),
                    ..Default::default()
                })
            })),
        }
    }

    fn security(&self, body: &mut Vec<Item>, cx: &Cx) {
        let m = self.secure(cx);
        let cannot = self.able.as_ref().and_then(|a| a.as_ref().err());
        if m == Method::Pin && self.able == Some(Ok(())) {
            body.push(Item::row(
                "keyboard",
                "Use your phone's password",
                "Asks for your PIN first",
                (METHOD, Method::Password as i64),
            ));
        }
        body.push(Item::Head("Unlock with".into()));
        for (to, g, t, s) in [
            (
                Method::Password,
                "keyboard",
                "Your phone's password",
                if cannot.is_some() {
                    "Can't be used here"
                } else {
                    "The one of your account"
                },
            ),
            (Method::Pin, "calculate", "PIN", "4 to 16 digits"),
            (Method::Swipe, "smartphone", "Swipe", "No protection"),
        ] {
            body.push(Item::Row(Row {
                glyph: g,
                title: t.into(),
                sub: s.into(),
                end: End::Check(m == to),
                on: m == to,
                msg: Some((METHOD, to as i64)),
                ..Default::default()
            }));
        }
        if let Some(e) = cannot {
            body.push(Item::text(format!("{e}.")));
        }
        if m == Method::Swipe {
            return;
        }
        let delay = cx.cfg.num("lockDelay") as i64;
        body.push(Item::Chips {
            title: if m == Method::Pin {
                "Ask for the PIN"
            } else {
                "Ask for the password"
            }
            .into(),
            list: DELAYS
                .iter()
                .enumerate()
                .map(|(n, (s, name))| (name.to_string(), *s == delay, (METHOD, 20 + n as i64)))
                .collect(),
        });
        if delay != 0 {
            body.push(Item::text(
                "Until then a swipe is enough after the screen went off. Lock, a restart and a wrong try always ask.",
            ));
        }
        self.fingers.view(body, FINGER);
        body.push(Item::Head("While locked".into()));
        body.push(Item::switch(
            "notes",
            "Show what notifications say",
            "Off shows only which app they are from",
            cx.cfg.on("lockNotes"),
            (METHOD, 10),
        ));
        body.push(Item::switch(
            "restart_alt",
            "Lock when the device starts",
            "Turn off if a login screen already asks",
            cx.cfg.on("lockOnStart"),
            (METHOD, 11),
        ));
    }

    /// Asks for what unlocks the phone.
    fn key(&self, cx: &Cx) -> Vec<Item> {
        let typed = &self.fields[0];
        match self.secure(cx) {
            Method::Swipe => vec![],
            Method::Pin => vec![pin(field(0, "Your PIN", typed, true))],
            Method::Password => vec![field(0, "Your phone's password", typed, true)],
        }
    }
    fn dialog(&self, cx: &Cx) -> Option<Dialog> {
        if let Some(s) = cx.sys.display.left {
            let s = if s == 1 {
                "1 second".into()
            } else {
                format!("{s} seconds")
            };
            return Some(Dialog {
                title: "Keep this resolution?".into(),
                body: vec![
                    Item::text(format!("It goes back by itself in {s}.")),
                    Item::Buttons(vec![
                        press("Go back", Look::Quiet, (KEEP, 0)),
                        press("Keep", Look::Filled, (KEEP, 1)),
                    ]),
                ],
            });
        }
        if let Some((code, asks)) = &self.code {
            let say = if *asks {
                "Does the other device show the same code?"
            } else {
                "Type this code on the other device, then Enter."
            };
            let mut b = vec![press("Cancel", Look::Quiet, (CODE, 0))];
            if *asks {
                b.push(press("Yes, pair", Look::Filled, (CODE, 1)));
            }
            return Some(Dialog {
                title: code.clone(),
                body: vec![Item::text(say), Item::Buttons(b)],
            });
        }
        let f = |i: usize| self.fields[i].as_str();
        let (title, mut body, ok) = match &self.ask {
            Ask::Nothing => return None,
            Ask::Join(n) => (n.name(), vec![field(0, "Password", f(0), true)], "Connect"),
            Ask::Share(n, Some(pic)) => {
                let code = Cell {
                    pic: Some(pic.clone()),
                    ..Default::default()
                };
                return Some(Dialog {
                    title: n.name(),
                    body: vec![
                        Item::Cells {
                            cols: 1,
                            high: 0.0,
                            gap: 0.0,
                            list: vec![code],
                        },
                        Item::text("Point another phone's camera at it to join this network."),
                        Item::Buttons(vec![press("Done", Look::Filled, (CANCEL, 0))]),
                    ],
                });
            }
            Ask::Share(n, None) => (format!("Share {}", n.name()), self.key(cx), "Show"),
            Ask::Reveal => ("Hidden apps".into(), self.key(cx), "Show"),
            Ask::Lock(to) => {
                let now = self.secure(cx);
                let mut b = vec![];
                if now != Method::Swipe {
                    b.push((if now == Method::Pin { pin } else { |f| f })(field(
                        0,
                        if now == Method::Pin {
                            "Your PIN now"
                        } else {
                            "Your phone's password"
                        },
                        f(0),
                        true,
                    )));
                }
                match to {
                    Method::Swipe => {}
                    Method::Pin => b.extend([
                        pin(field(1, "New PIN, 4 to 16 digits", f(1), true)),
                        pin(field(2, "The same again", f(2), true)),
                    ]),
                    Method::Password => b.extend([
                        Item::text("Type it once, to be sure that it opens this screen."),
                        field(1, "Your phone's password", f(1), true),
                    ]),
                }
                (
                    ["Remove the lock?", "Set a PIN", "Use your phone's password"][*to as usize]
                        .to_owned(),
                    b,
                    if *to == Method::Swipe {
                        "Remove"
                    } else {
                        "Set"
                    },
                )
            }
            Ask::Add => (
                "New user".into(),
                vec![
                    field(0, "Name", f(0), false),
                    field(1, "Login name", f(1), false),
                    field(2, "Their password", f(2), true),
                    field(3, "Your own password", f(3), true),
                ],
                "Add",
            ),
            Ask::Uninstall(a, from) => {
                let (mut b, mut ok) = (vec![], "Remove");
                match from {
                    None => b.push(Item::text("Looking where it came from…")),
                    Some(Err(e)) => {
                        b.push(Item::text(e.clone()));
                        ok = if a.id == "settings" { "OK" } else { "Hide it" };
                    }
                    Some(Ok(Source::Package(n, _))) => b.extend([
                        Item::text(format!(
                            "This removes the package {n} for everyone on this device. Your files stay."
                        )),
                        field(3, "Your own password", f(3), true),
                    ]),
                    Some(Ok(Source::Flatpak(..))) => {
                        b.push(Item::text("This removes the Flatpak. Your files stay."))
                    }
                    Some(Ok(Source::Entry)) => b.push(Item::text(
                        "Only its entry in the app list goes, into the trash. The program itself stays.",
                    )),
                }
                (format!("Remove {}?", a.name), b, ok)
            }
            Ask::Remove(p) => (
                format!("Remove {}?", p.full),
                vec![
                    Item::text("This deletes their files for good."),
                    field(3, "Your own password", f(3), true),
                ],
                "Delete user and files",
            ),
        };
        if !self.note.is_empty() || self.busy {
            body.push(Item::Text {
                text: if self.busy {
                    "One moment…".into()
                } else {
                    self.note.clone()
                },
                size: 14.0,
                dim: false,
                middle: false,
            });
        }
        let look = if matches!(self.ask, Ask::Remove(_) | Ask::Uninstall(_, Some(Ok(_)))) {
            Look::Danger
        } else {
            Look::Filled
        };
        body.push(Item::Buttons(vec![
            press("Cancel", Look::Quiet, (CANCEL, 0)),
            press(ok, look, (OK, 0)),
        ]));
        Some(Dialog { title, body })
    }

    /// The dialog's main button.
    fn act(&mut self, cx: &mut Cx) {
        if self.busy {
            return;
        }
        let f = self.fields.clone();
        self.note.clear();
        match &self.ask {
            Ask::Nothing => return,
            Ask::Join(n) => {
                if f[0].chars().count() < 8 && n.kind == Kind::Psk {
                    self.note = "It has at least 8 characters".into();
                    return;
                }
                let n = n.clone();
                cx.work(move || Joined(wifi::join(&n, &f[0])));
            }
            Ask::Share(_, Some(_)) => return,
            Ask::Share(n, None) => {
                let (n, dir) = (n.clone(), cx.cfg.dir().to_owned());
                cx.work(move || {
                    Shared(
                        opens(&dir, &f[0])
                            .and_then(|()| wifi::password(&n))
                            .and_then(|p| code(&wifi::invites(&n, &p))),
                    )
                });
            }
            Ask::Reveal => {
                let dir = cx.cfg.dir().to_owned();
                cx.work(move || Revealed(opens(&dir, &f[0])));
            }
            Ask::Lock(to) => {
                if *to == Method::Pin && f[1] != f[2] {
                    self.note = "The two PINs differ".into();
                    return;
                }
                let (to, dir) = (*to, cx.cfg.dir().to_owned());
                cx.work(move || Did(Vault::load(&dir).change(&f[0], to, &f[1])));
            }
            Ask::Uninstall(_, None) => return,
            Ask::Uninstall(a, Some(Err(_))) => {
                let id = a.id.clone();
                self.ask(Ask::Nothing, None, cx);
                return if id != "settings" {
                    self.hide(&id, true, cx)
                };
            }
            Ask::Uninstall(a, Some(Ok(from))) => {
                if from.asks() && f[3].is_empty() {
                    self.note = "Type your password first".into();
                    return;
                }
                let (a, from) = (a.clone(), from.clone());
                cx.work(move || Did(remove::remove(&a, &from, &f[3])));
            }
            Ask::Add => cx.work(move || Did(people::add(&f[3], &f[1], &f[0], &f[2]))),
            Ask::Remove(p) => {
                let name = p.name.clone();
                cx.work(move || Did(people::remove(&f[3], &name)));
            }
        }
        self.busy = true;
        cx.focus(None);
    }

    fn android(&self, body: &mut Vec<Item>) {
        let (t, s) = match self.droid.0 {
            "" => ("Looking", ""),
            "kernel" => (
                "This kernel can't run Android apps",
                "Waydroid needs the binder driver, which has to be part of the kernel",
            ),
            "missing" => (
                "Waydroid is not installed",
                "Install the waydroid package of your distribution, then come back",
            ),
            "init" => (
                "Waydroid needs its Android system",
                "Run this once in the terminal. It downloads about 1 GB: sudo waydroid init",
            ),
            "sound" => (
                "Sound is not running",
                "Waydroid needs PulseAudio, or PipeWire with its PulseAudio part (pipewire-pulse)",
            ),
            "stopped" => ("Ready to start", "Takes a moment the first time"),
            _ => ("Running", self.droid.1.as_str()),
        };
        body.extend([Item::Head("Waydroid".into()), Item::info("android", t, s)]);
        match self.droid.0 {
            "stopped" => body.push(Item::row(
                "play_arrow",
                if self.busy { "Starting" } else { "Start" },
                "",
                (DROID, 0),
            )),
            "running" => body.extend([
                Item::row("smartphone", "Open the Android screen", "", (DROID, 1)),
                Item::row(
                    "apps",
                    "Give each app its own window",
                    "Start Waydroid again afterwards",
                    (DROID, 2),
                ),
                Item::row("close", "Stop", "Frees memory and battery", (DROID, 3)),
            ]),
            _ => {}
        }
        body.push(Item::text(
            "Installed Android apps appear among your other apps.",
        ));
    }

    fn storage(&self, body: &mut Vec<Item>) {
        let Some(u) = &self.room else {
            body.push(Item::text("Counting…"));
            return;
        };
        for (i, d) in u.drives.iter().enumerate() {
            let used = d.all.saturating_sub(d.free);
            if i > 0 {
                body.push(Item::Head(d.name.clone()));
            }
            body.push(Item::Hero {
                top: format!("{} of {} used", bytes(used), bytes(d.all)),
                name: format!("{} free", bytes(d.free)),
                sub: if i > 0 {
                    d.path.to_string_lossy().into_owned()
                } else {
                    d.name.clone()
                },
            });
            body.push(Item::Meter(used as f32 / d.all.max(1) as f32));
        }
        body.push(Item::Head("In your files".into()));
        let row = |glyph, title: &str, size: u64, msg| {
            Item::Row(Row {
                glyph,
                title: title.into(),
                end: End::Text(bytes(size)),
                msg,
                ..Default::default()
            })
        };
        for (i, s) in u.shelves.iter().enumerate() {
            body.push(row(s.glyph, s.name, s.size, Some((SHELF, i as i64))));
        }
        body.push(row("folder", "Everything else", u.rest, None));
        body.push(Item::Head("Free up space".into()));
        body.push(row("delete", "Trash", u.trash, None));
        body.push(row("music_note", "Songs from the web", u.songs, None));
        let mut buttons = vec![];
        if u.trash > 0 {
            let (name, look) = if self.sure {
                ("Delete for good", Look::Danger)
            } else {
                ("Empty the trash", Look::Tonal)
            };
            buttons.push(press(name, look, (EMPTY, 0)));
        }
        if u.songs > 0 {
            buttons.push(press("Remove songs", Look::Tonal, (CACHED, 0)));
        }
        if self.busy {
            body.push(Item::text("One moment…"));
        } else if !buttons.is_empty() {
            body.push(Item::Buttons(buttons));
        }
        body.push(Item::text(
            "Songs from the web are downloaded again when they are played. Programs and the system take the rest.",
        ));
    }

    fn about(&self, body: &mut Vec<Item>, cx: &Cx) {
        if self.facts.is_empty() {
            body.push(Item::text("Looking…"));
            return;
        }
        // As phones from Xiaomi show it: the device large, then its main figures on tiles.
        let o = &self.overview;
        body.push(Item::Hero {
            top: o.model.clone(),
            name: "pShell".into(),
            sub: env!("CARGO_PKG_VERSION").into(),
        });
        // "3.1 / 16 GB": the unit once where both have it.
        let of = |(used, total): (u64, u64)| {
            let (u, t) = (bytes(used), bytes(total));
            match (u.rsplit_once(' '), t.rsplit_once(' ')) {
                (Some((n, a)), Some((_, b))) if a == b => format!("{n} / {t}"),
                _ => format!("{u} / {t}"),
            }
        };
        let part = |(used, total): (u64, u64)| (total > 0).then(|| used as f32 / total as f32);
        let (w, h) = ((cx.size.0 * cx.k) as i32, (cx.size.1 * cx.k) as i32);
        body.push(Item::Tiles(vec![
            Tile {
                glyph: "smartphone",
                title: "Device name".into(),
                value: if o.name.is_empty() {
                    o.model.clone()
                } else {
                    o.name.clone()
                },
                meter: None,
            },
            Tile {
                glyph: "storage",
                title: "Storage".into(),
                value: of(o.storage),
                meter: part(o.storage),
            },
        ]));
        let screen = if o.screen.is_empty() {
            format!("{} × {}", w.max(h), w.min(h))
        } else {
            o.screen.clone()
        };
        for (title, value) in [
            ("Processor", format!("{}, {} cores", o.processor, o.cores)),
            ("Memory", of(o.memory)),
            ("Screen", screen),
            ("System", o.system.clone()),
            ("Kernel", o.kernel.clone()),
        ] {
            body.push(Item::Row(Row {
                title: title.into(),
                end: End::Text(value),
                ..Default::default()
            }));
        }
        let mut n = 0;
        for (title, list) in &self.facts {
            body.push(Item::Head((*title).into()));
            for f in list {
                let hidden = f.private && !self.open.contains(f.name);
                body.push(Item::Row(Row {
                    title: f.name.into(),
                    sub: if hidden {
                        "Tap to show".into()
                    } else {
                        f.value.clone()
                    },
                    msg: f.private.then_some((FACT, n)),
                    tall: true,
                    ..Default::default()
                }));
                n += 1;
            }
        }
        body.push(Item::Head("Software licences".into()));
        body.push(Item::text("pShell © 2026 apex.sur. Free software under the GNU AGPL version 3 or later, without warranty."));
        body.push(Item::text("Licence texts, credits and third-party notices are in /usr/share/doc/pshell or /usr/share/licenses/pshell."));
        body.push(Item::Head("Start over".into()));
        body.push(Item::row(
            "smartphone",
            "Run the setup again",
            "Wi-Fi, colours, gestures and the lock",
            (SETUP, 0),
        ));
        body.push(Item::row(
            "restart_alt",
            if self.sure {
                "Tap again to reset every setting"
            } else {
                "Reset settings"
            },
            "Colours, layout and icons. Notes, files and the lock stay.",
            (RESET, 0),
        ));
    }

    fn icon(&self, body: &mut Vec<Item>, cx: &Cx) {
        let Some(app) = cx.apps.iter().find(|a| a.id == self.app) else {
            return;
        };
        let th = Theme::new(cx.cfg.seed(), cx.cfg.on("dark"), cx.cfg.str("style"));
        let face = crate::draw::icons::face(app, cx.cfg, &th, (72.0 * cx.k) as i32);
        let pick = |k: &str| {
            cx.cfg.all["icons"][&self.app][k]
                .as_str()
                .unwrap_or("")
                .to_owned()
        };
        body.push(Item::Cells {
            cols: 1,
            high: 112.0,
            gap: 0.0,
            list: vec![Cell {
                pic: Some(Pic(face.into())),
                label: app.name.clone(),
                ..Default::default()
            }],
        });
        if !cx.cfg.on("themedIcons") {
            body.push(Item::Head("Colour".into()));
            let now = pick("color");
            body.push(Item::Cells {
                cols: if cx.wide { 10 } else { 5 },
                high: 84.0,
                gap: 4.0,
                list: SEEDS
                    .iter()
                    .enumerate()
                    .map(|(n, (name, s))| Cell {
                        pic: Some(dot(*s, cx.k)),
                        label: name.to_string(),
                        on: now == format!("#{s:06x}"),
                        msg: Some((TINT, n as i64)),
                        ..Default::default()
                    })
                    .collect(),
            });
        }
        body.push(Item::Head("Symbol".into()));
        let now = pick("glyph");
        body.push(Item::Cells {
            cols: if cx.wide { 12 } else { 6 },
            high: 0.0,
            gap: 4.0,
            list: GLYPHS
                .iter()
                .enumerate()
                .map(|(n, g)| Cell {
                    glyph: g,
                    on: now == *g,
                    msg: Some((GLYPH, n as i64)),
                    ..Default::default()
                })
                .collect(),
        });
        body.push(Item::Buttons(vec![press(
            "Use its own icon",
            Look::Tonal,
            (PLAIN, 0),
        )]));
    }
    fn change_icon(&mut self, key: &str, v: String, cx: &mut Cx) {
        let mut all = cx.cfg.all["icons"].as_object().cloned().unwrap_or_default();
        if key.is_empty() {
            all.remove(&self.app);
        } else {
            let one = all
                .entry(self.app.clone())
                .or_insert_with(|| serde_json::json!({}));
            if let Some(o) = one.as_object_mut() {
                o.remove("file");
                o.insert(key.into(), v.into());
            }
        }
        self.set("icons", all, cx);
    }
}

/// A disc of one colour. Kept, because a new picture each time would be drawn again each time.
fn dot(rgb: u32, k: f32) -> Pic {
    use std::sync::Mutex;
    static MADE: Mutex<Vec<(u32, i32, Pic)>> = Mutex::new(vec![]);
    let px = (44.0 * k) as i32;
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(d) = made.iter().find(|d| (d.0, d.1) == (rgb, px)) {
        return d.2.clone();
    }
    let pic = Pic(crate::draw::icons::plate("circle", px, rgb).into());
    made.push((rgb, px, pic.clone()));
    pic
}

/// How a wallpaper is written in the settings: ours by name, because the folder may move.
fn paper(p: &std::path::Path) -> String {
    if crate::launcher::wallpaper_folders()
        .iter()
        .any(|d| p.parent() == Some(d))
    {
        format!(
            "picture:{}",
            p.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .trim_end_matches("-tall")
        )
    } else {
        format!("file://{}", p.to_string_lossy().replace(' ', "%20"))
    }
}

/// `locale -a` as (id, name): UTF-8 ones, without the C locale.
fn languages(listed: &str) -> Vec<(String, String)> {
    const NAMES: [(&str, &str); 34] = [
        ("ar", "العربية"),
        ("bg", "Български"),
        ("ca", "Català"),
        ("cs", "Čeština"),
        ("da", "Dansk"),
        ("de", "Deutsch"),
        ("el", "Ελληνικά"),
        ("en", "English"),
        ("es", "Español"),
        ("et", "Eesti"),
        ("fi", "Suomi"),
        ("fr", "Français"),
        ("he", "עברית"),
        ("hi", "हिन्दी"),
        ("hr", "Hrvatski"),
        ("hu", "Magyar"),
        ("id", "Indonesia"),
        ("it", "Italiano"),
        ("ja", "日本語"),
        ("ko", "한국어"),
        ("lt", "Lietuvių"),
        ("lv", "Latviešu"),
        ("nb", "Norsk bokmål"),
        ("nl", "Nederlands"),
        ("pl", "Polski"),
        ("pt", "Português"),
        ("ro", "Română"),
        ("ru", "Русский"),
        ("sk", "Slovenčina"),
        ("sl", "Slovenščina"),
        ("sv", "Svenska"),
        ("tr", "Türkçe"),
        ("uk", "Українська"),
        ("zh", "中文"),
    ];
    let one = |id: &str| {
        let (place, rest) = id.split_once('.')?;
        let set = rest.split('@').next()?.to_lowercase();
        let (lang, land) = place.split_once('_').unwrap_or((place, ""));
        if !matches!(set.as_str(), "utf8" | "utf-8") || !(2..4).contains(&lang.len()) {
            return None;
        }
        let name = NAMES.iter().find(|n| n.0 == lang).map_or(lang, |n| n.1);
        Some((
            id.to_owned(),
            if land.is_empty() {
                name.into()
            } else {
                format!("{name} ({land})")
            },
        ))
    };
    let mut all: Vec<_> = listed.split_whitespace().filter_map(one).collect();
    // The shell's own, which also work where the system can't say what it has, as on Alpine.
    for (short, id, name, _) in tongue::ALL {
        if !all.iter().any(|(i, _)| i.split('_').next() == Some(short)) {
            all.push((id.into(), name.into()));
        }
    }
    if !all.iter().any(|(i, _)| i.starts_with("en")) {
        all.push(("en_US.UTF-8".into(), "English".into()));
    }
    all.sort_by(|a, b| a.1.cmp(&b.1));
    all.dedup();
    all
}

impl App for Prefs {
    fn opened(&mut self, what: &str, cx: &mut Cx) {
        if what.is_empty() && !self.page.is_empty() {
            // Back from the home screen or the recent apps: it is as it was left.
            return self.look(cx);
        }
        // A page, and maybe what it is about.
        let (what, about) = what.split_once(':').unwrap_or((what, ""));
        let name = PAGES
            .iter()
            .copied()
            .find(|p| *p == what)
            .unwrap_or("About");
        self.me = people::everyone()
            .into_iter()
            .find(|p| p.me)
            .map(|p| p.full)
            .filter(|n| !n.is_empty())
            .or_else(|| std::env::var("USER").ok())
            .unwrap_or_else(|| "You".into());
        if name == "Icon" {
            // Straight from the app's menu: going back leads to all icons, not to the list of apps.
            self.app = about.into();
            self.go(name, cx);
            self.from = "Icons";
            return;
        }
        if name == "Folder" {
            self.app = about.into();
            self.go(name, cx);
            let named = cx.cfg.all["folders"]
                .get(about)
                .and_then(|f| f["name"].as_str());
            self.fields[0] = named.unwrap_or_default().into();
            return;
        }
        self.go(name, cx);
        if name == "Apps"
            && let Some(a) = cx.apps.iter().find(|a| a.id == about).cloned()
        {
            self.uninstall(a, cx);
        }
        if name == "Network" {
            self.wants = about.into();
        }
        // Files was asked to choose one, and this is it.
        let file = PathBuf::from(about.split_once('=').map_or(about, |a| a.1));
        if !file.is_absolute() {
            return;
        }
        match name {
            "Notifications" => {
                let event = about.split('=').next().unwrap_or_default();
                if let Some(e) = sounds::EVENTS.iter().find(|e| e.0 == event) {
                    self.sound(e.0, Some(&file), cx);
                    cx.change(Change::Hear(e.0));
                }
            }
            "Colour" => {
                if let Some(c) = crate::draw::theme::seed_of(about.as_ref()) {
                    cx.set("seed", format!("#{c:06x}"));
                    let today = agenda::now().date().to_string();
                    cx.set("wallpaperDay", today);
                    self.set("wallpaper", paper(about.as_ref()), cx);
                } else {
                    self.note = "This picture can't be opened".into();
                }
            }
            "Users" => {
                let file = PathBuf::from(about);
                cx.work(move || Faced(people::set_face(Some(&file))));
            }
            _ => {}
        }
    }

    fn view(&mut self, cx: &Cx) -> View {
        let mut body = vec![];
        self.table(&mut body, cx);
        let mut title = page(self.page).0.to_owned();
        let note = if matches!(self.ask, Ask::Nothing) {
            self.note.clone()
        } else {
            String::new()
        };
        match self.page {
            "Network" => self.network(&mut body, cx),
            "Bluetooth" => self.bluetooth(&mut body, cx),
            "Security" => {
                // The PIN and the like first, then how the lock screen looks.
                let look = std::mem::take(&mut body);
                self.security(&mut body, cx);
                body.extend(look);
            }
            "Android" => self.android(&mut body),
            "About" => self.about(&mut body, cx),
            "Storage" => self.storage(&mut body),
            "Font" => self.font_page(&mut body, cx),
            "Layout" => {
                let now = cx.cfg.str("hardLayout");
                let row = |id: &str, name: &str, sub: &str, n: i64| {
                    Item::Row(Row {
                        glyph: if now == id { "check" } else { "keyboard" },
                        title: name.into(),
                        sub: sub.into(),
                        on: now == id,
                        msg: Some((BOARD, n)),
                        ..Default::default()
                    })
                };
                let found = boards::find(boards::system()).map_or("American", |l| l.name);
                body.push(row("", "Automatic", &format!("The system's: {found}"), -1));
                body.push(row(boards::US, "American", "", -2));
                let all = boards::all().iter().enumerate();
                body.extend(all.map(|(i, l)| row(l.id, l.name, "", i as i64)));
                body.push(Item::text(
                    "For keyboards with a cable or over Bluetooth. The key with the logo and the space bar change to the American layout and back.",
                ));
            }
            "Hidden" => self.hidden_page(&mut body, cx),
            "Folder" => self.folder_page(&mut body, cx),
            "Widgets" => {
                let one = |(i, (key, title)): (usize, (&str, &str))| Cell {
                    pic: cx.signs.get(&format!("widget {key}")).cloned(),
                    label: title.into(),
                    msg: Some((WIDGET, i as i64)),
                    ..Default::default()
                };
                body.push(Item::Cells {
                    cols: ((cx.size.0 / 180.0) as i32).clamp(2, 5),
                    high: 138.0,
                    gap: 12.0,
                    list: crate::launcher::gallery().enumerate().map(one).collect(),
                });
                body.push(Item::text(
                    "Tap one to put it on the home screen. Hold it there to move it or make it larger: most show more then.",
                ));
            }
            "Users" => {
                body.push(Item::Head("People on this device".into()));
                body.extend(self.people.iter().enumerate().map(|(i, p)| {
                    let end = if p.me && self.face.is_some() {
                        End::Buttons(vec![("close", (FACE, 1))])
                    } else if p.me {
                        End::None
                    } else {
                        End::Buttons(vec![("delete", (USER, i as i64))])
                    };
                    Item::Row(Row {
                        glyph: "person",
                        pic: self.face.clone().filter(|_| p.me),
                        title: p.full.clone(),
                        sub: if p.me {
                            "You · Tap to choose a picture".into()
                        } else {
                            p.name.clone()
                        },
                        msg: p.me.then_some((FACE, 0)),
                        end,
                        ..Default::default()
                    })
                }));
                body.push(Item::row("add", "Add a user", "", (USER, -1)));
                body.push(Item::text("Each person has their own apps, files, colours and lock. To change over, hold the power button and choose Switch user. That closes your apps."));
            }
            "Language" => {
                let now = cx.cfg.str("language");
                let row = |name: &str, on, n| {
                    Item::Row(Row {
                        title: name.into(),
                        end: End::Check(on),
                        on,
                        msg: Some((LANG, n)),
                        ..Default::default()
                    })
                };
                body.push(row("Same as the system", now.is_empty(), -1));
                body.extend(
                    self.langs
                        .iter()
                        .enumerate()
                        .map(|(i, (id, name))| row(name, now == id, i as i64)),
                );
                body.push(Item::text("Other apps use it from their next start. The shell itself has English, German, Spanish, French and Portuguese."));
            }
            "Notifications" => {
                // Each app's volume, under the device's.
                let at = body
                    .iter()
                    .position(|i| matches!(i, Item::Head(h) if h == "Sounds"))
                    .unwrap_or(body.len());
                let mut more = vec![Item::Head("App volume".into())];
                match &self.streams {
                    None => more.push(Item::text("Looking for apps playing sound…")),
                    Some(l) if l.is_empty() => more.push(Item::text(
                        "Apps playing sound show here, each with its own volume.",
                    )),
                    Some(l) => more.extend(l.iter().enumerate().map(|(n, s)| Item::Slide {
                        glyph: if s.muted || s.volume == 0.0 {
                            "volume_off"
                        } else {
                            "music_note"
                        },
                        title: s.name.clone(),
                        shown: format!("{}%", (s.volume * 100.0).round()),
                        value: if s.muted { 0.0 } else { s.volume },
                        msg: (MIX, n as i64),
                    })),
                }
                body.splice(at..at, more);
                body.push(Item::row("chat", "Send a test notification", "", (TEST, 0)));
                let (known, muted) = (cx.cfg.list("notifiers"), cx.cfg.list("muted"));
                if !known.is_empty() {
                    body.push(Item::Head("Allow notifications from".into()));
                    body.extend(known.iter().enumerate().map(|(i, n)| {
                        Item::switch("", n.clone(), "", !muted.contains(n), (MUTE, i as i64))
                    }));
                }
            }
            "Keys" => {
                body.push(Item::row(
                    "delete",
                    "Forget learned words",
                    "",
                    (UNLEARN, 0),
                ));
                body.push(Item::text("English words come with pShell. For other languages, install their hunspell dictionary; the language is the one in Settings > Language."));
            }
            "Terminal" => self.term.view(&mut body, TERM, self.busy),
            "Apps" => {
                let hidden = cx.cfg.list("hidden");
                let row = |(i, a): (usize, &Program)| {
                    let i = i as i64;
                    let own = a.file.as_os_str().is_empty();
                    let mut end = vec![];
                    if a.id != "settings" {
                        end.push(("visibility_off", (HIDE, i)));
                    }
                    if !own {
                        end.push(("delete", (AWAY, i)));
                    }
                    Item::Row(Row {
                        glyph: (GLYPHS.iter().copied())
                            .find(|g| *g == a.glyph)
                            .unwrap_or("apps"),
                        title: a.name.clone(),
                        sub: if own {
                            "Part of the shell"
                        } else {
                            "Installed"
                        }
                        .into(),
                        end: End::Buttons(end),
                        ..Default::default()
                    })
                };
                let all = || cx.apps.iter().enumerate();
                body.push(Item::row(
                    "visibility_off",
                    "Hidden apps",
                    if cx.cfg.on("hideLock") {
                        "Behind your lock".into()
                    } else {
                        match all().filter(|a| hidden.contains(&a.1.id)).count() {
                            0 => "None".into(),
                            n => n.to_string(),
                        }
                    },
                    (HIDDEN, 0),
                ));
                body.push(Item::Head("In the app list".into()));
                body.extend(all().filter(|a| !hidden.contains(&a.1.id)).map(row));
                body.push(Item::text(
                    "The crossed-out eye hides an app. It stays installed, and is under Hidden apps.",
                ));
            }
            "IconPicker" => {
                let custom = &cx.cfg.all["icons"];
                let secret =
                    |a: &Program| cx.cfg.on("hideLock") && cx.cfg.list("hidden").contains(&a.id);
                let shown = cx.apps.iter().enumerate().filter(|a| !secret(a.1));
                body.extend(shown.map(|(i, a)| {
                    let g = GLYPHS
                        .iter()
                        .copied()
                        .find(|g| *g == a.glyph)
                        .unwrap_or("apps");
                    Item::row(
                        g,
                        a.name.clone(),
                        if custom.get(&a.id).is_some() {
                            "Changed"
                        } else {
                            ""
                        },
                        (APP, i as i64),
                    )
                }));
            }
            "Icon" => {
                title = "Icon".into();
                self.icon(&mut body, cx);
            }
            _ => {}
        }
        let two = self.two_panes(cx);
        if two {
            self.badges(cx);
        }
        if two && self.from.is_empty() {
            // The bar is over the list; the page has its name on top.
            body.insert(
                0,
                Item::Text {
                    text: std::mem::replace(&mut title, "Settings".into()),
                    size: 24.0,
                    dim: false,
                    middle: false,
                },
            );
        }
        View {
            title,
            // Beside the list, only pages within a page go back.
            back: !two || !self.from.is_empty(),
            body,
            side: if two { self.side() } else { vec![] },
            side_part: 36,
            said: note,
            dialog: self.dialog(cx),
            ..Default::default()
        }
    }

    fn tap(&mut self, (kind, n): Msg, cx: &mut Cx) {
        self.note.clear();
        let at = n.max(0) as usize;
        if kind == SIDE {
            if let Some(p) = crate::launcher::settings::PAGES.get(at) {
                self.go(p.0, cx);
            }
            return;
        }
        match kind {
            ITEM => match page(self.page).1.get(at) {
                Some(Switch(k, ..)) => {
                    let on = !cx.cfg.on(k);
                    self.set(k, on, cx);
                }
                Some(Page(p, ..)) => self.go(p, cx),
                _ => {}
            },
            CHOICE => {
                if let Some(Signs(k, l)) = page(self.page).1.get(at / 100) {
                    let v = l.get(at % 100).map_or("none", |s| s.0);
                    return self.set(k, v, cx);
                }
                if let Some(Pick(k, _, l)) = page(self.page).1.get(at / 100)
                    && let Some((v, _)) = l.get(at % 100)
                {
                    let v = value(v, &cx.cfg.all[*k]);
                    self.set(k, v, cx);
                }
            }
            SIZE => {
                if let Some(s) = cx.sys.display.sizes.get(at) {
                    // As it reads, and not 0.8999999761581421.
                    let s = (*s as f64 * 100.0).round() / 100.0;
                    self.set("displaySize", s, cx);
                }
            }
            MODE => {
                let mode = cx.sys.display.modes.get(at).filter(|_| n >= 0).copied();
                if mode != cx.sys.display.mode {
                    cx.change(Change::Mode(mode));
                }
            }
            KEEP => cx.change(Change::Keep(n == 1)),
            SEED => {
                // Harpia is steel whatever the colour is, so the choice would change nothing.
                if cx.cfg.str("style") == "harpia" {
                    self.set("style", "tonal", cx);
                }
                self.set("seed", format!("#{:06x}", SEEDS[at].1), cx);
            }
            PAPER if n == -4 => cx
                .out
                .push(Out::Go("files", "choose:picture:Colour".into())),
            UNLEARN => {
                crate::services::words::Learned::forget();
                cx.change(Change::Forget);
                self.note = "Forgotten".into();
            }
            THEME => {
                let t = match n {
                    -1 => String::new(),
                    -2 => sounds::OWN.into(),
                    _ => self.themes.get(at).cloned().unwrap_or_default(),
                };
                self.set("soundTheme", t, cx);
                cx.change(Change::Hear(sounds::EVENTS[0].0));
            }
            SOUND => {
                let event = sounds::EVENTS[at].0;
                let what = format!("choose:sound:Notifications:{event}");
                cx.out.push(Out::Go("files", what));
            }
            HEAR => cx.change(Change::Hear(sounds::EVENTS[at].0)),
            UNSOUND => self.sound(sounds::EVENTS[at].0, None, cx),
            FACE if n == 0 => cx.out.push(Out::Go("files", "choose:picture:Users".into())),
            FACE => cx.work(|| Faced(people::set_face(None))),
            PAPER if n == -2 => cx.out.push(Out::Go("gallery", String::new())),
            PAPER => {
                let v = if n < 0 {
                    if n == -1 { "harpia" } else { "bloom" }.into()
                } else {
                    self.papers.get(at).map(|p| paper(p)).unwrap_or_default()
                };
                // The colours follow a picture, as on Android.
                if let Some(c) = self
                    .papers
                    .get(at)
                    .filter(|_| n >= 0)
                    .and_then(|p| crate::draw::theme::seed_of(p))
                {
                    cx.set("seed", format!("#{c:06x}"));
                }
                // One that was chosen stays at least for today.
                let today = agenda::now().date().to_string();
                cx.set("wallpaperDay", today);
                self.set("wallpaper", v, cx);
            }
            TILE => {
                let (k, mut on) = (TILES[at].0, cx.cfg.list("tiles"));
                if on.iter().any(|t| t == k) {
                    on.retain(|t| t != k)
                } else {
                    on.push(k.into())
                }
                self.set("tiles", on, cx);
            }
            CUT => {
                cutout::choose(cx.cfg, at);
                cx.out.extend([
                    Out::Save(vec!["cutout", "cutX", "cutY", "cutW", "cutH"]),
                    Out::Reload,
                ]);
            }
            CUTS => {
                let on = !cx.cfg.on("cutOutline");
                self.set("cutOutline", on, cx);
            }
            RADIO => {
                let y = cx.sys;
                let c = [
                    Change::Wifi(y.wifi != Some(true)),
                    Change::Bluetooth(y.bluetooth != Some(true)),
                    Change::Airplane(y.airplane != Some(true)),
                ][at.min(2)];
                cx.change(c);
            }
            NET => {
                let Some(net) = self.nets.as_ref().and_then(|l| l.get(at)).cloned() else {
                    return;
                };
                if net.active || self.busy {
                } else if net.known || net.kind == Kind::Open {
                    self.note = format!("Connecting to {}…", net.name());
                    self.busy = true;
                    cx.work(move || Joined(wifi::join(&net, "")));
                } else {
                    self.ask(Ask::Join(net), Some(0), cx);
                }
            }
            BLUE | UNPAIR => {
                let Some(g) = self.blues.as_ref().and_then(|l| l.get(at)).cloned() else {
                    return;
                };
                if self.busy {
                    return;
                }
                (self.busy, self.joins) = (true, g.path.clone());
                self.note.clear();
                cx.work(move || {
                    Blued(match kind {
                        UNPAIR => blue::forget(&g),
                        _ if g.connected => blue::leave(&g),
                        _ => blue::join(&g),
                    })
                });
            }
            CODE => {
                self.code = None;
                blue::answer(n == 1);
            }
            HIDDEN if n == 2 => {
                if self.secure(cx) != Method::Swipe {
                    let on = !cx.cfg.on("hideLock");
                    self.revealed = true; // whoever turned it on sees them already
                    self.set("hideLock", on, cx);
                }
            }
            HIDDEN => {
                if n == 0 {
                    self.go("Hidden", cx);
                }
                if cx.cfg.on("hideLock") && self.secure(cx) != Method::Swipe {
                    self.ask(Ask::Reveal, Some(0), cx);
                }
            }
            LAUNCH => {
                if let Some(a) = cx.apps.get(at) {
                    cx.out.push(Out::Go("app", a.id.clone()));
                }
            }
            WIDGET => {
                if let Some((key, _)) = crate::launcher::gallery().nth(at) {
                    cx.out.push(Out::Close);
                    cx.change(Change::Widget(key));
                }
            }
            GROUP => {
                let all = config::groups(cx.cfg);
                let to = all.get(at).filter(|_| n >= 0).map(|g| g.0.as_str());
                config::regroup(cx.cfg, &self.app, to);
                self.regrouped(true, cx);
            }
            NAMED => self.name_folder(cx),
            UNGROUP => {
                config::ungroup(cx.cfg, &self.app);
                self.regrouped(true, cx);
            }
            MEMBER => {
                if let Some(a) = cx.apps.get(at).map(|a| a.id.clone()) {
                    let all = config::groups(cx.cfg);
                    let own = all.iter().find(|g| g.0 == self.app);
                    let out = own.is_some_and(|g| g.2.contains(&a));
                    let last = out && own.is_some_and(|g| g.2.len() == 1);
                    config::regroup(cx.cfg, &a, (!out).then_some(self.app.as_str()));
                    self.regrouped(last, cx);
                }
            }
            BOARDS => self.go("Layout", cx),
            BOARD => {
                let id = match n {
                    -1 => "",
                    -2 => boards::US,
                    _ => boards::all().get(at).map_or("", |l| l.id),
                };
                self.set("hardLayout", id, cx);
            }
            FONTS => self.go("Font", cx),
            FONT => {
                let f = (self.fonts.iter().flatten()).nth(n.max(0) as usize);
                let f = f.filter(|_| n >= 0).cloned();
                cx.work(move || {
                    let name = f.as_ref().map_or(String::new(), |f| f.name.clone());
                    Lettered(fonts::choose(f.as_ref()).map(|()| name))
                });
            }
            SHARE => {
                if let Some(net) = self.nets.as_ref().and_then(|l| l.get(at)).cloned()
                    && !self.busy
                {
                    let safe = self.secure(cx) != Method::Swipe;
                    self.ask(Ask::Share(net, None), safe.then_some(0), cx);
                    if !safe {
                        self.act(cx);
                    }
                }
            }
            FORGET => {
                if let Some(net) = self.nets.as_ref().and_then(|l| l.get(at)).cloned() {
                    self.note = format!("Forgetting {}", net.name());
                    cx.work(move || Joined(wifi::forget(&net)));
                }
            }
            OK => self.act(cx),
            CANCEL => self.ask(Ask::Nothing, None, cx),
            METHOD if n == 10 || n == 11 => {
                let k = if n == 10 { "lockNotes" } else { "lockOnStart" };
                let on = !cx.cfg.on(k);
                self.set(k, on, cx);
            }
            METHOD if n >= 20 => {
                if let Some((s, _)) = DELAYS.get(at - 20) {
                    self.set("lockDelay", *s, cx);
                }
            }
            METHOD => {
                let to = [Method::Swipe, Method::Pin, Method::Password][at.min(2)];
                let now = self.secure(cx);
                if to == Method::Password
                    && to != now
                    && let Some(Err(e)) = &self.able
                {
                    self.note = format!("{e}. You can use a PIN.");
                } else if to != now || to == Method::Pin {
                    self.ask(
                        Ask::Lock(to),
                        Some(if now == Method::Swipe { 1 } else { 0 }),
                        cx,
                    );
                }
            }
            USER if n < 0 => self.ask(Ask::Add, Some(0), cx),
            USER => {
                if let Some(p) = self.people.get(at).cloned() {
                    self.ask(Ask::Remove(p), Some(3), cx);
                }
            }
            LANG => {
                let v = if n < 0 {
                    String::new()
                } else {
                    self.langs.get(at).map(|l| l.0.clone()).unwrap_or_default()
                };
                self.set("language", v, cx);
            }
            DROID => {
                let run = |l: &[&str]| Out::Run(l.iter().map(|s| s.to_string()).collect());
                cx.out.push(match n {
                    0 => run(&["waydroid", "session", "start"]),
                    1 => run(&["waydroid", "show-full-ui"]),
                    2 => run(&[
                        "waydroid",
                        "prop",
                        "set",
                        "persist.waydroid.multi_windows",
                        "true",
                    ]),
                    _ => run(&["waydroid", "session", "stop"]),
                });
                self.busy = n == 0;
            }
            FACT => {
                if let Some(f) = self.facts.iter().flat_map(|g| &g.1).nth(at)
                    && !self.open.remove(f.name)
                {
                    self.open.insert(f.name);
                }
            }
            SETUP => cx.out.push(Out::Go("setup", String::new())),
            RESET if self.sure => {
                self.sure = false;
                let keys = crate::config::reset(cx.cfg);
                cx.out.extend([Out::Save(keys), Out::Reload]);
                self.note = "Settings are as they were at first".into();
            }
            RESET => self.sure = true,
            SHELF => {
                if let Some(s) = self.room.as_ref().and_then(|u| u.shelves.get(at)) {
                    let p = s.path.to_string_lossy().into_owned();
                    cx.out.push(Out::Go("files", p));
                }
            }
            EMPTY | CACHED if self.busy => {}
            EMPTY if !self.sure => self.sure = true,
            EMPTY => {
                (self.sure, self.busy) = (false, true);
                cx.work(|| {
                    disk::empty_trash();
                    Room(disk::usage())
                });
            }
            CACHED => {
                (self.sure, self.busy) = (false, true);
                cx.work(|| {
                    disk::clear(&crate::services::player::cache());
                    Room(disk::usage())
                });
            }
            HIDE => {
                if let Some(id) = cx.apps.get(at).map(|a| a.id.clone()) {
                    let on = !cx.cfg.list("hidden").contains(&id);
                    self.hide(&id, on, cx);
                }
            }
            AWAY => {
                if let Some(a) = cx.apps.get(at).cloned() {
                    self.uninstall(a, cx);
                }
            }
            APP => {
                if let Some(a) = cx.apps.get(at) {
                    self.app = a.id.clone();
                    self.go("Icon", cx);
                }
            }
            GLYPH => self.change_icon("glyph", GLYPHS[at].into(), cx),
            TINT => self.change_icon("color", format!("#{:06x}", SEEDS[at].1), cx),
            PLAIN => self.change_icon("", String::new(), cx),
            MUTE => {
                let (known, mut muted) = (cx.cfg.list("notifiers"), cx.cfg.list("muted"));
                if let Some(k) = known.get(at) {
                    if muted.contains(k) {
                        muted.retain(|m| m != k)
                    } else {
                        muted.push(k.clone())
                    }
                    self.set("muted", muted, cx);
                }
            }
            TEST => cx.out.push(Out::Note {
                title: "Test notification".into(),
                body: "This is how notifications look.".into(),
            }),
            TERM if !self.busy => {
                self.busy = true;
                self.note = if n == 0 {
                    "Installing. This can take a while…".into()
                } else {
                    String::new()
                };
                cx.work(move || {
                    match if n == 0 {
                        crate::apps::terminal::install()
                    } else {
                        crate::apps::terminal::rollback()
                    } {
                        Ok(()) => Term(crate::apps::terminal::state()),
                        Err(e) => Term(crate::apps::terminal::State {
                            error: e,
                            ..crate::apps::terminal::state()
                        }),
                    }
                });
            }
            FINGER => self.fingers.tap(n, cx),
            _ => {}
        }
    }

    fn slide(&mut self, (kind, n): Msg, v: f32, up: bool, cx: &mut Cx) {
        let (key, a, b, step) = match kind {
            MIX => {
                let Some(s) = self.streams.as_mut().and_then(|l| l.get_mut(n as usize)) else {
                    return;
                };
                let old = s.volume;
                (s.volume, s.muted) = (v, v == 0.0);
                // Not for every pixel a finger moves: each step of five, and where it lets go.
                if up || ((old * 20.0).round() != (v * 20.0).round()) {
                    let name = s.name.clone();
                    cx.work(move || {
                        for id in mixer::ids_of(&name) {
                            mixer::set(id, v);
                        }
                        Mixed
                    });
                }
                return;
            }
            CUTS => {
                let (k, _, a, b) = cutout::SLIDES[(n as usize).min(3)];
                (k, a, b, if k == "cutX" { 0.0025 } else { 0.5 })
            }
            _ => match page(self.page).1.get(n as usize) {
                Some(Range(k, _, a, b, s, _)) => (*k, *a, *b, *s),
                Some(Light) => return cx.change(Change::Brightness(v)),
                Some(Volume) => return cx.change(Change::Volume(v)),
                _ => return,
            },
        };
        let v = a + ((b - a) * v / step).round() * step;
        let v = (v as f64 * 10000.0).round() / 10000.0;
        if up {
            // Drawing everything again is too slow to follow the finger.
            self.set(
                key,
                if step >= 1.0 {
                    serde_json::Value::from(v as i64)
                } else {
                    v.into()
                },
                cx,
            );
        } else {
            cx.cfg.all.insert(key.into(), v.into());
        }
    }

    fn text(&mut self, id: u16, t: String, _: &mut Cx) {
        if id == FIND {
            self.query = t;
            return;
        }
        let i = id as usize;
        if matches!(self.ask, Ask::Add)
            && i == 0
            && self.fields[1] == people::login(&self.fields[0])
        {
            self.fields[1] = people::login(&t);
        }
        if i < 4 {
            self.fields[i] = t;
        }
    }
    fn enter(&mut self, id: u16, cx: &mut Cx) {
        if id == FIND {
            // The first page found.
            use crate::launcher::settings::{PAGES as LIST, finds};
            let q = self.query.trim().to_lowercase();
            if let Some(p) = LIST.iter().find(|(p, _, n, s)| finds(p, n, s, &q)) {
                self.go(p.0, cx);
            }
            cx.focus(None);
            return;
        }
        if self.page == "Folder" {
            return self.name_folder(cx);
        }
        let order: &[u16] = match self.ask {
            Ask::Lock(Method::Pin) => &[0, 1, 2],
            Ask::Lock(Method::Password) => &[0, 1],
            Ask::Add => &[0, 1, 2, 3],
            _ => &[],
        };
        match order.iter().find(|o| **o > id) {
            Some(next) => cx.focus(Some(*next)),
            None => self.act(cx),
        }
    }

    fn back(&mut self, cx: &mut Cx) -> bool {
        if cx.sys.display.left.is_some() {
            cx.change(Change::Keep(false));
        } else if !matches!(self.ask, Ask::Nothing) {
            self.ask(Ask::Nothing, None, cx);
        } else if self.two_panes(cx) && !self.query.is_empty() {
            // Back from a search first leaves the search.
            self.query.clear();
            cx.focus(None);
        } else if matches!(self.page, "Folder" | "Widgets")
            || self.from.is_empty() && self.two_panes(cx)
        {
            cx.out.push(Out::Close);
        } else if self.from.is_empty() {
            cx.out.push(Out::Go("settings", String::new()));
        } else {
            self.go(self.from, cx);
        }
        true
    }
    fn left(&mut self, cx: &mut Cx) {
        // Passwords that were typed don't stay.
        (self.ask, self.fields) = (Ask::Nothing, Default::default());
        self.revealed = false;
        self.fingers.stop();
        self.blue_rests("");
        (self.code, self.joins) = (None, String::new());
        let _ = cx;
    }

    fn done(&mut self, r: Done, cx: &mut Cx) {
        let r = match r.downcast::<pictures::Loaded>() {
            Ok(l) => return self.small.got(*l, cx, 320),
            Err(r) => r,
        };
        let r = match r.downcast::<crate::services::finger::Told>() {
            Ok(t) => return self.fingers.told(*t, cx),
            Err(r) => r,
        };
        if let Some(Streams(l)) = r.downcast_ref() {
            self.streams = Some(l.clone());
        } else if let Some(Families(l)) = r.downcast_ref() {
            self.fonts = Some(l.clone());
        } else if let Some(Lettered(r)) = r.downcast_ref() {
            match r {
                Ok(name) => self.set("font", name.clone(), cx),
                Err(e) => self.note = e.clone(),
            }
        } else if let Some(Themes(l)) = r.downcast_ref() {
            self.themes = l.clone();
        } else if let Some(Face(p)) = r.downcast_ref() {
            self.face = p.clone();
        } else if let Some(Faced(r)) = r.downcast_ref() {
            if let Err(e) = r {
                self.note = e.clone();
            }
            if self.page == "Users" {
                self.look(cx);
            }
        } else if let Some(Blues(l)) = r.downcast_ref() {
            self.blues = Some(l.clone().unwrap_or_default());
        } else if let Some(Blued(r)) = r.downcast_ref() {
            (self.busy, self.code) = (false, None);
            self.joins.clear();
            if let Err(e) = r {
                self.note = e.clone();
            }
            cx.change(Change::Refresh);
            cx.work(|| Blues(blue::look(true)));
        } else if let Some(From(id, s)) = r.downcast_ref() {
            if let Ask::Uninstall(a, from) = &mut self.ask
                && a.id == *id
            {
                *from = Some(s.clone());
                if s.as_ref().is_ok_and(|s| s.asks()) {
                    cx.focus(Some(3));
                }
            }
        } else if r.is::<Mixed>() {
        } else if let Some(Nets(l)) = r.downcast_ref() {
            self.nets = Some(l.clone().unwrap_or_default());
            let wants = std::mem::take(&mut self.wants);
            let new = |n: &&Net| n.name() == wants && !n.known && !n.active;
            if !wants.is_empty()
                && !self.asking()
                && let Some(n) = self.nets.iter().flatten().find(new).cloned()
            {
                self.ask(Ask::Join(n), Some(0), cx);
            }
        } else if let Some(Joined(r)) = r.downcast_ref() {
            self.busy = false;
            match r {
                Ok(()) => self.ask(Ask::Nothing, None, cx),
                Err(e) => self.note = e.clone(),
            }
            cx.change(Change::Refresh);
            cx.work(|| Nets(wifi::look(false)));
        } else if let Some(Shared(r)) = r.downcast_ref() {
            self.busy = false;
            self.fields = Default::default();
            match (r, &mut self.ask) {
                (Ok(p), Ask::Share(_, pic)) => *pic = Some(p.clone()),
                (Err(e), _) => self.note = e.clone(),
                _ => {} // closed meanwhile
            }
        } else if let Some(Revealed(r)) = r.downcast_ref() {
            self.busy = false;
            self.fields = Default::default();
            match r {
                Ok(()) if matches!(self.ask, Ask::Reveal) => {
                    self.ask(Ask::Nothing, None, cx);
                    self.revealed = true;
                }
                Ok(()) => {}
                Err(e) => self.note = e.clone(),
            }
        } else if let Some(Able(a)) = r.downcast_ref() {
            self.able = Some(a.clone());
        } else if let Some(Did(r)) = r.downcast_ref() {
            self.busy = false;
            match r {
                Ok(()) => {
                    self.ask(Ask::Nothing, None, cx);
                    self.note = "Done".into();
                }
                Err(e) => {
                    (self.note, self.fields[0]) = (
                        e.clone(),
                        if matches!(self.ask, Ask::Lock(_)) {
                            String::new()
                        } else {
                            self.fields[0].clone()
                        },
                    )
                }
            }
            if self.page == "Users" {
                self.people = people::everyone();
            }
        } else if let Ok(r) = r
            .downcast::<Langs>()
            .map(|l| self.langs = l.0)
            .or_else(|r| {
                r.downcast::<Facts>()
                    .map(|f| (self.facts, self.overview) = (f.0, f.1))
            })
            .or_else(|r| {
                r.downcast::<Room>()
                    .map(|u| (self.busy, self.room) = (false, Some(u.0)))
            })
            .or_else(|r| {
                r.downcast::<Droid>().map(|d| {
                    self.busy &= d.0 != "running";
                    self.droid = (d.0, d.1);
                })
            })
            .or_else(|r| {
                r.downcast::<Term>().map(|t| {
                    self.busy = false;
                    self.note = t.0.error.clone();
                    self.term = t.0;
                })
            })
            .or_else(|r| {
                r.downcast::<Papers>().map(|p| {
                    self.papers = p.0;
                    self.small.want(self.papers.clone(), cx, 320);
                })
            })
        {
            r
        } else {
            self.busy = false;
        }
    }

    fn every(&self) -> Option<f64> {
        match self.page {
            "Network" => Some(10.0),
            // A pairing code may come at any moment.
            "Bluetooth" => Some(if self.busy { 0.5 } else { 3.0 }),
            "Android" => Some(3.0),
            "About" => Some(30.0),
            "Security" if self.fingers.busy() => Some(0.2),
            _ => None,
        }
    }
    fn beat(&mut self, cx: &mut Cx) {
        match self.page {
            "Network" if !self.busy && cx.sys.wifi == Some(true) => {
                cx.work(|| Nets(wifi::look(true)))
            }
            "Bluetooth" if self.busy => self.code = blue::question(),
            "Bluetooth" if cx.sys.bluetooth == Some(true) => cx.work(|| Blues(blue::look(true))),
            "Android" => self.droid_look(cx),
            "About" => cx.work(|| Facts(about::all(), about::overview())),
            "Security" => self.fingers.beat(cx),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn languages_by_their_own_names() {
        let l = languages("C\nC.utf8\nPOSIX\nde_DE.utf8\nde_AT\nen_GB.UTF-8\nsr_RS.utf8@latin\n");
        assert_eq!(
            l.iter().map(|l| l.1.as_str()).collect::<Vec<_>>(),
            [
                "Deutsch (DE)",
                "English (GB)",
                "Español",
                "Français",
                "Português",
                "sr (RS)"
            ]
        );
    }
    #[test]
    fn times() {
        assert_eq!(
            [0.0, 45.0, 60.0, 150.0].map(|v| shown(v, Time)),
            ["Never", "45 seconds", "1 min", "2 min 30 s"]
        );
    }
}
