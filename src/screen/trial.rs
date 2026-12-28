// SPDX-License-Identifier: AGPL-3.0-or-later
//! Pictures of the desktop with real apps in it, without a display. On Linux, `--picture` can start apps with the
//! step `run COMMAND`, to see how they and their themes look and behave.

use crate::launcher::{Launcher, Mouse};

#[derive(Default)]
pub struct Trial {
    #[cfg(target_os = "linux")]
    server: Option<super::wl::Server>,
}

#[cfg(target_os = "linux")]
impl Trial {
    pub fn run(&mut self, l: &mut Launcher, command: &str) -> Result<(), String> {
        let argv: Vec<String> = command.split_whitespace().map(String::from).collect();
        let Some(name) = argv.first() else {
            return Err("run what?".into());
        };
        if self.server.is_none() {
            let area = super::session::area_of(l);
            let mut s = super::wl::Server::new(l.w, l.h, l.scale(), area)?;
            s.s.set_desktop(true, l.desk_bar());
            self.server = Some(s);
            crate::apps::theming::follow(&l.cfg);
            // The files are written on a thread.
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
        let app = crate::apps::App {
            id: name.rsplit('/').next().unwrap_or(name).into(),
            name: name.clone(),
            icon: String::new(),
            glyph: String::new(),
            color: None,
            env: crate::apps::theming::env(),
            argv,
            ..Default::default()
        };
        let s = self.server.as_mut().ok_or("no server")?;
        s.open(&app).map_err(|e| format!("{command}: {e}"))
    }

    pub fn obey(&mut self, acts: Vec<Mouse>) {
        if let Some(s) = &mut self.server {
            s.s.obey(acts);
        }
    }

    /// One frame. True when apps are there, which need real time.
    pub fn paint(&mut self, l: &mut Launcher) -> bool {
        use super::wl::News;
        use crate::launcher::Action;
        let Some(s) = &mut self.server else {
            l.desk_paint(&[], &mut |_, _, _| {});
            return false;
        };
        s.read();
        for a in l.actions() {
            match a {
                Action::Key(code, v) => s.s.hard_key(code, v),
                Action::Type(k) => s.s.typed(k),
                Action::Launch(a) => {
                    if let Err(e) = s.open(&a) {
                        eprintln!("{}: {e}", a.argv[0]);
                    }
                }
                _ => {}
            }
        }
        for n in s.s.news() {
            match n {
                News::Carry(t) => l.desk_carry(t),
                News::Stretch(t, edges) => l.desk_stretch(t, edges),
                News::Keys(on) => l.desk_wants_keys(on),
                n => eprintln!("{n:?}"),
            }
        }
        l.desk_windows(s.s.windows());
        s.s.obey(l.desk_orders());
        l.desk_windows(s.s.windows());
        let damage = s.s.take_damage();
        l.desk_paint(&damage, &mut |on, r, what| s.s.draw_show(on, r, what));
        s.s.frames_done();
        s.flush();
        true
    }

    /// What the server knows about each window, in words.
    pub fn list(&self) {
        for w in self.server.iter().flat_map(|s| s.s.windows()) {
            eprintln!(
                "{} \"{}\" ({}) {}x{} at {},{}{}{}{}{}",
                w.task,
                w.title,
                w.class,
                w.rect.w,
                w.rect.h,
                w.rect.x,
                w.rect.y,
                if w.bar {
                    ", our title bar"
                } else {
                    ", its own title bar"
                },
                if w.max { ", maximised" } else { "" },
                if w.front { ", in front" } else { "" },
                if w.parent != 0 { ", a dialog" } else { "" },
            );
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl Trial {
    pub fn run(&mut self, _: &mut Launcher, _: &str) -> Result<(), String> {
        Err("other apps only run on Linux".into())
    }
    pub fn obey(&mut self, _: Vec<Mouse>) {}
    pub fn paint(&mut self, l: &mut Launcher) -> bool {
        l.desk_paint(&[], &mut |_, _, _| {});
        false
    }
    pub fn list(&self) {}
}
