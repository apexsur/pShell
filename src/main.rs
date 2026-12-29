// SPDX-License-Identifier: AGPL-3.0-or-later
//! Starts the shell: on the real screen, or as pictures for trying it out anywhere.
#![recursion_limit = "256"]
// What only the real screen and system services use.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]
// In a window of another compositor the real screen and the real input devices stay unused.
#![cfg_attr(feature = "nested", allow(dead_code))]
mod apps;
mod config;
mod display;
mod draw;
mod launcher;
mod native;
mod screen;
mod services;
mod tongue;
mod users;

use launcher::{Action, Launcher, Touch};
use std::path::PathBuf;

const HELP: &str = "pshell: an Android-style shell for Linux phones and tablets

  --state DIR        folder with settings.json
  --scale N          pixels per dp (automatic on high-density phone displays)
  --picture FILE     draw the home screen into a PNG and stop; more pictures show the app list and a menu
  --open-settings    open Settings at startup
  --skip-setup       skip first-run setup for this session
  --greeter          be the login screen, started by greetd
  --settings-picture FILE   render and time the native overview offscreen
  --app-picture ID FILE     render settings, calculator or clock
  --open WHAT        something for that app to show, such as a folder
  --hand STEPS       what to do first: tap X,Y; click X,Y,S; hold X,Y; drag X,Y,X,Y; type TEXT; lock; button S; ring NUMBER; sms NUMBER TEXT; wait S
  --size WxH         size of that picture (default 1280x800)
  --seconds N        stop after this long (on a real screen)
  --desktop          windows, a dock and a mouse, for big screens (also with --picture)
  --demo             move by itself and measure the frames
  --dry              don't save changes";

pub struct Options {
    pub state: PathBuf,
    pub scale: f32,
    pub open_settings: bool,
    pub skip_setup: bool,
    /// Only the login screen, started by greetd.
    pub greeter: bool,
    pub settings_picture: bool,
    pub native: String,
    pub what: String,
    pub hand: String,
    pub picture: Option<String>,
    pub size: (i32, i32),
    pub seconds: Option<f64>,
    pub demo: bool,
    pub dry: bool,
    pub desktop: bool,
}

impl Options {
    /// Pixels per dp on a screen of this size, in pixels and, where it is known, in millimetres.
    pub fn display_scale(&self, w: i32, h: i32, mm: Option<(u32, u32)>) -> f32 {
        if self.scale > 0. {
            self.scale
        } else {
            scale_for(w, h, mm)
        }
    }
    /// The same with the display size from the settings.
    pub fn sized(&self, w: i32, h: i32, mm: Option<(u32, u32)>, saved: f32) -> f32 {
        let k = self.display_scale(w, h, mm);
        k * display::size(saved, k, w, h)
    }
}

fn scale_for(w: i32, h: i32, mm: Option<(u32, u32)>) -> f32 {
    let (short, long) = (w.min(h) as f32, w.max(h) as f32);
    let narrow = long >= short * 1.7;
    // Some monitors, and most projectors, tell their shape or nothing instead of their size.
    let inches = |(a, b): (u32, u32)| (a as f32).hypot(b as f32) / 25.4;
    let size = mm.map(inches).filter(|i| (2.0..120.0).contains(i));
    let halves = |k: f32| (k * 2.0).round() / 2.0;
    match size {
        // A desk or a wall: further away than a hand, so everything may be smaller.
        Some(i) if i >= 13.0 && w > h => halves(short.hypot(long) / i / 110.0).clamp(1.0, 3.0),
        // A tablet: 160 dots an inch are one pixel per dp.
        Some(i) if (7.5..13.0).contains(&i) => {
            halves(short.hypot(long) / i / 160.0).clamp(1.0, 3.0)
        }
        // A phone's panel stands upright. One that lies down and says nothing is a monitor.
        None if w > h && narrow => (short / 1080.0).round().clamp(1.0, 3.0),
        _ if narrow && short >= 640.0 => (short / 380.0).round().clamp(2.0, 4.0),
        _ => 1.0,
    }
}

/// A variable of the environment, also by the name it had when this was pShellMaterial.
fn setting(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(format!("PSHELL_{name}"))
        .or_else(|| std::env::var_os(format!("PSHELLMATERIAL_{name}")))
}

fn options() -> Result<Options, String> {
    let home = std::env::var("HOME").unwrap_or_default();
    let state = std::env::var("XDG_STATE_HOME").unwrap_or(format!("{home}/.local/state"));
    let mut o = Options {
        state: native::storage::own(state.into()),
        scale: 0.0,
        picture: None,
        settings_picture: false,
        native: "settings".into(),
        what: String::new(),
        hand: String::new(),
        open_settings: false,
        skip_setup: setting("SKIP_SETUP").is_some_and(|value| !value.is_empty() && value != "0"),
        greeter: false,
        size: (1280, 800),
        seconds: None,
        demo: false,
        dry: false,
        desktop: setting("DESKTOP").is_some_and(|v| v == "1"),
    };
    let mut a = std::env::args().skip(1);
    while let Some(k) = a.next() {
        let mut v = || a.next().ok_or(format!("{k} needs a value"));
        match k.as_str() {
            "--state" => o.state = v()?.into(),
            "--scale" => {
                o.scale = v()?
                    .parse()
                    .ok()
                    .filter(|s| (0.5..=6.0).contains(s))
                    .ok_or("--scale must be between 0.5 and 6")?
            }
            "--open-settings" => o.open_settings = true,
            "--skip-setup" => o.skip_setup = true,
            "--greeter" => o.greeter = true,
            "--open" => o.what = v()?,
            "--hand" => o.hand = v()?,
            "--app-picture" => {
                o.native = v()?;
                o.settings_picture = true;
                o.picture = Some(v()?);
            }
            "--settings-picture" => {
                o.settings_picture = true;
                o.picture = Some(v()?);
            }
            "--picture" => o.picture = Some(v()?),
            "--size" => {
                o.size = v()?
                    .split_once('x')
                    .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
                    .filter(|s| s.0 >= 240 && s.1 >= 240 && s.0 <= 4096 && s.1 <= 4096)
                    .ok_or("--size must look like 1280x800")?
            }
            "--seconds" => o.seconds = Some(v()?.parse().map_err(|_| "--seconds needs a number")?),
            "--demo" => o.demo = true,
            "--dry" => o.dry = true,
            "--desktop" => o.desktop = true,
            _ => return Err(HELP.into()),
        }
    }
    Ok(o)
}

/// The time, the weekday and the date.
pub fn clock(h24: bool, seconds: bool) -> (String, String, String) {
    // The same picture every time, to compare checksums of the screen.
    if std::env::var_os("PSHELL_STILL").is_some() {
        return ("12:00".into(), "Monday".into(), "1 January".into());
    }
    let n = chrono::Local::now();
    (
        n.format(match (h24, seconds) {
            (true, true) => "%H:%M:%S",
            (false, true) => "%-I:%M:%S",
            (true, false) => "%H:%M",
            _ => "%-I:%M",
        })
        .to_string(),
        n.format("%A").to_string(),
        n.format("%-d %B").to_string(),
    )
}

/// The desktop with some windows, then what opens over it. Pictures of our own apps are real ones.
fn desktop_picture(l: &mut Launcher, file: &str, steps: &str) -> Result<(), String> {
    l.set_desktop(true);
    let mut others = screen::trial::Trial::default();
    let save = |l: &mut Launcher, others: &mut screen::trial::Trial, name: &str| {
        others.paint(l);
        let mut s = draw::surface::Surface::new(l.w, l.h);
        l.compose(&mut s);
        s.save(&file.replace(".png", name))
            .map_err(|e| e.to_string())
    };
    if !steps.is_empty() {
        desktop_hand(l, &mut others, steps);
        return save(l, &mut others, ".png");
    }
    for (name, steps) in [
        (".png", "open files;open calculator"),
        ("-start.png", "key 125"),
        ("-apps.png", "key 1;panel apps"),
        ("-tasks.png", "key 1;panel tasks"),
    ] {
        desktop_hand(l, &mut others, steps);
        save(l, &mut others, name)?;
    }
    Ok(())
}

/// Plays a few steps on the desktop: `open APP[,WHAT]`, `move X,Y`, `click X,Y`, `right X,Y`, `drag X,Y,X,Y`,
/// `run COMMAND` (on Linux), `list` (says which windows those have), `wheel N`, `key CODE[,CODE]` (the first ones held), `type TEXT`, `note TITLE,TEXT`, `panel NAME`, `wait S`.
fn desktop_hand(l: &mut Launcher, others: &mut screen::trial::Trial, steps: &str) {
    use launcher::{LEFT, RIGHT};
    static AT: std::sync::Mutex<f64> = std::sync::Mutex::new(1.0);
    let wait = |l: &mut Launcher, others: &mut screen::trial::Trial, s: f64| {
        let mut t = AT.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..(s * 60.0).ceil() as i32 {
            *t += 1.0 / 60.0;
            l.tick(*t, 1.0 / 60.0);
            // In real time, because threads load things meanwhile, and other apps take theirs.
            let ms = if others.paint(l) { 16 } else { 3 };
            std::thread::sleep(std::time::Duration::from_millis(ms));
        }
    };
    wait(l, others, 0.3);
    for step in steps.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (what, with) = step.split_once(' ').unwrap_or((step, ""));
        let n: Vec<f32> = with
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        let press = |l: &mut Launcher, others: &mut screen::trial::Trial, code, x, y| {
            others.obey(l.desk_move(x, y));
            wait(l, others, 0.05);
            if l.mouse_taps() {
                let t = *AT.lock().unwrap_or_else(|e| e.into_inner());
                l.finger(Touch::Down, 0, x, y, t);
                wait(l, others, 0.05);
                l.finger(Touch::Up, 0, x, y, t + 0.05);
            } else {
                others.obey(l.desk_button(code, true));
                wait(l, others, 0.05);
                others.obey(l.desk_button(code, false));
            }
        };
        match (what, &n[..]) {
            ("open", _) => {
                let (id, what) = with.split_once(',').unwrap_or((with, ""));
                l.show(id, what);
            }
            ("run", _) => {
                if let Err(e) = others.run(l, with) {
                    eprintln!("{e}");
                }
            }
            ("list", _) => others.list(),
            ("move", [x, y]) => others.obey(l.desk_move(*x, *y)),
            ("click", [x, y]) => press(l, others, LEFT, *x, *y),
            ("right", [x, y]) => press(l, others, RIGHT, *x, *y),
            ("drag" | "carry", [x, y, x1, y1]) => {
                others.obey(l.desk_move(*x, *y));
                others.obey(l.desk_button(LEFT, true));
                for i in 1..=8 {
                    let p = i as f32 / 8.0;
                    others.obey(l.desk_move(x + (x1 - x) * p, y + (y1 - y) * p));
                    wait(l, others, 0.02);
                }
                if what == "drag" {
                    others.obey(l.desk_button(LEFT, false));
                }
            }
            ("wheel", [n]) => others.obey(l.desk_wheel(*n, 0.0)),
            ("key", codes) => {
                codes.iter().for_each(|c| l.hard_key(*c as u16, 1));
                codes.iter().rev().for_each(|c| l.hard_key(*c as u16, 0));
            }
            ("type", _) => l.desk_write(with),
            ("note", _) => {
                let (title, body) = with.split_once(',').unwrap_or((with, ""));
                l.note(launcher::Note {
                    id: title.len() as u32 + 1,
                    app: "Messages".into(),
                    from: "messages".into(),
                    title: title.into(),
                    body: body.into(),
                    opens: false,
                    urgent: false,
                });
            }
            ("panel", _) => l.desk_panel(with),
            ("wait", [s]) => wait(l, others, *s as f64),
            _ => eprintln!("no such step: {step}"),
        }
        wait(l, others, 0.5);
    }
}

fn pictures(l: &mut Launcher, file: &str) -> Result<(), String> {
    let mut t = 1.0;
    let shot = |l: &mut Launcher, name: &str, wait: f32, t: &mut f64| {
        for _ in 0..(wait * 60.0) as i32 {
            *t += 1.0 / 60.0;
            l.tick(*t, 1.0 / 60.0);
        }
        let mut s = draw::surface::Surface::new(l.w, l.h);
        l.compose(&mut s);
        s.save(&file.replace(".png", name))
            .map_err(|e| e.to_string())
    };
    let (w, h) = (l.w as f32, l.h as f32);
    shot(l, ".png", 0.0, &mut t)?;
    l.touch(Touch::Down, w * 0.6, h * 0.4, t);
    shot(l, "-menu.png", 1.0, &mut t)?;
    l.touch(Touch::Up, w * 0.6, h * 0.4, t);
    l.home();
    l.open_dress();
    shot(l, "-icons.png", 1.0, &mut t)?;
    l.home();
    l.touch(Touch::Down, w * 0.5, h * 0.9, t);
    for i in 0..20 {
        l.touch(
            Touch::Move,
            w * 0.5,
            h * (0.9 - i as f32 * 0.025),
            t + i as f64 / 60.0,
        );
    }
    t += 0.5;
    shot(l, "-opening.png", 0.0, &mut t)?;
    l.touch(Touch::Move, w * 0.5, h * 0.2, t);
    l.touch(Touch::Up, w * 0.5, h * 0.2, t);
    shot(l, "-apps.png", 1.0, &mut t)?;
    l.show_keys(launcher::Typing::Search);
    shot(l, "-search.png", 1.0, &mut t)?;
    l.home();
    l.set_system(launcher::System {
        torch: None,
        can_sleep: true,
        can_warm: true,
        can_see: true,
        wifi: Some(true),
        network: "Example".into(),
        bluetooth: Some(false),
        airplane: None,
        brightness: Some(0.6),
        volume: Some(0.35),
        gadget: String::new(),
        display: Default::default(),
    });
    for i in 1..4 {
        l.note(launcher::Note {
            id: i,
            app: "Messages".into(),
            from: String::new(),
            title: "Ana".into(),
            body: "See you at eight?".into(),
            opens: false,
            urgent: false,
        });
    }
    l.touch(Touch::Down, w * 0.5, 2.0, t);
    l.touch(Touch::Move, w * 0.5, 60.0, t);
    l.touch(Touch::Move, w * 0.5, h, t + 0.1);
    l.touch(Touch::Up, w * 0.5, h, t + 0.5);
    t += 0.5;
    shot(l, "-shade.png", 1.0, &mut t)
}

/// Wayland's socket and many apps need the runtime folder. A login without systemd or elogind (postmarketOS with
/// greetd, say) may leave it out: then make one that only this account can use.
#[cfg(target_os = "linux")]
fn ensure_runtime_dir() {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    if std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|d| std::path::Path::new(&d).is_dir()) {
        return;
    }
    // SAFETY: getuid only reads.
    let uid = unsafe { libc::getuid() };
    let dir = PathBuf::from(format!("/tmp/runtime-{uid}"));
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&dir);
    // Someone else may have made it first: it must be a real folder of ours that nobody else can enter.
    let ours = std::fs::symlink_metadata(&dir)
        .is_ok_and(|m| m.is_dir() && m.uid() == uid && m.mode() & 0o077 == 0);
    if ours {
        // SAFETY: this runs first, before any other thread exists.
        unsafe { std::env::set_var("XDG_RUNTIME_DIR", &dir) };
    }
}

fn run() -> Result<(), String> {
    #[cfg(target_os = "linux")]
    ensure_runtime_dir();
    let o = options()?;
    let cfg = config::Config::load(&o.state.join("settings.json"));
    let apps = apps::all(true);
    if let Some(f) = &o.picture {
        let mut l = Launcher::new(
            o.size.0,
            o.size.1,
            o.sized(o.size.0, o.size.1, None, cfg.num("displaySize")),
            cfg,
            apps,
        )?;
        let (t, d, m) = clock(l.cfg.on("clock24"), l.cfg.on("clockSeconds"));
        l.set_time(&t, &d, &m);
        l.set_status(Some((76, true)), Some(4));
        // Shown only where the status bar is set to show it.
        l.set_speed(356_000.0);
        if o.settings_picture {
            l.set_system(launcher::System {
                can_warm: true,
                can_see: true,
                wifi: Some(true),
                network: "Example".into(),
                bluetooth: Some(true),
                airplane: Some(false),
                brightness: Some(0.65),
                volume: Some(0.42),
                ..Default::default()
            });
            let k = o.display_scale(l.w, l.h, None);
            l.set_display(display::Display {
                sizes: display::sizes(k, l.w, l.h),
                size: l.scale() / k,
                ..Default::default()
            });
            let start = std::time::Instant::now();
            l.show(&o.native, &o.what);
            l.set_rotates();
            if !l.front().is_some_and(|id| id.starts_with('@')) {
                return Err("Native layout unavailable at this size".into());
            }
            eprintln!(
                "{} draw (shell already initialized): {:?}",
                o.native,
                start.elapsed()
            );
            hand(&mut l, &o.hand)?;
            let mut s = draw::surface::Surface::new(l.w, l.h);
            l.compose(&mut s);
            return s.save(f).map_err(|e| e.to_string());
        }
        if o.desktop {
            l.set_system(launcher::System {
                wifi: Some(true),
                network: "Example".into(),
                bluetooth: Some(true),
                brightness: Some(0.65),
                volume: Some(0.42),
                can_sleep: true,
                can_warm: true,
                can_see: true,
                ..Default::default()
            });
            return desktop_picture(&mut l, f, &o.hand);
        }
        return pictures(&mut l, f);
    }
    #[cfg(target_os = "linux")]
    return screen::session::run(&o, cfg, apps);
    #[cfg(not(target_os = "linux"))]
    Err(format!(
        "Only Linux has a screen to run on. Try --picture FILE.\n\n{HELP}"
    ))
}

/// Plays a few steps, for pictures of something further in.
fn hand(l: &mut Launcher, steps: &str) -> Result<(), String> {
    use launcher::{Key, Touch};
    let mut t = 1.0;
    let mut wait = |l: &mut Launcher, s: f64| {
        for _ in 0..(s * 60.0) as i32 {
            t += 1.0 / 60.0;
            l.tick(t, 1.0 / 60.0);
            // In real time, because threads load things meanwhile.
            std::thread::sleep(std::time::Duration::from_millis(4));
        }
        t
    };
    wait(l, 1.0);
    for step in steps.split(';').map(str::trim).filter(|s| !s.is_empty()) {
        let (what, with) = step.split_once(' ').unwrap_or((step, ""));
        let n: Vec<f32> = with
            .split(',')
            .filter_map(|v| v.trim().parse().ok())
            .collect();
        match (what, &n[..]) {
            ("wait", [s]) => drop(wait(l, *s as f64)),
            ("tap" | "hold", [x, y]) => {
                let t = wait(l, 0.0);
                l.finger(Touch::Down, 0, *x, *y, t);
                let t = wait(l, if what == "tap" { 0.05 } else { 0.8 });
                l.finger(Touch::Up, 0, *x, *y, t);
                wait(l, 0.6);
            }
            // A tap, and then only this long: for what is on its way.
            ("click", [x, y, s]) => {
                let t = wait(l, 0.0);
                l.finger(Touch::Down, 0, *x, *y, t);
                let t = wait(l, 0.05);
                l.finger(Touch::Up, 0, *x, *y, t);
                wait(l, *s as f64);
            }
            // How full the battery is, whether it charges, and how well Wi-Fi and the network are heard.
            ("status", [n, on, wifi, bars]) => {
                l.set_status(
                    Some((*n as u8, *on > 0.0)),
                    (*wifi > 0.0).then_some(*wifi as u8),
                );
                let bars = (*bars >= 0.0).then_some((*bars as u8, "5G"));
                l.hear(services::line::Heard::Bars(bars));
            }
            // A picture of the screen, as the buttons for it take one.
            ("shot", []) => {
                let pic = std::sync::Arc::new(screen::screenshot::frame(l));
                l.shot_taken(&pic);
                let dir = native::storage::pictures_dir().join("Screenshots");
                let kept = std::fs::create_dir_all(&dir).and_then(|()| {
                    screen::screenshot::save_at(&pic, &dir, "Screenshot", false, true)
                });
                l.screenshot_finished(kept);
            }
            // Down, and it stays there: for what shows while a finger is held.
            ("press", [x, y]) => {
                let t = wait(l, 0.0);
                l.finger(Touch::Down, 0, *x, *y, t);
                wait(l, 0.8);
            }
            ("drag", [x0, y0, x, y]) => {
                let t = wait(l, 0.0);
                l.finger(Touch::Down, 0, *x0, *y0, t);
                for i in 1..=12 {
                    let t = wait(l, 1.01 / 60.0);
                    let k = i as f32 / 12.0;
                    l.finger(Touch::Move, 0, x0 + (x - x0) * k, y0 + (y - y0) * k, t);
                }
                let t = wait(l, 0.0);
                l.finger(Touch::Up, 0, *x, *y, t);
                wait(l, 1.2);
            }
            // Quick, and then only this long. Without a time the finger stays.
            ("flick", [x0, y0, x, y, rest @ ..]) => {
                let t = wait(l, 0.0);
                l.finger(Touch::Down, 0, *x0, *y0, t);
                for i in 1..=8 {
                    let t = wait(l, 1.01 / 60.0);
                    let k = i as f32 / 8.0;
                    l.finger(Touch::Move, 0, x0 + (x - x0) * k, y0 + (y - y0) * k, t);
                }
                if let Some(s) = rest.first() {
                    let t = wait(l, 0.0);
                    l.finger(Touch::Up, 0, *x, *y, t);
                    wait(l, *s as f64);
                }
            }
            // The home button, for this long; twice for the recent apps.
            ("home", [s]) => {
                let t = wait(l, 0.0);
                l.home_button(true, t);
                let t = wait(l, *s as f64);
                l.home_button(false, t);
            }
            ("button", [s]) => {
                let t = wait(l, 0.0);
                l.power_button(true, t);
                let t = wait(l, *s as f64);
                l.power_button(false, t);
            }
            ("music", _) => l.set_media(Some(launcher::Media {
                pos: 80.0,
                len: 210.0,
                title: "Clair de lune".into(),
                artist: "Claude Debussy".into(),
                playing: true,
                art: None,
            })),
            ("note", _) => l.note(launcher::Note {
                id: 77,
                app: "Mail".into(),
                from: String::new(),
                title: "Anna".into(),
                body: "The photos from Saturday are here".into(),
                opens: true,
                urgent: false,
            }),
            // Apps in the background, and with a word the menu of the first.
            ("tray", _) => {
                use services::tray::{Item, Row};
                let app = |name: &str| Item {
                    key: format!(":1.5/{name}"),
                    name: name.into(),
                    icon: None,
                    plain: false,
                    calls: false,
                    menu: Some("/Menu".into()),
                };
                l.radio_news(launcher::News::Tray(
                    ["Nextcloud", "Telegram", "Syncthing"].map(app).to_vec(),
                ));
                let row = |(i, text): (usize, &str)| Row {
                    id: i as i32 + 1,
                    text: text.into(),
                    on: i != 2,
                    tick: (i == 1).then_some(true),
                    more: i == 3,
                };
                let names = [
                    "Synchronise now",
                    "Pause sync",
                    "No recent changes",
                    "Account",
                ];
                let more = ["Settings", "Help", "Quit"];
                let rows = names.into_iter().chain(more).enumerate().map(row);
                l.radio_news(launcher::News::Rows(
                    app("Nextcloud").key,
                    0,
                    rows.collect(),
                ));
            }
            ("widgets", _) => {
                l.widget_picker();
                wait(l, 1.0);
            }
            ("icons", _) => {
                l.open_dress();
                wait(l, 1.0);
            }
            ("clock", _) => l.set_time("14:35", "Monday", "14 December"),
            ("lock", _) => l.lock_now(),
            ("recents", _) => l.open_recents(),
            ("greet", _) => l.greet(
                ["Ana", "Rui"]
                    .map(|n| users::people::Person {
                        name: n.to_lowercase(),
                        full: n.into(),
                        me: false,
                    })
                    .to_vec(),
            ),
            ("show", _) => {
                l.show(with, "");
                wait(l, 1.0);
            }
            // As if the radios had looked around.
            ("around", _) => {
                let nets = services::wifi::look(false).unwrap_or_default();
                l.radio_news(launcher::News::Nets(nets));
                let all = services::blue::look(false).unwrap_or_default();
                l.radio_news(launcher::News::Gadgets(all));
                wait(l, 0.1);
            }
            // As if a modem said so.
            ("ring", _) => {
                l.hear(services::line::Heard::Modem(true));
                l.hear(services::line::Heard::Call {
                    number: with.into(),
                    incoming: true,
                    state: services::line::State::Incoming,
                });
                wait(l, 0.6);
            }
            ("sms", _) => {
                let (number, text) = with.split_once(' ').unwrap_or((with, ""));
                l.hear(services::line::Heard::Sms {
                    number: number.into(),
                    text: text.into(),
                    at: services::line::now(),
                });
            }
            ("type", _) => {
                for c in with.chars() {
                    l.typed(Key::Char(c));
                }
                wait(l, 0.3);
            }
            _ => return Err(format!("{step}: not a step")),
        }
    }
    Ok(())
}

/// Saves what the launcher changed.
pub fn act(l: &Launcher, a: Action, dry: bool) {
    match a {
        Action::Save(_) if dry => {}
        Action::Save(keys) => {
            if let Err(e) = l.cfg.save(&keys) {
                eprintln!("could not save the home screen: {e}");
            }
        }
        _ => {}
    }
}

/// Has freed memory go back to the system. The C library keeps it, for each thread on its own, which is ten megabytes
/// with the driver of a graphics chip.
#[cfg(all(target_os = "linux", target_env = "gnu"))]
fn thrifty() {
    // SAFETY: only sets numbers, before there are other threads.
    unsafe {
        libc::mallopt(libc::M_ARENA_MAX, 1);
        libc::mallopt(libc::M_TRIM_THRESHOLD, 1 << 16);
        libc::mallopt(libc::M_MMAP_THRESHOLD, 1 << 16);
    }
}

fn main() {
    services::fonts::begin();
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    thrifty();
    // Only threads that work for an app may fail. Anything else ends the shell, so that it is started again.
    let say = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |p| {
        say(p);
        if std::thread::current().name() != Some(native::WORK) {
            std::process::abort();
        }
    }));
    if let Err(e) = run() {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::scale_for;

    #[test]
    fn sizes_of_screens() {
        // Phones: an iPhone 5, a PinePhone, and one with 1080 pixels across.
        assert_eq!(scale_for(640, 1136, Some((50, 89))), 2.0);
        assert_eq!(scale_for(720, 1440, Some((68, 136))), 2.0);
        assert_eq!(scale_for(1080, 2400, Some((68, 151))), 3.0);
        assert_eq!(scale_for(1080, 2400, None), 3.0);
        // Tablets: the Xoom, and two with finer panels.
        assert_eq!(scale_for(1280, 800, Some((217, 136))), 1.0);
        assert_eq!(scale_for(1280, 800, None), 1.0);
        assert_eq!(scale_for(1920, 1200, Some((217, 136))), 1.5);
        assert_eq!(scale_for(1600, 2560, Some((136, 217))), 2.0);
        // Laptops and monitors, which aren't phones although they are as narrow.
        assert_eq!(scale_for(1366, 768, Some((344, 194))), 1.0);
        assert_eq!(scale_for(1920, 1080, Some((527, 296))), 1.0);
        assert_eq!(scale_for(1920, 1080, None), 1.0);
        assert_eq!(scale_for(1920, 1080, Some((294, 165))), 1.5);
        assert_eq!(scale_for(3840, 2160, Some((527, 296))), 1.5);
        assert_eq!(scale_for(3840, 2160, None), 2.0);
        // A projector that says 16:9 instead of a size.
        assert_eq!(scale_for(1920, 1080, Some((16, 9))), 1.0);
    }
}
