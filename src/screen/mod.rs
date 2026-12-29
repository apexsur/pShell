// SPDX-License-Identifier: AGPL-3.0-or-later
//! The real screen: display, touch, rotation and the windows of other apps.

#[cfg(any(target_os = "linux", test))]
mod backlight;
#[cfg(target_os = "linux")]
mod demo;
pub mod eye;
#[cfg(target_os = "linux")]
mod gpu;
#[cfg(target_os = "linux")]
mod kms;
#[cfg(all(target_os = "linux", feature = "nested"))]
mod nest;
#[cfg(target_os = "linux")]
mod plugs;
#[cfg(target_os = "linux")]
mod pool;
pub(crate) mod screenshot;
#[cfg(target_os = "linux")]
pub mod session;
#[cfg(target_os = "linux")]
pub mod touch;
pub mod trial;
pub mod turn;
#[cfg(target_os = "linux")]
pub mod wl;
