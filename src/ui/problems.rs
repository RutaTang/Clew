//! The Problems view (`app::problems`): what the language servers say is
//! wrong — of the file being read or, file by file, of the project — under
//! a search of them, each a row that goes to its place.

use super::sidebar::{SIDE_PAD, record_empty, record_head, search_box, search_words};
use super::*;
use crate::app::problems::Problem;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

/// The colour a problem as grave as `severity` is said in, its underline's
/// in the code: an error's, a warning's, and a note's or a hint's.
pub(crate) fn severity_color(severity: u8) -> iced::Color {
    match severity {
        1 => theme::danger(),
        2 => theme::warning(),
        _ => theme::info(),
    }
}

/// The mark a problem as grave as `severity` is listed under, and counted
/// under in the status bar, in `color` and `size` across: a cross in a
/// circle for an error, the octagon a plugin's page calls "warning", a
/// note's "i". No triangle: that is the Weak Spots', what the AI thinks
/// may be wrong, where these are what a compiler says is. They were
/// characters ("✘", "⚠"), which each system drew from whatever font of
/// its own had them — the warning a colour picture, a note's a blue
/// square.
pub(crate) fn severity_icon<'a>(
    severity: u8,
    color: iced::Color,
    size: f32,
) -> Element<'a, Message> {
    // The three at one size: each framed as much closer as it is drawn
    // smaller in its grid than the cross's circle, 18 across (the octagon
    // 17.5, the note's circle 16).
    let (glyph, across) = match severity {
        1 => (Glyph::CircleX, 18.0),
        2 => (Glyph::Alert, 17.5),
        _ => (Glyph::Info, 16.0),
    };
    let side = MARK_VIEW * across / 18.0;
    let edge = 12.0 - side / 2.0;
    glyph::icon_framed(glyph, color, size, [edge, edge, side])
}

/// How much of a mark's 24-unit grid is drawn, about its middle
/// ([`glyph::icon_framed`]): its ink, 18 across, and room for its stroke.
const MARK_VIEW: f32 = 21.0;
/// A mark's size in a row of the list.
const MARK_SIZE: f32 = 13.0;

/// What a problem as grave as `severity` is called.
fn severity_name(severity: u8) -> &'static str {
    match severity {
        1 => tr!("Error"),
        2 => tr!("Warning"),
        _ => tr!("Info"),
    }
}

/// The room a row's mark has at its start.
const MARK_W: f32 = 14.0;
/// The room its line number has after the mark, set to the right as a
/// gutter's numbers are, and the room between that and what is said.
const LINE_W: f32 = 26.0;
const LINE_GAP: f32 = 8.0;
/// A row's padding inside its band, left and right.
const ROW_PAD: f32 = 4.0;
/// The most lines of a problem's words a row says: a compiler's message
/// may run to a page, said whole where it is underlined.
const WORDS_LINES: usize = 3;
const WORDS_LINE: f32 = 1.3;

/// Whether a problem is one the search finds: every word typed is in what
/// it says, who said it, or its file's path, in any case.
fn problem_found(problem: &Problem<'_>, words: &[String]) -> bool {
    let origin = problem.said.origin().unwrap_or_default();
    let said = format!("{}\n{origin}\n{}", problem.said.message, problem.rel).to_lowercase();
    words.iter().all(|word| said.contains(word.as_str()))
}

/// The Problems view: what the language servers say is wrong, in the
/// open file or, file by file, in the project, under a search of them, the
/// switch between the two, and the choice of all, the errors or the
/// warnings. That a server is still at work is the status bar's to say:
/// until it has spoken the list's place is empty, and "No Diagnosis" is
/// said of what it found none in.
pub(crate) fn problems_tab(app: &App) -> Element<'_, Message> {
    use crate::{ProblemFilter, ReadLevel};
    const GLYPH: Glyph = Glyph::CircleX;
    // No project: none of its files to speak of.
    if app.proj.project.is_none() {
        return empty_state(GLYPH, tr!("No Diagnosis"), "", None);
    }
    let level = app.proj.problems_level;
    let filter = app.proj.problems_filter;
    let all = app.problems(level);
    let none_known = all.is_empty();
    let words = search_words(&app.proj.problems_query);
    let found: Vec<Problem<'_>> = all
        .into_iter()
        .filter(|problem| problem_found(problem, &words))
        .collect();
    let counted = |severity: u8| found.iter().filter(|p| p.said.severity == severity).count();
    let head = record_head(
        search_box(
            tr!("Search Diagnosis"),
            &app.proj.problems_query,
            Some(super::problems_search_id()),
            |query| Message::Reading(ReadingMsg::ProblemsSearch(query)),
            None,
            Message::Reading(ReadingMsg::ProblemsSearch(String::new())),
            None,
        ),
        level,
        |level| Message::Reading(ReadingMsg::ProblemsLevel(level)),
        Some(filter_switch(filter, counted(1), counted(2))),
    );
    if level == ReadLevel::File && app.active_viewer().is_none() {
        return record_empty(head, GLYPH, tr!("No File Open"));
    }
    if none_known {
        return match app.problems_coming(level) {
            true => column![head, space().height(Fill)].into(),
            false => record_empty(head, GLYPH, tr!("No Diagnosis")),
        };
    }
    let found: Vec<Problem<'_>> = found
        .into_iter()
        .filter(|problem| filter.shows(problem.said.severity))
        .collect();
    if found.is_empty() {
        let (glyph, title) = match filter {
            ProblemFilter::Errors if words.is_empty() => (GLYPH, tr!("No Errors")),
            ProblemFilter::Warnings if words.is_empty() => (GLYPH, tr!("No Warnings")),
            _ => (Glyph::Search, tr!("No Matches")),
        };
        return record_empty(head, glyph, title);
    }
    // What a row's words have beside its mark and its line, inside the
    // list's inset.
    let room =
        (app.sidebar_width - 2.0 * SIDE_PAD - 2.0 * ROW_PAD - MARK_W - LINE_W - LINE_GAP).max(0.0);
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    let mut last_rel: Option<String> = None;
    for problem in found {
        // The project's, each file's under its name; the open file's need
        // none over them.
        if level == ReadLevel::Project && last_rel.as_deref() != Some(problem.rel.as_str()) {
            last_rel = Some(problem.rel.clone());
            rows.push(file_header(&problem.rel));
        }
        rows.push(problem_row(problem, room));
    }
    column![
        head,
        scrollable(
            Column::with_children(rows)
                .width(Fill)
                .padding([0.0, SIDE_PAD])
        )
        .id(super::problems_list_id())
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
    ]
    .into()
}

/// The choice of all that is listed, its errors or its warnings: the
/// view's third switch, as Progress has its own — the two drawn as the
/// rows' own marks, each with how many the list has of it (what the
/// search leaves), and named where the pointer rests. In words, "Warnings"
/// had no room in a third of a narrow sidebar, and its French none in a
/// wide one.
fn filter_switch<'a>(
    filter: crate::ProblemFilter,
    errors: usize,
    warnings: usize,
) -> Element<'a, Message> {
    use crate::ProblemFilter;
    let font = |chosen: bool| match chosen {
        true => crate::fonts::UI_MEDIUM,
        false => crate::fonts::UI,
    };
    let side = |content: Element<'a, Message>, name: &str, which: ProblemFilter| {
        let chosen = filter == which;
        let press = (!chosen)
            .then(|| super::heard::said(name, Message::Reading(ReadingMsg::ProblemsFilter(which))));
        button(container(content).center_x(Fill).center_y(Fill))
            .style(theme::segment(chosen))
            .padding([0, 4])
            .width(Fill)
            .height(Length::Fixed(super::form::ACROSS_SIDE_H))
            .on_press_maybe(press)
    };
    let marked = |severity: u8, n: usize, name: &'static str, which: ProblemFilter| {
        // None of them: its mark as quiet as the status bar's is.
        let color = match n {
            0 => theme::fg_muted(),
            _ => severity_color(severity),
        };
        let content = row![
            super::chrome::level_mark(
                severity_icon(severity, color, MARK_SIZE),
                MARK_SIZE,
                ts::SMALL
            ),
            super::chrome::level_text(n.to_string(), ts::SMALL)
                .font(font(filter == which))
                .wrapping(Wrapping::None),
        ]
        .spacing(5);
        super::toolbar::tip_at(
            side(content.into(), name, which),
            name,
            None,
            tooltip::Position::Bottom,
        )
    };
    // On the counts' baseline, beside them.
    let all = super::chrome::level_text(tr!("All"), ts::SMALL)
        .font(font(filter == ProblemFilter::All))
        .wrapping(Wrapping::None);
    container(
        row![
            side(all.into(), tr!("All"), ProblemFilter::All),
            marked(1, errors, tr!("Errors"), ProblemFilter::Errors),
            marked(2, warnings, tr!("Warnings"), ProblemFilter::Warnings),
        ]
        .spacing(2),
    )
    .padding(2)
    .width(Fill)
    .style(theme::trough)
    .into()
}

/// A file's name over its problems, as the Notes view heads a file's
/// notes ([`group_header`]), from words of its own.
fn file_header<'a>(rel: &str) -> Element<'a, Message> {
    let name = rel.rsplit_once('/').map_or(rel, |(_, name)| name);
    container(
        row![
            super::file_icon::file_icon(name, 12.0, theme::dim()),
            text(crate::highlight::in_order(rel).into_owned())
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .wrapping(Wrapping::None),
        ]
        .spacing(5)
        .align_y(iced::Center),
    )
    .padding(Padding {
        top: 8.0,
        right: 6.0,
        bottom: 2.0,
        left: 8.0,
    })
    .clip(true)
    .into()
}

/// A problem's row: its mark, in its colour, the line it is on, and what
/// its server says — the first lines of it — over who said it and under
/// what code, what to look it up by. The whole row is one button, which
/// goes to its place.
fn problem_row<'a>(problem: Problem<'_>, room: f32) -> Element<'a, Message> {
    let said = problem.said;
    let words = problem.words();
    let place = format!(
        "{}, {} {}: {words}",
        severity_name(said.severity),
        problem.rel,
        said.line + 1
    );
    let mark = container(severity_icon(
        said.severity,
        severity_color(said.severity),
        MARK_SIZE,
    ))
    .width(MARK_W);
    let number = container(
        super::chrome::level_text((said.line + 1).to_string(), ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None),
    )
    .width(LINE_W)
    .align_x(iced::Right);
    let cut = super::steady::cut_lines(
        &words,
        room,
        WORDS_LINES,
        ts::BODY,
        WORDS_LINE,
        crate::fonts::UI,
    );
    let mut what = column![
        text(cut)
            .size(ts::BODY)
            .line_height(WORDS_LINE)
            .wrapping(Wrapping::WordOrGlyph)
    ]
    .spacing(1)
    .width(Fill);
    if let Some(origin) = said.origin() {
        let origin = super::steady::cut(&origin, room, ts::SMALL, crate::fonts::UI);
        what = what.push(
            text(origin)
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        );
    }
    // The mark and the number on the first line of the words, their
    // middles on the middle of its capitals and figures, each a whole
    // number of pixels down. Centred in a box as high as that line they
    // stood on the line's middle, which its words are over: the mark hung
    // a pixel under the number and the words.
    let first_line = ts::BODY * WORDS_LINE;
    let level = ts::INTER.figures_middle(ts::BODY, first_line);
    let lead = |part: Element<'a, Message>, middle: f32| {
        container(part)
            .height(first_line)
            .padding(iced::padding::top((level - middle).round().max(0.0)))
    };
    let number_middle = ts::INTER.figures_middle(ts::SMALL, ts::level(ts::SMALL));
    let open = Message::Reading(ReadingMsg::ProblemOpen {
        abs: problem.abs.clone(),
        line: said.line,
        character: said.char_start,
        encoding: problem.encoding,
    });
    button(
        row![
            lead(mark.into(), MARK_SIZE / 2.0),
            lead(number.into(), number_middle),
            space().width(LINE_GAP),
            what
        ]
        .width(Fill),
    )
    .style(theme::list_row(false))
    .width(Fill)
    .padding([3.0, ROW_PAD])
    .on_press(super::heard::row(move || place.clone(), open))
    .into()
}
