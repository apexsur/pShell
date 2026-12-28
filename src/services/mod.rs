// SPDX-License-Identifier: AGPL-3.0-or-later
//! What the device and its system services offer.

pub mod about;
pub mod camera;
pub mod finger;
pub mod line;
#[cfg(target_os = "linux")]
pub mod media;
pub mod mixer;
#[cfg(target_os = "linux")]
pub mod modem;
pub mod player;
pub mod sounds;
#[cfg(target_os = "linux")]
pub mod status;
#[cfg(target_os = "linux")]
pub mod system;
pub mod tube;
pub mod usage;
pub mod wifi;
