// SPDX-License-Identifier: AGPL-3.0-or-later
//! Asks the web. `curl` does it, so the shell needs no library of its own. Tests never get out of here: a pretend web
//! answers them, see `pretend`.

use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::Duration;

/// An address may come from a server, and `curl` takes much more than those: files on this device, and options.
fn web(url: &str) -> bool {
	url.starts_with("https://") || url.starts_with("http://")
}
/// What is at an address, with the status on a line of its own at the end.
pub fn ask(url: &str) -> io::Result<Output> {
	if !web(url) {
		return Err(io::ErrorKind::InvalidInput.into());
	}
	how::ask(url)
}
/// Puts what is at an address into a file, until nobody waits for it any more. Whether that worked.
pub fn save(url: &str, to: &Path, seconds: u32, gone: &AtomicBool) -> bool {
	web(url) && how::save(url, to, seconds, gone)
}

#[cfg(test)]
use pretend as how;
#[cfg(not(test))]
use real as how;

mod real {
	use super::*;

	pub fn ask(url: &str) -> io::Result<Output> {
		Command::new("curl")
			.args([
				"-sSL",
				"--max-time",
				"12",
				"--connect-timeout",
				"5",
				"--write-out",
				"\n%{http_code}",
				"--proto",
				"=http,https",
				"--proto-redir",
				"=http,https",
				"-H",
				"Accept: application/json",
				"--url",
				url,
			])
			.stdin(Stdio::null())
			.stderr(Stdio::null())
			.output()
	}
	pub fn save(url: &str, to: &Path, seconds: u32, gone: &AtomicBool) -> bool {
		let c = Command::new("curl")
			.args([
				"-fsSL",
				"--proto",
				"=http,https",
				"--proto-redir",
				"=http,https",
				"--max-time",
				&seconds.to_string(),
				"-o",
			])
			.arg(to)
			.args(["--url", url])
			.stdin(Stdio::null())
			.stderr(Stdio::null())
			.spawn();
		let Ok(mut c) = c else {
			return false;
		};
		loop {
			match c.try_wait() {
				Ok(Some(s)) => return s.success(),
				Ok(None) if !gone.load(Relaxed) => std::thread::sleep(Duration::from_millis(50)),
				_ => {
					let _ = c.kill();
					let _ = c.wait();
					return false;
				}
			}
		}
	}
}

/// The web of the tests. It has nothing in it until one of them puts something there, under an address that no other
/// test uses.
#[cfg(test)]
pub mod pretend {
	use super::*;
	use std::os::unix::process::ExitStatusExt;
	use std::process::ExitStatus;
	use std::sync::{Condvar, Mutex};
	use std::time::Instant;

	#[derive(Clone)]
	enum Page {
		/// The status, and what is there.
		Says(u16, Vec<u8>),
		/// Nothing came, and `curl` ended with this number: 6 without a network, 28 when it took too long.
		Fails(i32),
		/// It doesn't answer until it gets another page.
		Waits,
	}
	#[derive(Default)]
	struct Web {
		pages: Vec<(String, Page)>,
		asked: Vec<String>,
	}
	static WEB: Mutex<Web> = Mutex::new(Web {
		pages: vec![],
		asked: vec![],
	});
	static NEWS: Condvar = Condvar::new();

	fn put(part: &str, page: Page) {
		let mut web = WEB.lock().unwrap();
		web.pages.retain(|p| p.0 != part);
		web.pages.push((part.into(), page));
		NEWS.notify_all();
	}
	/// From now on this is what there is at every address with this in it.
	pub fn says(part: &str, page: impl Into<Vec<u8>>) {
		put(part, Page::Says(200, page.into()));
	}
	pub fn refuses(part: &str, status: u16, page: &str) {
		put(part, Page::Says(status, page.into()));
	}
	pub fn fails(part: &str, code: i32) {
		put(part, Page::Fails(code));
	}
	pub fn waits(part: &str) {
		put(part, Page::Waits);
	}
	/// The addresses with this in them that were asked for, the newest last.
	pub fn asked(part: &str) -> Vec<String> {
		let web = WEB.lock().unwrap();
		let mut all = web.asked.clone();
		all.retain(|a| a.contains(part));
		all
	}

	fn at(url: &str, gone: &AtomicBool) -> Page {
		let start = Instant::now();
		let mut web = WEB.lock().unwrap();
		web.asked.push(url.into());
		loop {
			let found = web.pages.iter().rev().find(|p| url.contains(&p.0));
			match found.map(|p| p.1.clone()) {
				None => return Page::Fails(6),
				Some(Page::Waits) if gone.load(Relaxed) => return Page::Fails(1),
				Some(Page::Waits) => {
					let late = start.elapsed().as_secs() >= 60;
					assert!(!late, "nobody told what is at {url}");
					web = NEWS.wait_timeout(web, Duration::from_millis(50)).unwrap().0;
				}
				Some(p) => return p,
			}
		}
	}
	pub fn ask(url: &str) -> io::Result<Output> {
		let (code, stdout) = match at(url, &AtomicBool::new(false)) {
			Page::Says(status, mut page) => {
				page.extend(format!("\n{status}").into_bytes());
				(0, page)
			}
			Page::Fails(code) => (code, vec![]),
			Page::Waits => unreachable!(),
		};
		Ok(Output {
			status: ExitStatus::from_raw(code << 8),
			stdout,
			stderr: vec![],
		})
	}
	/// What a program says that asks the web by itself. Its page is at its name, a space and what it was asked.
	pub fn program(name: &str, what: &str) -> Output {
		let (code, stdout) = match at(&format!("{name} {what}"), &AtomicBool::new(false)) {
			Page::Says(_, page) => (0, page),
			_ => (1, vec![]),
		};
		Output {
			status: ExitStatus::from_raw(code << 8),
			stdout,
			stderr: vec![],
		}
	}
	pub fn save(url: &str, to: &Path, _: u32, gone: &AtomicBool) -> bool {
		match at(url, gone) {
			Page::Says(200, page) => std::fs::write(to, page).is_ok(),
			_ => false,
		}
	}
}

/// The real one, asked for something on this computer.
#[cfg(test)]
mod tests {
	use super::*;
	use std::io::{Read, Write};
	use std::net::TcpListener;

	static NO: AtomicBool = AtomicBool::new(false);

	/// Answers so many questions with this, and gives back what was asked.
	fn server(times: usize, answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
		let l = TcpListener::bind("127.0.0.1:0").unwrap();
		let at = format!("http://{}", l.local_addr().unwrap());
		let job = move || {
			let mut asked = String::new();
			for _ in 0..times {
				let (mut s, _) = l.accept().unwrap();
				let mut b = [0; 4096];
				while !asked.ends_with("\r\n\r\n") {
					let n = s.read(&mut b).unwrap();
					assert!(n > 0);
					asked += std::str::from_utf8(&b[..n]).unwrap();
				}
				s.write_all(answer.as_bytes()).unwrap();
				asked += "\n";
			}
			asked
		};
		(at, std::thread::spawn(job))
	}
	fn curl() -> bool {
		let there = Command::new("curl").arg("-V").output().is_ok();
		if !there {
			eprintln!("skipped: no curl");
		}
		there
	}

	#[test]
	#[cfg_attr(miri, ignore = "Miri can't start programs")]
	fn a_page_with_its_status() {
		if !curl() {
			return;
		}
		let (at, asked) = server(
			1,
			"HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
		);
		let o = real::ask(&format!("{at}/a?b=c%20d")).unwrap();
		assert!(o.status.success());
		assert_eq!(o.stdout, b"{}\n404");
		let asked = asked.join().unwrap();
		assert!(asked.starts_with("GET /a?b=c%20d HTTP/1.1\r\n"), "{asked}");
		assert!(asked.contains("Accept: application/json\r\n"), "{asked}");
	}
	#[test]
	#[cfg_attr(miri, ignore = "Miri can't start programs")]
	fn a_page_as_a_file() {
		if !curl() {
			return;
		}
		let f = std::env::temp_dir().join(format!("pshell-web-{}", std::process::id()));
		let ok = "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nsound";
		assert!(real::save(&server(1, ok).0, &f, 10, &NO));
		assert_eq!(std::fs::read(&f).unwrap(), b"sound");
		std::fs::remove_file(&f).unwrap();
		// What isn't there leaves no file with the words of the error in it.
		let gone = "HTTP/1.1 404 Not Found\r\nContent-Length: 2\r\nConnection: close\r\n\r\nno";
		assert!(!real::save(&server(1, gone).0, &f, 10, &NO));
		assert!(!f.exists());
	}
	/// A song that nobody waits for any more doesn't take the network from the next one.
	#[test]
	#[cfg_attr(miri, ignore = "Miri can't start programs")]
	fn a_file_nobody_waits_for() {
		if !curl() {
			return;
		}
		let l = TcpListener::bind("127.0.0.1:0").unwrap();
		let at = format!("http://{}", l.local_addr().unwrap());
		let f = std::env::temp_dir().join(format!("pshell-gone-{}", std::process::id()));
		static GONE: AtomicBool = AtomicBool::new(false);
		let to = f.clone();
		let save = std::thread::spawn(move || real::save(&at, &to, 60, &GONE));
		// It has asked, and hears nothing.
		let (mut s, _) = l.accept().unwrap();
		GONE.store(true, Relaxed);
		assert!(!save.join().unwrap() && !f.exists());
		let mut rest = vec![];
		s.read_to_end(&mut rest).unwrap();
	}
	/// Anything else is no address, such as an option for `curl`.
	#[test]
	fn an_address_begins_with_http() {
		for bad in [
			"",
			"-V",
			"--config=x",
			"file:///etc/passwd",
			"ftp://a.test",
			"a.test",
		] {
			assert!(ask(bad).is_err(), "{bad}");
			assert!(pretend::asked(bad).iter().all(|a| a != bad), "{bad}");
		}
		assert!(ask("http://nobody.test").is_ok() && ask("https://nobody.test").is_ok());
	}
	/// A server may name an address that is a file on this device.
	#[test]
	#[cfg_attr(miri, ignore = "Miri can't start programs")]
	fn only_the_web_is_asked() {
		if !curl() {
			return;
		}
		let here = std::env::temp_dir().join(format!("pshell-here-{}", std::process::id()));
		let copy = here.with_extension("copy");
		std::fs::write(&here, "mine").unwrap();
		let url = format!("file://{}", here.display());
		let o = real::ask(&url).unwrap();
		assert!(!o.status.success() && !o.stdout.starts_with(b"mine"));
		assert!(!real::save(&url, &copy, 10, &NO) && !copy.exists());
		std::fs::remove_file(&here).unwrap();
	}
}
