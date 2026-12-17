//! A data file in a pane (`app::data`): rows and columns, or a tree of
//! JSON, read by the keys, found in, copied, sorted, and shown as the text
//! it is.

use super::*;
use crate::app::data::{DataAct, DataMsg, MenuOf};
use crate::editor::data::{Data, Form, Origin};
use iced::keyboard::{Key, Modifiers, key::Named};

/// Orders of a small shop, with a note longer than a column.
fn orders(rows: usize) -> String {
    let mut text = String::from("id,who,total\n");
    for i in 1..=rows {
        let who = ["Ada", "Grace", "Alan"][i % 3];
        text.push_str(&format!("{i},{who},{}.50\n", i * 10));
    }
    text
}

const SHOP: &str = r#"{
  "name": "tea-shop",
  "limits": {
    "cart": 50
  },
  "products": [
    {"id": 1, "name": "Sencha"},
    {"id": 2, "name": "Assam"}
  ]
}
"#;

/// A window reading `text` as `rel`, its pane measured, the keys its own.
fn reading(tag: &str, rel: &str, text: impl AsRef<[u8]>) -> App {
    let root = fixture_project(tag);
    std::fs::write(root.join(rel), text).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root);
    open_synchronously(&mut app, rel, None);
    dismiss_overlays(&mut app);
    app.code_focused = true;
    act(&mut app, DataMsg::Room(Size::new(800.0, 400.0)));
    app
}

fn act(app: &mut App, msg: DataMsg) {
    let pane = app.proj.active;
    let _ = app.update(Message::Editor(EditorMsg::Data(pane, msg)));
}

fn press(app: &mut App, key: Key, modifiers: Modifiers) -> Task<Message> {
    app.update(key_press(key, modifiers))
}

fn named(app: &mut App, key: Named) {
    let _ = press(app, Key::Named(key), Modifiers::default());
}

fn typed(app: &mut App, keys: &str) {
    for c in keys.chars() {
        let _ = press(
            app,
            Key::Character(c.to_string().into()),
            Modifiers::default(),
        );
    }
}

fn data(app: &App) -> &Data {
    app.active_viewer()
        .and_then(|v| v.data.as_ref())
        .expect("a data file")
}

/// Where the keys go on from, as a spreadsheet names it.
fn place(app: &App) -> Option<String> {
    let sheet = data(app).table()?;
    Some(sheet.place(sheet.pick?.head))
}

/// What is picked of a tree, as a program reaches it.
fn path(app: &App) -> Option<String> {
    let tree = data(app).tree()?;
    Some(tree.json.path(tree.pick?))
}

/// What `task` puts on the clipboard.
fn copied(task: Task<Message>) -> Option<String> {
    use iced_test::futures::futures::StreamExt;
    use iced_test::runtime::{Action, clipboard};
    let stream = iced_test::runtime::task::into_stream(task)?;
    iced_test::futures::futures::executor::block_on(stream.collect::<Vec<_>>())
        .into_iter()
        .find_map(|action| match action {
            Action::Clipboard(clipboard::Action::Write { contents, .. }) => Some(contents),
            _ => None,
        })
}

fn copy(app: &mut App) -> Option<String> {
    let task = press(app, Key::Character("c".into()), Modifiers::COMMAND);
    copied(task)
}

/// A CSV opens as a table; its text is a press away, at the row read, and
/// the next file of the kind opens as this one was left.
#[test]
fn a_csv_is_a_table_and_its_text_is_a_press_away() {
    let mut app = reading("data-csv", "orders.csv", orders(200));
    let root = app.proj.project.as_ref().unwrap().root.clone();
    std::fs::write(root.join("more.csv"), orders(3)).unwrap();
    assert!(crate::ui::table_on_screen(&app));
    assert_eq!(data(&app).origin, Origin::Rows);
    assert_eq!(data(&app).table().unwrap().rows(), 200);

    // Nothing picked: the first key picks the first cell, the rest go on.
    named(&mut app, Named::ArrowDown);
    assert_eq!(place(&app).as_deref(), Some("A2"));
    typed(&mut app, "jjl");
    assert_eq!(place(&app).as_deref(), Some("B4"));
    typed(&mut app, "G");
    assert_eq!(place(&app).as_deref(), Some("B201"));
    let v = app.active_viewer().unwrap();
    assert!(v.scroll_y > 0.0, "the last row was not brought into view");
    assert_eq!(v.caret, Some((200, 0)), "Back would not return to it");

    act(&mut app, DataMsg::Show(Form::Source));
    let v = app.active_viewer().unwrap();
    assert!(v.show_source && crate::ui::data_on_screen(&app).is_none());
    assert_eq!(v.caret, Some((200, 0)), "its text opened elsewhere");

    open_synchronously(&mut app, "more.csv", None);
    assert!(
        app.active_viewer().unwrap().show_source,
        "not as it was left"
    );
    act(&mut app, DataMsg::Show(Form::Table));
    assert!(crate::ui::table_on_screen(&app));
}

/// Cells picked with Shift, the whole table with ⌘A, and what they are on
/// the clipboard: rows a line each, columns between tabs. Esc lets go of
/// them.
#[test]
fn cells_are_picked_from_the_keys_and_copied() {
    let mut app = reading("data-copy", "orders.csv", orders(4));
    assert_eq!(copy(&mut app), None, "nothing was picked");
    act(
        &mut app,
        DataMsg::Pick {
            spot: (0, 1),
            extend: false,
        },
    );
    assert_eq!(copy(&mut app).as_deref(), Some("Grace"));
    let _ = press(&mut app, Key::Named(Named::ArrowDown), Modifiers::SHIFT);
    let _ = press(&mut app, Key::Named(Named::ArrowRight), Modifiers::SHIFT);
    assert_eq!(
        copy(&mut app).as_deref(),
        Some("Grace\t10.50\nAlan\t20.50\n")
    );
    assert_eq!(app.status, "Copied 4 cells");
    let _ = app.update(esc_press());
    assert_eq!(copy(&mut app).as_deref(), Some("Grace"));

    let _ = press(&mut app, Key::Character("a".into()), Modifiers::COMMAND);
    let whole = copy(&mut app).expect("the whole table");
    assert!(
        whole.starts_with("id\twho\ttotal\n1\tGrace\t10.50\n"),
        "{whole}"
    );
    assert_eq!(whole.lines().count(), 5);
}

/// A column puts the rows in its order, the other way round, and back; the
/// cell picked goes with its row, and its line is the file's.
#[test]
fn a_column_sorts_the_rows_and_the_file_order_comes_back() {
    let mut app = reading("data-sort", "orders.csv", orders(12));
    act(
        &mut app,
        DataMsg::Pick {
            spot: (1, 2),
            extend: false,
        },
    );
    let rows = |app: &App| -> Vec<String> {
        let sheet = data(app).table().unwrap();
        (0..sheet.rows())
            .map(|row| sheet.cell(row, 2).text.to_string())
            .collect()
    };
    let as_filed = rows(&app);
    act(&mut app, DataMsg::Sort(2));
    assert_eq!(rows(&app), as_filed, "numbers were put in order as words");
    act(&mut app, DataMsg::Sort(2));
    assert_eq!(rows(&app)[0], "120.50");
    let sheet = data(&app).table().unwrap();
    let pick = sheet.pick.expect("still picked");
    assert_eq!(sheet.cell(pick.head.0, 2).text, "20.50");
    assert_eq!(app.active_viewer().unwrap().caret, Some((2, 0)));
    act(&mut app, DataMsg::Sort(2));
    assert_eq!(rows(&app), as_filed);
}

/// The find bar finds cells and the names over them, marks the one it is
/// at, and steps through the rest; a file reached by a line opens at it.
#[test]
fn the_find_bar_finds_cells() {
    let mut app = reading("data-find", "orders.csv", orders(90));
    let _ = app.update(Message::Editor(EditorMsg::FindOpened));
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged("alan".into())));
    assert_eq!(app.proj.find.matches.len(), 30);
    assert_eq!(place(&app).as_deref(), Some("B3"));
    let _ = app.update(Message::Editor(EditorMsg::FindStep(1)));
    assert_eq!(place(&app).as_deref(), Some("B6"));
    let _ = app.update(Message::Editor(EditorMsg::FindStep(-1)));
    let _ = app.update(Message::Editor(EditorMsg::FindStep(-1)));
    assert_eq!(place(&app).as_deref(), Some("B90"), "round to the last");
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged("total".into())));
    assert_eq!(app.proj.find.matches.len(), 1, "a column's name");
    let _ = app.update(Message::Editor(EditorMsg::FindClosed));

    let _ = app.update(Message::Editor(EditorMsg::OpenRel {
        rel: "orders.csv".into(),
        line: Some(41),
    }));
    assert_eq!(app.active_viewer().unwrap().caret, Some((40, 0)));
    assert!(place(&app).unwrap().ends_with("41"));
}

/// JSON opens as a tree: the keys open and close what it holds, and a value
/// is copied as it reads, its path as a program writes it.
#[test]
fn json_is_a_tree_read_by_the_keys() {
    let mut app = reading("data-json", "shop.json", SHOP);
    assert_eq!(data(&app).origin, Origin::Json);
    assert!(data(&app).tree().is_some() && !data(&app).has(Form::Table));
    typed(&mut app, "jj");
    assert_eq!(path(&app).as_deref(), Some("limits"));
    typed(&mut app, "l");
    assert_eq!(path(&app).as_deref(), Some("limits.cart"));
    assert_eq!(copy(&mut app).as_deref(), Some("50"));
    typed(&mut app, "hh");
    assert_eq!(path(&app).as_deref(), Some("limits"));
    let tree = data(&app).tree().unwrap();
    assert!(!tree.is_open(tree.pick.unwrap()), "← did not close it");
    let shown = tree.rows.len();
    named(&mut app, Named::Enter);
    assert_eq!(data(&app).tree().unwrap().rows.len(), shown + 1);

    // Its menu.
    let id = {
        let tree = data(&app).tree().unwrap();
        let json = &tree.json;
        let second = |id: &clew_core::jsontree::Id| json.path(*id) == "products[1]";
        tree.rows.iter().map(|row| row.id).find(second).unwrap()
    };
    let menu = |app: &mut App, what: DataAct| {
        act(
            app,
            DataMsg::Menu {
                of: MenuOf::Node(id),
                x: 100.0,
                y: 100.0,
            },
        );
        assert!(app.proj.data_menu.is_some());
        let task = app.update(Message::Editor(EditorMsg::Data(0, DataMsg::Act(what))));
        assert!(app.proj.data_menu.is_none(), "its menu stayed");
        copied(task)
    };
    assert_eq!(
        menu(&mut app, DataAct::CopyPath).as_deref(),
        Some("products[1]")
    );
    let value = menu(&mut app, DataAct::Copy).expect("the record");
    let value: serde_json::Value = serde_json::from_str(&value).expect("JSON still");
    assert_eq!(value, serde_json::json!({"id": 2, "name": "Assam"}));
    act(&mut app, DataMsg::OpenAll(false));
    assert_eq!(data(&app).tree().unwrap().rows.len(), 3);
}

/// What a search finds in a closed part of the tree is opened to.
#[test]
fn what_is_found_in_a_closed_value_is_opened_to() {
    let mut app = reading("data-json-find", "shop.json", SHOP);
    act(&mut app, DataMsg::OpenAll(false));
    let _ = app.update(Message::Editor(EditorMsg::FindOpened));
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged("assam".into())));
    assert_eq!(app.proj.find.matches.len(), 1);
    assert_eq!(path(&app).as_deref(), Some("products[1].name"));
    let tree = data(&app).tree().unwrap();
    assert!(tree.row_of(tree.pick.unwrap()).is_some(), "still closed");
}

/// Records a line each open as a table, and as a tree by a press; lines of
/// many shapes as a tree, with no table to switch to.
#[test]
fn json_lines_are_a_table_where_they_are_alike() {
    let alike: String = (0..9)
        .map(|i| format!("{{\"at\": {i}, \"said\": \"line {i}\"}}\n"))
        .collect();
    let mut app = reading("data-jsonl", "events.jsonl", alike);
    assert_eq!(data(&app).origin, Origin::JsonLines);
    assert_eq!(data(&app).table().map(|sheet| sheet.rows()), Some(9));
    act(&mut app, DataMsg::Show(Form::Tree));
    assert!(data(&app).tree().is_some());

    let root = app.proj.project.as_ref().unwrap().root.clone();
    std::fs::write(root.join("mixed.jsonl"), "{\"a\": 1}\n[2, 3]\n\"four\"\n").unwrap();
    open_synchronously(&mut app, "mixed.jsonl", None);
    assert!(data(&app).tree().is_some() && !data(&app).has(Form::Table));
    act(&mut app, DataMsg::Show(Form::Table));
    assert!(data(&app).tree().is_some(), "to a table there is none of");
}

/// A file that is no JSON, whatever its name, is its text.
#[test]
fn a_file_that_is_no_json_is_its_text() {
    let mut app = reading("data-broken", "broken.json", "{\"a\": 1,, }\n");
    assert!(app.active_viewer().unwrap().data.is_none());
    assert!(crate::ui::data_on_screen(&app).is_none());
    typed(&mut app, "l");
    assert_eq!(app.active_viewer().unwrap().caret, Some((0, 1)));
}

/// A Parquet file is a table too, its columns' kinds said; it has no text
/// to show, and its rows are copied as any other's.
#[test]
fn a_parquet_file_is_a_table_with_no_text() {
    let bytes = include_bytes!("../../../crates/clew-core/tests/fixtures/parquet/zstd.parquet");
    let mut app = reading("data-parquet", "sales.parquet", bytes);
    let sheet = data(&app).table().expect("a table");
    assert_eq!(
        (sheet.name(0).as_ref(), sheet.kind_name(0)),
        ("id", "int64")
    );
    act(&mut app, DataMsg::Show(Form::Source));
    assert!(crate::ui::table_on_screen(&app));
    typed(&mut app, "j");
    assert_eq!(copy(&mut app).as_deref(), Some("1000"));
    let _ = app.update(Message::Editor(EditorMsg::FindOpened));
    let _ = app.update(Message::Editor(EditorMsg::FindQueryChanged(
        "name/03".into(),
    )));
    assert!(!app.proj.find.matches.is_empty());
}

const SCHEMA: &str = "\
CREATE TABLE customers (
  id integer PRIMARY KEY,
  name text
);

CREATE TABLE orders (
  id integer PRIMARY KEY,
  customer_id integer REFERENCES customers(id)
);
";

/// `text` written in the file's place, read again as the watcher reads it.
fn written_again(app: &mut App, rel: &str, text: &str) -> Task<Message> {
    let root = app.proj.project.as_ref().unwrap().root.clone();
    std::fs::write(root.join(rel), text).unwrap();
    let lines = highlight::plain_lines(text);
    app.apply_file_refresh(
        rel.to_string(),
        text.to_string(),
        lines,
        Vec::new(),
        Vec::new(),
        Vec::new(),
    )
}

fn card(app: &App, label: &str) -> usize {
    let map = data(app).chart().unwrap().cards().unwrap();
    map.nodes.iter().position(|n| n.label == label).unwrap()
}

fn picked(app: &App) -> Option<String> {
    let chart = data(app).chart()?;
    Some(chart.cards()?.nodes[chart.pick?].label.clone())
}

/// A script of tables opens as their diagram: a card is picked, pressed
/// again it is gone to in the text — which is no choice of how the next
/// script opens — and an arrow picks the one beside it.
#[test]
fn a_scripts_tables_are_cards_that_lead_to_its_text() {
    let mut app = reading("data-sql", "schema.sql", SCHEMA);
    let root = app.proj.project.as_ref().unwrap().root.clone();
    std::fs::write(root.join("again.sql"), SCHEMA).unwrap();
    std::fs::write(root.join("one.sql"), "CREATE TABLE a (id int);\n").unwrap();
    assert_eq!(
        (data(&app).origin, data(&app).form),
        (Origin::Sql, Form::Diagram)
    );

    let orders = card(&app, "orders");
    act(&mut app, DataMsg::Card(Some(orders)));
    assert_eq!(app.active_viewer().unwrap().caret, Some((5, 0)));
    assert_eq!(app.proj.explain.view, app.cursor_target(), "the margin's");
    assert!(format!("{:?}", app.proj.explain.view).contains("orders"));
    assert_eq!(copy(&mut app).as_deref(), Some("orders"));
    named(&mut app, Named::ArrowRight);
    assert_eq!(picked(&app).as_deref(), Some("customers"));
    named(&mut app, Named::ArrowLeft);
    assert_eq!(picked(&app).as_deref(), Some("orders"));
    named(&mut app, Named::Escape);
    assert_eq!(picked(&app), None);

    act(
        &mut app,
        DataMsg::OpenCard {
            card: orders,
            field: Some(1),
        },
    );
    let v = app.active_viewer().unwrap();
    assert!(v.shows_data().is_none());
    assert_eq!(v.caret, Some((7, 0)), "the column's line");
    open_synchronously(&mut app, "again.sql", None);
    assert!(crate::ui::data_on_screen(&app).is_some(), "still a diagram");

    // Gone to by a line: where a table begins, its card; within, the text.
    open_synchronously(&mut app, "schema.sql", Some(6));
    assert_eq!(picked(&app).as_deref(), Some("orders"));
    open_synchronously(&mut app, "again.sql", Some(8));
    let v = app.active_viewer().unwrap();
    assert!(v.shows_data().is_none());
    assert_eq!(v.caret.map(|(line, _)| line), Some(7));

    // A diagram asked for says nothing of a script of one table.
    act(&mut app, DataMsg::Show(Form::Diagram));
    open_synchronously(&mut app, "one.sql", None);
    assert!(app.active_viewer().unwrap().shows_data().is_none());
    act(&mut app, DataMsg::Show(Form::Diagram));
    assert!(data(&app).chart().is_some());
    act(&mut app, DataMsg::Show(Form::Source));
    open_synchronously(&mut app, "schema.sql", None);
    assert!(app.active_viewer().unwrap().shows_data().is_none());
}

/// A script with no table is text, and stays what its reader reads while
/// one is written in it.
#[test]
fn a_script_stays_text_as_a_table_is_written_in_it() {
    let mut app = reading("data-sql-text", "a.sql", "SELECT 1;\n");
    assert!(app.active_viewer().unwrap().data.is_none());
    let _ = written_again(&mut app, "a.sql", SCHEMA);
    let v = app.active_viewer().unwrap();
    assert!(v.data.is_some() && v.show_source);
    act(&mut app, DataMsg::Show(Form::Diagram));
    assert_eq!(data(&app).chart().unwrap().cards().unwrap().nodes.len(), 2);
}

/// A workflow is its jobs; a job pressed again is itself in the tree, and
/// back in the diagram it is picked.
#[test]
fn a_workflows_job_is_gone_to_in_its_tree() {
    let ci = "on: push\njobs:\n  build:\n    steps:\n      - run: make\n  test:\n    needs: build\n    steps:\n      - run: make test\n";
    let root = fixture_project("data-ci");
    std::fs::create_dir_all(root.join(".github/workflows")).unwrap();
    std::fs::write(root.join(".github/workflows/ci.yml"), ci).unwrap();
    let mut app = blank_app();
    scan_synchronously(&mut app, root);
    open_synchronously(&mut app, ".github/workflows/ci.yml", None);
    dismiss_overlays(&mut app);
    app.code_focused = true;
    act(&mut app, DataMsg::Room(Size::new(800.0, 400.0)));
    assert_eq!(data(&app).origin, Origin::Workflow);

    let test = card(&app, "test");
    act(&mut app, DataMsg::Card(Some(test)));
    named(&mut app, Named::Enter);
    assert_eq!(path(&app).as_deref(), Some("jobs.test"));
    act(&mut app, DataMsg::Show(Form::Diagram));
    assert_eq!(picked(&app).as_deref(), Some("test"));
    // A step's line is in no diagram: its tree is.
    open_synchronously(&mut app, "src/lib.rs", None);
    open_synchronously(&mut app, ".github/workflows/ci.yml", Some(9));
    assert_eq!(path(&app).as_deref(), Some("jobs.test.steps[0]"));
}

/// A secret is shown where it is asked for, and copied without being.
#[test]
fn a_secret_is_copied_unseen_and_shown_when_asked_for() {
    let mut app = reading(
        "data-env",
        ".env",
        "PORT=3000\nKEY=made_up_51HxYzAbCdEfGh\nTOKEN=abcdefghijklmnop\n",
    );
    let said = |app: &App, row| data(app).table().unwrap().seen(row, 1).0.into_owned();
    typed(&mut app, "jjl");
    assert_eq!(place(&app).as_deref(), Some("B2"));
    let hidden = said(&app, 1);
    assert!(!hidden.contains("made_up"), "{hidden}");
    assert_eq!(copy(&mut app).as_deref(), Some("made_up_51HxYzAbCdEfGh"));
    named(&mut app, Named::Enter);
    assert_eq!(said(&app, 1), "made_up_51HxYzAbCdEfGh");
    assert_eq!(said(&app, 2), hidden, "one as long as another");
    act(&mut app, DataMsg::RevealAll(true));
    assert_eq!(said(&app, 2), "abcdefghijklmnop");
    act(&mut app, DataMsg::RevealAll(false));
    act(
        &mut app,
        DataMsg::Menu {
            of: MenuOf::Cell((2, 1)),
            x: 0.0,
            y: 0.0,
        },
    );
    act(&mut app, DataMsg::Act(DataAct::Reveal));
    assert_eq!(said(&app, 2), "abcdefghijklmnop");
    assert_eq!(said(&app, 1), hidden);
}

/// A log opens at its end and stays there as it is written to — unless its
/// reader went back in it.
#[test]
fn a_log_is_read_from_its_end_and_followed() {
    let lines = |n: usize| -> String {
        (0..n)
            .map(|i| format!("2026-12-17 10:{:02}:{:02} INFO line {i}\n", i / 60, i % 60))
            .collect()
    };
    let mut app = reading("data-log", "server.log", lines(300));
    let row_h = app.line_height();
    let at = |app: &App| app.active_viewer().unwrap().scroll_y;
    assert_eq!(at(&app), 300.0 * row_h);
    let _ = written_again(&mut app, "server.log", &lines(340));
    assert_eq!(at(&app), 340.0 * row_h, "written to, it was not followed");
    app.active_viewer_mut().unwrap().scroll_y = 20.0 * row_h;
    let _ = written_again(&mut app, "server.log", &lines(360));
    assert_eq!(at(&app), 20.0 * row_h, "read on, it was moved");
    // Gone to by a line, it is that line's.
    open_synchronously(&mut app, "src/lib.rs", None);
    open_synchronously(&mut app, "server.log", Some(12));
    assert_eq!(place(&app).as_deref(), Some("A12"));
}

/// A file that takes a while to read as data is read apart: nothing is
/// drawn of it until then, and it opens at the line it was opened at.
#[test]
fn a_long_file_is_read_away_from_the_window() {
    let mut text = String::from("packages:\n");
    for n in 0..6_000 {
        text.push_str(&format!("  p{n}:\n    version: {n}\n"));
    }
    let mut app = reading("data-long", "a.yaml", "a: 1\n");
    let root = app.proj.project.as_ref().unwrap().root.clone();
    std::fs::write(root.join("long.yaml"), &text).unwrap();
    open_synchronously(&mut app, "long.yaml", Some(8));
    act(&mut app, DataMsg::Room(Size::new(800.0, 400.0)));
    assert!(!app.active_viewer().unwrap().awaits_data());
    assert_eq!(path(&app).as_deref(), Some("packages.p3"));

    // Asked for, it is not read here.
    let before = data(&app).generation();
    let task = written_again(&mut app, "long.yaml", &format!("{text}more: 1\n"));
    assert_eq!(data(&app).generation(), before, "shown as it was meanwhile");
    drive(&mut app, task, |m| {
        matches!(m, Message::Editor(EditorMsg::TextRead { .. }))
    });
    let json = &data(&app).tree().unwrap().json;
    assert_eq!(json.count(clew_core::jsontree::ROOT), 2);
    assert_eq!(path(&app).as_deref(), Some("packages.p3"));
}

/// A Mermaid file is drawn; what cannot be is its text, until it can.
#[test]
fn a_mermaid_file_is_drawn_or_is_its_text() {
    let drawn = |app: &mut App, task: Task<Message>| {
        drive(app, task, |m| matches!(m, Message::Content(_)));
    };
    let mut app = reading("data-mermaid", "a.mmd", "flowchart TD\n  A --> B\n");
    let task = app.data_opened(0, None);
    drawn(&mut app, task);
    let shown = |app: &App| crate::ui::data_on_screen(app).is_some();
    assert!(shown(&app));
    // Opened first, its drawing is under way: asked for once.
    app.proj.explain.svg_drawing.clear();
    let task = app.draw_mermaid();
    drawn(&mut app, task);
    assert_eq!(app.proj.explain.svgs.len(), 1);

    let task = written_again(&mut app, "a.mmd", "flowchart TD\n  A[ --> {{{\n  ??? ---\n");
    drawn(&mut app, task);
    assert!(!shown(&app), "{}", app.status);
    let task = written_again(&mut app, "a.mmd", "flowchart TD\n  A --> C\n");
    drawn(&mut app, task);
    assert!(shown(&app));
    assert_eq!(app.proj.explain.svgs.len(), 2);
}

/// A database's card leads to its table's rows, and one with none — a
/// view's — is put down.
#[test]
fn a_databases_card_leads_to_its_rows() {
    let bytes = include_bytes!("../../../crates/clew-core/tests/fixtures/sqlite/shop.db");
    let mut app = reading("data-db", "shop.db", bytes);
    assert_eq!(
        (data(&app).origin, data(&app).form),
        (Origin::Database, Form::Table)
    );
    act(&mut app, DataMsg::Show(Form::Diagram));
    let (users, totals) = (card(&app, "users"), card(&app, "totals"));
    act(&mut app, DataMsg::Card(Some(totals)));
    let open = |card| DataMsg::OpenCard { card, field: None };
    act(&mut app, open(totals));
    assert_eq!(picked(&app), None);
    act(&mut app, open(users));
    let sheet = data(&app).table().expect("its rows");
    assert_eq!(sheet.table.name, "users");
    assert_eq!(place(&app).as_deref(), Some("A1"));
}
