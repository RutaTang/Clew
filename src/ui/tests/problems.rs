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
    assert!(shows(&mut sim_of(&none), "No Diagnosis"));
    // No server at all: nothing is known to be wrong.
    none.proj.link.lsp.clear();
    let _ = none.update(Message::Noop);
    assert!(shows(&mut sim_of(&none), "No Diagnosis"));
    // One starting: not known yet.
    none.proj
        .link
        .lsp
        .insert("rust".into(), crate::LspSlot::Starting);
    let _ = none.update(Message::Noop);
    {
        let mut sim = sim_of(&none);
        assert!(!shows(&mut sim, "No Diagnosis"), "said too soon");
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

/// A count stands level with its mark: what is drawn of the figure has its
/// middle on the mark's, in the status bar and at the head of the view.
/// Each was centred in its row, and a line of text is set over its row's
/// middle by the part of a pixel its line has to spare: the figures rode a
/// pixel over the marks, which hung low beside them.
#[tokio::test]
async fn a_count_stands_level_with_its_mark() {
    use iced::advanced::renderer::{Headless, Style};
    // One error and one warning: each count reads "1".
    let mut app = told(&[("src/lib.rs", OPEN)]).await;
    let _ = app.update(Message::Reading(ReadingMsg::ProblemsShow));
    crate::theme::set_light(true);
    let size = Size::new(1100.0, 700.0);
    (app.window_width, app.window_height) = (size.width, size.height);
    let mut window = super::Window::new(size);
    let counts: Vec<Rectangle> = window
        .words(&app)
        .into_iter()
        .filter_map(|(said, at)| (said == "1").then_some(at))
        .collect();
    let theme = app.theme();
    let ground = crate::theme::bg();
    let mut ui = UserInterface::build(
        crate::ui::view(&app),
        size,
        Cache::default(),
        &mut window.renderer,
    );
    let style = Style {
        text_color: crate::theme::fg(),
    };
    ui.draw(
        &mut window.renderer,
        &theme,
        &style,
        mouse::Cursor::Unavailable,
    );
    const SCALE: f32 = 2.0;
    let (wide, high) = ((size.width * SCALE) as u32, (size.height * SCALE) as u32);
    let pixels = window
        .renderer
        .screenshot(Size::new(wide, high), SCALE, ground);
    let at = |x: u32, y: u32| -> [i32; 3] {
        let p = &pixels[((y * wide + x) * 4) as usize..][..3];
        [i32::from(p[0]), i32::from(p[1]), i32::from(p[2])]
    };
    // The rows something is drawn on between two columns, about `row`: its
    // first and the one after its last. Drawn is what stands well off the
    // colour of `plain`, a place nothing is drawn at.
    let drawn = |from: f32, to: f32, row: Rectangle, plain: [i32; 3]| -> Option<(u32, u32)> {
        let (x0, x1) = ((from * SCALE) as u32, (to * SCALE) as u32);
        let (y0, y1) = (
            ((row.y - 6.0) * SCALE) as u32,
            ((row.y + row.height + 6.0) * SCALE) as u32,
        );
        let off = |x, y| {
            at(x, y)
                .iter()
                .zip(plain)
                .map(|(a, b)| (a - b).abs())
                .sum::<i32>()
        };
        let most = (y0..y1)
            .flat_map(|y| (x0..x1).map(move |x| (x, y)))
            .map(|(x, y)| off(x, y))
            .max()?;
        if most < 120 {
            return None;
        }
        let rows: Vec<u32> = (y0..y1)
            .filter(|&y| (x0..x1).any(|x| off(x, y) * 5 >= most * 2))
            .collect();
        Some((*rows.first()?, rows.last()? + 1))
    };
    let mut pairs = 0;
    for figure in counts {
        // Between the mark and its figure nothing is drawn.
        let gap = (
            ((figure.x - 2.0) * SCALE) as u32,
            ((figure.y + figure.height / 2.0) * SCALE) as u32,
        );
        let plain = at(gap.0, gap.1);
        let Some(mark) = drawn(figure.x - 19.0, figure.x - 2.5, figure, plain) else {
            continue;
        };
        // A mark: about as high as it is wide, not a rule or a letter.
        if !(18..=30).contains(&(mark.1 - mark.0)) {
            continue;
        }
        let said = drawn(figure.x, figure.x + figure.width, figure, plain).expect("the figure");
        let apart = (mark.0 + mark.1) as f32 / 2.0 - (said.0 + said.1) as f32 / 2.0;
        assert!(
            apart.abs() <= 1.0,
            "the mark {mark:?} beside the figure {said:?} at {figure:?}"
        );
        pairs += 1;
    }
    // The bar's two and the head's two.
    assert_eq!(pairs, 4);
}

/// A line that stands level with a mark ([`ts::level`]) is a whole number
/// of pixels tall and has its figures' middle within half a pixel of its
/// own; iced's own line of the small words' size had it two thirds of one
/// over.
#[test]
fn a_level_line_has_its_figures_on_its_middle() {
    use crate::ui::ts;
    for size in [
        ts::CAPTION,
        ts::SMALL,
        ts::BODY,
        ts::BASE,
        ts::READING,
        ts::EMPHASIS,
    ] {
        let line = ts::level(size);
        assert_eq!(line, line.round(), "{size}");
        assert!((line - 1.3 * size).abs() <= 1.0, "{size}: {line}");
        let over = line / 2.0 - ts::INTER.figures_middle(size, line);
        assert!(over.abs() < 0.5, "{size}: {over}");
    }
    let own = 1.3 * ts::SMALL;
    let over = own / 2.0 - ts::INTER.figures_middle(ts::SMALL, own);
    assert!(over > 0.6, "{over}");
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
