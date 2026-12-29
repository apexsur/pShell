// SPDX-License-Identifier: AGPL-3.0-or-later
//! The sensor for the light around, and a backlight that follows it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::time::Duration;

/// A file with the light, and how many lux one of its numbers is.
struct Sensor {
    file: PathBuf,
    scale: f32,
}
fn number(p: &Path) -> Option<f32> {
    std::fs::read_to_string(p).ok()?.trim().parse().ok()
}
impl Sensor {
    /// In a folder like `/sys/bus/iio/devices`. Drivers give lux, or a raw number and what to multiply it by.
    fn find(dir: &Path) -> Option<Sensor> {
        let mut all: Vec<_> = std::fs::read_dir(dir).ok()?.flatten().collect();
        all.sort_by_key(|e| e.path());
        all.iter().map(|e| e.path()).find_map(|d| {
            ["in_illuminance", "in_illuminance0"].iter().find_map(|n| {
                let file = d.join(format!("{n}_input"));
                if number(&file).is_some() {
                    return Some(Sensor { file, scale: 1.0 });
                }
                let file = d.join(format!("{n}_raw"));
                number(&file)?;
                let scale = number(&d.join(format!("{n}_scale")));
                Some(Sensor {
                    file,
                    scale: scale.filter(|s| *s > 0.0).unwrap_or(1.0),
                })
            })
        })
    }
    fn lux(&self) -> Option<f32> {
        Some(number(&self.file)?.max(0.0) * self.scale)
    }
}

/// How bright the screen should be, from 0 to 1. Eyes see steps of light as many times more, not as so much more:
/// about a sixth at night, half in a room and all of it in the sun.
fn level(lux: f32) -> f32 {
    (0.12 + 0.22 * (1.0 + lux).log10()).min(1.0)
}
const LEAST: f32 = 0.03;

struct Shared {
    on: AtomicBool,
    /// How much brighter than [`level`] somebody wants it, and where the slider was put: the bits of numbers.
    bias: AtomicU32,
    asked: AtomicU32,
}
const NOTHING: u32 = u32::MAX;

pub struct Eye(Arc<Shared>);
impl Eye {
    pub fn follow(&self, on: bool) {
        self.0.on.store(on, Relaxed);
    }
    /// The slider was moved: that is how it should be in this light.
    pub fn corrected(&self, to: f32) {
        self.0.asked.store(to.to_bits(), Relaxed);
    }
    pub fn learned(&self, bias: f32) {
        self.0.bias.store(bias.to_bits(), Relaxed);
    }
    pub fn bias(&self) -> f32 {
        f32::from_bits(self.0.bias.load(Relaxed))
    }
}

/// What it thinks between two looks.
#[derive(Default)]
struct Mind {
    /// The light, without what only passes by. None before the first look.
    lux: Option<f32>,
    /// Where the backlight is on its way to, while it is.
    to: Option<f32>,
}
impl Mind {
    /// Another look, half a second after the last. `now` is how bright the screen is.
    fn looks(&mut self, lux: f32, bias: f32, now: f32) {
        let old = self.lux.unwrap_or(lux);
        // Into the dark it goes slower than into the light, as eyes do.
        let part = if lux > old { 0.4 } else { 0.15 };
        let smooth = ((1.0 + old).ln() * (1.0 - part) + (1.0 + lux).ln() * part).exp() - 1.0;
        self.lux = Some(smooth);
        let want = (level(smooth) + bias).clamp(LEAST, 1.0);
        // Not for every shadow.
        if self.to.is_some() || (want - now).abs() > 0.06 {
            self.to = Some(want);
        }
    }
    /// A twentieth of a second further: how bright it is then, if that is something else.
    fn steps(&mut self, now: f32) -> Option<f32> {
        let to = self.to?;
        if (to - now).abs() < 0.012 {
            self.to = None;
            return None;
        }
        Some(now + (to - now).clamp(-0.012, 0.012))
    }
}

/// Follows the light with this backlight: its file, and the largest number there. None without a sensor.
pub fn watch(light: Option<(PathBuf, f32)>) -> Option<Eye> {
    if cfg!(feature = "nested") {
        return None;
    }
    let (file, max) = light?;
    let s = Sensor::find(Path::new("/sys/bus/iio/devices"))?;
    s.lux()?;
    let shared = Arc::new(Shared {
        on: AtomicBool::new(false),
        bias: AtomicU32::new(0f32.to_bits()),
        asked: AtomicU32::new(NOTHING),
    });
    let mine = shared.clone();
    std::thread::spawn(move || {
        let (mut mind, mut count) = (Mind::default(), 0);
        let mut now = None;
        loop {
            // Only while it moves does it have to be smooth.
            let quick = mind.to.is_some();
            std::thread::sleep(Duration::from_millis(if quick { 50 } else { 500 }));
            if !mine.on.load(Relaxed) {
                (mind, now) = (Mind::default(), None);
                mine.asked.store(NOTHING, Relaxed);
                continue;
            }
            let asked = mine.asked.swap(NOTHING, Relaxed);
            if asked != NOTHING {
                let v = f32::from_bits(asked);
                if let Some(lux) = mind.lux {
                    let bias = (v - level(lux)).clamp(-0.7, 0.7);
                    mine.bias.store(bias.to_bits(), Relaxed);
                }
                (mind.to, now) = (None, None);
                continue;
            }
            count = if quick { (count + 1) % 10 } else { 0 };
            // Its own count is finer than the steps of some backlights.
            let is = match now.filter(|_| quick) {
                Some(n) => n,
                None => match number(&file) {
                    Some(n) => (n / max).clamp(0.0, 1.0),
                    None => continue,
                },
            };
            if count == 0
                && let Some(lux) = s.lux()
            {
                mind.looks(lux, f32::from_bits(mine.bias.load(Relaxed)), is);
            }
            now = mind.steps(is);
            if let Some(v) = now {
                let n = (v * max).round().max(1.0) as u32;
                if let Err(e) = std::fs::write(&file, format!("{n}")) {
                    eprintln!("brightness: {e}");
                    mind.to = None;
                    std::thread::sleep(Duration::from_secs(10));
                }
            }
        }
    });
    Some(Eye(shared))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_finds_the_sensor_and_what_its_numbers_mean() {
        let d = std::env::temp_dir().join(format!("pshell-eye-{}", std::process::id()));
        let one = |n: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(d.join(n)).unwrap();
            for (f, t) in files {
                std::fs::write(d.join(n).join(f), t).unwrap();
            }
        };
        one("iio:device0", &[("in_accel_x_raw", "12")]);
        assert!(Sensor::find(&d).is_none());
        let raw = [
            ("in_illuminance_raw", "200\n"),
            ("in_illuminance_scale", "0.5\n"),
        ];
        one("iio:device1", &raw);
        assert_eq!(Sensor::find(&d).unwrap().lux(), Some(100.0));
        one("iio:device1", &[("in_illuminance_input", "90\n")]);
        assert_eq!(Sensor::find(&d).unwrap().lux(), Some(90.0));
        std::fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn it_follows_slowly_and_not_every_shadow() {
        assert!(level(0.0) < 0.2 && (0.5..0.8).contains(&level(200.0)) && level(20000.0) == 1.0);
        let (mut m, mut now) = (Mind::default(), level(200.0));
        let run = |m: &mut Mind, lux: f32, seconds: usize, now: &mut f32| {
            let mut most: f32 = 0.0;
            for i in 0..seconds * 20 {
                if i % 10 == 0 {
                    m.looks(lux, 0.0, *now);
                }
                if let Some(v) = m.steps(*now) {
                    most = most.max((v - *now).abs());
                    *now = v;
                }
            }
            most
        };
        // A hand over it for a moment.
        run(&mut m, 200.0, 2, &mut now);
        let was = now;
        run(&mut m, 150.0, 1, &mut now);
        assert_eq!(now, was);
        // Out into the sun, and into the dark: never at once.
        assert!(run(&mut m, 30000.0, 20, &mut now) < 0.013 && now > 0.95);
        run(&mut m, 0.0, 1, &mut now);
        assert!(now > 0.7);
        run(&mut m, 0.0, 60, &mut now);
        assert!((now - level(0.0)).abs() < 0.07, "{now}");
    }
}
