// SPDX-License-Identifier: AGPL-3.0-or-later
//! The shell in other languages. The source is in English, and `data/languages` has a file for each other one.
//!
//! Nothing is translated where it is written. The shell's own parts all draw their text with `Letters::line`, and its
//! apps all hand over a `View`: those two places look every text up. What is somebody's own, such as the name of a song,
//! is marked with [`mine`], or drawn with `Letters::own`, and stays as it is.
//!
//! In a file, a line has the English text, a tab, and the translation. `{}` stands for whatever is there, `{~}` for the
//! same translated, and `{1}` for the first gap where the order is another. Dates are put together from `@day`, `@month`
//! and the names of the days and months.
use crate::native::{Cell, End, Item, Row, View};
use std::{cell::RefCell, collections::HashMap, sync::Mutex};

/// Which there are: the id, a locale for programs, the language's own name, and the texts.
pub const ALL: [(&str, &str, &str, &str); 4] = [
    (
        "de",
        "de_DE.UTF-8",
        "Deutsch",
        include_str!("../data/languages/de.txt"),
    ),
    (
        "es",
        "es_ES.UTF-8",
        "Español",
        include_str!("../data/languages/es.txt"),
    ),
    (
        "fr",
        "fr_FR.UTF-8",
        "Français",
        include_str!("../data/languages/fr.txt"),
    ),
    (
        "pt",
        "pt_BR.UTF-8",
        "Português",
        include_str!("../data/languages/pt.txt"),
    ),
];

const MINE: char = '\u{2063}';

struct Tongue {
    id: &'static str,
    whole: HashMap<&'static str, &'static str>,
    /// Those with gaps: what is between the gaps, and the translation. The most exact come first.
    gaps: Vec<(Vec<&'static str>, &'static str)>,
    /// What was asked for before. Nearly every text is drawn more than once.
    known: HashMap<String, Option<String>>,
}

thread_local! {
    /// Of the thread that draws. The others only make texts, and tests don't get into each other's way.
    static NOW: RefCell<Option<Tongue>> = const { RefCell::new(None) };
}
/// The setting, for reading the names of other programs, which is done on a thread.
static CHOSEN: Mutex<String> = Mutex::new(String::new());

/// "de_AT.utf8" and the like. Empty is what the system says. True if it is another one than before.
pub fn set(chosen: &str) -> bool {
    let mut lang = chosen.to_owned();
    if !cfg!(test) {
        *CHOSEN.lock().unwrap() = lang.clone();
        for k in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            if lang.is_empty() {
                lang = std::env::var(k).unwrap_or_default();
            }
        }
    }
    let short = lang.split(['_', '.', '-', '@']).next().unwrap_or_default();
    let new = ALL.iter().find(|l| l.0 == short);
    NOW.with_borrow_mut(|now| {
        let other = now.as_ref().map(|n| n.id) != new.map(|l| l.0);
        if other {
            *now = new.map(|l| Tongue::read(l.0, l.3));
        }
        other
    })
}
/// The language chosen in Settings, if any.
pub fn chosen() -> String {
    CHOSEN.lock().unwrap().clone()
}

impl Tongue {
    fn read(id: &'static str, text: &'static str) -> Tongue {
        let lines =
            || (text.lines().filter(|l| !l.starts_with('#'))).filter_map(|l| l.split_once('\t'));
        let mut gaps: Vec<(Vec<&str>, &str)> = lines()
            .filter(|(en, _)| en.contains("{}"))
            .map(|(en, to)| (en.split("{}").collect(), to))
            .collect();
        gaps.sort_by_key(|(parts, _)| {
            std::cmp::Reverse(parts.iter().map(|p| p.len()).sum::<usize>())
        });
        Tongue {
            id,
            whole: lines().filter(|(en, _)| !en.contains("{}")).collect(),
            gaps,
            known: HashMap::new(),
        }
    }

    fn look(&mut self, en: &str) -> Option<String> {
        if let Some(to) = self.whole.get(en) {
            return Some((*to).to_owned());
        }
        if !en.contains(char::is_alphabetic) {
            return None;
        }
        if let Some(to) = self.known.get(en) {
            return to.clone();
        }
        let to = self.find(en);
        if self.known.len() > 800 {
            self.known.clear();
        }
        self.known.insert(en.to_owned(), to.clone());
        to
    }
    fn find(&mut self, en: &str) -> Option<String> {
        if let Some(d) = self.date(en) {
            return Some(d);
        }
        let fits = (self.gaps.iter()).find_map(|(parts, to)| Some((fit(parts, en)?, *to)));
        if let Some((held, to)) = fits {
            return Some(self.fill(to, &held));
        }
        // Several things in a line, each by itself.
        for (by, some) in [(" · ", true), (", ", false)] {
            if en.contains(by) {
                let parts: Vec<_> = en.split(by).map(|p| (p, self.look(p))).collect();
                let plain = |p: &str| !p.contains(char::is_alphabetic);
                let known = parts.iter().filter(|p| p.1.is_some()).count();
                // A comma is also in what people write.
                if known > 0 && (some || parts.iter().all(|(p, to)| to.is_some() || plain(p))) {
                    let all = parts.into_iter().map(|(p, to)| to.unwrap_or(p.into()));
                    return Some(all.collect::<Vec<_>>().join(by));
                }
            }
        }
        None
    }
    fn fill(&mut self, to: &str, held: &[&str]) -> String {
        let (mut out, mut rest, mut next) = (String::new(), to, 0);
        while let Some((before, (what, after))) = rest
            .split_once('{')
            .and_then(|(b, r)| Some((b, r.split_once('}')?)))
        {
            out.push_str(before);
            let which = what.trim_start_matches('~').parse::<usize>();
            let it = held.get(which.map_or(next, |n| n.wrapping_sub(1)));
            let it = it.copied().unwrap_or_default();
            next += 1;
            match what.starts_with('~').then(|| self.look(it)).flatten() {
                Some(t) => out.push_str(&t),
                None => out.push_str(it),
            }
            rest = after;
        }
        out + rest
    }

    /// "Mon", "14 December", "December 2026", "14 Dec 2026", "Mon 14 Dec".
    fn date(&self, en: &str) -> Option<String> {
        const MONTHS: [&str; 12] = [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ];
        let words: Vec<&str> = en.split(' ').collect();
        let month = |w: &str| {
            let whole = MONTHS.contains(&w);
            let short = w.len() == 3 && MONTHS.iter().any(|m| m.starts_with(w));
            (whole || short).then(|| self.whole.get(w).copied().unwrap_or_default())
        };
        let digits = |w: &str| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit());
        let put = |form: &str, a: &str, b: &str| {
            let form = self.whole.get(form)?;
            Some(form.replacen("{}", a, 1).replacen("{}", b, 1))
        };
        match words[..] {
            [d, m] if digits(d) && d.len() < 3 => put("@day", d, month(m)?),
            [m, y] if digits(y) && y.len() == 4 => put("@month", month(m)?, y),
            [d, m, y] if digits(d) && digits(y) && y.len() == 4 => {
                put("@month", &put("@day", d, month(m)?)?, y)
            }
            [w, d, m] if digits(d) && w.len() == 3 => {
                let day = put("@day", d, month(m)?)?;
                Some(format!("{} {day}", self.whole.get(w)?))
            }
            _ => None,
        }
    }
}

/// What is in the gaps, if a text is made of these parts.
fn fit<'a>(parts: &[&str], text: &'a str) -> Option<Vec<&'a str>> {
    let (first, rest) = parts.split_first()?;
    let (last, middle) = rest.split_last()?;
    let mut left = text.strip_prefix(first)?.strip_suffix(last)?;
    let mut held = vec![];
    for m in middle {
        let (a, b) = left.split_once(m)?;
        held.push(a);
        left = b;
    }
    held.push(left);
    held.iter().all(|h| !h.is_empty()).then_some(held)
}

/// A text of the shell, in the language of the shell.
pub fn say(text: &str) -> String {
    let other = NOW.with_borrow_mut(|now| now.as_mut().and_then(|n| n.look(text)));
    other.unwrap_or_else(|| text.to_owned())
}
/// The same for what is drawn: only if there is something to change.
pub fn drawn(text: &str) -> Option<String> {
    if let Some(own) = text.strip_prefix(MINE) {
        return Some(own.into());
    }
    NOW.with_borrow_mut(|now| now.as_mut().and_then(|n| n.look(text)))
}
/// What somebody wrote, or called something. It is never translated.
pub fn mine(text: impl AsRef<str>) -> String {
    format!("{MINE}{}", text.as_ref())
}
/// Without the mark.
pub fn bare(text: &str) -> &str {
    text.strip_prefix(MINE).unwrap_or(text)
}

/// All of what an app shows, but not what is being written into it.
pub fn view(v: &mut View) {
    one(&mut v.title);
    one(&mut v.said);
    v.body.iter_mut().chain(&mut v.side).for_each(item);
    v.foot.iter_mut().for_each(|f| one(&mut f.0));
    if let Some((_, text)) = &mut v.empty {
        one(text);
    }
    if let Some(d) = &mut v.dialog {
        one(&mut d.title);
        d.body.iter_mut().for_each(item);
    }
}
fn one(text: &mut String) {
    if let Some(t) = drawn(text) {
        *text = t;
    }
}
fn item(i: &mut Item) {
    match i {
        Item::Head(t) | Item::Text { text: t, .. } => one(t),
        Item::Row(Row {
            title, sub, end, ..
        }) => {
            one(title);
            one(sub);
            if let End::Text(t) = end {
                one(t);
            }
        }
        Item::Slide { title, shown, .. } => {
            one(title);
            one(shown);
        }
        Item::Chips { title, list } => {
            one(title);
            list.iter_mut().for_each(|c| one(&mut c.0));
        }
        Item::Field { hint, .. } => one(hint),
        Item::Cells { list, .. } => {
            for Cell { text, label, .. } in list {
                one(text);
                one(label);
            }
        }
        Item::Buttons(list) => list.iter_mut().for_each(|b| one(&mut b.0)),
        // What is said in a conversation is theirs, but not when, or that it wasn't sent.
        Item::Bubble { foot, .. } => one(foot),
        Item::Hero { top, name, sub } => [top, name, sub].into_iter().for_each(one),
        Item::Tiles(list) => {
            for t in list {
                one(&mut t.title);
                one(&mut t.value);
            }
        }
        Item::Meter(_) | Item::Gap(_) | Item::Art { .. } => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRY: &str = "# a note\nMusic\tMusik\nToday\tHeute\nOff\tAus\nMon\tMo\nMonday\tMontag\nDec\tDez.\nDecember\tDezember\n@day\t{}. {}\n@month\t{} {}\n{} free of {}\tvon {2} sind {1} frei\nLate, {}\tVerspätet, {~}\nDelete {}?\t{} löschen?\n";

    fn all(list: &[(&str, &str)]) {
        let mut t = Tongue::read("de", TRY);
        // The second time it is remembered.
        for _ in 0..2 {
            for (en, to) in list {
                assert_eq!(t.look(en).as_deref().unwrap_or(en), *to);
            }
        }
    }

    #[test]
    fn words_and_gaps() {
        all(&[
            ("Music", "Musik"),
            ("music", "music"),
            ("3 GB free of 9 GB", "von 9 GB sind 3 GB frei"),
            ("Delete Music?", "Music löschen?"),
            ("Delete ?", "Delete ?"),
            ("Off · Today", "Aus · Heute"),
            ("Off · Living room", "Aus · Living room"),
            ("Music, please", "Music, please"),
        ]);
    }

    #[test]
    fn dates() {
        all(&[
            ("14 December", "14. Dezember"),
            ("Monday, 14 December", "Montag, 14. Dezember"),
            ("Mon, 14 Dec", "Mo, 14. Dez."),
            ("Mon 14 Dec, 12:30", "Mo 14. Dez., 12:30"),
            ("14 Dec 2026", "14. Dez. 2026"),
            ("December 2026", "Dezember 2026"),
            ("Late, 14 Dec", "Verspätet, 14. Dez."),
            ("14:35", "14:35"),
        ]);
    }

    #[test]
    fn what_is_mine_stays() {
        assert!(!set("xx_XX.UTF-8"));
        assert!(set("de_AT.utf8") && !set("de"));
        assert_eq!(say("Settings"), "Einstellungen");
        let mut v = View {
            title: "Settings".into(),
            body: vec![Item::row("draft", mine("Settings"), "Settings", (1, 1))],
            ..Default::default()
        };
        view(&mut v);
        assert_eq!(v.title, "Einstellungen");
        let Item::Row(r) = &v.body[0] else { panic!() };
        assert_eq!((&*r.title, &*r.sub), ("Settings", "Einstellungen"));
        assert!(set(""));
        assert_eq!(say("Settings"), "Settings");
        assert_eq!(drawn(&mine("Settings")).unwrap(), "Settings");
    }

    #[test]
    fn every_language_is_in_order() {
        for (id, _, _, text) in ALL {
            let t = Tongue::read(id, text);
            for must in ["@day", "@month", "Monday", "Mon", "January", "Jan", "May"] {
                assert!(t.whole.contains_key(must), "{id}: {must}");
            }
            for l in text.lines().filter(|l| !l.starts_with('#')) {
                let two: Vec<_> = l.split('\t').collect();
                assert!(two.len() == 2 && !two[1].is_empty(), "{id}: {l}");
                assert!(
                    two[0].starts_with('@')
                        || two[0].matches('{').count() == two[1].matches('{').count(),
                    "{id}: {l}"
                );
            }
        }
    }
}
