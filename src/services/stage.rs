// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the shell stands on: the files of the kernel, and threads. In a test it is a stage, with a home folder, a bus,
//! programs and a kernel that the test made up. Whatever it starts there sees the same.

use std::path::PathBuf;
use std::thread::JoinHandle;

/// Something in the system, by its whole path. In a test it is below the home folder.
pub fn root(path: &str) -> PathBuf {
	#[cfg(test)]
	return crate::native::storage::home().join(path.trim_start_matches('/'));
	#[cfg(not(test))]
	path.into()
}
/// Where the kernel tells of the device, such as `sys("class/net")`.
pub fn sys(what: &str) -> PathBuf {
	root("/sys").join(what)
}

/// Does something on a thread of its own.
pub fn aside<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> JoinHandle<T> {
	#[cfg(test)]
	let f = pretend::along(f);
	std::thread::spawn(f)
}

#[cfg(test)]
pub mod pretend {
	use crate::native::storage::HOME;
	#[cfg(target_os = "linux")]
	use crate::services::bus;
	use crate::services::programs::pretend as programs;

	/// The same, but on whichever thread it is done, that sees what this test made up.
	pub fn along<T>(f: impl FnOnce() -> T) -> impl FnOnce() -> T {
		let home = HOME.with_borrow(Clone::clone);
		#[cfg(target_os = "linux")]
		let bus = bus::here();
		let all = programs::here();
		move || {
			HOME.set(home);
			#[cfg(target_os = "linux")]
			bus.stay();
			all.stay();
			f()
		}
	}
}
