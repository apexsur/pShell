// SPDX-License-Identifier: AGPL-3.0-or-later
//! The layouts of real keyboards. Apps get theirs from the system's own files, by its name; what is typed into the
//! shell itself is looked up in `data/keyboards.txt`, which `tools/keyboards.py` made from the same files.
//!
//! The American layout is always there beside the chosen one. The keyboard on the screen presses its keys, and in apps
//! that show Greek or Cyrillic it is what Ctrl+C is found by.
use std::sync::OnceLock;

/// Nothing but the American layout, as the setting says it.
pub const US: &str = "us";

#[derive(Debug)]
pub struct Layout {
    pub id: &'static str,
    pub name: &'static str,
    /// What each key writes: alone, with Shift, with AltGr, with both.
    rows: [Vec<char>; 4],
}
/// A dead key and what it makes: itself alone, then pairs of a letter and what that becomes.
type Mark = (char, Vec<char>);

fn data() -> &'static (Vec<Layout>, Vec<Mark>) {
    static ALL: OnceLock<(Vec<Layout>, Vec<Mark>)> = OnceLock::new();
    ALL.get_or_init(|| {
        let (boards, marks) = (include_str!("../../data/keyboards.txt").split_once("\n\n"))
            .expect("two parts in data/keyboards.txt");
        let lines: Vec<&str> = boards.lines().collect();
        let one = |l: &[&'static str]| {
            let (id, name) = l[0].split_once('\t')?;
            Some(Layout {
                id,
                name,
                rows: [1, 2, 3, 4].map(|i| l[i].chars().collect()),
            })
        };
        let mark = |l: &str| {
            let mut c = l.chars();
            Some((c.next()?, c.collect()))
        };
        (
            lines.chunks_exact(5).filter_map(one).collect(),
            marks.lines().filter_map(mark).collect(),
        )
    })
}
/// All but the American one, as they are offered.
pub fn all() -> &'static [Layout] {
    &data().0
}
pub fn find(id: &str) -> Option<&'static Layout> {
    all().iter().find(|l| l.id == id)
}

/// The place of a key in the rows, by the kernel's code.
fn place(code: u16) -> Option<usize> {
    let from = |first: u16, at: usize| at + (code - first) as usize;
    Some(match code {
        41 => 0,
        2..=13 => from(2, 1),
        16..=27 => from(16, 13),
        43 => 25,
        30..=40 => from(30, 26),
        86 => 37,
        44..=53 => from(44, 38),
        _ => return None,
    })
}

impl Layout {
    /// What a key writes. A combining character is a dead key.
    fn key(&self, code: u16, shift: bool, caps: bool, more: bool) -> Option<char> {
        let i = place(code)?;
        let at = |s: bool| self.rows[s as usize + 2 * more as usize].get(i).copied();
        let (low, high) = (at(false)?, at(true)?);
        // Caps Lock is only for letters that have a large one.
        let pair = low.to_uppercase().eq([high]) && low != high;
        let c = if shift ^ (caps && pair) { high } else { low };
        (c != ' ').then_some(c)
    }
}

fn mark(c: char) -> Option<&'static Mark> {
    data().1.iter().find(|m| m.0 == c)
}
/// A dead key and what came after it. Alone, or with a space, it is the sign itself.
fn joined((sign, marks): &Mark, c: char) -> Option<char> {
    let alone = marks.first().copied().filter(|m| *m != ' ');
    if c == ' ' || c == *sign {
        return alone;
    }
    (marks.get(1..)?.chunks_exact(2)).find_map(|p| (p[0] == c).then_some(p[1]))
}

/// The keyboard that somebody types on.
#[derive(Default)]
pub struct Board {
    pub layout: Option<&'static Layout>,
    /// The American one for now, although there is another.
    pub plain: bool,
    /// AltGr is down.
    more: bool,
    dead: Option<char>,
}
impl Board {
    /// As the setting has it. Empty is what the system says.
    pub fn new(set: &str) -> Board {
        Board {
            layout: find(if set.is_empty() { system() } else { set }),
            ..Default::default()
        }
    }
    /// The layout in use, if it isn't the American one.
    pub fn now(&self) -> Option<&'static Layout> {
        self.layout.filter(|_| !self.plain)
    }
    /// The right Alt key, which here is no Alt.
    pub fn alt_gr(&self, code: u16) -> bool {
        code == 100 && self.now().is_some()
    }
    pub fn hold(&mut self, code: u16, down: bool) {
        if code == 100 {
            self.more = down;
        }
    }
    /// What a key that goes down writes. `again`: it is only still held.
    pub fn write(&mut self, code: u16, shift: bool, caps: bool, again: bool) -> Option<char> {
        let c = match code {
            57 => ' ',
            _ => self.now()?.key(code, shift, caps, self.more)?,
        };
        let is_dead = mark(c).is_some();
        if let Some(d) = self.dead.take_if(|_| !again) {
            // What doesn't go together is written as if there had been no dead key.
            return joined(mark(d)?, c).or((!is_dead).then_some(c));
        }
        if is_dead {
            self.dead = Some(c);
            return None;
        }
        Some(c)
    }
}

/// What the system was set up with, or the American one.
pub fn system() -> &'static str {
    static FOUND: OnceLock<&'static str> = OnceLock::new();
    FOUND.get_or_init(|| {
        if cfg!(test) {
            return US;
        }
        // Debian; systemd, for X and for the console; and Alpine.
        [
            "/etc/default/keyboard",
            "/etc/X11/xorg.conf.d/00-keyboard.conf",
            "/etc/vconsole.conf",
            "/etc/conf.d/loadkmap",
        ]
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .find_map(|t| named(&t))
        .unwrap_or(US)
    })
}
/// The layout that one of those files names.
fn named(text: &str) -> Option<&'static str> {
    let value = |key: &str| {
        (text.lines().map(str::trim).filter(|l| !l.starts_with('#'))).find_map(|l| {
            let v = match l.strip_prefix("Option") {
                Some(o) => o.trim().strip_prefix(&format!("\"{key}\""))?,
                None => l.strip_prefix(key)?.strip_prefix('=')?,
            };
            // Several at once are separated by commas, and the first is what it starts with.
            let v = v.trim().trim_matches(['"', '\'']);
            let v = v.split(',').next().unwrap_or_default().to_lowercase();
            (!v.is_empty()).then_some(v)
        })
    };
    let first = |a: &str, b: &str| value(a).or_else(|| value(b));
    if let Some(l) = first("XKBLAYOUT", "XkbLayout") {
        let kind = first("XKBVARIANT", "XkbVariant").unwrap_or_default();
        let whole = find(&format!("{l}({kind})")).or_else(|| find(&l));
        return whole.map(|l| l.id).or((l == US).then_some(US));
    }
    // "de-latin1", "/etc/keymap/fr.bmap.gz".
    let map = value("KEYMAP")?;
    let map = map.rsplit('/').next()?;
    let name = map.split(['-', '.', '_']).next()?;
    let id = match name {
        "uk" => "gb",
        "sg" => "ch",
        "br" => "br",
        n => n,
    };
    find(id).map(|l| l.id).or((id == US).then_some(US))
}

/// What apps get: the American layout and, as a second group, this one. Their own keyboard library puts it together
/// from the files every system has.
pub fn keymap(layout: Option<&Layout>) -> String {
    let with = layout.map_or(String::new(), |l| format!("+{}:2", l.id));
    format!(
        "xkb_keymap {{\n xkb_keycodes {{ include \"evdev+aliases(qwerty)\" }};\n xkb_types {{ include \"complete\" }};\n xkb_compat {{ include \"complete\" }};\n xkb_symbols {{ include \"pc+us{with}+inet(evdev)\" }};\n}};\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn types(id: &str, keys: &[(u16, bool, bool)]) -> String {
        let mut b = Board::new(id);
        let mut one = |&(code, shift, more): &(u16, bool, bool)| {
            b.hold(100, more);
            b.write(code, shift, false, false)
        };
        keys.iter().filter_map(&mut one).collect()
    }

    #[test]
    fn every_layout_is_whole() {
        assert!(all().len() > 30);
        for l in all() {
            for r in &l.rows {
                assert_eq!(r.len(), 48, "{}", l.id);
            }
            // The digits are somewhere on each, or a PIN couldn't be typed. Lithuanian has them behind AltGr.
            for d in '0'..='9' {
                assert!(l.rows.iter().any(|r| r.contains(&d)), "{} {d}", l.id);
            }
        }
    }

    #[test]
    fn letters_where_they_are_printed() {
        // The same three keys.
        let keys = [(16, false, false), (21, false, false), (44, true, false)];
        assert_eq!(types("de", &keys), "qzY");
        assert_eq!(types("fr", &keys), "ayW");
        assert_eq!(types("ru", &keys), "йнЯ");
        assert_eq!(types("gb", &[(4, true, false), (3, true, false)]), "£\"");
        // AltGr: the at sign and the euro.
        assert_eq!(types("de", &[(16, false, true), (18, false, true)]), "@€");
        assert_eq!(types("de", &[(86, false, false), (86, true, false)]), "<>");
        // The American one is looked up elsewhere.
        assert_eq!(types("us", &keys), "");
    }

    #[test]
    fn dead_keys() {
        const ACUTE: (u16, bool, bool) = (13, false, false);
        const E: (u16, bool, bool) = (18, false, false);
        const X: (u16, bool, bool) = (45, false, false);
        const SPACE: (u16, bool, bool) = (57, false, false);
        assert_eq!(types("de", &[ACUTE, E, E]), "ée");
        assert_eq!(types("de", &[ACUTE, SPACE, SPACE]), "´ ");
        assert_eq!(types("de", &[ACUTE, ACUTE, E]), "´e");
        assert_eq!(types("de", &[ACUTE, X]), "x");
        // The tilde of a Brazilian keyboard.
        assert_eq!(types("br", &[(40, false, false), (30, true, false)]), "Ã");
        // Held, a dead key stays one.
        let mut b = Board::new("de");
        assert_eq!(b.write(13, false, false, false), None);
        assert_eq!(b.write(13, false, false, true), None);
        assert_eq!(b.write(18, false, false, false), Some('é'));
    }

    #[test]
    fn caps_lock_is_for_letters() {
        let mut b = Board::new("fr");
        assert_eq!(b.write(16, false, true, false), Some('A'));
        assert_eq!(b.write(16, true, true, false), Some('a'));
        assert_eq!(b.write(2, false, true, false), Some('&'));
    }

    #[test]
    fn what_the_system_was_set_up_with() {
        let is = |t: &str| named(t);
        assert_eq!(is("XKBMODEL=\"pc105\"\nXKBLAYOUT=\"de,us\"\n"), Some("de"));
        assert_eq!(is("XKBLAYOUT=\"ch\"\nXKBVARIANT=\"fr\"\n"), Some("ch(fr)"));
        assert_eq!(is("# XKBLAYOUT=de\nKEYMAP=uk\n"), Some("gb"));
        assert_eq!(is("KEYMAP=de-latin1-nodeadkeys\n"), Some("de"));
        assert_eq!(is("KEYMAP=/etc/keymap/fr.bmap.gz\n"), Some("fr"));
        assert_eq!(is("        Option \"XkbLayout\" \"pt\"\n"), Some("pt"));
        assert_eq!(is("XKBLAYOUT=\"us\"\n"), Some("us"));
        assert_eq!(is("XKBLAYOUT=\"xx\"\n"), None);
        assert_eq!(is(""), None);
    }

    #[test]
    fn apps_get_both() {
        assert!(keymap(None).contains("\"pc+us+inet(evdev)\""));
        assert!(keymap(find("ch(fr)")).contains("\"pc+us+ch(fr):2+inet(evdev)\""));
    }
}
