// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pictures that apps draw with the graphics chip. They stay in its memory: an app hands over the buffer itself, not
//! what is in it. The chip shows it where it can, and it is only read back when the processor needs it.

use super::*;
use crate::screen::gpu::{self, Foreign, Part, Shared, UNSAID};
use std::sync::Mutex;
use wayland_protocols::wp::linux_dmabuf::zv1::server::{
    zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
    zwp_linux_dmabuf_feedback_v1::{self, ZwpLinuxDmabufFeedbackV1},
    zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
};

/// The chip, and what apps are told of it.
pub(super) struct Chip {
    gpu: Shared,
    formats: Vec<(u32, u64)>,
    device: u64,
    /// The formats as apps read them.
    table: (OwnedFd, u32),
}

/// Sixteen bytes for each format: its number, four empty ones, and how its memory is arranged.
fn table(formats: &[(u32, u64)]) -> Vec<u8> {
    let one = |&(f, m): &(u32, u64)| {
        let mut b = [0; 16];
        b[..4].copy_from_slice(&f.to_ne_bytes());
        b[8..].copy_from_slice(&m.to_ne_bytes());
        b
    };
    formats.iter().flat_map(one).collect()
}

fn shared(bytes: &[u8]) -> Option<OwnedFd> {
    use std::io::Write;
    use std::os::fd::FromRawFd;
    let how = libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING;
    // SAFETY: the name is a C string, and the result is checked before it is used.
    let fd = unsafe { libc::memfd_create(c"formats".as_ptr(), how) };
    if fd < 0 {
        return None;
    }
    // SAFETY: a new descriptor that nothing else owns.
    let mut f = unsafe { std::fs::File::from_raw_fd(fd) };
    f.write_all(bytes).ok()?;
    let all = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_WRITE | libc::F_SEAL_SEAL;
    // SAFETY: only forbids changes. All apps get the same file.
    unsafe { libc::fcntl(fd, libc::F_ADD_SEALS, all) };
    Some(f.into())
}

impl State {
    /// Lets apps draw with this chip, from the next one on. Once is enough.
    pub fn offer_chip(&mut self, gpu: Option<Shared>) {
        let Some(gpu) = gpu.filter(|_| self.chip.is_none()) else {
            return;
        };
        let Some((formats, device)) = gpu.borrow().takes().map(|(f, d)| (f.to_vec(), d)) else {
            return;
        };
        let bytes = table(&formats);
        let Some(fd) = shared(&bytes) else { return };
        self.chip = Some(Chip {
            gpu,
            formats,
            device,
            table: (fd, bytes.len() as u32),
        });
        (self.dh).create_global::<State, ZwpLinuxDmabufV1, ()>(4, ());
    }
    /// After another monitor the display has another one. Buffers go over to that by themselves.
    pub fn change_chip(&mut self, gpu: Option<Shared>) {
        if let (Some(c), Some(gpu)) = (&mut self.chip, gpu) {
            c.gpu = gpu;
        }
    }
    pub fn has_chip(&self) -> bool {
        self.chip.is_some()
    }

    /// Lets go of what apps no longer have.
    pub fn sweep(&self) {
        if let Some(c) = &self.chip {
            c.gpu.borrow_mut().sweep();
        }
    }

    /// Draws a buffer of the chip into the processor's picture, as large as `to`, cut to `area`.
    pub(super) fn fetch(
        &self,
        on: &mut Surface,
        b: &Arc<Foreign>,
        area: Rect,
        to: Rect,
        from: [f64; 4],
    ) {
        let r = area.clip(&to).clip(&on.bounds());
        let Some(c) = self.chip.as_ref().filter(|_| !r.empty()) else {
            return;
        };
        let (kx, ky) = (from[2] / to.w as f64, from[3] / to.h as f64);
        let part = [
            from[0] + (r.x - to.x) as f64 * kx,
            from[1] + (r.y - to.y) as f64 * ky,
            r.w as f64 * kx,
            r.h as f64 * ky,
        ];
        if let Some(s) = c.gpu.borrow_mut().read(b, part, r.w, r.h) {
            on.draw(&s, s.bounds(), r.x, r.y, 1.0);
        }
    }

    /// Draws parts that the chip has shown until now into the processor's picture.
    pub fn fetch_all(&self, on: &mut Surface, area: Rect, back: u32, parts: &[Part]) {
        on.clear(area, back);
        for p in parts {
            self.fetch(on, &p.buffer, area, p.to, p.from);
        }
    }

    /// What the app in front shows, if all of it is in the chip's memory.
    pub fn parts(&self) -> Option<Vec<Part>> {
        self.parts_of(self.stack())
    }
    /// The same for a window of the desktop.
    pub fn window_parts(&self, id: u32) -> Option<Vec<Part>> {
        let mut all = vec![];
        self.with_parts(&self.win(id)?, &mut all, 0);
        self.parts_of(all)
    }
    fn parts_of(&self, all: Vec<ObjectId>) -> Option<Vec<Part>> {
        self.chip.as_ref()?;
        let mut out = vec![];
        for id in all {
            let s = self.surfs.get(&id)?;
            let Some(p) = s.picture() else { continue };
            let Source::Chip(b) = &p.source else {
                return None;
            };
            let ((x, y), (w, h, same)) = (self.place(&id, 0), s.extent(self.k));
            out.push(Part {
                buffer: b.clone(),
                from: if same {
                    [0.0, 0.0, p.w as f64, p.h as f64]
                } else {
                    s.part(p)
                },
                to: Rect::new(x, y, w, h),
            });
        }
        (!out.is_empty()).then_some(out)
    }
    fn tell(&self, f: &ZwpLinuxDmabufFeedbackV1) {
        let Some(c) = &self.chip else { return };
        let device = c.device.to_ne_bytes().to_vec();
        f.format_table(c.table.0.as_fd(), c.table.1);
        f.main_device(device.clone());
        f.tranche_target_device(device);
        f.tranche_flags(zwp_linux_dmabuf_feedback_v1::TrancheFlags::empty());
        let all = (0..c.formats.len() as u16).flat_map(|i| i.to_ne_bytes());
        f.tranche_formats(all.collect());
        f.tranche_done();
        f.done();
    }
}

// --- the protocol -----------------------------------------------------------

impl GlobalDispatch<ZwpLinuxDmabufV1, ()> for State {
    fn bind(
        st: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwpLinuxDmabufV1>,
        _: &(),
        init: &mut DataInit<'_, State>,
    ) {
        let d = init.init(new, ());
        let Some(c) = st.chip.as_ref().filter(|_| d.version() < 4) else {
            return;
        };
        for (i, &(f, m)) in c.formats.iter().enumerate() {
            if d.version() == 3 {
                d.modifier(f, (m >> 32) as u32, m as u32);
            } else if !c.formats[..i].iter().any(|o| o.0 == f) {
                d.format(f);
            }
        }
    }
}

#[derive(Default)]
pub(super) struct Making(Mutex<Option<Vec<Plane>>>, std::sync::atomic::AtomicBool);
struct Plane {
    fd: OwnedFd,
    n: u32,
    offset: u32,
    stride: u32,
    modifier: u64,
}

impl Dispatch<ZwpLinuxDmabufV1, ()> for State {
    fn request(
        st: &mut State,
        _: &Client,
        _: &ZwpLinuxDmabufV1,
        r: zwp_linux_dmabuf_v1::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        use zwp_linux_dmabuf_v1::Request as R;
        match r {
            R::CreateParams { params_id } => {
                init.init(params_id, Making::default());
            }
            R::GetDefaultFeedback { id } | R::GetSurfaceFeedback { id, .. } => {
                let f = init.init(id, ());
                st.tell(&f);
            }
            _ => {}
        }
    }
}
impl Dispatch<ZwpLinuxDmabufFeedbackV1, ()> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &ZwpLinuxDmabufFeedbackV1,
        _: zwp_linux_dmabuf_feedback_v1::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

/// Puts the planes together. What is wrong with them otherwise.
fn whole(
    all: Vec<Plane>,
    (w, h): (i32, i32),
    format: u32,
) -> Result<Foreign, (zwp_linux_buffer_params_v1::Error, &'static str)> {
    use zwp_linux_buffer_params_v1::Error as E;
    if gpu::see_through(format).is_none() {
        return Err((E::InvalidFormat, "not a format that was offered"));
    }
    if w <= 0 || h <= 0 || w > 1 << 14 || h > 1 << 14 {
        return Err((E::InvalidDimensions, "no such size"));
    }
    let mut all = all;
    all.sort_by_key(|p| p.n);
    if all.is_empty() || all.iter().enumerate().any(|(i, p)| p.n != i as u32) {
        return Err((E::Incomplete, "a plane is missing"));
    }
    let modifier = all[0].modifier;
    if all.iter().any(|p| p.modifier != modifier) {
        return Err((E::InvalidFormat, "the planes are arranged differently"));
    }
    // How long it has to be is only known for plain rows. The driver looks at the rest.
    if modifier == 0 || modifier == UNSAID && all.len() == 1 {
        let p = &all[0];
        // SAFETY: only asks how long the buffer is.
        let long = unsafe { libc::lseek(p.fd.as_raw_fd(), 0, libc::SEEK_END) };
        let end = p.offset as i64 + p.stride as i64 * h as i64;
        if modifier == 0 && (p.stride as i64) < w as i64 * 4 || long > 0 && end > long as i64 {
            return Err((E::OutOfBounds, "the picture is larger than its buffer"));
        }
    }
    Ok(Foreign {
        w,
        h,
        format,
        modifier,
        planes: (all.into_iter())
            .map(|p| (p.fd, p.offset, p.stride))
            .collect(),
    })
}

impl Dispatch<ZwpLinuxBufferParamsV1, Making> for State {
    fn request(
        st: &mut State,
        client: &Client,
        res: &ZwpLinuxBufferParamsV1,
        r: zwp_linux_buffer_params_v1::Request,
        making: &Making,
        dh: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        use std::sync::atomic::Ordering::SeqCst;
        use zwp_linux_buffer_params_v1::{Error as E, Request as R};
        let Ok(mut planes) = making.0.lock() else {
            return;
        };
        let (size, format, flags, id) = match r {
            R::Add {
                fd,
                plane_idx: n,
                offset,
                stride,
                modifier_hi,
                modifier_lo,
            } => {
                if making.1.load(SeqCst) {
                    return res.post_error(E::AlreadyUsed, "it is a buffer already");
                }
                let all = planes.get_or_insert_default();
                if n > 3 {
                    return res.post_error(E::PlaneIdx, "no picture has as many planes");
                }
                if all.iter().any(|p| p.n == n) {
                    return res.post_error(E::PlaneSet, "this plane is there already");
                }
                let modifier = (modifier_hi as u64) << 32 | modifier_lo as u64;
                all.push(Plane {
                    fd,
                    n,
                    offset,
                    stride,
                    modifier,
                });
                return;
            }
            R::Create {
                width,
                height,
                format,
                flags,
            } => ((width, height), format, flags, None),
            R::CreateImmed {
                buffer_id,
                width,
                height,
                format,
                flags,
            } => ((width, height), format, flags, Some(buffer_id)),
            _ => return,
        };
        if making.1.swap(true, SeqCst) {
            return res.post_error(E::AlreadyUsed, "it is a buffer already");
        }
        let made = match whole(planes.take().unwrap_or_default(), size, format) {
            Ok(m) => Arc::new(m),
            Err((e, what)) => return res.post_error(e, what),
        };
        let plain = flags == WEnum::Value(zwp_linux_buffer_params_v1::Flags::empty());
        let known = plain
            && (st.chip.as_ref()).is_some_and(|c| {
                let mut gpu = c.gpu.borrow_mut();
                gpu.sweep();
                gpu.knows(&made)
            });
        let picture = Picture {
            w: made.w,
            h: made.h,
            alpha: gpu::see_through(format) != Some(false),
            source: Source::Chip(made),
        };
        match id {
            Some(id) if known => drop(init.init(id, picture)),
            Some(_) => res.post_error(E::InvalidWlBuffer, "the driver can't use this buffer"),
            None if known => {
                if let Ok(b) = client.create_resource::<WlBuffer, _, State>(dh, 1, picture) {
                    res.created(&b);
                }
            }
            None => res.failed(),
        }
    }
}

impl Dispatch<WlBuffer, Picture> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &WlBuffer,
        _: <WlBuffer as Resource>::Request,
        _: &Picture,
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plane(n: u32, stride: u32, modifier: u64) -> Plane {
        let fd = shared(&[0; 4096]).unwrap();
        Plane {
            fd,
            n,
            offset: 0,
            stride,
            modifier,
        }
    }

    #[test]
    fn only_whole_pictures() {
        use zwp_linux_buffer_params_v1::Error as E;
        const XR24: u32 = 0x3432_5258;
        let why = |all, size, f| whole(all, size, f).err().map(|e| e.0);
        assert_eq!(why(vec![plane(0, 128, 0)], (32, 32), XR24), None);
        assert_eq!(why(vec![], (32, 32), XR24), Some(E::Incomplete));
        assert_eq!(
            why(vec![plane(1, 128, 0)], (32, 32), XR24),
            Some(E::Incomplete)
        );
        assert_eq!(
            why(vec![plane(0, 128, 0)], (32, 33), XR24),
            Some(E::OutOfBounds)
        );
        assert_eq!(
            why(vec![plane(0, 64, 0)], (32, 32), XR24),
            Some(E::OutOfBounds)
        );
        assert_eq!(
            why(vec![plane(0, 128, 0)], (0, 32), XR24),
            Some(E::InvalidDimensions)
        );
        assert_eq!(
            why(vec![plane(0, 128, 0)], (32, 32), 7),
            Some(E::InvalidFormat)
        );
        let two = vec![plane(0, 128, 5), plane(1, 128, 6)];
        assert_eq!(why(two, (32, 32), XR24), Some(E::InvalidFormat));
    }

    #[test]
    fn a_table_as_apps_read_it() {
        let t = table(&[(1, 2), (3, UNSAID)]);
        assert_eq!(t.len(), 32);
        assert_eq!(t[16..20], 3u32.to_ne_bytes());
        assert_eq!(t[24..], UNSAID.to_ne_bytes());
    }
}
