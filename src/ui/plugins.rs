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

use crate::app::plugins::{Confirm, Installed, PendingInstall, PluginMsg, PluginPage, Prompt};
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

/// What the permissions `bits` let a plugin do, in one line of the
/// reader's words (Settings → Plugins).
pub(crate) fn permission_line(bits: u8) -> String {
    let read = bits & clew_rules::plugin::READ != 0;
    let git = bits & clew_rules::plugin::GIT != 0;
    match (read, git) {
        (true, true) => tr!("Reads the open project's files and history"),
        (true, false) => tr!("Reads the open project's files"),
        (false, true) => tr!("Reads the open project's history"),
        // What every command is given, said as the card says it: "Reads
        // none of your files" left out the file and text it is run on.
        (false, false) => tr!("Only the file, line and selected text it's run on"),
    }
    .to_string()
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
        line = line.push(
            container(
                text(tag)
                    .size(ts::CAPTION)
                    .color(theme::fg_muted())
                    .wrapping(Wrapping::None),
            )
            .padding(theme::chip_pad(6.0))
            .style(theme::chip),
        );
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

/// Where a plugin waiting to be installed came from, as the card says it.
fn origin_words(origin: &Origin) -> String {
    match origin {
        Origin::Ask => tr!("Made by the agent in Ask").to_string(),
        // An agent that gave no name, said in the reader's words.
        Origin::Agent(name) if name.trim().is_empty() => tr!("Made by an agent").to_string(),
        Origin::Agent(name) => tr!("Made by {agent}", agent = name.clone()),
        Origin::File(path) => tr!("From the file {path}", path = path.clone()),
    }
}

/// Ask whether to install a plugin: what it is, what it adds, what it may
/// do — new permissions marked — and where it came from.
pub(crate) fn plugin_install_modal<'a>(
    pending: &'a PendingInstall,
    number: u64,
    waiting: usize,
    asked: impl Into<crate::ui::placed::Asked>,
    keys: &[Option<String>],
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
    // An older version in place of the one installed is no update.
    let older = pending.previous.as_ref().is_some_and(|p| {
        clew_plugin::manifest::version_order(&manifest.plugin.version, &p.manifest.plugin.version)
            == std::cmp::Ordering::Less
    });
    // Another plugin under the same id: said as what it replaces, by name,
    // not as an update of a plugin it does not name.
    // Its name only translated anew is the same plugin, updated.
    let renamed = pending
        .previous
        .as_ref()
        .filter(|p| p.manifest.plugin.name != manifest.plugin.name)
        .map(|p| p.manifest.name_in(lang).to_string())
        .filter(|old| *old != name);
    let title = match &pending.previous {
        Some(_) if again => tr!("Install “{plugin}” again?", plugin = name.clone()),
        Some(_) if renamed.is_some() => tr!(
            "Replace “{old}” with “{plugin}”?",
            old = renamed.clone().unwrap_or_default(),
            plugin = name.clone()
        ),
        Some(_) if older => tr!(
            "Replace “{plugin}” with version {version}?",
            plugin = name.clone(),
            version = manifest.plugin.version.clone()
        ),
        Some(previous) if previous.manifest.plugin.version != manifest.plugin.version => tr!(
            "Update “{plugin}” to version {version}?",
            plugin = name.clone(),
            version = manifest.plugin.version.clone()
        ),
        Some(_) => tr!("Update “{plugin}”?", plugin = name.clone()),
        // In place of one this Clew cannot read: replaced, as an older
        // version replaces a newer one — not installed as if new.
        None => match &pending.unreadable {
            Some(old) if *old != name && *old != manifest.plugin.name => tr!(
                "Replace “{old}” with “{plugin}”?",
                old = old.clone(),
                plugin = name.clone()
            ),
            Some(_) => tr!(
                "Replace “{plugin}” with version {version}?",
                plugin = name.clone(),
                version = manifest.plugin.version.clone()
            ),
            None => tr!("Install “{plugin}”?", plugin = name.clone()),
        },
    };
    // Each thing it adds, and the keys a command would have (`keys`, one
    // for each command: what it asks for, where that is free here).
    let mut adds: Vec<(String, Option<String>)> = manifest
        .commands
        .iter()
        .enumerate()
        .map(|(at, c)| {
            let title = crate::app::plugins::command_title(c);
            // Where it is found: one of the code's menu was looked for in
            // the palette only, and its menu entry came as a surprise —
            // as a button on the tool strip would.
            let code = c.place == clew_plugin::manifest::Place::Code;
            let said = match (c.icon.is_some(), code) {
                (true, true) => tr!(
                    "A command, also on the tool strip and in the code's right-click menu: {title}",
                    title = title
                ),
                (true, false) => {
                    tr!("A command, also on the tool strip: {title}", title = title)
                }
                (false, true) => tr!(
                    "A command, also in the code's right-click menu: {title}",
                    title = title
                ),
                (false, false) => tr!("A command: {title}", title = title),
            };
            (said, keys.get(at).cloned().flatten())
        })
        .collect();
    adds.extend(manifest.views.iter().map(|v| {
        (
            tr!(
                "A sidebar view: {title}",
                title = crate::app::plugins::view_title(v)
            ),
            None,
        )
    }));
    adds.extend(manifest.graphs.iter().map(|g| {
        (
            tr!(
                "A project graph: {title}",
                title = g.title_in(lang).to_string()
            ),
            None,
        )
    }));
    let new = pending.new_permissions();
    let mut can: Vec<Element<'_, Message>> = Vec::new();
    for (bit, words) in [
        (
            clew_rules::plugin::READ,
            tr!("Read the open project's files"),
        ),
        (
            clew_rules::plugin::GIT,
            tr!("Read the open project's history"),
        ),
    ] {
        if pending.inspected.needs & bit == 0 {
            continue;
        }
        let mut line = row![text(format!("• {words}")).size(ts::BASE).color(theme::fg())]
            .spacing(8)
            .align_y(iced::Center);
        if pending.previous.is_some() && new & bit != 0 {
            line = line.push(
                // Its own words: "New" is the catalogs' "create new".
                container(
                    text(tr!("Newly requested"))
                        .size(ts::CAPTION)
                        .color(theme::warning()),
                )
                .padding(theme::chip_pad(6.0))
                .style(theme::chip),
            );
        }
        can.push(line.into());
    }
    if can.is_empty() {
        can.push(
            text(format!(
                "• {}",
                tr!("Only the file, line and selected text it's run on")
            ))
            .size(ts::BASE)
            .color(theme::fg())
            .into(),
        );
    }
    let section = |heading: String| text(heading).size(ts::SMALL).color(theme::dim());
    // An update's answers say so, as its title does.
    let (decline, accept) = match pending.previous {
        Some(_) if again => (tr!("Don't Install"), tr!("Install Again")),
        Some(_) if older || renamed.is_some() => (tr!("Don't Replace"), tr!("Replace")),
        Some(_) => (tr!("Don't Update"), tr!("Update")),
        None if pending.unreadable.is_some() => (tr!("Don't Replace"), tr!("Replace")),
        None => (tr!("Don't Install"), tr!("Install")),
    };
    let panel = container(
        column![
            text(title).size(ts::TITLE).color(theme::fg()),
            text(manifest.description_in(lang).to_string())
                .size(ts::BASE)
                .color(theme::fg()),
        ]
        // Turned off, it is turned on by this: said, not found out later
        // in the palette.
        .extend(
            pending
                .previous
                .as_ref()
                .filter(|p| !p.record.enabled)
                .map(|_| {
                    text(tr!("It's turned off now. This turns it back on."))
                        .size(ts::BODY)
                        .color(theme::warning())
                        .into()
                }),
        )
        .push(
            column![section(tr!("What It Adds").to_string())]
                .extend(adds.into_iter().map(|(a, keys)| {
                    let said = text(format!("• {a}")).size(ts::BASE).color(theme::fg());
                    // Its keys after its name, as caps.
                    match keys {
                        Some(keys) => row![said, super::toolbar::row_keycap(keys)]
                            .spacing(8)
                            .align_y(iced::Center)
                            .into(),
                        None => said.into(),
                    }
                }))
                .spacing(4),
        )
        .push(
            column![section(tr!("What It May Do").to_string())]
                .extend(can)
                .spacing(4),
        )
        .push(
            text(tr!(
                "It can never reach the network, other files, programs or your keys."
            ))
            .size(ts::BODY)
            .color(theme::dim()),
        )
        // Who made it, and which version: apart, as "Made by Claude
        // Code, version 0.1.0" read as Claude Code's version.
        .push(
            row![
                text(origin_words(&pending.origin))
                    .size(ts::SMALL)
                    .color(theme::dim()),
                text(tr!(
                    "Version {version}",
                    version = manifest.plugin.version.clone()
                ))
                .size(ts::SMALL)
                .color(theme::dim()),
            ]
            .spacing(16),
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
        .spacing(14),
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
    let detail = text(confirm.detail.clone()).size(ts::BODY);
    let detail: Element<'_, Message> =
        if matches!(confirm.then, crate::app::plugins::Then::OpenLink(_)) {
            // Why it is asked, then the address: a long one breaks
            // anywhere, so all of it is seen.
            column![
            text(tr!(
                "A plugin wrote this link. Opening it sends anything in the address to that site."
            ))
            .size(ts::BODY)
            .color(theme::dim()),
            container(
                detail
                    .font(crate::fonts::CODE)
                    .color(theme::fg())
                    .wrapping(Wrapping::WordOrGlyph),
            )
            .padding([8, 10])
            .width(Fill)
            .style(theme::trough),
        ]
            .spacing(8)
            .into()
        } else {
            detail.color(theme::dim()).into()
        };
    let panel = container(
        column![
            text(confirm.title.clone())
                .size(ts::EMPHASIS)
                .color(theme::fg()),
            detail,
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
        ]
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
    let can = permission_line(plugin.record.granted());
    let lang = crate::i18n::current().code();
    let commands = plugin
        .manifest
        .commands
        .iter()
        .map(crate::app::plugins::command_title)
        .collect::<Vec<_>>()
        .join(", ");
    let graphs = plugin
        .manifest
        .graphs
        .iter()
        .map(|g| g.title_in(lang).to_string())
        .collect::<Vec<_>>()
        .join(", ");
    let views = plugin
        .manifest
        .views
        .iter()
        .map(crate::app::plugins::view_title)
        .collect::<Vec<_>>()
        .join(", ");
    // What it adds, where each is: the palette's commands, the sidebar's
    // views, Project Graphs' graphs. A plugin of graphs only said
    // "Commands:" and nothing.
    let adds = [
        (!commands.is_empty()).then(|| tr!("Commands: {list}", list = commands)),
        (!views.is_empty()).then(|| tr!("Views in the sidebar: {list}", list = views)),
        (!graphs.is_empty()).then(|| tr!("Graphs in Project Graphs: {list}", list = graphs)),
    ];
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
            .extend(
                adds.into_iter()
                    .flatten()
                    .map(|line| text(line).size(ts::SMALL).color(theme::dim()).into()),
            )
            .push(text(can).size(ts::SMALL).color(theme::dim()))
            .spacing(3)
            .width(Fill),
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
            },
            form::action_to(
                tr!("Remove"),
                &name,
                readable.then(|| Message::Plugin(PluginMsg::AskRemove(id.clone())))
            ),
        ]
        .spacing(12)
        .align_y(iced::Center),
    ]
    .spacing(6);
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
        let said = match (failing, plugin.has_source) {
            // With no source here, no agent of Clew's can change it: its
            // log goes to whoever made it.
            (true, true) => tr!("It is not working. An agent can fix it from its log."),
            (true, false) => tr!("It is not working. Send its log to whoever made it."),
            (false, _) => "",
        };
        let mut actions = row![text(said).size(ts::SMALL).color(theme::dim()).width(Fill)]
            .spacing(8)
            .align_y(iced::Center);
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
            text(crate::i18n::lookup(clew_plugin::store::CHANGED).to_string())
                .size(ts::SMALL)
                .color(theme::warning()),
        );
    }
    form::row_of(item)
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

/// Settings → Plugins: whether plugins can be built here, and the one
/// step that makes it so.
fn building_group(app: &App) -> Element<'_, Message> {
    use crate::app::plugins::Building;
    use clew_plugin::toolchain::{Setup, Stage};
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
                Some(tr!("Another Clew window is setting up or removing Rust.").into()),
                none(),
            ));
        }
        Building::Ready { version, own } => {
            let said = match own {
                true => tr!(
                    "Clew's own Rust {version} is ready",
                    version = version.clone()
                ),
                false => tr!("Rust {version} is ready", version = version.clone()),
            };
            rows.push(form::item(tr!("Rust"), Some(said), none()));
        }
        Building::Missing(missing) => {
            // Too old, and rustup's: updating it is the lighter way. A
            // package manager's Rust has no `rustup update` to suggest.
            let too_old =
                missing.rustup && matches!(missing.why, clew_plugin::toolchain::Why::TooOld(_));
            // rustup with no default Rust: one command chooses one.
            let no_default =
                missing.rustup && matches!(missing.why, clew_plugin::toolchain::Why::NoDefault(_));
            let (action, about) = match &missing.setup {
                Some(Setup::AddTarget { .. }) => (
                    Some(tr!("Add the WebAssembly Target")),
                    tr!("Runs “rustup target add wasm32-wasip2” (about 100 MB)."),
                ),
                // Their own Rust, updated, is the lighter way: said first.
                Some(Setup::Install) if too_old => (
                    Some(tr!("Install Rust for Clew")),
                    tr!("Run “rustup update”, or install a separate Rust for Clew (about 700 MB)."),
                ),
                Some(Setup::Install) if no_default => (
                    Some(tr!("Install Rust for Clew")),
                    tr!(
                        "Run “rustup default stable”, or install a separate Rust for Clew (about 700 MB)."
                    ),
                ),
                Some(Setup::Install) => (
                    Some(tr!("Install Rust for Clew")),
                    tr!("Downloads Rust from rust-lang.org into Clew's own folder (about 700 MB)."),
                ),
                None => (None, tr!("Install Rust from rustup.rs, then check again.")),
            };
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
                Some(action) => row![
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
            rows.push(form::item_saying(
                tr!("Rust"),
                Some(missing_words(&missing.why)),
                fault,
                control,
            ));
            rows.push(form::row_of(form::note(about)));
        }
        Building::SettingUp { stage, .. } => {
            let said = match stage {
                Stage::Downloading => tr!("Downloading Rust's installer…"),
                Stage::Installing => {
                    tr!("Installing Rust… This takes a few minutes.")
                }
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
            Building::Ready { own: true, .. } => {
                tr!("About 700 MB. Installed plugins run without it.")
            }
            Building::Ready { own: false, .. } => tr!("Not in use. About 700 MB."),
            _ => tr!("It doesn't work. About 700 MB."),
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
    let mut groups: Vec<Element<'_, Message>> = Vec::new();
    // Its list unreadable: said, with where — not shown as no plugins, and
    // not offered as a first one to make.
    if let Some(why) = &app.plugins.list_error {
        // Nothing read before it (as the window opened): nothing to show.
        let said = tr!(
            "Couldn't read the plugin list, so no plugin runs: {reason}",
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
    {
        let rows: Vec<Element<'_, Message>> = app
            .plugins
            .installed
            .iter()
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
            .chain(app.plugins.unreadable.iter().map(|(id, name)| {
                // With its id: an installed plugin may have its name.
                let name = match name == id {
                    true => id.clone(),
                    false => format!("{name} ({id})"),
                };
                form::item_saying(
                    name.clone(),
                    Some(
                        tr!("Clew can't read this plugin. Update Clew, or remove it.").to_string(),
                    ),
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
            }))
            .collect();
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
    if let Some(why) = &app.plugins.failure {
        groups.push(form::note(why.clone()).color(theme::danger()).into());
    }
    groups.push(
        container(building_group(app))
            .id(plugin_settings_spot_id(
                &crate::app::plugins::SettingsSpot::Rust,
            ))
            .into(),
    );
    form::page(groups)
}
