// SPDX-License-Identifier: AGPL-3.0-or-later
//! How large apps draw. A phone has whole steps, so that they draw exactly what is shown, unless somebody chose
//! another display size. That and a desktop have the scale that was set: apps that know the protocol for it are just as sharp there, the others are made smaller.

use super::*;
use crate::draw::fit::{self, Scale};
use wayland_protocols::wp::fractional_scale::v1::server::{
    wp_fractional_scale_manager_v1::{self, WpFractionalScaleManagerV1},
    wp_fractional_scale_v1::{self, WpFractionalScaleV1},
};
use wayland_protocols::wp::viewporter::server::{
    wp_viewport::{self, WpViewport},
    wp_viewporter::{self, WpViewporter},
};

pub(super) fn offer(dh: &DisplayHandle) {
    dh.create_global::<State, WpViewporter, ()>(1, ());
    dh.create_global::<State, WpFractionalScaleManagerV1, ()>(1, ());
}
bind!(WpViewporter, WpFractionalScaleManagerV1);

/// Which part of its picture a surface shows, and how large. Without a word about it, all of it, as it is.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct View {
    pub(super) from: Option<[f64; 4]>,
    pub(super) size: Option<(i32, i32)>,
}

impl Surf {
    pub(super) fn picture(&self) -> Option<&Picture> {
        self.buffer.as_ref().and_then(|b| b.data::<Picture>())
    }
    /// In the units apps use.
    pub(super) fn size(&self) -> (i32, i32) {
        let Some(p) = self.picture() else {
            return (0, 0);
        };
        match (self.view.size, self.view.from) {
            (Some(s), _) => s,
            (None, Some(f)) => (f[2] as i32, f[3] as i32),
            _ => (p.w / self.scale, p.h / self.scale),
        }
    }
    /// On the screen, in its pixels. `true` when those are the picture's own, so that it is only copied.
    pub(super) fn extent(&self, k: Scale) -> (i32, i32, bool) {
        let Some(p) = self.picture() else {
            return (0, 0, true);
        };
        let (w, h) = self.size();
        let (w, h) = (k.pixels(w), k.pixels(h));
        let same = if self.view.from.is_some() {
            false
        } else if self.view.size.is_none() && self.scale as f64 == k.get() {
            true
        } else {
            // Apps and we may round differently.
            (p.w - w).abs() <= 1 && (p.h - h).abs() <= 1
        };
        if same {
            (p.w, p.h, true)
        } else {
            (w, h, false)
        }
    }
    /// The part of the picture that is shown, in the picture's pixels.
    pub(super) fn part(&self, p: &Picture) -> [f64; 4] {
        let k = self.scale as f64;
        self.view
            .from
            .map_or([0.0, 0.0, p.w as f64, p.h as f64], |f| f.map(|v| v * k))
    }
}

impl Picture {
    /// As large as `to`.
    fn stretch(&self, on: &mut Surface, area: Rect, to: Rect, from: [f64; 4]) {
        self.with(|data, offset, stride| {
            let row = |y: usize| {
                let at = offset + y * stride;
                Some(data.get(at..at + self.w as usize * 4)?.as_chunks::<4>().0)
            };
            fit::stretch(on, area, to, row, (self.w, self.h), from, self.alpha);
        });
    }
}

impl State {
    /// Pixels per unit of the apps, for another monitor or another display size. `exact`: not in whole steps, also
    /// without a desktop. The windows hear their new size with the next `set_area`.
    pub fn set_scale(&mut self, k: f32, exact: bool) {
        let was = self.k;
        (self.wish, self.exact) = (k, exact);
        self.rescale();
        self.scaled |= self.k != was;
    }
    pub(super) fn rescale(&mut self) {
        let k = if self.desktop || self.exact {
            Scale::exact(self.wish)
        } else {
            Scale::whole(self.wish)
        };
        if k == self.k {
            return;
        }
        self.k = k;
        self.scalers.retain(|s| s.is_alive());
        for s in &self.scalers {
            s.preferred_scale(k.in_120ths());
        }
        self.outputs.retain(|o| o.is_alive());
        for o in &self.outputs {
            self.describe(o);
        }
    }

    /// One surface, cut to `d`.
    pub(super) fn blit_surf(&self, on: &mut Surface, d: Rect, id: &ObjectId, x: i32, y: i32) {
        let Some(s) = self.surfs.get(id) else { return };
        let Some(p) = s.picture() else { return };
        if let Source::Chip(b) = &p.source {
            let (w, h, same) = s.extent(self.k);
            let from = if same {
                [0.0, 0.0, p.w as f64, p.h as f64]
            } else {
                s.part(p)
            };
            return self.fetch(on, b, d, Rect::new(x, y, w, h), from);
        }
        match s.extent(self.k) {
            (_, _, true) => p.blit(on, d, x, y),
            (w, h, _) => p.stretch(on, d, Rect::new(x, y, w, h), s.part(p)),
        }
    }

    /// Where something that changed is on the screen, when the surface is at `all`. `own`: in the picture's own pixels.
    pub(super) fn changed(&self, s: &Surf, d: Rect, own: bool, all: Rect) -> Rect {
        let Some(p) = s.picture().filter(|_| s.view.from.is_none()) else {
            return all;
        };
        let (kx, ky) = if own {
            (
                all.w as f64 / p.w.max(1) as f64,
                all.h as f64 / p.h.max(1) as f64,
            )
        } else {
            (self.k.get(), self.k.get())
        };
        // Beside it, something is mixed in when the size isn't the same.
        let more = if own && kx == 1.0 && ky == 1.0 {
            0.0
        } else {
            1.0
        };
        let (l, t) = (
            (d.x as f64 * kx - more).floor(),
            (d.y as f64 * ky - more).floor(),
        );
        let r = ((d.x as f64 + d.w as f64) * kx + more).ceil();
        let b = ((d.y as f64 + d.h as f64) * ky + more).ceil();
        let (l, t) = (l.clamp(0.0, all.w as f64), t.clamp(0.0, all.h as f64));
        let (r, b) = (r.clamp(l, all.w as f64), b.clamp(t, all.h as f64));
        Rect::new(
            all.x + l as i32,
            all.y + t as i32,
            (r - l) as i32,
            (b - t) as i32,
        )
    }
}

// --- the protocols ----------------------------------------------------------

impl Dispatch<WpViewporter, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &WpViewporter,
        r: wp_viewporter::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let wp_viewporter::Request::GetViewport { id, surface } = r {
            init.init(id, surface.id());
        }
    }
}
impl Dispatch<WpViewport, ObjectId> for State {
    fn request(
        st: &mut State,
        _: &Client,
        v: &WpViewport,
        r: wp_viewport::Request,
        on: &ObjectId,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
        let Some(s) = st.surfs.get_mut(on) else {
            return;
        };
        let bad = |what| v.post_error(wp_viewport::Error::BadValue, what);
        match r {
            wp_viewport::Request::SetSource {
                x,
                y,
                width,
                height,
            } => {
                let f = [x, y, width, height];
                if f == [-1.0; 4] {
                    s.pending.from = Some(None);
                } else if x < 0.0 || y < 0.0 || width <= 0.0 || height <= 0.0 {
                    bad("no such part of a picture");
                } else {
                    s.pending.from = Some(Some(f));
                }
            }
            wp_viewport::Request::SetDestination { width, height } => {
                if (width, height) == (-1, -1) {
                    s.pending.size = Some(None);
                } else if width <= 0 || height <= 0 {
                    bad("no such size");
                } else {
                    s.pending.size = Some(Some((width.min(1 << 14), height.min(1 << 14))));
                }
            }
            wp_viewport::Request::Destroy => {
                (s.pending.from, s.pending.size) = (Some(None), Some(None));
            }
            _ => {}
        }
    }
}
impl Dispatch<WpFractionalScaleManagerV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &WpFractionalScaleManagerV1,
        r: wp_fractional_scale_manager_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        if let wp_fractional_scale_manager_v1::Request::GetFractionalScale { id, .. } = r {
            let s = init.init(id, ());
            s.preferred_scale(st.k.in_120ths());
            st.scalers.push(s);
        }
    }
}
impl Dispatch<WpFractionalScaleV1, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &WpFractionalScaleV1,
        _: wp_fractional_scale_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
    fn destroyed(st: &mut State, _: ClientId, s: &WpFractionalScaleV1, _: &()) {
        st.scalers.retain(|o| o != s);
    }
}
