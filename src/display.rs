// SPDX-License-Identifier: AGPL-3.0-or-later
//! How large everything is drawn, and in which mode a display runs: what there is to choose from, and what becomes
//! of a choice. Without any hardware; `screen/kms.rs` does what is decided here.

use serde_json::{Map, Value, json};

/// The steps of the display size. One is as it was started, or as the screen's size suggests.
const STEPS: [f32; 5] = [0.8, 0.9, 1.0, 1.15, 1.3];
/// Our apps need this many dp, whichever way the device is held. See `Launcher::open_with`.
const LEAST: f32 = 310.0;
/// A new mode goes away again after this many seconds, unless somebody says that it can be seen.
pub const TRIAL: f64 = 15.0;

/// What Settings knows of the display.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Display {
	/// The steps that this screen has room for, and the one in use.
	pub sizes: Vec<f32>,
	pub size: f32,
	pub modes: Vec<Mode>,
	/// The one that was chosen, if any.
	pub mode: Option<Mode>,
	/// A mode was changed, and this many seconds are left to keep it.
	pub left: Option<u32>,
}

/// Size and refresh rate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mode {
	pub w: i32,
	pub h: i32,
	pub hz: u32,
}
impl Mode {
	/// As it is in the settings file.
	fn key(&self) -> String {
		format!("{}x{}@{}", self.w, self.h, self.hz)
	}
}
impl std::fmt::Display for Mode {
	fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
		write!(f, "{} × {}, {} Hz", self.w, self.h, self.hz)
	}
}

/// A mode as the display lists it.
#[derive(Clone, Copy, Debug)]
pub struct Listed {
	pub mode: Mode,
	/// Interlaced, or every line twice: never offered.
	pub odd: bool,
	pub preferred: bool,
}

/// The steps for a screen this large, with `k` pixels per dp by itself. Nothing gets so large that Settings no
/// longer fits, or smaller than apps can be drawn.
pub fn sizes(k: f32, w: i32, h: i32) -> Vec<f32> {
	let short = w.min(h) as f32;
	let fits = |s: &f32| match *s {
		s if s < 1.0 => k * s >= 1.0,
		s if s > 1.0 => short / (k * s) >= LEAST,
		_ => true,
	};
	STEPS.into_iter().filter(fits).collect()
}
/// The step nearest to what was saved, whatever that is.
pub fn size(saved: f32, k: f32, w: i32, h: i32) -> f32 {
	let far = |s: &f32| (s - saved).abs();
	let all = sizes(k, w, h).into_iter();
	all.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(1.0)
}

/// What there is to choose from, the largest first.
pub fn modes(all: &[Listed]) -> Vec<Mode> {
	let mut out: Vec<Mode> = vec![];
	for l in all {
		let m = l.mode;
		if !l.odd && m.w.min(m.h) as f32 >= LEAST && !out.contains(&m) {
			out.push(m);
		}
	}
	out.sort_by_key(|m| std::cmp::Reverse((m.w * m.h, m.w, m.hz)));
	out
}
/// Which mode to use: the one that was chosen, or the display's own when there is none, it is gone, or the display
/// has refused it.
pub fn choose(all: &[Listed], wish: Option<Mode>, refused: Option<Mode>) -> usize {
	let wish = wish.filter(|w| Some(*w) != refused);
	let own = all.iter().position(|l| l.preferred).unwrap_or(0);
	let same = |l: &Listed| !l.odd && Some(l.mode) == wish;
	// Two may look the same. The display's own is the better one then.
	if all.get(own).is_some_and(same) {
		return own;
	}
	all.iter().position(same).unwrap_or(own)
}

/// The mode that was chosen for this display.
pub fn wish(modes: &Value, display: &str) -> Option<Mode> {
	let (size, hz) = modes.get(display)?.as_str()?.split_once('@')?;
	let (w, h) = size.split_once('x')?;
	Some(Mode {
		w: w.parse().ok()?,
		h: h.parse().ok()?,
		hz: hz.parse().ok()?,
	})
}
/// The choices for all displays, with another one for this. None is automatic.
pub fn with(modes: &Value, display: &str, mode: Option<Mode>) -> Value {
	let mut all: Map<String, Value> = modes.as_object().cloned().unwrap_or_default();
	match mode {
		Some(m) => all.insert(display.into(), json!(m.key())),
		None => all.remove(display),
	};
	all.into()
}

/// A mode that was just chosen. It isn't saved until somebody confirms it, so that even a restart undoes it.
#[derive(Debug)]
pub struct Trial {
	pub display: String,
	pub modes: Value,
	pub until: f64,
}
impl Trial {
	/// The seconds that are left, or nothing when it is over.
	pub fn left(&self, t: f64) -> Option<u32> {
		(t < self.until).then(|| (self.until - t).ceil() as u32)
	}
	/// Whether this display shows something else: it refused the mode, or it isn't the one that was meant.
	pub fn failed(&self, display: &str, refused: Option<Mode>) -> bool {
		display != self.display || refused.is_some() && refused == wish(&self.modes, &self.display)
	}
}

/// What a monitor says about who made it and which one it is, from its EDID.
pub fn identity(edid: &[u8]) -> Option<String> {
	let id = edid.get(8..16).filter(|_| edid.starts_with(&[0, 0xff]))?;
	Some(id.iter().map(|b| format!("{b:02x}")).collect())
}

/// The biggest centered picture that fits a second screen without stretching it.
#[cfg(any(target_os = "linux", test))]
pub fn mirror_area((sw, sh): (i32, i32), (w, h): (i32, i32)) -> crate::draw::surface::Rect {
	let (dw, dh) = if i64::from(sw) * i64::from(h) <= i64::from(w) * i64::from(sh) {
		(
			((i64::from(sw) * i64::from(h) / i64::from(sh)) as i32).max(1),
			h,
		)
	} else {
		(
			w,
			((i64::from(sh) * i64::from(w) / i64::from(sw)) as i32).max(1),
		)
	};
	crate::draw::surface::Rect::new((w - dw) / 2, (h - dh) / 2, dw, dh)
}

/// Whether a monitor that came or went changes desktop mode, and whether it now owns that choice.
/// `had` and `now`: whether a monitor is here; `on`: the setting; `mine`: the monitor turned it on.
pub fn monitor_desktop(had: bool, now: bool, on: bool, mine: bool) -> (Option<bool>, bool) {
	if now && !had && !on {
		(Some(true), true)
	} else if !now && had && mine {
		(Some(false), false)
	} else {
		(None, mine)
	}
}

#[cfg(test)]
mod tests {
	use super::*;
	use crate::draw::surface::Rect;

	#[test]
	fn the_mirror_keeps_the_whole_picture() {
		let tv = (1920, 1080);
		assert_eq!(mirror_area((1080, 2400), tv), Rect::new(717, 0, 486, 1080));
		assert_eq!(mirror_area((2400, 1080), tv), Rect::new(0, 108, 1920, 864));
		assert_eq!(mirror_area((1280, 720), tv), Rect::new(0, 0, 1920, 1080));
	}

	#[test]
	fn a_monitor_turns_desktop_on_and_off() {
		assert_eq!(
			monitor_desktop(false, true, false, false),
			(Some(true), true)
		);
		assert_eq!(
			monitor_desktop(true, false, false, true),
			(Some(false), false)
		);
		// Already chosen, or turned off while it stayed.
		assert_eq!(monitor_desktop(false, true, true, false), (None, false));
		assert_eq!(monitor_desktop(true, true, false, false), (None, false));
		assert_eq!(monitor_desktop(true, false, true, false), (None, false));
	}

	fn listed(w: i32, h: i32, hz: u32) -> Listed {
		Listed {
			mode: Mode { w, h, hz },
			odd: false,
			preferred: false,
		}
	}
	/// As a television says it: its own first, some twice, some interlaced.
	fn television() -> Vec<Listed> {
		let mut all = vec![
			listed(1920, 1080, 60),
			listed(1920, 1080, 60),
			listed(1920, 1080, 50),
			listed(1920, 1080, 30),
			listed(1280, 720, 60),
			listed(3840, 2160, 30),
			listed(320, 200, 60),
		];
		all[0].preferred = true;
		all[3].odd = true;
		all
	}

	#[test]
	fn steps_leave_room_for_settings() {
		// An iPhone 5 with two pixels per dp, and the same without.
		assert_eq!(sizes(2.0, 640, 1136), [0.8, 0.9, 1.0]);
		assert_eq!(sizes(1.0, 320, 568), [1.0]);
		assert_eq!(sizes(1.0, 640, 1136), [1.0, 1.15, 1.3]);
		assert_eq!(sizes(3.0, 1080, 2400), [0.8, 0.9, 1.0, 1.15]);
		assert_eq!(sizes(2.0, 3840, 2160), STEPS);
		for (w, h) in [(320, 568), (640, 1136), (720, 1280), (1280, 800)] {
			for k in [1.0, 1.5, 2.0] {
				for s in sizes(k, w, h).into_iter().filter(|s| *s != 1.0) {
					let dp = w.min(h) as f32 / (k * s);
					assert!(k * s >= 1.0 && (s < 1.0 || dp >= LEAST), "{w}x{h} {k} {s}");
				}
			}
		}
	}
	#[test]
	fn saved_sizes_out_of_range() {
		let on_phone = |v| size(v, 2.0, 640, 1136);
		assert_eq!([0.0, -3.0, 0.8].map(on_phone), [0.8; 3]);
		assert_eq!([1.0, 1.3, 50.0, f32::INFINITY].map(on_phone)[..3], [1.0; 3]);
		assert_eq!(on_phone(0.88), 0.9);
		assert_eq!(size(50.0, 2.0, 3840, 2160), 1.3);
		assert_eq!(size(0.1, 1.0, 320, 568), 1.0);
	}

	#[test]
	fn modes_without_doubles_or_interlaced_ones() {
		let all: Vec<String> = modes(&television()).iter().map(|m| m.to_string()).collect();
		assert_eq!(
			all,
			[
				"3840 × 2160, 30 Hz",
				"1920 × 1080, 60 Hz",
				"1920 × 1080, 50 Hz",
				"1280 × 720, 60 Hz"
			]
		);
		assert_eq!(modes(&[listed(640, 1136, 60)]).len(), 1);
		assert!(modes(&[]).is_empty());
	}
	#[test]
	fn a_mode_that_is_gone_or_refused() {
		let all = television();
		let m = |w, h, hz| Some(Mode { w, h, hz });
		assert_eq!(choose(&all, None, None), 0);
		assert_eq!(choose(&all, m(1280, 720, 60), None), 4);
		assert_eq!(choose(&all, m(1920, 1080, 60), None), 0);
		// Gone, interlaced, or refused.
		assert_eq!(choose(&all, m(1024, 768, 60), None), 0);
		assert_eq!(choose(&all, m(1920, 1080, 30), None), 0);
		assert_eq!(choose(&all, m(1280, 720, 60), m(1280, 720, 60)), 0);
		assert_eq!(choose(&all, m(1280, 720, 60), m(3840, 2160, 30)), 4);
		// The display's own needn't be the first, and may not be marked at all.
		assert_eq!(choose(&all[1..], None, None), 0);
		let mut last = all.clone();
		(last[0].preferred, last[5].preferred) = (false, true);
		assert_eq!(choose(&last, None, None), 5);
	}
	#[test]
	fn each_display_has_its_own_mode() {
		let m = Mode {
			w: 1280,
			h: 720,
			hz: 60,
		};
		let one = with(&json!({}), "HDMI-A-1", Some(m));
		assert_eq!(one, json!({"HDMI-A-1": "1280x720@60"}));
		assert_eq!(wish(&one, "HDMI-A-1"), Some(m));
		assert_eq!(wish(&one, "DP-1"), None);
		assert_eq!(with(&one, "DP-1", None), one);
		assert_eq!(with(&one, "HDMI-A-1", None), json!({}));
		for bad in [
			json!("large"),
			json!("1x@"),
			json!("9999999999x1@60"),
			json!(3),
		] {
			assert_eq!(wish(&json!({ "DP-1": bad }), "DP-1"), None);
		}
		assert_eq!(wish(&json!(null), "DP-1"), None);
		let mut edid = vec![0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0];
		assert_eq!(identity(&edid), None);
		edid.extend([0x10, 0xac, 1, 2, 3, 4, 5, 6, 7]);
		assert_eq!(identity(&edid).as_deref(), Some("10ac010203040506"));
	}
	#[test]
	fn nobody_confirms_a_mode() {
		let (all, saved) = (television(), json!({"DP-1": "1920x1080@50"}));
		let m = Mode {
			w: 1280,
			h: 720,
			hz: 60,
		};
		let trial = Trial {
			display: "DP-1".into(),
			modes: with(&saved, "DP-1", Some(m)),
			until: 100.0 + TRIAL,
		};
		assert_eq!(trial.left(100.0), Some(15));
		assert_eq!(trial.left(114.5), Some(1));
		assert_eq!(choose(&all, wish(&trial.modes, "DP-1"), None), 4);
		assert!(!trial.failed("DP-1", None) && trial.failed("DP-1", Some(m)));
		assert!(trial.failed("HDMI-A-1", None));
		// Back to automatic is a choice as well.
		let own = Trial {
			modes: with(&saved, "DP-1", None),
			..trial
		};
		assert!(!own.failed("DP-1", None) && !own.failed("DP-1", Some(m)));
		let trial = own;
		// Over, and what is saved was never touched.
		assert_eq!(trial.left(115.0), None);
		assert_eq!(choose(&all, wish(&saved, "DP-1"), None), 2);
	}
}
