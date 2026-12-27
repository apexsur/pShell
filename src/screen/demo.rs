// SPDX-License-Identifier: AGPL-3.0-or-later
//! For `--demo` and `PSHELL_TALK`: a hand that moves by itself, and how long the frames take.

use crate::launcher::Touch;
use std::time::Instant;

/// A hand that shows everything once, to measure the frames.
pub struct Demo {
    pub steps: Vec<(f64, Touch, f32, f32)>,
    pub next: usize,
}

impl Demo {
    pub fn new(w: f32, h: f32) -> Demo {
        let mut steps = vec![];
        let mut t = 1.0;
        let mut swipe = |a: (f32, f32), b: (f32, f32), secs: f64, rest: f64| {
            steps.push((t, Touch::Down, a.0 * w, a.1 * h));
            let n = (secs * 80.0) as i32;
            for i in 1..=n {
                let k = i as f32 / n as f32;
                steps.push((
                    t + secs * k as f64,
                    Touch::Move,
                    (a.0 + (b.0 - a.0) * k) * w,
                    (a.1 + (b.1 - a.1) * k) * h,
                ));
            }
            steps.push((t + secs, Touch::Up, b.0 * w, b.1 * h));
            t += secs + rest;
        };
        for _ in 0..3 {
            swipe((0.55, 0.6), (0.55, 0.15), 0.25, 1.0); // the app list
            swipe((0.01, 0.8), (0.01, 0.35), 0.2, 1.5); // scroll
            swipe((0.01, 0.35), (0.01, 0.9), 0.15, 1.5);
            swipe((0.4, 0.04), (0.4, 0.7), 0.25, 1.0); // and down again
            swipe((0.8, 0.4), (0.3, 0.4), 0.2, 1.0); // pages
            swipe((0.3, 0.4), (0.8, 0.4), 0.2, 1.0);
            swipe((0.6, 0.4), (0.6, 0.4), 0.7, 0.8); // a menu
            swipe((0.02, 0.5), (0.02, 0.5), 0.05, 0.6);
        }
        steps.sort_by(|a, b| a.0.total_cmp(&b.0));
        Demo { steps, next: 0 }
    }
}

/// Measures while something moves.
#[derive(Default)]
pub struct Meter {
    /// Says what happens, as it does.
    pub talk: bool,
    on: bool,
    /// The number of the screen's refresh at the last frame, and how many went by from each to the next.
    seen: Option<u32>,
    steps: Vec<u32>,
    /// Milliseconds of work for each frame, and for each of a turn.
    work: Vec<f64>,
    spins: Vec<f64>,
}

impl Meter {
    pub fn new(talk: bool, demo: bool) -> Meter {
        Meter {
            talk,
            on: talk || demo,
            ..Meter::default()
        }
    }

    pub fn worked(&mut self, moving: bool, begin: Instant) {
        if moving && self.on {
            self.work.push(begin.elapsed().as_secs_f64() * 1000.0);
        } else {
            self.seen = None;
        }
    }

    /// The screen shows a frame, at its refresh with this number.
    pub fn flipped(&mut self, moving: bool, frame: u32) {
        if moving && self.on {
            if let Some(s) = self.seen {
                self.steps.push(frame.wrapping_sub(s));
            }
            self.seen = Some(frame);
        }
    }

    pub fn spun(&mut self, begin: Instant, done: bool) {
        self.spins.push(begin.elapsed().as_secs_f64() * 1000.0);
        if !done {
            return;
        }
        let spins = std::mem::take(&mut self.spins);
        if self.talk {
            eprintln!(
                "{} frames of turning, {:.1} ms each, {:.1} at most",
                spins.len(),
                spins.iter().sum::<f64>() / spins.len() as f64,
                spins.iter().fold(0.0, |a: f64, b| a.max(*b))
            );
        }
    }

    /// Prints it all, after this many seconds.
    pub fn report(&mut self, seconds: f64) {
        if self.steps.is_empty() || self.work.is_empty() {
            return;
        }
        self.work.sort_by(f64::total_cmp);
        let (n, all) = (self.steps.len(), self.steps.iter().sum::<u32>());
        let late = self.steps.iter().filter(|s| **s > 1).count();
        let mut c = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        // SAFETY: the kernel fills in the one struct given.
        unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut c) };
        let cpu = c.tv_sec as f64 + c.tv_nsec as f64 / 1e9;
        println!(
            "{n} frames in {all} refreshes of the screen: {:.1} of 60 fps, {late} late, worst {} refreshes",
            60.0 * n as f64 / all as f64,
            self.steps.iter().max().unwrap_or(&0)
        );
        println!(
            "work per frame: {:.2} ms usually, {:.2} ms at worst; {cpu:.1} s of processor time in {seconds:.1} s",
            self.work[self.work.len() / 2],
            self.work[self.work.len() - 1],
        );
        println!(
            "{}",
            std::fs::read_to_string("/proc/self/status")
                .unwrap_or_default()
                .lines()
                .filter(|l| l.starts_with("VmRSS") || l.starts_with("RssAnon"))
                .collect::<Vec<_>>()
                .join(" ")
        );
    }
}
