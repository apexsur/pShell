// SPDX-License-Identifier: AGPL-3.0-or-later
//! The chip takes the home screen and blurs it, for behind the app list. That needs OpenGL ES 3.
//!
//! It is the glass of pshell-kit's `draw/frost.rs`, in three steps, with the same numbers but from 0 to 1: squares of
//! n by n pixels, each as one; a Gauss along the rows, one along the columns, and the tint; and large again.

use super::*;
use crate::launcher::Snap;
use std::time::Instant;

functions!(More, c"libGLESv2.so.2", {
    four = c"glUniform4f": fn(c_int, f32, f32, f32, f32);
});

const HALF: c_uint = 0x140b;
const RGBA16F: c_int = 0x881a;

const CORNERS: &CStr = c"#version 300 es
layout(location = 0) in vec4 v;
void main() { gl_Position = vec4(v.xy, 0.0, 1.0); }";
/// Squares of n by n pixels, each as one.
const SMALL: &CStr = c"#version 300 es
precision highp float;
uniform sampler2D picture;
uniform vec4 room;
out vec4 color;
void main() {
    int n = int(room.z);
    ivec2 from = ivec2(gl_FragCoord.xy) * n;
    ivec2 to = min(from + n, ivec2(room.xy));
    vec4 sum = vec4(0.0);
    for (int y = from.y; y < to.y; y++)
        for (int x = from.x; x < to.x; x++)
            sum += texelFetch(picture, ivec2(x, y), 0);
    color = sum / float((to.x - from.x) * (to.y - from.y));
}";
/// A Gauss along the rows and one along the columns, and after that the tint.
const GAUSS: &CStr = c"#version 300 es
precision highp float;
uniform sampler2D picture;
uniform vec4 room;
uniform vec4 look;
uniform vec4 tint;
out vec4 color;
const vec3 GREY = vec3(0.2126, 0.7152, 0.0722);
vec4 tinted(vec4 p) {
    float grey = dot(p.rgb, GREY);
    vec3 far = p.rgb - grey;
    float room = 1e9;
    for (int c = 0; c < 3; c++)
        room = min(room, abs(far[c]) < 0.00004 ? 99.0 : (far[c] > 0.0 ? p.a - grey : -grey) / far[c]);
    float more = look.y - 1.0;
    float left = max(room - 1.0, 0.0);
    if (more > 0.0)
        more *= left / max(pow(more * more * more + left * left * left, 1.0 / 3.0), 0.001);
    float off = grey - dot(tint.rgb, GREY);
    float cover = tint.a + (1.0 - tint.a) * look.z * off * off;
    return vec4(mix(grey + far * (1.0 + more), tint.rgb, cover), mix(p.a, 1.0, cover));
}
void main() {
    ivec2 at = ivec2(gl_FragCoord.xy);
    ivec2 step = ivec2(room.zw);
    int here = at.x * step.x + at.y * step.y;
    int all = int(room.x) * step.x + int(room.y) * step.y;
    int far = int(ceil(look.x * 3.0));
    vec4 sum = vec4(0.0);
    float parts = 0.0;
    for (int i = max(-far, -here); i <= min(far, all - 1 - here); i++) {
        float k = exp(-float(i * i) / (2.0 * look.x * look.x));
        sum += texelFetch(picture, at + step * i, 0) * k;
        parts += k;
    }
    color = sum / parts;
    if (look.w > 0.0) color = tinted(color);
}";
/// Large again, rounded only here, with the grain. Blue goes first.
const GLASS: &CStr = c"#version 300 es
precision highp float;
uniform sampler2D picture;
uniform vec4 room;
out vec4 color;
void main() {
    vec2 at = gl_FragCoord.xy - vec2(0.0, room.z);
    uint x = uint(at.x), y = uint(at.y), v = 0u;
    for (uint bit = 0u; bit < 3u; bit++)
        v = v << 2 | ((x ^ y) >> bit & 1u) << 1 | (y >> bit & 1u);
    vec4 c = texture(picture, at / room.xy) * 255.0 + (float(v) + 0.5) / 64.0;
    color = (min(floor(c), 255.0) / 255.0).bgra;
}";

/// A texture that this draws into, and its size.
#[derive(Clone, Copy)]
struct Room {
    texture: c_uint,
    w: i32,
    h: i32,
}

pub(super) struct Blur {
    more: More,
    small: c_uint,
    gauss: c_uint,
    glass: c_uint,
    target: c_uint,
    /// Two small pictures with fractions, for one size of the screen.
    rooms: Option<[Room; 2]>,
}

fn program(gl: &Gl, fragment: &CStr) -> Result<c_uint, String> {
    // SAFETY: the context is current, and every pointer is to something that outlives its call.
    unsafe {
        let program = (gl.program)();
        for (kind, text) in [(0x8b31, CORNERS), (0x8b30, fragment)] {
            let s = (gl.shader)(kind);
            (gl.source)(s, 1, &text.as_ptr(), std::ptr::null());
            (gl.compile)(s);
            (gl.attach)(program, s);
        }
        (gl.link)(program);
        let mut ok = 0;
        (gl.program_state)(program, 0x8b82, &mut ok);
        (ok != 0)
            .then_some(program)
            .ok_or("a shader doesn't work".into())
    }
}

/// A picture with fractions, and nothing in it yet.
fn room(gl: &Gl, w: i32, h: i32) -> Room {
    let mut texture = 0;
    // SAFETY: the context is current. Without a picture, the memory is only set aside.
    unsafe {
        (gl.textures)(1, &mut texture);
        (gl.bind)(TEXTURE, texture);
        for (k, v) in [
            (0x2802, 0x812f),
            (0x2803, 0x812f),
            (0x2801, LINEAR),
            (0x2800, LINEAR),
        ] {
            (gl.parameter)(TEXTURE, k, v);
        }
        let none = std::ptr::null();
        (gl.image)(TEXTURE, 0, RGBA16F, w, h, 0, RGBA, HALF, none);
    }
    Room { texture, w, h }
}

impl Blur {
    pub(super) fn new(g: &Gpu) -> Result<Blur, String> {
        let gl = &g.gl;
        let mut target = 0;
        let test = room(gl, 4, 4);
        // SAFETY: the context is current, and the texture is ours and given back once.
        let good = unsafe {
            (gl.targets)(1, &mut target);
            (gl.target)(TARGET, target);
            (gl.target_on)(TARGET, 0x8ce0, TEXTURE, test.texture, 0);
            let good = (gl.target_state)(TARGET) == 0x8cd5;
            (gl.target)(TARGET, 0);
            (gl.textures_gone)(1, &test.texture);
            (gl.error)();
            good
        };
        if !good {
            return Err("the chip can't draw fractions".into());
        }
        Ok(Blur {
            more: More::load()?,
            small: program(gl, SMALL)?,
            gauss: program(gl, GAUSS)?,
            glass: program(gl, GLASS)?,
            target,
            rooms: None,
        })
    }

    /// One step: makes some rows of a picture from another.
    fn pass(
        &self,
        gl: &Gl,
        program: c_uint,
        (from, to): (Room, Room),
        (top, rows): (i32, i32),
        with: &[(&CStr, [f32; 4])],
    ) {
        // One triangle that is larger than the picture.
        let v: [f32; 12] = [-1., -1., 0., 0., 3., -1., 0., 0., -1., 3., 0., 0.];
        // SAFETY: the context is current, names end with a zero, textures are ours, and the corners are read before
        // the call that draws returns.
        unsafe {
            (gl.target_on)(TARGET, 0x8ce0, TEXTURE, to.texture, 0);
            (gl.viewport)(0, top, to.w, rows);
            (gl.disable)(BLEND);
            (gl.use_program)(program);
            for (name, v) in with {
                let at = (gl.uniform)(program, name.as_ptr());
                (self.more.four)(at, v[0], v[1], v[2], v[3]);
            }
            (gl.bind)(TEXTURE, from.texture);
            (gl.pointer)(0, 4, FLOAT, 0, 0, v.as_ptr().cast());
            (gl.draw)(4, 0, 3);
        }
    }
}

impl Gpu {
    /// Whether [`Gpu::draw`] fills the Behind layer itself.
    pub fn blurs(&self) -> bool {
        self.blur.is_some()
    }

    /// Fills that layer when the launcher wants it anew.
    pub(super) fn snap(&mut self, l: &mut Launcher) {
        if l.snap.as_ref().is_none_or(|s| s.drawn.is_some()) {
            return;
        }
        let (w, h) = {
            let s = &l.layers[Id::Behind as usize].s;
            (s.w, s.h)
        };
        // One that is too large for a single texture is the processor's.
        let Some(mut blur) = self.blur.take_if(|_| h <= self.most && w <= self.most) else {
            l.snap_here();
            return;
        };
        if let Some(mut snap) = l.snap.take() {
            self.draw_snap(l, &snap, &mut blur, (w, h));
            snap.drawn = Some(Instant::now());
            l.snap = Some(snap);
        }
        self.blur = Some(blur);
    }

    /// Like [`Gpu::blends`], for the program that has no opacity.
    fn mixes(&self, on: bool) {
        // SAFETY: the context is current.
        unsafe { (if on { self.gl.enable } else { self.gl.disable })(BLEND) };
    }

    /// The texture of the Behind layer, for the chip to draw into.
    fn behind(&mut self, w: i32, h: i32) -> Room {
        let (gl, t) = (&self.gl, &mut self.layers[Id::Behind as usize]);
        if let (true, true, Some(tile)) = (t.drawn, t.size == (w, h), t.tiles.first()) {
            return Room {
                texture: tile.texture,
                w,
                h,
            };
        }
        Self::forget(gl, t);
        let mut texture = 0;
        // SAFETY: the context is current. Without a picture, the memory is only set aside.
        unsafe {
            (gl.textures)(1, &mut texture);
            (gl.bind)(TEXTURE, texture);
            for (k, v) in [
                (0x2802, 0x812f),
                (0x2803, 0x812f),
                (0x2801, NEAREST),
                (0x2800, NEAREST),
                (0x8e42, 0x1905), // red is where blue is
                (0x8e44, 0x1903), // and the other way round
            ] {
                (gl.parameter)(TEXTURE, k, v);
            }
            let none = std::ptr::null();
            (gl.image)(TEXTURE, 0, RGBA as c_int, w, h, 0, RGBA, BYTE, none);
        }
        let on = Rect::new(0, 0, w, h);
        t.tiles.push(Tile { texture, on });
        (t.size, t.drawn) = ((w, h), true);
        Room { texture, w, h }
    }

    fn draw_snap(&mut self, l: &mut Launcher, snap: &Snap, blur: &mut Blur, (w, all): (i32, i32)) {
        for p in &snap.puts {
            self.upload(l, p.id as usize);
        }
        l.layers[Id::Behind as usize].damage.clear();
        let t = self.behind(w, all);
        let h = all / 2;
        // The home screen, in the upper half. In a texture the first row is the lowest one, so it is drawn upside
        // down, and with the program that turns the colours round.
        let window = self.size;
        // SAFETY: the context is current, and the texture ours.
        unsafe {
            (self.gl.target)(TARGET, blur.target);
            (self.gl.target_on)(TARGET, 0x8ce0, TEXTURE, t.texture, 0);
            (self.gl.clear)(0x4000);
            (self.gl.viewport)(0, 0, w, h);
            (self.gl.use_program)(self.swapped);
        }
        (self.size, self.under) = ((w, h), true);
        let turn = Turn {
            n: 0,
            on: Rect::new(0, 0, w, h),
        };
        for p in &snap.puts {
            self.mixes(!l.solid(p.id));
            self.put(&turn, p);
        }

        let look = &snap.look;
        let spread = look.spread.max(1.0);
        let n = ((spread / 6.0) as i32).max(1);
        let (sw, sh) = ((w + n - 1) / n, (h + n - 1) / n);
        let gl = &self.gl;
        let [a, b] = match blur.rooms {
            Some(r) if (r[0].w, r[0].h) == (sw, sh) => r,
            old => {
                for r in old.into_iter().flatten() {
                    // SAFETY: the context is current, and this texture is ours.
                    unsafe { (gl.textures_gone)(1, &r.texture) };
                }
                *blur.rooms.insert([room(gl, sw, sh), room(gl, sw, sh)])
            }
        };
        let (sigma, sw, sh_f) = (spread / n as f32, sw as f32, sh as f32);
        let how = |last: f32| (c"look", [sigma, look.saturate, look.calm, last]);
        let own = [16, 8, 0].map(|at| (look.tint >> at & 255) as f32 / 255.0);
        let tint = (c"tint", [own[0], own[1], own[2], look.cover]);
        let along = |x: f32, y: f32| (c"room", [sw, sh_f, x, y]);
        let part = (c"room", [w as f32, h as f32, n as f32, 0.0]);
        blur.pass(gl, blur.small, (t, a), (0, sh), &[part]);
        let across = [along(1.0, 0.0), how(0.0), tint];
        blur.pass(gl, blur.gauss, (a, b), (0, sh), &across);
        let down = [along(0.0, 1.0), how(1.0), tint];
        blur.pass(gl, blur.gauss, (b, a), (0, sh), &down);
        let large = [sw * n as f32, sh_f * n as f32, h as f32, 0.0];
        blur.pass(gl, blur.glass, (a, t), (h, h), &[(c"room", large)]);

        // The buttons over it.
        let r = snap.strip;
        if !r.empty() {
            let mut s = Surface::new(r.w, r.h);
            s.draw(&l.layers[Id::Behind as usize].s, r, 0, 0, 1.0);
            let mut strip = Texture::default();
            Self::fit(gl, self.most, &mut strip, &s);
            Self::send(gl, self.rows, &strip, &s, s.bounds());
            // SAFETY: the context is current.
            unsafe {
                (gl.viewport)(0, 0, w, all);
                (gl.use_program)(self.swapped);
            }
            self.size = (w, all);
            self.mixes(true);
            for tile in &strip.tiles {
                let (x, y) = ((r.x + tile.on.x) as f32, (r.y + tile.on.y) as f32);
                let (e, d) = (x + tile.on.w as f32, y + tile.on.h as f32);
                let corners = [(x, y), (e, y), (x, d), (e, d)];
                self.quad(tile.texture, corners, [0.0, 0.0, 1.0, 1.0], false);
            }
            Self::forget(&self.gl, &mut strip);
        }
        (self.size, self.under) = (window, false);
        // SAFETY: the context is current. All is as frames want it again.
        unsafe {
            (self.gl.target)(TARGET, 0);
            (self.gl.use_program)(self.program);
            (self.gl.viewport)(0, 0, window.0, window.1);
        }
    }

    /// Reads what the chip has of that layer, for the processor.
    pub fn fetch_behind(&mut self, l: &mut Launcher) {
        self.wake();
        let (s, t) = (
            &mut l.layers[Id::Behind as usize].s,
            &self.layers[Id::Behind as usize],
        );
        let (Some(tile), Some(blur), true) = (t.tiles.first(), &self.blur, t.drawn) else {
            return;
        };
        if t.size != (s.w, s.h) || s.px.len() < s.w as usize * s.h as usize {
            return;
        }
        // SAFETY: the context is current, the texture ours, and the picture has room for all of it.
        unsafe {
            (self.gl.target)(TARGET, blur.target);
            (self.gl.target_on)(TARGET, 0x8ce0, TEXTURE, tile.texture, 0);
            let px = s.px.as_mut_ptr().cast();
            (self.gl.read)(0, 0, s.w, s.h, RGBA, BYTE, px);
            (self.gl.target)(TARGET, 0);
        }
        l.snap = None;
    }
}
