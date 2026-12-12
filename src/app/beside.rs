//! Where another window opens: a step down and to the right of the one in
//! front, as macOS cascades its windows.
//!
//! Every window opened in the middle of its screen at one size, so a second
//! one came up exactly over the first — the same frame in the same place,
//! and only what was in it said a window had opened at all.
//!
//! All of it in the window system's own points, from the top left of the
//! screen and down: what iced reports a window's place in, and what it opens
//! one at (`iced::window::Position::Specific`).

use iced::{Point, Rectangle, Size};

/// How far a window opens from the one before it, across and down: about a
/// title bar's height, so the corner of each one behind stays in reach.
pub(crate) const STEP: f32 = 28.0;

/// Where a window opens, and how large.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Spot {
    pub at: Point,
    pub size: Size,
}

/// The spot for a window opened beside `front`, the window in front — a
/// [`STEP`] down and to the right of it, at its size.
///
/// Where the `screen` it is on is known (what of it windows may take: not a
/// menu bar, nor a Dock), the window stays on it: one that would run off its
/// right or its foot starts again from the screen's top left, and one opened
/// beside a window that fills the screen is that step smaller, so there is
/// somewhere to step to — never the frame it was opened from over again.
/// No window is made smaller than `least`.
pub(crate) fn beside(front: Rectangle, screen: Option<Rectangle>, least: Size) -> Spot {
    let step = Point::new(front.x + STEP, front.y + STEP);
    let Some(screen) = screen else {
        return Spot {
            at: step,
            size: front.size(),
        };
    };
    let size = Size::new(
        front.width.min(screen.width - STEP).max(least.width),
        front.height.min(screen.height - STEP).max(least.height),
    );
    let fits = |at: Point| {
        at.x + size.width <= screen.x + screen.width + 0.5
            && at.y + size.height <= screen.y + screen.height + 0.5
    };
    // A window dragged past the screen's left or top steps back onto it.
    let step = Point::new(step.x.max(screen.x), step.y.max(screen.y));
    let corner = Point::new(screen.x, screen.y);
    let over_front = (corner.x - front.x).abs() < 1.0 && (corner.y - front.y).abs() < 1.0;
    let at = if fits(step) || over_front {
        step
    } else {
        corner
    };
    Spot { at, size }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEAST: Size = Size::new(760.0, 552.0);

    fn screen() -> Rectangle {
        // A 14-inch MacBook's, less its menu bar and Dock.
        Rectangle::new(Point::new(0.0, 38.0), Size::new(1512.0, 870.0))
    }

    #[test]
    fn a_window_opens_a_step_from_the_one_in_front() {
        let front = Rectangle::new(Point::new(100.0, 60.0), Size::new(1000.0, 700.0));
        let spot = beside(front, Some(screen()), LEAST);
        assert_eq!(spot.at, Point::new(100.0 + STEP, 60.0 + STEP));
        assert_eq!(spot.size, front.size(), "at the size of the one in front");
        // And the same where nothing is known of the screen.
        assert_eq!(beside(front, None, LEAST), spot);
    }

    #[test]
    fn a_window_that_would_leave_the_screen_starts_from_its_corner() {
        let screen = screen();
        // Its right edge would pass the screen's.
        let front = Rectangle::new(Point::new(500.0, 60.0), Size::new(1000.0, 700.0));
        let spot = beside(front, Some(screen), LEAST);
        assert_eq!(spot.at, Point::new(screen.x, screen.y));
        assert_eq!(spot.size, front.size());
        // Its foot would pass the screen's.
        let front = Rectangle::new(Point::new(100.0, 200.0), Size::new(1000.0, 700.0));
        let spot = beside(front, Some(screen), LEAST);
        assert_eq!(spot.at, Point::new(screen.x, screen.y));
    }

    #[test]
    fn beside_a_window_that_fills_the_screen_one_opens_a_step_smaller() {
        let screen = screen();
        let spot = beside(screen, Some(screen), LEAST);
        assert_eq!(spot.at, Point::new(screen.x + STEP, screen.y + STEP));
        assert_eq!(
            spot.size,
            Size::new(screen.width - STEP, screen.height - STEP)
        );
        // On the screen to its last point, and not over the one in front.
        assert!((spot.at.x + spot.size.width - (screen.x + screen.width)).abs() < 0.5);
        assert!((spot.at.y + spot.size.height - (screen.y + screen.height)).abs() < 0.5);
    }

    #[test]
    fn no_window_opens_exactly_over_the_one_in_front() {
        let screen = screen();
        // Every place a window of every size can be: across the screen and
        // off each of its edges.
        for (w, h) in [
            (760.0, 552.0),
            (1280.0, 860.0),
            (1512.0, 870.0),
            (1800.0, 1000.0),
        ] {
            for x in [-200.0, 0.0, 28.0, 116.0, 400.0, 900.0, 1500.0] {
                for y in [-50.0, 38.0, 66.0, 200.0, 500.0, 900.0] {
                    let front = Rectangle::new(Point::new(x, y), Size::new(w, h));
                    let spot = beside(front, Some(screen), LEAST);
                    let same_place = (spot.at.x - x).abs() < 1.0 && (spot.at.y - y).abs() < 1.0;
                    assert!(!same_place, "{front:?} opened {spot:?} over itself");
                    assert!(
                        spot.at.x >= screen.x && spot.at.y >= screen.y,
                        "{front:?} opened {spot:?} past the screen's top left"
                    );
                    assert!(spot.size.width >= LEAST.width && spot.size.height >= LEAST.height);
                }
            }
        }
    }

    #[test]
    fn a_second_screen_keeps_its_windows() {
        // A screen to the right of the first: a window on it steps on it,
        // and starts again from ITS corner, not the first screen's.
        let second = Rectangle::new(Point::new(1512.0, 0.0), Size::new(1920.0, 1080.0));
        let front = Rectangle::new(Point::new(1600.0, 100.0), Size::new(1280.0, 860.0));
        let spot = beside(front, Some(second), LEAST);
        assert_eq!(spot.at, Point::new(1600.0 + STEP, 100.0 + STEP));
        let low = Rectangle::new(Point::new(2100.0, 300.0), Size::new(1280.0, 860.0));
        assert_eq!(
            beside(low, Some(second), LEAST).at,
            Point::new(second.x, second.y)
        );
    }
}
