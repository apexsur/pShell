// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the status bar shows, read from the kernel.

/// How full the battery is, and whether it charges.
pub fn battery() -> Option<(u8, bool)> {
    for e in std::fs::read_dir("/sys/class/power_supply").ok()?.flatten() {
        let read = |f: &str| {
            std::fs::read_to_string(e.path().join(f))
                .unwrap_or_default()
                .trim()
                .to_owned()
        };
        if read("type") == "Battery" && read("scope") != "Device" {
            return Some((read("capacity").parse().ok()?, read("status") == "Charging"));
        }
    }
    None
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
}
