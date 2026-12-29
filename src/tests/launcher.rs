// SPDX-License-Identifier: AGPL-3.0-or-later
use super::radio::Which;
use super::*;
use std::path::Path;

mod moving;

struct Hand {
    l: Launcher,
    t: f64,
}

fn launcher(w: i32, h: i32, extra: usize, set: &[(&str, serde_json::Value)]) -> Hand {
    let mut c = Config::load(Path::new("/nonexistent"));
    // As on the Xoom, unless a test asks for blur.
    c.all.insert("blur".into(), false.into());
    for (k, v) in set {
        c.all.insert((*k).into(), v.clone());
    }
    let mut apps = crate::apps::all(false);
    for i in 0..extra {
        apps.push(App {
            id: format!("x{i}"),
            name: format!("{}pp {i}", (b'A' + (i % 26) as u8) as char),
            glyph: "apps".into(),
            color: Some(0x336699),
            ..Default::default()
        });
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    Hand {
        l: Launcher::new(w, h, 1.0, c, apps).unwrap(),
        t: 1.0,
    }
}

impl Hand {
    /// Also checks what the hardware needs of every frame.
    fn wait(&mut self, s: f64) {
        for _ in 0..(s * 60.0) as i32 {
            self.t += 1.0 / 60.0;
            self.l.tick(self.t, 1.0 / 60.0);
            if self.l.desktop() {
                self.l.desk_paint(&[], &mut |_, _, _| {});
            }
            let scene = self.l.scene();
            assert!(scene.len() <= 3, "{scene:?}");
            // The first Tegras add up the upper two layers where both are. Allowed only while an icon is carried.
            if let [_, a, b] = scene[..] {
                assert!(
                    a.to.clip(&b.to).empty()
                        || self.l.solid(a.id)
                        || self.l.solid(b.id)
                        || self.l.carried.is_some()
                        || self.l.moves.land.is_some()
                        // Phones that blur have planes that mix properly.
                        || self.l.blurs(),
                    "{scene:?}"
                );
            }
            let screen = Rect::new(0, 0, self.l.w, self.l.h);
            for p in &scene {
                let b = self.l.layers[p.id as usize].s.bounds();
                assert!(
                    !p.from.empty() && p.from.clip(&b) == p.from,
                    "{p:?} outside {b:?}"
                );
                if p.from.w == p.to.w {
                    assert!(p.to.clip(&screen) == p.to, "{p:?}");
                }
                assert!(b.w <= MAX_SIDE && b.h <= MAX_SIDE);
            }
        }
    }
    fn down(&mut self, x: f32, y: f32) {
        self.l.touch(Touch::Down, x, y, self.t);
    }
    fn to(&mut self, (x0, y0): (f32, f32), (x, y): (f32, f32), s: f64) {
        let n = (s * 60.0) as i32;
        for i in 1..=n {
            let k = i as f32 / n as f32;
            self.wait(1.01 / 60.0);
            self.l
                .touch(Touch::Move, x0 + (x - x0) * k, y0 + (y - y0) * k, self.t);
        }
    }
    fn up(&mut self, x: f32, y: f32) {
        self.l.touch(Touch::Up, x, y, self.t);
    }
    fn swipe(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.down(a.0, a.1);
        self.to(a, b, 0.15);
        self.up(b.0, b.1);
    }
    fn tap(&mut self, x: f32, y: f32) {
        self.down(x, y);
        self.wait(0.05);
        self.up(x, y);
    }
    /// The middle of an icon on the current page.
    fn icon(&self, id: &str) -> (f32, f32) {
        let p = self.l.placed.iter().find(|p| p.0 == id).unwrap().1;
        let c = self.l.cell(p);
        (
            c.x as f32 + c.w as f32 / 2.0,
            (self.l.d.pages.y + self.l.icon_top(c) + self.l.d.icon / 2) as f32,
        )
    }
    /// What was opened. The app is gone again right away.
    fn launched(&mut self) -> Vec<String> {
        let native = self
            .l
            .front()
            .and_then(|id| id.strip_prefix('@'))
            .map(String::from);
        self.l.window = None;
        self.l
            .actions()
            .into_iter()
            .filter_map(|a| {
                if let Action::Launch(a) = a {
                    Some(a.id)
                } else {
                    None
                }
            })
            .chain(native)
            .collect()
    }
    fn two_pages(&mut self) {
        self.l.cfg.set_places(&[(
            "notes".into(),
            Place {
                page: 1,
                column: 0,
                row: 0,
            },
        )]);
        self.l.reload();
    }
}

#[test]
fn moving_draws_nothing() {
    for (w, h) in [(1280, 800), (412, 892)] {
        let mut a = launcher(w, h, 90, &[]);
        a.two_pages();
        a.wait(0.2);
        let (w, h) = (w as f32, h as f32);
        let n = a.l.redraws;
        // The app list: up with the finger, a long scroll, and back down from its top.
        a.swipe((w / 2.0, h * 0.55), (w / 2.0, h * 0.1));
        a.wait(1.0);
        assert_eq!(a.l.sheet.x, h);
        a.swipe((2.0, h * 0.8), (2.0, h * 0.3));
        a.wait(3.0);
        assert!(a.l.roll.x > 200.0);
        a.l.roll.to = Some(0.0);
        a.wait(1.0);
        a.swipe((2.0, h * 0.3), (2.0, h * 0.9));
        a.wait(1.0);
        assert_eq!(a.l.sheet.x, 0.0);
        // Except the list's own status bar, when it arrives and when it leaves, and the small arrow above the
        // dock as it bends.
        assert!(
            a.l.redraws - n <= 2 * 28 * w as u64 + 40 * 32 * 16,
            "something was drawn while it only had to move"
        );
        let n = a.l.redraws;
        // Turning the page only draws the dots.
        a.swipe((w * 0.8, h * 0.4), (w * 0.2, h * 0.4));
        a.wait(1.0);
        assert_eq!(a.l.page.x, w);
        assert!(a.l.redraws - n <= 2 * 12 * w as u64, "{}", a.l.redraws - n);
    }
}

#[test]
fn taps_open_apps() {
    let mut a = launcher(1280, 800, 0, &[]);
    let (x, y) = a.icon("clock");
    a.tap(x, y);
    assert_eq!(a.launched(), ["clock"]);
    let r = a.l.dock_cell(0);
    a.tap(r.middle().0, r.middle().1);
    assert_eq!(a.launched(), ["phone"]);
    // A finger that slides off the icon opens nothing.
    a.swipe((x, y), (x + 60.0, y));
    a.wait(0.8);
    assert!(a.launched().is_empty());
    let r = a.l.d.search;
    a.tap(r.middle().0, r.middle().1);
    a.wait(1.0);
    let r = a.l.slot(0);
    a.tap(r.middle().0, r.middle().1);
    assert_eq!(a.launched(), ["calculator"]);
}

#[test]
fn icons_move_into_folders_and_pages() {
    let mut a = launcher(1280, 800, 0, &[]);
    let (from, to) = (a.icon("notes"), a.icon("files"));
    a.down(from.0, from.1);
    a.wait(0.6);
    assert!(matches!(a.l.over, Over::Menu(_)));
    a.to(from, to, 0.5);
    a.up(to.0, to.1);
    assert_eq!(a.l.cfg.folder("folder-1").unwrap().1, ["files", "notes"]);
    assert!(a.l.actions().iter().any(|x| matches!(x, Action::Save(_))));
    // Tapping it opens it, and tapping an app in it starts that app.
    let f = a.icon("folder-1");
    a.tap(f.0, f.1);
    a.wait(0.5);
    let Over::Folder(_, apps) = a.l.over.clone() else {
        panic!("{:?}", a.l.over)
    };
    let (x, y) = apps[1].0.middle();
    a.tap(x + a.l.over_at.x as f32, y + a.l.over_at.y as f32);
    assert_eq!(a.launched(), ["notes"]);
    // Held at the edge it goes to a new page.
    let from = a.icon("clock");
    a.down(from.0, from.1);
    a.wait(0.6);
    a.to(from, (1275.0, 300.0), 0.5);
    a.wait(1.0);
    a.to((1275.0, 300.0), (500.0, 300.0), 0.3);
    a.up(500.0, 300.0);
    a.wait(1.0);
    assert_eq!(
        (a.l.pages, a.l.cfg.place("clock").unwrap().page, a.l.page.x),
        (2, 1, 1280.0)
    );
}

#[test]
fn closing_from_the_middle_of_the_list() {
    let mut a = launcher(412, 892, 90, &[]);
    a.swipe((200.0, 500.0), (200.0, 100.0));
    a.wait(1.0);
    a.swipe((200.0, 700.0), (200.0, 300.0));
    a.wait(3.0);
    a.l.home();
    a.wait(1.5);
    assert_eq!((a.l.sheet.x, a.l.roll.x, a.l.stamped), (0.0, 0.0, false));
}

#[test]
fn many_pages_and_apps() {
    let home: Vec<String> = (0..280).map(|i| format!("x{i}")).collect();
    let mut a = launcher(1280, 800, 600, &[("home", serde_json::json!(home))]);
    assert!(a.l.pages > 5);
    for i in 1..a.l.pages {
        a.swipe((1200.0, 300.0), (200.0, 300.0));
        a.wait(1.2);
        assert_eq!(a.l.page_now(), i);
        assert!(a.l.first <= i && i < a.l.first + a.l.window());
    }
    let r = a.l.slot(a.l.apps.len() - 1);
    assert!(r.y + r.h <= a.l.layers[Id::Sheet as usize].s.h);
}

/// Anything a hand can do, in any order, must not break it.
#[test]
fn random_touches() {
    let mut seed = 7u32;
    let mut r = move |n: i32| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        ((seed >> 8) % n as u32) as i32
    };
    for (w, h) in [(1280, 800), (412, 892)] {
        let mut a = launcher(w, h, 70, &[]);
        a.two_pages();
        for _ in 0..500 {
            let p = (r(w) as f32, r(h) as f32);
            match r(6) {
                0 => a.tap(p.0, p.1),
                1 => a.l.home(),
                n => {
                    let q = (r(w) as f32, r(h) as f32);
                    a.down(p.0, p.1);
                    if n > 3 {
                        a.wait(0.5);
                    }
                    a.to(p, q, 0.1 + r(5) as f64 * 0.1);
                    if r(5) == 0 {
                        a.l.touch(Touch::Cancel, q.0, q.1, a.t)
                    } else {
                        a.up(q.0, q.1)
                    }
                }
            }
            a.wait(r(8) as f64 * 0.05);
        }
        let mut ids = a.l.placed.iter().map(|p| p.0.clone()).collect::<Vec<_>>();
        let n = ids.len();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }
}

#[test]
fn menu_hides_no_icons() {
    // The picture with a menu open is the picture without it, outside the menu.
    let mut a = launcher(1280, 800, 0, &[]);
    a.wait(0.1);
    let shot = |a: &mut Hand| {
        let mut s = Surface::new(1280, 800);
        a.l.compose(&mut s);
        s
    };
    let before = shot(&mut a);
    a.down(900.0, 200.0);
    a.wait(1.0);
    assert!(a.l.flat.is_some());
    let menu = a.l.over_at;
    let with = shot(&mut a);
    a.up(900.0, 200.0);
    let same = |x: &Surface, y: &Surface, but: Rect| {
        (0..x.px.len() as i32)
            .filter(|i| !but.has((i % 1280) as f32, (i / 1280) as f32))
            .all(|i| {
                [0, 8, 16].iter().all(|s| {
                    ((x.px[i as usize] >> s & 255) as i32 - (y.px[i as usize] >> s & 255) as i32)
                        .abs()
                        <= 3
                })
            })
    };
    assert!(same(&before, &with, menu));
    a.tap(20.0, 200.0);
    a.wait(0.5);
    assert!(a.l.flat.is_none() && a.l.over == Over::None);
    assert!(same(&before, &shot(&mut a), Rect::default()));
}

#[test]
fn swiping_up_right_after_sideways() {
    let mut a = launcher(1280, 800, 0, &[]);
    a.swipe((900.0, 300.0), (400.0, 300.0));
    a.wait(0.03);
    assert!(a.l.page.moving());
    a.swipe((900.0, 780.0), (900.0, 200.0));
    a.wait(1.5);
    assert!(a.l.opened() && a.l.page.x % 1280.0 == 0.0);
}

impl Hand {
    fn press(&mut self, x: f32, y: f32) {
        self.l.finger(Touch::Down, 0, x, y, self.t);
        self.wait(0.05);
        self.l.finger(Touch::Up, 0, x, y, self.t);
        self.wait(0.02);
    }
    fn pull(&mut self, a: (f32, f32), b: (f32, f32)) {
        self.l.finger(Touch::Down, 0, a.0, a.1, self.t);
        for i in 1..=10 {
            self.wait(1.01 / 60.0);
            let k = i as f32 / 10.0;
            self.l.finger(
                Touch::Move,
                0,
                a.0 + (b.0 - a.0) * k,
                a.1 + (b.1 - a.1) * k,
                self.t,
            );
        }
        self.l.finger(Touch::Up, 0, b.0, b.1, self.t);
    }
    fn write(&mut self, text: &str) {
        for c in text.chars() {
            let r = self
                .l
                .keys
                .list
                .iter()
                .find(|k| k.1 == Key::Char(c))
                .unwrap()
                .0;
            let (x, y) = r.middle();
            self.press(x, y + self.l.h as f32 - self.l.keys.up.x);
        }
    }
}

#[test]
fn searching() {
    for (w, h) in [(1280, 800), (412, 892)] {
        let mut a = launcher(w, h, 0, &[]);
        a.wait(0.1);
        let (x, y) = a.l.d.search.middle();
        a.press(x, y);
        a.wait(1.5);
        assert!(a.l.opened() && a.l.keys.to == Typing::Search);
        let all = a.l.listed.len();
        a.write("cal");
        assert_eq!(a.l.query, "cal");
        let found: Vec<_> = a.l.listed.iter().map(|i| a.l.apps[*i].id.clone()).collect();
        assert_eq!(found, ["calculator", "calendar"]);
        // The second one is where it is drawn.
        let r = a.l.slot(1);
        a.press(r.middle().0, r.middle().1);
        a.wait(1.5);
        assert_eq!(a.launched(), ["calendar"]);
        a.wait(0.1);
        assert!(a.l.query.is_empty() && a.l.listed.len() == all && !a.l.opened());
        // Enter takes the first, and backspace takes a letter back.
        a.press(x, y);
        a.wait(1.5);
        a.write("calx");
        assert!(a.l.listed.is_empty());
        for k in [Key::Back, Key::Enter] {
            let (x, y) = a.l.keys.list.iter().find(|i| i.1 == k).unwrap().0.middle();
            a.press(x, y + a.l.h as f32 - a.l.keys.up.x);
        }
        assert_eq!(a.launched(), ["calculator"]);
    }
}

#[test]
fn shade() {
    for (w, h) in [(1280, 800), (412, 892)] {
        let mut a = launcher(w, h, 0, &[]);
        a.l.set_system(System {
            wifi: Some(true),
            brightness: Some(0.5),
            volume: Some(0.2),
            ..Default::default()
        });
        a.l.note(Note {
            id: 7,
            app: "Mail".into(),
            from: String::new(),
            title: "Hello".into(),
            body: "There".into(),
            opens: false,
            urgent: false,
        });
        a.wait(0.1);
        a.l.actions();
        // From the status bar, and from the middle of the wallpaper.
        for y in [5.0, 250.0] {
            a.pull((w as f32 * 0.6, y), (w as f32 * 0.6, y + 400.0));
            a.wait(1.0);
            assert_eq!(a.l.shade.open.x, 1.0);
            a.pull((w as f32 * 0.7, 500.0), (w as f32 * 0.7, 100.0));
            a.wait(1.0);
            assert_eq!(a.l.shade.open.x, 0.0);
        }
        a.pull((200.0, 5.0), (200.0, 500.0));
        a.wait(1.0);
        let at = a.l.shade_put().unwrap().to;
        let hit = |a: &Hand, what: shade::Item| {
            let m =
                a.l.shade
                    .hits
                    .iter()
                    .find(|h| h.1 == what)
                    .unwrap()
                    .0
                    .middle();
            (m.0 + at.x as f32, m.1 + at.y as f32)
        };
        let wifi = hit(&a, shade::Item::Wifi);
        a.press(wifi.0, wifi.1);
        assert!(a.l.actions().contains(&Action::Change(Change::Wifi(false))));
        assert_eq!(a.l.system.wifi, Some(false));
        let note = hit(&a, shade::Item::Note(7));
        a.pull(note, (note.0 - 150.0, note.1));
        a.wait(1.0); // it goes the rest of the way by itself
        assert!(a.l.shade.notes.is_empty() && a.l.actions().contains(&Action::NoteGone(7)));
    }
}

#[test]
fn an_app_comes_and_goes() {
    let mut a = launcher(1280, 800, 1, &[]);
    a.l.launch("x0");
    assert!(matches!(a.l.actions()[..], [Action::Launch(_)]));
    a.l.window_ready("x0");
    a.wait(1.0);
    assert!(a.l.settled());
    // Two fingers reach it, the edges and the bars don't.
    a.l.finger(Touch::Down, 0, 600.0, 300.0, a.t);
    a.l.finger(Touch::Down, 1, 700.0, 300.0, a.t);
    a.l.finger(Touch::Up, 1, 700.0, 300.0, a.t);
    a.l.finger(Touch::Up, 0, 600.0, 300.0, a.t);
    assert_eq!(a.l.actions().len(), 4);
    a.pull((3.0, 300.0), (120.0, 300.0));
    assert_eq!(a.l.actions(), [Action::Back]);
    let full = a.l.app_area();
    a.press(1250.0, 790.0);
    a.wait(1.0);
    assert!(a.l.app_area().h < full.h);
    a.write("a");
    assert_eq!(a.l.actions(), [Action::Type(Key::Char('a'))]);
    a.pull((600.0, 798.0), (600.0, 400.0));
    a.wait(1.0);
    assert!(a.l.front().is_none() && a.l.actions() == [Action::Home]);
    assert_eq!(a.l.scene().len(), 2);
}

/// A program in front, on a phone with its strip or with a home button.
fn typing_in(show: &str, nav: &str) -> Hand {
    let set = [("kbdShow", show.into()), ("nav", nav.into())];
    let mut a = launcher(412, 869, 1, &set);
    a.l.desk_keyboard(false);
    a.wait(0.5);
    a.l.launch("x0");
    a.l.window_ready("x0");
    a.wait(1.0);
    a.l.actions();
    a
}

#[test]
fn the_keyboard_can_stay_away() {
    for (show, real, up) in [
        ("always", false, true),
        ("always", true, true),
        ("auto", false, true),
        ("auto", true, false),
        ("never", false, false),
        ("never", true, false),
    ] {
        let mut a = typing_in(show, "swipes");
        a.l.desk_keyboard(real);
        let full = a.l.app_area().h;
        a.l.show_keys(Typing::App);
        a.wait(1.0);
        assert_eq!(a.l.keys.to, Typing::App);
        assert_eq!(a.l.keys.up.x > 0.0, up, "{show} {real}");
        assert_eq!(a.l.app_area().h < full, up, "{show} {real}");
        // Back puts it away first, but only where there is one to see.
        a.l.go(nav::Go::Back);
        a.wait(1.0);
        assert_eq!(a.l.keys.up.x, 0.0);
        assert_eq!(a.l.actions().contains(&Action::Back), !up, "{show} {real}");
    }
}

#[test]
fn a_real_keyboard_comes_and_goes() {
    for (show, down) in [("always", false), ("auto", true)] {
        let mut a = typing_in(show, "swipes");
        let full = a.l.app_area().h;
        a.l.show_keys(Typing::App);
        a.wait(1.0);
        for _ in 0..2 {
            a.l.desk_keyboard(true);
            a.wait(1.0);
            assert_eq!(a.l.keys.up.x == 0.0, down);
            assert_eq!(a.l.app_area().h == full, down);
            assert_eq!(a.l.keys.to, Typing::App);
            a.l.desk_keyboard(false);
            a.wait(1.0);
            assert!(a.l.keys.up.x > 0.0 && a.l.app_area().h < full);
        }
        a.write("a");
        assert_eq!(a.l.actions(), [Action::Type(Key::Char('a'))]);
        // Nothing is typed into: it doesn't come by itself.
        a.l.hide_app_keys();
        a.l.desk_keyboard(true);
        a.l.desk_keyboard(false);
        a.wait(1.0);
        assert_eq!(a.l.keys.up.x, 0.0);
    }
}

#[test]
fn the_keyboard_comes_by_hand() {
    for show in ["always", "auto", "never"] {
        for (way, field) in [
            ("swipes", false),
            ("swipes", true),
            ("key", false),
            ("key", true),
        ] {
            let mut a = typing_in(show, way);
            a.l.desk_keyboard(true);
            if field && show != "always" {
                a.l.show_keys(Typing::App);
                a.wait(0.5);
                assert_eq!(a.l.keys.up.x, 0.0);
            }
            let by_hand = |a: &mut Hand| {
                if way == "key" {
                    a.pull((206.0, 867.0), (206.0, 600.0));
                } else {
                    a.press(390.0, 860.0);
                }
                a.wait(1.0);
            };
            by_hand(&mut a);
            assert!(a.l.keys.up.x > 0.0, "{show} {way} {field}");
            // The field it opened in may ask again.
            a.l.show_keys(Typing::App);
            a.wait(0.5);
            assert!(a.l.keys.up.x > 0.0);
            a.l.actions();
            a.write("a");
            assert_eq!(a.l.actions(), [Action::Type(Key::Char('a'))]);
            if way == "key" {
                a.l.go(nav::Go::Back);
                a.wait(1.0);
            } else {
                by_hand(&mut a);
            }
            assert_eq!(a.l.keys.up.x, 0.0, "{show} {way} {field}");
            // Once only.
            a.l.show_keys(Typing::App);
            a.wait(0.5);
            assert_eq!(a.l.keys.up.x > 0.0, show == "always");
        }
    }
}

#[test]
fn a_password_always_gets_the_keyboard() {
    let (mut a, d) = pinned("lockkeys", 412, 869);
    a.l.cfg.all.insert("kbdShow".into(), "never".into());
    a.l.desk_keyboard(true);
    a.l.lock_now();
    a.wait(0.5);
    a.pull((206.0, 780.0), (206.0, 430.0));
    a.wait(1.0);
    // The account's password instead of the PIN.
    let other = |h: &&(Rect, locker::Press)| matches!(h.1, locker::Press::Other);
    let r = a.l.lock.hits.iter().find(other).unwrap().0;
    a.press(r.middle().0, r.middle().1);
    a.wait(1.0);
    assert!(a.l.locked() && a.l.keys.to == Typing::Lock);
    assert!(a.l.keys.up.x > 0.0);
    a.write("a");
    assert_eq!(a.l.lock.typed, "a");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn our_own_fields_without_the_keyboard() {
    // The app list: a real keyboard searches, and one Back closes it.
    let mut a = launcher(412, 869, 0, &[("kbdShow", "never".into())]);
    a.wait(0.1);
    let (x, y) = a.l.d.search.middle();
    a.press(x, y);
    a.wait(1.5);
    assert!(a.l.opened() && a.l.keys.to == Typing::Search);
    assert_eq!(a.l.keys.up.x, 0.0);
    a.l.hard_key(46, 1);
    assert_eq!(a.l.query, "c");
    a.l.go(nav::Go::Back);
    a.wait(1.0);
    assert!(!a.l.opened());
    // One of our apps closes with one Back too.
    a.l.show("notes", "");
    a.wait(1.0);
    a.l.show_keys(Typing::Native);
    a.wait(0.5);
    assert_eq!(a.l.keys.up.x, 0.0);
    a.l.go(nav::Go::Back);
    a.wait(1.0);
    assert!(a.l.front().is_none());
}

#[test]
fn random_fingers() {
    let mut seed = 12345u64;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    // Programs in the dock, where fingers find them: our own apps need no launching.
    let dock = serde_json::json!(["x0", "x1", "x2", "x3", "x4", "x5"]);
    let mut a = launcher(1280, 800, 40, &[("dock", dock)]);
    let (mut opened, mut pulled, mut typed) = (0, 0, 0);
    for i in 0..4000 {
        let id = rnd(3) as i32;
        let what = [
            Touch::Down,
            Touch::Move,
            Touch::Move,
            Touch::Up,
            Touch::Cancel,
        ][rnd(5) as usize];
        let y = if rnd(4) == 0 {
            [2.0, 795.0][rnd(2) as usize]
        } else {
            rnd(800) as f32
        };
        if rnd(3) == 0 {
            a.press(rnd(1280) as f32, y);
        }
        a.l.finger(what, id, rnd(1280) as f32, y, a.t);
        a.wait(rnd(8) as f64 * 0.05);
        // The shade has a button for that, and random fingers rarely swipe it open again.
        if a.l.locked() {
            a.l.unlock();
        }
        // When an app has the keyboard, a key now and then: random places rarely land on one.
        if a.l.keys.to == Typing::App && a.l.keys.up.x >= a.l.keys_height() as f32 {
            let writes: Vec<_> =
                a.l.keys
                    .list
                    .iter()
                    .filter(|k| matches!(k.1, Key::Char(_)))
                    .map(|k| k.0)
                    .collect();
            let r = writes[rnd(writes.len() as u64) as usize];
            let top = a.l.h as f32 - a.l.keys.up.x;
            a.press(
                r.x as f32 + r.w as f32 / 2.0,
                top + r.y as f32 + r.h as f32 / 2.0,
            );
        }
        if i % 97 == 0
            && let Some(id) = a.l.front().map(String::from)
        {
            a.l.window_gone(&id);
        }
        for x in a.l.actions() {
            match x {
                Action::Launch(_) => opened += 1,
                Action::Type(_) => typed += 1,
                Action::Change(_) => pulled += 1,
                _ => {}
            }
        }
    }
    assert!(
        opened > 1 && pulled > 5 && typed > 0,
        "{opened} {pulled} {typed}"
    );
}

#[test]
fn volume_buttons() {
    let mut a = launcher(1280, 800, 0, &[]);
    a.l.set_system(System {
        volume: Some(0.5),
        ..Default::default()
    });
    a.wait(0.1);
    a.l.volume_button(1, a.t);
    a.wait(0.1);
    a.l.volume_button(0, a.t);
    a.wait(0.2);
    assert_eq!(a.l.system.volume, Some(9.0 / 15.0));
    assert_eq!(a.l.scene().last().unwrap().id, Id::Level);
    // Held down it goes on to silence.
    a.l.volume_button(-1, a.t);
    a.wait(3.0);
    a.l.volume_button(0, a.t);
    assert_eq!(a.l.system.volume, Some(0.0));
    a.wait(2.0);
    assert_eq!(a.l.scene().last().unwrap().id, Id::Pages);
}

#[test]
fn two_quick_swipes_home() {
    let mut a = launcher(1280, 800, 0, &[]);
    let (x, y) = a.icon("clock");
    a.press(x, y);
    a.l.window_ready("clock");
    a.wait(1.0);
    for _ in 0..2 {
        a.pull((600.0, 790.0), (560.0, 500.0));
        a.wait(0.15);
    }
    assert!(a.l.front().is_none());
}

#[test]
fn native_settings_and_deep_links() {
    use settings::Control::*;
    let mut a = launcher(412, 892, 0, &[]);
    for page in [
        "Network",
        "Colour",
        "Icons",
        "Home",
        "Display",
        "StatusBar",
        "Notifications",
        "Security",
        "QuickSettings",
        "About",
        "Users",
        "Language",
        "Keys",
        "Android",
        "Terminal",
        "Gestures",
    ] {
        a.l.launch("settings");
        a.wait(1.);
        assert_eq!(a.l.front(), Some(settings::PANEL));
        assert!(
            a.l.actions()
                .iter()
                .all(|x| !matches!(x, Action::Launch(_)))
        );
        let (x, y) =
            a.l.panel
                .hits
                .iter()
                .find(|h| h.1 == Page(page))
                .unwrap()
                .0
                .middle();
        // Rows low in the list need it scrolled up first.
        let roll = (y - 400.).clamp(0., a.l.panel.roll.max);
        a.l.panel.roll.x = roll;
        a.press(x, y - roll);
        a.wait(1.);
        assert_eq!(a.l.front(), Some("@prefs"), "{page}");
        a.pull((1., 300.), (200., 300.));
        a.wait(1.);
        assert_eq!(a.l.front(), Some(settings::PANEL));
    }
}

#[test]
fn settings_phone_scroll_and_search() {
    use settings::Control::*;
    for (w, h) in [(360, 800), (412, 892), (800, 360)] {
        let mut a = launcher(w, h, 0, &[]);
        a.l.open_settings();
        a.wait(1.);
        assert_eq!(a.l.front(), Some(settings::PANEL));
        a.l.actions();
        let before = a.l.redraws;
        a.pull((150., h as f32 - 60.), (150., 120.));
        a.wait(2.);
        a.pull((150., 120.), (150., h as f32 - 60.));
        a.wait(2.);
        a.pull((150., h as f32 - 60.), (150., 120.));
        a.wait(2.);
        // The page is cleared once at most, for when the list moves past an end.
        let v = a.l.panel.viewport;
        assert!([0, (v.w * v.h) as u64].contains(&(a.l.redraws - before)));
        assert!(a.l.settings_list().unwrap().from.y > 0);
        let (x, y) =
            a.l.panel
                .hits
                .iter()
                .find(|h| h.1 == Find)
                .unwrap()
                .0
                .middle();
        a.press(x, y);
        a.wait(0.6);
        a.write("battery");
        assert!(a.l.panel.hits.iter().any(|h| h.1 == Page("StatusBar")));
        let (x, y) =
            a.l.panel
                .hits
                .iter()
                .find(|h| h.1 == Page("StatusBar"))
                .unwrap()
                .0
                .middle();
        a.press(x, y);
        assert_eq!(a.l.keys.to, Typing::Nobody);
        a.wait(1.);
        assert_eq!(a.l.front(), Some("@prefs"));
    }
}

#[test]
fn panel_density_and_battery() {
    for (w, h, k) in [
        (720, 1600, 2.),
        (1080, 2400, 3.),
        (1440, 3120, 4.),
        (2400, 1080, 3.),
    ] {
        let mut c = Config::load(Path::new("/nonexistent"));
        c.all.insert("fontScale".into(), 1.5.into());
        let mut l = Launcher::new(w, h, k, c, crate::apps::all(false)).unwrap();
        l.open_settings();
        for i in 0..60 {
            l.tick(i as f64 / 60., 1. / 60.);
        }
        for p in l.scene() {
            let s = &l.layers[p.id as usize].s;
            assert_eq!(p.from.clip(&s.bounds()), p.from);
            assert!(s.h <= MAX_SIDE, "{w} {h} {}", s.h);
        }
        let mut samples = vec![];
        for (n, ch) in [
            (10, false),
            (25, false),
            (76, false),
            (76, true),
            (100, true),
        ] {
            let k = l.k;
            let g = crate::draw::signs::battery(&mut l.text, "pill", n, ch, k, 0x202124);
            assert!(g.h < l.d.status);
            assert!(!samples.contains(&g.px));
            samples.push(g.px);
        }
    }
}

#[test]
fn panel_damage_and_cancel() {
    use settings::Control::*;
    let mut a = launcher(412, 892, 0, &[]);
    a.l.set_system(System {
        volume: Some(0.3),
        ..Default::default()
    });
    a.l.launch("settings");
    a.wait(1.);
    a.l.actions();
    a.l.layers[Id::App as usize].damage.clear();
    // The account card: a finger that is called off opens nothing, one that lifts opens Users.
    let &(r, _) =
        a.l.panel
            .hits
            .iter()
            .find(|h| h.1 == Page("Users"))
            .unwrap();
    let (x, y) = r.middle();
    for event in [Touch::Down, Touch::Cancel] {
        a.l.finger(event, 1, x, y, a.t);
    }
    a.wait(1.);
    assert_eq!(a.l.front(), Some(settings::PANEL));
    for event in [Touch::Down, Touch::Up] {
        a.l.finger(event, 1, x, y, a.t);
    }
    a.wait(1.);
    assert_eq!(a.l.front(), Some("@prefs"));
}

#[test]
fn calculator_buttons_only_redraw_changed_regions() {
    for (w, h) in [(360, 800), (800, 360), (1280, 800)] {
        let mut a = launcher(w, h, 0, &[]);
        a.l.launch("calculator");
        a.wait(1.);
        assert_eq!(a.l.front(), Some(calculator::ID));
        assert_eq!(a.l.actions(), [Action::Home]);
        let before = a.l.redraws;
        for i in [13, 15, 14, 19] {
            let (x, y) = a.l.calc.test_key(i);
            a.press(x, y);
        }
        assert_eq!(a.l.calc.test_value(), "5");
        assert!(a.l.redraws - before < (w * h * 4) as u64);
    }
}

#[test]
fn timer_survives_home_and_fires_once() {
    let mut a = launcher(360, 800, 0, &[]);
    a.l.launch("clock");
    a.wait(1.);
    a.press(180., 738.);
    a.press(90., 685.);
    a.pull((180., 797.), (180., 390.));
    a.wait(1.);
    assert!(a.l.front().is_none());
    a.l.tick(a.t + 302., 0.016);
    a.l.tick(a.t + 303., 0.016);
    assert_eq!(
        a.l.shade
            .notes
            .iter()
            .filter(|n| n.title == "Timer finished")
            .count(),
        1
    );
}

#[test]
fn expressive_battery_states() {
    let mut l = Launcher::new(
        1080,
        2400,
        3.,
        Config::load(Path::new("/nonexistent")),
        crate::apps::all(false),
    )
    .unwrap();
    let mut sheet = Surface::new(1060, 276);
    for (row, ink, back) in [(0, 0x1a1b20, 0xfff7f8ff), (1, 0xf1f2f7, 0xff191b22)] {
        sheet.clear(Rect::new(0, row * 138, 1060, 138), back);
        for (col, (n, charging)) in [
            (12, false),
            (28, false),
            (63, false),
            (76, true),
            (100, false),
        ]
        .into_iter()
        .enumerate()
        {
            let k = l.k;
            let icon = crate::draw::signs::battery(&mut l.text, "pill", n, charging, k, ink);
            assert_eq!(icon.h, 48);
            sheet.draw(
                &icon,
                icon.bounds(),
                col as i32 * 200 + 130 - icon.w / 2,
                row * 138 + 45,
                1.,
            );
        }
    }
    if let Ok(path) = std::env::var("PSHELL_BATTERY_PREVIEW") {
        sheet.save(&path).unwrap()
    }
}

/// Nothing may be drawn where the camera is: not on the home screen, not above an app, not in the panel.
#[test]
fn every_notch_stays_clear() {
    let sizes = [
        (1440, 3040, 4.0),
        (1170, 2532, 3.0),
        (1080, 2400, 3.0),
        (1080, 2280, 3.0),
        (720, 1600, 2.0),
        (1280, 800, 1.0),
    ];
    let all: Vec<_> = sizes
        .iter()
        .flat_map(|s| (1..cutout::PHONES.len()).map(move |i| (*s, i)))
        .collect();
    let bad: Vec<String> = at_once(&all, |&(size, i)| notch_stays_clear(size, i))
        .into_iter()
        .flatten()
        .collect();
    assert!(bad.is_empty(), "{} of them:\n{}", bad.len(), bad.join("\n"));
}

/// Does the same with each of them, several at a time.
fn at_once<T: Sync, R: Send>(all: &[T], one: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = std::sync::atomic::AtomicUsize::new(0);
    let work = || {
        let mut done = vec![];
        while let Some(t) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
            done.push(one(t));
        }
        done
    };
    let n = std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2));
    std::thread::scope(|s| {
        let all: Vec<_> = (0..n).map(|_| s.spawn(work)).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    })
}

fn notch_stays_clear((w, h, k): (i32, i32, f32), i: usize) -> Vec<String> {
    let mut bad = vec![];
    {
        {
            let name = cutout::PHONES[i].0;
            for clock in ["left", "center", "right"] {
                for battery in ["pill", "percent"] {
                    let mut c = Config::load(Path::new("/nonexistent"));
                    cutout::choose(&mut c, i);
                    for (key, v) in [("clockPos", clock), ("batteryStyle", battery)] {
                        c.all.insert(key.into(), v.into());
                    }
                    c.all.insert("clockSeconds".into(), true.into());
                    let mut l = Launcher::new(w, h, k, c, crate::apps::all(false)).unwrap();
                    l.set_time("23:58:58", "Wednesday", "23 September");
                    l.set_status(Some((100, true)), Some(4));
                    l.note(Note {
                        id: 1,
                        app: "A".into(),
                        from: String::new(),
                        title: "B".into(),
                        body: "C".into(),
                        opens: false,
                        urgent: false,
                    });
                    let cut = l.d.cut.unwrap();
                    let r = Rect::new(cut.x as i32, cut.y as i32, cut.w as i32, cut.h as i32)
                        .clip(&Rect::new(0, 0, w, h));
                    let mut look = |what: &str, s: &Surface, plain: &dyn Fn(i32, i32) -> u32| {
                        let n = (r.y..(r.y + r.h).min(s.h))
                            .flat_map(|y| (r.x..r.x + r.w).map(move |x| (x, y)))
                            .filter(|&(x, y)| s.at(x, y) != plain(x, y))
                            .count();
                        if n > 0 {
                            bad.push(format!(
                                "{name} {w}x{h} {what} clock {clock} battery {battery}: {n} pixels"
                            ));
                        }
                    };
                    let wall = l.wall_under.clone().unwrap();
                    look("home", &l.layers[0].s, &|x, y| wall.at(x, y));
                    l.launch("calculator");
                    let mut back = Surface::new(w, h);
                    steel::page(&mut back, Rect::new(0, 0, w, h), l.head_fade, &l.theme);
                    look("app", &l.layers[Id::App as usize].s, &|x, y| back.at(x, y));
                    if !l.shade_wide() {
                        l.draw_shade();
                        let back = l.shade.soft.clone().unwrap();
                        look("panel", &l.layers[Id::Shade as usize].s, &|x, y| {
                            back.at(x, y)
                        });
                    }
                    assert!(
                        l.app_area().y >= r.y + r.h,
                        "{name}: apps start below the camera"
                    );
                }
            }
        }
    }
    bad
}

#[test]
fn a_call_comes_over_everything() {
    use crate::services::line::{Heard, State};
    for first in ["", "notes", "x0", "settings"] {
        let mut a = launcher(412, 869, 1, &[]);
        if !first.is_empty() {
            a.l.launch(first);
            a.l.window_ready(first);
            a.wait(1.0);
        }
        a.l.hear(Heard::Modem(true));
        a.l.hear(Heard::Call {
            number: "123".into(),
            incoming: true,
            state: State::Incoming,
        });
        a.wait(1.0);
        assert_eq!(a.l.front(), Some("@call"), "over {first:?}");
        assert!(a.l.settled() && a.l.scene().len() >= 2);
        // Home and back to the call with its icon or notification is up to the user; it goes on.
        a.l.hear(Heard::State(State::Ended));
        a.wait(1.0);
        assert!(a.l.front().is_none());
        assert_eq!(a.l.shade.notes[0].title, "Missed call");
    }
}

/// Every screen of every app of our own, with random fingers.
#[test]
fn random_fingers_in_our_apps() {
    let mut seed = 99u64;
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    for (w, h) in [(412, 869), (1280, 800), (869, 412)] {
        for id in [
            "files", "gallery", "notes", "calendar", "phone", "messages", "call",
        ] {
            let mut a = launcher(w, h, 0, &[("fontScale", 1.3.into())]);
            a.l.line.hear(crate::services::line::Heard::Modem(true));
            a.l.show(id, "");
            a.wait(1.0);
            assert_eq!(a.l.front().map(|f| &f[1..]), Some(id));
            for _ in 0..250 {
                let (x, y) = (
                    30.0 + rnd(w as u64 - 60) as f32,
                    30.0 + rnd(h as u64 - 70) as f32,
                );
                match rnd(6) {
                    0 => a.pull(
                        (x, y),
                        (
                            x,
                            (y + rnd(400) as f32 - 200.0).clamp(30.0, h as f32 - 40.0),
                        ),
                    ),
                    1 => a.pull((x, y), (30.0 + rnd(w as u64 - 60) as f32, y)),
                    2 => {
                        a.l.typed(Key::Char("aé 1\n".chars().nth(rnd(4) as usize).unwrap()))
                    }
                    3 => a.l.typed([Key::Back, Key::Enter][rnd(2) as usize]),
                    _ => a.press(x, y),
                }
                a.wait(0.05);
                a.l.actions();
                if a.l.front().is_none() {
                    a.l.show(id, "");
                }
            }
        }
    }
}

/// A shell with a PIN of 1234, in a folder of its own.
fn pinned(name: &str, w: i32, h: i32) -> (Hand, std::path::PathBuf) {
    let d = std::env::temp_dir().join(format!("pshell-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    crate::users::lock::Vault::load(&d)
        .change("", crate::users::lock::Method::Pin, "1234")
        .unwrap();
    let l = Launcher::new(
        w,
        h,
        1.0,
        Config::load(&d.join("settings.json")),
        crate::apps::all(false),
    )
    .unwrap();
    (Hand { l, t: 1.0 }, d)
}
impl Hand {
    fn pin(&mut self, digits: &str) {
        let (w, h) = (self.l.w as f32, self.l.h as f32);
        self.pull((w / 2.0, h * 0.9), (w / 2.0, h * 0.5));
        for c in digits.chars().chain(['>']) {
            let r = self.l.lock.hits[match c {
                '0' => 10,
                '>' => 11,
                c => c as usize - '1' as usize,
            }]
            .0;
            self.press((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
        }
        while self.l.lock.busy.is_some() {
            // No faster than the check itself, or on a busy computer the screen goes off first.
            std::thread::sleep(std::time::Duration::from_millis(17));
            self.wait(1.01 / 60.0);
        }
        self.wait(1.0);
    }
}

#[test]
fn locking() {
    for (w, h) in [(412, 869), (1280, 800), (720, 1280)] {
        let (mut a, d) = pinned(&format!("lock{w}"), w, h);
        a.l.launch("notes");
        a.l.lock_at_start();
        a.wait(1.0);
        let only = |a: &mut Hand| a.l.scene().iter().all(|p| p.id == Id::Lock);
        assert!(only(&mut a));
        // Nothing gets past it: not the panel, not home, not the app.
        a.pull((w as f32 / 2.0, 3.0), (w as f32 / 2.0, h as f32 * 0.8));
        a.pull((w as f32 / 2.0, h as f32 - 3.0), (w as f32 / 2.0, 100.0));
        a.l.typed(Key::Char('x'));
        a.wait(1.0);
        assert!(only(&mut a) && a.l.shade.open.x == 0.0 && a.l.front() == Some("@notes"));
        a.pull(
            (w as f32 / 2.0, h as f32 * 0.3),
            (w as f32 / 2.0, h as f32 * 0.6),
        );
        a.pin("1235");
        assert!(a.l.lock.on && a.l.lock.hint == "Wrong PIN. Try again.");
        a.l.lock_now();
        a.pin("1234");
        assert!(!a.l.lock.on && a.l.scene()[0].id == Id::App);
        assert_eq!(a.l.layers[Id::Lock as usize].s.w, 1);
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[test]
fn calls_while_locked() {
    use crate::services::line::{Heard, State};
    let (mut a, d) = pinned("lockcall", 412, 869);
    a.l.lock_now();
    a.l.hear(Heard::Modem(true));
    a.l.hear(Heard::Call {
        number: "123".into(),
        incoming: true,
        state: State::Incoming,
    });
    let seen = |a: &mut Hand| a.l.scene().into_iter().map(|p| p.id).collect::<Vec<_>>();
    for _ in 0..60 {
        a.wait(0.02);
        assert!(
            !seen(&mut a).contains(&Id::Pages),
            "home shows behind the call"
        );
    }
    assert!(seen(&mut a).contains(&Id::App));
    a.pull((200.0, 3.0), (200.0, 700.0));
    assert!(a.l.shade.open.x == 0.0);
    a.l.hear(Heard::State(State::Ended));
    for _ in 0..60 {
        a.wait(0.02);
        assert!(!seen(&mut a).contains(&Id::Pages));
    }
    assert!(a.l.lock.on && seen(&mut a) == [Id::Lock]);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn the_power_button() {
    let mut a = launcher(
        412,
        869,
        0,
        &[("screenTimeout", 5.into()), ("powerSleeps", true.into())],
    );
    a.l.set_can_sleep(true);
    a.wait(1.0);
    a.l.actions();
    let click = |a: &mut Hand, s: f64| {
        a.l.power_button(true, a.t);
        a.wait(s);
        a.l.power_button(false, a.t);
    };
    a.wait(6.0);
    assert!(
        a.l.is_dark() && a.l.actions().contains(&Action::Screen(false)),
        "goes off by itself"
    );
    a.press(200.0, 400.0);
    assert!(a.l.is_dark());
    click(&mut a, 0.1);
    assert!(
        !a.l.is_dark() && a.l.lock.on,
        "the press that wakes doesn't turn it off again"
    );
    a.pull((200.0, 800.0), (200.0, 100.0));
    a.wait(1.0);
    assert!(!a.l.lock.on, "without a PIN a swipe is enough");
    a.l.actions();
    click(&mut a, 0.1);
    a.wait(1.0);
    assert_eq!(a.l.actions(), [Action::Screen(false)]);
    for on in [true, false, true, false] {
        click(&mut a, 0.1);
        a.wait(1.4);
        let turned: Vec<_> =
            a.l.actions()
                .into_iter()
                .filter(|a| !matches!(a, Action::Scan(_)))
                .collect();
        assert_eq!(
            turned,
            [Action::Screen(on)],
            "every press counts until it falls asleep"
        );
    }
    a.wait(5.0);
    assert_eq!(a.l.actions(), [Action::Leave(Leave::Sleep)]);
    a.l.sleeps(true, false);
    a.l.sleeps(false, true);
    assert!(!a.l.is_dark());
    for _ in 0..3 {
        click(&mut a, 0.1);
        a.wait(0.1);
        assert!(!a.l.is_dark(), "those presses belong to waking up");
    }
    a.wait(6.0);
    a.l.set_screen(true);
    a.l.actions();
    click(&mut a, 0.8);
    assert!(a.l.lock.menu && !a.l.is_dark());
    let off = a.l.lock.choices.last().unwrap().0;
    let at = ((off.x + 20) as f32, (off.y + 20) as f32);
    a.press(at.0, at.1);
    assert!(
        a.l.lock.menu && !a.l.actions().contains(&Action::Leave(Leave::Off)),
        "asks first"
    );
    a.press(at.0, at.1);
    assert!(!a.l.lock.menu && a.l.actions().contains(&Action::Leave(Leave::Off)));
}

/// Opens every page of Settings at several sizes and taps about everywhere.
#[test]
fn every_settings_page() {
    at_once(&[(412, 869), (1280, 800), (800, 360)], |&(w, h)| {
        let d = std::env::temp_dir().join(format!("pshell-pages{w}-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        for page in crate::native::PREFS {
            let mut l = Launcher::new(
                w,
                h,
                1.0,
                Config::load(&d.join("settings.json")),
                crate::apps::all(false),
            )
            .unwrap();
            l.set_system(System {
                wifi: Some(true),
                bluetooth: Some(false),
                airplane: Some(false),
                volume: Some(0.5),
                brightness: Some(0.5),
                can_sleep: true,
                ..Default::default()
            });
            let mut a = Hand { l, t: 1.0 };
            a.l.show("prefs", page);
            a.wait(1.0);
            assert_eq!(a.l.front(), Some("@prefs"));
            let mut n = 7u32;
            for _ in 0..60 {
                n = n.wrapping_mul(1103515245).wrapping_add(12345);
                let (x, y) = ((n >> 8) as i32 % w, 80 + (n >> 4) as i32 % (h - 130));
                if n >> 20 & 7 == 0 {
                    a.pull((x as f32, y as f32), (x as f32, (y - 150).max(60) as f32))
                } else {
                    a.press(x as f32, y as f32)
                }
                a.wait(0.05);
                a.l.scene();
                a.l.actions();
            }
        }
        std::fs::remove_dir_all(d).unwrap();
    });
}

#[test]
fn things_that_pop_up() {
    let mut a = launcher(412, 869, 1, &[]);
    a.wait(1.0);
    a.l.actions();
    let note = |id, title: &str, urgent| Note {
        id,
        app: "Mail".into(),
        from: "x0".into(),
        title: title.into(),
        body: "Hello".into(),
        opens: true,
        urgent,
    };
    a.l.note(note(1, "One", false));
    assert!(
        a.l.actions()
            .contains(&Action::Sound("message-new-instant", true))
    );
    assert_eq!(a.l.cfg.list("notifiers"), ["Mail"]);
    a.wait(0.2);
    let seen = |a: &mut Hand| a.l.scene().iter().any(|p| p.id == Id::Level);
    assert!(seen(&mut a));
    a.wait(6.0);
    assert!(!seen(&mut a));
    a.l.note(note(1, "One", false));
    assert!(!seen(&mut a), "the same again says nothing new");
    a.l.note(note(2, "Two", false));
    a.wait(0.2);
    a.pull((200.0, 60.0), (350.0, 60.0));
    assert!(
        !seen(&mut a) && a.l.shade.notes.len() == 2,
        "wiped away, but still in the list"
    );
    a.l.note(note(3, "Three", false));
    a.wait(0.2);
    a.press(200.0, 60.0);
    assert!(
        a.l.shade.notes.len() == 2 && a.l.front() == Some("x0"),
        "a tap opens it"
    );
    a.l.window_gone("x0");
    a.wait(1.0);
    assert!(a.l.front().is_none());
    a.l.cfg.all.insert("dnd".into(), true.into());
    a.l.actions();
    a.l.note(note(4, "Four", false));
    assert!(!seen(&mut a) && !a.l.actions().iter().any(|x| matches!(x, Action::Sound(..))));
    a.l.note(note(5, "Five", true));
    a.wait(0.1);
    assert!(seen(&mut a));
    a.l.cfg
        .all
        .insert("muted".into(), serde_json::json!(["Mail"]));
    let n = a.l.shade.notes.len();
    a.l.note(note(6, "Six", true));
    assert_eq!(a.l.shade.notes.len(), n);
}

#[test]
fn music_and_the_battery() {
    let mut a = launcher(
        412,
        869,
        1,
        &[
            ("cutout", "hole".into()),
            ("cutX", 0.871.into()),
            ("cutY", 6.3.into()),
            ("cutW", 68.0.into()),
            ("cutH", 28.0.into()),
        ],
    );
    a.l.set_media(Some(Media {
        pos: 0.0,
        len: 0.0,
        title: "A long song title that goes on".into(),
        artist: "Somebody".into(),
        playing: true,
        art: None,
    }));
    a.wait(1.0);
    let c = a.l.pop.chip;
    let cut = a.l.d.cut.unwrap();
    assert!(c.w > 40 && ((c.x + c.w) as f32) < cut.x, "{c:?} {cut:?}");
    a.press((c.x + c.w / 2) as f32, 10.0);
    a.wait(1.0);
    assert_eq!(a.l.shade.open.x, 1.0);
    a.l.actions();
    let at = a.l.shade_at();
    let r =
        a.l.shade
            .hits
            .iter()
            .find(|h| h.1 == shade::Item::Media("PlayPause"))
            .unwrap()
            .0;
    a.press((at.x + r.x + 20) as f32, (at.y + r.y + 20) as f32);
    assert_eq!(a.l.actions(), [Action::Play("PlayPause")]);
    a.l.set_status(Some((50, false)), Some(4));
    a.l.set_status(Some((50, true)), Some(4));
    assert!(a.l.actions().contains(&Action::Sound("power-plug", true)));
    a.l.set_status(Some((14, false)), Some(4));
    a.l.set_status(Some((13, false)), Some(4));
    assert_eq!(
        a.l.shade
            .notes
            .iter()
            .filter(|n| n.app == "Battery")
            .count(),
        1
    );
}

#[test]
fn unlocking_with_a_finger() {
    use crate::services::finger::Verdict;
    let (mut a, d) = pinned("finger", 412, 869);
    a.l.finger_said(Verdict::Match);
    a.l.lock_now();
    a.wait(0.5);
    assert!(a.l.actions().contains(&Action::Scan(true)));
    a.l.finger_said(Verdict::No);
    a.wait(0.2);
    assert!(a.l.lock.on);
    a.wait(1.0);
    assert!(a.l.actions().contains(&Action::Scan(true)));
    a.l.finger_said(Verdict::Match);
    a.wait(1.0);
    assert!(!a.l.lock.on);
    a.l.lock_now();
    for _ in 0..5 {
        a.wait(1.0);
        a.l.finger_said(Verdict::No);
    }
    a.wait(5.0);
    a.l.finger_said(Verdict::Match);
    a.wait(1.0);
    assert!(a.l.lock.on, "after five wrong ones only the PIN helps");
    std::fs::remove_dir_all(d).unwrap();
}

impl Hand {
    /// Swipes a lock screen without a PIN away.
    fn swipe_in(&mut self) {
        let (x, h) = (self.l.w as f32 / 2.0, self.l.h as f32);
        self.pull((x, h * 0.8), (x, h * 0.3));
        assert!(self.l.lock.on && self.l.lock.up.to == h, "it is on its way");
    }
    /// One finger along these places, one every frame. The lock screen may only go further away meanwhile.
    fn along(&mut self, places: &[(f32, f32)], what: &str) {
        let mut up = self.l.lock.up.x;
        let last = places.len() - 1;
        for (i, (x, y)) in places.iter().enumerate() {
            let t = if i == 0 { Touch::Down } else { Touch::Move };
            self.l.finger(t, 0, *x, *y, self.t);
            if i == last {
                self.l.finger(Touch::Up, 0, *x, *y, self.t);
            }
            self.wait(1.01 / 60.0);
            let l = &self.l.lock;
            assert!(!l.on || l.up.x >= up, "{what}: back at {i}");
            up = l.up.x;
        }
        self.wait(1.0);
        assert!(!self.l.lock.on, "{what}: it stays");
    }
}

/// Once it is unlocked, no finger brings the lock screen back.
#[test]
fn a_lock_screen_that_leaves_is_gone() {
    use crate::services::finger::Verdict;
    for (w, h) in [(412, 869), (320, 568), (1280, 800)] {
        for (glass, blur) in [(true, true), (true, false), (false, false)] {
            let (mut a, d) = pinned(&format!("leaves{w}{glass}{blur}"), w, h);
            a.l.cfg.all.insert("lockGlass".into(), glass.into());
            a.l.cfg.all.insert("blur".into(), blur.into());
            let (x, y) = (w as f32 / 2.0, h as f32 / 2.0);
            let tap = vec![(x, y); 3];
            let hold = vec![(x, y); 50];
            let way = |y1: f32| (0..=10).map(|i| (x, y + y1 * i as f32 / 10.0)).collect();
            let (up, down): (Vec<_>, Vec<_>) = (way(-y * 0.7), way(y * 0.7));
            for by in ["finger", "pad and finger", "swipe"] {
                if by == "swipe" {
                    std::fs::remove_file(d.join("lock.json")).unwrap();
                }
                for (name, places) in [("tap", &tap), ("hold", &hold), ("up", &up), ("down", &down)]
                {
                    for after in [0.0, 0.05, 0.15, 0.3] {
                        a.l.lock_now();
                        a.wait(0.5);
                        if by == "swipe" {
                            a.swipe_in();
                        } else {
                            if by != "finger" {
                                a.pull((x, h as f32 * 0.9), (x, y));
                                a.wait(0.5);
                            }
                            a.l.finger_said(Verdict::Match);
                        }
                        a.wait(after);
                        a.along(places, &format!("{w} {glass} {by} {name} {after}"));
                        // Whatever that opened.
                        a.l.shade.open.jump(0.0);
                        a.l.close_over();
                        a.l.home();
                        a.wait(1.0);
                    }
                }
            }
            std::fs::remove_dir_all(d).unwrap();
        }
    }
}

/// It is as if it were gone already: what is below it can be used.
#[test]
fn touches_reach_what_is_below_a_leaving_lock_screen() {
    for (w, h) in [(412, 869), (1280, 800)] {
        let mut a = launcher(w, h, 3, &[]);
        a.wait(0.5);
        let icon = a.icon(&a.l.placed[0].0.clone());
        let (x, y) = (w as f32 / 2.0, h as f32);
        a.l.lock_now();
        a.wait(0.5);
        a.swipe_in();
        a.press(icon.0, icon.1);
        assert!(a.l.lock.on, "still on its way");
        assert!(a.l.window.is_some(), "the app opens");
        a.wait(1.5);
        a.l.home();
        a.l.window = None;
        a.wait(1.0);
        a.l.lock_now();
        a.wait(0.5);
        a.swipe_in();
        a.pull((x, y * 0.6), (x, y * 0.1));
        a.wait(1.0);
        assert!(a.l.opened() && !a.l.lock.on);
    }
}

/// A finger that was on the lock screen as it was unlocked in another way does nothing any more.
#[test]
fn a_finger_left_on_the_lock_screen_lets_go() {
    use crate::services::finger::Verdict;
    for pad in [false, true] {
        let (mut a, d) = pinned(&format!("lefton{pad}"), 412, 869);
        a.l.lock_now();
        a.wait(0.5);
        if pad {
            a.pull((206.0, 780.0), (206.0, 430.0));
            a.wait(0.5);
        }
        a.l.finger(Touch::Down, 0, 206.0, 700.0, a.t);
        a.wait(0.1);
        a.l.finger(Touch::Move, 0, 206.0, 600.0, a.t);
        a.l.finger_said(Verdict::Match);
        a.wait(0.1);
        let up = a.l.lock.up.x;
        assert!(up > 0.0, "it doesn't wait for the finger");
        a.l.finger(Touch::Move, 0, 206.0, 690.0, a.t);
        a.wait(0.05);
        assert!(a.l.lock.up.x > up);
        a.l.finger(Touch::Up, 0, 206.0, 690.0, a.t);
        a.wait(1.0);
        assert!(!a.l.lock.on && !a.l.opened() && a.l.front().is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[test]
fn locking_again_while_it_leaves() {
    use crate::services::finger::Verdict;
    for (w, h) in [(412, 869), (1280, 800)] {
        for desk in [false, true] {
            let (mut a, d) = pinned(&format!("again{w}{desk}"), w, h);
            a.l.set_desktop(desk);
            let (x, y) = (w as f32 / 2.0, h as f32);
            for power in [false, true] {
                for after in [0.0, 0.05, 0.15, 0.3] {
                    a.l.lock_now();
                    a.wait(0.5);
                    a.l.finger_said(Verdict::Match);
                    a.wait(after);
                    // A finger is busy below it as it locks.
                    a.l.finger(Touch::Down, 0, x, y * 0.6, a.t);
                    a.wait(0.02);
                    assert!(a.l.lock.on && !a.l.locked());
                    if power {
                        a.l.power_button(true, a.t);
                        a.l.power_button(false, a.t);
                        assert!(a.l.is_dark() && a.l.locked());
                        a.l.set_screen(true);
                    } else {
                        a.l.lock_now();
                    }
                    a.l.actions();
                    a.l.finger(Touch::Move, 0, x, y * 0.1, a.t);
                    a.l.finger(Touch::Up, 0, x, y * 0.1, a.t);
                    a.pull((x, 3.0), (x, y * 0.8));
                    a.press(x, y * 0.5);
                    a.l.hard_key(125, 1);
                    a.l.hard_key(125, 0);
                    for _ in 0..60 {
                        a.wait(1.01 / 60.0);
                        assert!(a.l.locked() && a.l.mouse_taps() && a.l.lock.up.x == 0.0);
                        assert!(a.l.scene().iter().all(|p| p.id == Id::Lock));
                    }
                    assert!(a.l.front().is_none() && !a.l.opened() && a.l.shade.open.x == 0.0);
                    assert!(
                        !a.l.actions()
                            .iter()
                            .any(|x| matches!(x, Action::Launch(_) | Action::Finger(..)))
                    );
                }
            }
            // And the PIN still opens it.
            a.pin("1234");
            assert!(!a.l.lock.on);
            std::fs::remove_dir_all(d).unwrap();
        }
    }
}

/// The right PIN, but the power button was pressed before it was checked.
#[test]
fn a_late_answer_does_not_unlock() {
    for (n, power) in [false, true].into_iter().enumerate() {
        let (mut a, d) = pinned(&format!("late{n}"), 412, 869);
        a.l.lock_now();
        a.wait(0.5);
        for c in "1234".chars() {
            a.l.lock_hard(Key::Char(c));
        }
        a.l.lock_hard(Key::Enter);
        assert!(a.l.lock.busy.is_some());
        if power {
            a.l.power_button(true, a.t);
            a.l.power_button(false, a.t);
            assert!(a.l.is_dark());
        } else {
            a.l.lock_now();
        }
        while a.l.lock.busy.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            a.wait(0.02);
        }
        a.wait(1.0);
        assert!(a.l.locked() && a.l.lock.up.x == 0.0);
        assert!(a.l.lock.hint.is_empty() && !a.l.lock.asking);
        // The next one counts again.
        a.l.set_screen(true);
        a.wait(0.5);
        a.pin("1234");
        assert!(!a.l.lock.on);
        std::fs::remove_dir_all(d).unwrap();
    }
}

thread_local! {
    /// How long the device of a test has been on.
    static UPTIME: std::cell::Cell<Option<f64>> = const { std::cell::Cell::new(None) };
}
fn later(s: f64) {
    UPTIME.set(UPTIME.get().map(|t| t + s));
}
/// One with a PIN that asks for it so many seconds after the screen went off.
fn delayed(name: &str, delay: i64) -> (Hand, std::path::PathBuf) {
    let (mut a, d) = pinned(name, 412, 869);
    UPTIME.set(Some(5000.0));
    a.l.lock.uptime = || UPTIME.get();
    a.l.cfg.all.insert("lockDelay".into(), delay.into());
    a.wait(0.2);
    (a, d)
}
impl Hand {
    fn power(&mut self) {
        self.l.power_button(true, self.t);
        self.wait(0.1);
        self.l.power_button(false, self.t);
        self.wait(1.0);
    }
    /// Swipes up on the lock screen. Whether that was enough; otherwise the pad must be there.
    fn swipe_opens(&mut self) -> bool {
        assert!(!self.l.is_dark() && self.l.locked() && !self.l.lock.asking);
        self.pull((206.0, 780.0), (206.0, 260.0));
        self.wait(1.0);
        assert_eq!(self.l.lock.on, self.l.lock.asking);
        !self.l.lock.on
    }
}

#[test]
fn it_asks_again_after_the_delay() {
    for (n, delay) in [60, 300, 900, 1800, 3600].into_iter().enumerate() {
        let (mut a, d) = delayed(&format!("delay{n}"), delay);
        for by_itself in [false, true] {
            for (after, opens) in [(delay as f64 - 1.0, true), (delay as f64, false)] {
                if by_itself {
                    a.l.cfg.all.insert("screenTimeout".into(), 5.into());
                    a.wait(6.0);
                    a.l.cfg.all.insert("screenTimeout".into(), 0.into());
                } else {
                    a.power();
                }
                assert!(a.l.is_dark() && a.l.locked());
                later(after);
                a.power();
                assert_eq!(a.swipe_opens(), opens, "{delay} {by_itself} {after}");
                if !opens {
                    a.l.lock_now();
                    a.pin("1234");
                }
                assert!(!a.l.lock.on);
            }
        }
        std::fs::remove_dir_all(d).unwrap();
    }
}

/// Every time is what it does at first, and what it does with a setting that makes no sense.
#[test]
fn it_asks_at_once_without_a_delay() {
    let (mut a, d) = pinned("nodelay", 412, 869);
    assert_eq!(a.l.cfg.num("lockDelay"), 0.0);
    a.power();
    a.power();
    assert!(!a.swipe_opens());
    std::fs::remove_dir_all(d).unwrap();
    for (n, delay) in [0, -60].into_iter().enumerate() {
        let (mut a, d) = delayed(&format!("nodelay{n}"), delay);
        a.power();
        a.power();
        assert!(!a.swipe_opens(), "{delay}");
        std::fs::remove_dir_all(d).unwrap();
    }
    let (mut a, d) = delayed("longdelay", i64::MAX);
    a.power();
    later(3600.0);
    a.power();
    assert!(!a.swipe_opens(), "never longer than an hour");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn the_delay_counts_sleep_and_not_the_date() {
    let (mut a, d) = delayed("delaysleep", 300);
    for (slept, opens) in [(290.0, true), (300.0, false)] {
        a.power();
        a.l.sleeps(true, false);
        later(slept);
        a.l.sleeps(false, true);
        a.wait(0.5);
        assert_eq!(a.swipe_opens(), opens, "{slept}");
        a.l.lock_now();
        a.pin("1234");
    }
    // Sleeping again and again gives no more time, nor does looking at it.
    a.power();
    for _ in 0..3 {
        later(100.0);
        a.l.sleeps(true, false);
        a.l.sleeps(false, true);
        a.wait(0.2);
        a.power();
    }
    a.power();
    assert!(!a.swipe_opens());
    a.l.lock_now();
    a.pin("1234");
    // Another date is only another date.
    a.power();
    a.l.set_time("03:00", "Friday", "1 January");
    later(299.0);
    a.power();
    assert!(a.swipe_opens());
    a.power();
    a.l.set_time("14:35", "Monday", "14 December");
    later(300.0);
    a.power();
    assert!(!a.swipe_opens());
    a.l.lock_now();
    a.pin("1234");
    // No clock, or one that went back: it asks.
    for t in [None, Some(10.0)] {
        UPTIME.set(Some(5000.0));
        a.power();
        UPTIME.set(t);
        a.power();
        assert!(!a.swipe_opens(), "{t:?}");
        a.l.lock_now();
        a.pin("1234");
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn locking_by_hand_asks_within_the_delay() {
    let (mut a, d) = delayed("delayhand", 3600);
    let ways: [(&str, fn(&mut Hand)); 5] = [
        ("logo and L", |a| {
            a.l.set_desktop(true);
            a.wait(0.5);
            a.l.hard_key(125, 1);
            a.l.hard_key(38, 1);
            a.l.hard_key(38, 0);
            a.l.hard_key(125, 0);
            a.l.set_desktop(false);
        }),
        ("menu", |a| {
            a.l.open_menu();
            let (r, _) = a.l.lock.choices[0];
            let (x, y) = r.middle();
            a.press(x, y);
        }),
        ("by name", |a| a.l.lock_now()),
        ("dark already", |a| {
            a.power();
            a.l.lock_now();
            a.power();
        }),
        ("with the screen off after it", |a| {
            a.l.lock_now();
            a.power();
            a.l.sleeps(true, false);
            a.l.sleeps(false, true);
            a.wait(0.5);
        }),
    ];
    for (name, lock) in ways {
        lock(&mut a);
        a.wait(0.5);
        assert!(!a.swipe_opens(), "{name}");
        a.l.lock_now();
        a.pin("1234");
        assert!(!a.l.lock.on, "{name}");
    }
    // The tile.
    a.pull((206.0, 3.0), (206.0, 800.0));
    a.wait(1.0);
    a.pull((206.0, 200.0), (206.0, 800.0));
    a.wait(1.0);
    let tile = a.l.shade.hits.iter().find(|h| h.1 == shade::Item::Lock);
    let (x, y) = tile.expect("the tile is there").0.middle();
    a.press(x, y);
    a.wait(0.5);
    assert!(!a.swipe_opens());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_restart_asks_within_the_delay() {
    let (mut a, d) = delayed("delaystart", 3600);
    a.power();
    let l = Launcher::new(
        412,
        869,
        1.0,
        Config::load(&d.join("settings.json")),
        vec![],
    );
    let mut b = Hand {
        l: l.unwrap(),
        t: 1.0,
    };
    b.l.lock.uptime = a.l.lock.uptime;
    b.l.cfg.all.insert("lockDelay".into(), 3600.into());
    b.l.lock_at_start();
    b.wait(0.5);
    b.power();
    b.power();
    assert!(!b.swipe_opens());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn wrong_tries_ask_within_the_delay() {
    use crate::services::finger::Verdict;
    let (mut a, d) = delayed("delaywrong", 3600);
    // A wrong finger, while a swipe would have been enough.
    a.power();
    a.power();
    a.l.finger_said(Verdict::No);
    assert!(!a.swipe_opens());
    // A wrong PIN, then the right finger: that PIN is not forgotten.
    a.l.lock_now();
    a.pin("9999");
    a.l.lock_now();
    a.wait(0.5);
    a.l.finger_said(Verdict::Match);
    a.wait(1.0);
    assert!(!a.l.lock.on);
    a.power();
    a.power();
    assert!(!a.swipe_opens());
    a.l.lock_now();
    a.pin("1234");
    a.power();
    a.power();
    assert!(a.swipe_opens(), "the right one settles it");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn what_opens_it_within_the_delay() {
    let (mut a, d) = delayed("delayopen", 60);
    // A password typed out of habit stays out of what is below.
    a.power();
    a.power();
    for c in "12".chars() {
        a.l.lock_hard(Key::Char(c));
    }
    assert!(a.l.locked() && a.l.lock.typed.is_empty() && !a.l.lock.asking);
    a.l.lock_hard(Key::Enter);
    a.wait(1.0);
    assert!(!a.l.lock.on);
    a.power();
    a.power();
    a.l.lock_home();
    a.wait(1.0);
    assert!(!a.l.lock.on);
    // The time is over while a finger lifts it: it falls back, and then it asks.
    a.power();
    a.power();
    a.l.finger(Touch::Down, 0, 206.0, 780.0, a.t);
    a.wait(0.05);
    a.l.finger(Touch::Move, 0, 206.0, 300.0, a.t);
    assert!(a.l.lock.up.x > 400.0);
    later(60.0);
    a.l.finger(Touch::Up, 0, 206.0, 300.0, a.t);
    a.wait(1.0);
    assert!(a.l.locked() && a.l.lock.up.x == 0.0);
    assert!(!a.swipe_opens());
    a.l.lock_now();
    a.pin("1234");
    // Touches work at once, also while it is still on its way up.
    a.power();
    a.power();
    a.swipe_in();
    let places: Vec<_> = (0..=10).map(|i| (206.0, 400.0 + 30.0 * i as f32)).collect();
    a.along(&places, "within the delay");
    std::fs::remove_dir_all(d).unwrap();
}

/// What notifications say stays hidden as long as it is locked, whatever opens it.
#[test]
fn hidden_notifications_stay_hidden_within_the_delay() {
    let (mut a, d) = delayed("delaynotes", 3600);
    a.l.cfg.all.insert("lockNotes".into(), false.into());
    a.l.cfg.all.insert("headsUp".into(), false.into());
    let mut looks = vec![];
    for body in ["The first secret", "Something else entirely"] {
        a.l.note(Note {
            id: 7,
            app: "Mail".into(),
            from: String::new(),
            title: "Anna".into(),
            body: body.into(),
            opens: true,
            urgent: false,
        });
        a.power();
        a.power();
        a.wait(1.0);
        assert_eq!(a.l.shade.notes.len(), 1);
        looks.push(a.l.layers[Id::Lock as usize].s.px.clone());
        assert!(a.swipe_opens());
    }
    assert!(looks[0] == looks[1], "it shows what they say");
    std::fs::remove_dir_all(d).unwrap();
}

impl Hand {
    /// Waits for what is done on threads.
    fn until(&mut self, what: &str, f: impl Fn(&Hand) -> bool) {
        for _ in 0..500 {
            if f(self) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
            self.wait(0.02);
        }
        panic!("{what}");
    }
    fn rows(&self) -> Vec<String> {
        let rows = self.prefs().view.body.iter();
        rows.filter_map(|i| match i {
            crate::native::Item::Row(r) => Some(r.title.clone()),
            _ => None,
        })
        .collect()
    }
    fn method(&self) -> crate::users::lock::Method {
        crate::users::lock::Vault::load(self.l.cfg.dir()).method()
    }
}
const OWN: &str = "Use your phone's password";

/// Somebody with a PIN keeps it, until they choose the password and type both.
#[test]
fn from_a_pin_to_the_password() {
    use crate::users::lock::Method;
    let (mut a, d) = pinned("topassword", 412, 869);
    let kept = std::fs::read(d.join("lock.json")).unwrap();
    a.l.show("prefs", "Security");
    a.until("the offer", |a| a.rows().iter().any(|r| r == OWN));
    a.wait(1.0);
    assert_eq!(std::fs::read(d.join("lock.json")).unwrap(), kept);
    for (now, password, to) in [
        ("", "secret", Method::Pin),
        ("9999", "secret", Method::Pin),
        ("1234", "wrong", Method::Pin),
        ("1234", "secret", Method::Password),
    ] {
        a.choose((13, 2));
        assert!(a.l.host_asks());
        a.write(now);
        a.l.typed(Key::Enter);
        a.wait(0.1);
        a.write(password);
        a.l.typed(Key::Enter);
        a.until("an answer", |a| {
            let v = &a.prefs().view;
            v.said == "Done"
                || v.dialog.as_ref().is_some_and(|d| {
                    d.body.iter().any(|i| {
                        matches!(i, crate::native::Item::Text { text, .. } if text.starts_with("That is"))
                    })
                })
        });
        assert_eq!(a.method(), to, "{now} {password}");
        if a.l.host_asks() {
            a.choose((12, 0));
        }
    }
    a.wait(0.5);
    assert!(!a.rows().iter().any(|r| r == OWN));
    // Its delay is a choice there too.
    let list = a.chips("Ask for the password");
    assert!(list.len() == 6 && list[0].1);
    a.choose(list[2].2);
    assert_eq!(a.l.cfg.num("lockDelay"), 300.0);
    assert!(a.l.actions().contains(&Action::Save(vec!["lockDelay"])));
    // And the lock screen wants that one.
    a.l.lock_now();
    a.wait(0.5);
    for c in "secret".chars() {
        a.l.lock_hard(Key::Char(c));
    }
    assert_eq!(a.l.pad_says(), "Your phone's password");
    a.l.lock_hard(Key::Enter);
    a.until("it opens", |a| !a.l.lock.on);
    std::fs::remove_dir_all(d).unwrap();
}

/// Where the account can't be checked nobody can choose it, and a PIN still works.
#[test]
fn settings_without_a_password_to_check() {
    use crate::users::lock::Method;
    let (mut a, d) = pinned("unable", 412, 869);
    a.l.show("prefs", "Security");
    a.until("the offer", |a| a.rows().iter().any(|r| r == OWN));
    a.wait(1.0);
    let no = crate::native::Able(Err("Your account has no password".into()));
    a.l.hosts.send.send(("@prefs", Box::new(no))).unwrap();
    a.until("no offer", |a| !a.rows().iter().any(|r| r == OWN));
    a.choose((13, 2));
    assert!(!a.l.host_asks() && a.method() == Method::Pin);
    assert_eq!(
        a.prefs().view.said,
        "Your account has no password. You can use a PIN."
    );
    a.choose((13, 1));
    assert!(a.l.host_asks(), "another PIN can be set");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn setup_offers_the_password_first() {
    use crate::users::lock::Method;
    let (mut a, d) = pinned("setuppass", 412, 869);
    std::fs::remove_file(d.join("lock.json")).unwrap();
    a.l.show("setup", "");
    a.wait(1.0);
    for _ in 0..4 {
        a.choose((100, 0));
        a.wait(0.5);
    }
    assert_eq!(a.rows()[..3], ["Your phone's password", "PIN", "Swipe"]);
    a.choose((13, 2));
    a.write("secret");
    a.l.typed(Key::Enter);
    a.until("it is set", |a| a.method() == Method::Password);
    a.l.lock_at_start();
    assert!(a.l.locked());
    std::fs::remove_dir_all(d).unwrap();
}

/// The switch is only there where the device can be plugged into a computer, and does nothing without the helper.
#[test]
fn music_over_usb_is_offered() {
    use crate::services::usb::{Able, Now, state};
    const TITLE: &str = "Show over USB";
    let mut a = launcher(412, 869, 1, &[]);
    a.l.show("music", "");
    a.wait(1.0);
    assert!(!a.rows().iter().any(|r| r == TITLE));
    for able in [Able::NoHelper, Able::Yes] {
        // Again and again, as the app's own look at this Mac or PC may answer in between.
        a.until("the switch", |a| {
            let there = a.l.hosts.all.iter().any(|h| h.tap_at((8, 0)).is_some());
            let shows = a.rows().iter().any(|r| r == TITLE);
            a.l.hosts.send.send(("@music", Box::new(able))).unwrap();
            shows && there == (able == Able::Yes)
        });
        assert!(state().0 == Now::Off, "off by default");
    }
}

/// A computer on the USB cable sees the music only while the screen isn't locked with a PIN or password.
#[test]
fn the_lock_keeps_the_music() {
    let (mut a, d) = pinned("keepsmusic", 412, 869);
    assert!(!a.l.keeps_music());
    a.l.lock_now();
    assert!(a.l.keeps_music());
    a.l.unlock();
    assert!(
        !a.l.keeps_music(),
        "at once, not when the lock screen is gone"
    );
    a.wait(1.0);
    // A swipe is still enough for a while, but a stranger may hold the device already.
    a.l.cfg.all.insert("lockDelay".into(), 300.into());
    a.l.sleeps(true, false);
    assert!(a.l.keeps_music());
    // A call shows over the lock, which stays.
    a.l.show("call", "");
    a.wait(1.0);
    assert!(a.l.keeps_music());
    // Without a PIN there is nothing to keep.
    std::fs::remove_file(d.join("lock.json")).unwrap();
    a.l.unlock();
    a.wait(1.0);
    a.l.lock_now();
    assert!(!a.l.keeps_music());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn half_a_swipe_does_not_unlock() {
    for (w, h) in [(412, 869), (1280, 800)] {
        let mut a = launcher(w, h, 0, &[]);
        let (x, y) = (w as f32 / 2.0, h as f32 * 0.7);
        a.l.lock_now();
        a.wait(0.5);
        for _ in 0..2 {
            a.l.finger(Touch::Down, 0, x, y, a.t);
            for i in 1..=30 {
                a.wait(1.01 / 60.0);
                let up = h as f32 * 0.15 * i as f32 / 30.0;
                a.l.finger(Touch::Move, 0, x, y - up, a.t);
            }
            a.wait(0.3);
            assert!(a.l.locked() && a.l.lock.up.x > 0.0);
            a.l.finger(Touch::Up, 0, x, y - h as f32 * 0.15, a.t);
            // It is still locked as it falls back: a tap there is the lock screen's.
            a.wait(0.05);
            assert!(a.l.locked());
            a.press(x, y);
            a.wait(1.0);
            assert!(a.l.locked() && a.l.lock.up.x == 0.0 && a.l.front().is_none());
        }
    }
}

/// With windows the session asks who gets the mouse and the fingers: the desktop, as soon as it is unlocked.
#[test]
fn the_desktop_can_be_used_while_the_lock_screen_leaves() {
    for finger in [false, true] {
        for after in [0.0, 0.05, 0.15, 0.3] {
            let mut a = launcher(1280, 800, 0, &[]);
            a.l.set_desktop(true);
            a.l.desk_windows(vec![super::desktop::Win {
                task: 1,
                app: "clock".into(),
                rect: Rect::new(300, 200, 400, 300),
                front: true,
                bar: true,
                ..Default::default()
            }]);
            a.l.lock_now();
            a.wait(0.5);
            assert!(a.l.mouse_taps(), "the lock screen gets it");
            a.swipe_in();
            a.wait(after);
            let mut up = a.l.lock.up.x;
            for (i, x) in [500.0, 520.0, 560.0, 600.0].into_iter().enumerate() {
                // By the title bar, to the right.
                assert!(!a.l.mouse_taps() && a.l.lock.on);
                if finger {
                    let t = if i == 0 { Touch::Down } else { Touch::Move };
                    a.l.desk_finger(t, 0, x, 185.0);
                } else {
                    a.l.desk_move(x, 185.0);
                    if i == 0 {
                        a.l.desk_button(0x110, true);
                    }
                }
                a.wait(1.01 / 60.0);
                assert!(a.l.lock.up.x > up || !a.l.lock.on);
                up = a.l.lock.up.x;
            }
            if finger {
                a.l.desk_finger(Touch::Up, 0, 600.0, 185.0);
            } else {
                a.l.desk_button(0x110, false);
            }
            assert_eq!(a.l.desk.wins[0].rect.x, 400, "the window came along");
            a.wait(1.0);
            assert!(!a.l.lock.on && !a.l.mouse_taps());
        }
    }
}

#[test]
fn recent_apps() {
    for (w, h) in [(412, 869), (1280, 800)] {
        let mut a = launcher(w, h, 3, &[]);
        let (wf, hf) = (w as f32, h as f32);
        let up_and_hold = |a: &mut Hand| {
            a.l.finger(Touch::Down, 1, wf / 2.0, hf - 2.0, a.t);
            for i in 1..=10 {
                a.wait(0.02);
                a.l.finger(Touch::Move, 1, wf / 2.0, hf - 2.0 - 20.0 * i as f32, a.t);
            }
            a.wait(0.5);
            a.l.finger(Touch::Up, 1, wf / 2.0, hf - 202.0, a.t);
            a.wait(0.8);
        };
        up_and_hold(&mut a);
        assert!(a.l.recents.on && a.l.recents.list.is_empty());
        a.press(wf / 2.0, hf / 2.0);
        assert!(!a.l.recents.on);
        for id in ["notes", "x0", "x1"] {
            a.l.launch(id);
            a.l.window_ready(id);
            a.wait(1.0);
        }
        a.l.actions();
        up_and_hold(&mut a);
        a.l.hard_key(1, 1);
        assert!(!a.l.recents.on);
        a.wait(0.3);
        up_and_hold(&mut a);
        let ids = |a: &Hand| {
            a.l.recents
                .list
                .iter()
                .map(|r| r.0.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&a), ["@notes", "x0", "x1"]);
        assert!(
            a.l.front().is_none()
                && a.l
                    .scene()
                    .iter()
                    .all(|p| matches!(p.id, Id::Cover | Id::List))
        );
        for p in a.l.scene() {
            let s = &a.l.layers[p.id as usize].s;
            assert_eq!(p.from.clip(&s.bounds()), p.from);
        }
        // Up and away ends the one in the middle, which is the latest.
        a.l.actions();
        a.pull((wf / 2.0, hf / 2.0), (wf / 2.0, hf * 0.15));
        a.wait(0.5);
        assert_eq!(a.l.actions(), [Action::Close("x1".into())]);
        assert_eq!(ids(&a), ["@notes", "x0"]);
        // Sideways to the first, and open it.
        a.pull((wf * 0.3, hf / 2.0), (wf * 0.9, hf / 2.0));
        a.wait(1.0);
        a.press(wf / 2.0, hf / 2.0);
        a.wait(1.0);
        assert!(a.l.front() == Some("@notes") && !a.l.recents.on);
        a.l.window_gone("x0");
        assert_eq!(ids(&a), ["@notes"]);
    }
}

/// Windows of the portal, such as for choosing a file, when no other app is in front.
#[test]
fn a_question_comes_forward_and_goes_back() {
    let mut a = launcher(412, 892, 3, &[]);
    let asked = |a: &mut Hand| {
        a.l.ask();
        let launch = |x: &Action| matches!(x, Action::Launch(p) if p.id == ASKED);
        let n = a.l.actions().iter().filter(|x| launch(x)).count();
        a.l.window_ready(ASKED);
        a.wait(1.0);
        n
    };
    // From the home screen, and back to it. The server may ask more than once.
    assert_eq!((asked(&mut a), asked(&mut a)), (1, 0));
    assert!(a.l.front() == Some(ASKED) && a.l.settled());
    a.l.window_gone(ASKED);
    a.wait(1.0);
    assert!(a.l.front().is_none());
    // Over one of our own apps, which comes back.
    a.l.show("notes", "");
    a.wait(1.0);
    assert_eq!(asked(&mut a), 1);
    assert_eq!(a.l.front(), Some(ASKED));
    a.l.window_gone(ASKED);
    a.wait(1.0);
    assert_eq!(a.l.front(), Some("@notes"));
    assert!(a.l.recents.list.iter().all(|r| r.0 != ASKED));
    // Swiped away: it stays among the recent apps, under a name, until it is answered.
    asked(&mut a);
    a.l.leave_window();
    a.wait(1.0);
    assert!(a.l.front().is_none() && a.l.recents.list.iter().any(|r| r.0 == ASKED));
    assert!(!a.l.label(ASKED).is_empty());
    a.l.window_gone(ASKED);
    assert!(a.l.recents.list.iter().all(|r| r.0 != ASKED));
    // Not over a finger or the lock screen, but after them.
    a.l.finger(Touch::Down, 1, 200.0, 400.0, a.t);
    assert_eq!(asked(&mut a), 0);
    a.l.finger(Touch::Up, 1, 200.0, 400.0, a.t);
    a.l.lock.on = true;
    a.l.ask();
    assert!(a.l.front().is_none());
    a.l.lock.on = false;
    assert_eq!(asked(&mut a), 1);
}

#[test]
fn the_login_screen_stays() {
    for (w, h) in [(412, 869), (1280, 800)] {
        let mut a = launcher(w, h, 3, &[]);
        let (wf, hf) = (w as f32, h as f32);
        a.l.greet(
            ["ana", "rui"]
                .map(|n| crate::users::people::Person {
                    name: n.into(),
                    full: n.into(),
                    me: false,
                })
                .to_vec(),
        );
        a.wait(0.5);
        // Nothing gets past it: not swipes, not the panel, not locking again.
        a.pull((wf / 2.0, hf - 2.0), (wf / 2.0, hf * 0.2));
        a.pull((wf / 2.0, hf * 0.2), (wf / 2.0, hf * 0.95));
        a.pull((wf / 2.0, 2.0), (wf / 2.0, hf * 0.9));
        a.l.lock_now();
        a.wait(1.0);
        assert!(a.l.locked() && a.l.front().is_none() && a.l.shade.open.x < 0.01);
        assert!(
            !a.l.actions()
                .iter()
                .any(|x| matches!(x, Action::Leave(_) | Action::Open(..)))
        );
    }
}

#[test]
fn the_first_setup_ends() {
    for (w, h) in [(412, 869), (360, 640), (1280, 800)] {
        let mut a = launcher(w, h, 3, &[("setupDone", false.into())]);
        a.l.show("setup", "");
        a.wait(1.0);
        let next = (w as f32 - 50.0, h as f32 - a.l.nav() as f32 - 36.0);
        // Six steps: there is no Wi-Fi here to ask about.
        for _ in 0..6 {
            assert_eq!(a.l.front(), Some("@setup"));
            a.press(next.0, next.1);
            a.wait(1.0);
        }
        assert!(a.l.front().is_none() && a.l.cfg.on("setupDone"), "{w}x{h}");
    }
}

#[test]
fn first_setup_can_be_skipped_and_run_again() {
    let mut a = launcher(360, 640, 0, &[("setupDone", false.into())]);
    a.l.show("setup", "");
    a.wait(1.0);
    a.press(55.0, (a.l.h - a.l.nav() - 36) as f32);
    a.wait(1.0);
    assert!(a.l.front().is_none() && a.l.cfg.on("setupDone"));
    assert!(a.l.actions().contains(&Action::Save(vec!["setupDone"])));
    a.l.show("setup", "");
    a.wait(0.8);
    assert_eq!(a.l.front(), Some("@setup"));
    assert!(!a.l.can_screenshot());
}

#[test]
fn the_drawer_searches_with_a_physical_keyboard() {
    let mut a = launcher(412, 840, 0, &[]);
    a.swipe((200.0, 610.0), (200.0, 120.0));
    a.wait(1.0);
    assert!(a.l.opened());
    assert_eq!(a.l.keys.to, Typing::Nobody);
    for key in [46, 30, 38] {
        a.l.hard_key(key, 1);
        a.l.hard_key(key, 0);
    }
    assert_eq!(a.l.query, "cal");
    assert_eq!(a.l.keys.to, Typing::Nobody);
    a.l.hard_key(1, 1);
    assert!(a.l.opened() && a.l.query.is_empty());
    for key in [50, 22, 31, 28] {
        a.l.hard_key(key, 1);
    }
    assert_eq!(a.launched(), ["music"]);
}

#[test]
fn screenshot_shortcuts_respect_the_lock_and_open_gallery() {
    let mut a = launcher(412, 840, 0, &[]);
    for state in [1, 2, 0] {
        a.l.hard_key(99, state);
    }
    assert_eq!(a.l.actions(), [Action::Screenshot]);

    a.l.power_button(true, a.t);
    a.wait(1.5);
    let choice =
        a.l.lock
            .choices
            .iter()
            .find(|(_, what)| *what == super::locker::MenuChoice::Screenshot)
            .unwrap()
            .0;
    let (x, y) = choice.middle();
    a.l.finger(Touch::Up, 0, x, y, a.t);
    assert!(!a.l.lock.menu && a.l.actions().contains(&Action::Screenshot));
    let mut original = Surface::new(a.l.w, a.l.h);
    a.l.compose(&mut original);
    let shot = crate::screen::screenshot::frame(&mut a.l);
    assert!(shot.px == original.px);

    a.l.shot_taken(&std::sync::Arc::new(shot));
    a.l.screenshot_finished(Ok("/test/Screenshot.png".into()));
    a.wait(0.2);
    assert!(a.l.scene().iter().any(|p| p.id == Id::Shot));
    a.l.open_note(super::shade::SCREENSHOT_NOTE);
    a.wait(1.0);
    assert_eq!(a.l.front(), Some("@gallery"));

    a.l.set_screen(false);
    a.l.actions();
    a.l.hard_key(210, 1);
    assert!(a.l.is_dark() && a.l.actions().is_empty());
    a.l.lock_now();
    a.l.set_screen(true);
    a.l.actions();
    a.l.hard_key(99, 1);
    assert!(a.l.actions().is_empty());
}

#[test]
fn a_real_keyboard() {
    let mut a = launcher(1280, 800, 3, &[]);
    let press = |a: &mut Hand, codes: &[u16]| {
        for &c in codes {
            a.l.hard_key(c, 1);
            a.l.hard_key(c, 0);
        }
        a.wait(0.8);
    };
    // Into a search field, with Shift and Caps Lock, which leaves digits alone.
    let (x, y) = a.l.d.search.middle();
    a.press(x, y);
    a.wait(1.5);
    a.l.hard_key(42, 1);
    press(&mut a, &[30]);
    a.l.hard_key(42, 0);
    press(&mut a, &[48, 58, 46, 3, 58, 57, 32, 14]);
    assert_eq!(a.l.query, "AbC2 ");
    // The app in front gets its keys raw, and the key with the logo goes home.
    a.l.launch("x1");
    a.l.window_ready("x1");
    a.wait(1.0);
    a.l.actions();
    press(&mut a, &[30]);
    assert_eq!(a.l.actions(), [Action::Key(30, 1), Action::Key(30, 0)]);
    press(&mut a, &[125]);
    a.wait(0.6);
    assert!(a.l.front().is_none());
    // Escape goes back, and out.
    a.l.show("notes", "");
    a.wait(1.0);
    press(&mut a, &[1]);
    assert!(a.l.front().is_none());
    a.l.lock_now();
    a.wait(0.3);
    press(&mut a, &[57]);
    assert!(!a.l.locked());
    for c in "aZ 1!\\|`~?".chars() {
        let (code, shift) = keys::key_for(c).unwrap();
        a.l.show_keys(Typing::Search);
        a.l.query.clear();
        if shift {
            a.l.hard_key(42, 1)
        }
        a.l.hard_key(code as u16, 1);
        a.l.hard_key(42, 0);
        assert_eq!(a.l.query, c.to_string());
    }
}

#[test]
fn home_and_recents_from_the_app_list() {
    let mut a = launcher(1280, 800, 60, &[]);
    for hold in [false, true] {
        a.pull((640.0, 600.0), (640.0, 150.0));
        a.wait(1.0);
        assert!(a.l.opened());
        a.l.finger(Touch::Down, 1, 640.0, 798.0, a.t);
        for i in 1..=10 {
            a.wait(0.02);
            a.l.finger(Touch::Move, 1, 640.0, 798.0 - 20.0 * i as f32, a.t);
        }
        if hold {
            a.wait(0.5);
        }
        a.l.finger(Touch::Up, 1, 640.0, 598.0, a.t);
        a.wait(1.0);
        assert!(!a.l.opened() && a.l.recents.on == hold);
    }
}

#[test]
fn an_app_goes_back_into_its_icon() {
    for (w, h) in [(412, 869), (869, 412), (1280, 800)] {
        let mut a = launcher(w, h, 3, &[]);
        let (wf, hf) = (w as f32, h as f32);
        let (x, y) = a.icon("calculator");
        a.l.launch("calculator");
        a.wait(1.0);
        let before = a.l.layers[Id::App as usize].s.px.clone();
        // A short pull that stops: it comes back, with its corners.
        a.down(wf / 2.0, hf - 2.0);
        a.to((wf / 2.0, hf - 2.0), (wf / 2.0, hf - 42.0), 0.2);
        assert!(a.l.moves() && !a.l.solid(Id::App));
        a.wait(0.1);
        a.up(wf / 2.0, hf - 42.0);
        a.wait(1.0);
        assert!(
            a.l.settled() && !a.l.moves() && a.l.layers[Id::App as usize].s.px == before,
            "{w}x{h}"
        );
        // A flick: smaller and smaller, and onto the icon.
        a.swipe((wf / 2.0, hf - 2.0), (wf / 2.0, hf * 0.6));
        let mut last = w;
        let mut end = Rect::default();
        for _ in 0..90 {
            a.wait(1.01 / 60.0);
            let Some(p) =
                a.l.scene()
                    .into_iter()
                    .find(|p| matches!(p.id, Id::App | Id::Mini))
            else {
                break;
            };
            assert!(p.to.w <= last + 1, "{p:?} after {last}");
            (last, end) = (p.to.w, p.to);
        }
        assert!(a.l.front().is_none(), "{w}x{h}");
        let (ex, ey) = end.middle();
        assert!(
            (ex - x).hypot(ey - y) < 4.0 && (end.w - a.l.d.icon).abs() < 8,
            "{end:?} for {x},{y}"
        );
    }
}

#[test]
fn along_the_pill_to_the_last_app() {
    let mut a = launcher(1280, 800, 3, &[]);
    for id in ["notes", "clock"] {
        a.l.launch(id);
        a.wait(1.0);
    }
    a.swipe((500.0, 798.0), (900.0, 790.0));
    a.wait(1.0);
    assert!(a.l.front() == Some("@notes") && a.l.settled() && !a.l.recents.on);
    // Holding the pill shows them all, and a tap only says how it works.
    a.tap(640.0, 790.0);
    a.wait(0.1);
    assert!(a.l.popped().is_some() && a.l.settled());
    a.down(640.0, 790.0);
    a.wait(0.6);
    assert!(a.l.recents.on);
}

#[test]
fn the_device_is_turned() {
    for (w, h) in [(412, 869), (1280, 800)] {
        let shape = if w < h { "hole" } else { "notch" };
        let mut a = launcher(
            w,
            h,
            40,
            &[
                ("cutout", shape.into()),
                ("cutX", 0.871.into()),
                ("cutW", 68.0.into()),
            ],
        );
        a.l.set_rotates();
        let depth = cutout::depth(&a.l.cfg, w, h);
        assert_eq!(depth > 0, shape == "notch");
        for id in ["", "calculator", "clock", "settings", "notes", "x3"] {
            if !id.is_empty() {
                a.l.launch(id);
                a.l.window_ready(id);
                a.wait(1.0);
            }
            for n in 0..4 {
                assert!(a.l.calm());
                let side = n % 2 == 1;
                let (nw, nh) = if side { (h - depth, w) } else { (w, h) };
                a.l.resize(nw, nh, n);
                assert_eq!((a.l.w, a.l.h, a.l.d.cut.is_none()), (nw, nh, side));
                // The hole of an S10+ is in the corner beside the clock then, or far away at the bottom.
                if side && depth == 0 {
                    let b = a.l.d.bar;
                    assert_eq!(
                        (b.left.0 > 34, b.right.1 == nw - 20),
                        (n == 1, true),
                        "{b:?}"
                    );
                }
                a.wait(0.5);
                let mut s = Surface::new(nw, nh);
                a.l.compose(&mut s);
                for i in 0..LAYERS {
                    a.l.layers[i].damage.clear();
                }
                let front =
                    a.l.front()
                        .map(|f| f.trim_start_matches('@').to_owned())
                        .unwrap_or_default();
                assert!(front == id || id == "settings", "{front} for {id}");
                // Everything is still where a finger finds it.
                assert!(
                    a.l.placed
                        .iter()
                        .all(|p| a.l.cell(p.1).h >= a.l.d.icon && p.1.row < a.l.d.rows as usize)
                );
            }
            a.l.home();
            a.swipe(
                (a.l.w as f32 / 2.0, a.l.h as f32 - 2.0),
                (a.l.w as f32 / 2.0, a.l.h as f32 * 0.5),
            );
            a.wait(1.5);
            a.l.home();
            a.wait(1.0);
        }
    }
}

#[test]
fn recents_from_home() {
    for (w, h) in [(412, 869), (869, 412), (1280, 800)] {
        let mut a = launcher(w, h, 10, &[]);
        a.l.launch("notes");
        a.l.window_ready("notes");
        a.wait(1.0);
        a.l.home();
        a.wait(1.5);
        let (x, dock) = (w as f32 / 2.0, a.l.d.dock.y as f32 + 4.0);
        for (from, hold) in [(h as f32 - 2.0, true), (dock, true), (dock, false)] {
            a.l.finger(Touch::Down, 1, x, from, a.t);
            for i in 1..=10 {
                a.wait(1.01 / 60.0);
                a.l.finger(Touch::Move, 1, x, from - 20.0 * i as f32, a.t);
            }
            if hold {
                a.wait(0.4);
            }
            a.l.finger(Touch::Up, 1, x, from - 200.0, a.t);
            a.wait(1.0);
            assert_eq!(
                (a.l.recents.on, a.l.opened()),
                (hold, !hold),
                "{w}x{h} from {from}"
            );
            if hold {
                assert_eq!(a.l.recents.list.len(), 1);
            }
            a.l.home();
            a.wait(1.0);
        }
        a.press(x, h as f32 - 8.0);
        a.wait(0.5);
        assert!(a.l.recents.on, "a tap on the bar");
    }
}

#[test]
fn the_dock_takes_and_gives_back_apps() {
    let mut a = launcher(1080, 2280, 6, &[]);
    a.wait(1.0);
    let before = a.l.dock();
    assert!(a.l.dock_room("x0"));
    a.l.run(Do::ToDock("x0".into()));
    a.wait(1.0);
    assert_eq!(a.l.dock().last().map(String::as_str), Some("x0"));
    assert!(a.l.actions().contains(&Action::Save(vec!["dock"])));
    assert!(!a.l.dock_room("x0"));
    a.l.run(Do::OutOfDock("x0".into()));
    a.wait(1.0);
    assert_eq!(a.l.dock(), before);
}

#[test]
fn blur_is_taken_once_for_each_opening() {
    for (w, h) in [(1280, 800), (412, 892)] {
        let mut a = launcher(w, h, 90, &[("blur", true.into())]);
        a.wait(0.2);
        let (wf, hf) = (w as f32, h as f32);
        let n = a.l.redraws;
        a.swipe((wf / 2.0, hf * 0.55), (wf / 2.0, hf * 0.1));
        a.wait(1.0);
        assert_eq!(a.l.sheet.x, hf);
        assert!(!a.l.solid(Id::Sheet), "the list lets the blur through");
        a.swipe((2.0, hf * 0.8), (2.0, hf * 0.3));
        a.wait(3.0);
        a.l.roll.to = Some(0.0);
        a.wait(1.0);
        a.swipe((2.0, hf * 0.3), (2.0, hf * 0.9));
        a.wait(1.0);
        assert_eq!(a.l.sheet.x, 0.0);
        // The home screen and its blurred copy, once, besides what moving draws without blur.
        let most = 2 * (w * h) as u64 + 2 * 28 * w as u64 + 40 * 32 * 16;
        assert!(a.l.redraws - n <= most, "{} > {most}", a.l.redraws - n);
    }
}

#[test]
fn tablet_settings_show_the_list_beside_the_page() {
    let mut a = launcher(1280, 800, 0, &[]);
    a.l.launch("settings");
    a.wait(1.);
    assert_eq!(a.l.front(), Some("@prefs"));
    let at = a.l.host_at().unwrap();
    let v = a.l.hosts.all[at].side_view;
    assert!(
        a.l.hosts.all[at].side_pic.h > v.h,
        "the list is taller than the screen, so it scrolls"
    );
    let x = v.x as f32 + v.w as f32 / 2.0;
    let (from, to) = ((v.y + v.h * 3 / 4) as f32, (v.y + v.h / 4) as f32);
    a.l.finger(Touch::Down, 1, x, from, a.t);
    for i in 1..=10 {
        a.wait(1.0 / 60.0);
        let y = from + (to - from) * i as f32 / 10.0;
        a.l.finger(Touch::Move, 1, x, y, a.t);
    }
    a.l.finger(Touch::Up, 1, x, to, a.t);
    // Let go while moving, it glides on.
    let flung = a.l.hosts.all[at].side_y;
    a.wait(1.);
    let h = &a.l.hosts.all[at];
    assert!(h.side_y > flung, "{} {flung}", h.side_y);
    // Test scene motion on a static page. About refreshes when its device probes return.
    let n = crate::launcher::settings::PAGES
        .iter()
        .position(|p| p.0 == "Gestures")
        .unwrap();
    let r = h
        .side_hits
        .iter()
        .find(|hit| matches!(hit.what, pshell_kit::pen::What::Tap((_, i)) if i == n as i64))
        .unwrap()
        .r;
    let y = (r.y + v.y) as f32 - h.side_y + r.h as f32 / 2.0;
    a.press(x, y);
    // The new page slides in from the right, and only moves to get there.
    let n = a.l.redraws;
    let put = a.l.host_list().unwrap();
    assert!(put.to.x > a.l.hosts.all[at].viewport.x, "{put:?}");
    a.wait(1.);
    assert!(a.l.redraws - n < 1000, "{}", a.l.redraws - n);
    assert_eq!(a.l.host_list().unwrap().to.x, a.l.hosts.all[at].viewport.x);
    let h = &a.l.hosts.all[at];
    assert_eq!(h.view.title, "Settings");
    assert!(
        matches!(&h.view.body[0], crate::native::Item::Text { text, .. } if text == "Gestures"),
        "the page beside it changed"
    );
    assert!(!h.view.back, "the list is there instead of a way back");
}

#[test]
fn holding_a_letter_offers_its_accents() {
    let mut a = launcher(412, 892, 0, &[]);
    // In the app list, whose search is kept only while it is open.
    a.swipe((206.0, 892.0 * 0.55), (206.0, 892.0 * 0.1));
    a.wait(1.);
    a.l.show_keys(Typing::Search);
    a.wait(1.);
    let top = a.l.h as f32 - a.l.keys.up.x;
    let at = |a: &Hand, c: char| {
        let r =
            a.l.keys
                .list
                .iter()
                .find(|k| k.1 == Key::Char(c))
                .unwrap()
                .0;
        (
            r.x as f32 + r.w as f32 / 2.0,
            top + r.y as f32 + r.h as f32 / 2.0,
        )
    };
    // A quick tap is still the letter itself.
    let (x, y) = at(&a, 'e');
    a.press(x, y);
    assert_eq!(a.l.query, "e");
    // Held, it shows é first; sliding along picks è.
    a.l.finger(Touch::Down, 0, x, y, a.t);
    a.wait(0.6);
    let boxes = a.l.keys.alts.as_ref().expect("the accents show").2.clone();
    let b = boxes[2];
    let (bx, by) = (b.x as f32 + b.w as f32 / 2.0, top + b.y as f32 + 4.0);
    a.l.finger(Touch::Move, 0, bx, by, a.t);
    a.l.finger(Touch::Up, 0, bx, by, a.t);
    a.wait(0.1);
    assert_eq!(a.l.query, "eè");
    assert!(a.l.keys.alts.is_none());
}

#[test]
fn the_keyboard_has_a_page_of_emoji() {
    let mut a = launcher(412, 892, 0, &[]);
    a.swipe((206.0, 892.0 * 0.55), (206.0, 892.0 * 0.1));
    a.wait(1.);
    a.l.show_keys(Typing::Search);
    a.wait(1.);
    let found = a.l.keys.list.iter().any(|k| k.1 == Key::Emoji);
    // Only where an emoji font is installed, as Noto Color Emoji.
    assert_eq!(found, a.l.text.has_emoji());
    if !found {
        return;
    }
    let top = a.l.h as f32 - a.l.keys.up.x;
    let tap = |a: &mut Hand, k: Key| {
        let r = a.l.keys.list.iter().find(|x| x.1 == k).unwrap().0;
        a.press(
            r.x as f32 + r.w as f32 / 2.0,
            top + r.y as f32 + r.h as f32 / 2.0,
        );
    };
    tap(&mut a, Key::Emoji);
    tap(&mut a, Key::Char('😀'));
    tap(&mut a, Key::Symbols);
    tap(&mut a, Key::Char('a'));
    assert_eq!(a.l.query, "😀a");
}

/// Pulled down from the middle of the list and let go of at once, it goes back up. Its top came along on the way, and
/// may not stay among the apps.
#[test]
fn a_list_that_was_nearly_closed_is_whole_again() {
    for blur in [false, true] {
        let mut a = launcher(412, 892, 90, &[("blur", blur.into())]);
        a.swipe((206.0, 500.0), (206.0, 90.0));
        a.wait(1.0);
        a.l.roll.x = 300.0;
        a.wait(0.5);
        let sheet = |a: &Hand| a.l.layers[Id::Sheet as usize].s.clone();
        let (was, seen) = (sheet(&a), picture(&mut a));
        a.l.sheet.jump(800.0);
        a.l.sheet.go(892.0, 0.0);
        picture(&mut a);
        assert!(a.l.stamped && sheet(&a) != was);
        a.wait(1.0);
        assert_eq!((a.l.sheet.x, a.l.roll.x), (892.0, 300.0));
        assert!(
            sheet(&a) == was,
            "blur {blur}: the top is still in the list"
        );
        assert!(picture(&mut a) == seen);
    }
}

/// With a chip that blurs, the processor has nothing of that layer until it needs it. Then it has to be the same.
#[test]
fn what_the_chip_blurred_is_there_for_the_processor_too() {
    for drawn in [false, true] {
        let run = |chip: bool| {
            let set = [("nav", "buttons".into()), ("blur", true.into())];
            let mut a = launcher(412, 892, 0, &set);
            a.l.chip = chip;
            a.swipe((206.0, 500.0), (206.0, 90.0));
            a.wait(1.0);
            a.l.scene();
            assert_eq!(a.l.snap.is_some(), chip);
            if let Some(s) = &mut a.l.snap {
                s.drawn = drawn.then(Instant::now);
                assert!(a.l.layers[Id::Behind as usize].damage.is_empty());
            }
            a
        };
        // A picture of the screen, the glass of the keyboard, and the light on a button.
        let (mut a, mut b) = (run(false), run(true));
        assert!(picture(&mut a) == picture(&mut b));
        assert!(b.l.snap.is_none());
        // What the chip has already isn't sent to it.
        assert_eq!(b.l.layers[Id::Behind as usize].damage.is_empty(), drawn);

        let (mut a, mut b) = (run(false), run(true));
        a.l.show_keys(Typing::Search);
        b.l.show_keys(Typing::Search);
        assert!(a.l.keys_back.is_some() && a.l.keys_back == b.l.keys_back);

        let (mut a, mut b) = (run(false), run(true));
        for l in [&mut a.l, &mut b.l] {
            l.finger(Touch::Down, 0, 206.0, 880.0, 9.0);
        }
        assert!(b.l.snap.is_none());
        assert!(picture(&mut a) == picture(&mut b));
    }
}

#[test]
fn the_keyboard_frost_follows_what_is_behind_it() {
    let mut a = launcher(412, 892, 0, &[("blur", true.into())]);
    a.l.launch("notes");
    a.wait(1.);
    a.l.show_keys(Typing::Native);
    a.wait(1.);
    assert!(a.l.keys_back.is_some());
    let first = a.l.frost_at;
    // The app keeps drawing under it for two seconds.
    let low = Rect::new(0, a.l.h - 50, a.l.w, 40);
    let mut taken = 0;
    let mut last = first;
    for _ in 0..120 {
        a.l.drew(Id::App, low);
        a.wait(1.0 / 60.0);
        if a.l.frost_at != last {
            (taken, last) = (taken + 1, a.l.frost_at);
        }
    }
    assert!((2..=5).contains(&taken), "{taken}");
}

#[test]
fn keyboard_layouts_and_kinds_of_emoji() {
    let mut a = launcher(412, 892, 0, &[("kbdLayout", "azerty".into())]);
    a.swipe((206.0, 892.0 * 0.55), (206.0, 892.0 * 0.1));
    a.wait(1.);
    a.l.show_keys(Typing::Search);
    a.wait(1.);
    let first: String =
        a.l.keys
            .list
            .iter()
            .filter_map(|k| match k.1 {
                Key::Char(c) => Some(c),
                _ => None,
            })
            .take(10)
            .collect();
    assert_eq!(first, "azertyuiop");
    // Holding "a" gives its number first, then its accents.
    let top = a.l.h as f32 - a.l.keys.up.x;
    let r =
        a.l.keys
            .list
            .iter()
            .find(|x| x.1 == Key::Char('a'))
            .unwrap()
            .0;
    let (x, y) = (
        r.x as f32 + r.w as f32 / 2.0,
        top + r.y as f32 + r.h as f32 / 2.0,
    );
    a.l.finger(Touch::Down, 7, x, y, a.t);
    a.wait(0.6);
    a.l.finger(Touch::Up, 7, x, y, a.t);
    a.wait(0.2);
    assert_eq!(a.l.query, "1");
    if !a.l.text.has_emoji() {
        return;
    }
    let tap = |a: &mut Hand, k: Key| {
        let r = a.l.keys.list.iter().find(|x| x.1 == k).unwrap().0;
        a.press(
            r.x as f32 + r.w as f32 / 2.0,
            top + r.y as f32 + r.h as f32 / 2.0,
        );
    };
    tap(&mut a, Key::Emoji);
    tap(&mut a, Key::Kind(2));
    tap(&mut a, Key::Char('🐶'));
    assert_eq!(a.l.query, "1🐶");
}

#[test]
fn the_status_bar_shows_what_is_chosen() {
    let mut a = launcher(412, 892, 0, &[("netSpeed", true.into())]);
    a.l.set_time("14:35", "Tuesday", "15 December");
    a.wait(0.2);
    let before = a.l.redraws;
    // The speed shown changes only when its rounded number does.
    a.l.set_speed(356_000.0);
    a.wait(0.2);
    let drawn = a.l.redraws;
    assert!(drawn > before);
    a.l.set_speed(356_100.0);
    a.wait(0.2);
    assert_eq!(a.l.redraws, drawn);
    assert_eq!(super::speed(356_000.0), ("348".into(), "KB/s".into()));
    assert_eq!(super::speed(5.5 * 1048576.0), ("5.5".into(), "MB/s".into()));
}

#[test]
fn lock_screen_shortcuts_want_a_hold() {
    let mut a = launcher(412, 892, 0, &[("lockRight", "dnd".into())]);
    a.l.lock_now();
    a.wait(1.);
    let r =
        a.l.lock
            .hits
            .iter()
            .find(|h| h.1 == super::locker::Press::Corner(1))
            .expect("the shortcut is shown")
            .0;
    let (x, y) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
    // Brushed: nothing, but a word on how.
    a.press(x, y);
    assert!(!a.l.cfg.on("dnd"));
    assert_eq!(a.l.lock.hint, "Hold to use");
    a.l.finger(Touch::Down, 3, x, y, a.t);
    a.wait(0.5);
    a.l.finger(Touch::Up, 3, x, y, a.t);
    a.wait(0.1);
    assert!(a.l.cfg.on("dnd"));
}

#[test]
fn widgets_can_be_added_moved_resized_and_restored() {
    let dir = crate::native::storage::home().join("widget-session");
    let file = dir.join("settings.json");
    std::fs::create_dir_all(&dir).unwrap();
    let make = |w, h| {
        let mut cfg = Config::load(&file);
        cfg.all.insert("blur".into(), false.into());
        Hand {
            l: Launcher::new(w, h, 1.0, cfg, crate::apps::all(false)).unwrap(),
            t: 1.0,
        }
    };
    let mut a = make(412, 840);
    let hold = |a: &mut Hand, point: (f32, f32)| {
        a.l.finger(Touch::Down, 0, point.0, point.1, a.t);
        a.wait(0.55);
        a.l.finger(Touch::Up, 0, point.0, point.1, a.t);
        a.wait(0.4);
    };
    let choose = |a: &mut Hand, choice: Do| {
        let Over::Menu(rows) = &a.l.over else {
            panic!("menu is missing")
        };
        let (r, _) = rows.iter().find(|(_, what)| *what == choice).unwrap();
        let (x, y) = r.middle();
        a.press(x + a.l.over_at.x as f32, y + a.l.over_at.y as f32);
        a.wait(0.5);
    };
    // From the pictures of all of them, which close then.
    let pick = |a: &mut Hand, key: &str| {
        a.wait(1.0);
        assert_eq!(a.l.front(), Some("@prefs"));
        let i = gallery().position(|k| k.0 == key).unwrap();
        a.choose((99, i as i64));
        a.wait(1.0);
        assert_eq!(a.l.front(), None);
    };
    let cell = |a: &Hand, column, row| {
        let (x, y) =
            a.l.cell(Place {
                page: a.l.page_now(),
                column,
                row,
            })
            .middle();
        (x, y + a.l.d.pages.y as f32)
    };
    let wallpaper = (27.0, (a.l.d.status + 30) as f32);
    hold(&mut a, wallpaper);
    choose(&mut a, Do::WidgetPicker);
    pick(&mut a, "clock");
    assert_eq!(a.l.widgets.layout[0].kind, widgets::Kind::Clock);
    let clock_at = cell(&a, 0, 0);
    hold(&mut a, clock_at);
    choose(&mut a, Do::EditWidget(0, widgets::EditKind::Move));
    let to = cell(&a, 1, 0);
    a.press(to.0, to.1);
    assert_eq!(a.l.widgets.layout[0].place.column, 1);
    hold(&mut a, to);
    choose(&mut a, Do::EditWidget(0, widgets::EditKind::Resize));
    let corner = cell(&a, 3, 0);
    a.press(corner.0, corner.1);
    assert_eq!(a.l.widgets.layout[0].width, 3);

    hold(&mut a, wallpaper);
    choose(&mut a, Do::WidgetPicker);
    pick(&mut a, "agenda");
    assert_eq!(a.l.widgets.layout[1].kind, widgets::Kind::Agenda);
    let event = crate::native::agenda::Event {
        id: 1,
        title: "Dentist".into(),
        date: crate::native::agenda::now().date() + chrono::TimeDelta::days(1),
        time: None,
        minutes: 60,
        repeat: String::new(),
        remind: -1,
    };
    std::fs::create_dir_all(dir.join("apps")).unwrap();
    std::fs::write(
        dir.join("apps/calendar.json"),
        crate::native::agenda::write(&[event]),
    )
    .unwrap();
    a.l.set_time("10:30", "Thursday", "17 December");
    let agenda = a.l.widgets.layout[1];
    let (x, y) = cell(&a, agenda.place.column, agenda.place.row);
    let (_, r) = a.l.widget_hit(x, y).unwrap();
    a.press(x, (r.y + 58) as f32);
    a.wait(0.8);
    assert_eq!(a.l.front(), Some("@calendar"));
    assert_eq!(a.l.hosts.all[a.l.host_at().unwrap()].view.title, "Event");
    let saved = a.l.cfg.all["widgets"].clone();
    let portrait = a.l.widgets.layout.clone();
    for action in a.l.actions() {
        crate::act(&a.l, action, false);
    }
    drop(a);
    let mut a = make(412, 840);
    assert_eq!(a.l.widgets.layout, portrait);

    a.l.resize(840, 412, 1);
    a.wait(0.5);
    assert_eq!(a.l.cfg.all["widgets"], saved);
    for widget in &a.l.widgets.layout {
        assert!(widget.place.column + widget.width <= a.l.d.cols as usize);
        assert!(widget.place.row + widget.height <= a.l.d.rows as usize);
        assert!(!a.l.placed.iter().any(|(_, p)| widget.covers(*p)));
    }
    drop(a);
    let mut a = make(840, 412);
    a.l.resize(840, 412, 1);
    assert_eq!(a.l.cfg.all["widgets"], saved);
    a.l.resize(412, 840, 0);
    assert_eq!(a.l.widgets.layout, portrait);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Says where two pictures differ.
fn same(a: &Surface, b: &Surface) {
    let other: Vec<_> = (0..a.h)
        .flat_map(|y| (0..a.w).map(move |x| (x, y)))
        .filter(|&(x, y)| a.at(x, y) != b.at(x, y))
        .collect();
    let (l, r) = (
        other.iter().map(|p| p.0).min(),
        other.iter().map(|p| p.0).max(),
    );
    let (t, b) = (other.first().map(|p| p.1), other.last().map(|p| p.1));
    assert!(
        other.is_empty(),
        "{} pixels in {l:?}..{r:?}, {t:?}..{b:?}",
        other.len()
    );
}

/// The same as far as anybody can see, below the status bar.
fn alike(a: &Surface, b: &Surface, from: i32) {
    let far = |x: i32, y: i32| {
        let (p, q) = (a.at(x, y), b.at(x, y));
        (0..3).any(|i| (p >> (i * 8) & 255).abs_diff(q >> (i * 8) & 255) > 6)
    };
    let n = (from..a.h).flat_map(|y| (0..a.w).map(move |x| (x, y)));
    let n: Vec<_> = n.filter(|&(x, y)| far(x, y)).collect();
    assert!(
        n.is_empty(),
        "{} pixels differ, first {:?}, last {:?}",
        n.len(),
        n[0],
        n[n.len() - 1]
    );
}

/// Everything on the screen, put together as the processor would.
fn picture(a: &mut Hand) -> Surface {
    let mut s = Surface::new(a.l.w, a.l.h);
    a.l.compose(&mut s);
    s
}

#[test]
fn a_page_pushes_the_other_away() {
    let mut a = launcher(412, 892, 0, &[]);
    a.l.open_settings();
    a.wait(1.0);
    let first = picture(&mut a);
    a.l.show("prefs", "Display");
    a.wait(0.05);
    let scene = a.l.scene();
    assert_eq!(
        scene.iter().map(|p| p.id).collect::<Vec<_>>(),
        [Id::App, Id::Past, Id::App]
    );
    // The new page comes from the right, and the old one goes a little to the left under it.
    assert!(
        scene[2].to.x > 0 && scene[2].to.x + scene[2].to.w == 412,
        "{scene:?}"
    );
    assert!(
        scene[1].from.x > 0 && scene[1].to.w == scene[2].to.x,
        "{scene:?}"
    );
    a.wait(1.0);
    assert!(!a.l.page_turns());
    let second = picture(&mut a);
    assert!(first != second);
    // The other way round: the page that is left goes away to the right.
    a.l.host_back();
    a.wait(0.05);
    let scene = a.l.scene();
    assert_eq!(scene[2].id, Id::Past);
    a.wait(1.0);
    assert_eq!(a.l.front(), Some(settings::PANEL));
    assert!(picture(&mut a) == first);
}

#[test]
fn lists_go_past_their_ends_and_come_back() {
    for (id, page) in [("prefs", "Display"), ("settings", "")] {
        goes_past_its_ends(id, page);
    }
}
fn goes_past_its_ends(id: &str, page: &str) {
    let mut a = launcher(412, 892, 0, &[]);
    a.l.show(id, page);
    a.wait(1.0);
    let still = picture(&mut a);
    let list = |a: &Hand| a.l.settings_list().or_else(|| a.l.host_list()).unwrap();
    let top = list(&a).to.y;
    a.l.finger(Touch::Down, 0, 200.0, 300.0, a.t);
    for i in 1..=10 {
        a.wait(1.01 / 60.0);
        a.l.finger(Touch::Move, 0, 200.0, 300.0 + 30.0 * i as f32, a.t);
    }
    let put = list(&a);
    assert!(put.to.y > top + 40 && put.to.y < top + 200, "{put:?}");
    // Nothing of the body is left behind where it was.
    let s = picture(&mut a);
    let back = 0xff00_0000 | a.l.theme.surface;
    assert!((0..412).all(|x| s.at(x, top + 30) == back));
    a.l.finger(Touch::Up, 0, 200.0, 600.0, a.t);
    a.wait(1.5);
    assert!(picture(&mut a) == still);
}

#[test]
fn switches_slide() {
    let mut a = launcher(412, 892, 0, &[("autoRotate", false.into())]);
    a.l.show("prefs", "Display");
    a.wait(1.0);
    let off = picture(&mut a);
    let at = a.l.host_at().unwrap();
    let i = a.l.hosts.all[at]
        .view
        .body
        .iter()
        .position(|i| matches!(i, crate::native::Item::Row(r) if r.title == "Auto-rotate"))
        .unwrap();
    let (r, v) = (a.l.hosts.all[at].place(i), a.l.hosts.all[at].viewport);
    let (x, y) = ((v.x + r.x + r.w / 2) as f32, (v.y + r.y + r.h / 2) as f32);
    a.press(x, y);
    a.wait(0.05);
    let half = picture(&mut a);
    a.wait(1.0);
    let on = picture(&mut a);
    assert!(half != off && half != on && on != off);
    // Only the switch is different from what it was.
    let changed: Vec<_> = (0..892)
        .flat_map(|y| (0..412).map(move |x| (x, y)))
        .filter(|&(x, y)| on.at(x, y) != off.at(x, y))
        .collect();
    assert!(
        changed
            .iter()
            .all(|p| p.0 > 412 - 100 && (p.1 as f32 - y).abs() < 30.0)
    );
}

#[test]
fn dialogs_rise_and_go_down_again() {
    let mut a = launcher(412, 892, 0, &[]);
    let folder = std::env::temp_dir().join(format!("pshell-rise-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    a.l.show("files", folder.to_str().unwrap());
    a.wait(1.0);
    while a.l.hosts.all[a.l.host_at().unwrap()].waits() {
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.wait(0.1);
    }
    let before = picture(&mut a);
    // One of the buttons in the title asks something.
    let at = a.l.host_at().unwrap();
    let mut n = 1; // the first one searches
    while !a.l.host_asks() {
        let hit = a.l.hosts.all[at]
            .action(n)
            .expect("something that asks")
            .middle();
        a.press(hit.0, hit.1);
        a.wait(0.04);
        n += 1;
    }
    let y = |a: &Hand| a.l.dialog_put().map(|p| p.to.y);
    let first = y(&a).unwrap();
    a.wait(0.08);
    assert!(y(&a).unwrap() < first);
    a.wait(1.0);
    assert_eq!(y(&a), None);
    assert!(a.l.host_asks());
    let there = picture(&mut a);
    assert!(there != before);
    a.l.host_back();
    a.wait(0.05);
    assert!(y(&a).is_some());
    a.wait(1.0);
    assert!(y(&a).is_none());
    same(&picture(&mut a), &before);
    std::fs::remove_dir(&folder).unwrap();
}

#[test]
fn a_notification_goes_and_the_rest_comes_up() {
    let mut a = launcher(412, 892, 0, &[]);
    let note = |id| Note {
        id,
        app: "Mail".into(),
        from: String::new(),
        title: format!("Letter {id}"),
        body: "Hello".into(),
        opens: false,
        urgent: false,
    };
    (1..=3).for_each(|i| a.l.note(note(i)));
    a.pull((200.0, 3.0), (200.0, 700.0));
    a.wait(1.0);
    let place = |a: &Hand, id| {
        let hit = a.l.shade.hits.iter().find(|h| h.1 == shade::Item::Note(id));
        hit.map(|h| h.0)
    };
    // The newest is on top. The one in the middle goes.
    let (x, y) = place(&a, 2).unwrap().middle();
    let next = place(&a, 1).unwrap();
    a.pull((x, y), (x + 200.0, y));
    assert!(place(&a, 2).is_some());
    a.wait(1.5);
    assert!(place(&a, 2).is_none() && place(&a, 1).unwrap().y < next.y);
    assert!(a.l.actions().contains(&Action::NoteGone(2)));
    // At rest it looks as if it had been drawn just now.
    let there = picture(&mut a);
    a.l.draw_shade();
    same(&there, &picture(&mut a));
}

#[test]
fn screenshot_from_the_control_center() {
    let mut a = launcher(412, 892, 0, &[]);
    a.pull((200.0, 3.0), (200.0, 700.0));
    a.wait(1.0);
    let hit =
        a.l.shade
            .hits
            .iter()
            .find(|h| h.1 == shade::Item::Shot)
            .unwrap();
    let (x, y) = hit.0.middle();
    a.l.actions();
    a.press(x, y);
    // Not before the control center is out of the picture.
    assert!(!a.l.actions().contains(&Action::Screenshot));
    a.wait(1.5);
    assert!(a.l.actions().contains(&Action::Screenshot));
}

/// Takes a picture as the session does, and says that it was saved.
fn shoot(a: &mut Hand, path: &Path) {
    let pic = std::sync::Arc::new(crate::screen::screenshot::frame(&mut a.l));
    a.l.shot_taken(&pic);
    a.l.screenshot_finished(Ok(path.into()));
}
fn shot_there(a: &mut Hand) -> Option<Rect> {
    let scene = a.l.scene();
    scene.iter().find(|p| p.id == Id::Shot).map(|p| p.to)
}
impl Hand {
    fn edit(&mut self, what: editor::What) {
        let hit = self.l.edit.hits.iter().find(|h| h.1 == what);
        let (x, y) = hit
            .unwrap_or_else(|| panic!("{what:?} isn't there"))
            .0
            .middle();
        self.press(x, y);
    }
}

#[test]
fn a_new_screenshot_waits_in_the_corner() {
    for app in ["", "settings", "files", "calculator"] {
        let mut a = launcher(412, 892, 0, &[]);
        if !app.is_empty() {
            a.l.show(app, "");
            a.wait(1.2);
        }
        let before = picture(&mut a);
        shoot(&mut a, Path::new("/test/a.png"));
        // From the whole screen into the corner.
        a.wait(0.05);
        let first = shot_there(&mut a).unwrap();
        a.wait(1.0);
        let r = shot_there(&mut a).unwrap();
        assert!(
            first.w > 2 * r.w && r.x < 20 && r.w < 140 && r.y + r.h < 892,
            "{app} {r:?}"
        );
        // It doesn't get into the next picture.
        alike(&before, &crate::screen::screenshot::frame(&mut a.l), 30);
        shoot(&mut a, Path::new("/test/b.png"));
        a.wait(1.0);
        // A finger sends it away.
        let (x, y) = shot_there(&mut a).unwrap().middle();
        a.pull((x, y), (x - 60.0, y));
        a.wait(0.8);
        assert!(shot_there(&mut a).is_none());
        // Otherwise it goes by itself.
        shoot(&mut a, Path::new("/test/c.png"));
        a.wait(4.0);
        assert!(shot_there(&mut a).is_some());
        a.wait(3.0);
        assert!(shot_there(&mut a).is_none() && !a.l.edit.on);
        alike(&before, &picture(&mut a), 30);
        // What it said is in the control center.
        assert!(a.l.shade.notes.iter().any(|n| n.body == "c.png"));
    }
}

#[test]
fn a_screenshot_is_cut_drawn_on_and_saved() {
    use editor::What;
    let dir = crate::native::storage::home().join("editor-test");
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("Shot.png");
    let mut a = launcher(412, 892, 0, &[]);
    a.l.show("settings", "");
    a.wait(1.2);
    let before = picture(&mut a);
    shoot(&mut a, &file);
    a.wait(1.0);
    let (x, y) = shot_there(&mut a).unwrap().middle();
    a.press(x, y);
    a.wait(1.5);
    assert!(a.l.edit.on && a.l.scene().len() == 1);
    let whole = a.l.edit.edit.clone();
    assert_eq!(whole.crop, [0.0, 0.0, 412.0, 892.0]);

    // The corner at the top left, a quarter in.
    let [px, py, pw, ph] = a.l.edit_place();
    a.pull(
        (px + 2.0, py + 2.0),
        (px + 2.0 + pw / 4.0, py + 2.0 + ph / 4.0),
    );
    let c = a.l.edit.edit.crop;
    assert!(
        (c[0] - 103.0).abs() < 3.0 && (c[1] - 223.0).abs() < 3.0 && c[2] == 412.0,
        "{c:?}"
    );
    // Back and forth.
    a.edit(What::Undo);
    assert_eq!(a.l.edit.edit, whole);
    a.edit(What::Redo);
    assert_eq!(a.l.edit.edit.crop, c);

    // A line on what is left, close to the middle.
    a.edit(What::Tool(Some(crate::draw::marks::Tool::Pen)));
    a.wait(0.1);
    let [px, py, pw, ph] = a.l.edit_place();
    let mid = (px + pw / 2.0, py + ph / 2.0);
    a.pull((mid.0 - 40.0, mid.1), (mid.0 + 40.0, mid.1));
    a.wait(0.1);
    assert_eq!(a.l.edit.edit.marks.len(), 1);
    let red = |c: u32| c & 0xffffff == 0xe5484d;
    assert!(red(picture(&mut a).at(mid.0 as i32, mid.1 as i32)));

    // It asks before that is lost.
    a.edit(What::Close);
    assert!(a.l.edit.on);
    a.edit(What::Keep);
    a.edit(What::Save);
    for _ in 0..200 {
        std::thread::sleep(std::time::Duration::from_millis(5));
        a.wait(0.02);
        if !a.l.edit_waits() {
            break;
        }
    }
    a.wait(8.0);
    assert!(!a.l.edit.on);
    alike(&before, &picture(&mut a), 30);
    let out = image::open(dir.join("Shot_edited.png"))
        .unwrap()
        .into_rgb8();
    let (w, h) = ((c[2] - c[0]).round() as i32, (c[3] - c[1]).round() as i32);
    assert!((out.width() as i32 - w).abs() <= 1 && (out.height() as i32 - h).abs() <= 1);
    assert_eq!(
        out.get_pixel(out.width() / 2, out.height() / 2).0,
        [0xe5, 0x48, 0x4d]
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn drawing_lands_where_the_finger_was() {
    use crate::draw::marks::Tool;
    use editor::What;
    let mut a = launcher(412, 892, 0, &[]);
    a.l.show("settings", "");
    a.wait(1.2);
    shoot(&mut a, Path::new("/test/a.png"));
    a.wait(1.0);
    let (x, y) = shot_there(&mut a).unwrap().middle();
    a.press(x, y);
    a.wait(1.0);
    for turn in 0..4 {
        a.edit(What::Tool(None));
        if turn > 0 {
            a.edit(What::Turn);
        }
        a.edit(What::Tool(Some(Tool::Frame)));
        // Two fingers bring it closer.
        let (x, y) = a.l.edit.canvas.middle();
        a.l.finger(Touch::Down, 0, x - 30.0, y, a.t);
        a.l.finger(Touch::Down, 1, x + 30.0, y, a.t);
        for i in 0..8 {
            let d = 30.0 + 5.0 * i as f32;
            a.l.finger(Touch::Move, 0, x - d, y + i as f32, a.t);
            a.l.finger(Touch::Move, 1, x + d, y + i as f32, a.t);
            a.wait(0.02);
        }
        a.l.finger(Touch::Up, 0, x, y, a.t);
        a.l.finger(Touch::Up, 1, x, y, a.t);
        a.wait(0.05);
        assert!(
            a.l.edit.zoom > 2.0 && a.l.edit.edit.marks.is_empty(),
            "{turn}"
        );
        let clean = picture(&mut a);
        // While the finger is down it looks as it does afterwards.
        a.l.finger(Touch::Down, 0, x - 50.0, y - 40.0, a.t);
        a.l.finger(Touch::Move, 0, x, y, a.t);
        a.l.finger(Touch::Move, 0, x + 50.0, y + 40.0, a.t);
        let live = picture(&mut a);
        a.l.finger(Touch::Up, 0, x + 50.0, y + 40.0, a.t);
        a.wait(0.05);
        let done = picture(&mut a);
        let c = a.l.edit.canvas;
        let mut far = 0;
        for yy in c.y..c.y + c.h {
            for xx in 0..412 {
                let d = |s: &Surface| {
                    let (p, q) = (s.at(xx, yy), live.at(xx, yy));
                    (0..3)
                        .map(|i| (p >> (i * 8) & 255).abs_diff(q >> (i * 8) & 255))
                        .max()
                };
                far += (d(&done) > Some(120)) as i32;
            }
        }
        assert!(far < 60, "turned {turn} times: {far} pixels are elsewhere");
        a.edit(What::Undo);
        alike(&clean, &picture(&mut a), a.l.edit.canvas.y);
    }
}

#[test]
fn the_editor_makes_room_for_what_matters_more() {
    let mut a = launcher(412, 892, 0, &[]);
    let open = |a: &mut Hand| {
        shoot(a, Path::new("/test/a.png"));
        a.wait(1.0);
        let (x, y) = shot_there(a).unwrap().middle();
        a.press(x, y);
        a.wait(1.0);
        assert!(a.l.edit.on);
    };
    let before = picture(&mut a);
    open(&mut a);
    // Up from the bottom edge, and in from the side.
    a.pull((200.0, 889.0), (200.0, 700.0));
    a.wait(1.0);
    assert!(!a.l.edit.on);
    alike(&before, &picture(&mut a), 30);
    open(&mut a);
    a.pull((2.0, 400.0), (150.0, 400.0));
    a.wait(1.0);
    assert!(!a.l.edit.on);
    // Another shape of the screen, and the lock screen over it.
    open(&mut a);
    a.l.resize(892, 412, 1);
    a.wait(0.5);
    assert!(a.l.edit.on && a.l.edit.canvas.w == 892);
    a.l.lock_now();
    a.wait(0.5);
    assert!(a.l.scene().iter().all(|p| p.id != Id::Edit));
    a.pull((400.0, 390.0), (400.0, 20.0));
    a.wait(1.0);
    assert!(a.l.edit.on && a.l.scene()[0].id == Id::Edit);
    // An app that opens is what is seen.
    a.l.show("calculator", "");
    a.wait(1.0);
    assert!(!a.l.edit.on && a.l.front() == Some("@calculator"));
}

#[test]
fn a_page_is_pictured_as_a_whole() {
    use editor::What;
    let mut a = launcher(412, 892, 0, &[]);
    a.l.show("settings", "");
    a.wait(1.2);
    shoot(&mut a, Path::new("/test/a.png"));
    a.wait(1.0);
    let (x, y) = shot_there(&mut a).unwrap().middle();
    a.press(x, y);
    a.wait(1.0);
    a.edit(What::Whole);
    let long = a.l.edit.pic.clone().unwrap();
    assert!(
        a.l.edit.long && long.w == 412 && long.h > 1200,
        "{}",
        long.h
    );
    // It ends as the page does when it was pulled up all the way.
    a.edit(What::Undo);
    assert!(!a.l.edit.long && a.l.edit.pic.as_ref().unwrap().h == 892);
    a.edit(What::Close);
    a.wait(1.0);
    for _ in 0..4 {
        a.pull((200.0, 800.0), (200.0, 200.0));
        a.wait(1.0);
    }
    let end = picture(&mut a);
    for y in 500..860 {
        for x in 0..412 {
            assert_eq!(end.at(x, y), long.at(x, y + long.h - 892), "{x} {y}");
        }
    }
}

#[test]
fn three_fingers_take_a_picture() {
    let mut a = launcher(412, 892, 0, &[]);
    let go = |a: &mut Hand, n: i32, by: f32| {
        a.l.actions();
        (0..n).for_each(|i| {
            a.l.finger(Touch::Down, i, 100.0 + 90.0 * i as f32, 300.0, a.t)
        });
        for s in 1..=10 {
            for i in 0..n {
                let y = 300.0 + by * s as f32 / 10.0;
                a.l.finger(Touch::Move, i, 100.0 + 90.0 * i as f32, y, a.t);
            }
            a.wait(0.02);
        }
        (0..n).for_each(|i| {
            a.l.finger(Touch::Up, i, 100.0 + 90.0 * i as f32, 300.0 + by, a.t)
        });
        a.wait(1.0);
        let shots =
            a.l.actions()
                .iter()
                .filter(|x| **x == Action::Screenshot)
                .count();
        assert!(a.l.owners.is_empty() && a.l.shade.open.x == 0.0);
        shots
    };
    for app in ["", "settings"] {
        if !app.is_empty() {
            a.l.show(app, "");
            a.wait(1.2);
        }
        let before = picture(&mut a);
        assert_eq!(go(&mut a, 3, 160.0), 1, "{app}");
        alike(&before, &picture(&mut a), 30);
        assert_eq!(go(&mut a, 3, 30.0), 0);
    }
    a.l.cfg.all.insert("threeFingers".into(), false.into());
    assert_eq!(go(&mut a, 3, 160.0), 0);
}

#[test]
fn a_tap_on_the_status_bar_goes_to_the_top() {
    let mut a = launcher(412, 892, 0, &[]);
    a.l.show("prefs", "Display");
    a.wait(1.0);
    let at = a.l.host_at().unwrap();
    a.pull((380.0, 700.0), (380.0, 300.0));
    a.wait(1.5);
    let h = &a.l.hosts.all[at];
    assert!(
        h.roll.x > 100.0,
        "{} of {} on {}",
        h.roll.x,
        h.roll.max,
        h.view.title
    );
    a.press(200.0, 8.0);
    a.wait(1.2);
    assert!(a.l.hosts.all[at].roll.x.abs() < 1.0);
}

#[test]
fn two_taps_on_nothing_lock() {
    let mut a = launcher(412, 892, 0, &[]);
    // Not far apart, and not slowly.
    a.press(206.0, 420.0);
    a.wait(0.8);
    a.press(206.0, 420.0);
    a.wait(0.1);
    assert!(!a.l.lock.on);
    a.wait(0.8);
    a.press(206.0, 420.0);
    a.wait(0.1);
    a.press(210.0, 424.0);
    a.wait(0.1);
    assert!(a.l.lock.on);
}

#[test]
fn the_charger_is_noticed() {
    let mut a = launcher(412, 892, 0, &[]);
    a.l.set_status(Some((40, false)), None);
    a.wait(0.2);
    assert!(a.l.level_put().is_none());
    a.l.set_status(Some((40, true)), None);
    a.wait(0.4);
    let early = a.l.layers[Id::Level as usize].s.px.clone();
    assert!(a.l.level_put().is_some());
    a.wait(1.2);
    assert_ne!(
        early,
        a.l.layers[Id::Level as usize].s.px,
        "the ring fills up"
    );
    a.wait(3.0);
    assert!(a.l.level_put().is_none());
    // Only when it is plugged in, not with every percent.
    a.l.set_status(Some((41, true)), None);
    a.wait(0.4);
    assert!(a.l.level_put().is_none());
    a.l.lock_now();
    a.l.set_status(Some((41, false)), None);
    a.l.set_status(Some((41, true)), None);
    a.wait(0.6);
    assert!(a.l.level_put().is_some(), "on the lock screen too");
}

#[test]
fn the_night_light_comes_in_the_evening() {
    let mut a = launcher(412, 892, 0, &[]);
    a.l.cfg.all.insert("nightLight".into(), true.into());
    assert_eq!(a.l.warmth(), 0.0, "not on a screen that can't");
    a.l.set_can_warm(true);
    assert!(a.l.warmth() > 0.0);
    a.l.cfg.all.insert("nightAuto".into(), true.into());
    a.l.night_falls(12);
    assert_eq!(a.l.warmth(), 0.0);
    a.l.night_falls(21);
    assert!(a.l.warmth() > 0.0);
    // What the user decides holds until the morning.
    a.l.cfg.all.insert("nightLight".into(), false.into());
    a.l.night_falls(23);
    assert_eq!(a.l.warmth(), 0.0);
}

#[test]
fn the_player_widget_plays_and_pauses() {
    let mut a = launcher(412, 892, 0, &[]);
    a.l.add_widget(widgets::Kind::Music);
    a.l.add_widget(widgets::Kind::Battery);
    assert_eq!(a.l.widgets.layout.len(), 2);
    a.l.set_media(Some(Media {
        pos: 0.0,
        len: 0.0,
        title: "Aria".into(),
        artist: String::new(),
        playing: true,
        art: None,
    }));
    a.wait(0.2);
    let tile = a.l.widgets.layout[0];
    a.l.page.jump(tile.place.page as f32 * a.l.w as f32);
    a.wait(0.2);
    let c = a.l.cell(tile.place);
    let (x, y) = (c.x + c.w / 2, a.l.d.pages.y + c.y + c.h / 2);
    let (_, r) = a.l.widget_hit(x as f32, y as f32).unwrap();
    a.l.actions();
    let plays = |a: &mut Hand, what: &str| {
        let all = a.l.music_buttons(r);
        let (x, y) = all.iter().find(|b| b.1 == what).unwrap().0.middle();
        a.press(x, y);
        a.wait(0.1);
        let all = a.l.actions();
        all.into_iter().find_map(|x| match x {
            Action::Play(what) => Some(what),
            _ => None,
        })
    };
    for what in ["Previous", "PlayPause", "Next"] {
        assert_eq!(plays(&mut a, what), Some(what));
    }
    // Beside the title when it is low, below it when there is room.
    let low = a.l.music_buttons(Rect::new(0, 0, 300, 80));
    assert!(low.iter().all(|b| b.0.x > 150 && b.0.y + b.0.h <= 80));
    let high = a.l.music_buttons(Rect::new(0, 0, 300, 160));
    assert!(high.iter().all(|b| b.0.y > 100) && high[0].0.x < 100);
}

/// Puts one widget of this size on an empty home screen and says where it is.
fn one_widget(a: &mut Hand, kind: &str, width: usize, height: usize) -> Rect {
    a.l.cfg.all.insert("home".into(), serde_json::json!([]));
    let tile = serde_json::json!([{"kind": kind, "page": 0, "column": 0, "row": 0, "width": width, "height": height}]);
    a.l.cfg.all.insert("widgets".into(), tile);
    a.l.reload();
    a.wait(0.2);
    let c = a.l.cell(a.l.widgets.layout[0].place);
    let (x, y) = c.middle();
    a.l.widget_hit(x, y + a.l.d.pages.y as f32).unwrap().1
}

#[test]
fn a_tall_player_widget_seeks() {
    let mut a = launcher(412, 892, 0, &[]);
    a.l.set_media(Some(Media {
        pos: 10.0,
        len: 200.0,
        title: "Aria".into(),
        artist: String::new(),
        playing: true,
        art: None,
    }));
    let r = one_widget(&mut a, "music", 4, 2);
    a.l.actions();
    let line = a.l.music_line_of(r).unwrap();
    a.press((line.x + line.w / 2) as f32, (line.y + line.h / 2) as f32);
    a.wait(0.1);
    let to = a.l.actions().into_iter().find_map(|x| match x {
        Action::Seek(to) => Some(to),
        _ => None,
    });
    assert!(to.is_some_and(|t| (t - 100.0).abs() < 2.0), "{to:?}");
    // The line goes on by itself, and nothing else is painted for it.
    let before = a.l.redraws;
    a.wait(10.0);
    a.l.widget_song_goes();
    let painted = a.l.redraws - before;
    assert_eq!(painted, (r.w * r.h) as u64);
    let before = a.l.redraws;
    a.l.widget_song_goes();
    assert_eq!(a.l.redraws, before);
    // The buttons are below it.
    a.press((r.x + r.w / 2) as f32, (r.y + r.h - 30) as f32);
    a.wait(0.1);
    assert!(a.l.actions().contains(&Action::Play("PlayPause")));
}

#[test]
fn a_task_is_ticked_off_in_the_widget() {
    let (mut a, d) = pinned("ticks", 412, 892);
    a.l.lock.on = false;
    std::fs::create_dir_all(d.join("apps")).unwrap();
    let file = d.join("apps/tasks.json");
    std::fs::write(&file, r#"[{"text":"Milk","more":7},{"text":"Bread"}]"#).unwrap();
    let r = one_widget(&mut a, "tasks", 4, 2);
    assert_eq!(a.l.widgets_tasks(), ["Milk", "Bread"]);
    // The ring of the first.
    a.press((r.x + 22) as f32, (r.y + 44 + 12) as f32);
    a.wait(0.3);
    assert_eq!(a.l.widgets_tasks(), ["Bread"]);
    let now: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    // What it doesn't know is still there.
    assert_eq!(
        (&now[0]["done"], &now[0]["more"]),
        (&true.into(), &7.into())
    );
    assert_eq!(a.l.front(), None);
    // Its text opens the list.
    a.press((r.x + 120) as f32, (r.y + 44 + 12) as f32);
    a.wait(0.8);
    assert_eq!(a.l.front(), Some("@tasks"));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn every_widget_at_every_size() {
    let mut a = launcher(320, 568, 0, &[]);
    a.l.widgets.gallery = true;
    a.l.refresh_widgets();
    for (key, _) in gallery() {
        for (w, h) in [
            (40, 20),
            (74, 30),
            (150, 60),
            (150, 150),
            (300, 80),
            (300, 300),
            (900, 200),
        ] {
            let r = Rect::new(0, 0, w, h);
            a.l.paint_widget(Id::Base, widgets::Kind::named(key).unwrap(), r, None);
        }
    }
}

/// The middle of a button in the strip: 0 to 2 from the left.
fn nav_button(a: &Hand, i: i32) -> (f32, f32) {
    let step = (a.l.w * 27 / 100).min(150);
    (
        (a.l.w / 2 + (i - 1) * step) as f32,
        (a.l.h - a.l.nav() / 2) as f32,
    )
}
impl Hand {
    fn nav(&mut self, i: i32) {
        let (x, y) = nav_button(self, i);
        self.press(x, y);
        self.wait(1.0);
    }
    /// The home button of the device, for this long.
    fn home_key(&mut self, s: f64) {
        self.l.home_button(true, self.t);
        self.wait(s);
        self.l.home_button(false, self.t);
    }
}

#[test]
fn three_buttons() {
    for (w, h) in [(412, 869), (1280, 800)] {
        for blur in [false, true] {
            let set = [("nav", "buttons".into()), ("blur", blur.into())];
            let mut a = launcher(w, h, 3, &set);
            let (wf, hf) = (w as f32, h as f32);
            a.wait(0.5);
            for id in ["x0", "x1"] {
                a.l.launch(id);
                a.l.window_ready(id);
                a.wait(1.0);
            }
            a.l.actions();
            // Apps end above the buttons, and going back is up to them.
            assert_eq!(a.l.app_area().h, h - a.l.d.status - a.l.nav());
            a.nav(0);
            assert_eq!(a.l.actions(), [Action::Back]);
            // Nothing is swiped up from there any more.
            a.pull((wf / 2.0, hf - 2.0), (wf / 2.0, hf * 0.3));
            a.wait(1.0);
            assert!(a.l.front() == Some("x1") && !a.l.recents.on);
            a.nav(1);
            assert!(a.l.front().is_none() && !a.l.opened());
            // The recent apps, and once more: the one before.
            a.l.launch("x0");
            a.l.window_ready("x0");
            a.wait(1.0);
            a.nav(2);
            assert!(a.l.recents.on);
            a.nav(2);
            assert!(!a.l.recents.on);
            assert_eq!(a.l.front(), Some("x1"));
            // Back closes what is open on the home screen, one after the other.
            a.nav(1);
            a.pull((wf / 2.0, hf * 0.55), (wf / 2.0, hf * 0.1));
            a.wait(1.0);
            assert!(a.l.opened());
            a.nav(0);
            assert!(!a.l.opened());
            a.nav(2);
            a.nav(0);
            assert!(!a.l.recents.on);
        }
    }
}

#[test]
fn a_finger_that_leaves_a_button_presses_nothing() {
    let mut a = launcher(412, 869, 1, &[("nav", "buttons".into())]);
    a.wait(0.5);
    let before = a.l.layers[0].s.px.clone();
    let (x, y) = nav_button(&a, 2);
    a.l.finger(Touch::Down, 0, x, y, a.t);
    a.wait(0.1);
    assert!(a.l.layers[0].s.px != before, "it lights up");
    a.l.finger(Touch::Move, 0, x, y - 200.0, a.t);
    a.l.finger(Touch::Up, 0, x, y - 200.0, a.t);
    a.wait(0.5);
    assert!(!a.l.recents.on);
    assert!(a.l.layers[0].s.px == before, "and is as it was");
    // The other way round for who is used to that.
    let set = [("nav", "buttons".into()), ("navBack", "right".into())];
    let mut a = launcher(412, 869, 1, &set);
    a.wait(0.5);
    a.nav(0);
    assert!(a.l.recents.on);
}

#[test]
fn the_app_list_ends_above_the_buttons() {
    for blur in [false, true] {
        let set = [("nav", "buttons".into()), ("blur", blur.into())];
        let mut a = launcher(412, 869, 60, &set);
        a.pull((206.0, 480.0), (206.0, 80.0));
        a.wait(1.0);
        assert!(a.l.opened());
        a.l.roll.x = a.l.roll.max;
        a.wait(0.1);
        let last = a.l.slot(a.l.listed.len() - 1);
        let end = last.y + last.h - a.l.roll.x as i32;
        assert!(end <= 869 - a.l.nav(), "{end}");
        for p in a.l.scene() {
            assert!(
                p.id != Id::Sheet || p.to.y + p.to.h <= 869 - a.l.nav(),
                "{p:?}"
            );
        }
    }
}

#[test]
fn a_home_button() {
    let mut a = launcher(412, 869, 2, &[("nav", "key".into())]);
    assert_eq!(a.l.nav(), 0, "apps have the whole screen");
    a.wait(0.5);
    a.l.launch("x0");
    a.l.window_ready("x0");
    a.wait(1.0);
    assert_eq!(a.l.app_area().h, 869 - a.l.d.status);
    // The keyboard comes up from the lower edge, and nothing else does.
    a.pull((206.0, 867.0), (206.0, 600.0));
    a.wait(1.0);
    assert!(a.l.front() == Some("x0") && a.l.keys.to == Typing::App);
    a.home_key(0.1);
    a.wait(1.0);
    assert!(a.l.front().is_none() && a.l.keys.to == Typing::Nobody);
    // Twice, or held: the recent apps.
    a.home_key(0.05);
    a.wait(0.1);
    a.home_key(0.05);
    a.wait(1.0);
    assert!(a.l.recents.on);
    a.home_key(0.1);
    a.wait(1.0);
    assert!(!a.l.recents.on);
    a.l.home_button(true, a.t);
    a.wait(0.7);
    assert!(a.l.recents.on, "while it is still down");
    a.l.home_button(false, a.t);
    a.wait(1.0);
    assert!(a.l.recents.on, "letting go doesn't close them");
    // On a dark screen it wakes, and only that; then it opens what has no PIN.
    a.home_key(0.1);
    a.wait(1.0);
    a.l.set_screen(false);
    a.wait(1.0);
    a.home_key(0.1);
    a.wait(1.0);
    assert!(!a.l.is_dark() && a.l.lock.on);
    a.home_key(0.1);
    a.wait(1.0);
    assert!(!a.l.lock.on);
}

#[test]
fn the_home_button_asks_for_the_pin() {
    for glass in [false, true] {
        let (mut a, d) = pinned(&format!("home{glass}"), 412, 869);
        a.l.cfg.all.insert("lockGlass".into(), glass.into());
        a.l.lock_now();
        a.wait(0.5);
        for _ in 0..3 {
            a.home_key(0.1);
            a.wait(1.0);
            assert!(a.l.lock.on && a.l.lock.asking, "never past it");
        }
        a.l.go(nav::Go::Recents);
        a.wait(0.5);
        assert!(a.l.lock.on && !a.l.recents.on);
        a.l.go(nav::Go::Back);
        a.wait(1.5);
        assert!(a.l.lock.on && !a.l.lock.asking && a.l.lock.fade.is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}

#[test]
fn random_fingers_with_buttons() {
    at_once(&["buttons", "key"], |way| {
        let mut seed = 4711u64;
        let mut rnd = |n: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % n
        };
        let blur = *way == "buttons";
        let set = [
            ("nav", (*way).into()),
            ("blur", blur.into()),
            ("dockShape", "edge".into()),
        ];
        let mut a = launcher(412, 732, 30, &set);
        let mut seen = 0;
        for _ in 0..1500 {
            let what = [Touch::Down, Touch::Move, Touch::Up, Touch::Cancel][rnd(4) as usize];
            let y = if rnd(3) == 0 { 712 } else { rnd(732) } as f32;
            a.l.finger(what, rnd(2) as i32, rnd(412) as f32, y, a.t);
            if rnd(6) == 0 {
                a.l.home_button(rnd(2) == 0, a.t);
            }
            if rnd(40) == 0 {
                a.l.lock_now();
            }
            a.wait(rnd(6) as f64 * 0.05);
            seen += a.l.recents.on as i32;
            if let Some(id) = a.l.front().map(String::from)
                && rnd(30) == 0
            {
                a.l.window_gone(&id);
            }
            a.l.actions();
        }
        assert!(seen > 5, "{way}: {seen}");
    });
}

#[test]
fn the_dock_fills_the_bottom() {
    for (w, h) in [(320, 568), (412, 869), (1280, 800)] {
        for way in ["swipes", "buttons", "key"] {
            for blur in [false, true] {
                let set = [
                    ("dockShape", "edge".into()),
                    ("nav", way.into()),
                    ("blur", blur.into()),
                ];
                let mut a = launcher(w, h, 0, &set);
                a.wait(0.2);
                let bar = dock_bar(&a.l.d, w, h, 1.0);
                assert_eq!((bar.x, bar.w, bar.y + bar.h), (0, w, h), "{way}");
                // Everything of it is there, above the strip, and nothing lies under it.
                let c = a.l.dock_cell(0);
                let icon = c.y + a.l.d.icon;
                assert!(c.y >= bar.y && icon <= h - a.l.nav(), "{way} {w}");
                assert!(a.l.d.search.y + a.l.d.search.h <= bar.y, "{way} {w}");
                assert!(a.l.d.pages.y + a.l.d.pages.h <= a.l.d.search.y);
                // Its corners are square: at both sides it is as in the middle.
                let s = &a.l.layers[0].s;
                let y = bar.y + 3;
                let plain = launcher(w, h, 0, &[("dock", serde_json::json!([])), set[1].clone()]);
                for x in [0, w - 1] {
                    assert_ne!(s.at(x, y), plain.l.layers[0].s.at(x, y), "{way} at {x}");
                }
                a.press(c.middle().0, c.y as f32 + 10.0);
                assert_eq!(a.launched(), ["phone"]);
            }
        }
    }
}

#[test]
fn the_plate_is_where_it_was() {
    // The strip of the pill is what the dock was made for.
    let a = launcher(412, 869, 0, &[]);
    let d = &a.l.d;
    assert_eq!(d.dock.y, 869 - d.icon - 46);
}

/// Everything the lock screen shows.
fn lock_picture(a: &Hand) -> Vec<u32> {
    a.l.layers[Id::Lock as usize].s.px.clone()
}

#[test]
fn the_glass_lifts_and_lies_down_again() {
    for (w, h) in [(412, 869), (1280, 800)] {
        for blur in [false, true] {
            let mut a = launcher(w, h, 0, &[("blur", blur.into())]);
            a.wait(0.5);
            a.l.lock_now();
            a.wait(1.0);
            let lies = lock_picture(&a);
            let (x, y) = (w as f32 / 2.0, h as f32 * 0.9);
            a.l.finger(Touch::Down, 0, x, y, a.t);
            for i in 1..=8 {
                a.l.finger(Touch::Move, 0, x, y - 20.0 * i as f32, a.t);
                a.wait(0.03);
            }
            assert!(a.l.lock.edge.is_some());
            let up = lock_picture(&a);
            // Only its edge is drawn, and the rest is as it was.
            let rest = (h - 70) as usize * w as usize;
            assert!(up[..rest] == lies[..rest] && up[rest..] != lies[rest..]);
            assert_eq!(up[up.len() - w as usize], 0, "a round corner");
            // It costs nothing while the finger rests.
            let n = a.l.redraws;
            a.wait(0.3);
            assert_eq!(a.l.redraws, n);
            // Not far enough, slowly: it lies as before.
            a.l.finger(Touch::Move, 0, x, y - 20.0, a.t);
            a.wait(0.3);
            a.l.finger(Touch::Up, 0, x, y - 20.0, a.t);
            a.wait(1.5);
            assert!(a.l.lock.on && a.l.lock.edge.is_none());
            assert!(lock_picture(&a) == lies);
            assert_eq!(a.l.scene().len(), 1);
            a.pull((x, y), (x, h as f32 * 0.1));
            a.wait(1.5);
            assert!(!a.l.lock.on);
        }
    }
}

#[test]
fn the_pin_pad_follows_the_finger() {
    let (mut a, d) = pinned("follows", 412, 869);
    a.l.lock_now();
    a.wait(1.0);
    let time = lock_picture(&a);
    // Part of the way and back: nothing was asked, and the shortcuts work again.
    a.l.finger(Touch::Down, 0, 206.0, 780.0, a.t);
    for i in 1..=6 {
        a.wait(0.05);
        a.l.finger(Touch::Move, 0, 206.0, 780.0 - 10.0 * i as f32, a.t);
    }
    let part = a.l.lock.fade.as_ref().unwrap().t.x;
    assert!((0.1..0.5).contains(&part), "{part}");
    assert!(!a.l.lock.asking && lock_picture(&a) != time);
    a.wait(0.3);
    a.l.finger(Touch::Up, 0, 206.0, 720.0, a.t);
    a.wait(1.5);
    assert!(!a.l.lock.asking && a.l.lock.fade.is_none());
    assert!(lock_picture(&a) == time);
    // All the way: its keys work while they still settle.
    a.pull((206.0, 780.0), (206.0, 400.0));
    assert!(a.l.lock.asking && a.l.lock.fade.is_some());
    let r = a.l.lock.hits[4].0.middle();
    a.press(r.0, r.1);
    assert_eq!(a.l.lock.typed.len(), 1);
    a.wait(1.5);
    let pad = lock_picture(&a);
    a.l.draw_lock();
    assert!(lock_picture(&a) == pad, "it ends as it is drawn");
    // And down again.
    a.pull((206.0, 300.0), (206.0, 700.0));
    a.wait(1.5);
    assert!(!a.l.lock.asking && a.l.lock.typed.is_empty());
    assert!(lock_picture(&a) == time);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn the_time_wakes_and_makes_room() {
    let mut a = launcher(412, 869, 0, &[]);
    a.l.lock_now();
    a.wait(1.0);
    let time = lock_picture(&a);
    a.l.set_screen(false);
    a.wait(1.0);
    a.l.set_screen(true);
    a.wait(0.05);
    let sum = |p: &[u32]| p.iter().map(|p| (p >> 8 & 255) as u64).sum::<u64>();
    assert!(
        sum(&lock_picture(&a)) < sum(&time) / 2,
        "the light comes on"
    );
    a.wait(2.0);
    assert!(lock_picture(&a) == time);
    // A finger doesn't wait for it.
    a.l.set_screen(false);
    a.wait(1.0);
    a.l.set_screen(true);
    a.wait(0.05);
    a.l.finger(Touch::Down, 0, 206.0, 500.0, a.t);
    assert!(lock_picture(&a) == time);
    a.l.finger(Touch::Cancel, 0, 206.0, 500.0, a.t);
    // Without the glass there is none of it.
    a.l.cfg.all.insert("lockGlass".into(), false.into());
    a.l.set_screen(false);
    a.wait(1.0);
    a.l.set_screen(true);
    a.wait(0.05);
    assert!(a.l.lock.stretch.is_none() && lock_picture(&a) == time);
}

/// The wallpaper stays where it is under whatever comes and goes on the lock screen.
#[test]
fn the_wallpaper_under_the_lock_stays() {
    // Far at the left, where there is only wallpaper below the status bar.
    let side = |p: &[u32]| -> Vec<u32> { (120..860).map(|y| p[y * 412 + 3]).collect() };
    let green = |c: u32| (c >> 8 & 255) as i32;
    let (mut a, d) = pinned("stays", 412, 869);
    a.l.lock_now();
    a.wait(1.0);
    let from = side(&lock_picture(&a));
    a.l.finger(Touch::Down, 0, 206.0, 780.0, a.t);
    a.l.finger(Touch::Move, 0, 206.0, 760.0, a.t);
    let to = side(&a.l.lock.fade.as_ref().unwrap().to.px);
    for i in 0..=22 {
        a.l.lock.fade.as_mut().unwrap().t.jump(i as f32 / 20.0);
        a.l.show_fade();
        for (y, c) in side(&lock_picture(&a)).iter().enumerate() {
            let (low, high) = (
                green(from[y]).min(green(to[y])),
                green(from[y]).max(green(to[y])),
            );
            let c = green(*c);
            assert!(
                (low - 1..=high + 1).contains(&c),
                "{low} {c} {high} at {y}, {i}"
            );
        }
    }
    a.l.finger(Touch::Cancel, 0, 206.0, 760.0, a.t);
    a.wait(1.5);
    // Notifications push the time together, and nothing else.
    let tall = a.l.lock.tall.unwrap();
    for i in 0..4 {
        a.l.note(Note {
            id: i + 1,
            app: "Mail".into(),
            from: "x0".into(),
            title: "Note".into(),
            body: "Hello".into(),
            opens: true,
            urgent: false,
        });
    }
    assert!(a.l.lock.tall.unwrap().1 < tall.1 && a.l.lock.stretch.is_some());
    while a.l.lock.stretch.is_some() {
        assert!(side(&lock_picture(&a)) == from);
        a.wait(0.02);
    }
    std::fs::remove_dir_all(d).unwrap();
}

/// What a frame of it costs. Not a test: `cargo test --release -- --ignored --nocapture glass_speed`.
#[test]
#[ignore]
fn glass_speed() {
    for (w, h, k) in [(640, 1136, 2.0), (828, 1726, 2.0), (1080, 2400, 2.6)] {
        for blur in [false, true] {
            let mut c = Config::load(Path::new("/nonexistent"));
            c.all.insert("blur".into(), blur.into());
            let mut l = Launcher::new(w, h, k, c, crate::apps::all(false)).unwrap();
            l.lock_now();
            l.scene();
            let timed = |n: u32, f: &mut dyn FnMut(u32)| {
                let t = std::time::Instant::now();
                (0..n).for_each(f);
                t.elapsed().as_secs_f64() * 1000.0 / n as f64
            };
            let lift = timed(60, &mut |i| {
                l.lock.up.jump(100.0 + i as f32 * 5.0);
                l.scene();
            });
            l.lock.up.jump(0.0);
            l.scene();
            let rows = l.lock.tall.unwrap();
            l.stretch(None, rows);
            let wake = timed(20, &mut |_| {
                l.glass_tick(1.0 / 120.0);
            });
            l.still();
            let first = timed(1, &mut |_| l.fade_begin());
            let fade = timed(20, &mut |i| {
                l.lock.fade.as_mut().unwrap().t.jump(i as f32 / 20.0);
                l.show_fade();
            });
            l.lock.fade = None;
            let again = timed(1, &mut |_| l.fade_begin());
            println!("the pad again: {again:.1} ms");
            let (whole, look) = (l.wall.bounds(), steel::look(Pane::Page, &l.theme, k));
            let frost = timed(10, &mut |_| {
                l.wall.frosted(whole, &look);
            });
            println!("the whole screen frosted: {frost:.2} ms");
            println!(
                "{w}x{h} blur {blur}: lift {lift:.2} ms, wake {wake:.2}, pad {fade:.2}, first {first:.1}"
            );
        }
    }
}

/// The slowest moments of what a finger does. Not a test either: `gesture_speed`, like `glass_speed`.
#[test]
#[ignore]
fn gesture_speed() {
    let (w, h, k) = (828.0f32, 1726.0f32, 2.0);
    let mut c = Config::load(Path::new("/nonexistent"));
    c.all.insert("nav".into(), "buttons".into());
    let mut l = Launcher::new(w as i32, h as i32, k, c, crate::apps::all(false)).unwrap();
    l.chip = true;
    l.system.brightness = Some(0.5);
    l.system.volume = Some(0.5);
    let mut t = 1.0;
    // Fingers, each with the time until the next, and what the slowest of them and the slowest frame took, in ms.
    let mut run = |l: &mut Launcher, name: &str, what: &[(Touch, f32, f32, f64)]| {
        let (mut hand, mut frame, mut slow) = (0.0f64, 0.0f64, 0);
        for &(what, x, y, rest) in what {
            let from = Instant::now();
            l.finger(what, 0, x, y, t);
            hand = hand.max(from.elapsed().as_secs_f64() * 1e3);
            for _ in 0..(rest * 60.0).round().max(1.0) as i32 {
                t += 1.0 / 60.0;
                let from = Instant::now();
                l.tick(t, 1.0 / 60.0);
                l.scene();
                let ms = from.elapsed().as_secs_f64() * 1e3;
                (frame, slow) = (frame.max(ms), slow + (ms > 8.0) as i32);
            }
        }
        println!("{name}: finger {hand:.1} ms, frame {frame:.1} ms, {slow} frames over 8 ms");
    };
    let drag = |a: (f32, f32), b: (f32, f32)| {
        let mut v = vec![(Touch::Down, a.0, a.1, 0.0)];
        for i in 1..=12 {
            let k = i as f32 / 12.0;
            v.push((
                Touch::Move,
                a.0 + (b.0 - a.0) * k,
                a.1 + (b.1 - a.1) * k,
                0.0,
            ));
        }
        v.push((Touch::Up, b.0, b.1, 1.0));
        v
    };
    let tap = |x: f32, y: f32| [(Touch::Down, x, y, 0.05), (Touch::Up, x, y, 1.0)];
    run(&mut l, "shade, first", &drag((400.0, 4.0), (400.0, 900.0)));
    assert_eq!(l.shade.open.x, 1.0);
    let hits = l.shade.hits.clone();
    for (r, item) in &hits {
        let (x, y) = (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
        if let shade::Item::Light | shade::Item::Sound = item {
            run(&mut l, "shade, slider", &drag((x, y), (x, y - 90.0)));
        }
    }
    run(
        &mut l,
        "shade, closed",
        &drag((400.0, 1500.0), (400.0, 300.0)),
    );
    run(&mut l, "shade, again", &drag((400.0, 4.0), (400.0, 900.0)));
    run(
        &mut l,
        "shade, closed",
        &drag((400.0, 1500.0), (400.0, 300.0)),
    );
    let from = Instant::now();
    l.open_settings();
    println!("settings: {:.1} ms", from.elapsed().as_secs_f64() * 1e3);
    run(&mut l, "settings open", &[(Touch::Cancel, 0.0, 0.0, 1.0)]);
    run(
        &mut l,
        "settings scrolled",
        &drag((400.0, 1300.0), (400.0, 800.0)),
    );
    for page in ["Display", "Home", "Users", "About"] {
        let from = Instant::now();
        l.show("prefs", page);
        println!("page {page}: {:.1} ms", from.elapsed().as_secs_f64() * 1e3);
        run(&mut l, "  comes", &[(Touch::Cancel, 0.0, 0.0, 1.0)]);
        run(&mut l, "  scrolled", &drag((400.0, 1300.0), (400.0, 800.0)));
        run(&mut l, "  tapped", &tap(600.0, 700.0));
        let from = Instant::now();
        l.go(nav::Go::Back);
        println!("  back: {:.1} ms", from.elapsed().as_secs_f64() * 1e3);
        run(&mut l, "  gone", &[(Touch::Cancel, 0.0, 0.0, 1.0)]);
    }
}

/// Going to the PIN pad and back is what a finger waits for: what both lie on is kept, and stays the same.
#[test]
fn the_ground_of_the_lock_screen_is_drawn_once() {
    for blur in [false, true] {
        let mut a = launcher(412, 892, 0, &[("blur", blur.into())]);
        a.l.lock_now();
        let new = |a: &mut Hand, asking: bool| {
            a.l.lock.wall = None;
            a.l.lock_back(asking, 0.7, true)
        };
        let (plain, calm) = (new(&mut a, false), new(&mut a, true));
        assert!(plain != calm);
        for asking in [false, true, true, false] {
            let s = a.l.lock_back(asking, 0.7, true);
            assert!(s == if asking { calm.clone() } else { plain.clone() });
        }
        // Another place of the first blade is another picture.
        assert!(a.l.lock_back(true, 0.5, true) != calm);
    }
}

#[test]
fn the_icon_panel_dresses_the_home_screen() {
    for blur in [false, true] {
        let mut a = launcher(390, 844, 0, &[("blur", blur.into())]);
        a.wait(0.2);
        let plain = picture(&mut a);
        a.down(200.0, 300.0);
        a.wait(0.6);
        a.up(200.0, 300.0);
        let Over::Menu(rows) = a.l.over.clone() else {
            panic!("no menu")
        };
        let (r, _) = rows.iter().find(|r| r.1 == Do::Dress).unwrap();
        let (x, y) = r.middle();
        let at = a.l.over_at;
        a.tap(x + at.x as f32, y + at.y as f32);
        a.wait(0.8);
        assert!(a.l.over == Over::Dress);
        let open = picture(&mut a);
        let icon = Rect::new(0, 0, 390, a.l.over_at.y - 8);
        let above = |s: &Surface| s.px[..(icon.w * icon.h) as usize].to_vec();
        // On one layer or on two, what is blended may differ by a hair.
        let same = |a: &[u32], b: &[u32]| {
            let far = |a: u32, b: u32, c: u32| (a >> c & 255).abs_diff(b >> c & 255);
            a.iter()
                .zip(b)
                .all(|(a, b)| [0, 8, 16].iter().all(|c| far(*a, *b, *c) <= 3))
        };
        assert!(same(&above(&open), &above(&plain)), "it only opens");

        // Every style and every wear shows on the icons above.
        let mut seen = vec![above(&open)];
        let at = a.l.over_at;
        let (w, left) = ((at.w - 64) as f32, (at.x + 32) as f32);
        let spot = |i: f32, n: f32| left + w * (i + 0.5) / n;
        let forms = at.y as f32 + 95.0;
        let wears = at.y as f32 + 166.0;
        for i in 1..5 {
            a.tap(spot(i as f32, 5.0), forms);
            a.wait(0.3);
            assert!(!seen.contains(&above(&picture(&mut a))), "style {i}");
            seen.push(above(&picture(&mut a)));
        }
        assert!(a.l.cfg.on("themedIcons"));
        // Material icons have one look only.
        a.tap(spot(2.0, 4.0), wears);
        assert_eq!(a.l.cfg.str("iconWear"), "own");
        a.tap(spot(0.0, 5.0), forms);
        for (i, wear) in [(1, "dark"), (2, "clear"), (3, "tint")] {
            a.tap(spot(i as f32, 4.0), wears);
            a.wait(0.3);
            assert_eq!(a.l.cfg.str("iconWear"), wear);
            assert!(!seen.contains(&above(&picture(&mut a))), "{wear}");
            seen.push(above(&picture(&mut a)));
        }

        // A slider follows the finger, also off its bar, and what it says is what one sees.
        let hue = at.y as f32 + 212.0;
        a.down(left + 20.0, hue);
        a.to((left + 20.0, hue), (left + w * 0.6, hue - 200.0), 0.4);
        a.up(left + w * 0.6, hue - 200.0);
        let v = a.l.cfg.int("iconHue", 0, 400);
        assert!((220..260).contains(&v), "{v}");
        a.wait(0.3);
        assert!(!seen.contains(&above(&picture(&mut a))));
        let there = a.l.redraws;
        a.wait(0.5);
        assert_eq!(a.l.redraws, there, "it rests");

        // Beside it, it closes, and only then is it saved, once.
        a.l.actions.clear();
        a.tap(200.0, 200.0);
        a.wait(0.8);
        assert!(a.l.over == Over::None && !a.l.opened());
        let saved = |a: &Action| matches!(a, Action::Save(k) if k.contains(&"iconHue"));
        assert_eq!(a.l.actions.iter().filter(|a| saved(a)).count(), 1);
        let now = above(&picture(&mut a));
        a.l.reload();
        a.wait(0.2);
        assert!(same(&now, &above(&picture(&mut a))), "as after a new start");
    }
}

#[test]
fn a_wallpaper_for_each_way_round() {
    let dir = crate::native::storage::home().join("walls");
    std::fs::create_dir_all(&dir).unwrap();
    for f in ["alps", "sol-tall", "sol-wide"] {
        std::fs::write(dir.join(format!("{f}.jpg")), "").unwrap();
    }
    let of = |name: &str, tall| {
        wallpaper_file(&dir, name, tall)
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
    };
    assert_eq!(of("sol", true).unwrap(), "sol-tall.jpg");
    assert_eq!(of("sol", false).unwrap(), "sol-wide.jpg");
    assert_eq!(of("alps", false).unwrap(), "alps.jpg");
    assert_eq!(of("none", true), None);
    let all = ["alps", "sol-tall", "sol-wide"].map(|f| dir.join(format!("{f}.jpg")));
    assert_eq!(each_once(all.to_vec()), [all[1].clone(), all[0].clone()]);
}

#[test]
fn text_can_be_read_on_any_wallpaper() {
    let dir = crate::native::storage::home().join("inks");
    std::fs::create_dir_all(&dir).unwrap();
    for (name, c, dark) in [
        ("snow", 0xffe6_ebf0, true),
        ("sand", 0xffdc_c8ae, true),
        ("sea", 0xff2a_78b8, false),
        ("night", 0xff10_1418, false),
    ] {
        let mut s = Surface::new(64, 64);
        s.clear(s.bounds(), c);
        let file = dir.join(format!("{name}.png"));
        s.save(&file.to_string_lossy()).unwrap();
        let wall = format!("file://{}", file.to_string_lossy().replace(' ', "%20"));
        for theme in [true, false] {
            let a = launcher(
                390,
                844,
                0,
                &[("wallpaper", wall.clone().into()), ("dark", theme.into())],
            );
            assert_eq!(a.l.ink().0 == DARK_INK, dark, "{name}");
            // The clock is steel of the same kind.
            let steel = a.l.wall_metal().0[1] & 255;
            assert_eq!(steel < 128, dark, "{name}: {steel}");
            // Whoever chose has the last word.
            let set = [
                ("wallpaper", wall.clone().into()),
                ("wallpaperInk", "light".into()),
            ];
            assert_ne!(launcher(390, 844, 0, &set).l.ink().0, DARK_INK);
        }
    }
}

/// Every picture larger than a quarter of the screen that the launcher keeps, in megabytes.
fn kept(l: &Launcher) -> (f64, String) {
    let mut all: Vec<(String, &Surface)> = (l.layers.iter().enumerate())
        .map(|(i, x)| (format!("layer {i}"), &x.s))
        .collect();
    all.push(("wall".into(), &l.wall));
    all.extend(l.wall_under.iter().map(|s| ("wall_under".into(), s)));
    all.extend(l.other_wall.iter().map(|s| ("other_wall".into(), s)));
    all.extend(l.keys_back.iter().map(|s| ("keys_back".into(), s)));
    all.extend(l.shade.soft.iter().map(|s| ("shade.soft".into(), s)));
    all.extend(l.lock_pictures());
    let mb = |s: &Surface| s.px.capacity() as f64 * 4.0 / 1048576.0;
    all.retain(|s| s.1.px.capacity() as i32 > l.w * l.h / 4);
    let sum = all.iter().map(|s| mb(s.1)).sum();
    let list: Vec<_> = (all.iter())
        .map(|s| format!("{} {:.1}", s.0, mb(s.1)))
        .collect();
    (sum, list.join(", "))
}

/// Says what a phone keeps in memory: `cargo test memory_of_a_phone -- --ignored --nocapture`.
#[test]
#[ignore = "only prints"]
fn memory_of_a_phone() {
    let mut h = launcher(1080, 2400, 12, &[("blur", true.into())]);
    let (w, t) = (1080.0, 2400.0);
    let say = |h: &Hand, what: &str| {
        let (sum, list) = kept(&h.l);
        eprintln!("{what}: {sum:.1} MB ({list})");
    };
    // Without the checks of `wait`: a phone's display takes larger layers than the Xoom's.
    let wait = |h: &mut Hand, s: f64| {
        for _ in 0..(s * 60.0) as i32 {
            h.t += 1.0 / 60.0;
            h.l.tick(h.t, 1.0 / 60.0);
            h.l.scene();
        }
    };
    wait(&mut h, 3.0);
    say(&h, "started");
    h.down(w * 0.5, t * 0.6);
    for i in 1..=18 {
        wait(&mut h, 1.01 / 60.0);
        let y = t * (0.6 - 0.5 * i as f32 / 18.0);
        h.l.touch(Touch::Move, w * 0.5, y, h.t);
    }
    h.l.touch(Touch::Up, w * 0.5, t * 0.1, h.t);
    wait(&mut h, 3.0);
    say(&h, "app list");
    h.l.home();
    wait(&mut h, 3.0);
    say(&h, "home again");
    h.l.show("prefs", "");
    wait(&mut h, 3.0);
    say(&h, "settings");
    h.l.home();
    wait(&mut h, 3.0);
    say(&h, "home after settings");
    h.l.lock_now();
    wait(&mut h, 3.0);
    say(&h, "locked");
    h.l.power_button(true, h.t);
    h.l.power_button(false, h.t);
    wait(&mut h, 1.0);
    h.l.unlock();
    wait(&mut h, 4.0);
    say(&h, "unlocked");
}

/// Row by row, it is the same picture as one layer after the other.
#[test]
fn composing_in_rows_changes_nothing() {
    let mut l = launcher(800, 1280, 0, &[]).l;
    let mut n = 1u32;
    let mut some = move || {
        n = n.wrapping_mul(1664525).wrapping_add(1013904223);
        n >> 8
    };
    let mut fill = |l: &mut Launcher, id: Id, w, h, solid: bool| {
        let mut s = Surface::new(w, h);
        for p in &mut s.px {
            let a = if solid {
                1.0
            } else {
                [0.0, 1.0, 0.4][some() as usize % 3]
            };
            *p = crate::draw::surface::color(some() & 0xff_ffff, a);
        }
        l.layers[id as usize].s = s;
        l.layers[id as usize].opaque = solid;
    };
    fill(&mut l, Id::Base, 800, 1280, true);
    fill(&mut l, Id::Sheet, 800, 2000, false);
    fill(&mut l, Id::Fab, 90, 90, false);
    let put = |id, from: [i32; 4], to: [i32; 4]| {
        let r = |v: [i32; 4]| Rect::new(v[0], v[1], v[2], v[3]);
        Put {
            id,
            from: r(from),
            to: r(to),
        }
    };
    let base = put(Id::Base, [0, 0, 800, 1280], [0, 0, 800, 1280]);
    for scene in [
        vec![base],
        vec![base, put(Id::Sheet, [0, 300, 800, 900], [0, 380, 800, 900])],
        vec![
            put(Id::Sheet, [0, 0, 800, 700], [0, 100, 800, 700]),
            put(Id::Fab, [0, 0, 90, 90], [750, -20, 90, 90]),
        ],
        vec![base, put(Id::Fab, [0, 0, 90, 90], [-40, 900, 333, 501])],
        vec![
            put(Id::Base, [20, 32, 760, 1216], [0, 0, 800, 1280]),
            put(Id::Fab, [5, 5, 60, 60], [3, 1250, 60, 60]),
        ],
        vec![put(Id::Base, [0, 200, 800, 1080], [0, 0, 800, 1080])],
        vec![],
    ] {
        let mut want = Surface::new(800, 1280);
        want.clear(want.bounds(), 0xff00_0000);
        for p in &scene {
            let s = &l.layers[p.id as usize].s;
            if (p.from.w, p.from.h) == (p.to.w, p.to.h) {
                want.draw(s, p.from, p.to.x, p.to.y, 1.0);
            } else {
                want.stretch(s, p.from, p.to);
            }
        }
        let mut have = Surface::new(800, 1280);
        l.compose_scene(&mut have, &scene);
        assert!(have == want, "{scene:?}");
        l.compose_rows(800, 1280, &scene, |y, row| {
            assert!(row == &want.px[y as usize * 800..][..800], "{scene:?}")
        });
    }
}

/// At rest, only the home screen and what it is made of are there.
#[test]
fn a_phone_at_rest_keeps_little() {
    let mut h = launcher(720, 1280, 0, &[("blur", true.into())]);
    let gone = |h: &Hand, id: Id| h.l.layers[id as usize].s.w <= 1;
    h.wait(2.0);
    assert!(gone(&h, Id::App) && gone(&h, Id::Behind));
    h.l.show("notes", "");
    h.wait(2.0);
    assert!(!gone(&h, Id::App));
    h.l.home_button(true, h.t);
    h.l.home_button(false, h.t);
    h.wait(4.0);
    assert!(h.l.front().is_none());
    for id in [Id::App, Id::List, Id::Behind, Id::Past] {
        assert!(gone(&h, id), "{id:?}");
    }
    // And all of it comes back.
    h.l.show("notes", "");
    h.wait(2.0);
    assert_eq!(h.l.layers[Id::App as usize].s.w, 720);
    h.l.lock_now();
    h.wait(1.0);
    h.l.unlock();
    h.wait(3.0);
    assert!(h.l.lock_pictures().iter().all(|p| p.1.w <= 1));
}

/// What needs no camera, microphone or /proc: the pages open, answer and close.
#[test]
fn apps_open_without_what_they_need() {
    for (w, h) in [(412, 869), (1280, 800), (869, 412)] {
        for id in [
            "camera",
            "recorder",
            "monitor",
            "weather",
            "contacts",
            "tasks",
            "editor",
            "converter",
            "mines",
        ] {
            let mut a = launcher(w, h, 0, &[]);
            a.l.show(id, "");
            a.wait(1.0);
            assert_eq!(a.l.front().map(|f| &f[1..]), Some(id));
            a.l.typed(Key::Back);
            a.wait(0.5);
        }
    }
}

/// A page that is drawn again while it opens has its own corners afterwards, not those it had before.
#[test]
fn corners_are_those_of_the_page() {
    let mut a = launcher(412, 869, 0, &[]);
    a.l.show("recorder", "");
    for _ in 0..200 {
        if a.l.moves() {
            break;
        }
        a.wait(0.02);
    }
    assert!(a.l.moves(), "it opens as a card");
    // The page starts below the status bar, inside the round corner.
    let at = |l: &Launcher| l.layers[Id::App as usize].s.at(0, l.d.status + 1);
    let light = a.l.cfg.on("dark");
    a.l.cfg.all["dark"] = (!light).into();
    a.l.reload();
    a.l.host_again();
    a.wait(2.0);
    assert!(!a.l.moves());
    let now = at(&a.l);
    a.l.host_again();
    assert_eq!(now, at(&a.l), "{now:x}");
}

/// The answer stands in the field, and Enter goes on with it.
#[test]
fn the_drawer_calculates() {
    let mut a = launcher(412, 869, 0, &[]);
    a.l.query = "5 km in m".into();
    a.l.search();
    assert!(a.l.listed.is_empty());
    a.l.launch_first_result();
    assert_eq!(a.l.query, "5000 m");
}

#[test]
fn weather_and_tasks_on_the_home_screen() {
    let d = std::env::temp_dir().join(format!("pshell-cards-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let mut a = launcher(720, 1440, 0, &[]);
    a.l.cfg.0.file = d.join("settings.json");
    a.l.add_widget(widgets::Kind::Tasks);
    a.l.add_widget(widgets::Kind::Weather);
    let list = format!(
        r#"[{{"text": "Water the plants", "due": "{}"}}, {{"text": "old", "done": true}}]"#,
        crate::native::agenda::now().date()
    );
    crate::native::write(&d.join("apps/tasks.json"), list.as_bytes()).unwrap();
    let before = a.l.layers[Id::Pages as usize].s.px.clone();
    assert!(a.l.refresh_widgets(), "there is something new");
    a.l.draw_pages();
    assert!(before != a.l.layers[Id::Pages as usize].s.px);
    assert!(!a.l.refresh_widgets(), "and now there isn't");
    let _ = std::fs::remove_dir_all(&d);
}

/// Where something in the shade is on the screen.
fn in_shade(a: &Hand, i: shade::Item) -> Option<(f32, f32)> {
    let r = a.l.shade.hits.iter().find(|h| h.1 == i)?.0;
    let at = a.l.shade_at();
    let mid = r.middle();
    Some((mid.0 + at.x as f32, mid.1 + at.y as f32))
}
fn with_radios(w: i32, h: i32) -> Hand {
    let mut a = launcher(w, h, 0, &[]);
    a.l.set_system(System {
        wifi: Some(true),
        bluetooth: Some(true),
        volume: Some(0.5),
        brightness: Some(0.5),
        ..Default::default()
    });
    a.swipe((w as f32 / 2.0, 3.0), (w as f32 / 2.0, h as f32 * 0.8));
    a.wait(1.0);
    assert_eq!(a.l.shade.open.x, 1.0);
    a.l.actions.clear();
    a
}

#[test]
fn holding_wifi_shows_the_networks() {
    use crate::services::wifi;
    for (w, h) in [(320, 568), (412, 892), (568, 320), (1280, 800)] {
        let mut a = with_radios(w, h);
        let (x, y) = in_shade(&a, shade::Item::Wifi).unwrap();
        a.down(x, y);
        a.wait(0.6);
        a.up(x, y);
        // It wasn't switched off, and looks for networks.
        assert_eq!(a.l.system.wifi, Some(true));
        assert_eq!(a.l.actions, [Action::Radio(Radio::Watch(Which::Wifi))]);
        let nets = wifi::look(true).unwrap_or_default();
        if nets.is_empty() {
            return; // a real device without a radio
        }
        a.l.radio_news(News::Nets(nets.clone()));
        a.l.actions.clear();
        // Nothing sticks out of the screen, and what is below can't be touched.
        for (r, _) in &a.l.shade.hits {
            let at = a.l.shade_at();
            assert!(r.y >= 0 && r.y + r.h <= at.h && r.w > 0, "{w}x{h} {r:?}");
        }
        assert!(in_shade(&a, shade::Item::Sound).is_none());
        // One that is open connects right here.
        if let Some(i) = nets
            .iter()
            .position(|n| n.kind == wifi::Kind::Open && !n.active)
            && let Some((x, y)) = in_shade(&a, shade::Item::QuickRow(i))
        {
            a.tap(x, y);
            assert_eq!(a.l.actions, [Action::Radio(Radio::Join(nets[i].clone()))]);
            a.l.radio_news(News::Done(Err("Couldn't connect".into())));
            a.l.actions.clear();
        }
        // Beside the card it goes away, and the shade stays.
        a.tap(w as f32 / 2.0, h as f32 - 4.0);
        assert!(a.l.shade.quick.is_none(), "{w}x{h}");
        assert_eq!(a.l.actions, [Action::Radio(Radio::Rest)]);
        assert!(in_shade(&a, shade::Item::Sound).is_some());
    }
}

#[test]
fn a_new_network_asks_for_its_password() {
    use crate::services::wifi::{Kind, Net};
    let mut a = with_radios(412, 892);
    let (x, y) = in_shade(&a, shade::Item::Wifi).unwrap();
    a.down(x, y);
    a.wait(0.6);
    a.up(x, y);
    let net = Net {
        raw: b"Garden".to_vec(),
        kind: Kind::Psk,
        strength: 80,
        active: false,
        known: false,
        path: "/1".into(),
    };
    a.l.radio_news(News::Nets(vec![net]));
    let (x, y) = in_shade(&a, shade::Item::QuickRow(0)).unwrap();
    a.tap(x, y);
    a.wait(1.0);
    assert_eq!(a.l.front(), Some("@prefs"));
    assert_eq!(a.l.shade.open.x, 0.0);
}

#[test]
fn pairing_from_the_shade_shows_the_code() {
    use crate::services::blue::Gadget;
    let mut a = with_radios(412, 892);
    let (x, y) = in_shade(&a, shade::Item::Bluetooth).unwrap();
    a.down(x, y);
    a.wait(0.6);
    a.up(x, y);
    let g = Gadget {
        path: "/x".into(),
        name: "Buds".into(),
        near: true,
        ..Default::default()
    };
    a.l.radio_news(News::Gadgets(vec![g.clone()]));
    a.l.actions.clear();
    let (x, y) = in_shade(&a, shade::Item::QuickRow(0)).unwrap();
    a.tap(x, y);
    assert_eq!(a.l.actions, [Action::Radio(Radio::Switch(g))]);
    a.l.actions.clear();
    a.l.radio_news(News::Code(Some(("012345".into(), true))));
    let (x, y) = in_shade(&a, shade::Item::QuickCode(true)).unwrap();
    a.tap(x, y);
    assert_eq!(a.l.actions, [Action::Radio(Radio::Answer(true))]);
    // Closing the shade stops the search.
    a.l.actions.clear();
    a.l.shade.open.go(0.0, 0.0);
    a.wait(1.0);
    assert!(a.l.actions.contains(&Action::Radio(Radio::Rest)));
}

#[test]
fn a_short_tap_still_switches() {
    let mut a = with_radios(412, 892);
    let (x, y) = in_shade(&a, shade::Item::Wifi).unwrap();
    a.tap(x, y);
    assert_eq!(a.l.system.wifi, Some(false));
    assert!(a.l.shade.quick.is_none());
}

#[test]
fn apps_come_and_go_by_themselves() {
    let mut a = launcher(
        412,
        892,
        0,
        &[("home", serde_json::json!(["clock", "new"]))],
    );
    let n = a.l.listed.len();
    let mut all = a.l.apps.clone();
    all.push(App {
        id: "new".into(),
        name: "Newcomer".into(),
        glyph: "apps".into(),
        file: "/usr/share/applications/new.desktop".into(),
        ..Default::default()
    });
    a.l.set_apps(all.clone());
    assert_eq!(a.l.listed.len(), n + 1);
    assert!(a.l.placed.iter().any(|p| p.0 == "new"));
    a.wait(0.2);
    all.retain(|a| a.id != "new");
    a.l.set_apps(all);
    assert_eq!(a.l.listed.len(), n);
    assert!(!a.l.placed.iter().any(|p| p.0 == "new"));
    // Its place on the home screen is kept for when it comes back.
    assert!(a.l.cfg.list("home").contains(&"new".to_string()));
}

#[test]
fn hidden_apps_are_nowhere() {
    let folder =
        serde_json::json!({"folder-1": {"name": "F", "apps": ["files", "notes", "clock"]}});
    let set = [
        ("home", serde_json::json!(["calculator", "folder-1"])),
        ("dock", serde_json::json!(["phone", "files"])),
        ("folders", folder),
    ];
    let mut a = launcher(412, 892, 0, &set);
    let n = a.l.listed.len();
    a.l.run(Do::Hide("files".into()));
    a.wait(0.2);
    assert_eq!(a.l.listed.len(), n - 1);
    assert_eq!(a.l.cfg.list("hidden"), ["files"]);
    assert_eq!(a.l.cfg.list("dock"), ["phone"]);
    assert!(!a.l.cfg.list("home").contains(&"files".to_string()));
    let f = a.l.cfg.folder("folder-1").unwrap().1;
    assert_eq!(f, ["notes", "clock"]);
    // Searching for it doesn't find it either.
    a.l.query = "files".into();
    a.l.search();
    assert!(!a.l.listed.iter().any(|i| a.l.apps[*i].id == "files"));
    a.l.query.clear();
    crate::config::hide(&mut a.l.cfg.0, "files", false);
    a.l.reload();
    assert_eq!(a.l.listed.len(), n);
}

#[test]
fn folders_come_first_in_the_app_list() {
    let mut a = launcher(412, 892, 0, &[]);
    let n = a.l.listed.len();
    crate::config::new_group(&mut a.l.cfg.0, "Tools", "files");
    let id = crate::config::groups(&a.l.cfg)[0].0.clone();
    crate::config::regroup(&mut a.l.cfg.0, "notes", Some(&id));
    a.l.reload();
    // Two apps are in it now, and it is one more.
    assert_eq!(a.l.listed.len(), n - 1);
    assert_eq!(a.l.entry(a.l.listed[0]).id, id);
    a.swipe((206.0, 892.0 * 0.55), (206.0, 892.0 * 0.1));
    a.wait(1.0);
    let r = a.l.slot(0);
    let (x, y) = r.middle();
    // It opens where it is, and an app in it opens from there.
    a.tap(x, y);
    a.wait(0.5);
    let Over::Folder(f, apps) = a.l.over.clone() else {
        panic!("no folder: {:?}", a.l.over);
    };
    assert_eq!((f, apps.len()), (id.clone(), 2));
    // Held, it offers what goes with a folder, and it can't be carried to the home screen.
    a.l.close_over();
    a.wait(0.5);
    a.down(x, y);
    a.wait(0.8);
    let Over::Menu(rows) = a.l.over.clone() else {
        panic!("no menu");
    };
    assert_eq!(rows[1].1, Do::Ungroup(id.clone()));
    a.up(x, y);
    a.l.close_over();
    // A search goes into it, and shows no folders.
    a.l.query = "files".into();
    a.l.search();
    assert_eq!(a.l.entry(a.l.listed[0]).id, "files");
    a.l.query = "tools".into();
    a.l.search();
    assert!(!a.l.listed.iter().any(|i| a.l.entry(*i).id == id));
    a.l.query.clear();
    a.l.run(Do::OutOfFolder(id.clone(), "files".into()));
    a.l.run(Do::Ungroup(id));
    assert_eq!(a.l.listed.len(), n);
}

#[test]
fn hidden_apps_need_the_pin() {
    let (mut a, d) = pinned("hiddenapps", 412, 869);
    a.l.cfg
        .all
        .insert("hidden".into(), serde_json::json!(["mines"]));
    a.l.cfg.all.insert("hideLock".into(), true.into());
    a.l.reload();
    let seen = |a: &Hand| a.rows().iter().any(|r| r == "Mines");
    a.l.show("prefs", "Hidden");
    a.wait(1.0);
    assert!(!seen(&a));
    for (pin, opens) in [("9999", false), ("1234", true)] {
        a.choose((93, 1));
        assert!(a.l.host_asks());
        a.write(pin);
        a.l.typed(Key::Enter);
        a.until("an answer", |a| !a.l.host_asks() || a.prefs().view.dialog.as_ref().is_some_and(|d| {
            d.body.iter().any(|i| matches!(i, crate::native::Item::Text { text, .. } if text.starts_with("That was")))
        }));
        assert_eq!(seen(&a), opens, "{pin}");
        if a.l.host_asks() {
            a.choose((12, 0));
            a.wait(1.1);
        }
    }
    // Whoever comes back later has to give it again, and the list of icons doesn't tell.
    a.l.show("prefs", "IconPicker");
    a.wait(1.0);
    assert!(!seen(&a));
    a.l.show("prefs", "Hidden");
    a.wait(1.0);
    assert!(!seen(&a));
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_search_knows_other_words() {
    let mut a = launcher(412, 892, 0, &[]);
    for (q, id) in [
        ("conver", "calculator"),
        ("currency", "calculator"),
        ("alarm", "clock"),
    ] {
        a.l.query = q.into();
        a.l.search();
        assert_eq!(a.l.entry(a.l.listed[0]).id, id, "{q}");
    }
}

#[test]
fn locked_away_apps_say_nothing() {
    let mut a = launcher(412, 892, 0, &[("hidden", serde_json::json!(["files"]))]);
    let note = |id| Note {
        id,
        app: "Files".into(),
        from: "files".into(),
        title: "Secret".into(),
        body: "Very".into(),
        opens: true,
        urgent: false,
    };
    a.l.note(note(1));
    assert_eq!(a.l.shade.notes[0].title, "Secret");
    a.l.cfg.all.insert("hideLock".into(), true.into());
    a.l.cfg
        .all
        .insert("notifiers".into(), serde_json::json!([]));
    a.l.note(note(2));
    let n = &a.l.shade.notes[0];
    assert_eq!((n.title.as_str(), n.app.as_str()), ("Notification", ""));
    assert!(!n.body.contains("Very") && n.from.is_empty());
    // Its name isn't kept for the settings either.
    assert!(a.l.cfg.list("notifiers").is_empty());
    // Nor is its card among the recent apps.
    a.l.recents.list.push(("@files".into(), Surface::new(4, 4)));
    a.l.recents.list.push(("@clock".into(), Surface::new(4, 4)));
    a.l.open_recents();
    let left: Vec<_> = a.l.recents.list.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(left, ["@clock"]);
}

#[test]
fn corners_from_square_to_round() {
    use crate::draw::round;
    let menu = |much: f32| {
        let mut a = launcher(412, 892, 0, &[("corners", much.into())]);
        a.l.menu(
            vec![("Open", "apps", Do::AllApps)],
            Rect::new(100, 300, 1, 1),
        );
        let m = a.l.px(16.0);
        a.l.layers[Id::Over as usize].s.at(m + 1, m + 1) >> 24
    };
    // The very corner of the card: there when it is square, only shadow when it is round.
    assert_eq!(menu(0.0), 255);
    assert!(menu(1.0) < 200);
    assert!(menu(1.6) <= menu(1.0));
    round::set(1.6);
    assert_eq!((round::by(10.0), round::end(20)), (16.0, 10.0));
    round::set(1.0);
}

/// The display as Settings hears of it from the session.
fn display(k: f32, w: i32, h: i32) -> crate::display::Display {
    use crate::display::{Display, Mode, sizes};
    let mode = |w, h, hz| Mode { w, h, hz };
    Display {
        sizes: sizes(k, w, h),
        size: 1.0,
        modes: vec![
            mode(1920, 1080, 60),
            mode(1920, 1080, 50),
            mode(1280, 720, 60),
        ],
        ..Default::default()
    }
}
impl Hand {
    fn prefs(&self) -> &host::Host {
        &self.l.hosts.all[self.l.host_at().expect("an app of ours is open")]
    }
    /// Taps something in Settings by what it says.
    fn choose(&mut self, m: crate::native::Msg) {
        let (r, roll) = self.prefs().tap_at(m).expect("it is there");
        let at = self.l.host_at().unwrap();
        self.l.hosts.all[at].roll.x = roll;
        self.wait(0.1);
        let (x, y) = r.middle();
        self.press(x, y);
        self.wait(0.3);
    }
    fn chips(&self, name: &str) -> Vec<(String, bool, crate::native::Msg)> {
        let mut all = self.prefs().view.body.iter();
        all.find_map(|i| match i {
            crate::native::Item::Chips { title, list } if title == name => Some(list.clone()),
            _ => None,
        })
        .unwrap_or_default()
    }
}

#[test]
fn display_size_and_resolution_on_every_screen() {
    let all = [
        (320, 568, 1.0),
        (568, 320, 1.0),
        (640, 1136, 2.0),
        (1136, 640, 2.0),
        (1280, 800, 1.0),
        (1920, 1080, 1.0),
        (2560, 1600, 2.0),
    ];
    at_once(&all, |&(w, h, base)| {
        for size in crate::display::sizes(base, w, h) {
            let mut a = launcher(w, h, 0, &[]);
            a.l.set_scale(base * size);
            a.l.resize(w, h, 0);
            a.l.set_display(crate::display::Display {
                size,
                ..display(base, w, h)
            });
            a.l.show("prefs", "Display");
            a.wait(1.0);
            assert_eq!(a.l.front(), Some("@prefs"), "{w}x{h} {size}");
            // Every choice can be reached, on the screen.
            let sizes = a.chips("Display size");
            let modes = a.chips("Resolution");
            assert_eq!(sizes.len() > 1, crate::display::sizes(base, w, h).len() > 1);
            assert_eq!(modes.len(), 4);
            assert!(modes[0].1 && modes[0].0 == "Automatic");
            for (_, _, m) in sizes.iter().chain(&modes) {
                let (r, _) = a.prefs().tap_at(*m).unwrap();
                let v = a.prefs().viewport;
                assert_eq!(r.clip(&v), r, "{w}x{h} {size} {m:?}");
            }
            // So can the question.
            a.l.actions();
            a.choose(modes[3].2);
            let mode = a.l.display().modes[2];
            let try_it = Action::Change(Change::Mode(Some(mode)));
            assert!(a.l.actions().contains(&try_it), "{w}x{h} {size}");
            for (keep, n) in [(true, 1), (false, 0)] {
                a.l.set_display(crate::display::Display {
                    left: Some(15),
                    ..display(base, w, h)
                });
                assert!(a.l.host_asks());
                let (r, _) = a.prefs().tap_at((36, n)).unwrap();
                assert_eq!(r.clip(&Rect::new(0, 0, w, h)), r, "{w}x{h} {size}");
                a.choose((36, n));
                assert!(a.l.actions().contains(&Action::Change(Change::Keep(keep))));
                assert!(!a.l.host_asks());
            }
        }
    });
}

#[test]
fn a_display_with_one_mode_offers_none() {
    let mut a = launcher(640, 1136, 0, &[]);
    a.l.set_scale(2.0);
    a.l.resize(640, 1136, 0);
    let mut d = display(2.0, 640, 1136);
    d.modes.truncate(1);
    a.l.set_display(d);
    a.l.show("prefs", "Display");
    a.wait(1.0);
    assert!(a.chips("Resolution").is_empty());
    assert_eq!(a.chips("Display size").len(), 3);
}

#[test]
fn another_display_size_at_once() {
    let mut a = launcher(640, 1136, 40, &[]);
    a.l.set_scale(2.0);
    a.l.resize(640, 1136, 0);
    a.two_pages();
    a.l.reload();
    a.l.page.jump(640.0);
    a.l.set_display(display(2.0, 640, 1136));
    a.l.show("prefs", "Display");
    a.wait(1.0);
    let small = a.chips("Display size")[0].clone();
    assert_eq!(small.0, "80%");
    a.l.actions();
    a.choose(small.2);
    assert_eq!(a.l.cfg.all["displaySize"], serde_json::json!(0.8));
    assert!(a.l.actions().contains(&Action::Save(vec!["displaySize"])));
    // What the session does then. Settings stays open, and so does the page of the home screen.
    let before = a.prefs().view.body.len();
    a.l.set_scale(1.6);
    a.l.resize(640, 1136, 0);
    a.wait(0.5);
    assert_eq!((a.l.w, a.l.scale()), (640, 1.6));
    assert_eq!(a.l.front(), Some("@prefs"));
    assert_eq!(a.prefs().view.body.len(), before);
    assert_eq!(a.l.page_now(), 1);
    assert_eq!(a.l.d.icon, (56.0f32 * 1.6).round() as i32);
}

/// Harpia is steel whatever the colour is: choosing one there has to do something all the same.
#[test]
fn a_chosen_colour_is_seen() {
    let mut a = launcher(412, 869, 0, &[]);
    a.l.show("prefs", "Colour");
    a.wait(1.0);
    assert_eq!(a.l.cfg.str("style"), "harpia");
    let steel = a.l.theme.primary;
    a.choose((3, 6));
    a.wait(0.5);
    let red = a.l.theme.primary;
    assert_eq!(
        (a.l.cfg.str("style"), a.l.cfg.str("seed")),
        ("tonal", "#c5221f")
    );
    a.choose((3, 2));
    a.wait(0.5);
    let green = a.l.theme.primary;
    assert!(steel != red && red != green && green != steel);
    // Another style that has colours stays.
    a.l.cfg.all.insert("style".into(), "vibrant".into());
    a.choose((3, 0));
    assert_eq!(a.l.cfg.str("style"), "vibrant");
}

/// With the device's home button: out of a page of Settings, and back into it through the recent apps.
#[test]
fn settings_come_back_as_they_were_left() {
    let mut a = launcher(412, 869, 3, &[("nav", "key".into())]);
    let push = |a: &mut Hand, n: usize| {
        for _ in 0..n {
            a.l.home_button(true, a.t);
            a.wait(0.05);
            a.l.home_button(false, a.t);
            a.wait(0.1);
        }
        a.wait(1.2);
    };
    let title = |a: &Hand| a.prefs().view.title.clone();
    a.l.open_settings();
    a.wait(1.0);
    a.l.show("prefs", "StatusBar");
    a.wait(1.0);
    a.pull((200.0, 700.0), (200.0, 300.0));
    a.wait(1.5);
    let at = a.l.host_at().unwrap();
    let (page, rolled) = (title(&a), a.l.hosts.all[at].roll.x);
    assert!(rolled > 0.0);
    for _ in 0..3 {
        push(&mut a, 1);
        assert_eq!(a.l.front(), None);
        push(&mut a, 2);
        assert!(a.l.recents.on);
        a.press(206.0, 400.0);
        a.wait(1.2);
        assert_eq!(a.l.front(), Some("@prefs"));
        assert_eq!(
            (title(&a), a.l.hosts.all[at].roll.x),
            (page.clone(), rolled)
        );
    }
    // Another page can still be asked for.
    a.l.show("prefs", "Display");
    a.wait(0.5);
    assert_ne!(title(&a), page);
    // Thrown away, it begins with its list again.
    push(&mut a, 1);
    push(&mut a, 2);
    a.pull((206.0, 434.0), (206.0, 100.0));
    a.wait(0.8);
    assert!(a.l.recents.list.iter().all(|r| r.0 != settings::PANEL));
    assert!(a.l.hosts.all.is_empty());
}

/// The same with a program: it is started once, never closed, and only comes forward again.
#[test]
fn programs_stay_through_the_recent_apps() {
    for way in ["key", "buttons", "swipes"] {
        let mut a = launcher(412, 869, 3, &[("nav", way.into())]);
        a.l.launch("x0");
        a.l.window_ready("x0");
        a.wait(1.0);
        for _ in 0..3 {
            a.l.actions();
            a.l.go(nav::Go::Home);
            a.wait(1.2);
            a.l.go(nav::Go::Recents);
            a.wait(1.0);
            a.press(206.0, 400.0);
            // Its last picture grows from the card, not the one for an app that starts.
            let w = a.l.window.as_ref().unwrap();
            assert!(w.z.x > 0.3, "{way}: {}", w.z.x);
            a.l.window_ready("x0");
            a.wait(1.2);
            assert_eq!(a.l.front(), Some("x0"), "{way}");
            let acts = a.l.actions();
            assert!(!acts.iter().any(|x| matches!(x, Action::Close(_))), "{way}");
            // The last word is that it is in front.
            let last = acts
                .iter()
                .rev()
                .find(|x| matches!(x, Action::Launch(_) | Action::Home));
            assert!(matches!(last, Some(Action::Launch(_))), "{way}: {acts:?}");
        }
    }
}

/// Who uses the device is at the top of the list and goes away with it.
#[test]
fn the_account_scrolls_with_the_settings() {
    let mut a = launcher(412, 869, 0, &[]);
    a.l.open_settings();
    a.wait(1.0);
    let v = a.l.panel.viewport;
    let i = (a.l.panel.hits.iter())
        .position(|h| h.1 == settings::Control::Page("Users"))
        .unwrap();
    let r = a.l.panel.hits[i].0;
    assert!(i >= a.l.panel.list_at && r.y == v.y);
    a.pull((200.0, 800.0), (200.0, 500.0));
    a.wait(2.0);
    assert!(a.l.settings_list().unwrap().from.y > r.h / 2);
    a.pull((200.0, 500.0), (200.0, 850.0));
    a.wait(2.0);
    a.press(r.middle().0, r.middle().1);
    a.wait(1.0);
    assert_eq!(a.l.front(), Some("@prefs"));
}

/// With the finger alone: out of the dock and back, from the home screen and from the app list.
#[test]
fn icons_are_dragged_into_the_dock() {
    for (w, h) in [(412, 892), (320, 568), (1280, 800)] {
        let set = [
            ("dock", serde_json::json!(["phone", "messages"])),
            ("home", serde_json::json!(["clock", "files"])),
        ];
        let mut a = launcher(w, h, 0, &set);
        a.wait(1.0);
        let drag = |a: &mut Hand, from: (f32, f32), to: (f32, f32)| {
            a.down(from.0, from.1);
            a.wait(0.7);
            a.to(from, to, 0.3);
            a.up(to.0, to.1);
            a.wait(1.0);
        };
        let middle = |r: Rect| (r.x as f32 + r.w as f32 / 2.0, r.y as f32 + r.h as f32 / 2.0);
        let end = |a: &Hand| (w as f32 - 4.0, middle(a.l.d.dock).1);
        // One of the home screen.
        let (from, to) = (a.icon("clock"), end(&a));
        drag(&mut a, from, to);
        assert_eq!(a.l.dock(), ["phone", "messages", "clock"], "{w}");
        assert_eq!(a.l.cfg.list("home"), ["files"]);
        assert!(a.l.over == Over::None && a.l.carried.is_none());
        // To another place in the dock.
        let (from, to) = (middle(a.l.dock_cell(2)), middle(a.l.dock_cell(0)));
        drag(&mut a, from, (to.0 - 8.0, to.1));
        assert_eq!(a.l.dock(), ["clock", "phone", "messages"], "{w}");
        assert_eq!(a.l.cfg.list("home"), ["files"]);
        // Out of it, onto the page, and the menu can bring it back.
        let from = middle(a.l.dock_cell(1));
        let to = (w as f32 / 2.0, a.l.d.pages.y as f32 + 30.0);
        a.l.actions();
        drag(&mut a, from, to);
        assert_eq!(a.l.dock(), ["clock", "messages"], "{w}");
        assert!(a.l.cfg.list("home").contains(&"phone".to_string()));
        let saved = a.l.actions();
        let dock = |x: &Action| matches!(x, Action::Save(k) if k.contains(&"dock"));
        assert!(saved.iter().any(dock), "{saved:?}");
        let (x, y) = a.icon("phone");
        a.down(x, y);
        a.wait(0.7);
        let Over::Menu(rows) = a.l.over.clone() else {
            panic!("no menu");
        };
        assert!(rows.iter().any(|r| r.1 == Do::ToDock("phone".into())));
        a.up(x, y);
        a.l.close_over();
        a.wait(1.0);
        // A full dock takes no more, and nothing gets lost.
        let full = ["clock", "messages", "calculator", "notes", "gallery"];
        a.l.cfg.all.insert("dock".into(), serde_json::json!(full));
        a.l.redock();
        let (from, to) = (a.icon("phone"), end(&a));
        drag(&mut a, from, to);
        assert_eq!(a.l.dock(), full);
        assert!(a.l.cfg.list("home").contains(&"phone".to_string()));
    }
}

/// Two taps on the empty home screen: the lock screen comes down, and it is locked from the start.
#[test]
fn locking_by_two_taps_moves() {
    for glass in [true, false] {
        let (mut a, d) = pinned(&format!("softly{glass}"), 412, 869);
        a.l.cfg.all.insert("lockGlass".into(), glass.into());
        a.l.cfg.all.insert("tapToLock".into(), true.into());
        a.l.cfg.all.insert("home".into(), serde_json::json!([]));
        a.l.reload();
        a.wait(1.0);
        for _ in 0..2 {
            a.tap(206.0, 300.0);
            a.wait(0.05);
        }
        assert!(a.l.locked() && !a.l.can_screenshot());
        assert!(
            a.l.lock.up.x > 100.0,
            "it is still coming: {}",
            a.l.lock.up.x
        );
        // A finger can't hold it open.
        a.l.finger(Touch::Down, 0, 206.0, 300.0, a.t);
        a.wait(0.05);
        assert_eq!(a.l.lock.up.x, 0.0);
        a.l.finger(Touch::Up, 0, 206.0, 300.0, a.t);
        a.wait(1.0);
        assert!(a.l.locked() && a.l.lock.up.x == 0.0);
        std::fs::remove_dir_all(d).unwrap();
    }
}

/// "Change icon" shows that app's own page.
#[test]
fn changing_an_icon_from_its_menu() {
    for (w, h) in [(412, 892), (1280, 800)] {
        let mut a = launcher(w, h, 0, &[]);
        a.wait(1.0);
        a.l.run(Do::ChangeIcon("clock".into()));
        a.wait(1.0);
        assert_eq!(a.l.front(), Some("@prefs"));
        let host = a.l.hosts.all.last().unwrap();
        assert_eq!(host.view.title, "Icon");
        assert!(host.view.back);
    }
}

/// Set in the clock, it rings over the lock screen, and stops, snoozes or gives up.
#[test]
fn an_alarm_rings() {
    use crate::services::{alarms::Alarm, sounds::ALARM};
    let host = |a: &Hand| a.l.front().map(str::to_owned);
    for (w, h) in [(412, 869), (320, 568)] {
        let (mut a, d) = pinned(&format!("alarm{w}"), w, h);
        // Its page is behind the tab.
        a.l.launch("clock");
        a.wait(1.0);
        a.press(w as f32 * 0.38, h as f32 - 72.0);
        a.wait(1.0);
        assert_eq!(host(&a).as_deref(), Some("@alarms"), "{w}");
        a.l.go(nav::Go::Home);
        a.wait(1.0);
        a.l.lock_now();
        a.l.set_screen(false);
        a.l.actions();
        use chrono::Timelike;
        let now = crate::services::line::now();
        let alarm = |t: i64| {
            let t = chrono::DateTime::from_timestamp(t, 0).unwrap();
            let t = t.with_timezone(&chrono::Local);
            Alarm {
                hour: t.hour(),
                minute: t.minute(),
                days: 127,
                ..Default::default()
            }
        };
        a.l.alarms.keep(alarm(now + 3600), now);
        a.l.alarms_look(now);
        let at = a.l.alarms.soonest().unwrap();
        assert!(a.l.actions().contains(&Action::Wake(Some(at))));
        assert!(a.l.is_dark());
        a.l.alarms.drop_one(1);
        // This minute, set a while ago.
        a.l.alarms.keep(alarm(now), now - 120);
        a.l.alarms_look(now);
        assert!(!a.l.is_dark());
        a.wait(1.0);
        assert_eq!(host(&a).as_deref(), Some("@ring"));
        assert!(!a.l.locked(), "it shows over the lock screen");
        assert!(a.l.actions().contains(&Action::Sound(ALARM, true)));
        // Away from it: the lock screen is still there, and it rings again later.
        a.l.go(nav::Go::Home);
        a.wait(1.0);
        let rings = a.l.alarms.rings().is_some();
        assert_eq!((a.l.locked(), rings, host(&a)), (true, false, None));
        a.l.alarms_look(now + 2);
        assert!(a.l.actions().contains(&Action::Quiet(ALARM)));
        assert!(a.l.alarms.all[0].next().is_some());
        // Again, and now somebody stops it.
        a.l.alarms.keep(alarm(now), now - 120);
        a.l.alarms_look(now);
        a.wait(1.0);
        assert_eq!(host(&a).as_deref(), Some("@ring"));
        let at = a.l.host_at().unwrap();
        let (r, down) = a.l.hosts.all[at].tap_at((3, 1)).unwrap();
        let v = a.l.app_area();
        assert!(
            down == 0.0 && r.y + r.h <= v.y + v.h,
            "{w}x{h}: Stop is cut off: {r:?} {v:?}"
        );
        a.press((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
        a.wait(1.0);
        assert!(a.l.alarms.rings().is_none(), "stopped");
        assert!(a.l.locked() && host(&a).is_none());
        std::fs::remove_dir_all(d).unwrap();
    }
}

/// Both buttons take a picture, whichever is first, and do nothing else.
#[test]
fn power_and_volume_down_take_a_picture() {
    use super::shade::Change;
    for power_first in [true, false] {
        let mut a = launcher(412, 840, 0, &[]);
        a.wait(1.0);
        a.l.system.volume = Some(0.4);
        a.l.actions();
        if power_first {
            a.l.power_button(true, a.t);
            a.l.volume_button(-1, a.t + 0.2);
        } else {
            a.l.volume_button(-1, a.t);
            a.l.power_button(true, a.t + 0.2);
        }
        assert_eq!(a.l.system.volume, Some(0.4), "{power_first}");
        assert!(a.l.level_put().is_none(), "no bar in the picture");
        // Held on: no menu, and the volume stays.
        a.wait(1.5);
        assert!(!a.l.lock.menu);
        a.l.volume_button(0, a.t);
        a.l.power_button(false, a.t);
        assert!(!a.l.is_dark());
        let acts = a.l.actions();
        let shots = acts.iter().filter(|x| **x == Action::Screenshot).count();
        assert_eq!(shots, 1);
        let last = acts.iter().rev().find_map(|x| match x {
            Action::Change(Change::Volume(v)) => Some(*v),
            _ => None,
        });
        assert!(last.is_none_or(|v| v == 0.4));
        // One after the other is each of them.
        a.l.volume_button(-1, a.t);
        a.l.volume_button(0, a.t + 0.1);
        a.l.power_button(true, a.t + 1.0);
        a.l.power_button(false, a.t + 1.1);
        assert!(a.l.is_dark() && !a.l.actions().contains(&Action::Screenshot));
    }
}

#[test]
fn a_shuffled_pad_types_what_it_shows() {
    let (mut a, d) = pinned("shuffle", 412, 840);
    a.l.cfg.all.insert("scramblePin".into(), true.into());
    let mut seen = std::collections::HashSet::new();
    for _ in 0..6 {
        a.l.lock_now();
        a.l.lock_home();
        a.wait(0.5);
        let all: String = a.l.lock.order.iter().collect();
        let mut sorted: Vec<char> = all.chars().collect();
        sorted.sort();
        assert_eq!(sorted, ('0'..='9').collect::<Vec<_>>());
        seen.insert(all);
        a.l.lock_back_out();
        a.wait(1.0);
    }
    assert!(seen.len() > 3);
    a.l.lock_home();
    a.wait(1.0);
    for c in "1234".chars() {
        let hit = a.l.lock.hits.iter();
        let r = hit
            .clone()
            .find(|h| h.1 == super::locker::Press::Digit(c))
            .unwrap()
            .0;
        let (x, y) = r.middle();
        a.press(x, y);
    }
    assert_eq!(a.l.lock.typed, "1234");
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn it_wakes_by_as_many_taps_as_chosen() {
    let taps = |n: i32, times: &[f64]| {
        let mut a = launcher(412, 840, 0, &[("wakeTaps", n.into())]);
        a.wait(1.0);
        a.l.set_screen(false);
        a.wait(1.0);
        let t = a.t;
        for at in times {
            a.l.finger(Touch::Down, 0, 200.0, 400.0, t + at);
            a.l.finger(Touch::Up, 0, 200.0, 400.0, t + at + 0.05);
        }
        !a.l.is_dark()
    };
    assert!(!taps(0, &[0.0, 0.2]));
    assert!(taps(1, &[0.0]));
    assert!(!taps(2, &[0.0]) && !taps(2, &[0.0, 0.8]));
    assert!(taps(2, &[0.0, 0.25]) && taps(2, &[0.0, 0.8, 1.0]));
}

/// The arrow comes with the finger, lights up where letting go goes back, and leaves again.
#[test]
fn an_arrow_shows_the_way_back() {
    let mut a = launcher(412, 840, 0, &[]);
    a.l.launch("clock");
    a.wait(1.5);
    for (from, to) in [(2.0, 1.0), (410.0, -1.0)] {
        let put = |a: &Hand| a.l.level_put();
        a.l.finger(Touch::Down, 0, from, 400.0, a.t);
        assert!(put(&a).is_none());
        a.l.finger(Touch::Move, 0, from + to * 20.0, 410.0, a.t + 0.05);
        let little = put(&a).unwrap();
        assert!(!a.l.moves.edge.unwrap().ready);
        a.l.finger(Touch::Move, 0, from + to * 90.0, 420.0, a.t + 0.1);
        let much = put(&a).unwrap();
        assert!(a.l.moves.edge.unwrap().ready && much.to.w > little.to.w);
        assert_eq!(much.to.x == 0 || much.to.x < 100, to > 0.0);
        assert!(a.l.scene().iter().any(|p| p.id == Id::Level));
        // Back to the edge: it stays in the app.
        a.l.finger(Touch::Move, 0, from + to * 10.0, 420.0, a.t + 0.2);
        a.l.finger(Touch::Up, 0, from + to * 10.0, 420.0, a.t + 0.25);
        a.wait(1.0);
        assert!(put(&a).is_none());
        assert_eq!(a.l.front(), Some("@clock"));
    }
}

/// Settings asks for a file, Files offers what fits, and the choice arrives.
#[test]
fn a_sound_and_a_picture_are_chosen_in_files() {
    use crate::native::storage::home;
    let d = home().join("Music");
    std::fs::create_dir_all(&d).unwrap();
    for f in ["ding.ogg", "notes.txt"] {
        std::fs::write(d.join(f), "x").unwrap();
    }
    let red = image::RgbImage::from_pixel(300, 200, image::Rgb([200, 30, 30]));
    red.save(d.join("red.png")).unwrap();
    let mut a = launcher(412, 840, 0, &[]);
    let settle = |a: &mut Hand| {
        a.wait(1.0);
        while a.l.hosts.all[a.l.host_at().unwrap()].waits() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            a.wait(0.1);
        }
    };
    let rows = |a: &Hand| -> Vec<(String, Option<crate::native::Msg>)> {
        let v = &a.l.hosts.all[a.l.host_at().unwrap()].view;
        v.body
            .iter()
            .filter_map(|i| match i {
                crate::native::Item::Row(r) => Some((r.title.clone(), r.msg)),
                _ => None,
            })
            .collect()
    };
    let pick = |a: &mut Hand, name: &str| {
        let m = rows(a)
            .into_iter()
            .find(|r| r.0 == name)
            .unwrap()
            .1
            .unwrap();
        let at = a.l.host_at().unwrap();
        let r = a.l.hosts.all[at].tap_at(m).unwrap();
        let (x, y) = r.0.middle();
        a.press(x, y);
        settle(a);
    };
    a.l.show("files", "choose:sound:Notifications:message-new-sms");
    settle(&mut a);
    let has = |a: &Hand, n: &str| rows(a).iter().any(|r| r.0 == n);
    assert!(has(&a, "ding.ogg") && !has(&a, "notes.txt") && !has(&a, "red.png"));
    pick(&mut a, "ding.ogg");
    assert_eq!(a.l.front(), Some("@prefs"));
    let voice = |a: &Hand| crate::services::sounds::Voice::of(&a.l.cfg, "message-new-sms", true);
    assert_eq!(voice(&a).file, d.join("ding.ogg").to_string_lossy());
    // The wallpaper brings its colour along.
    a.l.show("files", "choose:picture:Colour");
    settle(&mut a);
    a.l.show("prefs", &format!("Colour:{}", d.join("red.png").display()));
    settle(&mut a);
    assert!(a.l.cfg.str("wallpaper").ends_with("Music/red.png"));
    // A face is a small square.
    a.l.show("prefs", &format!("Users:{}", d.join("red.png").display()));
    settle(&mut a);
    let face = image::ImageReader::open(home().join(".face"))
        .unwrap()
        .with_guessed_format()
        .unwrap()
        .decode()
        .unwrap();
    assert_eq!((face.width(), face.height()), (256, 256));
    std::fs::remove_file(home().join(".face")).unwrap();
    std::fs::remove_dir_all(d).unwrap();
}

/// What arrived in an app, as it would stand there.
fn typed_text(a: &mut Hand) -> String {
    let mut s = String::new();
    for x in a.l.actions() {
        match x {
            Action::Type(Key::Char(c)) => s.push(c),
            Action::Type(Key::Back) => drop(s.pop()),
            _ => {}
        }
    }
    s
}
fn key_at(a: &Hand, k: Key) -> (f32, f32) {
    let r = a.l.keys.list.iter().find(|x| x.1 == k).unwrap().0;
    let (x, y) = r.middle();
    (x, y + a.l.h as f32 - a.l.keys.up.x)
}
fn draw_word(a: &mut Hand, word: &str) {
    let at: Vec<_> = word.chars().map(|c| key_at(a, Key::Char(c))).collect();
    a.l.finger(Touch::Down, 0, at[0].0, at[0].1, a.t);
    for w in at.windows(2) {
        for i in 1..=5 {
            a.wait(1.0 / 60.0);
            let k = i as f32 / 5.0;
            let (x, y) = (
                w[0].0 + (w[1].0 - w[0].0) * k,
                w[0].1 + (w[1].1 - w[0].1) * k,
            );
            a.l.finger(Touch::Move, 0, x, y, a.t);
        }
    }
    let (x, y) = at[at.len() - 1];
    a.l.finger(Touch::Up, 0, x, y, a.t);
    a.wait(0.1);
}

#[test]
fn words_are_offered_and_drawn() {
    use super::typing::Sort;
    let mut a = typing_in("always", "swipes");
    a.l.set_sort(Sort::Plain);
    a.l.show_keys(Typing::App);
    a.wait(1.0);
    let press = |a: &mut Hand, k: Key| {
        let (x, y) = key_at(a, k);
        a.press(x, y);
    };
    "becau".chars().for_each(|c| press(&mut a, Key::Char(c)));
    assert_eq!(a.l.keys.more.offers[0], "because");
    press(&mut a, Key::Offer(0));
    assert_eq!(typed_text(&mut a), "because ");
    // One drawn after the other: the space comes by itself, and Back takes a whole one.
    draw_word(&mut a, "hello");
    draw_word(&mut a, "world");
    assert_eq!(typed_text(&mut a), "hello world");
    press(&mut a, Key::Back);
    draw_word(&mut a, "friend");
    let s = typed_text(&mut a);
    assert_eq!(s, "friend", "five letters went before: {s}");
    // Another choice replaces it.
    let other = a.l.keys.more.offers[0].clone();
    press(&mut a, Key::Offer(0));
    assert!(!other.is_empty());
    // After a touch in the app nobody knows where the cursor is.
    "hel".chars().for_each(|c| press(&mut a, Key::Char(c)));
    assert!(!a.l.keys.more.offers.is_empty());
    a.press(200.0, 300.0);
    press(&mut a, Key::Char('l'));
    assert!(a.l.keys.more.offers.is_empty());
}

#[test]
fn passwords_and_terminals_are_left_alone() {
    use super::typing::Sort;
    for sort in [Sort::Quiet, Sort::Unknown, Sort::Terminal] {
        let mut a = typing_in("always", "swipes");
        a.l.set_sort(sort);
        a.l.show_keys(Typing::App);
        a.wait(1.0);
        let slots = a.l.keys.list.iter().any(|k| matches!(k.1, Key::Offer(_)));
        assert!(!slots, "{sort:?}");
        draw_word(&mut a, "hello");
        let s = typed_text(&mut a);
        assert!(s.len() < 2, "{sort:?} {s}");
        let more = a.l.keys.list.iter().any(|k| k.1 == Key::Code(15, 0));
        assert_eq!(more, sort == Sort::Terminal);
        if more {
            for k in [
                Key::Mod(4),
                Key::Char('c'),
                Key::Char('c'),
                Key::Code(15, 0),
            ] {
                let (x, y) = key_at(&a, k);
                a.press(x, y);
            }
            let acts: Vec<_> = a.l.actions();
            let has = |k| acts.contains(&Action::Type(k));
            assert!(has(Key::Code(46, 4)) && has(Key::Char('c')) && has(Key::Code(15, 0)));
        }
    }
    // The PIN and the password on the lock screen neither.
    let (mut a, d) = pinned("quiet", 412, 840);
    a.l.lock_now();
    a.l.lock_home();
    a.l.show_keys(Typing::Lock);
    a.wait(1.0);
    assert!(!a.l.predicts());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn only_a_touch_brings_the_keyboard() {
    let mut a = typing_in("touch", "swipes");
    a.wait(3.0);
    a.l.show_keys(Typing::App);
    a.wait(1.0);
    assert_eq!(a.l.keys.up.x, 0.0, "the app asked by itself");
    a.press(200.0, 300.0);
    a.l.show_keys(Typing::App);
    a.wait(1.0);
    assert!(a.l.keys.up.x > 0.0);
    a.l.hide_app_keys();
    a.wait(3.0);
    a.l.show_keys(Typing::App);
    a.wait(1.0);
    assert_eq!(a.l.keys.up.x, 0.0);
}

/// Music goes on without unlocking: its buttons work, its line moves and can be dragged, and it never opens the lock.
#[test]
fn what_plays_is_on_the_lock_screen() {
    use super::locker::Press;
    for (w, h) in [(320, 568), (412, 869), (900, 500)] {
        let (mut a, d) = pinned(&format!("song{w}"), w, h);
        let song = |pos: f64| {
            Some(Media {
                title: "Boats".into(),
                artist: "Example".into(),
                playing: true,
                art: None,
                pos,
                len: 200.0,
            })
        };
        a.l.lock_now();
        a.wait(1.0);
        a.l.set_media(song(50.0));
        let place = |a: &Hand, p: Press| {
            let r = a.l.lock.hits.iter().find(|x| x.1 == p).unwrap().0;
            assert!(r.x >= 0 && r.y >= 0 && r.x + r.w <= w && r.y + r.h <= h);
            r
        };
        a.l.actions();
        for what in ["Previous", "PlayPause", "Next"] {
            let (x, y) = place(&a, Press::Media(what)).middle();
            a.press(x, y);
            assert!(a.l.actions().contains(&Action::Play(what)), "{w} {what}");
        }
        // Only the line changes by itself.
        let r = place(&a, Press::Seek);
        let before = picture(&mut a);
        a.wait(20.0);
        let after = picture(&mut a);
        let mut moved = 0;
        for y in 0..h {
            for x in 0..w {
                if before.at(x, y) != after.at(x, y) {
                    assert!(r.has(x as f32, y as f32), "{w}: {x} {y}");
                    moved += 1;
                }
            }
        }
        assert!(moved > 0);
        // Dragged to three quarters, with a thumb that also goes up.
        let y = r.middle().1;
        let at = |p: f32| r.x as f32 + r.w as f32 * p;
        a.l.finger(Touch::Down, 0, at(0.3), y, a.t);
        a.l.finger(Touch::Move, 0, at(0.75), y - 60.0, a.t + 0.1);
        a.l.finger(Touch::Up, 0, at(0.75), y - 60.0, a.t + 0.2);
        let to = a.l.actions().into_iter().find_map(|x| match x {
            Action::Seek(to) => Some(to),
            _ => None,
        });
        assert!((to.unwrap() - 150.0).abs() < 1.0, "{to:?}");
        assert!(a.l.locked() && !a.l.lock.asking);
        // Switched off, or over, it is gone.
        a.l.set_media(None);
        assert!(!a.l.lock.hits.iter().any(|x| x.1 == Press::Seek));
        std::fs::remove_dir_all(d).unwrap();
    }
}

/// The converter has no icon any more: the calculator leads there.
#[test]
fn the_calculator_opens_the_converter() {
    for (w, h) in [(320, 568), (869, 412), (1280, 800)] {
        let mut a = launcher(w, h, 0, &[]);
        assert!(!a.l.apps.iter().any(|a| a.id == "converter"));
        a.l.launch("calculator");
        a.wait(1.0);
        let (x, y) = a.l.calc.test_units();
        a.press(x, y);
        a.wait(1.0);
        assert_eq!(a.l.front(), Some("@converter"), "{w}");
    }
}

/// Pulled from the left it has the notifications, from the right the controls, and a swipe leads across.
#[test]
fn notifications_and_controls_apart() {
    use super::shade::{Item, Side};
    for (w, h) in [(320, 568), (869, 412), (1280, 800)] {
        let mut a = launcher(w, h, 0, &[("shadeSplit", true.into())]);
        a.l.set_system(System {
            wifi: Some(true),
            volume: Some(0.5),
            ..Default::default()
        });
        let (w, h) = (w as f32, h as f32);
        let controls = |a: &Hand| a.l.shade.hits.iter().any(|x| x.1 == Item::Wifi);
        a.pull((w * 0.2, 4.0), (w * 0.2, h * 0.8));
        a.wait(1.0);
        assert!(a.l.shade.open.x > 0.99 && a.l.shade.side == Side::Notes && !controls(&a));
        let at = a.l.shade_at();
        let (x, y) = (at.x as f32 + at.w as f32 * 0.6, at.y as f32 + 20.0);
        a.pull((x, y), (x - 120.0, y + 5.0));
        a.wait(0.5);
        assert!(a.l.shade.open.x > 0.99 && a.l.shade.side == Side::Controls && controls(&a));
        // Once more the same way there is nothing.
        let at = a.l.shade_at();
        let (x, y) = (at.x as f32 + at.w as f32 * 0.3, at.y as f32 + 20.0);
        a.pull((x + 120.0, y), (x, y));
        assert!(a.l.shade.side == Side::Controls);
        a.pull((x, y), (x + 120.0, y));
        assert!(a.l.shade.side == Side::Notes && !controls(&a));
        a.l.shade.open.jump(0.0);
        a.wait(0.5);
        a.pull((w * 0.8, 4.0), (w * 0.8, h * 0.8));
        a.wait(1.0);
        assert!(a.l.shade.side == Side::Controls && controls(&a));
    }
}

/// Without a dock the search bar lies at the bottom and works, the pages are taller, and the dock's apps come back
/// with it. Edge to edge and a plate stay as they were.
#[test]
fn a_home_screen_without_a_dock() {
    for (w, h) in [(320, 568), (412, 869), (869, 412), (1280, 800)] {
        let with = launcher(w, h, 0, &[]);
        let had = with.l.dock();
        assert!(!had.is_empty());
        let mut a = launcher(w, h, 0, &[("dockShape", "none".into())]);
        a.wait(0.5);
        assert!(a.l.dock().is_empty() && a.l.dock_all().is_empty());
        assert!(a.l.d.pages.h > with.l.d.pages.h, "{w}");
        assert!(!a.l.dock_room("notes"));
        let r = a.l.d.search;
        assert!(r.y + r.h <= h && a.l.d.pages.y + a.l.d.pages.h <= a.l.d.dots);
        if r.h > 0 {
            let (x, y) = r.middle();
            a.press(x, y);
            a.wait(1.5);
            assert!(a.l.keys.to == Typing::Search, "{w}");
            a.l.typed(Key::Back);
            a.wait(1.0);
        }
        // An app from the list can still be put on the home screen, and nothing falls into a dock.
        a.l.cfg.all.insert("dockShape".into(), "plate".into());
        a.l.reload();
        a.wait(0.5);
        assert_eq!(a.l.dock(), had);
    }
}

/// What an app had drawn where the keyboard now is would show below its new picture among the recent apps.
#[test]
fn nothing_old_is_left_under_the_keyboard() {
    let mut a = launcher(412, 869, 1, &[]);
    a.wait(0.5);
    a.l.launch("x0");
    a.l.window_ready("x0");
    a.wait(1.0);
    let paint = |a: &mut Hand, color| {
        let area = a.l.app_area();
        a.l.repaint_app(area, |s| s.clear(area, color));
        area
    };
    let whole = paint(&mut a, 0xffff_0000);
    a.l.show_keys(Typing::App);
    a.wait(1.0);
    let above = paint(&mut a, 0xff00_ff00);
    assert!(above.h < whole.h);
    let s = &a.l.layers[Id::App as usize].s;
    let at = |y: i32| s.px[(y * s.w + s.w / 2) as usize];
    assert_eq!(at(above.y + above.h - 1), 0xff00_ff00);
    assert_eq!(at(above.y + above.h), a.l.background());
    assert_eq!(at(whole.y + whole.h - 1), a.l.background());
}

/// The row with Tab and the arrows is turned off while the keyboard is up: it gets shorter, and only
/// what there is of it is shown, also while it is on its way down to the new height.
#[test]
fn a_keyboard_that_gets_shorter() {
    let mut a = launcher(1280, 800, 1, &[]);
    a.wait(0.5);
    a.l.launch("x0");
    a.l.window_ready("x0");
    a.wait(1.0);
    a.l.cfg.all.insert("kbdExtra".into(), "always".into());
    a.l.show_keys(Typing::App);
    a.wait(1.0);
    let tall = a.l.keys_height();
    a.l.cfg.all.insert("kbdExtra".into(), "never".into());
    a.l.reload();
    a.l.show_keys(Typing::App);
    assert!(a.l.keys_height() < tall);
    a.wait(1.0);
}

/// Only what is behind the icons goes. They stay a dock, above a wide search bar or alone.
#[test]
fn a_dock_of_icons_alone() {
    for (w, h) in [(320, 568), (412, 869), (869, 412), (1280, 800)] {
        for search in [true, false] {
            let set = |shape: &str| [("dockShape", shape.into()), ("showSearch", search.into())];
            let plate = launcher(w, h, 0, &set("plate"));
            let mut a = launcher(w, h, 0, &set("float"));
            a.wait(0.5);
            assert_eq!(a.l.dock(), plate.l.dock());
            let (dock, bar, pages) = (a.l.d.dock, a.l.d.search, a.l.d.pages);
            assert!(pages.y + pages.h <= a.l.d.dots && a.l.d.dots < dock.y);
            assert!(a.l.d.rows >= 1 && dock.y + dock.h <= h);
            assert!(search || bar.h == 0);
            if bar.h > 0 {
                assert!(bar.y >= dock.y + dock.h && bar.y + bar.h <= h);
                let (x, y) = bar.middle();
                assert_eq!(a.l.find(x, y).0, Hit::Search);
            }
            let (x, y) = a.l.dock_cell(0).middle();
            assert_eq!(a.l.find(x, y).0, Hit::Dock(a.l.dock()[0].clone()));
        }
    }
}

#[test]
fn a_real_keyboard_with_another_layout() {
    let mut a = launcher(412, 892, 0, &[("hardLayout", "de".into())]);
    a.swipe((206.0, 892.0 * 0.55), (206.0, 892.0 * 0.1));
    a.wait(1.);
    let mut press = |keys: &[u16]| {
        for k in keys {
            a.l.hard_key(*k, 1);
        }
        for k in keys.iter().rev() {
            a.l.hard_key(*k, 0);
        }
        a.l.query.clone()
    };
    assert_eq!(press(&[21]), "z");
    // The acute, and what follows it.
    assert_eq!(press(&[13]), "z");
    assert_eq!(press(&[18]), "zé");
    assert_eq!(press(&[42, 12]), "zé?");
    assert_eq!(press(&[100, 16]), "zé?@");
    // The logo and the space bar: American, and back.
    assert_eq!(press(&[125, 57]), "zé?@");
    assert_eq!(press(&[21]), "zé?@y");
    press(&[125, 57]);
    assert_eq!(press(&[21]), "zé?@yz");
    let told: Vec<_> = (a.l.actions().into_iter())
        .filter(|a| matches!(a, Action::Board(..)))
        .collect();
    let de = Some("de");
    assert_eq!(told, [Action::Board(de, false), Action::Board(de, true)]);
    // Chosen in Settings, the server hears of it.
    a.l.cfg.all.insert("hardLayout".into(), "fr".into());
    a.l.reload();
    assert!(a.l.actions().contains(&Action::Board(Some("fr"), true)));
    assert_eq!(a.l.keys.board.now().unwrap().name, "French");
}

#[test]
fn a_film_keeps_the_screen_on() {
    let mut a = launcher(412, 892, 0, &[("screenTimeout", 30.into())]);
    a.l.keep_awake(true);
    a.wait(60.);
    assert!(!a.l.lock.dark);
    // Over: the whole time again, from now.
    a.l.keep_awake(false);
    a.wait(20.);
    assert!(!a.l.lock.dark);
    a.wait(15.);
    assert!(a.l.lock.dark);
    // Behind the lock screen nobody sees it.
    a.l.set_screen(true);
    a.l.keep_awake(true);
    assert!(a.l.locked());
    a.wait(35.);
    assert!(a.l.lock.dark);
}

#[test]
fn another_language_from_settings() {
    let mut a = launcher(412, 892, 0, &[]);
    let names = |a: &Hand| a.l.apps.iter().map(|a| a.name.clone()).collect::<Vec<_>>();
    let before = names(&a);
    a.l.cfg.all.insert("language".into(), "de_DE.UTF-8".into());
    a.l.reload();
    let german = names(&a);
    assert!(german.contains(&"Rechner".into()) && !german.contains(&"Calculator".into()));
    assert!(german.is_sorted_by_key(|n| n.to_lowercase()));
    // Found by its name there, and the pages of Settings too.
    a.l.query = "rechn".into();
    a.l.search();
    assert_eq!(a.l.listed.len(), 1);
    a.l.show("prefs", "Display");
    a.wait(1.0);
    assert_eq!(a.prefs().view.title, "Anzeige");
    // And back.
    a.l.cfg.all.insert("language".into(), "".into());
    a.l.reload();
    assert_eq!(names(&a), before);
}

#[test]
fn every_app_on_the_home_screen() {
    let set = [
        ("home", serde_json::json!(["calculator", "folder-1"])),
        ("dock", serde_json::json!(["phone"])),
        (
            "folders",
            serde_json::json!({"folder-1": {"name": "F", "apps": ["files", "notes"]}}),
        ),
        ("hidden", serde_json::json!(["mines"])),
    ];
    let mut a = launcher(412, 892, 0, &set);
    let before = (a.l.cfg.list("home"), a.l.placed.clone());
    a.l.cfg.all.insert("appList".into(), "home".into());
    a.l.reload();
    // Each has one place: on a page, in a folder or in the dock.
    let has = |a: &Hand, id: &str| a.l.placed.iter().filter(|p| p.0 == id).count();
    for app in a.l.apps.clone() {
        let elsewhere = ["phone", "files", "notes", "mines"].contains(&&*app.id);
        assert_eq!(has(&a, &app.id), usize::from(!elsewhere), "{}", app.id);
    }
    let (x, y) =
        a.l.cell(a.l.placed.iter().find(|p| p.0 == "calculator").unwrap().1)
            .middle();
    let y = y + a.l.d.pages.y as f32;
    // An app there can't just be taken away.
    a.down(x, y);
    a.wait(0.8);
    let Over::Menu(rows) = a.l.over.clone() else {
        panic!("no menu");
    };
    assert!(!rows.iter().any(|r| matches!(r.1, Do::Remove(_))));
    a.up(x, y);
    a.l.close_over();
    a.wait(0.5);
    // A folder can: its apps are beside the others then.
    a.l.run(Do::Remove("folder-1".into()));
    assert_eq!((has(&a, "files"), has(&a, "folder-1")), (1, 0));
    a.l.run(Do::ToDock("files".into()));
    assert_eq!((has(&a, "files"), a.l.dock().len()), (0, 2));
    a.l.run(Do::OutOfDock("files".into()));
    assert_eq!((has(&a, "files"), a.l.dock().len()), (1, 1));
    // What is new gets a place by itself.
    let mut all = a.l.apps.clone();
    all.push(App {
        id: "new".into(),
        name: "Newcomer".into(),
        ..Default::default()
    });
    a.l.set_apps(all);
    assert_eq!(has(&a, "new"), 1);
    // Up is the search, with nothing to see before something is typed.
    a.swipe((206.0, 892.0 * 0.55), (206.0, 892.0 * 0.1));
    a.wait(1.5);
    assert!(a.l.opened() && a.l.listed.is_empty() && a.l.keys.to == Typing::Search);
    a.l.query = "newc".into();
    a.l.search();
    assert_eq!(a.l.listed.len(), 1);
    a.l.home();
    a.wait(1.0);
    // Changed back, the home screen is the old one, and changed again it is the full one.
    let full = a.l.cfg.list("home");
    a.l.cfg.all.insert("appList".into(), "list".into());
    a.l.reload();
    assert_eq!((a.l.cfg.list("home"), a.l.placed.clone()), before);
    a.l.cfg.all.insert("appList".into(), "home".into());
    a.l.reload();
    assert_eq!(a.l.cfg.list("home"), full);
}

#[test]
fn apps_sorted_by_purpose() {
    for (w, h) in [(320, 568), (412, 892), (900, 700)] {
        let mut a = launcher(
            w,
            h,
            0,
            &[
                ("appList", "library".into()),
                ("hidden", serde_json::json!(["mines"])),
            ],
        );
        crate::config::new_group(&mut a.l.cfg.0, "Mine", "weather");
        let mut all = a.l.apps.clone();
        for i in 0..5 {
            all.push(App {
                id: format!("game-{i}"),
                name: format!("Game {i}"),
                shelf: 6,
                ..Default::default()
            });
        }
        a.l.set_apps(all);
        a.l.reload();
        // Every app that isn't hidden is on one shelf, the own folder first.
        assert_eq!(a.l.shelves[0].name, "Mine");
        let mut on: Vec<_> = a.l.shelves.iter().flat_map(|s| s.apps.clone()).collect();
        on.sort();
        let mut all: Vec<_> = a.l.apps.iter().map(|a| a.id.clone()).collect();
        all.retain(|a| a != "mines");
        all.sort();
        assert_eq!(on, all);
        let (fw, fh) = (w as f32, h as f32);
        a.swipe((fw / 2.0, fh * 0.55), (fw / 2.0, fh * 0.1));
        a.wait(1.0);
        assert!(a.l.opened());
        // The cards are beside each other, and inside the screen.
        for i in 0..a.l.shelves.len() {
            let c = a.l.shelf_card(i);
            assert!(c.x >= 0 && c.x + c.w <= w && c.w >= 2 * a.l.d.icon);
            assert!((0..i).all(|j| a.l.shelf_card(j).clip(&c).empty()));
        }
        // A large icon opens its app, the small ones the shelf.
        let i = a.l.shelves.iter().position(|s| s.apps.len() > 4).unwrap();
        let c = a.l.shelf_card(i);
        a.l.roll.x = (c.y - a.l.d.head) as f32;
        a.l.roll.x = a.l.roll.x.clamp(0.0, a.l.roll.max);
        let y = c.y as f32 - a.l.roll.x;
        let (hit, _) = a.l.find(c.x as f32 + 20.0, y + 30.0);
        assert_eq!(hit, Hit::Drawer(a.l.shelves[i].apps[0].clone()));
        let (x, y) = (c.x as f32 + c.w as f32 * 0.75, y + c.h as f32 * 0.75);
        a.tap(x, y);
        a.wait(0.5);
        let Over::Folder(id, apps) = a.l.over.clone() else {
            panic!("no shelf: {:?}", a.l.over);
        };
        assert_eq!(
            (&id, apps.len()),
            (&a.l.shelves[i].id, a.l.shelves[i].apps.len())
        );
        // Held there, an app has the menu of the list.
        let r = apps[1].0;
        let (x, y) = (r.x + r.w / 2 + a.l.over_at.x, r.y + r.h / 2 + a.l.over_at.y);
        a.down(x as f32, y as f32);
        a.wait(0.8);
        let Over::Menu(rows) = a.l.over.clone() else {
            panic!("no menu");
        };
        assert!(!rows.iter().any(|r| matches!(r.1, Do::OutOfFolder(..))));
        a.up(x as f32, y as f32);
        a.l.close_over();
        // A search is a list, as always.
        a.l.query = "calc".into();
        a.l.search();
        assert_eq!(a.l.entry(a.l.listed[0]).id, "calculator");
    }
}

#[test]
fn apps_in_the_background() {
    use crate::services::tray::{Ask, Row, example};
    let row = |id: i32, on: bool, more: bool| Row {
        id,
        text: format!("Row {id}"),
        on,
        tick: None,
        more,
    };
    for (w, h) in [(320, 568), (412, 892), (568, 320), (1280, 800)] {
        let mut a = with_radios(w, h);
        assert_eq!(in_shade(&a, shade::Item::Tray), None);
        let (cloud, chat) = (example("Cloud"), example("Chat"));
        a.l.radio_news(News::Tray(vec![cloud.clone(), chat]));
        let press = |a: &mut Hand, i| {
            a.wait(0.6);
            let (x, y) = in_shade(a, i).unwrap_or_else(|| panic!("{i:?} at {w}x{h}"));
            a.tap(x, y);
        };
        let asked = |a: &mut Hand| {
            let all: Vec<_> = std::mem::take(&mut a.l.actions);
            let one = |x| match x {
                Action::Radio(Radio::Tray(t)) => Some(t),
                _ => None,
            };
            all.into_iter().filter_map(one).next_back()
        };
        press(&mut a, shade::Item::Tray);
        press(&mut a, shade::Item::QuickRow(0));
        assert_eq!(asked(&mut a), Some(Ask::Rows(cloud.clone(), 0)));
        // What is for another menu is of no use here.
        a.l.radio_news(News::Rows("x".into(), 0, vec![row(9, true, false)]));
        let mut rows: Vec<_> = (1..12).map(|i| row(i, i != 1, i == 2)).collect();
        rows[3].tick = Some(true);
        a.l.radio_news(News::Rows(cloud.key.clone(), 0, rows));
        a.wait(0.6);
        // Going on with "More", every row can be reached, and each once.
        let mut seen = 0;
        for _ in 0..12 {
            let n = a.l.quick_card().unwrap().0;
            press(&mut a, shade::Item::QuickRow(n - 1));
            match asked(&mut a) {
                Some(Ask::Click(_, id)) => {
                    assert_eq!(id, 11);
                    seen = id;
                    break;
                }
                Some(other) => panic!("{other:?}"),
                None => {}
            }
        }
        assert_eq!(seen, 11, "{w}x{h}");
        // It is done, and what comes of it is to be seen.
        a.l.radio_news(News::Done(Ok(())));
        a.wait(1.0);
        assert!(a.l.shade.quick.is_none() && a.l.shade.open.x == 0.0);
    }
    // A menu in a menu, one that can't be used, and the way back.
    let mut a = with_radios(412, 892);
    let cloud = example("Cloud");
    a.l.radio_news(News::Tray(vec![cloud.clone()]));
    a.l.tile_held(shade::Item::Tray);
    a.l.quick_press(shade::Item::QuickRow(0));
    let rows = vec![row(1, false, false), row(2, true, true)];
    a.l.radio_news(News::Rows(cloud.key.clone(), 0, rows));
    a.l.actions.clear();
    a.l.quick_press(shade::Item::QuickRow(1));
    assert!(a.l.actions.is_empty());
    a.l.quick_press(shade::Item::QuickRow(2));
    let ask = |i| Action::Radio(Radio::Tray(Ask::Rows(cloud.clone(), i)));
    assert!(a.l.actions.contains(&ask(2)));
    a.l.actions.clear();
    a.l.quick_press(shade::Item::QuickMore);
    assert!(a.l.actions.contains(&ask(0)));
    // The last one ends: the card goes, and the tile.
    a.l.radio_news(News::Tray(vec![]));
    a.wait(1.0);
    assert!(a.l.shade.quick.is_none() && in_shade(&a, shade::Item::Tray).is_none());
}
