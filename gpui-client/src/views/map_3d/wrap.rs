//! Keeps a drag over the map going: a cursor that leaves the picture comes
//! back in on its other side, so that no edge ends the movement (issue 1031).
//!
//! GPUI has no pointer lock, but Windows lets a program place the cursor.
//! Wayland does not, so on Linux a drag goes on past the picture and ends at
//! the edge of the screen.

use gpui_kit::*;

/// How far inside the other edge the cursor comes back in, so that it is not
/// outside again right there.
#[cfg(any(windows, test))]
const INSET: f32 = 2.;

/// A jump this client made the cursor take, in window coordinates.
#[derive(Clone, Copy, Debug)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) struct Jump {
    from: Point<Pixels>,
    pub(super) to: Point<Pixels>,
}

impl Jump {
    /// Whether a reported position is from before the jump: still nearer to
    /// where the cursor left than to where it came back in. Read as a move,
    /// it would throw the map across the whole picture.
    pub(super) fn precedes(&self, position: Point<Pixels>) -> bool {
        let distance =
            |to: Point<Pixels>| f32::from(position.x - to.x).hypot(f32::from(position.y - to.y));
        distance(self.from) < distance(self.to)
    }
}

/// Where a cursor at the edge of `area` or past it comes back in, or `None`
/// while it is inside.
#[cfg(any(windows, test))]
fn reentry(position: Point<Pixels>, area: Bounds<Pixels>) -> Option<Point<Pixels>> {
    let side = |at: Pixels, start: Pixels, end: Pixels| {
        // Too narrow to come back in without leaving again.
        if end - start <= px(4. * INSET) {
            at
        } else if at <= start {
            end - px(INSET)
        } else if at >= end {
            start + px(INSET)
        } else {
            at
        }
    };
    let to = point(
        side(position.x, area.left(), area.right()),
        side(position.y, area.top(), area.bottom()),
    );
    (to != position).then_some(to)
}

/// Bring a cursor that has left `stage`, or reached the edge of the screen
/// inside it, back in on the other side. `scale` is the window's pixels per
/// coordinate. `None` when it did not have to move, or could not be.
#[cfg(windows)]
pub(super) fn carry_on(position: Point<Pixels>, stage: Bounds<Pixels>, scale: f32) -> Option<Jump> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetSystemMetrics, SetCursorPos, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
    };

    let cursor = || {
        let mut at = POINT::default();
        // SAFETY: `at` is a valid place for the position for the whole call.
        unsafe { GetCursorPos(&mut at) }.ok().map(|()| at)
    };
    // SAFETY: reads a number, and takes any index.
    let metric = |index| unsafe { GetSystemMetrics(index) };
    let before = cursor()?;
    // A window can hang over the edge of the screen, where the cursor stops
    // without ever leaving the picture.
    let screen = Bounds::from_corners(
        point(
            position.x + px((metric(SM_XVIRTUALSCREEN) - before.x) as f32 / scale),
            position.y + px((metric(SM_YVIRTUALSCREEN) - before.y) as f32 / scale),
        ),
        point(
            position.x
                + px(
                    (metric(SM_XVIRTUALSCREEN) + metric(SM_CXVIRTUALSCREEN) - 1 - before.x) as f32
                        / scale,
                ),
            position.y
                + px(
                    (metric(SM_YVIRTUALSCREEN) + metric(SM_CYVIRTUALSCREEN) - 1 - before.y) as f32
                        / scale,
                ),
        ),
    );
    let to = reentry(position, stage.intersect(&screen))?;
    let pixels = |from: Pixels, to: Pixels| (f32::from(to - from) * scale).round() as i32;
    // SAFETY: takes any position, and keeps the cursor on a screen.
    unsafe {
        SetCursorPos(
            before.x + pixels(position.x, to.x),
            before.y + pixels(position.y, to.y),
        )
    }
    .ok()?;
    // Where it really is now: Windows keeps it out of the gaps between
    // screens of different sizes.
    let after = cursor()?;
    ((after.x, after.y) != (before.x, before.y)).then(|| Jump {
        from: position,
        to: point(
            position.x + px((after.x - before.x) as f32 / scale),
            position.y + px((after.y - before.y) as f32 / scale),
        ),
    })
}

#[cfg(not(windows))]
pub(super) fn carry_on(
    _position: Point<Pixels>,
    _stage: Bounds<Pixels>,
    _scale: f32,
) -> Option<Jump> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::prelude::rust_2021::test;

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    fn stage() -> Bounds<Pixels> {
        Bounds::from_corners(at(100., 50.), at(500., 350.))
    }

    #[test]
    fn a_cursor_inside_the_picture_stays_where_it_is() {
        assert_eq!(reentry(at(101., 51.), stage()), None);
        assert_eq!(reentry(at(300., 200.), stage()), None);
    }

    #[test]
    fn a_cursor_that_leaves_comes_back_in_on_the_other_side() {
        assert_eq!(reentry(at(500., 200.), stage()), Some(at(102., 200.)));
        assert_eq!(reentry(at(80., 200.), stage()), Some(at(498., 200.)));
        assert_eq!(reentry(at(300., 360.), stage()), Some(at(300., 52.)));
        assert_eq!(reentry(at(90., 40.), stage()), Some(at(498., 348.)));
    }

    #[test]
    fn it_is_inside_once_it_is_back() {
        for outside in [at(500., 200.), at(0., 0.), at(900., 900.)] {
            let back = reentry(outside, stage()).expect("outside");
            assert_eq!(reentry(back, stage()), None);
        }
    }

    #[test]
    fn a_picture_too_small_to_cross_leaves_the_cursor_alone() {
        let sliver = Bounds::from_corners(at(100., 50.), at(104., 54.));
        assert_eq!(reentry(at(110., 60.), sliver), None);
    }

    #[test]
    fn a_position_from_before_the_jump_is_told_apart() {
        let jump = Jump {
            from: at(500., 200.),
            to: at(102., 200.),
        };
        assert!(jump.precedes(at(503., 201.)));
        assert!(!jump.precedes(at(102., 200.)));
        assert!(!jump.precedes(at(140., 210.)));
    }
}
