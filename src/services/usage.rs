// SPDX-License-Identifier: AGPL-3.0-or-later
//! How busy the device is, and with what, from procfs and sysfs.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Process {
	pub id: i32,
	pub name: String,
	/// Of one core, in hundredths.
	pub busy: f32,
	/// Bytes in memory.
	pub memory: u64,
	/// It belongs to this user.
	pub mine: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Usage {
	/// Of all cores together, 0 to 1.
	pub busy: f32,
	pub cores: usize,
	/// Used and all, in bytes.
	pub memory: (u64, u64),
	pub swap: (u64, u64),
	/// The warmest part, in degrees.
	pub heat: Option<f32>,
	pub all: Vec<Process>,
}

/// What was counted last, to tell what happened since.
pub struct Counter {
	/// The folder with `proc` and `sys` in it.
	root: PathBuf,
	/// Busy and all ticks.
	ticks: (u64, u64),
	each: HashMap<i32, u64>,
}
impl Default for Counter {
	fn default() -> Self {
		let root = PathBuf::from("/");
		#[cfg(test)]
		let root = ROOT.take().unwrap_or(root);
		Counter {
			root,
			ticks: (0, 0),
			each: HashMap::new(),
		}
	}
}
// Where the next counter of a test finds its kernel.
#[cfg(test)]
thread_local!(pub static ROOT: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) });

/// Busy and all ticks, and how many cores.
fn ticks(stat: &str) -> (u64, u64, usize) {
	let first = stat.lines().next().unwrap_or("");
	let n: Vec<u64> = (first.split_whitespace().skip(1).take(8))
		.filter_map(|v| v.parse().ok())
		.collect();
	let all = n.iter().sum::<u64>();
	// Waiting for a disk isn't work.
	let idle = n.get(3).unwrap_or(&0) + n.get(4).unwrap_or(&0);
	let core = |l: &&str| {
		l.strip_prefix("cpu")
			.is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit()))
	};
	(all - idle, all, stat.lines().filter(core).count().max(1))
}

/// Used and all of the memory, and of the swap.
fn memory(info: &str) -> ((u64, u64), (u64, u64)) {
	let of = |k: &str| {
		info.lines()
			.find_map(|l| l.strip_prefix(k)?.strip_prefix(':'))
			.and_then(|v| v.trim().trim_end_matches(" kB").parse::<u64>().ok())
			.unwrap_or(0)
			* 1024
	};
	let (all, swap) = (of("MemTotal"), of("SwapTotal"));
	(
		(all.saturating_sub(of("MemAvailable")), all),
		(swap.saturating_sub(of("SwapFree")), swap),
	)
}

/// Used and all of the memory.
pub fn memory_now() -> Option<(u64, u64)> {
	let m = memory(&std::fs::read_to_string("/proc/meminfo").ok()?).0;
	(m.1 > 0).then_some(m)
}

/// What the kernel says about one program. It cuts long names, also in the middle of a letter such as ä.
fn stat_of(p: &Path) -> String {
	let all = std::fs::read(p.join("stat")).unwrap_or_default();
	String::from_utf8_lossy(&all).into_owned()
}

/// The name, the ticks and the pages in memory. The name may have spaces and brackets of its own.
fn process(stat: &str) -> Option<(String, u64, u64)> {
	let (a, b) = (stat.find('(')?, stat.rfind(')')?);
	let rest: Vec<&str> = stat.get(b + 1..)?.split_whitespace().collect();
	let n = |i: usize| rest.get(i)?.parse::<u64>().ok();
	Some((stat.get(a + 1..b)?.to_owned(), n(11)? + n(12)?, n(21)?))
}

/// The warmest of the sensors that make sense.
fn heat(root: &Path) -> Option<f32> {
	std::fs::read_dir(root.join("sys/class/thermal"))
		.ok()?
		.flatten()
		.filter_map(|e| std::fs::read_to_string(e.path().join("temp")).ok())
		.filter_map(|t| Some(t.trim().parse::<f32>().ok()? / 1000.0))
		.filter(|t| (1.0..150.0).contains(t))
		.reduce(f32::max)
}

impl Counter {
	/// Looks at everything. Slow enough for a thread: a few milliseconds for each hundred processes.
	pub fn look(&mut self) -> Usage {
		let proc = self.root.join("proc");
		let read = |p: &str| std::fs::read_to_string(proc.join(p)).unwrap_or_default();
		let (busy, all, cores) = ticks(&read("stat"));
		let ((memory, swap), was) = (memory(&read("meminfo")), self.ticks);
		let past = all.saturating_sub(was.1);
		// SAFETY: both only read.
		let (page, me) = unsafe {
			(
				libc::sysconf(libc::_SC_PAGESIZE).max(1) as u64,
				libc::getuid(),
			)
		};
		let (mut list, mut each) = (vec![], HashMap::new());
		for e in std::fs::read_dir(&proc).into_iter().flatten().flatten() {
			use std::os::unix::fs::MetadataExt;
			let Some(id) = e.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else {
				continue;
			};
			let stat = stat_of(&e.path());
			let Some((name, t, pages)) = process(&stat) else {
				continue;
			};
			let new = self.each.get(&id).map_or(0, |o| t.saturating_sub(*o));
			each.insert(id, t);
			// Parts of the kernel have no memory of their own.
			if pages > 0 {
				list.push(Process {
					id,
					name,
					busy: if past == 0 {
						0.0
					} else {
						new as f32 * 100.0 * cores as f32 / past as f32
					},
					memory: pages * page,
					mine: e.metadata().is_ok_and(|m| m.uid() == me),
				});
			}
		}
		(self.ticks, self.each) = ((busy, all), each);
		Usage {
			busy: if past == 0 || was.1 == 0 {
				0.0
			} else {
				(busy.saturating_sub(was.0) as f32 / past as f32).min(1.0)
			},
			cores,
			memory,
			swap,
			heat: heat(&self.root),
			all: list,
		}
	}
}

/// Asks a program to end; `now` doesn't ask. Only one that is still the same: numbers are used again.
pub fn end(p: &Process, now: bool) -> bool {
	let stat = stat_of(Path::new(&format!("/proc/{}", p.id)));
	let same = process(&stat).is_some_and(|s| s.0 == p.name);
	let own = p.id <= 1 || p.id == std::process::id() as i32;
	let how = if now { libc::SIGKILL } else { libc::SIGTERM };
	// SAFETY: only sends a signal, to one process, which isn't this one.
	same && !own && unsafe { libc::kill(p.id, how) } == 0
}

#[cfg(test)]
mod tests {
	use super::*;

	#[test]
	fn what_the_kernel_says() {
		let stat = "cpu  100 0 50 800 50 0 0 0 0 0\ncpu0 1 2 3\ncpu1 1 2 3\nintr 5\n";
		assert_eq!(ticks(stat), (150, 1000, 2));
		let info =
			"MemTotal:       1000 kB\nMemFree: 1 kB\nMemAvailable:    400 kB\nSwapTotal: 0 kB\n";
		assert_eq!(memory(info), ((600 * 1024, 1000 * 1024), (0, 0)));
		let line =
			"42 (a (b) c) S 1 42 42 0 -1 4194560 1 0 0 0 7 5 0 0 20 0 1 0 100 1000000 250 184";
		assert_eq!(process(line), Some(("a (b) c".into(), 12, 250)));
		assert_eq!(process("nonsense"), None);
		assert_eq!(ticks(""), (0, 0, 1));
	}

	#[test]
	#[cfg_attr(miri, ignore = "Miri can't start programs")]
	#[cfg(target_os = "linux")]
	fn ends_only_what_it_was_told() {
		let mut child = std::process::Command::new("sleep")
			.arg("30")
			.spawn()
			.unwrap();
		let mut c = Counter::default();
		c.look();
		// On a busy computer, a program that has just started may not have any memory yet.
		let listed = |u: &Usage, id: u32| u.all.iter().find(|p| p.id == id as i32).cloned();
		let since = std::time::Instant::now();
		let u = loop {
			std::thread::sleep(std::time::Duration::from_millis(60));
			let u = c.look();
			if listed(&u, child.id()).is_some() || since.elapsed().as_secs() > 10 {
				break u;
			}
		};
		assert!(u.memory.1 > 0 && u.cores > 0 && (0.0..=1.0).contains(&u.busy));
		let find = |id: u32| {
			let now = || std::fs::read_to_string(format!("/proc/{id}/stat"));
			listed(&u, id).unwrap_or_else(|| panic!("{id} isn't listed: {:?}", now()))
		};
		assert!(!end(&find(std::process::id()), false), "not itself");
		let p = find(child.id());
		assert!(p.mine);
		assert!(!end(
			&Process {
				name: "other".into(),
				..p.clone()
			},
			false
		));
		assert!(end(&p, false));
		assert!(!child.wait().unwrap().success());
	}
}
