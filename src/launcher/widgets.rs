// SPDX-License-Identifier: AGPL-3.0-or-later
//! Home widgets share the icon grid and are painted into the cached pages.

use super::shade::solid;
use super::*;
use crate::native::{Pic, agenda, notes, pictures, storage, tasks, weather};
use chrono::{Datelike, NaiveDate, NaiveDateTime, TimeDelta, Timelike};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};

const LIMIT: usize = 30;
/// Nearly empty, or nearly full.
const RED: u32 = 0xe5534b;
/// Where the events of the agenda begin, and how high each is.
const AGENDA: (f32, f32) = (44.0, 28.0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Kind {
    Clock,
    Agenda,
    Battery,
    /// What is playing.
    Music,
    Weather,
    /// What is to do.
    Tasks,
    /// A clock with hands.
    Dial,
    /// The whole month.
    Month,
    /// One of the user's pictures, another every hour.
    Photo,
    /// The first of the notes.
    Note,
    /// How full the storage and the memory are.
    System,
}

const KINDS: [Kind; 11] = [
    Kind::Clock,
    Kind::Dial,
    Kind::Weather,
    Kind::Agenda,
    Kind::Month,
    Kind::Tasks,
    Kind::Music,
    Kind::Photo,
    Kind::Note,
    Kind::Battery,
    Kind::System,
];

/// All there are, by key and name, as they are offered.
pub fn gallery() -> impl Iterator<Item = (&'static str, &'static str)> {
    KINDS.iter().map(|k| (k.key(), k.title()))
}

impl Kind {
    fn key(self) -> &'static str {
        match self {
            Self::Clock => "clock",
            Self::Agenda => "agenda",
            Self::Battery => "battery",
            Self::Music => "music",
            Self::Weather => "weather",
            Self::Tasks => "tasks",
            Self::Dial => "dial",
            Self::Month => "month",
            Self::Photo => "photo",
            Self::Note => "note",
            Self::System => "system",
        }
    }

    pub(super) fn named(key: &str) -> Option<Kind> {
        KINDS.into_iter().find(|k| k.key() == key)
    }
    fn title(self) -> &'static str {
        match self {
            Self::Clock => "Clock",
            Self::Agenda => "Agenda",
            Self::Battery => "Battery",
            Self::Music => "Now playing",
            Self::Weather => "Weather",
            Self::Tasks => "Tasks",
            Self::Dial => "Dial clock",
            Self::Month => "Month",
            Self::Photo => "Photos",
            Self::Note => "Note",
            Self::System => "Storage and memory",
        }
    }

    /// These look best as high as they are wide.
    pub(super) fn square(self) -> bool {
        matches!(self, Self::Dial | Self::Month | Self::Photo | Self::Note)
    }

    /// How many places it takes at first.
    fn size(self) -> (usize, usize) {
        match self {
            Self::Clock | Self::Battery => (2, 1),
            Self::Agenda | Self::Tasks | Self::Month => (3, 2),
            Self::Weather | Self::System => (3, 1),
            Self::Music => (4, 1),
            Self::Dial | Self::Photo | Self::Note => (2, 2),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Tile {
    pub kind: Kind,
    pub place: Place,
    pub width: usize,
    pub height: usize,
}

impl Tile {
    pub(super) fn covers(self, p: Place) -> bool {
        p.page == self.place.page
            && (self.place.column..self.place.column + self.width).contains(&p.column)
            && (self.place.row..self.place.row + self.height).contains(&p.row)
    }

    fn overlaps(self, other: Self) -> bool {
        let (a, b) = (self.place, other.place);
        a.page == b.page
            && a.column < b.column + other.width
            && b.column < a.column + self.width
            && a.row < b.row + other.height
            && b.row < a.row + self.height
    }

    fn read(v: &Value) -> Option<Self> {
        let n = |key: &str| usize::try_from(v[key].as_u64()?).ok();
        Some(Self {
            kind: KINDS
                .into_iter()
                .find(|k| Some(k.key()) == v["kind"].as_str())?,
            place: Place {
                page: n("page")?.min(LIMIT - 1),
                column: n("column")?.min(15),
                row: n("row")?.min(15),
            },
            width: n("width")?.clamp(2, 15),
            height: n("height")?.clamp(1, 15),
        })
    }

    fn saved(self) -> Value {
        json!({
            "kind": self.kind.key(),
            "page": self.place.page,
            "column": self.place.column,
            "row": self.place.row,
            "width": self.width,
            "height": self.height
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum EditKind {
    Move,
    Resize,
}

#[derive(Clone, Copy)]
pub(super) struct Edit {
    index: usize,
    kind: EditKind,
    start: Tile,
    target: Option<Tile>,
    /// For dragging a widget from an interior cell without jumping its corner.
    offset: (usize, usize),
    down: bool,
}

#[derive(Default)]
pub(super) struct Widgets {
    preferred: Vec<Tile>,
    pub(super) layout: Vec<Tile>,
    pub(super) edit: Option<Edit>,
    minute: Option<NaiveDateTime>,
    modified: Option<std::time::SystemTime>,
    events: Vec<agenda::Event>,
    upcoming: Vec<(NaiveDate, agenda::Event)>,
    weather: Option<weather::Glance>,
    /// What is left to do, the first first.
    tasks: Vec<tasks::Task>,
    note: Option<String>,
    /// Used and all of the storage, and of the memory.
    room: [Option<(u64, u64)>; 2],
    /// Of which hour the picture is, the picture, and where the next one comes from.
    hour: Option<NaiveDateTime>,
    photo: Option<(PathBuf, Pic)>,
    finds: Option<Receiver<Option<(PathBuf, Surface)>>>,
    /// They are being chosen from: all of them have to know what they show.
    pub(super) gallery: bool,
    /// How far the line of the song was drawn, for each widget of the layout.
    sung: Vec<(usize, i32)>,
}

/// Keep the preferred grid positions unchanged when a different grid is in use.
fn fit(mut tile: Tile, cols: usize, rows: usize, used: &[Tile]) -> Option<Tile> {
    tile.width = tile.width.min(cols);
    tile.height = tile.height.min(rows);
    let (last_col, last_row) = (cols - tile.width, rows - tile.height);
    tile.place.column = tile.place.column.min(last_col);
    tile.place.row = tile.place.row.min(last_row);
    if !used.iter().any(|w| tile.overlaps(*w)) {
        return Some(tile);
    }
    for page in (tile.place.page..LIMIT).chain(0..tile.place.page) {
        for row in 0..=last_row {
            for column in 0..=last_col {
                tile.place = Place { page, column, row };
                if !used.iter().any(|w| tile.overlaps(*w)) {
                    return Some(tile);
                }
            }
        }
    }
    None
}

impl Launcher {
    pub(super) fn arrange_widgets(&mut self) {
        let (cols, rows) = (self.d.cols as usize, self.d.rows as usize);
        self.widgets.preferred = self.cfg.all["widgets"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Tile::read)
            .take(LIMIT)
            .collect();
        self.widgets.layout.clear();
        for &tile in &self.widgets.preferred {
            let tile = fit(tile, cols, rows, &self.widgets.layout)
                .expect("one widget always fits on an empty page");
            self.widgets.layout.push(tile);
        }
    }

    pub(super) fn widget_occupied(&self, place: Place) -> bool {
        self.widgets.layout.iter().any(|w| w.covers(place))
    }

    pub fn widget_picker(&mut self) {
        self.widgets.gallery = true;
        self.signs.clear();
        self.show("prefs", "Widgets");
    }

    /// Each as it would be on the home screen, smaller.
    pub(super) fn draw_gallery(&mut self) {
        self.refresh_widgets();
        let (w, h) = (self.px(172.0), self.px(112.0));
        let (cw, ch) = (self.px(76.0), self.px(80.0));
        for kind in KINDS {
            let (cols, rows) = kind.size();
            let (fw, fh) = (cols as i32 * cw, rows as i32 * ch);
            let face = self.widget_face(kind, fw, fh);
            let by = (self.px(124.0) as f32 / fw as f32).min(self.px(94.0) as f32 / fh as f32);
            let small = face.resized((fw as f32 * by) as i32, (fh as f32 * by) as i32);
            let mut s = Surface::new(w, h);
            let all = s.bounds();
            s.clear(all, solid(self.theme.container_high));
            s.draw(
                &small,
                small.bounds(),
                (w - small.w) / 2,
                (h - small.h) / 2,
                1.0,
            );
            let pic = Pic(std::sync::Arc::new(s));
            self.signs.insert(format!("widget {}", kind.key()), pic);
        }
    }

    pub(super) fn widget_menu(&mut self, index: usize, at: Rect) {
        self.menu(
            vec![
                ("Move", "edit", Do::EditWidget(index, EditKind::Move)),
                ("Resize", "edit", Do::EditWidget(index, EditKind::Resize)),
                ("Remove widget", "close", Do::RemoveWidget(index)),
            ],
            at,
        );
    }

    pub(super) fn add_widget(&mut self, kind: Kind) {
        if self.widgets.preferred.len() >= LIMIT {
            return;
        }
        let (width, height) = kind.size();
        let mut occupied = self.widgets.layout.clone();
        occupied.extend(self.placed.iter().map(|(_, place)| Tile {
            kind,
            place: *place,
            width: 1,
            height: 1,
        }));
        let Some(tile) = fit(
            Tile {
                kind,
                place: Place {
                    page: self.page_now(),
                    column: 0,
                    row: 0,
                },
                width,
                height,
            },
            self.d.cols as usize,
            self.d.rows as usize,
            &occupied,
        ) else {
            return;
        };
        self.widgets.preferred.push(Tile {
            width,
            height,
            ..tile
        });
        self.save_widgets(tile.place.page);
    }

    pub(super) fn remove_widget(&mut self, index: usize) {
        self.widgets.preferred.remove(index);
        self.save_widgets(self.page_now());
    }

    fn save_widgets(&mut self, page: usize) {
        self.cfg.all.insert(
            "widgets".into(),
            self.widgets
                .preferred
                .iter()
                .copied()
                .map(Tile::saved)
                .collect(),
        );
        self.arrange();
        self.page
            .jump(page.min(self.pages - 1) as f32 * self.w as f32);
        self.refresh_widgets();
        self.draw_pages();
        self.draw_dots();
        self.actions.push(Action::Save(vec!["widgets"]));
    }

    pub(super) fn edit_widget(&mut self, index: usize, kind: EditKind, offset: (usize, usize)) {
        self.close_over();
        let start = self.widgets.layout[index];
        self.widgets.edit = Some(Edit {
            index,
            kind,
            start,
            target: None,
            offset,
            down: false,
        });
        self.edge = self.clock;
        self.page.jump(start.place.page as f32 * self.w as f32);
        self.draw_pages();
    }

    pub(super) fn cancel_widget_edit(&mut self) {
        if self.widgets.edit.take().is_some() {
            let to = self.page_now().min(self.pages - 1);
            self.page.jump(to as f32 * self.w as f32);
            self.draw_pages();
            self.draw_dots();
        }
    }

    fn widget_target(&self, edit: Edit, point: Place) -> Option<Tile> {
        let mut tile = edit.start;
        match edit.kind {
            EditKind::Move => {
                let (cols, rows) = (self.d.cols as usize, self.d.rows as usize);
                tile.place = Place {
                    page: point.page,
                    column: point
                        .column
                        .saturating_sub(edit.offset.0)
                        .min(cols - tile.width),
                    row: point
                        .row
                        .saturating_sub(edit.offset.1)
                        .min(rows - tile.height),
                };
            }
            EditKind::Resize
                if point.column >= tile.place.column && point.row >= tile.place.row =>
            {
                tile.width = (point.column - tile.place.column + 1).max(2);
                tile.height = point.row - tile.place.row + 1;
            }
            EditKind::Resize => return None,
        }
        (!self.placed.iter().any(|(_, p)| tile.covers(*p))
            && !self
                .widgets
                .layout
                .iter()
                .enumerate()
                .any(|(i, other)| i != edit.index && tile.overlaps(*other)))
        .then_some(tile)
    }

    pub(super) fn touch_widget_edit(&mut self, what: Touch, x: f32, y: f32) {
        let Some(edit) = self.widgets.edit else {
            return;
        };
        let point = self.widget_place_at(x, y);
        let target = point.and_then(|p| self.widget_target(edit, p));
        self.last = (x, y);
        self.widgets.edit.as_mut().unwrap().down = matches!(what, Touch::Down | Touch::Move);
        let edge = self.px(32.0) as f32;
        if what == Touch::Down || (x >= edge && x < self.w as f32 - edge) {
            self.edge = self.clock;
        }
        match what {
            Touch::Cancel => self.cancel_widget_edit(),
            Touch::Up if point.is_none() => self.cancel_widget_edit(),
            Touch::Up if target.is_some() => {
                let tile = target.unwrap();
                self.widgets.edit = None;
                self.grip = Grip::None;
                let original = &mut self.widgets.preferred[edit.index];
                if edit.kind == EditKind::Move {
                    original.place = tile.place;
                } else {
                    original.place = tile.place;
                    (original.width, original.height) = (tile.width, tile.height);
                }
                self.save_widgets(tile.place.page);
            }
            _ if edit.target != target => {
                self.widgets.edit.as_mut().unwrap().target = target;
                self.draw_pages();
            }
            _ => {}
        }
    }

    pub(super) fn widget_extra_page(&self) -> bool {
        self.pages < LIMIT && self.widgets.edit.is_some_and(|e| e.kind == EditKind::Move)
    }

    pub(super) fn widget_turn_page(&mut self, now: f64) {
        if !self
            .widgets
            .edit
            .is_some_and(|e| e.kind == EditKind::Move && e.down)
            || now - self.edge < 0.6
        {
            return;
        }
        let edge = self.px(32.0) as f32;
        let to = if self.last.0 < edge {
            self.page_now().saturating_sub(1)
        } else if self.last.0 >= self.w as f32 - edge {
            (self.page_now() + 1).min(self.total() - 1)
        } else {
            return;
        };
        if to != self.page_now() {
            self.edge = now;
            self.page.jump(to as f32 * self.w as f32);
            self.widgets.edit.as_mut().unwrap().target = None;
            self.draw_pages();
            self.draw_dots();
        }
    }

    pub(super) fn widget_place_at(&self, x: f32, y: f32) -> Option<Place> {
        let page = self.page_now();
        for row in 0..self.d.rows as usize {
            for column in 0..self.d.cols as usize {
                let place = Place { page, column, row };
                let cell = self.cell(place);
                if Rect::new(cell.x, self.d.pages.y + cell.y, cell.w + 1, cell.h + 1).has(x, y) {
                    return Some(place);
                }
            }
        }
        None
    }

    fn tile_rect(&self, tile: Tile) -> Rect {
        let a = self.cell(tile.place);
        let b = self.cell(Place {
            column: tile.place.column + tile.width - 1,
            row: tile.place.row + tile.height - 1,
            ..tile.place
        });
        let pad = self.px(3.0).min(a.h / 4);
        Rect::new(
            a.x + pad,
            a.y + pad,
            b.x + b.w - a.x - 2 * pad,
            b.y + b.h - a.y - 2 * pad,
        )
    }

    pub(super) fn widget_hit(&self, x: f32, y: f32) -> Option<(usize, Rect)> {
        self.widgets
            .layout
            .iter()
            .enumerate()
            .find_map(|(i, &tile)| {
                if tile.place.page != self.page_now() {
                    return None;
                }
                let mut r = self.tile_rect(tile);
                r.y += self.d.pages.y;
                r.has(x, y).then_some((i, r))
            })
    }

    /// Paints the pages again if there is such a widget.
    pub(super) fn widgets_show(&mut self, kind: Kind) {
        if self.desk.on {
            if self.desk_cards().iter().any(|c| c.0 == kind) {
                self.desk_again();
            }
        } else if self.widgets.layout.iter().any(|w| w.kind == kind) {
            self.draw_pages();
        }
    }

    fn agenda_rows(&self, r: Rect) -> usize {
        ((r.h as f32 / self.k - AGENDA.0 - 4.0) / AGENDA.1).clamp(0.0, 6.0) as usize
    }

    /// Which event or task of the list is at this height.
    fn row_at(&self, at: Rect, y: f32) -> Option<usize> {
        let row = ((y - at.y as f32) / self.k - AGENDA.0) / AGENDA.1;
        (usize::try_from(row.floor() as i32).ok()).filter(|i| *i < self.agenda_rows(at))
    }

    /// Whether what is playing has room for more than one line.
    fn music_tall(&self, r: Rect) -> bool {
        r.h >= self.px(118.0)
    }
    /// Where the song's line is, when there is room for one.
    fn music_line(&self, r: Rect) -> Option<Rect> {
        let m = self.px(16.0);
        (self.music_tall(r) && r.w >= self.px(200.0)).then(|| {
            Rect::new(
                r.x + m,
                r.y + r.h - self.px(76.0),
                r.w - 2 * m,
                self.px(24.0),
            )
        })
    }

    /// The three buttons of what is playing, as many as there is room for.
    pub(super) fn music_buttons(&self, r: Rect) -> Vec<(Rect, &'static str)> {
        if self.music_tall(r) {
            let d = self.px(42.0);
            let y = r.y + r.h - d - self.px(10.0);
            let step = (r.w / 3).min(self.px(72.0));
            let at = |(i, w): (i32, &'static str)| {
                let x = r.x + r.w / 2 + (i - 1) * step - d / 2;
                (Rect::new(x, y, d, d), w)
            };
            let all = [(0, "Previous"), (1, "PlayPause"), (2, "Next")];
            return all.into_iter().map(at).collect();
        }
        let d = self.px(42.0).min(r.h - self.px(8.0));
        let all = ["Previous", "PlayPause", "Next"];
        let some = match r.w {
            w if w >= self.px(290.0) => &all[..],
            w if w >= self.px(220.0) => &all[1..],
            _ => &all[1..2],
        };
        let from = r.x + r.w - self.px(12.0) - d * some.len() as i32;
        let at = |(i, w): (usize, &&'static str)| {
            (
                Rect::new(from + i as i32 * d, r.y + (r.h - d) / 2, d, d),
                *w,
            )
        };
        some.iter().enumerate().map(at).collect()
    }

    pub(super) fn open_widget(&mut self, index: usize, at: Rect, y: f32) {
        self.open_kind(self.widgets.layout[index].kind, at, y);
    }
    pub(super) fn open_kind(&mut self, kind: Kind, at: Rect, y: f32) {
        match kind {
            Kind::Clock | Kind::Dial => self.launch_from("clock", at),
            Kind::Month => self.launch_from("calendar", at),
            Kind::Note => self.open_with("notes", at, "first"),
            Kind::System => self.settings_shortcut("Storage"),
            Kind::Photo => match self.widgets.photo.as_ref().map(|p| p.0.clone()) {
                Some(p) => self.open_with("gallery", at, &p.to_string_lossy()),
                None => self.launch_from("gallery", at),
            },
            Kind::Battery => self.settings_shortcut("About"),
            Kind::Weather => self.launch_from("weather", at),
            Kind::Tasks => {
                // The ring before a task ticks it off, the rest opens the list.
                let ring = self.down.0 < at.x as f32 + 40.0 * self.k;
                match (self.row_at(at, y).filter(|_| ring)).and_then(|i| self.widgets.tasks.get(i))
                {
                    Some(task) => {
                        if let Err(e) = tasks::tick(self.cfg.dir(), task) {
                            eprintln!("tasks: {e}");
                        }
                        self.refresh_widgets();
                        self.widgets_show(Kind::Tasks);
                    }
                    None => self.launch_from("tasks", at),
                }
            }
            Kind::Music => {
                let x = self.down.0;
                let hit = self.music_buttons(at).into_iter().find(|b| b.0.has(x, y));
                let line = self.music_line(at).filter(|l| l.has(x, y));
                if let (Some(l), Some(m)) = (line, &mut self.pop.media)
                    && m.len > 0.0
                {
                    m.pos = ((x - l.x as f32) / l.w as f32).clamp(0.0, 1.0) as f64 * m.len;
                    self.pop.told = self.clock;
                    self.actions.push(Action::Seek(m.pos));
                    return self.widgets_show(Kind::Music);
                }
                match hit.filter(|_| self.pop.media.is_some()) {
                    Some((_, what)) => self.actions.push(Action::Play(what)),
                    None => self.launch_from("music", at),
                }
            }
            Kind::Agenda => {
                let what = (self.row_at(at, y))
                    .and_then(|i| self.widgets.upcoming.get(i))
                    .map(|(date, e)| format!("{date}:{}", e.id))
                    .unwrap_or_else(|| agenda::now().date().to_string());
                self.open_with("calendar", at, &what);
            }
        }
    }

    pub(super) fn refresh_widgets(&mut self) -> bool {
        // Those that show: of the home screen, or the cards of the desktop.
        let kinds: Vec<Kind> = if self.widgets.gallery {
            KINDS.into()
        } else if self.desk.on {
            self.desk_cards().iter().map(|c| c.0).collect()
        } else {
            self.widgets.layout.iter().map(|w| w.kind).collect()
        };
        if kinds.is_empty() {
            return false;
        }
        let now = agenda::now()
            .with_second(0)
            .unwrap()
            .with_nanosecond(0)
            .unwrap();
        let minute_changed = self.widgets.minute.replace(now) != Some(now);
        let has = |k| kinds.contains(&k);
        let mut changed = minute_changed && (has(Kind::Clock) || has(Kind::Dial));
        if has(Kind::Note) {
            let now = notes::first(self.cfg.dir());
            changed |= self.widgets.note != now;
            self.widgets.note = now;
        }
        if has(Kind::System) && (minute_changed || self.widgets.room[0].is_none()) {
            let disk = storage::space(&storage::home()).filter(|d| d.1 > 0);
            let now = [
                disk.map(|(free, all)| (all.saturating_sub(free), all)),
                crate::services::usage::memory_now(),
            ];
            // A few bytes more or less can't be seen.
            let part = |r: Option<(u64, u64)>| r.map(|(a, b)| a * 100 / b);
            changed |= now.map(part) != self.widgets.room.map(part);
            self.widgets.room = now;
        }
        if has(Kind::Photo) {
            changed |= self.find_photo(now);
        }
        if kinds.contains(&Kind::Weather) {
            weather::freshen(self.cfg.dir());
            let now = weather::glance(self.cfg.dir());
            changed |= self.widgets.weather != now;
            self.widgets.weather = now;
        }
        if kinds.contains(&Kind::Tasks) {
            let now = tasks::left(self.cfg.dir()).unwrap_or_default();
            // "Today" is another day after midnight.
            changed |= self.widgets.tasks != now || minute_changed && !now.is_empty();
            self.widgets.tasks = now;
        }
        if has(Kind::Agenda) || has(Kind::Month) {
            let path = self.cfg.dir().join("apps/calendar.json");
            let modified = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
            let updated = self.widgets.modified != modified;
            if updated {
                self.widgets.modified = modified;
                self.widgets.events = std::fs::read_to_string(path)
                    .ok()
                    .and_then(|text| agenda::read(&text))
                    .unwrap_or_default();
            }
            changed |= updated && has(Kind::Month);
            if updated || minute_changed {
                let upcoming: Vec<_> = agenda::between(
                    &self.widgets.events,
                    now.date(),
                    now.date() + TimeDelta::days(14),
                )
                .into_iter()
                .filter(|(date, event)| {
                    *date != now.date() || event.time.is_none_or(|t| t >= now.time())
                })
                .take(6)
                .collect();
                changed |= self.widgets.upcoming != upcoming;
                self.widgets.upcoming = upcoming;
            }
        }
        // The month has another day after midnight.
        changed || minute_changed && has(Kind::Month) && now.hour() == 0 && now.minute() == 0
    }

    /// Another picture every hour, looked for on a thread. True once it is there.
    fn find_photo(&mut self, now: NaiveDateTime) -> bool {
        if let Some(found) = self.widgets.finds.as_ref().and_then(|f| f.try_recv().ok()) {
            self.widgets.finds = None;
            if found.is_some() {
                self.widgets.photo = found.map(|(p, s)| (p, Pic(std::sync::Arc::new(s))));
                return true;
            }
        }
        let hour = now.with_minute(0);
        if self.widgets.finds.is_some() || self.widgets.hour == hour {
            return false;
        }
        self.widgets.hour = hour;
        let (send, finds) = channel();
        self.widgets.finds = Some(finds);
        let most = (self.px(320.0) as u32).min(900);
        let turn = now.and_utc().timestamp() / 3600;
        std::thread::spawn(move || {
            let mut all = storage::pictures(&storage::home());
            // What the screen looked like is no memory.
            all.retain(|e| !e.path.components().any(|c| c.as_os_str() == "Screenshots"));
            let n = all.len();
            // One after the other in leaps, and the next one if it can't be opened.
            let from = (turn as usize).wrapping_mul(7919);
            let found = (0..n.min(5)).find_map(|i| {
                let p = &all[from.wrapping_add(i) % n].path;
                Some((p.clone(), pictures::fitting(p, 2 * most, most)?))
            });
            let _ = send.send(found);
        });
        false
    }

    /// The line of the song goes on. Only that widget is painted again, and only when it can be seen.
    pub(super) fn widget_song_goes(&mut self) {
        let hidden = self.pane || self.desk.on || self.lock.on || self.window.is_some();
        let plays = self.pop.media.as_ref().is_some_and(|m| m.playing);
        if hidden || !plays || self.opened() || self.widgets.edit.is_some() {
            return;
        }
        let page = self.page_now();
        for (i, was) in self.widgets.sung.clone() {
            let Some(&tile) = self.widgets.layout.get(i) else {
                continue;
            };
            let mut r = self.tile_rect(tile);
            if tile.place.page != page || page < self.first || self.song_lit(r) == Some(was) {
                continue;
            }
            r.x += (page - self.first) as i32 * self.w;
            self.unflatten();
            self.behind_ok = false;
            self.layers[Id::Pages as usize].s.clear(r, 0);
            self.paint_widget(Id::Pages, tile.kind, r, None);
            self.drew(Id::Pages, r);
            self.sung(i, r);
        }
    }
    #[cfg(test)]
    pub(super) fn music_line_of(&self, r: Rect) -> Option<Rect> {
        self.music_line(r)
    }
    #[cfg(test)]
    pub(super) fn widgets_tasks(&self) -> Vec<&str> {
        self.widgets.tasks.iter().map(|t| t.text.as_str()).collect()
    }
    /// How many pixels of the line in a widget at this place are lit.
    fn song_lit(&self, r: Rect) -> Option<i32> {
        let line = self.music_line(r)?;
        Some(locker::line_lit(line, self.song_part()?, self.k))
    }
    fn sung(&mut self, i: usize, r: Rect) {
        self.widgets.sung.retain(|s| s.0 != i);
        if let Some(lit) = self.song_lit(r) {
            self.widgets.sung.push((i, lit));
        }
    }

    pub(super) fn paint_widgets(&mut self, layer: Id, page: usize, x: i32, y: i32) -> Vec<Rect> {
        let mut areas = vec![];
        for (index, tile) in self.widgets.layout.clone().into_iter().enumerate() {
            if tile.place.page != page {
                continue;
            }
            let mut r = self.tile_rect(tile);
            r.x += x;
            r.y += y;
            let editing = self.widgets.edit.filter(|e| e.index == index);
            self.paint_widget(layer, tile.kind, r, editing.map(|e| e.kind));
            if tile.kind == Kind::Music {
                self.sung(index, r);
            }
            areas.push(r);
        }
        if let Some(tile) = self.widgets.edit.and_then(|edit| edit.target)
            && tile.place.page == page
        {
            let mut r = self.tile_rect(tile);
            r.x += x;
            r.y += y;
            self.layers[layer as usize].s.round(
                r,
                round::by(self.px(24.0) as f32),
                color(self.theme.primary, 0.30),
            );
            areas.push(r);
        }
        areas
    }

    pub(super) fn paint_widget(&mut self, layer: Id, kind: Kind, r: Rect, edit: Option<EditKind>) {
        if r.w < 1 || r.h < self.px(18.0) {
            return;
        }
        let (k, t) = (self.k, self.theme.clone());
        let all = Rect::new(0, 0, r.w, r.h);
        let s = if let Some(kind) = edit {
            let mut s = Surface::new(r.w, r.h);
            let radius = round::by(24.0 * k).min(r.h as f32 / 2.0);
            steel::lit(&mut s, all, [radius; 4], &t, k);
            let (title, hint) = match kind {
                EditKind::Move => ("Move widget", "Drag or tap a free cell"),
                EditKind::Resize => ("Resize widget", "Drag or tap a new corner"),
            };
            let max = r.w as f32 - 32.0 * k;
            let y = r.h as f32 / 2.0;
            let l = self.text.line(title, 15.0 * k, Weight::Strong, max);
            self.text
                .draw(&mut s, &l, 16.0 * k, y - 2.0 * k, solid(t.on_primary));
            let l = self.text.line(hint, 12.5 * k, Weight::Regular, max);
            self.text.draw(
                &mut s,
                &l,
                16.0 * k,
                y + 15.0 * k,
                color(t.on_primary, 0.75),
            );
            s
        } else {
            self.widget_face(kind, r.w, r.h)
        };
        self.layers[layer as usize].s.draw(&s, all, r.x, r.y, 1.0);
    }

    /// One by itself, because a layer has nothing below it yet.
    fn widget_face(&mut self, kind: Kind, w: i32, h: i32) -> Surface {
        let mut s = Surface::new(w, h);
        let radius = round::by(24.0 * self.k).min(h as f32 / 2.0);
        let all = s.bounds();
        steel::glass(&mut s, all, [radius; 4], &self.theme, self.k);
        match kind {
            Kind::Clock => self.paint_clock(&mut s),
            Kind::Agenda => self.paint_agenda(&mut s),
            Kind::Battery => self.paint_battery(&mut s),
            Kind::Music => self.paint_music(&mut s),
            Kind::Weather => self.paint_weather(&mut s),
            Kind::Tasks => self.paint_tasks(&mut s),
            Kind::Dial => self.paint_dial(&mut s),
            Kind::Month => self.paint_month(&mut s),
            Kind::Photo => self.paint_photo(&mut s, radius),
            Kind::Note => self.paint_note(&mut s),
            Kind::System => self.paint_system(&mut s),
        }
        s
    }

    /// Text around a middle.
    fn mid(
        &mut self,
        s: &mut Surface,
        what: &str,
        size: f32,
        weight: Weight,
        at: (f32, f32),
        ink: u32,
    ) {
        let max = 2.0 * at.0.min(s.w as f32 - at.0).max(1.0);
        let l = self.text.line(what, size * self.k, weight, max);
        self.text
            .draw(s, &l, at.0 - l.width / 2.0, at.1, solid(ink));
    }

    /// A clock with hands, the minutes in the colour of the shell.
    fn paint_dial(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let now = self.widgets.minute.unwrap_or_else(agenda::now);
        let d = s.w.min(s.h) - (12.0 * k) as i32;
        if d < 8 {
            return;
        }
        let at = ((s.w - d) / 2, (s.h - d) / 2);
        let m = now.minute() as f32 / 60.0;
        let h = ((now.hour() % 12) as f32 + m) / 12.0;
        if d as f32 > 96.0 * k {
            let day = now.format("%a %-d").to_string();
            let y = at.1 as f32 + d as f32 * 0.71;
            self.mid(
                s,
                &day,
                12.0,
                Weight::Medium,
                (s.w as f32 / 2.0, y),
                t.text_dim,
            );
        }
        for p in [
            signs::dial(d, t.text),
            signs::pointer(d, h, 0.23, 0.021, t.text),
            signs::pointer(d, m, 0.36, 0.014, t.primary),
        ] {
            s.draw(&p, p.bounds(), at.0, at.1, 1.0);
        }
        let dot = (d as f32 * 0.07).round() as i32;
        let r = Rect::new((s.w - dot) / 2, (s.h - dot) / 2, dot, dot);
        s.round(r, dot as f32 / 2.0, solid(t.primary));
    }

    /// The days of the month. Today is lit, and a dot is below days with something planned.
    fn paint_month(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let today = self.widgets.minute.unwrap_or_else(agenda::now).date();
        let first = today.with_day(1).unwrap_or(today);
        let next = first + chrono::Months::new(1);
        let skip = first.weekday().num_days_from_monday() as i64;
        let days = (next - first).num_days();
        let rows = (skip + days + 6) / 7;
        let side = 14.0 * k;
        let head = 30.0 * k;
        let (cw, ch) = (
            (s.w as f32 - 2.0 * side) / 7.0,
            (s.h as f32 - head - 10.0 * k) / (rows + 1) as f32,
        );
        let size = (ch / k * 0.62).clamp(7.0, 13.0);
        let title = today.format("%B").to_string();
        self.put(
            s,
            &title,
            15.0,
            Weight::Strong,
            (16.0 * k, 24.0 * k),
            t.text,
        );
        let busy: Vec<NaiveDate> =
            agenda::between(&self.widgets.events, first, next - TimeDelta::days(1))
                .into_iter()
                .map(|e| e.0)
                .collect();
        let at = |i: i64, row: i64| {
            (
                side + (i as f32 + 0.5) * cw,
                head + (row as f32 + 0.5) * ch + size * 0.36 * k,
            )
        };
        for (i, c) in "MTWTFSS".chars().enumerate() {
            let to = at(i as i64, 0);
            self.mid(
                s,
                &c.to_string(),
                size * 0.9,
                Weight::Medium,
                to,
                t.text_dim,
            );
        }
        for n in 0..days {
            let (i, date) = (n + skip, first + TimeDelta::days(n));
            let (x, y) = at(i % 7, i / 7 + 1);
            let ink = if date == today {
                let d = (ch * 0.98).min(cw).round() as i32;
                let r = Rect::new(
                    (x - d as f32 / 2.0) as i32,
                    (y - size * 0.36 * k - d as f32 / 2.0) as i32,
                    d,
                    d,
                );
                steel::lit(s, r, [d as f32 / 2.0; 4], &t, k);
                t.on_primary
            } else if i % 7 > 4 {
                t.text_dim
            } else {
                t.text
            };
            self.mid(s, &(n + 1).to_string(), size, Weight::Medium, (x, y), ink);
            if busy.contains(&date) && date != today && ch > 14.0 * k {
                let d = (3.0 * k).round().max(2.0) as i32;
                let r = Rect::new((x - d as f32 / 2.0) as i32, (y + 2.0 * k) as i32, d, d);
                s.round(r, d as f32 / 2.0, solid(t.primary));
            }
        }
    }

    fn paint_photo(&mut self, s: &mut Surface, radius: f32) {
        let t = self.theme.clone();
        if let Some((_, p)) = &self.widgets.photo {
            let mut p = p.0.covering(s.w, s.h);
            p.cut_corners(p.bounds(), radius);
            s.draw(&p, p.bounds(), 0, 0, 1.0);
            return;
        }
        let g = icons::glyph("image", self.px(30.0), t.text_dim);
        let (x, y) = ((s.w - g.w) / 2, s.h / 2 - g.h);
        s.draw(&g, g.bounds(), x, y, 1.0);
        let at = (s.w as f32 / 2.0, s.h as f32 / 2.0 + 20.0 * self.k);
        self.mid(s, "Your pictures", 13.0, Weight::Medium, at, t.text_dim);
    }

    /// The first line larger, and as much of the rest as there is room for.
    fn paint_note(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let x = 16.0 * k;
        let Some(text) = self.widgets.note.clone() else {
            let y = (30.0 * k).min(s.h as f32 / 2.0 + 5.0 * k);
            self.put(s, "Note", 15.0, Weight::Strong, (x, y), t.text);
            if y + 26.0 * k < s.h as f32 {
                let at = (x, y + 22.0 * k);
                self.put(s, "Tap to write", 13.0, Weight::Regular, at, t.text_dim);
            }
            return;
        };
        let max = s.w as f32 - 2.0 * x;
        let mut lines = text.lines();
        let first = lines.next().unwrap_or_default();
        let mut y = (28.0 * k).min(s.h as f32 / 2.0 + 5.0 * k);
        // A thousand signs are more than fit on any of them.
        let rest: String = lines.collect::<Vec<_>>().join("\n");
        let rest: String = rest.trim().chars().take(1000).collect();
        let head: String = first.chars().take(300).collect();
        let mut wrap = |what: &str, size: f32, weight| -> Vec<_> {
            let parts = self.text.wrap(what, size * k, weight, max);
            let one = |(a, b): (usize, usize)| {
                (self.text).line(what[a..b].trim_end(), size * k, weight, max)
            };
            parts.into_iter().map(one).collect()
        };
        let head = wrap(&head, 15.0, Weight::Strong);
        let rest = wrap(&rest, 13.0, Weight::Regular);
        let n = head.len().min(if rest.is_empty() { usize::MAX } else { 2 });
        let all = (head.into_iter().take(n).map(|l| (l, 20.0, t.text)))
            .chain(rest.into_iter().map(|l| (l, 18.0, t.text_dim)));
        for (l, high, ink) in all {
            if y > s.h as f32 - 8.0 * k {
                break;
            }
            self.text.draw(s, &l, x, y, solid(ink));
            y += high * k;
        }
    }

    /// A ring for the storage and one for the memory.
    fn paint_system(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let names = ["Storage", "Memory"];
        let tall = s.h as f32 > s.w as f32 * 0.8;
        let (w, h) = if tall {
            (s.w as f32, s.h as f32 / 2.0)
        } else {
            (s.w as f32 / 2.0, s.h as f32)
        };
        for (i, (name, room)) in names.into_iter().zip(self.widgets.room).enumerate() {
            let (x, y) = if tall {
                (0.0, i as f32 * h)
            } else {
                (i as f32 * w, 0.0)
            };
            let d = (h - 24.0 * k).min(48.0 * k).max(8.0) as i32;
            let part = room.map_or(0.0, |(a, b)| a as f32 / b as f32);
            // Nearly full is worth a look.
            let ink = if part > 0.9 { RED } else { t.primary };
            let g = signs::ring(part, d, 0.13, ink);
            let gy = y + (h - d as f32) / 2.0;
            s.draw(&g, g.bounds(), (x + 14.0 * k) as i32, gy as i32, 1.0);
            let tx = x + 14.0 * k + d as f32 + 10.0 * k;
            let max = (x + w - tx - 6.0 * k).max(1.0);
            let value = room.map_or("–".into(), |_| format!("{:.0}%", part * 100.0));
            let l = self.text.line(&value, 17.0 * k, Weight::Strong, max);
            let mid = y + h / 2.0;
            self.text.draw(s, &l, tx, mid + 1.0 * k, solid(t.text));
            let l = self.text.line(name, 12.5 * k, Weight::Regular, max);
            self.text.draw(s, &l, tx, mid + 17.0 * k, solid(t.text_dim));
        }
    }

    /// Text in a widget. Returns how wide it is.
    fn put(
        &mut self,
        s: &mut Surface,
        what: &str,
        size: f32,
        weight: Weight,
        at: (f32, f32),
        ink: u32,
    ) -> f32 {
        let max = (s.w as f32 - at.0 - 14.0 * self.k).max(1.0);
        let l = self.text.line(what, size * self.k, weight, max);
        self.text.draw(s, &l, at.0, at.1, solid(ink));
        l.width
    }

    /// The time in tall numerals, and the date below or beside it.
    fn paint_clock(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let now = self.widgets.minute.unwrap_or_else(agenda::now);
        let form = if self.cfg.on("clock24") {
            "%H:%M"
        } else {
            "%-I:%M"
        };
        let time = now.format(form).to_string();
        let (w, h) = (s.w as f32, s.h as f32);
        let below = h >= 84.0 * k;
        let side = 16.0 * k;
        let high = (h - if below {
            2.0 * 14.0 * k + 21.0 * k
        } else {
            2.0 * 12.0 * k
        })
        .max(8.0 * k);
        let one = ((w - 2.0 * side) / steel::digits_width(&time, 1.0)).min(high / 3.7);
        let (c, drop) = metal_ink(&t, false);
        let top = if below { 14.0 * k } else { (h - high) / 2.0 };
        steel::digits(s, &time, (side, top), one, high, c, drop);
        if below {
            let day = now.format("%a, %-d %b").to_string();
            self.put(
                s,
                &day,
                13.0,
                Weight::Medium,
                (side, h - 14.0 * k),
                t.text_dim,
            );
        } else {
            let x = side + steel::digits_width(&time, one) + 14.0 * k;
            if w - x > 60.0 * k {
                let (day, date) = (
                    now.format("%A").to_string(),
                    now.format("%-d %b").to_string(),
                );
                self.put(
                    s,
                    &day,
                    13.0,
                    Weight::Medium,
                    (x, h / 2.0 - 2.0 * k),
                    t.text,
                );
                self.put(
                    s,
                    &date,
                    12.5,
                    Weight::Regular,
                    (x, h / 2.0 + 14.0 * k),
                    t.text_dim,
                );
            }
        }
    }

    fn paint_agenda(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let now = self.widgets.minute.unwrap_or_else(agenda::now);
        let rows = self.agenda_rows(s.bounds());
        let title = now.format("%A").to_string();
        let y = (30.0 * k).min(s.h as f32 / 2.0 + 5.0 * k);
        let x = 16.0 * k + self.put(s, &title, 15.0, Weight::Strong, (16.0 * k, y), t.text);
        let date = now.format("%-d %b").to_string();
        self.put(
            s,
            &date,
            13.0,
            Weight::Regular,
            (x + 8.0 * k, y),
            t.text_dim,
        );
        if rows > 0 && self.widgets.upcoming.is_empty() {
            let y = (AGENDA.0 + 16.0) * k;
            self.put(
                s,
                "Nothing planned",
                13.0,
                Weight::Regular,
                (16.0 * k, y),
                t.text_dim,
            );
        }
        let upcoming: Vec<_> = self.widgets.upcoming.iter().take(rows).cloned().collect();
        let clock = if self.cfg.on("clock24") {
            "%H:%M"
        } else {
            "%-I:%M %p"
        };
        for (i, (date, event)) in upcoming.into_iter().enumerate() {
            let today = date == now.date();
            let when = match event.time {
                Some(t) if today => t.format(clock).to_string(),
                None if today => "All day".into(),
                _ => date.format("%a %-d").to_string(),
            };
            let y = (AGENDA.0 + i as f32 * AGENDA.1) * k;
            let bar = Rect::new(
                (16.0 * k) as i32,
                (y + 4.0 * k) as i32,
                (3.0 * k).ceil() as i32,
                (17.0 * k) as i32,
            );
            if today {
                steel::lit(s, bar, [bar.w as f32 / 2.0; 4], &t, k);
            } else {
                s.round(bar, bar.w as f32 / 2.0, color(t.text, 0.28));
            }
            let base = y + 17.0 * k;
            self.put(
                s,
                &when,
                12.5,
                Weight::Regular,
                (27.0 * k, base),
                t.text_dim,
            );
            self.put(
                s,
                &event.title,
                13.5,
                Weight::Medium,
                (80.0 * k, base),
                t.text,
            );
        }
    }

    /// The sky, how warm it is, and where.
    fn paint_weather(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let (h, mid) = (s.h as f32, s.h as f32 / 2.0);
        let Some(g) = self.widgets.weather.clone() else {
            let at = (16.0 * k, mid + 5.0 * k);
            self.put(
                s,
                "Weather: tap to choose a place",
                14.0,
                Weight::Medium,
                at,
                t.text_dim,
            );
            return;
        };
        if h >= 118.0 * k {
            return self.paint_forecast(s, &g);
        }
        let px = (h - 20.0 * k).clamp(8.0, 56.0 * k) as i32;
        let pic = weather::picture(g.sky, px).0;
        s.draw(&pic, pic.bounds(), (12.0 * k) as i32, (s.h - px) / 2, 1.0);
        let x = 12.0 * k + px as f32 + 12.0 * k;
        let at = (x, mid + 10.0 * k);
        let w = self.put(s, &g.warm, 30.0, Weight::Strong, at, t.text);
        let x = x + w + 14.0 * k;
        if s.w as f32 - x < 60.0 * k {
            return;
        }
        let at = (x, mid - 3.0 * k);
        self.put(s, &g.place, 14.0, Weight::Medium, at, t.text);
        let text = format!("{}  {}", g.words, g.range);
        let at = (x, mid + 15.0 * k);
        self.put(s, &text, 12.5, Weight::Regular, at, t.text_dim);
    }

    /// With room below: the hours that come, the days if there is even more, or in a square just the sky and
    /// the words.
    fn paint_forecast(&mut self, s: &mut Surface, g: &weather::Glance) {
        let (k, t) = (self.k, self.theme.clone());
        let (w, h) = (s.w as f32, s.h as f32);
        let x = 16.0 * k;
        self.put(s, &g.place, 14.0, Weight::Medium, (x, 26.0 * k), t.text);
        self.put(s, &g.warm, 34.0, Weight::Strong, (x, 62.0 * k), t.text);
        let px = (44.0 * k) as i32;
        let pic = weather::picture(g.sky, px).0;
        let wide = w >= 200.0 * k;
        if !wide {
            let at = (x as i32, (h - 46.0 * k) as i32 - px);
            if at.1 as f32 > 60.0 * k {
                s.draw(&pic, pic.bounds(), at.0, at.1, 1.0);
            }
            self.put(s, g.words, 12.5, Weight::Medium, (x, h - 28.0 * k), t.text);
            let at = (x, h - 12.0 * k);
            self.put(s, &g.range, 12.5, Weight::Regular, at, t.text_dim);
            return;
        }
        let px_at = (w - 14.0 * k) as i32 - px;
        s.draw(&pic, pic.bounds(), px_at, (10.0 * k) as i32, 1.0);
        let end = |l: &mut Self, s: &mut Surface, text: &str, y: f32, ink: u32| {
            let line = (l.text).line(text, 12.5 * k, Weight::Regular, w * 0.55);
            let x = w - 16.0 * k - line.width;
            l.text.draw(s, &line, x, y, solid(ink));
        };
        end(
            self,
            s,
            &format!("{}  {}", g.words, g.range),
            66.0 * k,
            t.text_dim,
        );
        let row = 76.0 * k;
        let many = ((w - 2.0 * x) / (44.0 * k)).floor().max(1.0) as usize;
        let hours: Vec<_> = g.hours.iter().take(many).cloned().collect();
        let step = (w - 2.0 * x) / hours.len().max(1) as f32;
        let small = ((h - row - 34.0 * k).clamp(8.0, 26.0 * k)) as i32;
        for (i, (hour, sky, warm)) in hours.into_iter().enumerate() {
            let mid = x + (i as f32 + 0.5) * step;
            let hour = match self.cfg.on("clock24") {
                true => format!("{hour:02}"),
                false => format!(
                    "{} {}",
                    (hour + 11) % 12 + 1,
                    if hour < 12 { "am" } else { "pm" }
                ),
            };
            let y = row + 10.0 * k;
            self.mid(s, &hour, 11.0, Weight::Regular, (mid, y), t.text_dim);
            let p = weather::picture(sky, small).0;
            let at = (mid as i32 - small / 2, (row + 14.0 * k) as i32);
            s.draw(&p, p.bounds(), at.0, at.1, 1.0);
            let y = row + 14.0 * k + small as f32 + 13.0 * k;
            self.mid(s, &warm, 12.5, Weight::Medium, (mid, y), t.text);
        }
        let mut y = row + 80.0 * k;
        for (date, sky, high, low) in g.days.iter().skip(1) {
            if y + 24.0 * k > h - 4.0 * k {
                break;
            }
            let day = (date.parse::<NaiveDate>())
                .map_or_else(|_| date.clone(), |d| d.format("%A").to_string());
            let base = y + 16.0 * k;
            self.put(s, &day, 13.0, Weight::Medium, (x, base), t.text);
            let d = (20.0 * k) as i32;
            let p = weather::picture(*sky, d).0;
            s.draw(&p, p.bounds(), (w / 2.0) as i32 - d / 2, y as i32, 1.0);
            end(self, s, &format!("{high} / {low}"), base, t.text_dim);
            y += 25.0 * k;
        }
    }

    /// The first things to do, as the agenda has its events.
    fn paint_tasks(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let today = self.widgets.minute.unwrap_or_else(agenda::now).date();
        let n = self.widgets.tasks.len();
        let y = (30.0 * k).min(s.h as f32 / 2.0 + 5.0 * k);
        let w = self.put(s, "To do", 15.0, Weight::Strong, (16.0 * k, y), t.text);
        let rows = self.agenda_rows(s.bounds());
        let text = match n {
            0 => "Nothing left".into(),
            n => n.to_string(),
        };
        let at = (24.0 * k + w, y);
        self.put(s, &text, 13.0, Weight::Regular, at, t.text_dim);
        let shown: Vec<_> = self.widgets.tasks.iter().take(rows).cloned().collect();
        for (i, task) in shown.into_iter().enumerate() {
            let y = (AGENDA.0 + i as f32 * AGENDA.1) * k;
            let d = (13.0 * k).round() as i32;
            let ring = Rect::new((16.0 * k) as i32, (y + 6.0 * k) as i32, d, d);
            let late = task.due.is_some_and(|d| d <= today);
            let ink = if late { t.primary } else { t.text_dim };
            s.round(ring, d as f32 / 2.0, solid(ink));
            let m = (1.6 * k).max(1.0).round() as i32;
            let hole = Rect::new(ring.x + m, ring.y + m, d - 2 * m, d - 2 * m);
            s.round(hole, hole.w as f32 / 2.0, solid(t.container));
            let base = y + 17.0 * k;
            let mut x = 38.0 * k;
            if let Some(d) = task.due {
                let when = tasks::when(d, today);
                x += 8.0 * k + self.put(s, &when, 12.5, Weight::Regular, (x, base), t.text_dim);
            }
            let line = task.text.lines().next().unwrap_or("").to_owned();
            self.put(s, &line, 13.5, Weight::Medium, (x, base), t.text);
        }
    }

    fn paint_battery(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let h = s.h as f32;
        let ring = (h - 28.0 * k).min(62.0 * k);
        let Some((n, charging)) = self.battery else {
            self.put(
                s,
                "No battery",
                14.0,
                Weight::Medium,
                (16.0 * k, h / 2.0 + 5.0 * k),
                t.text_dim,
            );
            return;
        };
        if h >= 104.0 * k {
            // One large ring with the number in it.
            let d = (h.min(s.w as f32) - 28.0 * k).max(8.0) as i32;
            let ink = if n <= 15 && !charging { RED } else { t.primary };
            let g = signs::ring(n as f32 / 100.0, d, 0.085, ink);
            let (x, y) = ((s.w - d) / 2, (s.h - d) / 2);
            s.draw(&g, g.bounds(), x, y, 1.0);
            let (mx, my) = (s.w as f32 / 2.0, h / 2.0);
            let size = d as f32 / k * 0.27;
            let at = (mx, my + size * 0.36 * k);
            self.mid(s, &format!("{n}%"), size, Weight::Strong, at, t.text);
            if charging {
                let b = icons::glyph("bolt", (d as f32 * 0.17) as i32, ink);
                let y = my as i32 + (d as f32 * 0.17) as i32;
                s.draw(&b, b.bounds(), (s.w - b.w) / 2, y, 1.0);
            }
            return;
        }
        let g = signs::battery(&mut self.text, "ring", n, charging, ring / 14.0, t.text);
        s.draw(&g, g.bounds(), (16.0 * k) as i32, (s.h - g.h) / 2, 1.0);
        let x = 16.0 * k + g.w as f32 + 14.0 * k;
        let word = match n {
            100 if charging => "Full",
            _ if charging => "Charging",
            0..=15 => "Low",
            _ => "Battery",
        };
        let w = self.put(
            s,
            &n.to_string(),
            24.0,
            Weight::Strong,
            (x, h / 2.0 + 4.0 * k),
            t.text,
        );
        self.put(
            s,
            "%",
            14.0,
            Weight::Medium,
            (x + w + 2.0 * k, h / 2.0 + 4.0 * k),
            t.text_dim,
        );
        self.put(
            s,
            word,
            12.5,
            Weight::Regular,
            (x, h / 2.0 + 21.0 * k),
            t.text_dim,
        );
    }

    fn paint_music(&mut self, s: &mut Surface) {
        let (k, t) = (self.k, self.theme.clone());
        let px = |v: f32| (v * k).round() as i32;
        let all = s.bounds();
        let tall = self.music_tall(all);
        let line = self.music_line(all);
        // Below it come the line and the buttons.
        let room = s.h - if line.is_some() { px(76.0) } else { px(52.0) };
        let d = if tall {
            (room - px(18.0)).clamp(px(20.0), px(120.0))
        } else {
            (s.h - px(24.0)).clamp(px(20.0), px(72.0))
        };
        let top = if tall { px(12.0) } else { (s.h - d) / 2 };
        let at = Rect::new(px(if tall { 16.0 } else { 12.0 }), top, d, d);
        let corner = round::by(14.0 * k).min(d as f32 / 3.0);
        let media = self.pop.media.clone();
        if let Some(a) = media.as_ref().and_then(|m| m.art.as_ref()) {
            let mut a = a.0.covering(d, d);
            a.cut_corners(a.bounds(), corner);
            s.draw(&a, a.bounds(), at.x, at.y, 1.0);
        } else {
            steel::lit(s, at, [corner; 4], &t, k);
            let g = icons::glyph("music_note", d / 2, t.on_primary);
            s.draw(
                &g,
                g.bounds(),
                at.x + (d - g.w) / 2,
                at.y + (d - g.h) / 2,
                1.0,
            );
        }
        let buttons = if media.is_some() {
            self.music_buttons(all)
        } else {
            vec![]
        };
        let x = (at.x + d) as f32 + 12.0 * k;
        let end = (buttons.first().filter(|_| !tall)).map_or(s.w - px(14.0), |b| b.0.x - px(6.0));
        let max = (end as f32 - x).max(1.0);
        let (title, artist, playing) = match &media {
            Some(m) => (m.title.as_str(), m.artist.as_str(), m.playing),
            None => ("Nothing is playing", "Tap for your music", false),
        };
        let y = (at.y + d / 2) as f32;
        if let (Some(line), Some(part)) = (line, self.song_part()) {
            locker::song_line(s, line, part, &t, k);
        }
        let l = self.text.line(title, 14.5 * k, Weight::Medium, max);
        let down = if artist.is_empty() { 5.0 } else { -2.0 };
        self.text.draw(s, &l, x, y + down * k, solid(t.text));
        let l = self.text.line(artist, 12.5 * k, Weight::Regular, max);
        self.text.draw(s, &l, x, y + 15.0 * k, solid(t.text_dim));
        for (r, what) in buttons {
            let glyph = match what {
                "Previous" => "skip_previous",
                "Next" => "skip_next",
                _ if playing => "pause",
                _ => "play_arrow",
            };
            let ink = if what == "PlayPause" {
                steel::raised(s, r, r.w as f32 / 2.0, &t, k);
                t.on_primary
            } else {
                t.text
            };
            let g = icons::glyph(glyph, px(24.0).min(r.w * 3 / 5), ink);
            s.draw(
                &g,
                g.bounds(),
                r.x + (r.w - g.w) / 2,
                r.y + (r.h - g.h) / 2,
                1.0,
            );
        }
    }
}
