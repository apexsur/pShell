// SPDX-License-Identifier: AGPL-3.0-or-later
//! What our own Music plays, for other programs: `playerctl`, KDE Connect and the buttons of headphones.

use crate::services::player::{self, From, State};
use std::collections::HashMap;
use std::time::Duration;
use zbus::blocking::{Connection, connection::Builder};
use zbus::fdo;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

pub const NAME: &str = "org.mpris.MediaPlayer2.pshell";
const PATH: &str = "/org/mpris/MediaPlayer2";
const SECOND: f64 = 1e6;

struct Shell;
#[zbus::interface(name = "org.mpris.MediaPlayer2")]
impl Shell {
    fn raise(&self) {}
    fn quit(&self) {}
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "pShell Music"
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        vec![]
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        vec![]
    }
}

fn status(s: &State) -> &'static str {
    if s.song().is_none() {
        "Stopped"
    } else if s.playing {
        "Playing"
    } else {
        "Paused"
    }
}
fn track(s: &State) -> ObjectPath<'static> {
    let path = format!("/org/pshell/song/{}", s.at);
    ObjectPath::try_from(path).unwrap_or_default()
}
fn about(s: &State) -> HashMap<String, OwnedValue> {
    let mut all = HashMap::new();
    let mut put = |k: &str, v: Value| {
        if let Ok(v) = OwnedValue::try_from(v) {
            all.insert(k.to_owned(), v);
        }
    };
    if let Some(song) = s.song() {
        put("mpris:trackid", track(s).into());
        put("xesam:title", song.title.clone().into());
        if !song.artist.is_empty() {
            put("xesam:artist", vec![song.artist.clone()].into());
        }
        if s.len > 0.0 {
            put("mpris:length", ((s.len * SECOND) as i64).into());
        }
        if let From::File(p) = &song.from {
            let p = p.to_string_lossy().replace('%', "%25").replace(' ', "%20");
            put("xesam:url", format!("file://{p}").into());
        }
    }
    all
}

struct Music;
#[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
impl Music {
    fn next(&self) {
        player::skip(1);
    }
    fn previous(&self) {
        player::skip(-1);
    }
    fn pause(&self) {
        player::pause(true);
    }
    fn play(&self) {
        player::pause(false);
    }
    fn play_pause(&self) {
        player::pause(player::state().playing);
    }
    fn stop(&self) {
        player::stop();
    }
    /// By this much, back or on.
    fn seek(&self, by: i64) {
        let s = player::state();
        let to = s.pos + by as f64 / SECOND;
        if to > s.len && s.len > 0.0 {
            player::skip(1);
        } else {
            player::seek(to.max(0.0));
        }
    }
    fn set_position(&self, song: ObjectPath<'_>, to: i64) {
        let s = player::state();
        let to = to as f64 / SECOND;
        // Meant for a song that is over by now, or for none.
        if song == track(&s) && to >= 0.0 && (s.len <= 0.0 || to <= s.len) {
            player::seek(to);
        }
    }
    fn open_uri(&self, _uri: &str) -> fdo::Result<()> {
        Err(fdo::Error::NotSupported("open it in Music".into()))
    }
    #[zbus(property)]
    fn playback_status(&self) -> &str {
        status(&player::state())
    }
    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        about(&player::state())
    }
    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        (player::state().pos * SECOND) as i64
    }
    #[zbus(property)]
    fn rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn volume(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        let s = player::state();
        s.at + 1 < s.queue.len()
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        player::state().at > 0
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        player::state().song().is_some()
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        player::state().song().is_some()
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        player::state().len > 0.0
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
    #[zbus(signal)]
    async fn seeked(emitter: &zbus::object_server::SignalEmitter<'_>, to: i64) -> zbus::Result<()>;
}

/// From the first song on, until the shell ends.
pub fn start() {
    std::thread::spawn(|| {
        if let Err(e) = serve() {
            eprintln!("other programs can't see what Music plays: {e}");
        }
    });
}
fn bus() -> zbus::Result<Connection> {
    Builder::session()?
        .serve_at(PATH, Shell)?
        .serve_at(PATH, Music)?
        .name(NAME)?
        .build()
}
fn serve() -> zbus::Result<()> {
    let bus = bus()?;
    let music = bus.object_server().interface::<_, Music>(PATH)?;
    let mut old = State::default();
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let new = player::state();
        let to = music.signal_emitter();
        let song = |s: &State| (s.song().cloned(), s.at, s.len as i64);
        zbus::block_on(async {
            let me = music.get();
            if status(&old) != status(&new) {
                me.playback_status_changed(to).await?;
            }
            if song(&old) != song(&new) {
                me.metadata_changed(to).await?;
                me.can_go_next_changed(to).await?;
                me.can_go_previous_changed(to).await?;
                me.can_play_changed(to).await?;
                me.can_pause_changed(to).await?;
                me.can_seek_changed(to).await?;
            } else if (new.pos - old.pos).abs() > 2.0 {
                Music::seeked(to, (new.pos * SECOND) as i64).await?;
            }
            zbus::Result::Ok(())
        })?;
        old = new;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::player::Song;

    #[test]
    fn a_song_as_others_see_it() {
        let mut s = State::default();
        assert_eq!((status(&s), about(&s).len()), ("Stopped", 0));
        s.queue = vec![Song {
            title: "Boats".into(),
            artist: "Example".into(),
            from: From::File("/music/a b.mp3".into()),
        }];
        s.len = 61.5;
        assert_eq!(status(&s), "Paused");
        let all = about(&s);
        assert_eq!(
            i64::try_from(all["mpris:length"].clone()).unwrap(),
            61_500_000
        );
        assert_eq!(all["mpris:trackid"].value_signature().to_string(), "o");
        assert_eq!(all["xesam:artist"].value_signature().to_string(), "as");
        let url = String::try_from(all["xesam:url"].clone()).unwrap();
        assert_eq!(url, "file:///music/a%20b.mp3");
    }

    /// On a bus of its own: `dbus-run-session cargo test with_a_bus -- --ignored`.
    #[test]
    #[ignore = "needs a session bus of its own"]
    fn with_a_bus_others_find_the_player() {
        let _serving = bus().unwrap();
        let other = Connection::session().unwrap();
        let get = |face: &'static str, what: &'static str| -> OwnedValue {
            zbus::blocking::Proxy::new(&other, NAME, PATH, face)
                .unwrap()
                .get_property(what)
                .unwrap()
        };
        let name = String::try_from(get("org.mpris.MediaPlayer2", "Identity")).unwrap();
        assert_eq!(name, "pShell Music");
        let now = get("org.mpris.MediaPlayer2.Player", "PlaybackStatus");
        assert_eq!(String::try_from(now).unwrap(), "Stopped");
    }
}
