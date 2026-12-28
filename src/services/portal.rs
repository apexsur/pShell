// SPDX-License-Identifier: AGPL-3.0-or-later
//! What other programs may ask any desktop, through xdg-desktop-portal. The shell answers for its own looks: light
//! or dark, and the accent colour. The windows for the rest, such as choosing a file, come from
//! xdg-desktop-portal-gtk, and are recognised here.

use std::path::Path;

/// Where the answers about looks are.
const LOOKS: &str = "org.freedesktop.appearance";

/// What other programs can know about the shell's looks.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Look {
    pub dark: bool,
    /// Red, green and blue, eight bits each.
    pub accent: u32,
}

impl Look {
    /// 1 is dark and 2 is light. 0 would be no preference.
    fn scheme(self) -> u32 {
        if self.dark { 1 } else { 2 }
    }
    /// Each part from 0 to 1.
    fn parts(self) -> (f64, f64, f64) {
        let part = |by: u32| (self.accent >> by & 255) as f64 / 255.0;
        (part(16), part(8), part(0))
    }
}

/// Whether one of these patterns means the namespace. None at all, or an empty one, mean every namespace, and only
/// the end may be left open: `org.freedesktop.*`.
fn wanted(patterns: &[String], name: &str) -> bool {
    let fits = |p: &String| match p.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => p.is_empty() || p == name,
    };
    patterns.is_empty() || patterns.iter().any(fits)
}

/// Whether this file is a program that asks for the portal, such as `/usr/libexec/xdg-desktop-portal-gtk`.
fn asks(exe: &Path) -> bool {
    let name = exe.file_name().unwrap_or_default().to_string_lossy();
    // It was updated while it runs.
    let name = name.strip_suffix(" (deleted)").unwrap_or(&name);
    // NixOS puts a script in its place and gives the program another name.
    let name = name
        .strip_prefix('.')
        .and_then(|n| n.strip_suffix("-wrapped"))
        .unwrap_or(name);
    name.starts_with("xdg-desktop-portal-")
}

/// Whether a process is the portal's. What a program calls itself, also in `/proc/PID/comm`, is its own choice, and
/// that is cut after 15 letters. The file it runs from isn't, when only the system can put it there.
#[cfg(target_os = "linux")]
pub fn is_portal(pid: i32) -> bool {
    use std::os::unix::fs::MetadataExt;
    let link = format!("/proc/{pid}/exe");
    std::fs::read_link(&link).is_ok_and(|exe| {
        asks(&exe)
            && (exe.starts_with("/nix/store")
                || std::fs::metadata(&link).is_ok_and(|m| m.uid() == 0))
    })
}

/// The app that a window of the portal belongs to, of those that run: that of the window it was opened from, or the
/// one in front, which has asked. It covers that app, and closing it shows the app again. None: no app is in front.
pub fn host(from: Option<u32>, front: Option<u32>, runs: impl Fn(u32) -> bool) -> Option<u32> {
    from.into_iter().chain(front).find(|t| runs(*t))
}

#[cfg(target_os = "linux")]
pub use bus::Portal;

#[cfg(target_os = "linux")]
mod bus {
    use super::{LOOKS, Look, wanted};
    use std::collections::HashMap;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use zbus::blocking::Connection;
    use zbus::object_server::SignalEmitter;
    use zbus::zvariant::{OwnedValue, Value};

    const NAME: &str = "org.freedesktop.impl.portal.desktop.pshell";
    const PATH: &str = "/org/freedesktop/portal/desktop";
    const SCHEME: &str = "color-scheme";
    const ACCENT: &str = "accent-color";

    fn value(l: Look, key: &str) -> Option<Value<'static>> {
        match key {
            SCHEME => Some(l.scheme().into()),
            ACCENT => Some(l.parts().into()),
            _ => None,
        }
    }

    struct Settings(Look);

    #[zbus::interface(name = "org.freedesktop.impl.portal.Settings")]
    impl Settings {
        fn read_all(
            &self,
            namespaces: Vec<String>,
        ) -> zbus::fdo::Result<HashMap<String, HashMap<String, OwnedValue>>> {
            let mut all = HashMap::new();
            if wanted(&namespaces, LOOKS) {
                let mut keys = HashMap::new();
                for k in [SCHEME, ACCENT] {
                    keys.insert(k.to_owned(), self.read(LOOKS, k)?);
                }
                all.insert(LOOKS.to_owned(), keys);
            }
            Ok(all)
        }
        fn read(&self, namespace: &str, key: &str) -> zbus::fdo::Result<OwnedValue> {
            let v = value(self.0, key).filter(|_| namespace == LOOKS);
            let v = v.ok_or_else(|| {
                zbus::fdo::Error::UnknownProperty(format!("no setting {namespace} {key}"))
            })?;
            OwnedValue::try_from(v).map_err(|e| zbus::fdo::Error::Failed(e.to_string()))
        }
        #[zbus(signal)]
        async fn setting_changed(
            emitter: &SignalEmitter<'_>,
            namespace: &str,
            key: &str,
            value: Value<'_>,
        ) -> zbus::Result<()>;
        #[zbus(property(emits_changed_signal = "const"), name = "version")]
        fn version(&self) -> u32 {
            1
        }
    }

    /// The shell's side of the portal, on a thread of its own: the bus may take long, or not be there.
    pub struct Portal(Sender<Look>);

    impl Portal {
        /// `display`: the name of the Wayland server, if there is one.
        pub fn start(look: Look, display: Option<String>) -> Portal {
            let (tell, looks) = channel();
            std::thread::spawn(move || {
                let done = Connection::session().and_then(|bus| {
                    if let Some(d) = &display
                        && let Err(e) = pass_on(&bus, d)
                    {
                        eprintln!("programs that D-Bus starts can't find the screen: {e}");
                    }
                    serve(&bus, look, looks)
                });
                if let Err(e) = done {
                    eprintln!("other programs can't ask for the shell's looks: {e}");
                }
            });
            Portal(tell)
        }
        /// The looks may have changed.
        pub fn tell(&self, look: Look) {
            let _ = self.0.send(look); // without a bus nobody listens
        }
    }

    /// The bus was there before the shell. What it starts from now on finds the shell's screen.
    fn pass_on(bus: &Connection, display: &str) -> zbus::Result<()> {
        let env = HashMap::from([
            ("WAYLAND_DISPLAY", display),
            // Of an older session. It can't be taken away, only emptied.
            ("DISPLAY", ""),
            ("XDG_CURRENT_DESKTOP", "pShell"),
            ("XDG_SESSION_TYPE", "wayland"),
            ("GDK_BACKEND", "wayland"),
        ]);
        bus.call_method(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            Some("org.freedesktop.DBus"),
            "UpdateActivationEnvironment",
            &(env,),
        )?;
        Ok(())
    }

    /// Answers until the shell ends, and says what changes.
    fn serve(bus: &Connection, mut now: Look, looks: Receiver<Look>) -> zbus::Result<()> {
        bus.object_server().at(PATH, Settings(now))?;
        bus.request_name(NAME)?;
        let settings = bus.object_server().interface::<_, Settings>(PATH)?;
        for new in looks {
            let old = std::mem::replace(&mut now, new);
            if old == new {
                continue;
            }
            settings.get_mut().0 = new;
            for k in [SCHEME, ACCENT] {
                if let Some(v) = value(new, k).filter(|v| value(old, k).as_ref() != Some(v)) {
                    let to = settings.signal_emitter();
                    zbus::block_on(Settings::setting_changed(to, LOOKS, k, v))?;
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::time::Duration;

        type All = HashMap<String, HashMap<String, OwnedValue>>;

        /// On a bus of its own: `dbus-run-session cargo test with_a_bus -- --ignored`.
        #[test]
        #[ignore = "needs a session bus of its own"]
        fn with_a_bus_it_answers_and_says_what_changes() {
            let dark = Look {
                dark: true,
                accent: 0xff0000,
            };
            let portal = Portal::start(dark, Some("pshell-test".into()));
            let bus = Connection::session().unwrap();
            let there = || {
                zbus::blocking::fdo::DBusProxy::new(&bus)
                    .unwrap()
                    .name_has_owner(NAME.try_into().unwrap())
                    .unwrap()
            };
            for _ in 0..100 {
                if there() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            let p = zbus::blocking::Proxy::new(
                &bus,
                NAME,
                PATH,
                "org.freedesktop.impl.portal.Settings",
            )
            .unwrap();
            assert_eq!(p.get_property::<u32>("version").unwrap(), 1);
            let all: All = p.call("ReadAll", &(vec!["org.freedesktop.*"],)).unwrap();
            assert_eq!(all[LOOKS].len(), 2);
            let none: All = p.call("ReadAll", &(vec!["org.gnome.*"],)).unwrap();
            assert!(none.is_empty());
            let read = |k: &str| p.call::<_, _, OwnedValue>("Read", &(LOOKS, k));
            assert_eq!(u32::try_from(read(SCHEME).unwrap()).unwrap(), 1);
            let red = read(ACCENT).unwrap();
            assert_eq!(red.value_signature().to_string(), "(ddd)");
            assert!(read("contrast").is_err());

            let mut news = p.receive_signal("SettingChanged").unwrap();
            portal.tell(dark); // nothing new
            portal.tell(Look {
                dark: false,
                ..dark
            });
            let m = news.next().unwrap();
            let (space, key, v): (String, String, OwnedValue) = m.body().deserialize().unwrap();
            assert_eq!((space.as_str(), key.as_str()), (LOOKS, SCHEME));
            assert_eq!(u32::try_from(v).unwrap(), 2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_namespaces_are_meant() {
        let asks = |p: &[&str]| {
            let p: Vec<String> = p.iter().map(|s| s.to_string()).collect();
            wanted(&p, LOOKS)
        };
        assert!(asks(&[]) && asks(&[""]) && asks(&["*"]));
        assert!(asks(&[LOOKS]) && asks(&["org.freedesktop.*"]) && asks(&["org.gnome.*", LOOKS]));
        assert!(!asks(&["org.gnome.*"]) && !asks(&["org.freedesktop"]));
        // Only at the end.
        assert!(!asks(&["*.appearance"]) && !asks(&["org.*.appearance"]));
    }

    #[test]
    fn looks_as_the_portal_says_them() {
        let l = Look {
            dark: true,
            accent: 0xff0033,
        };
        assert_eq!((l.scheme(), l.parts()), (1, (1.0, 0.0, 0.2)));
        let l = Look { dark: false, ..l };
        assert_eq!(l.scheme(), 2);
    }

    #[test]
    fn whose_window_it_is() {
        let is = |p: &str| asks(Path::new(p));
        assert!(is("/usr/libexec/xdg-desktop-portal-gtk"));
        assert!(is("/usr/lib/xdg-desktop-portal-gtk (deleted)"));
        assert!(is(
            "/nix/store/x-xdg-desktop-portal-gtk-1.15/libexec/.xdg-desktop-portal-gtk-wrapped"
        ));
        // What is left of the name in /proc/PID/comm, and others.
        assert!(!is("/usr/bin/xdg-desktop-por") && !is("/usr/bin/firefox") && !is("/"));
        assert!(!is("/opt/xdg-desktop-portal-gtk/other"));
    }

    #[test]
    fn it_belongs_to_the_app_that_asked() {
        let runs = |t| t < 5;
        assert_eq!(host(None, Some(2), runs), Some(2));
        // A question about a question stays with the first, whatever is in front by now.
        assert_eq!(host(Some(1), Some(2), runs), Some(1));
        // Ended meanwhile, or only the home screen is there.
        assert_eq!(host(Some(7), Some(2), runs), Some(2));
        assert_eq!(
            (host(None, Some(7), runs), host(None, None, runs)),
            (None, None)
        );
    }
}
