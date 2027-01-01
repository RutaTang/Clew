//! The window's chrome around the code: the top bar (the window buttons,
//! the sidebar toggle, back / forward, and the chat field), the tool strip
//! down the right edge, and their menus — ⋯ (More), the app menu Windows and
//! Linux open from the top bar's ☰, the reader's View menu, and the reading
//! target's drop-up.
//!
//! The geometry is fixed and published here (`TOOLBAR_H`, `STRIP_W`, the
//! strip's slots, the menus' rows, the chat field's place) so the tutorial's
//! spotlight and the floating Ask are placed from the same numbers the
//! chrome is drawn with.
//!
//! One layout on every platform: only the window buttons follow it — macOS's
//! coloured ones on the left, Clew's own on the right on Windows and Linux,
//! where a ☰ takes the top-left corner for the app menu macOS keeps in its
//! menu bar.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::row;

use crate::keymap::{Action, MenuSection};

/// Height of the top bar.
pub(crate) const TOOLBAR_H: f32 = 48.0;
/// Whether the window buttons are macOS's (coloured, top left) rather than
/// Clew's own (top right, with the app menu's ☰ top left).
pub(crate) const MAC_CHROME: bool = cfg!(target_os = "macos");

/// Size of an icon in the chrome.
const ICON: f32 = 16.0;
/// Side of an icon button in the chrome.
pub(crate) const ICON_BTN: f32 = 30.0;
/// The top bar's inset from the window's left edge, before the window
/// buttons (macOS) or the app menu's ☰.
const BAR_PAD_L: f32 = if MAC_CHROME { 16.0 } else { 10.0 };
/// Room after the sidebar toggle, at the end of the top bar's left cluster.
const BAR_CLUSTER_PAD_R: f32 = 12.0;
/// Width of macOS's three window buttons and the gaps between them.
const TRAFFIC_W: f32 = 3.0 * 12.0 + 2.0 * 8.0;
/// Width of back / forward: the room before them, and their gap.
pub(crate) const NAV_W: f32 = NAV_PAD_L + 2.0 * ICON_BTN + 2.0;
const NAV_PAD_L: f32 = 4.0;
/// The search field: widest it grows, its height, and the room kept clear
/// either side of it.
const FIELD_MAX_W: f32 = 460.0;
const FIELD_H: f32 = 34.0;
const FIELD_MARGIN: f32 = 14.0;
/// Width of one of the window buttons of Windows and Linux.
const WIN_BTN_W: f32 = 46.0;
/// The room kept at the top bar's right (macOS), past the search field.
const TOGGLE_SLOT_W: f32 = 44.0;
/// Room before the window buttons (Windows and Linux).
const WIN_BTNS_GAP: f32 = 14.0;

/// Width of the top bar's left cluster: over the sidebar, when it shows, so
/// the sidebar toggle sits at the sidebar's edge; else just its controls.
pub(crate) fn left_cluster_w(app: &App) -> f32 {
    let least = if MAC_CHROME {
        BAR_PAD_L + TRAFFIC_W + 12.0 + ICON_BTN + BAR_CLUSTER_PAD_R
    } else {
        BAR_PAD_L + ICON_BTN + 6.0 + ICON_BTN + BAR_CLUSTER_PAD_R
    };
    if app.show_left_sidebar {
        (app.sidebar_width - SIDEBAR_PAST_BAR).max(least)
    } else {
        least
    }
}

/// How far the sidebar runs past the top bar's cluster over it: the design
/// sets the cluster at 248 and lays the sidebar under it out at 254, the
/// room its six views take. The cluster keeps that short of the sidebar's
/// edge as the sidebar is resized.
const SIDEBAR_PAST_BAR: f32 = 6.0;

/// Width of the top bar's right cluster: room at the corner (macOS), or
/// the window buttons (Windows and Linux).
fn right_cluster_w() -> f32 {
    if MAC_CHROME {
        TOGGLE_SLOT_W
    } else {
        WIN_BTNS_GAP + 3.0 * WIN_BTN_W
    }
}

/// Where the search field is drawn, in window coordinates: centred in the
/// room between the left and right clusters, never wider than
/// [`FIELD_MAX_W`].
pub(crate) fn search_field_rect(app: &App) -> iced::Rectangle {
    let left = left_cluster_w(app) + NAV_W;
    let area = (app.window_width - left - right_cluster_w()).max(0.0);
    let width = (area - 2.0 * FIELD_MARGIN).clamp(0.0, FIELD_MAX_W);
    iced::Rectangle {
        x: left + (area - width) / 2.0,
        y: (TOOLBAR_H - FIELD_H) / 2.0,
        width,
        height: FIELD_H,
    }
}

/// The words of a control that spends an AI call, marked so: a sparkle
/// before them, as every such control has. Links that spent a call looked
/// like the free links beside them.
pub(crate) fn ai_words<'a>(label: &str, size: f32, color: iced::Color) -> Element<'a, Message> {
    ai_words_wrapped(label, size, color, iced::widget::text::Wrapping::Word)
}

/// [`ai_words`] kept on one line, where a narrow place would wrap them: at
/// 1100 px, the debug header's "Walk This Run" stood on two lines.
pub(crate) fn ai_words_one_line<'a>(
    label: &str,
    size: f32,
    color: iced::Color,
) -> Element<'a, Message> {
    ai_words_wrapped(label, size, color, iced::widget::text::Wrapping::None)
}

/// [`ai_words_one_line`] in a row of figures (`chrome::level_text`): its
/// words on their baseline, in a line as tall as theirs.
pub(crate) fn ai_words_level<'a>(
    label: &str,
    size: f32,
    color: iced::Color,
) -> Element<'a, Message> {
    ai_words_set(
        label,
        size,
        color,
        iced::widget::text::Wrapping::None,
        Some(ts::level_line(size)),
    )
}

/// The ink of the words on a primary button that spends an AI call: faint
/// where it cannot be pressed (`live` off), as `theme::primary_button` has
/// them — which words given their colour never take from it.
pub(crate) fn ai_button_ink(live: bool) -> iced::Color {
    if live {
        theme::on_accent()
    } else {
        theme::with_alpha(theme::on_accent(), 0.7)
    }
}

/// What the sparkle beside words in `color` is drawn in: the accent,
/// whatever colour they are — in the words' white on Test connection, it was
/// not the mark every other AI control carries. Faded with words that can
/// do nothing now; and on the accent itself (a primary button), in the
/// words' colour, as faint as they are: in the accent there, the faded
/// Explain of a project with nothing left to explain had one bright thing
/// on it, its mark.
pub(crate) fn sparkle_ink(color: iced::Color) -> iced::Color {
    let opaque = iced::Color { a: 1.0, ..color };
    if color == theme::dim() || opaque == theme::on_accent() {
        color
    } else {
        theme::accent()
    }
}

fn ai_words_wrapped<'a>(
    label: &str,
    size: f32,
    color: iced::Color,
    wrapping: iced::widget::text::Wrapping,
) -> Element<'a, Message> {
    ai_words_set(label, size, color, wrapping, None)
}

/// [`ai_words_wrapped`], its words in a line `line` tall where one is
/// given.
fn ai_words_set<'a>(
    label: &str,
    size: f32,
    color: iced::Color,
    wrapping: iced::widget::text::Wrapping,
    line: Option<iced::widget::text::LineHeight>,
) -> Element<'a, Message> {
    // No smaller than 12: at the caption's size it drew as a dot. In a box
    // of its own size, so the words beside it never squeeze it.
    let mark = (size + 1.0).max(12.0);
    let tint = sparkle_ink(color);
    iced::widget::row![
        // (An icon's own colour has no alpha: it is faded as a whole.)
        iced::widget::container(glyph::icon_faded(Glyph::Sparkle, tint, mark, tint.a))
            .width(iced::Length::Fixed(mark))
            .height(iced::Length::Fixed(mark)),
        text(label.to_string())
            .size(size)
            .line_height(line.unwrap_or_default())
            .color(color)
            .wrapping(wrapping),
    ]
    .spacing(4)
    .align_y(iced::Center)
    .into()
}

/// [`ai_words_level`] while what they asked for is being written: the same
/// words, fainter, their sparkle turning. "Summarizing…" and "Writing the
/// story…" stood in their place, and were wider than the words they
/// replaced.
pub(crate) fn ai_words_busy_level<'a>(label: &str, size: f32) -> Element<'a, Message> {
    let mark = (size + 1.0).max(12.0);
    iced::widget::row![
        super::meter::spinning(Glyph::Sparkle, theme::accent(), mark),
        text(label.to_string())
            .size(size)
            .line_height(ts::level_line(size))
            .color(theme::dim())
            .wrapping(iced::widget::text::Wrapping::None),
    ]
    .spacing(4)
    .align_y(iced::Center)
    .into()
}

/// Wrap a bare-icon control with a tooltip naming it and, when it has one,
/// its keyboard shortcut. Icon buttons carry no visible label, so the
/// tooltip is where a reader learns what each one does.
pub(crate) fn chrome_tip<'a>(
    control: impl Into<Element<'a, Message>>,
    name: &'a str,
    shortcut: Option<String>,
) -> Element<'a, Message> {
    tip_at(control, name, shortcut, tooltip::Position::Bottom)
}

/// [`chrome_tip`], for a name made as the control is.
pub(crate) fn chrome_tip_owned<'a>(
    control: impl Into<Element<'a, Message>>,
    name: String,
) -> Element<'a, Message> {
    tip_at(control, name, None, tooltip::Position::Bottom)
}

/// An action done again and again — refresh, rebuild, expand every branch,
/// close — drawn as its icon and named by its tooltip, where a word would
/// crowd the row. With no message it is drawn, and does nothing.
pub(crate) fn icon_action<'a>(
    glyph: crate::glyph::Glyph,
    name: &'a str,
    message: Option<Message>,
) -> Element<'a, Message> {
    busy_action(glyph, name, message, false)
}

/// [`icon_action`] for work that runs a while: while it is `busy`, its icon
/// turns in its place — words that came in for it moved what stood beside
/// them — and it cannot be pressed again.
pub(crate) fn busy_action<'a>(
    glyph: crate::glyph::Glyph,
    name: &'a str,
    message: Option<Message>,
    busy: bool,
) -> Element<'a, Message> {
    busy_action_tip(glyph, name, name, message, busy)
}

/// [`busy_action`], its tooltip `tip` where it says more than its name
/// (what it costs).
pub(crate) fn busy_action_tip<'a>(
    glyph: crate::glyph::Glyph,
    name: &'a str,
    tip: &'a str,
    message: Option<Message>,
    busy: bool,
) -> Element<'a, Message> {
    let icon = if busy {
        super::meter::spinning(glyph, theme::accent(), 15.0)
    } else {
        crate::glyph::icon(glyph, theme::fg_muted(), 15.0)
    };
    let message = message
        .filter(|_| !busy)
        .map(|m| super::heard::said(name, m));
    chrome_tip(
        button(container(icon).center(Fill))
            .style(theme::icon_button(false))
            .padding(0)
            .width(24)
            .height(24)
            .on_press_maybe(message),
        tip,
        None,
    )
}

/// [`chrome_tip`], on a given side of the control: its name and its keys,
/// and no more. A control that can do nothing now is faded, and named as
/// it ever is: a second line saying why, or what to do first, was the app
/// explaining itself where the pointer rested.
pub(crate) fn tip_at<'a>(
    control: impl Into<Element<'a, Message>>,
    name: impl iced::widget::text::IntoFragment<'a>,
    shortcut: Option<String>,
    side: tooltip::Position,
) -> Element<'a, Message> {
    // Its words centred on its keys' row, as the design's flex row sets
    // them; with no keys, on a line of their own.
    let line = if shortcut.is_some() {
        TIP_KEY_H
    } else {
        ts::INTER.normal(TIP_SIZE)
    };
    let mut body = row![ts::set_in(
        text(name)
            .font(crate::fonts::UI_MEDIUM)
            .color(theme::tip_text()),
        line,
        ts::INTER,
        TIP_SIZE,
    )]
    .spacing(8)
    .align_y(iced::Center);
    if let Some(sc) = shortcut {
        body = body.push(tip_keys(&sc));
    }
    // The design's padding, inside the border drawn over the bubble's edge.
    let bubble = container(body)
        .padding(Padding {
            top: 7.0,
            right: 9.0,
            bottom: 7.0,
            left: 11.0,
        })
        .style(theme::tip);
    // No padding of the tooltip's own (iced's is 5) round the bubble: it
    // set the bubble 5 further from what it names than the design's 10.
    super::tip::tip(control, bubble, side).gap(TIP_GAP).into()
}

/// [`tip_at`] for words that may run long — a value, a path: wrapped, in a
/// bubble no wider than [`TIP_WRAP_W`]. On one line, a long value ran off
/// the window's edge, and the whole of it the tip was for was not seen.
pub(crate) fn tip_wrapped<'a>(
    control: impl Into<Element<'a, Message>>,
    words: String,
    side: tooltip::Position,
) -> Element<'a, Message> {
    super::tip::tip(control, tip_bubble(words), side)
        .gap(TIP_GAP)
        .into()
}

/// An ⓘ beside a title or a name, with what it is for in a bubble: shown as
/// the pointer rests on it, and kept up by a click until the next click or
/// Esc. An explanation said once, where it is asked for — not a grey line
/// under every title, read once and then in the way.
pub(crate) fn info_tip<'a>(words: impl Into<String>) -> Element<'a, Message> {
    let icon = iced::widget::mouse_area(
        container(crate::glyph::icon(
            crate::glyph::Glyph::Info,
            theme::dim(),
            13.0,
        ))
        .padding(2),
    )
    .interaction(iced::mouse::Interaction::Pointer);
    super::tip::tip(icon, tip_bubble(words.into()), tooltip::Position::Bottom)
        .gap(TIP_GAP)
        .sticky()
        .into()
}

/// A tooltip's bubble round `words`, wrapped no wider than [`TIP_WRAP_W`]:
/// [`tip_wrapped`]'s, and the gutter's (`overlays::gutter_tip`), which
/// is placed by Clew rather than by a control's tooltip.
pub(crate) fn tip_bubble<'a>(words: String) -> Element<'a, Message> {
    container(
        text(words)
            .size(TIP_SIZE)
            .font(crate::fonts::UI_MEDIUM)
            .color(theme::tip_text())
            .wrapping(iced::widget::text::Wrapping::WordOrGlyph),
    )
    .max_width(TIP_WRAP_W)
    .padding(Padding {
        top: 7.0,
        right: 9.0,
        bottom: 7.0,
        left: 11.0,
    })
    .style(theme::tip)
    .into()
}

/// The widest a [`tip_wrapped`] bubble grows before its words wrap.
pub(crate) const TIP_WRAP_W: f32 = 520.0;

/// A tooltip's shortcut, as its keys: each a cap of its own on the bubble,
/// the design's 17 wide at least and 18 high, 4 either side of its words.
fn tip_keys<'a>(caps: &str) -> Element<'a, Message> {
    let cap = |key: String| -> Element<'a, Message> {
        let width = (text_width(&key, ts::CAPTION, crate::fonts::UI_MEDIUM) + 2.0 * TIP_KEY_PAD)
            .max(TIP_KEY_MIN_W);
        container(ts::set_in(
            text(key)
                .font(crate::fonts::UI_MEDIUM)
                .color(theme::tip_text()),
            TIP_KEY_H,
            ts::INTER,
            ts::CAPTION,
        ))
        .width(Length::Fixed(width))
        .center_x(Length::Fixed(width))
        .style(theme::tip_key)
        .into()
    };
    // Two shortcuts for one command, as a key cap shows them.
    let mut row = Row::new().spacing(3).align_y(iced::Center);
    for (n, alternative) in caps.split(crate::keymap::CAPS_OR).enumerate() {
        if n > 0 {
            row = row.push(
                text("/")
                    .size(ts::CAPTION)
                    .font(crate::fonts::UI_MEDIUM)
                    .color(theme::tip_text()),
            );
        }
        for key in split_caps(alternative) {
            row = row.push(cap(key));
        }
    }
    row.into()
}

/// A tooltip's distance from what it names: the design's 10.
const TIP_GAP: f32 = 10.0;
/// A tooltip key's height, least width, and room either side of its words.
const TIP_KEY_H: f32 = 18.0;
const TIP_KEY_MIN_W: f32 = 17.0;
const TIP_KEY_PAD: f32 = 4.0;

/// Height of a key cap, and its least width.
const KEYCAP_H: f32 = 19.0;
const KEYCAP_MIN_W: f32 = 18.0;
/// Size of a tooltip's words: the panels' body text.
const TIP_SIZE: f32 = ts::BODY;

/// A shortcut on a control (the chat field), drawn as its keys — one cap
/// for each (⌘ ⇧ A, or Ctrl Shift A) — whose words keep the face's own
/// spacing (`fonts::in_control`).
fn control_keycap<'a>(caps: String) -> Element<'a, Message> {
    caps_in(
        caps,
        crate::fonts::in_control(crate::fonts::UI_MEDIUM),
        CapSize::FIELD,
    )
}

/// A shortcut drawn as its keys, at the size the design gives the keys of a
/// row of the command bar.
pub(crate) fn row_keycap<'a>(caps: String) -> Element<'a, Message> {
    caps_in(caps, crate::fonts::UI_MEDIUM, CapSize::ROW)
}

/// How wide a [`row_keycap`] of `caps` is.
pub(crate) fn row_keycap_w(caps: &str) -> f32 {
    let (font, size) = (crate::fonts::UI_MEDIUM, CapSize::ROW);
    let ways: Vec<&str> = caps.split(crate::keymap::CAPS_OR).collect();
    let keys = ways.iter().flat_map(|way| split_caps(way));
    let keys: Vec<f32> = keys.map(|key| cap_width(&key, font, size)).collect();
    let between = ways.len() - 1;
    let parts = keys.len() + between;
    let slash = text_width("/", size.text, font);
    keys.iter().sum::<f32>() + between as f32 * slash + CAPS_GAP * parts.saturating_sub(1) as f32
}

/// The gap between the caps of one shortcut.
const CAPS_GAP: f32 = 3.0;

/// How wide the cap of one `key` is: its words with 5 at either side of
/// them inside its edge, and never narrower than its size lets it be.
fn cap_width(key: &str, font: iced::Font, size: CapSize) -> f32 {
    (text_width(key, size.text, font) + 2.0 * (5.0 + 1.0)).max(size.least)
}

/// A size of the design's caps: what they say, how tall they are, and
/// how narrow they may be.
#[derive(Clone, Copy)]
struct CapSize {
    text: f32,
    height: f32,
    least: f32,
}

impl CapSize {
    /// In the chat field and the field while listening.
    const FIELD: Self = Self {
        text: ts::CAPTION,
        height: KEYCAP_H,
        least: KEYCAP_MIN_W,
    };
    /// In a row of the command bar: its words as the field's caps' are.
    const ROW: Self = Self {
        text: ts::CAPTION,
        height: 20.0,
        least: 19.0,
    };
}

fn caps_in<'a>(caps: String, font: iced::Font, size: CapSize) -> Element<'a, Message> {
    // The design's cap: 5 either side of its words inside its 1 px edge
    // (drawn inside the box by iced), as wide as `size` lets it be at
    // least, its words centred.
    let cap = |key: String| -> Element<'a, Message> {
        let width = cap_width(&key, font, size);
        container(ts::set_in(
            text(key).font(font).color(theme::fg_muted()),
            size.height,
            ts::INTER,
            size.text,
        ))
        .center_x(Length::Fixed(width))
        .style(theme::keycap)
        .into()
    };
    // Two shortcuts for one command ("Ctrl+L / Ctrl+G"): each as its keys,
    // a "/" between them. It was one cap of words, beside rows and a
    // search field whose keys were caps of their own.
    let mut row = Row::new().spacing(CAPS_GAP).align_y(iced::Center);
    for (n, alternative) in caps.split(crate::keymap::CAPS_OR).enumerate() {
        if n > 0 {
            row = row.push(text("/").size(size.text).font(font).color(theme::dim()));
        }
        for key in split_caps(alternative) {
            row = row.push(cap(key));
        }
    }
    row.into()
}

/// The keys of a shortcut as [`Chord::caps`](crate::keymap::Chord::caps)
/// spells it, each a cap of its own: "Ctrl+Shift+A" and "⌘⇧A" are three
/// keys, "Ctrl++" two (the second the plus key). A shortcut of several
/// strokes ("g d") is left whole, as one cap.
pub(crate) fn split_caps(caps: &str) -> Vec<String> {
    if caps.contains(' ') || caps.chars().count() <= 1 {
        return vec![caps.to_string()];
    }
    let mac = |c: char| matches!(c, '⌘' | '⇧' | '⌥' | '⌃');
    if !caps.starts_with(mac) && caps.contains('+') {
        let mut keys: Vec<String> = caps
            .split('+')
            .filter(|part| !part.is_empty())
            .map(str::to_string)
            .collect();
        // "Ctrl++": the key is the plus itself.
        if caps.ends_with('+') {
            keys.push("+".into());
        }
        return keys;
    }
    let mut keys: Vec<String> = Vec::new();
    let mut rest = String::new();
    for c in caps.chars() {
        if rest.is_empty() && mac(c) {
            keys.push(c.to_string());
        } else {
            rest.push(c);
        }
    }
    if !rest.is_empty() {
        keys.push(rest);
    }
    keys
}

/// A borderless icon button of the chrome.
/// How strongly a strip control that can do nothing now is drawn.
pub(crate) const DISABLED_OPACITY: f32 = 0.35;

fn icon_button<'a>(glyph: Glyph, color: iced::Color, on: bool) -> Press<'a> {
    strip_button(glyph, color, on, true)
}

/// A strip control: `glyph` in `color`, lit when `on`, faded when it can
/// do nothing (`able` false).
fn strip_button<'a>(glyph: Glyph, color: iced::Color, on: bool, able: bool) -> Press<'a> {
    let mark = if able {
        glyph::icon(glyph, color, ICON)
    } else {
        glyph::icon_faded(glyph, color, ICON, DISABLED_OPACITY)
    };
    button(
        container(mark)
            .width(Fill)
            .height(Fill)
            .align_x(iced::Center)
            .align_y(iced::Center),
    )
    .style(theme::icon_button(on))
    .padding(0)
    .width(Length::Fixed(ICON_BTN))
    .height(Length::Fixed(ICON_BTN))
}

pub(crate) fn toolbar(app: &App) -> Element<'_, Message> {
    let caps = |action: Action| Some(app.keymap.chord(action).caps());

    // Left: the window buttons (macOS) or the app menu (Windows, Linux),
    // and the sidebar toggle at the sidebar's edge.
    let corner: Element<'_, Message> = if MAC_CHROME {
        traffic_lights(app)
    } else {
        chrome_tip(
            icon_button(Glyph::Menu, theme::fg_muted(), app.show_app_menu).on_press(
                super::heard::said(tr!("Menu"), Message::Window(WindowMsg::ToggleAppMenu)),
            ),
            tr!("Menu"),
            None,
        )
    };
    let sidebar_toggle = chrome_tip(
        icon_button(
            Glyph::PanelLeft,
            if app.show_left_sidebar {
                theme::fg_muted()
            } else {
                theme::dim()
            },
            false,
        )
        .on_press(super::heard::said(
            tr!("Toggle Sidebar"),
            Message::Window(WindowMsg::ToggleLeftSidebar),
        )),
        tr!("Toggle Sidebar"),
        None,
    );
    let left = container(
        row![corner, space().width(Fill), sidebar_toggle]
            .align_y(iced::Center)
            .padding(Padding {
                left: BAR_PAD_L,
                right: BAR_CLUSTER_PAD_R,
                ..Padding::ZERO
            }),
    )
    .width(Length::Fixed(left_cluster_w(app)));

    // Back / forward along the reading trail: with nowhere to go, faded
    // as any strip control that can do nothing now is. In a dimmer grey
    // it was a shade off the one that works.
    let nav = |glyph: Glyph, enabled: bool, name: &str, msg: Message| {
        let mut b = strip_button(glyph, theme::fg_muted(), false, enabled);
        if enabled {
            b = b.on_press(super::heard::said(name, msg));
        }
        b
    };
    let nav = container(
        row![
            chrome_tip(
                nav(
                    Glyph::ChevronLeft,
                    app.can_step_pages(false) || app.proj.history.can_back(),
                    tr!("Back"),
                    Message::Reading(ReadingMsg::GoBack)
                ),
                tr!("Back"),
                caps(Action::GoBack),
            ),
            chrome_tip(
                nav(
                    Glyph::ChevronRight,
                    app.can_step_pages(true) || app.proj.history.can_forward(),
                    tr!("Forward"),
                    Message::Reading(ReadingMsg::GoForward)
                ),
                tr!("Forward"),
                caps(Action::GoForward),
            ),
        ]
        .spacing(2)
        .align_y(iced::Center),
    )
    .padding(iced::padding::left(NAV_PAD_L))
    .width(Length::Fixed(NAV_W));

    let field = container(search_field(app))
        .width(Fill)
        .align_x(iced::Center)
        .padding([0.0, FIELD_MARGIN]);

    // Right: room at the corner (macOS), or the window buttons. The margin
    // is shown and hidden from the View menu, where it is.
    let right: Element<'_, Message> = if MAC_CHROME {
        space().width(Length::Fixed(TOGGLE_SLOT_W)).into()
    } else {
        container(window_buttons(app))
            .padding(iced::padding::left(WIN_BTNS_GAP))
            .into()
    };

    // A fixed bar height, its content centred. The whole bar is the window's
    // drag region; its buttons capture their own clicks, so only its empty
    // parts start a drag.
    mouse_area(
        container(
            row![left, nav, field, right]
                .height(Fill)
                .align_y(iced::Center),
        )
        .width(Fill)
        .height(Length::Fixed(TOOLBAR_H))
        .style(theme::chrome),
    )
    .on_press(Message::Window(WindowMsg::TitleBarDragged))
    .into()
}

/// macOS's window buttons, drawn by Clew (the window is frameless): red,
/// amber and green, showing their glyphs while the pointer is over the
/// cluster, grey while the window has no focus. Being real buttons, they
/// take their own clicks, so a drag from them never moves the window.
pub(crate) fn traffic_lights(app: &App) -> Element<'_, Message> {
    let show_icon = app.controls_hovered;
    let colored = app.window_focused || app.controls_hovered;
    let light = move |color: iced::Color, icon: TrafficIcon, label: &str, msg: Message| {
        let content: Element<'_, Message> = if show_icon {
            iced::widget::canvas::Canvas::new(TrafficGlyph {
                icon,
                color: theme::TRAFFIC_GLYPH,
            })
            .width(12)
            .height(12)
            .into()
        } else {
            space().width(12).height(12).into()
        };
        button(content)
            .style(move |_theme, status: button::Status| {
                let bg = if !colored {
                    theme::TRAFFIC_INACTIVE
                } else {
                    match status {
                        // Native traffic lights keep full colour on hover (only
                        // the glyph appears); they darken only on a press.
                        button::Status::Pressed => theme::with_alpha(color, 0.82),
                        _ => color,
                    }
                };
                button::Style {
                    background: Some(bg.into()),
                    border: iced::Border {
                        radius: 6.0.into(),
                        ..Default::default()
                    },
                    ..button::Style::default()
                }
            })
            .padding(0)
            .on_press(super::heard::said(label, msg))
    };
    let fullscreen = if app.fullscreen {
        tr!("Exit Full Screen")
    } else {
        tr!("Full Screen")
    };
    // No tooltips: native traffic lights show only their glyph on hover.
    mouse_area(
        row![
            light(
                theme::TRAFFIC_CLOSE,
                TrafficIcon::Close,
                tr!("Close"),
                Message::Window(WindowMsg::Close)
            ),
            light(
                theme::TRAFFIC_MINIMIZE,
                TrafficIcon::Minimize,
                tr!("Minimize"),
                Message::Window(WindowMsg::Minimize)
            ),
            light(
                theme::TRAFFIC_ZOOM,
                TrafficIcon::Fullscreen(app.fullscreen),
                fullscreen,
                Message::Window(WindowMsg::ToggleFullscreen)
            ),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .on_enter(Message::Window(WindowMsg::ControlsHover(true)))
    .on_exit(Message::Window(WindowMsg::ControlsHover(false)))
    .into()
}

/// The window buttons of Windows and Linux: minimize, maximize (restore
/// once maximized), close — full height at the top-right corner, where
/// those systems put them.
fn window_buttons(app: &App) -> Element<'_, Message> {
    let key = |glyph: WindowGlyph, close: bool, label: &'static str, msg: Message| {
        let face = move |color: iced::Color| -> Element<'static, Message> {
            container(glyph::window_icon(glyph, color, 10.0))
                .width(Fill)
                .height(Fill)
                .align_x(iced::Center)
                .align_y(iced::Center)
                .into()
        };
        chrome_tip(
            button(face(theme::fg()))
                .style(theme::window_button(close))
                .padding(0)
                .width(Length::Fixed(WIN_BTN_W))
                .height(Fill)
                .on_press(super::heard::said(label, msg)),
            label,
            None,
        )
    };
    let (max_glyph, max_label) = if app.maximized {
        (WindowGlyph::Restore, tr!("Restore"))
    } else {
        (WindowGlyph::Maximize, tr!("Maximize"))
    };
    row![
        key(
            WindowGlyph::Minimize,
            false,
            tr!("Minimize"),
            Message::Window(WindowMsg::Minimize)
        ),
        key(
            max_glyph,
            false,
            max_label,
            Message::Window(WindowMsg::ToggleMaximize)
        ),
        key(
            WindowGlyph::Close,
            true,
            tr!("Close"),
            Message::Window(WindowMsg::Close)
        ),
    ]
    .height(Fill)
    .into()
}

/// The search field in the top bar: files, symbols and — typed after `>`
/// — commands, in the finder it opens. Ask and voice are not here: they
/// live in the window's corner ([`super::askfloat`]).
fn search_field(app: &App) -> Element<'_, Message> {
    let rect = search_field_rect(app);
    let chord = app.keymap.chord(Action::OpenFile).caps();
    let face = button(
        row![
            glyph::icon(Glyph::Search, theme::fg_muted(), 15.0),
            // Cut to the room the field leaves it, with an ellipsis: clipped,
            // it stopped mid-word at its edge.
            container(iced::widget::responsive(|room| {
                let label = tr!("Search Files, Symbols and Commands");
                ts::set_in(
                    text(super::steady::cut(
                        label,
                        room.width,
                        ts::BASE,
                        crate::fonts::UI,
                    ))
                    .font(crate::fonts::in_control(crate::fonts::UI))
                    .color(theme::dim())
                    .wrapping(Wrapping::None),
                    FIELD_H - 2.0,
                    ts::INTER,
                    ts::BASE,
                )
            }))
            .width(Fill)
            .height(Length::Fixed(FIELD_H - 2.0))
            .clip(true),
            control_keycap(chord),
        ]
        .spacing(9)
        .height(Fill)
        .align_y(iced::Center),
    )
    // The whole field is the button, so the pointer shades all of it: the
    // design's 12 before and 6 after, inside its 1 px edge (which iced draws
    // inside the box).
    .style(theme::field_button)
    .padding(Padding {
        top: 1.0,
        right: 6.0 + 1.0,
        bottom: 1.0,
        left: 12.0 + 1.0,
    })
    .width(Length::Fixed(rect.width))
    .height(Length::Fixed(FIELD_H))
    .on_press(super::heard::said(
        tr!("Search Files, Symbols and Commands"),
        Message::Nav(NavMsg::FinderOpened(FinderMode::Files)),
    ));
    face.into()
}

// ---------------------------------------------------------------- tool strip

/// Width of the tool strip down the window's right edge.
pub(crate) const STRIP_W: f32 = 44.0;
/// How far the middle of the strip's tools is from the window's right
/// edge. The gap after the sheet and the strip are one colour, one column
/// to the eye: the tools stand in the middle of that, not of the strip
/// alone, which put them four points right of where they looked to be.
pub(crate) const STRIP_MID: f32 = (STRIP_W + super::sheet::SHEET_GAP) / 2.0;
/// Space above the strip's first tool, and below its last.
const STRIP_PAD_TOP: f32 = 2.0;
const STRIP_PAD_BOTTOM: f32 = 10.0;
/// Gap between the strip's slots.
const STRIP_SPACING: f32 = 2.0;
/// Height of the slot a group rule stands in (the rule itself is 1px).
const STRIP_RULE_H: f32 = 11.0;

/// A tool on the strip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StripTool {
    Overview,
    /// The architecture page.
    Architecture,
    /// The roadmap page.
    Roadmap,
    Stats,
    /// The weak spots page.
    WeakSpots,
    /// The glossary page.
    Glossary,
    /// The program run to its end, for real.
    Run,
    /// A function worked out by the model to its end, on inputs given.
    FakeRun,
    /// The program run under the debugger.
    Debug,
    /// A function worked out by the model, stepped through from its first line.
    FakeDebug,
    /// The four above in one menu, from the bug: where the strip is too
    /// short for them ([`strip_slots`]).
    RunMenu,
    CallGraph,
    ImportGraph,
    TypeMap,
    ProjectMaps,
    /// The ⋯ menu.
    More,
    /// Ask, at the strip's foot ([`STRIP_FOOT`]): the conversation with
    /// Clew, which opens beside it — its microphone in it.
    Ask,
    /// At the strip's very foot.
    Settings,
}

/// The strip's foot, from the top: asking Clew, and Settings at the very
/// foot. Apart from the tools above, which read the project: these are the
/// window's, there with no project open too.
pub(crate) const STRIP_FOOT: [StripTool; 2] = [StripTool::Ask, StripTool::Settings];

/// The strip's tools from the top, in their groups, in the order a project
/// is come to know: the whole of it (Overview, its architecture, the
/// roadmap through it, Stats, its weak spots, its glossary), how its parts connect (its graphs and maps), running it
/// ([`RUN_TOOLS`]) — and More. A rule stands before each group but the
/// first ([`STRIP_RULE_BEFORE`]). The strip holds what opens over the code
/// or below it; what opens in the sidebar is the sidebar's to show
/// ([`super::SIDEBAR_TABS`]). Ask and Settings stand apart, at the strip's
/// foot ([`STRIP_FOOT`]).
pub(crate) const STRIP_TOP: [StripTool; 15] = [
    StripTool::Overview,
    StripTool::Architecture,
    StripTool::Roadmap,
    StripTool::Stats,
    StripTool::WeakSpots,
    StripTool::Glossary,
    StripTool::CallGraph,
    StripTool::ImportGraph,
    StripTool::TypeMap,
    StripTool::ProjectMaps,
    StripTool::Run,
    StripTool::FakeRun,
    StripTool::Debug,
    StripTool::FakeDebug,
    StripTool::More,
];
/// The [`STRIP_TOP`] positions a group rule stands before.
const STRIP_RULE_BEFORE: [usize; 3] = [6, 10, 14];
/// The four ways to run, each a button of its own: for real or worked out
/// by the model, each beside its twin. Behind one bug, Fake Run and Fake
/// Debug were not found. Where the strip is too short for all four, they
/// fold back into the bug's menu ([`StripTool::RunMenu`]).
pub(crate) const RUN_TOOLS: [StripTool; 4] = [
    StripTool::Run,
    StripTool::FakeRun,
    StripTool::Debug,
    StripTool::FakeDebug,
];

/// Where the strip's body starts: under the top bar and the update banner.
pub(crate) fn body_top(app: &App) -> f32 {
    TOOLBAR_H + update_banner_height(app)
}

/// One slot down the strip: a tool, a row of the ⋯ menu laid on the strip,
/// a tool a plugin adds (by its place among `App::plugin_tools`), or a
/// group's rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StripSlot {
    Tool(StripTool),
    Row(ToolsRow),
    Plugin(usize),
    Rule,
}

/// The least room left between the strip's last tool and its foot
/// ([`STRIP_FOOT`]).
const STRIP_FOOT_GAP: f32 = 12.0;

/// Height of the strip's foot ([`STRIP_FOOT`]).
const STRIP_FOOT_H: f32 =
    STRIP_FOOT.len() as f32 * ICON_BTN + (STRIP_FOOT.len() - 1) as f32 * STRIP_SPACING;

/// The strip's slots from the top (its foot, [`STRIP_FOOT`], apart). Where the
/// strip is tall enough, the ⋯ menu's rows are laid on it too, in their
/// groups, and the ⋯ is not there: a menu of what the strip had room to
/// show was a click more for each of them. Shorter, they stay in the menu;
/// shorter still, the four ways to run fold into the bug's menu too.
///
/// The tools plugins add are a group of their own after the ways to run,
/// before the ⋯ or its rows. A strip too short for all of it keeps them
/// while the ⋯ takes its own rows; shorter, they go into the ⋯ menu, at
/// its head; shorter still, the ways to run fold.
pub(crate) fn strip_slots(app: &App) -> Vec<StripSlot> {
    let added = app.plugin_tools().len();
    let top = |with_more: bool, runs_folded: bool, plugins: bool| {
        let mut slots = Vec::new();
        for (i, t) in STRIP_TOP.iter().enumerate() {
            if *t == StripTool::More {
                if plugins && added > 0 {
                    slots.push(StripSlot::Rule);
                    slots.extend((0..added).map(StripSlot::Plugin));
                }
                if !with_more {
                    continue;
                }
            }
            let t = match *t {
                StripTool::Run if runs_folded => StripTool::RunMenu,
                t if runs_folded && RUN_TOOLS.contains(&t) => continue,
                t => t,
            };
            if STRIP_RULE_BEFORE.contains(&i) {
                slots.push(StripSlot::Rule);
            }
            slots.push(StripSlot::Tool(t));
        }
        slots
    };
    let mut inline = top(false, false, true);
    for (i, row) in TOOLS_MENU_ROWS.iter().enumerate() {
        if i == 0 || TOOLS_MENU_SEPARATORS.contains(&i) {
            inline.push(StripSlot::Rule);
        }
        inline.push(StripSlot::Row(*row));
    }
    let height = |slots: &[StripSlot]| {
        slots
            .iter()
            .map(|s| match s {
                StripSlot::Rule => STRIP_RULE_H,
                _ => ICON_BTN,
            })
            .sum::<f32>()
            + slots.len().saturating_sub(1) as f32 * STRIP_SPACING
    };
    let room = app.window_height
        - body_top(app)
        - STATUSBAR_H
        - STRIP_PAD_TOP
        - STRIP_PAD_BOTTOM
        - STRIP_FOOT_H
        - STRIP_FOOT_GAP;
    if height(&inline) <= room {
        return inline;
    }
    if added > 0 {
        let with_plugins = top(true, false, true);
        if height(&with_plugins) <= room {
            return with_plugins;
        }
    }
    let with_runs = top(true, false, false);
    if height(&with_runs) <= room {
        with_runs
    } else {
        top(true, true, false)
    }
}

/// Whether the plugins' tools are in the ⋯ menu: there are some, and the
/// strip has no room for them (see [`strip_slots`]).
pub(crate) fn plugin_tools_in_menu(app: &App) -> bool {
    !app.plugin_tools().is_empty()
        && !strip_slots(app)
            .iter()
            .any(|s| matches!(s, StripSlot::Plugin(_)))
}

/// A tool a plugin adds, as the strip and the ⋯ menu show it: its icon,
/// its name, its keys, and what pressing it sends — its command run, with
/// a project open to run it on.
pub(crate) fn plugin_tool(
    app: &App,
    plugin: &crate::app::plugins::Installed,
    command: &clew_plugin::manifest::Command,
) -> (Glyph, String, Option<String>, Option<Message>) {
    let run = Message::Plugin(crate::app::plugins::PluginMsg::Run {
        id: plugin.id.clone(),
        command: command.id.clone(),
    });
    (
        super::plugins::plugin_icon(command.icon.as_deref().unwrap_or_default()),
        crate::app::plugins::tool_label(plugin, command),
        app.plugin_chord(&plugin.id, &command.id).map(|c| c.caps()),
        app.proj.project.is_some().then_some(run),
    )
}

/// Whether the four ways to run are buttons on the strip, not the bug's
/// menu (see [`strip_slots`]).
pub(crate) fn runs_on_strip(app: &App) -> bool {
    strip_slots(app).contains(&StripSlot::Tool(StripTool::Run))
}

/// Whether the ⋯ menu's rows are on the strip (see [`strip_slots`]).
pub(crate) fn tools_on_strip(app: &App) -> bool {
    strip_slots(app)
        .iter()
        .any(|s| matches!(s, StripSlot::Row(_)))
}

/// Centre of a slot down the strip, in window coordinates; `None` when it
/// is not there (the ⋯ while the menu's rows are on the strip, a row while
/// they are in the menu).
pub(crate) fn strip_slot_center(app: &App, slot: StripSlot) -> Option<iced::Point> {
    let x = app.window_width - STRIP_MID;
    // The foot, up from the strip's bottom: Settings, then Ask.
    if let StripSlot::Tool(tool) = slot
        && let Some(i) = STRIP_FOOT.iter().position(|t| *t == tool)
    {
        let up = (STRIP_FOOT.len() - 1 - i) as f32 * (ICON_BTN + STRIP_SPACING);
        let y = app.window_height - STATUSBAR_H - STRIP_PAD_BOTTOM - ICON_BTN / 2.0 - up;
        return Some(iced::Point::new(x, y));
    }
    let mut y = body_top(app) + STRIP_PAD_TOP;
    for s in strip_slots(app) {
        let h = match s {
            StripSlot::Rule => STRIP_RULE_H,
            _ => ICON_BTN,
        };
        if s == slot {
            return Some(iced::Point::new(x, y + h / 2.0));
        }
        y += h + STRIP_SPACING;
    }
    None
}

/// Centre of a strip tool, in window coordinates. The ⋯, while the menu's
/// rows are on the strip in its place, is where the first of them is.
pub(crate) fn strip_tool_center(app: &App, tool: StripTool) -> iced::Point {
    strip_slot_center(app, StripSlot::Tool(tool))
        .or_else(|| strip_slot_center(app, StripSlot::Row(TOOLS_MENU_ROWS[0])))
        .unwrap_or_else(|| iced::Point::new(app.window_width - STRIP_MID, body_top(app)))
}

/// What a tool of the strip shows and does: its icon, its name, its
/// shortcut, and its message.
pub(crate) fn strip_tool(
    app: &App,
    tool: StripTool,
) -> (Glyph, &'static str, Option<String>, Message) {
    let caps = |action: Action| Some(app.keymap.chord(action).caps());
    match tool {
        StripTool::Overview => (
            Glyph::Layout,
            tr!("Overview"),
            caps(Action::Overview),
            Message::Overview(OverviewMsg::Show),
        ),
        StripTool::Architecture => (
            Glyph::Architecture,
            tr!("Architecture"),
            caps(Action::Architecture),
            Message::Arch(crate::ArchMsg::Show),
        ),
        StripTool::Roadmap => (
            Glyph::Roadmap,
            tr!("Roadmap"),
            caps(Action::Roadmap),
            Message::Road(crate::RoadMsg::Show),
        ),
        StripTool::Stats => (
            Glyph::Stats,
            tr!("Code Statistics"),
            caps(Action::Stats),
            Message::Overview(OverviewMsg::ShowStats),
        ),
        StripTool::WeakSpots => (
            Glyph::WeakSpots,
            tr!("Weak Spots"),
            caps(Action::WeakSpots),
            Message::Weak(crate::WeakMsg::Show),
        ),
        StripTool::Glossary => (
            Glyph::Dictionary,
            tr!("Glossary"),
            caps(Action::Glossary),
            Message::Glossary(GlossaryMsg::Open),
        ),
        // Running it, four ways: for real or worked out by the model, run
        // to its end or stepped through. Each is named as the menu bar
        // names it.
        // With more than one thing to run, the menu to pick from; with
        // one, it runs.
        StripTool::Run => (
            Glyph::Play,
            tr!("Run"),
            caps(Action::Run),
            Message::Debug(DebugMsg::Choose { debug: false }),
        ),
        StripTool::FakeRun => (
            Glyph::FakeRun,
            tr!("Fake Run"),
            caps(Action::FakeRun),
            Message::Fake(crate::FakeMsg::AtCaret { debug: false }),
        ),
        StripTool::Debug => (
            Glyph::Debug,
            tr!("Debug"),
            caps(Action::StartDebug),
            Message::Debug(DebugMsg::Choose { debug: true }),
        ),
        StripTool::FakeDebug => (
            Glyph::FakeDebug,
            tr!("Fake Debug"),
            caps(Action::FakeDebug),
            Message::Fake(crate::FakeMsg::AtCaret { debug: true }),
        ),
        // The four in one menu, where the strip is short.
        StripTool::RunMenu => (
            Glyph::Debug,
            tr!("Run and Debug"),
            None,
            Message::Window(WindowMsg::ToggleRunMenu),
        ),
        StripTool::CallGraph => (
            Glyph::Network,
            tr!("Call Graph"),
            caps(Action::CallGraph),
            Message::Graph(GraphMsg::OpenOverlay(crate::Overlay::ProjectCalls)),
        ),
        StripTool::ImportGraph => (
            Glyph::ImportGraph,
            tr!("Import Graph"),
            caps(Action::ImportGraph),
            Message::Graph(GraphMsg::OpenOverlay(crate::Overlay::ProjectImports)),
        ),
        StripTool::TypeMap => (
            Glyph::TypeMap,
            tr!("Type Graph"),
            caps(Action::TypeGraph),
            Message::Graph(GraphMsg::OpenOverlay(crate::Overlay::ProjectTypes)),
        ),
        StripTool::ProjectMaps => (
            Glyph::ProjectMaps,
            tr!("Project Graphs"),
            caps(Action::ProjectMaps),
            Message::Graph(GraphMsg::OpenOverlay(crate::Overlay::ProjectMaps)),
        ),
        StripTool::More => (
            Glyph::More,
            tr!("More"),
            None,
            Message::Window(WindowMsg::ToggleToolsMenu),
        ),
        StripTool::Ask => (
            Glyph::AskAi,
            tr!("Ask"),
            caps(Action::ToggleAsk),
            Message::Ask(AskMsg::Toggle),
        ),
        StripTool::Settings => (
            Glyph::Settings,
            tr!("Settings"),
            Some(crate::keymap::local_keys("⌘,")),
            Message::Settings(SettingsMsg::Open),
        ),
    }
}

/// Whether a tool of the strip can do anything now. What reads a project
/// does nothing with none open: drawn so, and pressed, nothing — they
/// looked as ready as the rest. Fake Run and Fake Debug work out the
/// function, class or struct the cursor is in, so they need one there
/// (with no cursor placed, one in view).
pub(crate) fn strip_tool_able(app: &App, tool: StripTool) -> bool {
    match tool {
        StripTool::More | StripTool::Ask | StripTool::Settings => true,
        StripTool::FakeRun | StripTool::FakeDebug => app.has_fake_target(),
        _ => app.proj.project.is_some(),
    }
}

/// The tool strip: the project's tools down the window's right edge, each
/// naming itself (and its shortcut) to the left on hover.
pub(crate) fn tool_strip(app: &App) -> Element<'_, Message> {
    let caps = |action: Action| Some(app.keymap.chord(action).caps());
    let tool = |tool: StripTool| -> Element<'_, Message> {
        let (glyph, label, shortcut, msg) = strip_tool(app, tool);
        // Its menu open, the ⋯ is lit: drawn in the text's colour. So is
        // the bug, its Run menu open. Fake Run and Fake Debug, which spend
        // AI calls, in the accent, as their rows in every menu are.
        // Run and Debug each while its menu of what to run is up.
        let choosing = app.proj.run_chooser.as_ref().map(|c| c.debug);
        let on = (tool == StripTool::More && app.show_tools_menu)
            || (tool == StripTool::RunMenu && (app.show_run_menu || choosing.is_some()))
            || (tool == StripTool::Run && choosing == Some(false))
            || (tool == StripTool::Debug && choosing == Some(true));
        let tint = if on { theme::fg() } else { strip_tint(glyph) };
        let able = strip_tool_able(app, tool);
        tip_at(
            strip_button(glyph, tint, on, able)
                .on_press_maybe(able.then(|| super::heard::said(label, msg))),
            label,
            shortcut,
            tooltip::Position::Left,
        )
    };
    let rule = || {
        container(hairline())
            .width(Length::Fixed(16.0))
            .height(Length::Fixed(STRIP_RULE_H))
            .align_y(iced::Center)
    };
    // As wide as the strip, so its tools are centred in it (a column only
    // as wide as its tools was laid at the strip's left edge).
    let mut strip = Column::new()
        .width(Fill)
        .spacing(STRIP_SPACING)
        .align_x(iced::Center);
    let added = app.plugin_tools();
    for slot in strip_slots(app) {
        strip = strip.push(match slot {
            StripSlot::Rule => rule().into(),
            StripSlot::Tool(t) => tool(t),
            // A plugin's tool: its icon in the chrome's grey, as the tools
            // of Clew's own that are not the AI's are.
            StripSlot::Plugin(at) => match added.get(at) {
                Some((plugin, command)) => {
                    let (glyph, label, keys, msg) = plugin_tool(app, plugin, command);
                    tip_at(
                        strip_button(glyph, theme::fg_muted(), false, msg.is_some())
                            .on_press_maybe(msg.map(|m| super::heard::said(&label, m))),
                        label,
                        keys,
                        tooltip::Position::Left,
                    )
                }
                None => space().into(),
            },
            StripSlot::Row(row) => {
                let (glyph, label, msg) = tools_row(app, row);
                // A pass under way: Explain All's own icon where it stands
                // at rest, in a ring that turns round it — in the accent, as
                // the AI at work is marked everywhere. Nothing to press
                // (`tools_row`): the pass is stopped at its count, on the
                // status bar. Its stop here was a ×, then a square, and
                // neither said what was running.
                let face = if row == ToolsRow::ExplainAll && app.proj.explain.running {
                    button(super::meter::ringed(
                        glyph,
                        theme::accent(),
                        ICON,
                        EXPLAIN_ALL_INK,
                        ICON_BTN,
                    ))
                    .style(theme::icon_button(false))
                    .padding(0)
                    .width(Length::Fixed(ICON_BTN))
                    .height(Length::Fixed(ICON_BTN))
                } else {
                    strip_button(glyph, strip_tint(glyph), false, msg.is_some())
                };
                tip_at(
                    face.on_press_maybe(msg.map(|m| super::heard::said(&label, m))),
                    label,
                    caps(tools_row_action(row)),
                    tooltip::Position::Left,
                )
            }
        });
    }
    strip = strip
        .push(space().height(Fill))
        .push(strip_ask(app))
        .push(tool(StripTool::Settings));
    // The gap after the sheet is the strip's colour too: the tools are in
    // the middle of the two ([`STRIP_MID`]), the strip keeping the gap's
    // width clear at its right.
    container(strip.padding(Padding {
        top: STRIP_PAD_TOP,
        right: 2.0 * STRIP_MID - STRIP_W,
        bottom: STRIP_PAD_BOTTOM,
        left: 0.0,
    }))
    .width(Length::Fixed(STRIP_W))
    .height(Fill)
    .style(theme::strip)
    .into()
}

/// The middle of the ink of Explain All's icon, from the middle of its
/// box: its lines and spark are drawn high in the glyph's grid, a little
/// over a pixel above the centre at the strip's size — where its ring is
/// centred, the icon staying where it stands at rest.
const EXPLAIN_ALL_INK: iced::Vector = iced::Vector::new(0.0, -1.2);

/// A strip tool's colour at rest: the accent for the AI's own mark
/// ([`Glyph::marks_ai`]), as Ask at the strip's foot is; the chrome's
/// muted grey for the rest, Explain All and the fake runs among them.
fn strip_tint(glyph: Glyph) -> iced::Color {
    if glyph.marks_ai() {
        theme::accent()
    } else {
        theme::fg_muted()
    }
}

/// Ask, on the strip's foot: its mark in the accent, as what asks the
/// model is marked everywhere, with a dot for an answer not read yet
/// ([`super::askfloat::ask_mark`]). Lit while the conversation is open
/// beside it; pressed again, it is put away.
fn strip_ask(app: &App) -> Element<'_, Message> {
    let (_, label, shortcut, msg) = strip_tool(app, StripTool::Ask);
    let open = app.ask_view.is_open();
    tip_at(
        button(container(super::askfloat::ask_mark(app, ICON)).center(Fill))
            .style(theme::icon_button(open))
            .padding(0)
            .width(Length::Fixed(ICON_BTN))
            .height(Length::Fixed(ICON_BTN))
            .on_press(super::heard::said(label, msg)),
        label,
        shortcut,
        tooltip::Position::Left,
    )
}

// ------------------------------------------------------------------ ⋯ menu

/// A row of the ⋯ menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ToolsRow {
    ExplainAll,
    SetUp,
    Tutorial,
}

/// The ⋯ menu's rows, top to bottom, in two groups: understanding the
/// project, and help. Each tool is where what it opens is: walkthroughs and
/// the reader's notes in the sidebar, opening another
/// project in the app menu, the language servers on the status bar and in
/// Settings, the keyboard shortcuts in the app menu and on ⌘/ — none of
/// them here. The menu is built from this list, and the
/// tutorial points at rows by their position in it — so the two cannot
/// drift.
pub(crate) const TOOLS_MENU_ROWS: [ToolsRow; 3] =
    [ToolsRow::ExplainAll, ToolsRow::SetUp, ToolsRow::Tutorial];

/// The [`TOOLS_MENU_ROWS`] positions a separator stands before.
pub(crate) const TOOLS_MENU_SEPARATORS: [usize; 1] = [2];
/// The [`TOOLS_MENU_ROWS`] positions a heading stands over, and what it
/// says: the group of rows it names.
pub(crate) const TOOLS_MENU_HEADINGS: [(usize, &str); 2] = [
    (0, tr_noop!("Understand the Project")),
    (2, tr_noop!("Help")),
];

#[cfg(test)]
impl ToolsRow {
    /// This row's position in [`TOOLS_MENU_ROWS`] (0 = top).
    pub(crate) const fn index(self) -> usize {
        let mut i = 0;
        while i < TOOLS_MENU_ROWS.len() {
            if TOOLS_MENU_ROWS[i] as u8 == self as u8 {
                return i;
            }
            i += 1;
        }
        // Every variant is listed (a test enforces it); unreachable otherwise.
        TOOLS_MENU_ROWS.len()
    }
}

/// Width of the ⋯ menu's panel as designed.
const TOOLS_MENU_DESIGN_W: f32 = 248.0;

/// Width of a menu panel holding `rows` (each a label and the width of what
/// trails it) and `headings`: as designed, or wider when a label in the
/// reader's language needs it, so no row wraps.
pub(crate) fn menu_w(design: f32, rows: &[(&str, f32)], headings: &[&str]) -> f32 {
    // A row: its padding, its icon's gutter and the gaps around the label.
    const ROW_CHROME: f32 = 2.0 * 9.0 + 15.0 + 3.0 * 10.0 + 2.0 * MENU_PAD;
    let label = |l: &str| super::sheet::text_width(l, ts::BASE, crate::fonts::UI);
    let widest_row = rows
        .iter()
        .map(|(l, trailing)| label(l) + trailing + ROW_CHROME)
        .fold(0.0, f32::max);
    let widest_heading = headings
        .iter()
        .map(|h| {
            super::sheet::text_width(h, ts::SMALL, crate::fonts::UI_MEDIUM)
                + 2.0 * 9.0
                + 2.0 * MENU_PAD
        })
        .fold(0.0, f32::max);
    design.max(widest_row).max(widest_heading).ceil()
}

/// The action a ⋯ menu row runs, whose shortcut is shown on the row and in
/// its tip on the strip: every row has one.
pub(crate) fn tools_row_action(row: ToolsRow) -> Action {
    match row {
        ToolsRow::ExplainAll => Action::ExplainAll,
        ToolsRow::SetUp => Action::SetUpProject,
        ToolsRow::Tutorial => Action::Tutorial,
    }
}

/// What a ⋯ menu row says.
pub(crate) fn tools_row_label(row: ToolsRow) -> &'static str {
    match row {
        ToolsRow::ExplainAll => tr!("Explain All"),
        ToolsRow::SetUp => tr!("Set Up Project"),
        ToolsRow::Tutorial => tr!("Tutorial"),
    }
}

/// Width of the ⋯ menu's panel, in the reader's language.
pub(crate) fn tools_menu_w(app: &App) -> f32 {
    let chord = |r: ToolsRow| {
        super::sheet::text_width(
            &app.keymap.chord(tools_row_action(r)).caps(),
            ts::SMALL,
            crate::fonts::UI,
        )
    };
    let mut rows: Vec<(&str, f32)> = TOOLS_MENU_ROWS
        .iter()
        .map(|&r| (tools_row_label(r), chord(r)))
        .collect();
    let mut headings: Vec<&str> = TOOLS_MENU_HEADINGS
        .iter()
        .map(|&(_, h)| crate::i18n::lookup(h))
        .collect();
    // The plugins' tools, while the menu has them.
    let added: Vec<(String, f32)> = if plugin_tools_in_menu(app) {
        app.plugin_tools()
            .into_iter()
            .map(|(plugin, command)| {
                let (_, label, keys, _) = plugin_tool(app, plugin, command);
                let keys = keys.map_or(0.0, |k| {
                    super::sheet::text_width(&k, ts::SMALL, crate::fonts::UI)
                });
                (label, keys)
            })
            .collect()
    } else {
        Vec::new()
    };
    if !added.is_empty() {
        headings.push(tr!("Plugins"));
    }
    rows.extend(added.iter().map(|(label, keys)| (label.as_str(), *keys)));
    menu_w(TOOLS_MENU_DESIGN_W, &rows, &headings)
}

/// Height of the plugins' tools in the ⋯ menu, at its head: their heading,
/// their rows, and the rule after them. Nothing while the strip has them.
fn plugin_menu_h(app: &App) -> f32 {
    if !plugin_tools_in_menu(app) {
        return 0.0;
    }
    MENU_HEADING_H
        + MENU_ROW_SPACING
        + app.plugin_tools().len() as f32 * (MENU_ROW_H + MENU_ROW_SPACING)
        + MENU_SEP_H
        + MENU_ROW_SPACING
}
/// Inner padding of a menu panel: the design's 5, inside the panel's 1 px
/// edge — which CSS lays outside the padding and iced draws inside it.
pub(crate) const MENU_PAD: f32 = 5.0 + 1.0;
/// Height of one menu row.
const MENU_ROW_H: f32 = 32.0;
/// Height of a heading over a group of menu rows.
const MENU_HEADING_H: f32 = 24.0;
/// Gap between menu rows.
pub(crate) const MENU_ROW_SPACING: f32 = 0.0;
/// Height of a separator between groups of rows.
const MENU_SEP_H: f32 = 11.0;
/// Gap between the strip's buttons and a menu one of them opened.
const STRIP_MENU_GAP: f32 = 10.0;

/// Room the ⋯ menu keeps from the window's foot, and from the top bar.
const MENU_EDGE: f32 = 8.0;

/// Height of one row of a right-click menu: the file tree's own rows',
/// closer set than a menu's opened from a button. A right-click offers
/// twenty things of the code, and at a menu's 32 they stood as tall as the
/// window.
const CONTEXT_ROW_H: f32 = 28.0;

/// The height of a right-click menu of `rows` rows in groups set apart by
/// `separators`, every row shown.
pub(crate) fn context_menu_h(rows: usize, separators: usize) -> f32 {
    2.0 * MENU_PAD
        + rows as f32 * (CONTEXT_ROW_H + MENU_ROW_SPACING)
        + separators as f32 * (MENU_SEP_H + MENU_ROW_SPACING)
}

/// The ⋯ menu panel's height, every row of it shown.
pub(crate) fn tools_menu_h(app: &App) -> f32 {
    plugin_menu_h(app)
        + 2.0 * MENU_PAD
        + TOOLS_MENU_ROWS.len() as f32 * (MENU_ROW_H + MENU_ROW_SPACING)
        + TOOLS_MENU_SEPARATORS.len() as f32 * (MENU_SEP_H + MENU_ROW_SPACING)
        + TOOLS_MENU_HEADINGS.len() as f32 * (MENU_HEADING_H + MENU_ROW_SPACING)
}

/// Distance of the ⋯ menu panel from the window's top edge: level with the
/// ⋯ button it opens from — or raised so it ends above the window's foot,
/// but not over the top bar. The strip falls back to ⋯ in a short window,
/// where the menu hung from the button ran past the foot: its last rows
/// could not be reached.
pub(crate) fn tools_menu_top(app: &App) -> f32 {
    let at_button = strip_tool_center(app, StripTool::More).y - ICON_BTN / 2.0;
    let ends_at_foot = app.window_height - MENU_EDGE - tools_menu_h(app);
    at_button.min(ends_at_foot).max(TOOLBAR_H + MENU_EDGE)
}

/// The most the ⋯ menu panel may take: what is left under its top; past
/// it, its rows scroll.
pub(crate) fn tools_menu_room(app: &App) -> f32 {
    (app.window_height - MENU_EDGE - tools_menu_top(app)).max(MENU_ROW_H)
}

/// Distance of the ⋯ menu panel from the window's right edge: just left of
/// the strip's buttons.
pub(crate) const TOOLS_MENU_RIGHT: f32 = STRIP_MID + ICON_BTN / 2.0 + STRIP_MENU_GAP;

/// Window-space rectangle covering `count` consecutive ⋯ menu rows starting
/// at row `first`, spanning the item column (inside the panel's padding).
#[cfg(test)]
pub(crate) fn tools_menu_rows_rect(app: &App, first: usize, count: usize) -> iced::Rectangle {
    let last = (first + count.max(1) - 1).min(TOOLS_MENU_ROWS.len() - 1);
    // On the strip, where it had room for them: their buttons there.
    if let (Some(a), Some(b)) = (
        strip_slot_center(app, StripSlot::Row(TOOLS_MENU_ROWS[first])),
        strip_slot_center(app, StripSlot::Row(TOOLS_MENU_ROWS[last])),
    ) {
        let half = ICON_BTN / 2.0;
        return iced::Rectangle {
            x: a.x - half,
            y: a.y - half,
            width: ICON_BTN,
            height: b.y - a.y + ICON_BTN,
        };
    }
    // Under the plugins' tools, where the menu has them at its head.
    let top = tools_menu_top(app) + plugin_menu_h(app);
    let top_of = |i: usize| {
        let seps = TOOLS_MENU_SEPARATORS.iter().filter(|&&s| s <= i).count() as f32;
        let heads = TOOLS_MENU_HEADINGS.iter().filter(|&&(h, _)| h <= i).count() as f32;
        top + MENU_PAD
            + i as f32 * (MENU_ROW_H + MENU_ROW_SPACING)
            + seps * (MENU_SEP_H + MENU_ROW_SPACING)
            + heads * (MENU_HEADING_H + MENU_ROW_SPACING)
    };
    let last = first + count.max(1) - 1;
    let y = top_of(first);
    iced::Rectangle {
        x: app.window_width - TOOLS_MENU_RIGHT - tools_menu_w(app) + MENU_PAD,
        y,
        width: tools_menu_w(app) - 2.0 * MENU_PAD,
        height: top_of(last) + MENU_ROW_H - y,
    }
}

/// One row of a menu: an icon in a fixed gutter, the label, and what
/// trails it (a shortcut, a check). Every menu's rows are these — the
/// strip's, View, ☰, and the right-click menus' ([`context_item`]) — and
/// [`menu_w`] counts them so. With no `glyph` its gutter is kept empty, so
/// its label stands in line with its neighbours' that have one.
pub(crate) fn menu_item<'a>(
    glyph: Option<Glyph>,
    label: String,
    trailing: Element<'a, Message>,
    msg: Option<Message>,
) -> Element<'a, Message> {
    // The AI's own mark, in the accent as everywhere; every other row's
    // icon is quiet, an AI command's own glyph among them.
    let color = |g: Glyph| {
        if g.marks_ai() {
            theme::accent()
        } else {
            theme::fg_muted()
        }
    };
    let gutter: Element<'a, Message> = match glyph {
        // A row that can do nothing now: its icon faded with its words —
        // a spark at full strength led a name drawn faded.
        Some(g) if msg.is_none() => glyph::icon_faded(g, color(g), 15.0, DISABLED_OPACITY),
        Some(g) => glyph::icon(g, color(g), 15.0),
        None => space().width(15).into(),
    };
    menu_row(gutter, label, trailing, msg, MENU_ROW_H)
}

/// A row of a right-click menu — the code's, the file tree's: a menu's
/// row ([`menu_item`]) led by its own `glyph`, [`CONTEXT_ROW_H`] high.
pub(crate) fn context_item<'a>(
    glyph: Glyph,
    label: String,
    trailing: Element<'a, Message>,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let color = if glyph.marks_ai() {
        theme::accent()
    } else {
        theme::fg_muted()
    };
    let gutter = match msg {
        None => glyph::icon_faded(glyph, color, 15.0, DISABLED_OPACITY),
        Some(_) => glyph::icon(glyph, color, 15.0),
    };
    menu_row(gutter, label, trailing, msg, CONTEXT_ROW_H)
}

/// A menu's row, `height` high, its icon's `gutter` before its label.
fn menu_row<'a>(
    gutter: Element<'a, Message>,
    label: String,
    trailing: Element<'a, Message>,
    msg: Option<Message>,
    height: f32,
) -> Element<'a, Message> {
    let mut b = button(
        Row::new()
            .push(container(gutter).width(15))
            .push(ts::set_in(
                text(label.clone()).wrapping(Wrapping::None),
                height,
                ts::INTER,
                ts::BASE,
            ))
            .push(space().width(Fill))
            .push(trailing)
            .spacing(10)
            .height(Fill)
            .align_y(iced::Center),
    )
    .style(theme::menu_row)
    .width(Fill)
    .height(Length::Fixed(height))
    .padding([0, 9]);
    if let Some(msg) = msg {
        b = b.on_press(super::heard::said(&label, msg));
    }
    b.into()
}

/// The width of the sidebar's More views menu.
const VIEWS_MENU_W: f32 = 220.0;

/// The sidebar's More views menu, from the ⋯ after its views: the views
/// not on the strip — a function's calls, a value's flow, the imports,
/// the reader's notes, the API docs — the one showing checked.
pub(crate) fn views_menu(app: &App) -> Element<'_, Message> {
    use super::sidebar::{
        SIDEBAR_TABS, STRIP_VIEWS, VIEWS_ROW_H, VIEWS_ROW_RIGHT_PAD, VIEWS_ROW_TOP, tab_glyph,
        tab_name,
    };
    let ticked = |shown: bool| -> Element<'_, Message> {
        if shown && app.show_left_sidebar {
            glyph::icon(Glyph::Check, theme::accent(), 14.0)
        } else {
            slot()
        }
    };
    let mut items: Vec<Element<'_, Message>> = SIDEBAR_TABS
        .iter()
        .skip(STRIP_VIEWS)
        .map(|(_, tab)| {
            menu_item(
                Some(tab_glyph(*tab)),
                tab_name(*tab).to_string(),
                ticked(app.sidebar == *tab),
                Some(Message::Window(WindowMsg::SidebarTabPicked(*tab))),
            )
        })
        .collect();
    // The plugins' views after Clew's own, under a rule: each by its icon
    // and its name, as the rows above are.
    let added = app.plugin_views();
    if !added.is_empty() {
        items.push(menu_separator());
    }
    // Two rows named alike — two plugins' views, or one named as a view
    // of Clew's own is — are told apart by the plugin's id after the
    // name, as the palette's rows are.
    let alike = crate::app::plugins::alike_key;
    let mut named: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for name in SIDEBAR_TABS
        .iter()
        .map(|(_, tab)| alike(tab_name(*tab)))
        .chain(
            added
                .iter()
                .map(|(_, view)| alike(&crate::app::plugins::view_title(view))),
        )
    {
        *named.entry(name).or_default() += 1;
    }
    for (plugin, view) in added {
        let side = crate::app::plugins::SideRef {
            plugin: plugin.id.clone(),
            view: view.id.clone(),
        };
        let mut title = crate::app::plugins::view_title(view);
        if named.get(&alike(&title)).is_some_and(|n| *n > 1) {
            title = format!("{title} ({})", plugin.id);
        }
        items.push(menu_item(
            Some(super::plugins::plugin_icon(view.icon())),
            title,
            ticked(app.sidebar == SidebarTab::Plugin && app.side_plugin.as_ref() == Some(&side)),
            Some(Message::Plugin(crate::app::plugins::PluginMsg::ShowSide(
                side,
            ))),
        ));
    }
    let rows = Column::with_children(items).spacing(MENU_ROW_SPACING);
    // Hung from the ⋯, its right edge under the row's.
    let top = body_top(app) + VIEWS_ROW_TOP + VIEWS_ROW_H + 3.0;
    let left = (app.sidebar_width - VIEWS_ROW_RIGHT_PAD - VIEWS_MENU_W).max(4.0);
    // Plugins add rows without end: in a window shorter than the menu its
    // rows scroll in what there is, as the ⋯ menu's do. Its last views
    // ran past the window's foot, out of reach.
    let room = (app.window_height - MENU_EDGE - top).max(MENU_ROW_H + 2.0 * MENU_PAD);
    let rows: Element<'_, Message> = if views_menu_h(app) > room {
        scrollable(rows.padding(iced::padding::right(APP_MENU_LANE)))
            .direction(thin_scroll())
            .style(theme::cue_scrollbar)
            .height(Length::Fixed(room - 2.0 * MENU_PAD))
            .into()
    } else {
        rows.into()
    };
    let panel = container(rows)
        .width(VIEWS_MENU_W)
        .padding(MENU_PAD)
        .style(theme::modal_panel);
    modal(
        panel,
        Placement::TopLeft { top, left },
        Backdrop::Clear(Message::Window(WindowMsg::ToggleViewsMenu)),
    )
}

/// The More Views menu's height, every row of it shown.
pub(crate) fn views_menu_h(app: &App) -> f32 {
    use super::sidebar::{SIDEBAR_TABS, STRIP_VIEWS};
    let added = app.plugin_views().len();
    let rows = SIDEBAR_TABS.len() - STRIP_VIEWS + added;
    let rule = match added {
        0 => 0.0,
        _ => MENU_SEP_H + MENU_ROW_SPACING,
    };
    2.0 * MENU_PAD + rows as f32 * (MENU_ROW_H + MENU_ROW_SPACING) + rule
}

/// A heading over a group of menu rows, naming it.
pub(crate) fn menu_heading<'a>(label: &'a str) -> Element<'a, Message> {
    container(ts::set_in(
        text(label)
            .font(crate::fonts::UI_MEDIUM)
            .color(theme::dim()),
        ts::INTER.normal(ts::SMALL),
        ts::INTER,
        ts::SMALL,
    ))
    .height(Length::Fixed(MENU_HEADING_H))
    .align_y(iced::alignment::Vertical::Bottom)
    .padding(Padding {
        top: 6.0,
        right: 9.0,
        bottom: 4.0,
        left: 9.0,
    })
    .into()
}

/// A separator between groups of menu rows.
pub(crate) fn menu_separator<'a>() -> Element<'a, Message> {
    container(hairline())
        .height(Length::Fixed(MENU_SEP_H))
        .align_y(iced::Center)
        .padding([0, 4])
        .into()
}

/// A shortcut trailing a menu row.
fn menu_chord<'a>(app: &App, action: Action) -> Element<'a, Message> {
    text(app.keymap.shown(action))
        .size(ts::SMALL)
        .color(theme::dim())
        .into()
}

/// The ⋯ menu: what the strip has no room for, in [`TOOLS_MENU_ROWS`] order,
/// opening to the left of its button. Its rows are a glyph, a name, and the
/// keys of those that have them.
pub(crate) fn tools_menu(app: &App) -> Element<'_, Message> {
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    // The plugins' tools the strip has no room for, where they stand on
    // it: before the rows of Clew's own.
    if plugin_tools_in_menu(app) {
        items.push(menu_heading(tr!("Plugins")));
        for (plugin, command) in app.plugin_tools() {
            let (glyph, label, keys, msg) = plugin_tool(app, plugin, command);
            let keys: Element<'_, Message> = match keys {
                Some(keys) => text(keys).size(ts::SMALL).color(theme::dim()).into(),
                None => slot(),
            };
            items.push(menu_item(Some(glyph), label, keys, msg));
        }
        items.push(menu_separator());
    }
    for (i, &r) in TOOLS_MENU_ROWS.iter().enumerate() {
        if TOOLS_MENU_SEPARATORS.contains(&i) {
            items.push(menu_separator());
        }
        if let Some(&(_, heading)) = TOOLS_MENU_HEADINGS.iter().find(|&&(h, _)| h == i) {
            items.push(menu_heading(crate::i18n::lookup(heading)));
        }
        let (glyph, label, msg) = tools_row(app, r);
        let keys = menu_chord(app, tools_row_action(r));
        items.push(menu_item(Some(glyph), label, keys, msg));
    }
    let rows = Column::with_children(items).spacing(MENU_ROW_SPACING);
    let room = tools_menu_room(app);
    // A window shorter than the menu: its rows scroll in what there is.
    let rows: Element<'_, Message> = if tools_menu_h(app) > room {
        // The app's own bar, shown at rest, in its lane right of the rows.
        scrollable(rows.padding(iced::padding::right(APP_MENU_LANE)))
            .direction(thin_scroll())
            .style(theme::cue_scrollbar)
            .height(Length::Fixed(room - 2.0 * MENU_PAD))
            .into()
    } else {
        rows.into()
    };
    let panel = container(rows)
        .width(tools_menu_w(app))
        .padding(MENU_PAD)
        // Rounded as every other menu is: its 11 set it apart by a pixel.
        .style(theme::modal_panel);
    modal(
        panel,
        Placement::TopRight {
            top: tools_menu_top(app),
            right: TOOLS_MENU_RIGHT,
        },
        Backdrop::Clear(Message::Window(WindowMsg::ToggleToolsMenu)),
    )
}

/// A row of the bug's Run menu, where the strip is too short for the four
/// buttons ([`RUN_TOOLS`]): the program run for real, or worked out by the
/// model ("fake"), to its end or stepped through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RunRow {
    Run,
    Debug,
    FakeRun,
    FakeDebug,
}

/// The Run menu's rows, top down: the real ones, then the model's.
pub(crate) const RUN_MENU_ROWS: [RunRow; 4] = [
    RunRow::Run,
    RunRow::Debug,
    RunRow::FakeRun,
    RunRow::FakeDebug,
];

/// The [`RUN_MENU_ROWS`] positions a separator stands before: between the
/// real runs and the model's, as the ⋯ menu's groups are set apart.
const RUN_MENU_SEPARATORS: [usize; 1] = [2];
/// The [`RUN_MENU_ROWS`] positions a heading stands over, and what it says.
const RUN_MENU_HEADINGS: [(usize, &str); 2] = [
    (0, tr_noop!("Run the Program")),
    (2, tr_noop!("Work It Out with AI")),
];

/// Width of the Run menu's panel as designed.
const RUN_MENU_DESIGN_W: f32 = 232.0;

/// The action a Run menu row runs, whose shortcut the row shows.
pub(crate) fn run_row_action(row: RunRow) -> Action {
    match row {
        RunRow::Run => Action::Run,
        RunRow::Debug => Action::StartDebug,
        RunRow::FakeRun => Action::FakeRun,
        RunRow::FakeDebug => Action::FakeDebug,
    }
}

/// What a Run menu row shows and does: its icon, its name, and its message
/// (`None` while it can do nothing: no project to run, no function where
/// the cursor is to work out).
pub(crate) fn run_row(app: &App, row: RunRow) -> (Glyph, &'static str, Option<Message>) {
    let project = app.proj.project.is_some();
    // As the strip's own buttons: a definition where the cursor is.
    let fake = app.has_fake_target();
    match row {
        RunRow::Run => (
            Glyph::Play,
            tr!("Run"),
            project.then_some(Message::Debug(DebugMsg::Choose { debug: false })),
        ),
        RunRow::Debug => (
            Glyph::Debug,
            tr!("Debug"),
            project.then_some(Message::Debug(DebugMsg::Choose { debug: true })),
        ),
        RunRow::FakeRun => (
            Glyph::FakeRun,
            tr!("Fake Run"),
            fake.then_some(Message::Fake(crate::FakeMsg::AtCaret { debug: false })),
        ),
        RunRow::FakeDebug => (
            Glyph::FakeDebug,
            tr!("Fake Debug"),
            fake.then_some(Message::Fake(crate::FakeMsg::AtCaret { debug: true })),
        ),
    }
}

/// Whether `message` is one a Run menu row sends: picking it puts the menu
/// away.
pub(crate) fn closes_run_menu(message: &Message) -> bool {
    matches!(
        message,
        Message::Debug(DebugMsg::Run | DebugMsg::Start | DebugMsg::Choose { .. })
            | Message::Fake(crate::FakeMsg::AtCaret { .. })
    )
}

/// Width of the Run menu's panel, in the reader's language.
pub(crate) fn run_menu_w(app: &App) -> f32 {
    let chord = |r: RunRow| {
        super::sheet::text_width(
            &app.keymap.chord(run_row_action(r)).caps(),
            ts::SMALL,
            crate::fonts::UI,
        )
    };
    let rows: Vec<(&str, f32)> = RUN_MENU_ROWS
        .iter()
        .map(|&r| (run_row(app, r).1, chord(r)))
        .collect();
    let headings: Vec<&str> = RUN_MENU_HEADINGS
        .iter()
        .map(|&(_, h)| crate::i18n::lookup(h))
        .collect();
    menu_w(RUN_MENU_DESIGN_W, &rows, &headings)
}

/// The Run menu panel's height.
fn run_menu_h() -> f32 {
    2.0 * MENU_PAD
        + RUN_MENU_ROWS.len() as f32 * (MENU_ROW_H + MENU_ROW_SPACING)
        + RUN_MENU_SEPARATORS.len() as f32 * (MENU_SEP_H + MENU_ROW_SPACING)
        + RUN_MENU_HEADINGS.len() as f32 * (MENU_HEADING_H + MENU_ROW_SPACING)
}

/// Distance of the Run menu panel from the window's top edge: level with
/// the bug it opens from, or raised to end above the window's foot.
pub(crate) fn run_menu_top(app: &App) -> f32 {
    let at_button = strip_tool_center(app, StripTool::RunMenu).y - ICON_BTN / 2.0;
    let ends_at_foot = app.window_height - MENU_EDGE - run_menu_h();
    at_button.min(ends_at_foot).max(TOOLBAR_H + MENU_EDGE)
}

/// The strip's Run menu: Run and Debug, then Fake Run and Fake Debug, each
/// with its keys, opening to the left of the bug.
pub(crate) fn run_menu(app: &App) -> Element<'_, Message> {
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    for (i, &r) in RUN_MENU_ROWS.iter().enumerate() {
        if RUN_MENU_SEPARATORS.contains(&i) {
            items.push(menu_separator());
        }
        if let Some(&(_, heading)) = RUN_MENU_HEADINGS.iter().find(|&&(h, _)| h == i) {
            items.push(menu_heading(crate::i18n::lookup(heading)));
        }
        let (glyph, label, msg) = run_row(app, r);
        let keys = menu_chord(app, run_row_action(r));
        items.push(menu_item(Some(glyph), label.to_string(), keys, msg));
    }
    let panel = container(Column::with_children(items).spacing(MENU_ROW_SPACING))
        .width(run_menu_w(app))
        .padding(MENU_PAD)
        .style(theme::modal_panel);
    modal(
        panel,
        Placement::TopRight {
            top: run_menu_top(app),
            right: TOOLS_MENU_RIGHT,
        },
        Backdrop::Clear(Message::Window(WindowMsg::ToggleRunMenu)),
    )
}

/// Width of the menu of what there is to run as designed, and the most a
/// long name widens it to: past it, what a row is given is cut short.
const RUN_CHOOSER_DESIGN_W: f32 = 264.0;
const RUN_CHOOSER_MAX_W: f32 = 440.0;
/// Height of its heading's row: the heading, and the + beside it.
const RUN_CHOOSER_HEAD_H: f32 = 28.0;
/// The side of a control of a menu's own ([`menu_control`]).
const MENU_CONTROL: f32 = 24.0;
/// A row's padding in it: its settings stand at its end, their glyph where
/// a row's shortcut ends.
const RUN_CHOOSER_ROW_PAD: Padding = Padding {
    top: 0.0,
    right: 4.0,
    bottom: 0.0,
    left: 9.0,
};

/// A control of a menu's own — a row's settings, the + beside its heading
/// — drawn as its glyph alone and named where the pointer rests; one that
/// can do nothing now faded.
fn menu_control<'a>(glyph: Glyph, name: &'a str, msg: Message, able: bool) -> Element<'a, Message> {
    let mark = match able {
        true => glyph::icon(glyph, theme::fg_muted(), 15.0),
        false => glyph::icon_faded(glyph, theme::fg_muted(), 15.0, DISABLED_OPACITY),
    };
    let control = button(container(mark).center(Fill))
        .style(theme::icon_button(false))
        .padding(0)
        .width(MENU_CONTROL)
        .height(MENU_CONTROL)
        .on_press_maybe(able.then(|| super::heard::said(name, msg)));
    tip_at(control, name, None, tooltip::Position::Top)
}

/// What a row's settings control is called: what it opens.
pub(crate) fn run_settings_name(target: &crate::app::runchoice::RunTarget) -> &'static str {
    use crate::app::runchoice::RunTarget;
    match target {
        RunTarget::Launch { .. } => tr!("Open launch.json"),
        RunTarget::Script { .. } => tr!("Open package.json"),
        RunTarget::File { .. } | RunTarget::Cargo { .. } | RunTarget::Test { .. } => {
            tr!("Edit Configuration")
        }
    }
}

/// The keys of the action a menu of what to run is for: Run's, or Debug's.
fn run_chooser_keys(app: &App, debug: bool) -> String {
    app.keymap.shown(match debug {
        true => Action::StartDebug,
        false => Action::Run,
    })
}

/// The keys that run row `i` of the menu, where keys do: the test the
/// caret is in by Run Test's — Debug Test's, in Debug's menu — and the
/// first row after it by the menu's own, as the one Run runs with nothing
/// chosen.
fn run_chooser_row_keys(
    app: &App,
    chooser: &crate::app::runchoice::RunChooser,
    i: usize,
) -> Option<String> {
    use crate::app::runchoice::RunTarget;
    let test = |r: &crate::app::runchoice::Choice| matches!(r.target, RunTarget::Test { .. });
    if test(chooser.rows.get(i)?) {
        return Some(app.keymap.shown(match chooser.debug {
            true => Action::DebugTest,
            false => Action::RunTest,
        }));
    }
    (chooser.rows.iter().position(|r| !test(r)) == Some(i))
        .then(|| run_chooser_keys(app, chooser.debug))
}

/// What a row of the menu takes beside its label and what it is given: its
/// padding, its settings, the gaps between its parts, and the keys that
/// run it, where keys do.
fn run_chooser_row_chrome(keys: Option<&str>) -> f32 {
    let keys = match keys {
        Some(keys) => super::sheet::text_width(keys, ts::SMALL, crate::fonts::UI) + 10.0,
        None => 0.0,
    };
    RUN_CHOOSER_ROW_PAD.left + RUN_CHOOSER_ROW_PAD.right + MENU_CONTROL + 2.0 * 10.0 + keys
}

/// Width of the menu of what there is to run: as designed, or wider for a
/// row's name and what it is given, up to [`RUN_CHOOSER_MAX_W`].
fn run_chooser_w(app: &App, chooser: &crate::app::runchoice::RunChooser) -> f32 {
    // As what cuts a row's words measures them, to the whole pixel above:
    // measured finer, the widest row's own words were a hair too wide for
    // the menu made to fit them, and lost their last letters.
    let width = |words: &str, size: f32, font| super::steady::width_of(words, size, font);
    let widest = chooser
        .rows
        .iter()
        .enumerate()
        .map(|(i, r)| {
            let given = match r.detail.is_empty() {
                true => 0.0,
                false => width(&r.detail, ts::SMALL, crate::fonts::CODE) + 10.0,
            };
            width(&r.label, ts::BASE, crate::fonts::UI)
                + given
                + run_chooser_row_chrome(run_chooser_row_keys(app, chooser, i).as_deref())
                + 2.0 * MENU_PAD
        })
        .fold(0.0, f32::max);
    RUN_CHOOSER_DESIGN_W
        .max(widest)
        .min(RUN_CHOOSER_MAX_W)
        .ceil()
}

/// The menu of what there is to run, opened by Run — or Debug — where
/// there is more than one thing: each row what it runs and what the reader
/// gives it — first the test the caret is in, with the keys that run a
/// test, then the one the shortcut runs, with its keys; at each row's end
/// its settings, and beside the heading a + adding a configuration. A row
/// Debug cannot debug stays in its menu, off. Opens to the left
/// of its button, as the strip's other menus do.
pub(crate) fn run_chooser<'a>(
    app: &'a App,
    chooser: &'a crate::app::runchoice::RunChooser,
) -> Element<'a, Message> {
    let debug = chooser.debug;
    let w = run_chooser_w(app, chooser);
    let can_add = app.new_config_row(&chooser.rows).is_some();
    let heading = container(
        row![
            ts::set_in(
                text(if debug { tr!("Debug") } else { tr!("Run") })
                    .font(crate::fonts::UI_MEDIUM)
                    .color(theme::dim()),
                ts::INTER.normal(ts::SMALL),
                ts::INTER,
                ts::SMALL,
            ),
            space().width(Fill),
            menu_control(
                Glyph::Plus,
                tr!("New Configuration"),
                Message::Debug(DebugMsg::ConfigNew),
                can_add,
            ),
        ]
        .align_y(iced::Center),
    )
    .height(Length::Fixed(RUN_CHOOSER_HEAD_H))
    .align_y(iced::Center)
    .padding(RUN_CHOOSER_ROW_PAD);
    let mut items: Vec<Element<'a, Message>> = Vec::new();
    let mut separators = 0;
    for (i, r) in chooser.rows.iter().enumerate() {
        if i > 0 && chooser.rows[i - 1].group != r.group {
            items.push(menu_separator());
            separators += 1;
        }
        let able = !debug || r.debugs;
        // Its name whole where there is room for it, then what it is
        // given in what is left: each cut short at its end past that.
        let row_keys = run_chooser_row_keys(app, chooser, i);
        let room = w - 2.0 * MENU_PAD - run_chooser_row_chrome(row_keys.as_deref());
        let label = super::steady::elide_end(&r.label, ts::BASE, crate::fonts::UI, room);
        let left = room - super::sheet::text_width(&label, ts::BASE, crate::fonts::UI) - 10.0;
        // A command line's words, in the code's face.
        let given = (!r.detail.is_empty() && left > 24.0)
            .then(|| super::steady::elide_end(&r.detail, ts::SMALL, crate::fonts::CODE, left));
        let keys = row_keys.map(|keys| text(keys).size(ts::SMALL).color(theme::dim()));
        let settings = menu_control(
            Glyph::Settings,
            run_settings_name(&r.target),
            Message::Debug(DebugMsg::Configure {
                target: r.target.clone(),
                config: r.config,
            }),
            true,
        );
        let said = match &given {
            Some(given) => format!("{} {given}", r.label),
            None => r.label.clone(),
        };
        let line = Row::new()
            .push(ts::set_in(
                text(label).wrapping(Wrapping::None),
                MENU_ROW_H,
                ts::INTER,
                ts::BASE,
            ))
            .push(given.map(|given| {
                text(given)
                    .size(ts::SMALL)
                    .font(crate::fonts::CODE)
                    .color(theme::dim())
                    .wrapping(Wrapping::None)
            }))
            .push(space().width(Fill))
            .push(keys)
            .push(settings)
            .spacing(10)
            .height(Fill)
            .align_y(iced::Center);
        let pick = button(line)
            .style(theme::menu_row)
            .width(Fill)
            .height(Length::Fixed(MENU_ROW_H))
            .padding(RUN_CHOOSER_ROW_PAD)
            .on_press_maybe(able.then(|| {
                super::heard::said(
                    &said,
                    Message::Debug(DebugMsg::RunChoice {
                        target: r.target.clone(),
                        config: r.config,
                        no_debug: !debug,
                    }),
                )
            }));
        items.push(pick.into());
    }
    // Level with the button it opened from — the bug, where the four ways
    // to run are folded into it — or raised to end above the window's
    // foot; in a window shorter than its rows, they scroll.
    let tool = match (runs_on_strip(app), debug) {
        (false, _) => StripTool::RunMenu,
        (true, false) => StripTool::Run,
        (true, true) => StripTool::Debug,
    };
    let rows_h = chooser.rows.len() as f32 * (MENU_ROW_H + MENU_ROW_SPACING)
        + separators as f32 * (MENU_SEP_H + MENU_ROW_SPACING);
    let h = 2.0 * MENU_PAD + RUN_CHOOSER_HEAD_H + rows_h;
    let at_button = strip_tool_center(app, tool).y - ICON_BTN / 2.0;
    let top = at_button
        .min(app.window_height - MENU_EDGE - h)
        .max(TOOLBAR_H + MENU_EDGE);
    let room = (app.window_height - MENU_EDGE - top).max(RUN_CHOOSER_HEAD_H + MENU_ROW_H);
    let rows = Column::with_children(items).spacing(MENU_ROW_SPACING);
    let rows: Element<'a, Message> = if h > room {
        scrollable(rows.padding(iced::padding::right(APP_MENU_LANE)))
            .direction(thin_scroll())
            .style(theme::cue_scrollbar)
            .height(Length::Fixed(room - 2.0 * MENU_PAD - RUN_CHOOSER_HEAD_H))
            .into()
    } else {
        rows.into()
    };
    let panel = container(iced::widget::column![heading, rows])
        .width(w)
        .padding(MENU_PAD)
        .style(theme::modal_panel);
    modal(
        panel,
        Placement::TopRight {
            top,
            right: TOOLS_MENU_RIGHT,
        },
        Backdrop::Clear(Message::Debug(DebugMsg::ChooserClose)),
    )
}

/// What Explain All does, wherever it is offered: asks first what it costs
/// (the setup sheet), or for a key, on the page of Settings that takes it.
pub(crate) fn explain_all_message(app: &App) -> Message {
    if app.llm_available {
        Message::Project(ProjectMsg::SetupShow(crate::app::setup::SetupMode::Explain))
    } else {
        Message::Settings(SettingsMsg::NeedKey)
    }
}

/// What a row of the ⋯ menu shows and does — in the menu, or on the strip
/// where there is room for it ([`strip_slots`]): its icon, its name, and
/// its message (`None` while it can do nothing, as without a project).
pub(crate) fn tools_row(app: &App, row: ToolsRow) -> (Glyph, String, Option<Message>) {
    let has_project = app.proj.project.is_some();
    match row {
        // With no folder open, nothing to explain: drawn so, as the
        // strip's other tools and the ☰ menu's row are — it stood lit,
        // and pressed, did nothing. Nor while a pass runs: the row is
        // Explain All still, with nothing to press, and on the strip its
        // icon in a turning ring. The pass is stopped where its count is,
        // on the status bar — the one stop it has. The row was its stop
        // too: a × that read as closing something, then a square that
        // said nothing of what ran.
        ToolsRow::ExplainAll => (
            Glyph::TextLines,
            tr!("Explain All").into(),
            (has_project && !app.proj.explain.running).then(|| explain_all_message(app)),
        ),
        // Not Settings' gear: on the strip it stood over Settings itself.
        ToolsRow::SetUp => (
            Glyph::CheckCircle,
            tr!("Set Up Project").into(),
            has_project.then_some(Message::Project(ProjectMsg::SetupShow(
                crate::app::setup::SetupMode::Manage,
            ))),
        ),
        // The tour brings its own project: there with one open or none.
        ToolsRow::Tutorial => (
            Glyph::Help,
            tr!("Tutorial").into(),
            Some(Message::Tutorial(TutorialMsg::Start)),
        ),
    }
}

// ------------------------------------------------------- the View menu

/// A row of the reader's View menu: a reading aid, on or off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ViewRow {
    /// The note on the function the caret is in, block by block.
    Blocks,
    InlayHints,
    InlineBlame,
    IndentGuides,
    /// Code info as the pointer rests on a word, not only when asked.
    PeekOnRest,
    Minimap,
}

/// The View menu's rows, top to bottom: the aids drawn in the code and
/// beside it. Not the margin itself, which is shown and hidden by its own
/// toggle at the header's end ([`super::sheet::margin_toggle`]): a row for
/// it here was a second switch for the one thing. Nor the summaries under
/// the Progress list's names ("Outline Summaries"): a switch left from
/// summaries once drawn in the code, which changed nothing on screen unless
/// that list was up — they are the list's own, as every list's second line
/// is.
pub(crate) const VIEW_MENU_ROWS: [ViewRow; 6] = [
    ViewRow::Blocks,
    ViewRow::InlayHints,
    ViewRow::InlineBlame,
    ViewRow::IndentGuides,
    ViewRow::PeekOnRest,
    ViewRow::Minimap,
];

impl ViewRow {
    /// What the row toggles.
    pub(crate) fn message(self) -> Message {
        match self {
            ViewRow::Blocks => Message::Explain(ExplainMsg::ToggleBlocks),
            ViewRow::InlayHints => Message::Lsp(LspMsg::ToggleInlayHints),
            ViewRow::InlineBlame => Message::Window(WindowMsg::ToggleInlineBlame),
            ViewRow::IndentGuides => Message::Window(WindowMsg::ToggleIndentGuides),
            ViewRow::PeekOnRest => Message::Window(WindowMsg::TogglePeekOnRest),
            ViewRow::Minimap => Message::Window(WindowMsg::ToggleMinimap),
        }
    }
}

/// Distance of the View menu from the window's top edge: under the file
/// tools it opens from.
pub(crate) fn view_menu_top(app: &App) -> f32 {
    body_top(app) + SHEET_HEADER_ROW_H + 2.0
}

/// Distance of the View menu from the window's left edge: under the View
/// button it opens from, kept inside the window.
pub(crate) fn view_menu_left(app: &App) -> f32 {
    let x = super::sheet::view_button_rect(app).map_or(0.0, |b| b.x);
    x.min(app.window_width - STRIP_W - view_menu_w(app) - 8.0)
        .max(8.0)
}

/// Width of the View menu, in the reader's language (its rows end in a
/// check).
pub(crate) fn view_menu_w(_app: &App) -> f32 {
    let rows: Vec<(&str, f32)> = [
        tr!("Explanation in Blocks"),
        tr!("Inlay Hints"),
        tr!("Inline Blame"),
        tr!("Indent Guides"),
        tr!("Info When the Pointer Rests"),
        tr!("Minimap"),
    ]
    .into_iter()
    .map(|l| (l, 14.0))
    .collect();
    menu_w(220.0, &rows, &[])
}

/// Height of the View menu's panel.
pub(crate) fn view_menu_height() -> f32 {
    let rows = VIEW_MENU_ROWS.len() as f32;
    2.0 * MENU_PAD + rows * MENU_ROW_H + (rows - 1.0) * MENU_ROW_SPACING
}

/// The reader's View menu: the reading aids, each checked while it shows.
pub(crate) fn view_menu(app: &App) -> Element<'_, Message> {
    let check = |on: bool| -> Element<'_, Message> {
        if on {
            glyph::icon(Glyph::Check, theme::accent(), 14.0)
        } else {
            slot()
        }
    };
    let items: Vec<Element<'_, Message>> = VIEW_MENU_ROWS
        .iter()
        .map(|&r| {
            // Its mark, its name, whether it is on. No row says, where the
            // pointer rests, why it can do nothing now or why its tick
            // shows nothing in this file: a hint over a menu's row was the
            // app explaining itself.
            let (glyph, label, on): (Glyph, &str, bool) = match r {
                ViewRow::Blocks => (
                    // What a press spends is marked as everywhere: blocks
                    // not written are one AI call, and the row read as a
                    // free switch among free switches.
                    if app.blocks_cost() {
                        Glyph::Sparkle
                    } else {
                        Glyph::List
                    },
                    tr!("Explanation in Blocks"),
                    app.blocks_shown(),
                ),
                ViewRow::InlayHints => (Glyph::Lightbulb, tr!("Inlay Hints"), app.show_inlay_hints),
                // Each row its own mark: Indent guides wore Explain All's
                // lines and spark, the pointer's info an ⓘ, and the blame
                // Time Travel's clock.
                ViewRow::InlineBlame => (Glyph::Blame, tr!("Inline Blame"), app.show_inline_blame),
                ViewRow::IndentGuides => (
                    Glyph::IndentGuides,
                    tr!("Indent Guides"),
                    app.show_indent_guides,
                ),
                ViewRow::PeekOnRest => (
                    Glyph::Pointer,
                    tr!("Info When the Pointer Rests"),
                    app.peek_on_rest,
                ),
                ViewRow::Minimap => (Glyph::Minimap, tr!("Minimap"), app.show_minimap),
            };
            // Blocks are a function's, read in the margin: with the caret
            // in none, or no place for the margin, the row is there, inert.
            let enabled = r != ViewRow::Blocks || app.blocks_able();
            // Being written: its mark turns, and a second press waits.
            let busy = r == ViewRow::Blocks && app.blocks_busy();
            let item = if busy {
                menu_row(
                    super::meter::spinning(Glyph::Sparkle, theme::accent(), 15.0),
                    label.into(),
                    check(on),
                    None,
                    MENU_ROW_H,
                )
            } else {
                menu_item(
                    Some(glyph),
                    label.into(),
                    check(on),
                    enabled.then(|| r.message()),
                )
            };
            // What a press of it would spend, to its left, over the code:
            // the menu stands by the strip, and on its right a tip was
            // pushed back over the rows under it.
            match (r == ViewRow::Blocks && !busy && app.blocks_cost())
                .then(|| tr!("Explain It Block by Block with AI (One AI Call)"))
            {
                Some(cost) => tip_at(item, cost, None, tooltip::Position::Left),
                None => item,
            }
        })
        .collect();
    let panel = container(Column::with_children(items).spacing(MENU_ROW_SPACING))
        .width(view_menu_w(app))
        .padding(MENU_PAD)
        .style(theme::modal_panel);
    modal(
        panel,
        Placement::TopLeft {
            top: view_menu_top(app),
            left: view_menu_left(app),
        },
        Backdrop::Clear(Message::Window(WindowMsg::ToggleViewMenu)),
    )
}

// ------------------------------------------------ the app menu (☰)

/// Width of the app menu, in the reader's language: its rows and their
/// shortcuts.
fn app_menu_w(app: &App) -> f32 {
    let chord = |c: &str| super::sheet::text_width(c, ts::SMALL, crate::fonts::UI);
    let mut rows: Vec<(String, f32)> = app_menu_head(app)
        .into_iter()
        .map(|(_, label, keys, _)| (label.to_string(), keys.as_deref().map_or(0.0, chord)))
        .collect();
    // A recent folder's row: its name, its place beside it.
    for (name, place, _) in app_menu_recent(app) {
        rows.push((name, chord(&place).min(RECENT_PLACE_MAX_W)));
    }
    if app.proj.project.is_some() {
        rows.push((tr!("Close Folder").to_string(), 0.0));
    }
    for action in Action::ALL {
        let title = crate::i18n::lookup(action.menu().title).to_string();
        rows.push((title, chord(&app.keymap.chord(action).caps())));
    }
    rows.push((tr!("Close Window").to_string(), 0.0));
    let rows: Vec<(&str, f32)> = rows.iter().map(|(l, w)| (l.as_str(), *w)).collect();
    // Its headings too: the recent folders' and each section's.
    let headings: Vec<&str> = (!app_menu_recent(app).is_empty())
        .then_some(tr!("Open Recent"))
        .into_iter()
        .chain(MenuSection::ALL.iter().map(|s| s.title()))
        .collect();
    // And its scroller's lane, at the right of its rows (`APP_MENU_LANE`).
    menu_w(280.0, &rows, &headings) + APP_MENU_LANE
}

/// The most a recent folder's place takes beside its name in the app menu;
/// a longer one is cut from its middle.
const RECENT_PLACE_MAX_W: f32 = 200.0;

/// The folders opened here before, offered in the app menu under Open
/// Folder… — those not open now, newest first: each its name, its place
/// and the way to it. The welcome screen alone offered them, and once a
/// folder was open there was no way back to them but the folder dialog.
pub(crate) fn app_menu_recent(app: &App) -> Vec<(String, String, Message)> {
    if app.connection.is_remote() {
        return Vec::new();
    }
    let open = app.proj.project.as_ref().map(|p| p.root.as_path());
    app.recent_folders
        .iter()
        .filter(|folder| Some(folder.as_path()) != open)
        .map(|folder| {
            let (name, place) = crate::app::recent::said(folder);
            (
                name,
                place,
                Message::Project(ProjectMsg::FolderPicked(Some(folder.clone()))),
            )
        })
        .collect()
}

/// The lane the app menu's scroller runs in, right of its rows: over them,
/// it touched "Ctrl+," and "Ctrl+Shift+F" at their ends.
const APP_MENU_LANE: f32 = super::chrome::BAR_GUTTER;

/// The rows of the app menu that are not keymap actions, top first.
pub(crate) fn app_menu_head(app: &App) -> Vec<(Glyph, &'static str, Option<String>, Message)> {
    let _ = app;
    vec![
        // Another window, first as in the menu bar's File menu: this menu
        // had no row for it, and nothing off macOS opened a second window.
        (
            Glyph::NewWindow,
            tr!("New Window"),
            Some(crate::keymap::local_keys("⌘N")),
            Message::Window(WindowMsg::NewWindow),
        ),
        (
            Glyph::FolderOpen,
            tr!("Open Folder…"),
            None,
            Message::Project(ProjectMsg::OpenFolderPressed),
        ),
        (
            Glyph::Remote,
            tr!("Open Remote…"),
            None,
            Message::Connect(ConnectMsg::Open),
        ),
        (
            Glyph::Settings,
            tr!("Settings…"),
            Some(crate::keymap::local_keys("⌘,")),
            Message::Settings(SettingsMsg::Open),
        ),
    ]
}

/// Whether `message` is a pick from the app menu, which closes it.
pub(crate) fn closes_app_menu(message: &Message) -> bool {
    matches!(
        message,
        Message::Editor(EditorMsg::RunAction(_))
            | Message::Project(
                ProjectMsg::OpenFolderPressed
                    | ProjectMsg::FolderPicked(_)
                    | ProjectMsg::CloseFolder
            )
            | Message::Connect(ConnectMsg::Open)
            | Message::Settings(SettingsMsg::Open)
            | Message::Window(WindowMsg::Close | WindowMsg::NewWindow)
    )
}

/// Whether the ☰ menu's row for `action` can do anything now: what reads
/// the project waits for one, and what works on the file in view for a
/// file — drawn so, as the strip's tools are. With no folder open, "Start
/// Debugging" looked ready and, pressed, did nothing.
pub(crate) fn menu_action_able(app: &App, action: Action) -> bool {
    let project = app.proj.project.is_some();
    let file = app.active_viewer().is_some();
    match action {
        Action::FakeRun | Action::FakeDebug => app.has_fake_target(),
        Action::SelectAll => super::code_on_screen(app) || super::table_on_screen(app),
        Action::FindInFile => file || app.page_search_on_screen(),
        Action::CopySelection
        | Action::AddNote
        | Action::GotoLine
        | Action::TraceValue
        | Action::ToggleDiff
        | Action::TimeTravel
        | Action::RunTest
        | Action::DebugTest => file,
        Action::OpenSymbol
        | Action::ProjectSearch
        | Action::Run
        | Action::StartDebug
        | Action::CallGraph
        | Action::ImportGraph
        | Action::TypeGraph
        | Action::ProjectMaps
        | Action::Walkthrough
        | Action::Overview
        | Action::Architecture
        | Action::Roadmap
        | Action::Stats
        | Action::WeakSpots
        | Action::Glossary
        | Action::SetUpProject => project,
        // And not while a pass of it runs (`tools_row`).
        Action::ExplainAll => project && !app.proj.explain.running,
        // As the top bar's arrows: somewhere to go back or on to.
        Action::GoBack => app.can_go_back(),
        Action::GoForward => app.can_go_forward(),
        Action::Terminal => app.terminal_why_not().is_none(),
        _ => true,
    }
}

/// The mark a keymap action that spends an AI call leads its menu row
/// with: its own glyph, as the strip and the ⋯ menu draw it, else the
/// spark.
fn ai_mark(action: Action) -> Glyph {
    match action {
        Action::ExplainAll => Glyph::TextLines,
        Action::FakeRun => Glyph::FakeRun,
        Action::FakeDebug => Glyph::FakeDebug,
        _ => Glyph::Sparkle,
    }
}

/// The app menu of Windows and Linux, from the top bar's ☰: what macOS keeps
/// in its menu bar — opening a folder or a host, Settings, and every keymap
/// action under the title the menu bar gives it (Edit, View, Tools, Go),
/// each with its shortcut.
pub(crate) fn app_menu(app: &App) -> Element<'_, Message> {
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    for (glyph, label, chord, msg) in app_menu_head(app) {
        let trailing: Element<'_, Message> = match chord {
            Some(c) => text(c).size(ts::SMALL).color(theme::dim()).into(),
            None => slot(),
        };
        items.push(menu_item(Some(glyph), label.into(), trailing, Some(msg)));
    }
    // The folders opened before, under Open Folder…, each where it is.
    let recent = app_menu_recent(app);
    if !recent.is_empty() {
        items.push(menu_separator());
        items.push(menu_heading(tr!("Open Recent")));
        for (name, place, msg) in recent {
            let shown = super::steady::cut_middle(&place, RECENT_PLACE_MAX_W, ts::SMALL);
            items.push(tip_wrapped(
                menu_item(
                    Some(Glyph::Folder),
                    name,
                    text(shown).size(ts::SMALL).color(theme::dim()).into(),
                    Some(msg),
                ),
                place,
                tooltip::Position::Right,
            ));
        }
    }
    for section in MenuSection::ALL {
        items.push(menu_separator());
        items.push(menu_heading(section.title()));
        for action in Action::ALL {
            let placed = action.menu();
            if placed.section != section {
                continue;
            }
            let msg = Message::Editor(EditorMsg::RunAction(action));
            // What spends AI calls leads with its own mark, in the accent,
            // as in every menu: Explain All and the fake runs looked like
            // the free rows around them.
            let mark = crate::app::palette::spends_ai(&msg).then(|| ai_mark(action));
            items.push(menu_item(
                mark,
                crate::i18n::lookup(placed.title).to_string(),
                menu_chord(app, action),
                menu_action_able(app, action).then_some(msg),
            ));
        }
    }
    items.push(menu_separator());
    // The folder open closed, back to the welcome screen — beside closing
    // the window, as the two are told apart.
    if app.proj.project.is_some() {
        items.push(menu_item(
            Some(Glyph::Folder),
            tr!("Close Folder").into(),
            slot(),
            Some(Message::Project(ProjectMsg::CloseFolder)),
        ));
    }
    items.push(menu_item(
        Some(Glyph::Close),
        tr!("Close Window").into(),
        text(crate::keymap::local_keys("⌘W"))
            .size(ts::SMALL)
            .color(theme::dim())
            .into(),
        Some(Message::Window(WindowMsg::Close)),
    ));
    let max_h = (app.window_height - TOOLBAR_H - 24.0).max(160.0);
    // Its scroller shows at rest: in a short window, the rows that run
    // past its bottom had nothing to say they were there.
    let panel = container(
        scrollable(
            Column::with_children(items)
                .spacing(MENU_ROW_SPACING)
                .padding(Padding {
                    right: APP_MENU_LANE,
                    ..Padding::ZERO
                }),
        )
        .direction(thin_scroll())
        .style(theme::cue_scrollbar),
    )
    .width(app_menu_w(app))
    .max_height(max_h)
    .padding(MENU_PAD)
    .style(theme::modal_panel);
    modal(
        panel,
        Placement::TopLeft {
            top: TOOLBAR_H - 4.0,
            left: BAR_PAD_L - 2.0,
        },
        Backdrop::Clear(Message::Window(WindowMsg::ToggleAppMenu)),
    )
}

/// The status-bar `#[cfg]` target dropdown: which platform's cfg branches read
/// as live. A hand-rolled popup (not a `pick_list`, which pads to its widest
/// option and leaves a gap before the chevron) anchored to the bottom-right so
/// it hugs its trigger button.
pub(crate) fn target_menu(app: &App) -> Element<'_, Message> {
    let current = app.proj.reading_target.clone();
    let targets = crate::inactive::Target::presets();
    // What choosing does, over the choices: a list of platforms alone said
    // nothing of what would change. A heading as every menu's group has.
    let heading = tr!("Read the Code as Built For");
    let mut items: Vec<Element<'_, Message>> = vec![menu_heading(heading)];
    // Its rows as every menu's are: each led by its system's mark, the one
    // the picker wears for it, and the one read for checked at the end, as
    // the View menu checks what shows.
    let labels: Vec<String> = targets.iter().map(super::statusbar::target_label).collect();
    for (t, label) in targets.into_iter().zip(labels.iter().cloned()) {
        let mark: Element<'_, Message> = if t == current {
            glyph::icon(Glyph::Check, theme::accent(), 14.0)
        } else {
            slot()
        };
        items.push(menu_item(
            Some(super::statusbar::target_glyph(&t)),
            label,
            mark,
            Some(Message::Reading(ReadingMsg::TargetSelected(t))),
        ));
    }
    let rows: Vec<(&str, f32)> = labels.iter().map(|l| (l.as_str(), 14.0)).collect();
    let panel = container(Column::with_children(items).spacing(MENU_ROW_SPACING))
        .width(menu_w(TARGET_MENU_W, &rows, &[heading]))
        .padding(MENU_PAD)
        .style(theme::modal_panel);
    modal(
        panel,
        Placement::BottomRight {
            bottom: STATUSBAR_H + 3.0,
            right: super::statusbar::TARGET_PICKER_RIGHT,
        },
        Backdrop::Clear(Message::Window(WindowMsg::ToggleTargetMenu)),
    )
}

#[cfg(test)]
mod tests {

    /// A shortcut is drawn a cap per key, however it is spelled.
    #[test]
    fn a_shortcut_is_split_into_its_keys() {
        use super::split_caps;
        assert_eq!(split_caps("Ctrl+Shift+A"), ["Ctrl", "Shift", "A"]);
        assert_eq!(split_caps("Ctrl++"), ["Ctrl", "+"]);
        assert_eq!(split_caps("Alt+←"), ["Alt", "←"]);
        assert_eq!(split_caps("⌘⇧A"), ["⌘", "⇧", "A"]);
        assert_eq!(split_caps("⌥⌘F12"), ["⌥", "⌘", "F12"]);
        assert_eq!(split_caps("⌘+"), ["⌘", "+"]);
        assert_eq!(split_caps("⌘⇧+"), ["⌘", "⇧", "+"]);
        assert_eq!(split_caps("F5"), ["F5"]);
        assert_eq!(split_caps("g d"), ["g d"]);
        assert_eq!(split_caps("?"), ["?"]);
    }
    use super::*;

    #[test]
    fn every_tools_row_is_listed_once_and_knows_its_index() {
        for (i, row) in TOOLS_MENU_ROWS.iter().enumerate() {
            assert_eq!(row.index(), i, "{row:?}");
        }
        let mut seen = TOOLS_MENU_ROWS.to_vec();
        seen.dedup();
        assert_eq!(seen.len(), TOOLS_MENU_ROWS.len());
    }

    /// Where the strip is tall enough, the ⋯ menu's rows are laid on it, in
    /// their groups, after the strip's own tools — and the ⋯ is not there;
    /// shorter, the ⋯ is, and they are in its menu. The tutorial's hole for
    /// a row is its button on the strip, then.
    #[test]
    fn the_menus_tools_are_on_the_strip_where_it_has_room() {
        let mut app = crate::app::tests::blank_app();
        app.window_width = 1280.0;
        app.window_height = 900.0;
        assert!(tools_on_strip(&app));
        let slots = strip_slots(&app);
        assert!(!slots.contains(&StripSlot::Tool(StripTool::More)));
        for row in TOOLS_MENU_ROWS {
            assert!(slots.contains(&StripSlot::Row(row)), "{row:?}");
        }
        let center = |slot| strip_slot_center(&app, slot).unwrap().y;
        let fake_debug = center(StripSlot::Tool(StripTool::FakeDebug));
        let first = center(StripSlot::Row(ToolsRow::ExplainAll));
        let last = center(StripSlot::Row(ToolsRow::Tutorial));
        assert!(first > fake_debug);
        let settings = center(StripSlot::Tool(StripTool::Settings));
        assert!(last + ICON_BTN / 2.0 + STRIP_FOOT_GAP <= settings - ICON_BTN / 2.0);
        let hole = tools_menu_rows_rect(&app, ToolsRow::SetUp.index(), 1);
        let set_up = strip_slot_center(&app, StripSlot::Row(ToolsRow::SetUp)).unwrap();
        assert!(hole.contains(set_up), "{hole:?} {set_up:?}");

        app.window_height = 684.0;
        assert!(!tools_on_strip(&app));
        assert!(
            runs_on_strip(&app),
            "the four ways to run keep their buttons"
        );
        assert!(strip_slots(&app).contains(&StripSlot::Tool(StripTool::More)));
        assert!(strip_slot_center(&app, StripSlot::Row(ToolsRow::SetUp)).is_none());
    }

    /// The four ways to run are buttons of their own, each beside its twin
    /// — Run, Fake Run, Debug, Fake Debug — each named and keyed as the
    /// menu bar has it, and sending what its key does. In the shortest
    /// window they fold into the bug's menu, and the strip still ends
    /// clear of Settings at its foot.
    #[test]
    fn the_four_ways_to_run_are_buttons_and_fold_into_the_bug_when_short() {
        let mut app = crate::app::tests::blank_app();
        app.window_width = 1280.0;
        app.window_height = 860.0;
        let slots = strip_slots(&app);
        let at = |t| {
            slots
                .iter()
                .position(|s| *s == StripSlot::Tool(t))
                .unwrap_or_else(|| panic!("{t:?} is not on the strip"))
        };
        assert_eq!(
            [
                at(StripTool::Run),
                at(StripTool::FakeRun),
                at(StripTool::Debug),
                at(StripTool::FakeDebug)
            ],
            [
                at(StripTool::Run),
                at(StripTool::Run) + 1,
                at(StripTool::Run) + 2,
                at(StripTool::Run) + 3
            ]
        );
        assert!(!slots.contains(&StripSlot::Tool(StripTool::RunMenu)));
        for (tool, action) in [
            (StripTool::Run, Action::Run),
            (StripTool::FakeRun, Action::FakeRun),
            (StripTool::Debug, Action::StartDebug),
            (StripTool::FakeDebug, Action::FakeDebug),
        ] {
            let (_, label, keys, _) = strip_tool(&app, tool);
            assert_eq!(label, crate::i18n::lookup(action.menu().title), "{tool:?}");
            assert_eq!(keys, Some(app.keymap.chord(action).caps()), "{tool:?}");
        }
        // Run and Debug ask which, where there is more than one thing to
        // run ([`crate::app::App::on_run_choose`]).
        assert!(matches!(
            strip_tool(&app, StripTool::Run).3,
            Message::Debug(DebugMsg::Choose { debug: false })
        ));
        assert!(matches!(
            strip_tool(&app, StripTool::Debug).3,
            Message::Debug(DebugMsg::Choose { debug: true })
        ));
        assert!(matches!(
            strip_tool(&app, StripTool::FakeRun).3,
            Message::Fake(crate::FakeMsg::AtCaret { debug: false })
        ));
        assert!(matches!(
            strip_tool(&app, StripTool::FakeDebug).3,
            Message::Fake(crate::FakeMsg::AtCaret { debug: true })
        ));

        // The window at its least: the four in the bug's menu, and the
        // strip's last tool clear of its foot.
        app.window_height = crate::window_settings()
            .min_size
            .expect("a minimum window size")
            .height;
        assert!(!runs_on_strip(&app));
        let slots = strip_slots(&app);
        assert!(slots.contains(&StripSlot::Tool(StripTool::RunMenu)));
        for t in RUN_TOOLS {
            assert!(!slots.contains(&StripSlot::Tool(t)), "{t:?}");
        }
        let more = strip_slot_center(&app, StripSlot::Tool(StripTool::More)).unwrap();
        let ask = strip_slot_center(&app, StripSlot::Tool(StripTool::Ask)).unwrap();
        assert!(more.y + ICON_BTN / 2.0 <= ask.y - ICON_BTN / 2.0);
        let settings = strip_slot_center(&app, StripSlot::Tool(StripTool::Settings)).unwrap();
        assert!(more.y + ICON_BTN / 2.0 + STRIP_FOOT_GAP <= settings.y - ICON_BTN / 2.0);
    }

    /// The strip's slots go down one pitch apart, a rule's slot more after
    /// each group, and follow the window's right edge.
    #[test]
    fn the_strip_slots_follow_the_groups_and_the_right_edge() {
        let mut app = crate::app::tests::blank_app();
        app.window_width = 1280.0;
        // Short enough for the ⋯ to be on the strip.
        app.window_height = 684.0;
        let y = |app: &App, t| strip_tool_center(app, t).y;
        let pitch = ICON_BTN + STRIP_SPACING;
        let rule = STRIP_RULE_H + STRIP_SPACING;
        assert_eq!(
            y(&app, StripTool::Architecture) - y(&app, StripTool::Overview),
            pitch
        );
        assert_eq!(
            y(&app, StripTool::Roadmap) - y(&app, StripTool::Architecture),
            pitch
        );
        assert_eq!(
            y(&app, StripTool::Stats) - y(&app, StripTool::Roadmap),
            pitch
        );
        assert_eq!(
            y(&app, StripTool::WeakSpots) - y(&app, StripTool::Stats),
            pitch
        );
        assert_eq!(
            y(&app, StripTool::Glossary) - y(&app, StripTool::WeakSpots),
            pitch
        );
        assert_eq!(
            y(&app, StripTool::CallGraph) - y(&app, StripTool::Glossary),
            pitch + rule
        );
        assert_eq!(
            y(&app, StripTool::TypeMap) - y(&app, StripTool::ImportGraph),
            pitch
        );
        assert_eq!(
            y(&app, StripTool::Run) - y(&app, StripTool::ProjectMaps),
            pitch + rule
        );
        assert_eq!(y(&app, StripTool::FakeRun) - y(&app, StripTool::Run), pitch);
        assert_eq!(
            y(&app, StripTool::Debug) - y(&app, StripTool::FakeRun),
            pitch
        );
        assert_eq!(
            y(&app, StripTool::FakeDebug) - y(&app, StripTool::Debug),
            pitch
        );
        assert_eq!(
            y(&app, StripTool::More) - y(&app, StripTool::FakeDebug),
            pitch + rule
        );
        let x = strip_tool_center(&app, StripTool::Overview).x;
        app.window_width += 100.0;
        assert_eq!(strip_tool_center(&app, StripTool::Overview).x - x, 100.0);
        // Settings stands at the foot, moving with the bottom edge.
        let settings = y(&app, StripTool::Settings);
        app.window_height += 50.0;
        assert_eq!(y(&app, StripTool::Settings) - settings, 50.0);
    }

    /// The chat field is centred in the room the clusters leave, never
    /// wider than its widest.
    #[test]
    fn the_chat_field_is_centred_in_its_room() {
        let mut app = crate::app::tests::blank_app();
        app.window_width = 1400.0;
        app.show_left_sidebar = true;
        let r = search_field_rect(&app);
        assert_eq!(r.width, FIELD_MAX_W);
        let room_left = left_cluster_w(&app) + NAV_W;
        let room_right = app.window_width - right_cluster_w();
        assert!(
            ((r.x - room_left) - (room_right - (r.x + r.width))).abs() < 0.5,
            "{r:?}"
        );
        app.window_width = 600.0;
        assert!(search_field_rect(&app).width < FIELD_MAX_W);
    }
}
