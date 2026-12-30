// SPDX-License-Identifier: AGPL-3.0-or-later
//! What people wrote themselves is never translated, whoever tells them about it.
use super::*;
use crate::services::alarms::{Alarm, Alarms};
use crate::services::line::{Heard, Line, State, now};
use crate::tongue;

/// A phone that speaks German, with this in the files of its apps.
fn german(name: &str, files: &[(&str, serde_json::Value)]) -> (Hand, std::path::PathBuf) {
	let d = std::env::temp_dir().join(format!("pshell-{name}-{}", std::process::id()));
	let _ = std::fs::remove_dir_all(&d);
	std::fs::create_dir_all(d.join("apps")).unwrap();
	for (f, v) in files {
		std::fs::write(d.join(format!("apps/{f}.json")), v.to_string()).unwrap();
	}
	let mut a = launcher(412, 869, 0, &[]);
	a.l.cfg.file = d.join("settings.json");
	a.l.cfg.all.insert("language".into(), "de".into());
	a.l.line = Line::load(&d);
	a.l.alarms = Alarms::load(&d);
	a.l.reload();
	(a, d)
}
/// The title and the text of the newest notification.
fn told(a: &Hand) -> (&str, &str) {
	let n = &a.l.shade.notes[0];
	(&n.title, &n.body)
}

#[test]
fn a_text_message_arrives_as_it_was_written() {
	let (mut a, d) = german("sms", &[]);
	a.l.line.keep_contact(0, "Settings", "111 1111");
	let sms = |number: &str, text: &str| Heard::Sms {
		number: number.into(),
		text: text.into(),
		at: now(),
	};
	a.l.hear(sms("1111111", "Today"));
	assert_eq!(told(&a), ("Settings", "Today"));
	a.l.hear(sms("Monday", "Delete Ana?"));
	assert_eq!(told(&a), ("Monday", "Delete Ana?"));
	// But not what the shell says itself.
	a.l.hear(sms("", "Hi"));
	assert_eq!(told(&a), ("Unbekannte Nummer", "Hi"));
	a.l.line.send("1111111", "Hi");
	let id = a.l.line.messages.last().unwrap().id;
	a.l.hear(Heard::Sent(id, false));
	assert_eq!(told(&a), ("Nachricht nicht gesendet", "Settings"));
	std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_missed_call_has_the_name_of_the_contact() {
	let (mut a, d) = german("missed", &[]);
	a.l.line.keep_contact(0, "Settings", "111 1111");
	a.l.hear(Heard::Modem(true));
	for (number, who) in [("1111111", "Settings"), ("", "Unbekannte Nummer")] {
		a.l.hear(Heard::Call {
			number: number.into(),
			incoming: true,
			state: State::Incoming,
		});
		// While something else is open, the name is in the status bar.
		a.l.show("notes", "");
		a.wait(1.0);
		a.l.activity();
		let bar = a.l.pop.doing.as_ref().unwrap().1.clone();
		assert_eq!(tongue::drawn(&bar).unwrap_or(bar), who);
		a.l.hear(Heard::State(State::Ended));
		assert_eq!(told(&a), ("Verpasster Anruf", who));
	}
	std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn reminders_say_what_was_written_down() {
	let one = |id, title: &str, date: &str| {
		serde_json::json!({
			"id": id, "title": title, "date": date, "time": "", "repeat": "", "remind": 0
		})
	};
	let (mut a, d) = german(
		"remind",
		&[
			("calendar", [one(1, "Monday", "2027-03-01")][..].into()),
			(
				"tasks",
				serde_json::json!([
					{"text": "Settings", "due": "2027-03-01"},
					{"text": "Music", "due": "2027-03-01"},
					{"text": "Weather", "due": "2027-03-02"},
				]),
			),
		],
	);
	let at = |h, m| {
		let day = chrono::NaiveDate::from_ymd_opt(2027, 3, 1).unwrap();
		day.and_hms_opt(h, m, 0).unwrap()
	};
	a.l.remind(at(8, 59));
	a.l.remind(at(8, 59));
	assert!(a.l.shade.notes.is_empty(), "too early");
	a.l.remind(at(9, 1));
	assert_eq!(told(&a), ("Monday", "Ganztägig"));
	assert_eq!(a.l.shade.notes.len(), 2);
	let n = &a.l.shade.notes[1];
	assert_eq!((&*n.title, &*n.body), ("Heute zu tun", "Settings, Music"));
	a.l.remind(at(9, 2));
	assert_eq!(a.l.shade.notes.len(), 2, "only once");
	std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_missed_alarm_has_its_own_name() {
	let (mut a, d) = german("bell", &[]);
	let one = Alarm {
		label: "Settings".into(),
		..Default::default()
	};
	a.l.alarms.keep(one, now());
	let at = a.l.alarms.all[0].next().unwrap();
	a.l.alarms_look(at + 86400);
	assert_eq!(told(&a), ("Verpasster Wecker", "0:00 · Settings"));
	std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_song_is_called_the_same_everywhere() {
	let (mut a, d) = german("song", &[]);
	a.l.set_media(Some(Media {
		title: "Today".into(),
		playing: true,
		..Default::default()
	}));
	let bar = a.l.pop.doing.as_ref().unwrap().1.clone();
	assert_eq!(tongue::drawn(&bar).unwrap_or(bar), "Today");
	std::fs::remove_dir_all(d).unwrap();
}
