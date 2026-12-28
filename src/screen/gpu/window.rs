// SPDX-License-Identifier: AGPL-3.0-or-later
//! The chip draws in a window of another Wayland compositor instead of for a display.

use super::*;
use wayland_client::protocol::wl_surface::WlSurface;
use wayland_client::{Connection, Proxy};

functions!(Way, c"libwayland-egl.so.1", {
    create = c"wl_egl_window_create": fn(Ptr, c_int, c_int) -> Ptr;
    resize = c"wl_egl_window_resize": fn(Ptr, c_int, c_int, c_int, c_int);
    destroy = c"wl_egl_window_destroy": fn(Ptr);
});
functions!(Pace, c"libEGL.so.1", {
    interval = c"eglSwapInterval": fn(Ptr, c_int) -> c_uint;
});

/// The window as EGL knows it.
pub(super) struct Around {
    way: Way,
    window: Ptr,
    /// Stays open as long as the driver uses it: others hold on to the chip as well.
    _conn: Connection,
}

impl Drop for Around {
    fn drop(&mut self) {
        // SAFETY: made by the same library, and given back once. EGL is done with it: this is a field of what uses it.
        unsafe { (self.way.destroy)(self.window) };
    }
}

impl Gpu {
    pub fn in_window(
        conn: &Connection,
        surface: &WlSurface,
        (w, h): (i32, i32),
    ) -> Result<Gpu, String> {
        let display: Ptr = conn.backend().display_ptr().cast();
        let mut g = Gpu::unstarted(w, h)?;
        let (way, pace) = (Way::load()?, Pace::load()?);
        // SAFETY: the surface is alive.
        let window = unsafe { (way.create)(surface.id().as_ptr().cast(), w, h) };
        if window.is_null() {
            return Err("no window for it".into());
        }
        g.around = Some(Around {
            way,
            window,
            _conn: conn.clone(),
        });
        // Exactly eight bits of each colour, and nothing that the compositor could see through.
        let plain = |g: &Gpu, c: Ptr| {
            [(0x3024, 8), (0x3023, 8), (0x3022, 8), (0x3021, 0)]
                .iter()
                .all(|&(what, n)| g.config(c, what) == n)
        };
        // Only the blur needs version 3. A chip without it still draws everything else.
        let version = g.begin((0x31d8, display), window, &[3, 2], plain)?;
        // SAFETY: the display is started and the context current. The shell waits for the compositor by itself.
        unsafe { (pace.interval)(g.display, 0) };
        let blur = if version < 3 {
            Err("the chip has only OpenGL ES 2".into())
        } else {
            blur::Blur::new(&g)
        };
        g.blur = blur
            .inspect_err(|e| eprintln!("the processor blurs: {e}"))
            .ok();
        Ok(g)
    }

    pub fn resize(&mut self, w: i32, h: i32) {
        self.wake();
        self.size = (w, h);
        if let Some(a) = &self.around {
            // SAFETY: the window is alive, and so is the context.
            unsafe {
                (a.way.resize)(a.window, w, h, 0, 0);
                (self.gl.viewport)(0, 0, w, h);
            }
        }
    }

    /// Gives what was drawn to the compositor.
    pub fn show(&mut self) -> Result<(), String> {
        // SAFETY: only reads the last error.
        let e = unsafe { (self.gl.error)() };
        if e != 0 {
            return Err(format!("OpenGL error {e:#x}"));
        }
        // SAFETY: the window belongs to this display.
        if unsafe { (self.egl.swap)(self.display, self.window) } == 0 {
            return Err(self.failed("can't show"));
        }
        Ok(())
    }

    pub fn black(&mut self) -> Result<(), String> {
        self.wake();
        // SAFETY: the context is current.
        unsafe { (self.gl.clear)(0x4000) };
        self.show()
    }
}
