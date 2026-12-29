//! Ignored files in the Files view (`app::leftout`): what the project's tree
//! leaves out shown in it when asked for, a folder at a time, kept current
//! as the disk changes — and no part of the project for it. In the window:
//! `ui::tests::ignored`.

use super::*;

/// A project with files its rules ignore (`.ignore`, read with or without
/// a repository), a packages' folder and a build's — and the app that has
/// scanned it.
fn app_with_ignored(tag: &str) -> App {
    let root = fixture_project(tag);
    for (rel, text) in [
        (".ignore", "*.log\n.env\nout/\n"),
        (".env", "KEY=secret\n"),
        ("server.log", "started\n"),
        ("src/trace.log", "x\n"),
        ("out/app.js", "x\n"),
        ("out/deep/more.js", "x\n"),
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

/// The Files view's rows, a folder's ending in `/`.
fn rows(app: &App) -> Vec<String> {
    crate::ui::tree_rows(app)
        .into_iter()
        .map(|row| {
            if row.dir {
                format!("{}/", row.rel)
            } else {
                row.rel
            }
        })
        .collect()
}

/// A message, and everything it leads to.
fn told(app: &mut App, message: Message) {
    let task = app.update(message);
    settle(app, task);
}

/// Asked for, what the tree leaves out stands in it in its place — the
/// root's and each open folder's, a folder left out a row that is read
/// when it is opened — and is found by the view's search. The project is
/// as it was: none of them is among its files. Asked for no longer, they
/// are gone.
#[test]
fn ignored_files_stand_in_the_tree_while_asked_for() {
    let mut app = app_with_ignored("ignored-shown");
    let project_files = |app: &App| -> Vec<String> {
        let files = &app.proj.project.as_ref().unwrap().files;
        files.iter().map(|f| f.rel.clone()).collect()
    };
    let before = rows(&app);
    let files_before = project_files(&app);
    assert_eq!(before, ["src/", ".ignore", "notes.txt"]);
    assert!(!app.show_ignored);

    told(&mut app, Message::Window(WindowMsg::ToggleIgnoredFiles));
    assert!(app.show_ignored);
    assert_eq!(
        rows(&app),
        [
            "node_modules/",
            "out/",
            "src/",
            ".env",
            ".ignore",
            "notes.txt",
            "server.log"
        ]
    );
    for rel in [".env", "server.log", "out", "node_modules"] {
        assert!(app.left_out_row(rel), "{rel} is not the project's");
    }
    for rel in ["src", ".ignore", "notes.txt", "src/lib.rs"] {
        assert!(!app.left_out_row(rel), "{rel} is the project's");
    }
    assert_eq!(project_files(&app), files_before);

    // A folder of the project, opened: what it leaves out with its own.
    told(
        &mut app,
        Message::Project(ProjectMsg::ToggleDir("src".into())),
    );
    assert_eq!(rows(&app)[2..5], ["src/", "src/lib.rs", "src/trace.log"]);
    assert!(app.left_out_row("src/trace.log"));
    // A folder left out, opened: read then, everything in it.
    assert!(!app.proj.left_out.listed.contains_key("out"));
    told(
        &mut app,
        Message::Project(ProjectMsg::ToggleDir("out".into())),
    );
    assert_eq!(rows(&app)[1..4], ["out/", "out/deep/", "out/app.js"]);
    assert!(app.left_out_row("out/deep") && app.left_out_row("out/app.js"));
    // And one in it, not before it is opened in its turn.
    assert!(!app.proj.left_out.listed.contains_key("out/deep"));
    told(
        &mut app,
        Message::Project(ProjectMsg::ToggleDir("out/deep".into())),
    );
    assert!(rows(&app).contains(&"out/deep/more.js".to_string()));

    // The view's search finds them; the project's own does not.
    let found = |app: &App, typed: &str| -> Vec<String> {
        crate::ui::files_shown_found(app, typed)
            .into_iter()
            .map(|f| f.rel.into_owned())
            .collect()
    };
    assert_eq!(found(&app, ".env"), [".env"]);
    assert_eq!(found(&app, "more.js"), ["out/deep/more.js"]);
    assert!(found(&app, "node_mod").contains(&"node_modules".to_string()));
    let project = app.proj.project.as_ref().unwrap();
    assert!(crate::ui::files_found(project, ".env").is_empty());

    // An ignored file opens as any file does.
    open_synchronously(&mut app, ".env", None);
    assert_eq!(app.active_viewer().unwrap().rel, ".env");

    told(&mut app, Message::Window(WindowMsg::ToggleIgnoredFiles));
    assert!(!app.show_ignored);
    assert!(!rows(&app).iter().any(|row| row == ".env" || row == "out/"));
    assert!(app.proj.left_out.listed.is_empty() && app.proj.left_out.tree.is_none());
    assert!(found(&app, ".env").is_empty());
    assert_eq!(project_files(&app), files_before);
}

/// They are read only while the tree is on screen, and for the folders
/// that show: another view in front, or the sidebar put away, reads
/// nothing, and the tree brought back reads then.
#[test]
fn ignored_files_are_read_while_the_tree_shows() {
    let mut app = app_with_ignored("ignored-while-shown");
    app.sidebar = SidebarTab::Outline;
    told(&mut app, Message::Window(WindowMsg::ToggleIgnoredFiles));
    assert!(app.show_ignored && app.proj.left_out.listed.is_empty());
    // A folder open under a closed one does not show: not read.
    app.proj.expanded.insert("out/deep".into());
    app.sidebar = SidebarTab::Files;
    told(&mut app, Message::Noop);
    let mut read: Vec<&str> = app
        .proj
        .left_out
        .listed
        .keys()
        .map(String::as_str)
        .collect();
    read.sort();
    assert_eq!(read, [""]);
    assert!(rows(&app).contains(&".env".to_string()));
}

/// An ignored file made, or gone, in a folder shown is in the tree, or out
/// of it, without being asked for again: its folder is read anew when a
/// change in it is told of, when the project's tree is read again, and
/// when the window comes back to the front.
#[test]
fn ignored_rows_follow_the_disk() {
    let mut app = app_with_ignored("ignored-follow");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    told(&mut app, Message::Window(WindowMsg::ToggleIgnoredFiles));
    assert!(!rows(&app).contains(&"debug.log".to_string()));

    // Told of as a watcher tells of it.
    std::fs::write(root.join("debug.log"), "x\n").unwrap();
    app.left_out_changed(&["debug.log".to_string()]);
    told(&mut app, Message::Noop);
    assert!(rows(&app).contains(&"debug.log".to_string()));

    // Gone, and the tree read again (a file of the project's made).
    std::fs::remove_file(root.join("debug.log")).unwrap();
    std::fs::write(root.join("fresh.txt"), "x\n").unwrap();
    let (seq, stamp) = (app.proj.tree_rescans.1 + 1, app.stamp());
    told(
        &mut app,
        Message::Project(ProjectMsg::TreeUpdated {
            stamp,
            seq,
            result: fs_scan::scan(root.clone()),
            report: Default::default(),
        }),
    );
    let shown = rows(&app);
    assert!(shown.contains(&"fresh.txt".to_string()), "{shown:?}");
    assert!(!shown.contains(&"debug.log".to_string()), "{shown:?}");
    assert!(shown.contains(&".env".to_string()), "{shown:?}");
    // What was the project's and is ignored now is theirs, not twice.
    assert!(!app.left_out_row("fresh.txt"));

    // In a folder no change is told of, made while the window was away.
    std::fs::create_dir_all(root.join("node_modules/other")).unwrap();
    told(
        &mut app,
        Message::Project(ProjectMsg::ToggleDir("node_modules".into())),
    );
    assert!(rows(&app).contains(&"node_modules/other/".to_string()));
    std::fs::create_dir_all(root.join("node_modules/third")).unwrap();
    app.left_out_all_stale();
    told(&mut app, Message::Noop);
    assert!(rows(&app).contains(&"node_modules/third/".to_string()));

    // A folder closed and opened is read as it is then.
    told(
        &mut app,
        Message::Project(ProjectMsg::ToggleDir("node_modules".into())),
    );
    std::fs::create_dir_all(root.join("node_modules/fourth")).unwrap();
    told(
        &mut app,
        Message::Project(ProjectMsg::ToggleDir("node_modules".into())),
    );
    assert!(rows(&app).contains(&"node_modules/fourth/".to_string()));
}

/// A folder with more left out than is listed says so once, on the status
/// line, and not again while it stays so.
#[test]
fn a_folder_cut_short_says_how_much_of_it_shows() {
    use clew_core::fs_scan::LeftOut;
    let mut app = app_with_ignored("ignored-cut-short");
    app.show_ignored = true;
    let cut = LeftOut {
        entries: vec![clew_protocol::DirEntry {
            name: "a.js".into(),
            is_dir: false,
        }],
        omitted: 9,
    };
    let _ = app.on_left_out_read(vec![("out".into(), Some(cut.clone()))]);
    assert_eq!(app.status, "out: showing 1 of 10 ignored entries");
    app.status.clear();
    let _ = app.on_left_out_read(vec![("out".into(), Some(cut))]);
    assert_eq!(app.status, "");
    // One that could not be asked of keeps what it had, and one never
    // listed is not asked of on every message.
    let _ = app.on_left_out_read(vec![("out".into(), None), ("gone".into(), None)]);
    assert_eq!(app.proj.left_out.listed["out"].omitted, 9);
    assert!(app.proj.left_out.listed["gone"].entries.is_empty());
}

/// The palette's command brings the Files view forward with it: asked for
/// by name with another view in front, its rows are there to see.
#[test]
fn asked_for_by_name_the_files_view_comes_forward() {
    let mut app = app_with_ignored("ignored-by-name");
    app.sidebar = SidebarTab::Outline;
    app.show_left_sidebar = false;
    assert!(
        app.palette_commands()
            .iter()
            .any(|command| command.title == "View: Show Ignored Files")
    );
    told(&mut app, Message::Window(WindowMsg::IgnoredFilesAsked));
    assert!(app.show_ignored && app.show_left_sidebar);
    assert_eq!(app.sidebar, SidebarTab::Files);
    assert!(rows(&app).contains(&".env".to_string()));
    assert!(
        app.palette_commands()
            .iter()
            .any(|command| command.title == "View: Hide Ignored Files")
    );
}

/// A file of variables, opened from the tree, is not what a question with
/// nothing else to stand on is answered from: its values, hidden on screen
/// until asked for, do not go to the model unasked. Code read so still is.
#[test]
fn a_file_of_variables_is_not_sent_with_a_question_unasked() {
    let mut app = app_with_ignored("ignored-env-unasked");
    told(&mut app, Message::Window(WindowMsg::ToggleIgnoredFiles));
    open_synchronously(&mut app, ".env", None);
    let viewer = app.active_viewer().unwrap();
    assert_eq!(viewer.rel, ".env");
    assert!(viewer.source.contains("KEY=secret"));
    assert_eq!(
        viewer.data.as_ref().map(|data| data.origin),
        Some(crate::editor::data::Origin::Env)
    );
    assert!(app.open_file_pin().is_none());
    open_synchronously(&mut app, "src/lib.rs", None);
    assert!(app.open_file_pin().is_some());
}
