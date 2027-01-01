// SPDX-License-Identifier: AGPL-3.0-or-later
//! The weather, with a pretend web. Each test has towns of its own there, by where they are.

use super::super::weather::{LATER, example, freshen, glance};
use super::held::Held;
use crate::services::web::pretend as web;
use serde_json::{Value, json};
use std::fs;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

/// A town that no other test has.
struct Town {
	name: String,
	lat: f64,
}
impl Town {
	fn new(name: &str) -> Town {
		static NEXT: AtomicU32 = AtomicU32::new(1);
		let n = NEXT.fetch_add(1, Ordering::Relaxed);
		let name = name.to_owned();
		Town {
			name,
			lat: n as f64,
		}
	}
	/// What its address has in it, when the weather is asked for.
	fn at(&self) -> String {
		format!("latitude={:.2}&", self.lat)
	}
	/// It is this warm there.
	fn warm(&self, degrees: f64) {
		let mut v = example();
		v["current"]["temperature_2m"] = degrees.into();
		web::says(&self.at(), v.to_string());
	}
	fn saved(&self) -> Value {
		json!({"name": self.name, "area": "Somewhere", "lat": self.lat, "lon": 1.0})
	}
	fn asked(&self) -> usize {
		web::asked(&self.at()).len()
	}
}
/// The app, with these places in it, of which this one was open last. Nothing came from the web yet.
fn with(towns: &[&Town], now: usize) -> Held {
	let places: Vec<Value> = towns.iter().map(|t| t.saved()).collect();
	let v = json!({"places": places, "now": now, "fahrenheit": false});
	Held::with("weather", |dir| {
		fs::create_dir_all(dir.join("apps")).unwrap();
		fs::write(dir.join("apps/weather.json"), v.to_string()).unwrap();
	})
}
fn later(minutes: i64) {
	LATER.set(LATER.get() + minutes * 60);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_town_is_found_and_stays() {
	let mut a = Held::new("weather");
	let nothing = a.page();
	assert_eq!(nothing[..2], ["Places", "Search for a town: "]);
	assert!(a.says("where you are"), "who is asked, before anybody is");
	let t = Town::new("Cusco");
	t.warm(11.6);
	let found = json!({"results": [
		{"name": "Cusco", "admin1": "Cuzco Department", "country": "Peru", "latitude": t.lat, "longitude": 1.0},
		{"name": "Cuscomarca", "latitude": 80.0, "longitude": 2.0},
	]});
	web::says("name=Cusco%20", found.to_string());
	a.add("Search for a town", " Cusco & Co");
	a.enter("Search for a town");
	assert!(a.says("Looking…"));
	a.wait();
	assert!(!a.says("Looking…"));
	assert_eq!(
		a.page()[2..4],
		["Cusco - Cuzco Department, Peru", "Cuscomarca"]
	);
	a.tap("Cusco");
	assert_eq!(a.page(), ["Weather", "Asking for the weather…"]);
	a.wait();
	assert_eq!(
		a.page()[1],
		"Cusco | 12°  Partly cloudy | Feels like 20°, between 14° and 24°"
	);
	a.again();
	assert!(a.says("Cusco | 12°"), "kept, without asking again");
	assert!(!a.busy());
	assert_eq!(t.asked(), 1);
}

#[test]
fn a_town_nobody_knows() {
	let mut a = Held::new("weather");
	a.write("Search for a town", " x ");
	a.enter("Search for a town");
	assert!(!a.busy(), "one letter finds half the world");
	web::says("name=Atlantis&", "{}");
	a.write("Search for a town", "Atlantis");
	a.enter("Search for a town");
	a.wait();
	assert!(a.says("No town has that name"));
	a.write("Search for a town", "Nowhere without a network");
	a.enter("Search for a town");
	assert!(!a.says("No town has that name"));
	a.wait();
	assert!(a.says("The server name could not be resolved."));
}

/// They typed on, and what they asked for first comes last.
#[test]
fn what_was_looked_for_last_is_shown() {
	let mut a = Held::new("weather");
	let town = |n: &str| json!({"results": [{"name": n, "latitude": 1.5, "longitude": 1.0}]});
	web::waits("name=Bergama&");
	web::says("name=Bergamo&", town("Bergamo").to_string());
	for words in ["Bergama", "Bergamo"] {
		a.write("Search for a town", words);
		a.enter("Search for a town");
	}
	a.wait_for_one();
	web::says("name=Bergama&", town("Bergama").to_string());
	a.wait();
	assert!(a.offers("Bergamo") && !a.offers("Bergama"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_the_page_says() {
	let t = Town::new("Quito");
	t.warm(-0.3);
	let mut a = with(&[&t], 0);
	a.wait();
	let page = a.page();
	let has = |l: &str| assert!(page.iter().any(|p| p == l), "{l}");
	has("Quito | 0°  Partly cloudy | Feels like 20°, between 14° and 24°");
	has("15:00  19°");
	has("Wind: 14 km/h");
	has("Humidity: 62 %");
	has("Chance of rain: 28 %");
	has("Sunset: 19:41");
	has("Today - Partly cloudy (24° / 14°)");
	has("Tuesday - Rain, rain 80 % (19° / 0°)");
	// An hour each on a wide screen, every other one on a phone.
	assert!(!a.says("16:00"));
	a.wide = true;
	assert!(a.says("16:00"));
	a.cfg.all.insert("clock24".into(), false.into());
	assert!(a.says("4 PM  19°") && a.says("Sunset: 7:41 PM"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn miles_and_fahrenheit() {
	let t = Town::new("Boise");
	t.warm(21.4);
	let mut a = with(&[&t], 0);
	a.wait();
	a.tap("place");
	assert!(a.says("*°C, km/h, °F, mph"));
	a.tap("°F, mph");
	assert!(a.back());
	assert!(a.says("Boise | 71°") && a.says("Wind: 9 mph"));
	a.again();
	assert!(a.says("Boise | 71°"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_german_page() {
	// There is one in Kansas.
	let (t, other) = (Town::new("Home"), Town::new("Red"));
	t.warm(3.0);
	let mut a = with(&[&t, &other], 0);
	a.wait();
	let page = a.german();
	assert_eq!(page[1], ": *Home, Red");
	assert_eq!(
		page[2],
		"Home | 3°  Teils bewölkt | Gefühlt 20°, zwischen 14° und 24°"
	);
	assert!(page.contains(&"Dienstag - Regen, Regen 80 % (19° / 0°)".into()));
	a.tap("place");
	assert!(a.german().contains(&"Red - Somewhere".into()));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn it_asks_again_after_a_while() {
	let t = Town::new("Tartu");
	t.warm(1.0);
	let mut a = with(&[&t], 0);
	a.wait();
	later(29);
	a.beat();
	assert!(!a.busy(), "what is there is still new");
	t.warm(2.0);
	later(2);
	a.beat();
	assert!(a.busy());
	a.beat();
	a.wait();
	assert!(a.says("Tartu | 2°"));
	assert_eq!(t.asked(), 2);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn without_a_network_the_last_answer_stays() {
	let t = Town::new("Narva");
	t.warm(1.0);
	let mut a = with(&[&t], 0);
	a.wait();
	web::fails(&t.at(), 28);
	a.tap("replay");
	a.wait();
	assert!(a.says("Narva | 1°") && a.says("The server timed out."));
	// Not every minute.
	later(40);
	a.beat();
	a.wait();
	later(4);
	a.beat();
	assert!(!a.busy());
	t.warm(5.0);
	later(2);
	a.beat();
	a.wait();
	assert!(a.says("Narva | 5°") && !a.says("The server timed out."));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn an_answer_that_makes_no_sense() {
	let t = Town::new("Vormsi");
	web::says(&t.at(), "[]");
	let mut a = with(&[&t], 0);
	a.wait();
	assert_eq!(
		a.page(),
		["Weather", "The answer about the weather makes no sense"]
	);
	web::refuses(&t.at(), 429, "slower");
	a.tap("replay");
	a.wait();
	assert_eq!(a.page(), ["Weather", "The server returned HTTP 429."]);
	assert!(!a.dir.join("apps/weather-last.json").exists());
}

/// The answer for the other place came when it wasn't open any more.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn back_to_a_place_while_another_is_asked_for() {
	let (here, there) = (Town::new("Lima"), Town::new("Oslo"));
	here.warm(20.0);
	web::waits(&there.at());
	let mut a = with(&[&here, &there], 0);
	a.wait();
	a.tap("Oslo");
	assert!(a.says("Asking for the weather…"));
	a.tap("Lima");
	assert!(a.says("Lima | 20°"));
	there.warm(-7.6);
	a.wait();
	assert!(a.says("Lima | 20°"));
	here.warm(21.0);
	a.tap("replay");
	a.wait();
	assert!(a.says("Lima | 21°"), "it can be asked again");
	later(31);
	a.beat();
	assert!(a.busy(), "and asks by itself");
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn looking_for_a_town_while_the_weather_comes() {
	let t = Town::new("Zug");
	web::waits(&t.at());
	web::waits("name=Zuerich&");
	let mut a = with(&[&t], 0);
	a.tap("place");
	assert!(!a.says("Looking…"), "for nothing yet");
	a.write("Search for a town", "Zuerich");
	a.enter("Search for a town");
	t.warm(8.0);
	a.wait_for_one();
	assert!(a.says("Looking…"), "still");
	web::says("name=Zuerich&", "{}");
	a.wait();
	assert!(a.says("No town has that name"));
	assert!(a.back());
	assert!(a.says("Zug | 8°") && !a.says("No town has that name"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn from_one_place_to_another_and_a_third() {
	let all = [Town::new("Bern"), Town::new("Genf"), Town::new("Chur")];
	all.iter().for_each(|t| web::waits(&t.at()));
	let mut a = with(&[&all[0], &all[1], &all[2]], 0);
	a.tap("Genf");
	a.tap("Chur");
	all[0].warm(1.0);
	a.wait_for_one();
	assert!(a.says("Asking for the weather…"), "Bern is of no use now");
	all[2].warm(3.0);
	a.wait_for_one();
	assert!(a.says("Chur | 3°"));
	all[1].warm(2.0);
	a.wait();
	assert!(a.says("Chur | 3°"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_place_goes() {
	let all = [Town::new("Turku"), Town::new("Oulu"), Town::new("Pori")];
	for (i, t) in all.iter().enumerate() {
		t.warm(i as f64);
	}
	let mut a = with(&[&all[0], &all[1], &all[2]], 1);
	a.wait();
	a.tap("place");
	a.tap("delete of Turku");
	a.wait();
	assert!(a.back());
	assert!(a.says("*Oulu, Pori") && a.says("Oulu | 1°"));
	a.tap("place");
	a.tap("delete of Oulu");
	a.wait();
	assert!(a.back());
	assert!(a.says("Pori | 2°"), "the one that is left");
	a.tap("place");
	a.tap("delete of Pori");
	assert_eq!(a.page()[..2], ["Places", "Search for a town: "]);
	assert!(!a.back(), "there is no weather to go back to");
	a.again();
	assert!(a.offers("°C, km/h") && !a.busy());
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_same_town_twice_is_one_place() {
	let t = Town::new("Riga");
	t.warm(4.0);
	let mut a = with(&[&t], 0);
	a.wait();
	let found = json!({"results": [{"name": "Rīga", "latitude": t.lat, "longitude": 1.001}]});
	web::says("name=R%C4%ABga&", found.to_string());
	a.tap("place");
	a.write("Search for a town", "Rīga");
	a.enter("Search for a town");
	a.wait();
	a.tap("Rīga");
	assert!(a.says("Riga | 4°"));
	a.tap("place");
	assert_eq!(
		a.page().iter().filter(|l| l.contains("Somewhere")).count(),
		1
	);
}

/// Somebody wrote in the file by hand, and made a mistake.
#[test]
fn a_file_that_makes_no_sense_stays() {
	let mut a = Held::with("weather", |dir| {
		fs::create_dir_all(dir.join("apps")).unwrap();
		fs::write(dir.join("apps/weather.json"), "{\"places\": [oops").unwrap();
	});
	a.tap("°F, mph");
	let text = fs::read_to_string(a.dir.join("apps/weather.json")).unwrap();
	assert_eq!(text, "{\"places\": [oops");
}

/// It shows the hour that is now, also when the answer is from this morning.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_widget_goes_with_the_hours() {
	let t = Town::new("Porto");
	t.warm(30.0);
	let mut a = with(&[&t], 0);
	a.wait();
	let g = glance(&a.dir).unwrap();
	assert_eq!((g.place.as_str(), g.warm.as_str()), ("Porto", "30°"));
	assert_eq!((g.hours[0].0, g.hours.len(), g.days.len()), (15, 6, 2));
	later(3 * 60 + 5);
	let g = glance(&a.dir).unwrap();
	assert_eq!((g.warm.as_str(), g.words), ("20°", "Snow"));
	assert_eq!(g.hours[0].0, 18);
	later(9 * 60);
	assert!(glance(&a.dir).is_none(), "half a day old");
}

/// Without the app: the widget has to have something to show.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_widget_asks_by_itself() {
	let t = Town::new("Faro");
	let mut a = Held::new("weather");
	freshen(&a.dir);
	let v = json!({"places": [t.saved()], "now": 0});
	fs::create_dir_all(a.dir.join("apps")).unwrap();
	fs::write(a.dir.join("apps/weather.json"), v.to_string()).unwrap();
	// Asked so often, once its thread is done.
	let asked = |a: &Held, n: usize| {
		freshen(&a.dir);
		std::thread::sleep(Duration::from_millis(50));
		(0..200).for_each(|_| {
			if t.asked() < n {
				std::thread::sleep(Duration::from_millis(50));
			}
		});
		assert_eq!(t.asked(), n);
	};
	asked(&a, 1);
	assert!(glance(&a.dir).is_none());
	asked(&a, 1);
	t.warm(17.0);
	later(6);
	asked(&a, 2);
	// The widget is kept after the answer is in.
	for _ in 0..600 {
		if glance(&a.dir).is_some_and(|g| g.warm == "17°") {
			break;
		}
		std::thread::sleep(Duration::from_millis(10));
	}
	assert_eq!(glance(&a.dir).unwrap().warm, "17°");
	later(6);
	asked(&a, 2);
	later(30);
	asked(&a, 3);
	// The app has it too, when it opens.
	a.again();
	assert!(a.says("Faro | 17°"));
}
