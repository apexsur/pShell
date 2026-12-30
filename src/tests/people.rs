// SPDX-License-Identifier: AGPL-3.0-or-later
//! Contacts, Phone and Messages.

use super::held::{Held, folder};
use crate::services::line::{self, Heard as News, State};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

/// Contacts with these people: a name, a number, and an address for mail.
fn contacts(all: &[(&str, &str, &str)]) -> Held {
	let mut a = Held::new("contacts");
	for (name, number, mail) in all {
		a.tap("person_add");
		a.write("Name", name);
		a.write("Phone number", number);
		a.write("Email", mail);
		a.tap("Save");
		assert!(a.back(), "to the list");
	}
	a
}
const THREE: [(&str, &str, &str); 3] = [
	("Ben", "555 0202", ""),
	("Ana Quispe", "+51 999 000 111", "ana@example.org"),
	("3 Taxis", "", "ride@example.org"),
];

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_new_contact_needs_a_name_and_stays() {
	let mut a = Held::new("contacts");
	assert!(a.says("Nobody here yet"));
	a.tap("person_add");
	assert_eq!(a.focus, Some(2), "the name");
	let empty = ["Name: ", "Phone number: ", "Email: ", "Note: ", "<Save>"];
	assert_eq!(a.page()[1..], empty);
	a.write("Phone number", "555 0202");
	a.write("Name", "  ");
	a.tap("Save");
	assert!(a.says("A name is needed"));
	a.write("Name", " Ben ");
	a.write("Note", "Plumber\nNot on Mondays");
	a.tap("Save");
	assert_eq!(a.focus, None, "the keyboard goes");
	assert!(a.says("Ben | 555 0202") && a.says("Plumber\nNot on Mondays"));
	assert!(a.back());
	assert_eq!(a.page(), ["Contacts", "Search: ", "# B", "Ben - 555 0202"]);
	assert!(!a.back(), "nowhere else to go back to");
	a.again();
	assert_eq!(a.page()[3], "Ben - 555 0202");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn enter_goes_through_the_fields_of_a_contact() {
	let mut a = Held::new("contacts");
	a.tap("person_add");
	for (from, to) in [
		("Name", Some(3)),
		("Phone number", Some(4)),
		("Email", None),
	] {
		a.enter(from);
		assert_eq!(a.focus, to, "after {from}");
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn contacts_are_in_order_and_favourites_come_first() {
	let mut a = contacts(&THREE);
	let all = [
		"# #",
		"3 Taxis - ride@example.org",
		"# A",
		"Ana Quispe - +51 999 000 111",
		"# B",
		"Ben - 555 0202",
	];
	assert_eq!(a.page()[2..], all);
	a.tap("Ben");
	assert!(a.says("Favourite - At the top of the list [off]"));
	a.tap("Favourite");
	assert!(a.says("[on]") && a.says("Favourite | Ben"));
	a.back();
	assert_eq!(a.page()[2..4], ["# Favourites", "Ben - 555 0202"]);
	assert_eq!(a.page()[4..], all, "and in its place");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn contacts_are_found_by_name_number_and_mail() {
	let mut a = contacts(&THREE);
	for (what, found) in [
		("ANA", "Ana Quispe - +51 999 000 111"),
		("99900", "Ana Quispe - +51 999 000 111"),
		("999-000", "Ana Quispe - +51 999 000 111"),
		(" ride@", "3 Taxis - ride@example.org"),
		("0202", "Ben - 555 0202"),
		("zoe", "Nobody found"),
	] {
		a.write("Search", what);
		assert_eq!(a.page()[2..], [found], "{what:?}");
	}
	a.write("Search", "ben");
	a.tap("Ben");
	assert!(a.back());
	assert!(a.says("Search: ben"), "it is still searched for");
	assert!(a.back());
	assert_eq!(a.page().len(), 8, "everybody again");
	assert!(!a.back());
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_contact_is_called_and_written_to() {
	let mut a = contacts(&THREE);
	a.tap("Ana Quispe");
	assert!(!a.offers("Call"), "a tablet without a modem");
	a.line.modem = true;
	a.asked();
	a.tap("Call");
	a.tap("Write a message");
	a.tap("Write an email");
	assert_eq!(
		a.asked(),
		[
			r#"Dial("+51999000111")"#,
			"go messages +51 999 000 111",
			"run xdg-open mailto:ana@example.org"
		]
	);
	a.back();
	a.tap("3 Taxis");
	let can = ["Call", "Write a message", "Write an email"].map(|w| a.offers(w));
	assert_eq!(can, [false, false, true]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_contact_is_changed_and_deleted_only_when_sure() {
	let mut a = contacts(&THREE);
	a.tap("Ben");
	a.tap("edit");
	a.write("Name", "Benjamin");
	assert!(a.back());
	assert!(a.says("Ben | 555 0202"), "it wasn't saved");
	a.tap("edit");
	assert!(a.says("Name: Ben"));
	a.write("Name", "Benjamin");
	a.tap("Save");
	assert!(a.says("Benjamin | 555 0202"));
	a.tap("delete");
	assert_eq!(a.page()[0], "Delete Benjamin?");
	a.tap("Cancel");
	assert!(a.says("Benjamin | 555 0202"));
	a.tap("delete");
	assert!(a.back(), "the question goes");
	a.tap("delete");
	a.tap("Delete");
	assert_eq!(a.page()[0], "Contacts");
	assert!(!a.says("Benjamin"));
	a.again();
	assert!(!a.says("Benjamin") && a.says("Ana Quispe"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn names_and_notes_of_people_are_never_translated() {
	let mut a = Held::new("contacts");
	a.tap("person_add");
	a.write("Name", "Settings");
	a.write("Note", "Monday");
	a.write("Email", "Today");
	a.tap("Save");
	a.tap("Favourite");
	let page = a.german();
	assert_eq!(page[0], "Favorit | Settings");
	assert!(page.contains(&"Monday".into()));
	assert!(
		page.contains(&"E-Mail schreiben - Today".into()),
		"{page:?}"
	);
	a.back();
	assert_eq!(a.german()[3], "Settings - Today");
}

/// A file with this in it, for as long as the tests run.
fn file(name: &str, text: &str) -> PathBuf {
	let p = folder("file").join(name);
	std::fs::write(&p, text).unwrap();
	p
}
fn cards(all: &[(&str, &str)]) -> String {
	let one = |(name, number): &(&str, &str)| {
		format!("BEGIN:VCARD\nVERSION:3.0\nFN:{name}\nTEL:{number}\nEND:VCARD\n")
	};
	all.iter().map(one).collect()
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_file_with_contacts_is_taken_over_once() {
	let mut a = contacts(&THREE);
	let p = file(
		"old.VCF",
		&cards(&[("ben", "5550202"), ("Zoe", "1"), ("Yan", "2")]),
	);
	a.open(p.to_str().unwrap());
	a.wait();
	let ask = [
		"Add contacts?",
		"3 in this file, 2 of them new.",
		"<Cancel> <Add>",
	];
	assert_eq!(a.page(), ask);
	a.tap("Cancel");
	assert!(!a.says("Zoe"));
	a.open(p.to_str().unwrap());
	a.wait();
	a.tap("Add");
	assert!(a.says("2 contacts added") && a.says("Zoe - 1") && a.says("Yan - 2"));
	assert_eq!(a.line.contacts.len(), 5);
	a.open(p.to_str().unwrap());
	a.wait();
	let ask = [
		"Add contacts?",
		"You have everybody in this file already.",
		"<Cancel>",
	];
	assert_eq!(a.page(), ask);
	assert!(a.back());
	assert_eq!(a.page()[0], "Contacts");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_file_that_is_no_use_says_why() {
	let mut a = Held::new("contacts");
	let empty = file("empty.vcf", "Dear Ana,\n");
	a.open(empty.to_str().unwrap());
	a.wait();
	assert_eq!(a.page()[1..], ["There is nobody in this file.", "<Cancel>"]);
	a.tap("Cancel");
	a.open("/nowhere/at-all.vcf");
	a.wait();
	assert!(a.says("This file can't be read"));
	let large = folder("file").join("large.vcf");
	let f = std::fs::File::create(&large).unwrap();
	f.set_len((16 << 20) + 1).unwrap();
	a.open(large.to_str().unwrap());
	a.wait();
	assert!(a.says("This file is too large"));
	// Anything else isn't for this app.
	a.open("/etc/passwd");
	a.wait();
	assert!(!a.says("Add contacts?"));
	assert!(a.line.contacts.is_empty());
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn everybody_is_written_to_a_file_that_can_be_read_again() {
	let mut a = contacts(&THREE);
	let written = |a: &mut Held| {
		a.tap("download");
		a.wait();
		let page = a.page();
		let said = page.last().unwrap().strip_prefix("Saved as ");
		PathBuf::from(said.expect("where it is"))
	};
	let first = written(&mut a);
	let mode = first.metadata().unwrap().permissions().mode();
	assert_eq!(mode & 0o777, 0o600, "for nobody else");
	let second = written(&mut a);
	assert_ne!(first, second, "never over another one");
	let mut other = Held::new("contacts");
	other.open(first.to_str().unwrap());
	other.wait();
	other.tap("Add");
	let of = |a: &Held| {
		let all = a.line.contacts.iter();
		let all = all.map(|c| [&c.name, &c.number, &c.mail].map(String::clone));
		all.collect::<Vec<_>>()
	};
	assert_eq!(of(&other), of(&a));
	for p in [first, second] {
		std::fs::remove_file(p).unwrap();
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_list_that_cant_be_read_isnt_written_over() {
	let mut a = Held::with("contacts", |d| {
		std::fs::create_dir(d.join("phone")).unwrap();
		std::fs::write(d.join("phone/phone.json"), "{ half").unwrap();
	});
	a.tap("person_add");
	a.write("Name", "Ben");
	a.tap("Save");
	assert!(a.says("Ben"));
	let text = std::fs::read_to_string(a.dir.join("phone/phone.json")).unwrap();
	assert_eq!(text, "{ half");
}

// --- the phone ----------------------------------------------------------

/// Phone or Messages, with a modem, and people: a name and a number.
fn phone(id: &str, all: &[(&str, &str)]) -> Held {
	let mut a = Held::new(id);
	a.line.modem = true;
	for (name, number) in all {
		a.line.keep_contact(0, name, number);
	}
	a
}
/// A call of this many seconds ago, or a message.
fn past(a: &mut Held, number: &str, incoming: bool, how: &[State]) {
	a.line.hear(News::Call {
		number: number.into(),
		incoming,
		state: how[0],
	});
	for s in &how[1..] {
		a.line.hear(News::State(*s));
	}
}
fn sms(a: &mut Held, number: &str, text: &str, at: i64) {
	a.line.hear(News::Sms {
		number: number.into(),
		text: text.into(),
		at,
	});
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_number_is_typed_and_called() {
	let mut a = phone("phone", &[("Ana", "+51 999 000 111")]);
	assert!(a.page()[1].contains("*Keypad"));
	assert!(!a.offers("call"), "whom?");
	for k in ["9", "9", "9", "0", "0", "0", "1", "1", "2"] {
		a.tap(k);
	}
	a.tap("backspace");
	a.tap("1");
	assert!(
		a.says("999000111") && a.says("Ana"),
		"it knows whose that is"
	);
	a.tap("call");
	assert_eq!(a.asked(), [r#"Dial("999000111")"#]);
	assert!(a.hold("backspace"));
	assert!(!a.offers("call") && !a.says("Ana"));
	assert!(a.hold("0"), "the plus is on the zero");
	assert!(!a.hold("1"));
	a.tap("5");
	assert!(a.says("+5"));
	(0..40).for_each(|_| a.tap("7"));
	assert!(a.says(&format!("+5{}", "7".repeat(30))));
	assert!(!a.says(&"7".repeat(31)), "no number is longer");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn without_a_modem_nobody_is_called() {
	let mut a = phone("phone", &[]);
	a.line.modem = false;
	a.tap("5");
	a.tap("call");
	assert_eq!(a.asked(), [""; 0]);
	assert!(a.says("This device has no phone modem"));
	a.open("");
	assert!(!a.says("no phone modem"), "it was said once");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn past_calls_say_how_they_went_and_can_be_called_again() {
	use State::*;
	let mut a = phone("phone", &[("Ana", "111 1111")]);
	a.cfg.all.insert("clock24".into(), false.into());
	a.tap("Recents");
	assert!(a.says("No calls yet"));
	past(&mut a, "1111111", true, &[Incoming, Ended]);
	past(&mut a, "2222222", true, &[Incoming, Active, Ended]);
	past(&mut a, "3333333", false, &[Dialing, Ended]);
	a.line.hear(News::Call {
		number: String::new(),
		incoming: true,
		state: Incoming,
	});
	a.line.hang_up();
	a.line.hear(News::State(Ended));
	let rows = a.page()[2..].to_vec();
	let who: Vec<_> = rows
		.iter()
		.map(|r| r.split(" - ").next().unwrap())
		.collect();
	let all = ["Unknown number", "3333333", "2222222", "Ana"];
	assert_eq!(who, all, "the newest first");
	let ends = [" · Declined", "M", "M", " · Missed"];
	for (row, end) in rows.iter().zip(ends) {
		assert!(row.ends_with(end), "{row}");
	}
	a.asked();
	a.tap("2222222");
	assert_eq!(a.asked(), [r#"Dial("2222222")"#]);
	assert!(a.german()[2].starts_with("Unbekannte Nummer - "));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_typed_number_becomes_a_contact() {
	let mut a = phone("phone", &[]);
	"555".chars().for_each(|c| a.tap(&c.to_string()));
	a.tap("person_add");
	assert_eq!(a.page(), ["New contact", "Name: ", "Number: 555"]);
	assert!(!a.offers("check"), "it has no name");
	a.write("Name", "Ben");
	a.enter("Name");
	assert_eq!(a.focus, Some(2));
	a.tap("check");
	assert!(a.page()[1].contains("*Contacts") && a.says("Ben - 555"));
	a.asked();
	a.tap("chat of Ben");
	a.tap("call of Ben");
	assert_eq!(a.asked(), ["go messages 555", r#"Dial("555")"#]);
	a.tap("Ben");
	a.tap("Write");
	a.tap("Call");
	assert_eq!(a.asked(), ["go messages 555", r#"Dial("555")"#]);
	a.write("Number", "556");
	assert!(a.back(), "without keeping it");
	assert!(a.says("Ben - 555"));
	a.tap("Ben");
	a.tap("delete");
	assert!(a.says("No contacts yet"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_the_phone_doesnt_ask_for_stays_with_a_contact() {
	let mut a = phone("phone", &[("Ben", "555")]);
	a.line.contacts[0].mail = "ben@example.org".into();
	a.line.contacts[0].star = true;
	a.tap("Contacts");
	a.tap("Ben");
	a.write("Name", "Benjamin");
	a.tap("check");
	let c = &a.line.contacts[0];
	assert_eq!(
		(c.name.as_str(), c.mail.as_str(), c.star),
		("Benjamin", "ben@example.org", true)
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn who_has_no_number_isnt_offered_to_be_called() {
	let mut a = phone("phone", &[("Taxi", "")]);
	a.tap("Contacts");
	assert!(!a.offers("chat of Taxi") && !a.offers("call of Taxi"));
	a.tap("Taxi");
	assert!(!a.offers("Write") && !a.offers("Call"));
	// Only the name changed.
	a.write("Name", "Taxis");
	a.tap("check");
	assert!(a.says("Taxis"));
}

// --- messages -----------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn conversations_show_the_newest_first_and_what_is_new() {
	let mut a = phone("messages", &[("Ana", "111 1111")]);
	assert!(a.says("No messages yet"));
	sms(&mut a, "1111111", "Are you\nthere?", 1000);
	sms(&mut a, "2222222", "Your code is 1234", 2000);
	sms(&mut a, "+511111111", "Hello?", 3000);
	let rows = a.page()[1..].to_vec();
	assert_eq!(rows[0], "*Ana - Hello? (2 new)");
	assert_eq!(rows[1], "*2222222 - Your code is 1234 (1 new)");
	a.tap("Ana");
	assert_eq!(a.page()[0], "Ana");
	assert!(a.page()[1].starts_with("they: Are you\nthere? ("));
	a.write("Text message", " On my way ");
	a.tap("Send");
	assert_eq!(
		a.asked(),
		[r#"Send(4, "1111111", "On my way")"#].map(|s| s.replace("\"1111111\"", "\"+511111111\""))
	);
	assert!(a.says("me: On my way (Sending)") && a.says("Text message: "));
	a.line.hear(News::Sent(4, false));
	assert!(a.says("me: On my way (Not sent)"));
	assert!(a.back());
	assert!(
		a.page()[1].starts_with("Ana - You: On my way ("),
		"all of it was read"
	);
	assert!(!a.back());
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_message_that_comes_while_its_conversation_is_open_is_read() {
	let mut a = phone("messages", &[]);
	sms(&mut a, "1111111", "One", 1000);
	a.tap("1111111");
	sms(&mut a, "1111111", "Two", 2000);
	assert!(a.says("they: Two"));
	a.beat();
	a.back();
	assert!(!a.says("new"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_new_message_goes_to_a_contact_or_a_number() {
	let mut a = phone("messages", &[("Ana", "111 1111"), ("Ben", "222 2222")]);
	a.tap("chat");
	assert_eq!(
		a.page()[1..],
		["Name or number: ", "Ana - 111 1111", "Ben - 222 2222"]
	);
	a.write("Name or number", "be");
	assert_eq!(a.page()[2..], ["Ben - 222 2222"]);
	a.enter("Name or number");
	assert_eq!(a.page()[0], "New message", "that is no number");
	a.tap("Ben");
	assert_eq!(a.page(), ["Ben", "Text message: "]);
	assert!(!a.offers("Send"), "nothing was written");
	a.back();
	a.tap("chat");
	a.write("Name or number", "555 0303");
	a.enter("Name or number");
	assert_eq!(a.page()[0], "555 0303");
	a.write("Text message", "Hi");
	a.enter("Text message");
	assert_eq!(a.asked(), [r#"Send(1, "5550303", "Hi")"#]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn who_has_no_number_cant_be_written_to() {
	let mut a = phone("messages", &[("Ana", "111 1111"), ("Taxi", "")]);
	a.tap("chat");
	assert_eq!(a.page()[2..], ["Ana - 111 1111"], "it would go nowhere");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn who_writes_without_a_number_cant_be_answered() {
	let mut a = phone("messages", &[]);
	sms(&mut a, "Your Bank", "Your code is 1234", 1000);
	sms(&mut a, "Vodafone", "Welcome", 2000);
	assert!(a.says("Your Bank"), "they are two");
	a.tap("Your Bank");
	assert_eq!(a.page()[0], "Your Bank");
	assert_eq!(a.page()[2..], ["You can't answer this sender"]);
	assert!(!a.offers("call"));
	assert_eq!(a.german()[2], "Diesem Absender kannst du nicht antworten");
	a.tap("delete");
	a.tap("Delete");
	assert!(!a.says("Your Bank") && a.says("Vodafone"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_contact_without_a_number_isnt_everybody_who_has_none() {
	let mut a = phone("phone", &[("Taxi", "")]);
	assert!(!a.says("Taxi"), "nothing was typed yet");
	let mut a = phone("messages", &[("Taxi", "")]);
	sms(&mut a, "Vodafone", "Welcome", 1000);
	sms(&mut a, "", "Who am I?", 2000);
	assert!(a.page()[1].starts_with("*Unknown number - Who am I?"));
	assert!(a.page()[2].starts_with("*Vodafone - Welcome"));
	let mut a = phone("call", &[("Taxi", "")]);
	a.line.hear(News::Call {
		number: String::new(),
		incoming: true,
		state: State::Incoming,
	});
	assert_eq!(a.page(), ["Unknown number", "Incoming call"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_is_being_written_survives_a_notification() {
	let mut a = phone("messages", &[]);
	sms(&mut a, "1111111", "Where?", 1000);
	a.tap("1111111");
	a.write("Text message", "At the station, near the");
	sms(&mut a, "1111111", "Hello?", 2000);
	a.open("1111111");
	assert!(a.says("they: Hello?"));
	assert!(a.says("Text message: At the station, near the"));
	// Somebody else shouldn't get it.
	sms(&mut a, "2222222", "Lunch?", 3000);
	a.open("2222222");
	assert_eq!(a.page().last().unwrap(), "Text message: ");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_conversation_is_deleted_only_when_sure() {
	let mut a = phone("messages", &[]);
	sms(&mut a, "1111111", "One", 1000);
	sms(&mut a, "2222222", "Two", 2000);
	a.tap("1111111");
	a.tap("delete");
	assert_eq!(a.page(), ["Delete this conversation?", "<Cancel> <Delete>"]);
	assert!(a.back());
	a.tap("delete");
	a.tap("Cancel");
	assert!(a.says("they: One"));
	a.tap("delete");
	a.tap("Delete");
	assert!(!a.says("1111111") && a.says("2222222"));
	a.again();
	assert!(!a.says("1111111") && a.says("2222222"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_conversation_can_become_a_call() {
	let mut a = phone("messages", &[]);
	sms(&mut a, "1111111", "Call me", 1000);
	a.tap("1111111");
	a.tap("call");
	assert_eq!(a.asked(), [r#"Dial("1111111")"#]);
	a.line.modem = false;
	a.tap("call");
	assert_eq!(a.asked(), ["go phone"], "there it says why not");
}

// --- a call -------------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_call_is_taken_and_ended() {
	let mut a = phone("call", &[("Ana", "111 1111")]);
	a.line.hear(News::Call {
		number: "1111111".into(),
		incoming: true,
		state: State::Incoming,
	});
	assert_eq!(a.page(), ["Ana", "1111111 · Incoming call"]);
	assert!(!a.offers("dialpad"));
	a.tap("call");
	assert_eq!(a.asked(), ["Accept"]);
	a.line.hear(News::State(State::Active));
	assert_eq!(a.page(), ["Ana", "1111111 · 00:00"]);
	a.line.call.as_mut().unwrap().answered = Some(line::now() - 3725);
	assert!(a.page()[1].starts_with("1111111 · 1:02:0"));
	a.line.hear(News::State(State::Held));
	assert!(a.says("On hold"));
	a.tap("dialpad");
	a.tap("5");
	a.tap("#");
	assert!(a.says("5#"));
	assert_eq!(a.asked(), ["Tone('5')", "Tone('#')"]);
	a.tap("dialpad");
	assert!(!a.says("5#"));
	a.tap("call_end");
	assert_eq!(a.asked(), ["HangUp"], "it closes once the modem says so");
	a.line.hear(News::State(State::Ended));
	assert_eq!(a.page(), ["Call ended"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_call_from_an_unknown_number() {
	let mut a = phone("call", &[]);
	a.line.hear(News::Call {
		number: String::new(),
		incoming: true,
		state: State::Incoming,
	});
	assert_eq!(a.page(), ["Unknown number", "Incoming call"]);
	a.tap("call_end");
	assert_eq!(a.asked(), ["HangUp"]);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn names_and_messages_are_never_translated() {
	let settings = [("Settings", "111 1111")];
	let mut a = phone("phone", &settings);
	"1111111".chars().for_each(|c| a.tap(&c.to_string()));
	assert!(
		a.german().contains(&"Settings".into()),
		"whose number it is"
	);
	let mut a = phone("messages", &settings);
	sms(&mut a, "1111111", "Today", 1000);
	assert!(a.german()[1].starts_with("*Settings - Today ("));
	a.tap("Settings");
	assert_eq!(a.german()[0], "Settings");
	let mut a = phone("call", &settings);
	a.line.hear(News::Call {
		number: "1111111".into(),
		incoming: true,
		state: State::Incoming,
	});
	assert_eq!(a.german(), ["Settings", "1111111 · Eingehender Anruf"]);
}

/// Old phones write long names like this, over several lines.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_long_note_from_an_old_phone_is_whole() {
	let mut a = Held::new("contacts");
	let p = file(
		"old.vcf",
		&[
			"BEGIN:VCARD",
			"VERSION:2.1",
			"FN:Ana",
			"TEL:1",
			"EMAIL:ana@home.test",
			"EMAIL:ana@work.test",
			"NOTE;ENCODING=QUOTED-PRINTABLE;CHARSET=UTF-8:The caf=C3=A9 =",
			"at the corner",
			"END:VCARD",
			"",
		]
		.join("\r\n"),
	);
	a.open(p.to_str().unwrap());
	a.wait();
	a.tap("Add");
	let c = &a.line.contacts[0];
	assert_eq!((c.name.as_str(), c.mail.as_str()), ("Ana", "ana@home.test"));
	assert_eq!(c.note, "The café at the corner");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_file_with_everybody_is_named_after_the_day() {
	let day = chrono::NaiveDate::from_ymd_opt(2026, 12, 15).unwrap();
	super::super::agenda::NOW.set(day.and_hms_opt(10, 0, 0));
	let mut a = Held::at_home("contacts", "");
	a.tap("person_add");
	a.write("Name", "Ben");
	a.tap("Save");
	a.back();
	for name in ["Contacts 2026-12-15.vcf", "Contacts 2026-12-15 (2).vcf"] {
		a.tap("download");
		a.wait();
		let page = a.page();
		assert!(
			page.last().unwrap().ends_with(&format!("/{name}")),
			"{page:?}"
		);
	}
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_call_counts_its_seconds() {
	let a = Held::new("call");
	assert!(a.every().is_some_and(|s| s > 0.0 && s <= 1.0));
}
