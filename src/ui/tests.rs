//! View-layer tests that drive the real widget tree the way the runtime does:
//! build the view, feed it events, carry its widget state (`Cache`) across
//! rebuilds, and read that state back through widget operations.

use std::path::PathBuf;
use std::sync::Arc;

use crate::{
    AskMsg, CallsMsg, ConnectMsg, ContentMsg, DebugMsg, DocsMsg, EditorMsg, ExplainMsg,
    GlossaryMsg, GraphMsg, HoverMsg, NavMsg, ProjectMsg, ReadingMsg, ServerMsg, Stamp, TutorialMsg,
    WalkMsg, WindowMsg,
};

use iced::advanced::clipboard;
use iced::advanced::widget::Operation;
use iced::advanced::widget::operation::focusable::find_focused;
use iced::advanced::widget::operation::scrollable::Scrollable;
use iced::advanced::widget::operation::{Outcome, black_box};
use iced::widget::{Id, container, scrollable, space};
use iced::{Element, Event, Font, Pixels, Point, Rectangle, Size, Vector, keyboard, mouse, window};
use iced_test::runtime::user_interface::{Cache, UserInterface};

use crate::viewer::Viewer;
use crate::{App, Message};

const WINDOW: Size = Size {
    width: 1280.0,
    height: 860.0,
};

/// A blank `App` whose data directory is the isolated one the app tests use,
/// so building it never reads the developer's real clew data.
pub(crate) use crate::app::tests::blank_app;

/// An app reading a 400-line file in pane 0, every side panel closed.
fn reader_app() -> App {
    let mut app = blank_app();
    let root = PathBuf::from("/nonexistent/clew-ui-test");
    let source: String = (0..400)
        .map(|i| format!("fn line_{i}() {{ let value = {i}; }}\n"))
        .collect();
    let lines = crate::highlight::plain_lines(&source);
    let viewer = Viewer::new(
        root.join("src/lib.rs"),
        "src/lib.rs".into(),
        Some("rust"),
        Arc::new(source),
        lines,
    );
    app.proj.project = Some(crate::Project {
        root,
        tree: Default::default(),
        files: Arc::new(Vec::new()),
        truncated: false,
    });
    app.proj.panes[0] = Some(viewer);
    app.proj.active = 0;
    // Its code's language, as an open finds it in its files.
    app.proj.code_languages = vec!["rust".into()];
    // No repository at a path that is not there: no branch to read.
    app.proj.head_stale = false;
    app.proj.repo_tip_stale = false;
    app.show_left_sidebar = false;
    app.show_right_panel = false;
    app.show_bottom = false;
    app.window_width = WINDOW.width;
    app.window_height = WINDOW.height;
    app
}

/// A headless renderer, made the way `iced_test`'s simulator makes one.
fn renderer() -> iced::Renderer {
    crate::fonts::load();
    iced_test::futures::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            Font::with_name("Fira Sans"),
            Pixels(16.0),
            None,
        ),
    )
    .expect("a headless renderer")
}

/// Reads the scroll translation of the scrollable `target`.
struct ScrollProbe {
    target: Id,
    found: Option<Vector>,
}

impl Operation for ScrollProbe {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        _bounds: Rectangle,
        _content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        if id == Some(&self.target) {
            self.found = Some(translation);
        }
    }
}

/// Run `op` over `ui` to completion (following chained operations) and return
/// its output.
fn run_operation<T: Send + 'static>(
    ui: &mut UserInterface<'_, Message, iced::Theme, iced::Renderer>,
    renderer: &iced::Renderer,
    op: impl Operation<T> + 'static,
) -> Option<T> {
    let mut op: Box<dyn Operation<T>> = Box::new(op);
    loop {
        ui.operate(renderer, &mut black_box(&mut *op));
        match op.finish() {
            Outcome::None => return None,
            Outcome::Some(value) => return Some(value),
            Outcome::Chain(next) => op = next,
        }
    }
}

/// One runtime turn: build `app`'s view over the carried widget state, deliver
/// `events`, and return the state, the published messages, and the scroll
/// offset of pane 0's code view.
fn turn(
    app: &App,
    cache: Cache,
    renderer: &mut iced::Renderer,
    events: &[Event],
    cursor: mouse::Cursor,
) -> (Cache, Vec<Message>, Option<Vector>) {
    let mut ui = UserInterface::build(super::view(app), WINDOW, cache, renderer);
    let mut messages = Vec::new();
    let _ = ui.update(
        events,
        cursor,
        renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    let mut probe = ScrollProbe {
        target: super::code_scroll_id(0),
        found: None,
    };
    ui.operate(renderer, &mut probe);
    (ui.into_cache(), messages, probe.found)
}

/// A named change to the app's layout state.
type Toggle = (&'static str, Box<dyn Fn(&mut App)>);

/// Feed the scroll reports back the way the runtime would.
fn apply_scrolls(app: &mut App, messages: Vec<Message>) {
    for msg in messages {
        if matches!(msg, Message::Editor(EditorMsg::Scrolled(..))) {
            let _ = app.update(msg);
        }
    }
}

fn redraw() -> [Event; 1] {
    [Event::Window(window::Event::RedrawRequested(
        std::time::Instant::now(),
    ))]
}

/// E2-1: iced pairs widget state with widgets by position, so any panel that
/// inserted itself in front of the code view (or nested it deeper) rebuilt the
/// code view's scrollable at offset 0 — which it then reported, throwing the
/// reader back to the top of the file. Every region now has a fixed slot.
#[test]
fn panels_coming_and_going_never_reset_the_code_scroll() {
    let mut app = reader_app();
    let mut renderer = renderer();
    let (cache, _, _) = turn(
        &app,
        Cache::default(),
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    // Scroll the code 600 px down with the wheel, over the code.
    let wheel = [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -600.0 },
    })];
    let over_code = mouse::Cursor::Available(Point::new(640.0, 400.0));
    let (mut cache, messages, offset) = turn(&app, cache, &mut renderer, &wheel, over_code);
    apply_scrolls(&mut app, messages);
    let scrolled = offset.expect("the code view is on screen").y;
    assert!(
        scrolled > 100.0,
        "the wheel did not scroll the code: {scrolled}"
    );
    assert_eq!(
        app.proj.panes[0].as_ref().map(|v| v.scroll_y),
        Some(scrolled)
    );

    let summary_arrives = |app: &mut App| {
        app.show_file_banner = true;
        let abs = app.proj.panes[0].as_ref().map(|v| v.abs.clone()).unwrap();
        app.proj.explain.cache.insert(
            crate::explain::Node::File(abs),
            crate::explain::Cached {
                calls: Vec::new(),
                summary: "Reads lines. More detail here.".into(),
                prompt_hash: crate::incremental::content_hash(b"test"),
                detail: None,
                basis: None,
            },
        );
    };
    let toggles: Vec<Toggle> = vec![
        (
            "opening the find bar",
            Box::new(|a| a.proj.find.open = true),
        ),
        ("the file summary arriving", Box::new(summary_arrives)),
        (
            "opening the left sidebar",
            Box::new(|a| a.show_left_sidebar = true),
        ),
        (
            "opening the bottom panel",
            Box::new(|a| a.show_bottom = true),
        ),
        (
            "opening the Ask card",
            Box::new(|a| a.ask_view = crate::AskView::Compact),
        ),
        (
            "making Ask large",
            Box::new(|a| a.ask_view = crate::AskView::Expanded),
        ),
        (
            "the update banner appearing",
            Box::new(|a| {
                a.update.available = Some(crate::AvailableUpdate {
                    version: clew_core::update::Version {
                        major: 9,
                        minor: 9,
                        patch: 9,
                    },
                    dmg_url: None,
                    notes: Vec::new(),
                })
            }),
        ),
        (
            "opening the right panel",
            Box::new(|a| a.show_right_panel = true),
        ),
        ("opening the ⋯ menu", Box::new(|a| a.show_tools_menu = true)),
        ("starting the tutorial", Box::new(|a| a.tutorial = Some(0))),
        ("splitting the view", Box::new(|a| a.proj.split = true)),
        (
            "closing everything again",
            Box::new(|a| {
                a.proj.find.open = false;
                a.show_file_banner = false;
                a.show_left_sidebar = false;
                a.show_bottom = false;
                a.ask_view = crate::AskView::Hidden;
                a.update.available = None;
                a.show_right_panel = false;
                a.show_tools_menu = false;
                a.tutorial = None;
                a.proj.split = false;
            }),
        ),
    ];
    for (what, toggle) in toggles {
        toggle(&mut app);
        let (next, messages, offset) = turn(
            &app,
            cache,
            &mut renderer,
            &redraw(),
            mouse::Cursor::Unavailable,
        );
        cache = next;
        assert_eq!(
            offset.map(|o| o.y),
            Some(scrolled),
            "{what} reset the code view's scroll"
        );
        apply_scrolls(&mut app, messages);
        assert_eq!(
            app.proj.panes[0].as_ref().map(|v| v.scroll_y),
            Some(scrolled),
            "{what}: the app was told the code view moved"
        );
    }
}

/// The widget operations a task carries (its `scroll_to`s), for the runtime
/// step that applies them to the rebuilt view.
fn widget_ops(task: iced::Task<Message>) -> Vec<Box<dyn Operation>> {
    use iced_test::futures::futures::StreamExt;
    let Some(stream) = iced_test::runtime::task::into_stream(task) else {
        return Vec::new();
    };
    iced_test::futures::futures::executor::block_on(stream.collect::<Vec<_>>())
        .into_iter()
        .filter_map(|action| match action {
            iced_test::runtime::Action::Widget(op) => Some(op),
            _ => None,
        })
        .collect()
}

/// One runtime turn after an update that returned `task`: rebuild the view,
/// apply the task's widget operations to it, then deliver a redraw — the order
/// the runtime runs them in. Returns the state, the scroll reports, and pane
/// 0's code-view offset.
fn turn_after(
    app: &App,
    task: iced::Task<Message>,
    cache: Cache,
    renderer: &mut iced::Renderer,
) -> (Cache, Vec<Message>, Option<Vector>) {
    let mut ui = UserInterface::build(super::view(app), WINDOW, cache, renderer);
    for mut op in widget_ops(task) {
        loop {
            ui.operate(renderer, &mut black_box(&mut *op));
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => break,
            }
        }
    }
    let mut messages = Vec::new();
    let _ = ui.update(
        &redraw(),
        mouse::Cursor::Unavailable,
        renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    let mut probe = ScrollProbe {
        target: super::code_scroll_id(0),
        found: None,
    };
    ui.operate(renderer, &mut probe);
    (ui.into_cache(), messages, probe.found)
}

/// A click on the minimap moves the file down to it and leaves it where it
/// was across: a reader scrolled right was thrown back to the left edge.
#[test]
fn a_minimap_click_keeps_the_place_across() {
    let mut app = reader_app();
    let wide: String = (0..400)
        .map(|i| format!("fn line_{i}() {{}} // {}\n", "wide ".repeat(80)))
        .collect();
    app.proj.panes[0] = Some(Viewer::new(
        PathBuf::from("/nonexistent/clew-ui-test/src/lib.rs"),
        "src/lib.rs".into(),
        Some("rust"),
        Arc::new(wide.clone()),
        crate::highlight::plain_lines(&wide),
    ));
    let mut renderer = renderer();
    let (cache, _, _) = turn(
        &app,
        Cache::default(),
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    let wheel = [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: -400.0, y: 0.0 },
    })];
    let over_code = mouse::Cursor::Available(Point::new(400.0, 400.0));
    let (cache, messages, across) = turn(&app, cache, &mut renderer, &wheel, over_code);
    let across = across.expect("the code view is on screen").x;
    assert!(across > 100.0, "precondition: scrolled right ({across})");
    apply_scrolls(&mut app, messages);
    let task = app.update(Message::Editor(EditorMsg::MinimapScrolled {
        pane: 0,
        fraction: 0.5,
    }));
    let (_, _, at) = turn_after(&app, task, cache, &mut renderer);
    let at = at.expect("the code view is on screen");
    assert!(at.y > 100.0, "moved down: {at:?}");
    assert!(
        (at.x - across).abs() < 1.0,
        "kept across: {at:?} vs {across}"
    );
}

/// A minimap drag whose band goes away under it — the minimap turned off
/// while held — ends there: its release, unseen, no longer leaves it on, so
/// moves once the band is back do not scroll the file, no button held.
#[test]
fn a_minimap_drag_ends_with_its_band() {
    let mut app = reader_app();
    app.show_minimap = true;
    let mut renderer = renderer();
    let band_x = WINDOW.width - super::STRIP_W - super::SHEET_GAP - 28.0;
    let on_band = mouse::Cursor::Available(Point::new(band_x, 400.0));
    let scrolled = |messages: &[Message]| {
        messages
            .iter()
            .any(|m| matches!(m, Message::Editor(EditorMsg::MinimapScrolled { .. })))
    };
    let press = [Event::Mouse(mouse::Event::ButtonPressed(
        mouse::Button::Left,
    ))];
    let (cache, messages, _) = turn(&app, Cache::default(), &mut renderer, &press, on_band);
    assert!(scrolled(&messages), "precondition: the band is there");
    // Turned off while held; let go of meanwhile.
    app.show_minimap = false;
    let release = [Event::Mouse(mouse::Event::ButtonReleased(
        mouse::Button::Left,
    ))];
    let (cache, _, _) = turn(&app, cache, &mut renderer, &release, on_band);
    // Back, and the pointer moves over it.
    app.show_minimap = true;
    let elsewhere = Point::new(band_x, 500.0);
    let moved = [Event::Mouse(mouse::Event::CursorMoved {
        position: elsewhere,
    })];
    let (_, messages, _) = turn(
        &app,
        cache,
        &mut renderer,
        &moved,
        mouse::Cursor::Available(elsewhere),
    );
    assert!(!scrolled(&messages), "{messages:?}");
}

/// A11: scrubbing to another revision keeps the reader's place on BOTH axes —
/// on the historical view itself. The scroll the reader makes there is
/// recorded from the view's own reports, and the next revision's view,
/// mounted fresh (at the top-left), is scrolled back to it: a reader
/// scrolled right used to be thrown back to the left edge on every scrub.
#[test]
fn a_time_travel_scrub_keeps_the_place_on_both_axes() {
    let mut app = reader_app();
    let wide: String = (0..400)
        .map(|i| {
            format!(
                "fn line_{i}() {{ let value = {i}; }} // {}\n",
                "wide ".repeat(80)
            )
        })
        .collect();
    let v = app.proj.panes[0].as_ref().unwrap();
    let (abs, rel) = (v.abs.clone(), v.rel.clone());
    let historical = Viewer::new(
        abs.clone(),
        rel.clone(),
        Some("rust"),
        Arc::new(wide.clone()),
        crate::highlight::plain_lines(&wide),
    );
    let commit = |sha: &str| clew_protocol::HistCommit {
        sha: sha.into(),
        author: "a".into(),
        time: 0,
        subject: "s".into(),
        path: rel.clone(),
    };
    app.proj.time_travel = Some(crate::TimeTravel {
        abs,
        rel: rel.clone(),
        lang: Some("rust"),
        scope: crate::TimeScope::File,
        commits: vec![commit("b"), commit("a")],
        idx: 0,
        viewer: Some(historical),
        scroll_y: 0.0,
        scroll_x: 0.0,
        caret: None,
        focus_line: None,
        reveal_change: false,
        loading: false,
        generation: app.proj.time_gen,
        session: 0,
        scoped: 0,
        why: std::collections::HashMap::new(),
        why_loading: false,
        why_pending: std::collections::HashSet::new(),
        story: None,
        story_loading: false,
    });
    let mut renderer = renderer();
    let (cache, _, _) = turn(
        &app,
        Cache::default(),
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    let wheel = [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels {
            x: -400.0,
            y: -600.0,
        },
    })];
    let over_code = mouse::Cursor::Available(Point::new(640.0, 400.0));
    let (cache, messages, read_to) = turn(&app, cache, &mut renderer, &wheel, over_code);
    let read_to = read_to.expect("the historical view is on screen");
    assert!(read_to.y > 100.0 && read_to.x > 100.0, "{read_to:?}");
    // The view's reports reach the session, as the runtime delivers them.
    for msg in messages {
        if matches!(msg, Message::TimeTravel(crate::TimeTravelMsg::Scrolled(..))) {
            let _ = app.update(msg);
        }
    }
    // The next revision lands.
    let step = crate::TimeStep {
        lines: crate::highlight::plain_lines(&wide),
        content: wide.clone(),
        symbols: Vec::new(),
        added: std::collections::HashSet::new(),
        focus_line: None,
    };
    let task = app.update(Message::TimeTravel(crate::TimeTravelMsg::Step {
        stamp: app.stamp(),
        generation: app.proj.time_gen,
        idx: 1,
        step: Ok(Box::new(step)),
    }));
    let (_, _, offset) = turn_after(&app, task, cache, &mut renderer);
    assert_eq!(offset, Some(read_to), "the scrub lost the reader's place");
}

/// E2-1 / E2-4: a transition that puts ANOTHER widget where the code view was
/// — the diff view, the rendered markdown, time travel — rebuilds the code
/// view's scrollable when it comes back, at the top, and its report
/// overwrote where the reader was. Leaving each one puts it back, both
/// offsets; and the story panel appearing in time travel is a slot that was
/// always there, so it moves nothing.
#[test]
fn leaving_a_view_that_replaced_the_code_puts_the_reader_back() {
    let mut app = reader_app();
    // Lines wider than the window, so the reader can be scrolled right too:
    // both offsets must come back, not only the vertical one.
    {
        let wide: String = (0..400)
            .map(|i| {
                format!(
                    "fn line_{i}() {{ let value = {i}; }} // {}\n",
                    "wide ".repeat(80)
                )
            })
            .collect();
        let v = app.proj.panes[0].as_mut().unwrap();
        *v = Viewer::new(
            v.abs.clone(),
            v.rel.clone(),
            Some("rust"),
            Arc::new(wide.clone()),
            crate::highlight::plain_lines(&wide),
        );
    }
    let mut renderer = renderer();
    let (cache, _, _) = turn(
        &app,
        Cache::default(),
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    let wheel = [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels {
            x: -400.0,
            y: -600.0,
        },
    })];
    let over_code = mouse::Cursor::Available(Point::new(640.0, 400.0));
    let (mut cache, messages, offset) = turn(&app, cache, &mut renderer, &wheel, over_code);
    apply_scrolls(&mut app, messages);
    let scrolled = offset.expect("the code view is on screen");
    assert!(
        scrolled.y > 100.0 && scrolled.x > 100.0,
        "the wheel did not scroll the code both ways: {scrolled:?}"
    );
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let kept = |app: &App| app.proj.panes[0].as_ref().map(|v| (v.scroll_x, v.scroll_y));
    let before = kept(&app);

    // The diff view, then its close.
    app.proj.diff = Some(crate::DiffState::new(
        abs.clone(),
        "src/lib.rs".into(),
        Vec::new(),
    ));
    let (next, messages, _) = turn(
        &app,
        cache,
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    apply_scrolls(&mut app, messages);
    let task = app.update(Message::Editor(EditorMsg::ToggleDiff));
    let (next, messages, offset) = turn_after(&app, task, next, &mut renderer);
    apply_scrolls(&mut app, messages);
    assert_eq!(offset, Some(scrolled), "closing the diff lost the place");
    assert_eq!(kept(&app), before, "the app was told the code view moved");
    cache = next;

    // Time travel over this file, with a story arriving mid-read, then Exit.
    let hv = app.proj.panes[0].clone().unwrap();
    app.proj.time_travel = Some(crate::TimeTravel {
        abs: abs.clone(),
        rel: "src/lib.rs".into(),
        lang: Some("rust"),
        scope: crate::TimeScope::File,
        commits: Vec::new(),
        idx: 0,
        viewer: Some(hv),
        scroll_y: 0.0,
        scroll_x: 0.0,
        caret: None,
        focus_line: None,
        reveal_change: false,
        loading: false,
        generation: 0,
        session: 0,
        scoped: 0,
        why: std::collections::HashMap::new(),
        why_loading: false,
        why_pending: std::collections::HashSet::new(),
        story: None,
        story_loading: false,
    });
    let (next, _, _) = turn(
        &app,
        cache,
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    let (next, _, historical) = turn(&app, next, &mut renderer, &wheel, over_code);
    let read_to = historical.expect("the historical view is on screen");
    assert!(read_to.y > 100.0 && read_to.x > 100.0, "{read_to:?}");
    app.proj.time_travel.as_mut().unwrap().story = Some(Vec::new());
    // The story of a block with no name of its own says so, not quoted as
    // if it were one.
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Story of this block"));
    assert!(!shows(&mut sim, "“this block”"));
    drop(sim);
    let (next, _, offset) = turn(
        &app,
        next,
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    assert_eq!(
        offset,
        Some(read_to),
        "the story appearing reset the historical view"
    );
    let task = app.update(Message::TimeTravel(crate::TimeTravelMsg::Exit));
    let (next, messages, offset) = turn_after(&app, task, next, &mut renderer);
    apply_scrolls(&mut app, messages);
    assert_eq!(offset, Some(scrolled), "leaving time travel lost the place");
    assert_eq!(kept(&app), before);
    cache = next;

    // A markdown file: rendered, then its source again.
    let md = "# Title\n\n".to_string() + &"a line of prose\n\n".repeat(200);
    let _ = cache;
    let v = app.proj.panes[0].as_mut().unwrap();
    *v = Viewer::new(
        PathBuf::from("/nonexistent/clew-ui-test/README.md"),
        "README.md".into(),
        Some("markdown"),
        Arc::new(md.clone()),
        crate::highlight::plain_lines(&md),
    );
    v.show_source = true;
    let (cache, _, _) = turn(
        &app,
        Cache::default(),
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    let (cache, messages, offset) = turn(&app, cache, &mut renderer, &wheel, over_code);
    apply_scrolls(&mut app, messages);
    let source_at = offset.expect("the source is on screen").y;
    assert!(source_at > 100.0);
    let _ = app.update(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    let (cache, messages, _) = turn(
        &app,
        cache,
        &mut renderer,
        &redraw(),
        mouse::Cursor::Unavailable,
    );
    apply_scrolls(&mut app, messages);
    let task = app.update(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    let (_, messages, offset) = turn_after(&app, task, cache, &mut renderer);
    apply_scrolls(&mut app, messages);
    assert_eq!(
        offset.map(|o| o.y),
        Some(source_at),
        "the source came back at the top"
    );
}

/// [`reader_app`], split: src/lib.rs in pane 0 and src/other.rs in pane 1,
/// each 400 lines wider than the window, and a time-travel session over
/// src/lib.rs with its revision loaded — on screen while pane 0 is focused,
/// which it is.
fn split_with_history() -> App {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let viewer = |rel: &str| {
        let source: String = (0..400)
            .map(|i| {
                format!(
                    "fn line_{i}() {{ let value = {i}; }} // {}\n",
                    "wide ".repeat(80)
                )
            })
            .collect();
        Viewer::new(
            root.join(rel),
            rel.into(),
            Some("rust"),
            Arc::new(source.clone()),
            crate::highlight::plain_lines(&source),
        )
    };
    app.proj.panes[0] = Some(viewer("src/lib.rs"));
    app.proj.panes[1] = Some(viewer("src/other.rs"));
    app.proj.split = true;
    app.proj.active = 0;
    let commit = |sha: &str| clew_protocol::HistCommit {
        sha: sha.into(),
        author: "a".into(),
        time: 0,
        subject: "s".into(),
        path: "src/lib.rs".into(),
    };
    app.proj.time_travel = Some(crate::TimeTravel {
        abs: root.join("src/lib.rs"),
        rel: "src/lib.rs".into(),
        lang: Some("rust"),
        scope: crate::TimeScope::File,
        commits: vec![commit("b"), commit("a")],
        idx: 0,
        viewer: Some(viewer("src/lib.rs")),
        scroll_y: 0.0,
        scroll_x: 0.0,
        caret: None,
        focus_line: None,
        reveal_change: false,
        loading: false,
        generation: app.proj.time_gen,
        session: 0,
        scoped: 0,
        why: std::collections::HashMap::new(),
        why_loading: false,
        why_pending: std::collections::HashSet::new(),
        story: None,
        story_loading: false,
    });
    app
}

/// One runtime turn over a split: rebuild `app`'s view, apply `task`'s
/// widget operations to it, deliver `events` with the cursor at `cursor` —
/// the order the runtime runs them in — and return the state, the published
/// messages, and each pane's code-view offset (a time-travel session's
/// included: its view takes the pane's scroll id).
fn split_turn(
    app: &App,
    task: iced::Task<Message>,
    cache: Cache,
    renderer: &mut iced::Renderer,
    events: &[Event],
    cursor: mouse::Cursor,
) -> (Cache, Vec<Message>, [Option<Vector>; 2]) {
    let mut ui = UserInterface::build(super::view(app), WINDOW, cache, renderer);
    for mut op in widget_ops(task) {
        loop {
            ui.operate(renderer, &mut black_box(&mut *op));
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => break,
            }
        }
    }
    let mut messages = Vec::new();
    let _ = ui.update(
        events,
        cursor,
        renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    let offsets = [0, 1].map(|pane| {
        let mut probe = ScrollProbe {
            target: super::code_scroll_id(pane),
            found: None,
        };
        ui.operate(renderer, &mut probe);
        probe.found
    });
    (ui.into_cache(), messages, offsets)
}

/// Feed the scroll reports of the live panes and of a time-travel session
/// back the way the runtime would.
fn apply_view_scrolls(app: &mut App, messages: Vec<Message>) {
    for msg in messages {
        if matches!(
            msg,
            Message::Editor(EditorMsg::Scrolled(..))
                | Message::TimeTravel(crate::TimeTravelMsg::Scrolled(..))
        ) {
            let _ = app.update(msg);
        }
    }
}

/// The wheel, scrolling right by `x` and down by `y` pixels.
fn wheel_by(x: f32, y: f32) -> [Event; 1] {
    [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: -x, y: -y },
    })]
}

/// A revision that lands while its session is off screen — the reader
/// focused the other half of a split before it came — moves no pane: not
/// the focused one, which shows another file, nor the live file under the
/// session. It is the session's own place that moves, and the session
/// shows there when its pane is focused again. The step used to scroll
/// whatever the focused pane showed to the session's place: the other file
/// jumped to where the session's block sat in its own.
#[test]
fn a_time_travel_revision_landing_off_screen_scrolls_no_pane() {
    let mut app = split_with_history();
    let mut renderer = renderer();
    let still = mouse::Cursor::Unavailable;
    let none = iced::Task::none;
    let (cache, _, _) = split_turn(
        &app,
        none(),
        Cache::default(),
        &mut renderer,
        &redraw(),
        still,
    );
    // The reader scrolls the other file, on the right...
    let over_other = mouse::Cursor::Available(Point::new(960.0, 400.0));
    let (cache, messages, offsets) = split_turn(
        &app,
        none(),
        cache,
        &mut renderer,
        &wheel_by(0.0, 600.0),
        over_other,
    );
    apply_view_scrolls(&mut app, messages);
    let other_at = offsets[1].expect("the other file is on screen");
    assert!(
        other_at.y > 100.0,
        "the wheel did not scroll it: {other_at:?}"
    );
    // ...and focuses it before the next revision of the session comes.
    let task = app.update(Message::Editor(EditorMsg::PaneFocused(1)));
    assert!(crate::ui::time_travel_on_screen(&app).is_none());
    let (cache, messages, offsets) = split_turn(&app, task, cache, &mut renderer, &redraw(), still);
    apply_view_scrolls(&mut app, messages);
    assert_eq!(offsets[1], Some(other_at));
    let live_at = offsets[0].expect("the live file shows in the session's place");

    // The revision lands, the block the session follows far down in it.
    let source = app.proj.panes[0].as_ref().unwrap().source.to_string();
    let task = app.update(Message::TimeTravel(crate::TimeTravelMsg::Step {
        stamp: app.stamp(),
        generation: app.proj.time_gen,
        idx: 1,
        step: Ok(Box::new(crate::TimeStep {
            lines: crate::highlight::plain_lines(&source),
            content: source,
            symbols: Vec::new(),
            added: std::collections::HashSet::new(),
            focus_line: Some(300),
        })),
    }));
    let (cache, messages, offsets) = split_turn(&app, task, cache, &mut renderer, &redraw(), still);
    apply_view_scrolls(&mut app, messages);
    assert_eq!(
        offsets[1],
        Some(other_at),
        "the revision scrolled the focused pane, on another file"
    );
    assert_eq!(
        offsets[0],
        Some(live_at),
        "the revision scrolled the live file under the session"
    );
    let tt = app.proj.time_travel.as_ref().expect("the session");
    assert_eq!(tt.idx, 1, "the revision was not taken");
    let stepped_to = Vector::new(tt.scroll_x, tt.scroll_y);
    assert!(
        stepped_to.y > 1000.0,
        "the block is far down: {stepped_to:?}"
    );

    // Focused again, the session shows where the revision put it.
    let task = app.update(Message::Editor(EditorMsg::PaneFocused(0)));
    let (_, _, offsets) = split_turn(&app, task, cache, &mut renderer, &redraw(), still);
    assert_eq!(
        offsets[0],
        Some(stepped_to),
        "the session showed again away from its block"
    );
}

/// A time-travel session hidden and shown again — the reader focused the
/// other half of a split, then came back — is where they left it, on both
/// axes, its caret included. And the live file it covers, shown in its
/// place meanwhile, is where the reader left that. The session's view and
/// the live one take turns in one place of the widget tree, where each is
/// built anew, at the top: its first report overwrote the place kept for
/// it, and the session came back at the top of its revision.
#[test]
fn a_time_travel_session_shown_again_keeps_its_place() {
    let mut app = split_with_history();
    // Where the reader was in the live file before going into its history.
    let kept = Vector::new(120.0, 800.0);
    let live = app.proj.panes[0].as_mut().unwrap();
    (live.scroll_x, live.scroll_y) = (kept.x, kept.y);
    let mut renderer = renderer();
    let still = mouse::Cursor::Unavailable;
    let none = iced::Task::none;
    let (cache, _, _) = split_turn(
        &app,
        none(),
        Cache::default(),
        &mut renderer,
        &redraw(),
        still,
    );
    // The reader scrolls the revision both ways, and clicks into it.
    let over_session = mouse::Cursor::Available(Point::new(320.0, 400.0));
    let (cache, messages, offsets) = split_turn(
        &app,
        none(),
        cache,
        &mut renderer,
        &wheel_by(400.0, 600.0),
        over_session,
    );
    apply_view_scrolls(&mut app, messages);
    let read_to = offsets[0].expect("the revision is on screen");
    assert!(read_to.x > 100.0 && read_to.y > 100.0, "{read_to:?}");
    let _ = app.update(Message::TimeTravel(crate::TimeTravelMsg::SelectStart {
        line: 250,
        col: 7,
    }));
    let _ = app.update(Message::Editor(EditorMsg::SelectEnd));

    // Hidden: the live file shows in its place, where the reader left it.
    let task = app.update(Message::Editor(EditorMsg::PaneFocused(1)));
    assert!(crate::ui::time_travel_on_screen(&app).is_none());
    let (cache, messages, offsets) = split_turn(&app, task, cache, &mut renderer, &redraw(), still);
    apply_view_scrolls(&mut app, messages);
    assert_eq!(offsets[0], Some(kept), "the live file came back at the top");
    let live = app.proj.panes[0].as_ref().unwrap();
    assert_eq!(Vector::new(live.scroll_x, live.scroll_y), kept);

    // Shown again: where the reader left it, caret and all.
    let task = app.update(Message::Editor(EditorMsg::PaneFocused(0)));
    assert!(crate::ui::time_travel_on_screen(&app).is_some());
    let (_, messages, offsets) = split_turn(&app, task, cache, &mut renderer, &redraw(), still);
    apply_view_scrolls(&mut app, messages);
    assert_eq!(
        offsets[0],
        Some(read_to),
        "the session came back at the top"
    );
    let tt = app.proj.time_travel.as_ref().unwrap();
    assert_eq!(Vector::new(tt.scroll_x, tt.scroll_y), read_to);
    assert_eq!(tt.caret, Some((250, 7)));
    assert_eq!(tt.viewer.as_ref().and_then(|v| v.caret), Some((250, 7)));
}

/// Every scrollable in traversal order: its bounds, its content's bounds and
/// its offset.
struct AllScrolls(Vec<(Rectangle, Rectangle, Vector)>);

impl Operation for AllScrolls {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.0.push((bounds, content_bounds, translation));
    }
}

/// Build `app`'s view in `cache`, deliver `events` with the cursor over the
/// sidebar tree, and return the cache with the tree's scroll offset — the
/// tree being the tallest scrollable inside the sidebar.
fn sidebar_tree_offset(
    app: &App,
    cache: Cache,
    renderer: &mut iced::Renderer,
    events: &[Event],
) -> (Cache, Option<iced::Vector>) {
    let over_tree = mouse::Cursor::Available(Point::new(app.sidebar_width / 2.0, 500.0));
    let mut ui = UserInterface::build(super::view(app), WINDOW, cache, renderer);
    let mut messages = Vec::new();
    let _ = ui.update(
        events,
        over_tree,
        renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    let mut all = AllScrolls(Vec::new());
    ui.operate(renderer, &mut all);
    let tree = all
        .0
        .into_iter()
        .filter(|(b, _, _)| b.x + b.width <= app.sidebar_width + 1.0)
        .max_by(|a, b| a.0.height.total_cmp(&b.0.height))
        .map(|(_, _, t)| t);
    (ui.into_cache(), tree)
}

/// A11 / E2-4: the sidebar tree's banners (import cycles, an incomplete
/// index) sit in slots that are always there. One appearing while the reader
/// is deep in the tree must not move the tree's scrollable to another
/// position — where iced rebuilds it at the top and the place is lost.
#[test]
fn a_sidebar_banner_appearing_keeps_the_trees_scroll() {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Imports;
    app.import_dir = crate::imports::Dir::Importers;
    // src/lib.rs, on screen, imported by 300 modules: a long Importers tree.
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let mut files = vec![root.join("src/lib.rs")];
    let mut raw = std::collections::HashMap::new();
    for i in 0..300 {
        let module = root.join(format!("src/m{i}.rs"));
        files.push(module.clone());
        raw.insert(
            module,
            vec![crate::imports::RawImport {
                module: "crate::Thing".into(),
                line: 1,
                is_mod_decl: false,
            }],
        );
    }
    let resolver = crate::imports::Resolver::with_meta(&root, &files, None, None);
    app.proj.import_graph = Arc::new(crate::imports::ImportGraph::build(
        raw,
        &resolver,
        crate::highlight::detect,
    ));
    app.refresh_import_tree();
    let tree_offset = sidebar_tree_offset;
    let mut renderer = renderer();
    let (cache, _) = tree_offset(&app, Cache::default(), &mut renderer, &redraw());
    let wheel = [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -900.0 },
    })];
    let (mut cache, deep) = tree_offset(&app, cache, &mut renderer, &wheel);
    let deep = deep.expect("the import tree is on screen");
    assert!(
        deep.y > 100.0,
        "the wheel did not scroll the tree: {deep:?}"
    );
    let banners: [Toggle; 4] = [
        (
            "the cycles note",
            Box::new(|app| {
                let lib = app.proj.import_tree.as_ref().unwrap().root_path.clone();
                app.proj.import_cycles = vec![vec![PathBuf::from("/x.rs"), lib]];
            }),
        ),
        (
            "the incomplete-index note",
            Box::new(|app| {
                app.proj.index_cap_note = Some("1 file over 4 MB not indexed".into());
                app.proj.index_too_large = vec![("big.c".into(), 5 << 20)];
            }),
        ),
        (
            "the cycles note opened",
            Box::new(|app| {
                app.proj
                    .import_notes_open
                    .push(crate::app::message::ImportNote::Cycles)
            }),
        ),
        (
            "the incomplete-index note opened",
            Box::new(|app| {
                app.proj
                    .import_notes_open
                    .push(crate::app::message::ImportNote::LeftOut)
            }),
        ),
    ];
    for (what, show) in banners {
        show(&mut app);
        let (next, offset) = tree_offset(&app, cache, &mut renderer, &redraw());
        assert_eq!(offset, Some(deep), "{what} reset the tree's scroll");
        cache = next;
    }
}

/// A11 / E2-4, the Calls tab: its "code changed" banner sits in a slot that
/// is always there too. Appearing while the reader is deep in a call tree
/// (a watched file changed), it must not move the tree's scrollable.
#[test]
fn the_call_trees_stale_banner_keeps_the_trees_scroll() {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Calls;
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let item = |name: String| crate::lsp::client::CallItem {
        name,
        detail: String::new(),
        kind: 12,
        path: root.join("src/lib.rs"),
        line: 1,
        character: 0,
        raw: serde_json::json!({}),
    };
    let mut tree = crate::callgraph::CallTree::new(
        1,
        crate::callgraph::Direction::Incoming,
        "rust",
        vec![item("origin".into())],
    );
    let root_id = tree.roots()[0];
    tree.set_children(
        root_id,
        (0..300).map(|i| item(format!("caller{i}"))).collect(),
    );
    app.proj.call_graph = Some(tree);
    let mut renderer = renderer();
    let (cache, _) = sidebar_tree_offset(&app, Cache::default(), &mut renderer, &redraw());
    let wheel = [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -900.0 },
    })];
    let (cache, deep) = sidebar_tree_offset(&app, cache, &mut renderer, &wheel);
    let deep = deep.expect("the call tree is on screen");
    assert!(
        deep.y > 100.0,
        "the wheel did not scroll the tree: {deep:?}"
    );
    app.proj.call_graph.as_mut().unwrap().stale = true;
    let (_, offset) = sidebar_tree_offset(&app, cache, &mut renderer, &redraw());
    assert_eq!(
        offset,
        Some(deep),
        "the stale banner reset the tree's scroll"
    );
    // It says what changed, and refreshes by a press — no key to be told of.
    let mut tab = sim_elem(super::calls_tab(&app));
    assert!(shows(&mut tab, "Code changed since this was traced"));
    assert!(!shows(&mut tab, "press"));
    let _ = tab.click("Refresh");
    let sent: Vec<Message> = tab.into_messages().collect();
    assert!(
        matches!(sent.as_slice(), [Message::Calls(CallsMsg::Refresh)]),
        "{sent:?}"
    );
}

/// A16 / E2-7: at the smallest window the app allows, the Settings modal
/// still fits — a page is a scrollable bounded by the window, taller in
/// content than on screen when it is a long one (Shortcuts), and the wheel
/// reaches the rest of it.
#[test]
fn the_settings_modal_fits_the_smallest_window_and_scrolls() {
    let min = crate::window_settings()
        .min_size
        .expect("a minimum window size");
    let mut app = reader_app();
    app.window_width = min.width;
    app.window_height = min.height;
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Shortcuts,
    )));
    let mut renderer = renderer();
    let over_form = mouse::Cursor::Available(Point::new(min.width / 2.0, min.height / 2.0));
    let form = |cache: Cache, renderer: &mut iced::Renderer, events: &[Event]| {
        let mut ui = UserInterface::build(super::view(&app), min, cache, renderer);
        let mut messages = Vec::new();
        let _ = ui.update(
            events,
            over_form,
            renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        let mut all = AllScrolls(Vec::new());
        ui.operate(renderer, &mut all);
        // The page: the topmost scrollable under the pointer (the modal is
        // drawn over the window, so it comes last).
        let form = all.0.into_iter().rev().find(|(b, _, _)| {
            b.contains(Point::new(min.width / 2.0, min.height / 2.0)) && b.x > 0.0
        });
        (ui.into_cache(), form)
    };
    let (cache, found) = form(Cache::default(), &mut renderer, &redraw());
    let (bounds, content, _) = found.expect("the settings form is on screen");
    assert!(
        bounds.y >= 0.0 && bounds.y + bounds.height <= min.height,
        "the form runs off a {min:?} window: {bounds:?}"
    );
    assert!(
        content.height > bounds.height,
        "at the minimum size the form must scroll: {content:?} in {bounds:?}"
    );
    let wheel = [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -400.0 },
    })];
    let (_, scrolled) = form(cache, &mut renderer, &wheel);
    let (_, _, offset) = scrolled.expect("the settings form is on screen");
    assert!(
        offset.y > 0.0,
        "the wheel did not reach the rest of the form"
    );
}

/// Settings shows one feature's page at a time: its list names every page,
/// a click on one shows that page alone, and a flow that needs a page (voice
/// without a model) opens Settings on it.
#[test]
fn settings_shows_one_page_at_a_time() {
    use crate::SettingsPage;
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    {
        let mut sim = sim_of(&app);
        for page in SettingsPage::ALL {
            assert!(
                shows(&mut sim, page.title()),
                "the list misses {}",
                page.title()
            );
        }
        assert!(shows(&mut sim, "Light theme"));
        assert!(!shows(&mut sim, "Base URL"), "two pages at once");
    }
    let _ = app.update(Message::Settings(crate::SettingsMsg::Page(
        SettingsPage::LanguageModel,
    )));
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Base URL"));
        assert!(!shows(&mut sim, "Light theme"));
    }
    // Closed and opened again, it is where it was.
    let _ = app.update(Message::Settings(crate::SettingsMsg::Close));
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    assert_eq!(app.settings.page, SettingsPage::LanguageModel);
    // Shortcuts are a page too, with the fixed reading motions on it.
    let _ = app.update(Message::Settings(crate::SettingsMsg::Page(
        SettingsPage::Shortcuts,
    )));
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Click a shortcut, then press new keys"));
    assert!(shows(&mut sim, "Commands"));
}

/// Each Settings page opens at its top: the pages share one scroll, and
/// the Integrations page opened where the Voice page was left — at its
/// foot, mid-form. The page shown again, it stays where it is.
#[test]
fn another_settings_page_opens_at_its_top() {
    use crate::SettingsPage;
    use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, scroll_to};
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        SettingsPage::Voice,
    )));
    let mut renderer = renderer();
    let offset = |ui: &mut UserInterface<'_, Message, iced::Theme, iced::Renderer>,
                  renderer: &iced::Renderer| {
        let mut probe = ScrollProbe {
            target: super::settings_scroll_id(),
            found: None,
        };
        ui.operate(renderer, &mut black_box(&mut probe));
        probe.found.expect("the Settings page's scroll").y
    };
    let mut ui = UserInterface::build(super::view(&app), WINDOW, Cache::default(), &mut renderer);
    let end = AbsoluteOffset {
        x: Some(0.0),
        y: Some(f32::MAX),
    };
    let _ = run_operation::<()>(
        &mut ui,
        &renderer,
        scroll_to(super::settings_scroll_id(), end),
    );
    assert!(offset(&mut ui, &renderer) > 0.0, "the Voice page scrolls");
    let mut cache = ui.into_cache();
    for (page, top) in [
        (SettingsPage::Voice, false),
        (SettingsPage::Integrations, true),
    ] {
        let task = app.update(Message::Settings(crate::SettingsMsg::Page(page)));
        let mut ui = UserInterface::build(super::view(&app), WINDOW, cache, &mut renderer);
        for op in widget_ops(task) {
            let _ = run_operation::<()>(&mut ui, &renderer, op);
        }
        assert_eq!(offset(&mut ui, &renderer) == 0.0, top, "{page:?}");
        cache = ui.into_cache();
    }
}

/// A16 / E2-6: Enter in a field of the Settings or Connect form submits it,
/// like the button: Save, and Connect.
#[test]
fn enter_in_a_form_field_submits_it() {
    use iced_test::selector::Candidate;
    let enter_in = |app: &App, field: &str| -> Vec<Message> {
        let mut sim = sim_of(app);
        let wanted = field.to_string();
        let bounds = sim
            .find(move |c: Candidate<'_>| match c {
                Candidate::TextInput {
                    visible_bounds,
                    state,
                    ..
                } if state.text() == wanted => visible_bounds,
                _ => None,
            })
            .unwrap_or_else(|_| panic!("no field showing {field:?}"));
        sim.point_at(bounds.center());
        let _ = sim.simulate(iced_test::simulator::click());
        let _ = sim.tap_key(keyboard::Key::Named(keyboard::key::Named::Enter));
        sent_by(sim).into_iter().collect()
    };
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::LanguageModel,
    )));
    app.settings.model = "model-under-test".into();
    let sent = enter_in(&app, "model-under-test");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Settings(crate::SettingsMsg::Saved))),
        "{sent:?}"
    );
    let mut app = reader_app();
    let _ = app.update(Message::Connect(ConnectMsg::Open));
    app.connect.as_mut().unwrap().host = "example.com".into();
    let sent = enter_in(&app, "example.com");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Connect(ConnectMsg::Submit))),
        "{sent:?}"
    );
}

/// L9: while an AI field differs from what Settings opened on, its page
/// says that it is not saved yet and is saved as Settings closes — by ×,
/// Esc or a click outside — and offers to discard it; with none changed,
/// neither.
#[test]
fn settings_say_what_closing_keeps_and_offer_to_discard_it() {
    let mut app = reader_app();
    for page in [
        crate::SettingsPage::LanguageModel,
        crate::SettingsPage::Embeddings,
    ] {
        let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(page)));
        let _ = app.update(Message::Settings(crate::SettingsMsg::Discard));
        assert!(!shows(&mut sim_of(&app), "Not saved yet"), "{page:?}");
        assert!(!shows(&mut sim_of(&app), "Discard changes"), "{page:?}");
        app.settings.embed_key = "typed".into();
        app.settings.model = "typed".into();
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Not saved yet"), "{page:?}");
        // When it is saved: behind its ⓘ, not a line under it.
        assert!(!shows(&mut sim, "Saved when Settings closes."), "{page:?}");
        assert!(
            matches!(
                click(sim_of(&app), "Discard changes").as_slice(),
                [Message::Settings(crate::SettingsMsg::Discard)]
            ),
            "{page:?}"
        );
    }
}

/// A16 / E2-11: an import map with nothing in it yet says the project is
/// being indexed, not that it has no imports; and a running Explain All
/// shows its progress in one place — the status bar's chip — with the
/// refresh chip out of the way.
#[test]
fn indexing_and_explain_progress_say_what_is_happening_once() {
    let imports_say = |app: &App, needle: &str| {
        let mut sim = sim_elem(super::project_imports_body(app));
        shows(&mut sim, needle)
    };
    let mut app = reader_app();
    app.proj.indexing = true;
    assert!(imports_say(&app, "Indexing The Project…"));
    assert!(!imports_say(&app, "No Imports Found"));
    app.proj.indexing = false;
    // The index is in; the import job that resolves it has not landed.
    app.proj.import_work.running = true;
    assert!(imports_say(&app, "Resolving Imports…"));
    assert!(!imports_say(&app, "No Imports Found"));
    app.proj.import_work.running = false;
    assert!(imports_say(&app, "No Imports Found"));

    // A refresh chip would show here (a key, something explained) — but not
    // while the pass it would start is running.
    app.llm_available = true;
    app.proj.explain.cache.insert(
        crate::explain::Node::File(PathBuf::from("/nonexistent/clew-ui-test/src/lib.rs")),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "s".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    {
        // Idle, it says what is current: the explanations — not "Up to date" a
        // second time beside the scan's own.
        let mut sim = sim_of(&app);
        assert!(
            shows(&mut sim, "No changes to explain"),
            "the refresh chip, idle"
        );
        assert!(
            text_at(&mut sim, |t| t.contains("Up to date"), 1).is_none(),
            "\"Up to date\" twice"
        );
        // A click asks first: the Explain sheet, with what it would cost,
        // not a pass of every function not yet explained.
        let sent = click(sim_of(&app), "No changes to explain");
        assert!(
            sent.iter().any(|m| matches!(
                m,
                Message::Project(ProjectMsg::SetupShow(crate::app::setup::SetupMode::Explain))
            )),
            "the chip opens the Explain sheet: {sent:?}"
        );
        assert!(
            !sent
                .iter()
                .any(|m| matches!(m, Message::Explain(ExplainMsg::RefreshAll))),
            "the chip ran a pass with no word of its cost"
        );
    }
    {
        // Not kept fresh by itself, changed code is said to be out of date.
        app.keep_explanations_fresh = false;
        app.proj
            .explain
            .changed_sources
            .insert(PathBuf::from("/nonexistent/clew-ui-test/src/lib.rs"));
        {
            let mut sim = sim_of(&app);
            assert!(shows(&mut sim, "Explanations out of date"));
            assert!(!shows(&mut sim, "No changes to explain"));
        }
        app.keep_explanations_fresh = true;
        app.proj.explain.changed_sources.clear();
    }
    app.proj.explain.running = true;
    app.proj.explain.progress = Some((3, 9));
    let mut sim = sim_of(&app);
    assert!(text_at(&mut sim, |t| t.contains("3/9"), 0).is_some());
    assert!(
        text_at(&mut sim, |t| t.contains("3/9"), 1).is_none(),
        "the pass's progress is shown twice"
    );
    assert!(
        !shows(&mut sim, "↻"),
        "the refresh chip shows beside the pass"
    );
}

/// The same for an empty call graph: the local one is linked from the symbol
/// index, so an empty graph says the project is being indexed until the
/// index is in, and only then that there are no functions.
#[test]
fn an_empty_call_graph_says_what_is_happening() {
    let calls_say = |app: &App, needle: &str| {
        let mut sim = sim_elem(super::project_calls_body(app));
        shows(&mut sim, needle)
    };
    let mut app = reader_app();
    app.proj.indexing = true;
    assert!(calls_say(&app, "Indexing The Project…"));
    assert!(!calls_say(&app, "No Functions Found"));
    app.proj.project_calls.building = true;
    assert!(calls_say(&app, "Building The Call Graph…"));
    app.proj.project_calls.building = false;
    app.proj.indexing = false;
    assert!(calls_say(&app, "No Functions Found"));
}

/// A17 / E2-9: the tutorial's spotlight regions start under what is DRAWN
/// above them — the toolbar and, when one shows, the update banner, which
/// pushes the body down — checked against where the sidebar's first tab and
/// the banner's text land on screen, not against the formula the regions are
/// computed with.
#[test]
fn the_tutorial_regions_start_under_what_is_drawn_above_them() {
    let mut app = reader_app();
    app.window_width = WINDOW.width;
    app.window_height = WINDOW.height;
    app.show_left_sidebar = true;
    app.show_bottom = false;
    let check = |app: &App| {
        let region = super::region_rect(app, crate::app::tutorial::Anchor::FileTools)
            .expect("the sheet's header is shown");
        let mut sim = sim_of(app);
        let name = text_at(&mut sim, |t| t == "lib.rs", 0).expect("the sheet's header");
        assert!(
            name.y >= region.y && name.y - region.y <= super::SHEET_HEADER_ROW_H,
            "the region starts at {} but the header's name is drawn at {}",
            region.y,
            name.y
        );
        let banner = text_at(&mut sim, |t| t.contains("is available"), 0);
        (region, banner)
    };
    let (_, banner) = check(&app);
    assert!(banner.is_none());
    app.update.available = Some(crate::AvailableUpdate {
        version: clew_core::update::Version {
            major: 9,
            minor: 9,
            patch: 9,
        },
        dmg_url: None,
        notes: Vec::new(),
    });
    let (region, banner) = check(&app);
    let banner = banner.expect("the update banner is drawn");
    assert!(
        region.y >= banner.y + banner.height,
        "the spotlight region covers the update banner"
    );
}

/// A download in progress can be stopped from the banner that shows it: its
/// Cancel sits beside the progress, and a click on it is the app's Cancel.
/// Nothing could stop an update download while clew ran.
#[test]
fn a_download_in_progress_is_cancelled_from_its_banner() {
    let mut app = blank_app();
    app.update.available = Some(crate::AvailableUpdate {
        version: clew_core::update::Version {
            major: 9,
            minor: 9,
            patch: 9,
        },
        dmg_url: None,
        notes: Vec::new(),
    });
    app.update.phase = crate::UpdatePhase::Downloading;
    app.update.progress = Some((1 << 20, Some(4 << 20)));
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Downloading Clew 9.9.9"));
    let sent = click(sim, "Cancel");
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Updater(crate::UpdaterMsg::CancelDownload)]
        ),
        "{sent:?}"
    );
}

/// What keeps answers from being heard is said on the Ask card, with what
/// puts it right: the voice to download — Download sends for it, the ✕
/// hides the notice — that it is downloading, once it is, and why its
/// download failed; or why the voice failed, with Settings, where voices
/// are tried. Nothing once a voice here reads the answer's language. Said
/// while Clew speaks too: a sentence another voice reads took it away.
#[test]
fn the_ask_card_says_what_keeps_answers_from_being_heard() {
    use crate::app::speech::Blocked;
    use clew_voice::speech;
    let mut app = blank_app();
    app.ask_view = crate::AskView::Compact;
    let dir = crate::app::tests::test_dir("ui-blocked-models");
    let _ = std::fs::remove_dir_all(&dir);
    let store = clew_voice::models::Store::new(dir);
    app.voice.store = Some(store.clone());
    let kokoro = speech::find("kokoro-v1.1-zh").unwrap();
    // Said of the last answer.
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 1,
        question: "what does total do?".into(),
        spoken: true,
        ..Default::default()
    });
    let missing = |model, lang| Blocked::Missing {
        model,
        lang,
        stream: 1,
    };
    // No voice here: no answer — this one, in Chinese — is heard.
    app.voice.speech.blocked = Some(missing("kokoro-v1.1-zh", "zh"));
    let needed = "To hear answers read aloud, download Kokoro Chinese";
    assert!(shows(&mut sim_of(&app), needed));
    let download = format!("Download ({} MB)", kokoro.size_mb());
    let sent = click(sim_of(&app), &download);
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Voice(crate::VoiceMsg::DownloadSpeech(
                "kokoro-v1.1-zh"
            ))]
        ),
        "{sent:?}"
    );
    let sent = click_right_of(
        || sim_of(&app),
        needed,
        |m| {
            matches!(
                m,
                Message::Voice(crate::VoiceMsg::DismissBlocked(Blocked::Missing {
                    model: "kokoro-v1.1-zh",
                    lang: "zh",
                    stream: 1
                }))
            )
        },
    );
    assert!(!sent.is_empty(), "its ✕ puts it away");
    // Downloading: that it is, how far it has come, and Cancel, where
    // Download was — not still to download it.
    let _ = app.update(Message::Voice(crate::VoiceMsg::DownloadSpeech(
        "kokoro-v1.1-zh",
    )));
    assert!(shows(&mut sim_of(&app), "0%"));
    assert!(shows(
        &mut sim_of(&app),
        &format!("Downloading Kokoro Chinese ({} MB)…", kokoro.size_mb())
    ));
    assert!(!shows(&mut sim_of(&app), needed));
    assert!(!shows(&mut sim_of(&app), &download));
    let sent = click(sim_of(&app), "Cancel");
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Voice(crate::VoiceMsg::CancelSpeechDownload(
                "kokoro-v1.1-zh"
            ))]
        ),
        "{sent:?}"
    );
    let _ = app.update(Message::Voice(crate::VoiceMsg::CancelSpeechDownload(
        "kokoro-v1.1-zh",
    )));
    // Its download failed: why, under it.
    app.voice
        .speech
        .download_errors
        .insert("kokoro-v1.1-zh", "the connection was reset".into());
    assert!(shows(&mut sim_of(&app), "the connection was reset"));
    // Supertonic here: a Chinese answer — this one — needs Kokoro
    // Chinese; an English one is read, and nothing is said.
    let supertonic = speech::find("supertonic-3").unwrap();
    for file in supertonic.files {
        let path = speech::path(&store, supertonic, file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }
    app.voice.speech.blocked = Some(missing("kokoro-v1.1-zh", "zh"));
    assert!(shows(
        &mut sim_of(&app),
        "Kokoro Chinese is needed to read this answer aloud"
    ));
    // Supertonic reading the answer's English sentences: still said.
    app.voice.speech.speak_for_test(Box::new(Playing), 0.5);
    assert!(app.voice.speech.is_speaking());
    assert!(shows(
        &mut sim_of(&app),
        "Kokoro Chinese is needed to read this answer aloud"
    ));
    app.voice.speech.blocked = Some(missing("supertonic-3", "en"));
    assert!(!shows(&mut sim_of(&app), "is needed to read"));
    // The voice failing: why, in its own words, and Settings.
    app.voice.speech.blocked = Some(Blocked::Failed {
        why: "Could not speak: the voice ended unexpectedly".into(),
        stream: 1,
    });
    assert!(shows(&mut sim_of(&app), "the voice ended unexpectedly"));
    let sent = click(sim_of(&app), "Settings");
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Settings(crate::SettingsMsg::OpenAt(
                crate::SettingsPage::Voice
            ))]
        ),
        "{sent:?}"
    );
}

/// The Files view marks what the working tree changes: a file by git's
/// letter for it, a folder holding a change by a dot; an unchanged one by
/// nothing.
#[test]
fn the_files_view_marks_what_changed() {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    let tree = crate::fs_scan::DirNode {
        files: vec!["README.md".into()],
        dirs: vec![(
            "src".into(),
            crate::fs_scan::DirNode {
                dirs: vec![],
                files: vec!["lib.rs".into(), "new.rs".into(), "same.rs".into()],
            },
        )],
    };
    app.proj.project.as_mut().unwrap().tree = tree;
    app.proj.expanded.insert("src".into());
    app.proj.git_status = [
        ("src/lib.rs".to_string(), 'M'),
        ("src/new.rs".to_string(), 'U'),
    ]
    .into_iter()
    .collect();
    let mut sim = sim_of(&app);
    let row_of = |sim: &mut Sim<'_>, name: &str| text_at(sim, |t| t == name, 0).expect(name);
    let lib = row_of(&mut sim, "lib.rs");
    let new = row_of(&mut sim, "new.rs");
    let m = text_at(&mut sim, |t| t == "M", 0).expect("a mark for the change");
    let u = text_at(&mut sim, |t| t == "U", 0).expect("a mark for the new file");
    assert!(
        (m.center_y() - lib.center_y()).abs() < 2.0,
        "on lib.rs's row"
    );
    assert!(
        (u.center_y() - new.center_y()).abs() < 2.0,
        "on new.rs's row"
    );
    // The folder holding them is marked by a drawn dot, which says how
    // many it holds in its tip: what it counts is asked of the tree.
    let tree = &app.proj.project.as_ref().unwrap().tree;
    let (_, src) = &tree.dirs[0];
    assert_eq!(super::sidebar::changed_inside(&app, "src", src), 2);
}

/// The Files view's tree takes the keyboard as a field does: a press on it
/// gives it the keys, and the keys that walk a tree are its moves, going no
/// further; a press elsewhere takes the keys away, and so does the code
/// having them (a file opened from the tree is read with `j`, as before).
/// ↓ in the filter above goes down to it.
#[test]
fn the_files_tree_takes_the_keyboard_as_a_field_does() {
    use crate::app::message::TreeKey;
    use iced::event::Status;
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    app.code_focused = false;
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        files: vec!["notes.txt".into()],
        dirs: vec![(
            "src".into(),
            crate::fs_scan::DirNode {
                dirs: vec![],
                files: vec!["lib.rs".into()],
            },
        )],
    };
    let down = || Key::Named(Named::ArrowDown);
    {
        let mut sim = sim_of(&app);
        assert_eq!(sim.tap_key(down()), Status::Ignored, "not the tree's yet");
        let src = text_at(&mut sim, |t| t == "src", 0).expect("the folder's row");
        sim.point_at(src.center());
        let _ = sim.simulate(iced_test::simulator::click());
        assert_eq!(sim.tap_key(down()), Status::Captured, "the tree's now");
        assert_eq!(sim.tap_key(Key::Character("p".into())), Status::Captured);
        // Away from the tree, the keys are no longer its.
        // The code, in the window's middle.
        sim.point_at(Point::new(WINDOW.width / 2.0, WINDOW.height / 2.0));
        let _ = sim.simulate(iced_test::simulator::click());
        assert_eq!(sim.tap_key(down()), Status::Ignored);
        let sent = sent_by(sim);
        let tree_keys: Vec<_> = sent
            .iter()
            .filter_map(|m| match m {
                Message::Window(WindowMsg::TreeKey(k)) => Some(*k),
                _ => None,
            })
            .collect();
        assert_eq!(tree_keys, [TreeKey::Down, TreeKey::Type('p')]);
        assert!(
            sent.iter()
                .any(|m| matches!(m, Message::Window(WindowMsg::TreeFocused(true))))
        );
        assert!(
            sent.iter()
                .any(|m| matches!(m, Message::Window(WindowMsg::TreeFocused(false))))
        );
    }
    // The code has the keys (a file opened from the tree): the tree lets
    // them go.
    app.code_focused = true;
    {
        let mut sim = sim_of(&app);
        let src = text_at(&mut sim, |t| t == "src", 0).expect("the folder's row");
        sim.point_at(src.center());
        let _ = sim.simulate(iced_test::simulator::click());
        assert_eq!(sim.tap_key(down()), Status::Ignored, "the code's");
    }
    // ↓ in the filter goes down to the tree.
    let mut sim = sim_of(&app);
    // The filter, above the tree's first row: a row's half, the gap, the
    // field's half.
    let src = text_at(&mut sim, |t| t == "src", 0).expect("the folder's row");
    sim.point_at(Point::new(
        src.x + 10.0,
        src.center_y() - super::TREE_ROW_H / 2.0 - 12.0 - 15.0,
    ));
    let _ = sim.simulate(iced_test::simulator::click());
    assert_eq!(sim.tap_key(down()), Status::Captured);
    assert!(
        sent_by(sim)
            .iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::FileFilterDown)))
    );
}

/// `app`'s window with the widget `id` holding the keys, then `events`:
/// how each event was taken, and what the window sent.
fn keys_held_by(app: &App, id: Id, events: &[Event]) -> (Vec<iced::event::Status>, Vec<Message>) {
    let mut renderer = renderer();
    let mut ui = UserInterface::build(super::view(app), WINDOW, Cache::default(), &mut renderer);
    let _ = run_operation(
        &mut ui,
        &renderer,
        iced::advanced::widget::operation::focusable::focus::<()>(id),
    );
    let mut sent = Vec::new();
    let (_, statuses) = ui.update(
        events,
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut clipboard::Null,
        &mut sent,
    );
    (statuses, sent)
}

/// A key pressed, as the window gets it: `key`, typing `typed`.
fn press(key: keyboard::Key, typed: keyboard::Key, modifiers: keyboard::Modifiers) -> Event {
    let text = match typed.as_ref() {
        keyboard::Key::Character(c) => Some(c.into()),
        _ => None,
    };
    Event::Keyboard(keyboard::Event::KeyPressed {
        key,
        modified_key: typed,
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers,
        text,
        repeat: false,
    })
}

/// A Files view with a folder and a file, for the tree's keys.
fn tree_app() -> App {
    let mut app = reader_app();
    // No repository at a path that is not there: no marks to read.
    app.proj.git_status_stale = false;
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    app.code_focused = false;
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        files: vec!["notes.txt".into()],
        dirs: vec![(
            "src".into(),
            crate::fs_scan::DirNode {
                dirs: vec![],
                files: vec!["lib.rs".into()],
            },
        )],
    };
    app
}

/// A dialog over the window holds the keys, though the tree had them: its
/// keys are not the tree's — an Esc closes the dialog, a letter goes
/// nowhere near the filter under it.
#[test]
fn the_tree_lets_the_keys_go_to_a_dialog_over_it() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = tree_app();
    let none = keyboard::Modifiers::empty();
    let down = || {
        press(
            Key::Named(Named::ArrowDown),
            Key::Named(Named::ArrowDown),
            none,
        )
    };
    let (statuses, sent) = keys_held_by(&app, super::files_tree_keys_id(), &[down()]);
    assert_eq!(
        statuses,
        [iced::event::Status::Captured],
        "the tree's: {sent:?}"
    );
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    let x = press(Key::Character("x".into()), Key::Character("x".into()), none);
    let (statuses, sent) = keys_held_by(&app, super::files_tree_keys_id(), &[down(), x]);
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::TreeKey(_)))),
        "{sent:?}"
    );
    assert!(statuses.iter().all(|s| *s == iced::event::Status::Ignored));
    // So Esc reaches the dialog, and closes it.
    type_key(&mut app, Key::Named(Named::Escape), none);
    assert!(!app.settings.open, "closed by the first Esc");
}

/// The tree's keys are the reading keys too — `j` `k` down and up, `h` out,
/// `l` in — and a character typed goes to the filter as typed, Shift and
/// all.
#[test]
fn the_tree_walks_by_the_reading_keys_and_types_as_typed() {
    use crate::app::message::TreeKey;
    use keyboard::Key;
    let none = keyboard::Modifiers::empty();
    let ch = |c: &str| Key::Character(c.into());
    let key = |k: &str, typed: &str, m| super::tree_keys::tree_key(&ch(k), &ch(typed), m);
    assert_eq!(key("j", "j", none), Some(TreeKey::Down));
    assert_eq!(key("k", "k", none), Some(TreeKey::Up));
    assert_eq!(key("h", "h", none), Some(TreeKey::Left));
    assert_eq!(key("l", "l", none), Some(TreeKey::Right));
    assert_eq!(
        key("j", "J", keyboard::Modifiers::SHIFT),
        Some(TreeKey::Type('J'))
    );
    assert_eq!(
        key("-", "_", keyboard::Modifiers::SHIFT),
        Some(TreeKey::Type('_')),
        "Shift and all"
    );
    assert_eq!(key("p", "p", none), Some(TreeKey::Type('p')));
    assert_eq!(
        key("j", "j", keyboard::Modifiers::COMMAND),
        None,
        "a shortcut"
    );
}

/// ↓ in a filter that lists nothing has no tree to go down to: the filter
/// keeps the keys, and F6 passes the tree by.
#[test]
fn an_empty_tree_is_not_gone_down_to() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = tree_app();
    let down = press(
        Key::Named(Named::ArrowDown),
        Key::Named(Named::ArrowDown),
        keyboard::Modifiers::empty(),
    );
    let (_, sent) = keys_held_by(&app, super::file_filter_id(), std::slice::from_ref(&down));
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::FileFilterDown))),
        "a tree to go to: {sent:?}"
    );
    app.file_filter = "zzz".into();
    let (statuses, sent) = keys_held_by(&app, super::file_filter_id(), &[down]);
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::FileFilterDown))),
        "{sent:?}"
    );
    assert_eq!(statuses, [iced::event::Status::Ignored]);
    // F6 from the filter goes on to the chat.
    app.region = crate::app::keys::Region::Sidebar;
    type_key(
        &mut app,
        Key::Named(Named::F6),
        keyboard::Modifiers::empty(),
    );
    assert_eq!(app.region, crate::app::keys::Region::Chat);
}

/// A window run as the runtime runs it: events through its widgets, what
/// they send — and the keys none took, as the window's key handler gets
/// them — through the app, the app's widget operations run on the window
/// built anew, the widgets' state kept from build to build.
struct Driven {
    renderer: iced::Renderer,
    cache: Option<Cache>,
    size: Size,
}

impl Driven {
    fn new(app: &App) -> Driven {
        Driven::sized(app, WINDOW)
    }

    fn sized(app: &App, size: Size) -> Driven {
        let mut driven = Driven {
            renderer: renderer(),
            cache: Some(Cache::default()),
            size,
        };
        driven.build(app);
        driven
    }

    /// `message` through the app, and the widget operations it asks for
    /// run on the window built anew, as the runtime runs them.
    fn deliver(&mut self, app: &mut App, message: Message) {
        let ops = ready_ops(app.update(message));
        let mut ui = UserInterface::build(
            super::view(app),
            self.size,
            self.cache.take().unwrap_or_default(),
            &mut self.renderer,
        );
        for mut op in ops {
            loop {
                ui.operate(&self.renderer, &mut black_box(&mut *op));
                match op.finish() {
                    Outcome::Chain(next) => op = next,
                    _ => break,
                }
            }
        }
        self.cache = Some(ui.into_cache());
    }

    /// How far the scrollable `id` is scrolled.
    fn scrolled(&mut self, app: &App, id: Id) -> Option<Vector> {
        let mut ui = UserInterface::build(
            super::view(app),
            self.size,
            self.cache.take().unwrap_or_default(),
            &mut self.renderer,
        );
        let mut probe = ScrollProbe {
            target: id,
            found: None,
        };
        ui.operate(&self.renderer, &mut probe);
        self.cache = Some(ui.into_cache());
        probe.found
    }

    fn build(&mut self, app: &App) {
        let ui = UserInterface::build(
            super::view(app),
            self.size,
            self.cache.take().unwrap_or_default(),
            &mut self.renderer,
        );
        self.cache = Some(ui.into_cache());
    }

    /// `events`, then a redraw; how each of `events` was taken.
    fn send(&mut self, app: &mut App, events: &[Event]) -> Vec<iced::event::Status> {
        let mut all = events.to_vec();
        all.push(Event::Window(window::Event::RedrawRequested(
            std::time::Instant::now(),
        )));
        let mut ui = UserInterface::build(
            super::view(app),
            self.size,
            self.cache.take().unwrap_or_default(),
            &mut self.renderer,
        );
        let mut sent = Vec::new();
        let (_, statuses) = ui.update(
            &all,
            mouse::Cursor::Unavailable,
            &mut self.renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        let mut cache = ui.into_cache();
        for (event, status) in all.iter().zip(&statuses) {
            if let Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event {
                let escape = matches!(
                    key.as_ref(),
                    keyboard::Key::Named(keyboard::key::Named::Escape)
                );
                if *status == iced::event::Status::Ignored || escape {
                    sent.push(Message::Editor(EditorMsg::KeyPressed(
                        key.clone(),
                        *modifiers,
                    )));
                }
            }
        }
        for message in sent {
            let ops = ready_ops(app.update(message));
            let mut ui =
                UserInterface::build(super::view(app), self.size, cache, &mut self.renderer);
            for mut op in ops {
                loop {
                    ui.operate(&self.renderer, &mut black_box(&mut *op));
                    match op.finish() {
                        Outcome::Chain(next) => op = next,
                        _ => break,
                    }
                }
            }
            cache = ui.into_cache();
        }
        self.cache = Some(cache);
        self.build(app);
        statuses[..events.len()].to_vec()
    }

    /// `key` pressed, plainly or with `modifiers`, then a redraw (which
    /// tells the app where the ring went).
    fn key(
        &mut self,
        app: &mut App,
        key: keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> iced::event::Status {
        let status = self.send(app, &[press(key.clone(), key, modifiers)])[0];
        let _ = self.send(app, &[]);
        status
    }

    fn tab(&mut self, app: &mut App, back: bool) -> iced::event::Status {
        let modifiers = if back {
            keyboard::Modifiers::SHIFT
        } else {
            keyboard::Modifiers::empty()
        };
        self.key(
            app,
            keyboard::Key::Named(keyboard::key::Named::Tab),
            modifiers,
        )
    }

    /// The widget holding the keys.
    fn focused(&mut self, app: &App) -> Option<Id> {
        let mut ui = UserInterface::build(
            super::view(app),
            self.size,
            self.cache.take().unwrap_or_default(),
            &mut self.renderer,
        );
        let found = run_operation(&mut ui, &self.renderer, find_focused());
        self.cache = Some(ui.into_cache());
        found
    }

    /// `id` given the keys, as a click on it gives them.
    fn focus(&mut self, app: &App, id: Id) {
        let mut ui = UserInterface::build(
            super::view(app),
            self.size,
            self.cache.take().unwrap_or_default(),
            &mut self.renderer,
        );
        let _ = run_operation(
            &mut ui,
            &self.renderer,
            iced::advanced::widget::operation::focusable::focus::<()>(id),
        );
        self.cache = Some(ui.into_cache());
    }
}

/// The widget operations `task` asks for at once — what waits (a file
/// read, an operation's answer) is left, as a turn of the runtime leaves
/// it for later.
fn ready_ops(task: iced::Task<Message>) -> Vec<Box<dyn Operation>> {
    use iced_test::futures::futures::{FutureExt, StreamExt};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let _inside = runtime.enter();
    let Some(mut stream) = iced_test::runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let mut ops = Vec::new();
    while let Some(Some(action)) = stream.next().now_or_never() {
        if let iced_test::runtime::Action::Widget(op) = action {
            ops.push(op);
        }
    }
    ops
}

/// Where the window's ring is: its place, how many stops, what it presses.
fn ring_at(app: &App) -> (Option<usize>, usize, Option<Message>) {
    crate::ui::jump::ring_placed(app.main_window).expect("the ring placed")
}

/// A control built as the window is laid out — in a `responsive`, as the
/// status bar's chips are — is a stop of its own: the ring on it presses
/// it, not the first control built with the view (whose number it took).
#[test]
fn a_control_built_as_laid_out_presses_itself() {
    use iced::widget::{button, column, responsive, text};
    let view = |ask: super::RingAsk| -> Element<'static, Message> {
        super::jump::begin(true);
        let early = Message::Nav(NavMsg::PaletteOpened);
        let first = super::jump::mark(button(text("early")).on_press(early.clone()), early);
        let second = responsive(|_| {
            let late = Message::Project(ProjectMsg::SetUpMissing);
            super::jump::mark(button(text("late")).on_press(late.clone()), late)
        });
        super::jump::root(
            column![first, second].into(),
            Some(super::jump::Up::Ring(ask)),
            false,
            None,
            true,
            super::jump::OnTop {
                layer: super::heard::Layer::Ask,
                scene: None,
            },
        )
    };
    let mut renderer = renderer();
    let size = Size::new(400.0, 300.0);
    super::jump::forget(None);
    // The first Tab puts the ring on the first control...
    let ui = UserInterface::build(
        view(super::RingAsk::Start { forward: true }),
        size,
        Cache::default(),
        &mut renderer,
    );
    let (at, count, pressed) = super::jump::ring_placed(None).expect("the ring placed");
    assert_eq!((at, count), (Some(0), 2), "both controls are stops");
    assert!(
        matches!(pressed, Some(Message::Nav(NavMsg::PaletteOpened))),
        "{pressed:?}"
    );
    let first = super::jump::ring_target(None);
    // ...and the next goes on to the one built as it was laid out.
    let mut ui = UserInterface::build(
        view(super::RingAsk::Kept),
        size,
        ui.into_cache(),
        &mut renderer,
    );
    let tab = keyboard::Key::Named(keyboard::key::Named::Tab);
    let mut sent = Vec::new();
    let _ = ui.update(
        &[press(tab.clone(), tab, keyboard::Modifiers::empty())],
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut clipboard::Null,
        &mut sent,
    );
    let (at, _, pressed) = super::jump::ring_placed(None).expect("the ring placed");
    assert_eq!(at, Some(1));
    assert!(
        matches!(pressed, Some(Message::Project(ProjectMsg::SetUpMissing))),
        "its own press, not the first control's: {pressed:?}"
    );
    // Another stop, by another number: the ring is drawn round it alone.
    assert_ne!(super::jump::ring_target(None), first);
    super::jump::forget(None);
}

/// Tab, no field holding the keys, rings the window's first stop — not its
/// title bar's, which come last — and goes from stop to stop: buttons and
/// fields alike, the filter field and the tree each one, Shift-Tab back.
/// A field reached holds the keys; a control reached is named in the status
/// bar, and Enter presses it as a click does, the ring staying.
#[test]
fn tab_walks_the_controls_and_fields_and_enter_presses() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = tree_app();
    app.code_focused = true;
    let mut window = Driven::new(&app);
    assert_eq!(window.tab(&mut app, false), iced::event::Status::Captured);
    assert!(app.ring.is_some(), "up");
    let (at, count, first) = ring_at(&app);
    assert_eq!(at, Some(0));
    assert!(count > 10, "{count} stops");
    assert!(
        !matches!(first, Some(Message::Window(WindowMsg::ToggleAppMenu))),
        "the title bar's come last: {first:?}"
    );
    // Back from the first: the last, the title bar's.
    window.tab(&mut app, true);
    assert_eq!(ring_at(&app).0, Some(count - 1));
    window.tab(&mut app, false);
    // On, to the filter: it holds the keys; then the tree, one stop.
    let mut reached = Vec::new();
    let mut said = Vec::new();
    for _ in 0..count {
        window.tab(&mut app, false);
        let held = window.focused(&app);
        if let Some(id) = held.clone() {
            reached.push(id);
            said.push(app.status.clone());
        }
        if held == Some(super::files_tree_keys_id()) {
            break;
        }
    }
    assert_eq!(
        reached,
        [super::file_filter_id(), super::files_tree_keys_id()],
        "the filter, then the tree"
    );
    // Each named as a control is: a field by what it asks for — the
    // status bar was left blank on one.
    assert_eq!(said[0], "Filter files", "the filter named");
    assert!(!said[1].is_empty(), "the tree named");
    assert!(
        ring_at(&app).2.is_none(),
        "a field is not pressed by the ring"
    );
    // Past the tree: not one of its rows (its own keys walk them).
    window.tab(&mut app, false);
    let past = format!("{:?}", ring_at(&app).2);
    assert!(
        !past.contains("OpenRel") && !past.contains("ToggleDir"),
        "a row of the tree: {past}"
    );
    window.tab(&mut app, true);
    window.tab(&mut app, true);
    assert_eq!(window.focused(&app), Some(super::file_filter_id()), "back");
    // On to the strip's Weak Spots: named, then pressed.
    for _ in 0..count {
        if matches!(ring_at(&app).2, Some(Message::Weak(crate::WeakMsg::Show))) {
            break;
        }
        window.tab(&mut app, false);
    }
    assert_eq!(window.focused(&app), None, "no field holds the keys");
    assert!(!app.status.is_empty(), "named: {}", app.status);
    window.key(
        &mut app,
        Key::Named(Named::Enter),
        keyboard::Modifiers::empty(),
    );
    assert!(app.proj.weak.showing, "pressed");
    assert!(app.ring.is_some(), "the ring stays");
    assert!(
        matches!(ring_at(&app).2, Some(Message::Weak(crate::WeakMsg::Show))),
        "on what it pressed: {:?}",
        ring_at(&app).2
    );
}

/// The ring stays on the control it pressed, wherever the press moved it:
/// the sidebar's toggle, pressed, takes the sidebar's stops from before it,
/// and the ring is still on the toggle — not on the stop now where it was
/// (the window's Close, past the end), whose Enter would close the window.
#[test]
fn the_ring_stays_on_what_it_pressed() {
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let mut app = tree_app();
    app.show_left_sidebar = true;
    app.code_focused = true;
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let (_, count, _) = ring_at(&app);
    let toggle = format!("{:?}", Some(Message::Window(WindowMsg::ToggleLeftSidebar)));
    for _ in 0..count {
        if format!("{:?}", ring_at(&app).2) == toggle {
            break;
        }
        window.tab(&mut app, false);
    }
    assert_eq!(format!("{:?}", ring_at(&app).2), toggle, "reached");
    window.key(&mut app, Key::Named(Named::Enter), none);
    assert!(!app.show_left_sidebar, "hidden");
    assert_eq!(format!("{:?}", ring_at(&app).2), toggle, "still on it");
    window.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.show_left_sidebar, "shown again, not the window closed");
    assert_eq!(format!("{:?}", ring_at(&app).2), toggle, "and still on it");
}

/// The messages `task` sends, run to its end: for a task that ends by
/// itself (a message sent on), never one that waits on the world.
fn task_sends(task: iced::Task<Message>) -> Vec<Message> {
    use iced_test::futures::futures::StreamExt;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    let _inside = runtime.enter();
    let Some(stream) = iced_test::runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let actions: Vec<_> = runtime.block_on(stream.collect());
    actions
        .into_iter()
        .filter_map(|action| match action {
            iced_test::runtime::Action::Output(message) => Some(message),
            _ => None,
        })
        .collect()
}

/// Enter on the window's Close, the ring on it, closes the window as a
/// click does: the press goes to the shell, which asks about unsaved edits
/// and lets the window go — not to the App, which takes no Close.
#[cfg(not(target_os = "macos"))]
#[test]
fn enter_on_the_rings_close_closes_the_window() {
    let none = keyboard::Modifiers::empty();
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.tab(&mut app, true);
    let (_, count, _) = ring_at(&app);
    for _ in 0..count {
        if matches!(ring_at(&app).2, Some(Message::Window(WindowMsg::Close))) {
            break;
        }
        window.tab(&mut app, true);
    }
    assert!(matches!(
        ring_at(&app).2,
        Some(Message::Window(WindowMsg::Close))
    ));
    let task = app.update(Message::Editor(EditorMsg::KeyPressed(
        keyboard::Key::Named(keyboard::key::Named::Enter),
        none,
    )));
    let sent = task_sends(task);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::Close))),
        "sent on, to the shell: {sent:?}"
    );
}

/// Esc puts the ring away, and the keys go back where they were — the
/// code, its reading keys at work again; so does any other key, doing what
/// it does.
#[test]
fn the_ring_put_away_gives_the_keys_back() {
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let mut app = reader_app();
    app.code_focused = true;
    let line = |app: &App| app.active_viewer().unwrap().caret.map_or(0, |(l, _)| l);
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    assert!(!app.code_focused);
    window.key(&mut app, Key::Named(Named::Escape), none);
    assert_eq!(app.ring, None);
    assert!(app.code_focused, "the code's again");
    let before = line(&app);
    window.key(&mut app, Key::Character("j".into()), none);
    assert_eq!(line(&app), before + 1, "j reads on");
    // Another key: the ring goes, and the key does what it does.
    window.tab(&mut app, false);
    window.key(&mut app, Key::Character("j".into()), none);
    assert_eq!(app.ring, None);
    assert_eq!(line(&app), before + 2, "j read on, the ring gone");
}

/// A field taking the keys — a press that focuses one — puts the ring away:
/// its arrows are the field's, not the ring's.
#[test]
fn a_field_taking_the_keys_puts_the_ring_away() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = tree_app();
    app.sidebar = crate::SidebarTab::Search;
    app.code_focused = true;
    let line = |app: &App| app.active_viewer().unwrap().caret.map_or(0, |(l, _)| l);
    let before = line(&app);
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    window.focus(&app, super::search_input_id());
    let status = window.key(
        &mut app,
        Key::Named(Named::ArrowDown),
        keyboard::Modifiers::empty(),
    );
    assert_eq!(app.ring, None, "put away");
    // The keys are the field's: the arrow went nowhere near the code.
    assert!(!app.code_focused);
    assert_eq!(line(&app), before, "the code's caret stayed");
    assert_ne!(
        ring_at_or_none(&app),
        Some(1),
        "the arrow did not move it: {status:?}"
    );
}

fn ring_at_or_none(app: &App) -> Option<usize> {
    crate::ui::jump::ring_placed(app.main_window).and_then(|(at, _, _)| at)
}

/// Tab from a field the pointer gave the keys to goes on to the stop after
/// it — the filter's next is the tree.
#[test]
fn tab_from_a_field_goes_on_from_it() {
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.focus(&app, super::file_filter_id());
    window.tab(&mut app, false);
    assert_eq!(window.focused(&app), Some(super::files_tree_keys_id()));
    window.tab(&mut app, true);
    assert_eq!(
        window.focused(&app),
        Some(super::file_filter_id()),
        "and back"
    );
}

/// A dialog come up takes the ring to its own first stop, and only its
/// own; closed, the ring is back on what opened it.
#[test]
fn a_dialog_takes_the_ring_and_gives_it_back() {
    let mut app = reader_app();
    let mut window = Driven::new(&app);
    for _ in 0..4 {
        window.tab(&mut app, false);
    }
    let (under, window_count, press) = ring_at(&app);
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    let _ = window.send(&mut app, &[]);
    let (at, count, _) = ring_at(&app);
    assert_eq!(at, Some(0), "the dialog's first");
    assert_ne!(count, window_count, "the dialog's own stops");
    window.tab(&mut app, false);
    assert_eq!(ring_at(&app).0, Some(1));
    let _ = app.update(Message::Settings(crate::SettingsMsg::Close));
    let _ = window.send(&mut app, &[]);
    let (back, _, back_press) = ring_at(&app);
    assert_eq!(back, under, "back on what it was on");
    assert_eq!(format!("{back_press:?}"), format!("{press:?}"));
}

/// Tab is each window's own: a field holding the keys in another window
/// does not keep this one from ringing its controls, and its ring going
/// round leaves the other's where it is.
#[test]
fn tab_is_each_windows_own() {
    let mut first = tree_app();
    first.main_window = Some(iced::window::Id::unique());
    let mut second = tree_app();
    second.main_window = Some(iced::window::Id::unique());
    let mut one = Driven::new(&first);
    let mut two = Driven::new(&second);
    one.focus(&first, super::file_filter_id());
    two.tab(&mut second, false);
    assert_eq!(
        second.ring,
        Some(crate::ui::RingAsk::Kept),
        "rung, from its own first stop"
    );
    assert_eq!(ring_at(&second).0, Some(0));
    // Both up: the second's Tab moves the second's alone.
    one.tab(&mut first, true);
    one.tab(&mut first, true);
    let (at, _, press) = ring_at(&first);
    for _ in 0..3 {
        two.tab(&mut second, false);
    }
    assert_eq!(ring_at(&second).0, Some(3));
    let (still, _, still_press) = ring_at(&first);
    assert_eq!(still, at, "the first window's ring stayed");
    assert_eq!(format!("{still_press:?}"), format!("{press:?}"));
}

/// A press of the pointer puts the ring away, the keys where it puts them.
#[test]
fn a_press_of_the_pointer_puts_the_ring_away() {
    let mut app = tree_app();
    app.code_focused = true;
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    assert!(app.ring.is_some());
    let _ = window.send(
        &mut app,
        &[Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))],
    );
    assert_eq!(app.ring, None, "put away");
}

/// The tutorial's keys are its own: Tab puts up no ring over it.
#[test]
fn the_tutorial_keeps_tab() {
    let mut app = reader_app();
    let _ = app.update(Message::Tutorial(crate::TutorialMsg::Begin));
    assert!(app.tutorial.is_some());
    let mut window = Driven::new(&app);
    assert_ne!(window.tab(&mut app, false), iced::event::Status::Captured);
    assert_eq!(app.ring, None);
}

/// Put away with Esc under a dialog the ring's control opened, the keys
/// are not the code's — its reading keys would act under the dialog — and
/// a control that gave the code the keys gives them for good: Esc then
/// leaves them there.
#[test]
fn the_keys_go_back_where_they_are_now() {
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let line = |app: &App| app.active_viewer().unwrap().caret.map_or(0, |(l, _)| l);
    // A dialog came up over the code since the ring came up.
    let mut app = reader_app();
    app.code_focused = true;
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    let _ = window.send(&mut app, &[]);
    window.key(&mut app, Key::Named(Named::Escape), none);
    assert_eq!(app.ring, None);
    assert!(app.settings.open, "the dialog stays");
    assert!(!app.code_focused, "not the code's, under the dialog");
    let before = line(&app);
    window.key(&mut app, Key::Character("j".into()), none);
    assert_eq!(line(&app), before, "j moved nothing under it");
    // The dialog's ×, pressed by the ring, gave the code the keys back.
    let mut app = reader_app();
    app.code_focused = true;
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    assert!(!app.code_focused);
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let (_, count, _) = ring_at(&app);
    for _ in 0..count {
        if matches!(
            ring_at(&app).2,
            Some(Message::Settings(crate::SettingsMsg::Close))
        ) {
            break;
        }
        window.tab(&mut app, false);
    }
    assert!(
        matches!(
            ring_at(&app).2,
            Some(Message::Settings(crate::SettingsMsg::Close))
        ),
        "on its ×: {:?}",
        ring_at(&app).2
    );
    window.key(&mut app, Key::Named(Named::Enter), none);
    assert!(!app.settings.open, "closed");
    window.key(&mut app, Key::Named(Named::Escape), none);
    assert_eq!(app.ring, None);
    assert!(app.code_focused, "the code's, as the × gave them");
    let before = line(&app);
    window.key(&mut app, Key::Character("j".into()), none);
    assert_eq!(line(&app), before + 1, "j reads on");
}

/// The ring come up from a field and put away by Esc gives the field the
/// keys back: they are not left nowhere.
#[test]
fn the_ring_put_away_gives_a_field_its_keys_back() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.focus(&app, super::file_filter_id());
    app.code_focused = false;
    window.tab(&mut app, true);
    assert_eq!(window.focused(&app), None, "back to a control: no field");
    window.key(
        &mut app,
        Key::Named(Named::Escape),
        keyboard::Modifiers::empty(),
    );
    assert_eq!(app.ring, None);
    assert_eq!(
        window.focused(&app),
        Some(super::file_filter_id()),
        "the filter's again"
    );
}

/// The ring come up from a field, and a dialog over the field since: Esc
/// puts the ring away without giving the keys back to the field behind the
/// dialog — what was typed next went into it, unseen.
#[test]
fn esc_on_the_ring_gives_no_field_under_a_dialog_the_keys() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.focus(&app, super::file_filter_id());
    app.code_focused = false;
    window.tab(&mut app, true);
    assert_eq!(window.focused(&app), None, "on a control: no field");
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    let _ = window.send(&mut app, &[]);
    window.key(
        &mut app,
        Key::Named(Named::Escape),
        keyboard::Modifiers::empty(),
    );
    assert_eq!(app.ring, None);
    assert_ne!(
        window.focused(&app),
        Some(super::file_filter_id()),
        "the filter is under the dialog"
    );
}

/// The window changed under a dialog — the sidebar put away, its controls
/// with it — the ring is given back on the control it was on, found by
/// what it is, not on whatever came to stand at its old place.
#[test]
fn a_dialog_gone_gives_the_ring_back_on_the_same_control() {
    let mut app = tree_app();
    app.show_left_sidebar = true;
    let mut window = Driven::new(&app);
    // From the end: a control after the sidebar's.
    window.tab(&mut app, true);
    window.tab(&mut app, true);
    let (under, _, press) = ring_at(&app);
    assert!(press.is_some());
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    let _ = window.send(&mut app, &[]);
    app.show_left_sidebar = false;
    let _ = app.update(Message::Settings(crate::SettingsMsg::Close));
    let _ = window.send(&mut app, &[]);
    let (back, _, back_press) = ring_at(&app);
    assert_ne!(back, under, "the sidebar's stops are gone: it moved up");
    assert_eq!(format!("{back_press:?}"), format!("{press:?}"));
}

/// A shortcut pressed with the ring up from a field puts the ring away and
/// does what it does, at once: Ctrl-P opened nothing, and had to be pressed
/// again.
#[test]
fn a_shortcut_with_the_ring_up_does_what_it_does() {
    use keyboard::Key;
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.focus(&app, super::file_filter_id());
    app.code_focused = false;
    window.tab(&mut app, true);
    assert!(app.ring.is_some());
    let p = Key::Character("p".into());
    let task = app.update(Message::Editor(EditorMsg::KeyPressed(
        p,
        keyboard::Modifiers::COMMAND,
    )));
    assert_eq!(app.ring, None);
    let next = task_sends(task);
    assert!(
        next.iter().any(|m| matches!(
            m,
            Message::Editor(EditorMsg::KeyPressed(Key::Character(c), mods))
                if c.as_str() == "p" && mods.command()
        )),
        "{next:?}"
    );
    for m in next {
        let _ = app.update(m);
    }
    assert!(app.proj.finder.open, "the command bar is up");
}

/// Page Up and Page Down, Home and End — and with Ctrl (Cmd) the file's
/// start and end — move in the code, as every editor reads by.
#[test]
fn page_home_and_end_keys_move_in_the_code() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = reader_app();
    app.code_focused = true;
    app.active_viewer_mut().unwrap().caret = Some((5, 3));
    let key = |app: &mut App, named: Named, modifiers: keyboard::Modifiers| {
        let _ = app.update(Message::Editor(EditorMsg::KeyPressed(
            Key::Named(named),
            modifiers,
        )));
    };
    let none = keyboard::Modifiers::empty();
    let caret = |app: &App| app.active_viewer().unwrap().caret.unwrap();
    let line_len = app.active_viewer().unwrap().line_len(5);
    key(&mut app, Named::End, none);
    assert_eq!(caret(&app), (5, line_len));
    key(&mut app, Named::Home, none);
    assert_eq!(caret(&app), (5, 0));
    let top = app.active_viewer().unwrap().scroll_y;
    key(&mut app, Named::PageDown, none);
    assert!(app.active_viewer().unwrap().scroll_y > top, "a page down");
    key(&mut app, Named::PageUp, none);
    assert_eq!(app.active_viewer().unwrap().scroll_y, top, "and back");
    key(&mut app, Named::End, keyboard::Modifiers::COMMAND);
    let last = app.active_viewer().unwrap().lines.len() - 1;
    assert_eq!(caret(&app).0, last, "the file's end");
    key(&mut app, Named::Home, keyboard::Modifiers::COMMAND);
    assert_eq!(caret(&app).0, 0, "the file's start");
    // Not while a field has the keys: they are its.
    app.code_focused = false;
    key(&mut app, Named::End, keyboard::Modifiers::COMMAND);
    assert_eq!(caret(&app).0, 0);
}

/// A fold key that folds nothing (`za` off any fold) leaves the view where
/// it was: it snapped the view to a row.
#[test]
fn a_fold_key_that_folds_nothing_leaves_the_view() {
    use keyboard::Key;
    let mut app = reader_app();
    app.code_focused = true;
    app.active_viewer_mut().unwrap().caret = Some((40, 0));
    app.active_viewer_mut().unwrap().scroll_y = 333.0;
    for c in ["z", "a"] {
        let _ = app.update(Message::Editor(EditorMsg::KeyPressed(
            Key::Character(c.into()),
            keyboard::Modifiers::empty(),
        )));
    }
    assert_eq!(app.active_viewer().unwrap().scroll_y, 333.0);
}

/// Ask made large holds the keys as a dialog does: the ring put away from
/// over it does not give them to the code under it.
#[test]
fn the_ring_put_away_over_a_large_ask_leaves_the_code_without_the_keys() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = reader_app();
    app.code_focused = true;
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let _ = app.update(Message::Ask(AskMsg::Toggle));
    app.ask_view = crate::AskView::Expanded;
    let _ = window.send(&mut app, &[]);
    window.key(
        &mut app,
        Key::Named(Named::Escape),
        keyboard::Modifiers::empty(),
    );
    assert_eq!(app.ring, None);
    assert!(!app.code_focused, "Ask, large, has them");
}

/// F6 opened the chat, then its × put it away: opened again by hand, F6
/// going on from it leaves it open — it put away the Ask the reader had
/// opened.
#[test]
fn f6_leaves_an_ask_opened_by_hand() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = reader_app();
    app.code_focused = true;
    let f6 = |app: &mut App| {
        let _ = app.update(Message::Editor(EditorMsg::KeyPressed(
            Key::Named(Named::F6),
            keyboard::Modifiers::empty(),
        )));
    };
    for _ in 0..6 {
        if app.ask_view.is_open() {
            break;
        }
        f6(&mut app);
    }
    assert!(app.ask_view.is_open(), "F6 came to the chat");
    let _ = app.update(Message::Ask(AskMsg::Hide));
    assert!(!app.ask_view.is_open());
    // Opened by hand, its field clicked into.
    let _ = app.update(Message::Ask(AskMsg::Toggle));
    app.code_focused = false;
    assert!(app.ask_view.is_open());
    f6(&mut app);
    assert!(app.ask_view.is_open(), "the reader's Ask stays");
}

/// A control made an element after another was named keeps its own name:
/// the ring on it said none (the other's press was the one named last).
#[test]
fn a_control_made_an_element_late_keeps_its_own_name() {
    use iced::widget::{column, text};
    let view = |ask: super::RingAsk| -> Element<'static, Message> {
        super::jump::begin(true);
        let alpha = super::heard::said("Alpha", Message::Nav(NavMsg::PaletteOpened));
        let early = super::press::button(text("one")).on_press(alpha);
        let beta = super::heard::said("Beta", Message::Project(ProjectMsg::SetUpMissing));
        let second: Element<'static, Message> =
            super::press::button(text("two")).on_press(beta).into();
        let first: Element<'static, Message> = early.into();
        super::jump::root(
            column![first, second].into(),
            Some(super::jump::Up::Ring(ask)),
            false,
            None,
            true,
            super::jump::OnTop {
                layer: super::heard::Layer::Ask,
                scene: None,
            },
        )
    };
    let mut renderer = renderer();
    let size = Size::new(400.0, 300.0);
    super::jump::forget(None);
    let ui = UserInterface::build(
        view(super::RingAsk::Start { forward: false }),
        size,
        Cache::default(),
        &mut renderer,
    );
    let mut ui = UserInterface::build(
        view(super::RingAsk::Kept),
        size,
        ui.into_cache(),
        &mut renderer,
    );
    let tab = keyboard::Key::Named(keyboard::key::Named::Tab);
    let mut sent = Vec::new();
    let _ = ui.update(
        &[press(tab.clone(), tab, keyboard::Modifiers::empty())],
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut clipboard::Null,
        &mut sent,
    );
    assert_eq!(super::jump::ring_placed(None).unwrap().0, Some(0));
    let said: Vec<Option<String>> = sent
        .iter()
        .filter_map(|m| match m {
            Message::Window(WindowMsg::RingMoved(_, name)) => Some(name.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(said, [Some("Alpha".to_string())]);
    super::jump::forget(None);
}

/// A dialog with no control of its own — the finder with nothing found —
/// keeps the ring in it, as one with controls does: Tab does not go on to
/// the window under it.
#[test]
fn a_dialog_with_no_controls_keeps_the_ring() {
    let mut app = reader_app();
    let _ = app.update(Message::Nav(NavMsg::FinderOpened(
        crate::session::finder::FinderMode::Files,
    )));
    let _ = app.update(Message::Nav(NavMsg::FinderQueryChanged(":".into())));
    let mut window = Driven::new(&app);
    window.focus(&app, super::finder_input_id());
    window.tab(&mut app, false);
    let (_, count, press) = ring_at(&app);
    assert_eq!(count, 1, "the finder's field alone");
    assert!(press.is_none(), "nothing under it: {press:?}");
    assert_eq!(window.focused(&app), Some(super::finder_input_id()));
}

/// Another dialog come up in the place of the one the ring was in takes
/// the ring to its own first stop.
#[test]
fn a_dialog_in_anothers_place_starts_the_ring_over() {
    let mut app = reader_app();
    app.show_app_menu = true;
    let mut window = Driven::new(&app);
    for _ in 0..4 {
        window.tab(&mut app, false);
    }
    assert_eq!(ring_at(&app).0, Some(3));
    // The menu's item opened a dialog in its place.
    let _ = app.update(Message::Settings(crate::SettingsMsg::Open));
    let _ = window.send(&mut app, &[]);
    assert!(app.settings.open);
    let (at, _, press) = ring_at(&app);
    assert_eq!(at, Some(0), "the dialog's first stop: {press:?}");
}

/// The codes or the tour, begun while the ring is up — by a menu's
/// command, as the menu bar sends ⌘J on macOS — put the ring away: it does
/// not come back once they are done.
#[test]
fn the_codes_and_the_tour_put_the_ring_away() {
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let _ = app.on_menu_action(crate::keymap::Action::Jump);
    assert!(app.jump.is_some());
    assert_eq!(app.ring, None);
    // Any command of the menu bar's.
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let _ = app.on_menu_action(crate::keymap::Action::ZoomIn);
    assert_eq!(app.ring, None);
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let _ = app.update(Message::Tutorial(crate::TutorialMsg::Begin));
    assert_eq!(app.ring, None);
}

/// What else is said in the status bar while the ring is up stays when
/// the ring goes: only the name it said goes with it.
#[test]
fn the_ring_takes_away_only_what_it_said() {
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let mut app = tree_app();
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    assert!(!app.status.is_empty(), "named");
    window.key(&mut app, Key::Named(Named::Escape), none);
    assert!(app.status.is_empty(), "its name went with it");
    window.tab(&mut app, false);
    app.status = "Could not save shortcuts".into();
    window.key(&mut app, Key::Named(Named::Escape), none);
    assert_eq!(app.status, "Could not save shortcuts");
}

/// Esc on a field the ring is on in a dialog puts the ring away, as it does
/// on a button there: it does not close the dialog as well.
#[test]
fn esc_on_a_ringed_field_puts_away_the_ring_alone() {
    use keyboard::Key;
    use keyboard::key::Named;
    let mut app = reader_app();
    let _ = app.update(Message::Connect(crate::ConnectMsg::Open));
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let (_, count, _) = ring_at(&app);
    // A field: a stop the ring presses nothing on.
    for _ in 0..count {
        if ring_at(&app).2.is_none() {
            break;
        }
        window.tab(&mut app, false);
    }
    assert!(ring_at(&app).2.is_none(), "on a field");
    window.key(
        &mut app,
        Key::Named(Named::Escape),
        keyboard::Modifiers::empty(),
    );
    assert_eq!(app.ring, None, "put away");
    assert!(app.connect.is_some(), "the dialog stays");
}

/// Every control the ring reaches says its own name in the status bar —
/// a switch its name, not "On" or "Off"; one of two controls pressing the
/// same thing its own, not the other's.
#[test]
fn the_ring_says_each_controls_own_name() {
    let mut app = tree_app();
    app.code_focused = true;
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let (_, count, _) = ring_at(&app);
    let mut unnamed = Vec::new();
    for _ in 0..count {
        let (_, _, press) = ring_at(&app);
        if press.is_some() && app.status.is_empty() {
            unnamed.push(format!("{press:?}"));
        }
        window.tab(&mut app, false);
    }
    assert!(unnamed.is_empty(), "said no name: {unnamed:#?}");
    // A switch, by its name alone.
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Voice,
    )));
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let (_, count, _) = ring_at(&app);
    let mut said = Vec::new();
    for _ in 0..count {
        said.push(app.status.clone());
        window.tab(&mut app, false);
    }
    assert!(
        !said
            .iter()
            .any(|s| s.ends_with(": On") || s.ends_with(": Off")),
        "a switch said as one of its states: {said:#?}"
    );
    assert!(
        said.iter().any(|s| s == "Run spoken commands"),
        "a switch, by its name: {said:#?}"
    );
}

/// A drop-down is worked from the keyboard as from the pointer: the ring
/// names it by its field and the value it shows; Enter opens its list, the
/// value as it was; the arrows, Home and End and a letter walk the rows; Esc
/// puts the list away and leaves Settings up; Tab puts it away and moves
/// on; Enter picks. Pressed from the ring it moved on to the next value at
/// each Enter — Display language went to French, then Chinese, then
/// Korean — and the ring named it by the value it would switch to.
#[test]
fn a_drop_down_opens_and_is_walked_from_the_keyboard() {
    use crate::llm::Provider;
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::LanguageModel,
    )));
    let _ = app.update(Message::Settings(crate::SettingsMsg::ProviderPicked(
        Provider::Anthropic,
    )));
    let mut driven = Driven::new(&app);
    let to_provider = |driven: &mut Driven, app: &mut App| {
        let mut steps = 0;
        while !app.status.starts_with("Provider") {
            let _ = driven.tab(app, false);
            steps += 1;
            assert!(
                steps < 80,
                "the ring never reached Provider: {}",
                app.status
            );
        }
    };
    to_provider(&mut driven, &mut app);
    assert_eq!(
        app.status, "Provider: Anthropic",
        "named by field and value"
    );
    // Enter opens the list, and changes nothing.
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    let at = |app: &App| app.picker.as_ref().map(|p| p.at);
    assert_eq!(at(&app), Some(0), "open, on the value shown");
    // Under its well, as wide as its rows: laid out as wide as the
    // window, it opened at the window's left edge, over the sidebar.
    {
        let mut sim = sim_of(&app);
        let well = text_at(&mut sim, |t| t == "Anthropic", 0).expect("the well");
        let row = text_at(&mut sim, |t| t == "DeepSeek", 0).expect("its list");
        assert!(
            row.x >= well.x - 40.0 && row.x <= well.x + 40.0,
            "the list is not under its well: {row:?} {well:?}"
        );
        assert!(row.y > well.y, "{row:?} {well:?}");
    }
    assert_eq!(
        app.settings.provider,
        Provider::Anthropic,
        "Enter changed it"
    );
    // The arrows walk its rows, not the ring.
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    assert_eq!(at(&app), Some(2));
    assert_eq!(app.status, "Provider: Anthropic", "the ring moved");
    let _ = driven.key(&mut app, Key::Named(Named::End), none);
    assert_eq!(at(&app), Some(3));
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    assert_eq!(at(&app), Some(3), "past the last row");
    let _ = driven.key(&mut app, Key::Named(Named::Home), none);
    assert_eq!(at(&app), Some(0));
    let _ = driven.key(&mut app, Key::Character("d".into()), none);
    assert_eq!(at(&app), Some(2), "a letter: the row beginning with it");
    // Esc puts the list away, nothing picked, Settings still up.
    let _ = driven.key(&mut app, Key::Named(Named::Escape), none);
    assert!(app.picker.is_none(), "Esc left the list up");
    assert!(app.settings.open, "Esc closed Settings with the list");
    assert_eq!(app.settings.provider, Provider::Anthropic);
    // Tab puts it away too, and moves on.
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.picker.is_some());
    let _ = driven.tab(&mut app, false);
    assert!(app.picker.is_none(), "Tab left the list up");
    assert!(
        !app.status.starts_with("Provider"),
        "Tab stayed: {}",
        app.status
    );
    // Enter picks the row the keys are on.
    let _ = driven.tab(&mut app, true);
    to_provider(&mut driven, &mut app);
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.picker.is_none(), "picked, and put away");
    assert_eq!(app.settings.provider, Provider::DeepSeek);
    assert!(app.settings.open);
    assert_eq!(
        app.status, "Provider: DeepSeek",
        "the ring on it, named anew"
    );
    // Settings closed under an open list: the next key is not the list's.
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.picker.is_some());
    app.settings.open = false;
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    assert!(app.picker.is_none(), "a list not drawn held the keys");
}

/// A drop-down picked other than from its list — by voice, which says each
/// row — is put away; one whose rows changed under it is no longer the
/// keys'. Its list gone from the window, it stood open unseen: it took
/// every key, and Enter picked the row it had when it opened.
#[test]
fn a_drop_down_whose_rows_went_is_not_the_keys() {
    use crate::llm::Provider;
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::LanguageModel,
    )));
    let _ = app.update(Message::Settings(crate::SettingsMsg::ProviderPicked(
        Provider::Anthropic,
    )));
    let mut driven = Driven::new(&app);
    let mut steps = 0;
    while !app.status.starts_with("Provider") {
        let _ = driven.tab(&mut app, false);
        steps += 1;
        assert!(steps < 80, "the ring never reached Provider");
    }
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.picker.is_some());
    // Said by voice: picked, and put away.
    driven.deliver(
        &mut app,
        Message::Settings(crate::SettingsMsg::ProviderPicked(Provider::DeepSeek)),
    );
    assert!(app.picker.is_none(), "picked by voice, the list stood open");
    assert_eq!(app.settings.provider, Provider::DeepSeek);
    // Open again, the keys on another row; then its rows change under it.
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    let picker = app.picker.as_mut().expect("open again");
    picker.key ^= 1;
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert_eq!(
        app.settings.provider,
        Provider::DeepSeek,
        "Enter picked from a list no longer drawn"
    );
}

/// Tab from a drop-down the pointer opened puts it away and moves on from
/// it, as from one the ring opened: the ring went back to the window's
/// first stop.
#[test]
fn tab_from_a_drop_down_the_pointer_opened_moves_on_from_it() {
    use crate::llm::Provider;
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::LanguageModel,
    )));
    let _ = app.update(Message::Settings(crate::SettingsMsg::ProviderPicked(
        Provider::Anthropic,
    )));
    let mut driven = Driven::new(&app);
    let open = click(sim_of(&app), "Anthropic")
        .into_iter()
        .find(|m| matches!(m, Message::Picker(crate::app::pickers::PickerMsg::Open(_))))
        .expect("a click opens it");
    driven.deliver(&mut app, open);
    assert!(app.picker.is_some());
    let _ = driven.tab(&mut app, false);
    assert!(app.picker.is_none(), "Tab left it open");
    assert!(
        !app.status.starts_with("Provider"),
        "Tab stayed on it: {}",
        app.status
    );
    let _ = driven.tab(&mut app, true);
    assert_eq!(
        app.status, "Provider: Anthropic",
        "Tab did not move on from it"
    );
}

/// Ask's agent drop-down opens with Enter from the ring, as every other
/// one does: reached from its field, Enter did nothing there.
#[test]
fn asks_agent_drop_down_opens_with_enter() {
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let mut app = reader_app();
    app.acp_agents = vec![clew_core::acp::AgentConfig {
        name: "fake".into(),
        launch: clew_core::linerpc::Launch::default(),
        share_mcp: false,
    }];
    app.ask_view = crate::AskView::Compact;
    let mut driven = Driven::new(&app);
    driven.focus(&app, super::ask_input_id());
    let mut steps = 0;
    while !app.status.starts_with("Agent") {
        let _ = driven.tab(&mut app, true);
        steps += 1;
        assert!(steps < 40, "the ring never reached Agent: {}", app.status);
    }
    assert_eq!(app.status, "Agent: Clew");
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.picker.is_some(), "Enter did not open it");
}

/// A control built as a dialog is laid out (a `responsive`'s) is in the
/// dialog: the ring there reaches it.
#[test]
fn a_control_laid_out_in_a_dialog_is_the_dialogs() {
    use iced::widget::{button, responsive, text};
    let view = |ask: super::RingAsk| -> Element<'static, Message> {
        super::jump::begin(true);
        let dialog = responsive(|_| {
            let late = Message::Project(ProjectMsg::SetUpMissing);
            super::jump::mark(button(text("late")).on_press(late.clone()), late)
        });
        super::jump::root(
            super::jump::scope(
                dialog,
                super::ring::ScopeTag::Layer(super::heard::Layer::Overlay),
            ),
            Some(super::jump::Up::Ring(ask)),
            false,
            None,
            true,
            super::jump::OnTop {
                layer: super::heard::Layer::Overlay,
                scene: Some("setup".into()),
            },
        )
    };
    let mut renderer = renderer();
    super::jump::forget(None);
    let _ui = UserInterface::build(
        view(super::RingAsk::Start { forward: true }),
        Size::new(400.0, 300.0),
        Cache::default(),
        &mut renderer,
    );
    let (at, count, pressed) = super::jump::ring_placed(None).expect("the ring placed");
    assert_eq!((at, count), (Some(0), 1), "the dialog's one control");
    assert!(matches!(
        pressed,
        Some(Message::Project(ProjectMsg::SetUpMissing))
    ));
    super::jump::forget(None);
}

/// Skim near a file's end leaves the code in view: the file folded short,
/// the view was left where it was, past its end — nothing but the last
/// line on screen. The function at the top stays at the top.
#[test]
fn skim_keeps_the_code_in_view() {
    let mut app = reader_app();
    let source: String = (0..120)
        .map(|i| format!("fn f{i}() {{\n    let a = {i};\n    let b = a;\n}}\n"))
        .collect();
    let lines = crate::highlight::plain_lines(&source);
    let abs = app.active_viewer().unwrap().abs.clone();
    app.proj.panes[0] = Some(Viewer::new(
        abs.clone(),
        "src/lib.rs".into(),
        Some("rust"),
        Arc::new(source),
        lines,
    ));
    app.proj.symbol_index_by_file.insert(
        abs.clone(),
        Arc::new(
            (0..120)
                .map(|i| crate::index::SymbolEntry {
                    owner: None,
                    name: format!("f{i}"),
                    kind: "function".into(),
                    rel: "src/lib.rs".into(),
                    abs: abs.clone(),
                    line: i * 4 + 1,
                    is_test: false,
                    entry: None,
                })
                .collect(),
        ),
    );
    let line_h = app.line_height();
    // Reading the last functions: f110 at the top.
    let v = app.active_viewer_mut().unwrap();
    v.scroll_y = 440.0 * line_h;
    v.caret = Some((441, 0));
    let _ = app.update(Message::Editor(EditorMsg::SkimFile));
    let v = app.active_viewer().unwrap();
    let rows = v.content_rows();
    assert!(rows < 300, "skimmed: {rows} rows");
    assert!(
        v.scroll_y <= (rows - 1) as f32 * line_h,
        "past the end: {} with {rows} rows",
        v.scroll_y
    );
    let top = v.line_at_row((v.scroll_y / line_h) as usize);
    assert_eq!(top, 440, "f110 at the top still");
}

/// A control scrolled out of sight is scrolled to when the ring reaches
/// it; a picker and a tick are stops, pressed by Enter as by a click.
#[test]
fn the_ring_reaches_what_is_scrolled_away_and_the_pickers() {
    use crate::SettingsPage;
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        SettingsPage::Appearance,
    )));
    let mut window = Driven::new(&app);
    window.tab(&mut app, false);
    let (_, count, _) = ring_at(&app);
    let mut presses = Vec::new();
    for _ in 0..count {
        presses.push(format!("{:?}", ring_at(&app).2));
        window.tab(&mut app, false);
    }
    // Its press opens its list (whose rows set the language): pressed from
    // the ring it moved on to the next language.
    assert!(
        presses
            .iter()
            .any(|p| p.contains("Picker(Open(") && p.contains("SetLanguage")),
        "the display language's picker: {presses:#?}"
    );
    // A page longer than the window: its last stops are scrolled to.
    let mut app = reader_app();
    app.window_height = 520.0;
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        SettingsPage::Voice,
    )));
    let mut window = Driven::sized(&app, Size::new(1000.0, 520.0));
    window.tab(&mut app, false);
    let top = window
        .scrolled(&app, super::settings_scroll_id())
        .expect("the page");
    assert_eq!(top.y, 0.0);
    window.tab(&mut app, true);
    window.tab(&mut app, true);
    let low = window
        .scrolled(&app, super::settings_scroll_id())
        .expect("the page");
    assert!(low.y > 0.0, "scrolled to the page's last stops: {low:?}");
}

/// A file's row in the Files view's tree is counted as the tree lays its
/// rows out: each folder's row, its rows when open, then its files.
#[test]
fn a_files_row_is_where_the_tree_lays_it() {
    let tree = crate::fs_scan::DirNode {
        dirs: vec![(
            "a".into(),
            crate::fs_scan::DirNode {
                dirs: vec![(
                    "b".into(),
                    crate::fs_scan::DirNode {
                        dirs: vec![],
                        files: vec!["x.rs".into()],
                    },
                )],
                files: vec!["y.rs".into()],
            },
        )],
        files: vec!["z.rs".into()],
    };
    let open = |dirs: &[&str]| -> std::collections::HashSet<String> {
        dirs.iter().map(|d| d.to_string()).collect()
    };
    let at = |dirs: &[&str], rel: &str| super::tree_row_index(&tree, &open(dirs), rel);
    // a, (b closed), y.rs, z.rs
    assert_eq!(at(&["a"], "a/y.rs"), Some(2));
    assert_eq!(at(&["a"], "z.rs"), Some(3));
    assert_eq!(at(&["a"], "a/b/x.rs"), None, "behind a closed folder");
    // a, b, x.rs, y.rs, z.rs
    assert_eq!(at(&["a", "a/b"], "a/b/x.rs"), Some(2));
    assert_eq!(at(&["a", "a/b"], "z.rs"), Some(4));
    assert_eq!(at(&[], "z.rs"), Some(1));
}

/// The reading trail's row stands from the first file on, the file alone
/// until there is a way back: it came with the first jump, and moved the
/// code down a row.
#[test]
fn the_trail_row_does_not_move_the_code_when_the_trail_begins() {
    let mut app = reader_app();
    let abs = app.active_viewer().unwrap().abs.clone();
    assert!(app.proj.history.recent_path(2).is_empty());
    let before = super::sheet_header_height(&app);
    let mut sim = sim_of(&app);
    // Over the code as the title, and in the trail's row.
    assert!(
        text_at(&mut sim, |t| t == "lib.rs", 1).is_some(),
        "the file the trail starts at"
    );
    drop(sim);
    let loc = |line| crate::history::Loc {
        path: abs.clone(),
        line: Some(line),
    };
    app.proj.history.push(loc(1), Some("line_0".into()));
    app.proj.history.push(loc(40), Some("line_39".into()));
    assert_eq!(app.proj.history.recent_path(2).len(), 2, "a way back");
    assert_eq!(
        super::sheet_header_height(&app),
        before,
        "the trail's start moved the code"
    );
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "line_0"));
    assert!(shows(&mut sim, "line_39"));
}

/// L16: the margin's tabs fit over the margin in French at 1100 —
/// "Explications · Appels · Historique" ran past its edge, the last tab's
/// background cut there. Each tab is its glyph, named in its tooltip: the
/// one shown said its name beside its glyph too, and grew when picked.
#[test]
fn the_margin_tabs_are_glyphs_that_fit_over_the_margin() {
    let mut app = reader_app();
    app.show_right_panel = true;
    // At 1100 with the sidebar open, the margin is as narrow as it goes.
    app.window_width = 1100.0;
    app.show_left_sidebar = true;
    let room = super::panes::margin_w(&app) - 12.0 - 16.0;
    assert!(room <= 240.0 - 28.0 + 0.5, "the narrowest margin: {room}");
    // A Lean file's four tabs, the most there are, fit, with the margin's
    // toggle after them.
    let five = 5.0 * super::sheet::MARGIN_TAB_W + 4.0 * super::sheet::MARGIN_TAB_GAP;
    assert!(five <= room, "four tabs and the toggle: {five} of {room}");
    for lang in [crate::i18n::Lang::Fr, crate::i18n::Lang::En] {
        crate::i18n::with_lang(lang, || {
            for shown in [
                crate::MarginTab::Notes,
                crate::MarginTab::Calls,
                crate::MarginTab::History,
            ] {
                app.margin_tab = shown;
                let mut sim = iced_test::Simulator::with_size(
                    Default::default(),
                    Size::new(room, 60.0),
                    super::sheet::margin_tabs(&app),
                );
                for name in [
                    crate::tr!("Explanations"),
                    crate::tr!("Calls"),
                    crate::tr!("History"),
                ] {
                    assert!(
                        !shows(&mut sim, name),
                        "{lang:?}, {shown:?} shown: {name} as a word"
                    );
                }
            }
        });
    }
}

/// The margin hides and comes back by a button at its header's right end,
/// in the same place either way: it was hidden and shown only from the
/// View menu and the palette. Hidden, the file's tools still stand where
/// the View menu opens from.
#[test]
fn the_margin_hides_and_comes_back_by_one_button() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let toggles = |app: &App| {
        let at = super::sheet::margin_toggle_rect(app);
        let mut sim = sim_of(app);
        sim.point_at(Point::new(at.center_x(), at.center_y()));
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
            .iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::ToggleRightPanel)))
    };
    assert!(
        super::panes::right_panel(&app).is_some(),
        "the margin shows"
    );
    assert!(toggles(&app), "no way to hide the margin from its header");
    let _ = app.update(Message::Window(WindowMsg::ToggleRightPanel));
    assert!(
        super::panes::right_panel(&app).is_none(),
        "the margin hidden"
    );
    assert!(
        toggles(&app),
        "no way to bring the margin back where it was"
    );
    // The View menu's button where its menu opens from, the toggle beside it.
    let view = super::sheet::view_button_rect(&app).expect("the View button");
    let mut sim = sim_of(&app);
    sim.point_at(Point::new(view.center_x(), view.center_y()));
    let _ = sim.simulate(iced_test::simulator::click());
    assert!(
        sent_by(sim)
            .iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::ToggleViewMenu))),
        "the View button is not where its menu opens from"
    );
}

/// L19: an empty file says so in its pane — it opened blank, with no line
/// number, read as one still loading — and the margin offers no Explain or
/// Ask of a file with nothing in it.
#[test]
fn an_empty_file_says_so_and_offers_nothing_to_explain() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.active_viewer().unwrap().abs.clone();
    app.proj.explain.view = Some(crate::explain::Node::File(abs.clone()));
    if let Some(v) = app.proj.panes[0].as_mut() {
        v.symbols.clear();
    }
    // How many of `words` are on screen.
    let count = |app: &App, words: &str| {
        let mut sim = sim_of(app);
        let mut n = 0;
        while text_at(&mut sim, |t| t == words, n).is_some() {
            n += 1;
        }
        n
    };
    assert_eq!(count(&app, "This File Is Empty"), 0);
    // The file's card, with its Explain (the header's is its glyph).
    assert_eq!(count(&app, "file"), 1, "a file's card");
    assert_eq!(count(&app, "Explain"), 1);
    if let Some(v) = app.proj.panes[0].as_mut() {
        v.source = std::sync::Arc::new(String::new());
    }
    assert_eq!(count(&app, "This File Is Empty"), 1);
    assert_eq!(count(&app, "file"), 0, "no card");
    assert_eq!(count(&app, "Explain"), 0, "the card's gone");
}

/// L9: a file found no longer there is left out of the reading trail: it
/// stayed in it, and a press on it said only an error of the system's.
#[test]
fn the_trail_leaves_out_a_file_gone() {
    let mut app = reader_app();
    let abs = app.active_viewer().unwrap().abs.clone();
    let gone = abs.with_file_name("gone_away.rs");
    let at = |path: &std::path::Path, line| crate::history::Loc {
        path: path.to_path_buf(),
        line: Some(line),
    };
    app.proj.history.push(at(&gone, 1), None);
    app.proj.history.push(at(&abs, 40), Some("line_39".into()));
    assert!(shows(&mut sim_of(&app), "gone_away.rs"), "in the trail");
    assert!(shows(
        &mut sim_elem(super::sidebar::trail_tab(&app)),
        "gone_away.rs"
    ));
    app.proj.gone_files.insert(gone);
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, "gone_away.rs"), "left out");
    assert!(shows(&mut sim, "line_39"));
    // The sidebar's Reading trail leaves it out too.
    let mut tab = sim_elem(super::sidebar::trail_tab(&app));
    assert!(!shows(&mut tab, "gone_away.rs"), "left out of the tab");
}

/// A fork in the reading trail is folded from its own mark, named for what
/// it does to which stop, and once folded says how many stops it hides: a
/// folded fork said only that something was under it.
#[test]
fn a_folded_fork_says_how_many_stops_it_hides() {
    let mut app = reader_app();
    let abs = app.active_viewer().unwrap().abs.clone();
    let loc = |line| crate::history::Loc {
        path: abs.clone(),
        line: Some(line),
    };
    for (line, name) in [(1, "line_0"), (20, "Fork"), (30, "First"), (40, "Next")] {
        app.proj.history.push(loc(line), Some(name.into()));
    }
    app.proj.history.back();
    app.proj.history.back();
    app.proj.history.push(loc(50), Some("Other".into()));
    let folds = |app: &App| -> Vec<(String, Message)> {
        crate::ui::heard::gather_of(|| super::sidebar::trail_tab(app))
            .into_iter()
            .filter(|t| t.title.contains("its branches"))
            .map(|t| (t.title, t.message))
            .collect()
    };
    let open = folds(&app);
    assert_eq!(
        open.iter().map(|(t, _)| t.as_str()).collect::<Vec<_>>(),
        ["Hide its branches: Fork"]
    );
    assert!(!shows(&mut sim_elem(super::sidebar::trail_tab(&app)), "+3"));
    let _ = app.update(open[0].1.clone());
    assert_eq!(
        folds(&app)
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>(),
        ["Show its branches: Fork"]
    );
    let mut tab = sim_elem(super::sidebar::trail_tab(&app));
    // First, Next and Other: under it, on either branch.
    assert!(shows(&mut tab, "+3"));
    assert!(!shows(&mut tab, "Other"));
}

/// A stop named for what is on its line — a type gone to — keeps its name
/// while the caret is on that line: it read "lib.rs", where it read
/// "Point". Left, the crumb says where the caret is: the file.
#[test]
fn a_types_stop_keeps_its_name_while_the_caret_is_on_it() {
    let mut app = reader_app();
    let abs = app.active_viewer().unwrap().abs.clone();
    let loc = |line| crate::history::Loc {
        path: abs.clone(),
        line: Some(line),
    };
    app.proj.history.push(loc(1), Some("line_0".into()));
    app.proj.history.push(loc(40), Some("Point".into()));
    app.proj.panes[0].as_mut().unwrap().caret = Some((39, 0));
    assert!(shows(&mut sim_of(&app), "Point"));
    app.proj.panes[0].as_mut().unwrap().caret = Some((60, 0));
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, "Point"));
    assert!(text_at(&mut sim, |t| t == "lib.rs", 1).is_some());
}

/// A new walkthrough being made — a first tour, a change review — can be
/// stopped from its row, as one being made again can: its row had no
/// control at all.
#[test]
fn a_new_walkthrough_being_made_has_a_stop() {
    let mut app = reader_app();
    for (scope, library) in [("checkout", None), ("@diff changes", Some("@diff main"))] {
        app.proj.walk.library = library
            .map(|scope: &str| {
                vec![crate::walkthrough::Walkthrough {
                    about: None,
                    links: Vec::new(),
                    made: None,
                    title: "Review".into(),
                    scope: scope.into(),
                    steps: Vec::new(),
                }]
            })
            .unwrap_or_default();
        app.proj.walk.generating = Some(scope.into());
        app.proj.walk.pending = Some(1);
        let sent = click_right_of(
            || sim_elem(super::sidebar::walk_library(&app)),
            "Generating…",
            |m| matches!(m, Message::Walk(crate::WalkMsg::Cancel)),
        );
        assert!(!sent.is_empty(), "{scope}: no Stop");
    }
}

/// A path too long for its row is cut at its start — "…" and its last
/// folders — not run past the row's end, under the finder's scrollbar, and
/// clipped mid-letter at the panel's edge.
#[test]
fn a_long_path_in_the_finder_keeps_its_end_in_view() {
    let mut app = reader_app();
    let deep =
        "crates/clew-core/src/analysis/languages/typescript/resolution/module_graph/fixtures";
    let mut rels: Vec<String> = vec![format!("{deep}/tsconfig_paths.rs")];
    // Enough rows that the list scrolls.
    rels.extend((0..40).map(|i| format!("src/m{i}.rs")));
    let files: Vec<crate::fs_scan::FileEntry> = rels
        .iter()
        .map(|rel| crate::fs_scan::FileEntry {
            abs: PathBuf::from("/nonexistent/clew-ui-test").join(rel),
            rel: rel.clone(),
        })
        .collect();
    app.proj.project.as_mut().unwrap().files = Arc::new(files);
    app.proj.finder.open = true;
    app.proj.finder.mode = crate::finder::FinderMode::Files;
    app.proj.finder.results = (0..rels.len()).collect();
    let mut sim = sim_of(&app);
    let dir = text_at(&mut sim, |t| t.ends_with("module_graph/fixtures"), 0)
        .expect("the folder's end is shown");
    assert!(shows(&mut sim, "…/"), "cut at its start, at a folder");
    assert!(!shows(&mut sim, "crates/clew-core/src"), "and not whole");
    let name = text_at(&mut sim, |t| t == "tsconfig_paths.rs", 0).expect("its name");
    assert!(
        dir.x > name.x + name.width,
        "beside its name: {name:?} {dir:?}"
    );
    // Inside its row, clear of the scrollbar, which floats in the list's
    // padding at the panel's right.
    let panel_right = (WINDOW.width + super::chrome::FINDER_W) / 2.0;
    let scrollbar_left = panel_right - 1.0 - 6.0 - super::chrome::SCROLLBAR_W;
    assert!(
        dir.x + dir.width <= scrollbar_left,
        "{dir:?} runs under the scrollbar (from {scrollbar_left})"
    );
}

/// `elide_start` keeps what fits whole, cuts at a folder where it can, and
/// at a character where no folder's cut fits.
#[test]
fn eliding_keeps_the_end() {
    use super::steady::{elide_start, width_of};
    let f = crate::fonts::UI;
    let path = "alpha/beta/gamma/delta";
    let whole = width_of(path, 12.0, f);
    assert_eq!(elide_start(path, 12.0, f, whole + 1.0), path);
    let cut = elide_start(path, 12.0, f, width_of("…/gamma/delta", 12.0, f) + 1.0);
    assert_eq!(cut, "…/gamma/delta");
    let tight = elide_start(
        "averyveryverylongname",
        12.0,
        f,
        width_of("…name", 12.0, f) + 0.5,
    );
    assert_eq!(tight, "…name");
    assert_eq!(elide_start(path, 12.0, f, 1.0), "…");
}

/// A19: finder row `i` is the `i`th result, a stale one included (drawn,
/// inert) — the scroll-into-view places row `i` at `i * FINDER_ROW_H`, and a
/// skipped row put it, and the highlight, one row off for every row after.
#[test]
fn finder_rows_stay_aligned_with_their_results() {
    let mut app = reader_app();
    let files: Vec<crate::fs_scan::FileEntry> = ["alpha.rs", "beta.rs"]
        .iter()
        .map(|rel| crate::fs_scan::FileEntry {
            abs: PathBuf::from("/nonexistent/clew-ui-test").join(rel),
            rel: rel.to_string(),
        })
        .collect();
    app.proj.project.as_mut().unwrap().files = Arc::new(files);
    app.proj.finder.open = true;
    app.proj.finder.mode = crate::finder::FinderMode::Files;
    // The middle result names an entry a rescan removed.
    app.proj.finder.results = vec![0, 99, 1];
    app.proj.finder.selected = 2;
    let mut rows = Vec::new();
    super::finder_file_rows(&app, &mut rows);
    assert_eq!(rows.len(), 3, "a stale result was skipped");
    let mut sim = sim_of(&app);
    let first = text_at(&mut sim, |t| t == "alpha.rs", 0).expect("row 0");
    let third = text_at(&mut sim, |t| t == "beta.rs", 0).expect("row 2");
    assert_eq!(
        third.y - first.y,
        2.0 * super::FINDER_ROW_H,
        "row 2 is not where the reveal scrolls to"
    );
}

/// An overview not written yet says so as every empty page does — the
/// page under its header was blank — with no button under that: the icon
/// at the header's right writes it.
#[test]
fn an_overview_not_written_says_so() {
    let mut app = overview_app();
    app.proj.overview.content = None;
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "No Overview Yet"));
    assert!(
        !shows(&mut sim, "Generate overview"),
        "a second way to write it, under the header's"
    );
    drop(sim);
    // Being written: that.
    app.proj.overview.generating = true;
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Generating Overview…"));
    assert!(!shows(&mut sim, "No Overview Yet"));
}

/// The overview is its prose — the architecture has a page of its own —
/// and, once written, its sections in order: what it does, why it exists
/// (and where that was read), how it works (and its main flow). Its
/// walkthroughs are the Walkthroughs tab's, not repeated on the page.
#[test]
fn the_overview_says_its_sections_in_order() {
    let mut app = overview_app();
    app.proj.overview.content = None;
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, "What It Does"), "nothing written yet");
    assert!(!shows(&mut sim, "100%"), "no diagram on the overview");
    drop(sim);
    let step = |symbol: &str, file: &str| crate::walkthrough::Step {
        title: format!("{symbol} runs."),
        file: file.into(),
        symbol: Some(symbol.into()),
        line: Some(1),
        narration: String::new(),
        depth: 0,
        stop: None,
    };
    let main = crate::walkthrough::Walkthrough {
        title: "A request".into(),
        scope: crate::overview::MAIN_SCOPE.into(),
        steps: vec![
            step("serve", "app/main.rs"),
            step("route", "core/lib.rs"),
            step("fail", "core/lib.rs"),
        ],
        made: None,
        about: Some("One request, both ways it can be answered.".into()),
        links: vec![
            crate::walkthrough::Link {
                from: 0,
                to: 1,
                calls: true,
                when: None,
            },
            crate::walkthrough::Link {
                from: 0,
                to: 2,
                calls: false,
                when: Some("if no route".into()),
            },
        ],
    };
    app.proj.overview.content = Some(std::sync::Arc::new(crate::overview::Overview {
        what: "A thing.".into(),
        why: "To be simple.".into(),
        why_from: vec!["README.md".into()],
        how: "It routes.".into(),
        flow: vec!["serve".into(), "route".into()],
        walkthroughs: vec![main],
        ..Default::default()
    }));
    let mut sim = sim_of(&app);
    let mut y_of = |words: &str| {
        let w = words.to_string();
        text_at(&mut sim, move |t| t == w, 0)
            .unwrap_or_else(|| panic!("{words:?} is not on screen"))
            .y
    };
    let order: Vec<f32> = ["What It Does", "Why It Exists", "How It Works"]
        .iter()
        .map(|h| y_of(h))
        .collect();
    assert!(order.windows(2).all(|w| w[0] < w[1]), "in order: {order:?}");
    assert!(shows(&mut sim, "README.md"), "where the why was read");
    assert!(shows(&mut sim, "Main Flow"), "the main flow, named");
    assert!(shows(&mut sim, "route"), "its names");
    assert!(!shows(&mut sim, "Walkthroughs"), "no walkthroughs section");
    assert!(!shows(&mut sim, "A request"));
    assert!(!shows(&mut sim, "Walk through"));
}

/// The overview's lines run the page's width, as its header does, on the
/// page's left edge under its headings: in a wide window its main flow,
/// longer than a README's line, is one line.
#[test]
fn the_overviews_lines_run_the_pages_width() {
    let mut app = overview_app();
    let names = [
        "Server::try_serve",
        "Acceptor::accept",
        "Service::handle",
        "Router::detect",
        "Handler::handle",
        "Writer::write",
        "Response::into_hyper",
        "Response::finish",
        "Server::shutdown",
    ];
    app.proj.overview.content = Some(std::sync::Arc::new(crate::overview::Overview {
        what: "A thing.".into(),
        how: "It serves.".into(),
        flow: names.iter().map(|n| n.to_string()).collect(),
        ..Default::default()
    }));
    let size = Size::new(2400.0, 900.0);
    app.window_width = size.width;
    app.window_height = size.height;
    let mut sim = sim_sized(&app, size);
    let mut at = |words: &str| {
        let w = words.to_string();
        text_at(&mut sim, move |t| t == w, 0)
            .unwrap_or_else(|| panic!("{words:?} is not on screen"))
    };
    let heading = at("How It Works");
    let label = at("Main Flow");
    let first = at(names[0]);
    let last = at(names[names.len() - 1]);
    assert!(
        last.x + last.width > heading.x + super::document::MEASURE,
        "{last:?} held to a README's {} from {heading:?}",
        super::document::MEASURE
    );
    assert!(
        (last.y - first.y).abs() < 4.0,
        "one line: {first:?} {last:?}"
    );
    assert!(
        label.x - heading.x < 16.0,
        "under its heading, on the page's edge: {label:?} {heading:?}"
    );
}

/// The main flow says what it is, and each name the symbol index finds
/// defined in one place opens it there — found once the index is built,
/// if the overview was read before it; a name it does not find is not a
/// link.
#[test]
fn the_main_flow_opens_where_its_names_are_defined() {
    let mut app = overview_app();
    app.proj.overview.content = Some(std::sync::Arc::new(crate::overview::Overview {
        what: "A thing.".into(),
        how: "It serves.".into(),
        flow: vec!["Server::serve".into(), "route".into()],
        ..Default::default()
    }));
    let links = |app: &App| -> Vec<(String, Message)> {
        super::heard::gather_of(|| super::overview_home(app))
            .into_iter()
            .filter(|t| t.title == "Server::serve" || t.title == "route")
            .map(|t| (t.title, t.message))
            .collect()
    };
    app.sync_overview_flow();
    assert!(links(&app).is_empty(), "nothing indexed, nothing linked");

    let main = PathBuf::from("/nonexistent/clew-ui-test/app/main.rs");
    let symbol = |name: &str, owner: Option<&str>, line: usize| crate::index::SymbolEntry {
        owner: owner.map(str::to_string),
        name: name.into(),
        kind: "function".into(),
        rel: "app/main.rs".into(),
        abs: main.clone(),
        line,
        is_test: false,
        entry: None,
    };
    app.proj.symbol_index_by_file.insert(
        main.clone(),
        Arc::new(vec![symbol("serve", Some("Server"), 12)]),
    );
    app.proj.symbol_index_rev += 1;
    app.sync_overview_flow();
    let links = links(&app);
    assert!(
        matches!(
            links.as_slice(),
            [(name, Message::Editor(EditorMsg::OpenRel { rel, line: Some(12) }))]
                if name == "Server::serve" && rel == "app/main.rs"
        ),
        "{links:?}"
    );
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Main Flow"));
    assert!(
        shows(&mut sim, "route"),
        "a name not found, said all the same"
    );
}

/// A list in the overview's prose is set as a README's: each marker on its
/// item's first line, in the prose's own leading, the items a step apart;
/// a nested list's marker a ring.
#[test]
fn the_overviews_lists_are_set_as_a_readmes() {
    let mut app = overview_app();
    let _ = app.install_overview(crate::overview::Overview {
        what: "A thing.".into(),
        how: "It serves.\n\n- `Handler`: one trait.\n- `Depot`: a store.\n  - nested".into(),
        ..Default::default()
    });
    let mut sim = sim_of(&app);
    let dot = |sim: &mut Sim<'_>, nth| text_at(sim, |t| t == "•", nth).expect("a dot");
    let (first, second) = (dot(&mut sim, 0), dot(&mut sim, 1));
    let line = super::explain_view::answer_line_px();
    assert!(
        (first.height - line).abs() < 0.5,
        "the dot in the prose's leading, {line}: {first:?}"
    );
    assert!(
        (second.y - first.y - (line + super::document::LIST_SPACING)).abs() < 0.5,
        "a line and a step apart: {first:?} {second:?}"
    );
    let ring = text_at(&mut sim, |t| t == "◦", 0).expect("a nested list's ring");
    assert!(ring.x > second.x + 8.0, "nested, further in: {ring:?}");
}

/// The overview of a small project: `app` over `core`, each opening its
/// main file.
fn overview_app() -> App {
    use crate::architecture::{Architecture, Basis, Component, Link};
    let mut app = reader_app();
    app.proj.overview.showing = true;
    app.proj.overview.content = Some(std::sync::Arc::new(crate::overview::Overview {
        what: "A thing.".into(),
        ..Default::default()
    }));
    let component = |name: &str| Component {
        name: name.into(),
        rel: name.into(),
        kind: None,
        language: Some("rust"),
        files: 3,
        about: None,
        detail: None,
        parts: Vec::new(),
        more_parts: 0,
        entry: Some(format!("{name}/main.rs")),
        built_on: Vec::new(),
        members: 1,
    };
    app.proj.overview.architecture = Some(std::sync::Arc::new(Architecture {
        components: vec![component("app"), component("core")],
        links: vec![Link {
            from: 0,
            to: 1,
            imports: 2,
            ..Default::default()
        }],
        basis: Basis::Packages,
    }));
    app.proj.overview.arch_rev += 1;
    app
}

/// E2-12: the chrome geometry the tutorial's spotlight places its holes with
/// is checked against the DRAWN chrome — a click at each computed strip
/// tool's centre reaches that tool's own action, one at the chat field's
/// centre opens the conversation — not re-derived from the formula it is
/// computed by.
#[test]
fn the_chrome_geometry_matches_what_is_drawn() {
    use super::StripTool;
    /// Whether a message is the one a tool sends.
    type Sends = fn(&Message) -> bool;
    let mut app = reader_app();
    // A function in view, for Fake Run and Fake Debug to work out: with
    // none they are drawn off and press nothing.
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "line_0".into(),
        kind: "function".into(),
        line: 1,
        end_line: 1,
    }];
    let app = app;
    let expected: [(StripTool, Sends); 16] = [
        (StripTool::Overview, |m| {
            matches!(m, Message::Overview(crate::OverviewMsg::Show))
        }),
        (StripTool::Architecture, |m| {
            matches!(m, Message::Arch(crate::ArchMsg::Show))
        }),
        (StripTool::Stats, |m| {
            matches!(m, Message::Overview(crate::OverviewMsg::ShowStats))
        }),
        (StripTool::WeakSpots, |m| {
            matches!(m, Message::Weak(crate::WeakMsg::Show))
        }),
        (StripTool::Run, |m| {
            matches!(m, Message::Debug(DebugMsg::Choose { debug: false }))
        }),
        (StripTool::FakeRun, |m| {
            matches!(m, Message::Fake(crate::FakeMsg::AtCaret { debug: false }))
        }),
        (StripTool::Debug, |m| {
            matches!(m, Message::Debug(DebugMsg::Choose { debug: true }))
        }),
        (StripTool::FakeDebug, |m| {
            matches!(m, Message::Fake(crate::FakeMsg::AtCaret { debug: true }))
        }),
        (StripTool::RunMenu, |m| {
            matches!(m, Message::Window(WindowMsg::ToggleRunMenu))
        }),
        (StripTool::CallGraph, |m| {
            matches!(
                m,
                Message::Graph(GraphMsg::OpenOverlay(crate::Overlay::ProjectCalls))
            )
        }),
        (StripTool::ImportGraph, |m| {
            matches!(
                m,
                Message::Graph(GraphMsg::OpenOverlay(crate::Overlay::ProjectImports))
            )
        }),
        (StripTool::TypeMap, |m| {
            matches!(
                m,
                Message::Graph(GraphMsg::OpenOverlay(crate::Overlay::ProjectTypes))
            )
        }),
        (StripTool::ProjectMaps, |m| {
            matches!(
                m,
                Message::Graph(GraphMsg::OpenOverlay(crate::Overlay::ProjectMaps))
            )
        }),
        (StripTool::More, |m| {
            matches!(m, Message::Window(WindowMsg::ToggleToolsMenu))
        }),
        (StripTool::Ask, |m| {
            matches!(m, Message::Ask(AskMsg::Toggle))
        }),
        (StripTool::Settings, |m| {
            matches!(m, Message::Settings(crate::SettingsMsg::Open))
        }),
    ];
    let click_at = |at: Point| {
        let mut sim = sim_of(&app);
        sim.point_at(at);
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim).into_iter().collect::<Vec<_>>()
    };
    for (tool, is_expected) in expected {
        // The ⋯ is not on a strip tall enough for the menu's own tools,
        // nor the bug on one tall enough for the four ways to run.
        let Some(at) = super::strip_slot_center(&app, super::StripSlot::Tool(tool)) else {
            assert!(
                matches!(tool, StripTool::More | StripTool::RunMenu),
                "{tool:?} is not on the strip"
            );
            continue;
        };
        let sent = click_at(at);
        assert!(
            sent.iter().any(is_expected),
            "{tool:?}'s computed centre clicked {sent:?}"
        );
    }
    // The menu's tools laid on the strip: each where it is computed to be.
    if super::tools_on_strip(&app) {
        for row in super::TOOLS_MENU_ROWS {
            let at = super::strip_slot_center(&app, super::StripSlot::Row(row)).unwrap();
            let sent = click_at(at);
            let expected = match row {
                super::ToolsRow::Tutorial => {
                    matches!(
                        sent.as_slice(),
                        [Message::Tutorial(crate::TutorialMsg::Start)]
                    )
                }
                // The rest: something, and only one thing, is pressed.
                _ => sent.len() <= 1,
            };
            assert!(expected, "{row:?}'s computed centre clicked {sent:?}");
        }
    }
    let field = super::search_field_rect(&app);
    let sent = click_at(field.center());
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Nav(crate::NavMsg::FinderOpened(_)))),
        "the search field's computed centre clicked {sent:?}"
    );

    // Its tools on the strip, no ⋯ menu is drawn, whatever asked for it:
    // there is no ⋯ to hang it from.
    let mut app = reader_app();
    assert!(super::tools_on_strip(&app));
    app.show_tools_menu = true;
    assert!(
        !shows(&mut sim_of(&app), "Keyboard Shortcuts"),
        "a menu of what the strip shows"
    );
    // The ⋯ menu's rows, in a window too short for them on the strip: each
    // computed row rect holds that row's label.
    app.window_height = TOOLS_IN_MENU_H;
    assert!(!super::tools_on_strip(&app));
    for (row, label) in [
        (super::ToolsRow::ExplainAll, "Explain All"),
        (super::ToolsRow::SetUp, "Set Up Project"),
        (super::ToolsRow::Tutorial, "Tutorial"),
    ] {
        let rect = super::tools_menu_rows_rect(&app, row.index(), 1);
        let mut sim = sim_of(&app);
        let at = text_at(&mut sim, move |t| t == label, 0)
            .unwrap_or_else(|| panic!("{label} is not drawn"));
        assert!(
            rect.contains(at.center()),
            "{label} is drawn at {at:?}, outside its computed row {rect:?}"
        );
    }

    // The View menu: drawn where its spotlight says.
    let mut app = reader_app();
    app.show_view_menu = true;
    let rect = super::region_rect(&app, crate::app::tutorial::Anchor::ViewMenu).unwrap();
    let mut sim = sim_of(&app);
    for label in ["Outline summaries", "Minimap"] {
        let at = text_at(&mut sim, move |t| t == label, 0)
            .unwrap_or_else(|| panic!("{label} is not drawn"));
        assert!(
            rect.contains(at.center()),
            "{label} is drawn at {at:?}, outside the View menu's {rect:?}"
        );
    }
}

/// E2-9 / E2-12: the tutorial's spotlight frames what the view DRAWS — found
/// on screen — and never a panel the view has hidden: the right panel is not
/// drawn for a split, a narrow window, or no file, whatever
/// `show_right_panel` says. The sidebar's divider strip belongs to neither
/// it nor the reader; the margin's lies over the margin's edge, taking no
/// room of its own, so the margin starts where the reader ends.
#[test]
fn the_spotlight_frames_the_regions_the_view_draws() {
    use super::region_rect;
    use crate::app::tutorial::Anchor;
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.show_right_panel = true;
    // The file-summary banner: text the simulator can see in the reader (the
    // code view paints its own glyphs).
    app.show_file_banner = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.explain.cache.insert(
        crate::explain::Node::File(abs),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Spotlight heading. More here.".into(),
            prompt_hash: crate::incremental::content_hash(b"test"),
            detail: None,
            basis: None,
        },
    );
    // Nothing explained under the caret: the margin says how to get a note.
    app.proj.explain.view = None;
    let margin_hint = |t: &str| t.contains("Move The Cursor Into A Function");
    let mut sim = sim_of(&app);
    let hint = text_at(&mut sim, margin_hint, 0).expect("the margin is drawn");
    let margin = region_rect(&app, Anchor::RightTop).expect("a margin hole");
    assert!(
        margin.contains(hint.center()),
        "{hint:?} outside {margin:?}"
    );
    let code =
        text_at(&mut sim, |t| t.contains("Spotlight heading"), 0).expect("the document is drawn");
    let main = region_rect(&app, Anchor::Main).unwrap();
    assert!(main.contains(code.center()), "{code:?} outside {main:?}");
    let sidebar = region_rect(&app, Anchor::Sidebar).unwrap();
    // The divider lies over the sidebar's edge, as the design has it: the
    // sidebar and the reader meet.
    assert_eq!(
        main.x - (sidebar.x + sidebar.width),
        0.0,
        "the sidebar and the reader meet"
    );
    assert_eq!(margin.x - (main.x + main.width), 0.0);

    for (why, hide) in [
        (
            "a split",
            Box::new(|a: &mut App| a.proj.split = true) as Box<dyn Fn(&mut App)>,
        ),
        (
            "a narrow window",
            Box::new(|a: &mut App| a.window_width = 900.0),
        ),
        ("no file", Box::new(|a: &mut App| a.proj.panes[0] = None)),
        // A page over the panes hides the sheet's header, and with it the
        // View menu that shows and hides the margin: the margin stayed
        // beside the page, its notes of the file under it.
        (
            "the Overview",
            Box::new(|a: &mut App| a.proj.overview.showing = true),
        ),
        ("Stats", Box::new(|a: &mut App| a.proj.stats.showing = true)),
        (
            "the Glossary",
            Box::new(|a: &mut App| a.proj.glossary.showing = true),
        ),
    ] {
        let mut hidden = reader_app();
        hidden.show_right_panel = true;
        hidden.proj.explain.view = None;
        hide(&mut hidden);
        let mut sim = sim_of(&hidden);
        assert!(
            !shows(&mut sim, "Move The Cursor Into A Function"),
            "{why}: the view hides the panel"
        );
        assert!(
            region_rect(&hidden, Anchor::RightTop).is_none(),
            "{why}: the spotlight framed a panel that is not drawn"
        );
    }
}

/// While Explain All runs, the ⋯ menu's row says how far it has got, and the
/// menu is as wide as that takes, in every language: it was measured for
/// "Cancel explaining" alone, and the count ran past its edge.
#[test]
fn the_tools_menu_holds_the_explain_all_count() {
    use crate::i18n::{Lang, with_lang};
    let mut app = reader_app();
    open_tools_menu(&mut app);
    app.proj.explain.running = true;
    app.proj.explain.progress = Some((1200, 12040));
    for lang in Lang::ALL {
        with_lang(lang, || {
            let label = crate::tr!(
                "Cancel explaining ({done}/{total})",
                done = 1200,
                total = 12040
            );
            let row = super::tools_menu_rows_rect(&app, super::ToolsRow::ExplainAll.index(), 1);
            let mut sim = sim_of(&app);
            let wanted = label.clone();
            let at = text_at(&mut sim, move |t| t == wanted, 0)
                .unwrap_or_else(|| panic!("{label} is not drawn"));
            let end = at.x + super::sheet::text_width(&label, super::ts::BASE, crate::fonts::UI);
            assert!(
                end <= row.x + row.width,
                "{label} runs to {end}, past the menu's edge at {}",
                row.x + row.width
            );
        });
    }
}

/// What clew-core said, drawn outside the status line, is said in the
/// reader's language as the status line says it: the search tab's error,
/// an MCP server's failure on Settings → Integrations. Both were drawn as
/// clew-core wrote them, in English.
#[test]
fn back_end_words_beside_the_status_line_are_said_in_the_readers_language() {
    use crate::i18n::{Lang, with_lang};
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Search;
    app.proj.search.error = Some("Invalid pattern: unclosed group".into());
    with_lang(Lang::Fr, || {
        let said = crate::i18n::message("Invalid pattern: unclosed group");
        assert_ne!(said, "Invalid pattern: unclosed group");
        assert!(shows(&mut sim_of(&app), &said), "{said} is not drawn");
    });

    let mut app = reader_app();
    app.settings.open = true;
    app.settings.page = crate::SettingsPage::Integrations;
    app.settings.integrations.mcp = vec![clew_core::mcp::ServerConfig {
        name: "docs".into(),
        transport: clew_core::mcp::Transport::Http {
            url: "https://mcp.example/".into(),
            headers: Vec::new(),
        },
        enabled: true,
        approve: clew_core::mcp::Approve::Ask,
        allow: Vec::new(),
        timeout: std::time::Duration::from_secs(10),
    }];
    let failed = "The MCP server failed: it hung up";
    app.settings.integrations.statuses.insert(
        "docs".into(),
        clew_core::mcp::hub::Status::Failed(failed.into()),
    );
    with_lang(Lang::Fr, || {
        let said = crate::i18n::message(failed);
        assert_ne!(said, failed);
        assert!(shows(&mut sim_of(&app), &said), "{said} is not drawn");
    });
}

/// A peek that is all prepared Markdown — the language server's answer,
/// or the local peek of a documented name — is drawn: asked only of its
/// plain text, the summary and the diagnostic, every hover with a server
/// went unshown, the pointer resting on a call bringing up nothing.
#[test]
fn a_peek_of_prepared_markdown_is_drawn() {
    let mut app = reader_app();
    let (prepared, _) =
        app.prepare_segments("```python\ndef fine_for(due, returned)\n```\n\nThe fine owed.");
    assert!(!prepared.is_empty());
    app.proj.hover = Some(crate::HoverState {
        prepared,
        ..hover_at(10.0, 10.0)
    });
    assert!(
        matches!(
            super::active_overlay(&app),
            Some(super::ActiveOverlay::Hover(_))
        ),
        "the peek is the overlay drawn"
    );
    // Nothing at all to say: nothing drawn, rather than an empty box.
    app.proj.hover = Some(hover_at(10.0, 10.0));
    assert!(super::active_overlay(&app).is_none());
}

/// E2-6: Escape dismisses exactly the overlay that is drawn on top.
#[test]
fn escape_names_the_topmost_overlay() {
    let mut app = reader_app();
    assert!(super::escape_message(&app).is_none());

    app.proj.hover = Some(crate::HoverState {
        text: Some("fn line_1()".into()),
        prepared: Vec::new(),
        ..hover_at(10.0, 10.0)
    });
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Hover(HoverMsg::Pin(false)))
    ));

    app.proj.context_menu = Some(crate::ContextMenu {
        pane: 0,
        line: 1,
        col: 1,
        x: 20.0,
        y: 20.0,
        insight: None,
        served: true,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter: None,
    });
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Hover(HoverMsg::ContextMenuClosed))
    ));

    app.proj.finder.open = true;
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Nav(NavMsg::FinderClosed))
    ));

    open_tools_menu(&mut app);
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Window(WindowMsg::ToggleToolsMenu))
    ));

    app.settings.open = true;
    app.settings.page = crate::SettingsPage::Shortcuts;
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Settings(crate::SettingsMsg::Close))
    ));

    // Settings opened from the project's sheet is over it, and goes first.
    app.pending_consent = Some(PathBuf::from("/nonexistent/clew-ui-test"));
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Settings(crate::SettingsMsg::Close))
    ));
    app.settings.open = false;
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Project(ProjectMsg::ConsentDenied(root))) if root == std::path::Path::new("/nonexistent/clew-ui-test")
    ));
}

fn hover_at(x: f32, y: f32) -> crate::HoverState {
    crate::HoverState {
        line: 0,
        col: 0,
        x,
        y,
        text: None,
        prepared: Vec::new(),
        summary: None,
        diagnostic: None,
    }
}

/// E2-6, end to end through the key handler: each Escape closes one layer,
/// top first, and leaves the rest for the next press.
#[test]
fn escape_closes_overlays_one_at_a_time() {
    let mut app = reader_app();
    app.proj.context_menu = Some(crate::ContextMenu {
        pane: 0,
        line: 1,
        col: 1,
        x: 20.0,
        y: 20.0,
        insight: None,
        served: true,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter: None,
    });
    open_tools_menu(&mut app);
    let escape = || {
        Message::Editor(EditorMsg::KeyPressed(
            keyboard::Key::Named(keyboard::key::Named::Escape),
            keyboard::Modifiers::default(),
        ))
    };
    let _ = app.update(escape());
    assert!(!app.show_tools_menu, "the ⋯ menu is on top");
    assert!(
        app.proj.context_menu.is_some(),
        "one press closes one layer"
    );
    let _ = app.update(escape());
    assert!(app.proj.context_menu.is_none());
}

/// E2-6: moving the finder's selection scrolls its list just enough to keep
/// the selected row in view, against a real scrollable.
#[test]
fn finder_rows_are_revealed_with_minimal_scrolling() {
    let mut renderer = renderer();
    let rows = |n: usize| -> Element<'static, Message> {
        let list = iced::widget::Column::with_children(
            (0..n).map(|_| space().height(super::FINDER_ROW_H).into()),
        );
        container(
            scrollable(list)
                .id(super::finder_list_id())
                .height(iced::Length::Fixed(300.0)),
        )
        .into()
    };
    let offset_after = |cache: Cache, selected: usize, renderer: &mut iced::Renderer| {
        let mut ui = UserInterface::build(rows(100), WINDOW, cache, renderer);
        let top = selected as f32 * super::FINDER_ROW_H;
        let reveal =
            super::reveal_operation(super::finder_list_id(), top, top + super::FINDER_ROW_H);
        let _ = run_operation(&mut ui, renderer, reveal);
        let mut probe = ScrollProbe {
            target: super::finder_list_id(),
            found: None,
        };
        ui.operate(renderer, &mut probe);
        (probe.found.map(|t| t.y), ui.into_cache())
    };
    let (y, cache) = offset_after(Cache::default(), 50, &mut renderer);
    assert_eq!(y, Some(51.0 * super::FINDER_ROW_H - 300.0));
    // Already visible: nothing moves.
    let (y, cache) = offset_after(cache, 45, &mut renderer);
    assert_eq!(y, Some(51.0 * super::FINDER_ROW_H - 300.0));
    // Above the viewport: its top aligns.
    let (y, _) = offset_after(cache, 2, &mut renderer);
    assert_eq!(y, Some(2.0 * super::FINDER_ROW_H));
}

// ------------------------------------------------------------------------
// Wave-2 integration (W2-I): end-to-end view checks through iced_test's
// simulator — what is on screen, and which message a click on it sends.
// ------------------------------------------------------------------------

type Sim<'a> = iced_test::Simulator<'a, Message, iced::Theme, iced::Renderer>;

/// The whole window, at the app's test size.
/// A window short enough that the ⋯ menu's tools are in its menu, not laid
/// on the strip ([`super::tools_on_strip`]): there is a ⋯ to open it from.
const TOOLS_IN_MENU_H: f32 = 552.0;

/// `app`'s ⋯ menu open — in a window short enough to have one.
fn open_tools_menu(app: &mut App) {
    app.window_height = TOOLS_IN_MENU_H;
    assert!(!super::tools_on_strip(app));
    app.show_tools_menu = true;
}

fn sim_of(app: &App) -> Sim<'_> {
    // The renderer keeps a shader cache under `$XDG_CACHE_HOME`: in the
    // suite's own directory, never the developer's home.
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    iced_test::Simulator::with_size(Default::default(), WINDOW, super::view(app))
}

/// The whole window, at `size` (the app told it is that size too).
fn sim_sized(app: &App, size: Size) -> Sim<'_> {
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    iced_test::Simulator::with_size(Default::default(), size, super::view(app))
}

/// One element on its own (default simulator size).
fn sim_elem(elem: Element<'_, Message>) -> Sim<'_> {
    crate::app::tests::isolated_data_dir();
    iced_test::simulator(elem)
}

/// [`sim_elem`] tall enough for a whole Settings section: what a test
/// clicks is on screen however long the sections above it grow.
fn sim_tall(elem: Element<'_, Message>) -> Sim<'_> {
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    iced_test::Simulator::with_size(Default::default(), Size::new(1024.0, 3000.0), elem)
}

/// The visible bounds of the `nth` (0-based) text whose content satisfies
/// `pred`, if it is on screen.
fn text_at(sim: &mut Sim<'_>, pred: impl Fn(&str) -> bool + Send, nth: usize) -> Option<Rectangle> {
    use iced_test::selector::Candidate;
    let mut seen = 0usize;
    sim.find(move |c: Candidate<'_>| match c {
        Candidate::Text {
            content,
            visible_bounds,
            ..
        } if pred(content) => {
            if seen == nth {
                visible_bounds
            } else {
                seen += 1;
                None
            }
        }
        _ => None,
    })
    .ok()
}

/// Whether some text on screen contains `needle`.
fn shows(sim: &mut Sim<'_>, needle: &str) -> bool {
    let needle = needle.to_string();
    text_at(sim, move |t| t.contains(&needle), 0).is_some()
}

/// Click the icon button left of the `nth` text equal to `label` — a row's
/// chevron or remove mark, drawn as an icon, not text — stepping left
/// until a click sends what `wanted` looks for; what it sent. `view` draws
/// it afresh for each try.
fn click_left_of<'a>(
    view: impl Fn() -> Sim<'a>,
    label: &str,
    nth: usize,
    wanted: fn(&Message) -> bool,
) -> Vec<Message> {
    for dx in (1..=20).map(|i| i as f32 * 3.0) {
        let mut sim = view();
        let text = label.to_string();
        let bounds = text_at(&mut sim, move |t| t == text, nth)
            .unwrap_or_else(|| panic!("{label:?} (#{nth}) is not on screen"));
        sim.point_at(Point::new(bounds.x - dx, bounds.center_y()));
        let _ = sim.simulate(iced_test::simulator::click());
        let sent: Vec<Message> = sent_by(sim).into_iter().collect();
        if sent.iter().any(wanted) {
            return sent;
        }
    }
    Vec::new()
}

/// Click right of the text `label`, along its line, until a press sends a
/// `wanted` message: an icon button at the end of a title (a panel's ×)
/// has no text to click.
fn click_right_of<'a>(
    view: impl Fn() -> Sim<'a>,
    label: &str,
    wanted: fn(&Message) -> bool,
) -> Vec<Message> {
    let text = label.to_string();
    let start = {
        let mut sim = view();
        text_at(&mut sim, move |t| t == text, 0)
            .unwrap_or_else(|| panic!("{label:?} is not on screen"))
    };
    for dx in (1..=500).map(|i| i as f32 * 4.0) {
        let mut sim = view();
        sim.point_at(Point::new(start.x + start.width + dx, start.center_y()));
        let _ = sim.simulate(iced_test::simulator::click());
        let sent: Vec<Message> = sent_by(sim).into_iter().collect();
        if sent.iter().any(wanted) {
            return sent;
        }
    }
    Vec::new()
}

/// Click the `nth` text equal to `label` and return what the click sent.
fn click_nth(mut sim: Sim<'_>, label: &str, nth: usize) -> Vec<Message> {
    let wanted = label.to_string();
    let bounds = text_at(&mut sim, move |t| t == wanted, nth)
        .unwrap_or_else(|| panic!("{label:?} (#{nth}) is not on screen"));
    sim.point_at(bounds.center());
    let _ = sim.simulate(iced_test::simulator::click());
    sent_by(sim).into_iter().collect()
}

/// What `sim` sent, leaving out where its questions' answers were laid out
/// (`ui::placed`): the runtime's own bookkeeping, not a press's message.
fn sent_by(sim: Sim<'_>) -> Vec<Message> {
    sim.into_messages()
        .filter(|m| {
            !matches!(
                m,
                Message::Placed { .. } | Message::Window(WindowMsg::SoftwareRenderer(..))
            )
        })
        .collect()
}

fn click(sim: Sim<'_>, label: &str) -> Vec<Message> {
    click_nth(sim, label, 0)
}

/// I10: the tutorial walks every step on screen — each step's card shows its
/// counter and title, and its Next (Done on the last) sends the step that the
/// app then takes — until Done ends the tour.
#[test]
fn the_tutorial_walks_every_step_end_to_end() {
    let mut app = reader_app();
    let _ = app.update(Message::Tutorial(TutorialMsg::Begin));
    let total = crate::app::tutorial::steps(&app).len();
    assert!(total > 10, "the tour lost its steps: {total}");
    for i in 0..total {
        assert_eq!(app.tutorial, Some(i));
        let title = crate::app::tutorial::steps(&app)[i].title.clone();
        let mut sim = sim_of(&app);
        let counter = format!("{} of {total}", i + 1);
        assert!(sim.find(counter.as_str()).is_ok(), "no {counter:?}");
        assert!(
            sim.find(title.as_str()).is_ok(),
            "step {i}: {title:?} is not on screen"
        );
        let next = if i + 1 == total { "Done" } else { "Next" };
        let sent = click(sim, next);
        assert!(
            matches!(sent.as_slice(), [Message::Tutorial(TutorialMsg::Step(1))]),
            "step {i}: {next} sent {sent:?}"
        );
        for msg in sent {
            let _ = app.update(msg);
        }
    }
    assert_eq!(app.tutorial, None, "Done ends the tour");
}

/// A Rust file's context menu has its memory layout and its tests; a Lean
/// file's, Step Through Proof. Each sends its own message.
#[test]
fn the_context_menu_has_each_languages_own_rows() {
    let mut app = reader_app();
    app.proj.context_menu = Some(crate::ContextMenu {
        pane: 0,
        line: 3,
        col: 4,
        x: 200.0,
        y: 120.0,
        insight: crate::InsightKind::for_lang("rust"),
        served: true,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter: None,
    });
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Memory Layout"));
    assert!(shows(&mut sim, "Related Tests"));
    assert!(!shows(&mut sim, "Step Through Proof"));
    drop(sim);
    let sent = click(sim_of(&app), "Related Tests");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Hover(HoverMsg::InsightOf(crate::InsightKind::RelatedTests))
        )),
        "{sent:?}"
    );
    // The same file as Lean.
    let v = app.proj.panes[0].as_mut().unwrap();
    v.lang_key = Some("lean");
    app.proj.context_menu.as_mut().unwrap().insight = crate::InsightKind::for_lang("lean");
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Step Through Proof"));
    assert!(!shows(&mut sim, "Memory Layout"));
    drop(sim);
    let sent = click(sim_of(&app), "Step Through Proof");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Proof(crate::ProofMsg::FromMenu))),
        "{sent:?}"
    );
}

/// A page over the code has nothing under voice's pill floating at the
/// window's foot, scrolled to its end or not: while the pill shows, it ends
/// above it (the weak spots here; the statistics, the glossary, the
/// overview and a docs page alike). With room only after its last row, the
/// rows on their way there were under it — a file's language in the
/// statistics. With no pill, no room is kept.
#[test]
fn a_pages_last_row_scrolls_clear_of_the_ask_pill() {
    use clew_core::weakspots::{Reason, Spot};
    let mut app = reader_app();
    app.proj.weak.showing = true;
    app.proj.weak.files = 40;
    app.proj.weak.spots = Some(std::sync::Arc::new(
        (0..40)
            .map(|i| Spot {
                rel: format!("src/f{i:02}.rs"),
                name: format!("spot{i:02}"),
                line: 1,
                end_line: 90,
                score: 40 - i,
                reasons: vec![Reason::Long(87)],
            })
            .collect(),
    ));
    assert!(!super::askfloat::pill_over_page(&app), "no pill, no room");
    listening(&mut app);
    assert!(super::askfloat::pill_over_page(&app));
    let pill = Rectangle {
        x: 0.0,
        y: pill_top(),
        width: WINDOW.width,
        height: super::askfloat::PILL_H,
    };
    let mut sim = sim_of(&app);
    // At rest: what is shown of the page ends above the pill.
    let page = text_at(&mut sim, |t| t.starts_with("spot"), 0).expect("a row");
    let lowest = (0..40)
        .filter_map(|i| {
            let name = format!("spot{i:02}");
            text_at(&mut sim, move |t| t == name, 0)
        })
        .filter(|r| r.height > 1.0)
        .map(|r| r.y + r.height)
        .fold(page.y, f32::max);
    assert!(
        lowest <= pill.y,
        "a row at {lowest} under the pill at {pill:?}"
    );
    sim.point_at(Point::new(WINDOW.width / 2.0, WINDOW.height / 2.0));
    let _ = sim.simulate([Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels {
            x: 0.0,
            y: -20_000.0,
        },
    })]);
    let last = text_at(&mut sim, |t| t == "spot39", 0).expect("the last row");
    assert!(
        last.y + last.height <= pill.y,
        "{last:?} under the pill at {pill:?}"
    );
}

/// The weak spots page says what it is, then each spot: its name, where
/// it is, why it is listed; the row opens its code, Ask why asks.
#[test]
fn the_weak_spots_page_lists_each_spot_with_why() {
    use clew_core::weakspots::{Reason, Risk, Spot};
    let mut app = reader_app();
    app.proj.weak.showing = true;
    app.proj.weak.files = 12;
    app.proj.weak.spots = Some(std::sync::Arc::new(vec![
        Spot {
            rel: "src/load.rs".into(),
            name: "load".into(),
            line: 4,
            end_line: 90,
            score: 20,
            reasons: vec![
                Reason::Long(87),
                Reason::Deep(5),
                Reason::Risky(Risk::Unwrap, 3),
                Reason::Churn(24),
            ],
        },
        Spot {
            rel: "src/old.rs".into(),
            name: String::new(),
            line: 1,
            end_line: 1,
            score: 3,
            reasons: vec![Reason::Marked(1)],
        },
        Spot {
            rel: "src/Post.vue".into(),
            name: String::new(),
            line: 1,
            end_line: 1,
            score: 4,
            reasons: vec![
                Reason::Risky(Risk::RawHtml, 1),
                Reason::Risky(Risk::Unchecked, 1),
            ],
        },
    ]));
    let mut sim = sim_of(&app);
    for words in [
        "Weak Spots",
        "3 spots in 12 files checked",
        "load",
        "src/load.rs:4",
        "87 lines",
        "5 levels of nesting",
        "3 unwraps",
        "changed in 24 commits",
        "notes in the file",
        "1 TODO or FIXME",
        // The rest of a file that is more than notes is its code.
        "code outside any function",
        "writes raw HTML once",
        "1 check turned off",
    ] {
        assert!(shows(&mut sim, words), "{words} is not shown");
    }
    assert!(
        !shows(&mut sim, "A guide to read by"),
        "no paragraph saying what the page is"
    );
    drop(sim);
    // A list cut at the most the page shows says it is the worst of more,
    // not all there are.
    app.proj.weak.more = true;
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "The 3 weakest spots in 12 files checked"));
    assert!(!shows(&mut sim, "3 spots in 12 files checked"));
    drop(sim);
    app.proj.weak.more = false;
    let sent = click(sim_of(&app), "load");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Weak(crate::WeakMsg::Open(0)))),
        "{sent:?}"
    );
    let sent = click_nth(sim_of(&app), "Ask why", 1);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Weak(crate::WeakMsg::AskWhy(1)))),
        "{sent:?}"
    );
}

/// The proof panel shows the step's tactic among the steps, the goals
/// before and after it, what the tactic brought marked `+`, changed `~`,
/// and the goals it closed; at the end, that it is proved.
#[test]
fn the_proof_panel_marks_what_each_tactic_did() {
    use clew_core::leanproof::ProofStep;
    let mut app = reader_app();
    let step = |first: usize, text: &str| ProofStep {
        first,
        last: first,
        end: 0,
        text: text.into(),
    };
    app.proj.proof = Some(crate::app::proof::ProofWalk {
        abs: PathBuf::from("/nonexistent/clew-ui-test/Swap.lean"),
        name: "and_swap".into(),
        steps: vec![step(0, "by"), step(1, "intro h"), step(2, "exact h.symm")],
        goals: Some(vec![
            Some(vec![
                "n : Nat\nk : Nat\n⊢ n = 1 → 1 = n".into(),
                "⊢ True".into(),
            ]),
            Some(vec!["n : Nat\nk : Int\nh : n = 1\n⊢ 1 = n".into()]),
            Some(Vec::new()),
        ]),
        failed: None,
        at: 1,
        token: 1,
    });
    app.show_bottom = true;
    let mut sim = sim_of(&app);
    for words in [
        "Proof",
        "and_swap",
        "step 2 of 3",
        "intro h",
        "GOALS BEFORE",
        "GOALS AFTER",
        "+ h : n = 1",
        "~ k : Int",
        "  n : Nat",
        "1 goal closed",
    ] {
        assert!(shows(&mut sim, words), "{words} is not shown");
    }
    drop(sim);
    let sent = click(sim_of(&app), "exact h.symm");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Proof(crate::ProofMsg::Goto(2)))),
        "{sent:?}"
    );
    app.proj.proof.as_mut().unwrap().at = 2;
    assert!(shows(
        &mut sim_of(&app),
        "No goals left. The proof is complete."
    ));
}

/// The Your notes view's count stands on its section's line, at its other
/// end — it stood under the name, 4 to the left of it — and a row's circle
/// is centred on the name it belongs to: top-aligned beside the row's
/// column, it sat 3 below it.
#[test]
fn the_notes_count_and_circles_sit_on_their_lines() {
    let mut app = reader_app();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![clew_protocol::Symbol {
        name: "OutOfStock".into(),
        kind: "class".into(),
        line: 1,
        end_line: 4,
    }];
    let view = || sim_elem(super::sidebar::notes_tab(&app));
    let label = text_at(&mut view(), |t| t == "IN THIS FILE", 0).expect("the section");
    let count = text_at(&mut view(), |t| t == "0/1 understood", 0).expect("its count");
    assert!(
        (label.center_y() - count.center_y()).abs() < 1.0,
        "{label:?} / {count:?}"
    );
    assert!(count.x > label.x + label.width, "{label:?} / {count:?}");
    // The circle: left of the name, where a press marks it understood.
    let name = text_at(&mut view(), |t| t == "OutOfStock", 0).expect("the row");
    let toggles = |at: Point| {
        let mut sim = view();
        sim.point_at(at);
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
            .iter()
            .any(|m| matches!(m, Message::Reading(ReadingMsg::NoteToggleUnderstood { .. })))
    };
    let x = (4..80)
        .map(|dx| name.x - dx as f32)
        .find(|&x| toggles(Point::new(x, name.center_y())))
        .expect("no circle left of the name");
    let hit: Vec<f32> = (-16..=16)
        .map(|dy| name.center_y() + dy as f32)
        .filter(|&y| toggles(Point::new(x, y)))
        .collect();
    let (top, bottom) = (hit[0], hit[hit.len() - 1]);
    assert!(
        ((top + bottom) / 2.0 - name.center_y()).abs() <= 1.5,
        "circle {top}..{bottom}, name at {}",
        name.center_y()
    );
    // The section's name starts where the view's words do.
    assert!(
        (label.x - super::sidebar::SIDE_TEXT_X).abs() < 1.5,
        "{label:?}"
    );
}

/// A tree view heads its root once — "give_back loans.py:45" over its
/// callers, not again as their first row — pressed to go there, and its
/// rows are as tall as the Files view's, at the sidebar's line for boxes.
#[test]
fn a_tree_view_heads_its_root_once_with_rows_like_the_files() {
    let mut app = reader_app();
    let mut tree = crate::callgraph::CallTree::new(
        7,
        crate::callgraph::Direction::Incoming,
        "python",
        vec![call_item("give_back")],
    );
    tree.set_children(0, vec![call_item("main"), call_item("teardown")]);
    app.proj.call_graph = Some(tree);
    let view = || sim_elem(super::calls_tab(&app));
    assert!(text_at(&mut view(), |t| t == "give_back", 0).is_some());
    assert!(
        text_at(&mut view(), |t| t == "give_back", 1).is_none(),
        "the root said twice"
    );
    assert!(shows(&mut view(), "x.rs:1"), "where the root is");
    let sent = click(view(), "give_back");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Editor(EditorMsg::OpenAbs { abs, line: Some(1), .. })
                if abs.as_path() == std::path::Path::new("/p/x.rs")
        )),
        "{sent:?}"
    );
    let a = text_at(&mut view(), |t| t == "main", 0).expect("a caller");
    let b = text_at(&mut view(), |t| t == "teardown", 0).expect("another");
    let pitch = super::sidebar::TREE_ROW_H + super::sidebar::TREE_ROW_GAP;
    assert!(
        (b.center_y() - a.center_y() - pitch).abs() < 0.5,
        "rows {} apart",
        b.center_y() - a.center_y()
    );
    // A press on the band, right of the words, goes to the caller.
    let sent = click_right_of(view, "main", |m| {
        matches!(m, Message::Editor(EditorMsg::OpenAbs { .. }))
    });
    assert!(!sent.is_empty(), "the band is not pressed past its words");

    // The import tree heads its file once too.
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.import_tree = Some(crate::imports::ImportTree::new(
        &crate::imports::ImportGraph::default(),
        &root,
        root.join("src/lib.rs"),
        crate::imports::Dir::Imports,
    ));
    let mut tab = sim_elem(super::imports_tab(&app));
    assert!(text_at(&mut tab, |t| t == "lib.rs", 0).is_some());
    assert!(
        text_at(&mut tab, |t| t == "lib.rs", 1).is_none(),
        "the file said twice"
    );
}

/// A view chosen from ⋯ is named over it, with no × beside its name: "back
/// to the files" read as closing something, and is the views' switch's
/// to do, as it is for every other view.
#[test]
fn a_view_from_more_views_has_no_close_beside_its_name() {
    let mut app = reader_app();
    app.sidebar = crate::SidebarTab::Imports;
    let view = || sim_elem(super::sidebar::sidebar(&app));
    let title = text_at(&mut view(), |t| t == "Imports", 0).expect("the view's name");
    // Pressed anywhere along the name's line, nothing goes back to the files.
    let back = (0..(app.sidebar_width / 3.0) as usize)
        .map(|i| i as f32 * 3.0 + 1.0)
        .find(|&x| {
            let mut sim = view();
            sim.point_at(Point::new(x, title.center_y()));
            let _ = sim.simulate(iced_test::simulator::click());
            sent_by(sim).iter().any(|m| {
                matches!(
                    m,
                    Message::Window(WindowMsg::SidebarTabPicked(crate::SidebarTab::Files))
                )
            })
        });
    assert_eq!(back, None, "a × beside the view's name");
}

/// The sidebar's views start their fields at its line for boxes, under
/// the views' switch, as the Files view's filter does — Search, Find by
/// meaning and the reading guide's stood 8 in, 2 wider than the switch —
/// and the Reading trail's name at its line for words.
#[test]
fn the_sidebar_views_start_on_its_lines() {
    let app = reader_app();
    let first_field_x = |elem: Element<'_, Message>| {
        let mut sim = sim_elem(elem);
        sim.find(|c: iced_test::selector::Candidate<'_>| match c {
            iced_test::selector::Candidate::TextInput { bounds, .. } => Some(bounds.x),
            _ => None,
        })
        .expect("a field")
    };
    // Each field is a well at the line for boxes, as the Files filter's
    // is, its words set in from it by the well's own padding: the same in
    // every view.
    let search = first_field_x(super::sidebar::search_tab(&app));
    let meaning = first_field_x(super::semantic_tab(&app));
    assert!(
        (search - meaning).abs() < 0.5,
        "search's at {search}, meaning's at {meaning}"
    );
    assert!(
        search > super::sidebar::SIDE_PAD && search < super::sidebar::SIDE_PAD + 16.0,
        "search's words at {search}, in a well at the line"
    );
}

/// A run's tab holds its ×: pressed just past the ×, it is still the tab —
/// the × stood outside it, as though it were the next control along — and
/// the × follows the name with no empty slot between them, where an ended
/// run's mark of how it was doing had been. Resting on the ×, only its own
/// tooltip shows, not the tab's over it.
#[test]
fn a_run_tab_holds_its_close_button() {
    use crate::app::state::RunTab;
    let mut app = reader_app();
    app.show_bottom = true;
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Terminated,
        exit_code: Some(0),
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: PathBuf::from("/p/main.py"),
        args: Vec::new(),
        cwd: PathBuf::from("/p"),
        addr: None,
        takes_input: false,
    });
    app.debug.tab = 1;
    app.run_shown = Some(RunTab::Real(1));
    let name = text_at(&mut sim_of(&app), |t| t == "Debug main.py", 0).expect("the tab");
    // What a press sends, point by point along the tab's line past its
    // name: S shows the tab, C closes it, - is nothing.
    let along: String = (0..40)
        .map(|i| {
            let at = Point::new(name.x + name.width + 0.5 + i as f32, name.center_y());
            let mut sim = sim_of(&app);
            sim.point_at(at);
            let _ = sim.simulate(iced_test::simulator::click());
            let sent = sent_by(sim);
            if sent
                .iter()
                .any(|m| matches!(m, Message::Debug(DebugMsg::CloseTab(RunTab::Real(1)))))
            {
                'C'
            } else if sent
                .iter()
                .any(|m| matches!(m, Message::Debug(DebugMsg::ShowTab(RunTab::Real(1)))))
            {
                'S'
            } else {
                '-'
            }
        })
        .collect();
    let first = along.find('C').unwrap_or_else(|| panic!("no ×: {along}"));
    let last = along.rfind('C').expect("found");
    assert!(first <= 8, "a gap before the ×: {along}");
    assert!(
        along[last + 1..].starts_with('S'),
        "the × outside the tab: {along}"
    );
    // Rested on: the ×'s name alone.
    let on_close = Point::new(
        name.x + name.width + 0.5 + (first + last) as f32 / 2.0,
        name.center_y(),
    );
    super::tip::warm_now();
    let mut sim = sim_of(&app);
    sim.point_at(on_close);
    let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
        position: on_close,
    })]);
    assert!(text_at(&mut sim, |t| t == "Close Debug main.py", 0).is_some());
    assert!(
        text_at(&mut sim, |t| t == "Debug main.py (ended)", 0).is_none(),
        "the tab's tooltip over the ×'s"
    );
    // On its name, the tab's.
    let on_name = name.center();
    super::tip::warm_now();
    let mut sim = sim_of(&app);
    sim.point_at(on_name);
    let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
        position: on_name,
    })]);
    assert!(text_at(&mut sim, |t| t == "Debug main.py (ended)", 0).is_some());
}

/// The panel under the code is shown and put away from the status bar's
/// right end, where it stays as the panel comes and goes, saying which it
/// will do where the pointer rests: the panel came back only by running
/// something again. The strip has no such tool. With no folder open it is
/// there, faded, and says why; the panel up all the same, it puts it away,
/// and the four ways to run in the empty panel are faded as on the strip.
#[test]
fn the_status_bar_shows_and_hides_the_panel_under_the_code() {
    use crate::ui::StripTool;
    let mut app = reader_app();
    app.show_bottom = false;
    let rect = |app: &App| super::statusbar::panel_toggle_rect(app);
    let at = rect(&app).center();
    assert!(
        at.y > WINDOW.height - super::STATUSBAR_H,
        "in the status bar"
    );
    // The bar's last word, after what it says of the file: under the
    // panel's own ×, clear of the tool strip's column.
    let built =
        text_at(&mut sim_of(&app), |t| t.starts_with("Built for"), 0).expect("the platform picker");
    assert!(at.x > built.x + built.width, "after it: {at:?} {built:?}");
    let strip = super::strip_tool_center(&app, StripTool::Settings).x;
    assert!(
        at.x < strip - super::ICON_BTN,
        "clear of the strip's column"
    );
    app.show_bottom = true;
    let close = Point::new(
        at.x,
        WINDOW.height - super::STATUSBAR_H - app.bottom_shown_height()
            + 2.0
            + super::chrome::CLOSE_SIDE / 2.0,
    );
    assert!(
        press_at(&app, close)
            .iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::CollapseBottom))),
        "the panel's × is over it"
    );
    app.show_bottom = false;
    // What the bubble over it says, the pointer resting on it.
    let says = |app: &App, said: &str| {
        super::tip::warm_now();
        let mut sim = sim_of(app);
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        shows(&mut sim, said)
    };
    assert!(says(&app, "Show the bottom panel"));
    let sent = press_at(&app, at);
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Window(WindowMsg::ShowDebugPanel)]
        ),
        "{sent:?}"
    );
    for message in sent {
        let _ = app.update(message);
    }
    assert!(app.show_bottom);
    assert!(shows(&mut sim_of(&app), "Nothing Is Running"));
    assert_eq!(rect(&app).center(), at, "where it was pressed");
    assert!(says(&app, "Hide the bottom panel"));
    let sent = press_at(&app, at);
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Window(WindowMsg::CollapseBottom)]
        ),
        "{sent:?}"
    );
    for message in sent {
        let _ = app.update(message);
    }
    assert!(!app.show_bottom);
    assert!(!shows(&mut sim_of(&app), "Nothing Is Running"));
    // What the bar says before it does not move it.
    app.proj.panes[0].as_mut().unwrap().caret = Some((120, 7));
    assert_eq!(rect(&app).center(), at);
    assert!(
        press_at(&app, at)
            .iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::ShowDebugPanel))),
        "still under the pointer"
    );

    // No folder open: nothing to run, nothing run to read.
    let mut none = blank_app();
    none.window_width = WINDOW.width;
    none.window_height = WINDOW.height;
    assert!(!super::statusbar::panel_toggle_able(&none));
    assert!(press_at(&none, at).is_empty(), "pressed with no folder");
    assert!(says(&none, "Open a folder first"));
    // The panel up all the same: it can be put away.
    none.show_bottom = true;
    assert!(super::statusbar::panel_toggle_able(&none));
    assert!(
        press_at(&none, at)
            .iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::CollapseBottom)))
    );
    assert!(!super::strip_tool_able(&none, StripTool::Run));
    assert!(shows(&mut sim_of(&none), "Nothing Is Running"));
    // The ways to run are there and do nothing; each says why.
    for way in ["Run", "Fake Run", "Debug", "Fake Debug"] {
        assert!(click(sim_of(&none), way).is_empty(), "{way} pressed");
        let mut sim = sim_of(&none);
        let on = text_at(&mut sim, |t| t == way, 0).expect(way).center();
        super::tip::warm_now();
        let mut sim = sim_of(&none);
        sim.point_at(on);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: on,
        })]);
        assert!(shows(&mut sim, "Open a folder first"), "{way} says why");
    }
    // A folder open and nothing a fake run could run: its two ways faded,
    // Run and Debug ready.
    app.show_bottom = true;
    assert!(click(sim_of(&app), "Fake Run").is_empty());
    assert!(click(sim_of(&app), "Fake Debug").is_empty());
    assert!(
        click(sim_of(&app), "Run")
            .iter()
            .any(|m| matches!(m, Message::Debug(DebugMsg::Run)))
    );
    // With a function under the cursor, all four are.
    let viewer = app.proj.panes[0].as_mut().unwrap();
    viewer.symbols = vec![crate::outline::Symbol {
        name: "line_3".into(),
        kind: "function".into(),
        line: 4,
        end_line: 4,
    }];
    viewer.caret = Some((3, 2));
    for tool in [
        StripTool::Run,
        StripTool::FakeRun,
        StripTool::Debug,
        StripTool::FakeDebug,
    ] {
        assert!(super::strip_tool_able(&app, tool), "{tool:?}");
    }
    assert!(
        click(sim_of(&app), "Fake Run")
            .iter()
            .any(|m| matches!(m, Message::Fake(crate::FakeMsg::AtCaret { debug: false })))
    );
}

/// The bottom panel has a tab for each run, named by what it runs — the
/// second of two Debugs of one program numbered — each pressed to show it
/// and closed by its ×; with none, it offers the four ways to run.
#[test]
fn the_panel_has_a_tab_for_each_run() {
    use crate::app::state::RunTab;
    let mut app = reader_app();
    app.show_bottom = true;
    assert!(shows(&mut sim_of(&app), "Nothing Is Running"));
    let sent = click(sim_of(&app), "Debug");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Debug(DebugMsg::Start))),
        "{sent:?}"
    );
    let session = |status| crate::DebugSession {
        client: None,
        status,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: PathBuf::from("/p/main.py"),
        args: Vec::new(),
        cwd: PathBuf::from("/p"),
        addr: None,
        takes_input: false,
    };
    app.debug.session = Some(session(crate::DebugStatus::Running));
    app.debug.tab = 1;
    app.park_debug();
    app.debug.session = Some(session(crate::DebugStatus::Stopped));
    app.debug.tab = 2;
    app.run_shown = Some(RunTab::Real(2));
    let mut sim = sim_of(&app);
    assert!(
        shows(&mut sim, "Debug main.py (2)"),
        "two Debugs of one program, each said with its kind"
    );
    drop(sim);
    let sent = click(sim_of(&app), "Debug main.py");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Debug(DebugMsg::ShowTab(RunTab::Real(1))))),
        "{sent:?}"
    );
    let (targets, _) = super::heard::gather_all(&app);
    for (shown, tab) in [("Close Debug main.py", 1), ("Close Debug main.py (2)", 2)] {
        assert!(
            targets.iter().any(|t| t.shown == shown
                && matches!(t.message, Message::Debug(DebugMsg::CloseTab(RunTab::Real(id))) if id == tab)),
            "{shown}: {:?}",
            targets.iter().map(|t| &t.shown).collect::<Vec<_>>()
        );
    }
    // Shown, a tab's run is the one on screen.
    for m in sent {
        let _ = app.update(m);
    }
    assert_eq!(app.debug.tab, 1);
    assert_eq!(
        app.debug.session.as_ref().unwrap().status,
        crate::DebugStatus::Running
    );
}

/// L19: behind the first-open sheet, the Files view says the folder is
/// being opened — "No folder open / Open a folder to start reading" said
/// the opposite of the sheet's "Open teashop".
#[test]
fn behind_the_first_open_sheet_the_files_view_says_it_is_opening() {
    let mut app = blank_app();
    let mut sim = sim_elem(super::sidebar::files_tab(&app));
    assert!(shows(&mut sim, "No Folder Open"));
    drop(sim);
    app.pending_consent = Some(std::path::PathBuf::from("/somewhere/teashop"));
    let mut sim = sim_elem(super::sidebar::files_tab(&app));
    assert!(shows(&mut sim, "Opening teashop…"));
    assert!(!shows(&mut sim, "No Folder Open"));
}

/// L15: a hover peek near the code's foot opens above the point, not over
/// the panel under the code — "class Decimal(…)" sat over its Continue and
/// Walk this run.
#[test]
fn a_hover_peek_stays_off_the_panel_under_the_code() {
    let mut app = reader_app();
    app.show_bottom = true;
    let panel_top = app.window_height - super::STATUSBAR_H - app.bottom_shown_height();
    let doc = "class Decimal(value='0', context=None)\n".repeat(6);
    app.proj.hover = Some(crate::HoverState {
        text: Some(doc),
        prepared: Vec::new(),
        ..hover_at(300.0, panel_top - 30.0)
    });
    let mut sim = sim_of(&app);
    let peek = text_at(&mut sim, |t| t.starts_with("class Decimal"), 0).expect("the peek");
    assert!(
        peek.y + peek.height <= panel_top,
        "over the panel at {panel_top}: {peek:?}"
    );
    assert!(peek.y < panel_top - 30.0, "above the point");
    drop(sim);
    // With no panel, it opens below the point as it did.
    app.show_bottom = false;
    let mut sim = sim_of(&app);
    let peek = text_at(&mut sim, |t| t.starts_with("class Decimal"), 0).expect("the peek");
    assert!(peek.y > panel_top - 30.0, "below the point: {peek:?}");
}

/// M4/M5: resting on a gutter line says what is there — a breakpoint's
/// condition, why a hollow one won't stop, a bookmark's note — which the
/// dot and the bar never said; not before the pointer has rested, not
/// once the code has scrolled under it, not under a menu.
#[test]
fn a_gutter_line_rested_on_says_its_breakpoint_and_bookmark() {
    let mut app = reader_app();
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let bps = app.debug.breakpoints.entry(abs).or_default();
    bps.insert(
        3,
        crate::Bp {
            condition: Some("count > 3".into()),
            ..Default::default()
        },
    );
    bps.insert(
        7,
        crate::Bp {
            verified: Some(false),
            ..Default::default()
        },
    );
    app.proj.bookmarks.push(crate::Bookmark {
        rel: "src/lib.rs".into(),
        line: 3,
        preview: String::new(),
        note: Some("where the total starts".into()),
    });
    let rest_on = |app: &mut App, line: usize, shown: bool| {
        app.proj.gutter_tip = Some(crate::app::state::GutterTip {
            pane: 0,
            line,
            x: 30.0,
            y: 120.0,
            scroll: (0.0, 0.0),
            generation: 1,
            shown,
        });
    };
    rest_on(&mut app, 2, true);
    let mut sim = sim_of(&app);
    let said = text_at(&mut sim, |t| t.contains("count > 3"), 0).expect("the condition");
    assert!(shows(&mut sim, "where the total starts"), "the note too");
    assert!(said.y > 120.0, "below the pointer: {said:?}");
    drop(sim);
    rest_on(&mut app, 6, true);
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "won't stop here"), "the hollow dot said");
    drop(sim);
    // Not yet rested; a line with nothing on it; scrolled since; a menu.
    rest_on(&mut app, 2, false);
    assert!(!shows(&mut sim_of(&app), "count > 3"));
    rest_on(&mut app, 4, true);
    assert!(!shows(&mut sim_of(&app), "Breakpoint"));
    rest_on(&mut app, 2, true);
    app.proj.panes[0].as_mut().unwrap().scroll_y = 40.0;
    assert!(!shows(&mut sim_of(&app), "count > 3"));
    app.proj.panes[0].as_mut().unwrap().scroll_y = 0.0;
    app.show_app_menu = true;
    assert!(!shows(&mut sim_of(&app), "count > 3"));
}

/// L5: the code menu shows Toggle Breakpoint's key, F9, on its row, as it
/// shows Toggle Bookmark's.
#[test]
fn the_code_menu_shows_the_breakpoints_key() {
    let mut app = reader_app();
    app.proj.context_menu = Some(crate::ContextMenu {
        pane: 0,
        line: 1,
        col: 1,
        x: 20.0,
        y: 20.0,
        insight: None,
        served: true,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter: None,
    });
    let mut sim = sim_of(&app);
    let row = text_at(&mut sim, |t| t == "Toggle Breakpoint", 0).expect("the row");
    let key = text_at(&mut sim, |t| t == "F9", 0).expect("its key");
    assert!((key.center_y() - row.center_y()).abs() < 2.0, "on its row");
    assert!(key.x > row.x + row.width, "after its words");
}

/// A Lean file's code menu, and its `main`'s ▶ menu, offer no breakpoint:
/// Lean runs no debugger. Its ▶ runs the program, and only runs it.
#[test]
fn a_lean_files_menus_offer_no_breakpoint() {
    let mut app = reader_app();
    app.proj.panes[0].as_mut().unwrap().lang_key = Some("lean");
    let menu = |gutter| crate::ContextMenu {
        pane: 0,
        line: 1,
        col: 1,
        x: 20.0,
        y: 20.0,
        insight: None,
        served: true,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter,
    };
    app.proj.context_menu = Some(menu(None));
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Toggle Bookmark"));
    assert!(!shows(&mut sim, "Toggle Breakpoint"));
    assert!(!shows(&mut sim, "Conditional Breakpoint…"));
    drop(sim);
    app.proj.context_menu = Some(menu(Some(crate::GutterRun {
        main: Some("Main.lean".into()),
        debug: false,
    })));
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Run Main.lean"));
    assert!(!shows(&mut sim, "Debug Main.lean"));
    assert!(!shows(&mut sim, "Add Breakpoint"));
    drop(sim);
    // Picked, the menu goes as the run starts.
    let sent = click(sim_of(&app), "Run Main.lean");
    for m in sent {
        let _ = app.update(m);
    }
    assert!(app.proj.context_menu.is_none());
    // F9 there says why nothing is set.
    let abs = app.proj.panes[0]
        .as_ref()
        .unwrap()
        .abs
        .with_extension("lean");
    let _ = app.update(Message::Debug(crate::DebugMsg::BreakpointToggle {
        path: abs.clone(),
        line: 2,
    }));
    assert!(!app.debug.breakpoints.contains_key(&abs));
    assert!(
        app.status.contains("Lean has no debugger"),
        "{}",
        app.status
    );
}

/// L11: the walkthrough player's ‹ and › do nothing at the ends — at
/// "1/1" both stayed lit — and its × puts the tour away.
#[test]
fn the_walkthrough_player_stops_at_its_ends_and_closes() {
    let mut app = reader_app();
    let step = |n: usize| crate::walkthrough::Step {
        title: format!("step {n}"),
        file: "src/lib.rs".into(),
        symbol: None,
        line: Some(n),
        narration: format!("narration {n}"),
        depth: 0,
        stop: None,
    };
    let tour = |n: usize| crate::walkthrough::Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: "tour".into(),
        scope: "t".into(),
        steps: (1..=n).map(step).collect(),
    };
    // Its ‹, › and × are drawn icons named by their tips: what it offers is
    // read off the controls it draws (one at an end offers nothing).
    let offers = |app: &App, n: usize| {
        let tour = tour(n);
        let (targets, _) = crate::ui::heard::gather_all_of(|| {
            super::sidebar::walk_narration(app, &tour, 320.0, 240.0)
        });
        targets.into_iter().map(|t| t.message).collect::<Vec<_>>()
    };
    let stepped = |m: &Message, by: i32| matches!(m, Message::Walk(WalkMsg::Step(d)) if *d == by);
    app.proj.walk.step = 0;
    assert!(!offers(&app, 1).iter().any(|m| stepped(m, -1)));
    assert!(!offers(&app, 1).iter().any(|m| stepped(m, 1)));
    assert!(offers(&app, 2).iter().any(|m| stepped(m, 1)));
    app.proj.walk.step = 1;
    assert!(offers(&app, 2).iter().any(|m| stepped(m, -1)));
    assert!(!offers(&app, 2).iter().any(|m| stepped(m, 1)));
    assert!(
        offers(&app, 1)
            .iter()
            .any(|m| matches!(m, Message::Walk(WalkMsg::Back))),
        "the × puts the tour away"
    );
}

/// L12: with no condition typed, the dialog's button says what it does —
/// "Set" silently made a plain breakpoint.
#[test]
fn an_empty_condition_says_it_sets_a_plain_breakpoint() {
    let app = reader_app();
    let at = |draft: &str| {
        let edit = (
            std::path::PathBuf::from("/p/pricing.py"),
            27usize,
            draft.to_string(),
        );
        let mut sim = sim_elem(super::dialogs::bp_condition_modal(&app, &edit));
        (
            shows(&mut sim, "Set without condition"),
            text_at(&mut sim, |t| t == "Set", 0).is_some(),
        )
    };
    assert_eq!(at(""), (true, false));
    assert_eq!(at("  "), (true, false));
    assert_eq!(at("i == 3"), (false, true));
}

/// Fake Run and Fake Debug, faded while the cursor is in nothing they
/// could run, are named only where the pointer rests: the sentence on
/// where to put the cursor is gone. With no file open they say what the
/// tools beside them say.
#[test]
fn a_faded_fake_run_is_named_only_where_the_pointer_rests() {
    use crate::ui::StripTool;
    let mut app = reader_app();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "line_3".into(),
        kind: "function".into(),
        line: 4,
        end_line: 4,
    }];
    let cursor = |of: &str| format!("Put the cursor in a function, class or struct to {of} it");
    // What the bubble over a tool of the strip says: its name, and
    // whether each of `said` is in it.
    let hovered = |app: &App, tool: StripTool, name: &str, said: [&str; 2]| {
        let at = super::strip_tool_center(app, tool);
        super::tip::warm_now();
        let mut sim = sim_of(app);
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        (
            shows(&mut sim, name),
            said.map(|said| shows(&mut sim, said)),
        )
    };
    let run = cursor("fake-run");
    let debug = cursor("fake-debug");
    assert!(super::strip_tool_able(&app, StripTool::FakeRun));
    // M18: the cursor off any function — faded, where it looked ready.
    app.proj.panes[0].as_mut().unwrap().caret = Some((9, 0));
    for (tool, name, cursor) in [
        (StripTool::FakeRun, "Fake Run", &run),
        (StripTool::FakeDebug, "Fake Debug", &debug),
    ] {
        assert!(!super::strip_tool_able(&app, tool));
        assert_eq!(super::strip_tool_why(&app, tool), None);
        assert_eq!(
            hovered(&app, tool, name, [cursor, "Open a file first"]),
            (true, [false, false]),
            "the cursor off a function: named only"
        );
    }
    app.proj.panes[0].as_mut().unwrap().caret = Some((3, 2));
    assert!(super::strip_tool_able(&app, StripTool::FakeRun), "in one");
    for pane in app.proj.panes.iter_mut() {
        *pane = None;
    }
    assert!(app.active_viewer().is_none(), "precondition");
    assert_eq!(
        hovered(
            &app,
            StripTool::FakeRun,
            "Fake Run",
            [&run, "Open a file first"]
        ),
        (true, [false, true]),
        "no file open: as a menu's rows that need one say"
    );
    let blank = blank_app();
    for tool in [StripTool::FakeRun, StripTool::FakeDebug, StripTool::Run] {
        assert_eq!(
            super::strip_tool_why(&blank, tool),
            Some("Open a folder first"),
            "no folder open: as the tools beside it"
        );
    }
}

/// M4: the code menu says "Edit Condition…" on a line whose breakpoint has
/// a condition — named as a new one, it hid where a condition is read and
/// changed — and the condition dialog takes the breakpoint away, where it
/// offered only to set one.
#[test]
fn a_breakpoints_condition_dialog_edits_and_removes_it() {
    let mut app = reader_app();
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let menu = |app: &mut App| {
        app.proj.context_menu = Some(crate::ContextMenu {
            pane: 0,
            line: 2,
            col: 0,
            x: 40.0,
            y: 40.0,
            insight: None,
            served: true,
            by_pointer: true,
            line_top: None,
            test: None,
            gutter: None,
        });
    };
    menu(&mut app);
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Conditional Breakpoint…"));
        assert!(!shows(&mut sim, "Edit Condition…"));
    }
    let _ = app.update(Message::Debug(DebugMsg::ConditionalBreakpointFromMenu));
    assert!(
        !shows(&mut sim_of(&app), "Remove breakpoint"),
        "no breakpoint there to remove"
    );
    let _ = app.update(Message::Debug(DebugMsg::BpConditionInput("i == 3".into())));
    let _ = app.update(Message::Debug(DebugMsg::BpConditionSet));
    assert!(
        app.debug
            .breakpoints
            .get(&abs)
            .and_then(|m| m.get(&3))
            .is_some_and(|bp| bp.condition.as_deref() == Some("i == 3"))
    );
    menu(&mut app);
    assert!(shows(&mut sim_of(&app), "Edit Condition…"));
    let _ = app.update(Message::Debug(DebugMsg::ConditionalBreakpointFromMenu));
    // At the left of its foot, apart from Cancel and Set.
    let mut sim = sim_of(&app);
    let remove = text_at(&mut sim, |t| t == "Remove breakpoint", 0).expect("its Remove");
    let cancel = text_at(&mut sim, |t| t == "Cancel", 0).expect("Cancel");
    assert!(remove.x + remove.width < cancel.x, "left of Cancel");
    assert!(
        (remove.center().y - cancel.center().y).abs() < 2.0,
        "on its row"
    );
    drop(sim);
    let sent = click(sim_of(&app), "Remove breakpoint");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Debug(DebugMsg::BpConditionRemove))),
        "{sent:?}"
    );
    for m in sent {
        let _ = app.update(m);
    }
    assert!(app.proj.bp_cond_edit.is_none(), "the dialog stayed");
    assert!(
        app.debug
            .breakpoints
            .get(&abs)
            .is_none_or(|m| !m.contains_key(&3)),
        "the breakpoint stayed"
    );
}

/// M8: with no folder open, the ☰ menu's rows that read a project are
/// drawn off and press nothing, as the strip's tools are — "Start
/// Debugging" looked ready, and pressed, did nothing; and what works on
/// the file in view waits for one.
#[test]
fn the_app_menu_draws_off_what_needs_a_project_or_a_file() {
    use crate::keymap::Action;
    // The menu whole: in a window tall enough for every row of it, however
    // many it comes to hold.
    let mut app = blank_app();
    app.window_height = 3000.0;
    assert!(app.proj.project.is_none(), "precondition");
    for action in [
        Action::StartDebug,
        Action::Run,
        Action::CallGraph,
        Action::ExplainAll,
    ] {
        assert!(!super::menu_action_able(&app, action), "{action:?}");
    }
    for action in [Action::FindInFile, Action::FakeRun, Action::ToggleBookmark] {
        assert!(!super::menu_action_able(&app, action), "{action:?}");
    }
    for action in [Action::ZoomIn, Action::CommandPalette, Action::Tutorial] {
        assert!(super::menu_action_able(&app, action), "{action:?}");
    }
    let sent = click(sim_tall(super::app_menu(&app)), "Debug");
    assert!(sent.is_empty(), "{sent:?}");
    // M3: the strip's (and the ⋯ menu's) Explain All with it — it stood
    // lit, and pressed, did nothing.
    assert!(
        super::tools_row(&app, super::ToolsRow::ExplainAll)
            .2
            .is_none()
    );
    // R16-4: Back and Forward as the top bar's arrows: nowhere to go.
    assert!(!super::menu_action_able(&app, Action::GoBack));
    assert!(!super::menu_action_able(&app, Action::GoForward));
    assert_eq!(super::menu_action_why(&app, Action::GoBack), None);
    // A greyed row says why where the pointer rests, as the strip does.
    assert_eq!(
        super::menu_action_why(&app, Action::StartDebug),
        Some("Open a folder first")
    );
    let rested_on = |menu: Element<'_, Message>, row: &str, why: &str| {
        super::tip::warm_now();
        let mut sim = sim_tall(menu);
        let at = text_at(&mut sim, |t| t == row, 0)
            .expect("the row")
            .center();
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        shows(&mut sim, why)
    };
    assert!(rested_on(
        super::app_menu(&app),
        "Debug",
        "Open a folder first"
    ));
    let mut app = reader_app();
    app.window_height = 3000.0;
    for action in [
        Action::StartDebug,
        Action::FindInFile,
        Action::ToggleBookmark,
    ] {
        assert!(super::menu_action_able(&app, action), "{action:?}");
        assert_eq!(super::menu_action_why(&app, action), None);
    }
    // The cursor off any function: Fake Run greyed in both menus, and
    // named only, as on the strip.
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "line_3".into(),
        kind: "function".into(),
        line: 4,
        end_line: 4,
    }];
    app.proj.panes[0].as_mut().unwrap().caret = Some((9, 0));
    let why = "Put the cursor in a function, class or struct to fake-run it";
    for action in [Action::FakeRun, Action::FakeDebug] {
        assert!(!super::menu_action_able(&app, action), "{action:?}");
        assert_eq!(super::menu_action_why(&app, action), None);
    }
    assert!(!rested_on(super::app_menu(&app), "Fake Run", why));
    assert!(!rested_on(super::run_menu(&app), "Fake Run", why));
    // No file open: what the rows that need one say.
    for pane in app.proj.panes.iter_mut() {
        *pane = None;
    }
    assert_eq!(
        super::menu_action_why(&app, Action::FakeRun),
        super::menu_action_why(&app, Action::FindInFile)
    );
    assert_eq!(
        super::menu_action_why(&app, Action::FakeRun),
        Some("Open a file first")
    );
}

/// In a window too short for the four ways to run, they fold into the bug,
/// whose Run menu opens beside the strip, level with it: Run and Debug,
/// then Fake Run and Fake Debug, each named as the menu bar names it, with
/// its keys. A row sends its run, and picked, the menu goes; the bug is
/// lit while it is open.
#[test]
fn in_a_short_window_the_bug_opens_a_menu_of_the_four_runs() {
    use crate::keymap::Action;
    use crate::ui::StripTool;
    // Too short for the four on the strip, tall enough for their menu to
    // hang from the bug.
    let short = Size {
        width: 1280.0,
        height: 580.0,
    };
    let mut app = reader_app();
    // A function in view, for the fake runs to work out.
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "line_0".into(),
        kind: "function".into(),
        line: 1,
        end_line: 1,
    }];
    app.window_height = short.height;
    assert!(!super::runs_on_strip(&app));
    let (.., open) = super::strip_tool(&app, StripTool::RunMenu);
    assert!(matches!(open, Message::Window(WindowMsg::ToggleRunMenu)));
    let _ = app.update(open);
    assert!(app.show_run_menu);
    let bug = super::strip_tool_center(&app, StripTool::RunMenu);
    assert_eq!(
        super::toolbar::run_menu_top(&app),
        bug.y - super::ICON_BTN / 2.0,
        "level with the bug"
    );
    let mut sim = sim_sized(&app, short);
    for (label, action) in [
        ("Run", Action::Run),
        ("Debug", Action::StartDebug),
        ("Fake Run", Action::FakeRun),
        ("Fake Debug", Action::FakeDebug),
    ] {
        let wanted = label.to_string();
        let row = text_at(&mut sim, move |t| t == wanted, 0)
            .unwrap_or_else(|| panic!("{label} is not in the menu"));
        assert!(row.x < bug.x, "{label} is beside the strip, left of it");
        let keys = app.keymap.chord(action).caps();
        let chord = text_at(&mut sim, move |t| t == keys, 0)
            .unwrap_or_else(|| panic!("{label}'s keys are not shown"));
        assert!(
            (chord.center().y - row.center().y).abs() < 2.0,
            "{label}'s keys are on its row"
        );
    }
    drop(sim);
    let sent = click(sim_sized(&app, short), "Run");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Debug(DebugMsg::Choose { debug: false }))),
        "{sent:?}"
    );
    for m in sent {
        let _ = app.update(m);
    }
    assert!(!app.show_run_menu, "picked, it goes");
    let _ = app.update(Message::Window(WindowMsg::ToggleRunMenu));
    let sent = click(sim_sized(&app, short), "Fake Debug");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Fake(crate::FakeMsg::AtCaret { debug: true }))),
        "{sent:?}"
    );

    // The window made taller with the menu open: the four are buttons
    // again, and no menu hangs from a bug that is not there.
    assert!(app.show_run_menu);
    app.window_height = WINDOW.height;
    assert!(super::runs_on_strip(&app));
    assert!(
        !matches!(
            super::active_overlay(&app),
            Some(super::ActiveOverlay::RunMenu)
        ),
        "no menu hangs from a bug that is not there"
    );
}

/// In a window of the usual size, Run, Fake Run, Debug and Fake Debug are
/// buttons of their own on the strip, each beside its twin, and there is no
/// bug to open their menu from: its message opens nothing. Fake Run and
/// Fake Debug work out code in view: with no file open they are drawn off
/// and press nothing, as Run and Debug are with no project.
#[test]
fn the_four_ways_to_run_are_buttons_on_the_strip() {
    use crate::ui::StripTool;
    let mut app = reader_app();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "line_0".into(),
        kind: "function".into(),
        line: 1,
        end_line: 1,
    }];
    assert!(super::runs_on_strip(&app));
    assert!(super::strip_slot_center(&app, super::StripSlot::Tool(StripTool::RunMenu)).is_none());
    let _ = app.update(Message::Window(WindowMsg::ToggleRunMenu));
    assert!(!app.show_run_menu, "no bug, no menu");
    for tool in super::RUN_TOOLS {
        assert!(super::strip_tool_able(&app, tool), "{tool:?}");
    }
    let sent = {
        let mut sim = sim_of(&app);
        sim.point_at(super::strip_tool_center(&app, StripTool::FakeRun));
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
    };
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Fake(crate::FakeMsg::AtCaret { debug: false }))),
        "{sent:?}"
    );

    // No file open: the model has nothing to work out.
    app.proj.panes = Default::default();
    assert!(app.active_viewer().is_none());
    assert!(!super::strip_tool_able(&app, StripTool::FakeRun));
    assert!(!super::strip_tool_able(&app, StripTool::FakeDebug));
    assert!(super::strip_tool_able(&app, StripTool::Run));
    let sent = {
        let mut sim = sim_of(&app);
        sim.point_at(super::strip_tool_center(&app, StripTool::FakeDebug));
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
    };
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, Message::Fake(crate::FakeMsg::AtCaret { .. }))),
        "{sent:?}"
    );
}

/// Every tool on the strip — and every row of the ⋯ menu, laid on the strip
/// where there is room, and of the Run menu — has a shortcut, and its tip
/// says it: Overview, Stats and the menu's Glossary, Set Up Project and
/// Tutorial had none. The ⋯ and the bug, menus, are the ones without. No
/// two share a chord, and none is one the menu bar keeps.
#[test]
fn every_tool_on_the_strip_has_a_shortcut() {
    use crate::ui::StripTool;
    let app = reader_app();
    for tool in super::STRIP_TOP
        .into_iter()
        .chain(super::toolbar::STRIP_FOOT)
        .filter(|t| !matches!(t, StripTool::More | StripTool::RunMenu))
    {
        let (_, label, keys, _) = super::strip_tool(&app, tool);
        assert!(keys.is_some(), "{label} has no shortcut");
    }
    for row in super::toolbar::RUN_MENU_ROWS {
        let action = super::toolbar::run_row_action(row);
        assert!(
            !app.keymap.chord(action).caps().is_empty(),
            "{row:?} has no chord"
        );
    }
    for row in super::TOOLS_MENU_ROWS {
        let action = super::tools_row_action(row);
        assert!(
            !app.keymap.chord(action).caps().is_empty(),
            "{row:?} has no chord"
        );
    }
    let all = crate::keymap::Action::ALL;
    for (i, a) in all.iter().enumerate() {
        let chord = app.keymap.chord(*a);
        for b in &all[i + 1..] {
            assert!(
                app.keymap.chord(*b) != chord,
                "{a:?} and {b:?} share a chord"
            );
        }
        assert!(
            !crate::keymap::MENU_RESERVED
                .iter()
                .any(|(c, _)| *c == chord),
            "{a:?} takes a chord the menu bar keeps"
        );
    }
}

/// The tour goes over the strip once, from its top down — the overview,
/// the glossary, the graphs, running, Ask at its foot — and
/// the sidebar in at most two runs: it pointed at the strip, went to the
/// sidebar and the code, and came back to the strip, and again.
#[test]
fn the_tour_goes_down_the_strip_once_and_round_the_window_in_order() {
    use crate::app::tutorial::{Anchor, steps};
    use crate::ui::StripTool;
    let mut app = reader_app();
    let _ = app.update(Message::Tutorial(TutorialMsg::Begin));
    let all = steps(&app);
    let pos = |t: StripTool| {
        super::STRIP_TOP
            .iter()
            .position(|x| *x == t)
            .unwrap_or_else(|| panic!("{t:?} on the strip"))
    };
    let on_strip: Vec<(usize, usize)> = all
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            let at = match s.anchor {
                Anchor::Strip(t) => pos(t),
                Anchor::RunTools => pos(StripTool::Run),
                Anchor::AskCorner => super::STRIP_TOP.len(),
                _ => return None,
            };
            Some((i, at))
        })
        .collect();
    let titles = |is: &[(usize, usize)]| -> Vec<String> {
        is.iter().map(|(i, _)| all[*i].title.clone()).collect()
    };
    assert!(on_strip.len() >= 5, "{:?}", titles(&on_strip));
    let first = on_strip[0].0;
    assert!(
        on_strip
            .iter()
            .enumerate()
            .all(|(k, (i, _))| *i == first + k),
        "away from the strip and back: {:?}",
        titles(&on_strip)
    );
    assert!(
        on_strip.windows(2).all(|w| w[0].1 <= w[1].1),
        "up the strip again: {:?}",
        titles(&on_strip)
    );
    let sidebar_runs = all
        .windows(2)
        .filter(|w| w[0].anchor != Anchor::Sidebar && w[1].anchor == Anchor::Sidebar)
        .count();
    assert!(sidebar_runs <= 2, "the sidebar {sidebar_runs} times over");
}

/// Every tool on the strip for reading a project has its one tutorial
/// step, and none has two; and no text field holds the keyboard while the
/// tour shows its tab — the SEARCH box did, and took the → and Enter that
/// step the tour.
#[test]
fn the_tutorial_points_at_each_tool_and_leaves_no_field_holding_its_keys() {
    use crate::app::tutorial::{Anchor, steps};
    use crate::ui::StripTool;
    let mut app = reader_app();
    let _ = app.update(Message::Tutorial(TutorialMsg::Begin));
    let all = steps(&app);
    for tool in super::STRIP_TOP
        .into_iter()
        .chain(super::toolbar::STRIP_FOOT)
    {
        let on: Vec<&str> = all
            .iter()
            .filter(|s| s.anchor == Anchor::Strip(tool))
            .map(|s| s.title.as_str())
            .collect();
        let reads = matches!(
            tool,
            StripTool::Overview
                | StripTool::Glossary
                | StripTool::ProjectMaps
                | StripTool::CallGraph
                | StripTool::TypeMap
                | StripTool::ImportGraph
        );
        assert_eq!(on.len(), usize::from(reads), "{tool:?}: {on:?}");
    }
    // The four ways to run have one step, over the four of them.
    assert_eq!(
        all.iter().filter(|s| s.anchor == Anchor::RunTools).count(),
        1
    );
    let at = |title: &str| all.iter().position(|s| s.title == title).unwrap();
    assert!(all[at("Types and their kinds")].anchor == Anchor::Strip(StripTool::TypeMap));
    assert!(all.iter().any(|s| s.anchor == Anchor::AskCorner));
    assert!(all.iter().any(|s| s.anchor == Anchor::FileTools));
    assert!(all.iter().any(|s| s.anchor == Anchor::ViewMenu));
    let search = at("Search the project");

    // The search box holds the keys as the step before is left.
    app.sidebar = crate::SidebarTab::Search;
    let mut renderer = renderer();
    let mut ui = UserInterface::build(super::view(&app), WINDOW, Cache::default(), &mut renderer);
    let _ = run_operation(
        &mut ui,
        &renderer,
        iced::advanced::widget::operation::focusable::focus::<()>(super::search_input_id()),
    );
    assert_eq!(
        run_operation(&mut ui, &renderer, find_focused()),
        Some(super::search_input_id())
    );
    let cache = ui.into_cache();
    app.tutorial = Some(search - 1);
    let task = app.update(Message::Tutorial(TutorialMsg::Step(1)));
    assert_eq!(
        app.sidebar,
        crate::SidebarTab::Search,
        "the step shows the tab"
    );
    let mut ui = UserInterface::build(super::view(&app), WINDOW, cache, &mut renderer);
    for mut op in widget_ops(task) {
        loop {
            ui.operate(&renderer, &mut black_box(&mut *op));
            match op.finish() {
                Outcome::Chain(next) => op = next,
                _ => break,
            }
        }
    }
    assert_eq!(run_operation(&mut ui, &renderer, find_focused()), None);
}

/// The reading panels start from the top for each thing they show — the
/// node explained, the docs item, the tour's step, the sidebar's tab —
/// not where the last was scrolled to: each is drawn fresh for it
/// (`ui::fresh`), one key per thing shown.
#[test]
fn reading_panels_are_drawn_fresh_for_what_they_show() {
    use super::fresh::keys_in;
    // The docs page, by its item.
    let page = |line| crate::DocPage {
        rel: "src/lib.rs".into(),
        entries: vec![crate::DocEntryView {
            name: "a".into(),
            kind: "fn".into(),
            signature: String::new(),
            line,
            depth: 0,
            doc_items: Vec::new(),
        }],
    };
    assert_ne!(
        keys_in(&super::docs_page(&page(1))),
        keys_in(&super::docs_page(&page(9)))
    );
    assert_eq!(
        keys_in(&super::docs_page(&page(1))),
        keys_in(&super::docs_page(&page(1)))
    );
    // The sidebar, by its tab.
    let mut app = reader_app();
    let tab = |app: &mut App, tab| {
        app.sidebar = tab;
        keys_in(&super::sidebar::sidebar(app))
    };
    let marks = tab(&mut app, crate::SidebarTab::Marks);
    assert_ne!(marks, tab(&mut app, crate::SidebarTab::Notes));
    assert_eq!(marks, tab(&mut app, crate::SidebarTab::Marks));
    // The explain panel, by its node.
    let explained = |app: &mut App, name: &str| {
        app.proj.explain.view = Some(clew_core::explain::Node::Function {
            file: "src/lib.rs".into(),
            name: name.into(),
            ordinal: 0,
        });
        keys_in(&super::explain_content(app))
    };
    let a = explained(&mut app, "line_1");
    assert_ne!(a, explained(&mut app, "line_2"));
    assert_eq!(a, explained(&mut app, "line_1"));
    // The tour's narration, by its step.
    let step = |n: usize| crate::walkthrough::Step {
        title: format!("step {n}"),
        file: "src/lib.rs".into(),
        symbol: None,
        line: Some(n),
        narration: format!("narration {n}"),
        depth: 0,
        stop: None,
    };
    let tour = crate::walkthrough::Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: "tour".into(),
        scope: String::new(),
        steps: vec![step(1), step(2)],
    };
    let at = |app: &mut App, n| {
        app.proj.walk.step = n;
        keys_in(&super::sidebar::walk_narration(app, &tour, 320.0, 240.0))
    };
    let first = at(&mut app, 0);
    assert_ne!(first, at(&mut app, 1));
    assert_eq!(first, at(&mut app, 0));
}

/// The find bar takes every press over it — on its count, its padding, the
/// gaps between its controls — none reaching the code drawn under it.
#[test]
fn a_press_on_the_find_bar_does_not_reach_the_code_under_it() {
    let mut app = reader_app();
    // Lines running under the bar, at the pane's top right.
    let source: String = (0..400)
        .map(|i| {
            format!(
                "fn line_{i}() {{ let value = {i}; }} // {}\n",
                "x".repeat(200)
            )
        })
        .collect();
    let lines = crate::highlight::plain_lines(&source);
    app.proj.panes[0] = Some(Viewer::new(
        PathBuf::from("/nonexistent/clew-ui-test/src/lib.rs"),
        "src/lib.rs".into(),
        Some("rust"),
        Arc::new(source),
        lines,
    ));
    app.proj.find.open = true;
    app.proj.find.query = "line_1".into();
    let _ = app.update(Message::Noop);
    assert!(!app.proj.find.matches.is_empty(), "precondition");
    let mut sim = sim_of(&app);
    let count = text_at(&mut sim, |t| t.contains('/'), 0).expect("its count is shown");
    // On the count, and on the panel's edge beside the input.
    for at in [count.center(), Point::new(count.x - 3.0, count.center_y())] {
        let mut sim = sim_of(&app);
        sim.point_at(at);
        let _ = sim.simulate(iced_test::simulator::click());
        let sent = sent_by(sim);
        assert!(
            !sent
                .iter()
                .any(|m| matches!(m, Message::Editor(EditorMsg::SelectStart { .. }))),
            "{at:?}: {sent:?}"
        );
    }
}

/// An overlay come up over a field holding the keyboard — opened by its
/// chord from inside the field — takes the keyboard from it, unless it
/// focuses a field of its own (the finder): left in the Ask input under a
/// graph or a menu, the Enter that seemed to go nowhere asked the hidden
/// question.
#[test]
fn an_overlay_come_up_over_a_field_takes_the_keyboard_from_it() {
    let mut renderer = renderer();
    // The search box holding the keys, then `message`: what has them after.
    let mut focused_after = |message: Message| -> Option<iced::widget::Id> {
        let mut app = reader_app();
        // Short enough for the ⋯ menu's tools to be in it, not on the strip.
        app.window_height = TOOLS_IN_MENU_H;
        app.show_left_sidebar = true;
        app.sidebar = crate::SidebarTab::Search;
        let mut ui =
            UserInterface::build(super::view(&app), WINDOW, Cache::default(), &mut renderer);
        let _ = run_operation(
            &mut ui,
            &renderer,
            iced::advanced::widget::operation::focusable::focus::<()>(super::search_input_id()),
        );
        assert_eq!(
            run_operation(&mut ui, &renderer, find_focused()),
            Some(super::search_input_id()),
            "precondition"
        );
        let cache = ui.into_cache();
        let task = app.update(message);
        let mut ui = UserInterface::build(super::view(&app), WINDOW, cache, &mut renderer);
        for mut op in widget_ops(task) {
            loop {
                ui.operate(&renderer, &mut black_box(&mut *op));
                match op.finish() {
                    Outcome::Chain(next) => op = next,
                    _ => break,
                }
            }
        }
        run_operation(&mut ui, &renderer, find_focused())
    };
    for message in [
        Message::Window(WindowMsg::OpenShortcuts),
        Message::Window(WindowMsg::ToggleToolsMenu),
    ] {
        let what = format!("{message:?}");
        assert_eq!(focused_after(message), None, "{what}");
    }
    // Not something that brings up no overlay, nor the finder: its own
    // input takes the keys.
    assert_eq!(focused_after(Message::Noop), Some(super::search_input_id()));
    assert_eq!(
        focused_after(Message::Nav(NavMsg::FinderOpened(
            crate::ui::FinderMode::Files
        ))),
        Some(super::finder_input_id())
    );
}

/// I10: the shortcuts — Settings' page of them, which the menu's Keyboard
/// Shortcuts opens — list every rebindable action, the ten added in wave 1
/// included, each with its chord.
#[test]
fn the_shortcuts_modal_lists_every_action_with_its_chord() {
    use crate::keymap::Action;
    let mut app = reader_app();
    let _ = app.update(Message::Window(WindowMsg::OpenShortcuts));
    assert!(app.settings.open && app.settings.page == crate::SettingsPage::Shortcuts);
    let mut sim = sim_of(&app);
    for action in [
        Action::ToggleAsk,
        Action::StartDebug,
        Action::CallGraph,
        Action::ImportGraph,
        Action::ExplainAll,
        Action::ToggleDiff,
        Action::TimeTravel,
        Action::Walkthrough,
        Action::LspServers,
        Action::Shortcuts,
    ] {
        assert!(
            sim.find(action.label()).is_ok(),
            "{:?} is missing from the shortcuts modal",
            action.label()
        );
    }
    for action in Action::ALL {
        let caps = app.keymap.chord(action).caps();
        // Each key a cap of its own.
        for key in super::toolbar::split_caps(&caps) {
            assert!(
                sim.find(key.as_str()).is_ok(),
                "{:?}'s chord {caps:?} is not shown ({key:?})",
                action.label()
            );
        }
    }
}

fn scanned_key() -> crate::connect::ScannedHostKey {
    crate::connect::ScannedHostKey {
        host: "[example.com]:2222".into(),
        line: "[example.com]:2222 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEd25519KeyForTestsOnly0000"
            .into(),
        kind: "ED25519".into(),
        fingerprint: "SHA256:Ed25519PrintForTests".into(),
    }
}

fn port_2222_target() -> crate::connect::ConnTarget {
    crate::connect::SavedConnection {
        name: String::new(),
        host: "example.com".into(),
        user: "root".into(),
        port: 2222,
        identity: String::new(),
        send_ai_keys: false,
    }
    .target()
}

/// I10 / I6: the Connect modal's unknown-host prompt shows the key's type and
/// fingerprint with Trust / Cancel, and Trust names the fingerprint it shows.
#[test]
fn the_unknown_host_prompt_shows_the_fingerprint_and_trust_names_it() {
    let mut app = reader_app();
    app.connect = Some(crate::ConnectUi {
        stage: crate::ConnectStage::TrustHost {
            target: port_2222_target(),
            reason: "refused".into(),
            key: scanned_key(),
        },
        ..Default::default()
    });
    let mut sim = sim_of(&app);
    assert!(sim.find("Unknown host key").is_ok());
    assert!(sim.find("ED25519 key").is_ok());
    assert!(sim.find("SHA256:Ed25519PrintForTests").is_ok());
    assert!(shows(&mut sim, "Trust it only if this fingerprint matches"));
    let sent = click(sim, "Trust and connect");
    assert!(
        matches!(sent.as_slice(), [Message::Connect(ConnectMsg::TrustHost { fingerprint })]
            if fingerprint == "SHA256:Ed25519PrintForTests"),
        "{sent:?}"
    );
    let sent = click(sim_of(&app), "Cancel");
    assert!(
        matches!(sent.as_slice(), [Message::Connect(ConnectMsg::TrustCancel)]),
        "{sent:?}"
    );
}

/// I6: an unknown host is trusted only by a click on the key shown. The
/// prompt comes from the live transport only; a click naming another key
/// records nothing; Trust records exactly the key line in clew's own
/// known_hosts and reconnects; Cancel goes back to the form with the reason.
#[test]
fn an_unknown_host_is_trusted_only_by_a_click_on_the_key_shown() {
    let mut app = blank_app();
    app.connect = Some(crate::ConnectUi::default());
    let _ = app.connect_to(port_2222_target());
    let conn = app.conn_gen;

    // A late message from a replaced transport raises nothing.
    let _ = app.update(Message::Server(ServerMsg::HostKeyUnknown {
        conn: conn - 1,
        reason: "old".into(),
        key: scanned_key(),
    }));
    assert!(matches!(
        app.connect.as_ref().map(|u| &u.stage),
        Some(crate::ConnectStage::Connecting { .. })
    ));

    let _ = app.update(Message::Server(ServerMsg::HostKeyUnknown {
        conn,
        reason: "refused: unknown key".into(),
        key: scanned_key(),
    }));
    assert!(matches!(
        app.connect.as_ref().map(|u| &u.stage),
        Some(crate::ConnectStage::TrustHost { key, .. }) if *key == scanned_key()
    ));

    // Cancel: back to the form, saying why. A connect clew made itself
    // (not asked from the form) has nowhere else to go back to: the window
    // stays on the host, to trust it from there.
    let _ = app.update(Message::Connect(ConnectMsg::TrustCancel));
    assert!(matches!(
        app.connect.as_ref().map(|u| &u.stage),
        Some(crate::ConnectStage::Error(reason)) if reason == "refused: unknown key"
    ));
    assert_eq!(app.connection, port_2222_target());
    // Asked again, the key is shown again.
    let _ = app.connect_to(port_2222_target());
    let conn = app.conn_gen;
    let _ = app.update(Message::Server(ServerMsg::HostKeyUnknown {
        conn,
        reason: "refused: unknown key".into(),
        key: scanned_key(),
    }));

    // A data directory whose path has spaces in it.
    let data = crate::app::tests::test_dir("ui trust");
    std::fs::create_dir_all(&data).unwrap();
    let _env = crate::app::tests::data_dir_override(&data);

    let _ = app.update(Message::Connect(ConnectMsg::TrustHost {
        fingerprint: "SHA256:SomeOtherKey".into(),
    }));
    let file = data.join("known_hosts");
    assert!(!file.exists(), "a click for another key recorded something");
    assert_eq!(app.conn_gen, conn);

    // Not before it can have been read.
    app.asking.delay = std::time::Duration::from_secs(5);
    let _ = app.update(Message::Noop);
    let _ = app.update(Message::Connect(ConnectMsg::TrustHost {
        fingerprint: "SHA256:Ed25519PrintForTests".into(),
    }));
    assert!(!file.exists(), "trusted unread");
    let delay = app.asking.delay;
    crate::app::tests::read_for(&mut app, delay);

    let _ = app.update(Message::Connect(ConnectMsg::TrustHost {
        fingerprint: "SHA256:Ed25519PrintForTests".into(),
    }));
    let recorded = std::fs::read_to_string(&file);

    assert_eq!(recorded.unwrap(), format!("{}\n", scanned_key().line));
    assert_eq!(app.conn_gen, conn + 1, "trusting reconnects");
    assert_eq!(app.connection, port_2222_target());
    assert!(matches!(
        app.connect.as_ref().map(|u| &u.stage),
        Some(crate::ConnectStage::Connecting { .. })
    ));
}

/// The tap that raises the window — its focus, a press and a release in
/// one batch — landing on an Allow drawn enabled answers nothing: the focus
/// is told first (`ui::placed::watch_overlays`), and the question waits
/// from it. A window that opened without the focus is told none at start.
/// The same press and release, the window focused already, do answer.
#[test]
fn the_tap_that_raises_the_window_answers_nothing() {
    use crate::app::model::Question;
    use iced_test::selector::{Candidate, Selector};
    let data = crate::app::tests::test_dir("ui trust tap");
    std::fs::create_dir_all(&data).unwrap();
    let _env = crate::app::tests::data_dir_override(&data);
    let known_hosts = data.join("known_hosts");
    let delay = std::time::Duration::from_secs(5);
    // The key asked about, its Allow drawn where it was reported and read
    // there; then `events` on the Allow, and what the app made of them.
    let tapped = |events: &[Event]| -> (App, Vec<Message>) {
        let mut app = reader_app();
        app.asking.delay = delay;
        app.connection = port_2222_target();
        let key = scanned_key();
        app.connect = Some(crate::ConnectUi {
            stage: crate::ConnectStage::TrustHost {
                target: port_2222_target(),
                reason: "refused".into(),
                key: key.clone(),
            },
            ..Default::default()
        });
        let question = Question::TrustHost(key.fingerprint.clone());
        let _ = app.update(Message::Noop);
        let mut renderer = renderer();
        let mut ui =
            UserInterface::build(super::view(&app), WINDOW, Cache::default(), &mut renderer);
        let mut sent = Vec::new();
        let _ = ui.update(
            &redraw(),
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        let cache = ui.into_cache();
        for message in sent.drain(..) {
            let _ = app.update(message);
        }
        // Read where it is: the delay gone by, for it and its place.
        app.asking.since = app.asking.since.checked_sub(delay).unwrap();
        for p in &mut app.asking.places {
            p.since = p.since.checked_sub(delay).unwrap();
        }
        assert!(
            app.may_allow(&question),
            "precondition: its Allow is enabled"
        );

        let mut ui = UserInterface::build(super::view(&app), WINDOW, cache, &mut renderer);
        let mut find = (|c: Candidate<'_>| match c {
            Candidate::Text {
                content: "Trust and connect",
                visible_bounds,
                ..
            } => visible_bounds,
            _ => None,
        })
        .find();
        ui.operate(&renderer, &mut black_box(&mut find));
        let allow = match Operation::finish(&find) {
            Outcome::Some(Some(at)) => at,
            other => panic!("the Allow is not on screen: {other:?}"),
        };
        let _ = ui.update(
            events,
            mouse::Cursor::Available(allow.center()),
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        drop(ui);
        for message in sent.clone() {
            let _ = app.update(message);
        }
        (app, sent)
    };
    let click = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    let tap: Vec<Event> = std::iter::once(Event::Window(window::Event::Focused))
        .chain(click.iter().cloned())
        .collect();

    let (app, sent) = tapped(&tap);
    let focus = sent
        .iter()
        .position(|m| matches!(m, Message::Window(crate::WindowMsg::FocusChanged(true))));
    let trust = sent
        .iter()
        .position(|m| matches!(m, Message::Connect(ConnectMsg::TrustHost { .. })));
    assert!(
        matches!((focus, trust), (Some(f), Some(t)) if f < t),
        "the focus told after the press it came with: {sent:?}"
    );
    assert!(
        matches!(
            app.connect.as_ref().map(|u| &u.stage),
            Some(crate::ConnectStage::TrustHost { .. })
        ),
        "the tap that raised the window trusted the key"
    );
    assert!(!known_hosts.exists());

    // The control: the window focused already, the same click trusts —
    // the key recorded, the prompt gone.
    let (app, _) = tapped(&click);
    assert_eq!(
        std::fs::read_to_string(&known_hosts).ok(),
        Some(format!("{}\n", scanned_key().line)),
        "a click on the enabled Allow trusts"
    );
    assert!(app.connect.is_none());
}

/// A CHANGED key clew itself recorded can be forgotten from the Connect
/// modal. The prompt comes from the live transport only; Forget names the host
/// it was drawn for, so a click naming another host forgets nothing; the right
/// one removes exactly that host's lines from clew's own known_hosts and
/// reconnects (the new key then meets the unknown-key prompt, to be checked
/// before it is trusted); Cancel goes back to the form with the reason.
#[test]
fn a_changed_key_clew_recorded_is_forgotten_only_by_a_click_on_the_prompt() {
    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEd25519KeyForTestsOnly0000";
    let mut app = blank_app();
    app.connect = Some(crate::ConnectUi::default());
    let _ = app.connect_to(port_2222_target());
    let conn = app.conn_gen;
    let changed = |conn| {
        Message::Server(ServerMsg::HostKeyChanged {
            conn,
            reason: "refused: the host key changed".into(),
            forget_host: "[example.com]:2222".into(),
        })
    };
    fn stage(app: &App) -> Option<&crate::ConnectStage> {
        app.connect.as_ref().map(|u| &u.stage)
    }

    // A late message from a replaced transport raises nothing.
    let _ = app.update(changed(conn - 1));
    assert!(matches!(
        stage(&app),
        Some(crate::ConnectStage::Connecting { .. })
    ));
    let _ = app.update(changed(conn));
    assert!(matches!(
        stage(&app),
        Some(crate::ConnectStage::HostKeyChanged { forget_host, .. })
            if forget_host == "[example.com]:2222"
    ));
    let mut sim = sim_of(&app);
    assert!(sim.find("Host key changed").is_ok());
    assert!(shows(&mut sim, "refused: the host key changed"));
    let sent = click(sim, "Forget the old key");
    assert!(
        matches!(sent.as_slice(), [Message::Connect(ConnectMsg::ForgetHostKey { host })]
            if host == "[example.com]:2222"),
        "{sent:?}"
    );

    // Cancel: back to the form, saying why. A connect clew made itself
    // (not asked from the form) has nowhere else to go back to: the window
    // stays on the host.
    let _ = app.update(Message::Connect(ConnectMsg::TrustCancel));
    assert!(matches!(
        stage(&app),
        Some(crate::ConnectStage::Error(reason)) if reason == "refused: the host key changed"
    ));
    assert_eq!(app.connection, port_2222_target());
    // Asked again, the refusal is shown again.
    let _ = app.connect_to(port_2222_target());
    let conn = app.conn_gen;
    let _ = app.update(changed(conn));

    // A data directory whose path has spaces in it.
    let data = crate::app::tests::test_dir("ui forget");
    std::fs::create_dir_all(&data).unwrap();
    let _env = crate::app::tests::data_dir_override(&data);
    let file = data.join("known_hosts");
    let before = format!("[example.com]:2222 {KEY}\nother.example {KEY}\n");
    std::fs::write(&file, &before).unwrap();

    let _ = app.update(Message::Connect(ConnectMsg::ForgetHostKey {
        host: "other.example".into(),
    }));
    let untouched = std::fs::read_to_string(&file);
    let conn_after_stray = app.conn_gen;
    let _ = app.update(Message::Connect(ConnectMsg::ForgetHostKey {
        host: "[example.com]:2222".into(),
    }));
    let after = std::fs::read_to_string(&file);

    assert_eq!(untouched.unwrap(), before, "a stray click forgot a key");
    assert_eq!(conn_after_stray, conn, "a stray click reconnected");
    assert_eq!(after.unwrap(), format!("other.example {KEY}\n"));
    assert_eq!(app.conn_gen, conn + 1, "forgetting reconnects");
    assert!(matches!(
        stage(&app),
        Some(crate::ConnectStage::Connecting { .. })
    ));
    assert!(app.status.contains("old key. Connecting"), "{}", app.status);
}

/// The forget-key reconnect drops the project as every switch does, and what
/// that discarded is still said: the reconnect's own line used to overwrite it.
#[test]
fn forgetting_a_key_keeps_the_discard_notice() {
    const KEY: &str = "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEd25519KeyForTestsOnly0000";
    let mut app = blank_app();
    app.connect = Some(crate::ConnectUi::default());
    let _ = app.connect_to(port_2222_target());
    let _ = app.update(Message::Server(ServerMsg::HostKeyChanged {
        conn: app.conn_gen,
        reason: "refused: the host key changed".into(),
        forget_host: "[example.com]:2222".into(),
    }));
    // Unsent remote state, and a typed note, held when the key is forgotten.
    app.proj.remote_state_dirty.insert("notes.json".into());
    app.proj.note_edit = Some(("src/lib.rs".into(), 1, "half a thought".into()));
    let data = crate::app::tests::test_dir("ui forget notice");
    std::fs::create_dir_all(&data).unwrap();
    let _env = crate::app::tests::data_dir_override(&data);
    std::fs::write(
        data.join("known_hosts"),
        format!("[example.com]:2222 {KEY}\n"),
    )
    .unwrap();
    let _ = app.update(Message::Connect(ConnectMsg::ForgetHostKey {
        host: "[example.com]:2222".into(),
    }));
    assert!(app.status.contains("old key. Connecting"), "{}", app.status);
    assert!(
        app.status
            .contains("Changes not yet saved on the remote host were discarded: notes.json"),
        "{}",
        app.status
    );
    assert!(
        app.status.contains("Unsaved note was discarded"),
        "{}",
        app.status
    );
}

/// Leave to build is given to one project, and its Allow says which, by
/// the project's folder name.
#[test]
fn leave_to_build_names_the_project_it_is_for() {
    let consent = crate::LspConsent {
        on_path: None,
        language: "rust".into(),
        server_name: "rust-analyzer".into(),
        version: "1".into(),
        provision: crate::LspProvision::Build {
            runs: "build scripts".into(),
            root: PathBuf::from("/work/shop"),
            host: None,
        },
        dest_dir: PathBuf::new(),
    };
    let sim = sim_elem(super::lsp_consent_modal(&consent, 3, 0, true));
    assert!(matches!(
        click(sim, "Allow in shop").as_slice(),
        [Message::Lsp(crate::LspMsg::ConsentAllowed(3))]
    ));
}

/// L22: the download question offers the server's own program already on
/// this computer, saying where it is — and only when one was found. Its
/// button, like Allow, counts only once the question has been read.
#[test]
fn the_download_question_offers_the_program_already_here() {
    let mut consent = crate::LspConsent {
        on_path: None,
        language: "rust".into(),
        server_name: "rust-analyzer".into(),
        version: "1".into(),
        provision: crate::LspProvision::Download(clew_core::lsp::registry::Download {
            url: "https://example.invalid/rust-analyzer.gz",
            sha256: clew_core::lsp::registry::Sha256::of(b""),
            archive: clew_core::lsp::registry::Archive::Gzip,
            binary: "rust-analyzer",
        }),
        dest_dir: PathBuf::new(),
    };
    {
        let mut sim = sim_elem(super::lsp_consent_modal(&consent, 4, 0, true));
        assert!(shows(&mut sim, "Download"));
        assert!(!shows(&mut sim, "Use that one"));
        assert!(!shows(&mut sim, "already on this computer"));
    }

    consent.on_path = Some(PathBuf::from("/opt/tools/rust-analyzer"));
    let mut sim = sim_elem(super::lsp_consent_modal(&consent, 4, 0, true));
    assert!(shows(
        &mut sim,
        "rust-analyzer is already on this computer, at /opt/tools/rust-analyzer."
    ));
    assert!(matches!(
        click(sim, "Use that one").as_slice(),
        [Message::Lsp(crate::LspMsg::ConsentUsePath(4))]
    ));
    // The program already here is the primary answer: a spoken "yes" picks
    // it, and the download stays one press (or its name) away.
    let yes: Vec<Message> =
        crate::ui::heard::gather_of(|| super::lsp_consent_modal(&consent, 4, 0, true))
            .into_iter()
            .filter(|t| t.answer == Some(crate::ui::heard::Answer::Yes))
            .map(|t| t.message)
            .collect();
    assert!(
        matches!(
            yes.as_slice(),
            [Message::Lsp(crate::LspMsg::ConsentUsePath(4))]
        ),
        "{yes:?}"
    );
    let sim = sim_elem(super::lsp_consent_modal(&consent, 4, 0, true));
    assert!(matches!(
        click(sim, "Download").as_slice(),
        [Message::Lsp(crate::LspMsg::ConsentAllowed(4))]
    ));
    let sim = sim_elem(super::lsp_consent_modal(&consent, 4, 0, false));
    assert!(click(sim, "Use that one").is_empty(), "not yet read");
    // Not yet read, both are offered to voice as waiting: what is said for
    // them waits, and is not sent on to Ask.
    let waiting: Vec<String> =
        crate::ui::heard::gather_of(|| super::lsp_consent_modal(&consent, 4, 0, false))
            .into_iter()
            .filter(|t| t.waiting.is_some())
            .map(|t| t.shown)
            .collect();
    assert!(
        waiting.iter().any(|s| s == "Use that one") && waiting.iter().any(|s| s == "Download"),
        "{waiting:?}"
    );
}

/// An install of the very build installed — its copy made again, say — is
/// asked as installing it again, not as an update of itself; another build
/// of it is an update.
#[test]
fn the_same_build_again_is_not_offered_as_an_update() {
    let mut pending = crate::app::tests::pending_plugin_install("word-count", 0, None);
    let mut previous = crate::app::tests::installed_plugin(true);
    previous.record.fingerprint = pending.inspected.fingerprint();
    pending.previous = Some(previous.clone());
    {
        let mut sim = sim_elem(super::plugins::plugin_install_modal(&pending, 1, 0, true));
        assert!(shows(&mut sim, "Install “Word count” again?"));
        assert!(shows(&mut sim, "Install again") && shows(&mut sim, "Don't install"));
        assert!(!shows(&mut sim, "Update"));
    }
    previous.record.fingerprint = "an older build".into();
    pending.previous = Some(previous);
    let mut sim = sim_elem(super::plugins::plugin_install_modal(&pending, 1, 0, true));
    assert!(shows(&mut sim, "Update “Word count”?"));
    assert!(shows(&mut sim, "Don't update") && !shows(&mut sim, "again"));
}

/// F#8: consent questions are asked one at a time, and the modal says when
/// more wait behind the one on screen.
#[test]
fn the_consent_modal_says_how_many_more_wait() {
    let consent = crate::LspConsent {
        on_path: None,
        language: "rust".into(),
        server_name: "rust-analyzer".into(),
        version: "1".into(),
        provision: crate::LspProvision::Remote {
            describe: "install it".into(),
            consent: "digest".into(),
        },
        dest_dir: PathBuf::new(),
    };
    let mut sim = sim_elem(super::lsp_consent_modal(&consent, 1, 2, true));
    assert!(shows(&mut sim, "2 more after this"));
    let mut sim = sim_elem(super::lsp_consent_modal(&consent, 1, 0, true));
    assert!(shows(&mut sim, "rust-analyzer 1"));
    assert!(!shows(&mut sim, "more after this"));

    // Its Allow is pressed only once it can have been read, and names the
    // question; its decline at once.
    let sim = sim_elem(super::lsp_consent_modal(&consent, 7, 0, false));
    assert!(click(sim, "Download").is_empty(), "allowed unread");
    let sim = sim_elem(super::lsp_consent_modal(&consent, 7, 0, true));
    assert!(matches!(
        click(sim, "Download").as_slice(),
        [Message::Lsp(crate::LspMsg::ConsentAllowed(7))]
    ));
    let sim = sim_elem(super::lsp_consent_modal(&consent, 7, 0, false));
    assert!(matches!(
        click(sim, "Not now").as_slice(),
        [Message::Lsp(crate::LspMsg::ConsentDismissed(7))]
    ));
}

/// A remote host's download is said as this computer's is — "Download
/// clangd-linux-22.1.6.zip (on the remote host)" — not as the host's server
/// writes it, "download https://github.com/…" in lowercase and the URL
/// whole. Anything else the host says is shown as it says it.
#[test]
fn a_remote_download_is_said_as_a_local_one_is() {
    let consent = |describe: &str| crate::LspConsent {
        on_path: None,
        language: "cpp".into(),
        server_name: "clangd".into(),
        version: "22.1.6".into(),
        provision: crate::LspProvision::Remote {
            describe: describe.into(),
            consent: "digest".into(),
        },
        dest_dir: PathBuf::new(),
    };
    let url = "https://github.com/clangd/clangd/releases/download/22.1.6/clangd-linux-22.1.6.zip";
    for said in [format!("download {url}"), format!("Download {url}")] {
        assert_eq!(
            consent(&said).describe(),
            "Download clangd-linux-22.1.6.zip (on the remote host)"
        );
    }
    assert_eq!(
        consent("npm install -g x (requires npm on PATH)").describe(),
        "npm install -g x (requires npm on PATH) (on the remote host)"
    );
    // Not a download of a file: as said.
    assert_eq!(
        consent("download http://x/y").describe(),
        "download http://x/y (on the remote host)"
    );
}

/// A first open's setup sheet for `root`, before its look at the project
/// is in — the question that used to be the `.clew` consent alone.
fn open_sheet(
    root: &std::path::Path,
    asked: impl Into<super::placed::Asked>,
) -> Element<'static, Message> {
    let app: &'static crate::app::state::App = Box::leak(Box::new(reader_app()));
    let root: &'static std::path::Path = Box::leak(root.to_path_buf().into_boxed_path());
    super::setup::setup_sheet(app, root, None, asked)
}

/// A first open's Open, held a moment so the sheet is read before it is
/// pressed (or while the window is behind another), says why where the
/// pointer rests: a press then did nothing, with no word why. Once it
/// counts, nothing is said.
#[test]
fn a_held_open_says_why_it_waits() {
    let root = std::path::Path::new("/nonexistent/clew-held");
    let why = "Ready in a moment, once this window is in front";
    let says_why = |ready: bool| {
        let at = {
            let mut sim = sim_elem(open_sheet(root, ready));
            text_at(&mut sim, |t| t == "Open", 0)
                .expect("Open")
                .center()
        };
        super::tip::warm_now();
        let mut sim = sim_elem(open_sheet(root, ready));
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        shows(&mut sim, why)
    };
    assert!(says_why(false), "a held Open says nothing of why");
    assert!(!says_why(true), "a ready Open says it waits");
}

/// The setup sheet says, in a line each, where clew keeps its data, what
/// its servers take and what explaining costs — and no more than that: not
/// where the figures come from, nor what else explaining builds. Its ticks
/// and buttons send what they say.
#[test]
fn the_setup_sheet_says_what_each_choice_takes() {
    use crate::app::setup::{Census, Fetch, ProjectSetup, SetupMode, SetupServer};
    let mut app = reader_app();
    app.llm_available = true;
    app.embed_available = true;
    let root = PathBuf::from("/nonexistent/iced");
    app.setup = Some(ProjectSetup {
        mode: SetupMode::Open,
        root: root.clone(),
        servers: true,
        servers_declined: false,
        explain: false,
        no_code: false,
        census: Some(Census {
            servers: vec![SetupServer {
                language: "rust".into(),
                name: "rust-analyzer".into(),
                fetch: Fetch::Download,
                builds: true,
            }],
            calls: Some(3617),
            left: None,
            nodes: 0,
        }),
    });
    fn sheet<'a>(
        app: &'a crate::app::state::App,
        root: &'a std::path::Path,
    ) -> Element<'a, Message> {
        super::setup::setup_sheet(app, root, app.setup.as_ref(), true)
    }
    let mut sim = sim_elem(sheet(&app, &root));
    for said in [
        "Open iced",
        ".clew",
        "Its bookmarks, notes and project settings can be committed with the project. Your own reading state stays out of git.",
        "Language servers",
        "rust-analyzer: download, builds the project (runs its code)",
        "Explain the project",
        "Open without setup",
    ] {
        assert!(shows(&mut sim, said), "{said:?}");
    }
    assert!(!shows(&mut sim, "semantic index"), "the app on itself");
    // The data folder by its name, in the folder the sheet is named for:
    // its whole path, which wrapped mid-name, only where the pointer asks.
    assert!(!shows(&mut sim, "/nonexistent/iced/.clew"));
    // And what those calls are likely to cost, with their count: three
    // figures on one line.
    let estimate = app.explain_estimate(3617, 0).expect("an estimate");
    let said = estimate.figures(3618);
    assert!(said.starts_with("About 3,600 AI calls, "), "{said:?}");
    assert!(!said.ends_with('.'), "figures, not a sentence: {said:?}");
    assert!(shows(&mut sim, &said), "{said:?}");
    assert!(matches!(
        click(sim_elem(sheet(&app, &root)), "Language servers").as_slice(),
        [Message::Project(ProjectMsg::SetupServers(false))]
    ));
    assert!(matches!(
        click(sim_elem(sheet(&app, &root)), "Explain the project").as_slice(),
        [Message::Project(ProjectMsg::SetupExplain(true))]
    ));
    assert!(matches!(
        click(sim_elem(sheet(&app, &root)), "Open").as_slice(),
        [Message::Project(ProjectMsg::ConsentAllowed(r))] if *r == root
    ));
    // Explain All asking first: what it costs, and Explain.
    drop(sim);
    app.setup.as_mut().unwrap().mode = SetupMode::Explain;
    app.setup.as_mut().unwrap().explain = true;
    let mut sim = sim_elem(sheet(&app, &root));
    assert!(shows(&mut sim, "Explain iced?"));
    assert!(!shows(&mut sim, "Language servers"));
    // Asking first: the calls, their tokens and their money as three
    // figures of one weight, each over its name — and nothing under them.
    for said in [
        "3,600".to_string(),
        "AI Calls".to_string(),
        crate::app::usage::tokens(estimate.tokens),
        "Tokens".to_string(),
        "Estimated Cost".to_string(),
    ] {
        assert!(shows(&mut sim, &said), "{said:?}");
    }
    for gone in ["Estimated from", "semantic index", "prices"] {
        assert!(!shows(&mut sim, gone), "{gone:?}");
    }
    assert!(matches!(
        click(sim_elem(sheet(&app, &root)), "Explain").as_slice(),
        [Message::Project(ProjectMsg::SetupApply)]
    ));
}

/// Set up project's Apply answers no question: said while the project is
/// looked at, it is held with the reason its tip gives — not as an answer
/// said too soon, nor sent on to Ask behind the sheet — and once looked at
/// it is pressed as any button is, never held as one that allows.
#[test]
fn the_setup_sheets_apply_answers_no_question() {
    use crate::app::setup::{Census, Fetch, ProjectSetup, SetupMode, SetupServer};
    let mut app = reader_app();
    let root = PathBuf::from("/nonexistent/iced");
    app.setup = Some(ProjectSetup {
        mode: SetupMode::Manage,
        root: root.clone(),
        servers: true,
        servers_declined: false,
        explain: false,
        no_code: false,
        census: None,
    });
    let apply = |app: &crate::app::state::App| -> Vec<(Option<&'static str>, bool)> {
        crate::ui::heard::gather_of(|| {
            super::setup::setup_sheet(app, &root, app.setup.as_ref(), true)
        })
        .into_iter()
        .filter(|t| t.shown == "Apply")
        .map(|t| (t.waiting, t.allows))
        .collect()
    };
    assert_eq!(
        apply(&app),
        [(Some("Ready once the project is checked"), false)],
        "held for the look"
    );
    app.setup.as_mut().unwrap().census = Some(Census {
        servers: vec![SetupServer {
            language: "rust".into(),
            name: "rust-analyzer".into(),
            fetch: Fetch::Download,
            builds: false,
        }],
        calls: Some(40),
        left: None,
        nodes: 0,
    });
    assert_eq!(apply(&app), [(None, false)]);
    // Explain All on a folder with no code: held, saying so — not that
    // all of it is explained.
    let mut explain = app.setup.clone().unwrap();
    explain.mode = SetupMode::Explain;
    explain.explain = true;
    explain.no_code = true;
    explain.census = Some(Census {
        servers: Vec::new(),
        calls: Some(0),
        left: None,
        nodes: 0,
    });
    let mut no_code = reader_app();
    no_code.setup = Some(explain);
    let held: Vec<Option<&'static str>> = crate::ui::heard::gather_of(|| {
        super::setup::setup_sheet(&no_code, &root, no_code.setup.as_ref(), true)
    })
    .into_iter()
    .filter(|t| t.shown == "Explain")
    .map(|t| t.waiting)
    .collect();
    assert_eq!(held, [Some("There is no code here to explain.")]);
    // Nothing to do: held, saying so.
    app.setup.as_mut().unwrap().census = Some(Census {
        servers: Vec::new(),
        calls: Some(40),
        left: None,
        nodes: 0,
    });
    assert_eq!(
        apply(&app),
        [(Some("The language servers are already set up."), false)]
    );
}

/// Explain All's sheet stands still while a count that runs long is on its
/// way: its three figures' places are there from the first frame, each
/// over its label, and the count fills them in — a line saying "Counting…"
/// stood there, and the figures took its place all at once. Whatever the
/// count finds, the sheet keeps its size; and with nothing to explain, its
/// Cancel — nothing to cancel — is Close.
#[test]
fn explain_alls_sheet_stands_still_while_it_counts() {
    use crate::app::setup::{Census, ProjectSetup, SetupMode};
    let mut app = reader_app();
    app.llm_available = true;
    let root = PathBuf::from("/nonexistent/iced");
    app.setup = Some(ProjectSetup {
        mode: SetupMode::Explain,
        root: root.clone(),
        servers: false,
        servers_declined: false,
        explain: true,
        no_code: false,
        census: None,
    });
    fn sheet<'a>(
        app: &'a crate::app::state::App,
        root: &'a std::path::Path,
    ) -> Element<'a, Message> {
        super::setup::setup_sheet(app, root, app.setup.as_ref(), true)
    }
    let at = |app: &crate::app::state::App, what: &str| {
        let mut sim = sim_elem(sheet(app, &root));
        text_at(&mut sim, |t| t == what, 0)
    };
    let stands = ["AI Calls", "Tokens", "Estimated Cost", "Cancel", "Explain"];
    let counting: Vec<_> = stands
        .iter()
        .map(|what| at(&app, what).unwrap_or_else(|| panic!("no {what} while it counts")))
        .collect();
    let mut sim = sim_elem(sheet(&app, &root));
    assert!(!shows(&mut sim, "Counting"), "the app on itself");
    drop(sim);
    assert!(
        click(sim_elem(sheet(&app, &root)), "Explain").is_empty(),
        "Explain waits for the count"
    );

    // The count in: its figures, where their places stood.
    let counted = |calls: usize| Census {
        servers: Vec::new(),
        calls: Some(calls),
        left: None,
        nodes: 0,
    };
    app.setup.as_mut().unwrap().census = Some(counted(40));
    let landed: Vec<_> = stands.iter().map(|what| at(&app, what)).collect();
    assert_eq!(
        landed,
        counting.iter().copied().map(Some).collect::<Vec<_>>(),
        "the count landing moved the sheet"
    );
    assert!(matches!(
        click(sim_elem(sheet(&app, &root)), "Explain").as_slice(),
        [Message::Project(ProjectMsg::SetupApply)]
    ));

    // Nothing left: said in the figures' room, the buttons where they were.
    app.setup.as_mut().unwrap().census = Some(counted(0));
    let mut sim = sim_elem(sheet(&app, &root));
    assert!(shows(&mut sim, "Nothing left to explain"));
    assert!(!shows(&mut sim, "AI Calls"));
    assert!(
        text_at(&mut sim, |t| t == "Cancel", 0).is_none(),
        "Cancel, with nothing to cancel"
    );
    drop(sim);
    assert_eq!(
        at(&app, "Explain"),
        Some(counting[4]),
        "the sheet closed up under the pointer"
    );
    let close = at(&app, "Close").expect("Close");
    assert_eq!(close.y, counting[3].y);
    assert!(click(sim_elem(sheet(&app, &root)), "Explain").is_empty());
}

/// Servers whose toolchain is not installed are listed with how to get it
/// and nothing to tick: ticked over those alone, Apply was lit, and pressed,
/// set nothing up. With one Clew can set up beside them, the row is ticked
/// and Apply sets that one up.
#[test]
fn a_missing_toolchain_is_said_and_not_ticked() {
    use crate::app::setup::{Census, Fetch, ProjectSetup, SetupMode, SetupServer};
    let mut app = reader_app();
    app.llm_available = false;
    let root = PathBuf::from("/nonexistent/proofs");
    let lean = SetupServer {
        language: "lean".into(),
        name: "lean".into(),
        fetch: Fetch::Missing("Install Lean with elan."),
        builds: false,
    };
    app.setup = Some(ProjectSetup {
        mode: SetupMode::Manage,
        root: root.clone(),
        servers: false,
        servers_declined: false,
        explain: false,
        no_code: false,
        census: Some(Census {
            servers: vec![lean.clone()],
            calls: Some(10),
            left: None,
            nodes: 0,
        }),
    });
    fn sheet<'a>(
        app: &'a crate::app::state::App,
        root: &'a std::path::Path,
    ) -> Element<'a, Message> {
        super::setup::setup_sheet(app, root, app.setup.as_ref(), true)
    }
    let row = |app: &crate::app::state::App| {
        super::setup::servers_row(app.setup.as_ref(), false)
            .map(|(on, changeable, _)| (on, changeable))
    };
    assert_eq!(row(&app), Some((false, false)));
    let mut sim = sim_elem(sheet(&app, &root));
    assert!(shows(&mut sim, "lean: not installed"));
    assert!(text_at(&mut sim, |t| t == "Close", 0).is_some());
    drop(sim);
    assert!(click(sim_elem(sheet(&app, &root)), "Language servers").is_empty());
    assert!(click(sim_elem(sheet(&app, &root)), "Apply").is_empty());

    // One Clew can set up, beside it.
    let setup = app.setup.as_mut().unwrap();
    setup.servers = true;
    setup.census.as_mut().unwrap().servers.push(SetupServer {
        language: "rust".into(),
        name: "rust-analyzer".into(),
        fetch: Fetch::Download,
        builds: false,
    });
    assert_eq!(row(&app), Some((true, true)));
    assert!(matches!(
        click(sim_elem(sheet(&app, &root)), "Apply").as_slice(),
        [Message::Project(ProjectMsg::SetupApply)]
    ));
}

/// The first-open sheet holds still while it looks at the project: the
/// servers' row is there from the first frame, ticked as it will be, and
/// keeps its room, so the look landing — with a server to set up or none —
/// neither ticks anything nor moves Open; Open waits for the look (it sets
/// up what the look found), Open without setup does not; and its × says that it
/// does not open the project, beside Open without setup, which does.
#[test]
fn the_setup_sheet_holds_still_while_it_looks() {
    use crate::app::setup::{Census, Fetch, ProjectSetup, SetupMode, SetupServer};
    let mut app = reader_app();
    let root = PathBuf::from("/nonexistent/iced");
    app.setup = Some(ProjectSetup {
        mode: SetupMode::Open,
        root: root.clone(),
        servers: true,
        servers_declined: false,
        explain: false,
        no_code: false,
        census: None,
    });
    fn sheet<'a>(
        app: &'a crate::app::state::App,
        root: &'a std::path::Path,
    ) -> Element<'a, Message> {
        super::setup::setup_sheet(app, root, app.setup.as_ref(), true)
    }
    let open_at = |app: &crate::app::state::App| {
        let mut sim = sim_elem(sheet(app, &root));
        text_at(&mut sim, |t| t == "Open", 0).expect("Open")
    };
    let mut sim = sim_elem(sheet(&app, &root));
    assert!(shows(&mut sim, "Language servers"));
    assert!(shows(&mut sim, "Checking the project"));
    assert!(!shows(&mut sim, "Not now"));
    drop(sim);
    let row = |app: &crate::app::state::App| {
        super::setup::servers_row(app.setup.as_ref(), false)
            .map(|(on, changeable, _)| (on, changeable))
    };
    assert_eq!(row(&app), Some((true, false)), "ticked as it will be");
    assert!(
        click(sim_elem(sheet(&app, &root)), "Open").is_empty(),
        "Open waits for the look"
    );
    assert!(
        click(sim_elem(sheet(&app, &root)), "Language servers").is_empty(),
        "nothing to choose yet"
    );
    assert!(matches!(
        click(sim_elem(sheet(&app, &root)), "Open without setup").as_slice(),
        [Message::Project(ProjectMsg::OpenWithoutSetup(r))] if *r == root
    ));
    let looking = open_at(&app);
    // Held, Open says why where the pointer rests (L24).
    let why = "Ready once the project is checked";
    let says_why = |app: &crate::app::state::App| {
        let at = open_at(app).center();
        super::tip::warm_now();
        let mut sim = sim_elem(sheet(app, &root));
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        shows(&mut sim, why)
    };
    assert!(says_why(&app), "a held Open says nothing of why");

    // A server to set up: listed, still ticked, Open where it was.
    app.setup.as_mut().unwrap().census = Some(Census {
        servers: vec![SetupServer {
            language: "rust".into(),
            name: "rust-analyzer".into(),
            fetch: Fetch::Download,
            builds: false,
        }],
        calls: Some(40),
        left: None,
        nodes: 0,
    });
    let mut sim = sim_elem(sheet(&app, &root));
    assert!(shows(&mut sim, "rust-analyzer: download"));
    drop(sim);
    assert_eq!(open_at(&app), looking, "the look landing moved Open");
    assert_eq!(row(&app), Some((true, true)));
    // Servers a line and more long: still in the room the line kept.
    let two = Census {
        servers: vec![
            SetupServer {
                language: "rust".into(),
                name: "rust-analyzer".into(),
                fetch: Fetch::Download,
                builds: true,
            },
            SetupServer {
                language: "c".into(),
                name: "clangd".into(),
                fetch: Fetch::Download,
                builds: false,
            },
            SetupServer {
                language: "zig".into(),
                name: "zls".into(),
                fetch: Fetch::Download,
                builds: true,
            },
        ],
        calls: Some(40),
        left: None,
        nodes: 0,
    };
    let one = app.setup.as_mut().unwrap().census.replace(two);
    let lines = {
        let mut sim = sim_elem(sheet(&app, &root));
        text_at(&mut sim, |t| t.starts_with("rust-analyzer: download"), 0).expect("the list")
    };
    assert!(
        lines.height > 20.0 && lines.height < 40.0,
        "the list takes two lines: {lines:?}"
    );
    assert_eq!(open_at(&app), looking, "two lines of servers moved Open");
    app.setup.as_mut().unwrap().census = one;
    assert!(
        matches!(
            click(sim_elem(sheet(&app, &root)), "Language servers").as_slice(),
            [Message::Project(ProjectMsg::SetupServers(false))]
        ),
        "ticked as it was"
    );
    assert!(matches!(
        click(sim_elem(sheet(&app, &root)), "Open").as_slice(),
        [Message::Project(ProjectMsg::ConsentAllowed(r))] if *r == root
    ));
    assert!(!says_why(&app), "Open, ready, still says it is held");

    // None to set up: said, not taken away from under Open.
    app.setup.as_mut().unwrap().census = Some(Census {
        servers: Vec::new(),
        calls: Some(40),
        left: None,
        nodes: 0,
    });
    app.setup.as_mut().unwrap().servers = false;
    let mut sim = sim_elem(sheet(&app, &root));
    assert!(shows(&mut sim, "Language servers"));
    assert!(shows(&mut sim, "Ready"));
    drop(sim);
    assert_eq!(open_at(&app), looking, "the row left from under Open");
    assert_eq!(row(&app), Some((true, false)), "done, not declined");
    // On another machine the look has nothing to say from the first frame:
    // no row, which is no change.
    assert_eq!(super::setup::servers_row(app.setup.as_ref(), true), None);

    // The ×: closes without opening, and says so.
    let title = {
        let mut sim = sim_elem(sheet(&app, &root));
        text_at(&mut sim, |t| t == "Open iced", 0).expect("the title")
    };
    let mut said = false;
    for dx in (0..120).map(|i| i as f32 * 4.0) {
        let at = Point::new(title.x + title.width + dx, title.center_y());
        super::tip::warm_now();
        let mut sim = sim_elem(sheet(&app, &root));
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        if shows(&mut sim, "Close without opening") {
            said = true;
            let _ = sim.simulate(iced_test::simulator::click());
            assert!(matches!(
                sent_by(sim).as_slice(),
                [Message::Project(ProjectMsg::ConsentDenied(r))] if *r == root
            ));
            break;
        }
    }
    assert!(said, "the × does not say it closes without opening");
}

/// Every question's Allow is drawn disabled until it can have been read:
/// a click on it sends nothing; its decline is pressed at once.
#[test]
fn an_unread_questions_allow_sends_nothing() {
    let root = PathBuf::from("/nonexistent/clew-ui-unread");
    let sim = sim_elem(open_sheet(&root, false));
    assert!(click(sim, "Open").is_empty());
    let sim = sim_elem(open_sheet(&root, true));
    assert!(matches!(
        click(sim, "Open").as_slice(),
        [Message::Project(ProjectMsg::ConsentAllowed(r))] if *r == root
    ));
    // A first open's Open without setup opens the project too, with nothing set
    // up: an answer as Open is, pressed only once it can have been read.
    let sim = sim_elem(open_sheet(&root, false));
    assert!(click(sim, "Open without setup").is_empty());
    let sim = sim_elem(open_sheet(&root, true));
    assert!(matches!(
        click(sim, "Open without setup").as_slice(),
        [Message::Project(ProjectMsg::OpenWithoutSetup(r))] if *r == root
    ));
    let pending = crate::PendingLspCommand {
        root: root.clone(),
        host: None,
        language: "rust".into(),
        command: Some(root.join("run.sh")),
        args: Vec::new(),
        server_name: "rust-analyzer".into(),
        version: "x".into(),
        fingerprint: "fp".into(),
        init_options: None,
    };
    let sim = sim_elem(super::lsp_command_modal(&pending, 4, 0, false));
    assert!(click(sim, "Run it").is_empty());
    let sim = sim_elem(super::lsp_command_modal(&pending, 4, 0, false));
    assert!(matches!(
        click(sim, "Don't run").as_slice(),
        [Message::Lsp(crate::LspMsg::CommandDismissed(4))]
    ));
    let target = port_2222_target();
    let key = scanned_key();
    let sim = sim_elem(super::connect::trust_host_prompt(&target, &key, false));
    assert!(click(sim, "Trust and connect").is_empty());
    let sim = sim_elem(super::connect::host_key_changed_prompt(
        &target, "changed", "host", false,
    ));
    assert!(click(sim, "Forget the old key").is_empty());
    let sim = sim_elem(super::connect::host_key_changed_prompt(
        &target, "changed", "host", true,
    ));
    assert!(matches!(
        click(sim, "Forget the old key").as_slice(),
        [Message::Connect(ConnectMsg::ForgetHostKey { host })] if host == "host"
    ));
    let approval = crate::app::model::Approval {
        key: crate::app::model::ApprovalKey::Mcp { call: 3 },
        mark: None,
        title: "run it".into(),
        detail: String::new(),
        options: vec![
            crate::app::model::ApprovalOption {
                id: "once".into(),
                label: "Allow once".into(),
                allows: true,
                always: false,
            },
            crate::app::model::ApprovalOption {
                id: "deny".into(),
                label: "Deny".into(),
                allows: false,
                always: false,
            },
        ],
    };
    let sim = sim_elem(super::panels::approval_card(9, &approval, false, 200.0, 0));
    assert!(click(sim, "Allow once").is_empty());
    let sim = sim_elem(super::panels::approval_card(9, &approval, false, 200.0, 0));
    assert!(matches!(
        click(sim, "Deny").as_slice(),
        [Message::Ask(AskMsg::Approve { stream: 9, option, .. })] if option == "deny"
    ));
}

/// A question said rather than typed is marked "Spoken" over its bubble; a
/// typed one is not.
#[test]
fn a_spoken_question_is_marked_said() {
    let mut app = reader_app();
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 1,
        question: "where is the origin?".into(),
        spoken: true,
        ..Default::default()
    });
    {
        let mut sim = sim_elem(super::ask_panel(&app, 560.0));
        assert!(shows(&mut sim, "where is the origin?"));
        assert!(shows(&mut sim, "Spoken"));
    }
    app.proj.ask_turns[0].spoken = false;
    let mut sim = sim_elem(super::ask_panel(&app, 560.0));
    assert!(!shows(&mut sim, "Spoken"));
}

/// The composer has one button, at its end: while an answer comes in, with
/// nothing typed it stops the answer, and with something typed it queues
/// that; at rest it asks. A Stop of its own beside the field said the same
/// thing in another place, and moved the field as it came and went.
#[test]
fn the_composers_one_button_stops_queues_or_asks() {
    let size = Size::new(800.0, 560.0);
    let press = |app: &App| -> Vec<Message> {
        crate::app::tests::isolated_data_dir();
        crate::fonts::load();
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            size,
            super::panels::ask_panel(app, size.height),
        );
        // The composer's last button, at its foot.
        sim.point_at(Point::new(
            size.width - super::COMPOSER_PAD.right - super::ROUND_BUTTON / 2.0,
            size.height - super::COMPOSER_PAD.bottom - super::ROUND_BUTTON / 2.0,
        ));
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
    };
    let mut app = reader_app();
    app.proj.asking = true;
    assert!(
        !shows(
            &mut sim_elem(super::panels::ask_panel(&app, size.height)),
            "Stop"
        ),
        "no Stop of its own"
    );
    assert!(matches!(
        press(&app).as_slice(),
        [Message::Ask(AskMsg::Stop)]
    ));
    app.proj.ask_input = "and then?".into();
    assert!(matches!(
        press(&app).as_slice(),
        [Message::Ask(AskMsg::Submit)]
    ));
    app.proj.asking = false;
    assert!(matches!(
        press(&app).as_slice(),
        [Message::Ask(AskMsg::Submit)]
    ));
}

/// A field of the Connect form keeps the keyboard while what comes before
/// the form changes — an error shown by the Enter that tried to connect,
/// a host saved from another window: typed on, it is still that field.
#[test]
fn a_connect_field_keeps_the_keyboard_as_the_form_s_head_changes() {
    use iced_test::selector::{Candidate, Selector};
    let app = reader_app();
    let form = crate::ConnectUi::default();
    let size = Size::new(560.0, 700.0);
    let mut renderer = renderer();
    let mut ui = UserInterface::build(
        super::connect::connect_picker(&app, &form, None),
        size,
        Cache::default(),
        &mut renderer,
    );
    let mut find = (|c: Candidate<'_>| match c {
        Candidate::Text {
            content: "User",
            visible_bounds,
            ..
        } => visible_bounds,
        _ => None,
    })
    .find();
    ui.operate(&renderer, &mut black_box(&mut find));
    let user = match Operation::finish(&find) {
        Outcome::Some(Some(at)) => at,
        other => panic!("the User field is not on screen: {other:?}"),
    };
    // Its input, under its label.
    let at = mouse::Cursor::Available(Point::new(user.x + 20.0, user.y + user.height + 14.0));
    let mut sent = Vec::new();
    let _ = ui.update(
        &[
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
        ],
        at,
        &mut renderer,
        &mut clipboard::Null,
        &mut sent,
    );
    let cache = ui.into_cache();
    // Enter showed an error by Connect; typed on.
    let mut ui = UserInterface::build(
        super::connect::connect_picker(&app, &form, Some("Host and user are required.")),
        size,
        cache,
        &mut renderer,
    );
    let typed = Event::Keyboard(keyboard::Event::KeyPressed {
        key: keyboard::Key::Character("r".into()),
        modified_key: keyboard::Key::Character("r".into()),
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::empty(),
        text: Some("r".into()),
        repeat: false,
    });
    let mut sent = Vec::new();
    let _ = ui.update(
        &[typed],
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut clipboard::Null,
        &mut sent,
    );
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Connect(ConnectMsg::Field(crate::ConnectField::User, typed))] if typed == "r"
        ),
        "{sent:?}"
    );
}

/// One runtime turn of the Ask panel alone, at its default size, over
/// `cache`: `events` delivered with the pointer at `cursor`, then the
/// conversation scrolled to its end, as each answer token and tool call has
/// it (`ask.rs`), and what is found then — the visible bounds of the text
/// `label`, and the widget with the focus.
fn ask_panel_turn(
    app: &App,
    cache: Cache,
    renderer: &mut iced::Renderer,
    events: (&[Event], mouse::Cursor),
    label: &str,
) -> (Cache, Option<Rectangle>, Option<Id>) {
    panel_turn(
        super::panels::ask_panel,
        app,
        cache,
        renderer,
        events,
        label,
    )
}

/// [`ask_panel_turn`] with the panel `panel` builds — the large window's,
/// or the card's fitted to its conversation.
fn panel_turn(
    panel: for<'a> fn(&'a App, f32) -> Element<'a, Message>,
    app: &App,
    cache: Cache,
    renderer: &mut iced::Renderer,
    (events, cursor): (&[Event], mouse::Cursor),
    label: &str,
) -> (Cache, Option<Rectangle>, Option<Id>) {
    use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, scroll_to};
    use iced_test::selector::{Candidate, Selector};
    let size = Size::new(800.0, app.bottom_height);
    let mut ui = UserInterface::build(panel(app, size.height), size, cache, renderer);
    let mut messages = Vec::new();
    let _ = ui.update(
        events,
        cursor,
        renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    let end = AbsoluteOffset {
        x: Some(0.0),
        y: Some(f32::MAX),
    };
    let _ = run_operation::<()>(&mut ui, renderer, scroll_to(super::ask_scroll_id(), end));
    let wanted = label.to_string();
    let mut find = (move |c: Candidate<'_>| match c {
        Candidate::Text {
            content,
            visible_bounds,
            ..
        } if content == wanted => visible_bounds,
        _ => None,
    })
    .find();
    ui.operate(renderer, &mut black_box(&mut find));
    let found = match Operation::finish(&find) {
        Outcome::Some(found) => found,
        _ => None,
    };
    let focused = run_operation(&mut ui, renderer, find_focused());
    (ui.into_cache(), found, focused)
}

/// The approval card is asked above the conversation, from its own top,
/// its answers in view below what scrolls: its turn growing — steps, plan
/// entries, its answer, each scrolling the conversation —, more cards
/// coming and its arguments scrolled move none of its answers; the next
/// card starts from its own top; and nothing coming or going in the panel
/// takes the conversation's scroll or the input's focus.
#[test]
fn an_approval_card_stays_put_while_its_turn_grows() {
    use crate::app::model::{AgentStep, Approval, ApprovalKey, ApprovalOption, AskTurn, StepState};
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    // Arguments longer than the card shows: they scroll.
    let card = |call| Approval {
        key: ApprovalKey::Mcp { call },
        mark: None,
        title: format!("run {call}"),
        detail: (0..30).map(|i| format!("arg {i}\n")).collect(),
        options: vec![ApprovalOption {
            id: "once".into(),
            label: "Allow once".into(),
            allows: true,
            always: false,
        }],
    };
    app.proj.ask_turns.push(AskTurn {
        stream: 9,
        question: "why?".into(),
        streaming: true,
        answer_md: "so far ".repeat(2000),
        ..AskTurn::default()
    });
    let mut renderer = renderer();
    let mut cache = {
        let mut ui = UserInterface::build(
            super::panels::ask_panel(&app, app.bottom_height),
            Size::new(800.0, app.bottom_height),
            Cache::default(),
            &mut renderer,
        );
        let _ = run_operation::<()>(
            &mut ui,
            &renderer,
            iced::advanced::widget::operation::focusable::focus(super::ask_input_id()),
        );
        ui.into_cache()
    };
    let input = Some(super::ask_input_id());
    let still: (&[Event], mouse::Cursor) = (&[], mouse::Cursor::Unavailable);
    let mut turn = |app: &App, events: (&[Event], mouse::Cursor), label: &str| {
        let (next, found, focused) = ask_panel_turn(
            app,
            std::mem::take(&mut cache),
            &mut renderer,
            events,
            label,
        );
        cache = next;
        assert_eq!(focused, input, "the input lost the focus");
        found
    };
    // Read to the end of the answer so far.
    let _ = turn(&app, still, "Allow once");
    let _ = turn(&app, still, "Allow once");

    app.proj.ask_turns[0].extras.approvals.push(card(1));
    let title = turn(&app, still, "run 1").expect("the card shows from its top");
    let allow = turn(&app, still, "Allow once").expect("its answers show");
    assert_eq!(turn(&app, still, "run 1"), Some(title));

    // More cards, steps, plan entries and answer: the card stays put.
    app.proj.ask_turns[0].extras.approvals.push(card(2));
    assert_eq!(turn(&app, still, "Allow once"), Some(allow));
    assert!(turn(&app, still, "1 more waiting after this one").is_some());
    assert_eq!(turn(&app, still, "run 2"), None, "one card at a time");
    let grown = &mut app.proj.ask_turns[0];
    for i in 0..40 {
        grown.steps.push(AgentStep {
            tool: "read".into(),
            title: format!("Read file {i}.rs"),
            refs: Vec::new(),
            state: StepState::Done,
        });
        grown.extras.plan.push(clew_core::acp::PlanEntry {
            content: format!("step {i}"),
            status: "pending".into(),
        });
    }
    grown.answer_md.push_str(&"more ".repeat(400));
    assert_eq!(turn(&app, still, "Allow once"), Some(allow));
    assert_eq!(turn(&app, still, "run 1"), Some(title));

    // Its arguments read to their end: the answers stay where they were.
    let over_title = mouse::Cursor::Available(title.center());
    let _ = turn(&app, (&wheel_by(0.0, 2000.0), over_title), "Allow once");
    assert_eq!(turn(&app, still, "run 1"), None, "scrolled out of view");
    assert_eq!(turn(&app, still, "Allow once"), Some(allow));

    // The next card, when the first is answered, from its own top.
    app.proj.ask_turns[0].extras.approvals.remove(0);
    let next = turn(&app, still, "run 2").expect("the next card from its top");
    assert_eq!(next.position(), title.position());
    assert_eq!(turn(&app, still, "Allow once"), Some(allow));

    // Rows coming and going around the input keep its focus.
    app.proj.ask_pins.push(crate::app::model::AskPin {
        rel: "src/a.rs".into(),
        file: PathBuf::from("/nonexistent/src/a.rs"),
        line: 3,
        code: "fn a() {}".into(),
    });
    let _ = turn(&app, still, "Allow once");
    app.acp_agents = vec![clew_core::acp::AgentConfig {
        name: "fake".into(),
        launch: clew_core::linerpc::Launch::default(),
        share_mcp: false,
    }];
    let _ = turn(&app, still, "Allow once");
    // The ACP session's settings, once it offers some.
    let mut link = crate::app::integrations::AcpLink::new("fake".into(), "Fake".into());
    link.options = vec![clew_core::acp::ConfigOption {
        id: "mode".into(),
        name: "Mode".into(),
        category: Some("mode".into()),
        current: "ask".into(),
        choices: vec![("ask".into(), "Ask".into()), ("code".into(), "Code".into())],
    }];
    app.proj.acp = Some(link);
    app.ask_agent = Some("fake".into());
    assert!(turn(&app, still, "Mode:").is_some(), "its settings show");
    app.proj.acp = None;
    app.ask_agent = None;
    let _ = turn(&app, still, "Allow once");
    app.proj.ask_pins.clear();
    app.acp_agents.clear();
    let _ = turn(&app, still, "Allow once");
    app.proj.ask_turns[0].extras.approvals.clear();
    assert_eq!(turn(&app, still, "run 2"), None);
    app.proj.ask_turns.clear();
    let _ = turn(&app, still, "Allow once");
}

/// The card fitted to its conversation holds the conversation's height
/// while an approval is asked: steps and words arriving over it, and more
/// cards coming after it, move none of its answers — though fitted, the
/// card grows with what it holds.
#[test]
fn a_fitted_cards_approval_stays_put_while_its_turn_grows() {
    use crate::app::model::{AgentStep, Approval, ApprovalKey, ApprovalOption, AskTurn, StepState};
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    app.bottom_height = 560.0;
    let card = |call| Approval {
        key: ApprovalKey::Mcp { call },
        mark: None,
        title: format!("run {call}"),
        detail: "x".into(),
        options: vec![ApprovalOption {
            id: "once".into(),
            label: "Allow once".into(),
            allows: true,
            always: false,
        }],
    };
    app.proj.ask_turns.push(AskTurn {
        stream: 9,
        question: "why?".into(),
        streaming: true,
        answer_md: "so far".into(),
        ..AskTurn::default()
    });
    let mut renderer = renderer();
    let mut cache = Cache::default();
    let still: (&[Event], mouse::Cursor) = (&[], mouse::Cursor::Unavailable);
    let mut turn = |app: &App, label: &str| {
        let (next, found, _) = panel_turn(
            super::panels::ask_panel_fitted,
            app,
            std::mem::take(&mut cache),
            &mut renderer,
            still,
            label,
        );
        cache = next;
        found
    };
    app.proj.ask_turns[0].extras.approvals.push(card(1));
    let _ = turn(&app, "Allow once");
    let allow = turn(&app, "Allow once").expect("its answers show");

    // Steps and words arrive over it; one more card comes after it.
    let grown = &mut app.proj.ask_turns[0];
    for i in 0..30 {
        grown.steps.push(AgentStep {
            tool: "read".into(),
            title: format!("read src/{i}.rs"),
            refs: Vec::new(),
            state: StepState::Done,
        });
    }
    grown.answer_md.push_str(&" more".repeat(300));
    assert_eq!(turn(&app, "Allow once"), Some(allow));
    app.proj.ask_turns[0].extras.approvals.push(card(2));
    assert_eq!(turn(&app, "Allow once"), Some(allow));
    assert!(turn(&app, "1 more waiting after this one").is_some());

    // Answered, the card lets the conversation grow again.
    app.proj.ask_turns[0].extras.approvals.clear();
    assert_eq!(turn(&app, "Allow once"), None);
}

/// A question's Allow counts once its answers have been in view for the
/// delay, where they are now (`ui::placed`): the Ask card moved under them
/// (the window made shorter, its corner up) moves them, and a card too low
/// for them hides them — each waits again. And a hover's peek over the
/// window counts as over the card.
#[test]
fn a_question_moved_or_out_of_view_waits_again() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption, AskTurn, Question, TurnExtras};
    let mut app = reader_app();
    let delay = std::time::Duration::from_secs(5);
    app.asking.delay = delay;
    app.ask_view = crate::AskView::Compact;
    shorter(&mut app, 100.0);
    app.proj.ask_turns.push(AskTurn {
        stream: 9,
        question: "why?".into(),
        streaming: true,
        extras: TurnExtras {
            approvals: vec![Approval {
                key: ApprovalKey::Mcp { call: 1 },
                mark: None,
                title: "run it".into(),
                detail: "a: 1".into(),
                options: vec![ApprovalOption {
                    id: "once".into(),
                    label: "Allow once".into(),
                    allows: true,
                    always: false,
                }],
            }],
            ..TurnExtras::default()
        },
        ..AskTurn::default()
    });
    let card = Question::Approval {
        stream: 9,
        key: ApprovalKey::Mcp { call: 1 },
    };
    let mut renderer = renderer();
    let mut cache = Cache::default();
    // One frame of the window: the placements it reports, fed back as the
    // runtime does.
    let mut frame = |app: &mut App| -> Vec<Option<Rectangle>> {
        let mut ui = UserInterface::build(
            super::view(app),
            Size::new(app.window_width, app.window_height),
            std::mem::take(&mut cache),
            &mut renderer,
        );
        let mut messages = Vec::new();
        let _ = ui.update(
            &redraw(),
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        cache = ui.into_cache();
        let mut placed = Vec::new();
        for message in messages {
            if let Message::Placed { question, place } = &message {
                assert_eq!(question, &card);
                placed.push(*place);
                let _ = app.update(message);
            }
        }
        placed
    };
    // The delay gone by, for the question and where it is.
    let read = |app: &mut App| {
        app.asking.since = app.asking.since.checked_sub(delay).unwrap();
        for p in &mut app.asking.places {
            p.since = p.since.checked_sub(delay).unwrap();
        }
    };
    let _ = app.update(Message::Noop);
    let first = frame(&mut app);
    assert!(matches!(first.as_slice(), [Some(_)]), "{first:?}");
    assert!(!app.may_allow(&card), "unread");
    read(&mut app);
    assert!(app.may_allow(&card));
    assert!(frame(&mut app).is_empty(), "where it was: nothing to say");
    assert!(app.may_allow(&card));

    // The window shorter: the Ask card in its corner moves up, and with it
    // the approval card in it.
    shorter(&mut app, 140.0);
    let _ = app.update(Message::Noop);
    let moved = frame(&mut app);
    assert!(
        matches!(moved.as_slice(), [Some(b)] if Some(*b) != first[0]),
        "{moved:?}"
    );
    assert!(!app.may_allow(&card), "moved: unread where it is");
    read(&mut app);
    assert!(app.may_allow(&card));

    // An Ask card too low for the approval card (the window too short for
    // it): not all of it in view, however long.
    shorter(&mut app, SQUEEZING);
    assert_eq!(frame(&mut app), [None]);
    read(&mut app);
    assert!(!app.may_allow(&card), "out of view");
    shorter(&mut app, 340.0);
    assert!(matches!(frame(&mut app).as_slice(), [Some(_)]));
    assert!(!app.may_allow(&card), "back in view: unread");
    read(&mut app);
    assert!(app.may_allow(&card));

    // A hover's peek over the window: not within reach, until it goes.
    app.proj.hover = Some(crate::app::model::HoverState {
        line: 0,
        col: 0,
        x: 10.0,
        y: 10.0,
        text: Some("fn origin()".into()),
        prepared: Vec::new(),
        summary: None,
        diagnostic: None,
    });
    let _ = app.update(Message::Noop);
    assert!(!app.may_allow(&card), "under the peek");
    app.proj.hover = None;
    let _ = app.update(Message::Noop);
    assert!(!app.may_allow(&card), "uncovered: unread");
    read(&mut app);
    assert!(app.may_allow(&card));

    // A picker's menu open over the window — opened by a press on it, as
    // the user does — hides any question: none is within reach until it
    // goes, read from what is drawn. Taken away with its menu open (the
    // panel collapsed, the agent gone), it holds nothing back.
    let mut link = crate::app::integrations::AcpLink::new("fake".into(), "Fake".into());
    link.options = vec![clew_core::acp::ConfigOption {
        id: "mode".into(),
        name: "Mode".into(),
        category: Some("mode".into()),
        current: "ask".into(),
        choices: vec![("ask".into(), "Ask".into()), ("code".into(), "Code".into())],
    }];
    app.proj.acp = Some(link);
    app.ask_agent = Some("fake".into());
    let mut renderer = self::renderer();
    let mut cache = Cache::default();
    // One frame of the window, `events` at `cursor`: what it reported, fed
    // back as the runtime does, and where `label` is.
    let mut step = |app: &mut App, events: &[Event], cursor: mouse::Cursor, label: &str| {
        use iced_test::selector::{Candidate, Selector};
        let mut ui = UserInterface::build(
            super::view(app),
            Size::new(app.window_width, app.window_height),
            std::mem::take(&mut cache),
            &mut renderer,
        );
        let mut messages = Vec::new();
        let _ = ui.update(
            events,
            cursor,
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        let wanted = label.to_string();
        let mut find = (move |c: Candidate<'_>| match c {
            Candidate::Text {
                content,
                visible_bounds,
                ..
            } if content == wanted => visible_bounds,
            _ => None,
        })
        .find();
        ui.operate(&renderer, &mut black_box(&mut find));
        let found = match Operation::finish(&find) {
            Outcome::Some(found) => found,
            _ => None,
        };
        cache = ui.into_cache();
        let mut overlay = Vec::new();
        for message in messages {
            match message {
                Message::OverlayOpen(open) => {
                    overlay.push(open);
                    let _ = app.update(message);
                }
                // A drop-down's own: it opens, and closes, by the App.
                Message::Placed { .. } | Message::Picker(_) => {
                    let _ = app.update(message);
                }
                _ => {}
            }
        }
        (found, overlay)
    };
    let nowhere = mouse::Cursor::Unavailable;
    let (label, overlay) = step(&mut app, &redraw(), nowhere, "Mode:");
    assert!(overlay.is_empty(), "no overlay yet: {overlay:?}");
    let label = label.expect("the settings show");
    read(&mut app);
    assert!(app.may_allow(&card));
    // The picker is right of its label.
    let picker = mouse::Cursor::Available(iced::Point::new(
        label.x + label.width + 30.0,
        label.center_y(),
    ));
    let press = [
        Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    let _ = step(&mut app, &press, picker, "Mode:");
    let (_, overlay) = step(&mut app, &redraw(), picker, "Mode:");
    assert_eq!(overlay, [true], "the menu is open");
    assert!(!app.may_allow(&card), "under the menu");
    read(&mut app);
    assert!(!app.may_allow(&card), "under the menu, however long");

    // A modal question coming up over it — which takes every press, so no
    // click could close the menu — closes it: the modal is within reach,
    // and read in its own time.
    let folder = PathBuf::from("/nonexistent/clew-ui-consent");
    let consent = Question::Project(folder.clone());
    app.pending_consent = Some(folder);
    let _ = app.update(Message::Noop);
    let (_, overlay) = step(&mut app, &redraw(), picker, "Mode:");
    let (_, again) = step(&mut app, &redraw(), picker, "Mode:");
    assert_eq!([overlay, again].concat(), [false], "the menu went");
    assert!(!app.may_allow(&consent), "unread");
    read(&mut app);
    assert!(app.may_allow(&consent));
    app.pending_consent = None;
    let _ = app.update(Message::Noop);
    let _ = step(&mut app, &redraw(), picker, "Mode:");
    read(&mut app);
    assert!(app.may_allow(&card));
    let _ = step(&mut app, &press, picker, "Mode:");
    let (_, overlay) = step(&mut app, &redraw(), picker, "Mode:");
    assert_eq!(overlay, [true], "open again");
    // The picker gone with its menu open.
    app.proj.acp = None;
    app.ask_agent = None;
    let (_, overlay) = step(&mut app, &redraw(), picker, "Mode:");
    let (_, again) = step(&mut app, &redraw(), picker, "Mode:");
    assert_eq!([overlay, again].concat(), [false], "the menu went with it");
    assert!(!app.may_allow(&card), "uncovered: unread");
    read(&mut app);
    assert!(app.may_allow(&card));

    // The window moved on the screen, at the same size: where it is in the
    // window says nothing of where it is now. Reported anew, read anew.
    let _ = app.update(Message::Window(crate::WindowMsg::Moved));
    assert!(!app.may_allow(&card), "moved with the window");
    assert!(matches!(frame(&mut app).as_slice(), [Some(_)]));
    assert!(!app.may_allow(&card));
    read(&mut app);
    assert!(app.may_allow(&card));

    // Another card drawn where it was, alike, before the app had the last
    // one's report: it reports for itself.
    let mut renderer = self::renderer();
    let mut cache = Cache::default();
    let mut unheard = |app: &App| -> Vec<Message> {
        let mut ui = UserInterface::build(
            super::view(app),
            Size::new(app.window_width, app.window_height),
            std::mem::take(&mut cache),
            &mut renderer,
        );
        let mut messages = Vec::new();
        let _ = ui.update(
            &redraw(),
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        cache = ui.into_cache();
        messages
    };
    app.asking.places.clear();
    assert!(!unheard(&app).is_empty());
    let next = ApprovalKey::Mcp { call: 2 };
    app.proj.ask_turns[0].extras.approvals[0].key = next;
    let sent = unheard(&app);
    assert!(
        sent.iter().any(|m| matches!(m, Message::Placed { question: Question::Approval { key, .. }, place: Some(_) } if *key == next)),
        "{sent:?}"
    );
}

/// "Yes" said to an approval card allows this call, and "no" declines it:
/// never the answer that allows — or declines — every such call from now
/// on, however the agent orders its options; that one is pressed by its
/// own words alone.
#[test]
fn yes_said_to_an_approval_never_allows_always() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption};
    use crate::ui::heard::Answer;
    let option = |id: &str, label: &str, allows: bool, always: bool| ApprovalOption {
        id: id.into(),
        label: label.into(),
        allows,
        always,
    };
    let approval = Approval {
        key: ApprovalKey::Acp { id: 4 },
        mark: None,
        title: "edit main.rs".into(),
        detail: String::new(),
        // An agent that puts the lasting answers first.
        options: vec![
            option("allow_always", "Always allow", true, true),
            option("allow_once", "Allow", true, false),
            option("reject_always", "Always reject", false, true),
            option("reject_once", "Reject", false, false),
        ],
    };
    let targets =
        crate::ui::heard::gather_of(|| super::panels::approval_card(9, &approval, true, 400.0, 0));
    let answered = |answer: Answer| -> Vec<String> {
        targets
            .iter()
            .filter(|t| t.answer == Some(answer))
            .map(|t| match &t.message {
                Message::Ask(AskMsg::Approve { option, .. }) => option.clone(),
                other => panic!("{other:?}"),
            })
            .collect()
    };
    assert_eq!(answered(Answer::Yes), ["allow_once"]);
    assert_eq!(answered(Answer::No), ["reject_once"]);
    assert!(
        targets
            .iter()
            .any(|t| t.title == "Always allow" && t.answer.is_none()),
        "the lasting answer is pressed by its words"
    );
}

/// An agent's answers, however many, stay within the card's reach: a few
/// of each kind at a time — a way to decline always among them — the rest
/// a page on, where the card is read anew. And a card coming up in an Ask
/// card too low for it opens the Ask window large, where it fits, once.
#[test]
fn many_answers_or_a_low_panel_leave_the_card_answerable() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption, AskTurn, Question, TurnExtras};
    let option = |i: usize, allows: bool| ApprovalOption {
        id: format!("{}{i}", if allows { "yes" } else { "no" }),
        label: format!("{} {i}", if allows { "Allow" } else { "Deny" }),
        allows,
        always: false,
    };
    let page = |options: &[ApprovalOption], page| -> (Vec<String>, usize) {
        let (shown, pages) = super::panels::shown_answers(options, page);
        (shown.into_iter().map(|o| o.id.clone()).collect(), pages)
    };
    let mut options: Vec<ApprovalOption> = (0..8).map(|i| option(i, true)).collect();
    options.extend((0..8).map(|i| option(i, false)));
    assert_eq!(
        page(&options, 0),
        (
            ["yes0", "yes1", "yes2", "no0", "no1", "no2"]
                .map(String::from)
                .to_vec(),
            3
        )
    );
    assert_eq!(
        page(&options, 1).0,
        ["yes3", "yes4", "yes5", "no3", "no4", "no5"]
    );
    assert_eq!(page(&options, 2).0, ["yes6", "yes7", "no6", "no7"]);
    assert_eq!(page(&options, 3), page(&options, 0), "round again");
    // Fewer ways to decline than to allow: one on every page all the same.
    let mut few: Vec<ApprovalOption> = vec![option(0, true), option(0, false)];
    few.extend((1..7).map(|i| option(i, true)));
    assert_eq!(
        page(&few, 0),
        (
            ["yes0", "no0", "yes1", "yes2"].map(String::from).to_vec(),
            3
        )
    );
    assert_eq!(page(&few, 1).0, ["no0", "yes3", "yes4", "yes5"]);
    assert_eq!(page(&few, 2).0, ["no0", "yes6"]);
    // A few, all on one page.
    assert_eq!(
        page(&few[..3], 0),
        (["yes0", "no0", "yes1"].map(String::from).to_vec(), 1)
    );
    let approval = Approval {
        key: ApprovalKey::Mcp { call: 1 },
        mark: None,
        title: "run it".into(),
        detail: String::new(),
        options,
    };
    let mut sim = sim_elem(super::panels::approval_card(9, &approval, true, 200.0, 0));
    assert!(text_at(&mut sim, |t| t == "Allow 3", 0).is_none());
    assert!(text_at(&mut sim, |t| t == "Deny 2", 0).is_some());
    let sim = sim_elem(super::panels::approval_card(9, &approval, true, 200.0, 0));
    assert!(matches!(
        click(sim, "More answers (1 of 3)").as_slice(),
        [Message::Ask(AskMsg::AnswersPage {
            stream: 9,
            page: 1,
            ..
        })]
    ));
    let sim = sim_elem(super::panels::approval_card(9, &approval, true, 200.0, 2));
    assert!(matches!(
        click(sim, "More answers (3 of 3)").as_slice(),
        [Message::Ask(AskMsg::AnswersPage {
            stream: 9,
            page: 0,
            ..
        })]
    ));
    let mut sim = sim_elem(super::panels::approval_card(9, &approval, true, 200.0, 1));
    assert!(text_at(&mut sim, |t| t == "Allow 3", 0).is_some());
    assert!(text_at(&mut sim, |t| t == "Allow 0", 0).is_none());

    // In an Ask card too low for it — a window short for it — drawn, and
    // found squeezed, it opens the Ask window large, where it fits (wider,
    // its answers in fewer rows), and is answered there once read.
    let squeezing = squeezed_in_the_card_only(&approval);
    let mut app = reader_app();
    let delay = std::time::Duration::from_secs(5);
    app.asking.delay = delay;
    app.ask_view = crate::AskView::Compact;
    shorter(&mut app, squeezing);
    app.proj.ask_turns.push(AskTurn {
        stream: 9,
        question: "why?".into(),
        streaming: true,
        extras: TurnExtras {
            approvals: vec![approval],
            ..TurnExtras::default()
        },
        ..AskTurn::default()
    });
    let card = |call| Question::Approval {
        stream: 9,
        key: ApprovalKey::Mcp { call },
    };
    let mut renderer = renderer();
    let mut cache = Cache::default();
    let mut frame = |app: &mut App| -> Vec<Option<Rectangle>> {
        let mut ui = UserInterface::build(
            super::view(app),
            Size::new(app.window_width, app.window_height),
            std::mem::take(&mut cache),
            &mut renderer,
        );
        let mut sent = Vec::new();
        let _ = ui.update(
            &redraw(),
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        cache = ui.into_cache();
        let mut placed = Vec::new();
        for message in sent {
            if let Message::Placed { place, .. } = &message {
                placed.push(*place);
            }
            let _ = app.update(message);
        }
        placed
    };
    let read = |app: &mut App| {
        app.asking.since = app.asking.since.checked_sub(delay).unwrap();
        for p in &mut app.asking.places {
            p.since = p.since.checked_sub(delay).unwrap();
        }
    };
    let _ = app.update(Message::Noop);
    assert_eq!(frame(&mut app), [None], "squeezed in the card");
    assert_eq!(app.ask_view, crate::AskView::Expanded);
    assert!(
        matches!(frame(&mut app).as_slice(), [Some(_)]),
        "in view, large"
    );
    read(&mut app);
    assert!(app.may_allow(&card(1)), "answerable there");
    // Turned a page on: other answers under the pointer, read anew — and
    // there, the page it shows, answerable once read.
    let _ = app.update(Message::Ask(AskMsg::AnswersPage {
        stream: 9,
        key: ApprovalKey::Mcp { call: 1 },
        page: 1,
    }));
    assert!(!app.may_allow(&card(1)), "a page on: unread");
    {
        let mut sim = sim_of(&app);
        assert!(text_at(&mut sim, |t| t == "Allow 3", 0).is_some());
        assert!(text_at(&mut sim, |t| t == "Allow 0", 0).is_none());
    }
    assert!(
        matches!(frame(&mut app).as_slice(), [Some(_)]),
        "placed anew"
    );
    read(&mut app);
    assert!(app.may_allow(&card(1)), "read on its page");

    // Made small again by the user, it stays so.
    let _ = app.update(Message::Ask(AskMsg::Shrink));
    assert_eq!(frame(&mut app), [None]);
    assert_eq!(app.ask_view, crate::AskView::Compact);
    // Another card, squeezed when first drawn: made large for, once — and
    // on its own first page, not the one the last was turned to.
    app.proj.ask_turns[0].extras.approvals[0].key = ApprovalKey::Mcp { call: 2 };
    let _ = app.update(Message::Noop);
    assert_eq!(frame(&mut app), [None]);
    assert_eq!(app.ask_view, crate::AskView::Expanded);
    assert!(text_at(&mut sim_of(&app), |t| t == "Allow 0", 0).is_some());
    // One that fits when first drawn moves nothing — nor does the user's
    // own resize of the window squeezing it after.
    let _ = app.update(Message::Ask(AskMsg::Shrink));
    shorter(&mut app, 120.0);
    app.proj.ask_turns[0].extras.approvals[0].key = ApprovalKey::Mcp { call: 3 };
    let _ = app.update(Message::Noop);
    assert!(matches!(frame(&mut app).as_slice(), [Some(_)]));
    assert_eq!(app.ask_view, crate::AskView::Compact);
    shorter(&mut app, squeezing);
    assert_eq!(frame(&mut app), [None], "squeezed by the user");
    assert_eq!(app.ask_view, crate::AskView::Compact, "and left so");
    // Reported again from nothing (the window moved): still left so.
    let _ = app.update(Message::Window(crate::WindowMsg::Moved));
    assert!(app.asking.places.is_empty());
    assert_eq!(frame(&mut app), [None]);
    assert_eq!(app.ask_view, crate::AskView::Compact);
    let _ = card;
}

/// How much shorter than [`WINDOW`] a window is whose Ask card, in its
/// corner, is too low for an approval card's answers.
const SQUEEZING: f32 = 620.0;

/// The window `by` shorter than [`WINDOW`]: the Ask card in its corner
/// with that much less room.
fn shorter(app: &mut App, by: f32) {
    app.window_height = WINDOW.height - by;
}

/// How much shorter than [`WINDOW`] the window is when the Ask card in it
/// is too low for `approval`'s first page of answers and the large Ask
/// window — wider, its answers in fewer rows — is not.
fn squeezed_in_the_card_only(approval: &crate::app::model::Approval) -> f32 {
    use crate::app::model::{AskTurn, TurnExtras};
    let fits = |by: f32, view| {
        let mut app = reader_app();
        shorter(&mut app, by);
        app.ask_view = view;
        app.proj.ask_turns.push(AskTurn {
            stream: 9,
            question: "why?".into(),
            streaming: true,
            extras: TurnExtras {
                approvals: vec![approval.clone()],
                ..TurnExtras::default()
            },
            ..AskTurn::default()
        });
        let _ = app.update(Message::Noop);
        let mut renderer = renderer();
        let size = Size::new(app.window_width, app.window_height);
        let mut ui = UserInterface::build(super::view(&app), size, Cache::default(), &mut renderer);
        let mut sent = Vec::new();
        let _ = ui.update(
            &redraw(),
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        sent.iter()
            .any(|m| matches!(m, Message::Placed { place: Some(_), .. }))
    };
    (300..700)
        .step_by(4)
        .map(|by| by as f32)
        .find(|&by| !fits(by, crate::AskView::Compact) && fits(by, crate::AskView::Expanded))
        .expect("precondition: a window the card is too low in and the large window is not")
}

/// A page of answers taller than the first — its labels running over more
/// rows — in an Ask card the first page fitted: drawn, and found squeezed,
/// it opens the Ask window large, as a card come up does.
#[test]
fn a_page_of_answers_too_tall_for_the_panel_opens_it() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption, AskTurn, TurnExtras};
    let option = |id: String, label: String, allows: bool| ApprovalOption {
        id,
        label,
        allows,
        always: false,
    };
    let mut options: Vec<ApprovalOption> = (0..3)
        .map(|i| option(format!("yes{i}"), format!("Allow {i}"), true))
        .collect();
    options.extend((3..6).map(|i| {
        let label = format!("Allow {i}, {}", "and so on and so forth ".repeat(8));
        option(format!("yes{i}"), label, true)
    }));
    options.push(option("no".into(), "Deny".into(), false));
    // In a window `height` shorter than the test's: where the card was
    // placed on its first page, then on its second, and the Ask window's
    // size after.
    let at = |height: f32| -> (Option<Rectangle>, Option<Rectangle>, crate::AskView) {
        let mut app = reader_app();
        app.ask_view = crate::AskView::Compact;
        shorter(&mut app, height);
        app.proj.ask_turns.push(AskTurn {
            stream: 9,
            question: "why?".into(),
            streaming: true,
            extras: TurnExtras {
                approvals: vec![Approval {
                    key: ApprovalKey::Mcp { call: 1 },
                    mark: None,
                    title: "run it".into(),
                    detail: String::new(),
                    options: options.clone(),
                }],
                ..TurnExtras::default()
            },
            ..AskTurn::default()
        });
        let _ = app.update(Message::Noop);
        let mut renderer = renderer();
        let mut cache = Cache::default();
        let mut frame = |app: &mut App| -> Option<Option<Rectangle>> {
            let mut ui = UserInterface::build(
                super::view(app),
                Size::new(app.window_width, app.window_height),
                std::mem::take(&mut cache),
                &mut renderer,
            );
            let mut sent = Vec::new();
            let _ = ui.update(
                &redraw(),
                mouse::Cursor::Unavailable,
                &mut renderer,
                &mut clipboard::Null,
                &mut sent,
            );
            cache = ui.into_cache();
            let mut placed = None;
            for message in sent {
                if let Message::Placed { place, .. } = &message {
                    placed = Some(*place);
                }
                let _ = app.update(message);
            }
            placed
        };
        let first = frame(&mut app).flatten();
        let _ = app.update(Message::Ask(AskMsg::AnswersPage {
            stream: 9,
            key: ApprovalKey::Mcp { call: 1 },
            page: 1,
        }));
        let second = frame(&mut app).expect("placed anew");
        (first, second, app.ask_view)
    };
    let height = (300..680)
        .step_by(5)
        .map(|h| h as f32)
        .find(|&h| {
            let (first, second, _) = at(h);
            first.is_some() && second.is_none()
        })
        .expect("precondition: a card the first page fits and the second does not");
    assert_eq!(at(height).2, crate::AskView::Expanded);
}

/// The redraw that enables an Allow once its delay is over comes once for
/// a stream of pointer moves over its question, when the last is read
/// (`App::wake_after`): not once each.
#[test]
fn a_stream_of_moves_wakes_the_window_once() {
    use crate::app::model::{ApprovalKey, Placement, Question};
    let mut app = reader_app();
    app.asking.delay = std::time::Duration::from_millis(80);
    let card = Question::Approval {
        stream: 9,
        key: ApprovalKey::Mcp { call: 1 },
    };
    app.asking.places.push(Placement {
        question: card.clone(),
        place: Some(Rectangle::new(
            iced::Point::new(0.0, 0.0),
            Size::new(10.0, 10.0),
        )),
        since: std::time::Instant::now(),
    });
    let first = app.update(Message::Armed(card.clone()));
    assert!(app.asking.wake_waiting);
    let due = app.asking.wake_due.unwrap();
    // Moved again: the latest asked, and no second redraw waiting.
    let second = app.update(Message::Armed(card.clone()));
    assert!(crate::app::tests::run_task(second).is_empty(), "one wake");
    assert!(app.asking.wake_due.unwrap() >= due, "the latest asked");
    assert!(app.asking.wake_waiting);
    // As moves went on for a while: what is due comes after the first wake
    // (a task's wait starts when it is run, here when the test runs it).
    let later = std::time::Instant::now() + std::time::Duration::from_millis(250);
    app.asking.wake_due = Some(later);
    assert!(matches!(
        crate::app::tests::run_task(first).as_slice(),
        [Message::QuestionWake]
    ));
    let again = app.update(Message::QuestionWake);
    assert!(
        app.asking.wake_waiting,
        "waited for again, for what is left"
    );
    assert!(matches!(
        crate::app::tests::run_task(again).as_slice(),
        [Message::QuestionWake]
    ));
    let _ = app.update(Message::QuestionWake);
    assert!(std::time::Instant::now() >= later);
    assert!(!app.asking.wake_waiting && app.asking.wake_due.is_none());
}

/// Where nothing tells the window it moved (Wayland), the pointer moving
/// over a question — onto it, or within it — counts its delay anew, as a
/// move would: a window moved under a resting pointer is seen as no more
/// than that.
#[test]
fn where_moves_go_untold_the_pointer_moving_over_it_counts_anew() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption, AskTurn, Question, TurnExtras};
    let mut app = reader_app();
    let delay = std::time::Duration::from_secs(5);
    app.asking.delay = delay;
    app.arm_on_enter = true;
    app.ask_view = crate::AskView::Compact;
    app.proj.ask_turns.push(AskTurn {
        stream: 9,
        question: "why?".into(),
        streaming: true,
        extras: TurnExtras {
            approvals: vec![Approval {
                key: ApprovalKey::Mcp { call: 1 },
                mark: None,
                title: "run it".into(),
                detail: String::new(),
                options: vec![ApprovalOption {
                    id: "once".into(),
                    label: "Allow once".into(),
                    allows: true,
                    always: false,
                }],
            }],
            ..TurnExtras::default()
        },
        ..AskTurn::default()
    });
    let card = Question::Approval {
        stream: 9,
        key: ApprovalKey::Mcp { call: 1 },
    };
    let _ = app.update(Message::Noop);
    let mut renderer = renderer();
    let mut cache = Cache::default();
    // One frame: the mouse moved to `cursor`, what was reported fed back.
    fn moved_to(
        app: &mut App,
        cache: &mut Cache,
        renderer: &mut iced::Renderer,
        cursor: mouse::Cursor,
    ) -> Vec<Message> {
        let mut ui =
            UserInterface::build(super::view(app), WINDOW, std::mem::take(cache), renderer);
        let mut sent = Vec::new();
        let moved = [Event::Mouse(mouse::Event::CursorMoved {
            position: cursor.position().unwrap_or_default(),
        })];
        let _ = ui.update(&moved, cursor, renderer, &mut clipboard::Null, &mut sent);
        *cache = ui.into_cache();
        for message in sent.clone() {
            let _ = app.update(message);
        }
        sent
    }
    macro_rules! frame {
        ($app:expr, $cursor:expr) => {
            moved_to($app, &mut cache, &mut renderer, $cursor)
        };
    }
    let read = |app: &mut App| {
        app.asking.since = app.asking.since.checked_sub(delay).unwrap();
        for p in &mut app.asking.places {
            p.since = p.since.checked_sub(delay).unwrap();
        }
    };
    let away = mouse::Cursor::Available(iced::Point::new(5.0, 5.0));
    let _ = frame!(&mut app, away);
    let place = app
        .asking
        .places
        .iter()
        .find(|p| p.question == card)
        .and_then(|p| p.place)
        .expect("the card is placed");
    read(&mut app);
    assert!(app.may_allow(&card));
    // The pointer still where it was: nothing to say.
    assert!(
        !frame!(&mut app, away)
            .iter()
            .any(|m| matches!(m, Message::Armed(_)))
    );
    assert!(app.may_allow(&card));
    // Onto it — moved there, or the window moved under it.
    let title = mouse::Cursor::Available(iced::Point::new(place.x + 20.0, place.y + 10.0));
    let sent = frame!(&mut app, title);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Armed(q) if *q == card)),
        "{sent:?}"
    );
    assert!(!app.may_allow(&card), "come onto it: unread");
    // Resting on it: no more.
    read(&mut app);
    assert!(
        !frame!(&mut app, title)
            .iter()
            .any(|m| matches!(m, Message::Armed(_)))
    );
    assert!(app.may_allow(&card));
    // Moved within it — onto the Allow from its title, as a window moved
    // under the pointer resting there does: counted anew too.
    let allow = mouse::Cursor::Available(iced::Point::new(
        place.x + 30.0,
        place.y + place.height - 12.0,
    ));
    let sent = frame!(&mut app, allow);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Armed(q) if *q == card)),
        "{sent:?}"
    );
    assert!(!app.may_allow(&card), "moved within it: unread");
    read(&mut app);
    assert!(app.may_allow(&card));

    // The user's own presses: a finger's tap on the Allow answers, a click
    // on it answers however its pointer wobbles or is dragged (and the next
    // waits); a hold moved onto it, a press and release around a move onto
    // it in one frame, a click on it during a hold of another button begun
    // elsewhere answer nothing first and the next waits — and a hold gone
    // out of the window and back; a drag of the window by the toolbar
    // leaves the arming as it was.
    use iced_test::selector::{Candidate, Selector};
    let mut ui = UserInterface::build(
        super::view(&app),
        WINDOW,
        std::mem::take(&mut cache),
        &mut renderer,
    );
    let mut find = (|c: Candidate<'_>| match c {
        Candidate::Text {
            content: "Allow once",
            visible_bounds,
            ..
        } => visible_bounds,
        _ => None,
    })
    .find();
    ui.operate(&renderer, &mut black_box(&mut find));
    let on_allow = match Operation::finish(&find) {
        Outcome::Some(Some(at)) => at.center(),
        other => panic!("the Allow is not on screen: {other:?}"),
    };
    let on_title = iced::Point::new(place.x + 20.0, place.y + 10.0);
    let mut batch = |events: &[Event], at: iced::Point| -> Vec<Message> {
        let mut sent = Vec::new();
        let _ = ui.update(
            events,
            mouse::Cursor::Available(at),
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        sent
    };
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let release = Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left));
    let moved = |to: iced::Point| Event::Mouse(mouse::Event::CursorMoved { position: to });
    let answered = |sent: &[Message]| {
        sent.iter().position(
            |m| matches!(m, Message::Ask(AskMsg::Approve { option, .. }) if option == "once"),
        )
    };
    let armed = |sent: &[Message]| sent.iter().position(|m| matches!(m, Message::Armed(_)));
    // A finger's tap, the pointer resting on the title: a touch takes the
    // pointer where it lands, and tells no move.
    let _ = batch(&[moved(on_title)], on_title);
    let finger = iced::touch::Finger(1);
    let sent = batch(
        &[
            Event::Touch(iced::touch::Event::FingerPressed {
                id: finger,
                position: on_allow,
            }),
            Event::Touch(iced::touch::Event::FingerLifted {
                id: finger,
                position: on_allow,
            }),
        ],
        on_allow,
    );
    assert!(
        answered(&sent).is_some() && armed(&sent).is_none(),
        "{sent:?}"
    );
    // A mouse click after the tap, the mouse not moved: iced's one cursor
    // is where the finger was, so the click is taken there — where the
    // pointer was not seen to go, counted anew first.
    let sent = batch(&[press.clone(), release.clone()], on_allow);
    assert!(
        matches!(
            (armed(&sent), answered(&sent)),
            (Some(r), a) if a.is_none_or(|a| r < a)
        ),
        "{sent:?}"
    );
    // A click, the pointer resting on the Allow, wobbling on it between
    // press and release.
    let wobble = iced::Point::new(on_allow.x + 2.0, on_allow.y);
    let _ = batch(&[moved(on_allow)], on_allow);
    let sent = batch(std::slice::from_ref(&press), on_allow);
    assert!(armed(&sent).is_none(), "pressed where it rests: {sent:?}");
    let sent = batch(&[moved(wobble), release.clone()], wobble);
    assert!(
        matches!((answered(&sent), armed(&sent)), (Some(a), Some(r)) if a < r),
        "the click answers, the next waits: {sent:?}"
    );
    // Pressed on the Allow, once it counted, and dragged along it — or
    // the window moved under the press — before it is let go of there: the
    // press was the user's own, on it, however far it went; the next waits.
    let dragged = iced::Point::new(on_allow.x + 12.0, on_allow.y);
    let _ = batch(&[moved(on_allow)], on_allow);
    let _ = batch(std::slice::from_ref(&press), on_allow);
    let sent = batch(&[moved(dragged), release.clone()], dragged);
    assert!(
        matches!((answered(&sent), armed(&sent)), (Some(a), Some(r)) if a < r),
        "{sent:?}"
    );
    // A press, a move onto the Allow and a release seen in one frame (the
    // window moved under the press while a frame was late), the pointer
    // where it ended for all of them: where it was pressed counts first.
    let _ = batch(&[moved(on_title)], on_title);
    let sent = batch(&[press.clone(), moved(on_allow), release.clone()], on_allow);
    assert!(
        matches!((armed(&sent), answered(&sent)), (Some(r), Some(a)) if r < a),
        "{sent:?}"
    );
    // Held on the title, moved onto the Allow — the window moving under
    // it alike — and let go: no answer, and the next waits.
    let _ = batch(&[moved(on_title)], on_title);
    let _ = batch(std::slice::from_ref(&press), on_title);
    let sent = batch(&[moved(on_allow)], on_allow);
    assert!(armed(&sent).is_none(), "while held: {sent:?}");
    let sent = batch(std::slice::from_ref(&release), on_allow);
    assert!(
        answered(&sent).is_none() && armed(&sent).is_some(),
        "{sent:?}"
    );
    // Held from the title by another button, and clicked on the Allow
    // there: the press, told where it is, is said first, so the click
    // waits.
    let right = |pressed: bool| {
        Event::Mouse(if pressed {
            mouse::Event::ButtonPressed(mouse::Button::Right)
        } else {
            mouse::Event::ButtonReleased(mouse::Button::Right)
        })
    };
    let _ = batch(&[moved(on_title)], on_title);
    let _ = batch(&[right(true)], on_title);
    let _ = batch(&[moved(on_allow)], on_allow);
    let sent = batch(&[press.clone(), release.clone()], on_allow);
    assert!(
        matches!(
            (armed(&sent), answered(&sent)),
            (Some(r), a) if a.is_none_or(|a| r < a)
        ),
        "{sent:?}"
    );
    let _ = batch(&[right(false)], on_allow);
    // Held on the Allow, the pointer gone from the window, and back onto
    // it — by a move alone, or entering first: counted anew, before the
    // release the Allow still holds for can answer.
    for back in [
        vec![moved(on_allow)],
        vec![Event::Mouse(mouse::Event::CursorEntered), moved(on_allow)],
    ] {
        let _ = batch(&[moved(on_allow)], on_allow);
        let _ = batch(std::slice::from_ref(&press), on_allow);
        let _ = batch(&[Event::Mouse(mouse::Event::CursorLeft)], on_allow);
        let sent = batch(&back, on_allow);
        assert!(armed(&sent).is_some(), "{back:?}: {sent:?}");
        let sent = batch(std::slice::from_ref(&release), on_allow);
        assert!(answered(&sent).is_some(), "the Allow held it: {sent:?}");
    }
    // The window dragged by its toolbar: the press elsewhere, the pointer
    // gone, its release never seen — and back over the card, arming.
    let toolbar = iced::Point::new(400.0, 12.0);
    let _ = batch(&[moved(toolbar)], toolbar);
    let _ = batch(std::slice::from_ref(&press), toolbar);
    let _ = batch(&[Event::Mouse(mouse::Event::CursorLeft)], toolbar);
    let sent = batch(
        &[Event::Mouse(mouse::Event::CursorEntered), moved(on_title)],
        on_title,
    );
    assert!(armed(&sent).is_some(), "arming after the drag: {sent:?}");
    let sent = batch(&[moved(on_allow)], on_allow);
    assert!(armed(&sent).is_some(), "{sent:?}");
    cache = ui.into_cache();

    // Where a move is told (macOS), the pointer moving over it is no news.
    app.arm_on_enter = false;
    let elsewhere = mouse::Cursor::Available(iced::Point::new(place.x + 60.0, place.y + 15.0));
    assert!(
        !frame!(&mut app, elsewhere)
            .iter()
            .any(|m| matches!(m, Message::Armed(_)))
    );
    assert!(app.may_allow(&card));
}

/// Where moves go untold (Wayland), a card that comes up under a pointer
/// resting where it is — the first of a turn, or the next one drawn where
/// the last was answered, its first event a redraw or a scroll — answers
/// its first click once its delay has run: the pointer resting there is
/// not a move onto it. The pointer moving over it after still is.
#[test]
fn a_card_come_up_under_a_resting_pointer_answers_its_first_click() {
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption, AskTurn, Question, TurnExtras};
    use iced_test::selector::{Candidate, Selector};
    let mut app = reader_app();
    let delay = std::time::Duration::from_secs(5);
    app.asking.delay = delay;
    app.arm_on_enter = true;
    app.ask_view = crate::AskView::Compact;
    let approval = |call: u64| Approval {
        key: ApprovalKey::Mcp { call },
        mark: None,
        title: "run it".into(),
        detail: String::new(),
        options: vec![ApprovalOption {
            id: "once".into(),
            label: "Allow once".into(),
            allows: true,
            always: false,
        }],
    };
    app.proj.ask_turns.push(AskTurn {
        stream: 9,
        question: "why?".into(),
        streaming: true,
        extras: TurnExtras {
            approvals: vec![approval(1)],
            ..TurnExtras::default()
        },
        ..AskTurn::default()
    });
    let _ = app.update(Message::Noop);
    let mut renderer = renderer();
    let on_allow = {
        let mut ui =
            UserInterface::build(super::view(&app), WINDOW, Cache::default(), &mut renderer);
        let mut find = (|c: Candidate<'_>| match c {
            Candidate::Text {
                content: "Allow once",
                visible_bounds,
                ..
            } => visible_bounds,
            _ => None,
        })
        .find();
        ui.operate(&renderer, &mut black_box(&mut find));
        match Operation::finish(&find) {
            Outcome::Some(Some(at)) => at.center(),
            other => panic!("the Allow is not on screen: {other:?}"),
        }
    };
    let mut cache = Cache::default();
    // One frame, the pointer at `at`, what was sent fed back.
    let mut frame_at = |app: &mut App, events: &[Event], at: Point| -> Vec<Message> {
        let mut ui = UserInterface::build(
            super::view(app),
            WINDOW,
            std::mem::take(&mut cache),
            &mut renderer,
        );
        let mut sent = Vec::new();
        let _ = ui.update(
            events,
            mouse::Cursor::Available(at),
            &mut renderer,
            &mut clipboard::Null,
            &mut sent,
        );
        cache = ui.into_cache();
        for message in sent.clone() {
            let _ = app.update(message);
        }
        sent
    };
    let read = |app: &mut App| {
        app.asking.since = app.asking.since.checked_sub(delay).unwrap();
        for p in &mut app.asking.places {
            p.since = p.since.checked_sub(delay).unwrap();
        }
    };
    let press = [Event::Mouse(mouse::Event::ButtonPressed(
        mouse::Button::Left,
    ))];
    let release = [Event::Mouse(mouse::Event::ButtonReleased(
        mouse::Button::Left,
    ))];
    let armed = |sent: &[Message]| sent.iter().any(|m| matches!(m, Message::Armed(_)));
    let scroll = [Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1.0 },
    })];
    // Its first event a redraw (the first of a turn, and the next drawn
    // where it was answered), or a scroll that came first.
    for (call, first) in [(1, redraw()), (2, redraw()), (3, scroll)] {
        if call > 1 {
            // Answered, the slot empty a while (the tool running), and the
            // next drawn where it was.
            let _ = frame_at(&mut app, &redraw(), on_allow);
            let turn = app.proj.ask_turns.last_mut().unwrap();
            turn.extras.approvals.push(approval(call));
            let _ = app.update(Message::Noop);
        }
        let card = Question::Approval {
            stream: 9,
            key: ApprovalKey::Mcp { call },
        };
        let _ = frame_at(&mut app, &first, on_allow);
        let _ = frame_at(&mut app, &redraw(), on_allow);
        read(&mut app);
        assert!(app.may_allow(&card), "card {call}: read");
        let sent = frame_at(&mut app, &press, on_allow);
        assert!(!armed(&sent), "card {call}: {sent:?}");
        let sent = frame_at(&mut app, &release, on_allow);
        assert!(
            app.first_approval().is_none(),
            "card {call}: its first click answers: {sent:?}"
        );
    }
    // Come up so, it is still counted anew once the pointer moves over it
    // — the window moved under it.
    let _ = frame_at(&mut app, &redraw(), on_allow);
    let turn = app.proj.ask_turns.last_mut().unwrap();
    turn.extras.approvals.push(approval(4));
    let _ = app.update(Message::Noop);
    let card = Question::Approval {
        stream: 9,
        key: ApprovalKey::Mcp { call: 4 },
    };
    let _ = frame_at(&mut app, &redraw(), on_allow);
    let _ = frame_at(&mut app, &redraw(), on_allow);
    read(&mut app);
    assert!(app.may_allow(&card));
    let shifted = Point::new(on_allow.x + 3.0, on_allow.y);
    let sent = frame_at(
        &mut app,
        &[Event::Mouse(mouse::Event::CursorMoved {
            position: shifted,
        })],
        shifted,
    );
    assert!(armed(&sent), "{sent:?}");
    assert!(!app.may_allow(&card), "moved over: unread");
}

/// A press made on an Allow that counts, held while it stopped counting
/// (its question moved, say) and let go of once it counts again, answers
/// nothing: it is drawn anew as it comes to count (`fresh::allow`). Not
/// let go of in between, the same press answers; and a decline pressed
/// before the Allow counts and let go of after still declines. So for
/// every question's view.
#[test]
fn a_press_held_while_its_allow_stops_counting_answers_nothing() {
    use crate::LspMsg;
    use crate::app::model::{Approval, ApprovalKey, ApprovalOption};
    use iced_test::selector::{Candidate, Selector};
    // `view`, its Allow counting or not, pressed and let go of on the
    // answers labelled `allow` and `decline`.
    /// An answer's label, and what it sends.
    type Answer<'s> = (&'s str, fn(&Message) -> bool);
    fn check<'a>(
        view: impl Fn(bool) -> Element<'a, Message>,
        (allow, allows): Answer<'_>,
        decline: Option<Answer<'_>>,
    ) {
        let mut renderer = renderer();
        let mut cache = Cache::default();
        // One frame, `events` on the answer labelled `label`.
        let mut frame = |ready: bool, label: &str, events: &[Event]| -> Vec<Message> {
            let mut ui = UserInterface::build(
                view(ready),
                WINDOW,
                std::mem::take(&mut cache),
                &mut renderer,
            );
            let mut find = (|c: Candidate<'_>| match c {
                Candidate::Text {
                    content,
                    visible_bounds,
                    ..
                } if content == label => visible_bounds,
                _ => None,
            })
            .find();
            ui.operate(&renderer, &mut black_box(&mut find));
            let at = match Operation::finish(&find) {
                Outcome::Some(Some(at)) => at.center(),
                other => panic!("{label} is not on screen: {other:?}"),
            };
            let mut sent = Vec::new();
            let _ = ui.update(
                events,
                mouse::Cursor::Available(at),
                &mut renderer,
                &mut clipboard::Null,
                &mut sent,
            );
            cache = ui.into_cache();
            sent
        };
        let press = [Event::Mouse(mouse::Event::ButtonPressed(
            mouse::Button::Left,
        ))];
        let release = [Event::Mouse(mouse::Event::ButtonReleased(
            mouse::Button::Left,
        ))];
        let _ = frame(true, allow, &press);
        let _ = frame(false, allow, &[]);
        let sent = frame(true, allow, &release);
        assert!(!sent.iter().any(allows), "{allow}: {sent:?}");
        let _ = frame(true, allow, &press);
        let sent = frame(true, allow, &release);
        assert!(sent.iter().any(allows), "{allow}: {sent:?}");
        if let Some((decline, declines)) = decline {
            let _ = frame(false, decline, &press);
            let sent = frame(true, decline, &release);
            assert!(sent.iter().any(declines), "{decline}: {sent:?}");
        }
    }

    let approval = Approval {
        key: ApprovalKey::Acp { id: 4 },
        mark: None,
        title: "run it".into(),
        detail: String::new(),
        options: vec![
            ApprovalOption {
                id: "once".into(),
                label: "Allow once".into(),
                allows: true,
                always: false,
            },
            ApprovalOption {
                id: "no".into(),
                label: "Deny".into(),
                allows: false,
                always: false,
            },
        ],
    };
    check(
        |ready| super::panels::approval_card(9, &approval, ready, 200.0, 0),
        (
            "Allow once",
            |m| matches!(m, Message::Ask(AskMsg::Approve { option, .. }) if option == "once"),
        ),
        Some((
            "Deny",
            |m| matches!(m, Message::Ask(AskMsg::Approve { option, .. }) if option == "no"),
        )),
    );
    let consent = crate::LspConsent {
        on_path: None,
        language: "rust".into(),
        server_name: "rust-analyzer".into(),
        version: "1".into(),
        provision: crate::LspProvision::Remote {
            describe: "install it".into(),
            consent: "digest".into(),
        },
        dest_dir: PathBuf::new(),
    };
    check(
        |ready| super::lsp_consent_modal(&consent, 7, 0, ready),
        ("Download", |m| {
            matches!(m, Message::Lsp(LspMsg::ConsentAllowed(7)))
        }),
        Some(("Not now", |m| {
            matches!(m, Message::Lsp(LspMsg::ConsentDismissed(7)))
        })),
    );
    let root = PathBuf::from("/nonexistent/clew-ui-allow");
    let pending = crate::PendingLspCommand {
        root: root.clone(),
        host: None,
        language: "rust".into(),
        command: None,
        args: Vec::new(),
        server_name: "rust-analyzer".into(),
        version: "x".into(),
        fingerprint: "fp".into(),
        init_options: None,
    };
    check(
        |ready| super::lsp_command_modal(&pending, 8, 0, ready),
        ("Allow", |m| {
            matches!(m, Message::Lsp(LspMsg::CommandAllowed(8)))
        }),
        Some(("Don't allow", |m| {
            matches!(m, Message::Lsp(LspMsg::CommandDismissed(8)))
        })),
    );
    // A first open's Open and Not now both open the project — Not now with
    // nothing set up — so both are held until the sheet can have been
    // read; not opening it is the ×, or Escape.
    check(
        |ready| open_sheet(&root, ready),
        ("Open", |m| {
            matches!(m, Message::Project(ProjectMsg::ConsentAllowed(_)))
        }),
        None,
    );
    check(
        |ready| open_sheet(&root, ready),
        ("Open without setup", |m| {
            matches!(m, Message::Project(ProjectMsg::OpenWithoutSetup(_)))
        }),
        None,
    );
    let target = port_2222_target();
    let key = scanned_key();
    check(
        |ready| super::connect::trust_host_prompt(&target, &key, ready),
        ("Trust and connect", |m| {
            matches!(m, Message::Connect(ConnectMsg::TrustHost { .. }))
        }),
        Some(("Cancel", |m| {
            matches!(m, Message::Connect(ConnectMsg::TrustCancel))
        })),
    );
    check(
        |ready| super::connect::host_key_changed_prompt(&target, "changed", "host", ready),
        ("Forget the old key", |m| {
            matches!(m, Message::Connect(ConnectMsg::ForgetHostKey { .. }))
        }),
        Some(("Cancel", |m| {
            matches!(m, Message::Connect(ConnectMsg::TrustCancel))
        })),
    );
}

/// Every question is drawn fresh for what it asks (`ui::fresh`): a press
/// held on one's button is not the next one's, wherever it comes up. Its
/// Allow is drawn fresh again as it comes to count or stops
/// (`fresh::allow`).
#[test]
fn every_question_is_drawn_fresh_for_what_it_asks() {
    use super::fresh::keys_in;
    let hash = |what: &dyn Fn(&mut std::collections::hash_map::DefaultHasher)| {
        use std::hash::Hasher;
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        what(&mut hasher);
        hasher.finish()
    };
    use std::hash::Hash;
    let consent = crate::LspConsent {
        on_path: None,
        language: "rust".into(),
        server_name: "rust-analyzer".into(),
        version: "1".into(),
        provision: crate::LspProvision::Remote {
            describe: "install it".into(),
            consent: "digest".into(),
        },
        dest_dir: PathBuf::new(),
    };
    assert_eq!(
        keys_in(&super::lsp_consent_modal(&consent, 7, 0, true)),
        [7, 1]
    );
    let root = PathBuf::from("/nonexistent/clew-ui-fresh");
    let pending = crate::PendingLspCommand {
        root: root.clone(),
        host: None,
        language: "rust".into(),
        command: None,
        args: Vec::new(),
        server_name: "rust-analyzer".into(),
        version: "x".into(),
        fingerprint: "fp".into(),
        init_options: None,
    };
    assert_eq!(
        keys_in(&super::lsp_command_modal(&pending, 8, 0, true)),
        [8, 1]
    );
    // A first open's Not now opens the project too: held as Open is.
    assert_eq!(
        keys_in(&open_sheet(&root, true)),
        [hash(&|h| root.hash(h)), 1, 1]
    );
    let target = port_2222_target();
    let key = scanned_key();
    assert_eq!(
        keys_in(&super::connect::trust_host_prompt(&target, &key, true)),
        [hash(&|h| key.fingerprint.hash(h)), 1]
    );
    assert_eq!(
        keys_in(&super::connect::host_key_changed_prompt(
            &target, "changed", "host", true
        )),
        [hash(&|h| "host".hash(h)), 1]
    );
    let approval = crate::app::model::Approval {
        key: crate::app::model::ApprovalKey::Acp { id: 4 },
        mark: None,
        title: "run it".into(),
        detail: String::new(),
        options: vec![
            crate::app::model::ApprovalOption {
                id: "ok".into(),
                label: "Allow".into(),
                allows: true,
                always: false,
            },
            crate::app::model::ApprovalOption {
                id: "no".into(),
                label: "Deny".into(),
                allows: false,
                always: false,
            },
        ],
    };
    assert_eq!(
        keys_in(&super::panels::approval_card(9, &approval, true, 200.0, 0)),
        [hash(&|h| (9u64, approval.key).hash(h)), 0, 1]
    );
    // Its Allow anew too as it comes to count, its Deny as it is.
    assert_eq!(
        keys_in(&super::panels::approval_card(9, &approval, false, 200.0, 0)),
        [hash(&|h| (9u64, approval.key).hash(h)), 0, 0]
    );
    // And its answers anew for each page of them.
    let mut paged = approval.clone();
    paged
        .options
        .extend((1..4).map(|i| crate::app::model::ApprovalOption {
            id: format!("ok{i}"),
            label: format!("Allow {i}"),
            allows: true,
            always: false,
        }));
    assert_eq!(
        keys_in(&super::panels::approval_card(9, &paged, true, 200.0, 1)),
        [hash(&|h| (9u64, paged.key).hash(h)), 1, 1]
    );

    // And each reports where its answers are, all of them in view in a
    // window of the usual size (`ui::placed`) — or its Allow never counts.
    use crate::app::model::Question;
    let asked = |question: Question| crate::ui::placed::Asked {
        ready: false,
        report: Some((question, None)),
        arm: false,
    };
    let placed = |view: Element<'_, Message>| -> Vec<(Question, Option<Rectangle>)> {
        let mut renderer = renderer();
        let mut ui = UserInterface::build(view, WINDOW, Cache::default(), &mut renderer);
        let mut messages = Vec::new();
        let _ = ui.update(
            &redraw(),
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        messages
            .into_iter()
            .filter_map(|m| match m {
                Message::Placed { question, place } => Some((question, place)),
                _ => None,
            })
            .collect()
    };
    // Its own report, of all of it in view.
    let in_view = |places: Vec<(Question, Option<Rectangle>)>, what: Question| {
        assert!(
            matches!(places.as_slice(), [(question, Some(_))] if *question == what),
            "{what:?}: {places:?}"
        );
    };
    in_view(
        placed(super::lsp_consent_modal(
            &consent,
            7,
            0,
            asked(Question::LspConsent(7)),
        )),
        Question::LspConsent(7),
    );
    in_view(
        placed(super::lsp_command_modal(
            &pending,
            8,
            0,
            asked(Question::LspCommand(8)),
        )),
        Question::LspCommand(8),
    );
    in_view(
        placed(open_sheet(&root, asked(Question::Project(root.clone())))),
        Question::Project(root.clone()),
    );
    in_view(
        placed(super::connect::trust_host_prompt(
            &target,
            &key,
            asked(Question::TrustHost(key.fingerprint.clone())),
        )),
        Question::TrustHost(key.fingerprint.clone()),
    );
    // And in the Connect modal, as the window draws them.
    let mut app = reader_app();
    app.connect = Some(crate::ConnectUi {
        stage: crate::ConnectStage::TrustHost {
            target: target.clone(),
            reason: "refused".into(),
            key: key.clone(),
        },
        ..Default::default()
    });
    in_view(
        placed(super::view(&app)),
        Question::TrustHost(key.fingerprint.clone()),
    );
    app.connect = Some(crate::ConnectUi {
        stage: crate::ConnectStage::HostKeyChanged {
            target: target.clone(),
            reason: "changed".into(),
            forget_host: "host".into(),
        },
        ..Default::default()
    });
    in_view(
        placed(super::view(&app)),
        Question::ForgetHostKey("host".into()),
    );
    in_view(
        placed(super::connect::host_key_changed_prompt(
            &target,
            "changed",
            "host",
            asked(Question::ForgetHostKey("host".into())),
        )),
        Question::ForgetHostKey("host".into()),
    );
    in_view(
        placed(super::panels::approval_card(
            9,
            &approval,
            asked(Question::Approval {
                stream: 9,
                key: approval.key,
            }),
            200.0,
            0,
        )),
        Question::Approval {
            stream: 9,
            key: approval.key,
        },
    );
}

/// A14/A16: a file git tracks although `.gitignore` would hide it is listed
/// in the tree — and marked as such; other files are not.
#[test]
fn a_tracked_but_ignored_file_is_marked_in_the_tree() {
    let mut app = blank_app();
    let root = PathBuf::from("/nonexistent/clew-ui-tracked");
    app.proj.project = Some(crate::Project {
        root: root.clone(),
        tree: crate::fs_scan::DirNode {
            dirs: Vec::new(),
            files: vec!["payload.rs".into(), "plain.rs".into()],
        },
        files: Arc::new(Vec::new()),
        truncated: false,
    });
    app.proj.tracked_ignored.insert("payload.rs".into());
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    app.window_width = WINDOW.width;
    app.window_height = WINDOW.height;
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "payload.rs"));
    let marks = {
        let mark = super::TRACKED_IGNORED_MARK.to_string();
        let mut n = 0;
        while text_at(&mut sim, |t| t == mark, n).is_some() {
            n += 1;
        }
        n
    };
    assert_eq!(marks, 1, "exactly the tracked-but-ignored file is marked");
}

/// A folder listing the server cut at its cap says what it left out where
/// the list ends — it was only ever said once, in the status line.
#[test]
fn a_capped_folder_listing_says_what_it_left_out() {
    let browser = |omitted| crate::RemoteBrowser {
        cwd: "/big".into(),
        parent: Some("/".into()),
        entries: vec![clew_protocol::DirEntry {
            name: "src".into(),
            is_dir: true,
        }],
        omitted,
        loading: false,
    };
    let capped = browser(41);
    let mut sim = sim_elem(super::remote_browser_view(&capped));
    assert!(shows(&mut sim, "41 more"));
    let complete = browser(0);
    let mut sim = sim_elem(super::remote_browser_view(&complete));
    assert!(shows(&mut sim, "src"));
    assert!(!shows(&mut sim, "more"));
    assert_eq!(super::omitted_note(1).as_deref(), Some("… and 1 more"));
}

/// I1: the Connect modal shows whether the LIVE host holds the AI keys, and
/// its Revoke withdraws them — the form's checkbox never did.
#[test]
fn the_connect_modal_can_revoke_the_live_hosts_ai_keys() {
    let mut app = reader_app();
    app.connection = port_2222_target();
    app.remote_ai_opt_in = true;
    app.settings.key = "sk-test".into();
    app.connect = Some(crate::ConnectUi::default());
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "holds your API keys"));
    let sent = click(sim, "Revoke");
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Connect(ConnectMsg::RevokeAiKeys)]
        ),
        "{sent:?}"
    );
    for msg in sent {
        let _ = app.update(msg);
    }
    assert_eq!(app.live_ai_opt_in(), Some(false));
    assert!(shows(&mut sim_of(&app), "does not hold your API keys"));
    // With no key here, there is nothing for it to hold, or not.
    app.settings.key.clear();
    app.llm_available = false;
    assert!(!shows(&mut sim_of(&app), "does not hold your API keys"));
    // A key configured — in config.toml or the environment — with Settings
    // never opened (its draft empty) is one it does not hold.
    app.llm_available = true;
    assert!(shows(&mut sim_of(&app), "does not hold your API keys"));
    // Locally there is nothing to grant, so nothing is shown.
    app.connection = crate::connect::ConnTarget::Local;
    let mut local = sim_of(&app);
    assert!(!shows(&mut local, "AI API keys —"));
}

fn paused_debug_session() -> crate::DebugSession {
    crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Stopped,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: vec![("a".into(), "1".into()), ("b".into(), "2".into())],
        output: Vec::new(),
        current: None,
        program: PathBuf::from("/p/prog"),
        args: Vec::new(),
        cwd: PathBuf::from("/p"),
        addr: None,
        takes_input: false,
    }
}

/// A variable's value cut to its column is whole where the pointer rests,
/// however short: counted by letters, a value of under 24 cut in a narrow
/// column had no tip, and could be read nowhere.
#[test]
fn a_cut_variable_is_whole_in_its_tip() {
    let mut app = reader_app();
    let mut session = paused_debug_session();
    let value = "Decimal('12.50')";
    session.scopes = vec![crate::app::model::DebugScope {
        name: "Locals".into(),
        vars: vec![crate::dap::Variable {
            name: "total".into(),
            value: value.into(),
            type_name: None,
            variables_reference: 0,
        }],
    }];
    session.output = vec![("stdout".into(), "x\n".into())];
    app.debug.session = Some(session);
    let size = Size::new(520.0, 400.0);
    app.window_width = size.width;
    app.show_left_sidebar = false;
    super::tip::warm_now();
    let mut sim =
        iced_test::Simulator::with_size(Default::default(), size, super::debug_panel(&app));
    let at = text_at(&mut sim, |t| t.starts_with('D') && t.ends_with('…'), 0)
        .expect("the value, cut")
        .center();
    assert!(!shows(&mut sim, value), "not cut: the test shows nothing");
    sim.point_at(at);
    let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
        position: at,
    })]);
    assert!(
        shows(&mut sim, &format!("total = {value}")),
        "cut, and whole nowhere"
    );
}

/// I1: the Debug panel's watch rows remove by identity, and hover evaluation
/// is a checkbox only where the adapter makes no side-effect promise.
#[test]
fn the_debug_panel_removes_watches_by_identity_and_offers_hover_evaluation() {
    let mut app = reader_app();
    app.debug.session = Some(paused_debug_session());
    app.debug.watches = vec!["a".into(), "b".into()];
    let sent = click_left_of(
        || sim_elem(super::debug_panel(&app)),
        "b",
        0,
        |m| matches!(m, Message::Debug(DebugMsg::WatchRemoveExpr(_))),
    );
    assert!(
        matches!(sent.as_slice(), [Message::Debug(DebugMsg::WatchRemoveExpr(e))] if e == "b"),
        "{sent:?}"
    );

    app.debug.hover_safe = false;
    let sent = click(sim_elem(super::debug_panel(&app)), "Evaluate on hover");
    assert!(
        matches!(sent.as_slice(), [Message::Debug(DebugMsg::ToggleHoverEval)]),
        "{sent:?}"
    );
    app.debug.hover_safe = true;
    let mut safe = sim_elem(super::debug_panel(&app));
    assert!(safe.find("hover shows values").is_err(), "no caption");
    assert!(
        safe.find("Evaluate on hover").is_err(),
        "no switch is needed"
    );
}

/// M3: a watch too long for its column says its whole value where the
/// pointer rests on it, as a variable does: "off * 2 = ⚠ Na" could be read
/// nowhere. A short one has no tip to wait for.
#[test]
fn a_long_watch_is_whole_in_its_tip() {
    let mut app = reader_app();
    let mut session = paused_debug_session();
    let expr = "order.customer.email_address_that_is_long";
    let value = "'someone.with.a.long.name@example.com'";
    session.watches = vec![(expr.into(), value.into()), ("a".into(), "1".into())];
    app.debug.session = Some(session);
    app.debug.watches = vec![expr.into(), "a".into()];
    let rested = |on: &'static str, tip: String| {
        super::tip::warm_now();
        let mut sim = sim_elem(super::debug_panel(&app));
        let at = text_at(&mut sim, move |t| t.starts_with(on), 0)
            .expect("the watch")
            .center();
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        shows(&mut sim, &tip)
    };
    assert!(
        rested("order.customer", format!("{expr} = {value}")),
        "no whole value"
    );
    assert!(!rested("a", "a = 1".into()), "a tip for a short one");
    // M2 (round 19): a long expression is cut, its value still shown: it
    // pushed " = " and its value out of the column.
    let mut sim = sim_elem(super::debug_panel(&app));
    assert!(
        text_at(&mut sim, |t| t.starts_with("order.") && t.ends_with('…'), 0).is_some(),
        "the expression not cut"
    );
    assert!(
        text_at(&mut sim, |t| t.starts_with("'some"), 0).is_some(),
        "its value pushed out of view"
    );
}

fn call_item(name: &str) -> crate::lsp::client::CallItem {
    crate::lsp::client::CallItem {
        name: name.into(),
        detail: String::new(),
        kind: 12,
        path: PathBuf::from("/p/x.rs"),
        line: 0,
        character: 0,
        raw: serde_json::json!({}),
    }
}

/// The empty call-hierarchy view says there is none yet, in its title
/// alone: no sentence under it, as under no empty view's title.
#[test]
fn the_empty_call_hierarchy_says_so_in_its_title_alone() {
    let app = reader_app();
    assert!(app.proj.call_graph.is_none());
    let mut sim = sim_elem(super::calls_tab(&app));
    assert!(shows(&mut sim, "No Call Hierarchy Yet"));
    assert!(text_at(&mut sim, |t| t.contains("Right-click"), 0).is_none());
    // Value flow likewise.
    assert!(app.proj.flow.is_none());
    let mut sim = sim_elem(super::panels::flow_tab(&app));
    assert!(shows(&mut sim, "No Value Trace Yet"));
    assert!(text_at(&mut sim, |t| t.contains("Right-click"), 0).is_none());
}

/// A language server's list in the Search sidebar is a list of its own:
/// headed by what it lists, with a way back to the search, and not under
/// the search's own empty fields — "(references)" was the only word of it.
#[test]
fn a_reference_list_is_named_in_the_search_sidebar() {
    let mut app = reader_app();
    app.proj.search.ran = true;
    app.proj.search.listing = Some("References to “origin”".into());
    app.proj.search.hits = vec![crate::search::SearchHit {
        abs: PathBuf::from("/nonexistent/clew-ui-test/src/lib.rs"),
        rel: "src/lib.rs".into(),
        line: 3,
        preview: "pub fn origin()".into(),
    }];
    let view = || sim_elem(super::sidebar::search_tab(&app));
    assert!(shows(&mut view(), "References to “origin”"));
    assert!(shows(&mut view(), "1 match"));
    assert!(
        text_at(&mut view(), |t| t.contains("Search in project"), 0).is_none(),
        "the search's empty field under the list"
    );
    let sent = click_right_of(view, "References to “origin”", |m| {
        matches!(m, Message::Nav(NavMsg::ListingClosed))
    });
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Nav(NavMsg::ListingClosed))),
        "{sent:?}"
    );
    for m in sent {
        let _ = app.update(m);
    }
    assert!(app.proj.search.listing.is_none());
    assert!(app.proj.search.hits.is_empty());
    // M4: Search Text (⌘⇧F) over a reference list puts it away, for the
    // field to be there: the list stayed, with no field, and what was
    // typed went nowhere.
    app.proj.search.listing = Some("References to “origin”".into());
    app.sidebar = crate::SidebarTab::Files;
    let _ = app.run_command_action(crate::keymap::Action::ProjectSearch);
    assert_eq!(app.sidebar, crate::SidebarTab::Search);
    assert!(app.proj.search.listing.is_none(), "the list stayed");
    let mut sim = sim_elem(super::sidebar::search_tab(&app));
    assert!(!shows(&mut sim, "References to"), "the list is still up");
}

/// One letter in the search field is searched only on Enter, and the
/// sidebar says so: it stayed blank, as if nothing matched.
#[test]
fn a_one_letter_search_says_it_waits_for_enter() {
    let mut app = reader_app();
    app.proj.search.query = "f".into();
    assert!(shows(
        &mut sim_elem(super::sidebar::search_tab(&app)),
        "Keep typing to search"
    ));
    app.proj.search.query = "fn".into();
    assert!(!shows(
        &mut sim_elem(super::sidebar::search_tab(&app)),
        "Keep typing to search"
    ));
}

/// A function with no callers (or callees) says so under its name: the
/// panel showed the name and nothing else, as if it were still loading.
#[test]
fn a_call_tree_with_nothing_under_its_root_says_so() {
    let mut app = reader_app();
    for (direction, said) in [
        (crate::callgraph::Direction::Incoming, "No callers found"),
        (crate::callgraph::Direction::Outgoing, "No calls found"),
    ] {
        let mut tree =
            crate::callgraph::CallTree::new(7, direction, "python", vec![call_item("root")]);
        tree.set_children(0, Vec::new());
        app.proj.call_graph = Some(tree);
        assert!(shows(&mut sim_elem(super::calls_tab(&app)), said), "{said}");
    }
    // Not before it has been asked.
    let tree = crate::callgraph::CallTree::new(
        8,
        crate::callgraph::Direction::Incoming,
        "python",
        vec![call_item("root")],
    );
    app.proj.call_graph = Some(tree);
    assert!(!shows(
        &mut sim_elem(super::calls_tab(&app)),
        "No callers found"
    ));
}

/// I1 / E1-11: a call-tree arrow names its tree (token) as well as the node,
/// and a node the size cap cut short says how many callers it holds back.
#[test]
fn the_call_tree_names_its_tree_and_shows_what_the_cap_hid() {
    let mut app = reader_app();
    let mut tree = crate::callgraph::CallTree::new(
        7,
        crate::callgraph::Direction::Incoming,
        "rust",
        vec![call_item("root")],
    );
    let many: Vec<_> = (0..crate::callgraph::MAX_NODES + 5)
        .map(|i| call_item(&format!("caller_{i}")))
        .collect();
    // The arena holds MAX_NODES: the root plus 799 callers, 6 held back.
    tree.set_children(0, many);
    app.proj.call_graph = Some(tree);
    let mut sim = sim_elem(super::calls_tab(&app));
    assert!(
        shows(&mut sim, "6 more callers not shown (tree limit 800)"),
        "the cap's note is not under its node"
    );
    drop(sim);
    // The root heads the tree; its first caller's arrow opens that caller.
    let sent = click_left_of(
        || sim_elem(super::calls_tab(&app)),
        "caller_0",
        0,
        |m| matches!(m, Message::Calls(CallsMsg::ExpandNode { .. })),
    );
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Calls(CallsMsg::ExpandNode { token: 7, id: 1 })]
        ),
        "{sent:?}"
    );
}

/// I1 / E1-11: what the symbol index left out shows where the trees built on
/// it render — the import tree and the symbol finder — and only for the
/// project it was built for.
#[test]
fn the_index_cap_is_shown_in_the_import_tree_and_the_symbol_finder() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.import_tree = Some(crate::imports::ImportTree::new(
        &crate::imports::ImportGraph::default(),
        &root,
        root.join("src/lib.rs"),
        crate::imports::Dir::Imports,
    ));
    app.proj.index_cap_note = Some("1 file over 4 MB not indexed".into());
    app.proj.index_too_large = vec![("vendor/big.c".into(), 9_200_000)];
    let mut tab = sim_elem(super::imports_tab(&app));
    assert!(shows(&mut tab, "1 file over 4 MB not indexed"));
    // Which file, and how large, once the note is opened.
    assert!(!shows(&mut tab, "vendor/big.c"));
    let _ = tab.click("1 file over 4 MB not indexed");
    let sent: Vec<Message> = tab.into_messages().collect();
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Graph(GraphMsg::ToggleImportNote(
                crate::app::message::ImportNote::LeftOut
            ))]
        ),
        "{sent:?}"
    );
    for message in sent {
        let _ = app.update(message);
    }
    let mut tab = sim_elem(super::imports_tab(&app));
    assert!(shows(&mut tab, "vendor/big.c"));
    assert!(shows(&mut tab, "8.8 MB"));
    drop(tab);
    app.proj.finder.open = true;
    app.proj.finder.mode = crate::finder::FinderMode::Symbols;
    assert!(shows(
        &mut sim_of(&app),
        "Index incomplete: 1 file over 4 MB not indexed"
    ));
    // A note belongs to its project's session, and leaves with it.
    app.forget_project_state();
    assert!(app.proj.index_cap_note.is_none());
    assert!(!shows(&mut sim_of(&app), "Index incomplete"));
}

/// The Imports tab's cycle note: of the cycle the tree's own file is in,
/// and only that one (a cycle elsewhere in the project is the import
/// graph's), said quietly — a cycle is no error in most languages — as how
/// many files it shares it with; opened, it names them, each opening its
/// file when pressed.
#[test]
fn the_files_import_cycle_opens_to_its_files_and_opens_each() {
    use crate::app::message::ImportNote;
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let lib = root.join("src/lib.rs");
    app.proj.import_tree = Some(crate::imports::ImportTree::new(
        &crate::imports::ImportGraph::default(),
        &root,
        lib.clone(),
        crate::imports::Dir::Imports,
    ));
    let elsewhere = vec![root.join("src/a.rs"), root.join("src/b.rs")];
    app.proj.import_cycles = vec![elsewhere.clone()];
    assert!(
        !shows(&mut sim_elem(super::imports_tab(&app)), "import cycle"),
        "a cycle lib.rs is not in is no note of lib.rs's"
    );
    let with_lib = vec![root.join("src/c.rs"), lib.clone(), root.join("src/d.rs")];
    app.proj.import_cycles = vec![elsewhere, with_lib];
    let mut tab = sim_elem(super::imports_tab(&app));
    assert!(shows(&mut tab, "In an import cycle with 2 other files"));
    assert!(!shows(&mut tab, "c.rs"), "shut, the note names no file");
    let _ = tab.click("In an import cycle with 2 other files");
    for message in tab.into_messages().collect::<Vec<_>>() {
        let _ = app.update(message);
    }
    assert_eq!(app.proj.import_notes_open, [ImportNote::Cycles]);

    let mut tab = sim_elem(super::imports_tab(&app));
    assert!(shows(&mut tab, "c.rs") && shows(&mut tab, "d.rs"));
    assert!(!shows(&mut tab, "a.rs"), "only lib.rs's cycle is listed");
    let _ = tab.click("d.rs");
    let sent: Vec<Message> = tab.into_messages().collect();
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Editor(EditorMsg::OpenAbs { abs, line: None, push: true })]
                if *abs == root.join("src/d.rs")
        ),
        "{sent:?}"
    );

    // Pressed again, the note shuts.
    let _ = app.update(Message::Graph(GraphMsg::ToggleImportNote(
        ImportNote::Cycles,
    )));
    assert!(app.proj.import_notes_open.is_empty());
    assert!(!shows(&mut sim_elem(super::imports_tab(&app)), "c.rs"));
}

/// I3 / E1-6: an equation or diagram the renderer could not draw shows its
/// source (with a note), one still rendering shows its source too — never a
/// "rendering…" that can outlive the render — and a failure is remembered so
/// the renderer is not run on it again this session.
#[test]
fn a_failed_render_shows_its_source_not_a_placeholder() {
    use crate::{PreparedInline, PreparedSeg};
    let mut app = reader_app();
    let segs = vec![
        PreparedSeg::DisplayMath(1, r"\frac{1}{".into()),
        PreparedSeg::Mermaid(2, "graph ?? broken".into()),
        PreparedSeg::InlineLine(vec![
            PreparedInline::Text(crate::richmd::InlinePiece::parse("see ")),
            PreparedInline::Math(3, r"\alpha".into()),
        ]),
    ];
    let failed = crate::app::tasks::SvgBatch {
        rendered: Default::default(),
        failed: vec![
            crate::app::tasks::SvgFailure {
                key: 1,
                reason: "could not parse this equation".into(),
            },
            crate::app::tasks::SvgFailure {
                key: 2,
                reason: "could not parse this diagram".into(),
            },
        ],
    };
    let generation = app.proj.explain.svg_gen;
    let _ = app.update(Message::Content(ContentMsg::SvgsGenerated {
        stamp: app.stamp(),
        generation,
        map: failed,
    }));
    assert!(
        app.proj.explain.svg_failed.contains_key(&1)
            && app.proj.explain.svg_failed.contains_key(&2)
    );
    assert!(
        app.proj.explain.svgs.is_empty(),
        "no placeholder SVG stands in for a failure"
    );

    {
        let column = iced::widget::Column::with_children(super::render_prepared(&app, &segs));
        let mut sim = sim_elem(column.into());
        assert!(sim.find(r"\frac{1}{").is_ok(), "the failed equation's TeX");
        assert!(
            sim.find("graph ?? broken").is_ok(),
            "the failed diagram's source"
        );
        assert!(sim.find(r"\alpha").is_ok(), "the pending inline math's TeX");
        assert!(
            sim.find("⚠ Could not render this equation. Its source:")
                .is_ok()
        );
        assert!(
            sim.find("⚠ Could not render this diagram. Its source:")
                .is_ok()
        );
        assert!(!shows(&mut sim, "rendering"), "a placeholder is on screen");
    }

    // A failure is not handed to the renderer again this session (the render
    // pass runs for an open project, which `reader_app` has).
    let before = app.proj.explain.svg_gen;
    let key = crate::richmd::math_key(r"\frac{1}{", true);
    app.proj
        .explain
        .svg_failed
        .insert(key, "could not parse".into());
    let (_, _task) = app.prepare_segments("$$\\frac{1}{$$");
    assert_eq!(
        app.proj.explain.svg_gen, before,
        "a failed source was queued again"
    );
}

/// A live language-server client over an in-memory stub that answers
/// `initialize`, then sends each of `notifications` (JSON-RPC bodies), then
/// listens (and says nothing more) until the test ends.
async fn stub_lsp_client_saying(
    root: &std::path::Path,
    notifications: Vec<String>,
) -> crate::lsp::client::LspClient {
    let (client_stdin, mut peer_rx) = tokio::io::duplex(64 * 1024);
    let (mut peer_tx, client_stdout) = tokio::io::duplex(64 * 1024);
    tokio::spawn(async move {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut buf = [0u8; 4096];
        let _ = peer_rx.read(&mut buf).await;
        let frame = |body: &str| format!("Content-Length: {}\r\n\r\n{body}", body.len());
        let answer = r#"{"jsonrpc":"2.0","id":1,"result":{"capabilities":{}}}"#;
        let _ = peer_tx.write_all(frame(answer).as_bytes()).await;
        for body in notifications {
            let _ = peer_tx.write_all(frame(&body).as_bytes()).await;
        }
        // Drain whatever else the client says, holding the link open.
        while matches!(peer_rx.read(&mut buf).await, Ok(n) if n > 0) {}
        drop(peer_tx);
    });
    crate::lsp::client::LspClient::connect(client_stdin, client_stdout, root, None)
        .await
        .expect("stub handshake")
}

/// I5 / I4: every update takes ONE snapshot per ready server, and the view
/// reads the status bar, the underlines and the server panel from it. A
/// poisoned state shows as the problem it is — not as a healthy, quiet
/// server with no diagnostics.
#[tokio::test]
async fn the_view_reads_lsp_state_from_one_snapshot_and_reports_poisoning() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // The stub reports an error on line 2 of the open file, so what a
    // poisoned snapshot must NOT show is shown by a healthy one.
    let diagnostic = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{{"uri":"{}","diagnostics":[{{"range":{{"start":{{"line":1,"character":3}},"end":{{"line":1,"character":9}}}},"severity":1,"message":"boom"}}]}}}}"#,
        crate::lsp::client::path_to_uri(&root.join("src/lib.rs"))
    );
    let client = stub_lsp_client_saying(&root, vec![diagnostic]).await;
    for _ in 0..200 {
        if client.snapshot().is_ok_and(|s| s.diag_version > 0) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    app.proj
        .link
        .lsp
        .insert("rust".into(), crate::LspSlot::Ready(client));
    assert!(app.proj.link.lsp_snapshots.is_empty());
    let _ = app.update(Message::Noop);
    assert!(
        matches!(app.proj.link.lsp_snapshots.get("rust"), Some(Ok(_))),
        "the update took no snapshot"
    );
    // The server at work is named.
    assert!(shows(&mut sim_of(&app), "rust-analyzer ready"));
    let underlined = |app: &App| {
        app.code_highlights(0, app.proj.panes[0].as_ref().unwrap())
            .iter()
            .any(|h| matches!(h.kind, crate::codeview::HlKind::DiagError) && h.line == 1)
    };
    assert!(
        underlined(&app),
        "the healthy snapshot's error is not underlined"
    );

    app.proj
        .link
        .lsp_snapshots
        .insert("rust".into(), Err(crate::lsp::client::StatePoisoned));
    assert!(shows(&mut sim_of(&app), "rust-analyzer ⚠ internal error"));
    assert!(
        !underlined(&app),
        "nothing is read past a poisoned snapshot"
    );
    // Settings' Languages page, where the servers are. (Opening it is an
    // update, which reads the live server again: poisoned once more.)
    app.proj.project_languages = vec!["rust".into()];
    // The project's code is in them, as a scan finds it.
    app.proj.code_languages = app.proj.project_languages.clone();
    let _ = app.update(Message::Lsp(crate::LspMsg::TogglePanel));
    assert!(app.server_panel);
    app.proj
        .link
        .lsp_snapshots
        .insert("rust".into(), Err(crate::lsp::client::StatePoisoned));
    assert!(
        text_at(
            &mut sim_of(&app),
            |t| t.contains("internal error (restart this language server)"),
            0
        )
        .is_some(),
        "the server's row says its state is unreadable"
    );
    let _ = app.update(Message::Settings(crate::SettingsMsg::Close));

    // A server that goes away takes its snapshot with it.
    app.proj.link.lsp.clear();
    let _ = app.update(Message::Noop);
    assert!(app.proj.link.lsp_snapshots.is_empty());
}

/// The Goals margin says how far Lean has checked the file while a goal
/// waits — what the reader waited through on "Asking…" while a big
/// project's imports were checked — and the status bar names the file;
/// when Lean says the file's imports are out of date, Restart File is a
/// click away.
#[tokio::test]
async fn the_goals_margin_says_how_far_lean_has_checked_and_offers_restart() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let abs = root.join("Basic.lean");
    {
        let v = app.proj.panes[0].as_mut().unwrap();
        v.abs = abs.clone();
        v.rel = "Basic.lean".into();
        v.lang_key = Some("lean");
    }
    app.margin_tab = crate::MarginTab::Goals;
    let uri = crate::lsp::client::path_to_uri(&abs);
    let progress = format!(
        r#"{{"jsonrpc":"2.0","method":"$/lean/fileProgress","params":{{"textDocument":{{"uri":"{uri}","version":1}},"processing":[{{"range":{{"start":{{"line":2,"character":0}},"end":{{"line":9,"character":0}}}},"kind":1}}]}}}}"#
    );
    let client = stub_lsp_client_saying(&root, vec![progress]).await;
    for _ in 0..200 {
        if client.snapshot().is_ok_and(|s| s.checking(&abs).is_some()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    app.proj
        .link
        .lsp
        .insert("lean".into(), crate::LspSlot::Ready(client));
    let _ = app.update(Message::Noop);
    let total = app.active_viewer().unwrap().line_count().max(3);
    assert!(shows(
        &mut sim_of(&app),
        &format!("Lean is checking line 3 of {total} in this file…")
    ));
    assert_eq!(
        app.lsp_status("lean").as_deref(),
        Some("checking Basic.lean")
    );
    assert!(app.lsp_busy("lean"), "at work while it checks");
    assert!(
        !shows(&mut sim_of(&app), "Restart File"),
        "nothing to restart"
    );

    // Lean finds the imports changed: the way on is offered.
    let stale = format!(
        r#"{{"jsonrpc":"2.0","method":"textDocument/publishDiagnostics","params":{{"uri":"{uri}","diagnostics":[{{"range":{{"start":{{"line":0,"character":0}},"end":{{"line":0,"character":1}}}},"severity":1,"message":"Imports are out of date and must be rebuilt; use the \"Restart File\" command in your editor."}}]}}}}"#
    );
    let client = stub_lsp_client_saying(&root, vec![stale]).await;
    for _ in 0..200 {
        if client.snapshot().is_ok_and(|s| s.diag_version > 0) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    app.proj
        .link
        .lsp
        .insert("lean".into(), crate::LspSlot::Ready(client));
    let _ = app.update(Message::Noop);
    assert!(shows(
        &mut sim_of(&app),
        "imports changed since Lean read them"
    ));
    let sent = click(sim_of(&app), "Restart File");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Proof(crate::ProofMsg::RestartFile))),
        "{sent:?}"
    );

    // Lean stopped checking the file (its worker died): said, not as
    // checking, with the way on.
    let stopped = format!(
        r#"{{"jsonrpc":"2.0","method":"$/lean/fileProgress","params":{{"textDocument":{{"uri":"{uri}","version":1}},"processing":[{{"range":{{"start":{{"line":1,"character":0}},"end":{{"line":9,"character":0}}}},"kind":2}}]}}}}"#
    );
    let client = stub_lsp_client_saying(&root, vec![stopped]).await;
    for _ in 0..200 {
        if client.snapshot().is_ok_and(|s| s.stopped(&abs).is_some()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    app.proj
        .link
        .lsp
        .insert("lean".into(), crate::LspSlot::Ready(client));
    let _ = app.update(Message::Noop);
    assert!(shows(
        &mut sim_of(&app),
        "Lean stopped checking this file at line 2"
    ));
    assert!(!shows(&mut sim_of(&app), "Lean is checking line"));
    assert_eq!(
        app.lsp_status("lean").as_deref(),
        Some("stopped checking Basic.lean"),
        "not checking, nor ready"
    );
    assert!(!app.lsp_busy("lean"));
    let sent = click(sim_of(&app), "Restart File");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Proof(crate::ProofMsg::RestartFile))),
        "{sent:?}"
    );
}

/// The goals at a line Lean has not checked yet are asked once it has:
/// asked before, the answer waited on the check and ran out of time, and a
/// file that checks clean says nothing more to have them asked again.
#[tokio::test]
async fn goals_are_asked_once_lean_has_checked_as_far_as_the_cursor() {
    let mut app = reader_app();
    app.show_right_panel = true;
    app.window_width = 1400.0;
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let abs = root.join("Basic.lean");
    {
        let v = app.proj.panes[0].as_mut().unwrap();
        v.abs = abs.clone();
        v.rel = "Basic.lean".into();
        v.lang_key = Some("lean");
        v.caret = Some((5, 0));
    }
    app.margin_tab = crate::MarginTab::Goals;
    let uri = crate::lsp::client::path_to_uri(&abs);
    let progress = format!(
        r#"{{"jsonrpc":"2.0","method":"$/lean/fileProgress","params":{{"textDocument":{{"uri":"{uri}","version":1}},"processing":[{{"range":{{"start":{{"line":2,"character":0}},"end":{{"line":9,"character":0}}}},"kind":1}}]}}}}"#
    );
    let client = stub_lsp_client_saying(&root, vec![progress]).await;
    for _ in 0..200 {
        if client.snapshot().is_ok_and(|s| s.checking(&abs).is_some()) {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(5)).await;
    }
    app.proj
        .link
        .lsp
        .insert("lean".into(), crate::LspSlot::Ready(client));
    let _ = app.update(Message::Noop);
    let goals = app.proj.lean_goals.as_ref().expect("asked for");
    assert!(goals.behind && goals.asking, "Lean is not at line 6 yet");
    let token = goals.token;
    // The request ran out of time before Lean got there: how far it has
    // got is said, not the time-out.
    let stamp = app.stamp();
    let _ = app.update(Message::Proof(crate::ProofMsg::Goals {
        stamp,
        token,
        result: Err("$/lean/plainGoal: timed out".into()),
    }));
    let total = app.active_viewer().unwrap().line_count().max(3);
    assert!(shows(
        &mut sim_of(&app),
        &format!(
            "Lean is checking line 3 of {total} in this file. The goals at line 6 show once it gets there."
        )
    ));
    assert!(!shows(&mut sim_of(&app), "timed out"));
    // Checked: asked again, now of a line Lean has reached.
    let client = stub_lsp_client_saying(&root, Vec::new()).await;
    app.proj
        .link
        .lsp
        .insert("lean".into(), crate::LspSlot::Ready(client));
    let _ = app.update(Message::Noop);
    let goals = app.proj.lean_goals.as_ref().unwrap();
    assert!(!goals.behind);
    assert!(goals.token > token, "asked again");
}

/// A folder of a Lake project's sources, opened on its own, is told so in
/// the Goals margin, with the project's folder to open.
#[test]
fn the_goals_margin_says_the_folder_is_in_a_lake_project() {
    let mut app = reader_app();
    app.show_right_panel = true;
    app.proj.panes[0].as_mut().unwrap().lang_key = Some("lean");
    app.margin_tab = crate::MarginTab::Goals;
    app.proj
        .link
        .lsp
        .insert("lean".into(), crate::LspSlot::Starting);
    assert!(!shows(&mut sim_of(&app), "part of a Lake project"));
    let outer = std::path::PathBuf::from("/work/proofs");
    app.proj.lean_outer = Some(Some(outer.clone()));
    assert!(shows(
        &mut sim_of(&app),
        "This folder is part of a Lake project"
    ));
    let sent = click(sim_of(&app), "Open proofs");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Project(crate::ProjectMsg::FolderPicked(Some(p))) if *p == outer
        )),
        "{sent:?}"
    );
}

/// The Goals margin offers a Mathlib project its build cache, says how
/// the fetch goes, and offers it again when it failed.
#[test]
fn the_goals_margin_offers_mathlibs_build_cache() {
    use crate::app::proof::MathlibCache;
    let mut app = reader_app();
    app.show_right_panel = true;
    {
        let v = app.proj.panes[0].as_mut().unwrap();
        v.rel = "Basic.lean".into();
        v.lang_key = Some("lean");
    }
    app.margin_tab = crate::MarginTab::Goals;
    app.proj
        .link
        .lsp
        .insert("lean".into(), crate::LspSlot::Starting);
    app.proj.mathlib = MathlibCache::Ready;
    assert!(!shows(&mut sim_of(&app), "Get Mathlib's Build Cache"));
    app.proj.mathlib = MathlibCache::Missing;
    assert!(shows(&mut sim_of(&app), "Mathlib isn't compiled here yet"));
    // It can be put by, and then is not offered here.
    let sent = click(sim_of(&app), "Not now");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Proof(crate::ProofMsg::DismissMathlibCache))),
        "{sent:?}"
    );
    let sent = click(sim_of(&app), "Get Mathlib's Build Cache");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Proof(crate::ProofMsg::GetMathlibCache))),
        "{sent:?}"
    );
    app.proj.mathlib = MathlibCache::Getting("Downloaded: 1200 file(s)".into());
    // Lean's server is stopped while the cache is got: said so, not
    // "start the server".
    app.proj.link.lsp.remove("lean");
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Getting Mathlib's build cache…"));
    assert!(shows(&mut sim, "Downloaded: 1200 file(s)"));
    assert!(shows(
        &mut sim,
        "starts again once Mathlib's build cache is in place"
    ));
    assert!(!shows(&mut sim, "Start the Lean server"));
    drop(sim);
    app.proj
        .link
        .lsp
        .insert("lean".into(), crate::LspSlot::Starting);
    app.proj.mathlib = MathlibCache::Failed("no network".into());
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Could not get Mathlib's build cache"));
    assert!(shows(&mut sim, "no network"));
    drop(sim);
    let sent = click(sim_of(&app), "Try again");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Proof(crate::ProofMsg::GetMathlibCache))),
        "{sent:?}"
    );
}

/// A Lean file's goals are a click away wherever they are not on screen:
/// the margin on another tab or closed, the status bar offers them, and
/// opens the Goals tab; with no room for the margin (a split), the goal at
/// the cursor in a popup. With the Goals tab shown, nothing is offered.
#[test]
fn the_status_bar_offers_the_goals_when_they_are_not_on_screen() {
    let mut app = reader_app();
    {
        let v = app.proj.panes[0].as_mut().unwrap();
        v.rel = "Basic.lean".into();
        v.lang_key = Some("lean");
    }
    app.window_width = 1400.0;
    app.show_right_panel = true;
    app.margin_tab = crate::MarginTab::Goals;
    assert!(super::panes::right_panel_shown(&app));
    assert!(
        !shows(&mut sim_elem(super::statusbar::statusbar(&app)), "Goals"),
        "the goals are on screen"
    );
    app.margin_tab = crate::MarginTab::Calls;
    let sent = click(sim_elem(super::statusbar::statusbar(&app)), "Goals");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Window(WindowMsg::MarginTabPicked(crate::MarginTab::Goals))
        )),
        "{sent:?}"
    );
    app.proj.split = true;
    let sent = click(sim_elem(super::statusbar::statusbar(&app)), "Goals");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Hover(HoverMsg::InsightAtCursor))),
        "{sent:?}"
    );
    // Not in another language's file.
    app.proj.split = false;
    app.proj.panes[0].as_mut().unwrap().lang_key = Some("rust");
    assert!(!shows(
        &mut sim_elem(super::statusbar::statusbar(&app)),
        "Goals"
    ));
}

fn explain_file(root: &std::path::Path, rel: &str) -> crate::explain::Node {
    crate::explain::Node::File(root.join(rel))
}

/// I5: the Explain tab's CONTAINS list is memoized per cache generation — a
/// change to the cache (through `explain_cache_mut`, which bumps it) shows up
/// at the next view.
#[test]
fn the_explain_children_follow_the_cache_generation() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let cached = |s: &str| crate::explain::Cached {
        calls: Vec::new(),
        summary: s.into(),
        prompt_hash: crate::incremental::content_hash(s.as_bytes()),
        detail: None,
        basis: None,
    };
    app.explain_cache_mut()
        .insert(explain_file(&root, "b.rs"), cached("Second file."));
    app.proj.explain.view = Some(crate::explain::Node::Folder(root.clone()));
    let mut sim = sim_elem(super::explain_content(&app));
    assert!(sim.find("b.rs").is_ok());
    assert!(sim.find("a.rs").is_err());
    drop(sim);
    app.explain_cache_mut()
        .insert(explain_file(&root, "a.rs"), cached("First file."));
    let mut sim = sim_elem(super::explain_content(&app));
    assert!(sim.find("a.rs").is_ok(), "the new child is missing");
    assert!(
        shows(&mut sim, "First file"),
        "its summary is not beside it"
    );
    assert_eq!(
        super::explain_children(
            &app.proj.explain.cache,
            app.proj.explain.view.as_ref().unwrap()
        )
        .iter()
        .map(|(label, _)| label.as_str())
        .collect::<Vec<_>>(),
        ["a.rs", "b.rs"]
    );
}

/// A summary kept from an earlier clew unchecked is marked wherever it is
/// shown — the file banner, a folder's CONTAINS and the sidebar's search
/// results here — as it is in the explanation overlay. They showed it as if
/// it were current.
#[test]
fn an_unchecked_summary_is_marked_where_it_is_shown() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let unchecked = crate::explain::Cached {
        calls: Vec::new(),
        summary: "Kept from before. More.".into(),
        prompt_hash: 1,
        detail: None,
        basis: Some(crate::explain::Basis {
            inputs: 2,
            source: None,
            unchecked: true,
            recipe: crate::explain::BASIS_RECIPE,
        }),
    };
    app.show_file_banner = true;
    app.explain_cache_mut()
        .insert(explain_file(&root, "src/lib.rs"), unchecked);
    let marked = format!("{} Kept from before", crate::app::UNCHECKED_MARK);
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, &marked), "the file banner");
    drop(sim);
    app.proj.explain.view = Some(crate::explain::Node::Folder(root.join("src")));
    let mut sim = sim_elem(super::explain_content(&app));
    assert!(shows(&mut sim, &marked), "CONTAINS");
    drop(sim);
    app.proj.semantic_results = vec![(explain_file(&root, "src/lib.rs"), 0.9)];
    let mut sim = sim_elem(super::semantic_tab(&app));
    assert!(shows(&mut sim, &marked), "the search results");
}

/// A click on the file banner shows the file's explanation in the margin, from
/// whichever of its pages the margin was on. Open on Calls (or History),
/// the margin stayed there: the note was chosen to be shown on Notes, the
/// banner stayed above the code, and the click seemed to do nothing.
#[test]
fn the_file_banner_shows_the_note_from_any_page_of_the_margin() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.explain_cache_mut().insert(
        explain_file(&root, "src/lib.rs"),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Reads every line. More.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    app.show_file_banner = true;
    app.show_right_panel = true;
    app.margin_tab = crate::MarginTab::Calls;
    // The banner says the note's first sentence.
    let sent = click(sim_of(&app), "Reads every line");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Explain(crate::ExplainMsg::Show(..)))),
        "{sent:?}"
    );
    for message in sent {
        let _ = app.update(message);
    }
    assert_eq!(app.margin_tab, crate::MarginTab::Notes);
    assert_eq!(
        app.proj.explain.view,
        Some(explain_file(&root, "src/lib.rs"))
    );
    // The margin says it now, and the banner no longer says it twice.
    let mut sim = sim_of(&app);
    assert!(
        text_at(&mut sim, |t| t == "Reads every line", 0).is_none(),
        "the banner stayed"
    );
}

/// The same mark in the outline's one-line summaries and in the call flow's
/// lists: shown there without it, an unchecked summary read as current, and
/// no test said so.
#[test]
fn an_unchecked_summary_is_marked_in_the_outline_and_the_call_flow() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let lib = root.join("src/lib.rs");
    let node = |name: &str| crate::explain::Node::Function {
        file: lib.clone(),
        name: name.into(),
        ordinal: 0,
    };
    let unchecked = crate::explain::Cached {
        calls: Vec::new(),
        summary: "Kept from before. More.".into(),
        prompt_hash: 1,
        detail: None,
        basis: Some(crate::explain::Basis {
            inputs: 2,
            source: None,
            unchecked: true,
            recipe: crate::explain::BASIS_RECIPE,
        }),
    };
    app.explain_cache_mut()
        .insert(node("line_0"), unchecked.clone());
    app.explain_cache_mut().insert(node("line_1"), unchecked);
    let marked = format!("{} Kept from before", crate::app::UNCHECKED_MARK);

    app.show_inline_summaries = true;
    let symbol = |name: &str, line: usize| clew_protocol::Symbol {
        name: name.into(),
        kind: "function".into(),
        line,
        end_line: line,
    };
    app.proj.panes[0].as_mut().unwrap().symbols = vec![symbol("line_0", 1)];
    let mut sim = sim_elem(super::outline_content(&app));
    assert!(shows(&mut sim, &marked), "the outline");
    drop(sim);

    // `line_1` calls `line_0`.
    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 1,
            callers,
            callees,
        };
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call("line_0", vec![1], vec![]),
                    call("line_1", vec![], vec![0]),
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    let rows = super::call_flow_rows(&app, &node("line_1"));
    let mut sim = sim_elem(iced::widget::Column::with_children(rows).into());
    assert!(shows(&mut sim, &marked), "CALLS");
}

/// A feature is called the same wherever it is named: a sidebar view and
/// the palette's command for it, a shortcut's name and its menu title, a ⋯
/// row and the view or page it opens. And the reader's own notes and the
/// call hierarchy are not called what the margin's tabs are.
#[test]
fn a_feature_is_called_the_same_wherever_it_is_named() {
    use crate::SidebarTab as T;
    use crate::keymap::Action;
    let same = |a: &str, b: &str| {
        let bare = |s: &str| s.trim_end_matches('…').to_lowercase();
        bare(a) == bare(b)
    };
    let app = reader_app();
    let commands = app.palette_commands();
    for tab in [
        T::Files,
        T::Search,
        T::Semantic,
        T::Marks,
        T::Trail,
        T::Calls,
        T::Flow,
        T::Imports,
        T::Walk,
        T::Notes,
        T::Docs,
    ] {
        let title = format!("Sidebar: {}", super::sidebar::tab_name(tab));
        assert!(
            commands.iter().any(|c| same(&c.title, &title)),
            "no palette command is called {title:?}"
        );
    }
    for action in [
        Action::ProjectSearch,
        Action::ZoomIn,
        Action::ZoomOut,
        Action::ZoomReset,
        Action::Walkthrough,
    ] {
        assert!(
            same(action.label(), action.menu().title),
            "{action:?}: {:?} vs {:?}",
            action.label(),
            action.menu().title
        );
    }
    let tab = super::sidebar::tab_name;
    assert!(same(Action::ProjectSearch.label(), tab(T::Search)));
    assert!(same(Action::Walkthrough.label(), tab(T::Walk)));
    for margin in ["Explanations", "Calls"] {
        for t in [T::Notes, T::Calls] {
            assert!(
                !same(tab(t), margin),
                "{t:?} is called the margin's {margin}"
            );
        }
    }
}

/// An icon stands for one thing: what has one name has one icon wherever
/// it is (the strip, the ⋯ menu, the ☰ menu, the sidebar), and what is
/// another thing has another icon — the Overview, the glossary and the API
/// docs were all books, Open Folder and Open Remote each had two. A file's
/// view of the imports or the calls and the project's graph of them are one
/// thing, seen at two sizes.
#[test]
fn an_icon_stands_for_one_thing() {
    use super::toolbar::{
        STRIP_FOOT, STRIP_TOP, TOOLS_MENU_ROWS, app_menu_head, strip_tool, tools_row,
    };
    use crate::SidebarTab as T;
    let app = reader_app();
    let mut named: Vec<(String, crate::glyph::Glyph)> = Vec::new();
    for tool in STRIP_TOP.into_iter().chain(STRIP_FOOT) {
        let (glyph, name, ..) = strip_tool(&app, tool);
        named.push((name.to_string(), glyph));
    }
    for row in TOOLS_MENU_ROWS {
        let (glyph, name, _) = tools_row(&app, row);
        named.push((name, glyph));
    }
    for row in super::toolbar::RUN_MENU_ROWS {
        let (glyph, name, _) = super::toolbar::run_row(&app, row);
        named.push((name.to_string(), glyph));
    }
    for (glyph, name, ..) in app_menu_head(&app) {
        named.push((name.to_string(), glyph));
    }
    for tab in [
        T::Files,
        T::Search,
        T::Semantic,
        T::Marks,
        T::Trail,
        T::Calls,
        T::Flow,
        T::Imports,
        T::Walk,
        T::Notes,
        T::Docs,
    ] {
        named.push((
            super::sidebar::tab_name(tab).to_string(),
            super::sidebar::tab_glyph(tab),
        ));
    }
    let bare = |s: &str| s.trim_end_matches('…').to_lowercase();
    let one_thing = [
        ("imports", "import graph"),
        ("call hierarchy", "call graph"),
        // The bug opens the Run menu, whose Debug is the bug's own.
        ("run and debug", "debug"),
    ];
    for (i, (a, glyph_a)) in named.iter().enumerate() {
        for (b, glyph_b) in &named[i + 1..] {
            let (a, b) = (bare(a), bare(b));
            if a == b
                || one_thing
                    .iter()
                    .any(|&(x, y)| (a == x && b == y) || (a == y && b == x))
            {
                assert_eq!(glyph_a, glyph_b, "{a:?} has two icons");
            } else {
                assert_ne!(glyph_a, glyph_b, "{a:?} and {b:?} share an icon");
            }
        }
    }
}

/// The map's header says its views in words, the one in effect lit and
/// pressing nothing: shapes for 2D and the map read as ◇ and ▽.
#[test]
fn the_maps_header_says_its_views_in_words() {
    let mut app = reader_app();
    app.window_width = WINDOW.width;
    app.window_height = WINDOW.height;
    let header = |app: &App| {
        super::graph::graph_modal_frame(
            "Call Graph",
            None,
            None,
            true,
            false,
            app.graph_3d,
            false,
            false,
            None,
            None,
            super::PickShown::Row(None),
            WINDOW,
            iced::widget::space().into(),
        )
    };
    let mut sim = sim_elem(header(&app));
    for said in ["2D", "3D", "Graph", "List"] {
        assert!(shows(&mut sim, said), "{said}");
    }
    drop(sim);
    app.graph_3d = false;
    assert!(click(sim_elem(header(&app)), "2D").is_empty(), "in effect");
    assert!(matches!(
        click(sim_elem(header(&app)), "3D").as_slice(),
        [Message::Graph(crate::GraphMsg::Toggle3D)]
    ));
    assert!(
        click(sim_elem(header(&app)), "Graph").is_empty(),
        "in effect"
    );
    assert!(matches!(
        click(sim_elem(header(&app)), "List").as_slice(),
        [Message::Graph(crate::GraphMsg::OverlayViewToggle)]
    ));
}

/// The margin's History lists the file's commits (subject, then who and
/// when), each one opening Time Travel at it; and it says so while they
/// come, and when there are none — not links that do what the sheet's
/// header buttons already do.
#[test]
fn the_margin_history_lists_the_files_commits() {
    let mut app = reader_app();
    let abs = app.active_viewer().unwrap().abs.clone();
    app.show_right_panel = true;
    app.margin_tab = crate::MarginTab::History;
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Reading the file's history"));
    assert!(shows(&mut sim, "Why is this here?"));
    assert!(!shows(&mut sim, "Changes since the last commit"));
    assert!(!shows(&mut sim, "This file through time"));
    drop(sim);

    app.proj.margin_history = Some((abs.clone(), Some(Ok(vec![]))));
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "No Commit Has Touched This File Yet"));
    drop(sim);

    let commit = |sha: &str, subject: &str| crate::git::HistCommit {
        sha: sha.into(),
        author: "Ada".into(),
        time: 0,
        subject: subject.into(),
        path: "src/lib.rs".into(),
    };
    app.proj.margin_history = Some((
        abs.clone(),
        Some(Ok(vec![
            commit("bbbbbbb2222", "Read lines lazily"),
            commit("aaaaaaa1111", "First reader"),
        ])),
    ));
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Read lines lazily"));
    assert!(
        shows(&mut sim, "aaaaaaa by Ada"),
        "its short sha and author"
    );
    // Headed as the Calls tab's lists are, in the margin's one style.
    assert!(shows(&mut sim, "COMMITS TO THIS FILE"));
    drop(sim);
    let sent = click(sim_of(&app), "First reader");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::TimeTravel(crate::TimeTravelMsg::StartAt { sha }) if sha == "aaaaaaa1111"
        )),
        "{sent:?}"
    );
    // Its commits are a list of their own, as voice counts them: "the
    // second one" is the second commit, whatever list was drawn before.
    let targets = crate::ui::heard::gather(&app);
    let place = |subject: &str| {
        targets
            .iter()
            .find(|t| t.title.contains(subject) && t.row.is_some())
            .and_then(|t| t.row)
            .unwrap_or_else(|| panic!("{subject} is no row"))
    };
    let (newest, oldest) = (place("Read lines lazily"), place("First reader"));
    assert_eq!((newest.1, oldest.1), (1, 2));
    assert_eq!(newest.0, oldest.0, "one list");
    assert!(
        targets
            .iter()
            .filter(|t| t.row.is_some_and(|(list, _)| list == newest.0))
            .count()
            == 2,
        "the list holds only the commits"
    );

    // Another file's commits are not this one's.
    app.proj.margin_history = Some((
        abs.with_file_name("other.rs"),
        Some(Ok(vec![commit("ccccccc3333", "Elsewhere")])),
    ));
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, "Elsewhere"));
    assert!(shows(&mut sim, "Reading the file's history"));
}

/// A function no commit has yet — every line of it added since HEAD — has
/// no history of its own: the margin says so over the file's commits, which
/// are not its, and offers no "This function through time", which only
/// answered that git had none.
#[test]
fn the_margin_history_says_a_new_function_is_not_committed() {
    let mut app = reader_app();
    let abs = app.active_viewer().unwrap().abs.clone();
    app.show_right_panel = true;
    app.margin_tab = crate::MarginTab::History;
    {
        let v = app.proj.panes[0].as_mut().unwrap();
        v.symbols = vec![crate::outline::Symbol {
            name: "helper".into(),
            kind: "function".into(),
            line: 3,
            end_line: 5,
        }];
        v.caret = Some((3, 0));
    }
    app.proj.explain.view = Some(crate::explain::Node::Function {
        file: abs.clone(),
        name: "helper".into(),
        ordinal: 0,
    });
    app.proj.margin_history = Some((abs.clone(), Some(Ok(vec![]))));
    let git = |kind: clew_protocol::ChangeKind| {
        let mut status = vec![None; 400];
        for line in status.iter_mut().take(5).skip(2) {
            *line = Some(kind);
        }
        Some(Arc::new(clew_protocol::GitInfo {
            blame: Vec::new(),
            status,
            deleted_at: Default::default(),
        }))
    };

    // Committed and since changed: its history is there to read.
    app.proj.panes[0].as_mut().unwrap().git = git(clew_protocol::ChangeKind::Modified);
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "This function through time"));
    assert!(!shows(&mut sim, "is not in any commit yet"));
    drop(sim);

    // All of it new.
    app.proj.panes[0].as_mut().unwrap().git = git(clew_protocol::ChangeKind::Added);
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "“helper” is not in any commit yet."));
    drop(sim);
    // Its own history is not offered — but its link keeps its place,
    // inert, so the paid one never comes under a click aimed at it.
    assert!(click(sim_of(&app), "This function through time").is_empty());
    assert!(shows(&mut sim_of(&app), "Why is this here?"));
    // On a blank line there is nothing to ask why of: nothing to pay for.
    {
        let v = app.proj.panes[0].as_mut().unwrap();
        Arc::make_mut(&mut v.lines)[3] = crate::highlight::plain_lines("    \n")[0].clone();
    }
    assert!(click(sim_of(&app), "Why is this here?").is_empty());
    app.proj.panes[0].as_mut().unwrap().caret = Some((4, 0));
    assert!(matches!(
        click(sim_of(&app), "Why is this here?").as_slice(),
        [Message::TimeTravel(crate::TimeTravelMsg::WhyIsThisHere)]
    ));
}

/// A call row in a narrow margin puts its place under the name instead of
/// running it off the edge, where name and place read as one clipped word.
#[test]
fn a_call_row_wraps_its_place_in_a_narrow_margin() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let lib = root.join("src/lib.rs");
    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 12,
            callers,
            callees,
        };
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call("work", vec![1], vec![]),
                    call("read_lines_lazily", vec![], vec![0]),
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    let node = crate::explain::Node::Function {
        file: lib,
        name: "work".into(),
        ordinal: 0,
    };
    const NARROW: f32 = 160.0;
    let mut sim = sim_elem(
        container(iced::widget::Column::with_children(super::call_flow_rows(
            &app, &node,
        )))
        .width(NARROW)
        .into(),
    );
    let name = text_at(&mut sim, |t| t == "read_lines_lazily", 0).expect("the caller");
    let place = text_at(&mut sim, |t| t == "src/lib.rs", 0).expect("its place");
    assert!(
        place.x + place.width <= NARROW + 0.5,
        "inside the margin: {place:?}"
    );
    assert!(place.y > name.y, "under the name: {name:?} {place:?}");
}

/// M10: a name longer than the margin is cut with an ellipsis beside its
/// arrow, whole where the pointer rests: it wrapped under its arrow, left
/// alone on the line above, and ran past the margin's edge unmarked.
#[test]
fn a_long_name_in_the_call_flow_is_cut_beside_its_arrow() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let lib = root.join("src/lib.rs");
    let long = "test_tax_is_on_the_discounted_amount_for_members";
    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 12,
            callers,
            callees,
        };
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![call("work", vec![1], vec![]), call(long, vec![], vec![0])],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    let node = crate::explain::Node::Function {
        file: lib,
        name: "work".into(),
        ordinal: 0,
    };
    app.right_width = 220.0;
    let rows = || -> Element<'_, Message> {
        container(iced::widget::Column::with_children(super::call_flow_rows(
            &app, &node,
        )))
        .width(app.right_width)
        .into()
    };
    let mut sim = sim_elem(rows());
    assert!(!shows(&mut sim, long), "whole, past the margin's edge");
    let name = text_at(
        &mut sim,
        |t| t.starts_with("test_tax_is") && t.ends_with('…'),
        0,
    )
    .expect("the name, cut");
    let arrow = text_at(&mut sim, |t| t == "←", 0).expect("its arrow");
    assert!(
        (name.center_y() - arrow.center_y()).abs() < 3.0 && name.x > arrow.x,
        "beside its arrow: {arrow:?} {name:?}"
    );
    assert!(
        name.x + name.width <= app.right_width,
        "inside the margin: {name:?}"
    );
    drop(sim);
    // Whole where the pointer rests.
    super::tip::warm_now();
    let mut sim = sim_elem(rows());
    sim.point_at(name.center());
    let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
        position: name.center(),
    })]);
    assert!(shows(&mut sim, long), "its whole name on hover");
}

/// A chain whose entry takes most of the margin's line has its steps on
/// the line under it, set in: beside it, a step wider than the room left
/// was cut at the margin's edge ("total(").
#[test]
fn a_long_entry_puts_its_chain_under_it() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let lib = root.join("src/lib.rs");
    // As the reviewer saw it: "test_member_pays_less() [test] › total(".
    let long_entry = "test_member_pays_less";
    let step = "total";
    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 1,
            callers,
            callees,
        };
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call(long_entry, vec![], vec![1]),
                    call(step, vec![0], vec![2]),
                    call("work", vec![1], vec![]),
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    let symbol = |name: &str, line: usize, entry: Option<crate::index::EntryKind>| {
        crate::index::SymbolEntry {
            owner: None,
            name: name.into(),
            kind: "function".into(),
            rel: "src/lib.rs".into(),
            abs: lib.clone(),
            line,
            is_test: false,
            entry,
        }
    };
    app.proj.symbol_index_by_file.insert(
        lib.clone(),
        std::sync::Arc::new(vec![
            symbol(long_entry, 1, Some(crate::index::EntryKind::Main)),
            symbol(step, 2, None),
            symbol("work", 3, None),
        ]),
    );
    app.proj.symbol_index_rev += 1;
    crate::fonts::load();
    let width = super::panes::margin_w(&app) - 24.0;
    let node = crate::explain::Node::Function {
        file: lib.clone(),
        name: "work".into(),
        ordinal: 0,
    };
    let mut sim = iced_test::Simulator::with_size(
        Default::default(),
        Size::new(width, 600.0),
        Element::from(iced::widget::Column::with_children(super::call_flow_rows(
            &app, &node,
        ))),
    );
    let entry = text_at(&mut sim, move |t| t.starts_with(long_entry), 0).expect("the entry");
    let next = text_at(&mut sim, move |t| t.starts_with(step), 0).expect("the step after it");
    assert!(
        next.y > entry.y + entry.height / 2.0,
        "under the entry: {entry:?} {next:?}"
    );
    // Set in under the entry, not run on past it: beside it, the room
    // left was too little for the step, which was cut.
    assert!(
        next.x > entry.x && next.x < entry.x + 40.0,
        "set in: {entry:?} {next:?}"
    );
    let whole = super::steady::width_of(&format!("{step}()"), super::ts::SMALL, crate::fonts::UI);
    assert!(
        next.width >= whole * 0.9,
        "whole, not cut: {next:?} of {whole}"
    );
}

/// L5: an entry's tag stays on one line in Chinese — "测试" was set a
/// character to a line beside a long test's name, the row as tall as two.
#[test]
fn an_entrys_tag_stays_on_one_line_in_chinese() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let lib = root.join("src/lib.rs");
    let long_entry = "test_tax_is_on_the_discounted_amount";
    let step = "total";
    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 1,
            callers,
            callees,
        };
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call(long_entry, vec![], vec![1]),
                    call(step, vec![0], vec![2]),
                    call("work", vec![1], vec![]),
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    let symbol = |name: &str, line: usize, entry: Option<crate::index::EntryKind>| {
        crate::index::SymbolEntry {
            owner: None,
            name: name.into(),
            kind: "function".into(),
            rel: "src/lib.rs".into(),
            abs: lib.clone(),
            line,
            is_test: name == long_entry,
            entry,
        }
    };
    app.proj.symbol_index_by_file.insert(
        lib.clone(),
        std::sync::Arc::new(vec![
            symbol(long_entry, 1, None),
            symbol(step, 2, None),
            symbol("work", 3, None),
        ]),
    );
    app.proj.symbol_index_rev += 1;
    crate::fonts::load();
    let width = super::panes::margin_w(&app) - 24.0;
    let node = crate::explain::Node::Function {
        file: lib.clone(),
        name: "work".into(),
        ordinal: 0,
    };
    let tag = crate::i18n::with_lang(crate::i18n::Lang::Zh, || {
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 600.0),
            Element::from(iced::widget::Column::with_children(super::call_flow_rows(
                &app, &node,
            ))),
        );
        text_at(&mut sim, |t| t == "测试", 0)
    });
    let tag = tag.expect("the test's tag");
    let line = super::steady::width_of("测", super::ts::CAPTION, crate::fonts::UI);
    assert!(
        tag.width >= 1.5 * line && tag.height < 1.6 * super::ts::CAPTION * 1.3,
        "on one line: {tag:?}"
    );
}

/// The REACHED FROM section: the chain from an entry point down to the
/// explained function, entry first, each step a button; an entry point says
/// so instead; a function no entry reaches says that; and a project without
/// any entry point shows no section at all.
#[test]
fn the_call_flow_shows_how_an_entry_point_reaches_the_function() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let lib = root.join("src/lib.rs");
    let node = |name: &str| crate::explain::Node::Function {
        file: lib.clone(),
        name: name.into(),
        ordinal: 0,
    };
    // main → run → work; test_work → work, tested; alone is called by
    // nobody.
    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 1,
            callers,
            callees,
        };
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call("main", vec![], vec![1]),
                    call("run", vec![0], vec![2]),
                    call("work", vec![1, 3], vec![]),
                    call("test_work", vec![], vec![2, 5]),
                    call("alone", vec![], vec![]),
                    call("tested", vec![3], vec![]),
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    // No entry point in the index: no section.
    let mut sim = sim_elem(
        iced::widget::Column::with_children(super::call_flow_rows(&app, &node("work"))).into(),
    );
    assert!(
        !shows(&mut sim, "REACHED FROM"),
        "a library has no chains to show"
    );
    drop(sim);

    let symbol =
        |name: &str, line: usize, entry: Option<crate::index::EntryKind>, is_test: bool| {
            crate::index::SymbolEntry {
                owner: None,
                name: name.into(),
                kind: "function".into(),
                rel: "src/lib.rs".into(),
                abs: lib.clone(),
                line,
                is_test,
                entry,
            }
        };
    app.proj.symbol_index_by_file.insert(
        lib.clone(),
        std::sync::Arc::new(vec![
            symbol("main", 1, Some(crate::index::EntryKind::Main), false),
            symbol("run", 2, None, false),
            symbol("work", 3, None, false),
            symbol("test_work", 4, None, true),
            symbol("alone", 5, None, false),
            symbol("tested", 6, None, false),
        ]),
    );
    app.proj.symbol_index_rev += 1;
    let mut sim = sim_elem(
        iced::widget::Column::with_children(super::call_flow_rows(&app, &node("work"))).into(),
    );
    assert!(shows(&mut sim, "REACHED FROM"));
    assert!(shows(&mut sim, "main"), "the entry heads the chain");
    assert!(shows(&mut sim, "run"), "the step between");
    assert!(shows(&mut sim, "test_work"), "the test that calls it");
    assert!(
        text_at(&mut sim, |t| t.contains("test_work"), 1).is_none(),
        "a test that calls it itself is said once, under TESTS: not again \
         as a one-step chain"
    );
    drop(sim);
    // Where the margin is narrow, the chain runs on under its second
    // step, not flush left under its entry: "work()" alone at a line's
    // start read as a chain of its own.
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    let mut sim = iced_test::Simulator::with_size(
        Default::default(),
        Size::new(150.0, 400.0),
        Element::from(iced::widget::Column::with_children(super::call_flow_rows(
            &app,
            &node("work"),
        ))),
    );
    let entry = text_at(&mut sim, |t| t == "main()", 0).expect("the entry");
    let last = text_at(&mut sim, |t| t == "work()", 0).expect("the last step");
    assert!(last.y > entry.y + 4.0, "wrapped: {entry:?} {last:?}");
    assert!(
        last.x > entry.x + 20.0,
        "under its second step: {entry:?} {last:?}"
    );
    drop(sim);
    // Reached by a test alone: TESTS says so, and there is no chain to
    // show — nor a claim that nothing reaches it.
    let mut sim = sim_elem(
        iced::widget::Column::with_children(super::call_flow_rows(&app, &node("tested"))).into(),
    );
    assert!(shows(&mut sim, "test_work"));
    assert!(!shows(&mut sim, "REACHED FROM"));
    assert!(!shows(&mut sim, "No entry point reaches this"));
    drop(sim);
    let mut sim = sim_elem(
        iced::widget::Column::with_children(super::call_flow_rows(&app, &node("main"))).into(),
    );
    assert!(shows(&mut sim, "Entry point: main"));
    drop(sim);
    let mut sim = sim_elem(
        iced::widget::Column::with_children(super::call_flow_rows(&app, &node("alone"))).into(),
    );
    assert!(shows(&mut sim, "No entry point reaches this"));
    drop(sim);
    let mut sim = sim_elem(
        iced::widget::Column::with_children(super::call_flow_rows(&app, &node("test_work"))).into(),
    );
    assert!(
        !shows(&mut sim, "REACHED FROM"),
        "a test is an entry of its own kind"
    );
    drop(sim);
    // A test whose name is longer than the margin's line: cut with an
    // ellipsis, its tag inside the margin — its tag ran past the edge.
    let long = "test_tax_is_on_the_discounted_amount_after_every_rule";
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call(long, vec![], vec![1]),
                    call("total", vec![0], vec![2]),
                    call("discounts", vec![1], vec![]),
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    app.proj.symbol_index_by_file.insert(
        lib.clone(),
        std::sync::Arc::new(vec![
            symbol(long, 1, None, true),
            symbol("total", 2, None, false),
            symbol("discounts", 3, None, false),
        ]),
    );
    app.proj.symbol_index_rev += 1;
    app.proj.project_calls.graph_rev += 1;
    let width = super::panes::margin_w(&app);
    let mut sim = iced_test::Simulator::with_size(
        Default::default(),
        Size::new(width, 400.0),
        Element::from(iced::widget::Column::with_children(super::call_flow_rows(
            &app,
            &node("discounts"),
        ))),
    );
    let name = text_at(&mut sim, |t| t.starts_with("test_tax"), 0).expect("the test");
    let tag = text_at(&mut sim, |t| t == "test", 0).expect("its tag");
    assert!(
        tag.x + tag.width <= width,
        "past the edge: {tag:?} in {width}"
    );
    assert!(name.x + name.width <= tag.x, "{name:?} {tag:?}");
}

/// The graph overlays' MOST CHANGED section lists the hottest files with
/// their counts (a loading note before the history arrives, nothing for a
/// project without one), and the calls overlay files entry points under
/// their own heading, out of the "uncalled" list.
#[test]
fn the_overlays_list_the_most_changed_files_and_the_entry_points() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    assert!(super::churn_rows(&app).is_empty(), "no history: no section");
    app.proj.churn_loading = true;
    let mut sim = sim_elem(iced::widget::Column::with_children(super::churn_rows(&app)).into());
    assert!(shows(&mut sim, "Reading the change history"));
    drop(sim);
    app.proj.churn_loading = false;
    app.proj.churn = Some(std::sync::Arc::new(crate::Churn::from_files(
        &root,
        vec![
            clew_protocol::FileChurn {
                rel: "src/hot.rs".into(),
                commits: 7,
                last: 0,
            },
            clew_protocol::FileChurn {
                rel: "src/lib.rs".into(),
                commits: 1,
                last: 0,
            },
        ],
        300,
    )));
    let mut sim = sim_elem(iced::widget::Column::with_children(super::churn_rows(&app)).into());
    assert!(shows(&mut sim, "MOST CHANGED (LAST 300 COMMITS)"));
    assert!(shows(&mut sim, "hot.rs"));
    assert!(shows(&mut sim, "7 commits"));
    assert!(shows(&mut sim, "1 commit"));
    drop(sim);

    // main is an entry point; helper is uncalled; a test is neither.
    let lib = root.join("src/lib.rs");
    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 1,
            callers,
            callees,
        };
    let g = crate::projectcalls::ProjectCallGraph::from_wire(
        clew_protocol::CallGraph {
            nodes: vec![
                call("main", vec![], vec![]),
                call("helper", vec![], vec![]),
                call("test_it", vec![], vec![]),
            ],
        },
        |rel| root.join(rel),
    )
    .expect("a call graph");
    let symbol =
        |name: &str, line: usize, entry: Option<crate::index::EntryKind>, is_test: bool| {
            crate::index::SymbolEntry {
                owner: None,
                name: name.into(),
                kind: "function".into(),
                rel: "src/lib.rs".into(),
                abs: lib.clone(),
                line,
                is_test,
                entry,
            }
        };
    app.proj.symbol_index_by_file.insert(
        lib.clone(),
        std::sync::Arc::new(vec![
            symbol("main", 1, Some(crate::index::EntryKind::Main), false),
            symbol("helper", 1, None, false),
            symbol("test_it", 1, None, true),
        ]),
    );
    let summary = super::calls_summary(&app, &g);
    let named = |ids: &[usize]| {
        ids.iter()
            .map(|&i| g.node(i).name.as_str())
            .collect::<Vec<_>>()
    };
    assert_eq!(summary.entries, [(0, "main")]);
    assert_eq!(
        named(
            &summary
                .uncalled
                .iter()
                .map(|&(id, _)| id)
                .collect::<Vec<_>>()
        ),
        ["helper"]
    );
}

/// What the language reaches without a call naming it is not "uncalled":
/// a property, a special method, the `__init__` of a class that is called,
/// a subclass's override of a called method — as a language server's graph
/// leaves them, with edges to none. A class called nowhere keeps its
/// `__init__` listed, and a function called nowhere is listed.
#[test]
fn the_uncalled_list_leaves_out_what_python_reaches_by_itself() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let shop = root.join("shop.py");
    let src = "\
class Discount:
    def amount_off(self, order):
        return 0

class Bulk(Discount):
    def amount_off(self, order):
        return 1

class Inventory:
    def __init__(self):
        self.tins = {}

    @property
    def count(self):
        return len(self.tins)

    def __repr__(self):
        return 'Inventory'

class Ghost:
    def __init__(self):
        pass

def unused():
    return 1

def main(rule):
    inventory = Inventory()
    rule.amount_off(None)
";
    app.proj.calls_by_file.insert(
        shop.clone(),
        std::sync::Arc::new(crate::projectcalls::FileCalls::read(&shop, src).unwrap()),
    );
    let node = |name: &str, line: usize, callers: Vec<usize>| clew_protocol::CallGraphNode {
        name: name.into(),
        kind: "method".into(),
        file: "shop.py".into(),
        line,
        callers,
        callees: Vec::new(),
    };
    let g = crate::projectcalls::ProjectCallGraph::from_wire(
        clew_protocol::CallGraph {
            nodes: vec![
                node("amount_off", 2, vec![7]),
                node("amount_off", 6, vec![]),
                node("__init__", 10, vec![]),
                node("count", 14, vec![]),
                node("__repr__", 17, vec![]),
                node("__init__", 21, vec![]),
                node("unused", 24, vec![]),
                node("main", 27, vec![]),
            ],
        },
        |rel| root.join(rel),
    )
    .expect("a call graph");
    let summary = super::calls_summary(&app, &g);
    let uncalled: Vec<String> = summary
        .uncalled
        .iter()
        .map(|&(id, _)| format!("{}@{}", g.node(id).name, g.node(id).line))
        .collect();
    assert_eq!(uncalled, ["__init__@21", "main@27", "unused@24"]);
}

/// A project graph's English is said in the reader's language — its
/// words, and the shapes that hold a name — while code stays code; and a
/// section's heading is in capitals only in a language that has them.
#[test]
fn a_project_graphs_words_are_translated() {
    use crate::i18n::{Lang, with_lang};
    with_lang(Lang::Zh, || {
        assert_eq!(super::map_text("inherits"), "继承");
        assert_eq!(super::map_text("handled by"), "处理函数");
        assert_eq!(super::map_text("base 2"), "基类 2");
        assert_eq!(
            super::map_text("MRO: D → B → object"),
            "方法解析顺序：D → B → object"
        );
        assert_eq!(
            super::map_text("id serial (primary key) → users"),
            "id serial (主键) → users"
        );
        assert_eq!(super::map_text("1 lemmas"), "1 条引理");
        assert_eq!(super::map_text("pub use"), "pub use");
        assert_eq!(super::map_text("gen_server:call"), "gen_server:call");
        assert_eq!(
            crate::i18n::caps("入口点（main、路由）"),
            "入口点（main、路由）"
        );
    });
    with_lang(Lang::En, || {
        assert_eq!(super::map_text("inherits"), "inherits");
        assert_eq!(super::map_text("base 2"), "base 2");
        assert_eq!(
            crate::i18n::caps("Entry points (main)"),
            "ENTRY POINTS (MAIN)"
        );
    });
    with_lang(Lang::Fr, || {
        assert_eq!(super::map_text("delegate to profile"), "délègue à profile");
    });
}

/// The Maps overlay's list: the map's counts, and no line on how to read
/// it; its nodes by kind, a row each, with how each is linked at its
/// row's end and nothing under it; nothing yet says so, a failed read
/// says why; the picker names each map; a node defined nowhere is picked
/// from the graph, and opens nothing.
#[test]
fn the_maps_overlay_lists_a_maps_nodes_by_kind() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let mut sim = sim_elem(super::project_maps_body(&app));
    assert!(shows(&mut sim, "No Graphs For This Project"));
    drop(sim);
    app.proj.maps_error = Some("the host refused".into());
    let mut sim = sim_elem(super::project_maps_body(&app));
    assert!(shows(&mut sim, "Couldn't Read The Project's Graphs"));
    assert!(shows(&mut sim, "the host refused"));
    drop(sim);
    app.proj.maps_error = None;
    let node =
        |label: &str, kind: &str, file: &str, line: usize, detail: &str| clew_protocol::MapNode {
            label: label.into(),
            kind: kind.into(),
            file: file.into(),
            line,
            detail: detail.into(),
            fields: Vec::new(),
        };
    app.proj.maps = Arc::new(vec![
        clew_protocol::ProjectMap {
            id: "sql.schema".into(),
            title: "Database schema".into(),
            description: "an arrow is a foreign key".into(),
            nodes: vec![
                node(
                    "orders",
                    "table",
                    "db/schema.sql",
                    7,
                    "id int\nuser_id int → users",
                ),
                node("users", "table", "db/schema.sql", 1, "id int"),
            ],
            edges: vec![clew_protocol::MapEdge {
                from: 0,
                to: 1,
                label: "user_id".into(),
                fields: Vec::new(),
            }],
        },
        clew_protocol::ProjectMap {
            id: "routes".into(),
            title: "Routes".into(),
            description: "a route to its handler".into(),
            nodes: vec![node("GET /users", "route", "", 0, "")],
            edges: Vec::new(),
        },
    ]);
    // How many nodes and arrows, the chips beside the title say: which
    // graph it is, the picker beside them does.
    let maps = crate::Overlay::ProjectMaps;
    assert_eq!(
        super::listed(&app, maps),
        Some(vec!["2 nodes".to_string(), "1 arrow".to_string()])
    );
    let mut sim = sim_elem(super::project_maps_body(&app));
    assert!(!shows(&mut sim, "Database schema, 2 nodes, 1 arrow"));
    // Its line on how to read it is not over the list, in either case.
    assert!(
        text_at(
            &mut sim,
            |t| t.to_lowercase().contains("an arrow is a foreign key"),
            0
        )
        .is_none(),
        "a sentence over the list"
    );
    assert!(shows(&mut sim, "TABLE"));
    assert!(shows(&mut sim, "db/schema.sql:7"));
    // A row a node: its detail was a block of lines under it, a page of
    // them for a graph of any size. It is in the node's panel on the map.
    assert!(
        text_at(&mut sim, |t| t.contains("id int"), 0).is_none(),
        "a node's detail under its row"
    );
    // At its row's end what the arrow says, then where it goes (L4); and
    // of the table it leads to, how many lead to it.
    assert!(shows(&mut sim, "user_id → users"));
    assert!(shows(&mut sim, "linked from 1"));
    drop(sim);
    app.proj.maps_selected = Some("routes".into());
    assert_eq!(
        super::listed(&app, maps),
        Some(vec!["1 node".to_string(), "0 arrows".to_string()])
    );
    let mut sim = sim_elem(super::project_maps_body(&app));
    assert!(shows(&mut sim, "GET /users"));
    drop(sim);
    assert!(super::map_picker(&app).is_some());
    // As wide whichever graph is picked, in every language: as wide as the
    // one picked, it moved the search field beside it at each pick.
    crate::fonts::load();
    for lang in crate::i18n::Lang::ALL {
        crate::i18n::with_lang(lang, || {
            let mut beside = Vec::new();
            for id in ["sql.schema", "routes"] {
                app.proj.maps_selected = Some(id.into());
                let mut sim = sim_elem(
                    iced::widget::row![
                        super::map_picker(&app).unwrap(),
                        iced::widget::text("beside")
                    ]
                    .spacing(8)
                    .into(),
                );
                beside.push(text_at(&mut sim, |t| t == "beside", 0).unwrap().x);
            }
            assert_eq!(beside[0], beside[1], "{lang:?}: the picker's width");
        });
    }
    app.proj.maps_selected = Some("routes".into());
    // Each map by its name alone: a count beside one (where its nodes were
    // all of one kind) read as if the others had nothing in them (L18),
    // and a route and its handler are not two routes (L4).
    assert_eq!(
        super::MapChoice::of(&app.proj.maps[0]).to_string(),
        "Database schema"
    );
    let mut routes = app.proj.maps[1].clone();
    routes
        .nodes
        .push(node("list_users", "handler", "app.py", 3, ""));
    routes.edges.push(clew_protocol::MapEdge {
        from: 0,
        to: 1,
        label: "handled by".into(),
        fields: Vec::new(),
    });
    assert_eq!(super::MapChoice::of(&routes).to_string(), "Routes");
    // From the graph: a node opens where it is defined; one defined nowhere,
    // nothing.
    let layout = crate::app::project_map_layout(&app.proj.maps[0], &root);
    let canvas =
        super::GraphCanvas::new(&layout, 1, crate::Overlay::ProjectMaps, true, true, false);
    let orders = layout
        .nodes
        .iter()
        .position(|n| n.label == "orders")
        .unwrap();
    assert!(matches!(
        canvas.open_message(orders),
        Some(Message::Graph(GraphMsg::OverlayOpenAt { abs, line: 7 })) if abs == root.join("db/schema.sql")
    ));
    let layout = crate::app::project_map_layout(&app.proj.maps[1], &root);
    let canvas =
        super::GraphCanvas::new(&layout, 1, crate::Overlay::ProjectMaps, true, true, false);
    assert!(canvas.open_message(0).is_none());
    // It is picked all the same: what it is linked with is what there is
    // to read of it.
    assert!(matches!(
        canvas.pick_message(0),
        Some(Message::Graph(GraphMsg::Picked(Some(pick)))) if pick.open.is_none()
    ));
}

/// The type map's list: the counts, the most referenced types, the base
/// types and the most dependent ones, each row opening its definition;
/// an empty map says so, or that the index is being built.
#[test]
fn the_type_map_lists_the_most_referenced_and_base_types() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // An index built, and no types in it.
    app.proj.docs.generation = 1;
    let mut sim = sim_elem(super::project_types_body(&app));
    assert!(shows(&mut sim, "No Types Found"));
    drop(sim);
    let item = |name: &str, kind: &str, line: usize, signature: &str, refs: &[&str]| {
        clew_protocol::DocItem {
            name: name.into(),
            kind: kind.into(),
            signature: signature.into(),
            doc: String::new(),
            line,
            public: true,
            children: Vec::new(),
            refs: refs.iter().map(|r| r.to_string()).collect(),
        }
    };
    let files = vec![clew_protocol::DocFile {
        doc: String::new(),
        rel: "src/lib.rs".into(),
        items: vec![
            item(
                "Order",
                "struct",
                1,
                "pub struct Order {",
                &["Customer", "Priced"],
            ),
            item("Customer", "struct", 8, "pub struct Customer {", &[]),
            item("Priced", "trait", 12, "pub trait Priced {", &[]),
            item("Sale", "struct", 20, "pub struct Sale {", &["Customer"]),
        ],
    }];
    let mut structure = clew_protocol::StructureIndex::default();
    structure
        .by_type
        .entry("Sale".into())
        .or_default()
        .traits
        .push("Priced".into());
    app.proj.type_graph = std::sync::Arc::new(crate::typegraph::TypeGraph::build(
        &root, &files, &structure,
    ));
    // How many of each: the chips beside the title, not a line of the
    // list.
    let types = crate::Overlay::ProjectTypes;
    assert_eq!(
        super::listed(&app, types).expect("types listed"),
        ["4 types", "4 relations", "1 inheritance link"]
    );
    let mut sim = sim_elem(super::project_types_body(&app));
    assert!(!shows(&mut sim, "4 types, 4 relations, 1 inheritance link"));
    // Each ranking headed in plain words, as the Import Graph's are: a
    // heading said its ranking twice, once in brackets.
    assert!(shows(&mut sim, "MOST USED"));
    assert!(shows(&mut sim, "Customer"));
    // In words, as its panel heads them: "2 ←" and "→ 2" were arrows to
    // a number.
    assert!(shows(&mut sim, "used by 2"), "Customer is named twice");
    assert!(shows(&mut sim, "BASE TYPES"));
    assert!(shows(&mut sim, "1 subtype"));
    assert!(shows(&mut sim, "USES THE MOST"));
    assert!(!shows(&mut sim, "("), "no heading in brackets");
    assert!(shows(&mut sim, "uses 2"), "Order names two");
    drop(sim);
    // None inherits: the count says none — in French too, where nought takes
    // the singular.
    let structured = std::mem::replace(
        &mut app.proj.type_graph,
        std::sync::Arc::new(crate::typegraph::TypeGraph::build(
            &root,
            &files,
            &Default::default(),
        )),
    );
    let links = |app: &App| super::listed(app, types).expect("types listed").pop();
    assert_eq!(links(&app).as_deref(), Some("0 inheritance links"));
    crate::i18n::with_lang(crate::i18n::Lang::Fr, || {
        assert_eq!(links(&app).as_deref(), Some("0 lien d’héritage"));
    });
    app.proj.type_graph = structured;
    // A node of the type map opens its definition at its line.
    let layout = crate::graphlayout::layout(
        vec![crate::graphlayout::NodeInput {
            label: "Customer".into(),
            file: root.join("src/lib.rs"),
            line: 8,
            weight: 1.0,
            cyclic: false,
        }],
        Vec::new(),
    );
    let canvas =
        super::GraphCanvas::new(&layout, 1, crate::Overlay::ProjectTypes, true, true, false);
    assert!(matches!(
        canvas.open_message(0),
        Some(Message::Graph(GraphMsg::OverlayOpenAt { abs, line: 8 })) if abs == root.join("src/lib.rs")
    ));
}

/// The last run's trace in the views: the debug panel counts its stops and
/// offers the walkthrough, the WALK tab offers it too, a `@trace` scope has a
/// label, and the calls overlay lists the functions the run stopped in with
/// their counts.
/// A plain run's panel is its output and how it ended: titled Run, its exit
/// code said, no stack, variables or watches, nothing to step, and Stop
/// gone quiet once the program is. A debug run keeps its columns, and its
/// Stop goes quiet too when it ends.
#[test]
fn a_plain_runs_panel_is_its_output_and_how_it_ended() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let session = |status, exit_code| crate::DebugSession {
        client: None,
        status,
        exit_code,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: vec![("stdout".into(), "Sencha    37.50\n".into())],
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    };
    let stops = |app: &App| {
        pressing(|| super::debug_panel(app), "Stop")
            .iter()
            .any(|m| matches!(m, Message::Debug(DebugMsg::Stop)))
    };
    app.debug.no_debug = true;
    app.debug.session = Some(session(crate::DebugStatus::Running, None));
    {
        let mut sim = sim_elem(super::debug_panel(&app));
        assert!(shows(&mut sim, "Run"));
        assert!(shows(&mut sim, "Sencha    37.50"));
        assert!(!shows(&mut sim, "CALL STACK"));
        assert!(pressing(|| super::debug_panel(&app), "Continue").is_empty());
    }
    assert!(stops(&app), "a running program can be stopped");
    app.debug.session = Some(session(crate::DebugStatus::Terminated, Some(0)));
    {
        let mut sim = sim_elem(super::debug_panel(&app));
        assert!(shows(&mut sim, "exited with code 0"));
        assert!(!shows(&mut sim, "terminated"));
    }
    assert!(!stops(&app), "nothing is left to stop");
    // Ended with nothing printed: said so — and, stopped by the reader,
    // that it was stopped, not that it ran to its end.
    let mut quiet = session(crate::DebugStatus::Terminated, None);
    quiet.output.clear();
    app.debug.session = Some(quiet);
    assert!(shows(
        &mut sim_elem(super::debug_panel(&app)),
        "The program printed nothing."
    ));
    app.debug.stopped_by_reader = true;
    assert!(shows(
        &mut sim_elem(super::debug_panel(&app)),
        "Stopped before the program printed anything."
    ));
    app.debug.stopped_by_reader = false;
    app.debug.no_debug = false;
    app.debug.session = Some(session(crate::DebugStatus::Terminated, None));
    {
        // A debug run that ended without ever stopping: still a debug run,
        // but its output has the panel — its stack and variables were empty.
        let mut sim = sim_elem(super::debug_panel(&app));
        assert!(shows(&mut sim, "Debug"));
        assert!(shows(&mut sim, "terminated"));
        assert!(
            pressing(|| super::debug_panel(&app), "Debug again")
                .iter()
                .any(|m| matches!(m, Message::Debug(DebugMsg::Again)))
        );
        assert!(!shows(&mut sim, "CALL STACK"));
    }
    assert!(!stops(&app));
    // L12: one that stopped on its way, ended with nothing left of a stop
    // to show: its output has the panel too — its empty stack and
    // variables kept two thirds of it, "3" wrapped under "Darjeeling
    // left:" — and Walk this run stays.
    app.debug.trace = vec![crate::TraceStop {
        reason: "breakpoint".into(),
        frames: Vec::new(),
    }];
    app.debug.trace_rev += 1;
    {
        let mut sim = sim_elem(super::debug_panel(&app));
        assert!(!shows(&mut sim, "CALL STACK"));
        assert!(shows(&mut sim, "Walk this run"));
    }
    // One that stopped and still shows where keeps its columns.
    let mut stopped = session(crate::DebugStatus::Terminated, None);
    stopped.frames = vec![crate::dap::StackFrame {
        id: 1,
        name: "main".into(),
        path: Some(root.join("main.py")),
        line: 3,
        column: 1,
    }];
    app.debug.session = Some(stopped);
    let mut sim = sim_elem(super::debug_panel(&app));
    assert!(shows(&mut sim, "CALL STACK"));
    drop(sim);
    // Narrow, a long path is cut from its start, so its file and line
    // stay: cut at its end, "teashop/checkout.py:" lost the line, the one
    // thing it is read for.
    let mut deep = session(crate::DebugStatus::Terminated, None);
    deep.frames = vec![crate::dap::StackFrame {
        id: 1,
        name: "total".into(),
        path: Some(root.join("teashop/pricing/rules/discounts/checkout.py")),
        line: 18,
        column: 1,
    }];
    app.window_width = 1100.0;
    app.debug.session = Some(deep);
    let mut sim = sim_elem(super::debug_panel(&app));
    let loc = text_at(&mut sim, |t| t.ends_with("checkout.py:18"), 0);
    assert!(
        loc.is_some() && !shows(&mut sim, "teashop/pricing/rules/discounts/checkout.py:18"),
        "the line lost, or nothing cut"
    );
}

/// M5: a frame's place in the call stack fits its column whole — its last
/// digit was cut off at the column's edge ("pricing.py:2" for ":20"),
/// the column's own padding uncounted when the room was worked out.
#[test]
fn a_call_stack_frames_line_number_fits_its_column() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    crate::fonts::load();
    // Paths of every length about the column's: one a pixel or two short
    // of its room is shown whole, and must fit.
    let mut cases: Vec<(f32, String, usize)> = vec![
        (1100.0, "teashop/pricing.py".into(), 20),
        (
            1440.0,
            "teashop/pricing/rules/discounts/runpy.py".into(),
            203,
        ),
    ];
    for k in 0..36 {
        cases.push((1100.0, format!("{}/pricing.py", "d".repeat(k)), 20));
    }
    for (width, rel, line) in cases {
        let rel = rel.as_str();
        app.debug.session = Some(crate::DebugSession {
            client: None,
            status: crate::DebugStatus::Stopped,
            exit_code: None,
            thread_id: Some(1),
            frames: vec![crate::dap::StackFrame {
                id: 1,
                name: "total".into(),
                path: Some(root.join(rel)),
                line,
                column: 1,
            }],
            scopes: Vec::new(),
            watches: Vec::new(),
            output: vec![("stdout".into(), "Darjeeling left: 3".into())],
            current: None,
            program: root.join("main.py"),
            args: Vec::new(),
            cwd: root.clone(),
            addr: None,
            takes_input: false,
        });
        app.show_bottom = true;
        let size = Size::new(width, 900.0);
        app.window_width = size.width;
        app.window_height = size.height;
        let mut sim = sim_sized(&app, size);
        let tail = format!("{}:{line}", rel.rsplit('/').next().unwrap());
        // Its whole extent as laid out, not what its column lets show: cut
        // at the column's edge, what shows ends inside the column whatever
        // the text runs on to.
        let (mut loc, shown) = sim
            .find(|c: iced_test::selector::Candidate<'_>| match c {
                iced_test::selector::Candidate::Text {
                    content, bounds, ..
                } if content.ends_with(&tail) => Some((bounds, content.to_string())),
                _ => None,
            })
            .expect("the frame's place");
        loc.width = super::steady::width_of(&shown, super::ts::CAPTION, crate::fonts::UI);
        let vars = text_at(&mut sim, |t| t == "VARIABLES", 0).expect("the next column");
        // The variables' heading is its column's padding (6) in; the gap
        // (6), the stack column's padding (6) and its row's (6) before it.
        assert!(
            loc.x + loc.width <= vars.x - 24.0 + 0.5,
            "{width}: {loc:?} runs past its column (next at {})",
            vars.x
        );
    }
}

/// A tour is named as the action that made it, in the language spoken
/// now: "Review changes" makes a change review of the branch, or of the
/// last commit; "Where to start reading" makes one named so; a run's plain
/// tour, made in English, is said in French once French is spoken. They
/// said "Review branch changes" over "Change review (last commit)" (and
/// "Change review" under the button "Review changes"),
/// "Reading guide", and "Run: main.py" among French words.
#[test]
fn walkthroughs_are_named_as_their_actions_in_the_language_spoken_now() {
    use crate::i18n::{Lang, with_lang};
    use crate::walkthrough::{GUIDE_SCOPE, Walkthrough};
    let mut app = reader_app();
    app.sidebar = crate::SidebarTab::Walk;
    app.show_left_sidebar = true;
    let mut sim = sim_elem(super::walk_tab(&app));
    assert!(shows(&mut sim, "Review changes"));
    assert!(!shows(&mut sim, "Review branch changes"));
    assert_eq!(super::scope_label(GUIDE_SCOPE), "Where to start reading");
    assert_eq!(
        super::scope_label("@diff last commit"),
        "Review changes (last commit)"
    );
    assert_eq!(
        super::scope_label("@diff vs main"),
        "Review changes (vs main)"
    );
    let run = Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: crate::walkthrough::plain_run_title("main.py"),
        scope: "@trace main.py".into(),
        steps: Vec::new(),
    };
    assert_eq!(super::walk_title(&run), "Debug run of main.py");
    with_lang(Lang::Fr, || {
        assert_eq!(super::walk_title(&run), "Exécution de débogage de main.py");
        assert_eq!(
            super::scope_label("@diff last commit"),
            "Relire les modifications (dernier commit)"
        );
        assert_eq!(
            super::scope_label("@diff vs main"),
            "Relire les modifications (par rapport à main)"
        );
    });
    // A title the model wrote is its own.
    let narrated = Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: "Checkout totals the cart".into(),
        ..run
    };
    with_lang(Lang::Fr, || {
        assert_eq!(super::walk_title(&narrated), "Checkout totals the cart");
    });
}

/// A cited path is held on one line in prose: a run's tour said
/// "(teashop/" on one line and "pricing.py:32)" on the next. Held only in
/// what is shown — the link goes where it went — and only a citation's:
/// other code wraps as it did.
#[test]
fn a_cited_path_is_held_on_one_line() {
    use iced::widget::markdown::{Item, parse};
    let md = crate::richmd::linkify_citations(
        "Called from `teashop/pricing.py:32`, see `a/b` too.",
        |p| (p == "teashop/pricing.py").then(|| p.to_string()),
    );
    let items: Vec<Item> = parse(&md).collect();
    let Some(Item::Paragraph(text)) = items.first() else {
        panic!("a paragraph: {md}");
    };
    let style = crate::theme::markdown_settings().style;
    let spans: Vec<_> = text
        .spans(style)
        .iter()
        .cloned()
        .map(|span| super::explain_view::held_together(span, style.inline_code_font))
        .collect();
    let cited = spans
        .iter()
        .find(|s| s.link.is_some())
        .expect("the citation, a link");
    assert_eq!(cited.text, "teashop/\u{2060}pricing.py:\u{2060}32");
    let link = format!("{:?}", cited.link);
    assert!(
        link.contains("teashop/pricing.py") && !link.contains('\u{2060}'),
        "the link as it was: {link}"
    );
    let plain = spans
        .iter()
        .find(|s| s.link.is_none() && s.text == "a/b")
        .map(|s| s.text.to_string());
    assert_eq!(plain.as_deref(), Some("a/b"), "other code as it was");
}

/// A run's tour with fewer steps than the run had stops says why, above
/// its steps: "Stop 1" then "Stop 4" said nothing of 2 and 3. Not said
/// where every stop is a step, nor for a tour that is not a run's.
#[test]
fn a_run_tour_says_why_it_has_fewer_steps_than_stops() {
    use crate::walkthrough::{Step, StopFacts, Walkthrough};
    let step = |ordinal: usize| Step {
        title: "discounts".into(),
        file: "teashop/pricing.py".into(),
        symbol: Some("discounts".into()),
        line: Some(30),
        narration: String::new(),
        depth: 0,
        stop: Some(StopFacts {
            ordinal,
            reason: "step".into(),
            caller: None,
            of: 0,
        }),
    };
    let mut run = Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: crate::walkthrough::plain_run_title("main.py"),
        scope: "@trace main.py".into(),
        steps: vec![step(1), step(4)],
    };
    let said = "2 steps from 4 stops. A function stepped through counts as one step, and stops outside the project are left out.";
    assert_eq!(super::folded_stops(&run).as_deref(), Some(said));
    let mut app = reader_app();
    app.sidebar = crate::SidebarTab::Walk;
    app.show_left_sidebar = true;
    app.proj.walk.library.push(run.clone());
    app.proj.walk.open = Some(run.scope.clone());
    let mut sim = sim_elem(super::walk_library(&app));
    assert!(shows(&mut sim, said), "said above its steps");
    run.steps = vec![step(1), step(2)];
    assert_eq!(super::folded_stops(&run), None, "every stop a step");
    // Stops left out at the end (outside the project) are counted as the
    // run made them: the last kept stop is not the last stop.
    run.steps = vec![step(1), step(2), step(3)];
    for s in &mut run.steps {
        s.stop.as_mut().unwrap().of = 4;
    }
    assert_eq!(
        super::folded_stops(&run).as_deref(),
        Some(
            "3 steps from 4 stops. A function stepped through counts as one step, and stops outside the project are left out."
        )
    );
    run.steps.iter_mut().for_each(|s| s.stop = None);
    assert_eq!(super::folded_stops(&run), None, "not a run's");
}

/// L5: in a short window the open tour's narration leaves the list its
/// steps. 240 tall wherever it stood, it left a French run's tour at
/// 1100×700 its title over two lines, why it has fewer steps than stops
/// over four, and half a step — over three lines of narration and blank.
/// A height the reader set by the divider is kept, short of the list's
/// room.
#[test]
fn a_short_windows_tour_keeps_room_for_its_steps() {
    use crate::walkthrough::{Step, StopFacts, Walkthrough};
    let step = |ordinal: usize, name: &str| Step {
        title: name.into(),
        file: format!("teashop/{name}.py"),
        symbol: Some(name.into()),
        line: Some(30),
        narration: "Stepped in.".into(),
        depth: 0,
        stop: Some(StopFacts {
            ordinal,
            reason: "step".into(),
            caller: None,
            of: 10,
        }),
    };
    let run = Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: crate::walkthrough::plain_run_title("main.py"),
        scope: "@trace main.py".into(),
        steps: vec![
            step(1, "alpha"),
            step(4, "beta"),
            step(7, "gamma"),
            step(10, "delta"),
        ],
    };
    let mut app = reader_app();
    app.sidebar = crate::SidebarTab::Walk;
    app.show_left_sidebar = true;
    app.proj.walk.library.push(run.clone());
    app.proj.walk.open = Some(run.scope.clone());
    app.proj.walk.step = 3;
    let size = Size::new(1100.0, 700.0);
    app.window_height = size.height;
    crate::i18n::with_lang(crate::i18n::Lang::Fr, || {
        let mut sim = sim_sized(&app, size);
        let nav = text_at(&mut sim, |t| t == "teashop/delta.py", 0).expect("the narration's head");
        for name in ["alpha", "beta"] {
            let row = text_at(&mut sim, |t| t.ends_with(name), 0)
                .unwrap_or_else(|| panic!("no step {name}"));
            assert!(
                row.y + row.height <= nav.y,
                "step {name} under the narration: {row:?} {nav:?}"
            );
        }
    });
    // Laid out for the room it has, it is still offered to a voice: the
    // window gathered without a layout built none of it.
    let heard: Vec<String> = super::heard::gather(&app)
        .into_iter()
        .map(|t| t.title)
        .collect();
    for word in ["Previous step", "Close"] {
        assert!(
            heard.iter().any(|t| t == word),
            "{word} not heard: {heard:?}"
        );
    }
    assert!(
        heard.iter().any(|t| t.contains("Debug run of main.py")),
        "the tour's row not heard: {heard:?}"
    );
    // Tall windows keep the narration as tall as it was; a height set by
    // the divider is kept, short of the list's room.
    assert_eq!(super::sidebar::narration_room(None, 900.0), 240.0);
    assert_eq!(super::sidebar::narration_room(None, 380.0), 152.0);
    assert_eq!(super::sidebar::narration_room(Some(300.0), 600.0), 300.0);
    assert_eq!(super::sidebar::narration_room(Some(300.0), 380.0), 230.0);
    assert_eq!(super::sidebar::narration_room(None, 100.0), 90.0);
}

/// The room beside the call graph's title is one width whatever stands in
/// it — the button, refining's count, the result — so its header keeps its
/// lines: as wide as its words, the header changed lines as refining ended,
/// and the search field moved with it, losing its caret mid-word.
#[test]
fn the_call_graphs_title_keeps_one_room_beside_it() {
    let mut app = reader_app();
    let calls = crate::Overlay::ProjectCalls;
    let idle = super::graph::graph_extra_w(&app, calls);
    app.proj.project_calls.refine_progress = Some((3, 40));
    assert_eq!(super::graph::graph_extra_w(&app, calls), idle, "refining");
    app.proj.project_calls.refine_progress = None;
    app.proj.project_calls.precise = true;
    assert_eq!(super::graph::graph_extra_w(&app, calls), idle, "refined");
}

/// A tour's row, and its Regenerate and Delete, are heard by the title its
/// row shows — the Tab ring and the voice said "Debug run (main.py)" and
/// "Delete: Debug run (main.py)" beside a row that read "Debug run of
/// main.py".
#[test]
fn a_tours_row_is_heard_by_the_title_it_shows() {
    use crate::walkthrough::Walkthrough;
    let mut app = reader_app();
    app.sidebar = crate::SidebarTab::Walk;
    app.show_left_sidebar = true;
    app.proj.walk.library.push(Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: crate::walkthrough::plain_run_title("main.py"),
        scope: "@trace main.py".into(),
        steps: Vec::new(),
    });
    let heard: Vec<String> = super::heard::gather(&app)
        .into_iter()
        .filter(|t| matches!(t.message, Message::Walk(_)))
        .map(|t| t.shown)
        .collect();
    assert!(
        heard.iter().any(|s| s == "Debug run of main.py"),
        "the row: {heard:?}"
    );
    assert!(
        heard.iter().any(|s| s == "Delete: Debug run of main.py"),
        "its Delete: {heard:?}"
    );
    assert!(
        !heard.iter().any(|s| s.contains("Debug run (main.py)")),
        "another name than the one shown: {heard:?}"
    );
}

#[test]
fn the_last_runs_trace_is_offered_as_a_walkthrough_and_listed_on_the_call_graph() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    assert_eq!(super::scope_label("@trace app"), "Debug run (app)");
    assert_eq!(super::scope_label("@trace"), "Debug run");
    // With no stops, Walk this run is there, faded, and can do nothing:
    // its tip says why.
    assert_eq!(super::trace_count(&app), "No stops traced yet");
    assert!(shows(
        &mut sim_elem(super::trace_control(&app)),
        "Walk this run"
    ));
    assert!(pressing(|| super::trace_control(&app), "Walk this run").is_empty());
    // A run that ended without stopping has no stops, not "yet".
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Terminated,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: root.join("app"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    assert_eq!(super::trace_count(&app), "No stops traced");
    app.debug.session = None;
    let frame = |name: &str, line: usize| crate::TraceFrame {
        name: name.into(),
        path: Some(root.join("src/lib.rs")),
        line,
    };
    app.debug.trace = vec![
        crate::TraceStop {
            reason: "breakpoint".into(),
            frames: vec![frame("line_0", 1)],
        },
        crate::TraceStop {
            reason: "step".into(),
            frames: vec![frame("line_1", 2), frame("line_0", 1)],
        },
        crate::TraceStop {
            reason: "step".into(),
            frames: vec![frame("line_1", 3)],
        },
    ];
    app.debug.trace_rev += 1;
    assert_eq!(super::trace_count(&app), "3 stops traced");
    // Said where Walk this run's tip is, not on the header's row.
    let mut sim = sim_elem(super::trace_control(&app));
    assert!(!shows(&mut sim, "3 stops traced"));
    let _ = sim.click("Walk this run");
    let sent: Vec<Message> = sent_by(sim).into_iter().collect();
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Walk(WalkMsg::GenerateTrace))),
        "{sent:?}"
    );
    app.sidebar = crate::SidebarTab::Walk;
    app.show_left_sidebar = true;
    let mut sim = sim_elem(super::walk_tab(&app));
    assert!(shows(&mut sim, "Walk the last run (3 stops)"));
    drop(sim);

    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 1,
            callers,
            callees,
        };
    let g = crate::projectcalls::ProjectCallGraph::from_wire(
        clew_protocol::CallGraph {
            nodes: vec![
                call("line_0", vec![], vec![1]),
                call("line_1", vec![0], vec![]),
            ],
        },
        |rel| root.join(rel),
    )
    .expect("a call graph");
    let visits = super::trace_visits(&app, &g);
    let named: Vec<(&str, usize)> = visits
        .iter()
        .map(|&(id, n, _)| (g.node(id).name.as_str(), n))
        .collect();
    assert_eq!(named, [("line_1", 2), ("line_0", 1)]);
    // Each opens where the run first stopped in it, not on its first line.
    let lines: Vec<usize> = visits.iter().map(|&(_, _, line)| line).collect();
    assert_eq!(lines, [2, 1]);
    assert_eq!(super::trace_files(&app).len(), 1);
    app.proj.project_calls.graph = std::sync::Arc::new(g);
    let mut sim = sim_elem(super::project_calls_body(&app));
    assert!(shows(&mut sim, "WHERE THE LAST DEBUG RUN STOPPED"));
    assert!(shows(&mut sim, "2 stops"));
}

/// The FLOW tab: the traced identifier, its occurrences under their roles
/// with their lines, an unfold on a `Passed` row, and the context menu's
/// way in.
#[test]
fn the_flow_tab_lists_occurrences_under_their_roles() {
    use crate::app::flow::{FlowNode, FlowTree, Role};
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let mut sim = sim_elem(super::flow_tab(&app));
    assert!(shows(&mut sim, "No Value Trace Yet"));
    drop(sim);
    let node = |role: Role, detail: &str, line: usize, text: &str| FlowNode {
        symbol: "total".into(),
        role,
        detail: detail.into(),
        argument: (role == Role::Passed).then_some(0),
        callee: (role == Role::Passed).then(|| (detail.to_string(), 4)),
        abs: root.join("src/lib.rs"),
        rel: "src/lib.rs".into(),
        line,
        character: 0,
        col: 0,
        text: text.into(),
        classified: !text.is_empty(),
        indent: 0,
        changed: false,
        depth: 0,
        parent: None,
        children: None,
        expanded: false,
        loading: false,
    };
    let mut tree = FlowTree::new(7, "total".into(), "rust", (root.join("src/lib.rs"), 0));
    tree.push_root(node(
        Role::Assigned,
        "compute()",
        0,
        "let total = compute();",
    ));
    tree.push_root(node(Role::Passed, "render", 3, "render(total)"));
    tree.push_root(node(Role::Read, "", 9, ""));
    // L14: a line longer than the sidebar is cut with an ellipsis, whole
    // where the pointer rests: it ended at the sidebar's edge mid-word.
    let long = "off = cents(rule.amount_off(order, base, members_only_discount_table))";
    tree.push_root(node(Role::Read, "", 12, long));
    app.proj.flow = Some(tree);
    app.sidebar = crate::SidebarTab::Flow;
    app.sidebar_width = 260.0;
    let mut sim = sim_elem(super::flow_tab(&app));
    assert!(!shows(&mut sim, long), "whole, past the sidebar's edge");
    let cut = text_at(
        &mut sim,
        |t| t.starts_with("off = cents(") && t.ends_with('…'),
        0,
    )
    .expect("cut, and said so");
    assert!(cut.x + cut.width <= app.sidebar_width, "{cut:?}");
    drop(sim);
    let mut sim = sim_elem(super::flow_tab(&app));
    assert!(shows(&mut sim, "total"));
    assert!(shows(&mut sim, "4 places"));
    assert!(shows(&mut sim, "ASSIGNED"));
    assert!(shows(&mut sim, "= compute()"));
    assert!(shows(&mut sim, "PASSED TO"));
    assert!(shows(&mut sim, "→ render"));
    assert!(shows(&mut sim, "src/lib.rs:4"));
    assert!(shows(&mut sim, "(line not read)"));
    drop(sim);
    let sent = click_left_of(
        || sim_elem(super::flow_tab(&app)),
        "→ render",
        0,
        |m| matches!(m, Message::Flow(_)),
    );
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Flow(crate::FlowMsg::Expand { token: 7, id: 1 }))),
        "{sent:?}"
    );
    // The tab is in the strip, and the context menu offers the trace.
    assert!(
        super::SIDEBAR_TABS
            .iter()
            .any(|(name, tab)| *name == "FLOW" && *tab == crate::SidebarTab::Flow)
    );
    app.proj.context_menu = Some(crate::ContextMenu {
        pane: 0,
        line: 0,
        col: 0,
        x: 10.0,
        y: 10.0,
        insight: None,
        served: true,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter: None,
    });
    assert!(shows(&mut sim_of(&app), "Trace Value"));
    app.proj.context_menu = None;

    // A traced file changed and a line is gone: the row says so, and the
    // tab offers to trace again.
    {
        let tree = app.proj.flow.as_mut().unwrap();
        tree.stale = true;
        tree.node_mut(1).unwrap().changed = true;
    }
    assert!(shows(&mut sim_elem(super::flow_tab(&app)), "changed"));
    let mut sim = sim_elem(super::flow_tab(&app));
    let _ = sim.click("Trace again");
    let sent: Vec<Message> = sent_by(sim).into_iter().collect();
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Flow(crate::FlowMsg::Retrace))),
        "{sent:?}"
    );
}

fn doc_file(rel: &str, items: &[(&str, bool)]) -> clew_protocol::DocFile {
    serde_json::from_value(serde_json::json!({
        "rel": rel,
        "doc": "",
        "items": items.iter().enumerate().map(|(i, (name, public))| serde_json::json!({
            "name": name, "kind": "fn", "line": i + 1, "public": public,
            "signature": "", "doc": "", "children": [],
        })).collect::<Vec<_>>(),
    }))
    .expect("a DocFile")
}

/// The API docs' grouping and visibility are pairs with the chosen half
/// raised: pressing the other half switches, pressing the chosen one does
/// nothing — a chip that named what was on and flipped read as two tabs
/// with neither picked.
#[test]
fn the_docs_toggles_show_which_is_chosen() {
    let mut app = reader_app();
    app.proj.docs.files = vec![doc_file("src/lib.rs", &[("open", true)])];
    let sent = |app: &App, label: &str| {
        click(sim_elem(super::docs_stats::docs_tab(app)), label)
            .into_iter()
            .filter(|m| matches!(m, Message::Docs(_)))
            .collect::<Vec<_>>()
    };
    for both in ["Files", "Modules", "Public", "All"] {
        assert!(
            shows(&mut sim_elem(super::docs_stats::docs_tab(&app)), both),
            "{both}"
        );
    }
    assert!(sent(&app, "Files").is_empty(), "Files is chosen");
    assert!(matches!(
        sent(&app, "Modules").as_slice(),
        [Message::Docs(DocsMsg::ToggleGrouping)]
    ));
    assert!(sent(&app, "Public").is_empty(), "Public is chosen");
    assert!(matches!(
        sent(&app, "All").as_slice(),
        [Message::Docs(DocsMsg::ToggleShowAll)]
    ));
    app.docs_view.by_module = true;
    assert!(sent(&app, "Modules").is_empty(), "now Modules is");
    assert!(matches!(
        sent(&app, "Files").as_slice(),
        [Message::Docs(DocsMsg::ToggleGrouping)]
    ));
}

/// I5: the DOCS grouping is computed per installed index and view options,
/// and a newly installed index is a new generation.
#[test]
fn the_docs_grouping_follows_the_installed_index() {
    // `src/lsp.rs` and `src/lsp/mod.rs` are both module `lsp`.
    let files = vec![
        doc_file(
            "src/lsp.rs",
            &[("zeta", true), ("alpha", true), ("hidden", false)],
        ),
        doc_file("src/lsp/mod.rs", &[("beta", true)]),
        doc_file("src/main.rs", &[("main", true)]),
    ];
    let by_file = super::docs_groups(&files, false, false, "");
    assert_eq!(
        by_file.iter().map(|g| g.label.as_str()).collect::<Vec<_>>(),
        ["src/lsp.rs", "src/lsp/mod.rs", "src/main.rs"]
    );
    assert_eq!(
        by_file[0].items,
        [(0, 0), (0, 1)],
        "public only, file order"
    );
    let by_module = super::docs_groups(&files, true, true, "");
    let lsp = by_module
        .iter()
        .find(|g| g.label == "lsp")
        .expect("merged module");
    let names: Vec<&str> = lsp
        .items
        .iter()
        .map(|&(f, i)| files[f].items[i].name.as_str())
        .collect();
    assert_eq!(
        names,
        ["alpha", "beta", "hidden", "zeta"],
        "merged, sorted by name, private items included when asked"
    );
    let filtered = super::docs_groups(&files, false, false, "main");
    assert_eq!(filtered.len(), 1);

    // Drawn BEFORE the replacement, so the memo holds the first index's
    // grouping when the second arrives — the replacement must not be served
    // the grouping it memoized for the first.
    let mut app = reader_app();
    app.sidebar = crate::SidebarTab::Docs;
    app.show_left_sidebar = true;
    let _ = app.apply_docs(files);
    let first = app.proj.docs.generation;
    assert!(shows(&mut sim_of(&app), "src/main.rs"));
    let _ = app.update(Message::Noop);
    assert_eq!(app.proj.docs.generation, first, "nothing changed");
    let _ = app.apply_docs(vec![doc_file("src/other.rs", &[("other", true)])]);
    assert!(app.proj.docs.generation > first, "a new index");
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "src/other.rs"));
    assert!(
        !shows(&mut sim, "src/main.rs"),
        "the first index's grouping was served"
    );
}

/// L8: a bookmark on a blank line says so — its row showed its number
/// and nothing else.
#[test]
fn a_bookmark_on_a_blank_line_says_so() {
    let mut app = reader_app();
    app.proj.bookmarks = vec![crate::Bookmark {
        rel: "a.rs".into(),
        line: 13,
        preview: "    ".into(),
        note: None,
    }];
    app.sidebar = crate::SidebarTab::Marks;
    app.show_left_sidebar = true;
    let mut sim = sim_of(&app);
    let number = text_at(&mut sim, |t| t == "13", 0).expect("its line");
    let said = text_at(&mut sim, |t| t == "(blank line)", 0).expect("said blank");
    assert!(
        (said.center_y() - number.center_y()).abs() < 2.0,
        "on its row"
    );
}

/// I8: the rows send what they show — identities, not positions.
#[test]
fn rows_send_the_identity_of_what_they_show() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // Bookmarks: the ✕ of the second row names that bookmark.
    app.proj.bookmarks = vec![
        crate::Bookmark {
            rel: "a.rs".into(),
            line: 3,
            preview: "fn a()".into(),
            note: None,
        },
        crate::Bookmark {
            rel: "b.rs".into(),
            line: 7,
            preview: "fn b()".into(),
            note: None,
        },
    ];
    app.sidebar = crate::SidebarTab::Marks;
    app.show_left_sidebar = true;
    let mut sim = sim_of(&app);
    let row = text_at(&mut sim, |t| t == "fn b()", 0).expect("the bookmark rows are on screen");
    // The ✕ is the row's last control, in from the sidebar's right edge as
    // its rows are (an SVG glyph, so it is found by position rather than
    // by text).
    let close = Point::new(
        app.sidebar_width - super::sidebar::SIDE_PAD - super::chrome::REMOVE_SIDE / 2.0,
        row.center_y(),
    );
    sim.point_at(close);
    let _ = sim.simulate(iced_test::simulator::click());
    let sent: Vec<Message> = sent_by(sim).into_iter().collect();
    assert!(
        matches!(sent.as_slice(), [Message::Reading(ReadingMsg::BookmarkRemoved { rel, line: 7 })] if rel == "b.rs"),
        "{sent:?}"
    );
    app.show_left_sidebar = false;

    // The Ask chips.
    let pin = crate::AskPin {
        rel: "src/lib.rs".into(),
        file: root.join("src/lib.rs"),
        line: 4,
        code: "let x = 1;".into(),
    };
    app.proj.ask_pins = vec![pin.clone()];
    app.ask_view = crate::AskView::Compact;
    let sent = click(sim_of(&app), "src/lib.rs:4");
    assert!(
        matches!(sent.as_slice(), [Message::Ask(AskMsg::PinGoto(k))] if *k == pin.key()),
        "{sent:?}"
    );

    // Saved hosts.
    app.show_bottom = false;
    let saved = crate::connect::SavedConnection {
        name: "prod".into(),
        host: "b.example".into(),
        user: "root".into(),
        port: 2222,
        identity: String::new(),
        send_ai_keys: false,
    };
    app.saved_connections = vec![saved.clone()];
    app.connect = Some(crate::ConnectUi::default());
    // The row names where it goes, the port with it: two hosts on one
    // machine read the same without it.
    assert!(shows(&mut sim_of(&app), "root@b.example:2222"));
    let sent = click(sim_of(&app), "prod");
    assert!(
        matches!(sent.as_slice(), [Message::Connect(ConnectMsg::ToSaved { user_host, port: 2222 })]
            if *user_host == saved.user_host()),
        "{sent:?}"
    );
    // An unnamed host on ssh's own port is said once, not twice.
    let plain = crate::connect::SavedConnection {
        name: String::new(),
        port: 22,
        ..saved.clone()
    };
    app.saved_connections = vec![plain];
    {
        let mut sim = sim_of(&app);
        assert!(text_at(&mut sim, |t| t == "root@b.example", 0).is_some());
        assert!(text_at(&mut sim, |t| t == "root@b.example", 1).is_none());
    }
    app.connect = None;

    // The symbol finder.
    app.proj.symbol_index = Arc::new(vec![crate::index::SymbolEntry {
        owner: None,
        name: "origin".into(),
        kind: "function".into(),
        rel: "src/lib.rs".into(),
        abs: root.join("src/lib.rs"),
        line: 12,
        is_test: false,
        entry: None,
    }]);
    app.proj.finder.open = true;
    app.proj.finder.mode = crate::finder::FinderMode::Symbols;
    app.proj.finder.results = vec![0];
    let sent = click(sim_of(&app), "origin");
    assert!(
        matches!(sent.as_slice(), [Message::Nav(NavMsg::FinderPick { abs, line: Some(12), .. })]
            if *abs == root.join("src/lib.rs")),
        "{sent:?}"
    );
}

fn tour(scope: &str) -> crate::walkthrough::Walkthrough {
    crate::walkthrough::Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: format!("Tour of {scope}"),
        scope: scope.into(),
        steps: vec![
            crate::walkthrough::Step {
                title: format!("{scope} one"),
                file: "src/lib.rs".into(),
                symbol: None,
                line: Some(1),
                narration: "n".into(),
                depth: 0,
                stop: None,
            },
            crate::walkthrough::Step {
                title: format!("{scope} two"),
                file: "src/lib.rs".into(),
                symbol: None,
                line: Some(2),
                narration: "n".into(),
                depth: 0,
                stop: None,
            },
        ],
    }
}

/// I8: handlers resolve identities against the CURRENT lists, so an entry
/// that moved (another window's save, an earlier removal) is still the one
/// acted on, and an identity that is gone acts on nothing.
#[test]
fn identity_messages_resolve_against_the_current_lists() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();

    // Ask pins: the second pin, after the first is gone.
    let pin = |line: usize| crate::AskPin {
        rel: "src/lib.rs".into(),
        file: root.join("src/lib.rs"),
        line,
        code: format!("line {line}"),
    };
    app.proj.ask_pins = vec![pin(1), pin(2), pin(3)];
    let third = pin(3).key();
    let _ = app.update(Message::Ask(AskMsg::Unpin(pin(1).key())));
    let _ = app.update(Message::Ask(AskMsg::Unpin(third)));
    assert_eq!(
        app.proj.ask_pins.iter().map(|p| p.line).collect::<Vec<_>>(),
        [2],
        "the pins named were removed, whatever their position"
    );
    let _ = app.update(Message::Ask(AskMsg::Unpin(third)));
    assert_eq!(app.proj.ask_pins.len(), 1, "a gone pin names nothing");

    // Walkthroughs: opened and stepped by scope; a step for another tour is
    // ignored; the library order can change underneath.
    app.proj.walk.library = vec![tour("alpha"), tour("beta")];
    let _ = app.update(Message::Walk(WalkMsg::Open("beta".into())));
    assert_eq!(app.proj.walk.open.as_deref(), Some("beta"));
    // Another window's tour lands ahead of it: the open tour stays itself.
    app.proj.walk.library.insert(0, tour("new"));
    assert_eq!(
        app.proj.walk.open_tour().map(|w| w.scope.as_str()),
        Some("beta")
    );
    let _ = app.update(Message::Walk(WalkMsg::Goto {
        scope: "alpha".into(),
        step: 1,
    }));
    assert_eq!(
        app.proj.walk.step, 0,
        "a step of another tour moved this one"
    );
    let _ = app.update(Message::Walk(WalkMsg::Goto {
        scope: "beta".into(),
        step: 1,
    }));
    assert_eq!(app.proj.walk.step, 1);
    let _ = app.update(Message::Walk(WalkMsg::Open("gone".into())));
    assert_eq!(
        app.proj.walk.open.as_deref(),
        Some("beta"),
        "an unknown scope opens nothing"
    );

    // Saved hosts: connected to by identity.
    let host = |h: &str| crate::connect::SavedConnection {
        name: String::new(),
        host: h.into(),
        user: "root".into(),
        port: 22,
        identity: String::new(),
        send_ai_keys: false,
    };
    app.saved_connections = vec![host("a.example"), host("b.example")];
    let b = host("b.example");
    app.saved_connections.remove(0); // another window forgot a.example
    let _ = app.update(Message::Connect(ConnectMsg::ToSaved {
        user_host: b.user_host(),
        port: 22,
    }));
    assert_eq!(app.connection, b.target());
    let before = app.conn_gen;
    let _ = app.update(Message::Connect(ConnectMsg::ToSaved {
        user_host: "root@gone.example".into(),
        port: 22,
    }));
    assert_eq!(app.conn_gen, before, "an unknown host connects nowhere");
}

/// The welcome on a remote host says where the link stands: connected,
/// connecting, or not reached. A host that could not be reached read
/// "Connected to …" and offered its folders.
#[test]
fn the_remote_welcome_says_whether_the_host_was_reached() {
    let mut app = blank_app();
    let host = crate::connect::SavedConnection {
        name: String::new(),
        host: "h.example".into(),
        user: "root".into(),
        port: 22,
        identity: String::new(),
        send_ai_keys: false,
    };
    app.connection = host.target();
    assert!(shows(&mut sim_of(&app), "Connecting to root@h.example"));
    app.handshake_failure = Some("ssh is not installed here".into());
    assert!(shows(
        &mut sim_of(&app),
        "Could not connect to root@h.example"
    ));
    assert!(!shows(&mut sim_of(&app), "Connected to"));
    app.handshake_failure = None;
    app.server.ready = true;
    assert!(shows(&mut sim_of(&app), "Connected to root@h.example"));
    assert!(shows(&mut sim_of(&app), "Browse folders"));
}

/// I9: a remote project's tsconfig/jsconfig path mappings, once fetched from
/// the host, are what its resolver maps aliases through; a fetch that failed
/// says what that leaves (the aliases last read); a result for another
/// project instance is dropped.
#[test]
fn a_remote_projects_path_aliases_resolve_once_its_configs_arrive() {
    let mut app = blank_app();
    let root = PathBuf::from("/srv/remote-ts");
    let files: Vec<crate::fs_scan::FileEntry> =
        ["tsconfig.json", "src/app.ts", "src/components/Button.tsx"]
            .iter()
            .map(|rel| crate::fs_scan::FileEntry {
                abs: root.join(rel),
                rel: rel.to_string(),
            })
            .collect();
    app.connection = port_2222_target();
    app.proj.project = Some(crate::Project {
        root: root.clone(),
        tree: Default::default(),
        files: Arc::new(files),
        truncated: false,
    });
    let from = root.join("src/app.ts");
    let alias = |app: &App| {
        let raw = crate::imports::RawImport {
            // Only a config can say this: `@ui/…` otherwise reads as a
            // scoped package (unlike `@/…`, which defaults to `src/`).
            module: "@ui/Button".into(),
            line: 1,
            is_mod_decl: false,
        };
        app.import_resolver()
            .expect("a project is open")
            .resolve(&raw, &from, "typescript")
    };
    assert!(
        !matches!(alias(&app), crate::imports::Target::Internal(_)),
        "no aliases before the configs arrive"
    );

    let text = r#"{ "compilerOptions": { "baseUrl": "./src", "paths": { "@ui/*": ["./components/*"] } } }"#;
    let read = |p: &std::path::Path| (p == root.join("tsconfig.json")).then(|| text.to_string());
    let configs = crate::imports::TsConfigs::from(
        crate::imports::load_ts_config(&root, &root.join("tsconfig.json"), &read, 0)
            .into_iter()
            .collect::<Vec<_>>(),
    );
    // For another project instance: dropped.
    let _ = app.update(Message::Graph(GraphMsg::RemoteTsConfigsLoaded {
        stamp: Stamp {
            root: Some(root.clone()),
            epoch: app.project_epoch + 1,
            conn: None,
        },
        generation: app.proj.remote_ts_configs_gen,
        result: Ok(configs.clone()),
    }));
    assert!(!matches!(alias(&app), crate::imports::Target::Internal(_)));

    let _ = app.update(Message::Graph(GraphMsg::RemoteTsConfigsLoaded {
        stamp: Stamp {
            root: Some(root.clone()),
            epoch: app.project_epoch,
            conn: None,
        },
        generation: app.proj.remote_ts_configs_gen,
        result: Ok(configs),
    }));
    assert_eq!(
        alias(&app),
        crate::imports::Target::Internal(root.join("src/components/Button.tsx"))
    );

    let _ = app.update(Message::Graph(GraphMsg::RemoteTsConfigsLoaded {
        stamp: Stamp {
            root: Some(root.clone()),
            epoch: app.project_epoch,
            conn: None,
        },
        generation: app.proj.remote_ts_configs_gen,
        result: Err("the server is gone".into()),
    }));
    assert!(
        app.status.contains("use the last values read"),
        "{}",
        app.status
    );
}

// ------------------------------------------------------------------------
// T3: smoke tests of the main views through the simulator — each state
// builds, and shows what a reader of it needs to see.
// ------------------------------------------------------------------------

/// A second file for the split, with its own name.
fn other_viewer(root: &std::path::Path) -> Viewer {
    let source = "pub fn other() {}\n".to_string();
    Viewer::new(
        root.join("src/other.rs"),
        "src/other.rs".into(),
        Some("rust"),
        Arc::new(source.clone()),
        crate::highlight::plain_lines(&source),
    )
}

/// A split shows both files, each under a header naming it; unsplit, the
/// second pane (and every header) is gone.
#[test]
fn a_split_shows_each_file_under_its_own_header() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.panes[1] = Some(other_viewer(&root));
    app.proj.split = true;
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "src/lib.rs"), "the first pane's header");
        assert!(shows(&mut sim, "src/other.rs"), "the second pane's header");
    }

    app.proj.split = false;
    let mut sim = sim_of(&app);
    assert!(
        !shows(&mut sim, "src/other.rs"),
        "the hidden pane still drew its header"
    );
}

/// A notebook renders as cells, through the path a server reply lands on
/// (`apply_notebook_content`): the shape strip, a code cell's execution
/// badge, a markdown cell as prose, and outputs folded until asked for —
/// the header's one click unfolds them.
#[test]
fn a_notebook_shows_its_cells_and_folds_its_outputs() {
    let mut app = reader_app();
    let code = "fit(data)\n";
    let cells = vec![
        clew_protocol::NotebookCell {
            kind: "markdown".into(),
            source: "The fit converges after twelve steps.\n".into(),
            lines: Vec::new(),
            proj_line: 1,
            outputs: Vec::new(),
            execution_count: None,
        },
        clew_protocol::NotebookCell {
            kind: "code".into(),
            source: code.into(),
            lines: crate::highlight::plain_lines(code),
            proj_line: 3,
            outputs: vec![clew_protocol::NotebookOutput::Text {
                spans: vec![("converged".into(), None)],
                stderr: false,
            }],
            execution_count: Some(3),
        },
    ];
    let projection = "# %% [markdown]\n# The fit converges after twelve steps.\n# %%\nfit(data)\n";
    let _ = app.apply_notebook_content(
        &[0],
        None,
        "analysis.ipynb".into(),
        "python".into(),
        cells,
        Vec::new(),
        projection.into(),
        false,
    );
    assert!(app.proj.panes[0].as_ref().unwrap().notebook.is_some());
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "2 cells, 1 with output, python"));
        assert!(shows(&mut sim, "In [3]"), "the code cell's execution badge");
        // Folded: its chevron is drawn, its words are the count alone.
        assert!(shows(&mut sim, "output (1)"), "outputs start folded");
        assert!(shows(&mut sim, "Expand all outputs"));
    }
    // The markdown cell is prose (iced's markdown widget, whose text the
    // simulator's selectors do not reach): it was prepared for it.
    let doc = app.proj.panes[0]
        .as_ref()
        .unwrap()
        .notebook
        .clone()
        .unwrap();
    assert!(
        !doc.cells[0].segs.is_empty(),
        "the markdown cell was not prepared"
    );

    let expand = click(sim_of(&app), "Expand all outputs");
    for msg in expand {
        let _ = app.update(msg);
    }
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "output (1)"), "the output unfolded");
    assert!(shows(&mut sim, "Collapse all outputs"));
}

/// Time travel takes over the active pane: the banner names the commit being
/// read (short sha, author, subject) with its exit, and the bar its scope;
/// before the first revision loads, the live file stays on screen rather than
/// a blank pane.
#[test]
fn time_travel_shows_the_commit_being_read() {
    let mut app = reader_app();
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.time_travel = Some(crate::TimeTravel {
        abs,
        rel: "src/lib.rs".into(),
        lang: Some("rust"),
        scope: crate::TimeScope::File,
        commits: vec![crate::git::HistCommit {
            sha: "0123456789abcdef0123456789abcdef01234567".into(),
            author: "Ada".into(),
            time: 0,
            subject: "Teach the parser about raw strings".into(),
            path: "src/lib.rs".into(),
        }],
        idx: 0,
        viewer: None,
        scroll_y: 0.0,
        scroll_x: 0.0,
        caret: None,
        focus_line: None,
        reveal_change: false,
        loading: true,
        generation: 0,
        session: 0,
        scoped: 0,
        why: std::collections::HashMap::new(),
        why_loading: false,
        why_pending: std::collections::HashSet::new(),
        story: None,
        story_loading: false,
    });
    let mut sim = sim_of(&app);
    assert!(
        shows(&mut sim, "0123456"),
        "the short sha, as git shortens it"
    );
    assert!(shows(&mut sim, "Ada"));
    assert!(shows(&mut sim, "Teach the parser about raw strings"));
    assert!(!shows(&mut sim, "Exit"), "the Time Travel button ends it");
    assert!(shows(&mut sim, "Scope: whole file"));
    assert!(
        !shows(&mut sim, "Loading revision…"),
        "the live file stays on screen until the revision loads"
    );
    // Its glyph in the header, pressed again, leaves.
    let at = super::file_tool_rect(&app, 3).expect("the header's Time Travel");
    let mut sim = sim_of(&app);
    sim.point_at(at.center());
    let _ = sim.simulate(iced_test::simulator::click());
    let exit = sent_by(sim);
    assert!(
        exit.iter()
            .any(|m| matches!(m, Message::TimeTravel(crate::TimeTravelMsg::Exit))),
        "{exit:?}"
    );
}

/// A remote window whose transport went down says so where the reader looks:
/// the connection chip still names the host, and the status bar says why a
/// file did not open — the file already on screen stays.
#[test]
fn a_disconnected_remote_window_says_so() {
    let mut app = reader_app();
    app.connection = crate::backend::connect::ConnTarget::Ssh {
        label: "user@host".into(),
        args: vec!["user@host".into()],
    };
    let conn = app.conn_gen;
    let _ = app.update(Message::Server(ServerMsg::Disconnected {
        conn,
        reason: None,
    }));
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let _ = app.open_file(root.join("src/other.rs"), None, true);
    assert_eq!(
        app.active_viewer().map(|v| v.rel.as_str()),
        Some("src/lib.rs")
    );
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "user@host"), "the chip names the host");
    assert!(
        shows(
            &mut sim,
            "Can't open src/other.rs because you're disconnected from the remote host"
        ),
        "status: {}",
        app.status
    );
}

/// The Glossary page lists the project's terms under their kind, each a
/// button to its definition, filtered by the box on top; Close leaves it.
#[test]
fn the_glossary_page_lists_terms_by_kind() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let item = |name: &str, kind: &str, doc: &str, line: usize| clew_protocol::DocItem {
        name: name.into(),
        kind: kind.into(),
        signature: format!("{kind} {name}"),
        doc: doc.into(),
        line,
        public: true,
        children: Vec::new(),
        refs: Vec::new(),
    };
    app.proj.docs.files = vec![clew_protocol::DocFile {
        doc: String::new(),
        rel: "src/net.rs".into(),
        items: vec![
            item("Client", "struct", "A connection to one server.", 4),
            item(
                "frame",
                "function",
                "Frames a Remote Procedure Call (RPC) for the wire.",
                9,
            ),
        ],
    }];
    app.proj.docs.generation += 1;
    app.explain_cache_mut().insert(
        crate::explain::Node::File(root.join("src/net.rs")),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Talks to the server.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    app.explain_cache_mut().insert(
        crate::explain::Node::Folder(root.join("src/wire")),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "The wire format.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    let _ = app.update(Message::Glossary(GlossaryMsg::Open));
    assert!(app.proj.glossary.showing);

    let on_page = |app: &App, shown: &str| sim_of(app).find(shown).is_ok();
    for shown in [
        "src/wire/",
        "Glossary",
        "Types",
        "Modules",
        "Acronyms",
        "Client",
        "A connection to one server",
        "RPC",
        "Remote Procedure Call",
        "net",
        "Talks to the server",
        "src/net.rs:4",
    ] {
        assert!(on_page(&app, shown), "{shown:?} is not on the page");
    }
    // The acronyms first — the few terms no declaration lists — then the
    // types, then the modules.
    {
        let mut sim = sim_of(&app);
        let y = |sim: &mut iced_test::Simulator<'_, Message>, heading: &str| {
            text_at(sim, |t| t == heading, 0).expect("a heading").y
        };
        let (acronyms, types, modules) = (
            y(&mut sim, "Acronyms"),
            y(&mut sim, "Types"),
            y(&mut sim, "Modules"),
        );
        assert!(
            acronyms < types && types < modules,
            "Acronyms {acronyms}, Types {types}, Modules {modules}"
        );
    }
    // A term is a button to its definition.
    let sent = click(sim_of(&app), "Client");
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Editor(EditorMsg::OpenRel { rel, line: Some(4) })] if rel == "src/net.rs"
        ),
        "{sent:?}"
    );
    // The whole row is that button, its definition and its place as its
    // name: only the name pressed, and lit under the pointer, the rest of
    // the row was prose that did nothing.
    for part in ["A connection to one server", "src/net.rs:4"] {
        let sent = click(sim_of(&app), part);
        assert!(
            matches!(
                sent.as_slice(),
                [Message::Editor(EditorMsg::OpenRel { rel, line: Some(4) })] if rel == "src/net.rs"
            ),
            "{part}: {sent:?}"
        );
    }
    // Its band reaches as far past its words at the right as at the left,
    // from one margin of the page to the other.
    {
        let width = 1000.0;
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 700.0),
            super::glossary_home(&app),
        );
        let name = text_at(&mut sim, |t| t == "Client", 0).expect("the name");
        let place = text_at(&mut sim, |t| t == "src/net.rs:4", 0).expect("its place");
        let left = name.x;
        let right = width - (place.x + place.width);
        assert!(
            (left - right).abs() < 0.5 && (left - 28.0).abs() < 0.5,
            "its words {left} from the left and {right} from the right"
        );
    }
    // A folder is shown, with its explanation, not opened as a file.
    let sent = click(sim_of(&app), "src/wire");
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Explain(crate::ExplainMsg::Show(crate::explain::Node::Folder(p)))]
                if p == &root.join("src/wire")
        ),
        "{sent:?}"
    );
    // The filter narrows the list, by name or definition.
    let _ = app.update(Message::Glossary(GlossaryMsg::Searched("procedure".into())));
    assert!(on_page(&app, "RPC"));
    assert!(!on_page(&app, "Client"), "Client survived the filter");
    assert!(!on_page(&app, "Types"), "an empty section kept its heading");
    let _ = app.update(Message::Glossary(GlossaryMsg::Searched(
        "nothing-like-this".into(),
    )));
    assert!(on_page(&app, "No Term Matches"));
    // Its × leaves the page.
    let sent = click_right_of(
        || sim_of(&app),
        "Glossary",
        |m| matches!(m, Message::Glossary(GlossaryMsg::Close)),
    );
    // (The pointer over it opens its tip, which is said too.)
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Glossary(GlossaryMsg::Close))),
        "{sent:?}"
    );
    for msg in sent {
        let _ = app.update(msg);
    }
    assert!(!app.proj.glossary.showing);

    // With no terms the page says so and offers to look again: not to
    // rebuild what was never built (L17).
    app.proj.docs.files.clear();
    app.proj.docs.generation += 1;
    app.explain_cache_mut().clear();
    let _ = app.update(Message::Glossary(GlossaryMsg::Open));
    assert!(on_page(&app, "No Terms Found"));
    assert!(!on_page(&app, "Rebuild"));
    let sent = click(sim_of(&app), "Scan again");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Docs(DocsMsg::Refresh))),
        "{sent:?}"
    );
}

/// The Glossary page drawn over itself, on the one tree the app keeps
/// between repaints, as what its list sets changes: a search that narrows
/// it, another, none, a scroll, a search that finds nothing. Each other
/// test builds the page anew, and so missed it: the list told its rows
/// apart by a key, which iced's keyed column takes on trust — a heading
/// was laid out over a row's state where rows had left, and the app fell
/// over at a letter typed in its search (2026-12-05).
#[test]
fn the_glossary_page_is_redrawn_over_itself_as_its_list_changes() {
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let mut items: Vec<clew_protocol::DocItem> = (0..300)
        .map(|i| clew_protocol::DocItem {
            name: format!("Type{i:03}"),
            kind: "struct".into(),
            signature: String::new(),
            doc: "A type of the server's.".into(),
            line: i + 1,
            public: true,
            children: Vec::new(),
            refs: Vec::new(),
        })
        .collect();
    items.push(clew_protocol::DocItem {
        name: "frame".into(),
        kind: "function".into(),
        signature: String::new(),
        doc: "Frames a Remote Procedure Call (RPC) for the wire.".into(),
        line: 900,
        public: true,
        children: Vec::new(),
        refs: Vec::new(),
    });
    app.proj.docs.files = vec![clew_protocol::DocFile {
        doc: String::new(),
        rel: "src/types.rs".into(),
        items,
    }];
    app.proj.docs.generation += 1;
    app.explain_cache_mut().insert(
        crate::explain::Node::File(root.join("src/net.rs")),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Talks to the server.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    let _ = app.update(Message::Glossary(GlossaryMsg::Open));
    let mut renderer = iced_test::futures::futures::executor::block_on(
        <iced::Renderer as iced::advanced::renderer::Headless>::new(
            crate::fonts::UI,
            iced::Pixels(13.0),
            None,
        ),
    )
    .expect("a headless renderer");
    let size = Size::new(1000.0, 700.0);
    let searched = |q: &str| Message::Glossary(GlossaryMsg::Searched(q.into()));
    let scrolled = |to: f32| Message::Glossary(GlossaryMsg::Scrolled(to));
    let steps = [
        searched("t"),
        searched("ty"),
        searched("type29"),
        searched("rpc"),
        searched("server"),
        searched("nothing-like-this"),
        searched("net"),
        searched(""),
        scrolled(300.0),
        scrolled(5_000.0),
        scrolled(1.0e9),
        searched("type1"),
        scrolled(2_000.0),
        searched(""),
        scrolled(0.0),
    ];
    let mut cache = Cache::default();
    let mut redraw = |app: &App, cache: Cache| {
        UserInterface::build(super::glossary_home(app), size, cache, &mut renderer).into_cache()
    };
    cache = redraw(&app, cache);
    for step in steps {
        let _ = app.update(step);
        cache = redraw(&app, cache);
    }
    let _ = cache;
}

/// The glossary lists every term, however many, and builds only the rows
/// in view: a project with five hundred types shows its last, and its
/// modules after them, where the list is scrolled to them. It drew the
/// first 200 of a kind and said to narrow the rest down.
#[test]
fn a_long_glossary_lists_every_term_and_builds_the_rows_in_view() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let many = 500;
    let items: Vec<clew_protocol::DocItem> = (0..many)
        .map(|i| clew_protocol::DocItem {
            name: format!("Type{i:03}"),
            kind: "struct".into(),
            signature: String::new(),
            doc: "A type.".into(),
            line: i + 1,
            public: true,
            children: Vec::new(),
            refs: Vec::new(),
        })
        .collect();
    app.proj.docs.files = vec![clew_protocol::DocFile {
        doc: String::new(),
        rel: "src/types.rs".into(),
        items,
    }];
    app.proj.docs.generation += 1;
    app.explain_cache_mut().insert(
        crate::explain::Node::File(root.join("src/net.rs")),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Talks to the server.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    let _ = app.update(Message::Glossary(GlossaryMsg::Open));
    // The page with its list scrolled to where the app was told it is, as
    // the app's own list is.
    fn page(app: &App, tall: f32) -> iced_test::Simulator<'_, Message> {
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            Size::new(1000.0, tall),
            super::glossary_home(app),
        );
        if app.proj.glossary.scroll > 0.0 {
            sim.point_at(iced::Point::new(500.0, tall / 2.0));
            let _ = sim.simulate([Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Pixels {
                    x: 0.0,
                    y: -app.proj.glossary.scroll,
                },
            })]);
        }
        sim
    }
    // Tall enough that the whole list is in view: all of it is there.
    {
        let mut sim = page(&app, 40_000.0);
        for shown in ["Type000", "Type499", "Modules", "Talks to the server"] {
            assert!(shows(&mut sim, shown), "{shown} of the whole list");
        }
    }
    // In a window, what is in view and near it, not the rest.
    {
        let mut sim = page(&app, 700.0);
        assert!(shows(&mut sim, "Type000"));
        assert!(
            !shows(&mut sim, "Type499"),
            "a row far under the view was built"
        );
        assert!(!shows(&mut sim, "Modules"));
    }
    // Scrolled far down, the rows there — a row is 52 tall — and no longer
    // the first; at its end, the modules after the last type.
    let _ = app.update(Message::Glossary(GlossaryMsg::Scrolled(400.0 * 52.0)));
    {
        let mut sim = page(&app, 700.0);
        assert!(shows(&mut sim, "Type400"));
        assert!(
            !shows(&mut sim, "Type000"),
            "a row far over the view was built"
        );
    }
    let _ = app.update(Message::Glossary(GlossaryMsg::Scrolled(1.0e9)));
    {
        let mut sim = page(&app, 700.0);
        for shown in ["Type499", "Modules", "Talks to the server"] {
            assert!(shows(&mut sim, shown), "{shown} at the list's end");
        }
    }
    // A search begins at its top again: what it finds is read from its best.
    let _ = app.update(Message::Glossary(GlossaryMsg::Searched("type4".into())));
    assert_eq!(app.proj.glossary.scroll, 0.0);
    {
        let mut sim = page(&app, 700.0);
        assert!(shows(&mut sim, "100 of 501 terms"));
        assert!(shows(&mut sim, "Type400"));
        assert!(!shows(&mut sim, "Type399"));
    }
    let _ = app.update(Message::Glossary(GlossaryMsg::Searched(String::new())));
    // On a wide page the glossary is as wide as the page: held to a
    // column, its sides were bands of nothing.
    let wide = 1600.0;
    let mut sim = iced_test::Simulator::with_size(
        Default::default(),
        Size::new(wide, 900.0),
        super::glossary_home(&app),
    );
    let title = text_at(&mut sim, |t| t == "Glossary", 0).expect("its title");
    assert!(title.x < 40.0, "at the page's left: {}", title.x);
}

/// The settings' build choices, language by language: what each group
/// sets — and what the project's lsp.toml also sets — then what there is
/// to pick, each pick making the choice it names.
#[test]
fn the_languages_section_offers_each_languages_build_choices() {
    use clew_protocol::{
        COptions, CargoPackage, GoChoices, GoOptions, LanguageChoices, LanguageOptions,
        RustChoices, RustOptions, ToolchainCandidate,
    };
    let mut app = reader_app();
    app.proj.project_languages = vec!["c".into(), "go".into(), "lean".into(), "rust".into()];
    // The project's code is in them, as a scan finds it.
    app.proj.code_languages = app.proj.project_languages.clone();
    app.proj.file_languages = vec!["lua".into()];
    app.proj.lang_choices = LanguageChoices {
        rust: Some(RustChoices {
            features: vec!["cli/color".into()],
            ..Default::default()
        }),
        go: Some(GoChoices {
            tags: vec!["e2e".into()],
            goos: Some("windows".into()),
            goarch: None,
        }),
        ..Default::default()
    };
    app.proj.lang_options = Some(Ok(LanguageOptions {
        rust: Some(RustOptions {
            packages: vec![
                CargoPackage {
                    name: "app".into(),
                    root: true,
                    features: vec!["serde".into(), "tls".into()],
                    default: vec!["tls".into()],
                },
                CargoPackage {
                    name: "cli".into(),
                    root: false,
                    features: vec!["color".into()],
                    default: vec![],
                },
            ],
            targets: vec!["thumbv7em-none-eabihf".into()],
            project_sets: vec!["cargo.features".into()],
        }),
        go: Some(GoOptions {
            tags: vec!["integration".into()],
            project_sets: vec![],
        }),
        c: Some(COptions {
            databases: vec!["/p/build".into()],
            project_sets: vec![],
        }),
        toolchains: [(
            "lean".to_string(),
            vec![ToolchainCandidate {
                command: "/h/.elan/bin/lake".into(),
                name: "elan".into(),
                project: true,
            }],
        )]
        .into(),
        python: None,
    }));
    let mut sim = sim_tall(super::connect::languages_section(&app));
    for shown in [
        ".clew/lsp.toml also sets cargo.features. The settings here take precedence.",
        "Features",
        "Target",
        "cli:",
        "tls (default)",
        "e2e",
        "GOOS",
        "Automatic",
        "/p/build",
        "The lake found on the PATH",
        "elan (set by the project)",
        "Add a server program",
    ] {
        assert!(sim.find(shown).is_ok(), "{shown:?} is shown");
    }
    // What each group is for: behind the ⓘ by its title, not under it.
    for behind in [
        "What rust-analyzer checks the project with.",
        "The build tags and platform gopls uses for the project.",
        "The compilation database and flags clangd compiles with.",
        "The toolchain the language server runs from.",
    ] {
        assert!(
            sim.find(behind).is_err(),
            "{behind:?} is said only when asked"
        );
    }
    let _ = sim.click("serde");
    let _ = sim.click("integration");
    let chosen: Vec<LanguageChoices> = sim
        .into_messages()
        .filter_map(|m| match m {
            Message::Languages(crate::LanguagesMsg::Choose(next)) => Some(*next),
            _ => None,
        })
        .collect();
    assert_eq!(chosen.len(), 2, "{chosen:?}");
    assert_eq!(
        chosen[0].rust.as_ref().unwrap().features,
        ["cli/color", "serde"]
    );
    assert_eq!(chosen[1].go.as_ref().unwrap().tags, ["e2e", "integration"]);
    assert_eq!(
        chosen[1].go.as_ref().unwrap().goos.as_deref(),
        Some("windows")
    );
}

/// The TypeScript the TypeScript and JavaScript server runs, and the zig
/// zls uses: clew's own and the PATH's by default, the ones found to pick
/// from — the project's own TypeScript named as running its code, and said
/// so again once it is the one chosen.
#[test]
fn the_languages_section_picks_a_typescript_and_a_zig() {
    use clew_protocol::{LanguageChoices, LanguageOptions, ToolchainCandidate};
    let mut app = reader_app();
    app.proj.project_languages = vec!["typescript".into(), "zig".into()];
    // The project's code is in them, as a scan finds it.
    app.proj.code_languages = app.proj.project_languages.clone();
    let projects = "/p/node_modules/typescript/lib/tsserver.js".to_string();
    app.proj.lang_options = Some(Ok(LanguageOptions {
        toolchains: [
            (
                "typescript".to_string(),
                vec![ToolchainCandidate {
                    command: projects.clone(),
                    name: "The project's TypeScript 5.4.5 — runs the project's own code".into(),
                    project: true,
                }],
            ),
            (
                "zig".to_string(),
                vec![ToolchainCandidate {
                    command: "/h/.zvm/0.13.0/zig".into(),
                    name: "Zig 0.13.0 (zvm)".into(),
                    project: true,
                }],
            ),
        ]
        .into(),
        ..Default::default()
    }));
    let warning = "Runs the project's own code. Only for projects you trust.";
    let mut sim = sim_tall(super::connect::languages_section(&app));
    for shown in [
        "TypeScript and JavaScript",
        "Clew's built-in TypeScript 5",
        "The project's TypeScript 5.4.5 — runs the project's own code",
        "Zig",
        "Zig 0.13.0 (zvm)",
    ] {
        assert!(sim.find(shown).is_ok(), "{shown:?} is shown");
    }
    assert!(sim.find(warning).is_err(), "not said before it is chosen");
    // The project's TypeScript, picked by its row.
    let _ = sim.click("The project's TypeScript 5.4.5 — runs the project's own code");
    let chosen: Vec<LanguageChoices> = sim
        .into_messages()
        .filter_map(|m| match m {
            Message::Languages(crate::LanguagesMsg::Choose(next)) => Some(*next),
            _ => None,
        })
        .collect();
    assert_eq!(chosen.len(), 1);
    assert_eq!(chosen[0].typescript.as_deref(), Some(projects.as_str()));

    app.proj.lang_choices = chosen[0].clone();
    let mut sim = sim_tall(super::connect::languages_section(&app));
    assert!(sim.find(warning).is_ok(), "said once it is the one chosen");
}

/// Java's JDK, PHP's version and C#'s solution are picked from the ones
/// found, the server's own pick by default; the Ruby whose Ruby LSP runs,
/// Erlang's ELP and Haskell's language server from the programs found.
#[test]
fn the_languages_section_picks_a_jdk_a_php_a_solution_and_programs() {
    use clew_protocol::{LanguageChoices, LanguageOptions, ToolchainCandidate};
    let mut app = reader_app();
    app.proj.project_languages = ["java", "php", "csharp", "ruby", "erlang", "haskell"]
        .map(String::from)
        .to_vec();
    // The project's code is in them, as a scan finds it.
    app.proj.code_languages = app.proj.project_languages.clone();
    let one = |command: &str, name: &str| {
        vec![ToolchainCandidate {
            command: command.into(),
            name: name.into(),
            project: false,
        }]
    };
    app.proj.lang_options = Some(Ok(LanguageOptions {
        toolchains: [
            ("java".to_string(), one("/usr/lib/jvm/java-21", "JDK 21")),
            (
                "php".to_string(),
                one("8.2", "PHP 8.2 — composer.json's floor"),
            ),
            ("csharp".to_string(), one("/p/src/App.sln", "src/App.sln")),
            (
                "ruby".to_string(),
                one(
                    "/h/.rbenv/versions/3.3.0/bin/ruby-lsp",
                    "Ruby 3.3.0 (rbenv)",
                ),
            ),
            (
                "erlang".to_string(),
                one("/opt/elp/bin/elp", "elp in /opt/elp/bin"),
            ),
            (
                "haskell".to_string(),
                one("/h/.ghcup/bin/haskell-language-server-wrapper", "ghcup"),
            ),
        ]
        .into(),
        ..Default::default()
    }));
    let mut sim = sim_tall(super::connect::languages_section(&app));
    for shown in [
        "Java",
        "JDK 21",
        "PHP",
        "PHP 8.2 — composer.json's floor",
        "C#",
        "src/App.sln",
        "Ruby 3.3.0 (rbenv)",
        "The ruby-lsp found on the PATH",
        "The elp found on the PATH",
        "The haskell-language-server-wrapper found on the PATH",
    ] {
        assert!(sim.find(shown).is_ok(), "{shown:?} is shown");
    }
    // What each group is for: behind the ⓘ by its title.
    for behind in [
        "The Ruby that runs Ruby LSP.",
        "The Erlang Language Platform build to run.",
        "The Haskell language server to run.",
    ] {
        assert!(
            sim.find(behind).is_err(),
            "{behind:?} is said only when asked"
        );
    }
    let _ = sim.click("Ruby 3.3.0 (rbenv)");
    let chosen: Vec<LanguageChoices> = sim
        .into_messages()
        .filter_map(|m| match m {
            Message::Languages(crate::LanguagesMsg::Choose(next)) => Some(*next),
            _ => None,
        })
        .collect();
    assert_eq!(chosen.len(), 1);
    // The Ruby's row picks that Ruby's program.
    let ruby = chosen[0].servers.as_ref().and_then(|s| s.get("ruby"));
    assert_eq!(
        ruby.map(|r| (r.command.as_str(), r.args.is_none())),
        Some(("/h/.rbenv/versions/3.3.0/bin/ruby-lsp", true)),
        "a program found keeps its server's arguments"
    );
    // Each one's row chooses its own.
    type Pick = (
        &'static str,
        &'static str,
        fn(&LanguageChoices) -> Option<String>,
        &'static str,
    );
    let picks: [Pick; 5] = [
        ("java", "JDK 21", |c| c.java.clone(), "/usr/lib/jvm/java-21"),
        (
            "php",
            "PHP 8.2 — composer.json's floor",
            |c| c.php.clone(),
            "8.2",
        ),
        (
            "csharp",
            "src/App.sln",
            |c| c.csharp.clone(),
            "/p/src/App.sln",
        ),
        (
            "erlang",
            "elp in /opt/elp/bin",
            |c| Some(c.servers.as_ref()?.get("erlang")?.command.clone()),
            "/opt/elp/bin/elp",
        ),
        (
            "haskell",
            "ghcup",
            |c| Some(c.servers.as_ref()?.get("haskell")?.command.clone()),
            "/h/.ghcup/bin/haskell-language-server-wrapper",
        ),
    ];
    for (language, row_label, get, want) in picks {
        app.proj.project_languages = vec![language.to_string()];
        // The project's code is in them, as a scan finds it.
        app.proj.code_languages = app.proj.project_languages.clone();
        let mut sim = sim_tall(super::connect::languages_section(&app));
        let _ = sim.click(row_label);
        let chosen: Vec<LanguageChoices> = sim
            .into_messages()
            .filter_map(|m| match m {
                Message::Languages(crate::LanguagesMsg::Choose(next)) => Some(*next),
                _ => None,
            })
            .collect();
        assert_eq!(chosen.len(), 1, "{language}");
        assert_eq!(get(&chosen[0]).as_deref(), Some(want), "{language}");
    }
    app.proj.project_languages = ["java", "php", "csharp", "ruby", "erlang", "haskell"]
        .map(String::from)
        .to_vec();
    // The project's code is in them, as a scan finds it.
    app.proj.code_languages = app.proj.project_languages.clone();

    app.proj.lang_choices = LanguageChoices {
        php: Some("8.2".into()),
        servers: Some(
            [(
                "erlang".to_string(),
                clew_protocol::ServerChoice {
                    command: "/opt/elp/bin/elp".into(),
                    args: None,
                },
            )]
            .into(),
        ),
        ..Default::default()
    };
    // The ELP chosen is one of those found, not a program of the user's
    // own: no row of its own for it.
    let mut sim = sim_tall(super::connect::languages_section(&app));
    assert!(sim.find("elp in /opt/elp/bin").is_ok());
    assert!(
        sim.find("Your own program").is_err(),
        "the chosen ELP is the one found"
    );
}

/// A server program of the user's own, with arguments of their own, is the
/// one chosen; pressing its row again keeps it as it is. It used to choose
/// the bare program, its arguments dropped for clew's defaults, and the
/// server restarted with those.
#[test]
fn pressing_your_own_program_again_keeps_its_arguments() {
    use clew_protocol::{LanguageChoices, LanguageOptions, ServerChoice, ToolchainCandidate};
    let mut app = reader_app();
    app.proj.project_languages = vec!["lean".into()];
    // The project's code is in them, as a scan finds it.
    app.proj.code_languages = app.proj.project_languages.clone();
    app.proj.lang_options = Some(Ok(LanguageOptions {
        toolchains: [(
            "lean".to_string(),
            vec![ToolchainCandidate {
                command: "/opt/lake".into(),
                name: "elan".into(),
                project: false,
            }],
        )]
        .into(),
        ..Default::default()
    }));
    let own = ServerChoice {
        command: "/opt/lake".into(),
        args: Some(vec!["serve".into(), "--foo".into()]),
    };
    app.proj.lang_choices = LanguageChoices {
        servers: Some([("lean".to_string(), own.clone())].into()),
        ..Default::default()
    };
    let chosen: Vec<LanguageChoices> = click(
        sim_elem(super::connect::languages_section(&app)),
        "Your own program",
    )
    .into_iter()
    .filter_map(|m| match m {
        Message::Languages(crate::LanguagesMsg::Choose(next)) => Some(*next),
        _ => None,
    })
    .collect();
    assert_eq!(chosen.len(), 1, "{chosen:?}");
    assert_eq!(
        chosen[0].servers.as_ref().and_then(|s| s.get("lean")),
        Some(&own),
        "the arguments were dropped"
    );
}

/// Explain All with no AI key opens Settings on the page that takes one —
/// from the ⋯ menu and from its shortcut alike — not on whichever page
/// Settings showed last.
#[test]
fn explain_all_without_a_key_opens_settings_where_the_key_goes() {
    let mut app = reader_app();
    app.llm_available = false;
    open_tools_menu(&mut app);
    let sent = click(sim_of(&app), "Explain All");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Settings(crate::SettingsMsg::NeedKey))),
        "{sent:?}"
    );
    let mut app = reader_app();
    app.llm_available = false;
    app.settings.page = crate::SettingsPage::Shortcuts;
    let _ = app.run_command_action(crate::keymap::Action::ExplainAll);
    assert!(app.settings.open);
    assert_eq!(app.settings.page, crate::SettingsPage::LanguageModel);
}

/// Settings' shortcuts are drawn as the command bar draws them, a cap per
/// key: here, where they are learned, a command's keys were one pill of
/// words ("Ctrl+L"), its other keys plain text ("or Ctrl+G"), and the
/// reading motions a line of code ("h j k l   ← ↓ ↑ →").
#[test]
fn settings_draws_every_shortcut_as_key_caps() {
    let app = reader_app();
    let mut sim = sim_elem(super::connect::shortcuts_body(&app));
    // The motions, a cap a key.
    for key in ["h", "j", "k", "l", "gd", "za", "Esc", "F9"] {
        assert!(sim.find(key).is_ok(), "{key} is a cap of its own");
    }
    assert!(sim.find("h j k l   ← ↓ ↑ →").is_err());
    // A command's other keys after "or", as caps: where it has some — on
    // macOS, ⌘G is Find Next, no second key for Go to Line.
    assert_eq!(sim.find("or").is_ok(), !crate::keymap::MAC_KEYS);
    // No text holds a chord whole, or "or" and its keys together.
    let whole = |t: &str| t.contains("Ctrl+") || t.contains("Shift+") || t.starts_with("or ");
    assert!(
        sim.find(move |c: iced_test::selector::Candidate<'_>| match c {
            iced_test::selector::Candidate::Text { content, .. } if whole(content) => Some(()),
            _ => None,
        })
        .is_err()
    );
}

/// Some sixty shortcuts, and no way to find one but to read them all: a
/// filter finds one by its name or by its keys; a group with none left
/// goes, title and all; a filter nothing matches says so; and Escape in a
/// filled filter empties it, closing nothing.
#[test]
fn the_shortcuts_page_finds_a_shortcut_by_name_or_keys() {
    use crate::SettingsMsg;
    use iced_test::selector::Candidate;
    let mut app = reader_app();
    let _ = app.update(Message::Settings(SettingsMsg::OpenAt(
        crate::SettingsPage::Shortcuts,
    )));
    // What is typed in its field is what the page is narrowed to.
    let mut sim = sim_elem(super::connect::shortcuts_body(&app));
    let field = sim
        .find(|c: Candidate<'_>| match c {
            Candidate::TextInput { visible_bounds, .. } => visible_bounds,
            _ => None,
        })
        .expect("a filter field");
    sim.point_at(field.center());
    let _ = sim.simulate(iced_test::simulator::click());
    let _ = sim.typewrite("z");
    let sent = sent_by(sim);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Settings(SettingsMsg::ShortcutsFilter(q)) if q == "z")),
        "{sent:?}"
    );
    let narrowed = |app: &mut App, filter: &str| {
        let _ = app.update(Message::Settings(SettingsMsg::ShortcutsFilter(
            filter.into(),
        )));
    };
    let page_shows =
        |app: &App, said: &str| shows(&mut sim_elem(super::connect::shortcuts_body(app)), said);
    // By name: the commands that zoom, and no reading motion at all.
    narrowed(&mut app, "zoom");
    for shown in ["Commands", "Zoom in", "Zoom out"] {
        assert!(page_shows(&app, shown), "{shown}");
    }
    for gone in ["Go to file", "Reading motions", "Toggle fold"] {
        assert!(!page_shows(&app, gone), "{gone}");
    }
    // By its keys: gd is Go to definition's.
    narrowed(&mut app, "gd");
    assert!(page_shows(&app, "Go to definition"));
    assert!(!page_shows(&app, "Toggle fold"));
    // Nothing: said so, and no group's title over nothing.
    narrowed(&mut app, "nothing-like-this");
    assert!(page_shows(
        &app,
        "No shortcut matches \u{201c}nothing-like-this\u{201d}"
    ));
    assert!(!page_shows(&app, "Commands") && !page_shows(&app, "Reading motions"));
    // Escape in the filled filter empties it, and that press closes nothing.
    let _ = app.update(Message::Settings(SettingsMsg::ShortcutsFilterEscaped));
    assert!(app.settings.shortcuts_filter.is_empty());
    assert!(app.escape_taken && app.settings.open);
    app.escape_taken = false;
    // In an empty one, Escape goes on to do what it does.
    let _ = app.update(Message::Settings(SettingsMsg::ShortcutsFilterEscaped));
    assert!(!app.escape_taken);
    // Another page, or Settings closed: the next visit starts whole.
    narrowed(&mut app, "zoom");
    let _ = app.update(Message::Settings(SettingsMsg::Page(
        crate::SettingsPage::Appearance,
    )));
    assert!(app.settings.shortcuts_filter.is_empty());
    narrowed(&mut app, "zoom");
    let _ = app.update(Message::Settings(SettingsMsg::Close));
    assert!(app.settings.shortcuts_filter.is_empty());
}

/// The code's text size is set in Settings → Appearance too, where a
/// reader looks for it — it was in the zoom keys and the command bar
/// alone: a step smaller or larger, none past either end, and back to as
/// shipped once it is not.
#[test]
fn appearance_sets_the_codes_text_size() {
    use crate::app::state::{DEFAULT_FONT_SIZE, MAX_FONT_SIZE};
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Appearance,
    )));
    let size_shown = |app: &App, size: f32| {
        let size = format!("{size:.0}");
        sim_of(app).find(size.as_str()).is_ok()
    };
    assert!(shows(&mut sim_of(&app), "Code text size"));
    assert!(size_shown(&app, DEFAULT_FONT_SIZE));
    // As shipped: no way back to where it is already.
    assert!(sent_by_pressing(&app, "Actual size").is_empty());
    let sent = sent_by_pressing(&app, "Zoom in");
    assert!(
        matches!(sent.as_slice(), [Message::Editor(EditorMsg::FontSizeDelta(d))] if *d == 1.0),
        "{sent:?}"
    );
    for m in sent {
        let _ = app.update(m);
    }
    assert_eq!(app.font_size, DEFAULT_FONT_SIZE + 1.0);
    assert!(size_shown(&app, DEFAULT_FONT_SIZE + 1.0));
    let sent = sent_by_pressing(&app, "Actual size");
    assert!(
        matches!(sent.as_slice(), [Message::Editor(EditorMsg::FontSizeReset)]),
        "{sent:?}"
    );
    // At the largest, no larger.
    app.font_size = MAX_FONT_SIZE;
    assert!(sent_by_pressing(&app, "Zoom in").is_empty());
    assert!(!sent_by_pressing(&app, "Zoom out").is_empty());
    app.font_size = crate::theme::MIN_TEXT_SIZE;
    assert!(sent_by_pressing(&app, "Zoom out").is_empty());
}

/// The model was a field to type a name into, with no way to learn the
/// names but the provider's own pages: under it, the models the key can
/// call, asked of the provider on a click (nothing spent), then a list to
/// pick from. What it says without a key, while it asks, of an empty list,
/// and after the key changes.
#[test]
fn the_model_field_offers_the_models_the_key_can_call() {
    use crate::SettingsMsg;
    use crate::app::state::ModelList;
    let mut app = reader_app();
    let _ = app.update(Message::Settings(SettingsMsg::OpenAt(
        crate::SettingsPage::LanguageModel,
    )));
    app.settings.provider = crate::llm::Provider::DeepSeek;
    app.settings.key.clear();
    app.settings.key_from_env = false;
    app.settings.base_url = crate::llm::Provider::DeepSeek.default_base_url().into();
    app.settings.model = "my-own-model".into();
    let page_shows = |app: &App, said: &str| shows(&mut sim_of(app), said);
    assert!(page_shows(&app, "Show available models"));
    // No key: said so, nothing asked.
    let _ = app.update(Message::Settings(SettingsMsg::ListModels));
    if std::env::var("DEEPSEEK_API_KEY").is_err() {
        assert_eq!(
            app.settings.models,
            ModelList::Failed("Enter the API key first.".into())
        );
        assert!(page_shows(&app, "Enter the API key first."));
    }
    // A key: asked, and said while it is.
    let _ = app.update(Message::Settings(SettingsMsg::KeyChanged("sk-test".into())));
    let _ = app.update(Message::Settings(SettingsMsg::ListModels));
    let ModelList::Listing(number) = app.settings.models else {
        panic!("{:?}", app.settings.models);
    };
    assert!(page_shows(&app, "Listing models\u{2026}"));
    // An answer to an older asking is dropped.
    let _ = app.update(Message::Settings(SettingsMsg::ModelsListed {
        number: number - 1,
        result: Ok(vec!["stale".into()]),
    }));
    assert_eq!(app.settings.models, ModelList::Listing(number));
    let _ = app.update(Message::Settings(SettingsMsg::ModelsListed {
        number,
        result: Ok(vec!["deepseek-v4-flash".into(), "deepseek-v4-pro".into()]),
    }));
    assert!(matches!(&app.settings.models, ModelList::Listed(m) if m.len() == 2));
    // A name of the reader's own, not in the list: the list asks for a pick
    // and the field keeps the name.
    assert!(page_shows(&app, "Pick a model"));
    assert_eq!(app.settings.model, "my-own-model");
    // One in it: the list shows it picked.
    app.settings.model = "deepseek-v4-pro".into();
    assert!(!page_shows(&app, "Pick a model"));
    // Another key: the list was that key's.
    let _ = app.update(Message::Settings(SettingsMsg::KeyChanged(
        "sk-other".into(),
    )));
    assert_eq!(app.settings.models, ModelList::Unasked);
    // An empty list is said as one.
    let _ = app.update(Message::Settings(SettingsMsg::ListModels));
    let ModelList::Listing(number) = app.settings.models else {
        panic!("{:?}", app.settings.models);
    };
    let _ = app.update(Message::Settings(SettingsMsg::ModelsListed {
        number,
        result: Ok(Vec::new()),
    }));
    assert!(page_shows(&app, "The provider listed no models."));
    // A failure, in the provider's words.
    let _ = app.update(Message::Settings(SettingsMsg::ListModels));
    let ModelList::Listing(number) = app.settings.models else {
        panic!("{:?}", app.settings.models);
    };
    let _ = app.update(Message::Settings(SettingsMsg::ModelsListed {
        number,
        result: Err("DeepSeek API error 401: bad key".into()),
    }));
    assert!(page_shows(
        &app,
        "Couldn't list the models: DeepSeek API error 401: bad key"
    ));
    // Closed, the list is forgotten.
    let _ = app.update(Message::Settings(SettingsMsg::Discard));
    let _ = app.update(Message::Settings(SettingsMsg::Close));
    assert_eq!(app.settings.models, ModelList::Unasked);
}

/// What pressing the control named `name` in what `build` draws sends:
/// nothing for one that can do nothing now, nor for one not drawn. For a
/// control drawn as its glyph alone, named only where the pointer rests.
fn pressing<'a>(build: impl FnOnce() -> Element<'a, Message>, name: &str) -> Vec<Message> {
    crate::ui::heard::gather_of(build)
        .into_iter()
        .filter(|t| t.title == name)
        .map(|t| t.message)
        .collect()
}

/// What a press of the text size control named `said` sends, as `app`
/// stands: nothing for one that is off.
fn sent_by_pressing(app: &App, said: &str) -> Vec<Message> {
    crate::ui::heard::gather_of(|| super::connect::code_size(app))
        .into_iter()
        .filter(|t| t.title == said)
        .map(|t| t.message)
        .collect()
}

/// The status bar's target picker is there for a file whose dimming the
/// platform decides — Rust's, Go's, Haskell's — and not for one whose does
/// not (C#'s, Erlang's: their files' own symbols decide).
#[test]
fn the_target_picker_shows_for_languages_the_platform_dims() {
    let mut app = reader_app();
    let label = format!(
        "Built for {}",
        super::statusbar::target_name(&app.proj.reading_target)
    );
    for (lang, shown) in [
        ("rust", true),
        ("go", true),
        ("zig", true),
        ("haskell", true),
        ("csharp", false),
        ("erlang", false),
        ("python", false),
    ] {
        app.proj.panes[0].as_mut().unwrap().lang_key = Some(lang);
        let mut sim = sim_elem(super::statusbar::statusbar(&app));
        assert_eq!(sim.find(label.as_str()).is_ok(), shown, "{lang}");
    }
}

/// The platform picker leads with its system's mark — the apple, the
/// penguin, the four panes — and says which in the bar's own weight: a
/// system is known by its mark before its name is read, and the words in
/// the medium face stood out of a bar of quiet ones. Every system the
/// picker lists has a mark of its own; one it does not know, a bare
/// screen.
#[test]
fn the_platform_picker_leads_with_its_systems_mark() {
    use crate::glyph::Glyph;
    use crate::inactive::Target;
    crate::fonts::load();
    let mark = |os: &str, family: &str| {
        super::statusbar::target_glyph(&Target {
            label: "x".into(),
            os: os.into(),
            arch: "x86_64".into(),
            family: family.into(),
            env: None,
        })
    };
    assert_eq!(mark("macos", "unix"), Glyph::Apple);
    assert_eq!(mark("ios", "unix"), Glyph::Apple);
    assert_eq!(mark("linux", "unix"), Glyph::Penguin);
    assert_eq!(mark("windows", "windows"), Glyph::Panes);
    assert_eq!(mark("android", "unix"), Glyph::Android);
    assert_eq!(mark("unknown", "wasm"), Glyph::Remote);
    assert_eq!(mark("freebsd", "unix"), Glyph::Machine);
    for target in Target::presets() {
        assert_ne!(
            super::statusbar::target_glyph(&target),
            Glyph::Machine,
            "{}",
            target.label
        );
    }

    // In the picker: its padding, the mark, a gap, then the words, as wide
    // as the regular face sets them.
    let mut app = reader_app();
    app.proj.panes[0].as_mut().unwrap().lang_key = Some("rust");
    let label = format!(
        "Built for {}",
        super::statusbar::target_name(&app.proj.reading_target)
    );
    let mut sim = sim_elem(super::statusbar::platform_picker(&app));
    let words = text_at(&mut sim, |t| t == label, 0).expect("the picker's words");
    assert_eq!(words.x, 6.0 + 11.0 + 5.0, "after its mark");
    let wide =
        |font| super::steady::width_of(&label, super::ts::SMALL, crate::fonts::in_control(font));
    // (A measured width is rounded up to a whole point.)
    let (regular, medium) = (wide(crate::fonts::UI), wide(crate::fonts::UI_MEDIUM));
    assert!(regular < medium, "{regular} {medium}");
    assert!(
        words.width <= regular && regular - words.width < 1.0,
        "in the regular face: {} {regular}",
        words.width
    );
}

/// A file whose language has its own action gets it in the context menu,
/// under the go-tos; one whose language has none does not.
#[test]
fn the_context_menu_offers_the_languages_own_action() {
    let mut app = reader_app();
    let menu = |insight| crate::ContextMenu {
        pane: 0,
        line: 0,
        col: 0,
        x: 10.0,
        y: 10.0,
        insight,
        served: true,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter: None,
    };
    app.proj.context_menu = Some(menu(Some(crate::InsightKind::ExpandMacro)));
    assert!(shows(&mut sim_of(&app), "Expand Macro"));
    let sent = click(sim_of(&app), "Expand Macro");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Hover(HoverMsg::Insight))),
        "{sent:?}"
    );
    app.proj.context_menu = Some(menu(Some(crate::InsightKind::GoalState)));
    assert!(shows(&mut sim_of(&app), "Show Goal"));
    app.proj.context_menu = Some(menu(None));
    assert!(shows(&mut sim_of(&app), "Go to Definition"));
    for absent in ["Expand Macro", "Show Goal", "Show Type"] {
        assert!(!shows(&mut sim_of(&app), absent), "{absent}");
    }
}

/// The popup waits with "Asking…", then shows the answer; Open Definition
/// is there only when the answer points somewhere, and Escape closes it.
#[test]
fn the_insight_popup_shows_the_answer_and_where_it_points() {
    let mut app = reader_app();
    app.proj.insight = Some(crate::Insight {
        anchor: None,
        token: 1,
        kind: crate::InsightKind::ExpandMacro,
        title: "Expansion of MAX".into(),
        loading: true,
        prepared: Vec::new(),
        defined: None,
    });
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Expansion of MAX"));
        assert!(shows(&mut sim, "Asking…"));
    }
    assert!(!shows(&mut sim_of(&app), "Open definition"));
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Hover(HoverMsg::InsightClose))
    ));
    let answer = crate::app::insight::c_answer(clew_protocol::MacroExpansion {
        name: "MAX".into(),
        invocation: "MAX(1, 2)".into(),
        expanded: "((1) > (2) ? (1) : (2))".into(),
        file: "include/util.h".into(),
        line: 1,
        definition: "#define MAX(a, b) ((a) > (b) ? (a) : (b))".into(),
        truncated: false,
    });
    let (prepared, _) = app.prepare_segments(&answer.markdown);
    // The answer's code blocks, highlighted as the editor highlights C:
    // each block's lines, spans joined.
    let blocks: Vec<String> = prepared
        .iter()
        .filter_map(|seg| match seg {
            crate::PreparedSeg::Code(lines) => Some(
                lines
                    .iter()
                    .map(|l| l.spans.iter().map(|(t, _)| t.as_str()).collect::<String>())
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => None,
        })
        .collect();
    assert_eq!(
        blocks,
        [
            "MAX(1, 2)",
            "((1) > (2) ? (1) : (2))",
            "#define MAX(a, b) ((a) > (b) ? (a) : (b))"
        ]
    );
    if let Some(open) = app.proj.insight.as_mut() {
        open.loading = false;
        open.prepared = prepared;
        open.defined = answer.defined;
    }
    {
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, "Asking…"));
    }
    let sent = click(sim_of(&app), "Open definition");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Hover(HoverMsg::InsightOpenDefinition))),
        "{sent:?}"
    );
    let sent = click(sim_of(&app), "Close");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Hover(HoverMsg::InsightClose))),
        "{sent:?}"
    );
}

/// The margin's notes sit level with the functions they are about: a
/// note's name is drawn on its function's first line, and moves with the
/// code as it scrolls.
#[test]
fn a_margin_note_sits_level_with_its_function() {
    let mut app = reader_app();
    app.show_right_panel = true;
    app.proj.explain.view = None;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.explain.cache.insert(
        crate::explain::Node::Function {
            file: abs,
            name: "origin".into(),
            ordinal: 0,
        },
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Makes the point at zero.".into(),
            prompt_hash: crate::incremental::content_hash(b"t"),
            detail: None,
            basis: None,
        },
    );
    // `origin` runs from the file's third line to its fifth.
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "origin".into(),
        kind: "function".into(),
        line: 3,
        end_line: 5,
    }];
    let lh = app.line_height();
    let line_top = |app: &App| {
        let v = app.active_viewer().unwrap();
        super::body_top(app) + super::sheet_header_height(app) + 1.0 + v.row_of(2) as f32 * lh
            - v.scroll_y
    };
    let note_y = |app: &App| {
        let mut sim = sim_of(app);
        assert!(
            shows(&mut sim, "Makes the point at zero."),
            "the note says it"
        );
        text_at(&mut sim, |t| t == "origin", 0)
            .expect("the note's name")
            .y
    };
    let y = note_y(&app);
    assert!(
        (y - line_top(&app)).abs() < lh,
        "{y} level with {}",
        line_top(&app)
    );
    // Scrolled a line, the note goes with its function.
    app.proj.panes[0].as_mut().unwrap().scroll_y = lh;
    let scrolled = note_y(&app);
    assert!(
        (scrolled - (y - lh)).abs() < 1.0,
        "{scrolled} moved a line from {y}"
    );
}

/// The note on what the caret is in stays on screen as the code scrolls
/// away from it — at the margin's top while its function is above the view
/// — and says where it is, a press away: it went with its function, and
/// the reader looking on down lost what they were reading.
#[test]
fn the_carets_card_stays_when_its_function_scrolls_away() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.explain.view = Some(crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    });
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "origin".into(),
        kind: "function".into(),
        line: 3,
        end_line: 5,
    }];
    let goes_back = |app: &App| {
        click(sim_of(app), "function, line 3")
            .iter()
            .any(|m| matches!(m, Message::Editor(EditorMsg::OutlineJump(3))))
    };
    // Beside its function, it is where it is: no way back to offer.
    assert!(text_at(&mut sim_of(&app), |t| t == "origin", 0).is_some());
    assert!(!goes_back(&app), "a way back beside its own function");
    // Scrolled far past it: kept at the top, its line the way back.
    app.proj.panes[0].as_mut().unwrap().scroll_y = 5000.0;
    let mut sim = sim_of(&app);
    let name = text_at(&mut sim, |t| t == "origin", 0).expect("the card, kept on screen");
    assert!(
        name.y < app.window_height / 2.0,
        "kept at the top: {name:?}"
    );
    assert!(goes_back(&app), "no way back to its function");
}

/// A note beside a function the caret is not in says as much of its
/// summary as its lines hold, ending in an ellipsis — clipped at its foot,
/// it stopped mid-sentence, the line under it sliced through — and keeps
/// "function, line 3" whole, its name cut short instead.
#[test]
fn a_plain_note_ends_in_an_ellipsis_and_keeps_its_head_whole() {
    let mut app = reader_app();
    app.show_right_panel = true;
    app.proj.explain.view = None;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let name = "make_the_point_that_sits_at_the_origin_of_the_plane";
    let summary = "Makes the point at zero. ".repeat(20);
    app.proj.explain.cache.insert(
        crate::explain::Node::Function {
            file: abs,
            name: name.into(),
            ordinal: 0,
        },
        crate::explain::Cached {
            calls: Vec::new(),
            summary: summary.trim().to_string(),
            prompt_hash: crate::incremental::content_hash(b"t"),
            detail: None,
            basis: None,
        },
    );
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: name.into(),
        kind: "function".into(),
        line: 3,
        end_line: 5,
    }];
    let mut sim = sim_of(&app);
    let said = text_at(
        &mut sim,
        |t| t.starts_with("Makes the point") && t.ends_with('…'),
        0,
    )
    .expect("the summary, cut with an ellipsis");
    let line = super::explain_view::NOTE_SIZE * super::explain_view::NOTE_LINE_HEIGHT;
    assert!(
        said.height <= 3.0 * line + 1.0,
        "{} lines",
        said.height / line
    );
    assert!(
        text_at(&mut sim, |t| t == "function, line 3", 0).is_some(),
        "the head's kind and line, whole"
    );
    assert!(
        text_at(
            &mut sim,
            |t| t.starts_with("make_the_point") && t.ends_with('…'),
            0
        )
        .is_some(),
        "the long name cut to leave them room"
    );
}

/// The raised note keeps clear of voice's pill floating over the margin's
/// foot while it shows: low in the view, its references, date and Ask went
/// under the pill.
#[test]
fn the_raised_note_keeps_clear_of_the_ask_pill() {
    let mut app = reader_app();
    app.show_right_panel = true;
    listening(&mut app);
    assert!(super::askfloat::pill_shown(&app), "the pill shows");
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.explain.view = Some(crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    });
    let mut seen_low = false;
    for line in (4..60).step_by(2) {
        app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
            name: "origin".into(),
            kind: "function".into(),
            line,
            end_line: line + 2,
        }];
        let mut sim = sim_of(&app);
        let Some(note) = text_at(&mut sim, |t| t == "Ask", 0) else {
            continue; // the note is out of view
        };
        let pill = text_at(&mut sim, |t| t == "Listening", 0).expect("the pill");
        seen_low |= note.y > app.window_height * 0.6;
        // The pill's box, around its label: the height it is drawn at.
        let pill_h = crate::ui::askfloat::PILL_H;
        let pill_top = pill.center_y() - pill_h / 2.0;
        assert!(
            note.y + note.height <= pill_top,
            "line {line}: the note's Ask {note:?} is under the pill from {pill_top}"
        );
    }
    assert!(seen_low, "the note was never brought low in the view");
}

/// Voice's pill floats over the bottom panel's foot at its right, where a
/// run's output is: while it shows, the output's column ends above it, so
/// no line of it runs under the pill, scrolled to its end or not.
#[test]
fn no_line_of_a_runs_output_is_under_the_ask_pill() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    // Lines as wide as the column, as a log's are.
    let output: String = (1..=120)
        .map(|n| format!("printed line {n} {}\n", "x".repeat(200)))
        .collect();
    app.debug.no_debug = true;
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Running,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: vec![("stdout".into(), output)],
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.show_bottom = true;
    app.ask_view = crate::AskView::Hidden;
    listening(&mut app);
    let mut sim = sim_of(&app);
    let pill = text_at(&mut sim, |t| t == "Listening", 0).expect("the pill");
    let pill_h = crate::ui::askfloat::PILL_H;
    let pill_top = pill.center_y() - pill_h / 2.0;
    // The output, as much of it as is on screen (clipped to where its
    // column shows it).
    let shown = text_at(&mut sim, |t| t.contains("printed line 1 "), 0).expect("the output");
    assert!(shown.height > 3.0 * 14.0, "{shown:?}");
    assert!(
        shown.x + shown.width > pill.x,
        "the output reaches across under the pill's side: {shown:?} {pill:?}"
    );
    assert!(
        shown.y + shown.height <= pill_top,
        "{shown:?} runs under the pill from {pill_top}"
    );
}

/// M1: a run's output is shown at its end — its last line, most often the
/// result or the error — not at its first, with the rest below the panel's
/// foot and nothing to say there was more.
#[test]
fn a_runs_output_is_shown_at_its_end() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let output = (1..=120)
        .map(|n| ("stdout".to_string(), format!("printed line {n}\n")))
        .collect();
    app.debug.no_debug = true;
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Running,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output,
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.show_bottom = true;
    app.ask_view = crate::AskView::Hidden;
    let mut sim = sim_of(&app);
    assert!(
        text_at(&mut sim, |t| t == "printed line 120", 0).is_some(),
        "its last line is below the panel's foot"
    );
    assert!(
        text_at(&mut sim, |t| t == "printed line 1", 0).is_none(),
        "all of it fits: the test shows nothing"
    );
    // Its heading stays over it, as the other columns' do: among the
    // lines, it went out of sight with the first of them.
    assert!(
        text_at(&mut sim, |t| t == "OUTPUT", 0).is_some(),
        "the heading scrolled away"
    );
}

/// While the diff or Time Travel stands in the code's place, the note the
/// caret is in heads the margin — where it is with its function at the top
/// of the code — and no other note is laid beside lines that are not on
/// screen. Each was placed by the hidden code's scroll: the raised note a
/// banner lower than without the diff, the rest beside whatever of the
/// diff was there.
#[test]
fn a_diff_in_the_codes_place_leaves_the_margin_its_raised_note_alone() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let function = |name: &str, line: usize| crate::outline::Symbol {
        name: name.into(),
        kind: "function".into(),
        line,
        end_line: line + 2,
    };
    // `origin` heads the file and has the caret; `other`, further down,
    // is explained.
    app.proj.panes[0].as_mut().unwrap().symbols =
        vec![function("origin", 1), function("other", 10)];
    let node = |name: &str| crate::explain::Node::Function {
        file: abs.clone(),
        name: name.into(),
        ordinal: 0,
    };
    app.proj.explain.view = Some(node("origin"));
    app.proj.explain.cache.insert(
        node("other"),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Does the other thing.".into(),
            prompt_hash: crate::incremental::content_hash(b"t"),
            detail: None,
            basis: None,
        },
    );
    let margin = |app: &App| {
        let mut sim = sim_of(app);
        let raised = text_at(&mut sim, |t| t == "origin", 0).map(|r| r.y);
        (raised, shows(&mut sim, "Does the other thing."))
    };
    let (beside_code, other_shown) = margin(&app);
    let beside_code = beside_code.expect("the raised note beside the code");
    assert!(other_shown, "beside the code, the other note shows");

    app.proj.diff = Some(crate::DiffState::new(
        abs.clone(),
        "src/lib.rs".into(),
        Vec::new(),
    ));
    let (beside_diff, other_shown) = margin(&app);
    let beside_diff = beside_diff.expect("the raised note beside the diff");
    assert!(
        (beside_diff - beside_code).abs() < 1.0,
        "beside the diff at {beside_diff}, beside the code at {beside_code}"
    );
    assert!(!other_shown, "a note beside the diff's lines");
    app.proj.diff = None;

    let hv = app.proj.panes[0].clone().unwrap();
    app.proj.time_travel = Some(crate::TimeTravel {
        abs: abs.clone(),
        rel: "src/lib.rs".into(),
        lang: Some("rust"),
        scope: crate::TimeScope::File,
        commits: Vec::new(),
        idx: 0,
        viewer: Some(hv),
        scroll_y: 0.0,
        scroll_x: 0.0,
        caret: None,
        focus_line: None,
        reveal_change: false,
        loading: false,
        generation: 0,
        session: 0,
        scoped: 0,
        why: std::collections::HashMap::new(),
        why_loading: false,
        why_pending: std::collections::HashSet::new(),
        story: None,
        story_loading: false,
    });
    let (in_time_travel, other_shown) = margin(&app);
    let in_time_travel = in_time_travel.expect("the raised note in Time Travel");
    assert!(
        (in_time_travel - beside_code).abs() < 1.0,
        "in Time Travel at {in_time_travel}, beside the code at {beside_code}"
    );
    assert!(!other_shown, "a note beside Time Travel's lines");
}

/// The status bar and the tool strip paint no fill of their own: drawn
/// after the sheet, theirs cut the sheet's shadow off in a hard line —
/// under the sheet's rounded bottom corners, and down its right edge. The
/// window's fill, under everything, is their background.
#[test]
fn the_chrome_drawn_after_the_sheet_leaves_its_shadow_whole() {
    let theme = crate::theme::app_theme();
    assert!(crate::theme::sheet(&theme).shadow.blur_radius > 0.0);
    assert!(crate::theme::statusbar(&theme).background.is_none());
    assert!(crate::theme::strip(&theme).background.is_none());
    assert!(crate::theme::chrome(&theme).background.is_some());
}

/// The explanation in blocks has the margin to be read in: the raised card
/// reaches down it. In the summary's 193 pixels it showed three lines of the
/// first block, the last cut through, the rest only by scrolling a window
/// that size.
#[test]
fn the_explanation_in_blocks_has_the_margin_to_be_read_in() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "origin".into(),
        kind: "function".into(),
        line: 1,
        end_line: 3,
    }];
    let node = crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    };
    app.proj.explain.cache.insert(
        node.clone(),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Makes the point at zero.".into(),
            prompt_hash: crate::incremental::content_hash(b"t"),
            detail: Some(
                "Names the point it makes.\n\n\
                 Sets its x to zero.\n\n\
                 Sets its y to zero.\n\n\
                 Checks the two agree.\n\n\
                 Hands the point back."
                    .into(),
            ),
            basis: None,
        },
    );
    // Where the card ends: its actions' row, the lowest "Calls".
    let card_foot = |app: &App| {
        let mut sim = sim_of(app);
        (0..)
            .map_while(|nth| text_at(&mut sim, |t| t == "Calls", nth))
            .map(|r| r.y)
            .fold(f32::MIN, f32::max)
    };
    let _ = app.show_explanation(node.clone());
    assert!(!app.proj.explain.showing_detail);
    let summary_foot = card_foot(&app);
    let _ = app.update(Message::Explain(crate::ExplainMsg::ToggleBlocks));
    assert!(app.proj.explain.showing_detail);
    let said = format!("{:?}", app.proj.explain.prepared);
    assert!(said.contains("Hands the point back."), "{said}");
    let blocks_foot = card_foot(&app);
    assert!(
        blocks_foot - summary_foot > 200.0,
        "the card in blocks ends at {blocks_foot}, in summary at {summary_foot}"
    );
    assert!(
        blocks_foot < app.window_height,
        "its actions off the window at {blocks_foot}"
    );
}

/// The raised card holds the whole of a function's explanation, where it
/// runs past four lines: those were shown, and the rest scrolled out of a
/// window that size, cut through a line. A short one keeps the card's own
/// height.
#[test]
fn the_raised_card_holds_a_long_explanation_whole() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "origin".into(),
        kind: "function".into(),
        line: 1,
        end_line: 3,
    }];
    let node = crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    };
    let card_foot = |app: &mut App, summary: &str| {
        app.proj.explain.cache.insert(
            node.clone(),
            crate::explain::Cached {
                calls: Vec::new(),
                summary: summary.into(),
                prompt_hash: crate::incremental::content_hash(b"t"),
                detail: None,
                basis: None,
            },
        );
        let _ = app.show_explanation(node.clone());
        let mut sim = sim_of(app);
        (0..)
            .map_while(|nth| text_at(&mut sim, |t| t == "Calls", nth))
            .map(|r| r.y)
            .fold(f32::MIN, f32::max)
    };
    let short = card_foot(&mut app, "Makes the point at zero.");
    let shorter = card_foot(&mut app, "Zero.");
    assert!((short - shorter).abs() < 1.0, "{short} and {shorter}");
    let long = card_foot(
        &mut app,
        "Makes the point at zero, the origin every other point is measured \
         from. It builds the point from two zero coordinates rather than \
         asking for them, so a caller never passes the wrong ones. The \
         layout code calls it once per frame to anchor the grid, and the \
         tests call it to check that distances from it are the lengths \
         they expect. Nothing in it can fail, and it allocates nothing.",
    );
    assert!(
        long - short > 60.0,
        "the long card ends at {long}, the short one at {short}"
    );
    assert!(
        long < app.window_height,
        "its actions off the window at {long}"
    );
}

/// Escape in the Files view's filter empties it, as its × does: it stayed
/// filled however often Escape was pressed. Only while the filter has the
/// keyboard: Escape elsewhere leaves it be.
#[test]
fn escape_in_the_file_filter_clears_it() {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    app.file_filter = "cart".into();
    let escaped = |m: &Message| matches!(m, Message::Window(WindowMsg::FileFilterEscaped));
    let cleared =
        |m: &Message| matches!(m, Message::Window(WindowMsg::FileFilterChanged(s)) if s.is_empty());
    let escape = Event::Keyboard(keyboard::Event::KeyPressed {
        key: keyboard::Key::Named(keyboard::key::Named::Escape),
        modified_key: keyboard::Key::Named(keyboard::key::Named::Escape),
        physical_key: keyboard::key::Physical::Unidentified(
            keyboard::key::NativeCode::Unidentified,
        ),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::default(),
        text: None,
        repeat: false,
    });
    let press = |focus: bool| {
        let mut renderer = renderer();
        let size = Size::new(300.0, 600.0);
        let mut ui = UserInterface::build(
            super::sidebar::sidebar(&app),
            size,
            Cache::default(),
            &mut renderer,
        );
        if focus {
            let _ = run_operation::<()>(
                &mut ui,
                &renderer,
                iced::advanced::widget::operation::focusable::focus(super::file_filter_id()),
            );
        }
        let mut messages = Vec::new();
        let _ = ui.update(
            std::slice::from_ref(&escape),
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
        messages
    };
    assert!(press(true).iter().any(escaped), "Escape in the filter");
    assert!(
        !press(false).iter().any(escaped),
        "Escape with it unfocused"
    );
    // Its ×, just right of the field, does the same.
    let mut sim = sim_elem(super::sidebar::sidebar(&app));
    let field = sim
        .find(super::file_filter_id())
        .expect("the filter is on screen")
        .bounds();
    sim.point_at(Point::new(field.x + field.width + 12.0, field.center_y()));
    let _ = sim.simulate(iced_test::simulator::click());
    let sent: Vec<Message> = sim.into_messages().collect();
    assert!(sent.iter().any(cleared), "{sent:?}");
}

/// The Files filter's well lights its edge while the filter has the
/// keyboard, as every field's does: reached by F6, it showed only a caret.
#[test]
fn the_files_filter_lights_its_edge_while_it_has_the_keyboard() {
    use iced::advanced::renderer::Headless as _;
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    let size = Size::new(300.0, 600.0);
    let field = sim_elem(super::sidebar::sidebar(&app))
        .find(super::file_filter_id())
        .expect("the filter is on screen")
        .bounds();
    let accent = crate::theme::accent();
    // How near the well's top edge, over the field's middle, comes to the
    // accent: the least distance of any of its pixels.
    let nearest = |focus: bool| {
        let mut renderer = renderer();
        let mut ui = UserInterface::build(
            super::sidebar::sidebar(&app),
            size,
            Cache::default(),
            &mut renderer,
        );
        if focus {
            let _ = run_operation::<()>(
                &mut ui,
                &renderer,
                iced::advanced::widget::operation::focusable::focus(super::file_filter_id()),
            );
        }
        let _ = ui.update(
            &[Event::Window(window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))],
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
        ui.draw(
            &mut renderer,
            &crate::theme::app_theme(),
            &iced::advanced::renderer::Style {
                text_color: iced::Color::BLACK,
            },
            mouse::Cursor::Unavailable,
        );
        let rgba = renderer.screenshot(
            iced::Size::new(size.width as u32, size.height as u32),
            1.0,
            iced::Color::TRANSPARENT,
        );
        let x = field.center_x() as usize;
        (field.y as usize - 10..field.y as usize)
            .map(|y| {
                let i = (y * size.width as usize + x) * 4;
                let d = |c: u8, a: f32| (f32::from(c) / 255.0 - a).abs();
                d(rgba[i], accent.r) + d(rgba[i + 1], accent.g) + d(rgba[i + 2], accent.b)
            })
            .fold(f32::MAX, f32::min)
    };
    let (rest, lit) = (nearest(false), nearest(true));
    assert!(lit + 0.2 < rest, "lit {lit:.2}, at rest {rest:.2}");
}

/// A commit's day reads as a reader says it: the month and day, and the
/// year when it is not this one.
#[test]
fn a_commit_day_reads_as_month_and_day() {
    let now = 1_793_793_600; // 2026-11-04T12:00Z
    assert_eq!(super::short_date(now, now), "Nov\u{a0}4");
    assert_eq!(super::short_date(1_767_225_600, now), "Jan\u{a0}1"); // 2026-01-01
    assert_eq!(
        super::short_date(1_709_251_199, now),
        "Feb\u{a0}29,\u{a0}2024"
    );
    assert_eq!(
        super::short_date(946_598_400, now),
        "Dec\u{a0}31,\u{a0}1999"
    );
}

/// The note on what the caret is in says when its function last changed,
/// from the file's blame — the newest commit of its lines, or that one of
/// them is not committed yet — and how many functions call it.
#[test]
fn the_raised_note_says_when_its_function_changed() {
    use crate::git::{BlameLine, GitInfo};
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let node = crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    };
    app.proj.explain.view = Some(node);
    let blame = |time: i64, uncommitted: bool| BlameLine {
        commit: "c".into(),
        author: "a".into(),
        time,
        summary: "s".into(),
        uncommitted,
    };
    let set = |app: &mut App, lines: Vec<BlameLine>| {
        let v = app.proj.panes[0].as_mut().unwrap();
        v.symbols = vec![crate::outline::Symbol {
            name: "origin".into(),
            kind: "function".into(),
            line: 3,
            end_line: 5,
        }];
        v.git = Some(std::sync::Arc::new(GitInfo {
            blame: lines,
            status: Vec::new(),
            deleted_at: Default::default(),
        }));
    };
    // Lines 3–5 are `origin`; line 1's newer commit is not its.
    set(
        &mut app,
        vec![
            blame(1_793_793_600, false),
            blame(1, false),
            blame(946_598_400, false),
            blame(1_709_251_199, false),
            blame(946_598_400, false),
        ],
    );
    assert!(shows(&mut sim_of(&app), "Feb\u{a0}29,\u{a0}2024"));
    // A line of it edited since: its commits still date it — "Uncommitted"
    // read as if it were new.
    set(
        &mut app,
        vec![
            blame(1_793_793_600, false),
            blame(1, false),
            blame(946_598_400, true),
            blame(1_709_251_199, false),
            blame(946_598_400, false),
        ],
    );
    assert!(shows(&mut sim_of(&app), "Feb\u{a0}29,\u{a0}2024"));
    // None of it committed yet: said so.
    set(
        &mut app,
        vec![
            blame(1_793_793_600, false),
            blame(1, false),
            blame(946_598_400, true),
            blame(1_709_251_199, true),
            blame(946_598_400, true),
        ],
    );
    assert!(shows(&mut sim_of(&app), "Uncommitted"));
    // How many functions call it, from the project's call graph.
    assert!(shows(&mut sim_of(&app), "Calls"), "before the graph has it");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let call =
        |name: &str, callers: Vec<usize>, callees: Vec<usize>| clew_protocol::CallGraphNode {
            name: name.into(),
            kind: "function".into(),
            file: "src/lib.rs".into(),
            line: 1,
            callers,
            callees,
        };
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call("origin", vec![1, 2], vec![]),
                    call("a", vec![], vec![0]),
                    call("b", vec![], vec![0]),
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    // Their call sites unknown (a remote project's graph comes without
    // them): the functions that call it.
    assert!(shows(&mut sim_of(&app), "2 callers"));
    // Known: each place that calls it — `a` twice, `b` once — and not a
    // call of another name.
    let site = |caller: &str, callee: &str, line| crate::projectcalls::CallSite {
        caller: Some(caller.into()),
        callee: callee.into(),
        method: false,
        receiver: None,
        qualifier: None,
        arity: None,
        arguments: None,
        more_lists: 0,
        constant: None,
        line,
    };
    let lib = root.join("src/lib.rs");
    app.proj.calls_by_file.insert(
        lib.clone(),
        std::sync::Arc::new(crate::projectcalls::FileCalls::new(
            lib,
            crate::highlight::Lang::Rust,
            vec![
                site("a", "origin", 7),
                site("a", "origin", 8),
                site("b", "origin", 11),
                site("b", "other", 12),
            ],
            &[],
            Default::default(),
        )),
    );
    // Callers, as the Calls tab lists them, and the calls when one caller
    // makes more than one: `a` calls it twice.
    assert!(shows(&mut sim_of(&app), "2 callers, 3 calls"));
    // A call at the top of its file, in no function (Python's `if __name__
    // == "__main__": main()`), is a reference too: such a `main` read "0
    // references". A method call of that name is not one.
    let lib = root.join("src/lib.rs");
    let top = |callee: &str, method, line| crate::projectcalls::CallSite {
        caller: None,
        callee: callee.into(),
        method,
        receiver: None,
        qualifier: None,
        arity: None,
        arguments: None,
        more_lists: 0,
        constant: None,
        line,
    };
    app.proj.calls_by_file.insert(
        lib.clone(),
        std::sync::Arc::new(crate::projectcalls::FileCalls::new(
            lib,
            crate::highlight::Lang::Rust,
            vec![
                site("a", "origin", 7),
                site("a", "origin", 8),
                site("b", "origin", 11),
                top("origin", false, 20),
                top("origin", true, 21),
            ],
            &[],
            Default::default(),
        )),
    );
    assert!(shows(&mut sim_of(&app), "2 callers, 4 calls"));
    // Two callers of one name in one file — `save` in two classes — are two
    // callers, as the Calls tab lists them: they read as one.
    app.proj.project_calls.graph = std::sync::Arc::new(
        crate::projectcalls::ProjectCallGraph::from_wire(
            clew_protocol::CallGraph {
                nodes: vec![
                    call("origin", vec![1, 2], vec![]),
                    call("save", vec![], vec![0]),
                    clew_protocol::CallGraphNode {
                        line: 30,
                        ..call("save", vec![], vec![0])
                    },
                ],
            },
            |rel| root.join(rel),
        )
        .expect("a call graph"),
    );
    let lib = root.join("src/lib.rs");
    app.proj.calls_by_file.insert(
        lib.clone(),
        std::sync::Arc::new(crate::projectcalls::FileCalls::new(
            lib,
            crate::highlight::Lang::Rust,
            vec![site("save", "origin", 7), site("save", "origin", 31)],
            &[],
            Default::default(),
        )),
    );
    assert!(shows(&mut sim_of(&app), "2 callers"));
    assert!(!shows(&mut sim_of(&app), "1 caller, 2 calls"));
}

/// The margin, with no note to show, says why, centered under a muted icon
/// rather than as a line of text in a corner.
#[test]
fn the_right_panels_empty_sections_are_centered_notes() {
    let mut app = reader_app();
    app.show_right_panel = true;
    app.proj.explain.view = None;
    let mut sim = sim_of(&app);
    let hint = text_at(
        &mut sim,
        |t| t.contains("Move The Cursor Into A Function"),
        0,
    )
    .expect("the explain hint");
    // Centered in the margin, well in from its left edge.
    let panel_left = WINDOW.width - super::STRIP_W - super::SHEET_GAP - app.right_width;
    let center = hint.x + hint.width / 2.0;
    let panel_center = panel_left + app.right_width / 2.0;
    assert!(
        (center - panel_center).abs() < 12.0,
        "{hint:?} centered in the panel"
    );
}

/// An empty Ask shows what to ask, not a paragraph about asking; the hint
/// that answers have nothing to stand on yet is a quiet line, and only for
/// a project open with no server to run the agent, no index, nothing pinned.
#[test]
fn an_empty_ask_shows_questions_not_instructions() {
    let mut app = reader_app();
    {
        let mut sim = sim_elem(super::ask_panel(&app, 560.0));
        assert!(!shows(&mut sim, "Ask a question about this codebase"));
        assert!(!shows(&mut sim, "Run “Explain All”"));
        assert!(shows(&mut sim, "Answers draw on the open file"));
    }
    // A question that could not be asked says why there.
    app.proj.ask_notice = Some("Open a file to ask about it".into());
    {
        let mut sim = sim_elem(super::ask_panel(&app, 560.0));
        assert!(shows(&mut sim, "Open a file to ask about it"));
        assert!(!shows(&mut sim, "Answers draw on the open file"));
    }
    app.proj.ask_notice = None;
    app.proj.project = None;
    let mut sim = sim_elem(super::ask_panel(&app, 560.0));
    assert!(!shows(&mut sim, "Answers draw on the open file"));
    drop(sim);

    // H2: asked with no folder open — said so, with the way to one; it
    // said to configure embeddings, as plain words, under questions about
    // "this codebase" there was none of.
    let mut app = blank_app();
    // L14: said as the card opens, before anything is asked — it stood
    // blank until a question was sent.
    let mut sim = sim_elem(super::ask_panel(&app, 560.0));
    assert!(shows(&mut sim, "Open a folder to ask about its code"));
    drop(sim);
    app.proj.ask_input = "what is this?".into();
    // L10: the send button is not lit for a question with nowhere to go.
    let words = super::heard::gather_of(|| super::ask_panel(&app, 560.0));
    assert!(
        !words.iter().any(|w| w.title == "Send"),
        "Send offered with no folder open"
    );
    let _ = app.update(Message::Ask(AskMsg::Submit));
    assert_eq!(
        app.proj.ask_notice.as_deref(),
        Some("Open a folder to ask about its code")
    );
    let sent = click(sim_elem(super::ask_panel(&app, 560.0)), "Open Folder…");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Project(crate::ProjectMsg::OpenFolderPressed))),
        "{sent:?}"
    );
    assert!(!shows(
        &mut sim_elem(super::ask_panel(&app, 560.0)),
        "Try asking"
    ));
    // The embeddings it is about, where they are what is missing: their
    // page of Settings, a click away.
    let mut app = reader_app();
    app.proj.ask_notice = Some(crate::app::embedding::why_no_embeddings());
    app.proj.ask_notice_embeddings = true;
    let sent = click(sim_elem(super::ask_panel(&app, 560.0)), "Settings");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Settings(crate::SettingsMsg::OpenAt(
                crate::app::state::SettingsPage::Embeddings
            ))
        )),
        "{sent:?}"
    );
}

/// The palette's rows show each command and its keys, a cap per key; a
/// click sends the command it shows, by its title.
#[test]
fn the_palette_lists_commands_with_their_keys() {
    let mut app = reader_app();
    app.proj.finder.open = true;
    app.proj.finder.query = ">call".into();
    app.refresh_palette();
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Call Graph"));
        // Its keys, a cap each.
        let keys = super::split_caps(&crate::keymap::local_keys("⇧⌘C"));
        assert!(keys.len() > 1, "{keys:?}");
        for key in keys {
            assert!(shows(&mut sim, &key), "the {key} cap");
        }
    }
    let sent = click(sim_of(&app), "Call Graph");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Nav(NavMsg::PaletteRun(t)) if t == "Call Graph")),
        "{sent:?}"
    );
    app.proj.finder.query = ">nothing like this".into();
    app.refresh_palette();
    assert!(shows(&mut sim_of(&app), "No matching command"));
}

/// Where Ask's pill and card stand, in window coordinates: their right
/// edge, left of the tool strip, and their bottom edge, over the status bar.
fn ask_corner_edges() -> (f32, f32) {
    (
        WINDOW.width - super::askfloat::ASK_RIGHT,
        WINDOW.height - super::STATUSBAR_H - super::askfloat::ASK_MARGIN,
    )
}

/// Voice listening, with nothing heard yet: its pill in Ask's corner while
/// Ask is put away.
fn listening(app: &mut App) {
    app.voice.mic_on = true;
    app.voice.phase = crate::app::voice::VoicePhase::Listening {
        since: std::time::Instant::now(),
        level: 0.0,
    };
}

/// The top of voice's pill in Ask's corner, while it shows.
fn pill_top() -> f32 {
    ask_corner_edges().1 - super::askfloat::PILL_H
}

/// What a click at `at` sends.
fn press_at(app: &App, at: Point) -> Vec<Message> {
    let mut sim = sim_of(app);
    sim.point_at(at);
    let _ = sim.simulate(iced_test::simulator::click());
    sent_by(sim)
}

/// The floating Ask, on screen: the field at the top searches, and the
/// pill in the corner opens Ask; the card stands in that corner, its
/// conversation in it, the code above and beside it taking its own clicks;
/// Esc hides it to the pill, and put away the pill goes too; the large
/// window's dimmed rest makes it a card again when clicked.
/// A question to try names code as code (`total()` in the code font, not
/// "How does total handle…" run into the prose), and a click still asks
/// it, backticks and all, as the model wrote it.
#[test]
fn a_question_to_try_sets_its_names_as_code() {
    let mut app = reader_app();
    app.llm_available = false;
    let q = "What does `total()` return?".to_string();
    app.proj
        .suggestions
        .insert(app.suggest_key(), vec![q.clone()]);
    let _ = app.update(Message::Ask(AskMsg::Open));
    let mut sim = sim_of(&app);
    let caption = text_at(&mut sim, |t| t == "Try asking", 0).expect("Try asking");
    assert!(!shows(&mut sim, "`"), "a backtick is shown to the reader");
    // Its name in the code font, its backticks not drawn (rich text is not
    // seen by the simulator, so the pieces are checked as they are made); a
    // lone backtick sets nothing apart.
    assert_eq!(
        super::panels::question_pieces(&q),
        vec![
            ("What does ".to_string(), false),
            ("total()".to_string(), true),
            (" return?".to_string(), false),
        ]
    );
    assert_eq!(
        super::panels::question_pieces("Why `x?"),
        vec![("Why x?".to_string(), false)]
    );
    let at = Point::new(caption.x + 24.0, caption.y + caption.height + 14.0);
    let mut sim = sim_of(&app);
    sim.point_at(at);
    let _ = sim.simulate(iced_test::simulator::click());
    let sent = sent_by(sim);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::Suggested(s)) if *s == q)),
        "the question is not asked: {sent:?}"
    );
}

#[test]
fn the_floating_ask_is_driven_from_the_screen() {
    let mut app = reader_app();
    assert_eq!(app.ask_view, crate::AskView::Hidden, "the pill, at first");
    // The field at the top is search: it opens the finder.
    assert!(matches!(
        click(sim_of(&app), "Search files, symbols and commands").as_slice(),
        [Message::Nav(crate::NavMsg::FinderOpened(
            crate::session::finder::FinderMode::Files
        ))]
    ));
    // Ask is on the strip, right above Settings, and opens it; nothing of
    // it is in the corner, where the code is the code's.
    let ask_at = super::strip_tool_center(&app, super::StripTool::Ask);
    let settings_at = super::strip_tool_center(&app, super::StripTool::Settings);
    assert_eq!(ask_at.x, settings_at.x);
    assert!(
        ask_at.y < settings_at.y && settings_at.y - ask_at.y < super::ICON_BTN + 4.0,
        "right above Settings: {ask_at:?} {settings_at:?}"
    );
    let asks = |app: &App| {
        press_at(app, super::strip_tool_center(app, super::StripTool::Ask))
            .iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::Toggle)))
    };
    assert!(asks(&app));
    assert!(!super::askfloat::pill_shown(&app));
    assert!(!shows(&mut sim_of(&app), "Ask"), "no label in the corner");
    // A card in the corner, with a conversation in it.
    app.ask_view = crate::AskView::Compact;
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 1,
        question: "where is the origin?".into(),
        ..Default::default()
    });
    {
        let mut sim = sim_of(&app);
        let question = text_at(&mut sim, |t| t == "where is the origin?", 0)
            .expect("the conversation is on the card");
        let place = super::ask_place(&app).unwrap();
        let (right, _) = ask_corner_edges();
        assert!(
            (place.left + place.width - right).abs() < 1.0,
            "the card's right edge by the tool strip: {place:?}"
        );
        assert!(
            question.x >= place.left && question.x < place.left + place.width,
            "on the card: {question:?} in {place:?}"
        );
        assert!(
            !shows(&mut sim, "Keep in the margin"),
            "Ask is the whole project's: it is no tab of a file's margin"
        );
    }
    // Ask on the strip, pressed with the card open, puts it away.
    assert!(asks(&app));
    // The code beside the card takes its own clicks.
    let mut sim = sim_of(&app);
    let beside = super::ask_place(&app).unwrap().left - 60.0;
    sim.point_at(iced::Point::new(beside, 300.0));
    let _ = sim.simulate(iced_test::simulator::click());
    let sent = sent_by(sim);
    assert!(
        !sent.iter().any(|m| matches!(m, Message::Ask(_))),
        "{sent:?}"
    );
    // Esc puts it away — Ask still on the strip, and no count of its
    // answers anywhere.
    assert!(app.step_ask_down());
    assert_eq!(app.ask_view, crate::AskView::Hidden);
    assert!(super::ask_place(&app).is_none());
    assert!(asks(&app));
    assert!(!shows(&mut sim_of(&app), "1 answer"));
    // Closed with its ×, Ask is still there to click on the strip.
    let _ = app.update(Message::Ask(AskMsg::Open));
    let _ = app.update(Message::Ask(AskMsg::Close));
    assert_eq!(app.ask_view, crate::AskView::Hidden);
    assert!(asks(&app));
    let _ = app.update(Message::Ask(AskMsg::Toggle));
    assert_eq!(app.ask_view, crate::AskView::Compact);
    let _ = app.update(Message::Ask(AskMsg::Toggle));
    assert_eq!(
        app.ask_view,
        crate::AskView::Hidden,
        "the shortcut hides it"
    );
    // Large: centred, and a click on the dimmed rest makes it a card.
    app.ask_view = crate::AskView::Expanded;
    {
        let mut sim = sim_of(&app);
        // The first is the card's name — the session is named for its
        // first question — the second the question's bubble.
        let question = text_at(&mut sim, |t| t == "where is the origin?", 1).unwrap();
        let place = super::ask_place(&app).unwrap();
        // The card is centred; the question, a bubble, sits at its right.
        let left = (WINDOW.width - place.width) / 2.0;
        assert!(
            (place.left - left).abs() < 1.0,
            "centred: {place:?}, from {left}"
        );
        assert!(
            question.x > left + place.width / 2.0
                && question.x + question.width < left + place.width,
            "the question at the card's right: {question:?} in {place:?}"
        );
    }
    let mut sim = sim_of(&app);
    sim.point_at(iced::Point::new(20.0, 400.0));
    let _ = sim.simulate(iced_test::simulator::click());
    assert!(matches!(
        sent_by(sim).as_slice(),
        [Message::Ask(AskMsg::Shrink)]
    ));
}

/// The card is named for its session; its name opens the menu of
/// sessions, which offers a new one and lists this project's, the one on
/// screen marked, each saying when it was last asked in; a pick goes back to
/// it, and + on the card starts a new one.
#[test]
fn the_card_names_its_session_and_lists_the_others() {
    use crate::app::ask_sessions::{AskSession, SavedTurn, now};
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    let turn = || SavedTurn {
        question: "q".into(),
        spoken: false,
        answer: "a".into(),
    };
    app.proj.ask_sessions = vec![
        AskSession {
            id: 1,
            title: "Where is the origin?".into(),
            updated: now() - 120,
            turns: vec![turn()],
        },
        AskSession {
            id: 2,
            title: "How is a host connected?".into(),
            updated: now() - 7_200,
            turns: vec![turn(), turn()],
        },
    ];
    app.proj.ask_session = Some(1);
    let name_at = |app: &App| text_at(&mut sim_of(app), |t| t == "Where is the origin?", 0);
    let shut = name_at(&app);
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Where is the origin?"), "the card's name");
        assert!(
            !shows(&mut sim, "How is a host connected?"),
            "the menu is shut"
        );
    }
    let sent = click(sim_of(&app), "Where is the origin?");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::SessionsMenu(true)))),
        "{sent:?}"
    );
    app.ask_sessions_menu = true;
    // The menu drops over the window: the card, and its name, stay where
    // they were — the card grew to its full height to hold the menu, and
    // its header jumped up the window from under the pointer.
    assert!(shut.is_some());
    assert_eq!(name_at(&app), shut, "the card's header stays put");
    {
        let mut sim = sim_of(&app);
        // A new session is the header's +, beside the menu: not a second
        // time in it.
        assert!(!shows(&mut sim, "New session"));
        assert!(shows(&mut sim, "How is a host connected?"));
        assert!(shows(&mut sim, "2 min ago, 1 question"));
        assert!(shows(&mut sim, "2 h ago, 2 questions"));
    }
    let sent = click(sim_of(&app), "How is a host connected?");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::SwitchSession(2)))),
        "{sent:?}"
    );
    // Searched: only what has it, with where it is when it is past the name.
    app.proj.ask_sessions[1].turns[1].answer = "Over SSH, with the user's own keys.".into();
    app.ask_sessions_query = "ssh".into();
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "1 session found"));
        assert!(shows(&mut sim, "How is a host connected?"));
        assert!(shows(&mut sim, "Over SSH, with the user's own keys."));
        assert!(
            !shows(&mut sim, "2 min ago, 1 question"),
            "the other is not found"
        );
    }
    app.ask_sessions_query = "kubernetes".into();
    assert!(shows(&mut sim_of(&app), "No sessions match “kubernetes”."));
}

/// A session named in Chinese — about an em a character — is cut to the
/// room the card's header leaves it, as a name in Latin letters is: New,
/// Expand and Close after it all still answer a click. In the menu,
/// the name stops short of the × that forgets it.
#[test]
fn a_long_chinese_session_name_leaves_the_cards_buttons_in_reach() {
    use crate::app::ask_sessions::{AskSession, SavedTurn, now};
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    let name = "服务器在哪里把改动过的文件变成它要发送的相对路径以及为什么";
    let session = |id| AskSession {
        id,
        title: name.into(),
        updated: now(),
        turns: vec![SavedTurn {
            question: name.into(),
            spoken: false,
            answer: "a".into(),
        }],
    };
    app.proj.ask_sessions = vec![session(1), session(2)];
    app.proj.ask_session = Some(1);
    let title = text_at(&mut sim_of(&app), |t| t.starts_with("服务器"), 0)
        .expect("the session's name on the card");
    type Sent = fn(&Message) -> bool;
    let wanted: [(&str, Sent); 3] = [
        ("New session", |m| {
            matches!(m, Message::Ask(AskMsg::NewSession))
        }),
        ("Expand", |m| matches!(m, Message::Ask(AskMsg::Expand))),
        ("Close", |m| matches!(m, Message::Ask(AskMsg::Close))),
    ];
    let mut sent = Vec::new();
    for dx in (1..=100).map(|i| i as f32 * 4.0) {
        let mut sim = sim_of(&app);
        sim.point_at(Point::new(title.x + title.width + dx, title.center_y()));
        let _ = sim.simulate(iced_test::simulator::click());
        sent.extend(sent_by(sim));
        if wanted.iter().all(|(_, is)| sent.iter().any(is)) {
            break;
        }
    }
    for (button, is) in wanted {
        assert!(sent.iter().any(is), "{button} is out of reach: {sent:?}");
    }
    // In the menu: cut short of the ×.
    app.ask_sessions_menu = true;
    // (The card is as tall as it may be with its menu open: its name is
    // higher.)
    let name = text_at(&mut sim_of(&app), |t| t.starts_with("服务器"), 0)
        .expect("the session's name on the card");
    let below = name.y + name.height;
    let shown = sim_of(&app)
        .find(move |c: iced_test::selector::Candidate<'_>| match c {
            iced_test::selector::Candidate::Text {
                content,
                visible_bounds: Some(bounds),
                ..
            } if content.starts_with("服务器") && bounds.y > below => Some(content.to_string()),
            _ => None,
        })
        .expect("the session's name in the menu");
    assert!(shown.ends_with('…'), "{shown}");
    assert!(
        super::sheet::text_width(&shown, super::ts::BASE, crate::fonts::UI)
            <= super::askfloat::SESSIONS_MENU_NAME_W,
        "{shown}"
    );
}

/// The menu's search stays while what it holds still filters the menu —
/// the session it found forgotten, the one left not found by it — so it
/// can be cleared.
#[test]
fn the_sessions_search_stays_while_it_filters_the_menu() {
    use crate::app::ask_sessions::{AskSession, SavedTurn, now};
    use iced_test::selector::Candidate;
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    let session = |id, title: &str| AskSession {
        id,
        title: title.into(),
        updated: now(),
        turns: vec![SavedTurn {
            question: title.into(),
            spoken: false,
            answer: "a".into(),
        }],
    };
    app.proj.ask_sessions = vec![
        session(1, "Where is the origin?"),
        session(2, "How is a host connected?"),
    ];
    app.proj.ask_session = Some(1);
    app.ask_sessions_menu = true;
    app.ask_sessions_query = "host".into();
    let _ = app.update(Message::Ask(AskMsg::DeleteSession(2)));
    assert_eq!(app.proj.ask_sessions.len(), 1);
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "No sessions match “host”."));
    let field = sim.find(|c: Candidate<'_>| match c {
        Candidate::TextInput {
            visible_bounds,
            state,
            ..
        } if state.text() == "host" => visible_bounds,
        _ => None,
    });
    assert!(field.is_ok(), "the search that filters the menu is gone");
}

/// The margin's "not explained yet" note speaks the language just chosen:
/// laid out once, it stayed in the one spoken when the file opened.
#[test]
fn the_unexplained_note_follows_a_language_switch() {
    use crate::i18n::{Lang, with_lang};
    let mut app = reader_app();
    let abs = app.active_viewer().unwrap().abs.clone();
    let said = |app: &App| format!("{:?}", app.proj.explain.prepared);
    let _ = app.show_explanation(crate::explain::Node::File(abs));
    assert!(said(&app).contains("Not explained yet"), "{}", said(&app));
    with_lang(Lang::Fr, || {
        let _ = app.respeak_explanation();
    });
    assert!(said(&app).contains("Pas encore expliqué"), "{}", said(&app));
}

/// Smart Turn in Voice settings: its download says its size; once it is
/// here, Remove; what went wrong with it is said under it — and that it
/// cannot run without `clew-speak` beside Clew.
#[test]
fn smart_turn_is_offered_in_voice_settings() {
    use crate::VoiceMsg;
    let mut app = reader_app();
    let dir = crate::app::tests::test_dir("ui-smart-turn");
    let _ = std::fs::remove_dir_all(&dir);
    let store = clew_voice::models::Store::new(dir);
    app.voice.store = Some(store.clone());
    let mut sim = sim_elem(super::voice_section(&app));
    assert!(shows(&mut sim, "Smart Turn"));
    assert!(
        !shows(&mut sim, "waits through a pause to think"),
        "what it is for, behind its ⓘ"
    );
    assert!(matches!(
        click(sim, "Download (9 MB)").as_slice(),
        [Message::Voice(VoiceMsg::DownloadTurn)]
    ));
    std::fs::create_dir_all(clew_voice::turn::dir(&store)).unwrap();
    std::fs::File::create(clew_voice::turn::path(&store))
        .unwrap()
        .set_len(clew_voice::turn::MODEL.bytes)
        .unwrap();
    app.voice.turn.error = Some("the model failed: it broke".into());
    let mut sim = sim_elem(super::voice_section(&app));
    assert!(shows(&mut sim, "the model failed: it broke"));
    assert!(!shows(&mut sim, "Download (9 MB)"));
    assert!(matches!(
        click(sim, "Remove").as_slice(),
        [Message::Voice(VoiceMsg::RemoveTurn)]
    ));
    app.voice.turn.judges = None;
    let mut sim = sim_elem(super::voice_section(&app));
    assert!(shows(
        &mut sim,
        "This model needs clew-speak, which isn't installed alongside Clew"
    ));
    let _ = std::fs::remove_dir_all(store.dir());
}

/// Waiting for "Hey, Clew" in Voice settings: its switch, and the keyword
/// spotter it needs — its download saying its size, once here Remove, what
/// went wrong under it, and that it cannot run without `clew-speak`. The
/// microphone, while it waits, is drawn in the accent, and says the phrase
/// starts it too.
#[test]
fn the_wake_phrase_is_offered_in_voice_settings() {
    use crate::VoiceMsg;
    let _turn = crate::app::wake::TEST_TURN
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut app = reader_app();
    let dir = crate::app::tests::test_dir("ui-wake-phrase");
    let _ = std::fs::remove_dir_all(&dir);
    let store = clew_voice::models::Store::new(dir);
    app.voice.store = Some(store.clone());
    let mut sim = sim_elem(super::voice_section(&app));
    assert!(shows(&mut sim, "Start listening when you say “Hey, Clew”"));
    assert!(shows(
        &mut sim,
        "goes only to a small model on this computer"
    ));
    assert!(shows(&mut sim, "Keyword Spotter"));
    assert!(matches!(
        click(sim, "Download (33 MB)").as_slice(),
        [Message::Voice(VoiceMsg::DownloadWake)]
    ));
    let wake = clew_voice::wake::dir(&store);
    std::fs::create_dir_all(&wake).unwrap();
    for file in clew_voice::wake::MODEL.files {
        std::fs::File::create(wake.join(file.name))
            .unwrap()
            .set_len(file.bytes)
            .unwrap();
    }
    app.voice.wake.error = Some("the folder could not be removed".into());
    let mut sim = sim_elem(super::voice_section(&app));
    assert!(shows(&mut sim, "the folder could not be removed"));
    assert!(!shows(&mut sim, "Download (33 MB)"));
    assert!(!shows(&mut sim, "Try again"), "tried again by itself");
    drop(sim);
    // Waiting ended by failing, its switch still on: that it stopped, and
    // why — and Try again begins it.
    app.voice.wake.error = None;
    app.voice.prefs.wake = true;
    app.voice.wake.failed = Some("the keyword spotter could not keep up".into());
    let mut sim = sim_elem(super::voice_section(&app));
    assert!(shows(
        &mut sim,
        "Stopped waiting for “Hey, Clew”: the keyword spotter could not keep up"
    ));
    assert!(matches!(
        click(sim, "Try again").as_slice(),
        [Message::Voice(VoiceMsg::SetWake(true))]
    ));
    // A download's failure after it is said as such, not with Try again,
    // which would not try the download.
    app.voice.wake.error = Some("the connection was reset".into());
    let mut sim = sim_elem(super::voice_section(&app));
    assert!(shows(&mut sim, "the connection was reset"));
    let again = text_at(&mut sim, |t| t == "Try again", 0).expect("Try again");
    let error = text_at(&mut sim, |t| t == "the connection was reset", 0).unwrap();
    assert!(again.y > error.y, "beside the waiting's failure, under it");
    drop(sim);
    app.voice.wake.error = None;
    app.voice.prefs.wake = false;
    app.voice.wake.failed = None;
    let sim = sim_elem(super::voice_section(&app));
    assert!(matches!(
        click(sim, "Remove").as_slice(),
        [Message::Voice(VoiceMsg::RemoveWake)]
    ));
    app.voice.wake.spotters = None;
    let mut sim = sim_elem(super::voice_section(&app));
    assert!(shows(
        &mut sim,
        "This model needs clew-speak, which isn't installed alongside Clew"
    ));
    drop(sim);
    // Waiting: the microphone at rest says so.
    let rest = crate::theme::fg_muted();
    assert_eq!(super::askfloat::talk_tip(&app), "Talk");
    assert_eq!(super::askfloat::talk_tint(&app, rest), rest);
    crate::app::wake::testing::ready(&mut app, store.clone());
    assert!(app.resume_waiting());
    assert_eq!(super::askfloat::talk_tip(&app), "Talk, or say “Hey, Clew”");
    assert_eq!(
        super::askfloat::stop_listening_tip(&app),
        "Stop listening, or say “Bye, Clew”"
    );
    assert_eq!(
        super::askfloat::talk_tint(&app, rest),
        crate::theme::accent()
    );
    app.stop_waiting();
    let _ = std::fs::remove_dir_all(store.dir());
}

/// The tour's sheet ticks a language model only once it has answered: a
/// key alone is checked first, with one tiny call; a provider that could
/// not be reached is said as such. With a key and nothing reachable it was
/// said all set, and the tour then set up 45 calls that failed. And it
/// says no more than that: a step is its name and its buttons, with no
/// sentence on what it is for, nor that it is "All set."
#[test]
fn the_tour_sheet_ticks_only_a_model_that_answered() {
    use crate::app::state::ConnectionTest;
    use crate::app::tutorial::Need;
    let mut app = reader_app();
    app.llm_available = true;
    let prep = crate::app::tutorial::TourPrep::default();
    let says = |app: &App, words: &str| {
        shows(
            &mut sim_elem(super::tutorial::tour_prep_sheet(app, &prep)),
            words,
        )
    };
    // Where Test connection is, down the sheet: what is said of the step
    // must not move it under the pointer that pressed it.
    let test_at = |app: &App| {
        let mut sim = sim_elem(super::tutorial::tour_prep_sheet(app, &prep));
        text_at(&mut sim, |t| t == "Test connection", 0).expect("Test connection")
    };
    app.model_check.result = ConnectionTest::Untried;
    assert!(says(&app, "Before the Tour"));
    for gone in ["Key added", "All set", "The tour runs", "Search code by"] {
        assert!(!says(&app, gone), "{gone:?}");
    }
    assert!(says(&app, "Test connection"));
    // Not ticked, so the step to do — and Start waits for it.
    assert_eq!(prep.current(&app), Some(Need::Model));
    assert!(!prep.ready(&app));
    let untried = test_at(&app);
    // Being asked: said beside its name, the button where it was.
    app.model_check.result = ConnectionTest::Testing(1);
    assert!(says(&app, "Checking…"));
    assert_eq!(test_at(&app), untried, "the check moved its own button");
    app.model_check.result =
        ConnectionTest::Failed(crate::app::state::TestFailure::Said("Couldn't reach 127.0.0.1:9 (nothing answered at that address). Check the base URL and your network.".into()));
    assert!(says(&app, "Couldn't reach 127.0.0.1:9"));
    assert_eq!(prep.current(&app), Some(Need::Model));
    // Said as a failure, in its colour: it stood in the grey of the help.
    assert!(super::tutorial::step_failed(&app, &prep, Need::Model));
    app.model_check.result = ConnectionTest::Answered("m".into());
    assert!(!says(&app, "Test connection"));
    assert!(!says(&app, "All set"));
    assert!(!super::tutorial::step_failed(&app, &prep, Need::Model));
    assert_ne!(prep.current(&app), Some(Need::Model));
    // Settings, opened from the sheet's next step, tests its own form: the
    // sheet's check stands. It went back to asking for one.
    let _ = app.update(Message::Tutorial(crate::TutorialMsg::SetUp(
        crate::SettingsPage::Embeddings,
    )));
    assert_ne!(prep.current(&app), Some(Need::Model));
    let _ = app.update(Message::Settings(crate::SettingsMsg::TestConnection));
    assert_ne!(prep.current(&app), Some(Need::Model));
    assert!(!says(&app, "Test connection"));

    // Find by meaning: the reader's to leave out, said so while it is still
    // to choose, and that it was once it is.
    assert!(says(&app, "Optional") && says(&app, "Skip"));
    let skipped = crate::app::tutorial::TourPrep {
        skip_embeddings: true,
        ..Default::default()
    };
    let mut sim = sim_elem(super::tutorial::tour_prep_sheet(&app, &skipped));
    assert!(shows(&mut sim, "Skipped"));
    assert!(!shows(&mut sim, "Optional") && !shows(&mut sim, "without results"));
    drop(sim);
    app.embed_available = true;
    assert!(!says(&app, "Optional") && !says(&app, "Skipped"));
    // Tea Shop: what it is, beside its name.
    assert!(says(&app, "Sample project"));
}

/// What the tour still waits for is said by its steps, the next one lit —
/// not again in a line beside its Start button. A Tea Shop that could not
/// be written says why on its step, with Try again there, which writes it
/// anew.
#[test]
fn the_tour_sheet_says_what_it_waits_for_on_its_steps() {
    use crate::app::state::ConnectionTest;
    let mut app = reader_app();
    let prep = crate::app::tutorial::TourPrep::default();
    let says = |app: &App, words: &str| {
        shows(
            &mut sim_elem(super::tutorial::tour_prep_sheet(app, &prep)),
            words,
        )
    };
    app.llm_available = false;
    assert!(says(&app, "Add an API key…"));
    assert!(!says(&app, "The tour needs"));
    app.llm_available = true;
    app.model_check.result = ConnectionTest::Untried;
    assert!(says(&app, "Test connection"));
    assert!(!says(&app, "The tour starts once"));
    app.model_check.result = ConnectionTest::Answered("m".into());
    assert!(!prep.ready(&app), "Tea Shop is not ready in a reader's app");
    assert!(says(&app, "Getting ready…"));
    assert!(!says(&app, "The tour starts once"));
    // Tea Shop could not be written: said on its step, with Try again.
    let prep = crate::app::tutorial::TourPrep {
        sample: Some(Err("disk full".into())),
        ..Default::default()
    };
    let mut sim = sim_elem(super::tutorial::tour_prep_sheet(&app, &prep));
    assert!(shows(&mut sim, "disk full"));
    assert!(!shows(&mut sim, "could not be set up"));
    drop(sim);
    assert!(matches!(
        click(
            sim_elem(super::tutorial::tour_prep_sheet(&app, &prep)),
            "Try again"
        )
        .as_slice(),
        [Message::Tutorial(crate::TutorialMsg::RetrySample)]
    ));
    app.tour_prep = Some(prep);
    let _ = app.update(Message::Tutorial(crate::TutorialMsg::RetrySample));
    assert!(
        app.tour_prep.as_ref().is_some_and(|p| p.sample.is_none()),
        "written anew: getting ready again"
    );
}

/// While jump mode's codes are up, what to do with them is said whole on
/// the status line, a failure standing there or not — after the failure's
/// words it was cut to "Type the code on a…" — and the failure's controls
/// stay, to be pressed by their codes, after what failed: without it,
/// "Try again  Settings ×" stood with nothing said of what they were
/// about.
#[test]
fn the_jump_hint_is_said_whole_beside_a_failure() {
    let mut app = reader_app();
    app.say_failure(
        "Couldn't explain lib.rs: couldn't reach the AI provider (nothing answered at that address) — check the base URL in Settings".into(),
        Some(Message::Explain(crate::ExplainMsg::Refresh)),
        crate::app::state::FailureOf::Explain,
    );
    let hint = "Type the code shown on a control to click it. Press Esc to stop.";
    app.jump = Some(String::new());
    app.status = hint.into();
    // The bar in the app's own faces, 1140 wide: with the panel's toggle at
    // its right end, the hint, the controls and what failed need that much
    // (narrower, what failed is cut, whole where the pointer rests). In
    // whatever face the suite had loaded so far, the bar measured its
    // words one way run alone and another run with the rest.
    crate::fonts::load();
    let mut sim = iced_test::Simulator::with_size(
        Default::default(),
        Size::new(1140.0, 768.0),
        super::statusbar::statusbar(&app),
    );
    assert!(
        text_at(&mut sim, |t| t == hint, 0).is_some(),
        "the hint, whole"
    );
    let again = text_at(&mut sim, |t| t == "Try again", 0).expect("Try again");
    let failed = text_at(&mut sim, |t| t == "Couldn't explain lib.rs", 0)
        .expect("what failed, before its controls");
    assert!(failed.x < again.x);
    assert!(!shows(&mut sim, "couldn't reach the AI provider"));
    drop(sim);
    // Out of jump mode, the failure is said again.
    app.jump = None;
    app.status = String::new();
    let mut sim = sim_elem(super::statusbar::statusbar(&app));
    assert!(shows(&mut sim, "Couldn't explain"));
}

/// A failure on the status line keeps its Try again, Settings and × where
/// they are while the pointer is on the line, whatever else is said or
/// stops being said: shortened to make room for the next message, they
/// moved under the pointer and a click meant for Settings landed on words.
/// Away from it, the failure gives room to what is said beside it and takes
/// it back after — kept empty for what might be said, its reason was cut
/// beside nothing.
#[test]
fn a_failures_controls_stay_put_on_the_status_line() {
    let mut app = reader_app();
    let failed = "Couldn't explain lib.rs: couldn't reach the AI provider (nothing answered at that address) — check the base URL in Settings";
    app.say_failure(
        failed.into(),
        Some(Message::Explain(crate::ExplainMsg::Refresh)),
        crate::app::state::FailureOf::Explain,
    );
    let at = |app: &App, words: &str| {
        let mut sim = sim_elem(super::statusbar::statusbar(app));
        text_at(&mut sim, |t| t == words, 0).map(|r| r.x)
    };
    let hover = |app: &mut App, over: bool| {
        let _ = app.update(Message::Window(WindowMsg::StatusHover(over)));
    };
    // The pointer came with nothing said beside the failure, and with
    // something.
    for first in [failed, "Copied 2 lines"] {
        app.status = first.into();
        hover(&mut app, true);
        let before = (at(&app, "Try again"), at(&app, "Settings"));
        assert!(before.0.is_some() && before.1.is_some(), "{before:?}");
        for said in ["Copied 2 lines", "Code statistics ready", ""] {
            app.status = said.into();
            assert_eq!(
                (at(&app, "Try again"), at(&app, "Settings")),
                before,
                "moved for {said:?} under the pointer, which came to {first:?}"
            );
        }
        // Another failure in its place, the pointer still there: laid out
        // as the one it replaced was.
        app.status = first.into();
        app.say_failure(
            failed.into(),
            Some(Message::Explain(crate::ExplainMsg::Refresh)),
            crate::app::state::FailureOf::Explain,
        );
        app.status = "Code statistics ready".into();
        assert_eq!(
            (at(&app, "Try again"), at(&app, "Settings")),
            before,
            "the next failure moved under the pointer"
        );
        hover(&mut app, false);
    }
    // Away from it: all the room is the failure's while nothing else is
    // said, and half of it, about, is given to what is.
    app.status = String::new();
    let alone = at(&app, "Try again").expect("Try again");
    app.status = "Copied 2 lines".into();
    let beside = at(&app, "Try again").expect("Try again");
    assert!(beside < alone, "no room given: {beside} {alone}");
    let mut sim = sim_elem(super::statusbar::statusbar(&app));
    assert!(text_at(&mut sim, |t| t == "Copied 2 lines", 0).is_some());
    drop(sim);
    app.status = String::new();
    assert_eq!(
        at(&app, "Try again"),
        Some(alone),
        "the room not taken back"
    );
    // A failure raised under the pointer holds still from the first.
    app.forget_failure_of(crate::app::state::FailureOf::Explain);
    hover(&mut app, true);
    app.say_failure(
        failed.into(),
        Some(Message::Explain(crate::ExplainMsg::Refresh)),
        crate::app::state::FailureOf::Explain,
    );
    let first = at(&app, "Try again");
    app.status = "Copied 2 lines".into();
    assert_eq!(at(&app, "Try again"), first, "moved under the pointer");
    hover(&mut app, false);
    assert_eq!(app.failure_notice.as_ref().and_then(|f| f.held), None);
}

/// A failure with nothing said beside it is said whole where the window has
/// the room, at the widths a window is used at: the room kept for what
/// might be said next cut it to what failed, beside nothing. (From 1320:
/// the panel's toggle at the bar's right end, and the corner it leaves
/// empty under the tool strip, take the room this one had at 1280.)
#[test]
fn a_failure_alone_is_said_whole() {
    let mut app = reader_app();
    let failed = "Couldn't explain lib.rs: couldn't reach the AI provider (nothing answered at that address) — check the base URL in Settings";
    app.say_failure(
        failed.into(),
        Some(Message::Explain(crate::ExplainMsg::Refresh)),
        crate::app::state::FailureOf::Explain,
    );
    for width in [1320.0, 1440.0] {
        let mut sim = sim_sized(&app, Size::new(width, 800.0));
        assert!(
            text_at(&mut sim, |t| t == failed, 0).is_some(),
            "cut at {width}"
        );
        assert!(text_at(&mut sim, |t| t == "Try again", 0).is_some());
        assert!(text_at(&mut sim, |t| t == "Settings", 0).is_some());
    }
}

/// What is under way now is said whole beside an older failure, at the
/// widths a window is used at: the failure gave it about 120 px, and
/// "Working out what discounts does…" was "Working out wh…". The failure
/// keeps what failed, its reason whole where the pointer rests.
#[test]
fn what_is_under_way_is_said_whole_beside_an_older_failure() {
    let mut app = reader_app();
    app.say_failure(
        "Couldn't explain lib.rs: couldn't reach the AI provider (nothing answered at that address) — check the base URL in Settings".into(),
        Some(Message::Explain(crate::ExplainMsg::Refresh)),
        crate::app::state::FailureOf::Explain,
    );
    let now = "Working out what discounts does…";
    app.status = now.into();
    for width in [1100.0, 1440.0] {
        let mut sim = sim_sized(&app, Size::new(width, 800.0));
        assert!(
            text_at(&mut sim, |t| t == now, 0).is_some(),
            "cut at {width}"
        );
        assert!(
            text_at(&mut sim, |t| t.starts_with("Couldn't explain lib.rs"), 0).is_some(),
            "what failed is gone at {width}"
        );
        assert!(text_at(&mut sim, |t| t == "Try again", 0).is_some());
    }
    // Said in Chinese, with the full-width colon: what failed is told from
    // its reason by that, and the room kept for what is said now is kept
    // (the whole failure counted as what failed, and took it again).
    let mut app = reader_app();
    app.say_failure(
        "无法解释 lib.rs：无法连接到 AI 服务商（该地址无人应答）— 请在设置中检查基础 URL，或者检查网络连接是否正常".into(),
        Some(Message::Explain(crate::ExplainMsg::Refresh)),
        crate::app::state::FailureOf::Explain,
    );
    let now = "正在弄清 discounts 的作用…";
    app.status = now.into();
    let mut sim = sim_sized(&app, Size::new(1100.0, 800.0));
    assert!(
        text_at(&mut sim, |t| t == now, 0).is_some(),
        "cut in Chinese"
    );
    assert!(text_at(&mut sim, |t| t.starts_with("无法解释 lib.rs"), 0).is_some());
}

/// What failed is said whole before the offer to set servers up is: the
/// offer gives way to its mark and count (whole where the pointer rests),
/// where a plugin's failure beside it was cut to "Oldest TO…". What is said
/// next keeps its room all the same.
#[test]
fn what_failed_is_said_whole_before_the_setup_offer() {
    let mut app = reader_app();
    app.proj.setup_missing = vec![
        crate::app::setup::SetupServer {
            language: "rust".into(),
            name: "rust-analyzer".into(),
            fetch: crate::app::setup::Fetch::Download,
            builds: false,
        },
        crate::app::setup::SetupServer {
            language: "python".into(),
            name: "pyright".into(),
            fetch: crate::app::setup::Fetch::Install("npm".into()),
            builds: false,
        },
    ];
    let failed = "Oldest TODO did not finish: it crashed: index out of bounds: the len is 4 but the index is 4 (at src/lib.rs:46:36)";
    app.say_failure(failed.into(), None, crate::app::state::FailureOf::PluginRun);
    // The right side says something too: the language's server declined.
    app.proj.link.lsp.insert(
        "rust".into(),
        crate::app::model::LspSlot::Declined("server download declined".into()),
    );
    for width in [1000.0, 1100.0, 1280.0, 1440.0] {
        let mut sim = sim_sized(&app, Size::new(width, 800.0));
        assert!(
            text_at(&mut sim, |t| t.starts_with("Oldest TODO did not finish"), 0).is_some(),
            "what failed is cut at {width}"
        );
        assert!(text_at(&mut sim, |t| t == "Settings", 0).is_some());
        // The offer is still there, short or whole.
        assert!(
            text_at(
                &mut sim,
                |t| t == "2" || t == "Set up 2 language servers",
                0
            )
            .is_some(),
            "the offer is gone at {width}"
        );
        // Nothing is said beside it: why it failed is said before the
        // offer is — "List TODOs did not finish: the plu…" stood beside
        // "Set up 2 language servers" said whole.
        let whole = text_at(&mut sim, |t| t == failed, 0).is_some();
        let offer_whole = text_at(&mut sim, |t| t == "Set up 2 language servers", 0).is_some();
        assert!(
            whole || !offer_whole,
            "why it failed is cut beside the offer said whole at {width}"
        );
    }
    // With nothing said beside it, it is said whole where there is the room:
    // kept empty for what might be said, it was "Oldest TODO did not
    // finish: it crashed: inde…" beside nothing. (From 1380: the bar's
    // right end has the panel's toggle, and at 1280 this failure, the
    // offer and a server's refusal at the right no longer all fit.)
    for width in [1380.0, 1440.0] {
        let mut sim = sim_sized(&app, Size::new(width, 800.0));
        assert!(
            text_at(&mut sim, |t| t == failed, 0).is_some(),
            "cut beside nothing at {width}"
        );
    }
    // With room for both, the offer is said whole.
    {
        let mut sim = sim_sized(&app, Size::new(2400.0, 800.0));
        assert!(text_at(&mut sim, |t| t == "Set up 2 language servers", 0).is_some());
        assert!(text_at(&mut sim, |t| t == failed, 0).is_some());
    }

    // What was just said, too, before the offer: it was cut to "TODO count
    // is installed: its commands are in the comma…" beside the offer said
    // whole.
    app.forget_failure_of(crate::app::state::FailureOf::PluginRun);
    let said = "TODO count is installed: its commands are in the command palette, its graphs in Project Graphs";
    app.status = said.into();
    for width in [1000.0, 1100.0, 1280.0, 1440.0] {
        let mut sim = sim_sized(&app, Size::new(width, 800.0));
        let whole = text_at(&mut sim, |t| t == said, 0).is_some();
        let offer_whole = text_at(&mut sim, |t| t == "Set up 2 language servers", 0).is_some();
        assert!(
            whole || !offer_whole,
            "what was said is cut beside the offer said whole at {width}"
        );
        assert!(
            text_at(&mut sim, |t| t.starts_with("TODO count is installed"), 0).is_some(),
            "what was said is gone at {width}"
        );
    }
    {
        let mut sim = sim_sized(&app, Size::new(2400.0, 800.0));
        assert!(text_at(&mut sim, |t| t == "Set up 2 language servers", 0).is_some());
        assert!(text_at(&mut sim, |t| t == said, 0).is_some());
    }
    // What an install says is said whole at 1280, beside the offer and the
    // server declined on the right: in more words, it was cut there.
    let installed = "TODO count is installed, in the command palette and Project Graphs";
    app.status = installed.into();
    for width in [1280.0, 1440.0] {
        let mut sim = sim_sized(&app, Size::new(width, 800.0));
        assert!(
            text_at(&mut sim, |t| t == installed, 0).is_some(),
            "what an install says is cut at {width}"
        );
    }
    // A short word beside it leaves the offer whole.
    app.status = "Copied".into();
    let mut sim = sim_sized(&app, Size::new(1280.0, 800.0));
    assert!(text_at(&mut sim, |t| t == "Set up 2 language servers", 0).is_some());
}

/// An Ask answer's failure, raised with Ask put away, is said in the
/// conversation once Ask is open — and not on the status bar in grey as
/// well, for as long as the status line kept its words.
#[test]
fn an_ask_failure_is_not_said_in_grey_once_ask_is_open() {
    let mut app = reader_app();
    app.say_failure(
        "Couldn't answer: boom".into(),
        Some(Message::Ask(AskMsg::AskAgain(0))),
        crate::app::state::FailureOf::Ask,
    );
    let shown = |app: &App| {
        let mut sim = sim_elem(super::statusbar::statusbar(app));
        text_at(&mut sim, |t| t.starts_with("Couldn't answer"), 0).is_some()
    };
    assert!(shown(&app), "not said with Ask put away");
    app.ask_view = crate::AskView::Compact;
    assert!(!shown(&app), "said again on the status bar");
}

/// A failure standing on the status line is said in the language spoken
/// now: after Display language changed it stood on in English beside
/// "Réessayer" and "Réglages".
#[test]
fn a_standing_failure_is_said_in_the_language_now_spoken() {
    use crate::i18n::{Lang, with_lang};
    let mut app = reader_app();
    app.say_failure_again(
        || {
            crate::tr!(
                "Walkthrough failed: {error}",
                error = crate::app::tasks::ai_reason("Connection refused (os error 111)")
            )
        },
        None,
        crate::app::state::FailureOf::Walkthrough,
    );
    let said = |app: &App| {
        let mut sim = sim_elem(super::statusbar::statusbar(app));
        text_at(&mut sim, |t| t.starts_with("Walkthrough failed"), 0).is_some()
    };
    assert!(said(&app));
    with_lang(Lang::Fr, || {
        assert!(!said(&app), "still in English");
        let mut sim = sim_elem(super::statusbar::statusbar(&app));
        assert!(
            text_at(&mut sim, |t| t.starts_with("Échec de la visite"), 0).is_some(),
            "not said in French"
        );
    });
}

/// A command running keeps its chip, and its Stop, beside a failure that
/// stands with a long reason: laid out after the failure, with the room it
/// left, the chip was gone and nothing said a command ran.
#[test]
fn a_running_commands_chip_stands_beside_a_long_failure() {
    let mut app = reader_app();
    app.say_failure_again(
        || {
            format!(
                "Walkthrough failed: {}",
                "the server at the address it was given refused the connection, again and again, "
                    .repeat(4)
            )
        },
        None,
        crate::app::state::FailureOf::Walkthrough,
    );
    app.plugins.running = Some("Word count: Count words".into());
    app.plugins.stop = Some(Arc::new(std::sync::atomic::AtomicBool::new(false)));
    let mut sim = sim_elem(super::statusbar::statusbar(&app));
    assert!(
        text_at(
            &mut sim,
            |t| t.starts_with("Running Word count: Count words"),
            0
        )
        .is_some(),
        "the run's chip is laid out"
    );
    assert!(
        text_at(&mut sim, |t| t.starts_with("Walkthrough failed"), 0).is_some(),
        "and the failure beside it"
    );
}

/// What voice could not do is said in the reader's language: on the card,
/// on the pill, and under a model in Settings.
#[test]
fn voice_failures_are_said_in_the_readers_language() {
    use crate::app::voice::{Heard, HeardOutcome};
    use crate::i18n::{Lang, with_lang};
    let mut app = reader_app();
    app.voice.hear(Heard {
        text: String::new(),
        outcome: HeardOutcome::Failed("the microphone did not open in time".into()),
    });
    let dir = crate::app::tests::test_dir("ui-voice-failures");
    let _ = std::fs::remove_dir_all(&dir);
    app.voice.store = Some(clew_voice::models::Store::new(dir));
    app.voice.download_errors.insert(
        "base.en",
        "the download does not match the published ggml-base.en.bin (13 bytes, not 147951465), \
         so it was discarded"
            .into(),
    );
    with_lang(Lang::Fr, || {
        app.ask_view = crate::AskView::Compact;
        assert!(
            shows(&mut sim_of(&app), "le micro ne s’est pas ouvert à temps"),
            "on the card"
        );
        app.ask_view = crate::AskView::Hidden;
        assert!(
            shows(&mut sim_of(&app), "le micro ne s’est pas ouvert à temps"),
            "on the pill"
        );
        assert!(
            shows(
                &mut sim_elem(super::voice_section(&app)),
                "le téléchargement ne correspond pas au ggml-base.en.bin publié"
            ),
            "under the model"
        );
    });
}

/// An output Clew is speaking on: playing, half loud.
struct Playing;

impl crate::app::speech::Playing for Playing {
    fn play(&self, _: &[f32], _: u32) {}
    fn rate(&self) -> u32 {
        48_000
    }
    fn queued_seconds(&self) -> f32 {
        1.0
    }
    fn played(&self) -> u64 {
        0
    }
    fn take_rest(&self) -> (Vec<f32>, u32) {
        (Vec::new(), 1)
    }
    fn idle(&self) -> bool {
        false
    }
    fn level(&self) -> f32 {
        0.5
    }
    fn error(&self) -> Option<String> {
        None
    }
    fn pause(&self) {}
    fn resume(&self) {}
}

/// Clew speaking shows as listening does: on the pill, even with Ask put
/// away, and in the card's composer — the speaker and how loud — and the
/// microphone on the strip lit, to stop it.
#[test]
fn speaking_shows_with_a_stop() {
    let mut app = reader_app();
    app.ask_view = crate::AskView::Hidden;
    app.voice.speech.speak_for_test(Box::new(Playing), 0.5);
    {
        let mut sim = sim_of(&app);
        let speaking =
            text_at(&mut sim, |t| t == "Speaking", 0).expect("the pill says Clew speaks");
        let (right, bottom) = ask_corner_edges();
        assert!(
            speaking.x > right - 300.0 && speaking.y > bottom - 60.0,
            "in the corner: {speaking:?}"
        );
    }
    // The pill opens the conversation, as it does at rest: the answer being
    // read is in it.
    assert!(
        click(sim_of(&app), "Speaking")
            .iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::Open))),
        "the conversation is out of reach while Clew speaks"
    );
    // Its button on the pill, lit, stops it — and no key is named beside
    // it, which said the same thing twice.
    assert!(!shows(&mut sim_of(&app), "Esc"));
    let sent = click_right_of(
        || sim_of(&app),
        "Speaking",
        |m| matches!(m, Message::Voice(crate::VoiceMsg::StopSpeaking)),
    );
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Voice(crate::VoiceMsg::StopSpeaking))),
        "{sent:?}"
    );
    // On the card, in the composer: the button lit to stop it, the field
    // left to type in, Esc left to the pill.
    app.ask_view = crate::AskView::Compact;
    assert!(!shows(&mut sim_of(&app), "Esc"));
    // What was heard stays under the card's header as Clew reads the
    // answer: the answer under it does not jump as Clew begins and ends.
    app.voice.heard = Some(crate::app::voice::Heard {
        text: "what does total do".into(),
        outcome: crate::app::voice::HeardOutcome::Asked,
    });
    assert!(shows(&mut sim_of(&app), "“what does total do”"));
    let lit = super::askfloat::voice_lit(&app, super::ROUND_BUTTON, 15.0).expect("lit");
    let mut sim = sim_elem(lit);
    sim.point_at(Point::new(
        super::ROUND_BUTTON / 2.0,
        super::ROUND_BUTTON / 2.0,
    ));
    let _ = sim.simulate(iced_test::simulator::click());
    assert!(
        sent_by(sim)
            .iter()
            .any(|m| matches!(m, Message::Voice(crate::VoiceMsg::StopSpeaking)))
    );
}

/// What voice is doing shows in Ask's corner, never in the field at the
/// top: on the pill while the card is hidden — even put away — and on the
/// card while it is open; with a way to stop, and for a command that asks
/// first, a way to say yes. A command it ran is said on the pill for a
/// moment.
#[test]
fn voice_shows_what_it_is_doing() {
    use crate::app::voice::{Heard, HeardOutcome, VoicePhase};
    let mut app = reader_app();
    app.ask_view = crate::AskView::Hidden;
    app.voice.phase = VoicePhase::Listening {
        since: std::time::Instant::now(),
        level: 0.5,
    };
    {
        assert!(
            click(sim_of(&app), "Listening")
                .iter()
                .any(|m| matches!(m, Message::Ask(AskMsg::Open))),
            "the pill opens the conversation while it listens"
        );
        let mut sim = sim_of(&app);
        let listening = text_at(&mut sim, |t| t == "Listening", 0)
            .expect("the pill says it listens, even put away");
        let (right, bottom) = ask_corner_edges();
        assert!(
            listening.x > right - 300.0 && listening.y > bottom - 60.0,
            "in the corner, not the field at the top: {listening:?}"
        );
    }
    // The pill's microphone, lit while it listens, stops it — and the
    // strip has none of its own: Ask's card has it.
    app.voice.mic_on = true;
    assert!(
        !super::STRIP_FOOT
            .iter()
            .any(|t| super::strip_tool(&app, *t).0 == crate::glyph::Glyph::Mic)
    );
    let (right, bottom) = ask_corner_edges();
    // (Its tooltip opens too, under the pointer.)
    let voice: Vec<Message> = press_at(
        &app,
        Point::new(
            right - 7.0 - 1.0 - super::askfloat::PILL_BUTTON / 2.0,
            bottom - super::askfloat::PILL_H / 2.0,
        ),
    )
    .into_iter()
    .filter(|m| matches!(m, Message::Voice(_)))
    .collect();
    assert!(matches!(
        voice.as_slice(),
        [Message::Voice(crate::VoiceMsg::Toggle)]
    ));
    // On the card, the field says it listens — and can still be typed in;
    // the microphone, lit, turns it off. What is said is worked out out of
    // sight: nothing says so, and there is no switch to keep it listening.
    app.voice.mic_on = true;
    app.ask_view = crate::AskView::Compact;
    {
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, "Keep listening"));
        assert!(!shows(&mut sim, "Transcribing"));
    }
    let lit = super::askfloat::voice_lit(&app, super::ROUND_BUTTON, 15.0).expect("lit while on");
    let mut sim = sim_elem(lit);
    sim.point_at(Point::new(
        super::ROUND_BUTTON / 2.0,
        super::ROUND_BUTTON / 2.0,
    ));
    let _ = sim.simulate(iced_test::simulator::click());
    assert!(
        sent_by(sim)
            .iter()
            .any(|m| matches!(m, Message::Voice(crate::VoiceMsg::Toggle))),
        "it turns the microphone off"
    );
    // A command that asks first, while it listens on for the yes.
    app.voice.confirm = Some(crate::app::voice::Waiting::Command("Explain All".into()));
    assert!(shows(&mut sim_of(&app), "Run “Explain All”?"));
    assert!(matches!(
        click(sim_of(&app), "Run").as_slice(),
        [Message::Voice(crate::VoiceMsg::Confirm)]
    ));
    // On the card: what was last heard, and what came of it — as it
    // listens on.
    app.voice.confirm = None;
    app.voice.hear(Heard {
        text: "open the call graph".into(),
        outcome: HeardOutcome::Ran("Call Graph".into()),
    });
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "“open the call graph”"));
        assert!(shows(&mut sim, "→ Call Graph"));
    }
    // Put away, the pill says it for a moment, then that it listens.
    app.ask_view = crate::AskView::Hidden;
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "“open the call graph”"));
        assert!(shows(&mut sim, "Call Graph"));
    }
    app.voice.heard_at = Some(std::time::Instant::now() - crate::app::voice::HEARD_SHOWN);
    {
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, "“open the call graph”"));
        assert!(shows(&mut sim, "Listening"), "listening, as before");
    }
    // Nothing more to say: the pill is gone, nothing of it over the code.
    app.voice.mic_on = false;
    app.voice.phase = VoicePhase::Idle;
    assert!(!super::askfloat::pill_shown(&app));
    assert!(!shows(&mut sim_of(&app), "Listening"));
}

/// The settings' Voice section: every model with its size, downloaded
/// only on the user's word; one downloading shows how far it got; one
/// downloaded can be removed; a multilingual one asks the language.
#[test]
fn the_voice_settings_offer_each_model_and_its_size() {
    let mut app = reader_app();
    let dir = crate::app::tests::test_dir("ui-voice-settings");
    let _ = std::fs::remove_dir_all(&dir);
    let store = clew_voice::models::Store::new(dir);
    app.voice.store = Some(store.clone());
    app.voice.prefs = crate::app::voice::VoicePrefs::default();
    {
        let mut sim = sim_elem(super::voice_section(&app));
        for model in clew_voice::models::MODELS {
            assert!(shows(&mut sim, model.name), "{}", model.name);
        }
        // No captions around the groups: not the voice key, nor where the
        // models are kept.
        assert!(!shows(&mut sim, "Speech stays on this computer"));
        assert!(!shows(&mut sim, "Models are stored in"));
        assert!(
            shows(&mut sim, "Language"),
            "Echo's Small hears any language"
        );
        assert!(
            shows(&mut sim, "Download (190 MB)"),
            "its size, before anything"
        );
        // The one chosen, not here yet, says what being chosen does.
        assert!(shows(
            &mut sim,
            "Voice uses this model once it is downloaded."
        ));
    }
    app.voice.prefs.model = "base.en".into();
    assert!(
        !shows(&mut sim_elem(super::voice_section(&app)), "Language"),
        "base.en hears English only"
    );
    assert!(matches!(
        click(sim_elem(super::voice_section(&app)), "Download (148 MB)").as_slice(),
        [Message::Voice(crate::VoiceMsg::Download("base.en"))]
    ));
    assert!(matches!(
        click(sim_elem(super::voice_section(&app)), "Large Turbo").as_slice(),
        [Message::Voice(crate::VoiceMsg::PickModel(
            "large-v3-turbo-q5_0"
        ))]
    ));
    // Downloaded: Remove. A multilingual one picked: its language.
    std::fs::create_dir_all(store.dir()).unwrap();
    std::fs::write(store.path(app.voice.prefs.model()), b"x").unwrap();
    app.voice.prefs.model = "small-q5_1".into();
    {
        let mut sim = sim_elem(super::voice_section(&app));
        assert!(shows(&mut sim, "Downloaded"));
        assert!(shows(&mut sim, "Language"));
    }
    // The one chosen here too: nothing to say about it.
    std::fs::write(store.path(app.voice.prefs.model()), b"x").unwrap();
    assert!(
        !shows(
            &mut sim_elem(super::voice_section(&app)),
            "once it is downloaded"
        ),
        "the one chosen is here"
    );
    assert!(matches!(
        click(sim_elem(super::voice_section(&app)), "Remove").as_slice(),
        [Message::Voice(crate::VoiceMsg::RemoveModel("base.en"))]
    ));
    // Just downloaded, its Remove is not yet where its Cancel was: a click
    // meant for Cancel removed what had just arrived.
    app.voice
        .downloaded_at
        .insert("small-q5_1", std::time::Instant::now());
    app.voice
        .downloaded_at
        .insert("base.en", std::time::Instant::now());
    assert!(!shows(&mut sim_elem(super::voice_section(&app)), "Remove"));
    let _ = std::fs::remove_dir_all(store.dir());
}

/// The borderless window resizes from its edges and corners on Linux and
/// Windows: a press on one starts the system's resize toward it. Inside the
/// band nothing changes — a press there reaches what is drawn. (macOS keeps
/// the system's own frame, and no grip.)
#[test]
fn the_window_resizes_from_its_edges_and_corners() {
    let app = reader_app();
    let pressed_at = |at: Point| {
        let mut sim = sim_of(&app);
        sim.point_at(at);
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
    };
    let resized = |sent: &[Message]| {
        sent.iter().find_map(|m| match m {
            Message::Window(crate::WindowMsg::ResizeDragged(edge)) => Some(format!("{edge:?}")),
            _ => None,
        })
    };
    let (w, h) = (WINDOW.width, WINDOW.height);
    for (at, edge) in [
        (Point::new(1.0, h / 2.0), "West"),
        (Point::new(w - 1.0, h / 2.0), "East"),
        (Point::new(w / 2.0, 1.0), "North"),
        (Point::new(w / 2.0, h - 1.0), "South"),
        (Point::new(1.0, 1.0), "NorthWest"),
        (Point::new(w - 1.0, 1.0), "NorthEast"),
        (Point::new(1.0, h - 1.0), "SouthWest"),
        (Point::new(w - 1.0, h - 1.0), "SouthEast"),
    ] {
        let sent = pressed_at(at);
        let expected = (!cfg!(target_os = "macos")).then(|| edge.to_string());
        assert_eq!(resized(&sent), expected, "{at:?}: {sent:?}");
    }
    for inside in [Point::new(w / 2.0, h / 2.0), Point::new(12.0, h / 2.0)] {
        assert_eq!(resized(&pressed_at(inside)), None, "{inside:?}");
    }
}

/// The sidebar's strip holds its six everyday views and nothing else; a
/// view opened by what shows it (a function's calls, a value traced, the
/// import graph, a symbol's docs) is named over it, with the way back to
/// the files.
#[test]
fn a_view_off_the_strip_is_named_over_it() {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    assert_eq!(super::sidebar::STRIP_VIEWS, 6);
    assert!(!shows(&mut sim_of(&app), "Value flow"));
    for (tab, name) in [
        (crate::SidebarTab::Flow, "Value flow"),
        (crate::SidebarTab::Imports, "Imports"),
        (crate::SidebarTab::Calls, "Call hierarchy"),
        (crate::SidebarTab::Docs, "API docs"),
        (crate::SidebarTab::Notes, "Your notes"),
    ] {
        app.sidebar = tab;
        assert!(shows(&mut sim_of(&app), name), "{name} is named");
    }
    app.sidebar = crate::SidebarTab::Marks;
    assert!(
        !shows(&mut sim_of(&app), "Marks"),
        "a view on the strip needs no title"
    );
}

/// The raised note's actions are the three the design gives it — what
/// leans on it, when it changed, and Ask — and a function's explanation in
/// blocks is the View menu's (and the palette's): checked while shown,
/// inert with no function explained, and taken back to the summary there.
#[test]
fn blocks_are_the_view_menus_not_the_notes() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    let node = crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    };
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "origin".into(),
        kind: "function".into(),
        line: 3,
        end_line: 5,
    }];
    app.proj.explain.cache.insert(
        node.clone(),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Makes the point at zero.".into(),
            prompt_hash: crate::incremental::content_hash(b"t"),
            detail: Some("**Block 1.** Builds the point.".into()),
            basis: None,
        },
    );
    app.proj.explain.view = Some(node);
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Ask"), "the note's Ask");
        assert!(!shows(&mut sim, "Blocks"), "no Blocks on the note");
    }
    // The View menu: its row, enabled.
    app.show_view_menu = true;
    let sent = click(sim_of(&app), "Explanation in blocks");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Explain(crate::ExplainMsg::ToggleBlocks))),
        "{sent:?}"
    );
    app.show_view_menu = false;
    // Toggled: the cached blocks, then the summary again.
    let _ = app.update(Message::Explain(crate::ExplainMsg::ToggleBlocks));
    assert!(app.proj.explain.showing_detail, "shown in blocks");
    assert!(
        app.palette_commands()
            .iter()
            .any(|c| c.title == "Explain: Summary"),
        "and the palette offers the way back"
    );
    let _ = app.update(Message::Explain(crate::ExplainMsg::ToggleBlocks));
    assert!(!app.proj.explain.showing_detail, "the summary again");
    // No function explained: the row is inert.
    app.proj.explain.view = None;
    app.show_view_menu = true;
    let sent = click(sim_of(&app), "Explanation in blocks");
    assert!(
        !sent.iter().any(|m| matches!(m, Message::Explain(_))),
        "{sent:?}"
    );
}

/// The margin is shown and hidden from the View menu — the bars carry no
/// toggle for it — and the menu stays up for the next switch (L21).
#[test]
fn the_view_menu_shows_and_hides_the_margin() {
    let mut app = reader_app();
    app.show_view_menu = true;
    let shown = app.show_right_panel;
    let sent = click(sim_of(&app), "Margin");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Window(WindowMsg::ToggleRightPanel))),
        "{sent:?}"
    );
    for m in sent {
        let _ = app.update(m);
    }
    assert_eq!(app.show_right_panel, !shown, "toggled");
    assert!(app.show_view_menu, "the switch put the menu away");
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, "Toggle panel"), "no toggle in the bars");
}

/// M9: the margin, asked for, is hidden while the code is split — and its
/// View menu row says so beside its tick, where it went with no word.
/// Once the split closes, its card is of the caret in the pane left: it
/// went on telling of the closed pane's ("subtotal, line 11" over line 1).
#[test]
fn the_margin_says_why_it_is_hidden_and_follows_the_pane_left() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let sym = |name: &str, line: usize| crate::outline::Symbol {
        name: name.into(),
        kind: "function".into(),
        line,
        end_line: line,
    };
    app.proj.panes[0].as_mut().unwrap().symbols = vec![sym("line_0", 1), sym("line_10", 11)];
    app.proj.panes[0].as_mut().unwrap().caret = Some((0, 0));
    app.show_view_menu = true;
    assert!(!shows(&mut sim_of(&app), "hidden while split"));
    let _ = app.update(Message::Editor(crate::EditorMsg::ToggleSplit));
    assert!(app.proj.split);
    let mut sim = sim_of(&app);
    assert!(
        shows(&mut sim, "hidden while split"),
        "the row says nothing"
    );
    let margin = text_at(&mut sim, |t| t == "Margin", 0).expect("its row");
    let why = text_at(&mut sim, |t| t == "hidden while split", 0).unwrap();
    assert!(
        (why.center_y() - margin.center_y()).abs() < 2.0,
        "on its row"
    );
    drop(sim);
    app.show_view_menu = false;
    // The right half read, its caret on line 11, and its card with it.
    app.proj.panes[1].as_mut().unwrap().caret = Some((10, 0));
    let _ = app.follow_caret(iced::Task::none());
    let named = |app: &App| match &app.proj.explain.view {
        Some(crate::explain::Node::Function { name, .. }) => name.clone(),
        other => format!("{other:?}"),
    };
    assert_eq!(named(&app), "line_10");
    // Closed from the right half, the pane read is the one kept, its card
    // with it.
    app.proj.active = 1;
    let _ = app.update(Message::Editor(crate::EditorMsg::ToggleSplit));
    assert!(!app.proj.split);
    assert_eq!(named(&app), "line_10", "the card of the pane kept");
    // Closed from the left half, the left pane is kept: the card is of
    // its caret, not of the pane closed.
    let _ = app.update(Message::Editor(crate::EditorMsg::ToggleSplit));
    app.proj.panes[1].as_mut().unwrap().caret = Some((10, 0));
    app.proj.panes[0].as_mut().unwrap().caret = Some((0, 0));
    app.proj.active = 1;
    let _ = app.follow_caret(iced::Task::none());
    assert_eq!(named(&app), "line_10");
    app.proj.active = 0;
    let _ = app.update(Message::Editor(crate::EditorMsg::ToggleSplit));
    assert!(!app.proj.split);
    assert_eq!(named(&app), "line_0", "the card of the pane closed");
    // A narrow window says why too.
    app.show_view_menu = true;
    app.window_width = 900.0;
    assert!(shows(&mut sim_of(&app), "hidden (window too narrow)"));
}

/// On Linux and Windows the window is borderless and Clew draws the design's
/// 1 px border round it, the room inside it what everything is laid out in;
/// maximized, there is no frame, and restored, it is back. macOS keeps the
/// system's frame.
#[test]
fn the_window_is_framed_as_designed_unless_maximized() {
    let mut app = reader_app();
    let size = iced::Size::new(1216.0, 910.0);
    let _ = app.on_window_resized(size);
    let frame = if cfg!(target_os = "macos") { 0.0 } else { 1.0 };
    assert_eq!(app.window_frame, frame);
    assert_eq!(app.window_width, size.width - 2.0 * frame);
    assert_eq!(app.window_height, size.height - 2.0 * frame);
    let _ = app.update(Message::Window(WindowMsg::MaximizedIs(true)));
    assert_eq!(app.window_frame, 0.0);
    assert_eq!(app.window_width, size.width);
    let _ = app.update(Message::Window(WindowMsg::MaximizedIs(false)));
    assert_eq!(app.window_frame, frame);
    assert_eq!(app.window_width, size.width - 2.0 * frame);
}

/// The design rounds the window's corners (12) on every system. On Linux
/// and Windows, where Clew draws the window whole, it rounds them where
/// they can be left clear — the window system composites the window, and
/// iced draws it on the GPU — while the window does not fill the screen;
/// macOS rounds the window itself.
#[test]
fn the_window_rounds_its_corners_where_they_can_be_left_clear() {
    let mut app = reader_app();
    let _ = app.on_window_resized(iced::Size::new(1216.0, 912.0));
    let round = if cfg!(target_os = "macos") { 0.0 } else { 12.0 };
    let _ = app.update(Message::Window(WindowMsg::Composited(true)));
    assert_eq!(app.window_radius, round);
    // Filling the screen, square and unframed.
    let _ = app.update(Message::Window(WindowMsg::MaximizedIs(true)));
    assert_eq!(app.window_radius, 0.0);
    let _ = app.update(Message::Window(WindowMsg::MaximizedIs(false)));
    assert_eq!(app.window_radius, round);
    let _ = app.update(Message::Window(WindowMsg::ModeIs(window::Mode::Fullscreen)));
    assert_eq!((app.window_radius, app.window_frame), (0.0, 0.0));
    let _ = app.update(Message::Window(WindowMsg::ModeIs(window::Mode::Windowed)));
    assert_eq!(app.window_radius, round);
    // Drawn in software, whose surface has no alpha: square.
    let _ = app.update(Message::Window(WindowMsg::SoftwareRenderer(true)));
    assert_eq!(app.window_radius, 0.0);
    let _ = app.update(Message::Window(WindowMsg::SoftwareRenderer(false)));
    assert_eq!(app.window_radius, round);
    // Not composited (X with no compositing manager, Windows presenting
    // to the window directly): square.
    let _ = app.update(Message::Window(WindowMsg::Composited(false)));
    assert_eq!(app.window_radius, 0.0);
}

/// A diff's added lines and hunk headers are tinted across the pane, not
/// only as far as its longest line: a diff of short lines showed a strip of
/// green a third of the way across and nothing after it.
#[test]
fn a_diff_tints_its_rows_across_the_pane() {
    use crate::git::{DiffKind, DiffLine};
    use iced::advanced::renderer::Headless as _;
    let size = iced::Size::new(800.0, 200.0);
    let mut app = reader_app();
    let line = |kind, text: &str| DiffLine {
        kind,
        text: text.into(),
    };
    let diff = crate::DiffState::new(
        PathBuf::from("/p/src/main.py"),
        "src/main.py".into(),
        vec![
            line(DiffKind::Hunk, "@@ -4,1 +4,2 @@"),
            line(DiffKind::Context, " main()"),
            line(DiffKind::Add, "+# local change"),
        ],
    );
    app.proj.diff = Some(diff);
    let d = app.proj.diff.as_ref().unwrap();
    let mut renderer = renderer();
    let mut ui = UserInterface::build(
        super::panes::diff_view(&app, 0, d),
        size,
        Cache::default(),
        &mut renderer,
    );
    let _ = ui.update(
        &[Event::Window(window::Event::RedrawRequested(
            std::time::Instant::now(),
        ))],
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut clipboard::Null,
        &mut Vec::new(),
    );
    ui.draw(
        &mut renderer,
        &crate::theme::app_theme(),
        &iced::advanced::renderer::Style {
            text_color: iced::Color::BLACK,
        },
        mouse::Cursor::Unavailable,
    );
    let rgba = renderer.screenshot(
        iced::Size::new(size.width as u32, size.height as u32),
        1.0,
        iced::Color::TRANSPARENT,
    );
    // Far right of the pane, below its header: the tinted rows are there,
    // and the context line between them is not.
    let x = size.width as u32 - 20;
    let tinted = (40..size.height as u32)
        .filter(|&y| rgba[((y * size.width as u32 + x) * 4 + 3) as usize] > 0)
        .count();
    assert!(tinted >= 20, "{tinted} tinted pixels at x = {x}");
    assert!(tinted < 120, "the whole column is tinted: {tinted}");
}

/// Ask's bubble is as large as the strip's other glyphs, and stands where
/// they do: drawn at three quarters to keep its corner clear of the spark,
/// it read a size under the gear below it. Its ink, the spark's included,
/// fills the box Layout's does.
#[test]
fn asks_glyph_is_as_large_as_the_strips_others() {
    use crate::glyph::{self, Glyph};
    use iced::advanced::renderer::Headless as _;
    const SIDE: u32 = 96;
    // The box a glyph's ink fills, drawn `SIDE` across: left, top, right,
    // bottom.
    let ink = |glyph: Glyph| -> (u32, u32, u32, u32) {
        let size = Size::new(SIDE as f32, SIDE as f32);
        let drawn: Element<'_, Message> = glyph::icon(glyph, iced::Color::WHITE, SIDE as f32);
        let mut renderer = renderer();
        let mut ui = UserInterface::build(drawn, size, Cache::default(), &mut renderer);
        let _ = ui.update(
            &[Event::Window(window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))],
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
        ui.draw(
            &mut renderer,
            &crate::theme::app_theme(),
            &iced::advanced::renderer::Style {
                text_color: iced::Color::BLACK,
            },
            mouse::Cursor::Unavailable,
        );
        let rgba = renderer.screenshot(Size::new(SIDE, SIDE), 1.0, iced::Color::TRANSPARENT);
        let lit = |x: u32, y: u32| rgba[((y * SIDE + x) * 4 + 3) as usize] > 128;
        let across: Vec<u32> = (0..SIDE)
            .filter(|&x| (0..SIDE).any(|y| lit(x, y)))
            .collect();
        let down: Vec<u32> = (0..SIDE)
            .filter(|&y| (0..SIDE).any(|x| lit(x, y)))
            .collect();
        assert!(!across.is_empty(), "{glyph:?} is not drawn");
        (
            across[0],
            down[0],
            *across.last().unwrap(),
            *down.last().unwrap(),
        )
    };
    let near = |a: u32, b: u32| a.abs_diff(b) <= 2;
    let ask = ink(Glyph::AskAi);
    let layout = ink(Glyph::Layout);
    assert!(
        near(ask.0, layout.0)
            && near(ask.1, layout.1)
            && near(ask.2, layout.2)
            && near(ask.3, layout.3),
        "Ask's ink {ask:?}, Layout's {layout:?}"
    );
}

/// A list many times its room keeps a scroller long enough to see and to
/// take hold of, one that still ends where its bar does when the list is
/// at its end (the patched `iced_widget`, `vendor/README.md`): at its share
/// of the bar, the scroller of a large project's Glossary — 168 of its
/// rooms long — was a dot 4 px tall. A list a few rooms long keeps a
/// scroller its share of the bar long.
#[test]
fn a_long_lists_scroller_keeps_a_length() {
    use iced::advanced::renderer::Headless as _;
    use iced::advanced::widget::operation::scrollable::{AbsoluteOffset, scroll_to};
    const ROOM: f32 = 200.0;
    let size = Size::new(60.0, ROOM);
    // The scroller of a list holding `holds`, gone `gone` down it: where
    // down its bar it starts, and how long it is.
    let scroller = |holds: f32, gone: f32| -> (f32, f32) {
        let id = Id::new("a-long-list");
        let list: Element<'_, Message> = scrollable(space().width(20).height(holds))
            .id(id.clone())
            .direction(super::thin_scroll())
            .style(|theme: &iced::Theme, status| {
                let mut style = scrollable::default(theme, status);
                style.vertical_rail.background = None;
                style.vertical_rail.scroller.background = iced::Color::WHITE.into();
                style
            })
            .width(iced::Fill)
            .height(iced::Fill)
            .into();
        let mut renderer = renderer();
        let mut ui = UserInterface::build(list, size, Cache::default(), &mut renderer);
        let mut scroll = scroll_to::<()>(
            id,
            AbsoluteOffset {
                x: Some(0.0),
                y: Some(gone),
            },
        );
        ui.operate(&renderer, &mut scroll);
        let _ = ui.update(
            &[Event::Window(window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))],
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
        ui.draw(
            &mut renderer,
            &crate::theme::app_theme(),
            &iced::advanced::renderer::Style {
                text_color: iced::Color::BLACK,
            },
            mouse::Cursor::Unavailable,
        );
        let (w, h) = (size.width as u32, size.height as u32);
        let rgba = renderer.screenshot(Size::new(w, h), 1.0, iced::Color::TRANSPARENT);
        // Down the middle of the bar, at the list's right edge.
        let x = w - (super::chrome::SCROLLBAR_W / 2.0) as u32;
        let lit: Vec<u32> = (0..h)
            .filter(|&y| rgba[((y * w + x) * 4 + 3) as usize] > 128)
            .collect();
        assert!(!lit.is_empty(), "no scroller is drawn");
        (lit[0] as f32, lit.len() as f32)
    };
    let near = |a: f32, b: f32| (a - b).abs() <= 1.0;

    // Two hundred rooms long: its share of the bar is a pixel.
    let holds = ROOM * 200.0;
    let (top, long) = scroller(holds, 0.0);
    assert!(near(top, 0.0), "at the list's top: {top}");
    assert!(near(long, 24.0), "{long} long");
    let (top, long) = scroller(holds, holds - ROOM);
    assert!(near(top + long, ROOM), "at its end: {top} + {long}");
    let (top, long) = scroller(holds, (holds - ROOM) / 2.0);
    assert!(
        near(top + long / 2.0, ROOM / 2.0),
        "halfway: {top} + {long}"
    );

    // Four rooms long: a quarter of the bar, as it was.
    let holds = ROOM * 4.0;
    let (top, long) = scroller(holds, 0.0);
    assert!(near(top, 0.0) && near(long, ROOM / 4.0), "{top}, {long}");
    let (top, long) = scroller(holds, holds - ROOM);
    assert!(
        near(top, ROOM * 0.75) && near(long, ROOM / 4.0),
        "{top}, {long}"
    );
}

/// Rounded, the window's corners are clear and what is inside them is not
/// — whatever is over the window: every layer reaching a corner (the
/// chrome, the status bar, a dialog's veil, the tutorial's) rounds its
/// own as the window's are.
#[test]
fn every_layer_leaves_the_rounded_corners_clear() {
    let size = iced::Size::new(640.0, 420.0);
    let pixels = |app: &App| {
        use iced::advanced::renderer::Headless as _;
        let mut renderer = renderer();
        let mut ui =
            UserInterface::build(crate::ui::view(app), size, Cache::default(), &mut renderer);
        let _ = ui.update(
            &[Event::Window(window::Event::RedrawRequested(
                std::time::Instant::now(),
            ))],
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut Vec::new(),
        );
        let theme = crate::theme::app_theme();
        ui.draw(
            &mut renderer,
            &theme,
            &iced::advanced::renderer::Style {
                text_color: iced::Color::BLACK,
            },
            mouse::Cursor::Unavailable,
        );
        let physical = iced::Size::new(size.width as u32, size.height as u32);
        renderer.screenshot(physical, 1.0, iced::Color::TRANSPARENT)
    };
    let alpha = |rgba: &[u8], x: u32, y: u32| rgba[((y * size.width as u32 + x) * 4 + 3) as usize];
    let (w, h) = (size.width as u32, size.height as u32);
    for what in ["the window", "a dialog", "the tutorial"] {
        let mut app = reader_app();
        let _ = app.on_window_resized(size);
        app.window_frame = 1.0;
        app.window_radius = crate::ui::WINDOW_RADIUS;
        match what {
            "a dialog" => {
                let _ = app.update(Message::Window(WindowMsg::OpenShortcuts));
            }
            "the tutorial" => app.tutorial = Some(0),
            _ => {}
        }
        let rgba = pixels(&app);
        for (x, y) in [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)] {
            assert_eq!(alpha(&rgba, x, y), 0, "{what}: corner ({x}, {y})");
        }
        // Just off each corner, outside its arc; and inside it.
        for (x, y) in [(2, 2), (w - 3, 2), (2, h - 3), (w - 3, h - 3)] {
            assert_eq!(alpha(&rgba, x, y), 0, "{what}: off the arc at ({x}, {y})");
        }
        // Inside the arcs; and the frame's edge, opaque over the desktop.
        for (x, y) in [(6, 6), (w - 7, 6), (6, h - 7), (w - 7, h - 7)] {
            assert_eq!(alpha(&rgba, x, y), 255, "{what}: inside at ({x}, {y})");
        }
        for (x, y) in [(w / 2, 0), (0, h / 2), (w / 2, h - 1), (w - 1, h / 2)] {
            assert_eq!(alpha(&rgba, x, y), 255, "{what}: the edge at ({x}, {y})");
        }
    }
}

/// What is missing to make embeddings on this computer — the model, then
/// the program that runs it — is said where search would be, and on the
/// Embeddings page once the model is here.
#[cfg(unix)]
#[test]
fn what_is_missing_to_make_embeddings_is_shown() {
    use clew_core::embed::local;
    let dir = crate::app::tests::test_dir("ui-embed-missing");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let _data = crate::app::tests::data_dir_override(&dir);
    let old = std::env::var_os("PATH").unwrap_or_default();
    let kept: Vec<PathBuf> = std::env::split_paths(&old)
        .filter(|d| !d.join("clew-speak").exists())
        .collect();
    let _path =
        clew_core::testutil::EnvVars::new().set("PATH", std::env::join_paths(kept).unwrap());
    assert!(local::program().is_none(), "no clew-speak to be found");
    clew_core::embed::Config::local().save().unwrap();
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.explain_cache_mut().insert(
        explain_file(&root, "src/lib.rs"),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Sums the cart.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    app.refresh_embeddings();
    assert!(!app.embed_available);
    let download = format!("Download {} in Settings → Embeddings", local::MODEL.name);
    let program = "clew-speak, which makes embeddings on this computer, is not installed";
    {
        let mut sim = sim_elem(super::semantic_tab(&app));
        assert!(shows(&mut sim, &download));
    }
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Embeddings,
    )));
    {
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, program), "not before the model is here");
    }
    let model = local::dir().unwrap();
    for file in local::MODEL.files {
        let path = model.join(file.path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"x").unwrap();
    }
    // As a download that finished does.
    app.refresh_embeddings();
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, program), "the page says what is missing");
    }
    let _ = app.update(Message::Settings(crate::SettingsMsg::Close));
    {
        let mut sim = sim_elem(super::semantic_tab(&app));
        assert!(shows(&mut sim, program), "so does search");
    }
    // A service saved, this computer chosen on the page but not saved yet:
    // the page says what this computer is missing, not the service's.
    clew_core::embed::Config::from_parts("sk".into(), "m".into(), "http://emb.test/v1".into())
        .save()
        .unwrap();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Embeddings,
    )));
    let _ = app.update(Message::Settings(crate::SettingsMsg::EmbedHere(true)));
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, program), "for the choice on the page");
}

/// The Stats page reads cleanly: the project's files counted beside its
/// code files (the status bar counts the first); the languages past the
/// colours' series one grey row of their sums, as their stretch of the bar
/// is, listed when it is opened; a sliver of a share as under a tenth, not
/// 0.00%; a long language name cut, not wrapped; and room under the last
/// row clear of the Ask pill.
#[test]
fn the_stats_page_reads_cleanly() {
    // Measured in the app's own fonts: in another's, narrower, the long
    // name fitted, and this passed only after a test that loaded them.
    crate::fonts::load();
    let mut app = reader_app();
    let files: Vec<crate::fs_scan::FileEntry> = (0..120)
        .map(|i| crate::fs_scan::FileEntry {
            abs: PathBuf::from(format!("/nonexistent/clew-ui-test/f{i}.rs")),
            rel: format!("f{i}.rs"),
        })
        .collect();
    app.proj.project.as_mut().unwrap().files = Arc::new(files);
    let lang = |name: &str, code: usize| crate::stats::LangStat {
        name: name.into(),
        files: 1,
        code,
        comments: 0,
        blanks: 0,
    };
    let mut langs: Vec<crate::stats::LangStat> = (0..9)
        .map(|i| lang(&format!("Lang{i}"), 10_000 - i * 100))
        .collect();
    langs.push(lang("Visual Basic for Applications Macro Language", 2));
    let top_files = (0..30)
        .map(|i| clew_protocol::FileStat {
            rel: format!("src/file{i:02}.rs"),
            lang: "Rust".into(),
            code: 800 - i,
            lines: 900 - i,
        })
        .collect();
    let totals = clew_protocol::Totals {
        files: 87,
        code: langs.iter().map(|l| l.code).sum(),
        ..Default::default()
    };
    app.proj.stats.report = Some(crate::stats::StatsReport {
        totals,
        langs,
        top_files,
        ..Default::default()
    });
    // The colours: each its own through the series, grey after.
    let n = crate::theme::series_distinct().len();
    assert!(n >= 5, "a palette of a few colours at least: {n}");
    for i in 0..n {
        for j in i + 1..n {
            assert_ne!(super::lang_color(i), super::lang_color(j), "{i} and {j}");
        }
    }
    assert_eq!(super::lang_color(n), crate::theme::dim());
    assert_eq!(super::lang_color(n + 1), super::lang_color(n));

    let size = Size::new(WINDOW.width, 600.0);
    // As the page is shown over the panes, with its foot: voice's pill
    // there, listening.
    app.proj.stats.showing = true;
    app.ask_view = crate::AskView::Hidden;
    listening(&mut app);
    fn view_of(app: &crate::App, size: Size) -> Sim<'_> {
        iced_test::Simulator::with_size(Default::default(), size, super::pane_area(app))
    }
    let mut sim = view_of(&app, size);
    assert!(shows(&mut sim, "120"), "the project's files");
    assert!(shows(&mut sim, "87"), "its code files");
    // Lang7, Lang8 and the long one: folded, until opened.
    assert!(shows(&mut sim, "3 more"));
    assert!(!shows(&mut sim, "Visual Basic"), "folded");
    drop(sim);
    let sent = click(view_of(&app, size), "3 more");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Overview(crate::OverviewMsg::ToggleAllLanguages))),
        "{sent:?}"
    );
    for m in sent {
        let _ = app.update(m);
    }
    let mut sim = view_of(&app, size);
    assert!(!shows(&mut sim, "0.00%"));
    assert!(shows(&mut sim, "<0.1%"), "a sliver said as one");
    assert!(shows(&mut sim, "Visual Basic"), "listed once opened");
    drop(sim);
    // On a page too narrow for it, the long name is cut, on its one line.
    let mut sim = view_of(&app, Size::new(560.0, 600.0));
    let long = text_at(&mut sim, |t| t.starts_with("Visual Basic"), 0).expect("the long name");
    let short = text_at(&mut sim, |t| t == "Lang0", 0).expect("a short one");
    assert!(long.height <= short.height + 0.5, "on one line: {long:?}");
    assert!(shows(&mut sim, "…"), "cut, and said so");
    drop(sim);
    // Folded again, the largest files start on the page before any scroll.
    app.proj.stats.all_langs = false;
    // Scrolled to its end: the last row stands clear of the pill's place.
    let mut sim = view_of(&app, size);
    sim.point_at(Point::new(size.width / 2.0, size.height / 2.0));
    let _ = sim.simulate([Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels {
            x: 0.0,
            y: -20_000.0,
        },
    })]);
    let last = text_at(&mut sim, |t| t == "src/file29.rs", 0).expect("the last row");
    let pill_top = size.height - super::askfloat::ASK_MARGIN - super::askfloat::PILL_H;
    assert!(
        last.y + last.height <= pill_top,
        "{last:?} under the pill from {pill_top}"
    );
    drop(sim);
    // At rest too: a row on its way to the end was under it.
    let mut sim = view_of(&app, size);
    let lowest = (0..30)
        .filter_map(|i| {
            let name = format!("src/file{i:02}.rs");
            text_at(&mut sim, move |t| t == name, 0)
        })
        .filter(|r| r.height > 1.0)
        .map(|r| r.y + r.height)
        .fold(0.0, f32::max);
    assert!(lowest > 0.0, "rows shown");
    assert!(
        lowest <= pill_top,
        "a row at {lowest} under the pill from {pill_top}"
    );
}

/// The Statistics page sets data and configuration apart from the code,
/// under their own heading and out of the shares; says the files it left
/// out; marks each of the largest files with its language's square, not a
/// column saying the language down every row; and its tables, one under
/// another, span the page at any width: names from its left edge, each
/// column's entries from its heading's left edge, the data's columns and
/// the largest files' lines under the languages'.
#[test]
fn the_stats_page_sets_data_apart_and_spans_its_width() {
    crate::fonts::load();
    let mut app = reader_app();
    let lang = |name: &str, code: usize| crate::stats::LangStat {
        name: name.into(),
        files: 1,
        code,
        comments: 0,
        blanks: 0,
    };
    app.proj.stats.report = Some(crate::stats::StatsReport {
        totals: clew_protocol::Totals {
            files: 2,
            code: 1000,
            ..Default::default()
        },
        langs: vec![lang("Rust", 900), lang("Python", 100)],
        data: vec![lang("JSON", 5000)],
        top_files: vec![clew_protocol::FileStat {
            rel: "src/main.rs".into(),
            lang: "Rust".into(),
            code: 900,
            lines: 950,
        }],
        skipped: 2,
    });
    app.proj.stats.showing = true;
    fn view_of(app: &crate::App, size: Size) -> Sim<'_> {
        iced_test::Simulator::with_size(Default::default(), size, super::pane_area(app))
    }
    let count = |sim: &mut Sim<'_>, words: &str| {
        let mut n = 0;
        while text_at(sim, |t| t == words, n).is_some() {
            n += 1;
        }
        n
    };
    let mut sim = view_of(&app, Size::new(1800.0, 800.0));
    assert!(shows(&mut sim, "Data and Config"));
    assert!(shows(&mut sim, "JSON"));
    assert!(shows(
        &mut sim,
        "2 files were too large or unreadable to count"
    ));
    assert!(shows(&mut sim, "Languages"));
    // Shares of the code alone: Rust's and Python's, JSON's lines in none.
    assert!(shows(&mut sim, "90.0%") && shows(&mut sim, "10.0%"));
    let mut shares = 0;
    while text_at(&mut sim, |t| t.ends_with('%'), shares).is_some() {
        shares += 1;
    }
    assert_eq!(shares, 2, "a share for each language, none for JSON");
    // Rust named once, in its row: not again beside its largest file.
    assert_eq!(count(&mut sim, "Rust"), 1);
    drop(sim);
    for width in [1800.0, 1100.0, 560.0] {
        let mut sim = view_of(&app, Size::new(width, 800.0));
        let at = |sim: &mut Sim<'_>, words: &str, nth: usize| {
            text_at(sim, |t| t == words, nth).unwrap_or_else(|| panic!("{words} at {width}"))
        };
        let title = at(&mut sim, "Code Statistics", 0);
        let by_lang = at(&mut sim, "By Language", 0);
        let largest = at(&mut sim, "Largest Files", 0);
        assert!(
            largest.y > by_lang.y && (largest.x - by_lang.x).abs() < 0.5,
            "one under the other at {width}: {by_lang:?} {largest:?}"
        );
        // The last column starts in the page's last quarter and ends
        // within it: as far from its right edge as its title is from its
        // left, or further.
        let edge = width - title.x;
        let right = |r: Rectangle| r.x + r.width;
        let share = at(&mut sim, "Percentage", 0);
        let lines = at(&mut sim, "Lines", 0);
        assert!(
            share.x > title.x + 0.75 * (edge - title.x) && right(share) <= edge + 0.5,
            "the last column by the page's right edge {edge} at {width}: {share:?}"
        );
        // A column's entries start where its heading does, a count as a
        // name: none stands at its column's right.
        // ("Code" names a headline number first, then each table's column.)
        for (head, nth, entry) in [
            ("Percentage", 0, "90.0%"),
            ("Percentage", 0, "10.0%"),
            ("Code", 1, "900"),
            ("Code", 2, "5,000"),
            ("Lines", 0, "950"),
        ] {
            let (head_at, entry_at) = (at(&mut sim, head, nth), at(&mut sim, entry, 0));
            assert!(
                (head_at.x - entry_at.x).abs() < 0.5,
                "{entry} under the start of {head} at {width}: {head_at:?} {entry_at:?}"
            );
        }
        // The largest files' lines under the tables' last column.
        assert!(
            (lines.x - share.x).abs() < 0.5,
            "one column at {width}: {share:?} {lines:?}"
        );
        // Names from its left edge, past their squares' room.
        let rust = at(&mut sim, "Rust", 0);
        let file = at(&mut sim, "src/main.rs", 0);
        assert!(
            (rust.x - file.x).abs() < 0.5 && rust.x > title.x && rust.x < title.x + 24.0,
            "names on one edge at {width}: {rust:?} {file:?} {title:?}"
        );
        // The data's counts under the languages'.
        let code_heads = (at(&mut sim, "Code", 1), at(&mut sim, "Code", 2));
        assert!(
            (code_heads.0.x - code_heads.1.x).abs() < 0.5,
            "one column at {width}: {code_heads:?}"
        );
    }
}

/// On a page too narrow for its tables' columns at their ease — the
/// smallest window's — the Statistics page keeps every column on it, in
/// its order and clear of the next: the counts' parts give their room back and the gaps close, so the
/// last heading is whole before the page's edge (it was cut there, and a
/// right-set share lost its "%"). The headline numbers that do not fit go
/// under the first: the languages' count ran off the page.
#[test]
fn the_stats_page_keeps_its_columns_on_a_narrow_page() {
    crate::fonts::load();
    let mut app = reader_app();
    let lang = |name: &str, counts: [usize; 4]| crate::stats::LangStat {
        name: name.into(),
        files: counts[0],
        code: counts[1],
        comments: counts[2],
        blanks: counts[3],
    };
    app.proj.stats.report = Some(crate::stats::StatsReport {
        totals: clew_protocol::Totals {
            files: 554,
            code: 493_104,
            comments: 27_708,
            ..Default::default()
        },
        langs: vec![
            lang("Rust", [486, 480_737, 25_868, 23_916]),
            lang("WebGPU Shader Language", [11, 519, 19, 107]),
        ],
        data: vec![lang("JSON", [15, 100_545, 0, 0])],
        top_files: vec![clew_protocol::FileStat {
            rel: "crates/clew-core/src/projectcalls.rs".into(),
            lang: "Rust".into(),
            code: 30_000,
            lines: 32_489,
        }],
        skipped: 0,
    });
    app.proj.stats.showing = true;
    fn view_of(app: &crate::App, width: f32) -> Sim<'_> {
        iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 800.0),
            super::pane_area(app),
        )
    }
    // The last heading as wide as it is with all the room it wants.
    let whole = text_at(&mut view_of(&app, 1400.0), |t| t == "Percentage", 0)
        .expect("the heading on a wide page")
        .width;
    // The page's width in the smallest window the app opens (760 wide),
    // beside the sidebar.
    let width = 452.0;
    let mut sim = view_of(&app, width);
    let mut at = |words: &str, nth: usize| {
        text_at(&mut sim, |t| t == words, nth).unwrap_or_else(|| panic!("{words} #{nth}"))
    };
    let right = |r: Rectangle| r.x + r.width;
    let title = at("Code Statistics", 0);
    let edge = width - title.x + 0.5;
    // The columns' names in their order, each clear of the next, the last
    // whole on the page. ("Files", "Code" and "Comments" name a headline
    // number first.)
    let heads = [
        at("Language", 0),
        at("Files", 1),
        at("Code", 1),
        at("Comments", 1),
        at("Blanks", 0),
        at("Percentage", 0),
    ];
    for pair in heads.windows(2) {
        assert!(right(pair[0]) < pair[1].x, "one after another: {pair:?}");
    }
    assert!(right(heads[5]) <= edge, "{:?} within {edge}", heads[5]);
    assert!(
        heads[5].width >= whole - 0.5,
        "whole, {whole} wide: {:?}",
        heads[5]
    );
    // Their longest entries too.
    let entries = [
        at("486", 0),
        at("480,737", 0),
        at("25,868", 0),
        at("23,916", 0),
        at("97.5%", 0),
    ];
    for pair in entries.windows(2) {
        assert!(right(pair[0]) < pair[1].x, "one after another: {pair:?}");
    }
    assert!(right(entries[4]) <= edge, "{:?} within {edge}", entries[4]);
    for (head, entry) in heads[1..].iter().zip(entries) {
        assert!((head.x - entry.x).abs() < 0.5, "{entry:?} under {head:?}");
    }
    let (lines, most) = (at("Lines", 0), at("32,489", 0));
    assert!(
        (lines.x - most.x).abs() < 0.5 && right(most) <= edge,
        "{lines:?} {most:?} within {edge}"
    );
    // The headline numbers: the last under the first, on the page.
    let (first, last) = (at("Files", 0), at("Languages", 0));
    assert!(
        last.y > first.y && right(last) <= edge,
        "wrapped onto the page: {first:?} {last:?}"
    );
}

/// Actions done again and again — refresh the statistics, rebuild the
/// semantic index, expand every branch of a tree, close the diff — are
/// icons named by their tooltips, not words; each does what its word did.
#[test]
fn repeated_actions_are_icons_that_do_what_they_did() {
    use crate::{CallsMsg, OverviewMsg, SemanticMsg};
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let words_gone = |sim: &mut Sim<'_>, words: &[&str]| {
        for w in words {
            assert!(!shows(sim, w), "{w:?} is still a word");
        }
    };

    app.proj.stats.report = Some(crate::stats::StatsReport {
        langs: vec![crate::stats::LangStat {
            name: "Rust".into(),
            files: 1,
            code: 42,
            comments: 0,
            blanks: 0,
        }],
        ..Default::default()
    });
    words_gone(&mut sim_elem(super::stats_home(&app)), &["Refresh"]);
    let sent = click_right_of(
        || sim_elem(super::stats_home(&app)),
        "Code Statistics",
        |m| matches!(m, Message::Overview(OverviewMsg::RefreshStats)),
    );
    assert!(
        !sent.is_empty(),
        "the statistics are refreshed from their icon"
    );

    app.proj.embed_index = crate::embed::Index {
        model: "m".into(),
        base_url: "http://emb.test/v1".into(),
        entries: vec![crate::embed::Entry {
            node: crate::explain::Node::File(root.join("src/lib.rs")),
            hash: 1,
            vec: vec![1.0, 0.0],
        }],
    };
    words_gone(&mut sim_elem(super::semantic_tab(&app)), &["Rebuild"]);
    // At the start of the row the count ends.
    let count = text_at(
        &mut sim_elem(super::semantic_tab(&app)),
        |t| t == "1 indexed",
        0,
    )
    .expect("the count is on screen");
    let rebuilt = (0..count.x as u32).step_by(3).any(|x| {
        let mut sim = sim_elem(super::semantic_tab(&app));
        sim.point_at(Point::new(x as f32, count.center_y()));
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
            .into_iter()
            .any(|m| matches!(m, Message::Semantic(SemanticMsg::BuildIndex)))
    });
    assert!(rebuilt, "the index is rebuilt from its icon");
    // The first build is asked for in words (with a model to build with).
    app.proj.embed_index = crate::embed::Index::default();
    app.embed_available = true;
    assert!(shows(
        &mut sim_elem(super::semantic_tab(&app)),
        "Build index"
    ));

    let item = crate::lsp::client::CallItem {
        name: "origin".into(),
        detail: String::new(),
        kind: 12,
        path: root.join("src/lib.rs"),
        line: 1,
        character: 0,
        raw: serde_json::json!({}),
    };
    app.proj.call_graph = Some(crate::callgraph::CallTree::new(
        1,
        crate::callgraph::Direction::Incoming,
        "rust",
        vec![item],
    ));
    words_gone(&mut sim_elem(super::calls_tab(&app)), &["Expand all"]);
    let sent = click_right_of(
        || sim_elem(super::calls_tab(&app)),
        "origin",
        |m| matches!(m, Message::Calls(CallsMsg::ExpandAll)),
    );
    assert!(!sent.is_empty(), "the tree is expanded from its icon");

    let abs = root.join("src/lib.rs");
    app.proj.diff = Some(crate::DiffState::new(abs, "src/lib.rs".into(), Vec::new()));
    let head = "src/lib.rs: changes since the last commit";
    words_gone(&mut sim_of(&app), &["✕ Close"]);
    let sent = click_right_of(
        || sim_of(&app),
        head,
        |m| matches!(m, Message::Editor(EditorMsg::ToggleDiff)),
    );
    assert!(!sent.is_empty(), "the diff is closed from its icon");
}

/// Rebuilding the index says so by its button's icon, turning in its place:
/// the count it has stays said beside it, and no words come for the build
/// ("Building…", "Building the index…") to move what is there.
#[test]
fn rebuilding_the_index_turns_its_icon_and_says_nothing_new() {
    let mut app = reader_app();
    app.proj.embed_index.entries.push(crate::embed::Entry {
        node: crate::explain::Node::File(std::path::PathBuf::from("/p/a.rs")),
        hash: 0,
        vec: vec![1.0, 0.0],
    });
    for building in [false, true] {
        app.proj.building_embeddings = building;
        let mut sim = sim_elem(super::sidebar::semantic_tab(&app));
        assert!(shows(&mut sim, "1 indexed"), "building: {building}");
        assert!(!shows(&mut sim, "Building…"));
        assert!(!shows(&mut sim, "Building the index…"));
    }
}

/// A question answered with Ask put away to its pill (one said aloud is):
/// the pill says it is being answered — a click on it opens the card — and
/// once answered, says Ask again.
#[test]
fn the_pill_says_an_answer_is_coming() {
    let mut app = reader_app();
    app.ask_view = crate::AskView::Hidden;
    assert!(!shows(&mut sim_of(&app), "Answering"));
    app.proj.asking = true;
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Answering"), "said on the pill");
    let at = text_at(&mut sim, |t| t == "Answering", 0).unwrap();
    sim.point_at(at.center());
    let _ = sim.simulate(iced_test::simulator::click());
    let sent = sent_by(sim);
    assert!(
        sent.iter().any(|m| matches!(m, Message::Ask(AskMsg::Open))),
        "{sent:?}"
    );
    // The card open, it says it there, not on a pill.
    app.ask_view = crate::AskView::Compact;
    assert!(!shows(&mut sim_of(&app), "Answering"));
    app.ask_view = crate::AskView::Hidden;
    app.proj.asking = false;
    assert!(!shows(&mut sim_of(&app), "Answering"));
}

/// The status bar is one line at any width and in any language: what Clew
/// says is cut short with an ellipsis (said whole where the pointer rests),
/// and where the chips and it do not fit, the chips are said short and it
/// gives way. A narrow window wrapped the counts onto two lines above the
/// bar, a French chip onto two, and cut what was said mid-word.
#[test]
fn the_status_bar_is_one_line_at_any_width() {
    use crate::i18n::{Lang, with_lang};
    let narrow = Size::new(860.0, 640.0);
    let mut app = reader_app();
    app.window_width = narrow.width;
    app.window_height = narrow.height;
    app.status = "Reading for Linux, Windows and macOS: the branches of every #[cfg] in \
                  src/ui/chrome.rs are read for the target picked below"
        .into();
    // A line of the bar: its top within the bar, and one line high.
    let one_line = |at: Rectangle| {
        assert!(
            at.y >= narrow.height - super::STATUSBAR_H - 1.0,
            "above the bar: {at:?}"
        );
        assert!(at.height < 20.0, "more than one line: {at:?}");
    };
    {
        let mut sim = sim_sized(&app, narrow);
        let at = text_at(&mut sim, |t| t.starts_with("Reading for Linux"), 0)
            .expect("what Clew says is shown");
        one_line(at);
        assert!(
            text_at(
                &mut sim,
                |t| t.starts_with("Reading for Linux") && t.ends_with('…'),
                0
            )
            .is_some(),
            "cut short with an ellipsis"
        );
    }
    // In French, a chip to set up servers and a long status: the chip on one
    // line, short if it must be.
    app.proj.setup_missing = vec![crate::app::setup::SetupServer {
        language: "rust".into(),
        name: "rust-analyzer".into(),
        fetch: crate::app::setup::Fetch::Download,
        builds: false,
    }];
    app.status = "x".repeat(200);
    with_lang(Lang::Fr, || {
        let mut sim = sim_sized(&app, narrow);
        let chip = text_at(&mut sim, |t| t.starts_with("Configurer") || t == "1", 0)
            .expect("the chip is shown");
        one_line(chip);
    });
}

/// In a window too narrow for the status bar's chip, the chip is left
/// out — not laid out clipped to nothing, an invisible control the ring
/// stopped on (its ring two brackets of a pixel).
#[test]
fn a_chip_with_no_room_is_no_stop() {
    let presses_setup = |width: f32| {
        let mut app = reader_app();
        app.window_width = width;
        app.window_height = 520.0;
        app.proj.setup_missing = vec![crate::app::setup::SetupServer {
            language: "rust".into(),
            name: "rust-analyzer".into(),
            fetch: crate::app::setup::Fetch::Download,
            builds: false,
        }];
        let mut window = Driven::sized(&app, Size::new(width, 520.0));
        window.tab(&mut app, false);
        let (_, count, _) = ring_at(&app);
        (0..count).any(|_| {
            let on = matches!(
                ring_at(&app).2,
                Some(Message::Project(ProjectMsg::SetupShow(_)))
            );
            window.tab(&mut app, false);
            on
        })
    };
    assert!(presses_setup(1280.0), "a stop where there is room");
    // Its right side's words — the language, the server, the caret — took
    // the room a window shows them in; here, the window's own narrowness.
    assert!(!presses_setup(330.0), "none where there is not");
}

/// What the status bar lays out for its room — the chip that sets up
/// missing language servers — is built only when laid out, and is pressed
/// by voice all the same: gathered as it is drawn. Pressed, it asks first —
/// the setup sheet, saying what each server takes — and fetches nothing,
/// runs no build, until that is agreed to.
#[test]
fn the_status_bars_chips_are_pressed_by_voice() {
    let mut app = reader_app();
    app.proj.setup_missing = vec![crate::app::setup::SetupServer {
        language: "rust".into(),
        name: "rust-analyzer".into(),
        fetch: crate::app::setup::Fetch::Download,
        builds: false,
    }];
    let targets = crate::ui::heard::gather(&app);
    let chip = targets
        .iter()
        .find(|t| t.title == "Set up missing language servers")
        .expect("the chip is gathered");
    assert!(matches!(
        chip.message,
        Message::Project(ProjectMsg::SetupShow(crate::app::setup::SetupMode::Manage))
    ));
    let _ = app.update(chip.message.clone());
    assert!(
        app.setup_held
            .as_ref()
            .is_some_and(|s| s.mode == crate::app::setup::SetupMode::Manage),
        "the setup sheet, asking once it has looked"
    );
    assert!(app.proj.setting_up.is_empty(), "nothing set up yet");
}

/// The ⋯ menu fits the window: in one short enough for the strip to fall
/// back to ⋯, it is raised to end above the window's foot (its last row
/// shown, and clicked), and in one shorter than the menu, its rows scroll.
/// Hung from its button, its last rows ran past the foot, out of reach.
#[test]
fn the_tools_menu_fits_a_short_window() {
    for height in [460.0, 520.0] {
        let size = Size::new(1280.0, height);
        let mut app = reader_app();
        app.window_width = size.width;
        app.window_height = size.height;
        assert!(!super::tools_on_strip(&app));
        app.show_tools_menu = true;
        let top = super::tools_menu_top(&app);
        assert!(top >= super::TOOLBAR_H, "over the top bar: {top}");
        let mut sim = sim_sized(&app, size);
        let last = text_at(&mut sim, |t| t == "Tutorial", 0).expect("the last row is drawn");
        assert!(
            last.y + last.height <= height,
            "the last row runs past the foot at {height}: {last:?}"
        );
        assert!(
            text_at(&mut sim, |t| t == "Explain All", 0).is_some(),
            "and the first is there too"
        );
        sim.point_at(last.center());
        let _ = sim.simulate(iced_test::simulator::click());
        assert!(
            sent_by(sim)
                .iter()
                .any(|m| matches!(m, Message::Tutorial(crate::TutorialMsg::Start))),
            "its last row clicked at {height}"
        );
    }
    // Shorter than the menu: its rows scroll in what there is.
    let mut app = reader_app();
    app.window_height = 200.0;
    assert!(super::tools_menu_h() > super::tools_menu_room(&app));
}

/// The open file's name keeps its room in the sheet's header: where the
/// labelled tools would leave it less, they are said short (their glyphs,
/// their names in their tooltips) — in French in a narrow window, the
/// tools took the whole row and the name was cut to nothing.
#[test]
fn the_files_name_keeps_its_room_in_the_header() {
    use crate::i18n::{Lang, with_lang};
    let narrow = Size::new(860.0, 640.0);
    let mut app = reader_app();
    app.window_width = narrow.width;
    app.window_height = narrow.height;
    app.show_left_sidebar = true;
    with_lang(Lang::Fr, || {
        let mut sim = sim_sized(&app, narrow);
        let name = text_at(&mut sim, |t| t == "lib.rs", 0).expect("the name is drawn");
        assert!(name.width > 20.0, "the name cut to nothing: {name:?}");
        assert!(
            !shows(&mut sim, "Voyage dans le temps"),
            "the tools are said short"
        );
        // Short, they are where their rect says, and still do what they do.
        let tools = super::file_tools_rect(&app).unwrap();
        assert!(tools.x > name.x + name.width, "{tools:?} over {name:?}");
    });
    // With room, they are their glyphs still: one look whatever the room.
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.window_width = WINDOW.width;
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, "Time Travel"));
    let name = text_at(&mut sim, |t| t == "lib.rs", 0).unwrap();
    assert!(name.width > 20.0);
}

/// A note not explained yet offers what explains it, there in the note: it
/// named "the ⋯ menu", which was no menu on screen once its tools were laid
/// on the strip — and it explains this note's file or function, in one
/// call, not the whole project.
#[test]
fn an_unexplained_note_offers_explain_all() {
    let mut app = reader_app();
    app.show_right_panel = true;
    app.margin_tab = crate::MarginTab::Notes;
    let abs = app.active_viewer().unwrap().abs.clone();
    let _ = app.show_explanation(crate::explain::Node::File(abs));
    // The note says so (its words are markdown, rendered as rich text), and
    // names no menu.
    let said = format!("{:?}", app.proj.explain.prepared);
    assert!(said.contains("Not explained yet."), "{said}");
    assert!(!said.contains('⋯'), "{said}");
    // Every "Explain" on screen (the file's header has one too): the
    // note's is the rightmost, in the margin.
    let explains = |app: &App| -> Vec<Rectangle> {
        let mut sim = sim_of(app);
        (0..6)
            .map_while(|n| text_at(&mut sim, |t| t == "Explain", n))
            .collect()
    };
    let before = explains(&app);
    let note_explain = *before
        .iter()
        .max_by(|a, b| a.center_x().total_cmp(&b.center_x()))
        .expect("an Explain on the note");
    let mut sim = sim_of(&app);
    sim.point_at(note_explain.center());
    let _ = sim.simulate(iced_test::simulator::click());
    let sent: Vec<Message> = sent_by(sim);
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Explain(crate::ExplainMsg::Explain(crate::explain::Node::File(_)))
        )),
        "{sent:?}"
    );
    // Explained, it is not offered.
    let node = crate::explain::Node::File(app.active_viewer().unwrap().abs.clone());
    app.proj.explain.cache.insert(
        node.clone(),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "The file's note.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    let _ = app.show_explanation(node);
    assert_eq!(
        explains(&app).len(),
        before.len() - 1,
        "not offered once explained"
    );
}

/// The Overview is written, and its architecture read again, from one icon
/// beside its close button, which opens a menu of the language to write it
/// in and the button that does — no parts to tick: it writes all of it. No
/// card where its words will be: a boxed note with a sparkle under the
/// diagram read as an ad.
#[test]
fn the_overview_regenerates_from_its_menu() {
    let mut app = reader_app();
    app.llm_available = false;
    // Nothing written: no card under the diagram; the icon opens the menu.
    let mut sim = sim_elem(super::overview_home(&app));
    assert!(!shows(&mut sim, "Summary and walkthroughs"));
    assert!(!shows(&mut sim, "Generating overview"));
    drop(sim);
    let sent = click_right_of(
        || sim_elem(super::overview_home(&app)),
        "Overview",
        |m| matches!(m, Message::Overview(crate::OverviewMsg::RegenMenu(true))),
    );
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Overview(crate::OverviewMsg::RegenMenu(true)))),
        "{sent:?}"
    );
    // Open: the language and the button, and no parts to tick.
    app.proj.overview.regen.open = true;
    let mut sim = sim_elem(super::overview_home(&app));
    for part in ["Language", "English", "Regenerate"] {
        assert!(shows(&mut sim, part), "{part} is not in the menu");
    }
    for part in ["Summary", "Walkthroughs"] {
        assert!(!shows(&mut sim, part), "{part} is ticked in the menu");
    }
    drop(sim);
    let sent = click(sim_elem(super::overview_home(&app)), "Regenerate");
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Overview(crate::OverviewMsg::Regenerate)]
        ),
        "{sent:?}"
    );
    // Writing it: a plain line where it will be, the menu shut.
    app.proj.overview.generating = true;
    let mut sim = sim_elem(super::overview_home(&app));
    assert!(shows(&mut sim, "Overview"));
    assert!(shows(&mut sim, "Generating Overview…"));
    assert!(
        !shows(&mut sim, "Language"),
        "the menu is shut while it writes"
    );
    drop(sim);
    // Failed: why, in a plain line.
    app.proj.overview.generating = false;
    app.proj.overview.regen.open = false;
    app.proj.overview.failed = Some("the model is overloaded".into());
    let mut sim = sim_elem(super::overview_home(&app));
    assert!(shows(
        &mut sim,
        "Could not generate the overview: the model is overloaded"
    ));
    drop(sim);
    // Written: its parts under their headings — none over a part never
    // written — and nothing said about writing it.
    app.proj.overview.failed = None;
    app.proj.overview.content = Some(std::sync::Arc::new(crate::overview::Overview {
        what: "The shop sells tea.".into(),
        ..Default::default()
    }));
    let mut sim = sim_elem(super::overview_home(&app));
    assert!(shows(&mut sim, "What It Does"));
    assert!(!shows(&mut sim, "Why It Exists"));
    assert!(!shows(&mut sim, "Generating overview"));
    drop(sim);
    let sent = click_right_of(
        || sim_elem(super::overview_home(&app)),
        "Overview",
        |m| matches!(m, Message::Overview(crate::OverviewMsg::RegenMenu(true))),
    );
    assert!(!sent.is_empty(), "the icon is there once it is written too");
}

/// An empty type map says why: an API index never built — and, without
/// Clew's server, that it cannot be — is no project without types. It
/// said "No types found" of a project of a thousand. Its map says what its
/// list does: it said "Nothing to show." over an index its server never
/// built.
#[test]
fn an_empty_type_map_says_why() {
    let mut app = reader_app();
    app.proj.overlay = Some(crate::Overlay::ProjectTypes);
    assert_eq!(app.proj.docs.generation, 0);
    // What the list says, and what the map does.
    let says = |app: &App, words: &str| {
        let listed = shows(&mut sim_elem(super::project_types_body(app)), words);
        let mapped = shows(&mut sim_elem(super::graph_map_view(app)), words);
        assert_eq!(listed, mapped, "the list and the map differ on {words:?}");
        listed
    };
    assert!(says(&app, "The Server Isn't Running"));
    assert!(!says(&app, "No Types Found"));
    assert!(!says(&app, "Nothing To Show"));
    // Asked for, and not here yet.
    app.proj.link.pending_docs = Some(7);
    assert!(says(&app, "Building The API Index…"));
    app.proj.link.pending_docs = None;
    // Built, and empty: then there are none.
    app.proj.docs.generation = 1;
    assert!(says(&app, "No Types Found"));
    assert!(!says(&app, "The Server Isn't Running"));
}

/// A graph page with nothing to draw or list says so in the middle of the
/// page, under the page's icon, in a title's capitals and with no full
/// stop: a line of dim words stood in its top left corner, a sentence. Its
/// map and its list alike, and a search that finds nothing.
#[test]
fn a_graph_page_with_nothing_says_so_in_its_middle() {
    use crate::Overlay;
    crate::fonts::load();
    let page = Size::new(1000.0, 600.0);
    // The one text of the page, where it is.
    let middle_of = |elem: Element<'_, Message>, title: &str| {
        crate::app::tests::isolated_data_dir();
        let mut sim = iced_test::Simulator::with_size(Default::default(), page, elem);
        let wanted = title.to_string();
        let at = text_at(&mut sim, move |t| t == wanted, 0)
            .unwrap_or_else(|| panic!("{title:?} is not said"));
        assert!(
            (at.center_x() - page.width / 2.0).abs() < 1.0,
            "{title:?} is at {at:?}, not across the middle"
        );
        // Its icon over it, the two about the page's middle.
        assert!(
            at.y > page.height / 2.0 && at.y < page.height / 2.0 + 40.0,
            "{title:?} is at {at:?}, not down the middle"
        );
    };
    let mut app = reader_app();
    app.proj.docs.generation = 1;
    for (overlay, title) in [
        (Overlay::ProjectImports, "No Imports Found"),
        (Overlay::ProjectCalls, "No Functions Found"),
        (Overlay::ProjectTypes, "No Types Found"),
        (Overlay::ProjectMaps, "No Graphs For This Project"),
    ] {
        app.proj.overlay = Some(overlay);
        middle_of(super::graph_map_view(&app), title);
        middle_of(
            match overlay {
                Overlay::ProjectImports => super::project_imports_body(&app),
                Overlay::ProjectCalls => super::project_calls_body(&app),
                Overlay::ProjectTypes => super::project_types_body(&app),
                Overlay::ProjectMaps => super::project_maps_body(&app),
            },
            title,
        );
        // No sentence of it: each word a capital, and no full stop.
        assert!(
            title
                .split(' ')
                .all(|word| word.starts_with(char::is_uppercase))
                && !title.ends_with('.')
        );
    }
}

/// The Type Graph has no button to build its index by: it is asked for
/// unasked (`App::feed_type_graph`). A server up and not heard from yet is
/// about to be asked; one that refused is said to have, in its own words —
/// and one that is not there, why, where the window knows.
#[test]
fn a_type_graph_with_no_index_has_nothing_to_press() {
    let mut app = reader_app();
    app.proj.overlay = Some(crate::Overlay::ProjectTypes);
    let views: [fn(&App) -> Element<'_, Message>; 2] =
        [super::project_types_body, super::graph_map_view];
    let says = |app: &App, words: &str| {
        let said: Vec<bool> = views
            .iter()
            .map(|view| shows(&mut sim_elem(view(app)), words))
            .collect();
        assert_eq!(said[0], said[1], "the list and the map differ on {words:?}");
        said[0]
    };
    let nothing_to_press = |app: &App| {
        for view in views {
            let (targets, _) = super::heard::gather_all_of(|| view(app));
            assert!(
                targets.is_empty(),
                "{:?}",
                targets.iter().map(|t| &t.shown).collect::<Vec<_>>()
            );
        }
    };
    // No server, and why: its words, not a sentence on what it is for.
    app.handshake_failure = Some("clew-server uses protocol v37".into());
    assert!(says(&app, "The Server Isn't Running"));
    assert!(says(&app, "clew-server uses protocol v37"));
    nothing_to_press(&app);
    app.handshake_failure = None;
    // Its link up, the handshake not yet answered: asked when it is.
    let (tx, _far) = tokio::sync::mpsc::channel(8);
    app.server = crate::app::server::ServerLink::connected(tx);
    assert!(app.server.is_up() && !app.server.ready);
    assert!(says(&app, "Building The API Index…"));
    // Asked, and refused.
    app.server.ready = true;
    app.proj.docs.failed = Some("failed: the disk is full".into());
    assert!(says(&app, "Couldn't Build The API Index"));
    assert!(says(&app, "failed: the disk is full"));
    assert!(!says(&app, "Build the API index"));
    nothing_to_press(&app);
}

/// The Ask card's header has one way to put it away — Close, to the pill —
/// not a Hide beside it that did the same, its chevron the session menu's
/// again; and Esc is named on the one control it does.
#[test]
fn the_ask_header_has_one_way_away_and_names_esc_once() {
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    {
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, "Hide (Esc)"));
    }
    // Every control along the header, right of the session's name.
    let name = app.ask_session_title();
    let title =
        text_at(&mut sim_of(&app), move |t| t == name, 0).expect("the session's name on the card");
    let place = super::ask_place(&app).unwrap();
    let sent = (1..)
        .map(|i| title.x + title.width + i as f32 * 4.0)
        .take_while(|&x| x < place.left + place.width)
        .flat_map(|x| {
            let mut sim = sim_of(&app);
            sim.point_at(Point::new(x, title.center_y()));
            let _ = sim.simulate(iced_test::simulator::click());
            sent_by(sim)
        })
        .collect::<Vec<_>>();
    assert!(
        !sent.iter().any(|m| matches!(m, Message::Ask(AskMsg::Hide))),
        "{sent:?}"
    );
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::Close)))
    );
}

/// The Ask card keeps its height while an answer comes in: fitted to it,
/// the card grew up the window a line at a time, its header moving with
/// every line said. Nor does it move as an answer fails, as Try again is
/// pressed ("Thinking…" is shorter than a failure), or as an answer ends:
/// fitted to each, it jumped, its × moved from under the pointer.
#[test]
fn the_ask_card_holds_still_while_an_answer_comes_in() {
    use clew_protocol::StreamOutcome;
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    // A tall window, where the card fitted to a failure is well short of
    // as tall as it may be.
    let size = Size::new(1440.0, 900.0);
    app.window_width = size.width;
    app.window_height = size.height;
    // Where the card's header is drawn: its session's name.
    let header_y = |app: &App| {
        let name = app.ask_session_title();
        text_at(&mut sim_sized(app, size), move |t| t == name, 0)
            .expect("the card's header")
            .y
    };
    let ask = |app: &mut App, stream: u64| {
        app.proj.ask_turns.push(crate::app::model::AskTurn {
            stream,
            question: "What does it do?".into(),
            streaming: true,
            ..Default::default()
        });
        app.proj.link.agent_stream = Some(stream);
    };
    let empty = header_y(&app);
    ask(&mut app, 3);
    let asked = header_y(&app);
    assert!(asked < empty, "as tall as it may be once asked");
    // Failed before a word came, and asked again.
    let _ = app.on_ask_stream_ended(3, StreamOutcome::Failed("server disconnected".into()));
    app.proj.link.agent_stream = None;
    assert!(!app.ask_stream_active());
    assert!(app.proj.ask_turns[0].extras.failed);
    assert_eq!(header_y(&app), asked, "the header moved as it failed");
    app.proj.ask_turns.clear();
    ask(&mut app, 4);
    assert_eq!(header_y(&app), asked, "the header moved for Thinking…");
    let _ = app.on_ask_delta(4, "It reads the file.\n\n".into());
    for n in 0..12 {
        let _ = app.on_ask_delta(4, format!("- line {n} of what it does\n"));
    }
    assert_eq!(
        header_y(&app),
        asked,
        "the header moved as the answer came in"
    );
    // Ended, short: it stays where it was.
    let _ = app.on_ask_stream_ended(4, StreamOutcome::Done);
    app.proj.link.agent_stream = None;
    app.proj.ask_turns[0].answer_md = "It reads the file.".into();
    app.proj.ask_turns[0].answer.clear();
    app.proj.ask_turns[0].settled = 0;
    assert_eq!(header_y(&app), asked, "the header moved as it ended");
}

/// The strip's tools that read a project do nothing with none open, and are
/// drawn faded so: they looked as ready as the rest, and a press did
/// nothing. Settings and ⋯ still answer.
#[test]
fn the_strips_project_tools_wait_for_a_project() {
    let press = |app: &App, tool: super::StripTool| {
        let at = super::strip_tool_center(app, tool);
        let mut sim = sim_of(app);
        sim.point_at(at);
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
    };
    let mut app = blank_app();
    app.window_width = WINDOW.width;
    app.window_height = WINDOW.height;
    assert!(app.proj.project.is_none());
    assert!(press(&app, super::StripTool::CallGraph).is_empty());
    assert!(
        press(&app, super::StripTool::Settings)
            .iter()
            .any(|m| matches!(m, Message::Settings(crate::SettingsMsg::Open)))
    );
    let app = reader_app();
    assert!(
        press(&app, super::StripTool::CallGraph)
            .iter()
            .any(|m| matches!(m, Message::Graph(_))),
        "with a project it opens"
    );
}

/// The graph's Heat toggle is as wide on as off: a dot added after its word
/// when on widened it, and moved the controls beside it.
#[test]
fn the_heat_toggle_keeps_its_width() {
    let heat_at = |on: bool| {
        let frame = super::graph_modal_frame(
            "Import Graph",
            None,
            None,
            true,
            false,
            false,
            false,
            on,
            None,
            None,
            super::PickShown::Row(None),
            WINDOW,
            space().into(),
        );
        let mut sim = sim_elem(frame);
        text_at(&mut sim, |t| t.starts_with("Heat"), 0).expect("the toggle")
    };
    assert_eq!(heat_at(false), heat_at(true));
}

/// A panel's scrollbar is inside its frame: what scrolls starts under the
/// curve of the corner at the panel's top, and ends over the one at its
/// end where no foot does. As tall as the panel and flush with its edge,
/// the bar lay over the hairline and stood out of the rounded corner.
#[test]
fn a_panels_scroll_is_inside_its_rounded_frame() {
    use iced_test::selector::Candidate;
    const H: f32 = 400.0;
    let scroll_of = |foot: bool| {
        let frame = super::archpage::panel_frame(
            iced::widget::text("said"),
            foot.then(|| iced::widget::text("foot").into()),
            false,
        )
        .width(300)
        .height(H);
        let mut sim = sim_elem(frame.into());
        sim.find(|c: Candidate<'_>| match c {
            Candidate::Scrollable { bounds, .. } => Some(bounds),
            _ => None,
        })
        .expect("what scrolls")
    };
    // Clear of the curve: 3 from the edge, a corner of this radius has
    // turned by this much.
    let r = crate::theme::SHEET_RADIUS;
    let curve = r - (r * r - (r - 3.0) * (r - 3.0)).sqrt();
    let alone = scroll_of(false);
    assert!(alone.y > curve, "{alone:?}");
    assert!(alone.y + alone.height < H - curve, "{alone:?}");
    // A foot is its end: the foot's own room is over the corner.
    let footed = scroll_of(true);
    assert!(footed.y > curve, "{footed:?}");
    assert!(footed.y + footed.height < alone.y + alone.height);
}

/// What stands beside a graph's title has a line of its own where the
/// title's has no room for it — over a list, whose counts are said
/// nowhere else. Over a map it is left out: its line would be the map's.
#[test]
fn a_lists_counts_go_under_its_title_where_they_do_not_fit() {
    let counts_at = |graph: bool, width: f32| {
        let frame = super::graph_modal_frame(
            "Import Graph",
            None,
            Some((iced::widget::text("31 files").into(), width)),
            graph,
            false,
            false,
            false,
            false,
            None,
            None,
            super::PickShown::Row(None),
            WINDOW,
            space().into(),
        );
        let mut sim = sim_elem(frame);
        let title = text_at(&mut sim, |t| t == "Import Graph", 0).expect("the title");
        text_at(&mut sim, |t| t == "31 files", 0).map(|at| (at.y - title.y, at.x - title.x))
    };
    let (down, right) = counts_at(false, 60.0).expect("beside the title");
    assert!(down.abs() < 12.0 && right > 60.0, "{down} {right}");
    let (down, right) = counts_at(false, 4000.0).expect("under the title");
    assert!(down > 20.0 && right.abs() < 1.0, "{down} {right}");
    assert!(counts_at(true, 60.0).is_some());
    assert!(counts_at(true, 4000.0).is_none());
}

/// Settings, opened from a project's sheet — the first open's, or one
/// asked from the menu — comes up over it, and closes back to it: under
/// the sheet, "Add an API key…" seemed to do nothing.
#[test]
fn settings_opened_from_the_projects_sheet_is_over_it() {
    use crate::app::setup::{ProjectSetup, SetupMode};
    let mut app = reader_app();
    let root = PathBuf::from("/nonexistent/clew-sheet");
    app.pending_consent = Some(root.clone());
    assert!(matches!(
        super::active_overlay(&app),
        Some(super::ActiveOverlay::Consent(_))
    ));
    app.settings.open = true;
    assert!(matches!(
        super::active_overlay(&app),
        Some(super::ActiveOverlay::Settings)
    ));
    app.settings.open = false;
    assert!(matches!(
        super::active_overlay(&app),
        Some(super::ActiveOverlay::Consent(_))
    ));
    app.pending_consent = None;
    app.setup = Some(ProjectSetup {
        root,
        mode: SetupMode::Manage,
        servers: true,
        servers_declined: false,
        explain: false,
        no_code: false,
        census: None,
    });
    assert!(matches!(
        super::active_overlay(&app),
        Some(super::ActiveOverlay::Setup(_))
    ));
    app.settings.open = true;
    assert!(matches!(
        super::active_overlay(&app),
        Some(super::ActiveOverlay::Settings)
    ));
}

/// "Set Up" with nothing to apply fades its Apply and says nothing beside
/// it: "The language servers are already set up." stood there under
/// "Ready", and "Tick what you want to set up." under an empty tick — the
/// sheet's own ticks said again, as a sentence. (Why it waits is still told
/// to what is said for it: `the_setup_sheets_apply_answers_no_question`.)
#[test]
fn the_set_up_sheet_says_nothing_beside_a_faded_apply() {
    use crate::app::setup::{Census, ProjectSetup, SetupMode, SetupServer};
    let mut app = reader_app();
    let root = PathBuf::from("/nonexistent/teashop");
    let says = |app: &App, words: &str| {
        shows(
            &mut sim_elem(super::setup::setup_sheet(
                app,
                &root,
                app.setup.as_ref(),
                true,
            )),
            words,
        )
    };
    let apply = |app: &App| {
        click(
            sim_elem(super::setup::setup_sheet(
                app,
                &root,
                app.setup.as_ref(),
                true,
            )),
            "Apply",
        )
    };
    let census = |servers: Vec<SetupServer>| Census {
        servers,
        calls: Some(12),
        left: None,
        nodes: 0,
    };
    let setup = |servers: bool, explain: bool, census: Census| ProjectSetup {
        mode: SetupMode::Manage,
        root: root.clone(),
        servers,
        servers_declined: false,
        explain,
        no_code: false,
        census: Some(census),
    };
    // Every server set up, Explain not ticked: nothing to apply.
    app.setup = Some(setup(true, false, census(Vec::new())));
    assert!(says(&app, "Set Up teashop"), "its title, as a title");
    assert!(says(&app, "Ready"));
    assert!(!says(&app, "already set up"));
    assert!(apply(&app).is_empty(), "a faded Apply applied");
    // Nothing it could do: the sheet only closes — no "Cancel" of nothing.
    assert!(says(&app, "Close") && !says(&app, "Cancel"));
    // A server to set up, but unticked.
    let pyright = SetupServer {
        language: "python".into(),
        name: "pyright".into(),
        fetch: crate::app::setup::Fetch::Download,
        builds: false,
    };
    app.setup = Some(setup(false, false, census(vec![pyright.clone()])));
    assert!(!says(&app, "Tick what you want"));
    assert!(apply(&app).is_empty(), "a faded Apply applied");
    assert!(says(&app, "Cancel"), "a tick undone is a choice cancelled");
    // Something to do: applied.
    app.setup = Some(setup(true, false, census(vec![pyright])));
    assert!(matches!(
        apply(&app).as_slice(),
        [Message::Project(ProjectMsg::SetupApply)]
    ));
}

/// Explain All and Set Up Project are named without a menu title's "…",
/// on the strip where the pointer rests and in every menu: "Explain All"
/// in a tip read as words cut short, and the two are named one way
/// wherever they are named.
#[test]
fn explain_all_and_set_up_project_are_named_without_dots() {
    let app = reader_app();
    assert!(super::tools_on_strip(&app), "precondition");
    for (row, action, name) in [
        (
            super::ToolsRow::ExplainAll,
            crate::keymap::Action::ExplainAll,
            "Explain All",
        ),
        (
            super::ToolsRow::SetUp,
            crate::keymap::Action::SetUpProject,
            "Set Up Project",
        ),
    ] {
        let at = super::strip_slot_center(&app, super::StripSlot::Row(row)).expect("on the strip");
        super::tip::warm_now();
        let mut sim = sim_of(&app);
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        assert!(
            text_at(&mut sim, |t| t == name, 0).is_some(),
            "{name} is not named"
        );
        assert!(
            text_at(&mut sim, |t| t.starts_with(name) && t.ends_with('…'), 0).is_none(),
            "{name} keeps its dots"
        );
        // The ⋯ menu's row, and the command as the menus, the command bar
        // and the shortcuts list name it.
        assert_eq!(super::tools_row_label(row), name);
        assert_eq!(super::tools_row(&app, row).1, name);
        assert_eq!(action.menu().title, name);
    }
}

/// "Nothing left to explain." stood a line above "Nothing is left to
/// explain." — and on a folder with no code at all, that there is none:
/// "nothing left" read as if all of it had been explained. Its tree says
/// so too, where it stood blank.
#[test]
fn explain_with_nothing_to_explain_says_so_once() {
    use crate::app::setup::{Census, ProjectSetup, SetupMode};
    let mut app = reader_app();
    app.llm_available = true;
    let root = PathBuf::from("/nonexistent/teashop");
    let count = |app: &App, words: &str| {
        let mut sim = sim_elem(super::setup::setup_sheet(
            app,
            &root,
            app.setup.as_ref(),
            true,
        ));
        let mut n = 0;
        while text_at(&mut sim, |t| t.contains(words), n).is_some() {
            n += 1;
        }
        n
    };
    app.setup = Some(ProjectSetup {
        mode: SetupMode::Explain,
        root: root.clone(),
        servers: false,
        servers_declined: false,
        explain: true,
        no_code: false,
        census: Some(Census {
            servers: Vec::new(),
            calls: Some(0),
            left: None,
            nodes: 0,
        }),
    });
    // A project with code, all of it explained.
    app.proj.project.as_mut().unwrap().files = Arc::new(vec![crate::fs_scan::FileEntry {
        abs: PathBuf::from("/nonexistent/teashop/pricing.py"),
        rel: "pricing.py".into(),
    }]);
    assert_eq!(count(&app, "left to explain"), 1, "said once");
    // No code at all, as the look at the sheet's folder found.
    app.setup.as_mut().unwrap().no_code = true;
    if let Some(project) = app.proj.project.as_mut() {
        project.files = std::sync::Arc::new(Vec::new());
        project.tree = Default::default();
    }
    assert_eq!(count(&app, "left to explain"), 0);
    assert_eq!(count(&app, "There is no code here to explain."), 1);
    let mut sim = sim_elem(super::sidebar::files_tab(&app));
    assert!(shows(&mut sim, "Nothing Here To Read"));
    drop(sim);
    // M3: nor does the overview offer an Explain All with nothing for it,
    // nor the pane send the reader to a tree with nothing in it.
    app.proj.code_languages.clear();
    let mut sim = sim_elem(super::docs_stats::overview_home(&app));
    assert!(shows(&mut sim, "No Code Here"));
    assert!(!shows(&mut sim, "Explain All"), "a dead end offered");
    drop(sim);
    // The pane, with the setup sheet put aside: it stands over the window.
    let sheet = app.setup.take();
    app.proj.panes[0] = None;
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, "No File Open"));
    assert!(shows(&mut sim, "Nothing Here To Read"));
    drop(sim);
    let sent = click(sim_of(&app), "Open Folder…");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Project(ProjectMsg::OpenFolderPressed))),
        "the way to a folder with something in it: {sent:?}"
    );
    app.setup = sheet;
    // A first open's sheet is about its own folder, whatever is open (or
    // nothing): it said "Nothing left to explain." of a folder with no
    // code opened from the welcome screen — and "Ready" of its servers.
    app.proj.project = None;
    let setup = app.setup.as_mut().unwrap();
    setup.mode = SetupMode::Open;
    setup.explain = true;
    assert_eq!(count(&app, "There is no code here to explain."), 1);
    assert_eq!(count(&app, "left to explain"), 0);
    assert_eq!(count(&app, "No code here for them to read."), 1);
    assert_eq!(count(&app, "Ready"), 0, "servers said ready for no code");
    // Nothing to set up: Open alone — beside it, Open without setup did
    // the same.
    assert_eq!(
        count(&app, "Open without setup"),
        0,
        "two buttons that did the same"
    );
}

/// L2: Explain on an empty file says the file is empty — the pass found
/// nothing in it, and said it was "no longer part of the project" — and
/// spends nothing.
#[test]
fn explain_on_an_empty_file_says_it_is_empty() {
    let mut app = reader_app();
    app.llm_available = true;
    let abs = app.active_viewer().unwrap().abs.clone();
    app.proj.panes[0] = Some(Viewer::new(
        abs.clone(),
        "src/lib.rs".into(),
        Some("rust"),
        Arc::new(String::new()),
        crate::highlight::plain_lines(""),
    ));
    let _ = app.update(Message::Explain(ExplainMsg::Explain(
        crate::explain::Node::File(abs),
    )));
    assert_eq!(
        app.status,
        "This file is empty, so there's nothing to explain."
    );
    assert!(!app.proj.explain.running, "a pass began");
    // Nor one in no language Clew reads: it was "no longer part of the
    // project".
    let notes = PathBuf::from("/nonexistent/notes.txt");
    let _ = app.update(Message::Explain(ExplainMsg::Explain(
        crate::explain::Node::File(notes),
    )));
    assert!(
        app.status.ends_with("has no code in it to explain."),
        "{}",
        app.status
    );
    assert!(!app.proj.explain.running, "a pass began");
}

/// M4: a note written on a bookmark is among the reader's notes: it was in
/// Bookmarks alone, and "Your notes" said there were none. Its row opens
/// its line; with neither kind, the empty view says there are none, in its
/// title alone.
#[test]
fn a_bookmarks_note_is_among_your_notes() {
    let mut app = reader_app();
    app.proj.panes[0] = None;
    let mut sim = sim_elem(super::sidebar::notes_tab(&app));
    assert!(shows(&mut sim, "No Notes Of Your Own Yet"));
    assert!(!shows(&mut sim, "listed here"), "a sentence under it");
    drop(sim);
    app.proj.bookmarks = vec![
        crate::bookmarks::Bookmark {
            rel: "src/lib.rs".into(),
            line: 3,
            preview: "fn line_2() {}".into(),
            note: Some("Sum of all lines before any discount".into()),
        },
        crate::bookmarks::Bookmark {
            rel: "src/lib.rs".into(),
            line: 9,
            preview: "fn line_8() {}".into(),
            note: None,
        },
    ];
    let mut sim = sim_elem(super::sidebar::notes_tab(&app));
    assert!(!shows(&mut sim, "No Notes Of Your Own Yet"));
    assert!(shows(&mut sim, "ON BOOKMARKS"));
    assert!(shows(&mut sim, "Sum of all lines before any discount"));
    assert!(!shows(&mut sim, "src/lib.rs:9"), "a bookmark with no note");
    drop(sim);
    let sent = click(
        sim_elem(super::sidebar::notes_tab(&app)),
        "Sum of all lines before any discount",
    );
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Editor(EditorMsg::OpenRel { rel, line: Some(3) }) if rel == "src/lib.rs"
        )),
        "{sent:?}"
    );
}

/// The setup sheet with no AI key offers where one is added, a click away:
/// it said "Needs an API key in Settings." and left the reader to find it
/// — and then said both, the sentence over the button that says the same.
#[test]
fn the_setup_sheet_links_to_where_a_key_is_added() {
    let root = std::path::Path::new("/nonexistent/clew-sheet");
    assert!(!shows(
        &mut sim_elem(open_sheet(root, true)),
        "Needs an API key"
    ));
    let sent = click(sim_elem(open_sheet(root, true)), "Add an API key…");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Settings(crate::SettingsMsg::OpenAt(
                crate::SettingsPage::LanguageModel
            ))
        )),
        "{sent:?}"
    );
}

/// Click about the top right of `view` — where a page's × is — and return
/// what the first click that sent a `wanted` message sent.
fn click_top_right<'a>(
    view: impl Fn() -> Element<'a, Message>,
    wanted: fn(&Message) -> bool,
) -> Vec<Message> {
    crate::app::tests::isolated_data_dir();
    // The page's padding in from its corner, then half the button.
    let side = super::chrome::CLOSE_SIDE;
    let at = Point::new(WINDOW.width - 28.0 - side / 2.0, 20.0 + side / 2.0);
    let near = [0.0f32, -6.0, 6.0, -12.0, 12.0];
    for dy in near {
        for dx in near {
            let mut sim = iced_test::Simulator::with_size(Default::default(), WINDOW, view());
            sim.point_at(Point::new(at.x + dx, at.y + dy));
            let _ = sim.simulate(iced_test::simulator::click());
            let sent = sent_by(sim);
            if sent.iter().any(wanted) {
                return sent;
            }
        }
    }
    Vec::new()
}

/// Every page over the code has the × the Glossary has, written or still
/// to be, counted or counting: the overview and the statistics had none,
/// and a doc page none either.
#[test]
fn every_page_over_the_code_has_its_close() {
    let mut app = reader_app();
    let closes_overview = |m: &Message| matches!(m, Message::Overview(crate::OverviewMsg::Close));
    // Still to be written: its step, and a ×.
    app.llm_available = false;
    let sent = click_top_right(|| super::overview_home(&app), closes_overview);
    assert!(sent.iter().any(closes_overview), "{sent:?}");
    app.proj.overview.generating = true;
    let sent = click_top_right(|| super::overview_home(&app), closes_overview);
    assert!(sent.iter().any(closes_overview), "{sent:?}");
    app.proj.overview.generating = false;
    // Written: on its title's line.
    app.proj.overview.content = Some(std::sync::Arc::new(crate::overview::Overview {
        what: "The parts.".into(),
        ..Default::default()
    }));
    let sent = click_right_of(
        || sim_elem(super::overview_home(&app)),
        "Overview",
        closes_overview,
    );
    assert!(sent.iter().any(closes_overview), "{sent:?}");
    // The statistics, counting.
    app.proj.stats.building = true;
    let sent = click_top_right(|| super::stats_home(&app), closes_overview);
    assert!(sent.iter().any(closes_overview), "{sent:?}");
    // A doc page.
    let page = crate::DocPage {
        rel: "src/lib.rs".into(),
        entries: Vec::new(),
    };
    let closes_page = |m: &Message| matches!(m, Message::Docs(crate::DocsMsg::ClosePage));
    let sent = click_right_of(
        || sim_elem(super::docs_page(&page)),
        "View source",
        closes_page,
    );
    assert!(sent.iter().any(closes_page), "{sent:?}");
    // And each closes.
    app.proj.overview.showing = true;
    let _ = app.update(Message::Overview(crate::OverviewMsg::Close));
    assert!(!app.proj.overview.showing);
    app.proj.docs.page = Some(page);
    let _ = app.update(Message::Docs(crate::DocsMsg::ClosePage));
    assert!(app.proj.docs.page.is_none());
}

/// Each tool is where what it opens is: nothing on the strip down the
/// right edge opens one of the left sidebar's views — walkthroughs are one
/// of its everyday views — opening another project is the app menu's, the
/// language servers are the status bar's and Settings', and the reader's
/// notes are exported from where they are listed.
#[test]
fn each_tool_is_on_the_side_it_opens() {
    use super::toolbar::{
        STRIP_FOOT, STRIP_TOP, TOOLS_MENU_ROWS, app_menu_head, strip_tool, tools_row,
    };
    let app = reader_app();
    let elsewhere = |m: &Message| {
        matches!(
            m,
            Message::Window(WindowMsg::SidebarTabPicked(_))
                | Message::Lsp(_)
                | Message::Project(crate::ProjectMsg::OpenFolderPressed)
                | Message::Connect(_)
                | Message::Export(_)
        )
    };
    for tool in STRIP_TOP.into_iter().chain(STRIP_FOOT) {
        let (.., message) = strip_tool(&app, tool);
        assert!(!elsewhere(&message), "{tool:?}");
    }
    for row in TOOLS_MENU_ROWS {
        let (_, label, message) = tools_row(&app, row);
        assert!(!message.as_ref().is_some_and(elsewhere), "{label}");
    }
    assert!(
        super::SIDEBAR_TABS[..super::sidebar::STRIP_VIEWS]
            .iter()
            .any(|(_, tab)| *tab == crate::SidebarTab::Walk),
        "walkthroughs hidden in the sidebar's overflow"
    );
    assert!(
        app_menu_head(&app)
            .iter()
            .any(|(.., m)| matches!(m, Message::Project(crate::ProjectMsg::OpenFolderPressed)))
    );
    // Exported from the list of them, once there are any.
    let mut app = reader_app();
    app.sidebar = crate::SidebarTab::Notes;
    assert!(!shows(
        &mut sim_elem(super::sidebar::notes_tab(&app)),
        "Export…"
    ));
    app.proj.notes.push(crate::notes::Note {
        rel: "src/lib.rs".into(),
        symbol: "origin".into(),
        understood: true,
        text: "Where it all starts.".into(),
    });
    assert!(matches!(
        click(sim_elem(super::sidebar::notes_tab(&app)), "Export…").as_slice(),
        [Message::Export(crate::ExportMsg::Start)]
    ));
}

/// The ⋯ menu's rows name the keys that do what they do, on the row and,
/// where the rows are laid on the strip, in their tips — as every other tool
/// does: they named none, as though they had none.
#[test]
fn the_tools_menu_rows_name_their_keys() {
    use super::ToolsRow;
    let keyed = [
        (ToolsRow::ExplainAll, crate::keymap::Action::ExplainAll),
        (ToolsRow::Tutorial, crate::keymap::Action::Tutorial),
    ];
    let mut app = reader_app();
    open_tools_menu(&mut app);
    let size = Size::new(WINDOW.width, app.window_height);
    for (row, action) in keyed {
        let caps = app.keymap.chord(action).caps();
        let mut sim = sim_sized(&app, size);
        let shown = text_at(&mut sim, |t| t == caps, 0);
        assert!(shown.is_some(), "{row:?} does not say {caps}");
    }

    // On the strip: in the tip.
    app.show_tools_menu = false;
    app.window_height = 1000.0;
    assert!(super::tools_on_strip(&app));
    let size = Size::new(WINDOW.width, app.window_height);
    for (row, action) in keyed {
        let at = super::strip_slot_center(&app, super::StripSlot::Row(row)).unwrap();
        let last = super::split_caps(&app.keymap.chord(action).caps())
            .pop()
            .unwrap();
        super::tip::warm_now();
        let mut sim = sim_sized(&app, size);
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        let key = text_at(&mut sim, |t| t == last, 0);
        assert!(key.is_some(), "{row:?}'s tip does not say {last}");
    }
}

/// What only the language server answers waits for it in the context menu:
/// drawn faded and inert while there is none ready — it was offered, and
/// answered with a line in the status bar — while what Clew answers itself
/// stays.
#[test]
fn the_context_menu_waits_for_the_language_server() {
    let mut app = reader_app();
    let menu = |served| crate::ContextMenu {
        pane: 0,
        line: 0,
        col: 0,
        x: 10.0,
        y: 10.0,
        insight: None,
        served,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter: None,
    };
    app.proj.context_menu = Some(menu(false));
    for waits in ["Go to Definition", "Find References", "Call Hierarchy"] {
        let sent = click(sim_of(&app), waits);
        assert!(
            !sent.iter().any(|m| matches!(
                m,
                Message::Hover(HoverMsg::ContextGoto(_)) | Message::Calls(_)
            )),
            "{waits}: {sent:?}"
        );
    }
    let sent = click(sim_of(&app), "Trace Value");
    assert!(
        sent.iter().any(|m| matches!(m, Message::Flow(_))),
        "{sent:?}"
    );
    app.proj.context_menu = Some(menu(true));
    let sent = click(sim_of(&app), "Go to Definition");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Hover(HoverMsg::ContextGoto(_)))),
        "{sent:?}"
    );
    // Each row names the keys that do it in the code, on its own line.
    let trace = app.keymap.chord(crate::keymap::Action::TraceValue).caps();
    for (row, keys) in [("Go to Definition", "F12"), ("Trace Value", trace.as_str())] {
        let mut sim = sim_of(&app);
        let at = |sim: &mut Sim<'_>, t: &str| {
            let t = t.to_string();
            text_at(sim, move |s| s == t, 0)
        };
        let row_at = at(&mut sim, row).unwrap();
        let keys_at = at(&mut sim, keys).unwrap_or_else(|| panic!("{row} names no keys"));
        assert!(
            (row_at.center_y() - keys_at.center_y()).abs() < 2.0,
            "{row}"
        );
        assert!(keys_at.x > row_at.x + row_at.width, "{row}");
    }
}

/// The Set up sheet has its ×, as the first open's does: the same dialog
/// had one shown one way and none the other.
#[test]
fn the_set_up_sheet_has_its_close() {
    let mut app = reader_app();
    let _ = app.update(Message::Project(ProjectMsg::SetupShow(
        crate::app::setup::SetupMode::Manage,
    )));
    // On screen once its look at the project is in, or has run long.
    let _ = app.update(Message::Project(ProjectMsg::SetupReveal(app.setup_seq)));
    assert!(app.setup.is_some());
    let close = crate::ui::heard::gather(&app)
        .into_iter()
        .find(|t| t.title == "Close")
        .expect("its ×");
    assert!(matches!(
        close.message,
        Message::Project(ProjectMsg::SetupClose)
    ));
}

/// With no embedding model, Find by meaning says so in its title and where
/// one is set up: a search showed nothing, its reason flashed in the status
/// bar, and the link beside Build index was Explain All. Under the title
/// goes only what in particular is missing, never a sentence that says the
/// title again.
#[test]
fn find_by_meaning_with_no_model_says_where_to_set_one_up() {
    let mut app = reader_app();
    app.embed_available = false;
    app.embed_missing = "Configure an embedding endpoint in Settings".into();
    let mut sim = sim_elem(super::semantic_tab(&app));
    assert!(
        shows(&mut sim, "No Embedding Model Yet"),
        "why, in the panel"
    );
    assert!(
        !shows(&mut sim, "Configure an embedding endpoint in Settings"),
        "the title said again under it"
    );
    assert!(!shows(&mut sim, "Build index"), "nothing greyed to press");
    drop(sim);
    // A model chosen and not here yet is more than the title says.
    app.embed_missing = "EmbeddingGemma is not downloaded".into();
    let mut sim = sim_elem(super::semantic_tab(&app));
    assert!(shows(&mut sim, "No Embedding Model Yet"));
    assert!(shows(&mut sim, "EmbeddingGemma is not downloaded"));
    drop(sim);
    let sent = click(
        sim_elem(super::semantic_tab(&app)),
        "Set Up Find by Meaning…",
    );
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Settings(crate::SettingsMsg::OpenAt(crate::SettingsPage::Embeddings))
        )),
        "{sent:?}"
    );
}

/// Build index does nothing without notes to build from, and is drawn so,
/// with the step that gets there beside it: it looked ready, and answered
/// in the status bar. With notes and a model it builds.
#[test]
fn build_index_waits_for_notes_and_offers_explain_all() {
    let mut app = reader_app();
    app.llm_available = true;
    app.embed_available = true;
    assert!(app.proj.explain.cache.is_empty());
    let builds = |m: &Message| matches!(m, Message::Semantic(crate::SemanticMsg::BuildIndex));
    let sent = click(sim_elem(super::semantic_tab(&app)), "Build index");
    assert!(!sent.iter().any(builds), "{sent:?}");
    let sent = click(sim_elem(super::semantic_tab(&app)), "Explain All");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Project(crate::ProjectMsg::SetupShow(_)))),
        "{sent:?}"
    );
    let node = crate::explain::Node::File(app.active_viewer().unwrap().abs.clone());
    app.proj.explain.cache.insert(
        node,
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "A note.".into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    let sent = click(sim_elem(super::semantic_tab(&app)), "Build index");
    assert!(sent.iter().any(builds), "{sent:?}");
    // No model to embed with: nothing to build with, and the way to one
    // offered in its place.
    app.embed_available = false;
    let mut sim = sim_elem(super::semantic_tab(&app));
    assert!(!shows(&mut sim, "Build index"));
    assert!(shows(&mut sim, "Set Up Find by Meaning…"));
}

/// H1: a graph dialog keeps its List toggle and its Close in reach in any
/// language: in French at 1100 px the header ran past the dialog's edge,
/// and List and Close were not drawn. Where its line has no room, the
/// map's own controls go on a line under it; where it has, they stay on
/// it.
#[test]
fn a_graph_dialog_keeps_list_and_close_in_french_at_1100() {
    use crate::i18n::{Lang, with_lang};
    let mut app = reader_app();
    app.graph_mode = true;
    let calls = crate::Overlay::ProjectCalls;
    // A text's place as laid out, and what of it shows.
    let placed = |sim: &mut Sim<'_>, want: &'static str| {
        use iced_test::selector::Candidate;
        sim.find(move |c: Candidate<'_>| match c {
            Candidate::Text {
                content,
                bounds,
                visible_bounds,
                ..
            } if content == want => Some((bounds, visible_bounds.unwrap_or_default())),
            _ => None,
        })
        .expect(want)
    };
    let header_at = |app: &App, size: Size, list: &'static str, heat: &'static str| {
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            size,
            super::project_graph_modal(app, calls),
        );
        (placed(&mut sim, list), placed(&mut sim, heat).1)
    };
    // At 1100 px both fit on the title's line; at 900 the French do with
    // the search field squeezed; at 760 they do not.
    for (lang, list, heat, width) in [
        (Lang::Fr, "Liste", "Activité", 760.0),
        (Lang::Fr, "Liste", "Activité", 900.0),
        (Lang::Fr, "Liste", "Activité", 1100.0),
        (Lang::En, "List", "Heat", 1100.0),
    ] {
        let size = Size::new(width, 700.0);
        app.window_width = size.width;
        app.window_height = size.height;
        let ((list_laid, list_at), heat_at) = with_lang(lang, || header_at(&app, size, list, heat));
        // The dialog's inner right edge: the window less its edge and pad.
        let right = size.width - super::GRAPH_MODAL_EDGE - super::MODAL_PAD;
        // List whole, and Close (its padding, the gap, the icon) after it.
        assert!(
            list_at.width >= list_laid.width - 0.5,
            "{lang:?}: List cut: {list_at:?} of {list_laid:?}"
        );
        assert!(
            list_at.x + list_at.width + 8.0 + 4.0 + 32.0 <= right + 0.5,
            "{lang:?}: Close past the edge: {list_at:?}"
        );
        assert!(heat_at.width > 0.0, "{lang:?}: the map's controls dropped");
        if width < 800.0 {
            assert!(
                heat_at.y > list_at.y + 10.0,
                "on its own line: {heat_at:?} {list_at:?}"
            );
        } else {
            assert!(
                (heat_at.y - list_at.y).abs() < 10.0,
                "{lang:?} at {width}: a second line: {heat_at:?} {list_at:?}"
            );
        }
    }
    // With room, the map's controls stay on the title's line.
    let size = Size::new(1600.0, 900.0);
    app.window_width = size.width;
    app.window_height = size.height;
    let ((_, list_at), heat_at) = header_at(&app, size, "List", "Heat");
    assert!(
        (heat_at.y - list_at.y).abs() < 4.0,
        "{heat_at:?} {list_at:?}"
    );
}

/// A map opened with no project says why it is empty, not "Nothing to
/// show." (a project with nothing in it), and nothing of how its calls
/// are known.
#[test]
fn a_map_with_no_project_says_why() {
    let mut app = blank_app();
    app.window_width = WINDOW.width;
    app.window_height = WINDOW.height;
    app.graph_mode = true;
    let calls = crate::Overlay::ProjectCalls;
    assert!(shows(
        &mut sim_elem(super::project_graph_modal(&app, calls)),
        "Open A Project To See Its Graph"
    ));
    assert!(super::calls_drawn(&app).is_none());
}

/// The version is the app's name as written everywhere else: "Clew 0.2.1",
/// not "clew 0.2.1".
#[test]
fn the_version_line_names_clew() {
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Updates,
    )));
    let version = format!("Clew {}", crate::updater::current_version());
    assert!(shows(&mut sim_of(&app), &version), "{version}");
}

/// A streaming answer shows what has settled drawn, and only the paragraph
/// being written as its words: the whole of it was its raw text, `##` and
/// all. What grounded it is shown once it is whole.
#[test]
fn a_streaming_answer_shows_its_settled_blocks_drawn() {
    let mut app = reader_app();
    app.ask_view = crate::AskView::Expanded;
    let settled = "## How it works\n\n";
    let md = format!("{settled}It reads the fi");
    let (answer, _) = app.prepare_segments(settled);
    app.proj.ask_turns.push(crate::app::model::AskTurn {
        stream: 3,
        question: "how?".into(),
        answer_md: md,
        answer,
        settled: settled.len(),
        sources: vec![(
            crate::explain::Node::File(PathBuf::from("/nonexistent/clew-ui-test/src/lib.rs")),
            0.87,
        )],
        streaming: true,
        ..Default::default()
    });
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "It reads the fi▍"));
        assert!(!shows(&mut sim, "## How"), "the heading is drawn as typed");
        assert!(!shows(&mut sim, "Sources"), "sources under half an answer");
    }
    app.proj.ask_turns[0].streaming = false;
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Sources"));
    assert!(!shows(&mut sim, "87%"), "a score read as a grade");
}

/// The diff view shows where each change is and its numbers, not git's raw
/// headers.
#[test]
fn the_diff_view_shows_places_and_numbers_not_git_headers() {
    use crate::git::{DiffKind, DiffLine};
    let mut app = reader_app();
    let line = |kind, text: &str| DiffLine {
        kind,
        text: text.into(),
    };
    app.proj.diff = Some(crate::DiffState::new(
        PathBuf::from("/nonexistent/clew-ui-test/src/lib.rs"),
        "src/lib.rs".into(),
        vec![
            line(DiffKind::Header, "diff --git a/src/lib.rs b/src/lib.rs"),
            line(DiffKind::Header, "index 1a2b3c..4d5e6f 100644"),
            line(DiffKind::Hunk, "@@ -3,1 +3,2 @@ fn line_2() {"),
            line(DiffKind::Context, " fn line_3() {}"),
            line(DiffKind::Add, "+fn added() {}"),
        ],
    ));
    let d = app.proj.diff.as_ref().unwrap();
    let mut sim = sim_elem(super::panes::diff_view(&app, 0, d));
    assert!(shows(&mut sim, "⋯ 2 unchanged lines   fn line_2() {"));
    assert!(shows(&mut sim, "3 3"));
    assert!(!shows(&mut sim, "diff --git"));
    assert!(!shows(&mut sim, "@@"));
}

/// In Time Travel the status bar says only what the banner and the scrubber
/// do not — the revision's length — and the scrubber counts as its slider
/// runs, from the oldest: the hash and "1/3" were said twice, and the count
/// ran down as the slider went up.
#[test]
fn time_travel_says_each_thing_once_and_counts_as_its_slider_runs() {
    let mut app = reader_app();
    let v = app.proj.panes[0].as_ref().unwrap();
    let (abs, rel) = (v.abs.clone(), v.rel.clone());
    let source = "fn a() {}\nfn b() {}\n".to_string();
    let historical = Viewer::new(
        abs.clone(),
        rel.clone(),
        Some("rust"),
        Arc::new(source.clone()),
        crate::highlight::plain_lines(&source),
    );
    let commit = |sha: &str| clew_protocol::HistCommit {
        sha: sha.into(),
        author: "a".into(),
        time: 0,
        subject: "s".into(),
        path: rel.clone(),
    };
    app.proj.time_travel = Some(crate::TimeTravel {
        abs,
        rel: rel.clone(),
        lang: Some("rust"),
        scope: crate::TimeScope::File,
        commits: vec![
            commit("cccccccc1"),
            commit("bbbbbbbb1"),
            commit("aaaaaaaa1"),
        ],
        idx: 0,
        viewer: Some(historical),
        scroll_y: 0.0,
        scroll_x: 0.0,
        caret: None,
        focus_line: None,
        reveal_change: false,
        loading: false,
        generation: app.proj.time_gen,
        session: 0,
        scoped: 0,
        why: std::collections::HashMap::new(),
        why_loading: false,
        why_pending: std::collections::HashSet::new(),
        story: None,
        story_loading: false,
    });
    {
        let mut sim = sim_of(&app);
        // The newest, at the slider's right end: the last of three.
        assert!(shows(&mut sim, "3 / 3"));
        let hashes = {
            let mut n = 0;
            while text_at(&mut sim, |t| t.contains("ccccccc"), n).is_some() {
                n += 1;
            }
            n
        };
        assert_eq!(hashes, 1, "the commit is named once, in the banner");
        assert!(shows(&mut sim, "2 lines"), "the revision's length");
    }
    app.proj.time_travel.as_mut().unwrap().idx = 2;
    let mut sim = sim_of(&app);
    assert!(
        shows(&mut sim, "1 / 3"),
        "the oldest, at the slider's left end"
    );
}

/// The question's field wraps a long question and grows with it, a few
/// lines at most — it was one line that scrolled sideways, its start out of
/// sight — and Enter asks it while Shift+Enter starts a line.
#[test]
fn the_question_field_wraps_and_enter_asks() {
    use iced::keyboard::{self, Key, key::Named};
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    let height_of = |app: &App| {
        let mut sim = sim_of(app);
        let target = sim
            .find(super::ask_input_id())
            .expect("the question's field");
        iced_test::selector::Bounded::visible_bounds(&target)
            .expect("on screen")
            .height
    };
    let one = height_of(&app);
    app.proj.ask_input = "how does the server decide which language server to start for a \
                          file that it has never seen before, and what happens when two match"
        .into();
    app.sync_ask_editor();
    let wrapped = height_of(&app);
    assert!(wrapped > one * 1.5, "one line {one}, wrapped {wrapped}");
    app.proj.ask_input = "line\n".repeat(40);
    app.sync_ask_editor();
    let longest = height_of(&app);
    assert!(longest < one * 8.0, "it grew to {longest}");

    // Enter asks; Shift+Enter starts a line.
    app.proj.ask_input = "why?".into();
    app.sync_ask_editor();
    let mut sim = sim_of(&app);
    sim.click(super::ask_input_id())
        .expect("the question's field");
    let _ = sim.tap_key(Key::Named(Named::Enter));
    let sent = sent_by(sim);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::Submit))),
        "{sent:?}"
    );
    let mut sim = sim_of(&app);
    sim.click(super::ask_input_id())
        .expect("the question's field");
    let shift = keyboard::Modifiers::SHIFT;
    let _ = sim.simulate([
        Event::Keyboard(keyboard::Event::ModifiersChanged(shift)),
        Event::Keyboard(keyboard::Event::KeyPressed {
            key: Key::Named(Named::Enter),
            modified_key: Key::Named(Named::Enter),
            physical_key: keyboard::key::Physical::Unidentified(
                keyboard::key::NativeCode::Unidentified,
            ),
            location: keyboard::Location::Standard,
            modifiers: shift,
            text: Some("\n".into()),
            repeat: false,
        }),
    ]);
    let sent = sent_by(sim);
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::Submit))),
        "{sent:?}"
    );
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Ask(AskMsg::Edit(_)))),
        "{sent:?}"
    );
}

/// The map is the same map whether a node is picked or not, in a window
/// with room for the panel or without: its camera, its turn and where its
/// nodes have settled are kept. With the panel beside it in a row, the map
/// was one widget alone and another inside the row — and began again at
/// every click that picked a node, and every one that put it down.
#[test]
fn the_map_is_kept_as_its_panel_comes_and_goes() {
    use iced::advanced::widget::Tree;
    crate::fonts::load();
    let mut app = reader_app();
    app.graph_mode = true;
    app.proj.overlay = Some(crate::Overlay::ProjectImports);
    app.proj.graph_layout_for = Some(crate::Overlay::ProjectImports);
    let file = PathBuf::from("/nonexistent/clew-ui-test/src/app/mod.rs");
    let main = PathBuf::from("/nonexistent/clew-ui-test/src/main.rs");
    let node = |label: &str, file: &PathBuf, x: f32| crate::graphlayout::LNode {
        label: label.into(),
        file: file.clone(),
        line: 1,
        x,
        y: 0.5,
        weight: 1.0,
        cyclic: false,
        depth: 0.5,
    };
    app.proj.graph_layout = Some(crate::graphlayout::Layout {
        nodes: vec![node("app/mod.rs", &file, 0.3), node("main.rs", &main, 0.7)],
        edges: vec![(1, 0)],
        total: 2,
        origin: Vec::new(),
    });
    let pick = crate::app::model::GraphPick {
        node: 0,
        label: "app/mod.rs".into(),
        file: file.clone(),
        open: Some(Box::new(Message::Graph(GraphMsg::OverlayOpenImports(
            file.clone(),
        )))),
    };
    app.window_width = 1600.0;
    app.window_height = 1000.0;
    fn dialog(app: &App) -> Element<'_, Message> {
        crate::ui::project_graph_modal(app, crate::Overlay::ProjectImports)
    }
    let mut tree = Tree::new(dialog(&app));
    let turn = 1.234;
    assert_eq!(super::graph::map_turns(&mut tree, Some(turn)), [turn]);
    let mut kept = |app: &App, what: &str| {
        tree.diff(dialog(app));
        assert_eq!(
            super::graph::map_turns(&mut tree, None),
            [turn],
            "the map began again {what}"
        );
    };
    app.proj.graph_pick = Some(pick.clone());
    kept(&app, "as its panel came");
    app.proj.graph_pick = None;
    kept(&app, "as its panel went");
    // A window too small for the panel: the row over the map.
    app.window_width = 900.0;
    kept(&app, "as the window lost the room for a panel");
    app.proj.graph_pick = Some(pick);
    kept(&app, "as its row named a node");
    app.window_width = 1600.0;
    kept(&app, "as the window had the room again");
}

/// Alt+drag moves the 3D map in its dialog: the modifier keys reach the
/// map through the dialog's layers, and the drag through what stands over
/// the map — its panel's layer, empty with no node picked.
#[test]
fn alt_drag_moves_the_3d_map_in_its_dialog() {
    use iced::advanced::widget::Tree;
    use iced::advanced::{Layout, Shell, layout};
    crate::fonts::load();
    let mut app = reader_app();
    app.graph_mode = true;
    app.graph_3d = true;
    app.proj.overlay = Some(crate::Overlay::ProjectImports);
    app.proj.graph_layout_for = Some(crate::Overlay::ProjectImports);
    let node = |label: &str, x: f32| crate::graphlayout::LNode {
        label: label.into(),
        file: PathBuf::from(format!("/nonexistent/clew-ui-test/src/{label}")),
        line: 1,
        x,
        y: 0.5,
        weight: 1.0,
        cyclic: false,
        depth: 0.5,
    };
    app.proj.graph_layout = Some(crate::graphlayout::Layout {
        nodes: vec![node("app/mod.rs", 0.3), node("main.rs", 0.7)],
        edges: vec![(1, 0)],
        total: 2,
        origin: Vec::new(),
    });
    let size = Size::new(1600.0, 1000.0);
    app.window_width = size.width;
    app.window_height = size.height;
    let renderer = renderer();
    let mut dialog = crate::ui::project_graph_modal(&app, crate::Overlay::ProjectImports);
    let mut tree = Tree::new(&dialog);
    let laid =
        dialog
            .as_widget_mut()
            .layout(&mut tree, &renderer, &layout::Limits::new(Size::ZERO, size));
    // In the middle of the dialog, which the map fills under its header.
    let from = Point::new(size.width / 2.0, size.height / 2.0 + 60.0);
    let to = Point::new(from.x + 40.0, from.y - 25.0);
    let drag = [
        (
            Event::Keyboard(keyboard::Event::ModifiersChanged(keyboard::Modifiers::ALT)),
            from,
        ),
        (
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
            from,
        ),
        (Event::Mouse(mouse::Event::CursorMoved { position: to }), to),
        (
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            to,
        ),
    ];
    let mut sent: Vec<Message> = Vec::new();
    for (event, at) in drag {
        let mut shell = Shell::new(&mut sent);
        dialog.as_widget_mut().update(
            &mut tree,
            &event,
            Layout::new(&laid),
            mouse::Cursor::Available(at),
            &renderer,
            &mut clipboard::Null,
            &mut shell,
            &Rectangle::with_size(size),
        );
    }
    assert_eq!(
        super::graph::map_moves(&tree),
        [Vector::new(40.0, -25.0)],
        "the map did not move with the hand"
    );
    assert!(sent.is_empty(), "moving the map said {sent:?}");
}

/// The node picked on a map is said beside it, in a panel — its name, its
/// place, what it is linked with, and the way into its code — and the
/// dialog is as large as the window allows, not 760 wide in any window. In
/// a window too small for the map and a panel, it is said in a row over
/// the map: its name, its place, Open.
#[test]
fn a_picked_node_is_said_beside_the_map_which_fills_the_window() {
    crate::fonts::load();
    let mut app = reader_app();
    app.graph_mode = true;
    app.proj.overlay = Some(crate::Overlay::ProjectImports);
    app.proj.graph_layout_for = Some(crate::Overlay::ProjectImports);
    let file = PathBuf::from("/nonexistent/clew-ui-test/src/app/mod.rs");
    let node = |label: &str, file: &PathBuf, x: f32| crate::graphlayout::LNode {
        label: label.into(),
        file: file.clone(),
        line: 1,
        x,
        y: 0.5,
        weight: 1.0,
        cyclic: false,
        depth: 0.5,
    };
    let main = PathBuf::from("/nonexistent/clew-ui-test/src/main.rs");
    app.proj.graph_layout = Some(crate::graphlayout::Layout {
        nodes: vec![node("app/mod.rs", &file, 0.3), node("main.rs", &main, 0.7)],
        // `main.rs` imports `app/mod.rs`.
        edges: vec![(1, 0)],
        total: 2,
        origin: Vec::new(),
    });
    app.proj.graph_pick = Some(crate::app::model::GraphPick {
        node: 0,
        label: "app/mod.rs".into(),
        file: file.clone(),
        open: Some(Box::new(Message::Graph(GraphMsg::OverlayOpenImports(
            file.clone(),
        )))),
    });
    let opens = |sent: &[Message]| {
        sent.iter()
            .any(|m| matches!(m, Message::Graph(GraphMsg::OverlayOpenImports(f)) if *f == file))
    };
    let size = Size::new(1600.0, 1000.0);
    app.window_width = size.width;
    app.window_height = size.height;
    {
        let view = || sim_sized(&app, size);
        assert!(shows(&mut view(), "app/mod.rs"));
        // Its folder: its name is the node's own.
        assert!(shows(&mut view(), "src/app"), "its place");
        assert!(!shows(&mut view(), "src/app/mod.rs"), "its name twice");
        assert!(shows(&mut view(), "IMPORTED BY"), "what imports it");
        assert!(shows(&mut view(), "main.rs"));
        assert!(!shows(&mut view(), "IMPORTS"), "it imports nothing");
        let open = text_at(&mut view(), |t| t == "Open code", 0).expect("Open code");
        assert!(
            open.x + open.width > size.width / 2.0 + 760.0 / 2.0,
            "the dialog is no wider than before: Open code ends at {}",
            open.x + open.width
        );
        let sent = click(view(), "Open code");
        assert!(opens(&sent), "{sent:?}");
        // The file that imports it is picked from its row, and the
        // camera sent to it.
        let sent = click(view(), "main.rs");
        assert!(
            sent.iter().any(|m| matches!(
                m,
                Message::Graph(GraphMsg::GoTo(p)) if p.label == "main.rs"
            )),
            "{sent:?}"
        );
    }
    // What Explain All wrote of the file is under its name.
    let about = "The app's state, and how a message changes it.";
    assert!(!shows(&mut sim_sized(&app, size), about));
    app.explain_cache_mut().insert(
        crate::explain::Node::File(file.clone()),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: about.into(),
            prompt_hash: 1,
            detail: None,
            basis: None,
        },
    );
    assert!(shows(&mut sim_sized(&app, size), about));
    let size = Size::new(900.0, 700.0);
    app.window_width = size.width;
    app.window_height = size.height;
    let view = || sim_sized(&app, size);
    assert!(shows(&mut view(), "app/mod.rs"));
    assert!(shows(&mut view(), "src/app"), "its place");
    assert!(!shows(&mut view(), "IMPORTED BY"), "no panel");
    let sent = click(view(), "Open");
    assert!(opens(&sent), "{sent:?}");
}

/// L9: what a language's server says in the status bar opens the page that
/// lists the servers — where what it says to do ("…, or choose where it
/// is") is done — and says so where the pointer rests. With no server to
/// speak of, the language's name opens nothing.
#[test]
fn a_servers_state_in_the_status_bar_opens_its_settings_page() {
    let mut app = reader_app();
    let click_status = |app: &App| {
        let mut sim = sim_of(app);
        let bounds = text_at(&mut sim, |t| t.starts_with("Rust"), 0)
            .expect("the file's language is in the status bar");
        sim.point_at(bounds.center());
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
    };
    let opens = |sent: &[Message]| {
        sent.iter().any(|m| {
            matches!(
                m,
                Message::Settings(crate::SettingsMsg::OpenAt(crate::SettingsPage::Languages))
            )
        })
    };
    let sent = click_status(&app);
    assert!(!opens(&sent), "a language with no server opened: {sent:?}");
    app.proj.link.lsp.insert(
        "rust".into(),
        crate::LspSlot::Unsupported(
            "'rust-analyzer' not found on PATH — install its toolchain, or choose where it is"
                .into(),
        ),
    );
    let sent = click_status(&app);
    assert!(opens(&sent), "{sent:?}");
}

/// L9: a provider of the user's own has no defaults for its empty fields to
/// stand for: they say what goes in them. Another provider's say what a
/// blank one means.
#[test]
fn a_custom_providers_fields_say_what_goes_in_them() {
    use crate::llm::Provider;
    let (model, endpoint) = super::connect::model_field_hints(Provider::Custom);
    assert_eq!(model, "The model's name, e.g. llama3.1");
    assert_eq!(endpoint, "Its endpoint, e.g. http://localhost:11434/v1");
    for provider in [Provider::Anthropic, Provider::OpenAI] {
        assert_eq!(
            super::connect::model_field_hints(provider),
            (provider.default_model(), provider.default_base_url())
        );
    }
}

/// L11: a heading in an answer, an explanation or a note stands a notch
/// over the prose it heads, as a chat's do. At iced's document scale an
/// answer's "## How it is used" was set at nearly twice its text in a card;
/// a markdown file read as a document keeps that scale.
#[test]
fn a_heading_in_prose_stands_a_notch_over_its_text() {
    use iced::advanced::{layout, widget::Tree};
    crate::fonts::load();
    let renderer = renderer();
    // How tall `md`, one line of it, is laid out with `settings`.
    let height = |md: &str, settings: iced::widget::markdown::Settings| {
        let items: Vec<iced::widget::markdown::Item> = iced::widget::markdown::parse(md).collect();
        let mut element: Element<'_, Message> = iced::widget::markdown::view(&items, settings)
            .map(|url| Message::Content(ContentMsg::OpenLink(url.to_string())));
        let mut tree = Tree::new(element.as_widget());
        let limits = layout::Limits::new(Size::ZERO, Size::new(800.0, 10_000.0));
        element
            .as_widget_mut()
            .layout(&mut tree, &renderer, &limits)
            .size()
            .height
    };
    let ratio = |settings: fn() -> iced::widget::markdown::Settings| {
        height("## How it is used", settings()) / height("The toolbar draws the field.", settings())
    };
    let prose = ratio(crate::theme::markdown_settings);
    assert!(
        prose > 1.05 && prose < 1.3,
        "a prose heading is {prose}× its text"
    );
    let document =
        ratio(|| crate::theme::document_markdown_settings_at(crate::theme::DOCUMENT_SIZE));
    assert!(
        document > 1.5,
        "a document's heading is {document}× its text"
    );
}

/// L12: what the Connect form says is wrong stands beside Connect, after
/// the fields: above them, it pushed the whole form down as it came.
#[test]
fn the_connect_forms_error_stands_beside_connect() {
    let app = reader_app();
    let form = crate::ConnectUi::default();
    let place = |error: Option<&str>, label: &'static str| {
        let mut sim = sim_elem(super::connect::connect_picker(&app, &form, error));
        text_at(&mut sim, move |t| t == label, 0)
            .unwrap_or_else(|| panic!("{label:?} is not on screen"))
    };
    let why = "Host and user are required.";
    assert_eq!(
        place(None, "Name (optional)").y,
        place(Some(why), "Name (optional)").y,
        "the form moved down for the error"
    );
    let said = place(Some(why), "Host and user are required.");
    let connect = place(Some(why), "Connect");
    let mut sim = sim_elem(super::connect::connect_picker(&app, &form, Some(why)));
    assert!(
        text_at(&mut sim, move |t| t == why, 1).is_none(),
        "the error is said twice"
    );
    assert!(
        (said.center_y() - connect.center_y()).abs() < 2.0,
        "{said:?} is not beside {connect:?}"
    );
    assert!(
        said.x + said.width <= connect.x,
        "{said:?} runs into {connect:?}"
    );
}

/// Reads the bounds of the scrollable `target`.
struct ScrollBoundsProbe {
    target: Id,
    found: Option<Rectangle>,
}

impl Operation for ScrollBoundsProbe {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _content_bounds: Rectangle,
        _translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        if id == Some(&self.target) {
            self.found = Some(bounds);
        }
    }
}

/// L14: the find bar stands over the code in a row of its own, and the
/// code starts under it: floated over the code, it hid the lines under it
/// — the file's first ones, and a match scrolled to the top of the view.
/// Its options are there, each saying what it is.
#[test]
fn the_find_bar_hides_no_code() {
    let mut app = reader_app();
    let mut renderer = renderer();
    let mut code_top = |app: &App| {
        let mut ui =
            UserInterface::build(super::view(app), WINDOW, Cache::default(), &mut renderer);
        let mut probe = ScrollBoundsProbe {
            target: super::code_scroll_id(0),
            found: None,
        };
        ui.operate(&renderer, &mut black_box(&mut probe));
        probe.found.expect("the code view is on screen").y
    };
    let closed = code_top(&app);
    app.proj.find.open = true;
    let opened = code_top(&app);
    let mut sim = sim_of(&app);
    let bar = text_at(&mut sim, |t| t == "Aa", 0).expect("Match case is on the bar");
    assert!(
        bar.y + bar.height <= opened,
        "the bar {bar:?} is over the code, which starts at {opened}"
    );
    assert!(opened > closed, "the code did not make room for the bar");
    assert!(shows(&mut sim, "W"));
    assert!(shows(&mut sim, ".*"));
    // Each option a click away.
    let sent = click(sim_of(&app), ".*");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Editor(EditorMsg::FindToggle(crate::SearchOpt::Regex))
        )),
        "{sent:?}"
    );
}

/// L15: the top bar's search field says what it searches, cut to the room
/// it has with an ellipsis: clipped at its edge, it stopped mid-word.
#[test]
fn the_search_fields_words_end_in_an_ellipsis_when_cut() {
    let label = "Search files, symbols and commands";
    let shown = |width: f32| {
        let mut app = reader_app();
        app.window_width = width;
        let mut sim = sim_sized(&app, Size::new(width, WINDOW.height));
        let found = std::sync::Arc::new(std::sync::Mutex::new(None));
        let into = found.clone();
        let _ = sim.find(move |c: iced_test::selector::Candidate<'_>| match c {
            iced_test::selector::Candidate::Text { content, .. }
                if content.starts_with("Search") =>
            {
                *into.lock().unwrap() = Some(content.to_string());
                Some(())
            }
            _ => None,
        });
        let shown = found.lock().unwrap().clone();
        shown.expect("the search field says what it searches")
    };
    assert_eq!(shown(WINDOW.width), label, "whole, where it fits");
    // A window whose field is too narrow for the words — found from the
    // field's own geometry, which is the platform's: the macOS bar has its
    // window buttons at the left and nothing at the right, and at 640 its
    // field still held the whole sentence.
    let narrow_window = (300..=WINDOW.width as u32)
        .step_by(10)
        .map(|w| w as f32)
        .find(|&w| {
            let mut app = reader_app();
            app.window_width = w;
            super::toolbar::search_field_rect(&app).width >= 200.0
        })
        .expect("a window with a 200 px field");
    let narrow = shown(narrow_window);
    assert!(narrow.ends_with('…'), "{narrow:?}");
    assert!(
        label.starts_with(narrow.trim_end_matches('…')),
        "{narrow:?}"
    );
}

/// L17: the Docs view with nothing in it offers to look again, not to
/// rebuild what was never built.
#[test]
fn an_empty_docs_view_offers_to_look_again() {
    let mut app = reader_app();
    app.proj.docs.files.clear();
    app.proj.docs.generation = 0;
    assert!(!app.docs_loading(), "precondition");
    {
        let mut sim = sim_elem(super::docs_stats::docs_tab(&app));
        assert!(shows(&mut sim, "No Documentation"));
        assert!(!shows(&mut sim, "Rebuild"));
    }
    assert!(matches!(
        click(sim_elem(super::docs_stats::docs_tab(&app)), "Scan again").as_slice(),
        [Message::Docs(DocsMsg::Refresh)]
    ));
    // A build that came back empty says so, not "No Documentation" again.
    app.proj.docs.generation = 1;
    let mut sim = sim_elem(super::docs_stats::docs_tab(&app));
    assert!(shows(&mut sim, "Nothing Documented"));
    assert!(shows(&mut sim, "Scan again"));
}

/// M10 (round 6): working without clew-server, the Docs view and the
/// Glossary said "No Documentation" / "No Terms Yet" on a documented project
/// and offered a Look again that did nothing. They say what they need and
/// why it is missing.
#[test]
fn docs_without_their_server_say_what_they_need() {
    let mut app = reader_app();
    app.proj.docs.files.clear();
    app.explain_cache_mut().clear();
    let why =
        "No clew-server binary was found beside Clew or on PATH, so Clew is working without it.";
    app.handshake_failure = Some(why.into());
    {
        let mut sim = sim_elem(super::docs_stats::docs_tab(&app));
        assert!(shows(&mut sim, "API Docs Need clew-server"));
        assert!(shows(&mut sim, why));
        assert!(!shows(&mut sim, "Scan again"));
    }
    let _ = app.update(Message::Glossary(GlossaryMsg::Open));
    let on_page = |app: &App, shown: &str| sim_of(app).find(shown).is_ok();
    assert!(on_page(&app, "The Glossary Needs clew-server"));
    assert!(on_page(&app, why));
    assert!(!on_page(&app, "Scan again"));
}

/// L21: the View menu's row that is inert — blocks, with no function
/// explained — says why where the pointer rests.
#[test]
fn the_view_menus_inert_row_says_why() {
    let mut app = reader_app();
    app.show_view_menu = true;
    let mut sim = sim_of(&app);
    let row = text_at(&mut sim, |t| t == "Explanation in blocks", 0).expect("the row");
    let why = "Explain a function to read its explanation in blocks";
    assert!(!shows(&mut sim, why), "said before the pointer rests on it");
    super::tip::warm_now();
    let mut sim = sim_of(&app);
    sim.point_at(row.center());
    let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
        position: row.center(),
    })]);
    assert!(shows(&mut sim, why));
    // A row that does something says nothing of the kind.
    let minimap = text_at(&mut sim_of(&app), |t| t == "Minimap", 0).expect("the row");
    super::tip::warm_now();
    let mut sim = sim_of(&app);
    sim.point_at(minimap.center());
    let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
        position: minimap.center(),
    })]);
    assert!(!shows(&mut sim, why));
}

/// The header's folder tag is cut short with "…" where the tools leave
/// it too little room — never clipped under them mid-word ("test" for
/// "tests", in French, whose tools were longer) — and not to a stub
/// ("…op").
#[test]
fn the_headers_folder_is_cut_with_an_ellipsis_not_clipped() {
    use crate::i18n::{Lang, with_lang};
    with_lang(Lang::Fr, || {
        let mut app = reader_app();
        app.show_left_sidebar = true;
        app.show_right_panel = true;
        app.proj.panes[0].as_mut().unwrap().rel = "tests/integration/test_pricing.py".into();
        for width in (760..=1280).rev().step_by(20) {
            app.window_width = width as f32;
            let mut sim = sim_of(&app);
            let tools = super::file_tools_rect(&app).expect("the header's tools");
            let full = text_at(&mut sim, |t| t == "tests/integration", 0);
            let elided = text_at(
                &mut sim,
                |t| {
                    t.strip_prefix('…')
                        .is_some_and(|rest| "tests/integration".ends_with(rest))
                },
                0,
            );
            if let Some(cut) = elided {
                assert!(cut.width >= 60.0, "{width}: the folder cut to {cut:?}");
            }
            let Some(folder) = full.or(elided) else {
                continue;
            };
            assert!(
                folder.x + folder.width <= tools.x,
                "{width}: the folder {folder:?} runs under the tools at {}",
                tools.x
            );
        }
    });
}

/// The welcome screen offers the folders opened here before, newest
/// first, each opened again in a click: every return to a project went
/// through the folder dialog. A remote host's welcome has none of them.
#[test]
fn the_welcome_screen_offers_recent_folders() {
    let mut app = blank_app();
    assert!(
        !shows(&mut sim_of(&app), "RECENT"),
        "none yet: nothing said"
    );
    let dir = crate::app::tests::test_dir("ui-recent-folder");
    let shop = dir.join("teashop");
    std::fs::create_dir_all(&shop).unwrap();
    app.recent_folders = vec![shop.clone()];
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "RECENT"));
    assert!(shows(&mut sim, "teashop"));
    drop(sim);
    let sent = click(sim_of(&app), "teashop");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Project(ProjectMsg::FolderPicked(Some(p))) if *p == shop
        )),
        "{sent:?}"
    );

    // L1: a place longer than the row is cut from its middle, its end —
    // what tells two folders apart — kept; cut at its end, that was lost.
    let deep = dir
        .join("a_rather_long_folder_name_for_the_place")
        .join("and_another_one_below_it")
        .join("scratchpad")
        .join("r17");
    let shop2 = deep.join("teashop");
    std::fs::create_dir_all(&shop2).unwrap();
    app.recent_folders = vec![shop2.clone()];
    let (_, place) = crate::app::recent::said(&shop2);
    let mut sim = sim_of(&app);
    assert!(!shows(&mut sim, &place), "whole, past the row's end");
    let cut = text_at(
        &mut sim,
        |t| t.contains('…') && t.ends_with("scratchpad/r17"),
        0,
    );
    assert!(cut.is_some(), "cut from its middle, its end kept");
    drop(sim);
    // And taken off the list by its ×.
    let sent = click_right_of(
        || sim_of(&app),
        "teashop",
        |m| matches!(m, Message::Project(ProjectMsg::ForgetRecent(_))),
    );
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Project(ProjectMsg::ForgetRecent(p)) if *p == shop2
        )),
        "{sent:?}"
    );
    let _ = app.update(Message::Project(ProjectMsg::ForgetRecent(shop2)));
    assert!(app.recent_folders.is_empty());
    assert!(!shows(&mut sim_of(&app), "RECENT"));
}

/// M1: with a folder open, the folders opened before are still a click
/// away — under Open Folder… in the app menu, and in the command bar —
/// and the folder open can be closed, back to the welcome screen. The
/// welcome screen alone offered them, and only before a folder was open.
/// The app menu in a window tall enough for all of it.
fn tall_menu(app: &App) -> Sim<'_> {
    iced_test::Simulator::with_size(
        Default::default(),
        Size::new(1440.0, 4000.0),
        super::app_menu(app),
    )
}

#[test]
fn recent_folders_and_close_folder_are_in_the_app_menu() {
    let mut app = reader_app();
    // Tall enough for the whole menu: Close Folder is at its end.
    app.window_height = 4000.0;
    let dir = crate::app::tests::test_dir("ui-recent-menu");
    let shop = dir.join("teashop");
    std::fs::create_dir_all(&shop).unwrap();
    let open = app.proj.project.as_ref().unwrap().root.clone();
    app.recent_folders = vec![open.clone(), shop.clone()];
    let mut sim = tall_menu(&app);
    assert!(shows(&mut sim, "Open Recent"));
    assert!(shows(&mut sim, "Close Folder"));
    drop(sim);
    // The folder open is not offered again.
    let rows = super::app_menu_recent(&app);
    assert_eq!(
        rows.len(),
        1,
        "{:?}",
        rows.iter().map(|r| &r.0).collect::<Vec<_>>()
    );
    let sent = click(tall_menu(&app), "teashop");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Project(ProjectMsg::FolderPicked(Some(p))) if *p == shop
        )),
        "{sent:?}"
    );
    assert!(super::closes_app_menu(&sent[0]));
    // In the command bar too.
    app.proj.finder.open = true;
    app.proj.finder.query = ">recent".into();
    app.refresh_palette();
    assert!(shows(&mut sim_of(&app), "Open Recent: teashop"));
    app.proj.finder.query = ">close folder".into();
    app.refresh_palette();
    assert!(shows(&mut sim_of(&app), "Close Folder"));
    app.proj.finder.open = false;
    // Closed: back to the welcome screen, its recent folders offered.
    let _ = app.update(Message::Project(ProjectMsg::CloseFolder));
    assert!(app.proj.project.is_none());
    assert_eq!(app.status, "Folder closed");
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "RECENT"));
    assert!(shows(&mut sim, "teashop"));
    drop(sim);
    // With no folder open, there is none to close.
    assert!(!shows(&mut tall_menu(&app), "Close Folder"));
}

/// The header's tools are their glyphs at every width, their names in
/// their tooltips, and the file's name never gives way to them: they said
/// their names where a name was short and gave them up where it was long
/// ("test_pricing.py" showed ✦ ⤫ ⟲ ◷ where "pricing.py" showed words).
#[test]
fn the_header_tools_are_glyphs_at_every_width() {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.show_right_panel = true;
    app.proj.panes[0].as_mut().unwrap().rel = "tests/test_pricing.py".into();
    for width in (760..=1440).rev().step_by(40) {
        app.window_width = width as f32;
        let mut sim = sim_of(&app);
        for word in ["Skim", "Diff", "Time Travel", "View"] {
            assert!(!shows(&mut sim, word), "{width}: {word} as a word");
        }
        assert!(
            text_at(&mut sim, |t| t == "test_pricing.py", 0).is_some(),
            "{width}: the name cut for the tools"
        );
    }
}

/// A file's card has no way to a function's calls: the margin's Calls tab
/// follows the function the caret is in, and from a file's card — a
/// README's, a schema's — it said only to move the cursor into one.
#[test]
fn a_files_card_offers_no_calls() {
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.explain.cache.insert(
        crate::explain::Node::File(abs.clone()),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "What the whole file is for.".into(),
            prompt_hash: crate::incremental::content_hash(b"test"),
            detail: None,
            basis: None,
        },
    );
    app.proj.explain.view = Some(crate::explain::Node::File(abs));
    let mut sim = sim_of(&app);
    // The card is up — its History — and has no Calls (the margin's tabs
    // are glyphs, the shown one Explanations).
    assert!(
        text_at(&mut sim, |t| t == "History", 0).is_some(),
        "the card's History"
    );
    assert!(
        text_at(&mut sim, |t| t == "Calls", 0).is_none(),
        "no Calls on the card"
    );
}

/// M7: an outline row's understood circle and note pencil say what they do
/// where the pointer rests, as All notes' do — here, where they are first
/// seen, they said nothing.
#[test]
fn an_outline_rows_circle_and_pencil_say_what_they_do() {
    let mut app = reader_app();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![clew_protocol::Symbol {
        name: "OutOfStock".into(),
        kind: "class".into(),
        line: 1,
        end_line: 4,
    }];
    let rests_on = |from_name: f32, said: &str| {
        super::tip::warm_now();
        let mut sim = sim_elem(super::outline_content(&app));
        let name = text_at(&mut sim, |t| t == "OutOfStock", 0).expect("the row");
        let at = Point::new(name.x + from_name, name.center_y());
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        shows(&mut sim, said)
    };
    // The circle, somewhere left of the name; the pencil at the row's end.
    assert!(
        (8..120)
            .step_by(4)
            .any(|dx| rests_on(-(dx as f32), "Mark understood")),
        "the circle says nothing"
    );
    // The pencil at the row's end, by the panel's right edge (1024 wide).
    let name_x = {
        let mut sim = sim_elem(super::outline_content(&app));
        text_at(&mut sim, |t| t == "OutOfStock", 0)
            .expect("the row")
            .x
    };
    assert!(
        (980..1022)
            .step_by(3)
            .any(|x| rests_on(x as f32 - name_x, "Add a note")),
        "the pencil says nothing"
    );
}

/// Two classes' `__init__` are two rows with notes of their own: each
/// row's understood mark is kept under its class, not shared — marking one
/// marked both.
#[test]
fn each_init_in_the_outline_has_a_note_of_its_own() {
    let mut app = reader_app();
    let symbol = |name: &str, kind: &str, line: usize, end_line: usize| clew_protocol::Symbol {
        name: name.into(),
        kind: kind.into(),
        line,
        end_line,
    };
    app.proj.panes[0].as_mut().unwrap().symbols = vec![
        symbol("OutOfStock", "class", 1, 4),
        symbol("__init__", "method", 2, 4),
        symbol("Inventory", "class", 6, 12),
        symbol("__init__", "method", 7, 9),
    ];
    let toggled = |nth: usize| {
        click_left_of(
            || sim_elem(super::outline_content(&app)),
            "__init__",
            nth,
            |m| matches!(m, Message::Reading(ReadingMsg::NoteToggleUnderstood { .. })),
        )
        .into_iter()
        .find_map(|m| match m {
            Message::Reading(ReadingMsg::NoteToggleUnderstood { symbol, .. }) => Some(symbol),
            _ => None,
        })
    };
    assert_eq!(toggled(0).as_deref(), Some("OutOfStock.__init__"));
    assert_eq!(toggled(1).as_deref(), Some("Inventory.__init__"));
}

/// A Rust file's outline heads each `impl` block's items with what the
/// block says — `fmt` was nobody's, and two `new`s one name twice — and
/// every row stands in as deep as what holds it: a method under its
/// `impl`, a module's items under the module. A block's row jumps to its
/// line, and the outline's follow counts it.
#[test]
fn a_rust_outline_heads_each_impl_blocks_items() {
    let mut app = reader_app();
    let src = "struct Point;\n\
               impl Point {\n    fn new() -> Self { Point }\n}\n\
               impl std::fmt::Display for Point {\n    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {\n        Ok(())\n    }\n}\n\
               mod tests {\n    fn check() {}\n}\n";
    {
        let v = app.proj.panes[0].as_mut().unwrap();
        v.lang_key = Some("rust");
        v.source = std::sync::Arc::new(src.to_string());
        v.symbols = crate::outline::extract(src, "rust");
    }
    let mut sim = sim_elem(super::outline_content(&app));
    for said in ["Display for Point", "new", "fmt", "check"] {
        assert!(shows(&mut sim, said), "{said}");
    }
    // The struct, then its `impl Point` block's row: its kind says impl.
    let x = |sim: &mut _, name: &str| text_at(sim, |t| t == name, 0).unwrap().x;
    let point = x(&mut sim, "Point");
    let block = text_at(&mut sim, |t| t == "Point", 1)
        .expect("the impl Point row")
        .x;
    let method = x(&mut sim, "new");
    let module = x(&mut sim, "tests");
    let inside = x(&mut sim, "check");
    assert!(
        (block - point).abs() < 0.5,
        "a block at the top level: {block} / {point}"
    );
    assert!(
        method > point + 8.0,
        "a method under its impl: {method} / {point}"
    );
    assert!(
        inside > module + 8.0,
        "a module's item under it: {inside} / {module}"
    );
    drop(sim);
    // The block's row jumps to its line.
    let msgs = click_left_of(
        || sim_elem(super::outline_content(&app)),
        "Display for Point",
        0,
        |m| matches!(m, Message::Editor(EditorMsg::OutlineJump(_))),
    );
    assert!(
        msgs.iter()
            .any(|m| matches!(m, Message::Editor(EditorMsg::OutlineJump(5)))),
        "{msgs:?}"
    );
    // The follow counts the two block rows above `fmt`: Point, impl Point,
    // new, impl Display, then fmt.
    let v = app.active_viewer().unwrap();
    let y = app.outline_offset(v, "fmt", 0).expect("fmt in the outline");
    assert!((y - 4.0 * 28.0).abs() < 0.5, "{y}");
}

/// A setting whose value is words — the interpreter in use — has them on
/// its label's line, not 7 above it.
#[test]
fn a_fields_words_sit_on_its_labels_line() {
    let mut sim = sim_elem(super::form::field_text(
        "In use",
        None,
        iced::widget::text("Chosen by the language server").size(super::ts::BASE),
    ));
    let label = text_at(&mut sim, |t| t == "In use", 0).expect("the label");
    let value = text_at(&mut sim, |t| t == "Chosen by the language server", 0).expect("the value");
    assert!(
        (label.center_y() - value.center_y()).abs() <= 1.5,
        "label {label:?}, value {value:?}"
    );
}

/// A field whose control starts with a checkbox or a line of chips has
/// their words on its label's line: "Features" sat 7 below "All features
/// of all packages", "Build tags" 4 below its first tag.
#[test]
fn a_fields_checkbox_and_chips_sit_on_its_labels_line() {
    let app = reader_app();
    let level = |sim: &mut Sim<'_>, label: &str, value: &str| {
        let l = text_at(sim, |t| t == label, 0).expect("the label");
        let v = text_at(sim, |t| t == value, 0).expect("the value");
        assert!(
            (l.center_y() - v.center_y()).abs() <= 1.5,
            "{label} {l:?}, {value} {v:?}"
        );
    };
    let rust = clew_protocol::RustOptions {
        packages: vec![clew_protocol::CargoPackage {
            name: "salvo".into(),
            root: true,
            features: vec!["acme".into()],
            default: Vec::new(),
        }],
        targets: Vec::new(),
        project_sets: Vec::new(),
    };
    let mut sim = sim_elem(super::connect::rust_block(&app, Some(&rust)));
    level(&mut sim, "Features", "All features of all packages");
    let go = clew_protocol::GoOptions {
        tags: vec!["integration".into()],
        ..Default::default()
    };
    let mut sim = sim_elem(super::connect::go_block(&app, Some(&go)));
    level(&mut sim, "Build tags", "integration");
    let mut sim = sim_elem(super::connect::go_block(&app, None));
    level(&mut sim, "Build tags", "No build tags in this project.");
}

/// A file's card keeps its actions where they are while its history is
/// read: "History" turned into the date once it came, and the longer date
/// sent "Ask" on to a second line, and back on the next file: a flash at
/// every file opened.
#[test]
fn a_file_cards_actions_stay_put_when_its_date_comes() {
    let mut app = reader_app();
    let abs = app.active_viewer().unwrap().abs.clone();
    app.show_right_panel = true;
    app.margin_tab = crate::MarginTab::Notes;
    app.active_viewer_mut().unwrap().caret = Some((0, 0));
    app.proj.explain.view = Some(crate::explain::Node::File(abs));
    let ask_at = |app: &App| {
        let mut sim = sim_of(app);
        text_at(&mut sim, |t| t == "Ask", 0).expect("the card's Ask")
    };
    let before = ask_at(&app);
    let line = |time: i64| clew_protocol::BlameLine {
        commit: "a".repeat(40),
        author: "Ada".into(),
        time,
        summary: "Read lines lazily".into(),
        uncommitted: false,
    };
    // A date of the widest kind: another year, a two-figure day.
    app.proj.panes[0].as_mut().unwrap().git = Some(Arc::new(clew_protocol::GitInfo {
        blame: vec![line(1_701_302_400); 400],
        status: Vec::new(),
        deleted_at: Default::default(),
    }));
    let after = ask_at(&app);
    assert_eq!((before.x, before.y), (after.x, after.y));
}

/// The find bar's ‹ and › go to the matches while there are some, and do
/// nothing while there are none — in grey then, as they were always drawn,
/// so that with 16 matches they looked switched off.
#[test]
fn the_find_bars_arrows_step_only_through_matches() {
    let mut app = reader_app();
    app.proj.find.open = true;
    app.proj.find.query = "value".into();
    let click_prev = |app: &App| {
        let mut sim = sim_elem(super::panes::find_bar(app));
        let count = text_at(&mut sim, |t| t.contains('/'), 0).expect("the count");
        // Past the count's 46 and the row's 6: the first arrow.
        let at = Point::new(count.x + 46.0 + 6.0 + 13.0, count.center_y());
        sim.point_at(at);
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
            .into_iter()
            .filter(|m| matches!(m, Message::Editor(EditorMsg::FindStep(_))))
            .count()
    };
    assert_eq!(click_prev(&app), 0, "no match to go to");
    app.proj.find.matches = vec![(0, 18, 23), (1, 18, 23)];
    assert_eq!(click_prev(&app), 1, "a match to go to");
}

/// An import list's row names the file's folder; a file at the project's
/// root has none to name, and shows none — not a stray ".".
#[test]
fn a_root_files_import_row_names_no_folder() {
    let app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let row = |rel: &str| super::memo::RankedFile {
        path: root.join(rel),
        fan_in: 1,
        fan_out: 2,
    };
    let said = || "imported by 1".to_string();
    let mut sim = sim_elem(super::graph::import_file_row(&app, &row("main.py"), said()));
    assert!(shows(&mut sim, "main.py"));
    // Its count in words, at its end: "←1 →2" left the reader to guess
    // which way each arrow pointed.
    assert!(shows(&mut sim, "imported by 1"));
    assert!(
        text_at(&mut sim, |t| t.trim() == ".", 0).is_none(),
        "no folder for a root file"
    );
    let mut sim = sim_elem(super::graph::import_file_row(
        &app,
        &row("shop/cart.py"),
        said(),
    ));
    assert!(shows(&mut sim, "shop"), "a nested file's folder is named");
}

/// The header's file tools say what they do where the pointer rests:
/// Explain that it asks the AI; the others, their glyphs alone, their
/// names over what they do — Skim what it folds, Diff what it compares
/// with, Time Travel where it goes.
#[test]
fn the_file_tools_say_what_they_do() {
    let mut app = reader_app();
    app.window_width = WINDOW.width;
    for (nth, name, says) in [
        (
            0,
            None,
            "Explain this file with AI (an AI call for each part not yet explained)",
        ),
        (1, Some("Skim"), "Fold every body to its signature"),
        (2, Some("Diff"), "Changes since the last commit"),
        (
            3,
            Some("Time Travel"),
            "Step back through the file's history",
        ),
    ] {
        let at = super::file_tool_rect(&app, nth).expect("the header's tools");
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, says), "{says}: said at rest");
        if let Some(name) = name {
            assert!(!shows(&mut sim, name), "{name}: a word at rest");
        }
        drop(sim);
        super::tip::warm_now();
        let mut sim = sim_of(&app);
        sim.point_at(at.center());
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at.center(),
        })]);
        assert!(shows(&mut sim, says), "{says}");
        if let Some(name) = name {
            assert!(shows(&mut sim, name), "{name}: named in its tooltip");
        }
    }
}

/// L16: the ☰ menu keeps its tools under a Tools heading of their own,
/// between View and Go — under View they were mixed in with zoom and
/// split — and, when it runs past a short window, its scroller shows at
/// rest, the one cue that more rows are below.
#[test]
fn the_app_menu_keeps_its_tools_apart_and_shows_it_scrolls() {
    let mut app = reader_app();
    app.show_app_menu = true;
    // Tall enough for every row to be drawn.
    app.window_height = 2400.0;
    let mut sim = sim_sized(&app, Size::new(WINDOW.width, app.window_height));
    let y = |sim: &mut Sim<'_>, label: &'static str| {
        text_at(sim, move |t| t == label, 0)
            .unwrap_or_else(|| panic!("{label:?} is not in the menu"))
            .y
    };
    let (view, tools, go) = (y(&mut sim, "View"), y(&mut sim, "Tools"), y(&mut sim, "Go"));
    assert!(view < tools && tools < go, "{view} {tools} {go}");
    // Rows named nowhere else on screen (the file's header has its own
    // Time Travel).
    for tool in ["Call Graph", "Project Graphs", "Explain All", "Debug"] {
        let at = y(&mut sim, tool);
        assert!(tools < at && at < go, "{tool} is not under Tools");
    }
    for viewing in ["Split View", "Zoom In"] {
        let at = y(&mut sim, viewing);
        assert!(view < at && at < tools, "{viewing} is not under View");
    }
    // At rest, the cue's scroller is drawn; the panels' overlay one is not.
    let rest = iced::widget::scrollable::Status::Active {
        is_horizontal_scrollbar_disabled: true,
        is_vertical_scrollbar_disabled: false,
    };
    let theme = iced::Theme::Dark;
    let drawn = |style: iced::widget::scrollable::Style| {
        !matches!(
            style.vertical_rail.scroller.background,
            iced::Background::Color(c) if c.a == 0.0
        )
    };
    assert!(drawn(crate::theme::cue_scrollbar(&theme, rest)));
    assert!(!drawn(crate::theme::overlay_scrollbar(&theme, rest)));
}

/// L23: the status bar's place — "Local" — opens Connect, and says so
/// before the pointer rests on it: a chevron after it, as the target picker
/// has, a click on which opens Connect too. The scan's state stands apart,
/// after the button: "Local · Up to date ⌄" read as a branch's sync, and a
/// click on it opened Connect.
#[test]
fn the_status_bars_place_shows_it_opens_something() {
    let app = reader_app();
    let mut sim = sim_of(&app);
    let place = text_at(&mut sim, |t| t == "Local", 0).expect("the place");
    let state = text_at(&mut sim, |t| t == "Indexed", 0).expect("the scan's state");
    let opens = |at: Point| {
        let mut sim = sim_of(&app);
        sim.point_at(at);
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
            .iter()
            .any(|m| matches!(m, Message::Connect(ConnectMsg::Open)))
    };
    // Past the place's words, where only the chevron is.
    let room = super::steady::widest(&["Local"], super::ts::SMALL, crate::fonts::UI);
    assert!(
        opens(Point::new(place.x + room + 12.0, place.center_y())),
        "nothing past its words"
    );
    assert!(
        state.x > place.x + room + 12.0,
        "the state is after the chevron"
    );
    assert!(!opens(state.center()), "the scan's state is no connection");
}

/// The status bar names the branch checked out, after the scan's state —
/// a long one cut short, a detached HEAD by its commit's short name — and
/// nothing outside a repository.
#[test]
fn the_status_bar_names_the_branch_checked_out() {
    use clew_protocol::HeadName;
    let mut app = reader_app();
    {
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, "main"), "no repository, no branch");
    }
    app.proj.head = Some(HeadName::Branch("main".into()));
    {
        let mut sim = sim_of(&app);
        let state = text_at(&mut sim, |t| t == "Indexed", 0).expect("the scan's state");
        let branch = text_at(&mut sim, |t| t == "main", 0).expect("the branch");
        assert!(branch.x > state.x, "after the scan's state");
        assert!(
            (branch.center_y() - state.center_y()).abs() < 2.0,
            "on its line"
        );
    }
    let long = "feature/reading-guide-with-every-file-in-order";
    app.proj.head = Some(HeadName::Branch(long.into()));
    {
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, long), "cut short");
        let start: String = long.chars().take(27).collect();
        assert!(
            text_at(&mut sim, |t| t == format!("{start}…"), 0).is_some(),
            "its start, and a mark that it goes on"
        );
    }
    app.proj.head = Some(HeadName::Detached(
        "0123456789abcdef0123456789abcdef01234567".into(),
    ));
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "0123456"), "the commit, as git shortens it");
    assert!(!shows(&mut sim, "01234567"));
}

/// What Clew says with a name in it — "Connecting to `prod`…", the MCP
/// server's, the host key's command — shows the name in the reader's
/// quotation marks: the backticks the message was written with stood in
/// plain text as marks of their own.
#[test]
fn a_said_name_is_shown_in_quotation_marks_not_backticks() {
    let mut app = reader_app();
    app.status = "Opened `src/lib.rs`".into();
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Opened \u{201c}src/lib.rs\u{201d}"));
    assert!(!shows(&mut sim, "`"), "a backtick is on screen");
    // A setting's detail line, as the Language servers page and the
    // integrations write theirs.
    let row = super::form::item(
        "Server",
        Some("Run `cargo` first".to_string()),
        super::slot(),
    );
    let mut sim = sim_elem(row);
    assert!(shows(&mut sim, "Run \u{201c}cargo\u{201d} first"));
    assert!(!shows(&mut sim, "`"));
    // Connect's error, beside its button.
    let form = crate::ConnectUi::default();
    let mut sim = sim_elem(super::connect::connect_picker(
        &app,
        &form,
        Some("Could not reach `prod`"),
    ));
    assert!(shows(&mut sim, "Could not reach \u{201c}prod\u{201d}"));
    assert!(!shows(&mut sim, "`"));
    // Why a host's key is asked about again.
    let target = port_2222_target();
    let mut sim = sim_elem(super::connect::host_key_changed_prompt(
        &target,
        "The key `prod` offers has changed",
        "host",
        true,
    ));
    assert!(shows(&mut sim, "The key \u{201c}prod\u{201d} offers"));
    assert!(!shows(&mut sim, "`"));
    // What the integrations say, and what went wrong with them.
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Integrations,
    )));
    app.settings.integrations.note = Some("Added `files`".into());
    app.settings.integrations.errors = vec!["Could not start `git`".into()];
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Added \u{201c}files\u{201d}"));
    assert!(shows(&mut sim, "Could not start \u{201c}git\u{201d}"));
    assert!(!shows(&mut sim, "`"));
}

/// L20: "Why line N exists" opens where it was asked — under the line
/// right-clicked, a line's height clear of it, or over it when there is too
/// little room under it — not pinned near the window's top, far from the
/// line it is about. So does the language's own answer (a macro's
/// expansion).
#[test]
fn the_why_popup_opens_at_the_line_it_is_about() {
    let mut app = reader_app();
    let at = |app: &App, title: &'static str| {
        text_at(&mut sim_of(app), move |t| t == title, 0)
            .unwrap_or_else(|| panic!("{title:?} is not on screen"))
    };
    let why = |anchor| crate::app::model::BlameWhy {
        token: 1,
        title: "Why line 8 exists".into(),
        commits: vec![("0ec3696".into(), "fix the findings".into())],
        loading: true,
        prepared: Vec::new(),
        anchor,
        fix: None,
        asked: None,
        failed: false,
    };
    let lh = app.line_height();
    app.proj.blame_why = Some(why(Some(400.0)));
    let under = at(&app, "Why line 8 exists");
    assert!(under.y > 400.0 + lh, "{under:?} is not under the line");
    assert!(
        under.y < 400.0 + lh + 60.0,
        "{under:?} is far from the line"
    );
    // Low in the window: over the line, its whole panel above it.
    let low = WINDOW.height - 60.0;
    app.proj.blame_why = Some(why(Some(low)));
    let over = at(&app, "Why line 8 exists");
    assert!(
        over.y + over.height < low - lh,
        "{over:?} is not over the line"
    );
    // Asked from no point (the palette): near the top, as before.
    app.proj.blame_why = Some(why(None));
    assert!(at(&app, "Why line 8 exists").y < 200.0);
    // Failed for what Settings puts right: the way there, beside Close.
    assert!(!shows(&mut sim_of(&app), "Settings"));
    app.proj.blame_why = Some(crate::app::model::BlameWhy {
        loading: false,
        fix: Some(crate::app::state::LlmField::BaseUrl),
        ..why(None)
    });
    assert!(
        click(sim_of(&app), "Settings").iter().any(|m| matches!(
            m,
            Message::Settings(crate::SettingsMsg::Fix(
                crate::app::state::LlmField::BaseUrl
            ))
        )),
        "the popup's Settings"
    );
    // M1: failed, it is asked again from the popup — it offered only
    // Settings and Close — of the lines it was asked about.
    assert!(!shows(&mut sim_of(&app), "Try again"), "not failed: none");
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.blame_why = Some(crate::app::model::BlameWhy {
        loading: false,
        failed: true,
        asked: Some((abs, 2, 2)),
        ..why(None)
    });
    let again = click(sim_of(&app), "Try again");
    assert!(
        again
            .iter()
            .any(|m| matches!(m, Message::TimeTravel(crate::TimeTravelMsg::BlameWhyAgain))),
        "{again:?}"
    );
    app.status.clear();
    let _ = app.update(Message::TimeTravel(crate::TimeTravelMsg::BlameWhyAgain));
    // Asked again of line 3, which holds code: as far as the key, which
    // this window has none of.
    assert_eq!(app.status, "Add an API key in Settings", "not asked again");
    // R16-6: the file it asked about no longer shown — another in its
    // pane: not asked of that one; said, and the popup put away.
    let other = app.proj.panes[0]
        .as_ref()
        .unwrap()
        .abs
        .with_file_name("other.rs");
    app.proj.blame_why = Some(crate::app::model::BlameWhy {
        loading: false,
        failed: true,
        asked: Some((other, 2, 2)),
        ..why(None)
    });
    app.status.clear();
    let _ = app.update(Message::TimeTravel(crate::TimeTravelMsg::BlameWhyAgain));
    assert!(
        app.status.contains("other.rs is no longer open"),
        "{}",
        app.status
    );
    assert!(
        app.proj.blame_why.is_none(),
        "left with a Try again that does nothing"
    );
    app.proj.blame_why = None;
    app.proj.insight = Some(crate::Insight {
        anchor: Some(400.0),
        token: 1,
        kind: crate::InsightKind::ExpandMacro,
        title: "Expansion of MAX".into(),
        loading: true,
        prepared: Vec::new(),
        defined: None,
    });
    let insight = at(&app, "Expansion of MAX");
    assert!(insight.y > 400.0 + lh, "{insight:?} is not under the line");
}

/// A fake run or a commit's summary that could not reach the provider says
/// so in plain words, with the way to the field to fix beside it: they said
/// the client's own words, or "check the base URL in Settings" with only
/// Try again and Close there. Any other failure has no Settings.
#[test]
fn a_failed_fake_run_or_summary_shows_the_way_to_settings_when_unreached() {
    use crate::app::state::LlmField;
    let refused = "error sending request for url (http://127.0.0.1:9/chat/completions): \
                   client error (Connect): tcp connect error: Connection refused (os error 111)";
    let fixes = |sent: &[Message]| {
        sent.iter().any(|m| {
            matches!(
                m,
                Message::Settings(crate::SettingsMsg::Fix(LlmField::BaseUrl))
            )
        })
    };
    let mut app = reader_app();
    app.proj.fake.failed = Some(refused.into());
    let mut sim = sim_elem(super::fakerun::fake_panel(&app));
    assert!(
        !shows(&mut sim, "tcp connect error"),
        "the client's own words"
    );
    assert!(shows(&mut sim, "The fake run failed: "));
    drop(sim);
    let sent = click_nth(sim_elem(super::fakerun::fake_panel(&app)), "Settings", 0);
    assert!(fixes(&sent), "{sent:?}");
    app.proj.fake.failed = Some("rate limited".into());
    let mut sim = sim_elem(super::fakerun::fake_panel(&app));
    assert!(shows(&mut sim, "rate limited"));
    assert!(!shows(&mut sim, "Settings"));
    // Its Try again opens the inputs first: said with "…".
    assert!(shows(&mut sim, "Try again…"));

    let commit = clew_protocol::HistCommit {
        sha: "aaaa1111".into(),
        author: "a".into(),
        time: 0,
        subject: "subject".into(),
        path: "src/lib.rs".into(),
    };
    let mut tt = crate::TimeTravel {
        abs: "/p/src/lib.rs".into(),
        rel: "src/lib.rs".into(),
        lang: Some("rust"),
        scope: crate::TimeScope::File,
        commits: vec![commit.clone()],
        idx: 0,
        viewer: None,
        scroll_y: 0.0,
        scroll_x: 0.0,
        caret: None,
        focus_line: None,
        reveal_change: false,
        loading: false,
        generation: 0,
        session: 0,
        scoped: 0,
        why: std::collections::HashMap::new(),
        why_loading: false,
        why_pending: std::collections::HashSet::new(),
        story: None,
        story_loading: false,
    };
    tt.why.insert("aaaa1111".into(), Err(refused.into()));
    let mut sim = sim_elem(super::panes::time_travel_banner(&tt, Some(&commit)));
    assert!(
        !shows(&mut sim, "tcp connect error"),
        "the client's own words"
    );
    assert!(shows(&mut sim, "Couldn't summarize: "));
    drop(sim);
    let sent = click_nth(
        sim_elem(super::panes::time_travel_banner(&tt, Some(&commit))),
        "Settings",
        0,
    );
    assert!(fixes(&sent), "{sent:?}");
    tt.why.insert("aaaa1111".into(), Err("rate limited".into()));
    let mut sim = sim_elem(super::panes::time_travel_banner(&tt, Some(&commit)));
    assert!(shows(&mut sim, "rate limited"));
    assert!(!shows(&mut sim, "Settings"));
}

/// A fake debug session in the bottom panel: said to be simulated, where
/// it is in the trace, the line's values with what it changed, what the
/// run returns — and its controls step it.
#[test]
fn the_fake_debug_panel_shows_the_trace_and_steps_it() {
    use crate::fakerun::{Step, Target, Trace};
    let mut app = reader_app();
    let step = |line: usize, vars: &[(&str, &str)], note: &str| Step {
        file: "src/lib.rs".into(),
        line,
        function: "line_0".into(),
        depth: 0,
        note: note.into(),
        vars: vars
            .iter()
            .map(|(n, v)| (n.to_string(), v.to_string()))
            .collect(),
    };
    app.proj.fake.sim = Some(crate::app::fakerun::Sim {
        target: Target {
            name: "line_0".into(),
            kind: "function".into(),
            rel: "src/lib.rs".into(),
            line: 1,
            end_line: 1,
            lang: "rust".into(),
            source: "fn line_0() { let value = 0; }".into(),
        },
        given: Vec::new(),
        trace: Trace {
            returns: "()".into(),
            assumptions: vec!["nothing is called".into()],
            steps: vec![
                step(1, &[("value", "0")], "the call begins"),
                step(1, &[("value", "7")], "value is set"),
            ],
            ..Trace::default()
        },
        at: 1,
        ended: false,
        debug: true,
    });
    app.show_bottom = true;
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "Fake debug"));
    assert!(
        !shows(&mut sim, "simulated"),
        "no caption saying what Fake debug is"
    );
    assert!(shows(&mut sim, "step 2 of 2"));
    assert!(shows(&mut sim, "value is set"));
    assert!(shows(&mut sim, "7"));
    assert!(shows(&mut sim, "nothing is called"));
    let over = pressing(|| super::view(&app), "Step over");
    assert!(
        over.iter()
            .any(|m| matches!(m, Message::Fake(crate::FakeMsg::Step(crate::SimCmd::Over)))),
        "{over:?}"
    );
    let back = pressing(|| super::view(&app), "Step back");
    assert!(
        back.iter()
            .any(|m| matches!(m, Message::Fake(crate::FakeMsg::Step(crate::SimCmd::Back)))),
        "{back:?}"
    );
    // Its line lit in the code as the debugger's is.
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    assert_eq!(app.fake_line(&abs), Some(1));
}

/// The inputs sheet names the target in its title and each parameter over
/// its field, everything on the fields' left edge; what a field takes is
/// behind its ⓘ; and Run runs it.
#[test]
fn the_fake_run_sheet_asks_for_each_parameter() {
    use crate::fakerun::{Field, Target};
    let mut app = reader_app();
    let target = Target {
        name: "total".into(),
        kind: "function".into(),
        rel: "src/lib.rs".into(),
        line: 1,
        end_line: 1,
        lang: "python".into(),
        source: "def total(cart: Cart, rules: list[Discount] = ALL, note=None):".into(),
    };
    let fields = crate::fakerun::fields(&target);
    assert_eq!(fields.len(), 4);
    assert!(matches!(&fields[0], Field::Param { name, .. } if name == "cart"));
    app.proj.fake.sheet = Some(crate::app::fakerun::Sheet {
        values: vec![String::new(); fields.len()],
        fields,
        target,
        suggesting: None,
        suggest_failed: None,
        debug: false,
    });
    let mut sim = sim_of(&app);
    // Its title one phrase: what it is, and of what.
    assert!(shows(&mut sim, "Fake Run total"));
    // A parameter by its name, its type after it: there while the field is
    // typed in, where as the field's hint it went with the first letter.
    let named = |sim: &mut Sim<'_>, said: &'static str| {
        text_at(sim, move |t| t == said, 0).unwrap_or_else(|| panic!("no {said}"))
    };
    let (cart, of) = (named(&mut sim, "cart"), named(&mut sim, "Cart"));
    assert_eq!(cart.center().y.round(), of.center().y.round());
    assert!(of.x > cart.x + cart.width, "{cart:?} {of:?}");
    assert!(shows(&mut sim, "rules"));
    assert!(shows(&mut sim, "list[Discount]"));
    // The hint in an empty field is what leaving it empty leaves it: its
    // default, or nothing. "ALL — a value, or say it in words" read the
    // default as the type (L1); the type is over the field now.
    let fields = &app.proj.fake.sheet.as_ref().unwrap().fields;
    let words = |i: usize| super::fakerun::field_words(&fields[i]);
    assert_eq!(words(0).hint, "");
    assert_eq!(words(1).hint, "ALL");
    assert_eq!(words(2).hint, "None");
    assert_eq!(words(3).hint, "");
    // What a field takes, and what leaving it empty does, is behind its ⓘ
    // (L7: the run started with nothing said of an input not given).
    let made_up = "If you leave this empty, Clew assumes a typical cart and shows it in the run.";
    assert!(words(0).info.ends_with(made_up), "{}", words(0).info);
    assert!(
        words(1).info.ends_with("it keeps its default, ALL."),
        "{}",
        words(1).info
    );
    assert!(words(3).info.starts_with("Anything else it depends on"));
    // The sheet itself says a name over each field and no more.
    assert_eq!(words(3).label, "Extra Context");
    for unsaid in [
        "If you leave this empty",
        "Anything else it depends on",
        "describe it in words",
        "(optional)",
    ] {
        assert!(!shows(&mut sim, unsaid), "{unsaid}");
    }
    // Everything starts on the fields' left edge: the title, each label,
    // and Suggest's well — as bare words with a button's padding it began
    // a step in, and read as shifted right.
    let title = text_at(&mut sim, |t| t.starts_with("Fake Run"), 0).unwrap();
    let context = named(&mut sim, "Extra Context");
    assert_eq!(title.x, cart.x);
    assert_eq!(context.x, cart.x);
    let suggest = named(&mut sim, "Suggest inputs");
    let mark = (crate::ui::ts::BASE + 1.0).max(12.0) + 4.0;
    assert_eq!(suggest.x - mark - 16.0, cart.x, "its well's edge");
    drop(sim);
    // Every field's ⓘ at the end of its label's line, under the title's ×:
    // what it says is shown where the pointer rests on it.
    let rested = |app: &App, label: &'static str, says: &str| {
        super::tip::warm_now();
        let mut sim = sim_of(app);
        let over = named(&mut sim, label);
        let at = iced::Point::new(
            (WINDOW.width + super::chrome::DIALOG_W) / 2.0
                - super::chrome::CONFIRM_PAD
                - super::chrome::CLOSE_SIDE / 2.0,
            over.center().y,
        );
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        shows(&mut sim, says)
    };
    assert!(rested(&app, "cart", made_up));
    assert!(rested(&app, "rules", "it keeps its default, ALL."));
    assert!(rested(&app, "note", "it keeps its default, None."));
    assert!(rested(&app, "Extra Context", "Anything else it depends on"));
    // Typed in, the field's ⓘ stays: nothing of the sheet moves.
    app.proj.fake.sheet.as_mut().unwrap().values[0] = "Cart(items=[])".into();
    assert!(rested(&app, "cart", made_up));
    let sim = sim_of(&app);
    let run = click(sim_of(&app), "Run");
    assert!(
        run.iter()
            .any(|m| matches!(m, Message::Fake(crate::FakeMsg::Run))),
        "{run:?}"
    );
    // No inputs came: said in the sheet, with the way to the setting it
    // points at — not on the status bar, under the sheet.
    drop(sim);
    app.proj.fake.sheet.as_mut().unwrap().suggest_failed =
        Some("request failed: Connection refused (os error 111)".into());
    let mut sim = sim_of(&app);
    assert!(shows(&mut sim, "No inputs suggested: couldn't reach"));
    let settings = click(sim_of(&app), "Settings");
    assert!(
        settings
            .iter()
            .any(|m| matches!(m, Message::Settings(crate::SettingsMsg::Fix(_)))),
        "{settings:?}"
    );
}

/// The keyboard shortcuts are no tool of the strip's, nor of its ⋯ menu:
/// they are in the app menu, with the window's other pages, and on ⌘/.
#[test]
fn the_shortcuts_are_in_the_app_menu_not_on_the_strip() {
    let mut app = reader_app();
    open_tools_menu(&mut app);
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Tutorial"), "the ⋯ menu is open");
        assert!(!shows(&mut sim, "Keyboard Shortcuts"));
    }
    app.show_tools_menu = false;
    app.show_app_menu = true;
    // The menu whole: its last rows are under the fold in a short window.
    let tall = Size::new(WINDOW.width, 3000.0);
    app.window_height = tall.height;
    let picked = click(sim_sized(&app, tall), "Keyboard Shortcuts…");
    assert!(
        picked.iter().any(|m| matches!(
            m,
            Message::Editor(EditorMsg::RunAction(crate::keymap::Action::Shortcuts))
        )),
        "{picked:?}"
    );
}

/// The reading guide is offered first in the Walkthroughs view — written
/// when there is none, opened when there is — and, open, its steps are a
/// tree: each under the one it is read from.
#[test]
fn the_reading_guide_is_a_tree_in_the_walkthroughs_view() {
    use crate::walkthrough::{GUIDE_SCOPE, Step, Walkthrough};
    let mut app = reader_app();
    app.sidebar = crate::SidebarTab::Walk;
    app.show_left_sidebar = true;
    let label = "Where to start reading";
    let write = click(sim_elem(super::walk_tab(&app)), label);
    assert!(
        write
            .iter()
            .any(|m| matches!(m, Message::Walk(WalkMsg::Generate(s)) if s == GUIDE_SCOPE)),
        "{write:?}"
    );
    let step = |title: &str, depth: usize| Step {
        title: title.into(),
        file: "src/lib.rs".into(),
        symbol: None,
        line: Some(1),
        narration: "n".into(),
        depth,
        stop: None,
    };
    app.proj.walk.library = vec![Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        title: "Where to start".into(),
        scope: GUIDE_SCOPE.into(),
        steps: vec![
            step("The entry point", 0),
            step("The router", 1),
            step("One handler", 2),
            step("The store", 1),
        ],
    }];
    let open = click(sim_elem(super::walk_tab(&app)), label);
    assert!(
        open.iter()
            .any(|m| matches!(m, Message::Walk(WalkMsg::Open(s)) if s == GUIDE_SCOPE)),
        "{open:?}"
    );
    app.proj.walk.open = Some(GUIDE_SCOPE.into());
    let mut sim = sim_elem(super::walk_tab(&app));
    // Its row named as the action that made it.
    assert!(text_at(&mut sim, |t| t == label, 1).is_some());
    assert!(!shows(&mut sim, "Reading guide"));
    let x = |sim: &mut Sim<'_>, title: &str| {
        text_at(sim, |t| t == title, 0)
            .unwrap_or_else(|| panic!("{title} is drawn"))
            .x
    };
    let root = x(&mut sim, "The entry point");
    let child = x(&mut sim, "The router");
    let grandchild = x(&mut sim, "One handler");
    let sibling = x(&mut sim, "The store");
    assert!(
        root < child && child < grandchild,
        "{root} {child} {grandchild}"
    );
    assert_eq!(child, sibling, "siblings line up");
}

/// The MCP registry in Settings: what the servers are for (Clew's own
/// agent, not an ACP agent's), each found server with how it runs and Use,
/// and — once used — what it reads that the form leaves to fill in.
#[test]
fn the_mcp_registry_is_searched_and_used_from_settings() {
    use crate::IntegrationsMsg as M;
    let mut app = reader_app();
    app.settings.open = true;
    app.settings.page = crate::SettingsPage::Integrations;
    let entries = clew_core::mcp::registry::parse(
        r#"{"servers": [
          {"server": {"name": "io.github.acme/notes-mcp", "description": "Your notes.",
            "version": "1.2.0", "packages": [{"registryType": "npm",
              "identifier": "@acme/notes", "version": "1.2.0",
              "environmentVariables": [{"name": "NOTES_TOKEN", "description": "An API token",
                "isRequired": true, "isSecret": true}]}]}},
          {"server": {"name": "com.example/bundle", "version": "1",
            "packages": [{"registryType": "mcpb", "identifier": "x"}]}}]}"#,
    )
    .unwrap();
    app.settings.integrations.registry.query = "notes".into();
    app.settings.integrations.registry.found = Some(Ok(entries));
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Find in the MCP registry"));
        assert!(
            !shows(&mut sim, "tools for Clew's own agent"),
            "no paragraph saying what the servers are for"
        );
        assert!(shows(&mut sim, "io.github.acme/notes-mcp"));
        assert!(shows(&mut sim, "npm 1.2.0"));
        assert!(shows(&mut sim, "Clew can't run it"));
    }
    let used = click(sim_of(&app), "Use");
    assert!(
        used.iter()
            .any(|m| matches!(m, Message::Integrations(M::RegistryUse(0)))),
        "{used:?}"
    );
    let _ = app.update(Message::Integrations(M::RegistryUse(0)));
    let draft = &app.settings.integrations;
    assert_eq!(draft.new_mcp_name, "notes");
    assert_eq!(draft.new_mcp_target, "npx -y @acme/notes@1.2.0");
    assert_eq!(draft.new_mcp_extra, "NOTES_TOKEN=");
    {
        // The results put away, the add form is in view.
        let found = app.settings.integrations.registry.found.take();
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "NOTES_TOKEN (required, secret)"));
        assert!(shows(&mut sim, "An API token"));
        drop(sim);
        app.settings.integrations.registry.found = found;
    }
    // An entry Clew cannot run fills nothing.
    let _ = app.update(Message::Integrations(M::RegistryUse(1)));
    assert_eq!(app.settings.integrations.new_mcp_name, "notes");

    // Add server asks for something to add, and says beside itself why an
    // Add did not add — not at the top of the page, 400 px away.
    app.settings.integrations.registry.found = None;
    app.settings.integrations.new_mcp_target.clear();
    assert!(click(sim_tall(super::view(&app)), "Add server").is_empty());
    app.settings.integrations.new_mcp_target = "npx -y x".into();
    assert!(matches!(
        click(sim_tall(super::view(&app)), "Add server").as_slice(),
        [Message::Integrations(M::McpAdd)]
    ));
    app.settings.integrations.mcp_add_error = Some("give the server a name".into());
    assert!(shows(
        &mut sim_tall(super::view(&app)),
        "Not added: give the server a name."
    ));
}

/// A search runs off the window's thread and only the newest answer is
/// taken; an empty query searches nothing.
#[test]
fn only_the_newest_registry_search_is_taken() {
    use crate::IntegrationsMsg as M;
    let mut app = reader_app();
    let _ = app.update(Message::Integrations(M::RegistrySearch));
    assert_eq!(app.settings.integrations.registry.searching, None);
    let _ = app.update(Message::Integrations(M::RegistryQuery("git".into())));
    let _ = app.update(Message::Integrations(M::RegistrySearch));
    let first = app
        .settings
        .integrations
        .registry
        .searching
        .expect("searching");
    let _ = app.update(Message::Integrations(M::RegistrySearch));
    let second = app.settings.integrations.registry.searching.unwrap();
    assert_ne!(first, second);
    let _ = app.update(Message::Integrations(M::RegistryFound {
        seq: first,
        result: Err("late".into()),
    }));
    assert!(
        app.settings.integrations.registry.found.is_none(),
        "the older one"
    );
    let _ = app.update(Message::Integrations(M::RegistryFound {
        seq: second,
        result: Ok(Vec::new()),
    }));
    assert_eq!(app.settings.integrations.registry.searching, None);
    assert!(matches!(
        app.settings.integrations.registry.found,
        Some(Ok(ref v)) if v.is_empty()
    ));
}

/// Every state of the window the audit below reads: the code with each of
/// the sidebar's views, the margin's tabs and the bottom panel, Ask open
/// and large, the menus, each page of Settings, and the pages over the
/// code.
fn audited_states() -> Vec<(String, App)> {
    let mut states = Vec::new();
    let base = reader_app();
    states.push(("the code".to_string(), base_clone(&base)));
    for (_, tab) in crate::ui::SIDEBAR_TABS {
        let mut app = base_clone(&base);
        app.show_left_sidebar = true;
        app.sidebar = tab;
        states.push((format!("the sidebar's {tab:?}"), app));
    }
    for tab in [
        crate::MarginTab::Notes,
        crate::MarginTab::Calls,
        crate::MarginTab::History,
    ] {
        let mut app = base_clone(&base);
        app.show_right_panel = true;
        app.margin_tab = tab;
        states.push((format!("the margin's {tab:?}"), app));
    }
    let mut app = base_clone(&base);
    app.show_bottom = true;
    states.push(("the bottom panel".into(), app));
    for (name, message) in [
        ("Ask", Message::Ask(AskMsg::Toggle)),
        (
            "the tools menu",
            Message::Window(WindowMsg::ToggleToolsMenu),
        ),
        ("the overview", Message::Overview(crate::OverviewMsg::Show)),
        (
            "the stats",
            Message::Overview(crate::OverviewMsg::ShowStats),
        ),
        ("the weak spots", Message::Weak(crate::WeakMsg::Show)),
        ("the command bar", Message::Nav(NavMsg::PaletteOpened)),
    ] {
        let mut app = base_clone(&base);
        let _ = app.update(message);
        states.push((name.to_string(), app));
    }
    // The bug's Run menu is there only where the strip is too short for
    // the four ways to run.
    let mut app = base_clone(&base);
    app.window_height = 540.0;
    let _ = app.update(Message::Window(WindowMsg::ToggleRunMenu));
    assert!(app.show_run_menu);
    states.push(("the run menu, the window short".into(), app));
    let mut app = base_clone(&base);
    let _ = app.update(Message::Ask(AskMsg::Toggle));
    app.ask_view = crate::AskView::Expanded;
    states.push(("Ask, large".into(), app));
    for page in crate::SettingsPage::ALL {
        let mut app = base_clone(&base);
        let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(page)));
        states.push((format!("Settings, {page:?}"), app));
    }
    // What each command opens — but those that start a program, the
    // microphone or a paid pass, or put codes on the window.
    use crate::keymap::Action;
    for action in Action::ALL {
        if matches!(
            action,
            Action::Run
                | Action::StartDebug
                | Action::ExplainAll
                | Action::Voice
                | Action::FakeRun
                | Action::FakeDebug
                | Action::Jump
        ) {
            continue;
        }
        let mut app = base_clone(&base);
        let _ = app.update(Message::Editor(EditorMsg::RunAction(action)));
        states.push((format!("{action:?}"), app));
    }
    // The sidebar's More views menu.
    let mut app = base_clone(&base);
    app.show_left_sidebar = true;
    let _ = app.update(Message::Window(WindowMsg::ToggleViewsMenu));
    states.push(("the views menu".into(), app));
    // The context menu over the code, and a tree with rows.
    let mut app = base_clone(&base);
    app.proj.context_menu = Some(crate::ContextMenu {
        pane: 0,
        line: 1,
        col: 1,
        x: 20.0,
        y: 20.0,
        insight: None,
        served: true,
        by_pointer: true,
        line_top: None,
        test: None,
        gutter: None,
    });
    states.push(("the context menu".into(), app));
    let mut app = base_clone(&base);
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        files: vec!["README.md".into()],
        dirs: vec![(
            "src".into(),
            crate::fs_scan::DirNode {
                dirs: vec![],
                files: vec!["lib.rs".into(), "main.rs".into()],
            },
        )],
    };
    app.proj.expanded.insert("src".into());
    states.push(("a tree".into(), app));
    states
}

/// [`reader_app`] again: an `App` is not `Clone`.
fn base_clone(_base: &App) -> App {
    reader_app()
}

/// Every button a click presses offers itself to voice and to the
/// command bar too (`heard`): in every state audited, each press a button
/// marks for jump mode is one voice can make by a word. A button built
/// without a word for it fails here. All but the microphone's own: what it
/// does is said "Hey, Clew" and "Bye, Clew" ([`crate::ui::heard::named_only`]),
/// not its label.
#[test]
fn every_button_a_click_presses_a_word_presses_too() {
    let mut unsaid = Vec::new();
    let microphone = format!("{:?}", Message::Voice(crate::VoiceMsg::Toggle));
    for (name, app) in audited_states() {
        let (targets, marks) = crate::ui::heard::gather_all(&app);
        assert!(!marks.is_empty(), "{name}: nothing marked");
        let offered: std::collections::HashSet<String> =
            targets.iter().map(|t| format!("{:?}", t.message)).collect();
        assert!(
            !offered.contains(&microphone),
            "{name}: the microphone's button offered to be said"
        );
        for (mark, _) in marks {
            if mark != microphone && !offered.contains(&mark) {
                unsaid.push(format!("{name}: {mark}"));
            }
        }
    }
    unsaid.dedup();
    assert!(
        unsaid.is_empty(),
        "pressed by a click, by no word:\n{}",
        unsaid.join("\n")
    );
}

/// macOS's window buttons — drawn only there, so the states above, built on
/// any system, show them only on a Mac — are pressed by a word too: "close",
/// "minimize", "full screen", or "exit full screen" once it is.
#[test]
fn the_window_buttons_of_macos_are_pressed_by_a_word_too() {
    let mut app = reader_app();
    for fullscreen in [false, true] {
        app.fullscreen = fullscreen;
        let (targets, marks) =
            crate::ui::heard::gather_all_of(|| crate::ui::toolbar::traffic_lights(&app));
        assert_eq!(marks.len(), 3, "{marks:?}");
        for (mark, _) in &marks {
            assert!(
                targets.iter().any(|t| &format!("{:?}", t.message) == mark),
                "{mark}: pressed by a click, by no word"
            );
        }
        let shown: Vec<&str> = targets.iter().map(|t| t.shown.as_str()).collect();
        let full = if fullscreen {
            "Exit Full Screen"
        } else {
            "Full Screen"
        };
        assert_eq!(shown, ["Close", "Minimize", full]);
    }
}

/// The window drawn once, as the runtime draws it: the codes jump mode
/// deals go out as it is.
fn draw_window(app: &App) {
    let mut renderer = renderer();
    let mut ui = UserInterface::build(super::view(app), WINDOW, Cache::default(), &mut renderer);
    let _ = ui.update(
        &redraw(),
        mouse::Cursor::Unavailable,
        &mut renderer,
        &mut clipboard::Null,
        &mut Vec::new(),
    );
    ui.draw(
        &mut renderer,
        &crate::theme::app_theme(),
        &iced::advanced::renderer::Style {
            text_color: iced::Color::BLACK,
        },
        mouse::Cursor::Unavailable,
    );
}

/// A key typed as the window gets it.
fn type_key(app: &mut App, key: keyboard::Key, modifiers: keyboard::Modifiers) {
    let _ = app.handle_key(key, modifiers);
}

fn type_letters(app: &mut App, letters: &str) {
    for c in letters.chars() {
        type_key(
            app,
            keyboard::Key::Character(c.to_string().into()),
            keyboard::Modifiers::empty(),
        );
    }
}

/// ⌘J puts a code on every control on screen — the sidebar's rows, the
/// strip's tools, the bar's buttons — one each, all as long; typing a
/// tool's code presses it as a click does, and the codes go.
#[test]
fn jump_codes_go_on_every_control_and_a_code_presses_it() {
    let (_, mut app) = audited_states()
        .into_iter()
        .find(|(name, _)| name == "a tree")
        .expect("the tree state");
    let cmd_j = keyboard::Modifiers::COMMAND;
    type_key(&mut app, keyboard::Key::Character("j".into()), cmd_j);
    assert_eq!(app.jump.as_deref(), Some(""), "{}", app.status);
    draw_window(&app);
    let dealt = crate::ui::jump::dealt(app.main_window);
    assert!(dealt.len() > 26, "{} codes", dealt.len());
    let codes: std::collections::HashSet<&str> = dealt.iter().map(|(c, _)| c.as_str()).collect();
    assert_eq!(codes.len(), dealt.len(), "each code is another");
    assert!(dealt.iter().all(|(c, _)| c.len() == 2), "all two letters");
    // A file's row in the tree has one.
    assert!(
        dealt
            .iter()
            .any(|(_, m)| format!("{m:?}").contains("main.rs")),
        "the tree's rows"
    );
    let (code, _) = dealt
        .iter()
        .find(|(_, m)| matches!(m, Message::Weak(crate::WeakMsg::Show)))
        .expect("the strip's Weak Spots");
    let code = code.clone();
    type_letters(&mut app, &code[..1]);
    assert_eq!(app.jump.as_deref(), Some(&code[..1]), "waits for the rest");
    type_letters(&mut app, &code[1..]);
    assert!(app.proj.weak.showing, "pressed");
    assert!(app.jump.is_none(), "the codes go");
    // Drawn without them, none is dealt.
    draw_window(&app);
    assert!(crate::ui::jump::dealt(app.main_window).is_empty());
}

/// Each window keeps its own codes: another window drawn after it, without
/// codes or with its own, neither puts them away nor gives this one its.
#[test]
fn jump_codes_are_each_windows_own() {
    let mut first = reader_app();
    first.main_window = Some(iced::window::Id::unique());
    let mut second = reader_app();
    second.main_window = Some(iced::window::Id::unique());
    let cmd_j = keyboard::Modifiers::COMMAND;
    type_key(&mut first, keyboard::Key::Character("j".into()), cmd_j);
    draw_window(&first);
    // The codes and what each presses, as words to compare.
    let codes = |app: &App| -> Vec<String> {
        crate::ui::jump::dealt(app.main_window)
            .iter()
            .map(|(code, m)| format!("{code} {m:?}"))
            .collect()
    };
    let dealt = codes(&first);
    let (code, _) = crate::ui::jump::dealt(first.main_window)
        .into_iter()
        .find(|(_, m)| matches!(m, Message::Weak(crate::WeakMsg::Show)))
        .expect("the strip's Weak Spots");
    // The other window, drawn since without codes, leaves the first's.
    draw_window(&second);
    assert_eq!(codes(&first), dealt);
    // With codes of its own, it keeps them to itself.
    second.show_left_sidebar = true;
    type_key(&mut second, keyboard::Key::Character("j".into()), cmd_j);
    draw_window(&second);
    assert_ne!(codes(&second), dealt);
    assert_eq!(codes(&first), dealt);
    type_letters(&mut first, &code);
    assert!(first.proj.weak.showing, "pressed in the first window");
    assert!(!second.proj.weak.showing);
    assert!(first.jump.is_none(), "the codes go");
    draw_window(&first);
    assert!(crate::ui::jump::dealt(first.main_window).is_empty());
    assert!(!crate::ui::jump::dealt(second.main_window).is_empty());
}

/// Backspace takes a letter back; a letter no code goes on with, or Esc,
/// puts the codes away and presses nothing.
#[test]
fn jump_mode_takes_letters_back_and_ends_on_a_wrong_one() {
    let mut app = reader_app();
    let _ = app.update(Message::Editor(EditorMsg::RunAction(
        crate::keymap::Action::Jump,
    )));
    draw_window(&app);
    let dealt = crate::ui::jump::dealt(app.main_window);
    let first = dealt[0].0.clone();
    type_letters(&mut app, &first[..1]);
    type_key(
        &mut app,
        keyboard::Key::Named(keyboard::key::Named::Backspace),
        keyboard::Modifiers::empty(),
    );
    assert_eq!(app.jump.as_deref(), Some(""));
    // A letter no code begins with.
    let unused = ('a'..='z')
        .find(|c| !dealt.iter().any(|(code, _)| code.starts_with(*c)))
        .expect("a letter no code begins with");
    type_letters(&mut app, &unused.to_string());
    assert!(app.jump.is_none());
    assert!(
        app.status
            .contains(&unused.to_ascii_uppercase().to_string()),
        "{}",
        app.status
    );
    // Esc puts them away too; ⌘J again as well.
    let _ = app.update(Message::Editor(EditorMsg::RunAction(
        crate::keymap::Action::Jump,
    )));
    type_key(
        &mut app,
        keyboard::Key::Named(keyboard::key::Named::Escape),
        keyboard::Modifiers::empty(),
    );
    assert!(app.jump.is_none());
    let _ = app.update(Message::Editor(EditorMsg::RunAction(
        crate::keymap::Action::Jump,
    )));
    let _ = app.update(Message::Editor(EditorMsg::RunAction(
        crate::keymap::Action::Jump,
    )));
    assert!(app.jump.is_none());
}

/// A dialog over the window takes the codes as it takes the pointer:
/// only its own controls have one.
#[test]
fn a_dialog_takes_the_codes_from_what_is_under_it() {
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Shortcuts,
    )));
    let _ = app.update(Message::Editor(EditorMsg::RunAction(
        crate::keymap::Action::Jump,
    )));
    draw_window(&app);
    let dealt = crate::ui::jump::dealt(app.main_window);
    assert!(
        dealt
            .iter()
            .any(|(_, m)| matches!(m, Message::Window(WindowMsg::RebindStart(_)))),
        "the dialog's own"
    );
    assert!(
        !dealt
            .iter()
            .any(|(_, m)| matches!(m, Message::Weak(crate::WeakMsg::Show))),
        "nothing under it"
    );
    // ⌘J typed on that page, which keeps every other key from what is
    // under it, puts the codes up as well.
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Shortcuts,
    )));
    type_key(
        &mut app,
        keyboard::Key::Character("j".into()),
        keyboard::Modifiers::COMMAND,
    );
    assert!(app.jump.is_some());
}

/// The chat F6 opened on its way round is put away again as F6 goes on,
/// nothing typed in it — not left over the code — and kept, a question
/// begun in it. One open before F6 came is left open.
#[test]
fn f6_puts_away_the_chat_it_opened() {
    let mut app = reader_app();
    app.code_focused = true;
    let f6 = || keyboard::Key::Named(keyboard::key::Named::F6);
    let to_chat = |app: &mut App| {
        for _ in 0..6 {
            if app.region == crate::app::keys::Region::Chat {
                return;
            }
            type_key(app, f6(), keyboard::Modifiers::empty());
        }
        panic!("F6 never reached the chat");
    };
    to_chat(&mut app);
    assert!(app.ask_view.is_open(), "shown to type in");
    type_key(&mut app, f6(), keyboard::Modifiers::empty());
    assert!(!app.ask_view.is_open(), "put away, nothing typed");
    // A question begun: kept.
    to_chat(&mut app);
    app.proj.ask_input = "why".into();
    type_key(&mut app, f6(), keyboard::Modifiers::empty());
    assert!(app.ask_view.is_open(), "kept, a question begun in it");
    // Open before F6 came: left open.
    app.proj.ask_input.clear();
    to_chat(&mut app);
    type_key(&mut app, f6(), keyboard::Modifiers::empty());
    assert!(app.ask_view.is_open(), "it was open before");
}

/// F6 moves the keys from the code to the sidebar's field, to the chat
/// and back to the code; Shift-F6 the other way.
#[test]
fn f6_moves_the_keys_between_the_regions() {
    let mut app = reader_app();
    // A tree with a row to rest on: an empty one is passed over.
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: vec![],
        files: vec!["main.py".into()],
    };
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    app.code_focused = true;
    let f6 = || keyboard::Key::Named(keyboard::key::Named::F6);
    type_key(&mut app, f6(), keyboard::Modifiers::empty());
    assert_eq!(app.region, crate::app::keys::Region::Sidebar);
    assert!(!app.code_focused);
    // The Files view's tree, under its filter.
    type_key(&mut app, f6(), keyboard::Modifiers::empty());
    assert_eq!(app.region, crate::app::keys::Region::Tree);
    assert!(!app.code_focused);
    type_key(&mut app, f6(), keyboard::Modifiers::empty());
    assert_eq!(app.region, crate::app::keys::Region::Chat);
    assert!(app.ask_view.is_open(), "the chat shown to type in");
    type_key(&mut app, f6(), keyboard::Modifiers::empty());
    assert_eq!(app.region, crate::app::keys::Region::Code);
    assert!(app.code_focused);
    type_key(&mut app, f6(), keyboard::Modifiers::SHIFT);
    assert_eq!(app.region, crate::app::keys::Region::Chat);
    // A sidebar view with no field is passed over.
    app.sidebar = crate::SidebarTab::Marks;
    app.code_focused = true;
    type_key(&mut app, f6(), keyboard::Modifiers::empty());
    assert_eq!(app.region, crate::app::keys::Region::Chat);
}

/// The command bar lists what is on screen under it by name — a control
/// no command names — and runs it for the reader; the agent, running
/// commands by title, never reaches it.
#[test]
fn the_command_bar_lists_what_is_on_screen_for_the_reader_only() {
    let mut app = reader_app();
    app.show_bottom = true;
    let _ = app.update(Message::Nav(NavMsg::PaletteOpened));
    app.refresh_bar();
    let hide = app
        .palette
        .iter()
        .find(|c| c.title == "Hide panel")
        .expect("the panel's Hide is listed")
        .title
        .clone();
    assert!(
        !app.palette_commands().iter().any(|c| c.title == hide),
        "no command of the agent's"
    );
    let _ = app.run_palette(&hide);
    assert!(app.show_bottom, "the agent's way runs nothing");
    let _ = app.update(Message::Nav(NavMsg::PaletteOpened));
    let _ = app.update(Message::Nav(NavMsg::PaletteRun(hide)));
    assert!(!app.show_bottom, "the reader's does");
    assert!(!app.proj.finder.open);
}

/// A file the tree shows is listed once in the command bar — as the file —
/// not a second time above it as a control on screen.
#[test]
fn a_file_on_screen_is_listed_once_in_the_command_bar() {
    let mut app = reader_app();
    let project = app.proj.project.as_mut().unwrap();
    let root = project.root.clone();
    project.tree = crate::fs_scan::DirNode {
        dirs: vec![],
        files: vec!["main.py".into()],
    };
    project.files = Arc::new(vec![crate::fs_scan::FileEntry {
        abs: root.join("main.py"),
        rel: "main.py".into(),
    }]);
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    assert!(
        crate::ui::heard::gather(&app)
            .iter()
            .any(|t| t.title == "main.py"),
        "the tree's row is on screen"
    );
    let _ = app.update(Message::Nav(NavMsg::PaletteOpened));
    app.proj.finder.query = "main".into();
    app.refresh_bar();
    let n = app.palette.len();
    assert!(
        !app.palette.iter().any(|c| c.title == "main.py"),
        "not as a command"
    );
    let files: Vec<usize> = app
        .proj
        .finder
        .results
        .iter()
        .filter(|&&i| i >= n)
        .copied()
        .collect();
    assert_eq!(files, [n], "once, as the file");
}

/// Only what is on screen has a code: a long tree's rows scrolled away
/// below the window have none, and the codes stay two letters long.
#[test]
fn rows_scrolled_away_have_no_code() {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::Files;
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        files: vec![],
        dirs: vec![(
            "src".into(),
            crate::fs_scan::DirNode {
                dirs: vec![],
                files: (0..800).map(|i| format!("f{i}.rs")).collect(),
            },
        )],
    };
    app.proj.expanded.insert("src".into());
    app.jump = Some(String::new());
    draw_window(&app);
    let dealt = crate::ui::jump::dealt(app.main_window);
    let rows = |name: &str| {
        dealt
            .iter()
            .any(|(_, m)| format!("{m:?}").contains(&format!("src/{name}\"")))
    };
    assert!(rows("f0.rs"), "the first row, on screen");
    assert!(!rows("f799.rs"), "the last, far below, has none");
    assert!(dealt.len() < 200, "{} codes", dealt.len());
    assert!(dealt.iter().all(|(c, _)| c.len() == 2));
}

/// The sidebar's ⋯ lists the views not on its strip — a function's calls
/// among them — and picking one shows it, the menu put away, the ⋯ raised
/// while it shows; Esc puts the menu away too.
#[test]
fn the_more_views_menu_lists_the_views_off_the_strip() {
    let mut app = reader_app();
    app.show_left_sidebar = true;
    let more = crate::ui::heard::gather(&app)
        .into_iter()
        .find(|t| t.title == "More views")
        .expect("the ⋯ is offered");
    let _ = app.update(more.message);
    assert!(app.show_views_menu);
    let mut sim = sim_of(&app);
    for name in [
        "Call hierarchy",
        "Value flow",
        "Imports",
        "Your notes",
        "API docs",
    ] {
        assert!(shows(&mut sim, name), "{name} listed");
    }
    assert!(!shows(&mut sim, "Bookmarks"), "a view on the strip is not");
    drop(sim);
    assert!(matches!(
        super::escape_message(&app),
        Some(Message::Window(WindowMsg::ToggleViewsMenu))
    ));
    let sent = click(sim_of(&app), "Call hierarchy");
    for message in sent {
        let _ = app.update(message);
    }
    assert_eq!(app.sidebar, crate::SidebarTab::Calls);
    assert!(!app.show_views_menu, "put away");
    // Its menu hangs under the ⋯, within the sidebar.
    let _ = app.update(Message::Window(WindowMsg::ToggleViewsMenu));
    let mut sim = sim_of(&app);
    let row = text_at(&mut sim, |t| t == "API docs", 0).expect("listed");
    assert!(row.x + row.width <= app.sidebar_width, "{row:?}");
    assert!(row.y > super::toolbar::TOOLBAR_H + 30.0, "{row:?}");
}

/// The window drawn at `size` with the pointer at `at` (moved there first),
/// as RGBA, and the messages the move gave.
fn window_with_pointer(
    app: &App,
    size: iced::Size,
    at: Option<iced::Point>,
    then: &[Event],
) -> (Vec<u8>, Vec<Message>) {
    use iced::advanced::renderer::Headless as _;
    let cursor = at.map_or(mouse::Cursor::Unavailable, mouse::Cursor::Available);
    let mut renderer = renderer();
    let mut ui = UserInterface::build(crate::ui::view(app), size, Cache::default(), &mut renderer);
    let mut events = vec![Event::Window(window::Event::RedrawRequested(
        std::time::Instant::now(),
    ))];
    if let Some(p) = at {
        events.push(Event::Mouse(mouse::Event::CursorMoved { position: p }));
    }
    events.extend_from_slice(then);
    let mut messages = Vec::new();
    let _ = ui.update(
        &events,
        cursor,
        &mut renderer,
        &mut clipboard::Null,
        &mut messages,
    );
    ui.draw(
        &mut renderer,
        &crate::theme::app_theme(),
        &iced::advanced::renderer::Style {
            text_color: iced::Color::BLACK,
        },
        cursor,
    );
    let rgba = renderer.screenshot(
        iced::Size::new(size.width as u32, size.height as u32),
        1.0,
        iced::Color::TRANSPARENT,
    );
    (rgba, messages)
}

/// A reader with the sidebar open beside the sheet, in a window of `size`.
fn sidebar_app(size: iced::Size) -> App {
    let mut app = reader_app();
    let _ = app.on_window_resized(size);
    app.show_left_sidebar = true;
    app
}

/// The sheet's shadow fades out into the sidebar as it does along its other
/// edges, getting no darker away from the sheet: the sidebar's divider,
/// painted in the sidebar's colour at rest, stopped it short a few pixels
/// out, leaving a dark line down the sidebar's edge.
#[test]
fn the_sheets_shadow_fades_into_the_sidebar_without_a_line() {
    let size = iced::Size::new(1000.0, 640.0);
    let app = sidebar_app(size);
    let (rgba, _) = window_with_pointer(&app, size, None, &[]);
    let w = size.width as usize;
    let light = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        u32::from(rgba[i]) + u32::from(rgba[i + 1]) + u32::from(rgba[i + 2])
    };
    // The sheet's border: the first pixel past the sidebar's that is not
    // the chrome's.
    let edge = (app.sidebar_width + app.window_frame) as usize;
    for y in [250, 400, 550] {
        // Walking out from the sheet into the empty sidebar, each pixel is
        // as light as the one before it or lighter.
        let row: Vec<u32> = (edge - 30..edge).rev().map(|x| light(x, y)).collect();
        assert!(
            row.windows(2).all(|p| p[1] >= p[0]),
            "y = {y}: going out from the sheet: {row:?}"
        );
    }
}

/// The sidebar's lists keep their scrollbar: with the pointer over a long
/// file tree its scroller shows down the sidebar's edge, where the divider
/// lay over it and hid it.
#[test]
fn the_file_trees_scrollbar_shows_beside_the_sidebars_divider() {
    let size = iced::Size::new(1000.0, 640.0);
    let mut app = sidebar_app(size);
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: Vec::new(),
        files: (0..80).map(|i| format!("file_{i:02}.rs")).collect(),
    };
    let w = size.width as usize;
    let edge = (app.sidebar_width + app.window_frame) as usize;
    let lightest = |rgba: &[u8]| {
        (edge - crate::ui::SCROLLBAR_W as usize..edge)
            .flat_map(|x| (150..600).map(move |y| (x, y)))
            .map(|(x, y)| u32::from(rgba[(y * w + x) * 4]))
            .max()
            .unwrap()
    };
    let (away, _) = window_with_pointer(&app, size, None, &[]);
    let over = iced::Point::new(app.window_frame + 120.0, 300.0);
    let (hovered, _) = window_with_pointer(&app, size, Some(over), &[]);
    // Unseen at rest; seen, well over the chrome, under the pointer. Both
    // said either way: once under load it failed with one of them alone.
    let (away, hovered) = (lightest(&away), lightest(&hovered));
    assert!(away < 30, "at rest {away}, under the pointer {hovered}");
    assert!(
        hovered > away + 15,
        "at rest {away}, under the pointer {hovered}"
    );
}

/// The sidebar's divider lies over the sheet's edge, but ends before the
/// code's gutter marks: a click anywhere on a breakpoint's dot clears it,
/// and doesn't grab the divider.
#[test]
fn a_click_on_a_breakpoints_dot_is_not_taken_by_the_sidebars_divider() {
    let size = iced::Size::new(1000.0, 640.0);
    let app = sidebar_app(size);
    let edge = app.window_frame + app.sidebar_width;
    // A dot starts past the sheet's 1px border and the bookmark ribbon's
    // room, 4.5px in at the least; its left side is the first place a
    // click aims.
    for x in [edge + 5.0, edge + 8.0] {
        let at = iced::Point::new(x, 300.0);
        let mut renderer = renderer();
        let mut ui =
            UserInterface::build(crate::ui::view(&app), size, Cache::default(), &mut renderer);
        let mut messages = Vec::new();
        for event in [
            mouse::Event::CursorMoved { position: at },
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            let _ = ui.update(
                &[Event::Mouse(event)],
                mouse::Cursor::Available(at),
                &mut renderer,
                &mut clipboard::Null,
                &mut messages,
            );
        }
        assert!(
            messages
                .iter()
                .any(|m| matches!(m, Message::Debug(DebugMsg::BreakpointToggle { .. }))),
            "x = {x}: {messages:?}"
        );
    }
}

/// Dragging the divider beside the sidebar makes the sidebar reach the
/// pointer, less half the divider: grabbed by its middle, it stays put.
#[test]
fn dragging_the_sidebars_divider_moves_its_edge_with_the_pointer() {
    let size = iced::Size::new(1000.0, 640.0);
    let app = sidebar_app(size);
    let half = crate::resize::EDGE_GRIP / 2.0;
    let grab = iced::Point::new(app.window_frame + app.sidebar_width + half, 300.0);
    let to = iced::Point::new(grab.x + 40.0, 300.0);
    let mut renderer = renderer();
    let mut ui = UserInterface::build(crate::ui::view(&app), size, Cache::default(), &mut renderer);
    let mut messages = Vec::new();
    for (at, event) in [
        (grab, mouse::Event::CursorMoved { position: grab }),
        (grab, mouse::Event::ButtonPressed(mouse::Button::Left)),
        (to, mouse::Event::CursorMoved { position: to }),
    ] {
        let _ = ui.update(
            &[Event::Mouse(event)],
            mouse::Cursor::Available(at),
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
    }
    let widths: Vec<f32> = messages
        .iter()
        .filter_map(|m| match m {
            Message::Window(WindowMsg::ResizeSidebar(x)) => Some(*x),
            _ => None,
        })
        .collect();
    assert_eq!(widths, [app.sidebar_width + 40.0]);
}

/// A History view of two commits, the newer opened to its files: what the
/// History tests read.
fn history_app() -> (App, String, String) {
    use clew_protocol::{CommitDetail, CommitFile, LogCommit, LogRef, RefKind};
    let mut app = reader_app();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    let (new, old) = ("b".repeat(40), "a".repeat(40));
    let commit = |sha: &str, parents: &[&str], subject: &str| LogCommit {
        sha: sha.to_string(),
        parents: parents.iter().map(|p| p.to_string()).collect(),
        author: "Mira Chen".into(),
        time: now - 3 * 86_400,
        subject: subject.into(),
        refs: Vec::new(),
    };
    let mut commits = vec![
        commit(&new, &[&old], "Tax the total"),
        commit(&old, &[], "Start the shop"),
    ];
    commits[0].refs.push(LogRef {
        kind: RefKind::Head,
        name: "main".into(),
    });
    let h = &mut app.proj.git_log;
    h.asked = true;
    h.graph = crate::app::history::graph_rows(&commits);
    h.commits = commits;
    h.open = Some(new.clone());
    h.details.insert(
        new.clone(),
        Ok(Some(CommitDetail {
            sha: new.clone(),
            parents: vec![old.clone()],
            author: "Mira Chen".into(),
            time: now - 3 * 86_400,
            message: "Tax the total\n\nNot each line.".into(),
            files: vec![
                CommitFile {
                    rel: "teashop/pricing.py".into(),
                    old: None,
                    status: 'M',
                    added: Some(4),
                    removed: Some(2),
                },
                CommitFile {
                    rel: "teashop/legacy.py".into(),
                    old: None,
                    status: 'D',
                    added: Some(0),
                    removed: Some(9),
                },
            ],
            more_files: 0,
        })),
    );
    (app, new, old)
}

/// The uncommitted changes head the graph as a commit's row does: their
/// words where the commits' subjects begin, and their files under the
/// words. The clock stood off the rail and the words off the subjects.
#[test]
fn the_uncommitted_row_lines_up_with_the_commits() {
    let (mut app, ..) = history_app();
    app.proj.git_status = [("teashop/pricing.py".to_string(), 'M')]
        .into_iter()
        .collect();
    app.proj.git_log.changes_open = true;
    let mut sim = sim_elem(super::history::history_tab(&app));
    let words = text_at(&mut sim, |t| t == "Uncommitted changes", 0).expect("the row");
    let subject = text_at(&mut sim, |t| t == "Start the shop", 0).expect("a commit");
    assert!(
        (words.x - subject.x).abs() < 0.5,
        "words at {}, subjects at {}",
        words.x,
        subject.x
    );
    let letter = text_at(&mut sim, |t| t == "M", 0).expect("its file");
    assert!(
        (letter.x - words.x).abs() < 0.5,
        "file at {}, words at {}",
        letter.x,
        words.x
    );
}

/// A commit's dot is drawn on its subject's line: in the row's middle it
/// stood between the subject and the line under it, level with neither.
#[test]
fn a_commits_dot_is_on_its_subjects_line() {
    use crate::HistoryMsg;
    let (app, _new, old) = history_app();
    let view = || sim_elem(super::history::history_tab(&app));
    let subject = text_at(&mut view(), |t| t == "Start the shop", 0).expect("a commit");
    let opens = |y: f32| {
        let mut sim = view();
        sim.point_at(Point::new(subject.x + 2.0, y));
        let _ = sim.simulate(iced_test::simulator::click());
        sent_by(sim)
            .iter()
            .any(|m| matches!(m, Message::History(HistoryMsg::Toggle(s)) if *s == old))
    };
    // The row's top: the highest point over the subject that still opens it.
    let top = (0..60)
        .map(|d| subject.center_y() - d as f32)
        .take_while(|&y| opens(y))
        .last()
        .expect("the row");
    let dot = super::history::DOT_Y;
    assert!(
        (subject.center_y() - top - dot).abs() <= 1.5,
        "subject {} below the row's top, dot {dot}",
        subject.center_y() - top
    );
    assert!(dot < super::history::ROW_H / 2.0 - 4.0, "the dot mid-row");
}

/// The History view lists the project's commits, newest first: the name
/// that points at one, its subject, its short id, who and when. Pressed, a
/// commit opens to its message and files, each file read as the commit
/// left it — not a deleted one, which it did not leave — and its whole id
/// is there to copy.
#[test]
fn the_history_view_lists_commits_and_opens_one_to_its_files() {
    use crate::HistoryMsg;
    let (app, new, old) = history_app();
    let view = || sim_elem(super::history::history_tab(&app));
    assert!(shows(&mut view(), "Tax the total"));
    // Whole in its row, the opened commit's subject is not said again
    // under it.
    assert!(
        text_at(&mut view(), |t| t == "Tax the total", 1).is_none(),
        "the subject said twice"
    );
    assert!(shows(&mut view(), "main"));
    assert!(shows(&mut view(), "bbbbbbb by Mira Chen, 3 days ago"));
    assert!(
        shows(&mut view(), "Not each line."),
        "the body of the opened one"
    );
    assert!(shows(&mut view(), "2 files changed"));

    let sent = click(view(), "Start the shop");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::History(HistoryMsg::Toggle(s)) if *s == old)),
        "{sent:?}"
    );
    let sent = click(view(), "pricing.py");
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::History(HistoryMsg::OpenAt { sha, rel })
                if *sha == new && rel == "teashop/pricing.py"
        )),
        "{sent:?}"
    );
    let sent = click(view(), "legacy.py");
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, Message::History(HistoryMsg::OpenAt { .. }))),
        "a file the commit deleted is not there to read: {sent:?}"
    );
    let sent = click(view(), "Copy id");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::History(HistoryMsg::CopyId(s)) if *s == new)),
        "{sent:?}"
    );
}

/// This branch / All branches spans the row, two equal halves, each label
/// centred in its own: one hugging its labels at the row's start, with
/// nothing after it, looked unfinished. The half not chosen switches; the
/// chosen one has nothing to do.
#[test]
fn the_branch_switch_spans_the_row() {
    use crate::HistoryMsg;
    let (app, ..) = history_app();
    let view = || sim_elem(super::history::history_tab(&app));
    let mut sim = view();
    let this = text_at(&mut sim, |t| t == "This branch", 0).expect("This branch");
    let all = text_at(&mut sim, |t| t == "All branches", 0).expect("All branches");
    // The simulator's 1024 wide, less the header's 10 a side: halves
    // centred near a quarter and three quarters across.
    let quarter = (1024.0 - 20.0) / 4.0 + 10.0;
    assert!(
        (this.center_x() - quarter).abs() < 8.0,
        "This branch centred in the left half: {this:?}"
    );
    assert!(
        (all.center_x() - 3.0 * quarter + 10.0).abs() < 16.0,
        "All branches centred in the right half: {all:?}"
    );
    let sent = click(view(), "All branches");
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::History(HistoryMsg::AllBranches(true)))),
        "{sent:?}"
    );
    let sent = click(view(), "This branch");
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, Message::History(HistoryMsg::AllBranches(_)))),
        "the chosen half: {sent:?}"
    );
}

/// A page read for a filter of words or an author is drawn as one dashed
/// lane: its commits are not each other's parents, and a second lane drawn
/// for one read as a branch that is not there. The whole history keeps its
/// branches.
#[test]
fn a_filtered_history_draws_no_branches() {
    use crate::HistoryMsg;
    use clew_protocol::{LogCommit, LogPage};
    let (mut app, new, old) = history_app();
    // Two matches with a commit between them the filter left out.
    let page = |app: &App| LogPage {
        commits: vec![
            LogCommit {
                parents: vec!["c".repeat(40)],
                ..app.proj.git_log.commits[0].clone()
            },
            app.proj.git_log.commits[1].clone(),
        ],
        more: false,
    };
    app.proj.git_log.query = "tax".into();
    let loaded = HistoryMsg::Loaded {
        stamp: app.stamp(),
        generation: app.proj.git_log.generation,
        skip: 0,
        result: Ok(page(&app)),
    };
    let _ = app.update(Message::History(loaded));
    let g = &app.proj.git_log.graph;
    assert_eq!(app.proj.git_log.commits[0].sha, new);
    assert!(g.iter().all(|r| r.dashed && r.col == 0), "{g:?}");

    app.proj.git_log.query.clear();
    let loaded = HistoryMsg::Loaded {
        stamp: app.stamp(),
        generation: app.proj.git_log.generation,
        skip: 0,
        result: Ok(page(&app)),
    };
    let _ = app.update(Message::History(loaded));
    let g = &app.proj.git_log.graph;
    assert_eq!(app.proj.git_log.commits[1].sha, old);
    assert!(g.iter().all(|r| !r.dashed), "{g:?}");
}

/// Updates is the last of Settings' pages: what a reader sets up first
/// comes first, Clew's own updates after.
#[test]
fn updates_is_the_last_settings_page() {
    assert_eq!(
        crate::SettingsPage::ALL.last(),
        Some(&crate::SettingsPage::Updates)
    );
    assert_eq!(crate::SettingsPage::ALL[0], crate::SettingsPage::Appearance);
}

/// Settings → Usage and cost: what the key spent today and this month, by
/// feature and by call, at the model's price — read from the ledger as the
/// page opens.
#[test]
fn the_usage_page_says_what_the_key_spent() {
    use crate::app::usage::{ASK, EXPLAIN, Entry};
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Usage,
    )));
    assert!(shows(&mut sim_of(&app), "Loading…"));
    // Nothing called yet: the chart says so, not a row of empty stubs.
    let _ = app.update(Message::Usage(crate::UsageMsg::Read(Vec::new())));
    let mut page = sim_tall(super::usage::usage_page(&app));
    assert!(shows(&mut page, "No AI calls in these 30 days yet."));
    drop(page);
    let now = crate::app::usage::now_secs();
    let call = |purpose: &str, input: u64, output: u64| Entry {
        at: now,
        purpose: purpose.into(),
        model: "gpt-4o-mini".into(),
        input,
        cached: 0,
        written: 0,
        output,
    };
    let _ = app.update(Message::Usage(crate::UsageMsg::Read(vec![
        call(EXPLAIN, 1_000_000, 0),
        call(ASK, 0, 1_000_000),
    ])));
    let mut sim = sim_of(&app);
    for said in [
        "Today",
        "This month",
        "2 calls, 2M tokens",
        "$0.75",
        "This month by feature",
        "Explanations",
        "Latest calls",
    ] {
        assert!(shows(&mut sim, said), "{said:?}");
    }
    drop(sim);
    // Down the page, the prices the money is worked out at.
    let mut page = sim_tall(super::usage::usage_page(&app));
    assert!(shows(&mut page, "Prices"));
    // The chart says what a bar measures and when it runs; each call says
    // when, to the minute.
    for said in ["Cost per day", "Today, "] {
        assert!(shows(&mut page, said), "{said:?}");
    }
    assert!(!shows(&mut page, "No AI calls in these 30 days yet."));
    drop(page);
    // Prices Clew knows are said in a line, not three boxes to fill in;
    // Edit shows the boxes.
    app.usage.model = "gpt-4o-mini".into();
    let mut page = sim_tall(super::usage::usage_page(&app));
    assert!(shows(&mut page, "$0.15 in, $0.60 out, per million tokens"));
    assert!(!shows(&mut page, "per 1M tokens"), "boxes for known prices");
    drop(page);
    assert!(matches!(
        click(sim_tall(super::usage::usage_page(&app)), "Edit").as_slice(),
        [Message::Usage(crate::UsageMsg::EditPrices(true))]
    ));
    let _ = app.update(Message::Usage(crate::UsageMsg::EditPrices(true)));
    let mut page = sim_tall(super::usage::usage_page(&app));
    assert!(shows(&mut page, "per 1M tokens"));
    assert!(shows(&mut page, "Done"));
    assert!(!shows(&mut page, "Enter a number"));
    drop(page);
    // A price that is no number is said to be one, not taken silently.
    let _ = app.update(Message::Usage(crate::UsageMsg::Price(
        crate::app::usage::PriceField::Input,
        "abc".into(),
    )));
    let mut page = sim_tall(super::usage::usage_page(&app));
    assert!(shows(&mut page, "Enter a number."));
    drop(page);
    // And Done keeps the editor until it is one: pressed, it closed and
    // dropped the edit without a word. Cancel is the way out meanwhile,
    // back to the prices last kept.
    assert!(click(sim_tall(super::usage::usage_page(&app)), "Done").is_empty());
    assert!(matches!(
        click(sim_tall(super::usage::usage_page(&app)), "Cancel").as_slice(),
        [Message::Usage(crate::UsageMsg::EditPrices(false))]
    ));
    let _ = app.update(Message::Usage(crate::UsageMsg::Price(
        crate::app::usage::PriceField::Input,
        "0.2".into(),
    )));
    assert!(matches!(
        click(sim_tall(super::usage::usage_page(&app)), "Done").as_slice(),
        [Message::Usage(crate::UsageMsg::EditPrices(false))]
    ));
    assert!(
        !shows(&mut sim_tall(super::usage::usage_page(&app)), "Cancel"),
        "prices it can keep: Done alone"
    );
}

/// An empty call hierarchy, with the caret in a function, offers that
/// function's: it only said to right-click one (round-6 L17).
#[test]
fn an_empty_call_hierarchy_offers_the_carets_function() {
    let mut app = reader_app();
    app.proj.call_graph = None;
    app.proj.explain.view = None;
    assert!(!shows(
        &mut sim_elem(super::panels::calls_tab(&app)),
        "Show for total()"
    ));
    app.proj.explain.view = Some(crate::explain::Node::Function {
        file: "src/lib.rs".into(),
        name: "total".into(),
        ordinal: 0,
    });
    assert!(matches!(
        click(sim_elem(super::panels::calls_tab(&app)), "Show for total()").as_slice(),
        [Message::Calls(CallsMsg::OfFunction)]
    ));
}

/// A balance that could not be checked for what Settings puts right has
/// the way there on the page, not "check the base URL in Settings" said
/// in Settings, with nothing to press.
#[test]
fn a_balance_check_that_failed_leads_to_its_setting() {
    let mut app = reader_app();
    app.llm_available = true;
    app.usage.tells_balance = true;
    app.usage.balance = crate::app::usage::Balance::Failed(
        "request failed: Connection refused (os error 111)".into(),
    );
    let mut page = sim_tall(super::usage::usage_page(&app));
    assert!(shows(&mut page, "nothing answered at that address"));
    assert!(!shows(&mut page, "in Settings"));
    // Named by what to check there: a button called "Settings", in
    // Settings, said nothing of where it went (L3).
    assert!(!shows(&mut page, "Settings"));
    drop(page);
    assert!(
        click(
            sim_tall(super::usage::usage_page(&app)),
            "Check the base URL"
        )
        .iter()
        .any(|m| matches!(
            m,
            Message::Settings(crate::SettingsMsg::Fix(
                crate::app::state::LlmField::BaseUrl
            ))
        )),
        "its Settings"
    );
}

/// The balance says what is left: an empty currency beside one with money
/// is left out; with none, the empty one is said.
#[test]
fn a_balance_leaves_out_an_empty_currency() {
    let said = |a: &[(&str, &str)]| {
        super::usage::balance_said(
            &a.iter()
                .map(|(c, v)| (c.to_string(), v.to_string()))
                .collect::<Vec<_>>(),
        )
    };
    assert_eq!(said(&[("USD", "0.00"), ("CNY", "72.01")]), "CN¥72.01");
    assert_eq!(
        said(&[("USD", "3.10"), ("CNY", "72.01")]),
        "$3.10, CN¥72.01"
    );
    assert_eq!(said(&[("USD", "0.00")]), "$0.00");
}

/// A model call the server made says what it used: kept, and counted to
/// the Ask answer it was for, whose cost is then said under it.
#[test]
fn a_reported_call_is_kept_and_counted_to_its_answer() {
    let mut app = reader_app();
    app.usage.entries = Some(Vec::new());
    for _ in 0..2 {
        let _ = app.handle_server_event(clew_protocol::Event::Usage {
            work: 42,
            purpose: crate::app::usage::ASK.into(),
            model: "gpt-4o-mini".into(),
            input: 1_000,
            cached: 0,
            written: 0,
            output: 500,
        });
    }
    assert_eq!(app.usage.entries.as_ref().map(Vec::len), Some(2));
    assert_eq!(app.answer_cost(42).as_deref(), Some("3k tokens, $0.0009"));
    assert!(app.answer_cost(7).is_none(), "another answer spent nothing");
    // A call that said nothing of what it used is no entry.
    let _ = app.handle_server_event(clew_protocol::Event::Usage {
        work: 43,
        purpose: crate::app::usage::EXPLAIN.into(),
        model: "gpt-4o-mini".into(),
        input: 0,
        cached: 0,
        written: 0,
        output: 0,
    });
    assert_eq!(app.usage.entries.as_ref().map(Vec::len), Some(2));
}

/// Explaining says what it is likely to cost before it is asked for: the
/// count of calls, their tokens and their money.
#[test]
fn explaining_says_what_it_will_likely_cost() {
    let mut app = reader_app();
    app.llm_available = true;
    let estimate = app.explain_estimate(45, 0).expect("an estimate");
    let said = estimate.figures(crate::app::setup::calls_in_all(45));
    assert!(
        said.starts_with("About 46 AI calls, ") && said.contains("tokens"),
        "{said:?}"
    );
    assert!(!estimate.from_history, "no explanations in the ledger yet");
    // The Overview written once the pass is done is one of the calls, and
    // its tokens are among the figure's: a typical call for each of the
    // pass's own, and the Overview's prompt and answer — longer by a line
    // for each file and folder the pass explains.
    assert_eq!(estimate.tokens, 45 * (1_400 + 300) + 2_400 + 6_500);
    let of_twelve = app.explain_estimate(45, 12).expect("an estimate");
    assert_eq!(of_twelve.tokens - estimate.tokens, 12 * 220);
    assert_eq!(
        app.explain_estimate(0, 12),
        None,
        "nothing to explain, nothing to say"
    );
    app.llm_available = false;
    assert_eq!(app.explain_estimate(45, 0), None, "no key, no estimate");
}

/// "Check now" says what it is doing, on the page it was pressed on: its
/// answer went only to the status bar the Settings window covers, so it
/// seemed to do nothing. While a check runs the button says "Checking…"
/// and cannot be pressed again; after, the page says what it found.
#[test]
fn check_now_says_what_it_found_on_its_page() {
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Updates,
    )));
    assert!(
        !shows(&mut sim_of(&app), "Clew is up to date"),
        "before any check"
    );
    app.update.checking = true;
    assert!(shows(&mut sim_of(&app), "Checking…"));
    let sent = click(sim_of(&app), "Checking…");
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, Message::Updater(crate::UpdaterMsg::Check))),
        "a second check while one runs: {sent:?}"
    );
    let release = clew_core::update::Release {
        version: crate::updater::current_version(),
        notes: String::new(),
        dmg_url: None,
    };
    let _ = app.update(Message::Updater(crate::UpdaterMsg::Checked {
        manual: true,
        result: Ok(release),
    }));
    assert!(!app.update.checking);
    assert!(shows(&mut sim_of(&app), "Clew is up to date"));
    assert!(shows(&mut sim_of(&app), "Check now"));

    let _ = app.update(Message::Updater(crate::UpdaterMsg::Checked {
        manual: true,
        result: Err("no network".into()),
    }));
    assert!(shows(&mut sim_of(&app), "Update check failed: no network"));
}

/// A form's segmented control is as wide as the pickers above and below it,
/// in equal parts: Mode's System / Light / Dark hugged their words and sat
/// short of the theme pickers.
#[test]
fn a_forms_switch_is_as_wide_as_its_pickers() {
    let mut app = reader_app();
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::Appearance,
    )));
    let mut sim = sim_of(&app);
    let centre =
        |sim: &mut Sim<'_>, t: &'static str| text_at(sim, move |c| c == t, 0).expect(t).center_x();
    let (system, light, dark) = (
        centre(&mut sim, "System"),
        centre(&mut sim, "Light"),
        centre(&mut sim, "Dark"),
    );
    // Equal parts of exactly the picker's width (less the trough's 2 a
    // side and the 2 between parts): their centres a part and a gap apart.
    // At 8 more it started 8 px left of the pickers.
    let step = (super::form::PICK_W - 4.0 - 2.0 * 2.0) / 3.0 + 2.0;
    assert!(
        ((light - system) - step).abs() < 1.0,
        "{system} {light} {dark}"
    );
    assert!(
        ((dark - light) - step).abs() < 1.0,
        "{system} {light} {dark}"
    );
}

/// A page put away from over the code (Statistics here) brings the code
/// back where the reader left it: the code view, drawn afresh under it,
/// started at the top. Nothing is scrolled for a view at the top already,
/// nor while the page is still up.
#[test]
fn a_page_put_away_leaves_the_code_where_it_was() {
    let mut app = reader_app();
    app.proj.panes[0].as_mut().unwrap().scroll_y = 480.0;
    app.panes_covered = false;
    assert!(app.sync_panes_uncovered().is_none(), "nothing covered it");
    app.proj.stats.showing = true;
    assert!(app.sync_panes_uncovered().is_none(), "still covered");
    assert!(app.panes_covered);
    app.proj.stats.showing = false;
    assert!(app.sync_panes_uncovered().is_some(), "scrolled back");
    assert!(app.sync_panes_uncovered().is_none(), "once");
    app.proj.panes[0].as_mut().unwrap().scroll_y = 0.0;
    app.proj.stats.showing = true;
    let _ = app.sync_panes_uncovered();
    app.proj.stats.showing = false;
    assert!(app.sync_panes_uncovered().is_none(), "at the top already");
}

/// An AI action asked with no key opens the Language model page saying why,
/// the keyboard in its key field: it opened on the form with no word of it.
/// The word goes as Settings closes.
#[test]
fn an_ai_action_without_a_key_says_why_settings_opened() {
    let mut app = reader_app();
    app.settings.key.clear();
    let _ = app.update(Message::Settings(crate::SettingsMsg::NeedKey));
    assert!(app.settings.open);
    assert_eq!(app.settings.page, crate::SettingsPage::LanguageModel);
    assert!(shows(&mut sim_of(&app), "That needs an AI model"));
    let _ = app.update(Message::Settings(crate::SettingsMsg::Close));
    let _ = app.update(Message::Settings(crate::SettingsMsg::OpenAt(
        crate::SettingsPage::LanguageModel,
    )));
    assert!(
        !shows(&mut sim_of(&app), "That needs an AI model"),
        "opened by hand: nothing asked for it"
    );
}

/// Go to File (Ctrl+P, the key the field over the window shows) with no file
/// by the name typed offers the commands that have it: "settings" said only
/// "No matches", though that field says it searches commands too. A name
/// that is a file's lists the files as before.
#[test]
fn go_to_file_offers_the_commands_no_file_is_named_after() {
    let mut app = reader_app();
    let _ = app.update(Message::Nav(NavMsg::FinderOpened(
        crate::session::finder::FinderMode::Files,
    )));
    let _ = app.update(Message::Nav(NavMsg::FinderQueryChanged("settings".into())));
    assert!(
        app.proj.finder.bar_fallback,
        "nothing of the project by that name"
    );
    assert!(!app.proj.finder.results.is_empty());
    {
        let mut sim = sim_of(&app);
        assert!(!shows(&mut sim, "No matches"));
        assert!(shows(&mut sim, "Settings"), "a Settings command offered");
    }
    let _ = app.update(Message::Nav(NavMsg::FinderQueryChanged(":".into())));
    assert!(
        !app.proj.finder.bar_fallback,
        "a line asked for is not searched"
    );
}

/// The History view with the sidebar on it, nothing asked yet.
fn history_shown(mut app: App) -> App {
    app.show_left_sidebar = true;
    app.sidebar = crate::SidebarTab::History;
    app
}

/// A History page read for the view as it stands.
fn history_page(app: &App, result: Result<clew_protocol::LogPage, String>) -> Message {
    Message::History(crate::HistoryMsg::Loaded {
        stamp: app.stamp(),
        generation: app.proj.git_log.generation,
        skip: 0,
        result,
    })
}

/// The History view reads what it shows whenever it shows and has not
/// asked — after a new project, or a tutorial's sample put away, it stayed
/// on "Reading The History…": nothing read it again.
#[test]
fn the_history_view_reads_again_once_it_has_not_asked() {
    let mut app = history_shown(reader_app());
    app.proj.git_log.asked = false;
    let _ = app.update(Message::Noop);
    assert!(app.proj.git_log.asked, "read on the next update");
    // Not shown: nothing read.
    app.sidebar = crate::SidebarTab::Files;
    app.proj.git_log.asked = false;
    let _ = app.update(Message::Noop);
    assert!(!app.proj.git_log.asked);
}

/// A filter is read once its typing settles, not for each key: each key
/// walked the whole history.
#[test]
fn the_history_filter_is_read_once_it_settles() {
    use crate::HistoryMsg;
    let mut app = history_shown(reader_app());
    app.proj.git_log.asked = true;
    let _ = app.update(Message::History(HistoryMsg::Query("ta".into())));
    let first = app.proj.git_log.typed;
    let _ = app.update(Message::History(HistoryMsg::Query("tax".into())));
    assert!(app.proj.git_log.asked, "not read for a key");
    let _ = app.update(Message::History(HistoryMsg::QuerySettled(first)));
    assert!(
        !app.proj.git_log.loading,
        "an earlier key's settling reads nothing"
    );
    let last = app.proj.git_log.typed;
    let _ = app.update(Message::History(HistoryMsg::QuerySettled(last)));
    assert!(app.proj.git_log.loading, "the last key's settling reads it");
}

/// A first page that failed clears what the last filter showed — it
/// stayed under the new chip as if it matched; one file's commits, followed
/// across renames, are drawn apart.
#[test]
fn a_failed_or_followed_history_page_is_shown_for_what_it_is() {
    let (mut app, ..) = history_app();
    app.proj.git_log.path = Some("teashop/legacy.py".into());
    let failed = history_page(&app, Err("refused".into()));
    let _ = app.update(failed);
    assert!(app.proj.git_log.commits.is_empty() && app.proj.git_log.graph.is_empty());
    assert_eq!(app.proj.git_log.error.as_deref(), Some("refused"));

    let (mut app, new, old) = history_app();
    let page = clew_protocol::LogPage {
        commits: app.proj.git_log.commits.clone(),
        more: false,
    };
    let project = app.proj.project.as_mut().unwrap();
    project.files = std::sync::Arc::new(vec![crate::fs_scan::FileEntry {
        abs: project.root.join("teashop/pricing.py"),
        rel: "teashop/pricing.py".into(),
    }]);
    app.proj.git_log.path = Some("teashop/pricing.py".into());
    let loaded = history_page(&app, Ok(page));
    let _ = app.update(loaded);
    assert_eq!(app.proj.git_log.commits.len(), 2, "{new} {old}");
    assert!(app.proj.git_log.graph.iter().all(|r| r.dashed));
}

/// A changed file pressed while it is the one being read shows its Diff at
/// once — no load was coming to show it after, and the Diff came on at the
/// file's next opening, long after. What waits for a file is dropped when
/// another opens first, or it fails to.
#[test]
fn history_opens_answer_the_next_file_only() {
    use crate::HistoryMsg;
    let mut app = reader_app();
    let sent = crate::app::tests::run_task(app.update(Message::History(HistoryMsg::OpenChanged(
        "src/lib.rs".into(),
    ))));
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Editor(crate::EditorMsg::ToggleDiff))),
        "{sent:?}"
    );
    assert!(app.proj.diff_after_open.is_none(), "nothing left waiting");

    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.proj.diff_after_open = Some(root.join("a.py"));
    app.proj.time_travel_after_open = Some((root.join("a.py"), "a".repeat(40)));
    let _ = app.after_history_open(&root.join("b.py"));
    assert!(app.proj.diff_after_open.is_none() && app.proj.time_travel_after_open.is_none());

    app.proj.diff_after_open = Some(root.join("a.py"));
    app.forget_history_open(&root.join("a.py"));
    assert!(app.proj.diff_after_open.is_none());
}

/// M4 (round 6): a compiled file among the uncommitted changes was pressed
/// like the rest — it closed what was open for "binary file" and became a
/// stop on the trail. It is listed, quiet and inert; a text file still
/// opens.
#[test]
fn a_binary_uncommitted_file_is_listed_but_not_opened() {
    use crate::HistoryMsg;
    assert!(super::history::binary_name(
        "teashop/__pycache__/a.cpython-313.pyc"
    ));
    assert!(super::history::binary_name("logo.PNG"));
    assert!(!super::history::binary_name("teashop/pricing.py"));
    assert!(!super::history::binary_name("Makefile"));
    let mut app = history_shown(reader_app());
    app.proj.git_status = [
        ("src/widget.rs".to_string(), 'M'),
        ("src/__pycache__/widget.cpython-313.pyc".to_string(), 'U'),
    ]
    .into_iter()
    .collect();
    app.proj.git_log.changes_open = true;
    assert!(click(sim_of(&app), "widget.cpython-313.pyc").is_empty());
    let sent = click(sim_of(&app), "widget.rs");
    assert!(
        sent.iter().any(
            |m| matches!(m, Message::History(HistoryMsg::OpenChanged(r)) if r == "src/widget.rs")
        ),
        "{sent:?}"
    );
}

/// A commit whose read failed is read again when opened again; it was
/// cached, failed, for good.
#[test]
fn a_commit_read_that_failed_is_read_again() {
    use crate::HistoryMsg;
    let (mut app, new, _) = history_app();
    app.proj
        .git_log
        .details
        .insert(new.clone(), Err("timed out".into()));
    app.proj.git_log.open = None;
    let _ = app.update(Message::History(HistoryMsg::Toggle(new.clone())));
    assert_eq!(app.proj.git_log.open.as_deref(), Some(new.as_str()));
    assert!(!app.proj.git_log.details.contains_key(&new), "asked again");
}

/// The check pressed in Settings ends its own "Checking…": the one at
/// startup answering meanwhile left it pressable again — and a startup
/// check that failed is no red line in Settings.
#[test]
fn only_the_pressed_check_ends_checking() {
    let mut app = reader_app();
    app.update.checking = true;
    let _ = app.update(Message::Updater(crate::UpdaterMsg::Checked {
        manual: false,
        result: Err("offline".into()),
    }));
    assert!(app.update.checking);
    assert!(app.update.last_check.is_none());
}

/// The Diff of a file git does not track is the file, every line added —
/// it said only "No diff … not tracked by git".
#[test]
fn an_untracked_files_diff_is_every_line_added() {
    let mut app = reader_app();
    let (abs, rel, total) = {
        let v = app.active_viewer().unwrap();
        (v.abs.clone(), v.rel.clone(), v.source.lines().count())
    };
    // One git ignores — or a project that is no repository — is answered
    // as an untracked file is: it was shown against a HEAD there is not.
    app.proj.diff_pending = Some((6, abs.clone()));
    let _ = app.on_diff_loaded(6, abs.clone(), rel.clone(), Ok(None));
    assert!(app.proj.diff.is_none(), "not shown as about to be added");
    assert!(app.status.contains("isn't tracked"), "{}", app.status);
    app.proj.git_status.insert(rel.clone(), 'U');
    app.proj.diff_pending = Some((7, abs.clone()));
    let _ = app.on_diff_loaded(7, abs.clone(), rel.clone(), Ok(None));
    let diff = app.proj.diff.as_ref().expect("a diff shown");
    assert_eq!(diff.abs, abs);
    let added = diff
        .lines
        .iter()
        .filter(|l| l.kind == crate::git::DiffKind::Add)
        .count();
    assert_eq!(added, total);
    // Drawn as the file reads: indented lines keep their indent.
    let source = app.active_viewer().unwrap().source.clone();
    let drawn: Vec<&str> = diff
        .runs
        .iter()
        .filter(|r| r.kind == crate::git::DiffKind::Add)
        .flat_map(|r| r.text.lines())
        .collect();
    let want: Vec<String> = source
        .lines()
        .map(super::panes::diff_display_text)
        .collect();
    assert_eq!(drawn, want);
    // Nothing is hidden before its first line, nor after its last.
    assert!(
        diff.runs
            .iter()
            .all(|r| r.kind != crate::git::DiffKind::Hunk)
    );
    assert!(!diff.hides_tail());
    // Read again after a save made elsewhere, it is still every line added:
    // it said "No uncommitted changes".
    app.proj.diff_refresh = Some(8);
    let _ = app.on_diff_loaded(8, abs.clone(), rel, Ok(None));
    let again = app.proj.diff.as_ref().expect("still shown");
    assert_eq!(
        again
            .lines
            .iter()
            .filter(|l| l.kind == crate::git::DiffKind::Add)
            .count(),
        total
    );
}

/// A search result longer than its row is cut with an ellipsis, each piece
/// keeping its colour and mark: it was clipped mid-letter at the panel's
/// edge ("Discounts an order can earn. Each or").
#[test]
fn a_long_search_result_ends_in_an_ellipsis() {
    crate::fonts::load();
    let shown = "Discounts an order can earn. Each one is checked in turn";
    let pieces = vec![
        ("Discounts".to_string(), Some(1), true),
        (
            " an order can earn. Each one is checked in turn".to_string(),
            None,
            false,
        ),
    ];
    let room = super::steady::width_of("Discounts an order", super::ts::BODY, crate::fonts::UI);
    let fit = super::sidebar::fit_pieces(pieces.clone(), shown, room);
    let joined: String = fit.iter().map(|(p, ..)| p.as_str()).collect();
    assert!(joined.ends_with('…'), "{joined}");
    assert!(joined.starts_with("Discounts an"), "{joined}");
    assert!(
        super::steady::width_of(&joined, super::ts::BODY, crate::fonts::UI) <= room + 0.5,
        "{joined}"
    );
    assert_eq!(
        fit[0],
        ("Discounts".to_string(), Some(1), true),
        "mark kept"
    );
    // What fits is left whole, with no ellipsis.
    assert_eq!(
        super::sidebar::fit_pieces(pieces.clone(), shown, 10_000.0),
        pieces
    );
}

/// A server program of the reader's own is added from a form of its own,
/// headed as such, its Add on a row of its own — it sat in the chosen
/// list's card with no heading, its Use on the Arguments row.
#[test]
fn a_server_program_is_added_from_a_form_of_its_own() {
    let mut app = reader_app();
    app.proj.lang_drafts.server_language = Some("python".into());
    app.proj.lang_drafts.server_command = "pyright-langserver".into();
    let mut sim = sim_tall(super::connect::languages_section(&app));
    assert!(sim.find("Add a server program").is_ok());
    assert!(
        sim.find("Server programs").is_err(),
        "no list while none is chosen"
    );
    let _ = sim.click("Add");
    assert!(
        sim.into_messages().any(|m| matches!(
            m,
            Message::Languages(crate::LanguagesMsg::UseDraft(
                crate::LangField::ServerCommand
            ))
        )),
        "Add uses the draft"
    );
}

/// A call this window makes itself is counted where the window shows it —
/// the ledger as read, and the Ask answer it was for — not only kept in
/// the file: the Usage page and a local answer's cost knew nothing of it.
#[test]
fn a_local_call_is_counted_where_it_is_shown() {
    let mut app = reader_app();
    app.usage.entries = Some(Vec::new());
    let meter = crate::App::local_meter();
    meter(clew_core::llm::Spent {
        provider: clew_core::llm::Provider::OpenAI,
        model: "gpt-4o-mini".into(),
        usage: clew_core::llm::Usage {
            input: 1_000,
            cached: 0,
            written: 0,
            output: 500,
        },
        purpose: crate::app::usage::ASK.into(),
        work: 77,
    });
    app.take_local_spent();
    assert_eq!(app.usage.entries.as_ref().map(Vec::len), Some(1));
    assert!(
        app.answer_cost(77).is_some(),
        "the answer shows what it cost"
    );
}

/// A folder's change dot counts only what the tree shows inside it: a
/// dot for `__pycache__/*.pyc`, hidden by the tree, or for a deleted file,
/// led nowhere; a tracked file in a folder the tree otherwise leaves out is
/// listed, and counts.
#[test]
fn a_folder_marks_only_the_changes_the_tree_shows() {
    use super::sidebar::tree_holds;
    use crate::fs_scan::DirNode;
    let dir = |dirs: Vec<(&str, DirNode)>, files: &[&str]| DirNode {
        dirs: dirs.into_iter().map(|(n, d)| (n.to_string(), d)).collect(),
        files: files.iter().map(|f| f.to_string()).collect(),
    };
    let shop = dir(
        vec![(
            "node_modules",
            dir(vec![("pkg", dir(vec![], &["index.js"]))], &[]),
        )],
        &["cart.py"],
    );
    assert!(tree_holds(&shop, "cart.py"));
    assert!(!tree_holds(&shop, "__pycache__/cart.cpython-313.pyc"));
    assert!(!tree_holds(&shop, "gone.py"), "deleted: not in the tree");
    assert!(tree_holds(&shop, "node_modules/pkg/index.js"), "tracked");
    assert!(!tree_holds(&shop, "node_modules/pkg/other.js"));
}

/// A walkthrough that failed keeps its row, saying why, with Try again; a
/// function's own Explain that failed says why on its note, and the
/// explaining chip names the function a single Explain is for, not the
/// project's count ("Explaining 0/45" beside "one AI call").
#[test]
fn ai_failures_are_said_where_the_action_was_taken() {
    let mut app = reader_app();
    app.proj.walk.failed = Some((
        "checkout".into(),
        "request failed: Connection refused".into(),
    ));
    {
        // Kept as it failed, said plainly — the one sentence every AI
        // failure says — in the language spoken.
        let mut sim = sim_elem(super::sidebar::walk_library(&app));
        assert!(
            shows(&mut sim, "couldn't reach the AI provider"),
            "the failed row is gone"
        );
        assert!(shows(&mut sim, "Try again"));
    }
    {
        // In a sidebar's width, its title and why it failed each run
        // across the row, and its Try again comes under them: beside the
        // controls the reason was a column a word or two wide, five lines
        // tall, and the title a word a line. And where it says to check
        // the base URL, the way there is beside Try again.
        crate::app::tests::isolated_data_dir();
        crate::fonts::load();
        let width = 260.0;
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 400.0),
            super::sidebar::walk_library(&app),
        );
        let again = text_at(&mut sim, |t| t == "Try again", 0).expect("Try again");
        let why = text_at(&mut sim, |t| t.starts_with("Failed: "), 0).expect("why");
        let title = text_at(&mut sim, |t| t.contains("checkout"), 0).expect("its title");
        assert!(
            again.y >= why.y + why.height,
            "the ways forward under why: {why:?} {again:?}"
        );
        assert!(why.y >= title.y + title.height, "{title:?} {why:?}");
        assert!(why.width > width * 0.6, "across the row: {why:?}");
        let settings = text_at(&mut sim, |t| t == "Settings", 0).expect("Settings");
        assert!(
            (settings.y - again.y).abs() < 2.0 && settings.x > again.x,
            "beside Try again: {settings:?} {again:?}"
        );
        drop(sim);
        let sent = click_nth(
            iced_test::Simulator::with_size(
                Default::default(),
                Size::new(width, 400.0),
                super::sidebar::walk_library(&app),
            ),
            "Settings",
            0,
        );
        assert!(
            sent.iter().any(|m| matches!(
                m,
                Message::Settings(crate::SettingsMsg::Fix(
                    crate::app::state::LlmField::BaseUrl
                ))
            )),
            "{sent:?}"
        );
    }
    {
        // Refused for its key: the way to the key, as every other AI
        // failure has — only an unreached base URL had a Settings here.
        let mut app = reader_app();
        app.proj.walk.failed = Some(("checkout".into(), "HTTP 401: invalid api key".into()));
        let sent = click(sim_elem(super::sidebar::walk_library(&app)), "Settings");
        assert!(
            sent.iter().any(|m| matches!(
                m,
                Message::Settings(crate::SettingsMsg::Fix(crate::app::state::LlmField::Key))
            )),
            "{sent:?}"
        );
    }

    let node = crate::explain::Node::Function {
        file: std::path::PathBuf::from("/p/src/lib.rs"),
        name: "helper".into(),
        ordinal: 0,
    };
    app.proj.explain.running = true;
    app.proj.explain.progress = Some((0, 45));
    app.proj.explain.pass_target = Some(node);
    let (said, _) = super::statusbar::explain_label_for_tests(&app).unwrap();
    assert_eq!(said, "Explaining helper()…");
    // M17: beside an older failure, what is under way keeps its words, and
    // the failure's give way: its progress was squeezed to "✦ … ×".
    app.say_failure(
        "Couldn't narrate the run with AI: couldn't reach the AI provider (nothing answered at that address) — showing its stops as recorded".into(),
        None,
        crate::app::state::FailureOf::Walkthrough,
    );
    let size = Size::new(1100.0, 700.0);
    app.window_width = size.width;
    app.window_height = size.height;
    let mut sim = sim_sized(&app, size);
    assert!(
        shows(&mut sim, "Explaining helper()…"),
        "the work under way, cut short beside an older failure"
    );
    assert!(
        text_at(&mut sim, |t| t.starts_with("Couldn't narrate"), 0).is_some(),
        "the failure stands, its words cut"
    );
}

/// A right-click on a row of the file tree opens its menu where the
/// pointer is — the row named first, then where — and the menu's rows say
/// what they do.
#[test]
fn a_right_click_on_a_tree_row_opens_its_menu_at_the_pointer() {
    let size = iced::Size::new(1000.0, 640.0);
    let mut app = sidebar_app(size);
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: vec![(
            "src".into(),
            crate::fs_scan::DirNode {
                dirs: Vec::new(),
                files: vec!["main.rs".into()],
            },
        )],
        files: vec!["README.md".into()],
    };
    let row = {
        let mut sim = sim_sized(&app, size);
        text_at(&mut sim, |t| t == "README.md", 0).expect("the file's row is on screen")
    };
    let at = row.center();
    let mut renderer = renderer();
    let mut ui = UserInterface::build(crate::ui::view(&app), size, Cache::default(), &mut renderer);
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
    drop(ui);
    let menu: Vec<&Message> = messages
        .iter()
        .filter(|m| {
            matches!(
                m,
                Message::Project(ProjectMsg::TreeMenuFor { .. } | ProjectMsg::TreeMenuAt { .. })
            )
        })
        .collect();
    assert!(
        matches!(
            menu.as_slice(),
            [
                Message::Project(ProjectMsg::TreeMenuFor { rel, dir: false }),
                Message::Project(ProjectMsg::TreeMenuAt { x, y }),
            ] if rel == "README.md" && (x - at.x).abs() < 0.5 && (y - at.y).abs() < 0.5
        ),
        "{messages:?}"
    );
    for message in messages {
        let _ = app.update(message);
    }
    let tree_menu = app.proj.tree_menu.as_ref().expect("the menu is up");
    assert_eq!(
        (tree_menu.rel.as_str(), tree_menu.dir),
        ("README.md", false)
    );
    let mut sim = sim_sized(&app, size);
    for label in [
        "Open",
        "Open to the Side",
        "Copy Path",
        "Copy Relative Path",
    ] {
        assert!(shows(&mut sim, label), "{label} is in the menu");
    }
    // It opens where the pointer was: its first row just below and right
    // of it, its words at every menu's inset (the panel's, the row's, the
    // mark's room: 40).
    let open = text_at(&mut sim, |t| t == "Open", 0).unwrap();
    assert!(
        open.x > at.x && open.x <= at.x + 40.5 && open.y > at.y && open.y < at.y + 40.0,
        "{open:?} vs {at:?}"
    );
    let sent = click_nth(sim_sized(&app, size), "Copy Relative Path", 0);
    assert!(
        sent.iter().any(|m| matches!(
            m,
            Message::Project(ProjectMsg::TreeMenuAct(
                crate::app::state::TreeAct::CopyRelativePath
            ))
        )),
        "{sent:?}"
    );
    drop(sim);

    // A folder's menu expands or collapses it in place of opening it.
    app.proj.expanded.remove("src");
    app.proj.tree_menu = Some(crate::app::state::TreeMenu {
        rel: "src".into(),
        dir: true,
        x: at.x,
        y: at.y,
    });
    let mut sim = sim_sized(&app, size);
    assert!(shows(&mut sim, "Expand Folder"));
    assert!(!shows(&mut sim, "Open to the Side"));
}

/// The file tree menu's last row: showing the file where this platform's
/// own file manager is named.
fn reveal_row() -> &'static str {
    if cfg!(target_os = "macos") {
        "Show in Finder"
    } else if cfg!(target_os = "windows") {
        "Show in Explorer"
    } else {
        "Show in File Manager"
    }
}

/// A menu is the keyboard's too: ↓ puts the ring on its first row (↑ on
/// its last), the arrows walk its rows, saying each, and Enter presses the
/// one it is on. They did nothing: a menu was the mouse's alone.
#[test]
fn the_arrows_walk_a_menu_and_enter_presses_its_row() {
    use keyboard::Key;
    use keyboard::key::Named;
    let size = iced::Size::new(1000.0, 640.0);
    let mut app = sidebar_app(size);
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: Vec::new(),
        files: vec!["README.md".into()],
    };
    app.proj.tree_menu = Some(crate::app::state::TreeMenu {
        rel: "README.md".into(),
        dir: false,
        x: 120.0,
        y: 120.0,
    });
    let none = keyboard::Modifiers::empty();
    let mut driven = Driven::sized(&app, size);
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    assert!(app.ring.is_some(), "the ring is up on the menu");
    assert_eq!(app.status, "Open", "on its first row");
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    assert_eq!(app.status, "Open to the Side");
    let _ = driven.key(&mut app, Key::Named(Named::ArrowUp), none);
    assert_eq!(app.status, "Open");
    assert!(app.proj.tree_menu.is_some(), "walked, not pressed");
    // ↑ first: its last row.
    app.ring = None;
    let mut driven = Driven::sized(&app, size);
    let _ = driven.key(&mut app, Key::Named(Named::ArrowUp), none);
    assert_eq!(app.status, reveal_row(), "on its last row");
    let _ = driven.key(&mut app, Key::Named(Named::ArrowUp), none);
    let row = app.status.clone();
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.proj.tree_menu.is_none(), "{row:?} was not pressed");
}

/// A menu's ring goes with the menu, and the keys go back where they
/// were. Walked with ↓ and put away with Esc, the code's menu left the keys
/// nowhere: j moved nothing until the code was clicked. A row pressed with
/// Enter left the ring up, on a control of the window whose name took the
/// status line from what the row had said. The tree, which gives up the
/// keys while its menu is up, has them again as it goes. And with a menu
/// up, the reading keys are the menu's: under the Tools menu they moved
/// the code.
#[test]
fn a_menus_ring_goes_with_it_and_the_keys_go_back() {
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let size = iced::Size::new(1000.0, 640.0);
    let mut app = sidebar_app(size);
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: Vec::new(),
        files: vec!["README.md".into(), "main.py".into()],
    };
    let caret = |app: &App| app.proj.panes[0].as_ref().and_then(|v| v.caret);
    app.code_focused = true;
    if let Some(v) = app.proj.panes[0].as_mut() {
        v.caret = Some((2, 0));
    }
    let mut driven = Driven::sized(&app, size);
    // Under the Tools menu, j and → are the menu's, not the code's.
    app.show_tools_menu = true;
    let _ = driven.send(&mut app, &[]);
    let _ = driven.key(&mut app, Key::Character("j".into()), none);
    let _ = driven.key(&mut app, Key::Named(Named::ArrowRight), none);
    assert_eq!(
        caret(&app),
        Some((2, 0)),
        "the code under the menu kept still"
    );
    assert!(app.show_tools_menu);
    let _ = driven.key(&mut app, Key::Named(Named::Escape), none);
    assert!(!app.show_tools_menu);
    // The code's menu, from the keyboard in the code.
    let _ = driven.key(&mut app, Key::Named(Named::ContextMenu), none);
    assert!(app.proj.context_menu.is_some(), "the code's menu");
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    assert!(app.ring.is_some(), "walked");
    let _ = driven.key(&mut app, Key::Named(Named::Escape), none);
    assert!(
        app.proj.context_menu.is_none(),
        "the menu went with the ring"
    );
    assert!(app.ring.is_none());
    assert!(app.code_focused, "the keys are the code's again");
    let _ = driven.key(&mut app, Key::Character("j".into()), none);
    assert_eq!(caret(&app), Some((3, 0)), "j moves the caret");

    // The tree's menu, the tree holding the keys.
    app.code_focused = false;
    app.proj.tree_cursor = Some("main.py".into());
    driven.focus(&app, super::files_tree_keys_id());
    let _ = driven.send(&mut app, &[]);
    assert!(app.tree_focused, "the tree has the keys");
    let _ = driven.key(&mut app, Key::Named(Named::F10), keyboard::Modifiers::SHIFT);
    assert!(app.proj.tree_menu.is_some(), "the tree's menu");
    let _ = driven.key(&mut app, Key::Named(Named::ArrowUp), none);
    assert_eq!(app.status, reveal_row(), "on its last row");
    // Up to Copy Relative Path, and pressed.
    while app.status != "Copy Relative Path" {
        let said = app.status.clone();
        let _ = driven.key(&mut app, Key::Named(Named::ArrowUp), none);
        assert_ne!(app.status, said, "stuck on {said:?}");
    }
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.proj.tree_menu.is_none(), "pressed");
    assert!(app.ring.is_none(), "the ring went with the menu");
    let _ = driven.send(&mut app, &[]);
    assert!(app.status.starts_with("Copied"), "{:?}", app.status);
    assert!(app.tree_focused, "the keys are the tree's again");
}

/// M10: a menu opened from the keys — ⇧F10, the Menu key — opens on its
/// first row: Enter runs it. With nothing chosen, Enter did nothing until
/// ↓ was pressed.
#[test]
fn a_menu_opened_from_the_keys_opens_on_its_first_row() {
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let size = iced::Size::new(1000.0, 640.0);
    let mut app = sidebar_app(size);
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: Vec::new(),
        files: vec!["README.md".into(), "main.py".into()],
    };
    let mut driven = Driven::sized(&app, size);
    app.code_focused = false;
    app.proj.tree_cursor = Some("main.py".into());
    driven.focus(&app, super::files_tree_keys_id());
    let _ = driven.send(&mut app, &[]);
    let _ = driven.key(&mut app, Key::Named(Named::F10), keyboard::Modifiers::SHIFT);
    let _ = driven.send(&mut app, &[]);
    assert!(app.proj.tree_menu.is_some(), "the tree's menu");
    assert!(app.ring.is_some(), "nothing chosen");
    assert_eq!(app.status, "Open", "not on its first row");
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    let _ = driven.send(&mut app, &[]);
    assert!(app.proj.tree_menu.is_none(), "Enter ran nothing");

    // The code's, from the Menu key: on its first row too.
    app.code_focused = true;
    if let Some(v) = app.proj.panes[0].as_mut() {
        v.caret = Some((2, 0));
    }
    let _ = driven.send(&mut app, &[]);
    let _ = driven.key(&mut app, Key::Named(Named::ContextMenu), none);
    let _ = driven.send(&mut app, &[]);
    assert!(app.proj.context_menu.is_some(), "the code's menu");
    assert!(app.ring.is_some(), "nothing chosen in the code's menu");
    // A right-click's menu opens as it did, nothing chosen.
    let _ = driven.key(&mut app, Key::Named(Named::Escape), none);
    let _ = driven.send(&mut app, &[]);
    let _ = app.update(Message::Project(crate::ProjectMsg::TreeMenuFor {
        rel: "main.py".into(),
        dir: false,
    }));
    let _ = app.update(Message::Project(crate::ProjectMsg::TreeMenuAt {
        x: 40.0,
        y: 80.0,
    }));
    assert!(app.proj.tree_menu.is_some());
    assert!(app.ring.is_none(), "a right-click's menu chose a row");
}

/// Where the keys are once a menu worked from the keyboard has gone: the
/// opened file's after Open on the tree's menu (they went back to the tree
/// the ring came up from, and j walked the tree); the code's after a menu
/// the ring opened (Enter on View) is put away with Esc, and after the
/// ring on a menu is put away by another key and the menu then with Esc —
/// both left the keys nowhere.
#[test]
fn the_keys_land_where_a_keyboard_menu_leaves_them() {
    use keyboard::Key;
    use keyboard::key::Named;
    let none = keyboard::Modifiers::empty();
    let size = iced::Size::new(1000.0, 640.0);
    let mut app = sidebar_app(size);
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: Vec::new(),
        files: vec!["README.md".into(), "main.py".into()],
    };
    let caret = |app: &App| app.proj.panes[0].as_ref().and_then(|v| v.caret);
    let mut driven = Driven::sized(&app, size);

    // Open, from the tree's menu.
    app.code_focused = false;
    app.proj.tree_cursor = Some("main.py".into());
    driven.focus(&app, super::files_tree_keys_id());
    let _ = driven.send(&mut app, &[]);
    assert!(app.tree_focused, "the tree has the keys");
    let _ = driven.key(&mut app, Key::Named(Named::F10), keyboard::Modifiers::SHIFT);
    assert!(app.proj.tree_menu.is_some(), "the tree's menu");
    let mut steps = 0;
    while app.status != "Open" {
        let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
        steps += 1;
        assert!(steps < 10, "no Open row: {:?}", app.status);
    }
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    let _ = driven.send(&mut app, &[]);
    assert!(app.proj.tree_menu.is_none() && app.ring.is_none());
    assert!(
        app.code_focused,
        "the opened file has the keys: {:?}",
        app.status
    );
    assert!(!app.tree_focused, "not the tree the menu was opened from");

    // A menu the ring opened: Enter on View, then Esc.
    app.code_focused = true;
    if let Some(v) = app.proj.panes[0].as_mut() {
        v.caret = Some((2, 0));
    }
    let _ = driven.send(&mut app, &[]);
    let _ = driven.key(&mut app, Key::Named(Named::Tab), none);
    let mut steps = 0;
    while app.status != "View" {
        let _ = driven.key(&mut app, Key::Named(Named::Tab), none);
        steps += 1;
        assert!(steps < 80, "the ring never reached View");
    }
    let _ = driven.key(&mut app, Key::Named(Named::Enter), none);
    assert!(app.show_view_menu, "the View menu, from the ring");
    let _ = driven.key(&mut app, Key::Named(Named::Escape), none);
    assert!(!app.show_view_menu, "Esc put the menu away");
    assert!(app.ring.is_none());
    assert!(app.code_focused, "the keys are the code's again");
    let _ = driven.key(&mut app, Key::Character("j".into()), none);
    assert_eq!(caret(&app), Some((3, 0)), "j moves the caret");

    // The ring on the code's menu put away by another key, then the menu.
    let _ = driven.key(&mut app, Key::Named(Named::ContextMenu), none);
    assert!(app.proj.context_menu.is_some(), "the code's menu");
    let _ = driven.key(&mut app, Key::Named(Named::ArrowDown), none);
    assert!(app.ring.is_some(), "walked");
    let _ = driven.key(&mut app, Key::Character("j".into()), none);
    assert!(app.ring.is_none(), "put away by the key");
    let _ = driven.key(&mut app, Key::Named(Named::Escape), none);
    assert!(app.proj.context_menu.is_none());
    assert!(app.code_focused, "the keys are the code's again");
    let _ = driven.key(&mut app, Key::Character("j".into()), none);
    assert_eq!(caret(&app), Some((4, 0)), "j moves the caret");
}

/// ⇧F10 (or the Menu key) opens a menu from the keyboard, as a right-click
/// opens it: the file tree's for the row the keyboard rests on, by that
/// row; the code's at the caret, for where the caret is. Both were the
/// pointer's alone.
#[test]
fn shift_f10_opens_the_menu_of_what_the_keyboard_is_on() {
    use keyboard::Key;
    use keyboard::key::Named;
    let size = iced::Size::new(1000.0, 640.0);
    let mut app = sidebar_app(size);
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: Vec::new(),
        files: vec!["README.md".into(), "main.py".into(), "zeta.txt".into()],
    };
    app.code_focused = false;
    app.proj.tree_cursor = Some("main.py".into());
    let row = {
        let mut sim = sim_sized(&app, size);
        text_at(&mut sim, |t| t == "main.py", 0).expect("its row")
    };
    let mut driven = Driven::sized(&app, size);
    driven.focus(&app, super::files_tree_keys_id());
    let _ = driven.key(&mut app, Key::Named(Named::F10), keyboard::Modifiers::SHIFT);
    let menu = app.proj.tree_menu.as_ref().expect("the tree's menu");
    assert_eq!((menu.rel.as_str(), menu.dir), ("main.py", false));
    assert!(
        menu.y > row.y && menu.y < row.y + 2.0 * row.height + 16.0,
        "by its row: {menu:?} {row:?}"
    );
    assert!(menu.x < 300.0, "in the sidebar: {menu:?}");
    // Put away as a reader does, with Esc: opened from the keys, the ring
    // is on its first row, and goes with it.
    let _ = driven.key(
        &mut app,
        Key::Named(Named::Escape),
        keyboard::Modifiers::empty(),
    );
    assert!(app.proj.tree_menu.is_none() && app.ring.is_none());

    // The code's, at its caret.
    app.code_focused = true;
    let line = 3;
    if let Some(v) = app.proj.panes[0].as_mut() {
        v.caret = Some((line, 4));
    }
    let _ = app.update(Message::Editor(crate::EditorMsg::KeyPressed(
        Key::Named(Named::ContextMenu),
        keyboard::Modifiers::empty(),
    )));
    let menu = app.proj.context_menu.as_ref().expect("the code's menu");
    assert_eq!((menu.line, menu.col), (line, 4));
    // It knows its line, to open above it where there is no room below.
    let line_h = app.line_height();
    assert!(
        menu.line_top
            .is_some_and(|top| (menu.y - top - line_h).abs() < 0.5),
        "{menu:?}"
    );
    let panes = super::panes_rect(&app).expect("the panes");
    assert!(
        panes.contains(iced::Point::new(menu.x, menu.y)),
        "{menu:?} {panes:?}"
    );
    assert!(app.proj.tree_menu.is_none());

    // Not with a page over the code (the statistics, Weak Spots): the menu
    // opened over the page, for a line no one could see.
    app.proj.context_menu = None;
    let _ = app.update(Message::Overview(crate::OverviewMsg::ShowStats));
    assert!(super::pane_cover(&app).is_some_and(|c| c.is_page()));
    app.code_focused = true;
    let _ = app.update(Message::Editor(crate::EditorMsg::KeyPressed(
        Key::Named(Named::F10),
        keyboard::Modifiers::SHIFT,
    )));
    assert!(app.proj.context_menu.is_none(), "over the statistics");
    let _ = app.update(Message::Overview(crate::OverviewMsg::Close));
    // Nor under the large Ask window.
    app.ask_view = crate::AskView::Expanded;
    app.code_focused = true;
    let _ = app.update(Message::Editor(crate::EditorMsg::KeyPressed(
        Key::Named(Named::ContextMenu),
        keyboard::Modifiers::empty(),
    )));
    assert!(app.proj.context_menu.is_none(), "under Ask");
}

/// With a menu up, a right-click on another row puts it away and opens
/// that row's menu there, in the one click, as a desktop's menus do: it
/// only put the menu away, and a second right-click was needed. A left
/// click outside only puts it away; a right-click on the menu itself does
/// neither.
#[test]
fn a_right_click_outside_a_menu_opens_the_menu_of_what_it_is_on() {
    let size = iced::Size::new(1000.0, 640.0);
    let mut app = sidebar_app(size);
    app.proj.project.as_mut().unwrap().tree = crate::fs_scan::DirNode {
        dirs: vec![(
            "src".into(),
            crate::fs_scan::DirNode {
                dirs: Vec::new(),
                files: vec!["main.rs".into()],
            },
        )],
        files: vec!["README.md".into()],
    };
    let (readme, src) = {
        let mut sim = sim_sized(&app, size);
        (
            text_at(&mut sim, |t| t == "README.md", 0).expect("README.md's row"),
            text_at(&mut sim, |t| t == "src", 0).expect("src's row"),
        )
    };
    // The pointer moved to `at` and the `button` clicked there; what the
    // window was sent, applied.
    let click = |app: &mut App, at: iced::Point, button: mouse::Button| {
        let mut renderer = renderer();
        let mut ui =
            UserInterface::build(crate::ui::view(app), size, Cache::default(), &mut renderer);
        let mut messages = Vec::new();
        for event in [
            mouse::Event::CursorMoved { position: at },
            mouse::Event::ButtonPressed(button),
            mouse::Event::ButtonReleased(button),
        ] {
            let _ = ui.update(
                &[Event::Mouse(event)],
                mouse::Cursor::Available(at),
                &mut renderer,
                &mut clipboard::Null,
                &mut messages,
            );
        }
        drop(ui);
        for message in messages.clone() {
            let _ = app.update(message);
        }
        messages
    };
    let open_on = |app: &App| app.proj.tree_menu.as_ref().map(|m| m.rel.clone());
    let _ = click(&mut app, readme.center(), mouse::Button::Right);
    assert_eq!(open_on(&app).as_deref(), Some("README.md"));
    let sent = click(&mut app, src.center(), mouse::Button::Right);
    assert_eq!(open_on(&app).as_deref(), Some("src"), "{sent:?}");
    let menu = app.proj.tree_menu.as_ref().unwrap();
    assert!(
        (menu.x - src.center().x).abs() < 0.5 && (menu.y - src.center().y).abs() < 0.5,
        "where the second click was: {menu:?}"
    );
    // A right-click on the menu itself is the menu's.
    let row = text_at(&mut sim_sized(&app, size), |t| t == "Copy Path", 0).expect("its row");
    let sent = click(&mut app, row.center(), mouse::Button::Right);
    assert_eq!(open_on(&app).as_deref(), Some("src"), "{sent:?}");
    // A left click outside only puts it away: README.md is not opened.
    let sent = click(&mut app, readme.center(), mouse::Button::Left);
    assert_eq!(open_on(&app), None, "{sent:?}");
    assert!(
        !sent
            .iter()
            .any(|m| matches!(m, Message::Editor(crate::EditorMsg::OpenRel { .. }))),
        "the click outside went on to the row: {sent:?}"
    );
}

/// A function's card and a file's lay out their actions alike: what is
/// known (the date, and a function's callers) on one row, what to do
/// (Explain, Ask) on the row under it — and right under what the card
/// says, with no room held for words it does not have.
#[test]
fn every_note_card_has_one_layout_under_its_words() {
    use crate::git::{BlameLine, GitInfo};
    let size = iced::Size::new(1100.0, 700.0);
    let mut app = reader_app();
    let _ = app.on_window_resized(size);
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    {
        let v = app.proj.panes[0].as_mut().unwrap();
        v.symbols = vec![crate::outline::Symbol {
            name: "origin".into(),
            kind: "function".into(),
            line: 3,
            end_line: 5,
        }];
        v.git = Some(std::sync::Arc::new(GitInfo {
            blame: vec![
                BlameLine {
                    commit: "c".into(),
                    author: "a".into(),
                    time: 1_741_600_000,
                    summary: "s".into(),
                    uncommitted: false,
                };
                400
            ],
            status: Vec::new(),
            deleted_at: Default::default(),
        }));
    }
    let function = crate::explain::Node::Function {
        file: abs.clone(),
        name: "origin".into(),
        ordinal: 0,
    };
    let file = crate::explain::Node::File(abs);
    for (node, calls, kind) in [(function, true, "function, line 3"), (file, false, "file")] {
        let _ = app.show_explanation(node);
        assert!(format!("{:?}", app.proj.explain.prepared).contains("Not explained yet"));
        let mut sim = sim_sized(&app, size);
        let head = text_at(&mut sim, |t| t == kind, 0).expect("its head");
        let date = text_at(&mut sim, |t| t.contains("2025"), 0).expect("its date");
        let explain = text_at(&mut sim, |t| t == "Explain", 0).expect("its Explain");
        let ask = text_at(&mut sim, |t| t == "Ask", 0).expect("its Ask");
        // Facts over actions, each pair on one line.
        assert!((explain.y - ask.y).abs() < 1.0, "{explain:?} {ask:?}");
        assert!(explain.y > date.y + 20.0, "{explain:?} under {date:?}");
        if calls {
            let count = text_at(&mut sim, |t| t == "Calls", 0).expect("its callers");
            assert!((count.y - date.y).abs() < 1.0, "{count:?} {date:?}");
            assert!(count.x > date.x, "the date first");
        }
        // Under its one line of words (20 pixels, and the 6 and 10 round
        // it), not four lines' room down.
        let under = date.y - (head.y + head.height);
        assert!(under < 50.0, "{under} under {head:?}: {date:?}");
    }
}

/// A command with two shortcuts shows each as its keys, the way the
/// search field shows its own: "Ctrl+L / Ctrl+G" was one cap of words.
#[test]
fn a_rows_two_shortcuts_are_each_drawn_as_keys() {
    let mut sim = sim_elem(super::toolbar::row_keycap("Ctrl+L / Ctrl+G".into()));
    for key in ["Ctrl", "L", "G", "/"] {
        assert!(
            text_at(&mut sim, |t| t == key, 0).is_some(),
            "{key} on its own"
        );
    }
    assert!(text_at(&mut sim, |t| t.contains("Ctrl+"), 0).is_none());
    let ctrl = |sim: &mut Sim<'_>, nth| text_at(sim, |t| t == "Ctrl", nth).unwrap();
    assert!(
        ctrl(&mut sim, 1).x > ctrl(&mut sim, 0).x,
        "both Ctrls, side by side"
    );
}

/// Time Travel in the left half of a split keeps no room for the Ask card
/// in the right corner: measured from the window's edge, the card took
/// the left half's slider to nothing. In the right half, or unsplit, the
/// bar still keeps clear of it.
#[test]
fn time_travel_in_a_splits_left_half_keeps_no_room_for_a_card_far_off() {
    let mut app = reader_app();
    let _ = app.on_window_resized(iced::Size::new(1400.0, 800.0));
    app.show_left_sidebar = true;
    app.ask_view = crate::AskView::Compact;
    let unsplit = super::panes::time_travel_bar_clear(&app);
    assert!(
        unsplit > 0.0,
        "the card is over the bar's right end: {unsplit}"
    );
    app.proj.panes[1] = app.proj.panes[0].clone();
    app.proj.split = true;
    app.proj.active = 0;
    assert_eq!(super::panes::time_travel_bar_clear(&app), 0.0);
    app.proj.active = 1;
    assert!(super::panes::time_travel_bar_clear(&app) > 0.0);
}

/// The raised card counts the lines its rows of actions run on to: where
/// the margin is too narrow for the date and the callers on one line, or
/// for Explain and Ask, each line more is added to the card, not taken
/// from what it says — "Not explained yet." and a failure's reason were
/// drawn no lines high.
#[test]
fn a_raised_cards_wrapped_rows_add_to_its_height() {
    let mut app = reader_app();
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "origin".into(),
        kind: "function".into(),
        line: 1,
        end_line: 3,
    }];
    let node = crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    };
    // Not explained: one line of words at any width, so the difference is
    // the rows' alone. Wide, each row is one line; at 150 the callers go
    // under the date and Ask under Explain — two lines more.
    let h = |width| super::panes::raised_card_h(&app, &node, width, 2000.0);
    assert!(
        (h(150.0) - h(600.0) - 2.0 * (26.0 + 2.0)).abs() < 0.01,
        "{} vs {}",
        h(150.0),
        h(600.0)
    );
    // Explained, there is no Explain: Ask has a line of its own no more.
    app.proj.explain.cache.insert(
        node.clone(),
        crate::explain::Cached {
            calls: Vec::new(),
            summary: "Zero.".into(),
            prompt_hash: crate::incremental::content_hash(b"t"),
            detail: None,
            basis: None,
        },
    );
    let h = |width| super::panes::raised_card_h(&app, &node, width, 2000.0);
    assert!((h(150.0) - h(600.0) - (26.0 + 2.0)).abs() < 0.01);
}

/// An answer that failed for what Settings puts right — nothing answered
/// at the address — has Settings beside Try again: its words said "check
/// the base URL in Settings", and nothing led there. Another failure has
/// Try again alone.
#[test]
fn a_failed_answer_settings_can_fix_has_its_settings() {
    use crate::app::model::AskTurn;
    use crate::app::state::LlmField;
    let mut app = reader_app();
    app.ask_view = crate::AskView::Compact;
    let mut turn = AskTurn {
        stream: 9,
        question: "why?".into(),
        streaming: false,
        answer_md: "*Couldn't answer: it failed*".into(),
        ..AskTurn::default()
    };
    turn.extras.failed = true;
    app.proj.ask_turns.push(turn);
    fn panel(app: &App) -> Sim<'_> {
        iced_test::Simulator::with_size(
            Default::default(),
            Size::new(800.0, 400.0),
            super::panels::ask_panel(app, 400.0),
        )
    }
    assert!(shows(&mut panel(&app), "Try again"));
    assert!(!shows(&mut panel(&app), "Settings"), "no setting to fix");
    app.proj.ask_turns[0].extras.fix = Some(LlmField::BaseUrl);
    assert!(
        click(panel(&app), "Settings").iter().any(|m| matches!(
            m,
            Message::Settings(crate::SettingsMsg::Fix(LlmField::BaseUrl))
        )),
        "Settings opens at the base URL"
    );
}

/// A note whose Explain failed for what Settings puts right — nothing
/// answered at the address — has Settings beside Try again, and the card
/// counts it in its rows; any other failure has no Settings. On a narrow
/// card the reason's "check the base URL in Settings" was cut short, and
/// nothing led there.
#[test]
fn a_notes_failure_settings_can_fix_has_its_settings() {
    use crate::app::state::{LlmField, SayAgain};
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "origin".into(),
        kind: "function".into(),
        line: 1,
        end_line: 3,
    }];
    let node = crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    };
    app.proj.explain.view = Some(node.clone());
    let said = || {
        SayAgain(std::sync::Arc::new(|| {
            "couldn't reach the AI provider".into()
        }))
    };
    app.proj.explain.node_failed = Some((node.clone(), said(), None));
    assert!(shows(&mut sim_of(&app), "Try again"));
    assert!(!shows(&mut sim_of(&app), "Settings"), "no setting to fix");
    let widths: Vec<f32> = (150..=420).step_by(2).map(|w| w as f32).collect();
    let plain: Vec<f32> = widths
        .iter()
        .map(|&w| super::panes::raised_card_h(&app, &node, w, 2000.0))
        .collect();
    app.proj.explain.node_failed = Some((node.clone(), said(), Some(LlmField::BaseUrl)));
    assert!(shows(&mut sim_of(&app), "Try again"));
    // In a margin with room for it, named.
    let usual = app.right_width;
    app.right_width = 480.0;
    assert!(
        click(sim_of(&app), "Settings").iter().any(|m| matches!(
            m,
            Message::Settings(crate::SettingsMsg::Fix(LlmField::BaseUrl))
        )),
        "Settings opens at the base URL"
    );
    app.right_width = usual;
    // Where it pushes Ask onto a line more, the card counts the line; it
    // is never counted shorter.
    let fixed: Vec<f32> = widths
        .iter()
        .map(|&w| super::panes::raised_card_h(&app, &node, w, 2000.0))
        .collect();
    assert!(plain.iter().zip(&fixed).all(|(p, f)| f >= p));
    assert!(
        plain.iter().zip(&fixed).any(|(p, f)| f > p),
        "never counted"
    );
    // L6: at the margin's width nothing falls onto a line of its own —
    // Ask fell under the two — and Settings says its name beside Try again
    // (a bare gear read as nothing the status bar and the Ask card call
    // "Settings"): Ask, which has its pill, is its icon alone first.
    let mut sim = sim_of(&app);
    let again = text_at(&mut sim, |t| t == "Try again", 0).expect("Try again");
    let settings = text_at(&mut sim, |t| t == "Settings", 0).expect("Settings, by name");
    assert!(
        (again.center_y() - settings.center_y()).abs() < 2.0,
        "Settings on a line of its own: {again:?} {settings:?}"
    );
    for nth in 0..4 {
        let Some(ask) = text_at(&mut sim, |t| t == "Ask", nth) else {
            break;
        };
        let under = ask.y > again.y + 4.0 && ask.y < again.y + 40.0;
        assert!(!under, "Ask on a line of its own: {again:?} {ask:?}");
    }
    drop(sim);
    // M2: in French at 1100 px, where even Settings' icon and Ask's name
    // do not fit beside Try again, Ask is its icon too: "Questions" fell
    // onto a line of its own, right over Ask's pill saying the same.
    use crate::i18n::{Lang, with_lang};
    let size = Size::new(1100.0, 700.0);
    app.window_width = size.width;
    app.window_height = size.height;
    with_lang(Lang::Fr, || {
        let mut sim = sim_sized(&app, size);
        let again = text_at(&mut sim, |t| t == "Réessayer", 0).expect("Réessayer");
        for nth in 0..4 {
            let Some(ask) = text_at(&mut sim, |t| t == "Questions", nth) else {
                break;
            };
            let under = ask.y > again.y + 4.0 && ask.y < again.y + 40.0;
            assert!(!under, "Ask on a line of its own: {again:?} {ask:?}");
        }
    });
}

/// L2: a failure whose Try again asks first — Explain All's cost sheet —
/// says so with an ellipsis, as a row that opens a dialog does: it read as
/// done at once, and opened the sheet.
#[test]
fn a_retry_that_asks_first_says_so() {
    let mut app = reader_app();
    app.say_failure(
        "Explain couldn't continue: couldn't reach the AI provider".into(),
        Some(Message::Project(crate::ProjectMsg::SetupShow(
            crate::app::setup::SetupMode::Explain,
        ))),
        crate::app::state::FailureOf::Explain,
    );
    let mut sim = sim_elem(super::statusbar::statusbar(&app));
    assert!(text_at(&mut sim, |t| t == "Try again…", 0).is_some());
    drop(sim);
    // L2: pressed, it opens the cost sheet and the failure stands until
    // Explain All starts again: put away there, it was gone with nothing
    // tried.
    let _ = app.update(Message::Window(crate::WindowMsg::RetryFailure));
    assert!(app.failure_notice.is_some(), "gone as the sheet opened");
    let _ = app.update(Message::Project(crate::ProjectMsg::SetupClose));
    assert!(app.setup.is_none());
    assert!(
        app.failure_notice.is_some(),
        "the failure, with nothing tried"
    );
    app.say_failure(
        "Explain couldn't continue: couldn't reach the AI provider".into(),
        Some(Message::Explain(crate::ExplainMsg::Refresh)),
        crate::app::state::FailureOf::Explain,
    );
    let mut sim = sim_elem(super::statusbar::statusbar(&app));
    assert!(text_at(&mut sim, |t| t == "Try again", 0).is_some());
    drop(sim);
    // A fake run's opens its inputs first.
    app.say_failure(
        "Fake run failed: no".into(),
        Some(Message::Fake(crate::FakeMsg::EditInputs)),
        crate::app::state::FailureOf::FakeRun,
    );
    let mut sim = sim_elem(super::statusbar::statusbar(&app));
    assert!(text_at(&mut sim, |t| t == "Try again…", 0).is_some());
}

/// A function's own Explain that fails says why on its card, with Try
/// again and Settings: the status bar said it as well, the one failure
/// twice. It says it there only while the card is not to be seen.
#[test]
fn a_failed_explain_is_said_on_its_card_or_else_on_the_status_bar() {
    use crate::app::tasks::{ExplainFailure, PassFailures};
    let mut app = reader_app();
    app.show_right_panel = true;
    let abs = app.proj.panes[0].as_ref().unwrap().abs.clone();
    app.proj.panes[0].as_mut().unwrap().symbols = vec![crate::outline::Symbol {
        name: "origin".into(),
        kind: "function".into(),
        line: 1,
        end_line: 3,
    }];
    let node = crate::explain::Node::Function {
        file: abs,
        name: "origin".into(),
        ordinal: 0,
    };
    app.proj.explain.view = Some(node.clone());
    let fail = |app: &mut App| {
        app.proj.explain.running = true;
        app.proj.explain.pass_target = Some(node.clone());
        app.proj.explain.pass_target_new = true;
        let _ = app.update(Message::Explain(ExplainMsg::Done {
            stamp: app.stamp(),
            generation: app.proj.explain.generation,
            cache: crate::explain::Cache::new(),
            failures: PassFailures {
                failed: 1,
                stopped: Some(ExplainFailure::Unreached(
                    "request failed: Connection refused (os error 111)".into(),
                )),
                ..PassFailures::default()
            },
            tally: Default::default(),
            written: Default::default(),
        }));
    };
    fail(&mut app);
    assert!(app.failure_shown().is_none(), "said twice");
    assert!(shows(&mut sim_of(&app), "Try again"), "its card says it");
    // The margin put away: only the status bar is left to say it.
    app.show_right_panel = false;
    fail(&mut app);
    let notice = app.failure_shown().expect("said on the status bar");
    assert_eq!(notice.of, crate::app::state::FailureOf::Explain);
    assert!(notice.said.contains("couldn't reach"), "{}", notice.said);
    // On its card again, failed again: the card says it, and only the card.
    app.show_right_panel = true;
    fail(&mut app);
    assert!(app.failure_shown().is_none(), "said twice");
}

/// A failure's Settings link opens Settings with the keys in the field to
/// fix: the key for a rejected key, the model for an unknown model, the
/// base URL for an address nothing answered at.
#[test]
fn a_failures_settings_link_puts_the_keys_in_the_field_to_fix() {
    use crate::app::state::LlmField;
    let mut app = reader_app();
    let mut window = Driven::new(&app);
    for (field, id) in [
        (LlmField::Key, super::settings_key_id()),
        (LlmField::Model, super::settings_model_id()),
        (LlmField::BaseUrl, super::settings_base_url_id()),
    ] {
        window.deliver(&mut app, Message::Settings(crate::SettingsMsg::Fix(field)));
        assert_eq!(window.focused(&app), Some(id), "{field:?}");
    }
}

/// At every width with the Ask card open, a paused run's header shows Walk
/// this run whole: counted two gaps, the panel's padding and the "Evaluate
/// on hover" switch short, it stayed on one row in a band of widths where
/// the row cut Walk this run.
#[test]
fn walk_this_run_is_never_cut_whatever_the_width() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Stopped,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.debug.hover_safe = false;
    app.debug.trace = vec![crate::TraceStop {
        reason: "breakpoint".into(),
        frames: Vec::new(),
    }];
    app.debug.trace_rev += 1;
    app.show_bottom = true;
    app.ask_view = crate::AskView::Compact;
    crate::fonts::load();
    // Its width where there is room for all of it.
    let whole = {
        let size = Size::new(2400.0, 700.0);
        app.window_width = size.width;
        app.window_height = size.height;
        let mut sim = sim_sized(&app, size);
        text_at(&mut sim, |t| t == "Walk this run", 0)
            .expect("Walk this run")
            .width
    };
    let mut width = 1000.0;
    while width <= 1700.0 {
        let size = Size::new(width, 700.0);
        app.window_width = size.width;
        app.window_height = size.height;
        let mut sim = sim_sized(&app, size);
        assert!(shows(&mut sim, "Evaluate on hover"), "{width}: the switch");
        let walk = text_at(&mut sim, |t| t == "Walk this run", 0).expect("Walk this run");
        assert!(
            walk.width >= whole - 1.0,
            "{width}: cut to {walk:?} of {whole}"
        );
        width += 10.0;
    }
}

/// With the Ask card open at a laptop's width, the debug header keeps what
/// it says — the trace and Walk this run — and puts its stepping controls
/// on a row under it: clipped to fit the room left of the card, all it
/// said went, and only the controls were left.
#[test]
fn the_debug_header_keeps_walk_this_run_beside_the_ask_card() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Terminated,
        exit_code: Some(0),
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.debug.trace = vec![crate::TraceStop {
        reason: "breakpoint".into(),
        frames: Vec::new(),
    }];
    app.debug.trace_rev += 1;
    app.show_bottom = true;
    crate::fonts::load();
    let size = Size::new(1100.0, 700.0);
    app.window_width = size.width;
    app.window_height = size.height;
    app.ask_view = crate::AskView::Compact;
    assert!(
        super::askfloat::card_reach(
            &app,
            size.width - super::toolbar::STRIP_W,
            size.height - 120.0
        ) > 0.0,
        "the card is beside the panel"
    );
    let mut sim = sim_sized(&app, size);
    let walk = text_at(&mut sim, |t| t == "Walk this run", 0).expect("Walk this run");
    assert!(walk.width > 20.0, "drawn whole: {walk:?}");
    assert_eq!(super::trace_count(&app), "1 stop traced", "the trace");
    drop(sim);
    assert!(
        !pressing(|| super::view(&app), "Debug again").is_empty(),
        "the controls"
    );
}

/// A paused run's controls — Continue, the three steps, Stop — are their
/// glyphs alone, named where the pointer rests, and stand on the header's
/// own row beside what it says, in every language at a laptop's width:
/// read as words ("▶ 继续", "↪ 单步跳过"), they took a row of their own
/// under it, the stack and the variables a row further down.
#[test]
fn the_debug_controls_share_the_headers_row_in_every_language() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Stopped,
        exit_code: None,
        thread_id: None,
        frames: vec![crate::dap::StackFrame {
            id: 1,
            name: "main".into(),
            path: Some(root.join("main.py")),
            line: 15,
            column: 1,
        }],
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: Some((root.join("main.py"), 15)),
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.debug.trace = (0..4)
        .map(|_| crate::TraceStop {
            reason: "breakpoint".into(),
            frames: Vec::new(),
        })
        .collect();
    app.debug.trace_rev += 1;
    app.show_bottom = true;
    crate::fonts::load();
    let size = Size::new(1366.0, 860.0);
    app.window_width = size.width;
    app.window_height = size.height;
    for lang in crate::i18n::Lang::ALL {
        crate::i18n::with_lang(lang, || {
            for name in ["Continue", "Step over", "Step into", "Step out", "Stop"] {
                assert_eq!(
                    pressing(|| super::view(&app), name).len(),
                    1,
                    "{lang:?}: {name}"
                );
            }
            let mut sim = sim_sized(&app, size);
            for words in ["▶", "↪", "■"] {
                assert!(
                    text_at(&mut sim, |t| t.starts_with(words), 0).is_none(),
                    "{lang:?}: a control read as words, {words}…"
                );
            }
            let title = text_at(&mut sim, |t| t == crate::tr!("Debug"), 0).expect("the title");
            let stack = text_at(&mut sim, |t| t == crate::tr!("CALL STACK"), 0).expect("the stack");
            assert!(
                stack.y - title.y < 45.0,
                "{lang:?}: the columns a row down, under the controls: {title:?} {stack:?}"
            );
        });
    }
}

/// The Ask card in the corner sits beside the debugger's columns, not
/// over them: open, it hid the watches and the output whole, as it once
/// hid the header's controls.
#[test]
fn the_debug_columns_keep_clear_of_the_ask_card() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Stopped,
        exit_code: None,
        thread_id: None,
        frames: vec![crate::dap::StackFrame {
            id: 1,
            name: "main".into(),
            path: Some(root.join("main.py")),
            line: 3,
            column: 1,
        }],
        scopes: Vec::new(),
        watches: Vec::new(),
        // Nothing printed yet: the watches and the output at the right,
        // where the card is.
        output: Vec::new(),
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.show_bottom = true;
    crate::fonts::load();
    let size = Size::new(1440.0, 900.0);
    app.window_width = size.width;
    app.window_height = size.height;
    app.ask_view = crate::AskView::Compact;
    let card = super::askfloat::ask_corner_rect(&app);
    let mut sim = sim_sized(&app, size);
    assert!(
        card.y < size.height - 200.0,
        "the card over the panel: {card:?}"
    );
    for heading in ["WATCH", "OUTPUT"] {
        let at = text_at(&mut sim, move |t| t == heading, 0).expect(heading);
        assert!(
            at.x + at.width <= card.x,
            "{heading} under the card: {at:?} {card:?}"
        );
    }
    drop(sim);
    // And the note on what ran, on its own line for want of room in the
    // header: it wrapped at the panel's full width, under the card.
    // Long enough that, wrapped at the panel's full width, it runs under
    // the card.
    let file = "the_rules_for_prices_discounts_taxes_and_rounding_in_every_country_and_every_currency_and_every_season_of_the_year_kept_apart_from_refunds.py";
    app.debug.ran_for = Some(file.into());
    app.debug.trace = vec![crate::TraceStop {
        reason: "breakpoint".into(),
        frames: Vec::new(),
    }];
    app.debug.trace_rev += 1;
    let mut sim = sim_sized(&app, size);
    let note = text_at(&mut sim, move |t| t.contains(file), 0).expect("the note");
    // Whole, it is longer than the room left of the card: it is kept clear
    // by wrapping, not by being short.
    let said = sim
        .find(|c: iced_test::selector::Candidate<'_>| match c {
            iced_test::selector::Candidate::Text { content, .. } if content.contains(file) => {
                Some(content.to_string())
            }
            _ => None,
        })
        .expect("the note's words");
    assert!(
        note.x + super::steady::width_of(&said, super::ts::SMALL, crate::fonts::UI) > card.x,
        "the note does not reach the card: {said}"
    );
    assert!(
        note.x + note.width <= card.x,
        "the note under the card: {note:?} {card:?}"
    );
}

/// M6: a run's steps made without a model are told apart by their stop —
/// a breakpoint hit again and again in one function listed "discounts",
/// "discounts", "discounts"; a narrated step keeps the title it was given.
#[test]
fn a_runs_plain_steps_are_named_by_their_stop() {
    let app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let hit = |line: usize| crate::TraceStop {
        reason: "breakpoint".into(),
        frames: vec![crate::TraceFrame {
            name: "discounts".into(),
            path: Some(root.join("src/lib.rs")),
            line,
        }],
    };
    let tour = crate::walkthrough::from_trace(&root, "main.py", &[hit(20), hit(20), hit(21)])
        .expect("a tour");
    let titles: Vec<String> = tour.steps.iter().map(super::step_title).collect();
    assert_eq!(
        titles,
        [
            "Stop 1: discounts",
            "Stop 2: discounts",
            "Stop 3: discounts"
        ]
    );
    let mut narrated = tour.steps[0].clone();
    narrated.title = "Where the discounts are worked out".into();
    assert_eq!(
        super::step_title(&narrated),
        "Where the discounts are worked out"
    );
}

/// M10: an open run's tour made without a model, its step shown, is said
/// again in the language chosen: "Stop 1 (breakpoint) in discounts…"
/// stayed English in a French window.
#[test]
fn an_open_runs_step_is_said_again_in_the_language_chosen() {
    use crate::i18n::{Lang, with_lang};
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    let stop = |name: &str, line: usize| crate::TraceFrame {
        name: name.into(),
        path: Some(root.join("src/lib.rs")),
        line,
    };
    let tour = crate::walkthrough::from_trace(
        &root,
        "main.py",
        &[crate::TraceStop {
            reason: "breakpoint".into(),
            frames: vec![stop("discounts", 9), stop("total", 32)],
        }],
    )
    .expect("a tour");
    app.proj.walk.library = vec![crate::walkthrough::Walkthrough {
        about: None,
        links: Vec::new(),
        made: None,
        scope: "@trace main.py".into(),
        ..tour
    }];
    app.proj.walk.open = Some("@trace main.py".into());
    let said = app.proj.walk.library[0].steps[0].said().into_owned();
    let (prepared, _) = app.prepare_segments(&said);
    app.proj.walk.prepared = prepared;
    let narration = |app: &App| {
        let said = format!("{:?}", app.proj.walk.prepared);
        (said.contains("Stop 1"), said.contains("Arrêt 1"))
    };
    assert_eq!(narration(&app), (true, false));
    with_lang(Lang::Fr, || {
        let _ = app.respeak_walk_step();
        assert_eq!(narration(&app), (false, true));
    });
}

/// L2: the debug header's note on what ran, cut short, says the whole of
/// it where the pointer rests; with too little room to say anything it is
/// not shown — "pricin…" (or "…" alone, in Chinese) said nothing.
#[test]
fn the_debug_notes_cut_sentence_is_whole_in_its_tip_and_gone_when_it_says_nothing() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Stopped,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.debug.ran_for = Some("pricing.py".into());
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    let whole = "pricing.py does not run on its own, so main.py ran";
    let panel = |width: f32| {
        iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 260.0),
            super::debug_panel(&app),
        )
    };
    let (mut cut, mut gone) = (None, false);
    let mut width = 1400.0;
    while width >= 500.0 {
        let mut sim = panel(width);
        match text_at(&mut sim, |t| t.starts_with("pric") || t == "…", 0) {
            Some(_) if text_at(&mut sim, |t| t == whole, 0).is_some() => {}
            Some(_) => {
                let shown = text_at(&mut sim, |t| t.ends_with('…'), 0).expect("cut short");
                assert!(
                    text_at(
                        &mut sim,
                        |t| t.starts_with("pricing.py d") && t.ends_with('…'),
                        0
                    )
                    .is_some(),
                    "{width}: cut to a stub that says nothing"
                );
                cut.get_or_insert((width, shown));
            }
            None => gone = true,
        }
        width -= 10.0;
    }
    assert!(gone, "where there is no room, the note gives way");
    let (width, shown) = cut.expect("cut short at some width");
    assert!(
        !shows(&mut panel(width), whole),
        "said whole before the pointer rests"
    );
    super::tip::warm_now();
    let mut sim = panel(width);
    sim.point_at(shown.center());
    let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
        position: shown.center(),
    })]);
    assert!(
        shows(&mut sim, whole),
        "{width}: the whole of it where the pointer rests"
    );
}

/// L13: in French, at a desktop's width, the note on what ran is said
/// whole where there is room for it: "pricing.py ne s’exécute p…" was cut
/// with room to spare beside it.
#[test]
fn the_debug_note_is_whole_in_french_where_there_is_room() {
    use crate::i18n::{Lang, with_lang};
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Stopped,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.debug.ran_for = Some("pricing.py".into());
    app.debug.trace = vec![crate::TraceStop {
        reason: "breakpoint".into(),
        frames: Vec::new(),
    }];
    app.debug.trace_rev += 1;
    app.show_bottom = true;
    app.show_left_sidebar = true;
    let size = Size::new(1440.0, 900.0);
    app.window_width = size.width;
    app.window_height = size.height;
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    // The panel's width beside the sidebar and the strip.
    let panel_w = size.width - app.sidebar_width - super::toolbar::STRIP_W;
    with_lang(Lang::Fr, || {
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            Size::new(panel_w, 260.0),
            super::debug_panel(&app),
        );
        let whole = crate::tr!(
            "{file} does not run on its own, so {program} ran",
            file = "pricing.py",
            program = "main.py"
        );
        let note = text_at(&mut sim, move |t| t == whole, 0).expect("the note, whole");
        // Under the header, where its row had no room: not over the
        // columns' headings.
        let stack = text_at(&mut sim, |t| t.starts_with("PILE"), 0).expect("the stack");
        assert!(note.y + note.height <= stack.y, "{note:?} {stack:?}");
        assert!(text_at(&mut sim, |t| t.starts_with("Parcourir"), 0).is_some());
    });
}

/// At a laptop's width, the debug panel's header keeps its trace whole —
/// "Trace: 1 stop" on one line and "Walk this run" there — and the note
/// on what ran is said whole at every width, on the header's row where it
/// fits, else on a line of its own: the count was squeezed to a word a line
/// ("Tra / 1 / sto") and Walk this run pushed out of the panel. The window
/// is as wide as the panel drawn, as it is in the app: the step controls'
/// arrows are the interface font's own, so no machine's fallback font
/// widens them and moves the header's breaks.
#[test]
fn a_narrow_debug_header_keeps_its_trace_and_walk_this_run() {
    let mut app = reader_app();
    let root = app.proj.project.as_ref().unwrap().root.clone();
    app.debug.session = Some(crate::DebugSession {
        client: None,
        status: crate::DebugStatus::Stopped,
        exit_code: None,
        thread_id: None,
        frames: Vec::new(),
        scopes: Vec::new(),
        watches: Vec::new(),
        output: Vec::new(),
        current: None,
        program: root.join("main.py"),
        args: Vec::new(),
        cwd: root.clone(),
        addr: None,
        takes_input: false,
    });
    app.debug.ran_for = Some("pricing.py".into());
    app.debug.trace = vec![crate::TraceStop {
        reason: "breakpoint".into(),
        frames: vec![crate::TraceFrame {
            name: "subtotal".into(),
            path: Some(root.join("pricing.py")),
            line: 12,
        }],
    }];
    app.debug.trace_rev += 1;
    crate::app::tests::isolated_data_dir();
    crate::fonts::load();
    for width in [1400.0, 900.0, 640.0] {
        app.window_width = width;
        let mut sim = iced_test::Simulator::with_size(
            Default::default(),
            Size::new(width, 260.0),
            super::debug_panel(&app),
        );
        let walk = text_at(&mut sim, |t| t == "Walk this run", 0).expect("Walk this run");
        assert!(walk.height < 20.0, "{width}: on one line: {walk:?}");
        assert!(
            walk.x + walk.width <= width,
            "{width}: in the panel: {walk:?}"
        );
        // What ran is said whole: on the header's row where it fits, on a
        // line of its own where it does not.
        let note = text_at(
            &mut sim,
            |t| t == "pricing.py does not run on its own, so main.py ran",
            0,
        )
        .unwrap_or_else(|| panic!("{width}: the note whole"));
        assert!(note.height < 20.0, "{width}: on one line: {note:?}");
        assert!(
            note.x + note.width <= width,
            "{width}: in the panel: {note:?}"
        );
    }
}

/// A run whose program takes an input has a line for it under its output;
/// what is typed there is the program's input. A program that does not
/// read one, or has ended, has no such line.
#[test]
fn a_run_that_reads_input_has_an_input_line() {
    use iced_test::selector::Candidate;
    let mut app = reader_app();
    let mut session = paused_debug_session();
    session.status = crate::DebugStatus::Running;
    session.output = vec![("stdout".into(), "Name: ".into())];
    app.debug.no_debug = true;
    app.debug.session = Some(session);
    let field = |app: &App| {
        sim_elem(super::debug_panel(app))
            .find(|c: Candidate<'_>| match c {
                Candidate::TextInput { visible_bounds, .. } => visible_bounds,
                _ => None,
            })
            .ok()
    };
    assert!(field(&app).is_none(), "no input to type into yet");
    app.debug.session.as_mut().unwrap().takes_input = true;
    let at = field(&app).expect("an input line");
    let mut sim = sim_elem(super::debug_panel(&app));
    sim.point_at(at.center());
    let _ = sim.simulate(iced_test::simulator::click());
    let _ = sim.typewrite("A");
    let sent = sent_by(sim);
    assert!(
        sent.iter()
            .any(|m| matches!(m, Message::Debug(DebugMsg::ProgramInput(q)) if q == "A")),
        "{sent:?}"
    );
    app.debug.session.as_mut().unwrap().status = crate::DebugStatus::Terminated;
    assert!(field(&app).is_none(), "an ended program reads nothing");
}

/// The top of nano-vectordb-rs's README, as it is written: badges, a
/// title centred in HTML, and code.
const README: &str = "\
[![Crates.io](https://img.shields.io/crates/v/nano-vectordb-rs?style=flat-square)](https://crates.io/crates/nano-vectordb-rs)
[![Docs.rs](https://img.shields.io/badge/docs.rs-latest-blue?style=flat-square)](https://docs.rs/nano-vectordb-rs)
<div align=\"center\">
  <h1>nano-vectordb-rs</h1>
  <p><strong>A simple, easy-to-hack vector database in rust</strong></p>
</div>


## Installation

```bash
cargo install nano-vectordb-rs
```
";

/// A README reads as GitHub shows it: its badges are chips named by their
/// words that open where they link; a code block has a copy button, named
/// as every icon is, that copies its code. (Its title, centred in HTML,
/// is `editor::mddoc`'s to read.)
#[test]
fn a_readme_reads_as_github_shows_it() {
    let app = reader_app();
    let doc = crate::editor::mddoc::parse(README, "README.md");
    let view = || sim_elem(super::document::document(&app, &doc));
    let mut sim = view();
    for words in ["Crates.io", "Docs.rs"] {
        assert!(shows(&mut sim, words), "{words:?} is not on the page");
    }
    drop(sim);
    let sent = click(view(), "Docs.rs");
    assert!(
        matches!(
            sent.as_slice(),
            [Message::Content(ContentMsg::OpenLink(url))] if url == "https://docs.rs/nano-vectordb-rs"
        ),
        "{sent:?}"
    );
    let offered = super::heard::gather_of(|| super::document::document(&app, &doc));
    let copies: Vec<&Message> = offered
        .iter()
        .filter(|t| t.title == "Copy")
        .map(|t| &t.message)
        .collect();
    assert!(
        matches!(
            copies.as_slice(),
            [Message::Content(ContentMsg::Copy(code))] if code == "cargo install nano-vectordb-rs"
        ),
        "{copies:?}"
    );
}

/// A badge downloaded is drawn in its chip's place, and still opens where
/// it links, named by its words.
#[test]
fn a_downloaded_badge_takes_its_chips_place() {
    use crate::app::webpics::WebPicture;
    let mut app = reader_app();
    let doc = crate::editor::mddoc::parse(README, "README.md");
    let badge = "https://img.shields.io/badge/docs.rs-latest-blue?style=flat-square";
    assert!(doc.web.iter().any(|u| u == badge), "{:?}", doc.web);
    let drawn = b"<svg xmlns='http://www.w3.org/2000/svg' width='88' height='20'>\
                  <rect width='88' height='20' fill='#07c'/></svg>";
    app.web_pictures.insert(
        badge.to_string(),
        WebPicture::Svg(iced::widget::svg::Handle::from_memory(drawn.to_vec())),
    );
    let mut sim = sim_elem(super::document::document(&app, &doc));
    assert!(!shows(&mut sim, "Docs.rs"), "the chip is still drawn");
    assert!(
        shows(&mut sim, "Crates.io"),
        "a badge not yet downloaded lost its chip"
    );
    drop(sim);
    let offered = super::heard::gather_of(|| super::document::document(&app, &doc));
    assert!(
        offered.iter().any(|t| t.title == "Docs.rs"
            && matches!(&t.message, Message::Content(ContentMsg::OpenLink(url))
                if url == "https://docs.rs/nano-vectordb-rs")),
        "{:?}",
        offered.iter().map(|t| &t.title).collect::<Vec<_>>()
    );
}

/// The Code Statistics page of a small project — three languages, a
/// dozen files — drawn to a PNG in `STATS_SHOT`. Not a test of anything:
/// a way to look at the page. Without it, it passes.
#[test]
#[ignore = "needs STATS_SHOT"]
fn probe_the_statistics_page() {
    let Some(shots) = std::env::var_os("STATS_SHOT").map(PathBuf::from) else {
        eprintln!("skipped: STATS_SHOT is not set");
        return;
    };
    let mut app = blank_app();
    let lang = |name: &str, files, code, comments, blanks| clew_protocol::LangStat {
        name: name.into(),
        files,
        code,
        comments,
        blanks,
    };
    let langs = vec![
        lang("Rust", 6, 1163, 81, 195),
        lang("YAML", 4, 189, 0, 32),
        lang("TOML", 2, 41, 0, 4),
    ];
    let files = [
        ("src/lib.rs", "Rust", 477),
        ("src/storage.rs", "Rust", 278),
        ("src/query.rs", "Rust", 224),
        ("src/vector.rs", "Rust", 198),
        ("tests/integration.rs", "Rust", 144),
        ("examples/quickstart.rs", "Rust", 118),
        (".github/workflows/code_checks.yml", "YAML", 102),
        (".github/workflows/release.yml", "YAML", 52),
        (".github/workflows/coverage.yml", "YAML", 48),
        ("Cargo.toml", "TOML", 39),
        (".github/dependabot.yml", "YAML", 19),
        ("rustfmt.toml", "TOML", 6),
    ];
    let top_files = files
        .iter()
        .map(|(rel, lang, lines)| clew_protocol::FileStat {
            rel: (*rel).into(),
            lang: (*lang).into(),
            code: *lines,
            lines: *lines,
        })
        .collect();
    let totals = clew_protocol::Totals {
        files: 12,
        code: langs.iter().map(|l| l.code).sum(),
        comments: 81,
        blanks: 231,
    };
    app.proj.stats.report = Some(crate::stats::StatsReport {
        totals,
        langs,
        top_files,
        ..Default::default()
    });
    app.proj.stats.showing = true;
    crate::fonts::load();
    let theme = app.theme();
    let mut sim = iced_test::Simulator::with_size(
        iced::Settings {
            default_font: crate::fonts::UI,
            ..Default::default()
        },
        Size::new(1100.0, 1100.0),
        Element::<'_, Message>::from(
            container(super::stats_home(&app)).style(crate::theme::editor),
        ),
    );
    let shot = sim.snapshot(&theme).expect("a snapshot");
    std::fs::create_dir_all(&shots).unwrap();
    for old in std::fs::read_dir(&shots).unwrap().flatten() {
        if old.file_name().to_string_lossy().starts_with("stats") {
            let _ = std::fs::remove_file(old.path());
        }
    }
    assert!(shot.matches_image(shots.join("stats")).expect("saved"));
}

/// The markdown file `README_PROBE` names, drawn as the reader draws it,
/// to a PNG in `README_SHOT`. Not a test of anything: a way to look at
/// the page. Without them, it passes.
#[test]
#[ignore = "needs README_PROBE and README_SHOT"]
fn probe_a_readme() {
    // The file's own folder is the project's, its pictures drawn.
    let (Some(file), Some(shots)) = (
        std::env::var_os("README_PROBE").map(PathBuf::from),
        std::env::var_os("README_SHOT").map(PathBuf::from),
    ) else {
        eprintln!("skipped: README_PROBE or README_SHOT is not set");
        return;
    };
    let source = std::fs::read_to_string(&file).unwrap();
    let mut app = reader_app();
    if let Some(project) = app.proj.project.as_mut() {
        project.root = file.parent().unwrap().to_path_buf();
    }
    let doc = crate::editor::mddoc::parse(&source, "README.md");
    crate::fonts::load();
    let theme = app.theme();
    let mut sim = iced_test::Simulator::with_size(
        iced::Settings {
            default_font: crate::fonts::UI,
            ..Default::default()
        },
        Size::new(1100.0, 2600.0),
        Element::<'_, Message>::from(
            container(super::document::document(&app, &doc)).style(crate::theme::editor),
        ),
    );
    let shot = sim.snapshot(&theme).expect("a snapshot");
    std::fs::create_dir_all(&shots).unwrap();
    for old in std::fs::read_dir(&shots).unwrap().flatten() {
        if old.file_name().to_string_lossy().starts_with("readme") {
            let _ = std::fs::remove_file(old.path());
        }
    }
    assert!(shot.matches_image(shots.join("readme")).expect("saved"));
}

/// Run's menu of what there is to run floats left of the strip, level
/// with the button it opened from: its heading (Run, or Debug), then a row
/// for each thing — its name, and what it is given — with a gear at its
/// end. A row sends its run and its gear its settings (a launch
/// configuration's and a script's: their files), the + beside the heading
/// a new configuration; in Debug's, a row no debugger runs is drawn and
/// not pressed, the menu staying up. The settings sheet says what it is of
/// in its title, has a field for each thing given, and a name — and
/// Remove, at the left of its foot — for a configuration alone.
#[test]
fn the_run_menu_draws_what_there_is_to_run() {
    use crate::app::runchoice::{Choice, EditOf, Given, RunChooser, RunEdit, RunTarget};
    use crate::ui::StripTool;
    let mut app = reader_app();
    let file = RunTarget::File {
        rel: "src/lib.rs".into(),
    };
    let launch = RunTarget::Launch {
        index: 0,
        name: "Serve".into(),
    };
    let script = RunTarget::Script {
        dir: String::new(),
        script: "dev".into(),
    };
    let choice = |target: &RunTarget, config, label: &str, detail: &str, group, debugs| Choice {
        target: target.clone(),
        config,
        label: label.into(),
        detail: detail.into(),
        group,
        debugs,
    };
    let rows = vec![
        choice(&launch, None, "Serve", "", 0, true),
        choice(&file, None, "lib.rs", "--port 8080", 1, true),
        choice(&file, Some(7), "fast", "lib.rs --fast", 1, true),
        choice(&script, None, "npm run dev", "", 4, false),
    ];
    for debug in [false, true] {
        app.proj.run_chooser = Some(RunChooser {
            debug,
            rows: rows.clone(),
        });
        let (heading, tool) = match debug {
            true => ("Debug", StripTool::Debug),
            false => ("Run", StripTool::Run),
        };
        let button = super::strip_tool_center(&app, tool);
        let mut sim = sim_of(&app);
        let head = text_at(&mut sim, move |t| t == heading, 0)
            .unwrap_or_else(|| panic!("no {heading} heading"));
        assert!(
            head.x + head.width < button.x,
            "{heading}: left of the strip"
        );
        assert!(
            (head.center().y - button.y).abs() < super::ICON_BTN,
            "{heading}: level with its button"
        );
        for said in [
            "Serve",
            "--port 8080",
            "fast",
            "lib.rs --fast",
            "npm run dev",
        ] {
            assert!(shows(&mut sim, said), "{heading}'s menu lacks {said}");
        }
        drop(sim);
        let sent = click(sim_of(&app), "fast");
        assert!(
            sent.iter().any(|m| matches!(m,
                Message::Debug(DebugMsg::RunChoice { target, config: Some(7), no_debug })
                    if *target == file && *no_debug != debug)),
            "{heading}: {sent:?}"
        );
        let sent = click(sim_of(&app), "npm run dev");
        let ran = sent.iter().any(|m| {
            matches!(m,
                Message::Debug(DebugMsg::RunChoice { target, config: None, no_debug: true })
                    if *target == script)
        });
        assert_eq!(ran, !debug, "{heading}: {sent:?}");
        if debug {
            assert!(sent.is_empty(), "not pressed, and the menu stays: {sent:?}");
        }
        let offered = crate::ui::heard::gather_of(|| super::view(&app));
        let sends = |title: &str| -> Vec<&Message> {
            offered
                .iter()
                .filter(|t| t.title == title)
                .map(|t| &t.message)
                .collect()
        };
        assert!(matches!(
            sends("New configuration").as_slice(),
            [Message::Debug(DebugMsg::ConfigNew)]
        ));
        assert!(matches!(
            sends("Open launch.json").as_slice(),
            [Message::Debug(DebugMsg::Configure { target, config: None })] if *target == launch
        ));
        assert!(matches!(
            sends("Open package.json").as_slice(),
            [Message::Debug(DebugMsg::Configure { target, config: None })] if *target == script
        ));
        let gears = sends("Edit configuration");
        assert!(
            matches!(
                gears.as_slice(),
                [
                    Message::Debug(DebugMsg::Configure { config: None, .. }),
                    Message::Debug(DebugMsg::Configure {
                        config: Some(7),
                        ..
                    })
                ]
            ),
            "{gears:?}"
        );
    }

    // Its settings.
    app.proj.run_chooser = None;
    let edit = |of: EditOf, name: &str| RunEdit {
        target: file.clone(),
        of,
        label: "lib.rs".into(),
        name: name.into(),
        given: Given {
            args: "--port 8080".into(),
            cwd: "data".into(),
            env: "PORT=9".into(),
        },
    };
    // A sheet's button's words start this far in from its edge.
    const SHEET_PAD_X: f32 = 16.0;
    let has =
        |app: &App, said: &'static str| text_at(&mut sim_of(app), move |t| t == said, 0).is_some();
    for (of, name, title, named, removed) in [
        (EditOf::Own, "", "Configuration for lib.rs", false, false),
        (EditOf::New, "", "New Configuration for lib.rs", true, false),
        (
            EditOf::Config(7),
            "fast",
            "Configuration for lib.rs",
            true,
            true,
        ),
    ] {
        app.proj.run_edit = Some(edit(of, name));
        assert!(has(&app, title), "{of:?}: {title}");
        for field in [
            "Arguments",
            "Working Folder",
            "Environment",
            "Cancel",
            "Save",
        ] {
            assert!(has(&app, field), "{of:?}: {field}");
        }
        assert_eq!(has(&app, "Name"), named, "{of:?}: its name");
        // Remove, for a configuration alone: on the foot's row, its left
        // edge on the fields', apart from Cancel and Save at the right.
        assert_eq!(has(&app, "Remove"), removed, "{of:?}: Remove");
        if removed {
            let mut sim = sim_of(&app);
            let at = |sim: &mut Sim<'_>, said: &'static str| {
                text_at(sim, move |t| t == said, 0).unwrap_or_else(|| panic!("no {said}"))
            };
            let (remove, cancel) = (at(&mut sim, "Remove"), at(&mut sim, "Cancel"));
            let label = at(&mut sim, "Arguments");
            assert!((remove.center().y - cancel.center().y).abs() < 2.0);
            assert!(remove.x + remove.width < cancel.x - 100.0, "apart");
            assert!(
                (remove.x - SHEET_PAD_X - label.x).abs() < 1.0,
                "its well starts where the fields do: {remove:?} {label:?}"
            );
            drop(sim);
            let sent = click(sim_of(&app), "Remove");
            assert!(
                matches!(sent.as_slice(), [Message::Debug(DebugMsg::ConfigRemove)]),
                "{sent:?}"
            );
        }
        let sent = click(sim_of(&app), "Save");
        assert!(
            matches!(sent.as_slice(), [Message::Debug(DebugMsg::ConfigSave)]),
            "{sent:?}"
        );
        let sent = click(sim_of(&app), "Cancel");
        assert!(
            matches!(sent.as_slice(), [Message::Debug(DebugMsg::ConfigCancel)]),
            "{sent:?}"
        );
    }
}

/// What a control of the bottom panel said `said` sends when pressed.
fn panel_said(app: &App, said: &str) -> Vec<Message> {
    crate::ui::heard::gather_of(|| super::panels::bottom_panel(app))
        .into_iter()
        .filter(|t| t.title == said)
        .map(|t| t.message)
        .collect()
}

/// The bottom panel's head picks between its two kinds, left of its ×: its
/// runs and its terminals, each with tabs of its own. The terminals have
/// no empty state — picked with none open, one is opened — and a + for
/// another only where they are shown.
#[test]
fn the_terminal_and_the_runs_are_picked_between_in_the_panels_head() {
    use crate::app::state::PanelKind;
    let mut app = reader_app();
    app.show_bottom = true;
    assert!(shows(&mut sim_of(&app), "Nothing Is Running"));
    assert!(
        panel_said(&app, "New Terminal").is_empty(),
        "no + among the runs"
    );
    let pick = panel_said(&app, "Terminal");
    assert!(
        matches!(
            pick.as_slice(),
            [Message::Window(WindowMsg::ShowPanel(PanelKind::Terminals))]
        ),
        "{pick:?}"
    );
    for message in pick {
        let _ = app.update(message);
    }
    // Its tab in the runs' title's place, and no empty state of its own.
    {
        let mut sim = sim_of(&app);
        assert!(shows(&mut sim, "Terminal"));
        assert!(!shows(&mut sim, "Nothing Is Running"));
        assert!(!shows(&mut sim, "Run and Debug"));
    }
    let more = panel_said(&app, "New Terminal");
    assert!(
        matches!(
            more.as_slice(),
            [Message::Terminal(crate::TerminalMsg::New)]
        ),
        "{more:?}"
    );
    for message in more {
        let _ = app.update(message);
    }
    assert!(shows(&mut sim_of(&app), "Terminal (2)"));
    // Each tab shows its terminal and has a × that closes it.
    assert!(matches!(
        panel_said(&app, "Terminal").as_slice(),
        [
            Message::Terminal(crate::TerminalMsg::Show(1)),
            Message::Window(WindowMsg::ShowPanel(PanelKind::Terminals))
        ]
    ));
    assert!(matches!(
        panel_said(&app, "Close Terminal (2)").as_slice(),
        [Message::Terminal(crate::TerminalMsg::Close(2))]
    ));
    // Back on the runs: the terminals go on behind them.
    let runs = panel_said(&app, "Run and Debug");
    assert!(
        matches!(
            runs.as_slice(),
            [Message::Window(WindowMsg::ShowPanel(PanelKind::Runs))]
        ),
        "{runs:?}"
    );
    for message in runs {
        let _ = app.update(message);
    }
    assert!(shows(&mut sim_of(&app), "Nothing Is Running"));
    assert_eq!(app.proj.terminals.open.len(), 2);
}

/// With no folder open a shell has nowhere to start: the panel's Terminal
/// stays, and can be pressed for nothing.
#[test]
fn the_terminal_cannot_be_picked_with_no_folder_open() {
    let mut app = blank_app();
    app.window_width = WINDOW.width;
    app.window_height = WINDOW.height;
    app.show_bottom = true;
    assert!(panel_said(&app, "Terminal").is_empty());
    assert_eq!(panel_said(&app, "Run and Debug").len(), 1);
    assert_eq!(
        super::menu_action_why(&app, crate::keymap::Action::Terminal),
        Some("Open a folder first")
    );
}

/// In a folder on another machine the Terminal is picked as on this one;
/// and a terminal there whose connection failed says so where the pointer
/// rests on its tab.
#[test]
fn the_terminal_is_picked_in_a_remote_folder_and_a_lost_one_says_so() {
    let mut app = reader_app();
    app.connection = crate::connect::ConnTarget::Ssh {
        label: "me@host".into(),
        args: vec!["me@host".into()],
    };
    app.show_bottom = true;
    assert_eq!(panel_said(&app, "Terminal").len(), 1);
    assert!(super::menu_action_able(
        &app,
        crate::keymap::Action::Terminal
    ));
    let stamp = app.stamp();
    let _ = app.update(Message::Terminal(crate::TerminalMsg::Remote {
        stamp: stamp.clone(),
        program: "/usr/bin/ssh".into(),
        args: Vec::new(),
    }));
    let tip = |app: &App| {
        super::tip::warm_now();
        let mut sim = sim_of(app);
        let at = text_at(&mut sim, |t| t == "Terminal", 0)
            .expect("its tab")
            .center();
        sim.point_at(at);
        let _ = sim.simulate([Event::Mouse(iced::mouse::Event::CursorMoved {
            position: at,
        })]);
        shows(&mut sim, "Terminal (failed)")
    };
    assert!(!tip(&app));
    let _ = app.update(Message::Terminal(crate::TerminalMsg::Told {
        stamp,
        tab: 1,
        told: crate::backend::terminal::Told::Ended(Some(255)),
    }));
    assert!(tip(&app));
}

/// In the window, a press on the terminal and what is typed after it reach
/// its shell: the panel's body is the terminal's view.
#[test]
fn the_terminal_in_the_panel_takes_what_is_typed() {
    let mut app = reader_app();
    let _ = app.update(Message::Terminal(crate::TerminalMsg::New));
    let mut sim = sim_of(&app);
    let inside = Point::new(
        WINDOW.width / 2.0,
        WINDOW.height - super::STATUSBAR_H - app.bottom_shown_height() / 2.0,
    );
    sim.point_at(inside);
    let _ = sim.simulate(iced_test::simulator::click());
    let _ = sim.typewrite("ls");
    let typed: Vec<u8> = sent_by(sim)
        .into_iter()
        .filter_map(|m| match m {
            Message::Terminal(crate::TerminalMsg::Typed { tab: 1, bytes }) => Some(bytes),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(typed, b"ls");
}
