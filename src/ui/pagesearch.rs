//! The search at the head of a plugin's page (`clew_plugin::runtime::Index`):
//! a field, and under it, over the page, what of the plugin's rows it finds.
//! The field keeps the keyboard while the arrows walk the list; Return, or a
//! press, goes where the row says, as a row of the page does.

use iced::widget::{column, row};

use clew_plugin::runtime::{Block, Index, Item};

use super::*;
use crate::app::plugins::{PluginMsg, PluginPage};

/// How wide the field is beside the page's title; in a narrow page it has a
/// line of its own. Its list is never less than the widest: under a smaller
/// field it goes on to the left of it.
pub(super) const LEAST: f32 = 180.0;
pub(super) const WIDEST: f32 = 320.0;
/// How tall a row of the list is, with the gap after it.
const ROW_H: f32 = 34.0;
const ROW_GAP: f32 = 1.0;
/// How many of its rows are seen before it scrolls: the half one says that
/// there are more.
const ROWS_SEEN: f32 = 9.5;
/// The room round the rows, inside the list.
const LIST_PAD: f32 = 5.0;

/// The field, which the Find keys bring the keyboard to.
pub(crate) fn page_search_id() -> iced::widget::Id {
    iced::widget::Id::new("plugin-page-search")
}

fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("plugin-page-found")
}

/// What `page` is searched for, and its block's place: the first index on it
/// that is no panel's.
pub(crate) fn index_of(page: &PluginPage) -> Option<(usize, &Index)> {
    let mut own = page.view.blocks.iter().enumerate();
    own.find_map(|(n, block)| match block {
        Block::Index(index) if !index.items.is_empty() => Some((n, index)),
        _ => None,
    })
}

/// The rows of `index` a search for `typed` finds, nearest first.
pub(crate) fn found(index: &Index, typed: &str) -> Vec<usize> {
    match &super::sidebar::search_words(typed)[..] {
        [] => Vec::new(),
        words => super::plugins::nearest_first(&index.items, words),
    }
}

/// Keep the row the keys are on in view.
pub(crate) fn reveal_found(at: usize) -> Task<Message> {
    let top = LIST_PAD + at as f32 * ROW_H;
    super::ops::reveal(list_id(), top, top + ROW_H)
}

/// The search of `page`, where it has anything to search.
pub(super) fn field(page: &PluginPage) -> Option<Element<'_, Message>> {
    let (_, index) = index_of(page)?;
    let search = &page.search;
    let prompt = match index.prompt.is_empty() {
        true => tr!("Search"),
        false => &index.prompt,
    };
    let typed = |text: String| Message::Plugin(PluginMsg::PageSearch(text));
    let step = |down: bool| Message::Plugin(PluginMsg::PageSearchStep(down));
    let field = super::sidebar::search_well(
        prompt,
        &search.typed,
        Some(page_search_id()),
        typed,
        Some(Message::Plugin(PluginMsg::PageSearchGo(None))),
        typed(String::new()),
    )
    .on_down(Some(step(true)))
    .on_up(Some(step(false)));
    let list = (!search.typed.trim().is_empty()).then(|| list(page, &index.items));
    let field = super::dropdown::dropdown(field, list, iced::Vector::new(0.0, 5.0))
        .under_all(WIDEST)
        .dismiss(typed(String::new()));
    Some(field.into())
}

/// What the search of `page` finds among `items`.
fn list<'a>(page: &'a PluginPage, items: &'a [Item]) -> Element<'a, Message> {
    let search = &page.search;
    let inside: Element<'a, Message> = match search.found.is_empty() {
        true => container(
            column![
                glyph::icon(Glyph::Search, theme::empty_state_icon(), 22.0),
                text(tr!("No Matches"))
                    .size(ts::BODY)
                    .color(theme::fg_muted()),
            ]
            .spacing(8)
            .align_x(iced::Center),
        )
        .center_x(Fill)
        .padding([22, 0])
        .into(),
        false => {
            super::heard::list();
            let found = search.found.iter().enumerate();
            let rows = found.filter_map(|(n, &i)| {
                let item = items.get(i)?;
                let open = Message::Plugin(PluginMsg::PageSearchGo(Some(n)));
                Some(found_row(item, n == search.at, open))
            });
            scrollable(
                Column::with_children(rows)
                    .spacing(ROW_GAP)
                    .padding(LIST_PAD)
                    .width(Fill),
            )
            .id(list_id())
            .direction(thin_scroll())
            .style(theme::overlay_scrollbar)
            .width(Fill)
            .into()
        }
    };
    container(inside)
        .width(Fill)
        .max_height(ROWS_SEEN * ROW_H + LIST_PAD)
        .style(theme::pick_list_panel)
        .into()
}

/// One of the rows found: what it is, its code after it, and its kind at
/// its end.
fn found_row<'a>(item: &'a Item, lit: bool, open: Message) -> Element<'a, Message> {
    let icon = item.icon.as_deref().map(|icon| {
        glyph::icon(
            super::plugins::plugin_icon(icon),
            super::plugins::icon_ink(icon),
            15.0,
        )
    });
    let name = text(&item.title)
        .size(ts::BASE)
        .color(if lit { theme::fg_bright() } else { theme::fg() })
        .wrapping(Wrapping::None);
    let detail = item.detail.as_deref().map(|detail| {
        text(detail)
            .size(ts::SMALL)
            .color(theme::dim())
            .wrapping(Wrapping::None)
    });
    let tag = item.tag.as_deref().map(|tag| {
        text(tag)
            .size(ts::SMALL)
            .color(theme::fg_muted())
            .wrapping(Wrapping::None)
    });
    let said = row![name].extend(detail.map(Into::into));
    let said = said.spacing(8).align_y(iced::Center);
    let title = item.title.clone();
    button(
        row![]
            .extend(icon)
            .push(container(said).width(Fill).clip(true))
            .extend(tag.map(Into::into))
            .spacing(10)
            .height(Fill)
            .align_y(iced::Center),
    )
    .style(theme::pick_row(lit))
    .width(Fill)
    .height(Length::Fixed(ROW_H - ROW_GAP))
    .padding([0, 9])
    .on_press(super::heard::row(move || title.clone(), open))
    .into()
}
