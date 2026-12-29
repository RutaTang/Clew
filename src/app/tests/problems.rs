//! Problems (`app::problems`): what the language servers say is wrong —
//! where each is marked in its file, the list of them, and the keys that
//! step through a file's.

use super::*;
use crate::app::problems::{MARKED_LINES_MOST, marked};
use crate::{ProblemFilter, ReadLevel};

/// One thing a server says: from (line, character) to (line, character),
/// how grave, and in which words.
type Said<'a> = ((u64, u64), (u64, u64), u64, &'a str);

/// A publishDiagnostics for `path`: `said`, each by `rustc` under `E0308`.
fn says(path: &Path, said: &[Said<'_>]) -> serde_json::Value {
    let diagnostics: Vec<serde_json::Value> = said
        .iter()
        .map(|(start, end, severity, message)| {
            serde_json::json!({
                "range": {
                    "start": {"line": start.0, "character": start.1},
                    "end": {"line": end.0, "character": end.1}
                },
                "severity": severity,
                "source": "rustc",
                "code": "E0308",
                "message": message
            })
        })
        .collect();
    serde_json::json!({
        "jsonrpc": "2.0",
        "method": "textDocument/publishDiagnostics",
        "params": {"uri": lsp::client::path_to_uri(path), "diagnostics": diagnostics}
    })
}

/// `what`, published by `server` and read by the app once its client has
/// it.
async fn told(
    app: &mut App,
    client: &lsp::client::LspClient,
    server: &StubServer,
    what: serde_json::Value,
) {
    let before = client.snapshot().unwrap().diag_version;
    server.notify.send(what).unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while client.snapshot().unwrap().diag_version == before {
        assert!(std::time::Instant::now() < deadline, "never published");
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    app.sync_lsp_snapshots();
}

/// A project of `files` with the first open, and Rust's server ready.
async fn reading(
    tag: &str,
    files: &[(&str, &str)],
) -> (App, PathBuf, lsp::client::LspClient, StubServer) {
    let mut app = scanned_app_with(tag, files);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    open_synchronously(&mut app, files[0].0, None);
    // The offer of a language server, put away: it holds the keys, and
    // answered later it would take the server's place.
    dismiss_overlays(&mut app);
    assert!(crate::ui::active_overlay(&app).is_none());
    let (client, server) = stub_lsp_server(&root, StubAnswers::Nothing).await;
    app.proj
        .link
        .lsp
        .insert("rust".into(), LspSlot::Ready(client.clone()));
    app.sync_lsp_snapshots();
    (app, root, client, server)
}

const MATCH: &str = "fn main() {\n    let x: u32 = match y {\n        Some(v) => v,\n        None => \"no\",\n    };\n}\n";

/// A problem that spans several lines is underlined on each of them — to
/// the line's end on its first, a line's own words on those between, up to
/// where it ends on its last — and the peek answers on all of it. It was
/// marked under its first character alone, and answered there.
#[tokio::test(flavor = "multi_thread")]
async fn a_problem_is_marked_on_every_line_of_its_range() {
    let (mut app, root, client, server) = reading("problems-marked", &[("a.rs", MATCH)]).await;
    let file = root.join("a.rs");
    let said = [
        // The match, from its keyword to its closing brace.
        ((1, 17), (4, 5), 1, "mismatched arms"),
        // The first line whole, written as ending where the next begins.
        ((0, 0), (1, 0), 2, "unused function"),
        // A whole item, longer than is marked.
        ((2, 8), (2 + MARKED_LINES_MOST as u64, 1), 3, "too long"),
    ];
    told(&mut app, &client, &server, says(&file, &said)).await;

    let pane = app.proj.active;
    let v = app.proj.panes[pane].as_ref().unwrap();
    let of = |message: &str| {
        let all = app.file_diagnostics("rust", &file).expect("read");
        let (d, encoding) = all
            .into_iter()
            .find(|(d, _)| d.message == message)
            .expect("said");
        let spans = marked(v, d, encoding);
        let spans = spans
            .into_iter()
            .map(|(line, from, to)| (line, from.0, to.0));
        spans.collect::<Vec<_>>()
    };
    let len = |line: usize| v.line_len(line);
    assert_eq!(
        of("mismatched arms"),
        [(1, 17, len(1)), (2, 8, len(2)), (3, 8, len(3)), (4, 4, 5)]
    );
    assert_eq!(of("unused function"), [(0, 0, len(0))]);
    assert_eq!(of("too long"), [(2, 8, len(2))], "its first line alone");

    // Underlined so in the code, each in its own colour.
    let marks = app.code_highlights(pane, v);
    let underlined = |line: usize, kind: codeview::HlKind| {
        marks.iter().any(|h| h.line == line && h.kind == kind)
    };
    for line in 1..=4 {
        assert!(underlined(line, codeview::HlKind::DiagError), "line {line}");
    }
    assert!(underlined(0, codeview::HlKind::DiagWarn));
    assert!(!underlined(1, codeview::HlKind::DiagWarn));

    // And said wherever it is underlined, the gravest of what is there.
    let at = |line: usize, col: usize| app.problem_at(pane, line, col);
    let third = at(3, 12).expect("on a line between");
    assert_eq!(third.severity, 1);
    assert!(third.words.contains("mismatched arms"), "{third:?}");
    assert!(third.words.contains("rustc(E0308)"), "{third:?}");
    assert!(at(4, 4).is_some(), "on its last line");
    assert!(at(4, 5).is_none(), "not past its end");
    assert!(at(3, 2).is_none(), "nor in a line's indentation");
    assert_eq!(at(0, 3).expect("the warning").severity, 2);
    assert_eq!(at(2, 10).expect("the gravest there").severity, 1);
}

const TWO: &[(&str, &str)] = &[
    (
        "a.rs",
        "fn a() {\n    let x = 1;\n    let y = 2;\n    let z = 3;\n}\n\nfn b() {}\n",
    ),
    ("b.rs", "fn c() {\n    c();\n    let w = 4;\n}\n"),
];

/// What `a.rs` and `b.rs` have wrong, and what is said of a file outside
/// the project.
async fn two_files(tag: &str) -> (App, PathBuf, lsp::client::LspClient, StubServer) {
    let (mut app, root, client, server) = reading(tag, TWO).await;
    let a = [
        ((3, 8), (3, 9), 2, "unused variable: `z`"),
        ((1, 4), (1, 7), 1, "mismatched\n   types"),
        ((6, 0), (6, 2), 4, "a hint"),
    ];
    told(&mut app, &client, &server, says(&root.join("a.rs"), &a)).await;
    let b = [((2, 8), (2, 9), 1, "cannot find value")];
    told(&mut app, &client, &server, says(&root.join("b.rs"), &b)).await;
    let elsewhere = [((0, 0), (0, 1), 1, "a library's")];
    let outside = says(Path::new("/elsewhere/lib.rs"), &elsewhere);
    told(&mut app, &client, &server, outside).await;
    (app, root, client, server)
}

/// The list is of the file being read, or of every file of the project a
/// server has spoken of — file by file, and down each. A hint is no
/// problem, and neither is what a server says of a library it reads.
#[tokio::test(flavor = "multi_thread")]
async fn the_problems_of_a_file_and_of_the_project_are_listed() {
    let (app, root, _client, _server) = two_files("problems-listed").await;
    let listed = |level: ReadLevel| {
        let all = app.problems(level);
        all.iter()
            .map(|p| (p.rel.clone(), p.said.line, p.said.severity, p.words()))
            .collect::<Vec<_>>()
    };
    let of_a = [
        ("a.rs".to_string(), 1, 1, "mismatched types".to_string()),
        ("a.rs".to_string(), 3, 2, "unused variable: `z`".to_string()),
    ];
    assert_eq!(listed(ReadLevel::File), of_a);
    let of_b = ("b.rs".to_string(), 2, 1, "cannot find value".to_string());
    assert_eq!(
        listed(ReadLevel::Project),
        [of_a[0].clone(), of_a[1].clone(), of_b]
    );
    let first = &app.problems(ReadLevel::Project)[0];
    assert_eq!(first.abs, root.join("a.rs"));

    assert!(ProblemFilter::All.shows(1) && ProblemFilter::All.shows(3));
    assert!(ProblemFilter::Errors.shows(1) && !ProblemFilter::Errors.shows(2));
    assert!(ProblemFilter::Warnings.shows(2) && !ProblemFilter::Warnings.shows(1));
}

/// F8 goes to the next problem of the file after the caret, and ⇧F8 to
/// the one before, round from the last to the first. With none in the
/// file the keys say so, where they did nothing.
#[tokio::test(flavor = "multi_thread")]
async fn the_keys_step_through_a_files_problems() {
    let (mut app, root, client, server) = two_files("problems-stepped").await;
    let caret = |app: &App| app.active_viewer().unwrap().caret;
    let step = |app: &mut App, forward: bool| {
        let _ = app.update(Message::Reading(ReadingMsg::ProblemStep(forward)));
    };
    app.active_viewer_mut().unwrap().caret = Some((0, 0));
    step(&mut app, true);
    assert_eq!(caret(&app), Some((1, 4)));
    step(&mut app, true);
    assert_eq!(caret(&app), Some((3, 8)));
    step(&mut app, true);
    assert_eq!(caret(&app), Some((1, 4)), "round to the first");
    step(&mut app, false);
    assert_eq!(caret(&app), Some((3, 8)), "and back to the last");
    step(&mut app, false);
    assert_eq!(caret(&app), Some((1, 4)));

    // The keys themselves, while the code has them.
    use iced::keyboard::{Key, Modifiers, key::Named};
    app.code_focused = true;
    let _ = app.handle_key(Key::Named(Named::F8), Modifiers::default());
    assert_eq!(caret(&app), Some((3, 8)));
    let _ = app.handle_key(Key::Named(Named::F8), Modifiers::SHIFT);
    assert_eq!(caret(&app), Some((1, 4)));
    // A chord is some other command's.
    let _ = app.handle_key(Key::Named(Named::F8), Modifiers::ALT);
    assert_eq!(caret(&app), Some((1, 4)));

    // None left in the file: said, and the caret stays.
    told(&mut app, &client, &server, says(&root.join("a.rs"), &[])).await;
    app.status.clear();
    step(&mut app, true);
    assert_eq!(caret(&app), Some((1, 4)));
    assert_eq!(app.status, "No Diagnosis");
}

/// The status bar's counts open the view on the file being read, and a
/// row of it goes to its problem: the file, at the place its server named.
#[tokio::test(flavor = "multi_thread")]
async fn a_problem_of_the_list_is_gone_to() {
    let (mut app, root, _client, _server) = two_files("problems-opened").await;
    app.show_left_sidebar = false;
    app.proj.problems_level = ReadLevel::Project;
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsShow));
    assert!(app.show_left_sidebar);
    assert_eq!(app.sidebar, SidebarTab::Problems);
    assert_eq!(app.proj.problems_level, ReadLevel::File);

    let (abs, line, character, encoding) = {
        let all = app.problems(ReadLevel::Project);
        let other = all.iter().find(|p| p.rel == "b.rs").expect("b.rs's");
        let d = other.said;
        (other.abs.clone(), d.line, d.char_start, other.encoding)
    };
    assert_eq!(abs, root.join("b.rs"));
    let _ = app.update(Message::Reading(ReadingMsg::ProblemOpen {
        abs: abs.clone(),
        line,
        character,
        encoding,
    }));
    land_active_load(&mut app, abs, Some(line + 1));
    let v = app.active_viewer().unwrap();
    assert_eq!(v.rel, "b.rs");
    assert_eq!(v.caret, Some((2, 8)), "at the place the server named");
}

/// The list against a real rust-analyzer: scan → open → start the server →
/// what it says of a file with two mistakes is listed with where each ends,
/// marked within its lines, and stepped to. Ignored by default (it starts
/// rust-analyzer, which runs `cargo check`); run explicitly.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "spawns the developer's rust-analyzer; run explicitly"]
async fn live_problems_through_app() {
    let ra = match std::env::var_os("CLEW_TEST_RUST_ANALYZER") {
        Some(named) => PathBuf::from(named),
        None => PathBuf::from(std::env::var("HOME").unwrap()).join(".cargo/bin/rust-analyzer"),
    };
    assert!(ra.exists(), "needs rust-analyzer at {ra:?}");

    let root = test_dir("app-live-problems");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join(".clew")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join(".clew/lsp.toml"),
        format!("[rust]\ncommand = {:?}\n", ra.to_string_lossy()),
    )
    .unwrap();
    // An arm of another type (line 7) and a call short of its argument
    // (line 9).
    let src = "fn origin(n: u32) -> u32 {\n    n\n}\n\nfn main() {\n    let x: u32 = match origin(1) {\n        0 => 1,\n        _ => \"no\",\n    };\n    let _ = origin();\n    let _ = x;\n}\n";
    std::fs::write(root.join("src/main.rs"), src).unwrap();
    let root = root.canonicalize().unwrap();

    let mut app = blank_app();
    scan_synchronously(&mut app, root.clone());
    open_synchronously(&mut app, "src/main.rs", None);
    dismiss_overlays(&mut app);

    let server = app.proj.lsp_config.resolve("rust").unwrap();
    let client = lsp::client::LspClient::start(&server.command.unwrap(), &[], &root, None)
        .await
        .unwrap();
    app.lsp_gen.insert("rust".into(), 1);
    let _ = app.update(Message::Lsp(LspMsg::StartResult {
        stamp: app.transport_stamp(),
        language: "rust".into(),
        generation: 1,
        result: Ok(client.clone()),
    }));

    // Until it has said both mistakes (its own reading, then cargo's).
    let lines = |app: &App| {
        let all = app.problems(ReadLevel::File);
        let errors = all.iter().filter(|p| p.said.severity == 1);
        errors.map(|p| p.said.line).collect::<Vec<_>>()
    };
    for _ in 0..240 {
        app.sync_lsp_snapshots();
        let said = lines(&app);
        if said.contains(&7) && said.contains(&9) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    }
    let pane = app.proj.active;
    {
        let v = app.proj.panes[pane].as_ref().unwrap();
        let all = app.problems(ReadLevel::File);
        for p in &all {
            let d = p.said;
            let spans = marked(v, d, p.encoding);
            eprintln!(
                "{}:{}:{} to {:?} severity {} {:?} {:?} marked {:?}",
                p.rel,
                d.line,
                d.char_start,
                d.last,
                d.severity,
                d.origin(),
                d.message,
                spans
                    .iter()
                    .map(|(l, a, b)| (*l, a.0, b.0))
                    .collect::<Vec<_>>()
            );
            assert_eq!(p.rel, "src/main.rs");
            assert!(d.last >= (d.line, d.char_start), "ends after it begins");
            // Marked on lines the file has, within each line's own length.
            assert!(!spans.is_empty());
            for (line, from, to) in spans {
                assert!(from.0 <= to.0 && to.0 <= v.line_len(line), "line {line}");
            }
        }
    }
    let said = lines(&app);
    assert!(said.contains(&7), "the arm of another type: {said:?}");
    assert!(
        said.contains(&9),
        "the call short of its argument: {said:?}"
    );

    // The key goes to the first of them, and the peek there says it.
    let _ = app.update(Message::Reading(ReadingMsg::ProblemStep(true)));
    let v = app.active_viewer().unwrap();
    let (line, _) = v.caret.expect("a caret");
    let first = app.problems(ReadLevel::File)[0].said.line;
    assert_eq!(line, first);
}
