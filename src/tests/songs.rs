// SPDX-License-Identifier: AGPL-3.0-or-later
//! Music and Flick, with songs that nobody hears and a pretend server. Each test has a server of its own.

use super::held::Held;
use crate::services::player::pretend::{a_moment, song, until};
use crate::services::player::{From, pause, play, state, stop};
use crate::services::tube::length;
use crate::services::web::pretend as web;
use serde_json::{Value, json};
use std::fs;

const ADDRESS: &str = "https://…";
const SEARCH: &str = "Search YouTube";

/// Music, with these files in the folder for it.
fn music(files: &[&str]) -> Held {
	let mut a = Held::at_home("music", "");
	let dir = a.dir.join("home/Music");
	for f in files {
		let f = dir.join(f);
		fs::create_dir_all(f.parent().unwrap()).unwrap();
		fs::write(f, song(60.0)).unwrap();
	}
	a.open("");
	a.wait();
	a
}
/// One of the two, which asks this server.
fn asks(id: &str, server: &str) -> Held {
	let v = json!({"musicServer": server});
	let mut a = Held::with(id, |d| {
		fs::write(d.join("settings.json"), v.to_string()).unwrap();
	});
	a.wait();
	a
}
/// What the server finds for these words: ids, titles and who made them.
fn finds(server: &str, words: &str, all: &[(&str, &str, &str)]) {
	let one = |(id, title, author): &(&str, &str, &str)| {
		json!({"type": "video", "videoId": id, "title": title, "author": author, "lengthSeconds": 187,
			"videoThumbnails": [{"quality": "medium", "url": format!("/small/{id}")}]})
	};
	let all: Vec<Value> = all.iter().map(one).collect();
	web::says(
		&format!("{server}/api/v1/search?q={words}&"),
		Value::from(all).to_string(),
	);
}
fn search(a: &mut Held, words: &str) {
	a.write(SEARCH, words);
	a.enter(SEARCH);
}

// --- Music --------------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn songs_of_ones_own() {
	let mut a = music(&["Band/One_song.wav", "Two.wav", "cover.jpg"]);
	assert_eq!(
		a.page()[1..],
		[": *Your music, YouTube", "One song - Band", "Two"]
	);
	a.tap("Two");
	until("plays", |s| s.playing && s.len > 0.0);
	let page = a.page();
	assert_eq!(page[1], "Playing | Two");
	assert!(page[2].ends_with(": 1:00"), "{}", page[2]);
	assert!(page.contains(&"*Two".into()) && page.contains(&"One song - Band".into()));
	a.tap("pause");
	let s = until("is silent", |s| !s.playing);
	assert_eq!(a.page()[1], "Paused | Two");
	a.slide(&length(s.pos as u64), 0.5);
	until("is in the middle", |s| (29.0..31.0).contains(&s.pos));
	assert!(a.says("0:30: 1:00") || a.says("0:29: 1:00"));
	a.tap("play_arrow");
	until("goes on", |s| s.playing);
	// To its start first, then to the one before.
	a.tap("skip_previous");
	assert_eq!(until("starts again", |s| s.pos < 3.0).at, 1);
	a.tap("skip_previous");
	until("plays the first", |s| s.at == 0 && s.pos > 0.0);
	assert_eq!(a.page()[1], "Playing | One song | Band");
	a.tap("skip_next");
	until("plays the second", |s| s.at == 1);
	stop();
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn the_button_after_the_last_song() {
	let mut a = music(&["Short.wav"]);
	fs::write(a.dir.join("home/Music/Short.wav"), song(0.3)).unwrap();
	a.tap("Short");
	until("plays", |s| s.len > 0.0);
	until("ends", |s| !s.playing);
	assert_eq!(a.page()[1], "Paused | Short");
	a.tap("play_arrow");
	until("plays again", |s| s.playing);
	// It says what is wrong, too.
	fs::write(a.dir.join("home/Music/Short.wav"), "noise").unwrap();
	a.tap("Short");
	until("ends", |s| !s.error.is_empty());
	assert!(a.says("This song can't be played."));
	assert!(
		a.german()
			.contains(&"Dieses Lied lässt sich nicht abspielen.".into())
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_song_from_files() {
	let mut a = music(&["Band/A.wav", "Band/B.wav", "Other.wav"]);
	let file = a.dir.join("home/Music/Band/B.wav");
	a.open(file.to_str().unwrap());
	a.wait();
	let s = until("plays", |s| s.len > 0.0);
	// The others in its folder follow.
	assert_eq!((s.at, s.queue.len()), (1, 2));
	assert_eq!(s.queue[0].title, "A");
	stop();
}

/// A band can be called Notes, and a song Weather.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn songs_keep_their_names() {
	let mut a = music(&["Notes/Weather.wav"]);
	a.tap("Weather");
	until("plays", |s| s.len > 0.0);
	pause(true);
	until("is silent", |s| !s.playing);
	let page = a.german();
	assert_eq!(page[0], "Musik");
	assert_eq!(page[1], "Pausiert | Weather | Notes");
	assert!(page.contains(&"*Weather - Notes".into()));
	stop();
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn no_songs_yet() {
	let mut a = music(&[]);
	let dir = a.dir.join("home/Music").display().to_string();
	assert!(a.says(&format!(
		"Songs in {dir} show here: MP3, AAC, FLAC, Ogg and WAV."
	)));
	let page = a.german();
	assert_eq!(
		page[2],
		format!("Lieder in {dir} erscheinen hier: MP3, AAC, FLAC, Ogg und WAV.")
	);
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_server_for_music() {
	let mut a = asks("music", "");
	a.tap("YouTube");
	assert!(a.says("Invidious or Piped"));
	a.add(ADDRESS, "music-1.test");
	a.tap("Save");
	assert!(
		a.says("has to begin with https://"),
		"and not nothing at all"
	);
	assert_eq!(a.cfg.str("musicServer"), "");
	a.write(ADDRESS, "");
	a.add(ADDRESS, "https://music-1.test/ https://music-2.test");
	a.enter(ADDRESS);
	assert_eq!(
		a.cfg.str("musicServer"),
		"https://music-1.test https://music-2.test"
	);
	assert!(a.says("Servers: music-1.test and 1 more"));
	// Another one, or not.
	a.tap("Servers: music-1.test and 1 more");
	assert!(a.says(&format!(
		"{ADDRESS}: https://music-1.test https://music-2.test"
	)));
	a.add(ADDRESS, " no");
	assert!(a.back());
	assert!(a.says("Servers: music-1.test and 1 more"));
	assert!(!a.back());
	a.again();
	a.wait();
	a.tap("YouTube");
	assert!(a.says("Servers: music-1.test and 1 more"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn songs_from_youtube() {
	let at = "https://music-3.test";
	let mut a = asks("music", at);
	a.tap("YouTube");
	search(&mut a, "  ");
	assert!(!a.busy());
	finds(
		at,
		"a%20song",
		&[("m3_a", "A song", "Notes"), ("m3_b", "B", "")],
	);
	search(&mut a, " a song ");
	assert!(a.says("Searching…"));
	a.wait();
	assert!(a.offers("A song") && a.says("A song - Notes · 3:07"));
	assert!(a.german().contains(&"A song - Notes · 3:07".into()));
	let v = json!({"adaptiveFormats": [{"type": "audio/mp4", "url": "/sound"}]});
	web::says(&format!("{at}/api/v1/videos/"), v.to_string());
	web::says(&format!("{at}/sound"), song(60.0));
	a.tap("B");
	let s = until("plays", |s| s.playing && s.len > 0.0);
	assert_eq!((s.at, &s.queue[0].from), (1, &From::Tube("m3_a".into())));
	assert!(a.says("Playing | B") && a.page().contains(&"*B - 3:07".into()));
	stop();
	finds(at, "nothing", &[]);
	search(&mut a, "nothing");
	a.wait();
	assert!(a.says("Nothing was found."));
	web::fails(at, 28);
	search(&mut a, "slow");
	a.wait();
	assert!(a.says("The server timed out."));
}

/// The first answer comes last.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn what_was_searched_for_last_is_shown() {
	for (id, at) in [
		("music", "https://music-4.test"),
		("flick", "https://flick-4.test"),
	] {
		let mut a = asks(id, at);
		if id == "music" {
			a.tap("YouTube");
		}
		web::waits(&format!("{at}/api/v1/search?q=old&"));
		finds(at, "new", &[("4_new", "New", "")]);
		search(&mut a, "old");
		search(&mut a, "new");
		a.wait_for_one();
		assert!(a.offers("New"), "{id}");
		finds(at, "old", &[("4_old", "Old", "")]);
		a.wait();
		assert!(a.offers("New") && !a.offers("Old"), "{id}");
	}
}

// --- Flick --------------------------------------------------------------

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_server_for_flick() {
	let mut a = asks("flick", "");
	assert!(a.says("without an account"));
	a.add(ADDRESS, "flick-1.test");
	a.tap("Use server");
	assert!(a.says("has to begin with https://"));
	a.write(ADDRESS, "");
	a.add(ADDRESS, "https://flick-1.test");
	a.tap("Use server");
	assert!(a.says("Server: flick-1.test") && a.says(SEARCH));
	assert_eq!(a.cfg.str("musicServer"), "https://flick-1.test");
	// The other way, and back.
	a.tap("Server: flick-1.test");
	a.tap("Direct YouTube");
	assert!(a.says("Source: Direct YouTube") && a.cfg.on("flickDirect"));
	assert_eq!(
		a.cfg.str("musicServer"),
		"https://flick-1.test",
		"Music still needs it"
	);
	a.again();
	a.tap("Source: Direct YouTube");
	assert!(
		a.page().contains(&format!("{ADDRESS}: ")),
		"nothing of ours in the field"
	);
	assert!(a.back());
	assert!(a.says("Source: Direct YouTube"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_video() {
	let at = "https://flick-2.test";
	let mut a = asks("flick", at);
	finds(
		at,
		"sea",
		&[("aaaaaaaaaa1", "Settings", "Weather"), ("f2", "B", "C")],
	);
	web::says(&format!("{at}/small/"), "no picture");
	search(&mut a, "sea");
	a.wait();
	assert!(a.says("Settings - Weather · 3:07"));
	assert!(a.german().contains(&"Settings - Weather · 3:07".into()));
	assert_eq!(
		web::asked(&format!("{at}/small/")).len(),
		2,
		"each picture once"
	);
	let v = json!({"title": "Settings", "author": "Weather", "viewCount": 12_400, "lengthSeconds": 187,
		"description": "Notes", "adaptiveFormats": [{"type": "audio/mp4", "url": "/sound"}],
		"formatStreams": [{"qualityLabel": "720p", "url": "/picture"}]});
	web::says(&format!("{at}/api/v1/videos/aaaaaaaaaa1?"), v.to_string());
	a.tap("Settings");
	assert!(a.says("Loading…"));
	a.wait();
	let mut page = a.page();
	page.retain(|l| !l.is_empty());
	assert_eq!(
		page,
		[
			"Settings",
			"Weather · 12 thousand views · 3:07",
			"<Watch> <Listen in Music>",
			"# About",
			"Notes",
			"<Open in browser>",
		]
	);
	let page = a.german();
	assert_eq!(page[0], "Settings");
	assert_eq!(page[1], "Weather · 12 Tsd. Aufrufe · 3:07");
	assert_eq!(page[4], "Notes");
	a.asked();
	a.tap("Watch");
	let watch = format!("run mpv --force-media-title=Settings -- {at}/picture");
	assert_eq!(a.asked(), [watch]);
	a.tap("Open in browser");
	assert_eq!(
		a.asked(),
		["run xdg-open https://www.youtube.com/watch?v=aaaaaaaaaa1"]
	);
	assert!(a.back());
	assert!(a.offers("B"), "the list is still there");
	assert!(!a.back());
}

/// Both would sound at once.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn a_video_stops_the_music() {
	let at = "https://flick-3.test";
	let mut a = asks("flick", at);
	let file = a.dir.join("a.wav");
	fs::write(&file, song(60.0)).unwrap();
	let one = crate::services::player::Song {
		title: "A".into(),
		artist: String::new(),
		from: From::File(file),
	};
	play(vec![one], 0);
	until("plays", |s| s.playing && s.len > 0.0);
	finds(at, "sea", &[("f3", "Sea", "")]);
	let v = json!({"adaptiveFormats": [], "formatStreams": [{"url": "/picture"}]});
	web::says(&format!("{at}/api/v1/videos/f3?"), v.to_string());
	search(&mut a, "sea");
	a.wait();
	a.tap("Sea");
	a.wait();
	assert!(state().playing);
	assert!(!a.offers("Listen in Music"), "it has no sound of its own");
	a.tap("Watch");
	until("is silent", |s| !s.playing);
}

/// Right after a start, nobody opened Music yet.
#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn to_listen_in_music() {
	let at = "https://flick-5.test";
	let mut a = asks("flick", at);
	finds(at, "sea", &[("f5_a", "A", "Band"), ("f5_b", "B", "Band")]);
	let v = json!({"adaptiveFormats": [{"type": "audio/mp4", "url": "/sound"}]});
	web::says(&format!("{at}/api/v1/videos/"), v.to_string());
	web::says(&format!("{at}/sound"), song(60.0));
	search(&mut a, "sea");
	a.wait();
	a.tap("B");
	a.wait();
	a.asked();
	a.tap("Listen in Music");
	assert_eq!(a.asked(), ["go music"]);
	let s = until("plays, or says why not", |s| {
		s.len > 0.0 || !s.error.is_empty()
	});
	assert_eq!((s.error.as_str(), s.at, s.queue.len()), ("", 1, 2));
	stop();
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn videos_that_cannot_be_had() {
	let at = "https://flick-6.test";
	let mut a = asks("flick", at);
	web::refuses(&format!("{at}/api/v1/search"), 502, "");
	web::refuses(&format!("{at}/search"), 404, "");
	search(&mut a, "sea");
	a.wait();
	assert!(a.says("The server returned HTTP 502."));
	finds(at, "sea", &[("f6_a", "A", ""), ("f6_b", "B", "")]);
	a.enter(SEARCH);
	a.wait();
	web::says(
		&format!("{at}/api/v1/videos/f6_a?"),
		"{\"error\": \"Private video\"}",
	);
	web::fails(&format!("{at}/streams/"), 28);
	a.tap("A");
	a.wait();
	assert!(a.says("This video isn't available."));
	// The page of the one they left comes too late.
	assert!(a.back());
	web::waits(&format!("{at}/api/v1/videos/f6_a?"));
	a.tap("A");
	assert!(a.back());
	web::says(
		&format!("{at}/api/v1/videos/f6_b?"),
		"{\"adaptiveFormats\": [], \"description\": \"this is b\"}",
	);
	a.tap("B");
	a.wait_for_one();
	web::says(
		&format!("{at}/api/v1/videos/f6_a?"),
		"{\"adaptiveFormats\": []}",
	);
	a.wait();
	assert!(a.says("this is b"));
}

#[test]
#[cfg_attr(miri, ignore = "Too slow in Miri")]
fn videos_with_yt_dlp() {
	let mut a = asks("flick", "");
	a.tap("Direct YouTube");
	let v = json!({"entries": [{"id": "bbbbbbbbbb7", "title": "Sea", "channel": "Band", "duration": 61.4}]});
	web::says("yt-dlp ytsearch20:sea 7", v.to_string());
	search(&mut a, "sea 7");
	a.wait();
	assert!(a.says("Sea - Band · 1:01"));
	let v = json!({"title": "Sea", "uploader": "Band", "formats": [
		{"url": "https://flick-7.test/sound", "protocol": "https", "vcodec": "none", "acodec": "aac"},
	]});
	web::says(
		"yt-dlp https://www.youtube.com/watch?v=bbbbbbbbbb7",
		v.to_string(),
	);
	a.tap("Sea");
	a.wait();
	assert!(!a.offers("Watch") && !a.offers("Listen in Music"));
	a.asked();
	a.tap("Listen");
	let listen = "run mpv --force-media-title=Sea -- https://flick-7.test/sound";
	assert_eq!(a.asked(), [listen]);
	a.back();
	search(&mut a, "without a network");
	a.wait();
	assert!(a.says("yt-dlp could not reach YouTube"));
	a_moment();
	assert!(!state().playing);
}
