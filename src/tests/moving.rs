// SPDX-License-Identifier: AGPL-3.0-or-later
//! What moves by itself: that it begins, ends, gives way to a finger, draws little, and leaves what would be there
//! without it.
use super::*;

/// With PSHELL_FRAMES=DIR, keeps a picture to look at.
fn frame(a: &mut Hand, name: &str) -> Surface {
    let s = picture(a);
    if let Some(d) = std::env::var_os("PSHELL_FRAMES") {
        let f = Path::new(&d).join(format!("{name}.png"));
        s.save(f.to_str().unwrap()).unwrap();
    }
    s
}
/// Nothing moves any more: the main loop can sleep.
fn rests(a: &mut Hand) -> bool {
    a.t += 1.0 / 60.0;
    !a.l.tick(a.t, 1.0 / 60.0)
}
fn ids(a: &mut Hand) -> Vec<Id> {
    a.l.scene().iter().map(|p| p.id).collect()
}

/// How fast things move is the same for the whole program, so this runs in one of its own.
#[test]
fn nothing_moves_at_speed_zero() {
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "launcher::tests::moving::at_speed_zero"])
        .args(["--ignored", "--test-threads=1"])
        .env("PSHELL_STILL", "1")
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
}
#[test]
#[ignore = "run by nothing_moves_at_speed_zero"]
fn at_speed_zero() {
    if std::env::var_os("PSHELL_STILL").is_none() {
        return;
    }
    let still = ("animScale", serde_json::json!(0.0));
    card_at_once(&still);
    tiles_at_once(&still);
    icons_at_once(&still);
    notes_at_once(&still);
    windows_at_once(&still);
}

// --- the card of a tile that is held ---

fn nets(n: usize) -> News {
    use crate::services::wifi::{Kind, Net};
    let one = |i: usize| Net {
        raw: format!("Garden {i}").into_bytes(),
        kind: Kind::Psk,
        strength: 80,
        active: i == 0,
        known: false,
        path: format!("/{i}"),
    };
    News::Nets((0..n).map(one).collect())
}
fn shade_open(w: i32, h: i32, set: &[(&str, serde_json::Value)]) -> Hand {
    let mut a = launcher(w, h, 0, set);
    a.l.set_system(System {
        wifi: Some(true),
        bluetooth: Some(true),
        airplane: Some(false),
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
fn hold(a: &mut Hand, i: shade::Item) {
    let (x, y) = in_shade(a, i).unwrap();
    a.down(x, y);
    while a.l.shade.quick.is_none() {
        a.wait(1.01 / 60.0);
    }
    a.up(x, y);
}
/// What is there looks as if it had just been drawn.
fn as_drawn(a: &mut Hand) {
    let there = picture(a);
    a.l.draw_shade();
    same(&there, &picture(a));
}

#[test]
fn a_held_tile_becomes_a_card_and_goes_back() {
    for blur in [false, true] {
        let mut a = shade_open(412, 892, &[("blur", blur.into())]);
        let before = frame(&mut a, "card-0");
        hold(&mut a, shade::Item::Wifi);
        let put = |a: &mut Hand| *a.l.scene().iter().rfind(|p| p.id == Id::Slip).unwrap();
        a.wait(0.04);
        let (n, first) = (a.l.redraws, put(&mut a).to);
        frame(&mut a, "card-1");
        a.wait(0.05);
        let next = put(&mut a).to;
        frame(&mut a, "card-2");
        assert!(next.w > first.w && next.h > first.h, "{first:?} {next:?}");
        // Only moved: the few points of the dark behind it are all that is drawn.
        assert!(a.l.redraws - n < 64 * 10, "{}", a.l.redraws - n);
        a.wait(1.0);
        assert!(rests(&mut a) && a.l.shade.slip.is_none());
        assert!(!ids(&mut a).contains(&Id::Slip));
        as_drawn(&mut a);

        // More rows come out from behind the foot of the card.
        a.l.radio_news(nets(5));
        a.wait(0.05);
        let n = a.l.redraws;
        let parts = ids(&mut a);
        assert_eq!(parts, [Id::Shade, Id::Slip, Id::Slip]);
        let low = put(&mut a).to;
        frame(&mut a, "card-3");
        a.wait(0.05);
        assert!(put(&mut a).to.y > low.y);
        assert_eq!(a.l.redraws, n);
        a.wait(1.0);
        assert!(rests(&mut a));
        frame(&mut a, "card-4");
        as_drawn(&mut a);

        // Beside it: it goes back into its tile, and nothing of it stays.
        a.tap(206.0, 886.0);
        assert!(a.l.shade.quick.is_none());
        a.wait(0.05);
        let (n, first) = (a.l.redraws, put(&mut a).to);
        frame(&mut a, "card-5");
        a.wait(0.04);
        assert!(put(&mut a).to.w < first.w && a.l.redraws - n < 64 * 10);
        frame(&mut a, "card-6");
        a.wait(1.0);
        assert!(rests(&mut a) && a.l.shade.slip.is_none());
        assert!(a.l.layers[Id::Slip as usize].s.w <= 1);
        same(&before, &frame(&mut a, "card-7"));
    }
}

#[test]
fn a_finger_does_not_wait_for_the_card() {
    let mut a = shade_open(412, 892, &[("blur", true.into())]);
    let before = picture(&mut a);
    hold(&mut a, shade::Item::Wifi);
    a.l.radio_news(nets(3));
    a.wait(0.03);
    // On its way in, "Done" can be pressed already.
    let (x, y) = in_shade(&a, shade::Item::QuickShut).unwrap();
    a.tap(x, y);
    assert!(a.l.shade.quick.is_none());
    // And on its way out, what is below it.
    a.wait(0.03);
    assert!(a.l.shade.slip.is_some());
    let (x, y) = in_shade(&a, shade::Item::Bluetooth).unwrap();
    a.tap(x, y);
    assert_eq!(a.l.system.bluetooth, Some(false));
    a.tap(x, y);
    a.wait(1.0);
    same(&before, &picture(&mut a));
    // The shade closes with the card on its way: both are gone.
    hold(&mut a, shade::Item::Wifi);
    a.wait(0.03);
    a.pull((200.0, 700.0), (200.0, 100.0));
    a.wait(1.0);
    assert!(rests(&mut a) && a.l.shade.open.x == 0.0);
    assert!(a.l.shade.slip.is_none() && a.l.shade.quick.is_none());
}

fn card_at_once(still: &(&str, serde_json::Value)) {
    let mut a = shade_open(412, 892, &[still.clone()]);
    hold(&mut a, shade::Item::Wifi);
    assert!(a.l.shade.slip.is_none());
    a.l.radio_news(nets(5));
    assert!(a.l.shade.slip.is_none());
    a.tap(206.0, 886.0);
    assert!(a.l.shade.slip.is_none() && a.l.shade.quick.is_none());
}

// --- tiles ---

fn spot(a: &Hand, i: shade::Item) -> Rect {
    a.l.shade.hits.iter().find(|h| h.1 == i).unwrap().0
}
fn there(s: &Surface, r: Rect) -> Surface {
    let mut p = Surface::new(r.w, r.h);
    p.draw(s, r, 0, 0, 1.0);
    p
}

#[test]
fn tiles_give_way_and_fade() {
    for (w, h) in [(412, 892), (1280, 800)] {
        for i in [shade::Item::Wifi, shade::Item::Airplane] {
            let mut a = shade_open(w, h, &[]);
            let (r, (x, y)) = (spot(&a, i), in_shade(&a, i).unwrap());
            let look = |a: &Hand| there(&a.l.layers[Id::Shade as usize].s, r);
            let off = look(&a);
            let n = a.l.redraws;
            a.down(x, y);
            a.wait(0.04);
            let first = look(&a);
            a.wait(0.2);
            let held = look(&a);
            assert!(first != off && held != off);
            // It holds still under the finger, until that means something else.
            let m = a.l.redraws;
            a.wait(0.05);
            assert_eq!(a.l.redraws, m);
            a.up(x, y);
            let name = |n| format!("tile-{w}-{i:?}-{n}");
            // The whole of it is drawn once, for the state; after that only the tile.
            let m = a.l.redraws;
            a.wait(0.05);
            let half = look(&a);
            frame(&mut a, &name(1));
            a.wait(0.6);
            frame(&mut a, &name(2));
            let all = (r.w * r.h) as u64;
            assert!(a.l.redraws - m <= 60 * all, "{}", (a.l.redraws - m) / all);
            assert!(m - n <= 30 * all + 2 * (w * h) as u64);
            assert!(rests(&mut a) && a.l.shade.give.is_empty());
            let on = look(&a);
            assert!(half != off && half != on && on != off);
            as_drawn(&mut a);
        }
    }
}

#[test]
fn tiles_do_not_wait() {
    let mut a = shade_open(412, 892, &[]);
    let before = picture(&mut a);
    let (x, y) = in_shade(&a, shade::Item::Airplane).unwrap();
    // Twice at once: every press counts.
    for on in [true, false, true, false] {
        a.tap(x, y);
        assert_eq!(a.l.system.airplane, Some(on));
        a.wait(0.03);
    }
    // Another one while the first still fades.
    let (x, y) = in_shade(&a, shade::Item::Wifi).unwrap();
    a.tap(x, y);
    a.wait(0.03);
    // The services answer in the middle of it.
    let mut s = a.l.system.clone();
    (s.wifi, s.network) = (Some(true), "Garden".into());
    a.l.set_system(s.clone());
    a.wait(0.03);
    s.network.clear();
    a.l.set_system(s);
    a.wait(1.0);
    assert!(rests(&mut a));
    same(&before, &picture(&mut a));
    // Pulled away with a finger on one, and closed while one fades.
    a.down(x, y);
    a.wait(0.05);
    a.to((x, y), (x, y - 60.0), 0.05);
    assert!(a.l.shade.give.is_empty());
    a.to((x, y - 60.0), (x, y), 0.2);
    a.up(x, y);
    a.wait(1.0);
    a.l.shade.open.jump(1.0);
    a.wait(0.1);
    as_drawn(&mut a);
    a.tap(x, y);
    a.l.shade.open.go(0.0, 0.0);
    a.wait(1.0);
    assert!(rests(&mut a) && a.l.shade.give.is_empty());
}

fn tiles_at_once(still: &(&str, serde_json::Value)) {
    let mut a = shade_open(412, 892, &[still.clone()]);
    let (x, y) = in_shade(&a, shade::Item::Airplane).unwrap();
    a.tap(x, y);
    assert!(a.l.shade.give.is_empty() && a.l.system.airplane == Some(true));
    as_drawn(&mut a);
}

// --- icons ---

fn sheet_at(a: &Hand, id: &str) -> (f32, f32) {
    let i = a.l.listed.iter().position(|i| a.l.apps[*i].id == id);
    let r = a.l.slot(i.unwrap());
    (r.middle().0, r.middle().1 - a.l.roll.x)
}

#[test]
fn an_icon_gives_way_under_a_finger() {
    for list in [false, true] {
        let mut a = launcher(412, 892, 30, &[]);
        if list {
            a.swipe((200.0, 500.0), (200.0, 100.0));
        }
        a.wait(1.0);
        let still = picture(&mut a);
        let (x, y) = if list {
            sheet_at(&a, "x3")
        } else {
            a.icon("clock")
        };
        let n = a.l.redraws;
        a.down(x, y);
        let mut looks = vec![picture(&mut a)];
        for _ in 0..12 {
            a.wait(1.01 / 60.0);
            let s = frame(&mut a, "icon-press");
            if looks.last() != Some(&s) {
                looks.push(s);
            }
        }
        assert!((3..=12).contains(&looks.len()), "{}", looks.len());
        let icon = (a.l.d.icon * a.l.d.icon) as u64;
        assert!(a.l.redraws - n <= 14 * icon, "{}", (a.l.redraws - n) / icon);
        // It is as it was the moment the finger wants something else.
        a.to((x, y), (x - 40.0, y), 0.05);
        assert!(a.l.lit.is_none());
        a.l.touch(Touch::Cancel, x, y, a.t);
        a.wait(1.0);
        assert!(rests(&mut a));
        same(&still, &picture(&mut a));
    }
}

/// What the home screen would be if it were drawn anew.
fn anew(a: &mut Hand) {
    let there = picture(a);
    a.l.draw_base();
    a.l.draw_pages();
    same(&there, &picture(a));
}

#[test]
fn icons_come_and_go_in_their_place() {
    let set = [(
        "home",
        serde_json::json!(["clock", "calculator", "files", "notes"]),
    )];
    for early in [false, true] {
        let mut a = launcher(412, 892, 0, &set);
        a.wait(1.0);
        // From the menu, which goes back into the icon meanwhile.
        let (x, y) = a.icon("files");
        a.down(x, y);
        a.wait(0.6);
        a.up(x, y);
        a.wait(0.3);
        a.l.run(Do::Remove("files".into()));
        a.wait(0.05);
        assert!(a.l.gaps_move());
        let cell = a.l.d.pages.w * a.l.d.pages.h / 8;
        let n = a.l.redraws;
        frame(&mut a, "icon-goes-1");
        a.wait(0.05);
        frame(&mut a, "icon-goes-2");
        assert!(a.l.redraws - n < 40 * cell as u64);
        if early {
            // Another finger: it is gone at once.
            a.down(400.0, 300.0);
            assert!(!a.l.gaps_move());
            a.up(400.0, 300.0);
        }
        a.wait(1.0);
        assert!(rests(&mut a) && !a.l.gaps_move());
        anew(&mut a);
        a.l.run(Do::AddHome("files".into()));
        a.wait(0.05);
        assert!(a.l.gaps_move());
        frame(&mut a, "icon-comes-1");
        a.wait(1.0);
        assert!(rests(&mut a) && !a.l.gaps_move());
        anew(&mut a);
    }
}

#[test]
fn the_dock_closes_its_gap() {
    for (w, h) in [(412, 892), (1280, 800)] {
        for early in [false, true] {
            let mut a = launcher(w, h, 0, &[]);
            a.wait(1.0);
            let id = a.l.dock()[1].clone();
            a.l.run(Do::OutOfDock(id.clone()));
            a.wait(0.04);
            assert!(a.l.gaps_move());
            frame(&mut a, &format!("dock-{w}-1"));
            let n = a.l.redraws;
            a.wait(0.05);
            frame(&mut a, &format!("dock-{w}-2"));
            let strip = (w * (a.l.d.icon + 8)) as u64;
            assert!(a.l.redraws - n <= 4 * strip);
            if early {
                a.down(w as f32 - 2.0, 200.0);
                assert!(!a.l.gaps_move());
                a.up(w as f32 - 2.0, 200.0);
            }
            a.wait(1.0);
            assert!(rests(&mut a) && !a.l.gaps_move());
            anew(&mut a);
            a.l.run(Do::ToDock(id));
            a.wait(0.06);
            assert!(a.l.gaps_move());
            frame(&mut a, &format!("dock-{w}-3"));
            // The app list comes up over it, and shows the home screen as it is then.
            if early {
                a.l.sheet.go(h as f32, 0.0);
                a.wait(0.05);
                assert!(!a.l.gaps_move());
                a.l.sheet.go(0.0, 0.0);
            }
            a.wait(1.5);
            assert!(rests(&mut a) && !a.l.gaps_move());
            anew(&mut a);
        }
    }
}

#[test]
fn the_app_list_closes_its_gap() {
    for blur in [false, true] {
        for early in [false, true] {
            let mut a = launcher(412, 892, 60, &[("blur", blur.into())]);
            a.swipe((200.0, 500.0), (200.0, 100.0));
            a.wait(1.0);
            let id = a.l.apps[a.l.listed[9]].id.clone();
            a.l.run(Do::Hide(id));
            // The list itself is drawn in the first frame.
            a.wait(0.02);
            assert!(a.l.gaps_move());
            // Never more than two of its rows in a frame.
            let row = (412 * a.l.d.cell) as u64;
            for i in 0..10 {
                let n = a.l.redraws;
                a.wait(1.01 / 60.0);
                let drawn = a.l.redraws - n;
                assert!(drawn <= 2 * row, "frame {i}: {drawn} of {row}");
                frame(&mut a, &format!("list-{i}"));
            }
            assert!(a.l.gaps_move());
            if early {
                a.down(200.0, 600.0);
                assert!(!a.l.gaps_move());
                a.up(410.0, 600.0);
                a.l.window = None;
                a.l.actions();
            }
            a.wait(1.5);
            if !early {
                assert!(rests(&mut a) && !a.l.gaps_move());
                let there = picture(&mut a);
                a.l.draw_sheet();
                a.l.square = false;
                a.l.corners(true);
                same(&there, &picture(&mut a));
            }
        }
    }
}

fn icons_at_once(still: &(&str, serde_json::Value)) {
    let mut a = launcher(412, 892, 30, &[still.clone()]);
    a.wait(0.5);
    let (x, y) = a.icon("clock");
    a.down(x, y);
    assert!(a.l.lit.is_some() && !a.l.sunk.moving());
    a.up(x + 1.0, y);
    a.l.window = None;
    a.wait(0.5);
    a.l.run(Do::OutOfDock(a.l.dock()[1].clone()));
    assert!(!a.l.gaps_move());
    a.l.run(Do::Remove("clock".into()));
    assert!(!a.l.gaps_move());
    a.wait(0.1);
    anew(&mut a);
    a.l.run(Do::AllApps);
    a.wait(0.1);
    a.l.run(Do::Hide("x3".into()));
    assert!(!a.l.gaps_move());
}

// --- notifications ---

fn note(id: u32) -> Note {
    Note {
        id,
        app: "Mail".into(),
        from: String::new(),
        title: format!("Message {id}"),
        body: "There is something new".into(),
        opens: false,
        urgent: false,
    }
}
fn slips(a: &Hand) -> bool {
    a.l.shade.slip.is_some()
}
/// Where the notifications that move are now.
fn cards_y(a: &mut Hand) -> Option<i32> {
    let p = a.l.scene().into_iter().find(|p| p.id == Id::Slip)?;
    Some(p.to.y - p.from.y)
}

#[test]
fn notifications_make_room_and_close_up() {
    for blur in [false, true] {
        let mut a = shade_open(412, 892, &[("blur", blur.into())]);
        let step = a.l.note_step();
        for i in 1..12 {
            // More than there is room for.
            a.l.note(note(i));
            assert!(slips(&a), "{i}");
            let n = a.l.redraws;
            let mut last = i32::MIN;
            for f in 0..5 {
                a.wait(1.01 / 60.0);
                let y = cards_y(&mut a).unwrap();
                assert!(y > last);
                last = y;
                if i == 3 || i == 11 {
                    frame(&mut a, &format!("note-in-{i}-{f}"));
                }
            }
            assert_eq!(a.l.redraws, n, "only moved");
            assert_eq!(ids(&mut a), [Id::Shade, Id::Slip]);
            a.wait(1.0);
            assert!(!slips(&a) && rests(&mut a));
            as_drawn(&mut a);
        }
        // One in the middle, by its program.
        a.l.note_gone(10);
        let n = a.l.redraws;
        a.wait(0.05);
        let y = cards_y(&mut a).unwrap();
        frame(&mut a, "note-up");
        assert_eq!(a.l.redraws, n);
        let to = spot(&a, shade::Item::Note(9)).y;
        assert!(y > to && y < to + step);
        a.wait(1.0);
        assert!(!slips(&a) && rests(&mut a));
        as_drawn(&mut a);
        // One that is not to be seen.
        a.l.note_gone(1);
        assert!(!slips(&a));
        // All of them.
        let (x, y) = in_shade(&a, shade::Item::Clear).unwrap();
        a.tap(x, y);
        assert!(slips(&a) && a.l.shade.notes.is_empty());
        let n = a.l.redraws;
        a.wait(0.08);
        frame(&mut a, "note-clear");
        assert!(slips(&a));
        a.wait(1.0);
        assert_eq!(a.l.redraws, n, "nothing is left to draw");
        assert!(!slips(&a) && rests(&mut a));
        as_drawn(&mut a);
        // The only one, by its program.
        a.l.note(note(20));
        a.wait(1.0);
        a.l.note_gone(20);
        assert!(slips(&a));
        a.wait(1.0);
        assert!(!slips(&a) && rests(&mut a));
        as_drawn(&mut a);
    }
}

#[test]
fn notifications_do_not_wait() {
    let mut a = shade_open(412, 892, &[]);
    a.l.note(note(1));
    a.wait(0.05);
    // Another one meanwhile: from where they are.
    let was = cards_y(&mut a).unwrap();
    a.l.note(note(2));
    let step = a.l.note_step();
    assert_eq!(cards_y(&mut a).unwrap(), was - step);
    // What else changes is drawn, and they go on.
    a.wait(0.03);
    let was = cards_y(&mut a);
    a.l.draw_shade();
    assert_eq!(cards_y(&mut a), was);
    // A finger finds them where they belong.
    let (x, y) = in_shade(&a, shade::Item::Note(1)).unwrap();
    a.down(x, y);
    assert!(!slips(&a));
    // One that comes while a finger is there is there at once.
    a.l.note(note(3));
    assert!(!slips(&a));
    a.l.touch(Touch::Cancel, x, y, a.t);
    a.wait(0.5);
    as_drawn(&mut a);
    // A new text for one that is there moves nothing.
    a.l.note(Note {
        body: "Other".into(),
        ..note(3)
    });
    assert!(!slips(&a));
    // The shade is closed meanwhile.
    a.l.note(note(4));
    a.wait(0.05);
    a.l.shade.open.go(0.0, 0.0);
    a.wait(0.05);
    assert!(!slips(&a));
    a.wait(1.0);
    assert!(rests(&mut a));
    // With the shade closed nothing moves there.
    a.l.note(note(5));
    assert!(!slips(&a));
}

fn notes_at_once(still: &(&str, serde_json::Value)) {
    let mut a = shade_open(412, 892, &[still.clone()]);
    for i in 1..4 {
        a.l.note(note(i));
        assert!(!slips(&a));
    }
    a.l.note_gone(2);
    assert!(!slips(&a));
    let (x, y) = in_shade(&a, shade::Item::Clear).unwrap();
    a.tap(x, y);
    assert!(!slips(&a));
    as_drawn(&mut a);
}

// --- windows of the desktop ---

#[test]
fn our_own_windows_move_too() {
    let mut a = launcher(1280, 800, 0, &[]);
    a.l.set_desktop(true);
    a.wait(1.0);
    let steps: [(&str, fn(&mut Launcher, u32)); 7] = [
        ("open", |l, _| l.show("calculator", "")),
        ("max", Launcher::desk_max),
        ("back", Launcher::desk_max),
        ("snap", |l, t| l.desk_snap(t, [0.5, 0.0, 0.5, 1.0])),
        ("min", Launcher::desk_min),
        ("raise", Launcher::desk_raise),
        ("close", Launcher::desk_close),
    ];
    for (what, f) in steps {
        let t = a.l.desk.wins.first().map_or(0, |w| w.task);
        f(&mut a.l, t);
        for i in 0..3 {
            a.wait(2.01 / 60.0);
            assert!(a.l.fly_moves(), "{what}");
            frame(&mut a, &format!("win-{what}-{i}"));
        }
        a.wait(1.0);
        assert!(!a.l.fly_moves() && rests(&mut a), "{what}");
        let there = picture(&mut a);
        a.l.desk_again();
        a.wait(0.05);
        same(&there, &picture(&mut a));
    }
}

fn windows_at_once(still: &(&str, serde_json::Value)) {
    let mut a = launcher(1280, 800, 0, &[still.clone()]);
    a.l.set_desktop(true);
    a.wait(0.1);
    a.l.show("calculator", "");
    assert!(!a.l.fly_moves());
    let t = a.l.desk.wins[0].task;
    for f in [
        Launcher::desk_max,
        Launcher::desk_min,
        Launcher::desk_raise,
        Launcher::desk_close,
    ] {
        f(&mut a.l, t);
        assert!(!a.l.fly_moves());
        a.wait(0.05);
    }
}
