// SPDX-License-Identifier: AGPL-3.0-or-later
//! What people keep: notes, tasks, and alarms.

use super::super::agenda;
use super::held::Held;
use crate::services::line::now;
use chrono::TimeDelta;
use serde_json::{Value, json};
use std::path::Path;

/// An app with this in its file, `apps/NAME.json`.
fn clock(at: &str) {
	let at = chrono::NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M");
	super::super::agenda::NOW.set(Some(at.unwrap()));
}
fn kept(id: &str, all: Value) -> Held {
	let text = all.to_string();
	Held::with(id, |d| store(d, id, &text))
}
fn store(dir: &Path, id: &str, text: &str) {
	std::fs::create_dir_all(dir.join("apps")).unwrap();
	std::fs::write(dir.join(format!("apps/{id}.json")), text).unwrap();
}
fn stored(a: &Held, id: &str) -> Value {
	let text = std::fs::read_to_string(a.dir.join(format!("apps/{id}.json")));
	serde_json::from_str(&text.unwrap()).unwrap()
}
/// The texts in a file, in their order.
fn texts(a: &Held, id: &str) -> Vec<String> {
	let all = stored(a, id);
	let all = all.as_array().unwrap().iter();
	all.map(|v| v["text"].as_str().unwrap().into()).collect()
}

// --- notes --------------------------------------------------------------

const PAPER: &str = "Write something";

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_note_is_kept_while_it_is_written() {
	let mut a = Held::new("notes");
	assert_eq!(a.page(), ["Notes", "No notes yet"]);
	a.tap("add");
	assert_eq!(a.focus, Some(1));
	a.add(PAPER, "Milk\nand eggs");
	assert_eq!(a.page(), [format!("{PAPER}: Milk\nand eggs")]);
	assert!(
		!a.dir.join("apps/notes.json").exists(),
		"not for each letter"
	);
	a.beat();
	assert_eq!(texts(&a, "notes"), ["Milk\nand eggs"]);
	a.add(PAPER, "!");
	a.leave();
	assert_eq!(texts(&a, "notes"), ["Milk\nand eggs!"]);
	assert!(a.back());
	assert_eq!(a.page(), ["Notes", "Milk\nand eggs!"]);
	assert!(!a.back());
	a.again();
	assert_eq!(a.page(), ["Notes", "Milk\nand eggs!"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn an_empty_note_is_no_note() {
	let mut a = kept(
		"notes",
		json!([{"text": "One"}, {"text": " \n"}, {"at": 5}]),
	);
	assert_eq!(a.page(), ["Notes", "One"]);
	a.tap("add");
	a.write(PAPER, "  ");
	a.back();
	assert_eq!(a.page(), ["Notes", "One"]);
	// One that is emptied goes too.
	a.tap("One");
	a.write(PAPER, "");
	a.back();
	assert_eq!(a.page(), ["Notes", "No notes yet"]);
	assert_eq!(texts(&a, "notes"), [""; 0]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_right_note_is_changed_and_deleted() {
	let mut a = kept(
		"notes",
		json!([{"text": "One"}, {"text": "Two"}, {"text": "Three"}]),
	);
	a.tap("Two");
	a.add(PAPER, "!");
	a.back();
	assert_eq!(texts(&a, "notes"), ["One", "Two!", "Three"]);
	a.tap("One");
	a.tap("delete");
	assert_eq!(a.page(), ["Notes", "Two!", "Three"]);
	a.tap("add");
	a.write(PAPER, "New");
	a.back();
	assert_eq!(texts(&a, "notes"), ["New", "Two!", "Three"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_widget_opens_the_first_note_or_begins_one() {
	let mut a = kept("notes", json!([{"text": "One"}, {"text": "Two"}]));
	a.tap("Two");
	a.open("first");
	assert_eq!(a.page(), [format!("{PAPER}: One")]);
	let mut a = Held::new("notes");
	a.open("first");
	assert_eq!(a.page(), [format!("{PAPER}: ")]);
	assert_eq!(a.focus, Some(1));
	a.open("first");
	a.back();
	assert_eq!(a.page(), ["Notes", "No notes yet"], "not one for each time");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_file_that_makes_no_sense_is_left_alone() {
	for (id, says) in [
		(
			"notes",
			"The notes file can't be read. It was left as it is.",
		),
		(
			"tasks",
			"The file with the tasks can't be read. It was left as it is.",
		),
	] {
		let mut a = Held::with(id, |d| store(d, id, "[{\"text\": \"half"));
		assert!(a.says(says));
		assert!(!a.offers("add"));
		a.open("first");
		a.beat();
		a.leave();
		a.back();
		let text = std::fs::read_to_string(a.dir.join(format!("apps/{id}.json")));
		assert_eq!(text.unwrap(), "[{\"text\": \"half");
	}
}

/// A drive that went wrong, or a program that wrote another encoding.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn one_broken_letter_doesnt_cost_the_other_notes_and_tasks() {
	for (id, hint) in [("notes", PAPER), ("tasks", "Add a task")] {
		let all = json!([{"text": "Caf~"}, {"text": "Milk"}]).to_string();
		let mut a = Held::with(id, |d| {
			store(d, id, "");
			let bytes = all.bytes().map(|b| if b == b'~' { 0xe9 } else { b });
			let file = d.join(format!("apps/{id}.json"));
			std::fs::write(file, bytes.collect::<Vec<_>>()).unwrap();
		});
		if id == "notes" {
			a.tap("add");
		}
		a.write(hint, "Bread");
		a.enter(hint);
		a.leave();
		let mut left = texts(&a, id);
		left.sort();
		assert_eq!(left, ["Bread", "Caf\u{fffd}", "Milk"]);
	}
}

/// It is there, but the drive doesn't give it.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_file_that_cant_be_opened_is_not_an_empty_one() {
	for id in ["notes", "tasks"] {
		let file = format!("apps/{id}.json");
		let mut a = Held::with(id, |d| {
			std::fs::create_dir_all(d.join(&file)).unwrap();
		});
		assert!(a.says("can't be read. It was left as it is."));
		assert!(!a.offers("add"));
	}
}

// --- tasks --------------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_list_of_tasks_is_written_in_one_go() {
	let mut a = Held::new("tasks");
	assert_eq!(
		a.page()[1..],
		[
			"Add a task: ",
			": *All, Today, Important, Done",
			"Nothing to do"
		]
	);
	for t in ["Water the plants", " Call Ana ", "  "] {
		a.write("Add a task", t);
		a.enter("Add a task");
	}
	assert_eq!(a.page()[1], "Add a task: ");
	assert_eq!(a.page()[3..], ["Water the plants", "Call Ana"]);
	assert_eq!(texts(&a, "tasks"), ["Water the plants", "Call Ana"]);
	a.again();
	assert_eq!(a.page()[3..], ["Water the plants", "Call Ana"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn tasks_are_added_where_one_is() {
	let mut a = Held::new("tasks");
	let add = |a: &mut Held, on: &str, t: &str| {
		a.tap(on);
		a.write("Add a task", t);
		a.enter("Add a task");
	};
	add(&mut a, "Today", "now");
	assert_eq!(a.page()[3..], ["now - Today"]);
	add(&mut a, "Important", "that");
	assert_eq!(a.page()[3..], ["that"]);
	add(&mut a, "Done", "later");
	assert!(a.page()[2].contains("*All"), "it isn't done yet");
	assert_eq!(a.page()[3..], ["now - Today", "that", "later"]);
	let today = agenda::now().date().to_string();
	let want = json!([
		{"text": "now", "done": false, "star": false, "due": today},
		{"text": "that", "done": false, "star": true},
		{"text": "later", "done": false, "star": false},
	]);
	assert_eq!(stored(&a, "tasks"), want);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_task_is_ticked_off_and_comes_back() {
	let mut a = kept("tasks", json!([{"text": "One"}, {"text": "Two"}]));
	a.tap("check of One");
	assert_eq!(a.page()[3..], ["Two"]);
	assert_eq!(stored(&a, "tasks")[0]["done"], true);
	assert!(!a.offers("delete"));
	a.tap("Done");
	assert_eq!(a.page()[3..], ["One"]);
	a.tap("undo of One");
	assert_eq!(a.page()[3..], ["Nothing is done yet"]);
	a.tap("All");
	assert_eq!(a.page()[3..], ["One", "Two"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_task_gets_a_day_and_matters_more() {
	let mut a = kept("tasks", json!([{"text": "One"}, {"text": "Two"}]));
	a.tap("Two");
	assert!(a.says("What is to do: Two") && a.says("Day: *No day, Today"));
	a.tap("Tomorrow");
	a.tap("Important");
	assert!(a.says("*Tomorrow") && a.says("day [on]"));
	let day = agenda::now().date() + TimeDelta::days(1);
	assert!(a.says(&day.format("%A, %-d %B %Y").to_string()));
	a.write("What is to do", "Two\nand three");
	assert!(a.back());
	assert_eq!(
		a.page()[3..],
		["Two - Tomorrow", "One"],
		"a day comes first"
	);
	let two =
		json!({"text": "Two\nand three", "done": false, "star": true, "due": day.to_string()});
	assert_eq!(stored(&a, "tasks")[1], two);
	a.tap("Two");
	a.tap("No day");
	a.tap("Done");
	a.back();
	assert_eq!(a.page()[3..], ["One"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn tasks_go_for_good_only_when_sure() {
	let done = |t: &str| json!({"text": t, "done": true});
	let mut a = kept(
		"tasks",
		json!([done("One"), {"text": "Two"}, done("Three")]),
	);
	a.tap("Done");
	a.tap("delete");
	assert_eq!(
		a.page()[..2],
		["Remove what is done?", "2 tasks go for good."]
	);
	a.tap("Cancel");
	a.tap("delete");
	assert!(a.back());
	assert_eq!(a.page()[3..], ["Three", "One"]);
	a.tap("delete");
	a.tap("Remove");
	assert_eq!(texts(&a, "tasks"), ["Two"]);
	// One that is open can go too, and one that is emptied.
	a.tap("All");
	a.tap("Two");
	a.tap("delete");
	assert_eq!(texts(&a, "tasks"), [""; 0]);
	a.write("Add a task", "Four");
	a.enter("Add a task");
	a.tap("Four");
	a.write("What is to do", " ");
	a.back();
	assert_eq!(a.page()[3..], ["Nothing to do"]);
	assert_eq!(texts(&a, "tasks"), [""; 0]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_the_widget_ticked_off_stays_done() {
	for inside in [false, true] {
		let mut a = kept("tasks", json!([{"text": "One"}, {"text": "Two"}]));
		if inside {
			a.tap("Two");
		}
		a.leave();
		let left = super::super::tasks::left(&a.dir).unwrap();
		super::super::tasks::tick(&a.dir, &left[0]).unwrap();
		a.open("");
		if inside {
			assert!(a.says("What is to do: Two"), "it is still there");
			a.tap("Important");
			a.back();
		}
		assert_eq!(a.page()[3..], ["Two"], "inside: {inside}");
		assert_eq!(stored(&a, "tasks")[0]["done"], true, "inside: {inside}");
	}
}

// --- alarms -------------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn an_alarm_is_set_with_taps() {
	let mut a = Held::new("alarms");
	assert_eq!(a.page(), ["Alarms", "No alarms yet"]);
	a.tap("add");
	assert_eq!(a.page()[0], "New alarm");
	assert!(!a.offers("Delete"));
	a.slide("Hour", 1.0);
	a.slide("Minute", 1.0);
	assert!(a.says("23:59"));
	a.tap("+1 min");
	assert!(a.says("00:00"), "past midnight");
	a.tap("−1 h");
	a.tap("−1 min");
	assert!(a.says("22:59") && a.says("Hour: 22"));
	a.tap("Sat");
	a.tap("Sun");
	assert!(a.says("Repeat: Weekends: Mon, Tue, Wed, Thu, Fri, *Sat, *Sun"));
	a.write("Label", "Market");
	a.tap("Save");
	let l = a.page().pop().unwrap();
	assert!(l.starts_with("*22:59 - Market · Weekends, in "), "{l}");
	a.cfg.all.insert("clock24".into(), false.into());
	assert!(a.says("10:59 PM"));
	a.again();
	assert_eq!(a.alarms.all.len(), 1);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn an_alarm_is_switched_changed_and_deleted() {
	let mut a = Held::new("alarms");
	a.cfg.all.insert("clock24".into(), false.into());
	a.tap("add");
	a.slide("Hour", 0.0);
	a.slide("Minute", 0.0);
	a.tap("Save");
	assert!(a.page()[1].starts_with("*12:00 AM - Once, in "));
	a.tap("12:00 AM");
	assert_eq!(a.page()[1], "12:00 AM - Off");
	a.tap("edit of 12:00 AM");
	assert_eq!(a.page()[0], "Alarm");
	a.tap("+1 h");
	assert!(a.back());
	assert_eq!(a.page()[1], "12:00 AM - Off", "it wasn't saved");
	a.tap("edit of 12:00 AM");
	a.tap("+1 h");
	a.tap("Save");
	assert!(
		a.page()[1].starts_with("*1:00 AM - Once, in "),
		"and on again"
	);
	a.tap("edit of 1:00 AM");
	a.tap("Delete");
	assert!(a.says("No alarms yet"));
	a.asked();
	assert!(a.back());
	assert_eq!(a.asked(), ["go clock"]);
}

/// An alarm that rings now.
fn ringing(label: &str) -> Held {
	let mut a = Held::new("ring");
	let one = crate::services::alarms::Alarm {
		label: label.into(),
		..Default::default()
	};
	a.alarms.keep(one, now());
	a.alarms.ringing = Some((1, now()));
	a
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_ringing_alarm_is_stopped_or_comes_again() {
	let mut a = ringing("");
	assert_eq!(a.page()[1..], ["Alarm", "Snooze", "Stop"]);
	a.tap("Stop");
	assert_eq!(a.asked(), ["close"]);
	assert!(a.alarms.rings().is_none());
	a.leave();
	assert_eq!(a.alarms.all[0].again, None, "it was stopped");
	let mut a = ringing("Market");
	assert_eq!(a.page()[1], "Market");
	a.beat();
	assert_eq!(a.asked(), [""; 0]);
	a.tap("Snooze");
	let again = a.alarms.all[0].again.unwrap() - now();
	assert!((590..=600).contains(&again), "{again}");
	// Something else came in front.
	let mut a = ringing("");
	a.leave();
	assert!(a.alarms.all[0].again.is_some());
	a.beat();
	assert_eq!(a.asked(), ["close"], "it doesn't ring any more");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_people_call_their_things_is_never_translated() {
	let mut a = kept(
		"tasks",
		json!([{"text": "Monday", "due": agenda::now().date().to_string()}]),
	);
	assert_eq!(a.german()[3], "Monday - Heute");
	let mut a = kept("notes", json!([{"text": "Today"}]));
	assert_eq!(a.german()[1], "Today");
	let mut a = ringing("Settings");
	assert_eq!(a.german()[1], "Settings");
	let mut a = Held::new("alarms");
	a.tap("add");
	a.write("Label", "Settings");
	a.tap("Save");
	assert!(a.german()[1].contains(" - Settings · "), "{:?}", a.german());
	assert!(
		!a.page()[1].contains('\u{2063}'),
		"nor is there a mark in it"
	);
}

// --- what is kept without asking ----------------------------------------

/// Somebody writes, and then the battery is empty.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_is_written_is_kept_within_a_second() {
	for (id, hint) in [("notes", PAPER), ("tasks", "What is to do")] {
		let mut a = kept(id, json!([{"text": "Milk"}]));
		assert_eq!(a.every(), None, "{id}: there is nothing to do");
		a.tap("Milk");
		a.write(hint, "Milk and eggs");
		assert_eq!(texts(&a, id), ["Milk"], "{id}: not with every letter");
		assert!(a.every().is_some_and(|s| s > 0.0 && s <= 1.0), "{id}");
		a.beat();
		assert_eq!(texts(&a, id), ["Milk and eggs"]);
		assert_eq!(a.every(), None, "{id}: once is enough");
		// Or they go to another app at once.
		a.write(hint, "Bread");
		a.leave();
		assert_eq!(texts(&a, id), ["Bread"]);
	}
}

#[test]
fn the_widget_gets_the_first_note_with_something_in_it() {
	let first = super::super::notes::first;
	let a = Held::new("notes");
	assert_eq!(first(&a.dir), None);
	store(
		&a.dir,
		"notes",
		&json!([{"text": " \n"}, {"at": 5}, {"text": " Milk\n"}, {"text": "x"}]).to_string(),
	);
	assert_eq!(first(&a.dir).as_deref(), Some("Milk"));
	store(&a.dir, "notes", "[{");
	assert_eq!(first(&a.dir), None);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_weekend_is_the_next_one() {
	for (today, weekend) in [
		("2026-12-14", "2026-12-19"),
		("2026-12-18", "2026-12-19"),
		("2026-12-19", "2026-12-26"),
		("2026-12-20", "2026-12-26"),
	] {
		clock(&format!("{today} 10:00"));
		let mut a = kept("tasks", json!([{"text": "Paint the door"}]));
		a.tap("Paint the door");
		a.tap("Weekend");
		a.back();
		assert_eq!(stored(&a, "tasks")[0]["due"], weekend, "on {today}");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_star_comes_and_goes() {
	let mut a = kept("tasks", json!([{"text": "Milk", "star": false}]));
	for on in [true, false] {
		a.tap("Milk");
		a.tap("Important");
		a.back();
		assert_eq!(stored(&a, "tasks")[0]["star"], on);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_new_alarm_begins_at_the_next_full_hour() {
	for (now, first) in [
		("2026-12-15 06:40", "07:00"),
		("2026-12-15 22:00", "23:00"),
		("2026-12-15 23:05", "00:00"),
	] {
		clock(now);
		let mut a = Held::new("alarms");
		a.tap("add");
		assert_eq!(a.page()[1], first, "at {now}");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_day_of_an_alarm_comes_and_goes() {
	let mut a = Held::new("alarms");
	a.tap("add");
	let days = |a: &mut Held| {
		let page = a.page();
		let l = page
			.iter()
			.find(|l| l.contains("Mon, ") || l.contains("*Mon"));
		l.unwrap().matches('*').count()
	};
	assert_eq!(days(&mut a), 0);
	a.tap("Mon");
	a.tap("Fri");
	assert_eq!(days(&mut a), 2);
	a.tap("Mon");
	assert_eq!(days(&mut a), 1);
	assert!(a.says("*Fri"));
}
