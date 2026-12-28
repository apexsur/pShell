// SPDX-License-Identifier: AGPL-3.0-or-later
//! The graphics chip puts the layers together, where the display controller can't.
//!
//! Each layer is a texture, of which only what changed is sent again. Moving, enlarging, blending and turning them
//! is then the chip's work. It draws through GBM and EGL into buffers that the display shows directly.
//!
//! The libraries are opened when they are needed, not linked: a device without them, or the static program, which
//! can't open any, goes on with the processor.

use crate::draw::surface::{Rect, Surface};
use crate::launcher::{Id, LAYERS, Launcher, Put};
use crate::screen::turn::{Spin, Turn};
use std::cell::RefCell;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::os::fd::{AsRawFd, OwnedFd};
use std::rc::Rc;
use std::sync::{Arc, Weak};

type Ptr = *mut c_void;

/// What `gbm_bo_get_handle` returns. A union, because some processors return those in another way than numbers.
#[repr(C)]
#[derive(Clone, Copy)]
union Handle {
    pointer: Ptr,
    number: u32,
    wide: u64,
}

fn library(name: &CStr) -> Result<Ptr, String> {
    // SAFETY: a system library, opened by its name; it is never closed.
    let lib = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_GLOBAL) };
    if lib.is_null() {
        return Err(format!("no {}", name.to_string_lossy()));
    }
    Ok(lib)
}

/// A table of functions of one library.
macro_rules! functions {
    ($name:ident, $lib:literal, { $($f:ident = $sym:literal: fn($($a:ty),*) $(-> $r:ty)?;)* }) => {
        struct $name { $($f: unsafe extern "C" fn($($a),*) $(-> $r)?),* }
        impl $name {
            fn load() -> Result<$name, String> {
                let lib = library($lib)?;
                $(
                    // SAFETY: the library is open, and the name ends with a zero.
                    let $f = unsafe { libc::dlsym(lib, $sym.as_ptr()) };
                    if $f.is_null() {
                        return Err(format!("no {}", $sym.to_string_lossy()));
                    }
                )*
                // SAFETY: these are the signatures that the library's headers give for these names.
                Ok(unsafe { $name { $($f: std::mem::transmute::<Ptr, unsafe extern "C" fn($($a),*) $(-> $r)?>($f)),* } })
            }
        }
    };
}

functions!(Gbm, c"libgbm.so.1", {
    device = c"gbm_create_device": fn(c_int) -> Ptr;
    device_gone = c"gbm_device_destroy": fn(Ptr);
    surface = c"gbm_surface_create": fn(Ptr, u32, u32, u32, u32) -> Ptr;
    surface_gone = c"gbm_surface_destroy": fn(Ptr);
    lock = c"gbm_surface_lock_front_buffer": fn(Ptr) -> Ptr;
    release = c"gbm_surface_release_buffer": fn(Ptr, Ptr);
    handle = c"gbm_bo_get_handle": fn(Ptr) -> Handle;
    stride = c"gbm_bo_get_stride": fn(Ptr) -> u32;
});

functions!(Egl, c"libEGL.so.1", {
    display = c"eglGetPlatformDisplay": fn(c_uint, Ptr, *const isize) -> Ptr;
    initialize = c"eglInitialize": fn(Ptr, *mut c_int, *mut c_int) -> c_uint;
    terminate = c"eglTerminate": fn(Ptr) -> c_uint;
    api = c"eglBindAPI": fn(c_uint) -> c_uint;
    configs = c"eglChooseConfig": fn(Ptr, *const c_int, *mut Ptr, c_int, *mut c_int) -> c_uint;
    attribute = c"eglGetConfigAttrib": fn(Ptr, Ptr, c_int, *mut c_int) -> c_uint;
    context = c"eglCreateContext": fn(Ptr, Ptr, Ptr, *const c_int) -> Ptr;
    context_gone = c"eglDestroyContext": fn(Ptr, Ptr) -> c_uint;
    window = c"eglCreateWindowSurface": fn(Ptr, Ptr, Ptr, *const c_int) -> Ptr;
    window_gone = c"eglDestroySurface": fn(Ptr, Ptr) -> c_uint;
    current = c"eglMakeCurrent": fn(Ptr, Ptr, Ptr, Ptr) -> c_uint;
    swap = c"eglSwapBuffers": fn(Ptr, Ptr) -> c_uint;
    error = c"eglGetError": fn() -> c_int;
    now = c"eglGetCurrentContext": fn() -> Ptr;
    text = c"eglQueryString": fn(Ptr, c_int) -> *const c_char;
    find = c"eglGetProcAddress": fn(*const c_char) -> Ptr;
});

functions!(Gl, c"libGLESv2.so.2", {
    get_string = c"glGetString": fn(c_uint) -> *const c_char;
    get_int = c"glGetIntegerv": fn(c_uint, *mut c_int);
    error = c"glGetError": fn() -> c_uint;
    shader = c"glCreateShader": fn(c_uint) -> c_uint;
    source = c"glShaderSource": fn(c_uint, c_int, *const *const c_char, *const c_int);
    compile = c"glCompileShader": fn(c_uint);
    shader_state = c"glGetShaderiv": fn(c_uint, c_uint, *mut c_int);
    program = c"glCreateProgram": fn() -> c_uint;
    attach = c"glAttachShader": fn(c_uint, c_uint);
    name = c"glBindAttribLocation": fn(c_uint, c_uint, *const c_char);
    link = c"glLinkProgram": fn(c_uint);
    program_state = c"glGetProgramiv": fn(c_uint, c_uint, *mut c_int);
    use_program = c"glUseProgram": fn(c_uint);
    uniform = c"glGetUniformLocation": fn(c_uint, *const c_char) -> c_int;
    set = c"glUniform1f": fn(c_int, f32);
    textures = c"glGenTextures": fn(c_int, *mut c_uint);
    textures_gone = c"glDeleteTextures": fn(c_int, *const c_uint);
    bind = c"glBindTexture": fn(c_uint, c_uint);
    parameter = c"glTexParameteri": fn(c_uint, c_uint, c_int);
    store = c"glPixelStorei": fn(c_uint, c_int);
    image = c"glTexImage2D": fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void);
    part = c"glTexSubImage2D": fn(c_uint, c_int, c_int, c_int, c_int, c_int, c_uint, c_uint, *const c_void);
    pointer = c"glVertexAttribPointer": fn(c_uint, c_int, c_uint, u8, c_int, *const c_void);
    enable_pointer = c"glEnableVertexAttribArray": fn(c_uint);
    enable = c"glEnable": fn(c_uint);
    disable = c"glDisable": fn(c_uint);
    blend = c"glBlendFunc": fn(c_uint, c_uint);
    viewport = c"glViewport": fn(c_int, c_int, c_int, c_int);
    colour = c"glClearColor": fn(f32, f32, f32, f32);
    clear = c"glClear": fn(c_uint);
    draw = c"glDrawArrays": fn(c_uint, c_int, c_int);
    scissor = c"glScissor": fn(c_int, c_int, c_int, c_int);
    read = c"glReadPixels": fn(c_int, c_int, c_int, c_int, c_uint, c_uint, *mut c_void);
    targets = c"glGenFramebuffers": fn(c_int, *mut c_uint);
    target = c"glBindFramebuffer": fn(c_uint, c_uint);
    target_on = c"glFramebufferTexture2D": fn(c_uint, c_uint, c_uint, c_uint, c_int);
    target_state = c"glCheckFramebufferStatus": fn(c_uint) -> c_uint;
});

/// What EGL can do with buffers of other programs, where it can.
struct Import {
    image: unsafe extern "C" fn(Ptr, Ptr, c_uint, Ptr, *const c_int) -> Ptr,
    image_gone: unsafe extern "C" fn(Ptr, Ptr) -> c_uint,
    onto: unsafe extern "C" fn(c_uint, Ptr),
    /// The formats, each with how its memory may be arranged.
    formats: Vec<(u32, u64)>,
    device: u64,
}

#[cfg(feature = "nested")]
mod blur;
#[cfg(feature = "nested")]
mod window;

/// "It is arranged as the driver knows by itself."
pub const UNSAID: u64 = 0x00ff_ffff_ffff_ffff;
/// The formats that apps can use: ARGB, XRGB, ABGR and XBGR, with eight bits each. And whether something can be seen
/// through them.
const FORMATS: [(u32, bool); 4] = [
    (0x3432_5241, true),
    (XR24, false),
    (0x3432_4241, true),
    (0x3432_4258, false),
];
pub fn see_through(format: u32) -> Option<bool> {
    FORMATS.iter().find(|f| f.0 == format).map(|f| f.1)
}

/// Memory of the graphics chip that an app has drawn into.
pub struct Foreign {
    pub w: i32,
    pub h: i32,
    pub format: u32,
    pub modifier: u64,
    /// Descriptor, offset, and bytes from one row to the next.
    pub planes: Vec<(OwnedFd, u32, u32)>,
}

/// One of them on the screen: which part of it, and where.
#[derive(Clone)]
pub struct Part {
    pub buffer: Arc<Foreign>,
    pub from: [f64; 4],
    pub to: Rect,
}

/// What the app in front shows, drawn from its own buffers.
#[derive(Clone)]
pub struct Live {
    /// Where on the screen.
    pub area: Rect,
    /// On which colour.
    pub back: u32,
    pub parts: Vec<Part>,
    /// Below the layer of the apps, which has a hole for it, and not over that.
    pub below: bool,
}

struct Held {
    of: Weak<Foreign>,
    image: Ptr,
    texture: c_uint,
}

/// The chip, for the display and for the pictures of apps.
pub type Shared = Rc<RefCell<Gpu>>;

const XR24: u32 = 0x3432_5258;
const SCANOUT_AND_RENDERING: u32 = 1 | 4;
const TEXTURE: c_uint = 0x0de1;
const BGRA: c_uint = 0x80e1;
const RGBA: c_uint = 0x1908;
const SCISSOR: c_uint = 0x0c11;
const TARGET: c_uint = 0x8d40;
const BYTE: c_uint = 0x1401;
const FLOAT: c_uint = 0x1406;
const BLEND: c_uint = 0x0be2;
const STRIP: c_uint = 5;
const ROW_LENGTH: c_uint = 0x0cf2;
const NEAREST: c_int = 0x2600;
const LINEAR: c_int = 0x2601;

const VERTEX: &CStr = c"attribute vec4 v; varying vec2 t; void main() { t = v.zw; gl_Position = vec4(v.xy, 0.0, 1.0); }";
const FRAGMENT: &CStr = c"#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 t; uniform sampler2D s; uniform float a; void main() { gl_FragColor = texture2D(s, t) * a; }";
/// The same with red and blue the other way round: every chip can give back RGBA, and this makes that our order.
const SWAPPED: &CStr = c"#ifdef GL_FRAGMENT_PRECISION_HIGH
precision highp float;
#else
precision mediump float;
#endif
varying vec2 t; uniform sampler2D s; void main() { gl_FragColor = texture2D(s, t).bgra; }";

/// Part of a layer in a texture. A layer is more than one where the chip's largest is smaller than it.
struct Tile {
    texture: c_uint,
    on: Rect,
}

#[derive(Default)]
struct Texture {
    size: (i32, i32),
    tiles: Vec<Tile>,
    /// The chip draws into it, which not every one can with blue first. It counts as RGBA, and is read swapped.
    drawn: bool,
}

/// A drawn frame, for the display.
#[derive(Clone, Copy, PartialEq)]
pub struct Frame {
    /// The buffer's address, which is the same whenever it comes again.
    pub key: usize,
    pub handle: u32,
    pub pitch: u32,
}

pub struct Gpu {
    /// None in a window of another compositor.
    gbm: Option<Gbm>,
    egl: Egl,
    gl: Gl,
    device: Ptr,
    surface: Ptr,
    display: Ptr,
    context: Ptr,
    window: Ptr,
    pub name: String,
    size: (i32, i32),
    most: i32,
    /// A part of a row can be sent alone.
    rows: bool,
    opacity: c_int,
    /// It draws into a texture, where the first row is the lowest one.
    #[cfg(feature = "nested")]
    under: bool,
    layers: [Texture; LAYERS],
    /// The two pictures of a turn.
    spin: Vec<Texture>,
    /// The frames that the display may still show, the oldest first.
    shown: Vec<usize>,
    import: Option<Import>,
    held: Vec<Held>,
    program: c_uint,
    swapped: c_uint,
    /// To draw for the processor to read: the target, its texture, and how large that is.
    aside: (c_uint, c_uint, (i32, i32)),
    pub live: Option<Live>,
    #[cfg(feature = "nested")]
    around: Option<window::Around>,
    #[cfg(feature = "nested")]
    blur: Option<blur::Blur>,
    // The last to go: the driver uses it.
    _card: Option<OwnedFd>,
}

/// Whether to use the chip: `PSHELL_GPU=0` never does, `1` also when it is the processor that pretends to be one,
/// and before the display's own layers.
pub fn wanted() -> Option<bool> {
    let v = std::env::var_os("PSHELL_GPU")?;
    Some(v != "0")
}

/// Mesa's own drawing on the processor does more than ours for the same picture.
fn pretends(name: &str) -> bool {
    ["llvmpipe", "softpipe", "swrast", "SwiftShader"]
        .iter()
        .any(|n| name.contains(n))
}

/// Cuts a length into pieces of at most `most`.
fn pieces(all: i32, most: i32) -> impl Iterator<Item = (i32, i32)> {
    (0..all)
        .step_by(most.max(1) as usize)
        .map(move |at| (at, most.min(all - at)))
}

/// The part of `to` that shows the part `piece` of `from`, as left, top, right and bottom.
fn share(from: Rect, to: Rect, piece: Rect) -> [f32; 4] {
    let (kx, ky) = (to.w as f32 / from.w as f32, to.h as f32 / from.h as f32);
    let x = |v: i32| to.x as f32 + (v - from.x) as f32 * kx;
    let y = |v: i32| to.y as f32 + (v - from.y) as f32 * ky;
    [
        x(piece.x),
        y(piece.y),
        x(piece.x + piece.w),
        y(piece.y + piece.h),
    ]
}

/// The part `from` of a buffer, as textures count, and whether each of its pixels is one of `w` by `h`.
fn seen(b: &Foreign, from: [f64; 4], w: i32, h: i32) -> ([f32; 4], bool) {
    let [x, y, fw, fh] = from;
    let (bw, bh) = (b.w as f64, b.h as f64);
    let uv = [x / bw, y / bh, (x + fw) / bw, (y + fh) / bh].map(|v| v as f32);
    let same = fw == w as f64 && fh == h as f64 && x.fract() == 0.0 && y.fract() == 0.0;
    (uv, same)
}

/// Where a point of the shell's picture is on the panel.
fn on_panel(t: &Turn, x: f32, y: f32) -> (f32, f32) {
    let (w, h) = t.size();
    let (x, y) = match t.n {
        1 => (h as f32 - y, x),
        2 => (w as f32 - x, h as f32 - y),
        3 => (y, w as f32 - x),
        _ => (x, y),
    };
    (x + t.on.x as f32, y + t.on.y as f32)
}

impl Gpu {
    pub fn new(card: OwnedFd, w: i32, h: i32) -> Result<Gpu, String> {
        let mut g = Gpu::unstarted(w, h)?;
        g.gbm = Some(Gbm::load()?);
        g._card = Some(card);
        // What was made until something fails goes away with it.
        g.start()?;
        Ok(g)
    }

    fn unstarted(w: i32, h: i32) -> Result<Gpu, String> {
        // Mesa takes tens of megabytes, only to say that there is nothing for it to do.
        let cards = std::fs::read_dir("/dev/dri")
            .into_iter()
            .flatten()
            .flatten();
        if !(cards.map(|e| e.file_name())).any(|n| n.to_string_lossy().starts_with("renderD")) {
            return Err("there is none".into());
        }
        let (egl, gl) = (Egl::load()?, Gl::load()?);
        let null = std::ptr::null_mut;
        Ok(Gpu {
            gbm: None,
            egl,
            gl,
            device: null(),
            surface: null(),
            display: null(),
            context: null(),
            window: null(),
            name: String::new(),
            size: (w, h),
            most: 0,
            rows: false,
            opacity: 0,
            #[cfg(feature = "nested")]
            under: false,
            layers: Default::default(),
            spin: vec![],
            shown: vec![],
            import: None,
            held: vec![],
            program: 0,
            swapped: 0,
            aside: (0, 0, (0, 0)),
            live: None,
            #[cfg(feature = "nested")]
            around: None,
            #[cfg(feature = "nested")]
            blur: None,
            _card: None,
        })
    }

    fn failed(&self, what: &str) -> String {
        // SAFETY: only reads the last error of this thread.
        format!("{what}: EGL error {:#x}", unsafe { (self.egl.error)() })
    }

    fn start(&mut self) -> Result<(), String> {
        let (Some(card), Some(gbm)) = (&self._card, &self.gbm) else {
            return Err("no card".into());
        };
        let (w, h) = self.size;
        // SAFETY: the calls below get handles that the ones before them made, each checked first, and lists that end
        // as EGL wants.
        unsafe {
            self.device = (gbm.device)(card.as_raw_fd());
            if self.device.is_null() {
                return Err("no driver for this card".into());
            }
            self.surface =
                (gbm.surface)(self.device, w as u32, h as u32, XR24, SCANOUT_AND_RENDERING);
            if self.surface.is_null() {
                return Err("no buffers for the display".into());
            }
        }
        let shows = |g: &Gpu, c: Ptr| g.config(c, 0x302e) as u32 == XR24;
        self.begin((0x31d7, self.device), self.surface, &[2], shows)
            .map(drop)
    }

    fn config(&self, c: Ptr, what: c_int) -> c_int {
        let mut v = 0;
        // SAFETY: the display is started, `c` is of its formats, and one number is written.
        unsafe { (self.egl.attribute)(self.display, c, what, &mut v) };
        v
    }

    /// Starts EGL and OpenGL ES, on what the platform calls a display and a window. `fits` says which format is the
    /// right one. Gives the first of these versions that the chip has.
    fn begin(
        &mut self,
        (platform, native): (c_uint, Ptr),
        onto: Ptr,
        versions: &[c_int],
        fits: impl Fn(&Gpu, Ptr) -> bool,
    ) -> Result<c_int, String> {
        let mut have = 0;
        // SAFETY: as above.
        unsafe {
            self.display = (self.egl.display)(platform, native, std::ptr::null());
            if self.display.is_null() {
                return Err(self.failed("no display"));
            }
            let (mut major, mut minor) = (0, 0);
            if (self.egl.initialize)(self.display, &mut major, &mut minor) == 0 {
                self.display = std::ptr::null_mut();
                return Err(self.failed("can't start"));
            }
            if (self.egl.api)(0x30a0) == 0 {
                return Err(self.failed("no OpenGL ES"));
            }
            // Red, green, blue, for windows, OpenGL ES 2.
            #[rustfmt::skip]
            let ask = [0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3033, 4, 0x3040, 4, 0x3038];
            let (mut all, mut n) = ([std::ptr::null_mut(); 128], 0);
            if (self.egl.configs)(self.display, ask.as_ptr(), all.as_mut_ptr(), 128, &mut n) == 0 {
                return Err(self.failed("no formats"));
            }
            let mut all = all[..n.clamp(0, 128) as usize].iter().copied();
            let config = all.find(|c| fits(self, *c));
            let config = config.ok_or("it can't draw what the display shows")?;
            for &version in versions {
                let ask = [0x3098, version, 0x3038];
                self.context =
                    (self.egl.context)(self.display, config, std::ptr::null_mut(), ask.as_ptr());
                if !self.context.is_null() {
                    have = version;
                    break;
                }
            }
            if self.context.is_null() {
                return Err(self.failed("no context"));
            }
            self.window = (self.egl.window)(self.display, config, onto, std::ptr::null());
            if self.window.is_null() {
                return Err(self.failed("no window"));
            }
            if (self.egl.current)(self.display, self.window, self.window, self.context) == 0 {
                return Err(self.failed("can't draw"));
            }
        }
        self.name = self.text(0x1f01);
        if pretends(&self.name) && wanted() != Some(true) {
            return Err(format!("{} is no graphics chip", self.name));
        }
        let can = self.text(0x1f03);
        let has = |e: &str| can.split(' ').any(|c| c == e);
        if !has("GL_EXT_texture_format_BGRA8888") {
            return Err(format!("{} has no BGRA textures", self.name));
        }
        self.rows = has("GL_EXT_unpack_subimage");
        // SAFETY: the context is current; one number is written.
        unsafe { (self.gl.get_int)(0x0d33, &mut self.most) };
        if self.most < 1024 {
            return Err(format!("{} has only small textures", self.name));
        }
        self.prepare()?;
        self.import = self.imports(&can);
        Ok(have)
    }

    fn text(&self, what: c_uint) -> String {
        // SAFETY: the context is current. The text belongs to the library and ends with a zero.
        unsafe {
            let t = (self.gl.get_string)(what);
            if t.is_null() {
                return String::new();
            }
            CStr::from_ptr(t).to_string_lossy().into_owned()
        }
    }

    fn program(gl: &Gl, fragment: &CStr) -> Result<c_uint, String> {
        // SAFETY: the context is current, and every pointer is to something that outlives its call.
        unsafe {
            let program = (gl.program)();
            for (kind, text) in [(0x8b31, VERTEX), (0x8b30, fragment)] {
                let s = (gl.shader)(kind);
                (gl.source)(s, 1, &text.as_ptr(), std::ptr::null());
                (gl.compile)(s);
                let mut ok = 0;
                (gl.shader_state)(s, 0x8b81, &mut ok);
                if ok == 0 {
                    return Err("a shader doesn't compile".into());
                }
                (gl.attach)(program, s);
            }
            (gl.name)(program, 0, c"v".as_ptr());
            (gl.link)(program);
            let mut ok = 0;
            (gl.program_state)(program, 0x8b82, &mut ok);
            if ok == 0 {
                return Err("the shaders don't fit together".into());
            }
            Ok(program)
        }
    }

    /// The programs, and all that stays the same between frames.
    fn prepare(&mut self) -> Result<(), String> {
        let gl = &self.gl;
        // SAFETY: the context is current, and every pointer is to something that outlives its call.
        unsafe {
            self.program = Self::program(gl, FRAGMENT)?;
            self.swapped = Self::program(gl, SWAPPED)?;
            let program = self.program;
            (gl.use_program)(program);
            self.opacity = (gl.uniform)(program, c"a".as_ptr());
            (gl.enable_pointer)(0);
            (gl.disable)(0x0bd0); // no dithering: colours stay as they are
            (gl.blend)(1, 0x0303);
            (gl.viewport)(0, 0, self.size.0, self.size.1);
            (gl.colour)(0.0, 0.0, 0.0, 1.0);
            (gl.store)(0x0cf5, 4);
        }
        Ok(())
    }

    /// Makes `t` as large as `s`. True when it is new and has nothing in it.
    fn fit(gl: &Gl, most: i32, t: &mut Texture, s: &Surface) -> bool {
        if t.size == (s.w, s.h) {
            return false;
        }
        Self::forget(gl, t);
        (t.size, t.drawn) = ((s.w, s.h), false);
        for (y, h) in pieces(s.h, most) {
            for (x, w) in pieces(s.w, most) {
                let mut texture = 0;
                // SAFETY: the context is current. Without a picture, the memory is only set aside.
                unsafe {
                    (gl.textures)(1, &mut texture);
                    (gl.bind)(TEXTURE, texture);
                    for (k, v) in [(0x2802, 0x812f), (0x2803, 0x812f), (0x2801, NEAREST)] {
                        (gl.parameter)(TEXTURE, k, v);
                    }
                    (gl.parameter)(TEXTURE, 0x2800, NEAREST);
                    let none = std::ptr::null();
                    (gl.image)(TEXTURE, 0, BGRA as c_int, w, h, 0, BGRA, BYTE, none);
                }
                t.tiles.push(Tile {
                    texture,
                    on: Rect::new(x, y, w, h),
                });
            }
        }
        true
    }

    fn forget(gl: &Gl, t: &mut Texture) {
        for tile in t.tiles.drain(..) {
            // SAFETY: the context is current, and this texture is ours.
            unsafe { (gl.textures_gone)(1, &tile.texture) };
        }
        t.size = (0, 0);
    }

    /// Sends the part `r` of a picture.
    fn send(gl: &Gl, rows: bool, t: &Texture, s: &Surface, r: Rect) {
        let r = r.clip(&s.bounds());
        let format = if t.drawn { RGBA } else { BGRA };
        for tile in &t.tiles {
            let mut p = r.clip(&tile.on);
            if p.empty() {
                continue;
            }
            // Without gaps between the rows only whole ones can be sent, from a picture as wide as the texture.
            let whole = tile.on.w == s.w;
            if !rows && whole {
                (p.x, p.w) = (0, s.w);
            }
            let put = |p: Rect, px: &[u32]| {
                let (x, y) = (p.x - tile.on.x, p.y - tile.on.y);
                // SAFETY: the context is current and the texture bound. `px` starts with the first pixel, and has all
                // rows, each as far from the last as was said.
                unsafe {
                    (gl.part)(TEXTURE, 0, x, y, p.w, p.h, format, BYTE, px.as_ptr().cast());
                }
            };
            let from = |x: i32, y: i32| (y * s.w + x) as usize;
            let end = from(p.x + p.w - 1, p.y + p.h - 1) + 1;
            // SAFETY: the context is current, and this texture is ours.
            unsafe { (gl.bind)(TEXTURE, tile.texture) };
            if rows {
                // SAFETY: as above; the number is that of a whole row.
                unsafe { (gl.store)(ROW_LENGTH, s.w) };
                put(p, &s.px[from(p.x, p.y)..end]);
                // SAFETY: as above.
                unsafe { (gl.store)(ROW_LENGTH, 0) };
            } else if whole {
                put(p, &s.px[from(p.x, p.y)..end]);
            } else {
                for y in p.y..p.y + p.h {
                    let at = from(p.x, y);
                    put(Rect::new(p.x, y, p.w, 1), &s.px[at..at + p.w as usize]);
                }
            }
        }
    }

    /// Sends what changed of a layer.
    pub fn upload(&mut self, l: &mut Launcher, i: usize) {
        self.wake();
        let layer = &mut l.layers[i];
        let t = &mut self.layers[i];
        if layer.s.w <= 1 {
            // It isn't there any more.
            layer.damage.clear();
            return Self::forget(&self.gl, t);
        }
        if Self::fit(&self.gl, self.most, t, &layer.s) {
            layer.damage = vec![layer.s.bounds()];
        }
        for r in std::mem::take(&mut layer.damage) {
            Self::send(&self.gl, self.rows, t, &layer.s, r);
        }
    }

    /// Draws a texture onto four corners of the panel, given as the turns go: top left, top right, bottom left,
    /// bottom right.
    fn quad(&self, texture: c_uint, corners: [(f32, f32); 4], uv: [f32; 4], smooth: bool) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let mut v = [0f32; 16];
        let at = [(0, 1), (2, 1), (0, 3), (2, 3)];
        for ((o, (x, y)), (i, j)) in v.as_chunks_mut::<4>().0.iter_mut().zip(corners).zip(at) {
            *o = [x / w * 2.0 - 1.0, 1.0 - y / h * 2.0, uv[i], uv[j]];
        }
        #[cfg(feature = "nested")]
        if self.under {
            v.iter_mut().skip(1).step_by(4).for_each(|y| *y = -*y);
        }
        let filter = if smooth { LINEAR } else { NEAREST };
        let gl = &self.gl;
        // SAFETY: the context is current. The corners are read before the call that draws returns.
        unsafe {
            (gl.bind)(TEXTURE, texture);
            (gl.parameter)(TEXTURE, 0x2801, filter);
            (gl.parameter)(TEXTURE, 0x2800, filter);
            (gl.pointer)(0, 4, FLOAT, 0, 0, v.as_ptr().cast());
            (gl.draw)(STRIP, 0, 4);
        }
    }

    fn blends(&self, on: bool, opacity: f32) {
        // SAFETY: the context is current.
        unsafe {
            (if on { self.gl.enable } else { self.gl.disable })(BLEND);
            (self.gl.set)(self.opacity, opacity);
        }
    }

    fn put(&self, t: &Turn, p: &Put) {
        let smooth = (p.from.w, p.from.h) != (p.to.w, p.to.h);
        for tile in &self.layers[p.id as usize].tiles {
            let piece = p.from.clip(&tile.on);
            if piece.empty() {
                continue;
            }
            let [l, top, r, b] = share(p.from, p.to, piece);
            let corners = [(l, top), (r, top), (l, b), (r, b)].map(|(x, y)| on_panel(t, x, y));
            let (w, h) = (tile.on.w as f32, tile.on.h as f32);
            let uv = [
                (piece.x - tile.on.x) as f32 / w,
                (piece.y - tile.on.y) as f32 / h,
                (piece.x + piece.w - tile.on.x) as f32 / w,
                (piece.y + piece.h - tile.on.y) as f32 / h,
            ];
            self.quad(tile.texture, corners, uv, smooth);
        }
    }

    /// Draws a scene. [`Gpu::take`] gives it to the display.
    pub fn draw(&mut self, l: &mut Launcher, scene: &[Put], turn: &Turn) {
        for mut t in std::mem::take(&mut self.spin) {
            Self::forget(&self.gl, &mut t);
        }
        #[cfg(feature = "nested")]
        self.snap(l);
        for p in scene {
            self.upload(l, p.id as usize);
        }
        // Also when all of it is covered: chips that draw in tiles needn't read the old picture then.
        // SAFETY: the context is current.
        unsafe { (self.gl.clear)(0x4000) };
        for p in scene {
            let live = p.id == Id::App && p.from == p.to;
            let below = live && self.live.as_ref().is_some_and(|v| v.below);
            if below {
                self.show_live(turn);
            }
            self.blends(below || !l.solid(p.id), 1.0);
            self.put(turn, p);
            if live && !below {
                self.show_live(turn);
            }
        }
    }

    // --- what apps draw with the chip --------------------------------------

    /// Finds what is needed for the buffers of apps. None when the driver can't.
    fn imports(&self, can: &str) -> Option<Import> {
        // SAFETY: the display is started, and what it says of itself ends with a zero.
        let more = unsafe {
            let t = (self.egl.text)(self.display, 0x3055);
            (!t.is_null()).then(|| CStr::from_ptr(t).to_string_lossy().into_owned())?
        };
        let has = |all: &str, e: &str| all.split(' ').any(|c| c == e);
        if !has(&more, "EGL_EXT_image_dma_buf_import") || !has(can, "GL_OES_EGL_image") {
            return None;
        }
        // SAFETY: only looks up a name.
        let find = |n: &CStr| Some(unsafe { (self.egl.find)(n.as_ptr()) }).filter(|p| !p.is_null());
        let mut formats = vec![];
        if has(&more, "EGL_EXT_image_dma_buf_import_modifiers") {
            let ask = find(c"eglQueryDmaBufModifiersEXT")?;
            // SAFETY: the signature that the extension gives for this name.
            let ask = unsafe {
                std::mem::transmute::<
                    Ptr,
                    unsafe extern "C" fn(
                        Ptr,
                        c_int,
                        c_int,
                        *mut u64,
                        *mut c_uint,
                        *mut c_int,
                    ) -> c_uint,
                >(ask)
            };
            for (f, _) in FORMATS {
                let (mut all, mut other, mut n) = ([0u64; 256], [0; 256], 0);
                // SAFETY: both lists are as long as was said, and `n` says how much of them was filled.
                let ok = unsafe {
                    ask(
                        self.display,
                        f as c_int,
                        256,
                        all.as_mut_ptr(),
                        other.as_mut_ptr(),
                        &mut n,
                    )
                };
                let n = if ok == 0 { 0 } else { n.clamp(0, 256) as usize };
                // Some can only be drawn in another way, which can't be read back either.
                let good = (0..n).filter(|i| other[*i] == 0).map(|i| (f, all[i]));
                formats.extend(good);
            }
        }
        formats.extend(FORMATS.map(|f| (f.0, UNSAID)));
        // SAFETY: the signatures that the extensions give for these names.
        unsafe {
            Some(Import {
                image: std::mem::transmute::<
                    Ptr,
                    unsafe extern "C" fn(Ptr, Ptr, c_uint, Ptr, *const c_int) -> Ptr,
                >(find(c"eglCreateImageKHR")?),
                image_gone: std::mem::transmute::<Ptr, unsafe extern "C" fn(Ptr, Ptr) -> c_uint>(
                    find(c"eglDestroyImageKHR")?,
                ),
                onto: std::mem::transmute::<Ptr, unsafe extern "C" fn(c_uint, Ptr)>(find(
                    c"glEGLImageTargetTexture2DOES",
                )?),
                formats,
                device: self.device_number()?,
            })
        }
    }

    /// The device that draws, which isn't always the one that shows.
    fn device_number(&self) -> Option<u64> {
        use std::os::unix::fs::MetadataExt;
        // SAFETY: names are only looked up, with the signatures that the extensions give for them. What they return
        // is checked, and is a path that ends with a zero.
        let node = unsafe {
            let of = (self.egl.find)(c"eglQueryDisplayAttribEXT".as_ptr());
            let text = (self.egl.find)(c"eglQueryDeviceStringEXT".as_ptr());
            let mut device: isize = 0;
            if of.is_null() || text.is_null() {
                None
            } else {
                let of = std::mem::transmute::<
                    Ptr,
                    unsafe extern "C" fn(Ptr, c_int, *mut isize) -> c_uint,
                >(of);
                let text = std::mem::transmute::<
                    Ptr,
                    unsafe extern "C" fn(Ptr, c_int) -> *const c_char,
                >(text);
                (of(self.display, 0x322c, &mut device) != 0 && device != 0)
                    .then(|| text(device as Ptr, 0x3377))
                    .filter(|t| !t.is_null())
                    .map(|t| CStr::from_ptr(t).to_string_lossy().into_owned())
            }
        };
        if let Some(m) = node.and_then(|n| std::fs::metadata(n).ok()) {
            return Some(m.rdev());
        }
        let card = self._card.as_ref()?.as_raw_fd();
        let own = std::fs::metadata(format!("/proc/self/fd/{card}"));
        own.ok().map(|m| m.rdev())
    }

    /// Which buffers apps may bring, and the device to make them on. None when none at all.
    pub fn takes(&self) -> Option<(&[(u32, u64)], u64)> {
        self.import.as_ref().map(|i| (&i.formats[..], i.device))
    }

    /// Another chip may have been used since, for the monitor before this one.
    fn wake(&self) {
        // SAFETY: all of them are ours and live as long as this.
        unsafe {
            if (self.egl.now)() != self.context {
                (self.egl.current)(self.display, self.window, self.window, self.context);
            }
        }
    }

    /// The texture of an app's buffer, with what is in it now.
    fn foreign(&mut self, b: &Arc<Foreign>) -> Option<c_uint> {
        self.wake();
        let i = self.import.as_ref()?;
        if let Some(h) = (self.held.iter()).find(|h| h.of.as_ptr() == Arc::as_ptr(b)) {
            // SAFETY: the context is current, and both are ours. Said again, or a driver may show what was in it.
            unsafe {
                (self.gl.bind)(TEXTURE, h.texture);
                (i.onto)(TEXTURE, h.image);
            }
            return Some(h.texture);
        }
        let mut a = vec![0x3057, b.w, 0x3056, b.h, 0x3271, b.format as c_int];
        // The names for descriptor, offset, pitch, and the two halves of the modifier of each plane.
        const NAMES: [[c_int; 5]; 4] = [
            [0x3272, 0x3273, 0x3274, 0x3443, 0x3444],
            [0x3275, 0x3276, 0x3277, 0x3445, 0x3446],
            [0x3278, 0x3279, 0x327a, 0x3447, 0x3448],
            [0x3440, 0x3441, 0x3442, 0x3449, 0x344a],
        ];
        for ((fd, offset, stride), n) in b.planes.iter().zip(NAMES) {
            a.extend([
                n[0],
                fd.as_raw_fd(),
                n[1],
                *offset as c_int,
                n[2],
                *stride as c_int,
            ]);
            if b.modifier != UNSAID {
                a.extend([
                    n[3],
                    b.modifier as u32 as c_int,
                    n[4],
                    (b.modifier >> 32) as c_int,
                ]);
            }
        }
        a.push(0x3038);
        let none = std::ptr::null_mut();
        // SAFETY: the context is current; the list ends as EGL wants, and the driver takes its own hold of the memory.
        unsafe {
            let image = (i.image)(self.display, none, 0x3270, none, a.as_ptr());
            if image.is_null() {
                (self.egl.error)();
                return None;
            }
            let mut texture = 0;
            (self.gl.textures)(1, &mut texture);
            (self.gl.bind)(TEXTURE, texture);
            for (k, v) in [(0x2802, 0x812f), (0x2803, 0x812f)] {
                (self.gl.parameter)(TEXTURE, k, v);
            }
            (i.onto)(TEXTURE, image);
            if (self.gl.error)() != 0 {
                (self.gl.textures_gone)(1, &texture);
                (i.image_gone)(self.display, image);
                return None;
            }
            let of = Arc::downgrade(b);
            self.held.push(Held { of, image, texture });
            Some(texture)
        }
    }
    /// Whether the driver can use this buffer.
    pub fn knows(&mut self, b: &Arc<Foreign>) -> bool {
        self.foreign(b).is_some()
    }
    /// Gives back the buffers that apps no longer have.
    pub fn sweep(&mut self) {
        if self.held.iter().all(|h| h.of.strong_count() > 0) {
            return;
        }
        self.wake();
        let Some(i) = &self.import else { return };
        let (gl, egl) = (&self.gl, self.display);
        self.held.retain(|h| {
            let stays = h.of.strong_count() > 0;
            if !stays {
                // SAFETY: the context is current, and both are ours and given back once.
                unsafe {
                    (gl.textures_gone)(1, &h.texture);
                    (i.image_gone)(egl, h.image);
                }
            }
            stays
        });
        if self.held.is_empty() && self.aside.1 != 0 {
            // SAFETY: as above.
            unsafe { (gl.textures_gone)(1, &self.aside.1) };
            (self.aside.1, self.aside.2) = (0, (0, 0));
        }
    }

    fn show_live(&mut self, turn: &Turn) {
        let Some(live) = self.live.take() else {
            return;
        };
        let (area, back) = (live.area, live.back);
        let (a, b) = (
            on_panel(turn, area.x as f32, area.y as f32),
            on_panel(turn, (area.x + area.w) as f32, (area.y + area.h) as f32),
        );
        let (l, r) = (a.0.min(b.0) as c_int, a.0.max(b.0) as c_int);
        let (t, d) = (a.1.min(b.1) as c_int, a.1.max(b.1) as c_int);
        let c = |n: u32| (back >> n & 255) as f32 / 255.0;
        // SAFETY: the context is current.
        unsafe {
            (self.gl.enable)(SCISSOR);
            (self.gl.scissor)(l, self.size.1 - d, r - l, d - t);
            (self.gl.colour)(c(16), c(8), c(0), 1.0);
            (self.gl.clear)(0x4000);
        }
        for p in &live.parts {
            let Some(texture) = self.foreign(&p.buffer) else {
                continue;
            };
            self.blends(see_through(p.buffer.format) != Some(false), 1.0);
            let (x, y) = (p.to.x as f32, p.to.y as f32);
            let (r, b) = (x + p.to.w as f32, y + p.to.h as f32);
            let corners = [(x, y), (r, y), (x, b), (r, b)].map(|(x, y)| on_panel(turn, x, y));
            let (uv, same) = seen(&p.buffer, p.from, p.to.w, p.to.h);
            self.quad(texture, corners, uv, !same);
        }
        // SAFETY: the context is current.
        unsafe {
            (self.gl.disable)(SCISSOR);
            (self.gl.colour)(0.0, 0.0, 0.0, 1.0);
        }
        self.live = Some(live);
    }

    /// The part `from` of an app's buffer for the processor, `w` by `h` large. It waits until the app's drawing is
    /// done, so this is only for when nothing else will do.
    pub fn read(&mut self, b: &Arc<Foreign>, from: [f64; 4], w: i32, h: i32) -> Option<Surface> {
        if w <= 0 || h <= 0 || w.max(h) > self.most {
            return None;
        }
        let texture = self.foreign(b)?;
        let gl = &self.gl;
        // SAFETY: the context is current. Without a picture, the memory is only set aside.
        let whole = unsafe {
            if self.aside.0 == 0 {
                (gl.targets)(1, &mut self.aside.0);
            }
            (gl.target)(TARGET, self.aside.0);
            let (mw, mh) = self.aside.2;
            if mw < w || mh < h {
                (mw < 1).then(|| (gl.textures)(1, &mut self.aside.1));
                self.aside.2 = (mw.max(w), mh.max(h));
                (gl.bind)(TEXTURE, self.aside.1);
                (gl.parameter)(TEXTURE, 0x2801, NEAREST);
                (gl.parameter)(TEXTURE, 0x2800, NEAREST);
                let (w, h) = self.aside.2;
                (gl.image)(
                    TEXTURE,
                    0,
                    RGBA as c_int,
                    w,
                    h,
                    0,
                    RGBA,
                    BYTE,
                    std::ptr::null(),
                );
                (gl.target_on)(TARGET, 0x8ce0, TEXTURE, self.aside.1, 0);
            }
            (gl.target_state)(TARGET) == 0x8cd5
        };
        let mut s = Surface::new(w, h);
        if whole {
            // SAFETY: as above.
            unsafe {
                (gl.use_program)(self.swapped);
                (gl.viewport)(0, 0, w, h);
                (gl.disable)(BLEND);
            }
            let (uv, same) = seen(b, from, w, h);
            // The first row that is read is the lowest one.
            let (r, d) = (self.size.0 as f32, self.size.1 as f32);
            self.quad(texture, [(0.0, d), (r, d), (0.0, 0.0), (r, 0.0)], uv, !same);
            // SAFETY: the picture has room for as many pixels, and four bytes for each.
            unsafe { (self.gl.read)(0, 0, w, h, RGBA, BYTE, s.px.as_mut_ptr().cast()) };
        }
        let gl = &self.gl;
        // SAFETY: the context is current.
        let e = unsafe {
            (gl.target)(TARGET, 0);
            (gl.use_program)(self.program);
            (gl.viewport)(0, 0, self.size.0, self.size.1);
            (gl.error)()
        };
        if see_through(b.format) == Some(false) {
            s.px.iter_mut().for_each(|p| *p |= 0xff00_0000);
        }
        (whole && e == 0).then_some(s)
    }

    /// Draws one moment of turning.
    pub fn draw_spin(&mut self, s: &Spin) {
        if self.spin.is_empty() {
            for pic in s.pictures() {
                let mut t = Texture::default();
                Self::fit(&self.gl, self.most, &mut t, pic);
                Self::send(&self.gl, self.rows, &t, pic, pic.bounds());
                self.spin.push(t);
            }
        }
        // SAFETY: the context is current.
        unsafe { (self.gl.clear)(0x4000) };
        let m = s.moment();
        let (sin, cos) = m.angle.sin_cos();
        let corners = [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)].map(|(x, y)| {
            let (x, y) = (x * m.w, y * m.h);
            (m.cx + x * cos - y * sin, m.cy + x * sin + y * cos)
        });
        for (t, opacity) in self.spin.iter().zip([1.0, m.fade]) {
            self.blends(opacity < 1.0, opacity);
            if opacity > 0.0
                && let Some(tile) = t.tiles.first()
            {
                self.quad(tile.texture, corners, [0.0, 0.0, 1.0, 1.0], true);
            }
        }
    }

    /// The frame just drawn. It stays as it is until two more were shown.
    pub fn take(&mut self) -> Result<Frame, String> {
        // SAFETY: only reads the last error.
        let e = unsafe { (self.gl.error)() };
        if e != 0 {
            return Err(format!("OpenGL error {e:#x}"));
        }
        let gbm = self.gbm.as_ref().ok_or("it draws in a window")?;
        // SAFETY: the window belongs to this display, and the surface to this window. A buffer is only locked after a
        // swap, as GBM wants.
        unsafe {
            if (self.egl.swap)(self.display, self.window) == 0 {
                return Err(self.failed("can't show"));
            }
            let b = (gbm.lock)(self.surface);
            if b.is_null() {
                return Err("no buffer for the display".into());
            }
            self.shown.push(b as usize);
            Ok(Frame {
                key: b as usize,
                handle: (gbm.handle)(b).number,
                pitch: (gbm.stride)(b),
            })
        }
    }

    fn release(&self, frame: usize) {
        if let Some(gbm) = &self.gbm {
            // SAFETY: locked before, and given back once.
            unsafe { (gbm.release)(self.surface, frame as Ptr) };
        }
    }
    /// Gives back all frames but the newest, which the display shows by now.
    pub fn settle(&mut self) {
        self.wake();
        while self.shown.len() > 1 {
            let b = self.shown.remove(0);
            self.release(b);
        }
    }
    /// The display didn't take the newest frame.
    pub fn refused(&mut self) {
        if let Some(b) = self.shown.pop() {
            self.release(b);
        }
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: each is given back once, the newest first, and only what was made. Textures go with the context.
        unsafe {
            if !self.display.is_null() {
                self.live = None;
                if let Some(i) = &self.import {
                    for h in self.held.drain(..) {
                        (i.image_gone)(self.display, h.image);
                    }
                }
                let none = std::ptr::null_mut();
                (self.egl.current)(self.display, none, none, none);
                if !self.window.is_null() {
                    for b in std::mem::take(&mut self.shown) {
                        self.release(b);
                    }
                    (self.egl.window_gone)(self.display, self.window);
                }
                if !self.context.is_null() {
                    (self.egl.context_gone)(self.display, self.context);
                }
                (self.egl.terminate)(self.display);
            }
            if let Some(gbm) = &self.gbm {
                if !self.surface.is_null() {
                    (gbm.surface_gone)(self.surface);
                }
                if !self.device.is_null() {
                    (gbm.device_gone)(self.device);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_layers_come_in_pieces() {
        assert_eq!(pieces(10, 4).collect::<Vec<_>>(), [(0, 4), (4, 4), (8, 2)]);
        assert_eq!(pieces(4, 4).collect::<Vec<_>>(), [(0, 4)]);
        // Two pieces of an enlarged layer meet without a gap.
        let (from, to) = (Rect::new(10, 0, 20, 10), Rect::new(0, 5, 40, 20));
        let a = share(from, to, Rect::new(10, 0, 5, 10));
        let b = share(from, to, Rect::new(15, 0, 15, 10));
        assert_eq!(a, [0.0, 5.0, 10.0, 25.0]);
        assert_eq!((b[0], b[2]), (a[2], 40.0));
    }

    #[test]
    fn corners_turn_as_layers_do() {
        for n in 0..4 {
            let t = Turn {
                n,
                on: Rect::new(0, 3, 40, 20),
            };
            let r = Rect::new(2, 5, 7, 4);
            let to = t.place(r);
            let (a, b) = (
                on_panel(&t, r.x as f32, r.y as f32),
                on_panel(&t, (r.x + r.w) as f32, (r.y + r.h) as f32),
            );
            let left = a.0.min(b.0) as i32;
            let top = a.1.min(b.1) as i32;
            assert_eq!((left, top), (to.x, to.y), "{n}");
            let size = ((a.0 - b.0).abs() as i32, (a.1 - b.1).abs() as i32);
            assert_eq!(size, (to.w, to.h), "{n}");
        }
    }

    /// The picture as it is drawn now.
    fn seen(g: &Gpu) -> Surface {
        let (w, h) = g.size;
        let mut raw = vec![0u8; (w * h * 4) as usize];
        // SAFETY: the context is current, and there is room for four bytes of each pixel.
        unsafe { (g.gl.read)(0, 0, w, h, 0x1908, BYTE, raw.as_mut_ptr().cast()) };
        let mut s = Surface::new(w, h);
        let rows = raw.chunks_exact(w as usize * 4).rev();
        for (o, row) in s.px.chunks_exact_mut(w as usize).zip(rows) {
            for (o, p) in o.iter_mut().zip(row.as_chunks::<4>().0) {
                *o = 0xff00_0000 | (p[0] as u32) << 16 | (p[1] as u32) << 8 | p[2] as u32;
            }
        }
        s
    }

    /// The largest difference of one colour, and how many pixels differ by more than two.
    fn apart(a: &Surface, b: &Surface) -> (u32, usize) {
        let far = |a: u32, b: u32| {
            let one = |s: u32| (a >> s & 255).abs_diff(b >> s & 255);
            one(0).max(one(8)).max(one(16))
        };
        let all: Vec<u32> = a.px.iter().zip(&b.px).map(|(a, b)| far(*a, *b)).collect();
        let many = all.iter().filter(|d| **d > 2).count();
        (all.into_iter().max().unwrap_or(0), many)
    }

    /// Needs a card that nobody else uses: `PSHELL_GPU=1 cargo test on_a_card -- --ignored`.
    #[test]
    #[ignore = "needs a graphics card"]
    fn on_a_card_it_draws_what_the_processor_does() {
        use crate::launcher::{Launcher, Touch};
        let card = std::fs::File::options()
            .read(true)
            .write(true)
            .open(std::env::var("PSHELL_CARD").unwrap_or("/dev/dri/card0".into()))
            .unwrap();
        let (w, h) = (720, 1440);
        let cfg = crate::config::Config::load(std::path::Path::new("/nonexistent"));
        let mut l = Launcher::new(w, h, 2.0, cfg, crate::apps::all(true)).unwrap();
        let mut t = 1.0;
        for n in 0..4u8 {
            // The panel stands or lies, so that the shell's own picture is always the same size.
            let on = if n % 2 == 0 { (w, h) } else { (h, w) };
            let mut g = Gpu::new(card.try_clone().unwrap().into(), on.0, on.1).unwrap();
            g.most = if n == 3 { 1024 } else { g.most }; // layers in pieces
            g.rows = n != 2 && g.rows; // and without parts of rows
            let turn = Turn {
                n,
                on: Rect::new(0, 0, on.0, on.1),
            };
            let mut frames = 0;
            let mut look = |l: &mut Launcher, g: &mut Gpu, what: &str| {
                let scene = l.scene();
                g.settle();
                g.draw(l, &scene, &turn);
                let have = seen(g);
                g.take().unwrap();
                let mut want = Surface::new(w, h);
                l.compose_scene(&mut want, &scene);
                let mut turned = Surface::new(on.0, on.1);
                crate::screen::turn::turned(&want, want.bounds(), turn, |x, y, px| {
                    turned.px[(y * on.0 + x) as usize..][..px.len()].copy_from_slice(px)
                });
                // The chip mixes neighbours when it enlarges; the processor takes the nearest.
                let scaled = scene
                    .iter()
                    .any(|p| (p.from.w, p.from.h) != (p.to.w, p.to.h));
                let (most, many) = apart(&have, &turned);
                assert!(
                    scaled || most <= 2,
                    "{what}, turned {n}: {most} in {many} pixels"
                );
                frames += 1;
            };
            look(&mut l, &mut g, "home");
            let (x, y) = (w as f32 * 0.5, h as f32 * 0.9);
            l.touch(Touch::Down, x, y, t);
            for i in 0..24 {
                t += 1.0 / 60.0;
                l.touch(Touch::Move, x, y - i as f32 * h as f32 * 0.025, t);
                l.tick(t, 1.0 / 60.0);
                look(&mut l, &mut g, "the app list opens");
            }
            l.touch(Touch::Up, x, h as f32 * 0.3, t);
            for _ in 0..40 {
                t += 1.0 / 60.0;
                l.tick(t, 1.0 / 60.0);
                look(&mut l, &mut g, "the app list is there");
            }
            l.home();
            l.show("notes", "");
            for _ in 0..60 {
                t += 1.0 / 60.0;
                l.tick(t, 1.0 / 60.0);
                look(&mut l, &mut g, "an app opens");
            }
            l.home();
            for _ in 0..60 {
                t += 1.0 / 60.0;
                l.tick(t, 1.0 / 60.0);
            }
            assert_eq!(frames, 125);
        }
    }

    /// Needs a card that nobody else uses: `PSHELL_GPU=1 cargo test on_a_card -- --ignored`.
    #[test]
    #[ignore = "needs a graphics card"]
    fn on_a_card_an_apps_buffer_is_shown_and_read() {
        use drm::buffer::{Buffer, DrmFourcc};
        use drm::control::Device as _;
        struct Card(std::fs::File);
        impl std::os::fd::AsFd for Card {
            fn as_fd(&self) -> std::os::fd::BorrowedFd<'_> {
                self.0.as_fd()
            }
        }
        impl drm::Device for Card {}
        impl drm::control::Device for Card {}
        let open = || {
            std::fs::File::options()
                .read(true)
                .write(true)
                .open(std::env::var("PSHELL_CARD").unwrap_or("/dev/dri/card0".into()))
                .unwrap()
        };
        // An app opens the card for itself.
        let (file, card) = (open(), Card(open()));
        // No two rows and columns are the same, and half of it can be seen through.
        let (bw, bh) = (300, 200);
        let pixel = |x: i32, y: i32| {
            let a = if x < bw / 2 { 255 } else { 128 };
            let c = |v: i32| (v % 256 * a / 255) as u32;
            (a as u32) << 24 | c(x) << 16 | c(y) << 8 | c(x + y)
        };
        let mut dumb = card
            .create_dumb_buffer((bw as u32, bh as u32), DrmFourcc::Argb8888, 32)
            .unwrap();
        let stride = dumb.pitch();
        let mut map = card.map_dumb_buffer(&mut dumb).unwrap();
        for y in 0..bh {
            for x in 0..bw {
                let at = y as usize * stride as usize + x as usize * 4;
                map[at..at + 4].copy_from_slice(&pixel(x, y).to_le_bytes());
            }
        }
        drop(map);
        let made = |format| {
            let fd = card.buffer_to_prime_fd(dumb.handle(), 0).unwrap();
            Arc::new(Foreign {
                w: bw,
                h: bh,
                format,
                modifier: UNSAID,
                planes: vec![(fd, 0, stride)],
            })
        };
        let all = [0.0, 0.0, bw as f64, bh as f64];
        let (w, h) = (400, 600);
        for n in 0..4u8 {
            let on = if n % 2 == 0 { (w, h) } else { (h, w) };
            let mut g = Gpu::new(file.try_clone().unwrap().into(), on.0, on.1).unwrap();
            if g.name.contains("virgl") {
                // What the processor writes into a plain buffer never gets to the chip of a virtual machine's host.
                return eprintln!("not on virgl: there only the chip can fill a buffer");
            }
            assert!(g.takes().is_some_and(|(f, d)| !f.is_empty() && d != 0));
            let (see, solid) = (made(0x3432_5241), made(XR24));
            assert!(g.knows(&see) && g.knows(&solid));

            // A chip from before that goes takes the thread's context with it.
            drop(Gpu::new(open().into(), on.0, on.1).unwrap());

            // Read back: all of it, a part, and without what is see-through.
            let s = g.read(&see, all, bw, bh).unwrap();
            assert!((0..bh).all(|y| (0..bw).all(|x| s.at(x, y) == pixel(x, y))));
            let s = g.read(&see, [40.0, 30.0, 20.0, 10.0], 20, 10).unwrap();
            assert_eq!((s.at(0, 0), s.at(19, 9)), (pixel(40, 30), pixel(59, 39)));
            let s = g.read(&solid, all, bw, bh).unwrap();
            assert_eq!(s.at(200, 5), pixel(200, 5) | 0xff00_0000);
            assert_eq!(
                g.read(&see, all, 90, 60).map(|s| (s.w, s.h)),
                Some((90, 60))
            );

            // On the screen, also cut off and turned: the same as when the processor puts it there.
            let turn = Turn {
                n,
                on: Rect::new(0, 0, on.0, on.1),
            };
            let (area, back) = (Rect::new(0, 50, w, 500), 0xff20_4060);
            let to = [Rect::new(20, 80, bw, bh), Rect::new(250, 450, bw, bh)];
            let parts = to.map(|to| Part {
                buffer: see.clone(),
                from: all,
                to,
            });
            let mut want = Surface::new(w, h);
            want.clear(want.bounds(), 0xff00_0000);
            want.clear(area, back);
            let own = g.read(&see, all, bw, bh).unwrap();
            for t in to {
                let c = t.clip(&area);
                let from = Rect::new(c.x - t.x, c.y - t.y, c.w, c.h);
                want.draw(&own, from, c.x, c.y, 1.0);
            }
            let mut turned = Surface::new(on.0, on.1);
            crate::screen::turn::turned(&want, want.bounds(), turn, |x, y, px| {
                turned.px[(y * on.0 + x) as usize..][..px.len()].copy_from_slice(px)
            });
            g.live = Some(Live {
                area,
                back,
                parts: parts.to_vec(),
                below: false,
            });
            // SAFETY: the context is current.
            unsafe { (g.gl.clear)(0x4000) };
            g.show_live(&turn);
            let (most, many) = apart(&seen(&mut g), &turned);
            assert!(most <= 2, "turned {n}: {most} in {many} pixels");

            // An app that closes takes its buffers with it.
            drop((parts, see, solid));
            g.sweep();
            assert_eq!(g.held.len(), 1, "only the one that is shown");
            g.live = None;
            g.sweep();
            assert!(g.held.is_empty());
        }
    }

    #[test]
    fn the_processor_is_no_chip() {
        assert!(pretends("llvmpipe (LLVM 19.1.7, 128 bits)"));
        assert!(!pretends("FD618") && !pretends("Mali-T860 (Panfrost)"));
    }
}
