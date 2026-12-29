// SPDX-License-Identifier: AGPL-3.0-or-later
//! Event sounds from an installed freedesktop sound theme, or through feedbackd where that runs: it can vibrate too.

use std::collections::HashMap;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

pub enum Ask {
    Play(&'static str, Voice),
    Stop(&'static str),
    /// Once, to hear what was chosen, instead of whatever is tried now.
    Try(&'static str, Voice),
}

/// An alarm: it goes on until it is stopped, and there is always a sound for it.
pub const ALARM: &str = "alarm-rings";
const RINGS: u32 = 600;

/// How a sound is chosen: whether to play it, from which theme, or which file instead.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Voice {
    pub loud: bool,
    /// A theme's folder, [`OWN`], or nothing for whatever is installed.
    pub theme: String,
    pub file: String,
}

impl Voice {
    /// What the settings say about an event.
    pub fn of(cfg: &pshell_kit::settings::Settings, event: &str, loud: bool) -> Voice {
        // A timer is an alarm too.
        let key = if event == "alarm-clock-elapsed" {
            ALARM
        } else {
            event
        };
        Voice {
            loud,
            theme: cfg.str("soundTheme").into(),
            file: cfg.all["soundFiles"][key]
                .as_str()
                .unwrap_or_default()
                .into(),
        }
    }
}

/// The sounds made here. They are also there where no theme has one.
pub const OWN: &str = "pshell";
/// What can have a sound of its own: event, name, glyph.
pub const EVENTS: [(&str, &str, &str); 4] = [
    ("message-new-instant", "Notifications", "notifications"),
    ("message-new-sms", "Messages", "chat"),
    ("phone-incoming-call", "Calls", "call"),
    (ALARM, "Alarms", "schedule"),
];

const RATE: u32 = 22050;
/// Start in seconds, pitch, how long until it has faded, how loud.
type Tone = (f32, f32, f32, f32);

/// How long one of our sounds is, and its tones. They fade like a small bell.
fn tones(event: &str) -> Option<(f32, &'static [Tone])> {
    Some(match event {
        "message-new-instant" => (0.6, &[(0.0, 880.0, 0.3, 0.5), (0.11, 1318.5, 0.45, 0.5)]),
        "message-new-sms" => (
            0.7,
            &[
                (0.0, 987.8, 0.2, 0.5),
                (0.1, 1318.5, 0.2, 0.45),
                (0.2, 1568.0, 0.45, 0.45),
            ],
        ),
        "phone-incoming-call" => (
            2.4,
            &[
                (0.0, 659.3, 0.5, 0.6),
                (0.18, 830.6, 0.5, 0.6),
                (0.36, 987.8, 0.7, 0.6),
                (0.8, 659.3, 0.5, 0.6),
                (0.98, 830.6, 0.5, 0.6),
                (1.16, 987.8, 0.9, 0.6),
            ],
        ),
        "power-plug" => (0.5, &[(0.0, 523.3, 0.25, 0.4), (0.1, 784.0, 0.4, 0.4)]),
        "power-unplug" => (0.5, &[(0.0, 784.0, 0.25, 0.4), (0.1, 523.3, 0.4, 0.4)]),
        "audio-volume-change" => (0.12, &[(0.0, 1046.5, 0.1, 0.35)]),
        "button-pressed" => (
            0.03,
            &[(0.0, 1900.0, 0.018, 0.22), (0.0, 620.0, 0.02, 0.22)],
        ),
        "camera-shutter" => (
            0.2,
            &[
                (0.0, 2600.0, 0.02, 0.4),
                (0.0, 900.0, 0.03, 0.4),
                (0.09, 1900.0, 0.03, 0.4),
                (0.09, 700.0, 0.04, 0.4),
            ],
        ),
        _ => return None,
    })
}
fn sing(long: f32, tones: &[Tone]) -> Vec<i16> {
    let turn = std::f32::consts::TAU;
    (0..(long * RATE as f32) as u32)
        .map(|i| {
            let now = i as f32 / RATE as f32;
            let v: f32 = tones
                .iter()
                .filter(|(at, ..)| now >= *at)
                .map(|&(at, pitch, fades, loud)| {
                    let t = now - at;
                    // Soft at both ends, so that it doesn't click.
                    let shape = (t / 0.003).min(1.0) * (-5.0 * t / fades).exp();
                    let end = ((long - now) / 0.004).min(1.0);
                    ((t * pitch * turn).sin() + 0.25 * (t * pitch * 2.0 * turn).sin())
                        * shape
                        * end
                        * loud
                })
                .sum();
            (v.clamp(-1.0, 1.0) * 24000.0) as i16
        })
        .collect()
}
/// Four short beeps and a pause.
fn beeps() -> Vec<i16> {
    (0..RATE)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let (n, part) = ((t / 0.17) as u32, t % 0.17);
            if n > 3 || part > 0.1 {
                return 0;
            }
            let soft = (part.min(0.1 - part) / 0.008).min(1.0);
            ((t * 1480.0 * std::f32::consts::TAU).sin() * soft * 20000.0) as i16
        })
        .collect()
}
fn wav(samples: &[i16]) -> Vec<u8> {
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
/// One of ours, as a file that players can open.
fn own(event: &str) -> Option<PathBuf> {
    use crate::native::storage::{own, xdg};
    let samples = if event == ALARM || event == "alarm-clock-elapsed" {
        beeps()
    } else {
        let (long, tones) = tones(event)?;
        sing(long, tones)
    };
    let dir = own(xdg("XDG_CACHE_HOME", ".cache")).join("sounds");
    let f = dir.join(format!("{event}.wav"));
    let b = wav(&samples);
    if !std::fs::read(&f).is_ok_and(|have| have == b) {
        std::fs::create_dir_all(&dir).ok()?;
        std::fs::write(&f, b).ok()?;
    }
    Some(f)
}

/// The sound themes that are installed, by the names of their folders.
pub fn themes() -> Vec<String> {
    installed(&folders())
}
fn installed(folders: &[PathBuf]) -> Vec<String> {
    let mut all: Vec<String> = folders
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter(|e| e.path().join("stereo").is_dir())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != OWN)
        .collect();
    all.sort();
    all.dedup();
    all
}

/// The chosen theme comes first, then KDE's Ocean, then whatever else is there.
fn find(event: &str, theme: &str, folders: &[PathBuf]) -> Option<PathBuf> {
    let mut themes: Vec<PathBuf> = folders
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join("stereo").is_dir())
        .collect();
    let chosen = |p: &PathBuf| !theme.is_empty() && p.ends_with(theme);
    themes.sort_by_key(|p| {
        let name = p.file_name().map(|n| n.to_owned());
        (!chosen(p), !p.ends_with("ocean"), name)
    });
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
fn play(event: &str, voice: &Voice) -> Option<Child> {
    let chosen = Some(PathBuf::from(&voice.file)).filter(|f| f.is_file());
    let ours = (voice.theme == OWN).then(|| own(event)).flatten();
    let known = if event == ALARM {
        "alarm-clock-elapsed"
    } else {
        event
    };
    let f = chosen
        .or(ours)
        .or_else(|| find(known, &voice.theme, &folders()))
        .or_else(|| own(event))?;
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
    let mut playing: HashMap<&'static str, (Child, u32, Voice)> = HashMap::new();
    #[cfg(target_os = "linux")]
    let mut ids: HashMap<&'static str, u32> = HashMap::new();
    #[cfg(target_os = "linux")]
    let mut clicker = None;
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
            Some(Ask::Play(event, voice)) => {
                #[cfg(target_os = "linux")]
                let chosen = !voice.file.is_empty() || !voice.theme.is_empty();
                #[cfg(target_os = "linux")]
                if event == "button-pressed" {
                    // Too often to look for it each time.
                    clicker = clicker.or_else(feedback);
                }
                #[cfg(target_os = "linux")]
                if let Some(f) = match event {
                    "button-pressed" => clicker.clone(),
                    _ => feedback(),
                } {
                    let mut hints: HashMap<&str, zbus::zvariant::Value> = HashMap::new();
                    if chosen {
                        // It only vibrates, and the sound is the one that was chosen.
                        hints.insert("profile", "quiet".into());
                    }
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
                    } else if event == "button-pressed" {
                        clicker = None;
                    }
                    if !chosen {
                        continue;
                    }
                }
                if voice.loud && !playing.contains_key(event) {
                    // Ringing goes on, but not for ever.
                    playing.extend(play(event, &voice).map(|c| {
                        (
                            event,
                            (
                                c,
                                match event {
                                    "phone-incoming-call" => 40,
                                    ALARM => RINGS,
                                    _ => 0,
                                },
                                voice,
                            ),
                        )
                    }));
                }
            }
            Some(Ask::Try(event, voice)) => {
                if let Some((mut c, ..)) = playing.remove("try") {
                    let _ = c.kill();
                    let _ = c.wait();
                }
                playing.extend(play(event, &voice).map(|c| ("try", (c, 0, voice))));
            }
            Some(Ask::Stop(event)) => {
                #[cfg(target_os = "linux")]
                if let Some((f, id)) = feedback().zip(ids.remove(event)) {
                    let _ = f.call::<_, _, ()>("EndFeedback", &(id,));
                }
                if let Some((mut c, ..)) = playing.remove(event) {
                    let _ = c.kill();
                    let _ = c.wait();
                }
            }
            None => {}
        }
        playing.retain(|event, (c, left, voice)| match c.try_wait() {
            Ok(None) => true,
            Ok(Some(s)) if s.success() && *left > 0 => {
                *left -= 1;
                play(event, voice).map(|n| *c = n).is_some()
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
        find(e, "", std::slice::from_ref(&d))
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
    // The chosen theme comes first, and what it lacks comes from the others.
    let from = |theme, e| find(e, theme, std::slice::from_ref(&d)).unwrap();
    assert!(from("a", "power-plug").ends_with("a/stereo/power-plug.oga"));
    assert!(from("ocean", "message-new-sms").ends_with("a/stereo/message-new-instant.oga"));
    assert_eq!(installed(std::slice::from_ref(&d)), ["a", "ocean"]);
    std::fs::remove_dir_all(d).unwrap();
}

#[cfg(test)]
#[test]
fn our_own_sounds_can_be_played() {
    let events = EVENTS.iter().map(|e| e.0).chain([
        "power-plug",
        "power-unplug",
        "audio-volume-change",
        "camera-shutter",
        "button-pressed",
    ]);
    for e in events {
        let f = own(e).unwrap();
        let mss = symphonia::core::io::MediaSourceStream::new(
            Box::new(std::fs::File::open(&f).unwrap()),
            Default::default(),
        );
        let p = symphonia::default::get_probe()
            .format(
                &Default::default(),
                mss,
                &Default::default(),
                &Default::default(),
            )
            .unwrap();
        let c = &p.format.default_track().unwrap().codec_params;
        assert_eq!(c.sample_rate, Some(RATE), "{e}");
        // Something to hear, and quiet at the end.
        let data = std::fs::read(&f).unwrap();
        let v: Vec<i16> = data[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b))
            .collect();
        assert!(v.iter().any(|s| s.unsigned_abs() > 3000), "{e}");
        assert!(v.last().unwrap().unsigned_abs() < 500, "{e}");
    }
    assert!(own("no-such-thing").is_none());
}
