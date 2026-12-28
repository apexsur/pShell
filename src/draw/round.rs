// SPDX-License-Identifier: AGPL-3.0-or-later
//! How round the shell's plates are: one setting for all of them, from square to very round.

use std::cell::Cell;

thread_local! {
    // Only the thread that draws the shell asks.
    static MUCH: Cell<f32> = const { Cell::new(1.0) };
}

/// `v` is the setting: 0 is square, 1 as it was drawn up.
pub fn set(v: f32) {
    MUCH.set(v.clamp(0.0, 1.6));
}

/// What becomes of a radius.
pub fn by(radius: f32) -> f32 {
    radius * MUCH.get()
}

/// The same for a plate of this height whose ends are half circles: they never get rounder than that.
pub fn end(h: i32) -> f32 {
    let most = h as f32 / 2.0;
    by(most).min(most)
}
