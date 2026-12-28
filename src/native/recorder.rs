// SPDX-License-Identifier: AGPL-3.0-or-later
//! Records what the microphone hears, into `Recordings` in the folder for music. PipeWire's, PulseAudio's or ALSA's
//! own recorder does the work, whichever is there; it goes on while other apps are in front.
use super::storage::{self as disk, Kind, Order};
use super::*;
use crate::services::player::{self, From, Song};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const DO: u16 = 1;
const PLAY: u16 = 2;
const DELETE: u16 = 3;
const TOGGLE: i64 = 0;
const CANCEL: i64 = 1;
const OK: i64 = 2;

struct Taking {
    child: Child,
    file: PathBuf,
    since: Instant,
}
#[derive(Default)]
pub struct Recorder {
    all: Vec<disk::Entry>,
    now: Option<Taking>,
    said: String,
    /// Asks whether to delete this one.
    sure: Option<PathBuf>,
}

/// The programs that can, and what they want to hear for a WAV file.
const WAYS: [&[&str]; 3] = [
    &["pw-record", "--rate", "48000", "--channels", "1"],
    &[
        "parecord",
        "--file-format=wav",
        "--rate=48000",
        "--channels=1",
    ],
    &[
        "arecord", "-q", "-t", "wav", "-f", "S16_LE", "-r", "48000", "-c", "1",
    ],
];

fn folder() -> PathBuf {
    let music = disk::shelves(&disk::home())
        .into_iter()
        .find(|s| s.0 == "Music");
    music
        .map_or_else(|| disk::home().join("Music"), |s| s.2)
        .join("Recordings")
}
fn long(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

impl Taking {
    fn start(folder: &std::path::Path) -> Result<Taking, String> {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        let name = chrono::Local::now().format("Recording %Y-%m-%d %H.%M.%S.wav");
        let file = disk::free_name(folder, &name.to_string());
        for way in WAYS {
            let c = Command::new(way[0])
                .args(&way[1..])
                .arg(&file)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn();
            match c {
                Ok(child) => {
                    let since = Instant::now();
                    return Ok(Taking { child, file, since });
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Err("Install PipeWire's tools to record".into())
    }
    /// Asked to stop, it still writes how long the file is.
    fn stop(&mut self) {
        // SAFETY: only sends a signal, to a child that wasn't waited for yet, so the number is still its own.
        unsafe { libc::kill(self.child.id() as i32, libc::SIGINT) };
        for _ in 0..100 {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Drop for Taking {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            self.stop();
        }
    }
}

impl Recorder {
    fn list(&mut self) {
        self.all = disk::listing(&folder(), Order::Name, false, "").unwrap_or_default();
        self.all.retain(|e| e.kind != Kind::Folder);
        self.all.sort_by_key(|e| std::cmp::Reverse(e.at));
    }
}

impl App for Recorder {
    fn opened(&mut self, _: &str, _: &mut Cx) {
        self.said.clear();
        self.list();
    }
    fn files_changed(&mut self, _: &mut Cx) {
        self.list();
    }
    fn view(&mut self, _: &Cx) -> View {
        let mut v = View {
            title: "Recorder".into(),
            said: self.said.clone(),
            fab: Some((
                if self.now.is_some() { "pause" } else { "mic" },
                (DO, TOGGLE),
            )),
            ..Default::default()
        };
        if let Some(t) = &self.now {
            v.body.push(Item::Hero {
                top: "Recording".into(),
                name: long(t.since.elapsed()),
                sub: "It goes on while you use other apps".into(),
            });
        }
        v.body.extend(self.all.iter().enumerate().map(|(i, e)| {
            Item::Row(Row {
                glyph: "mic",
                title: (e.path.file_stem().unwrap_or_default())
                    .to_string_lossy()
                    .into_owned(),
                // One channel, 48000 times a second, two bytes each.
                sub: long(Duration::from_secs(e.size.saturating_sub(44) / 96_000)),
                end: End::Buttons(vec![("delete", (DELETE, i as i64))]),
                msg: Some((PLAY, i as i64)),
                ..Default::default()
            })
        }));
        if v.body.is_empty() {
            v.empty = Some(("mic", "No recordings yet".into()));
        } else {
            v.body.push(Item::Gap(88.0));
        }
        if self.sure.is_some() {
            v.dialog = Some(Dialog {
                title: "Move this recording to the trash?".into(),
                body: vec![Item::Buttons(vec![
                    ("Cancel".into(), Look::Quiet, (DO, CANCEL)),
                    ("Move to trash".into(), Look::Filled, (DO, OK)),
                ])],
            });
        }
        v
    }
    fn tap(&mut self, m: Msg, _: &mut Cx) {
        self.said.clear();
        match m {
            (DO, TOGGLE) => {
                if let Some(mut t) = self.now.take() {
                    t.stop();
                    self.list();
                    return;
                }
                if player::started() {
                    // Or it would hear itself.
                    player::pause(true);
                }
                match Taking::start(&folder()) {
                    Ok(t) => self.now = Some(t),
                    Err(e) => self.said = e,
                }
            }
            (PLAY, i) if self.now.is_none() => {
                if let Some(e) = self.all.get(i as usize) {
                    let title = e.path.file_stem().unwrap_or_default().to_string_lossy();
                    let song = Song {
                        title: title.into_owned(),
                        artist: "Recorder".into(),
                        from: From::File(e.path.clone()),
                    };
                    self.said = format!("Playing {}", song.title);
                    player::play(vec![song], 0);
                }
            }
            (DELETE, i) => self.sure = self.all.get(i as usize).map(|e| e.path.clone()),
            (DO, OK) => {
                if let Some(p) = self.sure.take()
                    && disk::trash(&p).is_err()
                {
                    self.said = "This recording can't be deleted".into();
                }
                self.list();
            }
            _ => self.sure = None,
        }
    }
    fn back(&mut self, _: &mut Cx) -> bool {
        self.sure.take().is_some()
    }
    fn every(&self) -> Option<f64> {
        self.now.is_some().then_some(0.5)
    }
    fn beat(&mut self, _: &mut Cx) {
        // The program ended by itself: there is no microphone, or no sound server.
        if let Some(t) = &mut self.now
            && let Ok(Some(_)) = t.child.try_wait()
        {
            let empty = std::fs::metadata(&t.file).map_or(true, |m| m.len() <= 44);
            if empty {
                // Only what was just made here, and has no sound in it.
                let _ = std::fs::remove_file(&t.file);
            }
            self.said = "It stopped. Is there a microphone?".into();
            self.now = None;
            self.list();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long() {
        assert_eq!(long(Duration::from_secs(65)), "1:05");
        assert_eq!(long(Duration::from_secs(3 * 3600 + 7)), "3:00:07");
    }
}
