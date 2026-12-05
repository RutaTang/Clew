//! The Glossary page: the project's terms under a search, in sections by
//! kind, each a row to its definition (`app::glossary`).
//!
//! Its list sets every term, however many, and builds only the rows in
//! view, between two spaces as tall as the rows over and under them. For
//! that a row's height is known before it is drawn: its name on one line,
//! and its definition broken here into lines of the row's width
//! ([`wrapped`]), each drawn as it was broken. Laid out whole, a project's
//! two thousand terms were as many rows per repaint: the page drew the
//! first 200 of a kind and said to narrow the rest down.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use iced::Size;
use iced::advanced::text as core_text;
use iced::advanced::text::paragraph::Plain;
use iced::widget::text::LineHeight;
use iced::widget::{column, row};

use super::docs_stats::{
    PAGE_MARGIN, PAGE_ROW_INSET, docs_unbuildable, on_page_edge, page_frame, page_scroll,
};
use super::*;
use crate::app::glossary::{Glossary, Term, TermKind};

/// The kinds in the order the page sets them: the acronyms first — the few
/// terms no declaration lists, and under some hundreds of rows while they
/// came last — then the types, then the modules.
const SECTIONS: [TermKind; 3] = [TermKind::Acronym, TermKind::Type, TermKind::Module];

/// The room over and under a term's words inside its band, a weak spot's
/// row's.
const ROW_PAD: f32 = 6.0;
/// Between one term's band and the next.
const ROW_GAP: f32 = 2.0;
/// The line a term's name is on, with its kind and its place.
const NAME_H: f32 = 17.0;
/// From that line to the definition under it.
const NAME_GAP: f32 = 4.0;
/// A line of a definition.
const LINE_H: f32 = 17.0;
/// Between a term's name, its kind and its place.
const HEAD_GAP: f32 = 8.0;
/// The least room a term's place is set in: in less, a few letters of a
/// path's end said nothing.
const PLACE_MIN: f32 = 72.0;
/// A kind's heading with the room round it (`archview::page_section`) and
/// its step to its first term's band: as near its first term's words as a
/// statistics table's heading is its first row's.
const HEADING_H: f32 = 50.0;
/// That step.
const HEADING_STEP: f32 = 4.0;
/// Between one kind's last term and the next kind's heading.
const SECTION_GAP: f32 = 10.0;
/// How far past the list's top and bottom edges its rows are built: what a
/// flick of the wheel brings in before the next repaint.
const OVERSCAN: f32 = 600.0;
/// The rows built begin and end at every so many of what the list sets: a
/// row keeps its place among them, and what it was shaped from with it,
/// while the view moves between two such steps. Begun at the very row in
/// view, every row took the next one's place at each row scrolled, and
/// was shaped again.
const STEP: usize = 16;

/// One thing the list sets, top to bottom.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Listed {
    /// A kind's heading over its terms; whether it is the list's first.
    Heading(TermKind, bool),
    /// A term, by its place in the glossary, and how many lines its
    /// definition takes at the list's width.
    Term { at: usize, lines: u16 },
}

impl Listed {
    /// How tall it is set: the same whether or not it is built.
    fn height(self) -> f32 {
        match self {
            Listed::Heading(_, first) => HEADING_H + if first { 0.0 } else { SECTION_GAP },
            Listed::Term { lines, .. } => band_height(lines) + ROW_GAP,
        }
    }
}

/// How tall a term's band is, its definition in `lines` lines.
fn band_height(lines: u16) -> f32 {
    2.0 * ROW_PAD + NAME_H + NAME_GAP + f32::from(lines) * LINE_H
}

/// The page's list as it is set at one width: what it sets, each with how
/// far under the list's top it starts, and how tall it all is.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct GlossaryList {
    items: Vec<(f32, Listed)>,
    height: f32,
}

impl GlossaryList {
    /// The terms `found` (`Glossary::found`) under their kinds' headings,
    /// in a list `width` wide.
    fn of(glossary: &Glossary, found: &[usize], width: f32) -> Self {
        let room = (width - 2.0 * PAGE_ROW_INSET).max(0.0);
        let terms = glossary.terms();
        let mut items = Vec::with_capacity(found.len() + SECTIONS.len());
        let mut top = 0.0;
        let mut set = |item: Listed, items: &mut Vec<(f32, Listed)>| {
            items.push((top, item));
            top += item.height();
        };
        for kind in SECTIONS {
            let mut headed = false;
            for &at in found.iter().filter(|&&at| terms[at].kind == kind) {
                if !headed {
                    set(Listed::Heading(kind, items.is_empty()), &mut items);
                    headed = true;
                }
                let lines = wrapped(&terms[at].definition, room, ts::BODY).len();
                let lines = u16::try_from(lines).unwrap_or(u16::MAX).max(1);
                set(Listed::Term { at, lines }, &mut items);
            }
        }
        GlossaryList { items, height: top }
    }

    /// Which of what it sets is built for a view `tall` high scrolled
    /// `scroll` down — what is within [`OVERSCAN`] of it, out to the next
    /// [`STEP`] each way: the first's place, one past the last's, and how
    /// tall what is over and under them is.
    fn in_view(&self, scroll: f32, tall: f32) -> (usize, usize, f32, f32) {
        let (from, to) = (scroll - OVERSCAN, scroll + tall + OVERSCAN);
        let first = self
            .items
            .partition_point(|&(top, item)| top + item.height() <= from);
        let last = self.items.partition_point(|&(top, _)| top < to);
        let first = first / STEP * STEP;
        let last = last
            .div_ceil(STEP)
            .saturating_mul(STEP)
            .min(self.items.len());
        let top_of = |at: usize| self.items.get(at).map_or(self.height, |&(top, _)| top);
        (first, last, top_of(first), self.height - top_of(last))
    }
}

thread_local! {
    /// Words' widths in the interface's face, by size then word, to the
    /// part of a pixel: a list's definitions are a few thousand words said
    /// over and over, and measured at each width the page takes.
    static WORDS: RefCell<HashMap<u32, HashMap<String, f32>>> = RefCell::new(HashMap::new());
}

/// How many words' widths are kept at one size before they are all
/// forgotten.
const WORDS_CAP: usize = 65_536;

/// How wide `word` is set at `size` in the interface's face.
fn word_width(word: &str, size: f32) -> f32 {
    let known = WORDS.with(|w| {
        w.borrow()
            .get(&size.to_bits())
            .and_then(|at_size| at_size.get(word).copied())
    });
    if let Some(width) = known {
        return width;
    }
    let paragraph = Plain::<iced::advanced::graphics::text::Paragraph>::new(core_text::Text {
        content: word.to_string(),
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: core_text::LineHeight::default(),
        font: crate::fonts::UI,
        align_x: core_text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: core_text::Shaping::Advanced,
        wrapping: core_text::Wrapping::None,
    });
    let width = paragraph.min_bounds().width;
    WORDS.with(|w| {
        let mut w = w.borrow_mut();
        let at_size = w.entry(size.to_bits()).or_default();
        if at_size.len() >= WORDS_CAP {
            at_size.clear();
        }
        at_size.insert(word.to_string(), width);
    });
    width
}

/// How wide the space between two words is at `size`: what two letters
/// gain by one between them (a space alone is set no width).
fn space_width(size: f32) -> f32 {
    (word_width("n n", size) - 2.0 * word_width("n", size)).max(0.0)
}

/// Whether `c` is of a script written without spaces between its words —
/// Chinese, Japanese, their punctuation and the full-width forms — or a
/// Korean syllable: a line may break beside it.
fn breaks_beside(c: char) -> bool {
    matches!(
        u32::from(c),
        0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF
    )
}

/// The parts of `words` a line may break between, each with whether a
/// space stood before it: its words, and, in a script written without
/// spaces, its characters — a mark that closes kept on the character it
/// follows, one that opens on the one it leads.
fn parts(words: &str) -> Vec<(bool, &str)> {
    const CLOSES: &str = ",.:;!?)]}%、。，．：；！？）］｝〉》」』】〕’”";
    const OPENS: &str = "([{（［｛〈《「『【〔‘“";
    let mut out = Vec::new();
    for word in words.split_whitespace() {
        let (mut start, mut spaced) = (0, true);
        let mut before: Option<char> = None;
        for (at, c) in word.char_indices() {
            if let Some(b) = before
                && (breaks_beside(b) || breaks_beside(c))
                && !CLOSES.contains(c)
                && !OPENS.contains(b)
            {
                out.push((spaced, &word[start..at]));
                (start, spaced) = (at, false);
            }
            before = Some(c);
        }
        out.push((spaced, &word[start..]));
    }
    out
}

/// `words` in lines no wider than `room` at `size` in the interface's
/// face: broken between words, a word wider than the room between its
/// letters. What the page draws and what it counts a row's height by are
/// these lines, so the two agree to the pixel; the shaper's own breaking,
/// asked of each of two thousand definitions, was a repaint of its own.
pub(crate) fn wrapped(words: &str, room: f32, size: f32) -> Vec<String> {
    let space = space_width(size);
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    let mut width = 0.0_f32;
    for (spaced, part) in parts(words) {
        let wide = word_width(part, size);
        let lead = if spaced { space } else { 0.0 };
        if !line.is_empty() && width + lead + wide > room {
            lines.push(std::mem::take(&mut line));
            width = 0.0;
        }
        if line.is_empty() {
            if wide <= room {
                line.push_str(part);
                width = wide;
                continue;
            }
            for c in part.chars() {
                let letter = word_width(c.encode_utf8(&mut [0; 4]), size);
                if !line.is_empty() && width + letter > room {
                    lines.push(std::mem::take(&mut line));
                    width = 0.0;
                }
                line.push(c);
                width += letter;
            }
            continue;
        }
        if spaced {
            line.push(' ');
        }
        line.push_str(part);
        width += lead + wide;
    }
    if !line.is_empty() || lines.is_empty() {
        lines.push(line);
    }
    lines
}

/// What the page's search finds, best first (`Glossary::found`): every
/// term while it asks for nothing.
fn found_terms(app: &App, glossary: &Glossary) -> Arc<Vec<usize>> {
    let query = app.proj.glossary.query.trim().to_lowercase();
    let key = (
        app.proj.docs.generation,
        app.proj.explain.cache_seq,
        query.clone(),
    );
    app.proj
        .view_memo
        .glossary_found
        .get_or(key, || glossary.found(&query))
}

/// The Glossary page: the project's terms under a search, in sections by
/// kind, each a row to its definition (`app::glossary`).
pub(crate) fn glossary_home(app: &App) -> Element<'_, Message> {
    super::heard::list();
    let glossary = app.glossary();
    let header = row![
        text(tr!("Glossary")).size(ts::HEADING).color(theme::fg()),
        space().width(Fill),
        super::chrome::close_button(Message::Glossary(GlossaryMsg::Close)),
    ]
    .align_y(iced::Center);

    if glossary.is_empty() {
        let (title, subtitle, action) = if app.docs_loading() {
            (tr!("Building The Glossary…"), "", None)
        } else if let Some(why) = docs_unbuildable(app) {
            (tr!("The Glossary Needs clew-server"), why, None)
        } else if app.proj.docs.generation > 0 {
            (
                tr!("No Terms Found"),
                "",
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        } else {
            (
                tr!("No Terms Yet"),
                "",
                Some((tr!("Scan again"), Message::Docs(DocsMsg::Refresh))),
            )
        };
        return page_frame(
            column![
                on_page_edge(header),
                on_page_edge(empty_state(Glyph::Book, title, subtitle, action))
            ]
            .spacing(14),
        );
    }

    // A search, as a graph's list has: a glossary is where a word is
    // looked up, and what is found is set best first. It was the filter a
    // list that is read through has (Files', the API docs'), its matches
    // in the list's own order, a name that was the word asked for among
    // every definition that held it.
    let search = super::sidebar::search_box(
        tr!("Search terms"),
        &app.proj.glossary.query,
        None,
        |v| Message::Glossary(GlossaryMsg::Searched(v)),
        None,
        Message::Glossary(GlossaryMsg::Searched(String::new())),
        None,
    );
    let found = found_terms(app, &glossary);
    // While a search is on, how many of the terms it found; nothing, and
    // no room for it, while none is: an empty line in its place set the
    // first heading 12 further down than the Stats page's.
    let count = (!app.proj.glossary.query.trim().is_empty()).then(|| {
        text(trn!(
            "{shown} of 1 term",
            "{shown} of {n} terms",
            glossary.len(),
            shown = found.len()
        ))
        .size(ts::CAPTION)
        .color(theme::dim())
    });

    // A search that finds nothing says so as every page says it has
    // nothing: in its middle, under a search's mark. A dim line in the
    // page's corner read as a stray label.
    let list: Element<'_, Message> = if found.is_empty() {
        on_page_edge(empty_state(Glyph::Search, tr!("No Term Matches"), "", None))
    } else {
        iced::widget::responsive(move |room| term_list(app, &glossary, &found, room)).into()
    };

    // One column, as wide as the page, header, search and list alike: held
    // to a column, a wide window's page was bands of nothing round it. The
    // search and its count one part of it, so the count coming and going
    // moves nothing after it out of its place in the page. Its rows' bands
    // hang into the page's margins, their places ending on the page's edge
    // under the ×; the scrollbar at the page's own edge, the margin clear
    // of them — over the bands' ends, it stood 2 from a place's last digit.
    page_frame(
        column![
            on_page_edge(header),
            on_page_edge(column![search].push(count).spacing(10)),
            list,
        ]
        .spacing(10)
        .width(Fill),
    )
}

/// The page's list in `room`: the rows in view, built, between the room
/// of those that are not.
fn term_list<'a>(
    app: &'a App,
    glossary: &Glossary,
    found: &[usize],
    room: Size,
) -> Element<'a, Message> {
    // The rows' bands: from the list's left to as far into the page's
    // right margin as they hang into its left.
    let rows_w = (room.width - (PAGE_MARGIN - PAGE_ROW_INSET)).max(0.0);
    let key = (
        app.proj.docs.generation,
        app.proj.explain.cache_seq,
        app.proj.glossary.query.trim().to_lowercase(),
        rows_w.to_bits(),
    );
    let listed = app
        .proj
        .view_memo
        .glossary_list
        .get_or(key, || GlossaryList::of(glossary, found, rows_w));
    // No further than the list goes: a window grown taller, or a list
    // grown shorter, leaves the scroll it was told of past its end.
    let scroll = app
        .proj
        .glossary
        .scroll
        .clamp(0.0, (listed.height - room.height).max(0.0));
    let (first, last, over, under) = listed.in_view(scroll, room.height);
    let words = (rows_w - 2.0 * PAGE_ROW_INSET).max(0.0);
    // Each in the place the column gives it, and begun afresh
    // (`fresh::fresh`) where that place comes to hold another: a row is
    // not handed the row's state that stood there — a press held on it, the
    // words it was shaped from. Told apart by a key in iced's keyed column
    // instead, which takes a key on trust where more than one run of rows
    // comes or goes, a heading was laid out over a row's state: the app
    // fell over at a letter typed in the search.
    let mut rows: Vec<Element<'a, Message>> = Vec::with_capacity(last - first + 2);
    rows.push(space().height(over).into());
    for &(_, item) in &listed.items[first..last] {
        rows.push(match item {
            Listed::Heading(kind, _) => super::fresh::fresh(
                kind as u64,
                container(on_page_edge(super::archview::page_section(kind.heading())))
                    .height(Length::Fixed(item.height()))
                    .align_y(iced::alignment::Vertical::Bottom)
                    .padding(Padding {
                        bottom: HEADING_STEP,
                        ..Padding::ZERO
                    }),
            ),
            Listed::Term { at, lines } => super::fresh::fresh(
                (SECTIONS.len() + at) as u64,
                term_row(app, &glossary.terms()[at], lines, words),
            ),
        });
    }
    rows.push(space().height(under).into());
    page_scroll(Column::with_children(rows).width(Fill))
        .id(crate::ui::glossary_scroll_id())
        .on_scroll(|v| Message::Glossary(GlossaryMsg::Scrolled(v.absolute_offset().y)))
        .into()
}

/// One term's row, its words in `room`: the whole of it one row to press,
/// as a weak spot's is — its band, lit under the pointer, from one margin
/// of the page to the other, its words on the page's edges
/// (`PAGE_ROW_INSET`). Only its name pressed, the band lit round the name
/// alone, a title over prose that did nothing.
fn term_row<'a>(app: &'a App, term: &Term, lines: u16, room: f32) -> Element<'a, Message> {
    use super::steady::{elide_end, elide_start, width_of};
    // A folder is no file to open: its explanation, which is where its
    // definition comes from, is shown instead.
    let open = match (&app.proj.project, term.is_folder()) {
        (Some(project), true) => Message::Explain(ExplainMsg::Show(crate::explain::Node::Folder(
            project.root.join(&term.rel),
        ))),
        _ => Message::Editor(EditorMsg::OpenRel {
            rel: term.rel.clone(),
            line: Some(term.line),
        }),
    };
    // Its name's line is one line at any width, or the row's height were
    // not known before it is drawn: its kind whole, then its name — a
    // module's cut from its start, where its folders are, a type's from
    // its end — and its place in the room they leave, cut from its start
    // as a path is, or not set where that is a few letters.
    // (The line's steps: from its name to its kind, and one each side of
    // what holds its place off at the right.)
    let badge = term.shown_badge().to_string();
    let badge_w = width_of(&badge, ts::SMALL, crate::fonts::CODE);
    let name_room = (room - badge_w - 2.0 * HEAD_GAP).max(0.0);
    let name = match term.kind {
        TermKind::Module => elide_start(&term.name, ts::BASE, crate::fonts::UI, name_room),
        _ => elide_end(&term.name, ts::BASE, crate::fonts::UI, name_room),
    };
    let place_room = name_room - width_of(&name, ts::BASE, crate::fonts::UI) - HEAD_GAP;
    let place = (place_room >= PLACE_MIN).then(|| {
        text(elide_start(
            &term.location(),
            ts::CAPTION,
            crate::fonts::UI,
            place_room,
        ))
        .size(ts::CAPTION)
        .color(theme::dim())
        .wrapping(Wrapping::None)
    });
    // Its kind in the kind's colour, as the API docs draw it.
    let head = row![
        text(name)
            .size(ts::BASE)
            .color(theme::fg())
            .wrapping(Wrapping::None),
        text(badge)
            .size(ts::SMALL)
            .color(theme::kind_color(&term.badge))
            .font(crate::fonts::CODE)
            .wrapping(Wrapping::None),
        space().width(Fill),
    ]
    .push(place)
    .spacing(HEAD_GAP)
    .height(Length::Fixed(NAME_H))
    .align_y(iced::Center);
    let mut words = Column::new().push(head).push(space().height(NAME_GAP));
    for line in wrapped(&term.definition, room, ts::BODY) {
        words = words.push(
            text(line)
                .size(ts::BODY)
                .line_height(LineHeight::Absolute(LINE_H.into()))
                .color(theme::fg_muted())
                .wrapping(Wrapping::None),
        );
    }
    container(
        button(words)
            .style(theme::list_row(false))
            .width(Fill)
            .height(Length::Fixed(band_height(lines)))
            .padding([ROW_PAD, PAGE_ROW_INSET])
            .on_press(super::heard::row(|| term.name.clone(), open)),
    )
    .padding(Padding {
        right: PAGE_MARGIN - PAGE_ROW_INSET,
        bottom: ROW_GAP,
        ..Padding::ZERO
    })
    .into()
}

/// How long setting the whole of `app`'s glossary in a list `width` wide
/// takes: for a probe to print.
#[cfg(test)]
pub(crate) fn time_to_set(app: &App, width: f32) -> std::time::Duration {
    let glossary = app.glossary();
    let found = glossary.found("");
    let started = std::time::Instant::now();
    let _ = GlossaryList::of(&glossary, &found, width);
    started.elapsed()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A definition is broken between its words into lines that fit, a
    /// word wider than the room between its letters, and a script written
    /// without spaces between its characters — a closing mark never first
    /// on a line.
    #[test]
    fn a_definition_is_broken_into_lines_that_fit() {
        crate::fonts::load();
        let size = ts::BODY;
        let said = "The connection to the bridge in the node: commands out as Erlang terms";
        let whole = word_width(said, size);
        assert_eq!(wrapped(said, whole + 1.0, size), vec![said.to_string()]);
        for room in [120.0, 200.0, 333.0] {
            let lines = wrapped(said, room, size);
            assert!(lines.len() > 1, "{room}: {lines:?}");
            assert_eq!(lines.join(" "), said, "nothing lost at {room}");
            for line in &lines {
                // A word alone on its line is as wide as it is.
                assert!(
                    word_width(line, size) <= room + 1.0 || !line.contains(' '),
                    "{line:?} in {room}"
                );
            }
        }
        // A word wider than the room, by its letters.
        let path = "crates::clew-core::src::maps::routes_js";
        let lines = wrapped(path, 80.0, size);
        assert!(lines.len() > 1, "{lines:?}");
        assert_eq!(lines.concat(), path);
        assert!(
            lines.iter().all(|l| word_width(l, size) <= 81.0),
            "{lines:?}"
        );
        // Chinese breaks between its characters, its full stop kept with
        // the character before it.
        let zh = "这个模块负责读取项目的文档注释并建立术语表。";
        let lines = wrapped(zh, 70.0, size);
        assert!(lines.len() > 2, "{lines:?}");
        assert_eq!(lines.concat(), zh);
        assert!(lines.iter().all(|l| !l.starts_with('。')), "{lines:?}");
        assert_eq!(wrapped("", 100.0, size), vec![String::new()]);
    }

    /// What is in view is the rows that reach into it and its margin, with
    /// the room of the rest over and under them adding up to the whole.
    #[test]
    fn the_rows_in_view_stand_between_the_room_of_the_rest() {
        let row = Listed::Term { at: 0, lines: 1 };
        let mut list = GlossaryList::default();
        for at in 0..1000 {
            list.items
                .push((list.height, Listed::Term { at, lines: 1 }));
            list.height += row.height();
        }
        let tall = 400.0;
        // At its top: from the first, to past the view's end.
        let (first, last, over, under) = list.in_view(0.0, tall);
        assert_eq!((first, over), (0, 0.0));
        assert!(last < 40, "{last} rows built for one view");
        assert_eq!(under, list.height - last as f32 * row.height());
        // Scrolled far down: neither end, the same rows' room all told.
        let scroll = 20_000.0;
        let (first, last, over, under) = list.in_view(scroll, tall);
        assert!(first > 0 && last < 1000);
        let step = (STEP + 1) as f32 * row.height();
        assert!(over <= scroll - OVERSCAN && over > scroll - OVERSCAN - step);
        assert_eq!((first % STEP, last % STEP), (0, 0), "{first}..{last}");
        let built = (last - first) as f32 * row.height();
        assert!((over + built + under - list.height).abs() < 0.01);
        assert!(built >= tall + 2.0 * OVERSCAN - row.height());
        // At its end: to the last, nothing under.
        let (_, last, _, under) = list.in_view(list.height - tall, tall);
        assert_eq!((last, under), (1000, 0.0));
    }
}
