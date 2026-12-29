// SPDX-License-Identifier: AGPL-3.0-or-later
//! The two other ways to all apps: a library that sorts them by itself, and pages that hold every one of them.

use super::*;

/// How one gets to all apps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Way {
    List,
    Library,
    /// They are all on the home screen, and a swipe up searches.
    Home,
}

/// One card of the library.
#[derive(Clone, Debug)]
pub(super) struct Shelf {
    /// That of the folder it is, or its own.
    pub id: String,
    pub name: String,
    pub apps: Vec<String>,
}

/// How the ids of shelves start that aren't folders.
pub(super) const SHELF: &str = "shelf-";

/// How many of its apps a shelf shows large, and how many small ones in the place of the last.
const LARGE: usize = 3;

impl Launcher {
    pub(super) fn way_to_apps(&self) -> Way {
        match self.cfg.str("appList") {
            _ if self.pane || self.desk.on => Way::List,
            "library" => Way::Library,
            "home" => Way::Home,
            _ => Way::List,
        }
    }
    /// The library is shown, not what a search found.
    pub(super) fn in_library(&self) -> bool {
        self.way_to_apps() == Way::Library && self.query.is_empty()
    }

    // --- every app on the home screen --------------------------------------

    /// Before the pages are laid out: with this setting every app has a place on them, and without it the home screen
    /// is as it was before.
    pub(super) fn settle_home_apps(&mut self) {
        if self.pane || self.desk.on {
            return;
        }
        let full = self.way_to_apps() == Way::Home;
        let mut changed = self.cfg.on("homeFull") != full;
        if changed {
            crate::config::other_home(&mut self.cfg, full);
            self.faces.retain(|id, _| !id.starts_with("folder-"));
        }
        if full {
            let mut there = self.dock();
            for id in self.cfg.list("home") {
                there.extend(self.cfg.folder(&id).map(|f| f.1).unwrap_or_default());
                there.push(id);
            }
            there.extend(self.cfg.list("hidden"));
            // One that is being carried has its place already.
            there.extend(self.carried.clone());
            let new: Vec<String> = (self.apps.iter().map(|a| &a.id))
                .filter(|id| !there.contains(id))
                .cloned()
                .collect();
            changed |= !new.is_empty();
            new.iter().for_each(|id| self.cfg.add_home(id));
        }
        if changed {
            self.actions.push(Action::Save(vec![
                "home",
                "homeAt",
                "folders",
                "homeFull",
                "homeOther",
            ]));
        }
    }

    // --- the library -------------------------------------------------------

    /// Sorts the apps that aren't hidden: your own folders first, then what they say they are for.
    pub(super) fn sort_library(&mut self, hidden: &[String]) {
        self.shelves.clear();
        if !self.in_library() {
            return;
        }
        let mut inside: Vec<String> = vec![];
        for (id, name, apps) in crate::config::groups(&self.cfg) {
            let apps: Vec<_> = apps.into_iter().filter(|a| self.app(a).is_some()).collect();
            if !apps.is_empty() {
                inside.extend(apps.iter().cloned());
                self.shelves.push(Shelf { id, name, apps });
            }
        }
        for (i, name) in crate::apps::SHELVES.iter().enumerate() {
            let apps: Vec<_> = (self.apps.iter())
                .filter(|a| a.shelf == i && !hidden.contains(&a.id) && !inside.contains(&a.id))
                .map(|a| a.id.clone())
                .collect();
            if !apps.is_empty() {
                self.shelves.push(Shelf {
                    id: format!("{SHELF}{i}"),
                    name: (*name).into(),
                    apps,
                });
            }
        }
    }

    /// Side by side, and the sizes of a card without its name, and of the room for that.
    fn shelf_grid(&self) -> (i32, i32, i32, i32) {
        let gap = self.px(14.0);
        let room = self.w - 2 * self.d.margin - 2 * self.px(6.0);
        let cols = (room / (2 * self.d.icon + self.px(64.0))).clamp(2, 6);
        let w = (room - (cols - 1) * gap) / cols;
        (cols, w, 2 * self.shelf_step() + self.px(8.0), self.px(34.0))
    }
    fn shelf_step(&self) -> i32 {
        self.d.icon + self.px(14.0)
    }
    /// The card of a shelf, in the layer of the app list.
    pub(super) fn shelf_card(&self, i: usize) -> Rect {
        let (cols, w, h, name) = self.shelf_grid();
        let i = i as i32;
        Rect::new(
            self.d.margin + self.px(6.0) + i % cols * (w + self.px(14.0)),
            self.d.head + self.px(4.0) + i / cols * (h + name),
            w,
            h,
        )
    }
    /// One of the four places on a card. The icon is as far below its top as in the list.
    fn shelf_slot(&self, card: Rect, n: usize) -> Rect {
        let (w, h) = (card.w / 2, self.shelf_step());
        let n = n as i32;
        Rect::new(card.x + n % 2 * w, card.y + n / 2 * h, w, h)
    }
    pub(super) fn library_end(&self) -> i32 {
        let (cols, _, h, name) = self.shelf_grid();
        self.d.head + (self.shelves.len() as i32 + cols - 1) / cols * (h + name)
    }

    /// Which app, or which shelf, is at this place of the layer.
    pub(super) fn library_hit(&self, x: f32, y: f32) -> (Hit, Rect) {
        for (i, s) in self.shelves.iter().enumerate() {
            let card = self.shelf_card(i);
            // Its name opens it too.
            let all = Rect::new(card.x, card.y, card.w, card.h + self.px(30.0));
            if !all.has(x, y) {
                continue;
            }
            let large = if s.apps.len() > LARGE + 1 {
                LARGE
            } else {
                s.apps.len()
            };
            for (n, id) in s.apps.iter().take(large).enumerate() {
                let r = self.shelf_slot(card, n);
                if r.has(x, y) {
                    return (Hit::Drawer(id.clone()), r);
                }
            }
            return (Hit::Shelf(i), all);
        }
        (Hit::Nothing, Rect::default())
    }

    pub(super) fn draw_library(&mut self) {
        let ink = 0xff00_0000 | self.theme.text;
        let icon = self.d.icon;
        for i in 0..self.shelves.len() {
            let (card, shelf) = (self.shelf_card(i), self.shelves[i].clone());
            let radius = [round::by(26.0 * self.k); 4];
            let s = &mut self.layers[Id::Sheet as usize].s;
            if self.cfg.on("blur") {
                steel::frost(s, card, radius, &self.theme, self.k);
            } else {
                steel::plate(s, card, radius, self.theme.plate, &self.theme, self.k);
            }
            let more = shelf.apps.len() > LARGE + 1;
            for (n, id) in shelf.apps.iter().take(LARGE + 1).enumerate() {
                let r = self.shelf_slot(card, n);
                let (x, y) = (r.x + (r.w - icon) / 2, r.y + self.px(10.0));
                if !more || n < LARGE {
                    let f = self.face(id);
                    let s = &mut self.layers[Id::Sheet as usize].s;
                    s.draw(&f, f.bounds(), x, y, 1.0);
                    continue;
                }
                let small = icon * 45 / 100;
                for (m, id) in shelf.apps.iter().skip(LARGE).take(4).enumerate() {
                    let f = self.face(id).resized(small, small);
                    let m = m as i32;
                    let at = (x + m % 2 * (icon - small), y + m / 2 * (icon - small));
                    let s = &mut self.layers[Id::Sheet as usize].s;
                    s.draw(&f, f.bounds(), at.0, at.1, 1.0);
                }
            }
            let l = (self.text).line(&shelf.name, 13.0 * self.k, Weight::Medium, card.w as f32);
            let x = card.x as f32 + (card.w as f32 - l.width) / 2.0;
            let y = (card.y + card.h + self.px(19.0)) as f32;
            let s = &mut self.layers[Id::Sheet as usize].s;
            self.text.draw(s, &l, x, y, ink);
        }
    }
}
