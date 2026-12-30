// SPDX-License-Identifier: AGPL-3.0-or-later
//! Plays music: decodes it here, with symphonia, and hands the sound to `pw-cat`, `pacat` or
//! `aplay`, so the shell links to no sound library. It lives on after the Music app is closed.

use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;
use symphonia::core::units::Time;

/// Where a song comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum From {
	File(PathBuf),
	/// A video's sound, by its id, found through a server when it is its turn.
	Tube(String),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Song {
	pub title: String,
	pub artist: String,
	pub from: From,
}

/// What the player is doing, for the app and the shade.
#[derive(Clone, Debug, Default)]
pub struct State {
	pub queue: Vec<Song>,
	pub at: usize,
	pub playing: bool,
	/// Fetching or opening the song.
	pub loading: bool,
	pub pos: f64,
	pub len: f64,
	pub error: String,
}
impl State {
	pub fn song(&self) -> Option<&Song> {
		self.queue.get(self.at)
	}
}

enum Do {
	Play(Vec<Song>, usize),
	Pause(bool),
	Seek(f64),
	Skip(i32),
	Stop,
}

struct Player {
	state: Arc<Mutex<State>>,
	send: Sender<Do>,
}

fn start() -> Player {
	let state = Arc::new(Mutex::new(State::default()));
	let (send, todo) = channel();
	let s = state.clone();
	std::thread::Builder::new()
		.name("player".into())
		.spawn(move || run(s, todo))
		.expect("a thread");
	Player { state, send }
}
#[cfg(not(test))]
fn player() -> Arc<Player> {
	static P: std::sync::OnceLock<Arc<Player>> = std::sync::OnceLock::new();
	P.get_or_init(|| Arc::new(start())).clone()
}
/// Each test has its own, which ends with it.
#[cfg(test)]
fn player() -> Arc<Player> {
	thread_local!(static P: Arc<Player> = Arc::new(start()));
	P.with(Arc::clone)
}

pub fn state() -> State {
	player().state.lock().map(|s| s.clone()).unwrap_or_default()
}
pub fn play(queue: Vec<Song>, at: usize) {
	let _ = player().send.send(Do::Play(queue, at));
}
pub fn pause(paused: bool) {
	let _ = player().send.send(Do::Pause(paused));
}
pub fn seek(to: f64) {
	let _ = player().send.send(Do::Seek(to));
}
/// Silence, and nothing is left to play.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn stop() {
	let _ = player().send.send(Do::Stop);
}
pub fn skip(by: i32) {
	let _ = player().send.send(Do::Skip(by));
}

/// Whether anything was ever started, without starting the player to find out.
pub fn started() -> bool {
	PLAYED.load(SeqCst)
}
static PLAYED: AtomicBool = AtomicBool::new(false);

/// Where songs from the web are kept, so the next time is quick.
pub fn cache() -> PathBuf {
	use crate::native::storage::{own, xdg};
	own(xdg("XDG_CACHE_HOME", ".cache")).join("music")
}

fn set(s: &Mutex<State>, f: impl FnOnce(&mut State)) {
	if let Ok(mut s) = s.lock() {
		f(&mut s);
	}
}

/// The player's thread: one song at a time, listening for what to do between pieces of sound.
fn run(state: Arc<Mutex<State>>, todo: Receiver<Do>) {
	let mut next: Option<Do> = None;
	loop {
		let Some(d) = next.take().or_else(|| todo.recv().ok()) else {
			return;
		};
		match d {
			Do::Play(q, at) => {
				if !PLAYED.swap(true, SeqCst) {
					#[cfg(all(target_os = "linux", not(test)))]
					super::media::offer();
				}
				set(&state, |s| {
					(s.queue, s.at) = (q, at);
				});
			}
			Do::Skip(by) => set(&state, |s| {
				s.at = (s.at as i64 + by as i64).clamp(0, s.queue.len().max(1) as i64 - 1) as usize
			}),
			Do::Stop => {
				set(&state, |s| *s = State::default());
				continue;
			}
			// The one that is over, or that couldn't be played, once more.
			Do::Pause(false) => {}
			// Only while a song plays.
			Do::Pause(true) | Do::Seek(_) => continue,
		}
		// Songs, one after another, until the queue ends or something else is asked.
		while let Some(song) = state.lock().ok().and_then(|s| s.song().cloned()) {
			set(&state, |s| {
				(s.loading, s.playing, s.pos, s.len, s.error) =
					(true, true, 0.0, 0.0, String::new())
			});
			let end = match ready(&song.from, &state, &todo) {
				Ok(Ready::Here(file, paused)) => one(&file, paused, &state, &todo),
				Ok(Ready::Asked(d)) => Ok(Some(d)),
				Err(e) => Err(e),
			};
			match end {
				Ok(None) => {
					// Over: the next in the queue, or stop at the end.
					let more = state
						.lock()
						.map(|mut s| {
							s.at += 1;
							s.at < s.queue.len()
						})
						.unwrap_or(false);
					if !more {
						set(&state, |s| {
							s.at = s.queue.len().saturating_sub(1);
							(s.playing, s.loading, s.pos) = (false, false, 0.0);
						});
						break;
					}
				}
				Ok(Some(d)) => {
					next = Some(d);
					break;
				}
				Err(e) => {
					set(&state, |s| {
						(s.playing, s.loading, s.pos, s.error) = (false, false, 0.0, e);
					});
					break;
				}
			}
		}
	}
}

enum Ready {
	/// The song as a file, and whether it should wait before it starts.
	Here(PathBuf, bool),
	/// Something else was asked for meanwhile.
	Asked(Do),
}
/// The song as a file here: downloaded first when it comes from the web. That can take minutes, and this goes on
/// listening.
fn ready(from: &From, state: &Mutex<State>, todo: &Receiver<Do>) -> Result<Ready, String> {
	let id = match from {
		From::File(p) => return Ok(Ready::Here(p.clone(), false)),
		From::Tube(id) => id.clone(),
	};
	let gone = Arc::new(AtomicBool::new(false));
	let (send, file) = channel();
	let g = gone.clone();
	std::thread::Builder::new()
		.name("song".into())
		.spawn(move || {
			let _ = send.send(fetch(&id, &g));
		})
		.map_err(|e| e.to_string())?;
	let mut paused = false;
	loop {
		match file.recv_timeout(Duration::from_millis(50)) {
			Ok(f) => return f.map(|f| Ready::Here(f, paused)),
			Err(RecvTimeoutError::Timeout) => {}
			Err(_) => return Err("The song couldn't be downloaded.".into()),
		}
		match todo.try_recv() {
			Ok(Do::Pause(p)) => {
				paused = p;
				set(state, |s| s.playing = !p);
			}
			// There is nothing yet to move in.
			Ok(Do::Seek(_)) | Err(_) => {}
			Ok(other) => {
				gone.store(true, SeqCst);
				return Ok(Ready::Asked(other));
			}
		}
	}
}
/// Downloads the sound of a video, unless it is here.
fn fetch(id: &str, gone: &AtomicBool) -> Result<PathBuf, String> {
	// The same song may be asked for again before the first download has noticed that it isn't wanted.
	static PARTS: AtomicU32 = AtomicU32::new(0);
	let dir = cache();
	let file = dir.join(format!("{}.m4a", id.replace(['/', '.'], "_")));
	if file.exists() {
		return Ok(file);
	}
	let url = super::tube::audio(id, gone)?;
	std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
	let part = file.with_extension(format!("{}.part", PARTS.fetch_add(1, SeqCst)));
	if !super::web::save(&url, &part, 600, gone) {
		let _ = std::fs::remove_file(&part);
		return Err("The song couldn't be downloaded.".into());
	}
	std::fs::rename(&part, &file).map_err(|e| e.to_string())?;
	Ok(file)
}

/// Where the sound goes, 16 bits a sample.
trait Speaker {
	/// Waits while the sound before it plays: that keeps the time.
	fn play(&mut self, sound: &[u8]) -> io::Result<()>;
	/// After what it still has, or at once.
	fn end(self: Box<Self>, at_once: bool);
}
struct Program(Child, ChildStdin);
impl Speaker for Program {
	fn play(&mut self, sound: &[u8]) -> io::Result<()> {
		self.1.write_all(sound)
	}
	fn end(self: Box<Self>, at_once: bool) {
		let Program(mut program, sound) = *self;
		drop(sound);
		if at_once {
			let _ = program.kill();
		}
		let _ = program.wait();
	}
}

/// The program that plays raw sound, given its rate and channels.
#[cfg_attr(test, allow(dead_code))]
fn output(rate: u32, channels: usize) -> Option<Box<dyn Speaker>> {
	let (r, c) = (rate.to_string(), channels.to_string());
	let tries: [Vec<String>; 3] = [
		[
			"pw-cat",
			"--playback",
			"--format",
			"s16",
			"--rate",
			&r,
			"--channels",
			&c,
			"-",
		]
		.map(String::from)
		.to_vec(),
		[
			"pacat",
			"--raw",
			"--format=s16le",
			&format!("--rate={r}"),
			&format!("--channels={c}"),
			"--client-name=Music",
		]
		.map(String::from)
		.to_vec(),
		["aplay", "-q", "-f", "S16_LE", "-r", &r, "-c", &c]
			.map(String::from)
			.to_vec(),
	];
	tries.iter().find_map(|t| {
		let mut c = Command::new(&t[0])
			.args(&t[1..])
			.env("PIPEWIRE_PROPS", "{ application.name = Music }")
			.stdin(Stdio::piped())
			.stdout(Stdio::null())
			.stderr(Stdio::null())
			.spawn()
			.ok()?;
		let sound = c.stdin.take()?;
		Some(Box::new(Program(c, sound)) as Box<dyn Speaker>)
	})
}
#[cfg(not(test))]
use output as speaker;
#[cfg(test)]
use pretend::speaker;

/// Plays one file to its end, from now on or once it is told to. Gives back what was asked meanwhile that ends it.
fn one(
	file: &Path,
	mut paused: bool,
	state: &Mutex<State>,
	todo: &Receiver<Do>,
) -> Result<Option<Do>, String> {
	let bad = |_| "This song can't be played.".to_string();
	let f = std::fs::File::open(file).map_err(|_| "The song's file is gone.".to_string())?;
	let mss = MediaSourceStream::new(Box::new(f), Default::default());
	let mut hint = Hint::new();
	if let Some(e) = file.extension().and_then(|e| e.to_str()) {
		hint.with_extension(e);
	}
	let probed = symphonia::default::get_probe()
		.format(
			&hint,
			mss,
			&FormatOptions {
				enable_gapless: true,
				..Default::default()
			},
			&MetadataOptions::default(),
		)
		.map_err(bad)?;
	let mut format = probed.format;
	let track = format
		.tracks()
		.iter()
		.find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
		.ok_or("There is no sound in this file.")?
		.clone();
	let p = &track.codec_params;
	let rate = p.sample_rate.unwrap_or(44100);
	let channels = p.channels.map(|c| c.count()).unwrap_or(2);
	let len = match (p.n_frames, p.time_base) {
		(Some(n), Some(tb)) => {
			let t = tb.calc_time(n);
			t.seconds as f64 + t.frac
		}
		(Some(n), None) => n as f64 / rate as f64,
		_ => 0.0,
	};
	let mut decoder = symphonia::default::get_codecs()
		.make(p, &DecoderOptions::default())
		.map_err(bad)?;
	let mut out = speaker(rate, channels)
		.ok_or("No way to play sound was found: install PipeWire or PulseAudio.")?;
	set(state, |s| (s.loading, s.len) = (false, len));
	let mut played = 0u64;
	let mut buf: Option<SampleBuffer<i16>> = None;
	let end = loop {
		// Between pieces: what was asked.
		let asked = if paused {
			todo.recv().ok()
		} else {
			todo.try_recv().ok()
		};
		match asked {
			Some(Do::Pause(p)) => {
				paused = p;
				set(state, |s| s.playing = !p);
				continue;
			}
			Some(Do::Seek(t)) => {
				let to = SeekTo::Time {
					time: Time::new(t as u64, t.fract()),
					track_id: Some(track.id),
				};
				if let Ok(s) = format.seek(SeekMode::Coarse, to) {
					decoder.reset();
					played = s.actual_ts;
					if let Some(tb) = p.time_base {
						let t = tb.calc_time(s.actual_ts);
						played = ((t.seconds as f64 + t.frac) * rate as f64) as u64;
					}
					// In a pause nothing else would tell where that is.
					set(state, |s| s.pos = played as f64 / rate as f64);
				}
				continue;
			}
			Some(other) => break Some(other),
			None if paused => break Some(Do::Stop),
			None => {}
		}
		let packet = match format.next_packet() {
			Ok(p) => p,
			Err(_) => break None,
		};
		if packet.track_id() != track.id {
			continue;
		}
		let Ok(audio) = decoder.decode(&packet) else {
			continue;
		};
		let spec = *audio.spec();
		let b = buf.get_or_insert_with(|| SampleBuffer::new(audio.capacity() as u64, spec));
		if b.capacity() < audio.capacity() * spec.channels.count() {
			*b = SampleBuffer::new(audio.capacity() as u64, spec);
		}
		b.copy_interleaved_ref(audio);
		let bytes: Vec<u8> = b.samples().iter().flat_map(|v| v.to_le_bytes()).collect();
		if out.play(&bytes).is_err() {
			out.end(true);
			return Err("The sound stopped.".into());
		}
		played += (b.samples().len() / channels.max(1)) as u64;
		set(state, |s| s.pos = played as f64 / rate as f64);
	};
	// Asked to stop or change: now, not after what is still buffered.
	out.end(end.is_some());
	Ok(end)
}

/// A loudspeaker nobody hears, for tests. It takes as long as a real one.
#[cfg(test)]
pub mod pretend {
	use super::*;
	use std::time::Instant;

	/// A song this long with nothing in it, as a WAV file.
	pub fn song(seconds: f64) -> Vec<u8> {
		const RATE: u32 = 8000;
		let bytes = (seconds * RATE as f64) as u32 * 2;
		let mut w = b"RIFF".to_vec();
		w.extend((36 + bytes).to_le_bytes());
		w.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
		w.extend(RATE.to_le_bytes());
		w.extend((RATE * 2).to_le_bytes());
		w.extend(b"\x02\0\x10\0data");
		w.extend(bytes.to_le_bytes());
		w.resize(w.len() + bytes as usize, 0);
		w
	}

	struct Silent {
		/// Bytes in a second.
		speed: usize,
	}
	impl Speaker for Silent {
		fn play(&mut self, sound: &[u8]) -> io::Result<()> {
			let t = sound.len() as f64 / self.speed as f64;
			std::thread::sleep(Duration::from_secs_f64(t));
			Ok(())
		}
		fn end(self: Box<Self>, _: bool) {}
	}
	pub(super) fn speaker(rate: u32, channels: usize) -> Option<Box<dyn Speaker>> {
		let speed = rate as usize * channels * 2;
		Some(Box::new(Silent { speed }))
	}
	/// Until the player of this test does that, but not for ever.
	pub fn until(what: &str, does: impl Fn(&State) -> bool) -> State {
		let start = Instant::now();
		loop {
			let s = state();
			if does(&s) {
				return s;
			}
			assert!(start.elapsed().as_secs() < 20, "never {what}: {s:?}");
			std::thread::sleep(Duration::from_millis(5));
		}
	}
	/// Longer than the player takes for anything that it does by itself.
	pub fn a_moment() {
		std::thread::sleep(Duration::from_millis(400));
	}
}

#[cfg(test)]
mod tests {
	use super::pretend::{a_moment, song, until};
	use super::*;
	use crate::services::tube;
	use crate::services::web::pretend as web;
	use serde_json::json;

	/// A folder with songs in it: their names, and how long they are.
	struct Songs(PathBuf, Vec<Song>);
	impl Drop for Songs {
		fn drop(&mut self) {
			let _ = std::fs::remove_dir_all(&self.0);
		}
	}
	fn songs(all: &[(&str, f64)]) -> Songs {
		static NEXT: AtomicU32 = AtomicU32::new(0);
		let n = NEXT.fetch_add(1, SeqCst);
		let d = std::env::temp_dir().join(format!("pshell-play-{}-{n}", std::process::id()));
		std::fs::create_dir_all(&d).unwrap();
		let one = |(name, long): &(&str, f64)| {
			let file = d.join(format!("{name}.wav"));
			std::fs::write(&file, song(*long)).unwrap();
			Song {
				title: name.to_string(),
				artist: String::new(),
				from: From::File(file),
			}
		};
		let list = all.iter().map(one).collect();
		Songs(d, list)
	}
	fn video(id: &str) -> Song {
		Song {
			title: id.into(),
			artist: String::new(),
			from: From::Tube(id.into()),
		}
	}
	/// A server for videos, and nobody else who changes it meanwhile.
	fn server(at: &str) -> std::sync::MutexGuard<'static, ()> {
		let alone = tube::ALONE.lock().unwrap_or_else(|e| e.into_inner());
		tube::set_server(at);
		alone
	}
	/// This video has its sound at this address.
	fn sound(server: &str, id: &str, at: &str) {
		let v = json!({"adaptiveFormats": [{"type": "audio/mp4; codecs=mp4a", "bitrate": 1, "url": at}]});
		web::says(&format!("{server}/api/v1/videos/{id}?"), v.to_string());
	}

	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn one_song_after_another() {
		let l = songs(&[("one", 0.4), ("two", 0.4)]);
		play(l.1.clone(), 0);
		let s = until("plays the first", |s| s.playing && s.len > 0.0);
		assert_eq!((s.at, s.len, s.loading), (0, 0.4, false));
		assert!(started());
		until("plays the second", |s| {
			s.playing && s.at == 1 && s.len > 0.0
		});
		let s = until("ends", |s| !s.playing);
		// The last one stays, to be played again.
		assert_eq!((s.at, s.pos, s.error.as_str()), (1, 0.0, ""));
		assert_eq!(s.song().unwrap().title, "two");
	}

	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn a_pause() {
		let l = songs(&[("long", 60.0)]);
		play(l.1.clone(), 0);
		until("plays", |s| s.pos > 0.0);
		pause(true);
		let s = until("is silent", |s| !s.playing);
		a_moment();
		assert_eq!(state().pos, s.pos);
		pause(false);
		let s = until("goes on", |n| n.playing && n.pos > s.pos);
		assert!(s.pos < 20.0, "from where it was: {}", s.pos);
	}

	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn to_another_second() {
		let l = songs(&[("long", 60.0), ("next", 60.0)]);
		play(l.1.clone(), 0);
		until("plays", |s| s.pos > 0.0);
		seek(40.0);
		let s = until("is there", |s| s.pos >= 39.0);
		assert!(s.pos < 50.0 && s.playing);
		seek(5.0);
		until("is back", |s| s.pos < 20.0);
		seek(59.7);
		until("goes on with the next", |s| s.at == 1);
	}

	/// They see where they went, not only once it plays again.
	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn to_another_second_in_a_pause() {
		let l = songs(&[("long", 60.0)]);
		play(l.1.clone(), 0);
		until("plays", |s| s.pos > 0.0);
		pause(true);
		until("is silent", |s| !s.playing);
		seek(30.0);
		a_moment();
		let s = state();
		assert!((29.0..31.0).contains(&s.pos) && !s.playing, "{}", s.pos);
	}

	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn forward_and_back() {
		let l = songs(&[("a", 60.0), ("b", 60.0), ("c", 60.0)]);
		play(l.1.clone(), 1);
		let at = |n: usize| until("changes", |s| s.at == n && s.pos > 0.0);
		at(1);
		skip(1);
		at(2);
		// There is nothing after the last one, or before the first.
		skip(1);
		at(2);
		skip(-2);
		at(0);
		skip(-1);
		at(0);
		pause(true);
		until("is silent", |s| !s.playing);
		skip(1);
		assert!(at(1).playing, "who asks for another song wants to hear it");
		stop();
		until("has nothing", |s| s.queue.is_empty() && !s.playing);
	}

	/// The button for it is still there, in Music, in the quick settings and on a headset.
	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn play_again_once_it_is_over() {
		let l = songs(&[("short", 0.4)]);
		play(l.1.clone(), 0);
		until("plays", |s| s.pos > 0.0);
		until("ends", |s| !s.playing);
		pause(true);
		seek(0.1);
		a_moment();
		assert!(!state().playing);
		pause(false);
		until("plays again", |s| s.playing && s.pos > 0.0);
	}

	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn a_song_that_cannot_be_played() {
		let l = songs(&[("noise", 0.4)]);
		let From::File(file) = &l.1[0].from else {
			unreachable!()
		};
		std::fs::write(file, "no song").unwrap();
		play(l.1.clone(), 0);
		let s = until("says why", |s| !s.error.is_empty());
		assert_eq!(s.error, "This song can't be played.");
		assert!(!s.playing && !s.loading);
		std::fs::remove_file(file).unwrap();
		play(l.1.clone(), 0);
		until("says why", |s| s.error == "The song's file is gone.");
		// It is there again, such as on a memory card.
		std::fs::write(file, song(60.0)).unwrap();
		pause(false);
		let s = until("plays", |s| s.playing && s.pos > 0.0);
		assert_eq!(s.error, "");
	}

	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn a_song_from_the_web() {
		let _alone = server("https://song.test");
		sound("https://song.test", "web_1", "/sound/web_1");
		web::says("https://song.test/sound/web_1", song(60.0));
		let _ = std::fs::remove_file(cache().join("web_1.m4a"));
		play(vec![video("web_1")], 0);
		until("plays", |s| s.playing && s.pos > 0.0);
		// From here the second time.
		stop();
		until("has nothing", |s| s.queue.is_empty());
		web::fails("https://song.test/", 6);
		play(vec![video("web_1")], 0);
		until("plays again", |s| s.playing && s.pos > 0.0);
		assert_eq!(web::asked("https://song.test/sound/web_1").len(), 1);
		// Another one isn't here.
		play(vec![video("web_2")], 0);
		let s = until("says why", |s| !s.error.is_empty());
		assert!(s.error.contains("could not be resolved"), "{}", s.error);
		sound("https://song.test", "web_3", "/sound/web_3");
		web::refuses("https://song.test/sound/web_3", 403, "no");
		play(vec![video("web_3")], 0);
		until("says why", |s| {
			s.error == "The song couldn't be downloaded."
		});
		let here = std::fs::read_dir(cache()).unwrap().flatten();
		let mut here = here.map(|f| f.file_name().into_string().unwrap());
		assert!(!here.any(|f| f.starts_with("web_3")), "no part of it stays");
	}

	/// A large one, on a slow network. Nobody has to wait for it when they changed their mind.
	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn another_song_while_one_loads() {
		let _alone = server("https://slow.test");
		web::waits("https://slow.test/api/v1/videos/slow_1");
		sound("https://slow.test", "slow_2", "/sound/slow_2");
		web::waits("https://slow.test/sound/slow_2");
		let l = songs(&[("here", 60.0)]);
		for id in ["slow_1", "slow_2"] {
			let _ = std::fs::remove_file(cache().join(format!("{id}.m4a")));
			play(vec![video(id), l.1[0].clone()], 0);
			until("loads", |s| s.loading && s.song() == Some(&video(id)));
			a_moment();
			skip(1);
			until("plays the next", |s| s.at == 1 && s.playing && s.pos > 0.0);
			play(vec![video(id)], 0);
			until("loads", |s| s.loading);
			play(l.1.clone(), 0);
			until("plays another", |s| {
				s.song() == Some(&l.1[0]) && s.pos > 0.0
			});
			play(vec![video(id)], 0);
			until("loads", |s| s.loading);
			stop();
			until("has nothing", |s| s.queue.is_empty() && !s.loading);
		}
		// What was left doesn't come back when it is here at last.
		sound("https://slow.test", "slow_1", "/sound/slow_1");
		web::says("https://slow.test/sound/", song(60.0));
		a_moment();
		assert!(!state().playing && state().queue.is_empty());
	}

	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn a_pause_while_it_loads() {
		let _alone = server("https://wait.test");
		sound("https://wait.test", "wait_1", "/sound/wait_1");
		web::waits("https://wait.test/sound/wait_1");
		let _ = std::fs::remove_file(cache().join("wait_1.m4a"));
		play(vec![video("wait_1")], 0);
		until("loads", |s| s.loading && s.playing);
		pause(true);
		until("shows that it won't start", |s| s.loading && !s.playing);
		web::says("https://wait.test/sound/wait_1", song(60.0));
		until("is here", |s| !s.loading && s.len > 0.0);
		a_moment();
		let s = state();
		assert!(!s.playing && s.pos == 0.0, "{s:?}");
		pause(false);
		until("plays", |s| s.playing && s.pos > 0.0);
	}

	/// The address comes from the server. It could be a file here, or something that `curl` takes for an option.
	#[test]
	#[cfg_attr(miri, ignore = "Too slow in Miri")]
	fn an_address_that_is_none() {
		let _alone = server("https://odd.test");
		for (id, at) in [("odd_1", "-Kodd.test"), ("odd_2", "file:///odd.test")] {
			sound("https://odd.test", id, at);
			play(vec![video(id)], 0);
			until("says why", |s| {
				s.song() == Some(&video(id)) && s.error == "The song couldn't be downloaded."
			});
			assert!(web::asked(at).is_empty(), "{at}");
		}
	}
}
