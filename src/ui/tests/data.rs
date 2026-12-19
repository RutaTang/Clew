//! Tables and trees in the window (`ui::datatable`, `ui::datatree`): what
//! the pointer does to them, what stays where it was as they are scrolled,
//! switched and written again — and, by hand, pictures of every state.

use super::*;
use crate::app::data::{DataMsg, MenuOf};
use crate::editor::data::{Data, Form, head_h};

/// A window reading `text` as `rel`, as it is run.
fn reading(tag: &str, rel: &str, text: &str) -> (App, Driven) {
    let mut app = crate::app::tests::scanned_app_with(tag, &[(rel, text)]);
    let _ = app.on_window_resized(WINDOW);
    crate::app::tests::open_synchronously(&mut app, rel, None);
    while crate::ui::escape_message(&app).is_some() {
        let _ = app.update(Message::Editor(EditorMsg::KeyPressed(
            keyboard::Key::Named(keyboard::key::Named::Escape),
            keyboard::Modifiers::default(),
        )));
    }
    let mut driven = Driven::new(&app);
    let _ = driven.send(&mut app, &[]);
    let _ = driven.send(&mut app, &[]);
    (app, driven)
}

/// Rows of `id,who,total` and a note longer than a column is wide.
fn orders(rows: usize) -> String {
    let mut text = String::from("id,who,total,note\n");
    for i in 1..=rows {
        let who = ["Ada", "Grace", "Alan"][i % 3];
        text.push_str(&format!("{i},{who},{}.50,{}\n", i * 10, "word ".repeat(20)));
    }
    text
}

fn data(app: &App) -> &Data {
    app.proj.panes[0]
        .as_ref()
        .and_then(|v| v.data.as_ref())
        .expect("a data file")
}

/// Where the pane's view of its file stands.
fn pane_bounds(app: &App, driven: &mut Driven) -> Rectangle {
    let mut ui = UserInterface::build(
        crate::ui::view(app),
        driven.size,
        driven.cache.take().unwrap_or_default(),
        &mut driven.renderer,
    );
    let mut probe = BoundsProbe {
        target: crate::ui::code_scroll_id(0),
        found: None,
    };
    ui.operate(&driven.renderer, &mut probe);
    driven.cache = Some(ui.into_cache());
    probe.found.expect("the pane's view")
}

/// The middle of a cell in the window: its row counted from the first in
/// view.
fn cell_at(app: &App, driven: &mut Driven, row: usize, column: usize) -> Point {
    let pane = pane_bounds(app, driven);
    let char_w = app.data_char_w();
    let sheet = data(app).table().expect("a table");
    let edges = sheet.edges(char_w);
    let row_h = app.line_height();
    Point::new(
        pane.x + sheet.numbers_w(char_w) + (edges[column] + edges[column + 1]) / 2.0,
        pane.y + head_h(row_h) + (row as f32 + 0.5) * row_h,
    )
}

const LEFT: mouse::Button = mouse::Button::Left;

fn point(driven: &mut Driven, app: &mut App, at: Point, event: mouse::Event) {
    let _ = driven.send_at(
        app,
        &[Event::Mouse(event)],
        mouse::Cursor::Available(at),
        std::time::Instant::now(),
    );
}

fn click_on(driven: &mut Driven, app: &mut App, at: Point) {
    point(driven, app, at, mouse::Event::ButtonPressed(LEFT));
    point(driven, app, at, mouse::Event::ButtonReleased(LEFT));
}

/// Pressed at the first of `through`, let go at the last.
fn drag(driven: &mut Driven, app: &mut App, through: &[Point]) {
    point(driven, app, through[0], mouse::Event::ButtonPressed(LEFT));
    for &position in &through[1..] {
        point(
            driven,
            app,
            position,
            mouse::Event::CursorMoved { position },
        );
    }
    let last = *through.last().unwrap();
    point(driven, app, last, mouse::Event::ButtonReleased(LEFT));
}

fn area(app: &App) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    Some(data(app).table()?.pick?.area())
}

/// A press picks a cell, a drag the cells it passes over, the row numbers
/// rows, the corner all of them; a column's name puts the rows in its
/// order, and its edge makes it as wide as it is dragged to.
#[test]
fn a_table_is_picked_sorted_and_widened_with_the_pointer() {
    let (mut app, mut driven) = reading("data-pointer", "orders.csv", &orders(60));
    let at = |driven: &mut Driven, app: &App, row, column| cell_at(app, driven, row, column);

    let (first, last) = (at(&mut driven, &app, 1, 0), at(&mut driven, &app, 4, 2));
    click_on(&mut driven, &mut app, first);
    assert_eq!(area(&app), Some((1..2, 0..1)));
    let between = at(&mut driven, &app, 2, 1);
    drag(&mut driven, &mut app, &[first, between, last]);
    assert_eq!(area(&app), Some((1..5, 0..3)));
    point(
        &mut driven,
        &mut app,
        first,
        mouse::Event::CursorMoved { position: first },
    );
    assert_eq!(area(&app), Some((1..5, 0..3)), "let go of, it went on");

    let pane = pane_bounds(&app, &mut driven);
    let number = Point::new(pane.x + 6.0, last.y);
    click_on(&mut driven, &mut app, number);
    assert_eq!(area(&app), Some((4..5, 0..4)));
    click_on(
        &mut driven,
        &mut app,
        Point::new(pane.x + 6.0, pane.y + 6.0),
    );
    assert_eq!(area(&app), Some((0..60, 0..4)));

    let name = Point::new(last.x, pane.y + 8.0);
    click_on(&mut driven, &mut app, name);
    click_on(&mut driven, &mut app, name);
    assert_eq!(data(&app).table().unwrap().cell(0, 0).text, "60");
    click_on(&mut driven, &mut app, name);
    assert_eq!(data(&app).table().unwrap().cell(0, 0).text, "1");

    let char_w = app.data_char_w();
    let wide = |app: &App| data(app).table().unwrap().column_w(1, char_w);
    let sheet = data(&app).table().unwrap();
    let edge = pane.x + sheet.numbers_w(char_w) + sheet.edges(char_w)[2];
    let before = wide(&app);
    drag(
        &mut driven,
        &mut app,
        &[
            Point::new(edge, pane.y + 8.0),
            Point::new(edge + 30.0, pane.y + 8.0),
        ],
    );
    assert!(
        (wide(&app) - before - 30.0).abs() < char_w,
        "{before} to {}",
        wide(&app)
    );
    // Twice: as wide as what is in it.
    let edge = Point::new(edge + wide(&app) - before, pane.y + 8.0);
    click_on(&mut driven, &mut app, edge);
    click_on(&mut driven, &mut app, edge);
    assert!(
        (wide(&app) - before).abs() < 1.0,
        "{before} to {}",
        wide(&app)
    );
}

/// The names and the row numbers stay where they are as the rows go by
/// under them, and a press then is on the row seen there; a drag held past
/// the foot brings more rows to it.
#[test]
fn a_scrolled_table_is_pressed_where_it_is_seen() {
    let (mut app, mut driven) = reading("data-scrolled", "orders.csv", &orders(400));
    let at = cell_at(&app, &mut driven, 2, 1);
    let row_h = app.line_height();
    point(
        &mut driven,
        &mut app,
        at,
        mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Pixels {
                x: 0.0,
                y: -50.0 * row_h,
            },
        },
    );
    assert_eq!(app.proj.panes[0].as_ref().unwrap().scroll_y, 50.0 * row_h);
    click_on(&mut driven, &mut app, at);
    assert_eq!(area(&app), Some((52..53, 1..2)));

    let pane = pane_bounds(&app, &mut driven);
    let below = Point::new(at.x, pane.y + pane.height + 30.0);
    point(&mut driven, &mut app, at, mouse::Event::ButtonPressed(LEFT));
    point(
        &mut driven,
        &mut app,
        below,
        mouse::Event::CursorMoved { position: below },
    );
    let mut now = std::time::Instant::now();
    for _ in 0..40 {
        now += std::time::Duration::from_millis(40);
        let _ = driven.send_at(&mut app, &[], mouse::Cursor::Available(below), now);
    }
    let v = app.proj.panes[0].as_ref().unwrap();
    assert!(v.scroll_y > 55.0 * row_h, "it stayed at {}", v.scroll_y);
    let (rows, _) = area(&app).unwrap();
    assert_eq!(rows.start, 52);
    let seen = ((v.scroll_y + pane.height - head_h(row_h)) / row_h) as usize;
    assert!(
        rows.end >= seen && rows.end <= seen + 1,
        "{rows:?} of {seen}"
    );
    point(
        &mut driven,
        &mut app,
        below,
        mouse::Event::ButtonReleased(LEFT),
    );
}

/// A right-click opens its menu where it was, of what it was on.
#[test]
fn a_right_click_is_of_the_cell_under_it() {
    // With the frame Clew draws round its window on Linux and Windows, and
    // without.
    for frame in [0.0, 1.0] {
        let (mut app, mut driven) = reading("data-menu", "orders.csv", &orders(60));
        app.window_frame = frame;
        let _ = driven.send(&mut app, &[]);
        let at = cell_at(&app, &mut driven, 3, 1);
        let right = mouse::Event::ButtonPressed(mouse::Button::Right);
        point(&mut driven, &mut app, at, right);
        let menu = app.proj.data_menu.expect("its menu");
        assert_eq!(menu.of, MenuOf::Cell((3, 1)));
        assert!(
            (menu.x + frame - at.x).abs() < 0.5 && (menu.y + frame - at.y).abs() < 0.5,
            "{menu:?} for a press at {at:?} in a frame of {frame}"
        );
        assert_eq!(area(&app), Some((3..4, 1..2)));
        let mut sim = sim_of(&app);
        for said in ["Copy", "Select Row", "Select Column", "Select All"] {
            assert!(sim.find(said).is_ok(), "{said}");
        }
        drop(sim);
        let _ = driven.key(
            &mut app,
            keyboard::Key::Named(keyboard::key::Named::Escape),
            keyboard::Modifiers::default(),
        );
        assert!(app.proj.data_menu.is_none(), "Esc left it open");
    }
}

/// A file switched to its text and back is where it was left, and one
/// written again on disk stays at the row being read, its pick with it.
#[test]
fn a_table_keeps_its_place() {
    let (mut app, mut driven) = reading("data-place", "orders.csv", &orders(400));
    let scroll = |app: &App| app.proj.panes[0].as_ref().unwrap().scroll_y;
    let show = |form| Message::Editor(EditorMsg::Data(0, DataMsg::Show(form)));
    let far = Message::Editor(EditorMsg::OpenRel {
        rel: "orders.csv".into(),
        line: Some(300),
    });
    driven.deliver(&mut app, far);
    let _ = driven.send(&mut app, &[]);
    let there = scroll(&app);
    assert!(there > 200.0 * app.line_height());
    let offset = |driven: &mut Driven, app: &App| {
        driven
            .scrolled(app, crate::ui::code_scroll_id(0))
            .unwrap()
            .y
    };
    assert_eq!(offset(&mut driven, &app), there);

    driven.deliver(&mut app, show(Form::Source));
    let _ = driven.send(&mut app, &[]);
    assert_eq!(app.proj.panes[0].as_ref().unwrap().caret, Some((299, 0)));
    let text = offset(&mut driven, &app);
    assert!(text > 200.0 * app.line_height(), "its text is at {text}");
    driven.deliver(&mut app, show(Form::Table));
    let _ = driven.send(&mut app, &[]);
    assert_eq!(offset(&mut driven, &app), there);

    let picked = area(&app);
    assert!(picked.is_some());
    let more = orders(420);
    let lines = crate::highlight::plain_lines(&more);
    let _ = app.apply_file_refresh(
        "orders.csv".into(),
        more,
        lines,
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    let _ = driven.send(&mut app, &[]);
    assert_eq!(data(&app).table().unwrap().rows(), 420);
    assert_eq!((offset(&mut driven, &app), area(&app)), (there, picked));
}

/// A tree's rows open and close by a press anywhere on them, drawn over
/// themselves as they come and go.
#[test]
fn a_tree_opens_and_closes_by_a_press() {
    let text = "{\"a\": {\"b\": {\"c\": 1}}, \"d\": [1, 2, 3], \"e\": \"last\"}\n";
    let (mut app, mut driven) = reading("data-tree", "a.json", text);
    let row_h = app.line_height();
    let rows = |app: &App| data(app).tree().expect("a tree").rows.len();
    assert_eq!(rows(&app), 8);
    let pane = pane_bounds(&app, &mut driven);
    let row = |nth: usize| {
        Point::new(
            pane.x + pane.width - 40.0,
            pane.y + crate::editor::data::TREE_TOP + (nth as f32 + 0.5) * row_h,
        )
    };
    click_on(&mut driven, &mut app, row(0));
    assert_eq!(rows(&app), 6);
    click_on(&mut driven, &mut app, row(1));
    assert_eq!(rows(&app), 3);
    click_on(&mut driven, &mut app, row(0));
    click_on(&mut driven, &mut app, row(1));
    assert_eq!(rows(&app), 4);
    // Off its last row: nothing is picked or closed.
    click_on(&mut driven, &mut app, row(12));
    assert_eq!(rows(&app), 4);
    driven.deliver(
        &mut app,
        Message::Editor(EditorMsg::Data(0, DataMsg::OpenAll(true))),
    );
    assert_eq!(rows(&app), 8);
    let _ = driven.send(&mut app, &[]);
}

/// The header's switch holds the ways a file can be shown, the one it has
/// no use for faded; a workbook's sheets are along its foot.
#[test]
fn the_switch_and_the_sheets_show_what_there_is() {
    let (mut app, mut driven) = reading("data-switch", "a.json", "{\"a\": 1}\n");
    let said = |app: &App| -> Vec<String> {
        crate::ui::heard::gather_of(|| crate::ui::view(app))
            .into_iter()
            .map(|t| t.title)
            .collect()
    };
    let there = said(&app);
    assert!(there.iter().any(|t| t == "Source"), "{there:?}");
    let sheets = ["Orders", "Prices"].map(|name| {
        let mut table = clew_protocol::Table::named(name);
        for cell in ["1", "2", "3", "4"] {
            table.push(cell, clew_protocol::CellKind::Number);
            table.end_row();
        }
        table
    });
    let abs = app.proj.panes[0]
        .as_ref()
        .unwrap()
        .abs
        .with_file_name("a.xlsx");
    let body = clew_protocol::FileBody::Tables(clew_protocol::Sheets::of(
        clew_protocol::Holds::Rows,
        sheets.to_vec(),
    ));
    let _ = app.apply_file_data(0, abs, 9_000, body);
    let _ = driven.send(&mut app, &[]);
    assert!(sim_of(&app).find("Prices").is_ok());
    let sent = click(sim_of(&app), "Prices");
    for message in sent {
        driven.deliver(&mut app, message);
    }
    assert_eq!(data(&app).sheet, 1);
    let _ = driven.send(&mut app, &[]);
}

/// The window laid out once, so that a data file's pane says what room it
/// has, as it does as it is shown.
fn settle_data(app: &mut App) {
    let size = Size::new(app.window_width, app.window_height);
    let mut renderer = window_renderer();
    let mut messages = Vec::new();
    {
        let mut ui =
            UserInterface::build(crate::ui::view(app), size, Cache::default(), &mut renderer);
        let _ = ui.update(
            &[crate::ui::late::frame(std::time::Instant::now())],
            mouse::Cursor::Unavailable,
            &mut renderer,
            &mut clipboard::Null,
            &mut messages,
        );
    }
    for message in messages {
        if matches!(
            message,
            Message::Editor(EditorMsg::Data(_, crate::app::data::DataMsg::Room(_)))
        ) {
            let _ = app.update(message);
        }
    }
}

/// The data files of the folder `CLEW_TEST_DATA_ROOT` names (made by hand:
/// `orders.csv`, `shop.json`, …), as tables and as trees, light and dark,
/// as `.png`s in the folder `CLEW_TEST_DATA_PICTURES` names.
#[test]
#[ignore = "by hand: writes pictures to CLEW_TEST_DATA_PICTURES"]
fn by_hand_data_files_drawn_to_pictures() {
    use crate::app::data::{DataMsg, MenuOf};
    use crate::editor::data::Form;
    let (Some(out), Some(root)) = (
        std::env::var_os("CLEW_TEST_DATA_PICTURES").map(PathBuf::from),
        std::env::var_os("CLEW_TEST_DATA_ROOT").map(PathBuf::from),
    ) else {
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    let mut app = readme_opened(root.canonicalize().unwrap());
    assert!(app.llm_config().is_none(), "a model key is configured");
    let size = Size::new(1440.0, 900.0);
    let _ = app.on_window_resized(size);
    let open = |app: &mut App, rel: &str, line: Option<usize>| {
        crate::app::tests::open_synchronously(app, rel, line);
        app.code_focused = true;
        settle_data(app);
    };
    let act = |app: &mut App, msg: DataMsg| {
        let _ = app.update(Message::Editor(EditorMsg::Data(0, msg)));
    };
    let shoot = |app: &App, name: &str| {
        for light in [true, false] {
            crate::theme::set_light(light);
            let tone = if light { "light" } else { "dark" };
            frame_at_2x(app, &out, &format!("{name}-{tone}"), size);
        }
    };
    open(&mut app, "data/orders.csv", None);
    shoot(&app, "t01-csv");
    act(
        &mut app,
        DataMsg::Pick {
            spot: (4, 5),
            extend: false,
        },
    );
    act(
        &mut app,
        DataMsg::Pick {
            spot: (11, 7),
            extend: true,
        },
    );
    act(&mut app, DataMsg::Sort(5));
    act(
        &mut app,
        DataMsg::Pick {
            spot: (4, 5),
            extend: false,
        },
    );
    act(
        &mut app,
        DataMsg::Pick {
            spot: (11, 7),
            extend: true,
        },
    );
    shoot(&app, "t02-picked-and-sorted");
    act(&mut app, DataMsg::Sort(5));
    act(&mut app, DataMsg::Sort(5));
    let long = {
        let data = app.proj.panes[0].as_ref().unwrap().data.as_ref().unwrap();
        let sheet = data.table().unwrap();
        (0..30)
            .find(|&row| sheet.cell(row, 9).text.len() > 60)
            .unwrap()
    };
    act(
        &mut app,
        DataMsg::Pick {
            spot: (long, 9),
            extend: false,
        },
    );
    let _ = app.data_in_view(0, false);
    shoot(&app, "t03-a-long-cell");
    act(
        &mut app,
        DataMsg::Menu {
            of: MenuOf::Cell((6, 2)),
            x: 620.0,
            y: 320.0,
        },
    );
    shoot(&app, "t04-its-menu");
    act(
        &mut app,
        DataMsg::Menu {
            of: MenuOf::Column(2),
            x: 620.0,
            y: 120.0,
        },
    );
    shoot(&app, "t05-a-columns-menu");
    act(&mut app, DataMsg::MenuClosed);
    let _ = app.update(Message::Editor(EditorMsg::FindOpened));
    settle_data(&mut app);
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged(
        "shipped".into(),
    )));
    let _ = app.update(Message::Editor(EditorMsg::FindStep(1)));
    shoot(&app, "t06-found");
    let _ = app.update(Message::Editor(EditorMsg::FindClosed));
    // Open already: gone to, not loaded again.
    let _ = app.update(Message::Editor(EditorMsg::OpenRel {
        rel: "data/orders.csv".into(),
        line: Some(700),
    }));
    shoot(&app, "t07-at-a-line");
    act(&mut app, DataMsg::Show(Form::Source));
    shoot(&app, "t08-source");
    act(&mut app, DataMsg::Show(Form::Table));
    open(&mut app, "data/points.csv", None);
    shoot(&app, "t09-no-names");
    open(&mut app, "data/words.csv", None);
    shoot(&app, "t10-one-column");
    open(&mut app, "data/orders.xlsx", None);
    shoot(&app, "t11-workbook");
    act(&mut app, DataMsg::Sheet(1));
    shoot(&app, "t12-its-second-sheet");
    open(&mut app, "data/sales.parquet", None);
    shoot(&app, "t13-parquet");
    open(&mut app, "data/shop.json", None);
    shoot(&app, "j01-json");
    let node = |app: &App, path: &str| {
        let data = app.proj.panes[0].as_ref().unwrap().data.as_ref().unwrap();
        let json = &data.tree.as_ref().unwrap().json;
        (1..json.len() as u32)
            .find(|&id| json.path(id) == path)
            .unwrap()
    };
    let third = |app: &App| {
        let data = app.proj.panes[0].as_ref().unwrap().data.as_ref().unwrap();
        let json = &data.tree.as_ref().unwrap().json;
        json.children(clew_core::jsontree::ROOT).nth(2).unwrap()
    };
    for path in ["description", "motd", "products[1]", "dependencies"] {
        let id = node(&app, path);
        act(&mut app, DataMsg::Node { id, deep: false });
    }
    shoot(&app, "j02-opened-and-closed");
    let id = node(&app, "products");
    act(
        &mut app,
        DataMsg::Menu {
            of: MenuOf::Node(id),
            x: 620.0,
            y: 320.0,
        },
    );
    shoot(&app, "j03-its-menu");
    act(&mut app, DataMsg::MenuClosed);
    let _ = app.update(Message::Editor(EditorMsg::FindOpened));
    settle_data(&mut app);
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged("green".into())));
    shoot(&app, "j04-found");
    let _ = app.update(Message::Editor(EditorMsg::FindClosed));
    open(&mut app, "data/tsconfig.json", None);
    shoot(&app, "j05-with-comments");
    open(&mut app, "data/deep.json", None);
    shoot(&app, "j06-deep");
    open(&mut app, "data/events.jsonl", None);
    shoot(&app, "j07-jsonl-table");
    act(&mut app, DataMsg::Show(Form::Tree));
    let id = third(&app);
    act(&mut app, DataMsg::Node { id, deep: false });
    shoot(&app, "j08-jsonl-tree");
    open(&mut app, "data/mixed.jsonl", None);
    let id = third(&app);
    act(&mut app, DataMsg::Node { id, deep: true });
    shoot(&app, "j09-mixed-jsonl");
    open(&mut app, "data/broken.json", None);
    shoot(&app, "j10-broken");
    open(&mut app, "data/big.csv", None);
    shoot(&app, "x01-cut-short");
    open(&mut app, "data/orders.csv", None);
    act(
        &mut app,
        DataMsg::Pick {
            spot: (3, 2),
            extend: false,
        },
    );
    let _ = app.update(Message::Editor(EditorMsg::ToggleSplit));
    open(&mut app, "data/shop.json", None);
    let _ = app.update(Message::Editor(EditorMsg::Data(
        1,
        DataMsg::Room(Size::new(340.0, 600.0)),
    )));
    shoot(&app, "x02-split");
    crate::theme::set_light(false);
}

/// A value kept hidden is shown by a press, and hidden by the next: not by
/// a drag over it, and no other cell's press shows one.
#[test]
fn a_press_shows_a_secret_and_the_next_hides_it() {
    let text = "PORT=3000\nKEY=made_up_51HxYzAbCdEfGh\nTOKEN=abcdefghijklmnop\n";
    let (mut app, mut driven) = reading("data-secret", ".env", text);
    let shown = |app: &App| -> Vec<bool> {
        let sheet = data(app).table().unwrap();
        (0..3).map(|row| !sheet.is_hidden((row, 1))).collect()
    };
    let cells: Vec<Point> = (0..3)
        .map(|row| cell_at(&app, &mut driven, row, 1))
        .collect();
    let name = cell_at(&app, &mut driven, 1, 0);
    click_on(&mut driven, &mut app, name);
    click_on(&mut driven, &mut app, cells[0]);
    assert_eq!(shown(&app), [true, false, false]);
    click_on(&mut driven, &mut app, cells[1]);
    assert_eq!(shown(&app), [true, true, false]);
    click_on(&mut driven, &mut app, cells[1]);
    assert_eq!(shown(&app), [true, false, false]);
    drag(
        &mut driven,
        &mut app,
        &[cells[1], cells[2], cells[1], cells[2]],
    );
    assert_eq!(shown(&app), [true, false, false], "a drag showed one");
    assert_eq!(area(&app), Some((1..3, 1..2)));
    let mut sim = sim_of(&app);
    assert!(sim.find("made_up_51HxYzAbCdEfGh").is_err());
}

/// Where in the window a press picks a card of the diagram shown.
fn card_point(app: &mut App, driven: &mut Driven) -> Point {
    for y in (140..700).step_by(24) {
        for x in (300..900).step_by(40) {
            let at = Point::new(x as f32, y as f32);
            click_on(driven, app, at);
            if data(app).chart().is_some_and(|chart| chart.pick.is_some()) {
                return at;
            }
        }
    }
    panic!("no card to press");
}

/// A card is picked by a press and gone to by the next — in the tree of a
/// file that is one, in the text of another — and each view is drawn in the
/// other's place.
#[test]
fn a_card_is_picked_and_then_gone_to() {
    let show = |form| Message::Editor(EditorMsg::Data(0, DataMsg::Show(form)));
    let sql = "CREATE TABLE a (id int primary key);\nCREATE TABLE b (a int references a(id));\n";
    let (mut app, mut driven) = reading("data-card", "schema.sql", sql);
    assert_eq!(data(&app).form, Form::Diagram);
    let at = card_point(&mut app, &mut driven);
    click_on(&mut driven, &mut app, at);
    let v = app.proj.panes[0].as_ref().unwrap();
    assert!(v.shows_data().is_none() && v.caret.is_some());
    driven.deliver(&mut app, show(Form::Diagram));
    let _ = driven.send(&mut app, &[]);

    let compose = "services:\n  web:\n    image: a\n    depends_on: [db]\n  db:\n    image: b\n";
    let (mut app, mut driven) = reading("data-service", "docker-compose.yml", compose);
    let at = card_point(&mut app, &mut driven);
    click_on(&mut driven, &mut app, at);
    let tree = data(&app).tree().expect("its tree");
    let path = tree.json.path(tree.pick.unwrap());
    assert!(
        ["services.web", "services.db"].contains(&path.as_str()),
        "{path}"
    );
    for form in [Form::Diagram, Form::Tree, Form::Source, Form::Diagram] {
        driven.deliver(&mut app, show(form));
        let _ = driven.send(&mut app, &[]);
    }
    let fit = Message::Editor(EditorMsg::Data(0, DataMsg::FitDiagram));
    driven.deliver(&mut app, fit);
    let _ = driven.send(&mut app, &[]);
}

/// The note beside a diagram is on the card picked, at the margin's head:
/// not level with a line of the text, which is not on screen.
#[test]
fn the_margin_is_of_the_card_picked() {
    let sql = format!(
        "CREATE TABLE a (id int primary key);\n{}CREATE TABLE b (a int references a(id));\n",
        "\n".repeat(12)
    );
    let (mut app, mut driven) = reading("data-margin", "schema.sql", &sql);
    let noted = |app: &App, said: &str| sim_of(app).find(said).ok().map(|note| note.bounds().y);
    let map = data(&app).chart().unwrap().cards().unwrap().clone();
    let mut tops = Vec::new();
    for (label, said) in [("a", "table, line 1"), ("b", "table, line 14")] {
        let card = map.nodes.iter().position(|n| n.label == label);
        let pick = Message::Editor(EditorMsg::Data(0, DataMsg::Card(card)));
        driven.deliver(&mut app, pick);
        tops.push(noted(&app, said).unwrap_or_else(|| panic!("no note says {said}")));
    }
    assert_eq!(tops[0], tops[1], "level with its line");
}

/// A log opens with its last line in view, and what is written to it next
/// comes into view after it.
#[test]
fn a_log_shows_its_last_line() {
    let lines = |n: usize| -> String {
        (0..n)
            .map(|i| format!("2026-12-17 10:{:02}:{:02} INFO line {i}\n", i / 60, i % 60))
            .collect()
    };
    let (mut app, mut driven) = reading("data-log-end", "server.log", &lines(400));
    let row_h = app.line_height();
    let end = |app: &App, driven: &mut Driven, rows: usize| {
        let at = driven
            .scrolled(app, crate::ui::code_scroll_id(0))
            .unwrap()
            .y;
        let pane = pane_bounds(app, driven);
        let last = head_h(row_h) + rows as f32 * row_h;
        (last - row_h..=last + 2.0 * row_h).contains(&(at + pane.height))
    };
    let task = app.data_opened(0, None);
    driven.carry_out(&app, task);
    let _ = driven.send(&mut app, &[]);
    assert!(end(&app, &mut driven, 400));
    let more = lines(430);
    let code = crate::highlight::plain_lines(&more);
    let task = app.apply_file_refresh(
        "server.log".into(),
        more,
        code,
        Vec::new(),
        Vec::new(),
        Vec::new(),
    );
    driven.carry_out(&app, task);
    let _ = driven.send(&mut app, &[]);
    assert!(
        end(&app, &mut driven, 430),
        "written to, it was not followed"
    );
}

/// What Mermaid makes of the file in the pane, drawn here and now.
fn mermaid_drawn(app: &mut App) {
    let v = app.active_viewer().unwrap();
    let src = v.source.to_string();
    let batch = crate::app::tasks::generate_svgs(
        vec![crate::richmd::Renderable {
            key: crate::richmd::mermaid_key(&src),
            src,
        }],
        None,
    );
    let _ = app.on_svgs_generated(u64::MAX, batch);
}

/// By hand: every Mermaid file of `diagrams/more`, in both themes.
#[test]
#[ignore = "by hand: writes pictures to CLEW_TEST_DATA_PICTURES"]
fn by_hand_every_mermaid_drawn_to_pictures() {
    let (Some(out), Some(root)) = (
        std::env::var_os("CLEW_TEST_DATA_PICTURES").map(PathBuf::from),
        std::env::var_os("CLEW_TEST_DATA_ROOT").map(PathBuf::from),
    ) else {
        return;
    };
    let root = root.canonicalize().unwrap();
    let mut app = readme_opened(root.clone());
    let size = Size::new(1440.0, 900.0);
    let _ = app.on_window_resized(size);
    for entry in std::fs::read_dir(root.join("diagrams/more")).unwrap() {
        let name = entry.unwrap().file_name().into_string().unwrap();
        crate::app::tests::open_synchronously(&mut app, &format!("diagrams/more/{name}"), None);
        settle_data(&mut app);
        for light in [true, false] {
            crate::theme::set_light(light);
            mermaid_drawn(&mut app);
            let tone = if light { "light" } else { "dark" };
            let kind = name.trim_end_matches(".mmd");
            frame_at_2x(&app, &out, &format!("m-{kind}-{tone}"), size);
        }
    }
}

/// By hand: every file at the top of the folder `CLEW_TEST_DATA_ROOT` names,
/// opened and turned each way it can be, for the tools its header has, as
/// `.png`s in the folder `CLEW_TEST_DATA_PICTURES` names: light and dark.
#[test]
#[ignore = "by hand: writes pictures to CLEW_TEST_DATA_PICTURES"]
fn by_hand_the_header_over_every_kind_of_file() {
    let (Some(out), Some(root)) = (
        std::env::var_os("CLEW_TEST_DATA_PICTURES").map(PathBuf::from),
        std::env::var_os("CLEW_TEST_DATA_ROOT").map(PathBuf::from),
    ) else {
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    let root = root.canonicalize().unwrap();
    let mut app = readme_opened(root.clone());
    let wide = std::env::var("CLEW_TEST_HEADER_WIDTH").map_or(1280.0, |w| w.parse().unwrap());
    let size = Size::new(wide, 420.0);
    let _ = app.on_window_resized(size);
    let shoot = |app: &App, name: &str| {
        for light in [true, false] {
            crate::theme::set_light(light);
            let tone = if light { "light" } else { "dark" };
            frame_at_2x(app, &out, &format!("{name}-{tone}"), size);
        }
    };
    let mut names: Vec<String> = std::fs::read_dir(&root)
        .unwrap()
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().into_string().unwrap())
        .collect();
    names.sort();
    for name in names {
        crate::app::tests::open_synchronously(&mut app, &name, None);
        crate::app::tests::dismiss_overlays(&mut app);
        if name.ends_with(".ipynb") {
            take_notebook(&mut app, &name);
        }
        settle_data(&mut app);
        let name = name.replace('.', "_");
        shoot(&app, &name);
        let turned = Message::Editor(EditorMsg::ToggleMarkdownSource(0));
        let v = app.active_viewer().unwrap();
        if v.md.is_some() || v.notebook.is_some() || v.has_page_made() {
            let _ = app.update(turned);
            app.settle_page(0);
            // (A page is turned to once its formulas are there.)
            let _ = app.sync_pages();
            shoot(&app, &format!("{name}-turned"));
        }
    }
}

/// The notebook `rel` in the first pane as the server's answer brings it,
/// with the text of its outputs.
fn take_notebook(app: &mut App, rel: &str) {
    use clew_core::notebook::{CellKind, Output, parse};
    let abs = app.proj.project.as_ref().unwrap().root.join(rel);
    let read = parse(&std::fs::read_to_string(abs).unwrap()).expect("a notebook");
    let said = |output: &Output| match output {
        Output::Text { spans, stderr } => Some(clew_protocol::NotebookOutput::Text {
            spans: spans.clone(),
            stderr: *stderr,
        }),
        _ => None,
    };
    let cells = read
        .cells
        .iter()
        .map(|cell| clew_protocol::NotebookCell {
            kind: match cell.kind {
                CellKind::Code => "code".into(),
                _ => "markdown".into(),
            },
            lines: crate::highlight::plain_lines(&cell.source),
            source: cell.source.clone(),
            proj_line: cell.proj_line,
            outputs: cell.outputs.iter().filter_map(said).collect(),
            execution_count: cell.execution_count,
        })
        .collect();
    let (language, projection) = (read.language, read.projection);
    let none = Vec::new();
    let _ = app.apply_notebook_content(
        &[0],
        None,
        rel.into(),
        language,
        cells,
        none,
        projection,
        false,
    );
}

/// By hand, as `by_hand_data_files_drawn_to_pictures`: a file of each other
/// kind that is shown as what it holds.
#[test]
#[ignore = "by hand: writes pictures to CLEW_TEST_DATA_PICTURES"]
fn by_hand_every_kind_drawn_to_pictures() {
    let (Some(out), Some(root)) = (
        std::env::var_os("CLEW_TEST_DATA_PICTURES").map(PathBuf::from),
        std::env::var_os("CLEW_TEST_DATA_ROOT").map(PathBuf::from),
    ) else {
        return;
    };
    std::fs::create_dir_all(&out).unwrap();
    let mut app = readme_opened(root.canonicalize().unwrap());
    assert!(app.llm_config().is_none(), "a model key is configured");
    let size = Size::new(1440.0, 900.0);
    let _ = app.on_window_resized(size);
    let open = |app: &mut App, rel: &str| {
        crate::app::tests::open_synchronously(app, rel, None);
        app.code_focused = true;
        settle_data(app);
    };
    let act = |app: &mut App, msg: DataMsg| {
        let _ = app.update(Message::Editor(EditorMsg::Data(0, msg)));
    };
    let shoot = |app: &App, name: &str| {
        for light in [true, false] {
            crate::theme::set_light(light);
            let tone = if light { "light" } else { "dark" };
            frame_at_2x(app, &out, &format!("{name}-{tone}"), size);
        }
    };
    let pick = |spot| DataMsg::Pick {
        spot,
        extend: false,
    };
    let card = |app: &App, label: &str| {
        let chart = data(app).chart().expect("a diagram");
        let nodes = &chart.cards().expect("of cards").nodes;
        nodes.iter().position(|n| n.label == label).expect(label)
    };

    open(&mut app, ".env");
    shoot(&app, "k01-env");
    act(&mut app, pick((3, 1)));
    act(&mut app, DataMsg::Reveal((3, 1)));
    let menu = DataMsg::Menu {
        of: MenuOf::Cell((5, 1)),
        x: 620.0,
        y: 320.0,
    };
    act(&mut app, menu);
    shoot(&app, "k02-env-shown");
    act(&mut app, DataMsg::MenuClosed);

    open(&mut app, "k8s/deployment.yaml");
    shoot(&app, "k03-yaml");
    open(&mut app, "bigCargo.toml");
    shoot(&app, "k04-toml");

    open(&mut app, "Cargo.lock");
    shoot(&app, "k05-lock");
    act(&mut app, DataMsg::Sheet(1));
    shoot(&app, "k06-lock-several");

    open(&mut app, "db/shop.db");
    shoot(&app, "k07-database");
    act(&mut app, DataMsg::Show(Form::Diagram));
    shoot(&app, "k08-database-diagram");
    act(&mut app, DataMsg::Show(Form::Table));
    open(&mut app, "db/empty.db");
    shoot(&app, "k09-database-empty");

    open(&mut app, "site.zip");
    shoot(&app, "k10-zip");
    act(&mut app, DataMsg::Show(Form::Table));
    shoot(&app, "k11-zip-table");

    open(&mut app, "logs/server.log");
    shoot(&app, "k12-log");
    act(&mut app, DataMsg::Sheet(1));
    shoot(&app, "k13-log-errors");

    open(&mut app, "models/net.onnx");
    shoot(&app, "k14-onnx");
    act(&mut app, DataMsg::Show(Form::Table));
    shoot(&app, "k15-onnx-table");
    open(&mut app, "models/checkpoint.pt");
    shoot(&app, "k16-checkpoint");

    open(&mut app, "db/schema.sql");
    shoot(&app, "k17-sql");
    let orders = card(&app, "orders");
    act(&mut app, DataMsg::Card(Some(orders)));
    shoot(&app, "k18-sql-picked");

    open(&mut app, ".github/workflows/release.yml");
    shoot(&app, "k19-workflow");
    open(&mut app, ".github/workflows/ci.yml");
    shoot(&app, "k20-workflow");

    open(&mut app, "docker-compose.yml");
    shoot(&app, "k21-compose");
    let api = card(&app, "api");
    act(&mut app, DataMsg::Card(Some(api)));
    shoot(&app, "k22-compose-picked");
    act(
        &mut app,
        DataMsg::OpenCard {
            card: api,
            field: None,
        },
    );
    shoot(&app, "k23-compose-opened");

    for (name, rel) in [
        ("k24-mermaid", "diagrams/checkout.mmd"),
        ("k26-mermaid-sequence", "diagrams/login.mmd"),
    ] {
        open(&mut app, rel);
        for light in [true, false] {
            crate::theme::set_light(light);
            // In the theme's colours, as a change of theme has it.
            mermaid_drawn(&mut app);
            let tone = if light { "light" } else { "dark" };
            frame_at_2x(&app, &out, &format!("{name}-{tone}"), size);
        }
    }
    open(&mut app, "diagrams/broken.mmd");
    mermaid_drawn(&mut app);
    shoot(&app, "k25-mermaid-broken");
    crate::theme::set_light(false);
}
