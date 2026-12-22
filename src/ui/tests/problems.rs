//! The Problems view in the window (`ui::problems`): its rows, its head,
//! the status bar's counts that open it, what stepping to a problem says —
//! and, by hand, pictures of it.

use super::pages::Window;
use super::*;
use crate::{ProblemFilter, ReadLevel, SidebarTab};

/// One thing a server says: from (line, character) to (line, character),
/// how grave, and in which words.
type Said<'a> = ((u64, u64), (u64, u64), u64, &'a str);

/// A publishDiagnostics for `path`: `said`, each by `rustc` under `E0308`.
fn says(path: &std::path::Path, said: &[Said<'_>]) -> String {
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
        "params": {
            "uri": crate::lsp::client::path_to_uri(path),
            "diagnostics": diagnostics
        }
    })
    .to_string()
}

/// The reader's app, Rust's server ready and having said `said` of each
/// file named (in the project's folder).
async fn told(said: &[(&str, &[Said<'_>])]) -> App {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let notes: Vec<String> = said
        .iter()
        .map(|(rel, said)| says(&root.join(rel), said))
        .collect();
    let files = notes.len();
    let client = stub_lsp_client_saying(&root, notes).await;
    for _ in 0..400 {
        if client.snapshot().is_ok_and(|s| s.files().count() >= files) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    app.proj
        .link
        .lsp
        .insert("rust".into(), crate::LspSlot::Ready(client));
    let _ = app.update(Message::Noop);
    app
}

const OPEN: &[Said<'_>] = &[
    ((5, 14), (5, 19), 2, "unused variable: `value`"),
    (
        (1, 3),
        (1, 9),
        1,
        "mismatched types\n  expected `u32`,\n     found `&str`",
    ),
    ((7, 0), (7, 2), 4, "a hint"),
];
const OTHER: &[Said<'_>] = &[((0, 0), (0, 2), 1, "cannot find value `total`")];

/// What can be pressed in the window, each press: read as jump mode marks
/// them.
fn presses(app: &mut App) -> Vec<Message> {
    app.jump = Some(String::new());
    let mut renderer = renderer();
    let size = Size::new(app.window_width, app.window_height);
    let view = crate::ui::view(app);
    let mut ui = UserInterface::build(view, size, Cache::default(), &mut renderer);
    let mut census = crate::ui::ring::Census::default();
    ui.operate(&renderer, &mut census);
    let presses = census.stops.into_iter().filter_map(|s| s.press).collect();
    drop(ui);
    app.jump = None;
    presses
}

/// The view lists what the servers say of the file being read — or, under
/// each file's name, of the project — each row its mark, its line and the
/// server's words, and goes to its place. The status bar's counts open it.
#[tokio::test]
async fn the_problems_view_lists_what_the_servers_say() {
    let mut app = told(&[("src/lib.rs", OPEN), ("src/other.rs", OTHER)]).await;
    let root = app.proj.project.as_ref().unwrap().root.clone();

    // The bar's counts are pressed, and open the view on this file.
    let show = presses(&mut app)
        .into_iter()
        .find(|m| matches!(m, Message::Reading(ReadingMsg::ProblemsShow)))
        .expect("the status bar's counts are a button");
    let _ = app.update(show);
    assert_eq!(app.sidebar, SidebarTab::Problems);
    assert!(app.show_left_sidebar);
    {
        let mut sim = sim_of(&app);
        // A message of several lines reads as one.
        assert!(shows(
            &mut sim,
            "mismatched types expected `u32`, found `&str`"
        ));
        assert!(shows(&mut sim, "unused variable: `value`"));
        assert!(shows(&mut sim, "rustc(E0308)"));
        assert!(!shows(&mut sim, "a hint"), "a hint is no problem");
        assert!(
            !shows(&mut sim, "cannot find value `total`"),
            "another file's"
        );
        // The switch counts what the list has of each: one error, one
        // warning.
        assert!(shows(&mut sim, "This File") && shows(&mut sim, "All"));
        assert!(text_at(&mut sim, |t| t == "1", 1).is_some());
    }
    // A row goes to its problem.
    let opens: Vec<(std::path::PathBuf, usize, usize)> = presses(&mut app)
        .into_iter()
        .filter_map(|m| match m {
            Message::Reading(ReadingMsg::ProblemOpen {
                abs,
                line,
                character,
                ..
            }) => Some((abs, line, character)),
            _ => None,
        })
        .collect();
    let open = root.join("src/lib.rs");
    assert_eq!(opens, [(open.clone(), 1, 3), (open, 5, 14)]);

    // The project's: each file's under its name.
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsLevel(
        ReadLevel::Project,
    )));
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "src/other.rs"));
        assert!(shows(&mut sim, "cannot find value `total`"));
        assert!(shows(&mut sim, "unused variable: `value`"));
    }
    // The errors alone, then what a search finds of them.
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsFilter(
        ProblemFilter::Errors,
    )));
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "cannot find value `total`"));
        assert!(!shows(&mut sim, "unused variable: `value`"));
    }
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsSearch("TOTAL".into())));
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "cannot find value `total`"));
        assert!(!shows(
            &mut sim,
            "mismatched types expected `u32`, found `&str`"
        ));
    }
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsSearch("zebra".into())));
    assert!(shows(&mut sim_of(&app), "No Matches"));
}

/// With nothing wrong the view says so — of what the filter leaves none
/// of, by its name — and while a server is still to speak it says
/// nothing: that it is at work is the status bar's to say.
#[tokio::test]
async fn the_problems_view_says_when_there_are_none() {
    let only_warnings: &[Said<'_>] = &[((5, 14), (5, 19), 2, "unused variable: `value`")];
    let mut app = told(&[("src/lib.rs", only_warnings)]).await;
    app.show_left_sidebar = true;
    app.sidebar = SidebarTab::Problems;
    app.proj.problems_filter = ProblemFilter::Errors;
    assert!(shows(&mut sim_of(&app), "No Errors"));
    app.proj.problems_filter = ProblemFilter::All;

    // Another file, of which nothing is said.
    let mut none = told(&[]).await;
    none.show_left_sidebar = true;
    none.sidebar = SidebarTab::Problems;
    assert!(shows(&mut sim_of(&none), "No Problems"));
    // No server at all: nothing is known to be wrong.
    none.proj.link.lsp.clear();
    let _ = none.update(Message::Noop);
    assert!(shows(&mut sim_of(&none), "No Problems"));
    // One starting: not known yet.
    none.proj
        .link
        .lsp
        .insert("rust".into(), crate::LspSlot::Starting);
    let _ = none.update(Message::Noop);
    {
        let mut sim = sim_of(&none);
        assert!(!shows(&mut sim, "No Problems"), "said too soon");
        assert!(shows(&mut sim, "This File"), "its head stays");
    }
    // No file open: none to be the list of.
    none.proj.panes[0] = None;
    assert!(shows(&mut sim_of(&none), "No File Open"));
}

/// Stepping to a problem puts the caret on it and says it there, in the
/// card Show Info shows — and the card stays while the code scrolls to it.
#[test]
fn stepping_to_a_problem_says_it_at_the_caret() {
    let far: &[Said<'_>] = &[
        ((1, 3), (1, 9), 1, "mismatched types"),
        ((300, 3), (300, 11), 2, "unused function"),
    ];
    // The server's side lives on a runtime of its own: the window's turns
    // run what they are asked on theirs.
    let server = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let mut app = server.block_on(told(&[("src/lib.rs", far)]));
    app.code_focused = true;
    app.proj.panes[0].as_mut().unwrap().caret = Some((0, 0));
    let mut window = Window::of(app);
    let said = |window: &Window| {
        let hover = window.app.proj.hover.as_ref();
        hover.and_then(|h| h.diagnostic.clone())
    };
    window.told(Message::Reading(ReadingMsg::ProblemStep(true)));
    assert_eq!(window.viewer().caret, Some((1, 3)));
    let first = said(&window).expect("said at the caret");
    assert_eq!(first.severity, 1);
    assert!(first.words.contains("mismatched types"), "{first:?}");

    // The next is far below: gone to, and said once the code is there.
    window.told(Message::Reading(ReadingMsg::ProblemStep(true)));
    assert_eq!(window.viewer().caret, Some((300, 3)));
    assert!(window.viewer().scroll_y > 1000.0, "scrolled to it");
    let second = said(&window).expect("said after the scroll");
    assert_eq!(second.severity, 2);
    assert!(second.words.contains("unused function"), "{second:?}");
}

/// Pictures of the view, by hand: `PROBLEMS_SHOT=<folder>` (and
/// `PROBE_LIGHT=1` for the light theme).
#[tokio::test]
#[ignore = "by hand: draws the Problems view to pictures"]
async fn probe_the_problems_view() {
    let Some(shots) = std::env::var_os("PROBLEMS_SHOT").map(std::path::PathBuf::from) else {
        return;
    };
    std::fs::create_dir_all(&shots).unwrap();
    let long: &[Said<'_>] = &[
        (
            (1, 3),
            (1, 9),
            1,
            "mismatched types\n  expected `u32`,\n     found `&str`",
        ),
        ((5, 14), (5, 19), 2, "unused variable: `value`"),
        (
            (12, 3),
            (14, 2),
            1,
            "the trait bound `Vec<String>: std::convert::From<&[&str]>` is not satisfied: \
             the trait `From<&[&str]>` is not implemented for `Vec<String>`, but other \
             implementations of the trait are found for the type",
        ),
        ((20, 0), (20, 2), 3, "this function could be const"),
        ((130, 3), (130, 11), 2, "function `line_130` is never used"),
    ];
    let mut app = told(&[("src/lib.rs", long), ("src/other.rs", OTHER)]).await;
    let mut none = told(&[]).await;
    crate::theme::set_light(std::env::var_os("PROBE_LIGHT").is_some());
    app.window_width = 1100.0;
    app.window_height = 700.0;
    let size = Size::new(app.window_width, app.window_height);
    // The code with its underlines and the bar's counts, the sidebar shut.
    frame_at_2x(&app, &shots, "1-code", size);
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsShow));
    frame_at_2x(&app, &shots, "2-file", size);
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsLevel(
        ReadLevel::Project,
    )));
    frame_at_2x(&app, &shots, "3-project", size);
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsFilter(
        ProblemFilter::Warnings,
    )));
    frame_at_2x(&app, &shots, "4-warnings", size);
    app.proj.problems_filter = ProblemFilter::All;
    app.sidebar_width = 180.0;
    frame_at_2x(&app, &shots, "5-narrow", size);
    app.sidebar_width = 254.0;
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsSearch("zebra".into())));
    frame_at_2x(&app, &shots, "6-no-matches", size);
    app.proj.problems_query.clear();
    // The views' menu, the new one among the others.
    app.show_views_menu = true;
    frame_at_2x(&app, &shots, "7-views-menu", size);
    app.show_views_menu = false;
    // Stepped to: the card, an error's in its colour.
    app.code_focused = true;
    app.proj.panes[0].as_mut().unwrap().caret = Some((0, 0));
    let _ = app.update(Message::Reading(ReadingMsg::ProblemStep(true)));
    frame_at_2x(&app, &shots, "8-stepped", size);
    let _ = app.update(Message::Reading(ReadingMsg::ProblemStep(true)));
    let _ = app.update(Message::Reading(ReadingMsg::ProblemStep(true)));
    frame_at_2x(&app, &shots, "9-stepped-range", size);
    app.proj.hover = None;
    // Nothing wrong.
    none.window_width = size.width;
    none.window_height = size.height;
    let _ = none.update(Message::Reading(ReadingMsg::ProblemsShow));
    frame_at_2x(&none, &shots, "10-none", size);
}
