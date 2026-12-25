//! Where a file was left, kept and gone back to (`app::places`): through the
//! load the server answers, past what is no text, and of a file that is
//! another when it is read again. In the window: `ui::tests::places`.

use super::*;

/// Four hundred lines of code, a function to each.
fn long_code() -> String {
    (0..400).map(|i| format!("fn f{i}() {{}}\n")).collect()
}

/// The file being read, as its reader left it: scrolled `down` and `across`,
/// the caret at `caret`.
fn read_to(app: &mut App, down: f32, across: f32, caret: (usize, usize)) {
    let v = app.active_viewer_mut().unwrap();
    (v.scroll_x, v.scroll_y, v.caret) = (across, down, Some(caret));
}

/// Where the file being read is: how far down and across, and its caret.
fn read_at(app: &App) -> (f32, f32, Option<(usize, usize)>) {
    let v = app.active_viewer().unwrap();
    (v.scroll_y, v.scroll_x, v.caret)
}

/// A file read by the server — every file is, in the app as it runs — is
/// shown where it was left, as one this window reads itself is.
#[test]
fn a_file_the_server_reads_is_shown_where_it_was_left() {
    let code = long_code();
    let files = [("long_a.rs", code.as_str()), ("long_b.rs", code.as_str())];
    let mut app = scanned_app_with("places-server", &files);
    let _requests = attach_server(&mut app);
    open_synchronously(&mut app, "long_a.rs", None);
    assert!(app.active_viewer().unwrap().highlighted, "the server's own");
    read_to(&mut app, 1_234.0, 40.0, (77, 2));

    open_synchronously(&mut app, "long_b.rs", None);
    assert_eq!(read_at(&app), (0.0, 0.0, Some((0, 0))));
    read_to(&mut app, 560.0, 0.0, (21, 0));

    open_synchronously(&mut app, "long_a.rs", None);
    assert_eq!(read_at(&app), (1_234.0, 40.0, Some((77, 2))));
    open_synchronously(&mut app, "long_b.rs", None);
    assert_eq!(read_at(&app), (560.0, 0.0, Some((21, 0))));
    // A line asked for is gone to.
    open_synchronously(&mut app, "long_a.rs", Some(300));
    assert_eq!(app.active_viewer().unwrap().caret, Some((299, 0)));
    assert_ne!(app.active_viewer().unwrap().scroll_y, 1_234.0);
}

/// A picture or a table read in between takes nothing from the place a file
/// of text was left at, and is itself opened as it was: nothing is kept of
/// what has no lines.
#[test]
fn what_is_no_text_keeps_no_place_and_loses_none() {
    use crate::editor::media::samples;
    let code = long_code();
    let rows: String = (0..300).map(|i| format!("{i},name {i}\n")).collect();
    let table = format!("id,name\n{rows}");
    let files = [("long_a.rs", code.as_str()), ("table.csv", table.as_str())];
    let mut app = scanned_app_with("places-no-text", &files);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    std::fs::write(
        root.join("logo.png"),
        samples::png(40, 30, [200, 30, 30, 255]),
    )
    .unwrap();

    open_synchronously(&mut app, "long_a.rs", None);
    read_to(&mut app, 900.0, 0.0, (40, 1));
    open_synchronously(&mut app, "logo.png", None);
    assert!(app.active_viewer().unwrap().media.is_some());
    open_synchronously(&mut app, "long_a.rs", None);
    assert_eq!(read_at(&app), (900.0, 0.0, Some((40, 1))));

    open_synchronously(&mut app, "table.csv", None);
    assert!(app.active_viewer().unwrap().shows_data().is_some());
    open_synchronously(&mut app, "long_a.rs", None);
    assert_eq!(read_at(&app), (900.0, 0.0, Some((40, 1))));
    // Neither left a place of its own.
    let kept: Vec<_> = app.proj.left.keys().collect();
    assert!(kept.is_empty(), "{kept:?}");
}

/// A file shorter than it was left is read at its end, its caret on a line
/// it has: not past it.
#[test]
fn a_file_grown_shorter_is_read_within_itself() {
    let code = long_code();
    let files = [("long_a.rs", code.as_str()), ("long_b.rs", code.as_str())];
    let mut app = scanned_app_with("places-shorter", &files);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let line_height = app.line_height();
    open_synchronously(&mut app, "long_a.rs", None);
    read_to(&mut app, 350.0 * line_height + 9.0, 0.0, (390, 12));
    open_synchronously(&mut app, "long_b.rs", None);
    std::fs::write(root.join("long_a.rs"), "fn a() {}\nfn b() {}\nfn c() {}\n").unwrap();
    open_synchronously(&mut app, "long_a.rs", None);
    let (down, _, caret) = read_at(&app);
    assert_eq!(caret, Some((2, 9)));
    assert!(down <= 2.0 * line_height, "{down}");
}

/// The place is kept in lines: read with larger letters when it is shown
/// again, the same line is at the top, as far down it.
#[test]
fn a_place_is_kept_in_lines_not_points() {
    let code = long_code();
    let files = [("long_a.rs", code.as_str()), ("long_b.rs", code.as_str())];
    let mut app = scanned_app_with("places-lines", &files);
    open_synchronously(&mut app, "long_a.rs", None);
    let before = app.line_height();
    read_to(&mut app, 100.0 * before + before / 2.0, 0.0, (110, 0));
    open_synchronously(&mut app, "long_b.rs", None);
    app.font_size += 4.0;
    let after = app.line_height();
    assert!(after > before);
    open_synchronously(&mut app, "long_a.rs", None);
    let (down, _, _) = read_at(&app);
    assert!(
        (down - (100.0 * after + after / 2.0)).abs() < 0.01,
        "{down}"
    );
}

/// The caret is kept by its column on screen, where a tab is four: in a line
/// indented with tabs it is on the letter it was on — it was moved left, to
/// as many columns as the line has letters.
#[test]
fn a_caret_past_tabs_is_on_the_letter_it_was_on() {
    let code: String = (0..400)
        .map(|i| format!("\t\treturn total_of_{i};\n"))
        .collect();
    let files = [("long_a.go", code.as_str()), ("long_b.go", code.as_str())];
    let mut app = scanned_app_with("places-tabs", &files);
    open_synchronously(&mut app, "long_a.go", None);
    let v = app.active_viewer().unwrap();
    let letters = v.source_line(77).unwrap().chars().count();
    let columns = v.line_len(77);
    assert!(columns > letters, "{columns} {letters}");
    // On the line's last letter.
    read_to(&mut app, 500.0, 0.0, (77, columns - 1));
    open_synchronously(&mut app, "long_b.go", None);
    open_synchronously(&mut app, "long_a.go", None);
    assert_eq!(read_at(&app), (500.0, 0.0, Some((77, columns - 1))));
}

/// A load no open of the reader's started — a file read again, an open held
/// back and carried out since — says nothing of the trail: what the last
/// open said of it (Back, to another file) is not taken for its own, and
/// its file, asked for with no line, is where it was left.
#[test]
fn a_load_no_open_started_says_nothing_of_the_trail() {
    let code = long_code();
    let files = [
        ("long_a.rs", code.as_str()),
        ("long_b.rs", code.as_str()),
        ("long_c.rs", code.as_str()),
    ];
    let mut app = scanned_app_with("places-own-load", &files);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // Left at the stop of its line 300, read further down.
    open_synchronously(&mut app, "long_a.rs", Some(300));
    read_to(&mut app, 1_234.0, 0.0, (299, 0));
    open_synchronously(&mut app, "long_b.rs", None);
    open_synchronously(&mut app, "long_c.rs", None);
    // Back, to the second: the trail's own.
    let _ = app.update(Message::Reading(crate::ReadingMsg::GoBack));
    land_active_load(&mut app, root.join("long_b.rs"), None);
    assert_eq!(app.active_viewer().unwrap().rel, "long_b.rs");

    let pane = app.proj.active;
    let _ = app.load_into(pane, root.join("long_a.rs"), None);
    land_active_load(&mut app, root.join("long_a.rs"), None);
    assert_eq!(read_at(&app), (1_234.0, 0.0, Some((299, 0))));
}

/// Each pane's load answers to the open that started it: Back in one pane,
/// its file still on its way as a file is asked for in the other, shows that
/// file as it was left at the stop gone back to — it took the other open's
/// word of the trail, and jumped to the stop's line.
#[test]
fn two_panes_loads_each_answer_to_their_own_open() {
    let code = long_code();
    let files = [
        ("long_a.rs", code.as_str()),
        ("long_b.rs", code.as_str()),
        ("long_c.rs", code.as_str()),
    ];
    let mut app = scanned_app_with("places-two-panes", &files);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    open_synchronously(&mut app, "long_a.rs", Some(300));
    read_to(&mut app, 1_234.0, 0.0, (299, 0));
    open_synchronously(&mut app, "long_b.rs", None);
    // A second pane, the one read from now on.
    let _ = app.update(Message::Editor(EditorMsg::ToggleSplit));
    assert_eq!(app.proj.active, 1);
    // Back there: the first file is on its way to it.
    let _ = app.update(Message::Reading(crate::ReadingMsg::GoBack));
    assert!(app.proj.link.pane_pending[1].is_some());
    // Meanwhile, in the first pane, another file is asked for by its row.
    app.proj.active = 0;
    let _ = app.update(Message::Editor(EditorMsg::OpenRel {
        rel: "long_c.rs".into(),
        line: None,
    }));
    assert!(app.proj.link.pane_pending[0].is_some());

    app.proj.active = 1;
    land_active_load(&mut app, root.join("long_a.rs"), Some(300));
    let v = app.proj.panes[1].as_ref().unwrap();
    assert_eq!(v.rel, "long_a.rs");
    assert_eq!((v.scroll_y, v.caret), (1_234.0, Some((299, 0))));
    app.proj.active = 0;
    land_active_load(&mut app, root.join("long_c.rs"), None);
    assert_eq!(app.proj.panes[0].as_ref().unwrap().rel, "long_c.rs");
}
