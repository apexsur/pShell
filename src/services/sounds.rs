// SPDX-License-Identifier: AGPL-3.0-or-later
//! Event sounds from an installed freedesktop sound theme, or through feedbackd where that runs: it can vibrate too.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

pub enum Ask {
    Play(&'static str, bool),
    Stop(&'static str),
}

/// An alarm: it goes on until it is stopped, and there is always a sound for it.
pub const ALARM: &str = "alarm-rings";
const RINGS: u32 = 600;

/// Four short beeps and a pause, for where no sound theme is installed.
fn beeps() -> Vec<u8> {
    const RATE: u32 = 22050;
    let samples: Vec<i16> = (0..RATE)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let (n, part) = ((t / 0.17) as u32, t % 0.17);
            if n > 3 || part > 0.1 {
                return 0;
            }
            // Soft at both ends, so that it doesn't click.
            let soft = (part.min(0.1 - part) / 0.008).min(1.0);
            ((t * 1480.0 * std::f32::consts::TAU).sin() * soft * 20000.0) as i16
        })
        .collect();
    let size = samples.len() as u32 * 2;
    let mut b = b"RIFF".to_vec();
    b.extend((size + 36).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    for n in [1u16, 1] {
        b.extend(n.to_le_bytes());
    }
    b.extend(RATE.to_le_bytes());
    b.extend((RATE * 2).to_le_bytes());
    for n in [2u16, 16] {
        b.extend(n.to_le_bytes());
    }
    b.extend(b"data");
    b.extend(size.to_le_bytes());
    b.extend(samples.iter().flat_map(|s| s.to_le_bytes()));
    b
}
fn own_alarm() -> Option<PathBuf> {
    use crate::native::storage::{own, xdg};
    let dir = own(xdg("XDG_CACHE_HOME", ".cache"));
    let f = dir.join("alarm.wav");
    let b = beeps();
    if !f.metadata().is_ok_and(|m| m.len() == b.len() as u64) {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&f, b).ok()?;
    }
    Some(f)
}

/// KDE's Ocean comes first, then whatever else is there.
fn find(event: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    let mut themes: Vec<PathBuf> = folders
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("stereo").is_dir())
        .collect();
    themes.sort_by_key(|p| (!p.ends_with("ocean"), p.file_name().map(|n| n.to_owned())));
    let mut name = event;
    while !name.is_empty() {
        let hit = themes
            .iter()
            .flat_map(|t| {
                ["oga", "ogg", "wav"].map(|e| t.join("stereo").join(format!("{name}.{e}")))
            })
            .find(|f| f.is_file());
        if hit.is_some() {
            return hit;
        }
        // As the specification says: message-new-sms falls back to message-new. Every theme has the instant one.
        name = if name == "message-new" {
            "message-new-instant"
        } else if name == "message-new-instant" {
            return None;
        } else {
            name.rsplit_once('-').map_or("", |n| n.0)
        };
    }
    None
}
fn folders() -> Vec<PathBuf> {
    let dirs = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|d| !d.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let own = crate::native::storage::xdg("XDG_DATA_HOME", ".local/share");
    std::iter::once(own)
        .chain(dirs.split(':').map(Into::into))
        .map(|d: PathBuf| d.join("sounds"))
        .collect()
}
fn play(event: &str) -> Option<Child> {
    let f = if event == ALARM {
        find("alarm-clock-elapsed", &folders()).or_else(own_alarm)?
    } else {
        find(event, &folders())?
    };
    ["pw-play", "paplay"].iter().find_map(|p| {
        Command::new(p)
            .arg(&f)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()
    })
}

#[cfg(target_os = "linux")]
fn feedback() -> Option<zbus::blocking::Proxy<'static>> {
    let b = zbus::blocking::Connection::session().ok()?;
    let name = "org.sigxcpu.Feedback";
    zbus::blocking::fdo::DBusProxy::new(&b)
        .ok()?
        .name_has_owner(name.try_into().ok()?)
        .ok()?
        .then_some(())?;
    zbus::blocking::Proxy::new(&b, name, "/org/sigxcpu/Feedback", name).ok()
}

/// A thread that plays one sound per event at a time.
pub fn start() -> Sender<Ask> {
    let (send, asks) = channel();
    std::thread::spawn(move || run(asks));
    send
}
fn run(asks: Receiver<Ask>) {
    let mut playing: HashMap<&'static str, (Child, u32)> = HashMap::new();
    #[cfg(target_os = "linux")]
    let mut ids: HashMap<&'static str, u32> = HashMap::new();
    loop {
        let ask = if playing.is_empty() {
            match asks.recv() {
                Ok(a) => Some(a),
                Err(_) => return,
            }
        } else {
            asks.recv_timeout(Duration::from_millis(100)).ok()
        };
        match ask {
            Some(Ask::Play(event, loud)) => {
                #[cfg(target_os = "linux")]
                if let Some(f) = feedback() {
                    let hints: HashMap<&str, zbus::zvariant::Value> = HashMap::new();
                    let time = if matches!(event, "phone-incoming-call" | ALARM) {
                        0
                    } else {
                        -1i32
                    };
                    let known = if event == ALARM {
                        "alarm-clock-elapsed"
                    } else {
                        event
                    };
                    if let Ok(id) = f.call("TriggerFeedback", &("pshell", known, hints, time)) {
                        ids.insert(event, id);
                    }
                    continue;
                }
                if loud && !playing.contains_key(event) {
                    // Ringing goes on, but not for ever.
                    playing.extend(play(event).map(|c| {
                        (
                            event,
                            (
                                c,
                                match event {
                                    "phone-incoming-call" => 40,
                                    ALARM => RINGS,
                                    _ => 0,
                                },
                            ),
                        )
                    }));
                }
            }
            Some(Ask::Stop(event)) => {
                #[cfg(target_os = "linux")]
                if let Some((f, id)) = feedback().zip(ids.remove(event)) {
                    let _ = f.call::<_, _, ()>("EndFeedback", &(id,));
                }
                if let Some((mut c, _)) = playing.remove(event) {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
            None => {}
        }
        playing.retain(|event, (c, left)| match c.try_wait() {
            Ok(None) => true,
            Ok(Some(s)) if s.success() && *left > 0 => {
                *left -= 1;
                play(event).map(|n| *c = n).is_some()
            }
            _ => false,
        });
    }
}

#[cfg(test)]
#[test]
fn sounds_fall_back() {
    let d = std::env::temp_dir().join(format!("pshell-sounds-{}", std::process::id()));
    for f in [
        "a/stereo/message-new-instant.oga",
        "ocean/stereo/power-plug.wav",
        "a/stereo/power-plug.oga",
    ] {
        std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
        std::fs::write(d.join(f), "").unwrap();
    }
    let f = |e| {
        find(e, std::slice::from_ref(&d))
            .map(|p| p.strip_prefix(&d).unwrap().to_string_lossy().into_owned())
    };
    assert_eq!(
        (
            f("message-new-sms").as_deref(),
            f("power-plug").as_deref(),
            f("alarm-clock-elapsed")
        ),
        (
            Some("a/stereo/message-new-instant.oga"),
            Some("ocean/stereo/power-plug.wav"),
            None
        )
    );
    std::fs::remove_dir_all(d).unwrap();
}

#[cfg(test)]
#[test]
fn the_alarm_has_a_sound_of_its_own() {
    let f = std::fs::File::open(own_alarm().unwrap()).unwrap();
    let mss = symphonia::core::io::MediaSourceStream::new(Box::new(f), Default::default());
    let p = symphonia::default::get_probe()
        .format(
            &Default::default(),
            mss,
            &Default::default(),
            &Default::default(),
        )
        .unwrap();
    let c = &p.format.default_track().unwrap().codec_params;
    assert_eq!((c.sample_rate, c.n_frames), (Some(22050), Some(22050)));
}
