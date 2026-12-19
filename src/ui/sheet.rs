//! The code's sheet: the reading surface, raised off the window's chrome.
//!
//! Everything about the open file lives on it — its header (the file's name
//! and folder, the tools that act on it, the reading trail that led here),
//! the panes, the reading panel beside them, and the debugger's panel under
//! them — so the chrome around it (the sidebar, the top bar, the tool strip,
//! the status bar) holds only what is about the whole project.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

use crate::app::documents::sync::Synced;
use crate::keymap::Action;

/// Room kept between the sheet and the tool strip. Under it there is none:
/// it runs down to the status bar.
pub(crate) const SHEET_GAP: f32 = 8.0;
/// Height of the sheet header's first row (the file's name and its tools):
/// its controls 28 high, with 14 over them and 6 under.
pub(crate) const SHEET_HEADER_ROW_H: f32 = 48.0;
const HEADER_ROW_PAD: Padding = Padding {
    top: 14.0,
    right: 0.0,
    bottom: 6.0,
    left: 0.0,
};
/// Height of the header's trail row: the trail 22 high, with 12 under it.
pub(crate) const TRAIL_ROW_H: f32 = 34.0;
/// Height of a stop of the trail, a button.
const TRAIL_STOP_H: f32 = 22.0;
/// Height of the controls of the header's first row: the title's line and
/// the tools, each a button.
const HEADER_CONTROL_H: f32 = 28.0;
/// How many stops of the reading trail the header shows, the current last.
const TRAIL_STOPS: usize = 4;

/// Height of the sheet's header as drawn now: its first row, the trail row
/// and the rule under them — or nothing, with no file on the sheet. The
/// trail row stands from the first file on, one stop long until there is a
/// way back: it came with the first jump, and moved the code down a row.
pub(crate) fn sheet_header_height(app: &App) -> f32 {
    if !header_shows(app) {
        return 0.0;
    }
    SHEET_HEADER_ROW_H + TRAIL_ROW_H + 1.0
}

/// Width of `content` set at `size` in `font`, as a text widget lays it
/// out — so what follows a run of text can be placed exactly.
pub(crate) fn text_width(content: &str, size: f32, font: iced::Font) -> f32 {
    use iced::advanced::text::{self, paragraph::Plain};
    let paragraph = Plain::<<iced::Renderer as text::Renderer>::Paragraph>::new(text::Text {
        content: content.to_string(),
        bounds: iced::Size::INFINITE,
        size: size.into(),
        line_height: text::LineHeight::default(),
        font,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: text::Wrapping::None,
    });
    paragraph.min_bounds().width
}

/// How tall `content` is set at `size` in `font`, wrapped at words to
/// `width`.
pub(crate) fn text_height(content: &str, size: f32, font: iced::Font, width: f32) -> f32 {
    text_height_spaced(
        content,
        size,
        iced::widget::text::LineHeight::default(),
        font,
        width,
    )
}

/// [`text_height`] with its lines set `line_height` apart.
pub(crate) fn text_height_spaced(
    content: &str,
    size: f32,
    line_height: iced::widget::text::LineHeight,
    font: iced::Font,
    width: f32,
) -> f32 {
    use iced::advanced::text::{self, paragraph::Plain};
    let paragraph = Plain::<<iced::Renderer as text::Renderer>::Paragraph>::new(text::Text {
        content: content.to_string(),
        bounds: iced::Size::new(width.max(1.0), f32::INFINITY),
        size: size.into(),
        line_height,
        font,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::default(),
        wrapping: text::Wrapping::Word,
    });
    paragraph.min_bounds().height
}

/// Right edge of the sheet's content, in window coordinates: its border is
/// inside the gap before the tool strip.
pub(crate) fn sheet_content_right(window_width: f32) -> f32 {
    window_width - STRIP_W - SHEET_GAP - 1.0
}

/// How wide the margin is with the middle of its divider at `x` (the
/// divider lies over the margin's edge).
pub(crate) fn margin_width_at(window_width: f32, x: f32) -> f32 {
    sheet_content_right(window_width) - (x - crate::resize::THICKNESS / 2.0)
}

/// The sheet's content's width: what the code and the margin share.
pub(crate) fn sheet_room(app: &App) -> f32 {
    sheet_content_right(app.window_width) - sheet_content_left(app)
}

/// Right edge of the header's file row, in window coordinates: the sheet's
/// content, less the margin's tabs beside it.
fn header_right(app: &App) -> f32 {
    let tabs = if super::panes::right_panel_shown(app) {
        super::panes::margin_w(app)
    } else if margin_toggle_alone(app) {
        // The margin hidden: its toggle, kept where it was.
        MARGIN_TOGGLE_W + MARGIN_TABS_PAD_RIGHT
    } else {
        0.0
    };
    sheet_content_right(app.window_width) - tabs
}

/// Whether the margin's toggle stands at the header's end with no margin
/// under it: the margin hidden, or with no place to be shown beside this
/// file ([`margin_has_no_place`]).
fn margin_toggle_alone(app: &App) -> bool {
    !super::panes::right_panel_shown(app)
        && (super::panes::right_panel_fits(app) || margin_has_no_place(app))
}

/// Whether the margin has no place beside the open file now: the code
/// split in two, or a window too narrow for both. Its toggle stays,
/// faded, and says no more than its name.
pub(crate) fn margin_has_no_place(app: &App) -> bool {
    app.active_viewer().is_some()
        && super::docs_stats::pane_cover(app).is_none()
        && (app.proj.split || app.window_width < super::panes::RIGHT_PANEL_MIN_WINDOW_W)
}

/// The margin's toggle's width, and the room right of it and left of the
/// tabs: the notes' own, so the tabs start over where the notes start and
/// the toggle ends over where they end (they stood 9 points in from the
/// notes' left and 5 short of their right).
const MARGIN_TOGGLE_W: f32 = FILE_TOOL_W;
const MARGIN_TABS_PAD_RIGHT: f32 = super::panes::NOTE_INSET_RIGHT;
const MARGIN_TABS_PAD_LEFT: f32 = super::panes::NOTE_INSET_LEFT;

/// Where the margin's toggle is drawn, in window coordinates: at the
/// header's right end, the margin shown or hidden.
#[cfg(test)]
pub(crate) fn margin_toggle_rect(app: &App) -> iced::Rectangle {
    iced::Rectangle {
        x: sheet_content_right(app.window_width) - MARGIN_TABS_PAD_RIGHT - MARGIN_TOGGLE_W,
        y: body_top(app) + 1.0 + HEADER_ROW_PAD.top,
        width: MARGIN_TOGGLE_W,
        height: HEADER_CONTROL_H,
    }
}

/// Left edge of the sheet's content, in window coordinates.
pub(crate) fn sheet_content_left(app: &App) -> f32 {
    // The sidebar's divider lies over it, taking no room of its own.
    let sidebar = if app.show_left_sidebar {
        app.sidebar_width
    } else {
        0.0
    };
    sidebar + 1.0
}

/// The open file's name and folder, as the header shows them.
fn title_parts(v: &Viewer) -> (String, String) {
    match v.rel.rsplit_once('/') {
        Some((folder, name)) => (
            crate::highlight::in_order(name).into_owned(),
            crate::highlight::in_order(folder).into_owned(),
        ),
        None => (
            crate::highlight::in_order(&v.rel).into_owned(),
            String::new(),
        ),
    }
}

/// The least room the file's folder is shown in, cut short from its start:
/// its width, up to this. With less, it gives way whole — before the
/// header's tools give up their words, which at 1100 px went to glyphs
/// alone for a folder's sake; and rather than as a stub ("…op").
const FOLDER_MIN_W: f32 = 96.0;

/// Width of the header's tools, Explain through View: their glyphs, their
/// names in their tooltips. The row's actions as glyphs, the margin's views
/// as glyphs with the shown one named: as nine words in a line, they read
/// as one group, and they changed form with the length of a file's name.
fn file_tools_w() -> f32 {
    4.0 * FILE_TOOL_W + TOOLS_RULE_W + view_button_w() + 5.0 * TOOLS_SPACING
}

/// The room the header's tools leave the open file's name and folder, `own`
/// of them this file's ([`own_tools`]).
fn title_room(app: &App, own: f32) -> f32 {
    header_right(app)
        - HEADER_PAD_RIGHT
        - (sheet_content_left(app) + HEADER_PAD_X)
        - TITLE_GAP / 2.0
        - file_tools_w()
        - own
}

/// The open file's `folder` as it is shown after its `name` in the `room`
/// there is for both: whole, cut short from its start ("…/tests"), or not
/// at all when even "…" has no room.
fn folder_shown(name: &str, folder: &str, room: f32) -> String {
    if folder.is_empty() {
        return String::new();
    }
    let name = text_width(name, ts::EMPHASIS, TITLE_FONT);
    let room = room - name - TITLE_SPACING - TITLE_GAP / 2.0;
    let whole = text_width(folder, ts::BODY, crate::fonts::UI);
    if room < whole.min(FOLDER_MIN_W) {
        return String::new();
    }
    super::steady::elide_start(folder, ts::BODY, crate::fonts::UI, room)
}

/// The room between the name and its folder.
const TITLE_SPACING: f32 = 8.0;

/// "Show in Finder", as this system names its file manager.
pub(crate) fn reveal_label() -> &'static str {
    if cfg!(target_os = "macos") {
        tr!("Show in Finder")
    } else if cfg!(windows) {
        tr!("Show in Explorer")
    } else {
        tr!("Show in File Manager")
    }
}

/// The face of the file's name over the sheet: a title's.
const TITLE_FONT: iced::Font = crate::fonts::titled(crate::fonts::UI_SEMIBOLD);

/// Inner padding across a header tool, its glyph's size, and its width.
const FILE_TOOL_PAD_X: f32 = 9.0;
const FILE_TOOL_GLYPH: f32 = 14.0;
const FILE_TOOL_W: f32 = 2.0 * FILE_TOOL_PAD_X + FILE_TOOL_GLYPH;
/// Gaps between the header's tools, and between its title and them.
const TOOLS_SPACING: f32 = 2.0;
const TITLE_GAP: f32 = 10.0;
/// The rule before the View menu: a hairline with room either side.
const TOOLS_RULE_W: f32 = 9.0;
/// Padding along the header's row: 20 before the title, 16 after the
/// tools, as the design has it.
const HEADER_PAD_X: f32 = 20.0;
const HEADER_PAD_RIGHT: f32 = 16.0;

/// Width of the View menu's button: its eye and its chevron.
fn view_button_w() -> f32 {
    VIEW_PAD.x() + 14.0 + 6.0 + VIEW_CHEVRON
}

/// The View menu's button: the design's 9 before what it holds, 8 after,
/// and the chevron it ends with.
const VIEW_PAD: Padding = Padding {
    top: 0.0,
    right: 8.0,
    bottom: 0.0,
    left: 9.0,
};
const VIEW_CHEVRON: f32 = 10.0;

/// Where the header's file tools are drawn (Explain through View), in
/// window coordinates — at the header's right end, as the header lays them
/// out: a title too long for the room left is cut, not the tools (whose
/// words are longer in some languages than in English); `None` while the
/// header is not drawn.
pub(crate) fn file_tools_rect(app: &App) -> Option<iced::Rectangle> {
    if !header_shows(app) {
        return None;
    }
    let row_left = sheet_content_left(app) + HEADER_PAD_X;
    let width = file_tools_w();
    let x = (header_right(app) - HEADER_PAD_RIGHT - width).max(row_left);
    Some(iced::Rectangle {
        x,
        y: body_top(app) + 1.0,
        width,
        height: SHEET_HEADER_ROW_H,
    })
}

/// Where the header's `nth` tool is drawn — Explain, Skim, Diff, Time
/// Travel — in window coordinates: a glyph's place, for what finds it
/// with no words to find it by.
#[cfg(test)]
pub(crate) fn file_tool_rect(app: &App, nth: usize) -> Option<iced::Rectangle> {
    let tools = file_tools_rect(app)?;
    Some(iced::Rectangle {
        x: tools.x + nth as f32 * (FILE_TOOL_W + TOOLS_SPACING),
        width: FILE_TOOL_W,
        ..tools
    })
}

/// Where the tool of the file's own is drawn that stands `before` the ones
/// every file has, 0 the next to them: [`own_tools`], from the last.
#[cfg(test)]
pub(crate) fn own_tool_rect(app: &App, before: usize) -> Option<iced::Rectangle> {
    let tools = file_tools_rect(app)?;
    let own = own_tools(app, app.active_viewer()?);
    let nth = own.len().checked_sub(before + 1)?;
    let wide: f32 = own[nth..].iter().map(|(_, w)| w + TOOLS_SPACING).sum();
    Some(iced::Rectangle {
        x: tools.x - wide,
        width: own[nth].1,
        ..tools
    })
}

/// Where the View menu's button is drawn, in window coordinates: the last
/// of the file tools.
pub(crate) fn view_button_rect(app: &App) -> Option<iced::Rectangle> {
    let tools = file_tools_rect(app)?;
    let w = view_button_w();
    Some(iced::Rectangle {
        x: tools.x + tools.width - w,
        width: w,
        ..tools
    })
}

/// Whether the header shows: a file is open, and no page covers the panes.
fn header_shows(app: &App) -> bool {
    app.active_viewer().is_some() && pane_cover(app).is_none()
}

/// Whether the header's trail row shows: the trail has led somewhere.
/// The sheet, framed in the chrome: its header, the panes with the reading
/// panel beside them, and the bottom (debugger) panel under them.
///
/// Every region sits in a slot that is always present, so the widget tree
/// keeps one shape however the panels come and go (see [`super::view`]).
pub(crate) fn sheet(app: &App) -> Element<'_, Message> {
    let header = if header_shows(app) {
        sheet_header(app)
    } else {
        slot()
    };
    // The dividers say where the pointer is in the window; the panels are
    // inside its frame.
    let frame = app.window_frame;
    // The reading panel: the cursor-following context, beside the code. The
    // two read as one surface, so the divider between them takes no room of
    // its own: it lies over the margin's edge, where nothing is written.
    let right: Element<'_, Message> = match right_panel(app) {
        Some(panel) => stack![
            panel,
            crate::resize::Divider::vertical(move |v| {
                Message::Window(WindowMsg::ResizeRight(v - frame))
            })
            .panel(crate::resize::Panel::Seamless),
        ]
        .into(),
        None => slot(),
    };
    // The debugger's panel docks under the code, keeping it visible above.
    let bottom: Element<'_, Message> = if app.show_bottom {
        column![
            crate::resize::Divider::horizontal(move |v| {
                Message::Window(WindowMsg::ResizeBottom(v - frame))
            })
            .panel(crate::resize::Panel::Within),
            container(bottom_panel(app)).height(Length::Fixed(app.bottom_shown_height())),
        ]
        .into()
    } else {
        slot()
    };
    let body = column![header, row![pane_area(app), right].height(Fill), bottom].height(Fill);
    container(
        container(body)
            .width(Fill)
            .height(Fill)
            .padding(1)
            .clip(true)
            .style(theme::sheet),
    )
    .padding(Padding {
        top: 0.0,
        right: SHEET_GAP,
        bottom: 0.0,
        left: 0.0,
    })
    .width(Fill)
    .height(Fill)
    .into()
}

/// What a tool of the sheet's header shows of itself.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    /// At rest.
    Off,
    /// Its view is the one on screen: lit.
    On,
    /// At work: its glyph turning.
    Busy,
    /// Nothing in this file for it to do: faded, and not pressed.
    Faded,
}

/// The frame `glyph` is drawn in over a file, to read as large as the
/// margin's toggle at the row's end. All alike from edge to edge, they did
/// not: that closed square fills its box, where an eye is a third less tall
/// and two nodes and the line between them leave theirs half empty. Part of
/// the way, not all of it: matched in full, the eye and Skim's line stood
/// the widest. The sparkle's points reach the grid's own edge, so it is
/// drawn under its size.
fn file_tool_frame(glyph: Glyph) -> [f32; 3] {
    let scale = match glyph {
        Glyph::Sparkle => 0.95,
        Glyph::Skim => 1.06,
        Glyph::Diff => 1.08,
        Glyph::TimeTravel => 1.04,
        Glyph::Eye => 1.14,
        Glyph::Sync => 1.1,
        Glyph::Code => 1.14,
        Glyph::ExpandAll | Glyph::CollapseAll => 1.2,
        Glyph::External | Glyph::Table => 1.08,
        _ => 1.0,
    };
    let side = 24.0 / scale;
    let from = (24.0 - side) / 2.0;
    [from, from, side]
}

/// A tool of the sheet's header: its glyph, named — with its shortcut —
/// where the pointer rests. Its name and no more: under it each said what
/// it does in a line of its own ("Fold Every Body to Its Signature"), read
/// once and in the way ever after.
fn file_tool<'a>(
    glyph: Glyph,
    label: &'a str,
    shows: Tool,
    shortcut: Option<String>,
    msg: Message,
) -> Element<'a, Message> {
    let on = shows == Tool::On;
    let able = shows != Tool::Faded;
    let tint = if on { theme::fg() } else { theme::fg_muted() };
    // What spends an AI call carries its mark in the accent, as everywhere.
    let ai = glyph == Glyph::Sparkle;
    let mark = if ai { theme::accent() } else { tint };
    let opacity = if able {
        1.0
    } else {
        super::toolbar::DISABLED_OPACITY
    };
    let frame = file_tool_frame(glyph);
    let drawn: Element<'a, Message> = if shows == Tool::Busy {
        let mark = glyph::handle_framed(glyph, mark, frame);
        super::meter::turning(mark, FILE_TOOL_GLYPH)
    } else {
        glyph::icon_framed_faded(glyph, mark, FILE_TOOL_GLYPH, frame, opacity)
    };
    let mut face = button(
        container(drawn)
            .height(Length::Fixed(HEADER_CONTROL_H))
            .align_y(iced::Center),
    )
    .style(theme::icon_button(on))
    .padding([0.0, FILE_TOOL_PAD_X]);
    if able {
        face = face.on_press(super::heard::said(label, msg));
    }
    // Its name where the pointer rests, with its shortcut — which a tool
    // that can do nothing now does not answer to.
    let keys = shortcut.filter(|_| able);
    tip_at(face, label, keys, tooltip::Position::Bottom)
}

/// The tools this file has and another may not, each with its width: the
/// ways on from one that is no text, what the view it is in has of its own,
/// how it is shown, and whether its PDF keeps with it. They stand before
/// the tools every file has, which so stay where they are from file to file;
/// what comes and goes with a press comes first, so nothing moves under the
/// pointer; and last is the one a document's source and its PDF both have,
/// at one place over either.
fn own_tools<'a>(app: &'a App, v: &'a Viewer) -> Vec<(Element<'a, Message>, f32)> {
    let pane = app.proj.active;
    let tool = |glyph, label, shows, msg| (file_tool(glyph, label, shows, None, msg), FILE_TOOL_W);
    let mut tools = Vec::new();
    // A file that is no text has two ways on from it, a press away each:
    // the application the system keeps for its kind — a picture's editor,
    // a PDF's reader, a spreadsheet's own program — and where it is kept.
    // Faded for a project on another computer, whose files are not on
    // this one; and the first for a file whose opening would run it.
    if let Some(media) = &v.media {
        let faded = |off: bool| if off { Tool::Faded } else { Tool::Off };
        let remote = app.connection.is_remote();
        tools.push(tool(
            Glyph::AppWindow,
            tr!("Open in Default App"),
            faded(remote || !media.opens),
            Message::Editor(EditorMsg::OpenInApp(v.abs.clone())),
        ));
        tools.push(tool(
            Glyph::External,
            reveal_label(),
            faded(remote),
            Message::Editor(EditorMsg::RevealFile(v.abs.clone())),
        ));
    }
    // A tree's values opened all at once, or closed, beside the choice of
    // how it is read; with none to open it stays, faded.
    if let Some(own) = super::data::own_tool(v) {
        tools.push(tool(
            own.glyph,
            own.label,
            match (own.idle, own.lit) {
                (true, _) => Tool::Faded,
                (false, true) => Tool::On,
                (false, false) => Tool::Off,
            },
            Message::Editor(EditorMsg::Data(pane, own.act)),
        ));
    }
    // A notebook read as its cells: every cell's output unfolded or folded
    // at once, beside the choice of how it is read — reading results and
    // reading code are different modes, and neither should cost a click a
    // cell. (A band under the header held it in words, after a count of
    // the cells.) With no output to unfold it stays, faded.
    if let Some((any, all)) = super::notebook::outputs_unfolded(v) {
        tools.push(tool(
            Glyph::ExpandAll,
            match all {
                true => tr!("Collapse All Outputs"),
                false => tr!("Expand All Outputs"),
            },
            match (any, all) {
                (false, _) => Tool::Faded,
                (true, true) => Tool::On,
                (true, false) => Tool::Off,
            },
            Message::Editor(EditorMsg::NbExpandAll { pane, expand: !all }),
        ));
    }
    // How it is shown: as what it holds, or as its text — a markdown file or
    // a document as its page, a notebook as its cells (or as one script, its
    // code read as any file's is: hover, go to definition, its server's
    // warnings). The glyph says where a press goes; it said so in a word too,
    // beside the file's name.
    if let Some(forms) = super::data::form_switch(app, v) {
        let count = super::data::form_count(v) as f32;
        let wide = count * (FILE_TOOL_W + TROUGH_GAP) - TROUGH_GAP + 2.0 * MARGIN_TABS_TROUGH_PAD;
        tools.push((forms, wide));
    }
    if v.md.is_some() || v.notebook.is_some() || v.has_page_made() {
        let (glyph, label) = match (v.notebook.is_some(), v.show_source) {
            (false, true) => (Glyph::OpenBook, tr!("Rendered")),
            (false, false) => (Glyph::Code, tr!("Source")),
            (true, true) => (Glyph::OpenBook, tr!("Cells")),
            (true, false) => (Glyph::Code, tr!("Script")),
        };
        // (A file of commands alone has no page: faded.)
        let idle = v.show_source && v.has_page_made() && app.has_no_page(v);
        let shows = if idle { Tool::Faded } else { Tool::Off };
        let turn = Message::Editor(EditorMsg::ToggleMarkdownSource(pane));
        tools.push(tool(glyph, label, shows, turn));
    }
    // A document's source and the PDF made of it, kept at one place: over
    // both, and over one of them alone, where it brings the other.
    if let Some(synced) = app.synced() {
        tools.push(tool(
            Glyph::Sync,
            tr!("Sync Code and PDF"),
            match synced {
                Synced::On => Tool::On,
                Synced::Off => Tool::Off,
                Synced::NoPdf => Tool::Faded,
            },
            Message::Editor(EditorMsg::Sync(SyncMsg::Toggle)),
        ));
    }
    tools
}

/// The margin's tabs — a Lean file's Goals, Explanations, Calls, History —
/// in the header, over the margin they switch: each its glyph, named in its
/// tooltip, the one shown filled, as a segmented control's chosen segment
/// is. Picking one shows its view below; the tab says no more than that it
/// is the one shown, as the header's tools beside it say only their glyphs.
/// Each is a header tool's size, so the tools and the tabs read as one
/// row, their glyphs on one line (the tabs stood 26 high to the tools' 28,
/// a pixel above them) — and a little further apart than the tools
/// ([`TROUGH_GAP`]).
pub(crate) fn margin_tabs(app: &App) -> Element<'_, Message> {
    use crate::MarginTab;
    // A Lean file's goals last, in a slot of their own: first, they moved
    // every other tab one place along whenever a Lean file was open.
    let goals = app
        .reading_lean()
        .then_some((Glyph::Turnstile, tr!("Goals"), MarginTab::Goals));
    // Each named where the pointer rests, and no more: under its name each
    // said what it shows ("Explanations of this code, shown beside it").
    let tabs: Vec<(Glyph, &'static str, MarginTab)> = [
        (Glyph::Explanations, tr!("Explanations"), MarginTab::Notes),
        (Glyph::Network, tr!("Calls"), MarginTab::Calls),
        (Glyph::Branch, tr!("History"), MarginTab::History),
    ]
    .into_iter()
    .chain(goals)
    .collect();
    let shown = app.margin_tab_shown();
    let tabs = glyph_trough(
        tabs.into_iter().map(|(glyph, label, this)| GlyphSegment {
            glyph,
            label,
            keys: None,
            chosen: shown == this,
            press: Some(Message::Window(WindowMsg::MarginTabPicked(this))),
        }),
        tooltip::Position::Bottom,
    );
    row![tabs, space().width(Fill), margin_toggle(app)]
        .spacing(TOOLS_SPACING)
        .align_y(iced::Center)
        .into()
}

/// One choice of a [`glyph_trough`]: its glyph, its name, and the keys
/// that pick it where it has some. Where `press` is `None` it cannot be
/// picked now: it stays, faded.
pub(crate) struct GlyphSegment<'a> {
    pub glyph: Glyph,
    pub label: &'a str,
    pub keys: Option<String>,
    pub chosen: bool,
    pub press: Option<Message>,
}

/// A few views picked between by their glyphs: the margin's, and the
/// bottom panel's two kinds. Each says its name and what it shows where
/// the pointer rests, as the tools beside it say theirs. In a trough, as
/// the sidebar's views are: the chosen one's raised face alone was white
/// on the light header's white, and read as none chosen. The trough as
/// tall as the tools beside it, so their glyphs stay on one line. One
/// that can do nothing now stays, faded, and says why.
pub(crate) fn glyph_trough<'a>(
    segments: impl IntoIterator<Item = GlyphSegment<'a>>,
    tips: tooltip::Position,
) -> Element<'a, Message> {
    let segment = |s: GlyphSegment<'a>| -> Element<'a, Message> {
        let tint = if s.chosen {
            theme::fg()
        } else {
            theme::fg_muted()
        };
        let off = super::toolbar::DISABLED_OPACITY;
        let opacity = if s.press.is_some() { 1.0 } else { off };
        let frame = file_tool_frame(s.glyph);
        let mark = glyph::icon_framed_faded(s.glyph, tint, FILE_TOOL_GLYPH, frame, opacity);
        let face = button(
            container(mark)
                .height(Length::Fixed(
                    HEADER_CONTROL_H - 2.0 * MARGIN_TABS_TROUGH_PAD,
                ))
                .align_y(iced::Center),
        )
        .padding([0.0, FILE_TOOL_PAD_X]);
        let face = match s.press {
            Some(press) => face
                .style(theme::segment(s.chosen))
                .on_press(super::heard::said(s.label, press)),
            None => face.style(theme::segment_off(s.chosen, off)),
        };
        super::toolbar::tip_at(face, s.label, s.keys, tips)
    };
    container(
        iced::widget::Row::with_children(segments.into_iter().map(segment)).spacing(TROUGH_GAP),
    )
    .padding(MARGIN_TABS_TROUGH_PAD)
    .style(theme::trough)
    .into()
}

/// How far the margin's tabs stand in their trough, as the sidebar's views
/// stand in theirs.
const MARGIN_TABS_TROUGH_PAD: f32 = 2.0;
/// The gap between a trough's glyphs: a little more than the header's
/// tools keep ([`TOOLS_SPACING`]), where they stood too near each other.
const TROUGH_GAP: f32 = 4.0;

/// The margin's own way to be hidden, at its header's right end — and, at
/// the same place while it is hidden, the way to bring it back: the one
/// switch for it on screen. With no place for the margin (a split, a
/// narrow window) it stays, faded, and says what to do first where the
/// pointer rests.
pub(crate) fn margin_toggle(app: &App) -> Element<'_, Message> {
    let no_place = margin_has_no_place(app);
    let shown = app.show_right_panel && !no_place;
    let said = if shown {
        tr!("Hide the Margin")
    } else {
        tr!("Show the Margin")
    };
    // In its neighbours' grey, shown or hidden: brighter while hidden, it
    // looked a size over them.
    let tint = theme::fg_muted();
    let mark = match no_place {
        false => glyph::icon(Glyph::PanelRight, tint, FILE_TOOL_GLYPH),
        true => glyph::icon_faded(
            Glyph::PanelRight,
            tint,
            FILE_TOOL_GLYPH,
            super::toolbar::DISABLED_OPACITY,
        ),
    };
    let face = button(
        container(mark)
            .height(Length::Fixed(HEADER_CONTROL_H))
            .align_y(iced::Center),
    )
    .style(theme::icon_button(false))
    .padding([0.0, FILE_TOOL_PAD_X]);
    let face = match no_place {
        false => face.on_press(super::heard::said(
            said,
            Message::Window(WindowMsg::ToggleRightPanel),
        )),
        true => face,
    };
    super::toolbar::tip_at(face, said, None, tooltip::Position::Bottom)
}

/// A margin tab's width, a header tool's, and the gap between tabs.
#[cfg(test)]
pub(crate) const MARGIN_TAB_W: f32 = FILE_TOOL_W;
#[cfg(test)]
pub(crate) const MARGIN_TAB_GAP: f32 = TROUGH_GAP;

/// The sheet's header: the open file's name and folder; at its right end the
/// tools that act on it — its own ([`own_tools`]), then Explain, Skim, Diff,
/// Time Travel, and the View menu of reading aids; under them the reading
/// trail that led here; over the margin, its tabs.
fn sheet_header(app: &App) -> Element<'_, Message> {
    let Some(v) = app.active_viewer() else {
        return slot();
    };
    let caps = |action: Action| Some(app.keymap.chord(action).caps());
    let (name, folder) = title_parts(v);
    // The folder, in the room the name and the tools leave it — cut short
    // with "…" where it does not fit: the row clipped it mid-word ("test"
    // for "tests", in French, whose tools take more room).
    let own = own_tools(app, v);
    let own_w = own.iter().map(|(_, wide)| wide + TOOLS_SPACING).sum();
    let room = title_room(app, own_w);
    let name = super::steady::cut(&name, room, ts::EMPHASIS, TITLE_FONT);
    let folder = folder_shown(&name, &folder, room);
    // The design sets the name and its folder a line high (`line-height:
    // 1`).
    let mut title = row![ts::set_in_line(
        text(name)
            .font(TITLE_FONT)
            .color(theme::fg_bright())
            .wrapping(Wrapping::None),
        HEADER_CONTROL_H,
        ts::EMPHASIS,
        ts::INTER,
        ts::EMPHASIS,
    )]
    .spacing(TITLE_SPACING)
    .align_y(iced::Center);
    if !folder.is_empty() {
        title = title.push(ts::set_in_line(
            text(folder).color(theme::dim()).wrapping(Wrapping::None),
            HEADER_CONTROL_H,
            ts::BODY,
            ts::INTER,
            ts::BODY,
        ));
    }
    let time_travel = time_travel_on_screen(app).is_some();
    let diffing = app.proj.diff.as_ref().is_some_and(|d| d.abs == v.abs);
    let rule =
        container(super::chrome::upright_rule(16.0)).padding([0.0, (TOOLS_RULE_W - 1.0) / 2.0]);
    let view_face = row![
        glyph::icon_framed(
            Glyph::Eye,
            theme::fg_muted(),
            FILE_TOOL_GLYPH,
            file_tool_frame(Glyph::Eye),
        ),
        glyph::icon(Glyph::ChevronDown, theme::dim(), VIEW_CHEVRON),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let view_menu = button(
        container(view_face)
            .height(Length::Fixed(HEADER_CONTROL_H))
            .align_y(iced::Center),
    )
    .style(theme::icon_button(app.show_view_menu))
    .padding(VIEW_PAD)
    .on_press(super::heard::said(
        tr!("View"),
        Message::Window(WindowMsg::ToggleViewMenu),
    ));
    let view_menu = tip_at(view_menu, tr!("View"), None, tooltip::Position::Bottom);
    // The file's own note: shown — and, already shown, written again. A
    // press over a note on screen did nothing to see. One name in every
    // state, for what it explains: the file, not what is in it ("Explain"
    // alone left that open, and "Re-explain" over a shown note was a
    // second name for the one tool). While it is being written the
    // sparkle turns, and a press only shows where it will stand.
    let file_node = crate::explain::Node::File(v.abs.clone());
    let explain = &app.proj.explain;
    let explaining = explain.running && explain.pass_target.as_ref() == Some(&file_node);
    let again = !explaining
        && explain.cache.contains_key(&file_node)
        && explain.view.as_ref() == Some(&file_node)
        && app.margin_tab_shown() == crate::MarginTab::Notes
        && right_panel_shown(app);
    // Nothing in it to explain: none of it code Clew reads, or no line.
    let no_code = v.source.is_empty() || crate::highlight::detect(&v.abs).is_none();
    // Nothing changed since the last commit: nothing for Diff to show —
    // nor of a file that is no text, which has no lines to set side by side.
    let unchanged = !diffing
        && (v.media.is_some()
            || v.git
                .as_ref()
                .is_some_and(|g| g.status.iter().all(Option::is_none) && g.deleted_at.is_empty()));
    // A file no commit holds has no history to go back through; one that
    // is no text has no lines to read at each commit.
    let no_history = !time_travel
        && (v.media.is_some() || matches!(app.proj.git_status.get(&v.rel), Some('U' | 'A')));
    let lit = |on: bool, nothing: bool| match (on, nothing) {
        (true, _) => Tool::On,
        (false, true) => Tool::Faded,
        (false, false) => Tool::Off,
    };
    let tools = row![
        // The sparkle, as every control that spends an AI call has: with
        // lines for its mark, the one most likely to cost looked free.
        file_tool(
            Glyph::Sparkle,
            tr!("Explain File"),
            if explaining {
                Tool::Busy
            } else {
                lit(false, no_code)
            },
            None,
            Message::Explain(if explaining {
                ExplainMsg::Show(file_node)
            } else if again {
                ExplainMsg::ReexplainNode
            } else {
                ExplainMsg::Explain(file_node)
            }),
        ),
        // With no body to fold it stays, faded: pressed, it did nothing.
        {
            let skim = app.skim_state();
            file_tool(
                Glyph::Skim,
                tr!("Skim"),
                lit(skim == Some(true), skim.is_none()),
                None,
                Message::Editor(EditorMsg::SkimFile),
            )
        },
        // Faded with nothing to show: on an unchanged file, Diff replaced
        // the code with one line saying so.
        file_tool(
            Glyph::Diff,
            tr!("Diff"),
            lit(diffing, unchanged),
            caps(Action::ToggleDiff),
            Message::Editor(EditorMsg::ToggleDiff),
        ),
        // A toggle, as Diff is: pressed again while it is on, it leaves —
        // where only the Exit at the scrubber's end did.
        file_tool(
            Glyph::TimeTravel,
            tr!("Time Travel"),
            lit(time_travel, no_history),
            caps(Action::TimeTravel),
            if time_travel {
                Message::TimeTravel(TimeTravelMsg::Exit)
            } else {
                Message::TimeTravel(TimeTravelMsg::Start { symbol: false })
            },
        ),
        rule,
        view_menu,
    ]
    .spacing(TOOLS_SPACING)
    .align_y(iced::Center);
    // The tools at the row's right end, as the design has them: the room
    // the title leaves goes between the two.
    let own = iced::widget::Row::with_children(own.into_iter().map(|(tool, _)| tool))
        .spacing(TOOLS_SPACING)
        .align_y(iced::Center);
    let own = container(own).padding(Padding {
        right: if own_w > 0.0 { TOOLS_SPACING } else { 0.0 },
        ..Padding::ZERO
    });
    let first = container(
        row![
            container(title).width(Fill).clip(true),
            row![own, tools].align_y(iced::Center)
        ]
        .spacing(TITLE_GAP / 2.0)
        .align_y(iced::Center),
    )
    .width(Fill)
    .height(Length::Fixed(SHEET_HEADER_ROW_H))
    .align_y(iced::Center)
    .clip(true)
    .padding(Padding {
        left: HEADER_PAD_X,
        right: HEADER_PAD_RIGHT,
        ..HEADER_ROW_PAD
    });
    let trail = trail_row(app);
    // Over the margin, beside the divider, its tabs.
    let tabs: Element<'_, Message> = if right_panel(app).is_some() {
        // At the row's top, as the design has them: 14 down.
        container(margin_tabs(app))
            .width(Length::Fixed(super::panes::margin_w(app)))
            .height(Length::Fixed(SHEET_HEADER_ROW_H))
            .align_y(iced::Top)
            .padding(Padding {
                right: MARGIN_TABS_PAD_RIGHT,
                left: MARGIN_TABS_PAD_LEFT,
                ..HEADER_ROW_PAD
            })
            .into()
    } else if margin_toggle_alone(app) {
        // Hidden, the margin's toggle stays where it was, to bring it back.
        container(margin_toggle(app))
            .height(Length::Fixed(SHEET_HEADER_ROW_H))
            .align_y(iced::Top)
            .padding(Padding {
                right: MARGIN_TABS_PAD_RIGHT,
                left: 0.0,
                ..HEADER_ROW_PAD
            })
            .into()
    } else {
        slot()
    };
    column![row![column![first, trail].width(Fill), tabs], hairline()].into()
}

/// The reading trail's last stops, oldest first, the current last: where
/// the reader came from, each a click back to it; the file on the sheet
/// alone before there is a way back.
fn trail_row(app: &App) -> Element<'_, Message> {
    // Files found no longer there are left out of it.
    let stops = merged_stops(
        app.proj
            .history
            .recent_path(TRAIL_STOPS)
            .into_iter()
            .filter(|(_, loc, _)| !app.proj.gone_files.contains(&loc.path))
            .collect(),
        app.first_rows(),
    );
    let last = stops.len().saturating_sub(1);
    // Its icon says what the row is where the pointer rests: read as a
    // breadcrumb, "lib.rs › Frame" over another file was taken for that
    // file's path.
    let route = super::toolbar::tip_at(
        glyph::icon(Glyph::Route, theme::dim(), TRAIL_MARK),
        tr!("Reading Trail"),
        None,
        iced::widget::tooltip::Position::Bottom,
    );
    let mut line = row![route].spacing(6).align_y(iced::Center);
    // No visit recorded yet (a file restored, not gone to): the file on the
    // sheet is where the trail starts.
    if stops.is_empty()
        && let Some(v) = app.active_viewer()
    {
        let name = v
            .abs
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        line = line.push(
            container(ts::set_in(
                text(name)
                    .font(crate::fonts::in_control(crate::fonts::UI_MEDIUM))
                    .color(theme::fg())
                    .wrapping(Wrapping::None),
                TRAIL_STOP_H,
                ts::INTER,
                ts::BODY,
            ))
            .padding([0, 5]),
        );
    }
    // Where the reader is now: the function the caret is in, when it is in
    // one of the current stop's file's — or that file, the caret in it but
    // in no function: after Ctrl+Home the crumb still said "main():24". A
    // stop named for what is on its line (a type gone to) keeps its name
    // while the caret is on that line: it read "lib.rs", not "Point".
    let here = match (app.cursor_target(), stops.last()) {
        (Some(crate::explain::Node::Function { file, name, .. }), Some((_, loc, _)))
            if file == loc.path =>
        {
            Some(Some(name))
        }
        (_, Some((_, loc, label)))
            if app.active_viewer().is_some_and(|v| {
                v.abs == loc.path
                    && v.caret
                        .is_some_and(|(l0, _)| label.is_none() || loc.line != Some(l0 + 1))
            }) =>
        {
            Some(None)
        }
        _ => None,
    };
    // A function's stop reads as one — "discounts()" — so it is not taken
    // for the module of the same name ("discounts.py") beside it.
    let is_function = |path: &std::path::Path, name: &str| {
        app.proj
            .symbol_index_by_file
            .get(path)
            .is_some_and(|symbols| {
                symbols
                    .iter()
                    .any(|s| s.name == name && crate::outline::is_callable(&s.kind))
            })
    };
    // A stop recorded by its line, not at a definition, named by the
    // function it was in, where that is known: "discounts()" became
    // "pricing.py:20" once the reader left it.
    let around: Vec<Option<String>> = stops
        .iter()
        .map(|(_, loc, label)| match (label, loc.line) {
            // A function by construction: said as one, indexed or not.
            (None, Some(line)) => app
                .function_around(&loc.path, line)
                .map(|name| crate::app::explain::called_said(&loc.path, &name)),
            _ => None,
        })
        .collect();
    let stops: Vec<_> = stops
        .into_iter()
        .zip(&around)
        .map(|((id, loc, label), around)| (id, loc, label.or(around.as_deref())))
        .collect();
    let caret = app
        .active_viewer()
        .and_then(|v| v.caret)
        .map(|(l0, _)| l0 + 1);
    let mut names = trail_names(&stops, here, caret, is_function);
    let face = |current: bool| {
        crate::fonts::in_control(match current {
            true => crate::fonts::UI_MEDIUM,
            false => crate::fonts::UI,
        })
    };
    // The plugin's page the reader came here from, at the row's end.
    let back = app.proj.last_plugin_page.as_ref().map(|page| {
        let title = super::steady::cut(&page.view.title, 220.0, ts::BODY, crate::fonts::UI);
        tr!("Back to {page}", page = title)
    });
    // In a narrow window the oldest stops give way, then the name of the
    // last: the row ran on under the sheet's edge, and it was the file being
    // read that was cut.
    let wide = |name: &str, face| super::steady::width_of(name, ts::BODY, face) + 10.0;
    let for_back = back.as_ref().map_or(0.0, |label| {
        wide(label, crate::fonts::in_control(crate::fonts::UI)) + 15.0 + 12.0
    });
    let room = header_right(app)
        - sheet_content_left(app)
        - HEADER_PAD_X
        - TRAIL_PAD_RIGHT
        - (TRAIL_MARK + 6.0)
        - for_back;
    let mut first = 0;
    let mut taken: f32 = (0..names.len())
        .map(|i| wide(&names[i], face(i == last)) + 23.0)
        .sum::<f32>()
        - 23.0;
    while taken > room && first < last {
        taken -= wide(&names[first], face(false)) + 23.0;
        first += 1;
    }
    if let Some(name) = names.last_mut() {
        *name = super::steady::cut(name, room - 10.0, ts::BODY, face(true));
    }
    for (i, ((id, loc, _), name)) in stops.into_iter().zip(names).enumerate().skip(first) {
        if i > first {
            line = line.push(glyph::icon(Glyph::ChevronRight, theme::dim(), 11.0));
        }
        let current = i == last;
        line = line.push(
            button(ts::set_in(
                text(name.clone())
                    .font(face(current))
                    .color(if current {
                        theme::fg()
                    } else {
                        theme::fg_muted()
                    })
                    .wrapping(Wrapping::None),
                TRAIL_STOP_H,
                ts::INTER,
                ts::BODY,
            ))
            .style(theme::icon_button(false))
            .padding([0, 5])
            .on_press(super::heard::said(
                &name.to_string(),
                Message::Reading(ReadingMsg::HistoryJump {
                    id,
                    loc: loc.clone(),
                }),
            )),
        );
    }
    // The plugin's page, put away by the row they opened: the next row is a
    // click away, not another run.
    if let Some(label) = back {
        line = line.push(space().width(Fill)).push(
            button(
                row![
                    glyph::icon(Glyph::ChevronLeft, theme::accent(), 11.0),
                    ts::set_in(
                        text(label.clone())
                            .font(crate::fonts::in_control(crate::fonts::UI))
                            .color(theme::accent())
                            .wrapping(Wrapping::None),
                        TRAIL_STOP_H,
                        ts::INTER,
                        ts::BODY,
                    ),
                ]
                .spacing(4)
                .align_y(iced::Center),
            )
            .style(theme::icon_button(false))
            .padding([0, 5])
            .on_press(super::heard::said(
                &label,
                Message::Plugin(crate::app::plugins::PluginMsg::BackToPage),
            )),
        );
    }
    container(line)
        .height(Length::Fixed(TRAIL_ROW_H))
        .align_y(iced::Center)
        .padding(Padding {
            top: 0.0,
            right: TRAIL_PAD_RIGHT,
            bottom: 12.0,
            left: HEADER_PAD_X,
        })
        .into()
}

/// The size of the mark the trail's row begins with, and the room after its
/// end.
const TRAIL_MARK: f32 = 13.0;
const TRAIL_PAD_RIGHT: f32 = 12.0;

/// The trail's stops as the row shows them: a stop Back passes over
/// ([`crate::history::History::changes_nothing`], for a view `first_rows`
/// lines tall) is not one — "main.py › main" was one place said twice, and
/// Back from the second seemed to do nothing.
fn merged_stops<'a>(
    stops: Vec<(usize, &'a crate::history::Loc, Option<&'a str>)>,
    first_rows: usize,
) -> Vec<(usize, &'a crate::history::Loc, Option<&'a str>)> {
    let keep: Vec<bool> = (0..stops.len())
        .map(|i| {
            let (_, loc, _) = stops[i];
            !stops.get(i + 1).is_some_and(|(_, next, _)| {
                crate::history::History::changes_nothing(loc, next, first_rows)
            })
        })
        .collect();
    stops
        .into_iter()
        .zip(keep)
        .filter_map(|(stop, keep)| keep.then_some(stop))
        .collect()
}

/// What each trail stop is called: the function it was in, else its file's
/// name — with its line when a stop beside it has the same name, which two
/// visits to one file outside any function otherwise read as ("cart.py ›
/// cart.py"). `here` names the current (last) stop where the caret is in its
/// file: the function it is in, or none — the file. A function's name is
/// said with `()` (`is_function` says which names in a file are functions).
///
/// The current stop's line, where it says one, is the caret's (`caret`,
/// 1-based) while the caret is in its file: it said the line the visit
/// began on, "main.py:15" with the caret on line 1.
fn trail_names(
    stops: &[(usize, &crate::history::Loc, Option<&str>)],
    here: Option<Option<String>>,
    caret: Option<usize>,
    is_function: impl Fn(&std::path::Path, &str) -> bool,
) -> Vec<String> {
    let last = stops.len().saturating_sub(1);
    let caret = caret.filter(|_| here.is_some());
    let mut here = here;
    let file_name = |loc: &crate::history::Loc| {
        loc.path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let mut names: Vec<(String, bool)> = stops
        .iter()
        .enumerate()
        .map(
            |(i, (_, loc, label))| match (here.take_if(|_| i == last), label) {
                (Some(Some(here)), _) => (crate::app::explain::called_said(&loc.path, &here), true),
                (Some(None), _) => (file_name(loc), false),
                (None, Some(label)) if is_function(&loc.path, label) => {
                    (crate::app::explain::called_said(&loc.path, label), true)
                }
                (None, Some(label)) => (label.to_string(), true),
                (None, None) => (file_name(loc), false),
            },
        )
        .collect();
    // Beside a stop of the same name, a stop says its line: a file's or a
    // function's twice in a row read as a loop ("main() › main()").
    let twins: Vec<bool> = (0..names.len())
        .map(|i| {
            let same = |j: usize| names.get(j).is_some_and(|(n, _)| *n == names[i].0);
            (i > 0 && same(i - 1)) || same(i + 1)
        })
        .collect();
    for (i, twin) in twins.into_iter().enumerate() {
        let line = if i == last {
            caret.or(stops[i].1.line)
        } else {
            stops[i].1.line
        };
        if twin && let Some(line) = line {
            names[i].0 = format!("{}:{line}", names[i].0);
        }
    }
    names.into_iter().map(|(n, _)| n).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two stops beside each other in one file, outside any function, are
    /// told apart by their lines; a named stop and a lone file are not.
    #[test]
    fn neighbouring_stops_in_one_file_show_their_lines() {
        let loc = |p: &str, line| crate::history::Loc {
            path: std::path::PathBuf::from(p),
            line,
        };
        let (a18, a1, b) = (
            loc("src/cart.py", Some(18)),
            loc("src/cart.py", Some(1)),
            loc("src/main.py", Some(4)),
        );
        let stops = vec![
            (0, &b, None),
            (1, &a18, Some("subtotal")),
            (2, &a18, None),
            (3, &a1, None),
        ];
        let function = |_: &std::path::Path, name: &str| name == "subtotal";
        assert_eq!(
            trail_names(&stops, None, None, function),
            ["main.py", "subtotal()", "cart.py:18", "cart.py:1"]
        );
        // The caret in the current stop's file: its line, not the one the
        // visit began on.
        assert_eq!(
            trail_names(&stops, Some(None), Some(7), function),
            ["main.py", "subtotal()", "cart.py:18", "cart.py:7"]
        );
        // The caret in a function names the current stop.
        assert_eq!(
            trail_names(&stops, Some(Some("total".into())), None, function),
            ["main.py", "subtotal()", "cart.py", "total()"]
        );
        // The caret in the file, in no function: the file is where it is.
        let in_fn = vec![(0, &b, None), (1, &a18, Some("subtotal"))];
        assert_eq!(
            trail_names(&in_fn, Some(None), None, function),
            ["main.py", "cart.py"]
        );
        // A name that is no function (a class) is said as it is.
        assert_eq!(trail_names(&stops, None, None, |_, _| false)[1], "subtotal");
        // One function twice in a row, at two places in it: its lines,
        // not "subtotal() › subtotal()".
        let a24 = loc("src/cart.py", Some(24));
        let twice = vec![(0, &a18, Some("subtotal")), (1, &a24, Some("subtotal"))];
        assert_eq!(
            trail_names(&twice, None, None, function),
            ["subtotal():18", "subtotal():24"]
        );
    }

    /// A file's stop followed by one near its top is shown as that one:
    /// "main.py › main" was one place said twice. Down the file, Back stops
    /// at the file's top, and so does the trail.
    #[test]
    fn a_files_stop_merges_into_its_functions() {
        let loc = |p: &str, line| crate::history::Loc {
            path: std::path::PathBuf::from(p),
            line,
        };
        let (main_top, main_fn, cart) = (
            loc("main.py", None),
            loc("main.py", Some(12)),
            loc("cart.py", Some(3)),
        );
        let stops = || {
            vec![
                (0, &main_top, None),
                (1, &main_fn, Some("main")),
                (2, &cart, None),
                (3, &cart, None),
            ]
        };
        let ids: Vec<usize> = merged_stops(stops(), 40).iter().map(|s| s.0).collect();
        assert_eq!(ids, [1, 3], "the same place twice is one stop");
        let ids: Vec<usize> = merged_stops(stops(), 10).iter().map(|s| s.0).collect();
        assert_eq!(ids, [0, 1, 3], "line 12 is off a 10-line screen");
    }

    /// The divider over the margin's edge, held by its middle and not yet
    /// moved, leaves the margin as wide as it was; moved, the margin follows.
    #[test]
    fn the_margin_follows_its_divider() {
        let (window, margin) = (1216.0, 272.0);
        let edge = sheet_content_right(window) - margin;
        let middle = edge + crate::resize::THICKNESS / 2.0;
        assert_eq!(margin_width_at(window, middle), margin);
        assert_eq!(margin_width_at(window, middle - 30.0), margin + 30.0);
    }
}
