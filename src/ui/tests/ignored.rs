//! Ignored files in the Files view, in the window (`app::leftout`): the
//! switch beside the view's search, and their rows in the tree.

use super::*;
use crate::app::tests::{blank_app, fixture_project, scan_synchronously, settle};

/// A project with files its rules ignore, a packages' folder and a
/// build's, scanned.
fn app_with_ignored(tag: &str) -> App {
    let root = fixture_project(tag);
    for (rel, text) in [
        (".ignore", "*.log\n.env\nout/\n"),
        (".env", "KEY=secret\n"),
        ("server.log", "started\n"),
        ("out/app.js", "x\n"),
        ("node_modules/pkg/index.js", "x\n"),
    ] {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    let mut app = blank_app();
    scan_synchronously(&mut app, root);
    app
}

/// A message, and everything it leads to.
fn told(app: &mut App, message: Message) {
    let task = app.update(message);
    settle(app, task);
}

/// A right-click at `at`, in the window as it is: what it sends of the
/// tree's menu — the row pressed, if one was, then where.
fn right_click(app: &App, size: Size, at: Point) -> Vec<Message> {
    let mut renderer = renderer();
    let mut ui = UserInterface::build(crate::ui::view(app), size, Cache::default(), &mut renderer);
    let mut messages = Vec::new();
    for event in [
        mouse::Event::CursorMoved { position: at },
        mouse::Event::ButtonPressed(mouse::Button::Right),
        mouse::Event::ButtonReleased(mouse::Button::Right),
    ] {
        let _ = ui.update(
            &[Event::Mouse(event)],
            mouse::Cursor::Available(at),
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
    }
    messages.retain(|message| {
        matches!(
            message,
            Message::Project(ProjectMsg::TreeMenuFor { .. } | ProjectMsg::TreeMenuAt { .. })
        )
    });
    messages
}

/// Ignored files are shown, and hidden again, from the Files view's
/// right-click menu, by a row named for what the press does. On no row —
/// the room under the rows — the menu is that row alone; a file's or a
/// folder's has it under its own. Nothing stands beside the view's search
/// for it.
#[test]
fn ignored_files_are_switched_from_the_files_menu() {
    use crate::app::state::TreeAct;
    let mut app = app_with_ignored("ui-ignored-menu");
    let size = Size::new(1100.0, 700.0);
    (app.window_width, app.window_height) = (size.width, size.height);
    let on_screen = |app: &App, words: &str| shows(&mut sim_sized(app, size), words);
    assert!(on_screen(&app, "notes.txt") && !on_screen(&app, ".env"));

    // Under the rows: no row says it was pressed, and the view's menu
    // opens where the click was.
    let last = {
        let mut sim = sim_sized(&app, size);
        text_at(&mut sim, |t| t == "notes.txt", 0).expect("the last row")
    };
    let at = Point::new(last.x + 20.0, last.y + 200.0);
    let sent = right_click(&app, size, at);
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Project(ProjectMsg::TreeMenuAt { x, y })]
                if (x - at.x).abs() < 0.5 && (y - at.y).abs() < 0.5
        ),
        "{sent:?}"
    );
    for message in sent {
        told(&mut app, message);
    }
    let menu = app.proj.tree_menu.clone().expect("the view's menu");
    assert_eq!((menu.rel.as_str(), menu.opens), ("", false));
    assert!(app.proj.tree_cursor.is_none(), "no row is rested on");
    assert!(on_screen(&app, "Show Ignored Files"));
    for other in ["Open", "Copy Path", "Copy Relative Path", "Expand Folder"] {
        assert!(!on_screen(&app, other), "{other}: a row's, with no row");
    }
    let pressed = click_nth(sim_sized(&app, size), "Show Ignored Files", 0);
    assert!(
        matches!(
            pressed.as_slice(),
            [Message::Project(ProjectMsg::TreeMenuAct(
                TreeAct::IgnoredFiles
            ))]
        ),
        "{pressed:?}"
    );
    for message in pressed {
        told(&mut app, message);
    }
    assert!(app.show_ignored && app.proj.tree_menu.is_none());
    for row in [".env", "server.log", "node_modules", "out", "notes.txt"] {
        assert!(on_screen(&app, row), "{row}");
    }

    // A row's own menu — an ignored file's as any other's — with the way
    // back under what is the row's.
    let env = {
        let mut sim = sim_sized(&app, size);
        text_at(&mut sim, |t| t == ".env", 0).expect("its row")
    };
    for message in right_click(&app, size, env.center()) {
        told(&mut app, message);
    }
    let menu = app.proj.tree_menu.clone().expect("the row's menu");
    assert_eq!((menu.rel.as_str(), menu.dir), (".env", false));
    for row in ["Open", "Copy Path", "Hide Ignored Files"] {
        assert!(on_screen(&app, row), "{row}");
    }
    assert!(!on_screen(&app, "Show Ignored Files"));
    for message in click_nth(sim_sized(&app, size), "Hide Ignored Files", 0) {
        told(&mut app, message);
    }
    assert!(!app.show_ignored && app.proj.tree_menu.is_none());
    assert!(!on_screen(&app, ".env") && on_screen(&app, "notes.txt"));

    // Nothing in the window but the menu switches them: with it shut, no
    // control does.
    let others = crate::ui::heard::gather_of(|| crate::ui::view(&app))
        .into_iter()
        .filter(|t| {
            matches!(
                t.message,
                Message::Window(WindowMsg::ToggleIgnoredFiles | WindowMsg::IgnoredFilesAsked)
            )
        })
        .count();
    assert_eq!(others, 0);
}

/// A folder of nothing but what is left out says there is nothing to read
/// — and has the view's menu all the same, or its ignored files could not
/// be asked for; shown, they are its rows.
#[test]
fn a_folder_of_only_ignored_files_can_still_show_them() {
    let root = crate::app::tests::test_dir("ui-ignored-only");
    std::fs::create_dir_all(root.join("out")).unwrap();
    std::fs::write(root.join(".ignore"), "*\n").unwrap();
    std::fs::write(root.join("out/app.js"), "x\n").unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root);
    let size = Size::new(1100.0, 700.0);
    (app.window_width, app.window_height) = (size.width, size.height);
    let on_screen = |app: &App, words: &str| shows(&mut sim_sized(app, size), words);
    assert!(on_screen(&app, "Nothing Here to Read"));
    let said = {
        let mut sim = sim_sized(&app, size);
        text_at(&mut sim, |t| t == "Nothing Here to Read", 0).unwrap()
    };
    for message in right_click(&app, size, said.center()) {
        told(&mut app, message);
    }
    assert_eq!(
        app.proj.tree_menu.as_ref().map(|m| m.rel.as_str()),
        Some("")
    );
    for message in click_nth(sim_sized(&app, size), "Show Ignored Files", 0) {
        told(&mut app, message);
    }
    assert!(app.show_ignored);
    // Rows to pick from, in the view and so beside it: no file is open.
    assert!(!on_screen(&app, "Nothing Here to Read"));
    assert!(on_screen(&app, "No File Open"));
    assert!(on_screen(&app, "out") && on_screen(&app, ".ignore"));
}

/// A name too long for its row is cut at its end inside the row — a
/// file's and a folder's, at any depth, and what a search finds — with the
/// mark of a change still at the row's end: it ran on past the row's lit
/// ground to the sidebar's edge, over the mark.
#[test]
fn a_long_name_is_cut_to_fit_its_row() {
    let long = "decoder_only_transformer_with_rotary_position_embeddings.py";
    let folder = "experiments_with_decoder_only_transformers_and_their_variants";
    let root = fixture_project("ui-long-names");
    std::fs::create_dir_all(root.join(folder)).unwrap();
    for rel in [long.to_string(), format!("{folder}/{long}")] {
        std::fs::write(root.join(rel), "x = 1\n").unwrap();
    }
    let mut app = blank_app();
    scan_synchronously(&mut app, root);
    let size = Size::new(1100.0, 700.0);
    (app.window_width, app.window_height) = (size.width, size.height);
    app.proj.expanded.insert(folder.to_string());
    for rel in [long.to_string(), format!("{folder}/{long}")] {
        app.proj.git_status.insert(rel, 'U');
    }
    let mut window = Window::new(size);
    // The texts of the view that are `whole` cut at its end: where each
    // is, all of it inside its own bounds — and, of a file's, short of the
    // mark of its change, on its line.
    let mut cut = |app: &App, whole: &str, marked: bool| -> Vec<Rectangle> {
        let words = window.words(app);
        let marks: Vec<Rectangle> = words
            .iter()
            .filter(|(said, _)| said == "U")
            .map(|(_, at)| *at)
            .collect();
        let cut: Vec<(String, Rectangle)> = words
            .into_iter()
            .filter(|(said, _)| {
                said.ends_with('…') && whole.starts_with(said.trim_end_matches('…').trim_end())
            })
            .collect();
        for (said, at) in &cut {
            assert!(said.chars().count() > 8, "{said}: next to nothing of it");
            let wide = crate::ui::steady::width_of(said, crate::ui::ts::BASE, crate::fonts::UI);
            // (A width is measured rounded up to the whole pixel.)
            assert!(wide <= at.width + 1.0, "{said}: {wide} in {}", at.width);
            if marked {
                let mark = marks
                    .iter()
                    .find(|mark| (mark.center_y() - at.center_y()).abs() < 4.0)
                    .unwrap_or_else(|| panic!("{said}: no mark on its line, of {marks:?}"));
                assert!(at.x + at.width <= mark.x, "{said}: {at:?} over {mark:?}");
            }
        }
        assert!(
            !window.words(app).iter().any(|(said, _)| said == whole),
            "{whole}: whole, in a row it does not fit"
        );
        cut.into_iter().map(|(_, at)| at).collect()
    };
    // In the tree: the folder's name, and the file's at both depths — the
    // deeper with less room, and so less of it.
    assert_eq!(cut(&app, folder, false).len(), 1);
    let files = cut(&app, long, true);
    assert_eq!(files.len(), 2, "{files:?}");
    assert!((files[0].width - files[1].width).abs() > 4.0, "{files:?}");
    // Found: the name cut in its row too, both of them.
    app.file_filter = "rotary".into();
    assert_eq!(cut(&app, long, true).len(), 2);
}

/// Pictures of the Files view with ignored files, by hand:
/// `IGNORED_SHOT=<folder>`, of the project `IGNORED_PROBE` names (read,
/// never written to) or of a small made-up one; `PROBE_LIGHT=1` for the
/// light theme.
#[test]
#[ignore = "by hand: draws the Files view with ignored files to pictures"]
fn probe_ignored_files() {
    let Some(shots) = std::env::var_os("IGNORED_SHOT").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let mut app = match std::env::var_os("IGNORED_PROBE").map(std::path::PathBuf::from) {
        Some(root) => {
            let mut app = blank_app();
            scan_synchronously(&mut app, root.canonicalize().unwrap());
            app
        }
        None => app_with_ignored("ui-ignored-probe"),
    };
    crate::theme::set_light(std::env::var_os("PROBE_LIGHT").is_some());
    let size = Size::new(1100.0, 700.0);
    (app.window_width, app.window_height) = (size.width, size.height);
    // Names too long for their rows, one of them changed.
    if let Some(project) = app.proj.project.as_mut() {
        let long = "decoder_only_transformer_with_rotary_position_embeddings.py";
        project.tree.files.push(long.into());
        if let Some((_, first)) = project.tree.dirs.first_mut() {
            first.files.push(long.into());
        }
        app.proj.git_status.insert(long.into(), 'U');
    }
    frame_at_2x(&app, &shots, "1-hidden", size);
    // The view's menu, on the room under the rows; and a row's.
    told(
        &mut app,
        Message::Project(ProjectMsg::TreeMenuAt { x: 90.0, y: 420.0 }),
    );
    frame_at_2x(&app, &shots, "1a-view-menu", size);
    told(&mut app, Message::Project(ProjectMsg::TreeMenuClosed));
    told(&mut app, Message::Window(WindowMsg::ToggleIgnoredFiles));
    frame_at_2x(&app, &shots, "2-shown", size);
    if let Some(row) = crate::ui::tree_rows(&app).into_iter().find(|row| !row.dir) {
        told(
            &mut app,
            Message::Project(ProjectMsg::TreeMenuFor {
                rel: row.rel,
                dir: false,
            }),
        );
        told(
            &mut app,
            Message::Project(ProjectMsg::TreeMenuAt { x: 90.0, y: 300.0 }),
        );
        frame_at_2x(&app, &shots, "2a-row-menu", size);
        told(&mut app, Message::Project(ProjectMsg::TreeMenuClosed));
    }
    // A folder left out, opened; and one of the project's.
    let folders: Vec<String> = crate::ui::tree_rows(&app)
        .into_iter()
        .filter(|row| row.dir)
        .map(|row| row.rel)
        .collect();
    let left_out = folders.iter().find(|rel| app.left_out_row(rel));
    let own = folders.iter().find(|rel| !app.left_out_row(rel));
    for rel in left_out.into_iter().chain(own) {
        told(
            &mut app,
            Message::Project(ProjectMsg::ToggleDir(rel.clone())),
        );
    }
    frame_at_2x(&app, &shots, "3-folders-open", size);
    // One of them read.
    if let Some(file) = app.proj.left_out.files.first().cloned() {
        crate::app::tests::open_synchronously(&mut app, &file, None);
        frame_at_2x(&app, &shots, "4-one-read", size);
    }
    // Searched for.
    app.file_filter = "e".into();
    frame_at_2x(&app, &shots, "5-searched", size);
}
