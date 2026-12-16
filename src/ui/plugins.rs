//! What plugins put on screen (see `app::plugins`): the page a command shows
//! over the code, the question before one is installed, the line of text a
//! command asks for, and Settings → Plugins.
//!
//! A plugin gives its page as data; it is drawn here with Clew's own
//! widgets, so the theme, the keyboard ring, jump badges and voice reach it
//! as they reach Clew's own pages. The words a plugin writes are shown as it
//! wrote them; the words around them are Clew's, translated.

use super::*;
// Explicit macro imports shadow the glob from `super`, disambiguating
// iced's column!/row! from the prelude macros of the same name.
use iced::widget::{column, row};

use clew_plugin::runtime::{Block, Level, Location};

use crate::app::plugins::{
    Confirm, Installed, Offer, Page, PendingInstall, PluginMsg, PluginPage, Prompt, typed_value,
};
use clew_plugin::manifest::{Setting, SettingKind, SettingValue};
use clew_plugin::registry::Listing;
use clew_plugin::store::Origin;

use super::docs_stats::{on_page_edge, page_frame, page_rows, page_scroll};

/// The prompt's field, focused as it opens.
pub(crate) fn plugin_prompt_id() -> iced::widget::Id {
    iced::widget::Id::new("plugin-prompt")
}

/// Plugin `id`'s row in Settings → Plugins: what is scrolled to when
/// Settings is opened about it.
pub(crate) fn plugin_settings_row_id(id: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("plugin-settings-row:{id}"))
}

/// Where in Settings → Plugins `spot` is: what is scrolled to.
pub(crate) fn plugin_settings_spot_id(
    spot: &crate::app::plugins::SettingsSpot,
) -> iced::widget::Id {
    match spot {
        crate::app::plugins::SettingsSpot::Plugin(id) => plugin_settings_row_id(id),
        crate::app::plugins::SettingsSpot::Rust => iced::widget::Id::new("plugin-settings-rust"),
    }
}

/// The lines of a plugin's log Settings shows until asked for all.
const LOG_LINES: usize = 5;

/// The permissions `bits` as a plugin's row in Settings labels them, one
/// label each: none for a plugin that asked for none. The card that asks
/// says them in sentences; here they are to be seen at a glance, down a
/// list.
pub(crate) fn permission_labels(bits: u8) -> Vec<&'static str> {
    [
        (clew_rules::plugin::READ, tr!("Reads Files")),
        (clew_rules::plugin::GIT, tr!("Reads Git History")),
    ]
    .into_iter()
    .filter_map(|(bit, label)| (bits & bit != 0).then_some(label))
    .collect()
}

/// A fact of a plugin in a word or two, as a grey chip.
fn chip<'a>(words: String) -> Element<'a, Message> {
    container(
        text(words)
            .size(ts::CAPTION)
            .color(theme::fg_muted())
            .wrapping(Wrapping::None),
    )
    .padding(theme::chip_pad(6.0))
    .style(theme::chip)
    .into()
}

/// [`chip`], of what the user should look at before allowing it.
fn warning_chip<'a>(words: &str) -> Element<'a, Message> {
    container(
        text(words.to_string())
            .size(ts::CAPTION)
            .color(theme::warning())
            .wrapping(Wrapping::None),
    )
    .padding(theme::chip_pad(6.0))
    .style(theme::chip)
    .into()
}

/// `labels` in a line under what a plugin's row says; nothing for none.
fn label_line<'a>(labels: Vec<&'static str>) -> Option<Element<'a, Message>> {
    if labels.is_empty() {
        return None;
    }
    let chips = labels.into_iter().map(|label| chip(label.to_string()));
    Some(
        container(row(chips).spacing(6).wrap().vertical_spacing(4))
            // Apart from the lines over it, as a part of its own.
            .padding(iced::padding::top(3))
            .into(),
    )
}

/// A notice's colour.
fn level_color(level: Level) -> iced::Color {
    match level {
        Level::Info => theme::info(),
        Level::Warning => theme::warning(),
        Level::Error => theme::danger(),
    }
}

/// `place` as the row shows it: `src/a.rs:12`, or the file alone.
fn place_words(at: &Location) -> String {
    if at.line > 0 {
        format!("{}:{}", at.path, at.line)
    } else {
        at.path.clone()
    }
}

/// Where a plugin's blocks are drawn: on the page its command showed over
/// the code, or in the sidebar, as its view there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Page,
    Side,
}

/// How far a row's band is padded round its words, in the sidebar: its
/// words then stand that far inside the list's own inset.
const SIDE_ROW_INSET: f32 = 6.0;

impl Place {
    /// What pressing row `row` of block `block` sends: the window finds
    /// what the row does, a command run or a place opened.
    fn press(self, block: usize, row: usize) -> Message {
        Message::Plugin(match self {
            Place::Page => PluginMsg::Open { block, row },
            Place::Side => PluginMsg::SideOpen { block, row },
        })
    }

    /// A row's band's padding round its words.
    fn inset(self) -> f32 {
        match self {
            Place::Page => super::docs_stats::PAGE_ROW_INSET,
            Place::Side => SIDE_ROW_INSET,
        }
    }

    /// How far a tree's row is set in for each level.
    fn step(self) -> f32 {
        match self {
            Place::Page => 18.0,
            Place::Side => 12.0,
        }
    }

    /// What is not a row, set on the edge the rows' words are on.
    fn edge<'a>(self, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        match self {
            Place::Page => on_page_edge(content),
            Place::Side => container(content)
                .padding([0.0, SIDE_ROW_INSET])
                .width(Fill)
                .into(),
        }
    }

    /// Rows, their bands out to the margins.
    fn rows<'a>(self, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        match self {
            Place::Page => page_rows(content),
            Place::Side => content.into(),
        }
    }

    /// A place as a row says it: whole on a page; in the sidebar the
    /// file's name and line, which is what its width has room for.
    fn place_words(self, at: &Location) -> String {
        match self {
            Place::Page => place_words(at),
            Place::Side => {
                let file = at.path.rsplit('/').next().unwrap_or(&at.path);
                match at.line {
                    0 => file.to_string(),
                    line => format!("{file}:{line}"),
                }
            }
        }
    }
}

/// Whether every one of `words` (lowercase) is somewhere in `texts`, in
/// any case.
fn found_in<'t>(words: &[String], texts: impl IntoIterator<Item = &'t str>) -> bool {
    let all = texts
        .into_iter()
        .map(str::to_lowercase)
        .collect::<Vec<_>>()
        .join("\n");
    words.iter().all(|w| all.contains(w.as_str()))
}

/// The rows of `block` a search for `words` leaves, by their place in it:
/// all of them with nothing searched for; `None` when the block is left
/// out. A list keeps its rows that have every word (a tree's, and what
/// they stand under, so each is still read where it belongs); a paragraph,
/// a notice or code stays when it has them; a heading stays with what it
/// heads ([`blocks`]).
pub(crate) fn narrowed_rows(block: &Block, words: &[String]) -> Option<Vec<usize>> {
    let all = |n: usize| Some((0..n).collect::<Vec<_>>());
    let kept = |hits: Vec<usize>| (!hits.is_empty()).then_some(hits);
    let opt = |o: &'_ Option<String>| o.as_deref().unwrap_or_default().to_string();
    // The place a row shows — one that opens it, not one that runs a
    // command — is found as its other words are: "lib.rs" found nothing
    // in a list of places.
    let shown_at = |at: &Option<Location>, runs: bool| match at {
        Some(at) if !runs => place_words(at),
        _ => String::new(),
    };
    match block {
        Block::Heading(_) => Some(Vec::new()),
        Block::Items(items) if words.is_empty() => all(items.len()),
        Block::Tree(rows) if words.is_empty() => all(rows.len()),
        Block::Table(table) if words.is_empty() => all(table.rows.len()),
        Block::Facts(facts) if words.is_empty() => all(facts.len()),
        _ if words.is_empty() => Some(Vec::new()),
        Block::Text(text) => found_in(words, [text.as_str()]).then(Vec::new),
        Block::Notice(notice) => found_in(words, [notice.text.as_str()]).then(Vec::new),
        Block::Code(code) => found_in(words, [code.text.as_str()]).then(Vec::new),
        Block::Items(items) => kept(
            items
                .iter()
                .enumerate()
                .filter(|(_, i)| {
                    let (detail, tag) = (opt(&i.detail), opt(&i.tag));
                    let at = shown_at(&i.at, i.action.is_some());
                    found_in(words, [i.title.as_str(), &detail, &tag, &at])
                })
                .map(|(at, _)| at)
                .collect(),
        ),
        Block::Tree(rows) => {
            let hit: Vec<bool> = rows
                .iter()
                .map(|r| {
                    let (detail, tag) = (opt(&r.detail), opt(&r.tag));
                    let at = shown_at(&r.at, r.action.is_some());
                    found_in(words, [r.title.as_str(), &detail, &tag, &at])
                })
                .collect();
            // A row found brings what it stands under. Read from the foot:
            // `under` is the level the next row kept must be above — the
            // nearest row less deep is what a kept row stands under, and
            // what that one stands under is wanted after it.
            let mut keep = vec![false; rows.len()];
            let mut under: Option<u32> = None;
            for at in (0..rows.len()).rev() {
                let depth = rows[at].depth;
                let over = under.is_some_and(|level| depth < level);
                if over || hit[at] {
                    keep[at] = true;
                    let level = match over {
                        true => depth,
                        // Found deeper than what a row below still wants:
                        // what it stands under is over that row too.
                        false => depth.max(under.unwrap_or(0)),
                    };
                    under = (level > 0).then_some(level);
                }
            }
            kept((0..rows.len()).filter(|at| keep[*at]).collect())
        }
        Block::Table(table) => kept(
            table
                .rows
                .iter()
                .enumerate()
                .filter(|(_, r)| found_in(words, r.cells.iter().map(String::as_str)))
                .map(|(at, _)| at)
                .collect(),
        ),
        Block::Facts(facts) => kept(
            facts
                .iter()
                .enumerate()
                .filter(|(_, f)| found_in(words, [f.name.as_str(), f.value.as_str()]))
                .map(|(at, _)| at)
                .collect(),
        ),
    }
}

/// A row of a plugin's list: pressed, it runs a command of its plugin or
/// opens the code it points at; with neither, it just says its words.
#[allow(clippy::too_many_arguments)]
fn page_row<'a>(
    place: Place,
    title: String,
    detail: Option<String>,
    tag: Option<String>,
    at: Option<&Location>,
    pressed: bool,
    color: iced::Color,
    indent: f32,
    open: Message,
) -> Element<'a, Message> {
    let mut words = column![
        text(title.clone())
            .size(ts::BASE)
            .color(color)
            .wrapping(Wrapping::WordOrGlyph)
    ]
    .spacing(2);
    if let Some(detail) = detail {
        words = words.push(text(detail).size(ts::SMALL).color(theme::dim()));
    }
    // Its indent as the line's own margin: a part of the line, it took the
    // line's gap after it once it had a width — a first level 28 in, the
    // rest 18 each.
    let mut line = row![words.width(Fill)]
        .spacing(10)
        .padding(iced::padding::left(indent))
        .align_y(iced::Center);
    if let Some(at) = at {
        line = line.push(
            text(place.place_words(at))
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        );
    }
    if let Some(tag) = tag {
        line = line.push(chip(tag));
    }
    // Its band out in the page's margin, its words on the page's edge, as
    // every page's rows are (`docs_stats::PAGE_ROW_INSET`).
    let body = button(line)
        .style(theme::list_row(false))
        .width(Fill)
        .padding([5.0, place.inset()]);
    match pressed {
        true => body
            .on_press(super::heard::row(move || title.clone(), open))
            .into(),
        false => body.into(),
    }
}

/// A plugin's blocks, drawn for `place`, narrowed to what has `words`
/// (lowercase; none: all of it). A heading is set with the block it
/// heads, and left out with it.
fn blocks<'a>(page: &'a PluginPage, place: Place, words: &[String]) -> Vec<Element<'a, Message>> {
    let mut blocks: Vec<Element<'_, Message>> = Vec::new();
    // A heading waiting for the block it heads, to be set with it: as the
    // Overview's sections are, nearer what it heads than what is above it
    // (a block like any other, it stood as far from both).
    let mut heading: Option<Element<'_, Message>> = None;
    for (b, block) in page.view.blocks.iter().enumerate() {
        let open = |row: usize| place.press(b, row);
        let Some(shown_rows) = narrowed_rows(block, words) else {
            continue;
        };
        // What is not a row stands on the page's left edge, where the
        // rows' words are; the rows' bands hang into its margin.
        let shown: Element<'_, Message> = match block {
            Block::Heading(title) => {
                // Two headings in a row: the first heads nothing — and,
                // searched, a heading is there for what it heads.
                if words.is_empty() {
                    blocks.extend(heading.take());
                }
                heading = Some(match place {
                    Place::Page => on_page_edge(super::archview::page_section(title)),
                    Place::Side => place.edge(
                        text(title.clone())
                            .size(ts::SMALL)
                            .color(theme::fg_muted())
                            .font(crate::fonts::UI_SEMIBOLD),
                    ),
                });
                continue;
            }
            Block::Text(_) => match page.markdown.get(&b) {
                Some(items) => place.edge(
                    iced::widget::markdown::view(items, theme::markdown_settings())
                        .map(|url| Message::Plugin(PluginMsg::Link(url.to_string()))),
                ),
                None => space().height(0).into(),
            },
            Block::Notice(notice) => place.edge(
                container(
                    text(notice.text.clone())
                        .size(ts::BASE)
                        .color(level_color(notice.level)),
                )
                .padding([8, 12])
                .width(Fill)
                .style(theme::chip),
            ),
            Block::Items(items) => place.rows(
                Column::with_children(shown_rows.iter().filter_map(|&i| {
                    let item = items.get(i)?;
                    Some(page_row(
                        place,
                        item.title.clone(),
                        item.detail.clone(),
                        item.tag.clone(),
                        item.at.as_ref().filter(|_| item.action.is_none()),
                        item.action.is_some() || item.at.is_some(),
                        item.level.map_or(theme::fg(), level_color),
                        0.0,
                        open(i),
                    ))
                }))
                .spacing(1),
            ),
            Block::Tree(rows) => place.rows(
                Column::with_children(shown_rows.iter().filter_map(|&i| {
                    let r = rows.get(i)?;
                    Some(page_row(
                        place,
                        r.title.clone(),
                        r.detail.clone(),
                        r.tag.clone(),
                        r.at.as_ref().filter(|_| r.action.is_none()),
                        r.action.is_some() || r.at.is_some(),
                        theme::fg(),
                        r.depth as f32 * place.step(),
                        open(i),
                    ))
                }))
                .spacing(1),
            ),
            Block::Table(table) => {
                let head = Row::with_children(table.columns.iter().map(|c| {
                    text(c.clone())
                        .size(ts::SMALL)
                        .color(theme::dim())
                        .width(Fill)
                        .into()
                }))
                .spacing(12)
                .padding([0.0, place.inset()]);
                let rows = shown_rows
                    .iter()
                    .filter_map(|&i| Some((i, table.rows.get(i)?)))
                    .map(|(i, r)| -> Element<'_, Message> {
                        let cells = Row::with_children(r.cells.iter().map(|c| {
                            text(c.clone())
                                .size(ts::BASE)
                                .color(theme::fg())
                                .width(Fill)
                                .into()
                        }))
                        .spacing(12);
                        let body = button(cells)
                            .style(theme::list_row(false))
                            .width(Fill)
                            .padding([5.0, place.inset()]);
                        match r.action.is_some() || r.at.is_some() {
                            true => {
                                let name = r.cells.first().cloned().unwrap_or_default();
                                body.on_press(super::heard::row(move || name.clone(), open(i)))
                                    .into()
                            }
                            false => body.into(),
                        }
                    });
                place.rows(column![head].extend(rows).spacing(1))
            }
            Block::Facts(facts) => place.edge(
                Column::with_children(shown_rows.iter().filter_map(|&i| {
                    let f = facts.get(i)?;
                    // In the sidebar what a fact is fills the row and its
                    // value ends it: a column 220 wide for the names is
                    // most of the view.
                    let name = text(f.name.clone()).size(ts::BASE).color(theme::dim());
                    let name = match place {
                        Place::Page => name.width(Length::Fixed(220.0)),
                        Place::Side => name.width(Fill),
                    };
                    Some(
                        row![
                            name,
                            text(f.value.clone()).size(ts::BASE).color(theme::fg()),
                        ]
                        .spacing(12)
                        .into(),
                    )
                }))
                .spacing(4),
            ),
            Block::Code(code) => {
                let lines = page
                    .code
                    .get(&b)
                    .map(|lines| super::explain_view::code_block(lines))
                    .unwrap_or_else(|| space().height(0).into());
                let framed = container(scrollable(lines).direction(thin_scroll()))
                    .padding(8)
                    .width(Fill)
                    .style(theme::editor);
                match &code.at {
                    Some(at) => column![
                        button(
                            text(place.place_words(at))
                                .size(ts::SMALL)
                                .color(theme::accent())
                        )
                        .style(theme::toolbar_button)
                        .padding([2.0, place.inset()])
                        .on_press(super::heard::said(&place.place_words(at), open(0))),
                        place.edge(framed)
                    ]
                    .spacing(4)
                    .into(),
                    None => place.edge(framed),
                }
            }
        };
        blocks.push(match heading.take() {
            Some(heading) => column![heading, shown]
                .spacing(match place {
                    Place::Page => 10,
                    Place::Side => 6,
                })
                .into(),
            None => shown,
        });
    }
    // A heading that heads nothing ends the page as it stood; searched,
    // what it headed was left out, and it with it.
    if words.is_empty() {
        blocks.extend(heading);
    }
    blocks
}

/// The page a plugin's command showed.
pub(crate) fn plugin_page<'a>(
    page: &'a PluginPage,
    running: bool,
    its_own: bool,
) -> Element<'a, Message> {
    let close = Message::Plugin(PluginMsg::ClosePage);
    // Run again here, as Weak Spots refreshes: come back to from a row
    // opened, the page may be stale. One command runs at a time, as its
    // chip on the status bar says: turning while this page's own runs,
    // and only pressable once none does — another command's run turned
    // it as if this page were being refreshed.
    let again = page.again.clone().map(|again| {
        // As large as the × it stands beside.
        super::chrome::beside_close(
            crate::glyph::Glyph::Refresh,
            tr!("Run Again"),
            tr!("Run Again"),
            (!running).then_some(Message::Plugin(PluginMsg::RunAgain(again))),
            its_own,
        )
    });
    let header = row![
        column![
            text(page.view.title.clone())
                .size(ts::HEADING)
                .color(theme::fg()),
            text(page.plugin.clone())
                .size(ts::SMALL)
                .color(theme::dim()),
        ]
        .spacing(2)
        .width(Fill),
    ]
    .extend(again)
    .push(space().width(8))
    .push(super::chrome::close_button(close))
    .align_y(iced::Center);

    let blocks = blocks(page, Place::Page, &[]);
    // Nothing on it: said as every page's emptiness is, under its header.
    let body: Element<'_, Message> = if page.view.blocks.is_empty() {
        on_page_edge(super::sidebar::empty_state(
            crate::glyph::Glyph::Plug,
            tr!("The Plugin Had Nothing to Show"),
            "",
            None,
        ))
    } else {
        page_scroll(Column::with_children(blocks).spacing(14).width(Fill)).into()
    };
    // Its rows' bands out in the page's margins, as every page's rows are.
    page_frame(column![on_page_edge(header), body].spacing(14))
}

/// The icon `plugin.toml` names for a view or a tool (one of
/// `clew_plugin::manifest::ICONS`); the plugins' own mark for a name this
/// Clew has no drawing of.
pub(crate) fn plugin_icon(name: &str) -> Glyph {
    match name {
        "database" => Glyph::Database,
        "cloud" => Glyph::Cloud,
        "server" => Glyph::Server,
        "bolt" => Glyph::Bolt,
        "key" => Glyph::Key,
        "shield" => Glyph::Shield,
        "bell" => Glyph::Bell,
        "chart" => Glyph::PieChart,
        "users" => Glyph::Users,
        _ => Glyph::Plug,
    }
}

/// A plugin's view in the sidebar (`app::plugins::side`): a search of its
/// rows over what the plugin built, drawn as its pages are. Nothing of it
/// drawn while its first build is short; nothing to show said in the
/// plugin's own words, in the view's middle.
pub(crate) fn plugin_side(app: &App) -> Element<'_, Message> {
    use crate::app::plugins::{SettingsSpot, SideStatus};
    super::heard::list();
    let Some((plugin, decl)) = app.shown_side() else {
        return space().into();
    };
    let icon = plugin_icon(decl.icon());
    let name = crate::app::plugins::view_title(decl);
    // No project: nothing of one for it to show.
    if app.proj.project.is_none() {
        return super::sidebar::empty_state(icon, tr!("No Folder Open"), "", None);
    }
    let page = match app.side_status() {
        Some(SideStatus::Built(page)) => page,
        Some(SideStatus::Said(words)) => {
            return super::sidebar::empty_state(icon, words, "", None);
        }
        Some(SideStatus::Failed(why)) => {
            // Its approved copy gone or changed fails the same way each
            // time: its row in Settings says what fixes it.
            let action = match app.plugins.damaged.contains(&plugin.id) {
                false => (tr!("Try Again"), Message::Plugin(PluginMsg::RebuildSide)),
                true => (
                    tr!("See Its Log"),
                    Message::Plugin(PluginMsg::ShowInSettings(SettingsSpot::Plugin(
                        plugin.id.clone(),
                    ))),
                ),
            };
            return super::sidebar::empty_state(
                icon,
                &tr!("{view} Could Not Be Built", view = name),
                why,
                Some(action),
            );
        }
        Some(SideStatus::Building) | None => {
            return super::sidebar::loading_state(icon, &tr!("Building {view}…", view = name));
        }
    };
    let head = super::sidebar::search_field(
        &app.side_hint,
        &app.side_search,
        Some(super::side_search_id()),
        |text| Message::Plugin(PluginMsg::SideSearch(text)),
        None,
        Message::Plugin(PluginMsg::SideSearch(String::new())),
        None,
    );
    // Nothing in it: said as a view's emptiness is, with its own icon.
    if page.view.blocks.is_empty() {
        return super::sidebar::empty_state(icon, &tr!("No {view}", view = name), "", None);
    }
    let words = super::sidebar::search_words(&app.side_search);
    let shown = blocks(page, Place::Side, &words);
    if shown.is_empty() {
        return super::sidebar::record_empty(head, Glyph::Search, tr!("No Matches"));
    }
    column![
        head,
        scrollable(
            Column::with_children(shown)
                .spacing(10)
                .width(Fill)
                .padding(Padding {
                    top: 0.0,
                    right: super::sidebar::SIDE_PAD,
                    bottom: 8.0,
                    left: super::sidebar::SIDE_PAD - SIDE_ROW_INSET,
                })
        )
        .direction(thin_scroll())
        .style(theme::overlay_scrollbar)
        .height(Fill)
    ]
    .into()
}

/// The column the card's labels take.
const FACT_LABEL_W: f32 = 132.0;

/// A row of what the install card says of a plugin: `label`, what it is
/// about behind an ⓘ (`info`), and `value` in a column of its own.
fn fact<'a>(
    label: &str,
    info: Option<String>,
    value: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    fact_at(label, info, value, iced::alignment::Vertical::Top)
}

/// [`fact`], its label level with the value's first line, or (`Center`)
/// with the middle of one taller than words are.
fn fact_at<'a>(
    label: &str,
    info: Option<String>,
    value: impl Into<Element<'a, Message>>,
    level: iced::alignment::Vertical,
) -> Element<'a, Message> {
    let label = text(label.to_string()).size(ts::BASE).color(theme::dim());
    container(
        row![
            row![label]
                .extend(info.map(super::toolbar::info_tip))
                .spacing(4)
                .align_y(iced::Center)
                .width(FACT_LABEL_W),
            container(value).width(Fill),
        ]
        .spacing(12)
        .align_y(level),
    )
    .padding([8, 14])
    .width(Fill)
    .into()
}

/// [`fact`]'s value in words.
fn fact_words<'a>(words: impl Into<String>) -> Element<'a, Message> {
    text(words.into())
        .size(ts::BASE)
        .color(theme::fg())
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

/// Where a plugin came from, as its card says it: the repository of one
/// from the registry, pressed to open it, as on its row in the list; the
/// path of a file; who made any other.
fn origin_fact<'a>(origin: &Origin) -> Element<'a, Message> {
    let (label, value) = match origin {
        // The agents that make plugins by the names the app has for them.
        Origin::Ask => (tr!("Made By"), fact_words(tr!("Ask"))),
        Origin::Agent(name) if name.trim().is_empty() => (tr!("Made By"), fact_words(tr!("Agent"))),
        Origin::Agent(name) => (tr!("Made By"), fact_words(name.clone())),
        Origin::File(path) => (tr!("File"), fact_words(path.clone())),
        Origin::Registry(address) => {
            let source = clew_plugin::registry::source_of(address);
            let repo = match source.contains("://") {
                true => source.to_string(),
                false => format!("https://{source}"),
            };
            (tr!("Repository"), source_link(source, repo, ts::BASE))
        }
    };
    fact(label, None, value)
}

/// A plugin's repository `repo`, shown as `source`, pressed to open it.
fn source_link<'a>(source: &str, repo: String, size: f32) -> Element<'a, Message> {
    button(
        text(source.to_string())
            .size(size)
            .wrapping(Wrapping::WordOrGlyph),
    )
    .style(theme::link_button)
    .padding(0)
    .on_press(super::heard::said(
        source,
        Message::Content(ContentMsg::OpenLink(repo)),
    ))
    .into()
}

/// What a plugin adds, as rows of facts: by where each is found, and with
/// `keys`, one for each of its commands.
fn adds_facts<'a>(
    manifest: &clew_plugin::manifest::Manifest,
    keys: &[Option<String>],
) -> Vec<Element<'a, Message>> {
    let lang = crate::i18n::current().code();
    // What it adds, by where each is found: one of the code's menu was
    // looked for in the palette only, and its menu entry came as a
    // surprise — as a button on the tool strip would. Only the places it
    // adds to.
    let titles = |which: &dyn Fn(&clew_plugin::manifest::Command) -> bool| {
        let titles = manifest.commands.iter().filter(|c| which(c));
        let titles: Vec<String> = titles.map(crate::app::plugins::command_title).collect();
        titles.join(", ")
    };
    let views: Vec<String> = manifest
        .views
        .iter()
        .map(crate::app::plugins::view_title)
        .collect();
    let graphs: Vec<&str> = manifest.graphs.iter().map(|g| g.title_in(lang)).collect();
    let mut facts: Vec<Element<'a, Message>> = [
        (tr!("Commands"), titles(&|_| true)),
        (tr!("Tool Strip"), titles(&|c| c.icon.is_some())),
        (
            tr!("Right-Click Menu"),
            titles(&|c| c.place == clew_plugin::manifest::Place::Code),
        ),
        (tr!("Sidebar Views"), views.join(", ")),
        (tr!("Project Graphs"), graphs.join(", ")),
    ]
    .into_iter()
    .filter(|(_, what)| !what.is_empty())
    .map(|(place, what)| fact(place, None, fact_words(what)))
    .collect();
    // The keys a command would have (`keys`, one for each command: what it
    // asks for, where that is free here), as caps after its name.
    let keyed: Vec<Element<'a, Message>> = manifest
        .commands
        .iter()
        .zip(keys)
        .filter_map(|(c, keys)| {
            Some(
                row![
                    fact_words(crate::app::plugins::command_title(c)),
                    super::toolbar::row_keycap(keys.clone()?),
                ]
                .spacing(8)
                .align_y(iced::Center)
                .into(),
            )
        })
        .collect();
    if !keyed.is_empty() {
        let level = match keyed.len() {
            1 => iced::Center.into(),
            _ => iced::alignment::Vertical::Top,
        };
        let keyed = Column::with_children(keyed).spacing(4);
        facts.push(fact_at(tr!("Shortcuts"), None, keyed, level));
    }
    facts
}

/// What no plugin may do, and what one that asks for nothing is told:
/// behind the ⓘ beside its permissions.
fn limits(needs: u8) -> String {
    let never = tr!("It can never reach the network, other files, programs or your keys.");
    match permission_labels(needs).is_empty() {
        true => crate::i18n::sentences(
            tr!("Only the file, line and selected text it's run on"),
            never,
        ),
        false => never.to_string(),
    }
}

/// The height the install card's question, its answers and the margins
/// round the card take, at the most a name and a description hold.
const INSTALL_CARD_REST_H: f32 = 330.0;

/// Ask whether to install a plugin: what it is, what it may do — new
/// permissions marked — and where it came from, then what it adds. In a
/// window `window_h` high the answers are always there to press: what it
/// adds, which is as much as its author wrote, scrolls under the rest.
pub(crate) fn plugin_install_modal<'a>(
    pending: &'a PendingInstall,
    number: u64,
    waiting: usize,
    asked: impl Into<crate::ui::placed::Asked>,
    keys: &[Option<String>],
    window_h: f32,
) -> Element<'a, Message> {
    let asked = asked.into();
    let ready = asked.ready;
    let manifest = &pending.inspected.manifest;
    let lang = crate::i18n::current().code();
    let name = manifest.name_in(lang).to_string();
    // The very build installed — its copy to be made again, say, or turned
    // back on — is installed again, not an update to itself.
    let again = pending
        .previous
        .as_ref()
        .is_some_and(|p| p.record.fingerprint == pending.inspected.fingerprint());
    // An older version than the one installed is no update of it.
    let older = pending.previous.as_ref().is_some_and(|p| {
        clew_plugin::manifest::version_order(&manifest.plugin.version, &p.manifest.plugin.version)
            == std::cmp::Ordering::Less
    });
    // It is asked about by the name the user knows it by, with its new one
    // among the facts. A name only translated anew is the same name.
    let renamed = match (&pending.previous, &pending.unreadable) {
        (Some(p), _) if p.manifest.plugin.name != manifest.plugin.name => {
            Some(p.manifest.name_in(lang).to_string())
        }
        (None, Some(old)) if *old != manifest.plugin.name => Some(old.clone()),
        _ => None,
    }
    .filter(|old| *old != name);
    let known = renamed.clone().unwrap_or_else(|| name.clone());
    // One installed that this Clew cannot read is installed again: it is
    // there, and which of them is later is not known.
    let again = again || (pending.previous.is_none() && pending.unreadable.is_some());
    let title = match &pending.previous {
        _ if again => tr!("Install “{plugin}” again?", plugin = known),
        Some(_) if older => tr!("Install “{plugin}”?", plugin = name.clone()),
        Some(previous) if previous.manifest.plugin.version != manifest.plugin.version => tr!(
            "Update “{plugin}” to version {version}?",
            plugin = known,
            version = manifest.plugin.version.clone()
        ),
        Some(_) => tr!("Update “{plugin}”?", plugin = known),
        None => tr!("Install “{plugin}”?", plugin = known),
    };
    // What it changes of the one installed, from what to what.
    let turns = |from: &str, to: &str| {
        text(format!("{from} → {to}"))
            .size(ts::BASE)
            .color(theme::warning())
            .wrapping(Wrapping::WordOrGlyph)
    };
    // What is approved comes first, so that nothing it adds puts that out
    // of sight.
    let mut facts: Vec<Element<'_, Message>> = Vec::new();
    // And, where Clew will, that it keeps it up to date.
    let mut limits = limits(pending.inspected.needs);
    let may = permission_labels(pending.inspected.needs);
    if pending.kept_up_to_date() {
        limits = crate::i18n::sentences(
            &limits,
            tr!("Clew keeps it up to date, and asks you first if a new version wants to do more."),
        );
    }
    // Those the version installed had not are marked, each on a line.
    let newly = match pending.previous {
        Some(_) => permission_labels(pending.new_permissions()),
        None => Vec::new(),
    };
    let may: Element<'_, Message> = if may.is_empty() {
        text(tr!("None")).size(ts::BASE).color(theme::dim()).into()
    } else if newly.is_empty() {
        fact_words(may.join(", "))
    } else {
        let lines = may.into_iter().map(|label| {
            // Its own words: "New" is the catalogs' "create new".
            row![fact_words(label)]
                .extend(
                    newly
                        .contains(&label)
                        .then(|| warning_chip(tr!("Newly requested"))),
                )
                .spacing(8)
                .align_y(iced::Center)
                .into()
        });
        Column::with_children(lines).spacing(4).into()
    };
    facts.push(fact(tr!("Permissions"), Some(limits), may));
    // Turned off, it is turned on by this: said, not found out later in
    // the palette.
    if pending.previous.as_ref().is_some_and(|p| !p.record.enabled) {
        facts.push(fact(tr!("Status"), None, turns(tr!("Off"), tr!("On"))));
    }
    if let Some(old) = &renamed {
        facts.push(fact(tr!("Name"), None, turns(old, &name)));
    }
    facts.push(origin_fact(&pending.origin));
    let version = &manifest.plugin.version;
    match &pending.previous {
        Some(p) if older => {
            let turns = turns(&p.manifest.plugin.version, version);
            facts.push(fact(tr!("Version"), None, turns));
        }
        // Not twice: a title that says it has said it.
        _ if title.contains(version) => {}
        _ => facts.push(fact(tr!("Version"), None, fact_words(version.clone()))),
    }
    facts.extend(adds_facts(manifest, keys));
    // An update's answers say so, as its title does.
    let (decline, accept) = match pending.previous {
        _ if again => (tr!("Don't Install"), tr!("Install Again")),
        Some(_) if !older => (tr!("Don't Update"), tr!("Update")),
        _ => (tr!("Don't Install"), tr!("Install")),
    };
    let panel = container(
        column![
            column![
                text(title).size(ts::TITLE).color(theme::fg()),
                text(manifest.description_in(lang).to_string())
                    .size(ts::BASE)
                    .color(theme::fg_muted()),
            ]
            .spacing(6),
        ]
        .push(
            container(
                scrollable(form::group("", None, None, facts))
                    .direction(thin_scroll())
                    .style(theme::overlay_scrollbar),
            )
            .max_height((window_h - INSTALL_CARD_REST_H).max(120.0)),
        )
        .push(
            row![
                super::explain_view::more_questions(waiting),
                space().width(Fill),
                // As on Clew's other permission cards, the yes is the
                // primary button: held back until the card has been read
                // (`fresh::allow`), so a click meant for what was under it
                // does not install.
                button(text(decline).size(ts::BASE))
                    .style(theme::toolbar_button)
                    .padding([6, 16])
                    .on_press(heard::answer(
                        decline,
                        heard::Answer::No,
                        Message::Plugin(PluginMsg::InstallDismissed(number))
                    )),
                crate::ui::fresh::allow(
                    ready,
                    button(text(accept).size(ts::BASE))
                        .style(theme::primary_button)
                        .padding([6, 16])
                        .on_press_held(
                            asked.lit,
                            heard::answer_when(
                                ready,
                                accept,
                                heard::Answer::Yes,
                                Message::Plugin(PluginMsg::InstallAllowed(number))
                            )
                        )
                ),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .spacing(16),
    )
    .width(DIALOG_W)
    .padding(CONFIRM_PAD)
    .style(theme::modal_panel);
    // The choice is required: the backdrop ignores clicks (Escape declines).
    let panel = crate::ui::placed::placed(&asked, crate::ui::fresh::fresh(number, panel));
    modal(panel, Placement::Center, Backdrop::Dim(None))
}

/// Something asked before it is done: a web address a plugin's page links
/// to, shown whole; a Remove.
pub(crate) fn plugin_confirm_modal(confirm: &Confirm) -> Element<'_, Message> {
    let no = tr!("Cancel");
    let yes = confirm.yes.as_str();
    // An address is shown whole, a long one breaking anywhere; any other
    // detail is behind an ⓘ beside the question, with why this one is asked.
    let (shown, info) = match confirm.then {
        crate::app::plugins::Then::OpenLink(_) => (
            Some(
                container(
                    text(confirm.detail.clone())
                        .size(ts::BODY)
                        .font(crate::fonts::CODE)
                        .color(theme::fg())
                        .wrapping(Wrapping::WordOrGlyph),
                )
                .padding([8, 10])
                .width(Fill)
                .style(theme::trough)
                .into(),
            ),
            tr!("A plugin wrote this link. Opening it sends anything in the address to that site.")
                .to_string(),
        ),
        _ => (None, confirm.detail.clone()),
    };
    let panel = container(
        column![
            row![
                text(confirm.title.clone())
                    .size(ts::EMPHASIS)
                    .color(theme::fg())
            ]
            .extend((!info.is_empty()).then(|| super::toolbar::info_tip(info)))
            .spacing(4)
            .align_y(iced::Center),
        ]
        .extend(shown)
        .push(
            row![
                space().width(Fill),
                button(text(no).size(ts::BASE))
                    .style(theme::toolbar_button)
                    .padding([6, 16])
                    .on_press(heard::answer(
                        no,
                        heard::Answer::No,
                        Message::Plugin(PluginMsg::ConfirmDismissed)
                    )),
                button(
                    text(yes)
                        .size(ts::BASE)
                        .color_maybe(confirm.destructive.then(theme::danger))
                )
                .style(if confirm.destructive {
                    theme::toolbar_button
                } else {
                    theme::primary_button
                })
                .padding([6, 16])
                .on_press(heard::answer(
                    yes,
                    heard::Answer::Yes,
                    Message::Plugin(PluginMsg::Confirmed)
                )),
            ]
            .spacing(10)
            .align_y(iced::Center),
        )
        .spacing(14),
    )
    .width(DIALOG_W)
    .padding(CONFIRM_PAD)
    .style(theme::modal_panel);
    modal(
        panel,
        Placement::Center,
        Backdrop::Dim(Some(Message::Plugin(PluginMsg::ConfirmDismissed))),
    )
}

/// The line of text a command asks for before it runs.
pub(crate) fn plugin_prompt_modal(prompt: &Prompt) -> Element<'_, Message> {
    super::chrome::prompt_modal(super::chrome::Prompt {
        title: prompt.title.clone(),
        question: Some(&prompt.asks),
        placeholder: "",
        value: &prompt.text,
        input_id: plugin_prompt_id(),
        on_input: |v| Message::Plugin(PluginMsg::PromptEdit(v)),
        submit: Message::Plugin(PluginMsg::PromptRun),
        submit_label: tr!("Run"),
        cancel: Message::Plugin(PluginMsg::PromptCancel),
        remove: None,
        needs_value: true,
    })
}

/// One installed plugin, in Settings: its name and what it is, what it may
/// do, a switch, and Remove; its log's last lines under it.
fn installed_row<'a>(app: &'a App, plugin: &'a Installed) -> Element<'a, Message> {
    let readable = app.plugins.list_error.is_none();
    let id = plugin.id.clone();
    let name = plugin.name();
    let mut item = column![
        row![
            column![
                text(format!(
                    "{} {}",
                    plugin.name(),
                    plugin.manifest.plugin.version
                ))
                .size(ts::BASE)
                .color(theme::fg()),
                text(plugin.description())
                    .size(ts::BODY)
                    .color(theme::fg_muted()),
            ]
            .extend(label_line(permission_labels(plugin.record.granted())))
            .spacing(3)
            .width(Fill),
        ]
        // The registry lists a later version of it.
        .extend(app.plugins.update_of(plugin).map(|listing| get_button(
            app,
            listing,
            Offer::Update
        )),)
        .extend([
            // What may be set of it and what it adds, on a page of its own.
            settings_button(
                &name,
                readable.then(|| Message::Plugin(PluginMsg::OpenPage(id.clone()))),
            ),
            {
                // Heard by its plugin's name: "turn off TODO count". Not
                // while the list cannot be read: changing it fails the same
                // way, as the note at the top says.
                if readable {
                    super::heard::switch(&name, plugin.record.enabled, |on| {
                        Message::Plugin(PluginMsg::SetEnabled(id.clone(), on))
                    });
                }
                form::switch(
                    plugin.record.enabled,
                    Message::Plugin(PluginMsg::SetEnabled(id.clone(), !plugin.record.enabled)),
                )
                .on_press_maybe(readable.then(|| {
                    Message::Plugin(PluginMsg::SetEnabled(id.clone(), !plugin.record.enabled))
                }))
                .into()
            },
            form::action_to(
                tr!("Remove"),
                &name,
                readable.then(|| Message::Plugin(PluginMsg::AskRemove(id.clone())))
            )
            .into(),
        ])
        .spacing(12)
        .align_y(iced::Center),
    ]
    .spacing(6);
    if app.plugins.update_of(plugin).is_some() {
        item = item.extend(refused_line(app, &plugin.id, Offer::Update));
    }
    if let Some(log) = app.plugins.log.get(&plugin.id).filter(|l| !l.is_empty()) {
        // Its last lines, or all it kept on asking: five lines of up to two
        // hundred were all that could be read here.
        let open = app.plugins.log_open.contains(&plugin.id);
        let shown = if open {
            log.len()
        } else {
            LOG_LINES.min(log.len())
        };
        // All of it, as far as it was kept: said where it begins.
        let dropped = app
            .plugins
            .log_dropped
            .get(&plugin.id)
            .filter(|_| open)
            .map(|n| -> Element<'_, Message> {
                text(trn!(
                    "1 earlier line was discarded",
                    "{n} earlier lines were discarded",
                    *n
                ))
                .size(ts::SMALL)
                .color(theme::dim())
                .into()
            });
        let last: Vec<Element<'_, Message>> = dropped
            .into_iter()
            .chain(log.iter().skip(log.len() - shown).map(|(level, line)| {
                text(line.clone())
                    .size(ts::SMALL)
                    .font(crate::fonts::CODE)
                    .color(match level {
                        Level::Info => theme::dim(),
                        other => level_color(*other),
                    })
                    .into()
            }))
            .collect();
        item = item.push(
            container(Column::with_children(last).spacing(2))
                .padding([6, 10])
                .width(Fill)
                .style(theme::editor),
        );
        // Not working: what fixes it. Its source is the agents' to change
        // (a plugin is made by an agent): its log, copied for one, or put
        // to Clew's own in Ask with a request to fix it.
        let failing = app.plugins.failing(&plugin.id);
        let mut actions = row![space().width(Fill)].spacing(8).align_y(iced::Center);
        if log.len() > LOG_LINES {
            let toggle = match open {
                true => tr!("Show Less"),
                false => tr!("Show All"),
            };
            actions = actions.push(form::action_to(
                toggle,
                &name,
                Some(Message::Plugin(PluginMsg::ToggleLog(id.clone()))),
            ));
        }
        // Its log to give whoever fixes it, whenever there is one: a plugin
        // that ran and answered wrongly had no way to pass it on.
        actions = actions.push(form::action_to(
            tr!("Copy Log"),
            &name,
            Some(Message::Plugin(PluginMsg::CopyLog(id.clone()))),
        ));
        if failing && plugin.has_source {
            actions = actions.push(form::action_to(
                tr!("Ask to Fix It"),
                &name,
                Some(Message::Plugin(PluginMsg::AskToFix(id.clone()))),
            ));
        }
        item = item.push(actions);
    }
    // Its copy changed on disk: what does it, and nothing that would not.
    if app.plugins.damaged.contains(&plugin.id) {
        item = item.push(
            row![
                text(tr!("Missing or Changed on Disk"))
                    .size(ts::SMALL)
                    .color(theme::warning()),
                super::toolbar::info_tip(crate::i18n::lookup(clew_plugin::store::CHANGED)),
            ]
            .spacing(4)
            .align_y(iced::Center),
        );
    }
    form::row_of(item)
}

/// The button that opens plugin `name`'s own page: its icon, named by its
/// tip.
fn settings_button<'a>(name: &str, open: Option<Message>) -> Element<'a, Message> {
    let label = tr!("Settings");
    let icon = match open {
        Some(_) => glyph::icon(Glyph::Settings, theme::fg_muted(), 15.0),
        None => glyph::icon_faded(
            Glyph::Settings,
            theme::fg_muted(),
            15.0,
            super::toolbar::DISABLED_OPACITY,
        ),
    };
    let button = button(container(icon).center(Fill))
        .style(theme::icon_button(false))
        .padding(0)
        .width(24)
        .height(24)
        .on_press_maybe(open.map(|open| super::heard::said_to(label, name, open)));
    super::toolbar::chrome_tip(button, label, None)
}

/// A choice a setting offers, as its picker lists it.
#[derive(Debug, Clone, PartialEq)]
struct Offered {
    id: String,
    title: String,
}

impl std::fmt::Display for Offered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.title)
    }
}

/// What a number `setting` takes, said where what is typed is not it.
fn number_words(setting: &Setting) -> String {
    match (setting.min, setting.max) {
        (Some(min), Some(max)) => tr!("{min} to {max}", min = min, max = max),
        (Some(min), None) => tr!("{min} or more", min = min),
        (None, Some(max)) => tr!("{max} or less", max = max),
        (None, None) => tr!("A whole number").to_string(),
    }
}

/// One setting of `plugin`, with the control its kind has: each as its
/// author named it, set at the row's right as Clew's own are.
fn setting_row<'a>(
    plugin: &'a Installed,
    page: &'a Page,
    setting: &'a Setting,
) -> Element<'a, Message> {
    let lang = crate::i18n::current().code();
    let title = setting.title_in(lang);
    let info = Some(setting.description_in(lang))
        .filter(|d| !d.is_empty())
        .map(str::to_string);
    let id = setting.id.clone();
    let set = move |value| Message::Plugin(PluginMsg::SetSetting(id.clone(), value));
    match plugin.set_to(setting) {
        SettingValue::Switch(on) => {
            let flip = set(SettingValue::Switch(!on));
            super::heard::switch(title, on, move |on| set(SettingValue::Switch(on)));
            form::item_full(title, info, None, false, form::switch(on, flip))
        }
        SettingValue::Text(chosen) if setting.kind == SettingKind::Choice => {
            let offered: Vec<Offered> = setting
                .choices
                .iter()
                .map(|c| Offered {
                    id: c.id.clone(),
                    title: c.title_in(lang).to_string(),
                })
                .collect();
            let chosen = offered.iter().find(|o| o.id == chosen).cloned();
            let pick = form::pick(title, offered, chosen, move |o: Offered| {
                set(SettingValue::Text(o.id))
            });
            form::item_full(title, info, None, false, pick)
        }
        kept => {
            let words = |value: SettingValue| match value {
                SettingValue::Number(n) => n.to_string(),
                SettingValue::Text(words) => words,
                SettingValue::Switch(_) => String::new(),
            };
            let typed = page.typed.get(&setting.id).cloned();
            let wrong = typed
                .as_deref()
                .filter(|typed| typed_value(setting, typed).is_none())
                .map(|_| match setting.kind {
                    SettingKind::Number => number_words(setting),
                    _ => tr!(
                        "{n} characters at most",
                        n = clew_plugin::manifest::MAX_SETTING_TEXT
                    ),
                });
            let id = setting.id.clone();
            // Emptied, it is the default again, which its hint then shows.
            let field = form::input(&words(setting.initial()), &typed.unwrap_or(words(kept)))
                .on_input(move |v| Message::Plugin(PluginMsg::EditField(id.clone(), v)))
                .on_submit(Message::Plugin(PluginMsg::KeepFields))
                .style(match wrong {
                    Some(_) => theme::input_marked,
                    None => theme::input,
                })
                .width(form::PICK_W);
            form::item_full(title, info, wrong.clone(), wrong.is_some(), field)
        }
    }
}

/// Settings → Plugins, one plugin's own page: what its `plugin.toml` lets
/// the user set, for one from the registry whether Clew keeps it up to
/// date, then what its install card said of it. The list named every
/// command of every plugin on its row, a wall of grey words.
pub(crate) fn plugin_page_settings<'a>(
    app: &'a App,
    plugin: &'a Installed,
    page: &'a Page,
) -> Element<'a, Message> {
    let mut groups: Vec<Element<'_, Message>> = Vec::new();
    if !plugin.manifest.settings.is_empty() {
        let rows = plugin
            .manifest
            .settings
            .iter()
            .map(|s| setting_row(plugin, page, s))
            .collect();
        groups.push(form::group("", None, None, rows));
    }
    if plugin.listed() {
        let name = tr!("Update Automatically");
        let on = plugin.record.auto_update;
        let id = plugin.id.clone();
        let set = move |on| Message::Plugin(PluginMsg::SetAutoUpdate(id.clone(), on));
        let flip = set(!on);
        super::heard::switch(name, on, set);
        groups.push(form::group(
            "",
            None,
            None,
            vec![form::item_info(
                name,
                tr!("Clew asks you first if a new version wants to do more than this one."),
                None,
                form::switch(on, flip),
            )],
        ));
    }
    let manifest = &plugin.manifest;
    let keys: Vec<Option<String>> = manifest
        .commands
        .iter()
        .map(|c| app.plugin_chord(&plugin.id, &c.id).map(|c| c.caps()))
        .collect();
    let granted = plugin.record.granted();
    let may = permission_labels(granted);
    let may = match may.is_empty() {
        true => text(tr!("None")).size(ts::BASE).color(theme::dim()).into(),
        false => fact_words(may.join(", ")),
    };
    let mut facts = vec![fact(tr!("Permissions"), Some(limits(granted)), may)];
    facts.push(origin_fact(&plugin.record.origin));
    let version = fact_words(manifest.plugin.version.clone());
    facts.push(fact(tr!("Version"), None, version));
    facts.extend(adds_facts(manifest, &keys));
    groups.push(form::group("", None, None, facts));
    if let Some(why) = &app.plugins.failure {
        groups.push(form::note(why.clone()).color(theme::danger()).into());
    }
    form::page(groups)
}

/// The room for the mark beside an Install or Update button.
const GET_MARK_W: f32 = 20.0;

/// The button that installs or updates `listing`, and while its file is
/// on its way the app's busy mark before it, once that has lasted.
fn get_button<'a>(app: &App, listing: &Listing, offer: Offer) -> Element<'a, Message> {
    let name = listing.name_in(crate::i18n::current().code());
    let label = match offer {
        Offer::Install | Offer::Taken | Offer::NeedsNewerClew => tr!("Install"),
        Offer::Update => tr!("Update"),
        Offer::Installed => tr!("Installed"),
    };
    let live = matches!(offer, Offer::Install | Offer::Update) && app.plugins.list_error.is_none();
    let button = form::action_to(
        label,
        name,
        live.then(|| Message::Plugin(PluginMsg::GetListed(listing.id.clone()))),
    );
    let mark: Element<'a, Message> = match app.plugins.registry.getting.contains(&listing.id) {
        true => super::late::working(&listing.id),
        false => space().into(),
    };
    // Its room is kept while there is no mark: the words beside it would
    // wrap anew at the press.
    row![container(mark).center_x(GET_MARK_W), button]
        .spacing(6)
        .align_y(iced::Center)
        .into()
}

/// Why the listed plugin `id` was not installed or updated (`offer`), if it
/// was asked for and its file not taken.
fn refused_line<'a>(app: &App, id: &str, offer: Offer) -> Option<Element<'a, Message>> {
    let why = app.plugins.registry.refused.get(id)?;
    let said = match offer {
        Offer::Update => tr!("It could not be updated: {reason}", reason = why.clone()),
        _ => tr!("It could not be installed: {reason}", reason = why.clone()),
    };
    Some(form::note(said).color(theme::danger()).into())
}

/// A plugin the registry lists: what it is, what it may do, where its
/// source is, and the button that installs it.
fn listed_row<'a>(app: &'a App, listing: &'a Listing) -> Element<'a, Message> {
    let lang = crate::i18n::current().code();
    let offer = app.plugins.offer_of(listing);
    let mut labels = permission_labels(listing.needs());
    match offer {
        Offer::NeedsNewerClew => labels.push(tr!("Needs a Newer Clew")),
        Offer::Taken => labels.push(tr!("ID in Use")),
        _ => {}
    }
    let item = column![
        row![
            column![
                text(format!("{} {}", listing.name_in(lang), listing.version))
                    .size(ts::BASE)
                    .color(theme::fg()),
                text(listing.description_in(lang).to_string())
                    .size(ts::BODY)
                    .color(theme::fg_muted()),
                source_link(listing.source(), listing.repo.clone(), ts::SMALL),
            ]
            .extend(label_line(labels))
            .spacing(3)
            .width(Fill),
            get_button(app, listing, offer),
        ]
        .spacing(12)
        .align_y(iced::Center),
    ]
    .spacing(6)
    .extend(refused_line(app, &listing.id, offer));
    form::row_of(item)
}

/// Settings → Plugins: the plugins the registry lists, those with `words`.
/// `None` where a search found none of them.
fn registry_group<'a>(app: &'a App, words: &[String]) -> Option<Element<'a, Message>> {
    let registry = &app.plugins.registry;
    let lang = crate::i18n::current().code();
    let rows = match (&registry.listed, &registry.failed) {
        (Some(listed), _) => {
            let rows: Vec<Element<'_, Message>> = listed
                .iter()
                .filter(|l| l.has_words(words, lang))
                .map(|l| listed_row(app, l))
                .collect();
            if rows.is_empty() && !words.is_empty() {
                return None;
            }
            form::or_none(rows)
        }
        // Searched too: what is looked for may be in the list that is not
        // there, and "No Matches" would say it is not.
        (None, Some(why)) if !registry.reading => vec![form::plain(
            row![
                container(
                    form::note(tr!("Couldn't be read: {reason}", reason = why.clone()))
                        .color(theme::danger())
                )
                .width(Fill),
                form::action(
                    tr!("Try Again"),
                    Some(Message::Plugin(PluginMsg::ReadRegistry)),
                ),
            ]
            .spacing(16)
            .align_y(iced::Center),
        )],
        (None, _) => vec![form::plain(
            container(super::late::working("plugin registry")).center_x(Fill),
        )],
    };
    Some(form::group(
        tr!("Plugin Registry"),
        Some(
            tr!("Plugins other people made and shared. Clew shows what each one may do before you install it.")
                .into(),
        ),
        None,
        rows,
    ))
}

/// Why plugins cannot be built here, in the reader's words.
pub(crate) fn missing_words(why: &clew_plugin::toolchain::Why) -> String {
    use clew_plugin::toolchain::Why;
    match why {
        Why::NoRust => tr!("Rust is not installed on this computer.").into(),
        Why::NoDefault(_) => tr!("rustup is installed, but has no default Rust.").into(),
        Why::NoTarget(version) => tr!(
            "Rust {version} is installed, but without the WebAssembly target that plugins are built for.",
            version = version.clone()
        ),
        Why::TooOld(version) => tr!(
            "Rust {version} is installed, but building plugins needs Rust {needed} or later.",
            version = version.clone(),
            needed = format!(
                "{}.{}",
                clew_plugin::build::MIN_RUST.0,
                clew_plugin::build::MIN_RUST.1
            )
        ),
        Why::OwnBroken(_) => tr!("Clew's own Rust does not work.").into(),
        Why::Other(why) => tr!("Rust could not be checked: {reason}", reason = why.clone()),
    }
}

/// [`missing_words`] on the row named Rust, as a fact of it.
fn missing_label(why: &clew_plugin::toolchain::Why) -> String {
    use clew_plugin::toolchain::Why;
    match why {
        Why::NoRust => tr!("Not Installed").into(),
        Why::NoDefault(_) => tr!("No Default Version").into(),
        Why::NoTarget(version) => tr!(
            "{version}, without the WebAssembly target",
            version = version.clone()
        ),
        Why::TooOld(version) => tr!(
            "{version}, needs {needed} or later",
            version = version.clone(),
            needed = format!(
                "{}.{}",
                clew_plugin::build::MIN_RUST.0,
                clew_plugin::build::MIN_RUST.1
            )
        ),
        Why::OwnBroken(_) => tr!("Not Working").into(),
        Why::Other(why) => tr!("Couldn't be checked: {reason}", reason = why.clone()),
    }
}

/// What Clew offers to do where plugins cannot be built: the button that
/// does it, if it can, what that runs or downloads (behind the row's ⓘ),
/// and how much it downloads.
pub(crate) fn setup_offer(
    missing: &clew_plugin::toolchain::Missing,
) -> (Option<&'static str>, &'static str, &'static str) {
    use clew_plugin::toolchain::Setup;
    // Too old, and rustup's: updating it is the lighter way. A
    // package manager's Rust has no `rustup update` to suggest.
    let too_old = missing.rustup && matches!(missing.why, clew_plugin::toolchain::Why::TooOld(_));
    // rustup with no default Rust: one command chooses one.
    let no_default =
        missing.rustup && matches!(missing.why, clew_plugin::toolchain::Why::NoDefault(_));
    match &missing.setup {
        Some(Setup::AddTarget { .. }) => (
            Some(tr!("Add the WebAssembly Target")),
            tr!("Runs “rustup target add wasm32-wasip2” (about 100 MB)."),
            tr!("100 MB"),
        ),
        // Their own Rust, updated, is the lighter way: said first.
        Some(Setup::Install) if too_old => (
            Some(tr!("Install Rust for Clew")),
            tr!("Run “rustup update”, or install a separate Rust for Clew (about 700 MB)."),
            tr!("700 MB"),
        ),
        Some(Setup::Install) if no_default => (
            Some(tr!("Install Rust for Clew")),
            tr!("Run “rustup default stable”, or install a separate Rust for Clew (about 700 MB)."),
            tr!("700 MB"),
        ),
        Some(Setup::Install) => (
            Some(tr!("Install Rust for Clew")),
            tr!("Downloads Rust from rust-lang.org into Clew's own folder (about 700 MB)."),
            tr!("700 MB"),
        ),
        None => (
            None,
            tr!("Install Rust from rustup.rs, then check again."),
            "",
        ),
    }
}

/// Settings → Plugins: whether plugins can be built here, and the one
/// step that makes it so.
fn building_group(app: &App) -> Element<'_, Message> {
    use crate::app::plugins::Building;
    use clew_plugin::toolchain::Stage;
    let none = || -> Element<'_, Message> { space().width(0).into() };
    let mut rows: Vec<Element<'_, Message>> = Vec::new();
    match &app.plugins.building {
        // Being looked for: the app's busy mark, once the look has lasted —
        // "Checking…" came and went under the name each time the page opened.
        Building::Unknown | Building::Checking => {
            rows.push(form::item(tr!("Rust"), None, super::late::working("rust")));
        }
        Building::Removing => {
            rows.push(form::item(
                tr!("Rust"),
                Some(tr!("Removing Clew's own Rust…").into()),
                none(),
            ));
        }
        // Nothing to press: the row looks again by itself when it is done.
        Building::Elsewhere => {
            rows.push(form::item(
                tr!("Rust"),
                Some(tr!("Busy in Another Window").into()),
                none(),
            ));
        }
        Building::Ready { version, .. } => {
            rows.push(form::item(tr!("Rust"), Some(version.clone()), none()));
        }
        Building::Missing(missing) => {
            let (action, about, size) = setup_offer(missing);
            // Check again always: what Clew offers to do, the user may do
            // outside it (`rustup target add`, as the agent says), and
            // only leaving the page and coming back looked again. Its icon,
            // named by its tip, as every refresh beside what it refreshes
            // is: while it looks, the row says "Checking…" in its place.
            let check = super::toolbar::icon_action(
                crate::glyph::Glyph::Refresh,
                tr!("Check Again"),
                Some(Message::Plugin(PluginMsg::CheckToolchain)),
            );
            let control: Element<'_, Message> = match action {
                // What a press would download, before it.
                Some(action) => row![
                    chip(size.to_string()),
                    check,
                    form::primary(action, Some(Message::Plugin(PluginMsg::SetUpToolchain))),
                ]
                .spacing(8)
                .align_y(iced::Center)
                .into(),
                None => check,
            };
            // Not having Rust (or a recent enough one) is no fault: those
            // who only install plugins never need it. Red is for a Rust
            // that is there and does not work.
            let fault = matches!(
                missing.why,
                clew_plugin::toolchain::Why::OwnBroken(_) | clew_plugin::toolchain::Why::Other(_)
            );
            rows.push(form::item_full(
                tr!("Rust"),
                Some(about.into()),
                Some(missing_label(&missing.why)),
                fault,
                control,
            ));
        }
        Building::SettingUp { stage, .. } => {
            let said = match stage {
                Stage::Downloading => tr!("Downloading Rust's installer…"),
                Stage::Installing => tr!("Installing Rust…"),
                Stage::AddingTarget => tr!("Adding the WebAssembly target…"),
            };
            // Adding the target runs to its end (`CancelToolchainSetup`).
            let cancel: Element<'_, Message> = if *stage == Stage::AddingTarget {
                none()
            } else {
                form::action(
                    tr!("Cancel"),
                    Some(Message::Plugin(PluginMsg::CancelToolchainSetup)),
                )
                .into()
            };
            rows.push(form::item(tr!("Rust"), Some(said.into()), cancel));
        }
    }
    if let Some(why) = &app.plugins.removal_failure {
        rows.push(form::row_of(
            form::note(tr!(
                "Clew's own Rust could not be removed: {reason}",
                reason = why.clone()
            ))
            .color(theme::danger()),
        ));
    }
    if let Some(why) = &app.plugins.setup_failure {
        rows.push(form::row_of(
            form::note(tr!(
                "Setting up Rust did not work: {reason}",
                reason = why.clone()
            ))
            .color(theme::danger()),
        ));
    }
    // Clew's own Rust, removable while nothing is being set up.
    if app.plugins.own_rust
        && !matches!(
            app.plugins.building,
            Building::SettingUp { .. }
                | Building::Checking
                | Building::Removing
                | Building::Elsewhere
        )
    {
        let said = match &app.plugins.building {
            Building::Ready { own: true, .. } => tr!("700 MB"),
            Building::Ready { own: false, .. } => tr!("700 MB, not in use"),
            _ => tr!("700 MB, not working"),
        };
        rows.push(form::item(
            tr!("Clew's Own Rust"),
            Some(said.into()),
            form::action_to(
                tr!("Remove"),
                tr!("Clew's Own Rust"),
                Some(Message::Plugin(PluginMsg::AskRemoveOwnRust)),
            ),
        ));
    }
    form::group(
        tr!("Building Plugins"),
        Some(tr!("Building a plugin needs Rust. Installed plugins run without it.").into()),
        None,
        rows,
    )
}

/// Settings → Plugins.
pub(crate) fn plugins_settings(app: &App) -> Element<'_, Message> {
    // Installing changes the list: not while it cannot be read (the note
    // below says why), where it failed with the same reason again.
    let install = form::action(
        tr!("Install from a File…"),
        app.plugins
            .list_error
            .is_none()
            .then_some(Message::Plugin(PluginMsg::InstallFromFile)),
    );
    // One search of them all, installed or listed, over both lists.
    let query = &app.plugins.registry.query;
    super::heard::field(query, |v| Message::Plugin(PluginMsg::Search(v)));
    let words = super::sidebar::search_words(query);
    let search = super::sidebar::search_box(
        tr!("Search Plugins"),
        query,
        None,
        |v| Message::Plugin(PluginMsg::Search(v)),
        None,
        Message::Plugin(PluginMsg::SearchEscaped),
        None,
    );
    let mut groups: Vec<Element<'_, Message>> = vec![search];
    // Its list unreadable: said, with where — not shown as no plugins, and
    // not offered as a first one to make.
    if let Some(why) = &app.plugins.list_error {
        // Nothing read before it (as the window opened): nothing to show.
        let said = tr!(
            "Couldn't read the plugin list: {reason}",
            reason = why.clone()
        );
        groups.push(form::note(said).color(theme::danger()).into());
    }
    // What a plugin is, how to get one and what it may do, behind the ⓘ:
    // a paragraph over the list and another under the page said it to
    // every reader each time. Installing from a file beside the title, as
    // what acts on a whole group is.
    let about = tr!(
        "Ask your agent to make one. A plugin does only what you allow when you install it, and can't reach the network or your keys."
    );
    let found_installed;
    {
        let rows: Vec<Element<'_, Message>> = app
            .plugins
            .installed
            .iter()
            .filter(|p| p.has_words(&words))
            .map(|p| {
                container(installed_row(app, p))
                    .id(plugin_settings_row_id(&p.id))
                    .into()
            })
            // Those this Clew cannot read: said, and removable — not
            // gone from the list while still installed.
            // Named as much as its manifest reads; what is wrong with it
            // is in the log, as the reader can do nothing with a
            // parser's words.
            .chain(
                app.plugins
                    .unreadable
                    .iter()
                    .filter(|(id, name)| {
                        let said = format!("{id}\n{name}").to_lowercase();
                        words.iter().all(|word| said.contains(word.as_str()))
                    })
                    .map(|(id, name)| {
                        // With its id: an installed plugin may have its name.
                        let name = match name == id {
                            true => id.clone(),
                            false => format!("{name} ({id})"),
                        };
                        form::item_saying(
                            name.clone(),
                            Some(tr!("Can't be read by this version of Clew").to_string()),
                            true,
                            form::action_to(
                                tr!("Remove"),
                                &name,
                                app.plugins
                                    .list_error
                                    .is_none()
                                    .then(|| Message::Plugin(PluginMsg::AskRemove(id.clone()))),
                            ),
                        )
                    }),
            )
            .collect();
        found_installed = !rows.is_empty();
        // Searched, a list with none of what was searched for goes.
        if words.is_empty() || found_installed {
            groups.push(form::group(
                tr!("Installed"),
                Some(about.to_string()),
                Some(install.into()),
                // Unread, its list is not said to be empty.
                if app.plugins.list_error.is_some() {
                    rows
                } else {
                    form::or_none(rows)
                },
            ));
        }
    }
    if let Some(why) = &app.plugins.failure {
        groups.push(form::note(why.clone()).color(theme::danger()).into());
    }
    let before = groups.len();
    groups.extend(registry_group(app, &words));
    // Building plugins is not of the plugins searched.
    if words.is_empty() {
        groups.push(
            container(building_group(app))
                .id(plugin_settings_spot_id(
                    &crate::app::plugins::SettingsSpot::Rust,
                ))
                .into(),
        );
    } else if groups.len() == before && !found_installed {
        groups.push(form::no_matches());
    }
    form::page(groups)
}
