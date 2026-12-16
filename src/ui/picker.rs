//! A drop-down the keyboard can work as well as the pointer ([`picker()`]):
//! a well showing the value chosen, which opens a list under it. Pressed
//! by its jump code it opens, the arrows walk its rows, Enter or Space
//! picks one and Esc puts it away (`App::picker_key`). iced's own drop-down
//! opened for the pointer alone: pressed from the keyboard it moved on to
//! the next value — Display language switched the whole window to French,
//! then Chinese.
//!
//! What is open is the App's ([`crate::app::pickers::Picker`]), read here
//! as the window is built ([`set_open`]).

use std::cell::Cell;
use std::hash::{Hash, Hasher};

use super::*;
use crate::app::pickers::{Picker, PickerMsg};

thread_local! {
    /// The drop-down open as the window is built, by its key, and the row
    /// the keys rest on.
    static OPEN: Cell<Option<(u64, usize)>> = const { Cell::new(None) };
    /// How many times the window has been built.
    static BUILT: Cell<u64> = const { Cell::new(0) };
    /// The open drop-down's key, once its list was drawn in the window
    /// built last.
    static DRAWN: Cell<Option<u64>> = const { Cell::new(None) };
}

/// Say which drop-down is open as the window is built (`ui::view`).
pub(crate) fn set_open(open: Option<&Picker>) {
    OPEN.with(|o| o.set(open.map(|p| (p.key, p.at))));
    BUILT.with(|b| b.set(b.get() + 1));
    DRAWN.with(|d| d.set(None));
}

/// How many times the window has been built: what a drop-down opened now
/// is drawn after ([`drawn`]).
pub(crate) fn built() -> u64 {
    BUILT.with(Cell::get)
}

/// Whether the drop-down of `key`, opened when the window had been built
/// `built` times, is the one drawn open: not built since, or its list in
/// the window built last. One whose rows changed under it — a voice said
/// another of them, the language they are said in changed, its options
/// came anew — was not drawn, and stood open unseen, taking every key and
/// picking with Enter the row it had when it opened.
pub(crate) fn drawn(key: u64, built: u64) -> bool {
    BUILT.with(Cell::get) == built || DRAWN.with(Cell::get) == Some(key)
}

/// Whether a drop-down is open as the window is built: the arrows are its
/// rows', and Tab puts it away.
pub(crate) fn is_open() -> bool {
    OPEN.with(Cell::get).is_some()
}

/// The open list's scrollable, which the keys keep their row in view in.
pub(crate) fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("picker-list")
}

/// The most a list shows before it scrolls.
const LIST_MAX_H: f32 = 320.0;

/// A drop-down of `options`, `selected` shown in its well, sending
/// `on_select` of the one picked.
pub(crate) fn picker<'a, T, L, V>(
    options: L,
    selected: Option<V>,
    on_select: impl Fn(T) -> Message + 'a,
) -> Pick<'a>
where
    T: ToString + PartialEq + Clone + 'a,
    L: std::borrow::Borrow<[T]> + 'a,
    V: std::borrow::Borrow<T> + 'a,
{
    let choices = std::borrow::Borrow::<[T]>::borrow(&options);
    let at = selected
        .as_ref()
        .and_then(|v| choices.iter().position(|c| c == v.borrow()));
    let picks = choices
        .iter()
        .map(|c| (c.to_string(), on_select(c.clone())))
        .collect();
    Pick {
        picks,
        at,
        placeholder: None,
        label: None,
        size: ts::BASE,
        padding: Padding::from([6, 10]),
        width: Length::Shrink,
        height: None,
        bare: false,
        _life: std::marker::PhantomData,
    }
}

/// A language Clew's AI can write in, as its drop-down lists it: by its
/// own name.
#[derive(Debug, Clone, Copy, PartialEq)]
struct WriteLanguage {
    own: &'static str,
    english: &'static str,
}

impl std::fmt::Display for WriteLanguage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.own)
    }
}

/// The row that chooses what language the AI writes in: the overview's
/// regenerate menu's and Explain All's sheet's. `chosen` and what `pick` is
/// told are English names ([`crate::overview::LANGUAGES`]).
pub(crate) fn writing_language<'a>(
    chosen: &str,
    pick: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let languages: Vec<WriteLanguage> = crate::overview::LANGUAGES
        .iter()
        .map(|&(own, english)| WriteLanguage { own, english })
        .collect();
    let selected = languages.iter().find(|l| l.english == chosen).copied();
    iced::widget::row![
        iced::widget::text(tr!("Language"))
            .size(super::ts::BASE)
            .color(theme::fg())
            .width(iced::Fill),
        picker(languages, selected, move |l: WriteLanguage| {
            pick(l.english.to_string())
        })
        .label(tr!("Language"))
        .text_size(super::ts::BASE)
        .padding([4, 8]),
    ]
    .spacing(10)
    .align_y(iced::Center)
    .into()
}

/// The drop-down of `options` as it stands open: for one opened unasked,
/// as its choices come (the models a key can call, listed on a press).
/// The same rows and sends as [`picker()`] builds, so it is that one.
pub(crate) fn open_of<T>(
    options: &[T],
    selected: Option<&T>,
    on_select: impl Fn(T) -> Message,
) -> Picker
where
    T: ToString + PartialEq + Clone,
{
    let picks: Vec<(String, Message)> = options
        .iter()
        .map(|c| (c.to_string(), on_select(c.clone())))
        .collect();
    let at = selected.and_then(|v| options.iter().position(|c| c == v));
    Picker {
        key: key_of(&picks),
        picks,
        at: at.unwrap_or(0),
        chosen: at,
        owner: None,
        built: 0,
    }
}

/// The room a well has between its words and its mark.
const WELL_GAP: f32 = 8.0;

/// How wide a drop-down sized to itself stands ([`Pick::width`] left as it
/// is): its widest choice, its mark, the room between them and its
/// padding. What stands beside one in a line measured by hand asks here.
pub(crate) fn well_width<'a>(
    choices: impl IntoIterator<Item = &'a str>,
    size: f32,
    pad_x: f32,
) -> f32 {
    let widest = choices
        .into_iter()
        .map(|said| super::steady::width_of(said, size, crate::fonts::UI))
        .fold(0.0, f32::max);
    widest.ceil() + 1.0 + WELL_GAP + size + 2.0 * pad_x
}

/// A drop-down as [`picker()`] builds it.
pub(crate) struct Pick<'a> {
    /// Each row's text, and what picking it sends.
    picks: Vec<(String, Message)>,
    /// The row chosen now.
    at: Option<usize>,
    placeholder: Option<String>,
    /// What it is opened by voice by, ahead of the value it shows.
    label: Option<String>,
    size: f32,
    padding: Padding,
    width: Length,
    /// How tall its well stands, where it is set beside a field of that
    /// height: its words in the middle of it.
    height: Option<f32>,
    /// Its well the mark alone, beside a field its picks fill
    /// ([`Pick::bare`]).
    bare: bool,
    _life: std::marker::PhantomData<&'a ()>,
}

impl Pick<'_> {
    /// What its well says while nothing is chosen.
    pub(crate) fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// What it is opened by voice by ("Map").
    pub(crate) fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub(crate) fn text_size(mut self, size: f32) -> Self {
        self.size = size;
        self
    }

    pub(crate) fn padding(mut self, padding: impl Into<Padding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub(crate) fn width(mut self, width: impl Into<Length>) -> Self {
        self.width = width.into();
        self
    }

    /// As tall as the field it stands in a line with: its own height is
    /// its words' and its padding's, a point off a field's.
    pub(crate) fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// A well `side` wide showing its mark alone, at the end of a typed
    /// field a pick fills: the field says the value. Its list ends at the
    /// well's right edge, under the field, not past it.
    pub(crate) fn bare(mut self, side: f32) -> Self {
        self.bare = true;
        self.width = Length::Fixed(side);
        self.padding = Padding::ZERO;
        self
    }
}

/// Which drop-down `picks` is: the same list with the same sends is the
/// same control, built again.
fn key_of(picks: &[(String, Message)]) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for (said, send) in picks {
        said.hash(&mut hasher);
        format!("{send:?}").hash(&mut hasher);
    }
    hasher.finish()
}

impl<'a> From<Pick<'a>> for Element<'a, Message> {
    fn from(pick: Pick<'a>) -> Self {
        let Pick {
            picks,
            at,
            placeholder,
            label,
            size,
            padding,
            width,
            height,
            bare,
            ..
        } = pick;
        // A well of a set height has its words in the middle of it.
        let tall = |inner: iced::widget::Row<'a, Message>| match height {
            Some(_) => inner.height(Length::Fill),
            None => inner,
        };
        let stands = match height {
            Some(height) => Length::Fixed(height),
            None => Length::Shrink,
        };
        // Nothing to choose from: shown, dimmed, and not pressed — it had
        // a code and a word that opened nothing and said nothing.
        if picks.is_empty() {
            return container(tall(
                row![
                    text(placeholder.unwrap_or_default())
                        .size(size)
                        .color(theme::dim())
                        .wrapping(Wrapping::None)
                        // Its mark at the well's end, as a live one's is: it
                        // sat against the placeholder, mid-well.
                        .width(if matches!(width, Length::Shrink) {
                            Length::Shrink
                        } else {
                            Length::Fill
                        }),
                    glyph::icon(Glyph::ChevronDown, theme::dim(), size),
                ]
                .spacing(WELL_GAP)
                .align_y(iced::Center),
            ))
            .padding(padding)
            .width(width)
            .height(stands)
            .style(theme::pick_well_idle)
            .into();
        }
        // Each choice said by what the list shows for it.
        if super::heard::gathering() {
            for (said, send) in &picks {
                super::heard::said(said, send.clone());
            }
        }
        let key = key_of(&picks);
        let open = OPEN.with(Cell::get).filter(|(k, _)| *k == key);
        if open.is_some() {
            DRAWN.with(|d| d.set(Some(key)));
        }
        let shown = at.and_then(|i| picks.get(i)).map(|(said, _)| said.clone());
        // Sized to itself, it is as wide as its widest choice, as a native
        // drop-down is: as wide as the one chosen, it grew and shrank with
        // each pick, and moved what stood beside it (the graph's search
        // field, under the pointer, at each graph picked).
        let words = if matches!(width, Length::Shrink) {
            let widest = picks
                .iter()
                .map(|(said, _)| said.as_str())
                .chain(placeholder.as_deref())
                .map(|said| super::steady::width_of(said, size, crate::fonts::UI))
                .fold(0.0, f32::max);
            Length::Fixed(widest.ceil() + 1.0)
        } else {
            Length::Fill
        };
        let well = if bare {
            row![container(glyph::icon(Glyph::ChevronDown, theme::fg_muted(), size)).center(Fill)]
        } else {
            row![
                text(shown.clone().or(placeholder).unwrap_or_default())
                    .size(size)
                    .color(if shown.is_some() {
                        theme::fg()
                    } else {
                        theme::dim()
                    })
                    .wrapping(Wrapping::None)
                    .width(words),
                // As plain as its words, nearly: dim, it was a few faint pixels
                // on a dark theme, and the well read as a field.
                glyph::icon(Glyph::ChevronDown, theme::fg_muted(), size),
            ]
            .spacing(WELL_GAP)
            .align_y(iced::Center)
        };
        let well = tall(well);
        let press = if open.is_some() {
            Message::Picker(PickerMsg::Close)
        } else {
            Message::Picker(PickerMsg::Open(Picker {
                key,
                picks: picks.clone(),
                at: at.unwrap_or(0),
                chosen: at,
                owner: None,
                built: 0,
            }))
        };
        // Opened by voice by its name — its row's — or, with none, by the
        // value it shows.
        let spoken = label.clone().or_else(|| shown.clone()).unwrap_or_default();
        // iced's own button: the mark round it is this one's
        // — the window's buttons mark themselves, and it had two codes.
        let well = iced::widget::button(well)
            .padding(padding)
            .width(width)
            .height(stands)
            .style(theme::pick_well(open.is_some()))
            .on_press(super::heard::said(&spoken, press.clone()));
        let well = super::jump::mark(well, press);
        let list = open.map(|(_, row_at)| list(&picks, row_at, at, size, width));
        // A bare well's list ends at the well's right edge.
        let across = match (bare, width) {
            (true, Length::Fixed(side)) => side - list_width(&picks, size, width),
            _ => 0.0,
        };
        super::dropdown::dropdown(well, list, iced::Vector::new(across, 4.0))
            .dismiss(Message::Picker(PickerMsg::Close))
            .into()
    }
}

/// The open list: a row for each choice, the one the keys rest on lit, the
/// one chosen ticked.
fn list<'a>(
    picks: &[(String, Message)],
    row_at: usize,
    chosen: Option<usize>,
    size: f32,
    width: Length,
) -> Element<'a, Message> {
    let mut rows = Column::new().padding(LIST_PAD);
    for (i, (said, _)) in picks.iter().enumerate() {
        let tick: Element<'a, Message> = if chosen == Some(i) {
            glyph::icon(Glyph::Check, theme::accent(), size)
        } else {
            space().width(Length::Fixed(size)).into()
        };
        // Its rows are the keys' (`App::picker_key`) and the pointer's, with
        // a code each while jump mode's are up, as every row a pointer
        // presses has.
        let pick = Message::Picker(PickerMsg::Pick(i));
        let choice = iced::widget::button(
            row![
                container(tick).width(Length::Fixed(size + 6.0)),
                text(said.clone()).size(size).wrapping(Wrapping::None),
            ]
            .align_y(iced::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([5.0, ROW_PAD_X]))
        .style(theme::pick_row(i == row_at))
        .on_press(pick.clone());
        rows = rows.push(if super::jump::coding() {
            super::jump::mark(choice, pick)
        } else {
            choice.into()
        });
    }
    container(
        scrollable(rows)
            .id(list_id())
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar),
    )
    .width(Length::Fixed(list_width(picks, size, width)))
    .max_height(LIST_MAX_H)
    .style(theme::pick_list_panel)
    .into()
}

/// The room round a list's rows, inside its panel.
const LIST_PAD: f32 = 4.0;
/// A row's room beside its words, each side.
const ROW_PAD_X: f32 = 8.0;

/// How wide an open list is: as its widest row — its tick, its words and
/// the scrollbar's lane — and no narrower than the well that opened it.
/// Its rows fill it: with no width of its own it was as wide as the
/// window, and opened at the window's left edge, far from its well.
fn list_width(picks: &[(String, Message)], size: f32, well: Length) -> f32 {
    let words = picks
        .iter()
        .map(|(said, _)| super::steady::width_of(said, size, crate::fonts::UI))
        .fold(0.0, f32::max);
    let rows = 2.0 * LIST_PAD + 2.0 * ROW_PAD_X + (size + 6.0) + words.ceil() + SCROLLBAR_W + 4.0;
    match well {
        Length::Fixed(w) => rows.max(w),
        _ => rows,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same list is the same drop-down, built again; another list, or
    /// the same rows sending something else, is another.
    #[test]
    fn a_drop_down_is_known_by_its_rows_and_what_they_send() {
        let picks = |sends: &[&str]| -> Vec<(String, Message)> {
            sends
                .iter()
                .map(|s| {
                    (
                        s.to_string(),
                        Message::Ask(AskMsg::PickAgent(Some(s.to_string()))),
                    )
                })
                .collect()
        };
        assert_eq!(key_of(&picks(&["a", "b"])), key_of(&picks(&["a", "b"])));
        assert_ne!(key_of(&picks(&["a", "b"])), key_of(&picks(&["a", "c"])));
        // The same rows sending something else: another.
        let mut other = picks(&["a", "b"]);
        other[1].1 = Message::Ask(AskMsg::PickAgent(None));
        assert_ne!(key_of(&picks(&["a", "b"])), key_of(&other));
    }

    /// A drop-down with nothing to choose from has no code and no word: each
    /// opened nothing and said nothing.
    #[test]
    fn a_drop_down_with_nothing_to_choose_from_is_pressed_by_nothing() {
        let build = |rows: Vec<String>| {
            super::super::heard::gather_all_of(move || -> Element<'static, Message> {
                picker(rows, None::<String>, |_: String| Message::Tick)
                    .label("Language")
                    .into()
            })
        };
        let (words, marks) = build(Vec::new());
        assert!(
            words.is_empty(),
            "{:?}",
            words.iter().map(|w| &w.title).collect::<Vec<_>>()
        );
        assert!(marks.is_empty());
        let (words, marks) = build(vec!["python".into()]);
        assert!(!words.is_empty() && !marks.is_empty(), "one with a row is");
    }
}
