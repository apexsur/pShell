// SPDX-License-Identifier: AGPL-3.0-or-later
//! Calendar, on a day that a test chose.

use super::super::agenda::NOW;
use super::held::Held;
use chrono::NaiveDateTime;
use serde_json::{Value, json};
use std::fs;

const TITLE: &str = "What is it?";

fn clock(at: &str) {
	NOW.set(Some(
		NaiveDateTime::parse_from_str(at, "%Y-%m-%d %H:%M").unwrap(),
	));
}
/// The calendar at this time, with these events.
fn calendar(at: &str, events: Value) -> Held {
	clock(at);
	let mut a = Held::with("calendar", |d| {
		fs::create_dir_all(d.join("apps")).unwrap();
		fs::write(d.join("apps/calendar.json"), events.to_string()).unwrap();
	});
	a.cfg.all.insert("clock24".into(), true.into());
	a
}
fn event(id: i64, title: &str, date: &str, time: &str, repeat: &str) -> Value {
	json!({"id": id, "title": title, "date": date, "time": time, "minutes": 60, "repeat": repeat, "remind": 10})
}
fn stored(a: &Held) -> Value {
	let text = fs::read_to_string(a.dir.join("apps/calendar.json")).unwrap();
	serde_json::from_str(&text).unwrap()
}
/// The day that was picked, and what is on it.
fn day(a: &mut Held) -> Vec<String> {
	let page = a.page();
	let from = page.iter().position(|l| l.starts_with("# ")).unwrap();
	page[from..].to_vec()
}
const NOTHING: &str = "Nothing planned. Tap + to add something.";

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn an_event_is_added_changed_and_deleted() {
	let mut a = calendar("2026-12-15 10:20", json!([]));
	assert_eq!(a.page()[0], "December 2026");
	assert_eq!(day(&mut a), ["# Tuesday, 15 December", NOTHING]);
	a.tap("add");
	assert_eq!(
		a.page(),
		[
			"New event",
			"What is it?: ",
			"Tue, 15 Dec 2026",
			"All day [off]",
			"11:00 - Steps of 15 minutes",
			"Repeat: *Never, Every day, Every week, Every month, Every year",
			"Remind me: No, At the time, *10 min before, 1 hour before, 1 day before",
		]
	);
	// Without a name there is nothing to keep.
	assert!(!a.offers("check") && !a.offers("delete"));
	a.write(TITLE, "  ");
	assert!(!a.offers("check"));
	a.write(TITLE, " Dentist ");
	a.tap("add of Tue, 15 Dec 2026");
	a.tap("remove of 11:00");
	a.tap("remove of 10:45");
	a.tap("Every week");
	a.tap("1 hour before");
	a.tap("check");
	assert_eq!(
		day(&mut a),
		["# Wednesday, 16 December", "Dentist - 10:30 · every week"]
	);
	let mut new = event(1, "Dentist", "2026-12-16", "10:30", "week");
	new["remind"] = 60.into();
	assert_eq!(stored(&a), json!([new]));

	a.again();
	a.tap("16");
	a.tap("Dentist");
	assert_eq!(a.page()[0], "Event");
	a.tap("All day");
	a.tap("Never");
	a.write(TITLE, "Dentist, second try");
	a.tap("check");
	assert_eq!(day(&mut a)[1..], ["Dentist, second try - All day"]);
	assert_eq!(stored(&a).as_array().unwrap().len(), 1);
	// Going back changes nothing.
	a.tap("Dentist, second try");
	a.write(TITLE, "x");
	assert!(a.back());
	assert_eq!(day(&mut a)[1..], ["Dentist, second try - All day"]);
	a.tap("Dentist, second try");
	a.tap("delete");
	assert_eq!(day(&mut a)[1..], [NOTHING]);
	assert_eq!(stored(&a), json!([]));
	assert!(!a.back());
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_new_event_begins_at_the_next_full_hour() {
	for (at, day, time) in [
		("2026-12-15 00:00", "Tue, 15 Dec 2026", "01:00"),
		("2026-12-15 22:59", "Tue, 15 Dec 2026", "23:00"),
		("2026-12-15 23:00", "Wed, 16 Dec 2026", "00:00"),
		("2026-12-31 23:59", "Fri, 1 Jan 2027", "00:00"),
	] {
		let mut a = calendar(at, json!([]));
		a.tap("add");
		let page = a.page();
		assert_eq!(page[2], day, "at {at}");
		assert_eq!(page[4], format!("{time} - Steps of 15 minutes"), "at {at}");
	}
	// On another day it stays on that day.
	let mut a = calendar("2026-12-15 23:30", json!([]));
	a.tap("18");
	a.tap("add");
	assert_eq!(a.page()[2], "Fri, 18 Dec 2026");
	assert_eq!(a.page()[4], "00:00 - Steps of 15 minutes");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn months_are_turned_and_today_is_found_again() {
	let mut a = calendar("2026-12-15 10:00", json!([]));
	assert!(!a.offers("event"));
	a.tap("arrow_forward");
	assert_eq!(a.page()[0], "January 2027");
	assert_eq!(day(&mut a)[0], "# Friday, 1 January");
	a.swipe(-1);
	// In this month, it is today that is picked.
	assert_eq!(day(&mut a)[0], "# Tuesday, 15 December");
	a.swipe(-1);
	assert_eq!(a.page()[0], "November 2026");
	a.tap("event");
	assert_eq!(day(&mut a)[0], "# Tuesday, 15 December");
	assert!(!a.offers("event"));
	// While an event is written, swiping turns nothing.
	a.tap("add");
	a.swipe(1);
	assert!(a.back());
	assert_eq!(a.page()[0], "December 2026");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_events_of_a_day_are_in_order() {
	let all = json!([
		event(1, "late", "2026-12-15", "18:00", ""),
		event(2, "early", "2026-12-15", "08:00", ""),
		event(3, "Birthday", "2000-12-15", "", "year"),
		event(4, "tomorrow", "2026-12-16", "08:00", ""),
	]);
	let mut a = calendar("2026-12-15 10:00", all);
	assert_eq!(
		day(&mut a)[1..],
		[
			"Birthday - All day · every year",
			"early - 08:00",
			"late - 18:00"
		]
	);
	a.cfg.all.insert("clock24".into(), false.into());
	assert_eq!(day(&mut a)[3], "late - 6:00 PM");
	// Three dots are the most that fit under a day.
	let dots = |a: &mut Held, d: &str| {
		let v = a.view();
		let mut cells = v.body.iter().flat_map(|i| match i {
			super::super::Item::Cells { list, .. } => &list[..],
			_ => &[],
		});
		cells.find(|c| c.text == d).unwrap().dots
	};
	assert_eq!([dots(&mut a, "15"), dots(&mut a, "16")], [3, 1]);
	assert_eq!(dots(&mut a, "17"), 0);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_day_or_an_event_can_be_opened_from_elsewhere() {
	let all = json!([event(7, "Concert", "2027-02-03", "20:00", "")]);
	let mut a = calendar("2026-12-15 10:00", all);
	a.open("2027-02-03");
	assert_eq!(day(&mut a), ["# Wednesday, 3 February", "Concert - 20:00"]);
	a.open("2027-02-03:7");
	assert_eq!(a.page()[..2], ["Event", "What is it?: Concert"]);
	// It was deleted since.
	a.open("2027-02-03:8");
	assert_eq!(a.page()[0], "February 2027");
	a.open("soon");
	assert_eq!(a.page()[0], "February 2027");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn at_midnight_the_next_day_is_today() {
	let mut a = calendar("2026-12-31 23:59", json!([]));
	a.beat();
	assert_eq!(day(&mut a)[0], "# Thursday, 31 December");
	clock("2027-01-01 00:00");
	a.beat();
	assert_eq!(a.page()[0], "January 2027");
	assert_eq!(day(&mut a)[0], "# Friday, 1 January");
	// But not under somebody's fingers.
	a.tap("7");
	clock("2027-01-02 00:00");
	a.beat();
	assert_eq!(day(&mut a)[0], "# Thursday, 7 January");
	a.tap("event");
	assert_eq!(day(&mut a)[0], "# Saturday, 2 January");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn events_that_make_no_sense_are_left_alone() {
	clock("2026-12-15 10:00");
	let file = "[{\"title\": \"half";
	let mut a = Held::with("calendar", |d| {
		fs::create_dir_all(d.join("apps")).unwrap();
		fs::write(d.join("apps/calendar.json"), file).unwrap();
	});
	assert!(a.says("The saved events can't be read, so new ones won't be kept"));
	a.tap("add");
	a.write(TITLE, "Dentist");
	a.tap("check");
	let text = fs::read_to_string(a.dir.join("apps/calendar.json"));
	assert_eq!(text.unwrap(), file);
}

/// A drive that went wrong, or a program that wrote another encoding.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn one_broken_letter_doesnt_cost_everything() {
	clock("2026-12-15 10:00");
	let all = json!([
		event(1, "Caf~", "2026-12-15", "09:00", ""),
		event(2, "Dentist", "2026-12-15", "10:00", ""),
	]);
	let mut bytes = all.to_string().into_bytes();
	*bytes.iter_mut().find(|b| **b == b'~').unwrap() = 0xe9;
	let mut a = Held::with("calendar", |d| {
		fs::create_dir_all(d.join("apps")).unwrap();
		fs::write(d.join("apps/calendar.json"), &bytes).unwrap();
	});
	a.tap("add");
	a.write(TITLE, "Lunch");
	a.tap("check");
	let titles: Vec<String> = stored(&a)
		.as_array()
		.unwrap()
		.iter()
		.map(|e| e["title"].as_str().unwrap().into())
		.collect();
	assert_eq!(titles, ["Caf\u{fffd}", "Dentist", "Lunch"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn names_of_events_stay_as_they_are() {
	let all = json!([event(1, "Music", "2026-12-15", "18:00", "week")]);
	let mut a = calendar("2026-12-15 10:00", all);
	let page = a.german();
	assert_eq!(page[0], "Dezember 2026");
	assert_eq!(page[1..3], ["Mo", "Di"]);
	assert_eq!(
		page[page.len() - 2..],
		["# Dienstag, 15. Dezember", "Music - 18:00 · jede Woche"]
	);
	a.tap("Music");
	let page = a.german();
	assert_eq!(page[2], "Di, 15. Dez. 2026");
	assert!(page[5].ends_with("Nie, Jeden Tag, *Jede Woche, Jeden Monat, Jedes Jahr"));
}
