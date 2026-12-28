// SPDX-License-Identifier: AGPL-3.0-or-later
//! The light behind the panel, as the kernel's files show it.

use std::path::Path;

/// Where the kernel lists the backlights.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const ALL: &str = "/sys/class/backlight";

/// Turns every backlight in this folder on or off, and says whether any could be.
pub fn set(all: &Path, on: bool) -> bool {
    let mut any = false;
    for e in std::fs::read_dir(all).into_iter().flatten().flatten() {
        let d = e.path();
        any |= std::fs::write(d.join("bl_power"), if on { "0" } else { "4" }).is_ok();
        if on {
            visible(&d);
        }
    }
    any
}

/// Some drivers leave a brightness of 0 after sleep, which looks like off. Any other value is the user's.
fn visible(d: &Path) {
    let read = |name| -> Option<u32> {
        let s = std::fs::read_to_string(d.join(name)).ok()?;
        s.trim().parse().ok()
    };
    if read("brightness") == Some(0)
        && let Some(max) = read("max_brightness").filter(|m| *m > 0)
    {
        let v = (max as f32 * 0.4).round().max(1.0);
        if let Err(e) = std::fs::write(d.join("brightness"), format!("{v}")) {
            eprintln!("the backlight stays at 0: {e}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn place(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("pshell-light-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn add(all: &Path, name: &str, power: &str, now: &str, max: Option<&str>) {
        let d = all.join(name);
        std::fs::create_dir(&d).unwrap();
        // The kernel ends each with a new line.
        std::fs::write(d.join("bl_power"), format!("{power}\n")).unwrap();
        std::fs::write(d.join("brightness"), format!("{now}\n")).unwrap();
        if let Some(m) = max {
            std::fs::write(d.join("max_brightness"), format!("{m}\n")).unwrap();
        }
    }
    /// The power and the brightness.
    fn state(all: &Path, name: &str) -> (String, String) {
        let read = |f| std::fs::read_to_string(all.join(name).join(f)).unwrap();
        (
            read("bl_power").trim().into(),
            read("brightness").trim().into(),
        )
    }
    fn is(power: &str, now: &str) -> (String, String) {
        (power.into(), now.into())
    }

    #[test]
    fn dark_ones_become_visible() {
        let d = place("dark");
        add(&d, "phone", "4", "0", Some("2047"));
        add(&d, "tiny", "4", "0", Some("1"));
        assert!(set(&d, true));
        assert_eq!(state(&d, "phone"), is("0", "819"));
        assert_eq!(state(&d, "tiny"), is("0", "1"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_chosen_brightness_stays() {
        let d = place("kept");
        add(&d, "asleep", "4", "300", Some("2047"));
        add(&d, "on", "0", "1", Some("2047"));
        assert!(set(&d, true));
        assert_eq!(state(&d, "asleep"), is("0", "300"));
        assert_eq!(state(&d, "on"), is("0", "1"));
        // Going to sleep only turns the power off.
        assert!(set(&d, false));
        assert_eq!(state(&d, "asleep"), is("4", "300"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn several_and_one_without_a_maximum() {
        let d = place("several");
        add(&d, "a", "4", "0", None);
        add(&d, "b", "4", "0", Some("100"));
        add(&d, "c", "4", "70", Some("100"));
        assert!(set(&d, true));
        assert_eq!(state(&d, "a"), is("0", "0"));
        assert_eq!(state(&d, "b"), is("0", "40"));
        assert_eq!(state(&d, "c"), is("0", "70"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn none_or_not_writable() {
        let d = place("none");
        assert!(!set(&d.join("missing"), true));
        assert!(!set(&d, true));
        // Folders in place of the files can't be written, not even by root.
        std::fs::create_dir_all(d.join("a/bl_power")).unwrap();
        std::fs::create_dir_all(d.join("a/brightness")).unwrap();
        assert!(!set(&d, true));
        let _ = std::fs::remove_dir_all(&d);
    }
}
