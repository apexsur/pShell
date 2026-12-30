// SPDX-License-Identifier: AGPL-3.0-or-later
//! One of the built-in apps in somebody's hand, without a screen: they tap on what is written there, type into a field
//! with this hint, and read the page. Where things are and how they look is for the tests of the launcher.

use super::super::storage::HOME;
use super::super::*;
use crate::config::Config;
use crate::launcher::{Change, System};
use crate::services::alarms::Alarms;
use crate::tongue;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

pub struct Held {
	app: Box<dyn App>,
	id: &'static str,
	pub cfg: Config,
	pub line: Line,
	pub alarms: Alarms,
	pub sys: System,
	pub apps: Vec<crate::apps::App>,
	/// As on a tablet, or a phone on its side.
	pub wide: bool,
	signs: HashMap<String, Pic>,
	send: Sender<(&'static str, Done)>,
	done: Receiver<(&'static str, Done)>,
	busy: usize,
	/// What it wanted from the shell since `asked` last told.
	wants: Vec<String>,
	/// The field that has the keyboard.
	pub focus: Option<u16>,
	/// Where its files are. It goes with it.
	pub dir: PathBuf,
}

impl Drop for Held {
	fn drop(&mut self) {
		if std::thread::panicking() {
			eprintln!("What {} showed:", self.id);
			self.page().iter().for_each(|l| eprintln!("\t{l}"));
		}
		HOME.set(None);
		let _ = std::fs::remove_dir_all(&self.dir);
	}
}

/// A folder that nobody else has, for as long as the tests run.
pub fn folder(name: &str) -> PathBuf {
	static NEXT: AtomicU32 = AtomicU32::new(0);
	let n = NEXT.fetch_add(1, Ordering::Relaxed);
	let d = std::env::temp_dir().join(format!("pshell-{name}-{}-{n}", std::process::id()));
	let _ = std::fs::remove_dir_all(&d);
	std::fs::create_dir_all(&d).unwrap();
	d
}

impl Held {
	/// The app as it is the first time.
	pub fn new(id: &str) -> Held {
		Held::with(id, |_| {})
	}
	/// The same, once this has put something into its folder.
	pub fn with(id: &str, before: impl FnOnce(&Path)) -> Held {
		let mut h = Held::closed(id, before);
		h.open("");
		h
	}
	/// One of the pages of Settings.
	pub fn settings(page: &str, before: impl FnOnce(&Path)) -> Held {
		let mut h = Held::closed("prefs", before);
		h.open(page);
		h
	}
	fn closed(id: &str, before: impl FnOnce(&Path)) -> Held {
		let dir = folder(id);
		before(&dir);
		let (id, app) = make(id).unwrap();
		let (send, done) = channel();
		Held {
			app,
			id,
			cfg: Config::load(&dir.join("settings.json")),
			line: Line::load(&dir),
			alarms: Alarms::load(&dir),
			sys: System::default(),
			apps: crate::apps::all(false),
			wide: false,
			signs: HashMap::new(),
			send,
			done,
			busy: 0,
			wants: vec![],
			focus: None,
			dir,
		}
	}
	/// The same with a home folder of its own, in which the usual folders have these names.
	pub fn at_home(id: &str, dirs: &str) -> Held {
		Held::with(id, |dir| {
			let home = dir.join("home");
			std::fs::create_dir_all(home.join(".config")).unwrap();
			std::fs::write(home.join(".config/user-dirs.dirs"), dirs).unwrap();
			HOME.set(Some(home));
		})
	}
	/// The shell ended, and starts again.
	pub fn again(&mut self) {
		self.app = make(&self.id[1..]).unwrap().1;
		self.cfg = Config::load(&self.dir.join("settings.json"));
		(self.line, self.alarms) = (Line::load(&self.dir), Alarms::load(&self.dir));
		self.open("");
	}

	fn act<T>(&mut self, f: impl FnOnce(&mut dyn App, &mut Cx) -> T) -> T {
		let size = if self.wide {
			(1200.0, 800.0)
		} else {
			(400.0, 800.0)
		};
		let mut cx = Cx {
			kit: pshell_kit::app::Cx {
				cfg: &mut self.cfg,
				wide: self.wide,
				size,
				k: 1.0,
				out: vec![],
				jobs: &self.send,
				id: self.id,
				started: 0,
			},
			line: &mut self.line,
			alarms: &mut self.alarms,
			sys: &self.sys,
			apps: &self.apps,
			signs: &self.signs,
		};
		let r = f(self.app.as_mut(), &mut cx);
		self.busy += cx.kit.started;
		let todo = cx.kit.out;
		let orders = self.line.todo.drain(..).map(|o| format!("{o:?}"));
		self.wants.extend(orders);
		for o in todo {
			self.wants.push(match o {
				Out::Close => "close".into(),
				Out::Save(k) => {
					let keys: Vec<_> = k.iter().map(|k| k.as_ref()).collect();
					self.cfg.save(&keys).unwrap();
					format!("save {}", k.join(" "))
				}
				Out::Host(c) => format!("{:?}", c.downcast::<Change>().unwrap()),
				Out::Go(app, what) => format!("go {app} {what}").trim_end().into(),
				Out::Open(p) => format!("open {}", p.display()),
				Out::Note { title, body } => format!("note {title}: {body}"),
				Out::Run(a) => format!("run {}", a.join(" ")),
				Out::Focus(f) => {
					self.focus = f;
					continue;
				}
				Out::Top | Out::Reload => continue,
			});
		}
		r
	}
	/// What the app shows now, as it is.
	pub fn view(&mut self) -> View {
		self.act(|a, cx| a.view(cx))
	}
	/// Everything there is to read, line by line. While something is asked, only that.
	///
	/// A switch says `[on]` or `[off]`, buttons are `<Save>`, and what was chosen of several has a star.
	pub fn page(&mut self) -> Vec<String> {
		let mut v = self.view();
		tongue::view(&mut v);
		lines(&v)
	}
	/// The same on a device that speaks German. What somebody wrote themselves has to stay as it is.
	pub fn german(&mut self) -> Vec<String> {
		tongue::set("de");
		let page = self.page();
		tongue::set("");
		page
	}
	/// Whether one of the lines has this in it.
	pub fn says(&mut self, what: &str) -> bool {
		self.page().iter().any(|l| l.contains(what))
	}
	/// What it wanted from the shell since the last time, such as `go messages 555` or `save clock24`.
	pub fn asked(&mut self) -> Vec<String> {
		std::mem::take(&mut self.wants)
	}

	/// It comes to the front, perhaps with something to show.
	pub fn open(&mut self, what: &str) {
		self.act(|a, cx| a.opened(what, cx));
	}
	pub fn leave(&mut self) {
		self.act(|a, cx| a.left(cx));
	}
	/// Whatever has these words on it: a button, a row, a chip, or a sign by its name.
	pub fn tap(&mut self, words: &str) {
		let m = self.find(words);
		self.act(|a, cx| a.tap(m, cx));
	}
	/// A long press. True when it meant something.
	pub fn hold(&mut self, words: &str) -> bool {
		let m = self.find(words);
		self.act(|a, cx| a.hold(m, cx))
	}
	fn find(&mut self, words: &str) -> Msg {
		let v = self.view();
		let all = targets(&v);
		let is = |t: &&(String, Msg)| t.0 == words;
		let found = all.iter().find(is).map(|t| t.1);
		found.unwrap_or_else(|| {
			let there: Vec<_> = all.iter().map(|t| t.0.as_str()).collect();
			panic!("no {words:?} to tap on, only {there:?}")
		})
	}
	/// Whether there is something with these words to tap on.
	pub fn offers(&mut self, words: &str) -> bool {
		let v = self.view();
		targets(&v).iter().any(|t| t.0 == words)
	}
	/// Types this into the field with this hint, over what is there.
	pub fn write(&mut self, hint: &str, text: &str) {
		let f = self.field(hint);
		self.act(|a, cx| a.text(f, text.into(), cx));
	}
	/// Types this at the end of what is in the field, letter by letter, as the keyboard does.
	pub fn add(&mut self, hint: &str, text: &str) {
		for c in text.chars() {
			let v = self.view();
			let is = |i: &Item| match i {
				Item::Field { hint: h, text, .. } if tongue::bare(h) == hint => Some(text.clone()),
				_ => None,
			};
			let found = items(&v).iter().find_map(|i| is(i));
			let mut all =
				found.unwrap_or_else(|| panic!("the field {hint:?} is gone before {c:?}"));
			all.push(c);
			self.write(hint, &all);
		}
	}
	pub fn enter(&mut self, hint: &str) {
		let f = self.field(hint);
		self.act(|a, cx| a.enter(f, cx));
	}
	fn field(&mut self, hint: &str) -> u16 {
		let v = self.view();
		let is = |i: &Item| match i {
			Item::Field { id, hint: h, .. } if tongue::bare(h) == hint => Some(*id),
			_ => None,
		};
		let found = items(&v).iter().find_map(|i| is(i));
		found.unwrap_or_else(|| panic!("no field {hint:?}"))
	}
	/// Moves a slider, and lets go of it.
	pub fn slide(&mut self, title: &str, to: f32) {
		let v = self.view();
		let is = |i: &Item| match i {
			Item::Slide { title: t, msg, .. } if tongue::bare(t) == title => Some(*msg),
			_ => None,
		};
		let found = items(&v).iter().find_map(|i| is(i));
		let m = found.unwrap_or_else(|| panic!("no slider {title:?}"));
		self.act(|a, cx| a.slide(m, to, false, cx));
		self.act(|a, cx| a.slide(m, to, true, cx));
	}
	/// False when there was nothing to go back to, so that the app closes.
	pub fn back(&mut self) -> bool {
		self.act(|a, cx| a.back(cx))
	}
	pub fn swipe(&mut self, by: i32) {
		self.act(|a, cx| a.swipe(by, cx));
	}
	/// After how many seconds it wants to `beat`.
	pub fn every(&self) -> Option<f64> {
		self.app.every()
	}
	/// Somebody looks at the page from its top to its end.
	pub fn look(&mut self) {
		let all = self.view().body.len();
		self.act(|a, cx| a.seen(0..all, cx));
	}
	/// Which of the rows and cells have a small picture.
	pub fn small(&mut self) -> Vec<bool> {
		let v = self.view();
		let of = |i: &&Item| match i {
			Item::Row(r) => vec![r.pic.is_some()],
			Item::Cells { list, .. } => list.iter().map(|c| c.pic.is_some()).collect(),
			_ => vec![],
		};
		items(&v).iter().flat_map(of).collect()
	}
	pub fn beat(&mut self) {
		self.act(|a, cx| a.beat(cx));
	}
	/// Another program changed something in the usual folders.
	pub fn files_changed(&mut self) {
		self.act(|a, cx| a.files_changed(cx));
	}
	/// Until everything that it does on threads is done.
	pub fn wait(&mut self) {
		while self.busy > 0 {
			self.wait_for_one();
		}
	}
	/// Until the first of what it does on threads is done.
	pub fn wait_for_one(&mut self) {
		let r = self.done.recv_timeout(Duration::from_secs(60));
		let (_, r) = r.expect("its thread to end");
		self.busy -= 1;
		assert!(!r.is::<()>(), "its thread failed");
		self.act(|a, cx| a.done(r, cx));
	}
	/// Something that it does on a thread came to this, whatever the device it runs on would say.
	pub fn told(&mut self, r: impl std::any::Any + Send) {
		self.act(|a, cx| a.done(Box::new(r), cx));
	}
	/// Whether it still does something on a thread.
	pub fn busy(&self) -> bool {
		self.busy > 0
	}
}

/// What can be seen: all of the page, or what lies over it.
fn items(v: &View) -> Vec<&Item> {
	match &v.dialog {
		Some(d) => d.body.iter().collect(),
		None => v.side.iter().chain(&v.body).collect(),
	}
}
/// What can be tapped, by its words. What has none, such as a photo, is called `picture 1`, `picture 2` and so on.
fn targets(v: &View) -> Vec<(String, Msg)> {
	let mut out: Vec<(String, Msg)> = vec![];
	let mut bare = 0;
	for i in items(v) {
		match i {
			Item::Row(r) => {
				if let End::Buttons(all) = &r.end {
					let of =
						|b: &(&str, Msg)| (format!("{} of {}", b.0, tongue::bare(&r.title)), b.1);
					out.extend(all.iter().map(of));
				}
				out.extend(r.msg.map(|m| (r.title.clone(), m)));
			}
			Item::Chips { list, .. } => out.extend(list.iter().map(|c| (c.0.clone(), c.2))),
			Item::Buttons(all) => out.extend(all.iter().map(|b| (b.0.clone(), b.2))),
			Item::Cells { list, .. } => {
				for c in list {
					let words = [c.text.as_str(), &c.label, c.glyph];
					let words = words.into_iter().find(|w| !w.is_empty());
					let words = words.map(str::to_owned).unwrap_or_else(|| {
						bare += 1;
						format!("picture {bare}")
					});
					out.extend(c.msg.map(|m| (words, m)));
				}
			}
			_ => {}
		}
	}
	if v.dialog.is_none() {
		out.extend(v.actions.iter().map(|a| (a.0.to_owned(), a.1)));
		out.extend(v.fab.iter().map(|f| (f.0.to_owned(), f.1)));
		out.extend(v.foot.iter().map(|f| (f.0.clone(), f.2)));
	}
	for (words, _) in &mut out {
		*words = tongue::bare(words).into();
	}
	out
}
fn lines(v: &View) -> Vec<String> {
	let mut out = vec![];
	match &v.dialog {
		Some(d) => out.push(d.title.clone()),
		None => out.push(v.title.clone()),
	}
	let button = |l: &(String, Look, Msg)| format!("<{}>", l.0);
	for i in items(v) {
		match i {
			Item::Head(t) => out.push(format!("# {t}")),
			Item::Text { text, .. } => out.push(text.clone()),
			Item::Row(r) => {
				let mut l = r.title.clone();
				if !r.sub.is_empty() {
					l += &format!(" - {}", r.sub);
				}
				match &r.end {
					End::Switch(on) => l += if *on { " [on]" } else { " [off]" },
					End::Check(on) => l += if *on { " [x]" } else { " [ ]" },
					End::Text(t) => l += &format!(" ({t})"),
					_ => {}
				}
				out.push(if r.on { format!("*{l}") } else { l });
			}
			Item::Slide { title, shown, .. } => out.push(format!("{title}: {shown}")),
			Item::Chips { title, list } => {
				let one =
					|c: &(String, bool, Msg)| format!("{}{}", if c.1 { "*" } else { "" }, c.0);
				let all: Vec<_> = list.iter().map(one).collect();
				out.push(format!("{title}: {}", all.join(", ")));
			}
			Item::Field { hint, text, .. } => out.push(format!("{hint}: {text}")),
			Item::Cells { list, .. } => {
				for c in list {
					let mark = if c.on { "*" } else { "" };
					let l = format!("{mark}{} {}", c.text, c.label);
					out.push(l.trim().into());
				}
			}
			Item::Buttons(all) => out.push(all.iter().map(button).collect::<Vec<_>>().join(" ")),
			Item::Meter(f) => out.push(format!("{:.0}%", f * 100.0)),
			Item::Bubble { text, mine, foot } => {
				let who = if *mine { "me" } else { "they" };
				out.push(format!("{who}: {text} ({foot})"));
			}
			Item::Hero { top, name, sub } => {
				let all = [top, name, sub].into_iter().filter(|t| !t.is_empty());
				out.push(all.cloned().collect::<Vec<_>>().join(" | "));
			}
			Item::Tiles(all) => {
				out.extend(all.iter().map(|t| format!("{}: {}", t.title, t.value)));
			}
			Item::Gap(_) | Item::Art { .. } => {}
		}
	}
	if v.dialog.is_none() {
		out.extend(v.empty.iter().map(|e| e.1.clone()));
		out.extend(v.foot.iter().map(button));
		out.push(v.said.clone());
	}
	out.retain(|l| !l.is_empty());
	out
}
