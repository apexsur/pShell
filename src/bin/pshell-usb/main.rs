// SPDX-License-Identifier: AGPL-3.0-or-later
//! pshell-usb: the one part of pShell that runs as root. It can do a single thing: add a music player (MTP) to the USB
//! gadget the system already has, and take it away again. The D-Bus call `Start` has no parameters. It gives the caller
//! the open endpoints and a socket, and never sees a path or a file of theirs. When the socket ends, all is undone.
//!
//! `pshell-usb --restore` undoes what a crash left behind.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

mod ffs;
mod gadget;
#[cfg(target_os = "linux")]
mod service;

fn main() -> std::process::ExitCode {
    #[cfg(target_os = "linux")]
    let r = service::main();
    #[cfg(not(target_os = "linux"))]
    let r: Result<(), String> = Err("only on Linux".into());
    match r {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pshell-usb: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
