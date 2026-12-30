// SPDX-License-Identifier: AGPL-3.0-or-later
//! Other programs that the shell asks something, or that do something for it. A test has none of them: it says itself
//! what they answer. So nothing that a test does can remove a package, add an account or change the volume.

use std::io;
#[cfg(not(test))]
use std::io::Write;
#[cfg(not(test))]
use std::process::Stdio;
use std::process::{Command, Output};

/// Runs it until it ends. It gets `input`, if there is some.
#[cfg(not(test))]
pub fn output(c: &mut Command, input: &str) -> io::Result<Output> {
	if input.is_empty() {
		return c.output();
	}
	let mut child = c.stdin(Stdio::piped()).spawn()?;
	if let Some(mut i) = child.stdin.take() {
		let _ = i.write_all(input.as_bytes());
	}
	child.wait_with_output()
}
#[cfg(test)]
pub fn output(c: &mut Command, input: &str) -> io::Result<Output> {
	pretend::here().output(c, input)
}

/// Starts it, and nobody waits for it.
#[cfg(not(test))]
pub fn start(c: &mut Command) -> io::Result<()> {
	let nothing = Stdio::null;
	let mut child = c
		.stdin(nothing())
		.stdout(nothing())
		.stderr(nothing())
		.spawn()?;
	std::thread::spawn(move || child.wait());
	Ok(())
}
#[cfg(test)]
pub fn start(c: &mut Command) -> io::Result<()> {
	pretend::here().output(c, "").map(drop)
}

#[cfg(test)]
pub mod pretend {
	use super::*;
	use std::cell::RefCell;
	use std::os::unix::process::ExitStatusExt;
	use std::process::ExitStatus;
	use std::sync::{Arc, Mutex};

	/// What a program says when it ends: well, or with an error.
	pub type Said = Result<String, String>;
	type Answer = Arc<dyn Fn(&str, &str) -> Option<Said> + Send + Sync>;
	#[derive(Clone, Default)]
	pub struct Programs {
		answer: Option<Answer>,
		ran: Arc<Mutex<Vec<String>>>,
	}
	thread_local!(static HERE: RefCell<Programs> = RefCell::default());

	/// From now on this answers for all of them in this test. It gets the line that was run and its input, and says
	/// nothing for a program that isn't installed.
	pub fn answer(f: impl Fn(&str, &str) -> Option<Said> + Send + Sync + 'static) {
		HERE.set(Programs {
			answer: Some(Arc::new(f)),
			ran: Arc::default(),
		});
	}
	/// The lines that were run since the last time, except for those of programs that aren't there.
	pub fn ran() -> Vec<String> {
		std::mem::take(&mut *here().ran.lock().unwrap())
	}
	pub fn here() -> Programs {
		HERE.with_borrow(Clone::clone)
	}
	impl Programs {
		/// This thread belongs to the same test.
		pub fn stay(self) {
			HERE.set(self);
		}
		pub fn output(&self, c: &Command, input: &str) -> io::Result<Output> {
			let words = [c.get_program()].into_iter().chain(c.get_args());
			let words: Vec<_> = words.map(|w| w.to_string_lossy()).collect();
			let line = words.join(" ");
			let said = self.answer.as_ref().and_then(|a| a(&line, input));
			let said = said.ok_or(io::ErrorKind::NotFound)?;
			self.ran.lock().unwrap().push(line);
			let (code, out, err) = match said {
				Ok(out) => (0, out, String::new()),
				Err(err) => (1, String::new(), err),
			};
			Ok(Output {
				status: ExitStatus::from_raw(code << 8),
				stdout: out.into(),
				stderr: err.into(),
			})
		}
	}
}
