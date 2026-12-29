// SPDX-License-Identifier: AGPL-3.0-or-later
//! Words for the keyboard: which ones start like this, and which one a finger drew. English comes with the shell;
//! other languages use the spelling dictionaries that are installed. What somebody types often is learned, and stays
//! on the device.

use std::collections::HashMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Common English words, the most common first.
const ENGLISH: &str = include_str!("../../data/words/en.txt");
/// How common a word is that only a spelling dictionary knows.
const PLAIN: u32 = 12_000;
/// More than this would take too much memory, and somebody has a language with very long lists.
const MOST: usize = 150_000;
const LEARNED: usize = 3000;

/// All words in one text, sorted without accents and capitals.
#[derive(Default)]
pub struct Words {
    text: String,
    /// Where each word starts and how long it is, and its rank: lower is more common.
    all: Vec<(u32, u8, u32)>,
}

/// The letter below the accent, small. Nothing for signs inside a word, such as an apostrophe.
pub fn base(c: char) -> Option<char> {
    let c = c.to_lowercase().next()?;
    Some(match c {
        'a'..='z' => c,
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' | 'æ' => 'a',
        'ç' | 'ć' | 'č' => 'c',
        'ď' | 'đ' | 'ð' => 'd',
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => 'e',
        'ğ' | 'ģ' => 'g',
        'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ı' | 'į' => 'i',
        'ķ' => 'k',
        'ł' | 'ľ' | 'ļ' => 'l',
        'ñ' | 'ń' | 'ň' | 'ņ' => 'n',
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ő' | 'œ' => 'o',
        'ř' => 'r',
        'ß' | 'ś' | 'š' | 'ş' | 'ș' => 's',
        'ť' | 'ţ' | 'ț' => 't',
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' | 'ű' | 'ų' => 'u',
        'ý' | 'ÿ' => 'y',
        'ź' | 'ż' | 'ž' => 'z',
        '\'' | '’' | '-' => return None,
        c => c,
    })
}
fn bases(w: &str) -> String {
    w.chars().filter_map(base).collect()
}
/// Whether this belongs to a word.
pub fn letter(c: char) -> bool {
    c.is_alphabetic() || c == '\''
}

impl Words {
    fn build(list: impl IntoIterator<Item = (String, u32)>) -> Words {
        let mut all: Vec<(String, String, u32)> = list
            .into_iter()
            .filter(|(w, _)| w.len() < 40 && !w.is_empty() && w.chars().all(letter))
            .take(MOST)
            .map(|(w, r)| (bases(&w), w, r))
            .collect();
        all.sort();
        // The same word twice: the more common one, which is first.
        all.dedup_by(|b, a| a.1 == b.1);
        let mut out = Words {
            text: String::with_capacity(all.iter().map(|w| w.1.len()).sum()),
            all: Vec::with_capacity(all.len()),
        };
        for (_, w, r) in all {
            out.all.push((out.text.len() as u32, w.len() as u8, r));
            out.text.push_str(&w);
        }
        out
    }
    /// For a language like "pt_BR"; English when there is nothing for it.
    pub fn load(lang: &str) -> Words {
        let folders = [
            "/usr/share/hunspell",
            "/usr/share/myspell/dicts",
            "/usr/share/myspell",
        ];
        let file = if cfg!(test) {
            None
        } else {
            spelling(lang, &folders)
        };
        let mut list: Vec<(String, u32)> = vec![];
        if file.is_none() || lang.is_empty() || lang.starts_with("en") {
            list.extend(
                ENGLISH
                    .lines()
                    .enumerate()
                    .map(|(i, w)| (w.to_owned(), i as u32)),
            );
        }
        if let Some(f) = file {
            list.extend(read(&f).into_iter().map(|w| (w, PLAIN)));
        }
        Words::build(list)
    }
    fn word(&self, i: usize) -> &str {
        let (at, len, _) = self.all[i];
        &self.text[at as usize..at as usize + len as usize]
    }
    pub fn knows(&self, w: &str) -> bool {
        self.range(&bases(w)).any(|i| self.word(i) == w)
    }
    /// Those that begin like this, which has no accents or capitals.
    fn range(&self, start: &str) -> Range<usize> {
        let cut = |i: usize| -> String {
            let word = self.word(i).chars().filter_map(base);
            word.take(start.chars().count()).collect()
        };
        let part = |f: &dyn Fn(&str) -> bool| {
            let (mut lo, mut hi) = (0, self.all.len());
            while lo < hi {
                let mid = (lo + hi) / 2;
                if f(&cut(mid)) { lo = mid + 1 } else { hi = mid }
            }
            lo
        };
        part(&|w| w < start)..part(&|w| w <= start)
    }
}

/// The dictionary of a language, or of the same one elsewhere.
fn spelling(lang: &str, folders: &[&str]) -> Option<PathBuf> {
    let lang = lang.split(['.', '@']).next()?;
    let short = lang.split('_').next().filter(|s| s.len() > 1)?;
    let all: Vec<PathBuf> = folders
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "dic"))
        .collect();
    let named = |n: &str| all.iter().find(|p| p.file_stem().is_some_and(|s| s == n));
    let near = || {
        let mut l: Vec<&PathBuf> = all
            .iter()
            .filter(|p| {
                p.file_stem()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| s.starts_with(&format!("{short}_")))
            })
            .collect();
        l.sort();
        l.first().copied()
    };
    named(lang).or_else(|| named(short)).or_else(near).cloned()
}

/// An ending from the file beside a dictionary: what goes, what comes, and what the word must end with.
struct Ending {
    flag: String,
    strip: String,
    add: String,
    when: Vec<(bool, String)>,
}
impl Ending {
    fn put(&self, w: &str) -> Option<String> {
        let end: Vec<char> = w.chars().rev().take(self.when.len()).collect();
        let fits = end.len() == self.when.len()
            && end
                .iter()
                .rev()
                .zip(&self.when)
                .all(|(c, (not, set))| set.is_empty() || set.contains(*c) != *not);
        let stem = w.strip_suffix(self.strip.as_str())?;
        (fits && !stem.is_empty()).then(|| format!("{stem}{}", self.add))
    }
}
/// "[^aeiou]y" as one set per letter; an empty one takes any.
fn condition(t: &str) -> Vec<(bool, String)> {
    let mut out = vec![];
    let mut chars = t.chars();
    while let Some(c) = chars.next() {
        out.push(match c {
            '.' => (false, String::new()),
            '[' => {
                let set: String = chars.by_ref().take_while(|c| *c != ']').collect();
                match set.strip_prefix('^') {
                    Some(s) => (true, s.into()),
                    None => (false, set),
                }
            }
            c => (false, c.to_string()),
        });
    }
    if t == "." { vec![] } else { out }
}
fn flags<'a>(t: &'a str, kind: &str) -> Vec<&'a str> {
    match kind {
        "num" => t.split(',').collect(),
        "long" => (0..t.len() / 2)
            .filter_map(|i| t.get(i * 2..i * 2 + 2))
            .collect(),
        _ => t
            .char_indices()
            .filter_map(|(i, c)| t.get(i..i + c.len_utf8()))
            .collect(),
    }
}
/// The words of a spelling dictionary, with their endings.
fn read(dic: &Path) -> Vec<String> {
    let raw = |p: &Path| std::fs::read(p).unwrap_or_default();
    let rules = raw(&dic.with_extension("aff"));
    let set = String::from_utf8_lossy(&rules)
        .lines()
        .find_map(|l| {
            l.trim()
                .strip_prefix("SET ")
                .map(|s| s.trim().to_uppercase())
        })
        .unwrap_or_default();
    let text = |b: Vec<u8>| match String::from_utf8(b) {
        Ok(t) => t,
        Err(e) if set == "ISO8859-1" || set == "ISO8859-15" => {
            e.into_bytes().iter().map(|b| *b as char).collect()
        }
        Err(_) => String::new(),
    };
    let (rules, list) = (text(rules), text(raw(dic)));
    let mut kind = "";
    let mut ends: Vec<Ending> = vec![];
    for l in rules.lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w[..] {
            ["FLAG", k, ..] => kind = k,
            ["SFX", flag, strip, add, when, ..] => ends.push(Ending {
                flag: flag.into(),
                strip: if strip == "0" { "" } else { strip }.into(),
                add: match add.split('/').next() {
                    Some("0") | None => "",
                    Some(a) => a,
                }
                .into(),
                when: condition(when),
            }),
            _ => {}
        }
    }
    // Those with few come first where there is no room for all.
    let (mut plain, mut made) = (vec![], vec![]);
    for l in list.lines().skip(1) {
        let l = l.split(['\t', ' ']).next().unwrap_or_default();
        let (w, f) = l.split_once('/').unwrap_or((l, ""));
        if w.is_empty() {
            continue;
        }
        plain.push(w.to_owned());
        if made.len() < MOST {
            let has = flags(f, kind);
            made.extend(
                ends.iter()
                    .filter(|e| has.contains(&e.flag.as_str()))
                    .filter_map(|e| e.put(w)),
            );
        }
    }
    plain.extend(made);
    plain
}

/// What somebody types that the dictionary doesn't know, or often.
#[derive(Default)]
pub struct Learned {
    file: PathBuf,
    all: HashMap<String, u32>,
    pub changed: bool,
}
impl Learned {
    fn file() -> PathBuf {
        use crate::native::storage::{own, xdg};
        own(xdg("XDG_DATA_HOME", ".local/share")).join("words.json")
    }
    pub fn load() -> Learned {
        let file = Learned::file();
        let all = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Learned {
            file,
            all,
            changed: false,
        }
    }
    pub fn add(&mut self, w: &str) {
        let n = w.chars().count();
        if !(2..30).contains(&n) || !w.chars().any(char::is_alphabetic) {
            return;
        }
        *self.all.entry(w.into()).or_default() += 1;
        if self.all.len() > LEARNED {
            // What came once goes, and the rest counts half.
            self.all.retain(|_, n| {
                *n /= 2;
                *n > 0
            });
        }
        self.changed = true;
    }
    pub fn save(&mut self) {
        if std::mem::take(&mut self.changed)
            && let Ok(b) = serde_json::to_vec(&self.all)
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = crate::native::write(&self.file, &b);
            // For nobody else's eyes.
            let _ = std::fs::set_permissions(&self.file, PermissionsExt::from_mode(0o600));
        }
    }
    pub fn forget() {
        let _ = std::fs::remove_file(Learned::file());
    }
    /// Lower is more common, as in the dictionary. Once may have been a mistake.
    fn rank(&self, w: &str, known: Option<u32>) -> Option<u32> {
        let n = self.all.get(w).copied().unwrap_or(0);
        match known {
            Some(r) => Some(r / (1 + n)),
            None => (n > 1).then(|| 3000 / n),
        }
    }
}

/// Up to `n` words for what was typed so far, the likeliest first. What it is itself isn't among them.
pub fn like(words: &Words, learned: &Learned, typed: &str, n: usize) -> Vec<String> {
    let start = bases(typed);
    if start.is_empty() {
        return vec![];
    }
    let mut hits: Vec<(u32, String)> = words
        .range(&start)
        .map(|i| (words.word(i), words.all[i].2))
        .filter_map(|(w, r)| Some((learned.rank(w, Some(r))?, w.to_owned())))
        .collect();
    let known = |hits: &[(u32, String)], w: &str| hits.iter().any(|h| h.1 == w);
    for w in learned.all.keys() {
        if bases(w).starts_with(&start)
            && !known(&hits, w)
            && let Some(r) = learned.rank(w, None)
        {
            hits.push((r, w.clone()));
        }
    }
    // Shorter ones first among those nobody knows much about.
    hits.sort_by_key(|(r, w)| (*r, w.len(), w.clone()));
    let mut out: Vec<String> = hits.into_iter().map(|h| h.1).collect();
    out.retain(|w| {
        w.to_lowercase() != typed.to_lowercase() || *w != typed && w.contains(char::is_uppercase)
    });
    out.truncate(n);
    if out.len() < n && start.chars().count() > 2 {
        // One slip: a letter too many, too few, wrong, or two the wrong way round.
        let first: String = start.chars().take(1).collect();
        let mut near: Vec<(u32, &str)> = words
            .range(&first)
            .filter(|&i| words.all[i].1.abs_diff(start.len() as u8) < 3)
            .filter(|&i| slip(&bases(words.word(i)), &start))
            .map(|i| {
                (
                    learned
                        .rank(words.word(i), Some(words.all[i].2))
                        .unwrap_or(PLAIN),
                    words.word(i),
                )
            })
            .collect();
        near.sort();
        for (_, w) in near {
            if out.len() < n
                && !out.iter().any(|o| o == w)
                && w.to_lowercase() != typed.to_lowercase()
            {
                out.push(w.into());
            }
        }
    }
    let shout = typed.chars().count() > 1 && !typed.chars().any(char::is_lowercase);
    let capital = typed.chars().next().is_some_and(char::is_uppercase);
    for w in &mut out {
        if shout {
            *w = w.to_uppercase();
        } else if capital {
            *w = capitalised(w);
        }
    }
    out
}
pub fn capitalised(w: &str) -> String {
    let mut c = w.chars();
    c.next()
        .map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
}
fn slip(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (x, y) = (&a[same..], &b[same..]);
    if x.is_empty() && y.is_empty() {
        return false; // no slip at all, so it is among the others
    }
    match a.len() as i32 - b.len() as i32 {
        0 => x[1..] == y[1..] || x.len() > 1 && x[0] == y[1] && x[1] == y[0] && x[2..] == y[2..],
        1 => x[1..] == *y,
        -1 => *x == y[1..],
        _ => false,
    }
}

const POINTS: usize = 28;
type Point = (f32, f32);
fn far(a: Point, b: Point) -> f32 {
    (a.0 - b.0).hypot(a.1 - b.1)
}
fn length(p: &[Point]) -> f32 {
    p.windows(2).map(|w| far(w[0], w[1])).sum()
}
/// The same line as this many points, equally far apart.
fn evenly(p: &[Point], out: &mut [Point; POINTS]) {
    let step = length(p) / (POINTS - 1) as f32;
    let (mut at, mut i, mut left) = (p[0], 1, step);
    out[0] = p[0];
    for o in out.iter_mut().skip(1) {
        while i < p.len() {
            let d = far(at, p[i]);
            if d >= left && d > 0.0 {
                at = (
                    at.0 + (p[i].0 - at.0) * left / d,
                    at.1 + (p[i].1 - at.1) * left / d,
                );
                left = step;
                break;
            }
            left -= d;
            at = p[i];
            i += 1;
        }
        *o = at;
    }
}

/// The words a finger may have drawn, the likeliest first. `path` and `keys`, where each letter's key has its middle,
/// are in widths of a key.
pub fn drawn(
    words: &Words,
    learned: &Learned,
    path: &[Point],
    keys: &dyn Fn(char) -> Option<Point>,
    n: usize,
) -> Vec<String> {
    let (Some(&start), Some(&end)) = (path.first(), path.last()) else {
        return vec![];
    };
    let long = length(path);
    let (mut mine, mut its) = ([(0.0, 0.0); POINTS], [(0.0, 0.0); POINTS]);
    evenly(path, &mut mine);
    let mut best: Vec<(f32, String)> = vec![];
    let mut line: Vec<Point> = vec![];
    let mut weigh = |w: &str, rank: u32| {
        line.clear();
        for c in w.chars().filter_map(base) {
            let Some(p) = keys(c) else { return };
            if line.last() != Some(&p) {
                line.push(p);
            }
        }
        if line.len() < 2 || far(line[line.len() - 1], end) > 1.3 {
            return;
        }
        let l = length(&line);
        if (l - long).abs() > 1.5 + 0.35 * l {
            return;
        }
        evenly(&line, &mut its);
        let all: f32 = mine.iter().zip(&its).map(|(a, b)| far(*a, *b)).sum();
        // Where it starts and ends is aimed at more carefully than what is between.
        let ends = far(start, line[0]) + far(end, line[line.len() - 1]);
        let cost = all / POINTS as f32 + 0.15 * ends + 0.035 * (1.0 + rank as f32).ln();
        best.push((cost, w.to_owned()));
    };
    for c in 'a'..='z' {
        if keys(c).is_some_and(|p| far(p, start) < 1.3) {
            for i in words.range(&c.to_string()) {
                if words.all[i].1 > 1 {
                    let w = words.word(i);
                    weigh(w, learned.rank(w, Some(words.all[i].2)).unwrap_or(PLAIN));
                }
            }
            for w in learned.all.keys().filter(|w| bases(w).starts_with(c)) {
                if let Some(r) = learned.rank(w, None) {
                    weigh(w, r);
                }
            }
        }
    }
    best.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<String> = vec![];
    for (_, w) in best {
        if out.len() < n && !out.contains(&w) {
            out.push(w);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(c: char) -> Option<Point> {
        ["qwertyuiop", "asdfghjkl", "zxcvbnm"]
            .iter()
            .enumerate()
            .find_map(|(row, l)| {
                let shift = [0.5, 1.0, 2.0][row];
                Some((l.find(c)? as f32 + shift, row as f32 * 1.6 + 0.8))
            })
    }

    #[test]
    fn words_that_start_like_it() {
        let (w, mut l) = (Words::load(""), Learned::default());
        let like = |l: &Learned, t| like(&w, l, t, 3);
        assert_eq!(like(&l, "th")[0], "the");
        assert_eq!(like(&l, "Th")[0], "The");
        assert_eq!(like(&l, "THA")[0], "THAT");
        assert!(like(&l, "dont").contains(&"don't".to_owned()));
        assert!(like(&l, "becuase").contains(&"because".to_owned()));
        assert!(like(&l, "monda").contains(&"Monday".to_owned()));
        assert!(like(&l, "").is_empty() && like(&l, "xqzz").is_empty());
        // Learned the second time, and then it moves up.
        l.add("Thorsten");
        assert!(!like(&l, "thor").contains(&"Thorsten".to_owned()));
        l.add("Thorsten");
        assert_eq!(like(&l, "thor")[0], "Thorsten");
    }

    #[test]
    fn a_dictionary_with_endings_and_accents() {
        let d = std::env::temp_dir().join(format!("pshell-dic-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("pt_PT.aff"),
            "SET UTF-8\nSFX S Y 2\nSFX S 0 s [^m]\nSFX S m ns m\n",
        )
        .unwrap();
        std::fs::write(d.join("pt_PT.dic"), "3\nmaçã/S\nhomem/S\nnão\n").unwrap();
        let dir = [d.to_str().unwrap()];
        let f = spelling("pt_BR.UTF-8", &dir).unwrap();
        assert!(spelling("de_DE", &dir).is_none());
        let mut all = read(&f);
        all.sort();
        assert_eq!(all, ["homem", "homens", "maçã", "maçãs", "não"]);
        let w = Words::build(all.into_iter().map(|w| (w, PLAIN)));
        assert_eq!(like(&w, &Learned::default(), "mac", 3), ["maçã", "maçãs"]);
        std::fs::remove_dir_all(d).unwrap();
    }

    /// Drawn by a hand that isn't exact, most words are the first choice, and nearly all among three.
    #[test]
    fn words_are_drawn() {
        let (w, l) = (Words::load(""), Learned::default());
        let mut seed = 7u32;
        let mut wobble = move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            ((seed >> 16) as f32 / 65535.0 - 0.5) * 0.7
        };
        let (mut first, mut three, mut all) = (0, 0, 0);
        for word in ENGLISH.lines().take(700).filter(|w| w.len() > 3) {
            let mut path: Vec<Point> = vec![];
            for c in word.chars().filter_map(base) {
                let (x, y) = at(c).unwrap();
                let to = (x + wobble(), y + wobble());
                // Fingers cut corners.
                if let Some(&from) = path.last() {
                    for i in 1..6 {
                        let k = i as f32 / 6.0;
                        path.push((from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k));
                    }
                }
                path.push(to);
            }
            let got = drawn(&w, &l, &path, &at, 3);
            let same = |g: &String| bases(g) == bases(word);
            all += 1;
            first += got.first().is_some_and(same) as i32;
            three += got.iter().any(same) as i32;
        }
        eprintln!("{first} and {three} of {all}");
        assert!(
            first * 100 > all * 85 && three * 100 > all * 95,
            "{first} {three} {all}"
        );
    }
}
