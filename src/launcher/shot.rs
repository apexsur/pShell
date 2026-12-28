// SPDX-License-Identifier: AGPL-3.0-or-later
//! A picture of the screen that was just taken: it shrinks into the corner, waits there for a moment, and opens
//! in the editor when it is tapped.

use super::*;
use std::path::PathBuf;
use std::sync::Arc;

pub(super) struct Shot {
    pub(super) pic: Option<Arc<Surface>>,
    /// The page that was in front from its top to its end, when more of it exists than was on the screen.
    whole: Option<Arc<Surface>>,
    /// Where it was saved, once it was.
    path: Option<PathBuf>,
    /// Where it comes from and where it goes, how far it is, and that it goes into the editor.
    a: [f32; 4],
    b: [f32; 4],
    fly: Spring,
    pub(super) grows: bool,
    /// How far a finger pushed it aside, and that it goes on by itself.
    push: Spring,
    leaves: bool,
    from: Option<(f32, f32)>,
    until: f64,
}
impl Default for Shot {
    fn default() -> Self {
        Shot {
            pic: None,
            whole: None,
            path: None,
            a: [0.0; 4],
            b: [0.0; 4],
            fly: Spring::new(1.0, 13.0, 0.001),
            grows: false,
            push: Spring::new(0.0, 18.0, 0.5),
            leaves: false,
            from: None,
            until: 0.0,
        }
    }
}

/// The same picture, small. Half as large again and again, so that nothing is left out.
fn small(s: &Surface, w: i32, h: i32) -> Surface {
    let mut now = None::<Surface>;
    loop {
        let s = now.as_ref().unwrap_or(s);
        if s.w < 2 * w || s.h < 2 * h {
            return s.shrunk(w, h);
        }
        now = Some(s.shrunk(s.w / 2, s.h / 2));
    }
}

impl Launcher {
    /// Room around it for its shadow.
    fn shot_room(&self) -> i32 {
        self.px(18.0)
    }

    /// The user took a picture of the screen. It is not saved yet.
    pub fn shot_taken(&mut self, pic: &Arc<Surface>) {
        self.sound("camera-shutter");
        self.dismiss_screenshot_popup();
        if self.edit.on {
            return; // of the editor itself: that is where it stays
        }
        let k = self.k;
        let long = self.w.max(self.h) as f32 * 0.24;
        let z = long / pic.w.max(pic.h).max(1) as f32;
        let (w, h) = ((pic.w as f32 * z) as i32, (pic.h as f32 * z) as i32);
        let (m, edge) = (self.shot_room(), self.px(3.0));
        let mut s = Surface::new(w + 2 * m, h + 2 * m);
        let r = Rect::new(m, m, w, h);
        let rim = Rect::new(m - edge, m - edge, w + 2 * edge, h + 2 * edge);
        s.soft_shadow(rim, 17.0 * k, 11.0 * k, self.px(3.0), 0.5);
        s.round(rim, 17.0 * k, 0xffff_ffff);
        let mut face = small(pic, w, h);
        face.cut_corners(face.bounds(), 14.0 * k);
        s.draw(&face, face.bounds(), r.x, r.y, 1.0);
        self.layers[Id::Shot as usize].set(s);
        let gap = 16.0 * k;
        let mut fly = Spring::new(0.0, 12.0, 0.001).bouncy(0.86);
        fly.go(1.0, 0.0);
        self.shot = Shot {
            pic: Some(pic.clone()),
            whole: self.whole_page(pic).map(Arc::new),
            a: [0.0, 0.0, self.w as f32, self.h as f32],
            b: [
                gap,
                (self.h - self.nav() - h) as f32 - gap,
                w as f32,
                h as f32,
            ],
            fly,
            until: self.clock + 5.5,
            ..Default::default()
        };
    }

    /// Where it was saved. The editor may have it already.
    pub(super) fn shot_kept(&mut self, path: &std::path::Path) {
        if self.shot.pic.is_some() {
            self.shot.path = Some(path.into());
        }
        self.edit_file_is(path);
    }

    pub(super) fn shot_away(&mut self) {
        if self.shot.pic.is_some() {
            self.shot = Shot::default();
            self.layers[Id::Shot as usize].set(Surface::new(1, 1));
        }
    }

    /// Where the picture itself is now.
    fn shot_now(&self) -> [f32; 4] {
        let (s, p) = (&self.shot, self.shot.fly.x);
        let mut r: [f32; 4] = std::array::from_fn(|i| s.a[i] + (s.b[i] - s.a[i]) * p);
        r[0] += s.push.x;
        r
    }
    pub(super) fn shot_put(&self) -> Option<Put> {
        self.shot.pic.as_ref()?;
        if self.shade.open.x > 0.0 || self.lock.on {
            return None;
        }
        let [x, y, w, h] = self.shot_now();
        let (b, m) = (
            self.layers[Id::Shot as usize].s.bounds(),
            self.shot_room() as f32,
        );
        let (mx, my) = (
            m * w / (b.w as f32 - 2.0 * m).max(1.0),
            m * h / (b.h as f32 - 2.0 * m).max(1.0),
        );
        let to = [x - mx, y - my, w + 2.0 * mx, h + 2.0 * my];
        moves::scaled(Id::Shot, b, to, Rect::new(0, 0, self.w, self.h))
    }

    /// A finger there is for it.
    pub(super) fn shot_has(&self, x: f32, y: f32) -> bool {
        let [l, t, w, h] = self.shot_now();
        self.shot_put().is_some()
            && !self.shot.grows
            && !self.shot.leaves
            && (l..l + w).contains(&x)
            && (t..t + h).contains(&y)
    }
    pub(super) fn shot_touch(&mut self, what: Touch, x: f32, y: f32) {
        let (k, clock) = (self.k, self.clock);
        let s = &mut self.shot;
        match what {
            Touch::Down => s.from = Some((x, y)),
            Touch::Move => {
                if let Some((x0, _)) = s.from {
                    // There is only one way out.
                    let dx = x - x0;
                    s.push.jump(if dx < 0.0 { dx } else { dx * 0.12 });
                }
            }
            _ => {
                let Some((x0, y0)) = s.from.take() else {
                    return;
                };
                s.until = clock + 3.0;
                if s.push.x < -24.0 * k {
                    self.shot_leaves();
                } else if what == Touch::Up && (x - x0).hypot(y - y0) < 12.0 * k {
                    self.edit_shot();
                } else {
                    s.push.go(0.0, 0.0);
                }
            }
        }
    }
    fn shot_leaves(&mut self) {
        let s = &mut self.shot;
        s.leaves = true;
        s.push.go(-(s.b[0] + s.b[2] + 30.0 * self.k), s.push.v);
    }

    /// Into the editor, where it grows to its place.
    fn edit_shot(&mut self) {
        let a = self.shot_now();
        let Some(pic) = self.shot.pic.clone() else {
            return;
        };
        let (path, whole) = (self.shot.path.take(), self.shot.whole.take());
        self.shot.grows = true;
        self.edit_open(Some(pic), path, whole);
        let to = self.edit_place();
        let s = &mut self.shot;
        (s.a, s.b) = (a, to);
        s.fly = Spring::new(0.0, 14.0, 0.001);
        s.fly.go(1.0, 0.0);
        s.push.jump(0.0);
    }

    pub(super) fn shot_tick(&mut self, dt: f32) -> bool {
        if self.shot.pic.is_none() {
            return false;
        }
        let s = &mut self.shot;
        s.fly.step(dt);
        s.push.step(dt);
        if s.grows {
            if !s.fly.moving() {
                self.shot_away();
                self.edit_canvas(None);
            }
        } else if s.leaves {
            if !s.push.moving() {
                self.shot_away();
            }
        } else if s.from.is_none() && self.clock > s.until {
            self.shot_leaves();
        }
        true
    }

    /// The page in front as a whole, if there is more of it than the screen shows.
    fn whole_page(&self, pic: &Surface) -> Option<Surface> {
        if !self.settled() || self.desk.on || self.keys.up.x > 0.0 {
            return None;
        }
        let (v, long) = self.settings_whole().or_else(|| self.host_whole())?;
        // Beside another list, only a part of the screen would go on.
        if long <= v.h || v.w < self.w * 3 / 4 || (pic.w, pic.h) != (self.w, self.h) {
            return None;
        }
        let end = v.y + v.h;
        let mut s = Surface::new(self.w, v.y + long + self.h - end);
        s.clear(s.bounds(), self.background());
        s.draw(pic, Rect::new(0, 0, self.w, v.y), 0, 0, 1.0);
        let list = &self.layers[Id::List as usize].s;
        s.draw(list, Rect::new(0, 0, v.w, long), v.x, v.y, 1.0);
        s.draw(
            pic,
            Rect::new(0, end, self.w, self.h - end),
            0,
            v.y + long,
            1.0,
        );
        Some(s)
    }
}
