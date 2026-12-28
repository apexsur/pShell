// SPDX-License-Identifier: AGPL-3.0-or-later
//! Cameras that PipeWire offers through libcamera: most phones have sensors that give raw data, which libcamera
//! makes a picture of. `pw-dump` lists them and GStreamer hands over what they see, as in GNOME's Camera.

use super::*;
use serde_json::Value;
use std::io::Read;
use std::os::fd::AsRawFd;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Making pictures of raw data is work for the processor: no more than this many pixels each way.
const MOST: u64 = 1280;

/// Where PipeWire has one, and the size to ask for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Node {
    serial: u64,
    w: usize,
    h: usize,
}

pub fn all() -> Vec<Camera> {
    let out = Command::new("pw-dump")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    let v = out
        .ok()
        .and_then(|o| serde_json::from_slice(&o.stdout).ok());
    v.map(|v| listed(&v)).unwrap_or_default()
}

/// Those of libcamera in what `pw-dump` says. The kernel's own are found without it.
fn listed(v: &Value) -> Vec<Camera> {
    let one = |o: &Value| {
        let (info, p) = (&o["info"], &o["info"]["props"]);
        let word = |k: &str| p[k].as_str().unwrap_or("");
        let theirs =
            word("device.api") == "libcamera" || word("node.name").starts_with("libcamera_");
        if word("media.class") != "Video/Source" || !theirs {
            return None;
        }
        // Numbers come as such or as text.
        let number = |k: &str| p[k].as_i64().or_else(|| p[k].as_str()?.parse().ok());
        let facing = match word("api.libcamera.location") {
            "front" => Facing::Front,
            "back" => Facing::Back,
            _ => Facing::Unknown,
        };
        let turns = number("api.libcamera.rotation").unwrap_or(0) / 90;
        let (w, h) = size(&info["params"]["EnumFormat"]);
        let name = [word("node.description"), word("node.name")];
        Some(Camera {
            path: PathBuf::from("pipewire").join(word("node.name")),
            name: name.into_iter().find(|n| !n.is_empty())?.to_owned(),
            facing,
            // Counted the other way round, as the kernel does.
            turns: ((4 - turns.rem_euclid(4)) % 4) as u8,
            node: Some(Node {
                serial: number("object.serial")?.try_into().ok()?,
                w,
                h,
            }),
        })
    };
    v.as_array().into_iter().flatten().filter_map(one).collect()
}

/// The largest size that a slow device can follow. GStreamer makes the picture that size if the camera has none like it.
fn size(formats: &Value) -> (usize, usize) {
    let mut all = vec![];
    for f in formats.as_array().into_iter().flatten() {
        // One size, or several by names: a default, limits or alternatives.
        let s = &f["size"];
        let more = s.as_object().into_iter().flat_map(|o| o.values());
        for s in std::iter::once(s).chain(more) {
            if let (Some(w), Some(h)) = (s["width"].as_u64(), s["height"].as_u64())
                && w >= 160
                && h >= 120
                && w.max(h) <= 16384
            {
                all.push((w, h));
            }
        }
    }
    let fits = all.iter().filter(|(w, h)| *w.max(h) <= MOST);
    let (w, h) = match fits.max_by_key(|(w, h)| w * h) {
        Some(s) => *s,
        // All are larger: the smallest of them, made smaller.
        None => all
            .into_iter()
            .min_by_key(|(w, h)| w * h)
            .map_or((1280, 720), |(w, h)| {
                let long = w.max(h);
                (w * MOST / long, h * MOST / long)
            }),
    };
    // Rows without anything between them.
    ((w & !7) as usize, (h & !1) as usize)
}

fn pipeline(n: &Node) -> Vec<String> {
    let caps = format!("video/x-raw,format=I420,width={},height={}", n.w, n.h);
    let src = format!("target-object={}", n.serial);
    [
        "-q",
        "pipewiresrc",
        &src,
        "!",
        // What is late isn't wanted any more.
        "queue",
        "max-size-buffers=1",
        "leaky=downstream",
        "!",
        "videoconvert",
        "!",
        "videoscale",
        "!",
        &caps,
        "!",
        "fdsink",
        "fd=1",
        "sync=false",
    ]
    .map(String::from)
    .to_vec()
}

struct Running(Child);
impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub(super) fn run(
    cam: &Camera,
    n: &Node,
    side: usize,
    shared: &Mutex<Shared>,
    on: &AtomicBool,
) -> Result<(), String> {
    let mut c = Command::new("gst-launch-1.0");
    c.args(pipeline(n));
    follow(c, cam, n, side, shared, on)
}

/// Takes pictures from what a program writes, one after another.
fn follow(
    mut c: Command,
    cam: &Camera,
    n: &Node,
    side: usize,
    shared: &Mutex<Shared>,
    on: &AtomicBool,
) -> Result<(), String> {
    c.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let child = c.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => "This camera needs GStreamer: gst-launch-1.0".to_owned(),
        _ => format!("The camera doesn't start: {e}"),
    })?;
    let mut child = Running(child);
    let mut out = child.0.stdout.take().ok_or("The camera doesn't start")?;
    // Read all the time, or a program with much to say would wait for ever.
    let said = Arc::new(Mutex::new(vec![]));
    if let Some(mut err) = child.0.stderr.take() {
        let said = said.clone();
        std::thread::spawn(move || {
            let mut b = [0; 1024];
            while let Ok(n @ 1..) = err.read(&mut b) {
                if let Ok(mut s) = said.lock()
                    && s.len() < 1 << 14
                {
                    s.extend_from_slice(&b[..n]);
                }
            }
        });
    }
    let mut data = vec![0; n.w * n.h * 3 / 2];
    let step = n.w.max(n.h).div_ceil(side.max(1)).max(1);
    let (mut at, mut looked, mut came) = (0, Instant::now(), Instant::now());
    let mut any = false;
    // The first picture takes a while: the sensor starts, and a slow device loads all of GStreamer.
    while on.load(Relaxed) && (!any || looked.elapsed().as_secs() < 2) {
        let mut p = libc::pollfd {
            fd: out.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one descriptor, which outlives the call.
        if unsafe { libc::poll(&mut p, 1, 200) } <= 0 {
            if came.elapsed().as_secs() >= if any { 5 } else { 20 } {
                return Err("The camera sends no pictures".into());
            }
            continue;
        }
        match out.read(&mut data[at..]) {
            Ok(0) => {
                // Its last words are on their way.
                std::thread::sleep(Duration::from_millis(100));
                let said = said.lock().map_err(|e| e.to_string())?;
                return Err(why(&String::from_utf8_lossy(&said)));
            }
            Ok(got) => at += got,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) => return Err(format!("The camera stopped: {e}")),
        }
        if at < data.len() {
            continue;
        }
        if !any {
            looked = Instant::now();
        }
        (at, came, any) = (0, Instant::now(), true);
        let raw = Raw {
            format: Format::I420,
            w: n.w,
            h: n.h,
            stride: n.w,
            data: &data,
        };
        if hand_on(&raw, false, cam, step, shared)? {
            looked = Instant::now();
        }
    }
    Ok(())
}

/// What went wrong, for somebody who can do something about it.
fn why(said: &str) -> String {
    for (element, needs) in [
        ("pipewiresrc", "PipeWire's plugin for GStreamer"),
        ("videoconvert", "GStreamer's base plugins"),
        ("videoscale", "GStreamer's base plugins"),
    ] {
        if said.contains(&format!("no element \"{element}\"")) {
            return format!("This camera needs {needs}");
        }
    }
    let line = said.lines().find_map(|l| {
        let l = l.strip_prefix("ERROR: ")?;
        Some(l.rsplit(": ").next().unwrap_or(l).trim())
    });
    match line {
        Some(l) if !l.is_empty() => format!("The camera stopped: {l}"),
        _ => "The camera stopped".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn node(w: usize, h: usize) -> Node {
        Node { serial: 61, w, h }
    }
    #[test]
    fn cameras_of_a_phone_are_listed() {
        let props = |name: &str, more: Value| {
            let mut p = json!({"media.class": "Video/Source", "device.api": "libcamera", "node.name": name, "object.serial": 61});
            p.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            p
        };
        let v = json!([
            {"type": "PipeWire:Interface:Core", "info": {"props": {}}},
            {"info": {"props": {"media.class": "Audio/Source", "node.name": "microphone"}}},
            // A webcam that the kernel offers too.
            {"info": {"props": {"media.class": "Video/Source", "device.api": "v4l2", "node.name": "v4l2_input.usb"}}},
            {"info": {
                "props": props("libcamera_input.back", json!({"node.description": "Back camera", "api.libcamera.location": "back", "api.libcamera.rotation": "90"})),
                "params": {"EnumFormat": [
                    {"mediaType": "video", "format": "RGBx", "size": {"width": 3264, "height": 2448}},
                    {"mediaType": "video", "format": "RGBx", "size": {"default": {"width": 1284, "height": 962}, "min": {"width": 64, "height": 64}, "alt1": {"width": 1100, "height": 825}}},
                ]},
            }},
            {"info": {"props": props("libcamera_input.front", json!({"object.serial": "62", "api.libcamera.location": "front"}))}},
        ]);
        let all = listed(&v);
        assert_eq!(all.len(), 2);
        assert_eq!(
            (all[0].name.as_str(), all[0].facing),
            ("Back camera", Facing::Back)
        );
        assert_eq!((all[0].turns, all[0].node), (3, Some(node(1096, 824))));
        let front = Node {
            serial: 62,
            w: 1280,
            h: 720,
        };
        assert_eq!((all[1].facing, all[1].node), (Facing::Front, Some(front)));
        assert!(listed(&json!({"no": "list"})).is_empty());
        // Only large ones: the same shape, smaller.
        let large = json!([{"size": {"width": 3264, "height": 2448}}]);
        assert_eq!(size(&large), (1280, 960));
    }

    /// A program that writes red pictures in place of GStreamer.
    #[test]
    fn pictures_and_photos_come_out_of_a_program() {
        let d = std::env::temp_dir().join(format!("pshell-pipe-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let n = node(64, 48);
        let red = [vec![81; 64 * 48], vec![90; 32 * 24], vec![240; 32 * 24]].concat();
        std::fs::write(d.join("red"), &red).unwrap();
        let mut c = Command::new("sh");
        c.args(["-c", "while cat \"$0\"; do sleep 0.02; done"])
            .arg(d.join("red"));
        let cam = Camera {
            turns: 1,
            ..Default::default()
        };
        let (shared, on) = (Mutex::<Shared>::default(), AtomicBool::new(true));
        let photo = d.join("photo.jpg");
        shared.lock().unwrap().shoot = Some(photo.clone());
        std::thread::scope(|s| {
            let r = s.spawn(|| follow(c, &cam, &n, 32, &shared, &on));
            let start = Instant::now();
            let mut seen = None;
            while start.elapsed().as_secs() < 10 && seen.is_none() {
                seen = shared.lock().unwrap().seen.take();
                std::thread::sleep(Duration::from_millis(5));
            }
            on.store(false, Relaxed);
            assert_eq!(r.join().unwrap(), Ok(()));
            let seen = seen.expect("a picture came");
            assert_eq!((seen.w, seen.h), (24, 32));
            assert!(seen.px[0] >> 16 & 255 > 250 && seen.px[0] & 255 < 5);
        });
        assert_eq!(shared.lock().unwrap().shot, Some(Ok(photo.clone())));
        let p = Surface::open(&photo).unwrap();
        assert_eq!((p.w, p.h), (48, 64));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn it_says_what_is_missing() {
        let (shared, on) = (Mutex::<Shared>::default(), AtomicBool::new(true));
        let fails = |mut c: Command, what: &str| {
            c.env("LC_ALL", "C");
            follow(c, &Camera::default(), &node(64, 48), 64, &shared, &on)
                .unwrap_err()
                .contains(what)
        };
        assert!(fails(Command::new("/nonexistent/gst"), "gst-launch-1.0"));
        let mut c = Command::new("sh");
        c.args([
            "-c",
            "echo 'WARNING: erroneous pipeline: no element \"pipewiresrc\"' >&2",
        ]);
        assert!(fails(c, "PipeWire's plugin"));
        assert_eq!(
            why(
                "Setting pipeline\nERROR: from element /GstPipeline:pipeline0/GstPipeWireSrc:p: target not found\n"
            ),
            "The camera stopped: target not found"
        );
        assert_eq!(why(""), "The camera stopped");
    }
}
