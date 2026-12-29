// SPDX-License-Identifier: AGPL-3.0-or-later
//! The settings file, shared with the Python shell. Keys we don't know stay as they are.

pub use pshell_kit::settings::Settings;
use serde_json::{Map, Value, json};
use std::path::Path;

/// The shell's settings: an app's [`Settings`], with what only the shell has.
pub struct Config(pub Settings);
impl std::ops::Deref for Config {
    type Target = Settings;
    fn deref(&self) -> &Settings {
        &self.0
    }
}
impl std::ops::DerefMut for Config {
    fn deref_mut(&mut self) -> &mut Settings {
        &mut self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub page: usize,
    pub column: usize,
    pub row: usize,
}

fn defaults() -> Map<String, Value> {
    let v = json!({
        "seed": "#4285f4", "style": "harpia", "dark": true, "wallpaper": "harpia", "wallpaperInk": "", "wallpaperDaily": false, "wallpaperDay": "", "iconFamily": true,
        "columns": 4, "rows": 4, "drawerColumns": 5, "labels": true, "showSearch": true, "showGlance": true, "clock24": true,
        "hidden": [], "hideLock": false, "corners": 1.0,
        "home": ["calculator", "clock", "files", "notes", "settings"],
        "dock": ["phone", "messages", "firefox-esr", "org.mozilla.firefox", "firefox", "arara"],
        "dockShape": "plate", "appList": "list", "homeFull": false, "homeOther": {}, "homeAt": {}, "folders": {}, "widgets": [], "themedIcons": false, "iconForm": "carved", "iconWear": "own", "iconHue": 245, "iconDeep": 85, "iconSize": 56, "iconShape": "squircle", "cropIcons": true,
        "iconTheme": "", "icons": {}, "statusPad": 20, "clockPos": "left", "clockSeconds": false, "clockDate": false, "musicServer": "", "flickDirect": false,
        "lockClock": "tall", "lockGlass": true, "lockClockPos": "center", "lockClockSize": 1.0, "shadeSplit": false, "font": "", "autoBright": false, "brightBias": 0.0, "lockNotesShow": "cards", "lockMedia": true, "lockLeft": "torch", "lockRight": "dnd", "showWifi": true, "netSpeed": false,
    });
    let more = json!({
        "cutout": "none", "cutX": 0.5, "cutY": 8.0, "cutW": 24.0, "cutH": 24.0, "cutOutline": false, "batteryStyle": "pill", "wifiStyle": "arcs", "signalStyle": "steps", "signalWord": true, "nightLight": false, "nightAuto": false, "nightWarmth": 0.55, "chargeShow": true, "tapToLock": true, "showNotifIcons": true, "fontScale": 1.0,
        "screenTimeout": 60, "awake": false, "sleepAfter": 0, "powerSleeps": false, "wakeTaps": 0, "scramblePin": false, "lockOnStart": true, "lockDelay": 0, "lockNotes": true,
        "displaySize": 1.0, "modes": {}, "headsUp": true, "dnd": false, "sounds": true, "soundTheme": "", "soundFiles": {}, "clicks": false, "muted": [], "notifiers": [], "themeApps": true, "island": true,
        "showMobile": true, "showSpeed": false, "language": "", "setupDone": false, "animScale": 1.0,
        "nav": "auto", "navBack": "left", "backEdge": "both", "pill": true, "threeFingers": true, "knowsRecents": false, "autoRotate": true, "blur": true, "desktop": false, "dockRecent": true, "deskLayout": "top", "deskSpaces": 4, "dockHides": false, "deskCards": ["clock", "agenda"], "turned": 0, "kbdShow": "always", "kbdHeight": 1.0, "kbdLayout": "qwerty", "hardLayout": "", "kbdBorders": true,
        "kbdExtra": "terminal", "kbdWords": true, "kbdSwipe": true, "kbdLearn": true, "termSize": 13.0, "termColors": true, "termAuto": false,
        "tiles": ["wifi","bluetooth","dnd","torch","airplane","rotate","dark","night","awake","shot","lock","desktop"]
    });
    let mut all = v.as_object().cloned().unwrap_or_default();
    all.extend(more.as_object().cloned().unwrap_or_default());
    all
}

/// Whether the device has room for blur: 2 GB of memory and a processor with vector instructions. A Tegra 2,
/// like the Xoom's, has neither. Without /proc to read, such as on a Mac drawing pictures, it has.
pub fn strong() -> bool {
    let Ok(m) = std::fs::read_to_string("/proc/meminfo") else {
        return true;
    };
    let kb: u64 = m
        .lines()
        .find_map(|l| l.strip_prefix("MemTotal:"))
        .and_then(|v| v.trim().trim_end_matches(" kB").trim().parse().ok())
        .unwrap_or(0);
    kb >= 1_800_000 && vectors()
}
/// Whether the processor works on several pixels at once.
fn vectors() -> bool {
    !cfg!(target_arch = "arm")
        || std::fs::read_to_string("/proc/cpuinfo").is_ok_and(|c| c.contains("neon"))
}

/// The terminal had another name before December 2026. Where that was put, it is the same app.
fn settle_terminal(all: &mut Map<String, Value>) {
    use crate::apps::terminal::{ID, OLD, id};
    let list = |v: &mut Value| {
        let mut there = false;
        if let Some(apps) = v.as_array_mut() {
            apps.retain_mut(|a| {
                if a.as_str().is_none_or(|a| id(a) != ID) {
                    return true;
                }
                *a = ID.into();
                !std::mem::replace(&mut there, true)
            });
        }
    };
    for k in ["home", "dock"] {
        all.get_mut(k).map(list);
    }
    for f in all
        .get_mut("folders")
        .and_then(Value::as_object_mut)
        .into_iter()
        .flat_map(|m| m.values_mut())
    {
        f.get_mut("apps").map(list);
    }
    for k in ["homeAt", "icons"] {
        if let Some(m) = all.get_mut(k).and_then(Value::as_object_mut)
            && let Some(v) = m.remove(OLD)
        {
            m.entry(ID).or_insert(v);
        }
    }
}

impl Config {
    pub fn load(file: &Path) -> Config {
        let mut all = defaults();
        let mut cut = false;
        // Blur is for phones that can afford it, unless someone chose.
        all.insert("blur".into(), Value::Bool(strong()));
        // The glass of the lock screen is for any processor that isn't as old as the Xoom's.
        all.insert("lockGlass".into(), Value::Bool(vectors()));
        if let Some(Value::Object(saved)) = std::fs::read(file)
            .ok()
            .and_then(|d| serde_json::from_slice(&d).ok())
        {
            cut = saved.contains_key("cutout");
            // It was a switch before there were two ways.
            if saved.get("tapToWake") == Some(&Value::Bool(true)) {
                all.insert("wakeTaps".into(), 1.into());
            }
            for (k, v) in saved {
                // A value of the wrong kind is as good as none.
                if all
                    .get(&k)
                    .is_none_or(|d| std::mem::discriminant(d) == std::mem::discriminant(&v))
                {
                    all.insert(k, v);
                }
            }
        }
        settle_terminal(&mut all);
        joined(&mut all, "converter", "calculator");
        let all = all.into_iter().map(|(k, v)| (k, moved(v))).collect();
        let mut c = Config(Settings {
            file: file.to_owned(),
            all,
        });
        crate::launcher::cutout::settle(&mut c, cut);
        c
    }

    /// Whether a setting changes anything that is drawn.
    pub fn shows(key: &str) -> bool {
        const UNSEEN: [&str; 39] = [
            "autoBright",
            "brightBias",
            "wallpaperDaily",
            "wallpaperDay",
            "nightLight",
            "nightAuto",
            "nightWarmth",
            "chargeShow",
            "tapToLock",
            "threeFingers",
            "screenTimeout",
            "awake",
            "sleepAfter",
            "powerSleeps",
            "wakeTaps",
            "scramblePin",
            "lockOnStart",
            "lockDelay",
            "lockGlass",
            "headsUp",
            "dnd",
            "sounds",
            "soundTheme",
            "soundFiles",
            "clicks",
            "kbdLearn",
            "muted",
            "notifiers",
            "themeApps",
            "setupDone",
            "knowsRecents",
            "autoRotate",
            "turned",
            "animScale",
            "termSize",
            "termColors",
            "settingsPage",
            // The session sees to these itself.
            "displaySize",
            "modes",
        ];
        !UNSEEN.contains(&key)
    }
    /// Everything as it was at first. Returns what there is to save.
    pub fn reset(&mut self) -> Vec<&'static str> {
        reset(self)
    }
    /// Only changes to painted content invalidate cached home layers.
    pub fn redraw_needed(&self, next: &Self) -> bool {
        defaults()
            .keys()
            .filter(|k| Config::shows(k))
            .any(|key| self.all.get(key) != next.all.get(key))
            || self.all.get("fontScale") != next.all.get("fontScale")
            || self.all.get("tiles") != next.all.get("tiles")
    }

    pub fn place(&self, id: &str) -> Option<Place> {
        let p = self.all["homeAt"].get(id)?;
        let n = |k| p.get(k).and_then(Value::as_u64).map(|v| v as usize);
        Some(Place {
            page: n("page")?,
            column: n("column")?,
            row: n("row")?,
        })
    }
    pub fn set_places(&mut self, places: &[(String, Place)]) {
        let m = places
            .iter()
            .map(|(id, p)| {
                (
                    id.clone(),
                    json!({"page": p.page, "column": p.column, "row": p.row}),
                )
            })
            .collect();
        self.all.insert("homeAt".into(), Value::Object(m));
    }
    pub fn folder(&self, id: &str) -> Option<(String, Vec<String>)> {
        let f = self.all["folders"].get(id)?;
        Some((
            f.get("name").and_then(Value::as_str).unwrap_or("").into(),
            f.get("apps").map(strings).unwrap_or_default(),
        ))
    }
    fn set_folder(&mut self, id: &str, name: &str, apps: &[String]) {
        if let Some(m) = self.all["folders"].as_object_mut() {
            m.insert(id.into(), json!({"name": name, "apps": apps}));
        }
    }
    fn move_place(&mut self, from: &str, to: &str) {
        if let Some(m) = self.all["homeAt"].as_object_mut()
            && let Some(p) = m.remove(from)
        {
            m.insert(to.into(), p);
        }
    }

    pub fn add_home(&mut self, id: &str) {
        let mut h = self.list("home");
        if !h.iter().any(|a| a == id) {
            h.push(id.into());
            self.all.insert("home".into(), json!(h));
        }
    }
    /// Hides an app everywhere, or shows it in the app list again.
    pub fn hide(&mut self, id: &str, on: bool) {
        let mut l = self.list("hidden");
        l.retain(|a| a != id);
        if on {
            l.push(id.into());
            let folders: Vec<String> = self.all["folders"]
                .as_object()
                .map(|m| m.keys().cloned().collect())
                .unwrap_or_default();
            regroup(self, id, None);
            for f in folders {
                if self.folder(&f).is_some_and(|f| f.1.iter().any(|a| a == id)) {
                    self.out_of_folder(&f, id);
                }
            }
            self.remove_home(id);
            self.remove_dock(id);
        }
        self.all.insert("hidden".into(), json!(l));
    }
    pub fn add_dock(&mut self, id: &str) {
        let mut d = self.list("dock");
        if !d.iter().any(|a| a == id) {
            d.push(id.into());
            self.all.insert("dock".into(), json!(d));
        }
    }
    pub fn remove_dock(&mut self, id: &str) {
        let d: Vec<_> = self.list("dock").into_iter().filter(|a| a != id).collect();
        self.all.insert("dock".into(), json!(d));
    }
    pub fn remove_home(&mut self, id: &str) {
        let h: Vec<_> = self.list("home").into_iter().filter(|a| a != id).collect();
        self.all.insert("home".into(), json!(h));
        self.all["homeAt"].as_object_mut().map(|m| m.remove(id));
        self.all["folders"].as_object_mut().map(|m| m.remove(id));
    }

    /// Drops one icon on another: both go into a folder, where the one below was.
    pub fn into_folder(&mut self, app: &str, target: &str) {
        let mut home = self.list("home");
        if app == target
            || app.starts_with("folder-")
            || !home.iter().any(|a| a == app)
            || !home.iter().any(|a| a == target)
        {
            return;
        }
        home.retain(|a| a != app);
        self.all["homeAt"].as_object_mut().map(|m| m.remove(app));
        if let Some((name, mut apps)) = self.folder(target) {
            apps.push(app.into());
            self.set_folder(target, &name, &apps);
        } else {
            let used = self.all["folders"]
                .as_object()
                .into_iter()
                .flat_map(|m| m.keys())
                .filter_map(|k| k.strip_prefix("folder-")?.parse::<u32>().ok())
                .max();
            let id = format!("folder-{}", used.unwrap_or(0) + 1);
            self.set_folder(&id, "", &[target.into(), app.into()]);
            self.move_place(target, &id);
            home.iter_mut()
                .filter(|a| *a == target)
                .for_each(|a| *a = id.clone());
        }
        self.all.insert("home".into(), json!(home));
    }

    /// Takes an app out of a folder and puts it on the home screen. A folder with one app left becomes that app.
    pub fn out_of_folder(&mut self, folder: &str, app: &str) {
        let Some((name, mut apps)) = self.folder(folder) else {
            return;
        };
        apps.retain(|a| a != app);
        let mut home = self.list("home");
        if let [last] = &apps[..] {
            home.iter_mut()
                .filter(|a| *a == folder)
                .for_each(|a| *a = last.clone());
            self.move_place(folder, last);
            self.all["folders"]
                .as_object_mut()
                .map(|m| m.remove(folder));
        } else {
            self.set_folder(folder, &name, &apps);
        }
        home.push(app.into());
        self.all.insert("home".into(), json!(home));
    }
}

/// One app is part of another since: its icons become those of the other, or go where there is one already.
fn joined(all: &mut Map<String, Value>, old: &str, new: &str) {
    fn list(v: &mut Value, old: &str, new: &str) {
        if let Some(l) = v.as_array_mut() {
            let mut there = l.iter().any(|a| a == new);
            l.retain_mut(|a| {
                if a != old {
                    return true;
                }
                *a = new.into();
                !std::mem::replace(&mut there, true)
            });
        }
    }
    for k in ["home", "dock", "hidden"] {
        all.get_mut(k).map(|v| list(v, old, new));
    }
    if let Some(m) = all.get_mut("folders").and_then(Value::as_object_mut) {
        (m.values_mut().filter_map(|f| f.get_mut("apps"))).for_each(|v| list(v, old, new));
    }
    if let Some(m) = all.get_mut("homeAt").and_then(Value::as_object_mut)
        && let Some(p) = m.remove(old)
    {
        m.entry(new).or_insert(p);
    }
}

/// Our wallpapers are in another folder since the shell has its new name.
fn moved(v: Value) -> Value {
    match v {
        Value::String(s) => s.replace("/share/pshellmaterial/", "/share/pshell/").into(),
        v => v,
    }
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(String::from))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings are looked up by name, so a misspelt one would quietly be "off" for ever.
    #[test]
    fn every_setting_that_is_read_exists() {
        fn files(d: &Path, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                if e.path().is_dir() {
                    files(&e.path(), out)
                } else if e.path().extension().is_some_and(|x| x == "rs") {
                    out.push(e.path())
                }
            }
        }
        let (all, mut from) = (defaults(), vec![]);
        // Not there when the test runs on another machine than it was built on.
        files(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut from,
        );
        let mut wrong = vec![];
        for f in from {
            let text = std::fs::read_to_string(&f).unwrap();
            for (how, kind) in [
                ("cfg.on(\"", "a switch"),
                ("cfg.num(\"", "a number"),
                ("cfg.str(\"", "a text"),
                ("cfg.list(\"", "a list"),
            ] {
                for key in text.split(how).skip(1).filter_map(|t| t.split('"').next()) {
                    let fits = match all.get(key) {
                        Some(Value::Bool(_)) => kind == "a switch",
                        Some(Value::Number(_)) => kind == "a number",
                        Some(Value::String(_)) => kind == "a text",
                        Some(Value::Array(_)) => kind == "a list",
                        _ => false,
                    };
                    if !fits {
                        wrong.push(format!("{}: {key} is not {kind}", f.display()));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn the_converter_is_part_of_the_calculator() {
        let mut all = json!({
            "home": ["calculator", "converter", "notes"], "dock": ["converter"], "hidden": [],
            "homeAt": {"converter": {"page": 1}, "notes": {"page": 0}},
            "folders": {"folder-1": {"name": "", "apps": ["mines", "converter"]}},
        });
        joined(all.as_object_mut().unwrap(), "converter", "calculator");
        assert_eq!(all["home"], json!(["calculator", "notes"]));
        assert_eq!(all["dock"], json!(["calculator"]));
        assert_eq!(
            all["folders"]["folder-1"]["apps"],
            json!(["mines", "calculator"])
        );
        assert_eq!(all["homeAt"]["calculator"]["page"], 1);
        assert!(all["homeAt"].get("converter").is_none());
    }

    #[test]
    fn folders_in_the_app_list() {
        let mut c = Config::load(Path::new("/nonexistent"));
        new_group(&mut c, "Tools", "notes");
        new_group(&mut c, "Games", "mines");
        let ids: Vec<_> = groups(&c).into_iter().map(|g| (g.0, g.1)).collect();
        let (games, tools) = (format!("{GROUP}2"), format!("{GROUP}1"));
        assert_eq!(
            ids,
            [
                (games.clone(), "Games".into()),
                (tools.clone(), "Tools".into())
            ]
        );
        // From one to the other, which leaves nothing in the first.
        regroup(&mut c, "mines", Some(&tools));
        assert_eq!(
            groups(&c),
            [(
                tools.clone(),
                "Tools".into(),
                vec!["notes".into(), "mines".into()]
            )]
        );
        rename_folder(&mut c, &tools, "All sorts");
        // The home screen has nothing to do with it.
        let home = c.list("home");
        c.hide("mines", true);
        assert_eq!(groups(&c)[0].2, ["notes"]);
        assert_eq!(c.list("home"), home);
        assert_eq!(c.folder(&tools).unwrap().0, "All sorts");
        ungroup(&mut c, &tools);
        assert!(groups(&c).is_empty());
    }

    #[test]
    fn our_wallpapers_are_found_where_they_are_now() {
        let f = std::env::temp_dir().join(format!("pshell-moved-{}", std::process::id()));
        let old = r#"{"wallpaper": "file:///usr/share/pshellmaterial/wallpapers/a.jpg"}"#;
        std::fs::write(&f, old).unwrap();
        let c = Config::load(&f);
        assert_eq!(
            c.str("wallpaper"),
            "file:///usr/share/pshell/wallpapers/a.jpg"
        );
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn folders_come_and_go() {
        let mut c = Config::load(Path::new("/nonexistent"));
        c.set_places(&[(
            "clock".into(),
            Place {
                page: 1,
                column: 2,
                row: 0,
            },
        )]);
        c.into_folder("notes", "clock");
        assert_eq!(
            c.list("home"),
            ["calculator", "folder-1", "files", "settings"]
        );
        assert_eq!(
            c.place("folder-1"),
            Some(Place {
                page: 1,
                column: 2,
                row: 0
            })
        );
        c.into_folder("files", "folder-1");
        c.into_folder("folder-1", "calculator"); // a folder doesn't go into a folder
        assert_eq!(c.folder("folder-1").unwrap().1, ["clock", "notes", "files"]);
        c.out_of_folder("folder-1", "notes");
        c.out_of_folder("folder-1", "files");
        assert_eq!(
            c.list("home"),
            ["calculator", "clock", "settings", "notes", "files"]
        );
        assert_eq!(
            c.place("clock"),
            Some(Place {
                page: 1,
                column: 2,
                row: 0
            })
        );
        assert!(c.folder("folder-1").is_none());
    }

    #[test]
    fn the_terminal_keeps_its_place_after_its_new_name() {
        let f = std::env::temp_dir().join(format!("pshell-old-{}.json", std::process::id()));
        let place = json!({"page": 0, "column": 1, "row": 2});
        let old = json!({
            "dock": ["phone", "poopterm", "firefox", "arara"], "home": ["poopterm", "folder-1"],
            "homeAt": {"poopterm": place}, "icons": {"poopterm": {"glyph": "code"}},
            "folders": {"folder-1": {"name": "poopterm", "apps": ["notes", "poopterm"]}},
        });
        std::fs::write(&f, old.to_string()).unwrap();
        let c = Config::load(&f);
        assert_eq!(c.list("dock"), ["phone", "arara", "firefox"]);
        assert_eq!(c.list("home"), ["arara", "folder-1"]);
        assert_eq!(c.all["homeAt"], json!({"arara": place}));
        assert_eq!(c.all["icons"], json!({"arara": {"glyph": "code"}}));
        let folder = (
            "poopterm".to_owned(),
            vec!["notes".to_owned(), "arara".to_owned()],
        );
        assert_eq!(c.folder("folder-1"), Some(folder));
        std::fs::remove_file(f).unwrap();
        // And there is one in the dock to begin with.
        assert!(
            Config::load(Path::new("/nonexistent"))
                .list("dock")
                .contains(&"arara".to_owned())
        );
    }

    #[test]
    fn saving_keeps_other_settings() {
        let f = std::env::temp_dir().join(format!("pshell-test-{}.json", std::process::id()));
        std::fs::write(&f, r#"{"kbdHeight": 1.2, "rows": "many", "dark": true}"#).unwrap();
        let mut c = Config::load(&f);
        assert!(c.on("dark"));
        assert_eq!(c.int("rows", 3, 7), 4);
        c.add_home("gallery");
        c.save(&["home"]).unwrap();
        let v: Value = serde_json::from_slice(&std::fs::read(&f).unwrap()).unwrap();
        assert_eq!(
            (
                v["kbdHeight"].as_f64(),
                v["rows"].as_str(),
                v["home"][5].as_str()
            ),
            (Some(1.2), Some("many"), Some("gallery"))
        );
        std::fs::write(&f, "broken").unwrap();
        assert!(c.save(&["home"]).is_err());
        assert_eq!(std::fs::read(&f).unwrap(), b"broken");
        std::fs::remove_file(f).unwrap();
    }
}

#[test]
fn page_navigation_preserves_home_cache() {
    let old = Config::load(Path::new("/nonexistent"));
    let mut new = Config::load(Path::new("/nonexistent"));
    new.all.insert("settingsPage".into(), "Icons".into());
    new.all.insert("screenTimeout".into(), 60.into());
    assert!(!old.redraw_needed(&new));
    new.all.insert("labels".into(), false.into());
    assert!(old.redraw_needed(&new));
}

/// [`Config::hide`] for an app's settings.
pub fn hide(cfg: &mut Settings, id: &str, on: bool) {
    let mut c = Config(Settings {
        file: cfg.file.clone(),
        all: std::mem::take(&mut cfg.all),
    });
    c.hide(id, on);
    cfg.all = c.0.all;
}

/// How the ids of folders in the app list start. They are kept with those of the home screen.
pub const GROUP: &str = "folder-list-";

/// The folders of the app list: id, name and apps, by name.
pub fn groups(cfg: &Settings) -> Vec<(String, String, Vec<String>)> {
    let mut all: Vec<_> = (cfg.all["folders"].as_object().into_iter().flatten())
        .filter(|(id, _)| id.starts_with(GROUP))
        .map(|(id, f)| {
            let name = f["name"].as_str().unwrap_or_default();
            (id.clone(), name.to_owned(), strings(&f["apps"]))
        })
        .collect();
    all.sort_by_key(|g| (g.1.to_lowercase(), g.0.clone()));
    all
}
/// Puts an app into a folder of the app list, or with None back beside them. It is in one at most.
pub fn regroup(cfg: &mut Settings, app: &str, to: Option<&str>) {
    let Some(all) = cfg.all.get_mut("folders").and_then(Value::as_object_mut) else {
        return;
    };
    all.retain(|id, f| {
        if !id.starts_with(GROUP) {
            return true;
        }
        let mut apps = strings(&f["apps"]);
        let had = apps.len();
        apps.retain(|a| a != app);
        let left = apps.len() < had;
        if to == Some(id) {
            apps.push(app.into());
        }
        // One that just lost its last app goes; a new one may still be empty.
        let stays = !(left && apps.is_empty());
        f["apps"] = json!(apps);
        stays
    });
}
/// A new folder in the app list, with this app in it.
pub fn new_group(cfg: &mut Settings, name: &str, app: &str) {
    let used = (groups(cfg).iter())
        .filter_map(|g| g.0.strip_prefix(GROUP)?.parse::<u32>().ok())
        .max();
    let id = format!("{GROUP}{}", used.unwrap_or(0) + 1);
    if let Some(all) = cfg.all.get_mut("folders").and_then(Value::as_object_mut) {
        all.insert(id.clone(), json!({"name": name, "apps": []}));
    }
    regroup(cfg, app, Some(&id));
}
/// The home screen with every app is another than the one beside an app list: each is kept while the other is used. The
/// first time it starts from what is there.
pub fn other_home(cfg: &mut Settings, full: bool) {
    let mut other = cfg.all["homeOther"].take();
    let folders = |v: &Value, home: bool| -> Map<String, Value> {
        (v.as_object().into_iter().flatten())
            .filter(|(id, _)| id.starts_with(GROUP) != home)
            .map(|(id, f)| (id.clone(), f.clone()))
            .collect()
    };
    let now = json!({
        "home": cfg.all["home"], "homeAt": cfg.all["homeAt"], "folders": folders(&cfg.all["folders"], true),
    });
    if other["home"].is_array() && other["homeAt"].is_object() {
        let mut all = folders(&cfg.all["folders"], false);
        all.extend(folders(&other["folders"], true));
        cfg.all.insert("home".into(), other["home"].take());
        cfg.all.insert("homeAt".into(), other["homeAt"].take());
        cfg.all.insert("folders".into(), all.into());
    }
    cfg.all.insert("homeOther".into(), now);
    cfg.all.insert("homeFull".into(), full.into());
}
/// Any folder, also of the home screen.
pub fn rename_folder(cfg: &mut Settings, id: &str, name: &str) {
    if let Some(f) = cfg.all["folders"].get_mut(id) {
        f["name"] = name.into();
    }
}
/// The folder goes, its apps are in the list again.
pub fn ungroup(cfg: &mut Settings, id: &str) {
    if id.starts_with(GROUP)
        && let Some(all) = cfg.all.get_mut("folders").and_then(Value::as_object_mut)
    {
        all.remove(id);
    }
}

/// Everything back as it was, except that the setup was done.
pub fn reset(cfg: &mut Settings) -> Vec<&'static str> {
    static ALL: std::sync::OnceLock<Map<String, Value>> = std::sync::OnceLock::new();
    let all = ALL.get_or_init(defaults);
    let met = cfg.on("setupDone");
    cfg.all.extend(all.clone());
    cfg.all.insert("setupDone".into(), met.into());
    crate::launcher::cutout::settle(cfg, false);
    all.keys().map(String::as_str).collect()
}
