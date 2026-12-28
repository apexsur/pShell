// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pictures that apps draw on the graphics chip and hand over without copying (linux-dmabuf). Only offered where
//! the shell puts its own layers together on the chip as well.
#![cfg_attr(not(feature = "nested"), allow(dead_code))]

use super::*;
use std::io::Write;
use std::os::fd::FromRawFd;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use wayland_protocols::wp::linux_dmabuf::zv1::server::{
    zwp_linux_buffer_params_v1::{self, ZwpLinuxBufferParamsV1},
    zwp_linux_dmabuf_feedback_v1::{TrancheFlags, ZwpLinuxDmabufFeedbackV1},
    zwp_linux_dmabuf_v1::{self, ZwpLinuxDmabufV1},
};

const fn code(s: &[u8; 4]) -> u32 {
    u32::from_le_bytes(*s)
}
/// Eight bits of each colour, with and without opacity, blue or red first.
pub const KNOWN: [u32; 4] = [code(b"AR24"), code(b"XR24"), code(b"AB24"), code(b"XB24")];

pub struct Plane {
    pub fd: OwnedFd,
    pub offset: u32,
    pub stride: u32,
}

/// A picture in the chip's memory.
pub struct Dma {
    /// Another number for each.
    pub id: u64,
    pub planes: Vec<Plane>,
    pub modifier: u64,
    pub format: u32,
    pub w: i32,
    pub h: i32,
}

pub enum Source {
    Dma(Arc<Dma>),
    Memory(Arc<Surface>),
}

/// Something to draw into the app layer: `from` is the part of the picture, from 0 to 1, as left, top, right and
/// bottom. Nothing outside of `clip` changes.
pub struct Job {
    pub clip: Rect,
    pub to: Rect,
    pub from: [f32; 4],
    pub source: Source,
    pub solid: bool,
}

/// The chip, and which formats and layouts of memory it takes.
pub struct Offer {
    device: u64,
    pub pairs: Vec<(u32, u64)>,
    /// With windows, the processor puts them together and can't read these.
    off: AtomicBool,
}
impl Offer {
    pub fn new(device: u64, pairs: Vec<(u32, u64)>) -> Offer {
        Offer {
            device,
            pairs,
            off: AtomicBool::new(false),
        }
    }
    /// The list as apps read it.
    fn table(&self) -> std::io::Result<(std::fs::File, u32)> {
        // SAFETY: a new descriptor, which nobody else has.
        let mut f = unsafe {
            let fd = libc::memfd_create(c"formats".as_ptr(), libc::MFD_CLOEXEC);
            if fd < 0 {
                return Err(std::io::Error::last_os_error());
            }
            std::fs::File::from_raw_fd(fd)
        };
        let mut all = vec![];
        for (format, modifier) in &self.pairs {
            all.extend(format.to_ne_bytes());
            all.extend([0; 4]);
            all.extend(modifier.to_ne_bytes());
        }
        f.write_all(&all)?;
        Ok((f, all.len() as u32))
    }
    fn tell(&self, f: &ZwpLinuxDmabufFeedbackV1) {
        let (file, size) = match self.table() {
            Ok(t) => t,
            Err(e) => return eprintln!("formats for apps: {e}"),
        };
        let device = (self.device as libc::dev_t).to_ne_bytes().to_vec();
        f.format_table(file.as_fd(), size);
        f.main_device(device.clone());
        f.tranche_target_device(device);
        let all = (0..self.pairs.len() as u16).flat_map(u16::to_ne_bytes);
        f.tranche_formats(all.collect());
        f.tranche_flags(TrancheFlags::empty());
        f.tranche_done();
        f.done();
    }
}

/// What an app says about a picture before it is one. None once it was used.
type Params = Mutex<Option<Vec<(u32, u64, Plane)>>>;

impl State {
    /// From now on apps may draw on the chip.
    pub fn offer(&mut self, o: Offer) {
        let o = Arc::new(o);
        o.off.store(self.desktop, Relaxed);
        self.dh
            .create_global::<State, ZwpLinuxDmabufV1, Arc<Offer>>(4, o.clone());
        self.gpu = Some(o);
    }
    pub(super) fn chip_for(&self, desktop: bool) {
        if let Some(o) = &self.gpu {
            o.off.store(desktop, Relaxed);
        }
    }

    /// What the processor left for the chip, bottom to top.
    pub fn take_jobs(&mut self) -> Vec<Job> {
        std::mem::take(&mut self.jobs)
    }

    /// Whether the chip has to draw this surface.
    pub(super) fn on_chip(&self, id: &ObjectId) -> bool {
        let p = self.surfs.get(id).and_then(|s| s.picture());
        p.is_some_and(|p| matches!(p.mem, Mem::Dma(_)))
    }

    /// Leaves these surfaces to the chip, where they are in `damage`.
    pub(super) fn leave(&mut self, all: &[(ObjectId, (i32, i32))], damage: &[Rect]) {
        let mut jobs = vec![];
        let mut sources: Vec<Option<(Source, Rect, [f32; 4], bool)>> = vec![];
        for (id, (x, y)) in all {
            sources.push(self.surfs.get(id).and_then(|s| {
                let p = s.picture()?;
                let (w, h, same) = s.extent(self.k);
                let part = if same {
                    [0.0, 0.0, p.w as f64, p.h as f64]
                } else {
                    s.part(p)
                };
                let (pw, ph) = (p.w as f64, p.h as f64);
                let from = [
                    (part[0] / pw) as f32,
                    (part[1] / ph) as f32,
                    ((part[0] + part[2]) / pw) as f32,
                    ((part[1] + part[3]) / ph) as f32,
                ];
                let source = match &p.mem {
                    Mem::Dma(d) => Source::Dma(d.clone()),
                    Mem::Shm(_) => Source::Memory(Arc::new(p.copy())),
                };
                Some((source, Rect::new(*x, *y, w, h), from, !p.alpha))
            }));
        }
        for d in damage {
            for (source, to, from, solid) in sources.iter().flatten() {
                let clip = to.clip(d);
                if clip.empty() {
                    continue;
                }
                jobs.push(Job {
                    clip,
                    to: *to,
                    from: *from,
                    source: match source {
                        Source::Dma(d) => Source::Dma(d.clone()),
                        Source::Memory(s) => Source::Memory(s.clone()),
                    },
                    solid: *solid,
                });
            }
        }
        self.jobs.extend(jobs);
    }
}

impl GlobalDispatch<ZwpLinuxDmabufV1, Arc<Offer>> for State {
    fn bind(
        _: &mut State,
        _: &DisplayHandle,
        _: &Client,
        new: New<ZwpLinuxDmabufV1>,
        o: &Arc<Offer>,
        init: &mut DataInit<'_, State>,
    ) {
        let d = init.init(new, o.clone());
        // Newer ones ask for the list.
        if d.version() < 4 {
            for (format, modifier) in &o.pairs {
                if d.version() == 3 {
                    d.modifier(*format, (modifier >> 32) as u32, *modifier as u32);
                } else {
                    d.format(*format);
                }
            }
        }
    }
    fn can_view(_: Client, o: &Arc<Offer>) -> bool {
        !o.off.load(Relaxed)
    }
}

impl Dispatch<ZwpLinuxDmabufV1, Arc<Offer>> for State {
    fn request(
        _: &mut State,
        _: &Client,
        _: &ZwpLinuxDmabufV1,
        r: zwp_linux_dmabuf_v1::Request,
        o: &Arc<Offer>,
        _: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        match r {
            zwp_linux_dmabuf_v1::Request::CreateParams { params_id } => {
                init.init(params_id, (o.clone(), Mutex::new(Some(vec![]))));
            }
            zwp_linux_dmabuf_v1::Request::GetDefaultFeedback { id }
            | zwp_linux_dmabuf_v1::Request::GetSurfaceFeedback { id, .. } => {
                o.tell(&init.init(id, ()));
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
        _: <ZwpLinuxDmabufFeedbackV1 as Resource>::Request,
        _: &(),
        _: &DisplayHandle,
        _: &mut DataInit<'_, State>,
    ) {
    }
}

/// The picture that was described, or why it can't be one.
fn finish(
    o: &Offer,
    params: &Params,
    (w, h): (i32, i32),
    format: u32,
    upside_down: bool,
) -> Result<Picture, (zwp_linux_buffer_params_v1::Error, &'static str)> {
    use zwp_linux_buffer_params_v1::Error;
    let mut all = (params.lock().ok())
        .and_then(|mut p| p.take())
        .ok_or((Error::AlreadyUsed, "this was used before"))?;
    all.sort_by_key(|p| p.0);
    let Some(modifier) = all.first().map(|p| p.1) else {
        return Err((Error::Incomplete, "there is no memory"));
    };
    if all.iter().enumerate().any(|(i, p)| p.0 != i as u32) {
        return Err((Error::Incomplete, "a plane is missing"));
    }
    if w < 1 || h < 1 || w > 1 << 14 || h > 1 << 14 {
        return Err((Error::InvalidDimensions, "no such size"));
    }
    if upside_down || all.iter().any(|p| p.1 != modifier) || !o.pairs.contains(&(format, modifier))
    {
        return Err((Error::InvalidFormat, "this format wasn't offered"));
    }
    static LAST: AtomicU64 = AtomicU64::new(1);
    let dma = Dma {
        id: LAST.fetch_add(1, Relaxed),
        planes: all.into_iter().map(|p| p.2).collect(),
        modifier,
        format,
        w,
        h,
    };
    Ok(Picture {
        mem: Mem::Dma(Arc::new(dma)),
        offset: 0,
        w,
        h,
        stride: 0,
        alpha: [KNOWN[0], KNOWN[2]].contains(&format),
    })
}

impl Dispatch<ZwpLinuxBufferParamsV1, (Arc<Offer>, Params)> for State {
    fn request(
        _: &mut State,
        c: &Client,
        res: &ZwpLinuxBufferParamsV1,
        r: zwp_linux_buffer_params_v1::Request,
        (offer, params): &(Arc<Offer>, Params),
        dh: &DisplayHandle,
        init: &mut DataInit<'_, State>,
    ) {
        use zwp_linux_buffer_params_v1::{Error, Request};
        match r {
            Request::Add {
                fd,
                plane_idx,
                offset,
                stride,
                modifier_hi,
                modifier_lo,
            } => {
                let Ok(mut p) = params.lock() else { return };
                let Some(p) = p.as_mut() else {
                    return res.post_error(Error::AlreadyUsed, "this was used before");
                };
                if plane_idx > 3 {
                    return res.post_error(Error::PlaneIdx, "there are four planes at most");
                }
                if p.iter().any(|p| p.0 == plane_idx) {
                    return res.post_error(Error::PlaneSet, "this plane is there already");
                }
                let modifier = (modifier_hi as u64) << 32 | modifier_lo as u64;
                p.push((plane_idx, modifier, Plane { fd, offset, stride }));
            }
            Request::Create {
                width,
                height,
                format,
                flags,
            } => match finish(
                offer,
                params,
                (width, height),
                format,
                u32::from(flags) != 0,
            ) {
                Ok(p) => match c.create_resource::<WlBuffer, _, State>(dh, 1, p) {
                    Ok(b) => res.created(&b),
                    Err(_) => res.failed(),
                },
                Err((Error::InvalidFormat, _)) => res.failed(),
                Err((e, why)) => res.post_error(e, why),
            },
            Request::CreateImmed {
                buffer_id,
                width,
                height,
                format,
                flags,
            } => match finish(
                offer,
                params,
                (width, height),
                format,
                u32::from(flags) != 0,
            ) {
                Ok(p) => drop(init.init(buffer_id, p)),
                Err((e, why)) => res.post_error(e, why),
            },
            _ => {}
        }
    }
}
