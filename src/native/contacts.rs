// SPDX-License-Identifier: AGPL-3.0-or-later
//! The people Phone and Messages know, with more about them. Files with vCards, as every phone can write them, can be
//! read, and everybody can be written to one.
use super::storage as disk;
use super::*;
use crate::services::line::{Contact, digits, same};
use crate::tongue::mine;

const PERSON: u16 = 1;
const DO: u16 = 2;
const SEARCH: u16 = 1;
const NAME: u16 = 2;
const NUMBER: u16 = 3;
const MAIL: u16 = 4;
const NOTE: u16 = 5;

const NEW: i64 = 0;
const EDIT: i64 = 1;
const KEEP: i64 = 2;
const DELETE: i64 = 3;
const SURE: i64 = 4;
const NOT: i64 = 5;
const STAR: i64 = 6;
const CALL: i64 = 7;
const WRITE: i64 = 8;
const POST: i64 = 9;
const OUT: i64 = 10;
const TAKE: i64 = 11;

/// No file with people is larger.
const MOST: u64 = 16 << 20;

/// The people in a file of vCards. Pictures and what else nobody asked for is passed over.
fn cards(text: &str) -> Vec<Contact> {
    // A line that starts with a space belongs to the one before.
    let mut lines: Vec<String> = vec![];
    for l in text.lines().map(|l| l.trim_end_matches('\r')) {
        // Old phones write "=" at the end instead.
        let soft = lines
            .last()
            .is_some_and(|b| b.ends_with('=') && b.to_uppercase().contains("QUOTED-PRINTABLE"));
        match (l.strip_prefix([' ', '\t']), lines.last_mut()) {
            (_, Some(before)) if soft => {
                before.pop();
                before.push_str(l);
            }
            (Some(rest), Some(before)) => before.push_str(rest),
            _ => lines.push(l.into()),
        }
    }
    let mut out = vec![];
    let mut now: Option<Contact> = None;
    let mut parts = String::new();
    for l in lines {
        let Some((key, value)) = l.split_once(':') else {
            continue;
        };
        let key = key.to_uppercase();
        let value = if key.contains("QUOTED-PRINTABLE") {
            unquoted(value)
        } else {
            value.into()
        };
        // "item1.TEL;TYPE=CELL" is a TEL.
        let name = key.split(';').next().unwrap_or("");
        let name = name.rsplit('.').next().unwrap_or(name);
        let plain = || {
            let mut out = String::new();
            let mut it = value.chars();
            while let Some(c) = it.next() {
                match c {
                    '\\' => match it.next() {
                        Some('n' | 'N') => out.push('\n'),
                        Some(c) => out.push(c),
                        None => {}
                    },
                    c => out.push(c),
                }
            }
            out.trim().to_owned()
        };
        match (name, &mut now) {
            ("BEGIN", _) => (now, parts) = (Some(Contact::default()), String::new()),
            ("END", _) => {
                if let Some(mut c) = now.take() {
                    if c.name.is_empty() {
                        c.name = std::mem::take(&mut parts);
                    }
                    if c.name.is_empty() {
                        c.name = [&c.number, &c.mail]
                            .into_iter()
                            .find(|v| !v.is_empty())
                            .cloned()
                            .unwrap_or_default();
                    }
                    if !c.name.is_empty() {
                        out.push(c);
                    }
                }
            }
            ("FN", Some(c)) => c.name = plain(),
            ("N", Some(_)) => {
                // Family name first.
                let mut l = value.split(';');
                let (last, first) = (l.next().unwrap_or(""), l.next().unwrap_or(""));
                parts = format!("{first} {last}").replace('\\', "").trim().into();
            }
            ("TEL", Some(c)) if c.number.is_empty() => {
                c.number = plain().trim_start_matches("tel:").into()
            }
            ("EMAIL", Some(c)) if c.mail.is_empty() => c.mail = plain(),
            ("NOTE", Some(c)) => c.note = plain(),
            _ => {}
        }
    }
    out
}
/// "=C3=A9" is one letter.
fn unquoted(s: &str) -> String {
    let b = s.as_bytes();
    let (mut out, mut i) = (vec![], 0);
    while i < b.len() {
        let two = (b[i] == b'=').then(|| s.get(i + 1..i + 3)).flatten();
        match two.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(v) => {
                out.push(v);
                i += 3;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
fn written(all: &[Contact]) -> String {
    let safe = |s: &str| {
        (s.replace('\\', "\\\\")
            .replace('\n', "\\n")
            .replace('\r', ""))
        .replace(',', "\\,")
        .replace(';', "\\;")
    };
    let mut out = String::new();
    for c in all {
        out += &format!(
            "BEGIN:VCARD\r\nVERSION:3.0\r\nN:;{0};;;\r\nFN:{0}\r\n",
            safe(&c.name)
        );
        for (key, v) in [("TEL", &c.number), ("EMAIL", &c.mail), ("NOTE", &c.note)] {
            if !v.is_empty() {
                out += &format!("{key}:{}\r\n", safe(v));
            }
        }
        out += "END:VCARD\r\n";
    }
    out
}
/// Those that nobody here is yet.
fn unknown(found: Vec<Contact>, have: &[Contact]) -> Vec<Contact> {
    let mut out: Vec<Contact> = vec![];
    for c in found {
        let known = |o: &Contact| {
            o.name.to_lowercase() == c.name.to_lowercase()
                && (o.number == c.number
                    || !digits(&o.number).is_empty() && same(&o.number, &c.number))
        };
        if !have.iter().any(known) && !out.iter().any(known) {
            out.push(c);
        }
    }
    out
}

#[derive(Default)]
pub struct Contacts {
    query: String,
    /// Who is shown.
    now: Option<i64>,
    edit: Option<Contact>,
    sure: bool,
    said: String,
    /// The people of a file that was opened, before they are taken.
    file: Option<Vec<Contact>>,
}
struct Read(Result<Vec<Contact>, String>);
struct Wrote(Result<PathBuf, String>);

impl Contacts {
    fn person<'a>(&self, cx: &'a Cx) -> Option<&'a Contact> {
        cx.line.contacts.iter().find(|c| Some(c.id) == self.now)
    }
    fn editing(&self, c: &Contact) -> View {
        let field = |id, hint: &str, text: &str, lines| Item::Field {
            id,
            hint: hint.into(),
            text: text.into(),
            secret: false,
            lines,
            digits: false,
        };
        View {
            title: if c.id == 0 { "New contact" } else { "Edit" }.into(),
            back: true,
            body: vec![
                field(NAME, "Name", &c.name, 1),
                field(NUMBER, "Phone number", &c.number, 1),
                field(MAIL, "Email", &c.mail, 1),
                field(NOTE, "Note", &c.note, 4),
            ],
            foot: vec![("Save".into(), Look::Filled, (DO, KEEP))],
            said: self.said.clone(),
            ..Default::default()
        }
    }
    fn showing(&self, c: &Contact, modem: bool) -> View {
        let mut body = vec![Item::Hero {
            top: if c.star { "Favourite" } else { "" }.into(),
            name: c.name.clone(),
            sub: c.number.clone(),
        }];
        if !c.number.is_empty() {
            if modem {
                body.push(Item::row("call", "Call", c.number.clone(), (DO, CALL)));
            }
            body.push(Item::row(
                "chat",
                "Write a message",
                c.number.clone(),
                (DO, WRITE),
            ));
        }
        if !c.mail.is_empty() {
            body.push(Item::row(
                "mail",
                "Write an email",
                c.mail.clone(),
                (DO, POST),
            ));
        }
        if !c.note.is_empty() {
            body.push(Item::Head("Note".into()));
            body.push(Item::text(c.note.clone()));
        }
        body.push(Item::Gap(8.0));
        body.push(Item::switch(
            "star",
            "Favourite",
            "At the top of the list",
            c.star,
            (DO, STAR),
        ));
        View {
            back: true,
            actions: vec![("edit", (DO, EDIT)), ("delete", (DO, DELETE))],
            body,
            dialog: self.sure.then(|| Dialog {
                title: format!("Delete {}?", c.name),
                body: vec![
                    Item::text("Calls and messages stay."),
                    Item::Buttons(vec![
                        ("Cancel".into(), Look::Quiet, (DO, NOT)),
                        ("Delete".into(), Look::Danger, (DO, SURE)),
                    ]),
                ],
            }),
            ..Default::default()
        }
    }
    fn close(&mut self, cx: &mut Cx) {
        self.edit = None;
        self.said.clear();
        cx.focus(None);
    }
}

impl App for Contacts {
    fn opened(&mut self, what: &str, cx: &mut Cx) {
        if !what.to_lowercase().ends_with(".vcf") {
            return;
        }
        let p = PathBuf::from(what);
        cx.work(move || {
            let size = std::fs::metadata(&p).map_or(0, |m| m.len());
            if size > MOST {
                return Read(Err("This file is too large".into()));
            }
            Read(match std::fs::read(&p) {
                Ok(d) => Ok(cards(&String::from_utf8_lossy(&d))),
                Err(_) => Err("This file can't be read".into()),
            })
        });
    }
    fn view(&mut self, cx: &Cx) -> View {
        if let Some(c) = &self.edit {
            return self.editing(c);
        }
        if let Some(c) = self.person(cx) {
            return self.showing(c, cx.line.modem);
        }
        let mut v = View {
            title: "Contacts".into(),
            fab: Some(("person_add", (DO, NEW))),
            said: self.said.clone(),
            ..Default::default()
        };
        if let Some(l) = &self.file {
            let new = unknown(l.clone(), &cx.line.contacts).len();
            let mut body = vec![Item::text(match (l.len(), new) {
                (0, _) => "There is nobody in this file.".into(),
                (_, 0) => "You have everybody in this file already.".into(),
                (n, m) if n == m => format!("{n} in this file."),
                (n, m) => format!("{n} in this file, {m} of them new."),
            })];
            let mut buttons = vec![("Cancel".into(), Look::Quiet, (DO, NOT))];
            if new > 0 {
                buttons.push(("Add".into(), Look::Filled, (DO, TAKE)));
            }
            body.push(Item::Buttons(buttons));
            v.dialog = Some(Dialog {
                title: "Add contacts?".into(),
                body,
            });
        }
        let all = &cx.line.contacts;
        if all.is_empty() {
            v.empty = Some((
                "person",
                "Nobody here yet. A .vcf file from another phone opens from Files.".into(),
            ));
            return v;
        }
        v.actions = vec![("download", (DO, OUT))];
        v.body.push(Item::Field {
            id: SEARCH,
            hint: "Search".into(),
            text: self.query.clone(),
            secret: false,
            lines: 1,
            digits: false,
        });
        let q = self.query.trim().to_lowercase();
        let number = digits(&q);
        let fits = |c: &&Contact| {
            q.is_empty()
                || c.name.to_lowercase().contains(&q)
                || c.mail.to_lowercase().contains(&q)
                || !number.is_empty() && digits(&c.number).contains(&number)
        };
        let row = |c: &Contact| {
            Item::Row(Row {
                glyph: "person",
                title: mine(&c.name),
                sub: if c.number.is_empty() {
                    &c.mail
                } else {
                    &c.number
                }
                .clone(),
                msg: Some((PERSON, c.id)),
                ..Default::default()
            })
        };
        let n = v.body.len();
        if q.is_empty() && all.iter().any(|c| c.star) {
            v.body.push(Item::Head("Favourites".into()));
            v.body.extend(all.iter().filter(|c| c.star).map(row));
        }
        let mut last = None;
        for c in all.iter().filter(fits) {
            let first = c.name.chars().next().map(|c| c.to_uppercase().to_string());
            let letter = first.filter(|l| l.chars().all(char::is_alphabetic));
            let letter = letter.unwrap_or_else(|| "#".into());
            if q.is_empty() && last.as_ref() != Some(&letter) {
                v.body.push(Item::Head(letter.clone()));
                last = Some(letter);
            }
            v.body.push(row(c));
        }
        if v.body.len() == n {
            v.body.push(Item::Text {
                text: "Nobody found".into(),
                size: 16.0,
                dim: true,
                middle: true,
            });
        }
        v.body.push(Item::Gap(76.0));
        v
    }
    fn tap(&mut self, m: Msg, cx: &mut Cx) {
        let who = self.person(cx).cloned();
        match (m, who) {
            ((PERSON, id), _) => {
                self.now = Some(id);
                self.said.clear();
                cx.focus(None);
                cx.out.push(Out::Top);
            }
            ((DO, NEW), _) => {
                self.edit = Some(Contact::default());
                self.said.clear();
                cx.focus(Some(NAME));
                cx.out.push(Out::Top);
            }
            ((DO, EDIT), Some(c)) => {
                self.edit = Some(c);
                cx.out.push(Out::Top);
            }
            ((DO, KEEP), _) => {
                let Some(c) = self.edit.clone() else { return };
                if c.name.trim().is_empty() {
                    self.said = "A name is needed".into();
                    return;
                }
                self.now = Some(cx.line.keep(c));
                self.close(cx);
            }
            ((DO, DELETE), _) => self.sure = true,
            ((DO, SURE), Some(c)) => {
                cx.line.drop_contact(c.id);
                (self.sure, self.now) = (false, None);
            }
            ((DO, NOT), _) => (self.sure, self.file) = (false, None),
            ((DO, STAR), Some(c)) => {
                let star = !c.star;
                cx.line.keep(Contact { star, ..c });
            }
            ((DO, CALL), Some(c)) => cx.line.dial(&c.number),
            ((DO, WRITE), Some(c)) => cx.out.push(Out::Go("messages", c.number)),
            ((DO, POST), Some(c)) => {
                cx.out.push(Out::Run(vec![
                    "xdg-open".into(),
                    format!("mailto:{}", c.mail),
                ]));
            }
            ((DO, TAKE), _) => {
                let new = unknown(self.file.take().unwrap_or_default(), &cx.line.contacts);
                self.said = match new.len() {
                    1 => "One contact added".into(),
                    n => format!("{n} contacts added"),
                };
                cx.line.keep_all(new);
            }
            ((DO, OUT), _) => {
                let text = written(&cx.line.contacts);
                cx.work(move || {
                    let docs = disk::xdg("XDG_DOCUMENTS_DIR", "Documents");
                    Wrote(file_for(&docs, &text).map_err(|e| e.to_string()))
                });
            }
            _ => {}
        }
    }
    fn text(&mut self, f: u16, t: String, _: &mut Cx) {
        match (f, &mut self.edit) {
            (SEARCH, _) => self.query = t,
            (NAME, Some(c)) => c.name = t,
            (NUMBER, Some(c)) => c.number = t,
            (MAIL, Some(c)) => c.mail = t,
            (NOTE, Some(c)) => c.note = t,
            _ => {}
        }
    }
    fn enter(&mut self, f: u16, cx: &mut Cx) {
        cx.focus(match f {
            NAME => Some(NUMBER),
            NUMBER => Some(MAIL),
            _ => None,
        });
    }
    fn back(&mut self, cx: &mut Cx) -> bool {
        if self.sure || self.file.is_some() {
            (self.sure, self.file) = (false, None);
        } else if self.edit.is_some() {
            self.close(cx);
        } else if self.now.take().is_none() {
            if self.query.is_empty() {
                return false;
            }
            self.query.clear();
            cx.focus(None);
        }
        true
    }
    fn done(&mut self, r: Done, _: &mut Cx) {
        let r = match r.downcast::<Read>() {
            Ok(l) => {
                (self.edit, self.now) = (None, None);
                match l.0 {
                    Ok(l) => self.file = Some(l),
                    Err(e) => self.said = e,
                }
                return;
            }
            Err(r) => r,
        };
        if let Ok(w) = r.downcast::<Wrote>() {
            self.said = match w.0 {
                Ok(p) => format!("Saved as {}", p.display()),
                Err(e) => format!("Couldn't save: {e}"),
            };
        }
    }
}

/// Never over a file that is there, and for nobody else to read.
fn file_for(dir: &std::path::Path, text: &str) -> std::io::Result<PathBuf> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    std::fs::create_dir_all(dir)?;
    let day = agenda::now().format("%Y-%m-%d");
    for n in 1..1000 {
        let more = if n == 1 {
            String::new()
        } else {
            format!(" ({n})")
        };
        let p = dir.join(format!("Contacts {day}{more}.vcf"));
        let new = std::fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&p);
        match new {
            Ok(mut f) => {
                f.write_all(text.as_bytes())?;
                return Ok(p);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cards_of_other_phones() {
        let text = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:Quispe;Ana;;;\r\nFN:Ana Quispe\r\nitem1.TEL;TYPE=CELL:+51 999 000 111\r\nTEL:1\r\nEMAIL;TYPE=HOME:ana@exa\r\n mple.org\r\nNOTE:one\\ntwo\\, three\r\nPHOTO:abc\r\nEND:VCARD\r\n\
            BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:Mu=C3=B1oz;Jos=C3=A9;;;\r\nTEL;CELL:555\r\nEND:VCARD\r\n\
            BEGIN:VCARD\nTEL:777\nEND:VCARD\nBEGIN:VCARD\nEND:VCARD\nTEL:9";
        let l = cards(text);
        assert_eq!(l.len(), 3);
        assert_eq!(
            (l[0].name.as_str(), l[0].number.as_str()),
            ("Ana Quispe", "+51 999 000 111")
        );
        assert_eq!(
            (l[0].mail.as_str(), l[0].note.as_str()),
            ("ana@example.org", "one\ntwo, three")
        );
        assert_eq!(l[1].name, "José Muñoz");
        assert_eq!(l[2].name, "777");
        // What we write we can read.
        assert_eq!(cards(&written(&l)), l);
        assert_eq!(unquoted("a=4"), "a=4");
        assert_eq!(unquoted("=é"), "=é");
    }
    #[test]
    fn nobody_comes_twice() {
        let c = |name: &str, number: &str| Contact {
            name: name.into(),
            number: number.into(),
            ..Default::default()
        };
        let have = [c("Ana", "+51 999 000 111")];
        let new = unknown(
            vec![
                c("ana", "999000111"),
                c("Ben", ""),
                c("Ben", ""),
                c("Ana", "123"),
            ],
            &have,
        );
        assert_eq!(new, [c("Ben", ""), c("Ana", "123")]);
    }
}
