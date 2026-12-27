// SPDX-License-Identifier: AGPL-3.0-or-later
//! The mouse pointer in all its shapes: dark with a light edge, so that it is seen on everything.

use crate::draw::icons;
use crate::draw::surface::Surface;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    #[default]
    Arrow,
    /// Over something to press.
    Hand,
    /// Over text.
    Text,
    Cross,
    Move,
    Wait,
    No,
    /// To change a size: to the sides, up and down, and to the corners.
    Wide,
    High,
    /// From the top left to the bottom right, and from the bottom left to the top right.
    Falling,
    Rising,
    /// An app that hides it.
    Hidden,
}

const DOUBLE: &str = "M2.2 12 7 7.2v3.2h10V7.2l4.8 4.8-4.8 4.8v-3.2H7v3.2Z";

/// Its outline, how far it is turned, and the point that points, in 24ths.
fn outline(s: Shape) -> (&'static str, i32, (f32, f32)) {
    let middle = (12.0, 12.0);
    match s {
        Shape::Arrow => (
            "M5.2 2.8v16l4-3.7 2.5 5.9 2.8-1.2-2.5-5.8 5.4-.4Z",
            0,
            (5.2, 2.8),
        ),
        Shape::Hand => (
            "M8.6 3.6a1.6 1.6 0 0 1 3.2 0v6l5.4 1.1c1.2.3 2 1.4 1.8 2.6l-.7 5.2c-.2 1.5-1.5 2.6-3 2.6h-4c-.9 0-1.8-.4-2.4-1L4.2 15.3l.9-1c.4-.4 1-.6 1.6-.4l1.9.5Z",
            0,
            (10.2, 2.4),
        ),
        Shape::Text => (
            "M7.6 2.8h3.2l1.2.9 1.2-.9h3.2v2.1h-2.5l-.8.8v12.6l.8.8h2.5v2.1h-3.2l-1.2-.9-1.2.9H7.6v-2.1h2.5l.8-.8V5.7l-.8-.8H7.6Z",
            0,
            middle,
        ),
        Shape::Cross => (
            "M10.9 3h2.2v7.9H21v2.2h-7.9V21h-2.2v-7.9H3v-2.2h7.9Z",
            0,
            middle,
        ),
        Shape::Move => (
            "m12 1.8 3.8 3.9h-2.6v5.1h5.1V8.2l3.9 3.8-3.9 3.8v-2.6h-5.1v5.1h2.6L12 22.2l-3.8-3.9h2.6v-5.1H5.7v2.6L1.8 12l3.9-3.8v2.6h5.1V5.7H8.2Z",
            0,
            middle,
        ),
        Shape::Wait => (
            "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm0 3a6 6 0 0 1 6 6h-2.6A3.4 3.4 0 1 1 12 8.6Z",
            0,
            middle,
        ),
        Shape::No => (
            "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18Zm0 2.8c1.2 0 2.3.4 3.3 1L6.8 15.3A6.2 6.2 0 0 1 12 5.8Zm5.2 2.9a6.2 6.2 0 0 1-8.5 8.5Z",
            0,
            middle,
        ),
        Shape::Wide => (DOUBLE, 0, middle),
        Shape::High => (DOUBLE, 90, middle),
        Shape::Falling => (DOUBLE, 45, middle),
        Shape::Rising => (DOUBLE, -45, middle),
        Shape::Hidden => ("", 0, middle),
    }
}

thread_local! {
    static DRAWN: RefCell<HashMap<(Shape, i32), Surface>> = RefCell::default();
}

/// The picture of a pointer at `k` pixels per dp, and where in it is the point that points.
pub fn picture(shape: Shape, k: f32) -> (Surface, (i32, i32)) {
    // No larger than the 64 pixels that every display has room for.
    let px = ((26.0 * k).round() as i32).clamp(20, 64);
    let (path, turn, hot) = outline(shape);
    let pic = DRAWN.with_borrow_mut(|all| {
        let draw = || {
            let svg = format!(
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><g transform="rotate({turn} 12 12)" stroke-linejoin="round"><path d="{path}" fill="none" stroke="#000" stroke-opacity=".28" stroke-width="3.4"/><path d="{path}" fill="#12171c" stroke="#fff" stroke-width="1.7" paint-order="stroke"/></g></svg>"##
            );
            icons::svg(svg.as_bytes(), px).unwrap_or_else(|| Surface::new(px, px))
        };
        all.entry((shape, px)).or_insert_with(draw).clone()
    });
    let at = |v: f32| (v * px as f32 / 24.0).round() as i32;
    (pic, (at(hot.0), at(hot.1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_pointer_can_be_seen_but_the_hidden_one() {
        use Shape::*;
        for s in [
            Arrow, Hand, Text, Cross, Move, Wait, No, Wide, High, Falling, Rising,
        ] {
            let (p, hot) = picture(s, 1.0);
            let seen = p.px.iter().filter(|p| **p >> 24 > 200).count();
            assert!(seen > 30, "{s:?}: {seen}");
            assert!(p.bounds().has(hot.0 as f32, hot.1 as f32), "{s:?}");
        }
        assert!(picture(Hidden, 1.0).0.px.iter().all(|p| *p == 0));
        // The arrow points with its tip.
        let (p, hot) = picture(Arrow, 2.0);
        assert!(p.at(hot.0 + 2, hot.1 + 6) >> 24 > 200);
        assert_eq!(p.at(hot.0 + 12, hot.1), 0);
    }
}
