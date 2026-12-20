//! A document's source and its PDF side by side in the window: the control
//! over them, a press on a page and the menu there, what is marked of it, the
//! keys that scroll a PDF, and its page kept as its half changes its width.

use super::pages::Window;
use super::*;
use crate::app::documents::sync::{OnPage, Synced};
use crate::app::tests::pdfsync::{FILES, PAGES, begins, of};
use crate::editor::media::{Body, Pdf};
use crate::{EditorMsg, SyncMsg};

/// What is read and looked up off the window's thread.
fn is_awaited(message: &Message) -> bool {
    matches!(
        message,
        Message::Editor(
            EditorMsg::FileLoaded { .. }
                | EditorMsg::PageMade { .. }
                | EditorMsg::PdfOpened { .. }
                | EditorMsg::PdfPageDrawn { .. }
                | EditorMsg::LookedUp { .. }
        )
    )
}

/// The paper in a window, its source open and its PDF made.
fn paper(tag: &str) -> Window {
    let mut window = Window::of_project(tag, FILES);
    window.awaited = Some(is_awaited);
    let root = window.app.proj.project.as_ref().unwrap().root.clone();
    std::fs::write(root.join("main.pdf"), crate::editor::pdf::written(&PAGES)).unwrap();
    open(&mut window, "main.tex");
    window
}

fn open(window: &mut Window, rel: &str) {
    let (rel, line) = (rel.to_string(), None);
    window.told(Message::Editor(EditorMsg::OpenRel { rel, line }));
    crate::app::tests::dismiss_overlays(&mut window.app);
    window.told(Message::Noop);
}

/// One file opened after another of its kind in the same pane knows the room
/// it has: the view told it only as that changed, which for the second it had
/// not. A line of the second was gone to, and its tree stayed at its top; its
/// PDF was left blank.
#[test]
fn a_file_opened_after_another_of_its_kind_knows_its_room() {
    let keys = |of: &str| {
        let rows: Vec<String> = (0..300).map(|i| format!("  \"{of}{i}\": {i}")).collect();
        format!("{{\n{}\n}}\n", rows.join(",\n"))
    };
    let (one, two) = (keys("one"), keys("two"));
    let files = [("one.json", one.as_str()), ("two.json", two.as_str())];
    let mut window = Window::of_project("window-one-after-another", &files);
    window.awaited = Some(is_awaited);
    for rel in ["one.json", "two.json", "one.json"] {
        let (rel, line) = (rel.to_string(), Some(200));
        window.told(Message::Editor(EditorMsg::OpenRel { rel, line }));
        crate::app::tests::dismiss_overlays(&mut window.app);
        window.told(Message::Noop);
        let v = window.viewer();
        let line_height = window.app.line_height();
        let data = v.shows_data().expect("a tree");
        let room = data.room.unwrap_or_else(|| panic!("{}: no room", v.rel));
        // (The file's line 200 is its 199th key, below the line of its `{`.)
        let at = 198.0 * line_height - v.scroll_y;
        assert!(at > 0.0 && at < room.height, "{}: {at} of {room:?}", v.rel);
    }

    let root = window.app.proj.project.as_ref().unwrap().root.clone();
    for rel in ["one.pdf", "two.pdf", "one.pdf"] {
        std::fs::write(root.join(rel), crate::editor::pdf::written(&PAGES)).unwrap();
        open(&mut window, rel);
        let media = window.viewer().media.as_ref().expect("a PDF");
        assert!(media.room.is_some(), "{rel}: no room");
        assert!(!pdf_in(&window, 0).drawn.is_empty(), "{rel}: blank");
    }
}

/// The header's control that keeps the two together: left of the file's tools.
fn control(window: &Window) -> Point {
    let first = crate::ui::file_tool_rect(&window.app, 0).expect("the header's tools");
    Point::new(first.x - 2.0 - first.width / 2.0, first.center().y)
}

fn click(window: &mut Window, at: Point, button: mouse::Button) {
    let events = [
        Event::Mouse(mouse::Event::CursorMoved { position: at }),
        Event::Mouse(mouse::Event::ButtonPressed(button)),
        Event::Mouse(mouse::Event::ButtonReleased(button)),
    ];
    window.turn(iced::Task::none(), &events, mouse::Cursor::Available(at));
}

fn pdf_in(window: &Window, pane: usize) -> &Pdf {
    let v = window.app.proj.panes[pane].as_ref().expect("a file");
    match &v.media.as_ref().expect("a PDF").body {
        Body::Pdf(pdf) => pdf,
        other => panic!("{other:?}"),
    }
}

/// How far down the PDF in `pane` the window has it: what its pane keeps of
/// it has to be that.
fn scrolled(window: &mut Window, pane: usize) -> f32 {
    let mut probe = ScrollProbe {
        target: crate::ui::code_scroll_id(pane),
        found: None,
    };
    window.ask(&mut probe);
    let y = probe.found.expect("the PDF's view").y;
    let kept = window.app.proj.panes[pane].as_ref().unwrap().scroll_y;
    assert!((y - kept).abs() < 1.0, "at {y}, and taken to be at {kept}");
    y
}

/// Where in the window a place of a page of the PDF in `pane` is drawn.
fn drawn_at(window: &mut Window, pane: usize, at: OnPage) -> Point {
    let mut probe = BoundsProbe {
        target: crate::ui::code_scroll_id(pane),
        found: None,
    };
    window.ask(&mut probe);
    let view = probe.found.expect("the PDF's view");
    let scroll = scrolled(window, pane);
    let pdf = pdf_in(window, pane);
    let page = pdf.page_size(at.page, pdf.zoom(view.width));
    Point::new(
        view.x + (view.width - page.width) / 2.0 + at.x * page.width,
        view.y - scroll + pdf.y_of(view.width, (at.page, at.y)),
    )
}

fn caret(window: &Window, pane: usize) -> (usize, usize) {
    let v = window.app.proj.panes[pane].as_ref().unwrap();
    v.caret.expect("a caret")
}

/// The control stands left of the header's other tools. Pressed over the
/// source alone, it brings the PDF up beside it, and is lit; a click in the
/// code then scrolls the PDF to what is printed of it, and one on a page puts
/// the caret where that is written. Pressed again, neither follows.
#[test]
fn the_control_keeps_the_source_and_its_pdf_together() {
    let mut window = paper("window-pdfsync");
    assert_eq!(window.app.synced(), Some(Synced::Off));
    let at = control(&window);
    crate::ui::tip::warm_now();
    let mut sim = sim_of(&window.app);
    sim.point_at(at);
    let _ = sim.simulate([Event::Mouse(mouse::Event::CursorMoved { position: at })]);
    assert!(shows(&mut sim, "Sync Code and PDF"));
    drop(sim);

    click(&mut window, at, mouse::Button::Left);
    assert!(window.app.proj.split);
    assert_eq!(window.app.synced(), Some(Synced::On));
    assert_eq!(scrolled(&mut window, 1), 0.0);

    // Down to the last page, and the view is there.
    let (line, col) = of("main.tex", "Nothing");
    let pane = 0;
    window.told(Message::Editor(EditorMsg::SelectStart { pane, line, col }));
    window.told(Message::Editor(EditorMsg::SelectEnd));
    let down = scrolled(&mut window, 1);
    assert!(down > 800.0, "{down}");
    assert_eq!(pdf_in(&window, 1).mark.map(|mark| mark.page), Some(2));

    // On its heading: in view, as it stays.
    let heading = drawn_at(&mut window, 1, begins(2, 0));
    click(&mut window, heading, mouse::Button::Left);
    assert_eq!(caret(&window, 0).0, of("main.tex", "Notes").0);
    assert_eq!(scrolled(&mut window, 1), down);
    assert_eq!(window.app.proj.active, 1, "the PDF is read on");
    let beside = OnPage {
        x: 0.02,
        ..begins(2, 1)
    };
    let beside = drawn_at(&mut window, 1, beside);
    click(&mut window, beside, mouse::Button::Left);
    assert_eq!(caret(&window, 0).0, of("main.tex", "Notes").0);

    let at = control(&window);
    click(&mut window, at, mouse::Button::Left);
    assert_eq!(window.app.synced(), Some(Synced::Off));
    assert_eq!(pdf_in(&window, 1).mark, None);
    let text = drawn_at(&mut window, 1, begins(2, 1));
    click(&mut window, text, mouse::Button::Left);
    assert_eq!(caret(&window, 0).0, of("main.tex", "Notes").0);
}

/// A right press on a page opens its menu at the pointer, however far the PDF
/// is scrolled, and Go to Source there leads to where the place is written.
/// The code's menu has the way back.
#[test]
fn a_pages_menu_goes_to_where_it_is_written() {
    let mut window = paper("window-pdfsync-menu");
    window.app.sync_pdf = false;
    let at = control(&window);
    click(&mut window, at, mouse::Button::Left);
    let at = control(&window);
    click(&mut window, at, mouse::Button::Left);
    assert_eq!(window.app.synced(), Some(Synced::Off));
    let scroll = window.app.scroll_pdf(1, 700.0);
    window.turn(scroll, &[], mouse::Cursor::Unavailable);
    assert_eq!(scrolled(&mut window, 1), 700.0);

    let text = drawn_at(&mut window, 1, begins(1, 2));
    click(&mut window, text, mouse::Button::Right);
    let menu = window.app.proj.sync.menu.expect("the page's menu");
    assert!(
        (Point::new(menu.x, menu.y) - text).x.abs() < 1.0,
        "{menu:?}"
    );
    assert!(
        (Point::new(menu.x, menu.y) - text).y.abs() < 1.0,
        "{menu:?}"
    );
    let mut sim = sim_of(&window.app);
    for row in ["Open in Default App", crate::ui::sheet::reveal_label()] {
        assert!(shows(&mut sim, row), "{row}");
    }
    sim.click("Go to Source").expect("its first row");
    let sent = sent_by(sim);
    assert!(
        matches!(
            &sent[..],
            [Message::Editor(EditorMsg::Sync(SyncMsg::GoToSource))]
        ),
        "{sent:?}"
    );
    window.told(sent.into_iter().next().unwrap());
    let v = window.app.active_viewer().unwrap();
    assert_eq!((window.app.proj.active, v.rel.as_str()), (0, "proofs.tex"));
    assert_eq!(caret(&window, 0), of("proofs.tex", "The interval"));
    assert!(window.app.proj.sync.menu.is_none());

    // And in the code: the caret is put where the press was.
    let (line, col) = of("proofs.tex", "compact");
    window.told(Message::Hover(HoverMsg::ContextMenuOpened {
        pane: 0,
        line,
        col,
        x: 300.0,
        y: 300.0,
    }));
    let mut sim = sim_of(&window.app);
    sim.click("Go to PDF").expect("a row of the code's menu");
    let sent = sent_by(sim);
    window.told(sent.into_iter().next().unwrap());
    let mark = pdf_in(&window, 1).mark.expect("what was gone to");
    assert_eq!(mark.page, 1);
    let line = begins(1, 1).y;
    assert!(mark.line.top < line && line < mark.line.bottom);
}

/// The keys scroll a PDF that has been pressed, a line, a view, to its end
/// and back, and to the page of a number. Those that go along words, or act
/// on them, leave it where it is.
#[test]
fn the_keys_scroll_a_pdf() {
    use iced::keyboard::key::Named;
    let mut window = paper("window-pdfsync-keys");
    open(&mut window, "main.pdf");
    window.app.code_focused = false;
    let page = drawn_at(&mut window, 0, begins(0, 3));
    click(&mut window, page, mouse::Button::Left);
    assert!(window.app.code_focused);
    let key = |window: &mut Window, key: keyboard::Key, modifiers: keyboard::Modifiers| {
        let pressed = window.app.handle_key(key, modifiers);
        window.turn(pressed, &[], mouse::Cursor::Unavailable);
        scrolled(window, 0)
    };
    let none = keyboard::Modifiers::empty();
    let mut press = |named: Named| key(&mut window, keyboard::Key::Named(named), none);
    let line = press(Named::ArrowDown);
    assert!(line > 5.0 && line < 60.0, "{line}");
    let view = press(Named::PageDown);
    assert!(view > 400.0, "{view}");
    assert_eq!(press(Named::ArrowRight), view);
    assert_eq!(press(Named::ArrowLeft), view);
    assert_eq!(press(Named::PageUp), line);
    assert_eq!(press(Named::Space), view);
    let end = press(Named::End);
    assert!(end > 1200.0, "{end}");
    assert_eq!(press(Named::Home), 0.0);
    let mut letter = |letter: &str| {
        let letter = keyboard::Key::Character(letter.into());
        key(&mut window, letter, none)
    };
    assert_eq!(letter("j"), line);
    for none in "h l w b e 0 ^ $ % * # v V Y y y z z z t z a z R s K g d".split(' ') {
        assert_eq!(letter(none), line, "{none}");
    }
    assert_eq!(letter("k"), 0.0);
    assert_eq!(letter("G"), end);
    letter("g");
    assert_eq!(letter("g"), 0.0);
    letter("2");
    let second = letter("G");
    assert!(second > 700.0 && second < end, "{second}");
    letter("9");
    let last = letter("G");
    assert!(last > second + 700.0 && last < end, "{last}");
    letter("5");
    letter("0");
    assert_eq!(letter("%"), second);
    letter("1");
    letter("g");
    assert_eq!(letter("g"), 0.0);
    let shift = keyboard::Modifiers::SHIFT;
    let mut space = |modifiers| {
        let space = keyboard::Key::Named(Named::Space);
        key(&mut window, space, modifiers)
    };
    let down = space(none);
    assert_eq!(down, view - line);
    assert_eq!(space(none), end.min(2.0 * down));
    assert_eq!(space(shift), end.min(2.0 * down) - down);
}

/// Made narrower, and wide again, a PDF's pane shows what it did: its pages
/// are as wide as it has room for, and as many points down them was another
/// page.
#[test]
fn a_pdf_stays_at_its_page_as_its_pane_changes_its_width() {
    let mut window = paper("window-pdfsync-width");
    let at = control(&window);
    click(&mut window, at, mouse::Button::Left);
    let scroll = window.app.scroll_pdf(1, 900.0);
    window.turn(scroll, &[], mouse::Cursor::Unavailable);
    let place = |window: &mut Window| {
        let y = scrolled(window, 1);
        let media = window.app.proj.panes[1].as_ref().unwrap().media.as_ref();
        let width = media.unwrap().room.unwrap().width;
        (width, pdf_in(window, 1).place_at(width, y))
    };
    let (wide, read) = place(&mut window);
    let narrower = Size::new(900.0, WINDOW.height);
    for size in [narrower, WINDOW] {
        window.size = size;
        let resized = window.app.on_window_resized(size);
        window.turn(resized, &[], mouse::Cursor::Unavailable);
        let (width, now) = place(&mut window);
        assert_eq!(width < wide - 100.0, size == narrower, "{width} of {wide}");
        assert_eq!(now.0, read.0);
        assert!((now.1 - read.1).abs() < 0.01, "{now:?} for {read:?}");
    }
}

/// A real document beside its PDF, each state of the two drawn to be looked
/// at, in both themes: `SYNC_DIR` is its folder, `SYNC_FILE` a file of it,
/// `SYNC_WORDS` what the caret is put at there, `SYNC_PRESSED` where to press
/// the page that is then in view (`0.4,0.6`: across it and down it),
/// `SYNC_SIZE` the window's (`1440x900`), and `SYNC_SHOTS` where the pictures
/// go. Of one with no PDF there is the first alone.
#[test]
#[ignore = "reads the folder SYNC_DIR names"]
fn a_real_document_beside_its_pdf() {
    let of_env = |name: &str| std::env::var(name).ok();
    let root = PathBuf::from(of_env("SYNC_DIR").expect("SYNC_DIR"));
    let (file, words) = (of_env("SYNC_FILE").unwrap(), of_env("SYNC_WORDS").unwrap());
    let shots = PathBuf::from(of_env("SYNC_SHOTS").expect("SYNC_SHOTS"));
    std::fs::create_dir_all(&shots).unwrap();
    let shot = |window: &Window, name: &str, cursor: mouse::Cursor| {
        for (light, theme) in [(true, "light"), (false, "dark")] {
            crate::theme::set_light(light);
            let name = format!("{name}_{theme}");
            frame_pointed(&window.app, &shots, &name, window.size, cursor);
        }
        crate::theme::set_light(false);
    };
    let away = mouse::Cursor::Unavailable;
    let mut window = Window::reading("");
    window.open_project(root.canonicalize().unwrap());
    window.awaited = Some(is_awaited);
    let size = of_env("SYNC_SIZE").unwrap_or("1440x900".into());
    let (w, h) = size.split_once('x').expect("wide x high");
    window.size = Size::new(w.parse().unwrap(), h.parse().unwrap());
    let resized = window.app.on_window_resized(window.size);
    window.turn(resized, &[], away);
    open(&mut window, &file);
    if window.app.active_viewer().unwrap().shows_page().is_some() {
        window.told(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    }
    super::super::tip::warm_now();
    if window.app.synced() == Some(Synced::NoPdf) {
        let at = mouse::Cursor::Available(control(&window));
        return shot(&window, "1_alone", at);
    }
    shot(&window, "1_alone", away);

    let at = control(&window);
    let begun = std::time::Instant::now();
    click(&mut window, at, mouse::Button::Left);
    println!(
        "turned on in {:?}: {:?}",
        begun.elapsed(),
        window.app.synced()
    );
    let text = window.app.proj.panes[0].as_ref().unwrap().source.clone();
    let found = text.find(&words).expect("the words");
    let line = text[..found].matches('\n').count();
    let col = text[..found].rsplit('\n').next().unwrap().chars().count();
    let begun = std::time::Instant::now();
    let pane = 0;
    window.told(Message::Editor(EditorMsg::SelectStart { pane, line, col }));
    window.told(Message::Editor(EditorMsg::SelectEnd));
    let mark = pdf_in(&window, 1).mark;
    println!("looked up in {:?}: {mark:?}", begun.elapsed());
    shot(&window, "2_followed", away);
    super::super::tip::warm_now();
    let at = control(&window);
    shot(&window, "3_named", mouse::Cursor::Available(at));

    let pressed = of_env("SYNC_PRESSED").zip(mark).map(|(pressed, mark)| {
        let (x, y) = pressed.split_once(',').expect("across,down");
        OnPage {
            page: mark.page,
            x: x.parse().unwrap(),
            y: y.parse().unwrap(),
        }
    });
    if let Some(on) = pressed {
        let on = drawn_at(&mut window, 1, on);
        let begun = std::time::Instant::now();
        click(&mut window, on, mouse::Button::Left);
        let v = window.app.proj.panes[0].as_ref().unwrap();
        let (line, col) = v.caret.unwrap();
        let there: String = v.source_line(line).unwrap().chars().skip(col).collect();
        let took = begun.elapsed();
        println!("pressed, in {took:?}: {}:{}:{col} {there}", v.rel, line + 1);
        shot(&window, "4_pressed", away);
        click(&mut window, on, mouse::Button::Right);
        shot(&window, "5_page_menu", away);
        window.told(Message::Editor(EditorMsg::Sync(SyncMsg::MenuClosed)));
    }
    // (Told in the code's own space, as its view tells it.)
    let down = window.app.proj.panes[pane].as_ref().unwrap().scroll_y;
    let (x, y) = (260.0, 300.0 + down);
    window.told(Message::Hover(HoverMsg::ContextMenuOpened {
        pane,
        line,
        col,
        x,
        y,
    }));
    shot(&window, "6_code_menu", away);
    window.told(Message::Hover(HoverMsg::ContextMenuClosed));
    let at = control(&window);
    click(&mut window, at, mouse::Button::Left);
    println!("{:?}", window.app.synced());
    shot(&window, "7_off", away);

    // Read as its page, and pressed in the PDF; and the PDF alone.
    let at = control(&window);
    click(&mut window, at, mouse::Button::Left);
    open(&mut window, &file);
    window.told(Message::Editor(EditorMsg::ToggleMarkdownSource(0)));
    window.app.settle_formulas();
    window.told(Message::Noop);
    if let Some(on) = pressed {
        let on = drawn_at(&mut window, 1, on);
        click(&mut window, on, mouse::Button::Left);
        shot(&window, "8_page", away);
    }
    let pdf = window.app.proj.panes[1].as_ref().unwrap().rel.clone();
    window.told(Message::Editor(EditorMsg::ToggleSplit));
    open(&mut window, &pdf);
    let at = control(&window);
    shot(&window, "9_pdf_alone", mouse::Cursor::Available(at));
}

/// What is marked of a page is drawn over it: its line washed, the word the
/// more so, in either theme.
#[test]
fn what_is_marked_is_drawn_over_the_page() {
    let mut window = paper("window-pdfsync-mark");
    let (line, col) = of("main.tex", "slowly");
    let pane = 0;
    window.told(Message::Editor(EditorMsg::SelectStart { pane, line, col }));
    window.told(Message::Editor(EditorMsg::SelectEnd));
    let at = control(&window);
    click(&mut window, at, mouse::Button::Left);
    let mark = pdf_in(&window, 1).mark.expect("a mark");
    assert_eq!(mark.page, 0);
    let on = |place: clew_core::printed::Place, x: f32, y: f32| OnPage {
        page: 0,
        x: place.left + x * (place.right - place.left),
        y: place.top + y * (place.bottom - place.top),
    };
    // The room over the letters of the word, and of the line's first; and the
    // paper under them.
    let places = [
        on(mark.word, 0.5, -0.03),
        on(mark.line, 0.02, -0.03),
        on(mark.line, 0.5, 3.0),
    ];
    let places = places.map(|at| drawn_at(&mut window, 1, at));
    let shots = crate::app::tests::test_dir("window-pdfsync-mark-shots");
    std::fs::create_dir_all(&shots).unwrap();
    for (light, name) in [(true, "light"), (false, "dark")] {
        crate::theme::set_light(light);
        frame_at_2x(&window.app, &shots, name, WINDOW);
        let drawn = image::open(shots.join(format!("{name}.png"))).unwrap();
        let drawn = drawn.to_rgb8();
        let blue_over_red = places.map(|at| {
            let pixel = drawn.get_pixel((2.0 * at.x) as u32, (2.0 * at.y) as u32);
            i32::from(pixel[2]) - i32::from(pixel[0])
        });
        let [word, line, paper] = blue_over_red;
        assert_eq!(paper, 0, "{name}");
        assert!(line > 8 && word > line + 15, "{name}: {blue_over_red:?}");
    }
    crate::theme::set_light(false);
}
