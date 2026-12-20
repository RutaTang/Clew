//! A pane showing a data file ([`crate::editor::data`]): its table or its
//! tree, the sheets of a workbook along its foot, what a right-click in it
//! offers, and what is said of it in the status bar.

use super::datatable::DataTable;
use super::datatree::DataTree;
use super::*;
use crate::app::data::{DataAct, DataMenu, DataMsg, MenuOf};
use crate::editor::data::{Chart, Data, Drawing, Form, Origin, Sheet};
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
    if let Some(chart) = data.chart() {
        return chart_pane(app, pane, chart);
    }
    let table = data.table();
    if table.is_none() && data.tree().is_none() {
        // A database of no tables.
        return container(empty_state(Glyph::Table, tr!("No Tables"), "", None))
            .width(Fill)
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Center)
            .into();
    }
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
    // (Another file in the same room is told it too.)
    let measure = move |room: iced::Size| act(DataMsg::Room(room));
    let scroller = iced::widget::sensor(scroller)
        .key_ref(v.abs.as_path())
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
    let edge = match table {
        Some(_) => margin_edge(app),
        None => slot(),
    };
    iced::widget::row![column![scroller, sheets].width(Fill).height(Fill), edge].into()
}

/// The diagram a file is shown as.
fn chart_pane<'a>(app: &'a App, pane: usize, chart: &'a Chart) -> Element<'a, Message> {
    let drawn: Element<'a, Message> = match &chart.drawing {
        Drawing::Cards(map) => super::schema::file_diagram(app, pane, chart, map),
        Drawing::Mermaid { key, before, .. } => {
            let svgs = &app.proj.explain.svgs;
            let drawn = svgs.get(key).or_else(|| svgs.get(before.as_ref()?));
            match drawn {
                Some(drawn) => super::drawing::drawing(drawn, chart.fitted),
                None => space().into(),
            }
        }
    };
    // Each its own: a diagram, the rows and the tree.
    let drawn = iced::widget::keyed_column([(u64::MAX - 1, drawn)])
        .width(Fill)
        .height(Fill);
    iced::widget::row![drawn, margin_edge(app)].into()
}

/// What ends a view at a line against the margin: cut where the card
/// beside it began, it read as running under it.
fn margin_edge(app: &App) -> Element<'_, Message> {
    match right_panel_shown(app) {
        true => super::chrome::down_rule(),
        false => slot(),
    }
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
    let sheet = data.and_then(Data::table);
    let groups = match menu.of {
        MenuOf::Cell(spot) => vec![
            {
                let copy = keyed(
                    Action::CopySelection,
                    row(Glyph::Copy, tr!("Copy"), DataAct::Copy),
                );
                match sheet.and_then(|sheet| sheet.keeps(spot)) {
                    Some(shown) => {
                        let label = match shown {
                            true => tr!("Hide Value"),
                            false => tr!("Show Value"),
                        };
                        vec![copy, row(Glyph::Hidden, label, DataAct::Reveal)]
                    }
                    None => vec![copy],
                }
            },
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
            let files = data.is_some_and(|data| data.origin == Origin::Archive);
            let copy = |label: &'static str| {
                keyed(
                    Action::CopySelection,
                    row(Glyph::Copy, label, DataAct::Copy),
                )
            };
            let copies = match files {
                // What is copied of a file is where it is.
                true => vec![copy(tr!("Copy Path"))],
                false => vec![
                    copy(tr!("Copy Value")),
                    // A line of many is the whole of its value: it has no
                    // path.
                    Row {
                        able: data
                            .and_then(Data::tree)
                            .is_some_and(|tree| !tree.json.path(id).is_empty()),
                        ..row(Glyph::Copy, tr!("Copy Path"), DataAct::CopyPath)
                    },
                ],
            };
            vec![
                copies,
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
            let said = |value: f64| match sum.sizes {
                true => super::explain_view::human_size(value as u64),
                false => rounded(value),
            };
            let average = said(sum.sum / sum.count as f64);
            facts.push(still(tr!("Average {n}", n = average)));
            facts.push(still(tr!("Sum {n}", n = said(sum.sum))));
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
        // The end of a log too long to be read whole.
        (false, Some(total)) if sheet.table.numbers.first().is_some_and(|&n| n > 1) => tr!(
            "Last {n} of {total} rows",
            n = rows,
            total = thousands(total as usize)
        ),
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
/// press apart — or its tree, or its diagram. `None` for what is only ever
/// shown one way.
pub(crate) fn form_switch<'a>(app: &App, v: &'a Viewer) -> Option<Element<'a, Message>> {
    let data = v.data.as_ref()?;
    let pane = app.proj.active;
    let show = move |form: Form| Message::Editor(EditorMsg::Data(pane, DataMsg::Show(form)));
    let now = match v.shows_data() {
        Some(data) => data.form,
        None => Form::Source,
    };
    let able = |form: Form| match form {
        Form::Source => v.media.is_none(),
        form => data.has(form),
    };
    let segments: Vec<_> = forms_of(v)
        .iter()
        .map(|&form| {
            let (glyph, label) = match form {
                Form::Diagram => (Glyph::Diagram, tr!("Diagram")),
                Form::Table => (Glyph::Table, tr!("Table")),
                Form::Tree => (Glyph::Tree, tr!("Tree")),
                Form::Source => (Glyph::Code, tr!("Source")),
            };
            super::sheet::GlyphSegment {
                glyph,
                label,
                keys: None,
                chosen: form == now,
                press: able(form).then(|| show(form)),
            }
        })
        .collect();
    (!segments.is_empty()).then(|| super::sheet::glyph_trough(segments, tooltip::Position::Bottom))
}

/// The ways `v`'s file may be shown, as they are offered: none of one that
/// is only ever a table — a workbook, whose text nobody reads.
fn forms_of(v: &Viewer) -> &'static [Form] {
    match &v.data {
        Some(data) if data.origin == Origin::Rows && v.media.is_some() => {
            let inner = clew_core::tables::archive::inner_name(&v.abs);
            let path = inner.as_deref().unwrap_or(&v.abs);
            match clew_core::tables::delimited::is_delimited(path) {
                true => data.forms(),
                false => &[],
            }
        }
        Some(data) => data.forms(),
        None => &[],
    }
}

/// How many views [`form_switch`] offers of `v`.
pub(crate) fn form_count(v: &Viewer) -> usize {
    forms_of(v).len()
}

/// The tool that is a view's own, beside the choice of view: a tree's
/// values opened all at once, or closed; hidden values shown; the whole of
/// a diagram in view.
pub(crate) struct OwnTool {
    pub glyph: Glyph,
    pub label: &'static str,
    /// It does nothing now, and is faded.
    pub idle: bool,
    pub lit: bool,
    pub act: DataMsg,
}

pub(crate) fn own_tool(v: &Viewer) -> Option<OwnTool> {
    let data = v.shows_data()?;
    if let Some(tree) = data.tree() {
        let (any, all) = tree.all_open();
        return Some(OwnTool {
            glyph: match all {
                true => Glyph::CollapseAll,
                false => Glyph::ExpandAll,
            },
            label: match all {
                true => tr!("Collapse All"),
                false => tr!("Expand All"),
            },
            idle: !any,
            lit: false,
            act: DataMsg::OpenAll(!all),
        });
    }
    if let Some(sheet) = data.table() {
        let all = sheet.all_shown()?;
        return Some(OwnTool {
            glyph: Glyph::Hidden,
            label: match all {
                true => tr!("Hide Values"),
                false => tr!("Show Values"),
            },
            idle: false,
            lit: all,
            act: DataMsg::RevealAll(!all),
        });
    }
    data.chart().map(|_| OwnTool {
        glyph: Glyph::Recenter,
        label: tr!("Fit to View"),
        idle: false,
        lit: false,
        act: DataMsg::FitDiagram,
    })
}
