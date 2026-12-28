// SPDX-License-Identifier: AGPL-3.0-or-later
//! Finding, pairing and connecting Bluetooth devices through BlueZ.

use std::sync::Mutex;
use std::sync::mpsc::Sender;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gadget {
    pub path: String,
    pub name: String,
    pub glyph: &'static str,
    pub paired: bool,
    pub connected: bool,
    /// It was heard just now.
    pub near: bool,
    /// How full its battery is, where it says so.
    pub battery: Option<u8>,
    /// It says that it plays sound.
    pub sound: bool,
}
impl Gadget {
    /// Many headphones show up twice: whole, and once more as "Name-LE", which is only for their maker's app and
    /// plays nothing. For such a half, the name of the whole.
    pub fn half_of(&self) -> Option<&str> {
        if self.sound {
            return None;
        }
        let n = self.name.as_str();
        ["-LE", "_LE", " LE"]
            .iter()
            .find_map(|e| n.strip_suffix(e))
            .or_else(|| ["LE-", "LE_"].iter().find_map(|e| n.strip_prefix(e)))
            .filter(|n| !n.is_empty())
    }
    pub fn state(&self) -> String {
        if self.half_of().is_some() {
            return match (self.connected, self.paired) {
                (true, _) => "Connected, but without sound".into(),
                (_, true) => "Paired, but without sound".into(),
                _ => "Without sound".into(),
            };
        }
        match (self.connected, self.battery) {
            (true, Some(n)) => format!("Connected, battery {n}%"),
            (true, None) => "Connected".into(),
            _ if self.paired => "Paired".into(),
            _ => String::new(),
        }
    }
}

/// What pairing wants from whoever holds the device.
struct Question {
    /// The device it is about.
    path: String,
    /// The code to compare, or to type on the other device.
    code: String,
    /// Where the answer goes, when there is one to give.
    answer: Option<Sender<bool>>,
}
static ASKED: Mutex<Option<Question>> = Mutex::new(None);

/// The code to show, and whether it wants a yes or no.
pub fn question() -> Option<(String, bool)> {
    let q = ASKED.lock().ok()?;
    q.as_ref().map(|q| (q.code.clone(), q.answer.is_some()))
}
pub fn answer(yes: bool) {
    let q = ASKED.lock().ok().and_then(|mut q| q.take());
    match q {
        Some(Question {
            answer: Some(a), ..
        }) => drop(a.send(yes)),
        // The code was only shown: BlueZ waits for the other device, until it is told not to.
        Some(q) if !yes => {
            std::thread::spawn(move || cancel(&q.path));
        }
        _ => {}
    }
}

/// Bluetooth calls its kinds of devices as the freedesktop.org icons are called.
fn glyph(icon: &str) -> &'static str {
    match icon {
        i if i.starts_with("audio-head") => "headphones",
        i if i.starts_with("audio") || i == "multimedia-player" => "volume_up",
        "input-keyboard" => "keyboard",
        "phone" => "smartphone",
        i if i.starts_with("input") || i == "computer" => "computer",
        i if i.starts_with("camera") => "photo_camera",
        i if i.starts_with("video") => "movie",
        _ => "bluetooth",
    }
}

/// Those in use, then those that are known, then what else is around and has a name.
fn sorted(all: Vec<Gadget>) -> Vec<Gadget> {
    // Without a name BlueZ calls it by its address.
    let nameless = |n: &str| {
        n.len() == 17
            && (n.split(['-', ':']))
                .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
    };
    let mut all: Vec<Gadget> = all
        .into_iter()
        .filter(|g| g.paired || g.connected || g.near && !g.name.is_empty() && !nameless(&g.name))
        .collect();
    // A half that nobody uses is only in the way of the whole.
    let names: Vec<String> = all.iter().map(|g| g.name.clone()).collect();
    all.retain(|g| {
        g.paired || g.connected || !g.half_of().is_some_and(|w| names.iter().any(|n| n == w))
    });
    all.sort_by_key(|g| {
        (
            !g.connected,
            !g.paired,
            g.name.to_lowercase(),
            g.path.clone(),
        )
    });
    all
}

/// An error of BlueZ, in words.
#[cfg(any(target_os = "linux", test))]
fn words(e: &str) -> &'static str {
    let has = |l: &[&str]| l.iter().any(|w| e.contains(w));
    if has(&["AuthenticationFailed", "AuthenticationRejected"]) {
        "The other device didn't agree, or the code was wrong"
    } else if has(&["AuthenticationCanceled"]) {
        "Pairing was cancelled"
    } else if has(&["AuthenticationTimeout"]) {
        "The other device didn't answer in time"
    } else if has(&["profile-unavailable", "ProfileUnavailable", "NotSupported"]) {
        "Paired, but this device has nothing to use it with"
    } else if has(&["NotReady"]) {
        "Turn Bluetooth on first"
    } else if has(&["UnknownObject", "DoesNotExist", "UnknownMethod"]) {
        "It is out of range"
    } else if has(&["AccessDenied", "NotAuthorized"]) {
        "You may not change Bluetooth devices"
    } else {
        "Couldn't connect. Is it on, near and ready to pair?"
    }
}

#[cfg(not(target_os = "linux"))]
pub fn look(_scan: bool) -> Option<Vec<Gadget>> {
    let g = |name: &str, icon, paired, connected, battery| Gadget {
        path: name.into(),
        name: name.into(),
        glyph: glyph(icon),
        paired,
        connected,
        near: true,
        battery,
        sound: icon.starts_with("audio"),
    };
    Some(sorted(vec![
        g("Kitchen speaker", "audio-card", false, false, None),
        g("Example Buds", "audio-headphones", true, true, Some(80)),
        g("Travel keyboard", "input-keyboard", true, false, None),
        g("11-22-33-44-55-66", "", false, false, None),
    ]))
}
#[cfg(not(target_os = "linux"))]
mod other {
    pub fn rest() {}
    pub fn cancel(_: &str) {}
    pub fn join(_: &super::Gadget) -> Result<(), String> {
        Ok(())
    }
    pub fn leave(_: &super::Gadget) -> Result<(), String> {
        Ok(())
    }
    pub fn forget(_: &super::Gadget) -> Result<(), String> {
        Ok(())
    }
}
#[cfg(target_os = "linux")]
use linux::cancel;
#[cfg(target_os = "linux")]
pub use linux::{forget, join, leave, look, rest};
#[cfg(not(target_os = "linux"))]
use other::cancel;
#[cfg(not(target_os = "linux"))]
pub use other::{forget, join, leave, rest};

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use std::collections::HashMap;
    use std::time::Duration;
    use zbus::blocking::{Connection, Proxy, connection::Builder};
    use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

    const BLUEZ: &str = "org.bluez";
    const AGENT: &str = "/org/pshell/agent";
    type Part = HashMap<String, OwnedValue>;
    type Objects = HashMap<OwnedObjectPath, HashMap<String, Part>>;

    /// BlueZ searches for as long as whoever asked for it is there: always the same connection.
    static BUS: Mutex<Option<Connection>> = Mutex::new(None);
    fn bus() -> zbus::Result<Connection> {
        let mut b = BUS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = &*b {
            return Ok(b.clone());
        }
        let new = Connection::system()?;
        *b = Some(new.clone());
        Ok(new)
    }
    fn at(b: &Connection, path: &str, iface: &str) -> zbus::Result<Proxy<'static>> {
        zbus::blocking::proxy::Builder::new(b)
            .destination(BLUEZ)?
            .path(path.to_owned())?
            .interface(iface.to_owned())?
            .cache_properties(zbus::proxy::CacheProperties::No)
            .build()
    }
    fn objects(b: &Connection) -> zbus::Result<Objects> {
        at(b, "/", "org.freedesktop.DBus.ObjectManager")?.call("GetManagedObjects", &())
    }
    fn adapter(all: &Objects) -> Option<(&OwnedObjectPath, &Part)> {
        let mut found: Vec<_> = all
            .iter()
            .filter_map(|(p, i)| Some((p, i.get("org.bluez.Adapter1")?)))
            .collect();
        found.sort_by_key(|f| f.0.as_str());
        found.into_iter().next()
    }
    fn yes(p: &Part, k: &str) -> bool {
        p.get(k).and_then(|v| bool::try_from(v).ok()) == Some(true)
    }
    fn text(p: &Part, k: &str) -> String {
        p.get(k)
            .and_then(|v| <&str>::try_from(v).ok())
            .unwrap_or("")
            .to_owned()
    }
    /// Whether it takes sound, the usual way or as LE Audio.
    fn plays(p: &Part) -> bool {
        let all = p.get("UUIDs").and_then(|v| v.try_clone().ok());
        let all = all.and_then(|v| Vec::<String>::try_from(v).ok());
        let is = |u: &String| {
            ["0000110b", "0000111e", "00001108", "0000184e"].contains(&u.get(..8).unwrap_or(""))
        };
        text(p, "Icon").starts_with("audio") || all.is_some_and(|l| l.iter().any(is))
    }
    fn plain(e: zbus::Error) -> String {
        words(&format!("{e:?}")).to_owned()
    }

    /// What is known and around; nothing without a radio. `scan` searches until [`rest`].
    pub fn look(scan: bool) -> Option<Vec<Gadget>> {
        let b = bus().ok()?;
        let all = objects(&b).ok()?;
        let (path, radio) = adapter(&all)?;
        if scan && yes(radio, "Powered") && !yes(radio, "Discovering") {
            let _ = at(&b, path.as_str(), "org.bluez.Adapter1")
                .and_then(|a| a.call::<_, _, ()>("StartDiscovery", &()));
        }
        let one = |(p, i): (&OwnedObjectPath, &HashMap<String, Part>)| {
            let d = i.get("org.bluez.Device1")?;
            Some(Gadget {
                path: p.to_string(),
                name: text(d, "Alias"),
                glyph: glyph(&text(d, "Icon")),
                paired: yes(d, "Paired"),
                connected: yes(d, "Connected"),
                near: d.contains_key("RSSI"),
                battery: i
                    .get("org.bluez.Battery1")
                    .and_then(|b| u8::try_from(b.get("Percentage")?).ok()),
                sound: plays(d),
            })
        };
        Some(sorted(all.iter().filter_map(one).collect()))
    }
    /// Stops searching: it takes power, and disturbs what is connected.
    pub fn rest() {
        let stop = || -> zbus::Result<()> {
            let b = bus()?;
            let all = objects(&b)?;
            match adapter(&all) {
                Some((p, a)) if yes(a, "Discovering") => {
                    at(&b, p.as_str(), "org.bluez.Adapter1")?.call("StopDiscovery", &())
                }
                _ => Ok(()),
            }
        };
        let _ = stop();
    }

    pub fn cancel(path: &str) {
        let _ = bus().and_then(|b| {
            at(&b, path, "org.bluez.Device1")?.call::<_, _, ()>("CancelPairing", &())
        });
    }

    /// Answers BlueZ while it pairs.
    struct Agent;
    fn ask(device: &ObjectPath<'_>, code: String, wants: bool) -> zbus::fdo::Result<()> {
        let (send, hear) = std::sync::mpsc::channel();
        let q = Question {
            path: device.to_string(),
            code,
            answer: wants.then_some(send),
        };
        *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = Some(q);
        if !wants || hear.recv_timeout(Duration::from_secs(40)) == Ok(true) {
            return Ok(());
        }
        clear();
        Err(zbus::fdo::Error::AccessDenied("no".into()))
    }
    fn clear() {
        *ASKED.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    #[zbus::interface(name = "org.bluez.Agent1")]
    impl Agent {
        fn release(&self) {
            clear();
        }
        fn cancel(&self) {
            clear();
        }
        /// Old headsets have a fixed one, nearly always this.
        fn request_pin_code(&self, _device: ObjectPath<'_>) -> &str {
            "0000"
        }
        fn display_pin_code(&self, device: ObjectPath<'_>, code: &str) -> zbus::fdo::Result<()> {
            ask(&device, code.to_owned(), false)
        }
        fn display_passkey(
            &self,
            device: ObjectPath<'_>,
            code: u32,
            _typed: u16,
        ) -> zbus::fdo::Result<()> {
            ask(&device, format!("{code:06}"), false)
        }
        fn request_confirmation(&self, device: ObjectPath<'_>, code: u32) -> zbus::fdo::Result<()> {
            ask(&device, format!("{code:06}"), true)
        }
        /// Whoever chose it from the list wants it.
        fn request_authorization(&self, _device: ObjectPath<'_>) {}
        fn authorize_service(&self, _device: ObjectPath<'_>, _service: &str) {}
    }

    /// Connects it, and pairs it before when it is new. Waits until that is done.
    pub fn join(g: &Gadget) -> Result<(), String> {
        let b = bus().map_err(plain)?;
        if !g.paired {
            // BlueZ asks the agent of whoever pairs. On a connection of its own, waiting for an answer holds up
            // nothing else.
            let r = pair(&g.path);
            clear();
            r.map_err(plain)?;
        }
        let d = at(&b, &g.path, "org.bluez.Device1").map_err(plain)?;
        // So that it may come back by itself.
        let _ = d.set_property("Trusted", true);
        d.call::<_, _, ()>("Connect", &()).map_err(plain)
    }
    fn pair(path: &str) -> zbus::Result<()> {
        let own = Builder::system()?.serve_at(AGENT, Agent)?.build()?;
        let me = ObjectPath::try_from(AGENT)?;
        at(&own, "/org/bluez", "org.bluez.AgentManager1")?
            .call::<_, _, ()>("RegisterAgent", &(me, "KeyboardDisplay"))?;
        match at(&own, path, "org.bluez.Device1")?.call::<_, _, ()>("Pair", &()) {
            Err(e) if format!("{e:?}").contains("AlreadyExists") => Ok(()),
            r => r,
        }
    }
    pub fn leave(g: &Gadget) -> Result<(), String> {
        bus()
            .and_then(|b| at(&b, &g.path, "org.bluez.Device1")?.call("Disconnect", &()))
            .map_err(plain)
    }
    pub fn forget(g: &Gadget) -> Result<(), String> {
        let go = || -> zbus::Result<()> {
            let b = bus()?;
            let all = objects(&b)?;
            let Some((a, _)) = adapter(&all) else {
                return Ok(());
            };
            let d = ObjectPath::try_from(g.path.as_str())?;
            at(&b, a.as_str(), "org.bluez.Adapter1")?.call("RemoveDevice", &(d,))
        };
        go().map_err(plain)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_matters_comes_first() {
        let g = |name: &str, paired, connected, near| Gadget {
            path: name.into(),
            name: name.into(),
            paired,
            connected,
            near,
            ..Default::default()
        };
        let l = sorted(vec![
            g("zebra", false, false, true),
            g("Apple", false, false, true),
            g("AA-BB-CC-DD-EE-FF", false, false, true),
            g("gone", false, false, false),
            g("known", true, false, false),
            g("used", true, true, false),
        ]);
        let names: Vec<_> = l.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["used", "known", "Apple", "zebra"]);
        assert_eq!(
            [&l[0], &l[1], &l[2]].map(|g| g.state()),
            ["Connected", "Paired", ""]
        );
        assert_eq!(glyph("audio-headset"), "headphones");
        assert_eq!(glyph("input-gaming"), "computer");
        assert!(words("MethodError(org.bluez.Error.NotReady)").contains("on first"));
    }

    #[test]
    fn half_a_headphone_says_so() {
        let g = |name: &str, paired, connected, sound| Gadget {
            path: name.into(),
            name: name.into(),
            paired,
            connected,
            near: true,
            sound,
            ..Default::default()
        };
        let names =
            |l: Vec<Gadget>| -> Vec<String> { sorted(l).into_iter().map(|g| g.name).collect() };
        let half = g("Example 5-LE", true, true, false);
        assert_eq!(half.half_of(), Some("Example 5"));
        assert_eq!(half.state(), "Connected, but without sound");
        assert_eq!(
            g("LE_Example", false, false, false).half_of(),
            Some("Example")
        );
        for whole in ["Example 5", "SAMPLE", "-LE"] {
            assert_eq!(g(whole, true, true, false).half_of(), None);
        }
        // With LE Audio such a one does play.
        assert_eq!(g("Example 5-LE", true, true, true).state(), "Connected");
        // One in use stays, so that it can be removed. Alone, a new one stays too.
        let whole = g("Example 5", false, false, true);
        assert_eq!(
            names(vec![half, whole.clone()]),
            ["Example 5-LE", "Example 5"]
        );
        let new = g("Example 5-LE", false, false, false);
        assert_eq!(names(vec![new.clone(), whole]), ["Example 5"]);
        assert_eq!(names(vec![new]), ["Example 5-LE"]);
    }

    #[test]
    fn a_code_is_answered_once() {
        let (send, hear) = std::sync::mpsc::channel();
        *ASKED.lock().unwrap() = Some(Question {
            path: "/x".into(),
            code: "012345".into(),
            answer: Some(send),
        });
        assert_eq!(question(), Some(("012345".into(), true)));
        answer(true);
        answer(false);
        assert_eq!(hear.try_iter().collect::<Vec<_>>(), [true]);
        assert_eq!(question(), None);
    }

    /// Changes nothing: searches a while and says how many there are.
    #[test]
    #[ignore = "needs a Bluetooth radio that is on"]
    fn with_a_radio_devices_are_found() {
        let first = look(true).expect("no radio");
        std::thread::sleep(std::time::Duration::from_secs(8));
        let all = look(true).unwrap();
        rest();
        let known = all.iter().filter(|g| g.paired).count();
        eprintln!(
            "{} at first, then {}, {known} paired",
            first.len(),
            all.len()
        );
        let glyphs: Vec<_> = all
            .iter()
            .map(|g| (g.glyph, g.connected, g.battery))
            .collect();
        eprintln!("{glyphs:?}");
        assert!(!all.is_empty());
    }
}
