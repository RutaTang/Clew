//! A file read as its page, in the window: which of its blocks are in view,
//! and where it is as it is jumped in, scrolled by the wheel and the keys,
//! pressed, covered, and turned to its source and back.

use super::*;
use crate::editor::mddoc::Seen;

/// What `task` does to the widgets at once: a wait it begins too — the
/// caret's rest — is not waited for.
fn at_once(task: iced::Task<Message>) -> Vec<Box<dyn Operation>> {
    use iced_test::futures::futures::{FutureExt, StreamExt};
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let _timers = runtime.enter();
    let mut operations = Vec::new();
    let Some(mut stream) = iced_test::runtime::task::into_stream(task) else {
        return operations;
    };
    while let Some(Some(action)) = stream.next().now_or_never() {
        if let iced_test::runtime::Action::Widget(operation) = action {
            operations.push(operation);
        }
    }
    operations
}

/// All that `task` does, waited for: what it asks of the widgets, of which
/// some of it goes on from, and those of its messages that are `awaited`.
fn in_full(
    task: iced::Task<Message>,
    awaited: fn(&Message) -> bool,
    operate: &mut dyn FnMut(Box<dyn Operation>),
) -> Vec<Message> {
    use iced_test::futures::futures::StreamExt;
    let mut messages = Vec::new();
    let Some(mut stream) = iced_test::runtime::task::into_stream(task) else {
        return messages;
    };
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let all = async {
        while let Some(action) = stream.next().await {
            match action {
                iced_test::runtime::Action::Widget(operation) => operate(operation),
                iced_test::runtime::Action::Output(message) if awaited(&message) => {
                    messages.push(message);
                }
                _ => {}
            }
        }
    };
    runtime.block_on(async {
        let limit = std::time::Duration::from_secs(30);
        let ended = tokio::time::timeout(limit, all).await;
        ended.expect("the task did not finish");
    });
    messages
}

/// The window, turn by turn, each drawn.
pub(super) struct Window {
    pub(super) app: App,
    cache: Option<Cache>,
    renderer: iced::Renderer,
    pub(super) size: Size,
    /// Which messages of what is read, and looked up, off the window's thread
    /// are waited for: none, and no such thing is.
    pub(super) awaited: Option<fn(&Message) -> bool>,
    /// What the widgets published in the last turn.
    pub(super) published: Vec<Message>,
}

impl Window {
    /// The app, with the Markdown file `source` open and drawn.
    pub(super) fn reading(source: &str) -> Self {
        let mut app = reader_app();
        app.proj.panes[0] = Some(Viewer::new(
            PathBuf::from("/nonexistent/clew-ui-test/README.md"),
            "README.md".into(),
            None,
            Arc::new(source.to_string()),
            crate::highlight::plain_lines(source),
        ));
        let mut window = Window {
            app,
            cache: Some(Cache::default()),
            renderer: window_renderer(),
            size: WINDOW,
            awaited: None,
            published: Vec::new(),
        };
        window.turn(iced::Task::none(), &redraw(), mouse::Cursor::Unavailable);
        window
    }

    /// `app` as it is, drawn.
    pub(super) fn of(app: App) -> Self {
        let mut window = Window {
            app,
            cache: Some(Cache::default()),
            renderer: window_renderer(),
            size: WINDOW,
            awaited: None,
            published: Vec::new(),
        };
        window.turn(iced::Task::none(), &redraw(), mouse::Cursor::Unavailable);
        window
    }

    /// The app, with a project of `files` open.
    pub(super) fn of_project(tag: &str, files: &[(&str, &str)]) -> Self {
        let root = crate::app::tests::test_dir(tag);
        let _ = std::fs::remove_dir_all(&root);
        for (rel, text) in files {
            let path = root.join(rel);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let mut window = Window::reading("");
        window.open_project(root.canonicalize().unwrap());
        window
    }

    pub(super) fn open_project(&mut self, root: PathBuf) {
        let app = &mut self.app;
        crate::app::tests::scan_synchronously(app, root.clone());
        let files = app.proj.project.as_ref().unwrap().files.clone();
        let indexed = app.update(Message::Watch(crate::WatchMsg::SymbolIndexDone {
            stamp: app.stamp(),
            indexed: crate::index::build_indexed(&root, files),
        }));
        crate::app::tests::settle_imports(app, indexed);
    }

    /// `file` of the project, opened and drawn: at its top, where it is read
    /// as a page.
    pub(super) fn open(&mut self, file: &str) {
        crate::app::tests::open_synchronously(&mut self.app, file, None);
        // (Its language server's, whether to install it.)
        crate::app::tests::dismiss_overlays(&mut self.app);
        self.opened(None);
    }

    /// The file being opened, `file` of the project, read and drawn: at the
    /// line its visit is of.
    fn land(&mut self, file: &str) {
        let at = self.app.proj.history.current_loc().cloned().unwrap();
        assert!(at.path.ends_with(file), "{at:?}");
        crate::app::tests::land_active_load(&mut self.app, at.path, at.line);
        assert_eq!(self.viewer().rel, file);
        self.opened(at.line);
    }

    /// (What an open asks of the widgets was let go: asked again.)
    fn opened(&mut self, line: Option<usize>) {
        let v = self.app.active_viewer_mut().unwrap();
        v.page_to(line);
        self.told(Message::Noop);
    }

    /// One turn: what `task` does to the widgets, then `events`, and what is
    /// then on screen drawn. What they publish, the app is told, and what
    /// that asks for is done in its turn.
    pub(super) fn turn(
        &mut self,
        task: iced::Task<Message>,
        events: &[Event],
        cursor: mouse::Cursor,
    ) {
        self.published.clear();
        let mut tasks = vec![(task, events.to_vec())];
        while let Some((task, events)) = tasks.pop() {
            let cache = self.cache.take().expect("the last turn's");
            let view = super::super::view(&self.app);
            let mut ui = UserInterface::build(view, self.size, cache, &mut self.renderer);
            let mut operate = |mut op: Box<dyn Operation>| {
                loop {
                    ui.operate(&self.renderer, &mut black_box(&mut *op));
                    match op.finish() {
                        Outcome::Chain(next) => op = next,
                        _ => break,
                    }
                }
            };
            let mut messages = Vec::new();
            match self.awaited {
                Some(awaited) => messages = in_full(task, awaited, &mut operate),
                None => at_once(task).into_iter().for_each(operate),
            }
            let _ = ui.update(
                &[events, redraw().to_vec()].concat(),
                cursor,
                &mut self.renderer,
                &mut clipboard::Null,
                &mut messages,
            );
            let style = iced::advanced::renderer::Style {
                text_color: iced::Color::BLACK,
            };
            ui.draw(&mut self.renderer, &iced::Theme::Light, &style, cursor);
            self.cache = Some(ui.into_cache());
            self.published.extend(messages.iter().cloned());
            for message in messages {
                let asked = self.app.update(message);
                tasks.push((asked, Vec::new()));
            }
        }
    }

    /// Ask its widgets, as they are, what `about` is about.
    pub(super) fn ask(&mut self, about: &mut dyn Operation) {
        let cache = self.cache.take().expect("the last turn's");
        let view = super::super::view(&self.app);
        let mut ui = UserInterface::build(view, self.size, cache, &mut self.renderer);
        ui.operate(&self.renderer, about);
        self.cache = Some(ui.into_cache());
    }

    /// What is on screen, as the picture `to` (`.png` put after it).
    pub(super) fn draw_to(&mut self, to: &std::path::Path) {
        let cache = self.cache.take().expect("the last turn's");
        let (size, cursor) = (self.size, mouse::Cursor::Unavailable);
        let drawn = frame_of_window(&self.app, to, size, cursor, &mut self.renderer, cache);
        self.cache = Some(drawn);
    }

    pub(super) fn told(&mut self, message: Message) {
        let asked = self.app.update(message);
        self.turn(asked, &[], mouse::Cursor::Unavailable);
    }

    pub(super) fn viewer(&self) -> &Viewer {
        self.app.active_viewer().expect("a file")
    }

    pub(super) fn seen(&self) -> Seen {
        self.viewer().page.seen.get()
    }

    /// The line the block at the top of the page is written at.
    pub(super) fn top(&self) -> usize {
        let v = self.viewer();
        v.shows_page().expect("its page").line_of(self.seen().top)
    }
}

/// A file of a hundred parts, each a heading and some lines of prose: part
/// `i` at line `10 * i + 1`.
pub(super) fn hundred_parts() -> String {
    (0..100)
        .map(|i| {
            let prose = format!("Words of part {i}, and more of them to fill its lines. ");
            format!(
                "## Part {i}\n\n{}\n\n- one\n- two\n\n{prose}\n\n\n",
                prose.repeat(4)
            )
        })
        .collect()
}

pub(super) const WHEEL: fn(f32) -> Event = |y| {
    Event::Mouse(mouse::Event::WheelScrolled {
        delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -y },
    })
};

pub(super) const OVER_PAGE: mouse::Cursor = mouse::Cursor::Available(Point { x: 600.0, y: 400.0 });

/// A jump to a line scrolls the page to the block written there, a little
/// room over it, and marks that block; to a file's first line, to its top.
#[test]
fn a_jump_to_a_line_goes_there_in_the_page() {
    let source = hundred_parts();
    let mut window = Window::reading(&source);
    assert_eq!(window.seen().top, 0);
    assert!(window.seen().foot > 0, "{:?}", window.seen());

    // A line in the middle of part 50, its list.
    let line = 10 * 50 + 5;
    window.told(Message::Editor(EditorMsg::OutlineJump(line)));
    let page = window.viewer().page.clone();
    let doc = window.viewer().shows_page().unwrap().clone();
    let item = doc.item_at(None, line).unwrap();
    assert_eq!(doc.line_of(item), line);
    assert_eq!(page.gone_to, Some(item));
    assert_eq!(page.goal, None, "gone to");
    // (What is over it is in the room left there.)
    let seen = window.seen();
    assert_eq!(seen.top, item, "{seen:?}");
    assert!((seen.into + super::super::OVER).abs() < 1.5, "{seen:?}");

    // To the last part: as far as the page goes.
    window.told(Message::Editor(EditorMsg::OutlineJump(10 * 99 + 1)));
    let last = doc.item_at(None, 10 * 99 + 1).unwrap();
    assert!((window.seen().top..=window.seen().foot).contains(&last));
    assert_eq!(window.seen().foot, doc.items() - 1);

    window.told(Message::Editor(EditorMsg::OutlineJump(1)));
    assert_eq!(window.seen().top, 0);
    assert!(window.seen().into <= 0.0, "{:?}", window.seen());

    // A heading's name, as a link in the page has it.
    window.told(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "#part-42".into(),
    }));
    assert_eq!(window.top(), 10 * 42 + 1);
    assert_eq!(window.viewer().target_line, Some(10 * 42 + 1));
}

/// The wheel and the keys scroll it: an arrow a little, a page key what is
/// in view of it, to its end and its beginning — and nothing pulls it back
/// to where a jump went.
#[test]
fn the_keys_scroll_a_page() {
    let mut window = Window::reading(&hundred_parts());
    window.app.code_focused = true;
    window.told(Message::Editor(EditorMsg::OutlineJump(10 * 20 + 1)));
    let jumped = window.seen();
    window.turn(iced::Task::none(), &[WHEEL(500.0)], OVER_PAGE);
    let wheeled = window.seen();
    assert!(wheeled.top > jumped.top, "{jumped:?} {wheeled:?}");
    window.told(Message::Noop);
    assert_eq!(window.seen(), wheeled);

    let key = |window: &mut Window, named: iced::keyboard::key::Named| {
        let pressed = window.app.handle_key(
            iced::keyboard::Key::Named(named),
            iced::keyboard::Modifiers::empty(),
        );
        window.turn(pressed, &[], mouse::Cursor::Unavailable);
    };
    use iced::keyboard::key::Named;
    key(&mut window, Named::ArrowDown);
    let down = window.seen();
    assert!(
        (down.top, down.into) > (wheeled.top, wheeled.into),
        "{down:?}"
    );
    key(&mut window, Named::ArrowUp);
    assert_eq!(window.seen(), wheeled);
    key(&mut window, Named::PageDown);
    let paged = window.seen();
    // What was at the view's foot is in it still, near its top.
    assert!(
        paged.top > wheeled.top && paged.top <= wheeled.foot,
        "{paged:?}"
    );
    key(&mut window, Named::PageUp);
    assert_eq!(window.seen(), wheeled);
    key(&mut window, Named::End);
    let items = window.viewer().shows_page().unwrap().items();
    assert_eq!(window.seen().foot, items - 1);
    key(&mut window, Named::Home);
    assert_eq!(window.seen().top, 0);
}

/// Turned to its source, a file is at the line its page was read at; turned
/// back with nothing scrolled it is where it was, and scrolled, at the block
/// its source was read at.
#[test]
fn a_page_and_its_source_are_read_at_one_place() {
    let mut window = Window::reading(&hundred_parts());
    let turn = Message::Editor(EditorMsg::ToggleMarkdownSource(0));
    window.turn(iced::Task::none(), &[WHEEL(9_000.0)], OVER_PAGE);
    let (read, line) = (window.seen(), window.top());
    assert!(line > 100, "{read:?}");

    window.told(turn.clone());
    let v = window.viewer();
    assert!(v.show_source);
    let line_height = window.app.line_height();
    let first = (v.scroll_y / line_height) as usize + 1;
    assert!(
        (line.saturating_sub(5)..=line).contains(&first),
        "{first} for {line}"
    );
    let place = v.scroll_y;

    // And back, as it was; and its source again.
    window.told(turn.clone());
    assert!(window.viewer().shows_page().is_some());
    let back = window.seen();
    assert_eq!(back.top, read.top, "{back:?} {read:?}");
    assert!((back.into - read.into).abs() < 1.5, "{back:?} {read:?}");
    window.told(turn.clone());
    assert_eq!(window.viewer().scroll_y, place);

    // Read on in its source, with no caret in view: its page opens there.
    window.turn(iced::Task::none(), &[WHEEL(4_000.0)], OVER_PAGE);
    let first = (window.viewer().scroll_y / line_height) as usize + 1;
    assert!(first > line + 50, "{first} for {line}");
    window.told(turn.clone());
    let top = window.top();
    assert!(top <= first && first < top + 10, "{top} for {first}");

    // Scrolled there by a little, its source opens at what is read now.
    window.turn(iced::Task::none(), &[WHEEL(700.0)], OVER_PAGE);
    let line = window.top();
    assert!(line > top);
    window.told(turn);
    let first = (window.viewer().scroll_y / line_height) as usize + 1;
    assert!(
        (line.saturating_sub(5)..=line).contains(&first),
        "{first} for {line}"
    );
}

/// A press on a block is where the reader is; the pane has the keys.
#[test]
fn a_press_on_a_block_is_where_the_reader_is() {
    let mut window = Window::reading(&hundred_parts());
    window.told(Message::Editor(EditorMsg::OutlineJump(10 * 30 + 1)));
    window.app.code_focused = false;
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    // (Wherever a block is down the middle of the view.)
    for y in (300..700).step_by(20) {
        let at = mouse::Cursor::Available(Point::new(600.0, y as f32));
        window.turn(iced::Task::none(), std::slice::from_ref(&press), at);
        if window.app.code_focused {
            break;
        }
    }
    assert!(window.app.code_focused, "no block was pressed");
    let v = window.viewer();
    let (line, _) = v.caret.unwrap();
    let item = v.shows_page().unwrap().item_at(None, line + 1).unwrap();
    let seen = window.seen();
    assert!((seen.top..=seen.foot).contains(&item), "{item} in {seen:?}");
    assert!(line + 1 > 10 * 30);
    assert_eq!(v.target_line, None, "no longer where the jump was");
    assert_eq!(v.page_line(), Some(line + 1));
}

/// Covered by another page and shown again, and shown a second time beside
/// itself, it is where it was read.
#[test]
fn a_page_is_where_it_was_when_it_is_shown_again() {
    let mut window = Window::reading(&hundred_parts());
    window.turn(iced::Task::none(), &[WHEEL(6_000.0)], OVER_PAGE);
    let read = window.seen();
    assert!(read.top > 0);
    let same = |window: &Window| {
        let now = window.seen();
        now.top == read.top && (now.into - read.into).abs() < 1.5
    };
    window.app.proj.stats.showing = true;
    window.told(Message::Noop);
    window.app.proj.stats.showing = false;
    window.told(Message::Noop);
    assert!(same(&window), "{:?}", window.seen());

    window.told(Message::Editor(EditorMsg::ToggleSplit));
    assert_eq!(window.app.proj.active, 1);
    assert_eq!(window.seen().top, read.top, "{:?}", window.seen());
    // The first put away, the second takes its place.
    window.turn(iced::Task::none(), &[], mouse::Cursor::Unavailable);
    let second = window.seen();
    window.told(Message::Editor(EditorMsg::ClosePane(0)));
    assert!(!window.app.proj.split);
    assert_eq!(window.seen().top, second.top, "{:?}", window.seen());
}

/// A paragraph is often one line, hundreds of letters long: a place far along
/// it that is gone to — a match of a search, the next one, a line opened at
/// what was looked for — is scrolled to across as well. One that the line's
/// start shows too leaves the code at its left edge, and one in view where the
/// code is as it is.
#[test]
fn a_place_far_along_a_line_is_brought_into_view() {
    let words = |from: usize| {
        let word = |i: usize| format!("word{i}, ");
        (from..from + 100).map(word).collect::<String>()
    };
    let long = format!("{}needle {}needle {}", words(100), words(200), words(300));
    let source = format!("\\section{{One}}\nA short needle here.\n\n{long}\n");
    let files = [("paper.tex", source.as_str())];
    let mut window = Window::of_project("page-far-along", &files);
    window.open("paper.tex");
    if window.viewer().shows_page().is_some() {
        window.told(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    }
    // How far across the code is, and what of it is in view.
    let seen = |window: &mut Window| {
        let mut probe = ScrollProbe {
            target: crate::ui::code_scroll_id(0),
            found: None,
        };
        window.ask(&mut probe);
        let x = probe.found.expect("the code").x;
        let kept = window.viewer().scroll_x;
        assert!((x - kept).abs() < 1.0, "at {x}, and taken to be at {kept}");
        let column = window.app.code_column();
        let code = crate::ui::code_rect(&window.app, 0).unwrap();
        let first = (x / column).ceil() as usize;
        (x, first..first + ((code.width - 160.0) / column) as usize)
    };
    let query = EditorMsg::FindQueryChanged("needle".into());
    for message in [EditorMsg::FindOpened, query] {
        window.told(Message::Editor(message));
    }
    assert_eq!(window.viewer().caret.map(|(line, _)| line), Some(1));
    assert_eq!(seen(&mut window).0, 0.0);
    let mut before = 0.0;
    for nth in [0, 1] {
        window.told(Message::Editor(EditorMsg::FindStep(1)));
        let col = long.match_indices("needle").nth(nth).unwrap().0;
        assert_eq!(window.viewer().caret, Some((3, col)));
        let (x, columns) = seen(&mut window);
        assert!(columns.contains(&col) && columns.contains(&(col + 6)));
        assert!(x > before, "{x} after {before}");
        before = x;
    }
    // Left where it is in view already, and back at the edge for a short line.
    window.told(Message::Editor(EditorMsg::FindClosed));
    window.app.code_focused = true;
    let pressed = window.app.handle_key(
        keyboard::Key::Character("b".into()),
        keyboard::Modifiers::empty(),
    );
    window.turn(pressed, &[], mouse::Cursor::Unavailable);
    assert_eq!(seen(&mut window).0, before);
    window.told(Message::Editor(EditorMsg::OutlineJump(1)));
    assert_eq!(seen(&mut window).0, 0.0);
}

/// Another file opened in its place is read from its top.
#[test]
fn another_file_is_read_from_its_top() {
    let source = hundred_parts();
    let files = [("a.md", source.as_str()), ("b.md", source.as_str())];
    let mut window = Window::of_project("page-another-file", &files);
    window.open("a.md");
    window.turn(iced::Task::none(), &[WHEEL(6_000.0)], OVER_PAGE);
    assert!(window.seen().top > 0);
    window.open("b.md");
    assert_eq!(window.viewer().rel, "b.md");
    assert_eq!(window.seen().top, 0);
    assert!(window.seen().into <= 0.0);
}

/// What is looked for in a page is gone to: the block that has it, marked,
/// and the next one with the next press.
#[test]
fn a_match_is_gone_to_in_the_page() {
    let mut window = Window::reading(&hundred_parts());
    window.told(Message::Editor(EditorMsg::FindOpened));
    let query = "part 7".to_string();
    window.told(Message::Editor(EditorMsg::FindQueryChanged(query)));
    let matches = window.app.proj.find.matches.clone();
    assert!(matches.len() > 20, "{matches:?}");
    let at = |window: &Window| {
        let v = window.viewer();
        let doc = v.shows_page().expect("its page");
        let gone_to = v.page.gone_to.expect("a block marked");
        let seen = window.seen();
        assert!(
            (seen.top..=seen.foot).contains(&gone_to),
            "{gone_to}: {seen:?}"
        );
        assert_eq!(v.target_line, v.caret.map(|(line, _)| line + 1));
        (v.caret.unwrap().0, doc.line_of(gone_to))
    };
    let (line, block) = at(&window);
    assert_eq!(line, matches[0].0);
    assert!(
        (block..block + 5).contains(&(line + 1)),
        "{line} in {block}"
    );

    // As far as another part of the file that has it.
    let mut last = line;
    for _ in 0..matches.len() - 1 {
        window.told(Message::Editor(EditorMsg::FindStep(1)));
        let (line, _) = at(&window);
        assert!(line >= last, "{line} after {last}");
        last = line;
    }
    assert_eq!(last, matches[matches.len() - 1].0);
    assert!(last > 10 * 70, "{last}");
}

/// What a paper's page has nothing of — a command it defines — is found in
/// its source, which its file is read as from then on no more than before.
#[test]
fn a_match_the_page_has_not_is_shown_in_the_source() {
    let paper = r"\documentclass{article}
\newcommand{\weight}[1]{w_{#1}}
\begin{document}
\section{One}
The weight is small.
\end{document}
";
    let mut window = Window::of_project("page-find-source", &[("paper.tex", paper)]);
    window.open("paper.tex");
    window.told(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    window.app.settle_page(0);
    window.told(Message::Noop);
    assert!(window.viewer().shows_page().is_some());

    window.told(Message::Editor(EditorMsg::FindOpened));
    window.told(Message::Editor(EditorMsg::FindQueryChanged(
        "is small".into(),
    )));
    assert!(window.viewer().shows_page().is_some());
    assert_eq!(window.viewer().caret.map(|(line, _)| line), Some(4));
    window.told(Message::Editor(EditorMsg::FindQueryChanged(
        "newcommand".into(),
    )));
    let v = window.viewer();
    assert!(v.show_source && v.shows_page().is_none());
    assert_eq!(v.caret.map(|(line, _)| line), Some(1));
    assert!(
        window.app.read_as_pages.contains("latex"),
        "chosen, and not unchosen"
    );
}

/// Back from where a link led, a page is where its reader left it, and
/// Forward leads there again.
#[test]
fn back_leads_to_where_a_page_was_read() {
    let mut source = hundred_parts();
    source.push_str("See [the other](b.md).\n");
    let files = [("a.md", source.as_str()), ("b.md", source.as_str())];
    let mut window = Window::of_project("page-back", &files);
    window.open("a.md");
    window.turn(iced::Task::none(), &[WHEEL(6_000.0)], OVER_PAGE);
    let (read, line) = (window.seen(), window.top());
    assert!(read.top > 0);

    window.told(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "b.md".into(),
    }));
    window.land("b.md");
    assert_eq!(window.seen().top, 0, "{:?}", window.seen());
    window.told(Message::Reading(crate::ReadingMsg::GoBack));
    window.land("a.md");
    assert_eq!(window.top(), line, "{:?} {read:?}", window.seen());
    window.told(Message::Reading(crate::ReadingMsg::GoForward));
    window.land("b.md");
    assert_eq!(window.seen().top, 0, "{:?}", window.seen());
}

/// A file of commands alone has no page: the choice stays in its header,
/// faded, and a press on it does nothing.
#[test]
fn a_file_of_commands_has_its_page_faded() {
    let files = [
        (
            "setup.tex",
            "\\newcommand{\\R}{\\mathbb{R}}\n\\newcommand{\\N}{\\mathbb{N}}\n",
        ),
        ("paper.tex", "\\section{One}\nWords.\n"),
    ];
    let mut window = Window::of_project("page-faded", &files);
    let press = |window: &mut Window| {
        sent_by_the_one_named(&window.app, "Rendered")
            .into_iter()
            .any(|m| matches!(m, Message::Editor(EditorMsg::ToggleMarkdownSource(0))))
    };
    window.open("setup.tex");
    assert!(window.app.has_no_page(window.viewer()));
    assert!(!press(&mut window));
    window.open("paper.tex");
    assert!(!window.app.has_no_page(window.viewer()));
    assert!(press(&mut window));
}

/// How a file is shown is turned among the header's tools, by a glyph: its
/// name is where the pointer rests, and no word stands beside the file's. It
/// stays under the pointer as it is pressed, and the tools every file has
/// where they are.
#[test]
fn a_file_is_turned_among_its_tools() {
    let files = [
        ("a.rs", "fn main() {}\n"),
        ("b.md", "# One\n\nWords.\n"),
        ("c.tex", "\\section{One}\nWords.\n"),
    ];
    let mut window = Window::of_project("page-switch", &files);
    window.open("a.rs");
    let first = crate::ui::file_tool_rect(&window.app, 0);
    assert!(crate::ui::sheet::own_tool_rect(&window.app, 0).is_none());
    for (file, names) in [
        ("b.md", ["Source", "Rendered"]),
        ("c.tex", ["Rendered", "Source"]),
    ] {
        window.open(file);
        // (A document's PDF, where Clew draws one, keeps with it: beside it.)
        let before = usize::from(window.app.synced().is_some());
        let place = crate::ui::sheet::own_tool_rect(&window.app, before);
        let at = place.expect("the switch").center();
        for name in names {
            assert!(!shows(&mut sim_of(&window.app), name), "{name}, at rest");
            super::super::tip::warm_now();
            let mut sim = sim_of(&window.app);
            sim.point_at(at);
            let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: at })]);
            assert!(shows(&mut sim, name), "{file}: {name}");
            drop(sim);
            let sent = press_at(&window.app, at);
            assert!(
                matches!(
                    sent[..],
                    [Message::Editor(EditorMsg::ToggleMarkdownSource(0))]
                ),
                "{file}: {sent:?}"
            );
            for message in sent {
                window.told(message);
            }
            window.app.settle_page(0);
            window.told(Message::Noop);
            assert_eq!(crate::ui::sheet::own_tool_rect(&window.app, before), place);
            assert_eq!(crate::ui::file_tool_rect(&window.app, 0), first);
        }
    }
}

/// In the narrowest window a file's name ends in "…" before its tools, and
/// the trail under it lets its oldest stops go, not the end of its last: both
/// ran on, under the tools and off the sheet.
#[test]
fn a_narrow_header_is_cut_at_its_words() {
    let names = [
        "a-first-file-read.tex",
        "another-of-them.md",
        "the-third-file.tex",
    ];
    let files: Vec<_> = names.map(|name| (name, "Words.\n")).into();
    let mut window = Window::of_project("page-narrow", &files);
    window.app.show_left_sidebar = true;
    for file in names {
        window.open(file);
    }
    for width in [760.0, 1280.0] {
        window.app.window_width = width;
        let size = Size::new(width, 600.0);
        let app = &window.app;
        let own = usize::from(app.synced().is_some());
        let tools = crate::ui::sheet::own_tool_rect(app, own).unwrap();
        let sheet = crate::ui::sheet::sheet_content_left(app);
        let ends = crate::ui::sheet::sheet_content_right(width);
        // (The file tree beside the sheet has their names too.)
        let on_sheet = |name: &str| -> Vec<iced::Rectangle> {
            let start = &name[..6];
            (0..)
                .map_while(|nth| {
                    let named = |t: &str| t == name || t.starts_with(start) && t.ends_with('…');
                    text_at(&mut sim_sized(app, size), named, nth)
                })
                .filter(|at| at.x > sheet)
                .collect()
        };
        let [title, stop] = on_sheet(names[2])[..] else {
            panic!("{width}: {:?}", on_sheet(names[2]));
        };
        assert!(
            title.x + title.width <= tools.x,
            "{width}: {title:?} {tools:?}"
        );
        assert!(stop.y > title.y + title.height, "{width}: {stop:?}");
        assert!(stop.x + stop.width <= ends, "{width}: {stop:?}");
        let oldest = usize::from(width > 1000.0);
        assert_eq!(on_sheet(names[0]).len(), oldest, "{width}: the oldest stop");
    }
}

/// A book's main file has nothing of its own but the names of its chapters,
/// and its page is all of them, written with the commands it takes in from
/// another. Turned to it from the line that takes a chapter in, it opens at
/// that chapter; and back, read on into the next, at the line of that.
#[test]
fn a_main_file_of_chapters_alone_is_read_as_their_page() {
    let words = "Words of a chapter, one after another, to fill its lines. ".repeat(30);
    let chapter = |title: &str, label: &str| {
        let paragraphs = format!("{words}\n\n").repeat(9);
        format!("\\chapter{{{title}}}\\label{{{label}}}\nOver \\(\\R\\).\n\n{paragraphs}")
    };
    let chapters = [("One", "ch:one"), ("Two", "ch:two"), ("Three", "ch:three")];
    let [one, two, three] = chapters.map(|(title, label)| chapter(title, label));
    let main = r"\documentclass{book}
\input{setup}

\begin{document}
\input{chapters/one}
\input{chapters/two}
\input{chapters/three}
\end{document}
";
    let files = [
        ("main.tex", main),
        ("setup.tex", "\\newcommand{\\R}{\\mathbb{R}}\n"),
        ("chapters/one.tex", one.as_str()),
        ("chapters/two.tex", two.as_str()),
        ("chapters/three.tex", three.as_str()),
    ];
    let mut window = Window::of_project("page-main-file", &files);
    window.open("main.tex");
    let v = window.app.active_viewer_mut().unwrap();
    v.caret = Some((5, 0));
    let turn = Message::Editor(EditorMsg::ToggleMarkdownSource(0));
    window.told(turn.clone());
    window.app.settle_page(0);
    assert!(window.viewer().show_source, "until its formulas are in");
    window.told(Message::Noop);
    let v = window.viewer();
    let doc = v.shows_page().expect("its page").clone();
    let second = doc.item_at(Some("chapters/two.tex"), 1).unwrap();
    assert!(second > 2 && doc.item_at(None, 6) == Some(second));
    assert_eq!(v.page.gone_to, None, "nothing was jumped to");
    // (As high in the view as its line was.)
    let seen = window.seen();
    assert!(seen.top == second - 1 && seen.foot > second, "{seen:?}");
    // The command of `setup.tex`, as it is set.
    assert!(
        doc.math.iter().any(|f| f.tex.contains("mathbb")),
        "{:?}",
        doc.math
    );

    // The wheel on to the third, and its source.
    let third = doc.item_at(Some("chapters/three.tex"), 1).unwrap();
    for _ in 0..60 {
        if window.seen().top > third {
            break;
        }
        window.turn(iced::Task::none(), &[WHEEL(300.0)], OVER_PAGE);
    }
    assert!(window.seen().top > third, "{:?}", window.seen());
    window.told(turn);
    let v = window.viewer();
    assert!(v.show_source);
    assert_eq!(v.caret, Some((6, 0)));
}

/// By hand, every LaTeX and Typst file under `PAGES_DIR` read as its page in
/// the window: how long each takes to be made and to be drawn, the slowest
/// first. `PAGES_SHOW=<part of a path>` keeps to the files it names.
/// `PAGES_DIR=<folder> cargo test --offline --locked -p clew --bin clew --
/// --ignored --nocapture pages_of_a_real_folder_in_the_window`.
#[test]
#[ignore = "reads the folder PAGES_DIR names"]
fn pages_of_a_real_folder_in_the_window() {
    let Ok(folder) = std::env::var("PAGES_DIR") else {
        return;
    };
    let only = std::env::var("PAGES_SHOW").unwrap_or_default();
    let mut window = Window::reading("");
    window.open_project(PathBuf::from(folder).canonicalize().unwrap());
    let files = window.app.proj.project.as_ref().unwrap().files.clone();
    let mut told = Vec::new();
    for file in files.iter().filter(|f| f.rel.contains(&only)) {
        if !["tex", "typ"]
            .iter()
            .any(|e| file.rel.ends_with(&format!(".{e}")))
        {
            continue;
        }
        crate::app::tests::open_synchronously(&mut window.app, &file.rel, None);
        let v = window.app.active_viewer().unwrap();
        if v.rel != file.rel || !v.has_page_made() || window.app.has_no_page(v) {
            continue;
        }
        let source = v.source.len();
        let _ = window
            .app
            .update(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
        let began = std::time::Instant::now();
        window.app.settle_page(0);
        let made = began.elapsed();
        let _ = window.app.update(Message::Noop);
        let Some(doc) = window.viewer().shows_page().cloned() else {
            let v = window.viewer();
            let coming =
                v.md.as_ref()
                    .map(|doc| window.app.formulas.mostly_coming(doc));
            println!(
                "no page: {} made {} asked {} wanted {} formulas coming {coming:?}",
                file.rel,
                v.page.of.is_some(),
                v.page.asked.is_some(),
                v.page.wanted
            );
            continue;
        };
        let began = std::time::Instant::now();
        window.told(Message::Noop);
        let first = began.elapsed();
        let began = std::time::Instant::now();
        window.told(Message::Noop);
        let again = began.elapsed();
        let began = std::time::Instant::now();
        window.turn(iced::Task::none(), &[WHEEL(3_000.0)], OVER_PAGE);
        let scrolled = began.elapsed();
        told.push((
            again,
            made,
            first,
            scrolled,
            source,
            doc.items(),
            file.rel.clone(),
        ));
        let _ = window
            .app
            .update(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    }
    told.sort();
    for (again, made, first, scrolled, source, items, rel) in told.iter().rev().take(25) {
        println!(
            "made {made:>7.0?}  first {first:>7.0?}  again {again:>7.0?}  scrolled {scrolled:>7.0?}  \
             {source:>7} bytes  {items:>5} items  {rel}"
        );
    }
    println!("{} pages", told.len());
}

/// The wash on what a jump landed on goes at a press anywhere on the page:
/// on a block, and beside the blocks too — in the page's margin, between
/// two of them. It stayed through every press but one on a block, and read
/// as a thing chosen ("when I click the other space, this highlighted bg
/// should disappear").
#[test]
fn a_press_beside_the_blocks_lets_go_of_what_was_jumped_to() {
    let mut window = Window::reading(&hundred_parts());
    let jump = Message::Editor(EditorMsg::OutlineJump(10 * 30 + 1));
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    let on_block = |m: &Message| matches!(m, Message::Editor(EditorMsg::PagePressed { .. }));
    let beside = |m: &Message| matches!(m, Message::Editor(EditorMsg::PageBeside(_)));
    // Down the middle of the view, jumped there and washed each time: the
    // first press that is on the page and on no block of it, between two.
    let mut pressed_beside = false;
    for y in (300..700).step_by(10) {
        window.told(jump.clone());
        let v = window.viewer();
        assert!(
            v.target_line.and(v.page.gone_to).is_some(),
            "a block washed"
        );
        window.app.code_focused = false;
        let at = mouse::Cursor::Available(Point::new(600.0, y as f32));
        window.turn(iced::Task::none(), std::slice::from_ref(&press), at);
        assert!(window.published.iter().any(beside), "{y}: off the page");
        assert_eq!(window.viewer().target_line, None, "{y}: still washed");
        assert!(window.app.code_focused, "{y}: the pane has the keys");
        if !window.published.iter().any(on_block) {
            pressed_beside = true;
            break;
        }
    }
    assert!(pressed_beside, "every press was on a block");
}

/// By hand, a Markdown file read as its page, its formulas typeset, drawn to
/// a picture: `PAGE_FILE=<file> PAGE_SHOT=<picture, .png put after it>`
/// (light with `PROBE_LIGHT`). `cargo test --offline --locked -p clew --bin
/// clew -- --ignored --nocapture by_hand_a_markdown_file_drawn_as_its_page`.
#[test]
#[ignore = "reads the file PAGE_FILE names"]
fn by_hand_a_markdown_file_drawn_as_its_page() {
    let (Ok(file), Ok(shot)) = (std::env::var("PAGE_FILE"), std::env::var("PAGE_SHOT")) else {
        return;
    };
    let source = std::fs::read_to_string(&file).expect("the file");
    let mut window = Window::reading(&source);
    window.told(Message::Tick);
    window.app.settle_formulas();
    // (The theme is set once the app is made: making it sets the dark one.)
    crate::theme::set_light(std::env::var_os("PROBE_LIGHT").is_some());
    window.told(Message::Noop);
    window.draw_to(std::path::Path::new(&shot));
    crate::theme::set_light(false);
}

/// The wash on what a jump landed on goes at a press on a link of the page
/// and on a code block's Copy, as at any other press on it: a link to the
/// web, or to nothing the project has, left it lit, and so did a copy. A
/// link to a place of the page washes that place.
#[test]
fn a_press_on_a_link_or_a_copy_lets_go_of_what_was_jumped_to() {
    let mut window = Window::reading(&hundred_parts());
    let jump = Message::Editor(EditorMsg::OutlineJump(10 * 30 + 1));
    let washed = |window: &Window| {
        let v = window.viewer();
        v.target_line.and(v.page.gone_to).is_some()
    };
    window.told(jump.clone());
    assert!(washed(&window), "a block washed");
    let _ = window.app.update(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "no/such/page.md".into(),
    }));
    assert_eq!(window.viewer().target_line, None, "after a link");

    window.told(jump);
    assert!(washed(&window), "a block washed");
    // (Its task, which writes to the clipboard, is not run.)
    let _ = window.app.update(Message::Editor(EditorMsg::PageCopy {
        pane: 0,
        code: "cargo build".into(),
    }));
    assert_eq!(window.viewer().target_line, None, "after a copy");
    assert_eq!(window.app.status, "Copied 1 line");

    window.told(Message::Editor(EditorMsg::PageLink {
        pane: 0,
        url: "#part-42".into(),
    }));
    assert_eq!(window.viewer().target_line, Some(10 * 42 + 1));

    // A pane's page says which pane its Copy was pressed in.
    let window = Window::reading("# Build\n\n```sh\ncargo build\n```\n");
    let offered = crate::ui::heard::gather_of(|| crate::ui::view(&window.app));
    let copies: Vec<&Message> = offered
        .iter()
        .filter(|t| t.title == "Copy")
        .map(|t| &t.message)
        .collect();
    assert!(
        matches!(
            copies.as_slice(),
            [Message::Editor(EditorMsg::PageCopy { pane: 0, code })] if code == "cargo build"
        ),
        "{copies:?}"
    );
}
