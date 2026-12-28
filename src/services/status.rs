// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the status bar shows, read from the kernel.

use std::path::{Path, PathBuf};

const SUPPLIES: &str = "/sys/class/power_supply";
/// After the charger came or went, how long it is believed over a battery that says otherwise.
const BELIEVED: f64 = 15.0;
/// When to ask the battery again after that. The last one is when it decides again.
const AGAIN: [f64; 5] = [1.0, 3.0, 6.0, 12.0, BELIEVED];

/// Whether the charger is in. Many batteries notice that seconds later than the charger does.
pub struct Power {
    dir: PathBuf,
    /// Whether a charger gave power when last seen.
    outside: Option<bool>,
    /// When it came or went, while it is believed over the battery.
    turned: Option<f64>,
    /// Since when the battery is asked more often, and how often it was.
    asks: Option<(f64, usize)>,
}
impl Default for Power {
    fn default() -> Power {
        Power::of(SUPPLIES.into())
    }
}
impl Power {
    fn of(dir: PathBuf) -> Power {
        Power {
            dir,
            outside: None,
            turned: None,
            asks: None,
        }
    }

    /// Whether the battery should be asked now, `t` in seconds. Reads only the chargers, as a battery may take long
    /// to answer. `news` is when the kernel said something; not every driver does.
    pub fn due(&mut self, t: f64, news: bool) -> bool {
        let now = online(&self.dir).unwrap_or(false);
        let turned = self.outside.replace(now).is_some_and(|was| was != now);
        if turned {
            (self.turned, self.asks) = (Some(t), Some((t, 0)));
        } else if news && self.asks.is_none() {
            self.asks = Some((t, 0));
        }
        let mut due = turned || news;
        if let Some((since, n)) = &mut self.asks {
            while AGAIN.get(*n).is_some_and(|s| t >= *since + s) {
                *n += 1;
                due = true;
            }
            if *n == AGAIN.len() {
                self.asks = None;
            }
        }
        due
    }

    /// How full the battery is, and whether the charger is in.
    pub fn battery(&mut self, t: f64) -> Option<(u8, bool)> {
        let (level, status) = gauge(&self.dir)?;
        let outside = online(&self.dir);
        let says = match status.as_str() {
            "Charging" | "Full" => Some(true),
            "Discharging" => Some(false),
            // Held at a limit, it takes nothing although the charger is in.
            _ => None,
        };
        let there = outside.unwrap_or(false);
        // Without a charger to compare with, only time tells.
        if outside.is_some() && says == Some(there) {
            (self.turned, self.asks) = (None, None);
        }
        let believed = self.turned.is_some_and(|s| t < s + BELIEVED);
        let plugged = match says {
            Some(says) if !believed => says,
            _ => there,
        };
        Some((level, plugged))
    }
}

fn read(dir: &Path, file: &str) -> String {
    let all = std::fs::read_to_string(dir.join(file)).unwrap_or_default();
    all.trim().to_owned()
}
/// Batteries or chargers, but not those of a mouse or a pen.
fn supplies(dir: &Path, batteries: bool) -> impl Iterator<Item = PathBuf> {
    let all = std::fs::read_dir(dir).into_iter().flatten().flatten();
    all.map(|e| e.path()).filter(move |p| {
        (read(p, "type") == "Battery") == batteries && read(p, "scope") != "Device"
    })
}
/// Whether any charger gives power, when there is one that can tell.
fn online(dir: &Path) -> Option<bool> {
    supplies(dir, false)
        .map(|p| read(&p, "online"))
        .filter(|v| !v.is_empty())
        .map(|v| v != "0")
        .reduce(|a, b| a | b)
}
/// How full the first battery that answers is, and what it does.
fn gauge(dir: &Path) -> Option<(u8, String)> {
    supplies(dir, true).find_map(|p| Some((read(&p, "capacity").parse().ok()?, read(&p, "status"))))
}

/// How well the wireless network is heard, 1 to 4, when a card is connected to one.
pub fn wifi() -> Option<u8> {
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default();
    let card = std::fs::read_dir("/sys/class/net")
        .ok()?
        .flatten()
        .find(|e| {
            read(e.path().join("uevent")).contains("DEVTYPE=wlan")
                && read(e.path().join("operstate")).trim() == "up"
        })?;
    let all = read("/proc/net/wireless".into());
    // Not every kernel says how well. Then it is just there.
    Some(wifi_level(&all, &card.file_name().to_string_lossy()).unwrap_or(4))
}
/// From /proc/net/wireless: "wlan0: 0000   54.  -56.  -256  0 ...", where the third is the strength in dBm.
fn wifi_level(all: &str, card: &str) -> Option<u8> {
    let line = all
        .lines()
        .find_map(|l| l.trim().strip_prefix(card)?.strip_prefix(':'))?;
    let dbm: f32 = line
        .split_whitespace()
        .nth(2)?
        .trim_end_matches('.')
        .parse()
        .ok()?;
    // Some drivers count from 0 to 255 instead.
    let dbm = if dbm > 63.0 { dbm - 256.0 } else { dbm };
    Some(match dbm {
        d if d >= 0.0 => return None,
        d if d >= -58.0 => 4,
        d if d >= -68.0 => 3,
        d if d >= -78.0 => 2,
        _ => 1,
    })
}

/// Counts what goes over the network.
#[derive(Default)]
pub struct Traffic(Option<(u64, f64)>);

impl Traffic {
    /// Bytes a second since the last time, when there was one. `t` is in seconds.
    pub fn speed(&mut self, t: f64) -> Option<f64> {
        let now = net_bytes();
        let (was, at) = self.0.replace((now, t))?;
        Some(now.saturating_sub(was) as f64 / (t - at).max(0.5))
    }
}

/// Bytes gone in and out of every network but the loopback, since the start.
fn net_bytes() -> u64 {
    std::fs::read_to_string("/proc/net/dev")
        .unwrap_or_default()
        .lines()
        .skip(2)
        .filter_map(|l| l.split_once(':'))
        .filter(|(name, _)| name.trim() != "lo")
        .map(|(_, n)| {
            let n: Vec<u64> = n
                .split_whitespace()
                .filter_map(|x| x.parse().ok())
                .collect();
            n.first().copied().unwrap_or(0) + n.get(8).copied().unwrap_or(0)
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bench(PathBuf);
    impl Bench {
        fn new(name: &str) -> Bench {
            let top =
                std::env::temp_dir().join(format!("pshell-power-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&top);
            Bench(top)
        }
        fn put(&self, name: &str, all: &[(&str, &str)]) {
            std::fs::create_dir_all(self.0.join(name)).unwrap();
            for (f, v) in all {
                std::fs::write(self.0.join(name).join(f), format!("{v}\n")).unwrap();
            }
        }
        fn usb(&self, online: &str) {
            self.put("usb", &[("type", "USB"), ("online", online)]);
        }
        fn bat(&self, status: &str) {
            self.put(
                "bat",
                &[("type", "Battery"), ("capacity", "40"), ("status", status)],
            );
        }
        fn power(&self) -> Power {
            Power::of(self.0.clone())
        }
    }
    impl Drop for Bench {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    /// A second of the shell: what the sign shows, and whether the battery was asked.
    fn second(p: &mut Power, t: f64, news: bool, sign: &mut bool) -> bool {
        let due = p.due(t, news);
        if due {
            *sign = p.battery(t).unwrap().1;
        }
        due
    }

    #[test]
    fn the_charger_is_in_or_not() {
        let b = Bench::new("plain");
        b.put(
            "mouse",
            &[("type", "Battery"), ("scope", "Device"), ("capacity", "5")],
        );
        for (status, online, plugged) in [
            ("Charging", "1", true),
            ("Discharging", "0", false),
            // The cable is in but gives too little.
            ("Discharging", "1", false),
            ("Not charging", "1", true),
            ("Not charging", "0", false),
            ("Full", "1", true),
            ("Unknown", "0", false),
        ] {
            b.usb(online);
            b.bat(status);
            let is = b.power().battery(0.0);
            assert_eq!(is, Some((40, plugged)), "{status} {online}");
        }
        // A gauge that doesn't answer.
        b.put("bat", &[("capacity", "")]);
        assert_eq!(b.power().battery(0.0), None);
    }

    #[test]
    fn a_late_battery_does_not_hold_up_the_sign() {
        // With and without word from the kernel, in both directions.
        for news in [true, false] {
            for (to, was, late) in [("1", false, "Charging"), ("0", true, "Discharging")] {
                let b = Bench::new(&format!("late-{news}-{to}"));
                b.usb(if was { "1" } else { "0" });
                b.bat(if was { "Charging" } else { "Discharging" });
                let (mut p, mut sign) = (b.power(), was);
                assert!(!second(&mut p, 0.0, false, &mut sign));
                b.usb(to);
                let mut asked = 0;
                for i in 0..30 {
                    if i == 8 {
                        b.bat(late);
                    }
                    let t = 1.0 + i as f64;
                    asked += second(&mut p, t, news && i == 0, &mut sign) as i32;
                    assert_eq!(sign, !was, "{news} {to} after {i} s");
                }
                // At once, after 1, 3, 6 and 12 s. Then both agree, so not again.
                assert_eq!(asked, 5);
            }
        }
    }

    #[test]
    fn a_weak_cable_is_no_charger_for_long() {
        let b = Bench::new("weak");
        b.usb("0");
        b.bat("Discharging");
        let (mut p, mut sign) = (b.power(), false);
        second(&mut p, 0.0, false, &mut sign);
        b.usb("1");
        for i in 0..40 {
            second(&mut p, 1.0 + i as f64, false, &mut sign);
            assert_eq!(sign, i < 15, "after {i} s");
        }
        assert!(p.asks.is_none());
    }

    #[test]
    fn without_a_charger_to_ask_the_battery_decides() {
        let b = Bench::new("none");
        b.bat("Discharging");
        let (mut p, mut sign) = (b.power(), false);
        second(&mut p, 0.0, false, &mut sign);
        // The kernel says something, and the battery knows what 4 s later.
        for i in 0..20 {
            if i == 4 {
                b.bat("Charging");
            }
            second(&mut p, 1.0 + i as f64, i == 0, &mut sign);
            assert_eq!(sign, i >= 6, "after {i} s");
        }
    }

    #[test]
    fn how_well_wifi_is_heard() {
        let head = "Inter-| sta-|   Quality        |   Discarded packets\n face | tus | link level noise |\n";
        let at = |line: &str| wifi_level(&format!("{head}{line}\n"), "wlan0");
        assert_eq!(
            at(" wlan0: 0000   70.  -40.  -256        0      0      0      0     12        0"),
            Some(4)
        );
        assert_eq!(
            at(" wlan0: 0000   44.  -66.  -256        0      0      0      0     12        0"),
            Some(3)
        );
        assert_eq!(
            at(" wlan0: 0000   30.  -90.  -256        0      0      0      0     12        0"),
            Some(1)
        );
        assert_eq!(
            at(" wlan0: 0000   30.  181.  161.        0      0      0      0     12        0"),
            Some(2)
        );
        assert_eq!(
            at(" wlan0: 0000    0     0     0        0      0      0      0     12        0"),
            None
        );
        assert_eq!(
            at(" wlan1: 0000   70.  -40.  -256        0      0      0      0     12        0"),
            None
        );
    }

    /// Pull the cable and put it back meanwhile: `SECONDS=60 cargo test with_a_battery -- --ignored --nocapture`.
    #[test]
    #[ignore = "needs a battery"]
    fn with_a_battery_the_sign_follows_the_cable() {
        let long: u32 = std::env::var("SECONDS").map_or(3, |s| s.parse().unwrap());
        let (mut p, mut sign) = (Power::default(), None);
        for t in 0..long {
            if p.due(t.into(), false) || t % 10 == 0 {
                sign = p.battery(t.into());
            }
            let (level, status) = gauge(&p.dir).expect("no battery");
            eprintln!(
                "{t} s: shows {sign:?}, charger {:?}, battery {level} {status}",
                online(&p.dir)
            );
            assert!(sign.is_some());
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    }
}
