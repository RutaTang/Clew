//! What a Clew plugin is written against.
//!
//! A plugin implements [`Plugin`] for a type of its own and hands it to
//! [`export!`]; every method has a default, so it writes only what it adds.
//! What it may ask of Clew is in [`host`], [`settings`], [`project`],
//! [`git`] and [`net`]: calling one of the last three's functions is what
//! makes the plugin need that permission, which the user is asked for when
//! it is installed.
//!
//! ```ignore
//! use clew_plugin_sdk::{project, Invocation, Item, Outcome, Plugin, View};
//!
//! struct Todos;
//!
//! impl Plugin for Todos {
//!     fn run(command: &str, _context: Invocation) -> Result<Outcome, String> {
//!         match command {
//!             "list" => {
//!                 let mut items = Vec::new();
//!                 for path in project::files() {
//!                     let Ok(text) = project::read(&path) else { continue };
//!                     for (n, line) in text.lines().enumerate() {
//!                         if line.contains("TODO") {
//!                             items.push(Item::new(line.trim()).at(&path, n as u32 + 1));
//!                         }
//!                     }
//!                 }
//!                 Ok(Outcome::Show(View::new("TODOs").items(items)))
//!             }
//!             _ => Err(format!("no command {command}")),
//!         }
//!     }
//! }
//!
//! clew_plugin_sdk::export!(Todos);
//! ```

#![no_std]
#![warn(missing_docs)]

extern crate alloc;

#[doc(hidden)]
#[allow(missing_docs, clippy::all, clippy::pedantic, unsafe_op_in_unsafe_fn)]
#[rustfmt::skip]
pub mod bindings;
#[doc(hidden)]
pub mod rt;

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

pub use bindings::clew::plugin::types::{
    Action, Bar, BlameLine, Block, Board, Cell, Chart, Choice, Code, Commit, Diagram, DiagramCard,
    DiagramGroup, DiagramLine, Empty, Fact, Figure, Graph, GraphEdge, GraphNode, Hit, Index, Ink,
    Invocation, Item, Level, Location, Look, Notice, Outcome, Pane, Panel, PanelColumn, PanelRow,
    Plot, PlotMark, Profile, ProfileStep, Query, Range, Row, Rule, Series, Shape, Span, Stat,
    Symbol, Table, Tile, Tiles, Tool, TreeRow, View,
};

/// What every plugin may use: its log, the status bar's progress, the
/// language to write in, and a small store of its own kept between runs
/// ([`Kept`] gives what is in it a format). None of it needs a
/// permission.
pub mod host {
    pub use crate::bindings::clew::plugin::host::{language, load, log, progress, save};

    use crate::Level;

    /// Write `message` to the plugin's log as information.
    pub fn info(message: &str) {
        log(Level::Info, message);
    }

    /// Write `message` to the plugin's log as a warning.
    pub fn warn(message: &str) {
        log(Level::Warning, message);
    }

    /// Write `message` to the plugin's log as an error.
    pub fn error(message: &str) {
        log(Level::Error, message);
    }
}

/// What the user set the plugin's own settings to: the `[[setting]]`s of
/// its `plugin.toml`, each by its id, or its default until they change it.
/// None of it needs a permission. Ask each time: the plugin is told of no
/// change.
pub mod settings {
    use alloc::format;
    use alloc::string::String;

    use crate::bindings::clew::plugin::host::setting;
    use crate::bindings::clew::plugin::types::SettingValue;

    /// Whether the `switch` setting `id` is on.
    pub fn on(id: &str) -> bool {
        match setting(id) {
            Some(SettingValue::Switch(on)) => on,
            _ => none(id, "switch"),
        }
    }

    /// What the `number` setting `id` is.
    pub fn number(id: &str) -> i64 {
        match setting(id) {
            Some(SettingValue::Number(n)) => n,
            _ => none(id, "number"),
        }
    }

    /// What the `text` setting `id` says, or the id of the choice chosen of
    /// the `choice` setting `id`.
    pub fn text(id: &str) -> String {
        match setting(id) {
            Some(SettingValue::Text(words)) => words,
            _ => none(id, "text or choice"),
        }
    }

    /// No such setting: said in the plugin's log, and answered as one not
    /// set to anything.
    fn none<T: Default>(id: &str, kind: &str) -> T {
        crate::host::warn(&format!("plugin.toml lists no {kind} [[setting]] \"{id}\""));
        T::default()
    }
}

/// The open project's files, outline and search. Using any of these asks
/// for the permission to read the project's files.
pub mod project {
    pub use crate::bindings::clew::plugin::project::{
        files, info, outline, read, search, ProjectInfo,
    };
}

/// The project's git history. Using any of these asks for the permission to
/// read the project's history.
pub mod git {
    pub use crate::bindings::clew::plugin::git::{blame, log};
}

/// The services on the internet the plugin connects to, each a
/// `[[connection]]` of its `plugin.toml`. Using any of these asks for the
/// permission to connect to them. Clew sends the requests, with the token
/// the user gave it: the plugin never has the token.
pub mod net {
    use alloc::vec;
    use alloc::vec::Vec;

    pub use crate::bindings::clew::plugin::net::{
        address, connect, connected, Failure, Request, Response,
    };

    /// Send `request` and wait for its answer.
    pub fn send(request: Request) -> Result<Response, Failure> {
        let unanswered = || Err(Failure::Unreachable("it was not answered".into()));
        send_all(vec![request]).pop().unwrap_or_else(unanswered)
    }

    /// Send `requests`, six at a time, and wait for every answer: each is
    /// in its request's place.
    pub fn send_all(requests: Vec<Request>) -> Vec<Result<Response, Failure>> {
        crate::bindings::clew::plugin::net::send(&requests)
    }
}

impl net::Request {
    /// A GET of `path`, one the `[[connection]]` `connection` lists under
    /// `get`.
    pub fn get(connection: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            connection: connection.into(),
            path: path.into(),
            query: Vec::new(),
            body: None,
        }
    }

    /// A POST of `json` to `path`, one the `[[connection]]` `connection`
    /// lists under `post`.
    pub fn post(
        connection: impl Into<String>,
        path: impl Into<String>,
        json: impl Into<String>,
    ) -> Self {
        let mut request = Self::get(connection, path);
        request.body = Some(json.into());
        request
    }

    /// With `name=value` after its `?`. Neither is escaped yet.
    #[must_use]
    pub fn query(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.query.push((name.into(), value.into()));
        self
    }
}

impl net::Response {
    /// Whether the service did what it was asked: a status of 200 to 299.
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// Something the plugin keeps between runs, in a format a later version may
/// change: the format's number is saved with it.
///
/// A later version reads what any earlier one saved, brought along by the
/// steps between them. An earlier one leaves what a later one saved alone:
/// [`Kept::load`] and [`Kept::save`] both fail there.
///
/// ```ignore
/// /// The watchlist: a code on each line, and since the second format a
/// /// tab and the name after it.
/// const LIST: Kept = Kept { key: "list", steps: &[with_names] };
///
/// let list = LIST.load()?.unwrap_or_default();
/// LIST.save(&list)?;
/// ```
pub struct Kept {
    /// The key it is kept by, as [`host::save`] takes it. What that saved
    /// there is of the first format.
    pub key: &'static str,
    /// From the first format to the second, from that to the third, and so
    /// on: none to begin with, one more each time the format changes, and
    /// none ever taken out.
    pub steps: &'static [Step],
}

/// What turns what was saved in one format into the next one's, or says why
/// it cannot.
pub type Step = fn(Vec<u8>) -> Result<Vec<u8>, String>;

/// How what is saved in a format after the first begins; its number and the
/// line's end follow.
const FORMAT: &[u8] = b"clew-format ";

impl Kept {
    /// What is kept, in this version's format; `None` where nothing was
    /// saved.
    pub fn load(&self) -> Result<Option<Vec<u8>>, String> {
        let Some(mut kept) = host::load(self.key) else {
            return Ok(None);
        };
        let (format, at) = self.format_of(&kept)?;
        kept.drain(..at);
        for step in &self.steps[format - 1..] {
            kept = step(kept).map_err(|why| format!("\"{}\" cannot be read: {why}", self.key))?;
        }
        Ok(Some(kept))
    }

    /// Keep `bytes`, in this version's format, in place of what was.
    pub fn save(&self, bytes: &[u8]) -> Result<(), String> {
        if let Some(saved) = host::load(self.key) {
            self.format_of(&saved)?;
        }
        let format = self.steps.len() + 1;
        // The first is saved as it is, as by a version without this.
        if format == 1 && !bytes.starts_with(FORMAT) {
            return host::save(self.key, bytes);
        }
        let mut saved = FORMAT.to_vec();
        saved.extend_from_slice(format!("{format}\n").as_bytes());
        saved.extend_from_slice(bytes);
        host::save(self.key, &saved)
    }

    /// The number of the format `saved` is in, and where what is kept
    /// begins; a later one than this version's is refused.
    fn format_of(&self, saved: &[u8]) -> Result<(usize, usize), String> {
        let numbered = saved.strip_prefix(FORMAT).and_then(|rest| {
            let end = rest.iter().position(|b| *b == b'\n')?;
            let format: usize = core::str::from_utf8(&rest[..end]).ok()?.parse().ok()?;
            (format > 0).then_some((format, FORMAT.len() + end + 1))
        });
        let (format, at) = numbered.unwrap_or((1, 0));
        if format > self.steps.len() + 1 {
            return Err(format!(
                "\"{}\" was saved by a later version of this plugin",
                self.key
            ));
        }
        Ok((format, at))
    }
}

/// A plugin: what it does when Clew runs one of its commands, builds one
/// of its graphs or builds one of its sidebar views. The ids are the ones
/// its `plugin.toml` lists, and for a command also the ones its rows'
/// [`Action`]s name.
pub trait Plugin {
    /// Run the command `command`. `context` says where it was run from.
    fn run(command: &str, context: Invocation) -> Result<Outcome, String> {
        let _ = context;
        Err(format!("this plugin has no command \"{command}\""))
    }

    /// Build the graph `graph`.
    fn graph(graph: &str) -> Result<Graph, String> {
        Err(format!("this plugin has no graph \"{graph}\""))
    }

    /// Build the sidebar view `view`: what the sidebar shows under the
    /// view's icon. `context` says the file shown, and nothing else: a
    /// view is built again when another file is shown, not as the caret
    /// moves. An error is the view's own words for having nothing to show
    /// ("No tables in this project").
    fn view(view: &str, context: Invocation) -> Result<View, String> {
        let _ = context;
        Err(format!("this plugin has no view \"{view}\""))
    }
}

/// Export `$plugin`, a type implementing [`Plugin`], as the plugin. Once,
/// at the top of `src/lib.rs`.
#[macro_export]
macro_rules! export {
    ($plugin:ty) => {
        #[doc(hidden)]
        pub struct __ClewPluginExport;

        impl $crate::bindings::exports::clew::plugin::commands::Guest for __ClewPluginExport {
            fn run(
                command: ::std::string::String,
                context: $crate::Invocation,
            ) -> ::core::result::Result<$crate::Outcome, ::std::string::String> {
                <$plugin as $crate::Plugin>::run(&command, context)
            }
        }

        impl $crate::bindings::exports::clew::plugin::graphs::Guest for __ClewPluginExport {
            fn build(
                graph: ::std::string::String,
            ) -> ::core::result::Result<$crate::Graph, ::std::string::String> {
                <$plugin as $crate::Plugin>::graph(&graph)
            }
        }
        impl $crate::bindings::exports::clew::plugin::views::Guest for __ClewPluginExport {
            fn build(
                view: ::std::string::String,
                context: $crate::Invocation,
            ) -> ::core::result::Result<$crate::View, ::std::string::String> {
                <$plugin as $crate::Plugin>::view(&view, context)
            }
        }

        $crate::bindings::export!(__ClewPluginExport with_types_in $crate::bindings);
    };
}

impl Location {
    /// The line `line` (from 1) of the file `path`; 0 for the file itself.
    pub fn new(path: impl Into<String>, line: u32) -> Self {
        Location {
            path: path.into(),
            line,
        }
    }
}

impl Action {
    /// Run the plugin's command `command` when the row is pressed: an id
    /// as `plugin.toml` writes one (`a`-`z`, `0`-`9` and `-`, starting
    /// with a letter, 40 at most), listed there or not.
    pub fn new(command: impl Into<String>) -> Self {
        Action {
            command: command.into(),
            input: None,
            ask: None,
            only_shows: false,
        }
    }

    /// What the command is given as its `input`: which row this was, in
    /// 4096 bytes at most (an id or a path, not the row's data).
    pub fn input(mut self, input: impl Into<String>) -> Self {
        self.input = Some(input.into());
        self
    }

    /// Ask the user for a line of text before running, with `prompt`
    /// ("Stock, fund or index"): the command is given it as its input, after
    /// this one's `input` and a space.
    pub fn ask(mut self, prompt: impl Into<String>) -> Self {
        self.ask = Some(prompt.into());
        self
    }

    /// Say that it only shows something and changes nothing: where another
    /// that does is pressed before what it shows has come, this one is
    /// stopped. One that changes something (saves, sends, deletes) does not
    /// say so, and is run to its end.
    pub fn only_shows(mut self) -> Self {
        self.only_shows = true;
        self
    }
}

impl Item {
    /// A row titled `title`.
    pub fn new(title: impl Into<String>) -> Self {
        Item {
            title: title.into(),
            icon: None,
            detail: None,
            at: None,
            tag: None,
            tag_icon: None,
            level: None,
            action: None,
            link: None,
            words: String::new(),
            ink: None,
        }
    }

    /// The page of the web a press opens, where the row has neither a place
    /// nor an action: an `https://` address, which the user sees and allows
    /// first.
    pub fn link(mut self, url: impl Into<String>) -> Self {
        self.link = Some(url.into());
        self
    }

    /// Other words a search finds the row by, which it does not show: a
    /// code, a name spelled another way.
    pub fn words(mut self, words: impl Into<String>) -> Self {
        self.words = words.into();
        self
    }

    /// The colour of its label by name: for a number that rose or fell,
    /// which is then drawn as words, not as a chip.
    pub fn ink(mut self, ink: Ink) -> Self {
        self.ink = Some(ink);
        self
    }

    /// What a press does in place of opening a place: `action`, a command
    /// of the plugin run again. What it answers is shown where the row was.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }

    /// The icon of what the row is, before its words: "table", one of those
    /// `plugin.toml` may name.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// A second, quieter line.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The place it opens: line `line` (from 1) of `path`.
    pub fn at(mut self, path: impl Into<String>, line: u32) -> Self {
        self.at = Some(Location::new(path, line));
        self
    }

    /// A short label at the row's end.
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    /// Draw its label as `icon` ("globe", one of those `plugin.toml` may
    /// name), and say the label under the pointer.
    pub fn tag_icon(mut self, icon: impl Into<String>) -> Self {
        self.tag_icon = Some(icon.into());
        self
    }

    /// How much it matters: the colour of its label's icon, else of its own.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }
}

impl Stat {
    /// `value`, and the `label` of what it counts or is the state of.
    pub fn new(value: impl Into<String>, label: impl Into<String>) -> Self {
        Stat {
            value: value.into(),
            label: label.into(),
            icon: None,
            level: None,
            action: None,
        }
    }

    /// The icon of what it is of: "table".
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// The colour of its icon, where it matters.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    /// What a press does: `action`, a command of the plugin run again.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }
}

impl TreeRow {
    /// A row `depth` levels down (0 is the top), titled `title`.
    pub fn new(depth: u32, title: impl Into<String>) -> Self {
        TreeRow {
            depth,
            title: title.into(),
            icon: None,
            detail: None,
            at: None,
            tag: None,
            tag_icon: None,
            action: None,
        }
    }

    /// What a press does in place of opening a place: `action`, a command
    /// of the plugin run again.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }

    /// The icon of what the row is, before its words: "table", one of those
    /// `plugin.toml` may name.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// A second, quieter line.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// The place it opens: line `line` (from 1) of `path`.
    pub fn at(mut self, path: impl Into<String>, line: u32) -> Self {
        self.at = Some(Location::new(path, line));
        self
    }

    /// A short label at the row's end.
    pub fn tag(mut self, tag: impl Into<String>) -> Self {
        self.tag = Some(tag.into());
        self
    }

    /// Draw its label as `icon` ("globe", one of those `plugin.toml` may
    /// name), and say the label under the pointer.
    pub fn tag_icon(mut self, icon: impl Into<String>) -> Self {
        self.tag_icon = Some(icon.into());
        self
    }
}

impl Cell {
    /// A cell that says `text`.
    pub fn new(text: impl Into<String>) -> Self {
        Cell {
            text: text.into(),
            look: Look::Plain,
            icon: None,
            level: None,
            ink: None,
            number: None,
            bar: None,
            trend: Vec::new(),
        }
    }

    /// Draw it heavier: the name a row goes by.
    pub fn strong(mut self) -> Self {
        self.look = Look::Strong;
        self
    }

    /// Colour it by name: for a number that rose or fell.
    pub fn ink(mut self, ink: Ink) -> Self {
        self.ink = Some(ink);
        self
    }

    /// The number it says, which a panel's table is put in the order of
    /// when its heading is pressed.
    pub fn number(mut self, number: f64) -> Self {
        self.number = Some(number);
        self
    }

    /// A bar beside its words, from 0 at nothing to 1 for the longest there
    /// is room for; less than 0, it goes the other way.
    pub fn bar(mut self, part: f32) -> Self {
        self.bar = Some(part);
        self
    }

    /// How it went, the oldest first, as a small line after its words.
    pub fn trend(mut self, values: Vec<f32>) -> Self {
        self.trend = values;
        self
    }

    /// Draw it quieter: what is there to be skipped, as "None" or a date.
    pub fn quiet(mut self) -> Self {
        self.look = Look::Quiet;
        self
    }

    /// Draw it as a grey chip, as a row's tag is: a kind, a state.
    pub fn tag(mut self) -> Self {
        self.look = Look::Tag;
        self
    }

    /// Draw `icon` ("globe", one of those `plugin.toml` may name) before
    /// its words.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }

    /// Draw `icon` in place of its words, which are then said under the
    /// pointer: for the few things a column says over and over.
    pub fn icon_only(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self.look = Look::Icon;
        self
    }

    /// Colour it by how much it matters: for the few that do.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }
}

impl<T: Into<String>> From<T> for Cell {
    fn from(text: T) -> Cell {
        Cell::new(text)
    }
}

impl Chart {
    /// How one number went, as bars: `title` says which ("Database"),
    /// `total` what it comes to ("12,480 requests").
    pub fn new(title: impl Into<String>, total: impl Into<String>) -> Self {
        Chart {
            title: title.into(),
            total: total.into(),
            bars: Vec::new(),
            level: None,
        }
    }

    /// Add a bar of height `value`, which stands for `label` ("14:00").
    pub fn bar(mut self, label: impl Into<String>, value: f64) -> Self {
        self.bars.push(Bar {
            label: label.into(),
            value,
        });
        self
    }

    /// Colour its bars by how much they matter.
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }
}

impl Default for Diagram {
    fn default() -> Self {
        Self::new()
    }
}

impl Diagram {
    /// What uses what: cards in columns, and the lines between them.
    pub fn new() -> Self {
        Diagram {
            groups: Vec::new(),
            cards: Vec::new(),
            lines: Vec::new(),
            about: None,
        }
    }

    /// Add a group, `title` over its cards, in the column `column` from 0
    /// at the left; returns its place, for [`DiagramCard::new`].
    pub fn group(&mut self, title: impl Into<String>, icon: &str, column: u32) -> u32 {
        self.groups.push(DiagramGroup {
            title: title.into(),
            icon: Some(icon.into()),
            column,
        });
        self.groups.len() as u32 - 1
    }

    /// Add `card`; returns its place, for [`Diagram::line`].
    pub fn card(&mut self, card: DiagramCard) -> u32 {
        self.cards.push(card);
        self.cards.len() as u32 - 1
    }

    /// Pick the card `card` to begin with: the one the page is about.
    pub fn about(&mut self, card: u32) {
        self.about = Some(card);
    }

    /// Say that the card `from` uses the card `to`: what it does with it in
    /// `label`, which may be empty.
    pub fn line(&mut self, from: u32, to: u32, label: impl Into<String>) {
        self.lines.push(DiagramLine {
            from,
            to,
            label: label.into(),
        });
    }
}

impl DiagramCard {
    /// A card that says `title`, of the group `group`.
    pub fn new(group: u32, title: impl Into<String>) -> Self {
        DiagramCard {
            title: title.into(),
            group,
            at: None,
            tag: None,
            tag_icon: None,
            level: None,
            action: None,
        }
    }

    /// Where a click on it picked goes.
    #[must_use]
    pub fn at(mut self, path: impl Into<String>, line: u32) -> Self {
        self.at = Some(Location::new(path, line));
        self
    }

    /// What a click on it picked does, in place of opening a place.
    #[must_use]
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }

    /// The icon at its end, one of those `plugin.toml` may name, and what
    /// it is for, said under the pointer.
    #[must_use]
    pub fn tag(mut self, words: impl Into<String>, icon: impl Into<String>) -> Self {
        self.tag = Some(words.into());
        self.tag_icon = Some(icon.into());
        self
    }

    /// Colour it by how much it matters.
    #[must_use]
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }
}

impl Row {
    /// A table row of `cells`, one per column: words, or a [`Cell`] where
    /// one is to be drawn another way.
    pub fn new<S: Into<Cell>>(cells: impl IntoIterator<Item = S>) -> Self {
        Row {
            cells: cells.into_iter().map(Into::into).collect(),
            at: None,
            action: None,
            link: None,
        }
    }

    /// The page of the web it opens, as an [`Item`]'s.
    pub fn link(mut self, url: impl Into<String>) -> Self {
        self.link = Some(url.into());
        self
    }

    /// What a press does in place of opening a place: `action`, a command
    /// of the plugin run again.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }

    /// The place it opens: line `line` (from 1) of `path`.
    pub fn at(mut self, path: impl Into<String>, line: u32) -> Self {
        self.at = Some(Location::new(path, line));
        self
    }
}

impl Table {
    /// A table with these column headings and no rows yet.
    pub fn new<S: Into<String>>(columns: impl IntoIterator<Item = S>) -> Self {
        Table {
            columns: columns.into_iter().map(Into::into).collect(),
            rows: Vec::new(),
            sorted: None,
        }
    }

    /// Add `row`.
    pub fn row(mut self, row: Row) -> Self {
        self.rows.push(row);
        self
    }

    /// Say that its rows are given in the order of the column `column`,
    /// counted from 0: its heading is marked so.
    pub fn sorted(mut self, column: u32) -> Self {
        self.sorted = Some(column);
        self
    }
}

impl Fact {
    /// A name and its value: "Files", "120".
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        Fact {
            name: name.into(),
            value: value.into(),
            ink: None,
        }
    }

    /// The colour of its value by name.
    pub fn ink(mut self, ink: Ink) -> Self {
        self.ink = Some(ink);
        self
    }
}

impl<N: Into<String>, V: Into<String>> From<(N, V)> for Fact {
    fn from((name, value): (N, V)) -> Fact {
        Fact::new(name, value)
    }
}

impl Figure {
    /// One number that moves: what it is now ("3,241.88").
    pub fn new(value: impl Into<String>) -> Self {
        Figure {
            value: value.into(),
            change: String::new(),
            note: String::new(),
            ink: None,
            trend: Vec::new(),
            base: None,
            above: Ink::Accent,
            below: Ink::Accent,
            bars: Vec::new(),
            facts: Vec::new(),
        }
    }

    /// By how much it moved ("+14.52  +0.45%"), in `ink`.
    pub fn change(mut self, change: impl Into<String>, ink: Ink) -> Self {
        self.change = change.into();
        self.ink = Some(ink);
        self
    }

    /// What it was at, or when: "At Close, Dec 18".
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    /// The same number before now, the oldest first, drawn as a line.
    pub fn trend(mut self, values: Vec<f32>) -> Self {
        self.trend = values;
        self
    }

    /// The level its line is measured from: drawn in `above` over it and in
    /// `below` under it.
    pub fn base(mut self, level: f32, above: Ink, below: Ink) -> Self {
        (self.base, self.above, self.below) = (Some(level), above, below);
        self
    }

    /// Small grey bars along the line's foot, one for each of its points.
    pub fn bars(mut self, values: Vec<f32>) -> Self {
        self.bars = values;
        self
    }

    /// The numbers that go with it, for one with no line.
    pub fn facts<F: Into<Fact>>(mut self, facts: impl IntoIterator<Item = F>) -> Self {
        self.facts = facts.into_iter().map(Into::into).collect();
        self
    }
}

impl Series {
    /// The numbers of one name, one for each of its plot's labels, not a
    /// number (NaN) where there is none.
    pub fn new(name: impl Into<String>, shape: Shape, ink: Ink, values: Vec<f64>) -> Self {
        Series {
            name: name.into(),
            shape,
            ink,
            values,
            joined: false,
            falling: ink,
            inks: Vec::new(),
            opens: Vec::new(),
            highs: Vec::new(),
            lows: Vec::new(),
            bases: Vec::new(),
        }
    }

    /// Candles, in `rising` where one closed over where it opened, and in
    /// `falling` where it closed under that.
    pub fn candles(
        opens: Vec<f64>,
        highs: Vec<f64>,
        lows: Vec<f64>,
        closes: Vec<f64>,
        rising: Ink,
        falling: Ink,
    ) -> Self {
        Series {
            opens,
            highs,
            lows,
            falling,
            ..Series::new("", Shape::Candles, rising, closes)
        }
    }

    /// What the change of each candle is measured from, where that is not
    /// the close before it: a future's from the settlement before. Not a
    /// number (NaN) for the close.
    pub fn bases(mut self, bases: Vec<f64>) -> Self {
        self.bases = bases;
        self
    }

    /// Its line goes on over where there is no number, where it would break:
    /// a curve by terms, of which one was not there.
    pub fn joined(mut self) -> Self {
        self.joined = true;
        self
    }

    /// The ink of what is less than 0, of `columns` and `stacked`.
    pub fn falling(mut self, ink: Ink) -> Self {
        self.falling = ink;
        self
    }

    /// The ink of each point's bar, where it is not for the numbers
    /// themselves to say: a day's volume by whether the price rose.
    pub fn inks(mut self, inks: Vec<Ink>) -> Self {
        self.inks = inks;
        self
    }
}

impl Default for Pane {
    fn default() -> Self {
        Self::new()
    }
}

impl Pane {
    /// A part of a plot, with a scale of its own and nothing on it yet.
    pub fn new() -> Self {
        Pane {
            share: 1,
            series: Vec::new(),
            rules: Vec::new(),
            decimals: 2,
            unit: String::new(),
        }
    }

    /// Its part of the plot's height beside the others'.
    pub fn share(mut self, share: u32) -> Self {
        self.share = share;
        self
    }

    /// Add `series`.
    pub fn series(mut self, series: Series) -> Self {
        self.series.push(series);
        self
    }

    /// Add a line across it at `value`, which `title` says what it is.
    pub fn rule(mut self, value: f64, title: impl Into<String>, ink: Ink) -> Self {
        self.rules.push(Rule {
            value,
            title: title.into(),
            ink,
        });
        self
    }

    /// How many places after the point its numbers are said to: 2 unless
    /// this says another.
    pub fn decimals(mut self, places: u32) -> Self {
        self.decimals = places;
        self
    }

    /// What its numbers are in, written after each as it is: "%", "bn",
    /// " ms".
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }
}

impl From<Series> for Pane {
    fn from(series: Series) -> Pane {
        Pane::new().series(series)
    }
}

impl Plot {
    /// Numbers along a line of `labels`: "2026-12-18", "2026Q3", "10Y".
    pub fn new<S: Into<String>>(labels: impl IntoIterator<Item = S>) -> Self {
        Plot {
            labels: labels.into_iter().map(Into::into).collect(),
            panes: Vec::new(),
            marks: Vec::new(),
            spans: Vec::new(),
            span: 0,
            tall: 0,
        }
    }

    /// Add `pane` under those there are, or a series with a pane of its own.
    pub fn pane(mut self, pane: impl Into<Pane>) -> Self {
        self.panes.push(pane.into());
        self
    }

    /// Mark the point `at`, by its place in the labels, with `letter`; what
    /// happened there is said under the pointer.
    pub fn mark(
        mut self,
        at: u32,
        letter: impl Into<String>,
        text: impl Into<String>,
        ink: Ink,
    ) -> Self {
        self.marks.push(PlotMark {
            at,
            letter: letter.into(),
            text: text.into(),
            ink,
        });
        self
    }

    /// The spans the reader picks from, each its title and how many of the
    /// last points it shows (0 for all), and which is shown first.
    pub fn spans<S: Into<String>>(
        mut self,
        spans: impl IntoIterator<Item = (S, u32)>,
        first: u32,
    ) -> Self {
        let span = |(title, points): (S, u32)| Span {
            title: title.into(),
            points,
        };
        self.spans = spans.into_iter().map(span).collect();
        self.span = first;
        self
    }

    /// How tall it is, in points, where its panel does not say.
    pub fn tall(mut self, points: u32) -> Self {
        self.tall = points;
        self
    }
}

impl Profile {
    /// How much stands at each level, and the level `now`: what is over it
    /// is drawn in `above`, what is under it in `below`.
    pub fn new(now: f64, above: Ink, below: Ink) -> Self {
        Profile {
            steps: Vec::new(),
            now,
            above,
            below,
            decimals: 2,
            facts: Vec::new(),
        }
    }

    /// Add what stands at `level`.
    pub fn step(mut self, level: f64, amount: f64) -> Self {
        self.steps.push(ProfileStep { level, amount });
        self
    }

    /// How many places after the point its levels are said to.
    pub fn decimals(mut self, places: u32) -> Self {
        self.decimals = places;
        self
    }

    /// What is said of it at its head.
    pub fn facts<F: Into<Fact>>(mut self, facts: impl IntoIterator<Item = F>) -> Self {
        self.facts = facts.into_iter().map(Into::into).collect();
        self
    }
}

impl Tiles {
    /// Things by how large they are, coloured by a number of each: at `full`
    /// its colour is at its strongest, `above` over 0 and `below` under it.
    pub fn new(full: f64, above: Ink, below: Ink) -> Self {
        Tiles {
            groups: Vec::new(),
            tiles: Vec::new(),
            full,
            above,
            below,
            unit: String::new(),
            tall: 0,
        }
    }

    /// Add a group, and return its place for [`Tile::group`].
    pub fn group(&mut self, title: impl Into<String>) -> u32 {
        self.groups.push(title.into());
        self.groups.len() as u32 - 1
    }

    /// Add `tile`.
    pub fn tile(mut self, tile: Tile) -> Self {
        self.tiles.push(tile);
        self
    }

    /// What its numbers are in, for the scale at its head: "%".
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = unit.into();
        self
    }

    /// How tall it is, in points, where its panel does not say.
    pub fn tall(mut self, points: u32) -> Self {
        self.tall = points;
        self
    }
}

impl Tile {
    /// A thing of `size` beside the others, coloured by `value`.
    pub fn new(title: impl Into<String>, size: f64, value: f64) -> Self {
        Tile {
            title: title.into(),
            text: String::new(),
            size,
            value,
            group: 0,
            action: None,
        }
    }

    /// What it says under its title: "+2.14%".
    pub fn text(mut self, text: impl Into<String>) -> Self {
        self.text = text.into();
        self
    }

    /// The group it stands in, by its place there.
    pub fn group(mut self, group: u32) -> Self {
        self.group = group;
        self
    }

    /// What a press does: `action`, a command of the plugin run again.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }
}

impl Range {
    /// Where the number `value` stands from `low` to `high`, as `words`
    /// says each.
    pub fn new(
        title: impl Into<String>,
        value: f64,
        (low, high): (f64, f64),
        words: impl Fn(f64) -> String,
    ) -> Self {
        let room = high - low;
        Range {
            title: title.into(),
            value: words(value),
            low: words(low),
            high: words(high),
            at: match room > 0.0 {
                true => ((value - low) / room).clamp(0.0, 1.0) as f32,
                false => 0.5,
            },
            ink: Ink::Accent,
        }
    }

    /// The colour of its dot.
    pub fn ink(mut self, ink: Ink) -> Self {
        self.ink = ink;
        self
    }
}

impl Empty {
    /// What is said where there is nothing to show: "No Announcements".
    pub fn new(title: impl Into<String>) -> Self {
        Empty {
            title: title.into(),
            icon: None,
        }
    }

    /// The icon over it, one of those `plugin.toml` may name.
    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

impl Choice {
    /// One of a few that are chosen from: `title`, and what choosing it runs.
    pub fn new(title: impl Into<String>, action: Action) -> Self {
        Choice {
            title: title.into(),
            action,
            chosen: false,
        }
    }

    /// Whether it is the one shown.
    pub fn chosen(mut self, chosen: bool) -> Self {
        self.chosen = chosen;
        self
    }
}

impl Tool {
    /// A button of `icon` alone (one of those `plugin.toml` may name), its
    /// `title` said under the pointer.
    pub fn new(title: impl Into<String>, icon: impl Into<String>, action: Action) -> Self {
        Tool {
            title: title.into(),
            icon: icon.into(),
            action,
            on: false,
            ready: true,
        }
    }

    /// Whether it is on, as a star is on what is kept.
    pub fn on(mut self, on: bool) -> Self {
        self.on = on;
        self
    }

    /// Whether it can be pressed: one that cannot is drawn faded.
    pub fn ready(mut self, ready: bool) -> Self {
        self.ready = ready;
        self
    }
}

impl Panel {
    /// A card headed `title`, with nothing in it yet; with no title, choice
    /// or tool it has no head.
    pub fn new(title: impl Into<String>) -> Self {
        Panel {
            title: title.into(),
            note: String::new(),
            search: String::new(),
            choices: Vec::new(),
            tools: Vec::new(),
            blocks: Vec::new(),
            share: 0,
            action: None,
        }
    }

    /// Give it a search at its head, which says `prompt` ("Search Boards")
    /// and leaves the rows of its tables and lists that have what is typed.
    pub fn search(mut self, prompt: impl Into<String>) -> Self {
        self.search = prompt.into();
        self
    }

    /// What its numbers are in, or of when, said quietly after its title.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    /// Add one of the few it is chosen from what it shows.
    pub fn choice(mut self, choice: Choice) -> Self {
        self.choices.push(choice);
        self
    }

    /// Add a button at its head.
    pub fn tool(mut self, tool: Tool) -> Self {
        self.tools.push(tool);
        self
    }

    /// Add a block: a [`Table`], a [`Plot`], a [`Figure`], …
    pub fn block(mut self, block: impl Into<Block>) -> Self {
        self.blocks.push(block.into());
        self
    }

    /// Its part of its column's height beside the panels over and under it.
    pub fn share(mut self, share: u32) -> Self {
        self.share = share;
        self
    }

    /// What a press of it does, where nothing in it is pressed itself.
    pub fn action(mut self, action: Action) -> Self {
        self.action = Some(action);
        self
    }
}

impl Default for PanelColumn {
    fn default() -> Self {
        Self::new()
    }
}

impl PanelColumn {
    /// A column with no panels yet.
    pub fn new() -> Self {
        PanelColumn {
            share: 1,
            least: 240,
            panels: Vec::new(),
        }
    }

    /// Its part of the row's width beside the others'.
    pub fn share(mut self, share: u32) -> Self {
        self.share = share;
        self
    }

    /// The least it is read at, in points (240 unless this says another):
    /// with less for each, a row's columns go on under one another.
    pub fn least(mut self, points: u32) -> Self {
        self.least = points;
        self
    }

    /// Add `panel` under those there are.
    pub fn panel(mut self, panel: Panel) -> Self {
        self.panels.push(panel);
        self
    }
}

impl From<Panel> for PanelColumn {
    fn from(panel: Panel) -> PanelColumn {
        PanelColumn::new().panel(panel)
    }
}

impl Default for PanelRow {
    fn default() -> Self {
        Self::new()
    }
}

impl PanelRow {
    /// A row with no columns yet, as tall as its tallest.
    pub fn new() -> Self {
        PanelRow {
            tall: 0,
            columns: Vec::new(),
        }
    }

    /// How tall it is, in points: what does not fit in a panel is scrolled
    /// in it.
    pub fn tall(mut self, points: u32) -> Self {
        self.tall = points;
        self
    }

    /// Add a column, or a panel as a column of its own.
    pub fn column(mut self, column: impl Into<PanelColumn>) -> Self {
        self.columns.push(column.into());
        self
    }
}

impl From<Panel> for PanelRow {
    fn from(panel: Panel) -> PanelRow {
        PanelRow::new().column(panel)
    }
}

impl Default for Board {
    fn default() -> Self {
        Self::new()
    }
}

impl Board {
    /// Panels side by side, none yet.
    pub fn new() -> Self {
        Board {
            choices: Vec::new(),
            tools: Vec::new(),
            rows: Vec::new(),
        }
    }

    /// Add one of the parts of the page, at its head.
    pub fn choice(mut self, choice: Choice) -> Self {
        self.choices.push(choice);
        self
    }

    /// Add a button at the page's head.
    pub fn tool(mut self, tool: Tool) -> Self {
        self.tools.push(tool);
        self
    }

    /// Add a row of panels, or a panel as a row of its own.
    pub fn row(mut self, row: impl Into<PanelRow>) -> Self {
        self.rows.push(row.into());
        self
    }
}

/// `Block`s of what each holds.
macro_rules! blocks {
    ($($kind:ty => $block:ident),* $(,)?) => {
        $(
            impl From<$kind> for Block {
                fn from(it: $kind) -> Block {
                    Block::$block(it)
                }
            }
        )*
    };
}

blocks! {
    Notice => Notice,
    Vec<Item> => Items,
    Vec<TreeRow> => Tree,
    Table => Table,
    Vec<Fact> => Facts,
    Vec<Stat> => Stats,
    Code => Code,
    Chart => Chart,
    Diagram => Diagram,
    Figure => Figure,
    Plot => Plot,
    Profile => Profile,
    Tiles => Tiles,
    Vec<Range> => Ranges,
    Empty => Empty,
    Index => Index,
}

impl View {
    /// An empty page titled `title`.
    pub fn new(title: impl Into<String>) -> Self {
        View {
            title: title.into(),
            note: String::new(),
            blocks: Vec::new(),
            board: None,
        }
    }

    /// What is said quietly under its title, in place of the plugin's name.
    pub fn note(mut self, note: impl Into<String>) -> Self {
        self.note = note.into();
        self
    }

    /// The panels of the page, under its blocks.
    pub fn board(mut self, board: Board) -> Self {
        self.board = Some(board);
        self
    }

    /// Add a block: a [`Table`], a [`Plot`], a [`Figure`], …
    pub fn block(mut self, block: impl Into<Block>) -> Self {
        self.blocks.push(block.into());
        self
    }

    /// Add rows that are shown only as a search finds them: more than would
    /// be read down, as every stock of a market. In the sidebar the view's
    /// search finds them; a page has one for them at its head. `prompt` is
    /// what it says while nothing is typed: "Search Stocks and Funds".
    pub fn index(self, prompt: impl Into<String>, items: Vec<Item>) -> Self {
        self.block(Index {
            prompt: prompt.into(),
            items,
        })
    }

    /// Add a heading.
    pub fn heading(self, text: impl Into<String>) -> Self {
        self.block(Block::Heading(text.into()))
    }

    /// Add a paragraph of Markdown.
    pub fn text(self, markdown: impl Into<String>) -> Self {
        self.block(Block::Text(markdown.into()))
    }

    /// Add a notice: a line set apart by how much it matters.
    pub fn notice(self, level: Level, text: impl Into<String>) -> Self {
        self.block(Block::Notice(Notice {
            level,
            text: text.into(),
        }))
    }

    /// Add a list of rows.
    pub fn items(self, items: Vec<Item>) -> Self {
        self.block(Block::Items(items))
    }

    /// Add a tree.
    pub fn tree(self, rows: Vec<TreeRow>) -> Self {
        self.block(Block::Tree(rows))
    }

    /// Add a table.
    pub fn table(self, table: Table) -> Self {
        self.block(Block::Table(table))
    }

    /// Add the few numbers that sum the page up, side by side.
    pub fn stats(self, stats: impl IntoIterator<Item = Stat>) -> Self {
        self.block(Block::Stats(stats.into_iter().collect()))
    }

    /// Add a diagram.
    pub fn diagram(self, diagram: Diagram) -> Self {
        self.block(Block::Diagram(diagram))
    }

    /// Add a chart.
    pub fn chart(self, chart: Chart) -> Self {
        self.block(Block::Chart(chart))
    }

    /// Add names and their values, as "Files: 120".
    pub fn facts<N: Into<String>, V: Into<String>>(
        self,
        facts: impl IntoIterator<Item = (N, V)>,
    ) -> Self {
        self.block(Block::Facts(facts.into_iter().map(Fact::from).collect()))
    }

    /// Add code, coloured as `language` (`rust`, `python`, …) if given.
    pub fn code(self, language: Option<&str>, text: impl Into<String>) -> Self {
        self.block(Block::Code(Code {
            language: language.map(ToString::to_string),
            text: text.into(),
            at: None,
        }))
    }
}

impl Query {
    /// Lines that contain `text`, as written, in any case.
    pub fn text(text: impl Into<String>) -> Self {
        Query {
            query: text.into(),
            regex: false,
            case_sensitive: false,
            whole_word: false,
            include: Vec::new(),
            exclude: Vec::new(),
        }
    }

    /// Lines that match the regular expression `pattern`.
    pub fn regex(pattern: impl Into<String>) -> Self {
        Query {
            regex: true,
            ..Query::text(pattern)
        }
    }

    /// Match the case as given.
    pub fn case_sensitive(mut self) -> Self {
        self.case_sensitive = true;
        self
    }

    /// Match whole words only.
    pub fn whole_word(mut self) -> Self {
        self.whole_word = true;
        self
    }

    /// Search only files matching `glob` (`src/**/*.rs`); may be given more
    /// than once.
    pub fn include(mut self, glob: impl Into<String>) -> Self {
        self.include.push(glob.into());
        self
    }

    /// Leave out files matching `glob`.
    pub fn exclude(mut self, glob: impl Into<String>) -> Self {
        self.exclude.push(glob.into());
        self
    }
}

impl Graph {
    /// A graph with nothing on it yet.
    pub fn new() -> Self {
        Graph {
            nodes: Vec::new(),
            edges: Vec::new(),
        }
    }

    /// Add a node and return its number, for [`Graph::edge`].
    pub fn node(&mut self, kind: impl Into<String>, label: impl Into<String>) -> u32 {
        self.nodes.push(GraphNode {
            label: label.into(),
            kind: kind.into(),
            at: None,
            detail: String::new(),
        });
        self.nodes.len() as u32 - 1
    }

    /// Add a node defined at line `line` of `path`, and return its number.
    pub fn node_at(
        &mut self,
        kind: impl Into<String>,
        label: impl Into<String>,
        path: impl Into<String>,
        line: u32,
    ) -> u32 {
        let n = self.node(kind, label);
        self.nodes[n as usize].at = Some(Location::new(path, line));
        n
    }

    /// Add an arrow from node `from` to node `to`, saying what it is.
    pub fn edge(&mut self, from: u32, to: u32, label: impl Into<String>) {
        self.edges.push(GraphEdge {
            from,
            to,
            label: label.into(),
        });
    }
}

impl Default for Graph {
    fn default() -> Self {
        Graph::new()
    }
}
