// SPDX-License-Identifier: AGPL-3.0-or-later
//! The desktop: windows of other apps and of our own, the mouse, the keys and what opens over them.

use super::*;

fn win(task: u32, x: i32, y: i32, front: bool) -> Win {
    Win {
        task,
        app: "clock".into(),
        title: format!("Window {task}"),
        rect: Rect::new(x, y, 400, 300),
        front,
        bar: true,
        ..Default::default()
    }
}
fn empty(set: &[(&str, serde_json::Value)]) -> Launcher {
    let mut c = Config::load(std::path::Path::new("/nonexistent"));
    c.all.insert("blur".into(), false.into());
    for (k, v) in set {
        c.all.insert((*k).into(), v.clone());
    }
    let mut l = Launcher::new(1280, 800, 1.0, c, crate::apps::all(false)).unwrap();
    l.set_desktop(true);
    l
}
/// Two windows of other apps, the second in front.
fn desk() -> Launcher {
    let mut l = empty(&[]);
    l.desk_windows(vec![win(1, 100, 100, false), win(2, 300, 200, true)]);
    l.desk_orders();
    l
}
fn click(l: &mut Launcher, at: (f32, f32)) -> Vec<Mouse> {
    let mut out = l.desk_move(at.0, at.1);
    out.extend(l.desk_button(LEFT, true));
    out.extend(l.desk_button(LEFT, false));
    out.retain(|m| !matches!(m, Mouse::Away | Mouse::Menus));
    out
}
fn run(l: &mut Launcher, from: f64, secs: f64) -> f64 {
    let mut t = from;
    while t < from + secs {
        t += 1.0 / 60.0;
        l.tick(t, 1.0 / 60.0);
        l.desk_paint(&[], &mut |_, _, _| {});
    }
    t
}
/// Where something on the open panel is.
fn tap(l: &Launcher, what: impl Fn(&panel::Tap) -> bool) -> (f32, f32) {
    let hits = &l.desk.view.hits;
    hits.iter()
        .find(|h| what(&h.1))
        .expect("it is there")
        .0
        .middle()
}
fn rect(l: &Launcher, t: u32) -> Rect {
    l.win(t).expect("the window is there").rect
}

#[test]
fn desktop_repaints_after_rotation_without_window_damage() {
    let mut l = desk();
    let mut draw = |_: &mut Surface, _: Rect, _: Show| {};
    assert!(l.desk_paint(&[], &mut draw).is_some());
    assert!(l.desk_paint(&[], &mut draw).is_none());
    l.resize(800, 1280, 1);
    assert_eq!(
        l.desk_paint(&[], &mut draw),
        Some(Rect::new(0, 0, 800, 1280))
    );
    assert!(l.desk_paint(&[], &mut draw).is_none());
}

#[test]
fn the_top_window_is_found_first() {
    let l = desk();
    assert_eq!(l.desk_part(350.0, 300.0), Part::Content(2));
    assert_eq!(l.desk_part(150.0, 200.0), Part::Content(1));
    assert!(matches!(l.desk_part(150.0, 80.0), Part::Title(1)));
    assert_eq!(l.desk_part(1000.0, 600.0), Part::Nothing);
    assert_eq!(l.desk_part(5.0, 5.0), Part::Notes);
    assert_eq!(l.desk_part(1270.0, 5.0), Part::Control);
}

#[test]
fn title_bars_have_buttons_in_this_order_and_windows_have_edges() {
    let l = desk();
    let f = l.frame_of(&l.desk.wins[1]);
    for (i, p) in [Part::Close(2), Part::Min(2), Part::Max(2)]
        .into_iter()
        .enumerate()
    {
        let c = l.button_rect(f, i as i32).middle();
        assert_eq!(l.desk_part(c.0, c.1), p);
    }
    let (r, b) = ((f.x + f.w) as f32, (f.y + f.h) as f32);
    assert_eq!(l.desk_part(r, (f.y + 100) as f32), Part::Edge(2, 2));
    assert_eq!(l.desk_part(r, b), Part::Edge(2, 10));
}

#[test]
fn an_app_with_its_own_title_bar_gets_no_second_one() {
    let mut l = empty(&[]);
    let mut w = win(1, 100, 100, true);
    w.bar = false;
    l.desk_windows(vec![w]);
    assert_eq!(l.frame_of(&l.desk.wins[0]), Rect::new(100, 100, 400, 300));
    assert_eq!(l.desk_part(300.0, 110.0), Part::Content(1));
    // It can still be made larger from outside, and moved when it asks for that.
    assert_eq!(l.desk_part(503.0, 250.0), Part::Edge(1, 2));
    l.desk_move(300.0, 110.0);
    l.desk_button(LEFT, true);
    l.desk_carry(1);
    let out = l.desk_move(340.0, 160.0);
    assert_eq!(out, vec![Mouse::Place(1, Rect::new(140, 150, 400, 300))]);
    // The button was let go for us, not for the app.
    assert!(l.desk_button(LEFT, false).is_empty());
}

#[test]
fn dragging_a_title_moves_the_window() {
    let mut l = desk();
    l.desk_move(350.0, 182.0);
    l.desk_button(LEFT, true);
    let out = l.desk_move(450.0, 260.0);
    assert_eq!(out, vec![Mouse::Place(2, Rect::new(400, 278, 400, 300))]);
    l.desk_button(LEFT, false);
    assert_eq!(l.desk_move(1000.0, 600.0), vec![Mouse::Away]);
}

#[test]
fn dragging_a_corner_changes_the_size() {
    let mut l = desk();
    let f = l.frame_of(&l.desk.wins[1]);
    l.desk_move((f.x + f.w) as f32, (f.y + f.h) as f32);
    l.desk_button(LEFT, true);
    let out = l.desk_move((f.x + f.w + 50) as f32, (f.y + f.h + 40) as f32);
    assert_eq!(out, vec![Mouse::Place(2, Rect::new(300, 200, 450, 340))]);
}

#[test]
fn a_window_taken_to_an_edge_gets_half_and_its_size_back_afterwards() {
    let mut l = desk();
    l.desk_move(350.0, 182.0);
    l.desk_button(LEFT, true);
    l.desk_move(0.0, 400.0);
    assert!(l.desk.hint.is_some());
    let out = l.desk_button(LEFT, false);
    let half = Rect::new(0, 32 + 38, 640, 800 - 32 - 60 - 38);
    assert!(out.contains(&Mouse::Tile(2, half)), "{out:?}");
    assert_eq!(rect(&l, 2), half);
    // Taken away from there, it is as large as before, and still under the mouse.
    l.desk_move(320.0, 50.0);
    l.desk_button(LEFT, true);
    l.desk_move(420.0, 250.0);
    let r = rect(&l, 2);
    assert_eq!((r.w, r.h), (400, 300));
    assert!(l.frame_of(l.win(2).unwrap()).has(420.0, 250.0));
}

#[test]
fn two_halves_share_the_edge_between_them() {
    let mut l = desk();
    l.desk_snap(1, ZONES[0][0]);
    l.desk_snap(2, ZONES[0][1]);
    l.desk_orders();
    l.desk_move(641.0, 400.0);
    assert!(matches!(l.desk.hover, Part::Edge(..)), "{:?}", l.desk.hover);
    l.desk_button(LEFT, true);
    l.desk_move(741.0, 400.0);
    l.desk_button(LEFT, false);
    let (a, b) = (rect(&l, 1), rect(&l, 2));
    assert_eq!((a.x, a.w), (0, 740));
    assert_eq!((b.x, b.x + b.w), (740, 1280));
}

#[test]
fn buttons_act_when_let_go_on_them() {
    let mut l = desk();
    let f = l.frame_of(&l.desk.wins[1]);
    let c = l.button_rect(f, 0).middle();
    assert_eq!(click(&mut l, c), vec![Mouse::Close(2)]);
    l.desk_button(LEFT, true);
    l.desk_move(c.0 - 200.0, c.1);
    assert!(l.desk_button(LEFT, false).is_empty());
}

#[test]
fn a_click_in_an_app_goes_to_the_app() {
    let mut l = desk();
    assert_eq!(
        l.desk_move(350.0, 300.0),
        vec![Mouse::Point(2, 350.0, 300.0)]
    );
    let out = l.desk_button(LEFT, true);
    assert_eq!(out.last(), Some(&Mouse::Button(LEFT, true)));
    // What is dragged out of it still belongs to it.
    assert_eq!(
        l.desk_move(1000.0, 600.0),
        vec![Mouse::Point(0, 1000.0, 600.0)]
    );
    assert_eq!(l.desk_button(LEFT, false), vec![Mouse::Button(LEFT, false)]);
    l.desk_move(350.0, 300.0);
    assert_eq!(l.desk_wheel(1.0, 0.0), vec![Mouse::Wheel(1.0, 0.0)]);
    // One behind comes forward first.
    l.desk_move(150.0, 200.0);
    assert_eq!(l.desk_button(LEFT, true)[0], Mouse::Raise(1));
    assert_eq!(l.desk_front(), Some(1));
}

#[test]
fn the_dock_starts_raises_and_puts_away() {
    let mut l = empty(&[]);
    let mut other = win(2, 300, 200, true);
    other.app = "someapp".into();
    l.desk_windows(vec![win(1, 100, 100, false), other]);
    l.desk_orders();
    let at = |l: &Launcher, id: &str| {
        let row = l.dock_row();
        let here = |d: &Dock| matches!(d, Dock::App(a, _) if a == id);
        row.iter()
            .find(|(d, _)| here(d))
            .expect("in the dock")
            .1
            .middle()
    };
    let p = at(&l, "clock");
    assert_eq!(click(&mut l, p), vec![Mouse::Raise(1)]);
    // It is the one in front now: the same click puts it away, and the other one is next.
    let out = click(&mut l, p);
    assert!(out.contains(&Mouse::Min(1)) && out.contains(&Mouse::Raise(2)));
    assert_eq!(l.desk_front(), Some(2));
}

#[test]
fn the_dock_fits_a_small_screen() {
    let mut l = empty(&[]);
    l.resize(800, 480, 0);
    let mut wins = vec![];
    for i in 0..12 {
        let mut w = win(i + 1, 50, 100, i == 11);
        w.app = format!("app{i}");
        wins.push(w);
    }
    l.desk_windows(wins);
    let row = l.dock_row();
    let (first, last) = (row[0].1, row[row.len() - 1].1);
    assert!(first.x >= l.start_rect().w);
    assert!(last.x + last.w <= 800, "{last:?}");
}

#[test]
fn a_dialog_stays_above_the_window_that_asks() {
    let mut l = desk();
    let mut ask = win(3, 200, 150, true);
    (ask.parent, ask.modal) = (1, true);
    let list = vec![win(1, 100, 100, false), win(2, 300, 200, false), ask];
    l.desk_windows(list);
    let order = |l: &Launcher| l.desk.wins.iter().map(|w| w.task).collect::<Vec<_>>();
    assert_eq!(order(&l), [2, 1, 3]);
    l.desk_raise(2);
    assert_eq!((order(&l), l.desk_front()), (vec![1, 3, 2], Some(2)));
    // Whoever wants the window has to answer first.
    l.desk_raise(1);
    assert_eq!((order(&l), l.desk_front()), (vec![2, 1, 3], Some(3)));
}

#[test]
fn our_own_apps_get_windows() {
    let mut l = empty(&[]);
    l.show("files", "");
    l.show("calculator", "");
    let t = run(&mut l, 1.0, 0.3);
    assert_eq!(l.desk.wins.len(), 2);
    assert!(l.window.is_none(), "nothing fills the screen");
    let calc = l.desk_front().unwrap();
    assert!(calc >= OWN);
    // It can be typed into.
    for code in [8, 10] {
        l.hard_key(code, 1);
        l.hard_key(code, 0);
    }
    assert_eq!(l.calc.test_value(), "79");
    // Opening it again only brings it forward.
    l.show("files", "");
    l.show("calculator", "");
    assert_eq!((l.desk.wins.len(), l.desk_front()), (2, Some(calc)));
    // Another size is drawn anew.
    l.desk_max(calc);
    run(&mut l, t, 0.1);
    let o = l.desk.own.iter().find(|o| o.win.task == calc).unwrap();
    assert_eq!((o.pic.w, o.pic.h), (1280, 800 - 32 - 60 - 38));
    // Q together with Ctrl closes it.
    l.hard_key(29, 1);
    l.hard_key(16, 1);
    l.hard_key(16, 0);
    l.hard_key(29, 0);
    assert_eq!(l.desk.wins.len(), 1);
}

#[test]
fn a_field_in_a_window_asks_the_desktop_for_the_keyboard() {
    for (show, up) in [("always", true), ("auto", true), ("never", false)] {
        let mut l = empty(&[("kbdShow", show.into())]);
        l.desk_keyboard(false);
        l.show("notes", "");
        let t = run(&mut l, 1.0, 0.3);
        l.desk.own[0].l.show_keys(Typing::Native);
        let t = run(&mut l, t, 1.0);
        // The window itself has none, but knows that it is typed into.
        let own = &l.desk.own[0].l;
        assert!(own.keys_shown() && own.keys.up.x == 0.0);
        assert_eq!(l.keys.to, Typing::App);
        assert_eq!(l.keys.up.x > 0.0, up, "{show}");
        l.desk.own[0].l.hide_keys(false);
        run(&mut l, t, 1.0);
        assert!(l.keys.to == Typing::Nobody && l.keys.up.x == 0.0);
    }
}

#[test]
fn the_server_hears_when_one_of_ours_is_in_front() {
    let mut l = desk();
    l.show("files", "");
    assert!(l.desk_orders().contains(&Mouse::Blur));
    let gone = |f| vec![win(1, 100, 100, false), win(2, 300, 200, f)];
    l.desk_windows(gone(false));
    assert!(l.desk_orders().is_empty());
    // Closed, the one below is next.
    let files = l.desk_front().unwrap();
    l.desk_close(files);
    assert_eq!(l.desk_orders(), vec![Mouse::Raise(2)]);
}

#[test]
fn keys_go_to_the_app_and_the_shell_keeps_its_own() {
    let mut l = desk();
    l.actions.clear();
    l.hard_key(30, 1);
    assert!(matches!(l.actions[..], [Action::Key(30, 1)]));
    l.actions.clear();
    // With the logo: halves, the desktop, and back.
    l.hard_key(125, 1);
    l.hard_key(105, 1);
    l.hard_key(105, 0);
    assert!(
        l.desk_orders()
            .iter()
            .any(|m| matches!(m, Mouse::Tile(2, _)))
    );
    l.hard_key(32, 1);
    assert_eq!(l.desk_front(), None);
    l.hard_key(32, 0);
    l.hard_key(32, 1);
    assert_eq!(l.desk_front(), Some(2));
    l.hard_key(125, 0);
    assert_eq!(l.desk.panel, Panel::None, "it was not alone");
    assert!(!l.actions.iter().any(|a| matches!(a, Action::Key(_, 1))));
    // Alone, it opens the start menu, and closes it.
    for p in [Panel::Start, Panel::None] {
        l.hard_key(125, 1);
        l.hard_key(125, 0);
        assert_eq!(l.desk.panel, p);
    }
}

#[test]
fn alt_and_tab_choose_a_window() {
    let mut l = desk();
    l.hard_key(56, 1);
    l.hard_key(15, 1);
    l.hard_key(15, 0);
    l.desk_paint(&[], &mut |_, _, _| {});
    assert_eq!(l.desk.panel, Panel::Tasks);
    l.hard_key(56, 0);
    assert_eq!((l.desk.panel, l.desk_front()), (Panel::None, Some(1)));
    // The app hears that Alt is up again, wherever it went down.
    assert!(l.actions.iter().any(|a| matches!(a, Action::Key(56, 0))));
}

#[test]
fn typing_finds_an_app_and_enter_opens_it() {
    let mut l = empty(&[]);
    click(&mut l, (30.0, 770.0));
    assert_eq!(l.desk.panel, Panel::Start);
    // C, A, L, C.
    for code in [46, 30, 38, 46] {
        l.hard_key(code, 1);
        l.hard_key(code, 0);
    }
    assert_eq!(l.desk.panel, Panel::All);
    let open = |t: &panel::Tap| matches!(t, panel::Tap::Open(_));
    assert_eq!(l.desk.view.hits.iter().filter(|h| open(&h.1)).count(), 1);
    l.hard_key(28, 1);
    assert_eq!(l.desk.panel, Panel::None);
    assert_eq!(l.desk.wins[0].app, "calculator");
}

#[test]
fn apps_from_the_menu_get_the_terminals_theme() {
    let mut l = empty(&[]);
    l.apps.insert(
        0,
        crate::apps::App {
            id: crate::apps::terminal::ID.into(),
            name: "Terminal".into(),
            icon: String::new(),
            glyph: String::new(),
            color: None,
            argv: vec!["ara".into()],
            env: vec![],
            ..Default::default()
        },
    );
    l.desk_show(Panel::All);
    let at = tap(&l, |t| {
        *t == panel::Tap::Open(crate::apps::terminal::ID.into())
    });
    click(&mut l, at);
    let launched = l.actions.iter().find_map(|a| match a {
        Action::Launch(a) => Some(a),
        _ => None,
    });
    let a = launched.expect("it was started");
    for key in ["ARARA_CONFIG", "POOPTERM_CONFIG"] {
        assert!(a.env.iter().any(|(k, _)| *k == key), "{key}");
    }
}

#[test]
fn the_right_button_opens_menus_and_beside_them_they_close() {
    let mut l = desk();
    l.desk_move(1000.0, 600.0);
    l.desk_button(RIGHT, true);
    l.desk_button(RIGHT, false);
    assert_eq!(l.desk.panel, Panel::Menu);
    let at = tap(&l, |t| *t == panel::Tap::Layout);
    click(&mut l, at);
    assert!(l.desk_low());
    assert_eq!((l.desk_top(), l.desk.panel), (0, Panel::None));
    // It is kept.
    let kept = |a: &Action| matches!(a, Action::Save(k) if k.contains(&"deskLayout"));
    assert!(l.actions.iter().any(kept));
    l.desk_move(1000.0, 600.0);
    l.desk_button(RIGHT, true);
    l.desk_button(RIGHT, false);
    assert!(
        click(&mut l, (400.0, 300.0)).is_empty(),
        "only the menu closes"
    );
    assert_eq!(l.desk.panel, Panel::None);
}

#[test]
fn apps_are_kept_in_the_dock_and_leave_it() {
    let mut l = empty(&[]);
    let n = l.cfg.list("dock").len();
    for (tap_is, len) in [
        (panel::Tap::Pin("notes".into()), n + 1),
        (panel::Tap::Unpin("notes".into()), n),
    ] {
        let rows = l.dock_rows("notes", None);
        l.desk_menu(rows, 600.0, 700.0);
        let at = tap(&l, |t| *t == tap_is);
        click(&mut l, at);
        assert_eq!(l.cfg.list("dock").len(), len);
    }
}

#[test]
fn resting_on_the_large_button_shows_how_to_divide() {
    let mut l = desk();
    let c = l.button_rect(l.frame_of(&l.desk.wins[1]), 2).middle();
    l.tick(1.0, 0.01);
    l.desk_move(c.0, c.1);
    run(&mut l, 1.0, 0.3);
    assert_eq!(l.desk.panel, Panel::None);
    run(&mut l, 1.3, 0.5);
    assert_eq!(l.desk.panel, Panel::Snap);
    let at = tap(&l, |t| *t == panel::Tap::Snap(2, ZONES[1][0]));
    let out = click(&mut l, at);
    assert!(
        out.iter()
            .any(|m| matches!(m, Mouse::Tile(2, r) if r.w == 845))
    );
}

#[test]
fn a_dock_that_makes_room_comes_back_with_the_mouse() {
    let mut l = empty(&[("dockHides", true.into())]);
    assert_eq!(l.desk_area().h, 800 - 32);
    let t = run(&mut l, 1.0, 0.5);
    assert_eq!(l.dock_y(), 740, "nothing is in the way");
    let mut w = win(1, 0, 70, true);
    (w.rect.w, w.rect.h, w.max) = (1280, 730, true);
    l.desk_windows(vec![w]);
    let t = run(&mut l, t, 1.0);
    assert_eq!(l.dock_y(), 800);
    l.desk_move(600.0, 799.0);
    let t = run(&mut l, t, 1.0);
    assert_eq!(l.dock_y(), 740);
    l.desk_move(600.0, 300.0);
    run(&mut l, t, 1.0);
    assert_eq!(l.dock_y(), 800);
}

#[test]
fn a_film_has_the_whole_screen() {
    let mut l = desk();
    let mut w = win(2, 0, 0, true);
    (w.rect, w.full) = (Rect::new(0, 0, 1280, 800), true);
    l.desk_windows(vec![win(1, 100, 100, false), w]);
    assert_eq!(l.desk_part(600.0, 795.0), Part::Content(2));
    let mut asked = vec![];
    l.desk_paint(&[], &mut |s, r, w| {
        asked.push(w);
        s.fill(r, 0xff12_3456);
    });
    assert_eq!(asked, [Show::Window(2)], "what is below isn't drawn");
    let s = &l.layers[Id::App as usize].s;
    assert!(
        [(0, 0), (1279, 799), (640, 790)]
            .iter()
            .all(|p| s.at(p.0, p.1) == 0xff12_3456)
    );
}

#[test]
fn notifications_and_controls_open_on_their_own_sides() {
    let mut l = desk();
    click(&mut l, (1270.0, 10.0));
    let t = run(&mut l, 1.0, 0.8);
    assert_eq!(l.shade.side, shade::Side::Controls);
    let at = l.scene().iter().find(|p| p.id == Id::Shade).unwrap().to;
    assert!(at.x > 640 && at.y >= 32, "{at:?}");
    assert!(l.mouse_taps());
    l.hard_key(1, 1);
    run(&mut l, t, 0.8);
    assert!(l.scene().iter().all(|p| p.id != Id::Shade));
    click(&mut l, (20.0, 10.0));
    run(&mut l, t + 1.0, 0.8);
    let at = l.scene().iter().find(|p| p.id == Id::Shade).unwrap().to;
    assert!(at.x + at.w < 640, "{at:?}");
}

#[test]
fn a_finger_that_rests_is_the_right_button() {
    let mut l = desk();
    let t = run(&mut l, 1.0, 0.1);
    l.desk_finger(Touch::Down, 0, 1000.0, 600.0);
    run(&mut l, t, 1.0);
    l.desk_finger(Touch::Up, 0, 1000.0, 600.0);
    assert_eq!(l.desk.panel, Panel::Menu);
    // In another app it stays a finger.
    l.desk_shut();
    let out = l.desk_finger(Touch::Down, 0, 350.0, 300.0);
    assert_eq!(out, vec![Mouse::Finger(2, Touch::Down, 0, 350.0, 300.0)]);
}

#[test]
fn a_tap_after_a_pause_is_no_long_press() {
    let mut l = desk();
    let t = run(&mut l, 1.0, 0.1) + 60.0;
    let r = l.dock_row()[0].1;
    let (x, y) = ((r.x + r.w / 2) as f32, (r.y + r.h / 2) as f32);
    l.hand_at(t, false);
    l.desk_finger(Touch::Down, 0, x, y);
    let t = run(&mut l, t, 0.06);
    l.hand_at(t, false);
    l.desk_finger(Touch::Up, 0, x, y);
    assert_eq!(l.desk.panel, Panel::All);
}

#[test]
fn a_mouse_keeps_the_screen_on_and_wakes_it() {
    let mut l = empty(&[("screenTimeout", 15.into())]);
    let mut t = run(&mut l, 1.0, 0.1);
    for i in 0..40 {
        assert!(l.hand_at(t, true));
        l.desk_move(300.0 + i as f32, 300.0);
        t = run(&mut l, t, 1.0);
    }
    assert!(!l.is_dark() && !l.locked());
    while !l.is_dark() {
        t = run(&mut l, t, 0.1);
    }
    // A hand still on it doesn't turn it on again at once, but later it does, and presses nothing.
    assert!(!l.hand_at(t + 0.5, true) && l.is_dark());
    assert!(!l.hand_at(t + 5.0, true) && !l.is_dark());
    assert!(l.hand_at(t + 5.1, true));
}

#[test]
fn glass_shows_the_windows_behind_it() {
    // One window in red over the lower half of the screen, once with the dock over it.
    let red = |s: &mut Surface, r: Rect, what: Show| {
        if matches!(what, Show::Window(_)) {
            s.clear(r, 0xffff_0000);
        }
    };
    let hue = |l: &Launcher, x: i32, y: i32| {
        let p = l.layers[Id::App as usize].s.at(x, y);
        (p >> 16 & 255) as i32 - (p & 255) as i32
    };
    for blur in [true, false] {
        let mut l = empty(&[("blur", blur.into()), ("dockHides", true.into())]);
        l.desk.away.jump(0.0);
        l.desk_paint(&[], &mut |_, _, _| {});
        let (x, y) = (400, l.h - 8);
        let before = hue(&l, x, y);
        let mut w = win(1, 200, 420, true);
        w.rect.h = 380;
        l.desk_windows(vec![w]);
        l.desk_orders();
        l.fly_there(); // at its place at once
        l.desk_paint(&[], &mut { red });
        assert!(
            hue(&l, x, y) > before + 20,
            "blur {blur}: {}",
            hue(&l, x, y)
        );
        assert!((hue(&l, 1000, y) - before).abs() < 20, "far from it");
        // What was painted in parts is as if painted at once.
        l.desk_paint(&[Rect::new(300, 600, 40, 40)], &mut { red });
        let parts = l.layers[Id::App as usize].s.clone();
        l.desk_again();
        l.desk_paint(&[], &mut { red });
        assert!(l.layers[Id::App as usize].s.px == parts.px, "blur {blur}");
        // All apps and the controls lie on it, too.
        l.desk_show(Panel::All);
        let p = l.layers[Id::Sheet as usize].s.at(400, 600);
        assert!((p >> 16 & 255) as i32 - (p & 255) as i32 > 8, "{p:x}");
        l.desk_shut();
        l.desk_windows(vec![]);
        l.desk_orders();
        l.desk_paint(&[], &mut |_, _, _| {});
        assert_eq!(hue(&l, x, y), before);
    }
}

#[test]
fn a_window_that_the_chip_draws_looks_the_same() {
    let show = |s: &mut Surface, r: Rect, what: Show| {
        for y in r.y..r.y + r.h {
            for x in r.x..r.x + r.w {
                if what == Show::Window(2) {
                    s.clear(
                        Rect::new(x, y, 1, 1),
                        0xff00_0000 | (x * 77 + y * 991) as u32 & 0xff_ffff,
                    );
                }
            }
        }
    };
    let mut l = empty(&[("blur", true.into())]);
    // The one in front reaches the dock, and is over the other.
    let mut front = win(2, 300, 300, true);
    front.rect.h = 440;
    l.desk_windows(vec![win(1, 100, 200, false), front]);
    l.desk_orders();
    l.desk_paint(&[], &mut { show });
    let whole = l.layers[Id::App as usize].s.clone();
    let (id, area) = l.desk_live().unwrap();
    assert_eq!((id, area), (2, Rect::new(300, 300, 400, 440)));
    l.desk_leave_out(Some(id));
    l.desk_paint(&[], &mut { show });
    let hole = &l.layers[Id::App as usize].s;
    assert_eq!(hole.at(500, 400), 0);
    let mut both = Surface::new(l.w, l.h);
    show(&mut both, area, Show::Window(id));
    both.draw(hole, hole.bounds(), 0, 0, 1.0);
    let far = |a: u32, b: u32| {
        [0, 8, 16]
            .map(|n| (a >> n & 255).abs_diff(b >> n & 255))
            .into_iter()
            .max()
    };
    let most = whole
        .px
        .iter()
        .zip(&both.px)
        .map(|(a, b)| far(*a, *b))
        .max();
    assert!(most.flatten() <= Some(2), "{most:?}");
    // What it draws costs nothing here, but for the glass of the dock from time to time.
    let high = Rect::new(320, 320, 50, 50);
    let low = Rect::new(320, 700, 50, 40);
    assert!(l.desk_beyond(vec![high], 5.0).is_empty());
    assert_eq!(l.desk_beyond(vec![low], 5.0).len(), 1);
    assert!(l.desk_beyond(vec![low], 5.05).is_empty() && l.desk_wait() < 0.2);
    assert_eq!(l.desk_beyond(vec![], 5.2).len(), 1);
    assert!(l.desk_beyond(vec![], 9.0).is_empty());
    let beside = Rect::new(120, 220, 50, 50);
    assert_eq!(l.desk_beyond(vec![high, beside], 9.0), [beside]);
    // With a panel open its picture is needed again, also in the glass of that.
    l.desk_show(Panel::All);
    assert_eq!(l.desk_live(), None);
    l.desk_leave_out(None);
    l.desk_paint(&[], &mut { show });
    let glass = l.layers[Id::Sheet as usize].s.clone();
    l.desk_shut();
    l.desk_again();
    l.desk_paint(&[], &mut { show });
    l.desk_show(Panel::All);
    // Over the window, away from the bars, which look different with the panel open.
    let again = &l.layers[Id::Sheet as usize].s;
    for (x, y) in [(320, 420), (500, 500), (680, 600), (500, 640)] {
        let (a, b) = (glass.at(x, y), again.at(x, y));
        assert!(far(a, b) <= Some(2), "{x},{y}: {a:x} {b:x}");
    }
    l.desk_shut();
    l.desk_again();
    l.desk_paint(&[], &mut { show });
    assert!(l.layers[Id::App as usize].s.px == whole.px);
}

#[test]
fn it_paints_windows_bars_and_names() {
    let mut l = desk();
    let mut asked = vec![];
    let d = l.desk_paint(&[], &mut |s, r, t| {
        asked.push(t);
        s.fill(r, 0xff12_3456);
    });
    assert_eq!(d, Some(Rect::new(0, 0, 1280, 800)));
    assert_eq!(asked, [Show::Window(1), Show::Window(2)]);
    let s = &l.layers[Id::App as usize].s;
    assert_eq!(s.at(350, 300), 0xff12_3456);
    // Its lower corners are round, so there is something else there.
    assert_ne!(s.at(300, 499), 0xff12_3456);
    assert_eq!(l.desk_paint(&[], &mut |_, _, _| {}), None);
    // What an app draws is all that is drawn then.
    let part = Rect::new(400, 300, 20, 10);
    let mut rects = vec![];
    let d = l.desk_paint(&[part], &mut |_, r, _| rects.push(r));
    assert_eq!((d, rects.last()), (Some(part), Some(&part)));
}

#[test]
fn menus_reach_out_of_their_window() {
    let mut l = desk();
    let mut w = win(2, 300, 200, true);
    w.menus = vec![Rect::new(650, 450, 200, 200)];
    l.desk_windows(vec![win(1, 100, 100, false), w]);
    assert_eq!(l.desk_part(800.0, 600.0), Part::Content(2));
    let mut asked = vec![];
    l.desk_paint(&[], &mut |_, r, w| asked.push((w, r)));
    assert_eq!(
        asked.last(),
        Some(&(Show::Menus(2), Rect::new(650, 450, 200, 200)))
    );
}

/// A tablet, at its home screen.
fn tablet(set: &[(&str, serde_json::Value)]) -> Launcher {
    let mut c = Config::load(std::path::Path::new("/nonexistent"));
    c.all.insert("blur".into(), false.into());
    for (k, v) in set {
        c.all.insert((*k).into(), v.clone());
    }
    Launcher::new(1280, 800, 1.0, c, crate::apps::all(false)).unwrap()
}
fn used(l: &mut Launcher, id: &str) {
    l.recents.list.push((id.into(), Surface::new(1, 1)));
    run(l, 1.0, 0.1);
}

#[test]
fn a_tablets_dock_has_the_apps_that_were_used_last() {
    let mut l = tablet(&[("dock", serde_json::json!(["files", "gallery"]))]);
    for id in ["@files", "@notes", "@prefs", "@calculator", "@clock"] {
        used(&mut l, id);
    }
    // The last first, no more than three, and none that is there already.
    assert_eq!(l.more, ["clock", "calculator", "settings"]);
    let at = l.dock_cell(2).middle();
    assert!(matches!(l.find(at.0, at.1).0, Hit::Drawer(a) if a == "clock"));
    let at = l.dock_cell(0).middle();
    assert!(matches!(l.find(at.0, at.1).0, Hit::Dock(a) if a == "files"));
    let last = l.dock_cell(4);
    assert!(last.x + last.w <= 1280);
    // Windows have a dock of their own, and it isn't changed for good.
    assert_eq!(l.cfg.list("dock").len(), 2);
    l.set_desktop(true);
    assert!(l.dock_more().is_empty());
}

#[test]
fn a_phones_dock_stays_as_it_is() {
    let mut l = tablet(&[]);
    l.resize(400, 800, 0);
    used(&mut l, "@notes");
    assert!(l.more.is_empty());
    let mut l = tablet(&[("dockRecent", false.into())]);
    used(&mut l, "@notes");
    assert!(l.more.is_empty());
}

#[test]
fn each_desktop_has_its_own_windows() {
    let mut l = desk();
    let key = |l: &mut Launcher, code| {
        l.hard_key(code, 1);
        l.hard_key(code, 0);
    };
    let shown = |l: &Launcher| l.desk.wins.iter().map(|w| w.task).collect::<Vec<_>>();
    let dots = l.space_dots();
    assert_eq!((dots.len(), l.space_holds(0)), (4, 2));
    // The dots, and the logo with Ctrl and an arrow.
    click(&mut l, dots[1].middle());
    assert_eq!((l.desk.space, shown(&l)), (1, vec![]));
    assert_eq!(l.desk_part(350.0, 300.0), Part::Nothing);
    // The server says once more who was in front: that is no reason to go back.
    let theirs = vec![win(1, 100, 100, false), win(2, 300, 200, true)];
    l.desk_windows(theirs.clone());
    assert_eq!(l.desk.space, 1);
    l.desk_orders();
    let mut gone = theirs;
    gone[1].front = false;
    l.desk_windows(gone.clone());
    // Something of ours opens here, and is only here.
    l.desk_open("notes", "");
    let own = l.desk_front().unwrap();
    assert_eq!((shown(&l), l.space_holds(1)), (vec![own], 1));
    // The dock knows all of them, and goes where one is.
    let at = |l: &Launcher, t| {
        let list = l.dock_list();
        list.iter()
            .position(|d| matches!(d, Dock::App(_, Some(o)) if *o == t))
    };
    let clock = at(&l, 2).expect("it is in the dock");
    l.dock_press(clock);
    assert_eq!((l.desk.space, l.desk_front()), (0, Some(2)));
    l.hard_key(125, 1);
    l.hard_key(29, 1);
    key(&mut l, 105); // there is none before the first
    assert_eq!(l.desk.space, 0);
    // With Shift the window comes along, and stays in front.
    l.hard_key(42, 1);
    key(&mut l, 106);
    l.hard_key(42, 0);
    assert_eq!((l.desk.space, l.desk_front()), (1, Some(2)));
    assert_eq!((l.space_holds(0), l.space_holds(1)), (1, 2));
    l.hard_key(29, 0);
    l.hard_key(125, 0);
    // An app that comes forward by itself is shown.
    l.desk_orders();
    gone[1].front = true;
    l.desk_windows(gone.clone());
    (gone[0].front, gone[1].front) = (true, false);
    l.desk_windows(gone.clone());
    assert_eq!((l.desk.space, shown(&l)), (0, vec![1]));
    // What a window opens is where that is.
    let mut ask = win(3, 200, 200, false);
    (ask.parent, ask.modal) = (2, true);
    gone.push(ask);
    l.desk_windows(gone);
    assert_eq!(shown(&l), [1]);
    // Fewer desktops: nothing is lost.
    l.cfg.all["deskSpaces"] = 1.into();
    l.desk_merge();
    assert_eq!(l.desk.wins.len(), 4);
    assert!(l.space_dots().is_empty());
}

#[test]
fn all_windows_shows_the_desktops() {
    let mut l = desk();
    l.desk_show(Panel::Tasks);
    run(&mut l, 1.0, 0.5);
    let two = tap(&l, |t| *t == panel::Tap::Space(1));
    click(&mut l, two);
    assert_eq!((l.desk.space, l.desk.panel), (1, Panel::Tasks));
    run(&mut l, 2.0, 0.5);
    let one = tap(&l, |t| *t == panel::Tap::Space(0));
    click(&mut l, one);
    run(&mut l, 3.0, 0.5);
    let w = tap(&l, |t| *t == panel::Tap::Raise(1));
    click(&mut l, w);
    assert_eq!((l.desk_front(), l.desk.panel), (Some(1), Panel::None));
    // The menu of a title sends it away.
    let i = (l.window_rows(1).iter())
        .position(|r| r.2 == panel::Tap::Send(1, 2))
        .unwrap();
    l.desk_menu(l.window_rows(1), 400.0, 300.0);
    assert!(i > 0);
    let at = tap(&l, |t| *t == panel::Tap::Send(1, 2));
    click(&mut l, at);
    assert_eq!((l.space_holds(0), l.space_holds(2)), (1, 1));
}

#[test]
fn the_search_calculates() {
    let mut l = desk();
    l.desk_show(Panel::All);
    for c in "12*3".chars() {
        l.panel_type(Some(c));
    }
    l.panel_enter();
    assert_eq!(
        (l.desk.view.query.as_str(), l.desk.panel),
        ("36", Panel::All)
    );
}

#[test]
fn windows_follow_the_display_size_and_stay_on_the_screen() {
    let mut l = desk();
    l.show("calculator", "");
    let t = run(&mut l, 1.0, 0.3);
    let own = l.desk.own[0].win.task;
    l.desk_windows(vec![win(1, 100, 100, false), win(2, 860, 480, true)]);
    l.desk_orders();
    l.set_scale(1.3);
    l.resize(1280, 800, 0);
    assert_eq!((l.desk.own[0].l.scale(), l.scale()), (1.3, 1.3));
    // A lower resolution: what was at the far corner is still there, whoever it belongs to.
    l.set_scale(1.0);
    l.resize(1024, 768, 0);
    run(&mut l, t, 0.3);
    let area = l.desk_area();
    for w in l.desk.wins.clone() {
        let f = l.frame_of(&w);
        assert_eq!(f.clip(&area), f, "{}", w.title);
    }
    let r = rect(&l, 2);
    assert!(l.desk_orders().contains(&Mouse::Place(2, r)));
    let o = l.desk.own.iter().find(|o| o.win.task == own).unwrap();
    assert_eq!(
        (o.l.w, o.l.h, o.l.scale()),
        (o.win.rect.w, o.win.rect.h, 1.0)
    );
    assert_eq!((o.pic.w, o.pic.h), (o.l.w, o.l.h));
}

// --- windows that move ---

/// Stripes, so that a part of a window can be told from another.
fn stripes(s: &mut Surface, r: Rect, what: Show) {
    if let Show::Window(t) = what {
        for y in r.y..r.y + r.h {
            let c = 0xff00_0000 | t * 0x30_1050 + (y as u32 / 8 % 2) * 0x40_4040;
            s.clear(Rect::new(r.x, y, r.w, 1), c);
        }
    }
}
/// Lets it go on for some frames. How many points were drawn after the first of them.
fn frames(l: &mut Launcher, t: &mut f64, n: usize) -> u64 {
    let mut first = 0;
    for i in 0..n {
        *t += 1.0 / 60.0;
        l.tick(*t, 1.0 / 60.0);
        l.desk_paint(&[], &mut stripes);
        assert!(l.scene().len() <= 3);
        if i == 0 {
            first = l.redraws;
        }
    }
    l.redraws - first
}
/// It ended, nothing is left of it, and the desktop looks as if it had just been drawn.
fn landed(l: &mut Launcher, t: &mut f64) {
    frames(l, t, 60);
    assert!(!l.fly_moves());
    assert_eq!(l.layers[Id::Slip as usize].s.w, 1);
    assert!(l.scene().iter().all(|p| p.id != Id::Slip));
    let there = l.layers[Id::App as usize].s.clone();
    l.desk_again();
    l.desk_paint(&[], &mut stripes);
    assert!(l.layers[Id::App as usize].s.px == there.px);
}
fn slip(l: &mut Launcher) -> Option<Rect> {
    let s = l.scene().into_iter().find(|p| p.id == Id::Slip);
    s.map(|p| p.to)
}

#[test]
fn windows_move_to_their_places() {
    for blur in [false, true] {
        let mut l = empty(&[("blur", blur.into())]);
        let mut t = 0.0;
        frames(&mut l, &mut t, 5);
        let steps: [(&str, fn(&mut Launcher)); 7] = [
            ("opens", |l| {
                l.desk_windows(vec![win(1, 300, 200, true)]);
            }),
            ("another", |l| {
                l.desk_windows(vec![win(1, 300, 200, false), win(2, 500, 250, true)]);
            }),
            ("snaps", |l| l.desk_snap(2, [0.0, 0.0, 0.5, 1.0])),
            ("goes", |l| l.desk_min(2)),
            ("comes back", |l| l.desk_raise(2)),
            ("large", |l| {
                let mut w = l.desk.others.clone();
                let a = l.desk_area();
                (w[1].max, w[1].free) = (true, w[1].rect);
                w[1].rect = Rect::new(a.x, a.y + 38, a.w, a.h - 38);
                l.desk_windows(w);
            }),
            ("closes", |l| {
                let w = l.desk.others[..1].to_vec();
                l.desk_windows(w);
            }),
        ];
        for (what, f) in steps {
            f(&mut l);
            assert!(l.fly_moves(), "{what}");
            let n = frames(&mut l, &mut t, 6);
            assert_eq!(n, 0, "{what}: it only moves");
            let a = slip(&mut l).expect(what);
            frames(&mut l, &mut t, 1);
            assert_ne!(slip(&mut l), Some(a), "{what}");
            assert_eq!(l.desk_live(), None, "{what}: the chip waits");
            landed(&mut l, &mut t);
        }
        assert_eq!(l.desk_live().map(|w| w.0), Some(1));
    }
}

#[test]
fn moving_windows_do_not_wait() {
    let mut l = empty(&[]);
    let mut t = 0.0;
    frames(&mut l, &mut t, 5);
    l.desk_windows(vec![win(1, 300, 200, true)]);
    frames(&mut l, &mut t, 4);
    // Put away while it still comes: from where it is.
    let was = slip(&mut l).unwrap();
    l.desk_min(1);
    frames(&mut l, &mut t, 1);
    let is = slip(&mut l).unwrap();
    assert!((is.w - was.w).abs() < 60, "{was:?} {is:?}");
    landed(&mut l, &mut t);
    // A press finds it at its place. It is never missing.
    l.desk_raise(1);
    frames(&mut l, &mut t, 4);
    l.desk_move(500.0, 182.0);
    l.desk_button(LEFT, true);
    assert_eq!(slip(&mut l).map(|r| r.w), Some(480), "until it is drawn");
    l.desk_move(520.0, 192.0);
    frames(&mut l, &mut t, 1);
    assert!(!l.fly_moves());
    l.desk_button(LEFT, false);
    assert_eq!(rect(&l, 1), Rect::new(320, 210, 400, 300));
    landed(&mut l, &mut t);
    // One that a hand moves or sizes doesn't move by itself, nor does one that takes another size by itself.
    let mut w = l.desk.others.clone();
    w[0].rect.w += 50;
    l.desk_windows(w);
    assert!(!l.fly_moves());
    // Something opens over it.
    l.desk_min(1);
    l.desk_raise(1);
    frames(&mut l, &mut t, 3);
    l.desk_show(Panel::Start);
    frames(&mut l, &mut t, 2);
    assert!(!l.fly_moves());
    l.desk_shut();
    landed(&mut l, &mut t);
    // Another desktop is there at once.
    l.desk_go(1);
    assert!(!l.fly_moves());
    landed(&mut l, &mut t);
}
