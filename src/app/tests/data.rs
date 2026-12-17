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
