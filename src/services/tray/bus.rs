// SPDX-License-Identifier: AGPL-3.0-or-later
//! The session's bus, where these apps are.

use super::{Item, Row};
use crate::draw::surface::Surface;
use crate::native::Pic;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use zbus::blocking::{Connection, MessageIterator, Proxy, connection::Builder};
use zbus::zvariant::{OwnedValue, Value};

const WATCHER: &str = "org.kde.StatusNotifierWatcher";
const PLACE: &str = "/StatusNotifierWatcher";
const ITEM: &str = "org.kde.StatusNotifierItem";
const MENU: &str = "com.canonical.dbusmenu";
/// How many are shown, whatever a program does.
const MOST: usize = 24;
const SIDE: i32 = 64;

enum Event {
    Look,
    Came(String),
    /// This name left the bus.
    Went(String),
}

struct Watcher {
    all: Arc<Mutex<Vec<String>>>,
    tell: Mutex<Sender<Event>>,
}
#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    /// Some give their name, others only the path.
    fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] head: zbus::message::Header<'_>,
    ) {
        let key = if service.starts_with('/') {
            let Some(from) = head.sender() else { return };
            format!("{from}{service}")
        } else {
            format!("{service}/StatusNotifierItem")
        };
        // Not from here: the app waits for the answer, and couldn't say anything about itself until then.
        if let Ok(t) = self.tell.lock() {
            let _ = t.send(Event::Came(key));
        }
    }
    fn register_status_notifier_host(&self, _service: &str) {}
    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.all.lock().map(|a| a.clone()).unwrap_or_default()
    }
    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }
    #[zbus(signal)]
    async fn status_notifier_item_registered(
        e: &zbus::object_server::SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        e: &zbus::object_server::SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn status_notifier_host_registered(
        e: &zbus::object_server::SignalEmitter<'_>,
    ) -> zbus::Result<()>;
}

pub struct Tray {
    bus: Connection,
}

/// Its name on the bus and its path.
fn parts(key: &str) -> (&str, &str) {
    key.split_at(key.find('/').unwrap_or(key.len()))
}

impl Tray {
    /// `told` is called whenever the apps or their icons changed.
    pub fn new(told: impl Fn(Vec<Item>) + Send + 'static) -> zbus::Result<Arc<Tray>> {
        let all: Arc<Mutex<Vec<String>>> = Arc::default();
        let (tell, events) = channel();
        let watcher = Watcher {
            all: all.clone(),
            tell: Mutex::new(tell.clone()),
        };
        let bus = Builder::session()?
            // One that hangs doesn't hold up the others for long.
            .method_timeout(Duration::from_secs(2))
            .serve_at(PLACE, watcher)?
            .name(WATCHER)?
            .build()?;
        for (rule, gone) in [
            (
                "type='signal',interface='org.kde.StatusNotifierItem'",
                false,
            ),
            (
                "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',member='NameOwnerChanged'",
                true,
            ),
        ] {
            let it = MessageIterator::for_match_rule(rule, &bus, None)?;
            let tell = tell.clone();
            std::thread::spawn(move || {
                for m in it.flatten() {
                    let e = if gone {
                        match m.body().deserialize::<(String, String, String)>() {
                            Ok((name, _, new)) if new.is_empty() => Event::Went(name),
                            _ => continue,
                        }
                    } else {
                        Event::Look
                    };
                    if tell.send(e).is_err() {
                        break;
                    }
                }
            });
        }
        bus.emit_signal(
            None::<&str>,
            PLACE,
            WATCHER,
            "StatusNotifierHostRegistered",
            &(),
        )?;
        let me = Arc::new(Tray { bus: bus.clone() });
        std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || follow(&bus, &all, &events, told))
            .map_err(|e| zbus::Error::InputOutput(Arc::new(e)))?;
        Ok(me)
    }

    fn menu(&self, i: &Item) -> Result<Proxy<'static>, String> {
        let menu = i.menu.clone().ok_or("It has no menu")?;
        let name = parts(&i.key).0.to_owned();
        Proxy::new(&self.bus, name, menu, MENU).map_err(|e| e.to_string())
    }
    /// The rows below this one, 0 for all of the menu.
    pub fn rows(&self, i: &Item, below: i32) -> Result<Vec<Row>, String> {
        if i.menu.is_none() {
            return Ok(vec![]);
        }
        let menu = self.menu(i)?;
        // Some only fill it now. Others don't know the question.
        let _ = menu.call::<_, _, bool>("AboutToShow", &(below,));
        type Layout = (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>));
        let l: Layout = menu
            .call("GetLayout", &(below, 1i32, Vec::<&str>::new()))
            .map_err(|e| e.to_string())?;
        Ok(l.1.2.iter().filter_map(|v| row(v)).collect())
    }
    pub fn click(&self, i: &Item, id: i32) -> Result<(), String> {
        self.menu(i)?
            .call("Event", &(id, "clicked", Value::from(0i32), 0u32))
            .map_err(|e| e.to_string())
    }
    pub fn open(&self, i: &Item) -> Result<(), String> {
        let (name, path) = parts(&i.key);
        Proxy::new(&self.bus, name, path, ITEM)
            .and_then(|p| p.call("Activate", &(0i32, 0i32)))
            .map_err(|_| "It only has its menu".into())
    }
}

fn row(v: &Value) -> Option<Row> {
    let s = match v {
        Value::Value(v) => return row(v),
        Value::Structure(s) => s.fields(),
        _ => return None,
    };
    let [Value::I32(id), Value::Dict(d), ..] = s else {
        return None;
    };
    let mut all: HashMap<&str, &Value> = HashMap::new();
    for (k, v) in d.iter() {
        if let Value::Str(k) = k {
            all.insert(k.as_str(), if let Value::Value(v) = v { v } else { v });
        }
    }
    let text = |k| match all.get(k) {
        Some(Value::Str(s)) => s.as_str(),
        _ => "",
    };
    let yes = |k| !matches!(all.get(k), Some(Value::Bool(false)));
    let name = label(text("label"));
    if !yes("visible") || text("type") == "separator" || name.is_empty() {
        return None;
    }
    let ticks = !text("toggle-type").is_empty();
    Some(Row {
        id: *id,
        text: name,
        on: yes("enabled"),
        tick: ticks.then(|| matches!(all.get("toggle-state"), Some(Value::I32(1)))),
        more: text("children-display") == "submenu",
    })
}
/// Without the marks for keys: one underscore stands for that, two for one.
fn label(s: &str) -> String {
    let mut it = s.chars().peekable();
    let mut out = String::new();
    while let Some(c) = it.next() {
        if c != '_' {
            out.push(c);
        } else if it.peek() == Some(&'_') {
            it.next();
            out.push('_');
        }
    }
    out.trim().to_owned()
}

/// An icon, as long as what it is made of stays the same.
type Kept = HashMap<String, (u64, Option<(Pic, bool)>)>;

fn follow(
    bus: &Connection,
    all: &Mutex<Vec<String>>,
    events: &Receiver<Event>,
    told: impl Fn(Vec<Item>),
) {
    let (mut last, mut icons): (Vec<Item>, Kept) = Default::default();
    while let Ok(first) = events.recv() {
        let mut look = false;
        for e in std::iter::once(first).chain(events.try_iter()) {
            let Ok(mut all) = all.lock() else { return };
            let signal = match e {
                Event::Look => {
                    look = true;
                    None
                }
                Event::Came(key) => {
                    let new = !all.contains(&key) && all.len() < MOST;
                    look |= new;
                    new.then(|| {
                        all.push(key.clone());
                        ("StatusNotifierItemRegistered", key)
                    })
                }
                Event::Went(name) => {
                    let at = all.iter().position(|k| parts(k).0 == name);
                    look |= at.is_some();
                    at.map(|i| ("StatusNotifierItemUnregistered", all.remove(i)))
                }
            };
            drop(all);
            if let Some((what, key)) = signal {
                let _ = bus.emit_signal(None::<&str>, PLACE, WATCHER, what, &(key,));
            }
        }
        if !look {
            continue;
        }
        let keys = all.lock().map(|a| a.clone()).unwrap_or_default();
        icons.retain(|k, _| keys.contains(k));
        let now: Vec<Item> = (keys.iter())
            .filter_map(|k| about(bus, k, &mut icons))
            .collect();
        if now != last {
            last = now.clone();
            told(now);
        }
        // Some move their icon all the time.
        std::thread::sleep(Duration::from_millis(400));
    }
}

fn about(bus: &Connection, key: &str, icons: &mut Kept) -> Option<Item> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let (name, path) = parts(key);
    let p: Proxy = Proxy::new(bus, name, path, "org.freedesktop.DBus.Properties").ok()?;
    let all: HashMap<String, OwnedValue> = p.call("GetAll", &(ITEM,)).ok()?;
    let text = |k: &str| match all.get(k).map(|v| &**v) {
        Some(Value::Str(s)) => s.trim().to_owned(),
        Some(Value::ObjectPath(p)) => p.to_string(),
        _ => String::new(),
    };
    let calls = text("Status") == "NeedsAttention";
    let mut icon = None;
    for (on, kind) in [(calls, "Attention"), (true, "")] {
        if !on || icon.is_some() {
            continue;
        }
        let (file, pixels) = (
            text(&format!("{kind}IconName")),
            all.get(&format!("{kind}IconPixmap")),
        );
        let best = pixels.and_then(|v| best(v));
        let folder = text("IconThemePath");
        let mut h = DefaultHasher::new();
        (&file, &folder).hash(&mut h);
        if let Some((w, _, data)) = &best {
            w.hash(&mut h);
            data.hash(&mut h);
        }
        let mark = h.finish();
        icon = match icons.get(key) {
            Some((m, i)) if *m == mark => i.clone(),
            _ => {
                let s = crate::draw::icons::of_a_program(&file, &folder, SIDE)
                    .or_else(|| picture(best?));
                let i = s.map(|s| {
                    let plain = one_colour(&s);
                    (Pic(s.into()), plain)
                });
                icons.insert(key.into(), (mark, i.clone()));
                i
            }
        };
    }
    let title = [text("Title"), text("Id")];
    let menu = text("Menu");
    Some(Item {
        key: key.into(),
        name: (title.into_iter().find(|t| !t.is_empty())).unwrap_or_else(|| name.into()),
        plain: icon.as_ref().is_some_and(|i| i.1),
        icon: icon.map(|i| i.0),
        calls,
        menu: (menu.len() > 1 && menu != "/NO_DBUSMENU").then_some(menu),
    })
}

/// The smallest that is large enough, or else the largest: width, height and four bytes for each point.
fn best(v: &Value) -> Option<(i32, i32, Vec<u8>)> {
    let Value::Array(a) = v else { return None };
    let sized = a.iter().filter_map(|v| {
        let Value::Structure(s) = v else { return None };
        let [Value::I32(w), Value::I32(h), Value::Array(data)] = s.fields() else {
            return None;
        };
        let fits = (1..=512).contains(w) && (1..=512).contains(h);
        (fits && data.len() == (w * h * 4) as usize).then_some((*w, *h, data))
    });
    let (w, h, data) = sized.min_by_key(|(w, ..)| if *w >= SIDE { *w } else { 2000 - w })?;
    let data = data
        .iter()
        .map(|b| if let Value::U8(b) = b { *b } else { 0 });
    Some((w, h, data.collect()))
}
fn picture((w, h, data): (i32, i32, Vec<u8>)) -> Option<Surface> {
    let mut s = Surface::new(w, h);
    for (p, b) in s.px.iter_mut().zip(data.chunks_exact(4)) {
        let part = |c: u8| (c as u32 * b[0] as u32 + 127) / 255;
        *p = (b[0] as u32) << 24 | part(b[1]) << 16 | part(b[2]) << 8 | part(b[3]);
    }
    s.px.iter().any(|p| p >> 24 > 0).then(|| {
        let k = SIDE as f32 / w.max(h) as f32;
        s.resized(
            ((w as f32 * k) as i32).max(1),
            ((h as f32 * k) as i32).max(1),
        )
    })
}
/// Grey all over, and one grey: a sign rather than a picture.
fn one_colour(s: &Surface) -> bool {
    let (mut low, mut high) = (255, 0);
    for p in s.px.iter().filter(|p| **p >> 24 > 200) {
        let c = [p >> 16 & 255, p >> 8 & 255, p & 255];
        let (a, b) = (c.into_iter().min(), c.into_iter().max());
        let (a, b) = (a.unwrap_or(0), b.unwrap_or(0));
        if b - a > 24 {
            return false;
        }
        (low, high) = (a.min(low), b.max(high));
    }
    high < low + 60
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_without_marks() {
        assert_eq!(label("_Quit"), "Quit");
        assert_eq!(label("my__file _x"), "my_file x");
        assert_eq!(parts(":1.5/org/a/B"), (":1.5", "/org/a/B"));
        assert_eq!(parts("org.x"), ("org.x", ""));
    }

    #[test]
    fn signs_and_pictures() {
        let one = |b: [u8; 4]| picture((2, 2, b.repeat(4))).unwrap();
        assert_eq!(one([255, 10, 20, 30]).px[0], 0xff0a141e);
        assert!(one_colour(&one([255, 30, 30, 35])));
        assert!(!one_colour(&one([255, 200, 30, 35])));
        // Nothing to be seen, so another one is looked for.
        assert!(picture((1, 1, vec![0, 9, 9, 9])).is_none());
    }

    struct App(Mutex<Sender<String>>);
    #[zbus::interface(name = "org.kde.StatusNotifierItem")]
    impl App {
        fn activate(&self, _x: i32, _y: i32) {
            let _ = self.0.lock().unwrap().send("open".into());
        }
        #[zbus(property)]
        fn title(&self) -> &str {
            "Cloud"
        }
        #[zbus(property)]
        fn status(&self) -> &str {
            "Active"
        }
        #[zbus(property)]
        fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
            vec![
                (1, 1, vec![255, 0, 0, 255]),
                (2, 2, [255, 255, 0, 0].repeat(4)),
            ]
        }
        #[zbus(property)]
        fn menu(&self) -> zbus::zvariant::ObjectPath<'_> {
            zbus::zvariant::ObjectPath::from_static_str_unchecked("/Menu")
        }
    }
    struct Menu(Mutex<Sender<String>>);
    type Part = (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>);
    #[zbus::interface(name = "com.canonical.dbusmenu")]
    impl Menu {
        fn get_layout(&self, below: i32, _deep: i32, _names: Vec<String>) -> (u32, Part) {
            let one = |id: i32, all: &[(&str, Value)]| {
                let d: HashMap<String, Value> = (all.iter())
                    .map(|(k, v)| ((*k).into(), v.try_clone().unwrap()))
                    .collect();
                OwnedValue::try_from(Value::from((id, d, Vec::<Value>::new()))).unwrap()
            };
            let rows = if below == 0 {
                vec![
                    one(
                        1,
                        &[
                            ("label", "_Sync".into()),
                            ("toggle-type", "checkmark".into()),
                            ("toggle-state", 1i32.into()),
                        ],
                    ),
                    one(2, &[("type", "separator".into())]),
                    one(3, &[("label", "Gone".into()), ("visible", false.into())]),
                    one(
                        4,
                        &[
                            ("label", "More".into()),
                            ("children-display", "submenu".into()),
                        ],
                    ),
                ]
            } else {
                vec![one(
                    5,
                    &[("label", "Quit".into()), ("enabled", false.into())],
                )]
            };
            (1, (below, HashMap::new(), rows))
        }
        fn event(&self, id: i32, what: &str, _data: Value<'_>, _time: u32) {
            let _ = self.0.lock().unwrap().send(format!("{what} {id}"));
        }
    }

    /// Needs a bus of its own: dbus-run-session -- cargo test with_ -- --ignored
    #[test]
    #[ignore]
    fn with_a_tray_app() {
        let long = Duration::from_secs(5);
        let (tell, told) = channel();
        let tray = Tray::new(move |i| drop(tell.send(i))).unwrap();
        let (say, said) = channel();
        let app = Builder::session()
            .unwrap()
            .serve_at("/org/app/Tray", App(Mutex::new(say.clone())))
            .unwrap()
            .serve_at("/Menu", Menu(Mutex::new(say)))
            .unwrap()
            .build()
            .unwrap();
        let there = Proxy::new(&app, WATCHER, PLACE, WATCHER).unwrap();
        assert!(
            there
                .get_property::<bool>("IsStatusNotifierHostRegistered")
                .unwrap()
        );
        // By its path alone, as many do.
        let _: () = there
            .call("RegisterStatusNotifierItem", &("/org/app/Tray",))
            .unwrap();
        let all = told.recv_timeout(long).unwrap();
        assert_eq!((all.len(), all[0].name.as_str()), (1, "Cloud"));
        assert_eq!(all[0].icon.as_ref().unwrap().0.px[0], 0xffff0000);
        let rows = tray.rows(&all[0], 0).unwrap();
        let names: Vec<_> = rows.iter().map(|r| (r.text.as_str(), r.id)).collect();
        assert_eq!(names, [("Sync", 1), ("More", 4)]);
        assert_eq!((rows[0].tick, rows[1].more), (Some(true), true));
        assert!(!tray.rows(&all[0], 4).unwrap()[0].on);
        tray.click(&all[0], 1).unwrap();
        assert_eq!(said.recv_timeout(long).unwrap(), "clicked 1");
        tray.open(&all[0]).unwrap();
        assert_eq!(said.recv_timeout(long).unwrap(), "open");
        drop((there, app));
        assert!(told.recv_timeout(long).unwrap().is_empty());
    }
}
