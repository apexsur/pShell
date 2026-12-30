// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the device and its system services offer.

pub mod about;
pub mod alarms;
pub mod blue;
pub mod boards;
pub mod bus;
pub mod camera;
pub mod finger;
pub mod fonts;
pub mod line;
#[cfg(target_os = "linux")]
pub mod media;
pub mod mixer;
#[cfg(target_os = "linux")]
pub mod modem;
pub mod mtp;
pub mod player;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod portal;
pub mod programs;
pub mod qr;
pub mod sounds;
pub mod stage;
#[cfg(any(target_os = "linux", test))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub mod status;
#[cfg(target_os = "linux")]
pub mod system;
pub mod tray;
pub mod tube;
pub mod usage;
pub mod usb;
pub mod web;
pub mod wifi;
pub mod words;
