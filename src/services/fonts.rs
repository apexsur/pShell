// SPDX-License-Identifier: AGPL-3.0-or-later
//! The font of the shell, when somebody chose one.
//!
//! The kit takes Inter, or what is like it, and looks into the folder that `PSHELL_FONTS` names before all others.
//! So a chosen font lies there under Inter's names.

use crate::native::storage::{own, xdg};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// A family, and its files for normal, medium and strong text. One may be used for several.
#[derive(Clone, Debug, PartialEq)]
pub struct Family {
    pub name: String,
    pub files: [PathBuf; 3],
}
const NAMES: [&str; 3] = [
    "Inter-Regular.otf",
    "Inter-Medium.otf",
    "Inter-SemiBold.otf",
];
const VAR: &str = "PSHELL_FONTS";

fn folder() -> PathBuf {
    own(xdg("XDG_CACHE_HOME", ".cache")).join("font")
}

/// Says where to look. Only at the very start: other threads may read the environment.
pub fn begin() {
    if std::env::var_os(VAR).is_none() {
        // SAFETY: called before there is any other thread.
        unsafe { std::env::set_var(VAR, folder()) }
    }
}

/// The families that are installed and have letters for reading, by name.
pub fn installed() -> Vec<Family> {
    let o = Command::new("fc-list")
        .args([
            "--format",
            "%{file}\t%{family[0]}\t%{weight}\t%{slant}\t%{width}\t%{index}\n",
            ":lang=en:scalable=true:color=false",
        ])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    o.map(|o| families(&String::from_utf8_lossy(&o.stdout)))
        .unwrap_or_default()
}
fn families(list: &str) -> Vec<Family> {
    let mut all: std::collections::BTreeMap<String, Vec<(f32, PathBuf)>> = Default::default();
    for l in list.lines() {
        let [file, family, weight, slant, width, index] = l.split('\t').collect::<Vec<_>>()[..]
        else {
            continue;
        };
        // One that holds all weights says "[0 210]", and shows its normal one.
        let first = |t: &str| {
            let t = t.trim_start_matches('[');
            t.split([' ', ']']).next()?.parse::<f32>().ok()
        };
        let varies = weight.starts_with('[');
        let Some(weight) = first(weight) else {
            continue;
        };
        let wide = first(width).unwrap_or(100.0);
        // The kit only finds the first one in a file with several.
        let usable = [".ttf", ".otf", ".ttc"]
            .iter()
            .any(|e| file.to_lowercase().ends_with(e))
            && index.parse::<u32>().is_ok_and(|i| i & 0xffff == 0)
            && !family.is_empty()
            && !family.starts_with('.');
        if usable && slant == "0" && (varies || wide == 100.0) {
            let weight = if varies { 80.0 } else { weight };
            (all.entry(family.into()).or_default()).push((weight, file.into()));
        }
    }
    let one = |(name, files): (String, Vec<(f32, PathBuf)>)| {
        // As fontconfig counts: 80 is normal, 100 medium, 180 half bold and 200 bold.
        let near = |to: f32, from: f32, until: f32| {
            (files.iter())
                .filter(|f| (from..=until).contains(&f.0))
                .min_by(|a, b| (a.0 - to).abs().total_cmp(&(b.0 - to).abs()))
                .map(|f| f.1.clone())
        };
        let normal = near(80.0, 70.0, 100.0)?;
        Some(Family {
            files: [
                normal.clone(),
                near(100.0, 90.0, 110.0).unwrap_or(normal.clone()),
                near(180.0, 150.0, 210.0).unwrap_or(normal),
            ],
            name,
        })
    };
    all.into_iter().filter_map(one).collect()
}

/// Puts a family where the kit finds it, or takes the last one away. The letters have to be loaded again after it.
pub fn choose(f: Option<&Family>) -> Result<(), String> {
    put(&folder(), f).map_err(|e| format!("The font couldn't be set: {e}"))
}
fn put(dir: &Path, f: Option<&Family>) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    for (i, n) in NAMES.iter().enumerate() {
        let to = dir.join(n);
        match std::fs::remove_file(&to) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        if let Some(f) = f {
            // Never something that can't be read: then nothing at all could be written.
            std::fs::File::open(&f.files[i])?;
            std::os::unix::fs::symlink(&f.files[i], to)?;
        }
    }
    Ok(())
}

/// At the start: the folder may have been cleaned, the font removed, or the settings may be from elsewhere.
pub fn settle(name: &str) {
    let dir = folder();
    let there = |n: &str| std::fs::File::open(dir.join(n)).is_ok();
    let good = NAMES.iter().filter(|n| there(n)).count();
    if name.is_empty() {
        if good > 0 {
            let _ = choose(None);
        }
    } else if good < NAMES.len() {
        let all = installed();
        if let Err(e) = choose(all.iter().find(|f| f.name == name)) {
            eprintln!("{e}");
            let _ = choose(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_and_their_weights() {
        let l = "/f/Lato-Regular.ttf\tLato\t80\t0\t100\t0
/f/Lato-Bold.ttf\tLato\t200\t0\t100\t0
/f/Lato-Italic.ttf\tLato\t80\t100\t100\t0
/f/Lato-Black.ttf\tLato\t210\t0\t100\t0
/f/Cantarell-VF.otf\tCantarell\t[0 205]\t0\t100\t0
/f/Narrow.ttf\tNarrow\t80\t0\t75\t0
/f/Thin.ttf\tOnly thin\t0\t0\t100\t0
/f/Many.ttc\tSecond\t80\t0\t100\t1
/f/old.pfb\tOld\t80\t0\t100\t0
nonsense";
        let got = families(l);
        let names: Vec<_> = got.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["Cantarell", "Lato"]);
        let f = |n: &str| PathBuf::from(format!("/f/{n}"));
        assert_eq!(got[0].files, [(); 3].map(|_| f("Cantarell-VF.otf")));
        assert_eq!(
            got[1].files,
            [
                f("Lato-Regular.ttf"),
                f("Lato-Regular.ttf"),
                f("Lato-Bold.ttf")
            ]
        );
    }

    #[test]
    fn a_chosen_font_lies_where_it_is_found() {
        let d = std::env::temp_dir().join(format!("pshell-font-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let file = d.join("A.ttf");
        std::fs::write(&file, "x").unwrap();
        let mut f = Family {
            name: "A".into(),
            files: [(); 3].map(|_| file.clone()),
        };
        let to = d.join("to");
        put(&to, Some(&f)).unwrap();
        assert_eq!(std::fs::read(to.join(NAMES[2])).unwrap(), b"x");
        f.files[0] = d.join("gone");
        assert!(put(&to, Some(&f)).is_err());
        put(&to, None).unwrap();
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0);
        std::fs::remove_dir_all(d).unwrap();
    }
}
