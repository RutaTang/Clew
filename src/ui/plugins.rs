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

use clew_plugin::runtime::{
    Block, Cell, Chart, Index, Ink, Item, Level, Location, Look, Notice, Stat, Table,
};

use crate::app::plugins::{
    Again, Confirm, Installed, Offer, Page, PendingInstall, PluginMsg, PluginPage, Prompt,
    typed_value,
};
use clew_plugin::manifest::{Setting, SettingKind, SettingValue};
use clew_plugin::registry::Listing;
use clew_plugin::store::Origin;

use super::crumbless::Crumbless;
use super::docs_stats::{on_page_edge, page_frame, page_rows, page_scroll};
use super::headline::{Headline, Wide};

/// The prompt's field, focused as it opens.
pub(crate) fn plugin_prompt_id() -> iced::widget::Id {
    iced::widget::Id::new("plugin-prompt")
}

/// Plugin `id`'s row in Settings → Plugins: what is scrolled to when
/// Settings is opened about it.
pub(crate) fn plugin_settings_row_id(id: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("plugin-settings-row:{id}"))
}

/// The field for the token of the connection `id` of the plugin whose page
/// Settings shows: where the keyboard is put as a command asks for it.
pub(crate) fn plugin_token_id(id: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("plugin-token:{id}"))
}

/// Likewise of the field for where a server of the user's own is.
pub(crate) fn plugin_address_id(id: &str) -> iced::widget::Id {
    iced::widget::Id::from(format!("plugin-address:{id}"))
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
/// list. The network is said by the hosts it may reach there.
pub(crate) fn permission_labels<'a>(
    bits: u8,
    hosts: impl IntoIterator<Item = &'a str>,
) -> Vec<String> {
    let mut labels: Vec<String> = [
        (clew_rules::plugin::READ, tr!("Reads Files")),
        (clew_rules::plugin::GIT, tr!("Reads Git History")),
    ]
    .into_iter()
    .filter(|(bit, _)| bits & bit != 0)
    .map(|(_, label)| label.to_string())
    .collect();
    if bits & clew_rules::plugin::NET != 0 {
        let hosts = hosts.into_iter();
        let reached = hosts.map(|host| match host {
            clew_plugin::manifest::OWN_SERVER => tr!("Connects to Your Own Server").to_string(),
            host => tr!("Connects to {host}", host = host),
        });
        let before = labels.len();
        labels.extend(reached);
        // One listed by a registry that says no more.
        if labels.len() == before {
            labels.push(tr!("Connects to the Internet").into());
        }
    }
    labels
}

/// The hosts `manifest` connects to.
fn hosts(manifest: &clew_plugin::manifest::Manifest) -> impl Iterator<Item = &str> {
    manifest.connections.iter().map(|c| c.host())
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

/// The side of an icon among a row's words.
const ROW_ICON: f32 = 15.0;

/// The icon a plugin names `icon`, in place of `words`, which its tooltip
/// says; in the colour of its `level`.
fn icon_for<'a>(icon: &str, words: &str, level: Option<Level>) -> Element<'a, Message> {
    let color = match level {
        Some(level) => level_ink(level),
        // A dash is for what is not there: no more than that is said.
        None if icon == "minus" => theme::dim(),
        None => theme::fg_muted(),
    };
    let mark = glyph::icon(plugin_icon(icon), color, ROW_ICON);
    super::toolbar::tip_at(mark, words.to_string(), None, tooltip::Position::Top)
}

/// `labels` in a line under what a plugin's row says; nothing for none.
fn label_line<'a>(labels: Vec<String>) -> Option<Element<'a, Message>> {
    if labels.is_empty() {
        return None;
    }
    let chips = labels.into_iter().map(chip);
    Some(
        container(row(chips).spacing(6).wrap().vertical_spacing(4))
            // Apart from the lines over it, as a part of its own.
            .padding(iced::padding::top(3))
            .into(),
    )
}

/// A notice's colour.
pub(super) fn level_color(level: Level) -> iced::Color {
    match level {
        Level::Info => theme::info(),
        Level::Warning => theme::warning(),
        Level::Error => theme::danger(),
    }
}

/// The colour of an icon that says how much a thing matters: a mark's, for
/// the amber of words is a brown on a page of marks.
pub(super) fn level_ink(level: Level) -> iced::Color {
    match level {
        Level::Warning => theme::mark(theme::Mark::Amber),
        _ => level_color(level),
    }
}

/// The colour a plugin names, as a mark is drawn in it: a line, a bar, a
/// candle. Red and green are what rose and fell, a pair told apart by a
/// reader who sees the two alike.
pub(super) fn ink_mark(ink: Ink) -> iced::Color {
    use theme::Mark;
    theme::mark(match ink {
        Ink::Plain => return theme::fg(),
        Ink::Quiet => return theme::with_alpha(theme::dim(), 0.75),
        Ink::Accent => return theme::accent(),
        Ink::Red => Mark::Red,
        Ink::Green => Mark::Sea,
        Ink::Amber => Mark::Amber,
        Ink::Blue => Mark::Blue,
        Ink::Indigo => Mark::Indigo,
        Ink::Teal => Mark::Teal,
        Ink::Pink => Mark::Pink,
    })
}

/// The same, as words are written in it.
pub(super) fn ink_words(ink: Ink) -> iced::Color {
    match ink {
        Ink::Plain => theme::fg(),
        Ink::Quiet => theme::dim(),
        ink => theme::mark_words(ink_mark(ink)),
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
/// the code, in one of that page's panels, or in the sidebar, as its view
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    Page,
    Panel,
    Side,
}

/// How far a row's band is padded round its words, in the sidebar: its
/// words then stand that far inside the list's own inset.
const SIDE_ROW_INSET: f32 = 6.0;

/// How far the words of a page's rows are from the sides of their card.
const CARD_INSET: f32 = 14.0;

impl Place {
    /// What pressing row `row` of block `block` sends: the window finds
    /// what the row does, a command run or a place opened.
    fn press(self, block: usize, row: usize) -> Message {
        Message::Plugin(match self {
            Place::Page | Place::Panel => PluginMsg::Open { block, row },
            Place::Side => PluginMsg::SideOpen { block, row },
        })
    }

    /// What pressing the heading of column `column` of table `block` sends.
    fn sort(self, block: usize, column: usize) -> Message {
        Message::Plugin(match self {
            Place::Page | Place::Panel => PluginMsg::Sort { block, column },
            Place::Side => PluginMsg::SideSort { block, column },
        })
    }

    /// A row's band's padding round its words.
    fn inset(self) -> f32 {
        match self {
            Place::Page => super::docs_stats::PAGE_ROW_INSET,
            Place::Panel => super::pluginboard::ROW_INSET,
            Place::Side => SIDE_ROW_INSET,
        }
    }

    /// A row's band round `line`: in a page's card, from side to side of it
    /// (`corners`: whether it is the card's first and last); in the sidebar
    /// one of its own.
    fn band<'a>(
        self,
        line: impl Into<Element<'a, Message>>,
        here: bool,
        corners: [bool; 2],
    ) -> super::press::Press<'a> {
        let band = button(line).width(Fill);
        match self {
            Place::Page => band
                .style(theme::card_row(here, corners))
                .padding([9.0, CARD_INSET]),
            Place::Panel => band
                .style(theme::list_row(here))
                .padding([5.0, super::pluginboard::ROW_INSET]),
            Place::Side => band
                .style(theme::list_row(here))
                .padding([5.0, SIDE_ROW_INSET]),
        }
    }

    /// How far a tree's row is set in for each level.
    fn step(self) -> f32 {
        match self {
            Place::Page => 18.0,
            Place::Panel => 14.0,
            Place::Side => 12.0,
        }
    }

    /// `count` rows, drawn by `row` ([`card_rows`]): in a card on a page,
    /// one under another in a panel and in the sidebar.
    fn list<'a>(
        self,
        count: usize,
        row: impl Fn(usize, [bool; 2]) -> Element<'a, Message>,
    ) -> Element<'a, Message> {
        match self {
            Place::Page => self.edge(card_rows(None, count, row)),
            Place::Panel | Place::Side => {
                let row = |n| Crumbless::new(row(n, [false; 2])).into();
                self.rows(Column::with_children((0..count).map(row)).spacing(1))
            }
        }
    }

    /// What is not a row, set on the edge the rows' words are on.
    fn edge<'a>(self, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        match self {
            Place::Page => on_page_edge(content),
            Place::Panel => container(content)
                .padding([0.0, super::pluginboard::INSET])
                .width(Fill)
                .into(),
            Place::Side => container(content)
                .padding([0.0, SIDE_ROW_INSET])
                .width(Fill)
                .into(),
        }
    }

    /// A drawing of its own: on a page in a card, elsewhere as it is.
    fn card<'a>(self, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        match self {
            Place::Page => self.edge(
                container(content)
                    .padding([12.0, CARD_INSET])
                    .width(Fill)
                    .style(theme::form_card),
            ),
            Place::Panel | Place::Side => self.edge(content),
        }
    }

    /// Rows, their bands out to the margins.
    fn rows<'a>(self, content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        match self {
            Place::Page => page_rows(content),
            Place::Panel => {
                let out = super::pluginboard::INSET - super::pluginboard::ROW_INSET;
                container(content).padding([0.0, out]).width(Fill).into()
            }
            Place::Side => content.into(),
        }
    }

    /// A place as a row says it: on a page the file, its line, and as many
    /// of its folders as [`PAGE_PLACE`] holds; in the sidebar the file's
    /// name and line, which is what its width has room for.
    fn place_words(self, at: &Location) -> String {
        match self {
            Place::Page | Place::Panel => nearest(place_words(at), PAGE_PLACE),
            Place::Side => {
                let file = at.path.rsplit('/').next().unwrap_or(&at.path);
                let words = match at.line {
                    0 => file.to_string(),
                    line => format!("{file}:{line}"),
                };
                cut_to_end(words, SIDE_PLACE)
            }
        }
    }
}

/// The most of a place a row of a page shows, in characters: whole ones
/// (`supabase/migrations/20240405150000_audit.sql:1`) were half the words on
/// it.
const PAGE_PLACE: usize = 32;

/// The end of the path `place`, from a folder's name on, in `longest`
/// characters; its file whole, however long.
fn nearest(place: String, longest: usize) -> String {
    let fits = |from: &usize| place[*from..].chars().count() <= longest;
    let mut starts = std::iter::once(0).chain(place.match_indices('/').map(|(i, _)| i + 1));
    let file = place.rfind('/').map_or(0, |i| i + 1);
    let from = starts.find(fits).unwrap_or(file);
    place[from..].to_string()
}

/// The most of a place a row of the sidebar shows, in characters: a longer
/// one (a migration's `20240405150000_audit.sql:1`) left the row's own words
/// a column a few letters wide.
const SIDE_PLACE: usize = 18;

/// `words` cut to the end of them, which is what tells two files apart.
fn cut_to_end(words: String, longest: usize) -> String {
    let long = words.chars().count();
    match long > longest {
        true => std::iter::once('…')
            .chain(words.chars().skip(long + 1 - longest))
            .collect(),
        false => words,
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
        // A list of nothing is no block: drawn, it was a gap, or the line
        // of an empty card.
        Block::Items(items) if words.is_empty() => kept((0..items.len()).collect()),
        Block::Tree(rows) if words.is_empty() => kept((0..rows.len()).collect()),
        Block::Facts(facts) if words.is_empty() => kept((0..facts.len()).collect()),
        Block::Stats(stats) if words.is_empty() => kept((0..stats.len()).collect()),
        // A table of nothing still says what it would be of.
        Block::Table(table) if words.is_empty() => Some((0..table.rows.len()).collect()),
        // Found, and never read down.
        Block::Index(_) if words.is_empty() => None,
        _ if words.is_empty() => Some(Vec::new()),
        Block::Text(text) => found_in(words, [text.as_str()]).then(Vec::new),
        Block::Notice(notice) => found_in(words, [notice.text.as_str()]).then(Vec::new),
        Block::Code(code) => found_in(words, [code.text.as_str()]).then(Vec::new),
        Block::Chart(chart) => found_in(words, [chart.title.as_str(), &chart.total]).then(Vec::new),
        // Whole, where a card of it has them: what a card is joined to is
        // what the rest is there for.
        Block::Diagram(diagram) => diagram
            .cards
            .iter()
            .any(|card| found_in(words, [card.title.as_str()]))
            .then(Vec::new),
        Block::Items(items) => kept(
            items
                .iter()
                .enumerate()
                .filter(|(_, i)| {
                    let (detail, tag) = (opt(&i.detail), opt(&i.tag));
                    let at = shown_at(&i.at, i.action.is_some());
                    found_in(words, [i.title.as_str(), &detail, &tag, &at, &i.words])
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
                .filter(|(_, r)| found_in(words, r.cells.iter().map(|c| c.text.as_str())))
                .map(|(at, _)| at)
                .collect(),
        ),
        Block::Stats(stats) => kept(
            stats
                .iter()
                .enumerate()
                .filter(|(_, s)| found_in(words, [s.label.as_str(), s.value.as_str()]))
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
        Block::Index(index) => kept(nearest_first(&index.items, words)),
        // A drawing is of one thing, which what it says names.
        Block::Figure(f) => found_in(words, [f.value.as_str(), &f.note]).then(Vec::new),
        Block::Plot(plot) => {
            let series = plot.panes.iter().flat_map(|pane| &pane.series);
            found_in(words, series.map(|s| s.name.as_str())).then(Vec::new)
        }
        Block::Tiles(tiles) => {
            let found = |t: &clew_plugin::runtime::Tile| found_in(words, [t.title.as_str()]);
            tiles.tiles.iter().any(found).then(Vec::new)
        }
        Block::Ranges(ranges) => {
            found_in(words, ranges.iter().map(|r| r.title.as_str())).then(Vec::new)
        }
        Block::Profile(_) | Block::Empty(_) => None,
    }
}

/// The most rows of an index a search shows: more are not read down.
const INDEX_SHOWN: usize = 80;

/// The rows of an index that have every one of `words`, those first that
/// begin with them: a code typed is the one meant, and a name's first
/// letters before the same in the middle of another's.
pub(super) fn nearest_first(items: &[Item], words: &[String]) -> Vec<usize> {
    let begins = |text: &str| {
        let text = text.to_lowercase();
        words.contains(&text) as u8 * 2 + words.iter().any(|w| text.starts_with(w)) as u8
    };
    let near = |i: &Item| {
        let title = begins(&i.title);
        let others = i.words.split_whitespace().map(begins).max().unwrap_or(0);
        let detail = i.detail.as_deref().unwrap_or_default();
        let detail = detail.split_whitespace().map(begins).max().unwrap_or(0);
        title.max(others).max(detail)
    };
    let mut found: Vec<(u8, usize)> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            let [detail, kind] = [&i.detail, &i.tag].map(|t| t.as_deref().unwrap_or_default());
            found_in(words, [i.title.as_str(), detail, kind, &i.words])
        })
        .map(|(n, i)| (near(i), n))
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    found.truncate(INDEX_SHOWN);
    found.into_iter().map(|(_, n)| n).collect()
}

/// The colour of the icon a plugin names `icon` where it says what a thing
/// is: each its own, the same on every page and in the sidebar, as the
/// Files view's are. Those that say how a thing stands have none.
pub(super) fn icon_ink(icon: &str) -> iced::Color {
    use theme::Mark;
    theme::mark(match icon {
        "code" | "server" | "user" | "users" | "candles" | "news" => Mark::Indigo,
        "cloud" | "database" => Mark::Green,
        "function" | "bolt" | "key" | "coins" | "star" => Mark::Amber,
        "table" | "globe" | "chart" => Mark::Blue,
        "bucket" | "bell" | "hourglass" => Mark::Pink,
        "shield" | "lock" | "certificate" | "calendar" | "bank" => Mark::Teal,
        _ => return theme::fg_muted(),
    })
}

/// The side of the tinted square a page's icons are set in: a row's, and a
/// stat's.
const ROW_TILE: f32 = 28.0;
const STAT_TILE: f32 = 36.0;

/// `icon` in `ink` on a square of its tint, `side` long.
fn icon_tile<'a>(icon: &str, ink: iced::Color, side: f32) -> Element<'a, Message> {
    container(glyph::icon(plugin_icon(icon), ink, (side * 0.54).round()))
        .center(side)
        .style(theme::icon_tile(ink))
        .into()
}

/// What a row of a plugin's list says, and what a press of it does.
struct Said<'a> {
    title: &'a str,
    icon: Option<&'a str>,
    detail: Option<&'a str>,
    /// Its label, and the icon that is drawn as.
    tag: Option<(&'a str, Option<&'a str>)>,
    /// Its label's colour, for one that is words in it and no chip.
    ink: Option<Ink>,
    at: Option<&'a Location>,
    level: Option<Level>,
    /// How far in it is set, in a tree.
    indent: f32,
    open: Option<Message>,
    /// It is the one whose page is open.
    here: bool,
    /// Others of its list have an icon: with none, its words are still in
    /// line with theirs.
    marked: bool,
}

impl Said<'_> {
    /// The icon before its words, and in what colour: how much it matters
    /// is said by its label's icon where it has one. A row that matters and
    /// names none has the mark of a warning.
    fn mark(&self) -> Option<(&str, iced::Color)> {
        let labelled = matches!(self.tag, Some((_, Some(_))));
        let level = self.level.filter(|_| !labelled).map(level_ink);
        match (self.icon, level) {
            (Some(icon), ink) => Some((icon, ink.unwrap_or_else(|| icon_ink(icon)))),
            (None, Some(ink)) => Some(("warning", ink)),
            (None, None) => None,
        }
    }
}

/// A row of a plugin's list: pressed, it runs a command of its plugin or
/// opens the code it points at; with neither, it just says its words.
/// `corners`: in a page's card, whether it is the first there and the last.
fn page_row<'a>(place: Place, said: Said<'_>, corners: [bool; 2]) -> Element<'a, Message> {
    let mut words = column![
        text(said.title.to_string())
            .size(ts::BASE)
            .color(theme::fg())
            .wrapping(Wrapping::WordOrGlyph)
    ]
    .spacing(2);
    if let Some(detail) = said.detail {
        words = words.push(text(detail.to_string()).size(ts::SMALL).color(theme::dim()));
    }
    let side = match place {
        Place::Page => ROW_TILE,
        Place::Panel | Place::Side => ROW_ICON,
    };
    let mark = match (said.mark(), place) {
        (Some((icon, ink)), Place::Page) => Some(icon_tile(icon, ink, side)),
        (Some((icon, ink)), _) => Some(glyph::icon(plugin_icon(icon), ink, side)),
        (None, _) => said.marked.then(|| space().width(side).into()),
    };
    // Its indent as the line's own margin: a part of the line, it took the
    // line's gap after it once it had a width — a first level 28 in, the
    // rest 18 each.
    let mut line = Row::new()
        .extend(mark)
        .push(words.width(Fill))
        .spacing(match place {
            Place::Page => 12,
            Place::Panel | Place::Side => 8,
        })
        .padding(iced::padding::left(said.indent))
        .align_y(iced::Center);
    if let Some(at) = said.at {
        line = line.push(
            text(place.place_words(at))
                .size(ts::SMALL)
                .color(theme::dim())
                .wrapping(Wrapping::None),
        );
    }
    match said.tag {
        Some((words, Some(icon))) => line = line.push(icon_for(icon, words, said.level)),
        Some((words, None)) if said.ink.is_some() => {
            let words = text(words.to_string())
                .size(ts::SMALL)
                .color(said.ink.map_or_else(theme::fg_muted, ink_words))
                .wrapping(Wrapping::None);
            line = line.push(words);
        }
        Some((words, None)) => line = line.push(chip(words.to_string())),
        None => {}
    }
    let title = said.title.to_string();
    let open = said
        .open
        .map(|open| super::heard::row(move || title.clone(), open));
    place
        .band(line, said.here, corners)
        .on_press_maybe(open)
        .into()
}

/// Rows of a page in a card, a hairline between each two: `row` draws the
/// one at a place there, told whether it is the first and the last.
fn card_rows<'a>(
    head: Option<Element<'a, Message>>,
    rows: usize,
    row: impl Fn(usize, [bool; 2]) -> Element<'a, Message>,
) -> Element<'a, Message> {
    let headed = head.is_some();
    let mut card = Column::new().extend(head).width(Fill);
    for n in 0..rows {
        if n > 0 || headed {
            card = card.push(super::form::rule());
        }
        card = card.push(row(n, [n == 0 && !headed, n + 1 == rows]));
    }
    container(card).width(Fill).style(theme::form_card).into()
}

/// The most stats side by side: more go on under them.
const STATS_ACROSS: usize = 4;

/// A page's few numbers, side by side in a card each.
fn stats<'a>(stats: Vec<(&'a Stat, Message)>) -> Element<'a, Message> {
    // As many on each line as fill it: six are three and three.
    let lines = stats.len().div_ceil(STATS_ACROSS).max(1);
    let across = stats.len().div_ceil(lines);
    let one = |(stat, open): (&'a Stat, Message)| {
        let ink = match (stat.level, &stat.icon) {
            (Some(level), _) => level_ink(level),
            (None, Some(icon)) => icon_ink(icon),
            (None, None) => theme::fg_muted(),
        };
        let words = column![
            text(stat.value.clone())
                .size(ts::TITLE)
                .font(crate::fonts::UI_SEMIBOLD)
                .color(theme::fg())
                .wrapping(Wrapping::WordOrGlyph),
            text(stat.label.clone())
                .size(ts::SMALL)
                .color(theme::fg_muted())
                .wrapping(Wrapping::WordOrGlyph),
        ]
        .spacing(1);
        let mark = stat
            .icon
            .as_deref()
            .map(|icon| icon_tile(icon, ink, STAT_TILE));
        let line = Row::new()
            .extend(mark)
            .push(words.width(Fill))
            .spacing(12)
            .align_y(iced::Center);
        let label = stat.label.clone();
        let open = stat
            .action
            .is_some()
            .then(|| super::heard::row(move || label.clone(), open));
        button(line)
            .style(theme::stat_card)
            .width(Fill)
            .padding([11, 13])
            .on_press_maybe(open)
            .into()
    };
    let mut left = stats
        .into_iter()
        .map(one)
        .collect::<Vec<Element<'a, Message>>>();
    let mut all = Column::new().spacing(12).width(Fill);
    while !left.is_empty() {
        let mut line = Row::new().spacing(12).height(Length::Shrink);
        let taken = left.len().min(across);
        for stat in left.drain(..taken) {
            line = line.push(stat);
        }
        // A last line not filled keeps the others' widths.
        for _ in taken..across {
            line = line.push(space().width(Fill));
        }
        all = all.push(line);
    }
    all.into()
}

/// Charts one after another: on a page two side by side, each in a card of
/// its own, for several of them down the page were a wall of bars.
fn charts<'a>(charts: Vec<&'a Chart>, place: Place) -> Element<'a, Message> {
    let one = |chart: &'a Chart| -> Element<'a, Message> {
        let color = chart
            .level
            .map_or_else(|| theme::mark(theme::Mark::Blue), level_ink);
        let head = row![
            text(chart.title.clone())
                .size(ts::BASE)
                .color(theme::fg())
                .width(Fill),
            text(chart.total.clone()).size(ts::BASE).color(theme::dim()),
        ]
        .spacing(12);
        let drawn = column![head, super::bars::bars(&chart.bars, color)].spacing(2);
        match place {
            Place::Page => container(drawn)
                .padding([11.0, CARD_INSET])
                .width(Fill)
                .style(theme::form_card)
                .into(),
            Place::Panel | Place::Side => drawn.into(),
        }
    };
    let across = match place {
        Place::Page => charts.len().min(2),
        Place::Panel | Place::Side => 1,
    };
    let mut all = Column::new().spacing(12).width(Fill);
    for few in charts.chunks(across.max(1)) {
        let mut line = Row::new().spacing(12);
        for chart in few {
            line = line.push(one(chart));
        }
        // The last of an odd number is as wide as the others.
        for _ in few.len()..across {
            line = line.push(space().width(Fill));
        }
        all = all.push(line);
    }
    all.into()
}

/// How a table's column is laid out, by what is in it.
struct Cells {
    /// The part of the line it takes.
    part: u16,
    /// Where its words are set: one of numbers at its right, as numbers are
    /// read, and one of icons alone under the middle of its heading.
    side: iced::alignment::Horizontal,
    /// Some of its words are chips: the rest are set in to stand under
    /// theirs, at their size.
    chips: bool,
}

/// The room inside a chip, at either side of its words.
const CHIP_INSET: f32 = 6.0;

/// The columns of `table`, each as wide as the longest of its words for its
/// part: a short yes or no has not the room of a long name, which was
/// broken over two lines beside columns all but empty.
fn columns(table: &Table, shown: &[usize]) -> Vec<Cells> {
    // Counted no longer than this, a sentence leaves the others theirs;
    // and no shorter, the shortest has air round it.
    const LONGEST: usize = 36;
    const SHORTEST: usize = 6;
    let rows = || shown.iter().filter_map(|&i| table.rows.get(i));
    let of = |n: usize| rows().filter_map(move |r| r.cells.get(n));
    let column = |(n, head): (usize, &String)| {
        let said = of(n).map(|c| {
            let icon = if c.icon.is_some() { 3 } else { 0 };
            match c.look {
                Look::Icon if c.icon.is_some() => icon,
                Look::Tag => c.text.chars().count() + icon + 2,
                _ => c.text.chars().count() + icon,
            }
        });
        let longest = said.chain([head.chars().count()]).max().unwrap_or(0);
        let mut said = of(n).filter(|c| !c.text.is_empty()).peekable();
        let number = |c: &Cell| {
            let text = c.text.trim_start_matches(['-', '+', '$', '€']);
            matches!(c.look, Look::Plain | Look::Strong | Look::Quiet)
                && text.starts_with(|c: char| c.is_ascii_digit())
        };
        let alone = |c: &Cell| c.look == Look::Icon && c.icon.is_some();
        // The first names the row, whatever it is.
        let side = match said.peek().is_some() && n > 0 {
            true if said.clone().all(alone) => iced::alignment::Horizontal::Center,
            true if said.all(number) => iced::alignment::Horizontal::Right,
            _ => iced::alignment::Horizontal::Left,
        };
        let chips = of(n).any(|c| c.look == Look::Tag);
        Cells {
            part: longest.clamp(SHORTEST, LONGEST) as u16 + 2,
            side,
            chips,
        }
    };
    let mut all: Vec<Cells> = table.columns.iter().enumerate().map(column).collect();
    fit(&mut all);
    all
}

/// Take what is too much for a page's width from the widest of `columns`:
/// a number beside many long names was broken in its middle to leave them
/// room that did not keep them whole either.
fn fit(columns: &mut [Cells]) {
    // So many letters a page has side by side in a window of usual width;
    // and fewer than this are a word to a line.
    const ROOM: u16 = 108;
    const FEWEST: u16 = 14;
    let room = |cap: u16| columns.iter().map(|c| c.part.min(cap)).sum::<u16>() <= ROOM;
    let most = columns.iter().map(|c| c.part).max().unwrap_or(0);
    let cap = (FEWEST..=most).rev().find(|cap| room(*cap));
    let cap = cap.unwrap_or(FEWEST);
    for column in columns {
        column.part = column.part.min(cap);
    }
}

/// One cell of `column`: its words, or a chip of them.
fn cell<'a>(column: &Cells, content: Element<'a, Message>, plain: bool) -> Element<'a, Message> {
    let inset = if plain && column.chips {
        CHIP_INSET
    } else {
        0.0
    };
    container(content)
        .width(Length::FillPortion(column.part))
        .align_x(column.side)
        .padding(iced::padding::left(inset))
        .into()
}

/// What `said` is, as it asks to be drawn in `column`.
fn cell_words<'a>(column: &Cells, said: &Cell) -> Element<'a, Message> {
    let color = match (said.level, said.look) {
        (Some(level), _) => level_color(level),
        (None, Look::Plain | Look::Strong) => theme::fg(),
        (None, Look::Quiet) => theme::dim(),
        (None, Look::Tag | Look::Icon) => theme::fg_muted(),
    };
    if let (Look::Icon, Some(icon)) = (said.look, &said.icon) {
        return icon_for(icon, &said.text, said.level);
    }
    if let Some(icon) = &said.icon {
        let words = Cell {
            icon: None,
            ..said.clone()
        };
        let tint = match (said.level, said.look) {
            (None, Look::Quiet) => theme::dim(),
            (level, _) => level.map_or(theme::fg_muted(), level_color),
        };
        let mark = glyph::icon(plugin_icon(icon), tint, ROW_ICON);
        return row![mark, cell_words(column, &words)]
            .spacing(6)
            .align_y(iced::Center)
            .into();
    }
    if said.look == Look::Tag {
        return container(text(said.text.clone()).size(ts::CAPTION).color(color))
            .padding(theme::chip_pad(CHIP_INSET))
            .style(theme::chip)
            .into();
    }
    // A long name with no space in it (a table's, a file's) is broken:
    // whole, it ran on over the next cell.
    text(said.text.clone())
        .size(if column.chips { ts::CAPTION } else { ts::BASE })
        .font(match said.look {
            Look::Strong => crate::fonts::UI_MEDIUM,
            _ => crate::fonts::UI,
        })
        .color(color)
        .wrapping(Wrapping::WordOrGlyph)
        .into()
}

/// The height there is for a panel's blocks.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Room {
    /// The block that has all that is left, by its place on the page.
    pub(super) fills: Option<usize>,
    /// How tall a table is at the most, where its panel is as tall as what
    /// is in it.
    pub(super) tallest: Option<f32>,
}

/// `list`, the blocks of one of `page`'s panels, from the page's `first`
/// on, narrowed to what has `words`.
pub(super) fn panel_blocks<'a>(
    page: &'a PluginPage,
    list: &'a [Block],
    first: usize,
    words: &[String],
    room: Room,
) -> Vec<Element<'a, Message>> {
    blocks(page, (list, first), Place::Panel, words, None, room)
}

/// Whether `table` is drawn close, its rows one line each and put in order
/// by its headings: one that says anything only such a table does, or whose
/// columns have no names, which the other leaves an empty line for.
fn is_dense(table: &Table) -> bool {
    table.sorted.is_some()
        || table.columns.iter().all(String::is_empty)
        || table.rows.iter().flat_map(|row| &row.cells).any(|cell| {
            cell.number.is_some()
                || cell.bar.is_some()
                || cell.ink.is_some()
                || !cell.trend.is_empty()
        })
}

/// A plugin's blocks, drawn for `place`, narrowed to what has `words`
/// (lowercase; none: all of it): those of `list`, the first of them the
/// page's `first`. A heading is set with the block it heads, and left out
/// with it. `here` is the run whose page is open beside them, if one of
/// theirs is.
fn blocks<'a>(
    page: &'a PluginPage,
    (list, first): (&'a [Block], usize),
    place: Place,
    words: &[String],
    here: Option<&Again>,
    room: Room,
) -> Vec<Element<'a, Message>> {
    let is_here = |action: &Option<clew_plugin::runtime::Action>| {
        here.zip(action.as_ref())
            .is_some_and(|(run, row)| run.command == row.command && run.input == row.input)
    };
    let mut blocks: Vec<Element<'_, Message>> = Vec::new();
    // A heading waiting for the block it heads, to be set with it: as the
    // Overview's sections are, nearer what it heads than what is above it
    // (a block like any other, it stood as far from both).
    let mut heading: Option<Element<'_, Message>> = None;
    // The blocks before this one are drawn: charts one after another are
    // drawn together.
    let mut done = 0;
    for (n, block) in list.iter().enumerate() {
        if n < done {
            continue;
        }
        // Its place among all the page's, which it goes by.
        let b = first + n;
        let open = |row: usize| place.press(b, row);
        // A drawing as tall as is left, or as it usually is.
        let drawn = |drawing: Element<'a, Message>, usual: f32| -> Element<'a, Message> {
            match place == Place::Panel && room.fills != Some(b) {
                true => container(drawing).height(usual).into(),
                false => drawing,
            }
        };
        let Some(shown_rows) = narrowed_rows(block, words) else {
            continue;
        };
        // What is found elsewhere is under no heading: the last one's own
        // rows are not among it.
        if matches!(block, Block::Index(_)) {
            heading = None;
        }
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
                    Place::Panel | Place::Side => place.edge(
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
                    super::explain_view::words(items)
                        .map(|url| Message::Plugin(PluginMsg::Link(url.to_string()))),
                ),
                None => space().height(0).into(),
            },
            // Rows as a list's are, those one after another in one card:
            // each a grey bar of coloured words, they were a pile of
            // banners over the page.
            Block::Notice(_) => {
                let rest = list[n..].iter();
                let run = rest.map_while(|block| match block {
                    Block::Notice(notice) => Some((notice, narrowed_rows(block, words).is_some())),
                    _ => None,
                });
                let run: Vec<(&Notice, bool)> = run.collect();
                done = n + run.len();
                let found = run.into_iter().filter(|(_, found)| *found);
                let found: Vec<&Notice> = found.map(|(notice, _)| notice).collect();
                place.list(found.len(), |n, corners| {
                    let said = Said {
                        title: &found[n].text,
                        icon: Some(match found[n].level {
                            Level::Info => "info",
                            Level::Warning | Level::Error => "warning",
                        }),
                        detail: None,
                        tag: None,
                        ink: None,
                        at: None,
                        level: Some(found[n].level),
                        indent: 0.0,
                        open: None,
                        here: false,
                        marked: true,
                    };
                    page_row(place, said, corners)
                })
            }
            Block::Items(items) | Block::Index(Index { items, .. }) => {
                let tag = |i: &'a Item| Some((i.tag.as_deref()?, i.tag_icon.as_deref()));
                let marked = items.iter().any(|i| i.icon.is_some());
                place.list(shown_rows.len(), |n, corners| {
                    let i = shown_rows[n];
                    let item = &items[i];
                    let said = Said {
                        title: &item.title,
                        icon: item.icon.as_deref(),
                        detail: item.detail.as_deref(),
                        tag: tag(item),
                        ink: item.ink,
                        at: item.at.as_ref().filter(|_| item.action.is_none()),
                        level: item.level,
                        indent: 0.0,
                        open: (item.action.is_some() || item.at.is_some() || item.link.is_some())
                            .then(|| open(i)),
                        here: is_here(&item.action),
                        marked,
                    };
                    page_row(place, said, corners)
                })
            }
            Block::Tree(rows) => {
                let marked = rows.iter().any(|r| r.icon.is_some());
                place.list(shown_rows.len(), |n, corners| {
                    let i = shown_rows[n];
                    let r = &rows[i];
                    let said = Said {
                        title: &r.title,
                        icon: r.icon.as_deref(),
                        detail: r.detail.as_deref(),
                        tag: r.tag.as_deref().map(|tag| (tag, r.tag_icon.as_deref())),
                        ink: None,
                        at: r.at.as_ref().filter(|_| r.action.is_none()),
                        level: None,
                        indent: r.depth as f32 * place.step(),
                        open: (r.action.is_some() || r.at.is_some()).then(|| open(i)),
                        here: is_here(&r.action),
                        marked,
                    };
                    page_row(place, said, corners)
                })
            }
            Block::Stats(all) => {
                let shown = shown_rows
                    .iter()
                    .filter_map(|&i| Some((all.get(i)?, open(i))));
                match place {
                    Place::Page => place.edge(stats(shown.collect())),
                    // No room for them side by side: each a line.
                    Place::Panel | Place::Side => place.list(shown_rows.len(), |n, corners| {
                        let i = shown_rows[n];
                        let s = &all[i];
                        let said = Said {
                            title: &s.label,
                            icon: s.icon.as_deref(),
                            detail: None,
                            tag: Some((&s.value, None)),
                            ink: None,
                            at: None,
                            level: s.level,
                            indent: 0.0,
                            open: s.action.is_some().then(|| open(i)),
                            here: is_here(&s.action),
                            marked: all.iter().any(|s| s.icon.is_some()),
                        };
                        page_row(place, said, corners)
                    }),
                }
            }
            Block::Table(table) if place == Place::Panel || is_dense(table) => {
                let rows = match page.sorts.get(&b) {
                    Some((_, order)) if words.is_empty() => order.clone(),
                    Some((_, order)) => {
                        let kept: std::collections::HashSet<usize> =
                            shown_rows.iter().copied().collect();
                        order.iter().copied().filter(|n| kept.contains(n)).collect()
                    }
                    None => shown_rows.clone(),
                };
                let sort = page.sorts.get(&b).map(|(sort, _)| *sort);
                let dense = super::pluginboard::Dense {
                    table,
                    rows,
                    sort: sort.or_else(|| super::grid::given(table)),
                    here: here.and_then(|_| table.rows.iter().position(|r| is_here(&r.action))),
                    inset: match place {
                        Place::Page | Place::Panel => CARD_INSET,
                        Place::Side => SIDE_ROW_INSET,
                    },
                    among_lists: place == Place::Side,
                    scrolled: match (place, room.fills == Some(b)) {
                        (Place::Panel, true) => Some(room.tallest),
                        _ => None,
                    },
                };
                let grid = super::pluginboard::dense(
                    dense,
                    move |row| place.press(b, row),
                    move |column| place.sort(b, column),
                );
                match place {
                    Place::Page => place.edge(
                        container(grid)
                            .width(Fill)
                            .clip(true)
                            .style(theme::form_card),
                    ),
                    Place::Panel | Place::Side => grid,
                }
            }
            Block::Table(table) => {
                const GAP: f32 = 16.0;
                let columns = columns(table, &shown_rows);
                let head = table.columns.iter().zip(&columns).map(|(words, column)| {
                    let words = text(words.clone()).size(ts::SMALL).color(theme::dim());
                    cell(column, words.into(), true)
                });
                let inset = match place {
                    Place::Page | Place::Panel => CARD_INSET,
                    Place::Side => SIDE_ROW_INSET,
                };
                let head = Row::with_children(head).spacing(GAP).padding(match place {
                    Place::Page | Place::Panel => iced::padding::vertical(8).horizontal(inset),
                    Place::Side => iced::padding::horizontal(inset).bottom(4),
                });
                let line = |n: usize, corners: [bool; 2]| -> Element<'a, Message> {
                    let i = shown_rows[n];
                    let r = &table.rows[i];
                    // Every column has its place, for a row that ends early
                    // too.
                    let cells =
                        columns
                            .iter()
                            .enumerate()
                            .map(|(n, column)| match r.cells.get(n) {
                                Some(c) => cell(column, cell_words(column, c), c.look != Look::Tag),
                                None => cell(column, space().into(), true),
                            });
                    let line = Row::with_children(cells).spacing(GAP).align_y(iced::Center);
                    let name = r.cells.first().map(|c| c.text.clone()).unwrap_or_default();
                    let pressed = r.action.is_some() || r.at.is_some();
                    let press = pressed.then(|| super::heard::row(move || name.clone(), open(i)));
                    place
                        .band(line, is_here(&r.action), corners)
                        .on_press_maybe(press)
                        .into()
                };
                match place {
                    Place::Page | Place::Panel => {
                        place.edge(card_rows(Some(head.into()), shown_rows.len(), line))
                    }
                    Place::Side => {
                        let rows = (0..shown_rows.len()).map(|n| line(n, [false; 2]));
                        place.rows(column![head].extend(rows).spacing(1))
                    }
                }
            }
            Block::Diagram(diagram) => match page.diagrams.get(&b) {
                Some(arranged) => {
                    place.edge(super::diagram::diagram(diagram, arranged, move |n| {
                        place.press(b, n)
                    }))
                }
                None => space().height(0).into(),
            },
            Block::Figure(figure) => {
                place.card(super::figure::figure(figure, room.fills == Some(b)))
            }
            Block::Plot(plot) => {
                let points = plot
                    .spans
                    .get(page.span_of(b, plot))
                    .map_or(0, |s| s.points);
                let usual = super::plot::usual(plot);
                let drawing = drawn(super::plot::plot(plot, points as usize), usual);
                // In a panel they are in its head.
                let spans = match place {
                    Place::Page => super::pluginboard::spans(page, b, plot),
                    Place::Panel | Place::Side => None,
                };
                match spans {
                    Some(spans) => {
                        place.card(column![container(spans).align_right(Fill), drawing].spacing(6))
                    }
                    None => place.card(drawing),
                }
            }
            Block::Profile(profile) => place.card(drawn(
                super::profile::profile(profile),
                super::profile::USUAL,
            )),
            Block::Tiles(tiles) => {
                let usual = super::tiles::usual(tiles);
                let map = super::tiles::tiles(tiles, move |tile| place.press(b, tile));
                place.card(drawn(map, usual))
            }
            Block::Ranges(ranges) => place.card(super::figure::ranges(ranges)),
            Block::Empty(empty) => container(super::pluginboard::nothing(
                empty.icon.as_deref().map_or(Glyph::Plug, plugin_icon),
                &empty.title,
            ))
            .center_x(Fill)
            .padding([22, 0])
            .into(),
            Block::Chart(_) => {
                let rest = list[n..].iter();
                let run = rest.map_while(|block| match block {
                    Block::Chart(chart) => Some((chart, narrowed_rows(block, words).is_some())),
                    _ => None,
                });
                let run: Vec<(&Chart, bool)> = run.collect();
                done = n + run.len();
                let found = run.into_iter().filter(|(_, found)| *found);
                place.edge(charts(found.map(|(chart, _)| chart).collect(), place))
            }
            Block::Facts(facts) if place == Place::Panel => place.edge(super::figure::facts(facts)),
            Block::Facts(facts) => {
                // In the sidebar what a fact is fills the row and its value
                // ends it: a column 200 wide for the names is most of the
                // view.
                let fact = |n: usize| {
                    let f = &facts[shown_rows[n]];
                    let name = text(f.name.clone()).size(ts::BASE).color(theme::dim());
                    let name = match place {
                        Place::Page => name.width(Length::Fixed(200.0)),
                        Place::Panel | Place::Side => name.width(Fill),
                    };
                    let value = text(f.value.clone())
                        .size(ts::BASE)
                        .color(f.ink.map_or_else(theme::fg, ink_words))
                        .wrapping(Wrapping::WordOrGlyph);
                    row![name, value].spacing(12)
                };
                match place {
                    Place::Page => place.list(shown_rows.len(), |n, _| {
                        container(fact(n))
                            .padding([9.0, CARD_INSET])
                            .width(Fill)
                            .into()
                    }),
                    Place::Panel | Place::Side => {
                        let facts = (0..shown_rows.len()).map(|n| fact(n).into());
                        place.edge(Column::with_children(facts).spacing(4))
                    }
                }
            }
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
                    Place::Panel | Place::Side => 6,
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

/// The page a plugin's command showed. `running`: a command runs; `run`,
/// the one that does, where it is of this page's plugin.
pub(crate) fn plugin_page<'a>(
    page: &'a PluginPage,
    running: bool,
    run: Option<&Again>,
) -> Element<'a, Message> {
    let its_own = run.is_some() && run == page.again.as_ref();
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
    let title = text(page.view.title.clone())
        .size(ts::HEADING)
        .color(theme::fg());
    // What it says under its title, or the plugin it is of, said once: a
    // plugin's own page goes by its name.
    let note = match page.view.note.is_empty() {
        true => &page.plugin,
        false => &page.view.note,
    };
    let of = (page.view.title != *note).then(|| {
        text(note.clone())
            .size(ts::SMALL)
            .color(theme::dim())
            .into()
    });
    let words = column![title].extend(of).spacing(2);
    let tools = Row::new()
        .extend(super::pluginboard::page_tools(page))
        .extend(again)
        .push(space().width(8))
        .push(super::chrome::close_button(close))
        .align_y(iced::Center);
    // Its search before them, no wider than it is read at, and in a narrow
    // window under them.
    let header = match super::pagesearch::field(page) {
        Some(field) => {
            let wide = Wide::Between(super::pagesearch::LEAST, super::pagesearch::WIDEST);
            Headline::new(words, field, tools).controls(wide)
        }
        None => Headline::new(words, space(), tools),
    };
    let header = header.gaps([20.0, 10.0, 12.0]);

    let own = &page.view.blocks[..];
    let drawn = blocks(page, (own, 0), Place::Page, &[], None, Room::default());
    let board = page.view.board.as_ref().filter(|b| !b.rows.is_empty());
    // What is only searched for is nothing on it.
    let seen: Vec<&Block> = own
        .iter()
        .filter(|block| !matches!(block, Block::Index(_)))
        .collect();
    // Nothing on it: said as every page's emptiness is, under its header.
    let nothing = match (&seen[..], board) {
        ([], None) => Some((Glyph::Plug, tr!("The Plugin Had Nothing to Show"))),
        ([Block::Empty(empty)], None) => {
            let icon = empty.icon.as_deref().map_or(Glyph::Plug, plugin_icon);
            Some((icon, &*empty.title))
        }
        _ => None,
    };
    let body: Element<'_, Message> = match (nothing, board) {
        (Some((icon, title)), _) => {
            on_page_edge(super::sidebar::empty_state(icon, title, "", None))
        }
        (None, None) => page_scroll(Column::with_children(drawn).spacing(14).width(Fill)).into(),
        (None, Some(board)) => {
            // All there is on it fills it.
            let alone = seen.is_empty();
            let seen = super::board::Seen::default();
            let fills = alone.then(|| seen.clone());
            let panels = super::pluginboard::board(page, board, run, fills);
            let all = Column::with_children(drawn)
                .push(on_page_edge(panels))
                .spacing(14)
                .width(Fill);
            super::board::Told::new(page_scroll(all), seen).into()
        }
    };
    let choices = super::pluginboard::page_choices(page, run).map(on_page_edge);
    // How far down its parts were read, and how near its charts were looked
    // at, are its own: another page was opened with those of the one before.
    let body = super::fresh::fresh(page.serial, body);
    // Its rows' bands out in the page's margins, as every page's rows are.
    page_frame(
        column![on_page_edge(header)]
            .extend(choices)
            .push(body)
            .spacing(14),
    )
}

/// The icon a plugin names for a view, a tool or a label (one of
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
        "user" => Glyph::User,
        "globe" => Glyph::Globe,
        "lock" => Glyph::Lock,
        "filter" => Glyph::Filter,
        "eye" => Glyph::Eye,
        "pencil" => Glyph::Edit,
        "check" => Glyph::Check,
        "minus" => Glyph::Minus,
        "question" => Glyph::Question,
        "code" => Glyph::Code,
        "table" => Glyph::Table,
        "bucket" => Glyph::Bucket,
        "function" => Glyph::Function,
        "warning" => Glyph::Alert,
        "star" => Glyph::Star,
        "candles" => Glyph::Candles,
        "calendar" => Glyph::Calendar,
        "news" => Glyph::News,
        "coins" => Glyph::Coins,
        "certificate" => Glyph::Certificate,
        "hourglass" => Glyph::Hourglass,
        "bank" => Glyph::Bank,
        "previous" => Glyph::ChevronLeft,
        "next" => Glyph::ChevronRight,
        // Clew's own, for a notice that is neither a warning nor an error.
        "info" => Glyph::Info,
        "cross" => Glyph::Close,
        _ => Glyph::Plug,
    }
}

/// The page that is open, told what the row of a sidebar's `blocks` that
/// stands for it is: the row that runs just it, else the one told the most of
/// what it was. A page's own choices are told more than the row that opened
/// it, which stays lit while the reader goes through them.
fn as_its_row(blocks: &[Block], open: &Again) -> Again {
    let told = open.input.as_deref().unwrap_or("");
    let stands = |row: &str| {
        let rest = told.strip_prefix(row);
        let goes_on = |rest: &str| rest.starts_with(|c: char| c.is_alphanumeric() || c == '_');
        rest.is_some_and(|rest| row.is_empty() || !goes_on(rest))
    };
    let rows = blocks.iter().flat_map(|block| -> Vec<_> {
        match block {
            Block::Items(items) => items.iter().map(|i| &i.action).collect(),
            Block::Tree(rows) => rows.iter().map(|r| &r.action).collect(),
            Block::Table(table) => table.rows.iter().map(|r| &r.action).collect(),
            Block::Stats(stats) => stats.iter().map(|s| &s.action).collect(),
            _ => Vec::new(),
        }
    });
    let nearest = rows
        .flatten()
        .filter(|row| row.command == open.command)
        .map(|row| &row.input)
        .filter(|row| stands(row.as_deref().unwrap_or("")))
        .max_by_key(|row| row.as_ref().map_or(0, String::len));
    Again {
        input: nearest.unwrap_or(&open.input).clone(),
        ..open.clone()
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
    // Named for the view, or as it says where it finds more than is shown.
    let hint = page.view.blocks.iter().find_map(|block| match block {
        Block::Index(index) if !index.prompt.is_empty() => Some(index.prompt.as_str()),
        _ => None,
    });
    let head = super::sidebar::search_field(
        hint.unwrap_or(&app.side_hint),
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
    if let [Block::Empty(empty)] = &page.view.blocks[..] {
        let its = empty.icon.as_deref().map_or(icon, plugin_icon);
        return super::sidebar::empty_state(its, &empty.title, "", None);
    }
    let open = app.proj.plugin_page.as_ref();
    let here = open
        .and_then(|p| p.again.as_ref())
        .filter(|a| a.id == plugin.id)
        .map(|open| as_its_row(&page.view.blocks, open));
    let all = (&page.view.blocks[..], 0);
    let shown = blocks(
        page,
        all,
        Place::Side,
        &words,
        here.as_ref(),
        Room::default(),
    );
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
    let never = match needs & clew_rules::plugin::NET != 0 {
        true => tr!("It can never reach another address, other files, programs or your keys."),
        false => tr!("It can never reach the network, other files, programs or your keys."),
    };
    match needs == 0 {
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
    let may = permission_labels(pending.inspected.needs, hosts(manifest));
    if pending.kept_up_to_date() {
        limits = crate::i18n::sentences(
            &limits,
            tr!("Clew keeps it up to date, and asks you first if a new version wants to do more."),
        );
    }
    // Those the version installed had not are marked, each on a line.
    let newly = match pending.previous {
        Some(_) => permission_labels(pending.new_permissions(), hosts(manifest)),
        None => Vec::new(),
    };
    let may: Element<'_, Message> = if may.is_empty() {
        text(tr!("None")).size(ts::BASE).color(theme::dim()).into()
    } else if newly.is_empty() {
        fact_words(may.join(", "))
    } else {
        let lines = may.into_iter().map(|label| {
            let new = newly.contains(&label);
            // Its own words: "New" is the catalogs' "create new".
            row![fact_words(label)]
                .extend(new.then(|| warning_chip(tr!("Newly requested"))))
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
            .extend(label_line(permission_labels(
                plugin.record.granted(),
                hosts(&plugin.manifest),
            )))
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

/// A service the page's plugin connects to: the field for its token, under
/// the one for where it is where that is a server of the user's own, and
/// the button that connects it; connected, the one that forgets the token.
fn connection_row<'a>(
    page: &'a Page,
    connection: &'a clew_plugin::manifest::Connection,
) -> Element<'a, Message> {
    let lang = crate::i18n::current().code();
    let id = &connection.id;
    let services = &page.services;
    let own = connection.is_own();
    let keeps = match own {
        true => tr!(
            "Clew keeps the key on this computer and sends it only to the address you give. The plugin never sees it."
        )
        .to_string(),
        false => tr!(
            "Clew keeps the token on this computer and sends it only to {host}. The plugin never sees it.",
            host = connection.host()
        ),
    };
    let info = match connection.description_in(lang) {
        "" => keeps,
        said => crate::i18n::sentences(said, &keeps),
    };
    let title = connection.title_in(lang);
    let asks = services.asks_for(id);
    let failed = services.failed.get(id);
    // Connected, which server it is.
    let there = services.connected.get(id).filter(|_| own && !asks);
    let under = failed.map(|failed| failed.why.clone()).or(there.cloned());
    let mut says = column![form::label_full(
        title.to_string(),
        Some(info),
        under,
        failed.is_some()
    )]
    .spacing(3)
    .width(Fill);
    if !asks {
        let forget = Message::Plugin(PluginMsg::Disconnect(id.clone()));
        let forget = form::action_to(tr!("Disconnect"), title, Some(forget));
        return form::plain(row![says, forget].spacing(16).align_y(iced::Center));
    }
    if !connection.token.is_empty() {
        says = says.push(source_link(
            tr!("Create a Token"),
            connection.token.clone(),
            ts::SMALL,
        ));
    }
    let style = |wrong: bool| match wrong {
        true => theme::input_marked,
        false => theme::input,
    };
    let typed = services.typed.get(id).map_or("", |typed| typed.0.as_str());
    let asking = services.asking.as_ref().is_some_and(|(of, _)| of == id);
    let address = services.address(id);
    let given = !typed.trim().is_empty() && (!own || !address.trim().is_empty());
    let connect = Message::Plugin(PluginMsg::Connect(id.clone()));
    let connect = (given && services.asking.is_none()).then_some(connect);
    let mut fields = Column::new().spacing(6);
    if own {
        let of = id.clone();
        let field = form::input(tr!("Paste Its Address"), address)
            .id(plugin_address_id(id))
            .on_input(move |typed| Message::Plugin(PluginMsg::EditAddress(of.clone(), typed)))
            .on_submit_maybe(connect.clone())
            .style(style(failed.is_some_and(|failed| failed.address)))
            .width(form::PICK_W);
        fields = fields.push(field);
    }
    let of = id.clone();
    let hint = if own {
        tr!("Paste Its Key")
    } else {
        tr!("Paste Your Token")
    };
    let field = form::input(hint, typed)
        .id(plugin_token_id(id))
        .secure(true)
        .on_input(move |typed| {
            let typed = crate::app::plugins::connecting::Secret(typed);
            Message::Plugin(PluginMsg::EditToken(of.clone(), typed))
        })
        .on_submit_maybe(connect.clone())
        .style(style(failed.is_some_and(|failed| !failed.address)))
        .width(form::PICK_W);
    fields = fields.push(field);
    let mark: Element<'a, Message> = match asking {
        true => super::late::working(id),
        false => space().into(),
    };
    let control = row![
        fields,
        container(mark).center_x(GET_MARK_W),
        form::action_to(tr!("Connect"), title, connect),
    ]
    .spacing(6)
    .align_y(iced::Center);
    form::plain(row![says, control].spacing(16).align_y(iced::Center))
}

/// Settings → Plugins, one plugin's own page: the services it connects to,
/// what its `plugin.toml` lets the user set, for one from the registry whether Clew keeps it up to
/// date, then what its install card said of it. The list named every
/// command of every plugin on its row, a wall of grey words.
pub(crate) fn plugin_page_settings<'a>(
    app: &'a App,
    plugin: &'a Installed,
    page: &'a Page,
) -> Element<'a, Message> {
    let mut groups: Vec<Element<'_, Message>> = Vec::new();
    if !plugin.manifest.connections.is_empty() {
        let connections = plugin.manifest.connections.iter();
        let rows = connections.map(|c| connection_row(page, c)).collect();
        groups.push(form::group("", None, None, rows));
    }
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
    let may = permission_labels(granted, hosts(manifest));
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
    let reached = listing.connects.iter().map(String::as_str);
    let mut labels = permission_labels(listing.needs(), reached);
    match offer {
        Offer::NeedsNewerClew => labels.push(tr!("Needs a Newer Clew").into()),
        Offer::Taken => labels.push(tr!("ID in Use").into()),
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
            reason = crate::i18n::message(why)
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
        let why = crate::i18n::message(why);
        groups.push(form::note(why).color(theme::danger()).into());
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(wanted: &[u16]) -> Vec<u16> {
        let mut columns: Vec<Cells> = wanted
            .iter()
            .map(|part| Cells {
                part: *part,
                side: iced::alignment::Horizontal::Left,
                chips: false,
            })
            .collect();
        fit(&mut columns);
        columns.iter().map(|c| c.part).collect()
    }

    /// The row a page was opened by stays lit on that page's own choices,
    /// and another whose name only begins as it does is not taken for it.
    #[test]
    fn a_pages_row_stays_lit_on_its_choices() {
        let row = |command: &str, input: Option<&str>| Item {
            action: Some(clew_plugin::runtime::Action {
                command: command.into(),
                input: input.map(str::to_string),
                ..Default::default()
            }),
            ..Item::default()
        };
        let rows = [
            row("boards", None),
            row("stock", Some("600519.SH")),
            row("stock", Some("600519.SH week")),
            row("api", Some("daily")),
            row("api", Some("daily_basic")),
        ];
        let blocks = [Block::Items(rows.into())];
        let lit = |command: &str, input: Option<&str>| {
            let open = Again {
                id: "p".into(),
                command: command.into(),
                input: input.map(str::to_string),
                at: None,
                context: None,
                row: true,
                shows: false,
            };
            as_its_row(&blocks, &open).input
        };
        assert_eq!(lit("boards", Some("concepts 2")), None);
        let stock = |input| lit("stock", Some(input));
        assert_eq!(stock("600519.SH events").as_deref(), Some("600519.SH"));
        assert_eq!(stock("600519.SH week").as_deref(), Some("600519.SH week"));
        assert_eq!(stock("000001.SZ").as_deref(), Some("000001.SZ"));
        let api = |input| lit("api", Some(input));
        assert_eq!(api("daily|load.py:3").as_deref(), Some("daily"));
        assert_eq!(api("daily_basic|load.py:3").as_deref(), Some("daily_basic"));
        assert_eq!(api("daily_info").as_deref(), Some("daily_info"));
    }

    /// Too many columns for a page's width take it from the widest: a short
    /// one, such as a number, keeps its own.
    #[test]
    fn a_wide_table_narrows_its_widest_columns() {
        assert_eq!(parts(&[38, 8, 12]), [38, 8, 12], "there is room");
        assert_eq!(parts(&[38, 38, 38, 8, 8]), [30, 30, 30, 8, 8]);
        let many = parts(&[38; 12]);
        assert!(many.iter().all(|part| *part == 14), "{many:?}");
        assert_eq!(parts(&[]), [0u16; 0]);
    }
}
