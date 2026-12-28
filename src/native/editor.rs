// SPDX-License-Identifier: AGPL-3.0-or-later
//! Writes text files. It never saves over what another program changed meanwhile without asking, and what isn't text
//! it doesn't open.
use super::storage as disk;
use super::*;
use serde_json::{Value, json};
use std::path::Path;
use std::time::SystemTime;

const DO: u16 = 1;
const LAST: u16 = 2;
const BODY: u16 = 1;
const NAME: u16 = 2;

const NEW: i64 = 0;
const SAVE: i64 = 1;
const OK: i64 = 2;
const CANCEL: i64 = 3;
const LOSE: i64 = 4;
const OVER: i64 = 5;
const FILES: i64 = 6;

/// All of it is laid out at each key, so a book is too much.
const MOST: u64 = 256 << 10;

#[derive(Clone, Copy, PartialEq)]
enum Ask {
    Name,
    /// There are changes, and it is about to close.
    Lose,
    /// Another program wrote to the file.
    Over,
}
#[derive(Default)]
pub struct Editor {
    /// It shows a text, not the list of those before.
    open: bool,
    file: Option<PathBuf>,
    text: String,
    /// The file has lines that end as on Windows, and keeps them.
    windows: bool,
    /// When the file was written, as far as is known here.
    stamp: Option<SystemTime>,
    changed: bool,
    last: Vec<PathBuf>,
    ask: Option<Ask>,
    /// Close once it is saved.
    then_close: bool,
    name: String,
    said: String,
}

struct Opened(PathBuf, Result<(String, Option<SystemTime>), String>);

fn load(p: &Path) -> Result<(String, Option<SystemTime>), String> {
    let m = std::fs::metadata(p).map_err(|_| "This file can't be opened")?;
    if !m.is_file() {
        return Err("This is no file".into());
    }
    if m.len() > MOST {
        return Err(format!(
            "Only files up to {} can be edited",
            disk::bytes(MOST)
        ));
    }
    let data = std::fs::read(p).map_err(|_| "This file can't be read")?;
    match String::from_utf8(data) {
        Ok(t) if !t.contains('\0') => Ok((t, m.modified().ok())),
        _ => Err("This isn't a text file".into()),
    }
}
/// Whole or not at all, into the file a link points to, with the rights it had.
fn store(p: &Path, text: &str) -> std::io::Result<Option<SystemTime>> {
    use std::io::Write;
    let real = std::fs::canonicalize(p).unwrap_or_else(|_| p.into());
    let name = real.file_name().unwrap_or_default().to_string_lossy();
    let tmp = real.with_file_name(format!(".{name}.{}.tmp", std::process::id()));
    let mut f = std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let put = (|| {
        if let Ok(m) = std::fs::metadata(&real) {
            // A file one may not write to stays: a new one in its place would get around that.
            std::fs::File::options().write(true).open(&real)?;
            f.set_permissions(m.permissions())?;
        }
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        std::fs::rename(&tmp, &real)
    })();
    if let Err(e) = put {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(time_of(p))
}
fn time_of(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

impl Editor {
    fn read(&mut self, cx: &Cx) {
        let list = cx
            .load("editor")
            .and_then(|t| serde_json::from_str::<Value>(&t).ok());
        self.last = (list.as_ref().and_then(|v| v["last"].as_array()))
            .into_iter()
            .flatten()
            .filter_map(|p| Some(PathBuf::from(p.as_str()?)))
            .filter(|p| p.is_file())
            .take(20)
            .collect();
    }
    fn used(&mut self, p: PathBuf, cx: &mut Cx) {
        self.last.retain(|o| *o != p);
        self.last.insert(0, p);
        self.last.truncate(20);
        let l: Vec<_> = self.last.iter().map(|p| p.to_string_lossy()).collect();
        cx.store("editor", &json!({"last": l}).to_string());
    }
    fn fetch(&mut self, p: PathBuf, cx: &mut Cx) {
        self.said.clear();
        cx.work(move || {
            let r = load(&p);
            Opened(p, r)
        });
    }
    fn save(&mut self, over: bool, cx: &mut Cx) {
        let Some(p) = self.file.clone() else {
            // The first line is a good name.
            let line = self.text.lines().find(|l| !l.trim().is_empty());
            let name: String = (line.unwrap_or("Text").trim().chars())
                .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
                .take(32)
                .collect();
            let name = name.trim();
            self.name = format!("{}.txt", if name.is_empty() { "Text" } else { name });
            self.said.clear();
            self.ask = Some(Ask::Name);
            return cx.focus(Some(NAME));
        };
        if !over && p.exists() && time_of(&p) != self.stamp {
            self.ask = Some(Ask::Over);
            return;
        }
        self.write(p, cx);
    }
    fn write(&mut self, p: PathBuf, cx: &mut Cx) {
        let text = if self.windows {
            self.text.replace('\n', "\r\n")
        } else {
            self.text.clone()
        };
        match store(&p, &text) {
            Ok(at) => {
                (self.stamp, self.changed, self.ask) = (at, false, None);
                self.said = "Saved".into();
                self.file = Some(p.clone());
                self.used(p, cx);
                if std::mem::take(&mut self.then_close) {
                    self.close(cx);
                }
            }
            Err(e) => {
                (self.ask, self.then_close) = (None, false);
                self.said = format!("Couldn't save: {e}");
            }
        }
    }
    fn named(&mut self, cx: &mut Cx) {
        let name = self.name.trim().to_owned();
        if name.is_empty() || name.contains('/') || name.starts_with('.') {
            self.said = "That name is not allowed".into();
            return;
        }
        let dir = disk::xdg("XDG_DOCUMENTS_DIR", "Documents");
        let p = dir.join(name);
        if p.exists() {
            self.said = "There is a file with that name".into();
            return;
        }
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.said = format!("Couldn't save: {e}");
            return;
        }
        cx.focus(None);
        self.write(p, cx);
    }
    fn close(&mut self, cx: &mut Cx) {
        *self = Editor {
            last: std::mem::take(&mut self.last),
            ..Default::default()
        };
        cx.focus(None);
        cx.out.push(Out::Top);
    }
    fn dialog(&self) -> Option<Dialog> {
        let of = |title: &str, text: &str, buttons: Vec<(&str, Look, i64)>| Dialog {
            title: title.into(),
            body: vec![
                Item::text(text),
                Item::Buttons(
                    (buttons.into_iter())
                        .map(|(t, l, n)| (t.into(), l, (DO, n)))
                        .collect(),
                ),
            ],
        };
        Some(match self.ask? {
            Ask::Name => {
                let mut body = vec![Item::Field {
                    id: NAME,
                    hint: "Name".into(),
                    text: self.name.clone(),
                    secret: false,
                    lines: 1,
                    digits: false,
                }];
                body.push(Item::text(if self.said.is_empty() {
                    "It goes to your folder for documents."
                } else {
                    &self.said
                }));
                body.push(Item::Buttons(vec![
                    ("Cancel".into(), Look::Quiet, (DO, CANCEL)),
                    ("Save".into(), Look::Filled, (DO, OK)),
                ]));
                Dialog {
                    title: "Save as".into(),
                    body,
                }
            }
            Ask::Lose => of(
                "Save the changes?",
                "Without saving they are lost.",
                vec![
                    ("Cancel", Look::Quiet, CANCEL),
                    ("Don't save", Look::Danger, LOSE),
                    ("Save", Look::Filled, SAVE),
                ],
            ),
            Ask::Over => of(
                "Save over it?",
                "Another program has changed or replaced this file since it was opened here.",
                vec![
                    ("Cancel", Look::Quiet, CANCEL),
                    ("Save over it", Look::Danger, OVER),
                ],
            ),
        })
    }
}

impl App for Editor {
    fn opened(&mut self, what: &str, cx: &mut Cx) {
        self.read(cx);
        if what.is_empty() || self.file.as_deref() == Some(Path::new(what)) {
            return;
        }
        if self.changed {
            // What isn't saved comes first.
            self.said = "Save this text before you open another".into();
            return;
        }
        self.fetch(what.into(), cx);
    }
    fn view(&mut self, _: &Cx) -> View {
        if self.open {
            let name = self.file.as_ref().and_then(|p| p.file_name());
            let name = name.map_or("New text".into(), |n| n.to_string_lossy().into_owned());
            let words = self.text.split_whitespace().count();
            return View {
                title: if self.changed {
                    format!("{name} •")
                } else {
                    name
                },
                back: true,
                full: true,
                actions: vec![("check", (DO, SAVE))],
                body: vec![
                    Item::Field {
                        id: BODY,
                        hint: "Write something".into(),
                        text: self.text.clone(),
                        secret: false,
                        lines: 14,
                        digits: false,
                    },
                    Item::text(if self.said.is_empty() || self.ask.is_some() {
                        let some = |n: usize, what: &str| {
                            format!("{n} {what}{}", if n == 1 { "" } else { "s" })
                        };
                        let lines = self.text.matches('\n').count() + 1;
                        format!("{}, {}", some(words, "word"), some(lines, "line"))
                    } else {
                        self.said.clone()
                    }),
                ],
                dialog: self.dialog(),
                ..Default::default()
            };
        }
        let mut v = View {
            title: "Editor".into(),
            fab: Some(("add", (DO, NEW))),
            actions: vec![("folder", (DO, FILES))],
            said: self.said.clone(),
            ..Default::default()
        };
        if self.last.is_empty() {
            v.empty = Some(("draft", "Texts you open or save show here.".into()));
            return v;
        }
        v.body.push(Item::Head("Last opened".into()));
        for (i, p) in self.last.iter().enumerate() {
            let word =
                |o: Option<&std::ffi::OsStr>| o.unwrap_or_default().to_string_lossy().into_owned();
            v.body.push(Item::Row(Row {
                glyph: "draft",
                title: word(p.file_name()),
                sub: word(p.parent().map(Path::as_os_str)),
                msg: Some((LAST, i as i64)),
                ..Default::default()
            }));
        }
        v.body.push(Item::Gap(76.0));
        v
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        match m {
            (LAST, i) => {
                if let Some(p) = self.last.get(i as usize).cloned() {
                    self.fetch(p, cx);
                }
            }
            (DO, NEW) => {
                self.close(cx);
                self.open = true;
                cx.focus(Some(BODY));
            }
            (DO, SAVE) => {
                self.ask = None;
                self.save(false, cx);
            }
            (DO, OVER) => self.save(true, cx),
            (DO, OK) => self.named(cx),
            (DO, CANCEL) => {
                (self.ask, self.then_close) = (None, false);
                self.said.clear();
                cx.focus(None);
            }
            (DO, LOSE) => self.close(cx),
            (DO, FILES) => cx.out.push(Out::Go("files", String::new())),
            _ => {}
        }
    }
    fn text(&mut self, f: u16, t: String, _: &mut Cx) {
        if f == NAME {
            self.name = t;
            self.said.clear();
        } else if self.open {
            (self.text, self.changed) = (t, true);
            self.said.clear();
        }
    }
    fn enter(&mut self, f: u16, cx: &mut Cx) {
        if f == NAME {
            self.named(cx);
        }
    }
    fn back(&mut self, cx: &mut Cx) -> bool {
        if self.ask.take().is_some() {
            self.then_close = false;
            cx.focus(None);
        } else if self.open && self.changed && !(self.file.is_none() && self.text.trim().is_empty())
        {
            (self.ask, self.then_close) = (Some(Ask::Lose), true);
        } else if self.open {
            self.close(cx);
        } else {
            return false;
        }
        true
    }
    fn done(&mut self, r: Done, cx: &mut Cx) {
        let Ok(o) = r.downcast::<Opened>() else {
            return;
        };
        let Opened(p, r) = *o;
        // Someone began to write while it was read.
        if self.changed {
            return;
        }
        match r {
            Ok((text, stamp)) => {
                self.close(cx);
                self.open = true;
                self.windows = text.contains("\r\n");
                self.text = text.replace("\r\n", "\n");
                (self.file, self.stamp) = (Some(p.clone()), stamp);
                self.used(p, cx);
            }
            Err(e) => self.said = e,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    #[test]
    fn files_keep_what_they_are() {
        let d = std::env::temp_dir().join(format!("pshell-editor-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (real, link) = (d.join("a.sh"), d.join("b.sh"));
        std::fs::write(&real, "one").unwrap();
        std::fs::set_permissions(&real, PermissionsExt::from_mode(0o750)).unwrap();
        symlink(&real, &link).unwrap();
        // Beside it lies one that a careless name for the new file would hit.
        std::fs::write(d.join("a.new"), "mine").unwrap();
        store(&link, "two").unwrap();
        assert_eq!(std::fs::read_to_string(&real).unwrap(), "two");
        assert!(link.symlink_metadata().unwrap().is_symlink());
        let mode = std::fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o750);
        assert_eq!(std::fs::read_to_string(d.join("a.new")).unwrap(), "mine");
        assert_eq!(
            std::fs::read_dir(&d).unwrap().count(),
            3,
            "nothing is left over"
        );
        // One that may not be written to stays as it is.
        std::fs::set_permissions(&real, PermissionsExt::from_mode(0o440)).unwrap();
        // Root may do anything.
        if std::fs::File::options().write(true).open(&real).is_err() {
            assert!(store(&real, "three").is_err());
            assert_eq!(std::fs::read_to_string(&real).unwrap(), "two");
            assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        }
        // And what is no text isn't opened.
        std::fs::write(d.join("x"), [0xff, 0xfe, 0]).unwrap();
        assert!(load(&d.join("x")).is_err());
        std::fs::write(d.join("x"), vec![b'a'; MOST as usize + 1]).unwrap();
        assert!(load(&d.join("x")).is_err());
        assert!(load(&d).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }
}
