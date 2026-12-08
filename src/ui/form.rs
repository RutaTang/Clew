//! The settings' form, which every page of Settings is built from: a page
//! is groups, each a title over a card of rows; a row is what it sets (and
//! a line under that) at the left and the control at the right, or one of
//! several choices, marked as a radio's, the whole row picking it.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

/// Room inside a group's card, at either side of its rows.
const ROW_PAD_X: f32 = 14.0;
/// Room above and below a row's words.
const ROW_PAD_Y: f32 = 10.0;
/// The column a [`field`] row's label takes.
pub(crate) const LABEL_W: f32 = 148.0;
/// Room between a page's groups.
const GROUP_GAP: f32 = 24.0;
/// Width of a picker at a row's right.
pub(crate) const PICK_W: f32 = 220.0;
/// A radio's mark, and the dot in it once chosen.
const RADIO: f32 = 16.0;
const RADIO_DOT: f32 = 8.0;
/// A tick box's side, and the room between it and its label: one size
/// wherever there is one (it was 14, 15 and 16 px, 6 to 10 from its words).
pub(crate) const CHECK: f32 = 15.0;
pub(crate) const CHECK_GAP: f32 = 8.0;
/// The switch: its track, and the knob in it.
pub(crate) const SWITCH_W: f32 = 26.0;
pub(crate) const SWITCH_H: f32 = 16.0;
const SWITCH_KNOB: f32 = 12.0;

/// A page: its parts — groups, and notes between them — [`GROUP_GAP`]
/// apart.
pub(crate) fn page<'a>(parts: Vec<Element<'a, Message>>) -> Element<'a, Message> {
    Column::with_children(parts)
        .spacing(GROUP_GAP)
        .width(Fill)
        .into()
}

/// A group: `title` (with `aside` at its right — something that acts on
/// the whole group), what it is for (`info`) behind an ⓘ beside it, then
/// its rows in a card with a hairline between each. An empty title shows
/// the card alone, `info` over it.
pub(crate) fn group<'a>(
    title: &str,
    info: Option<String>,
    aside: Option<Element<'a, Message>>,
    rows: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    group_with(title, info, None, aside, rows)
}

/// [`group`] with `note` said under its title: how it stands — none yet, a
/// failure, what is still being checked — which is not to be looked for
/// behind an ⓘ.
pub(crate) fn group_note<'a>(
    title: &str,
    note: Option<String>,
    aside: Option<Element<'a, Message>>,
    rows: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    group_with(title, None, note, aside, rows)
}

/// [`group`] with both: what it is for behind an ⓘ, how it stands under it.
pub(crate) fn group_with<'a>(
    title: &str,
    info: Option<String>,
    about: Option<String>,
    aside: Option<Element<'a, Message>>,
    rows: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut col = Column::new().spacing(8).width(Fill);
    // With no title to stand beside, what it is for is said over the card.
    let (info, about) = match (title.is_empty(), info, about) {
        (true, Some(info), None) => (None, Some(info)),
        (true, Some(info), Some(about)) => (None, Some(format!("{info} {about}"))),
        (_, info, about) => (info, about),
    };
    if !title.is_empty() || aside.is_some() {
        let mut head = row![
            text(title.to_string())
                .size(ts::BASE)
                .font(crate::fonts::UI_MEDIUM)
                .color(theme::fg()),
        ]
        .spacing(4)
        .align_y(iced::Center);
        if let Some(info) = info {
            head = head.push(super::toolbar::info_tip(
                crate::i18n::quoted(&info).into_owned(),
            ));
        }
        head = head.push(space().width(Fill));
        if let Some(aside) = aside {
            head = head.push(aside);
        }
        let mut top = column![head].spacing(2);
        if let Some(about) = about {
            top = top.push(note(about));
        }
        // On the card's own left edge, as the page's notes are: set in by
        // 2, a group's title and caption stood a hair right of the intro
        // and footer lines between the cards.
        col = col.push(top);
    } else if let Some(about) = about {
        col = col.push(note(about));
    }
    if !rows.is_empty() {
        let mut card = Column::new().width(Fill);
        let count = rows.len();
        for (i, r) in rows.into_iter().enumerate() {
            card = card.push(r);
            if i + 1 < count {
                card = card.push(container(rule()).padding(Padding {
                    left: ROW_PAD_X,
                    ..Padding::ZERO
                }));
            }
        }
        col = col.push(container(card).width(Fill).style(theme::form_card));
    }
    col.into()
}

/// A hairline across a card, between two of its rows. In dark, a wash of
/// the text over the card, as a tooltip's edge is: the page's hairline,
/// tuned for the page, was all but the card's own grey on it and the rows
/// ran together. In light the hairline reads, and stays.
fn rule<'a>() -> Element<'a, Message> {
    container(space().width(Fill).height(1))
        .width(Fill)
        .height(1)
        .style(|_: &iced::Theme| container::Style {
            background: Some(
                if theme::is_light() {
                    theme::hairline()
                } else {
                    theme::wash(0.08)
                }
                .into(),
            ),
            ..Default::default()
        })
        .into()
}

/// What a row sets, and under it `about`.
fn label<'a>(label: String, about: Option<String>) -> Element<'a, Message> {
    label_saying(label, about, false)
}

/// [`label`], its line under the name what is wrong (in the danger colour)
/// when `wrong`.
fn label_saying<'a>(label: String, about: Option<String>, wrong: bool) -> Element<'a, Message> {
    label_full(label, None, about, wrong)
}

/// [`label_saying`], what it is for (`info`) behind an ⓘ beside its name.
fn label_full<'a>(
    label: String,
    info: Option<String>,
    about: Option<String>,
    wrong: bool,
) -> Element<'a, Message> {
    let name: Element<'a, Message> = match info {
        Some(info) => row![
            text(label).size(ts::BASE).color(theme::fg()),
            super::toolbar::info_tip(crate::i18n::quoted(&info).into_owned()),
        ]
        .spacing(4)
        .align_y(iced::Center)
        .into(),
        None => text(label).size(ts::BASE).color(theme::fg()).into(),
    };
    let mut col = column![name].spacing(2);
    if let Some(about) = about {
        // Its names in the reader's quotation marks, not backticks.
        let about = crate::i18n::quoted(&about).into_owned();
        col = col.push(
            text(about)
                .size(ts::SMALL)
                .color(if wrong { theme::danger() } else { theme::dim() })
                .wrapping(Wrapping::WordOrGlyph),
        );
    }
    col.into()
}

/// Something said in a group under the row it is about, padded as the
/// group's rows are.
pub(crate) fn row_of<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content)
        .width(Fill)
        .padding([ROW_PAD_Y, ROW_PAD_X])
        .into()
}

/// A row: `label` and under it `about` at the left, `control` at the right.
pub(crate) fn item<'a>(
    name: impl Into<String>,
    about: Option<String>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    item_saying(name, about, false, control)
}

/// [`item`] whose name says what it is for behind an ⓘ (`info`), not in a
/// line under it; `about` under it is how it stands, if anything.
pub(crate) fn item_info<'a>(
    name: impl Into<String>,
    info: impl Into<String>,
    about: Option<String>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let name = name.into();
    let control = super::jump::field_named(control, &name);
    row![
        container(label_full(name, Some(info.into()), about, false)).width(Fill),
        control,
    ]
    .spacing(16)
    .align_y(iced::Center)
    .padding([ROW_PAD_Y, ROW_PAD_X])
    .into()
}

/// [`item`] whose `about` says what went wrong (`wrong`): in the danger
/// colour, as [`field_wrong`] says it — a failure said in the grey of a
/// hint read as one.
pub(crate) fn item_saying<'a>(
    name: impl Into<String>,
    about: Option<String>,
    wrong: bool,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    // A field in the row is named by it, for the ring: its placeholder is
    // an example, not what it is.
    let name = name.into();
    let control = super::jump::field_named(control, &name);
    row![
        container(label_saying(name, about, wrong)).width(Fill),
        control,
    ]
    .spacing(16)
    .align_y(iced::Center)
    .padding([ROW_PAD_Y, ROW_PAD_X])
    .into()
}

/// A row whose control wants the width (a typed field, a list of chips):
/// `label` in a column of its own ([`LABEL_W`]), the control taking the
/// rest, their first lines level. A control of its own width (a picker, a
/// button) ends at the card's right edge, as every row's control does
/// ([`at_end`]); a typed field fills the column.
pub(crate) fn field<'a>(
    name: impl Into<String>,
    about: Option<String>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let name = name.into();
    let control = super::jump::field_named(control, &name);
    row![
        container(label(name, about))
            .width(LABEL_W)
            .padding(Padding {
                top: VALUE_TOP,
                ..Padding::ZERO
            }),
        at_end(control),
    ]
    .spacing(12)
    .padding([ROW_PAD_Y - 2.0, ROW_PAD_X])
    .into()
}

/// [`field`], what goes in it behind an ⓘ beside its name.
pub(crate) fn field_info<'a>(
    name: impl Into<String>,
    info: impl Into<String>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let name = name.into();
    let control = super::jump::field_named(control, &name);
    row![
        container(label_full(name, Some(info.into()), None, false))
            .width(LABEL_W)
            .padding(Padding {
                top: VALUE_TOP,
                ..Padding::ZERO
            }),
        at_end(control),
    ]
    .spacing(12)
    .padding([ROW_PAD_Y - 2.0, ROW_PAD_X])
    .into()
}

/// `control` in the rest of a [`field`]'s row, at its right end: a picker
/// or a button there ends at the card's edge, as Appearance's pickers and
/// Test connection do; a typed field, as wide as the column, fills it. Set
/// at the column's start, Provider's picker and the Rust target's sat under
/// the labels' end, a card's width from the pickers on the next page.
pub(crate) fn at_end<'a>(control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(control)
        .width(Fill)
        .align_x(iced::alignment::Horizontal::Right)
        .into()
}

/// [`field`] whose typed value is wrong: `problem` said under its name in
/// the danger colour, as the Connect form says a field it needs — the field
/// itself marked by its caller ([`theme::input_marked`]).
pub(crate) fn field_wrong<'a>(
    name: impl Into<String>,
    problem: String,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let name = name.into();
    let control = super::jump::field_named(control, &name);
    row![
        container(label_saying(name, Some(problem), true))
            .width(LABEL_W)
            .padding(Padding {
                top: VALUE_TOP,
                ..Padding::ZERO
            }),
        at_end(control),
    ]
    .spacing(12)
    .padding([ROW_PAD_Y - 2.0, ROW_PAD_X])
    .into()
}

/// [`field`] whose value is words, not a control: set down to the line its
/// label is on (the label is set down to a control's text; words beside it
/// sat 7 above).
pub(crate) fn field_text<'a>(
    name: impl Into<String>,
    about: Option<String>,
    words: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    // Words read from the column's start, not set at its end as a
    // control is ([`at_end`]).
    field(
        name,
        about,
        container(words.into()).width(Fill).padding(Padding {
            top: VALUE_TOP,
            ..Padding::ZERO
        }),
    )
}

/// How far a field's label sits below the top of its row: a control's
/// text's place in the control.
pub(crate) const VALUE_TOP: f32 = 7.0;

/// The space above and below a chip's words (a feature, a build tag).
pub(crate) const CHIP_PAD_Y: f32 = 3.0;

/// [`field`] whose control starts with a line of chips: set down so the
/// chips' words are on the label's line. Beside a typed field's label they
/// sat 4 above it.
pub(crate) fn field_chips<'a>(
    name: impl Into<String>,
    about: Option<String>,
    chips: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    // From the column's start, as words are ([`field_text`]).
    field(
        name,
        about,
        container(chips.into()).width(Fill).padding(Padding {
            top: VALUE_TOP - CHIP_PAD_Y,
            ..Padding::ZERO
        }),
    )
}

/// A row of its own content, padded as the others are.
pub(crate) fn plain<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content.into())
        .width(Fill)
        .padding([ROW_PAD_Y, ROW_PAD_X])
        .into()
}

/// One of several choices: a radio's mark, `name`, and under it `detail`;
/// pressing the row picks it.
pub(crate) fn choice<'a>(
    name: impl Into<String>,
    detail: Option<Element<'a, Message>>,
    chosen: bool,
    msg: Message,
) -> Element<'a, Message> {
    choice_with(name, detail, chosen, msg, None)
}

/// [`choice`], with `trailing` at its right — something of the choice's
/// own to press (its download, say), outside the part that picks it.
pub(crate) fn choice_with<'a>(
    name: impl Into<String>,
    detail: Option<Element<'a, Message>>,
    chosen: bool,
    msg: Message,
    trailing: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let name = name.into();
    let msg = super::heard::said(&name, msg);
    let mut words = column![text(name).size(ts::BASE).color(theme::fg())].spacing(2);
    if let Some(detail) = detail {
        words = words.push(detail);
    }
    let pick = button(
        row![radio(chosen), words.width(Fill)]
            .spacing(10)
            .align_y(iced::Center),
    )
    .style(theme::form_choice)
    .width(Fill)
    .padding([ROW_PAD_Y - 2.0, ROW_PAD_X])
    .on_press(msg);
    match trailing {
        None => pick.into(),
        Some(trailing) => row![
            pick,
            container(trailing).padding(Padding {
                right: ROW_PAD_X,
                ..Padding::ZERO
            }),
        ]
        .align_y(iced::Center)
        .into(),
    }
}

/// A radio's mark: a ring, lit with a dot in it once chosen.
pub(crate) fn radio<'a>(on: bool) -> Element<'a, Message> {
    let dot =
        container(space().width(RADIO_DOT).height(RADIO_DOT)).style(move |_: &iced::Theme| {
            container::Style {
                background: on.then(|| theme::accent().into()),
                border: iced::Border {
                    radius: (RADIO_DOT / 2.0).into(),
                    ..Default::default()
                },
                ..Default::default()
            }
        });
    container(dot)
        .width(RADIO)
        .height(RADIO)
        .center_x(RADIO)
        .center_y(RADIO)
        .style(move |_: &iced::Theme| container::Style {
            background: Some(theme::bg().into()),
            border: iced::Border {
                radius: (RADIO / 2.0).into(),
                width: 1.5,
                color: if on {
                    theme::accent()
                } else {
                    theme::wash(0.28)
                },
            },
            ..Default::default()
        })
        .into()
}

/// A switch: its track, the knob in from the end it is at; pressing it
/// sends `msg`.
pub(crate) fn switch<'a>(on: bool, msg: Message) -> Press<'a> {
    let knob = container(space().width(SWITCH_KNOB).height(SWITCH_KNOB)).style(theme::switch_knob);
    button(
        container(knob)
            .width(Fill)
            .height(Fill)
            .padding((SWITCH_H - SWITCH_KNOB) / 2.0)
            .align_x(if on {
                iced::alignment::Horizontal::Right
            } else {
                iced::alignment::Horizontal::Left
            }),
    )
    .width(Length::Fixed(SWITCH_W))
    .height(Length::Fixed(SWITCH_H))
    .padding(0)
    .style(theme::switch(on))
    .on_press(msg)
}

/// A row that turns something on or off: `name`, `about`, and a switch.
pub(crate) fn toggle<'a>(
    name: impl Into<String>,
    about: Option<String>,
    on: bool,
    msg: fn(bool) -> Message,
) -> Element<'a, Message> {
    let name = name.into();
    super::heard::switch(&name, on, msg);
    item(name, about, switch(on, msg(!on)))
}

/// [`toggle`], what it does behind an ⓘ beside its name: a line under
/// every switch was read once and then stood in the way.
pub(crate) fn toggle_info<'a>(
    name: impl Into<String>,
    info: impl Into<String>,
    on: bool,
    msg: fn(bool) -> Message,
) -> Element<'a, Message> {
    let name = name.into();
    super::heard::switch(&name, on, msg);
    item_info(name, info, None, switch(on, msg(!on)))
}

/// A group with nothing in it: one dim row in its card, as a list with
/// no rows says so.
pub(crate) fn none<'a>() -> Element<'a, Message> {
    plain(note(tr!("None")))
}

/// A group's `rows`, or [`none`] where it has none.
pub(crate) fn or_none<'a>(rows: Vec<Element<'a, Message>>) -> Vec<Element<'a, Message>> {
    if rows.is_empty() { vec![none()] } else { rows }
}

/// Nothing matches what a page's list was searched for: the app's empty
/// state — its icon over "No Matches" — at the top of the room the list
/// had (a page scrolls, and has no middle to stand in).
pub(crate) fn no_matches<'a>() -> Element<'a, Message> {
    container(
        column![
            glyph::icon(Glyph::Search, theme::empty_state_icon(), 42.0),
            space().height(6),
            text(tr!("No Matches"))
                .size(ts::EMPHASIS)
                .color(theme::fg()),
        ]
        .spacing(4)
        .align_x(iced::Center),
    )
    .center_x(Fill)
    .padding([40, 20])
    .into()
}

/// [`no_matches`] in a card, under the search that found nothing: small,
/// as an empty part of a panel says it.
pub(crate) fn no_matches_row<'a>() -> Element<'a, Message> {
    container(
        column![
            glyph::icon(Glyph::Search, theme::empty_state_icon(), 22.0),
            text(tr!("No Matches")).size(ts::SMALL).color(theme::dim()),
        ]
        .spacing(8)
        .align_x(iced::Center),
    )
    .center_x(Fill)
    .padding(16)
    .into()
}

/// A button of a row: the fields' rounded well, a shade deeper.
pub(crate) fn action<'a>(label: &str, msg: Option<Message>) -> Press<'a> {
    let msg = msg.map(|m| super::heard::said(label, m));
    button(text(label.to_string()).size(ts::BODY))
        .style(theme::secondary_button)
        .padding([5, 12])
        .on_press_maybe(msg)
}

/// [`action`] beside a typed field (Use, Browse…): as tall as the field
/// ([`field_h`]), its words centred in it. At its own height it stood
/// short of the field beside it, and in the Connect form at its top.
pub(crate) fn field_action<'a>(label: &str, msg: Option<Message>) -> Press<'a> {
    let msg = msg.map(|m| super::heard::said(label, m));
    button(container(text(label.to_string()).size(ts::BODY)).center_y(Fill))
        .style(theme::secondary_button)
        .padding([0, 12])
        .height(Length::Fixed(field_h()))
        .on_press_maybe(msg)
}

/// How tall a typed field of a row is ([`input`], and the Connect form's,
/// set alike): its line at the inputs' size and its padding.
pub(crate) fn field_h() -> f32 {
    text::LineHeight::default().to_absolute(ts::BASE.into()).0 + 2.0 * FIELD_PAD_Y
}

/// Room above and below what is typed in a row's field ([`input`]).
const FIELD_PAD_Y: f32 = 6.0;

/// [`action`] done to `item`, one of several rows that each have it:
/// heard and jumped to as "Remove: TODO count", not as one of several
/// buttons all called "Remove".
pub(crate) fn action_to<'a>(label: &str, item: &str, msg: Option<Message>) -> Press<'a> {
    let msg = msg.map(|m| super::heard::said_to(label, item, m));
    button(text(label.to_string()).size(ts::BODY))
        .style(theme::secondary_button)
        .padding([5, 12])
        .on_press_maybe(msg)
}

/// [`action`] that spends an AI call: marked with the sparkle, as every
/// such control is.
pub(crate) fn ai_action<'a>(label: &str, msg: Option<Message>) -> Press<'a> {
    // Faded, words and mark, while it can do nothing (a test on its way):
    // the mark stayed lit and the control looked live.
    let color = if msg.is_some() {
        theme::fg()
    } else {
        theme::dim()
    };
    let msg = msg.map(|m| super::heard::said(label, m));
    button(super::toolbar::ai_words(label, ts::BODY, color))
        .style(theme::secondary_button)
        .padding([5, 12])
        .on_press_maybe(msg)
}

/// A row's main button (Add, Download): filled with the accent.
pub(crate) fn primary<'a>(label: &str, msg: Option<Message>) -> Press<'a> {
    let msg = msg.map(|m| super::heard::said(label, m));
    button(text(label.to_string()).size(ts::BODY))
        .style(theme::primary_button)
        .padding([5, 12])
        .on_press_maybe(msg)
}

/// A typed field of a row: the rounded well every field has.
pub(crate) fn input<'a>(placeholder: &str, value: &str) -> iced::widget::TextInput<'a, Message> {
    text_input(placeholder, value)
        .style(theme::input)
        .size(ts::BASE)
        .padding([FIELD_PAD_Y, 9.0])
        .width(Fill)
}

/// A picker of a row, [`PICK_W`] wide, named `label` — its row's — to
/// the keyboard's ring and to voice.
pub(crate) fn pick<'a, T, L, V>(
    label: &str,
    options: L,
    selected: Option<V>,
    on_select: impl Fn(T) -> Message + 'a,
) -> super::picker::Pick<'a>
where
    T: ToString + PartialEq + Clone + 'a,
    L: std::borrow::Borrow<[T]> + 'a,
    V: std::borrow::Borrow<T> + 'a,
{
    pick_with(label, options, selected, on_select, None)
}

/// [`pick`], saying `placeholder` while nothing is picked.
pub(crate) fn pick_with<'a, T, L, V>(
    label: &str,
    options: L,
    selected: Option<V>,
    on_select: impl Fn(T) -> Message + 'a,
    placeholder: Option<String>,
) -> super::picker::Pick<'a>
where
    T: ToString + PartialEq + Clone + 'a,
    L: std::borrow::Borrow<[T]> + 'a,
    V: std::borrow::Borrow<T> + 'a,
{
    // The keyboard opens it and walks its rows as the pointer does
    // (`ui::picker`): pressed from the ring, iced's own moved on to the next
    // value, and was named by it.
    let mut list = super::picker::picker(options, selected, on_select)
        .label(label)
        .text_size(ts::BASE)
        .padding([6, 10])
        .width(PICK_W);
    if let Some(placeholder) = placeholder {
        list = list.placeholder(placeholder);
    }
    list
}

/// A line said under a group, or between them: small and dim.
pub(crate) fn note<'a>(s: impl Into<String>) -> iced::widget::Text<'a> {
    text(s.into())
        .size(ts::SMALL)
        .color(theme::dim())
        .wrapping(Wrapping::WordOrGlyph)
}

/// A path or command as a row shows it: in the code face, muted, broken
/// anywhere.
pub(crate) fn path<'a>(s: impl Into<String>) -> iced::widget::Text<'a> {
    text(s.into())
        .size(ts::SMALL)
        .font(crate::fonts::CODE)
        .color(theme::fg_muted())
        .wrapping(Wrapping::Glyph)
}

/// Height of one side of a [`segmented_across`]; the whole is its trough's
/// 2 taller a side.
pub(crate) const ACROSS_SIDE_H: f32 = 24.0;

/// A choice of views or ways a list reads (callers or callees, this branch
/// or every branch): a segmented control across its row, as the sidebar's
/// views are — equal parts, each label centred in its own, the chosen one
/// raised; pressing another switches. Not one hugging its labels at the
/// row's start with nothing after it.
pub(crate) fn segmented_across<'a>(
    sides: impl IntoIterator<Item = (String, bool, Message)>,
) -> Element<'a, Message> {
    container(
        Row::with_children(sides.into_iter().map(|(label, chosen, msg)| {
            let press = (!chosen).then(|| super::heard::said(&label, msg));
            button(
                container(
                    text(label)
                        .size(ts::SMALL)
                        .font(if chosen {
                            crate::fonts::UI_MEDIUM
                        } else {
                            crate::fonts::UI
                        })
                        .wrapping(Wrapping::None),
                )
                .center_x(Fill)
                .center_y(Fill),
            )
            .style(theme::segment(chosen))
            // A little room either side: in a narrow sidebar the words
            // touched the segment's edges.
            .padding([0, 4])
            .width(Fill)
            .height(Length::Fixed(ACROSS_SIDE_H))
            .on_press_maybe(press)
            .into()
        }))
        .spacing(2),
    )
    .padding(2)
    .width(Fill)
    .style(theme::trough)
    .into()
}

/// [`segmented_across`] of a choice that cannot be made now — a map that
/// lies flat has no 3D to switch to: in its place, each side faded as any
/// control that can do nothing is (`toolbar::DISABLED_OPACITY`), the one in
/// effect still raised, and none pressed. Gone, what stood beside it moved.
pub(crate) fn segmented_across_off<'a>(
    sides: impl IntoIterator<Item = (String, bool)>,
) -> Element<'a, Message> {
    container(
        Row::with_children(sides.into_iter().map(|(label, chosen)| {
            button(
                container(
                    text(label)
                        .size(ts::SMALL)
                        .font(if chosen {
                            crate::fonts::UI_MEDIUM
                        } else {
                            crate::fonts::UI
                        })
                        .wrapping(Wrapping::None),
                )
                .center_x(Fill)
                .center_y(Fill),
            )
            .style(theme::segment_off(chosen, super::toolbar::DISABLED_OPACITY))
            .padding([0, 4])
            .width(Fill)
            .height(Length::Fixed(ACROSS_SIDE_H))
            .into()
        }))
        .spacing(2),
    )
    .padding(2)
    .width(Fill)
    .style(theme::trough)
    .into()
}

/// A segmented control of a form's row: one segment per `(label, chosen,
/// msg)`, the chosen one raised in the trough. As wide as the row's other
/// controls ([`PICK_W`]) — wider only when its labels need it — in equal
/// parts, each label centred: one hugging its labels sat short of the
/// pickers above and below it.
pub(crate) fn segmented<'a>(
    segments: impl IntoIterator<Item = (String, bool, Message)>,
) -> Element<'a, Message> {
    // The least room each label keeps a side: at [`PICK_W`] the parts are
    // wider and the labels sit centred with more.
    const PAD_X: f32 = 8.0;
    const GAP: f32 = 2.0;
    let segments: Vec<(String, bool, Message)> = segments.into_iter().collect();
    let n = segments.len().max(1) as f32;
    let widest = segments
        .iter()
        .map(|(label, ..)| super::steady::width_of(label, ts::BODY, crate::fonts::UI_MEDIUM))
        .fold(0.0, f32::max);
    // The trough's own padding (2 a side) and the gaps between parts.
    let width = PICK_W.max(n * (widest + 2.0 * PAD_X) + (n - 1.0) * GAP + 4.0);
    container(
        Row::with_children(segments.into_iter().map(|(label, chosen, msg)| {
            let msg = super::heard::said(&label, msg);
            button(container(text(label).size(ts::BODY).wrapping(Wrapping::None)).center_x(Fill))
                .style(theme::segment(chosen))
                .padding([4, 0])
                .width(Fill)
                .on_press(msg)
                .into()
        }))
        .spacing(GAP),
    )
    .padding(2)
    .width(width)
    .style(theme::trough)
    .into()
}
