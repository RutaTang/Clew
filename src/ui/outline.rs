//! The Outline view: what is in the file being read, each part a row to go
//! there by, the one being read lit (`app::outline`).

use super::sidebar::{SIDE_PAD, SIDE_TEXT_X, TREE_ROW_H, record_empty, search_field, search_words};
use super::*;
use crate::app::outline::{Here, Part, Tone};
// An explicit macro import shadows the glob from `super`, disambiguating
// iced's row! from the prelude macro of the same name.
use iced::widget::{column, row};

pub(crate) fn outline_tab(app: &App) -> Element<'_, Message> {
    // No project: no file of it to be in.
    if app.proj.project.is_none() {
        return empty_state(Glyph::Outline, tr!("No Outline"), "", None);
    }
    let search = |query: String| Message::Reading(ReadingMsg::OutlineSearch(query));
    let query = &app.proj.outline.query;
    let words = search_words(query);
    let head = search_field(
        tr!("Search Outline"),
        query,
        Some(outline_search_id()),
        search,
        (!words.is_empty()).then_some(Message::Reading(ReadingMsg::OutlineSubmitted)),
        search(String::new()),
        None,
    );
    let Some((v, outline)) = app.active_viewer().zip(app.outline()) else {
        return record_empty(head, Glyph::Outline, tr!("No File Open"));
    };
    if !outline.read && outline.parts.is_empty() {
        // Not known yet: most are in before it could be said.
        return head;
    }
    if outline.parts.is_empty() {
        return match super::panes::broken_outline(v.lang_key) {
            Some(why) => column![
                head,
                container(compact_empty_state(Glyph::Outline, why)).height(Fill),
            ]
            .into(),
            None => record_empty(head, Glyph::Outline, tr!("No Outline")),
        };
    }
    let found = outline.found(&words);
    if found.as_ref().is_some_and(Vec::is_empty) {
        return record_empty(head, Glyph::Search, tr!("No Matches"));
    }
    let here = app.outline_here(&outline);
    let list = parts_list(app, &outline.parts, found.as_deref(), here);
    // Another file's is another list, read from its top.
    column![head, super::fresh::fresh_for(&v.abs, list)].into()
}

/// What asks, at each frame of `pane`'s page or its notebook, whether it is
/// read at another part than the Outline shows, if it shows: either is
/// scrolled without a word to the app.
pub(crate) fn asks_where<'a>(
    app: &'a App,
    pane: usize,
) -> Option<super::reader_scroll::Ask<'a, Message>> {
    let shows = app.outline_shows() && pane == app.proj.active;
    let outline = shows.then(|| app.outline()).flatten()?;
    let here = app.outline_here(&outline);
    Some(Box::new(move || {
        let read = Message::Editor(EditorMsg::PageRead(pane));
        (app.outline_here(&outline) != here).then_some(read)
    }))
}

/// The rows of `parts` — those `found`, while something is looked for. Only
/// those in view are built, and a window's height past them each way: a file
/// may have thousands, and the view is made again at every move of the
/// pointer.
fn parts_list<'a>(
    app: &'a App,
    parts: &[Part],
    found: Option<&[(usize, bool)]>,
    here: Here,
) -> Element<'a, Message> {
    let many = found.map_or(parts.len(), <[_]>::len);
    let reach = app.window_height.max(TREE_ROW_H);
    let around = |y: f32| {
        let first = ((y - reach) / TREE_ROW_H).floor().max(0.0) as usize;
        let last = ((y + 2.0 * reach) / TREE_ROW_H).ceil().max(0.0) as usize;
        (first.min(many), last.min(many))
    };
    // Those where the list is, and those where it is on its way to: gone
    // there, it is not empty for the moment it takes to be told of it.
    let view = &app.proj.outline;
    let mut spans: Vec<(usize, usize)> = std::iter::once(view.scroll)
        .chain(view.goes_to)
        .map(around)
        .collect();
    spans.sort_unstable();
    let mut rows: Vec<Element<'a, Message>> = Vec::new();
    let mut built = 0;
    let gap = |rows: &mut Vec<Element<'a, Message>>, from: usize, to: usize| {
        if to > from {
            rows.push(space().height((to - from) as f32 * TREE_ROW_H).into());
        }
    };
    for (first, last) in spans {
        let first = first.max(built);
        if last <= first {
            continue;
        }
        gap(&mut rows, built, first);
        for nth in first..last {
            let (at, tone) = match found {
                None => (nth, parts[nth].tone),
                // What a search finds is read before what only holds it,
                // however deep it is.
                Some(found) => match found[nth] {
                    (at, true) => (at, Tone::Plain),
                    (at, false) => (at, Tone::Faint),
                },
            };
            let lit = here.part == Some(at);
            // Begun afresh where its place comes to hold another row: a
            // press held on one is not the next one's.
            rows.push(super::fresh::fresh(
                at as u64,
                part_row(app, &parts[at], at, tone, lit),
            ));
        }
        built = last;
    }
    gap(&mut rows, built, many);
    scrollable(Column::with_children(rows).width(Fill).padding(Padding {
        top: 0.0,
        right: SIDE_PAD,
        bottom: 0.0,
        left: SIDE_PAD,
    }))
    .id(outline_list_id())
    .on_scroll(|v| Message::Reading(ReadingMsg::OutlineScrolled(v.absolute_offset().y)))
    .direction(thin_scroll())
    .style(theme::overlay_scrollbar)
    .height(Fill)
    .into()
}

/// The room a part's kind takes ("fn"), and the gap before its name; and
/// what a row keeps after its name, inside its band.
const KIND_W: f32 = super::panes::OUTLINE_KIND_W;
const KIND_GAP: f32 = super::panes::OUTLINE_KIND_GAP;
const ROW_END: f32 = super::panes::OUTLINE_ROW_END;

/// A part's row: what it is, where its name does not say, and its name, set
/// in `tone` — pressed to go there.
fn part_row<'a>(app: &App, part: &Part, at: usize, tone: Tone, lit: bool) -> Element<'a, Message> {
    let left = SIDE_TEXT_X - SIDE_PAD + super::panes::outline_indent(part.depth);
    let kind_w = part.kind.as_ref().map_or(0.0, |_| KIND_W + KIND_GAP);
    let room = app.sidebar_width - 2.0 * SIDE_PAD - left - kind_w - ROW_END;
    let font = match tone {
        Tone::Title => crate::fonts::UI_MEDIUM,
        _ => crate::fonts::UI,
    };
    let shown = super::steady::cut(&part.name, room.max(40.0), ts::BASE, font);
    let is_cut = shown != part.name;
    let color = match tone {
        _ if lit => theme::fg_bright(),
        Tone::Title | Tone::Plain => theme::fg(),
        Tone::Quiet => theme::fg_muted(),
        Tone::Faint => theme::dim(),
    };
    let mut words = Row::new().spacing(KIND_GAP).align_y(iced::Center);
    if let Some(kind) = &part.kind {
        // Its kind on the chip a kind is said on, in the tree's column;
        // grey where the part has nothing in it.
        let chip = match tone {
            Tone::Faint => super::chrome::kind_chip_faint(short_kind(kind)),
            _ => super::chrome::kind_chip(short_kind(kind), kind),
        };
        words = words.push(super::chrome::kind_column(chip));
    }
    words = words.push(
        text(shown)
            .size(ts::BASE)
            .font(font)
            .color(color)
            .wrapping(Wrapping::None),
    );
    let name = part.name.clone();
    let press = Message::Reading(ReadingMsg::OutlineGo(at));
    let row = button(row![words].height(Fill).align_y(iced::Center))
        .style(theme::list_row(lit))
        .width(Fill)
        .height(Length::Fixed(TREE_ROW_H))
        .padding(Padding {
            top: 0.0,
            right: ROW_END,
            bottom: 0.0,
            left,
        })
        .on_press(super::heard::row(|| name.clone(), press));
    // A name cut short is said whole where the pointer rests.
    match is_cut {
        true => super::toolbar::tip_at(row, name, None, tooltip::Position::Bottom),
        false => row.into(),
    }
}
