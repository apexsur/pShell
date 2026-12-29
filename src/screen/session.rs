// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shell on a real screen, from start to end: one round of the loop looks at the clock, the hands, what the
//! launcher wants done, what the services report and what apps drew, shows a frame, and waits for the next thing.

use crate::display::{self, Display, TRIAL, Trial};
use crate::draw::cursor;
use crate::draw::surface::{Rect, Surface};
use crate::launcher::{Action, Change, Id, LEFT, Launcher, Leave, Media, Mouse, Touch, Typing};
use crate::screen::backlight;
use crate::screen::demo::{Demo, Meter};
use crate::screen::gpu::Live;
#[cfg(not(feature = "nested"))]
use crate::screen::kms::Screen;
#[cfg(feature = "nested")]
use crate::screen::nest::{Inputs, Screen};
use crate::screen::plugs::Plugs;
use crate::screen::screenshot;
use crate::screen::touch::Event;
#[cfg(not(feature = "nested"))]
use crate::screen::touch::Inputs;
use crate::screen::turn::{self, Spin};
use crate::screen::wl::{Look, News, Server};
use crate::services::{
    player,
    portal::{Look as Looks, Portal},
    status::{self, Power, Traffic},
    system::{self, Device, Report},
};
use crate::{Options, act, apps::App, clock, config::Config};
use std::io;
use std::os::fd::AsRawFd;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::time::{Duration, Instant, SystemTime};

const RIGHT: u16 = 0x111;

static SHOT: AtomicBool = AtomicBool::new(false);
extern "C" fn shot(_: libc::c_int) {
    SHOT.store(true, Relaxed);
}

/// What the Music app plays, for the shade, while it has a song.
fn ours() -> Option<Media> {
    if !player::started() {
        return None;
    }
    let s = player::state();
    let song = s.song()?;
    Some(Media {
        title: song.title.clone(),
        artist: song.artist.clone(),
        playing: s.playing,
        art: None,
        pos: s.pos,
        len: s.len,
    })
}

/// How the device is held.
struct Hold {
    /// The quarter turn the sensor last told of, or more than 3 when there is nothing new.
    now: Arc<AtomicU8>,
    /// Whether anybody wants to know. None without a sensor.
    follow: Option<Arc<AtomicBool>>,
}

/// Pictures of the screen: which are wanted, and the one being written.
#[derive(Default)]
struct Shots {
    take: bool,
    /// For developers, into the runtime folder.
    debug: bool,
    saving: Option<(bool, std::thread::JoinHandle<io::Result<PathBuf>>)>,
}

/// How long a window is waited for that is to come to the front by itself.
const SOON: Duration = Duration::from_secs(8);

struct Session<'a> {
    o: &'a Options,
    screen: Screen,
    plugs: Option<Plugs>,
    /// The mode of the display has to be looked at again, and one that waits for somebody to confirm it.
    again: bool,
    trial: Option<Trial>,
    l: Launcher,
    /// The server for other apps. The login screen has none: nobody is logged in yet.
    apps: Option<Server>,
    /// What the chip shows of the app in front, straight from the app's own memory. Its layer has an older picture then.
    live: Option<Live>,
    /// The app whose picture is on the layer, all of it.
    copied: Option<String>,
    /// It was started as a desktop, whatever the settings say, and nobody turned that off since.
    as_desktop: bool,
    device: Device,
    /// The app that was started last, and the one whose window is to come to the front by itself, or any.
    started: Option<(String, Instant)>,
    awaits: Option<(Option<String>, Instant)>,
    /// Tells other programs of the shell's looks.
    portal: Option<Portal>,
    inputs: Inputs,
    events: Vec<Event>,
    mouse_down: bool,
    /// There is a mouse and it was used last, not a finger. And it says where it is, not how far it went.
    mouse: bool,
    absolute: bool,
    hold: Hold,
    eye: Option<crate::screen::eye::Eye>,
    spin: Option<Spin>,
    shots: Shots,
    /// The settings file, and when it was last written as far as we know.
    file: PathBuf,
    saved: Option<SystemTime>,
    /// What other players say over MPRIS; the Music app's own player comes first.
    mpris: Option<Media>,
    traffic: Traffic,
    start: Instant,
    /// When apps were last told that they may draw.
    drawn: f64,
    /// When to look at the clock, and at what changes slowly.
    minute: f64,
    slow: f64,
    /// Whether the charger is in.
    power: Power,
    /// The folders of installed programs as they were read, as they were last, and when to look again.
    folders: (crate::apps::Stamp, crate::apps::Stamp, f64),
    reads: Option<std::thread::JoinHandle<Vec<crate::apps::App>>>,
    /// When the last frame was, and whether things still move, there is something new, or the display is busy.
    last: f64,
    moving: bool,
    /// How warm the screen is, and since when.
    warm: (f32, f64),
    dirty: bool,
    waiting: bool,
    /// When the display last took a frame.
    given: f64,
    demo: Option<Demo>,
    meter: Meter,
}

/// Whether the loop goes on.
#[derive(PartialEq)]
enum Next {
    On,
    /// The time is over, or the demo.
    End,
    /// Whoever started the session shows the login screen again.
    LogOut,
}

pub fn run(o: &Options, cfg: Config, apps: Vec<App>) -> Result<(), String> {
    let mut s = Session::new(o, cfg, apps)?;
    loop {
        match s.round()? {
            Next::On => s.wait()?,
            Next::End => break,
            Next::LogOut => return Ok(()),
        }
    }
    s.screen.light(true);
    if s.warm.0 > 0.0 {
        let _ = s.screen.warm(0.0);
    }
    s.meter.report(s.now() - 1.0);
    Ok(())
}

impl<'a> Session<'a> {
    fn new(o: &'a Options, cfg: Config, apps: Vec<App>) -> Result<Session<'a>, String> {
        // Before the screen, so that no change after it is missed.
        let mut plugs = Plugs::new();
        let mut screen = Screen::wait(plugs.as_mut(), &cfg.all["modes"])?;
        // The one before may have ended while the screen slept. The output itself is on since the line above.
        if !cfg!(feature = "nested") {
            backlight::set(backlight::ALL.as_ref(), true);
        }
        let scale = scale_of(o, &screen);
        let size = display::size(cfg.num("displaySize"), scale, screen.w, screen.h);
        crate::services::fonts::settle(cfg.str("font"));
        let mut l = Launcher::new(screen.w, screen.h, scale * size, cfg, apps)?;
        // Windows, a taskbar and a mouse, for big screens.
        let as_desktop = o.desktop && !o.greeter;
        if as_desktop {
            // As if it were set, so that the switch shows it and turns it off.
            l.cfg.all.insert("desktop".into(), true.into());
        }
        let desktop = !o.greeter && l.cfg.on("desktop");
        if desktop {
            l.set_desktop(true);
        }
        l.set_can_warm(screen.warms());
        #[cfg(feature = "nested")]
        {
            l.chip = screen.blurs();
        }
        if o.greeter {
            l.greet(crate::users::people::everyone());
        } else if !o.dry {
            theme_others(&l);
        }
        l.lock_at_start();
        let now = Arc::new(AtomicU8::new(u8::MAX));
        let held = now.clone();
        // The compositor around a window turns it already.
        let follow = if cfg!(feature = "nested") {
            None
        } else {
            turn::watch(move |n| held.store(n, Relaxed))
        };
        if follow.is_some() {
            l.set_rotates();
            // As it was left, until the sensor says more.
            let n = (l.cfg.num("turned") as u8).min(3);
            if n > 0 {
                screen.turn = screen.turned(n, &l.cfg);
                let (w, h) = screen.turn.size();
                l.resize(w, h, n);
            }
        }
        let device = Device::new().map_err(|e| e.to_string())?;
        let eye = crate::screen::eye::watch(device.light.clone());
        if let Some(eye) = &eye {
            eye.learned(l.cfg.num("brightBias"));
            l.set_can_see();
        }
        if !o.open_settings || !l.open_settings() {
            device.change(Change::Refresh);
        }
        if !o.greeter && !o.open_settings && !desktop && !l.cfg.on("setupDone") && !o.skip_setup {
            l.show("setup", "");
        }
        // For trying out an app without a hand: opens it at the start, by its id.
        #[cfg(feature = "nested")]
        if let Ok(id) = std::env::var("PSHELL_OPEN") {
            l.show(&id, "");
        }
        let mut apps = if o.greeter {
            None
        } else {
            Server::new(l.w, l.h, l.scale(), area_of(&l))
                .inspect_err(|e| eprintln!("apps can't open: {e}"))
                .ok()
        };
        if let Some(a) = &mut apps {
            a.s.set_scale(l.scale(), size != 1.0);
            if let Action::Board(layout, on) = l.board_told() {
                a.s.set_board(layout, on);
            }
        }
        if desktop && let Some(a) = &mut apps {
            a.s.set_desktop(true, l.desk_bar());
        }
        // A window is a guest: other programs keep to the desktop around it.
        let portal = (!o.greeter && !o.dry && !cfg!(feature = "nested"))
            .then(|| Portal::start(looks(&l), apps.as_ref().map(|a| a.name.clone())));
        // SIGUSR1 keeps the developer preview path in the session runtime folder.
        // SAFETY: the handler only sets a flag.
        unsafe { libc::signal(libc::SIGUSR1, shot as *const () as libc::sighandler_t) };
        let demo = o.demo.then(|| Demo::new(screen.w as f32, screen.h as f32));
        let mut s = Session {
            meter: Meter::new(std::env::var_os("PSHELL_TALK").is_some(), o.demo),
            file: o.state.join("settings.json"),
            o,
            screen,
            plugs,
            again: false,
            trial: None,
            l,
            apps,
            live: None,
            copied: None,
            as_desktop,
            device,
            started: None,
            awaits: None,
            portal,
            inputs: Inputs::new(),
            events: vec![],
            mouse_down: false,
            mouse: false,
            absolute: false,
            hold: Hold { now, follow },
            eye,
            spin: None,
            shots: Shots::default(),
            saved: None,
            mpris: None,
            traffic: Traffic::default(),
            start: Instant::now(),
            drawn: 0.0,
            minute: 0.0,
            slow: 0.0,
            power: Default::default(),
            folders: (crate::apps::stamp(), vec![], 0.0),
            reads: None,
            last: 1.0,
            moving: false,
            warm: (0.0, 0.0),
            dirty: true,
            waiting: false,
            given: 0.0,
            demo,
        };
        s.l.found_home_button(s.inputs.home_button());
        s.l.desk_keyboard(s.inputs.keyboard());
        s.saved = s.written();
        s.show_display();
        Ok(s)
    }

    /// Seconds since the start, which was at 1.
    fn now(&self) -> f64 {
        self.start.elapsed().as_secs_f64() + 1.0
    }
    fn written(&self) -> Option<SystemTime> {
        std::fs::metadata(&self.file)
            .and_then(|m| m.modified())
            .ok()
    }
    fn wants_desktop(&self) -> bool {
        !self.o.greeter && self.l.cfg.on("desktop")
    }

    /// Everything there is to do now.
    fn round(&mut self) -> Result<Next, String> {
        let t = self.now();
        self.shot_saved();
        // A monitor that is pulled out may never say that it showed the last frame.
        self.waiting &= t - self.given < 2.0;
        if t >= self.minute || self.plugs.as_ref().is_some_and(|p| p.power) {
            self.look_around(t);
        }
        let shown = |d: &Demo| d.next >= d.steps.len() && !self.moving;
        if self.o.seconds.is_some_and(|s| t - 1.0 > s) || self.demo.as_ref().is_some_and(shown) {
            return Ok(Next::End);
        }
        #[cfg(feature = "nested")]
        if self.screen.closed() {
            return Ok(Next::End);
        }
        self.trial_ends(t);
        self.plugged();
        self.turn_along(t);
        self.look_at_light();
        self.warm_up(t);
        self.hands(t);
        self.demo_steps(t);
        if self.act() == Next::LogOut {
            return Ok(Next::LogOut);
        }
        self.reports();
        self.serve(t);
        self.mark();
        self.frame(t)?;
        Ok(Next::On)
    }

    // --- the clock, and what is only looked at now and then ---------------

    fn look_around(&mut self, t: f64) {
        let l = &mut self.l;
        let (time, day, date) = clock(l.cfg.on("clock24"), l.cfg.on("clockSeconds"));
        l.set_time(&time, &day, &date);
        let news = self.plugs.as_mut().is_some_and(|p| p.charger());
        if self.power.due(t, news) || t >= self.slow {
            if std::env::var_os("PSHELL_STILL").is_none() {
                l.set_status(self.power.battery(t), status::wifi());
            }
            self.slow = t + 10.0;
            self.remember_bias();
        }
        self.look_at_apps(t);
        if self.written() != self.saved {
            self.settings_changed();
        }
        if player::started() {
            self.l.set_media(ours().or_else(|| self.mpris.clone()));
        }
        if !self.l.cfg.on("netSpeed") {
            self.traffic = Traffic::default();
        } else if let Some(v) = self.traffic.speed(t) {
            self.l.set_speed(v);
        }
        self.minute = t + 1.0;
    }

    /// Programs that were installed or removed: read again on a thread once their folders are quiet.
    fn look_at_apps(&mut self, t: f64) {
        if let Some(job) = self
            .reads
            .take_if(|j| j.is_finished() && self.l.untouched())
            && let Ok(all) = job.join()
        {
            self.l.set_apps(all);
        }
        if self.o.greeter || self.reads.is_some() || t < self.folders.2 {
            return;
        }
        self.folders.2 = t + 2.0;
        let now = crate::apps::stamp();
        let quiet = now == self.folders.1;
        if quiet && now != self.folders.0 {
            self.folders.0 = now;
            self.reads = Some(std::thread::spawn(|| crate::apps::all(true)));
        } else {
            self.folders.1 = now;
        }
    }

    /// Another program wrote the settings file.
    fn settings_changed(&mut self) {
        self.saved = self.written();
        let mut new = Config::load(&self.file);
        if self.as_desktop {
            new.all.insert("desktop".into(), true.into());
        }
        let repaint = self.l.cfg.redraw_needed(&new);
        self.again |= self.l.cfg.all["modes"] != new.all["modes"];
        self.l.cfg = new;
        self.follow_desktop();
        self.follow_size();
        if repaint {
            self.l.reload();
            if let Some(a) = &mut self.apps {
                a.s.all_again();
            }
        }
        self.tell_looks();
    }

    fn tell_looks(&self) {
        if let Some(p) = &self.portal {
            p.tell(looks(&self.l));
        }
    }

    /// Goes over to windows or back, as the settings have it now.
    fn follow_desktop(&mut self) {
        let want = self.wants_desktop();
        if want == self.l.desktop() {
            return;
        }
        self.l.set_desktop(want);
        if let Some(a) = &mut self.apps {
            a.s.set_area(area_of(&self.l));
            a.s.set_desktop(want, self.l.desk_bar());
            if !want {
                // The home screen comes first.
                a.s.go_home();
                self.screen.no_pointer();
            }
            a.s.all_again();
        }
        self.dirty = true;
    }

    // --- the screen itself -------------------------------------------------

    /// A monitor came, went or changed: goes on with the one there is now.
    fn plugged(&mut self) {
        if self.waiting || self.spin.is_some() {
            return;
        }
        #[cfg(feature = "nested")]
        let news = self.screen.resized();
        #[cfg(not(feature = "nested"))]
        let news = self.plugs.as_mut().is_some_and(|p| p.news());
        if !(std::mem::take(&mut self.again) || news) {
            return;
        }
        self.settle();
        let modes = (self.trial.as_ref()).map_or(&self.l.cfg.all["modes"], |t| &t.modes);
        let looked = self.screen.look_again(modes);
        // The new mode was refused, or that display is gone: back to what is saved.
        let s = &self.screen;
        let over = |t: &mut Trial| looked.is_err() || t.failed(&s.name, s.refused);
        if self.trial.take_if(over).is_some() {
            self.again = looked.is_ok();
            let (title, body) = ("Resolution", "The display didn't take it.");
            self.l.local_note("Settings", "prefs", title, body);
        }
        match looked {
            Ok(false) => return self.show_display(),
            Ok(true) => {
                if let Some(a) = self.apps.as_mut().filter(|a| a.s.has_chip()) {
                    a.s.change_chip(self.screen.for_apps());
                }
            }
            Err(e) => {
                // The old one stays, and the next change is another chance.
                eprintln!("{e}");
                return self.show_display();
            }
        }
        self.screen.turn = self.screen.turned(self.l.turn(), &self.l.cfg);
        // Another screen is not warm yet.
        self.warm = (0.0, 0.0);
        self.l.set_can_warm(self.screen.warms());
        self.lay_out();
        self.show_display();
        if self.l.is_dark() {
            // A new mode lights it.
            self.screen.light(false);
        }
    }

    /// Another mode was chosen in Settings. It is only saved once somebody can see it.
    fn try_mode(&mut self, mode: Option<display::Mode>) {
        let (s, saved) = (&mut self.screen, &self.l.cfg.all["modes"]);
        // It gets another chance.
        s.refused = None;
        let modes = display::with(saved, &s.name, mode);
        let new = display::choose(&s.modes, mode, None);
        if s.modes.get(new).is_none_or(|l| l.mode == s.mode()) {
            // Nothing changes that anybody could see.
            return self.keep_modes(modes);
        }
        self.trial = Some(Trial {
            display: s.name.clone(),
            modes,
            until: self.now() + TRIAL,
        });
        self.again = true;
    }
    /// Whether the new mode stays.
    fn end_trial(&mut self, keep: bool) {
        let Some(t) = self.trial.take() else { return };
        if keep {
            self.keep_modes(t.modes);
        } else {
            self.again = true;
            self.show_display();
        }
    }
    fn keep_modes(&mut self, modes: serde_json::Value) {
        self.l.cfg.all.insert("modes".into(), modes);
        act(&self.l, Action::Save(vec!["modes"]), self.o.dry);
        self.saved = self.written();
        self.show_display();
    }
    /// Nobody confirmed the new mode in time. Until then Settings counts the seconds.
    fn trial_ends(&mut self, t: f64) {
        let left = self.trial.as_ref().map(|v| v.left(t));
        match left {
            Some(None) => self.end_trial(false),
            Some(left) if left != self.l.display().left => self.show_display(),
            _ => {}
        }
    }

    /// The scale this screen has by itself, and the step of the display size that was chosen for it.
    fn size(&self) -> (f32, f32) {
        let s = &self.screen;
        let k = scale_of(self.o, s);
        let saved = self.l.cfg.num("displaySize");
        (k, display::size(saved, k, s.w, s.h))
    }
    /// Another display size was chosen.
    fn follow_size(&mut self) {
        let (k, size) = self.size();
        if k * size != self.l.scale() {
            self.settle();
            // It is drawn again in its new size.
            self.screen.no_pointer();
            self.lay_out();
        }
        self.show_display();
    }
    /// Tells Settings what there is to choose from.
    fn show_display(&mut self) {
        let ((k, size), t, s) = (self.size(), self.now(), &self.screen);
        let modes = (self.trial.as_ref()).map_or(&self.l.cfg.all["modes"], |t| &t.modes);
        let all = display::modes(&s.modes);
        self.l.set_display(Display {
            sizes: display::sizes(k, s.w, s.h),
            size,
            mode: display::wish(modes, &s.name)
                .filter(|m| all.contains(m) && s.refused != Some(*m)),
            modes: all,
            left: self.trial.as_ref().and_then(|v| v.left(t)),
        });
    }

    /// Everything gets the size and the scale that the screen has now.
    fn lay_out(&mut self) {
        let (k, size) = self.size();
        let k = k * size;
        let (w, h) = self.screen.turn.size();
        self.l.set_scale(k);
        self.l.resize(w, h, self.screen.turn.n);
        self.all_again();
        if let Some(a) = &mut self.apps {
            a.s.set_scale(k, size != 1.0);
            a.s.set_size(w, h);
            a.s.set_area(area_of(&self.l));
            a.s.set_desktop(self.l.desktop(), self.l.desk_bar());
            a.s.all_again();
        }
        (self.last, self.dirty) = (self.now(), true);
    }

    /// Every layer goes to the display again.
    fn all_again(&mut self) {
        for layer in &mut self.l.layers {
            let b = layer.s.bounds();
            layer.touch(b);
        }
    }

    /// The night light comes and goes slowly, over a second.
    fn warm_up(&mut self, t: f64) {
        let to = self.l.warmth();
        let (now, at) = self.warm;
        if to == now || t - at < 0.03 {
            return;
        }
        let next = now + (to - now).clamp(-0.05, 0.05);
        if let Err(e) = self.screen.warm(next) {
            eprintln!("the colours stay as they are: {e}");
            self.l.set_can_warm(false);
            self.warm = (0.0, t);
            return;
        }
        self.warm = (next, t);
    }

    /// The backlight follows the light around, unless the screen is off.
    fn look_at_light(&mut self) {
        if let Some(eye) = &self.eye {
            eye.follow(self.l.cfg.on("autoBright") && !self.l.is_dark());
        }
    }
    /// Keeps what the slider taught it.
    fn remember_bias(&mut self) {
        let Some(eye) = &self.eye else { return };
        let (now, old) = (eye.bias(), self.l.cfg.num("brightBias"));
        if (now - old).abs() > 0.01 && self.l.cfg.on("autoBright") {
            self.l.cfg.all.insert("brightBias".into(), now.into());
            act(&self.l, Action::Save(vec!["brightBias"]), self.o.dry);
            self.saved = self.written();
        }
    }
    /// The device was turned: so is the picture.
    fn turn_along(&mut self, t: f64) {
        let Some(follow) = &self.hold.follow else {
            return;
        };
        let auto = self.l.cfg.on("autoRotate");
        follow.store(auto && !self.l.is_dark(), Relaxed);
        let n = self.hold.now.load(Relaxed);
        if n > 3 || !auto || self.spin.is_some() || self.waiting || !self.l.calm() {
            return;
        }
        self.hold.now.store(u8::MAX, Relaxed);
        // Nobody holds a phone upside down, and its camera would be in the way.
        let screen = &mut self.screen;
        if n == screen.turn.n || n == 2 && self.l.cfg.str("cutout") != "none" && screen.h > screen.w
        {
            return;
        }
        let (from, to) = (screen.turn, screen.turned(n, &self.l.cfg));
        self.settle();
        let screen = &mut self.screen;
        let mut old = Surface::new(self.l.w, self.l.h);
        self.l.compose(&mut old);
        let (w, h) = to.size();
        self.l.resize(w, h, n);
        screen.turn = to;
        self.all_again();
        if let Some(a) = &mut self.apps {
            a.s.set_size(w, h);
        }
        let mut new = Surface::new(w, h);
        self.l.compose(&mut new);
        if !self.l.is_dark() {
            self.spin = Some(Spin::new(&old, &new, from, to));
        }
        if self.meter.talk {
            eprintln!(
                "{t:.2} turned to {n} in {:.0} ms",
                (self.now() - t) * 1000.0
            );
        }
        self.l.cfg.all.insert("turned".into(), n.into());
        (self.last, self.dirty) = (self.now(), true);
    }

    // --- fingers, mice and keys --------------------------------------------

    fn hands(&mut self, t: f64) {
        #[cfg(feature = "nested")]
        if !self.moving {
            self.screen.fetch_behind(&mut self.l);
        }
        for e in std::mem::take(&mut self.events) {
            // It may be the start of something that moves the app or keeps a small picture of it.
            use Event::{Go, Home, Power, Touch as Finger};
            if matches!(e, Finger(Touch::Down, ..) | Home(_) | Go(_) | Power(_))
                && !self.l.desktop()
            {
                self.settle();
            }
            self.dirty |= self.hand(e, t);
        }
    }

    /// One thing that a hand did. True when there may be something new to show.
    fn hand(&mut self, e: Event, t: f64) -> bool {
        // Without windows the mouse is a finger, and a ring shows where.
        let taps = self.l.mouse_taps();
        let l = &mut self.l;
        // A window has no power button, so a touch wakes it.
        #[cfg(feature = "nested")]
        if l.is_dark() {
            if let Event::Touch(Touch::Down, ..) | Event::Key(_, 1) = e {
                l.power_button(true, t);
                l.power_button(false, t);
            }
            return true;
        }
        // Only a mouse wakes a dark screen by itself. For fingers there is a setting, and keys see to it themselves.
        let mouse = matches!(
            e,
            Event::Move(..) | Event::Click(..) | Event::Wheel(..) | Event::Pointer(..)
        );
        if !l.hand_at(t, mouse) {
            return true;
        }
        match e {
            Event::Touch(..) if self.spin.is_some() => {}
            Event::Touch(what, id, x, y) if !taps && !self.absolute => {
                let (x, y) = self.screen.turn.touch(x, y);
                self.mouse = false;
                let acts = l.desk_finger(what, id, x, y);
                self.desk_do(acts);
            }
            // A virtual machine's pointer is a mouse with one button.
            Event::Touch(what, _, x, y) if !taps => {
                let (x, y) = self.screen.turn.touch(x, y);
                let mut acts = l.desk_move(x, y);
                match what {
                    Touch::Down => acts.extend(l.desk_button(LEFT, true)),
                    Touch::Up | Touch::Cancel => acts.extend(l.desk_button(LEFT, false)),
                    Touch::Move => {}
                }
                self.desk_do(acts);
            }
            Event::Touch(what, id, x, y) => {
                let (x, y) = self.screen.turn.touch(x, y);
                if self.meter.talk && what != Touch::Move {
                    eprintln!("{t:.2} {what:?} {id} {x:.0},{y:.0} {}", l.state());
                }
                l.finger(what, id, x, y, t);
            }
            Event::Move(dx, dy) if taps => {
                let (x, y) = l.desk_step(dx, dy);
                self.mouse = true;
                if !self.l.desktop() {
                    self.ring(x, y);
                }
                if !self.mouse_down {
                    return false; // the ring is the display's own
                }
                self.l.finger(Touch::Move, 0, x, y, t);
            }
            Event::Click(0x110, down) if taps => {
                let (x, y) = l.desk_cursor();
                (self.mouse, self.mouse_down) = (true, down);
                if !self.l.desktop() {
                    self.ring(x, y);
                }
                let what = if down { Touch::Down } else { Touch::Up };
                self.l.finger(what, 0, x, y, t);
            }
            Event::Click(RIGHT, true) if taps => l.mouse_back(),
            Event::Click(..) if taps => {}
            Event::Wheel(down, right) if taps => {
                if !l.mouse_wheel(down)
                    && let Some(a) = &mut self.apps
                {
                    let (x, y) = l.desk_cursor();
                    a.s.pointer_on(0, x, y);
                    a.s.pointer_wheel(down, right);
                    a.s.pointer_away();
                }
            }
            Event::Move(dx, dy) => {
                self.mouse = true;
                let acts = l.desk_moved_by(dx, dy);
                self.desk_do(acts);
            }
            Event::Click(code, down) => {
                let acts = l.desk_button(code as u32, down);
                self.desk_do(acts);
            }
            Event::Wheel(down, right) => {
                let acts = l.desk_wheel(down, right);
                self.desk_do(acts);
            }
            Event::Pointer(x, y, down) => {
                self.absolute = true;
                if !l.desktop() {
                    self.screen.pointer(x, y, down);
                    return false;
                }
                self.mouse = true;
                let (x, y) = self.screen.turn.touch(x, y);
                let (was_x, was_y) = l.desk_cursor();
                if taps {
                    l.desk_step(x - was_x, y - was_y);
                } else {
                    let acts = l.desk_move(x, y);
                    self.desk_do(acts);
                }
            }
            Event::Volume(by) => l.volume_button(by, t),
            Event::Key(code, v) => l.hard_key(code, v),
            Event::Power(down) => l.power_button(down, t),
            Event::Home(down) => l.home_button(down, t),
            Event::Go(what) => l.key_button(what, t),
        }
        true
    }

    /// Shows where the mouse is, at this place of the shell's picture.
    fn ring(&mut self, x: f32, y: f32) {
        let p = self.screen.turn.place(Rect::new(x as i32, y as i32, 1, 1));
        (self.screen).pointer(p.x as f32, p.y as f32, self.mouse_down);
    }

    /// What the desktop decided about windows and the mouse, done on the server.
    fn desk_do(&mut self, acts: Vec<Mouse>) {
        let Some(a) = &mut self.apps else { return };
        a.s.obey(acts);
    }

    /// The pointer of the desktop, as whatever it is on wants it. The display has a layer for it.
    fn mark(&mut self) {
        if !self.l.desktop() {
            return;
        }
        let k = self.l.scale();
        if !self.mouse || self.l.is_dark() {
            return self.screen.no_pointer();
        }
        let app = self.apps.as_ref().map(|a| &a.s);
        let own = self.l.desk_shape();
        let (key, app) = match (own, app) {
            (Some(s), _) => (s as u64 + 1, None),
            (None, Some(a)) => (1 << 32 | a.look_number() as u64, Some(a)),
            _ => (0, None),
        };
        let draw = || match (own, app.map(|a| a.look())) {
            (None, Some(Look::Picture(s, hot))) => (s, hot),
            (None, Some(Look::Shape(s))) => cursor::picture(s, k),
            (s, _) => cursor::picture(s.unwrap_or_default(), k),
        };
        let (x, y) = self.l.desk_cursor();
        let p = self.screen.turn.place(Rect::new(x as i32, y as i32, 1, 1));
        if !self.screen.point(p.x, p.y, key, draw) {
            self.l.desk_draws_pointer();
        }
    }

    fn demo_steps(&mut self, t: f64) {
        let Some(d) = &mut self.demo else { return };
        while let Some(&(at, what, x, y)) = d.steps.get(d.next).filter(|s| s.0 <= t) {
            self.l.touch(what, x, y, at.max(1.0));
            (d.next, self.dirty) = (d.next + 1, true);
        }
    }

    // --- what the launcher wants done --------------------------------------

    fn act(&mut self) -> Next {
        for a in self.l.actions() {
            if let Action::Leave(w) = a {
                if w == Leave::Out {
                    return Next::LogOut;
                }
                system::leave(w);
                continue;
            }
            if let Some(a) = self.for_apps(a) {
                self.do_it(a);
            }
        }
        Next::On
    }

    /// Passes on what is for other apps, and gives back what isn't.
    fn for_apps(&mut self, a: Action) -> Option<Action> {
        let Some(s) = &mut self.apps else {
            if let Action::Launch(a) = &a {
                self.l.window_gone(&a.id);
            }
            return Some(a);
        };
        match a {
            Action::Launch(a) => {
                // Only now: finding the chip takes memory, and without other apps nobody needs it.
                if !s.s.has_chip() {
                    s.s.offer_chip(self.screen.for_apps());
                }
                self.started = Some((a.id.clone(), Instant::now()));
                if let Err(e) = s.open(&a) {
                    eprintln!("{}: {e}", a.argv.first().unwrap_or(&a.id));
                    self.l.window_gone(&a.id);
                }
            }
            Action::Finger(what, id, x, y) => s.s.finger(what, id, x, y),
            Action::Type(k) => s.s.typed(k),
            Action::Key(code, v) => s.s.hard_key(code, v),
            Action::Board(layout, on) => s.s.set_board(layout, on),
            Action::Back => s.s.back(),
            Action::Home => s.s.go_home(),
            Action::Close(id) => s.s.close_app(&id),
            a => return Some(a),
        }
        None
    }

    fn do_it(&mut self, a: Action) {
        use crate::services::sounds::{Ask, Voice};
        match a {
            Action::Change(Change::Mode(m)) => self.try_mode(m),
            Action::Change(Change::Keep(yes)) => self.end_trial(yes),
            Action::Change(Change::Hear(e)) => {
                let voice = Voice::of(&self.l.cfg, e, true);
                let _ = self.device.sounds.send(Ask::Try(e, voice));
            }
            Action::Change(c) => {
                if let (Change::Brightness(v), Some(eye)) = (c, &self.eye) {
                    eye.corrected(v);
                }
                self.device.change(c)
            }
            Action::Open(p) => system::open_file(&p),
            Action::Run(a) => system::start(&a),
            Action::Sound(e, loud) => {
                let voice = Voice::of(&self.l.cfg, e, loud);
                let _ = self.device.sounds.send(Ask::Play(e, voice));
            }
            Action::Quiet(e) => drop(self.device.sounds.send(Ask::Stop(e))),
            Action::Wake(at) => drop(std::thread::spawn(move || {
                crate::services::alarms::wake(at)
            })),
            Action::Play(what) => self.play(what),
            Action::Seek(to) => self.seek(to),
            Action::Scan(on) => self.device.scan(on),
            Action::Screen(on) => self.screen.light(on),
            Action::Phone(o) => drop(self.device.phone.send(o)),
            Action::Screenshot => self.shots.take = true,
            Action::Copy(p) => {
                if let Some(a) = &mut self.apps {
                    a.s.copy("image/png", p.0);
                }
            }
            Action::NoteOpen(n) => self.device.note(n, true),
            Action::Radio(r) => {
                use crate::services::tray::Ask;
                if let crate::launcher::Radio::Tray(Ask::Open(_) | Ask::Click(..)) = r {
                    // The window it may open is wanted.
                    self.awaits = Some((None, Instant::now()));
                }
                self.device.radio(r);
            }
            Action::NoteGone(n) => self.device.note(n, false),
            a @ Action::Save(_) => {
                if !self.o.greeter && !self.o.dry {
                    theme_others(&self.l);
                }
                self.tell_looks();
                crate::draw::motion::set_scale(self.l.cfg.num("animScale"));
                crate::draw::round::set(self.l.cfg.num("corners"));
                // Whoever turned it off meant it, however it was started.
                self.as_desktop &= self.l.cfg.on("desktop");
                self.follow_desktop();
                self.follow_size();
                // All settings may be as they were at first.
                self.again |= matches!(&a, Action::Save(k) if k.contains(&"modes"));
                act(&self.l, a, self.o.dry);
                self.saved = self.written();
            }
            // The rest is for apps, and there are none.
            _ => {}
        }
    }

    /// To another second of the song.
    fn seek(&mut self, to: f64) {
        if ours().is_some() {
            player::seek(to);
        } else if let Some(p) = self.device.players.clone() {
            std::thread::spawn(move || p.seek(to));
        }
    }
    /// A button of the media controls.
    fn play(&mut self, what: &'static str) {
        if ours().is_some() {
            let s = player::state();
            match what {
                "PlayPause" => player::pause(s.playing),
                "Next" => player::skip(1),
                _ if s.pos > 3.0 => player::seek(0.0),
                _ => player::skip(-1),
            }
        } else if let Some(p) = self.device.players.clone() {
            std::thread::spawn(move || p.act(what));
        }
    }

    // --- what the services report ------------------------------------------

    fn reports(&mut self) {
        let l = &mut self.l;
        for r in self.device.reports.try_iter() {
            match r {
                Report::System(mut s) => {
                    s.brightness = self.device.brightness();
                    l.set_system(s);
                }
                Report::Radio(n) => l.radio_news(n),
                Report::Note(n) => l.note(n),
                Report::Phone(h) => l.hear(h),
                Report::Media(m) => {
                    self.mpris = m;
                    l.set_media(ours().or_else(|| self.mpris.clone()));
                }
                Report::Finger(v) => l.finger_said(v),
                Report::CanSleep(c) => l.set_can_sleep(c),
                Report::Sleeps(going, button) => l.sleeps(going, button),
                Report::NoteGone(n) => l.note_gone(n),
            }
        }
    }

    // --- other apps --------------------------------------------------------

    /// Hears what became of other apps, and draws what they have drawn.
    fn serve(&mut self, t: f64) {
        let (l, waiting) = (&mut self.l, self.waiting);
        let Some(s) = &mut self.apps else {
            // Our own windows are there without the others.
            if l.desktop() && !waiting {
                l.desk_orders();
                self.dirty |= l.desk_paint(&[], &mut |_, _, _| {}).is_some();
            }
            return;
        };
        for n in s.s.news() {
            if self.meter.talk {
                eprintln!("{t:.2} {n:?}");
            }
            match n {
                News::Carry(t) => l.desk_carry(t),
                News::Stretch(t, edges) => l.desk_stretch(t, edges),
                News::Sort(s) => l.set_sort(s),
                News::Keys(on) if l.desktop() => l.desk_wants_keys(on),
                _ if l.desktop() => {}
                News::Ready(a) => {
                    l.window_ready(&a);
                    let wanted = self
                        .awaits
                        .take_if(|w| w.1.elapsed() > SOON || w.0.as_ref().is_none_or(|w| *w == a));
                    if wanted.is_some_and(|w| w.1.elapsed() <= SOON) {
                        l.bring(&a);
                    }
                }
                News::Gone(a) => {
                    // One that was in the background sends a second one away and opens a window itself.
                    let again = (self.started.as_ref())
                        .is_some_and(|s| s.0 == a && s.1.elapsed() < Duration::from_secs(3));
                    if again {
                        self.awaits = Some((Some(a.clone()), Instant::now()));
                    }
                    l.window_gone(&a);
                }
                News::Keys(true) => l.show_keys(Typing::App),
                News::Keys(false) => l.hide_app_keys(),
            }
        }
        if s.s.asks() {
            l.ask();
        }
        s.s.set_area(area_of(l));
        l.keep_awake(s.s.keeps_awake());
        s.s.sweep();
        let live = self.show_live();
        let l = &mut self.l;
        let Some(s) = &mut self.apps else { return };
        if l.desktop() {
            // What happened to the windows may give the next one a turn.
            l.desk_windows(s.s.windows());
            let acts = l.desk_orders();
            if !acts.is_empty() {
                self.desk_do(acts);
            }
        }
        let l = &mut self.l;
        let Some(s) = &mut self.apps else { return };
        if !waiting {
            let mut idle = !live;
            if l.desktop() {
                l.desk_windows(s.s.windows());
                let over = l
                    .desk_live()
                    .filter(|_| self.screen.draws_apps())
                    .and_then(|(id, area)| Some((id, area, s.s.window_parts(id)?)));
                l.desk_leave_out(over.as_ref().map(|o| o.0));
                if self.meter.talk && over.is_some() != self.live.is_some() {
                    eprintln!("the chip draws the window in front: {}", over.is_some());
                }
                self.live = over.map(|(_, area, parts)| Live {
                    area,
                    back: l.background(),
                    parts,
                    below: true,
                });
                self.screen.live(self.live.clone());
                let mut damage = s.s.take_damage();
                self.dirty |= self.live.is_some() && !damage.is_empty();
                damage = l.desk_beyond(damage, t);
                let mut draw = |on: &mut Surface, r, what| s.s.draw_show(on, r, what);
                self.dirty |= l.desk_paint(&damage, &mut draw).is_some();
            } else if l.front().is_some()
                && s.s.dirty()
                && s.s.front_app() == l.front()
                && !l.moves()
            {
                let back = l.background();
                let layer = &mut l.layers[Id::App as usize];
                let drawn = s.s.draw(&mut layer.s, back);
                for &r in &drawn {
                    layer.touch(r);
                }
                for r in drawn {
                    l.under_keys(r);
                }
                self.copied = l.front().map(String::from);
                idle = false;
            }
            if idle && s.s.waiting() && t - self.drawn > 0.015 {
                // Nothing to show for it, but it may go on.
                s.s.frames_done();
                self.drawn = t;
            }
        }
        s.flush();
    }

    /// Shows what the app in front has drawn without copying it, where that is possible. True for something new.
    fn show_live(&mut self) -> bool {
        // The desktop sees to it itself, once it knows where its windows are.
        if self.l.desktop() && self.l.desk_hole().is_some() == self.live.is_some() {
            self.copied = None;
            return false;
        }
        let Some(s) = &mut self.apps else {
            return false;
        };
        let same = s.s.front_app() == self.l.front() && self.l.front().is_some();
        let can = same
            && self.copied.as_deref() == self.l.front()
            && self.screen.draws_apps()
            && self.l.app_rests();
        if !can {
            if !same {
                self.copied = None;
            }
            self.settle();
            return false;
        }
        if self.waiting || !s.s.dirty() {
            return false;
        }
        let Some(parts) = s.s.parts() else {
            self.settle();
            return false;
        };
        s.s.take_damage();
        if self.meter.talk && self.live.is_none() {
            eprintln!("the app's own buffers are on the screen");
        }
        self.live = Some(Live {
            area: area_of(&self.l),
            back: self.l.background(),
            parts,
            below: false,
        });
        self.screen.live(self.live.clone());
        self.dirty = true;
        true
    }
    /// Copies what the chip shows of the app to its layer, for all that needs it there.
    fn settle(&mut self) {
        let Some(Live {
            area, parts, below, ..
        }) = self.live.take()
        else {
            return;
        };
        self.screen.live(None);
        if below {
            // The window comes back into the picture.
            self.l.desk_leave_out(None);
        }
        let Some(a) = &self.apps else { return };
        if below {
            if self.l.desktop() {
                let mut draw = |on: &mut Surface, r, what| a.s.draw_show(on, r, what);
                self.l.desk_paint(&[], &mut draw);
            }
            self.dirty = true;
            return;
        }
        // The app may be drawing into the older ones already.
        let same = a.s.front_app() == self.l.front();
        let parts = same.then(|| a.s.parts()).flatten().unwrap_or(parts);
        let back = self.l.background();
        let begin = Instant::now();
        self.l
            .repaint_app(area, |on| a.s.fetch_all(on, area, back, &parts));
        if self.meter.talk {
            let ms = begin.elapsed().as_secs_f64() * 1000.0;
            eprintln!("the app's picture was copied to its layer in {ms:.1} ms");
        }
        self.dirty = true;
    }

    // --- pictures of the screen --------------------------------------------

    fn shot_saved(&mut self) {
        self.shots.debug |= SHOT.swap(false, Relaxed);
        let Some((debug, work)) = self.shots.saving.take_if(|(_, w)| w.is_finished()) else {
            return;
        };
        let stopped = |_| Err(io::Error::other("screenshot worker stopped"));
        match work.join().unwrap_or_else(stopped) {
            Err(e) if debug => eprintln!("screenshot: {e}"),
            _ if debug => {}
            result => {
                self.l.screenshot_finished(result);
                self.dirty = true;
            }
        }
    }

    fn take_shot(&mut self) {
        let s = &mut self.shots;
        if s.saving.is_some() || self.spin.is_some() || !(s.take || s.debug) {
            return;
        }
        // One that the user wants goes first.
        let debug = !std::mem::take(&mut s.take);
        if debug {
            s.debug = false;
        }
        if !self.l.can_screenshot() {
            return;
        }
        self.settle();
        let image = std::sync::Arc::new(screenshot::frame(&mut self.l));
        if !debug {
            self.l.shot_taken(&image);
            self.dirty = true;
        }
        match std::thread::Builder::new()
            .name(crate::native::WORK.into())
            .spawn(move || screenshot::save(&image, debug))
        {
            Ok(work) => self.shots.saving = Some((debug, work)),
            Err(e) if debug => eprintln!("screenshot: {e}"),
            Err(e) => self.l.screenshot_finished(Err(e)),
        }
    }

    // --- a frame -----------------------------------------------------------

    fn frame(&mut self, t: f64) -> Result<(), String> {
        if !self.l.can_screenshot() {
            (self.shots.take, self.shots.debug) = (false, false);
        }
        if self.waiting {
            return Ok(());
        }
        // In the dark there is nothing to draw for, only the clock goes on.
        if self.l.is_dark() {
            self.l.tick(t, 1.0 / 60.0);
            (self.moving, self.last, self.dirty) = (false, t, true);
            return Ok(());
        }
        let begin = Instant::now();
        let was = self.moving;
        let dt = if was {
            (t - self.last).min(0.1) as f32
        } else {
            1.0 / 60.0
        };
        self.moving = self.l.tick(t, dt);
        self.last = t;
        let rests = if self.live.as_ref().is_some_and(|v| v.below) {
            self.l.desk_live().map(|w| w.0) == self.l.desk_hole()
        } else {
            self.l.app_rests()
        };
        if self.live.is_some() && !rests {
            self.settle();
        }
        self.take_shot();
        if self.spin.is_some() {
            return self.spin_frame(dt, begin);
        }
        let new = |l: &Launcher| l.layers.iter().any(|x| !x.damage.is_empty());
        if !(self.moving || was || self.dirty || new(&self.l)) {
            return Ok(());
        }
        self.waiting |= accepted(self.screen.show(&mut self.l))?;
        self.given = t;
        self.dirty = false;
        self.meter.worked(self.moving, begin);
        if !self.moving {
            // Nothing to hurry for: have the hidden layers ready as well.
            self.screen.prepare(&mut self.l)?;
        }
        Ok(())
    }

    /// One moment of turning.
    fn spin_frame(&mut self, dt: f32, begin: Instant) -> Result<(), String> {
        let Some(s) = &mut self.spin else {
            return Ok(());
        };
        s.step(dt, crate::draw::motion::scale());
        self.waiting |= accepted(self.screen.spin(s))?;
        self.given = self.last;
        self.moving = true;
        let done = s.done();
        self.meter.spun(begin, done);
        if done {
            (self.spin, self.dirty) = (None, true);
        }
        Ok(())
    }

    // --- waiting -----------------------------------------------------------

    /// How long there is nothing to do, in milliseconds, unless something happens.
    fn rest(&self) -> f64 {
        #[cfg(feature = "nested")]
        if self.screen.pending() {
            return 0.0;
        }
        if self.waiting {
            return 100.0;
        }
        if self.moving || self.again {
            return 4.0;
        }
        if self.shots.saving.is_some()
            || self.l.edit_waits()
            || self.l.warmth() != self.warm.0
            || self.apps.as_ref().is_some_and(|a| a.s.waiting())
        {
            return 16.0;
        }
        let step = self.demo.as_ref().and_then(|d| d.steps.get(d.next));
        let next = step.map_or(f64::MAX, |s| s.0).min(self.minute);
        let next = self.trial.as_ref().map_or(next, |v| next.min(v.until));
        ((next - self.now()) * 1000.0).clamp(1.0, 1000.0 * self.l.clock_wait())
    }

    fn wait(&mut self) -> Result<(), String> {
        let one = |fd| libc::pollfd {
            fd,
            events: libc::POLLIN,
            revents: 0,
        };
        let mut fds = vec![one(self.screen.fd()), one(self.device.wake.as_raw_fd())];
        let mut add = |more: &mut dyn Iterator<Item = i32>| {
            let from = fds.len();
            fds.extend(more.map(one));
            from..fds.len()
        };
        let plugs = add(&mut self.plugs.iter().map(|p| p.fd()));
        let apps = add(&mut self.apps.iter_mut().flat_map(|a| a.fds()));
        let inputs = add(&mut self.inputs.fds());
        let rest = self.rest();
        // SAFETY: the list outlives the call and its length is right.
        unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as _, rest as i32) };
        #[cfg(feature = "nested")]
        let news = self.screen.pending() || fds[0].revents != 0;
        #[cfg(not(feature = "nested"))]
        let news = fds[0].revents & libc::POLLIN != 0;
        if news {
            for frame in self.screen.flips()? {
                self.waiting = false;
                if let Some(a) = &mut self.apps {
                    a.s.frames_done();
                    self.drawn = self.start.elapsed().as_secs_f64() + 1.0;
                }
                self.meter.flipped(self.moving, frame);
            }
        }
        #[cfg(feature = "nested")]
        self.screen.take_events(&mut self.events);
        if fds[1].revents != 0 {
            use std::io::Read;
            let mut b = [0; 64];
            while (&self.device.wake).read(&mut b).is_ok_and(|n| n == b.len()) {}
        }
        if fds[plugs].iter().any(|p| p.revents != 0)
            && let Some(p) = &mut self.plugs
        {
            p.read();
        }
        if fds[apps].iter().any(|p| p.revents != 0)
            && let Some(a) = &mut self.apps
        {
            a.read();
        }
        let (w, h) = (self.screen.w, self.screen.h);
        self.inputs.read(&fds[inputs], w, h, &mut self.events);
        self.l.found_home_button(self.inputs.home_button());
        self.l.desk_keyboard(self.inputs.keyboard());
        Ok(())
    }
}

/// Pixels per dp.
fn scale_of(o: &Options, screen: &Screen) -> f32 {
    #[cfg(feature = "nested")]
    if o.scale <= 0.0 {
        return screen.scale();
    }
    o.display_scale(screen.w, screen.h, screen.mm)
}

/// Where apps are: between the bars of a desktop, or all of the screen that the shell doesn't need.
pub(super) fn area_of(l: &Launcher) -> Rect {
    if l.desktop() {
        l.desk_area()
    } else {
        l.app_area()
    }
}

/// Whether the display took a frame. When it was still busy with the last one, that isn't an error.
fn accepted(r: io::Result<()>) -> Result<bool, String> {
    match r {
        Ok(()) => Ok(true),
        Err(e) if e.raw_os_error() == Some(libc::EBUSY) => Ok(false),
        Err(e) => Err(format!("screen: {e}")),
    }
}

/// What the portal says of the shell's looks.
fn looks(l: &Launcher) -> Looks {
    let t = l.theme();
    Looks {
        dark: t.dark,
        accent: t.primary,
    }
}

/// Other programs look like the shell: GTK, Qt and the terminal.
fn theme_others(l: &Launcher) {
    if let Err(e) = crate::apps::terminal::configure(&l.cfg, l.theme()) {
        eprintln!("terminal settings: {e}");
    }
    // A window is a guest: the desktop around it keeps its colours.
    if !cfg!(feature = "nested") {
        crate::apps::theming::follow(&l.cfg);
    }
}
