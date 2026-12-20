//! The Outline in the window (`ui::outline`): its rows, the one lit as the
//! file beside it is read, its search — and, by hand, pictures of it over
//! each kind of file.

use super::pages::{OVER_PAGE, WHEEL, Window, hundred_parts};
use super::*;
use crate::{ReadingMsg, SidebarTab};

/// The Outline put beside what `window` reads.
fn beside(mut window: Window) -> Window {
    window.app.show_left_sidebar = true;
    window.app.sidebar = SidebarTab::Outline;
    window.told(Message::Noop);
    window
}

/// The part lit, and its name.
fn lit(window: &Window) -> Option<(usize, String)> {
    let outline = window.app.outline().expect("a file");
    let at = window.app.outline_here(&outline).part?;
    Some((at, outline.parts[at].name.clone()))
}

fn lit_name(window: &Window) -> String {
    lit(window).map_or(String::new(), |(_, name)| name)
}

/// The rows in view, each what it says and where it is.
fn rows_seen(window: &mut Window) -> Vec<(String, Rectangle)> {
    use iced_test::selector::{Candidate, Selector};
    let (edge, foot) = (window.app.sidebar_width, window.size.height - 40.0);
    let in_list = move |candidate: Candidate<'_>| match candidate {
        Candidate::Text {
            content,
            visible_bounds: Some(at),
            ..
        } if at.x < edge && at.y > 130.0 && at.y < foot => Some((content.to_string(), at)),
        _ => None,
    };
    let mut find = in_list.find_all();
    window.ask(&mut black_box(&mut find));
    match find.finish() {
        Outcome::Some(seen) => seen,
        _ => Vec::new(),
    }
}

/// Whether the row `name` is whole in view.
fn row_seen(window: &mut Window, name: &str) -> Option<Rectangle> {
    let rows = rows_seen(window);
    rows.into_iter()
        .find_map(|(said, at)| (said == name && at.height > 12.0).then_some(at))
}

/// How far down the list is.
fn list_at(window: &mut Window) -> f32 {
    let mut probe = ScrollProbe {
        target: crate::ui::outline_list_id(),
        found: None,
    };
    window.ask(&mut probe);
    probe.found.expect("the list").y
}

/// The first `parts` of [`hundred_parts`].
fn first_parts(parts: usize) -> String {
    let lines: Vec<String> = hundred_parts().lines().map(str::to_string).collect();
    lines[..10 * parts].join("\n")
}

const OVER_LIST: mouse::Cursor = mouse::Cursor::Available(Point { x: 120.0, y: 500.0 });

fn press_at(window: &mut Window, at: Rectangle) {
    let button = mouse::Button::Left;
    let pressed = [
        Event::Mouse(mouse::Event::ButtonPressed(button)),
        Event::Mouse(mouse::Event::ButtonReleased(button)),
    ];
    let over = mouse::Cursor::Available(at.center());
    window.turn(iced::Task::none(), &pressed, over);
}

/// A page read on by the wheel lights each of its parts in its turn, from the
/// first to the last, and each again on the way back.
#[test]
fn each_part_of_a_page_is_lit_in_its_turn() {
    let mut window = beside(Window::reading(&first_parts(14)));
    assert_eq!(lit(&window), Some((0, "Part 0".into())));
    let mut read = vec![0];
    for (step, parts) in [
        (80.0, (0..14).collect::<Vec<_>>()),
        (-80.0, (0..14).rev().collect()),
    ] {
        for _ in 0..60 {
            window.turn(iced::Task::none(), &[WHEEL(step)], OVER_PAGE);
            let (at, _) = lit(&window).expect("a part");
            if read.last() != Some(&at) {
                read.push(at);
            }
        }
        assert_eq!(read, parts);
        read = vec![*read.last().unwrap()];
    }
}

/// The app is told where a page is read as another part of it is, and of
/// nothing as it is scrolled within one.
#[test]
fn a_page_scrolled_within_a_part_says_nothing() {
    let mut window = beside(Window::reading(&first_parts(14)));
    let (mut told, mut lights) = (0, 0);
    let mut last = lit(&window);
    for _ in 0..40 {
        window.turn(iced::Task::none(), &[WHEEL(20.0)], OVER_PAGE);
        let other = lit(&window) != last;
        let said = window.published.len();
        assert_eq!(said, usize::from(other), "{:?}", window.published);
        (told, lights) = (told + said, lights + usize::from(other));
        last = lit(&window);
    }
    assert!((1..8).contains(&told), "{told}");
    assert_eq!(told, lights);

    // With the Outline away, of none at all.
    window.app.sidebar = SidebarTab::Files;
    window.told(Message::Noop);
    for _ in 0..20 {
        window.turn(iced::Task::none(), &[WHEEL(40.0)], OVER_PAGE);
        assert!(window.published.is_empty(), "{:?}", window.published);
    }
}

/// The list is kept where the page is read: gone to from elsewhere, or read
/// on. Scrolled by the reader it stays where they put it until then, and one
/// of its rows pressed leaves it where it is.
#[test]
fn the_list_is_kept_where_the_reader_is() {
    let mut window = beside(Window::reading(&hundred_parts()));
    assert_eq!(list_at(&mut window), 0.0);
    window.told(Message::Editor(EditorMsg::OutlineJump(10 * 60 + 1)));
    assert_eq!(lit_name(&window), "Part 60");
    assert!(row_seen(&mut window, "Part 60").is_some());
    let kept = list_at(&mut window);
    assert!(kept > 600.0, "{kept}");

    // The last in view, pressed.
    let rows = rows_seen(&mut window);
    let (name, at) = rows.iter().rev().find(|(_, at)| at.height > 12.0).unwrap();
    let (name, at) = (name.clone(), *at);
    press_at(&mut window, at);
    assert_eq!(lit_name(&window), name);
    let line = window.top();
    assert_eq!(format!("Part {}", line / 10), name);
    assert_eq!(list_at(&mut window), kept);
    window.told(Message::Noop);
    assert_eq!(list_at(&mut window), kept);

    // Looked through: it is the reader's, whatever else goes on.
    window.turn(iced::Task::none(), &[WHEEL(-800.0)], OVER_LIST);
    let put = list_at(&mut window);
    assert!((kept - put - 800.0).abs() < 1.0, "{put} of {kept}");
    assert!(!rows_seen(&mut window).is_empty());
    window.told(Message::Noop);
    assert_eq!(list_at(&mut window), put);
    assert_eq!(lit_name(&window), name, "the page was not scrolled");

    // Read on, it comes after.
    window.turn(iced::Task::none(), &[WHEEL(900.0)], OVER_PAGE);
    let now = lit_name(&window);
    assert_ne!(now, name);
    assert!(row_seen(&mut window, &now).is_some(), "{now}");

    // To the page's end and back to its beginning, at once.
    window.turn(iced::Task::none(), &[WHEEL(90_000.0)], OVER_PAGE);
    assert_eq!(lit_name(&window), "Part 99");
    assert!(row_seen(&mut window, "Part 99").is_some());
    window.turn(iced::Task::none(), &[WHEEL(-90_000.0)], OVER_PAGE);
    assert_eq!(lit_name(&window), "Part 0");
    assert_eq!(list_at(&mut window), 0.0);
}

/// The keys, a press on the page and its source light the part too: the one
/// the caret is in.
#[test]
fn the_part_lit_is_where_the_caret_is() {
    let mut window = beside(Window::reading(&hundred_parts()));
    window.app.code_focused = true;
    window.told(Message::Editor(EditorMsg::OutlineJump(10 * 20 + 6)));
    assert_eq!(lit_name(&window), "Part 20");
    let key = |window: &mut Window, named: iced::keyboard::key::Named| {
        let pressed = window.app.handle_key(
            iced::keyboard::Key::Named(named),
            iced::keyboard::Modifiers::empty(),
        );
        window.turn(pressed, &[], mouse::Cursor::Unavailable);
    };
    use iced::keyboard::key::Named;
    key(&mut window, Named::PageDown);
    let (paged, _) = lit(&window).unwrap();
    assert!(paged > 20, "{paged}");
    key(&mut window, Named::End);
    assert_eq!(lit_name(&window), "Part 99");
    key(&mut window, Named::Home);
    assert_eq!(lit_name(&window), "Part 0");

    // A press low in the page: that block's part, and not the one read at
    // the place it is scrolled to.
    let before = lit(&window).unwrap().0;
    let press = Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left));
    for y in (640..800).rev().step_by(16) {
        let at = mouse::Cursor::Available(Point::new(700.0, y as f32));
        window.turn(iced::Task::none(), std::slice::from_ref(&press), at);
        if window.viewer().page.at_caret {
            break;
        }
    }
    let (line, _) = window.viewer().caret.expect("a press");
    assert_eq!(lit(&window).unwrap().0, line / 10);
    assert!(lit(&window).unwrap().0 > before);

    // In its source, as the caret is moved.
    window.told(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    assert!(window.viewer().show_source);
    use crate::viewer::Motion;
    window.told(Message::Editor(EditorMsg::MoveCaret(Motion::ToLine(312))));
    assert_eq!(lit_name(&window), "Part 31");
    assert!(row_seen(&mut window, "Part 31").is_some());
    window.told(Message::Editor(EditorMsg::MoveCaret(Motion::FileEnd)));
    assert_eq!(lit_name(&window), "Part 99");
}

/// Code scrolled away from its caret is read where it is scrolled to: to its
/// last function at its end.
#[test]
fn the_part_lit_follows_code_scrolled_past_its_caret() {
    let code: String = (0..60)
        .map(|i| format!("/// What {i} does.\nfn part_{i}() {{\n    run();\n    run();\n}}\n\n"))
        .collect();
    let mut window = Window::of_project("outline-code", &[("src/parts.rs", code.as_str())]);
    window.open("src/parts.rs");
    let mut window = beside(window);
    use crate::viewer::Motion;
    window.told(Message::Editor(EditorMsg::MoveCaret(Motion::ToLine(
        6 * 4 + 2,
    ))));
    assert_eq!(lit_name(&window), "part_4");
    // On the comment over it, and on the empty line under it.
    window.told(Message::Editor(EditorMsg::MoveCaret(Motion::ToLine(6 * 4))));
    assert_eq!(lit_name(&window), "part_4");
    window.told(Message::Editor(EditorMsg::MoveCaret(Motion::ToLine(
        6 * 4 + 5,
    ))));
    assert_eq!(lit_name(&window), "part_4");

    // The caret in view still, it is the one.
    window.turn(iced::Task::none(), &[WHEEL(60.0)], OVER_PAGE);
    assert_eq!(lit_name(&window), "part_4");
    window.turn(iced::Task::none(), &[WHEEL(1_500.0)], OVER_PAGE);
    let (read, _) = lit(&window).unwrap();
    assert!((10..40).contains(&read), "{read}");
    window.turn(iced::Task::none(), &[WHEEL(90_000.0)], OVER_PAGE);
    assert_eq!(lit_name(&window), "part_59");
    window.turn(iced::Task::none(), &[WHEEL(-90_000.0)], OVER_PAGE);
    assert_eq!(lit_name(&window), "part_0");
    window.turn(iced::Task::none(), &[WHEEL(60.0)], OVER_PAGE);
    assert_eq!(lit_name(&window), "part_4", "back in view");
}

/// A data file's rows light its keys: the one picked, or where it is scrolled
/// to; a row pressed goes to its key.
#[test]
fn the_part_lit_is_the_key_read() {
    let keys: Vec<String> = (0..80)
        .map(|i| format!("  \"key{i}\": {{\n    \"a\": 1,\n    \"b\": [1, 2]\n  }}"))
        .collect();
    let json = format!("{{\n{}\n}}\n", keys.join(",\n"));
    let mut window = Window::of_project("outline-data", &[("config.json", json.as_str())]);
    window.open("config.json");
    let mut window = beside(window);
    assert!(window.viewer().shows_data().is_some());
    assert_eq!(lit_name(&window), "key0");
    let outline = window.app.outline().unwrap();
    let at = outline
        .parts
        .iter()
        .position(|p| p.name == "key30")
        .unwrap();
    window.told(Message::Reading(ReadingMsg::OutlineGo(at)));
    assert_eq!(lit(&window), Some((at, "key30".into())));
    let picked = window.viewer().data.as_ref().unwrap().line();
    assert_eq!(picked, Some(outline.parts[at].line - 1));
    window.turn(iced::Task::none(), &[WHEEL(90_000.0)], OVER_PAGE);
    let (last, _) = lit(&window).unwrap();
    assert!(last > at, "{last} after {at}");
}

/// A notebook of `texts` of cells, each a heading over some lines and a cell
/// of code.
fn notebook(texts: usize) -> String {
    let cell = |kind: &str, source: String| {
        let source = serde_json::to_string(&source).unwrap();
        match kind {
            "code" => format!(
                "{{\"cell_type\":\"code\",\"execution_count\":1,\"metadata\":{{}},\"outputs\":[],\"source\":{source}}}"
            ),
            _ => format!("{{\"cell_type\":\"markdown\",\"metadata\":{{}},\"source\":{source}}}"),
        }
    };
    let cells: Vec<String> = (0..texts)
        .flat_map(|i| {
            let words = "Words about it, and more of them. ".repeat(6 + i % 5);
            let code: String = (0..3 + i % 4).map(|n| format!("run({n})\n")).collect();
            [
                cell("markdown", format!("## Step {i}\n\n{words}")),
                cell("code", format!("step_{i} = 1\n{code}")),
            ]
        })
        .collect();
    format!(
        "{{\"cells\":[{}],\"metadata\":{{\"kernelspec\":{{\"language\":\"python\",\"name\":\"python3\"}}}},\"nbformat\":4,\"nbformat_minor\":5}}",
        cells.join(",")
    )
}

/// A notebook's headings, its cells of code under them; it is scrolled to the
/// very cell gone to, wherever its length had that guessed to be.
#[test]
fn a_notebook_is_gone_to_by_its_parts() {
    let book = notebook(40);
    let mut window = Window::of_project("outline-book", &[("tour.ipynb", book.as_str())]);
    opened(&mut window.app, "tour.ipynb", None);
    let mut window = beside(window);
    assert!(window.viewer().shows_cells().is_some());
    assert_eq!(lit_name(&window), "Step 0");
    let outline = window.app.outline().unwrap();
    let at = |name: &str| outline.parts.iter().position(|p| p.name == name).unwrap();
    for (name, cell) in [
        ("Step 25", 50),
        ("[1] step_25 = 1", 51),
        ("Step 3", 6),
        ("[1] step_30 = 1", 61),
    ] {
        window.told(Message::Reading(ReadingMsg::OutlineGo(at(name))));
        let seen = window.seen();
        assert_eq!(seen.top, cell, "{name}: {seen:?}");
        assert!((seen.into + super::super::OVER).abs() < 1.5, "{seen:?}");
        assert_eq!(lit(&window), Some((at(name), name.into())));
    }
    // Scrolled, it is read where it is scrolled to; nothing pulls it back.
    window.turn(iced::Task::none(), &[WHEEL(600.0)], OVER_PAGE);
    assert!(window.seen().top > 61, "{:?}", window.seen());
    assert_ne!(lit_name(&window), "[1] step_30 = 1");
    let read = window.seen();
    window.told(Message::Noop);
    assert_eq!(window.seen(), read);
    window.turn(iced::Task::none(), &[WHEEL(90_000.0)], OVER_PAGE);
    assert_eq!(lit_name(&window), "[1] step_39 = 1");
    window.turn(iced::Task::none(), &[WHEEL(-90_000.0)], OVER_PAGE);
    assert_eq!(lit_name(&window), "Step 0");
}

/// A search lists what it finds, from the list's top; Enter goes to the
/// first, and the search stays. Cleared, the list is back where the reader
/// is. Another file is looked through afresh.
#[test]
fn a_search_of_the_outline() {
    let files = [
        ("guide.md", hundred_parts()),
        ("other.md", "# Other\n\n## Things\n".to_string()),
    ];
    let files: Vec<(&str, &str)> = files
        .iter()
        .map(|(rel, text)| (*rel, text.as_str()))
        .collect();
    let mut window = Window::of_project("outline-search", &files);
    window.open("guide.md");
    let mut window = beside(window);
    window.told(Message::Editor(EditorMsg::OutlineJump(10 * 60 + 1)));
    let kept = list_at(&mut window);
    assert!(kept > 0.0);

    let search = |words: &str| Message::Reading(ReadingMsg::OutlineSearch(words.into()));
    window.told(search("7 part"));
    assert_eq!(list_at(&mut window), 0.0);
    let found: Vec<String> = rows_seen(&mut window)
        .into_iter()
        .map(|(said, _)| said)
        .collect();
    let mut expected = vec!["Part 7".to_string(), "Part 17".into(), "Part 27".into()];
    assert_eq!(found[..3], expected[..], "{found:?}");
    assert!(found.contains(&"Part 70".into()) && !found.contains(&"Part 8".into()));

    window.told(Message::Reading(ReadingMsg::OutlineSubmitted));
    assert_eq!(window.top(), 71);
    assert_eq!(lit_name(&window), "Part 7");
    assert_eq!(window.app.proj.outline.query, "7 part");
    expected.truncate(1);
    assert!(row_seen(&mut window, &expected[0]).is_some());

    window.told(search(""));
    assert_eq!(lit_name(&window), "Part 7");
    assert!(row_seen(&mut window, "Part 7").is_some());
    assert!(row_seen(&mut window, "Part 8").is_some());

    window.told(search("nowhere"));
    let said: Vec<String> = rows_seen(&mut window)
        .into_iter()
        .map(|(said, _)| said)
        .collect();
    assert!(said.contains(&"No Matches".into()), "{said:?}");
    window.told(Message::Reading(ReadingMsg::OutlineSubmitted));
    assert_eq!(window.top(), 71, "nowhere to go");

    window.open("other.md");
    assert_eq!(window.app.proj.outline.query, "");
    assert!(row_seen(&mut window, "Things").is_some());
}

/// A place past the file's end, kept of it as it was, is in its last part.
#[test]
fn a_place_past_the_end_is_in_the_last_part() {
    let mut window = beside(Window::reading(&hundred_parts()));
    window.told(Message::Editor(EditorMsg::OutlineJump(5_000)));
    assert_eq!(lit_name(&window), "Part 99");
    window.told(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    assert!(window.viewer().shows_page().is_none());
    assert_eq!(lit_name(&window), "Part 99");
}

/// F6 reaches its search, where Enter goes to the first part found.
#[test]
fn the_keys_reach_the_outlines_search() {
    let text = hundred_parts();
    let mut app = crate::app::tests::scanned_app_with("outline-keys", &[("guide.md", &text)]);
    let _ = app.on_window_resized(WINDOW);
    crate::app::tests::open_synchronously(&mut app, "guide.md", None);
    crate::app::tests::dismiss_overlays(&mut app);
    app.show_left_sidebar = true;
    let _ = app.update(Message::Window(crate::WindowMsg::SidebarTabPicked(
        SidebarTab::Outline,
    )));
    app.code_focused = true;
    let mut driven = Driven::new(&app);
    let task = app.cycle_region(true);
    driven.carry_out(&app, task);
    assert_eq!(app.region, crate::app::keys::Region::Sidebar);
    assert_eq!(driven.focused(&app), Some(crate::ui::outline_search_id()));
    use keyboard::key::Named;
    for letter in "part 42".chars() {
        let key = keyboard::Key::Character(letter.to_string().into());
        driven.key(&mut app, key, keyboard::Modifiers::empty());
    }
    assert_eq!(app.proj.outline.query, "part 42");
    driven.key(
        &mut app,
        keyboard::Key::Named(Named::Enter),
        keyboard::Modifiers::empty(),
    );
    assert_eq!(app.active_viewer().unwrap().target_line, Some(421));
}

/// With ⌘ held a press on a function explains it. A heading is no symbol: it
/// is gone to, and nothing is explained.
#[test]
fn a_heading_pressed_with_the_command_key_is_gone_to() {
    let mut window = beside(Window::reading(&hundred_parts()));
    window.app.modifiers = keyboard::Modifiers::COMMAND;
    window.told(Message::Reading(ReadingMsg::OutlineGo(40)));
    assert_eq!(window.top(), 401);
    assert_eq!(lit_name(&window), "Part 40");
    assert!(!window.app.show_right_panel, "explained beside it");
}

/// A file with nothing to list says so, as no file does; and what stands in
/// its place is one title, under the search.
#[test]
fn an_outline_of_nothing() {
    let files = [
        ("words.md", "Words alone.\n"),
        ("orders.csv", "id,who\n1,Ada\n"),
        ("Makefile", "all:\n\tcargo build\n"),
    ];
    let mut window = Window::of_project("outline-nothing", &files);
    window.app.proj.panes[0] = None;
    let mut window = beside(window);
    let said: Vec<String> = rows_seen(&mut window)
        .into_iter()
        .map(|(said, _)| said)
        .collect();
    assert!(said.contains(&"No File Open".into()), "{said:?}");
    for rel in ["words.md", "orders.csv", "Makefile"] {
        window.open(rel);
        let said: Vec<String> = rows_seen(&mut window)
            .into_iter()
            .map(|(said, _)| said)
            .collect();
        assert!(said.contains(&"No Outline".into()), "{rel}: {said:?}");
    }
}

/// `rel` of the project opened at `line`, a notebook as the server would read
/// it.
fn opened(app: &mut App, rel: &str, line: Option<usize>) {
    if app.active_viewer().is_some_and(|v| v.rel == rel) {
        let rel = rel.to_string();
        let _ = app.update(Message::Editor(EditorMsg::OpenRel { rel, line }));
        return;
    }
    crate::app::tests::open_synchronously(app, rel, line);
    crate::app::tests::dismiss_overlays(app);
    if !rel.ends_with(".ipynb") {
        return;
    }
    use clew_core::notebook::{CellKind, parse};
    let text = app.active_viewer().expect("a file").source.clone();
    let book = parse(&text).expect("a notebook");
    let cell = |c: &clew_core::notebook::Cell| clew_protocol::NotebookCell {
        kind: match c.kind {
            CellKind::Markdown => "markdown",
            CellKind::Code => "code",
            CellKind::Raw => "raw",
        }
        .into(),
        source: c.source.clone(),
        lines: crate::highlight::plain_lines(&c.source),
        proj_line: c.proj_line,
        outputs: Vec::new(),
        execution_count: c.execution_count,
    };
    let symbol = |(name, kind, line, end_line)| crate::outline::Symbol {
        name,
        kind,
        line,
        end_line,
    };
    let _ = app.apply_notebook_content(
        &[app.proj.active],
        line,
        rel.into(),
        book.language.clone(),
        book.cells.iter().map(cell).collect(),
        book.outline().into_iter().map(symbol).collect(),
        book.projection.clone(),
        false,
    );
}

/// Each file of the folder `CLEW_TEST_OUTLINE_ROOT` names (made by hand, one
/// of each kind), with the Outline beside it, light and dark, as `.png`s in
/// the folder `CLEW_TEST_OUTLINE_PICTURES` names. With `CLEW_TEST_OUTLINE_AT`
/// (`docs/guide.md:120,src/cart.rs:20`), those files alone, at those lines;
/// a page as its source with `source` for a line, and any scrolled on by the
/// number after a `+` (`docs/guide.md+900`).
#[test]
#[ignore = "by hand: writes pictures to CLEW_TEST_OUTLINE_PICTURES"]
fn by_hand_outlines_drawn_to_pictures() {
    let (Some(out), Some(root)) = (
        std::env::var_os("CLEW_TEST_OUTLINE_PICTURES").map(PathBuf::from),
        std::env::var_os("CLEW_TEST_OUTLINE_ROOT").map(PathBuf::from),
    ) else {
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    let number = |name: &str, or: f32| {
        let said = std::env::var(name).ok();
        said.and_then(|said| said.parse().ok()).unwrap_or(or)
    };
    let mut window = Window::reading("");
    window.size = Size::new(
        number("CLEW_TEST_OUTLINE_WIDTH", 1180.0),
        number("CLEW_TEST_OUTLINE_HEIGHT", 640.0),
    );
    window.open_project(root.canonicalize().unwrap());
    assert!(
        window.app.llm_config().is_none(),
        "a model key is configured"
    );
    let _ = window.app.on_window_resized(window.size);
    window.app.show_right_panel = true;
    window.app.sidebar_width = number("CLEW_TEST_OUTLINE_SIDEBAR", window.app.sidebar_width);
    let mut window = beside(window);
    let asked = std::env::var("CLEW_TEST_OUTLINE_AT").ok();
    let files: Vec<String> = match &asked {
        Some(asked) => asked.split(',').map(str::to_string).collect(),
        None => {
            let files = &window.app.proj.project.as_ref().unwrap().files;
            files.iter().map(|f| f.rel.clone()).collect()
        }
    };
    for asked in files {
        let (at, scrolled) = asked.split_once('+').unwrap_or((&asked, "0"));
        let (rel, line) = at.rsplit_once(':').unwrap_or((at, ""));
        opened(&mut window.app, rel, None);
        // (Where an open scrolls the widgets to was let go.)
        window.app.active_viewer_mut().unwrap().page_to(None);
        let at = iced::widget::operation::AbsoluteOffset { x: 0.0, y: 0.0 };
        let put = iced::widget::operation::scroll_to(crate::ui::code_scroll_id(0), at);
        window.turn(put, &[], mouse::Cursor::Unavailable);
        window.app.proj.outline = Default::default();
        if line == "source" {
            window.told(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
        }
        if let Ok(line) = line.parse() {
            window.told(Message::Editor(EditorMsg::OutlineJump(line)));
        }
        if let Ok(query) = std::env::var("CLEW_TEST_OUTLINE_QUERY") {
            window.told(Message::Reading(ReadingMsg::OutlineSearch(query)));
        }
        let scrolled = WHEEL(scrolled.parse().unwrap());
        window.turn(iced::Task::none(), &[scrolled], OVER_PAGE);
        let outline = window.app.outline().expect("a file");
        let count = outline.parts.len();
        println!("{asked}: {count} parts, at {:?}", lit(&window));
        for part in outline.parts.iter() {
            println!("  {}{part:?}", "  ".repeat(part.depth));
        }
        for light in [true, false] {
            crate::theme::set_light(light);
            window.told(Message::Noop);
            let tone = if light { "light" } else { "dark" };
            let name = format!("{}-{tone}", asked.replace(['/', '.', ':', '+'], "_"));
            window.draw_to(&out.join(name));
        }
    }
}
