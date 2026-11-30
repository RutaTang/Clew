//! The weak spots page (see `app::weakspots`): the functions that ask for
//! attention first, each with why, a way to its code and a question to Ask.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

use clew_core::weakspots::{Reason, Risk};

use crate::WeakMsg;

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
            Risk::LocksTable => trn!(
                "holds writes to a table while it works",
                "holds writes to a table while it works, {n} times",
                n
            ),
        },
        Reason::Swallowed(n) => trn!("swallows 1 error", "swallows {n} errors", n),
        Reason::Marked(n) => trn!("1 TODO or FIXME", "{n} TODOs or FIXMEs", n),
        Reason::Churn(n) => trn!("changed in 1 commit", "changed in {n} commits", n as usize),
    }
}

/// What a spot is called: its function's name; for the rest of a file,
/// its notes when they are all it has, else the code outside any function
/// (a template's raw HTML, a file-wide `@ts-nocheck`, a loose `sorry`).
pub(crate) fn spot_name(spot: &clew_core::weakspots::Spot) -> String {
    if !spot.name.is_empty() {
        return spot.name.clone();
    }
    match only_notes(spot) {
        true => tr!("notes in the file").to_string(),
        false => tr!("code outside any function").to_string(),
    }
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
    let refresh = super::toolbar::busy_action(
        Glyph::Refresh,
        tr!("Refresh"),
        Some(Message::Weak(WeakMsg::Refresh)),
        weak.building,
    );
    let header = row![
        text(tr!("Weak Spots")).size(ts::HEADING).color(theme::fg()),
        space().width(Fill),
        refresh,
        space().width(8),
        super::chrome::close_button(close()),
    ]
    .align_y(iced::Center);
    let Some(spots) = weak.spots.as_ref() else {
        let words = match (&weak.failed, weak.building) {
            (Some(why), _) => tr!("No weak spots: {why}", why = why.clone()),
            (None, true) => tr!("Looking for weak spots…").to_string(),
            (None, false) => String::new(),
        };
        return container(
            column![header, text(words).size(ts::BASE).color(theme::dim())].spacing(14),
        )
        .width(Fill)
        .height(Fill)
        .padding([20, 28])
        .into();
    };
    if spots.is_empty() {
        // An empty result as every view's is: its sign, its title and what
        // was looked for, centred — a dim sentence at the page's top read
        // as a page still loading.
        let looked_for = tr!(
            "No function is over {lines} lines, nests {depth} or more levels deep, has more than {branches} branches, or makes a risky call such as eval or a shell command.",
            lines = clew_core::weakspots::LONG_LINES,
            depth = clew_core::weakspots::DEEP_NESTING,
            branches = clew_core::weakspots::MANY_BRANCHES
        );
        return container(
            column![
                header,
                super::sidebar::empty_state(
                    Glyph::CheckCircle,
                    tr!("Nothing stands out"),
                    &looked_for,
                    None
                ),
            ]
            .spacing(14),
        )
        .width(Fill)
        .height(Fill)
        .padding([20, 28])
        .into();
    }
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    for (i, spot) in spots.iter().enumerate() {
        let name = spot_name(spot);
        let place = format!("{}:{}", spot.rel, spot.line);
        let chips = Row::with_children(spot.reasons.iter().map(|r| {
            container(
                text(reason_words(r))
                    .size(ts::CAPTION)
                    .color(theme::fg_muted())
                    .wrapping(Wrapping::None),
            )
            .padding([1, 6])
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
                        .font(crate::fonts::CODE)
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
        .padding([6, 8])
        .on_press(super::heard::row(
            || name.clone(),
            Message::Weak(WeakMsg::Open(i)),
        ));
        let ask = button(text(tr!("Ask why")).size(ts::SMALL))
            .style(theme::toolbar_button)
            .padding([3, 10])
            .on_press(super::heard::said(
                tr!("Ask why"),
                Message::Weak(WeakMsg::AskWhy(i)),
            ));
        rows.push(row![open, ask].spacing(8).align_y(iced::Center).into());
    }
    let count = text(trn!(
        "1 spot in {files} files checked",
        "{n} spots in {files} files checked",
        spots.len(),
        files = weak.files
    ))
    .size(ts::SMALL)
    .color(theme::dim());
    container(
        column![
            header,
            count,
            scrollable(Column::with_children(rows).spacing(2).width(Fill))
                .direction(thin_scroll())
                .style(theme::overlay_scrollbar)
                .height(Fill),
        ]
        .spacing(12),
    )
    .width(Fill)
    .height(Fill)
    .padding([20, 28])
    .into()
}
