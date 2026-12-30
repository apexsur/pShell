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

/// A text of the shell, in the language of the shell. What is [`mine`] stays, without its mark.
pub fn say(text: &str) -> String {
	drawn(text).unwrap_or_else(|| text.to_owned())
}
/// A text of the shell with something in its gap that somebody wrote: `with("You: {}", "Today")`.
pub fn with(text: &str, own: &str) -> String {
	mine(say(text).replacen("{}", own, 1))
}
/// The same for what is drawn: only if there is something to change.
pub fn drawn(text: &str) -> Option<String> {
	if let Some(own) = text.strip_prefix(MINE) {
		return Some(own.into());
	}
	NOW.with_borrow_mut(|now| now.as_mut().and_then(|n| n.look(text)))
}
/// What somebody wrote, or called something. It is never translated. Not for the text of a field: that isn't translated
/// anyway, and the mark would become a part of what is being written.
pub fn mine(text: impl AsRef<str>) -> String {
	format!("{MINE}{}", text.as_ref())
}
/// A text that marks got into, without them.
pub fn unmarked(text: &str) -> String {
	text.replace(MINE, "")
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
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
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

	/// `tools/texts.py` lists what a language lacks, but it didn't see those that begin small or with a number.
	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn nothing_that_is_shown_stays_english() {
		let mut left = vec![];
		for (id, _, _, text) in ALL {
			let mut t = Tongue::read(id, text);
			let all = SHOWN.lines().chain(ABOUT.lines()).chain(WRONG.lines());
			for l in all.filter(|l| t.look(l).is_none()) {
				left.push(format!("{id}: {l}"));
			}
		}
		assert!(left.is_empty(), "{}", left.join("\n"));
	}
	/// What Settings knows about the device.
	const ABOUT: &str = "\
Virtual machine
Hardware
Software
Device
64 GB, 12 GB free
85%, charging
85%, discharging
85%, not charging
100%, full
2 d 3 h 4 min
2 d 4 min
3 h 4 min
4 min
Charge
Health
92% of original capacity
Capacity
Charge cycles
Voltage
Type
Wi-Fi MAC address
MAC address
IP addresses
Model
Running for
Cores
Architecture
Graphics driver
Mobile
Modem
Modem firmware";
	/// What people read when something doesn't work.
	const WRONG: &str = "\
Music can't go inside itself
a.txt doesn't fit
a.txt couldn't be moved
a.txt couldn't be copied
a.txt was copied, but the original couldn't be removed
Paired, but this device has nothing to use it with
You may not change Bluetooth devices
This camera needs GStreamer: gst-launch-1.0
The camera doesn't start
The camera doesn't start: No such file (os error 2)
The camera sends no pictures
The camera stopped
The camera stopped: No such file (os error 2)
This camera needs PipeWire's plugin for GStreamer
PipeWire's plugin for GStreamer
GStreamer's base plugins
Its pictures can't be read
Cameras only work on Linux
Your account isn't in the group video
The camera doesn't open
No memory for the camera
The camera doesn't stop
Lift your finger and try again
The reader was disconnected
The reader has no room left
That finger is already added
The reader doesn't answer
The font couldn't be set: No such file (os error 2)
You may not change networks
It isn't saved any more
You may not read this password
Its password couldn't be read
There is no password saved for it
The login service failed: Couldn't log in
No login service: No such file (os error 2)
Couldn't log in
Passwords can't be checked here: unix_chkpwd, a part of PAM, is missing
Your account has no password. The command passwd sets one
The picture can't be removed
This needs sudo or doas
Start the login name with a letter; use small letters, digits, - and _
Use a password of at least 4 characters
That user can't be removed here";
	/// As they are on the screen, with something in the gaps.
	const SHOWN: &str = "\
Once, in 22 min
Every day, in 3 h
Weekends, in 7 h 20 min
Mon, Tue, in 2 d
Off
10 min before
1 hour before
1 day before
10:00 · every day
10:00 · every week
10:00 · every month
10:00 · every year
1 view
950 views
20 thousand views
1.2 million views
12 million views
1.2 billion views
firefox was told to end
firefox can't be ended
30 seconds
2 minutes
15 minutes
1 second
1 min
2 min 30 s
24-hour clock
5G or LTE beside it, without Wi-Fi
4 to 16 digits
New PIN, 4 to 16 digits
1 app
1 notification
3 notifications
Desktop 2
Desktop 2 · 3
3 in this file.
3 in this file, 2 of them new.
Playing Recording 1
The answer about the weather makes no sense
Direct YouTube
Source: Direct YouTube
Flick finds videos on YouTube through an Invidious or Piped server, without an account. Enter the API address of one you trust, or several with spaces between them: when one fails, the next is asked. Or use Direct YouTube with yt-dlp. Direct mode sends your requests to YouTube.
Headphones can show up twice, and the one with LE in its name plays no sound. Set them to pairing mode and choose “Buds”.
Waydroid needs the binder driver, which has to be part of the kernel
Waydroid needs its Android system
Run this once in the terminal. It downloads about 1 GB: sudo waydroid init
Sound is not running
Waydroid needs PulseAudio, or PipeWire with its PulseAudio part (pipewire-pulse)
You · Tap to choose a picture
Forgetting Library
There is no reader. You can use a PIN.
Account · Users and lock screen
Stones
Gallons, US
Quarts, US
Pints, US
Cups, US
Fluid ounces, US
Tablespoons, US
Teaspoons, US
Bytes
Kilobytes
Megabytes
Gigabytes
Terabytes
Kibibytes
Mebibytes
Gibibytes
Megabits
Kilojoules
Joules
Kilocalories
Kilowatt-hours
Hectopascals
Bars
Pounds on a square inch
Atmospheres
Millimetres of mercury
curl is needed to reach the server.
yt-dlp could not reach YouTube or read this video. Check the connection and yt-dlp version.
yt-dlp did not return valid video data.
doas doesn't let this account do that";
}
