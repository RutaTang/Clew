//! A plugin's board (`clew_plugin::runtime::Board`) as its page shows it:
//! panels side by side, each a card with a head over what it holds. The
//! head is one line: what the panel shows, and at its right what it may
//! show instead, which in a narrow panel has the line under it.
//!
//! What is in a panel is drawn as on the rest of the page (`plugins`), but
//! closer: one thing of it, the last drawing or the last table, has the
//! height that is left.

use std::rc::Rc;

use iced::widget::{column, row};

use clew_plugin::runtime::{Action, Block, Board, Choice, Panel, Tool};

use super::board::{Seen, Stack, Told};
use super::headline::Headline;
use super::*;

use super::grid::Sort;
use crate::app::plugins::{Again, PluginMsg, PluginPage, Pressed};

/// How far what a panel says is from its sides.
pub(super) const INSET: f32 = 14.0;
/// How far a row's band is padded round its words there.
pub(super) const ROW_INSET: f32 = 8.0;
/// How tall a panel's head is, what is in it centred.
pub(super) const HEAD: f32 = 38.0;
/// How tall a table is at the most in a row as tall as what is in it.
const TABLE_TALLEST: f32 = 460.0;

/// Which of `choices` is shown as chosen: the one whose run is under way
/// (`running`), from the press on, or the one the page says.
fn chosen(choices: &[Choice], running: Option<&Again>) -> Option<usize> {
    let pressed = running.and_then(|run| choices.iter().position(|c| is_run(&c.action, run)));
    pressed.or_else(|| choices.iter().position(|c| c.chosen))
}

/// Whether `run` is of `action`.
fn is_run(action: &Action, run: &Again) -> bool {
    run.command == action.command && run.is_given(action.input.as_deref())
}

/// A control of a few sides, each as wide as its words: `sides` are each
/// one's words, whether it is the one chosen, and what it sends.
fn segments<'a>(sides: Vec<(String, bool, Message)>, size: f32) -> Element<'a, Message> {
    let side = |(words, chosen, msg): (String, bool, Message)| {
        let msg = super::heard::said(&words, msg);
        // As wide chosen as not: the words are a shade heavier then.
        let wide = super::steady::width_of(&words, size, crate::fonts::UI_MEDIUM).ceil();
        button(
            container(
                text(words)
                    .size(size)
                    .font(match chosen {
                        true => crate::fonts::UI_MEDIUM,
                        false => crate::fonts::UI,
                    })
                    .wrapping(Wrapping::None),
            )
            .center(Fill),
        )
        .style(theme::segment(chosen))
        .padding(0)
        .width(wide + 2.0 * SIDE_PAD)
        .height(Length::Fixed(super::form::ACROSS_SIDE_H))
        .on_press(msg)
        .into()
    };
    // More of them than a line has room for go on in the next.
    let sides = Row::with_children(sides.into_iter().map(side)).spacing(2);
    container(sides.wrap())
        .padding(2)
        .style(theme::trough)
        .into()
}

/// The room at either side of a choice's words.
const SIDE_PAD: f32 = 10.0;

/// The choices of a page (`panel` none) or of one of its panels.
fn choices<'a>(
    choices: &'a [Choice],
    panel: Option<usize>,
    running: Option<&Again>,
) -> Option<Element<'a, Message>> {
    if choices.is_empty() {
        return None;
    }
    let chosen = chosen(choices, running);
    let side = |(n, choice): (usize, &Choice)| {
        let press = PluginMsg::Press(Pressed::Choice(panel, n));
        (
            choice.title.clone(),
            chosen == Some(n),
            Message::Plugin(press),
        )
    };
    let size = match panel {
        None => ts::BODY,
        Some(_) => ts::SMALL,
    };
    let sides = choices.iter().enumerate().map(side).collect();
    Some(segments(sides, size))
}

/// An icon that does one thing, named under the pointer.
fn tool<'a>(tool: &'a Tool, press: Pressed) -> Element<'a, Message> {
    let msg = tool
        .ready
        .then_some(Message::Plugin(PluginMsg::Press(press)));
    let star = tool.icon == "star";
    let glyph = match star && tool.on {
        true => Glyph::StarFilled,
        false => super::plugins::plugin_icon(&tool.icon),
    };
    let ink = match tool.on {
        true if star => theme::mark(theme::Mark::Amber),
        true => theme::accent(),
        false => theme::fg_muted(),
    };
    let frame = super::chrome::as_remove(glyph);
    let size = super::chrome::CLOSE_ICON;
    let icon = match msg.is_some() {
        true => glyph::icon_framed(glyph, ink, size, frame),
        false => {
            let faded = super::toolbar::DISABLED_OPACITY;
            glyph::icon_framed_faded(glyph, ink, size, frame, faded)
        }
    };
    let msg = msg.map(|m| super::heard::said(&tool.title, m));
    super::toolbar::tip_at(
        button(container(icon).center(Fill))
            .style(theme::icon_button(false))
            .width(super::chrome::CLOSE_SIDE)
            .height(super::chrome::CLOSE_SIDE)
            .padding(0)
            .on_press_maybe(msg),
        tool.title.clone(),
        None,
        iced::widget::tooltip::Position::Bottom,
    )
}

/// The tools of a page's board, for its header.
pub(super) fn page_tools<'a>(page: &'a PluginPage) -> Vec<Element<'a, Message>> {
    let tools = page.view.board.iter().flat_map(|board| &board.tools);
    let one = |(n, t): (usize, &'a Tool)| tool(t, Pressed::Tool(None, n));
    tools.enumerate().map(one).collect()
}

/// The choices of a page's board, under its header.
pub(super) fn page_choices<'a>(
    page: &'a PluginPage,
    running: Option<&Again>,
) -> Option<Element<'a, Message>> {
    let board = page.view.board.as_ref()?;
    choices(&board.choices, None, running)
}

/// The board of `page`. `seen`: the page it is all there is on, which it
/// then fills.
pub(super) fn board<'a>(
    page: &'a PluginPage,
    board: &'a Board,
    running: Option<&Again>,
    seen: Option<Seen>,
) -> Element<'a, Message> {
    // Where the first panel's blocks begin among the page's.
    let mut first = page.view.blocks.len();
    let mut panels = Vec::new();
    for row in &board.rows {
        for panel in row.columns.iter().flat_map(|column| &column.panels) {
            let said = row.tall > 0;
            let shown = one_panel(page, panel, panels.len(), first, said, running);
            // How far down it is read stays with what it shows: one panel
            // more above, or another of its choices, and its list was opened
            // where that of another had been.
            let chosen = panel.choices.iter().position(|choice| choice.chosen);
            panels.push(super::fresh::fresh_for(&(&panel.title, chosen), shown));
            first += panel.blocks.len();
        }
    }
    let laid = super::board::Board::new(&board.rows, panels);
    match seen {
        Some(seen) => laid.filling(seen).into(),
        None => laid.into(),
    }
}

/// Whether `block` is drawn as tall as it is given room for.
pub(super) fn is_drawn(block: &Block) -> bool {
    match block {
        Block::Plot(_) | Block::Tiles(_) | Block::Profile(_) => true,
        Block::Figure(figure) => !figure.trend.is_empty(),
        _ => false,
    }
}

/// Whether `block` has the height its panel has left, where it is the last
/// of those there.
fn takes_height(block: &Block) -> bool {
    is_drawn(block) || matches!(block, Block::Table(_))
}

/// Panel `n` of the page, its first block the page's `first`; `said`:
/// its row says how tall it is.
fn one_panel<'a>(
    page: &'a PluginPage,
    panel: &'a Panel,
    n: usize,
    first: usize,
    said: bool,
    running: Option<&Again>,
) -> Element<'a, Message> {
    let head = head(page, panel, n, first, running);
    let words = page.narrowed.get(&n).map_or("", String::as_str);
    let words = super::sidebar::search_words(words);
    let body = body(page, panel, first, &words, said, head.is_some());
    let inside = Column::new()
        .extend(head)
        .push(body)
        .width(Fill)
        .height(Fill);
    match panel.action.is_some() {
        false => container(inside)
            .width(Fill)
            .height(Fill)
            .clip(true)
            .style(theme::form_card)
            .into(),
        true => {
            let press = Message::Plugin(PluginMsg::Press(Pressed::Panel(n)));
            let name = match panel.title.is_empty() {
                true => figure_name(panel),
                false => panel.title.clone(),
            };
            button(container(inside).width(Fill).height(Fill).clip(true))
                .style(theme::panel_card)
                .padding(0)
                .width(Fill)
                .height(Fill)
                .on_press(super::heard::row(move || name.clone(), press))
                .into()
        }
    }
}

/// What a panel with no title goes by: the first words in it.
fn figure_name(panel: &Panel) -> String {
    let said = panel.blocks.iter().find_map(|block| match block {
        Block::Figure(figure) => Some(figure.value.clone()),
        Block::Heading(words) => Some(words.clone()),
        _ => None,
    });
    said.unwrap_or_default()
}

/// What a panel shows, and at the right what it may show instead: its
/// choices, how much of its plot is shown, and its tools.
fn head<'a>(
    page: &'a PluginPage,
    panel: &'a Panel,
    n: usize,
    first: usize,
    running: Option<&Again>,
) -> Option<Element<'a, Message>> {
    let mut at_right: Vec<Element<'a, Message>> = Vec::new();
    if !panel.search.is_empty() {
        at_right.push(search(page, panel, n));
    }
    at_right.extend(choices(&panel.choices, Some(n), running));
    let plots = panel
        .blocks
        .iter()
        .enumerate()
        .filter_map(|(k, b)| match b {
            Block::Plot(plot) => Some((first + k, plot)),
            _ => None,
        });
    for (block, plot) in plots {
        at_right.extend(spans(page, block, plot));
    }
    let words = !panel.title.is_empty() || !panel.note.is_empty();
    if !words && at_right.is_empty() && panel.tools.is_empty() {
        return None;
    }
    let tools = panel.tools.iter().enumerate();
    let tools = tools.map(|(k, t)| tool(t, Pressed::Tool(Some(n), k)));
    let tools = Row::with_children(tools).spacing(2);
    // Beside its title, or under it in a panel too narrow for the two.
    let title = super::steady::width_of(&panel.title, ts::BASE, crate::fonts::UI_MEDIUM);
    let controls = Row::with_children(at_right)
        .spacing(8)
        .align_y(iced::Center)
        .wrap()
        .vertical_spacing(6);
    let words = iced::widget::responsive(move |size| named(panel, size.width));
    // What is pressed ends on the edge of what is under it by its ink, the
    // room inside an icon's square let out into the panel's own.
    let right = match panel.tools.is_empty() {
        true => INSET - 4.0,
        false => INSET - 7.0,
    };
    let line = Headline::new(words, controls, tools)
        .words(title.ceil())
        .tall(HEAD)
        .gaps([8.0, 8.0, 0.0])
        .padding(iced::Padding::ZERO.left(INSET).right(right));
    Some(line.into())
}

/// What is between a panel's title and its note.
const NOTE_GAP: f32 = 8.0;

/// A panel's title and the note after it in `room`: where there is not
/// enough for both, the note is cut, and left out where little of it stays.
fn named(panel: &Panel, room: f32) -> Element<'_, Message> {
    let bold = crate::fonts::UI_MEDIUM;
    let title = super::steady::cut(&panel.title, room, ts::BASE, bold);
    let left = room - super::steady::width_of(&title, ts::BASE, bold) - NOTE_GAP;
    let note = super::steady::cut(&panel.note, left.max(0.0), ts::SMALL, crate::fonts::UI);
    let enough = note == panel.note || 2 * note.chars().count() > panel.note.chars().count();
    let title = text(title)
        .size(ts::BASE)
        .font(bold)
        .color(theme::fg())
        .wrapping(Wrapping::None);
    let mut line = row![title]
        .spacing(NOTE_GAP)
        .align_y(iced::Center)
        .height(HEAD);
    if enough && left > 0.0 && !note.is_empty() {
        let note = text(note)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None);
        line = line.push(note);
    }
    line.into()
}

/// How wide a panel's search is at the least, and at the most.
const SEARCH_W: f32 = 164.0;
const SEARCH_WIDEST: f32 = 240.0;

/// The search of panel `n`, which leaves the rows in it that have what is
/// typed.
fn search<'a>(page: &'a PluginPage, panel: &'a Panel, n: usize) -> Element<'a, Message> {
    let typed = move |text: String| Message::Plugin(PluginMsg::PanelSearch(n, text));
    let value = page.narrowed.get(&n).map_or("", String::as_str);
    let emptied = typed(String::new());
    // What it says of itself is said whole.
    let prompt = super::sidebar::search_width(&panel.search);
    container(super::sidebar::search_box(
        &panel.search,
        value,
        None,
        typed,
        None,
        emptied,
        None,
    ))
    .width(prompt.clamp(SEARCH_W, SEARCH_WIDEST))
    .into()
}

/// How much of a plot is shown, where it gives any to pick from.
pub(super) fn spans<'a>(
    page: &'a PluginPage,
    block: usize,
    plot: &'a clew_plugin::runtime::Plot,
) -> Option<Element<'a, Message>> {
    if plot.spans.len() < 2 {
        return None;
    }
    let shown = page.span_of(block, plot);
    let side = |(n, span): (usize, &clew_plugin::runtime::Span)| {
        let press = PluginMsg::Span { block, span: n };
        (span.title.clone(), n == shown, Message::Plugin(press))
    };
    let sides = plot.spans.iter().enumerate().map(side).collect();
    Some(segments(sides, ts::SMALL))
}

/// What a panel holds, under its head.
fn body<'a>(
    page: &'a PluginPage,
    panel: &'a Panel,
    first: usize,
    words: &[String],
    said: bool,
    headed: bool,
) -> Element<'a, Message> {
    let empty = |shown: Element<'a, Message>| -> Element<'a, Message> {
        container(shown)
            .center_x(Fill)
            .center_y(Fill)
            .padding(iced::Padding::new(18.0).bottom(if headed { 26.0 } else { 18.0 }))
            .into()
    };
    // Nothing in it but that there is nothing: said in its middle.
    if let [Block::Empty(none)] = &panel.blocks[..] {
        let icon = none.icon.as_deref().map(super::plugins::plugin_icon);
        return empty(nothing(icon.unwrap_or(Glyph::Plug), &none.title));
    }
    // Searched for what none of it has.
    let kept = |block: &Block| super::plugins::narrowed_rows(block, words).is_some();
    if !words.is_empty() && !panel.blocks.iter().any(kept) {
        return empty(nothing(Glyph::Search, tr!("No Matches")));
    }
    let last = panel.blocks.iter().rposition(takes_height);
    let fills = last.map(|n| first + n);
    let table = matches!(panel.blocks.last(), Some(Block::Table(_))) && last.is_some();
    let room = super::plugins::Room {
        fills,
        tallest: (!said).then_some(TABLE_TALLEST),
    };
    let mut drawn = super::plugins::panel_blocks(page, &panel.blocks, first, words, room);
    let top = if headed { 2.0 } else { 13.0 };
    // Each part of it keeps its own distance from the sides: the bar of
    // what scrolls is at the card's own edge. A table that ends it runs to
    // its foot.
    let ends = [
        if table && panel.blocks.len() == 1 {
            0.0
        } else {
            top
        },
        if table { 0.0 } else { 12.0 },
    ];
    // One thing that has all the height there is.
    if fills.is_some() && drawn.len() == 1 {
        let pad = iced::Padding::ZERO.top(ends[0]).bottom(ends[1]);
        let one = container(drawn.remove(0)).padding(pad);
        return one.width(Fill).height(Fill).into();
    }
    // What does not fit is scrolled to.
    let seen: Seen = Rc::default();
    let all = Stack::new(drawn, 12.0, ends, seen.clone());
    let scroll = scrollable(all)
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill);
    Told::new(scroll, seen).into()
}

/// An icon over a few words: what is said where there is nothing.
pub(super) fn nothing<'a>(icon: Glyph, title: &str) -> Element<'a, Message> {
    column![
        glyph::icon(icon, theme::empty_state_icon(), 26.0),
        text(title.to_string())
            .size(ts::BODY)
            .color(theme::fg_muted())
    ]
    .spacing(8)
    .align_x(iced::Center)
    .into()
}

/// How a plugin's dense table is set in what it is in.
pub(super) struct Dense<'a> {
    pub(super) table: &'a clew_plugin::runtime::Table,
    /// The rows shown, in order.
    pub(super) rows: Vec<usize>,
    pub(super) sort: Option<Sort>,
    pub(super) here: Option<usize>,
    pub(super) inset: f32,
    /// It stands among lists, in the sidebar.
    pub(super) among_lists: bool,
    /// It has its own scroll, `Some` of how tall it is at the most; else it
    /// is as tall as its rows, and scrolled with what it is in.
    pub(super) scrolled: Option<Option<f32>>,
}

/// `dense`, its rows pressed as `open` says and its headings as `by` does.
pub(super) fn dense<'a>(
    dense: Dense<'a>,
    open: impl Fn(usize) -> Message + 'a,
    by: impl Fn(usize) -> Message + 'a,
) -> Element<'a, Message> {
    let seen: Seen = Rc::default();
    let grid = super::grid::Grid::new(dense.table, dense.rows, seen.clone())
        .sort(dense.sort)
        .here(dense.here)
        .inset(dense.inset)
        .open(open)
        .by(by);
    let grid = match dense.among_lists {
        true => grid.among_lists(),
        false => grid,
    };
    let direction = match dense.scrolled {
        Some(_) => both_scroll(),
        None => super::chrome::sideways_scroll(),
    };
    let scroll = scrollable(grid)
        .direction(direction)
        .style(theme::overlay_scrollbar)
        .width(Fill);
    let scroll = match dense.scrolled {
        Some(_) => scroll.height(Fill),
        None => scroll,
    };
    let told = Told::new(scroll, seen);
    match dense.scrolled {
        Some(Some(tallest)) => container(told).max_height(tallest).into(),
        Some(None) => container(told).height(Fill).into(),
        None => told.into(),
    }
}
