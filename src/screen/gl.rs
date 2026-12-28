// SPDX-License-Identifier: AGPL-3.0-or-later
//! The graphics chip puts the layers together: each is a texture, of which only what changed is sent again. What
//! apps drew on the chip themselves goes into the texture of the app layer without passing the processor.

use crate::draw::surface::{Rect, Surface};
use crate::launcher::{Id, LAYERS, Launcher, Layer, Put, Snap};
use crate::screen::wl::dma::{Dma, Job, Offer, Source};
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::os::fd::AsRawFd;
use std::sync::{Arc, Weak};
use std::time::Instant;

type Ptr = *mut c_void;
type Enum = u32;

/// Functions of a library, found while running, so that the shell also starts where there is none.
macro_rules! functions {
    ($name:ident: $($f:ident = $sym:literal ($($t:ty),*) $(-> $r:ty)?;)*) => {
        struct $name { $($f: unsafe extern "C" fn($($t),*) $(-> $r)?),* }
        impl $name {
            fn load(find: impl Fn(&CStr) -> Ptr) -> Result<$name, String> {
                Ok($name { $($f: {
                    let p = find($sym);
                    if p.is_null() {
                        return Err(format!("no {}", $sym.to_string_lossy()));
                    }
                    // SAFETY: the library's function of this name has this type.
                    unsafe { std::mem::transmute::<Ptr, unsafe extern "C" fn($($t),*) $(-> $r)?>(p) }
                }),* })
            }
        }
    };
}

functions! { Window:
    create = c"wl_egl_window_create" (Ptr, i32, i32) -> Ptr;
    resize = c"wl_egl_window_resize" (Ptr, i32, i32, i32, i32);
    destroy = c"wl_egl_window_destroy" (Ptr);
}
functions! { Egl:
    proc = c"eglGetProcAddress" (*const c_char) -> Ptr;
    display = c"eglGetPlatformDisplay" (Enum, Ptr, *const isize) -> Ptr;
    initialize = c"eglInitialize" (Ptr, *mut i32, *mut i32) -> u32;
    terminate = c"eglTerminate" (Ptr) -> u32;
    bind_api = c"eglBindAPI" (Enum) -> u32;
    configs = c"eglChooseConfig" (Ptr, *const i32, *mut Ptr, i32, *mut i32) -> u32;
    config = c"eglGetConfigAttrib" (Ptr, Ptr, i32, *mut i32) -> u32;
    context = c"eglCreateContext" (Ptr, Ptr, Ptr, *const i32) -> Ptr;
    surface = c"eglCreateWindowSurface" (Ptr, Ptr, Ptr, *const i32) -> Ptr;
    current = c"eglMakeCurrent" (Ptr, Ptr, Ptr, Ptr) -> u32;
    interval = c"eglSwapInterval" (Ptr, i32) -> u32;
    swap = c"eglSwapBuffers" (Ptr, Ptr) -> u32;
    error = c"eglGetError" () -> i32;
}
functions! { Images:
    formats = c"eglQueryDmaBufFormatsEXT" (Ptr, i32, *mut i32, *mut i32) -> u32;
    modifiers = c"eglQueryDmaBufModifiersEXT" (Ptr, i32, i32, *mut u64, *mut u32, *mut i32) -> u32;
    attrib = c"eglQueryDisplayAttribEXT" (Ptr, i32, *mut isize) -> u32;
    device = c"eglQueryDeviceStringEXT" (Ptr, i32) -> *const c_char;
    create = c"eglCreateImageKHR" (Ptr, Ptr, Enum, Ptr, *const i32) -> Ptr;
    destroy = c"eglDestroyImageKHR" (Ptr, Ptr) -> u32;
    target = c"glEGLImageTargetTexture2DOES" (Enum, Ptr);
}
functions! { Gles:
    get_string = c"glGetString" (Enum) -> *const c_char;
    get_error = c"glGetError" () -> Enum;
    create_shader = c"glCreateShader" (Enum) -> u32;
    shader_source = c"glShaderSource" (u32, i32, *const *const c_char, *const i32);
    compile = c"glCompileShader" (u32);
    create_program = c"glCreateProgram" () -> u32;
    attach = c"glAttachShader" (u32, u32);
    link = c"glLinkProgram" (u32);
    program_iv = c"glGetProgramiv" (u32, Enum, *mut i32);
    use_program = c"glUseProgram" (u32);
    location = c"glGetUniformLocation" (u32, *const c_char) -> i32;
    uniform_4f = c"glUniform4f" (i32, f32, f32, f32, f32);
    uniform_1i = c"glUniform1i" (i32, i32);
    gen_textures = c"glGenTextures" (i32, *mut u32);
    delete_textures = c"glDeleteTextures" (i32, *const u32);
    bind_texture = c"glBindTexture" (Enum, u32);
    tex_parameter = c"glTexParameteri" (Enum, Enum, i32);
    tex_image = c"glTexImage2D" (Enum, i32, i32, i32, i32, i32, Enum, Enum, *const c_void);
    tex_sub_image = c"glTexSubImage2D" (Enum, i32, i32, i32, i32, i32, Enum, Enum, *const c_void);
    pixel_store = c"glPixelStorei" (Enum, i32);
    gen_framebuffers = c"glGenFramebuffers" (i32, *mut u32);
    bind_framebuffer = c"glBindFramebuffer" (Enum, u32);
    framebuffer_texture = c"glFramebufferTexture2D" (Enum, Enum, Enum, u32, i32);
    status = c"glCheckFramebufferStatus" (Enum) -> Enum;
    read_pixels = c"glReadPixels" (i32, i32, i32, i32, Enum, Enum, *mut c_void);
    viewport = c"glViewport" (i32, i32, i32, i32);
    scissor = c"glScissor" (i32, i32, i32, i32);
    enable = c"glEnable" (Enum);
    disable = c"glDisable" (Enum);
    blend = c"glBlendFunc" (Enum, Enum);
    color_mask = c"glColorMask" (u8, u8, u8, u8);
    clear_color = c"glClearColor" (f32, f32, f32, f32);
    clear = c"glClear" (Enum);
    draw_arrays = c"glDrawArrays" (Enum, i32, i32);
}

const TEXTURE: Enum = 0x0de1;
const FRAMEBUFFER: Enum = 0x8d40;
const RGBA: Enum = 0x1908;
const BYTES: Enum = 0x1401;
const BLEND: Enum = 0x0be2;
const SCISSOR: Enum = 0x0c11;
const UNPACK_ROW: Enum = 0x0cf2;
const PACK_ROW: Enum = 0x0d02;

const VERTEX: &CStr = c"#version 300 es
uniform vec4 to;
uniform vec4 from;
out vec2 at;
void main() {
    vec2 k = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    at = mix(from.xy, from.zw, k);
    gl_Position = vec4(mix(to.xy, to.zw, k), 0.0, 1.0);
}";
/// Our own pictures have blue first, and so has the texture of a layer. Textures of ours are read the other way
/// round; `turned` is for writing into one.
const FRAGMENT: &CStr = c"#version 300 es
precision highp float;
uniform sampler2D picture;
uniform bool turned;
in vec2 at;
out vec4 color;
void main() {
    vec4 c = texture(picture, at);
    color = turned ? c.bgra : c;
}";

/// The glass of `draw/frost.rs`, in three steps. There is what each of them is for; the numbers are the same, but
/// go from 0 to 1. First squares of n by n pixels, each as one.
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
/// Then a Gauss along the rows and one along the columns, and after that the tint.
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
/// And large again, rounded only here, with the grain. Blue goes first.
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
const CORNERS: &CStr = c"#version 300 es
void main() {
    gl_Position = vec4(float(gl_VertexID & 1) * 4.0 - 1.0, float(gl_VertexID >> 1) * 4.0 - 1.0, 0.0, 1.0);
}";

/// What blurs.
struct Blur {
    small: u32,
    gauss: u32,
    glass: u32,
    /// Two small pictures with fractions, for one size of the screen.
    rooms: Option<[Texture; 2]>,
}

#[derive(Clone, Copy)]
struct Texture {
    id: u32,
    w: i32,
    h: i32,
}

struct Imported {
    of: Weak<Dma>,
    image: Ptr,
    texture: u32,
}

pub struct Gl {
    egl: Egl,
    window: Window,
    images: Option<Images>,
    gl: Gles,
    display: Ptr,
    surface: Ptr,
    native: Ptr,
    /// The compositor's window, in pixels.
    size: (i32, i32),
    to: i32,
    from: i32,
    turned: i32,
    program: u32,
    blur: Option<Blur>,
    layers: [Option<Texture>; LAYERS],
    frame: u32,
    imported: HashMap<u64, Imported>,
    offer: Option<Offer>,
}

fn library(name: &CStr) -> Result<Ptr, String> {
    // SAFETY: the name is a C string. The library stays loaded for good.
    let l = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    (!l.is_null())
        .then_some(l)
        .ok_or_else(|| format!("no {}", name.to_string_lossy()))
}

/// None if the chip's driver doesn't take it.
///
/// # Safety
/// There has to be a context.
unsafe fn program(gl: &Gles, vertex: &CStr, fragment: &CStr) -> Option<u32> {
    // SAFETY: the texts are C strings, and there is room for the one answer.
    unsafe {
        let program = (gl.create_program)();
        for (kind, text) in [(0x8b31, vertex), (0x8b30, fragment)] {
            let s = (gl.create_shader)(kind);
            (gl.shader_source)(s, 1, &text.as_ptr(), std::ptr::null());
            (gl.compile)(s);
            (gl.attach)(program, s);
        }
        (gl.link)(program);
        let mut ok = 0;
        (gl.program_iv)(program, 0x8b82, &mut ok); // LINK_STATUS
        (ok != 0).then_some(program)
    }
}

impl Gl {
    /// `display` and `surface` are libwayland's, and have to outlive this.
    pub fn new(display: Ptr, surface: Ptr, size: (i32, i32)) -> Result<Gl, String> {
        let (egl, way) = (library(c"libEGL.so.1")?, library(c"libwayland-egl.so.1")?);
        // SAFETY: handles from dlopen, and names that are C strings.
        let egl = Egl::load(|n| unsafe { libc::dlsym(egl, n.as_ptr()) })?;
        // SAFETY: as above.
        let window = Window::load(|n| unsafe { libc::dlsym(way, n.as_ptr()) })?;
        // SAFETY: EGL's functions with what they ask for: lists end with NONE, and results have room.
        unsafe {
            const NONE: i32 = 0x3038;
            let dpy = (egl.display)(0x31d8, display, std::ptr::null()); // PLATFORM_WAYLAND
            if dpy.is_null() || (egl.initialize)(dpy, &mut 0, &mut 0) == 0 {
                return Err("no display".into());
            }
            (egl.bind_api)(0x30a0); // OPENGL_ES
            let want = [
                0x3033, 4, // SURFACE_TYPE, WINDOW
                0x3040, 0x40, // RENDERABLE_TYPE, OPENGL_ES3
                0x3024, 8, 0x3023, 8, 0x3022, 8, // RED, GREEN, BLUE
                NONE,
            ];
            let (mut all, mut n) = ([std::ptr::null_mut(); 64], 0);
            (egl.configs)(
                dpy,
                want.as_ptr(),
                all.as_mut_ptr(),
                all.len() as i32,
                &mut n,
            );
            let bits = |c: Ptr, what: i32| {
                let mut v = 0;
                (egl.config)(dpy, c, what, &mut v);
                v
            };
            // Exactly eight bits of each, and without opacity if there is such a one.
            let config = (all[..n.max(0) as usize].iter().copied())
                .filter(|c| [0x3024, 0x3023, 0x3022].iter().all(|w| bits(*c, *w) == 8))
                .min_by_key(|c| bits(*c, 0x3021))
                .ok_or("no fitting format")?;
            let ctx = [0x3098, 3, NONE]; // CONTEXT_MAJOR_VERSION
            let context = (egl.context)(dpy, config, std::ptr::null_mut(), ctx.as_ptr());
            let native = (window.create)(surface, size.0, size.1);
            if context.is_null() || native.is_null() {
                return Err(format!("no context: {:#x}", (egl.error)()));
            }
            let surface = (egl.surface)(dpy, config, native, std::ptr::null());
            if surface.is_null() || (egl.current)(dpy, surface, surface, context) == 0 {
                return Err(format!("no surface: {:#x}", (egl.error)()));
            }
            // The shell waits for the compositor by itself.
            (egl.interval)(dpy, 0);
            let find = |n: &CStr| (egl.proc)(n.as_ptr());
            let gl = Gles::load(find)?;
            let name = (gl.get_string)(0x1f01); // RENDERER
            let name = if name.is_null() {
                "?".into()
            } else {
                CStr::from_ptr(name).to_string_lossy().into_owned()
            };
            let soft = ["llvmpipe", "softpipe"].iter().any(|s| name.contains(s));
            if soft && std::env::var_os("PSHELL_GL").is_none() {
                return Err(format!("{name} is only the processor again"));
            }
            let program = program(&gl, VERTEX, FRAGMENT).ok_or("the shaders don't work")?;
            (gl.use_program)(program);
            let at = |n: &CStr| (gl.location)(program, n.as_ptr());
            let (to, from, turned) = (at(c"to"), at(c"from"), at(c"turned"));
            (gl.blend)(1, 0x0303); // ONE, ONE_MINUS_SRC_ALPHA
            let mut frame = 0;
            (gl.gen_framebuffers)(1, &mut frame);
            let images = Images::load(find).ok();
            let offer = images.as_ref().and_then(|i| offer(i, dpy));
            eprintln!(
                "drawn by {name}, apps {}",
                match &offer {
                    Some(o) => format!("too, in {} formats", o.pairs.len()),
                    None => "by the processor".into(),
                }
            );
            let mut new = Gl {
                egl,
                window,
                images,
                gl,
                display: dpy,
                surface,
                native,
                size,
                to,
                from,
                turned,
                program,
                blur: None,
                layers: [None; LAYERS],
                frame,
                imported: HashMap::new(),
                offer,
            };
            new.blur = new.blur();
            if new.blur.is_none() {
                eprintln!("the processor blurs");
            }
            Ok(new)
        }
    }

    /// Which pictures apps may hand over.
    pub fn take_offer(&mut self) -> Option<Offer> {
        self.offer.take()
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        self.size = (w, h);
        // SAFETY: the window lives as long as this.
        unsafe { (self.window.resize)(self.native, w, h, 0, 0) };
    }

    fn swap(&self) -> Result<(), String> {
        // SAFETY: both are ours and alive.
        unsafe {
            if (self.egl.swap)(self.display, self.surface) == 0 {
                return Err(format!("the frame got lost: {:#x}", (self.egl.error)()));
            }
        }
        Ok(())
    }

    /// Starts a picture for the window.
    fn begin(&self) {
        let gl = &self.gl;
        // SAFETY: plain numbers.
        unsafe {
            (gl.bind_framebuffer)(FRAMEBUFFER, 0);
            (gl.disable)(SCISSOR);
            (gl.viewport)(0, 0, self.size.0, self.size.1);
            (gl.color_mask)(1, 1, 1, 1);
            (gl.clear_color)(0.0, 0.0, 0.0, 1.0);
            (gl.clear)(0x4000);
            // A window has nothing to shine through it.
            (gl.color_mask)(1, 1, 1, 0);
            (gl.uniform_1i)(self.turned, 0);
        }
    }

    pub fn black(&self) -> Result<(), String> {
        self.begin();
        self.swap()
    }

    /// The scene of the launcher, after `jobs` for the app layer.
    pub fn show(&mut self, l: &mut Launcher, jobs: &mut Vec<Job>) -> Result<(), String> {
        let scene = l.scene();
        self.apply(&mut l.layers[Id::App as usize], jobs);
        self.snap(l);
        for p in &scene {
            self.upload(p.id as usize, &mut l.layers[p.id as usize]);
        }
        self.begin();
        self.puts(l, &scene, self.size, true);
        self.swap()
    }

    /// Draws parts of layers, on something of this size. On the window the first row is the uppermost.
    fn puts(&self, l: &Launcher, scene: &[Put], (w, h): (i32, i32), window: bool) {
        let (w, h) = (w as f32, h as f32);
        let row = |y: f32| (y / h * 2.0 - 1.0) * if window { -1.0 } else { 1.0 };
        for p in scene {
            let Some(t) = self.layers[p.id as usize] else {
                continue;
            };
            let part = p.from.clip(&Rect::new(0, 0, t.w, t.h));
            if part.empty() || p.to.empty() {
                continue;
            }
            // Where the part that exists goes, when not all of it does.
            let (kx, ky) = (
                p.to.w as f32 / p.from.w as f32,
                p.to.h as f32 / p.from.h as f32,
            );
            let x = p.to.x as f32 + (part.x - p.from.x) as f32 * kx;
            let y = p.to.y as f32 + (part.y - p.from.y) as f32 * ky;
            let (r, b) = (x + part.w as f32 * kx, y + part.h as f32 * ky);
            let to = [x / w * 2.0 - 1.0, row(y), r / w * 2.0 - 1.0, row(b)];
            let (tw, th) = (t.w as f32, t.h as f32);
            let from = [
                part.x as f32 / tw,
                part.y as f32 / th,
                (part.x + part.w) as f32 / tw,
                (part.y + part.h) as f32 / th,
            ];
            self.quad(t.id, to, from, l.solid(p.id));
        }
    }

    pub fn blurs(&self) -> bool {
        self.blur.is_some()
    }
    /// The programs for it, if the chip draws into pictures with fractions.
    fn blur(&self) -> Option<Blur> {
        let gl = &self.gl;
        let t = self.room(4, 4);
        // SAFETY: plain numbers, and a texture of ours that is let go of again.
        let good = unsafe {
            (gl.bind_framebuffer)(FRAMEBUFFER, self.frame);
            (gl.framebuffer_texture)(FRAMEBUFFER, 0x8ce0, TEXTURE, t.id, 0);
            let good = (gl.status)(FRAMEBUFFER) == 0x8cd5; // COMPLETE
            (gl.bind_framebuffer)(FRAMEBUFFER, 0);
            (gl.delete_textures)(1, &t.id);
            (gl.get_error)();
            good
        };
        if !good {
            return None;
        }
        // SAFETY: the texts are C strings.
        unsafe {
            Some(Blur {
                small: program(gl, CORNERS, SMALL)?,
                gauss: program(gl, CORNERS, GAUSS)?,
                glass: program(gl, CORNERS, GLASS)?,
                rooms: None,
            })
        }
    }
    /// A picture with fractions.
    fn room(&self, w: i32, h: i32) -> Texture {
        let id = self.texture();
        // SAFETY: no picture yet, only its size: RGBA16F, HALF_FLOAT.
        unsafe {
            (self.gl.tex_image)(TEXTURE, 0, 0x881a, w, h, 0, RGBA, 0x140b, std::ptr::null());
        }
        Texture { id, w, h }
    }

    /// Fills the Behind layer when the launcher wants it anew: the home screen, and below it the same blurred.
    fn snap(&mut self, l: &mut Launcher) {
        if l.snap.as_ref().is_none_or(|s| s.drawn.is_some()) {
            return;
        }
        let Some(mut blur) = self.blur.take() else {
            return;
        };
        if let Some(mut snap) = l.snap.take() {
            self.draw_snap(l, &snap, &mut blur);
            snap.drawn = Some(Instant::now());
            l.snap = Some(snap);
        }
        self.blur = Some(blur);
    }
    fn draw_snap(&mut self, l: &mut Launcher, snap: &Snap, blur: &mut Blur) {
        for p in &snap.puts {
            self.upload(p.id as usize, &mut l.layers[p.id as usize]);
        }
        let behind = &mut l.layers[Id::Behind as usize];
        behind.damage.clear();
        let t = self.sized(Id::Behind as usize, behind.s.w, behind.s.h).0;
        let (w, h) = (t.w, t.h / 2);
        // The home screen.
        self.draw_into(t);
        let gl = &self.gl;
        // SAFETY: plain numbers.
        unsafe {
            (gl.disable)(SCISSOR);
            (gl.clear_color)(0.0, 0.0, 0.0, 1.0);
            (gl.clear)(0x4000);
            (gl.viewport)(0, 0, w, h);
        }
        self.puts(l, &snap.puts, (w, h), false);

        // As the processor does it, only elsewhere: see there.
        let look = &snap.look;
        let spread = look.spread.max(1.0);
        let n = ((spread / 6.0) as i32).max(1);
        let (sw, sh) = ((w + n - 1) / n, (h + n - 1) / n);
        let rooms = match blur.rooms {
            Some(r) if (r[0].w, r[0].h) == (sw, sh) => r,
            old => {
                for t in old.into_iter().flatten() {
                    // SAFETY: one name, of a texture of ours.
                    unsafe { (gl.delete_textures)(1, &t.id) };
                }
                *blur.rooms.insert([self.room(sw, sh), self.room(sw, sh)])
            }
        };
        let [a, b] = rooms;
        let (sigma, size) = (spread / n as f32, [sw as f32, sh as f32]);
        let how = |last: f32| (c"look", [sigma, look.saturate, look.calm, last]);
        let own = [16, 8, 0].map(|at| (look.tint >> at & 255) as f32 / 255.0);
        let tint = (c"tint", [own[0], own[1], own[2], look.cover]);
        let room = |x: f32, y: f32| (c"room", [size[0], size[1], x, y]);
        let part = (c"room", [w as f32, h as f32, n as f32, 0.0]);
        self.pass(blur.small, t, a, (0, sh), &[part]);
        self.pass(blur.gauss, a, b, (0, sh), &[room(1.0, 0.0), how(0.0), tint]);
        self.pass(blur.gauss, b, a, (0, sh), &[room(0.0, 1.0), how(1.0), tint]);
        let large = [size[0] * n as f32, size[1] * n as f32, h as f32, 0.0];
        self.pass(blur.glass, a, t, (h, h), &[(c"room", large)]);
        // SAFETY: our own program.
        unsafe { (gl.use_program)(self.program) };

        // The buttons over it.
        let r = snap.strip;
        if !r.empty() {
            let mut s = Surface::new(r.w, r.h);
            s.draw(&l.layers[Id::Behind as usize].s, r, 0, 0, 1.0);
            let strip = self.own(r.w, r.h);
            self.fill(strip, &s, s.bounds());
            let row = |y: i32| y as f32 / t.h as f32 * 2.0 - 1.0;
            self.draw_into(t);
            // SAFETY: plain numbers, and a texture of ours.
            unsafe { (gl.disable)(SCISSOR) };
            let to = [-1.0, row(r.y), 1.0, row(r.y + r.h)];
            self.quad(strip.id, to, [0.0, 0.0, 1.0, 1.0], false);
            // SAFETY: as above.
            unsafe { (gl.delete_textures)(1, &strip.id) };
        }
    }
    /// One step: makes some rows of a picture from another.
    fn pass(
        &self,
        program: u32,
        from: Texture,
        to: Texture,
        (top, rows): (i32, i32),
        with: &[(&CStr, [f32; 4])],
    ) {
        let gl = &self.gl;
        // SAFETY: plain numbers, C strings, and textures of ours.
        unsafe {
            (gl.framebuffer_texture)(FRAMEBUFFER, 0x8ce0, TEXTURE, to.id, 0);
            (gl.viewport)(0, top, to.w, rows);
            (gl.disable)(BLEND);
            (gl.use_program)(program);
            for (name, v) in with {
                let at = (gl.location)(program, name.as_ptr());
                (gl.uniform_4f)(at, v[0], v[1], v[2], v[3]);
            }
            (gl.bind_texture)(TEXTURE, from.id);
            (gl.draw_arrays)(4, 0, 3); // TRIANGLES
        }
    }
    /// What the chip has of the Behind layer, for the processor.
    pub fn fetch_behind(&mut self, l: &mut Launcher) {
        let layer = &mut l.layers[Id::Behind as usize];
        if let Some(t) = self.layers[Id::Behind as usize]
            && self.read(t, layer)
        {
            l.snap = None;
        }
    }

    pub fn prepare(&mut self, l: &mut Launcher) {
        // Of that one the chip has more than the processor.
        let behind = l.snap.is_some();
        for (i, layer) in l.layers.iter_mut().enumerate() {
            if behind && i == Id::Behind as usize {
                continue;
            }
            if layer.s.w > 1 {
                self.upload(i, layer);
            } else {
                layer.damage.clear();
            }
        }
    }

    fn quad(&self, texture: u32, to: [f32; 4], from: [f32; 4], solid: bool) {
        let gl = &self.gl;
        // SAFETY: plain numbers; the shader makes the corners by itself.
        unsafe {
            if solid {
                (gl.disable)(BLEND);
            } else {
                (gl.enable)(BLEND);
            }
            (gl.bind_texture)(TEXTURE, texture);
            (gl.uniform_4f)(self.to, to[0], to[1], to[2], to[3]);
            (gl.uniform_4f)(self.from, from[0], from[1], from[2], from[3]);
            (gl.draw_arrays)(5, 0, 4); // TRIANGLE_STRIP
        }
    }

    /// A texture that is as large as it is shown, or nearly.
    fn texture(&self) -> u32 {
        let gl = &self.gl;
        let mut id = 0;
        // SAFETY: room for the one name asked for.
        unsafe {
            (gl.gen_textures)(1, &mut id);
            (gl.bind_texture)(TEXTURE, id);
            for (k, v) in [
                (0x2801, 0x2601), // MIN_FILTER, LINEAR
                (0x2800, 0x2601), // MAG_FILTER
                (0x2802, 0x812f), // WRAP_S, CLAMP_TO_EDGE
                (0x2803, 0x812f), // WRAP_T
            ] {
                (gl.tex_parameter)(TEXTURE, k, v);
            }
        }
        id
    }
    /// One for a picture of ours, with blue first.
    fn own(&self, w: i32, h: i32) -> Texture {
        let (id, gl) = (self.texture(), &self.gl);
        // SAFETY: no picture yet, only its size.
        unsafe {
            (gl.tex_parameter)(TEXTURE, 0x8e42, 0x1905); // SWIZZLE_R, BLUE
            (gl.tex_parameter)(TEXTURE, 0x8e44, 0x1903); // SWIZZLE_B, RED
            (gl.tex_image)(TEXTURE, 0, 0x8058, w, h, 0, RGBA, BYTES, std::ptr::null());
        }
        Texture { id, w, h }
    }
    fn fill(&self, t: Texture, s: &Surface, r: Rect) {
        let r = r.clip(&s.bounds());
        if r.empty() || s.px.len() < s.w as usize * s.h as usize {
            return;
        }
        let gl = &self.gl;
        let from = &s.px[(r.y * s.w + r.x) as usize..];
        // SAFETY: the rectangle lies within the picture, whose rows are as long as said.
        unsafe {
            (gl.bind_texture)(TEXTURE, t.id);
            (gl.pixel_store)(UNPACK_ROW, s.w);
            let px = from.as_ptr().cast();
            (gl.tex_sub_image)(TEXTURE, 0, r.x, r.y, r.w, r.h, RGBA, BYTES, px);
        }
    }

    /// The texture of a layer, and whether it is a new one with nothing in it.
    fn sized(&mut self, i: usize, w: i32, h: i32) -> (Texture, bool) {
        match self.layers[i] {
            Some(t) if (t.w, t.h) == (w, h) => (t, false),
            old => {
                if let Some(t) = old {
                    // SAFETY: one name, of a texture of ours.
                    unsafe { (self.gl.delete_textures)(1, &t.id) };
                }
                (*self.layers[i].insert(self.own(w, h)), true)
            }
        }
    }
    /// Sends what changed of a layer.
    fn upload(&mut self, i: usize, layer: &mut Layer) {
        let (w, h) = (layer.s.w, layer.s.h);
        if w < 1 || h < 1 {
            return;
        }
        let (t, new) = self.sized(i, w, h);
        if new {
            layer.damage = vec![layer.s.bounds()];
        }
        for r in std::mem::take(&mut layer.damage) {
            self.fill(t, &layer.s, r);
        }
    }

    /// Puts what apps drew on the chip into the app layer.
    fn apply(&mut self, layer: &mut Layer, jobs: &mut Vec<Job>) {
        if jobs.is_empty() {
            return;
        }
        self.upload(Id::App as usize, layer);
        let Some(t) = self.layers[Id::App as usize] else {
            return;
        };
        self.draw_into(t);
        // The same picture may be there for several places.
        let mut sent: Vec<(*const Surface, Texture)> = vec![];
        for j in jobs.drain(..) {
            let texture = match &j.source {
                Source::Dma(d) => self.import(d),
                Source::Memory(s) => {
                    let known = sent.iter().find(|x| x.0 == Arc::as_ptr(s)).map(|x| x.1);
                    Some(known.unwrap_or_else(|| {
                        let t = self.own(s.w, s.h);
                        self.fill(t, s, s.bounds());
                        sent.push((Arc::as_ptr(s), t));
                        t
                    }))
                    .map(|t| t.id)
                }
            };
            let Some(texture) = texture else { continue };
            let at = |v: i32, all: i32| v as f32 / all as f32 * 2.0 - 1.0;
            let to = [
                at(j.to.x, t.w),
                at(j.to.y, t.h),
                at(j.to.x + j.to.w, t.w),
                at(j.to.y + j.to.h, t.h),
            ];
            // SAFETY: plain numbers.
            unsafe { (self.gl.scissor)(j.clip.x, j.clip.y, j.clip.w, j.clip.h) };
            self.quad(texture, to, j.from, j.solid);
        }
        for (_, t) in sent {
            // SAFETY: one name, of a texture of ours.
            unsafe { (self.gl.delete_textures)(1, &t.id) };
        }
        self.forget();
    }

    fn draw_into(&self, t: Texture) {
        let gl = &self.gl;
        // SAFETY: plain numbers, and a texture of ours.
        unsafe {
            (gl.bind_framebuffer)(FRAMEBUFFER, self.frame);
            (gl.framebuffer_texture)(FRAMEBUFFER, 0x8ce0, TEXTURE, t.id, 0);
            (gl.viewport)(0, 0, t.w, t.h);
            (gl.enable)(SCISSOR);
            (gl.color_mask)(1, 1, 1, 1);
            (gl.uniform_1i)(self.turned, 1);
        }
    }

    /// The app layer as it is on the chip, for whatever the processor does with it next.
    pub fn fetch(&mut self, layer: &mut Layer, jobs: &mut Vec<Job>) {
        self.apply(layer, jobs);
        let Some(t) = self.layers[Id::App as usize] else {
            return;
        };
        // Drawn into by the processor meanwhile: that is newer.
        self.upload(Id::App as usize, layer);
        self.read(t, layer);
    }
    /// A texture of ours into the picture of its layer, if that has the same size.
    fn read(&self, t: Texture, layer: &mut Layer) -> bool {
        let all = t.w as usize * t.h as usize;
        if (layer.s.w, layer.s.h) != (t.w, t.h) || layer.s.px.len() < all {
            return false;
        }
        self.draw_into(t);
        // SAFETY: the picture has room for all of the texture, as was just looked at.
        unsafe {
            (self.gl.pixel_store)(PACK_ROW, 0);
            let px = layer.s.px.as_mut_ptr().cast();
            (self.gl.read_pixels)(0, 0, t.w, t.h, RGBA, BYTES, px);
        }
        true
    }

    /// An app's picture as a texture. It stays in the app's memory.
    fn import(&mut self, d: &Arc<Dma>) -> Option<u32> {
        if let Some(i) = self.imported.get(&d.id) {
            return (i.texture != 0).then_some(i.texture);
        }
        let images = self.images.as_ref()?;
        let mut a = vec![0x3057, d.w, 0x3056, d.h, 0x3271, d.format as i32]; // WIDTH, HEIGHT, FOURCC
        // FD, OFFSET, PITCH, and the two halves of the MODIFIER, of each plane.
        let names = [
            [0x3272, 0x3273, 0x3274, 0x3443, 0x3444],
            [0x3275, 0x3276, 0x3277, 0x3445, 0x3446],
            [0x3278, 0x3279, 0x327a, 0x3447, 0x3448],
            [0x3440, 0x3441, 0x3442, 0x3449, 0x344a],
        ];
        for (p, n) in d.planes.iter().zip(names) {
            a.extend([n[0], p.fd.as_raw_fd(), n[1], p.offset as i32]);
            a.extend([n[2], p.stride as i32, n[3], d.modifier as u32 as i32]);
            a.extend([n[4], (d.modifier >> 32) as i32]);
        }
        a.push(0x3038);
        let none = std::ptr::null_mut();
        // SAFETY: the list ends with NONE, and the descriptors in it are open.
        let image = unsafe { (images.create)(self.display, none, 0x3270, none, a.as_ptr()) };
        let texture = if image.is_null() {
            // SAFETY: only asks.
            let e = unsafe { (self.egl.error)() };
            eprintln!("an app's picture can't be shown: {e:#x}");
            0
        } else {
            let id = self.texture();
            // SAFETY: the image was just made.
            unsafe { (images.target)(TEXTURE, image) };
            // SAFETY: only asks.
            let e = unsafe { (self.gl.get_error)() };
            if e != 0 {
                eprintln!("an app's picture is no texture: {e:#x}");
            }
            id
        };
        let of = Arc::downgrade(d);
        let one = Imported { of, image, texture };
        self.imported.insert(d.id, one);
        (texture != 0).then_some(texture)
    }

    /// Lets go of pictures that the apps gave up.
    fn forget(&mut self) {
        let (gl, images, display) = (&self.gl, &self.images, self.display);
        self.imported.retain(|_, i| {
            let keep = i.of.strong_count() > 0;
            if !keep && i.texture != 0 {
                // SAFETY: both were made here and nothing uses them any more.
                unsafe { (gl.delete_textures)(1, &i.texture) };
                if let Some(f) = images {
                    // SAFETY: as above.
                    unsafe { (f.destroy)(display, i.image) };
                }
            }
            keep
        });
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        let none = std::ptr::null_mut();
        // SAFETY: the last use of all of these.
        unsafe {
            (self.egl.current)(self.display, none, none, none);
            (self.egl.terminate)(self.display);
            (self.window.destroy)(self.native);
        }
    }
}

/// The chip, and the formats it takes from others.
fn offer(i: &Images, display: Ptr) -> Option<Offer> {
    // SAFETY: EGL's functions, with room for as much as they are told.
    unsafe {
        let mut device = 0isize;
        if (i.attrib)(display, 0x322c, &mut device) == 0 || device == 0 {
            return None;
        }
        let name = (i.device)(device as Ptr, 0x3377); // DRM_RENDER_NODE_FILE
        if name.is_null() {
            return None;
        }
        let name = CStr::from_ptr(name).to_string_lossy().into_owned();
        let device = std::os::unix::fs::MetadataExt::rdev(&std::fs::metadata(name).ok()?);
        let (mut all, mut n) = ([0i32; 256], 0);
        (i.formats)(display, all.len() as i32, all.as_mut_ptr(), &mut n);
        let mut pairs = vec![];
        for f in &all[..n.clamp(0, 256) as usize] {
            if !crate::screen::wl::dma::KNOWN.contains(&(*f as u32)) {
                continue;
            }
            let (mut mods, mut outside, mut n) = ([0u64; 64], [0u32; 64], 0);
            (i.modifiers)(
                display,
                *f,
                64,
                mods.as_mut_ptr(),
                outside.as_mut_ptr(),
                &mut n,
            );
            let good = (mods.iter().zip(&outside)).take(n.clamp(0, 64) as usize);
            pairs.extend(good.filter(|m| *m.1 == 0).map(|m| (*f as u32, *m.0)));
        }
        (!pairs.is_empty()).then(|| Offer::new(device, pairs))
    }
}
