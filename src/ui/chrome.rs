//! Shared chrome: the layout metrics the views agree on, the one modal frame
//! every dialog and popover is built with, and the scrollbar geometry.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::column;

/// What kind of thing a row names, on a small chip: `word` as the row
/// says it ("struct", "fn"), in the colour the code has for `kind` (the
/// kind by its whole name, as the index gives it) on a faint wash of the
/// same — a type told from a function down a list as in the code. A kind
/// the code has no colour for is grey on grey, as a row's other plain
/// facts are. One look wherever a kind is said: after a name in the
/// Glossary, Go to Symbol and on a Docs page, before it in the trees
/// ([`kind_column`]).
///
/// It was a bare word in that colour, loose beside every name; then grey
/// on every row, which lost what the colour told.
pub(crate) fn kind_chip<'a>(word: &str, kind: &str) -> Element<'a, Message> {
    chip_of(word, theme::kind_hue(kind), theme::fg_muted())
}

/// [`kind_chip`] of a row drawn faint, one with nothing in it: grey,
/// whatever its kind.
pub(crate) fn kind_chip_faint<'a>(word: &str) -> Element<'a, Message> {
    chip_of(word, None, theme::dim())
}

/// A chip saying `word`: in `hue` on a wash of it, or with none, in
/// `plain` on a chip's own grey.
fn chip_of<'a>(word: &str, hue: Option<iced::Color>, plain: iced::Color) -> Element<'a, Message> {
    container(
        text(word.to_string())
            .size(ts::CAPTION)
            .color(hue.unwrap_or(plain))
            .wrapping(Wrapping::None),
    )
    .padding(theme::chip_pad(KIND_CHIP_PAD))
    .style(move |app: &iced::Theme| {
        let chip = theme::chip(app);
        match hue {
            Some(hue) => container::Style {
                background: Some(theme::with_alpha(hue, KIND_CHIP_TINT).into()),
                ..chip
            },
            None => chip,
        }
    })
    .into()
}

/// A kind's `chip` before a name in a tree — the Outline, Progress, the
/// Docs list: in a column [`KIND_COLUMN`] wide, so that the names under
/// one another begin on one line whatever their kinds.
pub(crate) fn kind_column<'a>(chip: Element<'a, Message>) -> Element<'a, Message> {
    container(chip).width(KIND_COLUMN).clip(true).into()
}

/// The column a kind's chip has before a name: the widest chip's width
/// ("variant", "struct"). And the room between it and the name.
pub(crate) const KIND_COLUMN: f32 = 44.0;
pub(crate) const KIND_COLUMN_GAP: f32 = 6.0;

/// How wide [`kind_chip`] of `word` stands.
pub(crate) fn kind_chip_width(word: &str) -> f32 {
    super::steady::width_of(word, ts::CAPTION, crate::fonts::UI).ceil() + 2.0 * KIND_CHIP_PAD
}

/// A kind's chip, beside its word.
const KIND_CHIP_PAD: f32 = 5.0;
/// How much of its kind's colour a chip's ground is.
const KIND_CHIP_TINT: f32 = 0.14;

/// Thickness of every scrollbar (always paired with `theme::overlay_scrollbar`).
pub(crate) const SCROLLBAR_W: f32 = 6.0;
/// Thickness of the horizontal bar under code blocks and notebook outputs.
pub(crate) const SCROLLBAR_W_THIN: f32 = 4.0;
/// The room what scrolls keeps at its bar's side, where its words or its
/// controls would otherwise run to that edge: the bar's own, and a little
/// clear of it. A row's band may run under the bar; what it says may not.
pub(crate) const BAR_GUTTER: f32 = SCROLLBAR_W + 4.0;

/// Space kept between a centered modal and the window edges.
pub(crate) const MODAL_MARGIN: f32 = 40.0;
/// Inner padding of a dialog panel.
pub(crate) const MODAL_PAD: f32 = 20.0;
/// Inner padding of a compact prompt panel (single-input dialogs).
pub(crate) const PROMPT_PAD: f32 = 16.0;
/// Inner padding of a confirmation panel (consent prompts, release notes).
pub(crate) const CONFIRM_PAD: f32 = 22.0;
/// The room between two fields of a sheet: under one field's box, over
/// the next one's label.
pub(crate) const SHEET_FIELD_GAP: f32 = 10.0;
/// The height of the line over a sheet's field, whatever is on it: a name
/// alone, or a name and an ⓘ, which is taller.
pub(crate) const SHEET_LABEL_H: f32 = 18.0;
/// The room between that line and its field.
pub(crate) const SHEET_LABEL_GAP: f32 = 4.0;
/// The room over a sheet's foot — its row of buttons — under the last of
/// its fields: as far as each field's box is under the one before it, so
/// the last field has as much under it as over it. At the fields' own
/// gap the buttons stood closer under it than the field over it did.
pub(crate) const SHEET_FOOT_GAP: f32 = SHEET_FIELD_GAP + SHEET_LABEL_H + SHEET_LABEL_GAP;
/// Top offset of the prompts that sit near the top of the window.
pub(crate) const PROMPT_TOP: f32 = 120.0;
/// Top offset of the "why is this here?" popup.
pub(crate) const WHY_TOP: f32 = 110.0;
/// Top offset of the finder.
pub(crate) const FINDER_TOP: f32 = 88.0;

/// Dialog widths, narrowest first.
pub(crate) const PROMPT_W: f32 = 460.0;
/// Settings: its list of pages and the page beside it.
pub(crate) const SETTINGS_W: f32 = 860.0;
pub(crate) const SETTINGS_NAV_W: f32 = 212.0;
pub(crate) const WHY_W: f32 = 480.0;
pub(crate) const DIALOG_W: f32 = 560.0;
/// The command bar: the design's 580 inside its 1 px border.
pub(crate) const FINDER_W: f32 = 582.0;
pub(crate) const GRAPH_MODAL_W: f32 = 760.0;
/// The widest the graph window grows in a wide window, and the room it
/// leaves round it.
pub(crate) const GRAPH_MODAL_MAX_W: f32 = 1600.0;
pub(crate) const GRAPH_MODAL_EDGE: f32 = 48.0;
/// Width of the reading-target dropdown, as designed: wider where a row or
/// its heading needs it (`toolbar::menu_w`).
pub(crate) const TARGET_MENU_W: f32 = 172.0;
/// Width of the tutorial's callout card.
pub(crate) const TUTORIAL_CARD_W: f32 = 440.0;

/// Tallest each dialog grows before its body scrolls, beside the widths above.
pub(crate) const WHY_MAX_H: f32 = 440.0;
pub(crate) const FINDER_MAX_H: f32 = 520.0;
pub(crate) const SETTINGS_MAX_H: f32 = 640.0;
pub(crate) const DIALOG_MAX_H: f32 = 620.0;
pub(crate) const GRAPH_MODAL_MAX_H: f32 = 640.0;

/// The hover peek: widest and tallest before its text wraps / scrolls.
pub(crate) const PEEK_MAX_W: f32 = 560.0;
pub(crate) const PEEK_MAX_H: f32 = 320.0;
/// Widest the release notes' text runs before it wraps.
pub(crate) const NOTES_MAX_W: f32 = 520.0;
/// Height of the remote folder picker's listing.
pub(crate) const REMOTE_LIST_H: f32 = 300.0;

/// Where a modal's panel sits in the window.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Placement {
    /// Centered both ways, kept [`MODAL_MARGIN`] clear of the edges.
    Center,
    /// Horizontally centered, this far below the window's top edge.
    Top(f32),
    /// Horizontally centered, its bottom edge this far above the window's
    /// bottom edge.
    Bottom(f32),
    /// Pinned under a control in the top-right corner (a dropdown).
    TopRight { top: f32, right: f32 },
    /// Pinned under a control in the top-left corner (the app menu).
    TopLeft { top: f32, left: f32 },
    /// Pinned above a control in the bottom-right corner (a drop-up).
    BottomRight { bottom: f32, right: f32 },
}

/// What surrounds a modal's panel.
#[derive(Debug, Clone)]
pub(crate) enum Backdrop {
    /// A dimmed veil. A click on it sends the message; `None` makes the choice
    /// required (the click does nothing — consent prompts).
    Dim(Option<Message>),
    /// No veil: a popover menu. A click anywhere outside it sends the message.
    Clear(Message),
}

/// Frame `panel` as a modal: positioned per `placement`, over `backdrop`.
///
/// Every dialog and every menu that owns the keyboard goes through here, so
/// they share one behaviour: the panel swallows its own clicks, the backdrop
/// dismisses (or deliberately does not), and the panel carries
/// [`modal_scope_id`] so Tab cycles focus among the modal's own fields rather
/// than the hidden ones behind it. Two overlays deliberately do not: the
/// code's right-click menu and the hover peek are anchored at the pointer
/// (`anchored::Anchored`), not placed, and neither holds a field to focus —
/// the menu has a click-catcher of its own that closes it, and the peek goes
/// when the pointer leaves it. Escape reaches all of them the same way
/// (`escape_message`).
pub(crate) fn modal<'a>(
    panel: impl Into<Element<'a, Message>>,
    placement: Placement,
    backdrop: Backdrop,
) -> Element<'a, Message> {
    // Its shadow kept off the window's clear corners.
    let panel = super::corner_safe::CornerSafe::new(container(opaque(panel)).id(modal_scope_id()));
    let frame = container(panel).width(Fill).height(Fill);
    let frame = match placement {
        Placement::Center => frame
            .align_x(iced::Center)
            .align_y(iced::Center)
            .padding(MODAL_MARGIN),
        Placement::Top(top) => frame.align_x(iced::Center).padding(Padding {
            top,
            ..Padding::ZERO
        }),
        Placement::Bottom(bottom) => frame
            .align_x(iced::Center)
            .align_y(iced::alignment::Vertical::Bottom)
            .padding(Padding {
                bottom,
                ..Padding::ZERO
            }),
        Placement::TopRight { top, right } => frame
            .align_x(iced::alignment::Horizontal::Right)
            .padding(Padding {
                top,
                right,
                ..Padding::ZERO
            }),
        Placement::TopLeft { top, left } => frame
            .align_x(iced::alignment::Horizontal::Left)
            .padding(Padding {
                top,
                left,
                ..Padding::ZERO
            }),
        Placement::BottomRight { bottom, right } => frame
            .align_x(iced::alignment::Horizontal::Right)
            .align_y(iced::alignment::Vertical::Bottom)
            .padding(Padding {
                bottom,
                right,
                ..Padding::ZERO
            }),
    };
    match backdrop {
        Backdrop::Dim(dismiss) => {
            let dimmed = frame.style(theme::backdrop);
            match dismiss {
                Some(msg) => opaque(mouse_area(dimmed).on_press(msg)),
                None => opaque(dimmed),
            }
        }
        Backdrop::Clear(dismiss) => opaque(mouse_area(frame).on_press(dismiss)),
    }
}

/// The fields of a single-line prompt dialog (breakpoint condition, a
/// line's note, a symbol's): a title, one input, Cancel and a submit.
pub(crate) struct Prompt<'a> {
    pub(crate) title: String,
    /// What is asked, under the title: kept in sight while typing, which
    /// the placeholder is not.
    pub(crate) question: Option<&'a str>,
    pub(crate) placeholder: &'a str,
    pub(crate) value: &'a str,
    pub(crate) input_id: iced::widget::Id,
    pub(crate) on_input: fn(String) -> Message,
    pub(crate) submit: Message,
    pub(crate) submit_label: &'a str,
    pub(crate) cancel: Message,
    /// A way to take away what the dialog edits, at its foot's left
    /// ([`sheet_remove`]): a breakpoint's Remove.
    pub(crate) remove: Option<(&'a str, Message)>,
    /// Submit needs something typed: an empty field's Enter and its
    /// submit button do nothing (a plugin's command that asks for text).
    pub(crate) needs_value: bool,
}

/// Build a [`Prompt`] dialog. Enter submits, Esc / a backdrop click cancels.
pub(crate) fn prompt_modal(p: Prompt<'_>) -> Element<'_, Message> {
    // What is said is its words; its Save is "yes", its Cancel "no".
    super::heard::field(p.value, p.on_input);
    let cancel = super::heard::answer(tr!("Cancel"), super::heard::Answer::No, p.cancel.clone());
    // Nothing typed where something must be: no submit to press, say or
    // Enter (a plugin's command asking what to run on ran on nothing).
    let submit = (!p.needs_value || !p.value.trim().is_empty())
        .then(|| super::heard::answer(p.submit_label, super::heard::Answer::Yes, p.submit.clone()));
    let p = Prompt { cancel, ..p };
    let panel = container(
        column![text(p.title).size(ts::EMPHASIS).color(theme::fg()),]
            .extend(
                p.question
                    .map(|q| text(q).size(ts::BODY).color(theme::dim()).into()),
            )
            .push(
                text_input(p.placeholder, p.value)
                    .style(theme::input)
                    .id(p.input_id)
                    .on_input(p.on_input)
                    .on_submit_maybe(submit.clone())
                    .size(ts::BASE)
                    .padding(8),
            )
            .push(
                Row::new()
                    .push(
                        p.remove
                            .map(|(label, msg)| sheet_remove(label, msg, ts::BODY, [4, 12])),
                    )
                    .push(space().width(Fill))
                    .push(
                        button(text(tr!("Cancel")).size(ts::BODY))
                            .style(theme::toolbar_button)
                            .padding([4, 12])
                            .on_press(p.cancel.clone()),
                    )
                    .push(
                        button(text(p.submit_label).size(ts::BODY))
                            .style(theme::primary_button)
                            .padding([4, 12])
                            .on_press_maybe(submit),
                    )
                    .spacing(8),
            )
            .spacing(10),
    )
    .width(PROMPT_W)
    .padding(PROMPT_PAD)
    .style(theme::modal_panel);
    modal(
        panel,
        Placement::Top(PROMPT_TOP),
        Backdrop::Dim(Some(p.cancel)),
    )
}

/// A thin vertical scrollbar geometry, paired with [`theme::overlay_scrollbar`]
/// so panels get a slim, auto-hiding bar instead of the chunky default.
pub(crate) fn thin_scroll() -> Direction {
    Direction::Vertical(
        Scrollbar::new()
            .width(SCROLLBAR_W)
            .scroller_width(SCROLLBAR_W),
    )
}

/// Both scrollbars, for content that can outgrow the pane either way (code,
/// diffs, the reading trail).
pub(crate) fn both_scroll() -> Direction {
    Direction::Both {
        vertical: Scrollbar::new()
            .width(SCROLLBAR_W)
            .scroller_width(SCROLLBAR_W),
        horizontal: Scrollbar::new()
            .width(SCROLLBAR_W)
            .scroller_width(SCROLLBAR_W),
    }
}

/// A slim horizontal-only bar, for code blocks that scroll sideways inside a
/// vertically scrolling page.
pub(crate) fn sideways_scroll() -> Direction {
    Direction::Horizontal(
        Scrollbar::new()
            .width(SCROLLBAR_W_THIN)
            .scroller_width(SCROLLBAR_W_THIN),
    )
}

/// The size of a tab's icon, and of the box round it — which a run's mark
/// of how it is doing sits in a corner of.
pub(crate) const TAB_ICON: f32 = 13.0;
pub(crate) const TAB_ICON_BOX: f32 = 15.0;
/// A [`closable_tab`]'s measures: the room at its ends, between its parts,
/// and its ×, with the room round that.
const TAB_PAD_LEFT: f32 = 7.0;
const TAB_PAD_RIGHT: f32 = 3.0;
const TAB_PAD_Y: f32 = 2.0;
const TAB_GAP: f32 = 5.0;
const TAB_CLOSE: f32 = 10.0;
const TAB_CLOSE_PAD: f32 = 3.0;
/// How tall one is: its ×, the tallest thing in it, with the room over and
/// under that.
pub(crate) const TAB_H: f32 = TAB_CLOSE + 2.0 * TAB_CLOSE_PAD + 2.0 * TAB_PAD_Y;

/// What a [`closable_tab`] is wide beside its words: its icon's box, its
/// ×, and the room round and between them.
pub(crate) fn tab_chrome_w() -> f32 {
    TAB_PAD_LEFT + TAB_ICON_BOX + 2.0 * TAB_GAP + TAB_CLOSE + 2.0 * TAB_CLOSE_PAD + TAB_PAD_RIGHT
}

/// One tab that can be closed: its `icon`, its `words`, and a × inside it
/// at its end — a run's, a terminal's and a split pane's file's alike, the
/// `shown` one raised. `said`: what its press is offered as, where it is;
/// `close`: what its × is called and does; `tips`: the side that name
/// comes up on.
pub(crate) fn closable_tab<'a>(
    icon: Element<'a, Message>,
    words: Element<'a, Message>,
    said: Option<&str>,
    shown: bool,
    show: Message,
    close: (String, Message),
    tips: tooltip::Position,
) -> Element<'a, Message> {
    let (close_said, close) = close;
    // Inside the tab, at its end, as a tab's × is; its own press, washed a
    // shade more than the tab under the pointer.
    let close = super::toolbar::tip_at(
        button(glyph::icon(Glyph::Close, theme::fg_muted(), TAB_CLOSE))
            .style(theme::icon_button(false))
            .padding(TAB_CLOSE_PAD)
            .on_press(super::heard::said(&close_said, close)),
        close_said.clone(),
        None,
        tips,
    );
    let show = match said {
        Some(said) => super::heard::said(said, show),
        None => show,
    };
    button(
        iced::widget::row![icon, words, close]
            .spacing(TAB_GAP)
            .align_y(iced::Center),
    )
    .style(theme::segment(shown))
    // The icon's box gives it a point of room on its left: 7 and the ×'s
    // own 3 set both ends 8 from the tab's edge, as the words were.
    .padding(Padding {
        top: TAB_PAD_Y,
        right: TAB_PAD_RIGHT,
        bottom: TAB_PAD_Y,
        left: TAB_PAD_LEFT,
    })
    .on_press(show)
    .into()
}

/// Side of a [`remove_button`] and a [`row_action`].
pub(crate) const REMOVE_SIDE: f32 = 20.0;

/// The small × that takes one thing out of a row or a strip — a watch, a
/// pinned piece of code, a chip, a banner — as against [`close_button`],
/// which closes a whole panel, card or page. One size and one style
/// wherever it is (it was drawn at 10, 11, 12 and 15 px in three styles),
/// named by `tip`, as a bare icon must be.
pub(crate) fn remove_button<'a>(tip: &'a str, msg: Message) -> Element<'a, Message> {
    row_icon(
        glyph::icon(Glyph::Close, row_tint(true), REMOVE_ICON),
        tip,
        Some(msg),
    )
}

/// The size a row's × is drawn at.
const REMOVE_ICON: f32 = 11.0;

/// An action on a row that stands beside its [`remove_button`] (made again,
/// edited): `glyph` as large as the × is and its line as thick, so the two
/// look one size. Drawn from edge to edge of its grid, as it is elsewhere,
/// Regenerate stood half as large again as the × it was beside.
pub(crate) fn beside_remove<'a>(
    glyph: Glyph,
    tip: &'a str,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let tint = row_tint(msg.is_some());
    let icon = glyph::icon_framed(glyph, tint, REMOVE_ICON, as_remove(glyph));
    row_icon(icon, tip, msg)
}

/// [`beside_remove`]'s `glyph` while what it does is under way: turning
/// where it stands at rest, as large, and nothing to press.
pub(crate) fn beside_remove_at_work<'a>(glyph: Glyph) -> Element<'a, Message> {
    let mark = glyph::handle_framed(glyph, theme::accent(), as_remove(glyph));
    container(super::meter::turning(mark, REMOVE_ICON))
        .center(REMOVE_SIDE)
        .into()
}

/// The frame `glyph` is drawn in to look as large as a × does. The ×'s
/// lines run from 6 to 18 of the grid's 24, most glyphs' from 3 to 21: at
/// its own size, Refresh stood half as large again as the × beside it.
/// What stands beside a × — on a row, in a panel's head, in a page's
/// header — is drawn in this frame at the ×'s size. A glyph whose lines end
/// in the corners of its box, as the ×'s do, is as far across as the ×;
/// one that does not reach them goes [`ROUND_OVER`] farther.
pub(crate) fn as_remove(glyph: Glyph) -> [f32; 3] {
    // How far across the glyph's own lines go, and whether they end in the
    // corners of that box.
    let (across, cornered) = match glyph {
        // The small marks, drawn as far across as the × already.
        Glyph::Close
        | Glyph::Plus
        | Glyph::Minus
        | Glyph::ChevronLeft
        | Glyph::ChevronRight
        | Glyph::ChevronUp
        | Glyph::ChevronDown => (12.0, true),
        Glyph::Restart => (14.4, false),
        Glyph::Edit => (15.0, false),
        Glyph::Expand => (16.0, true),
        Glyph::Shrink => (17.0, true),
        Glyph::Refresh | Glyph::Star | Glyph::StarFilled => (18.0, false),
        // Far less tall than it is wide.
        Glyph::Code => (16.0, false),
        // Less wide than it is tall, or a point at one of its ends.
        Glyph::Candles | Glyph::Filter | Glyph::Key => (17.0, false),
        // Whatever else fills its grid as most glyphs do.
        _ => (18.0, true),
    };
    let across = if cornered {
        across
    } else {
        across / ROUND_OVER
    };
    let side = 2.0 * across;
    [12.0 - across, 12.0 - across, side]
}

/// How much farther across than a × a ring, or a pencil, is drawn to look
/// the ×'s size. The ×'s lines end in the corners of its box, and a ring
/// exactly as far across read a little smaller beside it; at a quarter
/// over, it read the larger.
const ROUND_OVER: f32 = 1.16;

/// Another action on one row (a step back, its id copied): `glyph` in the
/// same square as a row's [`remove_button`]; with no message, drawn dimmed,
/// and doing nothing.
pub(crate) fn row_action<'a>(
    glyph: Glyph,
    tip: &'a str,
    msg: Option<Message>,
) -> Element<'a, Message> {
    row_icon(glyph::icon(glyph, row_tint(msg.is_some()), 12.0), tip, msg)
}

/// A row's icon is muted, and with nothing to do, dimmed: an icon's colour
/// is its own, and the button's disabled look never reached it (a walk's ‹
/// at its first step stood lit).
fn row_tint(able: bool) -> iced::Color {
    if able {
        theme::fg_muted()
    } else {
        theme::dim()
    }
}

/// `icon` in a [`REMOVE_SIDE`] square, quiet until pointed at, named by
/// `tip`.
fn row_icon<'a>(
    icon: Element<'a, Message>,
    tip: &'a str,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let msg = msg.map(|m| super::heard::said(tip, m));
    super::chrome_tip(
        button(container(icon).center(Fill))
            .style(theme::icon_button(false))
            .width(REMOVE_SIDE)
            .height(REMOVE_SIDE)
            .padding(0)
            .on_press_maybe(msg),
        tip,
        None,
    )
}

/// A 1 px upright rule, `height` tall, in the hairline's colour: what sets
/// two things on one line apart (the branch on the status bar, the sheet's
/// file tools), as [`super::panes::hairline`] sets apart what is stacked.
pub(crate) fn upright_rule<'a>(height: f32) -> Element<'a, Message> {
    container(space().width(1).height(height))
        .style(|_: &iced::Theme| container::Style {
            background: Some(theme::hairline().into()),
            ..container::Style::default()
        })
        .into()
}

/// A hairline down its place.
pub(crate) fn down_rule<'a>() -> Element<'a, Message> {
    container(space().width(1).height(Fill))
        .style(|_: &iced::Theme| container::Style {
            background: Some(theme::hairline().into()),
            ..container::Style::default()
        })
        .into()
}

/// A hairline across its place.
pub(crate) fn across_rule<'a>() -> Element<'a, Message> {
    container(space().width(Fill).height(1))
        .style(|_: &iced::Theme| container::Style {
            background: Some(theme::hairline().into()),
            ..container::Style::default()
        })
        .into()
}

/// An empty slot: a zero-size placeholder that keeps a container's child
/// positions stable while the thing it stands for is hidden (see `ui::view`).
pub(crate) fn slot<'a>() -> Element<'a, Message> {
    space().into()
}

/// Side of a panel's close button.
pub(crate) const CLOSE_SIDE: f32 = 28.0;

/// The size a search's ‹ and › are drawn at, and how wide each one's
/// button is: the two stand against each other with no room between, one
/// pair. A chevron's ink is a third of its mark, so each alone in a square
/// of 26 or 28 left the two 23 to 29 px apart, further from each other
/// than from the count they step through.
pub(crate) const STEP_MARK: f32 = 14.0;
pub(crate) const STEP_W: f32 = STEP_MARK + 2.0 * 2.0;

/// One of a search's two steps, ‹ to the match before and › to the one
/// after: the same over the code (the Find bar) and in a graph's search.
/// In the grey of the icons beside them while there is a match to go to;
/// dimmed, and pressing nothing, while there is none. (In the words' own
/// black they were the loudest thing in their field.) [`STEP_W`] wide and
/// `height` tall, named by `name` with its `keys` where the pointer rests.
pub(crate) fn step<'a>(
    glyph: Glyph,
    name: &'a str,
    keys: Option<String>,
    height: f32,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let tint = if msg.is_some() {
        theme::fg_muted()
    } else {
        theme::dim()
    };
    let msg = msg.map(|m| super::heard::said(name, m));
    super::chrome_tip(
        button(container(glyph::icon(glyph, tint, STEP_MARK)).center(Fill))
            .style(theme::icon_button(false))
            .width(STEP_W)
            .height(height)
            .padding(0)
            .on_press_maybe(msg),
        name,
        keys,
    )
}

/// Which of how many — a match, a step, a commit, a page: "2/5", in every
/// place and every language. Some places said "2 of 5", one "2 / 5".
pub(crate) fn nth_of(at: impl std::fmt::Display, total: impl std::fmt::Display) -> String {
    format!("{at}/{total}")
}

/// Figures — a count, which of how many, a share: "3", "2/5", "98%" — or a
/// word that stands among them, at `size`, to stand beside a mark or
/// between a pair of arrows: in a line as tall as sets their middle on
/// the row's ([`ts::level`]), where the mark's is. In a text's own line
/// they rode two thirds of a pixel over it, and the mark, the arrows or
/// the track beside them hung low.
pub(crate) fn level_text<'a>(
    said: impl iced::widget::text::IntoFragment<'a>,
    size: f32,
) -> iced::widget::Text<'a> {
    text(said).size(size).line_height(ts::level_line(size))
}

/// `mark`, `across` wide and high, to stand before [`level_text`] at `size`:
/// in a box as tall as their line, its middle on theirs and its top a
/// whole number of pixels down, so the two are drawn as far apart at every
/// scale. Centred in the row by itself it stood at a part of a pixel, and
/// was drawn the nearest whole one — under the figures' middle, more often
/// than on it.
pub(crate) fn level_mark<'a>(
    mark: Element<'a, Message>,
    across: f32,
    size: f32,
) -> Element<'a, Message> {
    let line = ts::level(size);
    let top = (ts::INTER.figures_middle(size, line) - across / 2.0)
        .round()
        .max(0.0);
    container(mark)
        .height(line.max(top + across))
        .padding(iced::padding::top(top))
        .into()
}

/// The size a panel's × is drawn at.
pub(crate) const CLOSE_ICON: f32 = 14.0;

/// An action in a page's or a panel's header that stands beside its
/// [`close_button`] (the Overview written again, a plugin's page run
/// again): `glyph` as large as the × is and its line as thick
/// ([`as_remove`]), in the ×'s square, named by `tip`. Turning where it
/// stands while `busy`, and then nothing to press; with no message, faded.
/// At a toolbar icon's size, Refresh stood half as large again as the ×
/// beside it.
pub(crate) fn beside_close<'a>(
    glyph: Glyph,
    name: &'a str,
    tip: &'a str,
    msg: Option<Message>,
    busy: bool,
) -> Element<'a, Message> {
    let frame = as_remove(glyph);
    let icon: Element<'a, Message> = if busy {
        super::meter::turning(
            glyph::handle_framed(glyph, theme::accent(), frame),
            CLOSE_ICON,
        )
    } else if msg.is_some() {
        glyph::icon_framed(glyph, theme::fg_muted(), CLOSE_ICON, frame)
    } else {
        glyph::icon_framed_faded(
            glyph,
            theme::fg_muted(),
            CLOSE_ICON,
            frame,
            super::toolbar::DISABLED_OPACITY,
        )
    };
    let msg = msg.filter(|_| !busy).map(|m| super::heard::said(name, m));
    super::chrome_tip(
        button(container(icon).center(Fill))
            .style(theme::icon_button(false))
            .width(CLOSE_SIDE)
            .height(CLOSE_SIDE)
            .padding(0)
            .on_press_maybe(msg),
        tip,
        None,
    )
}

/// The × at the end of a panel's title (Settings, Connect, Glossary, the
/// language servers): quiet until the pointer is over it, named in its tip.
pub(crate) fn close_button<'a>(msg: Message) -> Element<'a, Message> {
    close_button_saying(msg, tr!("Close"))
}

/// A control in the bottom panel's head — a walkthrough's previous and
/// next — in the square of its × and drawn as it is, named by `tip` over
/// it, as the head's others are. With no message it stays, faded, and
/// does nothing.
pub(crate) fn panel_action<'a>(
    glyph: Glyph,
    tip: &'a str,
    msg: Option<Message>,
) -> Element<'a, Message> {
    // As far across as the × it stands beside ([`as_remove`]): Start Over
    // was a fifth larger.
    let frame = as_remove(glyph);
    let icon = if msg.is_some() {
        glyph::icon_framed(glyph, theme::fg_muted(), CLOSE_ICON, frame)
    } else {
        glyph::icon_framed_faded(
            glyph,
            theme::fg_muted(),
            CLOSE_ICON,
            frame,
            super::toolbar::DISABLED_OPACITY,
        )
    };
    let msg = msg.map(|m| super::heard::said(tip, m));
    super::toolbar::tip_at(
        button(container(icon).center(Fill))
            .style(theme::icon_button(false))
            .width(CLOSE_SIDE)
            .height(CLOSE_SIDE)
            .padding(0)
            .on_press_maybe(msg),
        tip,
        None,
        iced::widget::tooltip::Position::Top,
    )
}

/// A sheet's Remove, taking away what the sheet is of (a run
/// configuration, a breakpoint): at the left of its foot, apart from Cancel
/// and the sheet's own button, and drawn as Remove is in every list of
/// Settings — the fields' rounded well with its word, in the words' own
/// colour, its edge on the fields' edge. At `size` and with `padding`, as
/// the buttons beside it are. In red and with no shape of its own it read
/// as something gone wrong, not as something to press; as a bin beside the
/// title, as nothing the sheet's foot would not say better.
pub(crate) fn sheet_remove<'a>(
    label: &'a str,
    msg: Message,
    size: f32,
    padding: [u16; 2],
) -> Element<'a, Message> {
    button(text(label).size(size))
        .style(theme::secondary_button)
        .padding(padding)
        .on_press(super::heard::said(label, msg))
        .into()
}

/// A [`close_button`] whose tip says what closing does, where that is more
/// than closing (the first-open sheet's: the project is not opened).
pub(crate) fn close_button_saying<'a>(msg: Message, tip: &'a str) -> Element<'a, Message> {
    let msg = super::heard::said(tip, msg);
    super::chrome_tip(
        button(container(glyph::icon(Glyph::Close, theme::fg_muted(), CLOSE_ICON)).center(Fill))
            .style(theme::icon_button(false))
            .width(CLOSE_SIDE)
            .height(CLOSE_SIDE)
            .padding(0)
            .on_press(msg),
        tip,
        Some("Esc".to_string()),
    )
}
