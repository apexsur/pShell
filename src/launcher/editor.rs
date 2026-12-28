// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cuts pictures to size, draws on them and hides parts of them. It lies over whatever is open, so that closing
//! it leaves everything where it was, and it never changes the picture itself: what comes out is another file.

use super::*;
use crate::draw::marks::{self, Edit, Mark, Point, Tool};
use crate::native::pictures;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum What {
    Close,
    Undo,
    Redo,
    Copy,
    Delete,
    Save,
    /// None cuts the picture.
    Tool(Option<Tool>),
    Color(usize),
    Wide(usize),
    Shape(usize),
    Turn,
    /// Without the bars above and below.
    Bars,
    /// All of the page, and not only what was on the screen.
    Whole,
    Keep,
    Leave,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// On a button.
    Press(i32, usize),
    /// Which sides move, and the frame as it was.
    Crop(i32, Point, [f32; 4], (i8, i8)),
    Draw(i32),
    /// How far apart two fingers were, their middle, and what was shown then.
    Pinch(f32, Point, f32, Point),
    /// From an edge of the screen.
    Out(i32, Point),
    /// Nothing more until all fingers are gone.
    Over,
}

enum Finished {
    Loaded(Option<(Surface, f32)>),
    Saved(std::io::Result<PathBuf>),
    Copied(Option<Png>),
}

const TOOLS: [(Option<Tool>, &str, &str); 6] = [
    (None, "crop", "Crop"),
    (Some(Tool::Pen), "edit", "Pen"),
    (Some(Tool::Marker), "marker", "Marker"),
    (Some(Tool::Arrow), "north_east", "Arrow"),
    (Some(Tool::Frame), "crop_square", "Frame"),
    (Some(Tool::Hide), "blur_on", "Hide"),
];
const COLORS: [u32; 6] = [0xe5484d, 0xf5a524, 0x30a46c, 0x3b82f6, 0xffffff, 0x16181c];
const SHAPES: [(&str, &str, f32); 4] = [
    ("Free", "Free", 0.0),
    ("1:1", "1:1", 1.0),
    ("4:3", "3:4", 4.0 / 3.0),
    ("16:9", "9:16", 16.0 / 9.0),
];

pub(super) struct Editor {
    pub(super) on: bool,
    /// How far below its place it still is.
    rise: Spring,
    leaving: bool,
    pub(super) pic: Option<Arc<Surface>>,
    /// Where it lies, and how much larger it is there.
    file: Option<PathBuf>,
    big: f32,
    /// A picture of the screen, just taken; and the whole page it shows a part of.
    shot: bool,
    whole: Option<Arc<Surface>>,
    pub(super) long: bool,
    pub(super) edit: Edit,
    pub(super) past: Vec<(Edit, bool)>,
    next: Vec<(Edit, bool)>,
    tool: Option<Tool>,
    color: usize,
    wide: usize,
    shape: usize,
    /// The picture as it is with everything drawn on it: all of it while it is cut, otherwise what is left.
    pub(super) look: Surface,
    pub(super) zoom: f32,
    pan: Point,
    /// What is between the bars, and the same darker, for what is cut off.
    base: Surface,
    dim: Surface,
    stale: bool,
    pub(super) canvas: Rect,
    pub(super) hits: Vec<(Rect, What)>,
    /// On the screen.
    live: Option<Mark>,
    grab: Option<Grab>,
    fingers: Vec<(i32, Point)>,
    asks: bool,
    said: (String, f64),
    work: Option<JoinHandle<Finished>>,
}

impl Default for Editor {
    fn default() -> Self {
        Editor {
            on: false,
            rise: Spring::new(0.0, 14.0, 0.5),
            leaving: false,
            pic: None,
            file: None,
            big: 1.0,
            shot: false,
            whole: None,
            long: false,
            edit: Edit::new(1, 1),
            past: vec![],
            next: vec![],
            tool: None,
            color: 0,
            wide: 1,
            shape: 0,
            look: Surface::default(),
            zoom: 1.0,
            pan: (0.0, 0.0),
            base: Surface::default(),
            dim: Surface::default(),
            stale: false,
            canvas: Rect::default(),
            hits: vec![],
            live: None,
            grab: None,
            fingers: vec![],
            asks: false,
            said: (String::new(), 0.0),
            work: None,
        }
    }
}

/// The frame after a finger moved some of its sides. `ratio` is its width for each of its height, or 0.
fn cut(
    from: [f32; 4],
    (sx, sy): (i8, i8),
    (dx, dy): Point,
    ratio: f32,
    (w, h): Point,
    least: f32,
) -> [f32; 4] {
    let [x0, y0, x1, y1] = from;
    if (sx, sy) == (0, 0) {
        let dx = dx.clamp(-x0, (w - x1).max(-x0));
        let dy = dy.clamp(-y0, (h - y1).max(-y0));
        return [x0 + dx, y0 + dy, x1 + dx, y1 + dy];
    }
    let least = least.min(w).min(h);
    // Each axis: the side that stays, which way it grows, and how long it may get.
    let long = |s: i8, a: f32, b: f32, d: f32, end: f32| match s {
        1 => (b - a + d, end - a),
        -1 => (b - a - d, b),
        _ => (b - a, end),
    };
    let ((mut fw, mw), (mut fh, mh)) = (long(sx, x0, x1, dx, w), long(sy, y0, y1, dy, h));
    if ratio > 0.0 {
        // The finger leads on one side, on a corner whichever went further.
        if sy == 0 || sx != 0 && fw / ratio > fh {
            fh = fw / ratio;
        } else {
            fw = fh * ratio;
        }
        let most = (mw / fw).min(mh / fh).min(1.0);
        let k = most.max((least / fw.min(fh)).min(most.max(1.0)));
        (fw, fh) = (fw * k, fh * k);
        let k = (mw / fw).min(mh / fh).min(1.0);
        (fw, fh) = (fw * k, fh * k);
    } else {
        (fw, fh) = (fw.clamp(least.min(mw), mw), fh.clamp(least.min(mh), mh));
    }
    let at = |s: i8, a: f32, b: f32, n: f32, end: f32| match s {
        1 => (a, a + n),
        -1 => (b - n, b),
        _ => {
            let a = ((a + b - n) / 2.0).clamp(0.0, (end - n).max(0.0));
            (a, a + n)
        }
    };
    let ((x0, x1), (y0, y1)) = (at(sx, x0, x1, fw, w), at(sy, y0, y1, fh, h));
    [x0, y0, x1.min(w), y1.min(h)]
}

/// The largest frame of a shape, in the middle of another one.
fn shaped([x0, y0, x1, y1]: [f32; 4], ratio: f32) -> [f32; 4] {
    if ratio <= 0.0 {
        return [x0, y0, x1, y1];
    }
    let (w, h) = (x1 - x0, y1 - y0);
    let (nw, nh) = if w / h > ratio {
        (h * ratio, h)
    } else {
        (w, w / ratio)
    };
    let (x, y) = ((x0 + x1 - nw) / 2.0, (y0 + y1 - nh) / 2.0);
    [x, y, x + nw, y + nh]
}

/// The same edit of a picture that is so much larger.
fn enlarged(e: &Edit, k: f32, (w, h): (i32, i32)) -> Edit {
    let mut out = Edit {
        marks: e
            .marks
            .iter()
            .map(|m| Arc::new(m.moved(|p| (p.0 * k, p.1 * k), k)))
            .collect(),
        crop: e.crop.map(|v| v * k),
        turns: e.turns,
    };
    for (i, v) in out.crop.iter_mut().enumerate() {
        let end = if i % 2 == 0 { w } else { h } as f32;
        *v = if (*v - end).abs() < k + 1.0 {
            end
        } else {
            v.min(end)
        };
    }
    out
}

fn save(pic: &Surface, e: &Edit, big: f32, file: Option<&Path>) -> std::io::Result<PathBuf> {
    // A photo is worked on at a smaller size, and done again on the real one.
    let full = file.filter(|_| big > 1.0).and_then(pictures::whole);
    let done = match &full {
        Some(f) => enlarged(e, f.w as f32 / pic.w as f32, (f.w, f.h)).finish(f),
        None => e.finish(pic),
    };
    let dir = file
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| crate::native::storage::pictures_dir().join("Screenshots"));
    std::fs::create_dir_all(&dir)?;
    let stem = file
        .and_then(Path::file_stem)
        .map_or("Screenshot".into(), |s| s.to_string_lossy().into_owned());
    let photo = file.and_then(Path::extension).is_some_and(|e| {
        let e = e.to_string_lossy().to_lowercase();
        e == "jpg" || e == "jpeg"
    });
    let stem = format!("{}_edited", stem.trim_end_matches("_edited"));
    crate::screen::screenshot::save_at(&done, &dir, &stem, photo, false)
}

impl Launcher {
    // --- coming and going ---

    /// Opens a picture that is there already, or an empty page until one is.
    pub(super) fn edit_open(
        &mut self,
        pic: Option<Arc<Surface>>,
        file: Option<PathBuf>,
        whole: Option<Arc<Surface>>,
    ) {
        self.page_there();
        self.dialog_there();
        self.stamp_list();
        self.stamp_host();
        self.hide_keys(true);
        self.owners.clear();
        // What was said before would only be in the way.
        self.pop.until = 0.0;
        self.moves.peek.jump(0.0);
        let mut rise = Spring::new(self.h as f32, 14.0, 0.5);
        rise.go(0.0, 0.0);
        let (color, wide) = (self.edit.color, self.edit.wide);
        self.edit = Editor {
            on: true,
            rise,
            shot: pic.is_some(),
            file,
            whole,
            color,
            wide,
            ..Default::default()
        };
        if let Some(p) = pic {
            self.edit_takes(p, 1.0);
        }
        self.edit_shape();
    }
    /// A picture from the Gallery.
    pub(super) fn edit_file(&mut self, path: PathBuf) {
        self.edit_open(None, Some(path.clone()), None);
        // Large enough to see everything, small enough for a phone's memory.
        let most = (self.w.max(self.h) as u32 * 3 / 2).clamp(1200, 2800);
        self.edit_job(move || Finished::Loaded(pictures::sized(&path, most, most)));
    }
    fn edit_takes(&mut self, pic: Arc<Surface>, big: f32) {
        self.edit.edit = Edit::new(pic.w, pic.h);
        (self.edit.pic, self.edit.big) = (Some(pic), big);
    }
    pub(super) fn edit_file_is(&mut self, path: &Path) {
        if self.edit.on && self.edit.shot && self.edit.file.is_none() {
            self.edit.file = Some(path.into());
            self.edit_bars();
        }
    }
    /// Something else needs the screen.
    pub(super) fn edit_gone(&mut self) {
        if self.edit.on {
            let (color, wide) = (self.edit.color, self.edit.wide);
            self.edit = Editor {
                color,
                wide,
                ..Default::default()
            };
            self.layers[Id::Edit as usize].set(Surface::new(1, 1));
            self.shot_away();
        }
    }
    fn edit_close(&mut self) {
        self.shot_away();
        self.edit.leaving = true;
        self.edit.rise = Spring::new(self.edit.rise.x, 15.0, 1.0);
        self.edit.rise.go(self.h as f32, 0.0);
    }
    pub(super) fn edit_back(&mut self) {
        if self.edit.asks || self.edit.past.is_empty() || self.edit.pic.is_none() {
            if std::mem::take(&mut self.edit.asks) {
                self.edit_bars();
            } else {
                self.edit_close();
            }
        } else {
            self.edit.asks = true;
            self.edit_bars();
        }
    }

    pub(super) fn edit_scene(&self, mut below: Vec<Put>) -> Vec<Put> {
        let all = Rect::new(0, 0, self.w, self.h);
        let y = self.edit.rise.x.round().max(0.0) as i32;
        let top = self.shot_put().or_else(|| self.level_put());
        if y == 0 {
            below.clear();
        } else {
            // What is on the smallest layer is below no more: it is on top.
            below.retain(|p| !matches!(p.id, Id::Shot | Id::Level));
            below.truncate(if top.is_some() { 1 } else { 2 });
        }
        below.extend(moves::seen(Id::Edit, all, 0, y, all));
        below.extend(top);
        below
    }
    pub(super) fn edit_rises(&self) -> bool {
        self.edit.rise.x >= 0.5
    }

    // --- work that takes a while ---

    fn edit_job(&mut self, f: impl FnOnce() -> Finished + Send + 'static) {
        self.edit.work = std::thread::Builder::new()
            .name(crate::native::WORK.into())
            .spawn(f)
            .ok();
    }
    /// Something is being saved or opened.
    pub fn edit_waits(&self) -> bool {
        self.edit.work.is_some()
    }

    fn edit_done(&mut self, f: Finished) {
        match f {
            Finished::Loaded(Some((s, big))) => {
                self.edit_takes(Arc::new(s), big);
                self.edit_shape();
            }
            Finished::Loaded(None) => {
                self.edit_says("This picture can't be opened");
            }
            Finished::Saved(Ok(path)) => {
                self.edit_close();
                self.picture_kept("Edited picture saved", path);
                self.host_other_files();
            }
            Finished::Saved(Err(e)) => {
                eprintln!("editor: {e}");
                self.edit_says("The picture couldn't be saved");
                self.edit_bars();
            }
            Finished::Copied(Some(p)) => {
                self.actions.push(Action::Copy(p));
                self.edit_says("Copied");
            }
            Finished::Copied(None) => self.edit_says("The picture couldn't be copied"),
        }
    }
    fn edit_says(&mut self, what: &str) {
        self.edit.said = (what.into(), self.clock + 1.8);
        self.edit_canvas(None);
    }

    pub(super) fn edit_tick(&mut self, dt: f32) -> bool {
        if !self.edit.on {
            return false;
        }
        if self.edit.work.as_ref().is_some_and(|w| w.is_finished())
            && let Some(Ok(f)) = self.edit.work.take().map(|w| w.join())
        {
            self.edit_done(f);
        }
        self.edit.rise.step(dt);
        if self.edit.leaving && !self.edit.rise.moving() {
            self.edit_gone();
            return true;
        }
        if std::mem::take(&mut self.edit.stale) {
            self.edit_base();
            self.edit_canvas(None);
        }
        if !self.edit.said.0.is_empty() && self.clock > self.edit.said.1 {
            self.edit.said.0.clear();
            self.edit_canvas(None);
        }
        self.edit.rise.moving() || !self.edit.said.0.is_empty()
    }

    // --- where things are ---

    /// The whole layer, for a screen of this shape.
    pub(super) fn edit_shape(&mut self) {
        if !self.edit.on {
            return;
        }
        let (w, h) = (self.w, self.h);
        let l = &mut self.layers[Id::Edit as usize];
        if (l.s.w, l.s.h) != (w, h) {
            l.set(Surface::new(w, h));
        }
        l.opaque = true;
        self.edit.live = None;
        self.edit.grab = None;
        self.edit.fingers.clear();
        self.edit_look();
        self.edit_bars();
        self.edit_base();
        self.edit_canvas(None);
    }
    /// All options fit beside the tools.
    fn edit_flat(&self) -> bool {
        self.w > self.h && self.w >= self.px(740.0)
    }
    fn edit_top(&self) -> Rect {
        Rect::new(
            0,
            0,
            self.w,
            self.d.status.max(self.px(6.0)) + self.px(56.0),
        )
    }
    fn edit_low(&self) -> Rect {
        let rows = if self.edit_flat() { 74.0 } else { 74.0 + 54.0 };
        let h = self.px(rows) + self.nav();
        Rect::new(0, self.h - h, self.w, h)
    }

    /// The size of the picture as it is shown, and of all of it.
    fn edit_size(&self) -> (Point, Point) {
        let e = &self.edit;
        let whole = e
            .pic
            .as_ref()
            .map_or((1.0, 1.0), |p| (p.w as f32, p.h as f32));
        ((e.look.w as f32, e.look.h as f32), whole)
    }
    /// Its corner on the screen, and how large each of its pixels is there.
    fn edit_view(&self) -> (Point, f32) {
        let (c, m) = (self.edit.canvas, 26.0 * self.k);
        let ((w, h), _) = self.edit_size();
        let room = (
            (c.w as f32 - 2.0 * m).max(1.0),
            (c.h as f32 - 2.0 * m).max(1.0),
        );
        let z = (room.0 / w).min(room.1 / h).min(3.0) * self.edit.zoom;
        let (cx, cy) = c.middle();
        let (px, py) = self.edit.pan;
        (
            (
                (cx - w * z / 2.0 + px).round(),
                (cy - h * z / 2.0 + py).round(),
            ),
            z,
        )
    }
    /// Where the picture is on the screen.
    pub(super) fn edit_place(&self) -> [f32; 4] {
        let (at, z) = self.edit_view();
        let ((w, h), _) = self.edit_size();
        [at.0, at.1, w * z, h * z]
    }
    fn edit_held(&mut self) {
        // Its edges don't come further in than they have to.
        let (c, m) = (self.edit.canvas, 26.0 * self.k);
        let (_, z) = self.edit_view();
        let ((w, h), _) = self.edit_size();
        let far = |long: f32, room: i32| ((long * z - (room as f32 - 2.0 * m)) / 2.0).max(0.0);
        let (fx, fy) = (far(w, c.w), far(h, c.h));
        self.edit.pan = (
            self.edit.pan.0.clamp(-fx, fx),
            self.edit.pan.1.clamp(-fy, fy),
        );
    }
    /// The crop, as it lies in the picture that is shown while it is cut.
    fn edit_frame(&self) -> [f32; 4] {
        let (_, all) = self.edit_size();
        let [x0, y0, x1, y1] = self.edit.edit.crop;
        let t = self.edit.edit.turns;
        let (a, b) = (
            marks::turned((x0, y0), all, t),
            marks::turned((x1, y1), all, t),
        );
        [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
    }
    fn edit_set_frame(&mut self, [x0, y0, x1, y1]: [f32; 4]) {
        let (_, all) = self.edit_size();
        let t = self.edit.edit.turns;
        let size = marks::turned_size(all, t);
        let back = (4 - t % 4) % 4;
        let (a, b) = (
            marks::turned((x0, y0), size, back),
            marks::turned((x1, y1), size, back),
        );
        self.edit.edit.crop = [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)];
    }
    /// From the picture to what is shown of it, and back.
    fn edit_shown(&self, p: Point) -> Point {
        let (_, all) = self.edit_size();
        let e = &self.edit.edit;
        if self.edit.tool.is_none() {
            return marks::turned(p, all, e.turns);
        }
        let r = e.rect();
        let p = (p.0 - r.x as f32, p.1 - r.y as f32);
        marks::turned(p, (r.w as f32, r.h as f32), e.turns)
    }
    fn edit_real(&self, p: Point) -> Point {
        let (at, z) = self.edit_view();
        let (size, _) = self.edit_size();
        let e = &self.edit.edit;
        let p = ((p.0 - at.0) / z, (p.1 - at.1) / z);
        let p = marks::turned(p, size, (4 - e.turns % 4) % 4);
        let r = e.rect();
        (p.0 + r.x as f32, p.1 + r.y as f32)
    }

    // --- drawing ---

    fn edit_look(&mut self) {
        let e = &mut self.edit;
        let Some(p) = &e.pic else {
            return;
        };
        let mut all = e.edit.clone();
        if e.tool.is_none() {
            all.crop = [0.0, 0.0, p.w as f32, p.h as f32];
        }
        e.look = all.finish(p);
    }

    /// The picture at the size it has on the screen.
    fn edit_base(&mut self) {
        let (top, low) = (self.edit_top(), self.edit_low());
        let c = Rect::new(0, top.h, self.w, (low.y - top.h).max(1));
        self.edit.canvas = c;
        self.edit_held();
        let (at, z) = self.edit_view();
        let e = &mut self.edit;
        if (e.base.w, e.base.h) != (c.w, c.h) {
            e.base = Surface::new(c.w, c.h);
        }
        let all = e.base.bounds();
        e.base.clear(all, 0xff00_0000 | self.theme.surface);
        if e.pic.is_some() {
            marks::show(&mut e.base, all, &e.look, (at.0, at.1 - c.y as f32), z);
        }
        e.dim = Surface::default();
        if e.tool.is_none() {
            e.dim = e.base.clone();
            let veil = if self.theme.dark { 0.66 } else { 0.72 };
            e.dim.fill(all, color(self.theme.surface, veil));
        }
    }

    /// What is between the bars, or a part of that.
    pub(super) fn edit_canvas(&mut self, part: Option<Rect>) {
        if !self.edit.on {
            return;
        }
        let c = self.edit.canvas;
        let r = part.unwrap_or(c).clip(&c);
        if r.empty() {
            return;
        }
        let (at, z) = self.edit_view();
        let k = self.k;
        let from = Rect::new(r.x, r.y - c.y, r.w, r.h);
        let s = &mut self.layers[Id::Edit as usize].s;
        let e = &self.edit;
        if self.shot.grows || e.pic.is_none() {
            // It is still on its way here.
            s.clear(r, 0xff00_0000 | self.theme.surface);
        } else if e.tool.is_none() {
            let [x0, y0, x1, y1] = self.edit_frame();
            let on = |a: f32, v: f32| (a + v * z).round() as i32;
            let f = Rect::new(
                on(at.0, x0),
                on(at.1, y0),
                on(at.0, x1) - on(at.0, x0),
                on(at.1, y1) - on(at.1, y0),
            );
            let s = &mut self.layers[Id::Edit as usize].s;
            s.draw(&self.edit.dim, from, r.x, r.y, 1.0);
            let i = f.clip(&r);
            if !i.empty() {
                let from = Rect::new(i.x, i.y - c.y, i.w, i.h);
                s.draw(&self.edit.base, from, i.x, i.y, 1.0);
            }
            frame(s, f, k, matches!(self.edit.grab, Some(Grab::Crop(..))));
        } else {
            s.draw(&e.base, from, r.x, r.y, 1.0);
            if let Some(m) = &e.live {
                m.draw_in(s, r);
            }
        }
        if !self.edit.said.0.is_empty() {
            let text = self.edit.said.0.clone();
            let l = self
                .text
                .line(&text, 14.0 * k, Weight::Medium, c.w as f32 * 0.8);
            let (w, h) = (l.width as i32 + self.px(36.0), self.px(38.0));
            let p = Rect::new((self.w - w) / 2, c.y + c.h - h - self.px(14.0), w, h);
            let pad = self.px(18.0);
            let s = &mut self.layers[Id::Edit as usize].s;
            s.soft_shadow(p, h as f32 / 2.0, 10.0 * k, 2, 0.4);
            let face = self.theme.container_highest;
            steel::plate(s, p, [h as f32 / 2.0; 4], face, &self.theme, k);
            let (x, y) = (p.x + pad, p.y as f32 + h as f32 * 0.5 + 5.0 * k);
            self.text
                .draw(s, &l, x as f32, y, 0xff00_0000 | self.theme.text);
        }
        self.drew(Id::Edit, r);
    }

    /// The bars above and below, and what can be tapped there.
    fn edit_bars(&mut self) {
        if !self.edit.on {
            return;
        }
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let (top, low) = (self.edit_top(), self.edit_low());
        let t = self.theme.clone();
        self.edit.hits.clear();
        let s = &mut self.layers[Id::Edit as usize].s;
        steel::page(s, top, top.h, &t);
        s.clear(low, 0xff00_0000 | t.surface);

        // Above: out, back and forth, and what becomes of it.
        let (side, y) = (px(44.0), top.h - px(50.0));
        let there = self.edit.pic.is_some();
        let busy = self.edit.work.is_some();
        let mut x = px(10.0);
        self.edit_icon(Rect::new(x, y, side, side), "close", What::Close, true);
        x += side + px(6.0);
        let (undo, redo) = (!self.edit.past.is_empty(), !self.edit.next.is_empty());
        self.edit_icon(Rect::new(x, y, side, side), "undo", What::Undo, undo);
        self.edit_icon(Rect::new(x + side, y, side, side), "redo", What::Redo, redo);
        let word = if busy && there {
            "Saving…"
        } else if undo {
            "Save"
        } else {
            "Done"
        };
        let w = px(if busy { 92.0 } else { 78.0 });
        let r = Rect::new(self.w - px(14.0) - w, y + px(3.0), w, px(38.0));
        self.edit_pill(r, word, What::Save, there && !busy, there && !busy);
        let mut x = r.x - px(4.0) - side;
        if self.edit.shot && self.edit.file.is_some() {
            self.edit_icon(Rect::new(x, y, side, side), "delete", What::Delete, !busy);
            x -= side;
        }
        self.edit_icon(
            Rect::new(x, y, side, side),
            "content_copy",
            What::Copy,
            there && !busy,
        );

        if self.edit.asks {
            return self.edit_question(low);
        }

        // Below: the tools, and what the one in use can do.
        let flat = self.edit_flat();
        let wide = (self.w - px(24.0)).min(px(if flat { 380.0 } else { 440.0 }));
        let x = if flat { px(14.0) } else { (self.w - wide) / 2 };
        let bar = Rect::new(x, self.h - self.nav() - px(70.0), wide, px(64.0));
        let s = &mut self.layers[Id::Edit as usize].s;
        steel::plate(s, bar, [22.0 * k; 4], t.plate, &t, k);
        let each = (bar.w - px(12.0)) / TOOLS.len() as i32;
        for (i, (tool, glyph, name)) in TOOLS.into_iter().enumerate() {
            let r = Rect::new(
                bar.x + px(6.0) + i as i32 * each,
                bar.y + px(6.0),
                each,
                bar.h - px(12.0),
            );
            let on = tool == self.edit.tool;
            let s = &mut self.layers[Id::Edit as usize].s;
            if on {
                steel::lit(s, r, [17.0 * k; 4], &t, k);
            }
            let ink = if on { t.on_primary } else { t.text };
            let g = icons::glyph(glyph, px(22.0), ink);
            s.draw(&g, g.bounds(), r.x + (r.w - g.w) / 2, r.y + px(7.0), 1.0);
            let ink = if on { t.on_primary } else { t.text_dim };
            let l = self.text.line(name, 11.0 * k, Weight::Medium, r.w as f32);
            let s = &mut self.layers[Id::Edit as usize].s;
            let x = r.x as f32 + (r.w as f32 - l.width) / 2.0;
            self.text
                .draw(s, &l, x, (r.y + px(43.0)) as f32, 0xff00_0000 | ink);
            self.edit.hits.push((r, What::Tool(tool)));
        }
        let row = if flat {
            let x = bar.x + bar.w + px(10.0);
            Rect::new(x, bar.y, self.w - x - px(14.0), bar.h)
        } else {
            Rect::new(px(12.0), low.y, self.w - px(24.0), px(54.0))
        };
        if there {
            match self.edit.tool {
                None => self.edit_shapes(row),
                Some(t) => self.edit_inks(row, t),
            }
        }
        let ink = 0xff00_0000 | t.text;
        self.draw_strip(Id::Edit, self.h - self.nav(), ink);
        self.drew(Id::Edit, top);
        self.drew(Id::Edit, low);
    }

    fn edit_icon(&mut self, r: Rect, glyph: &str, what: What, on: bool) {
        let ink = if on {
            self.theme.text
        } else {
            mix(self.theme.surface, self.theme.text, 0.28)
        };
        let g = icons::glyph(glyph, self.px(23.0), ink);
        let s = &mut self.layers[Id::Edit as usize].s;
        s.draw(
            &g,
            g.bounds(),
            r.x + (r.w - g.w) / 2,
            r.y + (r.h - g.h) / 2,
            1.0,
        );
        if on {
            self.edit.hits.push((r, what));
        }
    }
    fn edit_pill(&mut self, r: Rect, word: &str, what: What, lit: bool, on: bool) {
        let (k, t) = (self.k, &self.theme);
        let s = &mut self.layers[Id::Edit as usize].s;
        let radius = [r.h as f32 / 2.0; 4];
        if lit {
            steel::lit(s, r, radius, t, k);
        } else {
            steel::plate(s, r, radius, t.container_high, t, k);
        }
        let ink = if lit {
            t.on_primary
        } else if on {
            t.text
        } else {
            t.text_dim
        };
        let l = self.text.line(word, 14.0 * k, Weight::Medium, r.w as f32);
        let x = r.x as f32 + (r.w as f32 - l.width) / 2.0;
        let y = r.y as f32 + r.h as f32 / 2.0 + 5.0 * k;
        self.text.draw(s, &l, x, y, 0xff00_0000 | ink);
        if on {
            self.edit.hits.push((r, what));
        }
    }

    /// Turning, the shapes of the frame, and what else can be done with a picture of the screen.
    fn edit_shapes(&mut self, row: Rect) {
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let (_, all) = self.edit_size();
        let (w, h) = marks::turned_size(all, self.edit.edit.turns);
        let mut list: Vec<(String, What, bool)> = vec![];
        for (i, s) in SHAPES.iter().enumerate() {
            let name = if w >= h { s.0 } else { s.1 };
            list.push((name.into(), What::Shape(i), self.edit.shape == i));
        }
        if self.edit.shot && !self.edit.long && self.edit.edit.turns == 0 {
            list.push(("No bars".into(), What::Bars, false));
        }
        if self.edit.whole.is_some() {
            list.push(("Whole page".into(), What::Whole, self.edit.long));
        }
        let (high, turn) = (px(36.0), px(44.0));
        let mut gap = px(8.0);
        let mut wide: Vec<i32> = list
            .iter()
            .map(|l| self.text.line(&l.0, 14.0 * k, Weight::Medium, 1e4).width as i32 + px(26.0))
            .collect();
        // Everything gets a little closer when it has to.
        let sum = |w: &[i32], gap: i32| turn + w.iter().map(|w| w + gap).sum::<i32>();
        if sum(&wide, gap) > row.w {
            gap = px(5.0);
            let over = (sum(&wide, gap) - row.w).max(0);
            let less = (over / wide.len() as i32 + 1).min(px(14.0));
            wide.iter_mut()
                .for_each(|w| *w -= if over > 0 { less } else { 0 });
        }
        let mut x = row.x + (row.w - sum(&wide, gap)).max(0) / 2;
        let y = row.y + (row.h - high) / 2;
        let r = Rect::new(x, row.y + (row.h - turn) / 2, turn, turn);
        self.edit_icon(r, "rotate_right", What::Turn, true);
        x += turn + gap;
        for ((name, what, on), w) in list.into_iter().zip(wide) {
            self.edit_pill(Rect::new(x, y, w, high), &name, what, on, true);
            x += w + gap;
        }
    }

    /// Colours and how thick a line is.
    fn edit_inks(&mut self, row: Rect, tool: Tool) {
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let colors = if tool == Tool::Hide {
            0
        } else {
            COLORS.len() as i32
        };
        let (dot, size) = (px(37.0), px(38.0));
        let gap = if colors > 0 { px(14.0) } else { 0 };
        let sum = colors * dot + gap + 3 * size;
        let mut x = row.x + (row.w - sum).max(0) / 2;
        let y = row.y + row.h / 2;
        let t = self.theme.clone();
        let s = &mut self.layers[Id::Edit as usize].s;
        let ring = |s: &mut Surface, x: i32, r: i32, c: u32| {
            s.round(
                Rect::new(x - r, y - r, 2 * r, 2 * r),
                r as f32,
                0xff00_0000 | c,
            );
        };
        for i in 0..colors {
            let (mid, i) = (x + dot / 2, i as usize);
            let on = i == self.edit.color;
            if on {
                ring(s, mid, px(16.5), t.primary);
                ring(s, mid, px(14.0), t.surface);
            } else {
                ring(s, mid, px(12.0), t.outline);
            }
            ring(s, mid, px(11.0), COLORS[i]);
            let r = Rect::new(x, row.y, dot, row.h);
            self.edit.hits.push((r, What::Color(i)));
            x += dot;
        }
        x += gap;
        for i in 0..3 {
            let mid = x + size / 2;
            let on = i == self.edit.wide;
            if on {
                let r = Rect::new(mid - px(17.0), y - px(17.0), px(34.0), px(34.0));
                steel::lit(s, r, [px(17.0) as f32; 4], &t, k);
            }
            let ink = if on { t.on_primary } else { t.text };
            ring(s, mid, px([3.0, 5.0, 8.0][i]), ink);
            self.edit
                .hits
                .push((Rect::new(x, row.y, size, row.h), What::Wide(i)));
            x += size;
        }
    }

    fn edit_question(&mut self, low: Rect) {
        let k = self.k;
        let px = |v: f32| (v * k).round() as i32;
        let w = (self.w - px(24.0)).min(px(440.0));
        let h = low.h - self.nav() - px(6.0);
        let r = Rect::new((self.w - w) / 2, low.y, w, h);
        let t = self.theme.clone();
        let flat = self.edit_flat();
        let s = &mut self.layers[Id::Edit as usize].s;
        steel::plate(s, r, [24.0 * k; 4], t.plate, &t, k);
        let l = self
            .text
            .line("Leave without saving?", 17.0 * k, Weight::Medium, w as f32);
        let y = r.y as f32 + if flat { 24.0 } else { 40.0 } * k;
        let x = r.x as f32 + (w as f32 - l.width) / 2.0;
        self.text.draw(s, &l, x, y, 0xff00_0000 | t.text);
        let (each, high) = ((w - px(42.0)) / 2, px(if flat { 34.0 } else { 44.0 }));
        let y = r.y + r.h - high - px(if flat { 4.0 } else { 14.0 });
        let a = Rect::new(r.x + px(16.0), y, each, high);
        self.edit_pill(a, "Leave", What::Leave, false, true);
        let b = Rect::new(a.x + each + px(10.0), y, each, high);
        self.edit_pill(b, "Keep editing", What::Keep, true, true);
        self.draw_strip(Id::Edit, self.h - self.nav(), 0xff00_0000 | t.text);
        self.drew(Id::Edit, self.edit_top());
        self.drew(Id::Edit, low);
    }

    // --- fingers ---

    pub(super) fn edit_touch(&mut self, what: Touch, id: i32, x: f32, y: f32) {
        if self.edit.leaving {
            return;
        }
        match what {
            Touch::Down => {
                self.edit.fingers.retain(|f| f.0 != id);
                self.edit.fingers.push((id, (x, y)));
                self.edit_down(id, x, y);
            }
            Touch::Move => {
                if let Some(f) = self.edit.fingers.iter_mut().find(|f| f.0 == id) {
                    f.1 = (x, y);
                }
                self.edit_move(id, x, y);
            }
            _ => {
                self.edit.fingers.retain(|f| f.0 != id);
                self.edit_up(what == Touch::Up, id, x, y);
                if self.edit.fingers.is_empty() {
                    self.edit.grab = None;
                }
            }
        }
    }

    fn edit_down(&mut self, id: i32, x: f32, y: f32) {
        let k = self.k;
        if let [(_, a), (_, b)] = self.edit.fingers[..]
            && self.edit.tool.is_some()
            && matches!(self.edit.grab, Some(Grab::Draw(_)) | None)
        {
            // The first one was no line, then.
            if let Some(m) = self.edit.live.take() {
                self.edit_canvas(Some(m.bounds()));
            }
            let far = (a.0 - b.0).hypot(a.1 - b.1).max(1.0);
            let mid = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
            self.edit.grab = Some(Grab::Pinch(far, mid, self.edit.zoom, self.edit.pan));
            return;
        }
        if self.edit.grab.is_some() || self.edit.fingers.len() > 1 {
            return;
        }
        if y >= (self.h - self.nav()) as f32 || self.at_edge(x) {
            self.edit.grab = Some(Grab::Out(id, (x, y)));
            return;
        }
        if let Some(i) = self.edit.hits.iter().position(|h| h.0.has(x, y)) {
            let r = self.edit.hits[i].0;
            self.edit.grab = Some(Grab::Press(id, i));
            let radius = r.h.min(r.w) as f32 / 2.0;
            let light = color(self.theme.text, 0.14);
            self.layers[Id::Edit as usize].s.sheen(r, radius, light);
            return self.drew(Id::Edit, r);
        }
        if self.edit.asks
            || self.edit.pic.is_none()
            || self.edit.work.is_some()
            || !self.edit.canvas.has(x, y)
        {
            return;
        }
        let (at, z) = self.edit_view();
        let Some(tool) = self.edit.tool else {
            let f = self.edit_frame();
            let [x0, y0, x1, y1] = [
                at.0 + f[0] * z,
                at.1 + f[1] * z,
                at.0 + f[2] * z,
                at.1 + f[3] * z,
            ];
            let reach = 30.0 * k;
            // The nearer side, when both are in reach.
            let side = |v: f32, a: f32, b: f32| {
                let (da, db) = ((v - a).abs(), (v - b).abs());
                if da.min(db) > reach.min((b - a) / 3.0).max(reach * 0.5) {
                    0
                } else if da <= db {
                    -1
                } else {
                    1
                }
            };
            let near =
                (x0 - reach..x1 + reach).contains(&x) && (y0 - reach..y1 + reach).contains(&y);
            if near {
                let part = (side(x, x0, x1), side(y, y0, y1));
                self.edit.grab = Some(Grab::Crop(id, (x, y), f, part));
                self.edit_canvas(None);
            }
            return;
        };
        let wide = match tool {
            Tool::Pen => [3.0, 6.0, 11.0],
            Tool::Marker => [12.0, 20.0, 32.0],
            Tool::Arrow | Tool::Frame => [3.0, 5.0, 8.0],
            Tool::Hide => [7.0, 11.0, 18.0],
        }[self.edit.wide];
        self.edit.live = Some(Mark {
            tool,
            color: COLORS[self.edit.color],
            width: wide * k,
            points: vec![(x, y)],
            seed: marks::seed(),
        });
        self.edit.grab = Some(Grab::Draw(id));
        self.edit_line_grew(None);
    }

    /// Shows the end of a line that a finger draws. `old` is where it was before.
    fn edit_line_grew(&mut self, old: Option<Rect>) {
        let Some(m) = &self.edit.live else { return };
        let r = if matches!(m.tool, Tool::Pen | Tool::Marker) {
            let n = m.points.len();
            Mark {
                points: m.points[n.saturating_sub(4)..].to_vec(),
                ..m.clone()
            }
            .bounds()
        } else {
            let b = m.bounds();
            old.map_or(b, |o| around(o, b))
        };
        self.edit_canvas(Some(r));
    }

    fn edit_move(&mut self, id: i32, x: f32, y: f32) {
        match self.edit.grab {
            Some(Grab::Pinch(far, mid, zoom, pan)) => {
                let [(_, a), (_, b)] = self.edit.fingers[..] else {
                    return;
                };
                let now = (a.0 - b.0).hypot(a.1 - b.1).max(1.0);
                let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                let to = (zoom * now / far).clamp(1.0, 6.0);
                let c = self.edit.canvas.middle();
                let k = to / zoom;
                // What was between the fingers stays there.
                self.edit.zoom = to;
                self.edit.pan = (
                    m.0 - c.0 - (mid.0 - c.0 - pan.0) * k,
                    m.1 - c.1 - (mid.1 - c.1 - pan.1) * k,
                );
                self.edit.stale = true;
            }
            Some(Grab::Crop(i, from, rect, part)) if i == id => {
                let (_, z) = self.edit_view();
                let (size, _) = self.edit_size();
                let ratio = self.edit_ratio();
                let least = 44.0 * self.k / z;
                let by = ((x - from.0) / z, (y - from.1) / z);
                self.edit_set_frame(cut(rect, part, by, ratio, size, least));
                self.edit_canvas(None);
            }
            Some(Grab::Draw(i)) if i == id => {
                let Some(m) = self.edit.live.as_mut() else {
                    return;
                };
                let last = m.points[m.points.len() - 1];
                if (last.0 - x).hypot(last.1 - y) < 1.5 {
                    return;
                }
                let old = m.bounds();
                if !matches!(m.tool, Tool::Pen | Tool::Marker) {
                    m.points.truncate(1);
                }
                m.points.push((x, y));
                self.edit_line_grew(Some(old));
            }
            _ => {}
        }
    }

    fn edit_up(&mut self, up: bool, id: i32, x: f32, y: f32) {
        match self.edit.grab {
            Some(Grab::Press(i, at)) if i == id => {
                self.edit.grab = None;
                let hit = self.edit.hits.get(at).copied();
                self.edit_bars();
                if let Some((_, what)) = hit.filter(|h| up && h.0.has(x, y)) {
                    self.edit_do(what);
                }
            }
            Some(Grab::Out(i, (x0, y0))) if i == id => {
                let far = 40.0 * self.k;
                let edge = y0 < (self.h - self.nav()) as f32;
                if up && (edge && (x - x0).abs() > far || !edge && y0 - y > far) {
                    self.edit_back();
                }
            }
            Some(Grab::Crop(i, _, from, _)) if i == id => {
                self.edit.grab = None;
                let to = self.edit.edit.crop;
                let now = self.edit_frame();
                if now != from {
                    // As it was before the finger came.
                    self.edit_set_frame(from);
                    self.edit_step();
                    self.edit.edit.crop = to;
                    self.edit_bars();
                }
                self.edit_canvas(None);
            }
            Some(Grab::Draw(i)) if i == id => {
                self.edit.grab = None;
                let Some(m) = self.edit.live.take() else {
                    return;
                };
                let r = m.bounds();
                if up && !m.nothing() {
                    self.edit_mark(&m);
                }
                self.edit_canvas(Some(r));
            }
            Some(Grab::Pinch(..)) => {
                if self.edit.zoom < 1.03 {
                    (self.edit.zoom, self.edit.pan) = (1.0, (0.0, 0.0));
                }
                self.edit.stale = true;
                self.edit.grab = Some(Grab::Over);
            }
            _ => {}
        }
    }

    /// Everything from here on can be taken back.
    fn edit_step(&mut self) {
        self.edit
            .past
            .push((self.edit.edit.clone(), self.edit.long));
        self.edit.next.clear();
    }
    /// Something was drawn on the screen: now it is on the picture.
    fn edit_mark(&mut self, m: &Mark) {
        let (at, z) = self.edit_view();
        let real = m.moved(|p| self.edit_real(p), 1.0 / z);
        let look = real.moved(|p| self.edit_shown(p), 1.0);
        self.edit_step();
        self.edit.edit.marks.push(Arc::new(real));
        look.draw(&mut self.edit.look);
        let c = self.edit.canvas;
        let r = m.bounds();
        let r = Rect::new(r.x - 1, r.y - 1 - c.y, r.w + 2, r.h + 2);
        let e = &mut self.edit;
        marks::show(&mut e.base, r, &e.look, (at.0, at.1 - c.y as f32), z);
        self.edit_bars();
    }
    fn edit_ratio(&self) -> f32 {
        let r = SHAPES[self.edit.shape].2;
        let (_, all) = self.edit_size();
        let (w, h) = marks::turned_size(all, self.edit.edit.turns);
        if r > 0.0 && w < h { 1.0 / r } else { r }
    }
    /// Everything looks different.
    fn edit_again(&mut self) {
        self.edit_look();
        self.edit_base();
        self.edit_bars();
        self.edit_canvas(None);
    }

    fn edit_do(&mut self, what: What) {
        match what {
            What::Close => self.edit_back(),
            What::Keep => {
                self.edit.asks = false;
                self.edit_bars();
            }
            What::Leave => self.edit_close(),
            What::Undo | What::Redo => {
                let now = (self.edit.edit.clone(), self.edit.long);
                let e = &mut self.edit;
                let (from, to) = if what == What::Undo {
                    (&mut e.past, &mut e.next)
                } else {
                    (&mut e.next, &mut e.past)
                };
                let Some((edit, long)) = from.pop() else {
                    return;
                };
                to.push(now);
                e.edit = edit;
                if e.long != long {
                    e.long = long;
                    std::mem::swap(&mut e.pic, &mut e.whole);
                }
                self.edit_again();
            }
            What::Tool(t) => {
                if self.edit.tool != t {
                    let cuts = self.edit.tool.is_none() || t.is_none();
                    self.edit.tool = t;
                    if cuts {
                        (self.edit.zoom, self.edit.pan) = (1.0, (0.0, 0.0));
                        return self.edit_again();
                    }
                    self.edit_bars();
                }
            }
            What::Color(i) => {
                self.edit.color = i;
                self.edit_bars();
            }
            What::Wide(i) => {
                self.edit.wide = i;
                self.edit_bars();
            }
            What::Turn => {
                self.edit_step();
                self.edit.edit.turns = (self.edit.edit.turns + 1) % 4;
                self.edit_again();
            }
            What::Shape(i) => {
                self.edit.shape = i;
                let f = shaped(self.edit_frame(), self.edit_ratio());
                if f != self.edit_frame() {
                    self.edit_step();
                    self.edit_set_frame(f);
                }
                self.edit_bars();
                self.edit_canvas(None);
            }
            What::Bars => {
                let (_, (w, h)) = self.edit_size();
                let (top, low) = (self.d.status as f32, h - self.nav() as f32);
                let f = [0.0, top, w, low];
                if self.edit.edit.crop != f && low > top {
                    self.edit_step();
                    (self.edit.edit.crop, self.edit.shape) = (f, 0);
                    self.edit_bars();
                    self.edit_canvas(None);
                }
            }
            What::Whole => {
                self.edit_step();
                let e = &mut self.edit;
                std::mem::swap(&mut e.pic, &mut e.whole);
                e.long = !e.long;
                if let Some(p) = &e.pic {
                    e.edit = Edit::new(p.w, p.h);
                }
                e.shape = 0;
                self.edit_again();
            }
            What::Copy => {
                if let Some(p) = self.edit.pic.clone() {
                    let e = self.edit.edit.clone();
                    self.edit_job(move || {
                        let s = e.finish(&p);
                        Finished::Copied(crate::screen::screenshot::png(&s).ok().map(Png::new))
                    });
                }
            }
            What::Delete => {
                if let Some(p) = self.edit.file.clone() {
                    if crate::native::storage::trash(&p).is_err() {
                        return self.edit_says("This picture can't be deleted");
                    }
                    self.note_gone(super::shade::SCREENSHOT_NOTE);
                    self.edit_close();
                }
            }
            What::Save => {
                if self.edit.past.is_empty() {
                    return self.edit_close();
                }
                if let Some(p) = self.edit.pic.clone() {
                    let (e, big, file) = (
                        self.edit.edit.clone(),
                        self.edit.big,
                        self.edit.file.clone(),
                    );
                    self.edit_job(move || Finished::Saved(save(&p, &e, big, file.as_deref())));
                    self.edit_bars();
                }
            }
        }
    }
}

fn around(a: Rect, b: Rect) -> Rect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Rect::new(
        x,
        y,
        (a.x + a.w).max(b.x + b.w) - x,
        (a.y + a.h).max(b.y + b.h) - y,
    )
}

/// The frame around what will be left, with a corner to hold at each corner.
fn frame(s: &mut Surface, f: Rect, k: f32, held: bool) {
    let px = |v: f32| (v * k).round().max(1.0) as i32;
    let white = color(0xffffff, 0.92);
    if held {
        let thin = color(0xffffff, 0.38);
        for i in 1..3 {
            s.fill(Rect::new(f.x + f.w * i / 3, f.y, px(0.7), f.h), thin);
            s.fill(Rect::new(f.x, f.y + f.h * i / 3, f.w, px(0.7)), thin);
        }
    }
    let line = px(1.2);
    s.fill(Rect::new(f.x, f.y, f.w, line), white);
    s.fill(Rect::new(f.x, f.y + f.h - line, f.w, line), white);
    s.fill(Rect::new(f.x, f.y + line, line, f.h - 2 * line), white);
    s.fill(
        Rect::new(f.x + f.w - line, f.y + line, line, f.h - 2 * line),
        white,
    );
    let (t, long) = (px(4.0), px(22.0).min(f.w / 2).min(f.h / 2));
    let full = 0xffff_ffff;
    for (right, low) in [(false, false), (true, false), (false, true), (true, true)] {
        let x = if right { f.x + f.w } else { f.x - t };
        let y = if low { f.y + f.h } else { f.y - t };
        let ax = if right { f.x + f.w + t - long } else { f.x - t };
        let ay = if low { f.y + f.h + t - long } else { f.y - t };
        s.fill(Rect::new(ax, y, long, t), full);
        s.fill(Rect::new(x, ay, t, long), full);
    }
    let (bar, thick) = (px(26.0), px(4.0));
    if f.w > 3 * bar {
        let x = f.x + (f.w - bar) / 2;
        s.fill(Rect::new(x, f.y - thick, bar, thick), full);
        s.fill(Rect::new(x, f.y + f.h, bar, thick), full);
    }
    if f.h > 3 * bar {
        let y = f.y + (f.h - bar) / 2;
        s.fill(Rect::new(f.x - thick, y, thick, bar), full);
        s.fill(Rect::new(f.x + f.w, y, thick, bar), full);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_follows_the_finger_and_stays_in_the_picture() {
        let (all, size) = ([0.0, 0.0, 100.0, 200.0], (100.0, 200.0));
        let go = |f, part, by, ratio| cut(f, part, by, ratio, size, 10.0);
        assert_eq!(
            go(all, (-1, -1), (20.0, 30.0), 0.0),
            [20.0, 30.0, 100.0, 200.0]
        );
        assert_eq!(go(all, (-1, -1), (-20.0, -30.0), 0.0), all);
        assert_eq!(go(all, (1, 0), (-500.0, 9.0), 0.0), [0.0, 0.0, 10.0, 200.0]);
        let f = [20.0, 20.0, 60.0, 60.0];
        assert_eq!(go(f, (0, 0), (90.0, -90.0), 0.0), [60.0, 0.0, 100.0, 40.0]);
        // With a shape it keeps that, whatever is pulled and wherever it ends.
        for part in [(1, 1), (-1, 1), (1, 0), (0, -1), (-1, -1)] {
            for by in [
                (13.0, -7.0),
                (-300.0, 300.0),
                (900.0, 900.0),
                (-900.0, -900.0),
                (0.5, 0.0),
            ] {
                for ratio in [1.0, 0.75, 16.0 / 9.0] {
                    let f = shaped(f, ratio);
                    let [a, b, c, d] = go(f, part, by, ratio);
                    assert!(a >= -0.01 && b >= -0.01 && c <= 100.01 && d <= 200.01);
                    let (w, h) = (c - a, d - b);
                    assert!(
                        (w / h - ratio).abs() < 0.01,
                        "{part:?} {by:?} {ratio}: {w} {h}"
                    );
                    assert!(w.min(h) >= 5.0, "{part:?} {by:?} {ratio}: {w} {h}");
                }
            }
        }
        assert_eq!(shaped(all, 1.0), [0.0, 50.0, 100.0, 150.0]);
    }

    #[test]
    fn a_large_photo_is_cut_where_the_small_one_was() {
        let mut e = Edit::new(100, 75);
        let all = enlarged(&e, 40.03, (4003, 3002));
        assert_eq!(all.crop, [0.0, 0.0, 4003.0, 3002.0]);
        e.crop = [10.0, 5.0, 50.0, 75.0];
        e.marks.push(Arc::new(Mark {
            tool: Tool::Pen,
            color: 0,
            width: 2.0,
            points: vec![(20.0, 30.0)],
            seed: 0,
        }));
        let b = enlarged(&e, 40.0, (4000, 3000));
        assert_eq!(b.crop, [400.0, 200.0, 2000.0, 3000.0]);
        assert_eq!(
            (b.marks[0].width, b.marks[0].points[0]),
            (80.0, (800.0, 1200.0))
        );
    }
}
