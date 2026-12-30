// SPDX-License-Identifier: AGPL-3.0-or-later
//! The bundled apps and the installed `.desktop` entries.

pub mod remove;
pub mod terminal;
pub mod theming;
pub mod waydroid;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
	pub id: String,
	pub name: String,
	pub icon: String,
	pub glyph: String,
	/// The plate behind the glyph; none for apps that bring their own icon.
	pub color: Option<u32>,
	pub argv: Vec<String>,
	pub env: Vec<(&'static str, String)>,
	/// What it is for: its place in `SHELVES`.
	pub shelf: usize,
	/// The entry it comes from; empty for our own.
	pub file: PathBuf,
}

/// What else a search finds one of our own by, in small letters.
pub fn also(id: &str) -> &'static str {
	match id {
		"calculator" => "converter units currency",
		"clock" => "alarm timer stopwatch",
		_ => "",
	}
}

const BUNDLED: [(&str, &str, &str, u32); 19] = [
	("calendar", "Calendar", "event", 0x1a73e8),
	("calculator", "Calculator", "calculate", 0x3c7d3f),
	("camera", "Camera", "photo_camera", 0x455a64),
	("clock", "Clock", "schedule", 0x3f51b5),
	("contacts", "Contacts", "group", 0x00838f),
	("editor", "Editor", "edit", 0x546e7a),
	("files", "Files", "folder", 0x1a73e8),
	("gallery", "Gallery", "image", 0x0b57d0),
	("mines", "Mines", "grid_view", 0x455a64),
	("notes", "Notes", "notes", 0xe37400),
	("phone", "Phone", "call", 0x188038),
	("messages", "Messages", "chat", 0x1a73e8),
	("music", "Music", "music_note", 0xd81b60),
	("flick", "Flick", "video_library", 0xc4302b),
	("recorder", "Recorder", "mic", 0xc62828),
	("monitor", "Monitor", "speed", 0x00796b),
	("tasks", "Tasks", "check", 0x5e35b1),
	("weather", "Weather", "light_mode", 0x1e88e5),
	("settings", "Settings", "settings", 0x5f6368),
];

/// Our own apps in the language of the shell.
pub fn named(all: &mut [App]) {
	for a in all.iter_mut().filter(|a| a.argv.is_empty()) {
		if let Some(b) = BUNDLED.iter().find(|b| b.0 == a.id) {
			a.name = crate::tongue::say(b.1);
		}
	}
	all.sort_by_key(|a| a.name.to_lowercase());
}

/// The first match wins, so the most specific come first.
const GLYPHS: &[(&str, &str)] = &[
	("Telephony", "call"),
	("InstantMessaging", "chat"),
	("Chat", "chat"),
	("Email", "mail"),
	("WebBrowser", "language"),
	("TerminalEmulator", "terminal"),
	("FileManager", "folder"),
	("Calculator", "calculate"),
	("Clock", "schedule"),
	("TextEditor", "notes"),
	("Settings", "settings"),
	("Video", "movie"),
	("Photography", "photo_camera"),
	("Calendar", "event"),
	("Office", "draft"),
	("Development", "terminal"),
	("Accessibility", "person"),
	("Graphics", "image"),
	("Audio", "music_note"),
	("Music", "music_note"),
	("AudioVideo", "video_library"),
	("Network", "language"),
];

/// What the library sorts apps by.
pub const SHELVES: [&str; 8] = [
	"Tools",
	"Social",
	"Internet",
	"Music and video",
	"Pictures",
	"Office",
	"Games",
	"System",
];
/// The first of these that an app says it is.
const SORTS: &[(&str, usize)] = &[
	("Game", 6),
	("Telephony", 1),
	("InstantMessaging", 1),
	("Chat", 1),
	("Email", 1),
	("WebBrowser", 2),
	("TerminalEmulator", 7),
	("FileManager", 7),
	("Settings", 7),
	("Graphics", 4),
	("Photography", 4),
	("Audio", 3),
	("Video", 3),
	("AudioVideo", 3),
	("Music", 3),
	("Office", 5),
	("Calendar", 5),
	("TextEditor", 5),
	("Network", 2),
	("System", 7),
];
fn own_shelf(id: &str) -> usize {
	match id {
		"phone" | "messages" | "contacts" => 1,
		"music" | "flick" | "recorder" => 3,
		"camera" | "gallery" => 4,
		"calendar" | "notes" | "tasks" | "editor" => 5,
		"mines" => 6,
		"files" | "monitor" | "settings" => 7,
		_ => 0,
	}
}

/// A text as it was meant: every text in an entry can have these escapes. In a command they come before its own.
fn plain(s: &str) -> String {
	let (mut out, mut it) = (String::new(), s.chars());
	while let Some(c) = it.next() {
		if c != '\\' {
			out.push(c);
			continue;
		}
		match it.next() {
			Some('s') => out.push(' '),
			Some('n') => out.push('\n'),
			Some('t') => out.push('\t'),
			Some('r') => out.push('\r'),
			Some('\\') => out.push('\\'),
			// None of these. It may be meant for the command.
			c => out.extend(std::iter::once('\\').chain(c)),
		}
	}
	out
}
/// A part of a command without the codes for files. Nothing is left of one that is only a code.
fn bare(word: &str) -> Option<String> {
	let (mut out, mut it, mut code) = (String::new(), word.chars().peekable(), false);
	while let Some(c) = it.next() {
		match (c, it.peek()) {
			('%', Some('%')) => out.extend(it.next()),
			('%', Some(n)) if n.is_ascii_alphabetic() => (_, code) = (it.next(), true),
			_ => out.push(c),
		}
	}
	(!out.is_empty() || !code).then_some(out)
}

/// Splits a command the way the desktop entry rules say, without the codes for files (%U and the like).
fn command(s: &str) -> Option<Vec<String>> {
	let (mut out, mut word, mut any, mut quote) = (Vec::new(), String::new(), false, None);
	let mut it = s.chars();
	while let Some(c) = it.next() {
		match (c, quote) {
			('\\', None | Some('"')) => word.push(it.next()?),
			(c, Some(q)) if c == q => quote = None,
			('"' | '\'', None) => (quote, any) = (Some(c), true),
			(' ' | '\t', None) => {
				if any || !word.is_empty() {
					out.push(std::mem::take(&mut word));
				}
				any = false;
			}
			_ => word.push(c),
		}
	}
	if quote.is_some() {
		return None;
	}
	if any || !word.is_empty() {
		out.push(word);
	}
	Some(out.iter().filter_map(|a| bare(a)).collect())
}

fn in_path(program: &str) -> bool {
	if program.starts_with('/') {
		return Path::new(program).exists();
	}
	std::env::var_os("PATH")
		.is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

pub fn parse(id: &str, text: &str, lang: &str) -> Option<App> {
	let mut inside = false;
	let mut e = std::collections::HashMap::new();
	for l in text.lines().map(str::trim) {
		if l.starts_with('[') {
			inside = l == "[Desktop Entry]";
		} else if let (true, Some((k, v))) = (inside && !l.starts_with('#'), l.split_once('=')) {
			e.entry(k.trim()).or_insert(v.trim());
		}
	}
	let get = |k: &str| e.get(k).copied().unwrap_or("");
	let yes = |k: &str| get(k).eq_ignore_ascii_case("true");
	let has = |k: &str| {
		get(k)
			.split(';')
			.any(|d| d == "pShell" || d == "pShellMaterial")
	};
	if get("Type") != "Application" || yes("NoDisplay") || yes("Hidden") || yes("Terminal") {
		return None;
	}
	if (!get("OnlyShowIn").is_empty() && !has("OnlyShowIn"))
		|| has("NotShowIn")
		|| (!get("TryExec").is_empty() && !in_path(&plain(get("TryExec"))))
	{
		return None;
	}
	let short = lang.split('_').next().unwrap_or("");
	let name = [
		format!("Name[{lang}]"),
		format!("Name[{short}]"),
		"Name".into(),
	]
	.iter()
	.map(|k| get(k))
	.find(|n| !n.is_empty())?;
	let argv = command(&plain(get("Exec"))).filter(|a| !a.is_empty())?;
	let categories: HashSet<&str> = get("Categories").split(';').collect();
	let glyph = GLYPHS
		.iter()
		.find(|(c, _)| categories.contains(c))
		.map_or("apps", |g| g.1);
	Some(App {
		id: id.into(),
		name: plain(name),
		icon: plain(get("Icon")),
		glyph: glyph.into(),
		color: None,
		argv,
		env: vec![],
		shelf: (SORTS.iter())
			.find(|(c, _)| categories.contains(c))
			.map_or(0, |s| s.1),
		file: PathBuf::new(),
	})
}

fn files(dir: &Path, out: &mut Vec<PathBuf>, deep: u8) {
	let mut all: Vec<_> = std::fs::read_dir(dir)
		.into_iter()
		.flatten()
		.flatten()
		.map(|f| f.path())
		.collect();
	all.sort();
	for p in all {
		if p.is_dir() && deep > 0 {
			files(&p, out, deep - 1);
		} else if p.extension().is_some_and(|x| x == "desktop") {
			out.push(p);
		}
	}
}

/// The apps in the folders for them, the first folder first.
fn installed_in(roots: &[String], lang: &str, out: &mut Vec<App>) {
	// An entry hides the ones with its name further down, also when it isn't shown itself.
	let mut seen: HashSet<String> = out.iter().map(|a| a.id.clone()).collect();
	for r in roots {
		let mut found = Vec::new();
		files(&Path::new(r).join("applications"), &mut found, 3);
		for f in found {
			let id = f
				.file_stem()
				.unwrap_or_default()
				.to_string_lossy()
				.into_owned();
			if seen.insert(id.clone())
				&& let Some(mut a) = std::fs::read(&f)
					.ok()
					.and_then(|t| parse(&id, &String::from_utf8_lossy(&t), lang))
			{
				a.file = f;
				if terminal::id(&id) == terminal::ID {
					if out.iter().any(|a| a.id == terminal::ID) {
						continue; // it is there under its other name
					}
					a.id = terminal::ID.into();
					(a.name, a.icon, a.color) = ("Terminal".into(), String::new(), Some(0x37474f));
				}
				out.push(a);
			}
		}
	}
}

/// Every app, sorted by name.
pub fn all(installed: bool) -> Vec<App> {
	let mut out: Vec<App> = BUNDLED
		.iter()
		.map(|&(id, name, glyph, c)| App {
			id: id.into(),
			name: name.into(),
			glyph: glyph.into(),
			color: Some(c),
			shelf: own_shelf(id),
			..App::default()
		})
		.collect();
	if installed {
		let lang = match crate::tongue::chosen() {
			l if l.is_empty() => var("LC_MESSAGES", var("LANG", String::new())),
			l => l,
		};
		let lang = lang.split('.').next().unwrap_or("");
		installed_in(&roots(), lang, &mut out);
	}
	out.sort_by_key(|a| a.name.to_lowercase());
	out
}

fn var(k: &str, d: String) -> String {
	std::env::var(k).ok().filter(|v| !v.is_empty()).unwrap_or(d)
}
/// Where entries are, the first folder first.
fn roots() -> Vec<String> {
	let home = std::env::var("HOME").unwrap_or_default();
	let mut roots = vec![var("XDG_DATA_HOME", format!("{home}/.local/share"))];
	roots.extend(
		var("XDG_DATA_DIRS", "/usr/local/share:/usr/share".into())
			.split(':')
			.map(String::from),
	);
	roots.extend([
		format!("{home}/.local/share/flatpak/exports/share"),
		"/var/lib/flatpak/exports/share".into(),
	]);
	roots
}

/// When each folder of entries changed last. It costs a few looks at the file system and no reading.
pub type Stamp = Vec<(PathBuf, std::time::SystemTime)>;
pub fn stamp() -> Stamp {
	stamp_of(&roots())
}
fn stamp_of(roots: &[String]) -> Stamp {
	fn add(p: PathBuf, out: &mut Stamp, deep: u8) {
		// Follows links: Flatpak's entries are links into another folder.
		let Some(at) = std::fs::metadata(&p).ok().filter(|m| m.is_dir()) else {
			return;
		};
		if deep > 0 {
			for e in std::fs::read_dir(&p).into_iter().flatten().flatten() {
				if e.file_type().is_ok_and(|t| t.is_dir()) {
					add(e.path(), out, deep - 1);
				}
			}
		}
		out.extend(at.modified().ok().map(|t| (p, t)));
	}
	let mut out = vec![];
	for r in roots {
		add(Path::new(r).join("applications"), &mut out, 3);
	}
	out.sort();
	out.dedup();
	out
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn folders_tell_when_a_program_comes_or_goes() {
		let top = std::env::temp_dir().join(format!("pshell-stamp-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&top);
		let roots = [top.to_string_lossy().into_owned()];
		let none = stamp_of(&roots);
		assert!(none.is_empty());
		let dir = top.join("applications/sub");
		std::fs::create_dir_all(&dir).unwrap();
		let empty = stamp_of(&roots);
		assert_eq!(empty.len(), 2);
		assert_eq!(empty, stamp_of(&roots));
		let step = std::time::Duration::from_millis(20);
		std::thread::sleep(step);
		std::fs::write(dir.join("a.desktop"), "[Desktop Entry]").unwrap();
		let one = stamp_of(&roots);
		assert_ne!(one, empty);
		std::thread::sleep(step);
		std::fs::remove_file(dir.join("a.desktop")).unwrap();
		assert_ne!(stamp_of(&roots), one);
		let _ = std::fs::remove_dir_all(&top);
	}

	#[test]
	fn commands() {
		assert_eq!(
			command(r#"sh -c "a b" %U 50%% ''"#).unwrap(),
			["sh", "-c", "a b", "50%", ""]
		);
		assert_eq!(command(r#"x "open"#), None);
	}

	fn starts(exec: &str) -> Vec<String> {
		let e = format!("[Desktop Entry]\nType=Application\nName=X\nExec={exec}\n");
		parse("x", &e, "").unwrap().argv
	}
	/// As Wine writes them: every backslash of the path four times, and two before a space.
	#[test]
	fn a_windows_program_is_started_with_its_whole_path() {
		assert_eq!(
			starts(r#"env WINEPREFIX="/home/ann/.wine" wine C:\\\\Start\\ Menu\\\\Paint.lnk"#),
			[
				"env",
				"WINEPREFIX=/home/ann/.wine",
				"wine",
				r"C:\Start Menu\Paint.lnk"
			]
		);
		// And in quotes, where a dollar sign needs one too.
		assert_eq!(
			starts(r#"sh -c "echo \\$HOME \\"hi\\"""#),
			["sh", "-c", r#"echo $HOME "hi""#]
		);
		// Many write only one.
		assert_eq!(starts(r"my\ program"), ["my program"]);
	}
	/// There is no file yet when somebody only opens the app.
	#[test]
	fn codes_for_files_never_reach_the_program() {
		assert_eq!(
			starts("app --open=%u --new %F"),
			["app", "--open=", "--new"]
		);
		assert_eq!(starts(r#"app "%f" 100%% %%u"#), ["app", "100%", "%u"]);
	}
	#[test]
	fn a_name_can_have_escapes() {
		let e = r"[Desktop Entry]
Type=Application
Name=Tic\sTac \\o/
Exec=x";
		assert_eq!(parse("x", e, "").unwrap().name, r"Tic Tac \o/");
	}
	/// A comment in an old encoding, in a language that nobody here reads.
	#[test]
	fn an_entry_with_a_broken_letter_is_still_an_app() {
		let top = std::env::temp_dir().join(format!("pshell-entry-{}", std::process::id()));
		let dir = top.join("applications");
		std::fs::create_dir_all(&dir).unwrap();
		let text =
			b"[Desktop Entry]\nType=Application\nComment[de]=F\xfcr alle\nName=Old\nExec=old\n";
		std::fs::write(dir.join("old.desktop"), text).unwrap();
		let mut out = vec![];
		installed_in(&[top.to_string_lossy().into_owned()], "", &mut out);
		std::fs::remove_dir_all(&top).unwrap();
		assert_eq!(out.len(), 1);
		assert_eq!(out[0].name, "Old");
	}

	#[test]
	fn the_terminal_is_one_app_under_either_name() {
		let top = std::env::temp_dir().join(format!("pshell-apps-{}", std::process::id()));
		let _ = std::fs::remove_dir_all(&top);
		let roots = ["user", "system"].map(|r| top.join(r).to_string_lossy().into_owned());
		let put = |root: usize, name: &str, exec: &str| {
			let dir = Path::new(&roots[root]).join("applications");
			std::fs::create_dir_all(&dir).unwrap();
			let text =
				format!("[Desktop Entry]\nType=Application\nName=X\nTryExec={exec}\nExec={exec}");
			std::fs::write(dir.join(format!("{name}.desktop")), text).unwrap();
		};
		let found = || {
			let mut out = vec![];
			installed_in(&roots, "", &mut out);
			out.sort_by(|a: &App, b| a.id.cmp(&b.id));
			out.into_iter()
				.map(|a| format!("{} {} {}", a.id, a.name, a.argv[0]))
				.collect::<Vec<_>>()
		};
		put(1, "poopterm", "/bin/ls");
		put(1, "web", "/bin/ls");
		assert_eq!(found(), ["arara Terminal /bin/ls", "web X /bin/ls"]);
		put(1, "arara", "/bin/sh");
		assert_eq!(found(), ["arara Terminal /bin/sh", "web X /bin/ls"]);
		// What an old version left behind doesn't hide the new one.
		put(0, "poopterm", "/nonexistent");
		assert_eq!(found(), ["arara Terminal /bin/sh", "web X /bin/ls"]);
		let _ = std::fs::remove_dir_all(&top);
	}

	#[test]
	fn entries() {
		let e = "[Desktop Entry]\nType=Application\nName=Web\nName[pt]=Rede\nExec=web %u\nCategories=Network;WebBrowser;\n[Desktop Action new]\nName=No\nExec=no";
		let a = parse("web", e, "pt_PT").unwrap();
		assert_eq!(
			(a.name.as_str(), a.glyph.as_str(), a.argv.len()),
			("Rede", "language", 1)
		);
		for extra in [
			"NoDisplay=true",
			"Terminal=true",
			"OnlyShowIn=KDE;",
			"TryExec=/nope",
			"NotShowIn=pShell;",
			"NotShowIn=pShellMaterial;",
		] {
			assert_eq!(
				parse(
					"web",
					&e.replace("\n[Desktop Action", &format!("\n{extra}\n[Desktop Action")),
					""
				),
				None,
				"{extra}"
			);
		}
	}
}
