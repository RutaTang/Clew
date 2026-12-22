//! The status line's left in the window (`ui::statusbar`): what it says
//! while Clew waits.

use super::*;
use std::time::{Duration, Instant};

const SIZE: Size = Size {
    width: 960.0,
    height: 520.0,
};

/// The window's picture after frames at `at` milliseconds from its first.
fn drawn(app: &App, at: &[u64]) -> Vec<u8> {
    use iced::advanced::renderer::{Headless, Style};
    let mut renderer = renderer();
    let view = crate::ui::view(app);
    let mut ui = UserInterface::build(view, SIZE, Cache::default(), &mut renderer);
    let t0 = Instant::now();
    for ms in at {
        let _ = ui.update(
            &[crate::ui::late::frame(t0 + Duration::from_millis(*ms))],
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
    }
    let style = Style {
        text_color: iced::Color::BLACK,
    };
    let theme = crate::theme::app_theme();
    ui.draw(&mut renderer, &theme, &style, mouse::Cursor::Unavailable);
    let px = Size::new(SIZE.width as u32, SIZE.height as u32);
    renderer.screenshot(px, 1.0, iced::Color::WHITE)
}

/// The part `at` of a window's picture.
fn part(picture: &[u8], at: Rectangle) -> Vec<u8> {
    let wide = SIZE.width as usize;
    let (x0, x1) = (at.x.floor() as usize, (at.x + at.width).ceil() as usize);
    let (y0, y1) = (at.y.floor() as usize, (at.y + at.height).ceil() as usize);
    (y0..y1)
        .flat_map(|y| {
            picture[4 * (y * wide + x0)..4 * (y * wide + x1)]
                .iter()
                .copied()
        })
        .collect()
}

/// A wait is said on the status line only once it has lasted, and the
/// line says what it said until then — what is open, in counts. Said at
/// once, "Loading {file}…" stood in their place for the few milliseconds a
/// file takes to open: the line blinked at every file gone to.
#[test]
fn a_short_wait_is_not_said_on_the_status_line() {
    let mut app = reader_app();
    app.window_width = SIZE.width;
    app.window_height = SIZE.height;
    app.status.clear();
    let unsaid = crate::ui::late::UNSAID.as_millis() as u64;
    // Where the counts stand, and as far to their right again: a wait's
    // words begin where they do.
    let at = {
        let mut sim = sim_sized(&app, SIZE);
        let at = text_at(&mut sim, |said| said == "0 files", 0).expect("the counts");
        Rectangle {
            width: 2.0 * at.width,
            ..at
        }
    };
    assert!(at.y >= SIZE.height - crate::ui::STATUSBAR_H, "{at:?}");
    let counts = part(&drawn(&app, &[0]), at);
    assert!(
        counts.chunks(4).any(|pixel| pixel != &counts[..4]),
        "the counts are drawn"
    );
    assert_eq!(part(&drawn(&app, &[0, unsaid + 16]), at), counts);

    app.status = "Loading src/main.rs…".into();
    assert!(app.status_tells_of_a_wait());
    assert_eq!(part(&drawn(&app, &[0]), at), counts, "not said at once");
    assert_eq!(
        part(&drawn(&app, &[0, unsaid / 2]), at),
        counts,
        "nor before it has lasted"
    );
    assert_ne!(
        part(&drawn(&app, &[0, unsaid + 16]), at),
        counts,
        "said once it has"
    );
    // Its words are there for what reads the window from the start.
    let mut sim = sim_sized(&app, SIZE);
    assert!(text_at(&mut sim, |said| said == "Loading src/main.rs…", 0).is_some());
    drop(sim);

    // What is no wait is said at once.
    app.status = "Copied 3 lines".into();
    assert!(!app.status_tells_of_a_wait());
    assert_ne!(part(&drawn(&app, &[0]), at), counts);
}
