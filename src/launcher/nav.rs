// SPDX-License-Identifier: AGPL-3.0-or-later
//! Getting around: by swiping up from the pill, with three buttons on the screen, or with a home button that
//! the device itself has. The keys of a device always work, whatever was chosen for the screen.

use super::*;
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    /// A pill at the bottom, to swipe up from.
    Swipes,
    /// Back, home and recent apps, always there.
    Buttons,
    /// Nothing on the screen: the device has a button.
    Key,
}

/// What a button in the strip does, or a key of the device.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Go {
    Back,
    Home,
    Recents,
}

/// Whether the device has a home button: 0 nobody looked, 1 no, 2 yes.
static KEY: AtomicU8 = AtomicU8::new(0);
/// What was chosen, as far as the device can do it: without a button nobody would find the way home.
fn way(chosen: &str, key: Option<bool>) -> Way {
    match (chosen, key) {
        ("buttons", _) => Way::Buttons,
        ("key", None | Some(true)) | ("auto", Some(true)) => Way::Key,
        _ => Way::Swipes,
    }
}
pub(super) fn way_of(cfg: &crate::config::Settings) -> Way {
    let key = match KEY.load(Ordering::Relaxed) {
        0 => None,
        n => Some(n == 2),
    };
    way(cfg.str("nav"), key)
}
/// How high the strip at the bottom is, in dp.
pub(super) fn strip(cfg: &crate::config::Settings) -> f32 {
    match way_of(cfg) {
        Way::Swipes => 24.0,
        Way::Buttons => 46.0,
        Way::Key => 0.0,
    }
}

/// How long the home button is held for the recent apps, and how quickly pressed again.
const LONG: f64 = 0.5;
const AGAIN: f64 = 0.4;

#[derive(Default)]
pub(super) struct Nav {
    /// The finger on a button, that button, and what was below its light.
    finger: Option<(i32, Go)>,
    lit: Option<(Id, Rect, Surface)>,
    /// The home button: when it went down, and when it was last let go.
    down: Option<f64>,
    up: f64,
}

impl Launcher {
    pub(super) fn way(&self) -> Way {
        way_of(&self.cfg)
    }
    pub(super) fn swipes(&self) -> bool {
        self.way() == Way::Swipes
    }

    /// The devices for input say whether one of them is a home button.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn found_home_button(&mut self, there: bool) {
        let was = self.way();
        KEY.store(1 + there as u8, Ordering::Relaxed);
        if self.way() != was {
            self.reload();
        }
    }

    /// The buttons from left to right.
    fn nav_row(&self) -> [Go; 3] {
        if self.cfg.str("navBack") == "right" {
            [Go::Recents, Go::Home, Go::Back]
        } else {
            [Go::Back, Go::Home, Go::Recents]
        }
    }
    /// The middle of a button.
    fn nav_x(&self, i: usize) -> i32 {
        let step = (self.w * 27 / 100).min(self.px(150.0));
        self.w / 2 + (i as i32 - 1) * step
    }
    /// The button at a place on the screen, while the strip is there.
    pub(super) fn nav_at(&self, x: f32, y: f32) -> Option<Go> {
        let there = self.way() == Way::Buttons
            && y >= (self.h - self.nav()) as f32
            && !self.desk.on
            && !self.locked()
            && self.shade.open.x == 0.0
            && !self.popped().is_some_and(|r| r.has(x, y));
        // The button for the keyboard is in the corner.
        let keys = self.window.is_some() && !self.native_front() && !self.recents.on;
        if !there || keys && x > self.w as f32 - 52.0 * self.k {
            return None;
        }
        let half = (self.nav_x(2) - self.nav_x(1)) as f32 / 2.0;
        let i = (0..3).find(|i| (x - self.nav_x(*i) as f32).abs() <= half)?;
        Some(self.nav_row()[i])
    }

    /// The pill or the buttons, on any layer whose strip begins at `top`.
    pub(super) fn draw_strip(&mut self, on: Id, top: i32, ink: u32) {
        match self.way() {
            Way::Key => {}
            Way::Swipes => self.draw_pill(on, top, ink),
            Way::Buttons => {
                let mid = top + self.nav() / 2;
                let size = self.px(22.0);
                for (i, go) in self.nav_row().into_iter().enumerate() {
                    let g = sign(go, size, ink & 0xff_ffff);
                    let x = self.nav_x(i) - size / 2;
                    let s = &mut self.layers[on as usize].s;
                    s.draw(&g, g.bounds(), x, mid - size / 2, 0.88);
                }
            }
        }
    }

    /// The layer that shows the strip now, and where that begins on it.
    fn strip_on(&self) -> Option<(Id, i32)> {
        let top = self.h - self.nav();
        if self.keys.up.x > 0.0 {
            return Some((Id::Keys, self.keys_height() - self.nav()));
        }
        if self.edit.on {
            Some((Id::Edit, top))
        } else if self.recents.on {
            Some((Id::Cover, top))
        } else if self.window.is_some() {
            self.settled().then_some((Id::App, top))
        } else if self.sheet.x == 0.0 {
            Some((Id::Base, top))
        } else {
            // Below the blurred home screen, or the home screen itself.
            Some(if self.blurs() {
                (Id::Behind, self.h + top)
            } else {
                (Id::Base, top)
            })
        }
    }
    fn nav_light(&mut self, go: Go) {
        let Some((id, top)) = self.strip_on() else {
            return;
        };
        let i = self.nav_row().iter().position(|g| *g == go).unwrap_or(1);
        let (w, h) = (self.px(76.0), self.nav() - self.px(8.0));
        let r = Rect::new(self.nav_x(i) - w / 2, top + self.px(4.0), w, h);
        let light = color(self.theme.text, 0.13);
        if id == Id::Behind {
            self.snap_here();
        }
        let s = &mut self.layers[id as usize].s;
        if r.clip(&s.bounds()) != r {
            return;
        }
        let mut old = Surface::new(r.w, r.h);
        old.draw(s, r, 0, 0, 1.0);
        s.sheen(r, h as f32 / 2.0, light);
        self.nav.lit = Some((id, r, old));
        self.drew(id, r);
    }
    fn nav_dark(&mut self) {
        let Some((id, r, old)) = self.nav.lit.take() else {
            return;
        };
        if id == Id::Behind {
            self.snap_here();
        }
        let s = &mut self.layers[id as usize].s;
        if r.clip(&s.bounds()) == r {
            s.clear(r, 0);
            s.draw(&old, old.bounds(), r.x, r.y, 1.0);
            self.drew(id, r);
        }
    }

    /// A finger on the strip. True when it is for a button, whatever else is there.
    pub(super) fn nav_finger(&mut self, what: Touch, id: i32, x: f32, y: f32) -> bool {
        if what == Touch::Down {
            let Some(go) = self.nav_at(x, y).filter(|_| self.nav.finger.is_none()) else {
                return false;
            };
            self.nav.finger = Some((id, go));
            self.nav_light(go);
            return true;
        }
        let Some((_, go)) = self.nav.finger.filter(|f| f.0 == id) else {
            return false;
        };
        if what == Touch::Move {
            return true;
        }
        self.nav.finger = None;
        self.nav_dark();
        if what == Touch::Up && self.nav_at(x, y) == Some(go) {
            self.go(go);
        }
        true
    }

    /// What the three buttons do, on the screen or below it.
    pub fn go(&mut self, go: Go) {
        if self.lock.menu {
            return self.menu_close();
        }
        if self.locked() {
            return match go {
                Go::Home => self.lock_home(),
                Go::Back => self.lock_back_out(),
                Go::Recents => {}
            };
        }
        match go {
            Go::Back => self.go_back(),
            Go::Home => self.go_home(),
            // Once more: the app before this one.
            Go::Recents if self.recents.on => self.recents_last(),
            Go::Recents => {
                self.edit_gone();
                self.open_recents();
            }
        }
    }

    fn go_home(&mut self) {
        if self.edit.on {
            self.edit_gone();
        }
        if self.window.is_some() && !self.recents.on {
            self.close_shade();
            self.leave_window();
        } else {
            self.home();
        }
    }

    /// One step back from whatever is in front.
    pub(super) fn go_back(&mut self) {
        if self.edit.on {
            return self.edit_back();
        }
        if self.shade.open.to > 0.0 {
            return self.close_shade();
        }
        if self.recents.on {
            return self.close_recents();
        }
        if self.widgets.edit.is_some() {
            return self.cancel_widget_edit();
        }
        if self.over != Over::None {
            return self.close_over();
        }
        if let Some(id) = self.front().map(str::to_owned) {
            return self.app_back(&id);
        }
        if self.keys.to != Typing::Nobody {
            return self.hide_keys(false);
        }
        if self.opened() {
            self.home();
        }
    }
    /// Back within the app in front.
    pub(super) fn app_back(&mut self, id: &str) {
        if id == settings::PANEL {
            self.settings_back();
        } else if id == calculator::ID || id == timepiece::ID {
            self.leave_window()
        } else if id.starts_with('@') {
            self.host_back()
        } else if self.keys.to == Typing::App {
            self.hide_keys(false)
        } else {
            self.actions.push(Action::Back)
        }
    }
    fn close_shade(&mut self) {
        if self.shade.open.to > 0.0 || self.shade.open.x > 0.0 {
            self.shade.open.go(0.0, 0.0);
        }
    }

    /// One of the buttons beside the home button of a device. They do nothing while the screen is off.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    pub fn key_button(&mut self, go: Go, t: f64) {
        self.clock = t;
        if !self.is_dark() {
            self.set_screen(true);
            self.go(go);
        }
    }

    /// The home button of the device. Pressed: home, or the lock screen's way in. Twice, or held: the recent
    /// apps. On a dark screen it only wakes that.
    pub fn home_button(&mut self, down: bool, t: f64) {
        self.clock = t;
        if down {
            if self.is_dark() {
                return self.set_screen(true);
            }
            self.set_screen(true); // it was used just now
            self.nav.down = Some(t);
            return;
        }
        if self.nav.down.take().is_none() {
            return;
        }
        let twice = t - self.nav.up < AGAIN;
        self.nav.up = if twice { -9.0 } else { t };
        if twice && !self.locked() && !self.lock.menu && !self.recents.on {
            self.go(Go::Recents);
        } else {
            self.go(Go::Home);
        }
    }
    /// True while the home button may still turn out to be held.
    pub(super) fn nav_tick(&mut self) -> bool {
        let Some(t) = self.nav.down else {
            return false;
        };
        if self.clock - t < LONG {
            return true;
        }
        self.nav.down = None;
        if !self.locked() && !self.recents.on {
            self.go(Go::Recents);
        }
        false
    }

    /// Without a strip the keyboard comes up from the lower edge, for apps that don't ask for it.
    pub(super) fn pulls_keys(&self, y: f32) -> bool {
        self.way() == Way::Key
            && self.keys.to == Typing::Nobody
            && self.window.is_some()
            && !self.native_front()
            && y >= self.h as f32 - 10.0 * self.k
    }
}

/// The three signs, as thin as the others: an arrow head, a ring and a square with round corners.
fn sign(go: Go, px: i32, rgb: u32) -> Surface {
    let shape = match go {
        Go::Back => r#"<path d="M14.6 5.2L7.6 12L14.6 18.8"/>"#,
        Go::Home => r#"<circle cx="12" cy="12" r="6.9"/>"#,
        Go::Recents => r#"<rect x="5.6" y="5.6" width="12.8" height="12.8" rx="3.4"/>"#,
    };
    let svg = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g fill="none" stroke="#{rgb:06x}" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">{shape}</g></svg>"##
    );
    icons::svg(svg.as_bytes(), px).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_is_left_without_a_way_home() {
        for (chosen, key, is) in [
            ("auto", None, Way::Swipes),
            ("auto", Some(false), Way::Swipes),
            ("auto", Some(true), Way::Key),
            ("key", Some(true), Way::Key),
            ("key", Some(false), Way::Swipes),
            ("swipes", Some(true), Way::Swipes),
            ("buttons", Some(true), Way::Buttons),
            ("nonsense", Some(false), Way::Swipes),
        ] {
            assert_eq!(way(chosen, key), is, "{chosen} {key:?}");
        }
    }

    #[test]
    fn the_three_signs_differ_and_fill_their_place() {
        let all = [Go::Back, Go::Home, Go::Recents].map(|g| sign(g, 48, 0xffffff));
        for s in &all {
            assert_eq!((s.w, s.h), (48, 48));
            let n = s.px.iter().filter(|p| **p >> 24 > 128).count();
            assert!((60..700).contains(&n), "{n}");
        }
        assert!(all[0].px != all[1].px && all[1].px != all[2].px);
    }
}
