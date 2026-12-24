//! The weak spots page (see `app::weakspots`): the functions — and a
//! document's passages — that ask for attention first, each with why, a way
//! to its code and a question to Ask.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

use clew_core::weakspots::{Reason, Risk};

use crate::WeakMsg;

use super::docs_stats::{PAGE_MARGIN, PAGE_ROW_INSET, on_page_edge, page_frame, page_scroll};

/// A reason, in the reader's words: `212 lines`, `5 levels of nesting`,
/// `3 unwraps`, `changed in 24 commits`.
pub(crate) fn reason_words(reason: &Reason) -> String {
    match *reason {
        Reason::Long(n) => trn!("1 line", "{n} lines", n),
        Reason::Deep(n) => trn!("1 level of nesting", "{n} levels of nesting", n),
        Reason::Branchy(n) => trn!("1 branch", "{n} branches", n),
        Reason::Risky(risk, n) => match risk {
            Risk::Unwrap => trn!("1 unwrap", "{n} unwraps", n),
            Risk::Panic => trn!("1 panic", "{n} panics", n),
            Risk::Unsafe => trn!("1 unsafe block", "{n} unsafe blocks", n),
            Risk::Eval => trn!("runs text as code once", "runs text as code {n} times", n),
            Risk::Shell => trn!("1 shell command", "{n} shell commands", n),
            Risk::UnboundedCopy => trn!("1 unbounded copy", "{n} unbounded copies", n),
            Risk::Deserialize => trn!("1 deserialization", "{n} deserializations", n),
            Risk::RawHtml => trn!("writes raw HTML once", "writes raw HTML {n} times", n),
            Risk::CatchAll => trn!("1 catch-all", "{n} catch-alls", n),
            Risk::Sorry => trn!("1 unfinished proof", "{n} unfinished proofs", n),
            Risk::Unchecked => trn!("1 check turned off", "{n} checks turned off", n),
            Risk::NoPrimaryKey => tr!("no primary key").to_string(),
            Risk::UnindexedKey => trn!(
                "1 foreign key no index leads with",
                "{n} foreign keys no index leads with",
                n
            ),
            Risk::RlsOff => {
                tr!("row level security off, on in the schema's other tables").to_string()
            }
            Risk::DropsData => trn!(
                "drops data an earlier migration made",
                "drops data an earlier migration made, {n} times",
                n
            ),
            Risk::NotNullNoDefault => trn!(
                "adds a NOT NULL column with no default to a table with rows",
                "adds {n} NOT NULL columns with no default to a table with rows",
                n
            ),
            Risk::LowLevelCall => trn!("1 low-level call", "{n} low-level calls", n),
            Risk::TxOrigin => trn!("1 check of tx.origin", "{n} checks of tx.origin", n),
            Risk::LocksTable => trn!(
                "holds writes to a table while it works",
                "holds writes to a table while it works, {n} times",
                n
            ),
            Risk::UndefinedReference => {
                trn!("1 undefined reference", "{n} undefined references", n)
            }
            Risk::UndefinedCitation => trn!("1 undefined citation", "{n} undefined citations", n),
            Risk::DuplicateLabel => trn!("1 duplicate label", "{n} duplicate labels", n),
            Risk::DuplicateWork => trn!("1 duplicate entry", "{n} duplicate entries", n),
        },
        Reason::Swallowed(n) => trn!("swallows 1 error", "swallows {n} errors", n),
        Reason::Marked(n) => trn!("1 TODO or FIXME", "{n} TODOs or FIXMEs", n),
        Reason::Churn(n) => trn!("changed in 1 commit", "changed in {n} commits", n as usize),
    }
}

/// What a spot is called: its function's name; for the rest of a file,
/// its notes when they are all it has, else the code outside any function
/// (a template's raw HTML, a file-wide `@ts-nocheck`, a loose `sorry`), or
/// the text outside any section.
pub(crate) fn spot_name(spot: &clew_core::weakspots::Spot) -> String {
    if !spot.name.is_empty() {
        return spot.name.clone();
    }
    match (only_notes(spot), of_a_document(spot)) {
        (true, _) => tr!("notes in the file").to_string(),
        (false, true) => tr!("text outside any section").to_string(),
        (false, false) => tr!("code outside any function").to_string(),
    }
}

/// Whether a spot is of a text: a paper's section, not a program's function.
pub(crate) fn of_a_document(spot: &clew_core::weakspots::Spot) -> bool {
    crate::highlight::is_document(std::path::Path::new(&spot.rel))
}

/// Whether all a file's spot says is that notes were left in it.
pub(crate) fn only_notes(spot: &clew_core::weakspots::Spot) -> bool {
    spot.reasons
        .iter()
        .all(|r| matches!(r, Reason::Marked(_) | Reason::Churn(_)))
}

/// The page: what it is, then each spot, highest first.
pub(crate) fn weak_home(app: &App) -> Element<'_, Message> {
    let weak = &app.proj.weak;
    let close = || Message::Weak(WeakMsg::Close);
    // Measured again by itself when the project's files change
    // (`App::sync_read_pages`): a Refresh stood here to press. Said, over
    // the spots already shown, by the mark of work under way alone.
    let refresh = super::docs_stats::page_working(weak.building && weak.spots.is_some());
    // What was found, beside the title it counts and on its baseline, as
    // a graph's counts are beside its own: a grey sentence stood on a line
    // of its own under the header. A list cut at the most the page shows
    // says it is the worst of more: "150 spots" read as all there were.
    let counted = weak
        .spots
        .as_ref()
        .filter(|spots| !spots.is_empty())
        .map(|spots| {
            let found = if weak.more {
                tr!("{n} weakest spots", n = spots.len()).to_string()
            } else {
                trn!("1 spot", "{n} spots", spots.len())
            };
            counts_beside_title(vec![Count::of(found), Count::of(files_said(weak.files))])
        });
    let mut header =
        row![text(tr!("Weak Spots")).size(ts::HEADING).color(theme::fg())].align_y(iced::Center);
    if let Some(counted) = counted {
        header = header.push(counted);
    }
    let header = header
        .push(space().width(Fill))
        .push(refresh)
        .push(space().width(8))
        .push(super::chrome::close_button(close()));
    // Nothing found yet: looked for, centred as every page's wait is; or
    // why it could not be, in the colour failures are said in — it was a
    // dim line either way, a failure read as a page still loading.
    let Some(spots) = weak.spots.as_ref() else {
        let body: Element<'_, Message> = match (&weak.failed, weak.building) {
            (Some(why), _) => on_page_edge(super::docs_stats::page_failed(tr!(
                "No weak spots: {why}",
                why = why.clone()
            ))),
            (None, true) => on_page_edge(super::sidebar::loading_state(
                Glyph::WeakSpots,
                tr!("Looking for Weak Spots…"),
            )),
            // Nothing: a bare space the column skips. Set on the page's
            // edge, it would be a part, a gap kept under the header.
            (None, false) => space().height(0).into(),
        };
        return page_frame(column![on_page_edge(header), body].spacing(14));
    };
    if spots.is_empty() {
        // An empty result as every view's is: its sign and its title,
        // centred — a dim sentence at the page's top read as a page still
        // loading.
        return page_frame(
            column![
                on_page_edge(header),
                on_page_edge(super::sidebar::empty_state(
                    Glyph::CheckCircle,
                    tr!("Nothing Stands Out"),
                    "",
                    None
                )),
            ]
            .spacing(14),
        );
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    for (i, spot) in spots.iter().enumerate() {
        let name = spot_name(spot);
        // A function's name is in the code's letters; what stands in for
        // one ("notes in the file") is the page's own words, in its own,
        // and so is a section's title.
        let file = std::path::Path::new(&spot.rel);
        let named = !spot.name.is_empty() && super::panes::named_in_code(file, &spot.kind);
        let name_font = if named {
            crate::fonts::CODE
        } else {
            crate::fonts::UI
        };
        let place = format!("{}:{}", spot.rel, spot.line);
        let chips = Row::with_children(spot.reasons.iter().map(|r| {
            container(
                text(reason_words(r))
                    .size(ts::CAPTION)
                    .color(theme::fg_muted())
                    .wrapping(Wrapping::None),
            )
            .padding(theme::chip_pad(6.0))
            .style(theme::chip)
            .into()
        }))
        .spacing(4)
        .wrap();
        let open = button(
            column![
                row![
                    text(name.clone())
                        .size(ts::BASE)
                        .font(name_font)
                        .color(theme::fg())
                        .wrapping(Wrapping::None),
                    text(place)
                        .size(ts::SMALL)
                        .color(theme::dim())
                        .wrapping(Wrapping::None),
                ]
                .spacing(10)
                .align_y(iced::Center),
                chips,
            ]
            .spacing(4),
        )
        .style(theme::list_row(false))
        .width(Fill)
        // Its band out in the page's margin, its words on the page's edge
        // under the title, as every page's rows are.
        .padding([6.0, PAGE_ROW_INSET])
        .on_press(super::heard::row(
            || name.clone(),
            Message::Weak(WeakMsg::Open(i)),
        ));
        // Its question to the AI: Ask's own mark at the row's end, named
        // where the pointer rests, in the square of the page's × and under
        // it. "Ask Why" was written out at the end of every row, a column
        // of the same two words down the page.
        let ask = super::chrome::beside_close(
            Glyph::AskAi,
            tr!("Ask Why"),
            tr!("Ask Why"),
            Some(Message::Weak(WeakMsg::AskWhy(i))),
            false,
        );
        rows.push(row![open, ask].spacing(8).align_y(iced::Center).into());
    }
    page_frame(
        column![
            on_page_edge(header),
            // Each row to the page's right edge, its Ask Why under the
            // ×; the bar past them, at the page's own edge: in line with
            // the rows' ends, it was drawn over the button.
            page_scroll(
                container(Column::with_children(rows).spacing(2).width(Fill)).padding(Padding {
                    right: PAGE_MARGIN,
                    ..Padding::ZERO
                }),
            ),
        ]
        .spacing(12),
    )
}
