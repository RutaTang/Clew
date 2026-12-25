//! A file left for another and shown again, in the window: read where it was
//! left — its lines, or its page — unless the open asks for a place of its
//! own (`app::places`).

use super::pages::{OVER_PAGE, WHEEL, Window, hundred_parts};
use super::*;
use crate::editor::mddoc::Seen;

/// The load the pane being read waits for, landed and drawn: what it asks of
/// the widgets is done, as the runtime does it.
fn land(window: &mut Window) {
    let app = &mut window.app;
    let pane = app.proj.active;
    let open = app.proj.link.pane_opening[pane].clone().expect("a load");
    assert_eq!(app.proj.link.pane_pending[pane], Some(open.req));
    let loaded = app.update(Message::Editor(EditorMsg::FileLoaded {
        stamp: app.stamp(),
        req: open.req,
        pane,
        result: crate::app::tasks::read_for_display(&open.abs),
        abs: open.abs,
        target: open.target,
    }));
    window.turn(loaded, &[], mouse::Cursor::Unavailable);
    // (Its language server's, whether to install it.)
    crate::app::tests::dismiss_overlays(&mut window.app);
    window.told(Message::Noop);
}

/// `file` of the project asked for at `line`, as a row of the Files view
/// asks for it (no line) or a jump does, read and drawn.
fn ask_for(window: &mut Window, file: &str, line: Option<usize>) {
    window.told(Message::Editor(EditorMsg::OpenRel {
        rel: file.into(),
        line,
    }));
    land(window);
    assert_eq!(window.viewer().rel, file);
}

/// Back or Forward, and the file it leads to read and drawn.
fn step(window: &mut Window, by: crate::ReadingMsg, file: &str) {
    window.told(Message::Reading(by));
    land(window);
    assert_eq!(window.viewer().rel, file);
}

/// How far down the code of the first pane is scrolled, as its widget has it.
fn scrolled(window: &mut Window) -> f32 {
    let mut probe = ScrollProbe {
        target: crate::ui::code_scroll_id(0),
        found: None,
    };
    window.ask(&mut probe);
    probe.found.expect("the code").y
}

/// Whether a page seen as `now` is where it was seen as `then`.
fn same(now: Seen, then: Seen) -> bool {
    now.top == then.top && (now.into - then.into).abs() < 1.5
}

/// Four hundred lines of code, a function to each.
fn long_code() -> String {
    (0..400).map(|i| format!("fn f{i}() {{}}\n")).collect()
}

/// A page left for another file, by a press on that one's row, and asked for
/// again the same way, is where it was read: it was at its top, each time.
#[test]
fn a_page_left_for_another_file_is_where_it_was_read() {
    let source = hundred_parts();
    let files = [("a.md", source.as_str()), ("b.md", source.as_str())];
    let mut window = Window::of_project("places-page", &files);
    window.open("a.md");
    window.turn(iced::Task::none(), &[WHEEL(6_000.0)], OVER_PAGE);
    let read = window.seen();
    assert!(read.top > 0);

    // The other, never read, from its top.
    ask_for(&mut window, "b.md", None);
    assert_eq!(window.seen().top, 0, "{:?}", window.seen());
    window.turn(iced::Task::none(), &[WHEEL(2_500.0)], OVER_PAGE);
    let other = window.seen();
    assert!(other.top > 0 && other.top != read.top);

    ask_for(&mut window, "a.md", None);
    assert!(same(window.seen(), read), "{:?} {read:?}", window.seen());
    // Nothing in it is marked as gone to.
    assert_eq!(window.viewer().page.gone_to, None);
    ask_for(&mut window, "b.md", None);
    assert!(same(window.seen(), other), "{:?} {other:?}", window.seen());
}

/// So is code: as far down and across as it was read, its caret where it
/// was — in the viewer, and in the widget that scrolls it.
#[test]
fn code_left_for_another_file_is_where_it_was_read() {
    let code = long_code();
    let files = [("src/a.rs", code.as_str()), ("src/b.rs", code.as_str())];
    let mut window = Window::of_project("places-code", &files);
    window.open("src/a.rs");
    window.turn(iced::Task::none(), &[WHEEL(3_000.0)], OVER_PAGE);
    let read = window.viewer().scroll_y;
    assert!(read > 2_000.0, "{read}");
    assert!((scrolled(&mut window) - read).abs() < 0.5);
    window.app.active_viewer_mut().unwrap().caret = Some((120, 3));

    ask_for(&mut window, "src/b.rs", None);
    assert_eq!(window.viewer().scroll_y, 0.0);
    assert_eq!(scrolled(&mut window), 0.0);
    assert_eq!(window.viewer().caret, Some((0, 0)));

    ask_for(&mut window, "src/a.rs", None);
    let v = window.viewer();
    assert_eq!(v.caret, Some((120, 3)));
    assert_eq!(v.target_line, None);
    assert!((v.scroll_y - read).abs() < 0.5, "{} {read}", v.scroll_y);
    let now = scrolled(&mut window);
    assert!((now - read).abs() < 0.5, "{now} {read}");
}

/// Back and Forward lead to each file as it was left, wherever its view had
/// been scrolled to from the stop: Back to code read far down with the
/// wheel showed its top, the caret's line.
#[test]
fn back_and_forward_show_a_file_as_it_was_left() {
    let code = long_code();
    let files = [("src/a.rs", code.as_str()), ("src/b.rs", code.as_str())];
    let mut window = Window::of_project("places-trail", &files);
    window.open("src/a.rs");
    window.turn(iced::Task::none(), &[WHEEL(3_000.0)], OVER_PAGE);
    let first = window.viewer().scroll_y;
    ask_for(&mut window, "src/b.rs", None);
    window.turn(iced::Task::none(), &[WHEEL(1_500.0)], OVER_PAGE);
    let second = window.viewer().scroll_y;
    assert!(first > 0.0 && second > 0.0 && first != second);

    step(&mut window, crate::ReadingMsg::GoBack, "src/a.rs");
    assert!((scrolled(&mut window) - first).abs() < 0.5);
    assert!((window.viewer().scroll_y - first).abs() < 0.5);
    step(&mut window, crate::ReadingMsg::GoForward, "src/b.rs");
    assert!((scrolled(&mut window) - second).abs() < 0.5);
    assert!((window.viewer().scroll_y - second).abs() < 0.5);
}

/// A line asked for is gone to, whatever was left: a jump into a file left
/// elsewhere, and Back to a stop of it other than the one it was left at.
#[test]
fn a_line_asked_for_of_a_file_left_is_gone_to() {
    let code = long_code();
    let files = [
        ("src/a.rs", code.as_str()),
        ("src/b.rs", code.as_str()),
        ("src/c.rs", code.as_str()),
    ];
    let mut window = Window::of_project("places-lines", &files);
    // The trail: a at line 300, b, a at line 150, c.
    ask_for(&mut window, "src/a.rs", Some(300));
    let at_300 = window.viewer().scroll_y;
    assert!(at_300 > 0.0);
    assert_eq!(window.viewer().caret, Some((299, 0)));
    ask_for(&mut window, "src/b.rs", None);

    // A jump into the file left: to its line, not where it was.
    ask_for(&mut window, "src/a.rs", Some(150));
    let at_150 = window.viewer().scroll_y;
    assert!(at_150 > 0.0 && at_150 < at_300, "{at_150} {at_300}");
    assert_eq!(window.viewer().caret, Some((149, 0)));
    assert_eq!(window.viewer().target_line, Some(150));
    assert!((scrolled(&mut window) - at_150).abs() < 0.5);
    // Read on from there with the wheel, and left.
    window.turn(iced::Task::none(), &[WHEEL(2_000.0)], OVER_PAGE);
    let read = window.viewer().scroll_y;
    assert!(read > at_150 + 1_000.0);
    ask_for(&mut window, "src/c.rs", None);

    // Back to the stop it was left at: as it was left.
    step(&mut window, crate::ReadingMsg::GoBack, "src/a.rs");
    assert!((scrolled(&mut window) - read).abs() < 0.5);
    assert_eq!(window.viewer().caret, Some((149, 0)));
    step(&mut window, crate::ReadingMsg::GoBack, "src/b.rs");
    assert_eq!(scrolled(&mut window), 0.0);
    // Back to its older stop: that line.
    step(&mut window, crate::ReadingMsg::GoBack, "src/a.rs");
    assert_eq!(window.viewer().caret, Some((299, 0)));
    assert!((scrolled(&mut window) - at_300).abs() < 0.5);
}

/// A Markdown page and a Lean file taking turns — by their rows, by a link
/// and by Back and Forward — are each where they were read.
#[test]
fn a_page_and_a_lean_file_take_turns() {
    let mut prose = hundred_parts();
    prose.push_str("See [the proof](Proof.lean).\n");
    let proof: String = (0..400)
        .map(|i| format!("theorem t{i} : True := trivial\n"))
        .collect();
    let files = [("notes.md", prose.as_str()), ("Proof.lean", proof.as_str())];
    let mut window = Window::of_project("places-turns", &files);
    window.open("notes.md");
    window.turn(iced::Task::none(), &[WHEEL(6_000.0)], OVER_PAGE);
    let page = window.seen();
    assert!(page.top > 0);

    ask_for(&mut window, "Proof.lean", None);
    assert_eq!(scrolled(&mut window), 0.0);
    window.turn(iced::Task::none(), &[WHEEL(3_000.0)], OVER_PAGE);
    let code = window.viewer().scroll_y;
    assert!(code > 2_000.0);

    // By their rows.
    ask_for(&mut window, "notes.md", None);
    assert!(same(window.seen(), page), "{:?} {page:?}", window.seen());
    ask_for(&mut window, "Proof.lean", None);
    assert!((scrolled(&mut window) - code).abs() < 0.5);
    // Back and Forward.
    step(&mut window, crate::ReadingMsg::GoBack, "notes.md");
    assert!(same(window.seen(), page), "{:?} {page:?}", window.seen());
    assert_eq!(window.viewer().page.gone_to, None, "nothing was jumped to");
    step(&mut window, crate::ReadingMsg::GoForward, "Proof.lean");
    assert!((scrolled(&mut window) - code).abs() < 0.5);
    // By the page's link to the file, which names no line of it.
    step(&mut window, crate::ReadingMsg::GoBack, "notes.md");
    window.told(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "Proof.lean".into(),
    }));
    land(&mut window);
    assert_eq!(window.viewer().rel, "Proof.lean");
    assert!((scrolled(&mut window) - code).abs() < 0.5);
}

/// A link to a heading of a file left leads to the heading.
#[test]
fn a_heading_asked_for_of_a_page_left_is_gone_to() {
    let source = hundred_parts();
    let files = [("a.md", source.as_str()), ("b.md", source.as_str())];
    let mut window = Window::of_project("places-heading", &files);
    window.open("a.md");
    window.turn(iced::Task::none(), &[WHEEL(6_000.0)], OVER_PAGE);
    let read = window.seen();
    ask_for(&mut window, "b.md", None);
    window.told(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "a.md#part-70".into(),
    }));
    land(&mut window);
    assert_eq!(window.viewer().rel, "a.md");
    assert_eq!(window.top(), 701, "{:?} {read:?}", window.seen());
}

/// A file under a page that covers the code (Statistics, the Glossary),
/// asked for again by its row, is where it was: it was sent to its top.
#[test]
fn a_file_under_a_page_asked_for_again_is_where_it_was() {
    let (prose, code) = (hundred_parts(), long_code());
    let files = [("a.md", prose.as_str()), ("src/a.rs", code.as_str())];
    let mut window = Window::of_project("places-covered", &files);
    window.open("a.md");
    window.turn(iced::Task::none(), &[WHEEL(6_000.0)], OVER_PAGE);
    let read = window.seen();
    assert!(read.top > 0);
    window.app.proj.stats.showing = true;
    window.told(Message::Noop);
    window.told(Message::Editor(EditorMsg::OpenRel {
        rel: "a.md".into(),
        line: None,
    }));
    assert!(!window.app.proj.stats.showing);
    assert!(same(window.seen(), read), "{:?} {read:?}", window.seen());

    ask_for(&mut window, "src/a.rs", None);
    window.turn(iced::Task::none(), &[WHEEL(3_000.0)], OVER_PAGE);
    let down = window.viewer().scroll_y;
    assert!(down > 2_000.0);
    window.app.proj.glossary.showing = true;
    window.told(Message::Noop);
    window.told(Message::Editor(EditorMsg::OpenRel {
        rel: "src/a.rs".into(),
        line: None,
    }));
    assert!(!window.app.proj.glossary.showing);
    assert_eq!(window.viewer().scroll_y, down);
    assert!((scrolled(&mut window) - down).abs() < 0.5);
    // On screen, a press on its row is what it was: to its top.
    window.told(Message::Editor(EditorMsg::OpenRel {
        rel: "src/a.rs".into(),
        line: None,
    }));
    assert_eq!(scrolled(&mut window), 0.0);
}
