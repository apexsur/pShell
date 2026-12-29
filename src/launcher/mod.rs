// SPDX-License-Identifier: AGPL-3.0-or-later
//! The home screen: what it shows and how it answers to touch. Knows nothing about the hardware.
//!
//! The screen is at most three layers, bottom to top. Each is drawn when its content changes and then only
//! moved. The bottom one holds everything that stays in place: wallpaper, status bar, dock and search bar.
//!
//! The upper two must not cover each other: where they do, the first Tegras add them up instead of putting
//! one over the other. So the pages end where the app list begins, and while a menu or folder is open the
//! icons of the page are drawn on the bottom layer ("flat") and the pages layer is off.

use crate::apps::App;
use crate::config::{Config, Place};
use crate::draw::icons;
use crate::draw::motion::{Roll, Speed, Spring};
use crate::draw::round;
use crate::draw::signs;
use crate::draw::soft::Soft;
use crate::draw::steel::{self, Pane};
use crate::draw::surface::{Rect, Surface, color};
use crate::draw::text::{Text, Weight};
use crate::draw::theme::Theme;
use crate::services::line::{Line, Order};
use pshell_kit::draw::frost::Look;
use std::collections::HashMap;
use std::time::Instant;

mod calculator;
mod charge;
pub mod cutout;
mod desktop;
mod dress;
mod editor;
mod gaps;
mod give;
mod glass;
mod host;
mod keys;
mod library;
mod locker;
mod moves;
pub mod nav;
mod pane;
mod pop;
mod radio;
mod recents;
pub mod settings;
mod shade;
mod shot;
mod slip;
mod timepiece;
pub mod typing;
mod widgets;
mod window;
#[cfg(target_os = "linux")]
pub use keys::key_for;
pub use keys::{Key, Typing};
pub use locker::Leave;
pub use pop::Media;
#[cfg(target_os = "linux")]
pub use radio::Which;
pub use radio::{News, Radio};
pub use shade::{Change, Note, System};
pub use widgets::gallery;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Id {
    Base,
    Pages,
    Sheet,
    Over,
    Thumb,
    App,
    Keys,
    Shade,
    Level,
    List,
    Fab,
    /// An app that is almost as small as its icon.
    Mini,
    Lock,
    /// A picture of the screen with something in front: the menu of the power button.
    Cover,
    /// The home screen as it was when the app list began to rise, and below it the same blurred.
    Behind,
    /// The page that was in front before this one, while that pushes it away.
    Past,
    /// A picture of the screen on its way into the corner, and the editor for pictures.
    Shot,
    Edit,
    /// What moves by itself over the open shade, and below it the dark that comes and goes with it.
    Slip,
    Dim,
}
pub const LAYERS: usize = 20;

/// A picture, and which part of it changed since the screen last took it.
#[derive(Default)]
pub struct Layer {
    pub s: Surface,
    pub damage: Vec<Rect>,
    pub opaque: bool,
}

impl Layer {
    pub fn touch(&mut self, r: Rect) {
        let r = r.clip(&self.s.bounds());
        if r.empty() {
            return;
        }
        if r == self.s.bounds() {
            self.damage.clear();
        }
        if !self.damage.iter().any(|d| d.clip(&r) == r) {
            self.damage.push(r);
        }
    }
    fn set(&mut self, s: Surface) {
        self.s = s;
        self.touch(self.s.bounds());
    }
}

/// Part of a layer somewhere on the screen. Another size than `from` means scaled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Put {
    pub id: Id,
    pub from: Rect,
    pub to: Rect,
}

/// A Behind layer that the graphics chip draws. The processor's copy of it is empty but for the strip.
pub struct Snap {
    /// The home screen, for the upper half. Blurred, it is the lower one.
    pub puts: Vec<Put>,
    pub look: Look,
    /// Where the buttons at the bottom lie over the glass, if anywhere.
    pub strip: Rect,
    /// When the chip did it.
    pub drawn: Option<Instant>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch {
    Down,
    Move,
    Up,
    Cancel,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Launch(App),
    Save(Vec<&'static str>),
    /// The layout of real keyboards beside the American one, and whether it is the one in use.
    Board(Option<&'static str>, bool),
    /// For the app in front.
    Finger(Touch, i32, f32, f32),
    Type(Key),
    /// A file, for whichever program it belongs to.
    Open(std::path::PathBuf),
    Run(Vec<String>),
    Phone(Order),
    /// On or off.
    Screen(bool),
    Leave(Leave),
    /// An event that has a sound, and whether it may be heard.
    Sound(&'static str, bool),
    Quiet(&'static str),
    /// The device should be awake then, seconds since 1970, even if it sleeps before.
    Wake(Option<i64>),
    /// To the player: PlayPause, Next or Previous.
    Play(&'static str),
    /// To this second of what is playing.
    Seek(f64),
    /// A key of a real keyboard, for the app in front.
    Key(u16, i32),
    /// Ends an app.
    Close(String),
    /// Whether the fingerprint reader should wait for a finger.
    Scan(bool),
    Back,
    /// No app is in front any more.
    Home,
    Change(Change),
    Radio(Radio),
    NoteOpen(u32),
    NoteGone(u32),
    Screenshot,
    /// A picture for other programs to paste.
    Copy(Png),
}

/// A picture as a file, and nothing that fills the log.
#[derive(Clone, PartialEq)]
pub struct Png(pub std::sync::Arc<[u8]>);
impl Png {
    fn new(data: Vec<u8>) -> Png {
        Png(data.into())
    }
}
impl std::fmt::Debug for Png {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Png({} bytes)", self.0.len())
    }
}

/// The wallpaper that is drawn here, in the theme's colours.
pub const BLADES: &str = "harpia";

/// Who follows a finger until it is lifted.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Owner {
    Shell,
    Keys,
    App,
    Lock,
    Pop,
    Shot,
    Edit,
}

/// What the shell's own finger is for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    Home,
    /// On the status bar: from there the shade can be pulled down.
    Status,
    Shade,
    Window,
}

#[derive(Clone, Debug, PartialEq)]
enum Do {
    Settings(&'static str),
    Dress,
    AllApps,
    Recent,
    WidgetPicker,
    EditWidget(usize, widgets::EditKind),
    RemoveWidget(usize),
    Open(String),
    AddHome(String),
    Remove(String),
    OutOfFolder(String, String),
    ToDock(String),
    OutOfDock(String),
    Hide(String),
    /// The page for this app's icon.
    ChangeIcon(String),
    Uninstall(String),
    /// The page that names a folder, or finds one for an app.
    Group(String),
    Ungroup(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Over {
    None,
    Menu(Vec<(Rect, Do)>),
    Folder(String, Vec<(Rect, String)>),
    Icon,
    Dress,
}

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Nothing,
    Home(String),
    Widget(usize),
    Dock(String),
    Drawer(String),
    /// A card of the library, beside the apps on it.
    Shelf(usize),
    Search,
    Item(usize),
    Inside,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grip {
    None,
    Pressed,
    /// Held long enough for a menu; moving on picks the icon up.
    Held,
    Pages,
    Sheet,
    List,
    Letters,
    Carry,
    /// Up from the bottom edge, with the app list open: home.
    Away,
    Dead,
}

struct Dims {
    status: i32,
    bar: cutout::Bar,
    cut: Option<cutout::Cut>,
    pages: Rect,
    cols: i32,
    rows: i32,
    dock: Rect,
    search: Rect,
    dots: i32,
    icon: i32,
    head: i32,
    dcols: i32,
    cell: i32,
    margin: i32,
}

/// What stands for the windows of the portal when they are on no app, and what that is called.
pub const ASKED: &str = "xdg-desktop-portal";
const QUESTION: &str = "Question";
const MAX_SIDE: i32 = 4096; // of a layer, on the Xoom's display controller
const HOLD: f64 = 0.4;

pub struct Launcher {
    pub w: i32,
    pub h: i32,
    k: f32,
    pub cfg: Config,
    theme: Theme,
    apps: Vec<App>,
    text: pane::Letters,
    /// The font those letters are of, as the settings call it.
    font: String,
    /// It is only a window of the desktop: no status bar, home screen or keyboard of its own.
    pane: bool,
    /// The apps that were used last, as the dock of a tablet shows them.
    more: Vec<String>,
    /// What a pane has to tell the desktop.
    passed: Vec<pane::Pass>,
    /// How often everything was drawn again.
    loads: u32,
    faces: HashMap<String, Surface>,
    wall: Surface,
    /// Whether the Behind layer shows the home screen as it is now.
    behind_ok: bool,
    /// Whether a graphics chip blurs that layer, and what of it the processor doesn't have.
    pub chip: bool,
    pub snap: Option<Snap>,
    /// What is behind the keyboard, frosted, taken as it comes up.
    keys_back: Option<Surface>,
    /// Something behind the keyboard changed since; when it was last taken; and whether it is being taken.
    frost_stale: bool,
    frost_at: f64,
    frosting: bool,
    /// The wallpaper with its shading, to draw on again.
    wall_under: Option<Surface>,
    /// How far down the light at the top of the page in front reaches; 0 is a plain one, less a black one.
    head_fade: i32,
    /// The page doesn't have a copy of what scrolls over it.
    bare: bool,
    pub layers: [Layer; LAYERS],
    d: Dims,
    placed: Vec<(String, Place)>,
    pages: usize,
    first: usize, // the page at the left edge of the pages layer
    now: String,
    /// The network's speed, in bytes a second, while the status bar shows it.
    net_speed: Option<f64>,
    date: (String, String),
    battery: Option<(u8, bool)>,
    /// How well it is heard, 1 to 4, when there is one.
    wifi: Option<u8>,
    /// The signs of the status bar in all their styles, for the settings.
    signs: HashMap<String, crate::native::Pic>,
    charge: charge::Charge,
    /// When and where the empty home screen was tapped.
    tap: Option<(f64, f32, f32)>,
    /// Whether it was evening or night when last looked.
    late: Option<bool>,
    page: Spring,
    sheet: Spring,
    /// The arrow above the dock: 1 points up, 0 is flat. And how it was last drawn, in tenths.
    caret: Spring,
    caret_drawn: i32,
    roll: Roll,
    letters: Vec<(char, i32)>,
    letter: Option<char>,
    stamped: bool,
    /// What the list has there itself, and how far down that is.
    unstamped: Option<(i32, Surface)>,
    square: bool, // the corners of the app list, once it fills the screen
    flat: Option<Vec<Rect>>,
    flat_left: u8,
    caught: bool, // a finger went down on a page that was still moving
    over: Over,
    dress: dress::Dress,
    over_at: Rect,
    over_from: (f32, f32),
    zoom: Spring,
    gaps: gaps::Gaps,
    grip: Grip,
    hit: Hit,
    lit: Option<(Id, Rect, Surface)>,
    /// How far the icon under the finger is pressed in.
    sunk: Spring,
    down: (f32, f32),
    last: (f32, f32),
    from: f32,
    since: f64,
    edge: f64,
    speed: Speed,
    clock: f64,
    /// When something moved last, until what that needed was given back.
    still: Option<f64>,
    carried: Option<String>,
    /// It came out of the dock: from which place, and whether it was put on the home screen only for this.
    lifted: Option<(usize, bool)>,
    widgets: widgets::Widgets,
    mode: Mode,
    watch: timepiece::Clock,
    calc: calculator::Calculator,
    /// All fingers, where they came down and where they are; and that they took a picture of the screen.
    many: (Vec<(i32, (f32, f32), (f32, f32))>, bool),
    shot: shot::Shot,
    edit: editor::Editor,
    panel: settings::Panel,
    owners: Vec<(i32, Owner)>,
    /// What was typed into the search field, and which apps that leaves in the list.
    query: String,
    listed: Vec<usize>,
    /// The folders of the app list. In `listed` they count on after the apps.
    groups: Vec<App>,
    /// The cards of the library, where that is how the apps are shown.
    shelves: Vec<library::Shelf>,
    want_keys: bool,
    keys: keys::Keys,
    shade: shade::Shade,
    system: System,
    window: Option<window::Window>,
    hosts: host::Hosts,
    pub line: Line,
    pub(crate) alarms: crate::services::alarms::Alarms,
    bell: timepiece::Bell,
    lock: locker::Locker,
    pop: pop::Pop,
    recents: recents::Recents,
    card: window::Card,
    /// The hint about gestures was shown since the start.
    taught: bool,
    /// There is a sensor for how the device is held.
    rotates: bool,
    turn: u8,
    /// The wallpaper for the other way round.
    other_wall: Option<Surface>,
    /// Until when the calendar was looked at.
    reminded: Option<chrono::NaiveDateTime>,
    actions: Vec<Action>,
    /// How many pixels were drawn. Doesn't grow while something only moves.
    pub redraws: u64,
    desk: desktop::Desk,
    pub(crate) moves: moves::Moves,
    nav: nav::Nav,
}

/// Where the wallpapers that come with the shell are.
pub fn wallpaper_folders() -> Vec<std::path::PathBuf> {
    let own = std::env::var_os("PSHELL_WALLPAPERS").map(Into::into);
    own.into_iter()
        .chain(["/usr/share/pshell/wallpapers".into()])
        .collect()
}
/// A wallpaper by its name. Our own are there twice, for screens that are taller and for those that are wider.
fn wallpaper_file(d: &std::path::Path, name: &str, tall: bool) -> Option<std::path::PathBuf> {
    let way = if tall { "tall" } else { "wide" };
    [format!("{name}.jpg"), format!("{name}-{way}.jpg")]
        .into_iter()
        .map(|f| d.join(f))
        .find(|f| f.is_file())
}
/// Ours first, and only the tall one of two.
fn each_once(mut all: Vec<std::path::PathBuf>) -> Vec<std::path::PathBuf> {
    let ends = |p: &std::path::PathBuf, with: &str| p.to_string_lossy().ends_with(with);
    all.retain(|p| !ends(p, "-wide.jpg"));
    all.sort_by_key(|p| !ends(p, "-tall.jpg"));
    all
}
/// Those, and pictures of the user's own.
pub fn wallpapers() -> Vec<std::path::PathBuf> {
    use crate::native::storage::{Kind, kind, xdg};
    let list = |d: std::path::PathBuf| {
        let mut l: Vec<_> = std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| kind(&p.to_string_lossy()) == Kind::Picture)
            .collect();
        l.sort();
        l
    };
    let mut all: Vec<_> = each_once(wallpaper_folders().into_iter().flat_map(list).collect());
    let mine = xdg("XDG_PICTURES_DIR", "Pictures");
    all.extend(
        list(mine.join("Wallpapers"))
            .into_iter()
            .chain(list(mine))
            .take(60),
    );
    all
}

use pshell_kit::pen::mix;

/// Whether the dock fills the bottom of the screen, as on phones with a home button.
fn edge_to_edge(cfg: &crate::config::Settings) -> bool {
    cfg.str("dockShape") == "edge"
}

/// No dock at all, and the search bar at the bottom instead, as on a Pixel.
fn dockless(cfg: &crate::config::Settings) -> bool {
    cfg.str("dockShape") == "none"
}

/// Its icons without anything behind them, as on a Pixel and with One UI. The search bar is below them.
fn floating(cfg: &crate::config::Settings) -> bool {
    cfg.str("dockShape") == "float"
}

/// The bar the dock is then: from side to side, and down to the edge.
fn dock_bar(d: &Dims, w: i32, h: i32, k: f32) -> Rect {
    let top = d.dock.y - (8.0 * k).round() as i32;
    Rect::new(0, top, w, h - top)
}

/// The plate the dock lies on: as wide as the screen allows on a phone, as its icons on a tablet.
fn dock_plate(d: &Dims, n: i32, k: f32) -> Rect {
    let px = |v: f32| (v * k).round() as i32;
    let w = if d.dock.w > px(620.0) {
        (d.dock.w / n.max(1)).min(px(112.0)) * n + px(16.0)
    } else {
        d.dock.w
    };
    Rect::new(
        d.dock.x + (d.dock.w - w) / 2,
        d.dock.y - px(5.0),
        w,
        d.icon + px(26.0),
    )
}

/// The hours and minutes of a time, for the tall numerals.
fn clock_face(now: &str) -> String {
    let t = now.split(' ').next().unwrap_or(now);
    t.splitn(3, ':').take(2).collect::<Vec<_>>().join(":")
}

const DARK_INK: u32 = 0xff1c_1b1f;
/// Whether white text would be lost on this part of a picture.
fn bright(s: &Surface, r: Rect) -> bool {
    const N: i32 = 24;
    let mut sum = 0.0;
    for i in 0..N * N {
        let (x, y) = (i % N * 2 + 1, i / N * 2 + 1);
        let p = s.at(r.x + x * r.w / (2 * N), r.y + y * r.h / (2 * N));
        let part = |c: u32| ((p >> c & 255) as f32 / 255.0).powf(2.2);
        sum += 0.2126 * part(16) + 0.7152 * part(8) + 0.0722 * part(0);
    }
    sum / (N * N) as f32 > 0.42
}
/// The metal the tall numerals are of, and how dark their shadow is. On a picture they are always bright.
fn metal_ink(t: &Theme, picture: bool) -> ([u32; 3], f32) {
    if picture {
        ([0xffffff, 0xeef2f6, 0xd3dce5], 0.42)
    } else if t.dark {
        ([mix(t.lit[0], t.lit[1], 0.5), t.lit[1], t.lit[2]], 0.5)
    } else {
        (t.lit, 0.16)
    }
}
pub use desktop::{LEFT, Mouse, RIGHT};
#[cfg(target_os = "linux")]
pub use desktop::{Show, Win};

impl Launcher {
    pub fn new(w: i32, h: i32, k: f32, cfg: Config, apps: Vec<App>) -> Result<Launcher, String> {
        let mut l = Self::blank(w, h, k, cfg, apps);
        l.text = pane::Letters::new()?;
        l.reload();
        Ok(l)
    }
    /// One that has drawn nothing yet, and has no letters to do so.
    fn blank(w: i32, h: i32, k: f32, cfg: Config, apps: Vec<App>) -> Launcher {
        let theme = Theme::new(cfg.seed(), cfg.on("dark"), cfg.str("style"));
        let line = Line::load(cfg.dir());
        let alarms = crate::services::alarms::Alarms::load(cfg.dir());
        let lock = locker::Locker::new(crate::users::lock::Vault::load(cfg.dir()));
        let mut l = Launcher {
            w,
            h,
            k,
            theme,
            apps,
            text: pane::Letters::default(),
            font: cfg.str("font").into(),
            pane: false,
            passed: vec![],
            loads: 0,
            faces: HashMap::new(),
            wall: Surface::default(),
            behind_ok: false,
            chip: false,
            snap: None,
            keys_back: None,
            frost_stale: false,
            frost_at: 0.0,
            frosting: false,
            wall_under: None,
            head_fade: 0,
            bare: false,
            layers: Default::default(),
            d: Self::dims(w, h, k, &cfg, 0),
            cfg,
            placed: vec![],
            pages: 1,
            first: 0,
            now: String::new(),
            net_speed: None,
            date: Default::default(),
            battery: None,
            wifi: None,
            signs: HashMap::new(),
            charge: Default::default(),
            tap: None,
            late: None,
            page: Spring::new(0.0, 15.0, 0.5),
            sheet: Spring::new(0.0, 15.0, 0.5),
            caret: Spring::new(1.0, 18.0, 0.01).bouncy(0.35),
            caret_drawn: i32::MIN,
            roll: Roll::default(),
            letters: vec![],
            letter: None,
            stamped: false,
            unstamped: None,
            square: false,
            flat: None,
            flat_left: 0,
            caught: false,
            over: Over::None,
            dress: Default::default(),
            over_at: Rect::default(),
            over_from: (0.0, 0.0),
            zoom: Spring::new(1.0, 24.0, 0.004).bouncy(0.76),
            gaps: Default::default(),
            grip: Grip::None,
            hit: Hit::Nothing,
            lit: None,
            sunk: Spring::new(0.0, 32.0, 0.02).bouncy(0.65),
            down: (0.0, 0.0),
            last: (0.0, 0.0),
            from: 0.0,
            since: 0.0,
            edge: 0.0,
            speed: Speed::default(),
            more: vec![],
            clock: 0.0,
            still: Some(0.0),
            carried: None,
            lifted: None,
            widgets: Default::default(),
            mode: Mode::Home,
            owners: vec![],
            watch: Default::default(),
            calc: Default::default(),
            many: Default::default(),
            shot: Default::default(),
            edit: Default::default(),
            panel: settings::Panel::default(),
            query: String::new(),
            listed: vec![],
            groups: vec![],
            shelves: vec![],
            want_keys: false,
            keys: keys::Keys::new(),
            shade: shade::Shade::new(),
            system: System::default(),
            window: None,
            hosts: Default::default(),
            line,
            alarms,
            bell: Default::default(),
            lock,
            pop: Default::default(),
            recents: Default::default(),
            card: Default::default(),
            taught: false,
            rotates: false,
            turn: 0,
            other_wall: None,
            reminded: None,
            actions: vec![],
            redraws: 0,
            desk: Default::default(),
            moves: Default::default(),
            nav: Default::default(),
        };
        for id in [Id::Base, Id::App, Id::Keys, Id::List] {
            l.layers[id as usize].opaque = true;
        }
        l.keys.board = crate::services::boards::Board::new(l.cfg.str("hardLayout"));
        crate::tongue::set(l.cfg.str("language"));
        crate::apps::named(&mut l.apps);
        l
    }

    /// Draws everything again: after a change of settings or apps.
    pub fn reload(&mut self) {
        crate::draw::motion::set_scale(self.cfg.num("animScale"));
        round::set(self.cfg.num("corners"));
        self.theme = Theme::new(self.cfg.seed(), self.cfg.on("dark"), self.cfg.str("style"));
        if self.font != self.cfg.str("font") {
            self.font = self.cfg.str("font").into();
            // A window only borrows the letters. Its desktop loads the new ones.
            if !self.pane {
                match pane::Letters::new() {
                    Ok(l) => self.text = l,
                    Err(e) => eprintln!("the font stays: {e}"),
                }
            }
        }
        if !self.pane {
            self.board_again();
            if crate::tongue::set(self.cfg.str("language")) {
                self.set_apps(self.apps.clone());
            }
        }
        self.measure();
        self.loads = self.loads.wrapping_add(1);
        self.faces.clear();
        self.other_wall = None;
        self.wall = self.wallpaper();
        self.shade.soft = None;
        self.keys_back = None;
        self.draw_all();
        self.desk_reload();
    }

    /// Pixels per dp, for another monitor or another display size. What is drawn follows with the next `resize`.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn set_scale(&mut self, k: f32) {
        if k != self.k {
            self.k = k;
            self.faces.clear();
            (self.keys_back, self.other_wall) = (None, None);
            // Never the same as before, so that everything is laid out again. The page stays.
            self.page.jump(self.page_now() as f32);
            self.w = 1;
        }
    }
    #[cfg(target_os = "linux")]
    pub fn turn(&self) -> u8 {
        self.turn
    }

    /// Nothing is being carried or held.
    pub fn untouched(&self) -> bool {
        self.owners.is_empty() && self.carried.is_none()
    }
    /// Programs were installed or removed, or changed their entry.
    pub fn set_apps(&mut self, mut all: Vec<App>) {
        crate::apps::named(&mut all);
        if self.apps != all {
            self.apps = all;
            self.faces.clear();
            self.apps_again();
            self.desk_reload();
        }
    }
    /// Everything that shows apps, without the rest of what `reload` does.
    fn apps_again(&mut self) {
        if self.pane || self.desk.on {
            self.relist();
            if self.desk.on {
                self.desk_again();
            }
            return self.host_again();
        }
        self.arrange();
        let last = (self.pages - 1) as f32 * self.w as f32;
        if self.page.to > last {
            self.page.jump(last);
        }
        let dock = self.dock_was();
        self.draw_base();
        self.pages_change();
        self.draw_dots();
        self.dock_change(dock);
        let (at, list) = (self.roll.x, self.list_was());
        self.search();
        self.roll.x = at.clamp(0.0, self.roll.max.max(0.0));
        self.list_change(list);
        self.draw_host();
    }

    pub fn set_rotates(&mut self) {
        self.rotates = true;
        self.shade_changed();
    }
    /// Nothing is under a finger or open that would lose its place.
    pub fn calm(&self) -> bool {
        self.owners.is_empty()
            && !self.edit_rises()
            && !self.lock.menu
            && !self.recents.on
            && self.carried.is_none()
            && self.shade.open.x == 0.0
            && (self.window.is_none() || self.settled())
    }
    /// The screen has another shape now: the device was turned.
    pub fn resize(&mut self, w: i32, h: i32, turn: u8) {
        if (w, h, turn) == (self.w, self.h, self.turn) {
            return;
        }
        let (same, turned) = ((w, h) == (self.w, self.h), turn != self.turn);
        self.cancel_widget_edit();
        self.stamp_list();
        self.stamp_host();
        let app = (self.desk.on || self.window.is_some())
            .then(|| self.layers[Id::App as usize].s.clone());
        let (page, opened) = (self.page_now(), self.opened());
        self.hide_keys(true);
        self.close_over();
        (self.grip, self.want_keys, self.stamped) = (Grip::None, false, false);
        (self.w, self.h, self.turn) = (w, h, turn);
        if self.desk.on {
            self.desk_step(0.0, 0.0);
        }
        self.measure();
        if !same {
            let wall = self
                .other_wall
                .take()
                .filter(|o| (o.w, o.h) == (w, h))
                .unwrap_or_else(|| self.wallpaper());
            self.other_wall = Some(std::mem::replace(&mut self.wall, wall));
        }
        self.page.jump((page * w as usize) as f32);
        self.sheet.jump(if opened { h as f32 } else { 0.0 });
        self.pop.until = 0.0;
        let l = &mut self.layers[Id::App as usize];
        l.set(Surface::new(w, h));
        if let Some(a) = app {
            // Until the app has drawn itself in its new shape.
            l.s.stretch(&a, a.bounds(), Rect::new(0, 0, w, h));
        }
        self.window_moved();
        self.draw_all();
        self.shade_changed();
        self.shot_away();
        self.edit_shape();
        if self.desk.on && !turned {
            self.desk_fit();
        }
    }

    /// Every style of the status bar's signs on a small plate, to choose from.
    fn draw_signs(&mut self) {
        if !self.signs.is_empty() {
            return;
        }
        let (w, h, k) = (self.px(92.0), self.px(58.0), self.k * 1.5);
        let t = self.theme.clone();
        for on in [false, true] {
            let ink = if on { t.on_primary } else { t.text };
            let mut add = |key: &str, style: &str, icon: Surface| {
                let mut s = Surface::new(w, h);
                let all = s.bounds();
                s.clear(all, 0xff00_0000 | t.container_high);
                if on {
                    steel::lit(&mut s, all, [0.0; 4], &t, self.k);
                }
                s.draw(
                    &icon,
                    icon.bounds(),
                    (w - icon.w) / 2,
                    (h - icon.h) / 2,
                    1.0,
                );
                let key = format!("{key} {style}{}", if on { " on" } else { "" });
                let pic = crate::native::Pic(std::sync::Arc::new(s));
                self.signs.insert(key, pic);
            };
            for (style, _) in signs::WIFI {
                add("wifiStyle", style, signs::wifi(style, 3, k, ink));
            }
            for (style, _) in signs::CELL {
                add("signalStyle", style, signs::cell(style, 3, k, ink));
            }
            for (style, _) in signs::BATTERY {
                let s = signs::battery(&mut self.text, style, 76, false, k, ink);
                add("batteryStyle", style, s);
            }
        }
        if self.widgets.gallery {
            self.draw_gallery();
        }
    }

    fn draw_all(&mut self) {
        self.signs.clear();
        self.widgets.edit = None;
        self.desk.all = self.desk.on;
        (self.flat, self.lit) = (None, None);
        if self.pane || self.desk.on {
            // There is no home screen, only what is open.
            self.draw_frame();
            self.draw_settings();
            self.draw_calculator();
            self.draw_clock();
            self.host_again();
            if self.desk.on {
                self.refresh_widgets();
                self.desk_again();
                self.lock_changed();
            }
            return;
        }
        self.arrange();
        let last = (self.pages - 1) as f32 * self.w as f32;
        if self.page.to > last {
            self.page.jump(last);
        }
        self.refresh_widgets();
        self.draw_base();
        self.draw_pages();
        self.search();
        self.draw_thumb();
        self.draw_frame();
        self.draw_settings();
        self.draw_calculator();
        self.draw_clock();
        self.host_again();
        self.lock_changed();
    }

    fn measure(&mut self) {
        self.d = Self::dims(self.w, self.h, self.k, &self.cfg, self.turn);
        if self.pane {
            self.d.head -= std::mem::take(&mut self.d.status);
            self.d.cut = None;
        } else if self.desk.on {
            // What comes from above comes from below the desktop's own bar.
            self.d.status = self.desk_top();
            self.d.icon = self.px(54.0);
            // Its icons and cards are on a layer as large as the screen.
            self.d.pages = Rect::new(0, 0, self.w, self.h);
        }
    }

    fn dims(w: i32, h: i32, k: f32, cfg: &crate::config::Settings, turn: u8) -> Dims {
        let px = |v: f32| (v * k).round() as i32;
        let wide = w > px(700.0);
        // A tablet: room both ways, so larger icons in fewer, wider columns.
        let roomy = wide && h >= px(600.0);
        let icon = px(cfg.int("iconSize", 40, 76) as f32 * if roomy { 1.3 } else { 1.0 });
        let margin = px(if wide { 32.0 } else { 12.0 });
        // A phone on its side has no room for more than icons.
        let low = h < px(480.0);
        let searching = cfg.on("showSearch") && h >= px(480.0);
        // The plate ends above the strip at the bottom of the screen. Edge to edge, the dock is all there is
        // down there, and the strip is part of it.
        let strip = nav::strip(cfg);
        let under = if !edge_to_edge(cfg) {
            strip.max(10.0) + 14.0
        } else if strip == 0.0 {
            16.0
        } else {
            strip + 6.0
        };
        let dock = Rect::new(
            margin,
            h - icon - px(under) - px(8.0),
            w - 2 * margin,
            icon + px(20.0),
        );
        // A small pill between the dock and the pages.
        let sh = if searching { px(34.0) } else { 0 };
        let sw = px(if roomy { 128.0 } else { 108.0 });
        let search = Rect::new((w - sw) / 2, dock.y - px(18.0) - sh, sw, sh);
        let (dock, search) = if dockless(cfg) || (floating(cfg) && searching) {
            let foot = h - px(strip.max(10.0) + 12.0);
            let sh = if searching { px(52.0) } else { 0 };
            let sw = (w - 2 * px(24.0)).min(px(560.0));
            let dock = if floating(cfg) {
                let high = icon + px(20.0);
                Rect::new(margin, foot - sh - px(4.0) - high, w - 2 * margin, high)
            } else {
                Rect::new(margin, foot - sh, w - 2 * margin, 0)
            };
            (dock, Rect::new((w - sw) / 2, foot - sh, sw, sh))
        } else {
            (dock, search)
        };
        let cut = if turn % 2 == 1 {
            None
        } else {
            cutout::of(cfg, w, h)
        };
        let pad = px(cfg.int("statusPad", 4, 60) as f32).min(w / 6);
        let bar = if turn % 2 == 1 {
            cutout::side_bar(cfg, w, h, turn, pad, k)
        } else {
            cutout::bar(cut, w, pad, k)
        };
        let status = bar.height;
        let top = status
            + px(if !cfg.on("showGlance") || low {
                12.0
            } else if roomy {
                170.0
            } else {
                122.0
            });
        let dots = search.y.min(dock.y) - px(if searching { 14.0 } else { 8.0 });
        let cols = if roomy {
            ((w - 2 * margin) / px(170.0)).clamp(4, 7)
        } else if wide {
            (w - px(24.0)) / px(112.0)
        } else {
            cfg.int("columns", 3, 6)
        };
        let dcols = if wide {
            ((w - 2 * margin) / px(118.0)).max(4)
        } else {
            cfg.int("drawerColumns", 3, 7)
        };
        let cell = icon + px(if cfg.on("labels") { 48.0 } else { 26.0 });
        let pages = Rect::new(0, top, w, (dots - px(10.0) - top).max(1));
        let rows = cfg
            .int("rows", 3, 7)
            .min(pages.h / (icon + px(if cfg.on("labels") { 28.0 } else { 6.0 })))
            .max(1);
        Dims {
            status,
            bar,
            cut,
            pages,
            cols,
            rows,
            dock,
            search,
            dots,
            icon,
            head: status + px(84.0),
            dcols,
            cell,
            margin,
        }
    }

    fn px(&self, v: f32) -> i32 {
        (v * self.k).round() as i32
    }
    fn app(&self, id: &str) -> Option<&App> {
        self.apps.iter().find(|a| a.id == id)
    }
    /// An app or a folder of the app list.
    fn entry(&self, i: usize) -> &App {
        let n = self.apps.len();
        if i < n {
            &self.apps[i]
        } else {
            &self.groups[i - n]
        }
    }
    /// Hidden, and nobody is to see that it is there.
    fn secret(&self, id: &str) -> bool {
        self.cfg.on("hideLock") && self.cfg.list("hidden").iter().any(|h| h == id)
    }
    fn dock(&self) -> Vec<String> {
        if dockless(&self.cfg) {
            return vec![];
        }
        self.cfg
            .list("dock")
            .into_iter()
            .filter(|a| self.app(a).is_some())
            .take(6)
            .collect()
    }
    /// The dock with what a tablet has beside it: the apps that were used last.
    fn dock_all(&self) -> Vec<String> {
        let mut all = self.dock();
        all.extend(self.more.iter().cloned());
        all
    }
    /// Those apps, the last one first. A phone has no room for them.
    fn dock_more(&self) -> Vec<String> {
        let roomy = self.w.min(self.h) >= self.px(600.0) && !self.desk.on;
        if !roomy || !self.cfg.on("dockRecent") || edge_to_edge(&self.cfg) || dockless(&self.cfg) {
            return vec![];
        }
        let dock = self.dock();
        let ids = self.recents.list.iter().rev().map(|(id, _)| {
            let id = id.trim_start_matches('@');
            if id == "prefs" { "settings" } else { id }
        });
        ids.filter(|id| self.app(id).is_some() && !dock.iter().any(|d| d == id))
            .take(3)
            .map(str::to_owned)
            .collect()
    }
    /// Shows them, once nothing moves.
    fn dock_fresh(&mut self) {
        let now = self.dock_more();
        if now != self.more {
            self.more = now;
            let dock = self.dock_was();
            self.draw_base();
            self.dock_change(dock);
        }
    }

    // --- pictures --------------------------------------------------------

    fn wallpaper(&self) -> Surface {
        if self.pane {
            return Surface::default();
        }
        let (w, h) = (self.w, self.h);
        let name = self.cfg.str("wallpaper");
        let file = if let Some(n) = name.strip_prefix("picture:") {
            wallpaper_folders()
                .into_iter()
                .find_map(|d| wallpaper_file(&d, n, h > w))
        } else {
            name.strip_prefix("file://")
                .map(|f| f.replace("%20", " ").into())
        };
        if let Some(s) = file.and_then(|f| Surface::open(&f)) {
            return s.covering(w, h);
        }
        let t = &self.theme;
        let mut s = Surface::new(w, h);
        if name == BLADES {
            steel::blades(&mut s, t, 0.63, 0.198);
            return s;
        }
        s.clear(
            s.bounds(),
            0xff00_0000
                | if t.dark {
                    t.surface
                } else {
                    mix(t.surface, t.primary_container, 0.45)
                },
        );
        let (a, b, c) = if t.dark {
            (
                mix(t.surface, t.primary_container, 0.75),
                mix(t.surface, t.tertiary_container, 0.6),
                mix(t.surface, t.secondary_container, 0.7),
            )
        } else {
            (
                mix(t.primary_container, t.primary, 0.12),
                t.tertiary_container,
                mix(t.secondary_container, t.primary, 0.08),
            )
        };
        // "Bloom", as the Python shell drew it.
        for (size, x, y, lobes, depth, turn, c) in [
            (1.25, 0.2, 0.3, 9.0, 0.06, 8.0, a),
            (0.7, -0.22, 0.56, 6.0, 0.1, 20.0, b),
            (0.42, 0.66, 0.2, 12.0, 0.05, 0.0, c),
        ] {
            let i = icons::turned_cookie((w as f32 * size) as i32, lobes, depth, turn, c);
            s.draw(
                &i,
                i.bounds(),
                (w as f32 * x) as i32,
                (h as f32 * y) as i32,
                1.0,
            );
        }
        s
    }

    /// The steel of large digits on the wallpaper.
    fn wall_metal(&self) -> ([u32; 3], f32) {
        let (ink, shade) = self.ink();
        if ink == DARK_INK && self.theme.dark {
            // The theme's own would be light.
            return ([0x3a434c, 0x242b32, 0x12161a], 0.16);
        }
        metal_ink(&self.theme, shade)
    }

    /// Text on the wallpaper, and whether it needs a shadow.
    fn ink(&self) -> (u32, bool) {
        let picture = self.cfg.str("wallpaper").contains(':');
        // The lowest part doesn't count: there is only the dock.
        let most = Rect::new(0, 0, self.wall.w, self.wall.h * 3 / 4);
        match self.cfg.str("wallpaperInk") {
            "dark" if picture => (DARK_INK, false),
            "light" if picture => (0xffff_ffff, true),
            _ if picture && bright(&self.wall, most) => (DARK_INK, false),
            _ if picture => (0xffff_ffff, true),
            _ => (0xff00_0000 | self.theme.text, false),
        }
    }

    fn face(&mut self, id: &str) -> Surface {
        if let Some(s) = self.faces.get(id) {
            return s.clone();
        }
        let px = self.d.icon;
        let s = if let Some((_, apps)) = self.cfg.folder(id) {
            let mut s = Surface::new(px, px);
            let radius = match self.cfg.str("iconShape") {
                "circle" => 0.5,
                "square" => 0.06,
                "rounded" => 0.22,
                _ => 0.30,
            } * px as f32;
            steel::frost(
                &mut s,
                Rect::new(0, 0, px, px),
                [radius; 4],
                &self.theme,
                self.k,
            );
            // Four, or nine smaller ones when there are more.
            let side = if apps.len() > 4 { 3 } else { 2 };
            let small = px * if side == 3 { 21 } else { 33 } / 100;
            let gap = px * if side == 3 { 5 } else { 6 } / 100;
            let from = (px - side * small - (side - 1) * gap) / 2;
            let shown: Vec<String> = apps
                .into_iter()
                .filter(|a| self.app(a).is_some())
                .take((side * side) as usize)
                .collect();
            for (i, a) in shown.iter().enumerate() {
                let f = self.face(a).resized(small, small);
                s.draw(
                    &f,
                    f.bounds(),
                    from + i as i32 % side * (small + gap),
                    from + i as i32 / side * (small + gap),
                    1.0,
                );
            }
            s
        } else if let Some(a) = self.app(id) {
            icons::face(a, &self.cfg, &self.theme, px)
        } else {
            Surface::new(px, px)
        };
        self.faces.insert(id.into(), s.clone());
        s
    }

    fn label(&self, id: &str) -> String {
        match self.cfg.folder(id) {
            Some((n, _)) => n,
            None if id == ASKED => QUESTION.into(),
            None => self.app(id).map(|a| a.name.clone()).unwrap_or_default(),
        }
    }

    /// An icon with its name below, centred on `cx`.
    fn draw_app(&mut self, on: Id, id: &str, cx: i32, top: i32, w: i32, ink: Option<(u32, bool)>) {
        let f = self.face(id);
        let icon = self.d.icon;
        // Larger icons, as on a tablet, have larger names.
        let (size, base) = if icon > self.px(64.0) {
            (14.0 * self.k, top + icon + self.px(22.0))
        } else {
            (12.0 * self.k, top + icon + self.px(19.0))
        };
        let name = self.label(id);
        let x = cx - icon / 2;
        let glass = match on {
            Id::Pages => self.icon_glass(&f, (x.rem_euclid(self.w), top + self.d.pages.y), false),
            Id::Base => self.icon_glass(&f, (x, top), top >= self.d.dock.y),
            _ => None,
        };
        let s = &mut self.layers[on as usize].s;
        if let Some(g) = glass {
            s.draw(&g, g.bounds(), x, top, 1.0);
        }
        s.draw(&f, f.bounds(), x, top, 1.0);
        if let Some((c, shade)) = ink {
            let l = self.text.line(&name, size, Weight::Medium, (w - 8) as f32);
            self.text
                .draw_shaded(s, &l, cx as f32 - l.width / 2.0, base as f32, c, shade);
        }
    }

    fn drew(&mut self, id: Id, r: Rect) {
        self.redraws += (r.w * r.h) as u64;
        self.layers[id as usize].touch(r);
        // What the keyboard frosts changed under it.
        if id == Id::App
            && !self.frosting
            && self.keys_back.is_some()
            && self.keys.up.x > 0.0
            && r.y + r.h > self.h - self.keys_height()
        {
            self.frost_stale = true;
        }
    }

    fn draw_base(&mut self) {
        // The home screen changes, and with it what the app list blurs.
        self.behind_ok = false;
        self.layers[0].s = self.wall.clone();
        let (w, h) = (self.w, self.h);
        let (ink, shade) = self.ink();
        if shade {
            let (top, low) = (self.px(90.0), self.px(170.0));
            let s = &mut self.layers[0].s;
            s.veil(Rect::new(0, 0, w, top), 0, 0.28, 0.0);
            s.veil(Rect::new(0, h - low, w, low), 0, 0.0, 0.30);
        }
        let dock = self.dock();
        let glass = self.glass();
        let t = &self.theme;
        let s = &mut self.layers[0].s;
        if !dock.is_empty() && edge_to_edge(&self.cfg) {
            let r = dock_bar(&self.d, w, h, self.k);
            // Its sides and its lower edge are off the screen, so only the upper one catches the light.
            let m = (4.0 * self.k) as i32;
            let r = Rect::new(-m, r.y, w + 2 * m, r.h + m);
            glass(s, r, 0.0, t, self.k);
        } else if !dock.is_empty() && !floating(&self.cfg) {
            let n = (dock.len() + self.more.len()) as i32;
            let r = dock_plate(&self.d, n, self.k);
            let radius = round::by(30.0 * self.k).min(r.h as f32 / 2.0);
            s.soft_shadow(
                r,
                radius,
                14.0 * self.k,
                (4.0 * self.k) as i32,
                if t.dark { 0.34 } else { 0.12 },
            );
            glass(s, r, radius, t, self.k);
        }
        if self.d.search.h > 0 {
            let r = self.d.search;
            glass(s, r, round::end(r.h), t, self.k);
            // The large one at the bottom starts at the left, as a field does.
            let large = dockless(&self.cfg) || floating(&self.cfg);
            let (glyph, size) = if large { (22.0, 16.0) } else { (16.0, 13.5) };
            let g = icons::glyph("search", (glyph * self.k) as i32, t.text);
            let hint = self
                .text
                .line("Search", size * self.k, Weight::Medium, r.w as f32);
            let gap = (if large { 12.0 } else { 6.0 } * self.k) as i32;
            let x = if large {
                r.x + (18.0 * self.k) as i32
            } else {
                r.x + (r.w - g.w - gap - hint.width as i32) / 2
            };
            s.draw(&g, g.bounds(), x, r.y + (r.h - g.h) / 2, 1.0);
            self.text.draw(
                s,
                &hint,
                (x + g.w + gap) as f32,
                r.y as f32 + r.h as f32 / 2.0 + 4.8 * self.k,
                0xff00_0000 | t.text,
            );
        }
        self.wall_under = Some(self.layers[0].s.clone());
        self.draw_status();
        self.dock_line();
        for (i, id) in self.dock_all().iter().enumerate() {
            let r = self.dock_cell(i);
            self.draw_app(Id::Base, id, r.x + r.w / 2, r.y + self.px(8.0), r.w, None);
        }
        self.draw_dots();
        self.caret_drawn = i32::MIN;
        self.draw_caret();
        self.draw_strip(Id::Base, h - self.nav(), ink);
        self.drew(Id::Base, Rect::new(0, 0, w, h));
        self.dock_drawn();
    }
    /// A line in the dock, between those that stay and those that come and go.
    fn dock_line(&mut self) {
        if !self.more.is_empty() {
            let (r, h) = (self.dock_cell(self.dock().len()), self.d.icon * 6 / 10);
            let y = r.y + self.px(8.0) + (self.d.icon - h) / 2;
            let line = Rect::new(r.x, y, self.px(1.0).max(1), h);
            let (ink, _) = self.ink();
            self.layers[0].s.fill(line, color(ink, 0.35));
        }
    }

    /// Puts the wallpaper back before drawing on it again.
    fn wipe(&mut self, r: Rect) {
        if let Some(u) = &self.wall_under {
            let r = r.clip(&u.bounds());
            for y in r.y..r.y + r.h {
                let i = (y * u.w + r.x) as usize;
                self.layers[0].s.px[i..i + r.w as usize]
                    .copy_from_slice(&u.px[i..i + r.w as usize]);
            }
        }
    }

    /// Battery, Wi-Fi, the network's name and how well it is heard, as the settings want them.
    fn signs_now(&mut self, ink: u32) -> [Option<Surface>; 4] {
        let rgb = ink & 0xff_ffff;
        let wifi = self
            .wifi
            .filter(|_| self.cfg.on("showWifi"))
            .map(|n| signs::wifi(self.cfg.str("wifiStyle"), n, self.k, rgb));
        let (cell, word) = match self.line.bars.filter(|_| self.cfg.on("showMobile")) {
            Some((n, what)) => (
                Some(signs::cell(self.cfg.str("signalStyle"), n, self.k, rgb)),
                // With Wi-Fi it is that which matters.
                (self.cfg.on("signalWord") && !what.is_empty() && self.wifi.is_none())
                    .then(|| signs::word(&mut self.text, what, self.k, rgb)),
            ),
            None => (None, None),
        };
        let battery = self
            .battery
            .filter(|_| self.cfg.str("batteryStyle") != "none")
            .map(|(n, charging)| {
                let style = self.cfg.str("batteryStyle");
                signs::battery(&mut self.text, style, n, charging, self.k, rgb)
            });
        [battery, wifi, word, cell]
    }

    /// Clock, Wi-Fi and battery, at some height of a layer.
    fn status_on(&mut self, on: Id, at: i32, ink: u32, shade: bool) {
        let bar = self.d.bar;
        let shared = bar.left == bar.right;
        let mid = at + bar.middle;
        let glyph = |name: &str, px: i32| icons::glyph(name, px, ink & 0xff_ffff);
        let bell = (self.cfg.on("showNotifIcons") && !self.shade.notes.is_empty())
            .then(|| glyph("notifications", self.px(15.0)));
        let [battery, wifi, word, cell] = self.signs_now(ink);
        // The network's speed, two lines of small numbers as on Samsung phones.
        let meter = self.net_speed.filter(|_| self.cfg.on("netSpeed")).map(|b| {
            let (n, unit) = speed(b);
            let size = 9.0 * self.k;
            let (a, b) = (
                self.text.line(&n, size, Weight::Medium, f32::MAX),
                self.text.line(&unit, size, Weight::Regular, f32::MAX),
            );
            let w = a.width.max(b.width).ceil() as i32 + 1;
            let mut m = Surface::new(w, (22.0 * self.k) as i32);
            let c = 0xff00_0000 | (ink & 0xff_ffff);
            self.text
                .draw(&mut m, &a, (w as f32 - a.width) / 2.0, 9.5 * self.k, c);
            self.text
                .draw(&mut m, &b, (w as f32 - b.width) / 2.0, 20.0 * self.k, c);
            m
        });
        let gap = (6.0 * self.k) as i32;
        let s = &mut self.layers[on as usize].s;
        let mut right = bar.right.1;
        // The clock goes before anything else when there is little room.
        let least = bar.right.0 + if shared { (44.0 * self.k) as i32 } else { 0 };
        for g in [battery, wifi, word, cell, meter]
            .into_iter()
            .flatten()
            .filter(|g| bar.right.1 - g.w >= least)
        {
            if right - g.w < least {
                break;
            }
            right -= g.w;
            s.draw(&g, g.bounds(), right, mid - g.h / 2, 1.0);
            right -= gap;
        }
        let (from, to) = if shared {
            (bar.left.0, right)
        } else {
            bar.left
        };
        let room = (to - from).max(1) as f32;
        // With the date beside it, when chosen and there is room: "14:35 Tue 15".
        let dated = format!(
            "{}  {} {}",
            self.now,
            self.date.0.chars().take(3).collect::<String>(),
            self.date.1.split(' ').next().unwrap_or("")
        );
        let mut t = self
            .text
            .line(&self.now, 13.5 * self.k, Weight::Medium, f32::MAX);
        if self.cfg.on("clockDate") && !self.date.0.is_empty() {
            let d = self
                .text
                .line(&dated, 13.5 * self.k, Weight::Medium, f32::MAX);
            if d.width <= room {
                t = d;
            }
        }
        if t.width > room {
            // Rather no seconds than half a time.
            let short = self
                .now
                .splitn(3, ':')
                .take(2)
                .collect::<Vec<_>>()
                .join(":");
            t = self.text.line(&short, 13.5 * self.k, Weight::Medium, room);
        }
        let tw = t.width.ceil() as i32;
        let x = match self.cfg.str("clockPos") {
            // In the middle only where no camera is.
            "center" if self.d.cut.is_none() || mid - at > self.d.bar.height / 2 + gap => {
                ((self.w - tw) / 2).min(to - tw).max(from)
            }
            "right" if shared => (to - tw).max(from),
            _ => from,
        };
        self.text
            .draw_shaded(s, &t, x as f32, mid as f32 + 4.8 * self.k, ink, shade);
        // Beside the clock: to its right, or on the left when the clock is elsewhere.
        let (mut bx, end) = if x == from {
            (x + tw + gap, to)
        } else {
            (from, x - gap)
        };
        if let Some(g) = bell
            && bx + g.w <= end
        {
            s.draw(&g, g.bounds(), bx, mid - g.h / 2, 1.0);
            bx += g.w + gap;
        }
        self.pop.chip = Rect::default();
        if let Some((name, what, _)) = &self.pop.doing {
            let (pad, side) = ((8.0 * self.k) as i32, (14.0 * self.k) as i32);
            let room = (end - bx - 2 * pad - side - gap).min((150.0 * self.k) as i32);
            let l = self
                .text
                .line(what, 12.0 * self.k, Weight::Medium, room.max(0) as f32);
            if room as f32 >= 34.0 * self.k {
                let high = (20.0 * self.k) as i32;
                let r = Rect::new(
                    bx,
                    mid - high / 2,
                    l.width.ceil() as i32 + 2 * pad + side + gap / 2,
                    high,
                );
                steel::lit(s, r, [high as f32 / 2.0; 4], &self.theme, self.k);
                let g = icons::glyph(name, side, self.theme.on_primary);
                s.draw(&g, g.bounds(), r.x + pad, mid - g.h / 2, 1.0);
                self.text.draw(
                    s,
                    &l,
                    (r.x + pad + side + gap / 2) as f32,
                    mid as f32 + 4.3 * self.k,
                    0xff00_0000 | self.theme.on_primary,
                );
                self.pop.chip = Rect::new(r.x, 0, r.w, self.d.status);
            }
        }
        if let (Some(c), true) = (self.d.cut, self.cfg.on("cutOutline")) {
            self.outline(on, at, c);
        }
    }

    /// A line around the camera, to line the settings up with the glass.
    fn outline(&mut self, on: Id, at: i32, c: cutout::Cut) {
        let n = (2.0 * self.k) as i32;
        let r = Rect::new(
            c.x as i32 - n,
            at + c.y as i32 - n,
            c.w as i32 + 2 * n,
            c.h as i32 + 2 * n,
        );
        let hole = Rect::new(r.x + n, r.y + n, r.w - 2 * n, r.h - 2 * n);
        let mut s = Surface::new(r.w, r.h);
        s.round(s.bounds(), r.w.min(r.h) as f32 / 2.0, 0xffe5_3935);
        s.round(
            Rect::new(n, n, hole.w, hole.h),
            hole.w.min(hole.h) as f32 / 2.0,
            0xff00_0000,
        );
        self.layers[on as usize]
            .s
            .draw(&s, s.bounds(), r.x, r.y, 1.0);
    }

    fn draw_status(&mut self) {
        // The clock behind the app list moved on: its blurred copy is taken again when next needed.
        self.behind_ok = false;
        let (ink, shade) = self.ink();
        let pad = self.px(22.0);
        let area = Rect::new(0, 0, self.w, self.d.pages.y);
        self.wipe(area);
        self.status_on(Id::Base, 0, ink, shade);
        if self.cfg.on("showGlance") && self.h >= self.px(480.0) && !self.date.0.is_empty() {
            // The time in tall numerals, and beside it the day and the date; larger on a tablet.
            let big = self.w > self.px(700.0) && self.h >= self.px(600.0);
            let more = if big { 1.45 } else { 1.0 } * self.k;
            let (high, wide) = (82.0 * more, 14.5 * more);
            let x = if big {
                self.d.margin + self.px(12.0)
            } else {
                self.px(28.0).max(pad)
            } as f32;
            let y = self.d.status as f32 + if big { 34.0 } else { 20.0 } * self.k;
            let time = clock_face(&self.now);
            let (c, drop) = self.wall_metal();
            let max = self.w as f32 - x - 24.0 * self.k;
            let s = &mut self.layers[0].s;
            steel::digits(s, &time, (x, y), wide, high, c, drop);
            let x = x + steel::digits_width(&time, wide) + 20.0 * more;
            let room = (max - x).max(1.0);
            let day = self
                .text
                .line(&self.date.0, 25.0 * more, Weight::Strong, room);
            let date = self
                .text
                .line(&self.date.1, 15.5 * more, Weight::Medium, room);
            let dim = if shade {
                ink
            } else if ink == DARK_INK {
                0xff3d_444b
            } else {
                0xff00_0000 | self.theme.text_dim
            };
            let mid = y + high / 2.0;
            self.text
                .draw_shaded(s, &day, x, mid + 2.0 * more, ink, shade);
            self.text
                .draw_shaded(s, &date, x, mid + 25.0 * more, dim, shade);
        }
        self.drew(Id::Base, area);
    }

    /// The arrow that shows where the app list is, as in Trebuchet. Drawn again only when its bend changes.
    fn draw_caret(&mut self) {
        let q = (self.caret.x * 10.0).round() as i32;
        // The pill says it already.
        if q == self.caret_drawn || self.d.search.h > 0 || self.d.dock.h == 0 {
            return;
        }
        self.caret_drawn = q;
        let (ink, _) = self.ink();
        let size = self.px(32.0);
        let area = Rect::new(
            self.w / 2 - size / 2,
            self.d.dock.y - self.px(22.0),
            size,
            size / 2,
        );
        self.wipe(area);
        let rise = 14.0 * q as f32 / 10.0;
        let (y0, y1) = (50.0 + rise / 2.0, 50.0 - rise / 2.0);
        let svg = format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><path d="M28 {y0:.1}L50 {y1:.1}L72 {y0:.1}" fill="none" stroke="#{:06x}" stroke-width="7" stroke-linecap="round" stroke-linejoin="round" opacity="0.85"/></svg>"##,
            ink & 0xff_ffff
        );
        if let Some(c) = icons::svg(svg.as_bytes(), size) {
            self.layers[0].s.draw(
                &c,
                Rect::new(0, size / 4, size, area.h),
                area.x,
                area.y,
                1.0,
            );
        }
        self.drew(Id::Base, area);
    }

    fn draw_dots(&mut self) {
        let (ink, _) = self.ink();
        let (size, gap, y) = (self.px(6.0), self.px(7.0), self.d.dots);
        let area = Rect::new(0, y - size, self.w, size * 2);
        self.wipe(area);
        let n = self.pages as i32;
        if n > 1 {
            let on = self.page_now() as i32;
            let mut x = (self.w - n * size - (n - 1) * gap) / 2;
            for i in 0..n {
                self.layers[0].s.round(
                    Rect::new(x, y - size / 2, size, size),
                    size as f32 / 2.0,
                    color(ink, if i == on { 0.95 } else { 0.4 }),
                );
                x += size + gap;
            }
        }
        self.drew(Id::Base, area);
    }

    /// Gives every icon a place. Icons that were never moved fill the free ones, low on the page where thumbs reach.
    fn arrange(&mut self) {
        self.settle_home_apps();
        self.arrange_widgets();
        let (cols, rows) = (self.d.cols as usize, self.d.rows as usize);
        let (mut out, mut rest): (Vec<(String, Place)>, Vec<String>) = (vec![], vec![]);
        for id in self.cfg.list("home") {
            let real = self.app(&id).is_some()
                || self
                    .cfg
                    .folder(&id)
                    .is_some_and(|f| f.1.iter().any(|a| self.app(a).is_some()));
            if !real {
                continue;
            }
            match self.cfg.place(&id) {
                Some(p)
                    if p.column < cols
                        && p.row < rows
                        && p.page < 30
                        && !self.widget_occupied(p)
                        && !out.iter().any(|o| o.1 == p) =>
                {
                    out.push((id, p))
                }
                _ => rest.push(id),
            }
        }
        let mut i = rows.saturating_sub(rest.len().div_ceil(cols)) * cols;
        let mut page = 0;
        for id in rest {
            loop {
                let p = Place {
                    page,
                    column: i % cols,
                    row: i / cols,
                };
                i += 1;
                if i >= cols * rows {
                    (i, page) = (0, page + 1);
                }
                if !self.widget_occupied(p) && !out.iter().any(|o| o.1 == p) {
                    out.push((id, p));
                    break;
                }
            }
        }
        self.pages = out
            .iter()
            .map(|o| o.1.page + 1)
            .chain(self.widgets.layout.iter().map(|w| w.place.page + 1))
            .max()
            .unwrap_or(1);
        self.placed = out;
    }

    fn window(&self) -> usize {
        self.total().min((MAX_SIDE / self.w).max(1) as usize)
    }
    /// Pages, with an empty one to drop on while an icon is carried.
    fn total(&self) -> usize {
        self.pages + usize::from(self.carried.is_some() || self.widget_extra_page())
    }
    fn page_now(&self) -> usize {
        (self.page.to / self.w as f32)
            .round()
            .clamp(0.0, self.total() as f32 - 1.0) as usize
    }

    fn cell(&self, p: Place) -> Rect {
        // In line with the dock on a tablet.
        let side = if self.w > self.px(700.0) && self.h >= self.px(600.0) {
            self.d.margin
        } else {
            self.px(12.0)
        };
        let (cw, ch) = (
            (self.w - 2 * side) as f32 / self.d.cols as f32,
            self.d.pages.h as f32 / self.d.rows as f32,
        );
        Rect::new(
            side + (p.column as f32 * cw) as i32,
            (p.row as f32 * ch) as i32,
            cw as i32,
            ch as i32,
        )
    }
    /// Where the icon itself is in its cell.
    fn icon_top(&self, cell: Rect) -> i32 {
        let label = if self.cfg.on("labels") {
            self.px(24.0)
        } else {
            0
        };
        cell.y + (cell.h - self.d.icon - label) / 2
    }
    fn dock_cell(&self, i: usize) -> Rect {
        let n = (self.dock().len() + self.more.len()).max(1) as i32;
        let w = (self.d.dock.w / n).min(self.px(112.0));
        Rect::new(
            (self.w - w * n) / 2 + w * i as i32,
            self.d.dock.y,
            w,
            self.d.dock.h,
        )
    }

    fn draw_pages(&mut self) {
        // The home screen changes, and with it what the app list blurs.
        self.behind_ok = false;
        self.unflatten();
        self.pops_gone();
        let n = self.window();
        self.first = self.page_now().saturating_sub(n / 2).min(self.total() - n);
        let mut s = Surface::new(self.w * n as i32, self.d.pages.h);
        std::mem::swap(&mut self.layers[Id::Pages as usize].s, &mut s);
        let ink = self.cfg.on("labels").then(|| self.ink());
        let mut drawn = vec![];
        for (id, p) in self.placed.clone() {
            if p.page < self.first || p.page >= self.first + n || self.in_the_air(&id) {
                continue;
            }
            drawn.push((id.clone(), p));
            let c = self.cell(p);
            let x = (p.page - self.first) as i32 * self.w + c.x + c.w / 2;
            self.draw_app(Id::Pages, &id, x, self.icon_top(c), c.w, ink);
        }
        self.pages_drawn(drawn);
        for i in 0..n {
            self.paint_widgets(Id::Pages, self.first + i, i as i32 * self.w, 0);
        }
        let b = self.layers[Id::Pages as usize].s.bounds();
        self.drew(Id::Pages, b);
    }

    // --- all apps --------------------------------------------------------

    fn slot(&self, i: usize) -> Rect {
        let w = (self.w - 2 * self.d.margin) / self.d.dcols;
        let i = i as i32;
        Rect::new(
            self.d.margin + i % self.d.dcols * w,
            self.d.head + i / self.d.dcols * self.d.cell,
            w,
            self.d.cell,
        )
    }

    fn draw_sheet(&mut self) {
        // More apps than fit in one layer: smaller steps between them instead of losing some.
        let most = ((MAX_SIDE - self.d.head - self.px(24.0) - self.foot()) / self.d.cell).max(1);
        self.d.dcols = self
            .d
            .dcols
            .max((self.listed.len() as i32 + most - 1) / most);
        let rows = (self.listed.len() as i32 + self.d.dcols - 1) / self.d.dcols;
        // Its end comes to lie above the buttons, where there are any.
        let end = if self.in_library() {
            self.library_end()
        } else {
            self.d.head + rows * self.d.cell
        };
        let long = end + self.px(24.0) + self.foot();
        let h = long.max(self.h);
        if (
            self.layers[Id::Sheet as usize].s.w,
            self.layers[Id::Sheet as usize].s.h,
        ) != (self.w, h)
        {
            self.layers[Id::Sheet as usize].s = Surface::new(self.w, h);
        }
        self.draw_head(0);
        self.sheet_back(Rect::new(0, self.d.head, self.w, h - self.d.head));
        let ink = self
            .cfg
            .on("labels")
            .then_some((0xff00_0000 | self.theme.text, false));
        self.letters.clear();
        if self.in_library() {
            self.draw_library();
        } else if self.listed.is_empty() {
            let l = self.text.line(
                match calculator::answer(&self.query) {
                    _ if self.query.is_empty() && self.way_to_apps() == library::Way::Home => {
                        "Type the name of an app"
                    }
                    Some(_) => "Enter goes on with the result",
                    None => "No apps found",
                },
                15.0 * self.k,
                Weight::Regular,
                self.w as f32,
            );
            let (x, y) = (
                (self.w as f32 - l.width) / 2.0,
                self.d.head as f32 + 48.0 * self.k,
            );
            self.text.draw(
                &mut self.layers[Id::Sheet as usize].s,
                &l,
                x,
                y,
                0xff00_0000 | self.theme.text_dim,
            );
        }
        for i in 0..self.listed.len() {
            let a = self.listed[i];
            let (id, r) = (self.entry(a).id.clone(), self.slot(i));
            self.draw_app(Id::Sheet, &id, r.x + r.w / 2, r.y + self.px(10.0), r.w, ink);
            if a >= self.apps.len() {
                continue; // folders come before the alphabet
            }
            let c = self.apps[a].name.chars().next().map_or('#', |c| {
                if c.is_alphabetic() {
                    c.to_uppercase().next().unwrap_or(c)
                } else {
                    '#'
                }
            });
            if self.letters.last().is_none_or(|l| l.0 != c) {
                self.letters.push((c, r.y - self.d.head));
            }
        }
        self.roll.max = (h - self.h) as f32;
        (self.stamped, self.unstamped) = (false, None);
        self.list_drawn();
        self.drew(Id::Sheet, Rect::new(0, 0, self.w, h));
    }

    /// The top of the app list, at any height of its layer.
    /// Whether the app list shows the home screen blurred through it.
    pub fn blurs(&self) -> bool {
        self.cfg.on("blur")
    }

    /// How to draw a plate on a picture: with blur it is frosted.
    pub(super) fn glass(&self) -> fn(&mut Surface, Rect, f32, &Theme, f32) {
        if self.blurs() {
            steel::frosted
        } else {
            |s, r, radius, t, k| steel::glass(s, r, [radius; 4], t, k)
        }
    }
    /// A part of a picture as it is behind glass. Without blur it only gets darker or lighter, by `veil`.
    pub(super) fn behind_glass(&self, s: &Surface, part: Rect, pane: Pane, veil: f32) -> Surface {
        if self.blurs() {
            return s.frosted(part, &steel::look(pane, &self.theme, self.k));
        }
        let mut out = Surface::new(part.w, part.h);
        out.draw(s, part, 0, 0, 1.0);
        out.fill(out.bounds(), color(self.theme.surface, veil));
        out
    }

    /// The app list's background: its colour, or with blur nothing, as its glass is in the layer below.
    fn sheet_back(&mut self, r: Rect) {
        let back = self.theme.surface;
        let blur = self.blurs();
        let s = &mut self.layers[Id::Sheet as usize].s;
        let r = r.clip(&s.bounds());
        if blur {
            s.clear(r, 0);
        } else {
            s.clear(r, 0xff00_0000 | back);
        }
    }

    /// How much of the screen the app list leaves to the buttons at the bottom.
    fn foot(&self) -> i32 {
        if self.way() == nav::Way::Buttons {
            self.nav()
        } else {
            0
        }
    }

    /// Takes the home screen as it is, and a blurred copy below it. Once each time the app list rises: the
    /// list then only moves over it, as it did before blur.
    fn snap_behind(&mut self) {
        let (w, h) = (self.w, self.h);
        let mut puts = vec![Put {
            id: Id::Base,
            from: Rect::new(0, 0, w, h),
            to: Rect::new(0, 0, w, h),
        }];
        let x = self.page.x.round() as i32 - self.first as i32 * w;
        let seen =
            Rect::new(x, 0, w, self.d.pages.h).clip(&self.layers[Id::Pages as usize].s.bounds());
        if !seen.empty() {
            puts.push(Put {
                id: Id::Pages,
                from: seen,
                to: Rect::new(seen.x - x, self.d.pages.y, seen.w, seen.h),
            });
        }
        let foot = self.foot();
        self.snap = Some(Snap {
            puts,
            look: steel::look(Pane::Page, &self.theme, self.k),
            strip: Rect::new(0, 2 * h - foot, w, foot),
            drawn: None,
        });
        self.behind_ok = true;
        self.redraws += 2 * (w * h) as u64;
        if self.chip {
            let l = &mut self.layers[Id::Behind as usize];
            l.s = Surface::new(w, 2 * h);
            l.opaque = true;
            l.damage.clear();
            self.snap_strip(foot);
        } else {
            self.snap_here();
        }
    }
    /// The list ends above the buttons, which lie on the same glass.
    fn snap_strip(&mut self, foot: i32) {
        if foot > 0 {
            let top = self.layers[Id::Behind as usize].s.h - foot;
            self.draw_strip(Id::Behind, top, 0xff00_0000 | self.theme.text);
        }
    }
    /// The processor draws that layer: there is no chip for it, or it needs the picture itself.
    pub(crate) fn snap_here(&mut self) {
        let Some(snap) = self.snap.take() else {
            return;
        };
        let (w, h) = (self.w, self.h);
        let mut home = Surface::new(w, h);
        self.compose_scene(&mut home, &snap.puts);
        let soft = home.frosted(home.bounds(), &snap.look);
        let mut s = Surface::new(w, 2 * h);
        let n = (w * h) as usize;
        s.px[..n].copy_from_slice(&home.px);
        s.px[n..].copy_from_slice(&soft.px);
        let l = &mut self.layers[Id::Behind as usize];
        l.s = s;
        l.opaque = true;
        self.snap_strip(snap.strip.h);
        if snap.drawn.is_none() {
            self.layers[Id::Behind as usize].touch(Rect::new(0, 0, w, 2 * h));
        }
    }
    /// The same, if this is going to be read.
    fn snap_for(&mut self, scene: &[Put]) {
        if scene.iter().any(|p| p.id == Id::Behind) {
            self.snap_here();
        }
    }

    fn drawer_search_bar(&self, at: i32) -> Rect {
        let w = (self.w - 2 * self.d.margin - self.px(12.0)).min(self.px(640.0));
        Rect::new(
            (self.w - w) / 2,
            at + self.d.status + self.px(18.0),
            w,
            self.px(48.0),
        )
    }

    fn draw_head(&mut self, at: i32) {
        let (w, head, r) = (self.w, self.d.head, self.px(28.0) as f32);
        let t = &self.theme;
        let (dim, ic) = (0xff00_0000 | t.text_dim, t.text_dim);
        let top = at + self.d.status;
        let bar = self.drawer_search_bar(at);
        let g = icons::glyph("search", self.px(22.0), ic);
        let (typing, asked) = (self.keys.to == Typing::Search, !self.query.is_empty());
        let words = if asked {
            self.query.as_str()
        } else if typing {
            ""
        } else {
            "Search apps"
        };
        let (size, max) = (15.5 * self.k, (bar.w - self.px(110.0)) as f32);
        let hint = if asked {
            self.text.own(words, size, Weight::Regular, max)
        } else {
            self.text.line(words, size, Weight::Regular, max)
        };
        let answer = calculator::answer(&self.query).map(|a| {
            let room = max - hint.width - 12.0 * self.k;
            (self.text).line(&format!("= {a}"), size, Weight::Strong, room.max(1.0))
        });
        let (caret, bright) = (0xff00_0000 | t.primary, 0xff00_0000 | t.text);
        let clear = asked.then(|| icons::glyph("close", self.px(20.0), ic));
        let grip = Rect::new(
            (w - self.px(32.0)) / 2,
            top + self.px(5.0),
            self.px(32.0),
            self.px(4.0),
        );
        let (gx, tx, ty) = (
            bar.x + self.px(18.0),
            (bar.x + self.px(52.0)) as f32,
            bar.y as f32 + bar.h as f32 / 2.0 + 5.6 * self.k,
        );
        self.sheet_back(Rect::new(0, at, w, head));
        let s = &mut self.layers[Id::Sheet as usize].s;
        if !self.square {
            s.cut_top_corners(Rect::new(0, at, w, head), r);
        }
        s.round(grip, grip.h as f32 / 2.0, color(dim, 0.5));
        if self.cfg.on("blur") {
            steel::frost(s, bar, [bar.h as f32 / 2.0; 4], &self.theme, self.k);
        } else {
            steel::groove(s, bar, bar.h as f32 / 2.0, &self.theme, self.k);
        }
        s.draw(&g, g.bounds(), gx, bar.y + (bar.h - g.h) / 2, 1.0);
        self.text
            .draw(s, &hint, tx, ty, if asked { bright } else { dim });
        if let Some(a) = answer {
            let x = (bar.x + bar.w - bar.h) as f32 - 4.0 * self.k - a.width;
            self.text.draw(s, &a, x, ty, caret);
        }
        if typing {
            let (cw, ch) = (((1.5 * self.k) as i32).max(2), (20.0 * self.k) as i32);
            s.fill(
                Rect::new(
                    (tx + hint.width) as i32 + 2,
                    bar.y + (bar.h - ch) / 2,
                    cw,
                    ch,
                ),
                caret,
            );
        }
        if let Some(g) = clear {
            s.draw(
                &g,
                g.bounds(),
                bar.x + bar.w - bar.h / 2 - g.w / 2,
                bar.y + (bar.h - g.h) / 2,
                1.0,
            );
        }
        if self.square || at > 0 {
            self.status_on(Id::Sheet, at, 0xff00_0000 | self.theme.text, false);
        }
    }

    /// The list was not closed after all: its top goes out of its middle again.
    fn unstamp(&mut self) {
        let Some((at, old)) = self.unstamped.take().filter(|_| self.stamped) else {
            return;
        };
        self.stamped = false;
        let r = Rect::new(0, at, old.w, old.h);
        let s = &mut self.layers[Id::Sheet as usize].s;
        s.clear(r, 0);
        s.draw(&old, old.bounds(), 0, at, 1.0);
        self.drew(Id::Sheet, r);
        // What changed at the top meanwhile, as the time, was left out.
        self.draw_head(0);
        self.drew(Id::Sheet, Rect::new(0, 0, self.w, self.d.head));
    }

    /// The list has round corners while it moves. When it fills the screen it has none, and shows the
    /// status bar itself, which is below it then.
    fn corners(&mut self, square: bool) {
        if std::mem::replace(&mut self.square, square) == square || self.stamped {
            return;
        }
        let r = self.px(28.0);
        let strip = Rect::new(0, 0, self.w, self.d.status.max(r));
        self.sheet_back(strip);
        if square {
            self.status_on(Id::Sheet, 0, 0xff00_0000 | self.theme.text, false);
        } else {
            let s = &mut self.layers[Id::Sheet as usize].s;
            s.cut_top_corners(strip, r as f32);
        }
        self.drew(Id::Sheet, strip);
    }

    /// Draws the icons of this page on the bottom layer.
    fn flatten(&mut self) {
        self.unflatten();
        let (page, ink) = (self.page_now(), self.cfg.on("labels").then(|| self.ink()));
        let mut areas = vec![];
        for (id, p) in self.placed.clone() {
            if p.page == page && !self.in_the_air(&id) {
                let c = self.cell(p);
                let y = self.d.pages.y;
                self.draw_app(Id::Base, &id, c.x + c.w / 2, y + self.icon_top(c), c.w, ink);
                let r = Rect::new(c.x, y + c.y, c.w, c.h);
                self.drew(Id::Base, r);
                areas.push(r);
            }
        }
        for r in self.paint_widgets(Id::Base, page, 0, self.d.pages.y) {
            self.drew(Id::Base, r);
            areas.push(r);
        }
        (self.flat, self.flat_left) = (Some(areas), 2);
    }
    /// Something lies on the home screen, whose icons are part of its lowest layer then.
    fn above_home(&self) -> bool {
        self.window.is_some()
            || self.has_over()
            || self.shade.open.x > 0.0
            || self.level_put().is_some()
            || self.shot_put().is_some()
            || self.lifts_plainly()
    }
    /// The lock screen's glass is on its way up where the display may not have two layers over the lowest: see
    /// the top of this file. There the icons don't fly in.
    fn lifts_plainly(&self) -> bool {
        self.lock_lifts() && !self.blurs()
    }
    /// For a picture of the screen: nothing is on two layers at once.
    fn settle_home(&mut self) {
        if !self.above_home() {
            self.unflatten();
        }
    }
    fn unflatten(&mut self) {
        for r in self.flat.take().unwrap_or_default() {
            self.wipe(r);
            self.drew(Id::Base, r);
        }
    }

    /// The scroll handle at the right, with the letter while a finger holds it.
    fn draw_thumb(&mut self) {
        let (w, h) = (self.px(88.0), self.px(56.0));
        let mut s = Surface::new(w, h);
        let t = &self.theme;
        let (bar, len) = (self.px(5.0), self.px(44.0));
        s.round(
            Rect::new(w - self.px(6.0) - bar, (h - len) / 2, bar, len),
            bar as f32 / 2.0,
            0xff00_0000
                | if self.letter.is_some() {
                    t.primary
                } else {
                    t.outline
                },
        );
        if let Some(c) = self.letter {
            let half = h as f32 / 2.0;
            let r = Rect::new(0, 0, h, h);
            steel::lit(&mut s, r, [half, half, 6.0 * self.k, half], t, self.k);
            let ink = 0xff00_0000 | t.on_primary;
            let l = self
                .text
                .line(&c.to_string(), 26.0 * self.k, Weight::Medium, h as f32);
            self.text.draw(
                &mut s,
                &l,
                (h as f32 - l.width) / 2.0,
                h as f32 / 2.0 + 9.5 * self.k,
                ink,
            );
        }
        self.layers[Id::Thumb as usize].set(s);
        self.redraws += (w * h) as u64;
    }

    // --- menus and folders -----------------------------------------------

    fn shown_over(&mut self, s: Surface, at: Rect, from: (f32, f32)) {
        self.layers[Id::Over as usize].set(s);
        self.redraws += (at.w * at.h) as u64;
        (self.over_at, self.over_from) = (at, from);
        // Whatever was settling by its last pixels is there now.
        self.page.jump(self.page.to);
        self.sheet.jump(self.sheet.to);
        self.landed();
        self.moves.fading = false;
        self.zoom = Spring::new(0.5, 22.0, 0.004).bouncy(0.76);
        self.zoom.go(1.0, 0.0);
    }

    /// Rows beside an icon, or around a point of the wallpaper.
    fn menu(&mut self, items: Vec<(&str, &str, Do)>, around: Rect) {
        let (row, w, m) = (self.px(48.0), self.px(244.0), self.px(16.0));
        let n = items.len() as i32;
        let h = n * row;
        let t = &self.theme;
        let mut s = Surface::new(w + 2 * m, h + 2 * m);
        let radius = round::by(22.0 * self.k);
        let card = Rect::new(m, m, w, h);
        s.soft_shadow(card, radius, m as f32 * 0.9, self.px(3.0), 0.36);
        let face = if t.dark { t.container_high } else { t.plate };
        steel::plate(&mut s, card, [radius; 4], face, t, self.k);
        let mut rows = vec![];
        for (i, (text, icon, what)) in items.into_iter().enumerate() {
            let r = Rect::new(m, m + i as i32 * row, w, row);
            // What takes something away says so.
            let ink = if icon == "close" {
                if t.dark { 0xff8a80 } else { 0xc0271d }
            } else {
                t.text
            };
            let g = icons::glyph(icon, self.px(20.0), ink);
            s.draw(
                &g,
                g.bounds(),
                r.x + w - self.px(18.0) - g.w,
                r.y + (row - g.h) / 2,
                1.0,
            );
            let (size, max) = (15.0 * self.k, (w - self.px(64.0)) as f32);
            let l = self.text.line(text, size, Weight::Medium, max);
            let (x, y) = (
                (r.x + self.px(18.0)) as f32,
                r.y as f32 + row as f32 / 2.0 + 5.3 * self.k,
            );
            self.text.draw(&mut s, &l, x, y, 0xff00_0000 | ink);
            if i as i32 + 1 < n {
                s.fill(
                    Rect::new(
                        r.x + self.px(18.0),
                        r.y + row - 1,
                        w - self.px(36.0),
                        self.px(0.6).max(1),
                    ),
                    color(t.text, 0.09),
                );
            }
            rows.push((r, what));
        }
        let (cx, _) = around.middle();
        // Above the icon when there is room, as Trebuchet does.
        let above = around.y - s.h + m / 2;
        let least = if self.opened() {
            self.d.head
        } else {
            self.d.status
        };
        let y = if above >= least {
            above
        } else {
            (around.y + around.h - m / 2).min(self.h - s.h)
        };
        let x = (cx as i32 - s.w / 2).clamp(0, self.w - s.w);
        let at = Rect::new(x, y, s.w, s.h);
        self.over = Over::Menu(rows);
        self.shown_over(
            s,
            at,
            (
                cx,
                if above >= least {
                    (y + at.h) as f32
                } else {
                    y as f32
                },
            ),
        );
    }

    fn open_folder(&mut self, id: &str, around: Rect) {
        let shelf = self.shelves.iter().find(|s| s.id == id);
        let shelf = shelf.map(|s| (s.name.clone(), s.apps.clone()));
        let Some((name, apps)) = self.cfg.folder(id).or(shelf) else {
            return;
        };
        let apps: Vec<String> = apps.into_iter().filter(|a| self.app(a).is_some()).collect();
        let cols = (apps.len() as f32).sqrt().ceil().clamp(2.0, 4.0) as i32;
        let (cw, ch, pad, m) = (
            self.px(92.0).min((self.w - self.px(52.0)) / cols),
            self.d.icon + self.px(44.0),
            self.px(14.0),
            self.px(16.0),
        );
        let rows = (apps.len() as i32 + cols - 1) / cols;
        let head = self.px(48.0);
        let (w, h) = (cols * cw + 2 * pad, rows * ch + pad + head + self.px(6.0));
        let mut s = Surface::new(w + 2 * m, h + 2 * m);
        let panel = Rect::new(m, m, w, h);
        let radius = round::by(32.0 * self.k);
        s.soft_shadow(panel, radius, m as f32 * 0.9, self.px(3.0), 0.38);
        let t = &self.theme;
        let face = if t.dark { t.container_high } else { t.plate };
        steel::plate(&mut s, panel, [radius; 4], face, t, self.k);
        let ink = 0xff00_0000 | self.theme.text;
        let mut hits = vec![];
        for (i, a) in apps.iter().enumerate() {
            let r = Rect::new(
                m + pad + i as i32 % cols * cw,
                m + head + i as i32 / cols * ch,
                cw,
                ch,
            );
            let (f, n) = (self.face(a), self.label(a));
            s.draw(
                &f,
                f.bounds(),
                r.x + (cw - f.w) / 2,
                r.y + self.px(6.0),
                1.0,
            );
            let l = self
                .text
                .line(&n, 12.5 * self.k, Weight::Medium, (cw - 8) as f32);
            let x = r.x as f32 + (cw as f32 - l.width) / 2.0;
            let y = (r.y + self.px(25.0) + f.h) as f32;
            self.text.draw(&mut s, &l, x, y, ink);
            hits.push((r, a.clone()));
        }
        let title = if name.is_empty() {
            "Folder".into()
        } else {
            name
        };
        let l = self
            .text
            .line(&title, 20.0 * self.k, Weight::Strong, (w - 2 * pad) as f32);
        let x = (s.w as f32 - l.width) / 2.0;
        self.text.draw(&mut s, &l, x, m as f32 + 33.0 * self.k, ink);
        let (cx, cy) = around.middle();
        let x = (cx as i32 - s.w / 2).clamp(0, (self.w - s.w).max(0));
        let y = (cy as i32 - s.h / 2).clamp(self.d.status, (self.h - s.h).max(self.d.status));
        let at = Rect::new(x, y, s.w, s.h);
        self.over = Over::Folder(id.into(), hits);
        self.shown_over(s, at, (cx, cy));
    }

    fn close_over(&mut self) {
        self.landed();
        if self.over == Over::Dress {
            self.dress_done();
        }
        if matches!(
            std::mem::replace(&mut self.over, Over::None),
            Over::Menu(_) | Over::Folder(..) | Over::Dress
        ) {
            // Back into what it came from.
            self.zoom = Spring::new(self.zoom.x.min(1.0), 26.0, 0.004);
            self.zoom.go(0.0, 0.0);
            self.moves.fading = true;
        } else if !self.moves.fading {
            self.zoom.jump(1.0);
        }
    }

    fn run(&mut self, what: Do) {
        self.close_over();
        match what {
            // Which page it should open on isn't passed on yet: the app can't be told.
            Do::Settings(page) => self.settings_shortcut(page),
            Do::Dress => self.open_dress(),
            Do::AllApps => {
                self.sheet.go(self.h as f32, 0.0);
                self.want_keys = self.way_to_apps() == library::Way::Home;
            }
            Do::Recent => self.open_recents(),
            Do::WidgetPicker => self.widget_picker(),
            Do::EditWidget(index, kind) => self.edit_widget(index, kind, (0, 0)),
            Do::RemoveWidget(index) => self.remove_widget(index),
            Do::Open(id) => self.launch(&id),
            Do::ToDock(id) => {
                if self.way_to_apps() == library::Way::Home {
                    // It has one place there.
                    self.pin_places();
                    self.cfg.remove_home(&id);
                    self.actions.push(Action::Save(vec!["home", "homeAt"]));
                }
                self.cfg.add_dock(&id);
                self.docked();
            }
            Do::OutOfDock(id) => {
                self.cfg.remove_dock(&id);
                self.docked();
            }
            Do::Hide(id) => {
                self.pin_places();
                self.cfg.hide(&id, true);
                self.apps_again();
                let p = self.placed.clone();
                self.cfg.set_places(&p);
                self.actions.push(Action::Save(vec![
                    "hidden", "home", "homeAt", "folders", "dock",
                ]));
            }
            // The settings ask, and know what it came with.
            Do::ChangeIcon(id) => self.show("prefs", &format!("Icon:{id}")),
            Do::Uninstall(id) => self.show("prefs", &format!("Apps:{id}")),
            Do::Group(id) => self.show("prefs", &format!("Folder:{id}")),
            Do::Ungroup(id) => {
                crate::config::ungroup(&mut self.cfg, &id);
                self.regrouped();
            }
            Do::AddHome(id) => {
                self.pin_places();
                self.cfg.add_home(&id);
                self.rearranged();
            }
            Do::Remove(id) => {
                self.pin_places();
                self.cfg.remove_home(&id);
                self.rearranged();
            }
            Do::OutOfFolder(f, id) if f.starts_with(crate::config::GROUP) => {
                crate::config::regroup(&mut self.cfg, &id, None);
                self.regrouped();
            }
            Do::OutOfFolder(f, id) => {
                self.pin_places();
                self.cfg.out_of_folder(&f, &id);
                self.rearranged();
            }
        }
    }

    /// The folders of the app list are others now.
    fn regrouped(&mut self) {
        self.faces.retain(|id, _| !id.starts_with("folder-"));
        self.apps_again();
        self.actions.push(Action::Save(vec!["folders"]));
    }

    /// Keeps the others where they are when one comes or goes.
    fn pin_places(&mut self) {
        let p = self.placed.clone();
        self.cfg.set_places(&p);
    }

    /// The dock changed: lay everything out again, since its icons share the room.
    fn docked(&mut self) {
        self.redock();
        self.actions.push(Action::Save(vec!["dock"]));
    }
    fn redock(&mut self) {
        self.arrange();
        let dock = self.dock_was();
        self.draw_base();
        self.draw_pages();
        self.dock_change(dock);
    }
    /// Where in the dock's list something dropped here goes, if it is over the dock and fits.
    fn dock_at(&self, id: &str, x: f32, y: f32) -> Option<usize> {
        let d = self.d.dock;
        if id.starts_with("folder-") || !self.dock_room(id) || y < d.y as f32 {
            return None;
        }
        let dock = self.dock();
        // As wide as they are with one more.
        let n = (dock.len() + self.more.len() + 1) as i32;
        let w = (d.w / n).min(self.px(112.0)) as f32;
        let i = (x - (self.w as f32 - w * n as f32) / 2.0) / w;
        let next = dock.get(i.max(0.0) as usize);
        // The list may also hold apps that aren't installed.
        let all = self.cfg.list("dock");
        Some(
            next.and_then(|n| all.iter().position(|a| a == n))
                .unwrap_or(all.len()),
        )
    }

    /// Whether another app fits in the dock.
    fn dock_room(&self, id: &str) -> bool {
        let d = self.dock();
        !dockless(&self.cfg) && d.len() < 5 && !d.iter().any(|a| a == id)
    }

    /// This icon is not at its place: a finger carries it, or it flies there.
    fn in_the_air(&self, id: &str) -> bool {
        self.carried.as_deref() == Some(id) || self.moves.land.as_ref().is_some_and(|l| l.0 == id)
    }
    fn rearranged(&mut self) {
        self.faces.retain(|id, _| !id.starts_with("folder-"));
        self.arrange();
        let p = self.placed.clone();
        self.cfg.set_places(&p);
        let last = (self.pages - 1) as f32 * self.w as f32;
        if self.page.to > last {
            self.page.go(last, 0.0);
        }
        self.pages_change();
        self.draw_dots();
        self.actions
            .push(Action::Save(vec!["home", "homeAt", "folders"]));
    }

    pub fn launch(&mut self, id: &str) {
        let (x, y) = self.down;
        self.launch_from(id, Rect::new(x as i32, y as i32, 1, 1));
    }

    // --- touch -----------------------------------------------------------

    fn opened(&self) -> bool {
        self.sheet.to > 0.0
    }

    /// What is under a point, and where on the screen it is.
    fn find(&self, x: f32, y: f32) -> (Hit, Rect) {
        let (ox, oy) = (x - self.over_at.x as f32, y - self.over_at.y as f32);
        let moved = |r: &Rect| Rect::new(r.x + self.over_at.x, r.y + self.over_at.y, r.w, r.h);
        match &self.over {
            Over::Menu(rows) => {
                if let Some(i) = rows.iter().position(|r| r.0.has(ox, oy)) {
                    return (Hit::Item(i), moved(&rows[i].0));
                }
                return (Hit::Nothing, self.over_at);
            }
            Over::Folder(_, apps) => {
                if let Some(i) = apps.iter().position(|r| r.0.has(ox, oy)) {
                    return (Hit::Item(i), moved(&apps[i].0));
                }
                return (
                    if self.over_at.has(x, y) {
                        Hit::Inside
                    } else {
                        Hit::Nothing
                    },
                    self.over_at,
                );
            }
            _ => {}
        }
        if self.opened() {
            if y < self.d.head as f32 {
                let bar = self.drawer_search_bar(0);
                return if bar.has(x, y) {
                    (Hit::Search, bar)
                } else {
                    (Hit::Nothing, Rect::default())
                };
            }
            if self.in_library() {
                let (hit, r) = self.library_hit(x, y + self.roll.x);
                return (hit, Rect::new(r.x, r.y - self.roll.x as i32, r.w, r.h));
            }
            for (i, a) in self.listed.iter().map(|a| self.entry(*a)).enumerate() {
                let r = self.slot(i);
                let r = Rect::new(r.x, r.y - self.roll.x as i32, r.w, r.h);
                if r.has(x, y) {
                    return (Hit::Drawer(a.id.clone()), r);
                }
            }
            return (Hit::Nothing, Rect::default());
        }
        if self.cfg.on("showSearch") && self.d.search.has(x, y) {
            return (Hit::Search, self.d.search);
        }
        let own = self.dock().len();
        for (i, id) in self.dock_all().into_iter().enumerate() {
            let r = self.dock_cell(i);
            if r.has(x, y) {
                // What was used last is like in the app list: it can be opened, or taken to a place.
                let hit = if i < own { Hit::Dock } else { Hit::Drawer };
                return (hit(id), r);
            }
        }
        if let Some((i, r)) = self.widget_hit(x, y) {
            return (Hit::Widget(i), r);
        }
        if let Some(p) = self.place_at(x, y)
            && let Some((id, _)) = self.placed.iter().find(|o| o.1 == p)
        {
            let c = self.cell(p);
            let top = self.icon_top(c);
            let r = Rect::new(c.x, c.y + self.d.pages.y, c.w, c.h);
            // The gaps between icons belong to the wallpaper.
            if y - self.d.pages.y as f32 > (top - self.px(8.0)) as f32 {
                return (
                    Hit::Home(id.clone()),
                    Rect::new(r.x, top + self.d.pages.y, r.w, self.d.icon + self.px(24.0)),
                );
            }
        }
        (Hit::Nothing, Rect::default())
    }

    fn place_at(&self, x: f32, y: f32) -> Option<Place> {
        if !self.d.pages.has(x, y) {
            return None;
        }
        let side = self.px(12.0) as f32;
        let column = ((x - side) / ((self.w as f32 - 2.0 * side) / self.d.cols as f32))
            .clamp(0.0, self.d.cols as f32 - 1.0) as usize;
        let row = ((y - self.d.pages.y as f32) / (self.d.pages.h as f32 / self.d.rows as f32))
            .clamp(0.0, self.d.rows as f32 - 1.0) as usize;
        Some(Place {
            page: self.page_now(),
            column,
            row,
        })
    }

    /// What is under the finger sinks in: an icon gets smaller and darker, a row of a menu lights up. Only
    /// that piece is drawn.
    fn light(&mut self, r: Rect) {
        let (id, r, round) = match &self.hit {
            Hit::Home(_) => {
                let x = r.x + (self.page_now() - self.first.min(self.page_now())) as i32 * self.w;
                (
                    Id::Pages,
                    Rect::new(
                        x + (r.w - self.d.icon) / 2,
                        r.y - self.d.pages.y,
                        self.d.icon,
                        self.d.icon,
                    ),
                    true,
                )
            }
            Hit::Dock(_) => (
                Id::Base,
                Rect::new(
                    r.x + (r.w - self.d.icon) / 2,
                    r.y + self.px(8.0),
                    self.d.icon,
                    self.d.icon,
                ),
                true,
            ),
            Hit::Drawer(_) => (
                Id::Sheet,
                Rect::new(
                    r.x + (r.w - self.d.icon) / 2,
                    r.y + self.roll.x as i32 + self.px(10.0),
                    self.d.icon,
                    self.d.icon,
                ),
                true,
            ),
            Hit::Item(_) if matches!(self.over, Over::Menu(_)) => (
                Id::Over,
                Rect::new(r.x - self.over_at.x, r.y - self.over_at.y, r.w, r.h),
                false,
            ),
            _ => return,
        };
        let s = &mut self.layers[id as usize].s;
        let r = r.clip(&s.bounds());
        if r.empty() {
            return;
        }
        let mut old = Surface::new(r.w, r.h);
        old.draw(s, r, 0, 0, 1.0);
        if round {
            self.lit = Some((id, r, old));
            self.sunk.jump(0.0);
            self.sunk.go(1.0, 0.0);
            // The first of it at once, and all of it where nothing moves.
            return self.sink_icon(1.0 / 60.0);
        }
        s.sheen(r, 0.0, color(self.theme.text, 0.10));
        self.lit = Some((id, r, old));
        self.drew(id, r);
    }
    /// The icon under the finger gives way. Only that is drawn.
    fn sink_icon(&mut self, dt: f32) {
        if !self.sunk.moving() {
            return;
        }
        let Some((id, r, old)) = self.lit.take() else {
            return self.sunk.jump(0.0);
        };
        self.sunk.step(dt);
        let p = self.sunk.x.max(0.0);
        match id {
            Id::Base => self.wipe(r),
            Id::Sheet => self.sheet_back(r),
            _ => self.layers[id as usize].s.clear(r, 0),
        }
        let by = (r.w as f32 * 0.06 * p).round() as i32;
        let mut small = old.resized(r.w - 2 * by, r.h - 2 * by);
        if id == Id::Pages {
            small.sheen(small.bounds(), 0.0, color(0, 0.24 * p.min(1.0)));
        }
        self.layers[id as usize]
            .s
            .draw(&small, small.bounds(), r.x + by, r.y + by, 1.0);
        self.lit = Some((id, r, old));
        self.drew(id, r);
    }

    fn unlight(&mut self) {
        self.sunk.jump(0.0);
        if let Some((id, r, old)) = self.lit.take() {
            let s = &mut self.layers[id as usize].s;
            if r.clip(&s.bounds()) == r {
                s.clear(r, 0);
                s.draw(&old, old.bounds(), r.x, r.y, 1.0);
                self.drew(id, r);
            }
        }
    }

    /// Any finger on the screen. Typing and apps use them all, the shell itself only the first.
    pub fn finger(&mut self, what: Touch, id: i32, x: f32, y: f32, t: f64) {
        self.clock = t;
        if self.wakes(what) {
            self.owners.retain(|o| o.0 != id);
            return;
        }
        if self.lock.menu {
            return self.menu_touch(what, x, y);
        }
        if self.three_fingers(what, id, x, y, t) {
            return;
        }
        if self.nav_finger(what, id, x, y) {
            return;
        }
        if self.recents.on
            && !self.edit.on
            && !self.popped().is_some_and(|r| r.has(x, y))
            && !self.locked()
        {
            return self.recents_touch(what, x, y);
        }
        self.recents_watch(x, y);
        let locked = self.locked();
        let owner = if what == Touch::Down {
            let busy = self
                .owners
                .iter()
                .any(|o| matches!(o.1, Owner::Shell | Owner::Lock));
            let a = self.app_area();
            let keys = self.keys.to != Typing::Nobody
                && y >= self.h as f32 - self.keys.up.x
                && y < (self.h - self.nav()) as f32;
            let o = if self.popped().is_some_and(|r| r.has(x, y)) {
                Owner::Pop
            } else if locked {
                if keys { Owner::Keys } else { Owner::Lock }
            } else if self.lock.on && !self.lock.leaves && y < self.d.status as f32 {
                return; // a call in front of the lock: nothing else is open
            } else if self.edit.on {
                Owner::Edit
            } else if self.shade.open.x > 0.0 {
                Owner::Shell
            } else if self.shot_has(x, y) {
                Owner::Shot
            } else if keys {
                Owner::Keys
            } else if self.settled() && a.has(x, y) && !self.at_edge(x) && !self.pulls_keys(y) {
                Owner::App
            } else {
                Owner::Shell
            };
            if matches!(o, Owner::Shell | Owner::Lock) && busy {
                return;
            }
            self.owners.retain(|o| o.0 != id);
            self.owners.push((id, o));
            o
        } else {
            let Some(&(_, o)) = self.owners.iter().find(|o| o.0 == id) else {
                return;
            };
            if what != Touch::Move {
                self.owners.retain(|o| o.0 != id);
            }
            o
        };
        self.give(owner, what, id, x, y, t);
    }

    /// Three fingers that go down together take a picture of the screen. True while they do nothing else.
    fn three_fingers(&mut self, what: Touch, id: i32, x: f32, y: f32, t: f64) -> bool {
        let far = 56.0 * self.k;
        match what {
            Touch::Down => {
                self.many.0.retain(|f| f.0 != id);
                self.many.0.push((id, (x, y), (x, y)));
            }
            Touch::Move => {
                if let Some(f) = self.many.0.iter_mut().find(|f| f.0 == id) {
                    f.2 = (x, y);
                }
            }
            _ => self.many.0.retain(|f| f.0 != id),
        }
        if self.many.1 {
            self.many.1 = !self.many.0.is_empty();
            return true;
        }
        let down = |f: &(i32, (f32, f32), (f32, f32))| {
            let (dx, dy) = (f.2.0 - f.1.0, f.2.1 - f.1.1);
            dy > far && dy > 1.5 * dx.abs()
        };
        if self.many.0.len() != 3
            || !self.many.0.iter().all(down)
            || self.edit.on
            || !self.can_screenshot()
            || !self.cfg.on("threeFingers")
        {
            return false;
        }
        // Whatever they had begun to move goes back.
        for (id, owner) in std::mem::take(&mut self.owners) {
            let at = self
                .many
                .0
                .iter()
                .find(|f| f.0 == id)
                .map_or((x, y), |f| f.1);
            self.give(owner, Touch::Cancel, id, at.0, at.1, t);
        }
        self.many.1 = true;
        self.request_screenshot();
        true
    }

    fn give(&mut self, owner: Owner, what: Touch, id: i32, x: f32, y: f32, t: f64) {
        match owner {
            Owner::Keys => self.keys_touch(what, id, x, y),
            Owner::Lock => self.lock_touch(what, x, y),
            Owner::Pop => self.pop_touch(what, x, y),
            Owner::Shot => self.shot_touch(what, x, y),
            Owner::Edit => self.edit_touch(what, id, x, y),
            Owner::App if self.front() == Some(timepiece::ID) => self.clock_touch(what, id, x, y),
            Owner::App if self.front() == Some(calculator::ID) => self.calc_touch(what, id, x, y),
            Owner::App if self.front() == Some(settings::PANEL) => {
                self.settings_touch(what, id, x, y)
            }
            Owner::App if self.native_front() => self.host_touch(what, id, x, y),
            Owner::App => {
                if what != Touch::Move {
                    self.app_touched();
                }
                self.actions.push(Action::Finger(what, id, x, y))
            }
            Owner::Shell => self.touch(what, x, y, t),
        }
    }

    /// The shell's own finger. `t` is in seconds and only ever grows.
    pub fn touch(&mut self, what: Touch, x: f32, y: f32, t: f64) {
        self.clock = t;
        if what == Touch::Down {
            self.window_leaves();
            self.mode = if self.shade.open.x > 0.0 {
                Mode::Shade
            } else if y < self.d.status as f32 {
                Mode::Status
            } else if self.window.is_some() {
                Mode::Window
            } else {
                Mode::Home
            };
        }
        match self.mode {
            Mode::Home => self.home_touch(what, x, y, t),
            Mode::Shade => self.shade_touch(what, x, y, t),
            Mode::Window => self.window_touch(what, x, y, t),
            Mode::Status => match what {
                Touch::Down => {
                    (self.down, self.last) = ((x, y), (x, y));
                    self.speed.start(t, x, y);
                }
                Touch::Up if (x - self.down.0).hypot(y - self.down.1) < 16.0 * self.k => {
                    self.status_tap(x, y)
                }
                Touch::Move
                    if y - self.down.1 > 8.0 * self.k
                        && self.window.as_ref().is_none_or(|_| self.settled()) =>
                {
                    self.pull_shade(y)
                }
                _ => {}
            },
        }
    }

    fn home_touch(&mut self, what: Touch, x: f32, y: f32, t: f64) {
        if self.widgets.edit.is_some() {
            return self.touch_widget_edit(what, x, y);
        }
        if self.over == Over::Dress {
            return self.dress_touch(what, x, y);
        }
        if what == Touch::Move
            && self.grip == Grip::Held
            && let Hit::Widget(index) = self.hit
            && (x - self.down.0).hypot(y - self.down.1) > self.px(12.0) as f32
        {
            let start = self.widgets.layout[index].place;
            let offset = self
                .widget_place_at(self.down.0, self.down.1)
                .map_or((0, 0), |p| {
                    (
                        p.column.saturating_sub(start.column),
                        p.row.saturating_sub(start.row),
                    )
                });
            self.grip = Grip::None;
            self.edit_widget(index, widgets::EditKind::Move, offset);
            return self.touch_widget_edit(what, x, y);
        }
        match what {
            Touch::Down => {
                (self.down, self.last, self.since) = ((x, y), (x, y), t);
                self.speed.start(t, x, y);
                self.caught = false;
                self.gaps_there();
                if std::mem::take(&mut self.moves.fading) {
                    self.zoom.jump(1.0);
                }
                let rolling = self.roll.v.abs() > 50.0;
                self.roll.v = 0.0;
                let (hit, r) = self.find(x, y);
                self.hit = hit;
                self.grip = if rolling { Grip::List } else { Grip::Pressed };
                // Catching something that still moves.
                if self.over == Over::None {
                    let part = self.sheet.x / self.h as f32;
                    if self.sheet.moving() && (0.02..0.98).contains(&part) {
                        self.from = self.sheet.x + y;
                        self.sheet.jump(self.sheet.x);
                        self.grip = Grip::Sheet;
                        return;
                    }
                    if !self.opened() && (self.page.x - self.page.to).abs() > 8.0 {
                        self.from = self.page.x + x;
                        self.page.jump(self.page.x);
                        self.grip = Grip::Pages;
                        self.caught = true;
                        return;
                    }
                    if self.opened()
                        && self.roll.max > 0.0
                        && !self.letters.is_empty()
                        && x > (self.w - self.px(28.0)) as f32
                        && y > self.d.head as f32
                    {
                        self.grip = Grip::Letters;
                        self.to_letter(y);
                        return;
                    }
                }
                if self.grip == Grip::Pressed {
                    self.light(r);
                }
            }
            Touch::Move => {
                self.speed.add(t, x, y);
                let (dx, dy) = (x - self.down.0, y - self.down.1);
                let slop = 12.0 * self.k;
                if matches!(self.grip, Grip::Pressed | Grip::Held) && dx.hypot(dy) > slop {
                    self.unlight();
                    self.grip = self.begin(dx, dy, x, y);
                }
                if self.caught && dx.hypot(dy) > slop {
                    self.caught = false;
                    if dy.abs() > dx.abs() {
                        // It didn't want the page: that goes home by itself, and the swipe counts.
                        let page = (self.page.x / self.w as f32)
                            .round()
                            .clamp(0.0, (self.total() - 1) as f32);
                        self.page.go(page * self.w as f32, 0.0);
                        self.grip = Grip::Pressed;
                        self.grip = self.begin(dx, dy, x, y);
                    }
                }
                match self.grip {
                    Grip::Pages => {
                        let (at, end) = (self.from - x, (self.total() - 1) as f32 * self.w as f32);
                        let out = if at < 0.0 {
                            at
                        } else if at > end {
                            at - end
                        } else {
                            0.0
                        };
                        self.page.jump(at - out * 0.7);
                    }
                    Grip::Sheet => self.sheet.jump((self.from - y).clamp(0.0, self.h as f32)),
                    Grip::List => self.roll.drag(self.last.1 - y),
                    Grip::Letters => self.to_letter(y),
                    Grip::Carry => {
                        self.over_at.x = x as i32 - self.over_at.w / 2;
                        self.over_at.y = y as i32 - self.over_at.h / 2;
                        self.over_from = (x, y);
                        let m = 36.0 * self.k;
                        if x > m && x < self.w as f32 - m {
                            self.edge = t;
                        }
                    }
                    _ => {}
                }
                self.last = (x, y);
            }
            Touch::Up | Touch::Cancel => self.released(what == Touch::Cancel, x, y, t),
        }
    }

    /// The finger moved away from where it went down: what does it drag?
    fn begin(&mut self, dx: f32, dy: f32, x: f32, y: f32) -> Grip {
        if self.grip == Grip::Held {
            let id = match &self.hit {
                Hit::Home(id) => id.clone(),
                Hit::Drawer(id)
                    if !id.starts_with("folder-")
                        && !self.cfg.list("home").contains(id)
                        && self.way_to_apps() != library::Way::Home =>
                {
                    let id = id.clone();
                    self.pin_places();
                    self.cfg.add_home(&id);
                    self.arrange();
                    self.sheet.go(0.0, 0.0);
                    id
                }
                Hit::Dock(id) => {
                    let id = id.clone();
                    let mut dock = self.cfg.list("dock");
                    let Some(i) = dock.iter().position(|d| *d == id) else {
                        return Grip::Dead;
                    };
                    let new = !self.cfg.list("home").contains(&id);
                    if new {
                        self.pin_places();
                        self.cfg.add_home(&id);
                    }
                    dock.remove(i);
                    self.cfg.all.insert("dock".into(), dock.into());
                    self.lifted = Some((i, new));
                    self.redock();
                    id
                }
                _ => return Grip::Dead,
            };
            let f = self.face(&id);
            // Slightly larger than on the page, so it looks lifted.
            let big = f.resized(f.w * 11 / 10, f.h * 11 / 10);
            let at = Rect::new(x as i32 - big.w / 2, y as i32 - big.h / 2, big.w, big.h);
            self.layers[Id::Over as usize].set(big);
            (self.over, self.over_at, self.edge) = (Over::Icon, at, self.clock);
            self.landed();
            self.moves.fading = false;
            self.over_from = (x, y);
            self.zoom = Spring::new(0.9, 24.0, 0.004).bouncy(0.6);
            self.zoom.go(1.0, 0.0);
            self.carried = Some(id);
            self.draw_pages();
            return Grip::Carry;
        }
        if self.over != Over::None {
            return Grip::Dead;
        }
        if self.opened() {
            if dy < 0.0 && dy.abs() > dx.abs() && self.down.1 >= (self.h - self.nav()) as f32 {
                return Grip::Away;
            }
            if dy > 0.0
                && dy.abs() > dx.abs()
                && (self.roll.x <= 0.5 || self.down.1 < self.d.head as f32)
            {
                self.from = self.sheet.x + y;
                self.hide_keys(true);
                return Grip::Sheet;
            }
            self.hide_keys(false);
            return if self.down.1 < self.d.head as f32 {
                Grip::Dead
            } else {
                Grip::List
            };
        }
        if dx.abs() > dy.abs() {
            self.from = self.page.x + x;
            return Grip::Pages;
        }
        if dy < 0.0 {
            self.from = self.sheet.x + y;
            return Grip::Sheet;
        }
        self.pull_shade(y);
        Grip::None
    }

    fn released(&mut self, cancel: bool, x: f32, y: f32, t: f64) {
        self.unlight();
        let (vx, vy) = if cancel {
            (0.0, 0.0)
        } else {
            self.speed.get(t)
        };
        let fast = 450.0 * self.k;
        match std::mem::replace(&mut self.grip, Grip::None) {
            Grip::Pressed if !cancel => self.tapped(),
            Grip::Pages => {
                let w = self.w as f32;
                let here = self.page.x / w;
                let to = if vx.abs() > fast {
                    if vx < 0.0 {
                        here.floor() + 1.0
                    } else {
                        here.ceil() - 1.0
                    }
                } else {
                    here.round()
                };
                self.page
                    .go(to.clamp(0.0, self.total() as f32 - 1.0) * w, -vx);
                self.draw_dots();
            }
            Grip::Sheet => {
                let open = if vy.abs() > fast {
                    vy < 0.0
                } else {
                    self.sheet.x > self.h as f32 * 0.5
                };
                self.sheet.go(if open { self.h as f32 } else { 0.0 }, -vy);
                // There is nothing but the search then.
                self.want_keys = open && self.way_to_apps() == library::Way::Home;
            }
            Grip::Away if !cancel && self.down.1 - y > 40.0 * self.k => self.home(),
            Grip::List => self.roll.v = (-vy).clamp(-8000.0 * self.k, 8000.0 * self.k),
            Grip::Letters => {
                self.letter = None;
                self.draw_thumb();
            }
            Grip::Carry => self.dropped(cancel, x, y),
            _ => {}
        }
    }

    fn tapped(&mut self) {
        let hit = std::mem::replace(&mut self.hit, Hit::Nothing);
        match (self.over.clone(), hit) {
            (Over::Menu(rows), Hit::Item(i)) => return self.run(rows[i].1.clone()),
            (Over::Folder(_, apps), Hit::Item(i)) => {
                self.close_over();
                return self.launch(&apps[i].1);
            }
            (Over::Folder(..), Hit::Inside) => return,
            (Over::Menu(_) | Over::Folder(..), _) => return self.close_over(),
            (_, Hit::Home(id) | Hit::Drawer(id)) if id.starts_with("folder-") => {
                let (_, r) = self.find(self.down.0, self.down.1);
                self.open_folder(&id, r);
            }
            (_, Hit::Shelf(i)) if i < self.shelves.len() => {
                let r = self.shelf_card(i);
                let r = Rect::new(r.x, r.y - self.roll.x as i32, r.w, r.h);
                let id = self.shelves[i].id.clone();
                self.open_folder(&id, r);
            }
            (_, Hit::Widget(index)) => {
                if let Some((_, r)) = self.widget_hit(self.down.0, self.down.1) {
                    self.open_widget(index, r, self.down.1);
                }
            }
            (_, Hit::Home(id) | Hit::Dock(id) | Hit::Drawer(id)) => self.launch(&id),
            (_, Hit::Search) if !self.opened() => {
                self.sheet.go(self.h as f32, 0.0);
                self.want_keys = true;
            }
            (_, Hit::Search) => {
                let bar = self.drawer_search_bar(0);
                let clear = Rect::new(bar.x + bar.w - bar.h, bar.y, bar.h, bar.h);
                if clear.has(self.down.0, self.down.1) {
                    self.clear_query();
                }
                self.show_keys(Typing::Search);
            }
            // The bar at the bottom has nothing else to do here.
            (_, Hit::Nothing)
                if !self.opened()
                    && self.swipes()
                    && self.down.1 >= (self.h - self.nav()) as f32 =>
            {
                self.open_recents()
            }
            (_, Hit::Nothing) if !self.opened() && self.cfg.on("tapToLock") => {
                let (x, y) = self.down;
                let near = 40.0 * self.k;
                let twice = self.tap.take().is_some_and(|(t, x0, y0)| {
                    self.clock - t < 0.4 && (x - x0).hypot(y - y0) < near
                });
                if twice {
                    return self.lock_softly();
                }
                self.tap = Some((self.clock, x, y));
            }
            _ => {}
        }
    }

    fn held(&mut self) {
        self.hide_keys(true);
        self.unlight();
        let low = self.swipes() && self.down.1 >= (self.h - self.nav()) as f32;
        if low && !matches!(self.hit, Hit::Dock(_)) {
            self.grip = Grip::None;
            return self.open_recents();
        }
        let (_, r) = self.find(self.down.0, self.down.1);
        match (self.over.clone(), self.hit.clone()) {
            // A shelf isn't a folder: its apps are as if they were in the list.
            (Over::Folder(f, apps), Hit::Item(i)) if f.starts_with(library::SHELF) => {
                let id = apps[i].1.clone();
                self.close_over();
                self.app_menu(id, r);
                self.grip = Grip::Dead;
            }
            (Over::Folder(f, apps), Hit::Item(i)) => {
                let id = apps[i].1.clone();
                self.close_over();
                self.menu(
                    vec![
                        ("Open", "apps", Do::Open(id.clone())),
                        ("Remove from folder", "close", Do::OutOfFolder(f, id)),
                    ],
                    r,
                );
                self.grip = Grip::Dead;
            }
            (Over::None, Hit::Widget(index)) => {
                self.widget_menu(index, r);
                self.grip = Grip::Held;
            }
            (Over::None, Hit::Home(id)) => {
                let mut m = vec![];
                if id.starts_with("folder-") {
                    m.push(("Rename", "edit", Do::Group(id.clone())));
                } else {
                    m.push(("Change icon", "edit", Do::ChangeIcon(id.clone())));
                }
                if !id.starts_with("folder-") && self.dock_room(&id) {
                    m.push(("Add to dock", "add", Do::ToDock(id.clone())));
                }
                if self.way_to_apps() != library::Way::Home {
                    m.push(("Remove from home screen", "close", Do::Remove(id)));
                } else if id.starts_with("folder-") {
                    m.push(("Remove folder", "close", Do::Remove(id)));
                } else {
                    self.may_go(&mut m, &id);
                }
                self.menu(m, r);
                self.grip = Grip::Held;
            }
            (Over::None, Hit::Drawer(id)) if id.starts_with("folder-") => {
                let m = vec![
                    ("Name and apps", "edit", Do::Group(id.clone())),
                    ("Remove folder", "close", Do::Ungroup(id)),
                ];
                self.menu(m, r);
                self.grip = Grip::Dead;
            }
            (Over::None, Hit::Drawer(id)) => {
                self.app_menu(id, r);
                self.grip = Grip::Held;
            }
            (Over::None, Hit::Dock(id)) => {
                self.menu(
                    vec![
                        ("Change icon", "edit", Do::ChangeIcon(id.clone())),
                        ("Remove from dock", "close", Do::OutOfDock(id)),
                    ],
                    r,
                );
                self.grip = Grip::Held;
            }
            (Over::None, Hit::Nothing) if !self.opened() => {
                let at = Rect::new(self.down.0 as i32, self.down.1 as i32, 1, 1);
                self.menu(
                    vec![
                        ("Wallpaper and style", "palette", Do::Settings("Colour")),
                        ("Icons", "star", Do::Dress),
                        ("Home settings", "settings", Do::Settings("Home")),
                        ("Widgets", "grid_view", Do::WidgetPicker),
                        if self.way_to_apps() == library::Way::Home {
                            ("Search", "search", Do::AllApps)
                        } else {
                            ("All apps", "apps", Do::AllApps)
                        },
                        ("Recent apps", "view_list", Do::Recent),
                    ],
                    at,
                );
                self.grip = Grip::Dead;
            }
            _ => self.grip = Grip::Dead,
        }
    }

    /// What can be done with an app of the list.
    fn app_menu(&mut self, id: String, r: Rect) {
        let mut m = vec![("Change icon", "edit", Do::ChangeIcon(id.clone()))];
        // Where every app is on the home screen, that is where it is moved about.
        if self.way_to_apps() != library::Way::Home {
            if self.dock_room(&id) {
                m.push(("Add to dock", "add", Do::ToDock(id.clone())));
            }
            if !self.cfg.list("home").contains(&id) {
                m.push(("Add to home screen", "home", Do::AddHome(id.clone())));
            }
            m.push(("Put in a folder", "folder", Do::Group(id.clone())));
        }
        self.may_go(&mut m, &id);
        self.menu(m, r);
    }
    /// To hide it, or to remove it from the device.
    fn may_go(&self, m: &mut Vec<(&str, &str, Do)>, id: &str) {
        // Without the settings nothing could be shown again.
        if id != "settings" {
            m.push(("Hide app", "visibility_off", Do::Hide(id.into())));
        }
        if self.app(id).is_some_and(|a| !a.file.as_os_str().is_empty()) {
            m.push(("Remove app", "close", Do::Uninstall(id.into())));
        }
    }

    fn dropped(&mut self, cancel: bool, x: f32, y: f32) {
        // While it is still carried: the empty page at the end only exists until then.
        let at = self
            .place_at(x, y)
            .filter(|p| !cancel && !self.widget_occupied(*p));
        let Some(id) = self.carried.take() else {
            return;
        };
        self.over = Over::None;
        self.zoom.jump(1.0);
        let lifted = self.lifted.take();
        let into = (self.dock_at(&id, x, y).filter(|_| !cancel))
            // Nowhere to put it: back to where it was.
            .or(lifted.filter(|_| at.is_none()).map(|l| l.0));
        if lifted.is_some() || into.is_some() {
            self.actions.push(Action::Save(vec!["dock"]));
        }
        if let Some(i) = into {
            let mut dock = self.cfg.list("dock");
            dock.insert(i.min(dock.len()), id.clone());
            self.cfg.all.insert("dock".into(), dock.into());
            if lifted.is_none_or(|l| l.1) {
                self.cfg.remove_home(&id);
            }
            self.redock();
            return self.rearranged();
        }
        if let Some(to) = at {
            let mut places = self.placed.clone();
            let old = places.iter().find(|p| p.0 == id).map(|p| p.1);
            if let Some(i) = places.iter().position(|p| p.1 == to && p.0 != id) {
                let c = self.cell(to);
                let (cx, cy) = (
                    c.x as f32 + c.w as f32 / 2.0,
                    (self.d.pages.y + self.icon_top(c) + self.d.icon / 2) as f32,
                );
                // On the middle of another icon: into a folder. Beside it: they change places.
                if !id.starts_with("folder-") && (x - cx).hypot(y - cy) < self.d.icon as f32 * 0.45
                {
                    let under = places[i].0.clone();
                    self.cfg.set_places(&places);
                    self.cfg.into_folder(&id, &under);
                    return self.rearranged();
                }
                if let Some(o) = old {
                    places[i].1 = o;
                }
            }
            if let Some(p) = places.iter_mut().find(|p| p.0 == id) {
                p.1 = to;
            }
            // Close the gap when a page in the middle is empty now.
            let mut used: Vec<usize> = places.iter().map(|p| p.1.page).collect();
            used.sort();
            used.dedup();
            for p in &mut places {
                if self.widgets.layout.is_empty() {
                    p.1.page = used.iter().position(|u| *u == p.1.page).unwrap_or(0);
                }
            }
            self.cfg.set_places(&places);
        }
        self.arrange();
        let page = self.page_now();
        if let Some(p) = self.placed.iter().find(|p| p.0 == id && p.1.page == page) {
            let c = self.cell(p.1);
            let to = (
                c.x as f32 + c.w as f32 / 2.0,
                (self.d.pages.y + self.icon_top(c) + self.d.icon / 2) as f32,
            );
            let v = self.speed.get(self.clock);
            self.fly(id, to, v);
        }
        self.rearranged();
    }

    fn to_letter(&mut self, y: f32) {
        let (top, len) = (self.d.head as f32, (self.h - self.d.head) as f32);
        let part = ((y - top) / len).clamp(0.0, 0.999);
        let Some(&(c, at)) = self
            .letters
            .get((part * self.letters.len() as f32) as usize)
        else {
            return;
        };
        if self.letter != Some(c) {
            self.letter = Some(c);
            self.roll.v = 0.0;
            self.roll.to = Some((at as f32).min(self.roll.max));
            self.draw_thumb();
        }
    }

    // --- time ------------------------------------------------------------

    /// Moves everything on to `t`. True while something is still moving.
    pub fn tick(&mut self, t: f64, dt: f32) -> bool {
        let moving = self.advance(t, dt);
        if moving || !self.owners.is_empty() {
            self.still = Some(t);
        } else if self.still.is_some_and(|s| t - s > 1.5) && !self.pane {
            // Not at once: whoever closes something may open it again.
            self.still = None;
            self.trim();
        }
        moving
    }
    fn advance(&mut self, t: f64, dt: f32) -> bool {
        self.clock = t;
        if self.pane {
            return self.pane_tick(t, dt);
        }
        let windows = self.desk.on && self.desk_tick(t, dt);
        self.timepiece_tick(t);
        self.alarm_tick(crate::services::line::now());
        self.widget_turn_page(t);
        if self.grip == Grip::Pressed && t - self.since > HOLD {
            self.held();
        }
        if self.grip == Grip::Carry && t - self.edge > 0.6 {
            // Holding an icon at the edge turns the page.
            let w = self.w as f32;
            let to = self.page_now() as f32 + if self.last.0 < w / 2.0 { -1.0 } else { 1.0 };
            if (0.0..self.total() as f32).contains(&to) && !self.sheet.moving() {
                self.page.go(to * w, 0.0);
                self.draw_dots();
            }
            self.edge = t;
        }
        let was = (self.page.moving(), self.sheet.moving());
        if self.sheet.x < self.h as f32 {
            self.corners(false);
        }
        self.page.step(dt);
        self.sheet.step(dt);
        // The arrow flattens while the app list comes up from below, and springs back when it goes.
        let bend = 1.0 - (self.sheet.x / (self.h as f32 * 0.12)).clamp(0.0, 1.0);
        if (self.caret.to - bend).abs() > 0.01 {
            self.caret.go(bend, self.caret.v);
        }
        self.caret.step(dt);
        self.draw_caret();
        self.zoom.step(dt);
        self.sink_icon(dt);
        if self.grip != Grip::List {
            self.roll.step(dt);
        }
        // Work that had to wait until nothing moves.
        if was.0 && !self.page.moving() {
            let (p, n) = (self.page_now(), self.window());
            let near = p == self.first && p > 0 || p + 1 == self.first + n && p + 1 < self.total();
            if near && n < self.total() {
                self.draw_pages();
            }
        }
        if was.1 && !self.sheet.moving() && self.sheet.x == 0.0 {
            (self.roll.x, self.roll.v, self.roll.to) = (0.0, 0.0, None);
            if self.stamped {
                self.draw_sheet();
            }
        }
        if self.sheet.x == self.h as f32 {
            self.unstamp();
            self.corners(true);
        }
        if std::mem::take(&mut self.want_keys) {
            if self.sheet.x == self.h as f32 {
                self.show_keys(Typing::Search);
            } else {
                self.want_keys = self.sheet.to > 0.0;
            }
        }
        if self.sheet.x == 0.0 && !self.sheet.moving() {
            self.clear_query();
        }
        self.shade.open.step(dt);
        let others = self.keys_tick(dt) | self.window_tick(dt) | self.shade.open.moving();
        let others = self.moves_tick(dt)
            | self.shade_tick(dt)
            | self.shot_tick(dt)
            | self.edit_tick(dt)
            | self.settings_tick(dt)
            | self.host_tick(dt)
            | self.lock_tick(dt)
            | self.recents_tick(dt)
            | self.level_tick()
            | self.nav_tick()
            | self.dress_tick()
            | windows
            | others;
        let above = self.above_home() && !self.desk.on;
        let flat = above && !self.page.moving() && self.grip != Grip::Pages && !self.opened();
        match (flat, self.flat.is_some()) {
            (true, false) => self.flatten(),
            (false, true) if above => self.unflatten(),
            // The pages layer comes back first, so that the icons never blink.
            (false, true) if self.flat_left > 0 => self.flat_left -= 1,
            (false, true) => self.unflatten(),
            _ => {}
        }
        if self.window.is_none()
            && self.grip == Grip::None
            && !self.above_home()
            && !self.page.moving()
        {
            self.dock_fresh();
        }
        // Last, because it goes by which layer the icons are on now.
        let gaps = self.gaps_tick(dt);
        others
            || gaps
            || self.flat.is_some() && !flat
            || self.page.moving()
            || self.sheet.moving()
            || self.caret.moving()
            || self.zoom.moving()
            || self.roll.moving()
            || matches!(self.grip, Grip::Pressed | Grip::Carry)
            || self.shade_pressed()
    }

    pub fn home(&mut self) {
        self.cancel_widget_edit();
        self.close_recents();
        self.close_over();
        self.hide_keys(true);
        self.shade.open.jump(0.0);
        if self.opened() {
            self.sheet.go(0.0, 0.0);
        } else {
            self.page.go(0.0, 0.0);
            self.draw_dots();
        }
    }

    /// "Mon, 14 Dec".
    pub(crate) fn short_date(&self) -> String {
        let cut = |s: &str| s.chars().take(3).collect::<String>();
        let (n, month) = self.date.1.split_once(' ').unwrap_or((&self.date.1, ""));
        format!("{}, {n} {}", cut(&self.date.0), cut(month))
            .trim()
            .to_owned()
    }

    /// Another of our wallpapers each day, if someone wants that. The colours follow it, as when it is chosen.
    fn new_paper(&mut self) {
        if self.pane || !self.cfg.on("wallpaperDaily") {
            return;
        }
        let day = crate::native::agenda::now().date().to_string();
        if self.cfg.str("wallpaperDay") == day || !self.calm() {
            return;
        }
        let mut all: Vec<_> = (wallpaper_folders().iter())
            .flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten())
            .map(|e| e.path())
            .filter_map(|p| {
                let name = p
                    .file_name()?
                    .to_str()?
                    .strip_suffix("-tall.jpg")?
                    .to_owned();
                Some((format!("picture:{name}"), p))
            })
            .collect();
        all.sort();
        all.dedup_by(|a, b| a.0 == b.0);
        let now = self.cfg.str("wallpaper");
        let next = (all.iter().position(|p| p.0 == now)).map_or(0, |i| (i + 1) % all.len());
        self.cfg.all.insert("wallpaperDay".into(), day.into());
        let mut keys = vec!["wallpaperDay"];
        if let Some((name, file)) = all.into_iter().nth(next) {
            self.cfg.all.insert("wallpaper".into(), name.into());
            keys.push("wallpaper");
            if let Some(c) = crate::draw::theme::seed_of(&file) {
                (self.cfg.all).insert("seed".into(), format!("#{c:06x}").into());
                keys.push("seed");
            }
        }
        self.actions.push(Action::Save(keys));
        self.reload();
    }

    pub fn set_time(&mut self, time: &str, day: &str, date: &str) {
        self.activity();
        self.new_paper();
        self.night_falls(chrono::Timelike::hour(&crate::native::agenda::now()));
        if self.refresh_widgets() {
            if self.desk.on {
                self.desk_again();
            } else {
                self.draw_pages();
            }
        }
        self.widget_song_goes();
        if self.now != time || self.date.0 != day {
            (self.now, self.date) = (time.into(), (day.into(), date.into()));
            self.status_changed();
            self.remind();
        }
    }
    /// The screen can show warmer colours.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn set_can_see(&mut self) {
        self.system.can_see = true;
    }
    pub fn set_can_warm(&mut self, can: bool) {
        self.system.can_warm = can;
    }
    /// How warm the colours of the screen should be, from 0 to 1.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn warmth(&self) -> f32 {
        if self.system.can_warm && self.cfg.on("nightLight") {
            self.cfg.num("nightWarmth").clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
    /// Turns the night light on in the evening and off in the morning. In between the user decides.
    fn night_falls(&mut self, hour: u32) {
        if !self.cfg.on("nightAuto") {
            self.late = None;
            return;
        }
        let late = !(7..20).contains(&hour);
        if self.late.replace(late) != Some(late) && self.cfg.on("nightLight") != late {
            self.cfg.all.insert("nightLight".into(), late.into());
            self.actions.push(Action::Save(vec!["nightLight"]));
            self.shade_changed();
        }
    }
    /// How fast the network goes, for the status bar.
    pub fn set_speed(&mut self, bytes: f64) {
        let shown = |v: Option<f64>| v.map(speed);
        if shown(self.net_speed) != shown(Some(bytes)) {
            self.status_changed();
        }
        self.net_speed = Some(bytes);
    }

    pub fn set_status(&mut self, battery: Option<(u8, bool)>, wifi: Option<u8>) {
        if (self.battery, self.wifi) != (battery, wifi) {
            (self.battery, self.wifi) = (battery, wifi);
            self.widgets_show(widgets::Kind::Battery);
            self.power_changed();
            self.status_changed();
        }
    }
    fn status_changed(&mut self) {
        self.recents_status();
        if self.desk.on {
            self.shade_changed();
            self.lock_changed();
            return self.desk_signs_changed();
        }
        self.draw_status();
        if !self.stamped {
            self.draw_head(0);
            self.drew(Id::Sheet, Rect::new(0, 0, self.w, self.d.head));
        }
        self.draw_frame();
        self.shade_changed();
        self.lock_changed();
        self.desk_signs_changed();
    }
    /// For finding faults.
    pub fn state(&self) -> String {
        format!(
            "{:?} {:?} {:?} page {} sheet {} over {} shade {} keys {} app {:?}",
            self.mode,
            self.grip,
            self.hit,
            self.page.x,
            self.sheet.x,
            self.over != Over::None,
            self.shade.open.x,
            self.keys.up.x,
            self.front()
        )
    }
    pub fn actions(&mut self) -> Vec<Action> {
        std::mem::take(&mut self.actions)
    }

    // --- the picture -----------------------------------------------------

    /// What is on the screen now, bottom to top, never more than three.
    pub fn scene(&mut self) -> Vec<Put> {
        let (w, h) = (self.w, self.h);
        if self.lock.menu {
            let all = Rect::new(0, 0, w, h);
            return vec![Put {
                id: Id::Cover,
                from: all,
                to: all,
            }];
        }
        // Never more than is drawn: rows above the letters can go while it is up.
        let up = (self.keys.up.x.round() as i32).min(self.layers[Id::Keys as usize].s.h);
        let keys = (up > 0).then_some(Put {
            id: Id::Keys,
            from: Rect::new(0, 0, w, up),
            to: Rect::new(0, h - up, w, up),
        });
        if let Some(lock) = self.lock_put() {
            if lock.from.y == 0 {
                self.drop_edge();
                return [Some(lock), keys.or_else(|| self.level_put())]
                    .into_iter()
                    .flatten()
                    .collect();
            }
            // On its way up: what comes out below it.
            let mut out = if self.edit.on {
                self.edit_scene(vec![])
            } else if self.desk.on {
                let mut below = self.scene_open(None);
                below.truncate(1);
                below
            } else {
                self.scene_below(None)
            };
            if out.len() > 2 && out[0].id == Id::Base && out[0].to.h < h {
                // Only the strip below the app list.
                out.remove(0);
            }
            out.truncate(2);
            let glassy = self.glassy();
            if glassy && !self.blurs() {
                out.retain(|p| self.solid(p.id));
            }
            if self.window.is_none() && !self.edit.on && !self.desk.on {
                let part = lock.to.h as f32 / h as f32;
                if glassy {
                    self.home_flies_in(&mut out, part);
                } else {
                    self.home_nearer(&mut out, part);
                }
            }
            if glassy {
                self.draw_edge(lock.from.y, &out);
            }
            out.push(lock);
            return out;
        }
        if self.edit.on {
            let below = if self.edit_rises() {
                self.scene_open(None)
            } else {
                vec![]
            };
            return self.edit_scene(below);
        }
        self.scene_open(keys)
    }

    /// What is there without the lock screen or anything else over it.
    fn scene_open(&mut self, keys: Option<Put>) -> Vec<Put> {
        let (w, h) = (self.w, self.h);
        if self.desk.on && self.window.is_none() {
            let all = Rect::new(0, 0, w, h);
            let app = Put {
                id: Id::App,
                from: all,
                to: all,
            };
            let over = self
                .fly_put()
                .or_else(|| self.shade_put())
                .or(keys)
                .or_else(|| self.desk_put())
                .or_else(|| self.level_put())
                .or_else(|| self.shot_put());
            return [Some(app), over, self.desk_mark()]
                .into_iter()
                .flatten()
                .collect();
        }
        if self.recents.on {
            return self.recents_scene();
        }
        self.scene_below(keys)
    }

    fn scene_below(&mut self, keys: Option<Put>) -> Vec<Put> {
        let (w, h) = (self.w, self.h);
        if let Some(s) = self.slip_alone() {
            return s;
        }
        let shade = self.shade_put();
        let level = if shade.is_none() {
            self.level_put().or_else(|| self.shot_put())
        } else {
            None
        };
        if self.settled() {
            if let Some(s) = self.page_scene() {
                return s;
            }
            let all = Rect::new(0, 0, w, h);
            let app = Put {
                id: Id::App,
                from: all,
                to: all,
            };
            let dialog = self.dialog_put().filter(|_| shade.is_none());
            if let Some(list) = self.settings_list().or_else(|| self.host_list()) {
                let top = shade
                    .or(dialog)
                    .or(level)
                    .or(keys)
                    .or_else(|| self.host_fab());
                return [Some(app), Some(list), top].into_iter().flatten().collect();
            }
            let keys = keys.or_else(|| self.host_fab());
            return [
                Some(app),
                dialog.or(keys),
                shade.or(level).or(keys.filter(|_| dialog.is_some())),
            ]
            .into_iter()
            .flatten()
            .collect();
        }
        let mut out = self.home_scene();
        if self.window.is_some() {
            // A card with round corners: only what fills its place may be below it.
            out.retain(|p| self.solid(p.id));
            out.truncate(2);
            let open = self.window.as_ref().map_or(0.0, |w| w.z.x);
            self.home_nearer(&mut out, open);
            out.extend(self.window_put());
            return out;
        }
        if let Some(top) = shade.or(keys) {
            out.retain(|p| !matches!(p.id, Id::Thumb | Id::Over));
            out.truncate(2);
            out.push(top);
        }
        if let Some(l) = level
            && !out.iter().any(|p| matches!(p.id, Id::Pages | Id::Over))
        {
            out.retain(|p| p.id != Id::Thumb);
            // The upper two layers may not overlap unless one is solid.
            let clear = out
                .last()
                .is_none_or(|p| self.solid(p.id) || p.to.clip(&l.to).empty());
            if out.len() < 3 && clear {
                out.push(l);
            }
        }
        out
    }

    /// Something lies over the pages: a menu, a folder or an icon, also on its way out.
    fn has_over(&self) -> bool {
        self.over != Over::None || self.moves.fading || self.moves.land.is_some()
    }

    /// Whether nothing shines through this layer. The display must know: see the top of this file.
    pub fn solid(&self, id: Id) -> bool {
        self.layers[id as usize].opaque && !(id == Id::App && self.moves())
            || id == Id::Sheet && self.square && self.sheet.x >= self.h as f32 && !self.blurs()
    }

    fn home_scene(&mut self) -> Vec<Put> {
        let (w, h) = (self.w, self.h);
        let up = self.sheet.x.round() as i32;
        let mut out = Vec::with_capacity(3);
        let full = up >= h;
        let over = self.has_over();
        let blur = self.blurs() && up > 0;
        if up == 0 {
            self.behind_ok = false;
        } else if blur && !self.behind_ok {
            self.snap_behind();
        }
        if full {
            // The list fills the screen: what is below needn't be there at all.
            let y = self.roll.x.round() as i32;
            let (head, foot) = (self.d.head, self.foot());
            let low = h - foot;
            if foot > 0 && !blur {
                // The buttons are the home screen's.
                out.push(Put {
                    id: Id::Base,
                    from: Rect::new(0, low, w, foot),
                    to: Rect::new(0, low, w, foot),
                });
            }
            if blur {
                out.push(Put {
                    id: Id::Behind,
                    from: Rect::new(0, h, w, h),
                    to: Rect::new(0, 0, w, h),
                });
            }
            if y == 0 {
                out.push(Put {
                    id: Id::Sheet,
                    from: Rect::new(0, 0, w, low),
                    to: Rect::new(0, 0, w, low),
                });
            } else {
                // Pulled past an end: the picture stays and the edge shows the list's own colour.
                let y0 = y.clamp(0, self.roll.max as i32);
                let far = (h - head) / 3;
                let shift = (y0 - y).clamp(-far, far);
                let (a, b) = (shift.max(0), shift.min(0));
                out.push(Put {
                    id: Id::Sheet,
                    from: Rect::new(0, y0 + head - b.min(0), w, low - head - a + b),
                    to: Rect::new(0, head + a, w, low - head - a + b),
                });
                out.push(Put {
                    id: Id::Sheet,
                    from: Rect::new(0, 0, w, head),
                    to: Rect::new(0, 0, w, head),
                });
            }
            if !over && self.roll.max > 0.0 && out.len() < 3 {
                let t = self.layers[Id::Thumb as usize].s.bounds();
                let part = (self.roll.x / self.roll.max).clamp(0.0, 1.0);
                let y = head + (part * (low - head - t.h) as f32) as i32;
                out.push(Put {
                    id: Id::Thumb,
                    from: t,
                    to: Rect::new(w - t.w, y, t.w, t.h),
                });
            }
        } else {
            out.push(Put {
                id: Id::Base,
                from: Rect::new(0, 0, w, h),
                to: Rect::new(0, 0, w, h),
            });
            let x = self.page.x.round() as i32 - self.first as i32 * w;
            let room = (h - up - self.d.pages.y).clamp(0, self.d.pages.h);
            let below = self.flat.is_some() && self.above_home();
            let from = Rect::new(x, 0, w, if below { 0 } else { room });
            let seen = from.clip(&self.layers[Id::Pages as usize].s.bounds());
            if !seen.empty() {
                out.push(Put {
                    id: Id::Pages,
                    from: seen,
                    to: Rect::new(seen.x - x, self.d.pages.y, seen.w, seen.h),
                });
            }
            if blur && !over {
                // The home screen as taken, sharp above the list and blurred under it.
                out.clear();
                if up < h {
                    out.push(Put {
                        id: Id::Behind,
                        from: Rect::new(0, 0, w, h - up),
                        to: Rect::new(0, 0, w, h - up),
                    });
                }
                out.push(Put {
                    id: Id::Behind,
                    from: Rect::new(0, 2 * h - up, w, up),
                    to: Rect::new(0, h - up, w, up),
                });
            }
            let list = up - self.foot();
            if list > 0 && out.len() + (over as usize) < 3 {
                let at = self.roll.x.round().clamp(0.0, self.roll.max) as i32;
                if at > 0 && !self.stamped {
                    // Closing from the middle of the list: its top goes along with it.
                    let r = Rect::new(0, at, w, self.d.head);
                    let mut old = Surface::new(r.w, r.h);
                    old.draw(&self.layers[Id::Sheet as usize].s, r, 0, 0, 1.0);
                    self.draw_head(at);
                    (self.stamped, self.unstamped) = (true, Some((at, old)));
                    self.drew(Id::Sheet, r);
                }
                out.push(Put {
                    id: Id::Sheet,
                    from: Rect::new(0, at, w, list),
                    to: Rect::new(0, h - up, w, list),
                });
            }
        }
        if over {
            let o = self.over_at;
            let z = self.zoom.x;
            let at = |p: i32, size: i32, c: f32| (c + (p as f32 - c) * z, size as f32 * z);
            let ((x, w0), (y, h0)) = (
                at(o.x, o.w, self.over_from.0),
                at(o.y, o.h, self.over_from.1),
            );
            // Less than a pixel wider or narrower counts as there: a tall one would still be a pixel too high.
            let to = if w0 as i32 == o.w {
                Rect::new(x as i32, y as i32, o.w, o.h)
            } else {
                Rect::new(x as i32, y as i32, w0 as i32, h0 as i32)
            };
            let all = Rect::new(0, 0, o.w, o.h);
            if to.w == o.w {
                let c = to.clip(&Rect::new(0, 0, w, h));
                if !c.empty() {
                    out.push(Put {
                        id: Id::Over,
                        from: Rect::new(c.x - to.x, c.y - to.y, c.w, c.h),
                        to: c,
                    });
                }
            } else {
                out.push(Put {
                    id: Id::Over,
                    from: all,
                    to,
                });
            }
            // The app list needs two layers when it is scrolled, and the menu is the third.
        }
        out
    }

    /// Puts the layers together without any hardware.
    pub fn compose(&mut self, on: &mut Surface) {
        let scene = self.scene();
        self.snap_for(&scene);
        self.compose_scene(on, &scene);
    }

    pub fn compose_scene(&self, on: &mut Surface, scene: &[Put]) {
        let (all, width) = (on.bounds(), on.w as usize);
        let parts = self.parts(all, scene);
        for (y, line) in (0..).zip(on.px.chunks_exact_mut(width)) {
            compose_row(y, line, &parts);
        }
    }
    /// The same, handing out one row after the other: nothing as large as the screen is needed for it.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn compose_rows(&self, w: i32, h: i32, scene: &[Put], mut put: impl FnMut(i32, &[u32])) {
        let parts = self.parts(Rect::new(0, 0, w, h), scene);
        let mut line = vec![0; w.max(0) as usize];
        for y in 0..h {
            compose_row(y, &mut line, &parts);
            put(y, &line);
        }
    }
    fn parts(&self, all: Rect, scene: &[Put]) -> Vec<Part<'_>> {
        let one = |p: &Put| {
            let l = &self.layers[p.id as usize];
            Part::new(&l.s, p, all, self.solid(p.id) && l.opaque)
        };
        scene.iter().filter_map(one).collect()
    }

    /// Gives back what only the last movement needed. It is drawn again when something moves next, as it is
    /// every time.
    fn trim(&mut self) {
        if self.widgets.gallery && self.front() != Some("@prefs") {
            self.widgets.gallery = false;
            self.signs.clear();
        }
        let mut idle = vec![];
        if !self.opened() && self.sheet.x == 0.0 {
            // The home screen as the app list blurs it, twice as high as the screen.
            self.behind_ok = false;
            idle.push(Id::Behind);
        }
        if !self.page_turns() {
            idle.push(Id::Past);
        }
        if self.window.is_none() && !self.recents.on && !self.desk.on && !self.edit.on {
            idle.extend([Id::App, Id::List]);
        }
        for id in idle {
            let l = &mut self.layers[id as usize];
            if l.s.w > 1 {
                l.s = Surface::new(1, 1);
                l.damage.clear();
            }
        }
    }
}

/// One layer of a scene, cut to what can be seen of it.
struct Part<'a> {
    s: &'a Surface,
    from: Rect,
    to: Rect,
    /// What of `to` is on the screen.
    seen: Rect,
    scaled: bool,
    /// Its pixels replace what is below.
    solid: bool,
}
impl<'a> Part<'a> {
    fn new(s: &'a Surface, p: &Put, all: Rect, solid: bool) -> Option<Part<'a>> {
        let scaled = (p.from.w, p.from.h) != (p.to.w, p.to.h);
        let from = p.from.clip(&s.bounds());
        if from.empty() || scaled && from != p.from {
            return None;
        }
        let to = if scaled {
            p.to
        } else {
            Rect::new(p.to.x, p.to.y, from.w, from.h)
        };
        let seen = to.clip(&all);
        (!seen.empty()).then_some(Part {
            s,
            from,
            to,
            seen,
            scaled,
            solid: solid && !scaled,
        })
    }

    fn row(&self, y: i32, line: &mut [u32]) {
        use crate::draw::surface::over;
        let (seen, from, to) = (self.seen, self.from, self.to);
        let out = &mut line[seen.x as usize..][..seen.w as usize];
        let row = |y: i32| &self.s.px[(y * self.s.w) as usize..][..self.s.w as usize];
        if !self.scaled {
            let src = &row(from.y + y - to.y)[(from.x + seen.x - to.x) as usize..][..out.len()];
            if self.solid {
                return out.copy_from_slice(src);
            }
            for (d, &p) in out.iter_mut().zip(src) {
                match p >> 24 {
                    0 => {}
                    255 => *d = p,
                    _ => *d = over(p, *d),
                }
            }
            return;
        }
        let sx = ((from.w as i64) << 16) / to.w as i64;
        let sy = ((from.h as i64) << 16) / to.h as i64;
        let src = row(from.y + (((y - to.y) as i64 * sy + sy / 2) >> 16) as i32);
        let mut at = ((from.x as i64) << 16) + (seen.x - to.x) as i64 * sx + sx / 2;
        for d in out {
            let p = src[(at >> 16) as usize];
            *d = if p >> 24 == 255 { p } else { over(p, *d) };
            at += sx;
        }
    }
}

/// Puts together one row, starting with the uppermost part that hides all below it.
fn compose_row(y: i32, line: &mut [u32], parts: &[Part]) {
    let here = |p: &Part| y >= p.seen.y && y < p.seen.y + p.seen.h;
    let first = parts
        .iter()
        .rposition(|p| p.solid && here(p) && p.seen.w as usize == line.len());
    if first.is_none() {
        line.fill(0xff00_0000);
    }
    for p in parts[first.unwrap_or(0)..].iter().filter(|p| here(p)) {
        p.row(y, line);
    }
}

#[cfg(test)]
#[path = "../tests/launcher.rs"]
mod tests;

/// A speed as the status bar shows it: a number, and its unit below.
fn speed(bytes: f64) -> (String, String) {
    let k = bytes / 1024.0;
    if k < 1000.0 {
        (format!("{}", k.round()), "KB/s".into())
    } else if k < 10.0 * 1024.0 {
        (format!("{:.1}", k / 1024.0), "MB/s".into())
    } else {
        (format!("{}", (k / 1024.0).round()), "MB/s".into())
    }
}
