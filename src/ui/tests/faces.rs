//! Authors' pictures in the window (`app::faces`, `ui::face`): who is asked
//! about and when, what is kept, and the lists drawn over themselves as
//! pictures come.

use super::*;
use crate::app::faces::{Answer, Face, Home, Looked, Verdict, keep_as};
use clew_protocol::LogCommit;
use iced::widget::image::Handle;

fn home() -> Home {
    Home {
        owner: "ada".into(),
        repo: "engine".into(),
    }
}

/// Commit `n`, by `author`: each an hour older than the one before.
fn commit(n: usize, author: &str) -> LogCommit {
    LogCommit {
        sha: format!("{n:040x}"),
        parents: Vec::new(),
        author: author.into(),
        time: 1_700_000_000 - n as i64 * 3600,
        subject: format!("Change {n}"),
        refs: Vec::new(),
    }
}

/// The reader's window on History, its view listing `commits`.
fn history_of(commits: Vec<LogCommit>) -> App {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::History;
    app.proj.git_log.graph = crate::app::history::graph_rows(&commits);
    app.proj.git_log.commits = commits;
    app
}

/// The folder a test's pictures are kept in, empty.
fn kept_in(tag: &str) -> crate::app::tests::DataDirOverride {
    let dir = crate::app::tests::test_dir(tag);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    crate::app::tests::data_dir_override(&dir)
}

/// The host is asked once about everyone listed, after the project's
/// origin was read; a picture is drawn when it has come, an initial until
/// then and for whom the host knows no one; a host that refused is left
/// alone. The window is drawn over itself at every step: a disc that was
/// an initial becomes a picture in the same row.
#[test]
fn authors_are_asked_about_once_and_drawn_as_their_pictures_come() {
    let _kept = kept_in("faces-asked-once");
    let mut app = history_of(vec![
        commit(1, "Ada"),
        commit(2, "Bob"),
        commit(3, "Ada"),
        commit(4, "Cy"),
    ]);
    let mut renderer = window_renderer();
    let size = Size::new(1000.0, 700.0);
    let mut cache = Cache::default();
    let mut redraw = |app: &App, cache: Cache| {
        let mut ui = UserInterface::build(crate::ui::view(app), size, cache, &mut renderer);
        ui.draw(
            &mut renderer,
            &app.theme(),
            &iced::advanced::renderer::Style {
                text_color: crate::theme::fg(),
            },
            mouse::Cursor::Unavailable,
        );
        ui.into_cache()
    };
    cache = redraw(&app, cache);

    // The origin first: no host is asked before the project's own is known.
    assert!(app.sync_faces().is_some(), "the origin is not read");
    assert!(app.sync_faces().is_none(), "the origin is read twice");
    assert!(app.proj.faces.of("Ada").is_none());
    app.on_faces_home(Some(home()));
    assert!(app.sync_faces().is_some(), "the host is not asked");
    assert!(app.sync_faces().is_none(), "the host is asked twice");
    for author in ["Ada", "Bob", "Cy"] {
        assert!(
            matches!(app.proj.faces.of(author), Some(Face::Asked)),
            "{author}"
        );
    }
    cache = redraw(&app, cache);

    let _ = app.on_faces_looked(Looked {
        answers: vec![
            (
                "Ada".into(),
                Answer::At("https://avatars.githubusercontent.com/u/1?v=4&s=64".into()),
            ),
            ("Bob".into(), Answer::Nobody),
            ("Cy".into(), Answer::Unanswered),
        ],
        verdict: Verdict::Refused,
        newest_asked: true,
    });
    assert!(matches!(app.proj.faces.of("Ada"), Some(Face::Asked)));
    assert!(matches!(app.proj.faces.of("Bob"), Some(Face::Nobody)));
    assert!(matches!(app.proj.faces.of("Cy"), Some(Face::Wanted)));
    assert_eq!(
        app.proj.faces.coming(),
        (1, 0),
        "Ada's picture is not on its way"
    );
    // Refused: Cy is still to ask about, and the host is left alone.
    assert!(
        app.sync_faces().is_none(),
        "a host that refused is asked again"
    );
    cache = redraw(&app, cache);

    let _ = app.on_face_came("Ada".into(), Some(Handle::from_rgba(2, 2, vec![200; 16])));
    assert!(app.proj.faces.picture("Ada").is_some());
    assert_eq!(app.proj.faces.coming(), (0, 0));
    cache = redraw(&app, cache);

    // The margin's History and Time Travel's banner draw the same discs.
    app.show_right_panel = true;
    app.margin_tab = crate::MarginTab::History;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let listed = |n: usize, author: &str| crate::git::HistCommit {
        sha: format!("{n:040x}"),
        author: author.into(),
        time: 1_700_000_000 - n as i64 * 3600,
        subject: format!("Change {n}"),
        path: "src/lib.rs".into(),
    };
    app.proj.margin_history = Some((abs, Some(Ok(vec![listed(1, "Ada"), listed(9, "Di")]))));
    // Di is new, the host still left alone: met, and not asked about.
    assert!(app.sync_faces().is_none());
    assert!(matches!(app.proj.faces.of("Di"), Some(Face::Wanted)));
    cache = redraw(&app, cache);
    let _ = cache;

    // A picture that did not come leaves its author with no one's.
    let mut app = history_of(vec![commit(1, "Ada")]);
    app.on_faces_home(Some(home()));
    assert!(app.sync_faces().is_some());
    let _ = app.on_faces_looked(Looked {
        answers: vec![(
            "Ada".into(),
            Answer::At("https://avatars.githubusercontent.com/u/1?v=4&s=64".into()),
        )],
        verdict: Verdict::Answered,
        newest_asked: true,
    });
    let _ = app.on_face_came("Ada".into(), None);
    assert!(matches!(app.proj.faces.of("Ada"), Some(Face::Nobody)));
    assert!(app.sync_faces().is_none(), "asked again in the same run");
}

/// A later run draws what was kept at once and asks only about whoever is
/// not kept; a project whose origin is not on GitHub asks nothing, and a
/// repository its host shows to no one is asked about once.
#[test]
fn kept_pictures_are_drawn_at_once_and_only_the_rest_is_asked_about() {
    let _kept = kept_in("faces-kept-run");
    keep_as(&home(), "Ada", &crate::app::faces::tests::png(64, 64));
    keep_as(&home(), "Bob", &[]);
    let mut app = history_of(vec![commit(1, "Ada"), commit(2, "Bob")]);
    app.on_faces_home(Some(home()));
    assert!(
        app.sync_faces().is_none(),
        "asked about authors that are kept"
    );
    assert!(app.proj.faces.picture("Ada").is_some());
    assert!(matches!(app.proj.faces.of("Bob"), Some(Face::Nobody)));

    // A page further down names someone new: asked about, alone.
    let mut commits = app.proj.git_log.commits.clone();
    commits.push(commit(3, "Cy"));
    app.proj.git_log.graph = crate::app::history::graph_rows(&commits);
    app.proj.git_log.commits = commits;
    assert!(
        app.sync_faces().is_some(),
        "a new author is not asked about"
    );
    assert!(matches!(app.proj.faces.of("Cy"), Some(Face::Asked)));
    assert!(app.proj.faces.picture("Ada").is_some());

    // Closed: everyone waiting is no one's, and nothing more is asked.
    let _ = app.on_faces_looked(Looked {
        answers: vec![("Cy".into(), Answer::Unanswered)],
        verdict: Verdict::Closed,
        newest_asked: false,
    });
    assert!(matches!(app.proj.faces.of("Cy"), Some(Face::Nobody)));
    let mut commits = app.proj.git_log.commits.clone();
    commits.push(commit(4, "Di"));
    app.proj.git_log.graph = crate::app::history::graph_rows(&commits);
    app.proj.git_log.commits = commits;
    assert!(
        app.sync_faces().is_none(),
        "a closed repository is asked again"
    );

    // An origin anywhere else: nothing is asked, whoever is listed.
    let mut app = history_of(vec![commit(1, "Ada")]);
    assert!(app.sync_faces().is_some());
    app.on_faces_home(None);
    assert!(app.sync_faces().is_none());
    assert!(app.proj.faces.of("Ada").is_none());
    crate::ui::tests::draw_small(&app, Size::new(1000.0, 700.0), std::iter::empty());
}
