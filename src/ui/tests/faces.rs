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

/// A page of the history read anew from its top — another search's, the
/// hundred after a pull — names its own authors, and they are met: told
/// from the page before it by its commits, where as many commits read as
/// soon as the last were taken for the same page, and whoever was new in
/// them stayed an initial. The file's own history beside the code is told
/// the same way, and the commit a search names by its id is one listed.
#[test]
fn a_page_read_anew_meets_its_own_authors() {
    let _kept = kept_in("faces-page-anew");
    let page = |from: usize, author: &str| -> Vec<LogCommit> {
        (from..from + 100).map(|n| commit(n, author)).collect()
    };
    let mut app = history_of(page(1, "Ada"));
    app.on_faces_home(Some(home()));
    assert!(app.sync_faces().is_some());
    let _ = app.on_faces_looked(Looked {
        answers: vec![("Ada".into(), Answer::Nobody)],
        verdict: Verdict::Answered,
        newest_asked: true,
    });
    // Asked for again from its top: the page before it stays listed until
    // the new one has come (`load_history_page`), and the window is drawn
    // in between.
    app.proj.git_log.generation += 1;
    assert!(app.sync_faces().is_none());
    let commits = page(101, "Bob");
    app.proj.git_log.graph = crate::app::history::graph_rows(&commits);
    app.proj.git_log.commits = commits;
    assert!(app.sync_faces().is_some(), "the new page's author is unmet");
    assert!(matches!(app.proj.faces.of("Bob"), Some(Face::Asked)));
    let _ = app.on_faces_looked(Looked {
        answers: vec![("Bob".into(), Answer::Nobody)],
        verdict: Verdict::Answered,
        newest_asked: false,
    });

    // The file's history: as many commits, from the same first to the same
    // last, and another author's between them.
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let listed = |n: usize, at: usize, author: &str| crate::git::HistCommit {
        sha: format!("{n:040x}"),
        author: author.into(),
        time: 1_700_000_000 - at as i64 * 3600,
        subject: format!("Change {n}"),
        path: "src/lib.rs".into(),
    };
    let of_file = |middle: crate::git::HistCommit| {
        Some(Ok(vec![listed(1, 1, "Ada"), middle, listed(3, 3, "Ada")]))
    };
    app.proj.margin_history = Some((abs.clone(), of_file(listed(2, 2, "Ada"))));
    assert!(app.sync_faces().is_none(), "no one new, and someone asked");
    app.proj.margin_history = Some((abs, of_file(listed(7, 2, "Cy"))));
    assert!(app.sync_faces().is_some(), "the file's new author is unmet");
    assert!(matches!(app.proj.faces.of("Cy"), Some(Face::Asked)));
    let _ = app.on_faces_looked(Looked {
        answers: vec![("Cy".into(), Answer::Nobody)],
        verdict: Verdict::Answered,
        newest_asked: false,
    });

    // The commit a search names by its id, drawn over what its words find.
    app.proj.git_log.by_id = Some((
        "00000000000000000000000000000000000003e8".into(),
        Ok(Some(clew_protocol::CommitDetail {
            sha: format!("{:040x}", 1000),
            parents: Vec::new(),
            author: "Di".into(),
            time: 1_600_000_000,
            message: "Change 1000".into(),
            files: Vec::new(),
            more_files: 0,
        })),
    ));
    assert!(app.sync_faces().is_some(), "the commit found is unmet");
    assert!(matches!(app.proj.faces.of("Di"), Some(Face::Asked)));
}

/// Every picture kept in the data folder in place, made as old as one that
/// is asked for again.
fn age_kept_pictures() {
    let dir = clew_core::lsp::store::data_root().unwrap().join("faces");
    let long_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(30 * 24 * 3600);
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let file = std::fs::File::options()
            .write(true)
            .open(entry.path())
            .unwrap();
        file.set_modified(long_ago).unwrap();
    }
}

/// A commit the host does not have — work not pushed — does not make its
/// author no one: an older commit of theirs is asked about, once, and only
/// when the host has not that one either are they no one's for the run. A
/// picture kept from before stays where it is drawn through all of it: it
/// gave way to an initial the moment its author's newest commit was one
/// not pushed.
#[test]
fn a_commit_the_host_has_not_leaves_its_authors_picture() {
    let _kept = kept_in("faces-not-pushed");
    let mut app = history_of(vec![commit(1, "Ada"), commit(2, "Bob"), commit(3, "Ada")]);
    app.on_faces_home(Some(home()));
    assert!(app.sync_faces().is_some());
    let unknown = |authors: &[&str]| Looked {
        answers: authors
            .iter()
            .map(|author| (author.to_string(), Answer::Unknown))
            .collect(),
        verdict: Verdict::Answered,
        newest_asked: true,
    };
    let _ = app.on_faces_looked(unknown(&["Ada", "Bob"]));
    // Bob has one commit listed, and it is not the host's: no one's. Ada
    // has an older one to ask about.
    assert!(matches!(app.proj.faces.of("Bob"), Some(Face::Nobody)));
    assert!(matches!(app.proj.faces.of("Ada"), Some(Face::Wanted)));
    assert!(app.sync_faces().is_some(), "her older commit is not asked");
    assert!(matches!(app.proj.faces.of("Ada"), Some(Face::Asked)));
    let _ = app.on_faces_looked(unknown(&["Ada"]));
    assert!(matches!(app.proj.faces.of("Ada"), Some(Face::Nobody)));
    assert!(app.sync_faces().is_none(), "asked a third time");

    // A later run, her picture kept and grown old: asked for again, and
    // drawn all the while.
    let _kept = kept_in("faces-not-pushed-kept");
    keep_as(&home(), "Ada", &crate::app::faces::tests::png(64, 64));
    age_kept_pictures();
    let mut app = history_of(vec![commit(1, "Ada"), commit(3, "Ada")]);
    app.on_faces_home(Some(home()));
    assert!(app.sync_faces().is_some(), "an old picture is not renewed");
    assert!(app.proj.faces.picture("Ada").is_some());
    let _ = app.on_faces_looked(unknown(&["Ada"]));
    assert!(app.proj.faces.picture("Ada").is_some(), "gone at once");
    assert!(app.sync_faces().is_some(), "her older commit is not asked");
    let _ = app.on_faces_looked(unknown(&["Ada"]));
    assert!(app.proj.faces.picture("Ada").is_some(), "gone in the end");
    assert!(app.sync_faces().is_none());
}

/// The host is asked no more in an hour than leaves it some to answer: it
/// answers sixty questions an hour to one address, Clew's look for a new
/// version among them. A history of many authors, most of them the host's
/// newest commits do not name, went on asking until it was refused.
#[test]
fn the_host_is_asked_only_so_much_in_an_hour() {
    let _kept = kept_in("faces-an-hour");
    let authors: Vec<String> = (0..300).map(|n| format!("Author {n}")).collect();
    let commits = authors
        .iter()
        .enumerate()
        .map(|(n, author)| commit(n + 1, author))
        .collect();
    let mut app = history_of(commits);
    app.on_faces_home(Some(home()));
    // Each asking answers for no one: everyone is still to ask about.
    let mut askings = 0;
    while askings < 60 && app.sync_faces().is_some() {
        askings += 1;
        let asked: Vec<String> = authors
            .iter()
            .filter(|author| matches!(app.proj.faces.of(author), Some(Face::Asked)))
            .cloned()
            .collect();
        assert!(!asked.is_empty());
        let _ = app.on_faces_looked(Looked {
            answers: asked
                .into_iter()
                .map(|author| (author, Answer::Unanswered))
                .collect(),
            verdict: Verdict::Answered,
            newest_asked: true,
        });
    }
    // Four questions at the most the first time, three each time after.
    assert!((1..=7).contains(&askings), "{askings} askings in the hour");
    assert!(
        authors
            .iter()
            .any(|author| matches!(app.proj.faces.of(author), Some(Face::Wanted))),
        "someone is still to ask about"
    );
}
