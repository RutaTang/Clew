//! A pane showing a data file ([`crate::editor::data`]): its table or its
//! tree, the sheets of a workbook along its foot, what a right-click in it
//! offers, and what is said of it in the status bar.

use super::datatable::DataTable;
use super::datatree::DataTree;
use super::*;
use crate::app::data::{DataAct, DataMenu, DataMsg, MenuOf};
use crate::editor::data::{Data, Form, Origin, Sheet};
use crate::keymap::Action;
use iced::widget::column;

/// The data the active pane shows, while that is what is on screen: not its
/// text, a past revision, the diff, or a page over the panes.
pub(crate) fn data_on_screen(app: &App) -> Option<&Data> {
    if pane_cover(app).is_some() || time_travel_on_screen(app).is_some() || diff_on_screen(app) {
        return None;
    }
    app.active_viewer()?.shows_data()
}

/// Whether rows and columns are: what is picked a cell, or many, at a time.
pub(crate) fn table_on_screen(app: &App) -> bool {
    data_on_screen(app).is_some_and(|data| data.table().is_some())
}

/// The pane of a data file.
pub(crate) fn data_pane<'a>(
    app: &'a App,
    pane: usize,
    v: &'a Viewer,
    data: &'a Data,
) -> Element<'a, Message> {
    let act = move |msg: DataMsg| Message::Editor(EditorMsg::Data(pane, msg));
    let here = pane == app.proj.active;
    let finding = (here && app.proj.find.open).then_some(&app.proj.find);
    let foot = pill_over_code(app, pane);
    let table = data.table();
    let body: Element<'a, Message> = if let Some(sheet) = table {
        DataTable::new(sheet, pane, app.font_size, app.line_height())
            .active(here && app.code_focused)
            .finding(finding)
            .foot(foot)
            .frame(app.window_frame)
            .into()
    } else if let Some(tree) = data.tree() {
        DataTree::new(tree, pane, app.font_size, app.line_height())
            .active(here && app.code_focused)
            .finding(finding)
            .foot(foot)
            .frame(app.window_frame)
            .guides(app.show_indent_guides)
            .into()
    } else {
        space().into()
    };
    let scroller = reader_scroll(
        scrollable(body)
            .id(code_scroll_id(pane))
            .on_scroll(move |viewport| Message::Editor(EditorMsg::Scrolled(pane, viewport)))
            .direction(if table.is_some() {
                both_scroll()
            } else {
                thin_scroll()
            })
            .style(theme::overlay_scrollbar)
            .width(Fill)
            .height(Fill),
        reader_scroll_report(app, pane, &v.abs),
    );
    let measure = move |room: iced::Size| act(DataMsg::Room(room));
    let scroller = iced::widget::sensor(scroller)
        .on_show(measure)
        .on_resize(measure);
    // One table, another, the tree: each a view of its own, its state with
    // it.
    let shown = match data.form {
        Form::Tree => u64::MAX,
        _ => data.sheet as u64,
    };
    let scroller = iced::widget::keyed_column([(shown, scroller.into())])
        .width(Fill)
        .height(Fill);
    let sheets = if data.sheets.len() > 1 && table.is_some() {
        sheet_tabs(pane, data)
    } else {
        slot()
    };
    // Against the margin, its rows end at a line: cut where the card beside
    // them began, they read as running under it.
    let edge = if table.is_some() && right_panel_shown(app) {
        super::chrome::down_rule()
    } else {
        slot()
    };
    iced::widget::row![column![scroller, sheets].width(Fill).height(Fill), edge].into()
}

/// How tall the strip of a workbook's sheets stands.
const SHEETS_H: f32 = 34.0;

/// A workbook's sheets, along its foot as a spreadsheet's are: the shown
/// one raised.
fn sheet_tabs(pane: usize, data: &Data) -> Element<'_, Message> {
    let tabs = data.sheets.iter().enumerate().map(|(i, sheet)| {
        let shown = i == data.sheet;
        let name = text(sheet.table.name.clone())
            .size(ts::BODY)
            .font(crate::fonts::in_control(crate::fonts::UI_MEDIUM))
            .color(if shown {
                theme::fg()
            } else {
                theme::fg_muted()
            })
            .wrapping(Wrapping::None);
        button(name)
            .style(theme::segment(shown))
            .padding([4, 10])
            .on_press(super::heard::said(
                &sheet.table.name,
                Message::Editor(EditorMsg::Data(pane, DataMsg::Sheet(i))),
            ))
            .into()
    });
    let strip = scrollable(
        Row::with_children(tabs)
            .spacing(4)
            .height(Fill)
            .align_y(iced::Center)
            .padding([0, 8]),
    )
    .direction(Direction::Horizontal(
        Scrollbar::new().width(3).scroller_width(3),
    ))
    .style(theme::overlay_scrollbar)
    .width(Fill)
    .height(Length::Fixed(SHEETS_H));
    column![super::chrome::across_rule(), strip].into()
}

/// What a right-click in a data file offers, at the click.
pub(crate) fn data_menu<'a>(app: &'a App, menu: &'a DataMenu) -> Element<'a, Message> {
    struct Row {
        icon: Glyph,
        label: &'static str,
        keys: Option<String>,
        act: DataAct,
        able: bool,
    }
    let row = |icon: Glyph, label: &'static str, act: DataAct| Row {
        icon,
        label,
        keys: None,
        act,
        able: true,
    };
    let keyed = |action: Action, row: Row| Row {
        keys: Some(app.keymap.chord(action).caps()),
        ..row
    };
    let data = data_on_screen(app);
    let groups = match menu.of {
        MenuOf::Cell(_) => vec![
            vec![keyed(
                Action::CopySelection,
                row(Glyph::Copy, tr!("Copy"), DataAct::Copy),
            )],
            vec![
                row(Glyph::PickRow, tr!("Select Row"), DataAct::SelectRow),
                row(
                    Glyph::PickColumn,
                    tr!("Select Column"),
                    DataAct::SelectColumn,
                ),
                keyed(
                    Action::SelectAll,
                    row(Glyph::PickAll, tr!("Select All"), DataAct::SelectAll),
                ),
            ],
        ],
        MenuOf::Column(_) => {
            let sorted = data
                .and_then(Data::table)
                .is_some_and(|sheet| sheet.sorted.is_some());
            vec![
                vec![
                    row(
                        Glyph::SortUp,
                        tr!("Sort Ascending"),
                        DataAct::Sort(Some(false)),
                    ),
                    row(
                        Glyph::SortDown,
                        tr!("Sort Descending"),
                        DataAct::Sort(Some(true)),
                    ),
                    Row {
                        able: sorted,
                        ..row(Glyph::Unsorted, tr!("Order in File"), DataAct::Sort(None))
                    },
                ],
                vec![
                    row(
                        Glyph::PickColumn,
                        tr!("Select Column"),
                        DataAct::SelectColumn,
                    ),
                    row(Glyph::Copy, tr!("Copy Name"), DataAct::Copy),
                ],
            ]
        }
        MenuOf::Node(id) => {
            let holds = data
                .and_then(Data::tree)
                .is_some_and(|tree| tree.json.kind(id).holds() && tree.json.count(id) > 0);
            vec![
                vec![
                    keyed(
                        Action::CopySelection,
                        row(Glyph::Copy, tr!("Copy Value"), DataAct::Copy),
                    ),
                    // A line of many is the whole of its value: it has no
                    // path.
                    Row {
                        able: data
                            .and_then(Data::tree)
                            .is_some_and(|tree| !tree.json.path(id).is_empty()),
                        ..row(Glyph::Copy, tr!("Copy Path"), DataAct::CopyPath)
                    },
                ],
                vec![
                    Row {
                        able: holds,
                        ..row(
                            Glyph::ExpandAll,
                            tr!("Expand All"),
                            DataAct::OpenWithin(true),
                        )
                    },
                    Row {
                        able: holds,
                        ..row(
                            Glyph::CollapseAll,
                            tr!("Collapse All"),
                            DataAct::OpenWithin(false),
                        )
                    },
                ],
            ]
        }
    };
    let keys_w = |keys: &Option<String>| {
        keys.as_ref().map_or(0.0, |keys| {
            super::sheet::text_width(keys, ts::SMALL, crate::fonts::UI)
        })
    };
    let widths: Vec<(&str, f32)> = groups
        .iter()
        .flatten()
        .map(|row| (row.label, keys_w(&row.keys)))
        .collect();
    let width = super::toolbar::menu_w(super::overlays::MENU_W, &widths, &[]);
    let pane = menu.pane;
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    for (i, group) in groups.into_iter().enumerate() {
        if i > 0 {
            rows.push(super::toolbar::menu_separator());
        }
        for row in group {
            let keys = row.keys.map_or_else(slot, |keys| {
                text(keys)
                    .size(ts::SMALL)
                    .color(theme::dim())
                    .wrapping(Wrapping::None)
                    .into()
            });
            rows.push(super::toolbar::context_item(
                row.icon,
                row.label.to_string(),
                keys,
                row.able.then_some(Message::Editor(EditorMsg::Data(
                    pane,
                    DataMsg::Act(row.act),
                ))),
            ));
        }
    }
    let panel = container(Column::with_children(rows).spacing(super::toolbar::MENU_ROW_SPACING))
        .width(Length::Fixed(width))
        .padding(super::toolbar::MENU_PAD)
        .style(theme::modal_panel);
    let placed = Anchored::new(
        opaque(panel),
        iced::Point::new(menu.x, menu.y),
        Anchoring::Corner,
    );
    let close = Message::Editor(EditorMsg::Data(pane, DataMsg::MenuClosed));
    super::MenuBackdrop::new(mouse_area(placed).on_press(close.clone()), close).into()
}

/// What the status bar says of the data in view: what is picked, how much
/// of it there is, and — with no text to be the size of — how large the
/// file. Each with the widest it is as the reader goes about: what stands
/// after it stays where it is.
pub(crate) fn data_facts(v: &Viewer, data: &Data) -> Vec<(String, String)> {
    let still = |said: String| (said.clone(), said);
    let mut facts = Vec::new();
    if let Some(sheet) = data.table() {
        if let Some(sum) = sheet.sum() {
            let average = rounded(sum.sum / sum.count as f64);
            facts.push(still(tr!("Average {n}", n = average)));
            facts.push(still(tr!("Sum {n}", n = rounded(sum.sum))));
        }
        if let Some(pick) = sheet.pick {
            let (rows, columns) = pick.area();
            facts.push(match pick.is_one() {
                true => {
                    let last = (sheet.rows() - 1, sheet.columns() - 1);
                    let widest = super::steady::widest_figure(&sheet.place(last));
                    (sheet.place(pick.head), widest)
                }
                false => still(format!(
                    "{} × {}",
                    thousands(rows.len()),
                    thousands(columns.len())
                )),
            });
        }
        facts.push(still(size_of(sheet)));
    } else if let Some(tree) = data.tree() {
        if let Some(id) = tree.pick.filter(|&id| !tree.json.path(id).is_empty()) {
            // Where it is in the file: its end, where there is no room for
            // the whole.
            facts.push(still(super::steady::elide_start(
                &tree.json.path(id),
                ts::SMALL,
                crate::fonts::UI,
                PATH_MOST,
            )));
        }
        if tree.json.is_lines() {
            let lines = thousands(tree.json.count(clew_core::jsontree::ROOT));
            facts.push(still(match tree.whole {
                true => rows_said(&lines),
                false => tr!("First {n} rows", n = lines),
            }));
        }
    }
    if let Some(media) = &v.media {
        facts.push(still(super::explain_view::human_size(media.size)));
    }
    facts
}

/// The most of the bar the path to a value takes.
const PATH_MOST: f32 = 420.0;

fn rows_said(rows: &str) -> String {
    match rows {
        "1" => tr!("1 row").to_string(),
        rows => tr!("{n} rows", n = rows),
    }
}

/// How many rows and columns there are — or, of one cut short, are here.
fn size_of(sheet: &Sheet) -> String {
    let rows = thousands(sheet.rows());
    let columns = match sheet.columns() {
        1 => tr!("1 column").to_string(),
        // No more than these are read.
        n if n >= clew_core::tables::MAX_COLUMNS => {
            tr!("First {n} columns", n = thousands(n))
        }
        n => tr!("{n} columns", n = thousands(n)),
    };
    let rows = match (sheet.table.whole, sheet.table.total) {
        (true, _) => rows_said(&rows),
        (false, Some(total)) => tr!(
            "First {n} of {total} rows",
            n = rows,
            total = thousands(total as usize)
        ),
        (false, None) => tr!("First {n} rows", n = rows),
    };
    format!("{rows}, {columns}")
}

/// A number as it is read: to six places, and none of them for nothing.
fn rounded(value: f64) -> String {
    if value.abs() >= 1e15 || (value != 0.0 && value.abs() < 1e-4) {
        return format!("{value:.4e}");
    }
    let written = format!("{:.6}", value.abs());
    let written = written.trim_end_matches('0').trim_end_matches('.');
    let (whole, part) = match written.split_once('.') {
        Some((whole, part)) => (whole, format!(".{part}")),
        None => (written, String::new()),
    };
    let whole = whole.parse::<usize>().map_or(whole.to_string(), thousands);
    let sign = if value < 0.0 && written != "0" {
        "-"
    } else {
        ""
    };
    format!("{sign}{whole}{part}")
}

/// How a data file may be shown, over it: a table or the text it is, one
/// press apart — or, of JSON, its tree too. `None` for what is only ever a
/// table.
pub(crate) fn form_switch<'a>(app: &App, v: &'a Viewer) -> Option<Element<'a, Message>> {
    let data = v.data.as_ref()?;
    let pane = app.proj.active;
    let show = move |form: Form| Message::Editor(EditorMsg::Data(pane, DataMsg::Show(form)));
    let forms: &[(Form, Glyph, &'static str)] = match data.origin {
        Origin::Rows
            if v.media.is_some() && !clew_core::tables::delimited::is_delimited(&v.abs) =>
        {
            return None;
        }
        Origin::Rows => &[
            (Form::Table, Glyph::Table, tr!("Table")),
            (Form::Source, Glyph::Note, tr!("Source")),
        ],
        _ => &[
            (Form::Tree, Glyph::Tree, tr!("Tree")),
            (Form::Table, Glyph::Table, tr!("Table")),
            (Form::Source, Glyph::Note, tr!("Source")),
        ],
    };
    let now = match v.show_source {
        true => Form::Source,
        false => data.form,
    };
    let able = |form: Form| match form {
        Form::Source => v.media.is_none(),
        form => data.has(form),
    };
    let segments: Vec<_> = forms
        .iter()
        .map(|&(form, glyph, label)| super::sheet::GlyphSegment {
            glyph,
            label,
            keys: None,
            chosen: form == now,
            press: able(form).then(|| show(form)),
        })
        .collect();
    Some(super::sheet::glyph_trough(
        segments,
        tooltip::Position::Bottom,
    ))
}

/// How many views [`form_switch`] offers of `v`.
pub(crate) fn form_count(v: &Viewer) -> usize {
    match &v.data {
        None => 0,
        Some(data) => match data.origin {
            Origin::Rows
                if v.media.is_some() && !clew_core::tables::delimited::is_delimited(&v.abs) =>
            {
                0
            }
            Origin::Rows => 2,
            _ => 3,
        },
    }
}

/// Whether a tree has something to open, and whether all of it is.
pub(crate) fn tree_opened(v: &Viewer) -> Option<(bool, bool)> {
    Some(v.shows_data()?.tree()?.all_open())
}
